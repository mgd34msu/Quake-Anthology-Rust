// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 source runtime binding. Port of `bots/behavior/q3/source-game.ts`.
//!
//! The Rust port is staged: no `Q3SourceRuntime` exists in this
//! crate, so `Q3BotGame` adapts an injected [`SourceGameRuntime`]
//! provider rather than reading engine globals. The native
//! (no-arsenal) knowledge candidates are provided here; the
//! arsenal-backed knowledge, pickup supply, and pool/world reads
//! stay with their owners (see `arsenal_knowledge`,
//! `ai_combat`, and the provider).

use std::cell::RefCell;
use std::rc::Rc;

use quake_contracts::math::Vec3;

use super::arsenal_knowledge::{
    create_bot_arsenal_knowledge, BotArsenalKnowledge, BotWeaponKnowledge, WeaponInfoStub,
    WP_GAUNTLET,
};
use super::game_host::{
    BotObservedEntity, BotObservedPickup, BotPickupObservations, ServerTraceResult, SourceBotGame,
};
use super::library::BotLibrary;

/// Detached provider mirroring `Q3SourceRuntime` reads that
/// `source-game.ts` leans on: pool, world, clock, random, plus the
/// match/admission dispatches (`exitLevel`, `resetPodiumPlayers`,
/// `clientUserinfoChanged`, `clientConnect`, `clientBegin`).
pub trait SourceGameRuntime {
    fn game_type(&self) -> i32;
    fn max_clients(&self) -> usize;
    fn entity_count(&self) -> usize;
    fn point_contents(&self, point: Vec3, pass_entity: i32) -> i32;
    fn trace(&self, start: Vec3, end: Vec3, pass_entity: i32, mask: i32) -> ServerTraceResult;
    fn random(&self) -> i64;
    fn crandom(&self) -> f64;
    fn clock_ms(&self) -> f64;
    fn observable(&self, number: usize) -> bool;
    fn entity(&self, number: usize) -> BotObservedEntity;
    fn model_index(&self, name: &str) -> i32;
    fn choose_team(&self, client: usize) -> i32;
    fn activate_bot(&self, client: usize);
    fn client_userinfo_changed(&self, client: usize);
    fn client_connect(&self, client: usize, first_time: bool, is_bot: bool) -> Option<String>;
    fn client_begin(&self, client: usize);

    /// `options.product` (`"baseq3"` in the source vocabulary);
    /// defaults to base Q3 when the provider carries no product.
    fn product(&self) -> &'static str {
        "baseq3"
    }
    /// `memory` allocated bytes; empty pool by default.
    fn memory_bytes(&self) -> usize {
        0
    }
    /// Whether the provider carries live arsenal knowledge beyond
    /// the staged candidates; true by default (the source always
    /// builds a knowledge object).
    fn has_knowledge(&self) -> bool {
        true
    }
    /// `exitLevel` dispatch (`source.match.exitLevel`).
    fn exit_level(&self) {}
    /// `resetPodiumPlayers` dispatch (`source.arenas.resetPodiumPlayers`).
    fn reset_podium_players(&self) {}

    /// Pickup observation support (the `arsenal !== undefined`
    /// half of `q3BotGame`); false by default preserves the
    /// no-arsenal `pickups: null` arm.
    fn provides_pickups(&self) -> bool {
        false
    }
    /// `ownsItemGoal(client, entity)`: weapon/ammo item check.
    fn owns_item_goal(&self, client: usize, entity: usize) -> bool {
        let _ = (client, entity);
        false
    }
    /// `inspect(client, actor)`: recipient supply observation.
    fn inspect_pickup(&self, client: usize, actor: u64) -> Option<BotObservedPickup> {
        let _ = (client, actor);
        None
    }
    /// `candidates(client)`: every observed pickup.
    fn pickup_candidates(&self, client: usize) -> Vec<BotObservedPickup> {
        let _ = client;
        Vec::new()
    }
}

/// Pickup observations view over the shared runtime. Returned
/// through [`Q3BotGame`] only when the provider advertises
/// pickup support, mirroring the source `arsenal !== undefined`
/// gate on the `pickups` adapter.
pub struct Q3PickupObservations<R: SourceGameRuntime> {
    runtime: Rc<RefCell<R>>,
}

impl<R: SourceGameRuntime> BotPickupObservations for Q3PickupObservations<R> {
    fn owns_item_goal(&self, client: usize, entity: usize) -> bool {
        self.runtime.borrow().owns_item_goal(client, entity)
    }
    fn inspect(&self, client: usize, actor: u64) -> Option<BotObservedPickup> {
        self.runtime.borrow().inspect_pickup(client, actor)
    }
    fn candidates(&self, client: usize) -> Vec<BotObservedPickup> {
        self.runtime.borrow().pickup_candidates(client)
    }
}

pub struct Q3BotGame<R: SourceGameRuntime> {
    runtime: Rc<RefCell<R>>,
    insert_console: Rc<dyn Fn(String)>,
}

impl<R: SourceGameRuntime> Q3BotGame<R> {
    pub fn new(runtime: R, insert_console: Rc<dyn Fn(String)>) -> Self {
        Q3BotGame {
            runtime: Rc::new(RefCell::new(runtime)),
            insert_console,
        }
    }

    /// `options.engine.insertConsoleCommand` wiring: the console
    /// sink the source spreads into the engine surface.
    pub fn insert_console_command(&self, text: &str) {
        (self.insert_console)(text.to_string());
    }
}

/// `q3BotGame(source, insertConsoleCommand)`: assemble the bot
/// game surface around one source runtime. Pickup observations
/// and knowledge follow the provider's advertised support.
pub fn q3_bot_game<R: SourceGameRuntime>(
    runtime: R,
    insert_console: Rc<dyn Fn(String)>,
) -> Q3BotGame<R> {
    Q3BotGame::new(runtime, insert_console)
}

/// `weaponCount(product)` (`content/q3/base/shared/definitions.ts`):
/// base Q3 11, mission pack 14. `quake-bots` does not depend on
/// `quake-content`, so this mirrors that two-line definition.
fn weapon_count_for(product: &str) -> i32 {
    if product == "baseq3" {
        11
    } else {
        14
    }
}

/// Native (no-arsenal) knowledge `candidates` (`q3BotGame` without
/// an arsenal, `source-game.ts`): every weapon
/// `1..weaponCount(product)-1` with valid library info, the
/// gauntlet capped at 60 units and marked melee, `supply: null`
/// (no arsenal binds supplies). This is the `candidates` closure
/// of the source `createBotArsenalKnowledge` pair; the
/// `updateInventory` half (`updateQ3BotInventory`) stays with the
/// brain (`ai_combat::bot_update_inventory` calls it directly).
/// Pair with [`create_bot_arsenal_knowledge`] (see
/// [`create_default_knowledge`]).
pub fn default_knowledge_candidates(
    product: &'static str,
) -> impl FnMut(&mut BotLibrary, usize) -> Vec<BotWeaponKnowledge> {
    move |library, handle| {
        let mut out = Vec::new();
        for weapon in 1..weapon_count_for(product) {
            let Some(info) = library.weapons.get_weapon_info(handle, weapon) else {
                continue;
            };
            if !info.valid {
                continue;
            }
            let melee = weapon == WP_GAUNTLET;
            out.push(BotWeaponKnowledge {
                info: WeaponInfoStub {
                    damage: info.projectile_info.damage as f64,
                    gravity: info.projectile_info.gravity,
                    damage_type: info.projectile_info.damage_type,
                    speed: info.speed,
                    projectile_count: info.projectile_count,
                    horizontal_spread: info.horizontal_spread,
                    vertical_spread: info.vertical_spread,
                    reload: info.reload,
                    weapon_inventory_index: info.weapon_inventory_index as usize,
                    ammo_inventory_index: info.ammo_inventory_index as usize,
                    ammo_amount: info.ammo_amount,
                    valid: info.valid,
                    number: info.number,
                },
                maximum_range: if melee { Some(60.0) } else { None },
                melee,
                personality_role: Some(weapon),
                supply: None,
            });
        }
        out
    }
}

/// No-arsenal knowledge object (`q3BotGame` without an arsenal):
/// `createBotArsenalKnowledge` over the native candidates
/// ([`default_knowledge_candidates`]).
pub fn create_default_knowledge(product: &'static str) -> BotArsenalKnowledge {
    create_bot_arsenal_knowledge(default_knowledge_candidates(product))
}

impl<R: SourceGameRuntime + 'static> SourceBotGame for Q3BotGame<R> {
    fn pickups(&self) -> Option<Box<dyn super::game_host::BotPickupObservations>> {
        let supported = self.runtime.borrow().provides_pickups();
        if supported {
            Some(Box::new(Q3PickupObservations {
                runtime: Rc::clone(&self.runtime),
            }))
        } else {
            None
        }
    }
    fn product(&self) -> &'static str {
        self.runtime.borrow().product()
    }
    fn game_type(&self) -> i32 {
        self.runtime.borrow().game_type()
    }
    fn max_clients(&self) -> usize {
        self.runtime.borrow().max_clients()
    }
    fn entity_count(&self) -> usize {
        self.runtime.borrow().entity_count()
    }
    fn point_contents(&self, point: Vec3, pass_entity: i32) -> i32 {
        self.runtime.borrow().point_contents(point, pass_entity)
    }
    fn trace(&self, start: Vec3, end: Vec3, pass_entity: i32, mask: i32) -> ServerTraceResult {
        self.runtime.borrow().trace(start, end, pass_entity, mask)
    }
    fn random(&self) -> i64 {
        self.runtime.borrow().random()
    }
    fn crandom(&self) -> f64 {
        self.runtime.borrow().crandom()
    }
    fn time_ms(&self) -> f64 {
        self.runtime.borrow().clock_ms()
    }
    fn memory(&self) -> usize {
        self.runtime.borrow().memory_bytes()
    }
    fn knowledge(&self) -> bool {
        self.runtime.borrow().has_knowledge()
    }
    fn observable(&self, number: usize) -> bool {
        self.runtime.borrow().observable(number)
    }
    fn entity(&self, number: usize) -> BotObservedEntity {
        self.runtime.borrow().entity(number)
    }
    fn model_index(&self, name: &str) -> i32 {
        self.runtime.borrow().model_index(name)
    }
    fn choose_team(&self, client: usize) -> i32 {
        self.runtime.borrow().choose_team(client)
    }
    fn activate_bot(&self, client: usize) {
        self.runtime.borrow().activate_bot(client)
    }
    fn exit_level(&self) {
        self.runtime.borrow().exit_level();
    }
    fn reset_podium_players(&self) {
        self.runtime.borrow().reset_podium_players();
    }
    fn client_userinfo_changed(&self, client: usize) {
        self.runtime.borrow().client_userinfo_changed(client)
    }
    fn client_connect(&self, client: usize, first_time: bool, is_bot: bool) -> Option<String> {
        self.runtime
            .borrow()
            .client_connect(client, first_time, is_bot)
    }
    fn client_begin(&self, client: usize) {
        self.runtime.borrow().client_begin(client)
    }
}
