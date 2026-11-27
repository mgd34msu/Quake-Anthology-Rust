// SPDX-License-Identifier: GPL-2.0-or-later
//! x64 integer-kernel plan preparation.
//! Port of `prepareX64IntegerPlan` + `x64IntegerBlockSafe` from
//! `src/guest/x64/integer-kernel.ts` (static reduction only; the
//! word-view executor stays host-bound with `IntegerRegisterFile`).

use crate::x64_decode::{X64MemoryOperand, X64Operand};
use crate::x64_plan::{X64PlanOperation, X64SemanticPlan};
use crate::x86_alu::{AluOperation, ShiftOperation};

/// Register byte offsets in the x64 register file (`offsets`).
pub fn guest_register_offset(index: u8, _high_byte: bool) -> u32 {
    (index as u32) * 8
}

/// `RegisterOperand` (offset/width view).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RegisterOperand {
    pub offset: u32,
    pub width: u32,
    pub high_byte: bool,
}

/// `MemoryOperand`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MemoryOperand {
    pub source: X64MemoryOperand,
    pub width: u32,
}

/// `Operand`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum KernelOperand {
    Register(RegisterOperand),
    Memory(MemoryOperand),
}

/// `Immediate`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KernelImmediate {
    pub low: u32,
    pub high: u32,
}

/// `Source`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum KernelSource {
    Operand(KernelOperand),
    Immediate(KernelImmediate),
}

/// `ConstantTarget`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ConstantTarget {
    pub value: u64,
    pub canonical: bool,
}

/// `ControlTarget`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum KernelControlTarget {
    Operand(KernelOperand),
    Constant(ConstantTarget),
}

/// `WordSource`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WordSource {
    pub index: Option<u32>,
    pub low: u32,
    pub high: u32,
}

/// `WordDestination`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WordDestination {
    pub index: u32,
    pub width: u32,
}

/// `EffectiveAddress`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EffectiveAddress {
    pub base: Option<u32>,
    pub index: Option<u32>,
    pub shift: u8,
    pub low: u32,
    pub high: u32,
    pub address_bits: u32,
}

/// Integer-kernel `Operation`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum KernelOperation {
    Nop,
    Move {
        destination: KernelOperand,
        source: KernelSource,
    },
    RegisterMove {
        destination: WordDestination,
        source: WordSource,
    },
    RegisterAlu {
        operation: AluOperation,
        destination: WordDestination,
        source: WordSource,
    },
    Extend {
        destination: RegisterOperand,
        source: KernelOperand,
        signed: bool,
    },
    Increment {
        destination: KernelOperand,
        subtract: bool,
    },
    ConditionalMove {
        destination: RegisterOperand,
        source: KernelOperand,
        condition: u8,
    },
    SetCondition {
        destination: KernelOperand,
        condition: u8,
    },
    Lea {
        destination: RegisterOperand,
        source: EffectiveAddress,
    },
    Alu {
        operation: AluOperation,
        destination: KernelOperand,
        source: KernelSource,
    },
    Branch {
        condition: Option<u8>,
        target: ConstantTarget,
    },
    Jump {
        target: KernelControlTarget,
    },
    Call {
        target: KernelControlTarget,
    },
    Push {
        source: KernelSource,
        width: u32,
    },
    Pop {
        destination: KernelOperand,
        width: u32,
    },
    Shift {
        destination: KernelOperand,
        operation: ShiftOperation,
    },
    Multiply {
        destination: RegisterOperand,
    },
    Unsupported,
}

/// `X64IntegerPlan`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct X64IntegerPlan {
    pub operation: KernelOperation,
    pub original: X64SemanticPlan,
}

fn operand(value: &X64Operand) -> KernelOperand {
    match value {
        X64Operand::Register(register) => KernelOperand::Register(RegisterOperand {
            offset: guest_register_offset(register.index, register.high_byte),
            width: register.width,
            high_byte: register.high_byte,
        }),
        X64Operand::Memory(source) => KernelOperand::Memory(MemoryOperand {
            source: *source,
            width: source.width,
        }),
    }
}

fn source(value: &u64) -> KernelSource {
    let word = *value;
    KernelSource::Immediate(KernelImmediate {
        low: (word & 0xffff_ffff) as u32,
        high: (word >> 32) as u32,
    })
}

fn source_of(value: Option<&u64>, following: &X64Operand) -> KernelSource {
    match value {
        Some(value) => source(value),
        None => KernelSource::Operand(operand(following)),
    }
}

fn constant_target(value: u64) -> ConstantTarget {
    ConstantTarget {
        value,
        canonical: value <= 0x7fff_ffff_ffff || value >= 0xffff_8000_0000_0000,
    }
}

fn register_operation(
    destination: &KernelOperand,
    input: &KernelSource,
) -> Option<(WordDestination, WordSource)> {
    let (offset, width) = match destination {
        KernelOperand::Register(register) => (register.offset, register.width),
        _ => return None,
    };
    if width != 32 && width != 64 {
        return None;
    }
    let word_source = match input {
        KernelSource::Operand(KernelOperand::Memory(_)) => return None,
        KernelSource::Operand(KernelOperand::Register(register)) => {
            if register.width != width {
                return None;
            }
            WordSource {
                index: Some(register.offset >> 2),
                low: 0,
                high: 0,
            }
        }
        KernelSource::Immediate(immediate) => WordSource {
            index: None,
            low: immediate.low,
            high: immediate.high,
        },
    };
    Some((
        WordDestination {
            index: offset >> 2,
            width,
        },
        word_source,
    ))
}

/// `x64IntegerBlockSafe`.
pub fn x64_integer_block_safe(plan: &X64IntegerPlan) -> bool {
    match &plan.operation {
        KernelOperation::Nop
        | KernelOperation::Extend { .. }
        | KernelOperation::RegisterMove { .. }
        | KernelOperation::RegisterAlu { .. }
        | KernelOperation::ConditionalMove { .. }
        | KernelOperation::Multiply { .. } => true,
        KernelOperation::SetCondition { destination, .. } => {
            matches!(destination, KernelOperand::Register(_))
        }
        KernelOperation::Shift { destination, .. } => {
            matches!(destination, KernelOperand::Register(_))
        }
        KernelOperation::Increment { destination, .. } => {
            matches!(destination, KernelOperand::Register(_))
        }
        KernelOperation::Move { destination, .. } => {
            matches!(destination, KernelOperand::Register(_))
        }
        KernelOperation::Lea { .. }
        | KernelOperation::Branch { .. }
        | KernelOperation::Jump { .. }
        | KernelOperation::Unsupported => {
            matches!(
                plan.original.operation,
                X64PlanOperation::Lea { .. }
                    | X64PlanOperation::Branch { .. }
                    | X64PlanOperation::Jump { .. }
            )
        }
        KernelOperation::Call { .. } | KernelOperation::Push { .. } => false,
        KernelOperation::Pop { destination, .. } => {
            matches!(destination, KernelOperand::Register(_))
        }
        KernelOperation::Alu {
            operation,
            destination,
            ..
        } => {
            matches!(destination, KernelOperand::Register(_))
                || *operation == AluOperation::Cmp
                || *operation == AluOperation::Test
        }
    }
}

/// `prepareX64IntegerPlan`.
pub fn prepare_x64_integer_plan(plan: &X64SemanticPlan) -> Option<X64IntegerPlan> {
    let operation =
        match plan.operation {
            X64PlanOperation::Nop
            | X64PlanOperation::Shift { .. }
            | X64PlanOperation::Multiply { .. }
            | X64PlanOperation::MultiplyImmediate { .. }
            | X64PlanOperation::Return { .. } => match plan.operation {
                X64PlanOperation::Multiply { destination, .. }
                | X64PlanOperation::MultiplyImmediate { destination, .. } => {
                    KernelOperation::Multiply {
                        destination: {
                            let register = destination;
                            RegisterOperand {
                                offset: guest_register_offset(register.index, register.high_byte),
                                width: register.width,
                                high_byte: register.high_byte,
                            }
                        },
                    }
                }
                _ => KernelOperation::Unsupported,
            },
            X64PlanOperation::ConditionalMove {
                destination,
                source,
                condition,
            } => {
                let destination = operand(&X64Operand::Register(destination));
                if !matches!(destination, KernelOperand::Register(_)) {
                    return None;
                }
                let KernelOperand::Register(destination) = destination else {
                    return None;
                };
                KernelOperation::ConditionalMove {
                    destination,
                    source: operand(&source),
                    condition,
                }
            }
            X64PlanOperation::SetCondition {
                destination,
                condition,
            } => KernelOperation::SetCondition {
                destination: operand(&destination),
                condition,
            },
            X64PlanOperation::Extend {
                destination,
                source,
                signed,
            } => {
                let destination = operand(&X64Operand::Register(destination));
                if !matches!(destination, KernelOperand::Register(_)) {
                    return None;
                }
                let KernelOperand::Register(destination) = destination else {
                    return None;
                };
                KernelOperation::Extend {
                    destination,
                    source: operand(&source),
                    signed,
                }
            }
            X64PlanOperation::Increment {
                destination,
                subtract,
            } => KernelOperation::Increment {
                destination: operand(&destination),
                subtract,
            },
            X64PlanOperation::Move {
                destination,
                source,
            } => {
                let destination = operand(&destination);
                let input = source_of(None, &source);
                match register_operation(&destination, &input) {
                    Some((destination_w, source_w)) => KernelOperation::RegisterMove {
                        destination: destination_w,
                        source: source_w,
                    },
                    None => KernelOperation::Move {
                        destination,
                        source: input,
                    },
                }
            }
            X64PlanOperation::MoveImmediate { destination, value } => {
                let destination = operand(&destination);
                let input = source(&value);
                match register_operation(&destination, &input) {
                    Some((destination_w, source_w)) => KernelOperation::RegisterMove {
                        destination: destination_w,
                        source: source_w,
                    },
                    None => KernelOperation::Move {
                        destination,
                        source: input,
                    },
                }
            }
            X64PlanOperation::Alu {
                operation,
                destination,
                source,
            } => {
                let destination = operand(&destination);
                let input = source_of(None, &source);
                match register_operation(&destination, &input) {
                    Some((destination_w, source_w)) => KernelOperation::RegisterAlu {
                        operation,
                        destination: destination_w,
                        source: source_w,
                    },
                    None => KernelOperation::Alu {
                        operation,
                        destination,
                        source: input,
                    },
                }
            }
            X64PlanOperation::AluImmediate {
                operation,
                destination,
                value,
            } => {
                let destination = operand(&destination);
                let input = source(&value);
                match register_operation(&destination, &input) {
                    Some((destination_w, source_w)) => KernelOperation::RegisterAlu {
                        operation,
                        destination: destination_w,
                        source: source_w,
                    },
                    None => KernelOperation::Alu {
                        operation,
                        destination,
                        source: input,
                    },
                }
            }
            X64PlanOperation::Branch {
                condition,
                displacement,
            } => KernelOperation::Branch {
                condition,
                target: constant_target(plan.next_ip.wrapping_add(displacement as u64)),
            },
            X64PlanOperation::Jump { target } => KernelOperation::Jump {
                target: KernelControlTarget::Operand(operand(&target)),
            },
            X64PlanOperation::JumpImmediate { target } => KernelOperation::Jump {
                target: KernelControlTarget::Constant(ConstantTarget {
                    value: target,
                    canonical: true,
                }),
            },
            X64PlanOperation::Call { target } => KernelOperation::Call {
                target: KernelControlTarget::Operand(operand(&target)),
            },
            X64PlanOperation::Push { source, width } => KernelOperation::Push {
                source: source_of(None, &source),
                width,
            },
            X64PlanOperation::PushImmediate { value, width } => KernelOperation::Push {
                source: source(&value),
                width,
            },
            X64PlanOperation::Pop { destination, width } => KernelOperation::Pop {
                destination: operand(&destination),
                width,
            },
            X64PlanOperation::Lea {
                destination,
                source,
            } => {
                let destination = operand(&X64Operand::Register(destination));
                if !matches!(destination, KernelOperand::Register(_)) {
                    return None;
                }
                let KernelOperand::Register(destination) = destination else {
                    return None;
                };
                let shift = match source.scale {
                    1 => 0,
                    2 => 1,
                    4 => 2,
                    8 => 3,
                    _ => return None,
                };
                let displacement = (source.displacement as u64)
                    .wrapping_add(if source.rip_relative { plan.next_ip } else { 0 });
                KernelOperation::Lea {
                    destination,
                    source: EffectiveAddress {
                        base: if source.rip_relative || source.base.is_none() {
                            None
                        } else {
                            Some(guest_register_offset(source.base.unwrap_or(0), false))
                        },
                        index: source
                            .index
                            .map(|index| guest_register_offset(index, false)),
                        shift,
                        low: (displacement & 0xffff_ffff) as u32,
                        high: (displacement >> 32) as u32,
                        address_bits: source.address_bits,
                    },
                }
            }
            X64PlanOperation::Numeric { .. }
            | X64PlanOperation::NumericMemory { .. }
            | X64PlanOperation::RawSse { .. } => return None,
        };
    Some(X64IntegerPlan {
        operation,
        original: *plan,
    })
}
