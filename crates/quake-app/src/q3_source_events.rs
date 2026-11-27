// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 source events.
//! Port of the event shapes in
//! `src/app/bootstrap/simulation/q3/types.ts`:
//! entity events and player events.

/// Entity event.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3SourceEntityEvent {
    pub actor_slot: u32,
    pub actor_generation: u32,
    pub entity_number: i32,
    pub origin: [f64; 3],
    pub time: f64,
}

/// Player event sequence.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PlayerEventSequence {
    External { time: f64 },
    Predictable { sequence: i64 },
}

/// Player event.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3SourcePlayerEvent {
    pub actor_slot: u32,
    pub actor_generation: u32,
    pub abi_profile: String,
    pub player_state_bytes: usize,
    pub event: i32,
    pub parameter: i32,
    pub sequence: PlayerEventSequence,
    pub origin: [f64; 3],
    pub time: f64,
}

impl Q3SourceEntityEvent {
    pub fn kind() -> &'static str {
        "entity-event"
    }
}

impl Q3SourcePlayerEvent {
    pub fn kind() -> &'static str {
        "player-event"
    }
}

use quake_content::q3_client_effects::{
    damage_byte, damage_feedback as client_effects_damage_count, PAIN_DEBOUNCE,
};
use quake_movement::constants::EntityEvent;

/// Arguments to `spawnPlayer(entity, pose)` in
/// `src/app/bootstrap/simulation/q3/types.ts` (`Q3SourceHost::spawnPlayer`).
/// The pose is `SpawnPose { origin, angles }` in
/// `src/content/q3/team-arena/client-spawn.ts`; `time` is the spawn frame
/// time from `ClientSpawnFrame`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3SpawnArguments {
    pub actor_slot: u32,
    pub actor_generation: u32,
    pub entity_number: i32,
    pub origin: [f64; 3],
    pub angles: [f64; 3],
    pub time: f64,
}

/// Spawned-player record: the result of `clientSpawn` in
/// `src/content/q3/team-arena/client-spawn.ts`. `spawn_entity_number` is the
/// selected `SpawnPoint::entity` (`useTargets` source), `None` for the
/// intermission point where no spawn entity is selected. `health` is
/// `max_health + 25` and `max_health` is the handicap value clamped to 1..=100.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3SpawnPlayer {
    pub actor_slot: u32,
    pub actor_generation: u32,
    pub entity_number: i32,
    pub spawn_entity_number: Option<i32>,
    pub origin: [f64; 3],
    pub angles: [f64; 3],
    pub health: i32,
    pub max_health: i32,
    pub time: f64,
}

impl Q3SpawnArguments {
    pub fn kind() -> &'static str {
        "spawn-arguments"
    }
}

impl Q3SpawnPlayer {
    pub fn kind() -> &'static str {
        "spawn-player"
    }
}

/// Predictable entity event: one slot of the two-slot ring consumed by
/// `clientEvents` in `src/content/q3/team-arena/client-events.ts` and
/// published by `sendPendingPredictableEvents` in
/// `src/content/q3/team-arena/client-effects.ts`. `event` is the raw
/// `ps.events` value `event | ((sequence & 3) << 8)`; `parameter` is the
/// matching `eventParm`. The numeric space is `EntityEvent` in
/// `quake-movement` (`movement/q3/constants.ts`); the field stays `i32` so
/// unknown future values round-trip like the TS wire values.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3EntityEvent {
    pub actor_slot: u32,
    pub actor_generation: u32,
    pub entity_number: i32,
    pub event: i32,
    pub parameter: i32,
    pub origin: [f64; 3],
    pub time: f64,
}

/// Q3 water transition: `setWaterLevel` plus `waterEvents(previous)` in
/// `src/movement/q3/move.ts`. `water_level` is 0..=3 and `water_type` the
/// contents value when submerged.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3WaterTransition {
    pub previous_level: i32,
    pub water_level: i32,
    pub water_type: i32,
}

impl Q3EntityEvent {
    pub fn kind() -> &'static str {
        "q3-entity-event"
    }
}

impl Q3WaterTransition {
    pub fn kind() -> &'static str {
        "water-transition"
    }

    /// Events emitted by `waterEvents` for this transition.
    pub fn events(&self) -> Vec<EntityEvent> {
        q3_water_events(self.previous_level, self.water_level)
    }
}

/// Port of `waterEvents` in `src/movement/q3/move.ts`.
pub fn q3_water_events(previous_level: i32, water_level: i32) -> Vec<EntityEvent> {
    let mut events = Vec::new();
    if previous_level == 0 && water_level != 0 {
        events.push(EntityEvent::WaterTouch);
    }
    if previous_level != 0 && water_level == 0 {
        events.push(EntityEvent::WaterLeave);
    }
    if previous_level != 3 && water_level == 3 {
        events.push(EntityEvent::WaterUnder);
    }
    if previous_level == 3 && water_level != 3 {
        events.push(EntityEvent::WaterClear);
    }
    events
}

/// Damage event published by `damageFeedback` in
/// `src/content/q3/team-arena/client-effects.ts`: `addEvent(player, EV_PAIN,
/// player.health)`. `event` is `EntityEvent::Pain` as a raw value and
/// `parameter` is the victim health.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3DamageEvent {
    pub actor_slot: u32,
    pub actor_generation: u32,
    pub entity_number: i32,
    pub event: i32,
    pub parameter: i32,
    pub origin: [f64; 3],
    pub time: f64,
}

/// Impact context for `missileHitPlayer` / `missileHitWall` in
/// `src/content/q3/presentation/weapons.ts`. `entity_number` is the shooter
/// (`clientNum`, 0 for non-player) and `other_entity_number` the hit entity
/// (player target, or `-1` for a wall). `surface_flags` selects the wall
/// impact sound (`SURF_METALSTEPS` -> metal).
#[derive(Clone, Debug, PartialEq)]
pub struct Q3ImpactContext {
    pub actor_slot: u32,
    pub actor_generation: u32,
    pub entity_number: i32,
    pub other_entity_number: i32,
    pub weapon: i32,
    pub position: [f64; 3],
    pub direction: [f64; 3],
    pub normal: [f64; 3],
    pub surface_flags: i32,
    pub time: f64,
}

/// Damage-feedback state computed by `damageFeedback` in
/// `src/content/q3/team-arena/client-effects.ts`: direction bytes, count and
/// damage-event index. `pain` records whether the `EV_PAIN` event fired.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3DamageFeedback {
    pub actor_slot: u32,
    pub actor_generation: u32,
    pub entity_number: i32,
    pub damage_pitch: i32,
    pub damage_yaw: i32,
    pub damage_count: i32,
    pub damage_event: i32,
    pub pain: bool,
    pub time: f64,
}

impl Q3DamageEvent {
    pub fn kind() -> &'static str {
        "damage-event"
    }
}

impl Q3ImpactContext {
    pub fn kind() -> &'static str {
        "impact-context"
    }
}

impl Q3DamageFeedback {
    pub fn kind() -> &'static str {
        "damage-feedback"
    }
}

/// `damageFeedback` count: `min(255, trunc(blood + armor))`, delegated to
/// the `quake-content` kernel so the formula is not duplicated here.
pub fn q3_damage_feedback_count(blood: f64, armor: f64) -> i32 {
    client_effects_damage_count(blood, armor)
}

/// `damageFeedback` direction bytes: `trunc((angle / 360) * 256)`, delegated
/// to the `quake-content` kernel.
pub fn q3_damage_bytes(pitch_degrees: f64, yaw_degrees: f64) -> (i32, i32) {
    (damage_byte(pitch_degrees), damage_byte(yaw_degrees))
}

/// World-direction sentinel in `damageFeedback` (`damageFromWorld`).
pub const Q3_DAMAGE_FROM_WORLD: (i32, i32) = (255, 255);

/// Pain debounce in `damageFeedback` (milliseconds).
pub const Q3_DAMAGE_PAIN_DEBOUNCE: i32 = PAIN_DEBOUNCE;
