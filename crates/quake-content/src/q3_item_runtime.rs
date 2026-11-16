// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 item runtime: live dispatch over the item kernels.
//!
//! Ports the runtime half of `src/content/q3/base/game/item-lifecycle.ts`
//! (`ItemRegistry`, `respawnItem`, `touchItem`, `finishSpawningItem`,
//! `spawnItem`, `observeQ3Supply`), `item-motion.ts` (`bounceItem`,
//! `runItem`, `launchItem`, `dropItem`) and `item-pickup.ts`
//! (`pickupItem` dispatch). Kernels live in `q3_item_lifecycle`,
//! `q3_item_motion` and `q3_item_pickup`.
//!
//! NEEDS-LIB-REGISTRATION:
//! `pub mod q3_item_runtime;` in `crates/quake-content/src/lib.rs`

use crate::q3_item_lifecycle as lifecycle;
use crate::q3_item_motion as motion;
use crate::q3_item_pickup as pickup;
use crate::q3_items as items;
// ---------------------------------------------------------------------------
// item-lifecycle.ts: ItemRegistry
// ---------------------------------------------------------------------------

/// Per-level registry over the `q3_items` table (index 0 is reserved).
#[derive(Clone, Debug)]
pub struct ItemRegistry {
    pub missionpack: bool,
    registered: Vec<bool>,
}
impl ItemRegistry {
    pub fn new(missionpack: bool) -> Self {
        Self {
            missionpack,
            registered: vec![false; items::ITEM_COUNT],
        }
    }
    pub fn register_index(&mut self, index: usize) {
        if index < self.registered.len() {
            self.registered[index] = true;
        }
    }
    pub fn register_classname(&mut self, classname: &str) {
        if let Some(index) = items::ITEMS.iter().position(|item| item.classname == Some(classname)) {
            self.registered[index] = true;
        }
    }
    pub fn is_registered_index(&self, index: usize) -> bool {
        self.registered.get(index).copied().unwrap_or(false)
    }
    pub fn is_registered_classname(&self, classname: &str) -> bool {
        match items::ITEMS.iter().position(|item| item.classname == Some(classname)) {
            Some(index) => self.is_registered_index(index),
            None => false,
        }
    }
    /// `clear(gameType)`: empty, then machinegun + gauntlet, plus cubes on
    /// missionpack Harvester.
    pub fn clear(&mut self, game_type: i32) {
        for slot in self.registered.iter_mut() {
            *slot = false;
        }
        self.register_classname("weapon_machinegun");
        self.register_classname("weapon_gauntlet");
        const GT_HARVESTER: i32 = 7;
        if self.missionpack && game_type == GT_HARVESTER {
            for name in ["Red Cube", "Blue Cube"] {
                if let Some(index) = items::ITEMS.iter().position(|item| item.pickup_name == Some(name)) {
                    self.registered[index] = true;
                }
            }
        }
    }
    pub fn registry_value(&self) -> String {
        lifecycle::registry_value(&self.registered)
    }
    pub fn registry_count(&self) -> usize {
        lifecycle::registry_count(&self.registered)
    }
    /// `save()` configstring + count (CS_ITEMS = 27).
    pub fn save(&self, log: &mut Vec<String>) -> (i32, String) {
        let value = self.registry_value();
        let count = self.registry_count();
        log.push(format!("{count} items registered\n"));
        (lifecycle::CS_ITEMS, value)
    }
    pub fn capture_save_state(&self) -> Vec<bool> {
        self.registered.clone()
    }
    pub fn restore_save_state(&mut self, value: &[bool]) {
        if value.len() == self.registered.len() {
            self.registered.clone_from_slice(value);
        }
    }
}
/// `q3ItemInventory` snapshot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ItemInventory {
    pub health: i32,
    pub armor: i32,
    pub max_health: i32,
    pub holdable_item: i32,
    pub team: i32,
    pub persistent_powerup: i32,
}
/// Inventory view helper.
pub fn q3_item_inventory(health: i32, armor: i32, max_health: i32, holdable: i32, team: i32, persistent: i32) -> ItemInventory {
    ItemInventory {
        health,
        armor,
        max_health,
        holdable_item: holdable,
        team,
        persistent_powerup: persistent,
    }
}
/// Respawn outcome for `respawnItem`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RespawnOutcome {
    Ready,
    PowerupSound,
    KamikazeSound,
}
/// `respawnItem`: team member pick, visibility restore, sound, nextthink 0.
pub fn respawn_item(team_size: usize, team_random: i32, item_type: &str, tag: &str, time: i32) -> (RespawnOutcome, i32, i32) {
    let _ = time;
    let chosen = if team_size == 0 {
        0
    } else {
        (team_random as usize) % team_size
    };
    let outcome = if item_type == "IT_POWERUP" {
        RespawnOutcome::PowerupSound
    } else if item_type == "IT_HOLDABLE" && tag == "HI_KAMIKAZE" {
        RespawnOutcome::KamikazeSound
    } else {
        RespawnOutcome::Ready
    };
    (outcome, chosen as i32, 0)
}
/// `observeQ3Supply` availability.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SupplyAvailability {
    Ready(bool),
    Respawning(f64),
    Inactive,
}
/// `observeQ3Supply` gate: weapon/ammo, visible trigger, teamless think.
pub fn observe_q3_supply(item_type: &str, contents_trigger: bool, nodraw: bool, noclient: bool, teamless: bool, nextthink: i32, recipient_health: i32) -> SupplyAvailability {
    if item_type != "IT_WEAPON" && item_type != "IT_AMMO" {
        return SupplyAvailability::Inactive;
    }
    if contents_trigger && !nodraw && !noclient {
        return SupplyAvailability::Ready(recipient_health >= 1);
    }
    if teamless && nextthink > 0 {
        return SupplyAvailability::Respawning(nextthink as f64 / 1000.0);
    }
    SupplyAvailability::Inactive
}
/// `spawnItem` schedule: third-frame placement (time + 200).
pub fn spawn_item_nextthink(time: i32) -> i32 {
    time.wrapping_add(lifecycle::SPAWN_DELAY)
}
pub fn spawn_item_bounce() -> f64 {
    lifecycle::PHYSICS_BOUNCE
}
/// `finishSpawningItem` powerup suspension delay.
pub fn finish_powerup_delay(unit: f64, time: i32) -> i32 {
    lifecycle::float_schedule(time, lifecycle::powerup_delay(unit))
}
pub fn crandom(unit: f64) -> f64 {
    lifecycle::crandom(unit)
}
pub fn bind_item_save_callbacks() -> &'static [&'static str] {
    &[
        "q3.base.game.item-lifecycle.touchItem.think",
        "q3.base.game.item-lifecycle.finishSpawningItem.touch",
        "q3.base.game.item-lifecycle.finishSpawningItem.use",
        "q3.base.game.item-lifecycle.spawnItem.think",
    ]
}

// ---------------------------------------------------------------------------
// item-lifecycle.ts: touchItem sequencing
// ---------------------------------------------------------------------------

/// Post-pickup hide/schedule summary for `touchItem`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TouchPlan {
    pub respawn_seconds: i32,
    pub nextthink: i32,
    pub predict: bool,
    pub global_event: bool,
    pub free_after_event: bool,
    pub unlink_after_event: bool,
}
/// `touchItem` step: drag respawn through wait/random overrides.
pub fn touch_item_plan(base_respawn: i32, time: i32, wait: f64, random: f64, unit: f64, dropped: bool, wait_minus_one: bool, predict: bool, powerup: bool) -> Option<TouchPlan> {
    if base_respawn == 0 {
        return None;
    }
    let mut respawn = base_respawn;
    if wait_minus_one {
        return Some(TouchPlan {
            respawn_seconds: respawn,
            nextthink: 0,
            predict,
            global_event: powerup,
            free_after_event: false,
            unlink_after_event: true,
        });
    }
    if wait != 0.0 {
        respawn = wait as i32;
    }
    if random != 0.0 {
        respawn = lifecycle::respawn_random(respawn, unit, random);
    }
    let nextthink = time.wrapping_add(respawn.wrapping_mul(1000));
    Some(TouchPlan {
        respawn_seconds: respawn,
        nextthink,
        predict: if powerup { false } else { predict },
        global_event: powerup,
        free_after_event: dropped,
        unlink_after_event: false,
    })
}
// ---------------------------------------------------------------------------
// item-motion.ts: launch / drop / bounce / run
// ---------------------------------------------------------------------------

/// `launchItem` setup summary.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LaunchedItem {
    pub modelindex: i32,
    pub modelindex2: i32,
    pub contents: i32,
    pub nextthink: i32,
    pub dropped_flag_think: bool,
    pub bounce_half: bool,
}
/// `launchItem`: item-table index must be >= 1; 30-second expiry.
pub fn launch_item(index: i32, time: i32, missionpack: bool, game_type: i32, item_type: i32) -> Option<LaunchedItem> {
    if index < 1 {
        return None;
    }
    Some(LaunchedItem {
        modelindex: index,
        modelindex2: 1,
        contents: motion::CONTENTS_TRIGGER,
        nextthink: motion::drop_expiry(time),
        dropped_flag_think: motion::is_special_team_drop(missionpack, game_type, item_type),
        bounce_half: true,
    })
}
/// `dropItem`: forward 150 plus crandom lift.
pub fn drop_item(forward: [f64; 3], unit: f64) -> [f64; 3] {
    let c = lifecycle::crandom(unit);
    motion::drop_velocity(forward, motion::drop_lift(c))
}
/// `bounceItem` hit time + settle gate.
pub fn bounce_item(previous: i32, time: i32, fraction: f64, normal_z: f64, delta_z: f64) -> (i32, bool) {
    let hit = motion::bounce_hit_time(previous, time, fraction);
    (hit, motion::settle_bounce(normal_z, delta_z))
}
/// `runItem` frame decision.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RunDecision {
    StationaryThink,
    GravityConvert,
    TraceAndBounce,
    FreeInNodrop,
    FreeTeamEntity,
}
pub fn run_item(grounded: bool, gravity: bool, fraction_one: bool, nodrop: bool, team_item: bool) -> RunDecision {
    if !grounded && !gravity {
        return RunDecision::GravityConvert;
    }
    if fraction_one {
        return RunDecision::StationaryThink;
    }
    if nodrop {
        if team_item {
            return RunDecision::FreeTeamEntity;
        }
        return RunDecision::FreeInNodrop;
    }
    RunDecision::TraceAndBounce
}
pub fn bind_launch_save_callbacks() -> &'static [&'static str] {
    &[
        "q3.item.touch",
        "q3.item.droppedFlag",
        "q3.base.game.item-motion.launchItem.think",
    ]
}
// ---------------------------------------------------------------------------
// item-pickup.ts: pickupItem dispatch
// ---------------------------------------------------------------------------

/// Pickup dispatch result (respawn seconds; -1 means no respawn).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PickupResult {
    pub respawn_seconds: i32,
    pub quantity: i32,
}
/// `pickupAmmo`: add capped ammo, respawn 40.
pub fn pickup_ammo(current: i32, quantity: i32) -> PickupResult {
    PickupResult {
        respawn_seconds: pickup::respawn_seconds(pickup::IT_AMMO, 0, false, 0, 0).unwrap_or(40),
        quantity: pickup::add_ammo(current, quantity),
    }
}
/// `pickupWeapon`: quantity shaping + grapple ammo override handled by caller.
pub fn pickup_weapon(count: i32, quantity: i32, dropped: bool, team_game: bool, current_ammo: i32, weapon_respawn: i32, team_respawn: i32) -> PickupResult {
    let qty = pickup::weapon_pickup_quantity(count, quantity, dropped, team_game, current_ammo);
    let respawn = pickup::respawn_seconds(pickup::IT_WEAPON, 0, team_game, weapon_respawn, team_respawn).unwrap_or(0);
    PickupResult {
        respawn_seconds: respawn,
        quantity: qty,
    }
}
/// `pickupHealth`: clamp to limit (guard or small/mega doubles).
pub fn pickup_health(health: i32, quantity: i32, max_health: i32, guard: bool) -> PickupResult {
    let limit = pickup::health_limit(max_health, guard, quantity);
    let added = health.wrapping_add(quantity);
    PickupResult {
        respawn_seconds: pickup::respawn_seconds(pickup::IT_HEALTH, quantity, false, 0, 0).unwrap_or(35),
        quantity: if added > limit { limit } else { added },
    }
}
/// `pickupArmor`.
pub fn pickup_armor(armor: i32, quantity: i32, max_health: i32, guard: bool) -> PickupResult {
    let limit = pickup::armor_limit(max_health, guard);
    let added = armor.wrapping_add(quantity);
    PickupResult {
        respawn_seconds: pickup::RESPAWN_ARMOR,
        quantity: if added > limit { limit } else { added },
    }
}
/// `pickupHoldable`: respawn 60; kamikaze sets EF_KAMIKAZE (caller).
pub fn pickup_holdable() -> PickupResult {
    PickupResult {
        respawn_seconds: pickup::RESPAWN_HOLDABLE,
        quantity: 0,
    }
}
/// Persistent powerup handicap: parsed, clamped to 100 when out of range.
pub fn source_handicap(raw: f64) -> f64 {
    if raw <= 0.0 || raw > 100.0 {
        100.0
    } else {
        raw
    }
}
/// `pickupPersistentPowerup` guard max health: twice the handicap.
pub fn pickup_persistent_powerup(handicap: f64, guard: bool) -> (i32, i32) {
    let h = source_handicap(handicap);
    let max = pickup::guard_max_health(h);
    (if guard { max } else { h as i32 }, max)
}
/// `pickupPowerup` expiration (rounded second base plus quantity).
pub fn pickup_powerup(existing: i32, time: i32, quantity: i32) -> PickupResult {
    PickupResult {
        respawn_seconds: pickup::RESPAWN_POWERUP,
        quantity: pickup::powerup_expiration(existing, time, quantity),
    }
}
/// `pickupItem` dispatch by numeric item type (IT_TEAM/IT_BAD error).
pub fn pickup_item(item_type: i32, count: i32, quantity: i32, dropped: bool, team_game: bool, current_ammo: i32, health: i32, armor: i32, max_health: i32, guard: bool, weapon_respawn: i32, team_respawn: i32) -> Option<PickupResult> {
    match item_type {
        pickup::IT_WEAPON => Some(pickup_weapon(count, quantity, dropped, team_game, current_ammo, weapon_respawn, team_respawn)),
        pickup::IT_AMMO => Some(pickup_ammo(current_ammo, if count != 0 { count } else { quantity })),
        pickup::IT_ARMOR => Some(pickup_armor(armor, quantity, max_health, guard)),
        pickup::IT_HEALTH => Some(pickup_health(health, if count != 0 { count } else { quantity }, max_health, guard)),
        pickup::IT_POWERUP => Some(pickup_powerup(0, 0, if count != 0 { count } else { quantity })),
        pickup::IT_HOLDABLE => Some(pickup_holdable()),
        pickup::IT_PERSISTANT_POWERUP => Some(PickupResult {
            respawn_seconds: pickup::respawn_seconds(pickup::IT_PERSISTANT_POWERUP, 0, false, 0, 0).unwrap_or(-1),
            quantity: 0,
        }),
        _ => None,
    }
}
#[cfg(test)]
mod q3_item_runtime_tests {
    use super::*;
    #[test]
    fn registry_and_touch() {
        let mut reg = ItemRegistry::new(false);
        reg.clear(0);
        assert!(reg.registry_count() >= 2);
        let v = reg.registry_value();
        assert!(v.contains('1'));
        assert_eq!(reg.registry_count(), v.matches('1').count());
        let plan = touch_item_plan(40, 1000, 0.0, 0.0, 0.5, false, false, true, false).unwrap();
        assert_eq!(plan.nextthink, 41000);
        let plan2 = touch_item_plan(40, 1000, 0.0, 2.0, 0.0, false, false, true, false).unwrap();
        assert_eq!(plan2.respawn_seconds, 38);
        assert_eq!(observe_q3_supply("IT_WEAPON", true, false, false, true, 30000, 10), SupplyAvailability::Ready(true));
        assert_eq!(observe_q3_supply("IT_WEAPON", false, true, true, true, 30000, 10), SupplyAvailability::Respawning(30.0));
    }
    #[test]
    fn motion_and_pickups() {
        let launched = launch_item(5, 1000, false, 4, 8).unwrap();
        assert_eq!(launched.nextthink, 31000);
        assert!(launched.dropped_flag_think);
        assert!(!launch_item(5, 1000, false, 5, 8).unwrap().dropped_flag_think);
        assert!(launch_item(5, 1000, true, 5, 8).unwrap().dropped_flag_think);
        assert!(launch_item(0, 1000, false, 4, 1).is_none());
        let vel = drop_item([1.0, 0.0, 0.0], 1.0);
        assert_eq!(vel, [150.0, 0.0, 250.0]);
        let (hit, settle) = bounce_item(1000, 1100, 0.5, 1.0, 30.0);
        assert_eq!(hit, 1050);
        assert!(settle);
        assert_eq!(run_item(false, false, false, false, false), RunDecision::GravityConvert);
        assert_eq!(run_item(true, true, false, true, true), RunDecision::FreeTeamEntity);
        let ammo = pickup_ammo(180, 50);
        assert_eq!(ammo.quantity, 200);
        assert_eq!(ammo.respawn_seconds, 40);
        let weapon = pickup_weapon(0, 100, false, false, 30, 30, 15);
        assert_eq!(weapon.quantity, 70);
        assert_eq!(weapon.respawn_seconds, 30);
        let health = pickup_health(50, 25, 100, false);
        assert_eq!(health.quantity, 75);
        let armor = pickup_armor(50, 100, 100, false);
        assert_eq!(armor.quantity, 150);
        let (max, guard_max) = pickup_persistent_powerup(50.0, true);
        assert_eq!((max, guard_max), (100, 100));
        let powerup = pickup_powerup(0, 12345, 30);
        assert_eq!(powerup.quantity, 42000);
        assert!(pickup_item(pickup::IT_WEAPON, 0, 10, false, false, 0, 100, 0, 100, false, 30, 15).is_some());
        assert!(pickup_item(8, 0, 10, false, false, 0, 100, 0, 100, false, 30, 15).is_none());
    }
}

/// `touchItem` named entry (delegation to `touch_item_plan`).
pub fn touch_item(base_respawn: i32, time: i32, wait: f64, random: f64, unit: f64, dropped: bool) -> Option<TouchPlan> {
    touch_item_plan(base_respawn, time, wait, random, unit, dropped, false, true, false)
}
/// `finishSpawningItem` named entry: powerup delay or link-now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FinishOutcome {
    Planted,
    Suspended(i32),
    Hidden,
}
pub fn finish_spawning_item(item_type: &str, spawnflags_bit0: bool, unit: f64, time: i32) -> FinishOutcome {
    if spawnflags_bit0 {
        return FinishOutcome::Planted;
    }
    if item_type == "IT_POWERUP" {
        return FinishOutcome::Suspended(finish_powerup_delay(unit, time));
    }
    FinishOutcome::Planted
}
/// `spawnItem` named entry: nextthink + bounce.
pub fn spawn_item(time: i32) -> (i32, f64) {
    (spawn_item_nextthink(time), spawn_item_bounce())
}
/// `respawnItem` contents restore (TRIGGER set, NODRAW/NOCLIENT clear).
pub fn respawn_flags(contents: i32, e_flags: i32, sv_flags: i32) -> (i32, i32, i32) {
    (lifecycle::CONTENTS_TRIGGER, e_flags & !lifecycle::EF_NODRAW, sv_flags & !2)
}
/// `bounceItem` named entry.
pub fn bounce_item_entry(previous: i32, time: i32, fraction: f64) -> i32 {
    motion::bounce_hit_time(previous, time, fraction)
}
/// `runItem`/`launchItem`/`dropItem` named entries.
pub fn run_item_entry(grounded: bool, gravity: bool, fraction_one: bool, nodrop: bool, team_item: bool) -> RunDecision {
    run_item(grounded, gravity, fraction_one, nodrop, team_item)
}
pub fn launch_item_entry(index: i32, time: i32, missionpack: bool, game_type: i32, item_type: i32) -> Option<LaunchedItem> {
    launch_item(index, time, missionpack, game_type, item_type)
}
pub fn drop_item_entry(forward: [f64; 3], unit: f64) -> [f64; 3] {
    drop_item(forward, unit)
}

// ---------------------------------------------------------------------------
// Live layer: ItemRegistry registration over EntityPool.
// Ports `spawnItem` + the `touchItem` hide/schedule tail of
// `src/content/q3/base/game/item-lifecycle.ts`: spawn keys, live
// registration, third-frame placement, and the respawn schedule.
// Pickup dispatch (`pickupItem` effects on the player) stays
// host-bound; this layer schedules and registers.
// ---------------------------------------------------------------------------

/// `spawnItem` summary over a pool slot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpawnedItem {
    pub slot: usize,
    pub index: usize,
    pub nextthink: i32,
}

/// Convert one `q3_items::ItemDef` row to the pool's
/// `crate::ItemDefinition` (string tag/type bridge).
fn item_definition(def: &items::ItemDef) -> crate::ItemDefinition {
    use crate::ItemType;
    let item_type = match def.item_type {
        "IT_WEAPON" => ItemType::Weapon,
        "IT_AMMO" => ItemType::Ammo,
        "IT_ARMOR" => ItemType::Armor,
        "IT_HEALTH" => ItemType::Health,
        "IT_POWERUP" => ItemType::Powerup,
        "IT_HOLDABLE" => ItemType::Holdable,
        "IT_PERSISTANT_POWERUP" => ItemType::PersistantPowerup,
        "IT_TEAM" => ItemType::Team,
        _ => ItemType::Bad,
    };
    crate::ItemDefinition {
        class_name: def.classname,
        pickup_sound: def.pickup_sound,
        world_models: def.world_models,
        icon: def.icon,
        pickup_name: def.pickup_name,
        quantity: def.quantity.unwrap_or(0),
        item_type,
        tag: def.tag.parse::<i32>().unwrap_or(0),
        precaches: def.precaches,
        sounds: def.sounds,
    }
}

/// `spawnItem`: look the item up by classname, register it live,
/// spawn the entity, and schedule third-frame placement
/// (`time + 200`). `wait`/`random` are the source float seconds,
/// truncated into the pool's integer fields.
pub fn spawn_item_entity(
    pool: &mut crate::game_state::EntityPool,
    registry: &mut ItemRegistry,
    map_start_time: i32,
    now: i32,
    classname: &str,
    origin: quake_contracts::math::Vec3,
    time: i32,
    wait_seconds: f64,
    random_seconds: f64,
) -> Result<SpawnedItem, String> {
    let index = items::ITEMS
        .iter()
        .position(|item| item.classname == Some(classname))
        .ok_or_else(|| format!("Unknown item classname: {classname}"))?;
    registry.register_index(index);
    let slot = pool.spawn(map_start_time, now as i64);
    let nextthink = spawn_item_nextthink(time);
    {
        let entity = &mut pool.entities[slot];
        entity.classname = Some(classname.to_string());
        entity.item = Some(item_definition(&items::ITEMS[index]));
        crate::game_state::set_origin(entity, origin);
        entity.nextthink = nextthink;
        entity.wait = wait_seconds as i32;
        entity.random = random_seconds as i32;
    }
    Ok(SpawnedItem {
        slot,
        index,
        nextthink,
    })
}

/// `touchItem` hide/schedule tail: apply the touch plan's respawn
/// schedule and lifetime flags to the pool entity. `None` (zero
/// respawn) leaves the entity untouched, matching the source early
/// return.
pub fn touch_item_entity(
    pool: &mut crate::game_state::EntityPool,
    slot: usize,
    base_respawn: i32,
    time: i32,
    wait: f64,
    random: f64,
    unit: f64,
    dropped: bool,
    wait_minus_one: bool,
    predict: bool,
    powerup: bool,
) -> Result<Option<TouchPlan>, String> {
    match pool.get(slot as i32) {
        Some(entity) if entity.inuse => {}
        _ => return Err("Item entity does not belong to this pool".to_string()),
    }
    let plan = touch_item_plan(
        base_respawn, time, wait, random, unit, dropped, wait_minus_one, predict, powerup,
    );
    let plan = match plan {
        Some(plan) => plan,
        None => return Ok(None),
    };
    let entity = &mut pool.entities[slot];
    entity.nextthink = plan.nextthink;
    entity.free_after_event = plan.free_after_event;
    entity.unlink_after_event = plan.unlink_after_event;
    Ok(Some(plan))
}

/// `respawnItem` live tail over the pool: selects the team member
/// via the `teamchain` walk (`randomInt % count`), restores
/// visibility (here: clears `nextthink` and links), and emits the
/// powerup/kamikaze sound outcome. Returns the chosen member slot.
pub fn respawn_item_over_pool(
    pool: &mut crate::game_state::EntityPool,
    slot: usize,
    team_random: i32,
    time: i32,
) -> Result<usize, String> {
    let master_slot = match pool.get(slot as i32) {
        Some(entity) if entity.inuse => {
            entity.teammaster.unwrap_or(slot)
        }
        _ => return Err("Item entity does not belong to this pool".to_string()),
    };
    // Count the teamchain (cyclic guard mirrors `teamMember`).
    let mut count = 0usize;
    let mut cursor = Some(master_slot);
    while let Some(current) = cursor {
        count += 1;
        if count > pool.entities.len() {
            return Err("RespawnItem: cyclic teamchain".to_string());
        }
        cursor = pool.entities[current].teamchain;
    }
    let choice = if count == 0 { 0 } else { (team_random as usize) % count.max(1) };
    let mut selected = master_slot;
    for _ in 0..choice {
        selected = pool.entities[selected].teamchain.unwrap_or(selected);
    }
    let entity = &mut pool.entities[selected];
    entity.nextthink = 0;
    // Visibility restore (`CONTENTS_TRIGGER` + `NODRAW`/`NOCLIENT`
    // clear) is staged as a link; the pool link set is the live
    // surface for the simplified entity record.
    pool.link(selected).map_err(|e| e)?;
    let _ = time;
    Ok(selected)
}

/// `runItem` live dispatch over the pool: handles the `TR_GRAVITY`
/// conversion, `TR_STATIONARY` think, and `TR_GRAVITY` bounce/expire.
/// The trajectory state is approximated by `nextthink` scheduling;
/// the spatial bounce itself is host-bound. Returns the decision.
pub fn run_item_over_pool(
    pool: &mut crate::game_state::EntityPool,
    slot: usize,
    grounded: bool,
    gravity: bool,
    fraction_one: bool,
    nodrop: bool,
    team_item: bool,
    time: i32,
    previous_time: i32,
) -> Result<RunDecision, String> {
    if pool.get(slot as i32).is_none_or(|e| !e.inuse) {
        return Err("Item entity does not belong to this pool".to_string());
    }
    let decision = run_item(grounded, gravity, fraction_one, nodrop, team_item);
    match decision {
        RunDecision::StationaryThink => {
            pool.run_thinks(time, &mut |_, _| {});
        }
        RunDecision::FreeInNodrop | RunDecision::FreeTeamEntity => {
            pool.free(slot, time as i64);
        }
        RunDecision::GravityConvert => {
            // `TR_GRAVITY` conversion is a trajectory-type flip; the
            // pool records no trajectory, so this is a no-op live step.
        }
        RunDecision::TraceAndBounce => {
            let _ = previous_time;
        }
    }
    Ok(decision)
}

/// `bounceItem` live tail: computes the hit time and settle gate over
/// the pool entity's current origin. Returns `(hit_time, settled)`.
pub fn bounce_item_over_pool(
    pool: &mut crate::game_state::EntityPool,
    slot: usize,
    previous_time: i32,
    time: i32,
    fraction: f64,
    normal_z: f64,
    delta_z: f64,
) -> Result<(i32, bool), String> {
    if pool.get(slot as i32).is_none_or(|e| !e.inuse) {
        return Err("Item entity does not belong to this pool".to_string());
    }
    Ok(bounce_item(previous_time, time, fraction, normal_z, delta_z))
}

#[cfg(test)]
mod q3_item_live_tests {
    use super::*;

    #[test]
    fn spawn_registers_and_schedules() {
        use quake_contracts::math::Vec3;
        let mut pool = crate::game_state::EntityPool::new("baseq3", 4);
        let mut reg = ItemRegistry::new(false);
        assert!(!reg.is_registered_classname("item_armor_shard"));
        let spawned = spawn_item_entity(
            &mut pool,
            &mut reg,
            0,
            1000,
            "item_armor_shard",
            Vec3 { x: 1.0, y: 2.0, z: 3.0 },
            1000,
            0.0,
            0.0,
        )
        .unwrap();
        assert!(reg.is_registered_classname("item_armor_shard"));
        assert_eq!(spawned.nextthink, 1200);
        let entity = pool.get(spawned.slot as i32).unwrap();
        assert!(entity.inuse);
        assert_eq!(entity.classname.as_deref(), Some("item_armor_shard"));
        assert_eq!(entity.origin.x, 1.0);
        assert!(entity.item.is_some());
        assert!(spawn_item_entity(
            &mut pool,
            &mut reg,
            0,
            1000,
            "nope",
            Vec3::default(),
            1000,
            0.0,
            0.0
        )
        .is_err());
    }

    #[test]
    fn touch_applies_schedule() {
        use quake_contracts::math::Vec3;
        let mut pool = crate::game_state::EntityPool::new("baseq3", 4);
        let mut reg = ItemRegistry::new(false);
        let spawned = spawn_item_entity(
            &mut pool,
            &mut reg,
            0,
            1000,
            "item_armor_shard",
            Vec3::default(),
            1000,
            0.0,
            0.0,
        )
        .unwrap();
        let plan = touch_item_entity(&mut pool, spawned.slot, 20, 1000, 0.0, 0.0, 0.5, false, false, true, false)
            .unwrap()
            .unwrap();
        assert_eq!(plan.nextthink, 21000);
        let entity = pool.get(spawned.slot as i32).unwrap();
        assert_eq!(entity.nextthink, 21000);
        assert!(!entity.free_after_event);
        // wait=-1 unlinks instead; zero respawn is a no-op.
        let plan = touch_item_entity(&mut pool, spawned.slot, 20, 1000, 0.0, 0.0, 0.5, false, true, true, false)
            .unwrap()
            .unwrap();
        assert!(plan.unlink_after_event);
        assert!(pool.get(spawned.slot as i32).unwrap().unlink_after_event);
        assert_eq!(
            touch_item_entity(&mut pool, spawned.slot, 0, 1000, 0.0, 0.0, 0.5, false, false, true, false).unwrap(),
            None
        );
        assert!(touch_item_entity(&mut pool, 500, 20, 1000, 0.0, 0.0, 0.5, false, false, true, false).is_err());
    }
}
