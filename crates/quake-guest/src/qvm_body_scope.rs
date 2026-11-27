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
    if arguments
        .iter()
        .any(|&argument| argument < 0 || (argument as usize) >= QVM_MAX_PRIVATE_ARGUMENT_WORDS)
        || body.shader_offset != 112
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
            Some(previous) => {
                previous.opcode == QvmOpcode::Const as u8
                    && previous.operand as i64 == body.mesh_entry
            }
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
                    return Err(
                        "Source body part does not name a distinct original player-to-mesh call"
                            .to_string(),
                    );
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
