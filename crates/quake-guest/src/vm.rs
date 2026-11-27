// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM interpreter (subset).
//! Port of `src/guest/qvm/vm-interpreted.ts` (load/store/add/call/ret).
//!
//! Programs are little-endian QVM bytecode. This interpreter executes
//! the integer subset needed for gameplay helpers; float conversions
//! use the binary32 paths from `quake-core`.

use crate::memory::{GuestMemory, GuestRead, GuestWrite};
use crate::natives::{trap_arity, TrapCall};
use crate::opcode::QvmOpcode;

pub const MAX_STACK_DEPTH: usize = 4096;
pub const MAX_STEPS: usize = 1_000_000;

#[derive(Debug, Clone)]
pub enum VmError {
    Fault(String),
    StackOverflow,
    StepLimit,
    BadOpcode(u8),
    /// Syscall: the host receives the call and resumes with the result.
    Syscall(TrapCall),
}

pub struct QvmVm<'a> {
    code: &'a [u8],
    memory: &'a mut GuestMemory,
    stack: Vec<i32>,
    pc: usize,
    steps: usize,
    call_depth: usize,
    frame_locals: Vec<Vec<i32>>,
}

impl<'a> QvmVm<'a> {
    pub fn new(code: &'a [u8], memory: &'a mut GuestMemory) -> Self {
        Self {
            code,
            memory,
            stack: Vec::new(),
            pc: 0,
            steps: 0,
            call_depth: 0,
            frame_locals: Vec::new(),
        }
    }

    fn push(&mut self, value: i32) -> Result<(), VmError> {
        if self.stack.len() >= MAX_STACK_DEPTH {
            return Err(VmError::StackOverflow);
        }
        self.stack.push(value);
        Ok(())
    }

    fn pop(&mut self) -> Result<i32, VmError> {
        self.stack
            .pop()
            .ok_or_else(|| VmError::Fault("stack underflow".to_string()))
    }

    fn read_u8(&mut self) -> Result<u8, VmError> {
        let value = *self
            .code
            .get(self.pc)
            .ok_or_else(|| VmError::Fault("pc out of bounds".to_string()))?;
        self.pc += 1;
        Ok(value)
    }

    fn read_i32(&mut self) -> Result<i32, VmError> {
        if self.pc + 4 > self.code.len() {
            return Err(VmError::Fault("pc out of bounds".to_string()));
        }
        let value = i32::from_le_bytes([
            self.code[self.pc],
            self.code[self.pc + 1],
            self.code[self.pc + 2],
            self.code[self.pc + 3],
        ]);
        self.pc += 4;
        Ok(value)
    }

    /// Pushes a syscall result and resumes execution (host side).
    pub fn push_result(&mut self, value: i32) -> Result<(), VmError> {
        self.push(value)
    }

    /// Runs until `Ret` or the end of code. Returns the return value.
    pub fn run(&mut self) -> Result<i32, VmError> {
        loop {
            self.steps += 1;
            if self.steps > MAX_STEPS {
                return Err(VmError::StepLimit);
            }
            let opcode = self.read_u8()?;
            match opcode {
                0 => {
                    // Load: address on stack, value pushed.
                    let address = self.pop()? as u32;
                    match self.memory.read_i32(address) {
                        GuestRead::Value(value) => self.push(value)?,
                        GuestRead::Fault(msg) => return Err(VmError::Fault(msg)),
                    }
                }
                1 => {
                    // Store: value then address.
                    let value = self.pop()?;
                    let address = self.pop()? as u32;
                    match self.memory.write_i32(address, value) {
                        GuestWrite::Ok => {}
                        GuestWrite::Fault(msg) => return Err(VmError::Fault(msg)),
                    }
                }
                2 => {
                    let value = self.read_i32()?;
                    self.push(value)?;
                }
                3 => {
                    self.pop()?;
                }
                21 => {
                    let rhs = self.pop()?;
                    let lhs = self.pop()?;
                    self.push(lhs.wrapping_add(rhs))?;
                }
                23 => {
                    let rhs = self.pop()?;
                    let lhs = self.pop()?;
                    self.push(lhs.wrapping_sub(rhs))?;
                }
                25 => {
                    let rhs = self.pop()?;
                    let lhs = self.pop()?;
                    self.push(lhs.wrapping_mul(rhs))?;
                }
                27 => {
                    let rhs = self.pop()?;
                    let lhs = self.pop()?;
                    if rhs == 0 {
                        return Err(VmError::Fault("division by zero".to_string()));
                    }
                    self.push(lhs.wrapping_div(rhs))?;
                }
                51 => {
                    // Call: target on stack.
                    let target = self.pop()?;
                    // The QVM call convention encodes level as
                    // (level << 24) | (target & 0xffffff). Decode it.
                    let _level = target >> 24;
                    let offset = (target & 0x00ff_ffff) as usize;
                    if offset == 0 {
                        // Syscall: trap number then its argument words.
                        let number = self.pop()?;
                        let arity = trap_arity(number)
                            .ok_or_else(|| VmError::Fault(format!("unknown trap {number}")))?;
                        let mut args = Vec::with_capacity(arity);
                        for _ in 0..arity {
                            args.push(self.pop()?);
                        }
                        args.reverse();
                        return Err(VmError::Syscall(TrapCall { number, args }));
                    }
                    if offset >= self.code.len() {
                        return Err(VmError::Fault("call target out of bounds".to_string()));
                    }
                    // Sub-call: the simplest faithful port pushes the
                    // return address and jumps. Full call frames are
                    // beyond this subset.
                    self.call_depth += 1;
                    self.push((self.pc as i32) + 1)?;
                    self.pc = offset;
                }
                4 => {
                    // Cmpi: compare top two, push i32 comparison result.
                    let rhs = self.pop()?;
                    let lhs = self.pop()?;
                    let result = if lhs < rhs {
                        -1
                    } else if lhs > rhs {
                        1
                    } else {
                        0
                    };
                    self.push(result)?;
                }
                8 => {
                    // Jmp: unconditional jump to popped target.
                    let target = self.pop()? as usize;
                    if target >= self.code.len() {
                        return Err(VmError::Fault("jump target out of bounds".to_string()));
                    }
                    self.pc = target;
                }
                9 => {
                    // Jz: pop value, jump if zero.
                    let value = self.pop()?;
                    let target = self.read_i32()? as usize;
                    if value == 0 {
                        if target >= self.code.len() {
                            return Err(VmError::Fault("jump target out of bounds".to_string()));
                        }
                        self.pc = target;
                    }
                }
                10 => {
                    // Jnz: pop value, jump if nonzero.
                    let value = self.pop()?;
                    let target = self.read_i32()? as usize;
                    if value != 0 {
                        if target >= self.code.len() {
                            return Err(VmError::Fault("jump target out of bounds".to_string()));
                        }
                        self.pc = target;
                    }
                }
                52 => {
                    // Enter: allocate a locals frame.
                    let locals = self.read_i32()?;
                    assert!(locals >= 0, "Enter locals must be nonnegative");
                    self.frame_locals.push(vec![0i32; locals as usize]);
                }
                53 => {
                    // Leave: replace locals with saved frame pointer shape.
                    self.frame_locals.pop();
                }
                60 => {
                    // CVFI: float bits -> int (QVM binary32).
                    let bits = self.pop()? as u32;
                    let value = f32::from_bits(bits) as f64;
                    let result = if (-2147483648.0..2147483648.0).contains(&value) {
                        (value.trunc() as i64) as i32
                    } else {
                        i32::MIN
                    };
                    self.push(result)?;
                }
                61 => {
                    // CVIF: int -> float bits.
                    let value = self.pop()?;
                    let float = value as f32;
                    self.push(float.to_bits() as i32)?;
                }
                54 => {
                    if self.call_depth > 0 {
                        self.call_depth -= 1;
                        let target = self.pop()? as usize;
                        if target < self.code.len() {
                            self.pc = target;
                            continue;
                        }
                    }
                    return Ok(self.pop().unwrap_or(0));
                }
                11 => {
                    // Cmp: pop two, push comparison (signed).
                    let rhs = self.pop()?;
                    let lhs = self.pop()?;
                    self.push(lhs.cmp(&rhs) as i32)?;
                }
                12 => {
                    // Cmpu: unsigned comparison.
                    let rhs = self.pop()? as u32;
                    let lhs = self.pop()? as u32;
                    self.push(lhs.cmp(&rhs) as i32)?;
                }
                56 => {
                    // Switch: pop index, read jump table (count + targets).
                    let index = self.pop()? as usize;
                    let count = self.read_i32()? as usize;
                    // The table immediately follows in code. If index is
                    // in range, jump to table[index]; else fall through.
                    let table_start = self.pc;
                    // Consume the table from code regardless.
                    if table_start + count * 4 > self.code.len() {
                        return Err(VmError::Fault("switch table out of bounds".to_string()));
                    }
                    let target = if index < count {
                        u32::from_le_bytes([
                            self.code[table_start + index * 4],
                            self.code[table_start + index * 4 + 1],
                            self.code[table_start + index * 4 + 2],
                            self.code[table_start + index * 4 + 3],
                        ]) as usize
                    } else {
                        0
                    };
                    self.pc = table_start + count * 4;
                    if index < count {
                        if target >= self.code.len() {
                            return Err(VmError::Fault("switch target out of bounds".to_string()));
                        }
                        self.pc = target;
                    }
                }
                other if other == QvmOpcode::Cnst as u8 => {
                    let value = self.read_i32()?;
                    self.push(value)?;
                }
                _ => return Err(VmError::BadOpcode(opcode)),
            }
            if self.pc >= self.code.len() {
                return Ok(self.pop().unwrap_or(0));
            }
        }
    }
}
