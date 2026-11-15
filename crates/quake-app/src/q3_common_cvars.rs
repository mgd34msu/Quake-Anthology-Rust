// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 common server cvars.
//! Port of `src/app/bootstrap/q3-common-cvars.ts`
//! (`q3ServerCvarDefinitions`, `q3ServerCvarNames`, `registerQ3ServerCvars`).

use quake_core::cvars::{CvarFlag, CvarRegistry};
use quake_world::q3_settings::COLLISION_MAP_CVAR_DEFINITIONS;

/// Q3 protocol version.
pub const Q3_PROTOCOL_VERSION: u32 = 68;

/// One cvar definition.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Q3CvarDefinition {
    pub name: &'static str,
    pub value: String,
    pub flags: u32,
}

/// `q3ServerCvarDefinitions` for a max-client count and map name.
pub fn q3_server_cvar_definitions(max_clients: i64, map_name: &str) -> Vec<Q3CvarDefinition> {
    let server_info = CvarFlag::ServerInfo.as_u32();
    let read_only = CvarFlag::ReadOnly.as_u32();
    let system_info = CvarFlag::SystemInfo.as_u32();
    let none = CvarFlag::None.as_u32();
    let archive = CvarFlag::Archive.as_u32();
    let latch = CvarFlag::Latch.as_u32();
    let temporary = CvarFlag::Temporary.as_u32();
    let mut definitions = vec![
        Q3CvarDefinition { name: "protocol", value: Q3_PROTOCOL_VERSION.to_string(), flags: server_info | read_only },
        Q3CvarDefinition { name: "sv_pure", value: "1".to_string(), flags: system_info },
        Q3CvarDefinition { name: "sv_allowDownload", value: "0".to_string(), flags: server_info },
        Q3CvarDefinition { name: "sv_maxRate", value: "0".to_string(), flags: server_info },
        Q3CvarDefinition { name: "sv_fps", value: "20".to_string(), flags: none },
        Q3CvarDefinition { name: "sv_serverid", value: "0".to_string(), flags: system_info | read_only },
        Q3CvarDefinition { name: "sv_paks", value: String::new(), flags: system_info | read_only },
        Q3CvarDefinition { name: "sv_pakNames", value: String::new(), flags: system_info | read_only },
        Q3CvarDefinition { name: "sv_referencedPaks", value: String::new(), flags: system_info | read_only },
        Q3CvarDefinition { name: "sv_referencedPakNames", value: String::new(), flags: system_info | read_only },
        Q3CvarDefinition { name: "sv_maxclients", value: max_clients.to_string(), flags: server_info | latch },
        Q3CvarDefinition { name: "mapname", value: map_name.to_string(), flags: server_info | read_only },
        Q3CvarDefinition { name: "sv_mapname", value: String::new(), flags: server_info | read_only },
        Q3CvarDefinition { name: "sv_privateClients", value: "0".to_string(), flags: server_info },
        Q3CvarDefinition { name: "sv_privatePassword", value: String::new(), flags: temporary },
        Q3CvarDefinition { name: "sv_reconnectlimit", value: "3".to_string(), flags: none },
        Q3CvarDefinition { name: "sv_minPing", value: "0".to_string(), flags: archive | server_info },
        Q3CvarDefinition { name: "sv_maxPing", value: "0".to_string(), flags: archive | server_info },
        Q3CvarDefinition { name: "sv_floodProtect", value: "1".to_string(), flags: archive | server_info },
        Q3CvarDefinition { name: "sv_strictAuth", value: "1".to_string(), flags: archive },
        Q3CvarDefinition { name: "bot_enable", value: "1".to_string(), flags: none },
        Q3CvarDefinition { name: "logfile", value: "0".to_string(), flags: temporary },
    ];
    for (name, value, flags) in COLLISION_MAP_CVAR_DEFINITIONS {
        definitions.push(Q3CvarDefinition {
            name,
            value: value.to_string(),
            flags: *flags,
        });
    }
    definitions
}

/// `q3ServerCvarNames`: definition names with zeroed settings.
pub fn q3_server_cvar_names() -> Vec<&'static str> {
    q3_server_cvar_definitions(0, "")
        .into_iter()
        .map(|definition| definition.name)
        .collect()
}

/// `registerQ3ServerCvars`.
pub fn register_q3_server_cvars(cvars: &mut CvarRegistry, max_clients: i64, map_name: &str) {
    for definition in q3_server_cvar_definitions(max_clients, map_name) {
        cvars.register(definition.name, &definition.value, definition.flags);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::common::{CommandContext, CommandDialect, CommandOrigin};
    use quake_contracts::identity::create_identity_owner;

    #[test]
    fn definitions_match_source() {
        let definitions = q3_server_cvar_definitions(8, "q3dm1");
        let by_name = |name: &str| definitions.iter().find(|d| d.name == name).unwrap();
        assert_eq!(by_name("protocol").value, "68");
        assert_eq!(by_name("sv_maxclients").value, "8");
        assert_eq!(by_name("mapname").value, "q3dm1");
        assert_eq!(by_name("sv_fps").value, "20");
        assert_eq!(by_name("sv_privatePassword").flags, CvarFlag::Temporary.as_u32());
        assert_eq!(
            by_name("sv_maxclients").flags,
            (CvarFlag::ServerInfo as u32) | (CvarFlag::Latch as u32)
        );
    }

    #[test]
    fn names_cover_common_and_collision() {
        let names = q3_server_cvar_names();
        assert_eq!(names.len(), 22 + COLLISION_MAP_CVAR_DEFINITIONS.len());
        assert!(names.contains(&"sv_pure"));
        assert!(names.contains(&"cm_noAreas"));
    }

    #[test]
    fn register_populates_registry() {
        let owner = create_identity_owner("test");
        let mut cvars = CvarRegistry::new(
            CommandDialect::Q3,
            CommandContext {
                session: owner.session().clone(),
                origin: CommandOrigin::LocalConsole,
                producer: None,
            },
        );
        register_q3_server_cvars(&mut cvars, 12, "q3dm2");
        assert_eq!(cvars.get("sv_maxclients").map(|c| c.value), Some("12".to_string()));
        assert_eq!(cvars.get("mapname").map(|c| c.value), Some("q3dm2".to_string()));
    }
}
