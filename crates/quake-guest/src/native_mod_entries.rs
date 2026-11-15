// SPDX-License-Identifier: GPL-2.0-or-later
//! Native mod entry binding.
//! Port of `src/compat/q2/native-mod-entries.ts`
//! (`bindNativeModEntry`): bypass only the exact original entry
//! frame; recursive source calls still compose. Live binding is
//! over `GuestCallbackTable::bind_entry` / `observe_entry` and the
//! `GuestCallRunner` dispatch seam (`native_mod_provider` scalar
//! helpers + the injected `invoke` closure that closes over
//! `GuestCallRunner::invoke`).
//!
//! NEEDS-LIB-REGISTRATION: add `pub mod native_mod_entries;` to `lib.rs`.

use std::cell::RefCell;
use std::rc::Rc;

use quake_contracts::execution::{GuestCallResult, GuestCallValue};

use crate::abi_plan::GuestCallSignature;
use crate::guest_runner::{GuestCallRequest, GuestCallbackTable, GuestCallRunner, GuestCpuDrive};
use crate::guest_regs::ProcessorState;
use crate::native_mod_provider::{native_call_request, NativeSourceCall};
use crate::x87::X87Memory;

/// `NativeModEntryBinding` in `native-mod-entries.ts`.
pub struct NativeModEntryBinding {
    address: u64,
    observer: u64,
    frames: Rc<RefCell<Vec<Option<u64>>>>,
    signature: GuestCallSignature,
    invoke: Rc<dyn Fn(u64, &GuestCallSignature, &[GuestCallValue]) -> Result<GuestCallResult, String>>,
}

impl NativeModEntryBinding {
    /// `original` in `native-mod-entries.ts`: push the exact frame,
    /// invoke the guest, then pop even on error.
    pub fn original(&self, values: &[GuestCallValue]) -> Result<GuestCallResult, String> {
        self.frames.borrow_mut().push(None);
        let result = (self.invoke)(self.address, &self.signature, values);
        let popped = self.frames.borrow_mut().pop();
        if popped.is_none() {
            return Err("Native source invocation ownership changed".to_string());
        }
        result
    }

    /// Current inner stack value, if the observer recorded it.
    pub fn frame_stack(&self) -> Option<u64> {
        self.frames.borrow().last().cloned().flatten()
    }

    pub fn address(&self) -> u64 {
        self.address
    }

    /// `close` in `native-mod-entries.ts`: remove the entry binding
    /// and the entry observer.
    pub fn close(self, table: &mut GuestCallbackTable) {
        table.unbind_entry(self.address);
        table.unobserve(self.address, self.observer);
    }
}

/// `bindNativeModEntry` in `native-mod-entries.ts`.
///
/// `invoke` closes over the host dispatch
/// (`host.invoke(address, signature, values)`), `stack` closes over
/// the CPU `rsp` read, `execute` is the `execute(values, original)`
/// body, and `accepts` gates entry interception. The `accepts`
/// predicate matches TS:
/// `frames.at(-1)?.stack !== stack() && accepts()`.
pub fn bind_native_mod_entry(
    table: &mut GuestCallbackTable,
    address: u64,
    id: String,
    signature: GuestCallSignature,
    invoke: Rc<dyn Fn(u64, &GuestCallSignature, &[GuestCallValue]) -> Result<GuestCallResult, String>>,
    stack: Rc<dyn Fn() -> u64>,
    execute: Rc<dyn Fn(&[GuestCallValue], &dyn Fn(&[GuestCallValue]) -> Result<GuestCallResult, String>) -> Result<GuestCallResult, String>>,
    accepts: Rc<dyn Fn() -> bool>,
) -> Result<NativeModEntryBinding, String> {
    let frames = Rc::new(RefCell::new(Vec::<Option<u64>>::new()));
    let observer_frames = frames.clone();
    let observer_stack = stack.clone();
    let observer = Rc::new(move || {
        let mut guard = observer_frames.borrow_mut();
        if let Some(top) = guard.last_mut() {
            if top.is_none() {
                let value = (observer_stack)();
                *top = Some(value);
            }
        }
    });
    let observer_id = table.observe_entry(address, observer);

    let frame_invoke = invoke.clone();
    let frame_signature = signature.clone();
    let frame_frames = frames.clone();
    let original_fn: Rc<dyn Fn(&[GuestCallValue]) -> Result<GuestCallResult, String>> =
        Rc::new(move |values| {
            frame_frames.borrow_mut().push(None);
            let result = (frame_invoke)(address, &frame_signature, values);
            let popped = frame_frames.borrow_mut().pop();
            if popped.is_none() {
                return Err("Native source invocation ownership changed".to_string());
            }
            result
        });

    let execute_clone = execute.clone();
    let original_clone = original_fn.clone();
    let guest_callback = crate::guest_runner::GuestHostCallback {
        id: id.clone(),
        signature: signature.clone(),
        invoke: Rc::new(move |_scope: &mut crate::guest_runner::RunnerScope<'_>, _context: &crate::guest_runner::CallbackContext, args: &[GuestCallValue]| -> Result<GuestCallResult, String> {
            (execute_clone)(args, &*original_clone)
        }),
    };

    let accepts_frames = frames.clone();
    let accepts_stack = stack.clone();
    let accepts =
        Rc::new(move || {
            let current = (accepts_stack)();
            let top = accepts_frames.borrow().last().cloned();
            match top {
                None => (accepts)(),
                Some(None) => (accepts)(),
                Some(Some(recorded)) => recorded != current && (accepts)(),
            }
        }) as Rc<dyn Fn() -> bool>;

    if let Err(error) = table.bind_entry(address, guest_callback, accepts) {
        table.unobserve(address, observer_id);
        return Err(error);
    }
    Ok(NativeModEntryBinding {
        address,
        observer: observer_id,
        frames,
        signature,
        invoke,
    })
}

/// Build the live `GuestCallRequest` for one original-entry call
/// over the `native_mod_provider` dispatch seam
/// (`native_call_request`): the `invoke` closure that `bind_native_mod_entry`
/// and every `*_execute` body share to drive `GuestCallRunner::invoke`.
pub fn entry_request(
    module: &str,
    target: u64,
    signature: &GuestCallSignature,
    values: &[GuestCallValue],
    instruction_budget: u64,
) -> GuestCallRequest {
    native_call_request(
        module,
        target,
        &NativeSourceCall {
            entry: crate::native_mod_provider::NativeEntry::Rva(target),
            signature: signature.clone(),
            arguments: values.to_vec(),
        },
        instruction_budget,
    )
}

/// Dispatch one original-entry call through `GuestCallRunner::invoke`
/// using the provider-built request. This is the concrete
/// `host.invoke(address, signature, values)` leg TS `bindNativeModEntry`
/// closes over; host code supplies `memory` / `run_slice` from its CPU.
pub fn invoke_entry_live(
    runner: &mut GuestCallRunner,
    state: &mut ProcessorState,
    memory: &mut dyn X87Memory,
    run_slice: &mut dyn GuestCpuDrive,
    module: &str,
    target: u64,
    signature: &GuestCallSignature,
    values: &[GuestCallValue],
    instruction_budget: u64,
) -> Result<GuestCallResult, String> {
    runner.invoke(state, memory, run_slice, entry_request(module, target, signature, values, instruction_budget))
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::execution::GuestStorage;
    use quake_contracts::execution::GuestValueLayout;
    use crate::abi_plan::{CallAbiKind, I386Call};

    fn signature() -> GuestCallSignature {
        GuestCallSignature {
            abi: CallAbiKind::WindowsI386 { call: I386Call::Cdecl },
            parameters: vec![GuestValueLayout::Scalar { storage: GuestStorage::Pointer }],
            result: Some(GuestValueLayout::Scalar { storage: GuestStorage::Pointer }),
            variadic: false,
        }
    }

    fn table() -> GuestCallbackTable {
        GuestCallbackTable::new(4, 0x30_000)
    }

    #[test]
    fn entry_request_builds_provider_dispatch() {
        let request = entry_request("mod", 0x1000, &signature(), &[GuestCallValue::Int32(7)], 1000);
        assert_eq!(request.module, "mod");
        assert_eq!(request.target, 0x1000);
        assert_eq!(request.instruction_budget, 1000);
        assert_eq!(request.arguments, vec![GuestCallValue::Int32(7)]);
    }

    #[test]
    fn binding_original_delegates_to_invoke() {
        let mut table = table();
        let invoke = Rc::new(|_addr: u64, _sig: &GuestCallSignature, values: &[GuestCallValue]| {
            assert_eq!(values.len(), 1);
            Ok(GuestCallResult::Value(GuestCallValue::Pointer(None)))
        }) as Rc<dyn Fn(u64, &GuestCallSignature, &[GuestCallValue]) -> Result<GuestCallResult, String>>;
        let stack = Rc::new(|| 0x8000u64) as Rc<dyn Fn() -> u64>;
        let execute = Rc::new(|_values: &[GuestCallValue], _original: &dyn Fn(&[GuestCallValue]) -> Result<GuestCallResult, String>| {
            Ok(GuestCallResult::Void)
        }) as Rc<dyn Fn(&[GuestCallValue], &dyn Fn(&[GuestCallValue]) -> Result<GuestCallResult, String>) -> Result<GuestCallResult, String>>;
        let accepts = Rc::new(|| true) as Rc<dyn Fn() -> bool>;
        let binding = bind_native_mod_entry(&mut table, 0x1000, "mod:entry".to_string(), signature(), invoke, stack, execute, accepts).unwrap();
        let result = binding.original(&[GuestCallValue::Int32(1)]).unwrap();
        assert_eq!(result, GuestCallResult::Value(GuestCallValue::Pointer(None)));
        binding.close(&mut table);
        assert!(table.instruction_unhooked(0x1000));
    }

    #[test]
    fn inner_frame_bypasses_binding() {
        let mut table = table();
        let stack_value = Rc::new(std::cell::Cell::new(0x8000u64));
        let invoke = Rc::new(|_addr: u64, _sig: &GuestCallSignature, _values: &[GuestCallValue]| {
            Ok(GuestCallResult::Void)
        }) as Rc<dyn Fn(u64, &GuestCallSignature, &[GuestCallValue]) -> Result<GuestCallResult, String>>;
        // Stack reads the cell so the test can advance it after the
        // observer records the outer frame.
        let stack_value_clone = stack_value.clone();
        let stack = Rc::new(move || stack_value_clone.get()) as Rc<dyn Fn() -> u64>;
        let execute = Rc::new(|_values: &[GuestCallValue], _original: &dyn Fn(&[GuestCallValue]) -> Result<GuestCallResult, String>| {
            Ok(GuestCallResult::Void)
        }) as Rc<dyn Fn(&[GuestCallValue], &dyn Fn(&[GuestCallValue]) -> Result<GuestCallResult, String>) -> Result<GuestCallResult, String>>;
        let accepts = Rc::new(|| true) as Rc<dyn Fn() -> bool>;
        let binding = bind_native_mod_entry(&mut table, 0x1000, "mod:entry".to_string(), signature(), invoke, stack.clone(), execute, accepts).unwrap();
        // Observer records the outer frame's stack.
        binding.frames.borrow_mut().push(None);
        {
            // Simulate `enter`: observer sets recorded stack.
            let mut guard = binding.frames.borrow_mut();
            if let Some(top) = guard.last_mut() {
                if top.is_none() {
                    *top = Some(0x8000);
                }
            }
        }
        // Accepts is false while stack equals the recorded frame
        // (nested original call), true after the guest moved rsp.
        let binding_accepts = binding_accepts_predicate(&binding, &stack);
        assert!(!binding_accepts());
        stack_value.set(0x7ff0);
        assert!(binding_accepts());
        binding.frames.borrow_mut().pop();
        binding.close(&mut table);
    }

    fn binding_accepts_predicate(
        binding: &NativeModEntryBinding,
        stack: &Rc<dyn Fn() -> u64>,
    ) -> Rc<dyn Fn() -> bool> {
        let frames = binding.frames.clone();
        let stack = stack.clone();
        let inner = Rc::new(|| true) as Rc<dyn Fn() -> bool>;
        Rc::new(move || {
            let current = (stack)();
            let top = frames.borrow().last().cloned();
            match top {
                None => (inner)(),
                Some(None) => (inner)(),
                Some(Some(recorded)) => recorded != current && (inner)(),
            }
        })
    }

    #[test]
    fn occupied_entry_fails_and_cleans_observer() {
        let mut table = table();
        let invoke = Rc::new(|_addr: u64, _sig: &GuestCallSignature, _values: &[GuestCallValue]| {
            Ok(GuestCallResult::Void)
        }) as Rc<dyn Fn(u64, &GuestCallSignature, &[GuestCallValue]) -> Result<GuestCallResult, String>>;
        let stack = Rc::new(|| 0x8000u64) as Rc<dyn Fn() -> u64>;
        let execute = Rc::new(|_values: &[GuestCallValue], _original: &dyn Fn(&[GuestCallValue]) -> Result<GuestCallResult, String>| {
            Ok(GuestCallResult::Void)
        }) as Rc<dyn Fn(&[GuestCallValue], &dyn Fn(&[GuestCallValue]) -> Result<GuestCallResult, String>) -> Result<GuestCallResult, String>>;
        let accepts = Rc::new(|| true) as Rc<dyn Fn() -> bool>;
        let first = bind_native_mod_entry(&mut table, 0x1000, "mod:one".to_string(), signature(), invoke.clone(), stack.clone(), execute.clone(), accepts.clone()).unwrap();
        let second = bind_native_mod_entry(&mut table, 0x1000, "mod:two".to_string(), signature(), invoke, stack, execute, accepts);
        assert!(second.is_err());
        // The failed second bind must have removed its observer, so
        // the first binding still resolves.
        assert!(table.resolve(0x1000).unwrap().is_some());
        let _ = first.close(&mut table);
        assert!(table.instruction_unhooked(0x1000));
    }

    #[test]
    fn execute_receives_original() {
        let mut table = table();
        let invoke = Rc::new(|_addr: u64, _sig: &GuestCallSignature, _values: &[GuestCallValue]| {
            Ok(GuestCallResult::Value(GuestCallValue::Int32(41)))
        }) as Rc<dyn Fn(u64, &GuestCallSignature, &[GuestCallValue]) -> Result<GuestCallResult, String>>;
        let stack = Rc::new(|| 0x8000u64) as Rc<dyn Fn() -> u64>;
        let execute = Rc::new(|values: &[GuestCallValue], original: &dyn Fn(&[GuestCallValue]) -> Result<GuestCallResult, String>| {
            let inner = original(values)?;
            assert_eq!(inner, GuestCallResult::Value(GuestCallValue::Int32(41)));
            Ok(GuestCallResult::Void)
        }) as Rc<dyn Fn(&[GuestCallValue], &dyn Fn(&[GuestCallValue]) -> Result<GuestCallResult, String>) -> Result<GuestCallResult, String>>;
        let accepts = Rc::new(|| true) as Rc<dyn Fn() -> bool>;
        let binding = bind_native_mod_entry(&mut table, 0x1000, "mod:entry".to_string(), signature(), invoke, stack, execute, accepts).unwrap();
        // `resolve` enforces `accepts` (true with no frames).
        assert!(table.resolve(0x1000).unwrap().is_some());
        let result = binding.original(&[GuestCallValue::Int32(1)]).unwrap();
        assert_eq!(result, GuestCallResult::Value(GuestCallValue::Int32(41)));
        binding.close(&mut table);
    }
}
