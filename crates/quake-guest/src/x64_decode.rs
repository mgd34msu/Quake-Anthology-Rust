// SPDX-License-Identifier: GPL-2.0-or-later
//! x64 instruction decode: prefixes, ModR/M, canonical addresses, effective
//! offsets. Port of `src/guest/x64/decoder.ts` (decode core; the operand
//! read/write family is deferred to the CPU phase).

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum X64Error {
    ProcessorFault { vector: u8, detail: &'static str },
    Unsupported(&'static str),
    OutOfBounds,
}

impl std::fmt::Display for X64Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ProcessorFault { vector, detail } => {
                write!(f, "x64 processor fault (vector {vector}): {detail}")
            }
            Self::Unsupported(detail) => write!(f, "x64 unsupported: {detail}"),
            Self::OutOfBounds => write!(f, "instruction fetch out of bounds"),
        }
    }
}

impl std::error::Error for X64Error {}

/// 48-bit canonical address check (`canonicalAddress`).
pub fn canonical_address(value: u64) -> Result<u64, X64Error> {
    if value <= 0x7fff_ffff_ffff {
        return Ok(value);
    }
    if value > 0x7fff_ffff_ffff && value < 0xffff_8000_0000_0000 {
        return Err(X64Error::ProcessorFault {
            vector: 13,
            detail: "Noncanonical 48-bit virtual address",
        });
    }
    Ok(value)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Repeat {
    None,
    F2,
    F3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Prefixes {
    pub rex: Option<u8>,
    pub operand_override: bool,
    pub address_override: bool,
    pub lock: bool,
    pub repeat: Repeat,
    pub segment: Option<Segment>,
    pub opcode: u8,
    /// 16 (from REX.W) / 32 | 16 (from operand override).
    pub width: u32,
    /// 16 (from REX.W) / 64.
    pub stack_width: u32,
    /// 32 (from address override) / 64.
    pub address_bits: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Segment {
    Fs,
    Gs,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct X64RegisterOperand {
    pub index: u8,
    pub width: u32,
    pub high_byte: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct X64MemoryOperand {
    pub width: u32,
    pub base: Option<u8>,
    pub index: Option<u8>,
    pub scale: u64,
    pub displacement: i64,
    pub rip_relative: bool,
    pub address_bits: u32,
    pub segment: Option<Segment>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum X64Operand {
    Register(X64RegisterOperand),
    Memory(X64MemoryOperand),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct X64ModRM {
    pub byte: u8,
    pub extension: u8,
    pub register_index: u8,
    pub rm_index: u8,
    pub reg: X64RegisterOperand,
    pub rm: X64Operand,
}

/// Streaming decode cursor over a code window (`X64DecodeCursor`).
/// `code[0]` is at guest address `start`; fetches are position-based with a
/// per-byte 48-bit canonical check (the fetch-sequence optimization in TS
/// is semantics-equivalent for canonical windows).
pub struct X64Cursor<'a> {
    code: &'a [u8],
    start: u64,
    position: usize,
    consumed: Vec<u8>,
    prefixes: Prefixes,
}

impl<'a> X64Cursor<'a> {
    /// Decoded prefix state (`cursor.prefixes` reader).
    pub fn prefix_state(&self) -> &Prefixes {
        &self.prefixes
    }

    pub fn new(code: &'a [u8], start: u64) -> Self {
        Self {
            code,
            start,
            position: 0,
            consumed: Vec::new(),
            prefixes: Prefixes {
                rex: None,
                operand_override: false,
                address_override: false,
                lock: false,
                repeat: Repeat::None,
                segment: None,
                opcode: 0,
                width: 32,
                stack_width: 64,
                address_bits: 64,
            },
        }
    }

    pub fn prefixes(&mut self) -> Result<Prefixes, X64Error> {
        loop {
            let byte = self.read_byte()?;
            if (0x40..=0x4f).contains(&byte) {
                self.prefixes.rex = Some(byte);
                continue;
            }
            match byte {
                0x66 => self.prefixes.operand_override = true,
                0x67 => self.prefixes.address_override = true,
                0xf0 => self.prefixes.lock = true,
                0xf2 => self.prefixes.repeat = Repeat::F2,
                0xf3 => self.prefixes.repeat = Repeat::F3,
                0x64 => self.prefixes.segment = Some(Segment::Fs),
                0x65 => self.prefixes.segment = Some(Segment::Gs),
                0x2e | 0x36 | 0x3e | 0x26 => self.prefixes.segment = None,
                byte => {
                    self.prefixes.opcode = byte;
                    self.prefixes.width = if self.prefixes.rex.is_some_and(|rex| (rex & 8) != 0) {
                        64
                    } else if self.prefixes.operand_override {
                        16
                    } else {
                        32
                    };
                    self.prefixes.stack_width = if self.prefixes.operand_override {
                        16
                    } else {
                        64
                    };
                    self.prefixes.address_bits = if self.prefixes.address_override {
                        32
                    } else {
                        64
                    };
                    return Ok(self.prefixes);
                }
            }
            self.prefixes.rex = None;
        }
    }

    pub fn consumed(&self) -> usize {
        self.consumed.len()
    }

    pub fn next_ip(&self) -> u64 {
        self.start.wrapping_add(self.position as u64)
    }

    pub fn read_byte(&mut self) -> Result<u8, X64Error> {
        if self.consumed.len() >= 15 {
            return Err(X64Error::ProcessorFault {
                vector: 13,
                detail: "Instruction exceeds 15 bytes",
            });
        }
        let address = canonical_address(self.next_ip())?;
        let offset = address.wrapping_sub(self.start);
        let byte = *self
            .code
            .get(offset as usize)
            .ok_or(X64Error::OutOfBounds)?;
        self.consumed.push(byte);
        self.position += 1;
        Ok(byte)
    }

    pub fn register(&self, index: u8, width: u32) -> Result<X64RegisterOperand, X64Error> {
        if index > 15 {
            return Err(X64Error::ProcessorFault {
                vector: 6,
                detail: "Invalid register index",
            });
        }
        if width == 8 && self.prefixes.rex.is_none() && (4..8).contains(&index) {
            return Ok(X64RegisterOperand {
                index: index - 4,
                width,
                high_byte: true,
            });
        }
        Ok(X64RegisterOperand {
            index,
            width,
            high_byte: false,
        })
    }

    pub fn decode_modrm(&mut self, width: u32) -> Result<X64ModRM, X64Error> {
        let byte = self.read_byte()?;
        let mode = byte >> 6;
        let extension = (byte >> 3) & 7;
        let low_rm = byte & 7;
        let register_index = extension + self.prefixes.rex_r();
        let rm_index = low_rm + self.prefixes.rex_b();
        let reg = self.register(register_index, width)?;
        if mode == 3 {
            return Ok(X64ModRM {
                byte,
                extension,
                register_index,
                rm_index,
                reg,
                rm: X64Operand::Register(self.register(rm_index, width)?),
            });
        }
        let mut base: Option<u8> = None;
        let mut index: Option<u8> = None;
        let mut scale: u64 = 1;
        let mut displacement: i64 = 0;
        let mut rip_relative = false;
        if low_rm == 4 {
            let sib = self.read_byte()?;
            let low_base = sib & 7;
            let low_index = (sib >> 3) & 7;
            scale = 1u64 << (sib >> 6);
            if low_index != 4 || self.prefixes.rex_x() != 0 {
                index = Some(low_index + self.prefixes.rex_x());
            }
            if mode == 0 && low_base == 5 {
                displacement = self.read_signed(4)?;
            } else {
                base = Some(low_base + self.prefixes.rex_b());
            }
        } else if mode == 0 && low_rm == 5 {
            rip_relative = true;
            displacement = self.read_signed(4)?;
        } else {
            base = Some(rm_index);
        }
        if mode == 1 {
            displacement = self.read_signed(1)?;
        } else if mode == 2 {
            displacement = self.read_signed(4)?;
        }
        Ok(X64ModRM {
            byte,
            extension,
            register_index,
            rm_index,
            reg,
            rm: X64Operand::Memory(X64MemoryOperand {
                width,
                base,
                index,
                scale,
                displacement,
                rip_relative,
                address_bits: self.prefixes.address_bits,
                segment: self.prefixes.segment,
            }),
        })
    }

    pub fn immediate(&mut self, width: u32) -> Result<u64, X64Error> {
        if width == 64 {
            self.read_signed(4).map(|v| v as u64)
        } else {
            self.read_unsigned((width / 8) as usize)
        }
    }

    pub fn read_unsigned(&mut self, byte_length: usize) -> Result<u64, X64Error> {
        // TS `#unsigned` accumulates in BigInt; u128 covers any byte_length
        // the callers use (1..=8) with no interim overflow.
        let mut result: u128 = 0;
        for index in 0..byte_length {
            result |= (self.read_byte()? as u128) << (index * 8);
        }
        Ok(result as u64)
    }

    pub fn read_signed(&mut self, byte_length: usize) -> Result<i64, X64Error> {
        let shift = 64 - byte_length as u32 * 8;
        Ok(((self.read_unsigned(byte_length)? << shift) as i64) >> shift)
    }
}

impl Prefixes {
    pub fn rex_b(&self) -> u8 {
        if self.rex.is_some_and(|rex| (rex & 1) != 0) {
            8
        } else {
            0
        }
    }

    pub fn rex_x(&self) -> u8 {
        if self.rex.is_some_and(|rex| (rex & 2) != 0) {
            8
        } else {
            0
        }
    }

    pub fn rex_r(&self) -> u8 {
        if self.rex.is_some_and(|rex| (rex & 4) != 0) {
            8
        } else {
            0
        }
    }
}

/// Effective address offset (`effectiveOperandOffset`), wrapping to
/// `address_bits` exactly like TS `asUintN`.
pub fn effective_offset(
    operand: &X64MemoryOperand,
    next_ip: u64,
    read_register: &dyn Fn(u8, u32) -> u64,
) -> u64 {
    let base = if operand.rip_relative {
        next_ip
    } else {
        operand
            .base
            .map(|base| read_register(base, operand.address_bits))
            .unwrap_or(0)
    };
    let index = operand
        .index
        .map(|index| read_register(index, operand.address_bits).wrapping_mul(operand.scale))
        .unwrap_or(0);
    let sum = (base as i128) + (index as i128) + operand.displacement as i128;
    // asUintN(width, sum): low `width` bits.
    if operand.address_bits >= 64 {
        sum as u64
    } else {
        (sum as u64) & ((1u64 << operand.address_bits) - 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    include!("x64_decode_goldens.rs");

    #[test]
    fn decode_matches_oracle() {
        for case in x64_cases() {
            let mut cursor = X64Cursor::new(&case.code, 0x100000);
            let registers = case.registers;
            let read_register = |index: u8, width: u32| -> u64 {
                let raw = registers[index as usize];
                if width == 32 {
                    (raw as u32) as u64
                } else {
                    raw
                }
            };
            let run = (|| -> Result<(Prefixes, Option<X64ModRM>, Option<u64>), X64Error> {
                let prefixes = cursor.prefixes()?;
                let modrm = if case.modrm.is_some() {
                    Some(cursor.decode_modrm(case.modrm_width)?)
                } else {
                    None
                };
                let effective = match &modrm {
                    Some(modrm) if matches!(modrm.rm, X64Operand::Memory(_)) => {
                        if let X64Operand::Memory(memory) = modrm.rm {
                            Some(effective_offset(&memory, cursor.next_ip(), &read_register))
                        } else {
                            None
                        }
                    }
                    _ => None,
                };
                Ok((prefixes, modrm, effective))
            })();
            if let Some(detail) = case.error {
                let error = run.unwrap_err();
                match error {
                    X64Error::ProcessorFault { detail: got, .. } => {
                        assert_eq!(got, detail, "{}: fault detail", case.desc)
                    }
                    other => panic!("{}: expected processor fault, got {other:?}", case.desc),
                }
                continue;
            }
            let (prefixes, modrm, effective) = run.unwrap();
            assert_eq!(Some(prefixes), case.prefixes, "{} prefixes", case.desc);
            match (modrm, case.modrm) {
                (None, None) => {}
                (Some(got), Some((byte, extension, reg_index, rm_index, reg, rm))) => {
                    assert_eq!(got.byte, byte, "{} modrm byte", case.desc);
                    assert_eq!(got.extension, extension, "{} modrm extension", case.desc);
                    assert_eq!(
                        got.register_index, reg_index,
                        "{} modrm reg index",
                        case.desc
                    );
                    assert_eq!(got.rm_index, rm_index, "{} modrm rm index", case.desc);
                    assert_eq!(got.reg, reg, "{} modrm reg", case.desc);
                    assert_eq!(got.rm, rm, "{} modrm rm", case.desc);
                }
                (Some(_), None) => panic!("{}: unexpected modrm", case.desc),
                (None, Some(_)) => panic!("{}: missing modrm", case.desc),
            }
            assert_eq!(effective, case.effective, "{} effective", case.desc);
        }
    }

    #[test]
    fn canonical_matches_oracle() {
        for (value, want) in canonical_cases() {
            assert_eq!(canonical_address(value).ok(), want, "canonical {value:#x}");
        }
    }
}
