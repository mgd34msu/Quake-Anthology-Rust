// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 rerelease spawn selection kernels plus live spawn/select
//! execution. Pure core of `src/content/q2/rerelease/spawns.ts`:
//! bounds, lava-spawn search, spawn-clear checks, and the host-seam
//! execution/composition legs below.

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
/// Spawn-entry stuck-check trace mask (TS literal `mask: 1`).
pub const MASK_STUCK: i32 = 1;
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
// Pure dispatch + selection kernels (`spawns.ts`
// `q2RereleaseSpawns.spawn` routing, `q2RereleaseSingleSpawn`,
// `lavaSpawn`, `selectQ2RereleaseSpawn` legs). Traces, stuck-player
// fixing, and entity removal stay host seams; values arrive as slices.
// Live execution over the [`RereleaseSpawnHost`] seam lives after
// [`uses_lava_spawns`].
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
    /// `info_player_coop`: stuck trace + N64 drop schedule.
    Coop,
    /// `info_player_coop_lava`: stuck trace only; TS skips the drop
    /// schedule for lava spots (`name !== "info_player_coop_lava"`).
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
pub fn rerelease_spawn_dispatch(
    classname: &str,
    mode: &str,
    is_n64: bool,
) -> RereleaseSpawnDispatch {
    match classname {
        "info_player_start" => RereleaseSpawnDispatch::Start {
            schedule_drop: is_n64,
        },
        "info_player_coop" => {
            if mode != "coop" {
                RereleaseSpawnDispatch::Remove
            } else {
                RereleaseSpawnDispatch::Coop
            }
        }
        "info_player_coop_lava" => {
            if mode != "coop" {
                RereleaseSpawnDispatch::Remove
            } else {
                RereleaseSpawnDispatch::CoopLava
            }
        }
        "info_player_intermission" => RereleaseSpawnDispatch::Intermission,
        "info_player_deathmatch" => {
            if mode != "deathmatch" {
                RereleaseSpawnDispatch::Remove
            } else {
                RereleaseSpawnDispatch::DeathmatchSpot
            }
        }
        _ => RereleaseSpawnDispatch::Unsupported,
    }
}

/// `q2RereleaseSingleSpawn`: targetname match (case-insensitive), else
/// the first un-named spot, else the first spot. `targetnames` is
/// parallel to the host's `info_player_start` entities.
pub fn single_spawn_index(targetnames: &[&str], spawn_point: &str) -> Option<usize> {
    let want = spawn_point.to_ascii_lowercase();
    if let Some(index) = targetnames
        .iter()
        .position(|name| name.to_ascii_lowercase() == want)
    {
        return Some(index);
    }
    if let Some(index) = targetnames.iter().position(|name| name.is_empty()) {
        return Some(index);
    }
    if targetnames.is_empty() {
        None
    } else {
        Some(0)
    }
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
    if top == LAVA_TOP_NONE {
        None
    } else {
        Some(top)
    }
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
pub fn deathmatch_consideration_order(
    ranges: &[f64],
    farthest: bool,
    randoms: &[f64],
) -> Vec<usize> {
    let mut order: Vec<usize> = (0..ranges.len()).collect();
    order.sort_by(|left, right| {
        ranges[*left]
            .partial_cmp(&ranges[*right])
            .unwrap_or(std::cmp::Ordering::Equal)
    });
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
        let trace = traces.get(position).copied().unwrap_or(CoopSpotTrace {
            fraction_one: false,
            hit_player: false,
            second_phase: false,
        });
        if coop_spot_acceptable(&trace) {
            return Some(*index);
        }
    }
    None
}

/// Coop fallback when no candidate accepts (`selectQ2RereleaseSpawn`
/// tail): the start spot is used when forced or when players do not
/// collide with each other.
pub fn coop_spot_fallback(
    first: Option<usize>,
    force: bool,
    coop_player_collision: bool,
) -> Option<usize> {
    if force || !coop_player_collision {
        first
    } else {
        None
    }
}

/// Whether the coop branch stops before the candidate loop
/// (`rmine2` short-circuits to `lavaSpawn`).
pub fn uses_lava_spawns(map_name: &str) -> bool {
    map_name.eq_ignore_ascii_case("rmine2")
}

// ---------------------------------------------------------------------------
// Live execution + `selectSpawn` composition (`spawns.ts`
// `q2RereleaseSpawns.spawn`, `selectQ2RereleaseSpawn`; composition
// `rerelease/players.ts` `putInServer`). The pure kernels above stay;
// this layer is the live execution the host runs over the
// [`RereleaseSpawnHost`] seam. Stuck-player fixing is the
// `q2_character_resources::fix_stuck_player` port of
// `fixQ2StuckPlayer` (its internal probes run under mask `0x2010003`
// with `exclude` = just the moving player, as in TS); the spawn
// entry trace and the model/solid/schedule writes stay host-side.
// ---------------------------------------------------------------------------

use crate::q2_character_resources::{fix_stuck_player, LandmarkTraceHit};

/// Spawn entity view (`Q2Entity` + `BodyState` subset). Lists arrive
/// in `game.entities` order so the TS scan order (`q2EntitiesNamed`
/// slot sort) is preserved. `bounds_min`/`bounds_max` carry the body
/// bounds the lava scan reads (center, top); only `func_water` bodies
/// are read that way by selection.
#[derive(Clone, Debug, PartialEq)]
pub struct RereleaseSpawnSpot {
    /// `entity.actor.id`.
    pub actor: u32,
    /// `entity.classname`.
    pub classname: String,
    /// `entity.targetname`.
    pub targetname: String,
    /// `game.body(entity).origin`.
    pub origin: [f64; 3],
    /// `game.body(entity).angles`.
    pub angles: [f64; 3],
    /// `game.body(entity).bounds.min`.
    pub bounds_min: [f64; 3],
    /// `game.body(entity).bounds.max`.
    pub bounds_max: [f64; 3],
    /// `entity.spawnflags` (`func_water` lava flag bit 2).
    pub spawnflags: i32,
}

/// One `game.host.trace` request the spawn/select legs issue.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpawnTraceRequest {
    pub start: [f64; 3],
    pub bounds_min: [f64; 3],
    pub bounds_max: [f64; 3],
    pub end: [f64; 3],
    pub ignore: u32,
    pub mask: i32,
    /// `exclude` covers all players (`checkPlayers == false`) instead
    /// of just `ignore` (`game.host.players()` in TS).
    pub exclude_all_players: bool,
}

/// One `game.host.trace` answer. `hit_player` is
/// `hit.kind === "actor" && game.host.isPlayer(hit.actor)` in TS.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpawnTrace {
    pub start_solid: bool,
    pub fraction: f64,
    pub end: [f64; 3],
    pub hit_player: bool,
}

/// Host seam for the live rerelease spawn module (`q2RereleaseSpawns`,
/// `Q2GameServices` + `Q2FoundationHost` subset). Entity views arrive
/// in `game.entities` order; traces, stuck fixing, and write legs
/// stay host-owned.
pub trait RereleaseSpawnHost {
    /// `game.options.mode`.
    fn mode(&self) -> &str;
    /// `game.options.mapName`.
    fn map_name(&self) -> &str;
    /// `q2IsN64` (`mapName` starts with `q64/`).
    fn is_n64(&self) -> bool {
        self.map_name().starts_with("q64/")
    }
    /// `q2EntitiesNamed(game, classname)` in slot order.
    fn spots_named(&self, classname: &str) -> Vec<RereleaseSpawnSpot>;
    /// `q2PlayersRange` for a spot origin (nearest live player body).
    fn players_range(&self, origin: [f64; 3]) -> f64;
    /// `game.host.pointContents`.
    fn point_contents(&self, point: [f64; 3]) -> i32;
    /// `game.host.trace`.
    fn spawn_trace(&self, request: &SpawnTraceRequest) -> SpawnTrace;
    /// `game.host.random()`.
    fn random(&mut self) -> f64;
    /// `game.remove(entity)`.
    fn remove(&mut self, actor: u32);
    /// Deathmatch-spot body writes (model, skin, bounds, `solid("box")`,
    /// `show`).
    fn set_dm_spot(&mut self, actor: u32);
    /// `game.move(entity, { origin })`.
    fn set_origin(&mut self, actor: u32, origin: [f64; 3]);
    /// `game.schedule(entity, game.host.frameSeconds(), startDrop)`
    /// (N64 only).
    fn schedule_drop(&mut self, actor: u32);
    /// `game.body(entity).origin`.
    fn body_origin(&self, actor: u32) -> [f64; 3];
}

/// `q2RereleaseSpawns.spawn` execution plan. `accepted` is the TS
/// return value (`true` claims the spawn, including removals); the
/// host has already executed the dispatch legs through
/// [`Q2RereleaseSpawns::spawn`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RereleaseSpawnExecution {
    pub accepted: bool,
    pub dispatch: RereleaseSpawnDispatch,
}

/// `fixQ2StuckPlayer` over the spawn seam (internal probes under mask
/// `0x2010003`, `exclude` = just the moving actor, as in TS).
fn fix_spawn_stuck(
    host: &dyn RereleaseSpawnHost,
    actor: u32,
    origin: [f64; 3],
    bounds: ([f64; 3], [f64; 3]),
) -> Option<[f64; 3]> {
    fix_stuck_player(actor as i64, origin, bounds, |request| {
        let trace = host.spawn_trace(&SpawnTraceRequest {
            start: request.start,
            bounds_min: request.bounds_min,
            bounds_max: request.bounds_max,
            end: request.end,
            ignore: request.ignore as u32,
            mask: request.mask,
            exclude_all_players: false,
        });
        LandmarkTraceHit {
            start_solid: trace.start_solid,
            end: trace.end,
        }
    })
}

/// Live rerelease player spawn module (`q2RereleaseSpawns`).
#[derive(Clone, Copy, Debug, Default)]
pub struct Q2RereleaseSpawns;

impl Q2RereleaseSpawns {
    /// Empty module.
    pub fn new() -> Self {
        Self
    }

    /// `q2RereleaseSpawns.spawn` execution: claims the known
    /// classnames, removes wrong-mode coop/deathmatch spots, stamps
    /// the dmspot body, runs the stuck trace + `fixQ2StuckPlayer`,
    /// and schedules the N64 start drop (`start`/`coop` only).
    pub fn spawn(
        &self,
        host: &mut dyn RereleaseSpawnHost,
        actor: u32,
        classname: &str,
    ) -> RereleaseSpawnExecution {
        let dispatch = rerelease_spawn_dispatch(classname, host.mode(), host.is_n64());
        match dispatch {
            RereleaseSpawnDispatch::Unsupported => RereleaseSpawnExecution {
                accepted: false,
                dispatch,
            },
            RereleaseSpawnDispatch::Remove => {
                host.remove(actor);
                RereleaseSpawnExecution {
                    accepted: true,
                    dispatch,
                }
            }
            RereleaseSpawnDispatch::Intermission => RereleaseSpawnExecution {
                accepted: true,
                dispatch,
            },
            RereleaseSpawnDispatch::DeathmatchSpot => {
                host.set_dm_spot(actor);
                RereleaseSpawnExecution {
                    accepted: true,
                    dispatch,
                }
            }
            RereleaseSpawnDispatch::Start { .. }
            | RereleaseSpawnDispatch::Coop
            | RereleaseSpawnDispatch::CoopLava => {
                let origin = host.body_origin(actor);
                let stuck = host.spawn_trace(&SpawnTraceRequest {
                    start: origin,
                    bounds_min: PLAYER_BOUNDS_MIN,
                    bounds_max: PLAYER_BOUNDS_MAX,
                    end: origin,
                    ignore: actor,
                    mask: MASK_STUCK,
                    exclude_all_players: false,
                });
                if stuck.start_solid {
                    if let Some(fixed) =
                        fix_spawn_stuck(host, actor, origin, (PLAYER_BOUNDS_MIN, PLAYER_BOUNDS_MAX))
                    {
                        host.set_origin(actor, fixed);
                    }
                }
                if matches!(dispatch, RereleaseSpawnDispatch::CoopLava) {
                    // TS: lava spots never schedule the drop.
                } else if host.is_n64() {
                    host.schedule_drop(actor);
                }
                RereleaseSpawnExecution {
                    accepted: true,
                    dispatch,
                }
            }
        }
    }

    /// `selectQ2RereleaseSpawn` execution over the host seam. Returns
    /// the picked spot body `origin`/`angles` (`putInServer` applies
    /// its own z-nudge and pitch-third rule outside the selection).
    /// `player` is the spawning player actor, `bounds` the standing
    /// bounds, `spawn_point` the rules spawn point, `force` the
    /// awaiting-timeout flag, `farthest` `deathmatchSpawnFarthest`,
    /// `coop_player_collision` `coopPlayerCollision`. The
    /// deathmatch no-spots TS throw has no throw in Rust: it is
    /// `None` (no spot), which `putInServer` turns into the awaiting
    /// camera hold.
    pub fn select_spawn(
        &self,
        host: &mut dyn RereleaseSpawnHost,
        player: u32,
        bounds: ([f64; 3], [f64; 3]),
        spawn_point: &str,
        force: bool,
        farthest: bool,
        coop_player_collision: bool,
    ) -> Option<([f64; 3], [f64; 3])> {
        match host.mode() {
            "singleplayer" => {
                let starts = host.spots_named("info_player_start");
                let names: Vec<&str> = starts.iter().map(|spot| spot.targetname.as_str()).collect();
                let index = single_spawn_index(&names, spawn_point)?;
                Some((starts[index].origin, starts[index].angles))
            }
            "deathmatch" => {
                let mut spots = host.spots_named("info_player_deathmatch");
                if spots.is_empty() {
                    spots = host.spots_named("info_player_team1");
                    spots.extend(host.spots_named("info_player_team2"));
                }
                if spots.is_empty() {
                    spots = host
                        .spots_named("info_player_start")
                        .into_iter()
                        .take(1)
                        .collect();
                }
                if spots.is_empty() {
                    return None;
                }
                let ranges: Vec<f64> = spots
                    .iter()
                    .map(|spot| host.players_range(spot.origin))
                    .collect();
                let clear: Vec<bool> = spots
                    .iter()
                    .map(|spot| {
                        let origin = clear_origin(spot.origin);
                        !host
                            .spawn_trace(&SpawnTraceRequest {
                                start: origin,
                                bounds_min: bounds.0,
                                bounds_max: bounds.1,
                                end: origin,
                                ignore: spot.actor,
                                mask: MASK_CLEAR,
                                exclude_all_players: false,
                            })
                            .start_solid
                    })
                    .collect();
                // Shuffle draws first (TS loop order), then the
                // forced-pick draw; `deathmatch_spot_index` reads the
                // forced draw from `randoms.last()`.
                let draws = if farthest {
                    if force {
                        1
                    } else {
                        0
                    }
                } else if force {
                    spots.len().saturating_sub(2)
                } else {
                    spots.len().saturating_sub(3)
                };
                let randoms: Vec<f64> = (0..draws).map(|_| host.random()).collect();
                let index = deathmatch_spot_index(&ranges, &clear, farthest, &randoms, force)?;
                Some((spots[index].origin, spots[index].angles))
            }
            _ => {
                if uses_lava_spawns(host.map_name()) {
                    let waters = host.spots_named("func_water");
                    let inputs: Vec<(f64, bool, bool)> = waters
                        .iter()
                        .map(|water| {
                            let center = [
                                water.origin[0] + (water.bounds_min[0] + water.bounds_max[0]) * 0.5,
                                water.origin[1] + (water.bounds_min[1] + water.bounds_max[1]) * 0.5,
                                water.origin[2] + (water.bounds_min[2] + water.bounds_max[2]) * 0.5,
                            ];
                            (
                                water.origin[2] + water.bounds_max[2],
                                (water.spawnflags & 2) != 0,
                                (host.point_contents(center) & 56) != 0,
                            )
                        })
                        .collect();
                    let top = lava_surface_top(&inputs)?;
                    let lavas = host.spots_named("info_player_coop_lava");
                    let zs: Vec<f64> = lavas
                        .iter()
                        .take(LAVA_SPOT_CAP)
                        .map(|spot| spot.origin[2])
                        .collect();
                    let ranges: Vec<f64> = lavas
                        .iter()
                        .take(LAVA_SPOT_CAP)
                        .map(|spot| host.players_range(spot.origin))
                        .collect();
                    let index = lava_spot_index(&zs, &ranges, top)?;
                    Some((lavas[index].origin, lavas[index].angles))
                } else {
                    self.select_coop_spawn(
                        host,
                        player,
                        bounds,
                        spawn_point,
                        force,
                        coop_player_collision,
                    )
                }
            }
        }
    }

    /// Coop leg of [`Q2RereleaseSpawns::select_spawn`]: `[first,
    /// ...candidates]` per phase (`checkPlayers` true, then false).
    fn select_coop_spawn(
        &self,
        host: &mut dyn RereleaseSpawnHost,
        player: u32,
        bounds: ([f64; 3], [f64; 3]),
        spawn_point: &str,
        force: bool,
        coop_player_collision: bool,
    ) -> Option<([f64; 3], [f64; 3])> {
        let starts = host.spots_named("info_player_start");
        let start_names: Vec<&str> = starts.iter().map(|spot| spot.targetname.as_str()).collect();
        let first =
            single_spawn_index(&start_names, spawn_point).map(|index| starts[index].clone());
        let coop = host.spots_named("info_player_coop");
        let coop_names: Vec<&str> = coop.iter().map(|spot| spot.targetname.as_str()).collect();
        let candidates = coop_candidate_indices(&coop_names, spawn_point);
        let mut legs: Vec<RereleaseSpawnSpot> = first.iter().cloned().collect();
        legs.extend(candidates.iter().map(|index| coop[*index].clone()));
        let leg_indices: Vec<usize> = (0..legs.len()).collect();
        for check_players in [true, false] {
            let traces: Vec<CoopSpotTrace> =
                legs.iter()
                    .map(|spot| {
                        coop_phase_trace(host, spot.origin, player, bounds, check_players)
                            .unwrap_or(CoopSpotTrace {
                                fraction_one: false,
                                hit_player: false,
                                second_phase: !check_players,
                            })
                    })
                    .collect();
            if let Some(index) = coop_spot_index(&leg_indices, &traces) {
                return Some((legs[index].origin, legs[index].angles));
            }
        }
        let first_leg = if first.is_some() { Some(0) } else { None };
        let index = coop_spot_fallback(first_leg, force, coop_player_collision)?;
        Some((legs[index].origin, legs[index].angles))
    }
}

/// One coop spot/phase probe (`selectQ2RereleaseSpawn` inner body):
/// the nudge/fix retried trace, or `None` when `fixQ2StuckPlayer`
/// failed (TS `continue`).
fn coop_phase_trace(
    host: &dyn RereleaseSpawnHost,
    spot_origin: [f64; 3],
    player: u32,
    bounds: ([f64; 3], [f64; 3]),
    check_players: bool,
) -> Option<CoopSpotTrace> {
    let mask = if check_players {
        MASK_PLAYER_CHECK
    } else {
        MASK_COOP
    };
    let probe = |origin: [f64; 3]| {
        host.spawn_trace(&SpawnTraceRequest {
            start: origin,
            bounds_min: bounds.0,
            bounds_max: bounds.1,
            end: origin,
            ignore: player,
            mask,
            exclude_all_players: !check_players,
        })
    };
    let mut origin = spot_origin;
    let mut result = probe(origin);
    if result.start_solid && !result.hit_player {
        origin = [origin[0], origin[1], origin[2] + NUDGE_Z];
        result = probe(origin);
    }
    if result.start_solid && !result.hit_player {
        origin = fix_spawn_stuck(host, player, origin, bounds)?;
        result = probe(origin);
    }
    Some(CoopSpotTrace {
        fraction_one: result.fraction == 1.0,
        hit_player: result.hit_player,
        second_phase: !check_players,
    })
}

// ---------------------------------------------------------------------------
// Snapshot [`RereleaseSpawnHost`] + player-hooks `selectSpawn`
// composition (`rerelease/players.ts` `putInServer`). The snapshot
// holds the entity views and player bodies the selection reads (in
// `game.entities` order, so the TS scan order is preserved);
// `contents`/`traces` record exact-request host answers, any other
// request reads the defaults; `remove` records the `game.remove`
// target in `removed` instead of deleting; the live session host
// deletes. `random` replays `randoms` in order (`0.0` past the end).
// ---------------------------------------------------------------------------

/// Owned snapshot [`RereleaseSpawnHost`]: the views the spawn/select
/// legs need, held by value.
#[derive(Clone, Debug, PartialEq)]
pub struct RereleaseSpawnHostData {
    pub mode: String,
    pub map: String,
    pub spots: Vec<RereleaseSpawnSpot>,
    /// `(body origin, combat health)` for `q2PlayersRange`.
    pub players: Vec<([f64; 3], f64)>,
    pub contents: Vec<([f64; 3], i32)>,
    pub default_contents: i32,
    pub traces: Vec<(SpawnTraceRequest, SpawnTrace)>,
    pub default_trace: SpawnTrace,
    pub randoms: Vec<f64>,
    pub random_cursor: usize,
    pub removed: Vec<u32>,
    pub dmspots: Vec<u32>,
    pub moved: Vec<(u32, [f64; 3])>,
    pub drop_scheduled: Vec<u32>,
}

impl RereleaseSpawnHostData {
    /// Snapshot host with no recorded contents, traces, or removals.
    pub fn new(
        mode: &str,
        map: &str,
        spots: Vec<RereleaseSpawnSpot>,
        players: Vec<([f64; 3], f64)>,
    ) -> Self {
        RereleaseSpawnHostData {
            mode: mode.to_string(),
            map: map.to_string(),
            spots,
            players,
            contents: Vec::new(),
            default_contents: 0,
            traces: Vec::new(),
            default_trace: SpawnTrace {
                start_solid: false,
                fraction: 1.0,
                end: [0.0, 0.0, 0.0],
                hit_player: false,
            },
            randoms: Vec::new(),
            random_cursor: 0,
            removed: Vec::new(),
            dmspots: Vec::new(),
            moved: Vec::new(),
            drop_scheduled: Vec::new(),
        }
    }
}

impl RereleaseSpawnHost for RereleaseSpawnHostData {
    fn mode(&self) -> &str {
        &self.mode
    }

    fn map_name(&self) -> &str {
        &self.map
    }

    fn is_n64(&self) -> bool {
        self.map.starts_with("q64/")
    }

    fn spots_named(&self, classname: &str) -> Vec<RereleaseSpawnSpot> {
        self.spots
            .iter()
            .filter(|spot| spot.classname == classname)
            .cloned()
            .collect()
    }

    fn players_range(&self, origin: [f64; 3]) -> f64 {
        let mut closest: f64 = 9999999.0;
        for (player_origin, health) in &self.players {
            if *health > 0.0 {
                let dx = player_origin[0] - origin[0];
                let dy = player_origin[1] - origin[1];
                let dz = player_origin[2] - origin[2];
                closest = closest.min((dx * dx + dy * dy + dz * dz).sqrt());
            }
        }
        closest
    }

    fn point_contents(&self, point: [f64; 3]) -> i32 {
        for (contents_point, contents) in &self.contents {
            if *contents_point == point {
                return *contents;
            }
        }
        self.default_contents
    }

    fn spawn_trace(&self, request: &SpawnTraceRequest) -> SpawnTrace {
        for (trace_request, trace) in &self.traces {
            if *trace_request == *request {
                return *trace;
            }
        }
        self.default_trace
    }

    fn random(&mut self) -> f64 {
        let value = self.randoms.get(self.random_cursor).copied().unwrap_or(0.0);
        self.random_cursor += 1;
        value
    }

    fn remove(&mut self, actor: u32) {
        self.removed.push(actor);
    }

    fn set_dm_spot(&mut self, actor: u32) {
        self.dmspots.push(actor);
    }

    fn set_origin(&mut self, actor: u32, origin: [f64; 3]) {
        self.moved.push((actor, origin));
    }

    fn schedule_drop(&mut self, actor: u32) {
        self.drop_scheduled.push(actor);
    }

    fn body_origin(&self, actor: u32) -> [f64; 3] {
        self.spots
            .iter()
            .find(|spot| spot.actor == actor)
            .map(|spot| spot.origin)
            .unwrap_or([0.0, 0.0, 0.0])
    }
}

/// Player-hooks `selectSpawn` composition (`rerelease/players.ts`
/// `putInServer`): the squad-spawn hooks leg
/// (`this.hooks.selectSpawn` / `squadSpawns`) wins; the
/// `selectQ2RereleaseSpawn` leg runs only when `hooks_spawn` is
/// `None`.
pub fn compose_rerelease_select_spawn(
    hooks_spawn: Option<([f64; 3], [f64; 3])>,
    spawns: &Q2RereleaseSpawns,
    host: &mut dyn RereleaseSpawnHost,
    player: u32,
    bounds: ([f64; 3], [f64; 3]),
    spawn_point: &str,
    force: bool,
    farthest: bool,
    coop_player_collision: bool,
) -> Option<([f64; 3], [f64; 3])> {
    if let Some(picked) = hooks_spawn {
        return Some(picked);
    }
    spawns.select_spawn(
        host,
        player,
        bounds,
        spawn_point,
        force,
        farthest,
        coop_player_collision,
    )
}

// ---------------------------------------------------------------------------
// Monster spawn-placement search execution
// (`rerelease/monsters/spawn-placement.ts` `findRereleaseSpawnPoint`,
// `checkRereleaseGroundSpawnPoint`, `dropToFloor`) plus the medic
// spawn-grow thinks (`rerelease/monsters/base-variants/medic.ts`
// `spawnGrow`, `spawnGrowThink`, `spawnGrowLaserThink`). Trace loops
// run over the existing [`Q2MonsterHost`] seam and the
// `quake-movement` `G_FixStuckObject_Generic` port (binary32 profile,
// as in TS). The seam trace carries no bounds/plane/contents slot:
// bounds stay carried for the host trace shape (the
// `q2_monster_director` convention) and the movement-trace adapter
// fills fraction/end/solid flags truthfully, leaving plane/contents/
// hit at their seam defaults; `fix_stuck_object_generic` reads only
// `start_solid` and `end_pos`. Entity creation stays host-side.
// ---------------------------------------------------------------------------

use crate::q2_missionpack_spawn::check_rogue_spawn_point;
use crate::q2_monster_ai::monster_solid_mask;
use crate::q2_monster_director::Q2MonsterHost;

/// Placement drop distance (`dropToFloor`, 256).
pub const PLACEMENT_DROP: f64 = 256.0;
/// Placement start-solid lift (1).
pub const PLACEMENT_START_LIFT: f64 = 1.0;
/// Ground-check probe depth (36).
pub const PLACEMENT_GROUND_PROBE: f64 = 36.0;
/// Ground-check corner tolerance (18).
pub const PLACEMENT_GROUND_TOLERANCE: f64 = 18.0;
/// Medic spawn-grow think callback (`sourceCallbacks`).
pub const MEDIC_SPAWNGROW_THINK: &str = "rerelease.medic.spawngrow_think";
/// Medic spawn-grow laser think callback (`sourceCallbacks`).
pub const MEDIC_SPAWNGROW_LASER_THINK: &str = "rerelease.medic.SpawnGro_laser_think";
/// Medic spawn-grow model.
pub const MEDIC_SPAWNGROW_MODEL: &str = "models/items/spawngro3/tris.md2";
/// Medic spawn-grow beam classname (`game.create("spawngro_beam")`).
pub const MEDIC_SPAWNGROW_BEAM_CLASSNAME: &str = "spawngro_beam";
/// Medic spawn-grow beam skin (`0x30303030`).
pub const MEDIC_SPAWNGROW_BEAM_SKIN: i32 = 0x30303030;
/// Medic spawn-grow beam render flags (`128 | 512 | 64`).
pub const MEDIC_SPAWNGROW_BEAM_FLAGS: i32 = 128 | 512 | 64;
/// Medic spawn-grow life (`entity.wait = 1`, `timestamp = now + 1`).
pub const MEDIC_SPAWNGROW_LIFE: f64 = 1.0;
/// Medic spawn-grow think interval (0.1).
pub const MEDIC_SPAWNGROW_THINK_INTERVAL: f64 = 0.1;
/// Medic spawn-grow laser think interval (0.001).
pub const MEDIC_SPAWNGROW_LASER_INTERVAL: f64 = 0.001;

/// `Math.fround` (the TS placement module rounds through binary32).
fn f32r(value: f64) -> f64 {
    value as f32 as f64
}

fn f32r_vec(value: [f64; 3]) -> [f64; 3] {
    [f32r(value[0]), f32r(value[1]), f32r(value[2])]
}

/// `dropToFloor`: a start-solid origin lifts 1 unit, then a 256-unit
/// drop trace must land (fraction < 1, never start/all solid).
pub fn drop_to_floor(
    host: &dyn Q2MonsterHost,
    origin: [f64; 3],
    bounds: ([f64; 3], [f64; 3]),
) -> Option<[f64; 3]> {
    let _ = bounds;
    let mask = monster_solid_mask(true);
    let mut start = origin;
    if host.trace_ground(start, start, 0, mask).start_solid {
        start = [start[0], start[1], f32r(start[2] + PLACEMENT_START_LIFT)];
    }
    let trace = host.trace_ground(
        start,
        [start[0], start[1], f32r(start[2] - PLACEMENT_DROP)],
        0,
        mask,
    );
    if trace.fraction == 1.0 || trace.all_solid || trace.start_solid {
        None
    } else {
        Some(trace.end)
    }
}

/// Seam-to-movement trace adapter (the TS inline `trace` callback in
/// `findRereleaseSpawnPoint`). Only the fields the seam carries are
/// filled; see the section note.
fn placement_trace(
    host: &dyn Q2MonsterHost,
    from: [f64; 3],
    end: [f64; 3],
    mask: i32,
) -> quake_movement::q2_types::TraceT {
    use quake_contracts::math::{Plane, Vec3 as ContractVec3};
    use quake_contracts::scene::BspPlane;
    use quake_contracts::scene_trace::{TraceContact, TraceFields, TraceHit, TraceResult};
    use quake_movement::q2_types::{plane, TraceT};
    let trace = host.trace_ground(from, end, 0, mask);
    let end32 = ContractVec3 {
        x: trace.end[0] as f32,
        y: trace.end[1] as f32,
        z: trace.end[2] as f32,
    };
    TraceT {
        all_solid: trace.all_solid,
        start_solid: trace.start_solid,
        fraction: trace.fraction,
        end_pos: trace.end,
        plane: plane(),
        surface: None,
        contents: 0,
        ent: None,
        plane2: plane(),
        surface2: None,
        source: TraceResult::Q2 {
            fields: TraceFields {
                fraction: trace.fraction as f32,
                end: end32,
                start_solid: trace.start_solid,
                all_solid: trace.all_solid,
                contact: TraceContact::None,
                hit: TraceHit::None,
            },
            contents: 0,
            surface: None,
            source_plane: BspPlane {
                plane: Plane {
                    normal: ContractVec3 {
                        x: 0.0,
                        y: 0.0,
                        z: 0.0,
                    },
                    distance: 0.0,
                },
                plane_type: 0,
                signbits: 0,
            },
            secondary: None,
        },
    }
}

/// `findRereleaseSpawnPoint`: drop-first via [`drop_to_floor`], else
/// `G_FixStuckObject_Generic` over the seam traces; no-good-position
/// yields `None`, and a dropped search re-drops from the fixed
/// origin. `max_move_up` is the TS `_maxMoveUp` (accepted, unused).
pub fn find_rerelease_spawn_point(
    host: &dyn Q2MonsterHost,
    start: [f64; 3],
    bounds: ([f64; 3], [f64; 3]),
    max_move_up: f64,
    drop: bool,
) -> Option<[f64; 3]> {
    let _ = max_move_up;
    if drop {
        if let Some(dropped) = drop_to_floor(host, start, bounds) {
            return Some(dropped);
        }
    }
    let numeric = quake_contracts::numeric::Binary32Numeric;
    let math = quake_movement::q2_math::MovementMath::new(
        &numeric,
        quake_movement::q2_math::Edition::Rerelease,
    );
    let mask = monster_solid_mask(true);
    let (result, fixed) = quake_movement::q2_rerelease::fix_stuck_object_generic(
        f32r_vec(start),
        f32r_vec(bounds.0),
        f32r_vec(bounds.1),
        &math,
        &mut |from, _mins, _maxs, end| placement_trace(host, from, end, mask),
    );
    if result == quake_movement::q2_rerelease::StuckResultT::NoGoodPosition {
        return None;
    }
    if drop {
        drop_to_floor(host, fixed, bounds)
    } else {
        Some(fixed)
    }
}

/// `checkRereleaseGroundSpawnPoint`: rogue sanity first, then the
/// four bottom-corner contents fast path, then center and quadrant
/// 36-unit probes within the 18-unit tolerance. `height`/`gravity`
/// are the TS ignored parameters.
pub fn check_rerelease_ground_spawn_point(
    host: &dyn Q2MonsterHost,
    origin: [f64; 3],
    bounds: ([f64; 3], [f64; 3]),
    height: f64,
    gravity: f64,
) -> bool {
    let _ = (height, gravity);
    if !check_rogue_spawn_point(host, origin, bounds, true) {
        return false;
    }
    let bottom = f32r(origin[2] + bounds.0[2]);
    let mut fast = true;
    for x in [f32r(origin[0] + bounds.0[0]), f32r(origin[0] + bounds.1[0])] {
        for y in [f32r(origin[1] + bounds.0[1]), f32r(origin[1] + bounds.1[1])] {
            if host.point_contents([x, y, f32r(bottom - 1.0)]) != 1 {
                fast = false;
                break;
            }
        }
        if !fast {
            break;
        }
    }
    if fast {
        return true;
    }
    let mask = monster_solid_mask(true);
    let start = [origin[0], origin[1], bottom];
    let stop_z = f32r(bottom - PLACEMENT_GROUND_PROBE);
    let trace = host.trace_ground(start, [start[0], start[1], stop_z], 0, mask);
    if trace.fraction == 1.0 {
        return false;
    }
    let center = [
        f32r(origin[0] + f32r(f32r(bounds.0[0] + bounds.1[0]) * 0.5)),
        f32r(origin[1] + f32r(f32r(bounds.0[1] + bounds.1[1]) * 0.5)),
        bottom,
    ];
    let half = [
        f32r(f32r(f32r(bounds.1[0] - bounds.0[0]) * 0.5) * 0.5),
        f32r(f32r(f32r(bounds.1[1] - bounds.0[1]) * 0.5) * 0.5),
    ];
    for x in [f32r(center[0] - half[0]), f32r(center[0] + half[0])] {
        for y in [f32r(center[1] - half[1]), f32r(center[1] + half[1])] {
            let corner = host.trace_ground([x, y, bottom], [x, y, stop_z], 0, mask);
            if corner.fraction == 1.0
                || f32r(trace.end[2] - corner.end[2]) > PLACEMENT_GROUND_TOLERANCE
            {
                return false;
            }
        }
    }
    true
}

/// Medic `spawnGrow` spawn fields the host stamps on the `spawngro`
/// and its `spawngro_beam` (angles/spin drawn from the session
/// rerelease random stream; schedule/link/show and the beam's first
/// laser think follow host-side).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RereleaseSpawnGrowSpec {
    pub model: &'static str,
    pub angles: [f64; 3],
    pub angular_velocity: [f64; 3],
    pub render_flags: i32,
    pub skin: i32,
    /// `entity.accel = radius`.
    pub accel: f64,
    /// `entity.decel = radius * 2`.
    pub decel: f64,
    /// `max(0.001, min(8, radius / 16))`.
    pub scale: f64,
    pub wait: f64,
    /// `entity.timestamp = now + 1`.
    pub timestamp: f64,
    pub solid: &'static str,
    pub motion: &'static str,
    pub schedule: f64,
    pub think: &'static str,
    pub beam_classname: &'static str,
    pub beam_frame: i32,
    pub beam_skin: i32,
    pub beam_render_flags: i32,
    pub beam_think: &'static str,
}

/// Medic `spawnGrow` field setup for `radius` at `now`. Draw order
/// matches TS: three `integer(360)` angles, then three
/// `float(280, 360) * 2` spin rates.
pub fn rerelease_spawn_grow_spec(
    random: &mut quake_core::q2_random::Q2RereleaseRandom,
    radius: f64,
    now: f64,
) -> RereleaseSpawnGrowSpec {
    let angles = [
        random.integer_max(360) as f64,
        random.integer_max(360) as f64,
        random.integer_max(360) as f64,
    ];
    let angular_velocity = [
        random.float_range(280.0, 360.0) * 2.0,
        random.float_range(280.0, 360.0) * 2.0,
        random.float_range(280.0, 360.0) * 2.0,
    ];
    RereleaseSpawnGrowSpec {
        model: MEDIC_SPAWNGROW_MODEL,
        angles,
        angular_velocity,
        render_flags: crate::q2_missionpack_spawn::SPAWNGROW_RENDER_FLAGS,
        skin: 1,
        accel: radius,
        decel: radius * 2.0,
        scale: (radius / 16.0).clamp(0.001, 8.0),
        wait: MEDIC_SPAWNGROW_LIFE,
        timestamp: now + MEDIC_SPAWNGROW_LIFE,
        solid: "none",
        motion: "stationary",
        schedule: MEDIC_SPAWNGROW_THINK_INTERVAL,
        think: MEDIC_SPAWNGROW_THINK,
        beam_classname: MEDIC_SPAWNGROW_BEAM_CLASSNAME,
        beam_frame: 1,
        beam_skin: MEDIC_SPAWNGROW_BEAM_SKIN,
        beam_render_flags: MEDIC_SPAWNGROW_BEAM_FLAGS,
        beam_think: MEDIC_SPAWNGROW_LASER_THINK,
    }
}

/// Medic `spawnGrowThink` entity fields read each think.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RereleaseSpawnGrowState {
    pub angles: [f64; 3],
    pub angular_velocity: [f64; 3],
    pub accel: f64,
    pub decel: f64,
    pub wait: f64,
    pub timestamp: f64,
    /// `game.entity(entity.beam) !== null`.
    pub has_beam: bool,
}

/// One medic `spawnGrowThink` outcome. `Remove` hides and removes
/// the beam (when present) before removing the growth; `Continue`
/// moves, rescales, shows, and reschedules after `delay`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RereleaseSpawnGrowThinkStep {
    Remove {
        remove_beam: bool,
    },
    Continue {
        angles: [f64; 3],
        scale: f64,
        alpha: f64,
        delay: f64,
    },
}

/// Medic `spawnGrowThink`: at `timestamp` the growth (and its beam)
/// is removed; before that it spins by `angularVelocity *
/// frameSeconds`, with `t = 1 - (now - (timestamp - wait)) / wait`,
/// interp scale clamped to `[0.001, 16]`, and `alpha = t * t`.
pub fn rerelease_spawn_grow_think(
    host: &dyn Q2MonsterHost,
    state: &RereleaseSpawnGrowState,
) -> RereleaseSpawnGrowThinkStep {
    let now = host.now();
    if now >= state.timestamp {
        return RereleaseSpawnGrowThinkStep::Remove {
            remove_beam: state.has_beam,
        };
    }
    let frame_seconds = host.frame_seconds();
    let angles = [
        state.angles[0] + state.angular_velocity[0] * frame_seconds,
        state.angles[1] + state.angular_velocity[1] * frame_seconds,
        state.angles[2] + state.angular_velocity[2] * frame_seconds,
    ];
    let t = 1.0 - (now - (state.timestamp - state.wait)) / state.wait;
    let scale = ((state.decel + t * (state.accel - state.decel)) / 16.0).clamp(0.001, 16.0);
    RereleaseSpawnGrowThinkStep::Continue {
        angles,
        scale,
        alpha: t * t,
        delay: MEDIC_SPAWNGROW_THINK_INTERVAL,
    }
}

/// One medic `spawnGrowLaserThink` outcome: owner gone removes the
/// beam; otherwise `pos2` is the new beam end (host links and emits
/// the visible beam) and the think reschedules after `delay`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RereleaseSpawnGrowLaserStep {
    Remove,
    Continue { pos2: [f64; 3], delay: f64 },
}

/// Medic `spawnGrowLaserThink`: a random point on the sphere of
/// radius `owner.scale * 9` around the beam origin
/// (`theta = random * 2pi`, `phi = acos(random * 2 - 1)`).
pub fn rerelease_spawn_grow_laser_think(
    host: &mut dyn Q2MonsterHost,
    beam_origin: [f64; 3],
    owner_scale: Option<f64>,
) -> RereleaseSpawnGrowLaserStep {
    let Some(owner_scale) = owner_scale else {
        return RereleaseSpawnGrowLaserStep::Remove;
    };
    let theta = host.random() * 2.0 * std::f64::consts::PI;
    let phi = (host.random() * 2.0 - 1.0).acos();
    let reach = owner_scale * 9.0;
    let pos2 = [
        beam_origin[0] + phi.sin() * theta.cos() * reach,
        beam_origin[1] + phi.sin() * theta.sin() * reach,
        beam_origin[2] + phi.cos() * reach,
    ];
    RereleaseSpawnGrowLaserStep::Continue {
        pos2,
        delay: MEDIC_SPAWNGROW_LASER_INTERVAL,
    }
}
