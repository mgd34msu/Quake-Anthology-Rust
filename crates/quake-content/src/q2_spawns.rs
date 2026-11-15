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
