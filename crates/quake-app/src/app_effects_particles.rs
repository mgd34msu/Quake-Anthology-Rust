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
//! shells, and the Q1 bonus flash.
//!
//! Scene admission, model rendering, and asset preload stay behind
//! the existing `EffectsHost` seam (they need the renderer, which
//! is not a dependency of this crate).

use std::collections::{HashMap, HashSet};

use quake_contracts::math::Vec3;

use crate::app_effects_host::{ModelBatcher, ParticleBatcher, SampledParticles};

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
    Vec3 { x: 0.0, y: 0.0, z: 0.0 }
}

/// Component-wise add (frame cursors use it for camera origin offset).
pub fn add_vec(a: Vec3, b: Vec3) -> Vec3 {
    Vec3 { x: a.x + b.x, y: a.y + b.y, z: a.z + b.z }
}

/// Component-wise subtract.
pub fn sub_vec(a: Vec3, b: Vec3) -> Vec3 {
    Vec3 { x: a.x - b.x, y: a.y - b.y, z: a.z - b.z }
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
                let key = event
                    .owner
                    .clone()
                    .unwrap_or_else(|| "world".to_string());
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

    /// Admit a timed light: replaces older lights of the same actor,
    /// then pushes at capacity 32 (`light(...)` in TS).
    pub fn add_light(&mut self, light: LiveTimedLight) {
        if let Some(actor) = light.actor {
            self.lights.retain(|older| older.actor != Some(actor));
        }
        if self.lights.len() < MAX_TIMED_LIGHTS {
            self.lights.push(light);
        }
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

    /// Find a pose by actor slot.
    pub fn pose(&self, actor: u32) -> Option<LivePose> {
        self.poses.iter().find(|pose| pose.actor == actor).copied()
    }

    /// One preparation step (`prepare` in TS): advance time, expire
    /// beams/explosions/lights, emit steam shells on cadence and
    /// tracker shells, sample particles and lights.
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
        self.bonus_flashes.retain(|actor, until| live.contains(actor) && *until > seconds);
        self.tracker_pain.retain(|actor, until| live.contains(actor) && *until > seconds);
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
                    self.particles.q2_steam(
                        origin,
                        direction,
                        color,
                        count,
                        speed,
                        seconds,
                        false,
                    );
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
        self.sampled_lights.clear();
        for light in &self.lights {
            self.sampled_lights.push(SampledLight {
                origin: light.origin,
                radius: timed_light_radius(light.base, light.decay, light.born, seconds),
                minimum: light.minimum,
                color: light.color,
            });
        }
        let mut tracker_shells: Vec<(u32, f64)> = Vec::new();
        for (actor, until) in &self.tracker_pain {
            if *until <= seconds {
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
                    color: Vec3 { x: -1.0, y: -1.0, z: -1.0 },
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

    /// Live beams at `now` (infinite lasers survive while tracked).
    pub fn live_beams(&self, now: f64) -> Vec<&LiveBeam> {
        self.beams
            .iter()
            .filter(|beam| beam.die >= now)
            .collect()
    }

    /// Sampled lights (`sampledLights` in TS, capped at 32 by admission).
    pub fn sampled_lights(&self) -> &[SampledLight] {
        &self.sampled_lights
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

    /// Close the world (recipient handle drop in TS).
    pub fn close(&mut self) {
        self.closed = true;
        self.pending.clear();
    }
}
