// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM equipment movement binding.
//! Port of `src/compat/qvm/game-equipment-movement.ts`
//! (`QvmEquipmentMovement`): equipment changes the original
//! movement decision; source timers, input and weapon dispatch
//! still execute. The memory-backed part ported here is speed
//! scaling on admit, duck-pose writes (flags, view height,
//! bounds), locomotion zeroing for pose frames, and the
//! weapon-input button mask in `prepareWeapon`.

use crate::qvm_game_data_view::GameDataView;
use crate::qvm_image::{QvmImage, QvmOpcode};
use crate::qvm_user_command::{QvmAbiProfile, QVM_USER_COMMAND_BYTES};
use quake_contracts::math::Vec3;

/// Equipment movement profile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EquipmentMovementProfile {
    pub move_: usize,
    pub slice: usize,
    pub duck: usize,
    pub movement_global: usize,
    pub locomotion_entry: usize,
    pub locomotion_join: usize,
    pub mins: usize,
    pub maxs: usize,
}

/// Equipment motion for one actor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EquipmentMotion {
    pub speed_multiplier: f32,
    pub owns_holdable_input: bool,
}

/// Fixed pose applied by `duck`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FixedPose {
    pub crouched: bool,
    pub view_height: i32,
    pub min: Vec3,
    pub max: Vec3,
}

/// One admitted movement frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MovementFrame {
    pub actor: u64,
    pub slot: i64,
    pub player: i32,
    pub movement: i32,
}

/// Validate entry points and the locomotion region.
pub fn validate_equipment_profile(
    image: &QvmImage,
    profile: &EquipmentMovementProfile,
) -> Result<(), String> {
    let is_enter = |index: usize| {
        image
            .instructions
            .get(index)
            .map_or(false, |instruction| instruction.opcode == QvmOpcode::Enter as u8)
    };
    for entry in [profile.move_, profile.slice, profile.duck] {
        if !is_enter(entry) {
            return Err("Selected equipment movement requires an original function boundary".to_string());
        }
    }
    crate::qvm_regions::qualify_qvm_region(
        &image.instructions.iter().map(region_instruction).collect::<Vec<_>>(),
        profile.slice,
        profile.locomotion_entry,
        profile.locomotion_join,
    )?;
    Ok(())
}

fn region_instruction(instruction: &crate::qvm_image::QvmInstruction) -> crate::qvm_regions::QvmInstruction {
    crate::qvm_regions::QvmInstruction {
        opcode: instruction.opcode,
        operand: instruction.operand,
        operand_width: instruction.operand_width,
    }
}

/// Admit one movement call: scale the player speed word and return
/// the frame. Non-positive or nonfinite multipliers throw.
pub fn admit(
    data: &mut GameDataView,
    movement_word: i32,
    motion: &EquipmentMotion,
    actor: u64,
    slot: i64,
) -> Result<MovementFrame, String> {
    if !motion.speed_multiplier.is_finite() || motion.speed_multiplier <= 0.0 {
        return Err("Selected movement speed must be positive and finite".to_string());
    }
    let movement = movement_word as usize;
    let player = data.memory().read_i32(movement)?;
    let speed_address = player as usize + 52;
    let speed = data.memory().read_i32(speed_address)?;
    let scaled = ((speed as f32) * motion.speed_multiplier).trunc() as i32;
    data.memory_mut().write_i32(speed_address, scaled)?;
    Ok(MovementFrame { actor, slot, player, movement: movement_word })
}

/// `duck`: pose flags, view height, and bounds written into the
/// movement command.
pub fn apply_duck_pose(
    data: &mut GameDataView,
    frame: &MovementFrame,
    pose: &FixedPose,
    profile: &EquipmentMovementProfile,
) -> Result<(), String> {
    let flags = frame.player as usize + 12;
    let current = data.memory().read_i32(flags)?;
    let value = if pose.crouched { current | 1 } else { current & !1 };
    data.memory_mut().write_i32(flags, value)?;
    data.memory_mut()
        .write_i32(frame.player as usize + 164, pose.view_height)?;
    data.memory_mut()
        .write_vec3(frame.movement as usize + profile.mins, pose.min)?;
    data.memory_mut()
        .write_vec3(frame.movement as usize + profile.maxs, pose.max)?;
    Ok(())
}

/// `slice` locomotion: zero the command's movement components and
/// the player velocity.
pub fn slice_locomotion(data: &mut GameDataView, frame: &MovementFrame, profile: QvmAbiProfile) -> Result<(), String> {
    // Modern usercmd: forward/right/up at 21/22/23; legacy at 20/21/22.
    let (forward, right, up) = match profile {
        QvmAbiProfile::Modern => (21usize, 22usize, 23usize),
        QvmAbiProfile::LegacyBase => (20usize, 21usize, 22usize),
    };
    let mut view = data.memory().copy_bytes(frame.movement as usize + 4, QVM_USER_COMMAND_BYTES)?;
    view[forward] = 0;
    view[right] = 0;
    view[up] = 0;
    data.memory_mut()
        .write_bytes(frame.movement as usize + 4, &view)?;
    let velocity = frame.player as usize + 32;
    data.memory_mut().write_vec3(velocity, Vec3 { x: 0.0, y: 0.0, z: 0.0 })?;
    Ok(())
}

/// `prepareWeapon`: clear the attack bit for holdable owners; the
/// caller restores the previous word when the frame ends.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ButtonProjection {
    pub address: usize,
    pub previous: i32,
    pub projected: i32,
    pub legacy: bool,
}

pub fn project_weapon_buttons(
    data: &mut GameDataView,
    frame: &MovementFrame,
    profile: QvmAbiProfile,
) -> Result<Option<ButtonProjection>, String> {
    let offset = match profile {
        QvmAbiProfile::Modern => 16,
        QvmAbiProfile::LegacyBase => 4,
    };
    let address = frame.movement as usize + 4 + offset;
    let previous = data.memory().read_i32(address)?;
    let projected = previous & !4;
    data.memory_mut().write_i32(address, projected)?;
    Ok(Some(ButtonProjection { address, previous, projected, legacy: profile == QvmAbiProfile::LegacyBase }))
}

/// Restore a projected button word unless it moved on.
pub fn restore_weapon_buttons(data: &mut GameDataView, projection: &ButtonProjection) -> Result<(), String> {
    let current = data.memory().read_i32(projection.address)?;
    if current == projection.projected {
        data.memory_mut()
            .write_i32(projection.address, projection.previous)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::qvm_game_memory::GameMemory;
    use crate::qvm_memory::QvmMemory;

    fn data() -> GameDataView {
        let mut data = GameDataView::new(
            GameMemory::new(QvmMemory::new(vec![0u8; 65536]).unwrap()),
            QvmAbiProfile::Modern,
        );
        data.locate(1024, 100, 516, 60000, 468).unwrap();
        data
    }

    fn profile() -> EquipmentMovementProfile {
        EquipmentMovementProfile {
            move_: 0,
            slice: 0,
            duck: 0,
            movement_global: 9000,
            locomotion_entry: 0,
            locomotion_join: 0,
            mins: 32,
            maxs: 44,
        }
    }

    #[test]
    fn admit_scales_speed_through_memory() {
        let mut data = data();
        // movement at 8000 -> player 9000
        data.memory_mut().write_i32(8000, 9000).unwrap();
        data.memory_mut().write_i32(9000 + 52, 400).unwrap();
        let frame = admit(
            &mut data,
            8000,
            &EquipmentMotion { speed_multiplier: 0.5, owns_holdable_input: true },
            5,
            2,
        )
        .unwrap();
        assert_eq!(frame.player, 9000);
        assert_eq!(data.memory().read_i32(9000 + 52).unwrap(), 200);
        assert!(admit(
            &mut data,
            8000,
            &EquipmentMotion { speed_multiplier: 0.0, owns_holdable_input: false },
            5,
            2,
        )
        .is_err());
        assert!(admit(
            &mut data,
            8000,
            &EquipmentMotion { speed_multiplier: f32::INFINITY, owns_holdable_input: false },
            5,
            2,
        )
        .is_err());
    }

    #[test]
    fn duck_and_slice_write_pose() {
        let mut data = data();
        data.memory_mut().write_i32(8000, 9000).unwrap();
        let frame = admit(
            &mut data,
            8000,
            &EquipmentMotion { speed_multiplier: 1.0, owns_holdable_input: true },
            5,
            2,
        )
        .unwrap();
        let pose = FixedPose {
            crouched: true,
            view_height: 20,
            min: Vec3 { x: -9.0, y: -9.0, z: -9.0 },
            max: Vec3 { x: 9.0, y: 9.0, z: 9.0 },
        };
        apply_duck_pose(&mut data, &frame, &pose, &profile()).unwrap();
        assert_eq!(data.memory().read_i32(9000 + 12).unwrap() & 1, 1);
        assert_eq!(data.memory().read_i32(9000 + 164).unwrap(), 20);
        assert_eq!(data.memory().read_vec3(8000 + 32).unwrap().x, -9.0);
        // Locomotion zeroes move bytes and velocity.
        data.memory_mut().write_vec3(9000 + 32, Vec3 { x: 5.0, y: 5.0, z: 5.0 }).unwrap();
        let mut command = data.memory().copy_bytes(8004, QVM_USER_COMMAND_BYTES).unwrap();
        command[21] = 10;
        data.memory_mut().write_bytes(8004, &command).unwrap();
        slice_locomotion(&mut data, &frame, QvmAbiProfile::Modern).unwrap();
        let after = data.memory().copy_bytes(8004, QVM_USER_COMMAND_BYTES).unwrap();
        assert_eq!(after[21], 0);
        assert_eq!(data.memory().read_vec3(9000 + 32).unwrap().x, 0.0);
    }

    #[test]
    fn weapon_buttons_projection_restores() {
        let mut data = data();
        data.memory_mut().write_i32(8000, 9000).unwrap();
        let frame = admit(
            &mut data,
            8000,
            &EquipmentMotion { speed_multiplier: 1.0, owns_holdable_input: true },
            5,
            2,
        )
        .unwrap();
        data.memory_mut().write_i32(8004 + 16, 7).unwrap();
        let projection = project_weapon_buttons(&mut data, &frame, QvmAbiProfile::Modern).unwrap().unwrap();
        assert_eq!(projection.projected, 3);
        assert_eq!(data.memory().read_i32(8004 + 16).unwrap(), 3);
        restore_weapon_buttons(&mut data, &projection).unwrap();
        assert_eq!(data.memory().read_i32(8004 + 16).unwrap(), 7);
        // Legacy buttons pack into one byte at offset 4.
        assert!(project_weapon_buttons(&mut data, &frame, QvmAbiProfile::LegacyBase).is_ok());
    }
}
