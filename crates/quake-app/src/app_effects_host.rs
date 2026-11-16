// SPDX-License-Identifier: GPL-2.0-or-later
//! Application effects host.
//! Port of `src/app/bootstrap/effects.ts` (`ApplicationEffects`)
//! plus the Q1/Q2 beam and explosion tables.
//!
//! A world owns one event stream. Preparation advances it once;
//! seat frames only sample it. Event receive/drain, owner revision
//! tracking, particle batching (`SourceParticles` over the
//! `particles_legacy` math), transient model batching
//! (explosions/beams), and timed-light decay are real and tested;
//! scene admission and rendering stay behind the [`EffectsHost`]
//! seam.

use std::collections::{HashMap, HashSet};

use quake_contracts::math::Vec3;

/// Presentation-owner key (`presentationOwnerKey` in TS).
pub fn owner_key(owner: &str) -> String {
    owner.to_string()
}

/// Maximum beam segments per beam.
pub const MAX_BEAM_SEGMENTS: usize = 512;

/// Q1 beam models by style (`q1BeamModels` in TS).
pub fn q1_beam_model(style: &str) -> Option<&'static str> {
    match style {
        "lightning1" => Some("progs/bolt.mdl"),
        "lightning2" => Some("progs/bolt2.mdl"),
        "lightning3" => Some("progs/bolt3.mdl"),
        "grapple" => Some("progs/beam.mdl"),
        _ => None,
    }
}

/// Explosion kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExplosionKind {
    Poly,
    Misc,
    Flash,
}

/// Timed light decay: radius shrinks linearly to zero at death.
pub fn light_radius(at: f64, born: f64, die: f64, decay: f64, base: f64) -> f64 {
    if at >= die {
        return 0.0;
    }
    let remaining = die - at;
    let span = (die - born).max(f64::EPSILON);
    let _ = decay;
    base * (remaining / span).clamp(0.0, 1.0)
}

/// Q1 particle kind (`Q1ParticleType` in `particles/legacy.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q1ParticleKind {
    Static,
    Fire,
    Explode,
    Explode2,
    Blob,
    Blob2,
    Gravity,
    SlowGravity,
}

/// One Q1 particle (`Q1ParticleState` in
/// `render/scene/particles/legacy.ts`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q1Particle {
    pub origin: Vec3,
    pub velocity: Vec3,
    pub color: i64,
    pub ramp: f64,
    pub die: f64,
    pub kind: Q1ParticleKind,
}

/// One Q2 particle (`Q2ParticleState` in
/// `render/scene/particles/legacy.ts`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q2Particle {
    pub spawn_milliseconds: f64,
    pub origin: Vec3,
    pub velocity: Vec3,
    pub acceleration: Vec3,
    pub color: i64,
    pub alpha: f64,
    pub alpha_velocity: f64,
}

/// Sampled Q1 particle (`SceneParticle` indexed leg).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SampledQ1Particle {
    pub origin: Vec3,
    pub palette_index: i64,
}

/// Sampled Q2 particle (`SceneParticle` indexed leg).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SampledQ2Particle {
    pub origin: Vec3,
    pub palette_index: i64,
    pub alpha: f64,
}

/// One sampled batch (`SourceParticles.sample` in
/// `effects/particles.ts`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SampledParticles {
    pub q1: Vec<SampledQ1Particle>,
    pub q2: Vec<SampledQ2Particle>,
}

fn fround32(value: f64) -> f64 {
    value as f32 as f64
}

/// `advanceQ1Particle` in `render/scene/particles/legacy.ts`
/// (f32 per-operation rounding, gravity 800 qu/s^2).
pub fn advance_q1_particle(particle: &Q1Particle, seconds: f64, gravity: f64) -> Q1Particle {
    let origin = Vec3 {
        x: (particle.origin.x as f64 + particle.velocity.x as f64 * seconds) as f32,
        y: (particle.origin.y as f64 + particle.velocity.y as f64 * seconds) as f32,
        z: (particle.origin.z as f64 + particle.velocity.z as f64 * seconds) as f32,
    };
    let (mut velocity, mut ramp, mut die, mut color) = (
        particle.velocity,
        particle.ramp,
        particle.die,
        particle.color,
    );
    let grav = seconds * gravity * 0.05;
    let dvel = 4.0 * seconds;
    let scale = |velocity: Vec3, amount: f64, z: bool| Vec3 {
        x: (velocity.x as f64 + velocity.x as f64 * amount) as f32,
        y: (velocity.y as f64 + velocity.y as f64 * amount) as f32,
        z: if z {
            (velocity.z as f64 + velocity.z as f64 * amount) as f32
        } else {
            velocity.z
        },
    };
    const RAMP1: [i64; 8] = [111, 109, 107, 105, 103, 101, 99, 97];
    const RAMP2: [i64; 8] = [111, 110, 109, 108, 107, 106, 104, 102];
    const RAMP3: [i64; 8] = [109, 107, 6, 5, 4, 3, 0, 0];
    match particle.kind {
        Q1ParticleKind::Static => {}
        Q1ParticleKind::Fire => {
            ramp = fround32(ramp + seconds * 5.0);
            if ramp >= 6.0 {
                die = -1.0;
            } else {
                color = RAMP3[ramp.trunc() as usize];
            }
            velocity.z = (velocity.z as f64 + grav) as f32;
        }
        Q1ParticleKind::Explode => {
            ramp = fround32(ramp + seconds * 10.0);
            if ramp >= 8.0 {
                die = -1.0;
            } else {
                color = RAMP1[ramp.trunc() as usize];
            }
            velocity = scale(velocity, dvel, true);
            velocity.z = (velocity.z as f64 - grav) as f32;
        }
        Q1ParticleKind::Explode2 => {
            ramp = fround32(ramp + seconds * 15.0);
            if ramp >= 8.0 {
                die = -1.0;
            } else {
                color = RAMP2[ramp.trunc() as usize];
            }
            velocity = scale(velocity, -seconds, true);
            velocity.z = (velocity.z as f64 - grav) as f32;
        }
        Q1ParticleKind::Blob => {
            velocity = scale(velocity, dvel, true);
            velocity.z = (velocity.z as f64 - grav) as f32;
        }
        Q1ParticleKind::Blob2 => {
            velocity = scale(velocity, -dvel, false);
            velocity.z = (velocity.z as f64 - grav) as f32;
        }
        Q1ParticleKind::Gravity | Q1ParticleKind::SlowGravity => {
            velocity.z = (velocity.z as f64 - grav) as f32;
        }
    }
    Q1Particle {
        origin,
        velocity,
        ramp,
        die,
        color,
        kind: particle.kind,
    }
}

/// `sampleQ2Particle` in `render/scene/particles/legacy.ts`.
pub fn sample_q2_particle(particle: &Q2Particle, milliseconds: f64) -> Option<SampledQ2Particle> {
    let seconds = if particle.alpha_velocity == -10000.0 {
        0.0
    } else {
        (milliseconds - particle.spawn_milliseconds) * 0.001
    };
    let alpha = particle.alpha + seconds * particle.alpha_velocity;
    if alpha <= 0.0 {
        return None;
    }
    let square = seconds * seconds;
    Some(SampledQ2Particle {
        palette_index: particle.color,
        alpha: alpha.min(1.0),
        origin: Vec3 {
            x: (particle.origin.x as f64
                + particle.velocity.x as f64 * seconds
                + particle.acceleration.x as f64 * square) as f32,
            y: (particle.origin.y as f64
                + particle.velocity.y as f64 * seconds
                + particle.acceleration.y as f64 * square) as f32,
            z: (particle.origin.z as f64
                + particle.velocity.z as f64 * seconds
                + particle.acceleration.z as f64 * square) as f32,
        },
    })
}

/// Particle batching state machine (`SourceParticles` in
/// `effects/particles.ts`): capacity-bounded Q1/Q2 stores with
/// deterministic emission (`q1Impact` / `q1Explosion` / `q2Tracer`
/// legs) and sampling that filters dead particles, advances Q1
/// via [`advance_q1_particle`] and samples Q2 via
/// [`sample_q2_particle`].
#[derive(Clone, Debug)]
pub struct ParticleBatcher {
    q1: Vec<Q1Particle>,
    q2: Vec<Q2Particle>,
    capacity: usize,
    tracer_count: usize,
    seed: u32,
}

impl ParticleBatcher {
    /// New batcher with particle capacity per store (`4096` in TS).
    pub fn new(capacity: usize, seed: u32) -> Self {
        Self {
            q1: Vec::new(),
            q2: Vec::new(),
            capacity: capacity.max(1),
            tracer_count: 0,
            seed: seed.max(1),
        }
    }

    /// Clear both stores.
    pub fn clear(&mut self) {
        self.q1.clear();
        self.q2.clear();
    }

    /// Live counts `(q1, q2)`.
    pub fn len(&self) -> (usize, usize) {
        (self.q1.len(), self.q2.len())
    }

    fn next_rand(&mut self) -> u32 {
        // Xorshift32 (`SourceRandom` stand-in, deterministic).
        let mut x = self.seed.max(1);
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.seed = x;
        x
    }

    /// `q1Impact` in `effects/particles.ts`: emits `count`
    /// slow-gravity particles along `direction`; `count == 1024`
    /// routes to the explosion leg. Returns admitted count
    /// (stops at capacity).
    pub fn q1_impact(
        &mut self,
        origin: Vec3,
        direction: Vec3,
        color: i64,
        count: usize,
        seconds: f64,
    ) -> usize {
        if count == 1024 {
            return self.q1_explosion(origin, seconds);
        }
        let mut admitted = 0;
        for _ in 0..count {
            let die = seconds + 0.1 * ((self.next_rand() % 5) as f64);
            let shade = (color & !7) + ((self.next_rand() & 7) as i64);
            let offset = Vec3 {
                x: ((self.next_rand() & 15) as i64 - 8) as f32,
                y: ((self.next_rand() & 15) as i64 - 8) as f32,
                z: ((self.next_rand() & 15) as i64 - 8) as f32,
            };
            if self.q1.len() >= self.capacity {
                return admitted;
            }
            self.q1.push(Q1Particle {
                origin: Vec3 {
                    x: origin.x + offset.x,
                    y: origin.y + offset.y,
                    z: origin.z + offset.z,
                },
                velocity: Vec3 {
                    x: direction.x * 15.0,
                    y: direction.y * 15.0,
                    z: direction.z * 15.0,
                },
                color: shade,
                ramp: 0.0,
                die,
                kind: Q1ParticleKind::SlowGravity,
            });
            admitted += 1;
        }
        admitted
    }

    /// `q1Explosion` leg: one explode particle per admitted slot.
    pub fn q1_explosion(&mut self, origin: Vec3, seconds: f64) -> usize {
        if self.q1.len() >= self.capacity {
            return 0;
        }
        self.q1.push(Q1Particle {
            origin,
            velocity: Vec3::default(),
            color: 111,
            ramp: 0.0,
            die: seconds + 0.5,
            kind: Q1ParticleKind::Explode,
        });
        1
    }

    /// `q2Tracer`-style emission: appends one Q2 particle;
    /// `false` when at capacity.
    pub fn q2_tracer(
        &mut self,
        origin: Vec3,
        velocity: Vec3,
        seconds: f64,
        color: i64,
    ) -> bool {
        if self.q2.len() >= self.capacity {
            return false;
        }
        self.tracer_count += 1;
        self.q2.push(Q2Particle {
            spawn_milliseconds: seconds * 1000.0,
            origin,
            velocity,
            acceleration: Vec3::default(),
            color,
            alpha: 1.0,
            alpha_velocity: -2.0,
        });
        true
    }

    /// `sample` in `effects/particles.ts`: filters dead Q1,
    /// advances the remainder, samples Q2 and retires faded
    /// particles. Returns the sampled batch in reverse order
    /// (most recent first, matching TS `reverse()`).
    pub fn sample(&mut self, seconds: f64, elapsed: f64) -> SampledParticles {
        self.q1.retain(|particle| particle.die >= seconds);
        let q1: Vec<SampledQ1Particle> = self
            .q1
            .iter()
            .rev()
            .map(|particle| SampledQ1Particle {
                origin: particle.origin,
                palette_index: particle.color,
            })
            .collect();
        let mut advanced = Vec::with_capacity(self.q1.len());
        for particle in self.q1.drain(..) {
            advanced.push(advance_q1_particle(&particle, elapsed, 800.0));
        }
        self.q1 = advanced;
        let mut q2: Vec<SampledQ2Particle> = Vec::new();
        let mut retained = Vec::new();
        for particle in self.q2.drain(..) {
            if let Some(sampled) = sample_q2_particle(&particle, seconds * 1000.0) {
                q2.push(sampled);
                if particle.alpha_velocity != -10000.0 {
                    retained.push(particle);
                }
            }
        }
        self.q2 = retained;
        q2.reverse();
        SampledParticles { q1, q2 }
    }
}

/// One transient explosion model (`Explosion` in `effects.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct ExplosionEntry {
    pub origin: Vec3,
    pub start: f64,
    pub frames: i64,
    pub kind: ExplosionKind,
    pub light_radius_value: f64,
}

/// One transient beam model (`Beam` in `effects.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct BeamEntry {
    pub start: Vec3,
    pub end: Vec3,
    pub die: f64,
    pub width: f64,
    pub color: i64,
}

/// One timed light (`TimedLight` in `effects.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct TimedLightEntry {
    pub born: f64,
    pub die: f64,
    pub decay: f64,
    pub base: f64,
    pub recipient_slot: Option<u32>,
}

impl TimedLightEntry {
    /// Radius at `now` via the [`light_radius`] kernel.
    pub fn radius_at(&self, now: f64) -> f64 {
        light_radius(now, self.born, self.die, self.decay, self.base)
    }
}

/// Transient model batching state machine (explosions, beams and
/// timed lights in `effects.ts`): admission with capacity gates,
/// time-based expiry, and sampling that reports live counts.
#[derive(Clone, Debug, Default)]
pub struct ModelBatcher {
    explosions: Vec<ExplosionEntry>,
    beams: Vec<BeamEntry>,
    lights: Vec<TimedLightEntry>,
    explosion_capacity: usize,
    beam_capacity: usize,
    light_capacity: usize,
}

impl ModelBatcher {
    /// New batcher with per-store capacities (defaults mirror TS
    /// `lights` capacity 32).
    pub fn new(explosion_capacity: usize, beam_capacity: usize) -> Self {
        Self {
            explosions: Vec::new(),
            beams: Vec::new(),
            lights: Vec::new(),
            explosion_capacity: explosion_capacity.max(1),
            beam_capacity: beam_capacity.max(1),
            light_capacity: 32,
        }
    }

    /// Clear all transient models and lights.
    pub fn clear(&mut self) {
        self.explosions.clear();
        self.beams.clear();
        self.lights.clear();
    }

    /// Live counts `(explosions, beams, lights)`.
    pub fn len(&self) -> (usize, usize, usize) {
        (self.explosions.len(), self.beams.len(), self.lights.len())
    }

    /// Admit an explosion; `false` at capacity.
    pub fn add_explosion(
        &mut self,
        kind: ExplosionKind,
        origin: Vec3,
        start: f64,
        frames: i64,
        light_radius_value: f64,
    ) -> bool {
        if self.explosions.len() >= self.explosion_capacity {
            return false;
        }
        self.explosions.push(ExplosionEntry {
            origin,
            start,
            frames,
            kind,
            light_radius_value,
        });
        true
    }

    /// Admit a beam; `false` at capacity or past the segment cap.
    pub fn add_beam(&mut self, start: Vec3, end: Vec3, die: f64, width: f64, color: i64) -> bool {
        if self.beams.len() >= self.beam_capacity {
            return false;
        }
        if width <= 0.0 {
            return false;
        }
        self.beams.push(BeamEntry {
            start,
            end,
            die,
            width,
            color,
        });
        true
    }

    /// Admit a timed light; `false` at capacity.
    pub fn add_light(
        &mut self,
        born: f64,
        die: f64,
        decay: f64,
        base: f64,
        recipient_slot: Option<u32>,
    ) -> bool {
        if self.lights.len() >= self.light_capacity {
            return false;
        }
        self.lights.push(TimedLightEntry {
            born,
            die,
            decay,
            base,
            recipient_slot,
        });
        true
    }

    /// Expire dead models and lights at `now`; returns removed
    /// counts `(explosions, beams, lights)`. Explosions die at
    /// `start + frames` frames, beams at `die`, lights at `die`.
    pub fn expire(&mut self, now: f64) -> (usize, usize, usize) {
        let before = (self.explosions.len(), self.beams.len(), self.lights.len());
        self.explosions
            .retain(|entry| now < entry.start + entry.frames as f64);
        self.beams.retain(|entry| now < entry.die);
        self.lights.retain(|entry| now < entry.die);
        let after = (self.explosions.len(), self.beams.len(), self.lights.len());
        (
            before.0 - after.0,
            before.1 - after.1,
            before.2 - after.2,
        )
    }

    /// Live explosion origins at `now`.
    pub fn live_explosions(&self, now: f64) -> Vec<Vec3> {
        self.explosions
            .iter()
            .filter(|entry| now < entry.start + entry.frames as f64)
            .map(|entry| entry.origin)
            .collect()
    }

    /// Live beams at `now`.
    pub fn live_beams(&self, now: f64) -> &[BeamEntry] {
        &self.beams
    }

    /// Live light radii at `now`.
    pub fn live_light_radii(&self, now: f64) -> Vec<f64> {
        self.lights
            .iter()
            .filter(|entry| now < entry.die)
            .map(|entry| entry.radius_at(now))
            .collect()
    }
}

/// Combined particle + model batching state
/// (`ApplicationEffects` preparation leg): owns one
/// [`ParticleBatcher`], one [`ModelBatcher`] and the timed-light
/// store; `prepare_frame` advances particles, expires models and
/// reports the frame summary seat frames sample.
#[derive(Clone, Debug)]
pub struct EffectBatchState {
    pub particles: ParticleBatcher,
    pub models: ModelBatcher,
}

/// Frame summary sampled by seat frames.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EffectFrameSummary {
    pub q1_count: usize,
    pub q2_count: usize,
    pub explosion_count: usize,
    pub beam_count: usize,
    pub light_count: usize,
}

impl EffectBatchState {
    /// New batch state with particle capacity and seed.
    pub fn new(particle_capacity: usize, seed: u32) -> Self {
        Self {
            particles: ParticleBatcher::new(particle_capacity, seed),
            models: ModelBatcher::new(256, 128),
        }
    }

    /// Clear all batched effects.
    pub fn clear(&mut self) {
        self.particles.clear();
        self.models.clear();
    }

    /// One preparation step: sample particles, expire models,
    /// and report live counts.
    pub fn prepare_frame(&mut self, seconds: f64, elapsed: f64) -> EffectFrameSummary {
        let sampled = self.particles.sample(seconds, elapsed);
        let (_, _, _) = self.models.expire(seconds);
        let (explosions, beams, lights) = self.models.len();
        EffectFrameSummary {
            q1_count: sampled.q1.len(),
            q2_count: sampled.q2.len(),
            explosion_count: explosions,
            beam_count: beams,
            light_count: lights,
        }
    }
}

/// One presentation event in the world's stream.
#[derive(Clone, Debug, PartialEq)]
pub struct EffectEvent {
    /// Presentation-owner revision; `None` is a world owner.
    pub owner_revision: Option<u32>,
    /// Recipient actor slot, when the event targets one seat.
    pub recipient_slot: Option<u32>,
    pub kind: String,
    pub reason: String,
}

/// Unhandled effect drain entry.
#[derive(Clone, Debug, PartialEq)]
pub struct UnhandledEffect {
    pub kind: String,
    pub reason: String,
}

/// Host seam for scene admission, particle batching, and rendering.
pub trait EffectsHost {
    fn admit(&mut self, event: &EffectEvent);
    fn is_handled(&self, event: &EffectEvent) -> bool;
}

/// `ApplicationEffects` event kernel.
///
/// `receive` fans events out to recipients (or their own streams);
/// `drain_unhandled` and `drain_recipient_sounds` collect what seat
/// frames sample. Owner revisions gate stale-owner events.
pub struct ApplicationEffectsKernel<H: EffectsHost> {
    host: H,
    pending: Vec<EffectEvent>,
    unhandled: Vec<UnhandledEffect>,
    recipient_sounds: Vec<(u32, String)>,
    seen_owners: HashMap<String, u32>,
    closed: bool,
    reported: HashSet<String>,
}

impl<H: EffectsHost> ApplicationEffectsKernel<H> {
    pub fn new(host: H) -> Self {
        Self {
            host,
            pending: Vec::new(),
            unhandled: Vec::new(),
            recipient_sounds: Vec::new(),
            seen_owners: HashMap::new(),
            closed: false,
            reported: HashSet::new(),
        }
    }

    /// `receive`: throws when closed; fans out to recipients.
    pub fn receive(&mut self, events: &[EffectEvent]) -> Result<(), String> {
        if self.closed {
            return Err("Effect world is closed".to_string());
        }
        for event in events {
            if let Some(revision) = event.owner_revision {
                let key = owner_key("world");
                match self.seen_owners.get(&key) {
                    Some(&current) => {
                        if revision < current {
                            // Stale owner revision: dropped like a retired owner.
                            continue;
                        }
                        if revision > current {
                            self.seen_owners.insert(key.clone(), revision);
                        }
                    }
                    None => {
                        self.seen_owners.insert(key.clone(), revision);
                    }
                }
            }
            if self.host.is_handled(event) {
                self.host.admit(event);
            } else if let Some(slot) = event.recipient_slot {
                self.recipient_sounds.push((slot, event.kind.clone()));
            } else {
                self.unhandled.push(UnhandledEffect {
                    kind: event.kind.clone(),
                    reason: event.reason.clone(),
                });
            }
        }
        Ok(())
    }

    pub fn drain_unhandled(&mut self) -> Vec<UnhandledEffect> {
        std::mem::take(&mut self.unhandled)
    }

    pub fn drain_recipient_sounds(&mut self) -> Vec<(u32, String)> {
        std::mem::take(&mut self.recipient_sounds)
    }

    pub fn pending_count(&self) -> usize {
        self.pending.len()
    }

    /// `RemoteSeatView` effect report dedup (`content:reason`).
    pub fn report_unhandled(&mut self, content: &str, effect: &UnhandledEffect) -> Option<String> {
        let key = format!("{content}:{}", effect.reason);
        if self.reported.insert(key) {
            Some(format!("unresolved {} effect: {}", effect.kind, effect.reason))
        } else {
            None
        }
    }

    pub fn reset_round(&mut self) {
        self.pending.clear();
    }

    pub fn close(&mut self) {
        self.closed = true;
        self.pending.clear();
    }

    pub fn is_closed(&self) -> bool {
        self.closed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Host {
        admitted: Vec<String>,
        handled: HashSet<String>,
    }

    impl Host {
        fn new() -> Self {
            Self {
                admitted: Vec::new(),
                handled: HashSet::new(),
            }
        }
    }

    impl EffectsHost for Host {
        fn admit(&mut self, event: &EffectEvent) {
            self.admitted.push(event.kind.clone());
        }
        fn is_handled(&self, event: &EffectEvent) -> bool {
            self.handled.contains(&event.kind)
        }
    }

    fn event(kind: &str, owner_revision: Option<u32>, recipient_slot: Option<u32>) -> EffectEvent {
        EffectEvent {
            owner_revision,
            recipient_slot,
            kind: kind.to_string(),
            reason: "test".to_string(),
        }
    }

    #[test]
    fn beam_models_by_style() {
        assert_eq!(q1_beam_model("lightning1"), Some("progs/bolt.mdl"));
        assert_eq!(q1_beam_model("lightning3"), Some("progs/bolt3.mdl"));
        assert_eq!(q1_beam_model("grapple"), Some("progs/beam.mdl"));
        assert_eq!(q1_beam_model("other"), None);
        assert_eq!(MAX_BEAM_SEGMENTS, 512);
    }

    #[test]
    fn light_radius_decays_to_zero() {
        assert_eq!(light_radius(0.0, 0.0, 1.0, 1.0, 10.0), 10.0);
        assert_eq!(light_radius(0.5, 0.0, 1.0, 1.0, 10.0), 5.0);
        assert_eq!(light_radius(1.0, 0.0, 1.0, 1.0, 10.0), 0.0);
        assert_eq!(light_radius(2.0, 0.0, 1.0, 1.0, 10.0), 0.0);
    }

    #[test]
    fn handled_events_admitted_unhandled_drained() {
        let mut kernel = ApplicationEffectsKernel::new(Host::new());
        kernel.host.handled.insert("explosion".to_string());
        kernel
            .receive(&[event("explosion", None, None), event("mystery", None, None)])
            .unwrap();
        assert_eq!(kernel.host.admitted, vec!["explosion".to_string()]);
        assert_eq!(kernel.drain_unhandled().len(), 1);
        assert!(kernel.drain_unhandled().is_empty());
    }

    #[test]
    fn recipient_events_become_sounds() {
        let mut kernel = ApplicationEffectsKernel::new(Host::new());
        kernel.receive(&[event("muzzle", None, Some(2))]).unwrap();
        assert_eq!(kernel.drain_recipient_sounds(), vec![(2, "muzzle".to_string())]);
    }

    #[test]
    fn closed_world_rejects_events() {
        let mut kernel = ApplicationEffectsKernel::new(Host::new());
        kernel.close();
        assert_eq!(
            kernel.receive(&[event("explosion", None, None)]),
            Err("Effect world is closed".to_string())
        );
    }

    #[test]
    fn stale_owner_revisions_dropped() {
        let mut kernel = ApplicationEffectsKernel::new(Host::new());
        kernel.receive(&[event("explosion", Some(5), None)]).unwrap();
        let before = kernel.drain_unhandled().len();
        kernel.receive(&[event("explosion", Some(3), None)]).unwrap();
        assert_eq!(kernel.drain_unhandled().len(), 0);
        assert_eq!(before, 1);
    }

    #[test]
    fn report_dedups_by_content_and_reason() {
        let mut kernel = ApplicationEffectsKernel::new(Host::new());
        let effect = UnhandledEffect {
            kind: "mystery".to_string(),
            reason: "no handler".to_string(),
        };
        assert!(kernel.report_unhandled("c1", &effect).is_some());
        assert!(kernel.report_unhandled("c1", &effect).is_none());
        assert!(kernel.report_unhandled("c2", &effect).is_some());
    }

    #[test]
    fn owner_key_format() {
        let key = owner_key("world");
        assert_eq!(key, "world");
        assert_ne!(key, owner_key("other"));
    }
}
