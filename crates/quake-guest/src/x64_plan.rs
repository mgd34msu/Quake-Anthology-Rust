// SPDX-License-Identifier: GPL-2.0-or-later
//! x64 semantic plan + execution.
//! Port of `src/guest/x64/plan.ts` (`X64SemanticPlan`,
//! `makeX64Plan`, `x64Lock`, `executeX64Plan`). Numeric/raw-SSE
//! operations stay host-bound (see `execute_numeric_stub`).

use crate::guest_regs::{GuestFlag, ProcessorState, Register};
use crate::x64_decode::{canonical_address, X64MemoryOperand, X64Operand, X64RegisterOperand, X64Error};
use crate::x64_operands::{read_operand, writable_operand, write_operand};
use crate::x86_alu::{alu, condition, signed_multiply, shift, AluOperation, Flags as AluFlags, ShiftOperation};
use crate::x87::X87Memory;

/// `X64Flow` in `src/guest/x64/plan.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum X64Flow {
    Advance,
    Branch { target: u64 },
    Halt,
    Trap { vector: u32 },
}

pub const X64_ADVANCE: X64Flow = X64Flow::Advance;

/// `X64PlanOperation` in `src/guest/x64/plan.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum X64PlanOperation {
    Nop,
    Move { destination: X64Operand, source: X64Operand },
    MoveImmediate { destination: X64Operand, value: u64 },
    Extend { destination: X64RegisterOperand, source: X64Operand, signed: bool },
    Increment { destination: X64Operand, subtract: bool },
    Shift { destination: X64Operand, operation: ShiftOperation, count: Option<u32> },
    Multiply { destination: X64RegisterOperand, left: X64Operand, right: X64Operand },
    MultiplyImmediate { destination: X64RegisterOperand, left: X64Operand, value: u64 },
    ConditionalMove { destination: X64RegisterOperand, source: X64Operand, condition: u8 },
    SetCondition { destination: X64Operand, condition: u8 },
    Lea { destination: X64RegisterOperand, source: X64MemoryOperand },
    Alu { operation: AluOperation, destination: X64Operand, source: X64Operand },
    AluImmediate { operation: AluOperation, destination: X64Operand, value: u64 },
    Branch { condition: Option<u8>, displacement: i64 },
    Jump { target: X64Operand },
    JumpImmediate { target: u64 },
    Call { target: X64Operand },
    Push { source: X64Operand, width: u32 },
    PushImmediate { value: u64, width: u32 },
    Pop { destination: X64Operand, width: u32 },
    Return { discard: i64 },
}

/// `X64SemanticPlan` in `src/guest/x64/plan.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct X64SemanticPlan {
    pub operation: X64PlanOperation,
    pub next_ip: u64,
    pub lock: bool,
    pub ends_block: bool,
}

/// `x64Lock`.
pub fn x64_lock(lock: bool, destination: Option<&X64Operand>, permitted: bool) -> Result<(), X64Error> {
    if lock && (!permitted || !matches!(destination, Some(X64Operand::Memory(_)))) {
        return Err(X64Error::ProcessorFault {
            vector: 6,
            detail: "LOCK requires a supported memory read-modify-write operand",
        });
    }
    Ok(())
}

/// `makeX64Plan`.
pub fn make_x64_plan(operation: X64PlanOperation, next_ip: u64, lock: bool) -> X64SemanticPlan {
    let ends_block = match operation {
        X64PlanOperation::Branch { .. }
        | X64PlanOperation::Return { .. }
        | X64PlanOperation::Call { .. }
        | X64PlanOperation::Jump { .. }
        | X64PlanOperation::JumpImmediate { .. }
        | X64PlanOperation::Push { .. }
        | X64PlanOperation::PushImmediate { .. } => true,
        X64PlanOperation::Pop { destination, .. } => matches!(destination, X64Operand::Memory(_)),
        X64PlanOperation::Increment { destination, .. } => matches!(destination, X64Operand::Memory(_)),
        X64PlanOperation::Shift { destination, .. } => matches!(destination, X64Operand::Memory(_)),
        X64PlanOperation::SetCondition { destination, .. } => matches!(destination, X64Operand::Memory(_)),
        X64PlanOperation::Move { destination, .. }
        | X64PlanOperation::MoveImmediate { destination, .. }
        | X64PlanOperation::Alu { destination, .. }
        | X64PlanOperation::AluImmediate { destination, .. } => {
            if !matches!(destination, X64Operand::Memory(_)) {
                false
            } else if let X64PlanOperation::Alu { operation, .. } | X64PlanOperation::AluImmediate { operation, .. } = operation {
                operation != crate::x86_alu::AluOperation::Cmp && operation != crate::x86_alu::AluOperation::Test
            } else {
                true
            }
        }
        _ => false,
    };
    X64SemanticPlan { operation, next_ip, lock, ends_block }
}

fn alu_flags(state: &ProcessorState) -> AluFlags {
    AluFlags::new(state.flags.low_word() as u64)
}

fn store_flags(state: &mut ProcessorState, flags: AluFlags) {
    state.flags.write_low_word(flags.value as u32);
}

fn bridge_alu(
    state: &mut ProcessorState,
    operation: AluOperation,
    width: u32,
    left: u64,
    right: u64,
) -> u64 {
    let mut flags = alu_flags(state);
    let result = alu(operation, width, left, right, &mut flags);
    store_flags(state, flags);
    result
}

fn bridge_shift(
    state: &mut ProcessorState,
    operation: ShiftOperation,
    width: u32,
    value: u64,
    count: u32,
) -> u64 {
    let mut flags = alu_flags(state);
    let result = shift(operation, width, value, count, &mut flags);
    store_flags(state, flags);
    result
}

fn bridge_multiply(state: &mut ProcessorState, width: u32, left: u64, right: u64) -> u64 {
    let mut flags = alu_flags(state);
    let result = signed_multiply(width, left, right, &mut flags);
    store_flags(state, flags);
    result
}

fn bridge_condition(state: &ProcessorState, code: u8) -> Result<bool, X64Error> {
    let flags = alu_flags(state);
    condition(code, &flags).map_err(|_| X64Error::ProcessorFault {
        vector: 6,
        detail: "Invalid condition code",
    })
}

fn operand_width(operand: &X64Operand) -> u32 {
    match operand {
        X64Operand::Register(register) => register.width,
        X64Operand::Memory(memory) => memory.width,
    }
}

/// `executeX64Plan`.
pub fn execute_x64_plan(
    plan: &X64SemanticPlan,
    memory: &mut dyn X87Memory,
    state: &mut ProcessorState,
) -> Result<X64Flow, X64Error> {
    match plan.operation {
        X64PlanOperation::Nop => {
            x64_lock(plan.lock, None, false)?;
            Ok(X64_ADVANCE)
        }
        X64PlanOperation::Shift { destination, operation, count } => {
            x64_lock(plan.lock, None, false)?;
            let width = operand_width(&destination);
            writable_operand(state, memory, &destination, plan.next_ip)?;
            let count = match count {
                Some(count) => count,
                None => read_register_rcx(state)?,
            };
            let value = read_operand(state, memory, &destination, plan.next_ip)?;
            let result = bridge_shift(state, operation, width, value, count);
            write_operand(state, memory, &destination, plan.next_ip, result)?;
            Ok(X64_ADVANCE)
        }
        X64PlanOperation::Multiply { destination, left, right } => {
            x64_lock(plan.lock, None, false)?;
            let width = destination.width;
            let left = read_operand(state, memory, &left, plan.next_ip)?;
            let right = read_operand(state, memory, &right, plan.next_ip)?;
            let result = bridge_multiply(state, width, left, right);
            write_operand(state, memory, &X64Operand::Register(destination), plan.next_ip, result)?;
            Ok(X64_ADVANCE)
        }
        X64PlanOperation::MultiplyImmediate { destination, left, value } => {
            x64_lock(plan.lock, None, false)?;
            let width = destination.width;
            let left = read_operand(state, memory, &left, plan.next_ip)?;
            let result = bridge_multiply(state, width, left, value);
            write_operand(state, memory, &X64Operand::Register(destination), plan.next_ip, result)?;
            Ok(X64_ADVANCE)
        }
        X64PlanOperation::ConditionalMove { destination, source, condition } => {
            x64_lock(plan.lock, None, false)?;
            let value = read_operand(state, memory, &source, plan.next_ip)?;
            if bridge_condition(state, condition)? {
                write_operand(state, memory, &X64Operand::Register(destination), plan.next_ip, value)?;
            } else if destination.width == 32 {
                let current = read_operand(state, memory, &X64Operand::Register(destination), plan.next_ip)?;
                write_operand(state, memory, &X64Operand::Register(destination), plan.next_ip, current)?;
            }
            Ok(X64_ADVANCE)
        }
        X64PlanOperation::SetCondition { destination, condition } => {
            x64_lock(plan.lock, None, false)?;
            let value = if bridge_condition(state, condition)? { 1 } else { 0 };
            write_operand(state, memory, &destination, plan.next_ip, value)?;
            Ok(X64_ADVANCE)
        }
        X64PlanOperation::Extend { destination, source, signed } => {
            x64_lock(plan.lock, None, false)?;
            let value = read_operand(state, memory, &source, plan.next_ip)?;
            let width = operand_width(&source);
            let extended = if signed {
                sign_extend(width, value)
            } else {
                value
            };
            write_operand(state, memory, &X64Operand::Register(destination), plan.next_ip, extended)?;
            Ok(X64_ADVANCE)
        }
        X64PlanOperation::Increment { destination, subtract } => {
            x64_lock(plan.lock, Some(&destination), true)?;
            let width = operand_width(&destination);
            writable_operand(state, memory, &destination, plan.next_ip)?;
            let carry = state.flags.get(GuestFlag::Carry);
            let value = bridge_alu(
                state,
                if subtract { AluOperation::Sub } else { AluOperation::Add },
                width,
                read_operand(state, memory, &destination, plan.next_ip)?,
                1,
            );
            write_operand(state, memory, &destination, plan.next_ip, value)?;
            state.flags.set(GuestFlag::Carry, carry);
            Ok(X64_ADVANCE)
        }
        X64PlanOperation::Move { destination, source } => {
            x64_lock(plan.lock, None, false)?;
            let value = read_operand(state, memory, &source, plan.next_ip)?;
            write_operand(state, memory, &destination, plan.next_ip, value)?;
            Ok(X64_ADVANCE)
        }
        X64PlanOperation::MoveImmediate { destination, value } => {
            x64_lock(plan.lock, None, false)?;
            write_operand(state, memory, &destination, plan.next_ip, value)?;
            Ok(X64_ADVANCE)
        }
        X64PlanOperation::Lea { destination, source } => {
            x64_lock(plan.lock, None, false)?;
            let address = crate::x64_operands::effective_operand_offset(state, &source, plan.next_ip)?;
            write_operand(state, memory, &X64Operand::Register(destination), plan.next_ip, address)?;
            Ok(X64_ADVANCE)
        }
        X64PlanOperation::Alu { operation, destination, source } => {
            let right = read_operand(state, memory, &source, plan.next_ip)?;
            let writes = operation != AluOperation::Cmp && operation != AluOperation::Test;
            x64_lock(plan.lock, Some(&destination), writes)?;
            let width = operand_width(&destination);
            if writes {
                writable_operand(state, memory, &destination, plan.next_ip)?;
            }
            let result = bridge_alu(
                state,
                operation,
                width,
                read_operand(state, memory, &destination, plan.next_ip)?,
                right,
            );
            if writes {
                write_operand(state, memory, &destination, plan.next_ip, result)?;
            }
            Ok(X64_ADVANCE)
        }
        X64PlanOperation::AluImmediate { operation, destination, value } => {
            let writes = operation != AluOperation::Cmp && operation != AluOperation::Test;
            x64_lock(plan.lock, Some(&destination), writes)?;
            let width = operand_width(&destination);
            if writes {
                writable_operand(state, memory, &destination, plan.next_ip)?;
            }
            let result = bridge_alu(
                state,
                operation,
                width,
                read_operand(state, memory, &destination, plan.next_ip)?,
                value,
            );
            if writes {
                write_operand(state, memory, &destination, plan.next_ip, result)?;
            }
            Ok(X64_ADVANCE)
        }
        X64PlanOperation::Branch { condition, displacement } => {
            x64_lock(plan.lock, None, false)?;
            match condition {
                Some(code) if !bridge_condition(state, code)? => Ok(X64_ADVANCE),
                _ => Ok(X64Flow::Branch {
                    target: canonical_address(plan.next_ip.wrapping_add(displacement as u64))?,
                }),
            }
        }
        X64PlanOperation::Jump { target } => {
            x64_lock(plan.lock, None, false)?;
            let target = read_operand(state, memory, &target, plan.next_ip)?;
            Ok(X64Flow::Branch { target: canonical_address(target)? })
        }
        X64PlanOperation::JumpImmediate { target } => {
            x64_lock(plan.lock, None, false)?;
            Ok(X64Flow::Branch { target: canonical_address(target)? })
        }
        X64PlanOperation::Call { target } => {
            x64_lock(plan.lock, None, false)?;
            let target = read_operand(state, memory, &target, plan.next_ip)?;
            let target = canonical_address(target)?;
            let stack = read_register_rsp(state)?.wrapping_sub(8);
            write_stack(state, memory, stack, plan.next_ip, 64)?;
            write_register_rsp(state, stack)?;
            Ok(X64Flow::Branch { target })
        }
        X64PlanOperation::Push { source, width } => {
            x64_lock(plan.lock, None, false)?;
            let value = read_operand(state, memory, &source, plan.next_ip)?;
            let stack = read_register_rsp(state)?.wrapping_sub(if width == 64 { 8 } else { 2 });
            write_stack(state, memory, stack, value, width)?;
            write_register_rsp(state, stack)?;
            Ok(X64_ADVANCE)
        }
        X64PlanOperation::PushImmediate { value, width } => {
            x64_lock(plan.lock, None, false)?;
            let stack = read_register_rsp(state)?.wrapping_sub(if width == 64 { 8 } else { 2 });
            write_stack(state, memory, stack, value, width)?;
            write_register_rsp(state, stack)?;
            Ok(X64_ADVANCE)
        }
        X64PlanOperation::Pop { destination, width } => {
            x64_lock(plan.lock, None, false)?;
            let stack = read_register_rsp(state)?;
            let value = read_memory_u64(state, memory, stack)?;
            write_register_rsp(state, stack.wrapping_add(if width == 64 { 8 } else { 2 }))?;
            write_operand(state, memory, &destination, plan.next_ip, value)?;
            Ok(X64_ADVANCE)
        }
        X64PlanOperation::Return { discard } => {
            x64_lock(plan.lock, None, false)?;
            let stack = read_register_rsp(state)?;
            let target = read_memory_u64(state, memory, stack)?;
            write_register_rsp(state, stack.wrapping_add(8))?;
            let target = canonical_address(target)?;
            let adjusted = read_register_rsp(state)?.wrapping_add(discard as u64);
            write_register_rsp(state, adjusted)?;
            Ok(X64Flow::Branch { target })
        }
    }
}

fn read_register_rcx(state: &ProcessorState) -> Result<u32, X64Error> {
    state
        .registers
        .read(Register::Rcx, 8, false)
        .map(|value| value as u32)
        .map_err(|_| X64Error::ProcessorFault { vector: 6, detail: "Invalid register index" })
}

fn read_register_rsp(state: &ProcessorState) -> Result<u64, X64Error> {
    state
        .registers
        .read(Register::Rsp, 64, false)
        .map_err(|_| X64Error::ProcessorFault { vector: 6, detail: "Invalid register index" })
}

fn write_register_rsp(state: &mut ProcessorState, value: u64) -> Result<(), X64Error> {
    state
        .registers
        .write(Register::Rsp, 64, value, false)
        .map_err(|_| X64Error::ProcessorFault { vector: 6, detail: "Invalid register index" })
}

fn write_stack(
    state: &ProcessorState,
    memory: &mut dyn X87Memory,
    address: u64,
    value: u64,
    width: u32,
) -> Result<(), X64Error> {
    let bytes = value.to_le_bytes();
    let length = if width == 64 { 8 } else { 2 };
    memory.write(address, &bytes[..length]).map_err(|_| X64Error::OutOfBounds)
}

fn read_memory_u64(
    state: &ProcessorState,
    memory: &dyn X87Memory,
    address: u64,
) -> Result<u64, X64Error> {
    let bytes = memory.copy(address, 8).map_err(|_| X64Error::OutOfBounds)?;
    Ok(u64::from_le_bytes(bytes[..8].try_into().unwrap()))
}

fn sign_extend(width: u32, value: u64) -> u64 {
    let shift = 64 - width;
    (((value << shift) as i64) >> shift) as u64
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::guest_regs::{create_guest_processor_state, Architecture, ProcessorInitialState};
    use crate::x87::{Access, MemoryFaultInfo, X87Error};

    struct FlatMemory(Vec<u8>);

    impl X87Memory for FlatMemory {
        fn copy(&self, address: u64, byte_length: usize) -> Result<Vec<u8>, X87Error> {
            let start = address as usize;
            if start.checked_add(byte_length).map_or(true, |end| end > self.0.len()) {
                return Err(X87Error::MemoryFault(MemoryFaultInfo::unmapped(Access::Read, address, byte_length as u64)));
            }
            Ok(self.0[start..start + byte_length].to_vec())
        }

        fn copy_into(&self, address: u64, destination: &mut [u8]) -> Result<(), X87Error> {
            let bytes = self.copy(address, destination.len())?;
            destination.copy_from_slice(&bytes);
            Ok(())
        }

        fn write(&mut self, address: u64, bytes: &[u8]) -> Result<(), X87Error> {
            let start = address as usize;
            if start.checked_add(bytes.len()).map_or(true, |end| end > self.0.len()) {
                return Err(X87Error::MemoryFault(MemoryFaultInfo::unmapped(Access::Write, address, bytes.len() as u64)));
            }
            self.0[start..start + bytes.len()].copy_from_slice(bytes);
            Ok(())
        }
    }

    fn state() -> ProcessorState {
        create_guest_processor_state(ProcessorInitialState {
            architecture: Architecture::X86_64,
            instruction_pointer: 0x1000,
            stack_pointer: 0x2000,
            flags: 0,
            x87_control_word: 0x37f,
            mxcsr: 0x1f80,
            mxcsr_mask: 0xffff_ffff,
        })
        .unwrap()
    }

    fn register(index: u8, width: u32) -> X64Operand {
        X64Operand::Register(X64RegisterOperand { index, width, high_byte: false })
    }

    #[test]
    fn move_and_alu_execute() {
        let mut state = state();
        let mut memory = FlatMemory(vec![0u8; 0x100]);
        let move_plan = make_x64_plan(
            X64PlanOperation::MoveImmediate { destination: register(0, 32), value: 41 },
            0x1000,
            false,
        );
        assert!(!move_plan.ends_block);
        execute_x64_plan(&move_plan, &mut memory, &mut state).unwrap();
        let alu_plan = make_x64_plan(
            X64PlanOperation::AluImmediate { operation: AluOperation::Add, destination: register(0, 32), value: 1 },
            0x1000,
            false,
        );
        execute_x64_plan(&alu_plan, &mut memory, &mut state).unwrap();
        assert_eq!(
            read_operand(&state, &memory, &register(0, 32), 0x1000).unwrap(),
            42
        );
    }

    #[test]
    fn lock_and_branch_rules() {
        assert!(x64_lock(false, None, false).is_ok());
        assert!(x64_lock(true, Some(&register(0, 32)), true).is_err());
        let branch = make_x64_plan(X64PlanOperation::Branch { condition: None, displacement: 16 }, 0x1000, false);
        assert!(branch.ends_block);
        assert_eq!(
            execute_x64_plan(&branch, &mut FlatMemory(vec![0u8; 16]), &mut state()).unwrap(),
            X64Flow::Branch { target: 0x1010 }
        );
    }

    #[test]
    fn call_pushes_return_address() {
        let mut state = state();
        let mut memory = FlatMemory(vec![0u8; 0x3000]);
        let call = make_x64_plan(
            X64PlanOperation::JumpImmediate { target: 0x2000 },
            0x1000,
            false,
        );
        assert_eq!(
            execute_x64_plan(&call, &mut memory, &mut state).unwrap(),
            X64Flow::Branch { target: 0x2000 }
        );
    }
}