// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 game cvar definitions.
//! Pure tables from `src/content/q3/base/settings.ts`
//! (`q3GameCvarDefinitions`): common, missionpack, and final
//! cvars with archive/server/user/latch/readonly/norestart/
//! sysinfo flag bits. The settings registry stays host-side.

use crate::cvars::CvarFlag;

fn flag(f: CvarFlag) -> i32 {
    f.as_u32() as i32
}

/// One cvar definition.
#[derive(Clone, Debug, PartialEq)]
pub struct CvarDefinition {
    pub name: &'static str,
    pub value: &'static str,
    pub flags: i32,
    pub track: bool,
    pub team_shader: bool,
}

fn cvar(name: &'static str, value: &'static str) -> CvarDefinition {
    CvarDefinition {
        name,
        value,
        flags: 0,
        track: false,
        team_shader: false,
    }
}

fn flagged(name: &'static str, value: &'static str, flags: i32) -> CvarDefinition {
    CvarDefinition {
        name,
        value,
        flags,
        track: false,
        team_shader: false,
    }
}

fn tracked(name: &'static str, value: &'static str, flags: i32) -> CvarDefinition {
    CvarDefinition {
        name,
        value,
        flags,
        track: true,
        team_shader: false,
    }
}

/// Common cvars.
pub fn common_cvars() -> Vec<CvarDefinition> {
    vec![
        cvar("sv_cheats", ""),
        flagged("g_restarted", "0", flag(CvarFlag::ReadOnly)),
        flagged("g_gametype", "0", flag(CvarFlag::ServerInfo) | flag(CvarFlag::UserInfo) | flag(CvarFlag::Latch)),
        flagged("sv_maxclients", "8", flag(CvarFlag::ServerInfo) | flag(CvarFlag::Latch) | flag(CvarFlag::Archive)),
        flagged("g_maxGameClients", "0", flag(CvarFlag::ServerInfo) | flag(CvarFlag::Latch) | flag(CvarFlag::Archive)),
        tracked("dmflags", "0", flag(CvarFlag::ServerInfo) | flag(CvarFlag::Archive)),
        tracked("fraglimit", "20", flag(CvarFlag::ServerInfo) | flag(CvarFlag::Archive) | flag(CvarFlag::NoRestart)),
        tracked("timelimit", "0", flag(CvarFlag::ServerInfo) | flag(CvarFlag::Archive) | flag(CvarFlag::NoRestart)),
        tracked("capturelimit", "8", flag(CvarFlag::ServerInfo) | flag(CvarFlag::Archive) | flag(CvarFlag::NoRestart)),
        flagged("g_synchronousClients", "0", flag(CvarFlag::SystemInfo)),
        tracked("g_friendlyFire", "0", flag(CvarFlag::Archive)),
        flagged("g_teamAutoJoin", "0", flag(CvarFlag::Archive)),
        flagged("g_teamForceBalance", "0", flag(CvarFlag::Archive)),
        tracked("g_warmup", "20", flag(CvarFlag::Archive)),
        tracked("g_doWarmup", "0", 0),
        flagged("g_log", "games.log", flag(CvarFlag::Archive)),
        flagged("g_logSync", "0", flag(CvarFlag::Archive)),
        flagged("g_password", "", flag(CvarFlag::UserInfo)),
        flagged("g_banIPs", "", flag(CvarFlag::Archive)),
        flagged("g_filterBan", "1", flag(CvarFlag::Archive)),
        flagged("g_needpass", "0", flag(CvarFlag::ServerInfo) | flag(CvarFlag::ReadOnly)),
        cvar("dedicated", "0"),
        tracked("g_speed", "320", 0),
        tracked("g_gravity", "800", 0),
        tracked("g_knockback", "1000", 0),
        tracked("g_quadfactor", "3", 0),
        tracked("g_weaponrespawn", "5", 0),
        tracked("g_weaponTeamRespawn", "30", 0),
        tracked("g_forcerespawn", "20", 0),
        tracked("g_inactivity", "0", 0),
        cvar("g_debugMove", "0"),
        cvar("g_debugDamage", "0"),
        cvar("g_debugAlloc", "0"),
        cvar("g_motd", ""),
        cvar("com_blood", "1"),
        cvar("g_podiumDist", "80"),
        cvar("g_podiumDrop", "70"),
        flagged("g_allowVote", "1", flag(CvarFlag::Archive)),
        cvar("g_listEntity", "0"),
    ]
}

/// Missionpack cvars.
pub fn missionpack_cvars() -> Vec<CvarDefinition> {
    vec![
        cvar("g_obeliskHealth", "2500"),
        cvar("g_obeliskRegenPeriod", "1"),
        cvar("g_obeliskRegenAmount", "15"),
        flagged("g_obeliskRespawnDelay", "10", flag(CvarFlag::ServerInfo)),
        cvar("g_cubeTimeout", "30"),
        CvarDefinition {
            name: "g_redteam",
            value: "Stroggs",
            flags: flag(CvarFlag::Archive) | flag(CvarFlag::ServerInfo) | flag(CvarFlag::UserInfo),
            track: true,
            team_shader: true,
        },
        CvarDefinition {
            name: "g_blueteam",
            value: "Pagans",
            flags: flag(CvarFlag::Archive) | flag(CvarFlag::ServerInfo) | flag(CvarFlag::UserInfo),
            track: true,
            team_shader: true,
        },
        cvar("ui_singlePlayerActive", ""),
        CvarDefinition {
            name: "g_enableDust",
            value: "0",
            flags: flag(CvarFlag::ServerInfo),
            track: true,
            team_shader: false,
        },
        CvarDefinition {
            name: "g_enableBreath",
            value: "0",
            flags: flag(CvarFlag::ServerInfo),
            track: true,
            team_shader: false,
        },
        cvar("g_proxMineTimeout", "20000"),
    ]
}

/// Final (team arena) cvars.
pub fn final_cvars() -> Vec<CvarDefinition> {
    vec![
        cvar("g_smoothClients", "1"),
        flagged("pmove_fixed", "0", flag(CvarFlag::SystemInfo)),
        flagged("pmove_msec", "8", flag(CvarFlag::SystemInfo)),
        flagged("pmove_ladders", "1", flag(CvarFlag::SystemInfo)),
        cvar("g_rankings", "0"),
        cvar("sv_enableRankings", "0"),
        flagged("sv_rankingsActive", "0", flag(CvarFlag::ReadOnly)),
        flagged("sv_rankingsGameKey", "", flag(CvarFlag::ReadOnly) | flag(CvarFlag::ServerInfo)),
        flagged("sv_rankingsGameID", "", flag(CvarFlag::ReadOnly) | flag(CvarFlag::ServerInfo)),
    ]
}

/// `q3GameCvarDefinitions`: common + optional missionpack + final.
pub fn q3_game_cvar_definitions(missionpack: bool) -> Vec<CvarDefinition> {
    let mut all = common_cvars();
    if missionpack {
        all.extend(missionpack_cvars());
    }
    all.extend(final_cvars());
    all
}

#[cfg(test)]
mod q3_game_cvars_tests {
    use super::*;

    #[test]
    fn counts() {
        assert_eq!(common_cvars().len(), 39);
        assert_eq!(missionpack_cvars().len(), 11);
        assert_eq!(final_cvars().len(), 9);
        assert_eq!(q3_game_cvar_definitions(true).len(), 59);
        assert_eq!(q3_game_cvar_definitions(false).len(), 48);
    }

    #[test]
    fn flags() {
        let defs = q3_game_cvar_definitions(false);
        assert!(defs.iter().any(|d| d.name == "g_gametype" && d.flags & flag(CvarFlag::Latch) != 0));
        assert!(defs.iter().any(|d| d.name == "sv_rankingsActive" && d.flags & flag(CvarFlag::ReadOnly) != 0));
        assert!(defs.iter().any(|d| d.name == "g_speed" && d.track));
        let mp = q3_game_cvar_definitions(true);
        assert!(mp.iter().any(|d| d.name == "g_redteam" && d.team_shader));
    }
}
