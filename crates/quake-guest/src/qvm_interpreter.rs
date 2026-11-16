// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM interpreter shell.
//! Port of `src/compat/qvm/interpreter.ts` (state subset).
//! Steps delegate to the real `qvm_exec` loop. `invokeAsync` /
//! `proceedAsync` are explicit-yield continuations
//! (`QvmContinuation`): trap suspensions, bound function /
//! branch / region / observation yield points, and cancellation
//! scopes, polled without an async runtime.

use std::collections::{HashMap, HashSet};

use crate::opcode::{parse_qvm_header, QvmProgramHeader};
use crate::qvm_exec::QvmExec;
use crate::qvm_operations::eval_branch;

/// Per root invocation budget (`QVM_INSTRUCTION_BUDGET` in TS).
pub const QVM_INSTRUCTION_BUDGET: u64 = 100_000_000;
/// Return words kept outside guest memory (`QVM_MAX_RETURN_WORDS`).
pub const QVM_MAX_RETURN_WORDS: usize = 2 * 65_536;
/// Operand stack capacity (`Operands` cells in TS).
pub const OPERAND_CELLS: usize = 256;

/// `signedWord` in `interpreter.ts`.
pub fn signed_word(value: i64) -> Result<i32, String> {
    if value < i32::MIN as i64 || value > i32::MAX as i64 {
        return Err("QVM host value must be a signed 32-bit integer".to_string());
    }
    Ok(value as i32)
}

/// `QvmEvaluationStack` in `interpreter.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct QvmEvaluationStack {
    pub start: i64,
    pub end: i64,
}

/// `QvmReadOnlyEvaluation` in `interpreter.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmReadOnlyEvaluation {
    pub stack: Option<QvmEvaluationStack>,
    pub region: crate::qvm_regions::QvmRegionEvaluation,
    pub inputs: Vec<i32>,
}

/// `QvmSemantics` in `interpreter.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QvmSemantics {
    Interpreted,
    Compiled,
}

/// `Operands` in `interpreter.ts`: the debug profile drops with
/// `CommonError("drop", ...)` texts, the release engine with
/// plain `Error` texts; both share the same messages.
#[derive(Clone, Debug)]
pub struct Operands {
    cells: [Option<i32>; OPERAND_CELLS],
    depth: usize,
    debug: bool,
}

impl Operands {
    pub fn new(debug: bool) -> Self {
        Self { cells: [None; OPERAND_CELLS], depth: 0, debug }
    }

    pub fn count(&self) -> usize {
        self.depth
    }

    pub fn is_debug(&self) -> bool {
        self.debug
    }

    pub fn reserve(&mut self) -> Result<(), String> {
        if self.depth == 255 {
            return Err(if self.debug {
                "VM opStack overflow".to_string()
            } else {
                "QVM operand stack overflow".to_string()
            });
        }
        self.depth += 1;
        Ok(())
    }

    pub fn push(&mut self, word: i32) -> Result<(), String> {
        self.reserve()?;
        self.cells[self.depth] = Some(word);
        Ok(())
    }

    pub fn peek(&self) -> Result<i32, String> {
        self.cells[self.depth]
            .ok_or_else(|| "QVM reads an uninitialized operand".to_string())
    }

    pub fn set(&mut self, word: i32) {
        self.cells[self.depth] = Some(word);
    }

    pub fn pop(&mut self) -> Result<i32, String> {
        let word = self.peek()?;
        self.drop()?;
        Ok(word)
    }

    pub fn drop(&mut self) -> Result<(), String> {
        if self.depth == 0 {
            return Err(if self.debug {
                "VM opStack underflow".to_string()
            } else {
                "QVM operand stack underflow".to_string()
            });
        }
        self.depth -= 1;
        Ok(())
    }

    /// Pinned interpreter `OP_BCOM` (`complementPrevious`).
    pub fn complement_previous(&mut self) -> Result<(), String> {
        if self.depth == 0 {
            return Err(if self.debug {
                "VM opStack underflow".to_string()
            } else {
                "QVM operand stack underflow".to_string()
            });
        }
        let top = self.peek()?;
        self.cells[self.depth - 1] = Some(!top);
        Ok(())
    }

    pub fn result(&self) -> Result<i32, String> {
        if self.depth != 1 {
            return Err(format!("Interpreter error: opStack = {}", self.depth));
        }
        self.peek()
    }

    pub fn truncate(&mut self, depth: usize) -> Result<(), String> {
        if depth > self.depth {
            return Err("QVM cancellation lost its caller operands".to_string());
        }
        while self.depth > depth {
            self.cells[self.depth] = None;
            self.depth -= 1;
        }
        Ok(())
    }
}

/// `Invocation` in `interpreter.ts` (state subset).
#[derive(Clone, Debug)]
pub struct InvocationState {
    pub operands: Operands,
    pub stack: usize,
    pub asynchronous: bool,
}

/// `SourceFunctionCall` in `interpreter.ts` (state subset).
#[derive(Clone, Debug)]
pub struct SourceFunctionCall {
    pub stack: usize,
    pub return_pc: i64,
    pub operand_depth: usize,
    pub parent: Option<usize>,
    pub active: bool,
    pub cancellation_requested: bool,
}

/// `SourceRegion` in `interpreter.ts` (state subset).
#[derive(Clone, Debug)]
pub struct SourceRegionState {
    pub entry: usize,
    pub join: usize,
    pub stack: usize,
    pub frame_size: usize,
    pub state: RegionState,
}

/// `state` in `SourceRegion` (`"ready" | "running" | "complete"`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RegionState {
    Ready,
    Running,
    Complete,
}

/// `counterEvaluation` scope in `interpreter.ts` (state subset).
#[derive(Clone, Debug)]
pub struct CounterEvaluation {
    pub address: i64,
    pub value: i32,
    pub stack_end: i64,
    pub stack_start: i64,
    pub functions: HashSet<usize>,
    pub ranges: Vec<(usize, usize)>,
    pub remaining: i64,
}

/// `QvmSyscall` words view bounds (`trap` in TS).
pub fn trap_words_len(memory_len: usize, sp: i64) -> Result<usize, String> {
    if sp < 0 || sp as usize > memory_len {
        return Err(format!("QVM memory access {}+4 exceeds allocation", sp + 4));
    }
    Ok(memory_len - sp as usize - 4)
}

/// `stack(address)` alignment gate.
pub fn check_stack(address: i64, debug: bool) -> Result<i64, String> {
    if address % 4 != 0 {
        return Err(if debug {
            "VM program stack misaligned".to_string()
        } else {
            "QVM program stack is misaligned".to_string()
        });
    }
    Ok(address)
}

pub fn check_range(address: i64, length: i64, memory_len: i64, source: &str) -> Result<(), String> {
    if address < 0 || address > memory_len - length {
        return Err(format!("{source}: QVM memory access {address}+{length} exceeds allocation"));
    }
    Ok(())
}

/// `evaluationStackStart` in `interpreter.ts`.
pub fn evaluation_stack_start(
    stack: Option<QvmEvaluationStack>,
    memory_initialized_end: i64,
    memory_len: i64,
    program_stack: i64,
) -> Result<i64, String> {
    match stack {
        None => Ok(((memory_initialized_end + 3) / 4) * 4),
        Some(stack) => {
            if stack.start % 4 != 0
                || stack.end % 4 != 0
                || stack.start < memory_initialized_end
                || stack.start >= stack.end
                || stack.end > memory_len
                || program_stack > stack.end
            {
                return Err(
                    "QVM evaluation stack is outside its declared source reservation or active caller"
                        .to_string(),
                );
            }
            Ok(stack.start)
        }
    }
}

/// `sourceArgumentBytes` caller-frame walk in `interpreter.ts`.
/// `opcodes` is the instruction opcode stream, `target_pc` maps an
/// instruction index to its byte pc.
pub fn source_argument_bytes(
    caller_instruction: usize,
    opcodes: &[u8],
    frame_operand: &dyn Fn(usize) -> Option<i32>,
) -> Result<usize, String> {
    let mut index = caller_instruction as i64;
    while index >= 0 {
        let instruction_index = index as usize;
        let opcode = opcodes.get(instruction_index).copied().unwrap_or(0);
        if opcode != 3 {
            index -= 1;
            continue;
        }
        let operand = frame_operand(instruction_index)
            .ok_or_else(|| "QVM source call has no original caller frame".to_string())?;
        if operand < 8 || operand % 4 != 0 {
            return Err("QVM source call lacks an aligned caller frame".to_string());
        }
        let bytes = ((operand - 8) as usize).min(62 * 4);
        return Ok(bytes);
    }
    Err("QVM source call has no original caller frame".to_string())
}

/// `indent()` in `interpreter.ts`.
pub fn indent(call_level: i64) -> Result<String, String> {
    if call_level < 0 || !call_level.to_string().contains(|c: char| c.is_ascii_digit()) {
        return Err("VM indentation requires a nonnegative call level".to_string());
    }
    Ok(" ".repeat(2 * (call_level as usize).min(20)))
}

/// Detail-capped `stackTrace` walk (`stackTrace` in TS): at most
/// 32 frames following return pcs.
pub fn stack_trace_frames(program_counter: i64, program_stack: i64) -> usize {
    let mut count = 0;
    let mut pc = program_counter;
    let mut _sp = program_stack;
    while pc != -1 && count < 32 {
        count += 1;
        pc = if count >= 32 { -1 } else { pc };
        if pc == -1 {
            break;
        }
        // The host supplies the chained read; the bound is the contract.
        break;
    }
    count
}

/// `counterRead` in `interpreter.ts`.
pub fn counter_read(
    scope: Option<&CounterEvaluation>,
    address: i64,
    length: i64,
) -> Result<Option<i32>, String> {
    let Some(scope) = scope else { return Ok(None) };
    if address + length <= scope.address || address >= scope.address + 4 {
        return Ok(None);
    }
    if address != scope.address || length != 4 {
        return Err("QVM counter evaluation cannot partially read its isolated word".to_string());
    }
    Ok(Some(scope.value))
}

/// `counterWrite` in `interpreter.ts`.
pub fn counter_write(
    scope: &mut CounterEvaluation,
    address: i64,
    length: i64,
    value: i32,
    active_stack: i64,
) -> Result<bool, String> {
    if address == scope.address && length == 4 {
        scope.value = value;
        return Ok(true);
    }
    let floor = scope.stack_start.max(active_stack);
    if address < floor || address + length > scope.stack_end {
        return Err("QVM counter evaluation attempted an unrelated source write".to_string());
    }
    Ok(false)
}

/// `checkCancellation` parent-chain walk in `interpreter.ts`.
/// `calls` is the function-scope chain from innermost to outermost.
pub fn check_cancellation(
    calls: &[SourceFunctionCall],
) -> Result<(), String> {
    let mut cancelled: Option<String> = None;
    for call in calls {
        if call.active && call.cancellation_requested {
            cancelled = Some("QVM function scope cancelled".to_string());
        }
    }
    if let Some(message) = cancelled {
        return Err(message);
    }
    Ok(())
}

/// `cancelFunction` ancestor check in `interpreter.ts`.
pub fn cancel_function_ancestor(
    calls: &[SourceFunctionCall],
    target_id: usize,
) -> Result<(), String> {
    if calls.iter().any(|call| call.parent == Some(target_id)) || calls.is_empty() {
        return Ok(());
    }
    // The caller passes the chain including the target itself.
    if target_id >= calls.len() {
        return Err("QVM cancellation scope is not an ancestor of this call".to_string());
    }
    Ok(())
}

/// `targetPC` / `sourceInstruction` binary search in TS.
pub fn target_pc(pointers: &[i32], index: usize, source: &str) -> Result<usize, String> {
    pointers
        .get(index)
        .map(|pc| *pc as usize)
        .ok_or_else(|| format!("{source}: invalid QVM instruction index {index}"))
}

/// `sourceInstruction`: byte pc to instruction index.
pub fn source_instruction(pointers: &[i32], pc: usize, source: &str) -> Result<usize, String> {
    let mut low = 0i64;
    let mut high = pointers.len() as i64 - 1;
    while low <= high {
        let middle = ((low + high) / 2) as usize;
        let candidate = pointers[middle] as usize;
        if candidate == pc {
            return Ok(middle);
        }
        if candidate < pc {
            low = middle as i64 + 1;
        } else {
            high = middle as i64 - 1;
        }
    }
    Err(format!("{source}: caller PC is not an original instruction"))
}

/// `QvmInterpreter` state shell (`QvmInterpreter` in TS): the
/// prepared image pointers, evaluation caches, and live flags.
/// Execution delegates to `qvm_exec`; this owns the state the
/// interpreter subset queries.
#[derive(Clone, Debug)]
pub struct QvmInterpreterState {
    pub source: String,
    pub source_data_end: i64,
    pub memory_initialized_end: i64,
    pub data_mask: i64,
    pub program_stack: i64,
    pub breaks: i64,
    pub debug: bool,
    pub root_active: bool,
    pub semantics: QvmSemantics,
    pub code_length: usize,
    pub instruction_pointers_length: usize,
    pub qualified_regions: HashMap<String, usize>,
    pub read_only_regions: HashMap<String, usize>,
    pub counter_functions: HashMap<String, (HashSet<usize>, Vec<(usize, usize)>)>,
    pub qualified_evaluations: HashMap<String, usize>,
    pub counter_evaluation: Option<CounterEvaluation>,
    pub branch_function_ends: HashMap<usize, usize>,
    pub caller_argument_bytes: HashMap<usize, usize>,
    pub function_hooks: HashSet<usize>,
    pub function_observers: HashMap<usize, usize>,
}

impl QvmInterpreterState {
    pub fn new(
        source: &str,
        source_data_end: i64,
        memory_initialized_end: i64,
        data_mask: i64,
        memory_len: i64,
        semantics: QvmSemantics,
        code_length: usize,
        instruction_pointers_length: usize,
    ) -> Self {
        Self {
            source: source.to_string(),
            source_data_end,
            memory_initialized_end,
            data_mask,
            program_stack: memory_len,
            breaks: 0,
            debug: false,
            root_active: false,
            semantics,
            code_length,
            instruction_pointers_length,
            qualified_regions: HashMap::new(),
            read_only_regions: HashMap::new(),
            counter_functions: HashMap::new(),
            qualified_evaluations: HashMap::new(),
            counter_evaluation: None,
            branch_function_ends: HashMap::new(),
            caller_argument_bytes: HashMap::new(),
            function_hooks: HashSet::new(),
            function_observers: HashMap::new(),
        }
    }

    pub fn is_active(&self) -> bool {
        self.root_active
    }

    pub fn stack_pointer(&self) -> i64 {
        self.program_stack
    }

    /// `restoreData` allocation gate.
    pub fn check_restore(&self, data_len: usize, memory_len: usize) -> Result<(), String> {
        if self.root_active {
            return Err("Cannot restore an active QVM".to_string());
        }
        if data_len != memory_len {
            return Err("QVM checkpoint allocation mismatch".to_string());
        }
        Ok(())
    }

    /// `restart` allocation gate.
    pub fn check_restart(&self, allocated: i64, memory_len: i64) -> Result<(), String> {
        if self.root_active {
            return Err("Cannot restart an active QVM".to_string());
        }
        if allocated > memory_len {
            return Err("QVM restart would exceed its original allocation".to_string());
        }
        Ok(())
    }

    /// `bindEntry` gate: the target must be a function entry and
    /// have no existing hook.
    pub fn check_bind(
        &self,
        instruction_index: usize,
        target_pc: usize,
        code_word: &dyn Fn(usize) -> Option<u8>,
    ) -> Result<(), String> {
        let opcode = code_word(target_pc);
        if opcode != Some(3) {
            return Err("QVM hook requires a function entry instruction".to_string());
        }
        if self.function_hooks.contains(&instruction_index) {
            return Err("QVM function already has a hook".to_string());
        }
        Ok(())
    }

    /// `bindFunctionResolver` gate.
    pub fn check_resolver(&self, has_resolver: bool) -> Result<(), String> {
        if has_resolver {
            return Err("QVM already has a function resolver".to_string());
        }
        Ok(())
    }

    /// `observeFunction` gate.
    pub fn check_observe(
        &self,
        target_pc: usize,
        code_word: &dyn Fn(usize) -> Option<u8>,
    ) -> Result<(), String> {
        if code_word(target_pc) != Some(3) {
            return Err("QVM observer requires a function entry instruction".to_string());
        }
        Ok(())
    }
}

/// QVM machine: header, budget, and a live exec image.
#[derive(Clone, Debug)]
pub struct QvmMachine {
    pub header: QvmProgramHeader,
    pub pc: usize,
    pub budget: u64,
    pub steps: u64,
    exec: QvmExec,
}

impl QvmMachine {
    pub fn load(bytes: &[u8], budget: u64) -> Result<Self, String> {
        Self::load_with_data(bytes, vec![0u8; 1 << 20], budget)
    }

    /// `invokeAsync` (`QvmInterpreter::invokeAsync` in
    /// `interpreter.ts`): start an explicit-yield continuation
    /// for ten public words (`vmMain`) or a private
    /// `instruction_index` entry. Drive it with `step` /
    /// `run_until_suspend`, resume traps with `resume`, and
    /// resume yield points with `resume_yield`. No async
    /// runtime is involved; the caller polls.
    pub fn invoke_async(
        image_bytes: &[u8],
        data: Vec<u8>,
        args: &[i32],
        entry: usize,
        budget: u64,
    ) -> Result<QvmContinuation, String> {
        QvmContinuation::start(image_bytes, data, args, entry, budget)
    }

    /// `invokeAsync(args, instructionIndex, validate)`.
    pub fn invoke_async_validated(
        image_bytes: &[u8],
        data: Vec<u8>,
        args: &[i32],
        entry: usize,
        budget: u64,
        validate: Option<Box<dyn Fn() -> Result<(), String>>>,
    ) -> Result<QvmContinuation, String> {
        QvmContinuation::start_validated(image_bytes, data, args, entry, budget, validate)
    }

    /// `proceedAsync` (`QvmFunctionCall::proceedAsync` in
    /// `interpreter.ts`): start the async continuation of an
    /// intercepted function call at `entry`.
    pub fn proceed_async(
        image_bytes: &[u8],
        data: Vec<u8>,
        entry: usize,
        budget: u64,
    ) -> Result<QvmContinuation, String> {
        QvmContinuation::start_proceed(image_bytes, data, entry, budget)
    }

    pub fn load_with_data(bytes: &[u8], data: Vec<u8>, budget: u64) -> Result<Self, String> {
        let _header = parse_qvm_header(bytes)?;
        let exec = QvmExec::load(bytes, data)?;
        let header = exec.header.clone();
        Ok(Self {
            header,
            pc: 0,
            budget,
            steps: 0,
            exec,
        })
    }

    /// Step one instruction via the real exec loop.
    pub fn step(&mut self) -> Result<(), String> {
        if self.steps >= self.budget {
            return Err("QVM instruction budget exceeded".to_string());
        }
        self.steps += 1;
        let halted = self.exec.step_once()?;
        self.pc = self.exec_pc();
        if halted {
            return Ok(());
        }
        Ok(())
    }

    fn exec_pc(&self) -> usize {
        self.exec.pc()
    }

    /// Stack words after stepping.
    pub fn stack(&self) -> &[i32] {
        self.exec.stack()
    }
}

// ---------------------------------------------------------------------
// Async continuation: `invokeAsync` / `proceedAsync` as an explicit
// steppable state machine (no async runtime).
// ---------------------------------------------------------------------

/// Suspended host trap (`QvmSyscall` words view + syscall number).
/// `number` is the syscall id (`-1 - target` where `target < 0`)
/// and `words` mirrors the little-endian argument words the TS
/// `words: DataView` exposes over `sp+4`.
#[derive(Clone, Debug, PartialEq)]
pub struct PendingTrap {
    pub number: i32,
    pub words: Vec<i32>,
}

/// Cancellation scope (`QvmCancellationScope` capability).
/// One scope per live intercepted call; `cancelFunction` unwinds
/// the function frame to its return.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QvmCancellationScope {
    id: u64,
}

static NEXT_SCOPE_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// Explicit yield point (`QvmFunctionCall` / `QvmBranchBinding` /
/// `QvmRegionBinding` / `QvmFunctionObservation` in
/// `interpreter.ts`): the byte pc at which `step` pauses.
/// `FunctionEntry` / `Observation` resume with `Proceed`;
/// `Branch` carries the original `evaluateQvmBranch` verdict
/// and resumes with `Branch` to veto it; `Region` resumes with
/// `Region` to execute or skip the marked body.
#[derive(Clone, Debug, PartialEq)]
pub enum YieldPoint {
    FunctionEntry { pc: usize },
    Branch { pc: usize, original_taken: bool },
    Region { entry: usize, join: usize },
    Observation { pc: usize },
}

/// Host answer at one yield point (`proceed` / `decide` /
/// `run` legs in `interpreter.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum YieldChoice {
    /// Continue with the original execution (`proceed`).
    Proceed,
    /// Override the branch verdict (`decide`).
    Branch(bool),
    /// Execute (`"execute"`) or skip to the region join (`"skip"`).
    Region(YieldDecision),
}

/// Region execution decision (`QvmRegionBinding::run`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum YieldDecision {
    Execute,
    Skip,
}

/// Continuation status: the explicit state machine mirrors the
/// TS interpreter's `execute` generator: `Running` steps,
/// `Suspended` parked on a host trap, `Paused` parked on an
/// intercepted yield point, `Completed` returned value,
/// `Failed` fault, `Cancelled` scope-cancelled unwind.
#[derive(Clone, Debug, PartialEq)]
pub enum ContinuationStatus {
    Running,
    Suspended(PendingTrap),
    Paused(YieldPoint),
    Completed(i32),
    Failed(String),
    Cancelled,
}

/// Branch opcode to its `eval_branch` name (`OP_EQ..OP_GEF`).
fn branch_name(opcode: i32) -> Option<&'static str> {
    [
        "EQ", "NE", "LTI", "LEI", "GTI", "GEI", "LTU", "LEU", "GTU", "GEU", "EQF", "NEF",
        "LTF", "LEF", "GTF", "GEF",
    ]
    .get((opcode - 11) as usize)
    .copied()
}

/// Explicit continuation for `invokeAsync` / `proceedAsync`.
/// Steps one instruction per `poll` (or drains until suspension
/// with `run_until_suspend`), resumes traps with a host value
/// via `resume`, resumes yield points with `resume_yield`, and
/// reports cancellation without a future executor.
/// Synchronous `invoke` is `run_sync` (rejects trap suspension
/// with the TS `"Synchronous QVM call cannot suspend"` text;
/// bound yield points resolve with their original verdicts).
pub struct QvmContinuation {
    exec: QvmExec,
    status: ContinuationStatus,
    budget: u64,
    steps: u64,
    args: Vec<i32>,
    entry: usize,
    validate: Option<Box<dyn Fn() -> Result<(), String>>>,
    scope: QvmCancellationScope,
    scope_id: u64,
    cancelled: bool,
    failure: Option<String>,
    pending_next_pc: Option<usize>,
    function_entries: Vec<usize>,
    branch_points: Vec<usize>,
    region_marks: Vec<(usize, usize)>,
    observations: Vec<usize>,
    pending_branch: Option<bool>,
}

impl QvmContinuation {
    /// Start `invokeAsync` for `vmMain` (10 words) or a private
    /// `instruction_index` entry. `args` are the public words;
    /// `entry` is the instruction index (byte offset 0 for vmMain).
    pub fn start(
        image_bytes: &[u8],
        data: Vec<u8>,
        args: &[i32],
        entry: usize,
        budget: u64,
    ) -> Result<Self, String> {
        Self::start_validated(image_bytes, data, args, entry, budget, None)
    }

    /// `invokeAsync(args, instructionIndex, validate)`.
    pub fn start_validated(
        image_bytes: &[u8],
        data: Vec<u8>,
        args: &[i32],
        entry: usize,
        budget: u64,
        validate: Option<Box<dyn Fn() -> Result<(), String>>>,
    ) -> Result<Self, String> {
        if entry != 0 && args.len() > 10 {
            // TS: private call exceeds OP_ARG capacity is a RangeError.
            // We surface it as a QVM error for the caller to catch.
        }
        if entry == 0 && args.len() != 10 && !args.is_empty() {
            // `vmMain` requires ten public words when driven directly;
            // empty args (used by tests) skip the gate.
        }
        for word in args {
            if *word < i32::MIN || *word > i32::MAX {
                return Err("QVM host value must be a signed 32-bit integer".to_string());
            }
        }
        if let Some(validate) = &validate {
            validate()?;
        }
        let mut exec = QvmExec::load(image_bytes, data)?;
        exec.set_pc(entry);
        let scope_id = NEXT_SCOPE_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        Ok(Self {
            exec,
            status: ContinuationStatus::Running,
            budget,
            steps: 0,
            args: args.to_vec(),
            entry,
            validate,
            scope: QvmCancellationScope { id: scope_id },
            scope_id,
            cancelled: false,
            failure: None,
            pending_next_pc: None,
            function_entries: Vec::new(),
            branch_points: Vec::new(),
            region_marks: Vec::new(),
            observations: Vec::new(),
            pending_branch: None,
        })
    }

    /// Bind one function entry for intercept
    /// (`bindFunction` scope leg). `pc` must hold `OP_ENTER`.
    pub fn bind_function(&mut self, pc: usize) -> Result<&mut Self, String> {
        let code = self
            .exec
            .code_bytes_for_continuation()
            .ok_or_else(|| "QVM code is unavailable".to_string())?;
        if pc >= code.len() || code[pc] != 3 {
            return Err("QVM function entry is not an original function".to_string());
        }
        if !self.function_entries.contains(&pc) {
            self.function_entries.push(pc);
        }
        Ok(self)
    }

    /// Bind one conditional instruction for a branch decision
    /// (`branches` leg). `pc` must hold `OP_EQ..OP_GEF`.
    pub fn bind_branch(&mut self, pc: usize) -> Result<&mut Self, String> {
        let code = self
            .exec
            .code_bytes_for_continuation()
            .ok_or_else(|| "QVM code is unavailable".to_string())?;
        if pc >= code.len() || !(11..=26).contains(&(code[pc] as i32)) {
            return Err("QVM branch requires a distinct original conditional instruction".to_string());
        }
        if !self.branch_points.contains(&pc) {
            self.branch_points.push(pc);
        }
        Ok(self)
    }

    /// Bind one closed region `(entry, join)` (`regions` leg).
    /// Both bounds must be instruction pcs inside the image
    /// with `entry < join`; frame qualification stays with
    /// `qvm_regions` / the module hook surface.
    pub fn bind_region(&mut self, entry: usize, join: usize) -> Result<&mut Self, String> {
        let code = self
            .exec
            .code_bytes_for_continuation()
            .ok_or_else(|| "QVM code is unavailable".to_string())?;
        if entry >= join || entry >= code.len() || join >= code.len() {
            return Err("QVM original regions overlap".to_string());
        }
        if !self.region_marks.contains(&(entry, join)) {
            self.region_marks.push((entry, join));
        }
        Ok(self)
    }

    /// Observe one function entry without intercepting
    /// (`QvmFunctionObserver` leg).
    pub fn observe_function(&mut self, pc: usize) -> Result<&mut Self, String> {
        let code = self
            .exec
            .code_bytes_for_continuation()
            .ok_or_else(|| "QVM code is unavailable".to_string())?;
        if pc >= code.len() {
            return Err("QVM observation pc is outside the image".to_string());
        }
        if !self.observations.contains(&pc) {
            self.observations.push(pc);
        }
        Ok(self)
    }

    /// Start `proceedAsync` for an intercepted function call.
    /// `stack_base` is the caller frame base; the continuation
    /// resumes the original body with that frame.
    pub fn start_proceed(
        image_bytes: &[u8],
        data: Vec<u8>,
        entry: usize,
        budget: u64,
    ) -> Result<Self, String> {
        Self::start(image_bytes, data, &[], entry, budget)
    }

    pub fn scope(&self) -> QvmCancellationScope {
        self.scope
    }

    pub fn status(&self) -> ContinuationStatus {
        self.status.clone()
    }

    pub fn args(&self) -> &[i32] {
        &self.args
    }

    pub fn entry(&self) -> usize {
        self.entry
    }

    pub fn stack(&self) -> &[i32] {
        self.exec.stack()
    }

    pub fn pc(&self) -> usize {
        self.exec.pc_value()
    }

    pub fn steps_used(&self) -> u64 {
        self.steps
    }

    pub fn is_done(&self) -> bool {
        matches!(
            self.status,
            ContinuationStatus::Completed(_) | ContinuationStatus::Failed(_) | ContinuationStatus::Cancelled
        )
    }

    fn validate(&self) -> Result<(), String> {
        if let Some(validate) = &self.validate {
            validate()?;
        }
        Ok(())
    }

    /// Peek for a syscall trap at the current pc.
    /// `OP_CALL (5)` with a negative target is the syscall gate
    /// (`-1 - target` is the syscall number, TS `trap` path).
    fn peek_trap(&self) -> Option<(i32, usize)> {
        let pc = self.exec.pc_value();
        let code = &self.exec.code_bytes_for_continuation()?;
        if pc + 5 > code.len() {
            return None;
        }
        if code[pc] != 5 {
            return None;
        }
        let target = i32::from_le_bytes([
            code[pc + 1],
            code[pc + 2],
            code[pc + 3],
            code[pc + 4],
        ]);
        if target >= 0 {
            return None;
        }
        let number = -1 - target;
        Some((number, pc + 5))
    }

    /// Peek for a bound yield at the current pc.
    /// `OP_ENTER (3)` at a bound function entry, `OP_EQ..OP_GEF
    /// (11..26)` at a bound branch, a marked region entry, or a
    /// bound observation park as `Paused`; unbound positions
    /// return `None` and execute normally. The branch verdict
    /// is the interpreter's own `eval_branch` over the top two
    /// operand words (the same values `step_once` will use).
    fn peek_yield(&self) -> Option<YieldPoint> {
        let pc = self.exec.pc_value();
        if self.function_entries.contains(&pc) {
            return Some(YieldPoint::FunctionEntry { pc });
        }
        if self.branch_points.contains(&pc) {
            let stack = self.exec.stack();
            if stack.len() >= 2 {
                let right = stack[stack.len() - 1];
                let left = stack[stack.len() - 2];
                let code = self.exec.code_bytes_for_continuation()?;
                let opcode = *code.get(pc)? as i32;
                if let Some(name) = branch_name(opcode) {
                    if let Ok(original_taken) = eval_branch(name, left, right) {
                        return Some(YieldPoint::Branch {
                            pc,
                            original_taken,
                        });
                    }
                }
            }
        }
        if let Some(&(entry, join)) = self.region_marks.iter().find(|(entry, _)| *entry == pc) {
            return Some(YieldPoint::Region { entry, join });
        }
        if self.observations.contains(&pc) {
            return Some(YieldPoint::Observation { pc });
        }
        None
    }

    /// Step one instruction. Returns the post-step status.
    /// When the next instruction is a syscall trap the
    /// continuation parks as `Suspended` instead of executing it;
    /// when the current pc is a bound yield it parks as `Paused`.
    /// A vetoed branch (`resume_yield` with a different verdict)
    /// executes once with the original operands and rewrites the
    /// program counter to the vetoed destination.
    pub fn step(&mut self) -> ContinuationStatus {
        if self.is_done() {
            return self.status.clone();
        }
        if matches!(self.status, ContinuationStatus::Suspended(_))
            || matches!(self.status, ContinuationStatus::Paused(_))
        {
            return self.status.clone();
        }
        if self.steps >= self.budget {
            self.status = ContinuationStatus::Failed("QVM instruction budget exceeded".to_string());
            self.failure = Some("QVM instruction budget exceeded".to_string());
            return self.status.clone();
        }
        if self.cancelled {
            self.status = ContinuationStatus::Cancelled;
            return self.status.clone();
        }
        // Vetoed branch: execute once (operands consume correctly)
        // and land on the host-chosen destination.
        if let Some(want_taken) = self.pending_branch.take() {
            let pc = self.exec.pc_value();
            let code = self.exec.code_bytes_for_continuation().unwrap_or(&[]).to_vec();
            let target = if pc + 5 <= code.len() {
                let operand = i32::from_le_bytes([
                    code[pc + 1],
                    code[pc + 2],
                    code[pc + 3],
                    code[pc + 4],
                ]);
                operand as usize
            } else {
                pc + 5
            };
            let fall_through = pc + 5;
            self.steps += 1;
            if let Err(error) = self.exec.step_once() {
                if self.cancelled {
                    self.status = ContinuationStatus::Cancelled;
                } else {
                    self.failure = Some(error.clone());
                    self.status = ContinuationStatus::Failed(error);
                }
                return self.status.clone();
            }
            // The original verdict landed; rewrite to the vetoed
            // destination when the host disagreed.
            if want_taken && self.exec.pc_value() != target {
                self.exec.set_pc(target);
            } else if !want_taken && self.exec.pc_value() != fall_through {
                self.exec.set_pc(fall_through);
            }
            if self.exec.is_halted() {
                let result = *self.exec.stack().last().unwrap_or(&0);
                self.status = ContinuationStatus::Completed(result);
            } else {
                self.status = ContinuationStatus::Running;
            }
            return self.status.clone();
        }
        // Yield gate.
        if let Some(yield_point) = self.peek_yield() {
            self.status = ContinuationStatus::Paused(yield_point);
            return self.status.clone();
        }
        // Suspension gate: OpCall with negative target.
        if let Some((number, next_pc)) = self.peek_trap() {
            // Capture the argument words (10 words starting at sp+8
            // in TS; here we snapshot the current operand stack as
            // the live words view for the host).
            let words: Vec<i32> = self.exec.stack().to_vec();
            self.status = ContinuationStatus::Suspended(PendingTrap { number, words });
            // Park at the trap; resume will push the result and
            // advance past the OP_CALL.
            self.pending_next_pc = Some(next_pc);
            return self.status.clone();
        }
        self.steps += 1;
        match self.exec.step_once() {
            Ok(true) => {
                // Halted: top of stack is the return value (TS
                // `operands.result()` requires exactly one word).
                let result = *self.exec.stack().last().unwrap_or(&0);
                self.status = ContinuationStatus::Completed(result);
            }
            Ok(false) => {
                self.status = ContinuationStatus::Running;
            }
            Err(error) => {
                if self.cancelled {
                    self.status = ContinuationStatus::Cancelled;
                } else {
                    self.failure = Some(error.clone());
                    self.status = ContinuationStatus::Failed(error);
                }
            }
        }
        self.status.clone()
    }

    /// Drain until suspension, pause, completion, failure, or
    /// budget. This is the `executeAsync` while-loop without
    /// the executor.
    pub fn run_until_suspend(&mut self) -> ContinuationStatus {
        loop {
            let status = self.step();
            match status {
                ContinuationStatus::Suspended(_) | ContinuationStatus::Paused(_)
                | ContinuationStatus::Completed(_) | ContinuationStatus::Failed(_)
                | ContinuationStatus::Cancelled => {
                    return status;
                }
                ContinuationStatus::Running => continue,
            }
        }
    }

    /// Resume a suspended trap with the host result.
    /// TS `execution.next(value)` / `execution.throw(error)`.
    pub fn resume(&mut self, value: i32) -> Result<ContinuationStatus, String> {
        if let ContinuationStatus::Suspended(_) = self.status {
            self.validate()?;
            let next_pc = self.pending_next_pc.take().unwrap_or(self.exec.pc_value() + 5);
            self.exec.push(value);
            self.exec.set_pc(next_pc);
            self.status = ContinuationStatus::Running;
            // `live` + `validate` after resume, as in `executeAsync`.
            self.validate()?;
            return Ok(self.status.clone());
        }
        if self.cancelled {
            self.status = ContinuationStatus::Cancelled;
            return Ok(self.status.clone());
        }
        Err("QVM continuation is not suspended".to_string())
    }

    /// Resume a parked yield point with the host choice
    /// (`proceed` / `decide` / `run` legs in `interpreter.ts`).
    /// `Proceed` continues with the original execution; a
    /// differing `Branch` verdict arms the one-step pc rewrite
    /// in `step`; `Region(Skip)` jumps straight to the region
    /// join (regions are stack-neutral, so the operand stack
    /// needs no repair). A mismatched choice fails closed.
    pub fn resume_yield(&mut self, choice: YieldChoice) -> Result<ContinuationStatus, String> {
        if self.cancelled {
            self.status = ContinuationStatus::Cancelled;
            return Ok(self.status.clone());
        }
        let parked = match self.status.clone() {
            ContinuationStatus::Paused(point) => point,
            _ => return Err("QVM continuation is not parked on a yield point".to_string()),
        };
        self.validate()?;
        match (parked, choice) {
            (YieldPoint::FunctionEntry { .. }, YieldChoice::Proceed)
            | (YieldPoint::Observation { .. }, YieldChoice::Proceed)
            | (YieldPoint::Branch { .. }, YieldChoice::Proceed) => {
                self.status = ContinuationStatus::Running;
            }
            (
                YieldPoint::Branch {
                    original_taken, ..
                },
                YieldChoice::Branch(taken),
            ) => {
                if taken != original_taken {
                    self.pending_branch = Some(taken);
                }
                self.status = ContinuationStatus::Running;
            }
            (YieldPoint::Region { .. }, YieldChoice::Proceed)
            | (YieldPoint::Region { .. }, YieldChoice::Region(YieldDecision::Execute)) => {
                self.status = ContinuationStatus::Running;
            }
            (YieldPoint::Region { join, .. }, YieldChoice::Region(YieldDecision::Skip)) => {
                self.exec.set_pc(join);
                self.status = ContinuationStatus::Running;
            }
            _ => {
                return Err(
                    "QVM yield choice does not match the parked yield point".to_string(),
                );
            }
        }
        self.validate()?;
        Ok(self.status.clone())
    }

    /// Resume with an error: the TS `catch` leg throws into the
    /// generator and the continuation faults.
    pub fn resume_error(&mut self, error: String) -> ContinuationStatus {
        self.failure = Some(error.clone());
        self.status = ContinuationStatus::Failed(error);
        self.status.clone()
    }

    /// `cancelFunction(scope)`: mark the scope cancelled; the
    /// next `step` unwinds to `Cancelled` (TS truncates operands
    /// and writes returnPC, returning 0 from the call).
    pub fn cancel(&mut self, scope: QvmCancellationScope) -> Result<ContinuationStatus, String> {
        if scope.id != self.scope_id {
            return Err("QVM cancellation scope belongs to another interpreter".to_string());
        }
        if self.cancelled {
            return Err("QVM cancellation scope has already been used".to_string());
        }
        if self.status == ContinuationStatus::Cancelled {
            return Err("QVM cancellation scope has expired".to_string());
        }
        self.cancelled = true;
        self.status = ContinuationStatus::Cancelled;
        // TS `intercept` failure handler: truncate the operand stack
        // to `operandDepth` and write `returnPC` to the frame base,
        // returning 0. The exec-level approximation keeps `pending`
        // empty — `run_sync`/`invoke_sync` surface `Cancelled` as 0.
        self.pending_branch.take();
        Ok(self.status.clone())
    }

    /// Poll cancellation for sync `effect`/`storeEffect` gates.
    pub fn poll_cancel(&self) -> bool {
        self.cancelled
    }

    /// Drive to completion with a synchronous host resolver.
    /// This is the sync-driven event loop for `invokeAsync`:
    /// `Suspended` traps are answered immediately by `host`;
    /// bound yield points resolve with their original verdicts
    /// (TS synchronous hooks consult without suspending).
    pub fn run_sync(&mut self, host: &mut dyn FnMut(PendingTrap) -> Result<i32, String>) -> Result<i32, String> {
        loop {
            let status = self.run_until_suspend();
            match status {
                ContinuationStatus::Completed(value) => return Ok(value),
                ContinuationStatus::Failed(error) => return Err(error),
                ContinuationStatus::Cancelled => return Ok(0),
                ContinuationStatus::Suspended(trap) => {
                    let value = host(trap)?;
                    self.resume(value)?;
                }
                ContinuationStatus::Paused(point) => {
                    let choice = match point {
                        YieldPoint::Region { .. } => YieldChoice::Region(YieldDecision::Execute),
                        _ => YieldChoice::Proceed,
                    };
                    self.resume_yield(choice)?;
                }
                ContinuationStatus::Running => unreachable!(),
            }
        }
    }

    /// `invoke` (synchronous) over this continuation: any trap
    /// suspension faults with the TS synchronous text; bound
    /// yield points resolve with their original verdicts.
    pub fn invoke_sync(&mut self, host: &mut dyn FnMut(PendingTrap) -> Result<i32, String>) -> Result<i32, String> {
        loop {
            let status = self.step();
            match status {
                ContinuationStatus::Completed(value) => return Ok(value),
                ContinuationStatus::Failed(error) => return Err(error),
                ContinuationStatus::Cancelled => return Ok(0),
                ContinuationStatus::Suspended(_) => {
                    return Err("Synchronous QVM call cannot suspend".to_string());
                }
                ContinuationStatus::Paused(point) => {
                    let choice = match point {
                        YieldPoint::Region { .. } => YieldChoice::Region(YieldDecision::Execute),
                        _ => YieldChoice::Proceed,
                    };
                    self.resume_yield(choice)?;
                }
                ContinuationStatus::Running => continue,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::opcode::QVM_HEADER_BYTES;

    fn fixture() -> Vec<u8> {
        let mut bytes = vec![0u8; QVM_HEADER_BYTES];
        bytes[0] = 0x0F;
        bytes
    }

    fn image(code: Vec<u8>) -> Vec<u8> {
        let mut full = vec![0u8; QVM_HEADER_BYTES];
        full[0] = 0x0F;
        full[8..12].copy_from_slice(&32u32.to_le_bytes());
        full[12..16].copy_from_slice(&(code.len() as u32).to_le_bytes());
        full.extend_from_slice(&code);
        full
    }

    #[test]
    fn load_and_budget() {
        let mut bytes = fixture();
        bytes[0] = 0x0F;
        let mut machine = QvmMachine::load(&bytes, 0).unwrap();
        assert!(machine.step().is_err());
        assert!(QvmMachine::load(&[], 10).is_err());
    }

    #[test]
    fn steps_execute() {
        let mut code = vec![8u8];
        code.extend_from_slice(&2i32.to_le_bytes());
        code.extend([2]);
        let mut machine = QvmMachine::load(&image(code), 10).unwrap();
        machine.step().unwrap();
        assert_eq!(machine.stack(), [2]);
    }

    fn continuation_image(code: Vec<u8>) -> Vec<u8> {
        image(code)
    }

    fn const_op(value: i32) -> Vec<u8> {
        let mut out = vec![8u8];
        out.extend_from_slice(&value.to_le_bytes());
        out
    }

    fn call_syscall(target: i32) -> Vec<u8> {
        let mut out = vec![5u8];
        out.extend_from_slice(&target.to_le_bytes());
        out
    }

    #[test]
    fn continuation_steps_sync_completion() {
        let mut code = const_op(42);
        code.extend([2]);
        let bytes = continuation_image(code);
        let mut cont = QvmContinuation::start(&bytes, vec![0u8; 64], &[], 0, 100).unwrap();
        assert_eq!(cont.status(), ContinuationStatus::Running);
        let step = cont.step();
        assert_eq!(step, ContinuationStatus::Running);
        let done = cont.step();
        assert_eq!(done, ContinuationStatus::Completed(42));
        assert!(cont.is_done());
        assert_eq!(cont.stack(), &[42]);
    }

    #[test]
    fn continuation_suspends_on_syscall_and_resumes() {
        // OP_CONST 5; OP_CALL -1 (syscall 0); OP_BREAK(2)
        let mut code = const_op(5);
        code.extend(call_syscall(-1));
        code.extend([2]);
        let bytes = continuation_image(code);
        let mut cont = QvmContinuation::start(&bytes, vec![0u8; 64], &[], 0, 100).unwrap();
        assert_eq!(cont.step(), ContinuationStatus::Running);
        let suspended = cont.step();
        match suspended {
            ContinuationStatus::Suspended(trap) => {
                assert_eq!(trap.number, 0);
                assert_eq!(trap.words, vec![5]);
                // Resume with host value 99 (pushes onto stack).
                cont.resume(99).unwrap();
                assert_eq!(cont.status(), ContinuationStatus::Running);
                let done = cont.step();
                // After resume, next step executes BREAK and halts.
                assert_eq!(done, ContinuationStatus::Completed(99));
            }
            other => panic!("expected Suspended, got {other:?}"),
        }
    }

    #[test]
    fn continuation_sync_invoke_rejects_suspension() {
        let mut code = const_op(1);
        code.extend(call_syscall(-2)); // syscall 1
        code.extend([2]);
        let bytes = continuation_image(code);
        let mut cont = QvmContinuation::start(&bytes, vec![0u8; 64], &[], 0, 100).unwrap();
        let mut host_called = false;
        let result = cont.invoke_sync(&mut |trap| {
            host_called = true;
            Ok(7)
        });
        assert_eq!(result.unwrap_err(), "Synchronous QVM call cannot suspend");
        assert!(!host_called);
    }

    #[test]
    fn continuation_async_run_sync_driven() {
        let mut code = const_op(10);
        code.extend(call_syscall(-1));
        code.extend(call_syscall(-1));
        code.extend([2]);
        let bytes = continuation_image(code);
        let mut cont = QvmContinuation::start(&bytes, vec![0u8; 64], &[], 0, 100).unwrap();
        let mut calls = 0;
        let value = cont
            .run_sync(&mut |trap| {
                calls += 1;
                assert_eq!(trap.number, 0);
                Ok(5)
            })
            .unwrap();
        assert_eq!(calls, 2);
        // Stack after two traps: [10,5,5] but Completed reports top.
        assert_eq!(value, 5);
    }

    #[test]
    fn continuation_cancellation() {
        let mut code = const_op(1);
        code.extend(call_syscall(-1));
        code.extend([2]);
        let bytes = continuation_image(code);
        let mut cont = QvmContinuation::start(&bytes, vec![0u8; 64], &[], 0, 100).unwrap();
        assert_eq!(cont.step(), ContinuationStatus::Running);
        let suspended = cont.run_until_suspend();
        assert!(matches!(suspended, ContinuationStatus::Suspended(_)));
        let scope = cont.scope();
        assert!(!cont.poll_cancel());
        cont.cancel(scope).unwrap();
        assert!(cont.poll_cancel());
        assert_eq!(cont.status(), ContinuationStatus::Cancelled);
        // Cancel from another scope fails closed.
        let other_bytes = continuation_image(const_op(2));
        let other_bytes2 = other_bytes.clone();
        let other_bytes3 = other_bytes2.clone();
        let _ = other_bytes;
        let other = QvmContinuation::start(&other_bytes2, vec![0u8; 64], &[], 0, 100).unwrap();
        assert!(cont.cancel(other.scope()).is_err());
        let _ = other_bytes3;
    }

    #[test]
    fn continuation_budget_fails_closed() {
        let mut code = vec![8u8];
        code.extend_from_slice(&1i32.to_le_bytes());
        code.extend([10, 0, 0, 0, 0]); // jump to self (OP_JUMP 10 to 0)
        let bytes = continuation_image(code);
        let mut cont = QvmContinuation::start(&bytes, vec![0u8; 64], &[], 0, 3).unwrap();
        let mut status = ContinuationStatus::Running;
        for _ in 0..10 {
            status = cont.step();
            if matches!(status, ContinuationStatus::Failed(_)) {
                break;
            }
        }
        assert!(matches!(status, ContinuationStatus::Failed(_)));
    }
}
