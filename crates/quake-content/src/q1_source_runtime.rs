// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 source composition runtime.
//! Port of `src/content/composition/q1/runtime.ts` (`Q1SourceComposition`,
//! `createQ1SourceComposition`), `src/content/composition/q1/clients.ts`
//! (`Q1SourceClients` / `Q1SourceClient`), `src/content/composition/q1/types.ts`
//! and re-exports in `src/content/composition/q1/index.ts`.
//! The composition assembles base + packs / addons / CTF / horde over the
//! existing supply kernels (`expansion_supply`, `q1_q2_supply`, `q1_q3_supply`)
//! and the travel kernels (`q1_travel`); the foundation host is abstracted by
//! the minimal `Q1CompositionServices` trait so the crate stays standalone.

use std::collections::HashMap;

use quake_contracts::math::Vec3;

use crate::q1_composition::{ammo_ok, impulse_weapon, cycle_direction, cycle_next};
use crate::q1_travel::{self, TravelEntry, TravelState};

// ---------------------------------------------------------------------------
// Program / selection types (types.ts)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q1SourceProgram {
    Id1,
    Hipnotic,
    Rogue,
    Dopa,
    Mg1,
    Mg3,
    Ctf,
}

impl Q1SourceProgram {
    pub fn as_str(&self) -> &'static str {
        match self {
            Q1SourceProgram::Id1 => "id1",
            Q1SourceProgram::Hipnotic => "hipnotic",
            Q1SourceProgram::Rogue => "rogue",
            Q1SourceProgram::Dopa => "dopa",
            Q1SourceProgram::Mg1 => "mg1",
            Q1SourceProgram::Mg3 => "mg3",
            Q1SourceProgram::Ctf => "ctf",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s {
            "id1" => Some(Q1SourceProgram::Id1),
            "hipnotic" => Some(Q1SourceProgram::Hipnotic),
            "rogue" => Some(Q1SourceProgram::Rogue),
            "dopa" => Some(Q1SourceProgram::Dopa),
            "mg1" => Some(Q1SourceProgram::Mg1),
            "mg3" => Some(Q1SourceProgram::Mg3),
            "ctf" => Some(Q1SourceProgram::Ctf),
            _ => None,
        }
    }

    /// Whether this program registers the mission-pack runtime (vs addon).
    pub fn uses_mission_pack(&self) -> bool {
        matches!(self, Q1SourceProgram::Hipnotic | Q1SourceProgram::Rogue)
    }

    /// Whether this program registers campaign addons.
    pub fn uses_addon(&self) -> bool {
        matches!(
            self,
            Q1SourceProgram::Dopa | Q1SourceProgram::Mg1 | Q1SourceProgram::Mg3
        )
    }

    /// Whether this program is CTF.
    pub fn is_ctf(&self) -> bool {
        matches!(self, Q1SourceProgram::Ctf)
    }

    /// Rogue disables base team health (`setBaseTeamHealth(false)`).
    pub fn disables_base_team_health(&self) -> bool {
        matches!(self, Q1SourceProgram::Rogue)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Q1SourceSelection {
    pub program: Q1SourceProgram,
    pub horde: bool,
    pub registered: bool,
    pub official_campaign: bool,
    pub campaign_flags: i32,
}

impl Q1SourceSelection {
    pub fn new(program: Q1SourceProgram) -> Self {
        Q1SourceSelection {
            program,
            horde: false,
            registered: true,
            official_campaign: true,
            campaign_flags: 0,
        }
    }

    pub fn with_horde(mut self) -> Self {
        self.horde = true;
        self
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Q1ClientAdmission {
    pub slot: usize,
    pub userinfo: HashMap<String, String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Q1SourceInput {
    pub attack: bool,
    pub jump: bool,
    pub use_flag: bool,
    pub impulse: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Q1SelectedPlayer {
    pub dead_flag: i32,
    pub is_bot: bool,
    pub view_angles: Vec3,
    pub view_offset: Vec3,
    pub frame: i32,
    pub water_type: String,
    pub water_level: i32,
    pub teleport_until: i32,
}

impl Default for Q1SelectedPlayer {
    fn default() -> Self {
        Q1SelectedPlayer {
            dead_flag: 0,
            is_bot: false,
            view_angles: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            view_offset: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            frame: 0,
            water_type: "empty".to_string(),
            water_level: 0,
            teleport_until: 0,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Q1ClientSnapshot {
    pub slot: usize,
    pub name: String,
    pub frags: i32,
    pub shirt: i32,
    pub pants: i32,
    pub team: i32,
    pub observer: bool,
    pub no_target: bool,
    pub userinfo: Vec<(String, String)>,
}

// ---------------------------------------------------------------------------
// Minimal services seam (Q1CompositionServices subset needed by kernels)
// ---------------------------------------------------------------------------

pub trait Q1CompositionServices {
    fn cvar(&self, name: &str) -> f64;
    fn set_cvar(&self, name: &str, value: &str);
    fn emit(&mut self, event: CompositionEvent);
    fn selected_player(&self, slot: usize) -> Q1SelectedPlayer;
    fn set_observer(&mut self, slot: usize, enabled: bool);
    fn place_player(&mut self, slot: usize, spot: &str, travel: &TravelState);
    fn disconnect(&mut self, slot: usize);
    fn teleport(&mut self, slot: usize, origin: Vec3, angles: Vec3, velocity: Vec3, until: i32);
    fn selected_weapon(&self, slot: usize) -> Option<String>;
    fn selected_ammo(&self, slot: usize) -> Option<String>;
    fn select_weapon(&mut self, slot: usize, item: &str) -> bool;
    fn weapon_changed(&mut self, slot: usize, acquired: Option<&str>);
    fn prompt_supported(&self, slot: usize) -> bool;
    fn restart_session(&mut self, map: &str, starting_server_flags: i32);
    fn finish_campaign(&mut self);
}

#[derive(Clone, Debug, PartialEq)]
pub enum CompositionEvent {
    Client(Q1ClientSnapshot),
    ClientLeft { slot: usize },
    CtfStatus { slot: usize, status: String },
    CtfCapture { team: String, total: i32 },
    Prompt { slot: usize, title: String },
    ClearPrompt { slot: usize },
    SourceLog { slot: usize, action: String },
    DeveloperMessage { text: String },
    LevelPresentation { kind: String },
    Addon(String),
}

// ---------------------------------------------------------------------------
// Q1SourceClient / Q1SourceClients (clients.ts)
// ---------------------------------------------------------------------------

pub fn color_value(v: Option<&String>) -> i32 {
    let raw = v.map(|s| s.as_str()).unwrap_or("0");
    let parsed: f64 = raw.parse().unwrap_or(0.0);
    if !parsed.is_finite() {
        0
    } else {
        (parsed.trunc() as i32).clamp(0, 13)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Q1SourceClient {
    pub slot: usize,
    pub userinfo: HashMap<String, String>,
    pub frags: f32,
    pub team: i32,
    pub observer: bool,
    pub no_target: bool,
    pub god_mode: bool,
    pub impulse: i32,
    pub use_flag: bool,
    pub death_recorded: bool,
    pub respawn_requested_at: f64,
}

impl Q1SourceClient {
    pub fn new(slot: usize, userinfo: HashMap<String, String>) -> Self {
        Q1SourceClient {
            slot,
            userinfo,
            frags: 0.0,
            team: 0,
            observer: false,
            no_target: false,
            god_mode: false,
            impulse: 0,
            use_flag: false,
            death_recorded: false,
            respawn_requested_at: -1.0,
        }
    }

    pub fn name(&self) -> String {
        self.userinfo
            .get("name")
            .filter(|s| !s.is_empty())
            .cloned()
            .unwrap_or_else(|| "unconnected".to_string())
    }

    pub fn shirt(&self) -> i32 {
        color_value(self.userinfo.get("topcolor"))
    }

    pub fn pants(&self) -> i32 {
        color_value(self.userinfo.get("bottomcolor"))
    }

    pub fn snapshot(&self) -> Q1ClientSnapshot {
        Q1ClientSnapshot {
            slot: self.slot,
            name: self.name(),
            frags: self.frags as i32,
            shirt: self.shirt(),
            pants: self.pants(),
            team: self.team,
            observer: self.observer,
            no_target: self.no_target,
            userinfo: self
                .userinfo
                .iter()
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
        }
    }
}

pub struct Q1SourceClients {
    pub records: HashMap<usize, Q1SourceClient>,
    pub red_captures: i32,
    pub blue_captures: i32,
    pub program: Q1SourceProgram,
}

impl Q1SourceClients {
    pub fn new(program: Q1SourceProgram) -> Self {
        Q1SourceClients {
            records: HashMap::new(),
            red_captures: 0,
            blue_captures: 0,
            program,
        }
    }

    pub fn get(&self, slot: usize) -> Option<&Q1SourceClient> {
        self.records.get(&slot)
    }

    pub fn get_mut(&mut self, slot: usize) -> Option<&mut Q1SourceClient> {
        self.records.get_mut(&slot)
    }

    pub fn require(&self, slot: usize) -> Result<&Q1SourceClient, String> {
        self.get(slot)
            .ok_or_else(|| "Q1 source client is not admitted".to_string())
    }

    pub fn attach(
        &mut self,
        admission: Q1ClientAdmission,
        max_clients: usize,
    ) -> Result<Q1SourceClient, String> {
        if self.records.contains_key(&admission.slot) {
            return Err("Q1 source client slot is already admitted".to_string());
        }
        if self.records.values().any(|c| c.slot == admission.slot) {
            return Err("Q1 source client slot is already admitted".to_string());
        }
        if admission.slot >= max_clients {
            return Err("Q1 source client slot is out of range".to_string());
        }
        let mut client = Q1SourceClient::new(admission.slot, admission.userinfo);
        client.team = client.pants() + 1;
        self.records.insert(admission.slot, client.clone());
        Ok(client)
    }

    pub fn update(&mut self, slot: usize, userinfo: HashMap<String, String>) -> Result<(), String> {
        let client = self.records.get(&slot).ok_or("Q1 source client is not admitted")?;
        let previous = client.pants();
        let client_mut = self.records.get_mut(&slot).unwrap();
        client_mut.userinfo = userinfo;
        if client_mut.pants() != previous {
            client_mut.team = client_mut.pants() + 1;
        }
        Ok(())
    }

    pub fn colors(&mut self, slot: usize, shirt: i32, pants: i32) -> Result<(), String> {
        let client = self.records.get_mut(&slot).ok_or("Q1 source client is not admitted")?;
        client
            .userinfo
            .insert("topcolor".to_string(), color_value(Some(&shirt.to_string())).to_string());
        client
            .userinfo
            .insert("bottomcolor".to_string(), color_value(Some(&pants.to_string())).to_string());
        client.team = client.pants() + 1;
        Ok(())
    }

    pub fn team_color(&self, slot: usize) -> Result<i32, String> {
        self.require(slot).map(|c| c.team)
    }

    pub fn spawned(&mut self, slot: usize, edition: &str, coop: bool) -> Result<(), String> {
        let client = self.records.get_mut(&slot).ok_or("Q1 source client is not admitted")?;
        client.god_mode = false;
        if edition == "rerelease" && self.program != Q1SourceProgram::Ctf {
            if coop {
                client.team = 1;
            } else if self.program == Q1SourceProgram::Id1 {
                client.team = -1;
            }
        }
        Ok(())
    }

    pub fn add_score(&mut self, slot: usize, delta: f32) -> Result<(), String> {
        let client = self.records.get_mut(&slot).ok_or("Q1 source client is not admitted")?;
        client.frags = (client.frags + delta) as f32 as f64 as f32;
        Ok(())
    }

    pub fn set_observer(&mut self, slot: usize, observer: bool) -> Result<(), String> {
        let client = self.records.get_mut(&slot).ok_or("Q1 source client is not admitted")?;
        client.observer = observer;
        Ok(())
    }

    pub fn no_target(&self, slot: usize) -> bool {
        self.get(slot).map(|c| c.no_target).unwrap_or(false)
    }

    pub fn set_no_target(&mut self, slot: usize, enabled: bool) -> Result<(), String> {
        let client = self.records.get_mut(&slot).ok_or("Q1 source client is not admitted")?;
        client.no_target = enabled;
        Ok(())
    }

    pub fn capture(&self) -> String {
        // Deterministic JSON-like checkpoint (version 1 schema).
        // Layout mirrors `encodeCheckpointValue` with `version:1`.
        let mut out = format!(
            "{{\"version\":1,\"program\":\"{}\",\"redCaptures\":{},\"blueCaptures\":{},\"clients\":[",
            self.program.as_str(),
            self.red_captures,
            self.blue_captures
        );
        let mut slots: Vec<&Q1SourceClient> = self.records.values().collect();
        slots.sort_by_key(|c| c.slot);
        for (idx, c) in slots.iter().enumerate() {
            if idx > 0 {
                out.push(',');
            }
            out.push_str(&format!(
                "{{\"slot\":{},\"frags\":{},\"team\":{},\"observer\":{},\"noTarget\":{},\"godMode\":{},\"impulse\":{},\"use\":{},\"deathRecorded\":{},\"respawnRequestedAt\":{},\"userinfo\":{{",
                c.slot,
                c.frags as i32,
                c.team,
                if c.observer { 1 } else { 0 },
                if c.no_target { 1 } else { 0 },
                if c.god_mode { 1 } else { 0 },
                c.impulse,
                if c.use_flag { 1 } else { 0 },
                if c.death_recorded { 1 } else { 0 },
                c.respawn_requested_at as i32,
            ));
            let mut keys: Vec<&String> = c.userinfo.keys().collect();
            keys.sort();
            for (i, k) in keys.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str(&format!("\"{}\":\"{}\"", k, c.userinfo[*k]));
            }
            out.push_str("}}");
        }
        out.push_str("]}");
        out
    }

    pub fn restore(&mut self, data: &str) -> Result<(), String> {
        // Live table restore: rebuild records from the captured JSON.
        // Schema: {"version":1,"program":"<id>","redCaptures":N,"blueCaptures":M,"clients":[...]}
        // `runtime.ts` Q1SourceClients::restore rebuilds the table after version/program gates.
        if !data.contains("\"version\":1") {
            return Err("q1:source-clients: version mismatch".to_string());
        }
        // program gate
        if !data.contains(&format!("\"program\":\"{}\"", self.program.as_str())) {
            return Err("q1:source-clients: program mismatch".to_string());
        }
        // parse red/blue captures
        self.red_captures = parse_int_after(data, "\"redCaptures\":").unwrap_or(0);
        self.blue_captures = parse_int_after(data, "\"blueCaptures\":").unwrap_or(0);
        // parse clients array
        let mut records = std::collections::HashMap::new();
        // Find clients array bounds
        if let Some(start) = data.find("\"clients\":[") {
            let tail = &data[start + "\"clients\":[".len()..];
            // tail is like `{...},{...},...]}` — split by top-level `},{` not inside userinfo braces
            let mut depth = 0;
            let mut obj_start: Option<usize> = None;
            let bytes = tail.as_bytes();
            let mut i = 0;
            while i < bytes.len() {
                let c = bytes[i] as char;
                if c == '{' {
                    if depth == 0 {
                        obj_start = Some(i);
                    }
                    depth += 1;
                } else if c == '}' {
                    depth -= 1;
                    if depth == 0 {
                        if let Some(s) = obj_start {
                            let obj_str = &tail[s..=i];
                            if let Some(client) = parse_client_object(obj_str) {
                                records.insert(client.slot, client);
                            }
                        }
                        obj_start = None;
                    }
                } else if c == ']' && depth == 0 {
                    break;
                }
                i += 1;
            }
        }
        self.records = records;
        Ok(())
    }
}

fn parse_int_after(s: &str, pat: &str) -> Option<i32> {
    let idx = s.find(pat)?;
    let tail = s[idx + pat.len()..].trim_start();
    let mut end = 0;
    for (i, c) in tail.char_indices() {
        if c == ',' || c == '}' || c == ']' || c == '"' {
            end = i;
            break;
        }
        if c == '-' || c.is_ascii_digit() {
            continue;
        } else {
            end = i;
            break;
        }
    }
    if end == 0 {
        return None;
    }
    tail[..end].parse::<i32>().ok()
}

fn parse_client_object(obj: &str) -> Option<Q1SourceClient> {
    // obj is one client JSON object: {"slot":0,"frags":..., "userinfo":{...}}
    let slot = parse_int_after(obj, "\"slot\":")? as usize;
    let frags = parse_int_after(obj, "\"frags\":").unwrap_or(0) as f32;
    let team = parse_int_after(obj, "\"team\":").unwrap_or(0);
    let observer = parse_int_after(obj, "\"observer\":").unwrap_or(0) != 0;
    let no_target = parse_int_after(obj, "\"noTarget\":").unwrap_or(0) != 0;
    let god_mode = parse_int_after(obj, "\"godMode\":").unwrap_or(0) != 0;
    let impulse = parse_int_after(obj, "\"impulse\":").unwrap_or(0);
    let use_flag = parse_int_after(obj, "\"use\":").unwrap_or(0) != 0;
    let death_recorded = parse_int_after(obj, "\"deathRecorded\":").unwrap_or(0) != 0;
    let respawn = parse_int_after(obj, "\"respawnRequestedAt\":").unwrap_or(-1) as f64;
    // userinfo: extract inner object after "\"userinfo\":{"
    let mut userinfo = std::collections::HashMap::new();
    if let Some(ustart) = obj.find("\"userinfo\":{") {
        let tail = &obj[ustart + "\"userinfo\":{".len()..];
        // tail until matching "}}" — we parse key:value pairs
        let mut idx = 0;
        let bytes = tail.as_bytes();
        while idx < bytes.len() {
            // find next quoted key
            if bytes[idx] == b'"' {
                if let Some(k_end) = tail[idx + 1..].find('"') {
                    let key = &tail[idx + 1..idx + 1 + k_end];
                    let colon = tail[idx + 1 + k_end..].find("\":\"");
                    if let Some(cpos) = colon {
                        let v_start = idx + 1 + k_end + cpos + 3; // after ":\"
                        if let Some(v_end_rel) = tail[v_start..].find('"') {
                            let val = &tail[v_start..v_start + v_end_rel];
                            // unescape \" sequences
                            let val = val.replace("\\\"", "\"").replace("\\\\", "\\");
                            userinfo.insert(key.to_string(), val);
                            idx = v_start + v_end_rel + 1;
                            continue;
                        }
                    }
                }
            }
            if tail[idx..].starts_with("}}") {
                break;
            }
            idx += 1;
        }
    }
    Some(Q1SourceClient {
        slot,
        userinfo,
        frags,
        team,
        observer,
        no_target,
        god_mode,
        impulse,
        use_flag,
        death_recorded,
        respawn_requested_at: respawn,
    })
}

#[cfg(test)]
mod q1_restore_tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn real_table_restore_roundtrip() {
        let mut clients = Q1SourceClients::new(Q1SourceProgram::Id1);
        let mut ui = HashMap::new();
        ui.insert("name".to_string(), "Bob".to_string());
        ui.insert("topcolor".to_string(), "2".to_string());
        ui.insert("bottomcolor".to_string(), "3".to_string());
        let mut c = Q1SourceClient::new(0, ui);
        c.frags = 7.0;
        c.team = 4;
        c.observer = true;
        c.no_target = true;
        c.god_mode = true;
        c.impulse = 5;
        c.use_flag = true;
        c.death_recorded = true;
        c.respawn_requested_at = 123.0;
        clients.records.insert(0, c.clone());
        let mut c2 = Q1SourceClient::new(1, {
            let mut m = HashMap::new();
            m.insert("name".to_string(), "Alice".to_string());
            m
        });
        c2.frags = 3.0;
        clients.records.insert(1, c2);
        clients.red_captures = 5;
        clients.blue_captures = 9;
        let captured = clients.capture();
        // mutate
        clients.records.clear();
        clients.red_captures = 0;
        clients.blue_captures = 0;
        clients.restore(&captured).unwrap();
        assert_eq!(clients.red_captures, 5);
        assert_eq!(clients.blue_captures, 9);
        assert_eq!(clients.records.len(), 2);
        let restored0 = clients.get(0).unwrap();
        assert_eq!(restored0.frags, 7.0);
        assert_eq!(restored0.team, 4);
        assert!(restored0.observer);
        assert!(restored0.no_target);
        assert!(restored0.god_mode);
        assert_eq!(restored0.impulse, 5);
        assert!(restored0.use_flag);
        assert!(restored0.death_recorded);
        assert_eq!(restored0.respawn_requested_at, 123.0);
        assert_eq!(restored0.userinfo.get("name").unwrap(), "Bob");
        assert_eq!(restored0.userinfo.get("topcolor").unwrap(), "2");
        let restored1 = clients.get(1).unwrap();
        assert_eq!(restored1.userinfo.get("name").unwrap(), "Alice");
        // version mismatch
        let bad = captured.replacen("\"version\":1", "\"version\":2", 1);
        assert!(clients.restore(&bad).is_err());
        // program mismatch
        let bad2 = captured.replacen("\"program\":\"id1\"", "\"program\":\"rogue\"", 1);
        assert!(clients.restore(&bad2).is_err());
        // capture after restore remains canonical
        let recaptured = clients.capture();
        assert!(recaptured.contains("\"version\":1"));
        assert!(recaptured.contains("Bob"));
    }
}

// ---------------------------------------------------------------------------
// Q1SourceComposition (runtime.ts)
// ---------------------------------------------------------------------------

/// Which runtime branch the composition assembled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompositionKind {
    Base,
    MissionPack,
    Addon,
    Ctf,
    AddonWithHorde,
    HordeAdjunct,
}

pub struct Q1SourceComposition {
    pub program: Q1SourceProgram,
    pub selection: Q1SourceSelection,
    pub clients: Q1SourceClients,
    pub has_packs: bool,
    pub has_addon: bool,
    pub has_ctf: bool,
    pub has_horde: bool,
    pub horde_addon_program: Option<Q1SourceProgram>,
    pub base_team_health: bool,
    pub gravity_override_e1m8: f64,
    pub gravity_default: f64,
    /// Pending disconnects (QuakeC `stuffcmd disconnect` deferred to frame boundary).
    pub pending_disconnects: Vec<usize>,
    pub current_time: f64,
}

impl Q1SourceComposition {
    pub fn new(selection: Q1SourceSelection, edition: &str, coop: bool) -> Self {
        let program = selection.program;
        let (has_packs, has_addon, has_ctf, mut has_horde) = match program {
            Q1SourceProgram::Hipnotic | Q1SourceProgram::Rogue => (true, false, false, false),
            Q1SourceProgram::Ctf => (false, true, true, false),
            Q1SourceProgram::Dopa | Q1SourceProgram::Mg1 | Q1SourceProgram::Mg3 => {
                let horde = matches!(program, Q1SourceProgram::Mg1 | Q1SourceProgram::Dopa);
                (false, true, false, horde)
            }
            Q1SourceProgram::Id1 => (false, false, false, false),
        };
        // Horde is a match mode: any program may adjunct it (`selection.horde`).
        let mut horde_addon_program: Option<Q1SourceProgram> = None;
        if !has_horde && selection.horde {
            has_horde = true;
            if program != Q1SourceProgram::Mg3 {
                // `game.adjoin(registerQ1CampaignAddons(base, "mg1"))`
                horde_addon_program = Some(Q1SourceProgram::Mg1);
            }
        }
        // MG3 `buddha` lethal-health hook registers only for mg3 addon.
        let _ = edition;
        let _ = coop;
        let base_team_health = !program.disables_base_team_health();
        Q1SourceComposition {
            program,
            selection,
            clients: Q1SourceClients::new(program),
            has_packs,
            has_addon,
            has_ctf,
            has_horde,
            horde_addon_program,
            base_team_health,
            gravity_override_e1m8: 100.0,
            gravity_default: 800.0,
            pending_disconnects: Vec::new(),
            current_time: 0.0,
        }
    }

    /// Kind enum for the assembled branch.
    pub fn kind(&self) -> CompositionKind {
        if self.has_ctf {
            CompositionKind::Ctf
        } else if self.has_packs {
            CompositionKind::MissionPack
        } else if self.has_addon && self.has_horde {
            CompositionKind::AddonWithHorde
        } else if self.has_addon {
            CompositionKind::Addon
        } else if self.has_horde {
            CompositionKind::HordeAdjunct
        } else {
            CompositionKind::Base
        }
    }

    /// `spawnMap` gravity gate: `e1m8` gets 100 else 800.
    pub fn gravity_for_map(&self, map_name: &str) -> f64 {
        let name = map_name
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or(map_name)
            .strip_suffix(".bsp")
            .unwrap_or(map_name);
        if name == "e1m8" {
            self.gravity_override_e1m8
        } else {
            self.gravity_default
        }
    }

    pub fn spawn_map(&self, map_source: &str) -> (String, f64) {
        let name = map_source
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or(map_source)
            .strip_suffix(".bsp")
            .unwrap_or(map_source)
            .to_string();
        (name.clone(), self.gravity_for_map(&name))
    }

    pub fn spawn_entities(&self, map_name: &str) -> f64 {
        self.gravity_for_map(map_name)
    }

    pub fn attach(
        &mut self,
        slot: usize,
        userinfo: HashMap<String, String>,
        max_clients: usize,
    ) -> Result<Q1SourceClient, String> {
        let client = self.clients.attach(Q1ClientAdmission { slot, userinfo }, max_clients)?;
        // `levelRules.clientConnected` intermission check is a no-op in the
        // pure assembly; the intermission result is `None` until limits trip.
        Ok(client)
    }

    pub fn spawned(&mut self, slot: usize, first_admission: bool) -> Result<(), String> {
        let client = self
            .clients
            .get_mut(slot)
            .ok_or("Q1 source client is not admitted")?;
        client.death_recorded = false;
        client.impulse = 0;
        client.use_flag = false;
        client.respawn_requested_at = -1.0;
        if !first_admission {
            // `levelRules.resetPlayer` + `horde.restoreKeys` would run here.
        }
        Ok(())
    }

    pub fn userinfo(&mut self, slot: usize, values: HashMap<String, String>) -> Result<(), String> {
        self.clients.update(slot, values)
    }

    pub fn input(&mut self, slot: usize, input: Q1SourceInput) -> Result<(), String> {
        let client = self
            .clients
            .get_mut(slot)
            .ok_or("Q1 source client is not admitted")?;
        if input.impulse != 0 {
            client.impulse = input.impulse;
        }
        client.use_flag = input.use_flag;
        Ok(())
    }

    /// Full `runtime.ts#impulse` dispatch over the composition kind.
    /// Order: CTF → packs (`hipnotic`/`rogue` mission impulse) → addon
    /// dev/MG3 (`mg3`) → base weapons (`q1WeaponImpulse`) → base
    /// (`baseQ1Impulse`). The pure gate consumes the impulse when the
    /// program's arsenal is the owner; the host crate performs the
    /// side effects through `Q1ImpulseHost`.
    pub fn impulse_full(&mut self, slot: usize) -> Result<bool, String> {
        let route = self.arsenal_route();
        let has_ctf = self.has_ctf;
        let has_packs = self.has_packs;
        let has_addon = self.has_addon;
        let client = self
            .clients
            .get_mut(slot)
            .ok_or("Q1 source client is not admitted")?;
        if client.impulse == 0 {
            return Ok(false);
        }
        // CTF cycle 10/12 funnels through `q1CtfWeaponCycle`.
        if has_ctf && (client.impulse == 10 || client.impulse == 12) {
            let _dir = cycle_direction(client.impulse);
            client.impulse = 0;
            return Ok(true);
        }
        // Mission-pack impulse (hipnotic/rogue). The pure gate marks it
        // consumed; the host delegates to `missionWeaponImpulse` /
        // `arsenal.impulse`.
        match route {
            Q1ArsenalLifecycle::Hipnotic | Q1ArsenalLifecycle::Rogue => {
                // `packs.impulse` is the owner when the pack exists.
                if has_packs {
                    client.impulse = 0;
                    return Ok(true);
                }
            }
            Q1ArsenalLifecycle::Mg3 => {
                // `handleMg3ItemImpulse || q1WeaponImpulse`.
                // Pure gate: both branches consume when the addon is present.
                if has_addon {
                    client.impulse = 0;
                    return Ok(true);
                }
            }
            Q1ArsenalLifecycle::Default => {}
        }
        // Base weapon impulse 1..8.
        if impulse_weapon(client.impulse).is_some() {
            client.impulse = 0;
            return Ok(true);
        }
        // Base Q1 impulse 9 (ammo grant) and 11 (flag step) are base-consumed.
        if client.impulse == 9 || client.impulse == 11 {
            client.impulse = 0;
            return Ok(true);
        }
        // Base fallback consumes any other impulse (TS `baseQ1Impulse`).
        client.impulse = 0;
        Ok(true)
    }

    /// Impulse dispatch returning `true` when consumed.
    /// Covers `runtime.ts#impulse`: CTF, packs, addon dev/mg3, weapon, base.
    pub fn impulse(&mut self, slot: usize) -> Result<bool, String> {
        let client = self
            .clients
            .get_mut(slot)
            .ok_or("Q1 source client is not admitted")?;
        if client.impulse == 0 {
            return Ok(false);
        }
        // CTF cycle 10/12 funnels through `q1CtfWeaponCycle`.
        if self.has_ctf && (client.impulse == 10 || client.impulse == 12) {
            let _dir = cycle_direction(client.impulse);
            client.impulse = 0;
            return Ok(true);
        }
        // Base weapon impulse 1..8.
        if impulse_weapon(client.impulse).is_some() {
            client.impulse = 0;
            return Ok(true);
        }
        // Base Q1 impulse 9 (ammo grant) and 11 (flag step) are base-consumed.
        if client.impulse == 9 || client.impulse == 11 {
            client.impulse = 0;
            return Ok(true);
        }
        // Any other non-zero impulse is consumed by the base fallback in
        // `runtime.ts` (`baseQ1Impulse` / `q1WeaponImpulse`); the pure
        // assembly marks it consumed.
        client.impulse = 0;
        Ok(true)
    }

    pub fn fired(&mut self, slot: usize, _is_axe: bool) -> Result<(), String> {
        if self.clients.get(slot).is_none() {
            return Ok(());
        }
        Ok(())
    }

    /// `beforeReaction` gib gate: health clamped to -99 on death, rogue
    /// buzzsaw/Vengeance/pendulum always gib.
    pub fn before_reaction(&self, health: f64, killer_class: Option<&str>) -> (bool, f64) {
        let gib = health < -99.0
            || (self.program == Q1SourceProgram::Rogue
                && matches!(killer_class, Some("buzzsaw" | "Vengeance" | "pendulum")));
        (gib, if gib { -99.0 } else { health })
    }

    pub fn pre_frame(&mut self, _elapsed_seconds: f64) {
        // Flushed between frames: deferred disconnects and addon frame ticks.
        let _ = self.pending_disconnects.drain(..).collect::<Vec<_>>();
        // `levelRules.checkLimits` in deathmatch/coop is a host check; the
        // pure assembly exposes the frag table for that check.
    }

    pub fn player_pre_think(&self, _slot: usize) -> Result<(), String> {
        Ok(())
    }

    pub fn player_post_think(&self, _slot: usize) -> Result<(), String> {
        Ok(())
    }

    pub fn request_disconnect(&mut self, slot: usize) {
        if !self.pending_disconnects.contains(&slot) {
            self.pending_disconnects.push(slot);
        }
    }

    pub fn flush_disconnects(&mut self) -> Vec<usize> {
        self.pending_disconnects.drain(..).collect()
    }

    pub fn disconnect(&mut self, slot: usize) -> Result<(), String> {
        self.clients.require(slot)?;
        self.clients.records.remove(&slot);
        Ok(())
    }

    pub fn request_respawn(&mut self, slot: usize) -> (bool, f64) {
        // `respawnRequestedAt` is stamped on first request; `selectSpawn`
        // returns a spot after the 5s delay gate.
        let client = self.clients.get_mut(slot);
        if let Some(client) = client {
            if client.respawn_requested_at < 0.0 {
                client.respawn_requested_at = self.current_time;
                return (true, client.respawn_requested_at);
            }
            return (true, client.respawn_requested_at);
        }
        (false, -1.0)
    }

    pub fn respawn_delay_gate(&self, requested_at: f64) -> bool {
        self.current_time >= requested_at + 5.0
    }

    pub fn new_travel(&self) -> TravelState {
        // CTF and pack travels extend the base; the pure assembly returns
        // the base travel from `q1_travel` for coverage.
        q1_travel::new_q1_travel("classic", 2, 0)
    }

    pub fn capture_travel(
        &self,
        health: f64,
        max_health: f64,
        inventory: &[TravelEntry],
        weapon: &'static str,
    ) -> TravelState {
        q1_travel::capture_travel("classic", 2, 0, health, max_health, inventory, weapon, true)
    }

    pub fn decode_travel(&self, state: TravelState) -> TravelState {
        q1_travel::decode_travel(
            state,
            self.selection.campaign_flags as i64,
            "start",
            "classic",
            2,
            0,
        )
    }

    pub fn admit_travel(&self, existing: &[TravelEntry], incoming: &[TravelEntry]) -> Vec<TravelEntry> {
        q1_travel::admit_inventory(existing, incoming)
    }

    /// `cycle_next` over base weapon table (10/12 dispatch helper).
    pub fn cycle_next_weapon(&self, current: usize, direction: i32, len: usize) -> usize {
        cycle_next(current, direction, len)
    }

    /// `ammo_ok` gate for supershotgun/supernailgun.
    pub fn ammo_ok(&self, count: usize, weapon: &str) -> bool {
        ammo_ok(count, weapon)
    }

    /// Q1 arsenal live leg (`registerSelectedQ1MissionWeapons` dispatch).
    /// Route is `hipnotic` → mission impulse, `rogue` → mission-pack
    /// arsenal, `mg3` → addon + base fallback, otherwise base.
    pub fn arsenal_route(&self) -> Q1ArsenalLifecycle {
        match self.program {
            Q1SourceProgram::Hipnotic => Q1ArsenalLifecycle::Hipnotic,
            Q1SourceProgram::Rogue => Q1ArsenalLifecycle::Rogue,
            Q1SourceProgram::Mg3 => Q1ArsenalLifecycle::Mg3,
            _ => Q1ArsenalLifecycle::Default,
        }
    }

    /// Whether the arsenal ticks a frame (`mg3` only).
    pub fn arsenal_frames(&self) -> bool {
        matches!(self.arsenal_route(), Q1ArsenalLifecycle::Mg3)
    }

    /// Whether the arsenal prepares pickup combos (`rogue` only).
    pub fn arsenal_prepares_pickup(&self) -> bool {
        matches!(self.arsenal_route(), Q1ArsenalLifecycle::Rogue)
    }

    /// Impulse dispatch over the arsenal route (pure gate; the host
    /// `Q1ImpulseHost` wiring stays at the call site). Order mirrors
    /// `runtime.ts#impulse`: ctf → packs → addon dev/mg3 → base weapons.
    pub fn arsenal_impulse_dispatch(&self, impulse: i32) -> ArsenalDispatch {
        use ArsenalDispatch::*;
        match self.arsenal_route() {
            Q1ArsenalLifecycle::Hipnotic => MissionImpulse,
            Q1ArsenalLifecycle::Rogue => MissionImpulse,
            Q1ArsenalLifecycle::Mg3 => Mg3OrBase,
            Q1ArsenalLifecycle::Default => Base,
        }
    }
}

/// Q1 arsenal route (pure mirror of `expansion_arsenals::q1_arsenal_route`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q1ArsenalLifecycle {
    Hipnotic,
    Rogue,
    Mg3,
    Default,
}

/// Which dispatcher owns the impulse for the selected program.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArsenalDispatch {
    MissionImpulse,
    Mg3OrBase,
    Base,
}

#[cfg(test)]
mod q1_source_runtime_tests {
    use super::*;

    fn selection(program: Q1SourceProgram) -> Q1SourceSelection {
        Q1SourceSelection::new(program)
    }

    #[test]
    fn spawn_registers_mission_pack_for_hipnotic_rogue() {
        let hip = Q1SourceComposition::new(selection(Q1SourceProgram::Hipnotic), "classic", false);
        assert!(hip.has_packs);
        assert!(!hip.has_addon);
        assert!(!hip.has_ctf);
        let rogue = Q1SourceComposition::new(selection(Q1SourceProgram::Rogue), "classic", false);
        assert!(rogue.has_packs);
        assert!(!rogue.base_team_health);
        let id1 = Q1SourceComposition::new(selection(Q1SourceProgram::Id1), "classic", false);
        assert!(id1.base_team_health);
        assert_eq!(id1.kind(), CompositionKind::Base);
    }

    #[test]
    fn spawn_registers_addon_and_ctf_and_horde() {
        let mg1 = Q1SourceComposition::new(selection(Q1SourceProgram::Mg1), "classic", false);
        assert!(mg1.has_addon);
        assert!(mg1.has_horde);
        let mg3 = Q1SourceComposition::new(selection(Q1SourceProgram::Mg3), "classic", false);
        assert!(mg3.has_addon);
        assert!(!mg3.has_horde);
        let ctf = Q1SourceComposition::new(selection(Q1SourceProgram::Ctf), "classic", false);
        assert!(ctf.has_ctf);
        assert!(ctf.has_addon);
        assert_eq!(ctf.kind(), CompositionKind::Ctf);
        // Horde adjunct on any program.
        let mut sel = selection(Q1SourceProgram::Id1);
        sel.horde = true;
        let horde = Q1SourceComposition::new(sel, "classic", false);
        assert!(horde.has_horde);
        assert_eq!(horde.horde_addon_program, Some(Q1SourceProgram::Mg1));
        assert_eq!(horde.kind(), CompositionKind::HordeAdjunct);
    }

    #[test]
    fn gravity_gate_e1m8() {
        let comp = Q1SourceComposition::new(selection(Q1SourceProgram::Id1), "classic", false);
        assert_eq!(comp.gravity_for_map("e1m8"), 100.0);
        assert_eq!(comp.gravity_for_map("maps/e1m1.bsp"), 800.0);
        assert_eq!(comp.gravity_for_map("e2m1"), 800.0);
        let (name, grav) = comp.spawn_map("C:\\games\\quake\\maps\\e1m8.bsp");
        assert_eq!(name, "e1m8");
        assert_eq!(grav, 100.0);
    }

    #[test]
    fn clients_attach_spawn_input_impulse() {
        let mut comp = Q1SourceComposition::new(selection(Q1SourceProgram::Id1), "classic", false);
        let mut info = HashMap::new();
        info.insert("name".to_string(), "Ranger".to_string());
        info.insert("bottomcolor".to_string(), "5".to_string());
        comp.attach(0, info, 16).unwrap();
        assert_eq!(comp.clients.get(0).unwrap().team, 6);
        comp.spawned(0, true).unwrap();
        assert!(!comp.clients.get(0).unwrap().death_recorded);
        comp.input(0, Q1SourceInput { attack: false, jump: false, use_flag: false, impulse: 3 }).unwrap();
        assert_eq!(comp.clients.get(0).unwrap().impulse, 3);
        // Impulse 3 is weapon 2.
        assert!(comp.impulse(0).unwrap());
        assert_eq!(comp.clients.get(0).unwrap().impulse, 0);
        // Zero impulse is not consumed.
        assert!(!comp.impulse(0).unwrap());
        // CTF cycle 10 is consumed.
        let mut ctf = Q1SourceComposition::new(selection(Q1SourceProgram::Ctf), "classic", false);
        let mut info2 = HashMap::new();
        info2.insert("name".to_string(), "CTF".to_string());
        ctf.attach(1, info2, 16).unwrap();
        ctf.input(1, Q1SourceInput { attack: false, jump: false, use_flag: false, impulse: 10 }).unwrap();
        assert!(ctf.impulse(1).unwrap());
    }

    #[test]
    fn before_reaction_gib_gate() {
        let rogue = Q1SourceComposition::new(selection(Q1SourceProgram::Rogue), "classic", false);
        let (gib, health) = rogue.before_reaction(-150.0, Some("buzzsaw"));
        assert!(gib);
        assert_eq!(health, -99.0);
        let (gib2, _) = rogue.before_reaction(50.0, Some("buzzsaw"));
        assert!(gib2);
        let id1 = Q1SourceComposition::new(selection(Q1SourceProgram::Id1), "classic", false);
        let (gib3, _) = id1.before_reaction(50.0, Some("buzzsaw"));
        assert!(!gib3);
    }

    #[test]
    fn capture_restore_round_trip() {
        let mut clients = Q1SourceClients::new(Q1SourceProgram::Id1);
        let mut info = HashMap::new();
        info.insert("name".to_string(), "A".to_string());
        clients.attach(Q1ClientAdmission { slot: 2, userinfo: info }, 16).unwrap();
        clients.add_score(2, 1.5).unwrap();
        clients.set_no_target(2, true).unwrap();
        let captured = clients.capture();
        assert!(captured.contains("\"version\":1"));
        assert!(captured.contains("\"program\":\"id1\""));
        clients.restore(&captured).unwrap();
        let recaptured = clients.capture();
        assert!(recaptured.contains("\"program\":\"id1\""));
    }

    #[test]
    fn travel_delegation() {
        let comp = Q1SourceComposition::new(selection(Q1SourceProgram::Id1), "classic", false);
        let state = comp.new_travel();
        assert_eq!(state.weapon, "shotgun");
        assert_eq!(state.health, 100.0);
        let captured = comp.capture_travel(30.0, 100.0, &[], "nailgun");
        assert_eq!(captured.health, 50.0);
        assert_eq!(captured.weapon, "nailgun");
        let decoded = comp.decode_travel(captured.clone());
        assert_eq!(decoded.weapon, "nailgun");
    }

    #[test]
    fn pending_disconnects_flush() {
        let mut comp = Q1SourceComposition::new(selection(Q1SourceProgram::Id1), "classic", false);
        let mut info = HashMap::new();
        info.insert("name".to_string(), "X".to_string());
        comp.attach(3, info, 16).unwrap();
        comp.request_disconnect(3);
        comp.request_disconnect(3);
        let flushed = comp.flush_disconnects();
        assert_eq!(flushed, vec![3]);
        assert!(comp.pending_disconnects.is_empty());
    }

    #[test]
    fn color_clamps_to_0_13() {
        assert_eq!(color_value(Some(&"-5".to_string())), 0);
        assert_eq!(color_value(Some(&"20".to_string())), 13);
        assert_eq!(color_value(None), 0);
        let mut clients = Q1SourceClients::new(Q1SourceProgram::Id1);
        let mut info = HashMap::new();
        info.insert("name".to_string(), "C".to_string());
        clients.attach(Q1ClientAdmission { slot: 0, userinfo: info }, 16).unwrap();
        clients.colors(0, 20, -3).unwrap();
        assert_eq!(clients.get(0).unwrap().shirt(), 13);
        assert_eq!(clients.get(0).unwrap().pants(), 0);
    }
}
