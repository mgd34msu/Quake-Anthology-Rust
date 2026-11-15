// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 base scenery. Port of the pure core of
//! `src/content/q2/base/entities/scenery.ts` (g_misc.c clocks, models,
//! teleporters). Think/use/touch callbacks are host wiring.

/// Port of `q2ClockText`: style 0 = seconds, 1 = minutes:seconds, else
/// hours:minutes:seconds.
pub fn q2_clock_text(seconds: i64, style: i32) -> String {
    let sec = format!("{:02}", seconds % 60);
    if style == 0 {
        format!("{:>2}", seconds)
    } else if style == 1 {
        format!("{:>2}:{}", seconds / 60, sec)
    } else {
        let hours = seconds / 3600;
        let minutes = (seconds - hours * 3600) / 60;
        format!("{:>2}:{:02}:{}", hours, minutes, sec)
    }
}

/// Clock display capped at 15 chars.
pub fn clock_display(text: impl Into<String>) -> String {
    let text = text.into();
    text.chars().take(15).collect()
}

/// target_string character to frame: digits 0..9, '-' -> 10, ':' -> 11,
/// anything else -> 12.
pub fn string_frame(character: Option<char>) -> i32 {
    match character {
        Some(c) if c.is_ascii_digit() => c as i32 - '0' as i32,
        Some('-') => 10,
        Some(':') => 11,
        _ => 12,
    }
}

/// Animation step: frame + 1, wrapping back to first at end.
pub fn animation_step(frame: i32, first: i32, end: i32) -> i32 {
    let next = frame + 1;
    if next >= end {
        first
    } else {
        next
    }
}

/// Bomb prethink spin rate: diff clamped to [-1, inf), angles from the
/// movedir scaled by (1 + diff) with z = diff, plus a z roll of +10/frame.
pub fn bomb_prethink(
    movedir: [f64; 3],
    timestamp: f64,
    now: f64,
    angles_z: f64,
) -> ([f64; 3], f64) {
    let diff = (timestamp - now).max(-1.0);
    let vec = [movedir[0] * (1.0 + diff), movedir[1] * (1.0 + diff), diff];
    let angles = quake_core::math::vector_to_angles_rule(
        quake_contracts::math::Vec3 {
            x: vec[0] as f32,
            y: vec[1] as f32,
            z: vec[2] as f32,
        },
        quake_core::math::VectorToAnglesRule::Native,
    );
    (
        [angles.x as f64, angles.y as f64, angles.z as f64],
        angles_z + 10.0,
    )
}

/// Viper bomb touch lift: origin z + bounds min z + 1, blast means 27.
pub fn bomb_touch_lift(origin_z: f64, bounds_min_z: f64) -> f64 {
    origin_z + bounds_min_z + 1.0
}
pub const VIPER_BOMB_MEANS: i32 = 27;

/// Clock reset: flag 1 counts up from 0 waiting `count`, flag 2 counts down
/// from count waiting 0.
pub fn clock_reset(spawnflags: i32, count: i64) -> Option<(i64, i64)> {
    if spawnflags & 1 != 0 {
        Some((0, count))
    } else if spawnflags & 2 != 0 {
        Some((count, 0))
    } else {
        None
    }
}

/// Clock done while counting up/down past the wait.
pub fn clock_done(spawnflags: i32, value: i64, wait: i64) -> bool {
    (spawnflags & 1 != 0 && value > wait) || (spawnflags & 2 != 0 && value < wait)
}

#[cfg(test)]
mod scenery_tests {
    use super::*;

    #[test]
    fn clock_text_cases() {
        assert_eq!(q2_clock_text(65, 0), "65");
        assert_eq!(q2_clock_text(65, 1), " 1:05");
        assert_eq!(q2_clock_text(3665, 2), " 1:01:05");
        assert_eq!(q2_clock_text(9, 0), " 9");
        assert_eq!(clock_display("x".repeat(20)), "x".repeat(15));
        assert_eq!(clock_display("short"), "short");
        assert_eq!(clock_reset(1, 3600), Some((0, 3600)));
        assert_eq!(clock_reset(2, 90), Some((90, 0)));
        assert_eq!(clock_reset(0, 90), None);
        assert!(clock_done(1, 61, 60));
        assert!(!clock_done(1, 60, 60));
        assert!(clock_done(2, -1, 0));
    }

    #[test]
    fn string_anim_cases() {
        assert_eq!(string_frame(Some('5')), 5);
        assert_eq!(string_frame(Some('-')), 10);
        assert_eq!(string_frame(Some(':')), 11);
        assert_eq!(string_frame(Some('x')), 12);
        assert_eq!(string_frame(None), 12);
        assert_eq!(animation_step(5, 0, 7), 6);
        assert_eq!(animation_step(6, 0, 7), 0);
        assert_eq!(animation_step(254, 254, 293), 255);
        assert!((bomb_touch_lift(100.0, -8.0) - 93.0).abs() < 1e-9);
        assert_eq!(VIPER_BOMB_MEANS, 27);
        let (angles, z) = bomb_prethink([0.0, 1.0, 0.0], 10.0, 9.0, 5.0);
        assert!((z - 15.0).abs() < 1e-9);
        assert!((angles[1] - 90.0).abs() < 1e-6);
    }
}
