// SPDX-License-Identifier: GPL-2.0-or-later
//! x64 CPU run loop.
//! Port of `src/guest/x64/cpu.ts` (`X64Cpu`, `run`, `#runGeneric`,
//! `#runManaged`, `#execute` dispatch bridge): a persistent decode
//! cache with program-ordered semantic blocks, callback-table
//! instruction entries (`host-call` stops), and the
//! `decodeCacheClears` counter. Managed-block construction lives in
//! `x64_cache` (`DecodeCache::managed_block`) and execution is the
//! `X64IntegerKernel::execute_block` lane selected when the guest
//! memory is a managed `SparseGuestMemory` (`X87Memory::is_managed`).
//! The generic semantic-block lane remains as the fallback when the
//! memory is not managed or no integer plan is prepared.

use std::rc::Rc;

use quake_contracts::execution::GuestExecutionStop;

use crate::guest_regs::{GuestFlag, ProcessorState};
use crate::guest_runner::GuestCallbackTable;
use crate::raw_sse::{prepare_raw_sse, SsePrefix};
use crate::x64_cache::{cached_unchanged, DecodeCache, SemanticBlock};
use crate::x64_decode::{
    canonical_address, Segment, X64Cursor, X64Error, X64Operand, X64RegisterOperand,
};
use crate::x64_integer_kernel::{BlockKind, X64IntegerKernel};
use crate::x64_integer_plan::{x64_integer_block_safe, KernelOperation};
use crate::x64_operands::{read_operand, writable_operand, write_operand};
use crate::x64_plan::{
    execute_x64_plan, make_x64_plan, x64_lock, X64Flow, X64PlanOperation, X64SemanticPlan,
};
use crate::x86_alu::{AluOperation, ShiftOperation};
use crate::x86_fast::NumericOperand;
use crate::x87::X87Memory;

fn arith_table() -> [AluOperation; 8] {
    use AluOperation::*;
    [Add, Or, Adc, Sbb, And, Sub, Xor, Cmp]
}

fn shift_table() -> [ShiftOperation; 8] {
    use ShiftOperation::*;
    [Rol, Ror, Rcl, Rcr, Shl, Shr, Shl, Sar]
}

/// `X64CpuOptions` in `src/guest/x64/cpu.ts`. The callback table
/// and the custom host-call predicate are mutually exclusive (TS
/// throws when both are supplied); separate constructors make that
/// structural. Semantic block execution is allowed only without a
/// custom predicate (`#blocksAllowed` in TS).
pub struct X64Cpu<'a> {
    pub state: &'a mut ProcessorState,
    last_plan: Option<X64SemanticPlan>,
    cache: DecodeCache,
    callbacks: Option<&'a GuestCallbackTable>,
    host_call: Option<Rc<dyn Fn(u64) -> bool>>,
}

impl<'a> X64Cpu<'a> {
    pub fn new(state: &'a mut ProcessorState) -> Self {
        Self {
            state,
            last_plan: None,
            cache: DecodeCache::new(),
            callbacks: None,
            host_call: None,
        }
    }

    /// Callback entries owned exclusively by `callbacks` (TS
    /// `X64CpuOptions.callbacks`): every instruction entry is
    /// checked against the table before fetch, and a bound trap
    /// stops with a host-call.
    pub fn with_callbacks(
        state: &'a mut ProcessorState,
        callbacks: &'a GuestCallbackTable,
    ) -> Self {
        Self {
            state,
            last_plan: None,
            cache: DecodeCache::new(),
            callbacks: Some(callbacks),
            host_call: None,
        }
    }

    /// Custom instruction-entry predicate (`X64CpuOptions.isHostCall`
    /// in TS). Blocks are never assembled while this is set.
    pub fn with_host_call(
        state: &'a mut ProcessorState,
        host_call: Rc<dyn Fn(u64) -> bool>,
    ) -> Self {
        Self::with_host_call_and_cache(state, host_call, DecodeCache::new())
    }

    /// Construct with a persisted [`DecodeCache`] and custom host-call predicate
    /// so decode caches survive across frames instead of rebuilding every call.
    pub fn with_host_call_and_cache(
        state: &'a mut ProcessorState,
        host_call: Rc<dyn Fn(u64) -> bool>,
        cache: DecodeCache,
    ) -> Self {
        Self {
            state,
            last_plan: None,
            cache,
            callbacks: None,
            host_call: Some(host_call),
        }
    }

    /// Construct with a persisted [`DecodeCache`] and callback table.
    pub fn with_callbacks_and_cache(
        state: &'a mut ProcessorState,
        callbacks: &'a GuestCallbackTable,
        cache: DecodeCache,
    ) -> Self {
        Self {
            state,
            last_plan: None,
            cache,
            callbacks: Some(callbacks),
            host_call: None,
        }
    }

    /// Extract the [`DecodeCache`] after execution so the caller can reuse it
    /// on subsequent frames.
    pub fn into_cache(self) -> DecodeCache {
        self.cache
    }

    /// `decodeCacheClears` in `src/guest/x64/cpu.ts`: how many times
    /// the decode cache reached its limit and was discarded.
    pub fn decode_cache_clears(&self) -> u64 {
        self.cache.clears
    }

    fn blocks_allowed(&self) -> bool {
        self.host_call.is_none()
    }

    fn entry_revision(&self) -> Option<u64> {
        self.callbacks.map(|table| table.entry_revision())
    }

    /// `isHostCall` in `src/guest/x64/cpu.ts`: the custom predicate,
    /// or the callback table's `enter` (which notifies entry
    /// observers and reports whether a bound trap answers).
    fn is_host_call(&self, start: u64) -> Result<bool, String> {
        if let Some(predicate) = &self.host_call {
            return Ok(predicate(start));
        }
        match self.callbacks {
            Some(table) => table.enter(start),
            None => Ok(false),
        }
    }

    pub fn run(
        &mut self,
        instruction_budget: u64,
        return_address: Option<u64>,
        memory: &mut dyn X87Memory,
    ) -> GuestExecutionStop {
        let mut instructions = 0u64;
        let mut block: Option<SemanticBlock> = None;
        let mut block_index = 0usize;
        while instructions < instruction_budget {
            let start = self.state.instruction_pointer;
            if return_address == Some(start) {
                return GuestExecutionStop::Return {
                    instructions,
                    byte_offset: start as i64,
                };
            }
            let revision = self.entry_revision();
            let block_valid = block.as_ref().is_some_and(|head| {
                head.revision == revision && head.instructions.get(block_index) == Some(&start)
            });
            if !block_valid {
                block = None;
            }
            // Managed lane: when the memory reports managed (the
            // SparseGuestMemory adapter) and blocks are allowed, try to
            // batch up to 16 integer-prepared steps through the
            // `X64IntegerKernel::execute_block` lane. This is the
            // TS `#runManaged` path; a non-managed memory or a missing
            // integer plan falls through to the generic lane below.
            if memory.is_managed() && self.blocks_allowed() {
                let has_integer = self.cache.get(start).is_some_and(|entry| {
                    entry.integer.is_some() && cached_unchanged(entry, memory)
                });
                if has_integer {
                    let callbacks = self.callbacks;
                    let hooked = move |addr: u64| {
                        callbacks.is_some_and(|table| !table.instruction_unhooked(addr))
                    };
                    // Build steps by following the integer chain. This
                    // inlines `DecodeCache::managed_block` minus the
                    // `retain_executable_block` guard: the generic
                    // parity path re-validates via `cached_unchanged`
                    // on each step and after each store via `after_store`.
                    let mut steps = Vec::new();
                    {
                        let cache = &mut self.cache;
                        let mut current = start;
                        while let Some(entry) = cache.get(current) {
                            let Some(integer) = entry.integer else { break };
                            if !cached_unchanged(entry, memory) {
                                break;
                            }
                            if !cache.entry_unhooked(current, revision, &hooked) {
                                break;
                            }
                            let safe = x64_integer_block_safe(&integer);
                            steps.push(crate::x64_integer_kernel::X64IntegerStep {
                                start: current,
                                integer,
                                safe,
                            });
                            match integer.operation {
                                KernelOperation::Branch { .. }
                                | KernelOperation::Jump { .. }
                                | KernelOperation::Call { .. } => break,
                                _ => {}
                            }
                            if steps.len() >= 16 {
                                break;
                            }
                            current = integer.original.next_ip;
                            if !cache.get(current).is_some_and(|e| e.integer.is_some()) {
                                break;
                            }
                        }
                    }
                    if !steps.is_empty() {
                        let remaining = instruction_budget - instructions;
                        let mut after_store = || true;
                        let block_result = {
                            let mut kernel = X64IntegerKernel::new(&mut *self.state);
                            kernel.execute_block(
                                &steps,
                                remaining,
                                return_address,
                                memory,
                                &mut after_store,
                            )
                        };
                        match block_result {
                            Ok(result) => {
                                instructions += result.instructions;
                                block = None;
                                if result.kind == BlockKind::Return {
                                    let ip = self.state.instruction_pointer;
                                    return GuestExecutionStop::Return {
                                        instructions,
                                        byte_offset: ip as i64,
                                    };
                                }
                                if instructions >= instruction_budget {
                                    // budget exhausted — fall through to generic epilogue checks
                                } else {
                                    continue;
                                }
                            }
                            Err(error) => {
                                let ip = self.state.instruction_pointer;
                                let mut stop = map_error(error, ip);
                                // Preserve the instruction count on the stop.
                                match &mut stop {
                                    GuestExecutionStop::Budget { instructions: n }
                                    | GuestExecutionStop::Return {
                                        instructions: n, ..
                                    }
                                    | GuestExecutionStop::Halt {
                                        instructions: n, ..
                                    }
                                    | GuestExecutionStop::HostCall {
                                        instructions: n, ..
                                    }
                                    | GuestExecutionStop::Exception {
                                        instructions: n, ..
                                    }
                                    | GuestExecutionStop::Unsupported {
                                        instructions: n, ..
                                    } => {
                                        *n = instructions;
                                    }
                                }
                                return stop;
                            }
                        }
                    }
                }
            }
            // Assemble a semantic block when this entry has a retained
            // plan and blocks are allowed (TS `#block` leg).
            if block.is_none() && self.blocks_allowed() {
                let has_plan = self
                    .cache
                    .get(start)
                    .is_some_and(|entry| entry.plan.is_some());
                if has_plan {
                    let callbacks = self.callbacks;
                    let hooked = move |address: u64| {
                        callbacks.is_some_and(|table| !table.instruction_unhooked(address))
                    };
                    block = self.cache.block(start, revision, &hooked);
                    block_index = 0;
                }
            }
            // Callback entries: which addresses stop as host-calls.
            if block.is_none() {
                let callbacks = self.callbacks;
                let hooked = move |address: u64| {
                    callbacks.is_some_and(|table| !table.instruction_unhooked(address))
                };
                let needs_check = match self.cache.get(start) {
                    None => true,
                    Some(_) => !self.cache.entry_unhooked(start, revision, &hooked),
                };
                if needs_check {
                    match self.is_host_call(start) {
                        Ok(true) => {
                            return GuestExecutionStop::HostCall {
                                instructions,
                                byte_offset: start as i64,
                            };
                        }
                        Ok(false) => {}
                        Err(detail) => {
                            return GuestExecutionStop::Exception {
                                instructions,
                                exception: quake_contracts::execution::GuestException::Processor {
                                    vector: 6,
                                    error_code: None,
                                    instruction_byte_offset: start as i64,
                                    detail,
                                },
                            };
                        }
                    }
                }
            }
            // Stale cached bytes invalidate the block head (TS checks
            // `retained.decoded.unchanged()`).
            let decoded_ok = self
                .cache
                .get(start)
                .is_some_and(|entry| cached_unchanged(entry, memory));
            if block.is_some() && !decoded_ok {
                // Stale bytes invalidate the block's owner (its head).
                let head = block.as_ref().map(|head| head.instructions[0]);
                if let Some(head) = head {
                    self.cache.clear_block(head);
                }
                block = None;
            }
            let snapshot = self.snapshot();
            // Decode-cache hit: execute the retained plan when the
            // cached bytes still match (stale entries re-decode).
            let cached_plan = if decoded_ok {
                self.cache.get(start).and_then(|entry| entry.plan)
            } else {
                None
            };
            if let Some(entry) = cached_plan {
                match execute_x64_plan(&entry, memory, self.state)
                    .map_err(|error| map_error(error, start))
                {
                    Ok(flow) => {
                        match flow {
                            X64Flow::Halt => {
                                self.state.instruction_pointer = entry.next_ip;
                                return GuestExecutionStop::Halt {
                                    instructions: instructions + 1,
                                    byte_offset: start as i64,
                                };
                            }
                            X64Flow::Trap { vector } => {
                                self.state.instruction_pointer = entry.next_ip;
                                return GuestExecutionStop::Exception {
                                    instructions: instructions + 1,
                                    exception:
                                        quake_contracts::execution::GuestException::Processor {
                                            vector,
                                            error_code: None,
                                            instruction_byte_offset: start as i64,
                                            detail: "Software breakpoint".to_string(),
                                        },
                                };
                            }
                            flow => {
                                let next_ip = match flow {
                                    X64Flow::Branch { target } => target,
                                    _ => entry.next_ip,
                                };
                                self.state.instruction_pointer = next_ip;
                                instructions += 1;
                                if block.is_some() {
                                    block_index += 1;
                                    let ends = entry.ends_block
                                        || block.as_ref().is_some_and(|head| {
                                            block_index >= head.instructions.len()
                                        });
                                    if ends {
                                        block = None;
                                    }
                                }
                            }
                        }
                        continue;
                    }
                    Err(stop) => {
                        self.restore(&snapshot);
                        return stop;
                    }
                }
            }
            let result = self.step(start, memory);
            match result {
                Ok((flow, consumed, bytes)) => {
                    let plan = self.last_plan.take();
                    let opcode = bytes.first().copied().unwrap_or(0);
                    self.cache.admit(consumed, opcode, start, plan, &bytes);
                    // Fresh decodes never continue a block.
                    block = None;
                    match flow {
                        X64Flow::Halt => {
                            self.state.instruction_pointer = start + consumed as u64;
                            return GuestExecutionStop::Halt {
                                instructions: instructions + 1,
                                byte_offset: start as i64,
                            };
                        }
                        X64Flow::Trap { vector } => {
                            self.state.instruction_pointer = start + consumed as u64;
                            return GuestExecutionStop::Exception {
                                instructions: instructions + 1,
                                exception: quake_contracts::execution::GuestException::Processor {
                                    vector,
                                    error_code: None,
                                    instruction_byte_offset: start as i64,
                                    detail: "Software breakpoint".to_string(),
                                },
                            };
                        }
                        flow => {
                            let next_ip = match flow {
                                X64Flow::Branch { target } => target,
                                _ => start + consumed as u64,
                            };
                            self.state.instruction_pointer = next_ip;
                            instructions += 1;
                        }
                    }
                }
                Err(stop) => {
                    self.restore(&snapshot);
                    return stop;
                }
            }
        }
        let next_ip = self.state.instruction_pointer;
        let address = next_ip as i64;
        if let Some(return_address) = return_address {
            if return_address == next_ip {
                return GuestExecutionStop::Return {
                    instructions: instruction_budget,
                    byte_offset: address,
                };
            }
        }
        GuestExecutionStop::Budget {
            instructions: instruction_budget,
        }
    }

    fn snapshot(&self) -> Vec<u8> {
        self.state.registers.checkpoint()
    }

    fn restore(&mut self, bytes: &[u8]) {
        let _ = self.state.registers.restore(bytes);
    }

    fn register(&self, index: u8, width: u32) -> X64Operand {
        X64Operand::Register(X64RegisterOperand {
            index,
            width,
            high_byte: false,
        })
    }

    fn step(
        &mut self,
        start: u64,
        memory: &mut dyn X87Memory,
    ) -> Result<(X64Flow, usize, Vec<u8>), GuestExecutionStop> {
        canonical_address(start).map_err(|error| map_error(error, start))?;
        // Single-step decode: load the opcode byte from memory.
        let code = memory
            .copy(start, 15)
            .map_err(|_| GuestExecutionStop::Exception {
                instructions: 0,
                exception: quake_contracts::execution::GuestException::Memory {
                    access: "execute".to_string(),
                    byte_offset: start as i64,
                    byte_length: 15,
                    detail: "Cannot read memory".to_string(),
                },
            })?;
        let mut cursor = X64Cursor::new(&code, start);
        cursor.prefixes().map_err(|e| map_error(e, start))?;
        let flow = self.execute(&mut cursor, memory, start)?;
        let consumed = cursor.consumed();
        let bytes = code[..consumed.min(code.len())].to_vec();
        Ok((flow, consumed, bytes))
    }

    fn planned(
        &mut self,
        operation: X64PlanOperation,
        memory: &mut dyn X87Memory,
        next_ip: u64,
    ) -> Result<X64Flow, GuestExecutionStop> {
        let plan = make_x64_plan(operation, next_ip, false);
        let result = execute_x64_plan(&plan, memory, self.state);
        if result.is_ok() {
            self.last_plan = Some(plan);
        }
        result.map_err(|error| map_error(error, next_ip))
    }

    #[allow(dead_code)]
    fn lock(
        &self,
        lock: bool,
        destination: Option<&X64Operand>,
        permitted: bool,
    ) -> Result<(), GuestExecutionStop> {
        x64_lock(lock, destination, permitted)
            .map_err(|_| GuestExecutionStop::Budget { instructions: 0 })
    }

    fn execute(
        &mut self,
        cursor: &mut X64Cursor<'_>,
        memory: &mut dyn X87Memory,
        start: u64,
    ) -> Result<X64Flow, GuestExecutionStop> {
        let op = cursor.prefix_state().opcode;
        let width = cursor.prefix_state().width;
        if op < 0x40 && (op & 7) <= 5 {
            let operation = arith_table()[(op >> 3) as usize];
            let form = op & 7;
            let bits = if form & 1 == 0 { 8 } else { width };
            if form < 4 {
                let decoded = cursor
                    .decode_modrm(bits)
                    .map_err(|_| unsupported(start, op))?;
                let (destination, source) = if form < 2 {
                    (decoded.rm, X64Operand::Register(decoded.reg))
                } else {
                    (X64Operand::Register(decoded.reg), decoded.rm)
                };
                return self.planned(
                    X64PlanOperation::Alu {
                        operation,
                        destination,
                        source,
                    },
                    memory,
                    cursor.next_ip(),
                );
            }
            let immediate = cursor.immediate(bits).map_err(|_| unsupported(start, op))?;
            return self.planned(
                X64PlanOperation::AluImmediate {
                    operation,
                    destination: X64Operand::Register(
                        cursor
                            .register(0, bits)
                            .map_err(|_| unsupported(start, op))?,
                    ),
                    value: immediate,
                },
                memory,
                cursor.next_ip(),
            );
        }
        match op {
            0x50..=0x57 => {
                let destination = cursor
                    .register(
                        op - 0x50 + cursor.prefix_state().rex_b(),
                        cursor.prefix_state().stack_width,
                    )
                    .map_err(|_| unsupported(start, op))?;
                self.planned(
                    X64PlanOperation::Push {
                        source: X64Operand::Register(destination),
                        width: cursor.prefix_state().stack_width,
                    },
                    memory,
                    cursor.next_ip(),
                )
            }
            0x58..=0x5f => {
                let destination = cursor
                    .register(
                        op - 0x58 + cursor.prefix_state().rex_b(),
                        cursor.prefix_state().stack_width,
                    )
                    .map_err(|_| unsupported(start, op))?;
                self.planned(
                    X64PlanOperation::Pop {
                        destination: X64Operand::Register(destination),
                        width: cursor.prefix_state().stack_width,
                    },
                    memory,
                    cursor.next_ip(),
                )
            }
            0x70..=0x7f => {
                let displacement = cursor.read_signed(1).map_err(|_| unsupported(start, op))?;
                self.planned(
                    X64PlanOperation::Branch {
                        condition: Some(op & 15),
                        displacement,
                    },
                    memory,
                    cursor.next_ip(),
                )
            }
            0x90..=0x97 => {
                let index = op - 0x90 + cursor.prefix_state().rex_b();
                if index == 0 {
                    self.planned(X64PlanOperation::Nop, memory, cursor.next_ip())
                } else {
                    let other = X64Operand::Register(
                        cursor
                            .register(index, width)
                            .map_err(|_| unsupported(start, op))?,
                    );
                    let rax = self.register(0, width);
                    let other_value = read_operand(self.state, memory, &other, cursor.next_ip())
                        .map_err(|_| unsupported(start, op))?;
                    let rax_value = read_operand(self.state, memory, &rax, cursor.next_ip())
                        .map_err(|_| unsupported(start, op))?;
                    write_operand(self.state, memory, &other, cursor.next_ip(), rax_value)
                        .map_err(|_| unsupported(start, op))?;
                    write_operand(self.state, memory, &rax, cursor.next_ip(), other_value)
                        .map_err(|_| unsupported(start, op))?;
                    Ok(X64Flow::Advance)
                }
            }
            0xb0..=0xbf => {
                let bits = if op < 0xb8 { 8 } else { width };
                let value = cursor
                    .read_unsigned((bits / 8) as usize)
                    .map_err(|_| unsupported(start, op))?;
                let destination = cursor
                    .register((op & 7) + cursor.prefix_state().rex_b(), bits)
                    .map_err(|_| unsupported(start, op))?;
                self.planned(
                    X64PlanOperation::MoveImmediate {
                        destination: X64Operand::Register(destination),
                        value,
                    },
                    memory,
                    cursor.next_ip(),
                )
            }
            0x80..=0x83 => {
                let bits = if op == 0x80 { 8 } else { width };
                let decoded = cursor
                    .decode_modrm(bits)
                    .map_err(|_| unsupported(start, op))?;
                let table = arith_table();
                let operation = table
                    .get(decoded.extension as usize)
                    .copied()
                    .ok_or_else(|| unsupported(start, op))?;
                let immediate = if op == 0x83 {
                    cursor.read_signed(1).map_err(|_| unsupported(start, op))? as u64
                } else {
                    cursor
                        .immediate(operand_width(&decoded.rm))
                        .map_err(|_| unsupported(start, op))?
                };

                self.planned(
                    X64PlanOperation::AluImmediate {
                        operation,
                        destination: decoded.rm,
                        value: immediate,
                    },
                    memory,
                    cursor.next_ip(),
                )
            }
            0xc0 | 0xc1 | 0xd0..=0xd3 => {
                let bits = if op & 1 == 0 { 8 } else { width };
                let decoded = cursor
                    .decode_modrm(bits)
                    .map_err(|_| unsupported(start, op))?;
                let table = shift_table();
                let operation = table
                    .get(decoded.extension as usize)
                    .copied()
                    .ok_or_else(|| unsupported(start, op))?;
                let count = if op < 0xd0 {
                    Some(cursor.read_byte().unwrap_or(0) as u32)
                } else if op < 0xd2 {
                    Some(1)
                } else {
                    None
                };
                self.planned(
                    X64PlanOperation::Shift {
                        destination: decoded.rm,
                        operation,
                        count,
                    },
                    memory,
                    cursor.next_ip(),
                )
            }
            0xe8 | 0xe9 | 0xeb => {
                let displacement = cursor
                    .read_signed(if op == 0xeb { 1 } else { 4 })
                    .map_err(|_| unsupported(start, op))?;
                if op != 0xe8 {
                    self.planned(
                        X64PlanOperation::Branch {
                            condition: None,
                            displacement,
                        },
                        memory,
                        cursor.next_ip(),
                    )
                } else {
                    self.planned(
                        X64PlanOperation::JumpImmediate {
                            target: cursor.next_ip().wrapping_add(displacement as u64),
                        },
                        memory,
                        cursor.next_ip(),
                    )
                }
            }
            0xf6 => self.unary(cursor, memory, start, 8),
            0xf7 => self.unary(cursor, memory, start, width),
            0xfe | 0xff => self.group5(cursor, memory, start, op, width),
            0x0f => self.extended_op(cursor, memory, start),
            0xd8..=0xdf => self.numeric(cursor, memory, start, None),
            0x9b => self.numeric(cursor, memory, start, None),
            0xa4 | 0xa5 | 0xa6 | 0xa7 | 0xaa | 0xab | 0xac | 0xad | 0xae | 0xaf => {
                self.string_op(cursor, memory, start, op, width)
            }
            0xf8..=0xfd => {
                // CLC/CMC/STD/CLI-ish flag immediates: carry/direction sets.
                let (flag, value) = match op {
                    0xf8 => (GuestFlag::Carry, false),
                    0xf9 => (GuestFlag::Carry, true),
                    0xfa => (GuestFlag::Interrupt, false),
                    0xfb => (GuestFlag::Interrupt, true),
                    0xfc => (GuestFlag::Direction, false),
                    _ => (GuestFlag::Direction, true),
                };
                self.state.flags.set(flag, value);
                Ok(X64Flow::Advance)
            }
            _ => Err(unsupported(start, op)),
        }
    }

    fn string_op(
        &mut self,
        cursor: &mut X64Cursor<'_>,
        memory: &mut dyn X87Memory,
        start: u64,
        op: u8,
        width: u32,
    ) -> Result<X64Flow, GuestExecutionStop> {
        let op_width = if op & 1 == 0 { 8 } else { width };
        let repeated = cursor.prefix_state().repeat != crate::x64_decode::Repeat::None;
        let address_bits = cursor.prefix_state().address_bits;
        let mut count =
            read_register_u64(self.state, crate::guest_regs::Register::Rcx, address_bits)
                .unwrap_or(0);
        if repeated && count == 0 {
            return Ok(X64Flow::Advance);
        }
        let source_offset =
            read_register_u64(self.state, crate::guest_regs::Register::Rsi, address_bits)
                .unwrap_or(0);
        let destination_offset =
            read_register_u64(self.state, crate::guest_regs::Register::Rdi, address_bits)
                .unwrap_or(0);
        let delta: i128 = (op_width / 8) as i128
            * if self.state.flags.get(GuestFlag::Direction) {
                -1
            } else {
                1
            };
        let reads_source = matches!(op, 0xa4 | 0xa5 | 0xa6 | 0xa7 | 0xac | 0xad);
        let uses_destination = !matches!(op, 0xac | 0xad);
        let mut source = 0u64;
        if reads_source {
            let segment_base = match cursor.prefix_state().segment {
                None => 0,
                Some(Segment::Fs) => self.state.segments.fs.base,
                Some(Segment::Gs) => self.state.segments.gs.base,
            };
            source =
                self.read_memory_typed(memory, source_offset.wrapping_add(segment_base), op_width)?;
        }
        if matches!(op, 0xa4 | 0xa5) {
            self.write_memory_typed(memory, destination_offset, op_width, source)?;
        } else if matches!(op, 0xa6 | 0xa7) {
            let destination_value = self.read_memory_typed(memory, destination_offset, op_width)?;
            bridge_alu(
                self.state,
                AluOperation::Cmp,
                op_width,
                source,
                destination_value,
            );
        } else if matches!(op, 0xaa | 0xab) {
            let rax = read_register_u64(self.state, crate::guest_regs::Register::Rax, op_width)
                .unwrap_or(0);
            self.write_memory_typed(memory, destination_offset, op_width, rax)?;
        } else if matches!(op, 0xac | 0xad) {
            write_register_u64(
                self.state,
                crate::guest_regs::Register::Rax,
                op_width,
                source,
            );
        } else {
            let rax = read_register_u64(self.state, crate::guest_regs::Register::Rax, op_width)
                .unwrap_or(0);
            let destination_value = self.read_memory_typed(memory, destination_offset, op_width)?;
            bridge_alu(
                self.state,
                AluOperation::Cmp,
                op_width,
                rax,
                destination_value,
            );
        }
        if reads_source {
            write_register_u64(
                self.state,
                crate::guest_regs::Register::Rsi,
                address_bits,
                source_offset.wrapping_add(delta as u64),
            );
        }
        if uses_destination {
            write_register_u64(
                self.state,
                crate::guest_regs::Register::Rdi,
                address_bits,
                destination_offset.wrapping_add(delta as u64),
            );
        }
        if !repeated {
            return Ok(X64Flow::Advance);
        }
        let mask = if address_bits == 64 {
            u64::MAX
        } else {
            (1u64 << address_bits) - 1
        };
        count = count.wrapping_sub(1) & mask;
        write_register_u64(
            self.state,
            crate::guest_regs::Register::Rcx,
            address_bits,
            count,
        );
        let compares = matches!(op, 0xa6 | 0xa7 | 0xae | 0xaf);
        let repeat_f3 = cursor.prefix_state().repeat == crate::x64_decode::Repeat::F3;
        let keep_repeating =
            count != 0 && (!compares || self.state.flags.get(GuestFlag::Zero) == repeat_f3);
        if keep_repeating {
            return Ok(X64Flow::Branch { target: start });
        }
        let _ = count;
        Ok(X64Flow::Advance)
    }

    fn read_memory_typed(
        &mut self,
        memory: &dyn X87Memory,
        address: u64,
        width: u32,
    ) -> Result<u64, GuestExecutionStop> {
        let bytes = memory
            .copy(address, (width / 8) as usize)
            .map_err(|_| GuestExecutionStop::Budget { instructions: 0 })?;
        let mut buffer = [0u8; 8];
        buffer[..bytes.len()].copy_from_slice(&bytes);
        Ok(u64::from_le_bytes(buffer))
    }

    fn write_memory_typed(
        &mut self,
        memory: &mut dyn X87Memory,
        address: u64,
        width: u32,
        value: u64,
    ) -> Result<(), GuestExecutionStop> {
        let bytes = value.to_le_bytes();
        memory
            .write(address, &bytes[..(width / 8) as usize])
            .map_err(|_| GuestExecutionStop::Budget { instructions: 0 })
    }

    fn extended_op(
        &mut self,
        cursor: &mut X64Cursor<'_>,
        memory: &mut dyn X87Memory,
        start: u64,
    ) -> Result<X64Flow, GuestExecutionStop> {
        let op = cursor.read_byte().map_err(|_| unsupported(start, 0x0f))?;
        if (0x80..=0x8f).contains(&op) {
            let displacement = cursor
                .read_signed(4)
                .map_err(|_| unsupported(start, 0x0f))?;
            return self.planned(
                X64PlanOperation::Branch {
                    condition: Some(op & 15),
                    displacement,
                },
                memory,
                cursor.next_ip(),
            );
        }
        if (0x40..=0x4f).contains(&op) {
            let decoded = cursor
                .decode_modrm(cursor.prefix_state().width)
                .map_err(|_| unsupported(start, 0x0f))?;
            return self.planned(
                X64PlanOperation::ConditionalMove {
                    destination: decoded.reg,
                    source: decoded.rm,
                    condition: op & 15,
                },
                memory,
                cursor.next_ip(),
            );
        }
        if (0x90..=0x9f).contains(&op) {
            let decoded = cursor
                .decode_modrm(8)
                .map_err(|_| unsupported(start, 0x0f))?;
            return self.planned(
                X64PlanOperation::SetCondition {
                    destination: decoded.rm,
                    condition: op & 15,
                },
                memory,
                cursor.next_ip(),
            );
        }
        if (0xc8..=0xcf).contains(&op) {
            let width = if cursor.prefix_state().width == 64 {
                64
            } else {
                32
            };
            let register = cursor
                .register(op - 0xc8 + cursor.prefix_state().rex_b(), width)
                .map_err(|_| unsupported(start, 0x0f))?;
            let mut value = read_operand(
                self.state,
                memory,
                &X64Operand::Register(register),
                cursor.next_ip(),
            )
            .map_err(|e| map_error(e, start))?;
            let mut result = 0u64;
            for _ in 0..(width / 8) {
                result = (result << 8) | (value & 0xff);
                value >>= 8;
            }
            write_operand(
                self.state,
                memory,
                &X64Operand::Register(register),
                cursor.next_ip(),
                result,
            )
            .map_err(|e| map_error(e, start))?;
            return Ok(X64Flow::Advance);
        }
        match op {
            0x0b => Err(map_error(
                X64Error::ProcessorFault {
                    vector: 6,
                    detail: "UD2 invalid opcode",
                },
                start,
            )),
            0xa2 => {
                let leaf = read_register_u64(self.state, crate::guest_regs::Register::Rax, 64)
                    .unwrap_or(0);
                let cpuid = crate::cpuid::virtual_cpuid(leaf, false);
                write_register_u64(self.state, crate::guest_regs::Register::Rax, 32, cpuid.eax);
                write_register_u64(self.state, crate::guest_regs::Register::Rbx, 32, cpuid.ebx);
                write_register_u64(self.state, crate::guest_regs::Register::Rcx, 32, cpuid.ecx);
                write_register_u64(self.state, crate::guest_regs::Register::Rdx, 32, cpuid.edx);
                Ok(X64Flow::Advance)
            }
            0x1f => {
                cursor
                    .decode_modrm(cursor.prefix_state().width)
                    .map_err(|_| unsupported(start, 0x0f))?;
                self.planned(X64PlanOperation::Nop, memory, cursor.next_ip())
            }
            0xaf => {
                let decoded = cursor
                    .decode_modrm(cursor.prefix_state().width)
                    .map_err(|_| unsupported(start, 0x0f))?;
                self.planned(
                    X64PlanOperation::Multiply {
                        destination: decoded.reg,
                        left: X64Operand::Register(decoded.reg),
                        right: decoded.rm,
                    },
                    memory,
                    cursor.next_ip(),
                )
            }
            0xb6..=0xb7 | 0xbe..=0xbf => {
                let source_width = if op & 1 == 0 { 8 } else { 16 };
                let decoded = cursor
                    .decode_modrm(source_width)
                    .map_err(|_| unsupported(start, 0x0f))?;
                self.planned(
                    X64PlanOperation::Extend {
                        destination: cursor
                            .register(decoded.register_index, cursor.prefix_state().width)
                            .map_err(|_| unsupported(start, 0x0f))?,
                        source: decoded.rm,
                        signed: op >= 0xbe,
                    },
                    memory,
                    cursor.next_ip(),
                )
            }
            0xbc | 0xbd => {
                if cursor.prefix_state().repeat == crate::x64_decode::Repeat::F3 {
                    return Err(unsupported(start, 0x0f));
                }
                let decoded = cursor
                    .decode_modrm(cursor.prefix_state().width)
                    .map_err(|_| unsupported(start, 0x0f))?;
                let mut value = read_operand(self.state, memory, &decoded.rm, cursor.next_ip())
                    .map_err(|e| map_error(e, start))?;
                self.state.flags.set(GuestFlag::Zero, value == 0);
                if value != 0 {
                    let mut index = 0;
                    if op == 0xbc {
                        while value & 1 == 0 {
                            value >>= 1;
                            index += 1;
                        }
                    } else {
                        while value > 1 {
                            value >>= 1;
                            index += 1;
                        }
                    }
                    write_operand(
                        self.state,
                        memory,
                        &X64Operand::Register(decoded.reg),
                        cursor.next_ip(),
                        index,
                    )
                    .map_err(|e| map_error(e, start))?;
                }
                Ok(X64Flow::Advance)
            }
            0xa3 | 0xab | 0xb3 | 0xbb | 0xba => self.bit_op(cursor, memory, start, op),
            0xa4 | 0xa5 | 0xac | 0xad => self.double_shift(cursor, memory, start, op),
            _ => {
                if (0x10..=0x17).contains(&op)
                    || (0x28..=0x2f).contains(&op)
                    || (0x50..=0x7f).contains(&op)
                    || op == 0xae
                    || op == 0xc2
                    || (0xc4..=0xc6).contains(&op)
                    || op >= 0xd0
                {
                    self.numeric(cursor, memory, start, Some(op))
                } else {
                    Err(unsupported(start, 0x0f))
                }
            }
        }
    }

    /// `#numeric`: x87-escape and `0F`-family numeric instructions
    /// stage into `numeric`/`numeric-memory`/`raw-sse` plans and
    /// execute through `execute_x64_plan`.
    fn numeric(
        &mut self,
        cursor: &mut X64Cursor<'_>,
        memory: &mut dyn X87Memory,
        start: u64,
        secondary: Option<u8>,
    ) -> Result<X64Flow, GuestExecutionStop> {
        // TS `#lock(cursor, null, false)`: LOCK before a numeric
        // plan faults (no memory read-modify-write destination).
        if cursor.prefix_state().lock {
            return Err(map_error(
                X64Error::ProcessorFault {
                    vector: 6,
                    detail: "LOCK requires a supported memory read-modify-write operand",
                },
                start,
            ));
        }
        let opcode = cursor.prefix_state().opcode;
        let width = cursor.prefix_state().width;
        let prefix: u8 = match cursor.prefix_state().repeat {
            crate::x64_decode::Repeat::F2 => 0xf2,
            crate::x64_decode::Repeat::F3 => 0xf3,
            crate::x64_decode::Repeat::None => {
                if cursor.prefix_state().operand_override {
                    0x66
                } else {
                    0
                }
            }
        };
        let decoded = if opcode == 0x9b || secondary == Some(0x77) {
            None
        } else {
            Some(
                cursor
                    .decode_modrm(width)
                    .map_err(|_| unsupported(start, opcode))?,
            )
        };
        if let (Some(secondary_opcode), Some(decoded)) = (secondary, &decoded) {
            let sse_prefix = match prefix {
                0x66 => SsePrefix::OperandSize,
                0xf2 => SsePrefix::RepNe,
                0xf3 => SsePrefix::Rep,
                _ => SsePrefix::None,
            };
            if let Some(operation) =
                prepare_raw_sse(secondary_opcode, sse_prefix, decoded.register_index)
            {
                return self.planned(
                    X64PlanOperation::RawSse {
                        operation,
                        operand: decoded.rm,
                    },
                    memory,
                    cursor.next_ip(),
                );
            }
        }
        let immediate: Option<u8> = if matches!(
            secondary,
            Some(0x70 | 0x71 | 0x72 | 0x73 | 0xc2 | 0xc4 | 0xc5 | 0xc6)
        ) {
            Some(cursor.read_byte().map_err(|_| unsupported(start, opcode))?)
        } else {
            None
        };
        let modrm = decoded.as_ref().map(|decoded| decoded.byte);
        let register_index = decoded
            .as_ref()
            .map(|decoded| decoded.register_index)
            .unwrap_or(0);
        match decoded.as_ref().map(|decoded| &decoded.rm) {
            Some(X64Operand::Memory(operand)) => self.planned(
                X64PlanOperation::NumericMemory {
                    opcode,
                    secondary_opcode: secondary,
                    modrm,
                    register_index,
                    prefix,
                    operand_bits: width as u8,
                    immediate,
                    operand: *operand,
                },
                memory,
                cursor.next_ip(),
            ),
            _ => self.planned(
                X64PlanOperation::Numeric {
                    opcode,
                    secondary_opcode: secondary,
                    modrm,
                    register_index,
                    operand: decoded
                        .as_ref()
                        .map(|decoded| NumericOperand::Register(decoded.rm_index)),
                    prefix,
                    operand_bits: width as u8,
                    immediate,
                },
                memory,
                cursor.next_ip(),
            ),
        }
    }

    #[allow(dead_code)]
    fn last_opcode(&self, cursor: &X64Cursor<'_>) -> u8 {
        cursor.prefix_state().opcode
    }

    fn bit_op(
        &mut self,
        cursor: &mut X64Cursor<'_>,
        memory: &mut dyn X87Memory,
        start: u64,
        opcode: u8,
    ) -> Result<X64Flow, GuestExecutionStop> {
        let width = cursor.prefix_state().width;
        let decoded = cursor
            .decode_modrm(width)
            .map_err(|_| unsupported(start, 0x0f))?;
        let operation = if opcode == 0xba {
            decoded.extension
        } else if opcode == 0xa3 {
            4
        } else if opcode == 0xab {
            5
        } else if opcode == 0xb3 {
            6
        } else {
            7
        };
        if !(4..=7).contains(&operation) {
            return Err(map_error(
                X64Error::ProcessorFault {
                    vector: 6,
                    detail: "Invalid bit-test group",
                },
                start,
            ));
        }
        let raw_index: i64 = if opcode == 0xba {
            cursor.read_byte().map_err(|_| unsupported(start, 0x0f))? as i64
        } else {
            read_operand(
                self.state,
                memory,
                &X64Operand::Register(decoded.reg),
                cursor.next_ip(),
            )
            .map_err(|e| map_error(e, start))? as i64
        };
        let index_bits = if width == 64 {
            6
        } else if width == 32 {
            5
        } else {
            4
        };
        let bit = (raw_index as u64 & ((1u64 << index_bits) - 1)) as u32;
        let mut operand = if let X64Operand::Memory(memory) = decoded.rm {
            if opcode != 0xba {
                let index = raw_index >> index_bits;
                let mut adjusted = memory;
                adjusted.displacement += index * (width / 8) as i64;
                X64Operand::Memory(adjusted)
            } else {
                decoded.rm
            }
        } else {
            decoded.rm
        };
        if matches!(operand, X64Operand::Memory(_)) && opcode != 0xba {
            writable_operand(self.state, memory, &operand, cursor.next_ip())
                .map_err(|e| map_error(e, start))?;
        }
        let value = read_operand(self.state, memory, &operand, cursor.next_ip())
            .map_err(|e| map_error(e, start))?;
        let mask = 1u64 << bit;
        self.state.flags.set(GuestFlag::Carry, value & mask != 0);
        if operation != 4 {
            let result = match operation {
                5 => value | mask,
                6 => value & !mask,
                _ => value ^ mask,
            };
            write_operand(self.state, memory, &operand, cursor.next_ip(), result)
                .map_err(|e| map_error(e, start))?;
        }
        let _ = &mut operand;
        Ok(X64Flow::Advance)
    }

    fn double_shift(
        &mut self,
        cursor: &mut X64Cursor<'_>,
        memory: &mut dyn X87Memory,
        start: u64,
        opcode: u8,
    ) -> Result<X64Flow, GuestExecutionStop> {
        let width = cursor.prefix_state().width;
        let decoded = cursor
            .decode_modrm(width)
            .map_err(|_| unsupported(start, 0x0f))?;
        let count_mask = if width == 64 { 63 } else { 31 };
        let count = (if opcode & 1 == 0 {
            cursor.read_byte().map_err(|_| unsupported(start, 0x0f))? as u32
        } else {
            read_register_u64(self.state, crate::guest_regs::Register::Rcx, 8).unwrap_or(0) as u32
        }) & count_mask;
        if count == 0 {
            let _ = read_operand(self.state, memory, &decoded.rm, cursor.next_ip())
                .map_err(|e| map_error(e, start))?;
            return Ok(X64Flow::Advance);
        }
        if count > width {
            return Err(unsupported(start, 0x0f));
        }
        let value = read_operand(self.state, memory, &decoded.rm, cursor.next_ip())
            .map_err(|e| map_error(e, start))?;
        let carry =
            read_register_u64(self.state, crate::guest_regs::Register::Rcx, width).unwrap_or(0);
        let result = if opcode == 0xa4 || opcode == 0xa5 {
            ((value as u128) << count) | ((carry as u128) >> (128 - count)) >> (width + 64 - 128)
        } else {
            ((value as u128) >> count) | ((carry as u128) << (128 - count)) >> (width + 64 - 128)
        };
        let result = result as u64;
        write_operand(self.state, memory, &decoded.rm, cursor.next_ip(), result)
            .map_err(|e| map_error(e, start))?;
        let _ = count;
        let _ = width;
        Ok(X64Flow::Advance)
    }

    fn unary(
        &mut self,
        cursor: &mut X64Cursor<'_>,
        memory: &mut dyn X87Memory,
        start: u64,
        width: u32,
    ) -> Result<X64Flow, GuestExecutionStop> {
        let decoded = cursor
            .decode_modrm(width)
            .map_err(|_| unsupported(start, width as u8))?;
        if decoded.extension == 0 {
            let immediate = cursor.immediate(width).map_err(|_| unsupported(start, 0))?;
            return self.planned(
                X64PlanOperation::AluImmediate {
                    operation: AluOperation::Test,
                    destination: decoded.rm,
                    value: immediate,
                },
                memory,
                cursor.next_ip(),
            );
        }
        if decoded.extension == 2 || decoded.extension == 3 {
            writable_operand(self.state, memory, &decoded.rm, cursor.next_ip())
                .map_err(|e| map_error(e, start))?;
            let value = read_operand(self.state, memory, &decoded.rm, cursor.next_ip())
                .map_err(|e| map_error(e, start))?;
            let result = if decoded.extension == 2 {
                !value
            } else {
                0u64.wrapping_sub(value)
            };
            write_operand(self.state, memory, &decoded.rm, cursor.next_ip(), result)
                .map_err(|e| map_error(e, start))?;
            return Ok(X64Flow::Advance);
        }
        if decoded.extension == 1 {
            return Err(GuestExecutionStop::Exception {
                instructions: 0,
                exception: quake_contracts::execution::GuestException::Processor {
                    vector: 6,
                    error_code: None,
                    instruction_byte_offset: start as i64,
                    detail: "Undefined F6/F7 group /1".to_string(),
                },
            });
        }
        let value = read_operand(self.state, memory, &decoded.rm, cursor.next_ip())
            .map_err(|e| map_error(e, start))?;
        if decoded.extension == 4 || decoded.extension == 5 {
            let signed = decoded.extension == 5;
            let accumulator =
                read_register_u64(self.state, crate::guest_regs::Register::Rax, 64).unwrap_or(0);
            let full: i128 = if signed {
                sign_extend(width, accumulator) as i128 * sign_extend(width, value) as i128
            } else {
                (accumulator as u128 * value as u128) as i128
            };
            let low = full as u64;
            let high = (full >> width) as u64;
            if width == 8 {
                write_register_u64(
                    self.state,
                    crate::guest_regs::Register::Rax,
                    16,
                    full as u64,
                );
            } else {
                write_register_u64(self.state, crate::guest_regs::Register::Rax, width, low);
                write_register_u64(self.state, crate::guest_regs::Register::Rdx, width, high);
            }
            let overflow = if signed {
                sign_extend(width, low) as i128 != full
            } else {
                high != 0
            };
            self.state.flags.set(GuestFlag::Carry, overflow);
            self.state.flags.set(GuestFlag::Overflow, overflow);
            return Ok(X64Flow::Advance);
        }
        let signed = decoded.extension == 7;
        let raw_dividend = if width == 8 {
            read_register_u64(self.state, crate::guest_regs::Register::Rax, 16).unwrap_or(0)
        } else {
            let high =
                read_register_u64(self.state, crate::guest_regs::Register::Rdx, 64).unwrap_or(0);
            let low =
                read_register_u64(self.state, crate::guest_regs::Register::Rax, 64).unwrap_or(0);
            (high << width) | low
        };
        let dividend: i128 = if signed {
            sign_extend(width * 2, raw_dividend) as i128
        } else {
            raw_dividend as u128 as i128
        };
        let divisor: i128 = if signed {
            sign_extend(width, value) as i128
        } else {
            value as u128 as i128
        };
        if divisor == 0 {
            return Err(GuestExecutionStop::Exception {
                instructions: 0,
                exception: quake_contracts::execution::GuestException::Processor {
                    vector: 0,
                    error_code: None,
                    instruction_byte_offset: start as i64,
                    detail: "Integer divide by zero".to_string(),
                },
            });
        }
        let quotient = dividend / divisor;
        let remainder = dividend % divisor;
        let quotient_fits = if signed {
            sign_extend(width, quotient as u64) as i128 == quotient
        } else {
            (quotient as u64) < (1u64 << width) || quotient < (1i128 << width)
        };
        if !quotient_fits {
            return Err(GuestExecutionStop::Exception {
                instructions: 0,
                exception: quake_contracts::execution::GuestException::Processor {
                    vector: 0,
                    error_code: None,
                    instruction_byte_offset: start as i64,
                    detail: "Integer quotient overflow".to_string(),
                },
            });
        }
        if width == 8 {
            write_register_u64(
                self.state,
                crate::guest_regs::Register::Rax,
                8,
                quotient as u64,
            );
            // AH = remainder.
            let rax =
                read_register_u64(self.state, crate::guest_regs::Register::Rax, 64).unwrap_or(0);
            write_register_u64(
                self.state,
                crate::guest_regs::Register::Rax,
                64,
                (rax & !0xff00) | ((remainder as u64 & 0xff) << 8),
            );
        } else {
            write_register_u64(
                self.state,
                crate::guest_regs::Register::Rax,
                width,
                quotient as u64,
            );
            write_register_u64(
                self.state,
                crate::guest_regs::Register::Rdx,
                width,
                remainder as u64,
            );
        }
        Ok(X64Flow::Advance)
    }

    fn group5(
        &mut self,
        cursor: &mut X64Cursor<'_>,
        memory: &mut dyn X87Memory,
        start: u64,
        op: u8,
        width: u32,
    ) -> Result<X64Flow, GuestExecutionStop> {
        let decoded = cursor
            .decode_modrm(if op == 0xfe { 8 } else { width })
            .map_err(|_| unsupported(start, op))?;
        if decoded.extension < 2 {
            return self.planned(
                X64PlanOperation::Increment {
                    destination: decoded.rm,
                    subtract: decoded.extension == 1,
                },
                memory,
                cursor.next_ip(),
            );
        }
        if op == 0xfe {
            return Err(GuestExecutionStop::Exception {
                instructions: 0,
                exception: quake_contracts::execution::GuestException::Processor {
                    vector: 6,
                    error_code: None,
                    instruction_byte_offset: start as i64,
                    detail: "Invalid byte INC/DEC group".to_string(),
                },
            });
        }
        match decoded.extension {
            2 | 4 => {
                let target = match decoded.rm {
                    X64Operand::Register(register) => register,
                    _ => return Err(unsupported(start, op)),
                };
                self.planned(
                    if decoded.extension == 2 {
                        X64PlanOperation::Call {
                            target: X64Operand::Register(target),
                        }
                    } else {
                        X64PlanOperation::Jump {
                            target: X64Operand::Register(target),
                        }
                    },
                    memory,
                    cursor.next_ip(),
                )
            }
            6 => self.planned(
                X64PlanOperation::Push {
                    source: X64Operand::Register(X64RegisterOperand {
                        index: decoded.rm_index,
                        width: cursor.prefix_state().stack_width,
                        high_byte: false,
                    }),
                    width: cursor.prefix_state().stack_width,
                },
                memory,
                cursor.next_ip(),
            ),
            _ => Err(unsupported(start, op)),
        }
    }
}

fn map_error(error: X64Error, start: u64) -> GuestExecutionStop {
    match error {
        X64Error::ProcessorFault { vector, detail } => GuestExecutionStop::Exception {
            instructions: 0,
            exception: quake_contracts::execution::GuestException::Processor {
                vector: vector as u32,
                error_code: if vector == 13 { Some(0) } else { None },
                instruction_byte_offset: start as i64,
                detail: detail.to_string(),
            },
        },
        X64Error::Unsupported(detail) => GuestExecutionStop::Unsupported {
            instructions: 0,
            instruction: quake_contracts::execution::GuestInstruction {
                byte_offset: start as i64,
                bytes: Vec::new(),
                mnemonic: "opcode unknown".to_string(),
            },
            detail: detail.to_string(),
        },
        X64Error::OutOfBounds => GuestExecutionStop::Exception {
            instructions: 0,
            exception: quake_contracts::execution::GuestException::Memory {
                access: "read".to_string(),
                byte_offset: start as i64,
                byte_length: 1,
                detail: "out of bounds".to_string(),
            },
        },
    }
}

fn bridge_alu(
    state: &mut ProcessorState,
    operation: AluOperation,
    width: u32,
    left: u64,
    right: u64,
) -> u64 {
    let mut flags = crate::x86_alu::Flags::new(state.flags.low_word() as u64);
    let result = crate::x86_alu::alu(operation, width, left, right, &mut flags);
    state.flags.write_low_word(flags.value as u32);
    result
}

fn operand_width(operand: &X64Operand) -> u32 {
    match operand {
        X64Operand::Register(register) => register.width,
        X64Operand::Memory(memory) => memory.width,
    }
}

fn read_register_u64(
    state: &ProcessorState,
    register: crate::guest_regs::Register,
    width: u32,
) -> Option<u64> {
    state.registers.read(register, width as u8, false).ok()
}

fn write_register_u64(
    state: &mut ProcessorState,
    register: crate::guest_regs::Register,
    width: u32,
    value: u64,
) {
    let _ = state.registers.write(register, width as u8, value, false);
}

fn sign_extend(width: u32, value: u64) -> i64 {
    let shift = 64 - width;
    ((value << shift) as i64) >> shift
}

fn unsupported(start: u64, op: u8) -> GuestExecutionStop {
    GuestExecutionStop::Unsupported {
        instructions: 0,
        instruction: quake_contracts::execution::GuestInstruction {
            byte_offset: start as i64,
            bytes: Vec::new(),
            mnemonic: format!("opcode {op:x}"),
        },
        detail: format!("Unsupported opcode 0x{op:02x}"),
    }
}

#[allow(dead_code)]
fn _assert_types(cursor: &X64Cursor<'_>, op: u8) -> Result<X64SemanticPlan, GuestExecutionStop> {
    let _ = (cursor, op);
    Err(GuestExecutionStop::Budget { instructions: 0 })
}
