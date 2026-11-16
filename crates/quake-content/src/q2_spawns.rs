// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 player spawn selection. Port of `src/content/q2/base/player/spawns.ts`
//! (host entity/actor lookups parameterized; think callbacks are host wiring).

/// Default closest-player range when nobody is alive.
pub const NO_PLAYER_RANGE: f64 = 9999999.0;
/// Closest-range default in the non-shifting slot scan.
pub const SLOT_RANGE: f64 = 99999.0;

/// Maps with fixed coop spawn fixing.
pub const FIXED_COOP_MAPS: &[&str] = &[
    "jail2", "jail4", "mine1", "mine2", "mine3", "mine4", "lab", "boss1", "fact3", "biggun",
    "space", "command", "power2", "strike",
];

/// Whether the map uses the fixed coop spot fixer.
pub fn fixed_coop_map(map_name: &str) -> bool {
    FIXED_COOP_MAPS.contains(&map_name.to_ascii_lowercase().as_str())
}

/// Farthest-spot selection when deathmatch flag 512 is set.
/// `ranges[i]` is the closest-player range of spot i (or NO_PLAYER_RANGE).
pub fn farthest_spot(ranges: &[f64]) -> Option<usize> {
    let mut best = 0.0;
    let mut spot: Option<usize> = None;
    for (i, &distance) in ranges.iter().enumerate() {
        if distance > best {
            best = distance;
            spot = Some(i);
        }
    }
    if spot.is_none() && !ranges.is_empty() {
        return Some(0);
    }
    spot
}

/// Non-shifting first/second closest-slot scan. Returns (first, second) spot
/// indices (None for a slot never filled).
pub fn closest_slots(ranges: &[f64]) -> (Option<usize>, Option<usize>) {
    let mut first: Option<usize> = None;
    let mut second: Option<usize> = None;
    let mut first_range = SLOT_RANGE;
    let mut second_range = SLOT_RANGE;
    for (i, &range) in ranges.iter().enumerate() {
        if range < first_range {
            first_range = range;
            first = Some(i);
        } else if range < second_range {
            second_range = range;
            second = Some(i);
        }
    }
    (first, second)
}

/// Classic deathmatch spot pick: candidates = all spots minus the two
/// closest slots (when more than 2 spots), random among the rest.
/// `random` is the [0,1) host random value.
pub fn deathmatch_spot(ranges: &[f64], random: f64) -> Option<usize> {
    let n = ranges.len();
    let count = if n <= 2 { n } else { n - 2 };
    if count == 0 {
        return None;
    }
    let (first, second) = closest_slots(ranges);
    let skip = |i: usize| n > 2 && (Some(i) == first || Some(i) == second);
    let mut selection = (random * count as f64).floor() as i64;
    for i in 0..n {
        if skip(i) {
            selection += 1;
        }
        if selection == 0 {
            return Some(i);
        }
        selection -= 1;
    }
    None
}

/// Coop spawn target match by targetname (case-insensitive).
pub fn coop_spot<'a>(targetnames: &[&'a str], slot: usize, spawn_point: &str) -> Option<&'a str> {
    let want = spawn_point.to_ascii_lowercase();
    targetnames
        .iter()
        .filter(|t| t.to_ascii_lowercase() == want)
        .nth(slot.saturating_sub(1))
        .copied()
}

/// Start-spot match: empty spawn point matches empty targetname, else
/// case-insensitive name; empty point with no match falls back to the first.
pub fn start_spot<'a>(targetnames: &[&'a str], spawn_point: &str) -> Option<&'a str> {
    let want = spawn_point.to_ascii_lowercase();
    let found = targetnames
        .iter()
        .find(|t| {
            if spawn_point.is_empty() {
                t.is_empty()
            } else {
                t.to_ascii_lowercase() == want
            }
        })
        .copied();
    found.or_else(|| {
        if spawn_point.is_empty() {
            targetnames.first().copied()
        } else {
            None
        }
    })
}

/// `q2SpawnOrigin`: body origin lifted 10 units for the spawn.
pub fn q2_spawn_origin(origin: [f64; 3]) -> [f64; 3] {
    [origin[0], origin[1], origin[2] + 10.0]
}

// ---------------------------------------------------------------------------
// `q2PlayerSpawns` spawn dispatch + coop thinks (`spawns.ts`).
// ---------------------------------------------------------------------------

/// Coop creation spot targetname (`SP_CreateCoopSpots`).
pub const COOP_CREATION_TARGET: &str = "jail3";
/// Think delay for both coop thinks.
pub const COOP_THINK_DELAY: f64 = 0.1;
/// Max distance for `SP_FixCoopSpots` to inherit a start targetname.
pub const COOP_FIX_RANGE: f64 = 384.0;

/// Dispatch decision for one `q2PlayerSpawns.spawn` call over a spawn
/// classname. Body writes (remove/model/bounds) and think scheduling are
/// host actions; the mode gates and schedule flags are the pure routing.
#[derive(Clone, Debug, PartialEq)]
pub enum SpawnDispatch {
    /// `info_player_start`: schedule `SP_CreateCoopSpots` iff coop+security.
    Start { schedule_creation: bool },
    /// `info_player_deathmatch` in deathmatch: dmspot model.
    DeathmatchSpot { model: &'static str, skin: i32 },
    /// `info_player_coop`: schedule `SP_FixCoopSpots` on fixed maps.
    CoopSpot { schedule_fix: bool },
    /// `info_player_intermission`: accepted, no body changes.
    Intermission,
    /// Non-deathmatch dmspot / non-coop coop spot: remove the entity.
    Remove,
    /// Unknown classname: reject.
    Unsupported,
}

/// `q2PlayerSpawns.spawn` routing (security map schedules creation spots).
pub fn player_spawn_dispatch(classname: &str, mode: &str, map_name: &str) -> SpawnDispatch {
    match classname {
        "info_player_start" => SpawnDispatch::Start {
            schedule_creation: mode == "coop" && map_name.to_ascii_lowercase() == "security",
        },
        "info_player_deathmatch" => {
            if mode != "deathmatch" {
                SpawnDispatch::Remove
            } else {
                SpawnDispatch::DeathmatchSpot {
                    model: "models/objects/dmspot/tris.md2",
                    skin: 1,
                }
            }
        }
        "info_player_coop" => {
            if mode != "coop" {
                SpawnDispatch::Remove
            } else {
                SpawnDispatch::CoopSpot {
                    schedule_fix: fixed_coop_map(map_name),
                }
            }
        }
        "info_player_intermission" => SpawnDispatch::Intermission,
        _ => SpawnDispatch::Unsupported,
    }
}

/// `SP_FixCoopSpots` target copy: nearest start spot within 384 units with
/// a non-empty targetname wins; copies it when it differs (case-insensitive).
/// `starts` is in source-slot order; the first qualifying spot ends the scan.
pub fn fix_coop_targetname(
    self_origin: [f64; 3],
    self_targetname: &str,
    starts: &[([f64; 3], &str)],
) -> Option<String> {
    for &(origin, targetname) in starts {
        if targetname.is_empty() {
            continue;
        }
        let dx = origin[0] - self_origin[0];
        let dy = origin[1] - self_origin[1];
        let dz = origin[2] - self_origin[2];
        let distance = (dx * dx + dy * dy + dz * dz).sqrt();
        if distance < COOP_FIX_RANGE {
            if self_targetname.to_ascii_lowercase() != targetname.to_ascii_lowercase() {
                return Some(targetname.to_string());
            }
            return None;
        }
    }
    None
}

/// Spawn spot family chosen by `selectQ2Spawn`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpawnFamily {
    Deathmatch,
    Coop,
    Start,
}

/// `selectQ2Spawn` composition over per-family spot-index slices.
/// `dm_ranges` / `coop_targetnames` / `start_targetnames` are parallel to
/// the host's `q2EntitiesNamed` result order for each classname; the
/// returned index addresses the winning slice. Host entity lookup + throw
/// for the empty result stays a seam.
pub fn select_q2_spawn<'a>(
    mode: &str,
    dm512: bool,
    slot: i32,
    spawn_point: &str,
    dm_ranges: &[f64],
    random: f64,
    coop_targetnames: &[&'a str],
    start_targetnames: &[&'a str],
    map_name: &str,
) -> Result<(SpawnFamily, usize), String> {
    if mode == "deathmatch" {
        let pick = if dm512 {
            farthest_spot(dm_ranges)
        } else {
            deathmatch_spot(dm_ranges, random)
        };
        if let Some(index) = pick {
            return Ok((SpawnFamily::Deathmatch, index));
        }
    } else if mode == "coop" && slot != 0 {
        let want = spawn_point.to_ascii_lowercase();
        let mut seen = 0usize;
        for (index, target) in coop_targetnames.iter().enumerate() {
            if target.to_ascii_lowercase() == want {
                seen += 1;
                if seen == slot as usize {
                    return Ok((SpawnFamily::Coop, index));
                }
            }
        }
    }
    let want = spawn_point.to_ascii_lowercase();
    for (index, target) in start_targetnames.iter().enumerate() {
        let found = if spawn_point.is_empty() {
            target.is_empty()
        } else {
            target.to_ascii_lowercase() == want
        };
        if found {
            return Ok((SpawnFamily::Start, index));
        }
    }
    if spawn_point.is_empty() {
        if let Some(index) = start_targetnames.first().map(|_| 0) {
            return Ok((SpawnFamily::Start, index));
        }
    }
    Err(format!(
        "No Q2 player spawn for '{}' on {}",
        spawn_point, map_name
    ))
}

/// Kill-box damage per trace hit (means 21, flags 32).
pub const KILL_BOX_DAMAGE: i32 = 100000;
pub const KILL_BOX_MEANS: i32 = 21;
pub const KILL_BOX_FLAGS: i32 = 32;

/// Coop spot creation (security map): three spots.
pub const COOP_CREATION_SPOTS: [(f64, f64, f64); 3] = [
    (124.0, -164.0, 80.0),
    (252.0, -164.0, 80.0),
    (316.0, -164.0, 80.0),
];
pub const COOP_VIEW_ANGLES: [f64; 3] = [0.0, 90.0, 0.0];

#[cfg(test)]
mod spawn_tests {
    use super::*;

    #[test]
    fn range_cases() {
        assert_eq!(farthest_spot(&[]), None);
        assert_eq!(farthest_spot(&[5.0, 0.0]), Some(0));
        assert_eq!(farthest_spot(&[0.0, 7.0, 3.0]), Some(1));
        assert_eq!(farthest_spot(&[0.0, 0.0]), Some(0));
        assert_eq!(closest_slots(&[10.0, 5.0, 20.0, 7.0]), (Some(1), Some(3)));
        assert_eq!(closest_slots(&[3.0]), (Some(0), None));
    }

    #[test]
    fn deathmatch_cases() {
        // 4 spots, ranges 10/5/20/7: closest two are idx1(5), idx3(7).
        // count = 2, random 0.0 -> selection 0 -> idx0 (not skipped)
        assert_eq!(deathmatch_spot(&[10.0, 5.0, 20.0, 7.0], 0.0), Some(0));
        // random 0.9 -> selection floor(1.8)=1 -> skip idx1 (+1)=2... walk:
        // i0: sel 1 -> 0 after dec; i1 skipped: sel 1; i2: sel 0 -> picked idx2
        assert_eq!(deathmatch_spot(&[10.0, 5.0, 20.0, 7.0], 0.9), Some(2));
        // 2 spots: count 2, no skip
        assert_eq!(deathmatch_spot(&[3.0, 9.0], 0.9), Some(1));
        assert_eq!(deathmatch_spot(&[3.0, 9.0], 0.0), Some(0));
        // 1 spot
        assert_eq!(deathmatch_spot(&[3.0], 0.5), Some(0));
        assert_eq!(deathmatch_spot(&[], 0.5), None);
    }

    #[test]
    fn spot_match_cases() {
        assert_eq!(coop_spot(&["a", "B", "A2"], 1, "b"), Some("B"));
        assert_eq!(coop_spot(&["a", "B"], 0, "a"), Some("a"));
        assert_eq!(start_spot(&["x", ""], ""), Some(""));
        assert_eq!(start_spot(&["X", "Y"], "y"), Some("Y"));
        assert_eq!(start_spot(&["x"], ""), Some("x"));
        assert_eq!(start_spot(&["x"], "missing"), None);
        assert!(fixed_coop_map("JAIL2"));
        assert!(!fixed_coop_map("jail3"));
        assert_eq!(KILL_BOX_DAMAGE, 100000);
        assert_eq!(q2_spawn_origin([1.0, 2.0, 3.0]), [1.0, 2.0, 13.0]);
    }
}
