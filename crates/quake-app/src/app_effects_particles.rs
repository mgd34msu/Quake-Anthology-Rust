// NEEDS-LIB-REGISTRATION: pub mod app_effects_particles; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Live effects world (ApplicationEffects host).
//!
//! Port of `src/app/bootstrap/effects.ts` (`ApplicationEffects` live
//! system: event-stream ownership plus the preparation leg) joined
//! with `src/app/bootstrap/effects/particles.ts` particle emission.
//! The per-family particle constructors and the explosion/beam/light
//! batchers already live in `app_effects_host` ([`ParticleBatcher`],
//! [`ModelBatcher`]) and are reused, not duplicated; this module is
//! the live world that owns them: owner-revision gating, the
//! sequence guard, recipient owner keys, timed-light sampling with
//! origins, infinite-laser lifetime, steam cadence, tracker-pain
//! shells, the Q1 bonus flash, and the entity-presentation leg
//! (`q1Entities`/`q2Entities` trails and per-effects-bit lights).
//!
//! Scene admission, model rendering, and asset preload stay behind
//! the existing `EffectsHost` seam (they need the renderer, which
//! is not a dependency of this crate).

use std::collections::{HashMap, HashSet};

use quake_contracts::math::Vec3;
use quake_core::math::angles_to_axis;

use crate::app_effects_host::{ModelBatcher, ParticleBatcher, SampledParticles};
use crate::random::SourceRandom;

/// Maximum pending presentation events (`new EventRing(32768)` in TS).
pub const MAX_PENDING_EVENTS: usize = 32768;
/// Maximum unhandled entries (`new EventRing(4096)` in TS).
pub const MAX_UNHANDLED: usize = 4096;
/// Maximum pending effect sounds (`new EventRing(8192)` in TS).
pub const MAX_SOUNDS: usize = 8192;
/// Timed-light capacity (`new BoundedQueue(32)` in TS).
pub const MAX_TIMED_LIGHTS: usize = 32;
/// Maximum steams (`this.steam.length < 32` in TS).
pub const MAX_STEAM: usize = 32;
/// Dynamic lights per frame (`q3Lights.slice(0, 32)` in TS).
pub const MAX_FRAME_LIGHTS: usize = 32;
/// Tracker-pain shell light radius (155 in TS).
pub const TRACKER_SHELL_RADIUS: f64 = 155.0;

/// One presentation event in the world's stream (owner/revision leg).
#[derive(Clone, Debug, PartialEq)]
pub struct LiveEffectEvent {
    /// Owning presentation owner key, when the event names one.
    pub owner: Option<String>,
    /// Recipient actor slot, when the event targets one seat.
    pub recipient_slot: Option<u32>,
    /// World sequence guard (`event.sequence <= this.sequence` drops).
    pub sequence: i64,
    /// Retired-owner marker (`presentation-owner` retired in TS).
    pub owner_retired: bool,
    /// Whether this event carries retired-owner revision info.
    pub owner_revision: Option<u32>,
    /// Q1 fog events are skipped by the world (`q1-fog` in TS).
    pub is_fog: bool,
    /// Event kind label (the full `event()` dispatch needs the
    /// scene/assets seam; admission is the kernel behavior here).
    pub kind: String,
}

/// One unhandled admission (`UnhandledApplicationEffect` in TS).
#[derive(Clone, Debug, PartialEq)]
pub struct UnhandledLiveEffect {
    pub kind: String,
    pub reason: String,
}

/// One queued effect sound (`SourceEffectSound` in TS).
#[derive(Clone, Debug, PartialEq)]
pub struct LiveEffectSound {
    pub path: String,
    pub channel: i64,
    pub volume: f64,
    pub seconds: f64,
}

/// Zero vector (TS `zeroVec3`).
pub fn zero_vec() -> Vec3 {
    Vec3 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    }
}

/// Component-wise add (frame cursors use it for camera origin offset).
pub fn add_vec(a: Vec3, b: Vec3) -> Vec3 {
    Vec3 {
        x: a.x + b.x,
        y: a.y + b.y,
        z: a.z + b.z,
    }
}

/// Component-wise subtract.
pub fn sub_vec(a: Vec3, b: Vec3) -> Vec3 {
    Vec3 {
        x: a.x - b.x,
        y: a.y - b.y,
        z: a.z - b.z,
    }
}

/// Scalar multiply (TS `scale3`).
pub fn scale_vec(a: Vec3, scale: f32) -> Vec3 {
    Vec3 {
        x: a.x * scale,
        y: a.y * scale,
        z: a.z * scale,
    }
}

/// Vector length.
pub fn length_vec(a: Vec3) -> f32 {
    (a.x * a.x + a.y * a.y + a.z * a.z).sqrt()
}

/// Infinite laser lifetime: a beam with `die == +inf` is live
/// while its target actor is live (`beamActorGone` in TS).
/// Finite beams are live until `die`.
pub fn beam_is_live(die: f64, now: f64, actor_live: bool) -> bool {
    if die == f64::INFINITY {
        return actor_live;
    }
    die >= now
}

/// Timed-light radius at `now` (`lights.retain` sampling in TS):
/// linear decay, `radius - decay * (now - born)`, floored at zero.
pub fn timed_light_radius(base: f64, decay: f64, born: f64, now: f64) -> f64 {
    (base - decay * (now - born)).max(0.0)
}

/// Q1 bonus flash percent (`sharedPlayerView` in TS): 50% overlay
/// decaying at 100%/s from `until`; 0 when expired.
pub fn bonus_flash_percent(now: f64, until: f64) -> f64 {
    ((until - now) * 100.0).clamp(0.0, 50.0)
}

/// One timed light with an origin (`TimedLight` in TS).
#[derive(Clone, Debug, PartialEq)]
pub struct LiveTimedLight {
    pub origin: Vec3,
    pub born: f64,
    pub die: f64,
    pub base: f64,
    pub decay: f64,
    pub minimum: f64,
    pub color: Vec3,
    /// Actor owning the light; admission replaces older lights.
    pub actor: Option<u32>,
}

/// One sampled light for the frame (`sampledLights` in TS).
#[derive(Clone, Debug, PartialEq)]
pub struct SampledLight {
    pub origin: Vec3,
    pub radius: f64,
    pub minimum: f64,
    pub color: Vec3,
}

/// One beam-supper model lifetime (`Beam` in TS, batcher fields).
#[derive(Clone, Debug, PartialEq)]
pub struct LiveBeam {
    pub start: Vec3,
    pub end: Vec3,
    pub die: f64,
    pub width: f64,
    pub color: i64,
    pub actor: Option<u32>,
    /// `true` for the q1 family, `false` for q2.
    pub is_q1: bool,
    /// Transient model path; `None` selects the beam-batch path.
    pub model: Option<String>,
}

/// One steam emitter (`Steam` in TS).
#[derive(Clone, Debug, PartialEq)]
pub struct SteamEmitter {
    pub origin: Vec3,
    pub direction: Vec3,
    pub color: i64,
    pub count: usize,
    pub speed: f64,
    pub end: f64,
    pub next: f64,
}

/// One actor pose the world samples (`poses` in TS).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LivePose {
    pub actor: u32,
    pub origin: Vec3,
}

/// Presentation family (`SimulationPresentation.family` in TS).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LiveEntityFamily {
    Q1,
    Q2,
    Q3,
}

/// One entity presentation the entity leg samples (the fields
/// `q1Entities`/`q2Entities` read from `SimulationPresentation`
/// in TS). Model flags and the rerelease edition are resolved by
/// the caller: TS reads them through the assets/catalog seam.
#[derive(Clone, Debug, PartialEq)]
pub struct LiveEntity {
    pub actor: u32,
    pub family: LiveEntityFamily,
    /// Content identity; a change resets the actor's trail.
    pub content: String,
    /// Model path (Q1 leg; empty skips the entity).
    pub path: String,
    pub origin: Vec3,
    pub angles: Vec3,
    /// Source effects bits (`entity.effects` in TS).
    pub effects: u32,
    /// Animation frame (Q2 `0x80` light radius table index).
    pub frame: i64,
    pub visible: bool,
    pub view_weapon: bool,
    /// Caller-resolved Q1 model flags (q1-mdl flags, the md5
    /// q1-replacement flags, or 0 in TS).
    pub model_flags: i64,
    /// Caller-resolved rerelease edition (Q1 bits 16/32/64 gate).
    pub rerelease: bool,
}

/// Prior-frame Q1 trail anchor (`q1Trails` values in TS).
#[derive(Clone, Debug)]
struct Q1Trail {
    content: String,
    path: String,
    origin: Vec3,
}

/// Prior-frame Q2 trail anchor (`entityTrails` values in TS).
#[derive(Clone, Debug)]
struct Q2Trail {
    content: String,
    origin: Vec3,
    count: i64,
}

/// Frame summary seat frames sample (preparation leg product).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LiveEffectFrame {
    pub q1_count: usize,
    pub q2_count: usize,
    pub explosion_count: usize,
    pub beam_count: usize,
    pub light_count: usize,
    pub sampled: Option<SampledParticles>,
}

/// Source particle system (`SourceParticles` in
/// `src/app/bootstrap/effects/particles.ts`).
///
/// The concrete Q1/Q2 emission and sampling state machine lives in
/// `app_effects_host` as [`ParticleBatcher`]; this alias exposes it
/// under the TS name without duplicating logic. The alias covers
/// `q1Impact`, `q1Entity`, `q1Trail`, `q1Explosion`,
/// `q1ColorExplosion`, `q1Splash`, `q2Impact`, `q2Explosion`,
/// `q2ColorExplosion`, `q2BerserkSlam`, `q2Steam`, `q2ForceWall`,
/// `q2TrackerTrail`, `q2TrackerShell`, `q2Respawn`, `q2Teleport`,
/// `q2BigTeleport`, `q2Teleporter`, `q2BlasterTrail`,
/// `q2DiminishingTrail`, `q2Rail`, `q2Bubbles`, plus `clear` and
/// `sample` exactly as the batcher implements them.
pub type SourceParticles = ParticleBatcher;

/// One application effect frame (`ApplicationEffectFrame` in
/// `src/app/bootstrap/effects.ts`, the `frame(camera, ...)` leg).
///
/// The TS shape is `q3Admissions`, `operations`, `lights`, and
/// `q3Lights`. This crate does not depend on the renderer, so the
/// frame is generic over the admission, operation, and light types
/// the host supplies; the live world fills the sampled-light legs
/// with [`SampledLight`] and leaves admission/operation vectors to
/// the `EffectsHost` seam (see module docs).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ApplicationEffectFrame<A = (), O = (), L = SampledLight, Q = SampledLight> {
    /// Q3 scene admissions collected from every Q3 sub-world.
    pub q3_admissions: Vec<A>,
    /// Scene operations in source-submission order (statics,
    /// particle batches, beam batches, then Q3 sub-frames).
    pub operations: Vec<O>,
    /// Surface dynamic lights: sampled timed lights plus every Q3
    /// sub-frame light rebased with `minimum: 0`.
    pub lights: Vec<L>,
    /// Q3 dynamic-light budget, capped at [`MAX_FRAME_LIGHTS`].
    pub q3_lights: Vec<Q>,
}

impl<A, O, L, Q> ApplicationEffectFrame<A, O, L, Q> {
    /// New empty frame.
    pub fn new() -> Self {
        Self {
            q3_admissions: Vec::new(),
            operations: Vec::new(),
            lights: Vec::new(),
            q3_lights: Vec::new(),
        }
    }

    /// Whether the frame carries no admissions, operations, or lights.
    pub fn is_empty(&self) -> bool {
        self.q3_admissions.is_empty()
            && self.operations.is_empty()
            && self.lights.is_empty()
            && self.q3_lights.is_empty()
    }

    /// Total light count across both legs.
    pub fn total_lights(&self) -> usize {
        self.lights.len() + self.q3_lights.len()
    }

    /// Enforce the TS 32-light Q3 budget (`q3Lights.slice(0, 32)`).
    pub fn truncate_q3_lights(&mut self) {
        if self.q3_lights.len() > MAX_FRAME_LIGHTS {
            self.q3_lights.truncate(MAX_FRAME_LIGHTS);
        }
    }
}

impl ApplicationEffectFrame<(), (), SampledLight, SampledLight> {
    /// Frame built from the live world's sampled lights; admissions
    /// and operations stay empty for the host seam to fill.
    pub fn from_sampled_lights(lights: Vec<SampledLight>, q3_lights: Vec<SampledLight>) -> Self {
        Self {
            q3_admissions: Vec::new(),
            operations: Vec::new(),
            lights,
            q3_lights,
        }
    }
}

/// The live `ApplicationEffects` world: owns particle/model batching,
/// the pending event stream, and the presentation-owner gates.
pub struct LiveEffectsWorld {
    particles: ParticleBatcher,
    explosions: ModelBatcher,
    pending: std::collections::VecDeque<LiveEffectEvent>,
    unhandled: Vec<UnhandledLiveEffect>,
    sounds: Vec<LiveEffectSound>,
    retired_owners: HashSet<String>,
    owner_revisions: HashMap<String, u32>,
    sequence: i64,
    closed: bool,
    time: Option<f64>,
    beams: Vec<LiveBeam>,
    lights: Vec<LiveTimedLight>,
    sampled_lights: Vec<SampledLight>,
    bonus_flashes: HashMap<u32, f64>,
    tracker_pain: HashMap<u32, f64>,
    steams: Vec<SteamEmitter>,
    poses: Vec<LivePose>,
    events_only: bool,
    random: SourceRandom,
    entities: Vec<LiveEntity>,
    q1_trails: HashMap<u32, Q1Trail>,
    q2_trails: HashMap<u32, Q2Trail>,
}

impl LiveEffectsWorld {
    /// New world; particle capacity 4096 and seed 1 match TS.
    pub fn new() -> Self {
        Self {
            particles: ParticleBatcher::new(4096, 1),
            explosions: ModelBatcher::new(256, 128),
            pending: std::collections::VecDeque::new(),
            unhandled: Vec::new(),
            sounds: Vec::new(),
            retired_owners: HashSet::new(),
            owner_revisions: HashMap::new(),
            sequence: -1,
            closed: false,
            time: None,
            beams: Vec::new(),
            lights: Vec::new(),
            sampled_lights: Vec::new(),
            bonus_flashes: HashMap::new(),
            tracker_pain: HashMap::new(),
            steams: Vec::new(),
            poses: Vec::new(),
            events_only: false,
            random: SourceRandom::classic(1),
            entities: Vec::new(),
            q1_trails: HashMap::new(),
            q2_trails: HashMap::new(),
        }
    }

    /// Whether the world is closed (receive/prepare throw in TS).
    pub fn is_closed(&self) -> bool {
        self.closed
    }

    /// Current world time, when prepared.
    pub fn time(&self) -> Option<f64> {
        self.time
    }

    /// `receive` in TS: closed worlds throw; presentation-owner
    /// events update gates and filter beams/lights; retired-owner
    /// events are dropped; recipient events are recorded against
    /// their slot; `q1-fog` is skipped; the sequence guard admits
    /// only strictly newer events.
    pub fn receive(&mut self, events: &[LiveEffectEvent]) -> Result<(), String> {
        if self.closed {
            return Err("Effect world is closed".to_string());
        }
        for event in events {
            if let Some(revision) = event.owner_revision {
                let key = event.owner.clone().unwrap_or_else(|| "world".to_string());
                if event.owner_retired {
                    self.retired_owners.insert(key.clone());
                }
                self.owner_revisions.insert(key, revision);
                continue;
            }
            if let Some(owner) = &event.owner {
                if self.retired_owners.contains(owner) {
                    continue;
                }
            }
            if event.recipient_slot.is_some() {
                if self.sounds.len() >= MAX_SOUNDS {
                    return Err(format!(
                        "Event ring capacity exhausted ({MAX_SOUNDS} undrained records); drain before admitting more"
                    ));
                }
                let slot = event.recipient_slot.unwrap_or(0);
                self.sounds.push(LiveEffectSound {
                    path: event.kind.clone(),
                    channel: slot as i64,
                    volume: 1.0,
                    seconds: self.time.unwrap_or(0.0),
                });
                continue;
            }
            if event.is_fog {
                continue;
            }
            if event.sequence <= self.sequence {
                continue;
            }
            self.sequence = event.sequence;
            if self.pending.len() < MAX_PENDING_EVENTS {
                self.pending.push_back(event.clone());
            } else {
                self.reject(&event.kind, "pending effect stream full");
            }
        }
        Ok(())
    }

    /// Drain unhandled admissions.
    pub fn drain_unhandled(&mut self) -> Vec<UnhandledLiveEffect> {
        std::mem::take(&mut self.unhandled)
    }

    /// Drain queued sounds.
    pub fn drain_sounds(&mut self) -> Vec<LiveEffectSound> {
        std::mem::take(&mut self.sounds)
    }

    /// Pending stream depth.
    pub fn pending_count(&self) -> usize {
        self.pending.len()
    }

    fn reject(&mut self, kind: &str, reason: &str) {
        if self.unhandled.len() < MAX_UNHANDLED {
            self.unhandled.push(UnhandledLiveEffect {
                kind: kind.to_string(),
                reason: reason.to_string(),
            });
        }
    }

    /// Admit a beam: replaces an existing beam with the same actor,
    /// family and model (`beam(beam)` in TS).
    pub fn add_beam(&mut self, beam: LiveBeam) {
        if let Some(actor) = beam.actor {
            self.beams.retain(|older| {
                !(older.actor == Some(actor)
                    && older.is_q1 == beam.is_q1
                    && older.model == beam.model)
            });
        }
        self.beams.push(beam);
    }

    /// Admit a timed light (`light(...)` in TS): removes the
    /// first older light of the same actor (`removeFirst`), then
    /// pushes drop-oldest at capacity 32 (`BoundedQueue` in TS).
    pub fn add_light(&mut self, light: LiveTimedLight) {
        if let Some(actor) = light.actor {
            if let Some(index) = self
                .lights
                .iter()
                .position(|older| older.actor == Some(actor))
            {
                self.lights.remove(index);
            }
        }
        if self.lights.len() >= MAX_TIMED_LIGHTS {
            self.lights.remove(0);
        }
        self.lights.push(light);
    }

    /// Record a Q1 bonus flash (`bonusFlashes` in TS, 0.5s window).
    pub fn add_bonus_flash(&mut self, actor: u32, until: f64) {
        self.bonus_flashes.insert(actor, until);
    }

    /// Bonus flash percent for `actor` at `now` (0 when absent).
    pub fn bonus_flash_percent(&self, actor: u32, now: f64) -> f64 {
        match self.bonus_flashes.get(&actor) {
            Some(&until) if until > now => bonus_flash_percent(now, until),
            _ => 0.0,
        }
    }

    /// Record tracker-pain (`trackerPain` in TS).
    pub fn add_tracker_pain(&mut self, actor: u32, until: f64) {
        self.tracker_pain.insert(actor, until);
    }

    /// Admit a steam emitter (32 max in TS).
    pub fn add_steam(&mut self, steam: SteamEmitter) {
        if self.steams.len() < MAX_STEAM {
            self.steams.push(steam);
        }
    }

    /// Install the pose table seat frames sample (`poses` in TS).
    pub fn set_poses(&mut self, poses: Vec<LivePose>) {
        self.poses = poses;
    }

    /// Install the entity presentations the next [`prepare`]
    /// samples for entity-driven effects (`presentations` in TS).
    /// Consumed by that prepare; trail anchors persist across
    /// prepares.
    ///
    /// [`prepare`]: Self::prepare
    pub fn set_entities(&mut self, entities: Vec<LiveEntity>) {
        self.entities = entities;
    }

    /// Live trail anchor counts `(q1, q2)`.
    pub fn entity_trails_len(&self) -> (usize, usize) {
        (self.q1_trails.len(), self.q2_trails.len())
    }

    /// Find a pose by actor slot.
    pub fn pose(&self, actor: u32) -> Option<LivePose> {
        self.poses.iter().find(|pose| pose.actor == actor).copied()
    }

    /// One preparation step (`prepare` in TS): advance time, expire
    /// beams/explosions/lights, emit steam shells on cadence,
    /// entity trails/lights, and tracker shells, sample particles
    /// and lights.
    ///
    /// `live_actors` prunes owner state and infinite lasers per the
    /// TS `liveActors` sweep. `alive_snapshot` (whether the world
    /// still samples entity-driven effects) follows `eventsOnly`.
    pub fn prepare(
        &mut self,
        seconds: f64,
        live_actors: &[u32],
        alive_snapshot: bool,
    ) -> Result<LiveEffectFrame, String> {
        if self.closed {
            return Err("Effect world is closed".to_string());
        }
        let elapsed = match self.time {
            Some(previous) if seconds >= previous => seconds - previous,
            _ => 0.0,
        };
        let live: HashSet<u32> = live_actors.iter().copied().collect();
        self.bonus_flashes
            .retain(|actor, until| live.contains(actor) && *until > seconds);
        self.tracker_pain
            .retain(|actor, until| live.contains(actor) && *until > seconds);
        self.steams.retain(|steam| steam.end >= seconds);
        if elapsed > 0.0 || self.time.is_none() {
            let mut index = 0;
            while index < self.steams.len() {
                let (origin, direction, color, count, speed, next) = {
                    let steam = &self.steams[index];
                    (
                        steam.origin,
                        steam.direction,
                        steam.color,
                        steam.count,
                        steam.speed,
                        steam.next,
                    )
                };
                if next <= seconds {
                    self.particles
                        .q2_steam(origin, direction, color, count, speed, seconds, false);
                    self.steams[index].next += 0.1;
                }
                index += 1;
            }
        }
        self.beams.retain(|beam| {
            if beam.die < seconds {
                return false;
            }
            if beam.die == f64::INFINITY {
                if let Some(actor) = beam.actor {
                    return live.contains(&actor);
                }
            }
            true
        });
        let (_, _, _) = self.explosions.expire(seconds);
        let (explosions, _, _) = self.explosions.len();
        self.lights.retain(|light| {
            light.die >= seconds
                && timed_light_radius(light.base, light.decay, light.born, seconds) > 0.0
        });
        let advance = elapsed > 0.0 || self.time.is_none();
        let entities = std::mem::take(&mut self.entities);
        if !self.events_only {
            self.q1_entities(&entities, seconds, advance);
        }
        self.sampled_lights.clear();
        for light in &self.lights {
            self.sampled_lights.push(SampledLight {
                origin: light.origin,
                radius: timed_light_radius(light.base, light.decay, light.born, seconds),
                minimum: light.minimum,
                color: light.color,
            });
        }
        if !self.events_only {
            self.q2_entities(&entities, seconds, advance);
        }
        let mut tracker_shells: Vec<(u32, f64)> = Vec::new();
        for (actor, until) in &self.tracker_pain {
            if *until <= seconds {
                continue;
            }
            // Visible Q2 entities already shelled in `q2_entities`.
            if !self.events_only
                && entities.iter().any(|entity| {
                    entity.family == LiveEntityFamily::Q2
                        && entity.actor == *actor
                        && entity.visible
                        && !entity.view_weapon
                })
            {
                continue;
            }
            let _ = alive_snapshot;
            if let Some(pose) = self.pose(*actor) {
                tracker_shells.push((*actor, seconds));
                let _ = pose;
            }
        }
        for (actor, at) in tracker_shells {
            if let Some(pose) = self.pose(actor) {
                if elapsed > 0.0 || self.time.is_none() {
                    self.particles.q2_tracker_shell(pose.origin, at);
                }
                self.sampled_lights.push(SampledLight {
                    origin: pose.origin,
                    radius: TRACKER_SHELL_RADIUS,
                    minimum: 0.0,
                    color: Vec3 {
                        x: -1.0,
                        y: -1.0,
                        z: -1.0,
                    },
                });
            }
        }
        let sampled = self.particles.sample(seconds, elapsed);
        let (lights, beams) = (self.sampled_lights.len(), self.beams.len());
        self.time = Some(seconds);
        let _ = &self.pending;
        Ok(LiveEffectFrame {
            q1_count: sampled.q1.len(),
            q2_count: sampled.q2.len(),
            explosion_count: explosions,
            beam_count: beams,
            light_count: lights,
            sampled: Some(sampled),
        })
    }

    /// `assign` in TS `q1Entities`: a timed light owned by the entity.
    fn assign_q1_light(
        &mut self,
        actor: u32,
        origin: Vec3,
        radius: f64,
        color: Vec3,
        minimum: f64,
        duration: f64,
        seconds: f64,
    ) {
        self.add_light(LiveTimedLight {
            origin,
            born: seconds,
            die: seconds + duration,
            base: radius,
            decay: 0.0,
            minimum,
            color,
            actor: Some(actor),
        });
    }

    /// Q1 entity-driven effects (`q1Entities` in TS): bright-field
    /// particles, per-effects-bit timed lights, and model-flag
    /// particle trails from the prior-frame origin. A trail resets
    /// on first sight, content/path change, or a >100 axis jump.
    /// The whole leg holds still when `advance` is false.
    fn q1_entities(&mut self, entities: &[LiveEntity], seconds: f64, advance: bool) {
        if !advance {
            return;
        }
        let white = Vec3 {
            x: 1.0,
            y: 1.0,
            z: 1.0,
        };
        let prior_trails = std::mem::take(&mut self.q1_trails);
        let mut trails: HashMap<u32, Q1Trail> = HashMap::new();
        for entity in entities {
            if entity.family != LiveEntityFamily::Q1 || entity.view_weapon || entity.path.is_empty()
            {
                continue;
            }
            let start = match prior_trails.get(&entity.actor) {
                None => entity.origin,
                Some(prior) => {
                    let delta = sub_vec(entity.origin, prior.origin);
                    if prior.content != entity.content
                        || prior.path != entity.path
                        || delta.x.abs() > 100.0
                        || delta.y.abs() > 100.0
                        || delta.z.abs() > 100.0
                    {
                        entity.origin
                    } else {
                        prior.origin
                    }
                }
            };
            trails.insert(
                entity.actor,
                Q1Trail {
                    content: entity.content.clone(),
                    path: entity.path.clone(),
                    origin: entity.origin,
                },
            );
            let effects = entity.effects;
            if effects & 1 != 0 {
                self.particles.q1_entity(entity.origin, seconds);
            }
            if effects & 2 != 0 {
                let forward = angles_to_axis(entity.angles).forward;
                let origin = add_vec(
                    add_vec(
                        entity.origin,
                        Vec3 {
                            x: 0.0,
                            y: 0.0,
                            z: 16.0,
                        },
                    ),
                    scale_vec(forward, 18.0),
                );
                let radius = 200.0 + (self.random.next_integer() & 31) as f64;
                self.assign_q1_light(entity.actor, origin, radius, white, 32.0, 0.1, seconds);
            }
            if effects & 4 != 0 {
                let origin = add_vec(
                    entity.origin,
                    Vec3 {
                        x: 0.0,
                        y: 0.0,
                        z: 16.0,
                    },
                );
                let radius = 400.0 + (self.random.next_integer() & 31) as f64;
                self.assign_q1_light(entity.actor, origin, radius, white, 0.0, 0.001, seconds);
            }
            if effects & 8 != 0 {
                let radius = 200.0 + (self.random.next_integer() & 31) as f64;
                self.assign_q1_light(
                    entity.actor,
                    entity.origin,
                    radius,
                    white,
                    0.0,
                    0.001,
                    seconds,
                );
            }
            if entity.rerelease {
                if effects & 16 != 0 {
                    let radius = 200.0 + (self.random.next_integer() & 31) as f64;
                    let color = Vec3 {
                        x: 0.25,
                        y: 0.25,
                        z: 1.0,
                    };
                    self.assign_q1_light(
                        entity.actor,
                        entity.origin,
                        radius,
                        color,
                        0.0,
                        0.001,
                        seconds,
                    );
                }
                if effects & 32 != 0 {
                    let radius = 200.0 + (self.random.next_integer() & 31) as f64;
                    let color = Vec3 {
                        x: 1.0,
                        y: 0.25,
                        z: 0.25,
                    };
                    self.assign_q1_light(
                        entity.actor,
                        entity.origin,
                        radius,
                        color,
                        0.0,
                        0.001,
                        seconds,
                    );
                }
                if effects & 64 != 0 {
                    let radius = 64.0 + (self.random.next_integer() & 31) as f64;
                    let color = Vec3 {
                        x: 1.0,
                        y: 192.0 / 255.0,
                        z: 120.0 / 255.0,
                    };
                    let duration = ((seconds + 0.001) as f32 as f64) - seconds;
                    self.assign_q1_light(
                        entity.actor,
                        entity.origin,
                        radius,
                        color,
                        0.0,
                        duration,
                        seconds,
                    );
                }
            }
            let flags = entity.model_flags;
            let trail = if flags & 4 != 0 {
                Some(2)
            } else if flags & 32 != 0 {
                Some(4)
            } else if flags & 16 != 0 {
                Some(3)
            } else if flags & 64 != 0 {
                Some(5)
            } else if flags & 1 != 0 {
                Some(0)
            } else if flags & 2 != 0 {
                Some(1)
            } else if flags & 128 != 0 {
                Some(6)
            } else {
                None
            };
            if let Some(trail) = trail {
                self.particles
                    .q1_trail(start, entity.origin, trail, seconds);
            }
            if trail == Some(0) {
                self.assign_q1_light(
                    entity.actor,
                    entity.origin,
                    200.0,
                    white,
                    0.0,
                    0.01,
                    seconds,
                );
            }
        }
        self.q1_trails = trails;
    }

    /// `light` in TS `q2Entities`: a sampled light at the entity.
    fn push_entity_light(&mut self, origin: Vec3, radius: f64, color: Vec3) {
        self.sampled_lights.push(SampledLight {
            origin,
            radius,
            minimum: 0.0,
            color,
        });
    }

    /// Q2 entity-driven effects (`q2Entities` in TS): diminishing,
    /// blaster, and tracker trails plus per-effects-bit sampled
    /// lights. The else-if order matches TS (tracker pain
    /// overloads the blaster/hyperblaster bits). Particle emission
    /// is gated by `advance`; lights and trail anchors always run.
    /// A trail resets on first sight, content change, or a >512
    /// axis jump.
    fn q2_entities(&mut self, entities: &[LiveEntity], seconds: f64, advance: bool) {
        let orange = Vec3 {
            x: 1.0,
            y: 0.5,
            z: 0.5,
        };
        let negative = Vec3 {
            x: -1.0,
            y: -1.0,
            z: -1.0,
        };
        let prior_trails = std::mem::take(&mut self.q2_trails);
        let mut trails: HashMap<u32, Q2Trail> = HashMap::new();
        for entity in entities {
            if entity.family != LiveEntityFamily::Q2 || !entity.visible || entity.view_weapon {
                continue;
            }
            let (start, mut count) = match prior_trails.get(&entity.actor) {
                None => (entity.origin, 1024),
                Some(prior) => {
                    let delta = sub_vec(prior.origin, entity.origin);
                    if prior.content != entity.content
                        || delta.x.abs() > 512.0
                        || delta.y.abs() > 512.0
                        || delta.z.abs() > 512.0
                    {
                        (entity.origin, 1024)
                    } else {
                        (prior.origin, prior.count)
                    }
                }
            };
            let tracker_until = self.tracker_pain.get(&entity.actor).copied().unwrap_or(0.0);
            if entity.effects != 0 || tracker_until > seconds {
                let flags = entity.effects
                    | if tracker_until > seconds {
                        0x8000_0000
                    } else {
                        0
                    };
                if advance && flags & 0x0002_0000 != 0 {
                    self.particles.q2_teleporter(entity.origin, seconds);
                }
                if flags & 0x10 != 0 {
                    if advance {
                        count = self.particles.q2_diminishing_trail(
                            start,
                            entity.origin,
                            seconds,
                            count,
                            "rocket",
                        );
                    }
                    self.push_entity_light(
                        entity.origin,
                        200.0,
                        Vec3 {
                            x: 1.0,
                            y: 1.0,
                            z: 0.0,
                        },
                    );
                } else if flags & 0x08 != 0 {
                    let green = flags & 0x0400_0000 != 0;
                    if advance {
                        self.particles
                            .q2_blaster_trail(start, entity.origin, seconds, green);
                    }
                    self.push_entity_light(
                        entity.origin,
                        200.0,
                        Vec3 {
                            x: if green { 0.0 } else { 1.0 },
                            y: 1.0,
                            z: 0.0,
                        },
                    );
                } else if flags & 0x40 != 0 {
                    let green = flags & 0x0400_0000 != 0;
                    self.push_entity_light(
                        entity.origin,
                        200.0,
                        Vec3 {
                            x: if green { 0.0 } else { 1.0 },
                            y: 1.0,
                            z: 0.0,
                        },
                    );
                } else if flags & 0x02 != 0 {
                    if advance {
                        count = self.particles.q2_diminishing_trail(
                            start,
                            entity.origin,
                            seconds,
                            count,
                            "blood",
                        );
                    }
                } else if flags & 0x20 != 0 {
                    if advance {
                        count = self.particles.q2_diminishing_trail(
                            start,
                            entity.origin,
                            seconds,
                            count,
                            "smoke",
                        );
                    }
                } else if flags & 0x80 != 0 {
                    let radius = if flags & 0x2000 != 0 {
                        200.0
                    } else if (0..6).contains(&entity.frame) {
                        [300.0, 400.0, 600.0, 300.0, 150.0, 75.0][entity.frame as usize]
                    } else {
                        0.0
                    };
                    self.push_entity_light(
                        entity.origin,
                        radius,
                        Vec3 {
                            x: 0.0,
                            y: 1.0,
                            z: 0.0,
                        },
                    );
                } else if flags & 0x8000_0000 != 0 {
                    if flags & 0x0400_0000 != 0 {
                        let radius = 50.0 + 500.0 * ((seconds * 2.0).sin() + 1.0);
                        self.push_entity_light(entity.origin, radius, negative);
                    } else {
                        if advance {
                            self.particles.q2_tracker_shell(start, seconds);
                        }
                        self.push_entity_light(entity.origin, TRACKER_SHELL_RADIUS, negative);
                    }
                } else if flags & 0x0400_0000 != 0 {
                    if advance {
                        self.particles
                            .q2_tracker_trail(start, entity.origin, seconds);
                    }
                    self.push_entity_light(entity.origin, 200.0, negative);
                } else if flags & 0x0020_0000 != 0 {
                    if advance {
                        count = self.particles.q2_diminishing_trail(
                            start,
                            entity.origin,
                            seconds,
                            count,
                            "green-blood",
                        );
                    }
                } else if flags & 0x0040_0000 != 0 {
                    self.push_entity_light(
                        entity.origin,
                        200.0,
                        Vec3 {
                            x: 0.0,
                            y: 0.0,
                            z: 1.0,
                        },
                    );
                } else if flags & 0x0100_0000 != 0 {
                    if advance && flags & 0x2000 != 0 {
                        self.particles
                            .q2_blaster_trail(start, entity.origin, seconds, false);
                    }
                    self.push_entity_light(entity.origin, 130.0, orange);
                }
            }
            trails.insert(
                entity.actor,
                Q2Trail {
                    content: entity.content.clone(),
                    origin: entity.origin,
                    count,
                },
            );
        }
        self.q2_trails = trails;
    }

    /// Live beams at `now` (infinite lasers survive while tracked).
    pub fn live_beams(&self, now: f64) -> Vec<&LiveBeam> {
        self.beams.iter().filter(|beam| beam.die >= now).collect()
    }

    /// Sampled lights (`sampledLights` in TS, capped at 32 by admission).
    pub fn sampled_lights(&self) -> &[SampledLight] {
        &self.sampled_lights
    }

    /// Sample the current frame (`frame(camera, ...)` in TS, minus
    /// the renderer seam): clones the live sampled lights for both
    /// legs. The Q3 leg is capped at 32 like the TS
    /// `q3Lights.slice(0, 32)`. Admissions and operations stay empty
    /// for the host renderer to fill.
    pub fn frame(&self) -> ApplicationEffectFrame<(), (), SampledLight, SampledLight> {
        let mut frame = ApplicationEffectFrame::from_sampled_lights(
            self.sampled_lights.clone(),
            self.sampled_lights.clone(),
        );
        frame.truncate_q3_lights();
        frame
    }

    /// Pending sounds still queued.
    pub fn sounds_len(&self) -> usize {
        self.sounds.len()
    }

    /// Mark the world events-only (recipient shims in TS).
    pub fn set_events_only(&mut self) {
        self.events_only = true;
    }

    /// Whether the world is events-only.
    pub fn events_only(&self) -> bool {
        self.events_only
    }

    /// `resetRound` in TS: clears one round of effects (pending
    /// and unhandled streams, beams, explosions, timed and
    /// sampled lights, trails, bonus flashes, tracker-pain,
    /// steams, sounds, poses and particles) and resets the world
    /// clock. Closed worlds throw. The sequence guard and the
    /// owner-revision gates survive, as in TS.
    pub fn reset_round(&mut self) -> Result<(), String> {
        if self.closed {
            return Err("Effect world is closed".to_string());
        }
        self.pending.clear();
        self.unhandled.clear();
        self.beams.clear();
        self.explosions.clear();
        self.lights.clear();
        self.sampled_lights.clear();
        self.q1_trails.clear();
        self.q2_trails.clear();
        self.bonus_flashes.clear();
        self.tracker_pain.clear();
        self.steams.clear();
        self.sounds.clear();
        self.poses.clear();
        self.entities.clear();
        self.particles.clear();
        self.time = None;
        Ok(())
    }

    /// `close` in TS: idempotent shutdown. Clears the pending and
    /// unhandled streams, beams, explosions, timed and sampled
    /// lights, trails, bonus flashes, tracker-pain, steams,
    /// sounds and particles (the TS group/image/q3 legs are host
    /// seams here). The world clock and owner gates are kept, as
    /// in TS.
    pub fn close(&mut self) {
        if self.closed {
            return;
        }
        self.closed = true;
        self.pending.clear();
        self.unhandled.clear();
        self.beams.clear();
        self.explosions.clear();
        self.lights.clear();
        self.sampled_lights.clear();
        self.q1_trails.clear();
        self.q2_trails.clear();
        self.bonus_flashes.clear();
        self.tracker_pain.clear();
        self.steams.clear();
        self.sounds.clear();
        self.entities.clear();
        self.particles.clear();
    }
}
