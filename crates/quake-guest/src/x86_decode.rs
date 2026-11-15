// SPDX-License-Identifier: GPL-2.0-or-later
//! x86 decode: prefixes + ModR/M/SIB addressing with live register resolution.
//! Port of `src/guest/x86/decoder.ts` (`X86Decoder`, `registerOperand`).
//!
//! Unlike a static decoder, this resolves effective offsets from register
//! values at decode time exactly like TS, so callers consume `offset`
//! directly. Byte fetch faults mirror TS: the 15-byte architectural limit
//! and the CS limit are `X86ProcessorFault(13)`; fetching beyond the backing
//! slice stands in for an unmapped `fetchByte`.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum X86DecodeError {
    /// `X86ProcessorFault(13, detail)`.
    ProcessorFault {
        vector: u8,
        detail: &'static str,
        error_code: Option<u64>,
    },
    /// Fetching beyond the backing bytes (TS: unmapped `fetchByte`).
    OutOfBounds,
    /// Reserved prefix/register encoding (TS: `RangeError` paths).
    Unsupported(&'static str),
}

impl std::fmt::Display for X86DecodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ProcessorFault { vector, detail, .. } => {
                write!(f, "x86 processor fault (vector {vector}): {detail}")
            }
            Self::OutOfBounds => write!(f, "instruction fetch out of bounds"),
            Self::Unsupported(detail) => write!(f, "unsupported x86 encoding: {detail}"),
        }
    }
}

impl std::error::Error for X86DecodeError {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Segment {
    Es,
    Cs,
    Ss,
    Ds,
    Fs,
    Gs,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Repeat {
    None,
    F2,
    F3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Prefixes {
    pub operand_bits: u32,
    pub address_bits: u32,
    pub segment: Option<Segment>,
    pub repeat: Repeat,
    pub lock: bool,
    pub opcode: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct X86Operand {
    pub index: u8,
    /// High byte (AH/CH/DH/BH) for width-8 operands with index >= 4.
    pub high_byte: bool,
}

/// Decoded prefix/opcode head.
pub struct X86Decoder<'a> {
    code: &'a [u8],
    cs_base: u64,
    cs_limit: u64,
    start: u64,
    cursor: u64,
    consumed: Vec<u8>,
    prefetched: Option<&'a [u8]>,
    address_bits: u32,
    segment: Option<Segment>,
}

impl<'a> X86Decoder<'a> {
    /// `code[i]` is the byte at guest address `cs_base + i`. `start` is the
    /// initial absolute cursor (TS: `instructionPointer`).
    pub fn new(code: &'a [u8], cs_base: u64, cs_limit: u64, start: u64) -> Self {
        Self {
            code,
            cs_base,
            cs_limit,
            start,
            cursor: start,
            consumed: Vec::new(),
            prefetched: None,
            address_bits: 32,
            segment: None,
        }
    }

    /// Fetch-cache overlay (`prefetched` bytes replace live fetches by position).
    pub fn with_prefetched(mut self, prefetched: Option<&'a [u8]>) -> Self {
        self.prefetched = prefetched;
        self
    }

    /// Consumed bytes (instruction length so far).
    pub fn consumed(&self) -> usize {
        self.consumed.len()
    }

    /// The fetched bytes so far (`bytes` in TS).
    pub fn consumed_bytes(&self) -> Vec<u8> {
        self.consumed.clone()
    }

    /// The instruction start (`start` in TS), in cursor space.
    pub fn start(&self) -> u64 {
        self.start
    }

    /// The current cursor (`cursor` in TS), in cursor space.
    pub fn cursor(&self) -> u64 {
        self.cursor
    }

    /// Set the cursor (control transfers; `d.cursor = ...` in TS).
    pub fn set_cursor(&mut self, cursor: u64) {
        self.cursor = cursor;
    }

    /// `byte()`: 15-byte limit, CS limit, then prefetched-or-live fetch.
    pub fn byte(&mut self) -> Result<u8, X86DecodeError> {
        if self.consumed.len() >= 15 {
            return Err(X86DecodeError::ProcessorFault {
                vector: 13,
                detail: "Instruction exceeds the 15-byte architectural limit",
                error_code: Some(0),
            });
        }
        if self.cursor > self.cs_limit {
            return Err(X86DecodeError::ProcessorFault {
                vector: 13,
                detail: "Instruction exceeds CS limit",
                error_code: Some(0),
            });
        }
        let cached = self
            .prefetched
            .and_then(|bytes| bytes.get(self.consumed.len()));
        let byte = match cached {
            Some(byte) => *byte,
            None => {
                let offset = self.cursor.wrapping_sub(self.cs_base);
                *self
                    .code
                    .get(offset as usize)
                    .ok_or(X86DecodeError::OutOfBounds)?
            }
        };
        self.consumed.push(byte);
        self.cursor = if self.cursor == 0xffff_ffff {
            0
        } else {
            self.cursor + 1
        };
        Ok(byte)
    }

    /// Prefix loop: accumulates `66/67/f0/f2/f3/segment` prefixes, returns
    /// at the opcode byte (consumed).
    pub fn prefixes(&mut self) -> Result<Prefixes, X86DecodeError> {
        let mut prefixes = Prefixes {
            operand_bits: 32,
            address_bits: 32,
            segment: None,
            repeat: Repeat::None,
            lock: false,
            opcode: 0,
        };
        loop {
            match self.byte()? {
                0x66 => prefixes.operand_bits = 16,
                0x67 => {
                    prefixes.address_bits = 16;
                    self.address_bits = 16;
                }
                0xf0 => prefixes.lock = true,
                0xf2 => prefixes.repeat = Repeat::F2,
                0xf3 => prefixes.repeat = Repeat::F3,
                0x26 => {
                    prefixes.segment = Some(Segment::Es);
                    self.segment = Some(Segment::Es);
                }
                0x2e => {
                    prefixes.segment = Some(Segment::Cs);
                    self.segment = Some(Segment::Cs);
                }
                0x36 => {
                    prefixes.segment = Some(Segment::Ss);
                    self.segment = Some(Segment::Ss);
                }
                0x3e => {
                    prefixes.segment = Some(Segment::Ds);
                    self.segment = Some(Segment::Ds);
                }
                0x64 => {
                    prefixes.segment = Some(Segment::Fs);
                    self.segment = Some(Segment::Fs);
                }
                0x65 => {
                    prefixes.segment = Some(Segment::Gs);
                    self.segment = Some(Segment::Gs);
                }
                byte => {
                    prefixes.opcode = byte;
                    return Ok(prefixes);
                }
            }
        }
    }

    /// `immediate(width)`: `width` in bits (8/16/32), little-endian.
    pub fn immediate(&mut self, width: u32) -> Result<u64, X86DecodeError> {
        let mut value = 0u64;
        let mut offset = 0u32;
        while offset < width {
            value |= (self.byte()? as u64) << offset;
            offset += 8;
        }
        Ok(value)
    }

    /// `signed(width)`: sign-extended immediate.
    pub fn signed(&mut self, width: u32) -> Result<i64, X86DecodeError> {
        let value = self.immediate(width)?;
        let shift = 64 - width;
        Ok(((value << shift) as i64) >> shift)
    }
}

/// Register operand shape (`registerOperand`): index 0..7 with the width-8
/// high-byte alias rule. The `index` field keeps the original value (the
/// name is derived from the aliased index, as in TS).
pub fn register_operand(index: u8, width: u32) -> Result<(u8, bool), X86DecodeError> {
    if index > 7 {
        return Err(X86DecodeError::Unsupported("invalid i386 register index"));
    }
    Ok((index, width == 8 && index >= 4))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum X86OperandKind {
    Register {
        index: u8,
        high_byte: bool,
    },
    Memory {
        offset: u64,
        segment: Segment,
        stack_pointer_base: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModRM {
    pub byte: u8,
    pub group: u8,
    pub register: X86Operand,
    pub operand: X86OperandKind,
}

impl X86Decoder<'_> {
    /// `modrm(width)`: decodes group/register/operand, resolving the memory
    /// offset from `read_register(index, width) -> u64` (zero-extended
    /// register reads, exactly like TS `registers.read`).
    pub fn modrm(
        &mut self,
        width: u32,
        read_register: &dyn Fn(u8, u32) -> u64,
    ) -> Result<ModRM, X86DecodeError> {
        let byte = self.byte()?;
        let mode = byte >> 6;
        let group = (byte >> 3) & 7;
        let rm = byte & 7;
        let (reg_index, reg_high) = register_operand(group, width)?;
        let register = X86Operand {
            index: reg_index,
            high_byte: reg_high,
        };
        if mode == 3 {
            let (index, high_byte) = register_operand(rm, width)?;
            return Ok(ModRM {
                byte,
                group,
                register,
                operand: X86OperandKind::Register { index, high_byte },
            });
        }
        let mut offset: i64 = 0;
        let mut stack = false;
        let mut stack_pointer_base = false;
        if self.address_bits == 16 {
            let bx = read_register(3, 16) as i64;
            let bp = read_register(5, 16) as i64;
            let si = read_register(6, 16) as i64;
            let di = read_register(7, 16) as i64;
            match rm {
                0 => offset = bx + si,
                1 => offset = bx + di,
                2 => {
                    offset = bp + si;
                    stack = true;
                }
                3 => {
                    offset = bp + di;
                    stack = true;
                }
                4 => offset = si,
                5 => offset = di,
                6 => {
                    if mode == 0 {
                        offset = self.immediate(16)? as i64;
                    } else {
                        offset = bp;
                        stack = true;
                    }
                }
                _ => offset = bx,
            }
            if mode == 1 {
                offset += self.signed(8)?;
            } else if mode == 2 {
                offset += self.signed(16)?;
            }
        } else {
            if rm == 4 {
                let sib = self.byte()?;
                let scale = sib >> 6;
                let index = (sib >> 3) & 7;
                let base = sib & 7;
                if index != 4 {
                    offset += (read_register(index, 32) as i64) << scale;
                }
                if base == 5 && mode == 0 {
                    offset += self.immediate(32)? as i64;
                } else {
                    offset += read_register(base, 32) as i64;
                    stack = base == 4 || base == 5;
                    stack_pointer_base = base == 4;
                }
            } else if rm == 5 && mode == 0 {
                offset = self.immediate(32)? as i64;
            } else {
                offset = read_register(rm, 32) as i64;
                stack = rm == 5;
            }
            if mode == 1 {
                offset += self.signed(8)?;
            } else if mode == 2 {
                offset += self.signed(32)?;
            }
        }
        Ok(ModRM {
            byte,
            group,
            register,
            operand: X86OperandKind::Memory {
                offset: (offset as u64)
                    & if self.address_bits == 16 {
                        0xffff
                    } else {
                        0xffff_ffff
                    },
                segment: self.segment_or(stack),
                stack_pointer_base,
            },
        })
    }

    fn segment_or(&self, stack: bool) -> Segment {
        // TS: `this.segment ?? (stack ? "ss" : "ds")`.
        self.segment
            .unwrap_or(if stack { Segment::Ss } else { Segment::Ds })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    include!("x86_decode_goldens.rs");

    #[test]
    fn decode_matches_oracle() {
        for case in decode_cases() {
            let code = case.code.clone();
            let limit = code.len().saturating_sub(1) as u64;
            let mut decoder =
                X86Decoder::new(&code, 0, limit, 0).with_prefetched(case.prefetched.as_deref());
            let registers = case.registers;
            let read_register = |index: u8, width: u32| -> u64 {
                let raw = registers[index as usize] as u32 as u64;
                if width == 16 {
                    raw & 0xffff
                } else {
                    raw
                }
            };
            let run = (|| -> Result<(Prefixes, Option<ModRM>, usize), X86DecodeError> {
                let prefixes = decoder.prefixes()?;
                let modrm = match case.width {
                    Some(width) => Some(decoder.modrm(width, &read_register)?),
                    None => None,
                };
                Ok((prefixes, modrm, decoder.consumed()))
            })();
            if let Some(detail) = case.error {
                let error = run.unwrap_err();
                match error {
                    X86DecodeError::ProcessorFault { detail: got, .. } => {
                        assert_eq!(got, detail, "{}: fault detail", case.desc)
                    }
                    other => panic!("{}: expected processor fault, got {other:?}", case.desc),
                }
                continue;
            }
            let (prefixes, modrm, consumed) = run.unwrap();
            assert_eq!(Some(prefixes), case.prefixes, "{} prefixes", case.desc);
            match (modrm, case.modrm) {
                (None, None) => {}
                (Some(got), Some((byte, group, register, operand))) => {
                    assert_eq!(got.byte, byte, "{} modrm byte", case.desc);
                    assert_eq!(got.group, group, "{} modrm group", case.desc);
                    assert_eq!(got.register, register, "{} modrm register", case.desc);
                    assert_eq!(got.operand, operand, "{} modrm operand", case.desc);
                }
                (Some(_), None) => panic!("{}: unexpected modrm", case.desc),
                (None, Some(_)) => panic!("{}: missing modrm", case.desc),
            }
            assert_eq!(consumed, case.consumed, "{} consumed", case.desc);
        }
    }
}
