// SPDX-License-Identifier: GPL-2.0-or-later
//! x64 semantic plan + execution.
//! Port of `src/guest/x64/plan.ts` (`X64SemanticPlan`,
//! `makeX64Plan`, `x64Lock`, `executeX64Plan`). Numeric and raw-SSE
//! plans dispatch into the floating kernels (`x87_dispatch` for
//! x87-escape/0x9b, `sse` for 0F-family SSE, `raw_sse` for raw
//! moves/logic), mirroring the TS `executeNumericInstruction` /
//! `executeRawSse` arms of `executeX64Plan`.

use crate::guest_regs::{GuestFlag, ProcessorState, Register};
use crate::raw_sse::{execute_raw_sse, RawSseOperation, SseOperand, SseOutcome, SsePrefix};
use crate::sse::{execute_sse, SseContext, SseInstruction, SseState};
use crate::x64_decode::{
    canonical_address, X64Error, X64MemoryOperand, X64Operand, X64RegisterOperand,
};
use crate::x64_operands::{
    effective_operand_offset, read_operand, writable_operand, write_operand,
};
use crate::x86_alu::{
    alu, condition, shift, signed_multiply, AluOperation, Flags as AluFlags, ShiftOperation,
};
use crate::x86_fast::{NumericInstruction, NumericOperand, NumericOutcome, NumericTransport};
use crate::x87::{X87Error, X87Memory};
use crate::x87_dispatch::{
    execute_x87_memory, execute_x87_register, fnstsw_ax, X87Flags, X87MemoryInstruction,
};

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
    Move {
        destination: X64Operand,
        source: X64Operand,
    },
    MoveImmediate {
        destination: X64Operand,
        value: u64,
    },
    Extend {
        destination: X64RegisterOperand,
        source: X64Operand,
        signed: bool,
    },
    Increment {
        destination: X64Operand,
        subtract: bool,
    },
    Shift {
        destination: X64Operand,
        operation: ShiftOperation,
        count: Option<u32>,
    },
    Multiply {
        destination: X64RegisterOperand,
        left: X64Operand,
        right: X64Operand,
    },
    MultiplyImmediate {
        destination: X64RegisterOperand,
        left: X64Operand,
        value: u64,
    },
    ConditionalMove {
        destination: X64RegisterOperand,
        source: X64Operand,
        condition: u8,
    },
    SetCondition {
        destination: X64Operand,
        condition: u8,
    },
    Lea {
        destination: X64RegisterOperand,
        source: X64MemoryOperand,
    },
    Alu {
        operation: AluOperation,
        destination: X64Operand,
        source: X64Operand,
    },
    AluImmediate {
        operation: AluOperation,
        destination: X64Operand,
        value: u64,
    },
    Branch {
        condition: Option<u8>,
        displacement: i64,
    },
    Jump {
        target: X64Operand,
    },
    JumpImmediate {
        target: u64,
    },
    Call {
        target: X64Operand,
    },
    Push {
        source: X64Operand,
        width: u32,
    },
    PushImmediate {
        value: u64,
        width: u32,
    },
    Pop {
        destination: X64Operand,
        width: u32,
    },
    Return {
        discard: i64,
    },
    /// `numeric` in `plan.ts`: one `NumericInstruction` with its
    /// operand already resolved (register index or guest address).
    /// Fields mirror `x86_fast::NumericInstruction` flat so the plan
    /// stays `Copy`.
    Numeric {
        opcode: u8,
        secondary_opcode: Option<u8>,
        modrm: Option<u8>,
        register_index: u8,
        operand: Option<NumericOperand>,
        prefix: u8,
        operand_bits: u8,
        immediate: Option<u8>,
    },
    /// `numeric-memory` in `plan.ts`: `NumericInstruction` without
    /// an operand; the guest address resolves from the memory
    /// operand at execution (`operandAddress`).
    NumericMemory {
        opcode: u8,
        secondary_opcode: Option<u8>,
        modrm: Option<u8>,
        register_index: u8,
        prefix: u8,
        operand_bits: u8,
        immediate: Option<u8>,
        operand: X64MemoryOperand,
    },
    /// `raw-sse` in `plan.ts`: one raw move/logic operation with a
    /// register or memory operand.
    RawSse {
        operation: RawSseOperation,
        operand: X64Operand,
    },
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
pub fn x64_lock(
    lock: bool,
    destination: Option<&X64Operand>,
    permitted: bool,
) -> Result<(), X64Error> {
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
        X64PlanOperation::Increment { destination, .. } => {
            matches!(destination, X64Operand::Memory(_))
        }
        X64PlanOperation::Shift { destination, .. } => matches!(destination, X64Operand::Memory(_)),
        X64PlanOperation::SetCondition { destination, .. } => {
            matches!(destination, X64Operand::Memory(_))
        }
        X64PlanOperation::NumericMemory { .. } => true,
        X64PlanOperation::RawSse { operation, operand } => {
            matches!(operation, RawSseOperation::Move { store: true, .. })
                && matches!(operand, X64Operand::Memory(_))
        }
        X64PlanOperation::Move { destination, .. }
        | X64PlanOperation::MoveImmediate { destination, .. }
        | X64PlanOperation::Alu { destination, .. }
        | X64PlanOperation::AluImmediate { destination, .. } => {
            if !matches!(destination, X64Operand::Memory(_)) {
                false
            } else if let X64PlanOperation::Alu { operation, .. }
            | X64PlanOperation::AluImmediate { operation, .. } = operation
            {
                operation != crate::x86_alu::AluOperation::Cmp
                    && operation != crate::x86_alu::AluOperation::Test
            } else {
                true
            }
        }
        _ => false,
    };
    X64SemanticPlan {
        operation,
        next_ip,
        lock,
        ends_block,
    }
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
        X64PlanOperation::Shift {
            destination,
            operation,
            count,
        } => {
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
        X64PlanOperation::Multiply {
            destination,
            left,
            right,
        } => {
            x64_lock(plan.lock, None, false)?;
            let width = destination.width;
            let left = read_operand(state, memory, &left, plan.next_ip)?;
            let right = read_operand(state, memory, &right, plan.next_ip)?;
            let result = bridge_multiply(state, width, left, right);
            write_operand(
                state,
                memory,
                &X64Operand::Register(destination),
                plan.next_ip,
                result,
            )?;
            Ok(X64_ADVANCE)
        }
        X64PlanOperation::MultiplyImmediate {
            destination,
            left,
            value,
        } => {
            x64_lock(plan.lock, None, false)?;
            let width = destination.width;
            let left = read_operand(state, memory, &left, plan.next_ip)?;
            let result = bridge_multiply(state, width, left, value);
            write_operand(
                state,
                memory,
                &X64Operand::Register(destination),
                plan.next_ip,
                result,
            )?;
            Ok(X64_ADVANCE)
        }
        X64PlanOperation::ConditionalMove {
            destination,
            source,
            condition,
        } => {
            x64_lock(plan.lock, None, false)?;
            let value = read_operand(state, memory, &source, plan.next_ip)?;
            if bridge_condition(state, condition)? {
                write_operand(
                    state,
                    memory,
                    &X64Operand::Register(destination),
                    plan.next_ip,
                    value,
                )?;
            } else if destination.width == 32 {
                let current = read_operand(
                    state,
                    memory,
                    &X64Operand::Register(destination),
                    plan.next_ip,
                )?;
                write_operand(
                    state,
                    memory,
                    &X64Operand::Register(destination),
                    plan.next_ip,
                    current,
                )?;
            }
            Ok(X64_ADVANCE)
        }
        X64PlanOperation::SetCondition {
            destination,
            condition,
        } => {
            x64_lock(plan.lock, None, false)?;
            let value = if bridge_condition(state, condition)? {
                1
            } else {
                0
            };
            write_operand(state, memory, &destination, plan.next_ip, value)?;
            Ok(X64_ADVANCE)
        }
        X64PlanOperation::Extend {
            destination,
            source,
            signed,
        } => {
            x64_lock(plan.lock, None, false)?;
            let value = read_operand(state, memory, &source, plan.next_ip)?;
            let width = operand_width(&source);
            let extended = if signed {
                sign_extend(width, value)
            } else {
                value
            };
            write_operand(
                state,
                memory,
                &X64Operand::Register(destination),
                plan.next_ip,
                extended,
            )?;
            Ok(X64_ADVANCE)
        }
        X64PlanOperation::Increment {
            destination,
            subtract,
        } => {
            x64_lock(plan.lock, Some(&destination), true)?;
            let width = operand_width(&destination);
            writable_operand(state, memory, &destination, plan.next_ip)?;
            let carry = state.flags.get(GuestFlag::Carry);
            let value = bridge_alu(
                state,
                if subtract {
                    AluOperation::Sub
                } else {
                    AluOperation::Add
                },
                width,
                read_operand(state, memory, &destination, plan.next_ip)?,
                1,
            );
            write_operand(state, memory, &destination, plan.next_ip, value)?;
            state.flags.set(GuestFlag::Carry, carry);
            Ok(X64_ADVANCE)
        }
        X64PlanOperation::Move {
            destination,
            source,
        } => {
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
        X64PlanOperation::Lea {
            destination,
            source,
        } => {
            x64_lock(plan.lock, None, false)?;
            let address =
                crate::x64_operands::effective_operand_offset(state, &source, plan.next_ip)?;
            write_operand(
                state,
                memory,
                &X64Operand::Register(destination),
                plan.next_ip,
                address,
            )?;
            Ok(X64_ADVANCE)
        }
        X64PlanOperation::Alu {
            operation,
            destination,
            source,
        } => {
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
        X64PlanOperation::AluImmediate {
            operation,
            destination,
            value,
        } => {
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
        X64PlanOperation::Branch {
            condition,
            displacement,
        } => {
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
            Ok(X64Flow::Branch {
                target: canonical_address(target)?,
            })
        }
        X64PlanOperation::JumpImmediate { target } => {
            x64_lock(plan.lock, None, false)?;
            Ok(X64Flow::Branch {
                target: canonical_address(target)?,
            })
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
        X64PlanOperation::Numeric {
            opcode,
            secondary_opcode,
            modrm,
            register_index,
            operand,
            prefix,
            operand_bits,
            immediate,
        } => {
            x64_lock(plan.lock, None, false)?;
            let instruction = NumericInstruction {
                opcode,
                secondary_opcode,
                modrm,
                register_index,
                operand,
                prefix,
                operand_bits,
                immediate,
            };
            execute_numeric_instruction(state, memory, &instruction, plan.next_ip)?;
            Ok(X64_ADVANCE)
        }
        X64PlanOperation::NumericMemory {
            opcode,
            secondary_opcode,
            modrm,
            register_index,
            prefix,
            operand_bits,
            immediate,
            operand,
        } => {
            x64_lock(plan.lock, None, false)?;
            let address = effective_operand_offset(state, &operand, plan.next_ip)?;
            let instruction = NumericInstruction {
                opcode,
                secondary_opcode,
                modrm,
                register_index,
                operand: Some(NumericOperand::Memory(address)),
                prefix,
                operand_bits,
                immediate,
            };
            execute_numeric_instruction(state, memory, &instruction, plan.next_ip)?;
            Ok(X64_ADVANCE)
        }
        X64PlanOperation::RawSse { operation, operand } => {
            x64_lock(plan.lock, None, false)?;
            let sse_operand =
                match operand {
                    X64Operand::Register(register) => SseOperand::Register(register.index),
                    X64Operand::Memory(memory_operand) => SseOperand::Memory(
                        effective_operand_offset(state, &memory_operand, plan.next_ip)?,
                    ),
                };
            let outcome = execute_raw_sse(
                &operation,
                sse_operand,
                &mut state.simd.xmm,
                &mut state.simd.operand_scratch,
                memory,
            )
            .map_err(map_numeric_error)?;
            map_sse_outcome(outcome)?;
            Ok(X64_ADVANCE)
        }
    }
}

/// Snapshot the FPU integer flags (FUCOMI/FCOMI and SSE
/// compares write carry/zero/parity through `X87Flags`).
fn x87_flags_of(state: &ProcessorState) -> X87Flags {
    X87Flags {
        carry: state.flags.get(GuestFlag::Carry),
        zero: state.flags.get(GuestFlag::Zero),
        parity: state.flags.get(GuestFlag::Parity),
    }
}

fn store_x87_flags(state: &mut ProcessorState, flags: &X87Flags) {
    state.flags.set(GuestFlag::Carry, flags.carry);
    state.flags.set(GuestFlag::Zero, flags.zero);
    state.flags.set(GuestFlag::Parity, flags.parity);
}

/// Map a floating-kernel error onto the plan outcome, mirroring
/// TS: deferred x87 exceptions count as executed, pending ones
/// raise vector 16, memory faults propagate as out-of-bounds.
fn map_numeric_error(error: X87Error) -> X64Error {
    match error {
        X87Error::DeferredException => X64Error::OutOfBounds,
        X87Error::MemoryFault(_) => X64Error::OutOfBounds,
        X87Error::PendingException => X64Error::ProcessorFault {
            vector: 16,
            detail: "Pending x87 floating-point exception",
        },
        _ => X64Error::Unsupported("Unsupported numeric instruction"),
    }
}

/// Map a raw-SSE/SSE execution outcome (`NumericExecutionResult`).
fn map_sse_outcome(outcome: SseOutcome) -> Result<(), X64Error> {
    match outcome {
        SseOutcome::Executed => Ok(()),
        SseOutcome::Unsupported(_) => Err(X64Error::Unsupported("Unsupported raw SSE operation")),
        SseOutcome::Exception { vector, detail } => {
            Err(X64Error::ProcessorFault { vector, detail })
        }
    }
}

/// `executeNumericInstruction` in `floating-point/index.ts`:
/// x87-escape/0x9b to `x87_dispatch`, 0F-family SSE to `sse`.
fn execute_numeric_instruction(
    state: &mut ProcessorState,
    memory: &mut dyn X87Memory,
    instruction: &NumericInstruction,
    next_ip: u64,
) -> Result<(), X64Error> {
    let opcode = instruction.opcode;
    if opcode == 0x9b || (0xd8..=0xdf).contains(&opcode) {
        execute_x87(state, memory, instruction, next_ip)
    } else if opcode == 0x0f {
        execute_sse_numeric(state, memory, instruction)
    } else {
        Err(X64Error::Unsupported(
            "Unsupported numeric instruction family",
        ))
    }
}

/// `execute_x87_memory` is generic over the memory type; this
/// forwards the plan's erased memory through the trait object.
struct DynX87Memory<'a> {
    inner: &'a mut dyn X87Memory,
}

impl X87Memory for DynX87Memory<'_> {
    fn copy(&self, address: u64, byte_length: usize) -> Result<Vec<u8>, X87Error> {
        self.inner.copy(address, byte_length)
    }

    fn copy_into(&self, address: u64, destination: &mut [u8]) -> Result<(), X87Error> {
        self.inner.copy_into(address, destination)
    }

    fn write(&mut self, address: u64, bytes: &[u8]) -> Result<(), X87Error> {
        self.inner.write(address, bytes)
    }

    fn is_managed(&self) -> bool {
        self.inner.is_managed()
    }
}

fn execute_x87(
    state: &mut ProcessorState,
    memory: &mut dyn X87Memory,
    instruction: &NumericInstruction,
    next_ip: u64,
) -> Result<(), X64Error> {
    let modrm = instruction.modrm.unwrap_or(0);
    if instruction.opcode == 0xdf && modrm == 0xe0 {
        // FNSTSW AX: write x87 status word to AX without checking pending exceptions.
        let sw = fnstsw_ax(&state.x87);
        let _ = state.registers.write(Register::Rax, 16, sw as u64, false);
        return Ok(());
    }
    let mut flags = x87_flags_of(state);
    let mut dyn_memory = DynX87Memory { inner: memory };
    let result = match instruction.operand {
        Some(NumericOperand::Memory(address)) => {
            let operand_bits = if instruction.operand_bits == 16 {
                16
            } else {
                32
            };
            execute_x87_memory(
                &mut state.x87,
                X87MemoryInstruction {
                    opcode: instruction.opcode,
                    modrm,
                    address,
                    operand_bits,
                    instruction_pointer: next_ip,
                    cs_selector: state.segments.cs.selector,
                    ds_selector: state.segments.ds.selector,
                },
                &mut dyn_memory,
            )
        }
        _ => execute_x87_register(
            &mut state.x87,
            instruction.opcode,
            modrm,
            next_ip,
            state.segments.cs.selector,
            &mut flags,
        ),
    };
    // A deferred exception is still an executed instruction in TS
    // (`executeX87` maps `DeferredX87Exception` to "executed"), so
    // flags commit on every outcome but the kernel error mapping.
    store_x87_flags(state, &flags);
    match result {
        Ok(()) | Err(X87Error::DeferredException) => Ok(()),
        Err(error) => Err(map_numeric_error(error)),
    }
}

fn execute_sse_numeric(
    state: &mut ProcessorState,
    memory: &mut dyn X87Memory,
    instruction: &NumericInstruction,
) -> Result<(), X64Error> {
    let prefix = match instruction.prefix {
        0x66 => SsePrefix::OperandSize,
        0xf2 => SsePrefix::RepNe,
        0xf3 => SsePrefix::Rep,
        _ => SsePrefix::None,
    };
    let operand = instruction.operand.map(|value| match value {
        NumericOperand::Register(index) => SseOperand::Register(index),
        NumericOperand::Memory(address) => SseOperand::Memory(address),
    });
    let mut sse_state = SseState {
        xmm: [0; 256],
        mxcsr: state.simd.mxcsr,
        mxcsr_mask: state.simd.mxcsr_mask,
        flags: x87_flags_of(state),
    };
    let available = state.simd.xmm.len().min(256);
    sse_state.xmm[..available].copy_from_slice(&state.simd.xmm[..available]);
    let sse_instruction = SseInstruction {
        opcode: instruction.secondary_opcode.unwrap_or(0),
        prefix,
        register_index: instruction.register_index,
        operand,
        operand_bits: instruction.operand_bits,
        immediate: instruction.immediate,
        modrm: instruction.modrm,
    };
    let registers = &mut state.registers;
    let outcome = {
        let mut context = SseContext {
            instruction: sse_instruction,
            state: &mut sse_state,
            registers,
            memory,
        };
        execute_sse(&mut context)
    };
    state.simd.xmm[..available].copy_from_slice(&sse_state.xmm[..available]);
    state.simd.mxcsr = sse_state.mxcsr;
    state.simd.mxcsr_mask = sse_state.mxcsr_mask;
    store_x87_flags(state, &sse_state.flags);
    match outcome {
        Ok(outcome) => map_sse_outcome(outcome),
        Err(error) => Err(map_numeric_error(error)),
    }
}

fn read_register_rcx(state: &ProcessorState) -> Result<u32, X64Error> {
    state
        .registers
        .read(Register::Rcx, 8, false)
        .map(|value| value as u32)
        .map_err(|_| X64Error::ProcessorFault {
            vector: 6,
            detail: "Invalid register index",
        })
}

fn read_register_rsp(state: &ProcessorState) -> Result<u64, X64Error> {
    state
        .registers
        .read(Register::Rsp, 64, false)
        .map_err(|_| X64Error::ProcessorFault {
            vector: 6,
            detail: "Invalid register index",
        })
}

fn write_register_rsp(state: &mut ProcessorState, value: u64) -> Result<(), X64Error> {
    state
        .registers
        .write(Register::Rsp, 64, value, false)
        .map_err(|_| X64Error::ProcessorFault {
            vector: 6,
            detail: "Invalid register index",
        })
}

fn write_stack(
    _state: &ProcessorState,
    memory: &mut dyn X87Memory,
    address: u64,
    value: u64,
    width: u32,
) -> Result<(), X64Error> {
    let bytes = value.to_le_bytes();
    let length = if width == 64 { 8 } else { 2 };
    memory
        .write(address, &bytes[..length])
        .map_err(|_| X64Error::OutOfBounds)
}

fn read_memory_u64(
    _state: &ProcessorState,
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

/// Real x87 + SSE [`NumericTransport`] for [`crate::x86_cpu::I386Cpu`].
///
/// Dispatches `0x9B` (`FWAIT`) and `0xD8..=0xDF` x87 escape opcodes (including
/// `DF E0` `FNSTSW AX`) through `x87_dispatch`, and `0x0F` SSE opcodes through
/// `sse::execute_sse`. Replaces `NullNumeric` in cross-OS i386 DLL execution.
#[derive(Clone, Copy, Debug, Default)]
pub struct X86NumericTransport;

impl NumericTransport for X86NumericTransport {
    fn execute_numeric(
        &self,
        state: &mut ProcessorState,
        memory: &mut dyn X87Memory,
        instruction: &NumericInstruction,
    ) -> Result<NumericOutcome, X87Error> {
        let next_ip = state.instruction_pointer;
        match execute_numeric_instruction(state, memory, instruction, next_ip) {
            Ok(()) => Ok(NumericOutcome::Executed),
            Err(X64Error::Unsupported(detail)) => Ok(NumericOutcome::Unsupported(detail)),
            Err(X64Error::ProcessorFault { vector, detail }) => {
                Ok(NumericOutcome::Exception { vector, detail })
            }
            Err(X64Error::OutOfBounds) => Err(X87Error::MemoryFault(
                crate::x87::MemoryFaultInfo::unmapped(crate::x87::Access::Read, next_ip, 0),
            )),
        }
    }
}
