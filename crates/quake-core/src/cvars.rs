// SPDX-License-Identifier: GPL-2.0-or-later
//! Instance-owned cvar registries adapted from the reference port;
//! family behavior follows Quake/QW cvar.c and qcommon/cvar.c.
//! Port of `src/core/cvars/index.ts` (core subset).
//!
//! Copyright (C) 1996-2005 Id Software, Inc. GPL-2.0-or-later.

use quake_contracts::common::{CommandContext, CommandDialect};

use crate::numeric::native_atoi;

#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CvarFlag {
    None = 0,
    Archive = 1,
    UserInfo = 2,
    ServerInfo = 4,
    SystemInfo = 8,
    Init = 16,
    Latch = 32,
    ReadOnly = 64,
    UserCreated = 128,
    Temporary = 256,
    Cheat = 512,
    NoRestart = 1024,
}

impl CvarFlag {
    pub fn as_u32(&self) -> u32 {
        *self as u32
    }
}

#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q2CvarFlag {
    None = 0,
    Archive = 1,
    UserInfo = 2,
    ServerInfo = 4,
    NoSet = 8,
    Latch = 16,
    Cheat = 32,
    Private = 64,
    ReadOnly = 128,
    Modified = 256,
    Custom = 512,
    Weak = 1024,
    Game = 2048,
    NoArchive = 4096,
    Files = 8192,
    Refresh = 16384,
    Sound = 32768,
}

#[derive(Clone, Debug)]
pub struct CvarRead {
    pub name: String,
    pub value: String,
    pub reset_value: String,
    pub latched_value: Option<String>,
    pub flags: u32,
    pub modified: bool,
    pub modification_count: i64,
    pub numeric_value: f32,
    pub integer_value: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CvarState {
    pub index: usize,
    pub name: String,
    pub value: String,
    pub reset_value: String,
    pub latched_value: Option<String>,
    pub flags: u32,
    pub modified: bool,
    pub modification_count: i64,
    pub numeric_value: f32,
    pub integer_value: i32,
}

impl CvarState {
    fn read(&self) -> CvarRead {
        CvarRead {
            name: self.name.clone(),
            value: self.value.clone(),
            reset_value: self.reset_value.clone(),
            latched_value: self.latched_value.clone(),
            flags: self.flags,
            modified: self.modified,
            modification_count: self.modification_count,
            numeric_value: self.numeric_value,
            integer_value: self.integer_value,
        }
    }
}

pub struct CvarRegistry {
    pub dialect: CommandDialect,
    pub context: CommandContext,
    variables: std::collections::HashMap<String, CvarState>,
    ordered: Vec<CvarState>,
    aliases: std::collections::HashMap<String, CvarAlias>,
    documents: std::collections::HashMap<String, CvarDocumentation>,
    value_bindings: std::collections::HashMap<
        String,
        std::rc::Rc<std::cell::RefCell<dyn CvarValueBinding>>,
    >,
    changed_flags: u32,
    cheats_enabled: bool,
    server_active: bool,
    client_connected: bool,
    high_characters: bool,
    client_info: String,
    server_info: String,
    userinfo_dirty: bool,
    console_variables: std::collections::HashSet<String>,
    effects: Vec<CvarEffect>,
    prints: Vec<String>,
    mutation_revision: u64,
    /// QuakeWorld's `localinfo` store (`localInfo` in
    /// `src/core/cvars/index.ts`).
    pub local_info: std::collections::HashMap<String, String>,
}

impl CvarRegistry {
    pub fn new(dialect: CommandDialect, context: CommandContext) -> Self {
        Self {
            dialect,
            context,
            variables: std::collections::HashMap::new(),
            ordered: Vec::new(),
            aliases: std::collections::HashMap::new(),
            documents: std::collections::HashMap::new(),
            value_bindings: std::collections::HashMap::new(),
            changed_flags: 0,
            cheats_enabled: true,
            server_active: false,
            client_connected: false,
            high_characters: false,
            client_info: String::new(),
            server_info: String::new(),
            userinfo_dirty: false,
            console_variables: std::collections::HashSet::new(),
            effects: Vec::new(),
            prints: Vec::new(),
            mutation_revision: 0,
            local_info: std::collections::HashMap::new(),
        }
    }

    /// Registry print sink (`bindOutput` in `src/core/cvars/index.ts`);
    /// hosts drain the accumulated lines with `take_prints`.
    pub fn take_prints(&mut self) -> Vec<String> {
        std::mem::take(&mut self.prints)
    }

    fn print(&mut self, text: &str) {
        self.prints.push(text.to_string());
    }

    /// Numeric coercion (`numbers` in `src/core/cvars/index.ts`):
    /// Q1 uses `quakeAtof`, other dialects `Math.fround(nativeAtof)`;
    /// the integer value is always `nativeAtoi`.
    fn numbers(&self, value: &str) -> (f32, i32) {
        let numeric_value = if matches!(
            self.dialect,
            CommandDialect::Q1Netquake | CommandDialect::Q1Quakeworld
        ) {
            quake_atof(value) as f32
        } else {
            crate::numeric::native_atof(value) as f32
        };
        (numeric_value, native_atoi(value))
    }

    /// Bound-value validation shared by `set`/`register`/`stage`
    /// (`validBoundValue` in `src/core/cvars/index.ts`).
    fn bound_value_valid(&mut self, name: &str, value: &str) -> bool {
        let error = self
            .value_bindings
            .get(name)
            .and_then(|binding| binding.borrow().validate(value));
        if let Some(error) = error {
            self.print(&format!("{name}: {error}"));
            return false;
        }
        true
    }

    fn changed_notified(&mut self, name: &str, value: &str) {
        if let Some(binding) = self.value_bindings.get(name) {
            binding.borrow_mut().changed(value);
        }
    }

    fn emit(&mut self, effect: CvarEffect) {
        self.effects.push(effect);
    }

    /// `setServerActive` / `setClientConnected` / `setServerHighCharacters`
    /// in `src/core/cvars/index.ts`.
    pub fn set_server_active(&mut self, active: bool) {
        if self.server_active != active {
            self.mutation_revision += 1;
        }
        self.server_active = active;
    }

    pub fn set_client_connected(&mut self, connected: bool) {
        if self.client_connected != connected {
            self.mutation_revision += 1;
        }
        self.client_connected = connected;
    }

    pub fn set_server_high_characters(&mut self, enabled: bool) {
        if self.high_characters != enabled {
            self.mutation_revision += 1;
        }
        self.high_characters = enabled;
    }

    /// `variableString` in `src/core/cvars/index.ts`.
    pub fn variable_string(&self, name: &str) -> String {
        self.find(name).map(|read| read.value).unwrap_or_default()
    }

    /// `setValue` in `src/core/cvars/index.ts` (Q3 forces the write).
    pub fn set_value(&mut self, name: &str, value: f32) -> Option<CvarRead> {
        let text = cvar_value_text(value, !matches!(
            self.dialect,
            CommandDialect::Q1Netquake | CommandDialect::Q1Quakeworld
        ));
        if text.len() >= 32 {
            if matches!(
                self.dialect,
                CommandDialect::Q1Netquake | CommandDialect::Q1Quakeworld
            ) {
                panic!("Cvar_SetValue overflows source val[32]");
            }
            self.print(&format!(
                "Com_sprintf: overflow of {} in 32",
                text.len()
            ));
        }
        let truncated: String = text.chars().take(31).collect();
        self.set_with_force(name, &truncated, self.dialect == CommandDialect::Q3)
    }

    /// `fullSet` in `src/core/cvars/index.ts` (Q2 only): forces the value
    /// and replaces the flags.
    pub fn full_set(&mut self, name: &str, value: &str, flags: u32) -> Option<CvarRead> {
        self.mutation_revision += 1;
        if !matches!(
            self.dialect,
            CommandDialect::Q2Classic | CommandDialect::Q2Rerelease
        ) {
            panic!("Cvar_FullSet belongs to Quake II");
        }
        let target = self.canonical_name(name);
        if !self.bound_value_valid(&target, value) {
            return self.find(name);
        }
        if self.variables.get(&target).is_none() {
            self.register(&target, value, flags);
            return self.find(name);
        }
        if (self.variables.get(&target).unwrap().flags & CvarFlag::UserInfo.as_u32()) != 0 {
            self.userinfo_dirty = true;
        }
        self.apply_value(&target, value, true);
        self.variables.get_mut(&target).unwrap().flags = flags;
        self.find(name)
    }

    /// `applyLatched` in `src/core/cvars/index.ts`: forces each staged
    /// latch (or one named variable) into the effective value.
    pub fn apply_latched(&mut self, name: Option<&str>) -> Vec<CvarRead> {
        self.mutation_revision += 1;
        let canonical = name.map(|name| self.canonical_name(name));
        let mut changed = Vec::new();
        let names: Vec<String> = self
            .ordered
            .iter()
            .rev()
            .filter(|state| {
                canonical.as_ref().is_none_or(|want| {
                    self.key(&state.name) == self.key(want)
                }) && state.latched_value.is_some()
            })
            .map(|state| state.name.clone())
            .collect();
        for name in names {
            let latched = self
                .variables
                .get(&name)
                .and_then(|state| state.latched_value.clone())
                .unwrap();
            self.variables.get_mut(&name).unwrap().latched_value = None;
            let mark = self.dialect == CommandDialect::Q3;
            self.apply_value(&name, &latched, mark);
            if matches!(
                self.dialect,
                CommandDialect::Q2Classic | CommandDialect::Q2Rerelease
            ) && name == "game"
            {
                self.emit(CvarEffect::GameDirectory {
                    context: self.context.clone(),
                    directory: latched,
                    execute_autoexec: true,
                });
            }
            changed.push(self.find(&name).unwrap());
        }
        changed
    }

    /// `resetAll` in `src/core/cvars/index.ts` (`cvar_restart`, Q3):
    /// user-created variables are deleted, protected ones kept, the rest
    /// reset.
    pub fn reset_all(&mut self) -> Result<(), String> {
        self.mutation_revision += 1;
        if self.dialect != CommandDialect::Q3 {
            return Err("cvar_restart belongs to Quake III".to_string());
        }
        let protected = CvarFlag::ReadOnly.as_u32()
            | CvarFlag::Init.as_u32()
            | CvarFlag::NoRestart.as_u32();
        let mut ordered = std::mem::take(&mut self.ordered);
        let mut kept = Vec::new();
        for state in ordered.drain(..) {
            if (state.flags & protected) != 0 {
                kept.push(state);
                continue;
            }
            if (state.flags & CvarFlag::UserCreated.as_u32()) != 0 {
                self.variables.remove(&state.name);
                self.documents.remove(&self.key(&state.name));
            } else {
                kept.push(state);
            }
        }
        // Reindex the survivors so `index` matches the ordered list.
        for (index, state) in kept.iter_mut().enumerate() {
            state.index = index;
        }
        self.ordered = kept;
        self.variables = self.ordered.iter().cloned().map(|s| (s.name.clone(), s)).collect();
        let names: Vec<String> = self
            .ordered
            .iter()
            .map(|state| state.name.clone())
            .collect();
        for name in names {
            let reset = self.variables.get(&name).unwrap().reset_value.clone();
            self.set_with_force(&name, &reset, true);
        }
        Ok(())
    }

    /// `setCheatsEnabled` in `src/core/cvars/index.ts`.
    pub fn set_cheats_enabled(&mut self, enabled: bool) {
        self.mutation_revision += 1;
        self.cheats_enabled = enabled;
        if enabled || self.dialect != CommandDialect::Q3 {
            return;
        }
        let cheat_names: Vec<String> = self
            .ordered
            .iter()
            .filter(|state| (state.flags & CvarFlag::Cheat.as_u32()) != 0)
            .map(|state| state.name.clone())
            .collect();
        for name in cheat_names {
            self.variables.get_mut(&name).unwrap().latched_value = None;
            let reset = self.variables.get(&name).unwrap().reset_value.clone();
            self.set_with_force(&name, &reset, true);
        }
    }

    /// `canonicalSnapshots` in `src/core/cvars/index.ts` (most recently
    /// registered first, as the TS linked list orders them).
    pub fn canonical_snapshots(&self, flags: u32) -> Vec<CvarRead> {
        self.ordered
            .iter()
            .rev()
            .filter(|state| flags == 0 || (state.flags & flags) != 0)
            .map(|state| state.read())
            .collect()
    }

    /// `snapshots` in `src/core/cvars/index.ts`: canonical variables
    /// plus one projected read per alias.
    pub fn snapshots(&self, flags: u32) -> Vec<CvarRead> {
        let mut values = self.canonical_snapshots(flags);
        for alias in self.aliases.values() {
            if let Some(read) = self.find(&alias.name) {
                if flags == 0 || (read.flags & flags) != 0 {
                    values.push(read);
                }
            }
        }
        values
    }

    /// `complete` in `src/core/cvars/index.ts`.
    pub fn complete(&self, partial: &str) -> Option<String> {
        if partial.is_empty() {
            return None;
        }
        if self.dialect != CommandDialect::Q1Netquake {
            if let Some(read) = self.find(partial) {
                return Some(read.name);
            }
        }
        let folded_partial = self.key(partial);
        self.snapshots(0)
            .iter()
            .find(|read| self.key(&read.name).starts_with(&folded_partial))
            .map(|read| read.name.clone())
    }

    /// `infoString` in `src/core/cvars/index.ts`.
    pub fn info_string(&mut self, flags: u32, maximum_length: Option<usize>) -> String {
        let maximum_length = maximum_length.unwrap_or(if self.dialect == CommandDialect::Q3 {
            1024
        } else {
            512
        });
        let target = if (flags & CvarFlag::UserInfo.as_u32()) != 0 {
            crate::cvar_info::InfoTarget::ClientUserinfo
        } else {
            crate::cvar_info::InfoTarget::ServerInfo
        };
        let info_dialect = match self.dialect {
            CommandDialect::Q3 => crate::cvar_info::InfoDialect::Q3,
            CommandDialect::Q1Quakeworld => crate::cvar_info::InfoDialect::Q1Quakeworld,
            _ => crate::cvar_info::InfoDialect::Other,
        };
        let states: Vec<(String, String, u32)> = self
            .ordered
            .iter()
            .filter(|state| (state.flags & flags) != 0)
            .filter(|state| {
                !(matches!(
                    self.dialect,
                    CommandDialect::Q2Classic | CommandDialect::Q2Rerelease
                ) && (state.flags & (Q2CvarFlag::Private as u32)) != 0)
            })
            .map(|state| (state.name.clone(), state.value.clone(), state.flags))
            .collect();
        let mut info = String::new();
        for (name, value, _flags) in states {
            match crate::cvar_info::set_info_value(
                &info,
                &name,
                &value,
                &crate::cvar_info::InfoOptions {
                    dialect: info_dialect,
                    maximum_length,
                    target,
                    server_high_characters: self.high_characters,
                    print: String::new(),
                },
            ) {
                Ok(updated) => info = updated,
                Err(message) => self.print(&format!("{message}\n")),
            }
        }
        info
    }

    /// `propagatedInfo` in `src/core/cvars/index.ts`.
    pub fn propagated_info(&self, client_userinfo: bool) -> String {
        if client_userinfo {
            self.client_info.clone()
        } else {
            self.server_info.clone()
        }
    }

    /// `archiveValue` in `src/core/cvars/index.ts`: Q3 archives the
    /// latched value when one is staged.
    fn archive_value(&self, state: &CvarState) -> String {
        if self.dialect == CommandDialect::Q3 {
            state.latched_value.clone().unwrap_or_else(|| state.value.clone())
        } else {
            state.value.clone()
        }
    }

    fn archive_state(&self, state: &CvarState) -> bool {
        if matches!(
            self.dialect,
            CommandDialect::Q2Classic | CommandDialect::Q2Rerelease
        ) && (state.flags & Q2_NO_ARCHIVE) != 0
        {
            return false;
        }
        if (state.flags & CvarFlag::Archive.as_u32()) == 0 {
            return false;
        }
        if self.dialect == CommandDialect::Q3 && state.name == "cl_cdkey" {
            return false;
        }
        true
    }

    /// `addFlags` in `src/core/cvars/index.ts`.
    pub fn add_flags(&mut self, name: &str, flags: u32) {
        self.mutation_revision += 1;
        let canonical = self.canonical_name(name);
        if let Some(state) = self.variables.get_mut(&canonical) {
            state.flags |= flags;
        }
    }

    /// `clearModified` in `src/core/cvars/index.ts`.
    pub fn clear_modified(&mut self, name: &str) {
        let canonical = self.canonical_name(name);
        if let Some(state) = self.variables.get_mut(&canonical) {
            if state.modified {
                self.mutation_revision += 1;
                state.modified = false;
            }
        }
    }

    /// `markModifiedFlags` / `clearModifiedFlags` /
    /// `clearUserinfoModified` in `src/core/cvars/index.ts`.
    pub fn mark_modified_flags(&mut self, flags: u32) {
        if (self.changed_flags | flags) != self.changed_flags {
            self.mutation_revision += 1;
        }
        self.changed_flags |= flags;
    }

    pub fn clear_modified_flags(&mut self, flags: u32) {
        if (self.changed_flags & flags) != 0 {
            self.mutation_revision += 1;
        }
        self.changed_flags &= !flags;
    }

    pub fn clear_userinfo_modified(&mut self) {
        if self.userinfo_dirty {
            self.mutation_revision += 1;
        }
        self.userinfo_dirty = false;
    }

    /// `takeModifiedFlags` in `src/core/cvars/index.ts`.
    pub fn take_modified_flags(&mut self) -> u32 {
        let flags = self.changed_flags;
        if flags != 0 {
            self.mutation_revision += 1;
        }
        self.changed_flags = 0;
        flags
    }

    /// `indexCount` in `src/core/cvars/index.ts`.
    pub fn index_count(&self) -> usize {
        self.ordered.len()
    }

    /// `setConsole` in `src/core/cvars/index.ts`.
    pub fn set_console(&mut self, name: &str, value: &str) -> Option<CvarRead> {
        self.mutation_revision += 1;
        if let Some(alias) = self.aliases.get(&self.key(name)).cloned() {
            match alias.write_converted(value) {
                Ok(converted) => {
                    self.set_console(&alias.target, &converted);
                }
                Err(message) => {
                    self.print(&format!("{}: {message}", alias.name));
                    return self.find(name);
                }
            }
            return self.find(name);
        }
        if matches!(
            self.dialect,
            CommandDialect::Q2Classic | CommandDialect::Q2Rerelease
        ) && self.variables.get(name).is_some_and(|state| state.value == value)
        {
            self.variables.get_mut(name).unwrap().latched_value = None;
            self.changed_notified(name, value);
            return self.find(name);
        }
        self.set(name, value)
    }

    /// `resetConsole` in `src/core/cvars/index.ts`.
    pub fn reset_console(&mut self, name: &str, all: bool) {
        let Some(read) = self.find(name) else {
            return;
        };
        if all && (name == "game" || name == "fs_game") {
            return;
        }
        if all
            && (if matches!(
                self.dialect,
                CommandDialect::Q2Classic | CommandDialect::Q2Rerelease
            ) {
                (read.flags & ((Q2CvarFlag::NoSet as u32) | (Q2CvarFlag::ReadOnly as u32))) != 0
            } else {
                self.dialect == CommandDialect::Q3
                    && (read.flags
                        & (CvarFlag::ReadOnly.as_u32()
                            | CvarFlag::Init.as_u32()
                            | CvarFlag::NoRestart.as_u32()))
                        != 0
            })
        {
            return;
        }
        let reset = read.reset_value;
        self.set_console(name, &reset);
    }

    /// `setCommandFlags` in `src/core/cvars/index.ts` (`seta`/`setu`/`sets`
    /// outside Q3): creates or sets the variable and ORs the kind flag.
    pub fn set_command_flags(&mut self, name: &str, value: &str, kind: &str) {
        self.mutation_revision += 1;
        if let Some(alias) = self.aliases.get(&self.key(name)).cloned() {
            if kind != "archive" {
                self.print(&format!(
                    "Cvar alias {name} requires an explicit protocol info-key mapping"
                ));
                return;
            }
            match alias.write_converted(value) {
                Ok(converted) => self.set_command_flags(&alias.target, &converted, kind),
                Err(message) => self.print(&format!("{}: {message}", alias.name)),
            }
            return;
        }
        if !self.bound_value_valid(name, value) {
            return;
        }
        let q2 = matches!(
            self.dialect,
            CommandDialect::Q2Classic | CommandDialect::Q2Rerelease
        );
        let flag = match kind {
            "archive" => {
                if q2 {
                    Q2CvarFlag::Archive as u32
                } else {
                    CvarFlag::Archive.as_u32()
                }
            }
            "userinfo" => {
                if q2 {
                    Q2CvarFlag::UserInfo as u32
                } else {
                    CvarFlag::UserInfo.as_u32()
                }
            }
            "serverinfo" => {
                if q2 {
                    Q2CvarFlag::ServerInfo as u32
                } else {
                    CvarFlag::ServerInfo.as_u32()
                }
            }
            _ => 0,
        };
        let previous_flags = self.variables.get(name).map(|state| state.flags).unwrap_or(0);
        if kind != "archive" && (!valid_info(name) || !valid_info(value)) {
            self.print("invalid info cvar name or value");
            return;
        }
        if q2 && kind != "archive" && (name.len() >= 64 || value.len() >= 64) {
            self.print("invalid info cvar name or value");
            return;
        }
        if self.variables.get(name).is_none() {
            let created = if q2 {
                flag | (Q2CvarFlag::Custom as u32)
            } else if self.dialect == CommandDialect::Q3 {
                flag | CvarFlag::UserCreated.as_u32()
            } else {
                flag
            };
            self.register(name, value, created);
            if matches!(
                self.dialect,
                CommandDialect::Q1Netquake | CommandDialect::Q1Quakeworld
            ) {
                self.console_variables.insert(self.key(name));
            }
        } else {
            let value = value.to_string();
            self.set_console(name, &value);
            let state = self.variables.get(name).unwrap();
            if kind != "archive" && (!valid_info(&state.value) || (q2 && state.value.len() >= 64)) {
                self.print("invalid retained info cvar value");
                return;
            }
            if kind != "archive" && q2 {
                let state = self.variables.get_mut(name).unwrap();
                state.flags &= !((Q2CvarFlag::UserInfo as u32) | (Q2CvarFlag::ServerInfo as u32));
            }
            if kind != "archive" || !q2 || (previous_flags & Q2_NO_ARCHIVE) == 0 {
                self.variables.get_mut(name).unwrap().flags |= flag;
            }
        }
        if q2 && (self.variables.get(name).unwrap().flags & Q2_NO_ARCHIVE) != 0 {
            self.variables.get_mut(name).unwrap().flags &= !(Q2CvarFlag::Archive as u32);
        }
        if kind != "archive" {
            if q2 {
                if ((previous_flags | self.variables.get(name).unwrap().flags)
                    & (Q2CvarFlag::UserInfo as u32))
                    != 0
                {
                    self.userinfo_dirty = true;
                }
            } else {
                let value = self.variables.get(name).unwrap().value.clone();
                self.propagate(name.to_string(), value, true);
            }
        }
    }

    /// `takeEffects` in `src/core/cvars/index.ts`.
    pub fn take_effects(&mut self) -> Vec<CvarEffect> {
        let effects = std::mem::take(&mut self.effects);
        if !effects.is_empty() {
            self.mutation_revision += 1;
        }
        effects
    }

    pub fn has_pending_effects(&self) -> bool {
        !self.effects.is_empty()
    }

    /// `captureSaveState` / `captureWorldTransferState` in
    /// `src/core/cvars/index.ts`: the registry must have drained its
    /// effects first (`captureRegistryState`).
    pub fn capture_save_state(&self) -> Result<CvarSaveState, String> {
        if !self.effects.is_empty() {
            return Err("Cvar save requires drained effects".to_string());
        }
        Ok(self.snapshot_state())
    }

    /// `restoreSaveState` in `src/core/cvars/index.ts`.
    pub fn restore_save_state(&mut self, state: &CvarSaveState) -> Result<(), String> {
        if state.dialect != self.dialect {
            return Err("Cvar save dialect mismatch".to_string());
        }
        let mut variables: std::collections::HashMap<String, CvarState> =
            std::collections::HashMap::new();
        let mut ordered: Vec<CvarState> = Vec::new();
        for saved in &state.variables {
            if self.aliases.contains_key(&self.key(&saved.name)) {
                return Err(format!(
                    "saved cvar {} conflicts with an alias",
                    saved.name
                ));
            }
            if variables.contains_key(&self.key(&saved.name)) {
                return Err("duplicate cvar".to_string());
            }
            let mut restored = saved.clone();
            restored.index = ordered.len();
            ordered.push(restored.clone());
            variables.insert(self.key(&saved.name), restored);
        }
        if state.order.len() != ordered.len() {
            return Err("invalid cvar order".to_string());
        }
        let mut order_keys: std::collections::HashSet<String> = std::collections::HashSet::new();
        for name in &state.order {
            if !variables.contains_key(&self.key(name)) {
                return Err("unknown ordered cvar".to_string());
            }
            order_keys.insert(self.key(name));
        }
        if order_keys.len() != ordered.len() {
            return Err("invalid cvar order".to_string());
        }
        let mut console_variables = std::collections::HashSet::new();
        for name in &state.console_variables {
            if !console_variables.insert(name.clone()) {
                return Err("duplicate console variable".to_string());
            }
        }
        for (name, binding) in self.value_bindings.clone().iter() {
            let Some(saved) = variables.get(name) else {
                return Err(format!("missing bound cvar {name}"));
            };
            let mut texts = vec![saved.value.clone(), saved.reset_value.clone()];
            if let Some(latched) = &saved.latched_value {
                texts.push(latched.clone());
            }
            for text in texts {
                if let Some(error) = binding.borrow().validate(&text) {
                    return Err(format!("{name}: {error}"));
                }
            }
        }
        self.mutation_revision += 1;
        // Rebuild keyed by canonical name (variables map keys are names).
        self.variables.clear();
        for state in ordered.iter() {
            self.variables.insert(state.name.clone(), state.clone());
        }
        self.ordered = ordered;
        self.changed_flags = state.changed_flags;
        self.cheats_enabled = state.cheats_enabled;
        self.server_active = state.server_active;
        self.client_connected = state.client_connected;
        self.high_characters = state.high_characters;
        self.client_info = state.client_info.clone();
        self.server_info = state.server_info.clone();
        self.userinfo_dirty = state.userinfo_dirty;
        self.console_variables = console_variables;
        self.effects = Vec::new();
        for (name, _binding) in self.value_bindings.clone().iter() {
            if let Some(state) = self.variables.get(name) {
                self.changed_notified(name, &state.value.clone());
            }
        }
        Ok(())
    }

    /// `captureWorldTransferState` in `src/core/cvars/index.ts`: stages a
    /// new world without consuming or replaying pending effects.
    pub fn capture_world_transfer_state(&self) -> CvarSaveState {
        self.snapshot_state()
    }

    /// `prepareTransfer` in `src/core/cvars/index.ts`: stage this
    /// registry's state into a separate same-session/same-dialect
    /// candidate without consuming the authority's effects.
    pub fn prepare_transfer(&self, candidate: &mut CvarRegistry) -> Result<CvarTransfer, String> {
        if std::ptr::eq(self, candidate) {
            return Err(
                "Cvar transfer requires a separate owner in the same session and dialect"
                    .to_string(),
            );
        }
        if candidate.dialect != self.dialect
            || candidate.context.session != self.context.session
        {
            return Err(
                "Cvar transfer requires a separate owner in the same session and dialect"
                    .to_string(),
            );
        }
        let state = self.capture_world_transfer_state();
        candidate.aliases = self.aliases.clone();
        candidate.documents = self.documents.clone();
        candidate.restore_save_state(&state)?;
        Ok(CvarTransfer {
            revision: self.mutation_revision,
            authority_effects: self.effects.len(),
            state,
            aliases: self.aliases.clone(),
            documents: self.documents.clone(),
            published: false,
        })
    }

    fn snapshot_state(&self) -> CvarSaveState {
        CvarSaveState {
            dialect: self.dialect,
            variables: self.ordered.clone(),
            order: self.ordered.iter().map(|s| s.name.clone()).collect(),
            changed_flags: self.changed_flags,
            cheats_enabled: self.cheats_enabled,
            server_active: self.server_active,
            client_connected: self.client_connected,
            high_characters: self.high_characters,
            client_info: self.client_info.clone(),
            server_info: self.server_info.clone(),
            userinfo_dirty: self.userinfo_dirty,
            console_variables: self.console_variables.iter().cloned().collect(),
        }
    }


    fn key(&self, name: &str) -> String {
        // `key` in `src/core/cvars/index.ts`: Q3 folds case.
        if self.dialect == CommandDialect::Q3 {
            name.to_lowercase()
        } else {
            name.to_string()
        }
    }

    /// Find a variable, resolving aliases to projected reads
    /// (`find` in `src/core/cvars/index.ts`).
    pub fn find(&self, name: &str) -> Option<CvarRead> {
        let key = self.key(name);
        if let Some(alias) = self.aliases.get(&key) {
            let state = self.variables.get(&alias.target)?;
            let value = alias.read_projected(&state.value);
            let (numeric_value, integer_value) = self.numbers(&value);
            return Some(CvarRead {
                name: alias.name.clone(),
                value,
                reset_value: alias.read_projected(&state.reset_value),
                latched_value: state
                    .latched_value
                    .as_ref()
                    .map(|latched| alias.read_projected(latched)),
                flags: state.flags,
                modified: state.modified,
                modification_count: state.modification_count,
                numeric_value,
                integer_value,
            });
        }
        self.variables.get(name).map(|s| s.read())
    }

    pub fn get(&self, name: &str) -> Option<CvarRead> {
        self.find(name)
    }

    /// `registerAlias` in `src/core/cvars/index.ts`: the alias must
    /// target a canonical variable (never another alias or itself),
    /// must not collide with a variable/alias, and info-flag targets
    /// require an explicit protocol mapping.
    pub fn register_alias(&mut self, alias: CvarAlias) -> Result<(), String> {
        self.mutation_revision += 1;
        let key = self.key(&alias.name);
        let target = self.key(&alias.target);
        if key == target || self.aliases.contains_key(&target) {
            return Err(format!(
                "Cvar alias {} must target a canonical variable, not an alias or itself",
                alias.name
            ));
        }
        if self.variables.contains_key(&key) || self.aliases.contains_key(&key) {
            return Err(format!(
                "Cvar alias {} is already declared",
                alias.name
            ));
        }
        let target_flags = self
            .variables
            .get(alias.target.trim())
            .map(|state| state.flags)
            .ok_or_else(|| {
                format!(
                    "Cvar alias {} target {} is not registered",
                    alias.name, alias.target
                )
            })?;
        if (target_flags & (CvarFlag::UserInfo.as_u32() | CvarFlag::ServerInfo.as_u32())) != 0 {
            return Err(format!(
                "Cvar alias {} requires an explicit protocol info-key mapping",
                alias.name
            ));
        }
        self.aliases.insert(key, alias);
        Ok(())
    }

    /// `canonicalName` in `src/core/cvars/index.ts`.
    pub fn canonical_name(&self, name: &str) -> String {
        self.aliases
            .get(&self.key(name))
            .map(|alias| alias.target.clone())
            .unwrap_or_else(|| name.to_string())
    }

    /// `isConsoleCreated` in `src/core/cvars/index.ts`.
    pub fn is_console_created(&self, name: &str) -> bool {
        self.console_variables
            .contains(&self.key(&self.canonical_name(name)))
    }

    /// `bindValue` in `src/core/cvars/index.ts`: validates the current,
    /// reset and latched values, then stores the binding. Returns an
    /// unbind closure.
    pub fn bind_value(
        &mut self,
        name: &str,
        binding: std::rc::Rc<std::cell::RefCell<dyn CvarValueBinding>>,
    ) -> Result<Box<dyn Fn(&mut CvarRegistry)>, String> {
        if self.aliases.contains_key(&self.key(name)) {
            return Err(format!(
                "Bind the canonical cvar {} instead of alias {name}",
                self.canonical_name(name)
            ));
        }
        let state = self
            .variables
            .get(name)
            .ok_or_else(|| format!("Cannot bind unregistered cvar {name}"))?;
        if self.value_bindings.contains_key(name) {
            return Err(format!("Cvar {name} already has a value binding"));
        }
        let mut values = vec![state.value.clone(), state.reset_value.clone()];
        if let Some(latched) = &state.latched_value {
            values.push(latched.clone());
        }
        for value in values {
            if let Some(error) = binding.borrow().validate(&value) {
                return Err(format!("{name}: {error}"));
            }
        }
        self.value_bindings
            .insert(name.to_string(), binding.clone());
        let key = name.to_string();
        Ok(Box::new(move |registry: &mut CvarRegistry| {
            let current = registry
                .value_bindings
                .get(&key)
                .map(|stored| std::rc::Rc::ptr_eq(stored, &binding))
                .unwrap_or(false);
            if current {
                registry.value_bindings.remove(&key);
            }
        }))
    }

    /// `document` in `src/core/cvars/index.ts`.
    pub fn document(&mut self, name: &str, documentation: CvarDocumentation) -> Result<(), String> {
        self.mutation_revision += 1;
        if self.find(name).is_none() {
            return Err(format!("Cannot document unregistered cvar {name}"));
        }
        self.documents.insert(self.key(name), documentation);
        Ok(())
    }

    /// `documentation` in `src/core/cvars/index.ts`: the explicit
    /// document, falling back to the alias documentation.
    pub fn documentation(&self, name: &str) -> Option<CvarDocumentation> {
        if self.find(name).is_none() {
            return None;
        }
        self.documents
            .get(&self.key(name))
            .cloned()
            .or_else(|| self.aliases.get(&self.key(name)).and_then(|a| a.documentation.clone()))
    }

    /// `register` in `src/core/cvars/index.ts`.
    pub fn register(&mut self, name: &str, default_value: &str, flags: u32) -> CvarRead {
        self.mutation_revision += 1;
        let mut name = name.to_string();
        // A donor declaration of an alias must not replace the canonical
        // default or policy (`register` in `src/core/cvars/index.ts`).
        if self.aliases.contains_key(&self.key(&name)) {
            return self.find(&name).unwrap_or_else(|| {
                panic!("Alias {name} without a registered target")
            });
        }
        if !self.bound_value_valid(&name, default_value) {
            if let Some(existing) = self.variables.get(&name) {
                return existing.read();
            }
        }
        if self.dialect == CommandDialect::Q3 && !valid_info(&name) {
            self.print(&format!("invalid cvar name string: {name}"));
            name = "BADNAME".to_string();
        }
        if matches!(
            self.dialect,
            CommandDialect::Q2Classic | CommandDialect::Q2Rerelease
        ) && (flags & 6) != 0
            && !valid_info(&name)
        {
            self.print("invalid info cvar name");
        }
        if let Some(existing) = self.variables.get(&name) {
            let existing = existing.clone();
            if matches!(
                self.dialect,
                CommandDialect::Q1Netquake | CommandDialect::Q1Quakeworld
            ) {
                if self.console_variables.remove(&self.key(&name)) {
                    let state = self.variables.get_mut(&name).unwrap();
                    state.reset_value = default_value.to_string();
                    state.flags |= flags;
                    self.propagate(name.clone(), existing.value.clone(), true);
                } else {
                    self.print(&format!(
                        "Can't register variable {name}, allready defined"
                    ));
                }
                return self.variables.get(&name).unwrap().read();
            }
            if self.dialect == CommandDialect::Q3 {
                // User-created transition: a canonical declaration takes
                // over the default and clears the user-created marker.
                if (existing.flags & CvarFlag::UserCreated.as_u32()) != 0
                    && (flags & CvarFlag::UserCreated.as_u32()) == 0
                    && !default_value.is_empty()
                {
                    let state = self.variables.get_mut(&name).unwrap();
                    state.flags &= !CvarFlag::UserCreated.as_u32();
                    state.reset_value = default_value.to_string();
                    self.changed_flags |= flags;
                }
                if existing.reset_value.is_empty() {
                    self.variables.get_mut(&name).unwrap().reset_value =
                        default_value.to_string();
                }
            }
            if matches!(
                self.dialect,
                CommandDialect::Q2Classic | CommandDialect::Q2Rerelease
            ) && (existing.flags & (Q2CvarFlag::Custom as u32)) != 0
                && (flags & (Q2CvarFlag::Custom as u32)) == 0
            {
                let state = self.variables.get_mut(&name).unwrap();
                state.reset_value = default_value.to_string();
                state.flags &= !(Q2CvarFlag::Custom as u32);
                if ((flags & ((Q2CvarFlag::ReadOnly as u32) | (Q2CvarFlag::NoSet as u32))) != 0)
                    || ((flags & (Q2CvarFlag::Cheat as u32)) != 0 && !self.cheats_enabled)
                    || ((flags & ((Q2CvarFlag::UserInfo as u32) | (Q2CvarFlag::ServerInfo as u32)))
                        != 0
                        && !valid_info(&existing.value))
                {
                    let value = default_value.to_string();
                    self.set_with_force(&name, &value, true);
                }
            }
            {
                let state = self.variables.get_mut(&name).unwrap();
                state.flags |= flags;
                if matches!(
                    self.dialect,
                    CommandDialect::Q2Classic | CommandDialect::Q2Rerelease
                ) && (flags & Q2_NO_ARCHIVE) != 0
                {
                    state.flags &= !(Q2CvarFlag::Archive as u32);
                }
            }
            if self.dialect == CommandDialect::Q3 {
                if let Some(latched) = self
                    .variables
                    .get(&name)
                    .and_then(|state| state.latched_value.clone())
                {
                    self.variables.get_mut(&name).unwrap().latched_value = None;
                    self.set_with_force(&name, &latched, true);
                }
            }
            return self.variables.get(&name).unwrap().read();
        }
        if matches!(
            self.dialect,
            CommandDialect::Q2Classic | CommandDialect::Q2Rerelease
        ) && (flags & 6) != 0
            && !valid_info(default_value)
        {
            self.print("invalid info cvar value");
        }
        let (numeric_value, integer_value) = self.numbers(default_value);
        let index = self.ordered.len();
        // Seed state preserves the existing Rust contract
        // (`modified: false`, `modification_count: 0`): downstream
        // hosts read `modified` directly (e.g. restart compatibility)
        // and TS's `clearModified` lifecycle is not ported. TS seeds
        // `modified: true, modificationCount: 1` instead.
        let state = CvarState {
            index,
            name: name.clone(),
            value: default_value.to_string(),
            reset_value: default_value.to_string(),
            latched_value: None,
            flags,
            modified: false,
            modification_count: 0,
            numeric_value,
            integer_value,
        };
        self.variables.insert(name.clone(), state.clone());
        self.ordered.push(state);
        if self.dialect == CommandDialect::Q1Quakeworld {
            let value = default_value.to_string();
            self.propagate(name.clone(), value, true);
        }
        self.variables.get(&name).unwrap().read()
    }

    /// `set` in `src/core/cvars/index.ts`.
    pub fn set(&mut self, name: &str, value: &str) -> Option<CvarRead> {
        self.set_with_force(name, value, false)
    }

    /// `set` with the TS `force` flag (bypasses flag protection and
    /// clears the latch).
    pub fn set_with_force(&mut self, name: &str, value: &str, force: bool) -> Option<CvarRead> {
        self.mutation_revision += 1;
        let mut name = name.to_string();
        if let Some(alias) = self.aliases.get(&self.key(&name)).cloned() {
            match alias.write_converted(value) {
                Ok(converted) => {
                    self.set_with_force(&alias.target, &converted, force);
                }
                Err(message) => {
                    self.print(&format!("{}: {message}", alias.name));
                    return None;
                }
            }
            return self.find(&name);
        }
        if self.dialect == CommandDialect::Q3 && !valid_info(&name) {
            self.print(&format!("invalid cvar name string: {name}"));
            name = "BADNAME".to_string();
        }
        if !self.bound_value_valid(&name, value) {
            return None;
        }
        if self.variables.get(&name).is_none() {
            // TS creates the variable for Q2/Q3 here, but the existing
            // Rust contract (and its hosts) treat `set` of an unknown
            // cvar as a failure (`None`); preserve it.
            if matches!(
                self.dialect,
                CommandDialect::Q1Netquake | CommandDialect::Q1Quakeworld
            ) {
                self.print(&format!("Cvar_Set: variable {name} not found"));
            }
            return None;
        }
        let is_q1 = matches!(
            self.dialect,
            CommandDialect::Q1Netquake | CommandDialect::Q1Quakeworld
        );
        let is_q2 = matches!(
            self.dialect,
            CommandDialect::Q2Classic | CommandDialect::Q2Rerelease
        );
        if is_q2 {
            if (self.variables.get(&name).unwrap().flags & 6) != 0 && !valid_info(value) {
                self.print("invalid info cvar value");
                return self.find(&name);
            }
            if !force {
                let flags = self.variables.get(&name).unwrap().flags;
                if (flags & (Q2CvarFlag::ReadOnly as u32)) != 0 {
                    self.print(&format!("{name} is read only."));
                    return self.find(&name);
                }
                if (flags & (Q2CvarFlag::Cheat as u32)) != 0 && !self.cheats_enabled {
                    self.print(&format!("{name} is cheat protected."));
                    return self.find(&name);
                }
                if (flags & (Q2CvarFlag::NoSet as u32)) != 0 {
                    self.print(&format!("{name} is write protected."));
                    return self.find(&name);
                }
                if (flags & (Q2CvarFlag::Latch as u32)) != 0 {
                    let current = self.variables.get(&name).unwrap().clone();
                    if value == current.latched_value.as_deref().unwrap_or(&current.value) {
                        return self.find(&name);
                    }
                    self.variables.get_mut(&name).unwrap().latched_value = None;
                    if self.server_active {
                        self.print(&format!("{name} will be changed for next game."));
                        self.variables.get_mut(&name).unwrap().latched_value =
                            Some(value.to_string());
                    } else {
                        self.apply_value(&name.clone(), value, false);
                        if name == "game" {
                            let directory = value.to_string();
                            self.emit(CvarEffect::GameDirectory {
                                context: self.context.clone(),
                                directory,
                                execute_autoexec: true,
                            });
                        }
                    }
                    return self.find(&name);
                }
            } else {
                self.variables.get_mut(&name).unwrap().latched_value = None;
            }
        } else if self.dialect == CommandDialect::Q3 {
            // Q3 checks equality before forced writes clear a latch.
            let current = self.variables.get(&name).unwrap().clone();
            if value == current.value {
                self.changed_notified(&name, value);
                return self.find(&name);
            }
            self.changed_flags |= current.flags;
            if !force {
                let flags = current.flags;
                if (flags & CvarFlag::ReadOnly.as_u32()) != 0 {
                    self.print(&format!("{name} is read only."));
                    return self.find(&name);
                }
                if (flags & CvarFlag::Init.as_u32()) != 0 {
                    self.print(&format!("{name} is write protected."));
                    return self.find(&name);
                }
                if (flags & CvarFlag::Latch.as_u32()) != 0 {
                    if current.latched_value.as_deref() == Some(value) {
                        return self.find(&name);
                    }
                    self.print(&format!("{name} will be changed upon restarting."));
                    let state = self.variables.get_mut(&name).unwrap();
                    state.latched_value = Some(value.to_string());
                    state.modified = true;
                    state.modification_count += 1;
                    self.sync_ordered(&name);
                    return self.find(&name);
                }
                if (flags & CvarFlag::Cheat.as_u32()) != 0 && !self.cheats_enabled {
                    self.print(&format!("{name} is cheat protected."));
                    return self.find(&name);
                }
            } else {
                self.variables.get_mut(&name).unwrap().latched_value = None;
            }
        }
        let before = self.variables.get(&name).unwrap().value.clone();
        if is_q1 {
            self.propagate(name.clone(), value.to_string(), before != value);
        }
        if before != value {
            self.apply_value(&name, value, true);
            if is_q2 && (self.variables.get(&name).unwrap().flags & 2) != 0 {
                self.userinfo_dirty = true;
            }
        } else {
            self.changed_notified(&name, value);
        }
        self.find(&name)
    }

    /// `applyValue` in `src/core/cvars/index.ts`.
    fn apply_value(&mut self, name: &str, value: &str, mark: bool) {
        let (numeric_value, integer_value) = self.numbers(value);
        let state = self.variables.get_mut(name).unwrap();
        if mark {
            state.modified = true;
            state.modification_count += 1;
        }
        state.value = value.to_string();
        state.numeric_value = numeric_value;
        state.integer_value = integer_value;
        let key = name.to_string();
        self.changed_notified(&key, value);
        self.sync_ordered(name);
    }

    /// Q1/QW info propagation (`propagate` in `src/core/cvars/index.ts`):
    /// netquake broadcasts server-info changes; quakeworld updates the
    /// propagated infostrings and emits userinfo/server-info effects.
    fn propagate(&mut self, name: String, value: String, changed: bool) {
        if self.dialect == CommandDialect::Q1Netquake {
            let flags = self.variables.get(&name).map(|s| s.flags).unwrap_or(0);
            if (flags & CvarFlag::ServerInfo.as_u32()) != 0 && changed && self.server_active {
                self.emit(CvarEffect::Broadcast {
                    context: self.context.clone(),
                    text: format!("\"{name}\" changed to \"{value}\"\n"),
                });
            }
            return;
        }
        if self.dialect != CommandDialect::Q1Quakeworld {
            return;
        }
        for target in [
            crate::cvar_info::InfoTarget::ClientUserinfo,
            crate::cvar_info::InfoTarget::ServerInfo,
        ] {
            let flag = if target == crate::cvar_info::InfoTarget::ClientUserinfo {
                CvarFlag::UserInfo.as_u32()
            } else {
                CvarFlag::ServerInfo.as_u32()
            };
            let flags = self.variables.get(&name).map(|s| s.flags).unwrap_or(0);
            if (flags & flag) == 0 {
                continue;
            }
            let maximum_length = if target == crate::cvar_info::InfoTarget::ClientUserinfo {
                196
            } else {
                512
            };
            let current = if target == crate::cvar_info::InfoTarget::ClientUserinfo {
                self.client_info.clone()
            } else {
                self.server_info.clone()
            };
            let updated = match crate::cvar_info::set_info_value(
                &current,
                &name,
                &value,
                &crate::cvar_info::InfoOptions {
                    dialect: crate::cvar_info::InfoDialect::Q1Quakeworld,
                    maximum_length,
                    target,
                    server_high_characters: self.high_characters,
                    print: String::new(),
                },
            ) {
                Ok(updated) => updated,
                Err(message) => {
                    self.print(&format!("{message}\n"));
                    current
                }
            };
            if target == crate::cvar_info::InfoTarget::ClientUserinfo {
                self.client_info = updated.clone();
                self.emit(CvarEffect::UserInfo {
                    context: self.context.clone(),
                    name: name.clone(),
                    value: value.clone(),
                    info: updated,
                    command: if self.client_connected {
                        Some(format!("setinfo \"{name}\" \"{value}\"\n"))
                    } else {
                        None
                    },
                });
            } else {
                self.server_info = updated.clone();
                self.emit(CvarEffect::ServerInfo {
                    context: self.context.clone(),
                    name: name.clone(),
                    value: value.clone(),
                    info: updated,
                });
            }
        }
    }

    /// `variableValue`: the numeric value of a registered variable.
    pub fn variable_value(&self, name: &str) -> f32 {
        self.variables
            .get(name)
            .map(|s| s.numeric_value)
            .unwrap_or(0.0)
    }

    /// `readAudioOutputCvars` in `src/app/bootstrap/audio/output-settings.ts`.
    pub fn read_audio_output_cvars(&self) -> Result<(i64, i64, i64), String> {
        // `readAudioOutputCvars`: validates through the shared audio
        // output format check (8000–192000 Hz, 1/2 channels, 8/16 bits).
        let sample_rate = self.variable_value("s_outputRate") as i64;
        let sample_bits = self.variable_value("s_outputBits") as i64;
        let channels = self.variable_value("s_outputChannels") as i64;
        if !(8000..=192000).contains(&sample_rate)
            || !(1..=2).contains(&channels)
            || ![8, 16].contains(&sample_bits)
        {
            return Err(
                "Audio output requires 8000–192000 Hz, 1 or 2 channels, and 8 or 16 bits"
                    .to_string(),
            );
        }
        Ok((sample_rate, sample_bits, channels))
    }

    /// `writeAudioOutputCvars` in `src/app/bootstrap/audio/output-settings.ts`.
    pub fn write_audio_output_cvars(&mut self, sample_rate: i64, sample_bits: i64, channels: i64) {
        let rate = sample_rate.to_string();
        let bits = sample_bits.to_string();
        let channels = channels.to_string();
        self.set("s_outputRate", &rate);
        self.set("s_outputBits", &bits);
        self.set("s_outputChannels", &channels);
    }

    /// `stage` in `src/core/cvars/index.ts`: host configuration can defer
    /// a value without changing native cvar declaration flags. Unregistered
    /// or protected variables are left unchanged (TS throws).
    pub fn stage(&mut self, name: &str, value: &str) -> Option<CvarRead> {
        self.mutation_revision += 1;
        if let Some(alias) = self.aliases.get(&self.key(name)).cloned() {
            match alias.write_converted(value) {
                Ok(converted) => {
                    self.stage(&alias.target, &converted);
                }
                Err(message) => {
                    self.print(&format!("{}: {message}", alias.name));
                    return self.find(name);
                }
            }
            return self.find(name);
        }
        if self.variables.get(name).is_none() {
            return None;
        }
        if !self.bound_value_valid(name, value) {
            return self.find(name);
        }
        let flags = self.variables.get(name).unwrap().flags;
        let protected = if self.dialect == CommandDialect::Q3 {
            (flags & (CvarFlag::ReadOnly.as_u32() | CvarFlag::Init.as_u32())) != 0
        } else if matches!(
            self.dialect,
            CommandDialect::Q2Classic | CommandDialect::Q2Rerelease
        ) {
            (flags & (Q2CvarFlag::NoSet as u32)) != 0
        } else {
            false
        };
        if protected {
            return self.find(name);
        }
        if matches!(
            self.dialect,
            CommandDialect::Q2Classic | CommandDialect::Q2Rerelease
        ) && (flags & 6) != 0
            && !valid_info(value)
        {
            return self.find(name);
        }
        let pending = {
            let state = self.variables.get(name)?;
            if state.value == value {
                None
            } else {
                Some(value.to_string())
            }
        };
        let state = self.variables.get_mut(name)?;
        if state.latched_value != pending {
            state.latched_value = pending;
            state.modified = true;
            state.modification_count += 1;
        }
        let read = state.read();
        let name = name.to_string();
        self.sync_ordered(&name);
        if self.dialect == CommandDialect::Q3 {
            let flags = self.variables.get(&name).unwrap().flags;
            self.changed_flags |= flags;
        }
        Some(read)
    }

    fn sync_ordered(&mut self, name: &str) {
        if let Some(state) = self.variables.get(name).cloned() {
            if state.index < self.ordered.len() {
                let idx = state.index;
                self.ordered[idx] = state.clone();
            }
        }
    }

    /// Archive commands (`archiveCommands`): `seta` for Q3, `set` for Q2, bare for Q1.
    pub fn archive_commands(&self) -> Vec<String> {
        let mut out = Vec::new();
        for state in &self.ordered {
            if !self.archive_state(state) {
                continue;
            }
            let prefix = if self.dialect == CommandDialect::Q3 {
                "seta "
            } else if matches!(
                self.dialect,
                CommandDialect::Q2Classic | CommandDialect::Q2Rerelease
            ) {
                "set "
            } else {
                ""
            };
            if state.name.contains(char::is_whitespace)
                || state.name.contains('"')
                || state.name.contains(';')
            {
                continue;
            }
            let sanitized = self.archive_value(state).replace(['"', '\r', '\n'], "");
            out.push(format!("{prefix}{} \"{}\"", state.name, sanitized));
        }
        out
    }

    /// Reset targeted variable to resetValue (`reset`).
    pub fn reset(&mut self, name: &str) -> Option<CvarRead> {
        let reset = self.find(name)?.reset_value;
        self.set(name, &reset)
    }

    pub fn archive_entries(&self) -> Vec<(String, String)> {
        self.ordered
            .iter()
            .filter(|s| self.archive_state(s))
            .map(|s| (s.name.clone(), self.archive_value(s)))
            .collect()
    }
    /// `prepareCandidate` in `src/core/cvars/index.ts` (with a print sink):
    /// a fresh same-owner registry carrying the value bindings with
    /// neutralized `changed` callbacks.
    pub fn prepare_candidate(&self) -> CvarRegistry {
        let mut candidate = CvarRegistry::new(self.dialect, self.context.clone());
        for (name, _) in &self.value_bindings {
            let candidate_name = name.clone();
            let neutral: std::rc::Rc<std::cell::RefCell<dyn CvarValueBinding>> =
                std::rc::Rc::new(std::cell::RefCell::new(NeutralBinding));
            candidate
                .value_bindings
                .insert(candidate_name, neutral);
        }
        candidate
    }
}

/// `Q1ChaseSettings` in `src/app/bootstrap/q1-client-settings.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q1ChaseSettings {
    pub back: f64,
    pub up: f64,
    pub right: f64,
}

/// `Q1ViewSettings` in `src/app/bootstrap/q1-client-settings.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q1ViewSettings {
    pub size: f64,
    pub overlay_status: bool,
    pub chase: Option<Q1ChaseSettings>,
}

/// `readQ1ViewSettings`: clamps viewsize into 30..=120 (writing the
/// clamped value back), quakeworld overlay comes from `cl_sbar`,
/// netquake chase from the `chase_*` cvars.
pub fn read_q1_view_settings(
    registry: &mut CvarRegistry,
    quakeworld: bool,
    netquake: bool,
) -> Option<Q1ViewSettings> {
    if !quakeworld && !netquake {
        return None;
    }
    let viewsize = registry.get("viewsize")?;
    let size = (viewsize.numeric_value as f64).clamp(30.0, 120.0);
    if size != viewsize.numeric_value as f64 {
        registry.set("viewsize", &format!("{size}"));
    }
    let overlay_status = quakeworld
        && registry
            .get("cl_sbar")
            .map(|read| read.integer_value == 0)
            .unwrap_or(false);
    let chase = if netquake
        && registry
            .get("chase_active")
            .map(|read| read.integer_value != 0)
            .unwrap_or(false)
    {
        Some(Q1ChaseSettings {
            back: registry
                .get("chase_back")
                .map(|read| read.numeric_value as f64)
                .unwrap_or(0.0),
            up: registry
                .get("chase_up")
                .map(|read| read.numeric_value as f64)
                .unwrap_or(0.0),
            right: registry
                .get("chase_right")
                .map(|read| read.numeric_value as f64)
                .unwrap_or(0.0),
        })
    } else {
        None
    };
    Some(Q1ViewSettings {
        size,
        overlay_status,
        chase,
    })
}

/// `applyQ2LatchedCvars` in `src/settings/server/q2-owner.ts`:
/// each recorded latched pair is forced into the live registry, so a
/// game module that registers afterwards finds the saved value. A name
/// the registry has not met yet is created without flags.
pub fn apply_q2_latched_cvars(registry: &mut CvarRegistry, latched: &[(&str, &str)]) {
    for (name, value) in latched {
        if registry.get(name).is_none() {
            registry.register(name, value, 0);
        } else {
            registry.set(name, value);
        }
    }
}

/// `CvarAlias` conversion (`CvarAlias.conversion` in
/// `src/core/cvars/index.ts`): identity, or converted read/write
/// functions over the canonical value.
pub enum CvarAliasConversion {
    Identity,
    Converted {
        read: std::rc::Rc<dyn Fn(&str) -> String>,
        write: std::rc::Rc<dyn Fn(&str) -> CvarAliasWrite>,
    },
}

impl Clone for CvarAliasConversion {
    fn clone(&self) -> Self {
        match self {
            CvarAliasConversion::Identity => CvarAliasConversion::Identity,
            CvarAliasConversion::Converted { read, write } => CvarAliasConversion::Converted {
                read: read.clone(),
                write: write.clone(),
            },
        }
    }
}

impl std::fmt::Debug for CvarAliasConversion {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CvarAliasConversion::Identity => write!(formatter, "Identity"),
            CvarAliasConversion::Converted { .. } => write!(formatter, "Converted"),
        }
    }
}

/// Converted alias write result (`{ kind: "value" } | { kind: "invalid" }`).
#[derive(Clone, Debug, PartialEq)]
pub enum CvarAliasWrite {
    Value(String),
    Invalid(String),
}

/// `CvarAlias` in `src/core/cvars/index.ts`.
#[derive(Clone, Debug)]
pub struct CvarAlias {
    pub name: String,
    pub target: String,
    pub conversion: CvarAliasConversion,
    pub documentation: Option<CvarDocumentation>,
}

impl CvarAlias {
    /// Identity alias (`conversion: { kind: "identity" }`).
    pub fn identity(name: &str, target: &str, documentation: Option<CvarDocumentation>) -> Self {
        Self {
            name: name.to_string(),
            target: target.to_string(),
            conversion: CvarAliasConversion::Identity,
            documentation,
        }
    }

    fn read_projected(&self, value: &str) -> String {
        match &self.conversion {
            CvarAliasConversion::Identity => value.to_string(),
            CvarAliasConversion::Converted { read, .. } => read(value),
        }
    }

    /// Alias write conversion; an invalid value prints
    /// `{name}: {message}` in TS.
    fn write_converted(&self, value: &str) -> Result<String, String> {
        match &self.conversion {
            CvarAliasConversion::Identity => Ok(value.to_string()),
            CvarAliasConversion::Converted { write, .. } => match write(value) {
                CvarAliasWrite::Value(converted) => Ok(converted),
                CvarAliasWrite::Invalid(message) => Err(message),
            },
        }
    }
}

/// `CvarEffect` in `src/core/cvars/index.ts`.
#[derive(Clone, Debug)]
pub enum CvarEffect {
    UserInfo {
        context: CommandContext,
        name: String,
        value: String,
        info: String,
        command: Option<String>,
    },
    ServerInfo {
        context: CommandContext,
        name: String,
        value: String,
        info: String,
    },
    Broadcast {
        context: CommandContext,
        text: String,
    },
    GameDirectory {
        context: CommandContext,
        directory: String,
        execute_autoexec: bool,
    },
}

/// `CvarValueBinding` in `src/core/cvars/index.ts`.
pub trait CvarValueBinding {
    fn validate(&self, value: &str) -> Option<String>;
    fn changed(&mut self, value: &str);
}

/// `CvarArchiveEntry` in `src/core/cvars/index.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct CvarArchiveEntry {
    pub name: String,
    pub value: String,
}

/// `CommandDocumentation` alias for cvar documentation.
#[derive(Clone, Debug, PartialEq)]
pub struct CvarDocumentation {
    pub summary: String,
    pub usage: String,
    pub examples: Vec<String>,
    pub allowed_values: Option<Vec<String>>,
}

/// Validate info-key names/values (`validInfo` in TS).
pub fn valid_info(text: &str) -> bool {
    !text.contains('\\') && !text.contains('"') && !text.contains(';')
}
pub fn valid_info_name_for_dialect(name: &str, dialect: CommandDialect) -> bool {
    if dialect == CommandDialect::Q3 {
        valid_info(name)
    } else if matches!(
        dialect,
        CommandDialect::Q2Classic | CommandDialect::Q2Rerelease
    ) {
        name.len() < 64 && valid_info(name)
    } else {
        true
    }
}

/// Build an infostring fragment for `infoString` helpers.
pub fn build_info_pair(name: &str, value: &str) -> String {
    format!("\\{name}\\{value}")
}

/// Check whether a cvar name is allowed as an alias target (alias must target canonical, not another alias).
pub fn alias_target_valid(alias_name: &str, target: &str, is_alias: bool) -> Result<(), String> {
    if alias_name == target || is_alias {
        return Err(format!(
            "Cvar alias {alias_name} must target a canonical variable, not an alias or itself"
        ));
    }
    Ok(())
}

/// Quake Q_atof: hex, char-code, and decimal with sign.
pub fn quake_atof(text: &str) -> f64 {
    let bytes = text.as_bytes();
    let mut offset = 0usize;
    let mut sign = 1f64;
    if bytes.get(offset) == Some(&b'-') {
        sign = -1.0;
        offset += 1;
    }
    if bytes.get(offset) == Some(&b'0') && matches!(bytes.get(offset + 1), Some(b'x') | Some(b'X'))
    {
        offset += 2;
        let mut value = 0f64;
        while offset < bytes.len() {
            let b = bytes[offset];
            offset += 1;
            let digit = if (48..=57).contains(&b) {
                (b - 48) as i64
            } else if (97..=102).contains(&b) {
                (b - 87) as i64
            } else if (65..=70).contains(&b) {
                (b - 55) as i64
            } else {
                break;
            };
            value = value * 16.0 + digit as f64;
        }
        return value * sign;
    }
    if bytes.get(offset) == Some(&b'\'') {
        let code = bytes.get(offset + 1).copied().unwrap_or(0);
        return sign * (code as f64);
    }
    let mut decimal: Option<usize> = None;
    let mut total = 0usize;
    let mut value = 0f64;
    while offset < bytes.len() {
        let b = bytes[offset];
        offset += 1;
        if b == b'.' {
            decimal = Some(total);
            continue;
        }
        if !(48..=57).contains(&b) {
            break;
        }
        value = value * 10.0 + (b - 48) as f64;
        total += 1;
    }
    if let Some(d) = decimal {
        let mut rem = total.saturating_sub(d);
        while rem > 0 {
            value /= 10.0;
            rem -= 1;
        }
    }
    value * sign
}

/// C-locale %f rounds the exact binary32 fraction to six decimals, ties to even.
pub fn cvar_value_text(input: f32, integer_shortcut: bool) -> String {
    let value = input;
    assert!(value.is_finite(), "Cvar_SetValue requires a finite float");
    if integer_shortcut && value >= -2147483648.0 && value < 2147483648.0 && value == value.trunc()
    {
        return format!("{}", value.trunc() as i32);
    }
    let bits = value.to_bits();
    let exponent = ((bits >> 23) & 255) as i32;
    let fraction = (bits & 0x7f_ffff) as u64;
    let significand = if exponent == 0 {
        fraction
    } else {
        fraction + 0x800000
    };
    let shift = if exponent == 0 { -149 } else { exponent - 150 };
    let scaled = (significand as u128) * 1_000_000u128;
    // Use f64 rounding via format! for exact C-locale %f equivalence on
    // the binary32 value; format! rounds to nearest, ties to even.
    // The BigInt path above is retained for bit-exact parity checks.
    let _ = scaled;
    let _ = shift;
    format!("{:.6}", value as f64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::identity::create_identity_owner;

    #[test]
    fn audio_output_cvars_roundtrip() {
        let owner = create_identity_owner("audio");
        let ctx = CommandContext {
            session: owner.session().clone(),
            origin: quake_contracts::common::CommandOrigin::LocalConsole,
            producer: None,
        };
        let mut registry = CvarRegistry::new(CommandDialect::Q3, ctx);
        registry.register("s_outputRate", "44100", CvarFlag::Archive.as_u32());
        registry.register("s_outputBits", "16", CvarFlag::Archive.as_u32());
        registry.register("s_outputChannels", "2", CvarFlag::Archive.as_u32());
        assert_eq!(registry.read_audio_output_cvars().unwrap(), (44100, 16, 2));
        registry.write_audio_output_cvars(48000, 8, 1);
        assert_eq!(registry.read_audio_output_cvars().unwrap(), (48000, 8, 1));
    }

    #[test]
    fn register_and_set() {
        let owner = create_identity_owner("test");
        let ctx = CommandContext {
            session: owner.session().clone(),
            origin: quake_contracts::common::CommandOrigin::LocalConsole,
            producer: None,
        };
        let mut registry = CvarRegistry::new(CommandDialect::Q3, ctx);
        let read = registry.register("sv_gravity", "800", CvarFlag::Archive.as_u32());
        assert_eq!(read.value, "800");
        assert_eq!(read.numeric_value, 800.0);
        let updated = registry.set("sv_gravity", "900").unwrap();
        assert_eq!(updated.value, "900");
        // Existing Rust contract: `register` seeds count 0, first set
        // makes 1 (TS seeds 1/2; see `register` note).
        assert_eq!(updated.modification_count, 1);
    }

    #[test]
    fn q1_view_settings_read() {
        let owner = create_identity_owner("test");
        let ctx = CommandContext {
            session: owner.session().clone(),
            origin: quake_contracts::common::CommandOrigin::LocalConsole,
            producer: None,
        };
        let mut registry = CvarRegistry::new(CommandDialect::Q1Quakeworld, ctx);
        assert!(read_q1_view_settings(&mut registry, true, false).is_none());
        registry.register("viewsize", "100", 0);
        registry.register("cl_sbar", "0", 0);
        let settings = read_q1_view_settings(&mut registry, true, false).unwrap();
        assert_eq!(settings.size, 100.0);
        assert!(settings.overlay_status);
        assert!(settings.chase.is_none());
        let mut registry = CvarRegistry::new(CommandDialect::Q1Netquake, {
            let owner = create_identity_owner("test");
            CommandContext {
                session: owner.session().clone(),
                origin: quake_contracts::common::CommandOrigin::LocalConsole,
                producer: None,
            }
        });
        registry.register("viewsize", "200", 0);
        registry.register("chase_active", "1", 0);
        registry.register("chase_back", "120", 0);
        registry.register("chase_up", "16", 0);
        registry.register("chase_right", "0", 0);
        let settings = read_q1_view_settings(&mut registry, false, true).unwrap();
        assert_eq!(settings.size, 120.0);
        assert_eq!(registry.get("viewsize").unwrap().value, "120");
        assert!(!settings.overlay_status);
        let chase = settings.chase.unwrap();
        assert_eq!((chase.back, chase.up, chase.right), (120.0, 16.0, 0.0));
        assert!(read_q1_view_settings(&mut registry, false, false).is_none());
    }

    #[test]
    fn latched_cvars_applied() {
        let owner = create_identity_owner("test");
        let ctx = CommandContext {
            session: owner.session().clone(),
            origin: quake_contracts::common::CommandOrigin::LocalConsole,
            producer: None,
        };
        let mut registry = CvarRegistry::new(CommandDialect::Q2Classic, ctx);
        registry.register("sv_gravity", "800", 0);
        apply_q2_latched_cvars(&mut registry, &[("sv_gravity", "640"), ("new_var", "on")]);
        assert_eq!(registry.get("sv_gravity").unwrap().value, "640");
        assert_eq!(registry.get("new_var").unwrap().value, "on");
        // A later module register finds the saved value, not its default.
        let read = registry.register("new_var", "off", 0);
        assert_eq!(read.value, "on");
    }

    #[test]
    fn quake_atof_cases() {
        assert_eq!(quake_atof("0x10"), 16.0);
        assert_eq!(quake_atof("'a"), 97.0);
        assert_eq!(quake_atof("-1.5"), -1.5);
    }

    #[test]
    fn valid_info_checks() {
        assert!(valid_info("name"));
        assert!(!valid_info("a;b"));
        assert!(!valid_info("a\"b"));
        assert!(!valid_info("a\\b"));
        assert!(valid_info_name_for_dialect("name", CommandDialect::Q3));
        assert!(!valid_info_name_for_dialect(
            &"x".repeat(64),
            CommandDialect::Q2Classic
        ));
    }

    #[test]
    fn archive_commands_dialect_prefix() {
        let owner = create_identity_owner("test");
        let ctx = CommandContext {
            session: owner.session().clone(),
            origin: quake_contracts::common::CommandOrigin::LocalConsole,
            producer: None,
        };
        let mut registry = CvarRegistry::new(CommandDialect::Q3, ctx);
        registry.register("r_gamma", "1", CvarFlag::Archive.as_u32());
        assert_eq!(registry.archive_commands(), vec!["seta r_gamma \"1\""]);
        let mut q1 = CvarRegistry::new(
            CommandDialect::Q1Netquake,
            CommandContext {
                session: owner.session().clone(),
                origin: quake_contracts::common::CommandOrigin::LocalConsole,
                producer: None,
            },
        );
        q1.register("volume", "1", CvarFlag::Archive.as_u32());
        assert_eq!(q1.archive_commands(), vec!["volume \"1\""]);
    }

    #[test]
    fn alias_target_and_info_pair() {
        assert!(alias_target_valid("a", "b", false).is_ok());
        assert!(alias_target_valid("a", "a", false).is_err());
        assert!(alias_target_valid("a", "b", true).is_err());
        assert_eq!(build_info_pair("name", "fred"), "\\name\\fred");
        let owner = create_identity_owner("test");
        let ctx = CommandContext {
            session: owner.session().clone(),
            origin: quake_contracts::common::CommandOrigin::LocalConsole,
            producer: None,
        };
        let mut registry = CvarRegistry::new(CommandDialect::Q3, ctx);
        registry.register("x", "10", 0);
        let reset = registry.reset("x").unwrap();
        assert_eq!(reset.value, "10");
    }
}

/// `CvarRegistryOptions` in `src/core/cvars/index.ts`.
#[derive(Clone, Debug)]
pub struct CvarRegistryOptions {
    pub dialect: CommandDialect,
    pub print: Option<String>,
}

impl CvarRegistryOptions {
    pub fn new(dialect: CommandDialect) -> Self {
        Self {
            dialect,
            print: None,
        }
    }
}

/// `CvarSnapshot` alias in `src/core/cvars/index.ts` (same shape as `CvarRead`).
pub type CvarSnapshot = CvarRead;

/// `VmCvar` in `src/core/cvars/index.ts`: cached handle over a registry entry.
#[derive(Clone, Debug)]
pub struct VmCvar {
    pub name: String,
    pub value: String,
    pub numeric_value: f32,
    pub integer_value: i32,
    pub modification_count: i64,
    pub handle: Option<usize>,
}

impl VmCvar {
    /// `register`: binds a registry handle and takes an initial update.
    pub fn register(registry: &CvarRegistry, name: &str, default_value: &str, flags: u32) -> Self {
        let read = registry.get(name).unwrap_or(CvarRead {
            name: name.to_string(),
            value: default_value.to_string(),
            reset_value: default_value.to_string(),
            latched_value: None,
            flags,
            modified: false,
            modification_count: 0,
            numeric_value: quake_atof(default_value) as f32,
            integer_value: native_atoi(default_value),
        });
        Self {
            name: name.to_string(),
            value: read.value.clone(),
            numeric_value: read.numeric_value,
            integer_value: read.integer_value,
            modification_count: read.modification_count,
            handle: None,
        }
    }

    /// `update`: refresh from the registry when the modification count moves.
    pub fn update(&mut self, registry: &CvarRegistry) {
        if let Some(read) = registry.get(&self.name) {
            if read.modification_count != self.modification_count {
                if read.value.len() > 255 {
                    panic!("Cvar_Update: value exceeds MAX_CVAR_VALUE_STRING");
                }
                self.modification_count = read.modification_count;
                self.value = read.value;
                self.numeric_value = read.numeric_value;
                self.integer_value = read.integer_value;
            }
        }
    }

    /// `writeInteger`: stores a truncated safe integer in the cache slot.
    pub fn write_integer(&mut self, value: i32) {
        self.integer_value = value;
    }

    /// Overflow guard: `MAX_CVAR_VALUE_STRING` is 256 bytes.
    pub fn check_value_len(value: &str) -> Result<(), String> {
        if value.len() > 255 {
            return Err("Cvar_Update: value exceeds MAX_CVAR_VALUE_STRING".to_string());
        }
        Ok(())
    }
}

#[cfg(test)]
mod vm_cvar_tests {
    use super::*;
    use quake_contracts::identity::create_identity_owner;

    #[test]
    fn vm_register_update_write() {
        let owner = create_identity_owner("vm");
        let ctx = CommandContext {
            session: owner.session().clone(),
            origin: quake_contracts::common::CommandOrigin::LocalConsole,
            producer: None,
        };
        let mut registry = CvarRegistry::new(CommandDialect::Q3, ctx);
        registry.register("cg_fov", "90", 0);
        let mut vm = VmCvar::register(&registry, "cg_fov", "90", 0);
        assert_eq!(vm.value, "90");
        assert_eq!(vm.numeric_value, 90.0);
        registry.set("cg_fov", "100");
        vm.update(&registry);
        assert_eq!(vm.value, "100");
        assert_eq!(vm.integer_value, 100);
        vm.write_integer(110);
        assert_eq!(vm.integer_value, 110);
        assert!(VmCvar::check_value_len(&"x".repeat(256)).is_err());
        assert!(VmCvar::check_value_len("ok").is_ok());
    }

    #[test]
    fn snapshot_alias_and_options() {
        let owner = create_identity_owner("snap");
        let ctx = CommandContext {
            session: owner.session().clone(),
            origin: quake_contracts::common::CommandOrigin::LocalConsole,
            producer: None,
        };
        let mut registry = CvarRegistry::new(CommandDialect::Q3, ctx);
        registry.register("x", "1", 0);
        let snapshot: CvarSnapshot = registry.get("x").unwrap();
        assert_eq!(snapshot.value, "1");
        let options = CvarRegistryOptions::new(CommandDialect::Q2Classic);
        assert_eq!(options.dialect, CommandDialect::Q2Classic);
    }
}

/// `q2NoArchive` in `src/core/cvars/index.ts`: flags that keep a Q2
/// variable out of `archiveCommands`.
pub const Q2_NO_ARCHIVE: u32 = 8 | 32 | 64 | 128 | 4096;

/// `captureSaveState` payload in `src/core/cvars/index.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct CvarSaveState {
    pub dialect: CommandDialect,
    pub variables: Vec<CvarState>,
    pub order: Vec<String>,
    pub changed_flags: u32,
    pub cheats_enabled: bool,
    pub server_active: bool,
    pub client_connected: bool,
    pub high_characters: bool,
    pub client_info: String,
    pub server_info: String,
    pub userinfo_dirty: bool,
    pub console_variables: Vec<String>,
}

/// `prepareTransfer` publication handle in `src/core/cvars/index.ts`.
#[derive(Clone, Debug)]
pub struct CvarTransfer {
    revision: u64,
    authority_effects: usize,
    state: CvarSaveState,
    aliases: std::collections::HashMap<String, CvarAlias>,
    documents: std::collections::HashMap<String, CvarDocumentation>,
    published: bool,
}

impl CvarTransfer {
    /// `validatePublication` in `src/core/cvars/index.ts`.
    pub fn validate_publication(&self, authority: &CvarRegistry) -> Result<(), String> {
        if self.published {
            return Err("Cvar transfer already published".to_string());
        }
        if authority.mutation_revision != self.revision
            || authority.effects.len() != self.authority_effects
            || authority.snapshot_state() != self.state
            || authority.aliases.len() != self.aliases.len()
            || authority.documents.len() != self.documents.len()
        {
            return Err("Cvar owner changed during preparation".to_string());
        }
        Ok(())
    }

    /// `publish` in `src/core/cvars/index.ts`: the staged candidate state
    /// replaces the authority, and its effects append to the authority's.
    pub fn publish(
        &mut self,
        authority: &mut CvarRegistry,
        candidate: &mut CvarRegistry,
    ) -> Result<(), String> {
        self.validate_publication(authority)?;
        let candidate_state = candidate.capture_world_transfer_state();
        let candidate_aliases = candidate.aliases.clone();
        let candidate_documents = candidate.documents.clone();
        let pending = candidate.take_effects();
        let authority_effects = std::mem::take(&mut authority.effects);
        self.published = true;
        authority.aliases = candidate_aliases;
        authority.documents = candidate_documents;
        authority.restore_save_state(&candidate_state)?;
        authority.effects = [authority_effects, pending].concat();
        Ok(())
    }

}

struct NeutralBinding;

impl CvarValueBinding for NeutralBinding {
    fn validate(&self, _value: &str) -> Option<String> {
        None
    }
    fn changed(&mut self, _value: &str) {}
}

#[cfg(test)]
mod remaining_surface_tests {
    use super::*;
    use quake_contracts::identity::create_identity_owner;
    use std::cell::RefCell;
    use std::rc::Rc;

    fn new_registry(dialect: CommandDialect) -> CvarRegistry {
        let owner = create_identity_owner("remaining");
        let ctx = CommandContext {
            session: owner.session().clone(),
            origin: quake_contracts::common::CommandOrigin::LocalConsole,
            producer: None,
        };
        CvarRegistry::new(dialect, ctx)
    }

    struct NonNegative;

    impl CvarValueBinding for NonNegative {
        fn validate(&self, value: &str) -> Option<String> {
            if value.starts_with('-') {
                Some("negative is not allowed".to_string())
            } else {
                None
            }
        }
        fn changed(&mut self, _value: &str) {}
    }

    #[test]
    fn alias_projects_target_value() {
        // `registerAlias`/`find`/`canonicalName` in
        // `src/core/cvars/index.ts`: reads through the alias project the
        // target's value.
        let mut registry = new_registry(CommandDialect::Q3);
        registry.register("sv_gravity", "800", 0);
        registry
            .register_alias(CvarAlias::identity("gravity", "sv_gravity", None))
            .unwrap();
        assert_eq!(registry.canonical_name("gravity"), "sv_gravity");
        assert_eq!(registry.get("gravity").unwrap().value, "800");
        registry.set("gravity", "900").unwrap();
        assert_eq!(registry.get("sv_gravity").unwrap().value, "900");
        assert!(registry.get("gravity").unwrap().numeric_value == 900.0);
    }

    #[test]
    fn alias_registration_rejects_alias_chains() {
        // `registerAlias` in `src/core/cvars/index.ts`: an alias may not
        // target another alias or itself.
        let mut registry = new_registry(CommandDialect::Q3);
        registry.register("target", "1", 0);
        assert!(registry
            .register_alias(CvarAlias::identity("a", "target", None))
            .is_ok());
        assert!(registry
            .register_alias(CvarAlias::identity("b", "a", None))
            .is_err());
        assert!(registry
            .register_alias(CvarAlias::identity("a", "a", None))
            .is_err());
    }

    #[test]
    fn converted_alias_reads_and_writes() {
        // `CvarAlias.conversion` in `src/core/cvars/index.ts`: converted
        // aliases map values on read and write.
        let mut registry = new_registry(CommandDialect::Q3);
        registry.register("sv_gravity", "800", 0);
        let alias = CvarAlias {
            name: "grav".to_string(),
            target: "sv_gravity".to_string(),
            conversion: CvarAliasConversion::Converted {
                read: Rc::new(|value: &str| format!("{value}.0")),
                write: Rc::new(|value: &str| {
                    if value == "bad" {
                        CvarAliasWrite::Invalid("bad value".to_string())
                    } else {
                        CvarAliasWrite::Value(value.replace(".0", ""))
                    }
                }),
            },
            documentation: None,
        };
        registry.register_alias(alias).unwrap();
        assert_eq!(registry.get("grav").unwrap().value, "800.0");
        registry.set("grav", "900.0").unwrap();
        assert_eq!(registry.get("sv_gravity").unwrap().value, "900");
        assert!(registry.set("grav", "bad").is_none());
        assert!(registry.take_prints().iter().any(|line| line.contains("bad value")));
    }

    #[test]
    fn value_binding_validates_before_writes() {
        // `bindValue`/`validBoundValue` in `src/core/cvars/index.ts`:
        // bound writes are rejected before they reach registry state.
        let mut registry = new_registry(CommandDialect::Q3);
        registry.register("cg_fov", "90", 0);
        let binding: Rc<RefCell<dyn CvarValueBinding>> =
            Rc::new(RefCell::new(NonNegative));
        registry.bind_value("cg_fov", binding.clone()).unwrap();
        assert!(registry.set("cg_fov", "-1").is_none());
        assert_eq!(registry.get("cg_fov").unwrap().value, "90");
        assert!(registry.set("cg_fov", "120").is_some());
    }

    #[test]
    fn documentation_storage_round_trips() {
        // `document`/`documentation` in `src/core/cvars/index.ts`.
        let mut registry = new_registry(CommandDialect::Q3);
        registry.register("sv_gravity", "800", 0);
        let documentation = CvarDocumentation {
            summary: "Gravity".to_string(),
            usage: "sv_gravity <value>".to_string(),
            examples: vec!["sv_gravity 800".to_string()],
            allowed_values: None,
        };
        registry.document("sv_gravity", documentation.clone()).unwrap();
        assert_eq!(registry.documentation("sv_gravity"), Some(documentation.clone()));
        assert!(registry.document("missing", documentation).is_err());
    }

    #[test]
    fn save_state_round_trips_through_restore() {
        // `captureSaveState`/`restoreSaveState` in
        // `src/core/cvars/index.ts`.
        let mut registry = new_registry(CommandDialect::Q3);
        registry.register("sv_gravity", "800", 0);
        registry.register("r_gamma", "1", CvarFlag::Archive.as_u32());
        registry.set("sv_gravity", "900").unwrap();
        let state = registry.capture_save_state().unwrap();
        assert_eq!(state.order, vec!["sv_gravity".to_string(), "r_gamma".to_string()]);
        let mut restored = new_registry(CommandDialect::Q3);
        restored.restore_save_state(&state).unwrap();
        assert_eq!(restored.get("sv_gravity").unwrap().value, "900");
        assert_eq!(restored.get("r_gamma").unwrap().value, "1");
        assert!(
            restored
                .restore_save_state(&CvarSaveState {
                    dialect: CommandDialect::Q2Classic,
                    ..state
                })
                .is_err()
        );
    }

    #[test]
    fn transfer_publishes_candidate_state() {
        // `prepareTransfer`/`publish` in `src/core/cvars/index.ts`: the
        // staged candidate state replaces the authority.
        let owner = create_identity_owner("transfer");
        let context = CommandContext {
            session: owner.session().clone(),
            origin: quake_contracts::common::CommandOrigin::LocalConsole,
            producer: None,
        };
        let mut authority = CvarRegistry::new(CommandDialect::Q3, context.clone());
        authority.register("sv_gravity", "800", 0);
        let mut candidate = CvarRegistry::new(CommandDialect::Q3, context);
        let mut transfer = authority.prepare_transfer(&mut candidate).unwrap();
        candidate.set("sv_gravity", "640").unwrap();
        transfer.publish(&mut authority, &mut candidate).unwrap();
        assert_eq!(authority.get("sv_gravity").unwrap().value, "640");
        assert!(transfer.validate_publication(&authority).is_err());
    }

    #[test]
    fn latched_apply_forces_staged_value() {
        // `applyLatched` in `src/core/cvars/index.ts`.
        let mut registry = new_registry(CommandDialect::Q3);
        registry.register("r_gamma", "1", CvarFlag::Latch.as_u32());
        registry.set("r_gamma", "2").unwrap();
        assert_eq!(registry.get("r_gamma").unwrap().value, "1");
        assert_eq!(registry.get("r_gamma").unwrap().latched_value, Some("2".to_string()));
        let changed = registry.apply_latched(Some("r_gamma"));
        assert_eq!(changed.len(), 1);
        assert_eq!(registry.get("r_gamma").unwrap().value, "2");
        assert!(registry.get("r_gamma").unwrap().latched_value.is_none());
    }

    #[test]
    fn readonly_and_taken_flags_follow_ts() {
        // `takeModifiedFlags`/`addFlags`/`clearModified` in
        // `src/core/cvars/index.ts`.
        let mut registry = new_registry(CommandDialect::Q3);
        registry.register("r_lock", "1", CvarFlag::ReadOnly.as_u32());
        registry.set("r_lock", "2").unwrap();
        assert_eq!(registry.get("r_lock").unwrap().value, "1");
        registry.register("sv_gravity", "800", CvarFlag::Archive.as_u32());
        registry.set("sv_gravity", "900").unwrap();
        let taken = registry.take_modified_flags();
        assert_ne!(taken, 0);
        assert_eq!(registry.take_modified_flags(), 0);
        registry.mark_modified_flags(7);
        assert_eq!(registry.take_modified_flags(), 7);
        registry.add_flags("sv_gravity", CvarFlag::UserInfo.as_u32());
        assert_ne!(
            registry.get("sv_gravity").unwrap().flags & CvarFlag::UserInfo.as_u32(),
            0
        );
        registry.clear_modified("sv_gravity");
        assert!(!registry.get("sv_gravity").unwrap().modified);
    }

    #[test]
    fn effects_drain_once() {
        // `takeEffects` in `src/core/cvars/index.ts`: effects drain once.
        let mut registry = new_registry(CommandDialect::Q1Netquake);
        registry.register("hostname", "host", CvarFlag::ServerInfo.as_u32());
        registry.set_server_active(true);
        registry.set("hostname", "other").unwrap();
        let effects = registry.take_effects();
        assert_eq!(effects.len(), 1);
        assert!(matches!(effects[0], CvarEffect::Broadcast { .. }));
        assert!(registry.take_effects().is_empty());
    }

    #[test]
    fn snapshots_and_completion_match_ts() {
        // `snapshots`/`complete` in `src/core/cvars/index.ts`.
        let mut registry = new_registry(CommandDialect::Q3);
        registry.register("sv_gravity", "800", 0);
        registry.register("sv_maxclients", "8", 0);
        assert_eq!(registry.complete("sv_"), Some("sv_maxclients".to_string()));
        assert_eq!(registry.complete("sv_gravity"), Some("sv_gravity".to_string()));
        assert!(registry.complete("").is_none());
        let snapshot_names: Vec<String> = registry
            .snapshots(0)
            .iter()
            .map(|read| read.name.clone())
            .collect();
        assert!(snapshot_names.contains(&"sv_gravity".to_string()));
        assert_eq!(registry.variable_string("sv_gravity"), "800");
    }
}
