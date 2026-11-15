// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM interpreter surface.
//! Port of `src/guest/qvm/` opcode table (subset).

pub const QVM_HEADER_BYTES: usize = 32;

/// QVM opcodes (from `src/guest/qvm/vm-interpreted.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum QvmOpcode {
    Load = 0,
    Store = 1,
    Push = 2,
    Drop = 3,
    Cnst = 4,
    Cmpi = 5,
    CmpiU = 6,
    Jmpi = 7,
    Jmp = 8,
    Jz = 9,
    Jnz = 10,
    Cmp = 11,
    Cmpu = 12,
    Bnzt = 13,
    Bzt = 14,
    Movi = 15,
    Movu = 16,
    Movu2 = 17,
    Add = 21,
    Addc = 22,
    Sub = 23,
    Subc = 24,
    Mul = 25,
    Mulu = 26,
    Div = 27,
    Divu = 28,
    Mod = 29,
    Modu = 30,
    Neg = 31,
    Not = 32,
    And = 33,
    Or = 34,
    Eor = 35,
    Shl = 36,
    Shr = 37,
    Shru = 38,
    Nand = 39,
    Nor = 40,
    Eq = 41,
    Ne = 42,
    Clt = 43,
    Cle = 44,
    Cgt = 45,
    Cge = 46,
    Ult = 47,
    Ule = 48,
    Ugt = 49,
    Uge = 50,
    Call = 51,
    Enter = 52,
    Leave = 53,
    Ret = 54,
    Loco = 55,
    CVFI = 60,
    CVIF = 61,
    CVSI = 62,
    CVSI2 = 63,
    CVUI = 64,
    CVUF = 65,
    CVF = 66,
    NegF = 67,
    DivF = 68,
    MulF = 69,
    AddF = 70,
    SubF = 71,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QvmProgramHeader {
    pub magic: u32,
    pub version: u32,
    pub code_offset: u32,
    pub code_length: u32,
    pub data_offset: u32,
    pub data_length: u32,
    pub bss_offset: u32,
    pub bss_length: u32,
}

pub fn parse_qvm_header(bytes: &[u8]) -> Result<QvmProgramHeader, String> {
    if bytes.len() < QVM_HEADER_BYTES {
        return Err("QVM header truncated".to_string());
    }
    let read = |o: usize| u32::from_le_bytes([bytes[o], bytes[o + 1], bytes[o + 2], bytes[o + 3]]);
    Ok(QvmProgramHeader {
        magic: read(0),
        version: read(4),
        code_offset: read(8),
        code_length: read(12),
        data_offset: read(16),
        data_length: read(20),
        bss_offset: read(24),
        bss_length: read(28),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_parses() {
        let mut bytes = vec![0u8; QVM_HEADER_BYTES];
        bytes[0] = 0x0F; // QVM magic low byte
        let header = parse_qvm_header(&bytes).unwrap();
        assert_eq!(header.magic, 0x0F);
        assert!(parse_qvm_header(b"short").is_err());
    }
}
