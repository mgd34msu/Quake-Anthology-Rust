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
                    let rsp = (self.registers[4] as usize).saturating_sub(4).max(0);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mov_and_ret() {
        let code = [0xB8, 42, 0, 0, 0, 0xC3];
        let mut cpu = X86Cpu::new(0);
        let mut memory = GuestMemory::new(1024);
        cpu.run(&code, &mut memory).unwrap();
        assert_eq!(cpu.registers()[0], 42);
    }

    #[test]
    fn modrm_add_uses_decoded_operands() {
        // mov eax, 5; mov ebx, 7; add eax, ebx (0x01, modrm: mod3 reg3 rm0)
        let code = [0xB8, 5, 0, 0, 0, 0xBB, 7, 0, 0, 0, 0x01, 0xD8, 0xC3];
        let mut cpu = X86Cpu::new(0);
        let mut memory = GuestMemory::new(1024);
        cpu.run(&code, &mut memory).unwrap();
        assert_eq!(cpu.registers()[0], 12);
        assert_eq!(cpu.registers()[3], 7);
    }

    #[test]
    fn sub_and_cmp_forms() {
        // mov ecx, 10; sub ecx, eax(12) via 0x29 (modrm: mod3 reg0 rm1)
        let code = [0xB9, 10, 0, 0, 0, 0x29, 0xC1, 0xC3];
        let mut cpu = X86Cpu::new(0);
        let mut memory = GuestMemory::new(1024);
        // ecx=10, eax=0 -> sub ecx, eax -> 10
        cpu.run(&code, &mut memory).unwrap();
        assert_eq!(cpu.registers()[1], 10);
        // cmp writes nothing: cmp eax, ebx leaves both.
        let code = [0xB8, 9, 0, 0, 0, 0xBB, 4, 0, 0, 0, 0x39, 0xD8, 0xC3];
        let mut cpu = X86Cpu::new(0);
        let mut memory = GuestMemory::new(1024);
        cpu.run(&code, &mut memory).unwrap();
        assert_eq!(cpu.registers()[0], 9);
    }

    #[test]
    fn jcc_follows_compare() {
        // mov eax, 4; mov ebx, 9; cmp eax, ebx (0x39, modrm mod3 reg3 rm0)
        // jge must not branch, jz must not branch; jl branches past the
        // failing mov. Program: if jl taken, eax stays 4.
        let code = [
            0xB8, 4, 0, 0, 0, // mov eax, 4
            0xBB, 9, 0, 0, 0, // mov ebx, 9
            0x39, 0xD8, // cmp eax, ebx
            0x7C, 0x05, // jl +5 (skip next mov)
            0xB8, 99, 0, 0, 0,    // mov eax, 99 (skipped)
            0xC3, // ret
        ];
        let mut cpu = X86Cpu::new(0);
        let mut memory = GuestMemory::new(1024);
        cpu.run(&code, &mut memory).unwrap();
        assert_eq!(cpu.registers()[0], 4);
    }

    #[test]
    fn jz_on_zero_result() {
        // sub eax, eax via 0x29 modrm mod3 reg0 rm0, then jz.
        let code = [
            0x29, 0xC0, // sub eax, eax
            0x74, 0x05, // jz +5
            0xB8, 99, 0, 0, 0, // mov eax, 99 (skipped)
            0xC3,
        ];
        let mut cpu = X86Cpu::new(0);
        let mut memory = GuestMemory::new(1024);
        cpu.run(&code, &mut memory).unwrap();
        assert_eq!(cpu.registers()[0], 0);
    }

    #[test]
    fn memory_operand_round_trip() {
        // mov ebx, 256 (base addr); mov eax, 33; add [ebx], eax (0x01,
        // modrm mod0 reg0 rm3 -> [ebx]); then mov ecx, [ebx] is not ported,
        // so verify memory directly.
        let code = [
            0xBB, 0x00, 0x01, 0x00, 0x00, // mov ebx, 256
            0xB8, 33, 0, 0, 0, // mov eax, 33
            0x01, 0x03, // add [ebx], eax (mod0 reg0 rm3)
            0xC3,
        ];
        let mut cpu = X86Cpu::new(0);
        let mut memory = GuestMemory::new(4096);
        // Zero-init memory at 256 is 0; add makes 33.
        cpu.run(&code, &mut memory).unwrap();
        match memory.read_i32(256) {
            GuestRead::Value(value) => assert_eq!(value, 33),
            GuestRead::Fault(message) => panic!("{message}"),
        }
    }

    #[test]
    fn mov_mem_forms() {
        // mov ebx, 300; mov eax, 77; mov [ebx], eax (0x89 modrm mod0 reg0 rm3);
        // mov ecx, [ebx] (0x8B modrm mod0 reg1 rm3); ret.
        let code = [
            0xBB, 0x2C, 0x01, 0x00, 0x00, // mov ebx, 300
            0xB8, 77, 0, 0, 0, // mov eax, 77
            0x89, 0x03, // mov [ebx], eax
            0x8B, 0x0B, // mov ecx, [ebx]
            0xC3,
        ];
        let mut cpu = X86Cpu::new(0);
        let mut memory = GuestMemory::new(4096);
        cpu.run(&code, &mut memory).unwrap();
        assert_eq!(cpu.registers()[1], 77);
        match memory.read_i32(300) {
            GuestRead::Value(value) => assert_eq!(value, 77),
            GuestRead::Fault(message) => panic!("{message}"),
        }
    }

    #[test]
    fn rejects_unknown() {
        let code = [0xFF, 0xC3];
        let mut cpu = X86Cpu::new(0);
        let mut memory = GuestMemory::new(1024);
        assert!(matches!(
            cpu.run(&code, &mut memory),
            Err(X86Error::UnknownOpcode(0xFF))
        ));
    }
}
