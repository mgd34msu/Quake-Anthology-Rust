// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM source header decoding.
//! Pure core of `src/compat/qvm/image.ts` (`readQvmSourceHeader` and
//! the `parseQvmRestart` allocation rounding): QVM magic, header
//! fields, and the positive-signed-int allocation rules.

/// QVM magic (0x12721444).
pub const QVM_MAGIC: i32 = 0x12721444;
/// Header length in bytes.
pub const HEADER_LENGTH: usize = 32;
/// Maximum data length for the positive signed allocation loop.
pub const MAX_DATA_LENGTH: i64 = 0x4000_0000;
/// Maximum code length.
pub const MAX_CODE_LENGTH: i64 = 0x1fff_ffff;

/// QVM source header fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QvmSourceHeader {
    pub data_offset: i32,
    pub data_length: i32,
    pub literal_length: i32,
    pub bss_length: i32,
}

/// Restart data image.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QvmDataImage {
    pub initialized_data: Vec<u8>,
    pub allocated_data_length: i64,
}

fn read_i32(bytes: &[u8], offset: usize) -> Result<i32, String> {
    bytes
        .get(offset..offset + 4)
        .map(|chunk| i32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]))
        .ok_or_else(|| "QVM header is truncated".to_string())
}

/// `readQvmSourceHeader`.
pub fn read_qvm_source_header(bytes: &[u8]) -> Result<QvmSourceHeader, String> {
    if bytes.len() < HEADER_LENGTH {
        return Err("QVM header error".to_string());
    }
    let magic = read_i32(bytes, 0)?;
    // bytes 4..12 are skipped (version/timestamp in the source header)
    let code_length = read_i32(bytes, 12)?;
    let data_offset = read_i32(bytes, 16)?;
    let data_length = read_i32(bytes, 20)?;
    let literal_length = read_i32(bytes, 24)?;
    let bss_length = read_i32(bytes, 28)?;
    if magic != QVM_MAGIC
        || bss_length < 0
        || data_length < 0
        || literal_length < 0
        || code_length <= 0
    {
        return Err("QVM header error".to_string());
    }
    Ok(QvmSourceHeader {
        data_offset,
        data_length,
        literal_length,
        bss_length,
    })
}

/// `parseQvmRestart`: initialized data plus the next-power-of-two allocation length.
pub fn parse_qvm_restart(bytes: &[u8]) -> Result<QvmDataImage, String> {
    let header = read_qvm_source_header(bytes)?;
    let initialized_length = header.data_length as i64 + header.literal_length as i64;
    let total_data_length = initialized_length + header.bss_length as i64;
    if total_data_length > MAX_DATA_LENGTH {
        return Err("QVM data exceeds positive signed power-of-two allocation range".to_string());
    }
    let mut allocated_data_length: i64 = 1;
    while allocated_data_length < total_data_length {
        allocated_data_length *= 2;
    }
    let start = header.data_offset as usize;
    let end = start
        .checked_add(initialized_length as usize)
        .filter(|end| *end <= bytes.len())
        .ok_or_else(|| "QVM initialized data exceeds the image".to_string())?;
    Ok(QvmDataImage {
        initialized_data: bytes[start..end].to_vec(),
        allocated_data_length,
    })
}
