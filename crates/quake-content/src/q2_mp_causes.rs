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

/// Canonical LMCTF plasma cause (`MOD_PLASMA = 34` in `lmctf60`).
pub const CAUSE_LMCTF_PLASMA: i32 = 59;
/// LMCTF native ordinals (`lmctf60/g_local.h`).
pub const LMCTF_MOD_PLASMA: i32 = 34;
pub const LMCTF_MOD_GRAPPLE: i32 = 60;

/// Classic validity for a game.
pub fn valid_classic(game: &str, id: i32) -> bool {
    id <= 33
        || (game == "xatrix" && id <= 39)
        || (game == "rogue" && (40..=55).contains(&id))
        || (game == "ctf" && id == 34)
        || (game == "lmctf" && (id == LMCTF_MOD_PLASMA || id == LMCTF_MOD_GRAPPLE))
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
pub fn cause_dispatch(
    game: &str,
    native_id: i32,
    rerelease: bool,
) -> Result<CauseDispatch, String> {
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
