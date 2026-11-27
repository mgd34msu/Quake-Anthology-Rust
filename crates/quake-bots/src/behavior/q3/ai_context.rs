// SPDX-License-Identifier: GPL-2.0-or-later
//! Game AI context types. Port of `bots/behavior/q3/ai-context.ts`
//! (`BotCvar` cells + `BotSnapshotEntity` + `GameAiContext`
//! composition shell; the borrowed game/library/host wiring,
//! state store, and observation restore remain staged).

use std::collections::HashMap;

use quake_persistence::save_value::SaveReader;

use crate::behavior::q3::ai_chat::GameAiChatState;
use crate::behavior::q3::ai_command::GameAiCommandState;
use crate::behavior::q3::ai_navigation::GameAiDeathmatchState;
use crate::behavior::q3::ai_team::GameAiTeamState;

pub struct BotCvar {
    pub name: Option<String>,
    pub value: String,
    pub numeric_value: f64,
    pub integer_value: i32,
    pub modification_count: i32,
}

impl BotCvar {
    pub fn update_from(&mut self, source: Option<(&str, f64, i32, i32)>) {
        let Some((value, numeric, integer, modification)) = source else {
            return;
        };
        if modification == self.modification_count {
            return;
        }
        let truncated = &value[..value.len().min(255)];
        self.value = truncated.to_string();
        self.numeric_value = numeric;
        self.integer_value = integer;
        self.modification_count = modification;
    }
    pub fn register(&mut self, name: &str, source: Option<(&str, f64, i32, i32)>) {
        self.name = Some(name.to_string());
        self.modification_count = -1;
        self.update_from(source);
    }
    pub fn write_integer(&mut self, value: f64) -> Result<(), String> {
        if !value.is_finite() || value.abs() > 9_007_199_254_740_991.0 {
            return Err("Bot cvar integer requires a safe integer".to_string());
        }
        self.integer_value = (value as i64) as i32;
        Ok(())
    }
    pub fn new() -> Self {
        BotCvar {
            name: None,
            value: String::new(),
            numeric_value: 0.0,
            integer_value: 0,
            modification_count: 0,
        }
    }

    pub fn capture_save_state(&self) -> serde_json::Value {
        serde_json::json!({
            "name": self.name,
            "value": self.value,
            "numericValue": self.numeric_value,
            "integerValue": self.integer_value,
            "modificationCount": self.modification_count,
        })
    }

    pub fn restore_save_state(&mut self, value: &serde_json::Value) -> Result<(), String> {
        let reader = SaveReader::with_path(value, "bot.cvar");
        let err = |e: quake_persistence::save_value::SaveFormatError| e.to_string();
        self.name = reader
            .field("name")
            .map_err(err)?
            .nullable(|cell| cell.string())
            .map_err(err)?;
        let cached_value = reader.field("value").map_err(err)?.string().map_err(err)?;
        if cached_value.len() > 255 {
            return Err("bot.cvar: cached cvar exceeds source storage".to_string());
        }
        self.value = cached_value;
        self.numeric_value = reader
            .field("numericValue")
            .map_err(err)?
            .number()
            .map_err(err)?;
        self.integer_value = reader
            .field("integerValue")
            .map_err(err)?
            .integer(0)
            .map_err(err)? as i32;
        self.modification_count = reader
            .field("modificationCount")
            .map_err(err)?
            .integer(i32::MIN as i64)
            .map_err(err)? as i32;
        Ok(())
    }
}

fn resolve_next(id: Option<usize>, extent: usize) -> Option<usize> {
    id.filter(|id| *id < extent)
}

/// Snapshot entity probe result. Port of `BotSnapshotEntity` from
/// `bots/behavior/q3/ai-context.ts`: the next sequence (or `-1` when
/// the host reports no entity) plus a detached copy of the entity
/// state (zero state when absent).
#[derive(Clone, Debug, PartialEq)]
pub struct BotSnapshotEntity {
    pub next_sequence: i32,
    pub state: crate::behavior::q3::game_host::EntityState,
}

impl BotSnapshotEntity {
    /// `GameAiContext.getSnapshotEntity` assembly: `entity_num` is
    /// the host's `getSnapshotEntity(client, sequence)` result and
    /// `state` the `getEntityState(entity_num)` lookup (`None` when
    /// absent). A `-1` host result yields `next_sequence: -1` with a
    /// zero state; otherwise the sequence advances with 32-bit
    /// wrapping (`| 0`).
    pub fn from_lookup(
        entity_num: i32,
        sequence: i32,
        state: Option<crate::behavior::q3::game_host::EntityState>,
    ) -> Self {
        let zero = crate::behavior::q3::game_host::EntityState {
            e_type: 0,
            modelindex: 0,
            weapon: 0,
        };
        if entity_num == -1 {
            return BotSnapshotEntity {
                next_sequence: -1,
                state: zero,
            };
        }
        BotSnapshotEntity {
            next_sequence: sequence.wrapping_add(1),
            state: state.unwrap_or(zero),
        }
    }
}

/// Source server traps bound to the real server slots,
/// reliable ring, and current map. Port of `GameAiHost` from
/// `bots/behavior/q3/ai-context.ts`: the borrowed navigation and
/// BSP entity table plus the sink/query callbacks the AI frame
/// drives (`pointContents`, snapshot lookup, console drain,
/// usercmd emission, console insertion, spawn check, map load).
/// Query methods take `&self`; sink methods take `&mut self`
/// (mirrors `BotFrameHost`/`LifecycleHost` in `ai_main.rs`).
pub trait GameAiHost {
    /// `host.navigation.ready` (TS `navigation` field).
    fn navigation_ready(&self) -> bool;
    /// `host.bspEntities`.
    fn bsp_entities(&self) -> &crate::behavior::library::bsp_entities::AasBspEntities;
    /// `host.pointContents(point)`.
    fn point_contents(&self, point: quake_contracts::math::Vec3) -> i32;
    /// `host.getSnapshotEntity(client, sequence)`: entity number
    /// or `-1` when the snapshot carries no entity.
    fn get_snapshot_entity(&self, client: i32, sequence: i32) -> i32;
    /// `host.getConsoleMessage(client)`: next queued message or
    /// `None` when the reliable ring is empty.
    fn get_console_message(&mut self, client: i32) -> Option<String>;
    /// `host.userCommand(client, command)`.
    fn user_command(
        &mut self,
        client: i32,
        command: &crate::behavior::q3::ai_input::InputUserCommand,
    );
    /// `host.insertConsoleCommand(text)`.
    fn insert_console_command(&mut self, text: &str);
    /// `host.checkBotSpawn()`.
    fn check_bot_spawn(&mut self);
    /// `host.loadMap(name)`: map-load result (`library.loadMap`).
    fn load_map(&mut self, name: &str) -> i32;
}

/// Per-game AI ownership shell. Port of `GameAiContext` from
/// `bots/behavior/q3/ai-context.ts`: scalar cells plus the four
/// composed sub-states. The borrowed `game`/`library`/`host`,
/// `BotStateStore`, and `BotEntityObservations` remain staged,
/// so capture/restore covers the pure sections only.
pub struct GameAiContext {
    pub library: crate::behavior::q3::library::BotLibrary,
    pub states: crate::behavior::q3::ai_state::BotStateStore,
    pub deathmatch: GameAiDeathmatchState,
    pub team: GameAiTeamState,
    pub chat: GameAiChatState,
    pub command: GameAiCommandState,
    pub node_switches: Vec<String>,
    pub observations: crate::behavior::q3::observations::BotEntityObservations,
    pub time: f64,
    pub regular_update_time: f64,
    pub num_bots: i32,
    pub configstrings: std::collections::HashMap<usize, String>,
    /// `options.cvars.infoString(ServerInfo)`: the \`-separated
    /// server info (mapname lives here).
    pub server_info: String,
    pub random: std::rc::Rc<std::cell::RefCell<crate::behavior::rerelease::rng::Xorshift32>>,
    pub interbreed: bool,
    pub interbreed_match_count: i32,
    pub cvars: HashMap<String, BotCvar>,
}

impl GameAiContext {
    pub fn new() -> Self {
        GameAiContext {
            library: crate::behavior::q3::library::BotLibrary::new_inert(),
            states: crate::behavior::q3::ai_state::BotStateStore::new(),
            deathmatch: GameAiDeathmatchState::new(),
            team: GameAiTeamState::new(),
            chat: GameAiChatState::new(),
            command: GameAiCommandState::new(),
            node_switches: Vec::new(),
            observations: crate::behavior::q3::observations::BotEntityObservations::new(1024),
            time: 0.0,
            regular_update_time: 0.0,
            num_bots: 0,
            configstrings: std::collections::HashMap::new(),
            server_info: String::new(),
            random: std::rc::Rc::new(std::cell::RefCell::new(
                crate::behavior::rerelease::rng::Xorshift32::new(1),
            )),
            interbreed: false,
            interbreed_match_count: 0,
            cvars: HashMap::new(),
        }
    }

    pub fn with_library(mut self, library: crate::behavior::q3::library::BotLibrary) -> Self {
        self.library = library;
        self
    }

    /// `context.random()`: TS reads the game RNG (`game.random.random()`).
    pub fn random(&self) -> f64 {
        self.random.borrow_mut().next_f64()
    }

    /// The `sv_maxclients` cvar integer value (0 when absent).
    pub fn sv_maxclients(&self) -> i32 {
        self.cvars
            .get("sv_maxclients")
            .map(|c| c.integer_value)
            .unwrap_or(0)
    }

    /// Raw truncated user-info for a client (`CS_PLAYERS + client`, 1023).
    pub fn client_info(&self, client: i32) -> String {
        let truncated: String = self
            .configstrings
            .get(&(crate::behavior::q3::ai_team::CS_PLAYERS as usize + client as usize))
            .cloned()
            .unwrap_or_default()
            .chars()
            .take(1023)
            .collect();
        truncated
    }

    pub fn game_type(&self) -> i32 {
        self.deathmatch.gametype
    }

    pub fn max_clients(&self) -> i32 {
        self.deathmatch.maxclients
    }

    pub fn cvar(&mut self, name: &str) -> &mut BotCvar {
        self.cvars
            .entry(name.to_string())
            .or_insert_with(BotCvar::new)
    }

    pub fn capture_save_state(&self) -> serde_json::Value {
        let goal = |value: &crate::behavior::q3::ai_state::BotGoalState| {
            serde_json::json!({
                "origin": { "x": value.origin.x, "y": value.origin.y, "z": value.origin.z },
                "area": value.area,
                "mins": { "x": value.mins.x, "y": value.mins.y, "z": value.mins.z },
                "maxs": { "x": value.maxs.x, "y": value.maxs.y, "z": value.maxs.z },
                "entity": value.entity,
                "number": value.number,
                "flags": value.flags,
                "itemInfo": value.item_info,
            })
        };
        serde_json::json!({
            "time": self.time,
            "states": self.states.capture_save_state(),
            "observations": self.observations.capture_save_state(),
            "regularUpdateTime": self.regular_update_time,
            "numBots": self.num_bots,
            "interbreed": self.interbreed,
            "interbreedMatchCount": self.interbreed_match_count,
            "nodeSwitches": self.node_switches,
            "cvars": self.cvars.iter().map(|(name, cell)| serde_json::json!({ "name": name, "state": cell.capture_save_state() })).collect::<Vec<_>>(),
            "deathmatch": {
                "gametype": self.deathmatch.gametype,
                "maxclients": self.deathmatch.maxclients,
                "lastTeleportTime": self.deathmatch.last_teleport_time,
                "maxBspModelIndex": self.deathmatch.max_bsp_model_index,
                "alternateRoutesSetup": self.deathmatch.alternate_routes_setup,
                "ctfRedFlag": goal(&self.deathmatch.ctf_red_flag),
                "ctfBlueFlag": goal(&self.deathmatch.ctf_blue_flag),
                "ctfNeutralFlag": goal(&self.deathmatch.ctf_neutral_flag),
                "redObelisk": goal(&self.deathmatch.red_obelisk),
                "blueObelisk": goal(&self.deathmatch.blue_obelisk),
                "neutralObelisk": goal(&self.deathmatch.neutral_obelisk),
                "lastTeleportOrigin": { "x": self.deathmatch.last_teleport_origin.x, "y": self.deathmatch.last_teleport_origin.y, "z": self.deathmatch.last_teleport_origin.z },
                "waypoints": self.deathmatch.waypoints.iter().map(|point| serde_json::json!({
                    "inuse": point.in_use,
                    "name": point.name,
                    "goal": goal(&point.goal),
                    "next": point.next,
                    "prev": point.prev,
                })).collect::<Vec<_>>(),
                "freeWaypoints": self.deathmatch.free_waypoints,
            },
            "team": {
                "numTeamMatesMaxClients": self.team.num_team_mates_max_clients,
                "sortTeamMatesMaxClients": self.team.sort_team_mates_max_clients,
                "teamOrdersMaxClients": self.team.team_orders_max_clients,
                "clientFromNameMaxClients": self.team.client_from_name_max_clients,
                "clientOnSameTeamFromNameMaxClients": self.team.client_on_same_team_from_name_max_clients,
                "taskPreferences": self.team.task_preferences.iter().map(|p| serde_json::json!({ "name": p.name, "preference": p.preference })).collect::<Vec<_>>(),
            },
            "chat": self.chat.max_clients.iter().map(|(name, value)| serde_json::json!({ "name": name, "value": value })).collect::<Vec<_>>(),
            "command": {
                "notLeader": self.command.not_leader,
                "maxClients": self.command.max_clients.iter().map(|(name, value)| serde_json::json!({ "name": name, "value": value })).collect::<Vec<_>>(),
            },
        })
    }

    pub fn restore_save_state(&mut self, value: &serde_json::Value) -> Result<(), String> {
        let reader = SaveReader::with_path(value, "bot.context");
        let err = |e: quake_persistence::save_value::SaveFormatError| e.to_string();
        let number = |name: &str| reader.field(name).map_err(err)?.number().map_err(err);
        let integer = |name: &str| -> Result<i32, String> {
            Ok(reader
                .field(name)
                .map_err(err)?
                .integer(i32::MIN as i64)
                .map_err(err)? as i32)
        };
        let boolean = |name: &str| reader.field(name).map_err(err)?.boolean().map_err(err);
        let vector = |cell: &SaveReader| -> Result<(f64, f64, f64), String> {
            Ok((
                cell.field("x").map_err(err)?.number().map_err(err)?,
                cell.field("y").map_err(err)?.number().map_err(err)?,
                cell.field("z").map_err(err)?.number().map_err(err)?,
            ))
        };
        let goal =
            |field: &SaveReader| -> Result<crate::behavior::q3::ai_state::BotGoalState, String> {
                let origin = vector(&field.field("origin").map_err(err)?)?;
                let mins = vector(&field.field("mins").map_err(err)?)?;
                let maxs = vector(&field.field("maxs").map_err(err)?)?;
                Ok(crate::behavior::q3::ai_state::BotGoalState {
                    origin: quake_contracts::math::Vec3 {
                        x: origin.0 as f32,
                        y: origin.1 as f32,
                        z: origin.2 as f32,
                    },
                    area: field
                        .field("area")
                        .map_err(err)?
                        .integer(i32::MIN as i64)
                        .map_err(err)? as i32,
                    mins: quake_contracts::math::Vec3 {
                        x: mins.0 as f32,
                        y: mins.1 as f32,
                        z: mins.2 as f32,
                    },
                    maxs: quake_contracts::math::Vec3 {
                        x: maxs.0 as f32,
                        y: maxs.1 as f32,
                        z: maxs.2 as f32,
                    },
                    entity: field
                        .field("entity")
                        .map_err(err)?
                        .integer(i32::MIN as i64)
                        .map_err(err)? as i32,
                    number: field
                        .field("number")
                        .map_err(err)?
                        .integer(i32::MIN as i64)
                        .map_err(err)? as i32,
                    flags: field
                        .field("flags")
                        .map_err(err)?
                        .integer(i32::MIN as i64)
                        .map_err(err)? as i32,
                    item_info: field
                        .field("itemInfo")
                        .map_err(err)?
                        .integer(i32::MIN as i64)
                        .map_err(err)? as i32,
                })
            };
        let dm = reader.field("deathmatch").map_err(err)?;
        let team = reader.field("team").map_err(err)?;
        // Waypoints: strict extent (TS: incorrect waypoint heap extent).
        let waypoints_reader = dm.field("waypoints").map_err(err)?;
        let waypoints_raw = waypoints_reader
            .raw()
            .and_then(|v| v.as_array())
            .ok_or_else(|| "bot.context: expected waypoint array".to_string())?
            .to_vec();
        if waypoints_raw.len() != self.deathmatch.waypoints.len() {
            return Err("bot.context: incorrect waypoint heap extent".to_string());
        }
        let mut points: Vec<(bool, String, Option<usize>, Option<usize>)> = Vec::new();
        let mut goals: Vec<crate::behavior::q3::ai_state::BotGoalState> = Vec::new();
        for item in &waypoints_raw {
            let cell = SaveReader::with_path(item, "bot.context.deathmatch.waypoints");
            points.push((
                cell.field("inuse").map_err(err)?.boolean().map_err(err)?,
                cell.field("name").map_err(err)?.string().map_err(err)?,
                cell.field("next")
                    .map_err(err)?
                    .nullable(|id| id.integer(0))
                    .map_err(err)?
                    .map(|id| id as usize),
                cell.field("prev")
                    .map_err(err)?
                    .nullable(|id| id.integer(0))
                    .map_err(err)?
                    .map(|id| id as usize),
            ));
            goals.push(goal(&cell.field("goal").map_err(err)?)?);
        }
        for (index, point) in points.into_iter().enumerate() {
            let extent = self.deathmatch.waypoints.len();
            let next = resolve_next(point.2, extent);
            let prev = resolve_next(point.3, extent);
            let target = &mut self.deathmatch.waypoints[index];
            target.in_use = point.0;
            target.name = point.1.clone();
            target.goal = goals[index];
            target.next = next;
            target.prev = prev;
        }
        self.time = number("time")?;
        self.states.restore_save_state(
            reader
                .field("states")
                .map_err(err)?
                .raw()
                .ok_or_else(|| "bot.context: missing states".to_string())?,
        )?;
        self.observations.restore_save_state(
            reader
                .field("observations")
                .map_err(err)?
                .raw()
                .ok_or_else(|| "bot.context: missing observations".to_string())?,
            &|number, generation| (number, Some(generation)),
        )?;
        self.regular_update_time = number("regularUpdateTime")?;
        self.num_bots = integer("numBots")?;
        self.interbreed = boolean("interbreed")?;
        self.interbreed_match_count = integer("interbreedMatchCount")?;

        let dm_number = |name: &str| dm.field(name).map_err(err)?.number().map_err(err);
        let dm_integer = |name: &str| -> Result<i32, String> {
            Ok(dm
                .field(name)
                .map_err(err)?
                .integer(i32::MIN as i64)
                .map_err(err)? as i32)
        };
        let dm_boolean = |name: &str| dm.field(name).map_err(err)?.boolean().map_err(err);
        self.deathmatch.free_waypoints = resolve_next(
            dm.field("freeWaypoints")
                .map_err(err)?
                .nullable(|id| id.integer(0))
                .map_err(err)?
                .map(|id| id as usize),
            self.deathmatch.waypoints.len(),
        );
        self.deathmatch.gametype = dm_integer("gametype")?;
        self.deathmatch.maxclients = dm_integer("maxclients")?;
        self.deathmatch.last_teleport_time = dm_number("lastTeleportTime")?;
        self.deathmatch.max_bsp_model_index = dm_integer("maxBspModelIndex")?;
        self.deathmatch.alternate_routes_setup = dm_boolean("alternateRoutesSetup")?;
        self.deathmatch.ctf_red_flag = goal(&dm.field("ctfRedFlag").map_err(err)?)?;
        self.deathmatch.ctf_blue_flag = goal(&dm.field("ctfBlueFlag").map_err(err)?)?;
        self.deathmatch.ctf_neutral_flag = goal(&dm.field("ctfNeutralFlag").map_err(err)?)?;
        self.deathmatch.red_obelisk = goal(&dm.field("redObelisk").map_err(err)?)?;
        self.deathmatch.blue_obelisk = goal(&dm.field("blueObelisk").map_err(err)?)?;
        self.deathmatch.neutral_obelisk = goal(&dm.field("neutralObelisk").map_err(err)?)?;
        let teleport = vector(&dm.field("lastTeleportOrigin").map_err(err)?)?;
        self.deathmatch.last_teleport_origin = quake_contracts::math::Vec3 {
            x: teleport.0 as f32,
            y: teleport.1 as f32,
            z: teleport.2 as f32,
        };

        let team_integer = |name: &str| -> Result<i32, String> {
            Ok(team
                .field(name)
                .map_err(err)?
                .integer(i32::MIN as i64)
                .map_err(err)? as i32)
        };
        self.team.num_team_mates_max_clients = team_integer("numTeamMatesMaxClients")?;
        self.team.sort_team_mates_max_clients = team_integer("sortTeamMatesMaxClients")?;
        self.team.team_orders_max_clients = team_integer("teamOrdersMaxClients")?;
        self.team.client_from_name_max_clients = team_integer("clientFromNameMaxClients")?;
        self.team.client_on_same_team_from_name_max_clients =
            team_integer("clientOnSameTeamFromNameMaxClients")?;
        let preferences = team
            .field("taskPreferences")
            .map_err(err)?
            .list(|cell| {
                Ok((
                    cell.field("name")?.string()?,
                    cell.field("preference")?.integer(i32::MIN as i64)? as i32,
                ))
            })
            .map_err(err)?;
        if preferences.len() != self.team.task_preferences.len() {
            return Err("bot.context: incorrect team preference extent".to_string());
        }
        self.team.task_preferences = preferences
            .into_iter()
            .map(
                |(name, preference)| crate::behavior::q3::ai_team::TaskPreference {
                    name,
                    preference,
                },
            )
            .collect();

        let restore_map =
            |target: &mut HashMap<String, i32>, cell: &SaveReader| -> Result<(), String> {
                target.clear();
                for entry in cell
                    .list(|entry| {
                        Ok((
                            entry.field("name")?.string()?,
                            entry.field("value")?.integer(i32::MIN as i64)? as i32,
                        ))
                    })
                    .map_err(err)?
                {
                    if target.contains_key(&entry.0) {
                        return Err("bot.context: duplicate cached cell".to_string());
                    }
                    target.insert(entry.0, entry.1);
                }
                Ok(())
            };
        restore_map(
            &mut self.chat.max_clients,
            &reader.field("chat").map_err(err)?,
        )?;
        restore_map(
            &mut self.command.max_clients,
            &reader
                .field("command")
                .map_err(err)?
                .field("maxClients")
                .map_err(err)?,
        )?;
        let leaders = reader
            .field("command")
            .map_err(err)?
            .field("notLeader")
            .map_err(err)?
            .list(|cell| cell.boolean())
            .map_err(err)?;
        if leaders.len() != self.command.not_leader.len() {
            return Err("bot.context: incorrect leader cell extent".to_string());
        }
        self.command.not_leader = leaders;
        self.node_switches = reader
            .field("nodeSwitches")
            .map_err(err)?
            .list(|cell| cell.string())
            .map_err(err)?;
        self.cvars.clear();
        for entry in reader
            .field("cvars")
            .map_err(err)?
            .list(|cell| {
                Ok((
                    cell.field("name")?.string()?,
                    cell.field("state")?.raw().cloned().ok_or_else(|| {
                        quake_persistence::save_value::SaveFormatError {
                            path: "bot.context.cvars".to_string(),
                            message: "missing cvar state".to_string(),
                        }
                    })?,
                ))
            })
            .map_err(err)?
        {
            if self.cvars.contains_key(&entry.0) {
                return Err("bot.context: duplicate bot cvar".to_string());
            }
            let mut cell = BotCvar::new();
            cell.restore_save_state(&entry.1)?;
            self.cvars.insert(entry.0, cell);
        }
        Ok(())
    }
}

/// `botResetState`: reset one bot's decision state via the
/// caller-visible lifecycle host.
pub fn bot_reset_state(
    host: &mut impl crate::behavior::q3::ai_main::LifecycleHost,
    state: &mut crate::behavior::q3::ai_state::BotState,
) {
    crate::behavior::q3::ai_main::reset_state(host, state);
}
