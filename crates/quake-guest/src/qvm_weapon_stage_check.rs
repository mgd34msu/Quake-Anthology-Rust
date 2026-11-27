// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM weapon stage validation.
//! Port of the validation kernels in
//! `src/compat/qvm/mod-weapon-stage.ts`:
//! dispatcher function extent, predicate distinctness, and
//! request admission checks.

use crate::qvm_image::{QvmImage, QvmOpcode, QVM_MAX_PRIVATE_ARGUMENT_WORDS};

fn opcode_at(image: &QvmImage, index: usize) -> Option<u8> {
    image
        .instructions
        .get(index)
        .map(|instruction| instruction.opcode)
}

/// `functionEnd`: end of the function starting at `entry`.
pub fn function_end(image: &QvmImage, entry: usize) -> Result<usize, String> {
    if opcode_at(image, entry) != Some(QvmOpcode::Enter as u8) {
        return Err("QVM weapon entry is not an original function".to_string());
    }
    let mut end = entry + 1;
    while end < image.instructions.len() && opcode_at(image, end) != Some(QvmOpcode::Enter as u8) {
        end += 1;
    }
    Ok(end)
}

/// `validateQvmWeaponDispatcher` predicate checks.
pub fn check_predicates(
    image: &QvmImage,
    dispatcher_entry: usize,
    predicates: &[usize],
) -> Result<(), String> {
    let end = function_end(image, dispatcher_entry)?;
    let mut seen: Vec<usize> = Vec::new();
    for predicate in predicates {
        let opcode = opcode_at(image, *predicate);
        let conditional = opcode
            .is_some_and(|opcode| opcode >= QvmOpcode::Eq as u8 && opcode <= QvmOpcode::Gef as u8);
        if *predicate <= dispatcher_entry
            || *predicate >= end
            || seen.contains(predicate)
            || opcode.is_none()
            || !conditional
        {
            return Err(
                "QVM weapon predicate is not a distinct conditional in its original dispatcher"
                    .to_string(),
            );
        }
        seen.push(*predicate);
    }
    Ok(())
}

/// Request admission: argument within the private invocation
/// extent, non-empty settled tests, non-empty accepted tests.
pub fn check_request(
    argument: i64,
    settled_empty: bool,
    accepted_empty: bool,
) -> Result<(), String> {
    if argument < 0
        || (argument as usize) >= QVM_MAX_PRIVATE_ARGUMENT_WORDS
        || settled_empty
        || accepted_empty
    {
        return Err("QVM weapon request lacks its original invocation shape".to_string());
    }
    Ok(())
}
