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
