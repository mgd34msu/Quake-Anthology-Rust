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
    let origin_factor = if edition == "classic" {
        impulse
    } else {
        factor
    };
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
    let mut rate = if quick_switch
        && frame_seconds <= 0.05
        && (phase == "activating" || phase == "dropping")
    {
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
pub fn q2_powerup_sound(
    quad_until: f64,
    double_until: f64,
    rerelease: bool,
    now: f64,
) -> Option<&'static str> {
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
