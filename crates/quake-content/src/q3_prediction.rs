// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 prediction kernels. Pure core of
//! `src/content/q3/presentation/prediction.ts` (cg_predict.c): command
//! ring, solid unpacking, and interpolation fractions.

pub const SOLID_BMODEL: i32 = 0xff_ffff;
pub const CONTENTS_BODY: i32 = 0x200_0000;
pub const MASK_PLAYERSOLID: i32 = 1 | 0x10000 | CONTENTS_BODY;
pub const CMD_RING: i32 = 64;
pub const BOX_MODEL_CAP: usize = 256;
pub const ENTITYNUM_WORLD: i32 = 1022;
pub const ENTITYNUM_NONE: i32 = 1023;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Command ring slot for a command number.
pub fn command_slot(number: i32) -> usize {
    (number & 63) as usize
}

/// Oldest readable command number (numbers at or below are stale).
pub fn oldest_command(current: i32) -> i32 {
    current.wrapping_sub(CMD_RING)
}

/// Whether a command number is still readable.
pub fn command_readable(current: i32, number: i32) -> bool {
    number <= current && number > oldest_command(current)
}

/// Solid x extent: low byte.
pub fn solid_x(solid: i32) -> i32 {
    solid & 255
}

/// Solid z-down extent: second byte.
pub fn solid_zd(solid: i32) -> i32 {
    (solid >> 8) & 255
}

/// Solid z-up extent: third byte minus 32.
pub fn solid_zu(solid: i32) -> i32 {
    ((solid >> 16) & 255) - 32
}

/// Box model cache cleared once 256 models are held.
pub fn clear_box_cache(count: usize) -> bool {
    count >= BOX_MODEL_CAP
}

/// Interpolation fraction between snapshots.
pub fn interpolation_fraction(time: i32, from: i32, to: i32) -> f64 {
    let elapsed = time.wrapping_sub(from);
    let span = to.wrapping_sub(from);
    f(f(elapsed as f64) / f(span as f64))
}

/// Bob-cycle wrap: short forward cycles wrap by 256.
pub fn bob_cycle(b_previous: i32, b_next: i32) -> i32 {
    if b_next < b_previous {
        b_next.wrapping_add(256)
    } else {
        b_next
    }
}

#[cfg(test)]
mod q3_prediction_tests {
    use super::*;

    #[test]
    fn constants() {
        assert_eq!(SOLID_BMODEL, 0xffffff);
        assert_eq!(CONTENTS_BODY, 0x2000000);
        assert_eq!(MASK_PLAYERSOLID, 1 | 0x10000 | 0x2000000);
        assert_eq!(CMD_RING, 64);
        assert_eq!(BOX_MODEL_CAP, 256);
        assert_eq!(ENTITYNUM_WORLD, 1022);
        assert_eq!(ENTITYNUM_NONE, 1023);
    }

    #[test]
    fn ring_and_solids() {
        assert_eq!(command_slot(0), 0);
        assert_eq!(command_slot(64), 0);
        assert_eq!(command_slot(65), 1);
        assert_eq!(oldest_command(100), 36);
        assert!(command_readable(100, 100));
        assert!(command_readable(100, 37));
        assert!(!command_readable(100, 36));
        assert!(!command_readable(100, 101));
        assert_eq!(solid_x(0x102030), 0x30);
        assert_eq!(solid_zd(0x102030), 0x20);
        assert_eq!(solid_zu(0x102030), 0x10 - 32);
        assert_eq!(solid_zu(0x102030), -16);
        assert!(!clear_box_cache(255));
        assert!(clear_box_cache(256));
        assert_eq!(interpolation_fraction(50, 0, 100), 0.5);
        assert_eq!(interpolation_fraction(0, 0, 100), 0.0);
        assert_eq!(bob_cycle(250, 10), 266);
        assert_eq!(bob_cycle(10, 250), 250);
    }
}
