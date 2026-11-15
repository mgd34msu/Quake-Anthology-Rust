// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM primary pickup profile validation.
//! Port of the instruction/offset validation kernels in
//! `src/compat/qvm/primary-pickup-profile.ts`
//! (`readQvmPrimaryPickupProfile`): entry checks, call-site
//! checks, argument bounds, accepted-return checks, quantity
//! frame checks, branch distinctness, stride alignment, and
//! field bounds.

use crate::qvm_image::{QvmImage, QvmOpcode, QVM_MAX_PRIVATE_ARGUMENT_WORDS};

fn opcode_at(image: &QvmImage, index: usize) -> Option<u8> {
    image.instructions.get(index).map(|instruction| instruction.opcode)
}

/// `entry`: the index must name an `OP_ENTER`.
pub fn check_entry(image: &QvmImage, value: usize) -> Result<usize, String> {
    if opcode_at(image, value) != Some(QvmOpcode::Enter as u8) {
        return Err("pickup requires an original function entry".to_string());
    }
    Ok(value)
}

/// `ownerEnd`: end of the function owning `owner`.
pub fn owner_end(image: &QvmImage, owner: usize) -> usize {
    let mut end = owner + 1;
    while end < image.instructions.len() && opcode_at(image, end) != Some(QvmOpcode::Enter as u8) {
        end += 1;
    }
    end
}

/// `calls`: each call must be `Const owner ; Call`.
pub fn check_calls(image: &QvmImage, owner: usize, indexes: &[usize]) -> Result<Vec<usize>, String> {
    for index in indexes {
        let target = image.instructions.get(index.wrapping_sub(1));
        let call_ok = opcode_at(image, *index) == Some(QvmOpcode::Call as u8)
            && target.map_or(false, |target| {
                target.opcode == QvmOpcode::Const as u8 && target.operand as usize == owner
            });
        if !call_ok {
            return Err("pickup call differs from its declared original target".to_string());
        }
    }
    Ok(indexes.to_vec())
}

/// `argument`: index below `QVM_MAX_PRIVATE_ARGUMENT_WORDS`.
pub fn check_argument(index: i64) -> Result<usize, String> {
    if (index as usize) >= QVM_MAX_PRIVATE_ARGUMENT_WORDS || index < 0 {
        return Err("pickup argument is outside the source ABI".to_string());
    }
    Ok(index as usize)
}

/// Accepted return: nonzero `CONST` followed by `LEAVE`, inside
/// the owning function.
pub fn check_accepted_return(image: &QvmImage, source_entry: usize, accepted_return: usize) -> Result<(), String> {
    let value = image.instructions.get(accepted_return);
    let ok = accepted_return + 1 < owner_end(image, source_entry)
        && value.map_or(false, |value| {
            value.opcode == QvmOpcode::Const as u8 && value.operand != 0
        })
        && opcode_at(image, accepted_return + 1) == Some(QvmOpcode::Leave as u8);
    if !ok {
        return Err(
            "pickup accepted return must be original nonzero CONST/LEAVE in its owning function"
                .to_string(),
        );
    }
    Ok(())
}

/// Quantity word inside the qualified local frame.
pub fn check_quantity(quantity: usize, frame: usize) -> Result<usize, String> {
    if quantity % 4 != 0 || quantity + 4 > frame {
        return Err("pickup quantity is outside the original local frame".to_string());
    }
    Ok(quantity)
}

/// Eligibility branch: distinct conditional inside the gate.
pub fn check_branches(
    image: &QvmImage,
    gate_entry: usize,
    indexes: &[usize],
) -> Result<Vec<usize>, String> {
    let mut seen: Vec<usize> = Vec::new();
    for index in indexes {
        let opcode = opcode_at(image, *index);
        let conditional = opcode.map_or(false, |opcode| {
            opcode >= QvmOpcode::Eq as u8 && opcode <= QvmOpcode::Gef as u8
        });
        if *index >= owner_end(image, gate_entry) || opcode.is_none() || !conditional || seen.contains(index) {
            return Err(
                "eligibility override must name a distinct original conditional inside the gate"
                    .to_string(),
            );
        }
        seen.push(*index);
    }
    Ok(indexes.to_vec())
}

/// Source record stride alignment.
pub fn check_strides(entity_stride: i64, client_stride: i64) -> Result<(), String> {
    if entity_stride % 4 != 0 || client_stride % 4 != 0 {
        return Err("source record strides must be aligned".to_string());
    }
    Ok(())
}

/// Field bound inside its aligned entity record.
pub fn check_field(value: i64, entity_stride: i64) -> Result<i64, String> {
    if value % 4 != 0 || value + 4 > entity_stride {
        return Err("pickup field is outside its aligned entity record".to_string());
    }
    Ok(value)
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
                instruction(QvmOpcode::Enter, 8),   // 0 owner
                instruction(QvmOpcode::Const, 0),   // 1 const owner
                instruction(QvmOpcode::Call, 0),    // 2 call (qualified)
                instruction(QvmOpcode::Const, 1),   // 3 accepted return const
                instruction(QvmOpcode::Leave, 0),   // 4 leave
                instruction(QvmOpcode::Eq, 0),      // 5 conditional
                instruction(QvmOpcode::Enter, 8),   // 6 next function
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
    fn pickup_kernels() {
        let img = fixture();
        assert_eq!(check_entry(&img, 0).unwrap(), 0);
        assert!(check_entry(&img, 1).is_err());
        assert_eq!(owner_end(&img, 0), 6);
        assert!(check_calls(&img, 0, &[2]).is_ok());
        assert!(check_calls(&img, 0, &[3]).is_err());
        assert!(check_argument(5).is_ok());
        assert!(check_argument(62).is_err());
        assert!(check_accepted_return(&img, 0, 3).is_ok());
        assert!(check_accepted_return(&img, 0, 2).is_err());
        assert_eq!(check_quantity(4, 8).unwrap(), 4);
        assert!(check_quantity(6, 8).is_err());
        assert!(check_branches(&img, 0, &[5]).is_ok());
        assert!(check_branches(&img, 0, &[5, 5]).is_err());
        assert!(check_strides(516, 468).is_ok());
        assert!(check_strides(517, 468).is_err());
        assert_eq!(check_field(0, 516).unwrap(), 0);
        assert!(check_field(514, 516).is_err());
    }
}
