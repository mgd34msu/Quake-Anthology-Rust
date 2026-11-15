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
