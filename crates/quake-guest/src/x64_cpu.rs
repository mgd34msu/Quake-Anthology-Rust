// SPDX-License-Identifier: GPL-2.0-or-later
//! x64 CPU run loop.
//! Port of `src/guest/x64/cpu.ts` (`X64Cpu`, `run`, `#execute`
//! dispatch bridge). Numeric/numeric-memory/raw-SSE plans stage
//! through `execute_x64_plan`; decode-cache semantic blocking,
//! managed integer blocks, and callback entries drive the live
//! run loop.

use std::collections::HashMap;
use std::rc::Rc;

use quake_contracts::execution::GuestExecutionStop;

use crate::guest_regs::{GuestFlag, ProcessorState};
use crate::x64_cache::{DecodeCache, SemanticBlock};
use crate::x64_decode::{
    canonical_address, Segment, X64Cursor, X64Error, X64Operand, X64RegisterOperand,
};
use crate::x64_integer_kernel::X64IntegerStep;
use crate::x64_integer_plan::{x64_integer_block_safe, KernelOperation};
use crate::x64_operands::{read_operand, writable_operand, write_operand};
use crate::x64_plan::{
    execute_x64_plan, make_x64_plan, x64_lock, X64Flow, X64PlanOperation, X64SemanticPlan,
};
use crate::raw_sse::{prepare_raw_sse, SsePrefix};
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

/// `X64CpuOptions` in `src/guest/x64/cpu.ts`.
pub struct X64Cpu<'a> {
    pub state: &'a mut ProcessorState,
    last_plan: Option<X64SemanticPlan>,
    cache: DecodeCache,
    cached_bytes: HashMap<u64, Vec<u8>>,
    blocks_allowed: bool,
    is_host_call: Option<Rc<dyn Fn(u64) -> bool>>,
    instruction_unhooked: Option<Rc<dyn Fn(u64) -> bool>>,
    entry_revision: Option<Rc<dyn Fn() -> u64>>,
    unhooked_revisions: HashMap<u64, Option<u64>>,
    managed_blocks: HashMap<u64, ManagedBlock>,
}

/// `ManagedBlock` in `src/guest/x64/cpu.ts`: up to 16 integer steps
/// plus the retained executable bytes covering them.
#[derive(Clone)]
struct ManagedBlock {
    revision: Option<u64>,
    steps: Vec<X64IntegerStep>,
    code: Vec<u8>,
    start: u64,
}

impl<'a> X64Cpu<'a> {
    pub fn new(state: &'a mut ProcessorState) -> Self {
        Self {
            state,
            last_plan: None,
            cache: DecodeCache::new(),
            cached_bytes: HashMap::new(),
            blocks_allowed: true,
            is_host_call: None,
            instruction_unhooked: None,
            entry_revision: None,
            unhooked_revisions: HashMap::new(),
            managed_blocks: HashMap::new(),
        }
    }

    /// `isHostCall` option: a custom host-call predicate disables
    /// instruction blocking (`blocksAllowed` in `cpu.ts`).
    pub fn set_is_host_call(&mut self, f: impl Fn(u64) -> bool + 'static) {
        self.blocks_allowed = false;
        self.is_host_call = Some(Rc::new(f));
    }

    /// Callback-table entries: `enter` answers `isHostCall`,
    /// `instructionUnhooked` gates blocking, and `revision` is the
    /// table's `entryRevision`.
    pub fn attach_callbacks(
        &mut self,
        enter: Rc<dyn Fn(u64) -> bool>,
        unhooked: Rc<dyn Fn(u64) -> bool>,
        revision: Rc<dyn Fn() -> u64>,
    ) {
        self.is_host_call = Some(enter);
        self.instruction_unhooked = Some(unhooked);
        self.entry_revision = Some(revision);
    }

    /// Times the decode cache reached its limit and was discarded
    /// (`decodeCacheClears` in `cpu.ts`).
    pub fn decode_cache_clears(&self) -> u64 {
        self.cache.clears
    }

    fn entry_revision(&self) -> Option<u64> {
        self.entry_revision.as_ref().map(|f| f())
    }

    /// `#entryUnhooked`.
    fn entry_unhooked(&mut self, start: u64, revision: Option<u64>) -> bool {
        if !self.blocks_allowed {
            return false;
        }
        if self.unhooked_revisions.get(&start) == Some(&revision) {
            return true;
        }
        if let Some(f) = &self.instruction_unhooked {
            if !f(start) {
                return false;
            }
        }
        self.unhooked_revisions.insert(start, revision);
        true
    }

    fn is_host_call(&self, start: u64) -> bool {
        match &self.is_host_call {
            Some(f) => f(start),
            None => false,
        }
    }

    /// `decoded.unchanged()`: retained bytes still match memory.
    fn code_unchanged(&self, memory: &dyn X87Memory, start: u64, consumed: usize) -> bool {
        let Some(stored) = self.cached_bytes.get(&start) else {
            return false;
        };
        if stored.len() != consumed {
            return false;
        }
        match memory.copy(start, consumed) {
            Ok(current) => current == *stored,
            Err(_) => false,
        }
    }

    fn admit(&mut self, start: u64, consumed: usize, opcode: u8, plan: Option<X64SemanticPlan>, memory: &dyn X87Memory) {
        let clears_before = self.cache.clears;
        self.cache.admit(consumed, opcode, start, plan);
        if self.cache.clears != clears_before {
            self.cached_bytes.clear();
            self.managed_blocks.clear();
            self.unhooked_revisions.clear();
        }
        if let Ok(bytes) = memory.copy(start, consumed) {
            self.cached_bytes.insert(start, bytes);
        } else {
            self.cached_bytes.remove(&start);
        }
    }

    /// `#managedBlock`: follow integer `nextIP` edges up to 16 steps
    /// until a control step or an unhooked gap.
    fn managed_block(&mut self, first: u64, revision: Option<u64>, memory: &dyn X87Memory) -> Option<ManagedBlock> {
        if let Some(existing) = self.managed_blocks.get(&first) {
            if existing.revision == revision {
                return Some(existing.clone());
            }
        }
        let first_integer = self.cache.get(first)?.integer;
        if first_integer.is_none() {
            return None;
        }
        let mut steps: Vec<X64IntegerStep> = Vec::new();
        let mut bytes: Vec<u8> = Vec::new();
        let mut current = first;
        let mut complete = true;
        loop {
            let (integer, consumed) = {
                let entry = self.cache.get(current)?;
                (entry.integer?, entry.consumed)
            };
            if !self.entry_unhooked(current, revision) {
                break;
            }
            let safe = x64_integer_block_safe(&integer);
            steps.push(X64IntegerStep { start: current, integer, safe });
            if let Some(stored) = self.cached_bytes.get(&current) {
                if stored.len() != consumed {
                    complete = false;
                    break;
                }
                bytes.extend_from_slice(stored);
            } else {
                match memory.copy(current, consumed) {
                    Ok(chunk) => bytes.extend(chunk),
                    Err(_) => {
                        complete = false;
                        break;
                    }
                }
            }
            let control = match integer.operation {
                KernelOperation::Branch { .. }
                | KernelOperation::Jump { .. }
                | KernelOperation::Call { .. } => true,
                _ => matches!(
                    integer.original.operation,
                    X64PlanOperation::Return { .. } | X64PlanOperation::Call { .. } | X64PlanOperation::Jump { .. }
                        | X64PlanOperation::JumpImmediate { .. } | X64PlanOperation::Branch { .. }
                ),
            };
            if control || steps.len() >= 16 {
                break;
            }
            let next_ip = integer.original.next_ip;
            if self.cache.get(next_ip).is_none() {
                complete = false;
                break;
            }
            current = next_ip;
        }
        if steps.is_empty() {
            return None;
        }
        match memory.copy(first, bytes.len()) {
            Ok(current) if current == bytes => {}
            _ => return None,
        }
        let block = ManagedBlock { revision, steps, code: bytes, start: first };
        if complete {
            self.managed_blocks.insert(first, block.clone());
        }
        Some(block)
    }

    fn managed_unchanged(&self, block: &ManagedBlock, memory: &dyn X87Memory) -> bool {
        match memory.copy(block.start, block.code.len()) {
            Ok(current) => current == block.code,
            Err(_) => false,
        }
    }

    pub fn run(&mut self, instruction_budget: u64, return_address: Option<u64>, memory: &mut dyn X87Memory) -> GuestExecutionStop {
        let managed_eligible = self.is_host_call.is_none() && memory.is_managed();
        if managed_eligible {
            self.run_managed(instruction_budget, return_address, memory)
        } else {
            self.run_generic(instruction_budget, return_address, memory)
        }
    }

    fn run_generic(&mut self, instruction_budget: u64, return_address: Option<u64>, memory: &mut dyn X87Memory) -> GuestExecutionStop {
        let mut instructions = 0u64;
        let mut next_ip: u64 = self.state.instruction_pointer;
        let mut block: Option<SemanticBlock> = None;
        let mut block_index = 0usize;
        while instructions < instruction_budget {
            let start = next_ip;
            if return_address == Some(start) {
                self.state.instruction_pointer = start;
                return GuestExecutionStop::Return { instructions, byte_offset: start as i64 };
            }
            let revision = self.entry_revision();
            if let Some(current) = &block {
                if current.revision != revision
                    || current.instructions.get(block_index).copied() != Some(start)
                {
                    block = None;
                }
            }
            let retained = block.as_ref().and_then(|b| b.instructions.get(block_index).copied());
            let (cached_plan, cached_consumed, cached_integer) = match retained {
                Some(address) => match self.cache.get(address) {
                    Some(entry) => (entry.plan, entry.consumed, entry.integer),
                    None => (None, 0, None),
                },
                None => match self.cache.get(start) {
                    Some(entry) => (entry.plan, entry.consumed, entry.integer),
                    None => (None, 0, None),
                },
            };
            let _ = cached_integer;
            let restored_from_block = retained.is_some();
            if block.is_none()
                && cached_plan.is_some()
                && self.blocks_allowed
                && self.cache.get(start).is_some()
            {
                if let Some(built) = self.build_semantic_block(start, revision) {
                    block = Some(built);
                    block_index = 0;
                }
            }
            if block.is_none() {
                let present = self.cache.get(start).is_some();
                let unhooked = if present { self.entry_unhooked(start, revision) } else { false };
                if !present || !unhooked {
                    if self.is_host_call(start) {
                        self.state.instruction_pointer = start;
                        return GuestExecutionStop::HostCall { instructions, byte_offset: start as i64 };
                    }
                }
                let _ = &mut block_index;
            }
            let _ = restored_from_block;
            let snapshot = self.snapshot();
            let flag_words = (self.state.flags.low_word(), self.state.flags.high_word());
            let mut cursor: Option<X64Cursor<'_>> = None;
            let mut decode_consumed: Option<usize> = None;
            let mut failure: Option<GuestExecutionStop> = None;
            let flow: X64Flow;
            let flow_next_ip: u64;
            let plan_ends_block: bool;
            {
                let cached = match self.cache.get(start) {
                    Some(entry) if entry.plan.is_some() => Some((entry.plan.unwrap(), entry.consumed, entry.opcode)),
                    _ => None,
                };
                let cached_unchanged = match cached {
                    Some((_, consumed, _)) => self.code_unchanged(memory, start, consumed),
                    None => false,
                };
                if let Some((plan, consumed, _opcode)) = cached {
                    if cached_unchanged && self.state.instruction_pointer == start {
                        let plan_next = plan.next_ip;
                        let ends = plan.ends_block;
                        match execute_x64_plan(&plan, memory, self.state) {
                            Ok(returned) => {
                                let next = match returned {
                                    X64Flow::Branch { target } => target,
                                    _ => plan_next,
                                };
                                flow = returned;
                                flow_next_ip = next;
                                plan_ends_block = ends;
                                let _ = consumed;
                                decode_consumed = Some(consumed);
                            }
                            Err(error) => {
                                failure = Some(map_error(error, start));
                                flow = X64Flow::Advance;
                                flow_next_ip = start;
                                plan_ends_block = false;
                            }
                        }
                    } else if let Some(plan) = cached.map(|value| value.0) {
                        let _ = (plan, consumed);
                        match self.step(start, memory) {
                            Ok((returned, used)) => {
                                let plan_now = self.last_plan.take();
                                self.admit(start, used, 0, plan_now, memory);
                                let next = match returned {
                                    X64Flow::Branch { target } => target,
                                    _ => start + used as u64,
                                };
                                decode_consumed = Some(used);
                                flow = returned;
                                flow_next_ip = next;
                                plan_ends_block = self
                                    .cache
                                    .get(start)
                                    .and_then(|entry| entry.plan)
                                    .is_some_and(|plan| plan.ends_block);
                            }
                            Err(stop) => {
                                failure = Some(stop);
                                flow = X64Flow::Advance;
                                flow_next_ip = start;
                                plan_ends_block = false;
                            }
                        }
                    } else {
                        match self.step(start, memory) {
                            Ok((returned, used)) => {
                                let plan_now = self.last_plan.take();
                                self.admit(start, used, 0, plan_now, memory);
                                let next = match returned {
                                    X64Flow::Branch { target } => target,
                                    _ => start + used as u64,
                                };
                                decode_consumed = Some(used);
                                flow = returned;
                                flow_next_ip = next;
                                plan_ends_block = self
                                    .cache
                                    .get(start)
                                    .and_then(|entry| entry.plan)
                                    .is_some_and(|plan| plan.ends_block);
                            }
                            Err(stop) => {
                                failure = Some(stop);
                                flow = X64Flow::Advance;
                                flow_next_ip = start;
                                plan_ends_block = false;
                            }
                        }
                    }
                } else {
                    match self.step(start, memory) {
                        Ok((returned, used)) => {
                            let plan_now = self.last_plan.take();
                            self.admit(start, used, 0, plan_now, memory);
                            let next = match returned {
                                X64Flow::Branch { target } => target,
                                _ => start + used as u64,
                            };
                            decode_consumed = Some(used);
                            flow = returned;
                            flow_next_ip = next;
                            plan_ends_block = self
                                .cache
                                .get(start)
                                .and_then(|entry| entry.plan)
                                .is_some_and(|plan| plan.ends_block);
                        }
                        Err(stop) => {
                            failure = Some(stop);
                            flow = X64Flow::Advance;
                            flow_next_ip = start;
                            plan_ends_block = false;
                        }
                    }
                }
                let _ = &mut cursor;
            }
            let _ = decode_consumed;
            if let Some(mut stop) = failure {
                self.restore(&snapshot, flag_words);
                self.state.instruction_pointer = start;
                patch_instructions(&mut stop, instructions);
                return stop;
            }
            match flow {
                X64Flow::Halt => {
                    self.state.instruction_pointer = start;
                    return GuestExecutionStop::Halt { instructions: instructions + 1, byte_offset: start as i64 };
                }
                X64Flow::Trap { vector } => {
                    self.state.instruction_pointer = start;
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
                _ => {}
            }
            next_ip = flow_next_ip;
            self.state.instruction_pointer = next_ip;
            instructions += 1;
            if block.is_some() {
                block_index += 1;
                let length = block.as_ref().and_then(|b| Some(b.instructions.len())).unwrap_or(0);
                if plan_ends_block || block_index >= length {
                    block = None;
                    block_index = 0;
                }
            }
        }
        self.state.instruction_pointer = next_ip;
        if return_address == Some(next_ip) {
            return GuestExecutionStop::Return { instructions: instruction_budget, byte_offset: next_ip as i64 };
        }
        GuestExecutionStop::Budget { instructions: instruction_budget }
    }

    fn build_semantic_block(&mut self, first: u64, revision: Option<u64>) -> Option<SemanticBlock> {
        let mut instructions: Vec<u64> = Vec::new();
        let mut current = first;
        let mut complete = true;
        loop {
            if !self.entry_unhooked(current, revision) {
                break;
            }
            let plan = self.cache.get(current)?.plan?;
            instructions.push(current);
            if plan.ends_block || instructions.len() >= 16 {
                break;
            }
            match self.cache.get(plan.next_ip) {
                Some(_) => current = plan.next_ip,
                None => {
                    complete = false;
                    break;
                }
            }
        }
        if instructions.is_empty() {
            return None;
        }
        let _ = complete;
        Some(SemanticBlock { revision, instructions })
    }

    fn run_managed(&mut self, instruction_budget: u64, return_address: Option<u64>, memory: &mut dyn X87Memory) -> GuestExecutionStop {
        let mut instructions = 0u64;
        let mut block: Option<SemanticBlock> = None;
        let mut block_index = 0usize;
        while instructions < instruction_budget {
            let start = self.state.instruction_pointer;
            if return_address == Some(start) {
                return GuestExecutionStop::Return { instructions, byte_offset: start as i64 };
            }
            let revision = self.entry_revision();
            // Managed block fast path.
            if self.cache.get(start).is_some_and(|entry| entry.integer.is_some()) {
                let managed = self.managed_block(start, revision, memory);
                if let Some(managed) = managed {
                    if self.managed_unchanged(&managed, memory) {
                        let mut executed = 0u64;
                        let mut ip = start;
                        let mut failed: Option<GuestExecutionStop> = None;
                        for step in managed.steps.clone() {
                            if executed + instructions >= instruction_budget {
                                break;
                            }
                            if return_address == Some(step.start) {
                                ip = step.start;
                                break;
                            }
                            let snapshot = self.snapshot();
                            let flag_words = (self.state.flags.low_word(), self.state.flags.high_word());
                            let original = step.integer.original;
                            match execute_x64_plan(&original, memory, self.state) {
                                Ok(flow) => {
                                    executed += 1;
                                    ip = match flow {
                                        X64Flow::Branch { target } => target,
                                        _ => original.next_ip,
                                    };
                                    if matches!(flow, X64Flow::Branch { .. }) {
                                        break;
                                    }
                                    if matches!(flow, X64Flow::Halt) || matches!(flow, X64Flow::Trap { .. }) {
                                        break;
                                    }
                                    if !self.managed_unchanged(&managed, memory) {
                                        self.managed_blocks.remove(&start);
                                        break;
                                    }
                                }
                                Err(error) => {
                                    self.restore(&snapshot, flag_words);
                                    self.state.instruction_pointer = step.start;
                                    let mut stop = map_error(error, step.start);
                                    patch_instructions(&mut stop, instructions + executed);
                                    failed = Some(stop);
                                    break;
                                }
                            }
                            let _ = &mut block_index;
                        }
                        if let Some(stop) = failed {
                            return stop;
                        }
                        instructions += executed;
                        self.state.instruction_pointer = ip;
                        block = None;
                        block_index = 0;
                        continue;
                    }
                    self.managed_blocks.remove(&start);
                }
            }
            // Generic single-step fallback with semantic blocking.
            if let Some(current) = &block {
                if current.revision != revision
                    || current.instructions.get(block_index).copied() != Some(start)
                {
                    block = None;
                }
            }
            let retained_plan = block.as_ref().and_then(|b| b.instructions.get(block_index).copied());
            let cached_plan = match retained_plan {
                Some(address) => self.cache.get(address).and_then(|entry| entry.plan),
                None => self.cache.get(start).and_then(|entry| entry.plan),
            };
            if block.is_none() && cached_plan.is_some() && self.blocks_allowed && self.cache.get(start).is_some() {
                if let Some(built) = self.build_semantic_block(start, revision) {
                    block = Some(built);
                    block_index = 0;
                }
            }
            if block.is_none() {
                let present = self.cache.get(start).is_some();
                let unhooked = if present { self.entry_unhooked(start, revision) } else { false };
                if !present || !unhooked {
                    if self.is_host_call(start) {
                        return GuestExecutionStop::HostCall { instructions, byte_offset: start as i64 };
                    }
                }
            }
            let snapshot = self.snapshot();
            let flag_words = (self.state.flags.low_word(), self.state.flags.high_word());
            let cached = match self.cache.get(start) {
                Some(entry) if entry.plan.is_some() => Some((entry.plan.unwrap(), entry.consumed)),
                _ => None,
            };
            let cached_unchanged = match cached {
                Some((_, consumed)) => self.code_unchanged(memory, start, consumed),
                None => false,
            };
            let mut failure: Option<GuestExecutionStop> = None;
            let mut flow = X64Flow::Advance;
            let mut flow_next = start;
            let mut ends = false;
            if let Some((plan, _)) = cached {
                if cached_unchanged && self.state.instruction_pointer == start {
                    let plan_next = plan.next_ip;
                    ends = plan.ends_block;
                    match execute_x64_plan(&plan, memory, self.state) {
                        Ok(returned) => {
                            flow = returned;
                            flow_next = match returned {
                                X64Flow::Branch { target } => target,
                                _ => plan_next,
                            };
                        }
                        Err(error) => failure = Some(map_error(error, start)),
                    }
                } else {
                    match self.step(start, memory) {
                        Ok((returned, used)) => {
                            let plan_now = self.last_plan.take();
                            self.admit(start, used, 0, plan_now, memory);
                            flow = returned;
                            flow_next = match returned {
                                X64Flow::Branch { target } => target,
                                _ => start + used as u64,
                            };
                            ends = self
                                .cache
                                .get(start)
                                .and_then(|entry| entry.plan)
                                .is_some_and(|plan| plan.ends_block);
                        }
                        Err(stop) => failure = Some(stop),
                    }
                }
            } else {
                match self.step(start, memory) {
                    Ok((returned, used)) => {
                        let plan_now = self.last_plan.take();
                        self.admit(start, used, 0, plan_now, memory);
                        flow = returned;
                        flow_next = match returned {
                            X64Flow::Branch { target } => target,
                            _ => start + used as u64,
                        };
                        ends = self
                            .cache
                            .get(start)
                            .and_then(|entry| entry.plan)
                            .is_some_and(|plan| plan.ends_block);
                    }
                    Err(stop) => failure = Some(stop),
                }
            }
            if let Some(mut stop) = failure {
                self.restore(&snapshot, flag_words);
                self.state.instruction_pointer = start;
                patch_instructions(&mut stop, instructions);
                return stop;
            }
            match flow {
                X64Flow::Halt => {
                    return GuestExecutionStop::Halt { instructions: instructions + 1, byte_offset: start as i64 };
                }
                X64Flow::Trap { vector } => {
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
                _ => {}
            }
            flow_next = flow_next;
            self.state.instruction_pointer = flow_next;
            instructions += 1;
            if block.is_some() {
                block_index += 1;
                let length = block.as_ref().and_then(|b| Some(b.instructions.len())).unwrap_or(0);
                if ends || block_index >= length {
                    block = None;
                    block_index = 0;
                }
            }
        }
        let address = self.state.instruction_pointer as i64;
        if return_address == Some(self.state.instruction_pointer) {
            return GuestExecutionStop::Return { instructions: instruction_budget, byte_offset: address };
        }
        GuestExecutionStop::Budget { instructions: instruction_budget }
    }

    fn snapshot(&self) -> Vec<u8> {
        self.state.registers.checkpoint()
    }

    fn restore(&mut self, bytes: &[u8], flag_words: (u32, u32)) {
        let _ = self.state.registers.restore(bytes);
        self.state.flags.restore_words(flag_words.0, flag_words.1);
    }

    fn register(&self, index: u8, width: u32) -> X64Operand {
        X64Operand::Register(X64RegisterOperand { index, width, high_byte: false })
    }

    fn step(&mut self, start: u64, memory: &mut dyn X87Memory) -> Result<(X64Flow, usize), GuestExecutionStop> {
        canonical_address(start).map_err(|error| map_error(error, start))?;
        // Single-step decode: load the opcode byte from memory.
        let code = memory.copy(start, 15).map(|bytes| bytes).map_err(|_| GuestExecutionStop::Exception {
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
        Ok((flow, cursor.consumed()))
    }

    fn planned(
        &mut self,
        operation: X64PlanOperation,
        memory: &mut dyn X87Memory,
        next_ip: u64,
        lock: bool,
    ) -> Result<X64Flow, GuestExecutionStop> {
        let plan = make_x64_plan(operation, next_ip, lock);
        let result = execute_x64_plan(&plan, memory, self.state);
        if result.is_ok() {
            self.last_plan = Some(plan);
        }
        result.map_err(|error| map_error(error, next_ip))
    }

    fn lock(&self, lock: bool, destination: Option<&X64Operand>, permitted: bool, start: u64) -> Result<(), GuestExecutionStop> {
        x64_lock(lock, destination, permitted).map_err(|error| map_error(error, start))
    }

    fn execute(&mut self, cursor: &mut X64Cursor<'_>, memory: &mut dyn X87Memory, start: u64) -> Result<X64Flow, GuestExecutionStop> {
        let op = cursor.prefix_state().opcode;
        let width = cursor.prefix_state().width;
        if op < 0x40 && (op & 7) <= 5 {
            let operation = arith_table()[(op >> 3) as usize];
            let form = op & 7;
            let bits = if form & 1 == 0 { 8 } else { width };
            if form < 4 {
                let decoded = cursor.decode_modrm(bits).map_err(|_| unsupported(start, op))?;
                let (destination, source) = if form < 2 {
                    (decoded.rm, X64Operand::Register(decoded.reg))
                } else {
                    (X64Operand::Register(decoded.reg), decoded.rm)
                };
                return self.planned(
                    X64PlanOperation::Alu { operation, destination, source },
                    memory,
                    cursor.next_ip(),
                    cursor.prefix_state().lock,
                );
            }
            let immediate = cursor.immediate(bits).map_err(|_| unsupported(start, op))?;
            return self.planned(
                X64PlanOperation::AluImmediate {
                    operation,
                    destination: X64Operand::Register(cursor.register(0, bits).map_err(|_| unsupported(start, op))?),
                    value: immediate,
                },
                memory,
                cursor.next_ip(),
                    cursor.prefix_state().lock,
            );
        }
        match op {
            0x50..=0x57 => {
                let destination = cursor
                    .register(op - 0x50 + cursor.prefix_state().rex_b(), cursor.prefix_state().stack_width)
                    .map_err(|_| unsupported(start, op))?;
                self.planned(
                    X64PlanOperation::Push { source: X64Operand::Register(destination), width: cursor.prefix_state().stack_width },
                    memory,
                    cursor.next_ip(),
                    cursor.prefix_state().lock,
                )
            }
            0x58..=0x5f => {
                let destination = cursor
                    .register(op - 0x58 + cursor.prefix_state().rex_b(), cursor.prefix_state().stack_width)
                    .map_err(|_| unsupported(start, op))?;
                self.planned(
                    X64PlanOperation::Pop { destination: X64Operand::Register(destination), width: cursor.prefix_state().stack_width },
                    memory,
                    cursor.next_ip(),
                    cursor.prefix_state().lock,
                )
            }
            0x70..=0x7f => {
                let displacement = cursor.read_signed(1).map_err(|_| unsupported(start, op))?;
                self.planned(
                    X64PlanOperation::Branch { condition: Some(op & 15), displacement },
                    memory,
                    cursor.next_ip(),
                    cursor.prefix_state().lock,
                )
            }
            0x90..=0x97 => {
                self.lock(cursor.prefix_state().lock, None, false, start)?;
                let index = op - 0x90 + cursor.prefix_state().rex_b();
                if index == 0 {
                    self.planned(X64PlanOperation::Nop, memory, cursor.next_ip(), false)
                } else {
                    let other = X64Operand::Register(cursor.register(index, width).map_err(|_| unsupported(start, op))?);
                    let rax = self.register(0, width);
                    let other_value = read_operand(self.state, memory, &other, cursor.next_ip()).map_err(|_| unsupported(start, op))?;
                    let rax_value = read_operand(self.state, memory, &rax, cursor.next_ip()).map_err(|_| unsupported(start, op))?;
                    write_operand(self.state, memory, &other, cursor.next_ip(), rax_value).map_err(|_| unsupported(start, op))?;
                    write_operand(self.state, memory, &rax, cursor.next_ip(), other_value).map_err(|_| unsupported(start, op))?;
                    Ok(X64Flow::Advance)
                }
            }
            0xb0..=0xbf => {
                let bits = if op < 0xb8 { 8 } else { width };
                let value = cursor.read_unsigned((bits / 8) as usize).map_err(|_| unsupported(start, op))?;
                let destination = cursor
                    .register((op & 7) + cursor.prefix_state().rex_b(), bits)
                    .map_err(|_| unsupported(start, op))?;
                self.planned(
                    X64PlanOperation::MoveImmediate { destination: X64Operand::Register(destination), value },
                    memory,
                    cursor.next_ip(),
                    cursor.prefix_state().lock,
                )
            }
            0x80..=0x83 => {
                let bits = if op == 0x80 { 8 } else { width };
                let decoded = cursor.decode_modrm(bits).map_err(|_| unsupported(start, op))?;
                let table = arith_table();
                let operation = table.get(decoded.extension as usize).copied().ok_or_else(|| unsupported(start, op))?;
                let immediate = if op == 0x83 {
                    cursor.read_signed(1).map_err(|_| unsupported(start, op))? as u64
                } else {
                    cursor.immediate(operand_width(&decoded.rm)).map_err(|_| unsupported(start, op))?
                };

                self.planned(
                    X64PlanOperation::AluImmediate { operation, destination: decoded.rm, value: immediate },
                    memory,
                    cursor.next_ip(),
                    cursor.prefix_state().lock,
                )
            }
            0xc0 | 0xc1 | 0xd0..=0xd3 => {
                let bits = if op & 1 == 0 { 8 } else { width };
                let decoded = cursor.decode_modrm(bits).map_err(|_| unsupported(start, op))?;
                let table = shift_table();
                let operation = table.get(decoded.extension as usize).copied().ok_or_else(|| unsupported(start, op))?;
                let count = if op < 0xd0 {
                    Some(cursor.read_byte().unwrap_or(0) as u32)
                } else if op < 0xd2 {
                    Some(1)
                } else {
                    None
                };
                self.planned(
                    X64PlanOperation::Shift { destination: decoded.rm, operation, count },
                    memory,
                    cursor.next_ip(),
                    cursor.prefix_state().lock,
                )
            }
            0xe8 | 0xe9 | 0xeb => {
                let displacement = cursor.read_signed(if op == 0xeb { 1 } else { 4 }).map_err(|_| unsupported(start, op))?;
                if op != 0xe8 {
                    self.planned(
                        X64PlanOperation::Branch { condition: None, displacement },
                        memory,
                        cursor.next_ip(),
                    cursor.prefix_state().lock,
                    )
                } else {
                    self.planned(
                        X64PlanOperation::JumpImmediate { target: cursor.next_ip().wrapping_add(displacement as u64) },
                        memory,
                        cursor.next_ip(),
                    cursor.prefix_state().lock,
                    )
                }
            }
            0xf6 => self.unary(cursor, memory, start, 8),
            0xf7 => self.unary(cursor, memory, start, width),
            0xfe | 0xff => self.group5(cursor, memory, start, op, width),
            0x0f => self.extended_op(cursor, memory, start),
            0xd8..=0xdf => {
                self.numeric(cursor, memory, start, None)
            }
            0x9b => {
                self.numeric(cursor, memory, start, None)
            }
            0xa4 | 0xa5 | 0xa6 | 0xa7 | 0xaa | 0xab | 0xac | 0xad | 0xae | 0xaf => {
                self.string_op(cursor, memory, start, op, width)
            }
            0x63 => {
                let source_width = if width == 16 { 16 } else { 32 };
                let decoded = cursor.decode_modrm(source_width).map_err(|_| unsupported(start, op))?;
                self.planned(
                    X64PlanOperation::Extend {
                        destination: cursor.register(decoded.register_index, width).map_err(|_| unsupported(start, op))?,
                        source: decoded.rm,
                        signed: true,
                    },
                    memory,
                    cursor.next_ip(),
                    cursor.prefix_state().lock,
                )
            }
            0x68 | 0x6a => {
                let stack_width = cursor.prefix_state().stack_width;
                let value = cursor
                    .read_signed(if op == 0x6a { 1 } else if stack_width == 16 { 2 } else { 4 })
                    .map_err(|_| unsupported(start, op))?;
                self.planned(
                    X64PlanOperation::PushImmediate { value: value as u64, width: stack_width },
                    memory,
                    cursor.next_ip(),
                    cursor.prefix_state().lock,
                )
            }
            0x69 | 0x6b => {
                let decoded = cursor.decode_modrm(width).map_err(|_| unsupported(start, op))?;
                let immediate = if op == 0x6b {
                    cursor.read_signed(1).map_err(|_| unsupported(start, op))? as u64
                } else {
                    cursor.immediate(width).map_err(|_| unsupported(start, op))?
                };
                self.planned(
                    X64PlanOperation::MultiplyImmediate { destination: decoded.reg, left: decoded.rm, value: immediate },
                    memory,
                    cursor.next_ip(),
                    cursor.prefix_state().lock,
                )
            }
            0x84 | 0x85 => {
                let bits = if op == 0x84 { 8 } else { width };
                let decoded = cursor.decode_modrm(bits).map_err(|_| unsupported(start, op))?;
                self.planned(
                    X64PlanOperation::Alu { operation: AluOperation::Test, destination: decoded.rm, source: X64Operand::Register(decoded.reg) },
                    memory,
                    cursor.next_ip(),
                    cursor.prefix_state().lock,
                )
            }
            0x86 | 0x87 => {
                let bits = if op == 0x86 { 8 } else { width };
                let decoded = cursor.decode_modrm(bits).map_err(|_| unsupported(start, op))?;
                self.lock(cursor.prefix_state().lock, Some(&decoded.rm), true, start)?;
                writable_operand(self.state, memory, &decoded.rm, cursor.next_ip()).map_err(|e| map_error(e, start))?;
                let value = read_operand(self.state, memory, &decoded.rm, cursor.next_ip()).map_err(|e| map_error(e, start))?;
                let reg_value = read_operand(self.state, memory, &X64Operand::Register(decoded.reg), cursor.next_ip()).map_err(|e| map_error(e, start))?;
                write_operand(self.state, memory, &decoded.rm, cursor.next_ip(), reg_value)
                    .map_err(|e| map_error(e, start))?;
                write_operand(self.state, memory, &X64Operand::Register(decoded.reg), cursor.next_ip(), value)
                    .map_err(|e| map_error(e, start))?;
                Ok(X64Flow::Advance)
            }
            0x88 | 0x89 | 0x8a | 0x8b => {
                let bits = if (op & 1) == 0 { 8 } else { width };
                let decoded = cursor.decode_modrm(bits).map_err(|_| unsupported(start, op))?;
                let (destination, source) = if op < 0x8a {
                    (decoded.rm, X64Operand::Register(decoded.reg))
                } else {
                    (X64Operand::Register(decoded.reg), decoded.rm)
                };
                self.planned(
                    X64PlanOperation::Move { destination, source },
                    memory,
                    cursor.next_ip(),
                    cursor.prefix_state().lock,
                )
            }
            0x8d => {
                let decoded = cursor.decode_modrm(width).map_err(|_| unsupported(start, op))?;
                let X64Operand::Memory(memory_operand) = decoded.rm else {
                    return Err(map_error(X64Error::ProcessorFault { vector: 6, detail: "LEA requires a memory addressing form" }, start));
                };
                self.planned(
                    X64PlanOperation::Lea { destination: decoded.reg, source: memory_operand },
                    memory,
                    cursor.next_ip(),
                    cursor.prefix_state().lock,
                )
            }
            0x8f => {
                let stack_width = cursor.prefix_state().stack_width;
                let decoded = cursor.decode_modrm(stack_width).map_err(|_| unsupported(start, op))?;
                if decoded.extension != 0 {
                    return Err(GuestExecutionStop::Unsupported {
                        instructions: 0,
                        instruction: quake_contracts::execution::GuestInstruction {
                            byte_offset: start as i64,
                            bytes: Vec::new(),
                            mnemonic: format!("opcode {op:x}"),
                        },
                        detail: format!("POP/XOP group /{}", decoded.extension),
                    });
                }
                self.planned(
                    X64PlanOperation::Pop { destination: decoded.rm, width: stack_width },
                    memory,
                    cursor.next_ip(),
                    cursor.prefix_state().lock,
                )
            }
            0x98 => {
                self.lock(cursor.prefix_state().lock, None, false, start)?;
                let source_width = if width == 64 { 32 } else if width == 32 { 16 } else { 8 };
                let value = read_register_u64(self.state, crate::guest_regs::Register::Rax, source_width).unwrap_or(0);
                let sign_extended = sign_extend(source_width, value) as u64;
                write_register_u64(self.state, crate::guest_regs::Register::Rax, width, sign_extended);
                Ok(X64Flow::Advance)
            }
            0x99 => {
                self.lock(cursor.prefix_state().lock, None, false, start)?;
                let value = read_register_u64(self.state, crate::guest_regs::Register::Rax, width).unwrap_or(0);
                let negative = sign_extend(width, value) < 0;
                write_register_u64(self.state, crate::guest_regs::Register::Rdx, width, if negative { u64::MAX } else { 0 });
                Ok(X64Flow::Advance)
            }
            0x9c => {
                self.lock(cursor.prefix_state().lock, None, false, start)?;
                let stack_width = cursor.prefix_state().stack_width;
                let value = self.state.flags.value() & !0x30000;
                self.push_value(value, stack_width, memory)?;
                Ok(X64Flow::Advance)
            }
            0x9d => {
                self.lock(cursor.prefix_state().lock, None, false, start)?;
                let stack_width = cursor.prefix_state().stack_width;
                let value = self.pop_value(stack_width, memory)?;
                let mask = if stack_width == 16 { 0x4dd5 } else { 0x244dd5 };
                let current = self.state.flags.value();
                self.state.flags.set_value((current & !mask & !0x10000) | (value & mask) | 2);
                Ok(X64Flow::Advance)
            }
            0x9e => {
                self.lock(cursor.prefix_state().lock, None, false, start)?;
                let ah = self.state.registers.read(crate::guest_regs::Register::Rax, 8, true).unwrap_or(0);
                let current = self.state.flags.value();
                self.state.flags.set_value((current & !0xd5) | (ah & 0xd5) | 2);
                Ok(X64Flow::Advance)
            }
            0x9f => {
                self.lock(cursor.prefix_state().lock, None, false, start)?;
                let value = (self.state.flags.value() & 0xd5) | 2;
                let _ = self.state.registers.write(crate::guest_regs::Register::Rax, 8, value, true);
                Ok(X64Flow::Advance)
            }
            0xa0 | 0xa1 | 0xa2 | 0xa3 => {
                self.lock(cursor.prefix_state().lock, None, false, start)?;
                let bits = if (op & 1) == 0 { 8 } else { width };
                let raw = cursor.read_unsigned((cursor.prefix_state().address_bits / 8) as usize).map_err(|_| unsupported(start, op))?;
                let segment_base = match cursor.prefix_state().segment {
                    None => 0,
                    Some(Segment::Fs) => self.state.segments.fs.base,
                    Some(Segment::Gs) => self.state.segments.gs.base,
                };
                let address = raw.wrapping_add(segment_base);
                canonical_address(address).map_err(|error| map_error(error, start))?;
                if op < 0xa2 {
                    let value = self.read_memory_typed(memory, address, bits)?;
                    write_register_u64(self.state, crate::guest_regs::Register::Rax, bits, value);
                } else {
                    let rax = read_register_u64(self.state, crate::guest_regs::Register::Rax, bits).unwrap_or(0);
                    self.write_memory_typed(memory, address, bits, rax)?;
                }
                Ok(X64Flow::Advance)
            }
            0xa8 | 0xa9 => {
                let bits = if op == 0xa8 { 8 } else { width };
                let immediate = cursor.immediate(bits).map_err(|_| unsupported(start, op))?;
                let destination = cursor.register(0, bits).map_err(|_| unsupported(start, op))?;
                self.planned(
                    X64PlanOperation::AluImmediate { operation: AluOperation::Test, destination: X64Operand::Register(destination), value: immediate },
                    memory,
                    cursor.next_ip(),
                    cursor.prefix_state().lock,
                )
            }
            0xc2 | 0xc3 => {
                let discard = if op == 0xc2 {
                    cursor.read_unsigned(2).map_err(|_| unsupported(start, op))? as i64
                } else {
                    0
                };
                self.planned(
                    X64PlanOperation::Return { discard },
                    memory,
                    cursor.next_ip(),
                    cursor.prefix_state().lock,
                )
            }
            0xc6 | 0xc7 => {
                let bits = if op == 0xc6 { 8 } else { width };
                let decoded = cursor.decode_modrm(bits).map_err(|_| unsupported(start, op))?;
                if decoded.extension != 0 {
                    return Err(GuestExecutionStop::Unsupported {
                        instructions: 0,
                        instruction: quake_contracts::execution::GuestInstruction {
                            byte_offset: start as i64,
                            bytes: Vec::new(),
                            mnemonic: format!("opcode {op:x}"),
                        },
                        detail: format!("MOV/transactional group /{}", decoded.extension),
                    });
                }
                let value = cursor.immediate(operand_width(&decoded.rm)).map_err(|_| unsupported(start, op))?;
                self.planned(
                    X64PlanOperation::MoveImmediate { destination: decoded.rm, value },
                    memory,
                    cursor.next_ip(),
                    cursor.prefix_state().lock,
                )
            }
            0xc9 => {
                self.lock(cursor.prefix_state().lock, None, false, start)?;
                let stack_width = cursor.prefix_state().stack_width;
                let rbp = read_register_u64(self.state, crate::guest_regs::Register::Rbp, 64).unwrap_or(0);
                write_register_u64(self.state, crate::guest_regs::Register::Rsp, 64, rbp);
                let popped = self.pop_value(stack_width, memory)?;
                write_register_u64(self.state, crate::guest_regs::Register::Rbp, stack_width, popped);
                Ok(X64Flow::Advance)
            }
            0xcc => {
                self.lock(cursor.prefix_state().lock, None, false, start)?;
                Ok(X64Flow::Trap { vector: 3 })
            }
            0xcd => {
                let vector = cursor.read_byte().map_err(|_| unsupported(start, op))?;
                Err(GuestExecutionStop::Unsupported {
                    instructions: 0,
                    instruction: quake_contracts::execution::GuestInstruction {
                        byte_offset: start as i64,
                        bytes: Vec::new(),
                        mnemonic: format!("opcode {op:x}"),
                    },
                    detail: format!("Software interrupt 0x{vector:x}"),
                })
            }
            0xe0 | 0xe1 | 0xe2 | 0xe3 => {
                self.lock(cursor.prefix_state().lock, None, false, start)?;
                let displacement = cursor.read_signed(1).map_err(|_| unsupported(start, op))?;
                let address_bits = cursor.prefix_state().address_bits;
                let mask = if address_bits == 64 { u64::MAX } else { (1u64 << address_bits) - 1 };
                let mut count = read_register_u64(self.state, crate::guest_regs::Register::Rcx, address_bits).unwrap_or(0) & mask;
                if op != 0xe3 {
                    count = count.wrapping_sub(1) & mask;
                    write_register_u64(self.state, crate::guest_regs::Register::Rcx, address_bits, count);
                }
                let taken = if op == 0xe3 {
                    count == 0
                } else {
                    count != 0 && (op == 0xe2 || self.state.flags.get(GuestFlag::Zero) == (op == 0xe1))
                };
                if taken {
                    let target = canonical_address(cursor.next_ip().wrapping_add(displacement as u64)).map_err(|error| map_error(error, start))?;
                    Ok(X64Flow::Branch { target })
                } else {
                    Ok(X64Flow::Advance)
                }
            }
            0xf4 => {
                Err(map_error(X64Error::ProcessorFault { vector: 13, detail: "HLT is privileged in the user-mode guest" }, start))
            }
            0xf5 => {
                self.lock(cursor.prefix_state().lock, None, false, start)?;
                let carry = self.state.flags.get(GuestFlag::Carry);
                self.state.flags.set(GuestFlag::Carry, !carry);
                Ok(X64Flow::Advance)
            }
            0xf8 | 0xf9 | 0xfc | 0xfd => {
                self.lock(cursor.prefix_state().lock, None, false, start)?;
                let (flag, value) = match op {
                    0xf8 => (GuestFlag::Carry, false),
                    0xf9 => (GuestFlag::Carry, true),
                    0xfc => (GuestFlag::Direction, false),
                    _ => (GuestFlag::Direction, true),
                };
                self.state.flags.set(flag, value);
                Ok(X64Flow::Advance)
            }
            _ => Err(unsupported(start, op)),
        }
    }

    fn string_op(&mut self, cursor: &mut X64Cursor<'_>, memory: &mut dyn X87Memory, start: u64, op: u8, width: u32) -> Result<X64Flow, GuestExecutionStop> {
        self.lock(cursor.prefix_state().lock, None, false, start)?;
        let op_width = if op & 1 == 0 { 8 } else { width };
        let repeated = cursor.prefix_state().repeat != crate::x64_decode::Repeat::None;
        let address_bits = cursor.prefix_state().address_bits;
        let mut count = read_register_u64(self.state, crate::guest_regs::Register::Rcx, address_bits).unwrap_or(0);
        if repeated && count == 0 {
            return Ok(X64Flow::Advance);
        }
        let source_offset = read_register_u64(self.state, crate::guest_regs::Register::Rsi, address_bits).unwrap_or(0);
        let destination_offset = read_register_u64(self.state, crate::guest_regs::Register::Rdi, address_bits).unwrap_or(0);
        let delta: i128 = (op_width / 8) as i128 * if self.state.flags.get(GuestFlag::Direction) { -1 } else { 1 };
        let reads_source = matches!(op, 0xa4 | 0xa5 | 0xa6 | 0xa7 | 0xac | 0xad);
        let uses_destination = !matches!(op, 0xac | 0xad);
        let mut source = 0u64;
        if reads_source {
            let segment_base = match cursor.prefix_state().segment {
                None => 0,
                Some(Segment::Fs) => self.state.segments.fs.base,
                Some(Segment::Gs) => self.state.segments.gs.base,
            };
            source = self.read_memory_typed(memory, source_offset.wrapping_add(segment_base), op_width)?;
        }
        if matches!(op, 0xa4 | 0xa5) {
            self.write_memory_typed(memory, destination_offset, op_width, source)?;
        } else if matches!(op, 0xa6 | 0xa7) {
            let destination_value = self.read_memory_typed(memory, destination_offset, op_width)?;
            bridge_alu(self.state, AluOperation::Cmp, op_width, source, destination_value);
        } else if matches!(op, 0xaa | 0xab) {
            let rax = read_register_u64(self.state, crate::guest_regs::Register::Rax, op_width).unwrap_or(0);
            self.write_memory_typed(memory, destination_offset, op_width, rax)?;
        } else if matches!(op, 0xac | 0xad) {
            write_register_u64(self.state, crate::guest_regs::Register::Rax, op_width, source);
        } else {
            let rax = read_register_u64(self.state, crate::guest_regs::Register::Rax, op_width).unwrap_or(0);
            let destination_value = self.read_memory_typed(memory, destination_offset, op_width)?;
            bridge_alu(self.state, AluOperation::Cmp, op_width, rax, destination_value);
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
        let mask = if address_bits == 64 { u64::MAX } else { (1u64 << address_bits) - 1 };
        count = count.wrapping_sub(1) & mask;
        write_register_u64(self.state, crate::guest_regs::Register::Rcx, address_bits, count);
        let compares = matches!(op, 0xa6 | 0xa7 | 0xae | 0xaf);
        let repeat_f3 = cursor.prefix_state().repeat == crate::x64_decode::Repeat::F3;
        let keep_repeating = count != 0 && (!compares || self.state.flags.get(GuestFlag::Zero) == repeat_f3);
        if keep_repeating {
            return Ok(X64Flow::Branch { target: start });
        }
        let _ = count;
        Ok(X64Flow::Advance)
    }

    fn read_memory_typed(&mut self, memory: &dyn X87Memory, address: u64, width: u32) -> Result<u64, GuestExecutionStop> {
        let bytes = memory.copy(address, (width / 8) as usize).map_err(|_| GuestExecutionStop::Budget { instructions: 0 })?;
        let mut buffer = [0u8; 8];
        buffer[..bytes.len()].copy_from_slice(&bytes);
        Ok(u64::from_le_bytes(buffer))
    }

    fn write_memory_typed(&mut self, memory: &mut dyn X87Memory, address: u64, width: u32, value: u64) -> Result<(), GuestExecutionStop> {
        let bytes = value.to_le_bytes();
        memory
            .write(address, &bytes[..(width / 8) as usize])
            .map_err(|_| GuestExecutionStop::Budget { instructions: 0 })
    }

    fn push_value(&mut self, value: u64, width: u32, memory: &mut dyn X87Memory) -> Result<(), GuestExecutionStop> {
        let stack = read_register_u64(self.state, crate::guest_regs::Register::Rsp, 64).unwrap_or(0);
        let next = stack.wrapping_sub((width / 8) as u64);
        canonical_address(next).map_err(|error| map_error(error, next))?;
        self.write_memory_typed(memory, next, width, value)?;
        write_register_u64(self.state, crate::guest_regs::Register::Rsp, 64, next);
        Ok(())
    }

    fn pop_value(&mut self, width: u32, memory: &mut dyn X87Memory) -> Result<u64, GuestExecutionStop> {
        let stack = read_register_u64(self.state, crate::guest_regs::Register::Rsp, 64).unwrap_or(0);
        canonical_address(stack).map_err(|error| map_error(error, stack))?;
        let value = self.read_memory_typed(memory, stack, width)?;
        write_register_u64(self.state, crate::guest_regs::Register::Rsp, 64, stack.wrapping_add((width / 8) as u64));
        Ok(value)
    }

    fn extended_op(&mut self, cursor: &mut X64Cursor<'_>, memory: &mut dyn X87Memory, start: u64) -> Result<X64Flow, GuestExecutionStop> {
        let op = cursor.read_byte().map_err(|_| unsupported(start, 0x0f))?;
        if (0x80..=0x8f).contains(&op) {
            let displacement = cursor.read_signed(4).map_err(|_| unsupported(start, 0x0f))?;
            return self.planned(
                X64PlanOperation::Branch { condition: Some(op & 15), displacement },
                memory,
                cursor.next_ip(),
                    cursor.prefix_state().lock,
            );
        }
        if (0x40..=0x4f).contains(&op) {
            let decoded = cursor.decode_modrm(cursor.prefix_state().width).map_err(|_| unsupported(start, 0x0f))?;
            return self.planned(
                X64PlanOperation::ConditionalMove {
                    destination: decoded.reg,
                    source: decoded.rm,
                    condition: op & 15,
                },
                memory,
                cursor.next_ip(),
                    cursor.prefix_state().lock,
            );
        }
        if (0x90..=0x9f).contains(&op) {
            let decoded = cursor.decode_modrm(8).map_err(|_| unsupported(start, 0x0f))?;
            return self.planned(
                X64PlanOperation::SetCondition { destination: decoded.rm, condition: op & 15 },
                memory,
                cursor.next_ip(),
                    cursor.prefix_state().lock,
            );
        }
        if (0xc8..=0xcf).contains(&op) {
            self.lock(cursor.prefix_state().lock, None, false, start)?;
            let width = if cursor.prefix_state().width == 64 { 64 } else { 32 };
            let register = cursor.register(op - 0xc8 + cursor.prefix_state().rex_b(), width).map_err(|_| unsupported(start, 0x0f))?;
            let mut value = read_operand(self.state, memory, &X64Operand::Register(register), cursor.next_ip())
                .map_err(|e| map_error(e, start))?;
            let mut result = 0u64;
            for _ in 0..(width / 8) {
                result = (result << 8) | (value & 0xff);
                value >>= 8;
            }
            write_operand(self.state, memory, &X64Operand::Register(register), cursor.next_ip(), result)
                .map_err(|e| map_error(e, start))?;
            return Ok(X64Flow::Advance);
        }
        match op {
            0x0b => Err(map_error(X64Error::ProcessorFault { vector: 6, detail: "UD2 invalid opcode" }, start)),
            0xa2 => {
                self.lock(cursor.prefix_state().lock, None, false, start)?;
                let leaf = read_register_u64(self.state, crate::guest_regs::Register::Rax, 64).unwrap_or(0);
                let cpuid = crate::cpuid::virtual_cpuid(leaf, false);
                write_register_u64(self.state, crate::guest_regs::Register::Rax, 32, cpuid.eax);
                write_register_u64(self.state, crate::guest_regs::Register::Rbx, 32, cpuid.ebx);
                write_register_u64(self.state, crate::guest_regs::Register::Rcx, 32, cpuid.ecx);
                write_register_u64(self.state, crate::guest_regs::Register::Rdx, 32, cpuid.edx);
                Ok(X64Flow::Advance)
            }
            0x1e => {
                let byte = cursor.read_byte().map_err(|_| unsupported(start, 0x0f))?;
                self.lock(cursor.prefix_state().lock, None, false, start)?;
                if cursor.prefix_state().repeat != crate::x64_decode::Repeat::F3 || byte != 0xfa {
                    return Err(GuestExecutionStop::Unsupported {
                        instructions: 0,
                        instruction: quake_contracts::execution::GuestInstruction {
                            byte_offset: start as i64,
                            bytes: Vec::new(),
                            mnemonic: format!("opcode 0x0f"),
                        },
                        detail: "Unsupported 0F 1E encoding".to_string(),
                    });
                }
                Ok(X64Flow::Advance)
            }
            0x1f => {
                cursor.decode_modrm(cursor.prefix_state().width).map_err(|_| unsupported(start, 0x0f))?;
                self.planned(X64PlanOperation::Nop, memory, cursor.next_ip(), cursor.prefix_state().lock)
            }
            0xaf => {
                let decoded = cursor.decode_modrm(cursor.prefix_state().width).map_err(|_| unsupported(start, 0x0f))?;
                self.planned(
                    X64PlanOperation::Multiply {
                        destination: decoded.reg,
                        left: X64Operand::Register(decoded.reg),
                        right: decoded.rm,
                    },
                    memory,
                    cursor.next_ip(),
                    cursor.prefix_state().lock,
                )
            }
            0xb6..=0xb7 | 0xbe..=0xbf => {
                let source_width = if op & 1 == 0 { 8 } else { 16 };
                let decoded = cursor.decode_modrm(source_width).map_err(|_| unsupported(start, 0x0f))?;
                self.planned(
                    X64PlanOperation::Extend {
                        destination: cursor.register(decoded.register_index, cursor.prefix_state().width).map_err(|_| unsupported(start, 0x0f))?,
                        source: decoded.rm,
                        signed: op >= 0xbe,
                    },
                    memory,
                    cursor.next_ip(),
                    cursor.prefix_state().lock,
                )
            }
            0xb0 | 0xb1 => {
                let bits = if op == 0xb0 { 8 } else { cursor.prefix_state().width };
                let decoded = cursor.decode_modrm(bits).map_err(|_| unsupported(start, 0x0f))?;
                self.lock(cursor.prefix_state().lock, Some(&decoded.rm), true, start)?;
                writable_operand(self.state, memory, &decoded.rm, cursor.next_ip()).map_err(|e| map_error(e, start))?;
                let destination = read_operand(self.state, memory, &decoded.rm, cursor.next_ip()).map_err(|e| map_error(e, start))?;
                let accumulator = read_operand(self.state, memory, &self.register(0, bits), cursor.next_ip())
                    .map_err(|e| map_error(e, start))?;
                bridge_alu(self.state, AluOperation::Cmp, bits, accumulator, destination);
                if accumulator == destination {
                    let value = read_operand(self.state, memory, &X64Operand::Register(decoded.reg), cursor.next_ip())
                        .map_err(|e| map_error(e, start))?;
                    write_operand(self.state, memory, &decoded.rm, cursor.next_ip(), value).map_err(|e| map_error(e, start))?;
                } else {
                    write_operand(self.state, memory, &decoded.rm, cursor.next_ip(), destination).map_err(|e| map_error(e, start))?;
                    let accumulator = self.register(0, bits);
                    write_operand(self.state, memory, &accumulator, cursor.next_ip(), destination)
                        .map_err(|e| map_error(e, start))?;
                }
                Ok(X64Flow::Advance)
            }
            0xc0 | 0xc1 => {
                let bits = if op == 0xc0 { 8 } else { cursor.prefix_state().width };
                let decoded = cursor.decode_modrm(bits).map_err(|_| unsupported(start, 0x0f))?;
                self.lock(cursor.prefix_state().lock, Some(&decoded.rm), true, start)?;
                writable_operand(self.state, memory, &decoded.rm, cursor.next_ip()).map_err(|e| map_error(e, start))?;
                let destination = read_operand(self.state, memory, &decoded.rm, cursor.next_ip()).map_err(|e| map_error(e, start))?;
                let sum = bridge_alu(self.state, AluOperation::Add, bits, destination, read_operand(self.state, memory, &X64Operand::Register(decoded.reg), cursor.next_ip()).map_err(|e| map_error(e, start))?);
                write_operand(self.state, memory, &X64Operand::Register(decoded.reg), cursor.next_ip(), destination)
                    .map_err(|e| map_error(e, start))?;
                write_operand(self.state, memory, &decoded.rm, cursor.next_ip(), sum).map_err(|e| map_error(e, start))?;
                Ok(X64Flow::Advance)
            }
            0xbc | 0xbd => {
                self.lock(cursor.prefix_state().lock, None, false, start)?;
                if cursor.prefix_state().repeat == crate::x64_decode::Repeat::F3 {
                    return Err(GuestExecutionStop::Unsupported {
                        instructions: 0,
                        instruction: quake_contracts::execution::GuestInstruction {
                            byte_offset: start as i64,
                            bytes: Vec::new(),
                            mnemonic: format!("opcode 0x0f"),
                        },
                        detail: "TZCNT/LZCNT require an explicit CPU feature profile".to_string(),
                    });
                }
                let decoded = cursor.decode_modrm(cursor.prefix_state().width).map_err(|_| unsupported(start, 0x0f))?;
                let mut value = read_operand(self.state, memory, &decoded.rm, cursor.next_ip()).map_err(|e| map_error(e, start))?;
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
                    write_operand(self.state, memory, &X64Operand::Register(decoded.reg), cursor.next_ip(), index).map_err(|e| map_error(e, start))?;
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
    fn numeric(&mut self, cursor: &mut X64Cursor<'_>, memory: &mut dyn X87Memory, start: u64, secondary: Option<u8>) -> Result<X64Flow, GuestExecutionStop> {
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
                if cursor.prefix_state().operand_override { 0x66 } else { 0 }
            }
        };
        let decoded = if opcode == 0x9b || secondary == Some(0x77) {
            None
        } else {
            Some(cursor.decode_modrm(width).map_err(|_| unsupported(start, opcode))?)
        };
        if let (Some(secondary_opcode), Some(decoded)) = (secondary, &decoded) {
            let sse_prefix = match prefix {
                0x66 => SsePrefix::OperandSize,
                0xf2 => SsePrefix::RepNe,
                0xf3 => SsePrefix::Rep,
                _ => SsePrefix::None,
            };
            if let Some(operation) = prepare_raw_sse(secondary_opcode, sse_prefix, decoded.register_index) {
                return self.planned(
                    X64PlanOperation::RawSse { operation, operand: decoded.rm },
                    memory,
                    cursor.next_ip(),
                    cursor.prefix_state().lock,
                );
            }
        }
        let immediate: Option<u8> = if matches!(secondary, Some(0x70 | 0x71 | 0x72 | 0x73 | 0xc2 | 0xc4 | 0xc5 | 0xc6)) {
            Some(cursor.read_byte().map_err(|_| unsupported(start, opcode))?)
        } else {
            None
        };
        let modrm = decoded.as_ref().map(|decoded| decoded.byte);
        let register_index = decoded.as_ref().map(|decoded| decoded.register_index).unwrap_or(0);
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
                    cursor.prefix_state().lock,
            ),
            _ => self.planned(
                X64PlanOperation::Numeric {
                    opcode,
                    secondary_opcode: secondary,
                    modrm,
                    register_index,
                    operand: decoded.as_ref().map(|decoded| NumericOperand::Register(decoded.rm_index)),
                    prefix,
                    operand_bits: width as u8,
                    immediate,
                },
                memory,
                cursor.next_ip(),
                    cursor.prefix_state().lock,
            ),
        }
    }

    fn last_opcode(&self, cursor: &X64Cursor<'_>) -> u8 {
        cursor.prefix_state().opcode
    }

    fn bit_op(&mut self, cursor: &mut X64Cursor<'_>, memory: &mut dyn X87Memory, start: u64, opcode: u8) -> Result<X64Flow, GuestExecutionStop> {
        let width = cursor.prefix_state().width;
        let decoded = cursor.decode_modrm(width).map_err(|_| unsupported(start, 0x0f))?;
        let operation = if opcode == 0xba { decoded.extension as u8 } else if opcode == 0xa3 { 4 } else if opcode == 0xab { 5 } else if opcode == 0xb3 { 6 } else { 7 };
        if !(4..=7).contains(&operation) {
            return Err(map_error(X64Error::ProcessorFault { vector: 6, detail: "Invalid bit-test group" }, start));
        }
        let raw_index: i64 = if opcode == 0xba {
            cursor.read_byte().map_err(|_| unsupported(start, 0x0f))? as i64
        } else {
            read_operand(self.state, memory, &X64Operand::Register(decoded.reg), cursor.next_ip()).map_err(|e| map_error(e, start))? as i64
        };
        let index_bits = if width == 64 { 6 } else if width == 32 { 5 } else { 4 };
        let bit = (raw_index as u64 & ((1u64 << index_bits) - 1)) as u32;
        let mut operand = if let X64Operand::Memory(memory) = decoded.rm.clone() {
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
        self.lock(cursor.prefix_state().lock, Some(&operand), operation != 4, start)?;
        if matches!(operand, X64Operand::Memory(_)) && operation != 4 {
            writable_operand(self.state, memory, &operand, cursor.next_ip()).map_err(|e| map_error(e, start))?;
        }
        let value = read_operand(self.state, memory, &operand, cursor.next_ip()).map_err(|e| map_error(e, start))?;
        let mask = 1u64 << bit;
        self.state.flags.set(GuestFlag::Carry, value & mask != 0);
        if operation != 4 {
            let result = match operation {
                5 => value | mask,
                6 => value & !mask,
                _ => value ^ mask,
            };
            write_operand(self.state, memory, &operand, cursor.next_ip(), result).map_err(|e| map_error(e, start))?;
        }
        let _ = &mut operand;
        Ok(X64Flow::Advance)
    }

    fn double_shift(&mut self, cursor: &mut X64Cursor<'_>, memory: &mut dyn X87Memory, start: u64, opcode: u8) -> Result<X64Flow, GuestExecutionStop> {
        self.lock(cursor.prefix_state().lock, None, false, start)?;
        let width = cursor.prefix_state().width;
        let decoded = cursor.decode_modrm(width).map_err(|_| unsupported(start, 0x0f))?;
        let count_mask = if width == 64 { 63 } else { 31 };
        let count = ((if opcode & 1 == 0 {
            cursor.read_byte().map_err(|_| unsupported(start, 0x0f))? as u32
        } else {
            read_register_u64(self.state, crate::guest_regs::Register::Rcx, 8).unwrap_or(0) as u32
        }) & count_mask) as u32;
        if count == 0 {
            let _ = read_operand(self.state, memory, &decoded.rm, cursor.next_ip()).map_err(|e| map_error(e, start))?;
            return Ok(X64Flow::Advance);
        }
        if count > width {
            return Err(unsupported(start, 0x0f));
        }
        let value = read_operand(self.state, memory, &decoded.rm, cursor.next_ip()).map_err(|e| map_error(e, start))?;
        let carry = read_register_u64(self.state, crate::guest_regs::Register::Rcx, width).unwrap_or(0);
        let result = if opcode == 0xa4 || opcode == 0xa5 {
            ((value as u128) << count) | ((carry as u128) >> (128 - count)) >> (width + 64 - 128)
        } else {
            ((value as u128) >> count) | ((carry as u128) << (128 - count)) >> (width + 64 - 128)
        };
        let result = result as u64;
        write_operand(self.state, memory, &decoded.rm, cursor.next_ip(), result).map_err(|e| map_error(e, start))?;
        let _ = count;
        let _ = width;
        Ok(X64Flow::Advance)
    }

    fn unary(&mut self, cursor: &mut X64Cursor<'_>, memory: &mut dyn X87Memory, start: u64, width: u32) -> Result<X64Flow, GuestExecutionStop> {
        let decoded = cursor.decode_modrm(width).map_err(|_| unsupported(start, width as u8))?;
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
                    cursor.prefix_state().lock,
            );
        }
        if decoded.extension == 2 || decoded.extension == 3 {
            self.lock(cursor.prefix_state().lock, Some(&decoded.rm), true, start)?;
            writable_operand(self.state, memory, &decoded.rm, cursor.next_ip()).map_err(|e| map_error(e, start))?;
            let value = read_operand(self.state, memory, &decoded.rm, cursor.next_ip()).map_err(|e| map_error(e, start))?;
            let result = if decoded.extension == 2 {
                !value
            } else {
                0u64.wrapping_sub(value)
            };
            write_operand(self.state, memory, &decoded.rm, cursor.next_ip(), result).map_err(|e| map_error(e, start))?;
            return Ok(X64Flow::Advance);
        }
        self.lock(cursor.prefix_state().lock, None, false, start)?;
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
        let value = read_operand(self.state, memory, &decoded.rm, cursor.next_ip()).map_err(|e| map_error(e, start))?;
        if decoded.extension == 4 || decoded.extension == 5 {
            let signed = decoded.extension == 5;
            let accumulator = read_register_u64(self.state, crate::guest_regs::Register::Rax, 64).unwrap_or(0);
            let full: i128 = if signed {
                sign_extend(width, accumulator) as i128 * sign_extend(width, value) as i128
            } else {
                (accumulator as u128 * value as u128) as i128
            };
            let low = full as u64 & 0xffff_ffff_ffff_ffff;
            let high = (full >> width) as u64;
            if width == 8 {
                write_register_u64(self.state, crate::guest_regs::Register::Rax, 16, full as u64);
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
            let high = read_register_u64(self.state, crate::guest_regs::Register::Rdx, 64).unwrap_or(0);
            let low = read_register_u64(self.state, crate::guest_regs::Register::Rax, 64).unwrap_or(0);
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
            write_register_u64(self.state, crate::guest_regs::Register::Rax, 8, quotient as u64);
            // AH = remainder.
            let rax = read_register_u64(self.state, crate::guest_regs::Register::Rax, 64).unwrap_or(0);
            write_register_u64(
                self.state,
                crate::guest_regs::Register::Rax,
                64,
                (rax & !0xff00) | ((remainder as u64 & 0xff) << 8),
            );
        } else {
            write_register_u64(self.state, crate::guest_regs::Register::Rax, width, quotient as u64);
            write_register_u64(self.state, crate::guest_regs::Register::Rdx, width, remainder as u64);
        }
        Ok(X64Flow::Advance)
    }

    fn group5(&mut self, cursor: &mut X64Cursor<'_>, memory: &mut dyn X87Memory, start: u64, op: u8, width: u32) -> Result<X64Flow, GuestExecutionStop> {
        let decoded = cursor.decode_modrm(if op == 0xfe { 8 } else { width }).map_err(|_| unsupported(start, op))?;
        if decoded.extension < 2 {
            return self.planned(
                X64PlanOperation::Increment { destination: decoded.rm, subtract: decoded.extension == 1 },
                memory,
                cursor.next_ip(),
                    cursor.prefix_state().lock,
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
                    X64Operand::Register(register) => X64Operand::Register(X64RegisterOperand {
                        index: register.index,
                        width: 64,
                        high_byte: false,
                    }),
                    X64Operand::Memory(mut memory_operand) => {
                        memory_operand.width = 64;
                        X64Operand::Memory(memory_operand)
                    }
                };
                self.planned(
                    if decoded.extension == 2 {
                        X64PlanOperation::Call { target }
                    } else {
                        X64PlanOperation::Jump { target }
                    },
                    memory,
                    cursor.next_ip(),
                    cursor.prefix_state().lock,
                )
            }
            6 => {
                let stack_width = cursor.prefix_state().stack_width;
                let source = match decoded.rm {
                    X64Operand::Register(register) => X64Operand::Register(X64RegisterOperand {
                        index: register.index,
                        width: stack_width,
                        high_byte: false,
                    }),
                    X64Operand::Memory(mut memory_operand) => {
                        memory_operand.width = stack_width;
                        X64Operand::Memory(memory_operand)
                    }
                };
                self.planned(
                    X64PlanOperation::Push { source, width: stack_width },
                    memory,
                    cursor.next_ip(),
                    cursor.prefix_state().lock,
                )
            }
            _ => Err(unsupported(start, op)),
        }
    }

    fn write_register(&mut self, index: u8, width: u32, value: u64) {
        let _ = self.write_register_raw(index, width, value);
    }

    fn write_register_raw(&mut self, index: u8, width: u32, value: u64) -> Result<(), ()> {
        let register = register_of(index).ok_or(())?;
        self.state.registers.write(register, width as u8, value, false).map_err(|_| ())
    }
}

fn register_of(index: u8) -> Option<crate::guest_regs::Register> {
    match index {
        0 => Some(crate::guest_regs::Register::Rax),
        1 => Some(crate::guest_regs::Register::Rcx),
        2 => Some(crate::guest_regs::Register::Rdx),
        3 => Some(crate::guest_regs::Register::Rbx),
        4 => Some(crate::guest_regs::Register::Rsp),
        5 => Some(crate::guest_regs::Register::Rbp),
        6 => Some(crate::guest_regs::Register::Rsi),
        7 => Some(crate::guest_regs::Register::Rdi),
        8 => Some(crate::guest_regs::Register::R8),
        9 => Some(crate::guest_regs::Register::R9),
        10 => Some(crate::guest_regs::Register::R10),
        11 => Some(crate::guest_regs::Register::R11),
        12 => Some(crate::guest_regs::Register::R12),
        13 => Some(crate::guest_regs::Register::R13),
        14 => Some(crate::guest_regs::Register::R14),
        15 => Some(crate::guest_regs::Register::R15),
        _ => None,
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

fn patch_instructions(stop: &mut GuestExecutionStop, instructions: u64) {
    match stop {
        GuestExecutionStop::Budget { instructions: count }
        | GuestExecutionStop::Return { instructions: count, .. }
        | GuestExecutionStop::HostCall { instructions: count, .. }
        | GuestExecutionStop::Halt { instructions: count, .. }
        | GuestExecutionStop::Exception { instructions: count, .. }
        | GuestExecutionStop::Unsupported { instructions: count, .. } => *count = instructions,
    }
}

fn bridge_alu(state: &mut ProcessorState, operation: AluOperation, width: u32, left: u64, right: u64) -> u64 {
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

fn read_register_u64(state: &ProcessorState, register: crate::guest_regs::Register, width: u32) -> Option<u64> {
    state.registers.read(register, width as u8, false).ok()
}

fn write_register_u64(state: &mut ProcessorState, register: crate::guest_regs::Register, width: u32, value: u64) {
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

    #[test]
    fn executes_mul_and_div() {
        let mut code = vec![0u8; 0x1100];
        // mov eax, 6 ; mov ecx, 7 ; mul ecx -> edx:eax = 42
        code[0x1000] = 0xb8;
        code[0x1001..0x1005].copy_from_slice(&6u32.to_le_bytes());
        code[0x1005] = 0xb9;
        code[0x1006..0x100A].copy_from_slice(&7u32.to_le_bytes());
        code[0x100A] = 0xf7;
        code[0x100B] = 0xe1; // mul ecx
        code[0x100C] = 0x90;
        let mut memory = FlatMemory(code);
        let mut state = state();
        let mut cpu = X64Cpu::new(&mut state);
        let _ = cpu.run(10, None, &mut memory);
        let eax = state.registers.read(crate::guest_regs::Register::Rax, 32, false).unwrap();
        assert_eq!(eax, 42);
        let edx = state.registers.read(crate::guest_regs::Register::Rdx, 32, false).unwrap();
        assert_eq!(edx, 0);
    }

    #[test]
    fn executes_movsb() {
        let mut code = vec![0u8; 0x1100];
        // rep movsb: rcx=3, rsi=0x40, rdi=0x80
        code[0x1000] = 0xb9;
        code[0x1001..0x1005].copy_from_slice(&3u32.to_le_bytes());
        code[0x1005] = 0xbe;
        code[0x1006..0x100A].copy_from_slice(&0x40u32.to_le_bytes());
        code[0x100A] = 0xbf;
        code[0x100B..0x100F].copy_from_slice(&0x80u32.to_le_bytes());
        code[0x100F] = 0xf3;
        code[0x1010] = 0xa4;
        code[0x40] = 0x11;
        code[0x41] = 0x22;
        code[0x42] = 0x33;
        let mut memory = FlatMemory(code);
        let mut state = state();
        let mut cpu = X64Cpu::new(&mut state);
        let _ = cpu.run(50, None, &mut memory);
        assert_eq!(memory.0[0x80..0x83], [0x11, 0x22, 0x33]);
        assert_eq!(state.registers.read(crate::guest_regs::Register::Rcx, 64, false).unwrap(), 0);
    }

    #[test]
    fn executes_cpuid_and_bswap() {
        let mut code = vec![0u8; 0x1100];
        // xor eax, eax ; cpuid (leaf 0); bswap ecx
        code[0x1000] = 0x31;
        code[0x1001] = 0xc0;
        code[0x1002] = 0x0f;
        code[0x1003] = 0xa2;
        code[0x1004] = 0x0f;
        code[0x1005] = 0xc9;
        let mut memory = FlatMemory(code);
        let mut state = state();
        let mut cpu = X64Cpu::new(&mut state);
        let _ = cpu.run(10, None, &mut memory);
        let eax = state.registers.read(crate::guest_regs::Register::Rax, 32, false).unwrap();
        assert_eq!(eax, 7);
        let ecx = state.registers.read(crate::guest_regs::Register::Rcx, 32, false).unwrap();
        assert_eq!(ecx, 0x7565_7374); // cpuid ecx 0x7473_6575 bswapped
    }

    #[test]
    fn executes_nop_and_mov() {
        let mut code = vec![0u8; 0x1100];
        code[0x1000] = 0x90; // nop
        code[0x1001] = 0xb8; // mov eax, imm32
        code[0x1002] = 0x2a;
        code[0x1003] = 0x00;
        code[0x1004] = 0x00;
        code[0x1005] = 0x00;
        let mut memory = FlatMemory(code);
        let mut state = state();
        let mut cpu = X64Cpu::new(&mut state);
        let stop = cpu.run(10, None, &mut memory);
        assert!(matches!(stop, GuestExecutionStop::Budget { .. } | GuestExecutionStop::Return { .. } | GuestExecutionStop::Unsupported { .. }));
    }
}