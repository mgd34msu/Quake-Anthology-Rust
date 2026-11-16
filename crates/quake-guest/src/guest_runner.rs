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

use crate::abi_adapter::{
    x86_abi_arguments, x86_abi_enter, x86_abi_leave, x86_abi_return_value,
};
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
    F: Fn(&mut RunnerScope<'_>, &CallbackContext, &[GuestCallValue])
        -> Result<GuestCallResult, String>,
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
        write!(f, "Guest call stopped: {}", stopped_kind(&self.stop))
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
    byte_offset: u64,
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
        let pending: Vec<_> = self
            .observers
            .get(&address)
            .cloned()
            .unwrap_or_default();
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
            return Err(
                "Callback ABI differs from its guest address space".to_string(),
            );
        }
        if let Some(previous) = self.by_id.get(&callback.id) {
            if previous.callback.is_some() {
                return Err(format!("Callback {} is already bound", callback.id));
            }
            if !same_signature(&previous.signature, &callback.signature) {
                return Err(format!(
                    "Callback {} changed ABI or signature",
                    callback.id
                ));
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
            return Err(format!(
                "No host callback at guest address 0x{address:x}"
            ));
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
                return Err(
                    "Duplicate restored guest callback identity or address".to_string(),
                );
            }
            if record.signature.abi.pointer_bytes() != pointer_bytes {
                return Err(
                    "Saved callback ABI differs from the restored address space".to_string(),
                );
            }
            let callback = if record.binding == "bound" {
                Some(resolve(&record.id).ok_or_else(|| {
                    format!("Missing restored host callback {}", record.id)
                })?)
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
            table.trap_cursor = table
                .trap_cursor
                .max(record.byte_offset.wrapping_add(16));
            table.by_id.insert(
                record.id.clone(),
                CallbackEntry {
                    id: record.id.clone(),
                    byte_offset: record.byte_offset,
                    signature: record.signature.clone(),
                    callback,
                },
            );
            table.by_address.insert(record.byte_offset, record.id.clone());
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

    pub fn current_context(&self) -> Option<CallbackContext> {
        self.runner.current_context()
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
        if let Err(error) = self.drive(state, memory, run_slice, runner_return, slice, next_frame)
        {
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
        if rsp != entry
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
        let remaining = runner.active.last().map(|frame| frame.remaining).unwrap_or(0);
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
        let frame_remaining = runner.active.last().map(|frame| frame.remaining).unwrap_or(0);
        if instructions > frame_remaining {
            return Err("CPU returned an invalid instruction count".to_string());
        }
        runner.instructions_executed = runner
            .instructions_executed
            .saturating_add(instructions);
        slice_remaining = slice_remaining.saturating_sub(instructions);
        for frame in &mut runner.active {
            frame.remaining = frame.remaining.saturating_sub(instructions);
        }
        match stop {
            GuestExecutionStop::Return { .. } => Ok((slice_remaining, DriveOutcome::Done)),
            GuestExecutionStop::Budget { .. }
                if runner.active.last().is_some_and(|frame| frame.remaining > 0)
                    && slice_remaining == 0 =>
            {
                Ok((slice_remaining, DriveOutcome::Continue))
            }
            GuestExecutionStop::HostCall { byte_offset, .. } => {
                let address = byte_offset as u64;
                if runner.regions.contains_key(&address) {
                    if runner.active.last().is_some_and(|frame| frame.remaining == 0) {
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
                let fixed = x86_abi_arguments(
                    state,
                    memory,
                    &callback.signature,
                    &argument_plan,
                )?;
                let extra: Vec<GuestValueLayout> = if callback.signature.variadic {
                    let Some(resolver) = &runner.variadic_layouts else {
                        return Err(
                            "Variadic host callback requires a layout resolver".to_string(),
                        );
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
            let region = self.regions.get(&address).ok_or_else(|| {
                format!("Unknown guest callback at 0x{address:x}")
            })?;
            (region.entry, region.join, region.intercept.clone())
        };
        let stack = read_rsp(state, self.pointer_bytes)?;
        if self
            .regions
            .get(&address)
            .is_some_and(|region| region.executing.contains(&(self.active.len(), stack)))
        {
            return Err(
                "Inline region re-entered at the same stack frame".to_string(),
            );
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
        if let Err(error) = result {
            return Err(error);
        }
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
                    Err(
                        "Inline region cannot be invoked as an ABI callback"
                            .to_string(),
                    )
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
                        let served =
                            runner.serve_host_pending(state, memory, run_slice, &pending);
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
        let result = self
            .runner
            .drive(&mut *self.state, &mut *self.memory, &mut *self.run_slice, self.join, u64::MAX, None);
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

fn write_rsp(
    state: &mut ProcessorState,
    pointer_bytes: i64,
    value: u64,
) -> Result<(), String> {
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
pub fn execution_to_stop(
    execution: crate::x86_cpu::Execution,
) -> GuestExecutionStop {
    use crate::x86_cpu::Execution;
    match execution {
        Execution::Budget { instructions } => GuestExecutionStop::Budget { instructions },
        Execution::Return { instructions, address } => GuestExecutionStop::Return {
            instructions,
            byte_offset: address as i64,
        },
        Execution::HostCall { instructions, address } => GuestExecutionStop::HostCall {
            instructions,
            byte_offset: address as i64,
        },
        Execution::Halt { instructions, address } => GuestExecutionStop::Halt {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::abi_plan::I386Call;
    use crate::guest_regs::{
        create_guest_processor_state, Architecture, ProcessorInitialState,
    };
    use crate::memory::GuestMemory;
    use quake_contracts::execution::GuestStorage;

    fn test_state(architecture: Architecture, ip: u64, stack: u64) -> ProcessorState {
        create_guest_processor_state(ProcessorInitialState {
            architecture,
            instruction_pointer: ip,
            stack_pointer: stack,
            flags: 0x202,
            x87_control_word: 0x37f,
            mxcsr: 0x1f80,
            mxcsr_mask: 0xffff,
        })
        .unwrap()
    }

    fn cdecl_int32_int32() -> crate::abi_plan::GuestCallSignature {
        GuestCallSignature {
            abi: CallAbiKind::WindowsI386 {
                call: I386Call::Cdecl,
            },
            parameters: vec![GuestValueLayout::Scalar {
                storage: GuestStorage::Int32,
            }],
            result: Some(GuestValueLayout::Scalar {
                storage: GuestStorage::Int32,
            }),
            variadic: false,
        }
    }

    #[test]
    fn callback_table_bind_invoke_checkpoint() {
        let mut memory = GuestMemory::new(0x100000);
        let mut table = GuestCallbackTable::new(4, 0x30000);
        let callback = GuestHostCallback {
            id: "host.add".to_string(),
            signature: cdecl_int32_int32(),
            invoke: Rc::new(
                |_scope: &mut RunnerScope<'_>,
                 _context: &CallbackContext,
                 args: &[GuestCallValue]|
                 -> Result<GuestCallResult, String> {
                    let GuestCallValue::Int32(value) = args[0] else {
                        return Err("bad arg".to_string());
                    };
                    Ok(GuestCallResult::Value(GuestCallValue::Int32(value + 100)))
                },
            ),
        };
        let address = table.bind(&mut memory, callback).unwrap();
        assert_eq!(address, 0x30000);
        assert!(table.has_bound_trap(address));
        assert!(!table.instruction_unhooked(address));
        // INT3 trap bytes land at the allocation.
        assert_eq!(memory.copy(address, 4).unwrap(), vec![0xcc; 4]);
        assert_eq!(table.address("host.add"), Some(address));
        // Duplicate binding of a bound id is rejected.
        let duplicate = GuestHostCallback {
            id: "host.add".to_string(),
            signature: cdecl_int32_int32(),
            invoke: Rc::new(
                |_scope: &mut RunnerScope<'_>,
                 _context: &CallbackContext,
                 _arguments: &[GuestCallValue]|
                 -> Result<GuestCallResult, String> { Ok(GuestCallResult::Void) },
            ),
        };
        assert!(table.bind(&mut memory, duplicate).is_err());

        // Unbind keeps the address but resolve throws (`unbound`).
        table.unbind("host.add");
        assert!(!table.has_bound_trap(address));
        let resolve = table.resolve(address);
        assert!(resolve.is_err(), "unbound resolve must fail");
        let saved = table.checkpoint();
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].binding, "unbound");

        // Rebind the same id (unbound) and restore from the checkpoint.
        let rebound = GuestHostCallback {
            id: "host.add".to_string(),
            signature: cdecl_int32_int32(),
            invoke: Rc::new(
                |_scope: &mut RunnerScope<'_>,
                 _context: &CallbackContext,
                 args: &[GuestCallValue]|
                 -> Result<GuestCallResult, String> {
                    let GuestCallValue::Int32(value) = args[0] else {
                        return Err("bad arg".to_string());
                    };
                    Ok(GuestCallResult::Value(GuestCallValue::Int32(value + 100)))
                },
            ),
        };
        assert_eq!(table.bind(&mut memory, rebound).unwrap(), address);
        let saved = table.checkpoint();
        let callback = GuestHostCallback {
            id: "host.add".to_string(),
            signature: cdecl_int32_int32(),
            invoke: Rc::new(
                |_scope: &mut RunnerScope<'_>,
                 _context: &CallbackContext,
                 _arguments: &[GuestCallValue]|
                 -> Result<GuestCallResult, String> { Ok(GuestCallResult::Void) },
            ),
        };
        let restored = GuestCallbackTable::restore(4, &saved, &|id| {
            if id == "host.add" {
                Some(callback.clone())
            } else {
                None
            }
        })
        .unwrap();
        assert!(restored.has_bound_trap(address));
        assert_eq!(restored.address("host.add"), Some(address));
        assert!(
            GuestCallbackTable::restore(8, &saved, &|_| None).is_err(),
            "ABI mismatch must fail"
        );

        // Occupied entry hooks are rejected; observers fire on enter.
        let entry_callback = GuestHostCallback {
            id: "entry".to_string(),
            signature: cdecl_int32_int32(),
            invoke: Rc::new(
                |_scope: &mut RunnerScope<'_>,
                 _context: &CallbackContext,
                 _arguments: &[GuestCallValue]|
                 -> Result<GuestCallResult, String> { Ok(GuestCallResult::Void) },
            ),
        };
        assert!(table
            .bind_entry(address, entry_callback, Rc::new(|| true))
            .is_err());
        let hits = Rc::new(std::cell::Cell::new(0u32));
        let watcher = Rc::clone(&hits);
        let registration = table.observe_entry(
            address,
            Rc::new(move || watcher.set(watcher.get() + 1)),
        );
        assert!(table.enter(address).unwrap());
        assert_eq!(hits.get(), 1);
        assert!(table.unobserve(address, registration));
        assert!(table.enter(address).unwrap());
        assert_eq!(hits.get(), 1);
    }

    #[test]
    fn runner_validates_budget_and_module() {
        let mut memory = GuestMemory::new(0x100000);
        let table = GuestCallbackTable::new(4, 0x30000);
        let mut runner = GuestCallRunner::new(
            "test-mod".to_string(),
            4,
            0x31000,
            table,
            None,
        )
        .unwrap();
        let mut state = test_state(Architecture::I386, 0x1000, 0x8000);
        let mut run = |_state: &mut ProcessorState,
                       _budget: u64,
                       return_address: u64,
                       _memory: &mut dyn X87Memory|
         -> GuestExecutionStop {
            GuestExecutionStop::Return {
                instructions: 0,
                byte_offset: return_address as i64,
            }
        };
        let request = GuestCallRequest {
            module: "test-mod".to_string(),
            target: 0x1000,
            signature: cdecl_int32_int32(),
            arguments: vec![GuestCallValue::Int32(0)],
            instruction_budget: 0,
        };
        let err = runner
            .invoke(&mut state, &mut memory, &mut run, request)
            .err()
            .unwrap();
        assert!(err.contains("budget"), "got: {err}");
        let request = GuestCallRequest {
            module: "wrong-module".to_string(),
            target: 0x1000,
            signature: cdecl_int32_int32(),
            arguments: vec![GuestCallValue::Int32(0)],
            instruction_budget: 10,
        };
        let err = runner
            .invoke(&mut state, &mut memory, &mut run, request)
            .err()
            .unwrap();
        assert!(err.contains("different guest module"), "got: {err}");
    }

    struct NullNumeric;

    impl crate::x86_fast::NumericTransport for NullNumeric {
        fn execute_numeric(
            &self,
            _state: &mut ProcessorState,
            _memory: &mut dyn X87Memory,
            _instruction: &crate::x86_fast::NumericInstruction,
        ) -> Result<crate::x86_fast::NumericOutcome, crate::x87::X87Error> {
            Ok(crate::x86_fast::NumericOutcome::Executed)
        }
    }

    const PE32_BASE: u64 = 0x0040_0000;
    const TRAP_BASE: u64 = 0x0030_0000;
    const RETURN_ADDR: u64 = 0x0030_1000;
    const TEST_STACK: u64 = 0x0080_0000;
    const MEM_SIZE: usize = 0x0090_0000;

    /// PE32 with exported `AddOne` (calls host `HostAdd`, adds one),
    /// one import, and a HIGHLOW datum. Code:
    ///   push dword ptr [esp+4]   FF 74 24 04
    ///   call TRAP                E8 <rel32>
    ///   add esp, 4               83 C4 04
    ///   inc eax                  40
    ///   ret                      C3
    fn build_pe32() -> Vec<u8> {
        let mut bytes = vec![0u8; 0xa00];
        bytes[0] = 0x4d;
        bytes[1] = 0x5a;
        bytes[0x3c] = 0x40;
        bytes[64] = b'P';
        bytes[65] = b'E';
        bytes[68] = 0x4c;
        bytes[69] = 0x01;
        bytes[70] = 2;
        bytes[84] = 224;
        bytes[86] = 0x02;
        let optional = 64 + 24;
        bytes[optional] = 0x0b;
        bytes[optional + 1] = 0x01;
        bytes[optional + 16] = 0x10;
        bytes[optional + 17] = 0x10; // entry RVA 0x1010
        bytes[optional + 30] = 0x40; // image base 0x400000 at +28
        bytes[optional + 32] = 0x00;
        bytes[optional + 33] = 0x10;
        bytes[optional + 36] = 0x00;
        bytes[optional + 37] = 0x02;
        bytes[optional + 56] = 0x00;
        bytes[optional + 57] = 0x30; // image size 0x3000
        bytes[optional + 60] = 0x00;
        bytes[optional + 61] = 0x02; // header size 0x200
        bytes[optional + 92] = 16;
        // Export dir (0): rva 0x2000, size 80.
        bytes[optional + 96 + 1] = 0x20;
        bytes[optional + 96 + 4] = 80;
        // Import dir (1): rva 0x2100, size 40.
        bytes[optional + 96 + 8 + 1] = 0x21;
        bytes[optional + 96 + 8 + 4] = 40;
        // Reloc dir (5): rva 0x2200, size 12.
        bytes[optional + 96 + 5 * 8 + 1] = 0x22;
        bytes[optional + 96 + 5 * 8 + 4] = 12;
        let table = optional + 224;
        bytes[table] = b'.';
        bytes[table + 1] = b't';
        bytes[table + 9] = 0x01;
        bytes[table + 13] = 0x10;
        bytes[table + 17] = 0x02; // raw size 0x200
        bytes[table + 21] = 0x02; // raw offset 0x200
        bytes[table + 39] = 0x60;
        let rdata = table + 40;
        bytes[rdata] = b'.';
        bytes[rdata + 1] = b'r';
        bytes[rdata + 9] = 0x01;
        bytes[rdata + 13] = 0x20;
        bytes[rdata + 17] = 0x06; // raw size 0x600
        bytes[rdata + 21] = 0x04; // raw offset 0x400
        bytes[rdata + 39] = 0x40;
        // Guest code at file 0x210 (RVA 0x1010).
        let code = 0x210usize;
        bytes[code] = 0xff;
        bytes[code + 1] = 0x74;
        bytes[code + 2] = 0x24;
        bytes[code + 3] = 0x04;
        bytes[code + 4] = 0xe8;
        let next_va = PE32_BASE + 0x1019;
        let rel32 = (TRAP_BASE as i64 - next_va as i64) as i32;
        bytes[code + 5..code + 9].copy_from_slice(&rel32.to_le_bytes());
        bytes[code + 9] = 0x83;
        bytes[code + 10] = 0xc4;
        bytes[code + 11] = 0x04;
        bytes[code + 12] = 0x40;
        bytes[code + 13] = 0xc3;
        // .rdata at file 0x400 == RVA 0x2000.
        let d = 0x400usize;
        // Export dir at 0x2000: base 1, count 1, nameCount 1.
        bytes[d + 16..d + 20].copy_from_slice(&1u32.to_le_bytes());
        bytes[d + 20..d + 24].copy_from_slice(&1u32.to_le_bytes());
        bytes[d + 24..d + 28].copy_from_slice(&1u32.to_le_bytes());
        bytes[d + 28..d + 32].copy_from_slice(&0x2050u32.to_le_bytes());
        bytes[d + 32..d + 36].copy_from_slice(&0x2060u32.to_le_bytes());
        bytes[d + 36..d + 40].copy_from_slice(&0x2070u32.to_le_bytes());
        bytes[d + 0x50..d + 0x54].copy_from_slice(&0x1010u32.to_le_bytes());
        bytes[d + 0x60..d + 0x64].copy_from_slice(&0x2080u32.to_le_bytes());
        bytes[d + 0x80..d + 0x80 + b"AddOne".len()].copy_from_slice(b"AddOne");
        // Import descriptor at 0x2100: lookup 0x2130, name 0x2160, iat 0x2140.
        let imp = d + 0x100;
        bytes[imp..imp + 4].copy_from_slice(&0x2130u32.to_le_bytes());
        bytes[imp + 12..imp + 16].copy_from_slice(&0x2160u32.to_le_bytes());
        bytes[imp + 16..imp + 20].copy_from_slice(&0x2140u32.to_le_bytes());
        bytes[d + 0x130..d + 0x134].copy_from_slice(&0x2180u32.to_le_bytes());
        bytes[d + 0x160..d + 0x160 + b"host.dll".len()].copy_from_slice(b"host.dll");
        bytes[d + 0x180] = 0;
        bytes[d + 0x181] = 0;
        bytes[d + 0x182..d + 0x182 + b"HostAdd".len()].copy_from_slice(b"HostAdd");
        // Reloc block at 0x2200: page 0x2000, HIGHLOW at 0x240 (0x2240).
        let rel = d + 0x200;
        bytes[rel..rel + 4].copy_from_slice(&0x2000u32.to_le_bytes());
        bytes[rel + 4..rel + 8].copy_from_slice(&12u32.to_le_bytes());
        let entry = (3u16 << 12) | 0x240;
        bytes[rel + 8..rel + 10].copy_from_slice(&entry.to_le_bytes());
        bytes[d + 0x240..d + 0x244].copy_from_slice(&0x0040_0050u32.to_le_bytes());
        bytes
    }

    /// PE64 with one import, one export, and a DIR64 datum.
    fn build_pe64() -> Vec<u8> {
        const BASE: u64 = 0x1_4000_0000;
        let mut bytes = vec![0u8; 0xa00];
        bytes[0] = 0x4d;
        bytes[1] = 0x5a;
        bytes[0x3c] = 0x40;
        bytes[64] = b'P';
        bytes[65] = b'E';
        bytes[68] = 0x64;
        bytes[69] = 0x86;
        bytes[70] = 2;
        bytes[84] = 240;
        bytes[86] = 0x02;
        let optional = 64 + 24;
        bytes[optional] = 0x0b;
        bytes[optional + 1] = 0x02;
        bytes[optional + 16] = 0x10;
        bytes[optional + 17] = 0x10;
        bytes[optional + 27] = 0x40;
        bytes[optional + 28] = 0x01; // base 0x140000000
        bytes[optional + 32] = 0x00;
        bytes[optional + 33] = 0x10;
        bytes[optional + 36] = 0x00;
        bytes[optional + 37] = 0x02;
        bytes[optional + 56] = 0x00;
        bytes[optional + 57] = 0x30;
        bytes[optional + 60] = 0x00;
        bytes[optional + 61] = 0x02;
        bytes[optional + 108] = 16;
        bytes[optional + 112 + 1] = 0x20;
        bytes[optional + 112 + 4] = 80; // export 0x2000
        bytes[optional + 112 + 8 + 1] = 0x21;
        bytes[optional + 112 + 8 + 4] = 40; // import 0x2100
        bytes[optional + 112 + 5 * 8 + 1] = 0x22;
        bytes[optional + 112 + 5 * 8 + 4] = 12; // reloc 0x2200
        let table = optional + 240;
        bytes[table] = b'.';
        bytes[table + 1] = b't';
        bytes[table + 9] = 0x01;
        bytes[table + 13] = 0x10;
        bytes[table + 17] = 0x02;
        bytes[table + 21] = 0x02;
        bytes[table + 39] = 0x60;
        let rdata = table + 40;
        bytes[rdata] = b'.';
        bytes[rdata + 1] = b'r';
        bytes[rdata + 9] = 0x01;
        bytes[rdata + 13] = 0x20;
        bytes[rdata + 17] = 0x06;
        bytes[rdata + 21] = 0x04;
        bytes[rdata + 39] = 0x40;
        let code = 0x210usize;
        bytes[code..code + 7].copy_from_slice(&[0x48, 0x89, 0xf8, 0x48, 0xff, 0xc0, 0xc3]);
        let d = 0x400usize;
        bytes[d + 16..d + 20].copy_from_slice(&1u32.to_le_bytes());
        bytes[d + 20..d + 24].copy_from_slice(&1u32.to_le_bytes());
        bytes[d + 24..d + 28].copy_from_slice(&1u32.to_le_bytes());
        bytes[d + 28..d + 32].copy_from_slice(&0x2050u32.to_le_bytes());
        bytes[d + 32..d + 36].copy_from_slice(&0x2060u32.to_le_bytes());
        bytes[d + 36..d + 40].copy_from_slice(&0x2070u32.to_le_bytes());
        bytes[d + 0x50..d + 0x54].copy_from_slice(&0x1010u32.to_le_bytes());
        bytes[d + 0x60..d + 0x64].copy_from_slice(&0x2080u32.to_le_bytes());
        bytes[d + 0x80..d + 0x80 + b"AddOne".len()].copy_from_slice(b"AddOne");
        let imp = d + 0x100;
        bytes[imp..imp + 4].copy_from_slice(&0x2130u32.to_le_bytes());
        bytes[imp + 12..imp + 16].copy_from_slice(&0x2160u32.to_le_bytes());
        bytes[imp + 16..imp + 20].copy_from_slice(&0x2140u32.to_le_bytes());
        bytes[d + 0x130..d + 0x138].copy_from_slice(&0x2180u64.to_le_bytes());
        bytes[d + 0x160..d + 0x160 + b"host.dll".len()].copy_from_slice(b"host.dll");
        bytes[d + 0x180..d + 0x182].copy_from_slice(&0u16.to_le_bytes());
        bytes[d + 0x182..d + 0x182 + b"HostAdd".len()].copy_from_slice(b"HostAdd");
        let rel = d + 0x200;
        bytes[rel..rel + 4].copy_from_slice(&0x2000u32.to_le_bytes());
        bytes[rel + 4..rel + 8].copy_from_slice(&12u32.to_le_bytes());
        let entry = (10u16 << 12) | 0x240;
        bytes[rel + 8..rel + 10].copy_from_slice(&entry.to_le_bytes());
        bytes[d + 0x240..d + 0x248].copy_from_slice(&(BASE + 0x50).to_le_bytes());
        bytes
    }

    #[test]
    fn pe32_end_to_end_parse_map_relocate_bind_invoke() {
        // Done-means chain for 32-bit: parse → map → HIGHLOW →
        // bind import to a host fn → invoke the export through the
        // runner with argument/return snapshot checks.
        let bytes = build_pe32();
        let file = crate::pe::parse_pe_full(&bytes).unwrap();
        assert_eq!(file.pointer_bytes, 4);
        let mapped = crate::map::map_pe_image_full(&bytes, None, None).unwrap();
        let datum = u32::from_le_bytes(mapped.image[0x2240..0x2244].try_into().unwrap());
        assert_eq!(datum, 0x0040_0050, "zero delta leaves the datum");
        let remapped = crate::map::map_pe_image_full(&bytes, Some(0x0050_0000), None).unwrap();
        let datum = u32::from_le_bytes(remapped.image[0x2240..0x2244].try_into().unwrap());
        assert_eq!(datum, 0x0050_0050, "HIGHLOW moves the datum");
        assert_eq!(mapped.imports.len(), 1);
        assert_eq!(
            mapped.exports.iter().next().unwrap().symbol,
            crate::exports::ExportSymbol::Ordinal(1)
        );
        let export_rva = mapped
            .exports
            .iter()
            .find(|entry| {
                entry.symbol
                    == crate::exports::ExportSymbol::Name {
                        name: "AddOne".to_string(),
                        version: None,
                    }
            })
            .map(|entry| match entry.target {
                crate::exports::ExportTarget::Address(rva) => rva as u32,
                crate::exports::ExportTarget::Forward { .. } => panic!("unexpected forwarder"),
            })
            .unwrap();
        assert_eq!(export_rva, 0x1010);

        let mut memory = GuestMemory::new(MEM_SIZE);
        let received = Rc::new(std::cell::RefCell::new(Vec::new()));
        let received_host = Rc::clone(&received);
        let mut table = GuestCallbackTable::new(4, TRAP_BASE);
        let host = GuestHostCallback {
            id: "host.add".to_string(),
            signature: cdecl_int32_int32(),
            invoke: Rc::new(move |_scope: &mut RunnerScope<'_>,
                            _context: &CallbackContext,
                            args: &[GuestCallValue]|
                            -> Result<GuestCallResult, String> {
                received_host.borrow_mut().push(args[0].clone());
                let GuestCallValue::Int32(value) = args[0] else {
                    return Err("bad arg".to_string());
                };
                Ok(GuestCallResult::Value(GuestCallValue::Int32(value + 100)))
            }),
        };
        let trap = table.bind(&mut memory, host).unwrap();
        assert_eq!(trap, TRAP_BASE);
        let mut image = mapped.image.clone();
        let resolved = crate::imports::bind_imports_mapped(
            &mut image,
            &mapped.file,
            &mapped.imports,
            &|_| Ok(trap),
        )
        .unwrap();
        assert_eq!(resolved[0].address, TRAP_BASE);
        assert_eq!(
            u32::from_le_bytes(image[0x2140..0x2144].try_into().unwrap()),
            TRAP_BASE as u32
        );
        memory
            .write_bytes(PE32_BASE, &image)
            .unwrap();

        let mut runner = GuestCallRunner::new(
            "test-pe32".to_string(),
            4,
            RETURN_ADDR,
            table,
            None,
        )
        .unwrap();
        let mut state = test_state(Architecture::I386, 0, TEST_STACK);
        let caller_ip = state.instruction_pointer;
        let caller_stack = read_rsp(&state, 4).unwrap();
        let _snapshot = crate::abi_snapshot::capture_processor_state(&state);
        let mut cpu = crate::x86_cpu::I386Cpu::new(false);
        let numeric = NullNumeric;
        let traps = vec![trap];
        let mut run = |state: &mut ProcessorState,
                       budget: u64,
                       return_address: u64,
                       memory: &mut dyn X87Memory| {
            let execution = cpu.run(
                state,
                budget,
                Some(return_address),
                memory,
                &numeric,
                Some(&|address: u64| traps.contains(&address)),
            );
            execution_to_stop(execution)
        };
        let request = GuestCallRequest {
            module: "test-pe32".to_string(),
            target: PE32_BASE + export_rva as u64,
            signature: cdecl_int32_int32(),
            arguments: vec![GuestCallValue::Int32(41)],
            instruction_budget: 100,
        };
        let result = runner
            .invoke(&mut state, &mut memory, &mut run, request)
            .unwrap();
        assert_eq!(
            result,
            GuestCallResult::Value(GuestCallValue::Int32(142)),
            "host 41+100=141, guest +1"
        );
        assert_eq!(
            received.borrow().as_slice(),
            [GuestCallValue::Int32(41)],
            "host fn received the caller's argument"
        );
        assert_eq!(runner.instructions_executed(), 5, "5 guest instructions counted");
        assert_eq!(runner.depth(), 0);
        assert_eq!(state.instruction_pointer, caller_ip, "outermost ip restored");
        assert_eq!(read_rsp(&state, 4).unwrap(), caller_stack, "outermost rsp restored");
        assert_eq!(read_rsp(&state, 4).unwrap(), TEST_STACK);
    }

    #[test]
    fn pe64_dir64_sysv_invoke_snapshots() {
        // 64-bit chain: parse → map → DIR64 → import/export reads →
        // System V invoke through the runner. The scripted drive
        // asserts the entered argument in rdi and delivers the result
        // in rax (see the X64Cpu construction note in evidence: the
        // 64-bit CPU struct is not constructible outside x64_cpu.rs).
        let bytes = build_pe64();
        let file = crate::pe::parse_pe_full(&bytes).unwrap();
        assert_eq!(file.pointer_bytes, 8);
        let mapped = crate::map::map_pe_image_full(&bytes, None, None).unwrap();
        let datum = u64::from_le_bytes(mapped.image[0x2240..0x2248].try_into().unwrap());
        assert_eq!(datum, 0x1_4000_0050);
        let remapped =
            crate::map::map_pe_image_full(&bytes, Some(0x2000_0000), None).unwrap();
        let datum = u64::from_le_bytes(remapped.image[0x2240..0x2248].try_into().unwrap());
        assert_eq!(datum, 0x2000_0050);
        assert_eq!(mapped.imports.len(), 1);
        assert_eq!(
            mapped.exports.iter().find(|entry| {
                entry.symbol
                    == crate::exports::ExportSymbol::Name {
                        name: "AddOne".to_string(),
                        version: None,
                    }
            }).unwrap().target,
            crate::exports::ExportTarget::Address(0x1010),
        );
        let mut memory = GuestMemory::new(0x100000);
        let mut table = GuestCallbackTable::new(8, 0x50000);
        let host = GuestHostCallback {
            id: "host.add64".to_string(),
            signature: GuestCallSignature {
                abi: CallAbiKind::LinuxX8664,
                parameters: vec![GuestValueLayout::Scalar {
                    storage: GuestStorage::Int64,
                }],
                result: Some(GuestValueLayout::Scalar {
                    storage: GuestStorage::Int64,
                }),
                variadic: false,
            },
            invoke: Rc::new(
                |_scope: &mut RunnerScope<'_>,
                 _context: &CallbackContext,
                 args: &[GuestCallValue]|
                 -> Result<GuestCallResult, String> {
                    let GuestCallValue::Int64(value) = args[0] else {
                        return Err("bad arg".to_string());
                    };
                    Ok(GuestCallResult::Value(GuestCallValue::Int64(value + 7)))
                },
            ),
        };
        let trap = table.bind(&mut memory, host).unwrap();
        let mut image = mapped.image.clone();
        let resolved = crate::imports::bind_imports_mapped(
            &mut image,
            &mapped.file,
            &mapped.imports,
            &|_| Ok(trap),
        )
        .unwrap();
        let slot = u64::from_le_bytes(image[0x2140..0x2148].try_into().unwrap());
        assert_eq!(slot, trap);
        assert_eq!(resolved[0].slot_rva, 0x2140);

        let mut runner = GuestCallRunner::new(
            "test-pe64".to_string(),
            8,
            0x60000,
            table,
            None,
        )
        .unwrap();
        let mut state = test_state(Architecture::X86_64, 0, 0x80000);
        let caller_stack = read_rsp(&state, 8).unwrap();
        let mut run = |state: &mut ProcessorState,
                       _budget: u64,
                       return_address: u64,
                       _memory: &mut dyn X87Memory| {
            let rdi = state
                .registers
                .read(crate::guest_regs::Register::Rdi, 64, false)
                .unwrap();
            assert_eq!(rdi, 41, "enter wrote the System V first argument");
            state
                .registers
                .write(crate::guest_regs::Register::Rax, 64, rdi + 7, false)
                .unwrap();
            // Emulate `ret`: stack cleanup is entry + word (8) + callee_pop (0).
            let rsp = read_rsp(state, 8).unwrap();
            write_rsp(state, 8, rsp + 8).unwrap();
            state.instruction_pointer = return_address;
            GuestExecutionStop::Return {
                instructions: 1,
                byte_offset: return_address as i64,
            }
        };
        let request = GuestCallRequest {
            module: "test-pe64".to_string(),
            target: 0x1_4000_1010,
            signature: GuestCallSignature {
                abi: CallAbiKind::LinuxX8664,
                parameters: vec![GuestValueLayout::Scalar {
                    storage: GuestStorage::Int64,
                }],
                result: Some(GuestValueLayout::Scalar {
                    storage: GuestStorage::Int64,
                }),
                variadic: false,
            },
            arguments: vec![GuestCallValue::Int64(41)],
            instruction_budget: 10,
        };
        let result = runner
            .invoke(&mut state, &mut memory, &mut run, request)
            .unwrap();
        assert_eq!(result, GuestCallResult::Value(GuestCallValue::Int64(48)));
        assert_eq!(read_rsp(&state, 8).unwrap(), caller_stack, "outer rsp restored");
        assert_eq!(state.instruction_pointer, 0);
    }

    #[test]
    fn loading_yields_frames_and_tracks_slices() {
        let mut memory = GuestMemory::new(0x100000);
        let table = GuestCallbackTable::new(8, 0x50000);
        let mut runner = GuestCallRunner::new(
            "loader-mod".to_string(),
            8,
            0x60000,
            table,
            None,
        )
        .unwrap();
        let mut state = test_state(Architecture::X86_64, 0, 0x80000);
        let steps = Rc::new(std::cell::Cell::new(0u32));
        let steps_run = Rc::clone(&steps);
        let mut run = move |state: &mut ProcessorState,
                            budget: u64,
                            return_address: u64,
                            _memory: &mut dyn X87Memory|
             -> GuestExecutionStop {
            let step = steps_run.get();
            steps_run.set(step + 1);
            if step == 0 {
                // TS `runSteps` passes `min(remaining, sliceRemaining)`
                // where the loading slice is 16384; only a full-slice
                // budget stop yields a frame (TS `nested.test.ts`
                // loading case). Consume the full slice here.
                assert_eq!(budget, 16_384, "loading slice budget");
                state.instruction_pointer += 16_384;
                GuestExecutionStop::Budget { instructions: 16_384 }
            } else {
                // Emulate `ret`: System V cleanup is entry + word (8) +
                // callee_pop (0), matching the runner's stack check.
                let rsp = read_rsp(state, 8).unwrap();
                write_rsp(state, 8, rsp + 8).unwrap();
                state.instruction_pointer = return_address;
                GuestExecutionStop::Return {
                    instructions: 1,
                    byte_offset: return_address as i64,
                }
            }
        };
        let frames = Rc::new(std::cell::Cell::new(0u32));
        let frames_next = Rc::clone(&frames);
        let mut next_frame = move || {
            frames_next.set(frames_next.get() + 1);
            Ok(())
        };
        let request = GuestCallRequest {
            module: "loader-mod".to_string(),
            target: 0x70000,
            signature: GuestCallSignature {
                abi: CallAbiKind::LinuxX8664,
                parameters: vec![],
                result: None,
                variadic: false,
            },
            arguments: vec![],
            instruction_budget: 30_000,
        };
        let result = runner
            .invoke_loading(&mut state, &mut memory, &mut run, request, &mut next_frame)
            .unwrap();
        assert_eq!(result, GuestCallResult::Void);
        assert_eq!(frames.get(), 1, "one frame yielded between slices");
        assert!(runner.maximum_loading_slice_milliseconds() >= 0.0);
    }

    #[test]
    fn inline_region_skip_and_unknown_callback() {
        let mut memory = GuestMemory::new(0x100000);
        let table = GuestCallbackTable::new(8, 0x50000);
        let mut runner = GuestCallRunner::new(
            "inline-mod".to_string(),
            8,
            0x60000,
            table,
            None,
        )
        .unwrap();
        let intercepted = Rc::new(std::cell::Cell::new(false));
        let intercepted_next = Rc::clone(&intercepted);
        runner
            .bind_inline_region(
                0x70000,
                0x70100,
                CallAbiKind::LinuxX8664,
                Rc::new(move |continuation: &mut InlineContinuation<'_>|
                -> Result<(), String> {
                    intercepted_next.set(true);
                    continuation.skip()
                }),
                Rc::new(|| true),
            )
            .unwrap();
        let mut state = test_state(Architecture::X86_64, 0, 0x80000);
        let steps = std::cell::Cell::new(0u32);
        let mut run = move |state: &mut ProcessorState,
                            _budget: u64,
                            return_address: u64,
                            _memory: &mut dyn X87Memory|
             -> GuestExecutionStop {
            let step = steps.get();
            steps.set(step + 1);
            if step == 0 {
                state.instruction_pointer = 0x70000;
                GuestExecutionStop::HostCall {
                    instructions: 1,
                    byte_offset: 0x70000,
                }
            } else {
                // Emulate `ret`: System V cleanup is entry + word (8) +
                // callee_pop (0), matching the runner's stack check
                // (TS `invokeSteps` stack cleanup). Without this the
                // mock leaves rsp at the entered frame.
                let rsp = read_rsp(state, 8).unwrap();
                write_rsp(state, 8, rsp + 8).unwrap();
                state.instruction_pointer = return_address;
                GuestExecutionStop::Return {
                    instructions: 1,
                    byte_offset: return_address as i64,
                }
            }
        };
        let request = GuestCallRequest {
            module: "inline-mod".to_string(),
            target: 0x70100,
            signature: GuestCallSignature {
                abi: CallAbiKind::LinuxX8664,
                parameters: vec![],
                result: None,
                variadic: false,
            },
            arguments: vec![],
            instruction_budget: 20,
        };
        let result = runner
            .invoke(&mut state, &mut memory, &mut run, request)
            .unwrap();
        assert_eq!(result, GuestCallResult::Void);
        assert!(intercepted.get(), "inline interceptor ran");
        runner.unbind_inline_region(0x70000);
        // Unknown trap without a binding fails with the TS message.
        let mut state = test_state(Architecture::X86_64, 0, 0x80000);
        let mut run = |state: &mut ProcessorState,
                       _budget: u64,
                       _return_address: u64,
                       _memory: &mut dyn X87Memory|
         -> GuestExecutionStop {
            state.instruction_pointer = 0x70000;
            GuestExecutionStop::HostCall {
                instructions: 1,
                byte_offset: 0x70000,
            }
        };
        let request = GuestCallRequest {
            module: "inline-mod".to_string(),
            target: 0x70100,
            signature: GuestCallSignature {
                abi: CallAbiKind::LinuxX8664,
                parameters: vec![],
                result: None,
                variadic: false,
            },
            arguments: vec![],
            instruction_budget: 20,
        };
        let err = runner
            .invoke(&mut state, &mut memory, &mut run, request)
            .err()
            .unwrap();
        assert!(err.contains("Unknown guest callback"), "got: {err}");
    }

    #[test]
    fn recover_returns_to_entry_state() {
        let mut memory = GuestMemory::new(0x100000);
        let table = GuestCallbackTable::new(8, 0x50000);
        let mut runner = GuestCallRunner::new(
            "recover-mod".to_string(),
            8,
            0x60000,
            table,
            None,
        )
        .unwrap();
        let mut state = test_state(Architecture::X86_64, 0x1234, 0x80000);
        let caller_ip = state.instruction_pointer;
        let caller_stack = read_rsp(&state, 8).unwrap();
        let mut run = |state: &mut ProcessorState,
                       _budget: u64,
                       _return_address: u64,
                       _memory: &mut dyn X87Memory|
         -> GuestExecutionStop {
            state.instruction_pointer = 0xdead;
            GuestExecutionStop::Exception {
                instructions: 2,
                exception: quake_contracts::execution::GuestException::Processor {
                    vector: 6,
                    error_code: None,
                    instruction_byte_offset: 0xdead,
                    detail: "boom".to_string(),
                },
            }
        };
        let request = GuestCallRequest {
            module: "recover-mod".to_string(),
            target: 0x70000,
            signature: GuestCallSignature {
                abi: CallAbiKind::LinuxX8664,
                parameters: vec![],
                result: None,
                variadic: false,
            },
            arguments: vec![],
            instruction_budget: 100,
        };
        let err = runner
            .invoke(&mut state, &mut memory, &mut run, request)
            .err()
            .unwrap();
        assert!(err.contains("Guest call stopped: exception"), "got: {err}");
        assert_eq!(state.instruction_pointer, 0xdead, "fault state retained");
        assert_eq!(runner.depth(), 0);
        runner.recover(&mut state).unwrap();
        assert_eq!(state.instruction_pointer, caller_ip);
        assert_eq!(read_rsp(&state, 8).unwrap(), caller_stack);
    }

    #[test]
    fn variadic_callback_uses_layout_resolver() {
        // The host API (printf-style) supplies variadic layouts; the
        // runner decodes fixed + variadic arguments together.
        let mut memory = GuestMemory::new(0x100000);
        let mut table = GuestCallbackTable::new(4, 0x30000);
        let received = Rc::new(std::cell::RefCell::new(Vec::new()));
        let received_host = Rc::clone(&received);
        let host = GuestHostCallback {
            id: "host.printf".to_string(),
            signature: GuestCallSignature {
                abi: CallAbiKind::WindowsI386 {
                    call: I386Call::Cdecl,
                },
                parameters: vec![GuestValueLayout::Scalar {
                    storage: GuestStorage::Pointer,
                }],
                result: Some(GuestValueLayout::Scalar {
                    storage: GuestStorage::Int32,
                }),
                variadic: true,
            },
            invoke: Rc::new(move |_scope: &mut RunnerScope<'_>,
                            _context: &CallbackContext,
                            args: &[GuestCallValue]|
                            -> Result<GuestCallResult, String> {
                received_host.borrow_mut().extend(args.iter().cloned());
                Ok(GuestCallResult::Value(GuestCallValue::Int32(30)))
            }),
        };
        let trap = table.bind(&mut memory, host).unwrap();
        let resolver: VariadicLayouts = Rc::new(
            |_callback: &GuestHostCallback,
             _fixed: &[GuestCallValue],
             _context: &CallbackContext|
             -> Vec<GuestValueLayout> {
                vec![GuestValueLayout::Scalar {
                    storage: GuestStorage::Int32,
                }]
            },
        );
        let mut runner = GuestCallRunner::new(
            "variadic-mod".to_string(),
            4,
            0x31000,
            table,
            Some(resolver),
        )
        .unwrap();
        let mut state = test_state(Architecture::I386, 0, 0x8000);
        assert_eq!(trap, 0x30000, "first trap allocation");
        // Simulate the host-call stack frame: [ret][fixed][extra].
        let steps = std::cell::Cell::new(0u32);
        let mut run = move |state: &mut ProcessorState,
                            _budget: u64,
                            return_address: u64,
                            memory: &mut dyn X87Memory|
             -> GuestExecutionStop {
            let step = steps.get();
            steps.set(step + 1);
            let rsp = state
                .registers
                .read(crate::guest_regs::Register::Rsp, 32, false)
                .unwrap();
            if step == 0 {
                memory.write(rsp, &0x6000u32.to_le_bytes()).unwrap();
                memory.write(rsp + 4, &0x4000u32.to_le_bytes()).unwrap();
                memory.write(rsp + 8, &10i32.to_le_bytes()).unwrap();
                state.instruction_pointer = 0x30000;
                GuestExecutionStop::HostCall {
                    instructions: 1,
                    byte_offset: 0x30000,
                }
            } else {
                // `leave` already popped the host return address; the
                // outer return needs rsp back at entry + word.
                state.instruction_pointer = return_address;
                GuestExecutionStop::Return {
                    instructions: 1,
                    byte_offset: return_address as i64,
                }
            }
        };
        let request = GuestCallRequest {
            module: "variadic-mod".to_string(),
            target: 0x4000,
            signature: GuestCallSignature {
                abi: CallAbiKind::WindowsI386 {
                    call: I386Call::Cdecl,
                },
                parameters: vec![],
                result: None,
                variadic: false,
            },
            arguments: vec![],
            instruction_budget: 20,
        };
        let result = runner
            .invoke(&mut state, &mut memory, &mut run, request)
            .unwrap();
        assert_eq!(result, GuestCallResult::Void);
        let received = received.borrow();
        assert_eq!(received.len(), 2, "fixed + variadic decoded");
        assert_eq!(received[1], GuestCallValue::Int32(10));
        assert!(
            matches!(&received[0], GuestCallValue::Pointer(Some(address)) if address.byte_offset == 0x4000),
            "fixed pointer decoded, got {:?}",
            received[0]
        );
    }
}

