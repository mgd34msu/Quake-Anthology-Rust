// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 effect kernels. Pure core of
//! `src/content/q3/presentation/effects.ts` (cg_effects.c): local-entity
//! timing terms, spawn offsets, explosion jitter, and the per-effect
//! planning decisions (bubble drifts, gib velocities, explosion axes,
//! missionpack sounds) over the sibling vector/pool modules.

use crate::q3_local_entities::{BounceSoundType, MarkType};
use crate::q3_ref_entity::{SceneModel, SceneShader, RF_THIRD_PERSON};
use quake_contracts::math::{Axis, Vec3, Vec4};
use quake_core::math::{
    add3, cross3, normalize3, perpendicular_vector, qvm_angles_to_axis,
    qvm_rotate_point_around_vector, scale3, sub3, vec3,
};
use quake_core::numeric::q_random;

pub const SMOKE_SEED: i32 = 0x92;
pub const BUBBLE_LIFETIME: i32 = 1000;
pub const BUBBLE_LIFETIME_RAND: f64 = 250.0;
pub const SPAWN_EFFECT_DURATION: i32 = 500;
pub const SPAWN_Z_BASE: f64 = -24.0;
pub const SPAWN_Z_MISSIONPACK: f64 = 16.0;
pub const EXPLOSION_JITTER_MASK: i32 = 63;
pub const EXPLOSION_ORIGIN_SHIFT: f64 = 16.0;
pub const MAX_RAND: i32 = 32767;
pub const SMOKE_ANGLE_SPAN: f64 = 360.0;
pub const BUBBLE_RADIUS: f64 = 3.0;
pub const BUBBLE_DRIFT: f64 = 5.0;
pub const BUBBLE_DRIFT_Z: f64 = 6.0;
pub const BLEED_DURATION: i32 = 500;
pub const BLEED_RADIUS: f64 = 24.0;
pub const GIB_DURATION: i32 = 5000;
pub const GIB_RAND_DURATION: f64 = 3000.0;
pub const GIB_BOUNCE: f64 = 0.6;
pub const EXPLODE_DURATION: i32 = 10000;
pub const EXPLODE_RAND_DURATION: f64 = 6000.0;
pub const EXPLODE_BOUNCE: f64 = 0.1;
pub const LIGHTNING_DURATION: i32 = 50;
pub const KAMIKAZE_DURATION: i32 = 3000;
pub const OBELISK_DURATION: i32 = 600;
pub const OBELISK_Z_OFFSET: f64 = 64.0;
pub const OBELISK_LIGHT: f64 = 300.0;
pub const INVUL_IMPACT_DURATION: i32 = 1000;
pub const INVUL_JUICED_DURATION: i32 = 10000;
pub const SCORE_PLUM_DURATION: i32 = 4000;
pub const SCORE_PLUM_REF_RADIUS: f64 = 16.0;
pub const SCORE_PLUM_BAND: f64 = 20.0;
pub const MISSION_SOUND_ENTITY: i32 = 1023;
pub const MISSION_SOUND_CHANNEL: i32 = 5;
pub const BIG_EXPLODE_SCALES: [f64; 5] = [1.0, 1.0, 1.5, 2.0, 2.5];

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Lifetime rate: 1 / (end - start).
pub fn life_rate(start: i32, end: i32) -> f64 {
    f(1.0 / f((end.wrapping_sub(start)) as f64))
}

/// Seconds from ms (float32 chained).
pub fn seconds(time: i32) -> f64 {
    f(f(time as f64) / 1000.0)
}

/// Byte modulation of a unit value.
pub fn byte_modulate(value: f64) -> i32 {
    (f(f(value) * 255.0) as i32) & 255
}

/// Bubble end time: time + 1000 plus random jitter up to 250.
pub fn bubble_end_time(time: i32, unit: f64) -> i32 {
    (f(f((time.wrapping_add(1000)) as f64) + f(unit * BUBBLE_LIFETIME_RAND))) as i32
}

/// Smoke end time: start + duration.
pub fn smoke_end_time(start: i32, duration: f64) -> i32 {
    f(f(start as f64) + f(duration)) as i32
}

/// Spawn-effect end time: time + 500.
pub fn spawn_end_time(time: i32) -> i32 {
    time.wrapping_add(SPAWN_EFFECT_DURATION)
}

/// Spawn-effect Z offset by product.
pub fn spawn_z_offset(missionpack: bool) -> f64 {
    if missionpack {
        SPAWN_Z_MISSIONPACK
    } else {
        SPAWN_Z_BASE
    }
}

/// Explosion start jitter: rand & 63 subtracted from time.
pub fn explosion_start(time: i32, rand: i32) -> i32 {
    time.wrapping_sub(rand & EXPLOSION_JITTER_MASK)
}

/// Random float from a 15-bit VM rand value.
pub fn random_from_rand(rand: i32) -> f64 {
    f((rand & MAX_RAND) as f64 / MAX_RAND as f64)
}

/// Crandom from a unit random: 2 * (r - 0.5).
pub fn crandom_from(unit: f64) -> f64 {
    f(2.0 * f(unit - 0.5))
}

/// Generic timed-effect end: time plus duration.
pub fn timed_end(time: i32, duration: i32) -> i32 {
    time.wrapping_add(duration)
}

/// Gib launch end time: time + 5000 plus random jitter up to 3000.
pub fn gib_end_time(time: i32, unit: f64) -> i32 {
    (f(f((time.wrapping_add(GIB_DURATION)) as f64) + f(unit * GIB_RAND_DURATION))) as i32
}

/// Explode launch end time: time + 10000 plus random jitter up to 6000.
pub fn launch_explode_end_time(time: i32, unit: f64) -> i32 {
    (f(f((time.wrapping_add(EXPLODE_DURATION)) as f64) + f(unit * EXPLODE_RAND_DURATION))) as i32
}

/// TS `| 0` truncation (`ToInt32` wraparound, non-finite maps to 0).
fn trunc_i32(value: f64) -> i32 {
    if !value.is_finite() {
        return 0;
    }
    let wrapped = value.trunc().rem_euclid(4_294_967_296.0);
    if wrapped >= 2_147_483_648.0 {
        (wrapped - 4_294_967_296.0) as i32
    } else {
        wrapped as i32
    }
}

/// `makeExplosion` duration/sprite validation in `effects.ts`.
pub fn validate_explosion(duration: f64, sprite: bool, has_direction: bool) -> Result<i32, String> {
    let duration = trunc_i32(duration);
    if duration <= 0 {
        return Err(format!("CG_MakeExplosion: msec = {duration}"));
    }
    if sprite && !has_direction {
        return Err("Sprite explosion requires a direction vector".to_string());
    }
    Ok(duration)
}

/// Identity axis: `identity()` in `effects.ts`.
pub fn identity_axis() -> Axis {
    Axis {
        forward: vec3(1.0, 0.0, 0.0),
        left: vec3(0.0, 1.0, 0.0),
        up: vec3(0.0, 0.0, 1.0),
    }
}

/// Explosion axis in `makeExplosion` (`effects.ts`): identity when no
/// direction, else `[forward, side, cross(forward, side)]`.
pub fn explosion_axis(direction: Option<Vec3>, angle_degrees: f32) -> Axis {
    match direction {
        None => identity_axis(),
        Some(forward) => {
            let perpendicular = perpendicular_vector(forward);
            let side = if angle_degrees == 0.0 {
                perpendicular
            } else {
                qvm_rotate_point_around_vector(forward, perpendicular, angle_degrees)
            };
            Axis {
                forward,
                left: side,
                up: cross3(forward, side),
            }
        }
    }
}

/// Sprite-explosion origin in `makeExplosion`: direction * 16 + origin.
pub fn sprite_explosion_origin(direction: Vec3, origin: Vec3) -> Vec3 {
    add3(scale3(direction, EXPLOSION_ORIGIN_SHIFT as f32), origin)
}

/// Bubble-trail direction in `bubbleTrail`: normalized end - start.
pub fn bubble_direction(start: Vec3, end: Vec3) -> Vec3 {
    normalize3(sub3(end, start))
}

/// Bubble position in `bubbleTrail`: start + direction * index.
pub fn bubble_move(start: Vec3, direction: Vec3, index: i32) -> Vec3 {
    add3(start, scale3(direction, index as f32))
}

/// First bubble index in `bubbleTrail`: `rand % spacing`.
pub fn bubble_first(rand: i32, spacing_trunc: i32) -> i32 {
    rand % spacing_trunc
}

/// Bubble drift delta from three crandoms in `bubbleTrail`.
pub fn bubble_drift(crandoms: [f64; 3]) -> Vec3 {
    vec3(
        (crandoms[0] * BUBBLE_DRIFT) as f32,
        (crandoms[1] * BUBBLE_DRIFT) as f32,
        ((crandoms[2] * BUBBLE_DRIFT) as f32) + (BUBBLE_DRIFT_Z as f32),
    )
}

/// Gib launch velocity from three crandoms in `gibPlayer`.
pub fn gib_velocity(crandoms: [f64; 3]) -> Vec3 {
    vec3(
        (crandoms[0] * 250.0) as f32,
        (crandoms[1] * 250.0) as f32,
        ((crandoms[2] * 250.0) as f32) + 250.0,
    )
}

/// Big-explode debris velocity from three crandoms and a scale.
pub fn big_explode_velocity(crandoms: [f64; 3], scale: f64) -> Vec3 {
    vec3(
        ((crandoms[0] * 100.0) as f32) * (scale as f32),
        ((crandoms[1] * 100.0) as f32) * (scale as f32),
        ((crandoms[2] * 100.0) as f32) + 150.0,
    )
}

/// Head choice in `gibPlayer`: `(rand & 1) !== 0` is the skull.
pub fn gib_head_is_skull(rand: i32) -> bool {
    (rand & 1) != 0
}

/// `ref.rotation` / explosion angle in `effects.ts`: `rand % 360`.
pub fn rand_rotation(rand: i32) -> f32 {
    (rand % 360) as f32
}

/// Gib fragment identity in `gibPlayer` (`EffectMedia` gib models).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GibPiece {
    Skull,
    Brain,
    Abdomen,
    Arm,
    Chest,
    Fist,
    Foot,
    Forearm,
    Intestine,
    Leg,
}

/// The ten `launchGib` models in `gibPlayer` order (head, then nine
/// fragments with the leg duplicated).
pub fn gib_sequence(head_is_skull: bool) -> [GibPiece; 10] {
    use GibPiece::*;
    [
        if head_is_skull { Skull } else { Brain },
        Abdomen,
        Arm,
        Chest,
        Fist,
        Foot,
        Forearm,
        Intestine,
        Leg,
        Leg,
    ]
}

/// Smoke-puff `shaderRGBA` in `smokePuff`: ragepro white bytes, else the
/// byte-modulated color with 255 alpha.
pub fn smoke_shader_rgba(ragepro: bool, color: Vec4) -> Vec4 {
    if ragepro {
        Vec4 {
            x: 255.0,
            y: 255.0,
            z: 255.0,
            w: 255.0,
        }
    } else {
        Vec4 {
            x: byte_modulate(color.x as f64) as f32,
            y: byte_modulate(color.y as f64) as f32,
            z: byte_modulate(color.z as f64) as f32,
            w: 255.0,
        }
    }
}

/// First-person render flag in `bleedAt`.
pub fn bleed_render_flags(hide_in_first_person: bool) -> i32 {
    if hide_in_first_person {
        RF_THIRD_PERSON
    } else {
        0
    }
}

/// `bleed` hides the blood sprite in first person for the owner.
pub fn bleed_hide_in_first_person(entity_num: i32, client_num: i32) -> bool {
    entity_num == client_num
}

/// Score-plum gate in `scorePlum`: predicted client, option on.
pub fn score_plum_visible(client: i32, predicted_client: i32, enabled: bool) -> bool {
    client == predicted_client && enabled
}

/// Score `le.radius` in `scorePlum`: `f(score | 0)`.
pub fn score_plum_radius(score: f64) -> f64 {
    f(trunc_i32(score) as f64)
}

/// Obelisk-explosion origin in `obeliskExplode`: z + 64.
pub fn obelisk_explode_origin(origin: Vec3) -> Vec3 {
    vec3(origin.x, origin.y, origin.z + (OBELISK_Z_OFFSET as f32))
}

/// Obelisk light color in `obeliskExplode`: `(1, 0.75, 0)`.
pub fn obelisk_light_color() -> Vec3 {
    vec3(1.0, 0.75, 0.0)
}

/// Invulnerability axis in `invulnerabilityImpact`/`invulnerabilityJuiced`.
pub fn invul_axis(angles: Vec3) -> Axis {
    qvm_angles_to_axis(angles)
}

/// Hit-sound handle from a `rand & 3` choice in `hitSound`.
pub fn hit_sound(sounds: &[i32; 3], choice: usize) -> i32 {
    sounds[choice]
}

// --- Media records and options ---
// `MissionEffectMedia` / `EffectMedia` / `SmokePuffOptions` /
// `ExplosionOptions` in `src/content/q3/presentation/effects.ts`.
// TS `null` shader handles are `None`; TS `PcmSound | null` sound
// handles are sound-bank indices with `0` for null (see
// `q3_presentation_audio::sound_handle`). Shader/model media belongs
// to the host's loaded-media lifetime; effect presentation never
// performs I/O here.

/// `MissionEffectMedia` in `effects.ts` (missionpack media only).
#[derive(Clone, Debug, PartialEq)]
pub struct MissionEffectMedia {
    pub lightning_shader: Option<SceneShader>,
    pub kamikaze_effect_model: SceneModel,
    pub dish_flash_model: SceneModel,
    pub rocket_explosion_shader: Option<SceneShader>,
    /// `obeliskHitSounds`: `0` is a TS `null` handle.
    pub obelisk_hit_sounds: [i32; 3],
    pub invulnerability_impact_model: SceneModel,
    /// `invulnerabilityImpactSounds`: `0` is a TS `null` handle.
    pub invulnerability_impact_sounds: [i32; 3],
    pub invulnerability_juiced_model: SceneModel,
    /// `invulnerabilityJuicedSound`: `0` is a TS `null` handle.
    pub invulnerability_juiced_sound: i32,
}

impl Default for MissionEffectMedia {
    fn default() -> Self {
        Self {
            lightning_shader: None,
            kamikaze_effect_model: SceneModel::Default,
            dish_flash_model: SceneModel::Default,
            rocket_explosion_shader: None,
            obelisk_hit_sounds: [0, 0, 0],
            invulnerability_impact_model: SceneModel::Default,
            invulnerability_impact_sounds: [0, 0, 0],
            invulnerability_juiced_model: SceneModel::Default,
            invulnerability_juiced_sound: 0,
        }
    }
}

/// The product-specific half of `EffectMedia.variant` in `effects.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum EffectMediaVariant {
    BaseQ3 {
        teleport_effect_shader: Option<SceneShader>,
    },
    MissionPack {
        media: MissionEffectMedia,
    },
}

impl EffectMediaVariant {
    /// `variant.product` in `effects.ts`.
    pub fn product(&self) -> &'static str {
        match self {
            EffectMediaVariant::BaseQ3 { .. } => "baseq3",
            EffectMediaVariant::MissionPack { .. } => "missionpack",
        }
    }

    /// The missionpack media when the variant is `missionpack`.
    pub fn mission_media(&self) -> Option<&MissionEffectMedia> {
        match self {
            EffectMediaVariant::BaseQ3 { .. } => None,
            EffectMediaVariant::MissionPack { media } => Some(media),
        }
    }
}

/// `EffectMedia` in `effects.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct EffectMedia {
    pub water_bubble_shader: Option<SceneShader>,
    pub smoke_puff_rage_pro_shader: Option<SceneShader>,
    pub blood_explosion_shader: Option<SceneShader>,
    pub teleport_effect_model: SceneModel,
    pub gib_skull: SceneModel,
    pub gib_brain: SceneModel,
    pub gib_abdomen: SceneModel,
    pub gib_arm: SceneModel,
    pub gib_chest: SceneModel,
    pub gib_fist: SceneModel,
    pub gib_foot: SceneModel,
    pub gib_forearm: SceneModel,
    pub gib_intestine: SceneModel,
    pub gib_leg: SceneModel,
    pub smoke2: SceneModel,
    pub variant: EffectMediaVariant,
}

impl EffectMedia {
    /// `variant.product` in `effects.ts`.
    pub fn product(&self) -> &'static str {
        self.variant.product()
    }

    /// `mission()` in `effects.ts`: the missionpack media, or the TS
    /// error when requested in baseq3.
    pub fn mission_media(&self) -> Result<&MissionEffectMedia, String> {
        self.variant
            .mission_media()
            .ok_or_else(|| "Missionpack effect requested in baseq3".to_string())
    }
}

impl Default for EffectMedia {
    fn default() -> Self {
        Self {
            water_bubble_shader: None,
            smoke_puff_rage_pro_shader: None,
            blood_explosion_shader: None,
            teleport_effect_model: SceneModel::Default,
            gib_skull: SceneModel::Default,
            gib_brain: SceneModel::Default,
            gib_abdomen: SceneModel::Default,
            gib_arm: SceneModel::Default,
            gib_chest: SceneModel::Default,
            gib_fist: SceneModel::Default,
            gib_foot: SceneModel::Default,
            gib_forearm: SceneModel::Default,
            gib_intestine: SceneModel::Default,
            gib_leg: SceneModel::Default,
            smoke2: SceneModel::Default,
            variant: EffectMediaVariant::BaseQ3 {
                teleport_effect_shader: None,
            },
        }
    }
}

/// `ClientEffects` constructor product check in `effects.ts`
/// (`Effect media product differs from cgame product`).
pub fn check_effect_media_product(media: &EffectMedia, state_product: &str) -> Result<(), String> {
    if media.product() != state_product {
        return Err("Effect media product differs from cgame product".to_string());
    }
    Ok(())
}

/// `SmokePuffOptions` in `effects.ts`: input to `smokePuff`.
/// `start_time` / `fade_in_time` / `flags` are the TS `| 0` truncations.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SmokePuffOptions {
    pub origin: Vec3,
    pub velocity: Vec3,
    pub radius: f64,
    pub color: Vec4,
    pub duration: f64,
    pub start_time: i32,
    pub fade_in_time: i32,
    pub flags: i32,
    pub shader: Option<SceneShader>,
}

/// `ExplosionOptions` in `effects.ts`: input to `makeExplosion`.
#[derive(Clone, Debug, PartialEq)]
pub struct ExplosionOptions {
    pub origin: Vec3,
    pub direction: Option<Vec3>,
    pub model: SceneModel,
    pub shader: Option<SceneShader>,
    pub duration: f64,
    pub sprite: bool,
}

impl Default for ExplosionOptions {
    fn default() -> Self {
        Self {
            origin: Vec3::default(),
            direction: None,
            model: SceneModel::Default,
            shader: None,
            duration: 0.0,
            sprite: false,
        }
    }
}

// --- Live layer: ClientEffects ---
// Port of `ClientEffects` in `src/content/q3/presentation/effects.ts`:
// option gates, smoke-seed stream, timed effect planning over the kernels.

/// `EffectImports` seam.
pub trait EffectImportsHost {
    fn random_integer(&mut self) -> i32;
    fn start_sound(&mut self, origin: [f64; 3], entity: i32, channel: i32, sound: i32);
}

/// `EffectOptions` snapshot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EffectOptions {
    pub no_projectile_trail: bool,
    pub blood: bool,
    pub gibs: bool,
    pub score_plum: bool,
    pub ragepro: bool,
}

impl Default for EffectOptions {
    fn default() -> Self {
        Self {
            no_projectile_trail: false,
            blood: true,
            gibs: true,
            score_plum: true,
            ragepro: false,
        }
    }
}

/// Timed local-entity plan for one effect.
#[derive(Clone, Debug, PartialEq)]
pub struct EffectPlan {
    pub start: i32,
    pub end: i32,
    pub life_rate: f64,
    pub kind: &'static str,
}

/// Fragment launch plan (`launchGib` / `launchExplode` in `effects.ts`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GibLaunchPlan {
    pub start: i32,
    pub end: i32,
    pub bounce_factor: f64,
    pub bounce_sound: BounceSoundType,
    pub mark_type: MarkType,
}

/// `makeExplosion` plan (`effects.ts`). Sprite explosions carry the
/// `rand % 360` rotation with a zero axis; model explosions carry the
/// rotated axis with zero rotation.
#[derive(Clone, Debug, PartialEq)]
pub struct ExplosionPlan {
    pub start: i32,
    pub end: i32,
    pub kind: &'static str,
    pub rotation: f32,
    pub axis: Axis,
    pub origin: Vec3,
    pub old_origin: Vec3,
    pub color: Vec4,
    pub shader_time: f64,
    pub light: f64,
    pub light_color: Vec3,
}

/// Spawn-effect custom shader in `spawnEffect`: only baseq3 sets one.
pub fn spawn_custom_shader(variant: &EffectMediaVariant) -> Option<SceneShader> {
    match variant {
        EffectMediaVariant::BaseQ3 {
            teleport_effect_shader,
        } => teleport_effect_shader.clone(),
        EffectMediaVariant::MissionPack { .. } => None,
    }
}

/// `ClientEffects` live state machine.
#[derive(Debug)]
pub struct ClientEffects {
    pub options: EffectOptions,
    pub time: i32,
    smoke_seed: i32,
    last_score_z: f64,
}

impl ClientEffects {
    pub fn new(options: EffectOptions, time: i32) -> Self {
        Self {
            options,
            time,
            smoke_seed: SMOKE_SEED,
            last_score_z: 0.0,
        }
    }

    /// Validated 15-bit VM rand step.
    pub fn rand<H: EffectImportsHost>(&mut self, host: &mut H) -> Result<i32, String> {
        let value = host.random_integer();
        if !(0..=MAX_RAND).contains(&value) {
            return Err("cgame rand() must return a 15-bit integer".to_string());
        }
        Ok(value)
    }

    pub fn random<H: EffectImportsHost>(&mut self, host: &mut H) -> Result<f64, String> {
        Ok(random_from_rand(self.rand(host)?))
    }

    pub fn crandom<H: EffectImportsHost>(&mut self, host: &mut H) -> Result<f64, String> {
        Ok(crandom_from(self.random(host)?))
    }

    /// Smoke rotation from the qRandom stream (360-degree span).
    pub fn smoke_rotation(&mut self) -> f64 {
        let step = q_random(self.smoke_seed);
        self.smoke_seed = step.seed;
        f(step.value * SMOKE_ANGLE_SPAN)
    }

    /// Bubble count along a trail (`spacing` divisor gate), walked with
    /// the `i < length` float loop of `bubbleTrail`.
    pub fn bubble_count(&self, spacing: f64, length: f64, first: i32) -> Result<i32, String> {
        if self.options.no_projectile_trail {
            return Ok(0);
        }
        if !spacing.is_finite() || (spacing as i32) < 1 || spacing > 2147483647.0 {
            return Err("Bubble spacing must have a positive integer divisor".to_string());
        }
        let mut index = first as f64;
        let mut count = 0i32;
        while index < length {
            count = count.wrapping_add(1);
            index = quake_core::numeric::qvm_float_to_int(f(f(index) + spacing)) as f64;
        }
        Ok(count)
    }

    /// Bubble end time for one bubble.
    pub fn bubble_end<H: EffectImportsHost>(&mut self, host: &mut H) -> Result<i32, String> {
        let unit = self.random(host)?;
        Ok(bubble_end_time(self.time, unit))
    }

    /// Bubble drift delta for one bubble (three crandom draws).
    pub fn bubble_delta<H: EffectImportsHost>(&mut self, host: &mut H) -> Result<Vec3, String> {
        let crandoms = [
            self.crandom(host)?,
            self.crandom(host)?,
            self.crandom(host)?,
        ];
        Ok(bubble_drift(crandoms))
    }

    /// Smoke plan: fade-in aware life rate.
    pub fn smoke_plan(&self, start: i32, fade_in: i32, duration: f64) -> EffectPlan {
        let end = smoke_end_time(start, duration);
        let rate_start = if fade_in > start { fade_in } else { start };
        EffectPlan {
            start,
            end,
            life_rate: life_rate(rate_start, end),
            kind: "move-scale-fade",
        }
    }

    /// `smokePuff` timing in `effects.ts` from its options record.
    pub fn smoke_puff_plan(&self, options: &SmokePuffOptions) -> EffectPlan {
        self.smoke_plan(options.start_time, options.fade_in_time, options.duration)
    }

    /// Spawn-effect Z offset by product.
    pub fn spawn_z(&self, missionpack: bool) -> f64 {
        spawn_z_offset(missionpack)
    }

    /// Explosion start with rand jitter (`& 63`).
    pub fn explosion_start<H: EffectImportsHost>(&mut self, host: &mut H) -> Result<i32, String> {
        let rand = self.rand(host)?;
        Ok(explosion_start(self.time, rand))
    }

    /// Gib launch count (head + 9 fragments when gibs enabled).
    pub fn gib_count(&self) -> i32 {
        if !self.options.blood {
            0
        } else if self.options.gibs {
            10
        } else {
            1
        }
    }

    /// Big-explode debris count.
    pub fn explode_count(&self) -> i32 {
        if self.options.blood {
            5
        } else {
            0
        }
    }

    /// Score-plum spawn Z (snaps to `origin - 20` inside the ±20 band).
    pub fn score_plum_z(&mut self, origin_z: f64) -> f64 {
        let z = f(origin_z);
        let last = self.last_score_z;
        let base = if z >= f(last - 20.0) && z <= f(last + 20.0) {
            f(z - 20.0)
        } else {
            z
        };
        self.last_score_z = z;
        base
    }

    /// Hit-sound index from `rand & 3` (0-1 → first, 2 → second).
    pub fn hit_sound_choice<H: EffectImportsHost>(
        &mut self,
        host: &mut H,
    ) -> Result<usize, String> {
        let choice = self.rand(host)? & 3;
        Ok(if choice < 2 {
            0
        } else if choice == 2 {
            1
        } else {
            2
        })
    }

    /// Hit sound from `hitSound`, drawing one rand step.
    pub fn hit_sound<H: EffectImportsHost>(
        &mut self,
        host: &mut H,
        sounds: &[i32; 3],
    ) -> Result<i32, String> {
        Ok(hit_sound(sounds, self.hit_sound_choice(host)?))
    }

    /// `obeliskPain`/`invulnerabilityImpact` sound (`startSound` at
    /// entity 1023, channel 5, with a `hitSound` pick).
    pub fn mission_sound<H: EffectImportsHost>(
        &mut self,
        host: &mut H,
        origin: Vec3,
        sounds: &[i32; 3],
    ) -> Result<(), String> {
        let sound = self.hit_sound(host, sounds)?;
        host.start_sound(
            [origin.x as f64, origin.y as f64, origin.z as f64],
            MISSION_SOUND_ENTITY,
            MISSION_SOUND_CHANNEL,
            sound,
        );
        Ok(())
    }

    /// `invulnerabilityJuiced` sound: the direct handle, no rand draw.
    pub fn mission_direct_sound<H: EffectImportsHost>(
        &mut self,
        host: &mut H,
        origin: Vec3,
        sound: i32,
    ) {
        host.start_sound(
            [origin.x as f64, origin.y as f64, origin.z as f64],
            MISSION_SOUND_ENTITY,
            MISSION_SOUND_CHANNEL,
            sound,
        );
    }

    /// `gibPlayer` head draw: skull when `(rand & 1) !== 0`.
    pub fn gib_head_choice<H: EffectImportsHost>(&mut self, host: &mut H) -> Result<bool, String> {
        Ok(gib_head_is_skull(self.rand(host)?))
    }

    /// One gib launch velocity (three crandom draws). In `gibPlayer` the
    /// head velocity is drawn before the head-choice draw.
    pub fn gib_velocity_draw<H: EffectImportsHost>(
        &mut self,
        host: &mut H,
    ) -> Result<Vec3, String> {
        let crandoms = [
            self.crandom(host)?,
            self.crandom(host)?,
            self.crandom(host)?,
        ];
        Ok(gib_velocity(crandoms))
    }

    /// The five `bigExplode` debris velocities (three crandom draws each).
    pub fn big_explode_velocities<H: EffectImportsHost>(
        &mut self,
        host: &mut H,
    ) -> Result<[Vec3; 5], String> {
        let mut velocities = [Vec3::default(); 5];
        for (index, scale) in BIG_EXPLODE_SCALES.iter().enumerate() {
            let crandoms = [
                self.crandom(host)?,
                self.crandom(host)?,
                self.crandom(host)?,
            ];
            velocities[index] = big_explode_velocity(crandoms, *scale);
        }
        Ok(velocities)
    }

    /// Bleed rotation (`rand % 360`).
    pub fn bleed_rotation<H: EffectImportsHost>(&mut self, host: &mut H) -> Result<f32, String> {
        Ok(rand_rotation(self.rand(host)?))
    }

    /// `launchGib` timing and bounce/mark record (one random draw).
    pub fn gib_launch_plan<H: EffectImportsHost>(
        &mut self,
        host: &mut H,
    ) -> Result<GibLaunchPlan, String> {
        let unit = self.random(host)?;
        Ok(GibLaunchPlan {
            start: self.time,
            end: gib_end_time(self.time, unit),
            bounce_factor: GIB_BOUNCE,
            bounce_sound: BounceSoundType::Blood,
            mark_type: MarkType::Blood,
        })
    }

    /// `launchExplode` timing and bounce/mark record (one random draw).
    pub fn explode_launch_plan<H: EffectImportsHost>(
        &mut self,
        host: &mut H,
    ) -> Result<GibLaunchPlan, String> {
        let unit = self.random(host)?;
        Ok(GibLaunchPlan {
            start: self.time,
            end: launch_explode_end_time(self.time, unit),
            bounce_factor: EXPLODE_BOUNCE,
            bounce_sound: BounceSoundType::Brass,
            mark_type: MarkType::None,
        })
    }

    /// `spawnEffect` timing (`fade-rgb`, 500 ms).
    pub fn spawn_plan(&self) -> EffectPlan {
        let end = spawn_end_time(self.time);
        EffectPlan {
            start: self.time,
            end,
            life_rate: life_rate(self.time, end),
            kind: "fade-rgb",
        }
    }

    /// `bleedAt` timing (`explosion`, 500 ms; no lifeRate in `effects.ts`).
    pub fn bleed_plan(&self) -> EffectPlan {
        EffectPlan {
            start: self.time,
            end: timed_end(self.time, BLEED_DURATION),
            life_rate: 0.0,
            kind: "explosion",
        }
    }

    /// `scorePlum` timing (`score-plum`, 4000 ms).
    pub fn score_plum_plan(&self) -> EffectPlan {
        let end = timed_end(self.time, SCORE_PLUM_DURATION);
        EffectPlan {
            start: self.time,
            end,
            life_rate: life_rate(self.time, end),
            kind: "score-plum",
        }
    }

    /// `lightningBoltBeam` timing (`show-ref-entity`, 50 ms).
    pub fn lightning_plan(&self) -> EffectPlan {
        EffectPlan {
            start: self.time,
            end: timed_end(self.time, LIGHTNING_DURATION),
            life_rate: 0.0,
            kind: "show-ref-entity",
        }
    }

    /// `kamikazeEffect` timing (`kamikaze`, 3000 ms).
    pub fn kamikaze_plan(&self) -> EffectPlan {
        let end = timed_end(self.time, KAMIKAZE_DURATION);
        EffectPlan {
            start: self.time,
            end,
            life_rate: life_rate(self.time, end),
            kind: "kamikaze",
        }
    }

    /// `invulnerabilityImpact` timing (`invul-impact`, 1000 ms).
    pub fn invul_impact_plan(&self) -> EffectPlan {
        let end = timed_end(self.time, INVUL_IMPACT_DURATION);
        EffectPlan {
            start: self.time,
            end,
            life_rate: life_rate(self.time, end),
            kind: "invul-impact",
        }
    }

    /// `invulnerabilityJuiced` timing (`invul-juiced`, 10000 ms).
    pub fn invul_juiced_plan(&self) -> EffectPlan {
        let end = timed_end(self.time, INVUL_JUICED_DURATION);
        EffectPlan {
            start: self.time,
            end,
            life_rate: life_rate(self.time, end),
            kind: "invul-juiced",
        }
    }

    /// `makeExplosion` plan (validation first, then the jitter draw,
    /// then the sprite-rotation / model-angle draw when present).
    pub fn explosion_plan<H: EffectImportsHost>(
        &mut self,
        host: &mut H,
        options: &ExplosionOptions,
    ) -> Result<ExplosionPlan, String> {
        let duration = validate_explosion(
            options.duration,
            options.sprite,
            options.direction.is_some(),
        )?;
        let start = self.explosion_start(host)?;
        let end = timed_end(start, duration);
        let color = Vec4 {
            x: 1.0,
            y: 1.0,
            z: 1.0,
            w: 0.0,
        };
        if options.sprite {
            let direction = options.direction.unwrap();
            let rotation = rand_rotation(self.rand(host)?);
            let origin = sprite_explosion_origin(direction, options.origin);
            return Ok(ExplosionPlan {
                start,
                end,
                kind: "sprite-explosion",
                rotation,
                axis: Axis::default(),
                origin,
                old_origin: origin,
                color,
                shader_time: seconds(start),
                light: 0.0,
                light_color: Vec3::default(),
            });
        }
        let axis = match options.direction {
            None => identity_axis(),
            Some(forward) => {
                let angle = rand_rotation(self.rand(host)?);
                explosion_axis(Some(forward), angle)
            }
        };
        Ok(ExplosionPlan {
            start,
            end,
            kind: "explosion",
            rotation: 0.0,
            axis,
            origin: options.origin,
            old_origin: options.origin,
            color,
            shader_time: seconds(start),
            light: 0.0,
            light_color: Vec3::default(),
        })
    }

    /// `obeliskExplode`: a sprite explosion at z + 64 with the dish
    /// flash model, 600 ms, light 300 colored `(1, 0.75, 0)`.
    pub fn obelisk_explode<H: EffectImportsHost>(
        &mut self,
        host: &mut H,
        origin: Vec3,
        model: SceneModel,
        shader: Option<SceneShader>,
    ) -> Result<ExplosionPlan, String> {
        let options = ExplosionOptions {
            origin: obelisk_explode_origin(origin),
            direction: Some(Vec3::default()),
            model,
            shader,
            duration: OBELISK_DURATION as f64,
            sprite: true,
        };
        let mut plan = self.explosion_plan(host, &options)?;
        plan.light = OBELISK_LIGHT;
        plan.light_color = obelisk_light_color();
        Ok(plan)
    }
}
