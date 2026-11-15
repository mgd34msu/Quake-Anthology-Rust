// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 character actor. Port of the pure core of
//! `src/content/q2/base/player/character.ts`. Body/combat host wiring stays out;
//! the per-frame math and reset transitions are exact.

/// Gib threshold: health below -40 gibs.
pub const GIB_HEALTH: f64 = -40.0;
/// Respawn delay after death: 1s.
pub const RESPAWN_DELAY: f64 = 1.0;
/// Gib spawn count and models.
pub const GIB_COUNT: i32 = 4;
pub const GIB_MEAT_MODEL: &str = "models/objects/gibs/sm_meat/tris.md2";
pub const GIB_HEAD_MODEL: &str = "models/objects/gibs/head2/tris.md2";
pub const GIB_SKULL_MODEL: &str = "models/objects/gibs/skull/tris.md2";
/// Gib velocity clamps.
pub const GIB_CLAMP_XY: f64 = 300.0;
pub const GIB_CLAMP_MIN_Z: f64 = 200.0;
pub const GIB_CLAMP_MAX_Z: f64 = 500.0;
/// Gib lifetime: 10 + 10r.
pub fn gib_lifetime(random: f64) -> f64 {
    10.0 + random * 10.0
}

/// Gib impulse velocity from damage (factor 0.7 below 50, else 1.2).
pub fn gib_velocity(damage: f64, rx: f64, ry: f64, rz: f64) -> [f64; 3] {
    let factor = if damage < 50.0 { 0.7 } else { 1.2 };
    [
        (rx * 2.0 - 1.0) * 100.0 * factor,
        (ry * 2.0 - 1.0) * 100.0 * factor,
        (200.0 + rz * 100.0) * factor,
    ]
}

/// Gib velocity clamp for the thrown meat.
pub fn gib_velocity_clamped(velocity: [f64; 3]) -> [f64; 3] {
    [
        velocity[0].clamp(-300.0, 300.0),
        velocity[1].clamp(-300.0, 300.0),
        velocity[2].clamp(200.0, 500.0),
    ]
}

/// Killer yaw from the attacker's offset (degrees + 360 mod 360).
pub fn killer_yaw(dx: f64, dy: f64) -> f64 {
    (dy.atan2(dx) * 180.0 / std::f64::consts::PI + 360.0) % 360.0
}

/// End-frame eye height: gibbed 8, dead/ducked -2, else 22.
pub fn eye_height(gibbed: bool, dead: bool, ducked: bool) -> f64 {
    if gibbed {
        8.0
    } else if dead || ducked {
        -2.0
    } else {
        22.0
    }
}

/// Body roll from side velocity: sign-preserving, capped at rollAngle.
pub fn body_roll(side: f64, roll_angle: f64, roll_speed: f64) -> f64 {
    let sign = if side < 0.0 { -1.0 } else { 1.0 };
    sign * (side.abs() * roll_angle / roll_speed).min(roll_angle)
}

/// Bob move rate tiers from horizontal speed (grounded only).
pub fn bob_move_rate(speed: f64, grounded: bool) -> f64 {
    if speed < 5.0 || !grounded {
        0.0
    } else if speed > 210.0 {
        0.25
    } else if speed > 100.0 {
        0.125
    } else {
        0.0625
    }
}

/// Animation priority mapping: attack 4, pain 3, reverse 6.
pub fn animation_priority(kind: &str) -> i32 {
    match kind {
        "attack" => 4,
        "pain" => 3,
        _ => 6,
    }
}

/// Respawn button gate: dead past respawn time with the attack button
/// (bit 1; any button in non-deathmatch) or deathmatch flag 1024.
pub fn respawn_ready(deathmatch: bool, deathmatch_flags: i32, latched: i32) -> bool {
    if deathmatch {
        latched & 1 != 0 || deathmatch_flags & 1024 != 0
    } else {
        latched != 0
    }
}

/// Player event to entity-event code (or None for effect events).
pub fn event_code(event: &str) -> Option<i32> {
    match event {
        "q2:footstep" => Some(2),
        "q2:fall-short" => Some(3),
        "q2:fall" => Some(4),
        "q2:fall-far" => Some(5),
        "q2:player-teleport" => Some(6),
        _ => None,
    }
}

/// Respawned animation end frame and view height.
pub const RESPAWN_ANIMATION_END: i32 = 39;
pub const RESPAWN_VIEW_HEIGHT: f64 = 22.0;

/// Death sound: `*deathN.wav` with N in 1..4.
pub fn death_sound_index(random: f64) -> i32 {
    (random * 4.0).floor() as i32 + 1
}

#[cfg(test)]
mod character_tests {
    use super::*;

    #[test]
    fn gib_cases() {
        let v = gib_velocity(100.0, 0.5, 0.5, 0.5);
        assert!((v[0]).abs() < 1e-9 && (v[2] - 300.0).abs() < 1e-9);
        let v = gib_velocity(10.0, 0.5, 0.5, 0.5);
        assert!((v[2] - 175.0).abs() < 1e-9);
        assert_eq!(
            gib_velocity_clamped([400.0, -400.0, 600.0]),
            [300.0, -300.0, 500.0]
        );
        assert!((gib_lifetime(0.5) - 15.0).abs() < 1e-9);
        assert!((killer_yaw(1.0, 0.0)).abs() < 1e-9);
        assert!((killer_yaw(0.0, 1.0) - 90.0).abs() < 1e-9);
        assert!((killer_yaw(-1.0, 0.0) - 180.0).abs() < 1e-9);
        assert!(death_sound_index(0.0) == 1 && death_sound_index(0.999) == 4);
    }

    #[test]
    fn frame_cases() {
        assert_eq!(eye_height(true, false, false), 8.0);
        assert_eq!(eye_height(false, true, false), -2.0);
        assert_eq!(eye_height(false, false, true), -2.0);
        assert_eq!(eye_height(false, false, false), 22.0);
        assert!((body_roll(50.0, 2.0, 200.0) - 0.5).abs() < 1e-9);
        assert!((body_roll(-500.0, 2.0, 200.0) + 2.0).abs() < 1e-9);
        assert_eq!(bob_move_rate(300.0, true), 0.25);
        assert_eq!(bob_move_rate(150.0, true), 0.125);
        assert_eq!(bob_move_rate(50.0, true), 0.0625);
        assert_eq!(bob_move_rate(300.0, false), 0.0);
        assert_eq!(animation_priority("attack"), 4);
        assert_eq!(animation_priority("pain"), 3);
        assert_eq!(animation_priority("reverse"), 6);
        assert!(respawn_ready(true, 0, 1));
        assert!(respawn_ready(true, 1024, 0));
        assert!(!respawn_ready(true, 0, 0));
        assert!(respawn_ready(false, 0, 2));
        assert!(!respawn_ready(false, 0, 0));
        assert_eq!(event_code("q2:fall"), Some(4));
        assert_eq!(event_code("q2:blood"), None);
    }
}
