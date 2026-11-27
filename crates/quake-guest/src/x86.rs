// SPDX-License-Identifier: GPL-2.0-or-later
//! x86 execution subset.
//! Port of `src/guest/x86/` (push/pop/mov/call/ret/add fails closed).

use crate::memory::{GuestMemory, GuestRead, GuestWrite};
use crate::x86_decode::{X86Decoder, X86OperandKind};

#[derive(Debug, Clone)]
pub enum X86Error {
    Fault(String),
    UnknownOpcode(u8),
    StepLimit,
}

pub const MAX_X86_STEPS: usize = 100_000;

/// A resolved operand location.
#[derive(Clone, Copy)]
enum Location {
    Register(usize),
    Address(u32),
}

/// Minimal CPU: 8 i32 registers (rsp tracked), bounded steps.
pub struct X86Cpu {
    registers: [i32; 8],
    eip: usize,
    steps: usize,
    zero: bool,
    sign: bool,
    overflow: bool,
}

impl X86Cpu {
    pub fn new(entry: usize) -> Self {
        Self {
            registers: [0; 8],
            eip: entry,
            steps: 0,
            zero: false,
            sign: false,
            overflow: false,
        }
    }

    pub fn registers(&self) -> &[i32; 8] {
        &self.registers
    }

    fn set_flags_add(&mut self, a: i32, b: i32, result: i32) {
        self.zero = result == 0;
        self.sign = result < 0;
        self.overflow = (a > 0 && b > 0 && result < 0) || (a < 0 && b < 0 && result > 0);
    }

    fn set_flags_sub(&mut self, a: i32, b: i32, result: i32) {
        self.zero = result == 0;
        self.sign = result < 0;
        self.overflow = (a > 0 && b < 0 && result < 0) || (a < 0 && b > 0 && result > 0);
    }

    /// Condition evaluation for the jcc subset (signed comparisons).
    fn condition(&self, opcode: u8) -> bool {
        match opcode {
            0x74 => self.zero,                                // jz
            0x75 => !self.zero,                               // jnz
            0x7C => self.sign != self.overflow,               // jl
            0x7E => self.zero || self.sign != self.overflow,  // jle
            0x7D => self.sign == self.overflow,               // jge
            0x7F => !self.zero && self.sign == self.overflow, // jg
            _ => false,
        }
    }

    /// Reads a branch displacement (rel8 or rel32) and advances eip.
    fn read_branch(&mut self, code: &[u8], wide: bool) -> Result<i32, X86Error> {
        if wide {
            if self.eip + 4 > code.len() {
                return Err(X86Error::Fault("rel32 out of bounds".to_string()));
            }
            let rel = i32::from_le_bytes([
                code[self.eip],
                code[self.eip + 1],
                code[self.eip + 2],
                code[self.eip + 3],
            ]);
            self.eip += 4;
            Ok(rel)
        } else {
            let byte = *code
                .get(self.eip)
                .ok_or_else(|| X86Error::Fault("rel8 out of bounds".to_string()))?;
            self.eip += 1;
            Ok(byte as i8 as i32)
        }
    }

    /// Decodes the ModR/M byte at the current `eip` (prefixes/opcode are
    /// already consumed by `run`), resolving the effective offset from the
    /// current register values (TS semantics).
    fn decode(&mut self, code: &[u8]) -> Result<crate::x86_decode::ModRM, X86Error> {
        let limit = code.len().saturating_sub(1) as u64;
        let mut decoder = X86Decoder::new(code, 0, limit, self.eip as u64);
        let decoded = decoder.modrm(32, &|index, width| {
            let raw = self.registers[index as usize] as u32;
            if width == 16 {
                (raw & 0xffff) as u64
            } else {
                raw as u64
            }
        });
        let decoded = decoded.map_err(|error| X86Error::Fault(error.to_string()))?;
        self.eip += decoder.consumed();
        Ok(decoded)
    }

    /// Resolves a decoded operand to a location: register index or
    /// effective guest address.
    fn resolve(&self, operand: &X86OperandKind) -> Result<Location, X86Error> {
        match operand {
            X86OperandKind::Register { index, .. } => Ok(Location::Register(*index as usize)),
            X86OperandKind::Memory { offset, .. } => Ok(Location::Address(*offset as u32)),
        }
    }

    /// add/sub/cmp r/m32 and r32 forms.
    /// `0x01`/`0x29`/`0x39`: r/m +=|-=|cmp reg. `0x03`/`0x2B`/`0x3B`:
    /// reg +=|-=|cmp r/m.
    fn arithmetic(
        &mut self,
        opcode: u8,
        code: &[u8],
        memory: &mut GuestMemory,
    ) -> Result<(), X86Error> {
        let decoded = self.decode(code)?;
        let rm = self.resolve(&decoded.operand)?;
        let reg_index = decoded.register.index as usize;
        let reg_value = self.registers[reg_index];
        let rm_value = self.read(rm, memory)?;
        // r/m-directed: target = r/m, source = reg. reg-directed: the swap.
        let (target, target_value, source) = match opcode {
            0x01 | 0x29 | 0x39 => (rm, rm_value, reg_value),
            0x03 | 0x2B | 0x3B => (Location::Register(reg_index), reg_value, rm_value),
            _ => return Err(X86Error::UnknownOpcode(opcode)),
        };
        match opcode {
            0x01 | 0x03 => {
                let result = target_value.wrapping_add(source);
                self.write(target, result, memory)?;
                self.set_flags_add(target_value, source, result);
            }
            0x29 | 0x2B => {
                let result = target_value.wrapping_sub(source);
                self.write(target, result, memory)?;
                self.set_flags_sub(target_value, source, result);
            }
            0x39 | 0x3B => {
                let result = target_value.wrapping_sub(source);
                self.set_flags_sub(target_value, source, result);
            }
            _ => unreachable!(),
        }
        Ok(())
    }

    fn read(&self, location: Location, memory: &GuestMemory) -> Result<i32, X86Error> {
        match location {
            Location::Register(index) => Ok(self.registers[index]),
            Location::Address(address) => match memory.read_i32(address) {
                GuestRead::Value(value) => Ok(value),
                GuestRead::Fault(message) => Err(X86Error::Fault(message)),
            },
        }
    }

    fn write(
        &mut self,
        location: Location,
        value: i32,
        memory: &mut GuestMemory,
    ) -> Result<(), X86Error> {
        match location {
            Location::Register(index) => {
                self.registers[index] = value;
                Ok(())
            }
            Location::Address(address) => match memory.write_i32(address, value) {
                GuestWrite::Ok => Ok(()),
                GuestWrite::Fault(message) => Err(X86Error::Fault(message)),
            },
        }
    }

    /// Runs `code` in `memory` until RET on an empty call stack.
    pub fn run(&mut self, code: &[u8], memory: &mut GuestMemory) -> Result<(), X86Error> {
        let mut calls: Vec<usize> = Vec::new();
        loop {
            self.steps += 1;
            if self.steps > MAX_X86_STEPS {
                return Err(X86Error::StepLimit);
            }
            let opcode = *code
                .get(self.eip)
                .ok_or_else(|| X86Error::Fault("eip out of bounds".to_string()))?;
            self.eip += 1;
            match opcode {
                0x50..=0x57 => {
                    // push reg
                    let reg = (opcode - 0x50) as usize;
                    // Stack grows down from the top of memory.
                    let rsp = (self.registers[4] as usize).saturating_sub(4);
                    self.registers[4] = rsp as i32;
                    match memory.write_i32(rsp as u32, self.registers[reg]) {
                        GuestWrite::Ok => {}
                        GuestWrite::Fault(msg) => return Err(X86Error::Fault(msg)),
                    }
                }
                0x58..=0x5F => {
                    // pop reg
                    let reg = (opcode - 0x58) as usize;
                    let rsp = self.registers[4] as usize;
                    match memory.read_i32(rsp as u32) {
                        GuestRead::Value(value) => {
                            self.registers[reg] = value;
                            self.registers[4] = (rsp + 4) as i32;
                        }
                        GuestRead::Fault(msg) => return Err(X86Error::Fault(msg)),
                    }
                }
                0xB8..=0xBF => {
                    // mov eax, imm32 (simplified: only EAX/EBX)
                    let reg = (opcode - 0xB8) as usize;
                    if self.eip + 4 > code.len() {
                        return Err(X86Error::Fault("imm out of bounds".to_string()));
                    }
                    let value = i32::from_le_bytes([
                        code[self.eip],
                        code[self.eip + 1],
                        code[self.eip + 2],
                        code[self.eip + 3],
                    ]);
                    self.eip += 4;
                    self.registers[reg] = value;
                }
                0xE8 => {
                    // call rel32
                    if self.eip + 4 > code.len() {
                        return Err(X86Error::Fault("rel32 out of bounds".to_string()));
                    }
                    let rel = i32::from_le_bytes([
                        code[self.eip],
                        code[self.eip + 1],
                        code[self.eip + 2],
                        code[self.eip + 3],
                    ]);
                    self.eip += 4;
                    calls.push(self.eip);
                    self.eip = (self.eip as i32 + rel) as usize;
                }
                0xC3 => {
                    // ret
                    match calls.pop() {
                        Some(target) => self.eip = target,
                        None => return Ok(()),
                    }
                }
                0x01 | 0x03 | 0x29 | 0x2B | 0x39 | 0x3B => {
                    self.arithmetic(opcode, code, memory)?;
                }
                0x89 => {
                    // mov r/m32, r32
                    let decoded = self.decode(code)?;
                    let rm = self.resolve(&decoded.operand)?;
                    let value = self.registers[decoded.register.index as usize];
                    self.write(rm, value, memory)?;
                }
                0x8B => {
                    // mov r32, r/m32
                    let decoded = self.decode(code)?;
                    let rm = self.resolve(&decoded.operand)?;
                    let value = self.read(rm, memory)?;
                    self.registers[decoded.register.index as usize] = value;
                }
                0x74 | 0x75 | 0x7C | 0x7E | 0x7D | 0x7F => {
                    // jcc rel8
                    let rel = self.read_branch(code, false)?;
                    if self.condition(opcode) {
                        self.eip = (self.eip as i32 + rel) as usize;
                    }
                }
                0xEB => {
                    // jmp rel8
                    let rel = self.read_branch(code, false)?;
                    self.eip = (self.eip as i32 + rel) as usize;
                }
                0xE9 => {
                    // jmp rel32
                    let rel = self.read_branch(code, true)?;
                    self.eip = (self.eip as i32 + rel) as usize;
                }
                0x90 => {}
                0xCC => return Err(X86Error::Fault("int3".to_string())),
                other => return Err(X86Error::UnknownOpcode(other)),
            }
            if self.eip >= code.len() {
                return Ok(());
            }
        }
    }
}
