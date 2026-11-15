// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 rogue/missionpack spawn kernels. Pure core of
//! `src/content/q2/missionpacks/monsters/spawn.ts` and `widow/death.ts`.
//! Trace and entity wiring stay host-bound.

/// Rogue spawn ground trace mask extras.
pub const GROUND_MASK: i32 = 56;
/// Rogue ground probe legs (+/-36).
pub const GROUND_PROBE: f64 = 36.0;
/// Rogue ground corner tolerance (18).
pub const GROUND_TOLERANCE: f64 = 18.0;
/// Ground corner probe offset (1 above/below).
pub const GROUND_CORNER: f64 = 1.0;
/// Widow gib lifetimes: fade (sized 20, small 5), unfaded (sized 60, small 25),
/// plus random (sized 15, small 10).
pub fn widow_gib_lifetime(fade: bool, sized: bool, random: f64) -> f64 {
    (if fade {
        if sized {
            20.0
        } else {
            5.0
        }
    } else if sized {
        60.0
    } else {
        25.0
    }) + random * if sized { 15.0 } else { 10.0 }
}
/// Widow sized gib angular velocity caps (400, 400, 200).
pub const SIZED_SPIN: [f64; 3] = [400.0, 400.0, 200.0];
/// Widow unsized gib angular velocity caps (600, 600, 600).
pub const UNSIZED_SPIN: f64 = 600.0;
/// Widow sized gib gravity (0.25) and z floor (350 + 100r).
pub const SIZED_GRAVITY: f64 = 0.25;
pub const SIZED_Z_BASE: f64 = 350.0;
pub const SIZED_Z_SPREAD: f64 = 100.0;
/// Widow sized gib bounds extent: 10 for widow2 gib2, else 5.
pub fn widow_gib_size(widow2_gib2: bool) -> f64 {
    if widow2_gib2 {
        10.0
    } else {
        5.0
    }
}
/// Widow gib center nudge (-1 per axis).
pub const GIB_NUDGE: f64 = -1.0;
/// Widow effect defaults.
pub const WIDOW_EFFECT: &str = "q2:explosion1";

#[cfg(test)]
mod spawn_tests {
    use super::*;

    #[test]
    fn ground_and_gibs() {
        assert_eq!(GROUND_MASK, 56);
        assert_eq!(GROUND_PROBE, 36.0);
        assert_eq!(GROUND_TOLERANCE, 18.0);
        assert_eq!(GROUND_CORNER, 1.0);
        assert_eq!(widow_gib_lifetime(true, true, 0.5), 27.5);
        assert_eq!(widow_gib_lifetime(true, false, 0.5), 10.0);
        assert_eq!(widow_gib_lifetime(false, true, 0.5), 67.5);
        assert_eq!(widow_gib_lifetime(false, false, 0.5), 30.0);
        assert_eq!(SIZED_SPIN, [400.0, 400.0, 200.0]);
        assert_eq!(UNSIZED_SPIN, 600.0);
        assert_eq!(SIZED_GRAVITY, 0.25);
        assert_eq!(SIZED_Z_BASE, 350.0);
        assert_eq!(SIZED_Z_SPREAD, 100.0);
        assert_eq!(widow_gib_size(true), 10.0);
        assert_eq!(widow_gib_size(false), 5.0);
        assert_eq!(GIB_NUDGE, -1.0);
        assert_eq!(WIDOW_EFFECT, "q2:explosion1");
    }
}
