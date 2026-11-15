// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 server cvar registration.
//! Port of `registerQ2ServerCvars` and `q2SourceDeathmatchFlags` from
//! `src/settings/server/q2-owner.ts`.

use quake_contracts::common::CommandDialect;

use crate::cvars::{CvarRegistry, Q2CvarFlag};

fn flag(value: Q2CvarFlag) -> u32 {
    value as u32
}

const RERELEASE_COMBAT_DEFAULTS: [(&str, &str, u32); 18] = [
    ("g_instant_weapon_switch", "0", Q2CvarFlag::Latch as u32),
    ("g_weapon_respawn_time", "30", 0),
    ("g_dm_weapons_stay", "0", 0),
    ("g_infinite_ammo", "0", 0),
    ("g_instagib", "0", Q2CvarFlag::Latch as u32),
    ("g_no_health", "0", 0),
    ("g_no_armor", "0", 0),
    ("g_no_items", "0", 0),
    ("g_dm_instant_items", "1", 0),
    ("g_dm_same_level", "0", 0),
    ("g_no_mines", "0", 0),
    ("g_no_nukes", "0", 0),
    ("g_no_spheres", "0", 0),
    ("g_dm_random_items", "0", 0),
    ("g_dm_no_quadfire_drop", "0", 0),
    ("g_dm_no_quad_drop", "0", 0),
    ("g_dm_no_stack_double", "0", 0),
    ("g_dm_strong_mines", "0", 0),
];

const PLAYER_NUMBERS: [(&str, &str, u32); 11] = [
    ("maxspectators", "4", Q2CvarFlag::ServerInfo as u32),
    ("flood_msgs", "4", 0),
    ("flood_persecond", "4", 0),
    ("flood_waitdelay", "10", 0),
    ("sv_rollspeed", "200", 0),
    ("sv_rollangle", "2", 0),
    ("run_pitch", "0.002", 0),
    ("run_roll", "0.005", 0),
    ("bob_up", "0.005", 0),
    ("bob_pitch", "0.002", 0),
    ("bob_roll", "0.002", 0),
];

const RERELEASE_BOOLEANS: [(&str, &str, u32); 8] = [
    ("g_coop_squad_respawn", "1", Q2CvarFlag::Latch as u32),
    ("g_coop_instanced_items", "1", Q2CvarFlag::Latch as u32),
    ("g_coop_enable_lives", "0", Q2CvarFlag::Latch as u32),
    ("g_coop_player_collision", "0", Q2CvarFlag::Latch as u32),
    ("g_dm_force_respawn", "0", 0),
    ("g_dm_no_fall_damage", "0", 0),
    ("g_dm_spawn_farthest", "1", 0),
    ("g_dm_allow_exit", "0", 0),
];

const RERELEASE_NUMBERS: [(&str, &str, u32); 2] = [
    ("g_coop_num_lives", "2", Q2CvarFlag::Latch as u32),
    ("g_dm_force_respawn_time", "0", 0),
];


const LMCTF_NUMERIC: [(&str, &str, u32); 8] = [
    ("ctfflags", "0", Q2CvarFlag::ServerInfo as u32),
    ("refset", "0", Q2CvarFlag::ServerInfo as u32),
    ("runes", "15", Q2CvarFlag::ServerInfo as u32),
    ("skinset", "0", Q2CvarFlag::ServerInfo as u32),
    ("disabled_weps", "0", 0),
    ("timelimit", "0", Q2CvarFlag::ServerInfo as u32),
    ("fraglimit", "0", Q2CvarFlag::ServerInfo as u32),
    ("countdown_time", "15", 0),
];

const LMCTF_BOOLEANS: [(&str, &str, u32); 3] = [
    ("flag_init", "0", 0),
    ("fastswitch", "0", 0),
    ("autolock", "0", 0),
];

const LMCTF_STRINGS: [(&str, &str, u32); 2] = [
    ("refpassword", "", 0),
    ("rcon_password", "", 0),
];

/// `LMCTF_CONSOLE_NAMES`.
pub fn lmctf_console_names() -> Vec<&'static str> {
    LMCTF_NUMERIC
        .iter()
        .chain(LMCTF_BOOLEANS.iter())
        .chain(LMCTF_STRINGS.iter())
        .map(|(name, _, _)| *name)
        .chain(["maplist_file"])
        .collect()
}

/// `bindLmctfConsoleRules` registration half: registers every console name
/// and replays host-provided initial values when absent (the
/// `defineProperty` rule binding stays host-side).
pub fn register_lmctf_console_rules(registry: &mut CvarRegistry, initials: &[(&str, &str)]) {
    for (name, value, flags) in LMCTF_NUMERIC
        .iter()
        .chain(LMCTF_BOOLEANS.iter())
        .chain(LMCTF_STRINGS.iter())
    {
        let present = registry.get(name).is_some();
        registry.register(name, value, *flags);
        if !present {
            if let Some((_, initial)) = initials.iter().find(|(n, _)| n == name) {
                if initial != value {
                    registry.set(name, initial);
                }
            }
        }
    }
    registry.register("maplist_file", "maplist.txt", 0);
}

/// `q2SourceDeathmatchFlags`: rererelease re-derives dmflags bits from the
/// g_* cvars (classic returns dmflags unchanged).
pub fn q2_source_deathmatch_flags(registry: &CvarRegistry) -> i64 {
    let mut flags = registry.variable_value("dmflags") as i64;
    if registry.dialect != CommandDialect::Q2Rerelease {
        return flags;
    }
    for (name, mask, inverted) in [
        ("g_dm_weapons_stay", 4i64, false),
        ("g_dm_instant_items", 16, false),
        ("g_dm_same_level", 32, false),
        ("g_dm_no_quad_drop", 16384, true),
        ("g_infinite_ammo", 8192, false),
        ("g_no_health", 1, false),
        ("g_no_items", 2, false),
        ("g_no_armor", 2048, false),
    ] {
        let enabled = (registry.variable_value(name) != 0.0) != inverted;
        if enabled {
            flags |= mask;
        } else {
            flags &= !mask;
        }
    }
    flags
}

/// `registerQ2ServerCvars` core: the registration sequence with
/// host-provided player/CTF defaults.
pub struct Q2RegistrationDefaults {
    pub time_limit_minutes: f64,
    pub frag_limit: i32,
    pub capture_limit: i32,
}

pub fn register_q2_server_cvars(
    registry: &mut CvarRegistry,
    match_kind: &str,
    defaults: &Q2RegistrationDefaults,
) {
    if match_kind == "q2:deathball" {
        registry.register("dball_team1_skin", "male/ctf_r", 0);
        registry.register("dball_team2_skin", "male/ctf_b", 0);
        registry.register("goallimit", "0", 0);
    }
    if registry.dialect == CommandDialect::Q2Rerelease {
        for (name, value, flags) in RERELEASE_COMBAT_DEFAULTS {
            registry.register(name, value, flags);
        }
    }
    registry.register("sv_gravity", "800", 0);
    registry.register("g_select_empty", "0", flag(Q2CvarFlag::Archive));
    registry.register("sv_airaccelerate", "0", 0);
    registry.register("dmflags", "0", flag(Q2CvarFlag::ServerInfo));
    registry.register(
        "timelimit",
        &format!("{}", defaults.time_limit_minutes),
        flag(Q2CvarFlag::ServerInfo),
    );
    registry.register(
        "fraglimit",
        &format!("{}", defaults.frag_limit),
        flag(Q2CvarFlag::ServerInfo),
    );
    for (name, value, flags) in PLAYER_NUMBERS {
        registry.register(name, value, flags);
    }
    registry.register("password", "", flag(Q2CvarFlag::UserInfo));
    registry.register("spectator_password", "", flag(Q2CvarFlag::UserInfo));
    registry.register("needpass", "0", flag(Q2CvarFlag::ServerInfo));
    registry.register(
        "cheats",
        "0",
        flag(Q2CvarFlag::ServerInfo) | flag(Q2CvarFlag::Latch),
    );
    for axis in ["x", "y", "z"] {
        registry.register(&format!("gun_{axis}"), "0", 0);
    }
    registry.register(
        if registry.dialect == CommandDialect::Q2Rerelease {
            "g_map_list"
        } else {
            "sv_maplist"
        },
        "",
        0,
    );
    if registry.dialect == CommandDialect::Q2Rerelease {
        registry.register("g_map_list_shuffle", "0", 0);
        for (name, value, flags) in RERELEASE_BOOLEANS.iter().chain(RERELEASE_NUMBERS.iter()) {
            registry.register(name, value, *flags);
        }
    }
    if match_kind == "q2:ctf" {
        registry.register(
            "capturelimit",
            &format!("{}", defaults.capture_limit),
            flag(Q2CvarFlag::ServerInfo),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::common::{CommandContext, CommandOrigin};

    fn registry(dialect: CommandDialect) -> CvarRegistry {
        CvarRegistry::new(
            dialect,
            CommandContext {
                session: quake_contracts::identity::create_identity_owner("q2-owner").session().clone(),
                origin: CommandOrigin::ServerConsole,
                producer: None,
            },
        )
    }

    #[test]
    fn registers_classic_defaults() {
        let mut registry = registry(CommandDialect::Q2Classic);
        register_q2_server_cvars(
            &mut registry,
            "q2:ctf",
            &Q2RegistrationDefaults {
                time_limit_minutes: 15.0,
                frag_limit: 10,
                capture_limit: 8,
            },
        );
        assert_eq!(registry.variable_value("sv_gravity"), 800.0);
        assert_eq!(registry.variable_value("dmflags"), 0.0);
        assert_eq!(registry.variable_value("capturelimit"), 8.0);
        assert!(registry.get("g_map_list").is_none());
        assert!(registry.get("sv_maplist").is_some());
    }

    #[test]
    fn registers_rerelease_combat_defaults() {
        let mut registry = registry(CommandDialect::Q2Rerelease);
        register_q2_server_cvars(
            &mut registry,
            "q2:deathball",
            &Q2RegistrationDefaults {
                time_limit_minutes: 0.0,
                frag_limit: 0,
                capture_limit: 0,
            },
        );
        assert!(registry.get("g_instagib").is_some());
        assert!(registry.get("g_map_list").is_some());
        assert!(registry.get("dball_team1_skin").is_some());
        assert_eq!(registry.variable_value("g_dm_instant_items"), 1.0);
        registry.set("g_no_health", "1");
        let flags = q2_source_deathmatch_flags(&registry);
        assert!(flags & 1 != 0);
    }

    #[test]
    fn lmctf_registers() {
        let mut registry = registry(CommandDialect::Q2Classic);
        register_lmctf_console_rules(&mut registry, &[("runes", "3")]);
        assert_eq!(registry.variable_value("runes"), 3.0);
        assert_eq!(registry.variable_value("countdown_time"), 15.0);
        assert_eq!(registry.get("maplist_file").map(|read| read.value), Some("maplist.txt".to_string()));
        assert_eq!(lmctf_console_names().len(), 14);
    }
}
