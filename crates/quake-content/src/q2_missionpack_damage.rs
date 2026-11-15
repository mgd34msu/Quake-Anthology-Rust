// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 mission-pack damage cause kernels. Pure core of
//! `src/content/q2/missionpacks/damage.ts` plus the `types.ts` damage
//! table: edition-specific MOD ordinals translate to canonical causes.

/// Friendly-fire bit.
pub const FRIENDLY_FIRE: i64 = 0x8000000;
/// Canonical causes.
pub const CAUSE_GRAPPLE: i32 = 56;
pub const CAUSE_TELEFRAG_SPAWN: i32 = 57;
pub const CAUSE_BLUE_BLASTER: i32 = 58;
/// Classic cause ceiling.
pub const CLASSIC_MAX_ID: i32 = 55;
/// Rerelease cause ceiling.
pub const RERELEASE_MAX_ID: i32 = 58;
/// Telefrag base id.
pub const TELEFRAG_BASE: i32 = 21;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Game {
    Base,
    Xatrix,
    Rogue,
    Ctf,
}

/// Classic id validity: <=33, xatrix <=39, rogue 40..55, ctf 34.
pub fn valid_classic(game: Game, id: i32) -> bool {
    id <= 33
        || (game == Game::Xatrix && id <= 39)
        || (game == Game::Rogue && (40..=55).contains(&id))
        || (game == Game::Ctf && id == 34)
}

/// Canonical from classic native: ctf grapple maps to 56.
pub fn canonical_from_classic(game: Game, value: i64) -> Option<i64> {
    if !(0..=FRIENDLY_FIRE + CLASSIC_MAX_ID as i64).contains(&value) {
        return None;
    }
    let friendly = (value & FRIENDLY_FIRE) != 0;
    let id = (value & !FRIENDLY_FIRE) as i32;
    if !valid_classic(game, id) {
        return None;
    }
    let canonical = if game == Game::Ctf && id == 34 {
        CAUSE_GRAPPLE
    } else {
        id
    };
    Some(canonical as i64 + if friendly { FRIENDLY_FIRE } else { 0 })
}

/// Canonical from rerelease native id.
pub fn canonical_from_rerelease(id: i32, friendly_fire: bool) -> Option<i64> {
    if !(0..=RERELEASE_MAX_ID).contains(&id) {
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
    Some(canonical as i64 + if friendly_fire { FRIENDLY_FIRE } else { 0 })
}

/// Native classic value from canonical (56 -> 34 for ctf).
pub fn native_classic(game: Game, canonical: i64) -> Option<i64> {
    if !(0..=FRIENDLY_FIRE + RERELEASE_MAX_ID as i64).contains(&canonical) {
        return None;
    }
    let friendly = (canonical & FRIENDLY_FIRE) != 0;
    let id = (canonical & !FRIENDLY_FIRE) as i32;
    let raw = if game == Game::Ctf && id == CAUSE_GRAPPLE {
        34
    } else {
        id
    };
    if (game == Game::Ctf && id == 34) || !valid_classic(game, raw) {
        return None;
    }
    Some(raw as i64 + if friendly { FRIENDLY_FIRE } else { 0 })
}

/// Native rerelease id from canonical.
pub fn native_rerelease(canonical: i64) -> Option<i32> {
    if !(0..=FRIENDLY_FIRE + RERELEASE_MAX_ID as i64).contains(&canonical) {
        return None;
    }
    let id = (canonical & !FRIENDLY_FIRE) as i32;
    if id > RERELEASE_MAX_ID {
        return None;
    }
    Some(if id < 22 {
        id
    } else if id <= 55 {
        id + 1
    } else if id == CAUSE_GRAPPLE {
        57
    } else if id == CAUSE_TELEFRAG_SPAWN {
        22
    } else {
        58
    })
}

/// Mission-pack damage table (ripper..dopple_hunter).
pub const MISSION_DAMAGE: [(&str, i32); 22] = [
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

/// Rogue lava-spawn maps.
pub const LAVA_MAPS: [&str; 2] = ["rmine2", "rmine2p"];
/// Lava spawn spot cap.
pub const LAVA_SPOT_CAP: usize = 64;
/// Lava clearance.
pub const LAVA_CLEARANCE: f64 = 64.0;
/// Lava minimum player distance.
pub const LAVA_MIN_DISTANCE: f64 = 32.0;
/// Selected spot z offset.
pub const LAVA_SPAWN_Z: f64 = 9.0;
/// Default lava top.
pub const LAVA_TOP_NONE: f64 = -99999.0;

/// Lava candidate: at/above lava top (incl. clearance) and lowest so far.
pub fn lava_candidate(z: f64, lava_top: f64, lowest: f64, distance: f64) -> bool {
    z >= lava_top && z < lowest && distance > LAVA_MIN_DISTANCE
}

#[cfg(test)]
mod q2_missionpack_damage_tests {
    use super::*;

    #[test]
    fn classic() {
        assert_eq!(FRIENDLY_FIRE, 0x8000000);
        assert!(valid_classic(Game::Base, 33));
        assert!(!valid_classic(Game::Base, 34));
        assert!(valid_classic(Game::Xatrix, 39));
        assert!(valid_classic(Game::Rogue, 40));
        assert!(valid_classic(Game::Rogue, 55));
        assert!(valid_classic(Game::Ctf, 34));
        assert_eq!(canonical_from_classic(Game::Ctf, 34), Some(56));
        assert_eq!(canonical_from_classic(Game::Base, 20), Some(20));
        assert_eq!(
            canonical_from_classic(Game::Base, 20 | FRIENDLY_FIRE),
            Some(20 + FRIENDLY_FIRE)
        );
        assert_eq!(canonical_from_classic(Game::Base, 34), None);
        assert_eq!(native_classic(Game::Ctf, 56), Some(34));
        assert_eq!(native_classic(Game::Base, 34), None);
        assert_eq!(native_classic(Game::Base, 20), Some(20));
    }

    #[test]
    fn rerelease() {
        assert_eq!(canonical_from_rerelease(21, false), Some(21));
        assert_eq!(canonical_from_rerelease(22, false), Some(57));
        assert_eq!(canonical_from_rerelease(30, false), Some(29));
        assert_eq!(canonical_from_rerelease(56, false), Some(55));
        assert_eq!(canonical_from_rerelease(57, false), Some(56));
        assert_eq!(canonical_from_rerelease(58, true), Some(58 + FRIENDLY_FIRE));
        assert_eq!(canonical_from_rerelease(59, false), None);
        assert_eq!(native_rerelease(21), Some(21));
        assert_eq!(native_rerelease(57), Some(22));
        assert_eq!(native_rerelease(56), Some(57));
        assert_eq!(native_rerelease(55), Some(56));
        assert_eq!(native_rerelease(58), Some(58));
        assert_eq!(native_rerelease(59), None);
    }

    #[test]
    fn tables() {
        assert_eq!(MISSION_DAMAGE.len(), 22);
        assert_eq!(MISSION_DAMAGE[0], ("ripper", 34));
        assert_eq!(MISSION_DAMAGE[21], ("doppleHunter", 55));
        assert_eq!(LAVA_MAPS, ["rmine2", "rmine2p"]);
        assert!(lava_candidate(100.0, 64.0, 999999.0, 40.0));
        assert!(!lava_candidate(50.0, 64.0, 999999.0, 40.0));
        assert!(!lava_candidate(100.0, 64.0, 50.0, 40.0));
        assert_eq!(LAVA_SPAWN_Z, 9.0);
    }
}
