// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeC mod actor scheduling kernels.
//! Port of `src/compat/qc/mod-actors.ts` (`QcModActors`): clock
//! profile selection, nextthink scheduling decisions, frame-time
//! conversion for `advance`, think dispatch, foreign-removal
//! guards, restore validation, and close error aggregation.
//! The live `FrameScheduler` and slot storage answer through seams.

use std::collections::HashMap;

use quake_contracts::identity::{ActorId, OwnedActor};

/// Clock profile (`QcModActors` scheduler clock).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ModClock {
    QuakeWorld,
    NetQuake,
}

/// `clock` selection: QuakeWorld programs use the command cap.
pub fn mod_clock(is_quakeworld: bool) -> ModClock {
    if is_quakeworld {
        ModClock::QuakeWorld
    } else {
        ModClock::NetQuake
    }
}

/// `schedule` decision: a nonpositive nextthink cancels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScheduleDecision {
    Cancel,
    Schedule,
}

pub fn schedule_decision(nextthink: f64) -> ScheduleDecision {
    if nextthink <= 0.0 {
        ScheduleDecision::Cancel
    } else {
        ScheduleDecision::Schedule
    }
}

/// `advance` source-frame conversion: the source frame is the
/// current frame stepped back by elapsed (both in seconds).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SourceFrame {
    pub time_seconds: f64,
    pub elapsed_seconds: f64,
}

pub fn source_frame(time_seconds: f64, elapsed_seconds: f64) -> SourceFrame {
    SourceFrame { time_seconds: time_seconds - elapsed_seconds, elapsed_seconds }
}

/// `think` dispatch: index 0 means no callback.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThinkDecision {
    None,
    Invoke { function_index: i64 },
}

pub fn think_decision(function_index: i64) -> ThinkDecision {
    if function_index == 0 {
        ThinkDecision::None
    } else {
        ThinkDecision::Invoke { function_index }
    }
}

/// `schedule` source-slot guard: the actor must be owned here.
pub fn schedule_admissible(owned: &HashMap<OwnedActor, usize>, actor: &OwnedActor) -> Result<(), String> {
    if !owned.contains_key(actor) {
        return Err("Mod scheduling requires its own source actor".to_string());
    }
    Ok(())
}

/// `remove` guard: foreign source removal needs its owner.
pub fn remove_admissible(owned: &HashMap<OwnedActor, usize>, actor: &OwnedActor) -> Result<(), String> {
    if owned.contains_key(actor) {
        Ok(())
    } else {
        Err("Mod remove requires its own actor; foreign source removal needs its owner continuation".to_string())
    }
}

/// `restored` validation: the saved actor must keep its provider.
pub fn restored_valid(provider_matches: bool) -> Result<(), String> {
    if !provider_matches {
        return Err("Saved mod actor lost its source slot".to_string());
    }
    Ok(())
}

/// `schedule` callback name (`quakec:mod-think`).
pub const MOD_THINK_CALLBACK: &str = "quakec:mod-think";

/// Whether a slot is below the first dynamic slot (client frame).
pub fn is_client_slot(slot: usize, first_dynamic_slot: usize) -> bool {
    slot < first_dynamic_slot
}

/// `close` error aggregation (`AggregateError` semantics).
pub fn close_errors(errors: Vec<String>) -> Result<(), String> {
    if errors.is_empty() {
        Ok(())
    } else {
        Err(format!("Mod actor release failed: {}", errors.join("; ")))
    }
}

/// Client-frame handling outcome for one slot in `advance`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AdvanceStep {
    /// Client frame consumed the slot.
    ClientFrame,
    /// Step the actor (and its scheduler).
    Step,
    /// Nothing at this slot.
    Idle,
}

pub fn advance_step(has_client_frame: bool, has_actor: bool) -> AdvanceStep {
    if has_client_frame {
        AdvanceStep::ClientFrame
    } else if has_actor {
        AdvanceStep::Step
    } else {
        AdvanceStep::Idle
    }
}

/// Owned-actor lookup for think scheduling (`owned.get(actor)`).
pub fn owned_slot(owned: &HashMap<OwnedActor, usize>, actor: &OwnedActor) -> Option<usize> {
    owned.get(actor).copied()
}

/// Actor identity helper for tests: the `ActorId` part of an owned actor.
pub fn owned_id(actor: &OwnedActor) -> &ActorId {
    actor.id()
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::identity::create_identity_owner;

    #[test]
    fn clock_selection() {
        assert_eq!(mod_clock(true), ModClock::QuakeWorld);
        assert_eq!(mod_clock(false), ModClock::NetQuake);
    }

    #[test]
    fn scheduling_boundaries() {
        assert_eq!(schedule_decision(0.0), ScheduleDecision::Cancel);
        assert_eq!(schedule_decision(-1.0), ScheduleDecision::Cancel);
        assert_eq!(schedule_decision(f64::EPSILON), ScheduleDecision::Schedule);
        assert_eq!(think_decision(0), ThinkDecision::None);
        assert_eq!(think_decision(7), ThinkDecision::Invoke { function_index: 7 });
        assert_eq!(advance_step(true, true), AdvanceStep::ClientFrame);
        assert_eq!(advance_step(false, true), AdvanceStep::Step);
        assert_eq!(advance_step(false, false), AdvanceStep::Idle);
        assert!(is_client_slot(2, 5));
        assert!(!is_client_slot(5, 5));
    }

    #[test]
    fn frame_conversion() {
        let frame = source_frame(10.0, 0.25);
        assert_eq!(frame.time_seconds, 9.75);
        assert_eq!(frame.elapsed_seconds, 0.25);
    }

    #[test]
    fn ownership_guards() {
        let owner = create_identity_owner("actors");
        let actor = owner.owned_actor(owner.actor(1, 0), "mod".to_string());
        let foreign = owner.owned_actor(owner.actor(2, 0), "mod".to_string());
        let mut owned: HashMap<OwnedActor, usize> = HashMap::new();
        owned.insert(actor.clone(), 3);
        assert_eq!(owned_slot(&owned, &actor), Some(3));
        assert!(schedule_admissible(&owned, &actor).is_ok());
        assert!(schedule_admissible(&owned, &foreign).is_err());
        assert!(remove_admissible(&owned, &actor).is_ok());
        assert!(remove_admissible(&owned, &foreign).is_err());
        assert!(restored_valid(true).is_ok());
        assert!(restored_valid(false).is_err());
        assert_eq!(owned_id(&actor), actor.id());
    }

    #[test]
    fn close_aggregation() {
        assert!(close_errors(vec![]).is_ok());
        assert_eq!(close_errors(vec!["boom".to_string()]).unwrap_err(), "Mod actor release failed: boom");
    }
}
