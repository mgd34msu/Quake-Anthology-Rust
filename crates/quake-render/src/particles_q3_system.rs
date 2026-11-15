// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 particle pools (`render/scene/particles/q3-system.ts`).
//! Copyright (C) 1999-2005 Id Software, Inc. GPL-2.0-or-later.
//!
//! Port of `ParticleSystem` from `cg_marks.c` and `cg_particles.c`:
//! the slot pool (`allocate`/`release`), the emitters
//! (`explosion`, `snow`, `smoke`, ...), and `addParticles` stepping
//! with `addToScene` quad emission. Host integration (shader
//! registration, prediction trace, config strings, random source)
//! is carried on the [`ParticleHost`] trait seam; animation shader
//! frames load through a register closure like
//! `ParticleResources.registerShader`.

use quake_contracts::math::{AngleVectors, Vec2, Vec3, Vec4};
use quake_core::common_parse::{CommonError, CommonErrorCode, Tokenizer};
use quake_core::game_numeric::{game_atof, game_atoi};
use quake_core::math::{length3, qvm_angle_vectors, sub3, vector_to_angles, vec3};
use quake_core::numeric::qvm_float_to_int;

const ENTITYNUM_WORLD: i32 = 1022;
pub const MAX_PARTICLES: usize = 1024;

/// `ParticleType` in `render/scene/particles/q3-system.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParticleType {
    None,
    Weather,
    Flat,
    Smoke,
    Rotate,
    WeatherTurbulent,
    Animated,
    Bat,
    Bleed,
    FlatScaleUp,
    FlatScaleUpFade,
    WeatherFlurry,
    SmokeImpact,
    Bubble,
    BubbleTurbulent,
    Sprite,
}

/// `ParticleColor` in `render/scene/particles/q3-system.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParticleColor {
    White = 0,
    Blood = 2,
    EmissiveFade = 3,
    Grey75 = 4,
}

/// `ParticleShader` in `render/scene/particles/q3-types.ts`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParticleShader {
    pub name: String,
}

/// `RefPolyVertex` in `render/scene/particles/q3-types.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RefPolyVertex {
    pub position: Vec3,
    pub tex_coord: Vec2,
    pub color: Vec4,
}

/// `RefPoly` in `render/scene/particles/q3-types.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct RefPoly {
    pub shader: Option<ParticleShader>,
    pub vertices: Vec<RefPolyVertex>,
}

/// `ParticleTrace` in `render/scene/particles/q3-types.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TraceSolidity {
    Clear,
    StartSolid,
    AllSolid,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ParticleTrace {
    pub end: Vec3,
    pub entity_num: i32,
    pub solidity: TraceSolidity,
    pub fraction: f32,
}

/// `ParticleClientState` in `render/scene/particles/q3-types.ts`
/// (`viewAxis` is the cgame `[forward, right, up]` array).
#[derive(Clone, Debug, PartialEq)]
pub struct ParticleClientState {
    pub time: f32,
    pub view_axis: AngleVectors,
    pub snap_player_origin: Option<Vec3>,
}

/// `ParticleClientEntity` in `render/scene/particles/q3-types.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct ParticleEntityState {
    pub origin: Vec3,
    pub origin2: Vec3,
    pub angles: Vec3,
    pub angles2: Vec3,
    pub time: i32,
    pub time2: i32,
    pub frame: i32,
}

/// `HardwareType` (`hardwareType`) in `ParticleHost`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HardwareType {
    Generic,
    RagePro,
}

/// `ParticleHost` in `render/scene/particles/q3-system.ts`: the
/// animation frames are supplied at construction (see
/// [`RegisteredAnimations`]); the random source, prediction trace,
/// config strings, and console print live here. `GameRandom`
/// (`quake_core::game_numeric`) satisfies the random facet directly.
pub trait ParticleHost {
    fn rand(&mut self) -> i32;
    fn random(&mut self) -> f64;
    fn crandom(&mut self) -> f64;
    fn hardware_type(&self) -> HardwareType;
    fn config_string(&self, index: i32) -> String;
    fn print(&mut self, message: &str);
    fn trace(&self, start: Vec3, end: Vec3, pass_entity: i32, contents: i32) -> ParticleTrace;
}

/// `ParticleMedia` in `render/scene/particles/q3-system.ts`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ParticleMedia {
    pub tracer_shader: Option<ParticleShader>,
    pub smoke_puff_shader: Option<ParticleShader>,
    pub water_bubble_shader: Option<ParticleShader>,
}

/// `ParticleAnimations` frame sets before registration.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ParticleAnimationFrames {
    pub explode1: Vec<Option<ParticleShader>>,
    pub blacksmokeanim: Vec<Option<ParticleShader>>,
    pub twiltb2: Vec<Option<ParticleShader>>,
    pub expblue: Vec<Option<ParticleShader>>,
    pub blacksmokeanimb: Vec<Option<ParticleShader>>,
    pub blood: Vec<Option<ParticleShader>>,
}

/// `ParticleExplosionRequest` in `render/scene/particles/q3-system.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct ParticleExplosionRequest {
    pub animation: String,
    pub origin: Vec3,
    pub velocity: Vec3,
    pub duration: i32,
    pub size_start: i32,
    pub size_end: i32,
}

/// `ParticleSource` in `render/scene/particles/q3-system.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParticleSource {
    Marks,
    Particles,
}

const ANIMATION_NAMES: [&str; 6] = [
    "explode1",
    "blacksmokeanim",
    "twiltb2",
    "expblue",
    "blacksmokeanimb",
    "blood",
];

fn animation_count(name: &str) -> usize {
    match name {
        "explode1" => 23,
        "blacksmokeanim" => 25,
        "twiltb2" => 45,
        "expblue" => 25,
        "blacksmokeanimb" => 23,
        "blood" => 5,
        _ => 0,
    }
}

fn animation_aspect(name: &str) -> f32 {
    if name == "explode1" {
        1.405f32
    } else {
        1.0
    }
}

fn frames_for<'a>(frames: &'a ParticleAnimationFrames, name: &str) -> &'a [Option<ParticleShader>] {
    match name {
        "explode1" => &frames.explode1,
        "blacksmokeanim" => &frames.blacksmokeanim,
        "twiltb2" => &frames.twiltb2,
        "expblue" => &frames.expblue,
        "blacksmokeanimb" => &frames.blacksmokeanimb,
        "blood" => &frames.blood,
        _ => &[],
    }
}

/// `loadParticleAnimations` in `render/scene/particles/q3-system.ts`.
/// `register` is `ParticleResources.registerShader`.
pub fn load_particle_animations(
    register: &mut dyn FnMut(&str) -> Option<ParticleShader>,
    source: ParticleSource,
) -> ParticleAnimationFrames {
    let mut load = |name: &str| -> Vec<Option<ParticleShader>> {
        let mut frames = Vec::with_capacity(animation_count(name));
        frames.push(register(&format!("{name}1")));
        for frame in 2..=animation_count(name) {
            frames.push(register(&format!("{name}{frame}")));
        }
        frames
    };
    let mut frames = ParticleAnimationFrames::default();
    frames.explode1 = load("explode1");
    if source == ParticleSource::Particles {
        frames.blacksmokeanim = load("blacksmokeanim");
        frames.twiltb2 = load("twiltb2");
        frames.expblue = load("expblue");
        frames.blacksmokeanimb = load("blacksmokeanimb");
        frames.blood = load("blood");
    }
    frames
}

fn fadd(a: f32, b: f32) -> f32 {
    a + b
}

fn fsub(a: f32, b: f32) -> f32 {
    a - b
}

fn fmul(a: f32, b: f32) -> f32 {
    a * b
}

fn fdiv(a: f32, b: f32) -> f32 {
    a / b
}

const ZERO_VEC: Vec3 = Vec3 { x: 0.0, y: 0.0, z: 0.0 };

fn ma(origin: Vec3, scale: f32, direction: Vec3) -> Vec3 {
    vec3(
        fadd(origin.x, fmul(scale, direction.x)),
        fadd(origin.y, fmul(scale, direction.y)),
        fadd(origin.z, fmul(scale, direction.z)),
    )
}

fn integer(value: f64, label: &str) -> Result<i32, String> {
    if value.fract() != 0.0 || value < -2147483648.0 || value > 2147483647.0 {
        return Err(format!("RangeError: {label} must be int32"));
    }
    Ok(value as i32)
}

#[derive(Clone, Debug, PartialEq)]
struct Particle {
    next: i32,
    time: f32,
    end_time: f32,
    origin: Vec3,
    velocity: Vec3,
    acceleration: Vec3,
    color: ParticleColor,
    color_velocity: f32,
    alpha: f32,
    alpha_velocity: f32,
    kind: ParticleType,
    shader: Option<ParticleShader>,
    height: f32,
    width: f32,
    end_height: f32,
    end_width: f32,
    start: f32,
    end: f32,
    start_fade: f32,
    rotate: bool,
    snum: i32,
    link: bool,
    shader_animation: i32,
    roll: i32,
    accumulated_roll: i32,
}

fn zero_particle(next: i32) -> Particle {
    Particle {
        next,
        time: 0.0,
        end_time: 0.0,
        origin: ZERO_VEC,
        velocity: ZERO_VEC,
        acceleration: ZERO_VEC,
        color: ParticleColor::White,
        color_velocity: 0.0,
        alpha: 0.0,
        alpha_velocity: 0.0,
        kind: ParticleType::None,
        shader: None,
        height: 0.0,
        width: 0.0,
        end_height: 0.0,
        end_width: 0.0,
        start: 0.0,
        end: 0.0,
        start_fade: 0.0,
        rotate: false,
        snum: 0,
        link: false,
        shader_animation: 0,
        roll: 0,
        accumulated_roll: 0,
    }
}

#[derive(Clone, Debug, PartialEq)]
struct RegisteredAnimation {
    name: String,
    count: usize,
    aspect_ratio: f32,
    frames: Vec<Option<ParticleShader>>,
}

fn registered_animation(
    name: &str,
    frames: Vec<Option<ParticleShader>>,
    aspect_ratio: f32,
) -> Result<RegisteredAnimation, String> {
    let count = animation_count(name);
    if frames.len() != count {
        return Err(format!(
            "RangeError: {name} requires its {count} registered source frames"
        ));
    }
    Ok(RegisteredAnimation {
        name: name.to_string(),
        count,
        aspect_ratio,
        frames,
    })
}

/// Validated animation set backing `ParticleSystem`.
#[derive(Clone, Debug, PartialEq)]
pub struct RegisteredAnimations {
    animations: Vec<RegisteredAnimation>,
}

impl RegisteredAnimations {
    pub fn marks(
        frames: &ParticleAnimationFrames,
    ) -> Result<RegisteredAnimations, String> {
        Ok(RegisteredAnimations {
            animations: vec![registered_animation(
                "explode1",
                frames.explode1.clone(),
                1.0,
            )?],
        })
    }

    pub fn particles(
        frames: &ParticleAnimationFrames,
    ) -> Result<RegisteredAnimations, String> {
        let mut animations = Vec::with_capacity(ANIMATION_NAMES.len());
        for name in ANIMATION_NAMES {
            animations.push(registered_animation(
                name,
                frames_for(frames, name).to_vec(),
                animation_aspect(name),
            )?);
        }
        Ok(RegisteredAnimations { animations })
    }
}

/// `ParticleSystem` in `render/scene/particles/q3-system.ts`.
pub struct ParticleSystem {
    state: ParticleClientState,
    media: ParticleMedia,
    animations: Vec<RegisteredAnimation>,
    particles: Vec<Particle>,
    active: i32,
    free: i32,
    count: usize,
    old_time: f32,
    view_roll: f32,
    view_axes: AngleVectors,
    rotated_axes: AngleVectors,
    capacity: usize,
    explosion_alpha: f32,
}

impl ParticleSystem {
    pub fn new_marks(
        state: ParticleClientState,
        frames: &ParticleAnimationFrames,
        media: ParticleMedia,
    ) -> Result<ParticleSystem, String> {
        Self::new(state, RegisteredAnimations::marks(frames)?, MAX_PARTICLES, 0.5, media)
    }

    pub fn new_particles(
        state: ParticleClientState,
        frames: &ParticleAnimationFrames,
        media: ParticleMedia,
    ) -> Result<ParticleSystem, String> {
        Self::new(state, RegisteredAnimations::particles(frames)?, 8192, 1.0, media)
    }

    fn new(
        state: ParticleClientState,
        animations: RegisteredAnimations,
        capacity: usize,
        explosion_alpha: f32,
        media: ParticleMedia,
    ) -> Result<ParticleSystem, String> {
        let old_time = state.time;
        let mut system = ParticleSystem {
            view_axes: state.view_axis,
            rotated_axes: state.view_axis,
            state,
            media,
            animations: animations.animations,
            particles: Vec::new(),
            active: -1,
            free: 0,
            count: 0,
            old_time,
            view_roll: 0.0,
            capacity,
            explosion_alpha,
        };
        system.reset_pool();
        Ok(system)
    }

    pub fn active_count(&self) -> usize {
        self.count
    }

    pub fn set_time(&mut self, time: f32) {
        self.state.time = time;
    }

    pub fn set_view_axis(&mut self, view_axis: AngleVectors) {
        self.state.view_axis = view_axis;
    }

    pub fn set_snap_player_origin(&mut self, origin: Option<Vec3>) {
        self.state.snap_player_origin = origin;
    }

    fn reset_pool(&mut self) {
        self.particles.clear();
        for index in 0..self.capacity {
            let next = if index + 1 == self.capacity {
                -1
            } else {
                index as i32 + 1
            };
            self.particles.push(zero_particle(next));
        }
        self.active = -1;
        self.free = 0;
        self.count = 0;
        self.old_time = self.state.time;
    }

    pub fn reset_round(&mut self) {
        self.reset_pool();
    }

    /// `clear` in `render/scene/particles/q3-system.ts`: reset the
    /// pool, then re-register every animation frame.
    pub fn clear(&mut self, register: &mut dyn FnMut(&str) -> Option<ParticleShader>) {
        self.reset_pool();
        for animation in self.animations.iter_mut() {
            for frame in 0..animation.count {
                let name = animation.name.clone();
                animation.frames[frame] = register(&format!("{name}{}", frame + 1));
            }
        }
    }

    fn at(&self, index: i32) -> Result<&Particle, String> {
        self.particles
            .get(index as usize)
            .filter(|_| index >= 0)
            .ok_or_else(|| format!("RangeError: invalid particle slot {index}"))
    }

    fn at_mut(&mut self, index: i32) -> Result<&mut Particle, String> {
        self.particles
            .get_mut(index as usize)
            .filter(|_| index >= 0)
            .ok_or_else(|| format!("RangeError: invalid particle slot {index}"))
    }

    fn allocate(&mut self) -> Option<i32> {
        if self.free == -1 {
            return None;
        }
        let index = self.free;
        let next = self.at(index).ok()?.next;
        let active = self.active;
        let time = self.state.time;
        self.free = next;
        self.at_mut(index).expect("slot").next = active;
        self.active = index;
        self.count += 1;
        self.at_mut(index).expect("slot").time = time;
        Some(index)
    }

    fn release(&mut self, index: i32) {
        let free = self.free;
        {
            let particle = self.at_mut(index).expect("slot");
            particle.next = free;
            particle.kind = ParticleType::None;
            particle.color = ParticleColor::White;
            particle.alpha = 0.0;
        }
        self.free = index;
        self.count -= 1;
    }

    fn warn_shader(&self, host: &mut dyn ParticleHost, shader: &Option<ParticleShader>, name: &str) {
        if shader.is_none() {
            host.print(&format!("{name} pshader == ZERO!\n"));
        }
    }

    fn after(&self, duration: i64) -> f32 {
        ((self.state.time as f64 + duration as f64) as i32) as f32
    }

    /// `explosion` in `render/scene/particles/q3-system.ts`. Unknown
    /// animations throw `CommonError("drop", ...)` in TS.
    pub fn explosion(
        &mut self,
        host: &mut dyn ParticleHost,
        request: &ParticleExplosionRequest,
    ) -> Result<(), CommonError> {
        let animation_index = self
            .animations
            .iter()
            .position(|animation| animation.name == request.animation.to_lowercase());
        let Some(animation_index) = animation_index else {
            return Err(CommonError::new(
                CommonErrorCode::Drop,
                &format!(
                    "CG_ParticleExplosion: unknown animation string: {}\n",
                    request.animation
                ),
            ));
        };
        let mut duration = request.duration;
        if duration < 0 {
            duration = duration.abs();
        }
        let aspect = self.animations[animation_index].aspect_ratio;
        let explosion_alpha = self.explosion_alpha;
        let end_time = self.after(duration as i64);
        let Some(index) = self.allocate() else {
            return Ok(());
        };
        {
            let p = self.at_mut(index).expect("slot");
            p.alpha = explosion_alpha;
            p.alpha_velocity = 0.0;
            if request.duration < 0 {
                p.roll = 0;
            } else {
                p.roll = qvm_float_to_int(fmul(host.crandom() as f32, 179.0) as f64);
            }
            p.shader_animation = animation_index as i32;
            p.width = request.size_start as f32;
            p.height = fmul(request.size_start as f32, aspect);
            p.end_height = request.size_end as f32;
            p.end_width = fmul(request.size_end as f32, aspect);
            p.end_time = end_time;
            p.kind = ParticleType::Animated;
            p.origin = request.origin;
            p.velocity = request.velocity;
            p.acceleration = ZERO_VEC;
        }
        Ok(())
    }

    pub fn snow_flurry(
        &mut self,
        host: &mut dyn ParticleHost,
        shader: Option<ParticleShader>,
        entity: &ParticleEntityState,
    ) -> Result<(), String> {
        self.warn_shader(host, &shader, "CG_ParticleSnowFlurry");
        let end_time = self.after(entity.time as i64);
        let start_fade = self.after(entity.time2 as i64);
        let Some(index) = self.allocate() else {
            return Ok(());
        };
        let source = entity;
        let p = self.at_mut(index).map_err(|e| e)?;
        p.color = ParticleColor::White;
        p.alpha = 0.9;
        p.alpha_velocity = 0.0;
        p.start = source.origin2.x;
        p.end = source.origin2.y;
        p.end_time = end_time;
        p.start_fade = start_fade;
        p.shader = shader;
        if host.rand() % 100 > 90 {
            p.height = 32.0;
            p.width = 32.0;
            p.alpha = 0.1;
        } else {
            p.height = 1.0;
            p.width = 1.0;
        }
        p.kind = ParticleType::WeatherFlurry;
        p.origin = source.origin;
        p.velocity = vec3(
            fadd(fmul(source.angles.x, 32.0), fmul(host.crandom() as f32, 16.0)),
            fadd(fmul(source.angles.y, 32.0), fmul(host.crandom() as f32, 16.0)),
            fadd(-10.0, source.angles.z),
        );
        p.acceleration = vec3(
            fmul(host.crandom() as f32, 16.0),
            fmul(host.crandom() as f32, 16.0),
            0.0,
        );
        Ok(())
    }

    pub fn snow(
        &mut self,
        host: &mut dyn ParticleHost,
        shader: Option<ParticleShader>,
        origin: Vec3,
        end: Vec3,
        turbulent: bool,
        range: f32,
        snum: i32,
    ) -> Result<(), String> {
        if !(origin.z > end.z) {
            return Err("RangeError: snow start must exceed end to keep the source wrap loop finite".to_string());
        }
        self.warn_shader(host, &shader, "CG_ParticleSnow");
        let Some(index) = self.allocate() else {
            return Ok(());
        };
        let p = self.at_mut(index).map_err(|e| e)?;
        p.color = ParticleColor::White;
        p.alpha = 0.4;
        p.alpha_velocity = 0.0;
        p.start = origin.z;
        p.end = end.z;
        p.shader = shader;
        p.height = 1.0;
        p.width = 1.0;
        p.kind = if turbulent {
            ParticleType::WeatherTurbulent
        } else {
            ParticleType::Weather
        };
        let span = fsub(p.start, p.end);
        p.origin = vec3(
            fadd(origin.x, fmul(host.crandom() as f32, range)),
            fadd(origin.y, fmul(host.crandom() as f32, range)),
            fadd(origin.z, fmul(host.crandom() as f32, span)),
        );
        p.velocity = vec3(
            if turbulent { fmul(host.crandom() as f32, 16.0) } else { 0.0 },
            if turbulent { fmul(host.crandom() as f32, 16.0) } else { 0.0 },
            if turbulent { fmul(-50.0, 1.3) } else { -50.0 },
        );
        p.acceleration = ZERO_VEC;
        p.snum = snum;
        p.link = true;
        Ok(())
    }

    pub fn bubble(
        &mut self,
        host: &mut dyn ParticleHost,
        shader: Option<ParticleShader>,
        origin: Vec3,
        end: Vec3,
        turbulent: bool,
        range: f32,
        snum: i32,
    ) -> Result<(), String> {
        self.warn_shader(host, &shader, "CG_ParticleSnow");
        let Some(index) = self.allocate() else {
            return Ok(());
        };
        let p = self.at_mut(index).map_err(|e| e)?;
        p.color = ParticleColor::White;
        p.alpha = 0.4;
        p.alpha_velocity = 0.0;
        p.start = origin.z;
        p.end = end.z;
        p.shader = shader;
        let size = fadd(1.0, fmul(host.crandom() as f32, 0.5));
        p.height = size;
        p.width = size;
        let mut velocity_z = fadd(50.0, fmul(host.crandom() as f32, 10.0));
        if turbulent {
            velocity_z = fmul(50.0, 1.3);
        }
        p.kind = if turbulent {
            ParticleType::BubbleTurbulent
        } else {
            ParticleType::Bubble
        };
        let span = fsub(p.start, p.end);
        p.origin = vec3(
            fadd(origin.x, fmul(host.crandom() as f32, range)),
            fadd(origin.y, fmul(host.crandom() as f32, range)),
            fadd(origin.z, fmul(host.crandom() as f32, span)),
        );
        p.velocity = vec3(
            if turbulent { fmul(host.crandom() as f32, 4.0) } else { 0.0 },
            if turbulent { fmul(host.crandom() as f32, 4.0) } else { 0.0 },
            velocity_z,
        );
        p.acceleration = ZERO_VEC;
        p.snum = snum;
        p.link = true;
        Ok(())
    }

    pub fn smoke(
        &mut self,
        host: &mut dyn ParticleHost,
        shader: Option<ParticleShader>,
        entity: &ParticleEntityState,
    ) -> Result<(), String> {
        if shader.is_none() {
            host.print("CG_ParticleSmoke == ZERO!\n");
        }
        let end_time = self.after(entity.time as i64);
        let start_fade = self.after(entity.time2 as i64);
        let Some(index) = self.allocate() else {
            return Ok(());
        };
        let source = entity;
        let p = self.at_mut(index).map_err(|e| e)?;
        p.end_time = end_time;
        p.start_fade = start_fade;
        p.color = ParticleColor::White;
        p.alpha = 1.0;
        p.alpha_velocity = 0.0;
        p.start = source.origin.z;
        p.end = source.origin2.z;
        p.shader = shader;
        p.rotate = false;
        p.height = 8.0;
        p.width = 8.0;
        p.end_height = 32.0;
        p.end_width = 32.0;
        p.kind = ParticleType::Smoke;
        p.origin = source.origin;
        p.velocity = vec3(0.0, 0.0, if source.frame == 1 { -5.0 } else { 5.0 });
        p.acceleration = ZERO_VEC;
        p.roll = qvm_float_to_int(fadd(8.0, fmul(host.crandom() as f32, 4.0)) as f64);
        Ok(())
    }

    pub fn bullet_debris(
        &mut self,
        _host: &mut dyn ParticleHost,
        origin: Vec3,
        velocity: Vec3,
        duration: i32,
    ) -> Result<(), String> {
        let end_time = self.after(duration as i64);
        let start_fade = self.after((duration / 2) as i64);
        let tracer = self.media.tracer_shader.clone();
        let Some(index) = self.allocate() else {
            return Ok(());
        };
        let p = self.at_mut(index).map_err(|e| e)?;
        p.end_time = end_time;
        p.start_fade = start_fade;
        p.color = ParticleColor::EmissiveFade;
        p.alpha = 1.0;
        p.alpha_velocity = 0.0;
        p.height = 0.5;
        p.width = 0.5;
        p.end_height = 0.5;
        p.end_width = 0.5;
        p.shader = tracer;
        p.kind = ParticleType::Smoke;
        p.origin = origin;
        p.velocity = vec3(velocity.x, velocity.y, fadd(velocity.z, -20.0));
        p.acceleration = vec3(0.0, 0.0, -60.0);
        Ok(())
    }

    /// `CG_AddParticleShrapnel` is an intentional empty function in
    /// the pinned source.
    pub fn add_particle_shrapnel(&mut self) {}

    pub fn new_particle_area(
        &mut self,
        host: &mut dyn ParticleHost,
        index: i32,
    ) -> Result<bool, String> {
        let text = host.config_string(index);
        if text.is_empty() {
            return Ok(false);
        }
        let mut tokens = Tokenizer::named(&text, &format!("particle configstring {index}"));
        let token = |tokens: &mut Tokenizer| -> Result<String, String> {
            match tokens.next_token(true) {
                Ok(Some(token)) => Ok(token.value),
                Ok(None) => Ok(String::new()),
                Err(error) => Err(format!("{error:?}")),
            }
        };
        let particle_type = game_atoi(&token(&mut tokens)?);
        let range = if particle_type == 0 {
            256.0
        } else if particle_type == 1 {
            128.0
        } else if particle_type == 2 || particle_type == 7 {
            64.0
        } else if particle_type == 3 || particle_type == 6 {
            32.0
        } else if particle_type == 4 {
            8.0
        } else if particle_type == 5 {
            16.0
        } else {
            0.0
        };
        let origin = vec3(
            game_atof(&token(&mut tokens)?) as f32,
            game_atof(&token(&mut tokens)?) as f32,
            game_atof(&token(&mut tokens)?) as f32,
        );
        let end = vec3(
            game_atof(&token(&mut tokens)?) as f32,
            game_atof(&token(&mut tokens)?) as f32,
            game_atof(&token(&mut tokens)?) as f32,
        );
        let count = game_atoi(&token(&mut tokens)?);
        let turbulent = game_atoi(&token(&mut tokens)?) != 0;
        let snum = game_atoi(&token(&mut tokens)?);
        let bubble_shader = self.media.water_bubble_shader.clone();
        for _ in 0..count {
            if particle_type >= 4 {
                self.bubble(host, bubble_shader.clone(), origin, end, turbulent, range, snum)?;
            } else {
                self.snow(host, bubble_shader.clone(), origin, end, turbulent, range, snum)?;
            }
        }
        Ok(true)
    }

    pub fn snow_link(&mut self, entity: &ParticleEntityState, enabled: bool) -> Result<(), String> {
        let mut index = self.active;
        while index != -1 {
            let next = self.at(index)?.next;
            {
                let p = self.at_mut(index).map_err(|e| e)?;
                if (p.kind == ParticleType::Weather || p.kind == ParticleType::WeatherTurbulent)
                    && p.snum == entity.frame
                {
                    p.link = enabled;
                }
            }
            index = next;
        }
        Ok(())
    }

    pub fn impact_smoke_puff(
        &mut self,
        host: &mut dyn ParticleHost,
        shader: Option<ParticleShader>,
        origin: Vec3,
    ) -> Result<(), String> {
        self.warn_shader(host, &shader, "CG_ParticleImpactSmokePuff");
        let end_time = self.after(500);
        let start_fade = self.after(100);
        let Some(index) = self.allocate() else {
            return Ok(());
        };
        let p = self.at_mut(index).map_err(|e| e)?;
        p.alpha = 0.25;
        p.alpha_velocity = 0.0;
        p.roll = qvm_float_to_int(fmul(host.crandom() as f32, 179.0) as f64);
        p.shader = shader;
        p.end_time = end_time;
        p.start_fade = start_fade;
        p.width = (host.rand() % 4) as f32 + 8.0;
        p.height = (host.rand() % 4) as f32 + 8.0;
        p.end_height = fmul(p.height, 2.0);
        p.end_width = fmul(p.width, 2.0);
        p.kind = ParticleType::SmokeImpact;
        p.origin = origin;
        p.velocity = vec3(0.0, 0.0, 20.0);
        p.acceleration = vec3(0.0, 0.0, 20.0);
        p.rotate = true;
        Ok(())
    }

    pub fn bleed(
        &mut self,
        host: &mut dyn ParticleHost,
        shader: Option<ParticleShader>,
        start: Vec3,
        flesh_entity_num: i32,
        duration: i32,
    ) -> Result<(), String> {
        self.warn_shader(host, &shader, "CG_Particle_Bleed");
        let end_time = self.after(duration as i64);
        let start_fade = self.after(if flesh_entity_num != 0 { 0 } else { 100 });
        let Some(index) = self.allocate() else {
            return Ok(());
        };
        let p = self.at_mut(index).map_err(|e| e)?;
        p.alpha = 0.75;
        p.alpha_velocity = 0.0;
        p.shader = shader;
        p.end_time = end_time;
        p.start_fade = start_fade;
        p.width = 4.0;
        p.height = 4.0;
        p.end_height = 4.0 + (host.rand() % 3) as f32;
        p.end_width = p.end_height;
        p.kind = ParticleType::Smoke;
        p.origin = start;
        p.velocity = vec3(0.0, 0.0, -20.0);
        p.acceleration = ZERO_VEC;
        p.rotate = false;
        p.roll = host.rand() % 179;
        p.color = ParticleColor::Blood;
        Ok(())
    }

    pub fn oil_particle(
        &mut self,
        host: &mut dyn ParticleHost,
        shader: Option<ParticleShader>,
        entity: &ParticleEntityState,
    ) -> Result<(), String> {
        let source = entity;
        let time = self.state.time;
        let denom = (time as f64 + source.time as f64) as f32;
        let ratio = fsub(1.0, fdiv(time, denom));
        if shader.is_none() {
            host.print("CG_Particle_OilParticle == ZERO!\n");
        }
        let end_time = fadd(time, 1500.0);
        let Some(index) = self.allocate() else {
            return Ok(());
        };
        let p = self.at_mut(index).map_err(|e| e)?;
        p.alpha = 0.75;
        p.alpha_velocity = 0.0;
        p.shader = shader;
        p.end_time = end_time;
        p.start_fade = p.end_time;
        p.width = 1.0;
        p.end_width = 1.0;
        p.height = 3.0;
        p.end_height = 3.0;
        p.kind = ParticleType::Smoke;
        p.origin = source.origin;
        p.velocity = vec3(
            fmul(source.origin2.x, fmul(16.0, ratio)),
            fmul(source.origin2.y, fmul(16.0, ratio)),
            source.origin2.z,
        );
        p.snum = 1;
        p.acceleration = vec3(0.0, 0.0, -20.0);
        p.rotate = false;
        p.roll = host.rand() % 179;
        Ok(())
    }

    pub fn oil_slick(
        &mut self,
        host: &mut dyn ParticleHost,
        shader: Option<ParticleShader>,
        entity: &ParticleEntityState,
    ) -> Result<(), String> {
        if shader.is_none() {
            host.print("CG_Particle_OilSlick == ZERO!\n");
        }
        let time = self.state.time;
        let end_time = if entity.angles2.z != 0.0 {
            fadd(time, entity.angles2.z)
        } else {
            self.after(60000)
        };
        let Some(index) = self.allocate() else {
            return Ok(());
        };
        let source = entity;
        let p = self.at_mut(index).map_err(|e| e)?;
        p.end_time = end_time;
        p.start_fade = p.end_time;
        p.alpha = 0.75;
        p.alpha_velocity = 0.0;
        p.shader = shader;
        let sizes = source.angles2.x != 0.0 || source.angles2.y != 0.0;
        let size = if sizes { source.angles2.x } else { 8.0 };
        p.width = size;
        p.height = size;
        let end_size = if sizes { source.angles2.y } else { 16.0 };
        p.end_height = end_size;
        p.end_width = end_size;
        p.kind = ParticleType::FlatScaleUp;
        p.snum = 1;
        p.origin = vec3(
            source.origin.x,
            source.origin.y,
            fadd(source.origin.z, fadd(0.55, fmul(host.crandom() as f32, 0.5))),
        );
        p.velocity = ZERO_VEC;
        p.acceleration = ZERO_VEC;
        p.rotate = false;
        p.roll = host.rand() % 179;
        Ok(())
    }

    pub fn oil_slick_remove(&mut self) -> Result<(), String> {
        let end_time = self.after(100);
        let mut index = self.active;
        while index != -1 {
            let next = self.at(index)?.next;
            {
                let p = self.at_mut(index).map_err(|e| e)?;
                if p.kind == ParticleType::FlatScaleUp && p.snum == 1 {
                    p.end_time = end_time;
                    p.start_fade = p.end_time;
                    p.kind = ParticleType::FlatScaleUpFade;
                }
            }
            index = next;
        }
        Ok(())
    }

    pub fn valid_blood_pool(&self, host: &dyn ParticleHost, start: Vec3) -> bool {
        let axes = qvm_angle_vectors(vector_to_angles(vec3(0.0, 0.0, 1.0)));
        let center = ma(start, 0.5, vec3(0.0, 0.0, 1.0));
        for x in [-8.0f32, 8.0] {
            for y in [-8.0f32, 8.0] {
                let point = ma(ma(center, x, axes.right), y, axes.up);
                let end = ma(point, -1.0, vec3(0.0, 0.0, 1.0));
                let trace = host.trace(point, end, -1, 1);
                if trace.entity_num < ENTITYNUM_WORLD
                    || trace.solidity != TraceSolidity::Clear
                    || trace.fraction >= 1.0
                {
                    return false;
                }
            }
        }
        true
    }

    pub fn blood_pool(
        &mut self,
        host: &mut dyn ParticleHost,
        shader: Option<ParticleShader>,
        trace_end: Vec3,
    ) -> Result<(), String> {
        self.warn_shader(host, &shader, "CG_BloodPool");
        if self.free == -1 || !self.valid_blood_pool(host, trace_end) {
            return Ok(());
        }
        let size = fadd(0.4, fmul(host.random() as f32, 0.6));
        let end_time = self.after(3000);
        let Some(index) = self.allocate() else {
            return Ok(());
        };
        let p = self.at_mut(index).map_err(|e| e)?;
        p.end_time = end_time;
        p.start_fade = p.end_time;
        p.alpha = 0.75;
        p.alpha_velocity = 0.0;
        p.shader = shader;
        p.width = fmul(8.0, size);
        p.height = p.width;
        p.end_height = fmul(16.0, size);
        p.end_width = p.end_height;
        p.kind = ParticleType::FlatScaleUp;
        p.origin = trace_end;
        p.velocity = ZERO_VEC;
        p.acceleration = ZERO_VEC;
        p.rotate = false;
        p.roll = host.rand() % 179;
        p.color = ParticleColor::Blood;
        Ok(())
    }

    pub fn blood_cloud(
        &mut self,
        host: &mut dyn ParticleHost,
        origin: Vec3,
        direction: Vec3,
    ) -> Result<(), String> {
        let count = fdiv(length3(direction), 32.0).max(1.0);
        let iterations = count.ceil().max(1.0) as usize;
        let time = self.state.time;
        let smoke_puff = self.media.smoke_puff_shader.clone();
        for _ in 0..iterations {
            let Some(index) = self.allocate() else {
                return Ok(());
            };
            let p = self.at_mut(index).map_err(|e| e)?;
            p.alpha = 0.75;
            p.alpha_velocity = 0.0;
            p.shader = smoke_puff.clone();
            p.end_time = fadd(
                ((time as f64 + 350.0) as i32) as f32,
                fmul(host.crandom() as f32, 100.0),
            );
            p.start_fade = time;
            p.width = 32.0;
            p.height = 32.0;
            p.end_height = 32.0;
            p.end_width = 32.0;
            p.kind = ParticleType::Smoke;
            p.origin = origin;
            p.velocity = vec3(0.0, 0.0, -1.0);
            p.acceleration = ZERO_VEC;
            p.rotate = false;
            p.roll = host.rand() % 179;
            p.color = ParticleColor::Blood;
        }
        Ok(())
    }

    pub fn sparks(
        &mut self,
        host: &mut dyn ParticleHost,
        origin: Vec3,
        velocity: Vec3,
        duration: i32,
        x: f32,
        y: f32,
        speed: f32,
    ) -> Result<(), String> {
        let end_time = self.after(duration as i64);
        let start_fade = self.after((duration / 2) as i64);
        let tracer = self.media.tracer_shader.clone();
        let Some(index) = self.allocate() else {
            return Ok(());
        };
        let p = self.at_mut(index).map_err(|e| e)?;
        p.end_time = end_time;
        p.start_fade = start_fade;
        p.color = ParticleColor::EmissiveFade;
        p.alpha = 0.4;
        p.alpha_velocity = 0.0;
        p.height = 0.5;
        p.width = 0.5;
        p.end_height = 0.5;
        p.end_width = 0.5;
        p.shader = tracer;
        p.kind = ParticleType::Smoke;
        p.origin = vec3(
            fadd(origin.x, fmul(host.crandom() as f32, x)),
            fadd(origin.y, fmul(host.crandom() as f32, y)),
            origin.z,
        );
        p.velocity = vec3(
            fadd(velocity.x, fmul(host.crandom() as f32, 4.0)),
            fadd(velocity.y, fmul(host.crandom() as f32, 4.0)),
            fadd(velocity.z, fmul(fadd(20.0, fmul(host.crandom() as f32, 10.0)), speed)),
        );
        p.acceleration = vec3(
            fmul(host.crandom() as f32, 4.0),
            fmul(host.crandom() as f32, 4.0),
            0.0,
        );
        Ok(())
    }

    pub fn dust(
        &mut self,
        host: &mut dyn ParticleHost,
        origin: Vec3,
        direction: Vec3,
    ) -> Result<Vec3, String> {
        let negated = vec3(-direction.x, -direction.y, -direction.z);
        let length = length3(negated);
        let forward = qvm_angle_vectors(vector_to_angles(negated)).forward;
        let count = fdiv(length, 32.0).max(1.0);
        let iterations = count.ceil().max(1.0) as usize;
        let mut point = origin;
        let time = self.state.time;
        let smoke_puff = self.media.smoke_puff_shader.clone();
        for _ in 0..iterations {
            point = ma(point, 32.0, forward);
            let Some(index) = self.allocate() else {
                break;
            };
            let p = self.at_mut(index).map_err(|e| e)?;
            p.alpha = 0.75;
            p.alpha_velocity = 0.0;
            p.shader = smoke_puff.clone();
            p.end_time = fadd(
                ((time as f64 + if length != 0.0 { 4500.0 } else { 750.0 }) as i32) as f32,
                fmul(host.crandom() as f32, if length != 0.0 { 3500.0 } else { 500.0 }),
            );
            p.start_fade = time;
            let size = if length != 0.0 { 32.0 } else { fmul(32.0, 0.2) };
            p.width = size;
            p.height = size;
            let end_size = if length != 0.0 { 96.0 } else { 16.0 };
            p.end_height = end_size;
            p.end_width = end_size;
            p.kind = ParticleType::Smoke;
            p.origin = point;
            p.velocity = vec3(
                fmul(host.crandom() as f32, 6.0),
                fmul(host.crandom() as f32, 6.0),
                fmul(host.random() as f32, 20.0),
            );
            host.crandom();
            host.crandom();
            p.acceleration = ZERO_VEC;
            p.rotate = false;
            p.roll = host.rand() % 179;
        }
        Ok(negated)
    }

    pub fn misc(
        &mut self,
        host: &mut dyn ParticleHost,
        shader: Option<ParticleShader>,
        origin: Vec3,
        size: f64,
        duration: f64,
    ) -> Result<(), String> {
        self.warn_shader(host, &shader, "CG_ParticleImpactSmokePuff");
        let end_time = if duration > 0.0 {
            let duration = integer(duration, "particle duration")?;
            self.after(duration as i64)
        } else {
            duration as f32
        };
        let time = self.state.time;
        let Some(index) = self.allocate() else {
            return Ok(());
        };
        let p = self.at_mut(index).map_err(|e| e)?;
        p.alpha = 1.0;
        p.alpha_velocity = 0.0;
        p.roll = host.rand() % 179;
        p.shader = shader;
        p.end_time = end_time;
        p.start_fade = time;
        let size = size as f32;
        p.width = size;
        p.height = size;
        p.end_height = size;
        p.end_width = size;
        p.kind = ParticleType::Sprite;
        p.origin = origin;
        p.rotate = false;
        Ok(())
    }

    /// `addParticles` in `render/scene/particles/q3-system.ts`:
    /// advance every active particle to the current time, release
    /// faded/timed-out slots, and emit a `RefPoly` per live particle.
    /// `view_origin` overrides the snapshot player origin for
    /// distance culling (the TS fallback to the cgame snapshot).
    pub fn add_particles(
        &mut self,
        host: &mut dyn ParticleHost,
        view_origin: Option<Vec3>,
    ) -> Result<Vec<RefPoly>, String> {
        let mut output: Vec<RefPoly> = Vec::new();
        self.view_axes = self.state.view_axis;
        let angles = vector_to_angles(self.view_axes.forward);
        self.view_roll = fadd(
            self.view_roll,
            fmul(fsub(self.state.time, self.old_time), 0.1),
        );
        let rotated = qvm_angle_vectors(vec3(
            angles.x,
            angles.y,
            fadd(angles.z, fmul(self.view_roll, 0.9)),
        ));
        self.rotated_axes = rotated;
        self.old_time = self.state.time;
        let mut head = -1i32;
        let mut tail = -1i32;
        let mut index = self.active;
        while index != -1 {
            let current = index;
            let (next, elapsed, alpha, kind, end_time, particle_origin) = {
                let p = self.at(current)?;
                let elapsed = fmul(fsub(self.state.time, p.time), 0.001);
                let alpha = fadd(p.alpha, fmul(elapsed, p.alpha_velocity));
                (
                    p.next,
                    elapsed,
                    alpha,
                    p.kind,
                    p.end_time,
                    p.origin,
                )
            };
            let timed = matches!(
                kind,
                ParticleType::Smoke
                    | ParticleType::Animated
                    | ParticleType::Bleed
                    | ParticleType::SmokeImpact
                    | ParticleType::WeatherFlurry
                    | ParticleType::FlatScaleUpFade
            );
            if alpha <= 0.0 || (timed && self.state.time > end_time) {
                self.release(current);
                index = next;
                continue;
            }
            if matches!(kind, ParticleType::Bat | ParticleType::Sprite) && end_time < 0.0 {
                self.add_to_scene(host, current, particle_origin, &mut output, view_origin)?;
                self.release(current);
                index = next;
                continue;
            }
            {
                let p = self.at_mut(current)?;
                p.next = -1;
            }
            if tail == -1 {
                head = current;
            } else {
                let tail_index = tail;
                self.at_mut(tail_index)?.next = current;
            }
            tail = current;
            let origin = {
                let p = self.at(current)?;
                let squared = fmul(elapsed, elapsed);
                vec3(
                    fadd(
                        fadd(p.origin.x, fmul(p.velocity.x, elapsed)),
                        fmul(p.acceleration.x, squared),
                    ),
                    fadd(
                        fadd(p.origin.y, fmul(p.velocity.y, elapsed)),
                        fmul(p.acceleration.y, squared),
                    ),
                    fadd(
                        fadd(p.origin.z, fmul(p.velocity.z, elapsed)),
                        fmul(p.acceleration.z, squared),
                    ),
                )
            };
            self.add_to_scene(host, current, origin, &mut output, view_origin)?;
            index = next;
        }
        self.active = head;
        Ok(output)
    }

    fn distance(&self, origin: Vec3, view_origin: Option<Vec3>) -> Result<f32, String> {
        if let Some(view_origin) = view_origin {
            Ok(length3(sub3(view_origin, origin)))
        } else if let Some(snap) = self.state.snap_player_origin {
            Ok(length3(sub3(snap, origin)))
        } else {
            Err("particle distance culling requires the current cgame snapshot".to_string())
        }
    }

    fn rolled_axes(&self, roll: i32) -> (Vec3, Vec3) {
        if roll == 0 {
            (self.view_axes.right, self.view_axes.up)
        } else {
            let angles = vector_to_angles(self.state.view_axis.forward);
            let axes = qvm_angle_vectors(vec3(angles.x, angles.y, fadd(angles.z, roll as f32)));
            (axes.right, axes.up)
        }
    }

    fn type_num(kind: ParticleType) -> i32 {
        match kind {
            ParticleType::None => 0,
            ParticleType::Weather => 1,
            ParticleType::Flat => 2,
            ParticleType::Smoke => 3,
            ParticleType::Rotate => 4,
            ParticleType::WeatherTurbulent => 5,
            ParticleType::Animated => 6,
            ParticleType::Bat => 7,
            ParticleType::Bleed => 8,
            ParticleType::FlatScaleUp => 9,
            ParticleType::FlatScaleUpFade => 10,
            ParticleType::WeatherFlurry => 11,
            ParticleType::SmokeImpact => 12,
            ParticleType::Bubble => 13,
            ParticleType::BubbleTurbulent => 14,
            ParticleType::Sprite => 15,
        }
    }

    fn write_back(&mut self, index: i32, particle: &Particle) -> Result<(), String> {
        *self.at_mut(index)? = particle.clone();
        Ok(())
    }

    /// `addToScene` in `render/scene/particles/q3-system.ts`.
    fn add_to_scene(
        &mut self,
        host: &mut dyn ParticleHost,
        index: i32,
        origin: Vec3,
        output: &mut Vec<RefPoly>,
        view_origin: Option<Vec3>,
    ) -> Result<(), String> {
        let mut p = self.at(index)?.clone();
        let white = Vec4 {
            x: 255.0,
            y: 255.0,
            z: 255.0,
            w: 255.0,
        };
        let byte = |value: f32| -> f32 {
            (qvm_float_to_int(fmul(255.0, value) as f64) & 255) as f32
        };
        let point = |height: f32, width: f32, right: Vec3, up: Vec3| -> Vec3 {
            ma(ma(origin, height, up), width, right)
        };
        let quad = |width: f32, height: f32, right: Vec3, up: Vec3, color: Vec4| -> Vec<RefPolyVertex> {
            vec![
                RefPolyVertex {
                    position: point(-height, -width, right, up),
                    tex_coord: Vec2 { x: 0.0, y: 0.0 },
                    color,
                },
                RefPolyVertex {
                    position: point(-height, width, right, up),
                    tex_coord: Vec2 { x: 0.0, y: 1.0 },
                    color,
                },
                RefPolyVertex {
                    position: point(height, width, right, up),
                    tex_coord: Vec2 { x: 1.0, y: 1.0 },
                    color,
                },
                RefPolyVertex {
                    position: point(height, -width, right, up),
                    tex_coord: Vec2 { x: 1.0, y: 0.0 },
                    color,
                },
            ]
        };
        let sprite = |width: f32, height: f32, right: Vec3, up: Vec3| -> Vec<RefPolyVertex> {
            let a = point(-height, -width, right, up);
            let b = ma(a, fmul(2.0, height), up);
            let c = ma(b, fmul(2.0, width), right);
            let d = ma(c, fmul(-2.0, height), up);
            vec![
                RefPolyVertex {
                    position: a,
                    tex_coord: Vec2 { x: 0.0, y: 0.0 },
                    color: white,
                },
                RefPolyVertex {
                    position: b,
                    tex_coord: Vec2 { x: 0.0, y: 1.0 },
                    color: white,
                },
                RefPolyVertex {
                    position: c,
                    tex_coord: Vec2 { x: 1.0, y: 1.0 },
                    color: white,
                },
                RefPolyVertex {
                    position: d,
                    tex_coord: Vec2 { x: 1.0, y: 0.0 },
                    color: white,
                },
            ]
        };
        let ratio = |time: f32, particle: &Particle| -> f32 {
            fdiv(fsub(time, particle.time), fsub(particle.end_time, particle.time))
        };
        let size = |start: f32, end: f32, amount: f32| -> f32 {
            fadd(start, fmul(amount, fsub(end, start)))
        };
        let mut vertices: Vec<RefPolyVertex>;
        match p.kind {
            ParticleType::Weather
            | ParticleType::WeatherTurbulent
            | ParticleType::WeatherFlurry
            | ParticleType::Bubble
            | ParticleType::BubbleTurbulent => {
                let bubble =
                    p.kind == ParticleType::Bubble || p.kind == ParticleType::BubbleTurbulent;
                if p.kind != ParticleType::WeatherFlurry {
                    if bubble && origin.z > p.end {
                        p.time = self.state.time;
                        p.origin = vec3(
                            origin.x,
                            origin.y,
                            fadd(p.start, fmul(host.crandom() as f32, 4.0)),
                        );
                        if p.kind == ParticleType::BubbleTurbulent {
                            p.velocity = vec3(
                                fmul(host.crandom() as f32, 4.0),
                                fmul(host.crandom() as f32, 4.0),
                                p.velocity.z,
                            );
                        }
                    } else if !bubble && origin.z < p.end {
                        p.time = self.state.time;
                        let mut z = origin.z;
                        loop {
                            if z >= p.end {
                                break;
                            }
                            let next = fadd(z, fsub(p.start, p.end));
                            if !(next > z) {
                                self.write_back(index, &p)?;
                                return Err(
                                    "RangeError: snow wrap cannot advance at source float32 precision"
                                        .to_string(),
                                );
                            }
                            z = next;
                        }
                        p.origin = vec3(origin.x, origin.y, z);
                        if p.kind == ParticleType::WeatherTurbulent {
                            p.velocity = vec3(
                                fmul(host.crandom() as f32, 16.0),
                                fmul(host.crandom() as f32, 16.0),
                                p.velocity.z,
                            );
                        }
                    }
                    self.write_back(index, &p)?;
                    if !p.link {
                        return Ok(());
                    }
                    p.alpha = 1.0;
                }
                if self.distance(origin, view_origin)? > 1024.0 {
                    self.write_back(index, &p)?;
                    return Ok(());
                }
                let color = Vec4 {
                    x: 255.0,
                    y: 255.0,
                    z: 255.0,
                    w: byte(p.alpha),
                };
                let right = self.view_axes.right;
                let up = self.view_axes.up;
                vertices = if bubble {
                    quad(p.width, p.height, right, up, color)
                } else {
                    vec![
                        RefPolyVertex {
                            position: point(-p.height, -p.width, right, up),
                            tex_coord: Vec2 { x: 1.0, y: 0.0 },
                            color,
                        },
                        RefPolyVertex {
                            position: point(p.height, -p.width, right, up),
                            tex_coord: Vec2 { x: 0.0, y: 0.0 },
                            color,
                        },
                        RefPolyVertex {
                            position: point(p.height, p.width, right, up),
                            tex_coord: Vec2 { x: 0.0, y: 1.0 },
                            color,
                        },
                    ]
                };
            }
            ParticleType::Sprite => {
                let amount = ratio(self.state.time, &p);
                let (right, up) = self.rolled_axes(p.roll);
                vertices = sprite(
                    size(p.width, p.end_width, amount),
                    size(p.height, p.end_height, amount),
                    right,
                    up,
                );
            }
            ParticleType::Smoke | ParticleType::SmokeImpact => {
                if p.kind == ParticleType::SmokeImpact && self.distance(origin, view_origin)? > 1024.0
                {
                    return Ok(());
                }
                let mut color = vec3(1.0, 1.0, 1.0);
                if p.color == ParticleColor::Blood {
                    color = vec3(0.22, 0.0, 0.0);
                } else if p.color == ParticleColor::Grey75 {
                    let distance = self.distance(origin, view_origin)?;
                    let grey = fdiv(0.25 * 4096.0, if distance == 0.0 { 1.0 } else { distance })
                        .min(0.5);
                    color = vec3(grey, grey, grey);
                }
                let amount = ratio(self.state.time, &p);
                let mut inverse: f32;
                if self.state.time > p.start_fade {
                    inverse = fsub(
                        1.0,
                        fdiv(
                            fsub(self.state.time, p.start_fade),
                            fsub(p.end_time, p.start_fade),
                        ),
                    );
                    if p.color == ParticleColor::EmissiveFade {
                        let fade = fmul(inverse, inverse).max(0.0);
                        color = vec3(fade, fade, fade);
                    }
                    inverse = fmul(inverse, p.alpha);
                } else {
                    inverse = p.alpha;
                }
                if host.hardware_type() == HardwareType::RagePro {
                    inverse = 1.0;
                }
                if inverse > 1.0 {
                    inverse = 1.0;
                }
                let (right, up) = if p.kind != ParticleType::SmokeImpact {
                    let angles = vector_to_angles(self.rotated_axes.forward);
                    p.accumulated_roll =
                        p.accumulated_roll.wrapping_add(p.roll);
                    let axes = qvm_angle_vectors(vec3(
                        angles.x,
                        angles.y,
                        fadd(angles.z, fmul(p.accumulated_roll as f32, 0.1)),
                    ));
                    (axes.right, axes.up)
                } else {
                    (self.rotated_axes.right, self.rotated_axes.up)
                };
                let color = Vec4 {
                    x: byte(color.x),
                    y: byte(color.y),
                    z: byte(color.z),
                    w: byte(inverse),
                };
                vertices = quad(
                    if p.rotate { size(p.width, p.end_width, amount) } else { p.width },
                    if p.rotate {
                        size(p.height, p.end_height, amount)
                    } else {
                        p.height
                    },
                    if p.rotate { right } else { self.view_axes.right },
                    if p.rotate { up } else { self.view_axes.up },
                    color,
                );
            }
            ParticleType::Bleed => {
                let (right, up) = self.rolled_axes(p.roll);
                let alpha = if host.hardware_type() == HardwareType::RagePro {
                    1.0
                } else {
                    p.alpha
                };
                vertices = quad(
                    p.width,
                    p.height,
                    right,
                    up,
                    Vec4 {
                        x: 111.0,
                        y: 19.0,
                        z: 9.0,
                        w: byte(alpha),
                    },
                );
            }
            ParticleType::FlatScaleUp => {
                let amount = ratio(self.state.time, &p);
                let width = size(p.width, p.end_width, amount).min(p.end_width);
                let height = size(p.height, p.end_height, amount).min(p.end_height);
                let radians = fdiv(fmul(p.roll as f32, std::f32::consts::PI), 180.0);
                let root2 = (2.0f32).sqrt();
                let sin = fmul(fmul(height, radians.sin()), root2);
                let cos = fmul(fmul(width, radians.cos()), root2);
                let channel = if p.color == ParticleColor::Blood {
                    255.0
                } else {
                    byte(0.5)
                };
                let color = Vec4 {
                    x: channel,
                    y: channel,
                    z: channel,
                    w: 255.0,
                };
                let vertex = |position: Vec3, s: f32, t: f32| -> RefPolyVertex {
                    RefPolyVertex {
                        position,
                        tex_coord: Vec2 { x: s, y: t },
                        color,
                    }
                };
                vertices = vec![
                    vertex(
                        vec3(fsub(origin.x, sin), fsub(origin.y, cos), origin.z),
                        0.0,
                        0.0,
                    ),
                    vertex(
                        vec3(fsub(origin.x, cos), fadd(origin.y, sin), origin.z),
                        0.0,
                        1.0,
                    ),
                    vertex(
                        vec3(fadd(origin.x, sin), fadd(origin.y, cos), origin.z),
                        1.0,
                        1.0,
                    ),
                    vertex(
                        vec3(fadd(origin.x, cos), fsub(origin.y, sin), origin.z),
                        1.0,
                        0.0,
                    ),
                ];
            }
            ParticleType::Flat => {
                let vertex = |position: Vec3, s: f32, t: f32| -> RefPolyVertex {
                    RefPolyVertex {
                        position,
                        tex_coord: Vec2 { x: s, y: t },
                        color: white,
                    }
                };
                vertices = vec![
                    vertex(
                        vec3(fsub(origin.x, p.height), fsub(origin.y, p.width), origin.z),
                        0.0,
                        0.0,
                    ),
                    vertex(
                        vec3(fsub(origin.x, p.height), fadd(origin.y, p.width), origin.z),
                        0.0,
                        1.0,
                    ),
                    vertex(
                        vec3(fadd(origin.x, p.height), fadd(origin.y, p.width), origin.z),
                        1.0,
                        1.0,
                    ),
                    vertex(
                        vec3(fadd(origin.x, p.height), fsub(origin.y, p.width), origin.z),
                        1.0,
                        0.0,
                    ),
                ];
            }
            ParticleType::Animated => {
                let mut amount = ratio(self.state.time, &p);
                if amount >= 1.0 {
                    amount = 0.9999;
                }
                let width = size(p.width, p.end_width, amount);
                let height = size(p.height, p.end_height, amount);
                if self.distance(origin, view_origin)? < fdiv(width, 1.5) {
                    return Ok(());
                }
                let Some(animation) = self.animations.get(p.shader_animation as usize) else {
                    return Err(format!(
                        "RangeError: invalid particle animation {}",
                        p.shader_animation
                    ));
                };
                let frame = qvm_float_to_int(
                    fmul(amount, animation.count as f32).floor() as f64,
                );
                let Some(shader) = animation.frames.get(frame as usize) else {
                    return Err(format!(
                        "RangeError: particle animation frame {frame} outside source range"
                    ));
                };
                let shader = shader.clone();
                p.shader = shader;
                let (right, up) = self.rolled_axes(p.roll);
                vertices = sprite(width, height, right, up);
            }
            ParticleType::None
            | ParticleType::Rotate
            | ParticleType::Bat
            | ParticleType::FlatScaleUpFade => {
                if p.shader.is_none() {
                    return Ok(());
                }
                return Err(format!(
                    "source particle type {} has no initialized polygon geometry",
                    Self::type_num(p.kind)
                ));
            }
        }
        self.write_back(index, &p)?;
        if p.shader.is_some() {
            output.push(RefPoly {
                shader: p.shader.clone(),
                vertices,
            });
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_core::game_numeric::GameRandom;

    struct FakeHost {
        random: GameRandom,
        hardware: HardwareType,
        config: String,
        prints: Vec<String>,
        traces: Vec<ParticleTrace>,
    }

    impl FakeHost {
        fn new() -> FakeHost {
            FakeHost {
                random: GameRandom::new(1),
                hardware: HardwareType::Generic,
                config: String::new(),
                prints: Vec::new(),
                traces: Vec::new(),
            }
        }
    }

    impl ParticleHost for FakeHost {
        fn rand(&mut self) -> i32 {
            self.random.rand()
        }
        fn random(&mut self) -> f64 {
            self.random.random()
        }
        fn crandom(&mut self) -> f64 {
            self.random.crandom()
        }
        fn hardware_type(&self) -> HardwareType {
            self.hardware
        }
        fn config_string(&self, _index: i32) -> String {
            self.config.clone()
        }
        fn print(&mut self, message: &str) {
            self.prints.push(message.to_string());
        }
        fn trace(&self, _start: Vec3, _end: Vec3, _pass: i32, _contents: i32) -> ParticleTrace {
            if self.traces.is_empty() {
                ParticleTrace {
                    end: ZERO_VEC,
                    entity_num: ENTITYNUM_WORLD,
                    solidity: TraceSolidity::Clear,
                    fraction: 0.0,
                }
            } else {
                self.traces[0]
            }
        }
    }

    fn state_at(time: f32) -> ParticleClientState {
        ParticleClientState {
            time,
            view_axis: AngleVectors {
                forward: vec3(1.0, 0.0, 0.0),
                right: vec3(0.0, -1.0, 0.0),
                up: vec3(0.0, 0.0, 1.0),
            },
            snap_player_origin: Some(ZERO_VEC),
        }
    }

    fn marks_frames() -> ParticleAnimationFrames {
        let mut register = |name: &str| Some(ParticleShader { name: name.to_string() });
        load_particle_animations(&mut register, ParticleSource::Marks)
    }

    fn marks_system(time: f32) -> ParticleSystem {
        ParticleSystem::new_marks(state_at(time), &marks_frames(), ParticleMedia::default())
            .expect("marks system")
    }

    // Oracle: q3-system.ts `loadParticleAnimations` (cg_marks.c) —
    // one registered frame per name from 1 to count.
    #[test]
    fn marks_animation_frames() {
        let frames = marks_frames();
        assert_eq!(frames.explode1.len(), 23);
        assert!(frames.blacksmokeanim.is_empty());
        assert_eq!(
            frames.explode1[0].as_ref().expect("first").name,
            "explode11"
        );
        assert_eq!(
            frames.explode1[22].as_ref().expect("last").name,
            "explode123"
        );
    }

    // Oracle: q3-system.ts `registeredAnimation` count validation.
    #[test]
    fn registered_animation_count_check() {
        let mut bad = ParticleAnimationFrames::default();
        bad.explode1 = vec![None];
        assert!(RegisteredAnimations::marks(&bad).is_err());
    }

    // Oracle: q3-system.ts `explosion` allocates an Animated
    // particle; `addParticles` emits a 4-vertex sprite and releases
    // after endTime.
    #[test]
    fn explosion_steps_and_releases() {
        let mut system = marks_system(1000.0);
        let mut host = FakeHost::new();
        system
            .explosion(
                &mut host,
                &ParticleExplosionRequest {
                    animation: "explode1".to_string(),
                    origin: vec3(0.0, 0.0, 0.0),
                    velocity: vec3(0.0, 0.0, 0.0),
                    duration: 500,
                    size_start: 10,
                    size_end: 20,
                },
            )
            .expect("explosion");
        assert_eq!(system.active_count(), 1);
        // View origin 200 units away: inside the animated near-cull
        // (`width / 1.5`) but not culled.
        let polys = system
            .add_particles(&mut host, Some(vec3(200.0, 0.0, 0.0)))
            .expect("step at birth");
        assert_eq!(polys.len(), 1);
        assert_eq!(polys[0].vertices.len(), 4);
        assert_eq!(polys[0].shader.as_ref().expect("shader").name, "explode11");
        system.set_time(1600.0);
        let polys = system
            .add_particles(&mut host, Some(ZERO_VEC))
            .expect("step past end");
        assert!(polys.is_empty(), "timed-out animated particle releases");
        assert_eq!(system.active_count(), 0);
    }

    // Oracle: q3-system.ts `explosion` unknown animation drops.
    #[test]
    fn explosion_unknown_drops() {
        let mut system = marks_system(0.0);
        let mut host = FakeHost::new();
        let err = system
            .explosion(
                &mut host,
                &ParticleExplosionRequest {
                    animation: "nope".to_string(),
                    origin: ZERO_VEC,
                    velocity: ZERO_VEC,
                    duration: 100,
                    size_start: 4,
                    size_end: 8,
                },
            )
            .expect_err("unknown drops");
        assert_eq!(err.code, CommonErrorCode::Drop);
        assert!(err.message.contains("unknown animation string"));
    }

    // Oracle: q3-system.ts `snow` guard and `addParticles` weather
    // emission (3-vertex triangle within 1024).
    #[test]
    fn snow_emits_triangle() {
        let mut system = marks_system(0.0);
        let mut host = FakeHost::new();
        assert!(system
            .snow(
                &mut host,
                Some(ParticleShader { name: "snow".to_string() }),
                vec3(0.0, 0.0, 10.0),
                vec3(0.0, 0.0, 10.0),
                false,
                16.0,
                1
            )
            .is_err());
        system
            .snow(
                &mut host,
                Some(ParticleShader { name: "snow".to_string() }),
                vec3(0.0, 0.0, 100.0),
                vec3(0.0, 0.0, 0.0),
                false,
                16.0,
                1,
            )
            .expect("snow");
        let polys = system.add_particles(&mut host, Some(ZERO_VEC)).expect("step");
        assert_eq!(polys.len(), 1);
        assert_eq!(polys[0].vertices.len(), 3);
    }

    // Oracle: q3-system.ts `newParticleArea` type>=4 routes to
    // bubbles, type<4 routes to snow (water bubble media shader).
    #[test]
    fn particle_area_routes_bubble_snow() {
        let mut system = marks_system(0.0);
        let mut host = FakeHost::new();
        host.config = "4 0 0 100 0 0 0 2 0 7".to_string();
        assert!(system.new_particle_area(&mut host, 3).expect("area"));
        assert_eq!(system.active_count(), 2);
        let mut system = marks_system(0.0);
        let mut host = FakeHost::new();
        host.config = "0 0 0 100 0 0 0 3 0 7".to_string();
        assert!(system.new_particle_area(&mut host, 3).expect("area"));
        assert_eq!(system.active_count(), 3);
        let mut host2 = FakeHost::new();
        assert!(!system.new_particle_area(&mut host2, 3).expect("empty"));
    }

    // Oracle: q3-system.ts `CG_AddParticleShrapnel` is a no-op.
    #[test]
    fn shrapnel_noop() {
        let mut system = marks_system(0.0);
        system.add_particle_shrapnel();
        assert_eq!(system.active_count(), 0);
    }

    // Oracle: q3-system.ts `misc` emits a one-frame Sprite that
    // releases on the next step when endTime is negative.
    #[test]
    fn misc_sprite_releases() {
        let mut system = marks_system(100.0);
        let mut host = FakeHost::new();
        system
            .misc(
                &mut host,
                Some(ParticleShader { name: "misc".to_string() }),
                vec3(0.0, 0.0, 50.0),
                8.0,
                -1.0,
            )
            .expect("misc");
        assert_eq!(system.active_count(), 1);
        let polys = system.add_particles(&mut host, Some(ZERO_VEC)).expect("step");
        assert_eq!(polys.len(), 1);
        assert_eq!(system.active_count(), 0);
    }
}
