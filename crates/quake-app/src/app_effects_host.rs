// SPDX-License-Identifier: GPL-2.0-or-later
//! Application effects host.
//! Port of `src/app/bootstrap/effects.ts` (`ApplicationEffects`)
//! plus the Q1/Q2 beam and explosion tables.
//!
//! A world owns one event stream. Preparation advances it once;
//! seat frames only sample it. Event receive/drain, owner revision
//! tracking, particle batching (`SourceParticles` over the
//! `particles_legacy` math), transient model batching
//! (explosions/beams, including the `beamModels` segment angles
//! and the `explosionModel` pose), and timed-light decay are real
//! and tested; scene admission and rendering stay behind the
//! [`EffectsHost`] seam.

use std::collections::{HashMap, HashSet};

use quake_content::q3_effects::{ClientEffects, EffectImportsHost, EffectOptions};
use quake_content::q3_local_entities::LocalEntitySystem;
use quake_content::q3_mark_projector::BspMarkProjector;
use quake_content::q3_marks::{
    ImpactMarkSystem, MarkOptions, MarkPoly, MarkProjector, MAX_MARK_FRAGMENTS, MAX_MARK_POINTS,
};
use quake_content::q3_players::ImpactMarkRequest as HostImpactMarkRequest;
use quake_content::q3_ref_entity::{RefPoly, RefPolyVertex, SceneShader};
use quake_content::q3_scene::DynamicLight;
use quake_contracts::math::{Vec2, Vec3, Vec4};
use quake_formats::normals::ALIAS_NORMALS;
use quake_movement::constants::EntityEvent;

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

/// Q2 lightning transient model (`Q2_TRANSIENT_MODELS.lightning`).
pub const Q2_LIGHTNING_MODEL: &str = "models/proj/lightning/tris.md2";

/// Whether `model` is the Q2 lightning transient (exact path
/// equality, as `beam.model === Q2_TRANSIENT_MODELS.lightning`).
fn is_lightning_model(model: Option<&str>) -> bool {
    model == Some(Q2_LIGHTNING_MODEL)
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
    angular_velocities: Vec<Vec3>,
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
            angular_velocities: Vec::new(),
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

    /// `unit` in `effects/particles.ts`: `(rand & 32767) / 32767`.
    fn unit(&mut self) -> f64 {
        (self.next_rand() & 32767) as f64 / 32767.0
    }

    /// `signed` in `effects/particles.ts`: `2 * unit() - 1`.
    fn signed(&mut self) -> f64 {
        2.0 * self.unit() - 1.0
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
            return self.q1_explosion_full(origin, seconds, false);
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

    /// `q1Explosion` in `effects/particles.ts`: 1024 particles with
    /// per-particle random offsets/velocities; `blob` selects the
    /// blob palette/duration/alternating Blob/Blob2 types versus
    /// the 5-second explode pair. Returns admitted count.
    pub fn q1_explosion_full(&mut self, origin: Vec3, seconds: f64, blob: bool) -> usize {
        let mut admitted = 0;
        for i in 0..1024 {
            let die = seconds
                + if blob {
                    1.0 + (self.next_rand() & 8) as f64 * 0.05
                } else {
                    5.0
                };
            let ramp: f64 = if blob {
                0.0
            } else {
                (self.next_rand() & 3) as f64
            };
            let color: i64 = if blob {
                if i & 1 == 1 {
                    66 + ((self.next_rand() % 6) as i64)
                } else {
                    150 + ((self.next_rand() % 6) as i64)
                }
            } else {
                111
            };
            let x_off = ((self.next_rand() % 32) as i64 - 16) as f32;
            let x_vel = ((self.next_rand() % 512) as i64 - 256) as f32;
            let y_off = ((self.next_rand() % 32) as i64 - 16) as f32;
            let y_vel = ((self.next_rand() % 512) as i64 - 256) as f32;
            let z_off = ((self.next_rand() % 32) as i64 - 16) as f32;
            let z_vel = ((self.next_rand() % 512) as i64 - 256) as f32;
            let x = origin.x + x_off;
            let vx = x_vel;
            let y = origin.y + y_off;
            let vy = y_vel;
            let z = origin.z + z_off;
            let vz = z_vel;
            if self.q1.len() >= self.capacity {
                return admitted;
            }
            self.q1.push(Q1Particle {
                origin: Vec3 { x, y, z },
                velocity: Vec3 {
                    x: vx,
                    y: vy,
                    z: vz,
                },
                color,
                ramp,
                die,
                kind: if blob {
                    if i & 1 == 1 {
                        Q1ParticleKind::Blob
                    } else {
                        Q1ParticleKind::Blob2
                    }
                } else if i & 1 == 1 {
                    Q1ParticleKind::Explode
                } else {
                    Q1ParticleKind::Explode2
                },
            });
            admitted += 1;
        }
        admitted
    }

    /// Legacy single-particle `q1Explosion` compatibility wrapper:
    /// emits one explode particle (preserves the 0/1 admission
    /// contract for callers that probe capacity).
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

    /// `q1Entity` in `effects/particles.ts`: one explode particle
    /// per `ALIAS_NORMALS` entry with angular rotation.
    pub fn q1_entity(&mut self, origin: Vec3, seconds: f64) -> usize {
        let f = |v: f64| v as f32 as f64;
        if self.angular_velocities.is_empty() {
            self.angular_velocities = ALIAS_NORMALS
                .iter()
                .map(|_| Vec3 {
                    x: (((self.next_rand() & 255) as f64) * 0.01) as f32,
                    y: (((self.next_rand() & 255) as f64) * 0.01) as f32,
                    z: (((self.next_rand() & 255) as f64) * 0.01) as f32,
                })
                .collect();
        } else if self.angular_velocities[0].x == 0.0 && self.angular_velocities[0].y == 0.0 {
            self.angular_velocities = ALIAS_NORMALS
                .iter()
                .map(|_| Vec3 {
                    x: (((self.next_rand() & 255) as f64) * 0.01) as f32,
                    y: (((self.next_rand() & 255) as f64) * 0.01) as f32,
                    z: (((self.next_rand() & 255) as f64) * 0.01) as f32,
                })
                .collect();
        }
        let mut admitted = 0;
        for (index, normal) in ALIAS_NORMALS.iter().enumerate() {
            if self.q1.len() >= self.capacity {
                return admitted;
            }
            let velocity = self.angular_velocities[index];
            let yaw = f(seconds * velocity.x as f64);
            let pitch = f(seconds * velocity.y as f64);
            let cp = f(pitch.cos());
            let sp = f(pitch.sin());
            let cy = f(yaw.cos());
            let sy = f(yaw.sin());
            let forward = Vec3 {
                x: f(cp * cy) as f32,
                y: f(cp * sy) as f32,
                z: (-sp) as f32,
            };
            let origin = Vec3 {
                x: f(f(origin.x as f64 + f(normal.x as f64 * 64.0)) + f(forward.x as f64 * 16.0))
                    as f32,
                y: f(f(origin.y as f64 + f(normal.y as f64 * 64.0)) + f(forward.y as f64 * 16.0))
                    as f32,
                z: f(f(origin.z as f64 + f(normal.z as f64 * 64.0)) + f(forward.z as f64 * 16.0))
                    as f32,
            };
            self.q1.push(Q1Particle {
                origin,
                velocity: Vec3::default(),
                color: 111,
                ramp: 0.0,
                die: f(seconds + 0.01),
                kind: Q1ParticleKind::Explode,
            });
            admitted += 1;
        }
        admitted
    }

    /// `q1Trail` in `effects/particles.ts`: walks `start` -> `end`
    /// in 3-qu steps, selecting particle type by `trail_type`.
    pub fn q1_trail(&mut self, start: Vec3, end: Vec3, trail_type: i64, seconds: f64) -> usize {
        let f = |v: f64| v as f32 as f64;
        let delta = Vec3 {
            x: f(end.x as f64 - start.x as f64) as f32,
            y: f(end.y as f64 - start.y as f64) as f32,
            z: f(end.z as f64 - start.z as f64) as f32,
        };
        let remaining = {
            let d2 = f(f(delta.x as f64 * delta.x as f64) + f(delta.y as f64 * delta.y as f64));
            let d3 = f(d2 + f(delta.z as f64 * delta.z as f64));
            f(d3.sqrt())
        };
        let inverse = if remaining == 0.0 {
            0.0
        } else {
            f(1.0 / remaining)
        };
        let direction = Vec3 {
            x: f(delta.x as f64 * inverse) as f32,
            y: f(delta.y as f64 * inverse) as f32,
            z: f(delta.z as f64 * inverse) as f32,
        };
        let q1_fire_ramp: [i64; 6] = [109, 107, 6, 5, 4, 3];
        let mut point = start;
        let mut remaining_steps = remaining;
        let mut admitted = 0;
        while remaining_steps > 0.0 {
            remaining_steps = f(remaining_steps - 3.0);
            if self.q1.len() >= self.capacity {
                return admitted;
            }
            let mut origin = point;
            let mut velocity = Vec3::default();
            let color: i64;
            let mut ramp: f64 = 0.0;
            let mut die = f(seconds + 2.0);
            let mut kind = Q1ParticleKind::Static;
            if trail_type == 0 || trail_type == 1 {
                ramp = ((self.next_rand() & 3) as f64) + if trail_type == 1 { 2.0 } else { 0.0 };
                color = q1_fire_ramp[(ramp as usize).min(5)];
                kind = Q1ParticleKind::Fire;
                origin = Vec3 {
                    x: f(point.x as f64 + (((self.next_rand() % 6) as i64 - 3) as f64)) as f32,
                    y: f(point.y as f64 + (((self.next_rand() % 6) as i64 - 3) as f64)) as f32,
                    z: f(point.z as f64 + (((self.next_rand() % 6) as i64 - 3) as f64)) as f32,
                };
            } else if trail_type == 2 || trail_type == 4 {
                color = 67 + ((self.next_rand() & 3) as i64);
                kind = Q1ParticleKind::Gravity;
                origin = Vec3 {
                    x: f(point.x as f64 + (((self.next_rand() % 6) as i64 - 3) as f64)) as f32,
                    y: f(point.y as f64 + (((self.next_rand() % 6) as i64 - 3) as f64)) as f32,
                    z: f(point.z as f64 + (((self.next_rand() % 6) as i64 - 3) as f64)) as f32,
                };
                if trail_type == 4 {
                    remaining_steps = f(remaining_steps - 3.0);
                }
            } else if trail_type == 3 || trail_type == 5 {
                die = f(seconds + 0.5);
                color = (if trail_type == 3 { 52 } else { 230 })
                    + (((self.tracer_count & 4) << 1) as i64);
                self.tracer_count += 1;
                velocity = if (self.tracer_count & 1) != 0 {
                    Vec3 {
                        x: f(30.0 * direction.y as f64) as f32,
                        y: f(30.0 * (-direction.x as f64)) as f32,
                        z: 0.0,
                    }
                } else {
                    Vec3 {
                        x: f(30.0 * (-direction.y as f64)) as f32,
                        y: f(30.0 * direction.x as f64) as f32,
                        z: 0.0,
                    }
                };
            } else {
                color = 152 + ((self.next_rand() & 3) as i64);
                die = f(seconds + 0.3);
                origin = Vec3 {
                    x: f(point.x as f64 + (((self.next_rand() & 15) as i64 - 8) as f64)) as f32,
                    y: f(point.y as f64 + (((self.next_rand() & 15) as i64 - 8) as f64)) as f32,
                    z: f(point.z as f64 + (((self.next_rand() & 15) as i64 - 8) as f64)) as f32,
                };
            }
            self.q1.push(Q1Particle {
                origin,
                velocity,
                color,
                ramp,
                die,
                kind,
            });
            admitted += 1;
            point = Vec3 {
                x: f(point.x as f64 + direction.x as f64) as f32,
                y: f(point.y as f64 + direction.y as f64) as f32,
                z: f(point.z as f64 + direction.z as f64) as f32,
            };
        }
        admitted
    }

    /// `q1ColorExplosion` in `effects/particles.ts`: 512 blob
    /// particles over a palette range; `color_length < 1` drops.
    pub fn q1_color_explosion(
        &mut self,
        origin: Vec3,
        seconds: f64,
        color_start: i64,
        color_length: i64,
    ) -> Result<usize, String> {
        if !(0..=255).contains(&color_start) {
            return Err("Invalid Quake colored explosion palette range".to_string());
        }
        if !(0..=255).contains(&color_length) {
            return Err("Invalid Quake colored explosion palette range".to_string());
        }
        // `colorStart`/`colorLength` are palette indices (0..255).
        // The TS guard checks `colorStart < 0 || > 255` and
        // `colorLength > 255` (zero-length drops, not an error).
        if !(0..=255).contains(&color_start) || color_length > 255 {
            return Err("Invalid Quake colored explosion palette range".to_string());
        }
        if color_length < 1 {
            return Ok(0);
        }
        let mut admitted = 0;
        for i in 0..512 {
            if self.q1.len() >= self.capacity {
                return Ok(admitted);
            }
            let x_off = ((self.next_rand() % 32) as i64 - 16) as f32;
            let x_vel = ((self.next_rand() % 512) as i64 - 256) as f32;
            let y_off = ((self.next_rand() % 32) as i64 - 16) as f32;
            let y_vel = ((self.next_rand() % 512) as i64 - 256) as f32;
            let z_off = ((self.next_rand() % 32) as i64 - 16) as f32;
            let z_vel = ((self.next_rand() % 512) as i64 - 256) as f32;
            let x = origin.x + x_off;
            let y = origin.y + y_off;
            let z = origin.z + z_off;
            self.q1.push(Q1Particle {
                origin: Vec3 { x, y, z },
                velocity: Vec3 {
                    x: x_vel,
                    y: y_vel,
                    z: z_vel,
                },
                color: color_start + ((i as i64) % color_length),
                ramp: 0.0,
                die: seconds + 0.3,
                kind: Q1ParticleKind::Blob,
            });
            admitted += 1;
        }
        Ok(admitted)
    }

    /// `q1Splash` in `effects/particles.ts`: splash grid; lava
    /// raises the base height and lengthens lifetimes.
    pub fn q1_splash(&mut self, origin: Vec3, seconds: f64, lava: bool) -> usize {
        let step: i64 = if lava { 1 } else { 4 };
        let mut admitted = 0;
        let mut i = -16;
        while i < 16 {
            let mut j = -16;
            while j < 16 {
                let k_start = if lava { 0 } else { -24 };
                let k_end = if lava { 1 } else { 32 };
                let mut k = k_start;
                while k < k_end {
                    let die = if lava {
                        seconds + 2.0 + ((self.next_rand() & 31) as f64) * 0.02
                    } else {
                        seconds + 0.2 + ((self.next_rand() & 7) as f64) * 0.02
                    };
                    let color = (if lava { 224 } else { 7 }) + ((self.next_rand() & 7) as i64);
                    let direction = if lava {
                        Vec3 {
                            x: (j * 8 + ((self.next_rand() & 7) as i64)) as f32,
                            y: (i * 8 + ((self.next_rand() & 7) as i64)) as f32,
                            z: 256.0,
                        }
                    } else {
                        Vec3 {
                            x: (j * 8) as f32,
                            y: (i * 8) as f32,
                            z: (k * 8) as f32,
                        }
                    };
                    let point = if lava {
                        Vec3 {
                            x: origin.x + direction.x,
                            y: origin.y + direction.y,
                            z: origin.z + ((self.next_rand() & 63) as f32),
                        }
                    } else {
                        Vec3 {
                            x: origin.x + (i as f32) + ((self.next_rand() & 3) as f32),
                            y: origin.y + (j as f32) + ((self.next_rand() & 3) as f32),
                            z: origin.z + (k as f32) + ((self.next_rand() & 3) as f32),
                        }
                    };
                    if self.q1.len() >= self.capacity {
                        return admitted;
                    }
                    let len = (direction.x * direction.x
                        + direction.y * direction.y
                        + direction.z * direction.z)
                        .sqrt();
                    let norm = if len == 0.0 {
                        Vec3::default()
                    } else {
                        Vec3 {
                            x: direction.x / len,
                            y: direction.y / len,
                            z: direction.z / len,
                        }
                    };
                    let speed = 50.0 + ((self.next_rand() & 63) as f32);
                    self.q1.push(Q1Particle {
                        origin: point,
                        velocity: Vec3 {
                            x: norm.x * speed,
                            y: norm.y * speed,
                            z: norm.z * speed,
                        },
                        color,
                        ramp: 0.0,
                        die,
                        kind: Q1ParticleKind::SlowGravity,
                    });
                    admitted += 1;
                    k += 4;
                }
                j += step;
            }
            i += step;
        }
        admitted
    }

    /// `q2Impact` in `effects/particles.ts`: Q2 impact particles
    /// with variant-specific spread and acceleration.
    pub fn q2_impact(
        &mut self,
        origin: Vec3,
        direction: Vec3,
        color: i64,
        count: usize,
        seconds: f64,
        variant: &str,
    ) -> usize {
        let gravity = Vec3 {
            x: 0.0,
            y: 0.0,
            z: -40.0,
        };
        let mut admitted = 0;
        for _ in 0..count {
            let shade = color
                + if variant == "fixed" || variant == "up" {
                    0
                } else {
                    (self.next_rand() & 7) as i64
                };
            let mask: u32 = match variant {
                "normal" => 31,
                "blaster" => 15,
                _ => 7,
            };
            let distance = (self.next_rand() & mask) as f64;
            let x_off =
                ((self.next_rand() & 7) as i64 - 4) as f32 + (distance * direction.x as f64) as f32;
            let x_v = if variant == "blaster" {
                direction.x * 30.0 + (self.signed() * 40.0) as f32
            } else {
                (self.signed() * 20.0) as f32
            };
            let y_off =
                ((self.next_rand() & 7) as i64 - 4) as f32 + (distance * direction.y as f64) as f32;
            let y_v = if variant == "blaster" {
                direction.y * 30.0 + (self.signed() * 40.0) as f32
            } else {
                (self.signed() * 20.0) as f32
            };
            let z_off =
                ((self.next_rand() & 7) as i64 - 4) as f32 + (distance * direction.z as f64) as f32;
            let z_v = if variant == "blaster" {
                direction.z * 30.0 + (self.signed() * 40.0) as f32
            } else {
                (self.signed() * 20.0) as f32
            };
            let x = origin.x + x_off;
            let vx = x_v;
            let y = origin.y + y_off;
            let vy = y_v;
            let z = origin.z + z_off;
            let vz = z_v;
            if self.q2.len() >= self.capacity {
                return admitted;
            }
            let acceleration = if variant == "up" {
                Vec3 {
                    x: -gravity.x,
                    y: -gravity.y,
                    z: -gravity.z,
                }
            } else {
                gravity
            };
            let alpha_velocity = -1.0 / (0.5 + self.unit() * 0.3);
            self.q2.push(Q2Particle {
                spawn_milliseconds: seconds * 1000.0,
                origin: Vec3 { x, y, z },
                velocity: Vec3 {
                    x: vx,
                    y: vy,
                    z: vz,
                },
                acceleration,
                color: shade,
                alpha: 1.0,
                alpha_velocity,
            });
            admitted += 1;
        }
        admitted
    }

    /// `q2Explosion` in `effects/particles.ts`: 256 particles;
    /// `bfg` selects the BFG palette.
    pub fn q2_explosion(&mut self, origin: Vec3, seconds: f64, bfg: bool) -> usize {
        let gravity = Vec3 {
            x: 0.0,
            y: 0.0,
            z: -40.0,
        };
        let mut admitted = 0;
        for _ in 0..256 {
            let color = (if bfg { 0xd0 } else { 0xe0 }) + ((self.next_rand() & 7) as i64);
            let x_off = ((self.next_rand() % 32) as i64 - 16) as f32;
            let x_vel = ((self.next_rand() % 384) as i64 - 192) as f32;
            let y_off = ((self.next_rand() % 32) as i64 - 16) as f32;
            let y_vel = ((self.next_rand() % 384) as i64 - 192) as f32;
            let z_off = ((self.next_rand() % 32) as i64 - 16) as f32;
            let z_vel = ((self.next_rand() % 384) as i64 - 192) as f32;
            let x = origin.x + x_off;
            let vx = x_vel;
            let y = origin.y + y_off;
            let vy = y_vel;
            let z = origin.z + z_off;
            let vz = z_vel;
            if self.q2.len() >= self.capacity {
                return admitted;
            }
            let alpha_velocity = -0.8 / (0.5 + self.unit() * 0.3);
            self.q2.push(Q2Particle {
                spawn_milliseconds: seconds * 1000.0,
                origin: Vec3 { x, y, z },
                velocity: Vec3 {
                    x: vx,
                    y: vy,
                    z: vz,
                },
                acceleration: gravity,
                color,
                alpha: 1.0,
                alpha_velocity,
            });
            admitted += 1;
        }
        admitted
    }

    /// `q2ColorExplosion` in `effects/particles.ts`: 128 particles
    /// over a palette run.
    pub fn q2_color_explosion(
        &mut self,
        origin: Vec3,
        seconds: f64,
        color: i64,
        run: i64,
    ) -> usize {
        let gravity = Vec3 {
            x: 0.0,
            y: 0.0,
            z: -40.0,
        };
        let run = if run == 0 { 0 } else { run };
        let mut admitted = 0;
        for _ in 0..128 {
            if self.q2.len() >= self.capacity {
                break;
            }
            let shade = color
                + if run == 0 {
                    0
                } else {
                    (self.next_rand() % (run as u32)) as i64
                };
            let x_off = ((self.next_rand() % 32) as i64 - 16) as f32;
            let x_vel = ((self.next_rand() % 256) as i64 - 128) as f32;
            let y_off = ((self.next_rand() % 32) as i64 - 16) as f32;
            let y_vel = ((self.next_rand() % 256) as i64 - 128) as f32;
            let z_off = ((self.next_rand() % 32) as i64 - 16) as f32;
            let z_vel = ((self.next_rand() % 256) as i64 - 128) as f32;
            let x = origin.x + x_off;
            let vx = x_vel;
            let y = origin.y + y_off;
            let vy = y_vel;
            let z = origin.z + z_off;
            let vz = z_vel;
            let alpha_velocity = -0.4 / (0.6 + self.unit() * 0.2);
            self.q2.push(Q2Particle {
                spawn_milliseconds: seconds * 1000.0,
                origin: Vec3 { x, y, z },
                velocity: Vec3 {
                    x: vx,
                    y: vy,
                    z: vz,
                },
                acceleration: gravity,
                color: shade,
                alpha: 1.0,
                alpha_velocity,
            });
            admitted += 1;
        }
        admitted
    }

    /// `q2BerserkSlam` (q2repro newfx.c).
    pub fn q2_berserk_slam(&mut self, origin: Vec3, direction: Vec3, seconds: f64) -> usize {
        let initial = Vec3 {
            x: direction.z,
            y: -direction.x,
            z: direction.y,
        };
        let dot = initial.x * direction.x + initial.y * direction.y + initial.z * direction.z;
        let mut right = Vec3 {
            x: initial.x - direction.x * dot,
            y: initial.y - direction.y * dot,
            z: initial.z - direction.z * dot,
        };
        let len = (right.x * right.x + right.y * right.y + right.z * right.z).sqrt();
        if len != 0.0 {
            right = Vec3 {
                x: right.x / len,
                y: right.y / len,
                z: right.z / len,
            };
        }
        let up = Vec3 {
            x: right.y * direction.z - right.z * direction.y,
            y: right.z * direction.x - right.x * direction.z,
            z: right.x * direction.y - right.y * direction.x,
        };
        let mut admitted = 0;
        for _ in 0..700 {
            if self.q2.len() >= self.capacity {
                break;
            }
            let color = 110 + 2 * ((self.next_rand() & 3) as i64);
            let v = Vec3 {
                x: direction.x * (self.unit() * 192.0) as f32
                    + right.x * (self.signed() * 192.0) as f32
                    + up.x * (self.signed() * 192.0) as f32,
                y: direction.y * (self.unit() * 192.0) as f32
                    + right.y * (self.signed() * 192.0) as f32
                    + up.y * (self.signed() * 192.0) as f32,
                z: direction.z * (self.unit() * 192.0) as f32
                    + right.z * (self.signed() * 192.0) as f32
                    + up.z * (self.signed() * 192.0) as f32,
            };
            let alpha_velocity = -1.0 / (0.5 + self.unit() * 0.3);
            self.q2.push(Q2Particle {
                spawn_milliseconds: seconds * 1000.0,
                origin,
                velocity: v,
                acceleration: Vec3::default(),
                color,
                alpha: 1.0,
                alpha_velocity,
            });
            admitted += 1;
        }
        admitted
    }

    /// `q2Steam` in `effects/particles.ts`.
    pub fn q2_steam(
        &mut self,
        origin: Vec3,
        direction: Vec3,
        color: i64,
        count: usize,
        magnitude: f64,
        seconds: f64,
        smoke: bool,
    ) -> bool {
        let gravity = Vec3 {
            x: 0.0,
            y: 0.0,
            z: -40.0,
        };
        let initial = Vec3 {
            x: direction.z,
            y: -direction.x,
            z: direction.y,
        };
        let dot = initial.x * direction.x + initial.y * direction.y + initial.z * direction.z;
        let mut right = Vec3 {
            x: initial.x - direction.x * dot,
            y: initial.y - direction.y * dot,
            z: initial.z - direction.z * dot,
        };
        let len = (right.x * right.x + right.y * right.y + right.z * right.z).sqrt();
        if len != 0.0 {
            right = Vec3 {
                x: right.x / len,
                y: right.y / len,
                z: right.z / len,
            };
        }
        let up = Vec3 {
            x: right.y * direction.z - right.z * direction.y,
            y: right.z * direction.x - right.x * direction.z,
            z: right.x * direction.y - right.y * direction.x,
        };
        for _ in 0..count {
            if self.q2.len() >= self.capacity {
                return false;
            }
            let shade = color + ((self.next_rand() & 7) as i64);
            let point = Vec3 {
                x: origin.x + (magnitude * 0.1 * self.signed()) as f32,
                y: origin.y + (magnitude * 0.1 * self.signed()) as f32,
                z: origin.z + (magnitude * 0.1 * self.signed()) as f32,
            };
            let velocity = Vec3 {
                x: direction.x * magnitude as f32
                    + right.x * ((self.signed() * magnitude / 3.0) as f32)
                    + up.x * ((self.signed() * magnitude / 3.0) as f32),
                y: direction.y * magnitude as f32
                    + right.y * ((self.signed() * magnitude / 3.0) as f32)
                    + up.y * ((self.signed() * magnitude / 3.0) as f32),
                z: direction.z * magnitude as f32
                    + right.z * ((self.signed() * magnitude / 3.0) as f32)
                    + up.z * ((self.signed() * magnitude / 3.0) as f32),
            };
            let alpha_velocity = -1.0 / (0.5 + self.unit() * 0.3);
            self.q2.push(Q2Particle {
                spawn_milliseconds: seconds * 1000.0,
                origin: point,
                velocity,
                acceleration: if smoke {
                    Vec3::default()
                } else {
                    Vec3 {
                        x: gravity.x * 0.5,
                        y: gravity.y * 0.5,
                        z: gravity.z * 0.5,
                    }
                },
                color: shade,
                alpha: 1.0,
                alpha_velocity,
            });
        }
        true
    }

    /// `q2ForceWall`.
    pub fn q2_force_wall(&mut self, start: Vec3, end: Vec3, color: i64, seconds: f64) -> usize {
        let delta = Vec3 {
            x: end.x - start.x,
            y: end.y - start.y,
            z: end.z - start.z,
        };
        let length = (delta.x * delta.x + delta.y * delta.y + delta.z * delta.z).sqrt();
        let direction = if length == 0.0 {
            Vec3::default()
        } else {
            Vec3 {
                x: delta.x / length,
                y: delta.y / length,
                z: delta.z / length,
            }
        };
        let mut admitted = 0;
        let mut distance = 0.0;
        while (distance as f32) < length && self.q2.len() < self.capacity {
            if self.unit() > 0.3 {
                let alpha_velocity = -1.0 / (3.0 + self.unit() * 0.5);
                let origin = Vec3 {
                    x: start.x + direction.x * distance as f32 + (self.signed() * 3.0) as f32,
                    y: start.y + direction.y * distance as f32 + (self.signed() * 3.0) as f32,
                    z: start.z + direction.z * distance as f32 + (self.signed() * 3.0) as f32,
                };
                let vel_z = (-40.0 - self.signed() * 10.0) as f32;
                self.q2.push(Q2Particle {
                    spawn_milliseconds: seconds * 1000.0,
                    origin,
                    velocity: Vec3 {
                        x: 0.0,
                        y: 0.0,
                        z: vel_z,
                    },
                    acceleration: Vec3::default(),
                    color,
                    alpha: 1.0,
                    alpha_velocity,
                });
                admitted += 1;
            }
            distance += 4.0;
        }
        admitted
    }

    /// `q2TrackerTrail`.
    pub fn q2_tracker_trail(&mut self, start: Vec3, end: Vec3, seconds: f64) -> usize {
        let delta = Vec3 {
            x: end.x - start.x,
            y: end.y - start.y,
            z: end.z - start.z,
        };
        let length = (delta.x * delta.x + delta.y * delta.y + delta.z * delta.z).sqrt();
        let direction = if length == 0.0 {
            Vec3::default()
        } else {
            Vec3 {
                x: delta.x / length,
                y: delta.y / length,
                z: delta.z / length,
            }
        };
        let horizontal = (direction.x * direction.x + direction.y * direction.y).sqrt();
        let axis = {
            let x: f32 = if horizontal == 0.0 {
                0.0
            } else {
                (-direction.z.atan2(horizontal) as f64 * 180.0 / std::f64::consts::PI) as f32
            };
            let y: f32 = if horizontal == 0.0 {
                0.0
            } else {
                (direction.y.atan2(direction.x) as f64 * 180.0 / std::f64::consts::PI) as f32
            };
            (x, y)
        };
        let a0 = Vec3 {
            x: axis.0.cos().to_radians() * axis.1.cos().to_radians(),
            y: 0.0,
            z: 0.0,
        };
        let a2 = Vec3 {
            x: (-axis.0.sin().to_radians()),
            y: (axis.1.sin().to_radians()),
            z: 0.0,
        };
        let _ = (a0, a2);
        let mut admitted = 0;
        let mut distance = 0.0;
        while (distance as f32) < length && self.q2.len() < self.capacity {
            let point = Vec3 {
                x: start.x + direction.x * distance as f32,
                y: start.y + direction.y * distance as f32,
                z: start.z + direction.z * distance as f32,
            };
            // Axis projection simplified: offset by 8 * cos(dot(point, axis0)).
            let sway =
                8.0 * (point.x * axis.0.cos() + point.y * axis.1.cos() + point.z * axis.0.sin());
            let origin = Vec3 {
                x: point.x + sway * a2.x,
                y: point.y + sway * a2.y,
                z: point.z,
            };
            self.q2.push(Q2Particle {
                spawn_milliseconds: seconds * 1000.0,
                origin,
                velocity: Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 5.0,
                },
                acceleration: Vec3::default(),
                color: 0,
                alpha: 1.0,
                alpha_velocity: -2.0,
            });
            admitted += 1;
            distance += 3.0;
        }
        admitted
    }

    /// `q2TrackerShell`: 300 tracker particles.
    pub fn q2_tracker_shell(&mut self, origin: Vec3, seconds: f64) -> usize {
        let mut admitted = 0;
        for _ in 0..300 {
            if self.q2.len() >= self.capacity {
                break;
            }
            let dir = Vec3 {
                x: self.signed() as f32,
                y: self.signed() as f32,
                z: self.signed() as f32,
            };
            let len = (dir.x * dir.x + dir.y * dir.y + dir.z * dir.z).sqrt();
            let norm = if len == 0.0 {
                Vec3::default()
            } else {
                Vec3 {
                    x: dir.x / len,
                    y: dir.y / len,
                    z: dir.z / len,
                }
            };
            self.q2.push(Q2Particle {
                spawn_milliseconds: seconds * 1000.0,
                origin: Vec3 {
                    x: origin.x + norm.x * 40.0,
                    y: origin.y + norm.y * 40.0,
                    z: origin.z + norm.z * 40.0,
                },
                velocity: Vec3::default(),
                acceleration: Vec3::default(),
                color: 0,
                alpha: 1.0,
                alpha_velocity: -10000.0,
            });
            admitted += 1;
        }
        admitted
    }

    /// `q2Respawn`: logout (500) versus item (64).
    pub fn q2_respawn(&mut self, origin: Vec3, seconds: f64, kind: &str) -> usize {
        let gravity = Vec3 {
            x: 0.0,
            y: 0.0,
            z: -40.0,
        };
        let logout = kind != "item";
        let base_color: i64 = match kind {
            "login" => 0xd0,
            "logout" => 0x40,
            "respawn" => 0xe0,
            _ => 0xd4,
        };
        let mut admitted = 0;
        for _ in 0..if logout { 500 } else { 64 } {
            let color = base_color
                + if logout {
                    (self.next_rand() & 7) as i64
                } else {
                    (self.next_rand() & 3) as i64
                };
            let point = if logout {
                Vec3 {
                    x: origin.x + (-16.0 + self.unit() * 32.0) as f32,
                    y: origin.y + (-16.0 + self.unit() * 32.0) as f32,
                    z: origin.z + (-24.0 + self.unit() * 56.0) as f32,
                }
            } else {
                Vec3 {
                    x: origin.x + (self.signed() * 8.0) as f32,
                    y: origin.y + (self.signed() * 8.0) as f32,
                    z: origin.z + (self.signed() * 8.0) as f32,
                }
            };
            if self.q2.len() >= self.capacity {
                return admitted;
            }
            let vel = Vec3 {
                x: (self.signed() * if logout { 20.0 } else { 8.0 }) as f32,
                y: (self.signed() * if logout { 20.0 } else { 8.0 }) as f32,
                z: (self.signed() * if logout { 20.0 } else { 8.0 }) as f32,
            };
            let alpha_velocity = -1.0 / (1.0 + self.unit() * 0.3);
            self.q2.push(Q2Particle {
                spawn_milliseconds: seconds * 1000.0,
                origin: point,
                velocity: vel,
                acceleration: if logout {
                    gravity
                } else {
                    Vec3 {
                        x: gravity.x * 0.2,
                        y: gravity.y * 0.2,
                        z: gravity.z * 0.2,
                    }
                },
                color,
                alpha: 1.0,
                alpha_velocity,
            });
            admitted += 1;
        }
        admitted
    }

    /// `q2Teleport`.
    pub fn q2_teleport(&mut self, origin: Vec3, seconds: f64) -> usize {
        let gravity = Vec3 {
            x: 0.0,
            y: 0.0,
            z: -40.0,
        };
        let mut admitted = 0;
        let mut i = -16;
        while i <= 16 {
            let mut j = -16;
            while j <= 16 {
                let mut k = -16;
                while k <= 32 {
                    let color = 7 + ((self.next_rand() & 7) as i64);
                    let alpha_velocity = -1.0 / (0.3 + ((self.next_rand() & 7) as f64) * 0.02);
                    let point = Vec3 {
                        x: origin.x + (i as f32) + ((self.next_rand() & 3) as f32),
                        y: origin.y + (j as f32) + ((self.next_rand() & 3) as f32),
                        z: origin.z + (k as f32) + ((self.next_rand() & 3) as f32),
                    };
                    if self.q2.len() >= self.capacity {
                        return admitted;
                    }
                    let dir = Vec3 {
                        x: (j * 8) as f32,
                        y: (i * 8) as f32,
                        z: (k * 8) as f32,
                    };
                    let len = (dir.x * dir.x + dir.y * dir.y + dir.z * dir.z).sqrt();
                    let norm = if len == 0.0 {
                        Vec3::default()
                    } else {
                        Vec3 {
                            x: dir.x / len,
                            y: dir.y / len,
                            z: dir.z / len,
                        }
                    };
                    let speed = 50.0 + ((self.next_rand() & 63) as f32);
                    self.q2.push(Q2Particle {
                        spawn_milliseconds: seconds * 1000.0,
                        origin: point,
                        velocity: Vec3 {
                            x: norm.x * speed,
                            y: norm.y * speed,
                            z: norm.z * speed,
                        },
                        acceleration: gravity,
                        color,
                        alpha: 1.0,
                        alpha_velocity,
                    });
                    admitted += 1;
                    k += 4;
                }
                j += 4;
            }
            i += 4;
        }
        admitted
    }

    /// `q2BigTeleport`: 4096 boss teleport particles.
    pub fn q2_big_teleport(&mut self, origin: Vec3, seconds: f64) -> usize {
        let colors: [i64; 4] = [16, 104, 168, 144];
        let mut admitted = 0;
        for _ in 0..4096 {
            if self.q2.len() >= self.capacity {
                break;
            }
            let color = colors[(self.next_rand() & 3) as usize];
            let angle = std::f64::consts::PI * 2.0 * (((self.next_rand() & 1023) as f64) / 1023.0);
            let distance = (self.next_rand() & 31) as f64;
            let x = angle.cos();
            let y = angle.sin();
            let vx = x * (70.0 + ((self.next_rand() & 63) as f64));
            let vy = y * (70.0 + ((self.next_rand() & 63) as f64));
            let z_off = (self.next_rand() % 90) as f64;
            let vz = -100.0 + ((self.next_rand() & 31) as f64);
            let alpha_velocity = -0.3 / (0.5 + self.unit() * 0.3);
            let origin = Vec3 {
                x: (origin.x as f64 + x * distance) as f32,
                y: (origin.y as f64 + y * distance) as f32,
                z: (origin.z as f64 + 8.0 + z_off) as f32,
            };
            let velocity = Vec3 {
                x: vx as f32,
                y: vy as f32,
                z: vz as f32,
            };
            self.q2.push(Q2Particle {
                spawn_milliseconds: seconds * 1000.0,
                origin,
                velocity,
                acceleration: Vec3 {
                    x: (-x * 100.0) as f32,
                    y: (-y * 100.0) as f32,
                    z: 160.0,
                },
                color,
                alpha: 1.0,
                alpha_velocity,
            });
            admitted += 1;
        }
        admitted
    }

    /// `q2Teleporter`: 8 teleporter particles.
    pub fn q2_teleporter(&mut self, origin: Vec3, seconds: f64) -> usize {
        let gravity = Vec3 {
            x: 0.0,
            y: 0.0,
            z: -40.0,
        };
        let mut admitted = 0;
        for _ in 0..8 {
            if self.q2.len() >= self.capacity {
                break;
            }
            let x = origin.x - 16.0 + ((self.next_rand() & 31) as f32);
            let vx = (self.signed() * 14.0) as f32;
            let y = origin.y - 16.0 + ((self.next_rand() & 31) as f32);
            let vy = (self.signed() * 14.0) as f32;
            let z = origin.z - 8.0 + ((self.next_rand() & 7) as f32);
            let vz = 80.0 + ((self.next_rand() & 7) as f32);
            let origin = Vec3 { x, y, z };
            let velocity = Vec3 {
                x: vx,
                y: vy,
                z: vz,
            };
            self.q2.push(Q2Particle {
                spawn_milliseconds: seconds * 1000.0,
                origin,
                velocity,
                acceleration: gravity,
                color: 0xdb,
                alpha: 1.0,
                alpha_velocity: -0.5,
            });
            admitted += 1;
        }
        admitted
    }

    /// `q2BlasterTrail`.
    pub fn q2_blaster_trail(&mut self, start: Vec3, end: Vec3, seconds: f64, green: bool) -> usize {
        let delta = Vec3 {
            x: end.x - start.x,
            y: end.y - start.y,
            z: end.z - start.z,
        };
        let length = (delta.x * delta.x + delta.y * delta.y + delta.z * delta.z).sqrt();
        let direction = if length == 0.0 {
            Vec3::default()
        } else {
            Vec3 {
                x: delta.x / length,
                y: delta.y / length,
                z: delta.z / length,
            }
        };
        let mut admitted = 0;
        let mut distance = 0.0;
        while (distance as f32) < length && self.q2.len() < self.capacity {
            let alpha_velocity = -1.0 / (0.3 + self.unit() * 0.2);
            let origin_base = Vec3 {
                x: start.x + direction.x * distance as f32,
                y: start.y + direction.y * distance as f32,
                z: start.z + direction.z * distance as f32,
            };
            let x = origin_base.x + self.signed() as f32;
            let vx = (self.signed() * 5.0) as f32;
            let y = origin_base.y + self.signed() as f32;
            let vy = (self.signed() * 5.0) as f32;
            let z = origin_base.z + self.signed() as f32;
            let vz = (self.signed() * 5.0) as f32;
            self.q2.push(Q2Particle {
                spawn_milliseconds: seconds * 1000.0,
                origin: Vec3 { x, y, z },
                velocity: Vec3 {
                    x: vx,
                    y: vy,
                    z: vz,
                },
                acceleration: Vec3::default(),
                color: if green { 0xd0 } else { 0xe0 },
                alpha: 1.0,
                alpha_velocity,
            });
            admitted += 1;
            distance += 5.0;
        }
        admitted
    }

    /// `q2DiminishingTrail`: rocket/smoke/blood decay
    /// with diminishing count (returns the decayed count).
    pub fn q2_diminishing_trail(
        &mut self,
        start: Vec3,
        end: Vec3,
        seconds: f64,
        mut count: i64,
        kind: &str,
    ) -> i64 {
        let blood = kind == "blood" || kind == "green-blood";
        let delta = Vec3 {
            x: end.x - start.x,
            y: end.y - start.y,
            z: end.z - start.z,
        };
        let length = (delta.x * delta.x + delta.y * delta.y + delta.z * delta.z).sqrt();
        let direction = if length == 0.0 {
            Vec3::default()
        } else {
            Vec3 {
                x: delta.x / length,
                y: delta.y / length,
                z: delta.z / length,
            }
        };
        let origin_scale: f32 = if count > 900 {
            4.0
        } else if count > 800 {
            2.0
        } else {
            1.0
        };
        let velocity_scale: f32 = if count > 900 {
            15.0
        } else if count > 800 {
            10.0
        } else {
            5.0
        };
        let mut distance = 0.0;
        while (distance as f32) < length && self.q2.len() < self.capacity {
            if (self.next_rand() & 1023) < (count as u32) {
                let alpha_velocity = -1.0 / (1.0 + self.unit() * if blood { 0.4 } else { 0.2 });
                let color = (if blood {
                    if kind == "blood" {
                        0xe8
                    } else {
                        0xdb
                    }
                } else {
                    4
                }) + ((self.next_rand() & 7) as i64);
                let point = Vec3 {
                    x: start.x + direction.x * distance as f32,
                    y: start.y + direction.y * distance as f32,
                    z: start.z + direction.z * distance as f32,
                };
                let x = point.x + self.signed() as f32 * origin_scale;
                let vx = self.signed() as f32 * velocity_scale;
                let y = point.y + self.signed() as f32 * origin_scale;
                let vy = self.signed() as f32 * velocity_scale;
                let z = point.z + self.signed() as f32 * origin_scale;
                let mut vz_vel = self.signed() as f32 * velocity_scale;
                if blood {
                    vz_vel -= 40.0;
                }
                let acceleration = if blood {
                    Vec3::default()
                } else {
                    Vec3 {
                        x: 0.0,
                        y: 0.0,
                        z: 20.0,
                    }
                };
                self.q2.push(Q2Particle {
                    spawn_milliseconds: seconds * 1000.0,
                    origin: Vec3 { x, y, z },
                    velocity: Vec3 {
                        x: vx,
                        y: vy,
                        z: vz_vel,
                    },
                    acceleration,
                    color,
                    alpha: 1.0,
                    alpha_velocity,
                });
            }
            count = count.max(100) - 5;
            if count < 100 {
                count = 100;
            }
            distance += 0.5;
        }
        if kind == "rocket" {
            let mut distance = 0.0;
            while (distance as f32) < length && self.q2.len() < self.capacity {
                if (self.next_rand() & 7) != 0 {
                    distance += 1.0;
                    continue;
                }
                let alpha_velocity = -1.0 / (1.0 + self.unit() * 0.2);
                let color = 0xdc + ((self.next_rand() & 3) as i64);
                let point = Vec3 {
                    x: start.x + direction.x * distance as f32,
                    y: start.y + direction.y * distance as f32,
                    z: start.z + direction.z * distance as f32,
                };
                let x = point.x + self.signed() as f32 * 5.0;
                let vx = self.signed() as f32 * 20.0;
                let y = point.y + self.signed() as f32 * 5.0;
                let vy = self.signed() as f32 * 20.0;
                let z = point.z + self.signed() as f32 * 5.0;
                let vz = self.signed() as f32 * 20.0;
                let gravity = Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: -40.0,
                };
                self.q2.push(Q2Particle {
                    spawn_milliseconds: seconds * 1000.0,
                    origin: Vec3 { x, y, z },
                    velocity: Vec3 {
                        x: vx,
                        y: vy,
                        z: vz,
                    },
                    acceleration: gravity,
                    color,
                    alpha: 1.0,
                    alpha_velocity,
                });
                distance += 1.0;
            }
        }
        count
    }

    /// `q2Rail`.
    pub fn q2_rail(&mut self, start: Vec3, end: Vec3, seconds: f64) -> usize {
        let delta = Vec3 {
            x: end.x - start.x,
            y: end.y - start.y,
            z: end.z - start.z,
        };
        let length = (delta.x * delta.x + delta.y * delta.y + delta.z * delta.z).sqrt();
        let direction = if length == 0.0 {
            Vec3::default()
        } else {
            Vec3 {
                x: delta.x / length,
                y: delta.y / length,
                z: delta.z / length,
            }
        };
        let initial = Vec3 {
            x: direction.z,
            y: -direction.x,
            z: direction.y,
        };
        let dot = initial.x * direction.x + initial.y * direction.y + initial.z * direction.z;
        let mut right = Vec3 {
            x: initial.x - direction.x * dot,
            y: initial.y - direction.y * dot,
            z: initial.z - direction.z * dot,
        };
        let rlen = (right.x * right.x + right.y * right.y + right.z * right.z).sqrt();
        if rlen != 0.0 {
            right = Vec3 {
                x: right.x / rlen,
                y: right.y / rlen,
                z: right.z / rlen,
            };
        }
        let up = Vec3 {
            x: right.y * direction.z - right.z * direction.y,
            y: right.z * direction.x - right.x * direction.z,
            z: right.x * direction.y - right.y * direction.x,
        };
        let mut admitted = 0;
        let steps = length.ceil() as usize;
        for i in 0..steps {
            if self.q2.len() >= self.capacity {
                return admitted;
            }
            let radial = Vec3 {
                x: right.x * (i as f32 * 0.1).cos() + up.x * (i as f32 * 0.1).sin(),
                y: right.y * (i as f32 * 0.1).cos() + up.y * (i as f32 * 0.1).sin(),
                z: right.z * (i as f32 * 0.1).cos() + up.z * (i as f32 * 0.1).sin(),
            };
            let alpha_velocity = -1.0 / (1.0 + self.unit() * 0.2);
            let color = 0x74 + ((self.next_rand() & 7) as i64);
            self.q2.push(Q2Particle {
                spawn_milliseconds: seconds * 1000.0,
                origin: Vec3 {
                    x: start.x + direction.x * i as f32 + radial.x * 3.0,
                    y: start.y + direction.y * i as f32 + radial.y * 3.0,
                    z: start.z + direction.z * i as f32 + radial.z * 3.0,
                },
                velocity: Vec3 {
                    x: radial.x * 6.0,
                    y: radial.y * 6.0,
                    z: radial.z * 6.0,
                },
                acceleration: Vec3::default(),
                color,
                alpha: 1.0,
                alpha_velocity,
            });
            admitted += 1;
        }
        let mut distance = 0.0;
        while (distance as f32) < length && self.q2.len() < self.capacity {
            let alpha_velocity = -1.0 / (0.6 + self.unit() * 0.2);
            let color = (self.next_rand() & 15) as i64;
            let point = Vec3 {
                x: start.x + direction.x * distance as f32,
                y: start.y + direction.y * distance as f32,
                z: start.z + direction.z * distance as f32,
            };
            let x = point.x + self.signed() as f32 * 3.0;
            let vx = self.signed() as f32 * 3.0;
            let y = point.y + self.signed() as f32 * 3.0;
            let vy = self.signed() as f32 * 3.0;
            let z = point.z + self.signed() as f32 * 3.0;
            let vz = self.signed() as f32 * 3.0;
            self.q2.push(Q2Particle {
                spawn_milliseconds: seconds * 1000.0,
                origin: Vec3 { x, y, z },
                velocity: Vec3 {
                    x: vx,
                    y: vy,
                    z: vz,
                },
                acceleration: Vec3::default(),
                color,
                alpha: 1.0,
                alpha_velocity,
            });
            admitted += 1;
            distance += 0.75;
        }
        admitted
    }

    /// `q2Bubbles`.
    pub fn q2_bubbles(&mut self, start: Vec3, end: Vec3, seconds: f64) -> usize {
        let delta = Vec3 {
            x: end.x - start.x,
            y: end.y - start.y,
            z: end.z - start.z,
        };
        let length = (delta.x * delta.x + delta.y * delta.y + delta.z * delta.z).sqrt();
        let direction = if length == 0.0 {
            Vec3::default()
        } else {
            Vec3 {
                x: delta.x / length,
                y: delta.y / length,
                z: delta.z / length,
            }
        };
        let mut admitted = 0;
        let mut distance = 0.0;
        while (distance as f32) < length && self.q2.len() < self.capacity {
            let alpha_velocity = -1.0 / (1.0 + self.unit() * 0.2);
            let color = 4 + ((self.next_rand() & 7) as i64);
            let point = Vec3 {
                x: start.x + direction.x * distance as f32,
                y: start.y + direction.y * distance as f32,
                z: start.z + direction.z * distance as f32,
            };
            let x = point.x + self.signed() as f32 * 2.0;
            let vx = self.signed() as f32 * 5.0;
            let y = point.y + self.signed() as f32 * 2.0;
            let vy = self.signed() as f32 * 5.0;
            let z = point.z + self.signed() as f32 * 2.0;
            let mut vz = self.signed() as f32 * 5.0;
            vz += 6.0;
            self.q2.push(Q2Particle {
                spawn_milliseconds: seconds * 1000.0,
                origin: Vec3 { x, y, z },
                velocity: Vec3 {
                    x: vx,
                    y: vy,
                    z: vz,
                },
                acceleration: Vec3::default(),
                color,
                alpha: 1.0,
                alpha_velocity,
            });
            admitted += 1;
            distance += 32.0;
        }
        admitted
    }

    /// `q2Tracer`-style emission: appends one Q2 particle;
    /// `false` when at capacity.
    pub fn q2_tracer(&mut self, origin: Vec3, velocity: Vec3, seconds: f64, color: i64) -> bool {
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
    /// Euler angles in degrees (`angles` in TS).
    pub angles: Vec3,
    pub start: f64,
    pub frames: i64,
    /// First animation frame (`baseFrame` in TS).
    pub base_frame: i64,
    /// Transient model path (`path` in TS).
    pub path: String,
    pub kind: ExplosionKind,
    /// Render flag bits (`flags` in TS).
    pub flags: i64,
    /// Skin for non-poly kinds (`skin` in TS).
    pub skin: i64,
    pub light_radius_value: f64,
    /// Light color; `None` carries no sampled light (`light: null`).
    pub light_color: Option<Vec3>,
}

/// Sampled explosion pose (`explosionModel` build leg in
/// `effects.ts`, minus the asset/renderer seam): interpolated
/// frame pair, alpha, skin, flag bits and the scaled light.
#[derive(Clone, Debug, PartialEq)]
pub struct ExplosionPose {
    pub origin: Vec3,
    /// Euler angles in degrees.
    pub angles: Vec3,
    /// Transient model path.
    pub path: String,
    /// Current frame (`baseFrame + frame + 1` in TS).
    pub frame: i64,
    /// Previous frame (`baseFrame + frame` in TS).
    pub previous_frame: i64,
    /// Interpolation weight (`1 - (fraction - frame)` in TS).
    pub back_lerp: f64,
    pub alpha: f64,
    pub skin: i64,
    /// Flag bits, with bit 32 set for poly frames >= 10.
    pub flags: i64,
    /// Sampled light `(radius, color)`; radius is `radius * alpha`.
    pub light: Option<(f64, Vec3)>,
}

/// One beam model segment (`beamModels` build leg in
/// `effects.ts`, minus the asset/renderer seam).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BeamSegment {
    pub origin: Vec3,
    /// Euler angles in degrees: pitch, yaw, roll.
    pub angles: Vec3,
    /// Flag bits: 8 for the lightning transient, else 0.
    pub flags: i64,
}

/// Beam family for batching (`beam.family` in `effects.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BeamFamily {
    Q1,
    Q2,
}

/// One transient beam model (`Beam` in `effects.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct BeamEntry {
    pub start: Vec3,
    pub end: Vec3,
    pub die: f64,
    pub width: f64,
    pub color: i64,
    /// Actor slot owning the beam (for dedup); `None` is untracked.
    pub actor: Option<u32>,
    /// Beam family (`q1` vs `q2` in TS).
    pub family: BeamFamily,
    /// Transient model path (`null` selects the `q2BeamBatch` path).
    pub model: Option<String>,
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
            angles: Vec3::default(),
            start,
            frames,
            base_frame: 0,
            path: String::new(),
            kind,
            flags: 0,
            skin: 0,
            light_radius_value,
            light_color: None,
        });
        true
    }

    /// Admit a full explosion descriptor (`explosions.push` in
    /// `effects.ts`); `false` at capacity.
    pub fn add_explosion_full(&mut self, entry: ExplosionEntry) -> bool {
        if self.explosions.len() >= self.explosion_capacity {
            return false;
        }
        self.explosions.push(entry);
        true
    }

    /// Admit a beam; `false` at capacity or past the segment cap.
    pub fn add_beam(&mut self, start: Vec3, end: Vec3, die: f64, width: f64, color: i64) -> bool {
        self.add_beam_full(start, end, die, width, color, None, BeamFamily::Q2, None)
    }

    /// Full beam admission (`beam(beam)` in `effects.ts`):
    /// replaces an existing beam with the same actor, family and
    /// model. Returns `false` when at capacity.
    pub fn add_beam_full(
        &mut self,
        start: Vec3,
        end: Vec3,
        die: f64,
        width: f64,
        color: i64,
        actor: Option<u32>,
        family: BeamFamily,
        model: Option<String>,
    ) -> bool {
        if width <= 0.0 {
            return false;
        }
        // Dedup leg: drop an older beam with the same actor/family/model.
        if let Some(actor_slot) = actor {
            if let Some(pos) = self.beams.iter().position(|beam| {
                beam.actor == Some(actor_slot) && beam.family == family && beam.model == model
            }) {
                self.beams.remove(pos);
            }
        }
        if self.beams.len() >= self.beam_capacity {
            return false;
        }
        // The 512 segment cap is a rendering fuel guard (beamModels
        // steps); the stored admission only tracks the beam itself.
        self.beams.push(BeamEntry {
            start,
            end,
            die,
            width,
            color,
            actor,
            family,
            model,
        });
        true
    }

    /// Beam segment plan (`beamModels` in `effects.ts`): computes
    /// the per-beam segment count and spacing. `steps` is capped
    /// at [`MAX_BEAM_SEGMENTS`] (512); `spacing` is 30 for Q1 and
    /// `(beam_length - model_length) / (steps - 1)` for Q2 (0 for
    /// a single segment). Returns `(steps, spacing, model_length)`.
    pub fn beam_segment_plan(
        start: Vec3,
        end: Vec3,
        family: BeamFamily,
        model: Option<&str>,
    ) -> (usize, f64, f64) {
        let delta = Vec3 {
            x: end.x - start.x,
            y: end.y - start.y,
            z: end.z - start.z,
        };
        let length = (delta.x * delta.x + delta.y * delta.y + delta.z * delta.z).sqrt() as f64;
        let is_lightning = is_lightning_model(model);
        // Q2 lightning transient length is 35; otherwise 30.
        let model_length: f64 = if is_lightning { 35.0 } else { 30.0 };
        let beam_length: f64 = if is_lightning { length - 20.0 } else { length };
        if !beam_length.is_finite() {
            return (0, 0.0, model_length);
        }
        let short_lightning = is_lightning && beam_length <= model_length;
        let steps: usize = if short_lightning {
            1
        } else {
            let raw = (beam_length / model_length).ceil() as usize;
            raw.min(MAX_BEAM_SEGMENTS)
        };
        let spacing: f64 = match family {
            BeamFamily::Q1 => 30.0,
            BeamFamily::Q2 => {
                if steps > 1 {
                    (beam_length - model_length) / (steps as f64 - 1.0)
                } else {
                    0.0
                }
            }
        };
        (steps, spacing, model_length)
    }

    /// Beam segment origins (`beamModels` build leg in `effects.ts`):
    /// lays out `steps` origins along `start`->`end` at `spacing`.
    /// Short lightning collapses to one segment at `end`.
    pub fn beam_segment_origins(
        start: Vec3,
        end: Vec3,
        family: BeamFamily,
        model: Option<&str>,
    ) -> Vec<Vec3> {
        let (steps, spacing, model_length) = Self::beam_segment_plan(start, end, family, model);
        if steps == 0 {
            return Vec::new();
        }
        let delta = Vec3 {
            x: end.x - start.x,
            y: end.y - start.y,
            z: end.z - start.z,
        };
        let length = (delta.x * delta.x + delta.y * delta.y + delta.z * delta.z).sqrt() as f64;
        let direction = if length == 0.0 {
            Vec3::default()
        } else {
            Vec3 {
                x: (delta.x as f64 / length) as f32,
                y: (delta.y as f64 / length) as f32,
                z: (delta.z as f64 / length) as f32,
            }
        };
        let is_lightning = is_lightning_model(model);
        let beam_length: f64 = if is_lightning { length - 20.0 } else { length };
        let short_lightning = is_lightning && beam_length <= model_length;
        let mut origins = Vec::with_capacity(steps);
        for segment in 0..steps {
            let origin = if short_lightning {
                end
            } else {
                Vec3 {
                    x: start.x + direction.x * (segment as f64 * spacing) as f32,
                    y: start.y + direction.y * (segment as f64 * spacing) as f32,
                    z: start.z + direction.z * (segment as f64 * spacing) as f32,
                }
            };
            origins.push(origin);
        }
        origins
    }

    /// Beam pitch/yaw in degrees (`beamModels` angle leg in
    /// `effects.ts`): yaw from `atan2(dy, dx)`, pitch from
    /// `-atan2(dz, horizontal)`. Vertical beams use -90/90 (Q1)
    /// or 90/270 (Q2); Q1 truncates toward zero, Q2 wraps
    /// negatives by +360. Returns `(pitch, yaw)`.
    pub fn beam_angles(start: Vec3, end: Vec3, family: BeamFamily) -> (f64, f64) {
        let dx = (end.x - start.x) as f64;
        let dy = (end.y - start.y) as f64;
        let dz = (end.z - start.z) as f64;
        let horizontal = dx.hypot(dy);
        let yaw_angle = if horizontal == 0.0 {
            0.0
        } else {
            dy.atan2(dx) * 180.0 / std::f64::consts::PI
        };
        let pitch_angle = if horizontal == 0.0 {
            match family {
                BeamFamily::Q1 => {
                    if dz > 0.0 {
                        -90.0
                    } else {
                        90.0
                    }
                }
                BeamFamily::Q2 => {
                    if dz > 0.0 {
                        90.0
                    } else {
                        270.0
                    }
                }
            }
        } else {
            -dz.atan2(horizontal) * 180.0 / std::f64::consts::PI
        };
        let (pitch, yaw) = match family {
            BeamFamily::Q1 => (pitch_angle.trunc(), yaw_angle.trunc()),
            BeamFamily::Q2 => (
                if pitch_angle < 0.0 {
                    pitch_angle + 360.0
                } else {
                    pitch_angle
                },
                if yaw_angle < 0.0 {
                    yaw_angle + 360.0
                } else {
                    yaw_angle
                },
            ),
        };
        (pitch, yaw)
    }

    /// Beam model segments (`beamModels` in `effects.ts`): origins
    /// from [`Self::beam_segment_origins`] with per-segment angles
    /// and flag bits. `rolls` supplies the already-drawn
    /// `nextInteger % 360` roll per segment (missing entries roll
    /// 0); passing the same rolls to a second build from a pose
    /// origin reproduces the TS local/remote roll sharing. The
    /// lightning transient flips to `(-pitch, yaw + 180)` unless
    /// it collapsed to the short single segment at `end`.
    pub fn beam_segments(
        start: Vec3,
        end: Vec3,
        family: BeamFamily,
        model: Option<&str>,
        rolls: &[i64],
    ) -> Vec<BeamSegment> {
        let origins = Self::beam_segment_origins(start, end, family, model);
        if origins.is_empty() {
            return Vec::new();
        }
        let (_, _, model_length) = Self::beam_segment_plan(start, end, family, model);
        let delta = Vec3 {
            x: end.x - start.x,
            y: end.y - start.y,
            z: end.z - start.z,
        };
        let length = (delta.x * delta.x + delta.y * delta.y + delta.z * delta.z).sqrt() as f64;
        let lightning = is_lightning_model(model);
        let beam_length = if lightning { length - 20.0 } else { length };
        let short_lightning = lightning && beam_length <= model_length;
        let (pitch, yaw) = Self::beam_angles(start, end, family);
        let (angle_x, angle_y) = if lightning && !short_lightning {
            (-pitch, yaw + 180.0)
        } else {
            (pitch, yaw)
        };
        let flags: i64 = if lightning { 8 } else { 0 };
        origins
            .into_iter()
            .enumerate()
            .map(|(segment, origin)| BeamSegment {
                origin,
                angles: Vec3 {
                    x: angle_x as f32,
                    y: angle_y as f32,
                    z: rolls.get(segment).copied().unwrap_or(0) as f32,
                },
                flags,
            })
            .collect()
    }

    /// `explosionModel` frame in `effects.ts`: `fraction` is the
    /// 100ms step from `start`, `frame` clamps to zero, `alpha`
    /// depends on kind (flash 1, misc fade, poly 16-frame ramp),
    /// `skin` follows the poly frame table.
    pub fn explosion_frame(entry: &ExplosionEntry, now: f64) -> (i64, f64, i64) {
        let fraction = ((now * 1000.0).round() - (entry.start * 1000.0).round()) / 100.0;
        let frame = fraction.floor().max(0.0) as i64;
        let alpha = match entry.kind {
            ExplosionKind::Flash => 1.0,
            ExplosionKind::Misc => 1.0 - fraction / ((entry.frames - 1).max(1) as f64),
            ExplosionKind::Poly => (16.0 - frame as f64) / 16.0,
        }
        .clamp(0.0, 1.0);
        let skin = match entry.kind {
            ExplosionKind::Poly => {
                if frame < 10 {
                    frame >> 1
                } else if frame < 13 {
                    5
                } else {
                    6
                }
            }
            _ => entry.skin,
        };
        (frame, alpha, skin)
    }

    /// Full explosion pose (`explosionModel` in `effects.ts`):
    /// interpolated frame pair around `base_frame`, unclamped
    /// alpha (the legacy [`Self::explosion_frame`] clamps), skin,
    /// flag bits with the poly late-frame bit 32, and the sampled
    /// light scaled by alpha.
    pub fn explosion_pose(entry: &ExplosionEntry, now: f64) -> ExplosionPose {
        let fraction = ((now * 1000.0).round() - (entry.start * 1000.0).round()) / 100.0;
        let frame = fraction.floor().max(0.0) as i64;
        let alpha = match entry.kind {
            ExplosionKind::Flash => 1.0,
            ExplosionKind::Misc => 1.0 - fraction / ((entry.frames - 1).max(1) as f64),
            ExplosionKind::Poly => (16.0 - frame as f64) / 16.0,
        };
        let skin = match entry.kind {
            ExplosionKind::Poly => {
                if frame < 10 {
                    frame >> 1
                } else if frame < 13 {
                    5
                } else {
                    6
                }
            }
            _ => entry.skin,
        };
        let flags = entry.flags
            | if entry.kind == ExplosionKind::Poly && frame >= 10 {
                32
            } else {
                0
            };
        ExplosionPose {
            origin: entry.origin,
            angles: entry.angles,
            path: entry.path.clone(),
            frame: entry.base_frame + frame + 1,
            previous_frame: entry.base_frame + frame,
            back_lerp: 1.0 - (fraction - frame as f64),
            alpha,
            skin,
            flags,
            light: entry
                .light_color
                .map(|color| (entry.light_radius_value * alpha, color)),
        }
    }

    /// Whether an explosion is live at `now`
    /// (`Math.floor(... / 100) < frames - 1`).
    fn explosion_alive(entry: &ExplosionEntry, now: f64) -> bool {
        let steps = ((now * 1000.0).round() - (entry.start * 1000.0).round()) / 100.0;
        steps.floor() < (entry.frames - 1) as f64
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
    /// counts `(explosions, beams, lights)`. Explosions live for
    /// `(frames - 1) * 100ms` steps, beams for `die`, lights for
    /// `die` with a positive decimated radius.
    pub fn expire(&mut self, now: f64) -> (usize, usize, usize) {
        let before = (self.explosions.len(), self.beams.len(), self.lights.len());
        self.explosions
            .retain(|entry| Self::explosion_alive(entry, now));
        self.beams.retain(|entry| now <= entry.die);
        self.lights
            .retain(|entry| entry.radius_at(now) > 0.0 && now <= entry.die);
        let after = (self.explosions.len(), self.beams.len(), self.lights.len());
        (before.0 - after.0, before.1 - after.1, before.2 - after.2)
    }

    /// Live explosion origins at `now`.
    pub fn live_explosions(&self, now: f64) -> Vec<Vec3> {
        self.explosions
            .iter()
            .filter(|entry| Self::explosion_alive(entry, now))
            .map(|entry| entry.origin)
            .collect()
    }

    /// Live explosion frames at `now` (`explosionModel` leg).
    pub fn live_explosion_frames(&self, now: f64) -> Vec<(Vec3, i64, f64, i64)> {
        self.explosions
            .iter()
            .filter(|entry| Self::explosion_alive(entry, now))
            .map(|entry| {
                let (frame, alpha, skin) = Self::explosion_frame(entry, now);
                (entry.origin, frame, alpha, skin)
            })
            .collect()
    }

    /// Live explosion poses at `now` (`explosionModel` leg).
    pub fn live_explosion_poses(&self, now: f64) -> Vec<ExplosionPose> {
        self.explosions
            .iter()
            .filter(|entry| Self::explosion_alive(entry, now))
            .map(|entry| Self::explosion_pose(entry, now))
            .collect()
    }

    /// Live beams at `now`.
    pub fn live_beams(&self, _now: f64) -> &[BeamEntry] {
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
            Some(format!(
                "unresolved {} effect: {}",
                effect.kind, effect.reason
            ))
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

// --- Q3 application effects host ---
// Port of `src/app/bootstrap/effects/q3.ts` (`Q3ApplicationEffects`):
// source cgame effect producers joined to shared assets, collision and
// drawing. Asset loading, collision queries, and renderer-side material
// registration stay behind the [`Q3EffectsAssetHost`] seam; event
// dispatch, the sound queue, effect planning over the
// `quake_content::q3_effects` kernels, and frame lifecycle are real.

/// Sound capacity for the Q3 effect ring (`new EventRing(8192)` in TS).
pub const Q3_EFFECT_SOUND_CAPACITY: usize = 8192;

/// How `SourceEffectSound.playback` targets a sound (`source_ql`).
#[derive(Clone, Debug, PartialEq)]
pub enum SourceEffectPlayback {
    /// Play once.
    Once,
    /// Follow an actor.
    Actor(i32),
    /// Loop at a velocity following an actor.
    Loop { actor: i32, velocity: Vec3 },
}

/// One Q3 effect sound (`SourceEffectSound` in `effects/q3.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct SourceEffectSound {
    /// Content identifier.
    pub content: String,
    /// Registered sound path.
    pub path: String,
    /// Fixed world origin.
    pub origin: Vec3,
    /// Playback channel.
    pub channel: i32,
    /// Playback volume (0..=1).
    pub volume: f64,
    /// Engine time in seconds (`state.time / 1000` in TS).
    pub seconds: f64,
    /// Playback target.
    pub playback: SourceEffectPlayback,
}

/// Q3 effect media name tables (`create` in `effects/q3.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q3EffectMediaNames {
    /// Shader names from `common` plus the product variant.
    pub shaders: Vec<&'static str>,
    /// Model paths from `common` plus the product variant.
    pub models: Vec<&'static str>,
    /// Sound paths from the product variant.
    pub sounds: Vec<&'static str>,
    /// Local-entity number shaders (`gfx/2d/numbers/*`).
    pub number_shaders: Vec<&'static str>,
}

/// `create` media tables in `effects/q3.ts`: `baseq3` versus
/// `missionpack` variants over the shared `common` table.
pub fn q3_effect_media_names(missionpack: bool) -> Q3EffectMediaNames {
    let mut shaders = vec![
        "waterBubble",
        "smokePuffRagePro",
        "bloodExplosion",
        "smokePuff",
        "bloodTrail",
        "bloodMark",
        "burnMark",
    ];
    let mut models = vec![
        "models/gibs/skull.md3",
        "models/gibs/brain.md3",
        "models/gibs/abdomen.md3",
        "models/gibs/arm.md3",
        "models/gibs/chest.md3",
        "models/gibs/fist.md3",
        "models/gibs/foot.md3",
        "models/gibs/forearm.md3",
        "models/gibs/intestine.md3",
        "models/gibs/leg.md3",
        "models/weapons2/shells/s_shell.md3",
    ];
    let mut sounds: Vec<&'static str> = Vec::new();
    if missionpack {
        shaders.extend_from_slice(&["lightningBolt", "rocketExplosion", "teleportEffect"]);
        models.extend_from_slice(&[
            "models/powerups/pop.md3",
            "models/weaphits/kamboom2.md3",
            "models/weaphits/boom01.md3",
            "models/powerups/shield/impact.md3",
            "models/powerups/shield/juicer.md3",
            "models/weaphits/kamwave.md3",
        ]);
        sounds.extend_from_slice(&[
            "sound/items/obelisk_hit_01.wav",
            "sound/items/obelisk_hit_02.wav",
            "sound/items/obelisk_hit_03.wav",
            "sound/items/invul_impact_01.wav",
            "sound/items/invul_impact_02.wav",
            "sound/items/invul_impact_03.wav",
            "sound/items/invul_juiced.wav",
            "sound/items/kam_explode.wav",
            "sound/items/kam_implode.wav",
        ]);
    } else {
        shaders.push("teleportEffect");
        models.push("models/misc/telep.md3");
    }
    let number_shaders = vec![
        "gfx/2d/numbers/zero_32b",
        "gfx/2d/numbers/one_32b",
        "gfx/2d/numbers/two_32b",
        "gfx/2d/numbers/three_32b",
        "gfx/2d/numbers/four_32b",
        "gfx/2d/numbers/five_32b",
        "gfx/2d/numbers/six_32b",
        "gfx/2d/numbers/seven_32b",
        "gfx/2d/numbers/eight_32b",
        "gfx/2d/numbers/nine_32b",
        "gfx/2d/numbers/minus_32b",
    ];
    Q3EffectMediaNames {
        shaders,
        models,
        sounds,
        number_shaders,
    }
}

/// One recorded producer step (`spawnEffect`, `smokePuff`, `gibPlayer`
/// legs of the TS `event` dispatch).
#[derive(Clone, Debug, PartialEq)]
pub struct Q3EffectCommand {
    /// `spawn` (teleport in/out), `smoke-puff` (jump pad), `gib`.
    pub kind: &'static str,
    /// World origin.
    pub origin: Vec3,
    /// Effect start in milliseconds.
    pub start: i32,
    /// Effect end in milliseconds.
    pub end: i32,
}

/// Host seam for Q3 effect asset loading and hardware classification
/// (`ApplicationAssets`, `SoundBank`, `q3EffectHardware` in TS).
pub trait Q3EffectsAssetHost {
    /// Whether the hardware classification is `ragepro`.
    fn ragepro_hardware(&self) -> bool;
}

/// Mark projector adapter (`worldMarkProjector` in `effects/q3.ts`
/// joined to the content `MarkProjector` seam): the content seam
/// passes only the projected quad corners, so the -20 normal
/// projection of `marks.ts` (`scale3(direction, -20)`) is derived
/// from the quad edges. `BspMarkProjector` normalizes the
/// projection internally, so only the direction matters.
pub struct HostMarkProjector {
    projector: BspMarkProjector,
}

impl HostMarkProjector {
    /// Wrap a `worldMarkProjector` BSP projector.
    pub fn new(projector: BspMarkProjector) -> Self {
        Self { projector }
    }
}

impl MarkProjector for HostMarkProjector {
    fn mark_fragments(&self, corners: &[[f64; 3]; 4]) -> Vec<Vec<[f64; 3]>> {
        let edge1 = [
            corners[1][0] - corners[0][0],
            corners[1][1] - corners[0][1],
            corners[1][2] - corners[0][2],
        ];
        let edge2 = [
            corners[3][0] - corners[0][0],
            corners[3][1] - corners[0][1],
            corners[3][2] - corners[0][2],
        ];
        // `cross(axis1, axis2)` is `-normal` in `marks.ts` (axis1 =
        // cross(normal, axis2)); the corner edges scale it by
        // `(2 * radius)^2`, which normalization removes.
        let cross = [
            edge1[1] * edge2[2] - edge1[2] * edge2[1],
            edge1[2] * edge2[0] - edge1[0] * edge2[2],
            edge1[0] * edge2[1] - edge1[1] * edge2[0],
        ];
        let length = (cross[0] * cross[0] + cross[1] * cross[1] + cross[2] * cross[2]).sqrt();
        if length == 0.0 || !length.is_finite() {
            return Vec::new();
        }
        // Projection `direction * -20` with `direction = normal`,
        // i.e. `+20 * cross / |cross|`.
        let projection = [
            20.0 * cross[0] / length,
            20.0 * cross[1] / length,
            20.0 * cross[2] / length,
        ];
        let points = [corners[0], corners[1], corners[2], corners[3]];
        let Ok((all, fragments)) =
            self.projector
                .mark_fragments(&points, projection, MAX_MARK_POINTS, MAX_MARK_FRAGMENTS)
        else {
            return Vec::new();
        };
        fragments
            .into_iter()
            .filter_map(|fragment| {
                all.get(
                    fragment.first_point..fragment.first_point.saturating_add(fragment.point_count),
                )
                .map(|ring| ring.to_vec())
            })
            .collect()
    }
}

/// `ImpactMarkOptions` for the host (`{ clock, enabled,
/// energyShader }` in `create`): the clock is the host time, the
/// marks are always enabled, and the energy-shader gate is null.
#[derive(Clone, Debug, Default)]
pub struct Q3MarkOptions {
    /// Mark clock in milliseconds, snapshotted from the host time.
    pub clock: i32,
    /// Energy-shader gate (`null` in `create`).
    pub energy_shader: Option<String>,
}

impl MarkOptions for Q3MarkOptions {
    fn clock(&self) -> i32 {
        self.clock
    }

    fn enabled(&self) -> bool {
        true
    }

    fn energy_shader(&self) -> Option<String> {
        self.energy_shader.clone()
    }
}

/// Admitted mark polygon (`poly` in `marks.ts`) as a presentation
/// `RefPoly`: shader name to `SceneShader`, flat f64 triples to
/// `Vec3`/`Vec2`, byte colors (0..=255) to `Vec4`.
pub fn mark_poly_to_ref_poly(poly: &MarkPoly) -> RefPoly {
    RefPoly {
        shader: poly.shader.clone().map(|name| SceneShader { name }),
        vertices: poly
            .vertices
            .iter()
            .map(|vertex| RefPolyVertex {
                position: Vec3 {
                    x: vertex.position[0] as f32,
                    y: vertex.position[1] as f32,
                    z: vertex.position[2] as f32,
                },
                tex_coord: Vec2 {
                    x: vertex.tex[0] as f32,
                    y: vertex.tex[1] as f32,
                },
                color: Vec4 {
                    x: vertex.color[0] as f32,
                    y: vertex.color[1] as f32,
                    z: vertex.color[2] as f32,
                    w: vertex.color[3] as f32,
                },
            })
            .collect(),
    }
}

/// Q3 application effects host (`Q3ApplicationEffects` in
/// `effects/q3.ts`): `ClientEffects` over the `q3_effects` kernels,
/// the `LocalEntitySystem` pool, the impact-mark store, and the
/// bounded sound queue. Scene admission/rendering stays host-side via
/// the frame summary.
pub struct Q3ApplicationEffects {
    /// Effect clock in milliseconds, set by `event`/`prepare`.
    pub time: i32,
    missionpack: bool,
    effects: ClientEffects,
    system: LocalEntitySystem,
    marks: ImpactMarkSystem,
    projector: Option<HostMarkProjector>,
    polys: Vec<RefPoly>,
    sounds: Vec<SourceEffectSound>,
    sound_paths: HashMap<i32, String>,
    rng_seed: u32,
    commands: Vec<Q3EffectCommand>,
    lights: Vec<DynamicLight>,
    closed: bool,
}

impl Q3ApplicationEffects {
    /// New host for a product (`baseq3` or `missionpack`), with the
    /// effect options `create` installs (`blood`/`gibs`/`scorePlum`
    /// on, no projectile-trail suppression).
    pub fn new(missionpack: bool, ragepro: bool) -> Self {
        let options = EffectOptions {
            no_projectile_trail: false,
            blood: true,
            gibs: true,
            score_plum: true,
            ragepro,
        };
        Self {
            time: 0,
            missionpack,
            effects: ClientEffects::new(options, 0),
            system: LocalEntitySystem::new(missionpack),
            marks: ImpactMarkSystem::new(),
            projector: None,
            polys: Vec::new(),
            sounds: Vec::new(),
            sound_paths: HashMap::new(),
            rng_seed: 0x92,
            commands: Vec::new(),
            lights: Vec::new(),
            closed: false,
        }
    }

    /// New host for a product and a hardware-classifying host.
    pub fn with_host(missionpack: bool, host: &impl Q3EffectsAssetHost) -> Self {
        Self::new(missionpack, host.ragepro_hardware())
    }

    /// Registers a sound handle so `start_sound` can resolve it
    /// (`names` map in `create`).
    pub fn register_sound(&mut self, pcm: i32, path: &str) {
        self.sound_paths.insert(pcm, path.to_string());
    }

    /// Whether the host is closed.
    pub fn is_closed(&self) -> bool {
        self.closed
    }

    /// Recorded producer commands since `prepare`/last drain.
    pub fn commands(&self) -> &[Q3EffectCommand] {
        &self.commands
    }

    /// Admitted lights this frame.
    pub fn lights(&self) -> &[DynamicLight] {
        &self.lights
    }

    /// Admits one dynamic light (`addLight` in `prepare`).
    pub fn admit_light(&mut self, light: DynamicLight) {
        self.lights.push(light);
    }

    /// Active local entities in the pool.
    pub fn active_count(&self) -> i32 {
        self.system.pool.active_count()
    }

    /// Stored impact marks.
    pub fn active_mark_count(&self) -> usize {
        self.marks.active_mark_count()
    }

    /// Installs the world mark projector (`worldMarkProjector`
    /// over the world assets in `create`); marks stay inert
    /// until installed.
    pub fn set_mark_projector(&mut self, projector: BspMarkProjector) {
        self.projector = Some(HostMarkProjector::new(projector));
    }

    /// Admitted mark polygons sampled by `prepare`
    /// (`marks.addMarks()` admission in `prepare`).
    pub fn mark_polys(&self) -> &[RefPoly] {
        &self.polys
    }

    /// `impactMark` in `marks.ts`: projects one quad and stores
    /// (or emits, when `temporary`) the fragments. Returns the
    /// emitted temporary polygons; stored marks are observed via
    /// [`Self::add_marks`]/[`Self::mark_polys`].
    pub fn impact_mark(&mut self, request: &HostImpactMarkRequest) -> Result<Vec<RefPoly>, String> {
        let Some(projector) = self.projector.as_ref() else {
            return Err("mark projector not installed".to_string());
        };
        let options = Q3MarkOptions {
            clock: self.time,
            energy_shader: None,
        };
        let shader = request.shader.as_ref().map(|shader| shader.name.clone());
        let polys = self.marks.impact_mark(
            projector,
            &options,
            shader,
            [
                request.origin.x as f64,
                request.origin.y as f64,
                request.origin.z as f64,
            ],
            [
                request.direction.x as f64,
                request.direction.y as f64,
                request.direction.z as f64,
            ],
            request.orientation,
            [
                request.color.x as f64,
                request.color.y as f64,
                request.color.z as f64,
                request.color.w as f64,
            ],
            request.alpha_fade,
            request.radius,
            request.temporary,
        )?;
        Ok(polys.iter().map(mark_poly_to_ref_poly).collect())
    }

    /// `addMarks` in `marks.ts`: swept, faded live polygons as
    /// admitted `RefPoly` entries.
    pub fn add_marks(&mut self) -> Result<Vec<RefPoly>, String> {
        if self.projector.is_none() {
            return Err("mark projector not installed".to_string());
        }
        let options = Q3MarkOptions {
            clock: self.time,
            energy_shader: None,
        };
        let polys = self.marks.add_marks(&options)?;
        Ok(polys.iter().map(mark_poly_to_ref_poly).collect())
    }

    fn next_rand(&mut self) -> i32 {
        // `GameRandom` stand-in: 15-bit step matching the smoke seed stream.
        self.rng_seed = self.rng_seed.wrapping_mul(1664525).wrapping_add(1013904223);
        ((self.rng_seed >> 8) & 0x7fff) as i32
    }

    /// `sourceSound` in `create`: `null` handles are ignored; a handle
    /// without registration is an error.
    pub fn start_sound(
        &mut self,
        pcm: i32,
        origin: Vec3,
        channel: i32,
        volume: f64,
        actor: Option<i32>,
    ) -> Result<(), String> {
        let Some(path) = self.sound_paths.get(&pcm).cloned() else {
            return Err("Q3 local sound lacks source registration".to_string());
        };
        if self.sounds.len() >= Q3_EFFECT_SOUND_CAPACITY {
            return Err("Q3 effect sound ring is full".to_string());
        }
        self.sounds.push(SourceEffectSound {
            content: if self.missionpack {
                "missionpack".to_string()
            } else {
                "baseq3".to_string()
            },
            path,
            origin,
            channel,
            volume,
            seconds: self.time as f64 / 1000.0,
            playback: match actor {
                None => SourceEffectPlayback::Once,
                Some(actor) => SourceEffectPlayback::Actor(actor),
            },
        });
        Ok(())
    }

    /// `event` in `effects/q3.ts`: entity-event dispatch with the
    /// `& ~0x300` mask. Handled events return `true`, others `false`.
    pub fn event(&mut self, raw_event: i32, time_ms: i32, origin: Vec3) -> bool {
        self.time = time_ms;
        self.effects.time = time_ms;
        let event = EntityEvent::from_i32(raw_event & !0x300);
        match event {
            Some(EntityEvent::PlayerTeleportIn) | Some(EntityEvent::PlayerTeleportOut) => {
                let end = quake_content::q3_effects::spawn_end_time(time_ms);
                self.commands.push(Q3EffectCommand {
                    kind: "spawn",
                    origin,
                    start: time_ms,
                    end,
                });
                true
            }
            Some(EntityEvent::JumpPad) => {
                let plan = self.effects.smoke_plan(time_ms, time_ms, 1000.0);
                self.commands.push(Q3EffectCommand {
                    kind: "smoke-puff",
                    origin,
                    start: plan.start,
                    end: plan.end,
                });
                true
            }
            Some(EntityEvent::GibPlayer) => {
                let end = quake_content::q3_effects::spawn_end_time(time_ms);
                self.commands.push(Q3EffectCommand {
                    kind: "gib",
                    origin,
                    start: time_ms,
                    end,
                });
                true
            }
            Some(
                EntityEvent::None
                | EntityEvent::Footstep
                | EntityEvent::FootstepMetal
                | EntityEvent::Footsplash
                | EntityEvent::Footwade
                | EntityEvent::Swim
                | EntityEvent::Step4
                | EntityEvent::Step8
                | EntityEvent::Step12
                | EntityEvent::Step16
                | EntityEvent::FallShort
                | EntityEvent::FallMedium
                | EntityEvent::FallFar
                | EntityEvent::Jump
                | EntityEvent::WaterTouch
                | EntityEvent::WaterLeave
                | EntityEvent::WaterUnder
                | EntityEvent::WaterClear
                | EntityEvent::NoAmmo
                | EntityEvent::ChangeWeapon
                | EntityEvent::Pain
                | EntityEvent::Death1
                | EntityEvent::Death2
                | EntityEvent::Death3
                | EntityEvent::Obituary
                | EntityEvent::StopLoopingSound
                | EntityEvent::Taunt,
            ) => true,
            _ => false,
        }
    }

    /// `prepare` in `effects/q3.ts`: advances the clock, drops captured
    /// lights, and steps the local-entity system so expired slots are
    /// freed. Returns the freed-slot count.
    pub fn prepare(&mut self, time_ms: i32) -> usize {
        self.time = time_ms;
        self.effects.time = time_ms;
        self.lights.clear();
        self.polys.clear();
        if self.projector.is_some() {
            // `marks.addMarks()` admission in `prepare`: the clock is
            // a signed 32-bit millisecond already, so sampling cannot
            // fail; an unsampled failure leaves the admission empty.
            if let Ok(polys) = self.add_marks() {
                self.polys = polys;
            }
        }
        self.system.step(time_ms).len()
    }

    /// `frame` summary: local entities, lights, pending sounds and
    /// recorded commands for the scene admission leg.
    pub fn frame_counts(&self) -> (i32, usize, usize, usize) {
        (
            self.active_count(),
            self.lights.len(),
            self.sounds.len(),
            self.commands.len(),
        )
    }

    /// `drainSounds` in `effects/q3.ts`.
    pub fn drain_sounds(&mut self) -> Vec<SourceEffectSound> {
        std::mem::take(&mut self.sounds)
    }

    /// `resetRound` in `effects/q3.ts`.
    pub fn reset_round(&mut self) {
        self.system.pool.initialize();
        self.marks.reset();
        self.commands.clear();
        self.lights.clear();
        self.polys.clear();
        self.sounds.clear();
    }

    /// `close` in `effects/q3.ts`.
    pub fn close(&mut self) {
        self.closed = true;
        self.reset_round();
    }
}

impl EffectImportsHost for Q3ApplicationEffects {
    fn random_integer(&mut self) -> i32 {
        self.next_rand()
    }

    fn start_sound(&mut self, origin: [f64; 3], _entity: i32, channel: i32, sound: i32) {
        let _ = self.start_sound(
            sound,
            Vec3 {
                x: origin[0] as f32,
                y: origin[1] as f32,
                z: origin[2] as f32,
            },
            channel,
            1.0,
            None,
        );
    }
}
