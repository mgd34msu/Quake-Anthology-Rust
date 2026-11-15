// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 foundation transient effects + shadow lights. Pure core of
//! `src/content/q2/foundation/effect-resources.ts`, `shadow-lights.ts`.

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
