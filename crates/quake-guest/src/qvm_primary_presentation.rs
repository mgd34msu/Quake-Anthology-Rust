// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM primary presentation profile validation.
//! Port of the validation kernels in
//! `src/compat/qvm/primary-presentation-profile.ts`
//! (`readQvmEquipmentPresentation`): entry/decision/argument/word
//! checks and held-weapon frame bounds.

use crate::qvm_image::{QvmImage, QvmOpcode, QVM_MAX_PRIVATE_ARGUMENT_WORDS};
use crate::qvm_render_record::QVM_REF_ENTITY_BYTES;

fn opcode_at(image: &QvmImage, index: usize) -> Option<u8> {
    image.instructions.get(index).map(|instruction| instruction.opcode)
}

/// `entry`.
pub fn check_entry(image: &QvmImage, value: usize) -> Result<usize, String> {
    if opcode_at(image, value) != Some(QvmOpcode::Enter as u8) {
        return Err("not an original function entry".to_string());
    }
    Ok(value)
}

/// `decision`: a conditional (`OP_EQ..=OP_GEF`) inside the function
/// that starts at `owner`.
pub fn check_decision(image: &QvmImage, pc: usize, owner: usize) -> Result<usize, String> {
    let mut function_entry = pc;
    let mut found = false;
    while function_entry >= 1 {
        function_entry -= 1;
        if opcode_at(image, function_entry) == Some(QvmOpcode::Enter as u8) {
            found = true;
            break;
        }
        if function_entry == 0 {
            break;
        }
    }
    if pc == 0 || !found || function_entry != owner {
        return Err("visibility decision is outside its original function".to_string());
    }
    let opcode = opcode_at(image, pc);
    let conditional = opcode.map_or(false, |opcode| {
        opcode >= QvmOpcode::Eq as u8 && opcode <= QvmOpcode::Gef as u8
    });
    if opcode.is_none() || !conditional {
        return Err("visibility decision is outside its original function".to_string());
    }
    Ok(pc)
}

/// `argument`.
pub fn check_argument(index: i64) -> Result<usize, String> {
    if index < 0 || (index as usize) >= QVM_MAX_PRIVATE_ARGUMENT_WORDS {
        return Err("source argument exceeds the private invocation extent".to_string());
    }
    Ok(index as usize)
}

/// `word`: aligned word inside a `bytes`-sized record.
pub fn check_word(offset: i64, bytes: i64) -> Result<i64, String> {
    if offset < 0 || offset % 4 != 0 || offset + 4 > bytes {
        return Err("source word exceeds its record or is unaligned".to_string());
    }
    Ok(offset)
}

/// `integer`: signed 32-bit.
pub fn check_integer(value: i64) -> Result<i32, String> {
    if value < -0x8000_0000 || value > 0x7fff_ffff {
        return Err("expected original int32".to_string());
    }
    Ok(value as i32)
}

/// Held-weapon frame: entry, frame bytes, and gun refEntity
/// window (`gun >= 8` and `gun + REF_ENTITY_BYTES <= frame`).
pub fn check_held_weapon(
    image: &QvmImage,
    held_entry: usize,
    gun: i64,
) -> Result<(usize, usize), String> {
    let frame = image
        .instructions
        .get(held_entry)
        .map(|instruction| instruction.operand)
        .ok_or_else(|| "held weapon entry disappeared".to_string())?;
    if opcode_at(image, held_entry) != Some(QvmOpcode::Enter as u8) {
        return Err("held weapon entry disappeared".to_string());
    }
    check_word(gun, frame as i64)?;
    if gun < 8 || gun + QVM_REF_ENTITY_BYTES as i64 > frame as i64 {
        return Err("held weapon refEntity exceeds the original local frame".to_string());
    }
    Ok((held_entry, frame as usize))
}

/// View branch: entry, decision PC, and the taken direction.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PresentationView {
    pub entry: usize,
    pub decision: usize,
    pub taken: bool,
}

/// Warning branch: entry, state word, and int32 states.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PresentationWarning {
    pub entry: usize,
    pub state: i64,
    pub none_state: i32,
    pub low_state: i32,
    pub empty_state: i32,
}

/// Held-weapon branch: entry, gun refEntity word, and arguments.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PresentationHeld {
    pub entry: usize,
    pub gun: i64,
    pub parent_argument: usize,
    pub state_argument: usize,
    pub entity_argument: usize,
    pub entity_number_offset: i64,
}

/// One status ammo region.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatusAmmoRegion {
    pub entry: usize,
    pub join: usize,
}

/// One status entry: a function or a region with its decision.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StatusEntry {
    Function(usize),
    Region {
        entry: usize,
        decision: usize,
        taken: bool,
        ammo: Vec<StatusAmmoRegion>,
    },
}

impl StatusEntry {
    fn entry(&self) -> usize {
        match self {
            StatusEntry::Function(entry) => *entry,
            StatusEntry::Region { entry, .. } => *entry,
        }
    }
}

/// Validated equipment presentation (`readQvmEquipmentPresentation`
/// assembly): HUD, view, warning, held, and status interfaces.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EquipmentPresentationProfile {
    pub hud: usize,
    pub view: PresentationView,
    pub warning: PresentationWarning,
    pub held: PresentationHeld,
    pub status: Vec<StatusEntry>,
}

/// `readQvmEquipmentPresentation` loader assembly: `cgame`
/// role/profile gate, entry/decision/argument/word kernels, the
/// held-weapon frame, status functions/regions (ammo regions
/// qualified under their owners), and the ownership overlap
/// check.
#[allow(clippy::too_many_arguments)]
pub fn validate_equipment_presentation(
    is_cgame: bool,
    profile_matches: bool,
    image: &QvmImage,
    hud: usize,
    view_entry: usize,
    view_decision: usize,
    view_taken: bool,
    warning_entry: usize,
    warning_state: i64,
    warning_none: i64,
    warning_low: i64,
    warning_empty: i64,
    held_entry: usize,
    held_gun: i64,
    held_parent_argument: i64,
    held_state_argument: i64,
    held_entity_argument: i64,
    held_entity_number_offset: i64,
    status: &[StatusEntry],
) -> Result<EquipmentPresentationProfile, String> {
    if !is_cgame || !profile_matches {
        return Err("equipment presentation requires the declared cgame ABI".to_string());
    }
    check_entry(image, hud)?;
    check_entry(image, view_entry)?;
    check_decision(image, view_decision, view_entry)?;
    check_entry(image, warning_entry)?;
    let warning_bytes =
        (image.data_length + image.literal_length + image.bss_length) as i64;
    let warning_state = check_word(warning_state, warning_bytes)?;
    check_entry(image, held_entry)?;
    let (held_entry, _frame) = check_held_weapon(image, held_entry, held_gun)?;
    let warning = PresentationWarning {
        entry: warning_entry,
        state: warning_state,
        none_state: check_integer(warning_none)?,
        low_state: check_integer(warning_low)?,
        empty_state: check_integer(warning_empty)?,
    };
    let held = PresentationHeld {
        entry: held_entry,
        gun: held_gun,
        parent_argument: check_argument(held_parent_argument)?,
        state_argument: check_argument(held_state_argument)?,
        entity_argument: check_argument(held_entity_argument)?,
        entity_number_offset: check_word(
            held_entity_number_offset,
            image.allocated_data_length,
        )?,
    };
    let instructions = crate::qvm_primary_player::region_instructions(image);
    let mut owned_status: Vec<StatusEntry> = Vec::new();
    for entry in status {
        match entry {
            StatusEntry::Function(function) => {
                check_entry(image, *function)?;
                owned_status.push(StatusEntry::Function(*function));
            }
            StatusEntry::Region {
                entry,
                decision,
                taken,
                ammo,
            } => {
                check_entry(image, *entry)?;
                check_decision(image, *decision, *entry)?;
                for region in ammo {
                    crate::qvm_regions::qualify_qvm_region(
                        &instructions,
                        *entry,
                        region.entry,
                        region.join,
                    )?;
                }
                owned_status.push(StatusEntry::Region {
                    entry: *entry,
                    decision: *decision,
                    taken: *taken,
                    ammo: ammo.clone(),
                });
            }
        }
    }
    let mut entries = vec![hud, warning_entry, held_entry, view_entry];
    entries.extend(owned_status.iter().map(StatusEntry::entry));
    let distinct = entries.len()
        - entries
            .iter()
            .collect::<std::collections::HashSet<_>>()
            .len();
    if distinct != 0 || owned_status.is_empty() {
        return Err(
            "equipment interfaces overlap original function ownership or omit status".to_string(),
        );
    }
    Ok(EquipmentPresentationProfile {
        hud,
        view: PresentationView {
            entry: view_entry,
            decision: view_decision,
            taken: view_taken,
        },
        warning,
        held,
        status: owned_status,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn instruction(opcode: QvmOpcode, operand: i32) -> crate::qvm_image::QvmInstruction {
        crate::qvm_image::QvmInstruction {
            byte_offset: 0,
            opcode: opcode as u8,
            operand_width: 4,
            operand,
        }
    }

    fn fixture() -> QvmImage {
        QvmImage {
            instructions: vec![
                instruction(QvmOpcode::Enter, 512), // 0 owner
                instruction(QvmOpcode::Eq, 0),      // 1 conditional decision
                instruction(QvmOpcode::Enter, 512), // 2 held entry
            ],
            code_offset: 0,
            code_length: 0,
            initialized_data: Vec::new(),
            data_length: 0,
            literal_length: 0,
            bss_length: 0,
            allocated_data_length: 1,
            data_mask: 0,
        }
    }

    #[test]
    fn presentation_kernels() {
        let img = fixture();
        assert_eq!(check_entry(&img, 0).unwrap(), 0);
        assert!(check_entry(&img, 1).is_err());
        assert_eq!(check_decision(&img, 1, 0).unwrap(), 1);
        assert!(check_decision(&img, 1, 2).is_err());
        assert!(check_argument(5).is_ok());
        assert!(check_argument(62).is_err());
        assert_eq!(check_word(8, 512).unwrap(), 8);
        assert!(check_word(6, 512).is_err());
        assert!(check_word(510, 512).is_err());
        assert_eq!(check_integer(-5).unwrap(), -5);
        assert!(check_integer(0x8000_0001).is_err());
        assert_eq!(check_held_weapon(&img, 2, 8).unwrap(), (2, 512));
        assert!(check_held_weapon(&img, 2, 4).is_err());
        assert!(check_held_weapon(&img, 1, 8).is_err());
    }
}
