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
    if magic != QVM_MAGIC || bss_length < 0 || data_length < 0 || literal_length < 0 || code_length <= 0 {
        return Err("QVM header error".to_string());
    }
    Ok(QvmSourceHeader { data_offset, data_length, literal_length, bss_length })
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
    let end = start.checked_add(initialized_length as usize)
        .filter(|end| *end <= bytes.len())
        .ok_or_else(|| "QVM initialized data exceeds the image".to_string())?;
    Ok(QvmDataImage { initialized_data: bytes[start..end].to_vec(), allocated_data_length })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header() -> Vec<u8> {
        let mut bytes = vec![0u8; 64];
        bytes[0..4].copy_from_slice(&QVM_MAGIC.to_le_bytes());
        bytes[12..16].copy_from_slice(&100i32.to_le_bytes()); // codeLength
        bytes[16..20].copy_from_slice(&32i32.to_le_bytes()); // dataOffset
        bytes[20..24].copy_from_slice(&8i32.to_le_bytes()); // dataLength
        bytes[24..28].copy_from_slice(&4i32.to_le_bytes()); // literalLength
        bytes[28..32].copy_from_slice(&20i32.to_le_bytes()); // bssLength
        bytes[32..40].copy_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8]);
        bytes[40..44].copy_from_slice(&[9, 10, 11, 12]);
        bytes
    }

    #[test]
    fn header_fields_decode() {
        let parsed = read_qvm_source_header(&header()).unwrap();
        assert_eq!(parsed.data_offset, 32);
        assert_eq!(parsed.data_length, 8);
        assert_eq!(parsed.literal_length, 4);
        assert_eq!(parsed.bss_length, 20);
    }

    #[test]
    fn bad_magic_and_negative_fields_rejected() {
        let mut bytes = header();
        bytes[0] = 0;
        assert_eq!(read_qvm_source_header(&bytes).unwrap_err(), "QVM header error");
        let mut bytes = header();
        bytes[28..32].copy_from_slice(&(-1i32).to_le_bytes());
        assert!(read_qvm_source_header(&bytes).is_err());
        let mut bytes = header();
        bytes[12..16].copy_from_slice(&0i32.to_le_bytes());
        assert!(read_qvm_source_header(&bytes).is_err());
        assert!(read_qvm_source_header(&[0u8; 10]).is_err());
    }

    #[test]
    fn restart_rounds_allocation_up() {
        // initialized = 12, bss = 20 -> total 32 -> next pow2 32
        let image = parse_qvm_restart(&header()).unwrap();
        assert_eq!(image.initialized_data.len(), 12);
        assert_eq!(image.initialized_data[0], 1);
        assert_eq!(image.allocated_data_length, 32);
        // bss 21 -> total 33 -> 64
        let mut bytes = header();
        bytes[28..32].copy_from_slice(&21i32.to_le_bytes());
        assert_eq!(parse_qvm_restart(&bytes).unwrap().allocated_data_length, 64);
    }

    #[test]
    fn oversized_and_truncated_data_rejected() {
        let mut bytes = header();
        bytes[28..32].copy_from_slice(&(MAX_DATA_LENGTH as i32).to_le_bytes()); // huge bss
        assert!(parse_qvm_restart(&bytes).is_err());
        let mut bytes = header();
        bytes[16..20].copy_from_slice(&60i32.to_le_bytes()); // data offset past the end
        assert!(parse_qvm_restart(&bytes).is_err());
    }
}
