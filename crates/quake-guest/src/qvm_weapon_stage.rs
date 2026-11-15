// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM weapon dispatcher validation.
//! Port of `src/compat/qvm/mod-weapon-stage.ts`
//! (`validateQvmWeaponDispatcher`, `functionEnd`): predicates must be
//! distinct conditionals inside the original dispatcher function.

use crate::qvm_image::{QvmImage, QvmOpcode, QVM_MAX_PRIVATE_ARGUMENT_WORDS};
use std::collections::HashSet;

/// Dispatcher/stage declaration subset (counts model the required lists).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QvmWeaponDispatcher {
    pub entry: usize,
    pub request_entry: usize,
    pub predicate_count: usize,
    pub settled_count: usize,
    pub accepted_count: usize,
    pub request_argument: i32,
}

/// `functionEnd`: first OP_ENTER after the entry (entry must be one).
pub fn function_end(image: &QvmImage, entry: usize) -> Result<usize, String> {
    let is_enter = image
        .instructions
        .get(entry)
        .map(|instruction| instruction.opcode == QvmOpcode::Enter as u8)
        .unwrap_or(false);
    if !is_enter {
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

/// `validateQvmWeaponDispatcher`.
pub fn validate_qvm_weapon_dispatcher(
    stage: &QvmWeaponDispatcher,
    predicates: &[usize],
    image: &QvmImage,
) -> Result<(), String> {
    let end = function_end(image, stage.entry)?;
    let mut seen = HashSet::new();
    for &index in predicates {
        let instruction = image.instructions.get(index);
        let is_conditional = instruction
            .map(|instruction| {
                (QvmOpcode::Eq as u8..=QvmOpcode::Gef as u8).contains(&instruction.opcode)
            })
            .unwrap_or(false);
        if index <= stage.entry
            || index >= end
            || !seen.insert(index)
            || !is_conditional
        {
            return Err("QVM weapon predicate is not a distinct conditional in its original dispatcher".to_string());
        }
    }
    function_end(image, stage.request_entry)?;
    if stage.predicate_count == 0
        || stage.settled_count == 0
        || stage.accepted_count == 0
        || stage.request_argument < 0
        || (stage.request_argument as usize) >= QVM_MAX_PRIVATE_ARGUMENT_WORDS
    {
        return Err("QVM weapon stage lacks its original decisions or settlement state".to_string());
    }
    Ok(())
}

/// `validateQvmWeaponStage` continuation half: the continuation entry
/// and branch, distinct predicates, the return-edge walk, and the
/// ordered no-argument original calls.
pub fn validate_qvm_weapon_continuation(
    continuation_entry: usize,
    continuation_instruction: usize,
    original_taken: bool,
    when_count: usize,
    predicates: &[usize],
    calls: &[(usize, usize)],
    dispatcher_entry: usize,
    image: &QvmImage,
) -> Result<(), String> {
    let limit = function_end(image, continuation_entry)?;
    if when_count == 0 {
        return Err("QVM weapon continuation lacks its source mode conditions".to_string());
    }
    let branch = image.instructions.get(continuation_instruction);
    let mut decisions = HashSet::new();
    decisions.insert(continuation_instruction);
    for &index in predicates {
        let instruction = image.instructions.get(index);
        let is_conditional = instruction
            .map(|instruction| (QvmOpcode::Eq as u8..=QvmOpcode::Gef as u8).contains(&instruction.opcode))
            .unwrap_or(false);
        if index <= continuation_entry || index >= limit || !decisions.insert(index) || !is_conditional {
            return Err("QVM weapon continuation predicate is not a distinct original conditional".to_string());
        }
    }
    let branch = match branch {
        Some(instruction)
            if (QvmOpcode::Eq as u8..=QvmOpcode::Gef as u8).contains(&instruction.opcode)
                && instruction.operand_width == 4 =>
        {
            instruction
        }
        _ => return Err("QVM weapon continuation lacks an original conditional boundary".to_string()),
    };
    if continuation_instruction <= continuation_entry || continuation_instruction >= limit {
        return Err("QVM weapon continuation lacks an original conditional boundary".to_string());
    }
    let mut pc = if original_taken {
        continuation_instruction + 1
    } else {
        branch.operand as usize
    };
    let mut visited = HashSet::new();
    loop {
        if pc <= continuation_entry || pc >= limit || !visited.insert(pc) {
            return Err("QVM weapon continuation does not take an original return edge".to_string());
        }
        let instruction = image.instructions.get(pc);
        match instruction.map(|instruction| instruction.opcode) {
            Some(op) if op == QvmOpcode::Leave as u8 => break,
            Some(op) if op == QvmOpcode::Push as u8 => pc += 1,
            Some(op) if op == QvmOpcode::Const as u8 => {
                let next = image.instructions.get(pc + 1).map(|instruction| instruction.opcode);
                if next == Some(QvmOpcode::Jump as u8) {
                    pc = instruction.unwrap().operand as usize;
                } else {
                    return Err("QVM weapon continuation return edge has source side effects".to_string());
                }
            }
            _ => return Err("QVM weapon continuation return edge has source side effects".to_string()),
        }
    }
    let mut previous = continuation_instruction;
    for &(instruction_index, call_entry) in calls {
        let target = if instruction_index == 0 {
            None
        } else {
            image.instructions.get(instruction_index - 1)
        };
        let target_is_const = target.map(|instruction| instruction.opcode == QvmOpcode::Const as u8).unwrap_or(false);
        let target_matches = target.map(|instruction| instruction.operand == call_entry as i32).unwrap_or(false);
        let is_call = image
            .instructions
            .get(instruction_index)
            .map(|instruction| instruction.opcode == QvmOpcode::Call as u8)
            .unwrap_or(false);
        if instruction_index <= previous
            || instruction_index >= limit
            || !is_call
            || !target_is_const
            || !target_matches
        {
            return Err("QVM weapon continuation differs from its ordered original no-argument calls".to_string());
        }
        function_end(image, call_entry)?;
        previous = instruction_index;
    }
    if !calls.iter().any(|(_, entry)| *entry == dispatcher_entry) {
        return Err("QVM continuation omits its original weapon dispatcher".to_string());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::qvm_image::QvmInstruction;

    fn fixture() -> QvmImage {
        let mut instructions: Vec<QvmInstruction> = (0..8)
            .map(|index| QvmInstruction {
                byte_offset: index * 5,
                opcode: QvmOpcode::Enter as u8,
                operand_width: 4,
                operand: 0,
            })
            .collect();
        instructions[1].opcode = QvmOpcode::Eq as u8;
        instructions[2].opcode = QvmOpcode::Ne as u8;
        instructions[5].opcode = QvmOpcode::Push as u8;
        QvmImage {
            instructions,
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

    fn dispatcher() -> QvmWeaponDispatcher {
        QvmWeaponDispatcher {
            entry: 0,
            request_entry: 4,
            predicate_count: 2,
            settled_count: 1,
            accepted_count: 1,
            request_argument: 3,
        }
    }

    #[test]
    fn function_ends_at_next_entry() {
        let image = fixture();
        assert_eq!(function_end(&image, 0).unwrap(), 3);
        assert!(function_end(&image, 1).is_err());
    }

    #[test]
    fn dispatcher_accepts_distinct_conditionals() {
        assert!(validate_qvm_weapon_dispatcher(&dispatcher(), &[1, 2], &fixture()).is_ok());
        // Duplicate, out-of-range, and non-conditional predicates fail.
        assert!(validate_qvm_weapon_dispatcher(&dispatcher(), &[1, 1], &fixture()).is_err());
        assert!(validate_qvm_weapon_dispatcher(&dispatcher(), &[5], &fixture()).is_err());
        assert!(validate_qvm_weapon_dispatcher(&dispatcher(), &[0], &fixture()).is_err());
    }

    fn continuation_instructions() -> Vec<QvmInstruction> {
        // 0: dispatcher entry, 1: continuation entry, 2: branch (Eq → 3),
        // 3: leave, 4: const 0, 5: call, 6: next function entry (limit).
        vec![
            QvmInstruction { byte_offset: 0, opcode: QvmOpcode::Enter as u8, operand_width: 4, operand: 0 },
            QvmInstruction { byte_offset: 5, opcode: QvmOpcode::Enter as u8, operand_width: 4, operand: 0 },
            QvmInstruction { byte_offset: 10, opcode: QvmOpcode::Eq as u8, operand_width: 4, operand: 3 },
            QvmInstruction { byte_offset: 15, opcode: QvmOpcode::Leave as u8, operand_width: 4, operand: 0 },
            QvmInstruction { byte_offset: 20, opcode: QvmOpcode::Const as u8, operand_width: 4, operand: 0 },
            QvmInstruction { byte_offset: 25, opcode: QvmOpcode::Call as u8, operand_width: 4, operand: 0 },
            QvmInstruction { byte_offset: 30, opcode: QvmOpcode::Enter as u8, operand_width: 4, operand: 0 },
        ]
        .into_iter()
        .collect()
    }

    #[test]
    fn continuation_accepts_original_walk_and_calls() {
        let image = QvmImage {
            instructions: continuation_instructions(),
            code_offset: 0,
            code_length: 0,
            initialized_data: Vec::new(),
            data_length: 0,
            literal_length: 0,
            bss_length: 0,
            allocated_data_length: 1,
            data_mask: 0,
        };
        // Walk: branch at 2 → leave at 3; call at 5 via const 0 at 4.
        assert!(validate_qvm_weapon_continuation(1, 2, true, 1, &[], &[(5, 0)], 0, &image).is_ok());
        // Empty calls omit the dispatcher call completely.
        assert!(validate_qvm_weapon_continuation(1, 2, true, 1, &[], &[], 0, &image).is_err());
        // when-count zero fails before any walk.
        assert!(validate_qvm_weapon_continuation(1, 2, true, 0, &[], &[(5, 0)], 0, &image).is_err());
        // Predicate at 3 is a leave, not a conditional.
        assert!(validate_qvm_weapon_continuation(1, 2, true, 1, &[3], &[(5, 0)], 0, &image).is_err());
    }

    #[test]
    fn continuation_rejects_side_effects() {
        let mut instructions = continuation_instructions();
        instructions[3].opcode = QvmOpcode::Add as u8;
        let image = QvmImage {
            instructions,
            code_offset: 0,
            code_length: 0,
            initialized_data: Vec::new(),
            data_length: 0,
            literal_length: 0,
            bss_length: 0,
            allocated_data_length: 1,
            data_mask: 0,
        };
        assert!(validate_qvm_weapon_continuation(1, 2, true, 1, &[], &[(5, 0)], 0, &image).is_err());
    }

    #[test]
    fn dispatcher_requires_decisions_and_settlement() {
        let mut empty = dispatcher();
        empty.predicate_count = 0;
        assert!(validate_qvm_weapon_dispatcher(&empty, &[1, 2], &fixture()).is_err());
        let mut bad_arg = dispatcher();
        bad_arg.request_argument = 62;
        assert!(validate_qvm_weapon_dispatcher(&bad_arg, &[1, 2], &fixture()).is_err());
    }
}
