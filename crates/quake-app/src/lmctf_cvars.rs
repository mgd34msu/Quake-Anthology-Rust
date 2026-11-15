// SPDX-License-Identifier: GPL-2.0-or-later
//! LMCTF console cvar definitions and rule binding.
//! Port of `src/settings/server/lmctf-cvars.ts`.

use quake_content::q2_lmctf_types::LmctfRules;
use quake_core::cvars::{CvarFlag, CvarRegistry};

/// `(cvar name, default, flags)` numeric rule.
pub const NUMERIC_RULES: [(&str, &str, u32); 8] = [
    ("ctfflags", "0", CvarFlag::ServerInfo as u32),
    ("refset", "0", CvarFlag::ServerInfo as u32),
    ("runes", "15", CvarFlag::ServerInfo as u32),
    ("skinset", "0", CvarFlag::ServerInfo as u32),
    ("disabled_weps", "0", 0),
    ("timelimit", "0", CvarFlag::ServerInfo as u32),
    ("fraglimit", "0", CvarFlag::ServerInfo as u32),
    ("countdown_time", "15", 0),
];

/// `(cvar name, default)` boolean rule.
pub const BOOLEAN_RULES: [(&str, &str); 3] = [
    ("flag_init", "0"),
    ("fastswitch", "0"),
    ("autolock", "0"),
];

/// `(cvar name, default)` string rule.
pub const STRING_RULES: [(&str, &str); 2] = [
    ("refpassword", ""),
    ("rcon_password", ""),
];

/// `LMCTF_CONSOLE_NAMES`.
pub fn lmctf_console_names() -> Vec<&'static str> {
    let mut names: Vec<&'static str> = NUMERIC_RULES.iter().map(|(name, _, _)| *name).collect();
    names.extend(BOOLEAN_RULES.iter().map(|(name, _)| *name));
    names.extend(STRING_RULES.iter().map(|(name, _)| *name));
    names.push("maplist_file");
    names
}

fn register_value(registry: &mut CvarRegistry, name: &str, default: &str, flags: u32, initial: &str) {
    let present = registry.get(name).is_some();
    registry.register(name, default, flags);
    if !present && initial != default {
        registry.set(name, initial);
    }
}

/// `bindLmctfConsoleRules`: register the rule cvars and apply the
/// source initial values (JS live getters become one-shot copies;
/// `LmctfRules` stays the source-owned copy).
pub fn bind_lmctf_console_rules(registry: &mut CvarRegistry, rules: &LmctfRules) {
    let numeric = [
        ("ctfflags", "0", CvarFlag::ServerInfo as u32, rules.ctf_flags.to_string()),
        ("refset", "0", CvarFlag::ServerInfo as u32, rules.ref_flags.to_string()),
        ("runes", "15", CvarFlag::ServerInfo as u32, rules.runes.to_string()),
        ("skinset", "0", CvarFlag::ServerInfo as u32, rules.skin_set.to_string()),
        ("disabled_weps", "0", 0, rules.disabled_weapons.to_string()),
        ("timelimit", "0", CvarFlag::ServerInfo as u32, rules.time_limit_minutes.to_string()),
        ("fraglimit", "0", CvarFlag::ServerInfo as u32, rules.frag_limit.to_string()),
        ("countdown_time", "15", 0, rules.countdown_seconds.to_string()),
    ];
    for (name, default, flags, initial) in numeric {
        register_value(registry, name, default, flags, &initial);
    }
    let boolean = [
        ("flag_init", rules.flag_init),
        ("fastswitch", rules.fast_switch),
        ("autolock", rules.auto_lock),
    ];
    for (name, value) in boolean {
        register_value(registry, name, "0", 0, if value { "1" } else { "0" });
    }
    register_value(registry, "refpassword", "", 0, &rules.ref_password);
    register_value(registry, "rcon_password", "", 0, &rules.rcon_password);
    registry.register("maplist_file", "maplist.txt", 0);
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::common::{CommandContext, CommandDialect, CommandOrigin};
    use quake_contracts::identity::create_identity_owner;

    #[test]
    fn binds_defaults_and_initials() {
        let owner = create_identity_owner("test");
        let mut registry = CvarRegistry::new(
            CommandDialect::Q2Classic,
            CommandContext {
                session: owner.session().clone(),
                origin: CommandOrigin::LocalConsole,
                producer: None,
            },
        );
        let rules = LmctfRules {
            ctf_flags: 5,
            ref_flags: 0,
            runes: 3,
            skin_set: 0,
            flag_init: true,
            disabled_weapons: 0,
            time_limit_minutes: 30,
            frag_limit: 0,
            map_list: Vec::new(),
            rcon_password: "pw".to_string(),
            fast_switch: false,
            ref_password: String::new(),
            auto_lock: false,
            countdown_seconds: 15,
            quad_seconds: 60,
        };
        bind_lmctf_console_rules(&mut registry, &rules);
        assert_eq!(registry.get("ctfflags").unwrap().value, "5");
        assert_eq!(registry.get("runes").unwrap().value, "3");
        assert_eq!(registry.get("flag_init").unwrap().value, "1");
        assert_eq!(registry.get("rcon_password").unwrap().value, "pw");
        assert_eq!(registry.get("maplist_file").unwrap().value, "maplist.txt");
        assert_eq!(lmctf_console_names().len(), 14);
    }
}