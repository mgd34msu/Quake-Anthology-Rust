// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 missionpack cause ordinals + rogue spawns. Pure core of
//! `src/content/q2/missionpacks/types.ts`, `damage.ts`, `players.ts`.

/// Friendly-fire flag bit.
pub const FRIENDLY_FIRE: i32 = 0x8000000;
/// Canonical causes.
pub const CAUSE_GRAPPLE: i32 = 56;
pub const CAUSE_TELEFRAG_SPAWN: i32 = 57;
pub const CAUSE_BLUE_BLASTER: i32 = 58;
/// Missionpack MOD ordinals: (name, id) ripper..doppleHunter 34..55.
pub const MISSIONPACK_MODS: [(&str, i32); 22] = [
    ("ripper", 34),
    ("phalanx", 35),
    ("brainTentacle", 36),
    ("blastoff", 37),
    ("gekk", 38),
    ("trap", 39),
    ("chainfist", 40),
    ("disintegrator", 41),
    ("flechette", 42),
    ("blaster2", 43),
    ("heatbeam", 44),
    ("tesla", 45),
    ("prox", 46),
    ("nuke", 47),
    ("vengeanceSphere", 48),
    ("hunterSphere", 49),
    ("defenderSphere", 50),
    ("tracker", 51),
    ("deathballCrush", 52),
    ("doppleExplode", 53),
    ("doppleVengeance", 54),
    ("doppleHunter", 55),
];

/// Classic validity for a game.
pub fn valid_classic(game: &str, id: i32) -> bool {
    id <= 33
        || (game == "xatrix" && id <= 39)
        || (game == "rogue" && (40..=55).contains(&id))
        || (game == "ctf" && id == 34)
}
/// Rerelease canonical id from native.
pub fn rerelease_canonical(id: i32) -> Option<i32> {
    if !(0..=58).contains(&id) {
        return None;
    }
    let canonical = if id < 22 {
        id
    } else if id == 22 {
        CAUSE_TELEFRAG_SPAWN
    } else if id <= 56 {
        id - 1
    } else if id == 57 {
        CAUSE_GRAPPLE
    } else {
        CAUSE_BLUE_BLASTER
    };
    Some(canonical)
}
/// Rerelease native id from canonical.
pub fn rerelease_native(canonical: i32) -> Option<i32> {
    if !(0..=58).contains(&canonical) {
        return None;
    }
    let raw = if canonical < 22 {
        canonical
    } else if canonical <= 55 {
        canonical + 1
    } else if canonical == CAUSE_GRAPPLE {
        57
    } else if canonical == CAUSE_TELEFRAG_SPAWN {
        22
    } else {
        58
    };
    Some(raw)
}
/// Rogue lava spawn constants.
pub const LAVA_SCAN_CAP: usize = 64;
pub const LAVA_MIN_DISTANCE: f64 = 32.0;
pub const LAVA_TOP_LIFT: f64 = 64.0;
pub const LAVA_SPAWN_LIFT: f64 = 9.0;
pub const LAVA_CONTENTS_MASK: i32 = 56;
/// Rogue lava spawn valid: distance > 32.
pub fn lava_spawn_ok(distance: f64) -> bool {
    distance > LAVA_MIN_DISTANCE
}
/// Module count cap.
pub fn lava_count_ok(count: usize) -> bool {
    count <= LAVA_SCAN_CAP
}
/// SF lava door flag.
pub const LAVA_DOOR_FLAG: i32 = 2;

#[cfg(test)]
mod q2_mp_causes_tests {
    use super::*;

    #[test]
    fn mods() {
        assert_eq!(MISSIONPACK_MODS.len(), 22);
        assert_eq!(MISSIONPACK_MODS[0], ("ripper", 34));
        assert_eq!(MISSIONPACK_MODS[21], ("doppleHunter", 55));
        assert_eq!(FRIENDLY_FIRE, 0x8000000);
        assert!(valid_classic("base", 33));
        assert!(!valid_classic("base", 34));
        assert!(valid_classic("xatrix", 39));
        assert!(!valid_classic("xatrix", 40));
        assert!(valid_classic("rogue", 55));
        assert!(valid_classic("ctf", 34));
    }

    #[test]
    fn rerelease() {
        assert_eq!(rerelease_canonical(0), Some(0));
        assert_eq!(rerelease_canonical(22), Some(57));
        assert_eq!(rerelease_canonical(30), Some(29));
        assert_eq!(rerelease_canonical(56), Some(55));
        assert_eq!(rerelease_canonical(57), Some(56));
        assert_eq!(rerelease_canonical(58), Some(58));
        assert_eq!(rerelease_canonical(59), None);
        assert_eq!(rerelease_native(0), Some(0));
        assert_eq!(rerelease_native(29), Some(30));
        assert_eq!(rerelease_native(55), Some(56));
        assert_eq!(rerelease_native(56), Some(57));
        assert_eq!(rerelease_native(57), Some(22));
        assert_eq!(rerelease_native(58), Some(58));
        assert_eq!(rerelease_native(59), None);
    }

    #[test]
    fn lava() {
        assert_eq!(LAVA_SCAN_CAP, 64);
        assert_eq!(LAVA_MIN_DISTANCE, 32.0);
        assert_eq!(LAVA_TOP_LIFT, 64.0);
        assert_eq!(LAVA_SPAWN_LIFT, 9.0);
        assert!(lava_spawn_ok(33.0));
        assert!(!lava_spawn_ok(32.0));
        assert!(lava_count_ok(64));
        assert!(!lava_count_ok(65));
        assert_eq!(LAVA_DOOR_FLAG, 2);
    }
}
