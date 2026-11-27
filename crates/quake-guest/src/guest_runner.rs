// SPDX-License-Identifier: GPL-2.0-or-later
//! Guest call runner and host callback table.
//! Port of `GuestCallbackTable` in `guest/core/callbacks.ts` and
//! `GuestCallRunner` in `guest/abi/runner.ts`.
//!
//! The TS runner is generator-driven so `invokeAsync` can await host
//! futures and `invokeLoading` can yield frames. Rust has no future
//! executor, so the async remainder is an explicit resumable state
//! machine: `GuestCallContinuation` polls with `step`, parks on
//! `Host` suspensions (the `{kind:"host", completion}` yield) and
//! `Slice` suspensions (the `{kind:"slice"}` yield), and resumes
//! with `resume_host` (`steps.next(completed)` / `steps.throw(error)`)
//! and `run_frame` (`await nextFrame()`). The synchronous `invoke`,
//! `invoke_async`, and `invoke_loading` entry points keep their exact
//! behavior and share only the per-iteration `drive_iteration` step
//! with the continuation. Guest memory is addressed by flat byte
//! offsets (`X87Memory`), matching the CPU engines; module identity
//! is the runner's module string.
//!
//! NEEDS-LIB-REGISTRATION: add `pub mod guest_runner;` to `lib.rs`.

use std::collections::HashMap;
use std::rc::Rc;
use std::time::Instant;

use quake_contracts::execution::{
    GuestCallResult, GuestCallValue, GuestExecutionStop, GuestValueLayout,
};

use crate::abi_adapter::{x86_abi_arguments, x86_abi_enter, x86_abi_leave, x86_abi_return_value};
use crate::abi_plan::{build_call_plan, AbiCallPlan, CallAbiKind, GuestCallSignature};
use crate::abi_snapshot::{capture_processor_state, restore_processor_state, AbiProcessorSnapshot};
use crate::guest_regs::ProcessorState;
use crate::x87::X87Memory;

/// CPU drive seam (`GuestCpu.run`): execute up to `budget`
/// instructions, stopping at `return_address` with a return stop.
pub trait GuestCpuDrive {
    fn run(
        &mut self,
        state: &mut ProcessorState,
        budget: u64,
        return_address: u64,
        memory: &mut dyn X87Memory,
    ) -> GuestExecutionStop;
}

impl<F> GuestCpuDrive for F
where
    F: FnMut(&mut ProcessorState, u64, u64, &mut dyn X87Memory) -> GuestExecutionStop,
{
    fn run(
        &mut self,
        state: &mut ProcessorState,
        budget: u64,
        return_address: u64,
        memory: &mut dyn X87Memory,
    ) -> GuestExecutionStop {
        (self)(state, budget, return_address, memory)
    }
}

/// Host callback context (`GuestCallContext` callback arm).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallbackContext {
    /// Owning guest module id.
    pub module: String,
    /// Trap address for host callbacks (`None` for the direct call).
    pub callback_address: Option<u64>,
}

/// Synchronous host callback invocation. `RunnerScope` reborrows the
/// active drive so host code can perform nested guest calls.
pub trait HostCallbackInvoke {
    fn host_call(
        &self,
        scope: &mut RunnerScope<'_>,
        context: &CallbackContext,
        arguments: &[GuestCallValue],
    ) -> Result<GuestCallResult, String>;
}

impl<F> HostCallbackInvoke for F
where
    F: Fn(
        &mut RunnerScope<'_>,
        &CallbackContext,
        &[GuestCallValue],
    ) -> Result<GuestCallResult, String>,
{
    fn host_call(
        &self,
        scope: &mut RunnerScope<'_>,
        context: &CallbackContext,
        arguments: &[GuestCallValue],
    ) -> Result<GuestCallResult, String> {
        (self)(scope, context, arguments)
    }
}

pub type HostInvoke = Rc<dyn HostCallbackInvoke>;

/// `GuestHostCallback` in `guest/core/contracts.ts`.
#[derive(Clone)]
pub struct GuestHostCallback {
    pub id: String,
    #[allow(dead_code)]
    pub signature: GuestCallSignature,
    pub invoke: HostInvoke,
}

impl std::fmt::Debug for GuestHostCallback {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GuestHostCallback")
            .field("id", &self.id)
            .field("signature", &self.signature)
            .finish()
    }
}

/// `GuestCallStopped` in `guest/abi/runner.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct GuestCallStopped {
    pub stop: GuestExecutionStop,
    pub module: String,
}

pub fn stopped_kind(stop: &GuestExecutionStop) -> &'static str {
    match stop {
        GuestExecutionStop::Budget { .. } => "budget",
        GuestExecutionStop::Return { .. } => "return",
        GuestExecutionStop::HostCall { .. } => "host-call",
        GuestExecutionStop::Halt { .. } => "halt",
        GuestExecutionStop::Exception { .. } => "exception",
        GuestExecutionStop::Unsupported { .. } => "unsupported",
    }
}

impl std::fmt::Display for GuestCallStopped {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.stop {
            GuestExecutionStop::Exception { exception, .. } => {
                write!(f, "Guest call stopped: exception: {exception:?}")
            }
            GuestExecutionStop::Unsupported { instruction, .. } => {
                write!(f, "Guest call stopped: unsupported: {instruction:?}")
            }
            stop => write!(f, "Guest call stopped: {}", stopped_kind(stop)),
        }
    }
}

impl std::error::Error for GuestCallStopped {}

/// One guest call request (`GuestCallRequest`).
#[derive(Clone, Debug)]
pub struct GuestCallRequest {
    pub module: String,
    pub target: u64,
    pub signature: GuestCallSignature,
    pub arguments: Vec<GuestCallValue>,
    pub instruction_budget: u64,
}

/// `sameSignature` in `guest/core/callbacks.ts`. TS compares scalar
/// identity plus aggregate layout identity; Rust compares by value.
fn same_signature(left: &GuestCallSignature, right: &GuestCallSignature) -> bool {
    left.abi == right.abi
        && left.variadic == right.variadic
        && left.parameters == right.parameters
        && left.result == right.result
}

#[derive(Clone)]
struct CallbackEntry {
    id: String,
    byte_offset: u64,
    signature: GuestCallSignature,
    callback: Option<GuestHostCallback>,
}

#[derive(Clone)]
struct AddressEntry {
    id: String,
    #[allow(dead_code)]
    byte_offset: u64,
    #[allow(dead_code)]
    signature: GuestCallSignature,
    callback: Option<GuestHostCallback>,
    accepts: Option<Rc<dyn Fn() -> bool>>,
}

/// Saved callback (`SavedHostCallbackAddress`).
#[derive(Clone, Debug, PartialEq)]
pub struct SavedHostCallbackAddress {
    pub id: String,
    pub byte_offset: u64,
    pub signature: GuestCallSignature,
    /// `bound` or `unbound` (`GuestCallbackTable.checkpoint`).
    pub binding: String,
}

/// `GuestCallbackTable` in `guest/core/callbacks.ts`.
pub struct GuestCallbackTable {
    pointer_bytes: i64,
    by_id: HashMap<String, CallbackEntry>,
    by_address: HashMap<u64, String>,
    entry_only: HashMap<u64, AddressEntry>,
    observers: HashMap<u64, Vec<(u64, Rc<dyn Fn()>)>>,
    next_observer: u64,
    entry_revision: u64,
    trap_cursor: u64,
}

impl GuestCallbackTable {
    pub fn new(pointer_bytes: i64, trap_base: u64) -> Self {
        Self {
            pointer_bytes,
            by_id: HashMap::new(),
            by_address: HashMap::new(),
            entry_only: HashMap::new(),
            observers: HashMap::new(),
            next_observer: 1,
            entry_revision: 0,
            trap_cursor: trap_base,
        }
    }

    pub fn pointer_bytes(&self) -> i64 {
        self.pointer_bytes
    }

    pub fn entry_revision(&self) -> u64 {
        self.entry_revision
    }

    fn changed_entries(&mut self) {
        self.entry_revision += 1;
    }

    pub fn instruction_unhooked(&self, byte_offset: u64) -> bool {
        !self.by_address.contains_key(&byte_offset)
            && !self.entry_only.contains_key(&byte_offset)
            && !self.observers.contains_key(&byte_offset)
    }

    /// Host-owned native entry hooks leave instruction bytes untouched.
    pub fn bind_entry(
        &mut self,
        address: u64,
        callback: GuestHostCallback,
        accepts: Rc<dyn Fn() -> bool>,
    ) -> Result<(), String> {
        if callback.signature.abi.pointer_bytes() != self.pointer_bytes
            || self.by_address.contains_key(&address)
            || self.entry_only.contains_key(&address)
        {
            return Err("Invalid or occupied native callback entry".to_string());
        }
        self.entry_only.insert(
            address,
            AddressEntry {
                id: callback.id.clone(),
                byte_offset: address,
                signature: callback.signature.clone(),
                callback: Some(callback),
                accepts: Some(accepts),
            },
        );
        self.changed_entries();
        Ok(())
    }

    pub fn unbind_entry(&mut self, address: u64) {
        if self.entry_only.remove(&address).is_some() {
            self.changed_entries();
        }
    }

    pub fn observe_entry(&mut self, address: u64, before: Rc<dyn Fn()>) -> u64 {
        let registration = self.next_observer;
        self.next_observer += 1;
        self.observers
            .entry(address)
            .or_default()
            .push((registration, before));
        self.changed_entries();
        registration
    }

    pub fn unobserve(&mut self, address: u64, registration: u64) -> bool {
        let removed = {
            let Some(list) = self.observers.get_mut(&address) else {
                return false;
            };
            let before = list.len();
            list.retain(|(id, _)| *id != registration);
            list.len() != before
        };
        if removed {
            self.changed_entries();
        }
        if self
            .observers
            .get(&address)
            .is_some_and(|list| list.is_empty())
        {
            self.observers.remove(&address);
        }
        removed
    }

    /// Called once at instruction entry; notifies observers and
    /// reports whether a bound trap answers here.
    pub fn enter(&self, address: u64) -> Result<bool, String> {
        let pending: Vec<_> = self.observers.get(&address).cloned().unwrap_or_default();
        for (registration, observer) in pending {
            let still = self
                .observers
                .get(&address)
                .is_some_and(|list| list.iter().any(|(id, _)| *id == registration));
            if still {
                observer();
            }
        }
        Ok(self.resolve(address)?.is_some())
    }

    /// Binds a host callback at a fresh INT3 trap address.
    pub fn bind(
        &mut self,
        memory: &mut dyn X87Memory,
        callback: GuestHostCallback,
    ) -> Result<u64, String> {
        if callback.signature.abi.pointer_bytes() != self.pointer_bytes {
            return Err("Callback ABI differs from its guest address space".to_string());
        }
        if let Some(previous) = self.by_id.get(&callback.id) {
            if previous.callback.is_some() {
                return Err(format!("Callback {} is already bound", callback.id));
            }
            if !same_signature(&previous.signature, &callback.signature) {
                return Err(format!("Callback {} changed ABI or signature", callback.id));
            }
            let address = previous.byte_offset;
            let entry = self.by_id.get_mut(&callback.id).unwrap();
            entry.callback = Some(callback);
            self.changed_entries();
            return Ok(address);
        }
        let address = self.trap_cursor;
        self.trap_cursor += 16;
        memory
            .write(address, &[0xcc; 16])
            .map_err(|error| error.to_string())?;
        let callback_id = callback.id.clone();
        self.by_id.insert(
            callback_id.clone(),
            CallbackEntry {
                id: callback_id.clone(),
                byte_offset: address,
                signature: callback.signature.clone(),
                callback: Some(callback),
            },
        );
        self.by_address.insert(address, callback_id);
        self.changed_entries();
        Ok(address)
    }

    pub fn unbind(&mut self, id: &str) {
        if let Some(entry) = self.by_id.get_mut(id) {
            entry.callback = None;
            self.changed_entries();
        }
    }

    pub fn address(&self, id: &str) -> Option<u64> {
        self.by_id.get(id).map(|entry| entry.byte_offset)
    }

    pub fn has_bound_trap(&self, byte_offset: u64) -> bool {
        let Some(id) = self.by_address.get(&byte_offset) else {
            return false;
        };
        self.by_id
            .get(id)
            .is_some_and(|entry| entry.callback.is_some() && entry.byte_offset == byte_offset)
    }

    pub fn resolve(&self, address: u64) -> Result<Option<GuestHostCallback>, String> {
        if let Some(entry) = self.entry_only.get(&address) {
            if let Some(accepts) = &entry.accepts {
                if !accepts() {
                    return Ok(None);
                }
            }
            let Some(callback) = &entry.callback else {
                return Err(format!(
                    "Guest callback {} at 0x{address:x} is unbound",
                    entry.id
                ));
            };
            return Ok(Some(callback.clone()));
        }
        let Some(id) = self.by_address.get(&address) else {
            return Ok(None);
        };
        let entry = self.by_id.get(id).unwrap();
        let Some(callback) = &entry.callback else {
            return Err(format!(
                "Guest callback {} at 0x{address:x} is unbound",
                entry.id
            ));
        };
        Ok(Some(callback.clone()))
    }

    pub fn invoke(
        &self,
        scope: &mut RunnerScope<'_>,
        address: u64,
        context: &CallbackContext,
        arguments: &[GuestCallValue],
    ) -> Result<GuestCallResult, String> {
        let Some(callback) = self.resolve(address)? else {
            return Err(format!("No host callback at guest address 0x{address:x}"));
        };
        callback.invoke.host_call(scope, context, arguments)
    }

    /// `GuestCallbackTable.invokeSync` in `guest/core/callbacks.ts`:
    /// for callers that cannot wait. Rust callbacks complete
    /// synchronously, so every `invoke` result already satisfies the
    /// sync contract; callers that park on asynchronous host work use
    /// `GuestCallContinuation::resume_host` instead.
    pub fn invoke_sync(
        &self,
        scope: &mut RunnerScope<'_>,
        address: u64,
        context: &CallbackContext,
        arguments: &[GuestCallValue],
    ) -> Result<GuestCallResult, String> {
        self.invoke(scope, address, context, arguments)
    }

    pub fn checkpoint(&self) -> Vec<SavedHostCallbackAddress> {
        self.by_id
            .values()
            .map(|entry| SavedHostCallbackAddress {
                id: entry.id.clone(),
                byte_offset: entry.byte_offset,
                signature: entry.signature.clone(),
                binding: if entry.callback.is_some() {
                    "bound".to_string()
                } else {
                    "unbound".to_string()
                },
            })
            .collect()
    }

    pub fn restore(
        pointer_bytes: i64,
        saved: &[SavedHostCallbackAddress],
        resolve: &dyn Fn(&str) -> Option<GuestHostCallback>,
    ) -> Result<Self, String> {
        let mut table = Self::new(pointer_bytes, 0);
        for record in saved {
            if table.by_id.contains_key(&record.id)
                || table.by_address.contains_key(&record.byte_offset)
            {
                return Err("Duplicate restored guest callback identity or address".to_string());
            }
            if record.signature.abi.pointer_bytes() != pointer_bytes {
                return Err(
                    "Saved callback ABI differs from the restored address space".to_string()
                );
            }
            let callback = if record.binding == "bound" {
                Some(
                    resolve(&record.id)
                        .ok_or_else(|| format!("Missing restored host callback {}", record.id))?,
                )
            } else if record.binding == "unbound" {
                None
            } else {
                return Err(format!("Unknown callback binding {}", record.binding));
            };
            if let Some(callback) = &callback {
                if callback.id != record.id
                    || !same_signature(&callback.signature, &record.signature)
                {
                    return Err(format!(
                        "Restored callback {} has a different identity or signature",
                        record.id
                    ));
                }
            }
            table.trap_cursor = table.trap_cursor.max(record.byte_offset.wrapping_add(16));
            table.by_id.insert(
                record.id.clone(),
                CallbackEntry {
                    id: record.id.clone(),
                    byte_offset: record.byte_offset,
                    signature: record.signature.clone(),
                    callback,
                },
            );
            table
                .by_address
                .insert(record.byte_offset, record.id.clone());
        }
        table.changed_entries();
        Ok(table)
    }
}

/// Reborrowed drive handed to host callbacks so they can perform
/// synchronous nested guest calls.
pub struct RunnerScope<'a> {
    runner: &'a mut GuestCallRunner,
    state: &'a mut ProcessorState,
    memory: &'a mut dyn X87Memory,
    run_slice: &'a mut dyn GuestCpuDrive,
}

impl RunnerScope<'_> {
    pub fn invoke(&mut self, request: GuestCallRequest) -> Result<GuestCallResult, String> {
        GuestCallRunner::invoke(
            &mut *self.runner,
            &mut *self.state,
            &mut *self.memory,
            &mut *self.run_slice,
            request,
        )
    }

    pub fn depth(&self) -> usize {
        self.runner.depth()
    }

    /// Read a NUL-terminated string from guest memory (host callbacks
    /// such as `GetProcAddress` need argument strings).
    pub fn read_cstring(&self, address: u64, maximum: usize) -> Option<String> {
        let bytes = self.memory.copy(address, maximum).ok()?;
        let end = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len());
        Some(String::from_utf8_lossy(&bytes[..end]).into_owned())
    }

    pub fn current_context(&self) -> Option<CallbackContext> {
        self.runner.current_context()
    }

    pub fn memory(&self) -> &dyn X87Memory {
        &*self.memory
    }

    pub fn memory_mut(&mut self) -> &mut dyn X87Memory {
        &mut *self.memory
    }
}

/// Variadic layout seam (`GuestCallRunnerOptions.variadicLayouts`).
pub trait VariadicResolver {
    fn layouts(
        &self,
        callback: &GuestHostCallback,
        fixed: &[GuestCallValue],
        context: &CallbackContext,
    ) -> Vec<GuestValueLayout>;
}

impl<F> VariadicResolver for F
where
    F: Fn(&GuestHostCallback, &[GuestCallValue], &CallbackContext) -> Vec<GuestValueLayout>,
{
    fn layouts(
        &self,
        callback: &GuestHostCallback,
        fixed: &[GuestCallValue],
        context: &CallbackContext,
    ) -> Vec<GuestValueLayout> {
        (self)(callback, fixed, context)
    }
}

pub type VariadicLayouts = Rc<dyn VariadicResolver>;

/// Inline region hook: the continuation comes from the runner, so the
/// interceptor either executes the region to `join` or skips to it.
pub trait InlineHook {
    fn hook(&self, continuation: &mut InlineContinuation<'_>) -> Result<(), String>;
}

impl<F> InlineHook for F
where
    F: Fn(&mut InlineContinuation<'_>) -> Result<(), String>,
{
    fn hook(&self, continuation: &mut InlineContinuation<'_>) -> Result<(), String> {
        (self)(continuation)
    }
}

pub type InlineIntercept = Rc<dyn InlineHook>;

struct ActiveCall {
    module: String,
    remaining: u64,
}

/// Entered-call state shared by `invoke_steps` and the continuation
/// (`invokeSteps` head/tail in `guest/abi/runner.ts`).
#[derive(Clone)]
struct CallEntry {
    saved: Option<AbiProcessorSnapshot>,
    caller_stack: u64,
    caller_instruction: u64,
    entry_stack: u64,
    plan: AbiCallPlan,
}

/// Host operation parked by `drive_iteration` (`{kind:"host"}`).
#[derive(Clone)]
struct PendingHost {
    callback: GuestHostCallback,
    address: u64,
    context: CallbackContext,
    arguments: Vec<GuestCallValue>,
}

/// One `drive_iteration` outcome (`GuestCallSuspension` in
/// `guest/abi/runner.ts`).
enum DriveOutcome {
    /// Inline-region intercept, budget-slice wrap: iterate again.
    Continue,
    /// Slice budget exhausted; the caller yields a loading frame.
    Slice,
    /// A host callback is parked, not yet invoked.
    Host(PendingHost),
    /// The guest returned.
    Done,
}

/// Drive mode of a `GuestCallContinuation`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GuestCallMode {
    /// `invokeAsync`: host suspensions park for `resume_host`.
    Async,
    /// `invokeLoading`: 16,384-instruction slices park for
    /// `run_frame`; host operations complete synchronously inline.
    Loading,
}

/// Parked host operation (`{kind:"host", completion}` in
/// `guest/abi/runner.ts`): the trap address, context, and decoded
/// arguments. Serve it (deferred, framed, or inline) and deliver the
/// result with `GuestCallContinuation::resume_host`
/// (`steps.next(completed)`; `Err` is `steps.throw(error)`).
#[derive(Clone, Debug)]
pub struct GuestHostCall {
    pub address: u64,
    pub context: CallbackContext,
    pub arguments: Vec<GuestCallValue>,
}

/// `GuestCallSuspension` in `guest/abi/runner.ts` plus call
/// completion: one `GuestCallContinuation::step` outcome.
#[derive(Clone, Debug)]
pub enum GuestCallStep {
    /// Slice budget exhausted; resume with `run_frame`
    /// (`await nextFrame()`).
    Slice,
    /// Waiting for a host operation; resume with `resume_host`.
    Host(GuestHostCall),
    /// The guest returned with this value (`invokeSteps` tail).
    Completed(GuestCallResult),
    /// The call failed; the faulting processor is retained for
    /// `GuestCallRunner::recover` (TS `finally` only pops the frame).
    Failed(String),
}

/// Resumable guest call: the TS `invokeAsync` / `invokeLoading`
/// generator as an explicit poll/step state machine. Poll with
/// `step`; resume host suspensions with `resume_host`; resume slice
/// suspensions with `run_frame`. Synchronous `invoke` behavior is
/// unchanged (it still drains inline via `drive`).
///
/// Unlike the TS generator, Rust borrows make a second continuation
/// on the same runner impossible while one is parked; nested
/// synchronous calls from inside a served host callback (the
/// `RunnerScope` seam) remain legal.
pub struct GuestCallContinuation<'a> {
    runner: &'a mut GuestCallRunner,
    state: &'a mut ProcessorState,
    memory: &'a mut dyn X87Memory,
    run_slice: &'a mut dyn GuestCpuDrive,
    mode: GuestCallMode,
    signature: GuestCallSignature,
    entry: CallEntry,
    return_address: u64,
    slice: u64,
    slice_remaining: u64,
    pending_host: Option<PendingHost>,
    parked_slice: bool,
    frame_popped: bool,
    done: Option<GuestCallStep>,
}

struct InlineRegion {
    entry: u64,
    join: u64,
    #[allow(dead_code)]
    abi: CallAbiKind,
    intercept: InlineIntercept,
    executing: Vec<(usize, u64)>,
}

/// `GuestCallRunner` in `guest/abi/runner.ts`.
pub struct GuestCallRunner {
    module: String,
    pointer_bytes: i64,
    return_address: u64,
    callbacks: GuestCallbackTable,
    variadic_layouts: Option<VariadicLayouts>,
    active: Vec<ActiveCall>,
    entry_state: Option<AbiProcessorSnapshot>,
    regions: HashMap<u64, InlineRegion>,
    callback_context: Option<CallbackContext>,
    instructions_executed: u64,
    maximum_loading_slice_milliseconds: f64,
    loading_suspended: bool,
}

impl GuestCallRunner {
    pub fn new(
        module: String,
        pointer_bytes: i64,
        return_address: u64,
        callbacks: GuestCallbackTable,
        variadic_layouts: Option<VariadicLayouts>,
    ) -> Result<Self, String> {
        if callbacks.pointer_bytes() != pointer_bytes {
            return Err("Callback table and CPU use different guest memory".to_string());
        }
        if return_address == 0 {
            return Err("Guest return address is null".to_string());
        }
        Ok(Self {
            module,
            pointer_bytes,
            return_address,
            callbacks,
            variadic_layouts,
            active: Vec::new(),
            entry_state: None,
            regions: HashMap::new(),
            callback_context: None,
            instructions_executed: 0,
            maximum_loading_slice_milliseconds: 0.0,
            loading_suspended: false,
        })
    }

    pub fn depth(&self) -> usize {
        self.active.len()
    }

    pub fn instructions_executed(&self) -> u64 {
        self.instructions_executed
    }

    pub fn maximum_loading_slice_milliseconds(&self) -> f64 {
        self.maximum_loading_slice_milliseconds
    }

    pub fn current_context(&self) -> Option<CallbackContext> {
        if let Some(context) = &self.callback_context {
            return Some(context.clone());
        }
        self.active.last().map(|frame| CallbackContext {
            module: frame.module.clone(),
            callback_address: None,
        })
    }

    /// Synchronous guest call (`invoke` in `guest/abi/runner.ts`).
    pub fn invoke(
        &mut self,
        state: &mut ProcessorState,
        memory: &mut dyn X87Memory,
        run_slice: &mut dyn GuestCpuDrive,
        request: GuestCallRequest,
    ) -> Result<GuestCallResult, String> {
        if self.loading_suspended {
            return Err("Guest loading call is suspended".to_string());
        }
        self.invoke_steps(state, memory, run_slice, request, u64::MAX, None)
    }

    /// Asynchronous entry point. Rust callbacks complete synchronously,
    /// so this shares the synchronous drive; a future-callback
    /// executor remains the named remainder.
    pub fn invoke_async(
        &mut self,
        state: &mut ProcessorState,
        memory: &mut dyn X87Memory,
        run_slice: &mut dyn GuestCpuDrive,
        request: GuestCallRequest,
    ) -> Result<GuestCallResult, String> {
        if self.loading_suspended {
            return Err("Guest loading call is suspended".to_string());
        }
        self.invoke_steps(state, memory, run_slice, request, u64::MAX, None)
    }

    /// Frame-sliced loading call (`invokeLoading`). Host calls are
    /// rejected here, matching `Guest loading calls cannot await
    /// host operations`.
    pub fn invoke_loading(
        &mut self,
        state: &mut ProcessorState,
        memory: &mut dyn X87Memory,
        run_slice: &mut dyn GuestCpuDrive,
        request: GuestCallRequest,
        next_frame: &mut dyn FnMut() -> Result<(), String>,
    ) -> Result<GuestCallResult, String> {
        if self.depth() != 0 {
            return Err("Guest loading requires an idle call runner".to_string());
        }
        if self.loading_suspended {
            return Err("Guest loading call is suspended".to_string());
        }
        self.invoke_steps(state, memory, run_slice, request, 16_384, Some(next_frame))
    }

    /// Start an `invokeAsync` continuation: the generator becomes a
    /// poll/step state machine (`GuestCallContinuation`). Host
    /// suspensions park for `resume_host`; slice suspensions do not
    /// occur (`Number.MAX_SAFE_INTEGER` slice in TS).
    pub fn start_async_call<'a>(
        &'a mut self,
        state: &'a mut ProcessorState,
        memory: &'a mut dyn X87Memory,
        run_slice: &'a mut dyn GuestCpuDrive,
        request: GuestCallRequest,
    ) -> Result<GuestCallContinuation<'a>, String> {
        if self.loading_suspended {
            return Err("Guest loading call is suspended".to_string());
        }
        self.start_continuation(
            GuestCallMode::Async,
            state,
            memory,
            run_slice,
            request,
            u64::MAX,
        )
    }

    /// Start an `invokeLoading` continuation: 16,384-instruction
    /// slices park for `run_frame` (`await nextFrame()`); host
    /// operations complete synchronously inline (`Guest loading
    /// calls cannot await host operations` has no reachable Rust
    /// leg because Rust callbacks never suspend).
    pub fn start_loading_call<'a>(
        &'a mut self,
        state: &'a mut ProcessorState,
        memory: &'a mut dyn X87Memory,
        run_slice: &'a mut dyn GuestCpuDrive,
        request: GuestCallRequest,
    ) -> Result<GuestCallContinuation<'a>, String> {
        if self.depth() != 0 {
            return Err("Guest loading requires an idle call runner".to_string());
        }
        if self.loading_suspended {
            return Err("Guest loading call is suspended".to_string());
        }
        self.start_continuation(
            GuestCallMode::Loading,
            state,
            memory,
            run_slice,
            request,
            16_384,
        )
    }

    fn start_continuation<'a>(
        &'a mut self,
        mode: GuestCallMode,
        state: &'a mut ProcessorState,
        memory: &'a mut dyn X87Memory,
        run_slice: &'a mut dyn GuestCpuDrive,
        request: GuestCallRequest,
        slice: u64,
    ) -> Result<GuestCallContinuation<'a>, String> {
        let return_address = self.return_address;
        let entry = self.enter_call(state, memory, &request)?;
        Ok(GuestCallContinuation {
            runner: self,
            state,
            memory,
            run_slice,
            mode,
            signature: request.signature.clone(),
            entry,
            return_address,
            slice,
            slice_remaining: slice,
            pending_host: None,
            parked_slice: false,
            frame_popped: false,
            done: None,
        })
    }

    fn invoke_steps(
        &mut self,
        state: &mut ProcessorState,
        memory: &mut dyn X87Memory,
        run_slice: &mut dyn GuestCpuDrive,
        request: GuestCallRequest,
        slice: u64,
        next_frame: Option<&mut dyn FnMut() -> Result<(), String>>,
    ) -> Result<GuestCallResult, String> {
        let entry = self.enter_call(state, memory, &request)?;
        // Stops retain the faulting processor and memory: on a drive
        // error the entry state stays for `recover` and nothing is
        // restored (TS `finally` only pops the frame).
        let runner_return = self.return_address;
        if let Err(error) = self.drive(state, memory, run_slice, runner_return, slice, next_frame) {
            self.active.pop();
            return Err(error);
        }
        self.finish_call(state, memory, &request.signature, &entry)
    }

    /// Validate, capture, enter, and push the active frame
    /// (`invokeSteps` head in `guest/abi/runner.ts`).
    fn enter_call(
        &mut self,
        state: &mut ProcessorState,
        memory: &mut dyn X87Memory,
        request: &GuestCallRequest,
    ) -> Result<CallEntry, String> {
        if request.instruction_budget == 0 {
            return Err("Guest instruction budget must be positive".to_string());
        }
        if request.module != self.module {
            return Err("Call context belongs to a different guest module".to_string());
        }
        let enclosing_remaining = self.active.last().map(|frame| frame.remaining);
        let remaining = request
            .instruction_budget
            .min(enclosing_remaining.unwrap_or(request.instruction_budget));
        let caller_instruction = state.instruction_pointer;
        let saved = if self.active.is_empty() {
            None
        } else {
            Some(capture_processor_state(state))
        };
        let caller_stack = read_rsp(state, self.pointer_bytes)?;
        let was_outermost = self.active.is_empty();
        // TS `invokeSteps` captures the entry state before `enter` so
        // `recover()` returns to the pre-call IP/stack, not the entered
        // frame (runner.ts `invokeSteps` + `recover`).
        if was_outermost {
            self.entry_state = Some(capture_processor_state(state));
        }
        let plan = x86_abi_enter(
            state,
            memory,
            request.target,
            &request.signature,
            &request.arguments,
            self.return_address,
        )?;
        let entry_stack = read_rsp(state, self.pointer_bytes)?;
        self.active.push(ActiveCall {
            module: request.module.clone(),
            remaining,
        });
        Ok(CallEntry {
            saved,
            caller_stack,
            caller_instruction,
            entry_stack,
            plan,
        })
    }

    /// Check ABI stack cleanup, read the return value, restore the
    /// caller state, and pop the active frame (`invokeSteps` tail).
    /// On error the frame is popped and the faulting processor is
    /// retained for `recover` (TS `finally` only pops the frame).
    fn finish_call(
        &mut self,
        state: &mut ProcessorState,
        memory: &mut dyn X87Memory,
        signature: &GuestCallSignature,
        entry: &CallEntry,
    ) -> Result<GuestCallResult, String> {
        let word = signature.abi.pointer_bytes();
        let rsp = read_rsp(state, self.pointer_bytes)?;
        if rsp
            != entry
                .entry_stack
                .wrapping_add(word as u64 + entry.plan.callee_pop_bytes as u64)
        {
            self.active.pop();
            return Err("Guest returned with incorrect ABI stack cleanup".to_string());
        }
        let result = match x86_abi_return_value(state, memory, signature, &entry.plan) {
            Ok(result) => result,
            Err(error) => {
                self.active.pop();
                return Err(error);
            }
        };
        if let Some(saved) = &entry.saved {
            if let Err(error) = restore_processor_state(state, saved) {
                self.active.pop();
                return Err(error);
            }
        } else {
            if let Err(error) = write_rsp(state, self.pointer_bytes, entry.caller_stack) {
                self.active.pop();
                return Err(error);
            }
            state.instruction_pointer = entry.caller_instruction;
            self.entry_state = None;
        }
        self.active.pop();
        Ok(result)
    }

    /// Synchronous drive loop (`invoke`/`invokeAsync`/`invokeLoading`
    /// drain): iterates `drive_iteration` until return, serving
    /// `Host` suspensions inline and `Slice` suspensions with the
    /// loading frame callback. Behavior is unchanged from the
    /// pre-continuation drive; only the loop shape moved.
    fn drive(
        &mut self,
        state: &mut ProcessorState,
        memory: &mut dyn X87Memory,
        run_slice: &mut dyn GuestCpuDrive,
        return_address: u64,
        slice: u64,
        mut next_frame: Option<&mut dyn FnMut() -> Result<(), String>>,
    ) -> Result<(), String> {
        let mut slice_remaining = slice;
        loop {
            let (next, outcome) = Self::drive_iteration(
                self,
                state,
                memory,
                run_slice,
                return_address,
                slice_remaining,
            )?;
            slice_remaining = next;
            match outcome {
                DriveOutcome::Continue => continue,
                DriveOutcome::Done => return Ok(()),
                DriveOutcome::Slice => {
                    if let Some(frame) = next_frame.as_mut() {
                        self.loading_suspended = true;
                        let frame_fn: &mut dyn FnMut() -> Result<(), String> = &mut **frame;
                        let frame_result = frame_fn();
                        self.loading_suspended = false;
                        frame_result?;
                    }
                    slice_remaining = slice;
                }
                DriveOutcome::Host(pending) => {
                    self.serve_host_pending(state, memory, run_slice, &pending)?;
                }
            }
        }
    }

    /// Invoke the parked host callback and apply the ABI leave
    /// (the synchronous `runSteps` host leg).
    fn serve_host_pending(
        &mut self,
        state: &mut ProcessorState,
        memory: &mut dyn X87Memory,
        run_slice: &mut dyn GuestCpuDrive,
        pending: &PendingHost,
    ) -> Result<(), String> {
        let previous_context = self.callback_context.replace(pending.context.clone());
        let callback_result = {
            let mut scope = RunnerScope {
                runner: &mut *self,
                state: &mut *state,
                memory: &mut *memory,
                run_slice: &mut *run_slice,
            };
            pending
                .callback
                .invoke
                .host_call(&mut scope, &pending.context, &pending.arguments)
        };
        self.callback_context = previous_context;
        let host_result = callback_result?;
        let full_plan = build_call_plan(
            &pending.callback.signature,
            &pending.callback.signature.parameters,
        )?;
        x86_abi_leave(
            state,
            memory,
            &pending.callback.signature,
            &full_plan,
            &host_result,
        )
    }

    /// One bounded drive step (`runSteps` iteration in
    /// `guest/abi/runner.ts`): runs at most one CPU slice (or one
    /// inline-region intercept) and reports the suspension without
    /// serving host work. Returns the new slice remainder.
    fn drive_iteration(
        runner: &mut GuestCallRunner,
        state: &mut ProcessorState,
        memory: &mut dyn X87Memory,
        run_slice: &mut dyn GuestCpuDrive,
        return_address: u64,
        slice_remaining: u64,
    ) -> Result<(u64, DriveOutcome), String> {
        let mut slice_remaining = slice_remaining;
        let remaining = runner
            .active
            .last()
            .map(|frame| frame.remaining)
            .unwrap_or(0);
        if slice_remaining == 0 && remaining > 0 {
            return Ok((slice_remaining, DriveOutcome::Slice));
        }
        let budget = remaining.min(slice_remaining);
        if budget == 0 {
            if state.instruction_pointer == return_address {
                return Ok((slice_remaining, DriveOutcome::Done));
            }
            return Err(stopped_message(
                &GuestExecutionStop::Budget { instructions: 0 },
                &runner.module,
            ));
        }
        let started = Instant::now();
        let raw_stop = run_slice.run(state, budget, return_address, memory);
        let elapsed = started.elapsed().as_secs_f64() * 1000.0;
        if elapsed > runner.maximum_loading_slice_milliseconds {
            runner.maximum_loading_slice_milliseconds = elapsed;
        }
        let stop = if matches!(raw_stop, GuestExecutionStop::Budget { .. })
            && state.instruction_pointer == return_address
        {
            GuestExecutionStop::Return {
                instructions: stop_instructions(&raw_stop),
                byte_offset: return_address as i64,
            }
        } else {
            raw_stop
        };
        let instructions = stop_instructions(&stop);
        let frame_remaining = runner
            .active
            .last()
            .map(|frame| frame.remaining)
            .unwrap_or(0);
        if instructions > frame_remaining {
            return Err("CPU returned an invalid instruction count".to_string());
        }
        runner.instructions_executed = runner.instructions_executed.saturating_add(instructions);
        slice_remaining = slice_remaining.saturating_sub(instructions);
        for frame in &mut runner.active {
            frame.remaining = frame.remaining.saturating_sub(instructions);
        }
        match stop {
            GuestExecutionStop::Return { .. } => Ok((slice_remaining, DriveOutcome::Done)),
            GuestExecutionStop::Budget { .. }
                if runner
                    .active
                    .last()
                    .is_some_and(|frame| frame.remaining > 0)
                    && slice_remaining == 0 =>
            {
                Ok((slice_remaining, DriveOutcome::Continue))
            }
            GuestExecutionStop::HostCall { byte_offset, .. } => {
                let address = byte_offset as u64;
                if runner.regions.contains_key(&address) {
                    if runner
                        .active
                        .last()
                        .is_some_and(|frame| frame.remaining == 0)
                    {
                        return Err(stopped_message(
                            &GuestExecutionStop::Budget { instructions: 0 },
                            &runner.module,
                        ));
                    }
                    for frame in &mut runner.active {
                        frame.remaining = frame.remaining.saturating_sub(1);
                    }
                    slice_remaining = slice_remaining.saturating_sub(1);
                    runner.intercept_region(state, memory, run_slice, address)?;
                    return Ok((slice_remaining, DriveOutcome::Continue));
                }
                let Some(callback) = runner.callbacks.resolve(address)? else {
                    return Err(format!("Unknown guest callback at 0x{address:x}"));
                };
                let argument_plan =
                    build_call_plan(&callback.signature, &callback.signature.parameters)?;
                let callback_context = CallbackContext {
                    module: runner.module.clone(),
                    callback_address: Some(address),
                };
                let fixed = x86_abi_arguments(state, memory, &callback.signature, &argument_plan)?;
                let extra: Vec<GuestValueLayout> = if callback.signature.variadic {
                    let Some(resolver) = &runner.variadic_layouts else {
                        return Err("Variadic host callback requires a layout resolver".to_string());
                    };
                    resolver.layouts(&callback, &fixed, &callback_context)
                } else {
                    Vec::new()
                };
                let arguments = if extra.is_empty() {
                    fixed
                } else {
                    let mut layouts = callback.signature.parameters.clone();
                    layouts.extend(extra);
                    let full = build_call_plan(&callback.signature, &layouts)?;
                    x86_abi_arguments(state, memory, &callback.signature, &full)?
                };
                slice_remaining = slice_remaining.saturating_sub(1);
                for frame in &mut runner.active {
                    frame.remaining = frame.remaining.saturating_sub(1);
                }
                Ok((
                    slice_remaining,
                    DriveOutcome::Host(PendingHost {
                        callback,
                        address,
                        context: callback_context,
                        arguments,
                    }),
                ))
            }
            ref other => Err(stopped_message(other, &runner.module)),
        }
    }

    fn intercept_region(
        &mut self,
        state: &mut ProcessorState,
        memory: &mut dyn X87Memory,
        run_slice: &mut dyn GuestCpuDrive,
        address: u64,
    ) -> Result<(), String> {
        // Copy out the region data before taking `&mut self` below:
        // holding the map borrow across the mutable borrow fails.
        let (entry, join, intercept) = {
            let region = self
                .regions
                .get(&address)
                .ok_or_else(|| format!("Unknown guest callback at 0x{address:x}"))?;
            (region.entry, region.join, region.intercept.clone())
        };
        let stack = read_rsp(state, self.pointer_bytes)?;
        if self
            .regions
            .get(&address)
            .is_some_and(|region| region.executing.contains(&(self.active.len(), stack)))
        {
            return Err("Inline region re-entered at the same stack frame".to_string());
        }
        let depth = self.active.len();
        let mut continuation = InlineContinuation {
            runner: &mut *self,
            state: &mut *state,
            memory: &mut *memory,
            run_slice: &mut *run_slice,
            entry,
            join,
            stack,
            depth,
            open: true,
            consumed: false,
            failed: None,
        };
        let result = intercept.hook(&mut continuation);
        let failed = continuation.failed.take();
        let consumed = continuation.consumed;
        let open = continuation.open;
        drop(continuation);
        result?;
        if let Some(error) = failed {
            return Err(error);
        }
        let stack_now = read_rsp(state, self.pointer_bytes)?;
        if !consumed
            || !open
            || self.active.len() != depth
            || stack_now != stack
            || state.instruction_pointer != join
        {
            return Err("Inline interceptor did not join its source frame".to_string());
        }
        Ok(())
    }

    /// After a stopped outermost call, returns to the entry state.
    pub fn recover(&mut self, state: &mut ProcessorState) -> Result<(), String> {
        if !self.active.is_empty() {
            return Ok(());
        }
        if let Some(entry_state) = self.entry_state.take() {
            restore_processor_state(state, &entry_state)?;
        }
        Ok(())
    }

    pub fn bind_inline_region(
        &mut self,
        entry: u64,
        join: u64,
        abi: CallAbiKind,
        intercept: InlineIntercept,
        accepts: Rc<dyn Fn() -> bool>,
    ) -> Result<(), String> {
        // Occupancy check mirrors `bindInlineRegion` (entry != join,
        // no double registration). The dummy ABI callback claims the
        // trap address so `instruction_unhooked` stays false; the
        // runner intercepts before resolve, so it never runs.
        if entry == join || self.regions.contains_key(&entry) {
            return Err("Invalid or occupied inline region".to_string());
        }
        let dummy = GuestHostCallback {
            id: format!("inline:{entry:x}"),
            signature: GuestCallSignature {
                abi,
                parameters: Vec::new(),
                result: None,
                variadic: false,
            },
            invoke: Rc::new(
                |_scope: &mut RunnerScope<'_>,
                 _context: &CallbackContext,
                 _arguments: &[GuestCallValue]|
                 -> Result<GuestCallResult, String> {
                    Err("Inline region cannot be invoked as an ABI callback".to_string())
                },
            ),
        };
        self.callbacks.bind_entry(entry, dummy, accepts)?;
        self.regions.insert(
            entry,
            InlineRegion {
                entry,
                join,
                abi,
                intercept,
                executing: Vec::new(),
            },
        );
        Ok(())
    }

    pub fn unbind_inline_region(&mut self, entry: u64) {
        self.regions.remove(&entry);
        self.callbacks.unbind_entry(entry);
    }
}

impl GuestCallContinuation<'_> {
    /// Drive mode of this continuation.
    pub fn mode(&self) -> GuestCallMode {
        self.mode
    }

    /// Whether the call has completed or failed.
    pub fn is_done(&self) -> bool {
        self.done.is_some()
    }

    /// Poll one step (`steps.next()` in `guest/abi/runner.ts`):
    /// runs drive iterations until a suspension, return, or
    /// failure. Re-polling while parked returns the same
    /// suspension; resume with `resume_host` / `run_frame`.
    /// Terminal steps are sticky.
    pub fn step(&mut self) -> GuestCallStep {
        if let Some(done) = &self.done {
            return done.clone();
        }
        if let Some(pending) = &self.pending_host {
            return GuestCallStep::Host(pending.guest_host_call());
        }
        if self.parked_slice {
            return GuestCallStep::Slice;
        }
        let started = Instant::now();
        let outcome = self.drive_until_suspension();
        if self.mode == GuestCallMode::Loading {
            let elapsed = started.elapsed().as_secs_f64() * 1000.0;
            if elapsed > self.runner.maximum_loading_slice_milliseconds {
                self.runner.maximum_loading_slice_milliseconds = elapsed;
            }
        }
        outcome
    }

    /// Deliver a host operation's result (`steps.next(completed)`)
    /// and continue to the next suspension. `Err` throws the error
    /// into the call (`steps.throw(error)`) and fails it. When not
    /// parked on a host suspension, returns the current step
    /// unchanged.
    pub fn resume_host(&mut self, result: Result<GuestCallResult, String>) -> GuestCallStep {
        let Some(pending) = self.pending_host.take() else {
            return self.step();
        };
        let value = match result {
            Ok(value) => value,
            Err(error) => {
                self.fail(error.clone());
                return GuestCallStep::Failed(error);
            }
        };
        let leave = build_call_plan(
            &pending.callback.signature,
            &pending.callback.signature.parameters,
        )
        .and_then(|plan| {
            x86_abi_leave(
                self.state,
                self.memory,
                &pending.callback.signature,
                &plan,
                &value,
            )
        });
        if let Err(error) = leave {
            self.fail(error.clone());
            return GuestCallStep::Failed(error);
        }
        self.step()
    }

    /// Serve the parked host operation inline with the held
    /// callback (the synchronous `invokeAsync` drain), then continue.
    pub fn serve_pending(&mut self) -> GuestCallStep {
        let Some(pending) = self.pending_host.clone() else {
            return self.step();
        };
        let previous_context = self
            .runner
            .callback_context
            .replace(pending.context.clone());
        let result = {
            let mut scope = RunnerScope {
                runner: &mut *self.runner,
                state: &mut *self.state,
                memory: &mut *self.memory,
                run_slice: &mut *self.run_slice,
            };
            pending
                .callback
                .invoke
                .host_call(&mut scope, &pending.context, &pending.arguments)
        };
        self.runner.callback_context = previous_context;
        self.resume_host(result)
    }

    /// Yield one loading frame (`await nextFrame()`): runs the frame
    /// callback while the runner reports the loading call suspended
    /// (reentrant `invoke`/`invokeAsync` fail), then continues.
    /// `Err` from the frame callback fails the call (TS: the
    /// `await` throws and `invokeLoading` rejects).
    pub fn run_frame(
        &mut self,
        next_frame: &mut dyn FnMut() -> Result<(), String>,
    ) -> Result<GuestCallStep, String> {
        if !self.parked_slice {
            return Err("Guest continuation is not parked on a slice suspension".to_string());
        }
        self.runner.loading_suspended = true;
        let frame_result = next_frame();
        self.runner.loading_suspended = false;
        if let Err(error) = frame_result {
            self.fail(error.clone());
            return Ok(GuestCallStep::Failed(error));
        }
        self.parked_slice = false;
        self.slice_remaining = self.slice;
        Ok(self.step())
    }

    fn drive_until_suspension(&mut self) -> GuestCallStep {
        loop {
            let (return_address, slice_remaining) = (self.return_address, self.slice_remaining);
            let (runner, state, memory, run_slice) = (
                &mut *self.runner,
                &mut *self.state,
                &mut *self.memory,
                &mut *self.run_slice,
            );
            let iteration = GuestCallRunner::drive_iteration(
                runner,
                state,
                memory,
                run_slice,
                return_address,
                slice_remaining,
            );
            let (next, outcome) = match iteration {
                Ok(pair) => pair,
                Err(error) => {
                    self.fail(error.clone());
                    return GuestCallStep::Failed(error);
                }
            };
            self.slice_remaining = next;
            match outcome {
                DriveOutcome::Continue => continue,
                DriveOutcome::Done => return self.finish(),
                DriveOutcome::Slice => {
                    self.parked_slice = true;
                    if self.mode == GuestCallMode::Loading {
                        self.runner.loading_suspended = true;
                    }
                    return GuestCallStep::Slice;
                }
                DriveOutcome::Host(pending) => {
                    if self.mode == GuestCallMode::Loading {
                        // TS `invokeLoading` rejects only when a host
                        // operation cannot complete synchronously
                        // (`Guest loading calls cannot await host
                        // operations`); Rust callbacks always
                        // complete synchronously, so serve inline
                        // exactly like the synchronous drive and keep
                        // slicing. The async-host rejection has no
                        // reachable Rust leg.
                        let served = runner.serve_host_pending(state, memory, run_slice, &pending);
                        if let Err(error) = served {
                            self.fail(error.clone());
                            return GuestCallStep::Failed(error);
                        }
                        continue;
                    }
                    let call = pending.guest_host_call();
                    self.pending_host = Some(pending);
                    return GuestCallStep::Host(call);
                }
            }
        }
    }

    fn finish(&mut self) -> GuestCallStep {
        let signature = self.signature.clone();
        let entry = self.entry.clone();
        let (runner, state, memory) = (&mut *self.runner, &mut *self.state, &mut *self.memory);
        let outcome = runner.finish_call(state, memory, &signature, &entry);
        self.frame_popped = true;
        self.runner.loading_suspended = false;
        let step = match outcome {
            Ok(value) => GuestCallStep::Completed(value),
            Err(error) => GuestCallStep::Failed(error),
        };
        self.done = Some(step.clone());
        step
    }

    /// Fail the call: pop the active frame, retain the faulting
    /// processor (TS `finally` only pops the frame), keep the entry
    /// state for `GuestCallRunner::recover`.
    fn fail(&mut self, error: String) {
        if !self.frame_popped {
            self.runner.active.pop();
            self.frame_popped = true;
        }
        self.runner.loading_suspended = false;
        self.done = Some(GuestCallStep::Failed(error));
    }
}

impl Drop for GuestCallContinuation<'_> {
    /// Dropping an unfinished continuation unwinds like the TS
    /// generator's `return()`: the active frame is popped (entry
    /// state stays for `recover`) and any loading suspension clears.
    /// The faulting processor is not restored.
    fn drop(&mut self) {
        if self.done.is_some() {
            return;
        }
        if !self.frame_popped {
            self.runner.active.pop();
        }
        self.runner.loading_suspended = false;
    }
}

impl PendingHost {
    fn guest_host_call(&self) -> GuestHostCall {
        GuestHostCall {
            address: self.address,
            context: self.context.clone(),
            arguments: self.arguments.clone(),
        }
    }
}

/// Inline continuation (`GuestInlineContinuation`).
pub struct InlineContinuation<'a> {
    runner: &'a mut GuestCallRunner,
    state: &'a mut ProcessorState,
    memory: &'a mut dyn X87Memory,
    run_slice: &'a mut dyn GuestCpuDrive,
    entry: u64,
    join: u64,
    stack: u64,
    depth: usize,
    open: bool,
    consumed: bool,
    failed: Option<String>,
}

impl InlineContinuation<'_> {
    fn check_frame(&self) -> Result<(), String> {
        if !self.open
            || self.consumed
            || self.runner.active.len() != self.depth
            || read_rsp(self.state, self.runner.pointer_bytes)? != self.stack
            || self.state.instruction_pointer != self.entry
        {
            return Err("Inline continuation is not at its active source frame".to_string());
        }
        Ok(())
    }

    pub fn execute(&mut self) -> Result<(), String> {
        if let Err(error) = self.check_frame() {
            self.failed = Some(error.clone());
            self.consumed = true;
            return Err(error);
        }
        self.consumed = true;
        let depth = self.runner.active.len();
        let stack = self.stack;
        if let Some(region) = self.runner.regions.get_mut(&self.entry) {
            region.executing.push((depth, stack));
        }
        let result = self.runner.drive(
            &mut *self.state,
            &mut *self.memory,
            &mut *self.run_slice,
            self.join,
            u64::MAX,
            None,
        );
        if let Some(region) = self.runner.regions.get_mut(&self.entry) {
            region.executing.pop();
        }
        if let Err(error) = result {
            self.failed = Some(error.clone());
            return Err(error);
        }
        if self.runner.active.len() != depth
            || read_rsp(self.state, self.runner.pointer_bytes)? != self.stack
        {
            let error = "Inline region changed its source stack".to_string();
            self.failed = Some(error.clone());
            return Err(error);
        }
        Ok(())
    }

    pub fn skip(&mut self) -> Result<(), String> {
        if let Err(error) = self.check_frame() {
            self.failed = Some(error.clone());
            self.consumed = true;
            return Err(error);
        }
        self.consumed = true;
        self.state.instruction_pointer = self.join;
        Ok(())
    }
}

impl Drop for InlineContinuation<'_> {
    fn drop(&mut self) {
        self.open = false;
    }
}

fn read_rsp(state: &ProcessorState, pointer_bytes: i64) -> Result<u64, String> {
    let width = if pointer_bytes == 4 { 32 } else { 64 };
    state
        .registers
        .read(crate::guest_regs::Register::Rsp, width, false)
        .map_err(|error| error.to_string())
}

fn write_rsp(state: &mut ProcessorState, pointer_bytes: i64, value: u64) -> Result<(), String> {
    let width = if pointer_bytes == 4 { 32 } else { 64 };
    state
        .registers
        .write(crate::guest_regs::Register::Rsp, width, value, false)
        .map_err(|error| error.to_string())
}

fn stop_instructions(stop: &GuestExecutionStop) -> u64 {
    match stop {
        GuestExecutionStop::Budget { instructions }
        | GuestExecutionStop::Return { instructions, .. }
        | GuestExecutionStop::HostCall { instructions, .. }
        | GuestExecutionStop::Halt { instructions, .. }
        | GuestExecutionStop::Exception { instructions, .. }
        | GuestExecutionStop::Unsupported { instructions, .. } => *instructions,
    }
}

fn stopped_message(stop: &GuestExecutionStop, module: &str) -> String {
    GuestCallStopped {
        stop: stop.clone(),
        module: module.to_string(),
    }
    .to_string()
}

/// `Execution` (i386) → `GuestExecutionStop` for the `GuestCpuDrive` seam.
/// `Execution` is the `x86_cpu` stop shape; this is the single
/// conversion point for the 32-bit drive.
pub fn execution_to_stop(execution: crate::x86_cpu::Execution) -> GuestExecutionStop {
    use crate::x86_cpu::Execution;
    match execution {
        Execution::Budget { instructions } => GuestExecutionStop::Budget { instructions },
        Execution::Return {
            instructions,
            address,
        } => GuestExecutionStop::Return {
            instructions,
            byte_offset: address as i64,
        },
        Execution::HostCall {
            instructions,
            address,
        } => GuestExecutionStop::HostCall {
            instructions,
            byte_offset: address as i64,
        },
        Execution::Halt {
            instructions,
            address,
        } => GuestExecutionStop::Halt {
            instructions,
            byte_offset: address as i64,
        },
        Execution::MemoryException {
            instructions,
            fault,
            detail,
        } => GuestExecutionStop::Exception {
            instructions,
            exception: quake_contracts::execution::GuestException::Memory {
                access: fault.access.name().to_string(),
                byte_offset: fault.address as i64,
                byte_length: fault.byte_length as i64,
                detail,
            },
        },
        Execution::ProcessorException {
            instructions,
            vector,
            error_code,
            instruction,
            detail,
        } => GuestExecutionStop::Exception {
            instructions,
            exception: quake_contracts::execution::GuestException::Processor {
                vector: vector as u32,
                error_code: error_code.map(|code| code as i64),
                instruction_byte_offset: instruction as i64,
                detail,
            },
        },
        Execution::Unsupported {
            instructions,
            address,
            bytes,
            detail,
        } => GuestExecutionStop::Unsupported {
            instructions,
            instruction: quake_contracts::execution::GuestInstruction {
                byte_offset: address as i64,
                bytes,
                mnemonic: String::new(),
            },
            detail,
        },
    }
}
