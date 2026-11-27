// SPDX-License-Identifier: GPL-2.0-or-later
//! x64 integer-kernel executor.
//! Port of the execute half of `src/guest/x64/integer-kernel.ts`
//! (`X64IntegerKernel`). Fallback plans delegate to
//! `x64_plan::execute_x64_plan`.

use crate::guest_regs::ProcessorState;
use crate::x64_decode::{canonical_address, X64Error};
use crate::x64_integer_plan::{
    EffectiveAddress, KernelControlTarget, KernelOperation, KernelSource, WordDestination,
    WordSource, X64IntegerPlan,
};
use crate::x64_plan::{execute_x64_plan, x64_lock, X64Flow};
use crate::x87::X87Memory;

fn register_offset(offset: u32) -> usize {
    (offset >> 2) as usize
}

fn rsp_word_index() -> usize {
    register_offset((crate::guest_regs::Register::Rsp.index() as u32) * 8)
}

/// Word-view bank over `ProcessorState` registers with per-call
/// cached words and a scratch low/high pair (mirrors the TS kernel).
pub struct X64IntegerKernel<'a> {
    pub state: &'a mut ProcessorState,
    word_values: std::collections::BTreeMap<usize, u32>,
    low: u32,
    high: u32,
}

impl<'a> X64IntegerKernel<'a> {
    pub fn new(state: &'a mut ProcessorState) -> Self {
        Self {
            state,
            word_values: std::collections::BTreeMap::new(),
            low: 0,
            high: 0,
        }
    }

    fn word(&self, index: usize) -> u32 {
        self.word_values.get(&index).copied().unwrap_or_else(|| {
            let low = self.state.flags.low_word() as u64;
            let _ = low;
            // Read the register file word view (index * 4 bytes).
            self.state.registers.word(index)
        })
    }

    fn flags_low(&self) -> u32 {
        self.state.flags.low_word()
    }

    fn condition(&self, code: u8) -> bool {
        let bits = self.flags_low();
        let carry = bits & 1 != 0;
        let zero = bits & 0x40 != 0;
        let sign = bits & 0x80 != 0;
        let overflow = bits & 0x800 != 0;
        match code {
            0 => overflow,
            1 => !overflow,
            2 => carry,
            3 => !carry,
            4 => zero,
            5 => !zero,
            6 => carry || zero,
            7 => !carry && !zero,
            8 => sign,
            9 => !sign,
            10 => bits & 4 != 0,
            11 => bits & 4 == 0,
            12 => sign != overflow,
            13 => sign == overflow,
            14 => zero || sign != overflow,
            15 => !zero && sign == overflow,
            _ => false,
        }
    }

    // ---- read/write helpers (wide words) ----

    fn read(
        &mut self,
        source: &KernelSource,
        memory: &dyn X87Memory,
        next_ip: u64,
    ) -> Result<(), X64Error> {
        match source {
            KernelSource::Immediate(value) => {
                self.low = value.low;
                self.high = value.high;
                return Ok(());
            }
            KernelSource::Operand(operand) => match operand {
                crate::x64_integer_plan::KernelOperand::Memory(memory_operand) => {
                    let address = crate::x64_operands::operand_address(
                        self.state,
                        &memory_operand.source,
                        next_ip,
                    )?;
                    self.read_memory(memory, address, memory_operand.width);
                }
                crate::x64_integer_plan::KernelOperand::Register(register) => {
                    let index = register_offset(register.offset);
                    let low = self.word(index);
                    self.low = match register.width {
                        8 => (low >> if register.high_byte { 8 } else { 0 }) & 0xff,
                        16 => low & 0xffff,
                        _ => low,
                    };
                    self.high = if register.width == 64 {
                        self.word(index + 1)
                    } else {
                        0
                    };
                }
            },
        }
        Ok(())
    }

    fn write(
        &mut self,
        destination: &crate::x64_integer_plan::KernelOperand,
        memory: &mut dyn X87Memory,
        next_ip: u64,
    ) -> Result<(), X64Error> {
        match destination {
            crate::x64_integer_plan::KernelOperand::Memory(memory_operand) => {
                let address = crate::x64_operands::operand_address(
                    self.state,
                    &memory_operand.source,
                    next_ip,
                )?;
                self.write_memory(memory, address, memory_operand.width);
            }
            crate::x64_integer_plan::KernelOperand::Register(register) => {
                let index = register_offset(register.offset);
                let previous = self.word(index);
                let low = self.low;
                if register.width == 8 {
                    if register.high_byte {
                        self.word_values
                            .insert(index, (previous & !0xff00) | ((low & 0xff) << 8));
                    } else {
                        self.word_values
                            .insert(index, (previous & !0xff) | (low & 0xff));
                    }
                } else if register.width == 16 {
                    self.word_values
                        .insert(index, (previous & 0xffff_0000) | (low & 0xffff));
                } else {
                    self.word_values.insert(index, low);
                    self.word_values
                        .insert(index + 1, if register.width == 64 { self.high } else { 0 });
                }
            }
        }
        Ok(())
    }

    fn read_memory(&mut self, memory: &dyn X87Memory, address: u64, width: u32) {
        if width == 64 {
            let bytes = memory.copy(address, 8).unwrap_or_default();
            self.low = u32::from_le_bytes(bytes.get(0..4).unwrap_or(&[0; 4]).try_into().unwrap());
            self.high = u32::from_le_bytes(bytes.get(4..8).unwrap_or(&[0; 4]).try_into().unwrap());
        } else {
            let bytes = memory
                .copy(address, (width / 8) as usize)
                .unwrap_or_default();
            let mut buffer = [0u8; 4];
            buffer[..bytes.len()].copy_from_slice(&bytes);
            self.low = u32::from_le_bytes(buffer);
            self.high = 0;
        }
    }

    fn write_memory(&mut self, memory: &mut dyn X87Memory, address: u64, width: u32) {
        if width == 64 {
            let mut bytes = [0u8; 8];
            bytes[..4].copy_from_slice(&self.low.to_le_bytes());
            bytes[4..].copy_from_slice(&self.high.to_le_bytes());
            let _ = memory.write(address, &bytes);
        } else if width == 32 {
            let _ = memory.write(address, &self.low.to_le_bytes());
        } else if width == 16 {
            let _ = memory.write(address, &self.low.to_le_bytes()[..2]);
        } else {
            let _ = memory.write(address, &self.low.to_le_bytes()[..1]);
        }
    }

    fn address(&mut self, value: &EffectiveAddress) {
        let (a, ah) = match value.base {
            Some(base) => {
                let index = register_offset(base);
                let low = self.word(index) as u64;
                let high = if value.address_bits == 32 {
                    0
                } else {
                    self.word(index + 1) as u64
                };
                (low, high)
            }
            None => (0, 0),
        };
        let (b, bh) = match value.index {
            Some(base) => {
                let index = register_offset(base);
                let low = self.word(index) as u64;
                let high = if value.address_bits == 32 {
                    0
                } else {
                    self.word(index + 1) as u64
                };
                (low, high)
            }
            None => (0, 0),
        };
        let (low_index, high_index) = if value.shift == 0 {
            (b, bh)
        } else {
            (
                (b << value.shift) & 0xffff_ffff,
                ((bh << value.shift) | (b >> (32 - value.shift))) & 0xffff_ffff,
            )
        };
        let low = a + low_index + value.low as u64;
        self.low = (low & 0xffff_ffff) as u32;
        self.high = if value.address_bits == 32 {
            0
        } else {
            (ah + high_index + value.high as u64 + (low >> 32)) as u32
        };
    }

    fn alu(
        &mut self,
        operation: crate::x86_alu::AluOperation,
        width: u32,
        right_low: u32,
        right_high: u32,
    ) {
        use crate::x86_alu::AluOperation;
        let limit: u64 = if width == 8 {
            256
        } else if width == 16 {
            65536
        } else {
            0x1_0000_0000
        };
        let a = self.low as u64;
        let b = (match width {
            8 => right_low & 0xff,
            16 => right_low & 0xffff,
            _ => right_low,
        }) as u64;
        let ah = self.high as u64;
        let bh = right_high as u64;
        let sign: u64 = if width == 8 {
            0x80
        } else if width == 16 {
            0x8000
        } else {
            0x8000_0000
        };
        let low: u32;
        let mut high: u32 = 0;
        let mut bits: u32 = 0;
        let mut mask: u32 = 0x8d5;
        match operation {
            AluOperation::Add | AluOperation::Adc => {
                let incoming = if operation == AluOperation::Adc {
                    self.flags_low() & 1
                } else {
                    0
                } as u64;
                let sum = a + b + incoming;
                low = if width == 64 || width == 32 {
                    (sum & 0xffff_ffff) as u32
                } else {
                    (sum & (limit - 1)) as u32
                };
                if width == 64 {
                    let upper = ah + bh + if sum >= limit { 1 } else { 0 };
                    high = (upper & 0xffff_ffff) as u32;
                    if upper >= limit {
                        bits |= 1;
                    }
                    if !(ah ^ bh) & (ah ^ high as u64) & sign != 0 {
                        bits |= 0x800;
                    }
                } else {
                    if sum >= limit {
                        bits |= 1;
                    }
                    if !(a ^ b) & (a ^ low as u64) & sign != 0 {
                        bits |= 0x800;
                    }
                }
                if (a & 15) + (b & 15) + incoming > 15 {
                    bits |= 0x10;
                }
            }
            AluOperation::Sub | AluOperation::Cmp | AluOperation::Sbb => {
                let incoming = if operation == AluOperation::Sbb {
                    self.flags_low() & 1
                } else {
                    0
                } as u64;
                let difference = a as i128 - b as i128 - incoming as i128;
                low = if width == 64 || width == 32 {
                    (difference & 0xffff_ffff) as u32
                } else {
                    (difference as u64 & (limit - 1)) as u32
                };
                if width == 64 {
                    let upper = ah as i128 - bh as i128 - if difference < 0 { 1 } else { 0 };
                    high = (upper & 0xffff_ffff) as u32;
                    if upper < 0 {
                        bits |= 1;
                    }
                    if (ah ^ bh) & (ah ^ high as u64) & sign != 0 {
                        bits |= 0x800;
                    }
                } else {
                    if difference < 0 {
                        bits |= 1;
                    }
                    if (a ^ b) & (a ^ low as u64) & sign != 0 {
                        bits |= 0x800;
                    }
                }
                if (a & 15) < (b & 15) + incoming {
                    bits |= 0x10;
                }
            }
            AluOperation::And | AluOperation::Test => {
                low = ((a & b) & 0xffff_ffff) as u32;
                high = ((ah & bh) & 0xffff_ffff) as u32;
                mask = 0x8c5;
            }
            AluOperation::Or => {
                low = ((a | b) & 0xffff_ffff) as u32;
                high = ((ah | bh) & 0xffff_ffff) as u32;
                mask = 0x8c5;
            }
            AluOperation::Xor => {
                low = ((a ^ b) & 0xffff_ffff) as u32;
                high = ((ah ^ bh) & 0xffff_ffff) as u32;
                mask = 0x8c5;
            }
        }
        if width != 64 {
            high = 0;
        }
        let mut byte = low & 0xff;
        byte ^= byte >> 4;
        bits |= if low == 0 && high == 0 { 0x40 } else { 0 }
            | if (if width == 64 { high as u64 } else { low as u64 }) & sign != 0 {
                0x80
            } else {
                0
            }
            | (((0x9669 >> (byte & 15)) & 1) << 2);
        self.state
            .flags
            .write_low_word((self.flags_low() & !mask) | bits);
        self.low = low;
        self.high = high;
    }

    fn target(
        &mut self,
        target: &KernelControlTarget,
        memory: &dyn X87Memory,
        next_ip: u64,
    ) -> Result<u64, X64Error> {
        match target {
            KernelControlTarget::Constant(constant) => {
                if constant.canonical {
                    Ok(constant.value)
                } else {
                    canonical_address(constant.value).map_err(|_| X64Error::ProcessorFault {
                        vector: 13,
                        detail: "non-canonical address",
                    })
                }
            }
            KernelControlTarget::Operand(operand) => {
                let width = match operand {
                    crate::x64_integer_plan::KernelOperand::Register(register) => register.width,
                    crate::x64_integer_plan::KernelOperand::Memory(memory) => memory.width,
                };
                if width == 64 {
                    let value = match operand {
                        crate::x64_integer_plan::KernelOperand::Register(register) => {
                            let index = register_offset(register.offset);
                            (self.word(index) as u64) | (self.word(index + 1) as u64) << 32
                        }
                        crate::x64_integer_plan::KernelOperand::Memory(memory_operand) => {
                            let address = crate::x64_operands::operand_address(
                                self.state,
                                &memory_operand.source,
                                next_ip,
                            )?;
                            let bytes =
                                memory.copy(address, 8).map_err(|_| X64Error::OutOfBounds)?;
                            u64::from_le_bytes(bytes[..8].try_into().unwrap())
                        }
                    };
                    canonical_address(value).map_err(|_| X64Error::ProcessorFault {
                        vector: 13,
                        detail: "non-canonical address",
                    })
                } else {
                    self.read(&KernelSource::Operand(*operand), memory, next_ip)?;
                    Ok(self.low as u64)
                }
            }
        }
    }

    fn register_move(&mut self, destination: WordDestination, source: WordSource) {
        let low = match source.index {
            Some(index) => self.word(index as usize),
            None => source.low,
        };
        let high = if destination.width == 32 {
            0
        } else {
            match source.index {
                Some(index) => self.word(index as usize + 1),
                None => source.high,
            }
        };
        if source.index.is_none() {
            self.word(destination.index as usize);
        }
        self.word_values.insert(destination.index as usize, low);
        self.word_values
            .insert(destination.index as usize + 1, high);
    }

    fn register_alu(
        &mut self,
        operation: crate::x86_alu::AluOperation,
        destination: WordDestination,
        source: WordSource,
        lock: bool,
    ) -> Result<(), X64Error> {
        let right_low = match source.index {
            Some(index) => self.word(index as usize),
            None => source.low,
        };
        let right_high = if destination.width == 32 {
            0
        } else {
            match source.index {
                Some(index) => self.word(index as usize + 1),
                None => source.high,
            }
        };
        x64_lock(lock, None, false)?;
        self.low = self.word(destination.index as usize);
        self.high = if destination.width == 64 {
            self.word(destination.index as usize + 1)
        } else {
            0
        };
        self.alu(operation, destination.width, right_low, right_high);
        if operation != crate::x86_alu::AluOperation::Cmp
            && operation != crate::x86_alu::AluOperation::Test
        {
            self.word_values
                .insert(destination.index as usize, self.low);
            self.word_values
                .insert(destination.index as usize + 1, self.high);
        }
        Ok(())
    }

    fn extend(
        &mut self,
        operation: &crate::x64_integer_plan::KernelOperation,
        memory: &mut dyn X87Memory,
        next_ip: u64,
    ) -> Result<(), X64Error> {
        if let crate::x64_integer_plan::KernelOperation::Extend {
            destination,
            source,
            signed,
        } = operation
        {
            self.read(&KernelSource::Operand(*source), memory, next_ip)?;
            if *signed {
                let width = match source {
                    crate::x64_integer_plan::KernelOperand::Register(register) => register.width,
                    crate::x64_integer_plan::KernelOperand::Memory(memory) => memory.width,
                };
                if width == 8 {
                    self.low = ((self.low << 24) as i32 >> 24) as u32;
                } else if width == 16 {
                    self.low = (((self.low << 16) as i32) >> 16) as u32;
                }
                if width != 64 {
                    self.high = if self.low >= 0x8000_0000 {
                        0xffff_ffff
                    } else {
                        0
                    };
                }
            }
            self.write(
                &crate::x64_integer_plan::KernelOperand::Register(*destination),
                memory,
                next_ip,
            )
        } else {
            unreachable!()
        }
    }

    /// `executeBlock`: run up to `budget` prepared steps inline,
    /// returning `return` when `returned` (the instruction boundary)
    /// is reached or a branch lands outside the block.
    pub fn execute_block(
        &mut self,
        steps: &[X64IntegerStep],
        budget: u64,
        returned: Option<u64>,
        memory: &mut dyn X87Memory,
        after_store: &mut dyn FnMut() -> bool,
    ) -> Result<BlockResult, X64Error> {
        let mut instructions = 0u64;
        let mut current = self.state.instruction_pointer;
        let mut next = current;
        for step in steps {
            if instructions == budget {
                break;
            }
            current = step.start;
            if returned == Some(current) {
                self.state.instruction_pointer = current;
                return Ok(BlockResult {
                    kind: BlockKind::Return,
                    instructions,
                });
            }
            next = step.integer.original.next_ip;
            if !step.safe {
                if step.unobserved_path() {
                    match self.execute_impl(&step.integer, memory) {
                        Ok(flow) => {
                            instructions += 1;
                            if let X64Flow::Branch { target } = flow {
                                next = target;
                                break;
                            }
                            if !after_store() {
                                break;
                            }
                            continue;
                        }
                        Err(error) => {
                            self.state.instruction_pointer = current;
                            return Err(error);
                        }
                    }
                }
                let checkpoint = self.state.registers.checkpoint();
                let save = (self.state.flags.low_word(), self.state.flags.high_word());
                match self.execute_impl(&step.integer, memory) {
                    Ok(flow) => {
                        instructions += 1;
                        if let X64Flow::Branch { target } = flow {
                            next = target;
                            break;
                        }
                    }
                    Err(error) => {
                        let _ = self.state.registers.restore(&checkpoint);
                        self.state.flags.restore_words(save.0, save.1);
                        self.state.instruction_pointer = current;
                        return Err(error);
                    }
                }
                if !after_store() {
                    break;
                }
                continue;
            }
            self.execute_step(&step.integer, memory)?;
            instructions += 1;
        }
        self.state.instruction_pointer = next;
        Ok(BlockResult {
            kind: BlockKind::Complete,
            instructions,
        })
    }

    fn execute_step(
        &mut self,
        plan: &X64IntegerPlan,
        memory: &mut dyn X87Memory,
    ) -> Result<(), X64Error> {
        let original = plan.original;
        match &plan.operation {
            KernelOperation::Nop => {
                x64_lock(original.lock, None, false)?;
            }
            KernelOperation::Extend { .. } => {
                x64_lock(original.lock, None, false)?;
                self.extend(&plan.operation, memory, original.next_ip)?;
            }
            KernelOperation::RegisterMove {
                destination,
                source,
            } => {
                x64_lock(original.lock, None, false)?;
                self.register_move(*destination, *source);
            }
            KernelOperation::RegisterAlu {
                operation,
                destination,
                source,
            } => {
                self.register_alu(*operation, *destination, *source, original.lock)?;
            }
            KernelOperation::ConditionalMove {
                destination,
                source,
                condition,
            } => {
                x64_lock(original.lock, None, false)?;
                self.read(&KernelSource::Operand(*source), memory, original.next_ip)?;
                if self.condition(*condition) {
                    self.write(
                        &crate::x64_integer_plan::KernelOperand::Register(*destination),
                        memory,
                        original.next_ip,
                    )?;
                } else if destination.width == 32 {
                    self.read(
                        &KernelSource::Operand(crate::x64_integer_plan::KernelOperand::Register(
                            *destination,
                        )),
                        memory,
                        original.next_ip,
                    )?;
                    self.write(
                        &crate::x64_integer_plan::KernelOperand::Register(*destination),
                        memory,
                        original.next_ip,
                    )?;
                }
            }
            KernelOperation::SetCondition {
                destination,
                condition,
            } => {
                x64_lock(original.lock, None, false)?;
                self.low = if self.condition(*condition) { 1 } else { 0 };
                self.high = 0;
                self.write(destination, memory, original.next_ip)?;
            }
            KernelOperation::Shift { .. }
            | KernelOperation::Multiply { .. }
            | KernelOperation::Unsupported => {
                execute_x64_plan(&original, memory, self.state)?;
            }
            KernelOperation::Increment {
                destination,
                subtract,
            } => {
                let carry = self.flags_low() & 1;
                self.read(
                    &KernelSource::Operand(*destination),
                    memory,
                    original.next_ip,
                )?;
                self.alu(
                    if *subtract {
                        crate::x86_alu::AluOperation::Sub
                    } else {
                        crate::x86_alu::AluOperation::Add
                    },
                    operand_width(destination),
                    1,
                    0,
                );
                self.state
                    .flags
                    .write_low_word((self.flags_low() & !1) | carry);
                self.write(destination, memory, original.next_ip)?;
            }
            KernelOperation::Move {
                destination,
                source,
            } => {
                x64_lock(original.lock, None, false)?;
                self.read(source, memory, original.next_ip)?;
                self.write(destination, memory, original.next_ip)?;
            }
            KernelOperation::Lea {
                destination,
                source,
            } => {
                x64_lock(original.lock, None, false)?;
                self.address(source);
                self.write(
                    &crate::x64_integer_plan::KernelOperand::Register(*destination),
                    memory,
                    original.next_ip,
                )?;
            }
            KernelOperation::Alu {
                operation,
                destination,
                source,
            } => {
                self.read(source, memory, original.next_ip)?;
                let (right_low, right_high) = (self.low, self.high);
                let writes = *operation != crate::x86_alu::AluOperation::Cmp
                    && *operation != crate::x86_alu::AluOperation::Test;
                let address = match destination {
                    crate::x64_integer_plan::KernelOperand::Memory(memory_operand) => {
                        Some(crate::x64_operands::operand_address(
                            self.state,
                            &memory_operand.source,
                            original.next_ip,
                        )?)
                    }
                    _ => None,
                };
                if let Some(address) = address {
                    self.read_memory(memory, address, operand_width(destination));
                } else {
                    self.read(
                        &KernelSource::Operand(*destination),
                        memory,
                        original.next_ip,
                    )?;
                }
                self.alu(
                    *operation,
                    operand_width(destination),
                    right_low,
                    right_high,
                );
                if writes {
                    if let Some(address) = address {
                        self.write_memory(memory, address, operand_width(destination));
                    } else {
                        self.write(destination, memory, original.next_ip)?;
                    }
                }
            }
            KernelOperation::Branch { condition, target } => {
                x64_lock(original.lock, None, false)?;
                if condition.is_none() || self.condition(condition.unwrap()) {
                    let address = if target.canonical {
                        target.value
                    } else {
                        canonical_address(target.value).map_err(|_| X64Error::ProcessorFault {
                            vector: 13,
                            detail: "non-canonical address",
                        })?
                    };
                    self.state.instruction_pointer = address;
                }
            }
            KernelOperation::Jump { target } => {
                x64_lock(original.lock, None, false)?;
                let address = self.target(target, memory, original.next_ip)?;
                self.state.instruction_pointer = address;
            }
            KernelOperation::Call { target } => {
                x64_lock(original.lock, None, false)?;
                let target = self.target(target, memory, original.next_ip)?;
                let stack = self.rsp().wrapping_sub(8);
                self.write_memory_u64(memory, stack, original.next_ip)?;
                self.set_rsp(stack)?;
                self.state.instruction_pointer = target;
            }
            KernelOperation::Push { source, width } => {
                x64_lock(original.lock, None, false)?;
                self.read(source, memory, original.next_ip)?;
                let stack = self.rsp().wrapping_sub(if *width == 64 { 8 } else { 2 });
                let (low, high) = (self.low, self.high);
                self.write_memory_bulk(memory, stack, *width, low, high);
                self.set_rsp(stack)?;
            }
            KernelOperation::Pop { destination, width } => {
                x64_lock(original.lock, None, false)?;
                let stack = self.rsp();
                self.low = self.read_memory_u64(memory, stack)? as u32;
                self.high = 0;
                self.set_rsp(stack.wrapping_add(if *width == 64 { 8 } else { 2 }))?;
                self.write(destination, memory, original.next_ip)?;
            }
        }
        Ok(())
    }

    /// `execute`: run one prepared integer plan.
    pub fn execute(
        &mut self,
        plan: &X64IntegerPlan,
        memory: &mut dyn X87Memory,
    ) -> Result<X64Flow, X64Error> {
        self.execute_impl(plan, memory)
    }

    fn execute_impl(
        &mut self,
        plan: &X64IntegerPlan,
        memory: &mut dyn X87Memory,
    ) -> Result<X64Flow, X64Error> {
        let original = plan.original;
        match &plan.operation {
            KernelOperation::Nop => {
                x64_lock(original.lock, None, false)?;
                Ok(X64Flow::Advance)
            }
            KernelOperation::Extend { .. } => {
                x64_lock(original.lock, None, false)?;
                self.extend(&plan.operation, memory, original.next_ip)?;
                Ok(X64Flow::Advance)
            }
            KernelOperation::RegisterMove {
                destination,
                source,
            } => {
                x64_lock(original.lock, None, false)?;
                self.register_move(*destination, *source);
                Ok(X64Flow::Advance)
            }
            KernelOperation::RegisterAlu {
                operation,
                destination,
                source,
            } => {
                self.register_alu(*operation, *destination, *source, original.lock)?;
                Ok(X64Flow::Advance)
            }
            KernelOperation::ConditionalMove {
                destination,
                source,
                condition,
            } => {
                x64_lock(original.lock, None, false)?;
                self.read(&KernelSource::Operand(*source), memory, original.next_ip)?;
                if self.condition(*condition) {
                    self.write(
                        &crate::x64_integer_plan::KernelOperand::Register(*destination),
                        memory,
                        original.next_ip,
                    )?;
                } else if destination.width == 32 {
                    self.read(
                        &KernelSource::Operand(crate::x64_integer_plan::KernelOperand::Register(
                            *destination,
                        )),
                        memory,
                        original.next_ip,
                    )?;
                    self.write(
                        &crate::x64_integer_plan::KernelOperand::Register(*destination),
                        memory,
                        original.next_ip,
                    )?;
                }
                Ok(X64Flow::Advance)
            }
            KernelOperation::SetCondition {
                destination,
                condition,
            } => {
                x64_lock(original.lock, None, false)?;
                self.low = if self.condition(*condition) { 1 } else { 0 };
                self.high = 0;
                self.write(destination, memory, original.next_ip)?;
                Ok(X64Flow::Advance)
            }
            KernelOperation::Unsupported
            | KernelOperation::Shift { .. }
            | KernelOperation::Multiply { .. } => execute_x64_plan(&original, memory, self.state),
            KernelOperation::Increment {
                destination,
                subtract,
            } => {
                let width = match destination {
                    crate::x64_integer_plan::KernelOperand::Register(register) => register.width,
                    crate::x64_integer_plan::KernelOperand::Memory(memory) => memory.width,
                };
                let address = match destination {
                    crate::x64_integer_plan::KernelOperand::Memory(memory) => {
                        Some(crate::x64_operands::operand_address(
                            self.state,
                            &memory.source,
                            original.next_ip,
                        )?)
                    }
                    _ => None,
                };
                let carry = self.flags_low() & 1;
                if let Some(address) = address {
                    self.read_memory(memory, address, width);
                } else {
                    self.read(
                        &KernelSource::Operand(*destination),
                        memory,
                        original.next_ip,
                    )?;
                }
                self.alu(
                    if *subtract {
                        crate::x86_alu::AluOperation::Sub
                    } else {
                        crate::x86_alu::AluOperation::Add
                    },
                    width,
                    1,
                    0,
                );
                if let Some(address) = address {
                    self.write_memory(memory, address, width);
                } else {
                    self.write(destination, memory, original.next_ip)?;
                }
                self.state
                    .flags
                    .write_low_word((self.flags_low() & !1) | carry);
                Ok(X64Flow::Advance)
            }
            KernelOperation::Move {
                destination,
                source,
            } => {
                x64_lock(original.lock, None, false)?;
                self.read(source, memory, original.next_ip)?;
                self.write(destination, memory, original.next_ip)?;
                Ok(X64Flow::Advance)
            }
            KernelOperation::Lea {
                destination,
                source,
            } => {
                x64_lock(original.lock, None, false)?;
                self.address(source);
                self.write(
                    &crate::x64_integer_plan::KernelOperand::Register(*destination),
                    memory,
                    original.next_ip,
                )?;
                Ok(X64Flow::Advance)
            }
            KernelOperation::Alu {
                operation,
                destination,
                source,
            } => {
                self.read(source, memory, original.next_ip)?;
                let (right_low, right_high) = (self.low, self.high);
                let writes = *operation != crate::x86_alu::AluOperation::Cmp
                    && *operation != crate::x86_alu::AluOperation::Test;
                let address = match destination {
                    crate::x64_integer_plan::KernelOperand::Memory(memory) => {
                        Some(crate::x64_operands::operand_address(
                            self.state,
                            &memory.source,
                            original.next_ip,
                        )?)
                    }
                    _ => None,
                };
                if let Some(address) = address {
                    self.read_memory(
                        memory,
                        address,
                        match destination {
                            crate::x64_integer_plan::KernelOperand::Memory(memory) => memory.width,
                            _ => unreachable!(),
                        },
                    );
                } else {
                    self.read(
                        &KernelSource::Operand(*destination),
                        memory,
                        original.next_ip,
                    )?;
                }
                self.alu(
                    *operation,
                    operand_width(destination),
                    right_low,
                    right_high,
                );
                if writes {
                    if let Some(address) = address {
                        self.write_memory(memory, address, operand_width(destination));
                    } else {
                        self.write(destination, memory, original.next_ip)?;
                    }
                }
                Ok(X64Flow::Advance)
            }
            KernelOperation::Branch { condition, target } => {
                x64_lock(original.lock, None, false)?;
                match condition {
                    Some(code) if !self.condition(*code) => Ok(X64Flow::Advance),
                    _ => {
                        let address = if target.canonical {
                            target.value
                        } else {
                            canonical_address(target.value).map_err(|_| {
                                X64Error::ProcessorFault {
                                    vector: 13,
                                    detail: "non-canonical address",
                                }
                            })?
                        };
                        Ok(X64Flow::Branch { target: address })
                    }
                }
            }
            KernelOperation::Jump { target } => {
                x64_lock(original.lock, None, false)?;
                Ok(X64Flow::Branch {
                    target: self.target(target, memory, original.next_ip)?,
                })
            }
            KernelOperation::Call { target } => {
                x64_lock(original.lock, None, false)?;
                let target = self.target(target, memory, original.next_ip)?;
                let stack = self.rsp().wrapping_sub(8);
                self.write_memory_u64(memory, stack, original.next_ip)?;
                self.set_rsp(stack)?;
                Ok(X64Flow::Branch { target })
            }
            KernelOperation::Push { source, width } => {
                x64_lock(original.lock, None, false)?;
                self.read(source, memory, original.next_ip)?;
                let stack = self.rsp().wrapping_sub(if *width == 64 { 8 } else { 2 });
                self.write_memory_bulk(memory, stack, *width, self.low, self.high);
                self.set_rsp(stack)?;
                Ok(X64Flow::Advance)
            }
            KernelOperation::Pop { destination, width } => {
                x64_lock(original.lock, None, false)?;
                let stack = self.rsp();
                self.low = self.read_memory_u64(memory, stack)? as u32;
                self.high = 0;
                self.set_rsp(stack.wrapping_add(if *width == 64 { 8 } else { 2 }))?;
                self.write(destination, memory, original.next_ip)?;
                Ok(X64Flow::Advance)
            }
        }
    }

    fn rsp(&self) -> u64 {
        let index = rsp_word_index();
        (self.word(index) as u64) | (self.word(index + 1) as u64) << 32
    }

    fn set_rsp(&mut self, value: u64) -> Result<(), X64Error> {
        let index = rsp_word_index();
        self.word_values.insert(index, value as u32);
        self.word_values.insert(index + 1, (value >> 32) as u32);
        Ok(())
    }

    fn read_memory_u64(&self, memory: &dyn X87Memory, address: u64) -> Result<u64, X64Error> {
        let bytes = memory.copy(address, 8).map_err(|_| X64Error::OutOfBounds)?;
        Ok(u64::from_le_bytes(bytes[..8].try_into().unwrap()))
    }

    fn write_memory_u64(
        &mut self,
        memory: &mut dyn X87Memory,
        address: u64,
        value: u64,
    ) -> Result<(), X64Error> {
        memory
            .write(address, &value.to_le_bytes())
            .map_err(|_| X64Error::OutOfBounds)
    }

    fn write_memory_bulk(
        &mut self,
        memory: &mut dyn X87Memory,
        address: u64,
        width: u32,
        low: u32,
        high: u32,
    ) {
        if width == 64 {
            let mut bytes = [0u8; 8];
            bytes[..4].copy_from_slice(&low.to_le_bytes());
            bytes[4..].copy_from_slice(&high.to_le_bytes());
            let _ = memory.write(address, &bytes);
        } else {
            let _ = memory.write(address, &low.to_le_bytes()[..2]);
        }
    }
}

/// One prepared step of an `executeBlock` run (`X64IntegerStep`).
#[derive(Clone, Copy, Debug)]
pub struct X64IntegerStep {
    pub start: u64,
    pub integer: X64IntegerPlan,
    pub safe: bool,
}

impl X64IntegerStep {
    pub fn unobserved_path(&self) -> bool {
        !self.safe
            && !matches!(
                self.integer.operation,
                KernelOperation::Push { .. }
                    | KernelOperation::Call { .. }
                    | KernelOperation::Pop { .. }
            )
    }
}

/// `executeBlock` disposition.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BlockKind {
    Return,
    Complete,
}

/// `X64IntegerBlockResult`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BlockResult {
    pub kind: BlockKind,
    pub instructions: u64,
}

fn operand_width(operand: &crate::x64_integer_plan::KernelOperand) -> u32 {
    match operand {
        crate::x64_integer_plan::KernelOperand::Register(register) => register.width,
        crate::x64_integer_plan::KernelOperand::Memory(memory) => memory.width,
    }
}

/// No-op memory for register-only paths (writes through the word bank
/// never touch memory in those arms).
#[allow(dead_code)]
struct FlatStub;

impl X87Memory for FlatStub {
    fn copy(&self, _address: u64, _byte_length: usize) -> Result<Vec<u8>, crate::x87::X87Error> {
        Err(crate::x87::X87Error::Unsupported)
    }

    fn copy_into(
        &self,
        _address: u64,
        _destination: &mut [u8],
    ) -> Result<(), crate::x87::X87Error> {
        Err(crate::x87::X87Error::Unsupported)
    }

    fn write(&mut self, _address: u64, _bytes: &[u8]) -> Result<(), crate::x87::X87Error> {
        Err(crate::x87::X87Error::Unsupported)
    }
}
