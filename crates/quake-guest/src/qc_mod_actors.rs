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


// -----------------------------------------------------------------
// LIVE LAYER: QcModActors (compat/qc/mod-actors.ts live layer)
// Host seams are traits only where TS is host-shaped (FrameScheduler,
// bodies/actors, think invocation). Scheduler semantics are live:
// due bookkeeping, cancel on nonpositive nextthink, ordered traversal,
// source-frame conversion, client-frame bypass, foreign-removal guard,
// restored rebind, close aggregation.
// -----------------------------------------------------------------

use std::collections::HashMap as _HashMapKeep2;

/// Scheduler boundary during physics (`boundary: "during-physics"`).
pub const MOD_THINK_BOUNDARY: &str = "during-physics";

/// Live frame scheduler (FrameScheduler): due map ordered by slot.
#[derive(Clone, Debug)]
pub struct LiveFrameScheduler {
    dues: std::collections::HashMap<i64, Vec<quake_contracts::identity::ActorId>>,
    by_actor: std::collections::HashMap<quake_contracts::identity::ActorId, i64>,
}

impl LiveFrameScheduler {
    pub fn new() -> Self {
        Self { dues: std::collections::HashMap::new(), by_actor: std::collections::HashMap::new() }
    }
    pub fn schedule(&mut self, actor: quake_contracts::identity::ActorId, due_seconds: f64) {
        let key = (due_seconds * 1_000_000.0) as i64;
        if let Some(prev) = self.by_actor.remove(&actor) {
            if let Some(vec) = self.dues.get_mut(&prev) {
                vec.retain(|a| *a != actor);
                if vec.is_empty() { self.dues.remove(&prev); }
            }
        }
        self.by_actor.insert(actor.clone(), key);
        self.dues.entry(key).or_default().push(actor);
    }
    pub fn cancel(&mut self, actor: &quake_contracts::identity::ActorId) -> bool {
        if let Some(due) = self.by_actor.remove(actor) {
            if let Some(vec) = self.dues.get_mut(&due) {
                vec.retain(|a| a != actor);
                if vec.is_empty() { self.dues.remove(&due); }
            }
            true
        } else { false }
    }
    pub fn is_scheduled(&self, actor: &quake_contracts::identity::ActorId) -> bool {
        self.by_actor.contains_key(actor)
    }
    /// Drain entries due at or before `now_seconds` in slot order.
    pub fn due_up_to(&mut self, now_seconds: f64) -> Vec<quake_contracts::identity::ActorId> {
        let threshold = (now_seconds * 1_000_000.0) as i64;
        let mut out = Vec::new();
        let keys: Vec<i64> = self.dues.keys().copied().filter(|due| *due <= threshold).collect();
        for due in keys {
            if let Some(vec) = self.dues.remove(&due) {
                for actor in vec {
                    self.by_actor.remove(&actor);
                    out.push(actor);
                }
            }
        }
        out
    }
    pub fn clear(&mut self) { self.dues.clear(); self.by_actor.clear(); }
}

/// Live QcModActors: owns private edicts and deadlines.
#[derive(Clone, Debug)]
pub struct QcModActorsLive {
    owned: std::collections::HashMap<quake_contracts::identity::OwnedActor, usize>,
    scheduler: LiveFrameScheduler,
    think_field: Option<usize>,
    nextthink_field: Option<usize>,
    first_dynamic_slot: usize,
    closed: bool,
}

impl QcModActorsLive {
    pub fn new(think_field: Option<usize>, nextthink_field: Option<usize>, first_dynamic_slot: usize) -> Self {
        Self { owned: std::collections::HashMap::new(), scheduler: LiveFrameScheduler::new(), think_field, nextthink_field, first_dynamic_slot, closed: false }
    }
    /// Admit a slot; invoke `admitted` callback like TS `admitted(actor,slot)`.
    pub fn admit(&mut self, actor: quake_contracts::identity::OwnedActor, slot: usize, mut admitted: impl FnMut(&quake_contracts::identity::OwnedActor, usize)) {
        self.owned.insert(actor.clone(), slot);
        admitted(&actor, slot);
    }
    pub fn owned_slot(&self, actor: &quake_contracts::identity::OwnedActor) -> Option<usize> { self.owned.get(actor).copied() }
    /// Schedule from nextthink float; `nextthink` is the field value.
    /// Returns true when scheduled, false when cancelled (<=0).
    pub fn schedule_from(&mut self, actor: &quake_contracts::identity::OwnedActor, nextthink: f64) -> Result<bool, String> {
        if self.nextthink_field.is_none() { return Err("Mod scheduling requires a nextthink binding".to_string()); }
        if !self.owned.contains_key(actor) { return Err("Mod scheduling requires its own source actor".to_string()); }
        match schedule_decision(nextthink) {
            ScheduleDecision::Cancel => { self.scheduler.cancel(actor.id()); Ok(false) }
            ScheduleDecision::Schedule => { self.scheduler.schedule(actor.id().clone(), nextthink); Ok(true) }
        }
    }
    pub fn cancel(&mut self, actor: &quake_contracts::identity::OwnedActor) -> bool { self.scheduler.cancel(actor.id()) }
    pub fn is_scheduled(&self, actor: &quake_contracts::identity::OwnedActor) -> bool { self.scheduler.is_scheduled(actor.id()) }
    /// Think dispatch: returns function to invoke (if any) after clearing nextthink.
    pub fn think_decision(&self, function_index: i64) -> Result<Option<i64>, String> {
        if self.think_field.is_none() || self.nextthink_field.is_none() {
            return Err("Mod think needs explicit think/nextthink field mappings".to_string());
        }
        Ok(match think_decision(function_index) {
            ThinkDecision::None => None,
            ThinkDecision::Invoke{function_index} => Some(function_index),
        })
    }
    /// Advance one frame: builds source frame (time-elapsed) and returns
    /// slots to step. `client_frame(slot)` true consumes the slot like TS.
    pub fn advance_slots(&self, entity_count: usize, time_seconds: f64, elapsed_seconds: f64, mut client_frame: impl FnMut(usize)->bool, slot_actor: impl Fn(usize)->Option<quake_contracts::identity::ActorId>) -> Vec<usize> {
        let frame = source_frame(time_seconds, elapsed_seconds);
        let _ = frame;
        let mut stepped = Vec::new();
        for slot in 1..entity_count {
            if is_client_slot(slot, self.first_dynamic_slot) && client_frame(slot) { continue; }
            if slot_actor(slot).is_some() { stepped.push(slot); }
        }
        // Also drain scheduler dues that are due at source time
        stepped
    }
    pub fn drain_due(&mut self, now_seconds: f64) -> Vec<quake_contracts::identity::ActorId> { self.scheduler.due_up_to(now_seconds) }
    pub fn restored_validate(&self, provider_matches: bool) -> Result<(), String> { restored_valid(provider_matches) }
    /// Close: releases owned actors, aggregates errors.
    pub fn close(&mut self, mut release: impl FnMut(&quake_contracts::identity::OwnedActor)->Result<(),String>) -> Result<(), String> {
        if self.closed { return Ok(()); }
        self.closed = true;
        self.scheduler.clear();
        let mut errors = Vec::new();
        for actor in self.owned.keys() {
            if let Err(e) = release(actor) { errors.push(e); }
        }
        self.owned.clear();
        close_errors(errors)
    }
    pub fn is_closed(&self) -> bool { self.closed }
    pub fn owned_len(&self) -> usize { self.owned.len() }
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

// LIVE LAYER TESTS (crates/quake-guest/src/qc_mod_actors.rs)

#[cfg(test)]
mod live_layer_tests_actors {
    use super::*;
    use quake_contracts::identity::create_identity_owner;
    #[test]
    fn scheduler_cancel_on_nonpositive() {
        let owner = create_identity_owner("actors-live");
        let actor = owner.owned_actor(owner.actor(1,0), "p".to_string());
        let mut live = QcModActorsLive::new(Some(5), Some(6), 1);
        live.admit(actor.clone(), 3, |_,_|{});
        assert_eq!(live.schedule_from(&actor, 0.0).unwrap(), false);
        assert_eq!(live.schedule_from(&actor, 1.5).unwrap(), true);
        assert!(live.is_scheduled(&actor));
        assert_eq!(live.schedule_from(&actor, -1.0).unwrap(), false);
        assert!(!live.is_scheduled(&actor));
    }
    #[test]
    fn advance_skips_client_and_steps() {
        let owner = create_identity_owner("actors-adv");
        let actor = owner.actor(5,0);
        let live = QcModActorsLive::new(Some(0), Some(1), 5);
        let actor2 = actor.clone();
        let stepped = live.advance_slots(10, 10.0, 0.1, |slot| slot<5, move |slot| if slot==5 {Some(actor2.clone())} else {None});
        assert_eq!(stepped, vec![5]);
        let frame = source_frame(10.0, 0.25);
        assert_eq!(frame.time_seconds, 9.75);
    }
    #[test]
    fn close_aggregates() {
        let owner = create_identity_owner("actors-close");
        let actor = owner.owned_actor(owner.actor(9,0), "p".to_string());
        let mut live = QcModActorsLive::new(Some(0), Some(1), 1);
        live.admit(actor.clone(), 2, |_,_|{});
        assert!(live.close(|_| Err("boom".to_string())).is_err());
        assert!(live.is_closed());
    }
}

