// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM mod actor frame validation.
//! Port of the instruction-shape checks in
//! `src/compat/qvm/mod-actor-frame.ts`: actor bootstrap constant
//! stores and actor-frame filters/branches.

use crate::qvm_image::{QvmImage, QvmOpcode, QVM_MAX_PRIVATE_ARGUMENT_WORDS};

fn opcode_at(image: &QvmImage, index: usize) -> Option<u8> {
    image.instructions.get(index).map(|instruction| instruction.opcode)
}

fn operand_at(image: &QvmImage, index: usize) -> Option<i32> {
    image.instructions.get(index).map(|instruction| instruction.operand)
}

/// `qvmActorBootstrap` store checks: each store must be
/// `Const addr ; Const value ; Store4`, aligned, writable, and
/// outside projected actor records.
pub fn check_bootstrap_stores(
    image: &QvmImage,
    stores: &[usize],
    initialized_len: usize,
    data_len: usize,
    bss_len: usize,
    records: &[(u64, u64, u64)],
) -> Result<Vec<(i32, i32)>, String> {
    let end = (initialized_len + bss_len) as i64;
    let mut destinations: Vec<i64> = Vec::new();
    let mut out = Vec::new();
    for pc in stores {
        if *pc < 2 {
            return Err("QVM source bootstrap is not an original constant store".to_string());
        }
        let store = opcode_at(image, *pc);
        let address = operand_at(image, pc - 2).map(|value| value as i64);
        let value = operand_at(image, *pc - 1);
        if store != Some(QvmOpcode::Store4 as u8)
            || opcode_at(image, pc - 2) != Some(QvmOpcode::Const as u8)
            || opcode_at(image, pc - 1) != Some(QvmOpcode::Const as u8)
        {
            return Err("QVM source bootstrap is not an original constant store".to_string());
        }
        let offset = address.unwrap();
        let projected = records.iter().any(|(address, stride, capacity)| {
            offset < (*address + *stride * *capacity) as i64 && offset + 4 > *address as i64
        });
        if offset < 0
            || offset % 4 != 0
            || offset + 4 > end
            || (offset < initialized_len as i64 && offset + 4 > data_len as i64)
            || destinations.contains(&offset)
            || projected
        {
            return Err(
                "QVM source bootstrap overlaps projected or nonwritable storage".to_string()
            );
        }
        destinations.push(offset);
        out.push((offset as i32, value.unwrap()));
    }
    Ok(out)
}

/// `validateQvmModActorFrame` head checks: void caller entry,
/// non-empty owned filters, distinct conditional branches.
pub fn check_actor_frame(
    image: &QvmImage,
    entry: usize,
    returns_void: bool,
    end_instruction: usize,
    owned: &[usize],
    inuse: i32,
    record_stride: u64,
) -> Result<(), String> {
    if opcode_at(image, entry) != Some(QvmOpcode::Enter as u8)
        || !returns_void
        || owned.is_empty()
    {
        return Err("QVM actor frame requires its original void caller and entity loops".to_string());
    }
    if inuse + 4 > record_stride as i32 {
        return Err("QVM actor frame filter differs from its original local entity/in-use predicate".to_string());
    }
    let mut end = entry + 1;
    while end < image.instructions.len() && opcode_at(image, end) != Some(QvmOpcode::Enter as u8) {
        end += 1;
    }
    let mut decisions: Vec<usize> = Vec::new();
    let mut branch = |pc: usize| -> Result<(), String> {
        let opcode = opcode_at(image, pc);
        let conditional = opcode.map_or(false, |opcode| {
            opcode >= QvmOpcode::Eq as u8 && opcode <= QvmOpcode::Gef as u8
        });
        if pc <= entry || pc >= end || decisions.contains(&pc) || opcode.is_none() || !conditional {
            return Err("QVM actor frame predicate is not a distinct original conditional".to_string());
        }
        decisions.push(pc);
        Ok(())
    };
    branch(end_instruction)?;
    for filter in owned {
        branch(*filter)?;
    }
    Ok(())
}

/// Clock argument index bound.
pub fn check_clock_argument(index: i64) -> Result<usize, String> {
    if index < 0 || (index as usize) >= QVM_MAX_PRIVATE_ARGUMENT_WORDS {
        return Err("QVM actor clock argument is outside the source ABI".to_string());
    }
    Ok(index as usize)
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
                instruction(QvmOpcode::Enter, 64),  // 0 frame entry
                instruction(QvmOpcode::Eq, 0),      // 1 branch
                instruction(QvmOpcode::Ne, 0),      // 2 owned filter branch
                instruction(QvmOpcode::Const, 8),   // 3 store address
                instruction(QvmOpcode::Const, 42),  // 4 store value
                instruction(QvmOpcode::Store4, 0),  // 5 store
                instruction(QvmOpcode::Enter, 64),  // 6 next function
            ],
            code_offset: 0,
            code_length: 0,
            initialized_data: Vec::new(),
            data_length: 64,
            literal_length: 0,
            bss_length: 64,
            allocated_data_length: 128,
            data_mask: 0,
        }
    }

    #[test]
    fn actor_frame() {
        let img = fixture();
        let stores = check_bootstrap_stores(&img, &[5], 64, 64, 64, &[]).unwrap();
        assert_eq!(stores, vec![(8, 42)]);
        assert!(check_bootstrap_stores(&img, &[4], 64, 64, 64, &[]).is_err());
        assert!(check_actor_frame(&img, 0, true, 1, &[2], 0, 256).is_ok());
        assert!(check_actor_frame(&img, 0, false, 1, &[2], 0, 256).is_err());
        assert!(check_actor_frame(&img, 0, true, 1, &[], 0, 256).is_err());
        assert!(check_actor_frame(&img, 0, true, 1, &[2, 2], 0, 256).is_err());
        assert!(check_actor_frame(&img, 0, true, 1, &[2], 254, 256).is_err());
        assert_eq!(check_clock_argument(5).unwrap(), 5);
        assert!(check_clock_argument(62).is_err());
    }
}
