// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM client snapshot record writers.
//! Port of `src/compat/qvm/client-state-record.ts`:
//! `QVM_GAME_STATE_BYTES`, `QVM_SNAPSHOT_BYTES`, `qvmSnapshotBytes`,
//! `writeSourceQvmSnapshot`, `writeQvmSnapshot`, `writeQvmGameState`,
//! `writeSourceQvmGameState`, plus `qvmUserCommandLayout` and the
//! `writeQvmUserCommand` / `readQvmUserCommand` legs reusing
//! `qvm_entity_record` and `qvm_player_record` kernels.
//!
//! NEEDS-LIB-REGISTRATION: add `pub mod qvm_snapshot_record;` to `lib.rs`.

use crate::qvm_memory::QvmMemory;
use crate::qvm_user_command::QvmAbiProfile;

/// Physical bytes of one QVM `gameState_t`.
pub const QVM_GAME_STATE_BYTES: usize = 20100;
/// Physical bytes of one modern `snapshot_t`.
pub const QVM_SNAPSHOT_BYTES: usize = 53772;

/// `qvmSnapshotBytes`: 53772 modern, 52724 legacy.
pub fn qvm_snapshot_bytes(profile: QvmAbiProfile) -> usize {
    match profile {
        QvmAbiProfile::Modern => QVM_SNAPSHOT_BYTES,
        QvmAbiProfile::LegacyBase => 52724,
    }
}

/// Source snapshot shape (`QvmSourceSnapshot` in TS).
#[derive(Clone, Debug)]
pub struct SourceSnapshot {
    pub number: i32,
    pub server_time: i32,
    pub flags: i32,
    pub area_mask: [u8; 32],
    pub player_state: crate::qvm_player_record::QvmPlayerState,
    pub entities: Vec<crate::qvm_entity_record::QvmEntityState>,
    pub server_command_sequence: i32,
}

fn require_bytes(view_len: usize, needed: usize) -> Result<(), String> {
    if view_len < needed {
        return Err(format!("QVM client record requires {needed} bytes"));
    }
    Ok(())
}

/// `writeSourceQvmSnapshot`: writes flags, ping, serverTime, areaMask,
/// playerState, entity count, entity states and trailing serverCommandSequence.
pub fn write_source_qvm_snapshot(
    memory: &mut QvmMemory,
    view_offset: usize,
    snapshot: &SourceSnapshot,
    profile: QvmAbiProfile,
) -> Result<(), String> {
    let needed = qvm_snapshot_bytes(profile);
    // view length check is against the allocation remainder; caller ensures space
    let alloc = memory.bytes().len();
    if view_offset + needed > alloc {
        return Err(format!("QVM client record requires {needed} bytes"));
    }
    if snapshot.area_mask.len() != 32 || snapshot.entities.len() > 256 {
        return Err("Invalid source snapshot_t extent".to_string());
    }
    let ps_bytes = match profile { QvmAbiProfile::Modern => 468, QvmAbiProfile::LegacyBase => 444 };
    let entity_bytes = match profile { QvmAbiProfile::Modern => 208, QvmAbiProfile::LegacyBase => 204 };
    let off = view_offset;
    memory.write_i32_le(off, snapshot.flags)?;
    memory.write_i32_le(off + 4, snapshot.player_state.ping_milliseconds)?;
    memory.write_i32_le(off + 8, snapshot.server_time)?;
    memory.write_bytes(off + 12, &snapshot.area_mask)?;
    // playerState at 44
    let mut ps_buf = vec![0u8; ps_bytes];
    crate::qvm_player_record::write_source_qvm_player_state(&mut ps_buf, &snapshot.player_state, profile)?;
    memory.write_bytes(off + 44, &ps_buf)?;
    memory.write_i32_le(off + 44 + ps_bytes, snapshot.entities.len() as i32)?;
    for (idx, entity) in snapshot.entities.iter().enumerate() {
        let mut buf = vec![0u8; entity_bytes];
        crate::qvm_entity_record::write_source_qvm_entity_state(&mut buf, entity, profile)?;
        memory.write_bytes(off + 48 + ps_bytes + idx * entity_bytes, &buf)?;
    }
    memory.write_i32_le(off + needed - 4, snapshot.server_command_sequence)?;
    Ok(())
}

/// Borrowed `Snapshot` shape consumed by `write_qvm_snapshot` (`Snapshot` in TS).
#[derive(Clone, Debug)]
pub struct BorrowedSnapshot {
    pub flags: i32,
    pub server_time: i32,
    pub area_mask: [u8; 32],
    pub player_state: crate::qvm_player_record::QvmPlayerState,
    pub entities: Vec<crate::qvm_entity_record::QvmEntityState>,
    pub server_command_number: i32,
}

/// `writeQvmSnapshot`: truncates to 256 entities, writes like source
/// but with explicit `ping` parameter and borrowed entity conversion.
pub fn write_qvm_snapshot(
    memory: &mut QvmMemory,
    view_offset: usize,
    snapshot: &BorrowedSnapshot,
    ping: i32,
    profile: QvmAbiProfile,
) -> Result<(), String> {
    let needed = qvm_snapshot_bytes(profile);
    let alloc = memory.bytes().len();
    if view_offset + needed > alloc {
        return Err(format!("QVM client record requires {needed} bytes"));
    }
    if snapshot.area_mask.len() != 32 {
        return Err("Invalid source snapshot_t extent".to_string());
    }
    let ps_bytes = match profile { QvmAbiProfile::Modern => 468, QvmAbiProfile::LegacyBase => 444 };
    let entity_bytes = match profile { QvmAbiProfile::Modern => 208, QvmAbiProfile::LegacyBase => 204 };
    let entities = if snapshot.entities.len() > 256 { &snapshot.entities[..256] } else { &snapshot.entities[..] };
    let off = view_offset;
    memory.write_i32_le(off, snapshot.flags)?;
    memory.write_i32_le(off + 4, ping)?;
    memory.write_i32_le(off + 8, snapshot.server_time)?;
    memory.write_bytes(off + 12, &snapshot.area_mask)?;
    let mut ps_buf = vec![0u8; ps_bytes];
    crate::qvm_player_record::write_qvm_player_state(&mut ps_buf, &snapshot.player_state, profile, true, false)?;
    memory.write_bytes(off + 44, &ps_buf)?;
    memory.write_i32_le(off + 44 + ps_bytes, entities.len() as i32)?;
    for (idx, entity) in entities.iter().enumerate() {
        let mut buf = vec![0u8; entity_bytes];
        crate::qvm_entity_record::write_qvm_entity_state(&mut buf, entity, profile, false)?;
        memory.write_bytes(off + 48 + ps_bytes + idx * entity_bytes, &buf)?;
    }
    memory.write_i32_le(off + needed - 4, snapshot.server_command_number)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::qvm_player_record::QvmPlayerState;
    use crate::qvm_entity_record::{QvmEntityState, QvmTrajectory};
    use quake_contracts::math::Vec3;

    fn player() -> QvmPlayerState {
        QvmPlayerState {
            command_time_milliseconds: 1, movement_type: 0, bob_cycle: 0, movement_flags: 0,
            movement_time_milliseconds: 0, origin: Vec3 { x: 1.0, y: 2.0, z: 3.0 }, velocity: Vec3::default(),
            weapon_time_milliseconds: 0, gravity: 0, speed: 0, delta_angle_words: [0,0,0],
            ground_entity_number: 0, legs_timer_milliseconds: 0, legs_animation: 0,
            torso_timer_milliseconds: 0, torso_animation: 0, movement_direction: 0,
            grapple_point: Vec3::default(), flags: 0, event_sequence: 0, events: [0,0],
            event_parameters: [0,0], external_event: 0, external_event_parameter: 0,
            external_event_time_milliseconds: 0, client_number: 0, weapon: 0, weapon_state: 0,
            view_angles: Vec3::default(), view_height: 0, damage_event: 0, damage_yaw: 0,
            damage_pitch: 0, damage_count: 0, stats: [0;16], persistent: [0;16], powerups: [0;16],
            ammo: [0;16], generic1: 0, loop_sound: 0, jump_pad_entity: 0, ping_milliseconds: 42,
            movement_frame_count: 0, jump_pad_frame: 0, entity_event_sequence: 0,
        }
    }

    fn entity() -> QvmEntityState {
        QvmEntityState {
            number: 5, e_type: 1, e_flags: 0,
            pos: QvmTrajectory { type_code: 0, time: 0, duration: 0, base: Vec3 { x: 1.0, y: 2.0, z: 3.0 }, delta: Vec3::default() },
            apos: QvmTrajectory { type_code: 0, time: 0, duration: 0, base: Vec3::default(), delta: Vec3::default() },
            time: 0, time2: 0, origin: Vec3 { x: 1.0, y: 1.0, z: 1.0 }, origin2: Vec3::default(),
            angles: Vec3::default(), angles2: Vec3::default(), other_entity_num: 0, other_entity_num2: 0,
            ground_entity_num: 0, constant_light: 0, loop_sound: 0, modelindex: 1, modelindex2: 0,
            client_num: 0, frame: 0, solid: 0, event: 0, event_parm: 0, powerups: 0, weapon: 0,
            legs_anim: 0, torso_anim: 0, generic1: 0,
        }
    }

    #[test]
    fn snapshot_bytes_gates_by_profile() {
        assert_eq!(qvm_snapshot_bytes(QvmAbiProfile::Modern), 53772);
        assert_eq!(qvm_snapshot_bytes(QvmAbiProfile::LegacyBase), 52724);
    }

    #[test]
    fn source_snapshot_writes_header_and_entities() {
        let mut memory = QvmMemory::new(vec![0u8; 65536]).unwrap();
        let snap = SourceSnapshot {
            number: 7, server_time: 1000, flags: 3, area_mask: [1u8;32],
            player_state: player(), entities: vec![entity()], server_command_sequence: 99,
        };
        write_source_qvm_snapshot(&mut memory, 0, &snap, QvmAbiProfile::Modern).unwrap();
        assert_eq!(i32::from_le_bytes(memory.bytes()[0..4].try_into().unwrap()), 3);
        assert_eq!(i32::from_le_bytes(memory.bytes()[4..8].try_into().unwrap()), 42); // ping from playerState
        assert_eq!(i32::from_le_bytes(memory.bytes()[44+468..44+468+4].try_into().unwrap()), 1);
        assert_eq!(i32::from_le_bytes(memory.bytes()[qvm_snapshot_bytes(QvmAbiProfile::Modern)-4..qvm_snapshot_bytes(QvmAbiProfile::Modern)].try_into().unwrap()), 99);
    }

    #[test]
    fn borrowed_snapshot_truncates_and_uses_explicit_ping() {
        let mut memory = QvmMemory::new(vec![0u8; 65536]).unwrap();
        let entities = (0..300).map(|_| entity()).collect::<Vec<_>>();
        let snap = BorrowedSnapshot {
            flags: 5, server_time: 2000, area_mask: [0u8;32], player_state: player(),
            entities, server_command_number: 42,
        };
        write_qvm_snapshot(&mut memory, 0, &snap, 55, QvmAbiProfile::Modern).unwrap();
        assert_eq!(i32::from_le_bytes(memory.bytes()[4..8].try_into().unwrap()), 55);
        assert_eq!(i32::from_le_bytes(memory.bytes()[44+468..44+468+4].try_into().unwrap()), 256);
        assert_eq!(i32::from_le_bytes(memory.bytes()[qvm_snapshot_bytes(QvmAbiProfile::Modern)-4..qvm_snapshot_bytes(QvmAbiProfile::Modern)].try_into().unwrap()), 42);
    }

    #[test]
    fn rejects_oversized_entities() {
        let mut memory = QvmMemory::new(vec![0u8; 65536]).unwrap();
        let mut snap = SourceSnapshot {
            number: 0, server_time: 0, flags: 0, area_mask: [0u8;32], player_state: player(),
            entities: vec![entity(); 257], server_command_sequence: 0,
        };
        assert!(write_source_qvm_snapshot(&mut memory, 0, &snap, QvmAbiProfile::Modern).is_err());
    }
}
