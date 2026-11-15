// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeC program string and branch helpers.
//! Pure core of `src/compat/qc/program.ts`: CRC-16 over QC
//! statements, NUL-terminated string reads, signed branch
//! displacements, and function-end location.

/// `crc16`: CRC-16/CCITT over statement bytes.
pub fn qc_crc16(bytes: &[u8]) -> u16 {
    let mut crc: u16 = 0xffff;
    for byte in bytes {
        crc ^= (*byte as u16) << 8;
        for _ in 0..8 {
            crc = if (crc & 0x8000) != 0 {
                ((crc << 1) ^ 0x1021) & 0xffff
            } else {
                (crc << 1) & 0xffff
            };
        }
    }
    crc
}

/// `qcByteString`: NUL-terminated string at an offset.
pub fn qc_byte_string(bytes: &[u8], offset: usize) -> Result<String, String> {
    if offset >= bytes.len() {
        return Err(format!("invalid string offset {offset}"));
    }
    let mut text = String::new();
    for cursor in offset..bytes.len() {
        let byte = bytes[cursor];
        if byte == 0 {
            return Ok(text);
        }
        text.push(byte as char);
    }
    Err(format!("unterminated string at {offset}"))
}

/// `signedQcBranch`: sign-extend a 16-bit word (32-bit JS semantics).
pub fn signed_qc_branch(word: i32) -> i32 {
    ((word << 16) >> 16) as i32
}

/// `functionEnd`: first statement one past the function, found by
/// binary search over the sorted distinct function starts.
pub fn qc_function_end(first_statement: usize, starts: &[usize], statement_count: usize) -> usize {
    let mut low = 0usize;
    let mut high = starts.len();
    while low < high {
        let middle = (low + high) >> 1;
        if starts[middle] > first_statement {
            high = middle;
        } else {
            low = middle + 1;
        }
    }
    starts.get(low).copied().unwrap_or(statement_count)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc16_known_vectors() {
        // CRC-16/CCITT-FALSE check value for "123456789"
        assert_eq!(qc_crc16(b"123456789"), 0x29b1);
        assert_eq!(qc_crc16(b""), 0xffff);
    }

    #[test]
    fn byte_strings_read_to_nul() {
        let bytes: &[u8] = b"hello\0world\0";
        assert_eq!(qc_byte_string(bytes, 0).unwrap(), "hello");
        assert_eq!(qc_byte_string(bytes, 6).unwrap(), "world");
        assert_eq!(qc_byte_string(bytes, 12).unwrap_err(), "invalid string offset 12");
        assert_eq!(qc_byte_string(b"abc", 0).unwrap_err(), "unterminated string at 0");
    }

    #[test]
    fn signed_branch_sign_extends() {
        assert_eq!(signed_qc_branch(0x7fff), 0x7fff);
        assert_eq!(signed_qc_branch(0x8000), -0x8000);
        assert_eq!(signed_qc_branch(0xffff), -1);
        assert_eq!(signed_qc_branch(0), 0);
    }

    #[test]
    fn function_end_locates_next_start() {
        let starts = vec![0, 10, 25, 40];
        assert_eq!(qc_function_end(0, &starts, 50), 10);
        assert_eq!(qc_function_end(10, &starts, 50), 25);
        assert_eq!(qc_function_end(40, &starts, 50), 50);
        assert_eq!(qc_function_end(0, &[], 7), 7);
    }
}
