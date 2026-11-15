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

// ---------------------------------------------------------------------------
// Live multiplayer damage-cause dispatch (`src/content/q2/missionpacks/
// damage.ts`, `players.ts`: canonical <-> native translation plus
// missionpack name resolution). The ordinals above are the exact source
// values; routing here is pure and fails closed on unknown ids.

// ---------------------------------------------------------------------------

/// Cause family for a canonical means-of-death id.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CauseClass {
    /// Base-game causes (0..=33).
    Base,
    /// Missionpack MODs (34..=55, named in `MISSIONPACK_MODS`).
    Missionpack,
    /// CTF grapple (canonical 56).
    Grapple,
    /// Extended causes (telefrag 57, blue blaster 58).
    Extended,
}

/// Routed cause: the canonical id plus its family and missionpack name.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CauseDispatch {
    pub canonical: i32,
    pub class: CauseClass,
    pub mod_name: Option<&'static str>,
}

/// Classify a canonical cause id.
pub fn cause_class(canonical: i32) -> Option<CauseClass> {
    Some(match canonical {
        0..=33 => CauseClass::Base,
        34..=55 => CauseClass::Missionpack,
        CAUSE_GRAPPLE => CauseClass::Grapple,
        CAUSE_TELEFRAG_SPAWN | CAUSE_BLUE_BLASTER => CauseClass::Extended,
        _ => return None,
    })
}

/// Route a native cause id for a game (`xatrix` / `rogue` / `ctf` /
/// base) and edition. Classic ids must be valid for the game,
/// rerelease ids translate through `rerelease_canonical`; unknown ids
/// fail closed.
pub fn cause_dispatch(game: &str, native_id: i32, rerelease: bool) -> Result<CauseDispatch, String> {
    let canonical = if rerelease {
        rerelease_canonical(native_id)
            .ok_or_else(|| format!("Unknown Q2 rerelease cause: {}", native_id))?
    } else {
        if !valid_classic(game, native_id) {
            return Err(format!("Unknown Q2 cause {} for game {}", native_id, game));
        }
        native_id
    };
    let class = cause_class(canonical)
        .ok_or_else(|| format!("Unknown Q2 canonical cause: {}", canonical))?;
    let mod_name = MISSIONPACK_MODS
        .iter()
        .find(|entry| entry.1 == canonical)
        .map(|entry| entry.0);
    Ok(CauseDispatch {
        canonical,
        class,
        mod_name,
    })
}

/// Rogue lava spawn dispatch (`players.ts`): a spawn candidate is
/// usable when the module cap and the distance gate both hold.
pub fn rogue_spawn_candidates(candidate_count: usize, min_distance: f64) -> bool {
    lava_count_ok(candidate_count) && lava_spawn_ok(min_distance)
}

#[cfg(test)]
mod cause_live_tests {
    use super::*;

    #[test]
    fn dispatch_cases() {
        let base = cause_dispatch("base", 10, false).unwrap();
        assert_eq!(base.class, CauseClass::Base);
        assert_eq!(base.canonical, 10);
        let ripper = cause_dispatch("xatrix", 34, false).unwrap();
        assert_eq!(ripper.class, CauseClass::Missionpack);
        assert_eq!(ripper.mod_name, Some("ripper"));
        let trap = cause_dispatch("xatrix", 39, false).unwrap();
        assert_eq!(trap.mod_name, Some("trap"));
        assert!(cause_dispatch("base", 34, false).is_err());
        // CTF games reuse the 34 ordinal for the grapple cause.
        let ctf_ripper = cause_dispatch("ctf", 34, false).unwrap();
        assert_eq!(ctf_ripper.class, CauseClass::Missionpack);
        assert_eq!(ctf_ripper.mod_name, Some("ripper"));
        let rogue = cause_dispatch("rogue", 40, false).unwrap();
        assert_eq!(rogue.mod_name, Some("chainfist"));
        // Rerelease native translation.
        let grapple = cause_dispatch("base", 57, true).unwrap();
        assert_eq!(grapple.canonical, 56);
        assert_eq!(grapple.class, CauseClass::Grapple);
        let telefrag = cause_dispatch("base", 22, true).unwrap();
        assert_eq!(telefrag.canonical, 57);
        assert_eq!(telefrag.class, CauseClass::Extended);
        assert!(cause_dispatch("base", 59, true).is_err());
        assert!(cause_dispatch("base", 99, false).is_err());
    }

    #[test]
    fn rogue_cases() {
        assert!(rogue_spawn_candidates(10, 33.0));
        assert!(!rogue_spawn_candidates(65, 33.0));
        assert!(!rogue_spawn_candidates(10, 32.0));
        assert_eq!(cause_class(33), Some(CauseClass::Base));
        assert_eq!(cause_class(55), Some(CauseClass::Missionpack));
        assert_eq!(cause_class(56), Some(CauseClass::Grapple));
        assert_eq!(cause_class(58), Some(CauseClass::Extended));
        assert_eq!(cause_class(59), None);
    }
}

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
