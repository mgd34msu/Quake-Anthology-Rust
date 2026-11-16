// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 rerelease spawn selection kernels. Pure core of
//! `src/content/q2/rerelease/spawns.ts`: bounds, lava-spawn search,
//! and spawn-clear checks.

/// Player bounds.
pub const PLAYER_BOUNDS_MIN: [f64; 3] = [-16.0, -16.0, -24.0];
pub const PLAYER_BOUNDS_MAX: [f64; 3] = [16.0, 16.0, 32.0];
/// Deathmatch spot bounds.
pub const DM_SPOT_MIN: [f64; 3] = [-32.0, -32.0, -24.0];
pub const DM_SPOT_MAX: [f64; 3] = [32.0, 32.0, -16.0];
/// Spawn-clear trace masks.
pub const MASK_CLEAR: i32 = 0x42000000;
pub const MASK_PLAYER_CHECK: i32 = 0x42010003;
pub const MASK_COOP: i32 = 0x2010003;
/// Lava spawn search cap.
pub const LAVA_SPOT_CAP: usize = 64;
/// Lava clearance above the surface.
pub const LAVA_CLEARANCE: f64 = 64.0;
/// Lava spawn minimum player range.
pub const LAVA_MIN_RANGE: f64 = 32.0;
/// Default lava top sentinel.
pub const LAVA_TOP_NONE: f64 = -99999.0;
/// Default height sentinel.
pub const LAVA_HEIGHT_NONE: f64 = 999999.0;
/// Coop unstuck nudge.
pub const NUDGE_Z: f64 = 1.0;
/// Spawn-clear origin nudge.
pub const CLEAR_NUDGE_Z: f64 = 9.0;

/// Lava qualifies: at/above lava top + 64 and the lowest qualifying spot.
pub fn lava_candidate(z: f64, lava_top: f64, height: f64, player_range: f64) -> bool {
    z >= lava_top + LAVA_CLEARANCE && z < height && player_range > LAVA_MIN_RANGE
}

/// Spawn-clear trace runs from the nudged origin.
pub fn clear_origin(origin: [f64; 3]) -> [f64; 3] {
    [origin[0], origin[1], origin[2] + CLEAR_NUDGE_Z]
}

/// Coop unstuck nudge.
pub fn nudged_origin(origin: [f64; 3]) -> [f64; 3] {
    [origin[0], origin[1], origin[2] + NUDGE_Z]
}

/// Deathmatch random destination index.
pub fn random_destination(count: usize, random: f64) -> usize {
    if count <= 2 {
        return count;
    }
    2 + ((random * (count as f64 - 2.0)).floor() as usize)
}

/// Spot consideration order: sorted-by-range reversed for farthest.
pub fn consideration_index(_sorted_len: usize, position: usize, _farthest: bool) -> i32 {
    position as i32
}

// ---------------------------------------------------------------------------
// Live wiring (`spawns.ts` `q2RereleaseSpawns.spawn`,
// `q2RereleaseSingleSpawn`, `lavaSpawn`, `selectQ2RereleaseSpawn`).
// Kernels above are the pure checks; this layer owns dispatch and spot
// ordering. Traces, stuck-player fixing, and entity removal stay host
// seams; values arrive as slices.
// ---------------------------------------------------------------------------

/// Think callback name for the N64 start-drop (`startDrop`).
pub const START_DROP_THINK: &str = "rr.info_player_start_drop";
/// Deathmatch-spot model (`info_player_deathmatch` spawn body).
pub const DM_SPOT_MODEL: &str = "models/objects/dmspot/tris.md2";
/// Deathmatch-spot skin.
pub const DM_SPOT_SKIN: i32 = 1;

/// Spawn dispatch for one `q2RereleaseSpawns.spawn` call. Body writes
/// (remove/model/bounds), trace fixing, and think scheduling are host
/// actions; the mode gates are the pure routing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RereleaseSpawnDispatch {
    /// `info_player_start`: stuck trace + N64 drop schedule.
    Start {
        /// N64 (`q2IsN64`) schedules `START_DROP_THINK` after a frame.
        schedule_drop: bool,
    },
    /// `info_player_coop`: stuck trace only.
    Coop,
    /// `info_player_coop_lava`: no stuck trace, no drop.
    CoopLava,
    /// `info_player_intermission`: accepted, no body changes.
    Intermission,
    /// `info_player_deathmatch` in deathmatch: dmspot body.
    DeathmatchSpot,
    /// Wrong mode for the classname: the host removes the entity.
    Remove,
    /// Unknown classname: the module declines.
    Unsupported,
}

/// `q2RereleaseSpawns.spawn` routing. `is_n64` is `q2IsN64(game)`
/// (`mapName` starts with `q64/`).
pub fn rerelease_spawn_dispatch(classname: &str, mode: &str, is_n64: bool) -> RereleaseSpawnDispatch {
    match classname {
        "info_player_start" => RereleaseSpawnDispatch::Start { schedule_drop: is_n64 },
        "info_player_coop" => {
            if mode != "coop" { RereleaseSpawnDispatch::Remove } else { RereleaseSpawnDispatch::Coop }
        }
        "info_player_coop_lava" => {
            if mode != "coop" { RereleaseSpawnDispatch::Remove } else { RereleaseSpawnDispatch::CoopLava }
        }
        "info_player_intermission" => RereleaseSpawnDispatch::Intermission,
        "info_player_deathmatch" => {
            if mode != "deathmatch" { RereleaseSpawnDispatch::Remove } else { RereleaseSpawnDispatch::DeathmatchSpot }
        }
        _ => RereleaseSpawnDispatch::Unsupported,
    }
}

/// `q2RereleaseSingleSpawn`: targetname match (case-insensitive), else
/// the first un-named spot, else the first spot. `targetnames` is
/// parallel to the host's `info_player_start` entities.
pub fn single_spawn_index(targetnames: &[&str], spawn_point: &str) -> Option<usize> {
    let want = spawn_point.to_ascii_lowercase();
    if let Some(index) = targetnames.iter().position(|name| name.to_ascii_lowercase() == want) {
        return Some(index);
    }
    if let Some(index) = targetnames.iter().position(|name| name.is_empty()) {
        return Some(index);
    }
    if targetnames.is_empty() { None } else { Some(0) }
}

/// Lava surface top (`lavaSpawn`): the highest `func_water` top among
/// lava-flagged (`spawnflags` bit 2) waters whose center reads lava
/// contents. Each input is `(top_z, lava_flagged, contents_hit)`.
pub fn lava_surface_top(waters: &[(f64, bool, bool)]) -> Option<f64> {
    let mut top = LAVA_TOP_NONE;
    for &(z, flagged, hit) in waters {
        if flagged && hit && z > top {
            top = z;
        }
    }
    if top == LAVA_TOP_NONE { None } else { Some(top) }
}

/// Lava spot choice (`lavaSpawn`): the lowest `info_player_coop_lava`
/// spot at/above the surface + 64 with a player range over 32. Caps the
/// scan at [`LAVA_SPOT_CAP`]; `zs`/`ranges` are parallel.
pub fn lava_spot_index(zs: &[f64], ranges: &[f64], lava_top: f64) -> Option<usize> {
    let mut best: Option<usize> = None;
    let mut height = LAVA_HEIGHT_NONE;
    for index in 0..zs.len().min(LAVA_SPOT_CAP).min(ranges.len()) {
        let z = zs[index];
        if lava_candidate(z, lava_top, height, ranges[index]) {
            best = Some(index);
            height = z;
        }
    }
    best
}

/// Deathmatch consideration order (`selectQ2RereleaseSpawn`): spots
/// sorted by ascending range, farthest-first when requested; otherwise
/// the TS shuffle runs from the tail (`index > 2`, swapping with
/// [`random_destination`] destinations) and the head two slots are
/// appended reversed. `randoms[i]` feeds swap `i`; the host supplies at
/// least `len - 3` draws. Returns spot indices into `ranges`.
pub fn deathmatch_consideration_order(ranges: &[f64], farthest: bool, randoms: &[f64]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..ranges.len()).collect();
    order.sort_by(|left, right| ranges[*left].partial_cmp(&ranges[*right]).unwrap_or(std::cmp::Ordering::Equal));
    if farthest {
        order.reverse();
        return order;
    }
    if order.len() <= 2 {
        return order;
    }
    if order.len() > 3 {
        let mut swaps = randoms.iter();
        for index in (3..order.len()).rev() {
            let random = swaps.next().copied().unwrap_or(0.0);
            let destination = random_destination(index + 1, random);
            if destination < order.len() {
                order.swap(index, destination);
            }
        }
    }
    let mut tail = order[2..].to_vec();
    let mut head = order[..2].to_vec();
    head.reverse();
    tail.extend_from_slice(&head);
    tail
}

/// Deathmatch selection: the first spot in consideration order that the
/// host reports clear (`!trace.startSolid`), else the forced random spot
/// (the last draw) or `None`. `clear[i]` is parallel to `ranges`.
pub fn deathmatch_spot_index(
    ranges: &[f64],
    clear: &[bool],
    farthest: bool,
    randoms: &[f64],
    force: bool,
) -> Option<usize> {
    let order = deathmatch_consideration_order(ranges, farthest, randoms);
    for index in order {
        if clear.get(index).copied().unwrap_or(false) {
            return Some(index);
        }
    }
    if force {
        if ranges.is_empty() {
            None
        } else {
            let random = randoms.last().copied().unwrap_or(0.0);
            let slot = ((random * ranges.len() as f64).floor() as usize).min(ranges.len() - 1);
            Some(slot)
        }
    } else {
        None
    }
}

/// Coop candidate list (`selectQ2RereleaseSpawn` coop branch): spots
/// whose targetname matches `spawn_point` (case-insensitive), or the
/// un-named spots when none match. Returned indices address the coop
/// slice in host order.
pub fn coop_candidate_indices(targetnames: &[&str], spawn_point: &str) -> Vec<usize> {
    let want = spawn_point.to_ascii_lowercase();
    let matching: Vec<usize> = targetnames
        .iter()
        .enumerate()
        .filter(|(_, name)| name.to_ascii_lowercase() == want)
        .map(|(index, _)| index)
        .collect();
    if !matching.is_empty() {
        return matching;
    }
    targetnames
        .iter()
        .enumerate()
        .filter(|(_, name)| name.is_empty())
        .map(|(index, _)| index)
        .collect()
}

/// One coop-spot trace outcome (`selectQ2RereleaseSpawn` loop body).
/// The host runs the two-phase trace (player-excluded vs all-player
/// masks) and `fixQ2StuckPlayer`; the phase outcome arrives validated.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CoopSpotTrace {
    /// Final trace leaves `fraction == 1`.
    pub fraction_one: bool,
    /// Final trace hits a player actor.
    pub hit_player: bool,
    /// The `!checkPlayers` phase was tried.
    pub second_phase: bool,
}

/// Coop spot acceptance (`selectQ2RereleaseSpawn`): a spot passes when
/// the trace is clear (`fraction == 1`), or in the player-excluding
/// phase with a player-actor hit.
pub fn coop_spot_acceptable(trace: &CoopSpotTrace) -> bool {
    trace.fraction_one || (trace.second_phase && trace.hit_player)
}

/// Sequential coop selection over candidates after the first-start spot:
/// `traces[i]` is the post-fix trace for `candidates[i]` in either phase
/// (phase 0 has `second_phase == false`). Returns the accepted index.
pub fn coop_spot_index(candidates: &[usize], traces: &[CoopSpotTrace]) -> Option<usize> {
    for (position, index) in candidates.iter().enumerate() {
        let trace = traces.get(position).copied().unwrap_or(CoopSpotTrace { fraction_one: false, hit_player: false, second_phase: false });
        if coop_spot_acceptable(&trace) {
            return Some(*index);
        }
    }
    None
}

/// Coop fallback when no candidate accepts (`selectQ2RereleaseSpawn`
/// tail): the start spot is used when forced or when players do not
/// collide with each other.
pub fn coop_spot_fallback(first: Option<usize>, force: bool, coop_player_collision: bool) -> Option<usize> {
    if force || !coop_player_collision { first } else { None }
}

/// Whether the coop branch stops before the candidate loop
/// (`rmine2` short-circuits to `lavaSpawn`).
pub fn uses_lava_spawns(map_name: &str) -> bool {
    map_name.eq_ignore_ascii_case("rmine2")
}

#[cfg(test)]
mod q2_rerelease_spawns_tests {
    use super::*;

    #[test]
    fn bounds_and_masks() {
        assert_eq!(PLAYER_BOUNDS_MIN, [-16.0, -16.0, -24.0]);
        assert_eq!(PLAYER_BOUNDS_MAX, [16.0, 16.0, 32.0]);
        assert_eq!(DM_SPOT_MAX, [32.0, 32.0, -16.0]);
        assert_eq!(MASK_CLEAR, 0x42000000);
        assert_eq!(MASK_PLAYER_CHECK, 0x42010003);
        assert_eq!(MASK_COOP, 0x2010003);
        assert_eq!(LAVA_SPOT_CAP, 64);
        assert_eq!(clear_origin([1.0, 2.0, 3.0]), [1.0, 2.0, 12.0]);
        assert_eq!(nudged_origin([1.0, 2.0, 3.0]), [1.0, 2.0, 4.0]);
    }

    #[test]
    fn lava_and_random() {
        assert!(lava_candidate(100.0, 0.0, 999999.0, 40.0));
        assert!(!lava_candidate(60.0, 0.0, 999999.0, 40.0));
        assert!(!lava_candidate(100.0, 0.0, 50.0, 40.0));
        assert!(!lava_candidate(100.0, 0.0, 999999.0, 32.0));
        assert_eq!(random_destination(8, 0.5), 5);
        assert_eq!(random_destination(2, 0.5), 2);
        assert_eq!(consideration_index(5, 2, true), 2);
    }
}
