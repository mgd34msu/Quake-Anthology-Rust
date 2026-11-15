// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 scenery kernels. Pure core of
//! `src/content/q2/foundation/scenery.ts`.

/// Debris angular speed.
pub const DEBRIS_ANGULAR: f64 = 600.0;
/// Debris lifetime base.
pub const DEBRIS_LIFETIME: f64 = 5.0;
/// Crush trace mask.
pub const CRUSH_MASK: i32 = 0x2010003;
/// Crush damage.
pub const CRUSH_DAMAGE: i32 = 100000;
/// Wall effect bits.
pub const WALL_EFFECTS_8: i32 = 0x1000;
pub const WALL_EFFECTS_16: i32 = 0x2000;

/// Debris z velocity: 100 + 100*(2r-1).
pub fn debris_z(rand: f64) -> f64 {
    100.0 + 100.0 * (rand * 2.0 - 1.0)
}
/// Debris lifetime: 5 + 5r.
pub fn debris_lifetime(rand: f64) -> f64 {
    DEBRIS_LIFETIME + rand * 5.0
}
/// Q2 clock text by style: 0 seconds, 1 minutes:seconds,
/// else hours:minutes:seconds.
pub fn q2_clock_text(seconds: i32, style: i32) -> String {
    let sec = seconds % 60;
    if style == 0 {
        return format!("{seconds:>2}");
    }
    if style == 1 {
        return format!("{:>2}:{sec:02}", seconds / 60);
    }
    let hours = seconds / 3600;
    let minutes = (seconds - hours * 3600) / 60;
    format!("{hours:>2}:{minutes:02}:{sec:02}")
}

/// Teleporter lift z.
pub const TELEPORTER_LIFT_Z: f64 = 10.0;
/// Commander collapse: omnibus at 22, ceiling 24.
pub const COMMANDER_OMNIBUS_FRAME: i32 = 22;
pub const COMMANDER_COLLAPSE_END: i32 = 24;
/// Viper bomb default damage.
pub const VIPER_BOMB_DAMAGE: i32 = 1000;
/// Teleporter effects.
pub const TELEPORTER_EFFECTS: i32 = 0x20000;
/// Blackhole render flags and gib.
pub const BLACKHOLE_FLAGS: i32 = 32;
pub const GIB_EFFECTS: i32 = 2;
/// Viewthing animation range and delay.
pub const VIEWTHING_END: i32 = 7;
pub const VIEWTHING_DELAY: f64 = 0.5;
/// Blackhole animation end.
pub const BLACKHOLE_END: i32 = 19;
/// String frame for one message character.
pub fn string_frame(character: char) -> i32 {
    if character.is_ascii_digit() {
        character.to_digit(10).unwrap() as i32
    } else if character == '-' {
        10
    } else if character == ':' {
        11
    } else {
        12
    }
}
/// Clock reset state: (value, wait) by spawnflags; up counts from 0,
/// down counts from count.
pub fn clock_reset(spawnflags: i32, count: i32) -> (i32, i32) {
    if (spawnflags & 1) != 0 {
        (0, count)
    } else if (spawnflags & 2) != 0 {
        (count, 0)
    } else {
        (0, 0)
    }
}
/// Wall effects from spawnflags.
pub fn wall_effects(spawnflags: i32) -> i32 {
    let mut effects = 0;
    if (spawnflags & 8) != 0 {
        effects |= WALL_EFFECTS_8;
    }
    if (spawnflags & 16) != 0 {
        effects |= WALL_EFFECTS_16;
    }
    effects
}

#[cfg(test)]
mod q2_scenery_tests {
    use super::*;

    #[test]
    fn debris() {
        assert_eq!(DEBRIS_ANGULAR, 600.0);
        assert_eq!(DEBRIS_LIFETIME, 5.0);
        assert_eq!(debris_z(0.5), 100.0);
        assert_eq!(debris_z(1.0), 200.0);
        assert_eq!(debris_z(0.0), 0.0);
        assert_eq!(debris_lifetime(0.0), 5.0);
        assert_eq!(debris_lifetime(1.0), 10.0);
    }

    #[test]
    fn crush() {
        assert_eq!(CRUSH_MASK, 0x2010003);
        assert_eq!(CRUSH_DAMAGE, 100000);
        assert_eq!(wall_effects(0), 0);
        assert_eq!(wall_effects(8), 0x1000);
        assert_eq!(wall_effects(16), 0x2000);
        assert_eq!(wall_effects(24), 0x3000);
    }
}
