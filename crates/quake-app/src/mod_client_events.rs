// SPDX-License-Identifier: GPL-2.0-or-later
//! Mod client events.
//! Port of the event shapes in
//! `src/world/session/mod-clients.ts`: client lifecycle events
//! and application phases.

/// Client lifecycle kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModClientEventKind {
    Admitted,
    Userinfo,
    Disconnecting,
}

/// `ModClientEvent` in `src/world/session/mod-clients.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct ModClientEvent {
    pub kind: ModClientEventKind,
    pub client_slot: u32,
    pub actor_slot: u32,
}

/// Application phase.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApplicationPhase {
    Before,
    After,
}

/// Application outcome.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApplicationOutcome {
    Completed,
    ActorRemoved,
    Failed,
}

/// `ModClientApplicationEvent` phase/outcome view.
#[derive(Clone, Debug, PartialEq)]
pub struct ModClientApplicationEvent {
    pub phase: ApplicationPhase,
    pub outcome: Option<ApplicationOutcome>,
    pub actor_slot: u32,
}

/// Client command scope.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommandScope {
    ClientCommand,
    MovementSlice,
}

/// Application phase text.
pub fn phase_name(phase: ApplicationPhase) -> &'static str {
    match phase {
        ApplicationPhase::Before => "before",
        ApplicationPhase::After => "after",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_events() {
        let event = ModClientEvent {
            kind: ModClientEventKind::Admitted,
            client_slot: 0,
            actor_slot: 1,
        };
        assert_eq!(event.kind, ModClientEventKind::Admitted);
        let app = ModClientApplicationEvent {
            phase: ApplicationPhase::Before,
            outcome: None,
            actor_slot: 1,
        };
        assert_eq!(phase_name(app.phase), "before");
        assert_eq!(app.outcome, None);
        let after = ModClientApplicationEvent {
            phase: ApplicationPhase::After,
            outcome: Some(ApplicationOutcome::ActorRemoved),
            actor_slot: 1,
        };
        assert_eq!(after.outcome, Some(ApplicationOutcome::ActorRemoved));
        assert_eq!(CommandScope::MovementSlice as u8, 1);
    }
}
