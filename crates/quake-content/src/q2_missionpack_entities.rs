// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 missionpack entities. Pure core of
//! `src/content/q2/missionpacks/entities/movers.ts` and `rogue.ts`.
//! Entity wiring, trace, and scheduling stay host-bound.

/// Platform speed: (0 -> 20, else *0.1) with deathmatch x2.
pub fn plat_speed(speed: f64, deathmatch: bool) -> f64 {
    let base = if speed == 0.0 { 20.0 } else { speed * 0.1 };
    if deathmatch {
        base * 2.0
    } else {
        base
    }
}
/// Platform lip margin (8).
pub const PLAT_LIP: f64 = 8.0;
/// Bobbing speed/accel/decel (50).
pub const BOB_SPEED: f64 = 50.0;
/// Crusher damage multiplier in deathmatch (2).
pub const CRUSH_MULTIPLIER: f64 = 2.0;
/// Rogue killtarget damage (100000).
pub const KILL_DAMAGE: f64 = 100000.0;

#[cfg(test)]
mod entity_tests {
    use super::*;

    #[test]
    fn movers() {
        assert_eq!(plat_speed(0.0, false), 20.0);
        assert_eq!(plat_speed(100.0, false), 10.0);
        assert_eq!(plat_speed(100.0, true), 20.0);
        assert_eq!(plat_speed(0.0, true), 40.0);
        assert_eq!(PLAT_LIP, 8.0);
        assert_eq!(BOB_SPEED, 50.0);
        assert_eq!(CRUSH_MULTIPLIER, 2.0);
        assert_eq!(KILL_DAMAGE, 100000.0);
    }
}
