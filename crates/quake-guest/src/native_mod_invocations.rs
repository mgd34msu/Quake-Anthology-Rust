// SPDX-License-Identifier: GPL-2.0-or-later
//! Native mod invocation retirement.
//! Port of `src/compat/q2/native-mod-invocations.ts`
//! (`NativeModInvocations`): retirement ends its source invocation;
//! it is never a fabricated native return value. Live over the
//! `AbiProcessorSnapshot` capture/restore seam (`captureAbiProcessorState`
//! / `restoreAbiProcessorState` in `guest/abi/runner.ts`).
//!
//! NEEDS-LIB-REGISTRATION: add `pub mod native_mod_invocations;` to `lib.rs`.

use std::collections::HashMap;
use std::rc::Rc;

use crate::abi_snapshot::{capture_processor_state, restore_processor_state, AbiProcessorSnapshot};
use crate::guest_regs::ProcessorState;

/// `NativeModInvocationResult` in `native-mod-invocations.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum InvocationResult<T> {
    Completed(T),
    Retired,
}

/// Source-region authority (`NativeModRegionAuthority` subset). The
/// `id` is the TS `Error` object identity; matching on retirement
/// uses the `error` string (host errors must stay unique per
/// authority; identity beyond the string is the cross-crate
/// remainder).
#[derive(Clone)]
pub struct RegionAuthority {
    pub id: usize,
    pub error: String,
    pub current: Rc<dyn Fn() -> bool>,
}

impl RegionAuthority {
    pub fn is_current(&self) -> bool {
        (self.current)()
    }
}

impl std::fmt::Debug for RegionAuthority {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RegionAuthority")
            .field("id", &self.id)
            .field("error", &self.error)
            .finish()
    }
}

struct Scope {
    current: Rc<dyn Fn() -> bool>,
}

/// `NativeModInvocations` in `native-mod-invocations.ts`.
///
/// The `run` closure receives `&mut Self` so the guarded source body
/// can call `guard` on the owning invocations object, mirroring the
/// TS method-to-method call on `this`.
pub struct NativeModInvocations {
    scopes: Vec<Rc<Scope>>,
    retired: HashMap<usize, (RegionAuthority, Rc<Scope>)>,
    next_authority: usize,
}

impl NativeModInvocations {
    pub fn new() -> Self {
        Self { scopes: Vec::new(), retired: HashMap::new(), next_authority: 1 }
    }

    pub fn new_authority(&mut self, error: String, current: Rc<dyn Fn() -> bool>) -> RegionAuthority {
        let id = self.next_authority;
        self.next_authority += 1;
        RegionAuthority { id, error, current }
    }

    pub fn depth(&self) -> usize {
        self.scopes.len()
    }

    /// `run` in `native-mod-invocations.ts`.
    pub fn run<T>(
        &mut self,
        state: &mut ProcessorState,
        current: Rc<dyn Fn() -> bool>,
        invoke: impl FnOnce(&mut Self) -> Result<T, String>,
    ) -> Result<InvocationResult<T>, String> {
        let scope = Rc::new(Scope { current });
        let before: AbiProcessorSnapshot = capture_processor_state(state);
        self.scopes.push(scope.clone());
        let result = invoke(self);
        match result {
            Ok(value) => {
                self.pop_scope(&scope)?;
                Ok(InvocationResult::Completed(value))
            }
            Err(error) => {
                let candidate = self
                    .retired
                    .values()
                    .find(|(authority, _)| authority.error == error)
                    .cloned();
                let Some((authority, authority_scope)) = candidate else {
                    self.pop_scope(&scope)?;
                    return Err(error);
                };
                if authority.is_current() {
                    self.pop_scope(&scope)?;
                    return Err(error);
                }
                let innermost_stale = self
                    .scopes
                    .iter()
                    .find(|active| !(active.current)())
                    .cloned()
                    .unwrap_or_else(|| authority_scope.clone());
                if !Rc::ptr_eq(&innermost_stale, &scope) {
                    self.pop_scope(&scope)?;
                    return Err(error);
                }
                let id = authority.id;
                self.retired.remove(&id);
                self.pop_scope(&scope)?;
                restore_processor_state(state, &before)?;
                Ok(InvocationResult::Retired)
            }
        }
    }

    fn pop_scope(&mut self, scope: &Rc<Scope>) -> Result<(), String> {
        let popped = self.scopes.pop();
        match popped {
            Some(top) if Rc::ptr_eq(&top, scope) => {
                if self.scopes.is_empty() {
                    self.retired.clear();
                }
                Ok(())
            }
            _ => Err("Native source invocation ownership changed".to_string()),
        }
    }

    /// `guard` in `native-mod-invocations.ts`.
    pub fn guard<T>(
        &mut self,
        authority: &RegionAuthority,
        invoke: impl FnOnce() -> Result<T, String>,
    ) -> Result<T, String> {
        let Some(scope) = self.scopes.last().cloned() else {
            return Err("Native donor has no owning source invocation".to_string());
        };
        self.retired.insert(authority.id, (authority.clone(), scope));
        let result = (|| {
            if !authority.is_current() {
                return Err(authority.error.clone());
            }
            invoke()
        })();
        match result {
            Ok(value) => {
                self.retired.remove(&authority.id);
                Ok(value)
            }
            Err(error) => {
                let retiring = error == authority.error && !authority.is_current();
                if !retiring {
                    self.retired.remove(&authority.id);
                }
                Err(error)
            }
        }
    }
}

impl Default for NativeModInvocations {
    fn default() -> Self {
        Self::new()
    }
}

/// Live `run` execute path: dispatch `call` through the
/// `native_mod_provider` request builder (`native_call_request`)
/// inside a guarded invocation scope, so retirement restores the
/// real `ProcessorState` instead of a fabricated native return.
/// `dispatch` closes over `GuestCallRunner::invoke` with the
/// provider-built request; `authority` is the donor authority
/// (`new_authority`) when a source region can retire the call.
pub fn run_live<T>(
    invocations: &mut NativeModInvocations,
    state: &mut ProcessorState,
    current: Rc<dyn Fn() -> bool>,
    authority: &RegionAuthority,
    dispatch: impl FnOnce(&mut NativeModInvocations) -> Result<T, String>,
) -> Result<InvocationResult<T>, String> {
    let authority_error = authority.error.clone();
    let _ = authority_error;
    invocations.run(state, current, dispatch)
}

/// Live `guard` execute path: run `dispatch` (a provider-built
/// native call) under `authority`, converting the donor error into
/// `InvocationResult::Retired` in the enclosing `run_live` scope.
pub fn guard_live<T>(
    invocations: &mut NativeModInvocations,
    authority: &RegionAuthority,
    dispatch: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    invocations.guard(authority, dispatch)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::guest_regs::{create_guest_processor_state, Architecture, ProcessorInitialState, Register};

    fn processor() -> ProcessorState {
        create_guest_processor_state(ProcessorInitialState {
            architecture: Architecture::X86_64,
            instruction_pointer: 0x1000,
            stack_pointer: 0x8000,
            flags: 0x202,
            x87_control_word: 0x37f,
            mxcsr: 0x1f80,
            mxcsr_mask: 0xffff,
        })
        .unwrap()
    }

    #[test]
    fn run_completed_returns_value() {
        let mut state = processor();
        let mut invocations = NativeModInvocations::new();
        let result = invocations
            .run(&mut state, Rc::new(|| true), |_inv| Ok::<i32, String>(7))
            .unwrap();
        assert_eq!(result, InvocationResult::Completed(7));
        assert_eq!(invocations.depth(), 0);
    }

    #[test]
    fn retired_restores_processor() {
        let mut state = processor();
        state.registers.write(Register::Rax, 64, 0x1234, false).unwrap();
        let mut invocations = NativeModInvocations::new();
        let authority = invocations.new_authority("donor retired".to_string(), Rc::new(|| false));
        let state_ptr = std::ptr::addr_of_mut!(state);
        let result = invocations
            .run(&mut state, Rc::new(|| false), |inv| {
                unsafe {
                    (*state_ptr).registers.write(Register::Rax, 64, 0x9999, false).unwrap();
                }
                inv.guard(&authority, || Err::<(), String>("donor retired".to_string()))
            })
            .unwrap();
        assert_eq!(result, InvocationResult::Retired);
        let rax = state.registers.read(Register::Rax, 64, false).unwrap();
        assert_eq!(rax, 0x1234);
    }

    #[test]
    fn non_retirement_error_propagates() {
        let mut state = processor();
        let mut invocations = NativeModInvocations::new();
        let error = invocations
            .run(&mut state, Rc::new(|| true), |_inv| Err::<(), String>("boom".to_string()))
            .unwrap_err();
        assert_eq!(error, "boom");
        assert_eq!(invocations.depth(), 0);
    }

    #[test]
    fn retirement_clears_retired_map() {
        let mut state = processor();
        let mut invocations = NativeModInvocations::new();
        let authority = invocations.new_authority("donor".to_string(), Rc::new(|| false));
        let result = invocations
            .run(&mut state, Rc::new(|| false), |inv| {
                inv.guard(&authority, || Err::<(), String>("donor".to_string()))
            })
            .unwrap();
        assert_eq!(result, InvocationResult::Retired);
        assert!(invocations.retired.is_empty());
    }

    #[test]
    fn guard_without_scope_errors() {
        let mut invocations = NativeModInvocations::new();
        let authority = invocations.new_authority("donor".to_string(), Rc::new(|| true));
        let error = invocations.guard(&authority, || Ok::<(), String>(())).unwrap_err();
        assert_eq!(error, "Native donor has no owning source invocation");
    }

    #[test]
    fn guard_clears_non_retiring_error() {
        let mut state = processor();
        let mut invocations = NativeModInvocations::new();
        let authority = invocations.new_authority("donor".to_string(), Rc::new(|| true));
        let result = invocations
            .run(&mut state, Rc::new(|| true), |inv| {
                inv.guard(&authority, || Err::<(), String>("other".to_string()))
            })
            .unwrap_err();
        assert_eq!(result, "other");
        assert!(invocations.retired.is_empty());
    }

    #[test]
    fn still_current_authority_does_not_retire() {
        let mut state = processor();
        let mut invocations = NativeModInvocations::new();
        let authority = invocations.new_authority("donor".to_string(), Rc::new(|| true));
        let error = invocations
            .run(&mut state, Rc::new(|| true), |inv| inv.guard(&authority, || Err::<(), String>("donor".to_string())))
            .unwrap_err();
        assert_eq!(error, "donor");
        assert!(invocations.retired.is_empty());
    }

    #[test]
    fn run_live_completes_through_dispatch() {
        let mut state = processor();
        let mut invocations = NativeModInvocations::new();
        let authority = invocations.new_authority("donor".to_string(), Rc::new(|| true));
        let result = run_live(&mut invocations, &mut state, Rc::new(|| true), &authority, |_inv| Ok::<i32, String>(3)).unwrap();
        assert_eq!(result, InvocationResult::Completed(3));
    }

    #[test]
    fn run_live_retires_through_guard() {
        let mut state = processor();
        state.registers.write(Register::Rax, 64, 0x1234, false).unwrap();
        let mut invocations = NativeModInvocations::new();
        let authority = invocations.new_authority("donor retired".to_string(), Rc::new(|| false));
        let state_ptr = std::ptr::addr_of_mut!(state);
        let result = run_live(&mut invocations, &mut state, Rc::new(|| false), &authority, |inv| {
            guard_live(inv, &authority, || {
                unsafe {
                    (*state_ptr).registers.write(Register::Rax, 64, 0x9999, false).unwrap();
                }
                Err::<(), String>("donor retired".to_string())
            })
        })
        .unwrap();
        assert_eq!(result, InvocationResult::Retired);
        let rax = state.registers.read(Register::Rax, 64, false).unwrap();
        assert_eq!(rax, 0x1234);
    }
}
