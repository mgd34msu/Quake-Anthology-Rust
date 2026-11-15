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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identity::create_identity_owner;

    #[test]
    fn body_and_attachment_shapes() {
        let owner = create_identity_owner("world-test");
        let actor = owner.actor(1, 0);
        let body = BodyState {
            origin: crate::math::vec3(1.0, 2.0, 3.0),
            angles: crate::math::vec3(0.0, 0.0, 0.0),
            velocity: crate::math::vec3(0.0, 0.0, 0.0),
            bounds: Bounds {
                min: crate::math::vec3(0.0, 0.0, 0.0),
                max: crate::math::vec3(8.0, 8.0, 8.0),
            },
            ground: None,
        };
        assert_eq!(body.origin, crate::math::vec3(1.0, 2.0, 3.0));
        let attachment = BodyAttachment {
            anchor: actor.clone(),
            follow: BodyAttachmentFollow::Translation {
                offset: crate::math::vec3(0.0, 0.0, 1.0),
            },
        };
        assert!(matches!(attachment.follow, BodyAttachmentFollow::Translation { .. }));
    }

    #[test]
    fn lifetime_policy_reuse() {
        let immediate = ActorLifetimePolicy {
            first_dynamic_slot: 64,
            reuse: ActorSlotReuse::Immediate,
            clear: ActorSlotClear::SourceEdict,
            exhaustion: ActorSlotExhaustion::Fatal,
        };
        assert!(immediate.is_reusable_after(&SourceTime::seconds(5.0), &SourceTime::seconds(1.0)));
        let cooldown = ActorLifetimePolicy {
            first_dynamic_slot: 64,
            reuse: ActorSlotReuse::SourceCooldown,
            clear: ActorSlotClear::SourceEdict,
            exhaustion: ActorSlotExhaustion::QwLastSlot,
        };
        assert!(!cooldown.is_reusable_after(&SourceTime::seconds(10.0), &SourceTime::seconds(5.0)));
        assert!(cooldown.is_reusable_after(&SourceTime::seconds(10.0), &SourceTime::seconds(10.0)));
        assert!(cooldown.is_reusable_after(&SourceTime::seconds(10.0), &SourceTime::seconds(20.0)));
        assert_eq!(cooldown.exhaustion_name(), "qw-last-slot");
        assert_eq!(ActorSlotExhaustion::from_name("fatal"), Some(ActorSlotExhaustion::Fatal));
        assert_eq!(ActorSlotReuse::from_name("bad"), None);
    }

    #[test]
    fn pain_and_death_reactions() {
        let owner = create_identity_owner("world-test2");
        let flown = owner.owned_actor(owner.actor(1, 0), "prov".to_string());
        let pain = PainReaction {
            attack: None,
            self_actor: flown,
            attacker: None,
            kick: 0.0,
            damage: 10.0,
        };
        assert_eq!(pain.damage, 10.0);
        let owner2 = create_identity_owner("world-test3");
        let died = owner2.owned_actor(owner2.actor(2, 0), "prov".to_string());
        let death = DeathReaction {
            attack: None,
            self_actor: died,
            attacker: None,
            kick: 0.0,
            damage: 100.0,
            inflictor: None,
            point: crate::math::vec3(0.0, 0.0, 0.0),
        };
        assert_eq!(death.damage, 100.0);
    }

    #[test]
    fn admission_and_schedule_shapes() {
        let admitted = Q2AdmissionResult { allowed: true, userinfo: String::new() };
        assert!(admitted.allowed);
        let think = ScheduledThink {
            actor: create_identity_owner("world-test4").actor(3, 1),
            callback: "cb".to_string(),
            timing: crate::time::ThinkTiming {
                execution_provider: None,
                due: SourceTime::seconds(1.0),
                boundary: crate::time::ThinkBoundary::AfterPhysics,
                order: crate::time::InvocationOrder {
                    provider: "prov".to_string(),
                    actor: create_identity_owner("world-test5").actor(1, 0),
                    sequence: 0,
                },
            },
        };
        assert_eq!(think.callback, "cb");
    }
}
