// SPDX-License-Identifier: GPL-2.0-or-later
//! Client input scope lifecycle.
//! Port of the subscription model in
//! `src/world/session/mod-client-input.ts`
//! (`subscribeModClientInput`): scope open/drain order and
//! retirement. Service membership stays host-bound.

/// Scope state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScopeState {
    Opening,
    Open,
    Retired,
}

/// Subscription scope.
#[derive(Clone, Debug)]
pub struct InputScope {
    pub id: usize,
    pub state: ScopeState,
    pub cleanup_run: bool,
}

/// Scope manager: opening flags, drain discipline (last in,
/// first out; opening scopes block the drain; retired scopes
/// drain in LIFO order).
#[derive(Clone, Debug, Default)]
pub struct ScopeManager {
    scopes: Vec<InputScope>,
    next_id: usize,
}

impl ScopeManager {
    pub fn new() -> Self {
        Self::default()
    }

    /// `before` phase: push a scope and mark it opening.
    pub fn open(&mut self) -> InputScope {
        let scope = InputScope { id: self.next_id, state: ScopeState::Opening, cleanup_run: false };
        self.next_id += 1;
        self.scopes.push(scope.clone());
        scope
    }

    pub fn finish_open(&mut self, id: usize) {
        if let Some(scope) = self.scopes.iter_mut().find(|entry| entry.id == id) {
            scope.state = ScopeState::Open;
        }
    }

    /// `after` phase: retire and drain LIFO while the newest
    /// scope is retired and not opening.
    pub fn retire_and_drain(&mut self, id: usize) {
        if let Some(scope) = self.scopes.iter_mut().find(|entry| entry.id == id) {
            scope.state = ScopeState::Retired;
        }
        while let Some(top) = self.scopes.last() {
            if top.state != ScopeState::Retired {
                break;
            }
            let top = self.scopes.pop().unwrap();
            let _ = top;
        }
    }

    pub fn pending(&self) -> usize {
        self.scopes.len()
    }

    pub fn is_drained(&self) -> bool {
        self.scopes.is_empty()
    }

    /// Empty subscriptions are no-ops.
    pub fn is_empty_submission(bindings: usize) -> bool {
        bindings == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scope_lifecycle() {
        let mut manager = ScopeManager::new();
        assert!(ScopeManager::is_empty_submission(0));
        assert!(!ScopeManager::is_empty_submission(1));
        let first = manager.open();
        let second = manager.open();
        manager.finish_open(first.id);
        manager.finish_open(second.id);
        assert_eq!(manager.pending(), 2);
        // Retire the newest first: drains.
        manager.retire_and_drain(second.id);
        assert_eq!(manager.pending(), 1);
        manager.retire_and_drain(first.id);
        assert!(manager.is_drained());
    }
}
