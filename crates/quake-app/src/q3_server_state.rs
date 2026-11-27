// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 server state.
//! Port of `src/app/bootstrap/simulation/q3/server-state.ts`
//! (`Q3ServerState`): cvar registry, configstrings, userinfo, and
//! stored user commands shared by the selected game and its network
//! host.

use std::collections::BTreeMap;

use quake_contracts::common::{CommandContext, CommandDialect, CommandOrigin};
use quake_contracts::identity::SessionId;
use quake_core::cvar_info::{set_info_value, InfoDialect, InfoOptions, InfoTarget};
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
        Self::with_filter(
            session,
            max_clients,
            map_name,
            Option::<Box<dyn Fn(i32, &WireUserCommand) -> WireUserCommand>>::None,
        )
    }

    pub fn with_filter<F>(
        session: &SessionId,
        max_clients: i64,
        map_name: &str,
        filter: Option<F>,
    ) -> Self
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
                let _ = cvars.set_with_force("sv_mapname", map_name, true);
            }
        }
        {
            let cur = cvars.get("sv_maxclients").map(|c| c.value);
            if cur.as_deref() != Some(max_clients.to_string().as_str()) {
                let _ = cvars.set_with_force("sv_maxclients", &max_clients.to_string(), true);
            }
        }
        {
            let cur = cvars.get("mapname").map(|c| c.value);
            if cur.as_deref() != Some(map_name) {
                let _ = cvars.set_with_force("mapname", map_name, true);
            }
        }
        let mut state = Q3ServerState {
            cvars,
            values: BTreeMap::new(),
            userinfo: BTreeMap::new(),
            commands: BTreeMap::new(),
            max_clients,
            filter_user_command: filter.map(|filter| {
                Box::new(filter) as Box<dyn Fn(i32, &WireUserCommand) -> WireUserCommand>
            }),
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
        let mut result = String::new();
        for value in self
            .cvars
            .canonical_snapshots(CvarFlag::ServerInfo.as_u32())
        {
            if let Ok(next) = set_info_value(
                &result,
                &value.name,
                &value.value,
                &InfoOptions {
                    dialect: InfoDialect::Q3,
                    maximum_length: 1024,
                    target: InfoTarget::ServerInfo,
                    server_high_characters: false,
                    print: String::new(),
                },
            ) {
                result = next
            }
        }
        result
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
        let angles = reader
            .field("angles")?
            .list(|value| value.integer(i64::MIN))?;
        if angles.len() != 3 {
            return reader.fail("command requires three angles");
        }
        Ok(WireUserCommand {
            server_time: reader.field("serverTime")?.integer(i64::MIN)? as i32,
            angles: [angles[0] as i32, angles[1] as i32, angles[2] as i32],
            forwardmove: reader.field("forwardmove")?.integer(i64::MIN)? as i32,
            rightmove: reader.field("rightmove")?.integer(i64::MIN)? as i32,
            upmove: reader.field("upmove")?.integer(i64::MIN)? as i32,
            buttons: reader.field("buttons")?.integer(i64::MIN)? as i32,
            weapon: reader.field("weapon")?.integer(i64::MIN)? as i32,
        })
    }

    fn read_slots<T, F>(
        reader: &SaveReader<'_>,
        maximum: i32,
        read: F,
    ) -> Result<BTreeMap<i32, T>, SaveFormatError>
    where
        F: Fn(SaveReader<'_>) -> Result<T, SaveFormatError>,
    {
        let entries = reader.list(|entry| {
            Ok((
                entry.field("slot")?.integer(0)? as i32,
                read(entry.field("value")?)?,
            ))
        })?;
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
        let configstrings = Self::read_slots(
            &reader.field("configstrings")?,
            Q3_CONFIGSTRING_COUNT,
            |value| value.string(),
        )?;
        let userinfo = Self::read_slots(&reader.field("userinfo")?, Q3_CLIENT_COUNT, |value| {
            value.string()
        })?;
        let commands = Self::read_slots(
            &reader.field("commands")?,
            Q3_CLIENT_COUNT,
            |entry: SaveReader<'_>| Self::read_command(&entry),
        )?;
        if !matches!(reader.field("cvars")?.raw(), Some(Value::Array(_))) {
            return reader.fail("expected cvar entries");
        }
        let cvar_entries = reader.field("cvars")?.list(|entry: SaveReader<'_>| {
            Ok((
                entry.field("name")?.string()?,
                entry.field("value")?.string()?,
            ))
        })?;
        let cvar_entries: Vec<(String, String)> = cvar_entries;
        for (name, value) in cvar_entries {
            let _ = self.cvars.set_with_force(&name, &value, true);
        }
        self.values = configstrings;
        self.userinfo = userinfo;
        self.commands = commands;
        Ok(())
    }
}
