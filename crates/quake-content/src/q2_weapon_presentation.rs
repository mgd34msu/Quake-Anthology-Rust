// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 weapon presentation rules.
//! Port of `src/content/q2/foundation/weapons/presentation.ts`
//! (`q2WeaponRecoil`, `q2WeaponAnimationRate`, `q2PowerupSound`,
//! `q2AttackFrames`, `q2ReverseFrames`).
//!
//! p_weapon.c/p_weapon.cpp weapon presentation rules.

use quake_contracts::math::Vec3;
use quake_core::math::scale3;

/// Weapon recoil state (rerelease kicks decay with source time).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WeaponRecoilState {
    pub kick_origin: Vec3,
    pub kick_angles: Vec3,
    pub kick_time: f64,
    pub kick_until: f64,
    pub kick_duration: f64,
}

/// `setQ2WeaponRecoil` (presentation.ts): store kick vectors and set the
/// duration clock. Duration defaults to 0.2 (rerelease) or 0 (classic);
/// the rerelease deadline uses the millisecond-rounded sum.
pub fn set_q2_weapon_recoil(
    state: &mut WeaponRecoilState,
    edition: &str,
    now: f64,
    origin: Vec3,
    angles: Vec3,
    duration: Option<f64>,
) {
    let rerelease = edition == "rerelease";
    let duration = duration.unwrap_or(if rerelease { 0.2 } else { 0.0 });
    state.kick_origin = origin;
    state.kick_angles = angles;
    state.kick_time = now;
    state.kick_duration = duration;
    state.kick_until = if rerelease {
        crate::q2_generic_frame::millisecond_sum(now, duration)
    } else {
        now + duration
    };
}

/// `q2WeaponRecoil`.
pub fn q2_weapon_recoil(state: &WeaponRecoilState, edition: &str, now: f64) -> (Vec3, Vec3) {
    let impulse = if now == state.kick_time { 1.0 } else { 0.0 };
    let factor = if state.kick_duration == 0.0 {
        impulse
    } else {
        ((state.kick_until - now) / state.kick_duration).clamp(0.0, 1.0)
    };
    let origin_factor = if edition == "classic" { impulse } else { factor };
    (
        scale3(state.kick_origin, origin_factor as f32),
        scale3(state.kick_angles, factor as f32),
    )
}

/// Weapon frame range.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameRange {
    pub first: i64,
    pub last: i64,
}

/// `q2AttackFrames` with an offset (default 1).
pub fn q2_attack_frames(ducked: bool, offset: i64) -> FrameRange {
    FrameRange {
        first: if ducked { 160 } else { 46 } - offset,
        last: if ducked { 168 } else { 53 },
    }
}

/// `q2ReverseFrames`.
pub fn q2_reverse_frames(ducked: bool) -> FrameRange {
    FrameRange {
        first: if ducked { 173 } else { 66 },
        last: if ducked { 169 } else { 62 },
    }
}

/// `q2WeaponAnimationRate`.
pub fn q2_weapon_animation_rate(
    quick_switch: bool,
    frame_seconds: f64,
    phase: &str,
    frame: i64,
    quad_fire_until: f64,
    haste: bool,
    now: f64,
    no_haste: bool,
) -> f64 {
    let mut rate = if quick_switch && frame_seconds <= 0.05 && (phase == "activating" || phase == "dropping") {
        20.0
    } else {
        10.0
    };
    if frame != 0 && !no_haste {
        if quad_fire_until > now {
            rate *= 2.0;
        }
        if haste {
            rate *= 2.0;
        }
    }
    rate
}

/// `q2PowerupSound`.
pub fn q2_powerup_sound(quad_until: f64, double_until: f64, rerelease: bool, now: f64) -> Option<&'static str> {
    if quad_until > now && double_until > now && rerelease {
        return Some("ctf/tech2x.wav");
    }
    if quad_until > now {
        return Some("items/damage3.wav");
    }
    if double_until > now {
        return Some("misc/ddamage3.wav");
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(x: f32, y: f32, z: f32) -> Vec3 {
        Vec3 { x, y, z }
    }

    #[test]
    fn recoil_impulse_then_decay() {
        let state = WeaponRecoilState {
            kick_origin: v(1.0, 2.0, 3.0),
            kick_angles: v(4.0, 5.0, 6.0),
            kick_time: 1.0,
            kick_until: 1.2,
            kick_duration: 0.2,
        };
        let (origin, angles) = q2_weapon_recoil(&state, "rerelease", 1.0);
        assert_eq!(origin, v(1.0, 2.0, 3.0));
        assert_eq!(angles, v(4.0, 5.0, 6.0));
        let (origin, _) = q2_weapon_recoil(&state, "rerelease", 1.1);
        assert_eq!(origin.x, 0.5);
        let (origin, angles) = q2_weapon_recoil(&state, "classic", 1.1);
        assert_eq!(origin, v(0.0, 0.0, 0.0));
        assert_eq!(angles.x, 2.0);
    }

    #[test]
    fn frame_ranges() {
        assert_eq!(q2_attack_frames(true, 1), FrameRange { first: 159, last: 168 });
        assert_eq!(q2_attack_frames(false, 0), FrameRange { first: 46, last: 53 });
        assert_eq!(q2_reverse_frames(true), FrameRange { first: 173, last: 169 });
        assert_eq!(q2_reverse_frames(false), FrameRange { first: 66, last: 62 });
    }

    #[test]
    fn animation_rate() {
        assert_eq!(
            q2_weapon_animation_rate(true, 0.04, "activating", 5, 0.0, false, 10.0, false),
            20.0
        );
        assert_eq!(
            q2_weapon_animation_rate(false, 0.04, "idle", 5, 100.0, true, 10.0, false),
            40.0
        );
        assert_eq!(
            q2_weapon_animation_rate(false, 0.04, "idle", 0, 100.0, true, 10.0, false),
            10.0
        );
        assert_eq!(
            q2_weapon_animation_rate(false, 0.04, "idle", 5, 100.0, true, 10.0, true),
            10.0
        );
    }

    #[test]
    fn powerup_sound() {
        assert_eq!(q2_powerup_sound(20.0, 20.0, true, 10.0), Some("ctf/tech2x.wav"));
        assert_eq!(q2_powerup_sound(20.0, 20.0, false, 10.0), Some("items/damage3.wav"));
        assert_eq!(q2_powerup_sound(0.0, 20.0, true, 10.0), Some("misc/ddamage3.wav"));
        assert_eq!(q2_powerup_sound(0.0, 0.0, true, 10.0), None);
    }

    #[test]
    fn set_recoil_defaults_and_deadlines() {
        let mut state = WeaponRecoilState {
            kick_origin: v(0.0, 0.0, 0.0),
            kick_angles: v(0.0, 0.0, 0.0),
            kick_time: 0.0,
            kick_until: 0.0,
            kick_duration: 0.0,
        };
        // rerelease default 0.2 uses millisecond sum (1.0 -> 1.2)
        set_q2_weapon_recoil(&mut state, "rerelease", 1.0, v(1.0, 2.0, 3.0), v(4.0, 5.0, 6.0), None);
        assert_eq!(state.kick_duration, 0.2);
        assert!((state.kick_until - 1.2).abs() < 1e-9);
        assert_eq!(state.kick_time, 1.0);
        // classic default 0 -> kick_until = now + 0
        set_q2_weapon_recoil(&mut state, "classic", 3.0, v(1.0, 0.0, 0.0), v(0.0, 1.0, 0.0), None);
        assert_eq!(state.kick_duration, 0.0);
        assert_eq!(state.kick_until, 3.0);
        // explicit duration
        set_q2_weapon_recoil(&mut state, "classic", 2.0, v(0.0, 0.0, 0.0), v(0.0, 0.0, 0.0), Some(0.5));
        assert!((state.kick_until - 2.5).abs() < 1e-9);
        // millisecond rounding is per-operand: 1.2344 -> 1234, 0.1 -> 100 => 1.334
        set_q2_weapon_recoil(&mut state, "rerelease", 1.2344, v(0.0, 0.0, 0.0), v(0.0, 0.0, 0.0), Some(0.1));
        assert!((state.kick_until - 1.334).abs() < 1e-9);
        // classic uses plain now + duration (no rounding)
        set_q2_weapon_recoil(&mut state, "classic", 1.2344, v(0.0, 0.0, 0.0), v(0.0, 0.0, 0.0), Some(0.1));
        assert!((state.kick_until - 1.3344).abs() < 1e-9);
    }
}
