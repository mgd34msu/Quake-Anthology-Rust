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

// ---------------------------------------------------------------------------
// `Q2PlayerSpawnCallbacks` table + spawn-module execution + coop thinks.
// Port of `src/content/q2/base/player/spawns.ts` (`q2PlayerSpawnCallbacks`,
// `q2PlayerSpawns.spawn`, `SP_CreateCoopSpots`, `SP_FixCoopSpots`,
// `q2PlayersRange`, `q2KillBox`). Pure routing lives above; this layer is
// the live execution the host runs (schedule/remove/model/bounds/solid/
// show) plus the live registry. Entity lookup stays a host seam modeled
// as slices in source-slot order.
// ---------------------------------------------------------------------------

/// Think callback creating the security coop spots (`SP_CreateCoopSpots`).
pub const SP_CREATE_COOP_SPOTS: &str = "SP_CreateCoopSpots";
/// Think callback fixing a coop spot's targetname (`SP_FixCoopSpots`).
pub const SP_FIX_COOP_SPOTS: &str = "SP_FixCoopSpots";
/// `q2PlayerSpawnCallbacks.think` keys.
pub const PLAYER_SPAWN_THINK: &[&str] = &[SP_CREATE_COOP_SPOTS, SP_FIX_COOP_SPOTS];
/// Deathmatch spot model/skin (`info_player_deathmatch` in deathmatch).
pub const DM_SPOT_MODEL: &str = "models/objects/dmspot/tris.md2";
pub const DM_SPOT_SKIN: i32 = 1;
pub const DM_SPOT_BOUNDS_MIN: [f64; 3] = [-32.0, -32.0, -24.0];
pub const DM_SPOT_BOUNDS_MAX: [f64; 3] = [32.0, 32.0, -16.0];

/// One coop creation spot (`SP_CreateCoopSpots` body).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CoopCreationSpot {
    pub classname: &'static str,
    pub targetname: &'static str,
    pub origin: [f64; 3],
    pub angles: [f64; 3],
}

/// `SP_CreateCoopSpots` execution plan (three `info_player_coop` spots).
pub fn coop_creation_spots() -> [CoopCreationSpot; 3] {
    [
        CoopCreationSpot {
            classname: "info_player_coop",
            targetname: COOP_CREATION_TARGET,
            origin: [COOP_CREATION_SPOTS[0].0, COOP_CREATION_SPOTS[0].1, COOP_CREATION_SPOTS[0].2],
            angles: COOP_VIEW_ANGLES,
        },
        CoopCreationSpot {
            classname: "info_player_coop",
            targetname: COOP_CREATION_TARGET,
            origin: [COOP_CREATION_SPOTS[1].0, COOP_CREATION_SPOTS[1].1, COOP_CREATION_SPOTS[1].2],
            angles: COOP_VIEW_ANGLES,
        },
        CoopCreationSpot {
            classname: "info_player_coop",
            targetname: COOP_CREATION_TARGET,
            origin: [COOP_CREATION_SPOTS[2].0, COOP_CREATION_SPOTS[2].1, COOP_CREATION_SPOTS[2].2],
            angles: COOP_VIEW_ANGLES,
        },
    ]
}

/// `SP_CreateCoopSpots` think execution (host creates the spots).
pub fn execute_create_coop_spots() -> [CoopCreationSpot; 3] {
    coop_creation_spots()
}

/// `SP_FixCoopSpots` think execution: nearest qualifying start spot wins,
/// copies its targetname when it differs (case-insensitive).
pub fn execute_fix_coop_spots(
    self_origin: [f64; 3],
    self_targetname: &str,
    starts: &[([f64; 3], &str)],
) -> Option<String> {
    fix_coop_targetname(self_origin, self_targetname, starts)
}

/// Whether `q2PlayerSpawns.spawn` accepts the classname (TS `return true`).
pub fn spawn_module_accepts(classname: &str) -> bool {
    matches!(
        classname,
        "info_player_start"
            | "info_player_deathmatch"
            | "info_player_coop"
            | "info_player_intermission"
    )
}

/// Live spawn-module execution (`q2PlayerSpawns.spawn`). Schedule, remove,
/// model/bounds/solid/show decisions are returned as a plan; the host
/// executes the writes and schedules the thinks.
#[derive(Clone, Debug, PartialEq)]
pub struct SpawnExecution {
    /// TS `spawn` return: true accepted (including removes), false
    /// unsupported classname.
    pub accepted: bool,
    pub remove: bool,
    /// Scheduled think `(name, delay)`; `None` = no schedule.
    pub schedule: Option<(&'static str, f64)>,
    pub model: Option<&'static str>,
    pub skin: Option<i32>,
    pub bounds: Option<([f64; 3], [f64; 3])>,
    pub solid: Option<&'static str>,
    pub show: bool,
}

/// `q2PlayerSpawns.spawn` execution over a classname/mode/map triple.
pub fn execute_player_spawn(classname: &str, mode: &str, map_name: &str) -> SpawnExecution {
    match player_spawn_dispatch(classname, mode, map_name) {
        SpawnDispatch::Start { schedule_creation } => SpawnExecution {
            accepted: true,
            remove: false,
            schedule: if schedule_creation {
                Some((SP_CREATE_COOP_SPOTS, COOP_THINK_DELAY))
            } else {
                None
            },
            model: None,
            skin: None,
            bounds: None,
            solid: None,
            show: false,
        },
        SpawnDispatch::DeathmatchSpot { model, skin } => SpawnExecution {
            accepted: true,
            remove: false,
            schedule: None,
            model: Some(model),
            skin: Some(skin),
            bounds: Some((DM_SPOT_BOUNDS_MIN, DM_SPOT_BOUNDS_MAX)),
            solid: Some("box"),
            show: true,
        },
        SpawnDispatch::CoopSpot { schedule_fix } => SpawnExecution {
            accepted: true,
            remove: false,
            schedule: if schedule_fix {
                Some((SP_FIX_COOP_SPOTS, COOP_THINK_DELAY))
            } else {
                None
            },
            model: None,
            skin: None,
            bounds: None,
            solid: None,
            show: false,
        },
        SpawnDispatch::Intermission => SpawnExecution {
            accepted: true,
            remove: false,
            schedule: None,
            model: None,
            skin: None,
            bounds: None,
            solid: None,
            show: false,
        },
        SpawnDispatch::Remove => SpawnExecution {
            accepted: true,
            remove: true,
            schedule: None,
            model: None,
            skin: None,
            bounds: None,
            solid: None,
            show: false,
        },
        SpawnDispatch::Unsupported => SpawnExecution {
            accepted: false,
            remove: false,
            schedule: None,
            model: None,
            skin: None,
            bounds: None,
            solid: None,
            show: false,
        },
    }
}

/// Closest live-player distance to a spot (`q2PlayersRange`).
/// `player_origins` holds only live, connected origins; empty -> 9999999.
pub fn players_range(spot: [f64; 3], player_origins: &[[f64; 3]]) -> f64 {
    if player_origins.is_empty() {
        return NO_PLAYER_RANGE;
    }
    let mut closest = f64::INFINITY;
    for &o in player_origins {
        let d = ((o[0] - spot[0]).powi(2) + (o[1] - spot[1]).powi(2) + (o[2] - spot[2]).powi(2)).sqrt();
        if d < closest {
            closest = d;
        }
    }
    if closest.is_infinite() {
        NO_PLAYER_RANGE
    } else {
        closest
    }
}

/// `q2KillBox` trace mask (`0x2010003`).
pub const KILL_BOX_MASK: i32 = 0x2010003;

/// One `q2KillBox` trace iteration outcome (host supplies the trace).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KillBoxStep {
    Finish(bool),
    Damage(u32),
}

/// `q2KillBox` trace step.
pub fn kill_box_step(hit_actor: Option<u32>, start_solid: bool) -> KillBoxStep {
    match hit_actor {
        None => KillBoxStep::Finish(!start_solid),
        Some(actor) => KillBoxStep::Damage(actor),
    }
}

/// Post-damage `q2KillBox` check (`isLive` + solid query, host-supplied).
pub fn kill_box_after_damage(is_live: bool, has_entity: bool, solid_is_none: bool) -> bool {
    !(is_live && (!has_entity || !solid_is_none))
}

/// Host seam for the spawn director. All reads are defaulted so existing
/// hosts keep compiling; a live world overrides the decisions it owns.
pub trait Q2SpawnHost {
    fn mode(&self) -> &str {
        ""
    }
    fn map_name(&self) -> &str {
        ""
    }
    fn random(&mut self) -> f64 {
        0.5
    }
}

/// Spawn director: spawn-module execution, coop thinks and selection over
/// the host. Spot geometry stays host-owned; the director routes modes and
/// composes the pure selectors above.
#[derive(Clone, Debug, Default)]
pub struct Q2PlayerSpawnsDirector;

impl Q2PlayerSpawnsDirector {
    pub fn new() -> Self {
        Self
    }

    /// `q2PlayerSpawns.spawn` execution for one entity.
    pub fn spawn(&self, host: &dyn Q2SpawnHost, classname: &str) -> SpawnExecution {
        execute_player_spawn(classname, host.mode(), host.map_name())
    }

    /// `SP_CreateCoopSpots` execution.
    pub fn create_coop_spots(&self) -> [CoopCreationSpot; 3] {
        execute_create_coop_spots()
    }

    /// `SP_FixCoopSpots` execution.
    pub fn fix_coop_spots(
        &self,
        self_origin: [f64; 3],
        self_targetname: &str,
        starts: &[([f64; 3], &str)],
    ) -> Option<String> {
        execute_fix_coop_spots(self_origin, self_targetname, starts)
    }

    /// `selectQ2Spawn` execution over per-family slices.
    pub fn select_spawn<'a>(
        &self,
        host: &mut dyn Q2SpawnHost,
        dm512: bool,
        slot: i32,
        spawn_point: &str,
        dm_ranges: &[f64],
        coop_targetnames: &[&'a str],
        start_targetnames: &[&'a str],
    ) -> Result<(SpawnFamily, usize), String> {
        let random = host.random();
        let mode = host.mode().to_string();
        let map = host.map_name().to_string();
        select_q2_spawn(
            &mode,
            dm512,
            slot,
            spawn_point,
            dm_ranges,
            random,
            coop_targetnames,
            start_targetnames,
            &map,
        )
    }

    /// `q2PlayersRange` execution.
    pub fn players_range(&self, spot: [f64; 3], player_origins: &[[f64; 3]]) -> f64 {
        players_range(spot, player_origins)
    }

    /// `q2KillBox` single trace step.
    pub fn kill_box_step(&self, hit_actor: Option<u32>, start_solid: bool) -> KillBoxStep {
        kill_box_step(hit_actor, start_solid)
    }
}

/// Register the player spawn think callbacks into the live registry
/// (`q2PlayerSpawnCallbacks.think`). Duplicate names fail closed via the
/// underlying `SourceCallbacks` guard.
pub fn register_player_spawns(
    registry: &mut crate::q2_live_callbacks::Q2LiveCallbacks,
) -> Result<(), String> {
    use crate::q2_callbacks::CallbackFamily;
    for name in PLAYER_SPAWN_THINK {
        registry.register_family(CallbackFamily::Think, &[(*name, *name)])?;
    }
    Ok(())
}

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
