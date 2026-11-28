// SPDX-License-Identifier: GPL-2.0-or-later
//! World gameplay contracts.
//! Port of `src/contracts/world.ts`.
//!
//! `TouchContact.sourceTrace` plumbing arrives with the
//! `contracts/scene-trace.ts` port; consumers that only need the
//! contact identity use the always-present fields below. The
//! source-trace payload itself is [`TouchContactSourceTrace`]; the
//! owning contact struct is unchanged so existing constructions in
//! `quake-world` keep compiling.

use crate::gameplay::AttackProvenance;
use crate::identity::{ActorId, CallbackId, OwnedActor, ProviderId, SessionId};
use crate::math::{Bounds, Plane, Vec3};
use crate::time::{SourceTime, ThinkTiming};

#[derive(Clone, Debug, PartialEq)]
pub struct TouchSurface {
    pub name: String,
    pub native_flags: i32,
    pub native_value: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TouchContact {
    pub self_actor: OwnedActor,
    pub other: ActorId,
    pub plane: Option<Plane>,
    pub surface: Option<TouchSurface>,
}

/// `TouchContact.sourceTrace` in `src/contracts/world.ts`: the
/// q2-rerelease trace backing a touch contact.
/// `crate::scene_trace::TraceResult` carries the decoded trace; this
/// struct keeps the envelope (entity + inversion) so contacts can
/// carry it without changing the [`TouchContact`] layout.
#[derive(Clone, Debug, PartialEq)]
pub struct TouchContactSourceTrace {
    pub ent: ActorId,
    pub inverted: bool,
}

/// `ActorObservation` in `src/contracts/world.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct ActorObservation {
    pub id: ActorId,
    pub owner: ProviderId,
    pub definition: String,
}

/// `ActorRegistry` in `src/contracts/world.ts` (host-bound registry).
pub trait ActorRegistry {
    fn session(&self) -> &SessionId;
    fn allocate(&mut self, owner: &ProviderId, definition: &str) -> OwnedActor;
    fn release(&mut self, actor: &OwnedActor);
    fn is_live(&self, actor: &ActorId) -> bool;
    fn observe(&self, actor: &ActorId) -> Option<ActorObservation>;
    fn owned_by(&self, owner: &ProviderId) -> Vec<OwnedActor>;
}

/// `BodyState` in `src/contracts/world.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct BodyState {
    pub origin: Vec3,
    pub angles: Vec3,
    pub velocity: Vec3,
    pub bounds: Bounds,
    pub ground: Option<ActorId>,
}

/// `BodyAttachment` in `src/contracts/world.ts` ("Attached bodies share
/// their anchor's lifetime; releasing it releases its attached
/// children.").
#[derive(Clone, Debug, PartialEq)]
pub struct BodyAttachment {
    pub anchor: ActorId,
    pub follow: BodyAttachmentFollow,
}

/// `BodyAttachment.follow` in `src/contracts/world.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum BodyAttachmentFollow {
    Translation { offset: Vec3 },
    Center,
    BoundsMin { offset: Vec3 },
}

/// `LinkedBody` in `src/contracts/world.ts` ("Bounds visible to spatial
/// queries remain those captured by the last source-defined link.").
#[derive(Clone, Debug, PartialEq)]
pub struct LinkedBody {
    pub actor: ActorId,
    pub state: BodyState,
    pub absolute_bounds: Bounds,
    pub link_count: i64,
}

/// `BodyTable` in `src/contracts/world.ts` (host-bound body store).
pub trait BodyTable {
    fn read(&self, actor: &ActorId) -> Option<BodyState>;
    fn write(&mut self, actor: &OwnedActor, state: BodyState);
    fn attach(&mut self, actor: &OwnedActor, attachment: BodyAttachment);
    fn detach(&mut self, actor: &OwnedActor);
    fn attachment(&self, actor: &ActorId) -> Option<BodyAttachment>;
    fn linked(&self, actor: &ActorId) -> Option<LinkedBody>;
    fn link(&mut self, actor: &OwnedActor, origin: Option<Vec3>);
    fn unlink(&mut self, actor: &OwnedActor);
}

/// `ActorCallbacks` in `src/contracts/world.ts`. These callbacks
/// return synchronously; `"undefined"` there excludes
/// Promise-returning handlers, so the trait methods return `()` and
/// take `&mut self`.
pub trait ActorCallbacks {
    fn think(&mut self, actor: &OwnedActor, frame: &crate::time::FrameContext);
    fn touch(&mut self, contact: &TouchContact);
    fn use_actor(
        &mut self,
        actor: &OwnedActor,
        other: Option<&ActorId>,
        activator: Option<&ActorId>,
    );
    fn pain(&mut self, reaction: &PainReaction);
    fn die(&mut self, reaction: &DeathReaction);
}

/// `PainReaction` in `src/contracts/world.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct PainReaction {
    pub attack: Option<AttackProvenance>,
    pub self_actor: OwnedActor,
    pub attacker: Option<ActorId>,
    pub kick: f64,
    pub damage: f64,
}

/// `DeathReaction` in `src/contracts/world.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct DeathReaction {
    pub attack: Option<AttackProvenance>,
    pub self_actor: OwnedActor,
    pub attacker: Option<ActorId>,
    pub kick: f64,
    pub damage: f64,
    pub inflictor: Option<ActorId>,
    pub point: Vec3,
}

/// `ScheduledThink` in `src/contracts/world.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct ScheduledThink {
    pub actor: ActorId,
    pub callback: CallbackId,
    pub timing: ThinkTiming,
}

/// `ActorSchedule` in `src/contracts/world.ts` ("Kept by the owning
/// controller, never by a foreign actor observation.").
pub trait ActorSchedule {
    fn schedule(&mut self, actor: &OwnedActor, callback: &CallbackId, timing: ThinkTiming);
    fn cancel(&mut self, actor: &OwnedActor);
    fn pending(&self, actor: &ActorId) -> Option<ScheduledThink>;
}

/// `Q2AdmissionResult` in `src/contracts/world.ts`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Q2AdmissionResult {
    pub allowed: bool,
    pub userinfo: String,
}

/// `ActorLifetimePolicy` in `src/contracts/world.ts`. The
/// `reusableAfter` callback is a pure method here; `clear` is always
/// `"source-edict"` in TS and is kept as its dedicated enum so the
/// value cannot drift.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActorLifetimePolicy {
    pub first_dynamic_slot: i64,
    pub reuse: ActorSlotReuse,
    pub clear: ActorSlotClear,
    pub exhaustion: ActorSlotExhaustion,
}

/// `ActorLifetimePolicy.reuse` in `src/contracts/world.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActorSlotReuse {
    Immediate,
    SourceCooldown,
}

/// `ActorLifetimePolicy.clear` in `src/contracts/world.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActorSlotClear {
    SourceEdict,
}

/// `ActorLifetimePolicy.exhaustion` in `src/contracts/world.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActorSlotExhaustion {
    Fatal,
    QwLastSlot,
}

impl ActorLifetimePolicy {
    /// `reusableAfter(freedAt, now)` in `src/contracts/world.ts`:
    /// with `immediate` reuse any past slot is reusable; with
    /// `source-cooldown` a slot is reusable once `now` reaches
    /// `freedAt` (source cooldowns gate on non-negative age).
    pub fn is_reusable_after(&self, freed_at: &SourceTime, now: &SourceTime) -> bool {
        match self.reuse {
            ActorSlotReuse::Immediate => true,
            ActorSlotReuse::SourceCooldown => now.to_seconds() >= freed_at.to_seconds(),
        }
    }

    pub fn reuse_name(&self) -> &'static str {
        match self.reuse {
            ActorSlotReuse::Immediate => "immediate",
            ActorSlotReuse::SourceCooldown => "source-cooldown",
        }
    }

    pub fn clear_name(&self) -> &'static str {
        match self.clear {
            ActorSlotClear::SourceEdict => "source-edict",
        }
    }

    pub fn exhaustion_name(&self) -> &'static str {
        match self.exhaustion {
            ActorSlotExhaustion::Fatal => "fatal",
            ActorSlotExhaustion::QwLastSlot => "qw-last-slot",
        }
    }
}

impl ActorSlotReuse {
    pub fn from_name(name: &str) -> Option<ActorSlotReuse> {
        match name {
            "immediate" => Some(ActorSlotReuse::Immediate),
            "source-cooldown" => Some(ActorSlotReuse::SourceCooldown),
            _ => None,
        }
    }
}

impl ActorSlotExhaustion {
    pub fn from_name(name: &str) -> Option<ActorSlotExhaustion> {
        match name {
            "fatal" => Some(ActorSlotExhaustion::Fatal),
            "qw-last-slot" => Some(ActorSlotExhaustion::QwLastSlot),
            _ => None,
        }
    }
}
