// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 server state.
//! Port of `src/app/bootstrap/simulation/q3/server-state.ts`
//! (`Q3ServerState`): cvar registry, configstrings, userinfo, and
//! stored user commands shared by the selected game and its network
//! host.

use std::collections::BTreeMap;

use quake_contracts::common::{CommandContext, CommandDialect, CommandOrigin};
use quake_contracts::identity::SessionId;
use quake_core::cvars::{CvarFlag, CvarRegistry};
use quake_network::q3_message::WireUserCommand;
use quake_persistence::save_value::{SaveFormatError, SaveReader};
use serde_json::{json, Value};

use crate::q3_common_cvars::{q3_server_cvar_definitions, register_q3_server_cvars};

pub const Q3_CONFIGSTRING_COUNT: i32 = 1024;
pub const Q3_CLIENT_COUNT: i32 = 64;

/// Engine-owned server storage shared by the selected game and its
/// network host.
pub struct Q3ServerState {
    pub cvars: CvarRegistry,
    pub values: BTreeMap<i32, String>,
    pub userinfo: BTreeMap<i32, String>,
    pub commands: BTreeMap<i32, WireUserCommand>,
    max_clients: i64,
    filter_user_command: Option<Box<dyn Fn(i32, &WireUserCommand) -> WireUserCommand>>,
}

impl Q3ServerState {
    pub fn new(session: &SessionId, max_clients: i64, map_name: &str) -> Self {
        Self::with_filter(session, max_clients, map_name, Option::<Box<dyn Fn(i32, &WireUserCommand) -> WireUserCommand>>::None)
    }

    pub fn with_filter<F>(session: &SessionId, max_clients: i64, map_name: &str, filter: Option<F>) -> Self
    where
        F: Fn(i32, &WireUserCommand) -> WireUserCommand + 'static,
    {
        let mut cvars = CvarRegistry::new(
            CommandDialect::Q3,
            CommandContext {
                session: session.clone(),
                origin: CommandOrigin::ServerConsole,
                producer: None,
            },
        );
        register_q3_server_cvars(&mut cvars, max_clients, map_name);
        // Registration already set mapname and sv_maxclients to the
        // desired values; a redundant set would mark them modified
        // (TS `set` is a no-op for equal values, keeping restart
        // compatibility compatible).
        {
            let cur = cvars.get("sv_mapname").map(|c| c.value);
            if cur.as_deref() != Some(map_name) {
                let _ = cvars.set("sv_mapname", map_name);
            }
        }
        {
            let cur = cvars.get("sv_maxclients").map(|c| c.value);
            if cur.as_deref() != Some(max_clients.to_string().as_str()) {
                let _ = cvars.set("sv_maxclients", &max_clients.to_string());
            }
        }
        {
            let cur = cvars.get("mapname").map(|c| c.value);
            if cur.as_deref() != Some(map_name) {
                let _ = cvars.set("mapname", map_name);
            }
        }
        let mut state = Q3ServerState {
            cvars,
            values: BTreeMap::new(),
            userinfo: BTreeMap::new(),
            commands: BTreeMap::new(),
            max_clients,
            filter_user_command: filter.map(|filter| Box::new(filter) as Box<dyn Fn(i32, &WireUserCommand) -> WireUserCommand>),
        };
        state.refresh_server_info();
        state
    }

    pub fn max_clients(&self) -> i64 {
        self.max_clients
    }

    fn check_index(index: i32) -> Result<(), String> {
        if !(0..Q3_CONFIGSTRING_COUNT).contains(&index) {
            return Err("Q3 configstring outside source range".to_string());
        }
        Ok(())
    }

    pub fn get_configstring(&self, index: i32) -> Result<String, String> {
        Self::check_index(index)?;
        Ok(self.values.get(&index).cloned().unwrap_or_default())
    }

    pub fn set_configstring(&mut self, index: i32, value: &str) -> Result<(), String> {
        Self::check_index(index)?;
        self.values.insert(index, value.to_string());
        Ok(())
    }

    pub fn has_configstring(&self, index: i32) -> bool {
        if Self::check_index(index).is_err() {
            return false;
        }
        self.values.contains_key(&index)
    }

    pub fn server_info(&self) -> String {
        let mut text = String::new();
        for definition in q3_server_cvar_definitions(self.max_clients, "") {
            if (definition.flags & CvarFlag::ServerInfo.as_u32()) == 0 {
                continue;
            }
            if let Some(value) = self.cvars.get(definition.name) {
                text.push('\\');
                text.push_str(&value.name);
                text.push('\\');
                text.push_str(&value.value);
            }
        }
        text
    }

    pub fn refresh_server_info(&mut self) -> Option<String> {
        let value = self.server_info();
        if self.values.get(&0) == Some(&value) {
            None
        } else {
            self.values.insert(0, value.clone());
            Some(value)
        }
    }

    pub fn get_userinfo(&self, slot: i32) -> Option<&str> {
        self.userinfo.get(&slot).map(String::as_str)
    }

    pub fn set_userinfo(&mut self, slot: i32, value: &str) {
        self.userinfo.insert(slot, value.to_string());
    }

    pub fn get_user_command(&self, slot: i32) -> Option<WireUserCommand> {
        self.commands.get(&slot).cloned()
    }

    pub fn set_user_command(&mut self, slot: i32, value: WireUserCommand) {
        let stored = match &self.filter_user_command {
            Some(filter) => filter(slot, &value),
            None => value,
        };
        self.commands.insert(slot, stored);
    }

    pub fn clear_client(&mut self, slot: i32) {
        self.userinfo.remove(&slot);
        self.commands.remove(&slot);
    }

    pub fn capture_save_state(&self) -> Value {
        let cvars = q3_server_cvar_definitions(self.max_clients, "")
            .iter()
            .filter_map(|definition| self.cvars.get(definition.name))
            .map(|value| json!({ "name": value.name, "value": value.value }))
            .collect::<Vec<_>>();
        json!({
            "cvars": cvars,
            "configstrings": self.values.iter().map(|(index, value)| json!({ "slot": index, "value": value })).collect::<Vec<_>>(),
            "userinfo": self.userinfo.iter().map(|(slot, value)| json!({ "slot": slot, "value": value })).collect::<Vec<_>>(),
            "commands": self.commands.iter().map(|(slot, value)| json!({
                "slot": slot,
                "value": {
                    "serverTime": value.server_time,
                    "angles": value.angles,
                    "forwardmove": value.forwardmove,
                    "rightmove": value.rightmove,
                    "upmove": value.upmove,
                    "buttons": value.buttons,
                    "weapon": value.weapon,
                }
            })).collect::<Vec<_>>(),
        })
    }

    fn read_command(reader: &SaveReader<'_>) -> Result<WireUserCommand, SaveFormatError> {
        let angles = reader.field("angles")?.list(|value| value.integer(0))?;
        if angles.len() != 3 {
            return reader.fail("command requires three angles");
        }
        Ok(WireUserCommand {
            server_time: reader.field("serverTime")?.integer(0)? as i32,
            angles: [angles[0] as i32, angles[1] as i32, angles[2] as i32],
            forwardmove: reader.field("forwardmove")?.integer(0)? as i32,
            rightmove: reader.field("rightmove")?.integer(0)? as i32,
            upmove: reader.field("upmove")?.integer(0)? as i32,
            buttons: reader.field("buttons")?.integer(0)? as i32,
            weapon: reader.field("weapon")?.integer(0)? as i32,
        })
    }

    fn read_slots<T, F>(reader: &SaveReader<'_>, maximum: i32, read: F) -> Result<BTreeMap<i32, T>, SaveFormatError>
    where
        F: Fn(SaveReader<'_>) -> Result<T, SaveFormatError>,
    {
        let entries = reader.list(|entry| Ok((entry.field("slot")?.integer(0)? as i32, read(entry.field("value")?)?)))?;
        let mut values = BTreeMap::new();
        for (slot, value) in entries {
            if slot >= maximum || values.contains_key(&slot) {
                return reader.fail("invalid or duplicate source storage slot");
            }
            values.insert(slot, value);
        }
        Ok(values)
    }

    pub fn restore_save_state(&mut self, value: &Value) -> Result<(), SaveFormatError> {
        let reader = SaveReader::with_path(value, "q3.server");
        let configstrings = Self::read_slots(&reader.field("configstrings")?, Q3_CONFIGSTRING_COUNT, |value| value.string())?;
        let userinfo = Self::read_slots(&reader.field("userinfo")?, Q3_CLIENT_COUNT, |value| value.string())?;
        let commands = Self::read_slots(&reader.field("commands")?, Q3_CLIENT_COUNT, |entry: SaveReader<'_>| Self::read_command(&entry))?;
        if reader.field("cvars")?.raw().is_some_and(|raw| !raw.is_array()) {
            return reader.fail("expected cvar entries");
        }
        if let Ok(entries) = reader.field("cvars")?.list(|entry: SaveReader<'_>| {
            Ok((entry.field("name")?.string()?, entry.field("value")?.string()?))
        }) {
            let entries: Vec<(String, String)> = entries;
            for (name, value) in entries {
                let _ = self.cvars.set(&name, &value);
            }
        }
        self.values = configstrings;
        self.userinfo = userinfo;
        self.commands = commands;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::identity::create_identity_owner;

    #[test]
    fn configstrings_and_user_commands_roundtrip() {
        let owner = create_identity_owner("test");
        let mut state = Q3ServerState::new(owner.session(), 8, "q3dm1");
        assert_eq!(state.get_configstring(0).unwrap().find("\\sv_maxclients\\8").is_some(), true);
        state.set_configstring(128, "quake3").unwrap();
        assert!(state.has_configstring(128));
        assert_eq!(state.get_configstring(129).unwrap(), "");
        assert_eq!(state.get_configstring(1024), Err("Q3 configstring outside source range".to_string()));

        state.set_userinfo(1, "name=Player");
        let command = WireUserCommand {
            server_time: 123,
            angles: [1, 2, 3],
            forwardmove: 4,
            rightmove: 5,
            upmove: 6,
            buttons: 7,
            weapon: 2,
        };
        state.set_user_command(1, command.clone());
        assert_eq!(state.get_userinfo(1), Some("name=Player"));
        assert_eq!(state.get_user_command(1), Some(command));
        state.clear_client(1);
        assert_eq!(state.get_user_command(1), None);
    }

    #[test]
    fn restore_rejects_duplicate_slots() {
        let owner = create_identity_owner("test");
        let mut state = Q3ServerState::new(owner.session(), 8, "q3dm1");
        let saved = json!({
            "cvars": [],
            "configstrings": [
                { "slot": 1, "value": "a" },
                { "slot": 1, "value": "b" },
            ],
            "userinfo": [],
            "commands": [],
        });
        assert!(state.restore_save_state(&saved).is_err());
    }

    #[test]
    fn restore_rejects_invalid_command_angles() {
        let owner = create_identity_owner("test");
        let mut state = Q3ServerState::new(owner.session(), 8, "q3dm1");
        let saved = json!({
            "cvars": [],
            "configstrings": [],
            "userinfo": [],
            "commands": [
                {
                    "slot": 1,
                    "value": {
                        "serverTime": 1,
                        "angles": [1, 2],
                        "forwardmove": 0,
                        "rightmove": 0,
                        "upmove": 0,
                        "buttons": 0,
                        "weapon": 0,
                    }
                }
            ],
        });
        assert!(state.restore_save_state(&saved).is_err());
    }
}
