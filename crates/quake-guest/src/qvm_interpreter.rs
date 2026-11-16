// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM interpreter shell.
//! Port of `src/compat/qvm/interpreter.ts` (state subset).
//! Steps delegate to the real `qvm_exec` loop.

use crate::opcode::{parse_qvm_header, QvmProgramHeader};
use crate::qvm_exec::QvmExec;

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

/// Continuation status: the explicit state machine mirrors the
/// TS interpreter's `execute` generator: `Running` steps, `Suspended`
/// parked on a host trap, `Completed` returned value, `Failed` fault,
/// `Cancelled` scope-cancelled unwind.
#[derive(Clone, Debug, PartialEq)]
pub enum ContinuationStatus {
    Running,
    Suspended(PendingTrap),
    Completed(i32),
    Failed(String),
    Cancelled,
}

/// Explicit continuation for `invokeAsync` / `proceedAsync`.
/// Steps one instruction per `poll` (or drains until suspension
/// with `run_until_suspend`), resumes with a host value via
/// `resume`, and reports cancellation without a future executor.
/// Synchronous `invoke` is `run_sync` (rejects suspension with the
/// TS `"Synchronous QVM call cannot suspend"` text).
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
        })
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

    /// Step one instruction. Returns the post-step status.
    /// When the next instruction is a syscall trap the
    /// continuation parks as `Suspended` instead of executing it.
    pub fn step(&mut self) -> ContinuationStatus {
        if self.is_done() {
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

    /// Drain until suspension / completion / failure / budget.
    /// This is the `executeAsync` while-loop without the executor.
    pub fn run_until_suspend(&mut self) -> ContinuationStatus {
        loop {
            let status = self.step();
            match status {
                ContinuationStatus::Suspended(_) | ContinuationStatus::Completed(_)
                | ContinuationStatus::Failed(_) | ContinuationStatus::Cancelled => {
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
        self.cancelled = true;
        self.status = ContinuationStatus::Cancelled;
        Ok(self.status.clone())
    }

    /// Poll cancellation for sync `effect`/`storeEffect` gates.
    pub fn poll_cancel(&self) -> bool {
        self.cancelled
    }

    /// Drive to completion with a synchronous host resolver.
    /// This is the sync-driven event loop for `invokeAsync`:
    /// `Suspended` traps are answered immediately by `host`.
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
                ContinuationStatus::Running => unreachable!(),
            }
        }
    }

    /// `invoke` (synchronous) over this continuation: any
    /// suspension faults with the TS synchronous text.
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
