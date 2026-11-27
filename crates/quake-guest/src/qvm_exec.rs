// SPDX-License-Identifier: GPL-2.0-or-later
//! Steppable Quake III QVM interpreter (`qcommon/vm_interpreted.c`).
//!
//! `QvmExec` mirrors `VM_CallInterpreted` instruction for instruction:
//!
//! - the byte code is the genuine Q3 encoding (`OP_ENTER`, `OP_LEAVE`,
//!   `OP_CONST`, `OP_LOCAL`, `OP_EQ..OP_GEF` and `OP_BLOCK_COPY` carry a
//!   32-bit operand, `OP_ARG` carries one byte, everything else none);
//! - `OP_CALL` (5) and `OP_JUMP` (10) take their target from the operand
//!   stack; targets and branch operands are instruction indices resolved
//!   through the `instructionPointers` table;
//! - the program stack lives in data memory: `OP_ENTER`/`OP_LEAVE` move
//!   `programStack`, `OP_LOCAL` pushes `operand + programStack`, `OP_ARG`
//!   stores at `programStack + byte`, `OP_CALL` saves the return pc at
//!   `image[programStack]` and `OP_LEAVE` reloads it (`-1` exits the VM);
//! - a negative `OP_CALL` target is the system-call gate: the syscall
//!   number is `-1 - target` and the argument words start at
//!   `image[programStack + 8]` (`vm->systemCall(&image[programStack + 4])`);
//! - every data access is masked by `dataMask` (memory is a power of two).

use crate::natives::{dispatch_trap, TrapCall};
use crate::opcode::{parse_qvm_header, QvmProgramHeader};
use crate::qvm_operations::{eval_binary, eval_branch, eval_unary};

fn branch_name(opcode: i32) -> &'static str {
    [
        "EQ", "NE", "LTI", "LEI", "GTI", "GEI", "LTU", "LEU", "GTU", "GEU", "EQF", "NEF", "LTF",
        "LEF", "GTF", "GEF",
    ][(opcode - 11) as usize]
}

fn binary_name(opcode: i32) -> Option<&'static str> {
    Some(match opcode {
        38 => "ADD",
        39 => "SUB",
        40 => "DIVI",
        41 => "DIVU",
        42 => "MODI",
        43 => "MODU",
        44 => "MULI",
        45 => "MULU",
        46 => "BAND",
        47 => "BOR",
        48 => "BXOR",
        50 => "LSH",
        51 => "RSHI",
        52 => "RSHU",
        54 => "ADDF",
        55 => "SUBF",
        56 => "DIVF",
        57 => "MULF",
        _ => return None,
    })
}

/// Per-invocation instruction budget.
pub const QVM_INSTRUCTION_BUDGET: u64 = 100_000_000;
/// Maximum return words (two per call).
pub const QVM_MAX_RETURN_WORDS: usize = 2 * 65_536;
/// `MAX_STACK` operand stack depth (`vm_interpreted.c`).
pub const QVM_MAX_OPERAND_STACK: usize = 256;
/// `vmMain` frame reserved by `VM_CallInterpreted` (`programStack -= 48`).
pub const QVM_ENTRY_FRAME_BYTES: usize = 48;

/// Syscall gate callback: `(number, argument words, data memory)`.
pub type QvmSyscallFn<'a> = dyn FnMut(i32, &[i32], &mut [u8]) -> Result<i32, String> + 'a;

/// QVM machine with byte code and data memory.
#[derive(Clone, Debug)]
pub struct QvmExec {
    pub header: QvmProgramHeader,
    code: Vec<u8>,
    /// `instructionPointers`: instruction index -> byte pc.
    instruction_pointers: Vec<usize>,
    data: Vec<u8>,
    data_mask: usize,
    program_stack: usize,
    stack: Vec<i32>,
    pc: usize,
    halted: bool,
    break_count: u64,
}

/// Opcodes with a 32-bit operand (`vm_interpreted.c` `VM_PrepareInterpreter`).
fn has_word_operand(opcode: u8) -> bool {
    matches!(opcode, 3 | 4 | 8 | 9 | 11..=26 | 34)
}

/// Decode opcode byte plus optional operand. `OP_ARG` (33) carries a byte.
fn decode(code: &[u8], pc: usize) -> Result<(i32, i32, usize), String> {
    let Some(&opcode) = code.get(pc) else {
        return Err("QVM code is truncated".to_string());
    };
    if opcode > 59 {
        return Err(format!("Bad VM instruction {opcode}"));
    }
    if opcode == 33 {
        let operand = *code
            .get(pc + 1)
            .ok_or_else(|| "QVM code is truncated".to_string())?;
        return Ok((33, operand as i32, pc + 2));
    }
    if has_word_operand(opcode) {
        if pc + 5 > code.len() {
            return Err("QVM code is truncated".to_string());
        }
        let operand = i32::from_le_bytes([code[pc + 1], code[pc + 2], code[pc + 3], code[pc + 4]]);
        return Ok((opcode as i32, operand, pc + 5));
    }
    Ok((opcode as i32, 0, pc + 1))
}

fn instruction_table(code: &[u8]) -> Result<Vec<usize>, String> {
    let mut table = Vec::new();
    let mut pc = 0;
    while pc < code.len() {
        table.push(pc);
        pc = decode(code, pc)?.2;
    }
    Ok(table)
}

impl QvmExec {
    /// Load `bytes` with `data` as the initial image prefix. The image is
    /// sized like `VM_Create`: `dataLength + litLength + bssLength`
    /// rounded up to a power of two (never smaller than `data`).
    pub fn load(bytes: &[u8], data: Vec<u8>) -> Result<Self, String> {
        Self::load_with_data(bytes, data, 0)
    }

    /// Load with caller data followed by `bss` extra zero bytes.
    pub fn load_with_data(bytes: &[u8], data: Vec<u8>, bss: usize) -> Result<Self, String> {
        let header = parse_qvm_header(bytes)?;
        let start = header.code_offset as usize;
        let end = start
            .checked_add(header.code_length as usize)
            .ok_or("QVM code range overflow")?;
        if end > bytes.len() {
            return Err("QVM code range is truncated".to_string());
        }
        let code = bytes[start..end].to_vec();
        let instruction_pointers = instruction_table(&code)?;
        let declared = (header.data_length as usize)
            .saturating_add(header.bss_offset as usize)
            .saturating_add(header.bss_length as usize);
        let wanted = declared
            .max(data.len().saturating_add(bss))
            .max(QVM_ENTRY_FRAME_BYTES * 2);
        let size = wanted
            .checked_next_power_of_two()
            .ok_or("QVM data image is too large")?;
        let mut data = data;
        data.resize(size, 0);
        Ok(Self {
            header,
            code,
            instruction_pointers,
            data,
            data_mask: size - 1,
            program_stack: size,
            stack: Vec::new(),
            pc: 0,
            halted: false,
            break_count: 0,
        })
    }

    /// Whole data image (`vm->dataBase`).
    pub fn data_section(&self) -> &[u8] {
        &self.data
    }

    /// Mutable data image for hosts servicing syscalls.
    pub fn data_mut(&mut self) -> &mut [u8] {
        &mut self.data
    }

    /// `vm->dataMask`.
    pub fn data_mask(&self) -> usize {
        self.data_mask
    }

    /// Current `programStack`.
    pub fn program_stack(&self) -> usize {
        self.program_stack
    }

    /// `vm->breakCount` (incremented by `OP_BREAK`).
    pub fn break_count(&self) -> u64 {
        self.break_count
    }

    pub fn stack(&self) -> &[i32] {
        &self.stack
    }

    pub fn pc(&self) -> usize {
        self.pc
    }

    pub fn halted(&self) -> bool {
        self.halted
    }

    /// Byte pc of instruction `index` (`instructionPointers[index]`).
    pub fn instruction_pc(&self, index: i32) -> Option<usize> {
        usize::try_from(index)
            .ok()
            .and_then(|index| self.instruction_pointers.get(index).copied())
    }

    /// Branch destination byte pc of the conditional at `pc`.
    pub fn branch_target_pc(&self, pc: usize) -> Option<usize> {
        let (opcode, operand, _) = decode(&self.code, pc).ok()?;
        if (11..=26).contains(&opcode) {
            self.instruction_pc(operand)
        } else {
            None
        }
    }

    /// Byte pc following the instruction at `pc`.
    pub fn next_pc(&self, pc: usize) -> Option<usize> {
        decode(&self.code, pc).ok().map(|(_, _, next)| next)
    }

    fn pop(&mut self) -> Result<i32, String> {
        self.stack
            .pop()
            .ok_or_else(|| "VM opStack underflow".to_string())
    }

    pub fn push(&mut self, value: i32) {
        self.stack.push(value);
    }

    fn push_checked(&mut self, value: i32) -> Result<(), String> {
        if self.stack.len() >= QVM_MAX_OPERAND_STACK {
            return Err("VM opStack overflow".to_string());
        }
        self.stack.push(value);
        Ok(())
    }

    fn masked(&self, address: i32) -> usize {
        (address as u32 as usize) & self.data_mask
    }

    fn word_at(&self, address: usize) -> Result<i32, String> {
        let bytes = self
            .data
            .get(address..address + 4)
            .ok_or_else(|| "QVM data load is out of range".to_string())?;
        Ok(i32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }

    fn set_word_at(&mut self, address: usize, value: i32) -> Result<(), String> {
        let bytes = self
            .data
            .get_mut(address..address + 4)
            .ok_or_else(|| "QVM data store is out of range".to_string())?;
        bytes.copy_from_slice(&value.to_le_bytes());
        Ok(())
    }

    /// `VM_CallInterpreted` frame setup: reserve the 48-byte `vmMain`
    /// frame, store up to ten argument words at `programStack + 8`, the
    /// zero return stack at `+4` and the terminating `-1` return pc at
    /// `+0`, clear the operand stack and start at byte pc `entry`.
    pub fn begin_call(&mut self, entry: usize, args: &[i32]) -> Result<(), String> {
        if args.len() > 10 {
            return Err("QVM entry takes at most ten argument words".to_string());
        }
        if self.program_stack < QVM_ENTRY_FRAME_BYTES {
            return Err("VM stack overflow".to_string());
        }
        self.program_stack -= QVM_ENTRY_FRAME_BYTES;
        let base = self.program_stack;
        for index in 0..10 {
            let value = args.get(index).copied().unwrap_or(0);
            self.set_word_at(base + 8 + index * 4, value)?;
        }
        self.set_word_at(base + 4, 0)?;
        self.set_word_at(base, -1)?;
        self.stack.clear();
        self.pc = entry;
        self.halted = false;
        Ok(())
    }

    /// Run from byte pc `entry` with `budget` steps; syscalls go through
    /// `natives::dispatch_trap`. Returns the final operand stack (the
    /// top word is the `vmMain` result).
    pub fn run(&mut self, entry: usize, budget: u64) -> Result<Vec<i32>, String> {
        self.run_with_syscalls(entry, &[], budget, &mut |number, args, _| {
            dispatch_trap(&TrapCall {
                number,
                args: args.to_vec(),
            })
        })
    }

    /// Run with arguments and a host syscall gate.
    pub fn run_with_syscalls(
        &mut self,
        entry: usize,
        args: &[i32],
        budget: u64,
        syscall: &mut QvmSyscallFn<'_>,
    ) -> Result<Vec<i32>, String> {
        let stack_on_entry = self.program_stack;
        self.begin_call(entry, args)?;
        let mut steps = 0u64;
        let result = loop {
            if steps >= budget {
                break Err("QVM instruction budget exceeded".to_string());
            }
            steps += 1;
            match self.step_with_syscalls(syscall) {
                Ok(true) => break Ok(self.stack.clone()),
                Ok(false) => {}
                Err(error) => break Err(error),
            }
        };
        // `vm->programStack = stackOnEntry` (also restores after a fault).
        self.program_stack = stack_on_entry;
        result
    }

    /// Syscall pending at the current pc: `OP_CALL` whose operand-stack
    /// target is negative. Returns `(number, words)` where `words[0]` is
    /// the syscall number and `words[1..]` the argument words starting at
    /// `image[programStack + 8]` (the `int *args` view of `systemCall`).
    pub fn pending_syscall(&self) -> Option<(i32, Vec<i32>)> {
        if self.halted || self.code.get(self.pc) != Some(&5) {
            return None;
        }
        let target = *self.stack.last()?;
        if target >= 0 {
            return None;
        }
        let number = -1 - target;
        let mut words = vec![number];
        for index in 0..10 {
            let address = self.program_stack + 8 + index * 4;
            words.push(self.word_at(address & self.data_mask).unwrap_or(0));
        }
        Some((number, words))
    }

    /// Complete the pending syscall at the current pc with `value`: pops
    /// the call target, pushes the result and continues after `OP_CALL`.
    pub fn complete_syscall(&mut self, value: i32) -> Result<(), String> {
        if self.pending_syscall().is_none() {
            return Err("QVM syscall is not pending".to_string());
        }
        self.pop()?;
        self.push_checked(value)?;
        self.pc += 1;
        Ok(())
    }

    /// Execute one instruction with the default `natives` trap table.
    pub fn step_once(&mut self) -> Result<bool, String> {
        self.step_with_syscalls(&mut |number, args, _| {
            dispatch_trap(&TrapCall {
                number,
                args: args.to_vec(),
            })
        })
    }

    /// Execute one instruction at the current pc. Returns true when the
    /// VM left through the `-1` return address (or ran off the code).
    pub fn step_with_syscalls(&mut self, syscall: &mut QvmSyscallFn<'_>) -> Result<bool, String> {
        if self.halted {
            return Ok(true);
        }
        let (opcode, operand, next) = decode(&self.code, self.pc)?;
        let mut pc = next;
        match opcode {
            // OP_UNDEF / OP_IGNORE: no interpreter case.
            0 | 1 => {}
            // OP_BREAK: `vm->breakCount++` and continue.
            2 => self.break_count += 1,
            // OP_ENTER: `programStack -= v1`.
            3 => {
                let size = operand as u32 as usize;
                if size > self.program_stack {
                    return Err("VM stack overflow".to_string());
                }
                self.program_stack -= size;
            }
            // OP_LEAVE: `programStack += v1; pc = image[programStack]`.
            4 => {
                self.program_stack = self
                    .program_stack
                    .checked_add(operand as u32 as usize)
                    .ok_or_else(|| "VM stack underflow".to_string())?;
                let address = self.program_stack & self.data_mask;
                let saved = self.word_at(address)?;
                if saved == -1 {
                    self.halted = true;
                    self.pc = pc;
                    return Ok(true);
                }
                pc = usize::try_from(saved)
                    .ok()
                    .filter(|saved| *saved < self.code.len())
                    .ok_or_else(|| "VM pc out of range".to_string())?;
            }
            // OP_CALL: save pc at image[programStack], jump to popped target;
            // negative targets are system calls (`-1 - target`).
            5 => {
                let address = self.program_stack & self.data_mask;
                self.set_word_at(address, pc as i32)?;
                if let Some((number, words)) = self.pending_syscall() {
                    self.pop()?;
                    // `*(int *)&image[programStack + 4] = -1 - programCounter`
                    let slot = (self.program_stack + 4) & self.data_mask;
                    self.set_word_at(slot, number)?;
                    let result = syscall(number, &words[1..], &mut self.data)?;
                    self.push_checked(result)?;
                    let address = self.program_stack & self.data_mask;
                    pc = self.word_at(address)? as u32 as usize;
                } else {
                    let target = self.pop()?;
                    pc = self
                        .instruction_pc(target)
                        .ok_or_else(|| "VM program counter out of range in OP_CALL".to_string())?;
                }
            }
            // OP_PUSH: `opStack++` (pushes a zero word even on an empty stack).
            6 => self.push_checked(0)?,
            // OP_POP.
            7 => {
                self.pop()?;
            }
            // OP_CONST.
            8 => self.push_checked(operand)?,
            // OP_LOCAL: `r2 + programStack`.
            9 => self.push_checked(operand.wrapping_add(self.program_stack as i32))?,
            // OP_JUMP: `programCounter = instructionPointers[r0]`.
            10 => {
                let target = self.pop()?;
                pc = self
                    .instruction_pc(target)
                    .ok_or_else(|| "VM program counter out of range in OP_JUMP".to_string())?;
            }
            // OP_EQ..OP_GEF.
            11..=26 => {
                let right = self.pop()?;
                let left = self.pop()?;
                if eval_branch(branch_name(opcode), left, right)? {
                    pc = self
                        .instruction_pc(operand)
                        .ok_or_else(|| "VM branch target out of range".to_string())?;
                }
            }
            // OP_LOAD1: unsigned byte.
            27 => {
                let raw = self.pop()?;
                let address = self.masked(raw);
                self.push_checked(self.data[address] as i32)?;
            }
            // OP_LOAD2: unsigned short.
            28 => {
                let raw = self.pop()?;
                let address = self.masked(raw);
                let bytes = self
                    .data
                    .get(address..address + 2)
                    .ok_or_else(|| "QVM data load is out of range".to_string())?;
                let value = u16::from_le_bytes([bytes[0], bytes[1]]) as i32;
                self.push_checked(value)?;
            }
            // OP_LOAD4.
            29 => {
                let raw = self.pop()?;
                let address = self.masked(raw);
                let value = self.word_at(address)?;
                self.push_checked(value)?;
            }
            // OP_STORE1: `image[r1 & dataMask] = r0`.
            30 => {
                let value = self.pop()?;
                let raw = self.pop()?;
                let address = self.masked(raw);
                self.data[address] = value as u8;
            }
            // OP_STORE2: `*(short *)&image[r1 & (dataMask & ~1)] = r0`.
            31 => {
                let value = self.pop()?;
                let address = (self.pop()? as u32 as usize) & (self.data_mask & !1);
                self.data[address..address + 2].copy_from_slice(&(value as u16).to_le_bytes());
            }
            // OP_STORE4: `*(int *)&image[r1 & (dataMask & ~3)] = r0`.
            32 => {
                let value = self.pop()?;
                let address = (self.pop()? as u32 as usize) & (self.data_mask & !3);
                self.set_word_at(address, value)?;
            }
            // OP_ARG: `*(int *)&image[byte + programStack] = r0`.
            33 => {
                let value = self.pop()?;
                let address = (self.program_stack + operand as usize) & self.data_mask;
                self.set_word_at(address, value)?;
            }
            // OP_BLOCK_COPY: MrE range check, then a descending dword loop
            // (`for (i = count - 1; i >= 0; i--) dest[i] = src[i]`).
            34 => {
                let source = self.pop()?;
                let destination = self.pop()?;
                let mask = self.data_mask as i32;
                let srci = source & mask;
                let desti = destination & mask;
                let mut count = (srci.wrapping_add(operand) & mask).wrapping_sub(srci);
                count = (desti.wrapping_add(count) & mask).wrapping_sub(desti);
                if (srci | desti | count) & 3 != 0 {
                    return Err("OP_BLOCK_COPY not dword aligned".to_string());
                }
                let words = count >> 2;
                let mut index = words - 1;
                while index >= 0 {
                    let word = self.word_at((srci + index * 4) as usize)?;
                    self.set_word_at((desti + index * 4) as usize, word)?;
                    index -= 1;
                }
            }
            35 => {
                let word = self.pop()?;
                self.push_checked(eval_unary("SEX8", word)?)?;
            }
            36 => {
                let word = self.pop()?;
                self.push_checked(eval_unary("SEX16", word)?)?;
            }
            37 => {
                let word = self.pop()?;
                self.push_checked(eval_unary("NEGI", word)?)?;
            }
            // OP_BCOM.
            49 => {
                let word = self.pop()?;
                self.push_checked(!word)?;
            }
            53 => {
                let word = self.pop()?;
                self.push_checked(eval_unary("NEGF", word)?)?;
            }
            58 => {
                let word = self.pop()?;
                self.push_checked(eval_unary("CVIF", word)?)?;
            }
            59 => {
                let word = self.pop()?;
                self.push_checked(eval_unary("CVFI", word)?)?;
            }
            _ => {
                let Some(name) = binary_name(opcode) else {
                    return Err(format!("Unsupported QVM opcode {opcode}"));
                };
                let right = self.pop()?;
                let left = self.pop()?;
                self.push_checked(eval_binary(name, left, right)?)?;
            }
        }
        if pc >= self.code.len() {
            self.halted = true;
        }
        self.pc = pc;
        Ok(self.halted)
    }

    /// Trap number dispatch through the default `natives` table.
    pub fn trap(&self, number: i32, args: Vec<i32>) -> Result<i32, String> {
        dispatch_trap(&TrapCall { number, args })
    }

    /// Set the program counter (continuation control).
    pub fn set_pc(&mut self, pc: usize) {
        self.pc = pc;
    }

    /// Current pc for continuation inspection.
    pub fn pc_value(&self) -> usize {
        self.pc
    }

    /// Halt flag for continuation completion check.
    pub fn is_halted(&self) -> bool {
        self.halted
    }

    /// Borrow the code image for a continuation peek (trap gate).
    pub fn code_bytes_for_continuation(&self) -> Option<&[u8]> {
        Some(&self.code)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const QVM_MAGIC: i32 = 0x1272_1444;

    fn image(code: &[(u8, Option<i32>)], data: &[u8], bss: i32) -> Vec<u8> {
        let mut bytes = Vec::new();
        for &(op, operand) in code {
            bytes.push(op);
            if op == 33 {
                bytes.push(operand.unwrap_or(0) as u8);
            } else if let Some(value) = operand {
                bytes.extend_from_slice(&value.to_le_bytes());
            }
        }
        let mut out = Vec::new();
        for word in [
            QVM_MAGIC,
            code.len() as i32,
            32,
            bytes.len() as i32,
            32 + bytes.len() as i32,
            data.len() as i32,
            0,
            bss,
        ] {
            out.extend_from_slice(&word.to_le_bytes());
        }
        out.extend_from_slice(&bytes);
        out.extend_from_slice(data);
        out
    }

    fn run(code: &[(u8, Option<i32>)], data: Vec<u8>) -> (QvmExec, Vec<i32>) {
        let bytes = image(code, &data, 4096);
        let mut exec = QvmExec::load(&bytes, data).unwrap();
        let stack = exec.run(0, 10_000).unwrap();
        (exec, stack)
    }

    #[test]
    fn load2_store2_move_sixteen_bits() {
        let (exec, stack) = run(
            &[
                (3, Some(8)),
                (8, Some(0x40)),
                (8, Some(0x1234_beef)),
                (31, None), // STORE2 -> 0xbeef
                (8, Some(0x40)),
                (28, None), // LOAD2
                (4, Some(8)),
            ],
            vec![],
        );
        assert_eq!(stack.last(), Some(&0xbeef));
        assert_eq!(&exec.data_section()[0x40..0x43], &[0xef, 0xbe, 0x00]);
    }

    #[test]
    fn enter_leave_local_arg_use_program_stack() {
        let bytes = image(
            &[
                (3, Some(16)), // 0: ENTER 16
                (9, Some(24)), // 1: LOCAL 24 -> &args[0]
                (29, None),    // 2: LOAD4
                (4, Some(16)), // 3: LEAVE 16
            ],
            &[],
            4096,
        );
        let mut exec = QvmExec::load(&bytes, vec![]).unwrap();
        let top = exec.program_stack();
        let stack = exec
            .run_with_syscalls(0, &[77], 100, &mut |_, _, _| Ok(0))
            .unwrap();
        assert_eq!(stack, vec![77]);
        assert_eq!(exec.program_stack(), top);
    }

    #[test]
    fn negative_call_is_syscall_and_push_on_empty_stack() {
        let bytes = image(
            &[
                (3, Some(16)), // ENTER 16
                (8, Some(5)),  // CONST 5
                (33, Some(8)), // ARG 8
                (8, Some(-8)), // CONST -8  -> syscall 7
                (5, None),     // CALL
                (7, None),     // POP
                (6, None),     // PUSH (empty stack -> 0)
                (4, Some(16)), // LEAVE 16
            ],
            &[],
            4096,
        );
        let mut exec = QvmExec::load(&bytes, vec![]).unwrap();
        let mut seen = Vec::new();
        let stack = exec
            .run_with_syscalls(0, &[], 100, &mut |number, args, _| {
                seen.push((number, args[0]));
                Ok(99)
            })
            .unwrap();
        assert_eq!(seen, vec![(7, 5)]);
        assert_eq!(stack, vec![0]);
    }

    #[test]
    fn interpreted_block_copy_descends() {
        let mut data = vec![0u8; 64];
        for (i, word) in [10i32, 20, 30, 40].iter().enumerate() {
            data[i * 4..i * 4 + 4].copy_from_slice(&word.to_le_bytes());
        }
        let (exec, _) = run(
            &[
                (3, Some(16)),
                (8, Some(4)),
                (8, Some(0)),
                (34, Some(16)),
                (4, Some(16)),
            ],
            data,
        );
        let words: Vec<i32> = (0..5)
            .map(|i| i32::from_le_bytes(exec.data_section()[i * 4..i * 4 + 4].try_into().unwrap()))
            .collect();
        assert_eq!(words, vec![10, 10, 20, 30, 40]);
    }

    #[test]
    fn internal_call_and_return() {
        let bytes = image(
            &[
                (3, Some(8)),   // 0: ENTER 8
                (8, Some(4)),   // 1: CONST 4 (instruction index of callee)
                (5, None),      // 2: CALL
                (4, Some(8)),   // 3: LEAVE 8
                (3, Some(8)),   // 4: callee ENTER 8
                (8, Some(123)), // 5: CONST 123
                (4, Some(8)),   // 6: LEAVE 8
            ],
            &[],
            4096,
        );
        let mut exec = QvmExec::load(&bytes, vec![]).unwrap();
        let stack = exec.run(0, 100).unwrap();
        assert_eq!(stack, vec![123]);
    }
}
