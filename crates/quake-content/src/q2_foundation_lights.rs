// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 foundation transient effects + shadow lights. Pure core of
//! `src/content/q2/foundation/effect-resources.ts`, `shadow-lights.ts`.

use crate::q2_entities::{integer_field, number_field, Q2SpawnFields};

/// Shadow light render flag: 1<<14.
pub const SHADOW_RENDER_FLAG: i32 = 1 << 14;
/// Shadow light default color.
pub const SHADOW_DEFAULT_COLOR: [f64; 3] = [1.0, 1.0, 1.0];
/// Shadow light cone default angle (degrees).
pub const SHADOW_CONE_ANGLE: f64 = 45.0;
/// Shadow light intensity default.
pub const SHADOW_INTENSITY_DEFAULT: f64 = 1.0;
/// Shadow light style default.
pub const SHADOW_STYLE_DEFAULT: i32 = -1;
/// Transient models.
pub const TRANSIENT_MODELS: [(&str, &str); 8] = [
    ("cable", "models/ctf/segment/tris.md2"),
    ("parasite", "models/monsters/parasite/segment/tris.md2"),
    ("explosion", "models/objects/explode/tris.md2"),
    ("flash", "models/objects/flash/tris.md2"),
    ("rocketExplosion", "models/objects/r_explode/tris.md2"),
    ("smoke", "models/objects/smoke/tris.md2"),
    ("lightning", "models/proj/lightning/tris.md2"),
    ("bfgExplosion", "sprites/s_bfg2.sp2"),
];
/// Transient sounds.
pub const TRANSIENT_SOUNDS: [&str; 14] = [
    "world/ric1.wav",
    "world/ric2.wav",
    "world/ric3.wav",
    "weapons/lashit.wav",
    "world/spark5.wav",
    "world/spark6.wav",
    "world/spark7.wav",
    "weapons/railgf1a.wav",
    "weapons/rocklx1a.wav",
    "weapons/grenlx1a.wav",
    "weapons/xpld_wat.wav",
    "player/land1.wav",
    "player/fall2.wav",
    "player/fall1.wav",
];
/// Rogue transient sounds.
pub const ROGUE_TRANSIENT_SOUNDS: [&str; 2] = ["weapons/tesla.wav", "weapons/disrupthit.wav"];

/// Unpack skin color (0 -> white).
pub fn shadow_color(skin: u32) -> [f64; 3] {
    if skin == 0 {
        SHADOW_DEFAULT_COLOR
    } else {
        [
            ((skin >> 24) & 0xff) as f64 / 255.0,
            ((skin >> 16) & 0xff) as f64 / 255.0,
            ((skin >> 8) & 0xff) as f64 / 255.0,
        ]
    }
}
/// Shadow visibility from server flags.
pub fn shadow_visible(server_flags: i32) -> bool {
    (server_flags & 1) == 0
}
/// Cone cos half-angle: cos(angle degrees).
pub fn shadow_cone_cos(angle_degrees: f64) -> f64 {
    (angle_degrees * std::f64::consts::PI / 180.0).cos()
}
/// Transient model lookup.
pub fn transient_model(name: &str) -> Option<&'static str> {
    TRANSIENT_MODELS
        .iter()
        .find(|entry| entry.0 == name)
        .map(|entry| entry.1)
}

// ---------------------------------------------------------------------------
// Shadow-light live emit state (`foundation/shadow-lights.ts`).
// Pure spawn/use/emit descriptors; host writes bodies, links entities,
// and emits the `dynamic-light` event.
// ---------------------------------------------------------------------------

/// `Q2ShadowLightState` cone (`direction` + `cosHalfAngle`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShadowCone {
    pub direction: [f64; 3],
    pub cos_half_angle: f64,
}

/// `Q2ShadowLightState` live emit state (`emitQ2ShadowLight` payload).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q2ShadowLightState {
    pub actor: u32,
    pub origin: [f64; 3],
    pub color: [f64; 3],
    pub visible: bool,
    pub radius: f64,
    pub intensity: f64,
    pub resolution: i32,
    pub fade_start: f64,
    pub fade_end: f64,
    pub lightstyle: i32,
    pub cone: Option<ShadowCone>,
}

/// `spawnQ2ShadowLight` plan: `shadowlightradius > 0` stamps render flags,
/// zeroes bounds, and links; `targetname` installs the use; spawnflag 1
/// toggles visibility.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShadowLightSpawn {
    pub render_flags: Option<i32>,
    pub zero_bounds: bool,
    pub has_use: bool,
    pub server_flags: i32,
    pub visible: bool,
}

/// `spawnQ2ShadowLight` decision over spawn fields.
pub fn spawn_q2_shadow_light_plan(
    radius: f64,
    targetname_empty: bool,
    spawnflags: i32,
    server_flags: i32,
) -> ShadowLightSpawn {
    let server_flags = if (spawnflags & 1) != 0 {
        server_flags ^ 1
    } else {
        server_flags
    };
    ShadowLightSpawn {
        render_flags: if radius > 0.0 {
            Some(SHADOW_RENDER_FLAG)
        } else {
            None
        },
        zero_bounds: radius > 0.0,
        has_use: !targetname_empty,
        server_flags,
        visible: shadow_visible(server_flags),
    }
}

/// `dynamic_light_use` plan: toggles flag 1 and re-emits.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DynamicLightUsePlan {
    pub server_flags: i32,
    pub visible: bool,
}

pub fn dynamic_light_use_plan(server_flags: i32) -> DynamicLightUsePlan {
    let server_flags = server_flags ^ 1;
    DynamicLightUsePlan {
        server_flags,
        visible: shadow_visible(server_flags),
    }
}

/// `normalize3OrZero(sub3(target_origin, origin))` direction (zero stays
/// zero). Computed on the f32 `Vec3` pipeline (`Math.fround` per operation
/// in TS), then widened.
pub fn shadow_cone_direction(origin: [f64; 3], target_origin: [f64; 3]) -> [f64; 3] {
    let direction = quake_core::math::normalize3_or_zero(quake_core::math::sub3(
        quake_contracts::math::Vec3 {
            x: target_origin[0] as f32,
            y: target_origin[1] as f32,
            z: target_origin[2] as f32,
        },
        quake_contracts::math::Vec3 {
            x: origin[0] as f32,
            y: origin[1] as f32,
            z: origin[2] as f32,
        },
    ));
    [direction.x as f64, direction.y as f64, direction.z as f64]
}

/// `emitQ2ShadowLight` state builder. `style_override` is the style from
/// `shadowlightstyletarget` when it resolves; otherwise `style_field`
/// (default -1). `target_origin` is `None` when `entity.target` is empty
/// or unresolved (no cone). `angle_degrees` is `shadowlightconeangle`
/// (default 45).
pub fn emit_q2_shadow_light_state(
    actor: u32,
    origin: [f64; 3],
    packed_skin: u32,
    server_flags: i32,
    radius: f64,
    intensity: f64,
    resolution: i32,
    fade_start: f64,
    fade_end: f64,
    style_override: Option<i32>,
    style_field: i32,
    target_origin: Option<[f64; 3]>,
    angle_degrees: f64,
) -> Q2ShadowLightState {
    let cone = target_origin.map(|target| ShadowCone {
        direction: shadow_cone_direction(origin, target),
        cos_half_angle: shadow_cone_cos(angle_degrees),
    });
    Q2ShadowLightState {
        actor,
        origin,
        color: shadow_color(packed_skin),
        visible: shadow_visible(server_flags),
        radius,
        intensity,
        resolution,
        fade_start,
        fade_end,
        lightstyle: style_override.unwrap_or(style_field),
        cone,
    }
}

/// `emitQ2ShadowLights` filter: every `dynamic_light` entity emits.
pub fn is_shadow_light(classname: &str) -> bool {
    classname == "dynamic_light"
}

/// Intensity default (`shadowlightintensity` defaults to 1 when absent).
pub fn shadow_intensity(authored: f64) -> f64 {
    if authored != 0.0 {
        authored
    } else {
        SHADOW_INTENSITY_DEFAULT
    }
}

/// Lightstyle default (`shadowlightstyle` defaults to -1 when absent).
pub fn shadow_style_field(authored: Option<i32>) -> i32 {
    authored.unwrap_or(SHADOW_STYLE_DEFAULT)
}

// ---------------------------------------------------------------------------
// Shadow-light execution (`foundation/shadow-lights.ts`): field-driven
// `spawnQ2ShadowLight` / `dynamic_light_use` / `emitQ2ShadowLight` /
// `emitQ2ShadowLights`. Pure: the host applies render flags, body writes,
// links, the use install, and the `dynamic-light` emit itself.
// ---------------------------------------------------------------------------

/// Entity view read by shadow-light execution: the `Q2Entity` fields plus
/// body origin the TS reads via `game.body(entity).origin`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShadowLightEntity<'a> {
    pub actor: u32,
    pub classname: &'a str,
    pub target: &'a str,
    pub targetname: &'a str,
    pub spawnflags: i32,
    pub server_flags: i32,
    pub skin: i32,
    pub style: i32,
    pub origin: [f64; 3],
    pub spawn: &'a Q2SpawnFields,
}

/// `spawnQ2ShadowLight` result: when `shadowlightradius > 0` the host
/// assigns `render_flags`, writes zero bounds, and links; `has_use`
/// installs `dynamic_light_use`; `server_flags`/`visible` are the stored
/// post-spawn values.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShadowLightSpawnExec {
    pub render_flags: Option<i32>,
    pub zero_bounds: bool,
    pub link: bool,
    pub has_use: bool,
    pub server_flags: i32,
    pub visible: bool,
}

/// `spawnQ2ShadowLight`: radius gate from spawn fields, use from a
/// non-empty targetname, spawnflag 1 toggles visibility.
pub fn spawn_q2_shadow_light(entity: &ShadowLightEntity) -> ShadowLightSpawnExec {
    let active = number_field(entity.spawn, "shadowlightradius", 0.0) > 0.0;
    let server_flags = if (entity.spawnflags & 1) != 0 {
        entity.server_flags ^ 1
    } else {
        entity.server_flags
    };
    ShadowLightSpawnExec {
        render_flags: if active {
            Some(SHADOW_RENDER_FLAG)
        } else {
            None
        },
        zero_bounds: active,
        link: active,
        has_use: !entity.targetname.is_empty(),
        server_flags,
        visible: shadow_visible(server_flags),
    }
}

/// `emitQ2ShadowLight`: resolves the cone target (first entity whose
/// targetname matches `target`; empty target means no lookup) and the
/// `shadowlightstyletarget` style entity (absent key means no lookup; a
/// present key still searches, even for `""`), parses the radius /
/// intensity / resolution / fade / style / cone-angle fields with their TS
/// fallbacks, and builds the `dynamic-light` payload.
pub fn emit_q2_shadow_light(
    entity: &ShadowLightEntity,
    entities: &[ShadowLightEntity],
) -> Q2ShadowLightState {
    let target = if entity.target.is_empty() {
        None
    } else {
        entities.iter().find(|c| c.targetname == entity.target)
    };
    let style = match entity.spawn.get("shadowlightstyletarget") {
        None => None,
        Some(name) => entities.iter().find(|c| c.targetname == name),
    };
    let lightstyle = match style {
        Some(found) => found.style,
        None => integer_field(entity.spawn, "shadowlightstyle", SHADOW_STYLE_DEFAULT),
    };
    let cone = target.map(|found| ShadowCone {
        direction: shadow_cone_direction(entity.origin, found.origin),
        cos_half_angle: shadow_cone_cos(number_field(
            entity.spawn,
            "shadowlightconeangle",
            SHADOW_CONE_ANGLE,
        )),
    });
    Q2ShadowLightState {
        actor: entity.actor,
        origin: entity.origin,
        color: shadow_color(entity.skin as u32),
        visible: shadow_visible(entity.server_flags),
        radius: number_field(entity.spawn, "shadowlightradius", 0.0),
        intensity: number_field(entity.spawn, "shadowlightintensity", SHADOW_INTENSITY_DEFAULT),
        resolution: integer_field(entity.spawn, "shadowlightresolution", 0),
        fade_start: number_field(entity.spawn, "shadowlightstartfadedistance", 0.0),
        fade_end: number_field(entity.spawn, "shadowlightendfadedistance", 0.0),
        lightstyle,
        cone,
    }
}

/// `dynamic_light_use` result: toggled stored flags/visibility plus the
/// re-emitted `dynamic-light` payload.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DynamicLightUseExec {
    pub server_flags: i32,
    pub visible: bool,
    pub emitted: Q2ShadowLightState,
}

/// `dynamic_light_use`: toggles flag 1, recomputes visibility, then emits.
/// Candidate reads in the emit (targetname/origin/style) are unaffected by
/// the toggle, so `entities` may still hold the pre-toggle self view.
/// The TS `other`/`activator` parameters are unused.
pub fn dynamic_light_use(
    entity: &ShadowLightEntity,
    entities: &[ShadowLightEntity],
) -> DynamicLightUseExec {
    let plan = dynamic_light_use_plan(entity.server_flags);
    let mut toggled = *entity;
    toggled.server_flags = plan.server_flags;
    DynamicLightUseExec {
        server_flags: plan.server_flags,
        visible: plan.visible,
        emitted: emit_q2_shadow_light(&toggled, entities),
    }
}

/// `emitQ2ShadowLights`: emit every `dynamic_light` entity, in order.
pub fn emit_q2_shadow_lights(entities: &[ShadowLightEntity]) -> Vec<Q2ShadowLightState> {
    entities
        .iter()
        .filter(|entity| is_shadow_light(entity.classname))
        .map(|entity| emit_q2_shadow_light(entity, entities))
        .collect()
}

#[cfg(test)]
mod q2_foundation_lights_tests {
    use super::*;

    #[test]
    fn tables() {
        assert_eq!(SHADOW_RENDER_FLAG, 16384);
        assert_eq!(TRANSIENT_MODELS.len(), 8);
        assert_eq!(TRANSIENT_SOUNDS.len(), 14);
        assert_eq!(ROGUE_TRANSIENT_SOUNDS.len(), 2);
        assert_eq!(
            transient_model("smoke"),
            Some("models/objects/smoke/tris.md2")
        );
        assert_eq!(transient_model("missing"), None);
        assert_eq!(TRANSIENT_SOUNDS[0], "world/ric1.wav");
        assert_eq!(TRANSIENT_SOUNDS[13], "player/fall1.wav");
    }

    #[test]
    fn shadow() {
        assert_eq!(shadow_color(0), [1.0, 1.0, 1.0]);
        let color = shadow_color(0xff8000ff);
        assert_eq!(color[0], 1.0);
        assert_eq!(color[1], 128.0 / 255.0);
        assert_eq!(color[2], 0.0);
        assert!(shadow_visible(0));
        assert!(!shadow_visible(1));
        assert!((shadow_cone_cos(45.0) - std::f64::consts::FRAC_1_SQRT_2).abs() < 1e-12);
        assert_eq!(shadow_cone_cos(0.0), 1.0);
    }
}
