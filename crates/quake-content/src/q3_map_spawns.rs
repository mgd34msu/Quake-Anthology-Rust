// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 map-spawn routing + game settings tables. Pure core of
//! `src/content/q3/base/map-spawns.ts` and `base/settings.ts`.

/// Spawn routing: direct handlers (excluding misc/mover/trigger/target
/// families, which are separate runtime groups).
pub const DIRECT_SPAWN_HANDLERS: [&str; 8] = [
    "info_player_start",
    "info_player_deathmatch",
    "info_player_intermission",
    "item_botroam",
    "team_CTF_redplayer",
    "team_CTF_blueplayer",
    "team_CTF_redspawn",
    "team_CTF_bluespawn",
];

/// Intentionally empty native spawn functions.
pub fn is_empty_spawn(classname: &str) -> bool {
    matches!(classname, "info_player_intermission" | "item_botroam")
}

/// Missionpack-only obelisk handlers.
pub const MISSIONPACK_OBELISKS: [&str; 3] =
    ["team_redobelisk", "team_blueobelisk", "team_neutralobelisk"];

/// `func_group` reuses the `info_null` handler.
pub const FUNC_GROUP_ALIAS: &str = "info_null";
/// `func_group` classname.
pub const FUNC_GROUP: &str = "func_group";
/// Trigger spawn handler classnames in registration order
/// (`triggerSpawnHandlers` in `src/content/q3/base/game/triggers.ts`).
pub const TRIGGER_SPAWN_CLASSNAMES: [&str; 6] = [
    "trigger_multiple",
    "trigger_always",
    "trigger_push",
    "trigger_teleport",
    "trigger_hurt",
    "func_timer",
];

pub const TEAM_RED: i32 = 1;
pub const TEAM_BLUE: i32 = 2;
pub const TEAM_FREE: i32 = 0;
/// GameFlags TEAMSLAVE.
pub const GF_TEAMSLAVE: i32 = 0x400;

/// G_FindTeams counts {teams, entities} with prepended teammate order.
pub struct TeamCounts {
    pub teams: usize,
    pub entities: usize,
}

/// G_FindTeams over entity records: inuse, has team, not a teamslave.
/// Claimed slaves gain the TEAMSLAVE flag and transfer their targetname
/// to the master, exactly like the source scan. Returns counts; the
/// flags/targetnames are updated in place.
pub fn find_entity_teams(
    records: &mut [(bool, Option<i32>, i32, bool)],
    num_entities: usize,
) -> TeamCounts {
    let mut teams = 0;
    let mut entities = 0;
    for index in 1..num_entities.min(records.len()) {
        let (inuse, team, flags, _) = records[index];
        if !inuse || team.is_none() || (flags & GF_TEAMSLAVE) != 0 {
            continue;
        }
        teams += 1;
        entities += 1;
        for next in index + 1..num_entities.min(records.len()) {
            let (next_inuse, next_team, next_flags, next_target) = records[next];
            if !next_inuse
                || next_team.is_none()
                || (next_flags & GF_TEAMSLAVE) != 0
                || next_team != team
            {
                continue;
            }
            entities += 1;
            records[next].2 |= GF_TEAMSLAVE;
            if next_target {
                records[index].3 = true;
                records[next].3 = false;
            }
        }
    }
    TeamCounts { teams, entities }
}

/// Cvar flags (Q3 ABI).
pub const CV_ARCHIVE: i32 = 1;
pub const CV_USERINFO: i32 = 2;
pub const CV_SERVERINFO: i32 = 4;
pub const CV_SYSTEMINFO: i32 = 8;
pub const CV_LATCH: i32 = 32;
pub const CV_READONLY: i32 = 64;
pub const CV_NORESTART: i32 = 1024;

/// Cvar definition: name, default, flags, track, teamShader.
pub struct GameCvar {
    pub name: &'static str,
    pub value: &'static str,
    pub flags: i32,
    pub track: bool,
    pub team_shader: bool,
}

const A: i32 = CV_ARCHIVE;
const S: i32 = CV_SERVERINFO;
const U: i32 = CV_USERINFO;
const L: i32 = CV_LATCH;
const R: i32 = CV_READONLY;
const N: i32 = CV_NORESTART;
const Y: i32 = CV_SYSTEMINFO;

pub const COMMON_CVARS: [GameCvar; 39] = [
    GameCvar {
        name: "sv_cheats",
        value: "",
        flags: 0,
        track: false,
        team_shader: false,
    },
    GameCvar {
        name: "g_restarted",
        value: "0",
        flags: R,
        track: false,
        team_shader: false,
    },
    GameCvar {
        name: "g_gametype",
        value: "0",
        flags: S | U | L,
        track: false,
        team_shader: false,
    },
    GameCvar {
        name: "sv_maxclients",
        value: "8",
        flags: S | L | A,
        track: false,
        team_shader: false,
    },
    GameCvar {
        name: "g_maxGameClients",
        value: "0",
        flags: S | L | A,
        track: false,
        team_shader: false,
    },
    GameCvar {
        name: "dmflags",
        value: "0",
        flags: S | A,
        track: true,
        team_shader: false,
    },
    GameCvar {
        name: "fraglimit",
        value: "20",
        flags: S | A | N,
        track: true,
        team_shader: false,
    },
    GameCvar {
        name: "timelimit",
        value: "0",
        flags: S | A | N,
        track: true,
        team_shader: false,
    },
    GameCvar {
        name: "capturelimit",
        value: "8",
        flags: S | A | N,
        track: true,
        team_shader: false,
    },
    GameCvar {
        name: "g_synchronousClients",
        value: "0",
        flags: Y,
        track: false,
        team_shader: false,
    },
    GameCvar {
        name: "g_friendlyFire",
        value: "0",
        flags: A,
        track: true,
        team_shader: false,
    },
    GameCvar {
        name: "g_teamAutoJoin",
        value: "0",
        flags: A,
        track: false,
        team_shader: false,
    },
    GameCvar {
        name: "g_teamForceBalance",
        value: "0",
        flags: A,
        track: false,
        team_shader: false,
    },
    GameCvar {
        name: "g_warmup",
        value: "20",
        flags: A,
        track: true,
        team_shader: false,
    },
    GameCvar {
        name: "g_doWarmup",
        value: "0",
        flags: 0,
        track: true,
        team_shader: false,
    },
    GameCvar {
        name: "g_log",
        value: "games.log",
        flags: A,
        track: false,
        team_shader: false,
    },
    GameCvar {
        name: "g_logSync",
        value: "0",
        flags: A,
        track: false,
        team_shader: false,
    },
    GameCvar {
        name: "g_password",
        value: "",
        flags: U,
        track: false,
        team_shader: false,
    },
    GameCvar {
        name: "g_banIPs",
        value: "",
        flags: A,
        track: false,
        team_shader: false,
    },
    GameCvar {
        name: "g_filterBan",
        value: "1",
        flags: A,
        track: false,
        team_shader: false,
    },
    GameCvar {
        name: "g_needpass",
        value: "0",
        flags: S | R,
        track: false,
        team_shader: false,
    },
    GameCvar {
        name: "dedicated",
        value: "0",
        flags: 0,
        track: false,
        team_shader: false,
    },
    GameCvar {
        name: "g_speed",
        value: "320",
        flags: 0,
        track: true,
        team_shader: false,
    },
    GameCvar {
        name: "g_gravity",
        value: "800",
        flags: 0,
        track: true,
        team_shader: false,
    },
    GameCvar {
        name: "g_knockback",
        value: "1000",
        flags: 0,
        track: true,
        team_shader: false,
    },
    GameCvar {
        name: "g_quadfactor",
        value: "3",
        flags: 0,
        track: true,
        team_shader: false,
    },
    GameCvar {
        name: "g_weaponrespawn",
        value: "5",
        flags: 0,
        track: true,
        team_shader: false,
    },
    GameCvar {
        name: "g_weaponTeamRespawn",
        value: "30",
        flags: 0,
        track: true,
        team_shader: false,
    },
    GameCvar {
        name: "g_forcerespawn",
        value: "20",
        flags: 0,
        track: true,
        team_shader: false,
    },
    GameCvar {
        name: "g_inactivity",
        value: "0",
        flags: 0,
        track: true,
        team_shader: false,
    },
    GameCvar {
        name: "g_debugMove",
        value: "0",
        flags: 0,
        track: false,
        team_shader: false,
    },
    GameCvar {
        name: "g_debugDamage",
        value: "0",
        flags: 0,
        track: false,
        team_shader: false,
    },
    GameCvar {
        name: "g_debugAlloc",
        value: "0",
        flags: 0,
        track: false,
        team_shader: false,
    },
    GameCvar {
        name: "g_motd",
        value: "",
        flags: 0,
        track: false,
        team_shader: false,
    },
    GameCvar {
        name: "com_blood",
        value: "1",
        flags: 0,
        track: false,
        team_shader: false,
    },
    GameCvar {
        name: "g_podiumDist",
        value: "80",
        flags: 0,
        track: false,
        team_shader: false,
    },
    GameCvar {
        name: "g_podiumDrop",
        value: "70",
        flags: 0,
        track: false,
        team_shader: false,
    },
    GameCvar {
        name: "g_allowVote",
        value: "1",
        flags: A,
        track: false,
        team_shader: false,
    },
    GameCvar {
        name: "g_listEntity",
        value: "0",
        flags: 0,
        track: false,
        team_shader: false,
    },
];

pub const MISSIONPACK_CVARS: [GameCvar; 11] = [
    GameCvar {
        name: "g_obeliskHealth",
        value: "2500",
        flags: 0,
        track: false,
        team_shader: false,
    },
    GameCvar {
        name: "g_obeliskRegenPeriod",
        value: "1",
        flags: 0,
        track: false,
        team_shader: false,
    },
    GameCvar {
        name: "g_obeliskRegenAmount",
        value: "15",
        flags: 0,
        track: false,
        team_shader: false,
    },
    GameCvar {
        name: "g_obeliskRespawnDelay",
        value: "10",
        flags: S,
        track: false,
        team_shader: false,
    },
    GameCvar {
        name: "g_cubeTimeout",
        value: "30",
        flags: 0,
        track: false,
        team_shader: false,
    },
    GameCvar {
        name: "g_redteam",
        value: "Stroggs",
        flags: A | S | U,
        track: true,
        team_shader: true,
    },
    GameCvar {
        name: "g_blueteam",
        value: "Pagans",
        flags: A | S | U,
        track: true,
        team_shader: true,
    },
    GameCvar {
        name: "ui_singlePlayerActive",
        value: "",
        flags: 0,
        track: false,
        team_shader: false,
    },
    GameCvar {
        name: "g_enableDust",
        value: "0",
        flags: S,
        track: true,
        team_shader: false,
    },
    GameCvar {
        name: "g_enableBreath",
        value: "0",
        flags: S,
        track: true,
        team_shader: false,
    },
    GameCvar {
        name: "g_proxMineTimeout",
        value: "20000",
        flags: 0,
        track: false,
        team_shader: false,
    },
];

pub const FINAL_CVARS: [GameCvar; 9] = [
    GameCvar {
        name: "g_smoothClients",
        value: "1",
        flags: 0,
        track: false,
        team_shader: false,
    },
    GameCvar {
        name: "pmove_fixed",
        value: "0",
        flags: Y,
        track: false,
        team_shader: false,
    },
    GameCvar {
        name: "pmove_msec",
        value: "8",
        flags: Y,
        track: false,
        team_shader: false,
    },
    GameCvar {
        name: "pmove_ladders",
        value: "1",
        flags: Y,
        track: false,
        team_shader: false,
    },
    GameCvar {
        name: "g_rankings",
        value: "0",
        flags: 0,
        track: false,
        team_shader: false,
    },
    GameCvar {
        name: "sv_enableRankings",
        value: "0",
        flags: 0,
        track: false,
        team_shader: false,
    },
    GameCvar {
        name: "sv_rankingsActive",
        value: "0",
        flags: R,
        track: false,
        team_shader: false,
    },
    GameCvar {
        name: "sv_rankingsGameKey",
        value: "",
        flags: R | S,
        track: false,
        team_shader: false,
    },
    GameCvar {
        name: "sv_rankingsGameID",
        value: "",
        flags: R | S,
        track: false,
        team_shader: false,
    },
];

// ---------------------------------------------------------------------------
// `createQ3SpawnHandlers` / `findQ3EntityTeams`.
// Port of `src/content/q3/base/map-spawns.ts`. The handler families
// reuse the classname tables in `q3_misc_spawn`, `q3_mover_runtime`,
// `q3_targets` and the trigger table above; `func_group` aliases the
// `info_null` handler and the obelisks are missionpack-only.
// ---------------------------------------------------------------------------

use crate::game_state::{EntityPool, GameFlags};
use crate::q3_misc_spawn::MISC_SPAWN_CLASSNAMES;
use crate::q3_mover_runtime::MoverSpawnRuntime;
use crate::q3_targets::target_spawn_handlers;

/// `Q3SpawnHandlersHost` in `src/content/q3/base/map-spawns.ts`:
/// the product plus the misc/mover/trigger/target/team runtime
/// families. The families are the existing runtime modules; only the
/// product changes the assembled table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Q3SpawnHandlersHost {
    pub missionpack: bool,
}

/// Handler family behind one classname.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpawnHandlerKind {
    PlayerStart,
    DeathmatchPoint,
    Empty,
    TeamPoint,
    Misc,
    Mover,
    Trigger,
    Target,
    ObeliskRed,
    ObeliskBlue,
    ObeliskNeutral,
}

/// All source classname routes in `createQ3SpawnHandlers` order,
/// including the two intentionally empty native spawn functions.
/// `func_group` reuses the `info_null` handler; the three obelisks
/// are appended only for `missionpack`.
pub fn create_q3_spawn_handlers(host: &Q3SpawnHandlersHost) -> Result<Vec<&'static str>, String> {
    let movers = MoverSpawnRuntime { time: 0 };
    let mut handlers: Vec<&'static str> = Vec::new();
    handlers.extend_from_slice(&DIRECT_SPAWN_HANDLERS);
    handlers.extend_from_slice(MISC_SPAWN_CLASSNAMES);
    handlers.extend_from_slice(movers.handlers());
    handlers.extend_from_slice(&TRIGGER_SPAWN_CLASSNAMES);
    handlers.extend_from_slice(target_spawn_handlers());
    if !handlers.iter().any(|classname| *classname == FUNC_GROUP_ALIAS) {
        return Err("Source info_null handler is unavailable".to_string());
    }
    handlers.push(FUNC_GROUP);
    if host.missionpack {
        handlers.extend_from_slice(&MISSIONPACK_OBELISKS);
    }
    Ok(handlers)
}

/// The handler family for one classname under the product, or `None`
/// when the source dispatch would find no handler.
pub fn spawn_handler_kind(classname: &str, missionpack: bool) -> Option<SpawnHandlerKind> {
    if classname == "info_player_start" {
        return Some(SpawnHandlerKind::PlayerStart);
    }
    if classname == "info_player_deathmatch" {
        return Some(SpawnHandlerKind::DeathmatchPoint);
    }
    if is_empty_spawn(classname) {
        return Some(SpawnHandlerKind::Empty);
    }
    if DIRECT_SPAWN_HANDLERS.contains(&classname) {
        return Some(SpawnHandlerKind::TeamPoint);
    }
    if classname == FUNC_GROUP || MISC_SPAWN_CLASSNAMES.contains(&classname) {
        return Some(SpawnHandlerKind::Misc);
    }
    let movers = MoverSpawnRuntime { time: 0 };
    if movers.handlers().contains(&classname)
    {
        return Some(SpawnHandlerKind::Mover);
    }
    if TRIGGER_SPAWN_CLASSNAMES.contains(&classname) {
        return Some(SpawnHandlerKind::Trigger);
    }
    if target_spawn_handlers().contains(&classname) {
        return Some(SpawnHandlerKind::Target);
    }
    if missionpack {
        if classname == MISSIONPACK_OBELISKS[0] {
            return Some(SpawnHandlerKind::ObeliskRed);
        }
        if classname == MISSIONPACK_OBELISKS[1] {
            return Some(SpawnHandlerKind::ObeliskBlue);
        }
        if classname == MISSIONPACK_OBELISKS[2] {
            return Some(SpawnHandlerKind::ObeliskNeutral);
        }
    }
    None
}

/// `findQ3EntityTeams` in `src/content/q3/base/map-spawns.ts`
/// (`G_FindTeams`): preserves prepended teammate order and transfers
/// each slave's targetname to its master.
pub fn find_q3_entity_teams(pool: &mut EntityPool) -> TeamCounts {
    let limit = (pool.num_entities().max(0) as usize).min(pool.entities.len());
    let mut teams = 0;
    let mut entities = 0;
    for index in 1..limit {
        let master = &pool.entities[index];
        if !master.inuse || master.team.is_none() || master.flags & GameFlags::TEAMSLAVE != 0 {
            continue;
        }
        let master_team = master.team.clone();
        pool.entities[index].teammaster = Some(index);
        teams += 1;
        entities += 1;
        for next in index + 1..limit {
            let entity = &pool.entities[next];
            if !entity.inuse
                || entity.team.is_none()
                || entity.flags & GameFlags::TEAMSLAVE != 0
                || entity.team != master_team
            {
                continue;
            }
            entities += 1;
            let slave_target = pool.entities[next].targetname.take();
            let head = pool.entities[index].teamchain;
            pool.entities[next].teamchain = head;
            pool.entities[index].teamchain = Some(next);
            pool.entities[next].teammaster = Some(index);
            pool.entities[next].flags |= GameFlags::TEAMSLAVE;
            if let Some(targetname) = slave_target {
                pool.entities[index].targetname = Some(targetname);
            }
        }
    }
    TeamCounts { teams, entities }
}

/// Total game cvars for a product.
pub fn game_cvar_total(missionpack: bool) -> usize {
    COMMON_CVARS.len()
        + if missionpack {
            MISSIONPACK_CVARS.len()
        } else {
            0
        }
        + FINAL_CVARS.len()
}

#[cfg(test)]
mod q3_map_spawns_tests {
    use super::*;

    #[test]
    fn routing() {
        assert_eq!(DIRECT_SPAWN_HANDLERS.len(), 8);
        assert!(is_empty_spawn("info_player_intermission"));
        assert!(is_empty_spawn("item_botroam"));
        assert!(!is_empty_spawn("info_player_start"));
        assert_eq!(MISSIONPACK_OBELISKS.len(), 3);
        assert_eq!(FUNC_GROUP_ALIAS, "info_null");
        assert_eq!(GF_TEAMSLAVE, 0x400);
    }

    #[test]
    fn team_scan() {
        let mut records = [
            (false, None, 0, false),
            (true, Some(1), 0, false),
            (true, Some(1), 0, true),
            (true, Some(2), 0, false),
            (true, Some(1), GF_TEAMSLAVE, false),
            (false, Some(1), 0, false),
        ];
        let counts = find_entity_teams(&mut records, 6);
        assert_eq!(counts.teams, 2);
        assert_eq!(counts.entities, 3);
        assert_eq!(records[1].3, true);
        assert_eq!(records[2].3, false);
        assert!(records[2].2 & GF_TEAMSLAVE != 0);
    }

    #[test]
    fn settings_tables() {
        assert_eq!(COMMON_CVARS.len(), 39);
        assert_eq!(MISSIONPACK_CVARS.len(), 11);
        assert_eq!(FINAL_CVARS.len(), 9);
        assert_eq!(game_cvar_total(true), 59);
        assert_eq!(game_cvar_total(false), 48);
        let g_gametype = COMMON_CVARS
            .iter()
            .find(|cvar| cvar.name == "g_gametype")
            .unwrap();
        assert_eq!(g_gametype.flags, CV_SERVERINFO | CV_USERINFO | CV_LATCH);
        let redteam = MISSIONPACK_CVARS
            .iter()
            .find(|cvar| cvar.name == "g_redteam")
            .unwrap();
        assert!(redteam.team_shader && redteam.track);
        assert_eq!(redteam.value, "Stroggs");
        let bluetam = MISSIONPACK_CVARS
            .iter()
            .find(|cvar| cvar.name == "g_blueteam")
            .unwrap();
        assert_eq!(bluetam.value, "Pagans");
    }
}

// ---------------------------------------------------------------------------
// Live layer: Q3GameSettings (settings.ts)
// ---------------------------------------------------------------------------

pub fn f(settings: f64) -> f64 {
    (settings as f32) as f64 as f32 as f64
}

/// Cvar snapshot retained at `G_UpdateCvars`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3CvarSnapshot {
    pub name: String,
    pub value: String,
    pub modification_count: i32,
    pub numeric_value: f64,
    pub integer_value: i32,
}

impl Q3CvarSnapshot {
    pub fn new(name: &str, value: String) -> Self {
        let numeric = value.parse::<f64>().unwrap_or(0.0);
        Self {
            name: name.to_string(),
            value: value.clone(),
            modification_count: 0,
            numeric_value: numeric,
            integer_value: value.parse::<f64>().map(|v| v.trunc() as i32).unwrap_or(0),
        }
    }
}

/// Minimal host seam.
pub trait Q3SettingsHost {
    fn get(&self, name: &str) -> Option<Q3CvarSnapshot>;
    fn register(&mut self, name: &str, value: &str, flags: i32) -> Q3CvarSnapshot;
    fn send_server_command(&mut self, client: i32, command: String);
    fn remap_teams(&mut self);
}

#[derive(Clone, Debug, PartialEq)]
pub struct GameCvarLike {
    pub name: &'static str,
    pub value: &'static str,
    pub flags: i32,
    pub track: bool,
    pub team_shader: bool,
}

impl GameCvarLike {
    pub fn from_game_cvar(c: &GameCvar) -> Self {
        Self { name: c.name, value: c.value, flags: c.flags, track: c.track, team_shader: c.team_shader }
    }
}

/// `q3GameCvarDefinitions`.
pub fn q3_game_cvar_definitions(missionpack: bool) -> Vec<GameCvarLike> {
    let mut v = Vec::new();
    for c in &COMMON_CVARS {
        v.push(GameCvarLike::from_game_cvar(c));
    }
    if missionpack {
        for c in &MISSIONPACK_CVARS {
            v.push(GameCvarLike::from_game_cvar(c));
        }
    }
    for c in &FINAL_CVARS {
        v.push(GameCvarLike::from_game_cvar(c));
    }
    v
}

/// `Q3GameSettings`.
pub struct Q3GameSettings {
    pub missionpack: bool,
    pub definitions: Vec<GameCvarLike>,
    pub snapshots: std::collections::HashMap<String, Q3CvarSnapshot>,
}

impl Q3GameSettings {
    pub fn new(missionpack: bool) -> Self {
        Self {
            missionpack,
            definitions: q3_game_cvar_definitions(missionpack),
            snapshots: std::collections::HashMap::new(),
        }
    }
    pub fn register(&mut self, build_date: &str, host: &mut dyn Q3SettingsHost) {
        for def in &self.definitions {
            if def.name == "g_restarted" {
                host.register("gamename", "baseq3", 0);
                host.register("gamedate", build_date, 0);
            }
            let cur = host.register(def.name, def.value, def.flags);
            self.snapshots.insert(def.name.to_string(), cur);
        }
    }
    pub fn snapshot(&self, name: &str) -> &Q3CvarSnapshot {
        self.snapshots.get(name).expect(&format!("Unregistered Q3 game cvar {name}"))
    }
    pub fn integer(&self, name: &str) -> i32 {
        self.snapshot(name).integer_value
    }
    pub fn number(&self, name: &str) -> f64 {
        f(self.snapshot(name).numeric_value)
    }
    pub fn string(&self, name: &str) -> &str {
        &self.snapshot(name).value
    }
    pub fn update(&mut self, host: &dyn Q3SettingsHost, prints: &mut Vec<String>) -> bool {
        let mut remapped = false;
        let names: Vec<String> = self.definitions.iter().map(|d| d.name.to_string()).collect();
        for name in names {
            let def = self.definitions.iter().find(|d| d.name == name).unwrap().clone();
            let previous = self.snapshots.get(&name).cloned().unwrap();
            let current = host.get(&name).expect(&format!("Game cvar disappeared: {name}"));
            self.snapshots.insert(name.clone(), current.clone());
            if previous.modification_count == current.modification_count {
                continue;
            }
            if def.track {
                prints.push(format!("print \"Server: {} changed to {}\"", name, current.value));
            }
            if def.team_shader {
                remapped = true;
            }
        }
        remapped
    }
    pub fn capture_save_state(&self) -> Vec<Q3CvarSnapshot> {
        self.definitions
            .iter()
            .map(|d| self.snapshots.get(d.name).cloned().expect("missing snapshot"))
            .collect()
    }
    pub fn restore_save_state(&mut self, saved: &[Q3CvarSnapshot]) -> Result<(), String> {
        if saved.len() != self.definitions.len() {
            return Err("invalid settings snapshot names".to_string());
        }
        let mut restored: std::collections::HashMap<String, Q3CvarSnapshot> = std::collections::HashMap::new();
        for snap in saved {
            let canonical = self
                .definitions
                .iter()
                .find(|d| d.name.to_lowercase() == snap.name.to_lowercase())
                .map(|d| d.name.to_string());
            match canonical {
                None => return Err("invalid settings snapshot names".to_string()),
                Some(name) => {
                    if restored.contains_key(&name) {
                        return Err("invalid settings snapshot names".to_string());
                    }
                    restored.insert(name, snap.clone());
                }
            }
        }
        if restored.len() != self.definitions.len() {
            return Err("invalid settings snapshot names".to_string());
        }
        self.snapshots = restored;
        Ok(())
    }
}

/// In-memory host for tests.
#[derive(Clone)]
pub struct MemorySettingsHost {
    pub cvars: std::collections::HashMap<String, Q3CvarSnapshot>,
    pub commands: Vec<String>,
    pub remapped: bool,
}

impl MemorySettingsHost {
    pub fn new() -> Self {
        Self { cvars: std::collections::HashMap::new(), commands: Vec::new(), remapped: false }
    }
}

impl Q3SettingsHost for MemorySettingsHost {
    fn get(&self, name: &str) -> Option<Q3CvarSnapshot> {
        self.cvars.get(name).cloned()
    }
    fn register(&mut self, name: &str, value: &str, _flags: i32) -> Q3CvarSnapshot {
        let snap = Q3CvarSnapshot::new(name, value.to_string());
        self.cvars.insert(name.to_string(), snap.clone());
        snap
    }
    fn send_server_command(&mut self, _client: i32, command: String) {
        self.commands.push(command);
    }
    fn remap_teams(&mut self) {
        self.remapped = true;
    }
}

#[cfg(test)]
mod q3_game_settings_tests {
    use super::*;

    #[test]
    fn definitions_and_register() {
        assert_eq!(q3_game_cvar_definitions(false).len(), 48);
        assert_eq!(q3_game_cvar_definitions(true).len(), 59);
        let mut settings = Q3GameSettings::new(true);
        let mut host = MemorySettingsHost::new();
        settings.register("2024-01-01", &mut host);
        assert!(host.cvars.contains_key("gamename"));
        assert_eq!(host.cvars.get("gamename").unwrap().value, "baseq3");
        assert_eq!(host.cvars.get("gamedate").unwrap().value, "2024-01-01");
        assert_eq!(settings.string("g_redteam"), "Stroggs");
        assert_eq!(settings.integer("g_gametype"), 0);
        assert_eq!(settings.number("g_gravity"), 800.0);
        // update with no changes => no prints, no remap
        let mut prints = Vec::new();
        let remapped = settings.update(&host, &mut prints);
        assert!(!remapped);
        assert!(prints.is_empty());
        // change a tracked cvar
        let mut host2 = host.clone();
        host2.cvars.get_mut("dmflags").unwrap().modification_count = 1;
        host2.cvars.get_mut("dmflags").unwrap().value = "123".to_string();
        let remapped2 = settings.update(&host2, &mut prints);
        assert!(!remapped2);
        assert_eq!(prints.len(), 1);
        assert!(prints[0].contains("dmflags"));
        // team shader triggers remap
        let mut host3 = host2.clone();
        host3.cvars.get_mut("g_redteam").unwrap().modification_count = 1;
        host3.cvars.get_mut("g_redteam").unwrap().value = "Reds".to_string();
        let mut prints3 = Vec::new();
        let remapped3 = settings.update(&host3, &mut prints3);
        assert!(remapped3);
        // capture/restore roundtrip case-insensitive
        let captured = settings.capture_save_state();
        let mut settings2 = Q3GameSettings::new(true);
        settings2.restore_save_state(&captured).unwrap();
        assert_eq!(settings2.string("g_redteam"), settings.string("g_redteam"));
        let mut bad = captured.clone();
        bad[0].name = "nonexistent".to_string();
        assert!(Q3GameSettings::new(true).restore_save_state(&bad).is_err());
    }
}
