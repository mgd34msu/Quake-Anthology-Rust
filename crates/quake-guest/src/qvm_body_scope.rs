// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM body-call qualification.
//! Port of `src/compat/qvm/body-scope.ts` (`qualifyQvmBodyCalls`): a declared
//! body helper owns only its direct calls inside the matched original player
//! function — arguments must fit the private-argument ABI, both entries must
//! be `OP_ENTER`, and each qualified call is exactly `Const <mesh> ; Call`.

use crate::qvm_image::{QvmImage, QvmOpcode, QVM_MAX_PRIVATE_ARGUMENT_WORDS};
use std::collections::BTreeMap;

/// Anatomical part.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QvmBodyPart {
    Body,
    Lower,
    Upper,
    Head,
}

/// Declared body: the original player function and its mesh helper.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QvmBodyDeclaration {
    pub player_entry: usize,
    pub player_argument: i64,
    pub mesh_entry: i64,
    pub mesh_entity_argument: i64,
    pub mesh_state_argument: i64,
    pub shader_offset: i64,
    pub parts: Option<Vec<(i64, QvmBodyPart)>>,
}

/// `qualifyQvmBodyCalls`: map each qualified instruction index to its part.
pub fn qualify_qvm_body_calls(
    image: &QvmImage,
    body: &QvmBodyDeclaration,
) -> Result<BTreeMap<usize, QvmBodyPart>, String> {
    let instructions = &image.instructions;
    let arguments = [
        body.player_argument,
        body.mesh_entity_argument,
        body.mesh_state_argument,
    ];
    if arguments.iter().any(|&argument| {
        argument < 0 || (argument as usize) >= QVM_MAX_PRIVATE_ARGUMENT_WORDS
    }) || body.shader_offset != 112
    {
        return Err("Source body arguments differ from the original refEntity ABI".to_string());
    }
    let opcode_at = |index: usize| -> Option<u8> { instructions.get(index).map(|i| i.opcode) };
    if opcode_at(body.player_entry) != Some(QvmOpcode::Enter as u8)
        || opcode_at(body.mesh_entry as usize) != Some(QvmOpcode::Enter as u8)
    {
        return Err("Source body scope requires original function entries".to_string());
    }
    let mut end = body.player_entry + 1;
    while end < instructions.len() && opcode_at(end) != Some(QvmOpcode::Enter as u8) {
        end += 1;
    }
    let valid = |index: usize| -> bool {
        if index <= body.player_entry || index >= end {
            return false;
        }
        if opcode_at(index) != Some(QvmOpcode::Call as u8) {
            return false;
        }
        match instructions.get(index - 1) {
            Some(previous) => previous.opcode == QvmOpcode::Const as u8 && previous.operand as i64 == body.mesh_entry,
            None => false,
        }
    };
    let mut calls = BTreeMap::new();
    match &body.parts {
        None => {
            for index in (body.player_entry + 1)..end {
                if valid(index) {
                    calls.insert(index, QvmBodyPart::Body);
                }
            }
        }
        Some(rows) => {
            for (call, part) in rows {
                if *call < 0 || !valid(*call as usize) || calls.contains_key(&(*call as usize)) {
                    return Err("Source body part does not name a distinct original player-to-mesh call".to_string());
                }
                calls.insert(*call as usize, *part);
            }
        }
    }
    if calls.is_empty() {
        return Err("Source body scope has no qualified original mesh calls".to_string());
    }
    Ok(calls)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn instruction(opcode: QvmOpcode, operand: i32) -> crate::qvm_image::QvmInstruction {
        crate::qvm_image::QvmInstruction {
            byte_offset: 0,
            opcode: opcode as u8,
            operand_width: if opcode as u8 == QvmOpcode::Arg as u8 { 1 } else { 4 },
            operand,
        }
    }

    fn fixture() -> QvmImage {
        QvmImage {
            instructions: vec![
                instruction(QvmOpcode::Enter, 0),    // 0 player entry
                instruction(QvmOpcode::Const, 4),   // 1 const mesh (entry 4)
                instruction(QvmOpcode::Call, 0),    // 2 call (qualified)
                instruction(QvmOpcode::Enter, 0),   // 3 next function
                instruction(QvmOpcode::Enter, 0),   // 4 mesh entry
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

    fn body() -> QvmBodyDeclaration {
        QvmBodyDeclaration {
            player_entry: 0,
            player_argument: 0,
            mesh_entry: 4,
            mesh_entity_argument: 1,
            mesh_state_argument: 2,
            shader_offset: 112,
            parts: None,
        }
    }

    #[test]
    fn qualifies_direct_mesh_call() {
        let calls = qualify_qvm_body_calls(&fixture(), &body()).unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[&2], QvmBodyPart::Body);
    }

    #[test]
    fn rejects_bad_declarations() {
        let mut bad = body();
        bad.shader_offset = 0;
        assert!(qualify_qvm_body_calls(&fixture(), &bad).is_err());
        let mut bad = body();
        bad.player_argument = 62;
        assert!(qualify_qvm_body_calls(&fixture(), &bad).is_err());
        let mut bad = body();
        bad.mesh_entry = 1; // not an Enter
        assert!(qualify_qvm_body_calls(&fixture(), &bad).is_err());
        // No qualified calls: const operand not the mesh entry.
        let mut img = fixture();
        img.instructions[1] = instruction(QvmOpcode::Const, 9);
        assert!(qualify_qvm_body_calls(&img, &body()).is_err());
    }

    #[test]
    fn parts_map_to_anatomy() {
        let mut declaration = body();
        declaration.parts = Some(vec![(2, QvmBodyPart::Head)]);
        let calls = qualify_qvm_body_calls(&fixture(), &declaration).unwrap();
        assert_eq!(calls[&2], QvmBodyPart::Head);
        let mut duplicate = body();
        duplicate.parts = Some(vec![(2, QvmBodyPart::Head), (2, QvmBodyPart::Upper)]);
        assert!(qualify_qvm_body_calls(&fixture(), &duplicate).is_err());
    }
}
