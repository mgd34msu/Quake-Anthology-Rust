// SPDX-License-Identifier: GPL-2.0-or-later
//! Cgame body declaration validation.
//! Port of the pure declaration half of
//! `src/compat/qvm/cgame-body.ts` (`QvmBodySubmissions`
//! constructor checks and `capturesPlayerMeshes`); the
//! function-binding hooks stay host-bound.

use crate::qvm_body_scope::{qualify_qvm_body_calls, QvmBodyDeclaration, QvmBodyPart};
use crate::qvm_image::{QvmImage, QvmOpcode, QVM_MAX_PRIVATE_ARGUMENT_WORDS};
use std::collections::BTreeMap;

/// `QvmBodySubmission` in `src/compat/qvm/cgame-body.ts`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QvmBodySubmission {
    pub entry: usize,
    pub actor_argument: usize,
    pub entity_number_offset: usize,
    pub reference_argument: Option<usize>,
    pub when_argument: Option<usize>,
    pub when_equals: Option<i32>,
    pub mesh: Option<QvmBodyDeclaration>,
}

/// Validated body submission: qualified calls per entry.
#[derive(Clone, Debug, Default)]
pub struct ValidatedBodySubmissions {
    pub calls: BTreeMap<usize, BTreeMap<usize, QvmBodyPart>>,
}

/// `QvmBodySubmissions` constructor checks in
/// `src/compat/qvm/cgame-body.ts`.
pub fn validate_body_submissions(
    image: &QvmImage,
    declarations: &[QvmBodySubmission],
) -> Result<ValidatedBodySubmissions, String> {
    let mut seen = std::collections::HashSet::new();
    let mut calls = BTreeMap::new();
    for declaration in declarations {
        let instruction = image.instructions.get(declaration.entry);
        match instruction {
            Some(instruction)
                if instruction.opcode == QvmOpcode::Enter as u8 && instruction.operand >= 8 => {}
            _ => {
                return Err("Cgame body declaration requires a unique source function entry".to_string());
            }
        }
        if !seen.insert(declaration.entry) {
            return Err("Cgame body declaration requires a unique source function entry".to_string());
        }
        let mut arguments = vec![declaration.actor_argument];
        if let Some(when) = declaration.when_argument {
            arguments.push(when);
        }
        if let Some(reference) = declaration.reference_argument {
            arguments.push(reference);
        }
        if arguments
            .iter()
            .any(|&argument| argument >= QVM_MAX_PRIVATE_ARGUMENT_WORDS)
        {
            return Err("Cgame body argument is outside the source ABI".to_string());
        }
        if declaration.entity_number_offset % 4 != 0 {
            return Err("Cgame body entity number requires an aligned field offset".to_string());
        }
        let qualified = match &declaration.mesh {
            None => BTreeMap::new(),
            Some(mesh) => qualify_qvm_body_calls(image, mesh)?,
        };
        calls.insert(declaration.entry, qualified);
    }
    Ok(ValidatedBodySubmissions { calls })
}

/// `capturesPlayerMeshes` in `src/compat/qvm/cgame-body.ts`.
pub fn captures_player_meshes(declarations: &[QvmBodySubmission]) -> bool {
    declarations.iter().any(|declaration| declaration.mesh.is_some())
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
                instruction(QvmOpcode::Enter, 8),
                instruction(QvmOpcode::Enter, 8),
                instruction(QvmOpcode::Const, 3),
                instruction(QvmOpcode::Call, 0),
                instruction(QvmOpcode::Enter, 8),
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

    fn submission(entry: usize) -> QvmBodySubmission {
        QvmBodySubmission {
            entry,
            actor_argument: 0,
            entity_number_offset: 4,
            reference_argument: None,
            when_argument: None,
            when_equals: None,
            mesh: None,
        }
    }

    #[test]
    fn validates_declarations() {
        let image = fixture();
        let declarations = vec![submission(0), submission(1)];
        assert!(validate_body_submissions(&image, &declarations).is_ok());
        assert!(!captures_player_meshes(&declarations));
        // Entry that is not an OP_ENTER.
        assert!(validate_body_submissions(&image, &[submission(2)]).is_err());
        // Frame smaller than 8 bytes.
        let mut small = fixture();
        small.instructions[0] = instruction(QvmOpcode::Enter, 4);
        assert!(validate_body_submissions(&small, &[submission(0)]).is_err());
        // Duplicate entry.
        let duplicates = vec![submission(0), submission(0)];
        assert!(validate_body_submissions(&image, &duplicates).is_err());
        // Argument outside ABI.
        let mut bad = submission(0);
        bad.actor_argument = QVM_MAX_PRIVATE_ARGUMENT_WORDS;
        assert!(validate_body_submissions(&image, &[bad]).is_err());
        // Unaligned entity number offset.
        let mut bad = submission(0);
        bad.entity_number_offset = 2;
        assert!(validate_body_submissions(&image, &[bad]).is_err());
    }
}
