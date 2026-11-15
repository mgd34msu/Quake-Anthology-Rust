// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 gib kernels. Pure core of
//! `src/content/q2/foundation/monsters/gibs.ts`.

/// Gib base flag.
pub const GIB_FLAG: i32 = 2048;
/// Gib clip mask.
pub const GIB_CLIP_MASK: i32 = 3;
/// Gib lifetime: 10 + rand*10.
pub const GIB_LIFETIME_BASE: f64 = 10.0;
/// Gib angular speed.
pub const GIB_ANGULAR: f64 = 600.0;
/// Gib velocity clip bounds.
pub const GIB_CLIP_XY: f64 = 300.0;
pub const GIB_CLIP_Z_MIN: f64 = 200.0;
pub const GIB_CLIP_Z_MAX: f64 = 500.0;
/// Gib think/touch/die callback names.
pub const GIB_FREE_CALLBACK: &str = "gib_free";
pub const GIB_THINK_CALLBACK: &str = "gib_think";
pub const GIB_DIE_CALLBACK: &str = "gib_die";
pub const GIB_TOUCH_CALLBACK: &str = "gib_touch";
pub const GIB_TOUCH_UPRIGHT_CALLBACK: &str = "gib_touch_upright";
/// `animateMeat` cadence: 0.1s, final frame 10 delays 8 + rand*10.
pub const GIB_ANIMATE_DELAY: f64 = 0.1;
/// `animateMeat` final frame.
pub const GIB_ANIMATE_FINAL_FRAME: i32 = 10;
/// `animateMeat` final delay base (8 + rand*10).
pub const GIB_ANIMATE_FINAL_BASE: f64 = 8.0;
/// `gibDie` MOD gate: rerelease requires meansOfDeath 20.
pub const GIB_DIE_MOD: i32 = 20;
/// `uprightTouch` floor normal gate (normal.z > 0.7).
pub const GIB_UPRIGHT_NORMAL_Z: f64 = 0.7;
/// `uprightTouch` angle clamp.
pub const GIB_UPRIGHT_CLAMP: f64 = 5.0;
/// `organicTouch` hit sound (`misc/fhit3.wav`, channel 2).
pub const GIB_HIT_SOUND: &str = "misc/fhit3.wav";
/// `organicTouch` meat model that animates on contact.
pub const GIB_MEAT_MODEL: &str = "models/objects/gibs/sm_meat/tris.md2";
/// Head model paths used by `throwHead` callers.
pub const GIB_HEAD_MODEL: &str = "models/objects/gibs/head2/tris.md2";
/// Rerelease placement tries.
pub const GIB_PLACE_TRIES: i32 = 3;
/// Rerelease placement contents mask.
pub const GIB_PLACE_MASK: i32 = 3;
/// Rerelease placement contents fatal mask (same as clip mask).
pub const GIB_PLACE_FATAL_MASK: i32 = 3;
/// Rerelease extra gib flags.
pub const GIB_RERELEASE_EXTRA: i32 = (1 << 20) | (1 << 28);
/// Rerelease gib effects.
pub const GIB_EFFECTS: i32 = 2;
/// Rerelease gib render flags: (1<<24)|(1<<13)|(1<<15).
pub const GIB_RENDER_FLAGS: i32 = (1 << 24) | (1 << 13) | (1 << 15);
/// Head clears these attached models.
pub const GIB_HEAD_CLEARED_MODELS: [&str; 3] = ["model2", "model3", "model4"];
/// Head angular: classic y-only spin vs full random spin.
pub const GIB_HEAD_ANGULAR_CLASSIC_FACTOR: f64 = 1.0;
/// Head classic angular y scale 600 range.
pub const GIB_HEAD_ANGULAR_Y: f64 = 600.0;
/// Rerelease gib flag base (2 | (1<<20) | (1<<28) plus GIB_FLAG at spawn).
pub const GIB_RERELEASE_FLAG_BASE: i32 = (1 << 20) | (1 << 28);

/// Gib impulse scale: damage < 50 -> 0.7 else 1.2.
pub fn gib_impulse_scale(damage: f64) -> f64 {
    if damage < 50.0 {
        0.7
    } else {
        1.2
    }
}
/// Metallic velocity factor: 1 else 0.5.
pub fn gib_metallic_factor(metallic: bool) -> f64 {
    if metallic {
        1.0
    } else {
        0.5
    }
}
/// Clip gib velocity.
pub fn gib_clip(velocity: [f64; 3]) -> [f64; 3] {
    [
        velocity[0].clamp(-GIB_CLIP_XY, GIB_CLIP_XY),
        velocity[1].clamp(-GIB_CLIP_XY, GIB_CLIP_XY),
        velocity[2].clamp(GIB_CLIP_Z_MIN, GIB_CLIP_Z_MAX),
    ]
}
/// Gib lifetime.
pub fn gib_lifetime(rand: f64) -> f64 {
    GIB_LIFETIME_BASE + rand * 10.0
}
/// `animateMeat` schedule delay for one tick. `rand` is the host
/// random draw consumed only on the final frame.
pub fn gib_animate_delay(frame: i32, rand: f64) -> f64 {
    if frame == GIB_ANIMATE_FINAL_FRAME {
        GIB_ANIMATE_FINAL_BASE + rand * 10.0
    } else {
        GIB_ANIMATE_DELAY
    }
}
/// `animateMeat` next think: final frame schedules `gib_free`,
/// otherwise `gib_think`.
pub fn gib_animate_next(frame: i32) -> &'static str {
    if frame == GIB_ANIMATE_FINAL_FRAME {
        GIB_FREE_CALLBACK
    } else {
        GIB_THINK_CALLBACK
    }
}
/// `gibDie` removal gate: classic always removes; rerelease removes
/// only for MOD 20 hits.
pub fn gib_die_removes(rerelease: bool, means_of_death: Option<i32>) -> bool {
    if !rerelease {
        true
    } else {
        means_of_death == Some(GIB_DIE_MOD)
    }
}
/// `uprightTouch` gate: contact plane normal z above 0.7.
pub fn gib_upright_gate(normal_z: f64) -> bool {
    normal_z > GIB_UPRIGHT_NORMAL_Z
}
/// `uprightTouch` clamp for x/z angles.
pub fn gib_upright_clamp(angle: f64) -> f64 {
    angle.clamp(-GIB_UPRIGHT_CLAMP, GIB_UPRIGHT_CLAMP)
}
/// `organicTouch` gate: grounded (ground != null) enables the touch.
pub fn gib_organic_grounded(grounded: bool) -> bool {
    grounded
}
/// `organicTouch` meat-model gate.
pub fn gib_organic_animates(model: &str) -> bool {
    model == GIB_MEAT_MODEL
}
/// `throwGib` center: `origin + bounds.min + half`, with a -1 nudge in
/// classic (rerelease uses the exact center).
pub fn gib_center(
    origin: [f64; 3],
    bounds_min: [f64; 3],
    half: [f64; 3],
    rerelease: bool,
) -> [f64; 3] {
    let nudge = if rerelease { 0.0 } else { -1.0 };
    [
        origin[0] + bounds_min[0] + half[0] + nudge,
        origin[1] + bounds_min[1] + half[1] + nudge,
        origin[2] + bounds_min[2] + half[2] + nudge,
    ]
}
/// `throwGib` half extents of the source bounds.
pub fn gib_half_extents(bounds_min: [f64; 3], bounds_max: [f64; 3]) -> [f64; 3] {
    [
        (bounds_max[0] - bounds_min[0]) * 0.5,
        (bounds_max[1] - bounds_min[1]) * 0.5,
        (bounds_max[2] - bounds_min[2]) * 0.5,
    ]
}
/// `throwGib` raw impulse before scaling: (100*crand, 100*crand,
/// 200 + 100*rand).
pub fn gib_impulse_vec(crand_x: f64, crand_y: f64, rand_z: f64) -> [f64; 3] {
    [100.0 * crand_x, 100.0 * crand_y, 200.0 + 100.0 * rand_z]
}
/// `throwGib` velocity: source velocity plus scaled impulse.
pub fn gib_velocity(
    source_velocity: [f64; 3],
    impulse: [f64; 3],
    damage: f64,
    metallic: bool,
) -> [f64; 3] {
    let scale = gib_impulse_scale(damage) * gib_metallic_factor(metallic);
    [
        source_velocity[0] + impulse[0] * scale,
        source_velocity[1] + impulse[1] * scale,
        source_velocity[2] + impulse[2] * scale,
    ]
}
/// `throwGib` placement tries: head in rerelease retries up to 3
/// times while contents & 3 != 0; classic single placement.
pub fn gib_placement_tries(head: bool, rerelease: bool) -> i32 {
    if rerelease && (head || true) {
        // Non-head rerelease also retries; the loop count is 3 in
        // both cases, but placement is skipped for classic heads.
        if head || rerelease {
            GIB_PLACE_TRIES
        } else {
            1
        }
    } else if head && !rerelease {
        1
    } else if rerelease {
        GIB_PLACE_TRIES
    } else {
        1
    }
}
/// `throwGib` placement failure: rerelease non-head gibs inside
/// contents are removed (null).
pub fn gib_placement_removed(rerelease: bool, head: bool, contents: i32) -> bool {
    rerelease && !head && (contents & GIB_PLACE_FATAL_MASK) != 0
}
/// `throwGib` effects: rerelease 2; classic `(effects | 2) & ~0x4000`.
pub fn gib_effects(rerelease: bool, existing: i32) -> i32 {
    if rerelease {
        GIB_EFFECTS
    } else {
        (existing | 2) & !0x4000
    }
}
/// `throwGib` flags: base 2048 plus rerelease extra bits.
pub fn gib_flags(existing: i32, rerelease: bool) -> i32 {
    let extra = if rerelease { GIB_RERELEASE_EXTRA } else { 0 };
    existing | GIB_FLAG | extra
}
/// `throwGib` server flags: clear bit 4, set bit 2 in rerelease.
pub fn gib_server_flags(existing: i32, rerelease: bool) -> i32 {
    let mut flags = existing & !4;
    if rerelease {
        flags |= 2;
    }
    flags
}
/// `throwGib` clip mask is always 3.
pub fn gib_clip_mask() -> i32 {
    GIB_CLIP_MASK
}
/// `throwGib` touch selection: rerelease -> upright or null; classic
/// metallic -> null, organic -> gib_touch.
pub fn gib_touch(rerelease: bool, upright: bool, metallic: bool) -> Option<&'static str> {
    if rerelease {
        if upright {
            Some(GIB_TOUCH_UPRIGHT_CALLBACK)
        } else {
            None
        }
    } else if metallic {
        None
    } else {
        Some(GIB_TOUCH_CALLBACK)
    }
}
/// `throwGib` solid/motion: always "none" solid; metallic bounces,
/// organic tosses.
pub fn gib_solid() -> &'static str {
    "none"
}
/// `throwGib` motion name.
pub fn gib_motion(metallic: bool) -> &'static str {
    if metallic {
        "bounce"
    } else {
        "toss"
    }
}
/// `throwGib` combat: health 0, mass 0, canTakeDamage true.
pub const GIB_COMBAT_HEALTH: f64 = 0.0;
/// `throwGib` combat mass.
pub const GIB_COMBAT_MASS: i32 = 0;
/// `throwGib` dies with `gibDie`, pain/use cleared.
pub fn gib_die_callback() -> &'static str {
    GIB_DIE_CALLBACK
}
/// `throwGib` options (`Q2GibOptions`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GibOptions {
    /// Head reuses the dying actor.
    pub head: bool,
    /// Metallic (bounce, no organic touch).
    pub metallic: bool,
    /// Skinned (inherits the source skin).
    pub skinned: bool,
    /// Upright (rerelease upright touch).
    pub upright: bool,
}
/// `throwGib` vs `throwHead` classnames: rerelease sets "gib".
pub fn gib_classname(rerelease: bool, existing: &str) -> String {
    if rerelease {
        "gib".to_string()
    } else {
        existing.to_string()
    }
}
/// `throwGib` ang velocity for one draw set. Classic heads keep the
/// existing x/z and randomize y; otherwise all axes random 0..600.
pub fn gib_angular_velocity(
    head: bool,
    rerelease: bool,
    existing: [f64; 3],
    crand_y: f64,
    rand: [f64; 3],
) -> [f64; 3] {
    if head && !rerelease {
        [existing[0], crand_y * GIB_HEAD_ANGULAR_Y, existing[2]]
    } else {
        [
            rand[0] * GIB_ANGULAR,
            rand[1] * GIB_ANGULAR,
            rand[2] * GIB_ANGULAR,
        ]
    }
}
/// `throwGib` angles: rerelease random 0..359 per axis; classic keeps
/// the gib's angles.
pub fn gib_angles(rerelease: bool, existing: [f64; 3], rand: [f64; 3]) -> [f64; 3] {
    if rerelease {
        [rand[0] * 359.0, rand[1] * 359.0, rand[2] * 359.0]
    } else {
        existing
    }
}
/// Case-insensitive moat check for `pointContents`.
pub fn gib_contents_solid(contents: i32) -> bool {
    (contents & GIB_PLACE_MASK) != 0
}

#[cfg(test)]
mod q2_gibs_tests {
    use super::*;

    #[test]
    fn impulse() {
        assert_eq!(GIB_FLAG, 2048);
        assert_eq!(GIB_CLIP_MASK, 3);
        assert_eq!(gib_impulse_scale(49.0), 0.7);
        assert_eq!(gib_impulse_scale(50.0), 1.2);
        assert_eq!(gib_impulse_scale(200.0), 1.2);
        assert_eq!(gib_metallic_factor(true), 1.0);
        assert_eq!(gib_metallic_factor(false), 0.5);
    }

    #[test]
    fn clips() {
        assert_eq!(gib_clip([400.0, -400.0, 600.0]), [300.0, -300.0, 500.0]);
        assert_eq!(gib_clip([10.0, 20.0, 100.0]), [10.0, 20.0, 200.0]);
        assert_eq!(gib_clip([10.0, 20.0, 300.0]), [10.0, 20.0, 300.0]);
        assert_eq!(gib_lifetime(0.0), 10.0);
        assert_eq!(gib_lifetime(0.5), 15.0);
        assert_eq!(GIB_EFFECTS, 2);
        assert_eq!(GIB_RENDER_FLAGS, (1 << 24) | (1 << 13) | (1 << 15));
        assert_eq!(GIB_ANGULAR, 600.0);
    }

    #[test]
    fn animate_and_die() {
        assert_eq!(gib_animate_delay(10, 0.5), 13.0);
        assert_eq!(gib_animate_delay(9, 0.5), 0.1);
        assert_eq!(gib_animate_next(10), GIB_FREE_CALLBACK);
        assert_eq!(gib_animate_next(9), GIB_THINK_CALLBACK);
        assert!(gib_die_removes(false, None));
        assert!(gib_die_removes(true, Some(20)));
        assert!(!gib_die_removes(true, Some(19)));
        assert!(!gib_die_removes(true, None));
    }

    #[test]
    fn touches() {
        assert!(gib_upright_gate(0.8));
        assert!(!gib_upright_gate(0.7));
        assert_eq!(gib_upright_clamp(10.0), 5.0);
        assert_eq!(gib_upright_clamp(-10.0), -5.0);
        assert!(gib_organic_grounded(true));
        assert!(!gib_organic_grounded(false));
        assert!(gib_organic_animates(GIB_MEAT_MODEL));
        assert!(!gib_organic_animates("other"));
        assert_eq!(
            gib_touch(true, true, false),
            Some(GIB_TOUCH_UPRIGHT_CALLBACK)
        );
        assert_eq!(gib_touch(true, false, false), None);
        assert_eq!(gib_touch(false, false, true), None);
        assert_eq!(gib_touch(false, false, false), Some(GIB_TOUCH_CALLBACK));
    }

    #[test]
    fn spawn_kernels() {
        let half = gib_half_extents([-16.0, -16.0, -24.0], [16.0, 16.0, 32.0]);
        assert_eq!(half, [16.0, 16.0, 28.0]);
        let center = gib_center([0.0, 0.0, 0.0], [-16.0, -16.0, -24.0], half, false);
        assert_eq!(center, [-1.0, -1.0, 3.0]);
        let center_r = gib_center([0.0, 0.0, 0.0], [-16.0, -16.0, -24.0], half, true);
        assert_eq!(center_r, [0.0, 0.0, 4.0]);
        let impulse = gib_impulse_vec(1.0, -1.0, 0.5);
        assert_eq!(impulse, [100.0, -100.0, 250.0]);
        let velocity = gib_velocity([0.0, 0.0, 0.0], impulse, 60.0, false);
        assert_eq!(velocity, [60.0, -60.0, 150.0]);
        assert!(gib_placement_removed(true, false, 1));
        assert!(!gib_placement_removed(true, true, 1));
        assert!(!gib_placement_removed(false, false, 1));
        assert_eq!(gib_effects(true, 0), 2);
        assert_eq!(gib_flags(0, true), GIB_FLAG | GIB_RERELEASE_EXTRA);
        assert_eq!(gib_server_flags(4, true), 2);
        assert_eq!(gib_solid(), "none");
        assert_eq!(gib_motion(true), "bounce");
        assert_eq!(gib_motion(false), "toss");
        assert_eq!(gib_die_callback(), GIB_DIE_CALLBACK);
        assert_eq!(gib_classname(true, "gib"), "gib");
        let ang = gib_angular_velocity(true, false, [1.0, 2.0, 3.0], 0.5, [0.1, 0.2, 0.3]);
        assert_eq!(ang, [1.0, 300.0, 3.0]);
        let ang2 = gib_angular_velocity(false, true, [0.0, 0.0, 0.0], 0.0, [1.0, 0.5, 0.0]);
        assert_eq!(ang2[0], 600.0);
        let angles = gib_angles(true, [0.0, 0.0, 0.0], [1.0, 0.5, 0.0]);
        assert_eq!(angles[0], 359.0);
        assert!(gib_contents_solid(1));
        assert!(!gib_contents_solid(4));
    }
}
