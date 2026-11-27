// SPDX-License-Identifier: GPL-2.0-or-later
//! Frame scheduler. Port of `src/world/scheduler.ts` (ordering + think time + result).

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use quake_contracts::identity::{same_actor, ActorId, CallbackId, OwnedActor, ProviderId};
use quake_contracts::time::{
    ClockProfile, FrameContext, FrameOrdering, FramePhase, SourceTime, ThinkBoundary, ThinkTiming,
};
use quake_contracts::world::{ActorSchedule, ScheduledThink};

use crate::actors::ThinkCallback;
use crate::clocks::{same_time_unit, validate_time};
use crate::registry::SessionActorRegistry;

/// Deadlines select eligibility; source traversal selects execution order.
#[derive(Debug)]
pub struct InvocationOrder<'a> {
    pub source_slot: u32,
    pub sequence: u64,
    pub _marker: std::marker::PhantomData<&'a ()>,
}

/// Invocation identity for ordering: provider, source slot, sequence.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvocationOrderWithProvider {
    pub provider: quake_contracts::identity::ProviderId,
    pub source_slot: u32,
    pub sequence: u64,
}

/// `ThinkResult` "not-run" reason in `world/scheduler.ts`:
/// `"unscheduled" | "boundary" | "not-due" | "stale"`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThinkNotRunReason {
    Unscheduled,
    Boundary,
    NotDue,
    Stale,
}

impl ThinkNotRunReason {
    pub fn name(self) -> &'static str {
        match self {
            ThinkNotRunReason::Unscheduled => "unscheduled",
            ThinkNotRunReason::Boundary => "boundary",
            ThinkNotRunReason::NotDue => "not-due",
            ThinkNotRunReason::Stale => "stale",
        }
    }
}

/// `ThinkResult` in `world/scheduler.ts`:
/// `{ kind: "not-run", reason }` vs `{ kind: "ran", invocations, alive }`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThinkResult {
    NotRun { reason: ThinkNotRunReason },
    Ran { invocations: u64, alive: bool },
}

impl ThinkResult {
    pub fn kind(self) -> &'static str {
        match self {
            ThinkResult::NotRun { .. } => "not-run",
            ThinkResult::Ran { .. } => "ran",
        }
    }
}

/// `FrameScheduler.result` in `world/scheduler.ts`: zero invocations
/// reports the given not-run reason, otherwise reports the run count
/// and liveness. `alive` is passed in by the caller (TS reads it from
/// the actor registry via `isLive`).
pub fn think_result(invocations: u64, alive: bool, reason: ThinkNotRunReason) -> ThinkResult {
    if invocations == 0 {
        ThinkResult::NotRun { reason }
    } else {
        ThinkResult::Ran { invocations, alive }
    }
}

/// `compareInvocationOrder` in `world/scheduler.ts`: provider rank under
/// mixed ordering, then source slot, then sequence.
pub fn compare_invocation_order(
    ordering: &quake_contracts::time::FrameOrdering,
    left: &InvocationOrderWithProvider,
    right: &InvocationOrderWithProvider,
) -> std::cmp::Ordering {
    if let quake_contracts::time::FrameOrdering::Mixed { providers } = ordering {
        let left_provider = providers
            .iter()
            .position(|provider| *provider == left.provider)
            .expect("Provider is absent from mixed frame ordering");
        let right_provider = providers
            .iter()
            .position(|provider| *provider == right.provider)
            .expect("Provider is absent from mixed frame ordering");
        if left_provider != right_provider {
            return left_provider.cmp(&right_provider);
        }
    }
    left.source_slot
        .cmp(&right.source_slot)
        .then(left.sequence.cmp(&right.sequence))
}

/// null means not due; the returned time is the time visible inside the callback.
pub fn think_callback_time(
    profile: &ClockProfile,
    due: SourceTime,
    frame: &FrameContext,
) -> Option<SourceTime> {
    validate_time(&due);
    validate_time(&frame.time);
    validate_time(&frame.elapsed);
    same_time_unit(&due, &frame.time);
    same_time_unit(&frame.time, &frame.elapsed);
    assert!(
        frame.elapsed.value() >= 0.0,
        "Frame elapsed time cannot be negative"
    );
    let seconds = matches!(
        profile,
        ClockProfile::Q1Netquake { .. }
            | ClockProfile::Q1Quakeworld { .. }
            | ClockProfile::Q2Classic { .. }
    );
    let is_seconds = matches!(due, SourceTime::Seconds(_));
    assert!(
        is_seconds == seconds,
        "Think clock has the wrong source unit"
    );
    if due.value() <= 0.0 {
        return None;
    }
    match profile {
        ClockProfile::Q1Netquake { .. } | ClockProfile::Q1Quakeworld { .. } => {
            if due.value() > frame.time.value() + frame.elapsed.value() {
                None
            } else {
                Some(SourceTime::seconds(due.value().max(frame.time.value())))
            }
        }
        ClockProfile::Q2Classic { .. } => {
            if due.value() > frame.time.value() + 0.001 {
                None
            } else {
                Some(frame.time)
            }
        }
        ClockProfile::Q2Rerelease { .. } => {
            if due.value() > frame.time.value() {
                None
            } else {
                Some(frame.time)
            }
        }
        ClockProfile::Q3 { .. } => {
            if (due.value() as f32 as f64) > frame.time.value() {
                None
            } else {
                Some(frame.time)
            }
        }
    }
}

/// `PendingThink` in `world/scheduler.ts`: a `ScheduledThink` plus its
/// owning actor, so dispatch runs the owner registered at schedule time.
#[derive(Clone, Debug, PartialEq)]
pub struct PendingThink {
    pub actor: ActorId,
    pub owned: OwnedActor,
    pub callback: CallbackId,
    pub timing: ThinkTiming,
}

/// `SchedulerOptions` in `world/scheduler.ts`.
pub struct SchedulerOptions<'a> {
    pub actors: &'a SessionActorRegistry,
    pub ordering: FrameOrdering,
    pub clocks: Vec<(ProviderId, ClockProfile)>,
    pub source_slot: Option<Box<dyn Fn(&ActorId) -> Option<u32> + 'a>>,
    pub execution_provider: Option<Box<dyn Fn(&ActorId) -> Option<ProviderId> + 'a>>,
    pub resolve: Box<dyn Fn(&ProviderId, &CallbackId) -> Option<ThinkCallback> + 'a>,
}

/// `FrameScheduler` in `world/scheduler.ts` (implements `ActorSchedule`).
/// `scheduled` keyed by `ActorId.slot`; `RefCell` lets `pending(&self)`
/// stale-delete and lets a think callback reenter via `&self` while
/// `run` holds no borrow across the callback.
pub struct FrameScheduler<'a> {
    actors: &'a SessionActorRegistry,
    ordering: FrameOrdering,
    profiles: HashMap<ProviderId, ClockProfile>,
    provider_ranks: HashMap<ProviderId, usize>,
    scheduled: RefCell<HashMap<u32, PendingThink>>,
    closed: Cell<bool>,
    source_slot: Option<Box<dyn Fn(&ActorId) -> Option<u32> + 'a>>,
    execution_provider: Option<Box<dyn Fn(&ActorId) -> Option<ProviderId> + 'a>>,
    resolve: Box<dyn Fn(&ProviderId, &CallbackId) -> Option<ThinkCallback> + 'a>,
}

impl<'a> FrameScheduler<'a> {
    pub fn new(options: SchedulerOptions<'a>) -> Self {
        let SchedulerOptions {
            actors,
            ordering,
            clocks,
            source_slot,
            execution_provider,
            resolve,
        } = options;
        let mut profiles: HashMap<ProviderId, ClockProfile> = HashMap::new();
        for (provider, profile) in clocks {
            if profiles.contains_key(&provider) {
                panic!("Duplicate scheduler clock: {provider}");
            }
            profiles.insert(provider, profile);
        }
        let mut provider_ranks: HashMap<ProviderId, usize> = HashMap::new();
        if let FrameOrdering::Mixed { providers } = &ordering {
            for (rank, provider) in providers.iter().enumerate() {
                if provider_ranks.contains_key(provider) {
                    panic!("Duplicate provider in frame order: {provider}");
                }
                provider_ranks.insert(provider.clone(), rank);
                if !profiles.contains_key(provider) {
                    panic!("Missing scheduler clock: {provider}");
                }
            }
        }
        FrameScheduler {
            actors,
            ordering,
            profiles,
            provider_ranks,
            scheduled: RefCell::new(HashMap::new()),
            closed: Cell::new(false),
            source_slot,
            execution_provider,
            resolve,
        }
    }

    fn profile(&self, provider: &str) -> ClockProfile {
        if let Some(profile) = self.profiles.get(provider) {
            profile.clone()
        } else if let FrameOrdering::Native { clock } = &self.ordering {
            clock.clone()
        } else {
            panic!("Missing scheduler clock: {provider}")
        }
    }

    fn assert_open(&self) {
        if self.closed.get() {
            panic!("Frame scheduler is closed");
        }
    }

    fn assert_owned(&self, actor: &OwnedActor) {
        let Some((observed_owner, _definition)) = self.actors.observe(actor.id()) else {
            panic!("Cannot schedule a stale or foreign actor");
        };
        if observed_owner.as_str() != actor.owner() {
            panic!("Cannot schedule a stale or foreign actor");
        }
    }

    pub fn schedule(&self, actor: &OwnedActor, callback: &CallbackId, timing: ThinkTiming) {
        self.assert_open();
        self.assert_owned(actor);
        let execution_provider: ProviderId = timing
            .execution_provider
            .clone()
            .unwrap_or_else(|| actor.owner().to_string());
        let registered: ProviderId = self
            .execution_provider
            .as_ref()
            .and_then(|f| (*f)(actor.id()))
            .unwrap_or_else(|| actor.owner().to_string());
        if execution_provider != registered {
            panic!("Think execution provider disagrees with the actor's registered continuation");
        }
        if execution_provider.as_str() != actor.owner()
            && !self.profiles.contains_key(&execution_provider)
        {
            panic!("Selected execution requires its registered source clock");
        }
        self.profile(&execution_provider);
        validate_time(&timing.due);
        if !same_actor(actor.id(), &timing.order.actor)
            || actor.owner() != timing.order.provider.as_str()
        {
            panic!("Think order must name its owning actor and provider");
        }
        if matches!(self.ordering, FrameOrdering::Mixed { .. })
            && !self.provider_ranks.contains_key(actor.owner())
        {
            panic!("Provider is absent from mixed frame ordering");
        }
        let source_slot: u32 = self
            .source_slot
            .as_ref()
            .and_then(|f| (*f)(actor.id()))
            .unwrap_or_else(|| actor.id().slot());
        let _validated_source_slot = source_slot;
        self.scheduled.borrow_mut().insert(
            actor.id().slot(),
            PendingThink {
                actor: actor.id().clone(),
                owned: actor.clone(),
                callback: callback.clone(),
                timing,
            },
        );
    }

    pub fn cancel(&self, actor: &OwnedActor) {
        self.assert_open();
        let should_remove = {
            let scheduled = self.scheduled.borrow();
            match scheduled.get(&actor.id().slot()) {
                Some(pending) if same_actor(&pending.actor, actor.id()) => {
                    if pending.owned.owner() != actor.owner() {
                        panic!("Cannot cancel another provider's think");
                    }
                    true
                }
                _ => false,
            }
        };
        if should_remove {
            self.scheduled.borrow_mut().remove(&actor.id().slot());
        }
    }

    pub fn pending(&self, actor: &ActorId) -> Option<ScheduledThink> {
        self.assert_open();
        let pending = {
            let scheduled = self.scheduled.borrow();
            match scheduled.get(&actor.slot()) {
                Some(pending) if same_actor(&pending.actor, actor) => pending.clone(),
                _ => return None,
            }
        };
        if !self.actors.is_live(actor) {
            self.scheduled.borrow_mut().remove(&actor.slot());
            return None;
        }
        Some(ScheduledThink {
            actor: pending.actor,
            callback: pending.callback,
            timing: pending.timing,
        })
    }

    pub fn run(
        &self,
        actor: &ActorId,
        frame: &FrameContext,
        boundary: ThinkBoundary,
    ) -> ThinkResult {
        self.assert_open();
        let mut invocations: u64 = 0;
        loop {
            let pending: Option<PendingThink> = {
                let scheduled = self.scheduled.borrow();
                match scheduled.get(&actor.slot()) {
                    Some(pending) if same_actor(&pending.actor, actor) => Some(pending.clone()),
                    _ => None,
                }
            };
            let Some(pending) = pending else {
                return think_result(
                    invocations,
                    self.actors.is_live(actor),
                    ThinkNotRunReason::Unscheduled,
                );
            };
            if !self.actors.is_live(actor) {
                self.scheduled.borrow_mut().remove(&actor.slot());
                return think_result(
                    invocations,
                    self.actors.is_live(actor),
                    ThinkNotRunReason::Stale,
                );
            }
            if pending.timing.boundary != boundary {
                return think_result(
                    invocations,
                    self.actors.is_live(actor),
                    ThinkNotRunReason::Boundary,
                );
            }
            let execution_provider: ProviderId = pending
                .timing
                .execution_provider
                .clone()
                .unwrap_or_else(|| pending.owned.owner().to_string());
            let profile = self.profile(&execution_provider);
            let is_quakeworld = matches!(profile, ClockProfile::Q1Quakeworld { .. });
            let Some(time) = think_callback_time(&profile, pending.timing.due, frame) else {
                return think_result(
                    invocations,
                    self.actors.is_live(actor),
                    ThinkNotRunReason::NotDue,
                );
            };
            self.scheduled.borrow_mut().remove(&actor.slot());
            let Some(callback) = (*self.resolve)(&execution_provider, &pending.callback) else {
                panic!("Unknown think callback: {}", pending.callback)
            };
            let callback_frame = FrameContext {
                frame: frame.frame,
                time,
                elapsed: frame.elapsed,
                phase: FramePhase::EntityThink,
            };
            callback.borrow_mut()(&pending.owned, &callback_frame);
            invocations += 1;
            if self.closed.get() || !self.actors.is_live(actor) || !is_quakeworld {
                return ThinkResult::Ran {
                    invocations,
                    alive: self.actors.is_live(actor),
                };
            }
        }
    }

    pub fn close(&self) {
        self.closed.set(true);
        self.scheduled.borrow_mut().clear();
    }
}

impl<'a> ActorSchedule for FrameScheduler<'a> {
    fn schedule(&mut self, actor: &OwnedActor, callback: &CallbackId, timing: ThinkTiming) {
        FrameScheduler::schedule(&*self, actor, callback, timing);
    }

    fn cancel(&mut self, actor: &OwnedActor) {
        FrameScheduler::cancel(&*self, actor);
    }

    fn pending(&self, actor: &ActorId) -> Option<ScheduledThink> {
        FrameScheduler::pending(self, actor)
    }
}
