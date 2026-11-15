// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM 1.32b image decoding with instruction table.
//! Port of `src/compat/qvm/image.ts` (`parseQvm`, instruction decoding):
//! header validation, section bounds/overlap, and the opcode stream.
//! (The source-header and restart cores live in `qvm_image_header`.)

/// QVM magic (0x12721444).
pub const QVM_MAGIC: i32 = 0x12721444;
/// Header length in bytes.
pub const HEADER_LENGTH: usize = 32;
/// Maximum data length.
pub const MAX_DATA_LENGTH: i64 = 0x4000_0000;
/// Maximum code length.
pub const MAX_CODE_LENGTH: i64 = 0x1fff_ffff;
/// `QVM_MAX_PRIVATE_ARGUMENT_WORDS`: OP_ARG byte offsets, caller words 8..252.
pub const QVM_MAX_PRIVATE_ARGUMENT_WORDS: usize = 62;

/// QVM opcodes (1.32b numbering from `src/compat/qvm/image.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum QvmOpcode {
    Undef = 0,
    Ignore = 1,
    Break = 2,
    Enter = 3,
    Leave = 4,
    Call = 5,
    Push = 6,
    Pop = 7,
    Const = 8,
    Local = 9,
    Jump = 10,
    Eq = 11,
    Ne = 12,
    Lti = 13,
    Lei = 14,
    Gti = 15,
    Gei = 16,
    Ltu = 17,
    Leu = 18,
    Gtu = 19,
    Geu = 20,
    Eqf = 21,
    Nef = 22,
    Ltf = 23,
    Lef = 24,
    Gtf = 25,
    Gef = 26,
    Load1 = 27,
    Load2 = 28,
    Load4 = 29,
    Store1 = 30,
    Store2 = 31,
    Store4 = 32,
    Arg = 33,
    BlockCopy = 34,
    Sex8 = 35,
    Sex16 = 36,
    NegI = 37,
    Add = 38,
    Sub = 39,
    DivI = 40,
    DivU = 41,
    ModI = 42,
    ModU = 43,
    MulI = 44,
    MulU = 45,
    Band = 46,
    Bor = 47,
    Bxor = 48,
    Bcom = 49,
    Lsh = 50,
    Rshi = 51,
    Rshu = 52,
    NegF = 53,
    AddF = 54,
    SubF = 55,
    DivF = 56,
    MulF = 57,
    CvIf = 58,
    CvFi = 59,
}

fn is_branch(opcode: u8) -> bool {
    (QvmOpcode::Eq as u8..=QvmOpcode::Gef as u8).contains(&opcode)
}

fn word_opcode(opcode: u8) -> bool {
    is_branch(opcode)
        || matches!(
            opcode,
            3 | 4 | 8 | 9 | 34 // Enter, Leave, Const, Local, BlockCopy
        )
}

/// Decoded instruction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QvmInstruction {
    /// Offset from codeOffset; also the interpreter program counter.
    pub byte_offset: usize,
    pub opcode: u8,
    pub operand_width: u8,
    pub operand: i32,
}

/// QVM image: decoded instructions plus data segments.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QvmImage {
    pub instructions: Vec<QvmInstruction>,
    pub code_offset: i32,
    pub code_length: i32,
    /// Initialized data followed by literals.
    pub initialized_data: Vec<u8>,
    pub data_length: i32,
    pub literal_length: i32,
    pub bss_length: i32,
    pub allocated_data_length: i64,
    pub data_mask: i64,
}

fn header_i32(bytes: &[u8], offset: usize) -> Result<i32, String> {
    bytes
        .get(offset..offset + 4)
        .map(|chunk| i32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]))
        .ok_or_else(|| "QVM header is truncated".to_string())
}

fn check_section(bytes: &[u8], offset: i32, length: i32) -> Result<(), String> {
    if offset < HEADER_LENGTH as i32 || length < 0 || (offset as usize) > bytes.len() - (length as usize) {
        return Err(format!("invalid QVM section at {offset} with length {length}"));
    }
    Ok(())
}

fn decode_instruction(
    bytes: &[u8],
    cursor: &mut usize,
    code_offset: usize,
    code_end: usize,
    instruction_count: i32,
) -> Result<QvmInstruction, String> {
    let byte_offset = *cursor - code_offset;
    if *cursor >= code_end {
        return Err("QVM instruction exceeds code section".to_string());
    }
    let opcode = bytes[*cursor];
    *cursor += 1;
    if word_opcode(opcode) || opcode == QvmOpcode::Arg as u8 {
        if opcode == QvmOpcode::Arg as u8 {
            if *cursor >= code_end {
                return Err("QVM byte operand exceeds code section".to_string());
            }
            let operand = bytes[*cursor] as i32;
            *cursor += 1;
            return Ok(QvmInstruction { byte_offset, opcode, operand_width: 1, operand });
        }
        if *cursor > code_end - 4 {
            return Err("QVM word operand exceeds code section".to_string());
        }
        let operand = i32::from_le_bytes(bytes[*cursor..*cursor + 4].try_into().unwrap());
        *cursor += 4;
        if is_branch(opcode) && (operand < 0 || operand >= instruction_count) {
            return Err(format!("QVM branch target {operand} outside instruction table"));
        }
        return Ok(QvmInstruction { byte_offset, opcode, operand_width: 4, operand });
    }
    if opcode <= QvmOpcode::CvFi as u8 {
        return Ok(QvmInstruction { byte_offset, opcode, operand_width: 0, operand: 0 });
    }
    Err(format!("unknown QVM opcode {opcode}"))
}

/// `parseQvm`: decode the pinned 1.32b format.
pub fn parse_qvm(bytes: &[u8]) -> Result<QvmImage, String> {
    if header_i32(bytes, 0)? != QVM_MAGIC {
        return Err("invalid QVM magic".to_string());
    }
    let instruction_count = header_i32(bytes, 4)?;
    let code_offset = header_i32(bytes, 8)?;
    let code_length = header_i32(bytes, 12)?;
    let data_offset = header_i32(bytes, 16)?;
    let data_length = header_i32(bytes, 20)?;
    let literal_length = header_i32(bytes, 24)?;
    let bss_length = header_i32(bytes, 28)?;
    if code_length <= 0 || code_length as i64 > MAX_CODE_LENGTH {
        return Err("QVM code length outside source allocation range".to_string());
    }
    if instruction_count <= 0 || instruction_count > code_length {
        return Err("QVM instruction count outside code bounds".to_string());
    }
    if data_length < 0 || data_length % 4 != 0 {
        return Err("QVM data length must contain complete words".to_string());
    }
    if literal_length < 0 {
        return Err("negative QVM literal length".to_string());
    }
    if bss_length < 0 {
        return Err("negative QVM BSS length".to_string());
    }
    let initialized_length = data_length as i64 + literal_length as i64;
    let total_data_length = initialized_length + bss_length as i64;
    if total_data_length > MAX_DATA_LENGTH {
        return Err("QVM data exceeds positive signed power-of-two allocation range".to_string());
    }
    check_section(bytes, code_offset, code_length)?;
    check_section(bytes, data_offset, initialized_length as i32)?;
    if initialized_length > 0
        && code_offset < data_offset + initialized_length as i32
        && data_offset < code_offset + code_length
    {
        return Err("QVM code and initialized data sections overlap".to_string());
    }
    let mut allocated_data_length: i64 = 1;
    while allocated_data_length < total_data_length {
        allocated_data_length *= 2;
    }
    let mut cursor = code_offset as usize;
    let code_end = code_offset as usize + code_length as usize;
    let mut instructions = Vec::with_capacity(instruction_count as usize);
    for _ in 0..instruction_count {
        instructions.push(decode_instruction(bytes, &mut cursor, code_offset as usize, code_end, instruction_count)?);
    }
    let start = data_offset as usize;
    let end = start + initialized_length as usize;
    Ok(QvmImage {
        instructions,
        code_offset,
        code_length,
        initialized_data: bytes[start..end].to_vec(),
        data_length,
        literal_length,
        bss_length,
        allocated_data_length,
        data_mask: allocated_data_length - 1,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(code: &[u8], instruction_count: i32, data: &[u8]) -> Vec<u8> {
        let mut bytes = vec![0u8; 32 + code.len() + data.len()];
        bytes[0..4].copy_from_slice(&QVM_MAGIC.to_le_bytes());
        bytes[4..8].copy_from_slice(&instruction_count.to_le_bytes());
        bytes[8..12].copy_from_slice(&32i32.to_le_bytes());
        bytes[12..16].copy_from_slice(&(code.len() as i32).to_le_bytes());
        let data_offset = (32 + code.len()) as i32;
        bytes[16..20].copy_from_slice(&data_offset.to_le_bytes());
        bytes[20..24].copy_from_slice(&(data.len() as i32).to_le_bytes());
        bytes[32..32 + code.len()].copy_from_slice(code);
        bytes[data_offset as usize..].copy_from_slice(data);
        bytes
    }

    #[test]
    fn decodes_opcode_stream() {
        // Enter(4B), Const(4B), Call, Leave(4B), Arg(1B)
        let code = [
            3u8, 0, 0, 0, 0, // Enter 0
            8, 42, 0, 0, 0, // Const 42
            5, // Call
            4, 0, 0, 0, 0, // Leave 0
            33, 8, // Arg 8
        ];
        let parsed = parse_qvm(&image(&code, 5, &[1, 2, 3, 4])).unwrap();
        assert_eq!(parsed.instructions.len(), 5);
        assert_eq!(parsed.instructions[0].opcode, QvmOpcode::Enter as u8);
        assert_eq!(parsed.instructions[1].operand, 42);
        assert_eq!(parsed.instructions[2].operand_width, 0);
        assert_eq!(parsed.instructions[4].operand, 8);
        assert_eq!(parsed.instructions[4].byte_offset, 16);
        assert_eq!(parsed.initialized_data, [1, 2, 3, 4]);
        assert_eq!(parsed.data_mask, allocated_pow2(&parsed) - 1);
    }

    fn allocated_pow2(parsed: &QvmImage) -> i64 {
        parsed.allocated_data_length
    }

    #[test]
    fn rejects_bad_magic_and_sections() {
        let mut bytes = image(&[5], 1, &[]);
        bytes[0] = 0;
        assert!(parse_qvm(&bytes).is_err());
        // Unknown opcode 99.
        let bytes = image(&[99], 1, &[]);
        assert!(parse_qvm(&bytes).is_err());
        // Branch target outside the table.
        let mut code = vec![11u8];
        code.extend_from_slice(&9i32.to_le_bytes());
        assert!(parse_qvm(&image(&code, 1, &[])).is_err());
        // Instruction count above code length.
        assert!(parse_qvm(&image(&[5], 2, &[])).is_err());
    }

    #[test]
    fn overlapping_sections_rejected() {
        let mut bytes = image(&[5], 1, &[1, 2, 3, 4]);
        // Point data offset into the code section.
        let data_offset = 32i32;
        bytes[16..20].copy_from_slice(&data_offset.to_le_bytes());
        assert!(parse_qvm(&bytes).is_err());
    }
}
