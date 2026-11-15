// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 base monster kernels. Pure core of `src/content/q2/base/monsters/*.ts`:
//! pain/sound tables and attack ranges per species. AI wiring, trace, and
//! weapons stay host-bound.

/// Boss ranged chance: standing 0.4, fly-hover 0.8, <500 0.4, else 0.2.
pub fn boss_chance(standing: bool, hover: bool, distance: f64) -> f64 {
    if standing {
        0.4
    } else if hover {
        0.8
    } else if distance < 500.0 {
        0.4
    } else {
        0.2
    }
}
/// Boss ranged gate: distance < 1000.
pub const BOSS_RANGED: f64 = 1000.0;
/// Boss melee within 80.
pub const BOSS_MELEE: f64 = 80.0;

/// Boss2: MG within 125 or 60% chance; pain <30 light else heavy.
pub const BOSS2_MG: f64 = 125.0;
pub const BOSS2_MG_CHANCE: f64 = 0.6;
/// Berserk base pain: <20 or coin-flip -> pain1 else pain2; death >=50 death1.
pub fn berserk_pain(damage: f64, random: f64) -> bool {
    damage >= 20.0 && random >= 0.5
}
pub const BERSERK_DEATH: f64 = 50.0;
/// Chick pain: <=10 pain1, <=25 pain2, else pain3; fidget 0.3.
pub fn chick_pain(damage: f64) -> i32 {
    if damage <= 10.0 {
        1
    } else if damage <= 25.0 {
        2
    } else {
        3
    }
}
pub const CHICK_FIDGET: f64 = 0.3;
/// Gunner base pain: <=10 pain3, <=25 pain2, else pain1; fidget 0.05.
pub fn gunner_pain(damage: f64) -> i32 {
    if damage <= 10.0 {
        3
    } else if damage <= 25.0 {
        2
    } else {
        1
    }
}
pub const GUNNER_FIDGET: f64 = 0.05;
/// Hover pain light threshold (25).
pub const HOVER_LIGHT: f64 = 25.0;
/// Supertank pain: <=10 pain1, <=25 pain2, else pain3.
pub fn supertank_pain(damage: f64) -> i32 {
    if damage <= 10.0 {
        1
    } else if damage <= 25.0 {
        2
    } else {
        3
    }
}
/// Tank pain: <=30 pain1, <=60 pain2, else pain3.
pub fn tank_pain(damage: f64) -> i32 {
    if damage <= 30.0 {
        1
    } else if damage <= 60.0 {
        2
    } else {
        3
    }
}
/// Makron pain tiers: <=40, <=110, <=150 (+random gates).
pub const MAKRON_T1: f64 = 40.0;
pub const MAKRON_T2: f64 = 110.0;
pub const MAKRON_T3: f64 = 150.0;
/// Makron small-pain gate: <=25 needs random >= 0.2 to react.
pub const MAKRON_SMALL_GATE: f64 = 25.0;
/// Jorg pain: <=50 pain1, <=100 pain2, else pain3; small gate 40/0.6.
pub fn jorg_pain(damage: f64) -> i32 {
    if damage <= 50.0 {
        1
    } else if damage <= 100.0 {
        2
    } else {
        3
    }
}
pub const JORG_SMALL: f64 = 40.0;
pub const JORG_SMALL_CHANCE: f64 = 0.6;
/// Flyer melee within 80 at 0.8 chance.
pub const FLYER_MELEE: f64 = 80.0;
pub const FLYER_MELEE_CHANCE: f64 = 0.8;
/// Insane cross at 0.8.
pub const INSANE_CROSS: f64 = 0.8;

#[cfg(test)]
mod base_monsters_tests {
    use super::*;

    #[test]
    fn boss() {
        assert_eq!(boss_chance(true, false, 10.0), 0.4);
        assert_eq!(boss_chance(false, true, 900.0), 0.8);
        assert_eq!(boss_chance(false, false, 400.0), 0.4);
        assert_eq!(boss_chance(false, false, 900.0), 0.2);
        assert_eq!(BOSS_RANGED, 1000.0);
        assert_eq!(BOSS_MELEE, 80.0);
        assert_eq!(BOSS2_MG, 125.0);
        assert_eq!(BOSS2_MG_CHANCE, 0.6);
    }

    #[test]
    fn pains() {
        assert!(!berserk_pain(10.0, 0.9));
        assert!(!berserk_pain(30.0, 0.4));
        assert!(berserk_pain(30.0, 0.9));
        assert_eq!(BERSERK_DEATH, 50.0);
        assert_eq!(chick_pain(5.0), 1);
        assert_eq!(chick_pain(20.0), 2);
        assert_eq!(chick_pain(50.0), 3);
        assert_eq!(CHICK_FIDGET, 0.3);
        assert_eq!(gunner_pain(5.0), 3);
        assert_eq!(gunner_pain(20.0), 2);
        assert_eq!(gunner_pain(50.0), 1);
        assert_eq!(GUNNER_FIDGET, 0.05);
        assert_eq!(HOVER_LIGHT, 25.0);
        assert_eq!(supertank_pain(5.0), 1);
        assert_eq!(supertank_pain(20.0), 2);
        assert_eq!(supertank_pain(100.0), 3);
        assert_eq!(tank_pain(20.0), 1);
        assert_eq!(tank_pain(50.0), 2);
        assert_eq!(tank_pain(100.0), 3);
        assert_eq!(MAKRON_T1, 40.0);
        assert_eq!(MAKRON_T2, 110.0);
        assert_eq!(MAKRON_T3, 150.0);
        assert_eq!(MAKRON_SMALL_GATE, 25.0);
        assert_eq!(jorg_pain(40.0), 1);
        assert_eq!(jorg_pain(80.0), 2);
        assert_eq!(jorg_pain(200.0), 3);
        assert_eq!(JORG_SMALL, 40.0);
        assert_eq!(JORG_SMALL_CHANCE, 0.6);
        assert_eq!(FLYER_MELEE, 80.0);
        assert_eq!(FLYER_MELEE_CHANCE, 0.8);
        assert_eq!(INSANE_CROSS, 0.8);
    }
}
