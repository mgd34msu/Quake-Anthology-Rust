// SPDX-License-Identifier: GPL-2.0-or-later
//! Game host contracts for the Q3 bot brain. Port of
//! `bots/behavior/q3/game-host.ts`.

use quake_contracts::math::{Bounds, Vec3};

use crate::behavior::q3::ai_state::BotState;
use crate::behavior::q3::arsenal_knowledge::BotWeaponKnowledge;
use crate::behavior::q3::library::BotLibrary;

/// Minimal wire states; full fidelity arrives with the game runtime.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EntityState {
    pub e_type: i32,
    pub modelindex: i32,
    pub weapon: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlayerState {
    pub weapon: i32,
    pub weapon_state: i32,
}

/// Engine host surface (`SourceBotEngine`).
pub trait SourceBotEngine {
    fn print(&self, text: &str);
    fn get_userinfo(&self, client: usize) -> String;
    fn set_userinfo(&self, client: usize, userinfo: &str);
    fn send_server_command(&self, client: usize, command: &str);
    fn drop_client(&self, client: usize, reason: &str);
    fn insert_console_command(&self, command: &str);
    fn append_console_command(&self, command: &str);
}

/// Detached decision input. The player-state cell belongs to the
/// brain, never to gameplay.
#[derive(Clone, Debug, PartialEq)]
pub struct BotObservedPlayer {
    pub state: PlayerState,
    pub connected: bool,
    pub team: i32,
    pub name: String,
    pub last_hurt_client: i32,
    pub last_hurt_mod: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BotObservedEntity {
    pub generation: i32,
    pub present: bool,
    pub linked: bool,
    pub hidden: bool,
    pub bot: bool,
    pub state: EntityState,
    pub origin: Vec3,
    pub angles: Vec3,
    pub bounds: Bounds,
    pub contents: i32,
    pub inline_model: Option<i32>,
    pub classname: Option<String>,
    pub event_time: i32,
    pub activator_frame: Option<i32>,
    pub proximity_trigger: bool,
    pub player: Option<BotObservedPlayer>,
}

/// The selected arsenal supplies inventory and ballistics to the same
/// decision controller (`BotArsenalData`).
pub trait BotArsenalData {
    fn update_inventory(&self, state: &mut BotState);
    fn candidates(&self, library: &BotLibrary, handle: usize) -> Vec<BotWeaponKnowledge>;
}

/// Server trace surface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ServerTraceResult {
    pub solidity: &'static str,
    pub fraction: f32,
    pub entity_num: i32,
    pub end: Vec3,
}

pub trait BotPickupObservations {
    fn owns_item_goal(&self, client: usize, entity: usize) -> bool;
    fn inspect(&self, client: usize, actor: u64) -> Option<BotObservedPickup>;
    fn candidates(&self, client: usize) -> Vec<BotObservedPickup>;
}

#[derive(Clone, Debug, PartialEq)]
pub struct BotObservedPickup {
    pub entity: i32,
    pub origin: Vec3,
    pub bounds: Bounds,
    pub name: String,
}

pub trait SourceBotGame {
    fn pickups(&self) -> Option<Box<dyn BotPickupObservations>>;
    fn product(&self) -> &'static str;
    fn game_type(&self) -> i32;
    fn max_clients(&self) -> usize;
    fn entity_count(&self) -> usize;
    fn point_contents(&self, point: Vec3, pass_entity: i32) -> i32;
    fn trace(&self, start: Vec3, end: Vec3, pass_entity: i32, mask: i32) -> ServerTraceResult;
    fn random(&self) -> i64;
    fn crandom(&self) -> f64;
    fn time_ms(&self) -> f64;
    fn memory(&self) -> usize;
    fn knowledge(&self) -> bool;
    fn observable(&self, number: usize) -> bool;
    fn entity(&self, number: usize) -> BotObservedEntity;
    fn model_index(&self, name: &str) -> i32;
    fn choose_team(&self, client: usize) -> i32;
    fn activate_bot(&self, client: usize);
    fn exit_level(&self);
    fn reset_podium_players(&self);
    fn client_userinfo_changed(&self, client: usize);
    fn client_connect(&self, client: usize, first_time: bool, is_bot: bool) -> Option<String>;
    fn client_begin(&self, client: usize);
}
