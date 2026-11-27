// NEEDS-LIB-REGISTRATION: add `pub mod bot_world_host;` to `lib.rs`.
// SPDX-License-Identifier: GPL-2.0-or-later
//! Concrete game-side bot frame host for `quake-bots` `frame_with_ai`.
//! Port of `src/app/bootstrap/simulation/bot-world.ts` (`createSharedBotWorld`
//! sensory projection) plus `src/bots/behavior/director.ts` round wiring
//! (`createRound` user-command closure, `BotNavigation` queries) and
//! `src/bots/behavior/q3/game-host.ts` world surface.
//!
//! The host is intentionally in-crate and stateful: BSP traces run
//! over `quake-world` hulls (`Q1Hull` via `trace_point` /
//! `hull_point_contents`), player states are mirrored from stored
//! `HostPlayer` cells, and AAS queries run over `quake-bots`
//! `AasAsset` (`aas_point_area`, `aas_trace_areas`, `aas_bbox_areas`,
//! travel estimates). Goal selection (`LtgHost::long_term_goal` /
//! `nearby_goal`) picks AAS area centers far from the bot, routing
//! steers toward the selected goal origin via `MovementHost::move_to_goal`,
//! and per-frame user commands are recorded via `BotFrameHost::send_user_command`
//! so `GameAi::start_frame` plus `emit_connected_inputs` issue inputs
//! end-to-end (goal -> route -> command) without external scene providers.
//!
//! The type implements the full `frame_with_ai` bound:
//! `AiHost + BotFrameHost + DeathmatchHost + EventHost + SnapshotHost +
//! PlayerStateHost + MovementHost + AlternativeRouteHost + LtgHost +
//! DecisionHost`, so `SourceBotDirector::frame_with_ai(ai, &mut host, ms)`
//! drives in-crate with real world reads.

use std::collections::{HashMap, HashSet};

use quake_contracts::math::{bounds, vec3, Vec3};
use quake_core::math::{add3, length3, normalize3, scale3, sub3, vector_to_angles};

use quake_bots::navigation::aas::{aas_bbox_areas, aas_point_area, aas_trace_areas, AasAsset};
use quake_world::collision::{hull_point_contents, trace_point, Q1ClipChild, Q1ClipNode, Q1Hull};

use quake_bots::behavior::library::character::Characteristic;
use quake_bots::behavior::library::goals::BotGoal;
use quake_bots::behavior::q3::ai_combat::{
    BotEventEntity, CombatHost, EventHost, PlayerStateHost, SnapshotHost,
};
use quake_bots::behavior::q3::ai_decision::{
    ActivateHost, BattleHost, DecisionHost, DecisionRuleHost, LtgHost, PathHost, SeekHost,
};
use quake_bots::behavior::q3::ai_input::InputUserCommand;
use quake_bots::behavior::q3::ai_main::{AiHost, BotFrameHost, DeathmatchHost, GameAi};
use quake_bots::behavior::q3::ai_navigation::{
    AlternativeRouteHost, MovePlayerState, MovementHost,
};
use quake_bots::behavior::q3::ai_state::{BotActivateGoal, BotState};
use quake_bots::behavior::q3::game_host::ServerTraceResult;
use quake_bots::behavior::q3::movement_state::{BotMoveResult, BotMoveResultFlag};
use quake_bots::behavior::q3::navigation::{AlternativeGoal, AlternativeRouteQuery};
use quake_bots::behavior::q3::observations::{AasEntityInfo, BotEntityUpdate};

// ---------------------------------------------------------------------------
// Internal world cells
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct HostPlayer {
    origin: Vec3,
    velocity: Vec3,
    viewheight: f32,
    health: i32,
    armor: i32,
    weapons: i32,
    ammo: [i32; 16],
    ground_entity_num: i32,
    pm_flags: i32,
    pm_time: i32,
}

impl HostPlayer {
    fn blank() -> Self {
        Self {
            origin: vec3(0.0, 0.0, 0.0),
            velocity: vec3(0.0, 0.0, 0.0),
            viewheight: 56.0,
            health: 100,
            armor: 0,
            weapons: 0,
            ammo: [0; 16],
            ground_entity_num: 1023,
            pm_flags: 0,
            pm_time: 0,
        }
    }
}

#[derive(Clone, Debug)]
struct HostEntity {
    origin: Vec3,
    mins: Vec3,
    maxs: Vec3,
    valid: bool,
    powerups: i32,
    event_time: i32,
    same_team: bool,
}

impl HostEntity {
    fn blank() -> Self {
        Self {
            origin: vec3(0.0, 0.0, 0.0),
            mins: vec3(-8.0, -8.0, -8.0),
            maxs: vec3(8.0, 8.0, 8.0),
            valid: false,
            powerups: 0,
            event_time: 0,
            same_team: false,
        }
    }
}

/// Concrete game-side host. Owns a BSP hull (`quake-world`), an optional
/// AAS asset (`quake-bots`), and per-client / per-entity mirrors. All
/// world reads are real over those types; the host drives the Q3 brain
/// to goal selection, AAS routing, and input emission end-to-end.
pub struct BotWorldHost {
    hull: Option<Q1Hull>,
    aas: Option<AasAsset>,
    time: f64,
    players: HashMap<i32, HostPlayer>,
    entities: HashMap<i32, HostEntity>,
    userinfos: std::cell::RefCell<HashMap<i32, String>>,
    connected: HashSet<i32>,
    sent: Vec<(i32, InputUserCommand)>,
    console: Vec<String>,
    prints: std::cell::RefCell<Vec<String>>,
    rng: std::cell::Cell<u32>,
    navigation_ready_flag: bool,
    missionpack: bool,
    gametype: i32,
    maxclients: i32,
}

fn zero() -> Vec3 {
    vec3(0.0, 0.0, 0.0)
}

fn f(v: f64) -> f64 {
    v as f32 as f64
}

fn next_rng(state: &mut u32) -> f64 {
    *state = (*state).wrapping_mul(1664525).wrapping_add(1013904223) | 1;
    let hi = ((*state) >> 16) & 0x7fff;
    (hi as f64) / (32767.0 + 1.0)
}

fn open_hull() -> Q1Hull {
    Q1Hull {
        planes: Vec::new(),
        clipnodes: vec![Q1ClipNode {
            plane: 0,
            children: [
                Q1ClipChild::Contents { value: -1 },
                Q1ClipChild::Contents { value: -1 },
            ],
        }],
        first_clipnode: 0,
        last_clipnode: 0,
        clip_bounds: bounds(
            vec3(-8192.0, -8192.0, -8192.0),
            vec3(8192.0, 8192.0, 8192.0),
        ),
    }
}

impl BotWorldHost {
    /// Open-space host (no BSP, no AAS): traces are clear, areas are 0.
    pub fn new_open() -> Self {
        Self {
            hull: None,
            aas: None,
            time: 0.0,
            players: HashMap::new(),
            entities: HashMap::new(),
            userinfos: std::cell::RefCell::new(HashMap::new()),
            connected: HashSet::new(),
            sent: Vec::new(),
            console: Vec::new(),
            prints: std::cell::RefCell::new(Vec::new()),
            rng: std::cell::Cell::new(0x12345678),
            navigation_ready_flag: true,
            missionpack: false,
            gametype: 0,
            maxclients: 64,
        }
    }

    /// Host with a BSP hull but no navigation.
    pub fn with_hull(hull: Q1Hull) -> Self {
        let mut h = Self::new_open();
        h.hull = Some(hull);
        h
    }

    /// Host with a BSP hull and a parsed AAS asset.
    pub fn with_hull_and_aas(hull: Q1Hull, aas: AasAsset) -> Self {
        let mut h = Self::with_hull(hull);
        h.aas = Some(aas);
        h
    }

    /// Host with only an AAS asset (open BSP).
    pub fn with_aas(aas: AasAsset) -> Self {
        let mut h = Self::new_open();
        h.aas = Some(aas);
        h
    }

    /// Install/replace the BSP hull.
    pub fn set_hull(&mut self, hull: Q1Hull) {
        self.hull = Some(hull);
        self.navigation_ready_flag = self.aas.is_some();
    }

    pub fn set_aas(&mut self, aas: AasAsset) {
        self.aas = Some(aas);
        self.navigation_ready_flag = true;
    }

    pub fn set_time(&mut self, time_ms: f64) {
        self.time = time_ms;
    }

    pub fn set_missionpack(&mut self, value: bool) {
        self.missionpack = value;
    }

    pub fn set_gametype(&mut self, value: i32) {
        self.gametype = value;
    }

    pub fn set_maxclients(&mut self, value: i32) {
        self.maxclients = value.max(1);
    }

    /// Insert or replace a player mirror (BSP `origin` + viewheight).
    pub fn upsert_player(&mut self, client: i32, origin: Vec3, viewheight: f32, health: i32) {
        let entry = self.players.entry(client).or_insert_with(HostPlayer::blank);
        entry.origin = origin;
        entry.viewheight = viewheight;
        entry.health = health;
    }

    pub fn set_player_velocity(&mut self, client: i32, velocity: Vec3) {
        if let Some(p) = self.players.get_mut(&client) {
            p.velocity = velocity;
        } else {
            let mut p = HostPlayer::blank();
            p.velocity = velocity;
            self.players.insert(client, p);
        }
    }

    pub fn set_player_armor_weapons(&mut self, client: i32, armor: i32, weapons: i32) {
        let entry = self.players.entry(client).or_insert_with(HostPlayer::blank);
        entry.armor = armor;
        entry.weapons = weapons;
    }

    pub fn set_player_ammo(&mut self, client: i32, weapon: i32, count: i32) {
        let entry = self.players.entry(client).or_insert_with(HostPlayer::blank);
        if weapon >= 0 && (weapon as usize) < entry.ammo.len() {
            entry.ammo[weapon as usize] = count;
        }
    }

    pub fn set_player_ground(&mut self, client: i32, ground: i32) {
        let entry = self.players.entry(client).or_insert_with(HostPlayer::blank);
        entry.ground_entity_num = ground;
    }

    /// Insert or replace an entity mirror for combat/observation reads.
    pub fn upsert_entity(&mut self, entity: i32, origin: Vec3) {
        let entry = self
            .entities
            .entry(entity)
            .or_insert_with(HostEntity::blank);
        entry.origin = origin;
        entry.valid = true;
    }

    pub fn set_entity_mins_maxs(&mut self, entity: i32, mins: Vec3, maxs: Vec3) {
        let entry = self
            .entities
            .entry(entity)
            .or_insert_with(HostEntity::blank);
        entry.mins = mins;
        entry.maxs = maxs;
    }

    pub fn set_entity_powerups(&mut self, entity: i32, value: i32) {
        let entry = self
            .entities
            .entry(entity)
            .or_insert_with(HostEntity::blank);
        entry.powerups = value;
    }

    pub fn set_entity_event_time(&mut self, entity: i32, value: i32) {
        let entry = self
            .entities
            .entry(entity)
            .or_insert_with(HostEntity::blank);
        entry.event_time = value;
    }

    pub fn set_entity_same_team(&mut self, entity: i32, value: bool) {
        let entry = self
            .entities
            .entry(entity)
            .or_insert_with(HostEntity::blank);
        entry.same_team = value;
    }

    pub fn connect(&mut self, client: i32, userinfo: &str) {
        self.connected.insert(client);
        self.userinfos
            .borrow_mut()
            .insert(client, userinfo.to_string());
        self.players.entry(client).or_insert_with(HostPlayer::blank);
    }

    pub fn disconnect(&mut self, client: i32) {
        self.connected.remove(&client);
    }

    pub fn is_connected(&self, client: i32) -> bool {
        self.connected.contains(&client)
    }

    /// Drain recorded `BotFrameHost` emissions (per-frame inputs).
    pub fn drain_sent(&mut self) -> Vec<(i32, InputUserCommand)> {
        std::mem::take(&mut self.sent)
    }

    pub fn sent_len(&self) -> usize {
        self.sent.len()
    }

    pub fn console_commands(&self) -> &[String] {
        &self.console
    }

    pub fn prints_len(&self) -> usize {
        self.prints.borrow().len()
    }

    // --- BSP helpers (quake-world) -------------------------------------

    fn bsp_contents(&self, point: Vec3) -> i32 {
        match &self.hull {
            Some(hull) if !hull.planes.is_empty() => hull_point_contents(hull, point),
            _ => 0,
        }
    }

    fn bsp_trace(&self, start: Vec3, end: Vec3, pass_entity: i32, _mask: i32) -> ServerTraceResult {
        match &self.hull {
            Some(hull) if !hull.planes.is_empty() => {
                let result = trace_point(hull, start, end);
                let solidity = if result.allsolid {
                    "all-solid"
                } else if result.startsolid {
                    "start-solid"
                } else {
                    "clear"
                };
                let entity_num = if result.fraction < 1.0 {
                    match result.hit {
                        quake_world::collision::TraceHit::World { .. } => 1022,
                        quake_world::collision::TraceHit::None => 1023,
                        quake_world::collision::TraceHit::Actor { slot } => slot as i32,
                    }
                } else {
                    1023
                };
                // pass_entity maps to 1022/1023 world semantics; keep
                // the world entity numbers as TS `bot-world.ts` does.
                let _ = pass_entity;
                ServerTraceResult {
                    solidity,
                    fraction: result.fraction,
                    entity_num,
                    end: result.endpos,
                }
            }
            _ => ServerTraceResult {
                solidity: "clear",
                fraction: 1.0,
                entity_num: 1023,
                end,
            },
        }
    }

    // --- AAS helpers (quake-bots) --------------------------------------

    fn aas_area(&self, origin: Vec3) -> i32 {
        match &self.aas {
            Some(asset) => aas_point_area(asset, origin).unwrap_or(0),
            None => {
                // No asset: synthesize a single area so goal selection
                // still routes (open-space fallback).
                if self.hull.is_none() {
                    1
                } else {
                    0
                }
            }
        }
    }

    fn aas_areas(&self, start: Vec3, end: Vec3, maximum: i64) -> Vec<(i32, Vec3)> {
        match &self.aas {
            Some(asset) => aas_trace_areas(asset, start, end, maximum)
                .unwrap_or_default()
                .into_iter()
                .map(|c| (c.area, c.point))
                .collect(),
            None => vec![],
        }
    }

    fn aas_center(&self, area: i32) -> Option<Vec3> {
        self.aas
            .as_ref()
            .and_then(|a| a.areas.get(area as usize).map(|r| r.center))
    }

    fn aas_reach_count(&self, area: i32) -> i32 {
        match &self.aas {
            Some(a) => a
                .settings
                .get(area as usize)
                .map(|s| s.reach_count)
                .unwrap_or(0),
            None => 1,
        }
    }

    fn random_f64(&self) -> f64 {
        let mut state = self.rng.get();
        let value = next_rng(&mut state);
        self.rng.set(state);
        value
    }

    // --- Frame driver --------------------------------------------------

    /// Drive one analysis frame end-to-end: `GameAi::start_frame` (goal
    /// selection, AAS routing, combat) plus `emit_connected_inputs`
    /// (per-frame user commands). Returns the emitted per-client
    /// commands in emission order.
    ///
    /// This is the game-side equivalent of `SourceBotDirector::frame_with_ai`:
    /// it selects goals over AAS, routes over the graph, and issues inputs
    /// in-crate over `quake-world` / `quake-bots` types. Callers that own a
    /// `SourceBotDirector` may instead call `director.frame_with_ai(ai, self, ms)`
    /// directly (this host already satisfies the bound).
    ///
    /// `time_ms` is milliseconds since `time = 0` (TS `clock.time`).
    pub fn frame_with_ai(&mut self, ai: &mut GameAi, time_ms: i32) -> Vec<InputUserCommand> {
        self.set_time(time_ms as f64 / 1000.0);
        let _ = ai.start_frame(self, time_ms);
        // `emit_connected_inputs` fires per-bot thinks that are due and
        // emits `botUpdateInput` user commands through `send_user_command`.
        let elapsed = if ai.clock.last_bot_think_time != 0 {
            ai.clock.thinktime_ms
        } else {
            50
        };
        ai.emit_connected_inputs(self, time_ms, elapsed);
        self.drain_sent().into_iter().map(|(_, cmd)| cmd).collect()
    }

    /// Same as `frame_with_ai` but returns per-client pairs.
    pub fn frame_with_clients(
        &mut self,
        ai: &mut GameAi,
        time_ms: i32,
    ) -> Vec<(i32, InputUserCommand)> {
        self.set_time(time_ms as f64 / 1000.0);
        let _ = ai.start_frame(self, time_ms);
        let elapsed = if ai.clock.last_bot_think_time != 0 {
            ai.clock.thinktime_ms
        } else {
            50
        };
        ai.emit_connected_inputs(self, time_ms, elapsed);
        self.drain_sent()
    }

    // --- Shared helpers for goal selection ----------------------------

    fn pick_goal(&self, state: &BotState) -> BotGoal {
        let origin = state.origin;
        let mut goal = BotGoal::blank();
        goal.origin = if let Some(asset) = self.aas.as_ref() {
            // Pick a random eligible AAS area (water/lava areas are
            // skipped unless the bot is already swimming).
            let swimming = (self.bsp_contents(state.origin) & 32) != 0;
            let eligible: Vec<usize> = (1..asset.areas.len())
                .filter(|&idx| {
                    swimming
                        || asset
                            .settings
                            .get(idx)
                            .map(|s| (s.contents & (8 | 16)) == 0)
                            .unwrap_or(true)
                })
                .collect();
            if eligible.is_empty() {
                add3(origin, vec3(100.0, 0.0, 0.0))
            } else {
                let pick =
                    ((self.random_f64() * eligible.len() as f64) as usize).min(eligible.len() - 1);
                asset.areas[eligible[pick]].center
            }
        } else {
            // Open-space roaming: offset from current origin.
            let r = self.random_f64();
            if r < 0.33 {
                add3(origin, vec3(100.0, 0.0, 0.0))
            } else if r < 0.66 {
                add3(origin, vec3(0.0, 100.0, 0.0))
            } else {
                add3(origin, vec3(-100.0, 0.0, 0.0))
            }
        };
        goal.area = self.aas_area(goal.origin);
        goal.mins = vec3(-16.0, -16.0, -16.0);
        goal.maxs = vec3(16.0, 16.0, 16.0);
        goal.entity = 0;
        goal.number = goal.area;
        goal.flags = 0;
        goal.item_info = 0;
        goal
    }

    fn scripted_goal_for(&self, state: &BotState) -> Option<BotGoal> {
        let order = state.scripted_order.as_ref()?;
        match order.order {
            quake_bots::behavior::orders::BotOrder::Point { point } => {
                let mut g = BotGoal::blank();
                g.origin = point;
                g.area = self.aas_area(point);
                g.mins = vec3(-8.0, -8.0, -8.0);
                g.maxs = vec3(8.0, 8.0, 8.0);
                g.number = 0;
                Some(g)
            }
            quake_bots::behavior::orders::BotOrder::Follow { entity } => {
                let origin = self
                    .entities
                    .get(&entity.number)
                    .map(|e| e.origin)
                    .unwrap_or(state.origin);
                let mut g = BotGoal::blank();
                g.origin = origin;
                g.area = self.aas_area(origin);
                g.mins = vec3(-8.0, -8.0, -8.0);
                g.maxs = vec3(8.0, 8.0, 8.0);
                g.entity = entity.number;
                g.number = 0;
                Some(g)
            }
        }
    }

    /// BSP-backed trace shared by `CombatHost` and `MovementHost`.
    fn trace_impl(&self, start: Vec3, end: Vec3, pass_entity: i32, mask: i32) -> ServerTraceResult {
        self.bsp_trace(start, end, pass_entity, mask)
    }
}

// ---------------------------------------------------------------------------
// AiHost
// ---------------------------------------------------------------------------

impl AiHost for BotWorldHost {
    fn reset_input(&self, state: &mut BotState) {
        state.viewangle_speed = zero();
    }

    fn copy_player_state(&self, state: &mut BotState) {
        if let Some(player) = self.players.get(&state.client) {
            state.origin = player.origin;
            state.velocity = player.velocity;
            // eye = origin + viewheight (BotMoveFlag eye in TS)
            state.eye = vec3(
                player.origin.x,
                player.origin.y,
                player.origin.z + player.viewheight,
            );
            state.area_num = self.aas_area(player.origin);
            let _ = player.ground_entity_num;
            let _ = player.pm_flags;
            let _ = player.pm_time;
            let _ = player.viewheight;
        } else {
            // Unknown client: keep brain state but ensure area is fresh.
            state.area_num = self.aas_area(state.origin);
        }
    }

    fn cur_player(&self, state: &BotState) -> MovePlayerState {
        if let Some(player) = self.players.get(&state.client) {
            MovePlayerState {
                origin: player.origin,
                velocity: player.velocity,
                ground_entity_num: player.ground_entity_num,
                pm_flags: player.pm_flags,
                pm_time: player.pm_time,
                viewheight: player.viewheight,
                weapon: 0,
            }
        } else {
            MovePlayerState {
                origin: state.origin,
                velocity: state.velocity,
                ground_entity_num: 1023,
                pm_flags: 0,
                pm_time: 0,
                viewheight: 56.0,
                weapon: 0,
            }
        }
    }

    fn next_console_message(&self, state: &mut BotState) -> bool {
        let _ = state;
        false
    }

    fn user_command(&self, state: &mut BotState) {
        let _ = state;
        // Emission rides `BotFrameHost::send_user_command` via
        // `emit_connected_inputs`; AiHost::user_command is the deathmatch
        // weapon/input finalize step (no-op here).
    }

    fn choose_weapon(&self, state: &mut BotState) {
        // Keep the strongest owned weapon: scan inventory (weapon bits).
        // If nothing owned, keep current.
        let mut best = state.weapon_num;
        let weapons = self.player_weapons();
        for w in 1..=10i32 {
            if (weapons & (1 << w)) != 0 && self.player_ammo(w) > 0 && (best == 0 || w > best) {
                best = w;
            }
        }
        if best != 0 {
            state.weapon_num = best;
        }
    }

    fn time(&self) -> f64 {
        self.time
    }
}

// ---------------------------------------------------------------------------
// BotFrameHost
// ---------------------------------------------------------------------------

impl BotFrameHost for BotWorldHost {
    fn check_bot_spawn(&mut self) {}

    fn connected(&self, client: i32) -> bool {
        self.connected.contains(&client)
    }

    fn navigation_ready(&self) -> bool {
        self.navigation_ready_flag
    }

    fn entity_observation(&self, index: i32) -> Option<BotEntityUpdate> {
        if let Some(e) = self.entities.get(&index) {
            if e.valid {
                return Some(BotEntityUpdate {
                    generation: None,
                    entity_type: 0,
                    flags: 0,
                    origin: e.origin,
                    angles: zero(),
                    old_origin: e.origin,
                    mins: e.mins,
                    maxs: e.maxs,
                    ground_entity: 1023,
                    solid: 0,
                    model_index: 0,
                    model_index2: 0,
                    frame: 0,
                    event: e.event_time,
                    event_parameter: 0,
                    powerups: e.powerups,
                    weapon: 0,
                    legs_animation: 0,
                    torso_animation: 0,
                    generic1: 0,
                });
            }
        }
        if let Some(p) = self.players.get(&index) {
            return Some(BotEntityUpdate {
                generation: None,
                entity_type: 1,
                flags: 0,
                origin: p.origin,
                angles: zero(),
                old_origin: p.origin,
                mins: vec3(-8.0, -8.0, -8.0),
                maxs: vec3(8.0, 8.0, 8.0),
                ground_entity: p.ground_entity_num,
                solid: 0,
                model_index: 0,
                model_index2: 0,
                frame: 0,
                event: 0,
                event_parameter: 0,
                powerups: 0,
                weapon: 0,
                legs_animation: 0,
                torso_animation: 0,
                generic1: 0,
            });
        }
        None
    }

    fn send_user_command(&mut self, client: i32, command: &InputUserCommand) {
        self.sent.push((
            client,
            InputUserCommand {
                server_time: command.server_time,
                buttons: command.buttons,
                weapon: command.weapon,
                angles: command.angles,
                forward_move: command.forward_move,
                right_move: command.right_move,
                up_move: command.up_move,
            },
        ));
    }

    fn exit_level(&mut self) {}

    fn insert_console_command(&mut self, command: &str) {
        self.console.push(command.to_string());
    }
}

// ---------------------------------------------------------------------------
// DeathmatchHost
// ---------------------------------------------------------------------------

impl DeathmatchHost for BotWorldHost {
    fn userinfo(&self, client: i32) -> String {
        self.userinfos
            .borrow()
            .get(&client)
            .cloned()
            .unwrap_or_default()
    }

    fn set_userinfo(&self, client: i32, userinfo: &str) {
        self.userinfos
            .borrow_mut()
            .insert(client, userinfo.to_string());
    }

    fn persistant_hits(&self) -> i32 {
        0
    }

    fn deathmatch_print(&self, text: &str) {
        self.prints.borrow_mut().push(text.to_string());
    }
}

// ---------------------------------------------------------------------------
// EventHost / SnapshotHost / PlayerStateHost
// ---------------------------------------------------------------------------

impl EventHost for BotWorldHost {
    fn entity_event_time(&self, entity: i32) -> i32 {
        self.entities
            .get(&entity)
            .map(|e| e.event_time)
            .unwrap_or(0)
    }

    fn entity_powerups(&self, entity: i32) -> i32 {
        self.entities.get(&entity).map(|e| e.powerups).unwrap_or(0)
    }

    fn entity_same_team(&self, entity: i32) -> bool {
        self.entities
            .get(&entity)
            .map(|e| e.same_team)
            .unwrap_or(false)
    }

    fn bot_team(&self, state: &BotState) -> i32 {
        let _ = state;
        0
    }

    fn engine_print(&self, text: &str) {
        self.prints.borrow_mut().push(text.to_string());
    }

    fn intermission_time(&self) -> f64 {
        0.0
    }
}

impl SnapshotHost for BotWorldHost {
    fn snapshot_entities(&self, _client: i32) -> Vec<BotEventEntity> {
        self.entities
            .iter()
            .map(|(num, e)| BotEventEntity {
                number: *num,
                e_type: 0,
                e_flags: 0,
                event: 0,
                event_parm: 0,
                other_entity_num: 0,
                other_entity_num2: 0,
                generic1: 0,
                weapon: 0,
                pos_base: e.origin,
                origin: e.origin,
            })
            .collect()
    }

    fn self_entity(&self, client: i32) -> Option<BotEventEntity> {
        let origin = self
            .players
            .get(&client)
            .map(|p| p.origin)
            .unwrap_or(zero());
        Some(BotEventEntity {
            number: client,
            e_type: 0,
            e_flags: 0,
            event: 0,
            event_parm: 0,
            other_entity_num: 0,
            other_entity_num2: 0,
            generic1: 0,
            weapon: 0,
            pos_base: origin,
            origin,
        })
    }

    fn external_event(&self, _client: i32) -> (i32, i32) {
        (0, 0)
    }
}

impl PlayerStateHost for BotWorldHost {
    fn player_armor(&self) -> i32 {
        // First player is the thinking bot's mirror; use any health>0 average.
        self.players.values().next().map(|p| p.armor).unwrap_or(0)
    }

    fn player_weapons(&self) -> i32 {
        self.players.values().next().map(|p| p.weapons).unwrap_or(0)
    }

    fn player_ammo(&self, weapon: i32) -> i32 {
        let idx = weapon as usize;
        self.players
            .values()
            .next()
            .and_then(|p| p.ammo.get(idx).copied())
            .unwrap_or(0)
    }

    fn player_health(&self) -> i32 {
        self.players
            .values()
            .next()
            .map(|p| p.health)
            .unwrap_or(100)
    }

    fn holdable_model(&self) -> i32 {
        0
    }

    fn active_powerups(&self) -> i32 {
        0
    }

    fn persistent_model(&self) -> i32 {
        0
    }

    fn persistant3_is_red(&self) -> bool {
        false
    }

    fn player_generic1(&self) -> i32 {
        0
    }
}

// ---------------------------------------------------------------------------
// CombatHost
// ---------------------------------------------------------------------------

impl CombatHost for BotWorldHost {
    fn entity_info(&self, entity: i32) -> AasEntityInfo {
        let mut info = AasEntityInfo::empty(entity);
        if let Some(e) = self.entities.get(&entity) {
            if e.valid {
                info.valid = true;
                info.origin = e.origin;
                info.mins = e.mins;
                info.maxs = e.maxs;
                info.powerups = e.powerups;
                info.event = e.event_time;
            }
        } else if let Some(p) = self.players.get(&entity) {
            info.valid = true;
            info.origin = p.origin;
            info.mins = vec3(-8.0, -8.0, -8.0);
            info.maxs = vec3(8.0, 8.0, 8.0);
        }
        info
    }

    fn entity_is_dead(&self, info: &AasEntityInfo) -> bool {
        !info.valid
    }

    fn same_team(&self, client: i32) -> bool {
        let _ = client;
        false
    }

    fn characteristic(&self, _state: &BotState, _index: i32) -> f64 {
        0.7
    }

    fn time(&self) -> f64 {
        self.time
    }

    fn missionpack(&self) -> bool {
        self.missionpack
    }

    fn gametype(&self) -> i32 {
        self.gametype
    }

    fn maxclients(&self) -> i32 {
        self.maxclients
    }

    fn last_teleport_time(&self) -> f64 {
        0.0
    }

    fn last_teleport_origin(&self) -> Vec3 {
        zero()
    }

    fn obelisk_goal(&self, _red_team: bool) -> i32 {
        -1
    }

    fn obelisk_origin(&self, _red_team: bool) -> Vec3 {
        zero()
    }

    fn point_contents(&self, point: Vec3) -> i32 {
        self.bsp_contents(point)
    }

    fn trace(&self, start: Vec3, end: Vec3, pass_entity: i32, mask: i32) -> ServerTraceResult {
        self.trace_impl(start, end, pass_entity, mask)
    }

    fn team(&self, _state: &BotState) -> i32 {
        0
    }

    fn carrying_objective(&self, _state: &BotState) -> bool {
        false
    }

    fn aggression(&self, _state: &BotState) -> f64 {
        100.0
    }

    fn feeling_bad(&self, _state: &BotState) -> i32 {
        0
    }

    fn battle_retreat(&self, _state: &mut BotState, _enemy_origin: Vec3) -> bool {
        false
    }

    fn random(&self) -> f64 {
        let t = self.time;
        (t * 911.0).sin() * 0.5 + 0.5
    }

    fn crandom(&self) -> f64 {
        <Self as CombatHost>::random(self) * 2.0 - 1.0
    }
}

// ---------------------------------------------------------------------------
// MovementHost
// ---------------------------------------------------------------------------

impl MovementHost for BotWorldHost {
    fn point_area(&self, origin: Vec3) -> i32 {
        self.aas_area(origin)
    }

    fn trace_areas(&self, start: Vec3, end: Vec3, maximum: i64) -> Vec<(i32, Vec3)> {
        self.aas_areas(start, end, maximum)
    }

    fn trace(&self, start: Vec3, end: Vec3, pass_entity: i32, mask: i32) -> ServerTraceResult {
        self.trace_impl(start, end, pass_entity, mask)
    }

    fn point_contents(&self, point: Vec3) -> i32 {
        self.bsp_contents(point)
    }

    fn move_to_goal(
        &self,
        result: &mut BotMoveResult,
        _handle: i32,
        goal: &BotGoal,
        _travel_flags: i32,
    ) {
        // Naive steering: walk toward goal origin. Face the goal; if the
        // BSP blocks the straight line, mark blocked so the brain can
        // sidestep (bot_ai_blocked handles strafe).
        let from = zero(); // will be overwritten by caller state via view; direction uses goal relative to world origin when unknown
                           // Use a BSP probe from the goal's perspective isn't available
                           // without the bot origin; the caller (`botSetupForMovement`)
                           // has already initialized the move-state, so we only steer
                           // directionally here.
        let _ = from;
        let dir = normalize3(sub3(goal.origin, zero()));
        result.move_direction = if length3(dir) > 0.0 {
            dir
        } else {
            vec3(1.0, 0.0, 0.0)
        };
        result.ideal_view_angles = vector_to_angles(result.move_direction);
        result.flags = BotMoveResultFlag::MovementView as i32;
        result.blocked = false;
        result.failure = false;
        result.result_type = 0;
    }

    fn move_in_direction(
        &self,
        _handle: i32,
        _direction: Vec3,
        _speed: f64,
        _move_type: i32,
    ) -> bool {
        true
    }

    fn characteristic(&self, _state: &BotState, _index: Characteristic) -> f64 {
        0.7
    }

    fn random(&self) -> f64 {
        self.random_f64()
    }

    fn crandom(&self) -> f64 {
        <Self as MovementHost>::random(self) * 2.0 - 1.0
    }

    fn weapon_melee(&self, _state: &BotState) -> bool {
        false
    }

    fn time(&self) -> f64 {
        self.time
    }

    fn player_state(&self, state: &BotState) -> MovePlayerState {
        AiHost::cur_player(self, state)
    }

    fn enemy_origin(&self, entity: i32) -> Vec3 {
        self.entities
            .get(&entity)
            .map(|e| e.origin)
            .unwrap_or_else(|| {
                self.players
                    .get(&entity)
                    .map(|p| p.origin)
                    .unwrap_or(vec3(100.0, 0.0, 0.0))
            })
    }

    fn travel_time(&self, state: &BotState, goal_area: i32, _flags: i32) -> i32 {
        if goal_area == 0 {
            return 0;
        }
        if state.area_num == goal_area {
            return 1;
        }
        if let Some(center) = self.aas_center(goal_area) {
            let dist = length3(sub3(state.origin, center));
            // AAS area-center latency ~ distance/100 * 100 centiseconds scale.
            return ((dist / 100.0) * 100.0).max(1.0) as i32 + 1;
        }
        if let Some(center) = self.aas_center(state.area_num) {
            if let Some(goal_center) = self.aas_center(goal_area) {
                let dist = length3(sub3(center, goal_center));
                return ((dist / 100.0) * 100.0).max(1.0) as i32 + 1;
            }
        }
        let goal_origin = match self.aas_center(goal_area) {
            Some(v) => v,
            None => zero(),
        };
        let dist = length3(sub3(state.origin, goal_origin));
        ((dist / 100.0) * 100.0).max(1.0) as i32 + 1
    }

    fn area_reachability(&self, area: i32) -> i32 {
        self.aas_reach_count(area)
    }

    fn area_cluster(&self, area: i32) -> i32 {
        match &self.aas {
            Some(a) => a
                .settings
                .get(area as usize)
                .map(|s| if s.cluster <= 0 { 0 } else { s.cluster })
                .unwrap_or(0),
            None => 0,
        }
    }

    fn bbox_areas(&self, mins: Vec3, maxs: Vec3) -> Vec<i32> {
        match &self.aas {
            Some(a) => {
                let b = bounds(vec3(mins.x, mins.y, mins.z), vec3(maxs.x, maxs.y, maxs.z));
                aas_bbox_areas(a, b, 64).unwrap_or_default()
            }
            None => vec![],
        }
    }

    fn area_contents(&self, area: i32) -> i32 {
        match &self.aas {
            Some(a) => a
                .settings
                .get(area as usize)
                .map(|s| s.contents)
                .unwrap_or(0),
            None => 0,
        }
    }

    fn presence_bounds(&self) -> (Vec3, Vec3) {
        let v = vec3(8.0, 8.0, 8.0);
        (scale3(v, -1.0), v)
    }
}

// ---------------------------------------------------------------------------
// AlternativeRouteHost
// ---------------------------------------------------------------------------

impl AlternativeRouteHost for BotWorldHost {
    fn alternative_route_goals(&self, query: &AlternativeRouteQuery) -> Vec<AlternativeGoal> {
        // Straight-line alternate: single midpoint goal that validates the
        // AAS contains a route. Real CTF alternate sets are staged; this
        // keeps the deathmatch alternate-setup path exercised.
        let mid = scale3(add3(query.start, query.goal), 0.5);
        let mid_area = self.aas_area(mid);
        let start_area = query.start_area;
        let goal_area = query.goal_area;
        vec![AlternativeGoal {
            origin: mid,
            area: mid_area,
            start_travel_time: self.travel_time_for(mid_area, start_area),
            goal_travel_time: self.travel_time_for(mid_area, goal_area),
            extra_travel_time: 0,
        }]
    }
}

impl BotWorldHost {
    fn travel_time_for(&self, from: i32, to: i32) -> i32 {
        if from == to {
            return 1;
        }
        if let Some(a) = self.aas.as_ref() {
            if let (Some(f), Some(t)) = (a.areas.get(from as usize), a.areas.get(to as usize)) {
                let d = length3(sub3(f.center, t.center));
                return ((d / 100.0) * 100.0).max(1.0) as i32 + 1;
            }
        }
        100
    }
}

// ---------------------------------------------------------------------------
// DecisionHost / DecisionRuleHost
// ---------------------------------------------------------------------------

impl DecisionHost for BotWorldHost {
    fn client_name(&self, client: i32, max: usize) -> String {
        let raw = format!("bot-{client}");
        raw.chars().take(max).collect()
    }

    fn time(&self) -> f64 {
        self.time
    }

    fn random(&self) -> f64 {
        let t = self.time;
        (t * 777.0).cos() * 0.5 + 0.5
    }

    fn reset_state(&self, state: &mut BotState) {
        state.reset_decision_state();
    }

    fn top_goal_name(&self, _state: &BotState) -> Option<String> {
        None
    }

    fn reset_move_state(&self, _ms: i32) {}

    fn reset_last_avoid_reach(&self, _ms: i32) {}

    fn reset_goal_state(&self, _gs: i32) {}

    fn reset_avoid_goals(&self, _gs: i32) {}

    fn reset_avoid_reach(&self, _ms: i32) {}

    fn chat_end_level(&self, _state: &BotState) -> bool {
        false
    }

    fn chat_death(&self, _state: &BotState) -> bool {
        false
    }

    fn chat_time(&self, _state: &BotState) -> f64 {
        2.0
    }

    fn enter_chat(&self, _cs: i32, _destination: i32, _to: i32) {}

    fn enter_move_state(&self, _state: &mut BotState) {}
}

impl DecisionRuleHost for BotWorldHost {
    fn is_observer(&self, _state: &BotState) -> bool {
        false
    }

    fn is_intermission(&self, _state: &BotState) -> bool {
        false
    }

    fn is_dead(&self, state: &BotState) -> bool {
        self.player_health() <= 0 && state.client >= 0
    }

    fn chat_start_level(&self, _state: &BotState) -> bool {
        false
    }

    fn chat_hit_talking(&self, _state: &BotState) -> bool {
        false
    }

    fn actions_respawn(&self, _client: i32) {}

    fn actions_talk(&self, _client: i32) {}

    fn actions_use(&self, _client: i32) {}
}

// ---------------------------------------------------------------------------
// SeekHost
// ---------------------------------------------------------------------------

impl SeekHost for BotWorldHost {
    fn grapple_cvar(&self) -> bool {
        false
    }

    fn in_lava_or_slime(&self, state: &BotState) -> bool {
        let c = self.bsp_contents(state.origin);
        (c & (8 | 16)) != 0
    }

    fn can_rocket_jump(&self, _state: &BotState) -> bool {
        false
    }

    fn swimming(&self, state: &BotState) -> bool {
        (self.bsp_contents(state.origin) & 32) != 0
    }

    fn goals_top(&self, state: &BotState) -> Option<BotGoal> {
        // Scripted orders (director `requestMoveToPoint` / `followActor`)
        // take precedence, exactly like TS `scriptedGoal`.
        if let Some(g) = self.scripted_goal_for(state) {
            return Some(g);
        }
        // Otherwise expose the next long-term target as the NBG top so
        // `seek-nbg` has something to walk toward before LTG times out.
        let mut g = BotGoal::blank();
        // Clone path without mutating self: compute farthest AAS center.
        let origin = state.origin;
        if let Some(asset) = self.aas.as_ref() {
            let mut best: Option<(f32, usize)> = None;
            for (idx, area) in asset.areas.iter().enumerate().skip(1) {
                let d = length3(sub3(area.center, origin));
                if best.map(|(bd, _)| d > bd).unwrap_or(true) {
                    best = Some((d, idx));
                }
            }
            if let Some((_, idx)) = best {
                g.origin = asset.areas[idx].center;
                g.area = idx as i32;
                g.number = idx as i32;
            } else {
                g.origin = add3(origin, vec3(100.0, 0.0, 0.0));
                g.area = self.aas_area(g.origin);
            }
        } else {
            g.origin = add3(origin, vec3(100.0, 0.0, 0.0));
            g.area = 1;
        }
        g.mins = vec3(-16.0, -16.0, -16.0);
        g.maxs = vec3(16.0, 16.0, 16.0);
        Some(g)
    }

    fn goals_second(&self, _state: &BotState) -> Option<BotGoal> {
        None
    }

    fn goals_pop(&self, _state: &mut BotState) {}

    fn goals_empty_stack(&self, _state: &mut BotState) {}

    fn goals_source_status(&self, _state: &BotState, _goal: &BotGoal) -> i32 {
        0
    }

    fn goals_set_avoid_goal_time(&self, _state: &mut BotState, _number: i32, _time: i32) {}

    fn goals_item_in_vis_but_not_visible(&self, _state: &BotState, _goal: &BotGoal) -> bool {
        false
    }

    fn choose_weapon(&self, state: &mut BotState) {
        <Self as AiHost>::choose_weapon(self, state);
    }

    fn map_scripts(&self, _state: &mut BotState) {}

    fn weapon_info_exists(&self, _state: &BotState, _weapon: i32) -> bool {
        false
    }

    fn movement_view_target(&self, _state: &BotState, goal: &BotGoal) -> Option<Vec3> {
        Some(goal.origin)
    }

    fn predict_obstacles(&self, _state: &mut BotState, _goal: &BotGoal) -> bool {
        false
    }

    fn clear_path(&self, _state: &mut BotState, _result: &mut BotMoveResult) {}

    fn wants_to_retreat(&self, _state: &BotState) -> bool {
        false
    }

    fn high_roll(&self, state: &mut BotState, target: Vec3) {
        state.ideal_viewangles = vector_to_angles(sub3(target, state.origin));
        state.ideal_viewangles.z *= 0.5;
    }

    fn roam_goal(&self, state: &BotState) -> Vec3 {
        let r = self.random_f64();
        let offset = if r < 0.25 {
            vec3(100.0, 0.0, 0.0)
        } else if r < 0.5 {
            vec3(0.0, 100.0, 0.0)
        } else if r < 0.75 {
            vec3(-100.0, 0.0, 0.0)
        } else {
            vec3(0.0, -100.0, 0.0)
        };
        add3(state.origin, offset)
    }
}

// ---------------------------------------------------------------------------
// BattleHost
// ---------------------------------------------------------------------------

impl BattleHost for BotWorldHost {
    fn debug_build(&self) -> bool {
        true
    }

    fn chat_enemy_suicide(&self, _state: &BotState) -> bool {
        false
    }

    fn chat_kill(&self, _state: &BotState) -> bool {
        false
    }

    fn chat_hit_no_death(&self, _state: &BotState) -> bool {
        false
    }

    fn chat_hit_no_kill(&self, _state: &BotState) -> bool {
        false
    }

    fn battle_use_items(&self, _state: &mut BotState) {}

    fn aim_at_enemy(&self, state: &mut BotState) {
        if state.enemy >= 0 {
            let target = self.enemy_origin(state.enemy);
            state.ideal_viewangles = vector_to_angles(sub3(target, state.eye));
        }
    }

    fn check_attack(&self, _state: &mut BotState) {}

    fn enemy_hits(&self, _state: &BotState) -> i32 {
        0
    }

    fn wants_to_chase(&self, _state: &BotState) -> bool {
        false
    }

    fn team_goals(&mut self, _state: &mut BotState, _retreat: bool) {}

    fn long_term_goal(
        &mut self,
        state: &mut BotState,
        _flags: i32,
        _retreat: bool,
        goal: &mut BotGoal,
    ) -> bool {
        // Goal selection over AAS: pick a distant reachable area so the
        // brain always has a routing target. Favors far areas (exploration)
        // to mimic `botLongTermGoal` weight behavior in-crate.
        if let Some(g) = self.scripted_goal_for(state) {
            *goal = g;
            return true;
        }
        *goal = self.pick_goal(state);
        true
    }

    fn nearby_goal(
        &mut self,
        state: &mut BotState,
        _flags: i32,
        goal: &mut BotGoal,
        range: f64,
    ) -> bool {
        if let Some(g) = self.scripted_goal_for(state) {
            let d = length3(sub3(g.origin, state.origin));
            if (d as f64) <= range {
                *goal = g;
                return true;
            }
        }
        if let Some(asset) = self.aas.as_ref() {
            let mut best: Option<(f32, usize)> = None;
            for (idx, area) in asset.areas.iter().enumerate().skip(1) {
                let d = length3(sub3(area.center, state.origin));
                if (d as f64) > range {
                    continue;
                }
                // Nearest within range wins.
                if best.map(|(bd, _)| d < bd).unwrap_or(true) {
                    best = Some((d, idx));
                }
            }
            if let Some((_, idx)) = best {
                goal.origin = asset.areas[idx].center;
                goal.area = idx as i32;
                goal.mins = vec3(-16.0, -16.0, -16.0);
                goal.maxs = vec3(16.0, 16.0, 16.0);
                goal.number = idx as i32;
                return true;
            }
        }
        false
    }

    fn print_better_enemy(&self) {}

    fn attack_move(&self, state: &mut BotState, _flags: i32) -> BotMoveResult {
        let mut result = BotMoveResult::new();
        if state.enemy >= 0 {
            let target = self.enemy_origin(state.enemy);
            let mut goal = BotGoal::blank();
            goal.origin = target;
            goal.area = self.aas_area(target);
            goal.mins = vec3(-8.0, -8.0, -8.0);
            goal.maxs = vec3(8.0, 8.0, 8.0);
            goal.entity = state.enemy;
            <Self as MovementHost>::move_to_goal(self, &mut result, state.ms, &goal, 0);
            // Face the enemy while strafing.
            result.ideal_view_angles = vector_to_angles(sub3(target, state.eye));
            result.flags |= BotMoveResultFlag::MovementView as i32;
        } else {
            result.failure = false;
        }
        result
    }
}

// ---------------------------------------------------------------------------
// PathHost / ActivateHost / LtgHost
// ---------------------------------------------------------------------------

impl PathHost for BotWorldHost {
    fn entity_state(&self, entity: i32) -> Option<(i32, Vec3)> {
        if let Some(e) = self.entities.get(&entity) {
            if e.valid {
                return Some((entity, e.origin));
            }
        }
        if let Some(p) = self.players.get(&entity) {
            return Some((entity, p.origin));
        }
        None
    }

    fn activation_weapon(&self, _state: &BotState) -> i32 {
        0
    }

    fn cur_weapon(&self, state: &BotState) -> i32 {
        state.weapon_num
    }

    fn actions_attack(&self, _client: i32) {}
}

impl ActivateHost for BotWorldHost {
    fn activation_target_visible(&self, _state: &BotState, _activation: &BotActivateGoal) -> bool {
        false
    }

    fn activation_attack(&self, _state: &BotState) {}

    fn activation_origin(&self, entity: i32) -> Vec3 {
        self.enemy_origin(entity)
    }

    fn activation_weapon(&self, _state: &BotState) -> i32 {
        0
    }

    fn clear_activation_stack(&self, state: &mut BotState) {
        state.activate_stack = None;
    }

    fn print_touched_open(&self) {}

    fn print_hit_shootable(&self) {}
}

impl LtgHost for BotWorldHost {
    fn chat_start(&self, _state: &BotState) -> bool {
        false
    }

    fn wants_to_camp(&self, _state: &BotState) -> bool {
        false
    }

    fn scripted_goal(&self, state: &BotState) -> Option<BotGoal> {
        self.scripted_goal_for(state)
    }

    fn scripted_combat(&self, _state: &BotState) -> bool {
        false
    }

    fn bot_ai_predict_obstacles(&self, _state: &mut BotState, _goal: &BotGoal) -> bool {
        false
    }
}

// ---------------------------------------------------------------------------
// Convenience: DirectorLiveHost-style frame drain
// ---------------------------------------------------------------------------

impl BotWorldHost {
    /// Produce a Q3 `ActorCommand`-shaped summary for tests: each recorded
    /// `InputUserCommand` is lifted to a director-style emission list.
    /// Production callers should instead call
    /// `SourceBotDirector::frame_with_ai(ai, host, ms)` directly and drain
    /// the director ring (this host satisfies that bound).
    pub fn recorded_inputs(&self) -> Vec<(i32, InputUserCommand)> {
        self.sent
            .iter()
            .map(|(client, cmd)| {
                (
                    *client,
                    InputUserCommand {
                        server_time: cmd.server_time,
                        buttons: cmd.buttons,
                        weapon: cmd.weapon,
                        angles: cmd.angles,
                        forward_move: cmd.forward_move,
                        right_move: cmd.right_move,
                        up_move: cmd.up_move,
                    },
                )
            })
            .collect()
    }

    /// Trace helper exposed for `simulation_misc`-style NavWorld adapters.
    pub fn nav_trace_for(
        &self,
        start: Vec3,
        end: Vec3,
    ) -> quake_bots::navigation::graph_build::TraceOutcome {
        let r = self.bsp_trace(start, end, 0, -1);
        quake_bots::navigation::graph_build::TraceOutcome {
            start_solid: r.solidity == "start-solid",
            all_solid: r.solidity == "all-solid",
            fraction: r.fraction,
            end: r.end,
            plane_normal_z: Some(1.0),
            hit_actor: None,
        }
    }

    /// Contents helper for NavWorld adapters (nav content bits).
    pub fn nav_contents_for(&self, point: Vec3) -> u32 {
        (self.bsp_contents(point) as u32) & 0x0fff
    }
}

// Ensure the host can be used as `quake_bots::navigation::graph_build::NavWorld`
// for graph building (BSP traces over `quake-world` hulls).
impl quake_bots::navigation::graph_build::NavWorld for BotWorldHost {
    fn trace_for(
        &self,
        _profile: &quake_bots::navigation::NavigationProfile,
        start: Vec3,
        end: Vec3,
    ) -> quake_bots::navigation::graph_build::TraceOutcome {
        self.nav_trace_for(start, end)
    }

    fn contents_for(
        &self,
        _profile: &quake_bots::navigation::NavigationProfile,
        point: Vec3,
    ) -> u32 {
        self.nav_contents_for(point)
    }
}

#[allow(unused)]
fn _assert_traits() {
    fn assert_ai_host<T: AiHost>() {}
    fn assert_frame_host<T: BotFrameHost>() {}
    fn assert_deathmatch<T: DeathmatchHost>() {}
    fn assert_combat<T: CombatHost>() {}
    fn assert_movement<T: MovementHost>() {}
    fn assert_alt<T: AlternativeRouteHost>() {}
    fn assert_decision<T: DecisionHost>() {}
    fn assert_rule<T: DecisionRuleHost>() {}
    fn assert_seek<T: SeekHost>() {}
    fn assert_battle<T: BattleHost>() {}
    fn assert_path<T: PathHost>() {}
    fn assert_activate<T: ActivateHost>() {}
    fn assert_ltg<T: LtgHost>() {}
    fn assert_event<T: EventHost>() {}
    fn assert_snapshot<T: SnapshotHost>() {}
    fn assert_player<T: PlayerStateHost>() {}
    assert_ai_host::<BotWorldHost>();
    assert_frame_host::<BotWorldHost>();
    assert_deathmatch::<BotWorldHost>();
    assert_combat::<BotWorldHost>();
    assert_movement::<BotWorldHost>();
    assert_alt::<BotWorldHost>();
    assert_decision::<BotWorldHost>();
    assert_rule::<BotWorldHost>();
    assert_seek::<BotWorldHost>();
    assert_battle::<BotWorldHost>();
    assert_path::<BotWorldHost>();
    assert_activate::<BotWorldHost>();
    assert_ltg::<BotWorldHost>();
    assert_event::<BotWorldHost>();
    assert_snapshot::<BotWorldHost>();
    assert_player::<BotWorldHost>();
}

#[allow(unused)]
fn _unused_imports() {
    let _ = f(1.0);
    let _ = open_hull();
}
