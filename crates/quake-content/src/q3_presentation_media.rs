// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 presentation media kernels. Pure core of
//! `src/content/q3/presentation/character-resources.ts` (CG_RegisterSounds)
//! and the UI model painter math of `ui-adapters.ts`.

pub const SELECT_SOUND: &str = "sound/weapons/change.wav";
pub const GIB_SOUND: &str = "sound/player/gibsplt1.wav";
pub const TELE_IN_SOUND: &str = "sound/world/telein.wav";
pub const TELE_OUT_SOUND: &str = "sound/world/teleout.wav";
pub const RESPAWN_SOUND: &str = "sound/items/respawn1.wav";
pub const LAND_SOUND: &str = "sound/player/land1.wav";
pub const WATR_IN_SOUND: &str = "sound/player/watr_in.wav";
pub const WATR_OUT_SOUND: &str = "sound/player/watr_out.wav";
pub const WATR_UN_SOUND: &str = "sound/player/watr_un.wav";
pub const JUMPPAD_SOUND: &str = "sound/world/jumppad.wav";

/// Footstep surface paths in registration order.
pub const FOOTSTEP_PATHS: &[(&str, &str)] = &[
    ("normal", "step"),
    ("boot", "boot"),
    ("flesh", "flesh"),
    ("mech", "mech"),
    ("energy", "energy"),
    ("splash", "splash"),
    ("metal", "clank"),
];

pub const RF_MINLIGHT: i32 = 1;
pub const RF_THIRD_PERSON: i32 = 2;
pub const RF_FIRST_PERSON: i32 = 4;
pub const RF_DEPTHHACK: i32 = 8;
pub const RF_NOSHADOW: i32 = 64;
pub const RF_LIGHTING_ORIGIN: i32 = 128;
pub const RF_SHADOW_PLANE: i32 = 256;
pub const RDF_NOWORLDMODEL: i32 = 1;
pub const RDF_HYPERSPACE: i32 = 4;
/// UI painter entity origin divisor.
pub const PAINTER_ORIGIN_DIVISOR: f64 = 0.268;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Custom sound fallback: missionpack team games default to james.
pub fn custom_sound_fallback(missionpack: bool, team_game: bool) -> &'static str {
    if missionpack && team_game {
        "james"
    } else {
        "sarge"
    }
}

/// UI model painter origin: distance from the model height, centered
/// horizontally, negated half-height vertically.
pub fn painter_origin(
    bounds_min_y: f64,
    bounds_max_y: f64,
    bounds_min_z: f64,
    bounds_max_z: f64,
) -> [f64; 3] {
    let length = f(0.5 * f(bounds_max_z - bounds_min_z));
    [
        f(length / f(PAINTER_ORIGIN_DIVISOR)),
        f(0.5 * f(bounds_min_y + bounds_max_y)),
        f(-0.5 * f(bounds_min_z + bounds_max_z)),
    ]
}

#[cfg(test)]
mod q3_presentation_media_tests {
    use super::*;

    #[test]
    fn sounds() {
        assert_eq!(SELECT_SOUND, "sound/weapons/change.wav");
        assert_eq!(GIB_SOUND, "sound/player/gibsplt1.wav");
        assert_eq!(TELE_IN_SOUND, "sound/world/telein.wav");
        assert_eq!(TELE_OUT_SOUND, "sound/world/teleout.wav");
        assert_eq!(RESPAWN_SOUND, "sound/items/respawn1.wav");
        assert_eq!(LAND_SOUND, "sound/player/land1.wav");
        assert_eq!(JUMPPAD_SOUND, "sound/world/jumppad.wav");
        assert_eq!(FOOTSTEP_PATHS.len(), 7);
        assert_eq!(FOOTSTEP_PATHS[6], ("metal", "clank"));
        assert_eq!(custom_sound_fallback(true, true), "james");
        assert_eq!(custom_sound_fallback(true, false), "sarge");
        assert_eq!(custom_sound_fallback(false, true), "sarge");
    }

    #[test]
    fn painter() {
        assert_eq!(RF_NOSHADOW, 64);
        assert_eq!(RF_LIGHTING_ORIGIN, 128);
        assert_eq!(RF_MINLIGHT, 1);
        assert_eq!(RDF_NOWORLDMODEL, 1);
        assert_eq!(RDF_HYPERSPACE, 4);
        let origin = painter_origin(-10.0, 10.0, -20.0, 20.0);
        assert_eq!(origin[1], 0.0);
        assert_eq!(origin[2], 0.0);
        assert!((origin[0] - f(20.0 / f(0.268))).abs() < 1e-9);
    }
}
