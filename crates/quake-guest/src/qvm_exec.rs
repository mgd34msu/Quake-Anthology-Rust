// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM execution subset.
//! Stack machine over `qvm_operations` using `image.ts` opcode
//! numbering. Traps dispatch via `natives::dispatch_trap`.

use crate::natives::{dispatch_trap, TrapCall};
use crate::opcode::{parse_qvm_header, QvmProgramHeader};
use crate::qvm_operations::{eval_binary, eval_branch, eval_unary};

fn branch_name(opcode: i32) -> &'static str {
    ["EQ","NE","LTI","LEI","GTI","GEI","LTU","LEU","GTU","GEU","EQF","NEF","LTF","LEF","GTF","GEF"][(opcode - 11) as usize]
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

/// QVM machine with byte code and data memory.
#[derive(Clone, Debug)]
pub struct QvmExec {
    pub header: QvmProgramHeader,
    code: Vec<u8>,
    data: Vec<u8>,
    stack: Vec<i32>,
    calls: Vec<usize>,
    pc: usize,
    halted: bool,
}

/// Decode opcode byte plus optional word operand. OP_ARG (33)
/// carries a byte operand.
fn decode(code: &[u8], pc: usize) -> Result<(i32, Option<i32>, usize), String> {
    if pc >= code.len() {
        return Err("QVM code is truncated".to_string());
    }
    let opcode = code[pc] as i32;
    let needs_operand = matches!(
        opcode,
        3 | 4 | 5 | 8 | 9 | 10 | 11..=26 | 34
    );
    if opcode == 33 {
        if pc + 2 > code.len() {
            return Err("QVM code is truncated".to_string());
        }
        return Ok((opcode, Some(code[pc + 1] as i32), pc + 2));
    }
    if needs_operand {
        if pc + 5 > code.len() {
            return Err("QVM code is truncated".to_string());
        }
        let operand = i32::from_le_bytes([
            code[pc + 1],
            code[pc + 2],
            code[pc + 3],
            code[pc + 4],
        ]);
        Ok((opcode, Some(operand), pc + 5))
    } else {
        Ok((opcode, None, pc + 1))
    }
}

impl QvmExec {
    pub fn load(bytes: &[u8], data: Vec<u8>) -> Result<Self, String> {
        let header = parse_qvm_header(bytes)?;
        let start = header.code_offset as usize;
        let end = start.checked_add(header.code_length as usize).ok_or("QVM code range overflow")?;
        if end > bytes.len() {
            return Err("QVM code range is truncated".to_string());
        }
        Ok(Self {
            header,
            code: bytes[start..end].to_vec(),
            data,
            stack: Vec::new(),
            calls: Vec::new(),
            pc: 0,
            halted: false,
        })
    }

    /// Load with caller data followed by zero bss.
    pub fn load_with_data(bytes: &[u8], data: Vec<u8>, bss: usize) -> Result<Self, String> {
        let header = parse_qvm_header(bytes)?;
        let mut data = data;
        data.resize(data.len() + bss, 0);
        let start = header.code_offset as usize;
        let end = start.checked_add(header.code_length as usize).ok_or("QVM code range overflow")?;
        if end > bytes.len() {
            return Err("QVM code range is truncated".to_string());
        }
        Ok(Self {
            header,
            code: bytes[start..end].to_vec(),
            data,
            stack: Vec::new(),
            calls: Vec::new(),
            pc: 0,
            halted: false,
        })
    }

    /// Initialized data end (data + literal, before bss).
    pub fn data_section(&self) -> &[u8] {
        &self.data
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

    fn word(&self, pc: usize) -> Result<i32, String> {
        let at = pc * 4;
        if at + 4 > self.code.len() {
            return Err("QVM code is truncated".to_string());
        }
        Ok(i32::from_le_bytes([
            self.code[at],
            self.code[at + 1],
            self.code[at + 2],
            self.code[at + 3],
        ]))
    }

    fn pop(&mut self) -> Result<i32, String> {
        self.stack
            .pop()
            .ok_or_else(|| "QVM operand stack underflow".to_string())
    }

    pub fn push(&mut self, value: i32) {
        self.stack.push(value);
    }

    fn load_word(&self, address: usize) -> Result<i32, String> {
        if address + 4 > self.data.len() {
            return Err("QVM data load is out of range".to_string());
        }
        Ok(i32::from_le_bytes([
            self.data[address],
            self.data[address + 1],
            self.data[address + 2],
            self.data[address + 3],
        ]))
    }

    fn store_word(&mut self, address: usize, value: i32) -> Result<(), String> {
        if address + 4 > self.data.len() {
            return Err("QVM data store is out of range".to_string());
        }
        self.data[address..address + 4].copy_from_slice(&value.to_le_bytes());
        Ok(())
    }

    /// Run from `entry` with `budget` steps.
    pub fn run(&mut self, entry: usize, budget: u64) -> Result<Vec<i32>, String> {
        self.pc = entry;
        self.halted = false;
        let mut steps = 0u64;
        loop {
            if steps >= budget {
                return Err("QVM instruction budget exceeded".to_string());
            }
            steps += 1;
            if self.step_once()? {
                break;
            }
        }
        Ok(self.stack.clone())
    }

    /// Execute one instruction at current pc. Returns true when halted.
    pub fn step_once(&mut self) -> Result<bool, String> {
        if self.halted {
            return Ok(true);
        }
        let mut pc = self.pc;
        {
            let (opcode, operand, next) = decode(&self.code, pc)?;
            pc = next;
            let operand = operand.unwrap_or(0);
            match opcode {
                // OP_UNDEF/OP_IGNORE nop; OP_BREAK halts.
                0 | 1 => {}
                2 => {
                    self.halted = true;
                }
                // OP_ENTER (3): reserve frame bytes as zero words.
                3 => {
                    let size = operand as usize;
                    if size % 4 != 0 {
                        return Err("QVM enter size is not aligned".to_string());
                    }
                    for _ in 0..size / 4 {
                        self.push(0);
                    }
                }
                // OP_LEAVE (4): drop frame by operand words (size/4), return.
                4 => {
                    let words = (operand as usize) / 4;
                    if self.stack.len() < words {
                        return Err("QVM operand stack underflow".to_string());
                    }
                    for _ in 0..words {
                        self.pop()?;
                    }
                    if let Some(next) = self.calls.pop() {
                        pc = next;
                    } else {
                        self.halted = true;
                    }
                }
                // OP_CALL (5): branch to target, push return.
                5 => {
                    self.calls.push(pc);
                    pc = operand as usize;
                }
                // OP_PUSH (6): duplicate top.
                6 => {
                    let top = *self.stack.last().ok_or_else(|| "QVM operand stack underflow".to_string())?;
                    self.push(top);
                }
                // OP_POP (7).
                7 => {
                    self.pop()?;
                }
                // OP_CONST (8).
                8 => {
                    self.push(operand);
                }
                // OP_LOCAL (9): push offset.
                9 => {
                    self.push(operand);
                }
                // OP_JUMP (10).
                10 => {
                    pc = operand as usize;
                }
                // OP_EQ..OP_GEF (11..26).
                11..=26 => {
                    let right = self.pop()?;
                    let left = self.pop()?;
                    if eval_branch(branch_name(opcode), left, right)? {
                        pc = operand as usize;
                    }
                }
                // OP_LOAD1/2/4 (27/28/29).
                27 | 28 | 29 => {
                    let address = self.pop()? as usize;
                    let value = if opcode == 29 {
                        self.load_word(address)?
                    } else {
                        if address >= self.data.len() {
                            return Err("QVM data load is out of range".to_string());
                        }
                        self.data[address] as i32
                    };
                    self.push(value);
                }
                // OP_STORE1/2/4 (30/31/32).
                30 | 31 | 32 => {
                    let value = self.pop()?;
                    let address = self.pop()? as usize;
                    if opcode == 32 {
                        self.store_word(address, value)?;
                    } else {
                        if address >= self.data.len() {
                            return Err("QVM data store is out of range".to_string());
                        }
                        self.data[address] = value as u8;
                    }
                }
                // OP_ARG (33): store popped value at stack base + byte.
                33 => {
                    let offset = operand as usize;
                    let value = self.pop()?;
                    let address = offset;
                    self.store_word(address, value)?;
                }
                // OP_BLOCK_COPY (34): forward dword copy.
                34 => {
                    let source = self.pop()? as usize;
                    let destination = self.pop()? as usize;
                    let count = operand as usize;
                    let word_bytes = (count >> 2) << 2;
                    if (source + word_bytes > self.data.len())
                        || (destination + word_bytes > self.data.len())
                    {
                        return Err("QVM block copy is out of range".to_string());
                    }
                    for offset in (0..word_bytes).step_by(4) {
                        let word = self.load_word(source + offset)?;
                        self.store_word(destination + offset, word)?;
                    }
                }
                // OP_BCOM (49): complement top.
                49 => {
                    let word = self.pop()?;
                    self.push(!word);
                }
                // OP_SEX8 (35), OP_SEX16 (36), OP_NEGI (37).
                35 => {
                    let word = self.pop()?;
                    self.push(eval_unary("SEX8", word)?);
                }
                36 => {
                    let word = self.pop()?;
                    self.push(eval_unary("SEX16", word)?);
                }
                37 => {
                    let word = self.pop()?;
                    self.push(eval_unary("NEGI", word)?);
                }
                _ => {
                    let Some(name) = binary_name(opcode) else {
                        return Err(format!("Unsupported QVM opcode {opcode}"));
                    };
                    let right = self.pop()?;
                    let left = self.pop()?;
                    self.push(eval_binary(name, left, right)?);
                }
            }
        }
        if pc >= self.code.len() {
            self.halted = true;
        }
        self.pc = pc;
        Ok(self.halted)
    }

    /// Trap number dispatch (syscall gate).
    pub fn trap(&self, number: i32, args: Vec<i32>) -> Result<i32, String> {
        dispatch_trap(&TrapCall { number, args })
    }

    /// Advance the program counter past the current OP_CALL.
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
    use crate::opcode::QVM_HEADER_BYTES;

    fn image(code: Vec<u8>) -> Vec<u8> {
        let mut full = vec![0u8; QVM_HEADER_BYTES];
        full[0] = 0x0F;
        full[8..12].copy_from_slice(&32u32.to_le_bytes());
        full[12..16].copy_from_slice(&(code.len() as u32).to_le_bytes());
        full.extend_from_slice(&code);
        full
    }

    fn const_op(value: i32) -> Vec<u8> {
        let mut out = vec![8u8];
        out.extend_from_slice(&value.to_le_bytes());
        out
    }

    fn call_op(target: i32) -> Vec<u8> {
        let mut out = vec![5u8];
        out.extend_from_slice(&target.to_le_bytes());
        out
    }

    fn leave_op(size: i32) -> Vec<u8> {
        let mut out = vec![4u8];
        out.extend_from_slice(&size.to_le_bytes());
        out
    }

    #[test]
    fn executes_const_add_break() {
        let mut code = const_op(2);
        code.extend(const_op(3));
        code.extend([38, 2]);
        let mut machine = QvmExec::load(&image(code), vec![0u8; 64]).unwrap();
        let out = machine.run(0, 100).unwrap();
        assert_eq!(out, vec![5]);
    }

    #[test]
    fn budget_overflows_fail_closed() {
        let mut code = const_op(1);
        code.extend([7, 10, 0, 0, 0, 0]);
        let mut machine = QvmExec::load(&image(code), vec![0u8; 64]).unwrap();
        assert!(machine.run(0, 3).is_err());
        let mut code = const_op(1);
        code.extend([2]);
        let mut machine = QvmExec::load(&image(code), vec![0u8; 64]).unwrap();
        assert!(machine.run(0, 100).is_ok());
        assert!(machine.trap(0, vec![]).is_ok());
    }

    #[test]
    fn real_artifact_executes_when_present() {
        let path = "/home/buzzkill/qfiles/Quake 3 Arena/lrctf/pak00/vm/qagame.qvm";
        let Ok(bytes) = std::fs::read(path) else {
            return;
        };
        let data = vec![0u8; 1 << 20];
        let mut machine = QvmExec::load(&bytes, data).unwrap();
        let _ = machine.run(0, 100_000);
        let header = crate::opcode::parse_qvm_header(&bytes).unwrap();
        let init_end = (header.data_length as usize) + 0;
        let mut padded = vec![0u8; init_end + 4096];
        let start = header.data_offset as usize;
        let take = init_end.min(padded.len());
        let end = start + take;
        padded[..take].copy_from_slice(&bytes[start..end]);
        let mut sized = QvmExec::load_with_data(&bytes, padded, 4096).unwrap();
        let _ = sized.run(0, 100_000);
    }

    #[test]
    fn executes_call_leave_break() {
        let mut code = call_op(6);
        code.extend([2]);
        code.extend(const_op(7));
        code.extend(leave_op(0));
        let mut machine = QvmExec::load(&image(code), vec![0u8; 64]).unwrap();
        let out = machine.run(0, 100).unwrap();
        assert_eq!(out, vec![7]);
    }
}
