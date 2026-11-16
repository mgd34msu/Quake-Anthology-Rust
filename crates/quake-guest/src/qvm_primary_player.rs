// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM primary player profile validation.
//! Port of the validation helpers in
//! `src/compat/qvm/primary-player-profile.ts`: ranged integers,
//! aligned words, entries, layout strides, and pointer paths.

use crate::qvm_image::{QvmImage, QvmOpcode, QVM_MAX_PRIVATE_ARGUMENT_WORDS};
use crate::qvm_player_record::qvm_player_state_bytes;
use crate::qvm_shared_entity::qvm_shared_entity_bytes;
use crate::qvm_user_command::QvmAbiProfile;

/// `integer`: ranged value.
pub fn ranged_integer(value: i64, minimum: i64, maximum: i64) -> Result<i64, String> {
    if value < minimum {
        return Err(format!("value below {minimum}"));
    }
    if value > maximum {
        return Err("value exceeds its source range".to_string());
    }
    Ok(value)
}

/// `aligned`: aligned word inside `bytes` with `size` extent.
pub fn aligned_word(value: i64, bytes: i64, size: i64) -> Result<i64, String> {
    ranged_integer(value, 0, bytes - size)?;
    if value % 4 != 0 {
        return Err("source word is unaligned".to_string());
    }
    Ok(value)
}

/// `entry`: original function entry.
pub fn check_entry(image: &QvmImage, value: usize) -> Result<usize, String> {
    if image.instructions.get(value).map_or(false, |instruction| {
        instruction.opcode == QvmOpcode::Enter as u8
    }) {
        Ok(value)
    } else {
        Err("not an original function entry".to_string())
    }
}

/// `layout`: entity/client strides bounded by shared-entity and
/// player-state minima and the allocated data length, aligned.
pub fn layout_strides(
    entity_stride: i64,
    client_stride: i64,
    allocated: usize,
    abi_profile: QvmAbiProfile,
) -> Result<(i64, i64), String> {
    ranged_integer(
        entity_stride,
        qvm_shared_entity_bytes(abi_profile) as i64,
        allocated as i64,
    )?;
    ranged_integer(
        client_stride,
        qvm_player_state_bytes(abi_profile) as i64,
        allocated as i64,
    )?;
    if entity_stride % 4 != 0 || client_stride % 4 != 0 {
        return Err("source record strides must be aligned".to_string());
    }
    Ok((entity_stride, client_stride))
}

/// Pointer path alignment: offset and indirections use aligned words.
pub fn pointer_path(offset: i64, indirections: &[i64]) -> Result<(), String> {
    if offset % 4 != 0 || indirections.iter().any(|value| value % 4 != 0) {
        return Err("source pointer path must use aligned words".to_string());
    }
    Ok(())
}

/// Argument pointer index bound.
pub fn argument_index(index: i64) -> Result<usize, String> {
    let value = ranged_integer(index, 0, QVM_MAX_PRIVATE_ARGUMENT_WORDS as i64 - 1)?;
    Ok(value as usize)
}

// ---------------------------------------------------------------------
// Digest-gated reader layer (`primary-player-profile.ts` entries).
// ---------------------------------------------------------------------

use std::collections::HashSet;

use crate::qvm_regions::{qualify_qvm_region, qualify_qvm_region_evaluation};

/// `readQvmPrimaryInput` entries: the five original movement entries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PrimaryInputEntries {
    pub client_think: usize,
    pub run_client: usize,
    pub client_spawn: usize,
    pub move_entry: usize,
    pub slice: usize,
}

/// Validate the five input entries against the QVM image. Each entry
/// must be an original `OP_ENTER` in the `qagame` image (TS `entry`).
pub fn validate_primary_input_entries(
    image: &QvmImage,
    entries: &PrimaryInputEntries,
) -> Result<(), String> {
    for entry in [
        entries.client_think,
        entries.run_client,
        entries.client_spawn,
        entries.move_entry,
        entries.slice,
    ] {
        check_entry(image, entry)?;
    }
    Ok(())
}

/// `readQvmPrimaryWeapons`: one weapon selection pair (`value`, `item`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct WeaponSelection {
    pub value: i64,
    pub item: &'static str,
}

/// Digest gate: the decoded selection must exactly match the source
/// item catalog (`catalog` is the `weapon`/`item` pairs from the
/// artifact, mirroring the TS digest comparison). Fails closed with
/// the TS text when the length, uniqueness, or membership differ.
pub fn validate_weapon_selection_digest(
    selection: &[WeaponSelection],
    catalog: Option<&[(i64, &'static str)]>,
) -> Result<(), String> {
    let mut values = HashSet::new();
    let mut items = HashSet::new();
    for entry in selection {
        if !values.insert(entry.value) || !items.insert(entry.item) {
            return Err("weapon selection repeats source values or identities".to_string());
        }
    }
    if let Some(catalog) = catalog {
        if selection.len() != catalog.len() || values.len() != catalog.len() {
            return Err("weapon selection differs from the original item catalog".to_string());
        }
        for entry in selection {
            if !catalog
                .iter()
                .any(|(weapon, item)| *weapon == entry.value && *item == entry.item)
            {
                return Err("weapon selection differs from the original item catalog".to_string());
            }
        }
    }
    Ok(())
}

/// Drop-ammo indexing bound (`drop.ammo + value * 4 + 4` must fit the
/// declared client stride for every selected weapon value).
pub fn validate_drop_ammo_indexing(
    ammo: Option<i64>,
    selection: &[WeaponSelection],
    client_stride: i64,
) -> Result<(), String> {
    if let Some(ammo) = ammo {
        for entry in selection {
            if ammo + entry.value * 4 + 4 > client_stride {
                return Err(
                    "original drop ammo indexing exceeds its declared client record".to_string(),
                );
            }
        }
    }
    Ok(())
}

/// Give-completion check: `weapons`/`ammo` must be comparison PCs owned
/// by the `give` entry frame (TS `give completion is not an original decision`).
pub fn validate_give_completion(
    image: &QvmImage,
    give_entry: usize,
    weapons: usize,
    ammo: usize,
) -> Result<(), String> {
    for pc in [weapons, ammo] {
        let opcode = image
            .instructions
            .get(pc)
            .map(|instruction| instruction.opcode);
        let mut owner = pc as i64;
        while owner >= 0 {
            match image
                .instructions
                .get(owner as usize)
                .map(|instruction| instruction.opcode)
            {
                Some(op) if op == QvmOpcode::Enter as u8 => break,
                _ => owner -= 1,
            }
        }
        let bad = owner as usize != give_entry
            || opcode.is_none()
            || !(QvmOpcode::Eq as u8..=QvmOpcode::Gef as u8).contains(&opcode.unwrap())
            || pc <= give_entry;
        if bad {
            return Err("give completion is not an original decision".to_string());
        }
    }
    Ok(())
}

/// Primary weapon interfaces must own distinct functions (TS
/// `primary weapon interfaces overlap original function ownership`).
pub fn validate_weapon_entry_ownership(entries: &[usize]) -> Result<(), String> {
    let mut seen = HashSet::new();
    for entry in entries {
        if !seen.insert(entry) {
            return Err(
                "primary weapon interfaces overlap original function ownership".to_string(),
            );
        }
    }
    Ok(())
}

/// Convert image instructions to the region instruction view
/// (`qvm_regions::QvmInstruction` drops `byte_offset` only).
pub fn region_instructions(image: &QvmImage) -> Vec<crate::qvm_regions::QvmInstruction> {
    image
        .instructions
        .iter()
        .map(|instruction| crate::qvm_regions::QvmInstruction {
            opcode: instruction.opcode,
            operand: instruction.operand,
            operand_width: instruction.operand_width,
        })
        .collect()
}

/// Region qualification legs reused by the weapon reader: slice to
/// locomotion, damage stop, delay/teleport evaluations, give/drop
/// regions (TS `qualifyQvmRegion*` calls). Returns the first failure.
#[allow(clippy::too_many_arguments)]
pub fn qualify_weapon_regions(
    image: &QvmImage,
    slice: usize,
    locomotion: (usize, usize),
    damage: (usize, usize, usize),
    delay: (usize, crate::qvm_regions::QvmRegionEvaluation),
    teleport: (usize, crate::qvm_regions::QvmRegionEvaluation),
    teleport_objectives: (usize, crate::qvm_regions::QvmRegionEvaluation),
    give: (usize, usize, usize),
    drop: (usize, usize, usize),
) -> Result<(), String> {
    let instructions = region_instructions(image);
    qualify_qvm_region(&instructions, slice, locomotion.0, locomotion.1)?;
    qualify_qvm_region(&instructions, damage.0, damage.1, damage.2)?;
    qualify_qvm_region_evaluation(&instructions, delay.0, &delay.1, false)?;
    qualify_qvm_region_evaluation(&instructions, teleport.0, &teleport.1, false)?;
    qualify_qvm_region_evaluation(
        &instructions,
        teleport_objectives.0,
        &teleport_objectives.1,
        false,
    )?;
    qualify_qvm_region(&instructions, give.0, give.1, give.2)?;
    qualify_qvm_region(&instructions, drop.0, drop.1, drop.2)?;
    Ok(())
}

/// Region input shape gate (TS `source effect region inputs differ
/// from the primary player ABI`): delay has one input + result;
/// teleport regions have no inputs.
pub fn validate_effect_region_inputs(
    delay_inputs: usize,
    delay_has_result: bool,
    teleport_region_inputs: usize,
    teleport_objectives_inputs: usize,
) -> Result<(), String> {
    if delay_inputs != 1
        || !delay_has_result
        || teleport_region_inputs != 0
        || teleport_objectives_inputs != 0
    {
        return Err("source effect region inputs differ from the primary player ABI".to_string());
    }
    Ok(())
}

/// Combat flag overlap gate: each flag map must hold unique single-bit
/// masks (TS `source combat flags overlap`).
pub fn validate_combat_flags(flags: &[i64]) -> Result<(), String> {
    let mut seen = HashSet::new();
    for flag in flags {
        let mask = ranged_integer(*flag, 1, 0xffff_ffff)?;
        if (mask & (mask - 1)) != 0 {
            return Err("expected an individual source flag".to_string());
        }
        if !seen.insert(mask) {
            return Err("source combat flags overlap".to_string());
        }
    }
    Ok(())
}

/// Private combat field bound: must not overlap the public entity ABI.
pub fn validate_private_combat_field(
    offset: i64,
    entity_stride: i64,
    abi_profile: QvmAbiProfile,
) -> Result<i64, String> {
    let offset = aligned_word(offset, entity_stride, 4)?;
    if offset < qvm_shared_entity_bytes(abi_profile) as i64 {
        return Err("private field overlaps the public entity ABI".to_string());
    }
    Ok(offset)
}

/// End of the function owning `entry` (`functionEnd` in
/// `mod-weapon-stage.ts`): the next original `OP_ENTER`.
pub fn function_end(image: &QvmImage, entry: usize) -> Result<usize, String> {
    if !matches!(
        image.instructions.get(entry).map(|instruction| instruction.opcode),
        Some(opcode) if opcode == QvmOpcode::Enter as u8
    ) {
        return Err("QVM weapon entry is not an original function".to_string());
    }
    let mut end = entry + 1;
    while end < image.instructions.len()
        && image.instructions[end].opcode != QvmOpcode::Enter as u8
    {
        end += 1;
    }
    Ok(end)
}

/// One weapon predicate (`predicates` in `mod-weapon-stage.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WeaponPredicate {
    pub instruction: usize,
    pub unselected: bool,
}

/// `validateQvmWeaponDispatcher` in `mod-weapon-stage.ts`:
/// predicates must be distinct conditionals inside the
/// dispatcher; the stage must declare decisions and settlement.
pub fn validate_weapon_dispatcher(
    dispatcher_entry: usize,
    request_entry: usize,
    request_argument: i64,
    predicates: &[WeaponPredicate],
    settled_count: usize,
    accepted_count: usize,
    image: &QvmImage,
) -> Result<(), String> {
    let end = function_end(image, dispatcher_entry)?;
    let mut seen = HashSet::new();
    for predicate in predicates {
        let opcode = image
            .instructions
            .get(predicate.instruction)
            .map(|instruction| instruction.opcode);
        let conditional = opcode.map_or(false, |opcode| {
            opcode >= QvmOpcode::Eq as u8 && opcode <= QvmOpcode::Gef as u8
        });
        if predicate.instruction <= dispatcher_entry
            || predicate.instruction >= end
            || !seen.insert(predicate.instruction)
            || opcode.is_none()
            || !conditional
        {
            return Err(
                "QVM weapon predicate is not a distinct conditional in its original dispatcher"
                    .to_string(),
            );
        }
    }
    function_end(image, request_entry)?;
    if predicates.is_empty()
        || settled_count == 0
        || accepted_count == 0
        || !(0..QVM_MAX_PRIVATE_ARGUMENT_WORDS as i64).contains(&request_argument)
    {
        return Err("QVM weapon stage lacks its original decisions or settlement state".to_string());
    }
    Ok(())
}

/// Named-grant local frame (`give.named` in
/// `primary-player-profile.ts`): offset at least 8, aligned,
/// and inside the `give` function frame.
pub fn check_named_grant_frame(offset: usize, frame: usize) -> Result<usize, String> {
    if offset < 8 || offset % 4 != 0 || offset + 4 > frame {
        return Err("named grant local exceeds its original function frame".to_string());
    }
    Ok(offset)
}

/// Intermission list (`readQvmPrimaryInput` in
/// `primary-player-profile.ts`): declared integers as read
/// (unbounded SaveReader integers).
pub fn validate_intermission(values: &[i64]) -> Result<Vec<i64>, String> {
    Ok(values.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::qvm_image::QvmInstruction;

    fn fixture() -> QvmImage {
        QvmImage {
            instructions: vec![QvmInstruction {
                byte_offset: 0,
                opcode: QvmOpcode::Enter as u8,
                operand_width: 4,
                operand: 8,
            }],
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
    fn reader_layer_gates() {
        let selection = vec![
            WeaponSelection {
                value: 1,
                item: "w1",
            },
            WeaponSelection {
                value: 2,
                item: "w2",
            },
        ];
        let catalog = [(1i64, "w1"), (2i64, "w2")];
        assert!(validate_weapon_selection_digest(&selection, Some(&catalog)).is_ok());
        assert!(validate_weapon_selection_digest(&selection, Some(&[(1i64, "w1")])).is_err());
        let repeated = vec![
            WeaponSelection {
                value: 1,
                item: "w1",
            },
            WeaponSelection {
                value: 1,
                item: "w2",
            },
        ];
        assert!(validate_weapon_selection_digest(&repeated, None).is_err());
        assert!(validate_drop_ammo_indexing(Some(100), &selection, 116).is_ok());
        assert!(validate_drop_ammo_indexing(Some(100), &selection, 100).is_err());
        assert!(validate_weapon_entry_ownership(&[0, 1, 2]).is_ok());
        assert!(validate_weapon_entry_ownership(&[0, 1, 0]).is_err());
        assert!(validate_effect_region_inputs(1, true, 0, 0).is_ok());
        assert!(validate_effect_region_inputs(0, true, 0, 0).is_err());
        assert!(validate_combat_flags(&[1, 2, 4]).is_ok());
        assert!(validate_combat_flags(&[1, 3]).is_err());
        assert!(validate_combat_flags(&[1, 1]).is_err());
        let image = fixture();
        let entries = PrimaryInputEntries {
            client_think: 0,
            run_client: 0,
            client_spawn: 0,
            move_entry: 0,
            slice: 0,
        };
        assert!(validate_primary_input_entries(&image, &entries).is_ok());
        let bad = PrimaryInputEntries {
            client_think: 0,
            run_client: 1,
            client_spawn: 0,
            move_entry: 0,
            slice: 0,
        };
        assert!(validate_primary_input_entries(&image, &bad).is_err());
        assert!(validate_private_combat_field(516, 4096, QvmAbiProfile::Modern).is_ok());
        assert!(validate_private_combat_field(512, 4096, QvmAbiProfile::Modern).is_err());
        let mut give_image = fixture();
        give_image.instructions = vec![
            QvmInstruction {
                byte_offset: 0,
                opcode: QvmOpcode::Enter as u8,
                operand_width: 4,
                operand: 32,
            },
            QvmInstruction {
                byte_offset: 4,
                opcode: QvmOpcode::Const as u8,
                operand_width: 4,
                operand: 0,
            },
            QvmInstruction {
                byte_offset: 8,
                opcode: QvmOpcode::Eq as u8,
                operand_width: 4,
                operand: 1,
            },
        ];
        assert!(validate_give_completion(&give_image, 0, 2, 2).is_ok());
        assert!(validate_give_completion(&give_image, 0, 0, 2).is_err());
    }

    #[test]
    fn player_profile_helpers() {
        assert_eq!(ranged_integer(5, 0, 10).unwrap(), 5);
        assert!(ranged_integer(11, 0, 10).is_err());
        assert_eq!(aligned_word(4, 512, 4).unwrap(), 4);
        assert!(aligned_word(6, 512, 4).is_err());
        assert!(check_entry(&fixture(), 0).is_ok());
        assert!(check_entry(&fixture(), 1).is_err());
        assert!(layout_strides(516, 468, 4096, QvmAbiProfile::Modern).is_ok());
        assert!(layout_strides(512, 468, 4096, QvmAbiProfile::Modern).is_err());
        assert!(layout_strides(517, 468, 4096, QvmAbiProfile::Modern).is_err());
        assert!(pointer_path(0, &[4, 8]).is_ok());
        assert!(pointer_path(2, &[]).is_err());
        assert_eq!(argument_index(61).unwrap(), 61);
        assert!(argument_index(62).is_err());
    }
}
