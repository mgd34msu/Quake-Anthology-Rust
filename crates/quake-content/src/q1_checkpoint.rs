// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 foundation checkpoint kernels. Pure core of
//! `src/content/q1/foundation/checkpoint.ts`: the captured source-field
//! table and checkpoint format constants.

/// Checkpoint format tag.
pub const CHECKPOINT_FORMAT: &str = "q1-foundation";
/// Checkpoint versions.
pub const CHECKPOINT_VERSIONS: [i32; 2] = [5, 6];
/// Legacy animation modes.
pub const LEGACY_ANIMATION_MODES: [&str; 7] =
    ["stand", "walk", "run", "attack", "leap", "pain", "death"];

/// Captured source fields in capture order (scalar fields).
pub const CAPTURED_SCALARS: [&str; 28] = [
    "model",
    "frame",
    "skin",
    "effects",
    "solid",
    "movement",
    "target",
    "targetname",
    "killtarget",
    "message",
    "delay",
    "spawnflags",
    "sounds",
    "wait",
    "speed",
    "damage",
    "maxHealth",
    "aimedDamage",
    "nextThink",
    "originalModel",
    "state",
    "attackFinished",
    "count",
    "activated",
    "projectile",
    "projectileWeapon",
    "waterLevel",
    "waterType",
];

/// Captured vector fields in capture order.
pub const CAPTURED_VECTORS: [&str; 6] = ["pos1", "pos2", "dest1", "dest2", "movedir", "mangle"];

/// Captured misc fields: movementFlags, idealYaw, yawSpeed, attackState,
/// angularVelocity, triggerBounds.
pub const CAPTURED_MISC: [&str; 6] = [
    "movementFlags",
    "idealYaw",
    "yawSpeed",
    "attackState",
    "angularVelocity",
    "triggerBounds",
];

/// Total captured source fields (28 + 6 + 6 = 40).
pub fn captured_field_count() -> usize {
    CAPTURED_SCALARS.len() + CAPTURED_VECTORS.len() + CAPTURED_MISC.len()
}

/// Checkpoint version 6 saves the animation in the base controller.
pub fn foundation_version(legacy: bool) -> i32 {
    if legacy {
        5
    } else {
        6
    }
}

/// Legacy animation mode validity.
pub fn valid_legacy_mode(mode: &str) -> bool {
    LEGACY_ANIMATION_MODES.contains(&mode)
}

// ---- Live leg: `captureFoundation` / `restoreFoundation` over
// `Q1EntityServices` (ports the TS source-state capture + restore
// checks; shared bodies are the actor `origin`/`velocity` words here).
// Saved-reference integrity (`saveQ1Actor`, per-family callback
// resolution, door-group membership) rides this leg. Checkpoint
// words with no service home yet (players, state extensions, basis,
// monster totals, sight, intermission, legacy animations) stay a
// remainder until `Q1EntityServices` grows those tables.

use crate::q1_precache::PrecacheTables;

/// Saved callback names (`Q1SavedCallbacks`).
#[derive(Clone, Debug, PartialEq)]
pub struct SavedCallbacks {
    pub think: Option<String>,
    pub use_: Option<String>,
    pub touch: Option<String>,
    pub pain: Option<String>,
    pub die: Option<String>,
    pub blocked: Option<String>,
    pub path_end: Option<String>,
}

/// Saved source state: every captured builtin (`captureEntitySourceState`).
#[derive(Clone, Debug, PartialEq)]
pub struct SavedSourceState {
    pub model: String,
    pub frame: i32,
    pub skin: i32,
    pub effects: i32,
    pub solid: String,
    pub movement: String,
    pub target: String,
    pub targetname: String,
    pub killtarget: String,
    pub message: String,
    pub delay: f64,
    pub spawnflags: f64,
    pub sounds: f64,
    pub wait: f64,
    pub speed: f64,
    pub damage: f64,
    pub max_health: f64,
    pub aimed_damage: bool,
    pub next_think: f64,
    pub original_model: String,
    pub pos1: [f64; 3],
    pub pos2: [f64; 3],
    pub dest1: [f64; 3],
    pub dest2: [f64; 3],
    pub movedir: [f64; 3],
    pub mangle: [f64; 3],
    pub state: String,
    pub bounds_min: [f64; 3],
    pub bounds_max: [f64; 3],
    pub attack_finished: f64,
    pub count: f64,
    pub activated: bool,
    pub projectile: Option<String>,
    pub projectile_weapon: Option<String>,
    pub angular_velocity: [f64; 3],
    pub water_level: i32,
    pub water_type: i32,
    pub movement_flags: i32,
    pub ideal_yaw: f64,
    pub yaw_speed: f64,
    pub attack_state: String,
}

/// Saved monster words (`Q1Monster` subset over actor fields).
#[derive(Clone, Debug, PartialEq)]
pub struct SavedMonster {
    pub species: Option<String>,
    pub mode: String,
    pub enemy: Option<u64>,
    pub old_enemy: Option<u64>,
    pub path: String,
    pub pause_until: f64,
    pub attack_finished: f64,
    pub pain_finished: f64,
    pub search_until: f64,
    pub refired: bool,
}

/// Saved entity (`Q1SavedEntity`).
#[derive(Clone, Debug, PartialEq)]
pub struct SavedEntity {
    pub token: u64,
    pub slot: u32,
    pub classname: String,
    pub source_ordinal: Option<usize>,
    pub state: SavedSourceState,
    pub fields: Vec<(String, String)>,
    pub references: Vec<(String, Option<quake_contracts::session::SavedActorId>)>,
    pub owner: Option<u64>,
    pub activator: Option<u64>,
    pub door_group: Vec<u64>,
    pub monster: Option<SavedMonster>,
    pub move_done: Option<([f64; 3], String)>,
    pub callbacks: SavedCallbacks,
}

/// Saved source checkpoint (`Q1FoundationCheckpoint`).
#[derive(Clone, Debug, PartialEq)]
pub struct FoundationCheckpoint {
    pub format: String,
    pub version: i32,
    pub edition: String,
    pub provider: String,
    pub precaches: PrecacheTables,
    pub time: f64,
    pub frame_seconds: f64,
    pub force_retouch: i32,
    pub sequence: u64,
    pub next_dynamic_slot: u32,
    pub total_secrets: i32,
    pub found_secrets: i32,
    pub map_name: String,
    pub world: Option<u64>,
    pub entities: Vec<SavedEntity>,
}

/// `saveQ1Actor`: project a live actor handle to its saved
/// slot/generation pair (`null` stays `None`).
pub fn save_q1_actor(
    actor: Option<&quake_contracts::identity::ActorId>,
) -> Option<quake_contracts::session::SavedActorId> {
    actor.map(|actor| quake_contracts::session::SavedActorId {
        slot: actor.slot(),
        generation: actor.generation(),
    })
}

/// `captureEntitySourceState`: every captured builtin source field.
pub fn capture_entity_source_state(actor: &crate::q1_entity::Q1Actor) -> SavedSourceState {
    SavedSourceState {
        model: actor.model.clone(),
        frame: actor.frame,
        skin: actor.skin,
        effects: actor.effects,
        solid: actor.solid.clone(),
        movement: actor.movement.clone(),
        target: actor.target.clone(),
        targetname: actor.targetname.clone(),
        killtarget: actor.killtarget.clone(),
        message: actor.message.clone(),
        delay: actor.delay,
        spawnflags: actor.spawnflags,
        sounds: actor.sounds,
        wait: actor.wait,
        speed: actor.speed,
        damage: actor.damage,
        max_health: actor.max_health,
        aimed_damage: actor.aimed_damage,
        next_think: actor.next_think,
        original_model: actor.original_model.clone(),
        pos1: actor.pos1,
        pos2: actor.pos2,
        dest1: actor.dest1,
        dest2: actor.dest2,
        movedir: actor.movedir,
        mangle: actor.mangle,
        state: actor.state.clone(),
        bounds_min: actor.bounds_min,
        bounds_max: actor.bounds_max,
        attack_finished: actor.attack_finished,
        count: actor.count,
        activated: actor.activated,
        projectile: actor.projectile.clone(),
        projectile_weapon: actor.projectile_weapon.clone(),
        angular_velocity: actor.angular_velocity,
        water_level: actor.water_level,
        water_type: actor.water_type,
        movement_flags: actor.movement_flags,
        ideal_yaw: actor.ideal_yaw,
        yaw_speed: actor.yaw_speed,
        attack_state: actor.attack_state.clone(),
    }
}

fn capture_entity(actor: &crate::q1_entity::Q1Actor) -> SavedEntity {
    let monster = actor.monster_species.clone().map(|species| SavedMonster {
        species: Some(species),
        mode: actor.monster_mode.clone(),
        enemy: actor.monster_enemy,
        old_enemy: actor.monster_old_enemy,
        path: actor.monster_path.clone(),
        pause_until: actor.monster_pause_until,
        attack_finished: actor.monster_attack_finished,
        pain_finished: actor.monster_pain_finished,
        search_until: actor.monster_search_until,
        refired: actor.monster_refired,
    });
    let move_done = match (&actor.move_destination, &actor.move_done) {
        (Some(dest), Some(done)) => Some((*dest, done.clone())),
        _ => None,
    };
    // TS maps iterate in insertion order; the actor maps here are
    // hash maps, so sort by key to keep checkpoints deterministic.
    let mut references: Vec<(String, Option<quake_contracts::session::SavedActorId>)> = actor
        .references
        .iter()
        .map(|(k, v)| (k.clone(), save_q1_actor(Some(v))))
        .collect();
    references.sort_by(|a, b| a.0.cmp(&b.0));
    let mut fields: Vec<(String, String)> =
        actor.fields.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
    fields.sort();
    SavedEntity {
        token: actor.token,
        slot: actor.slot,
        classname: actor.classname.clone(),
        source_ordinal: actor.source_ordinal,
        state: capture_entity_source_state(actor),
        fields,
        references,
        owner: actor.owner,
        activator: actor.activator,
        door_group: actor.door_group.clone(),
        monster,
        move_done,
        callbacks: SavedCallbacks {
            think: actor.think.clone(),
            use_: actor.use_.clone(),
            touch: actor.touch.clone(),
            pain: actor.pain.clone(),
            die: actor.die.clone(),
            blocked: actor.blocked.clone(),
            path_end: actor.path_end.clone(),
        },
    }
}

/// `captureFoundation`: snapshot every live actor plus the game scalars.
pub fn capture_foundation(game: &crate::q1_entity_services::Q1EntityServices) -> FoundationCheckpoint {
    FoundationCheckpoint {
        format: CHECKPOINT_FORMAT.to_string(),
        version: 6,
        edition: if game.edition_rerelease { "rerelease".to_string() } else { "classic".to_string() },
        provider: game.map_name.clone(),
        precaches: game.precaches.snapshot(),
        time: game.time,
        frame_seconds: game.frame_seconds,
        force_retouch: game.force_retouch,
        sequence: game.sequence,
        next_dynamic_slot: game.next_dynamic_slot,
        total_secrets: game.total_secrets,
        found_secrets: game.found_secrets,
        map_name: game.map_name.clone(),
        world: game.world_token,
        entities: game.entities.iter().map(capture_entity).collect(),
    }
}

/// Fallible `captureFoundation`: TS `saveEntity` throws when a move
/// has no named completion. The infallible capture above keeps its
/// existing callers and drops such a move instead.
pub fn try_capture_foundation(
    game: &crate::q1_entity_services::Q1EntityServices,
) -> Result<FoundationCheckpoint, String> {
    for actor in &game.entities {
        if actor.move_destination.is_some() && actor.move_done.is_none() {
            return Err("Q1 move has no named completion".to_string());
        }
    }
    Ok(capture_foundation(game))
}

fn apply_state(actor: &mut crate::q1_entity::Q1Actor, state: &SavedSourceState) {
    actor.model = state.model.clone();
    actor.frame = state.frame;
    actor.skin = state.skin;
    actor.effects = state.effects;
    actor.solid = state.solid.clone();
    actor.movement = state.movement.clone();
    actor.target = state.target.clone();
    actor.set_targetname(state.targetname.clone());
    actor.killtarget = state.killtarget.clone();
    actor.message = state.message.clone();
    actor.delay = state.delay;
    actor.spawnflags = state.spawnflags;
    actor.sounds = state.sounds;
    actor.wait = state.wait;
    actor.speed = state.speed;
    actor.damage = state.damage;
    actor.max_health = state.max_health;
    actor.aimed_damage = state.aimed_damage;
    actor.next_think = state.next_think;
    actor.original_model = state.original_model.clone();
    actor.pos1 = state.pos1;
    actor.pos2 = state.pos2;
    actor.dest1 = state.dest1;
    actor.dest2 = state.dest2;
    actor.movedir = state.movedir;
    actor.mangle = state.mangle;
    actor.state = state.state.clone();
    actor.bounds_min = state.bounds_min;
    actor.bounds_max = state.bounds_max;
    actor.attack_finished = state.attack_finished;
    actor.count = state.count;
    actor.activated = state.activated;
    actor.projectile = state.projectile.clone();
    actor.projectile_weapon = state.projectile_weapon.clone();
    actor.angular_velocity = state.angular_velocity;
    actor.water_level = state.water_level;
    actor.water_type = state.water_type;
    actor.movement_flags = state.movement_flags;
    actor.ideal_yaw = state.ideal_yaw;
    actor.yaw_speed = state.yaw_speed;
    actor.attack_state = state.attack_state.clone();
}

/// `restoreFoundation`: re-attach saved actors around the existing
/// authority tables. Never runs a spawn function. Validates format,
/// version, edition, freshness, precaches, duplicate actors,
/// door-group membership, and per-family callback registration.
pub fn restore_foundation(
    game: &mut crate::q1_entity_services::Q1EntityServices,
    checkpoint: &FoundationCheckpoint,
) -> Result<(), String> {
    if checkpoint.format != CHECKPOINT_FORMAT
        || (checkpoint.version != 5 && checkpoint.version != 6)
        || checkpoint.edition != if game.edition_rerelease { "rerelease" } else { "classic" }
        || checkpoint.provider != game.map_name
    {
        return Err("Incompatible Q1 source checkpoint".to_string());
    }
    if !game.entities.is_empty() {
        return Err("Restore Q1 source state into a fresh provider".to_string());
    }
    game.precaches.restore(&checkpoint.precaches)?;
    let mut seen_tokens: std::collections::HashSet<u64> = std::collections::HashSet::new();
    for saved in &checkpoint.entities {
        if saved.classname.is_empty() || !seen_tokens.insert(saved.token) {
            return Err("Q1 restored source-slot mismatch".to_string());
        }
    }
    for saved in &checkpoint.entities {
        for door in &saved.door_group {
            if !seen_tokens.contains(door) {
                return Err("Saved Q1 source reference points outside source entities".to_string());
            }
        }
        if let Some(name) = &saved.callbacks.think {
            game.named.require_action(name)?;
        }
        if let Some(name) = &saved.callbacks.use_ {
            game.named.require_use(name)?;
        }
        if let Some(name) = &saved.callbacks.touch {
            game.named.require_touch(name)?;
        }
        if let Some(name) = &saved.callbacks.pain {
            game.named.require_pain(name)?;
        }
        if let Some(name) = &saved.callbacks.die {
            game.named.require_die(name)?;
        }
        if let Some(name) = &saved.callbacks.blocked {
            game.named.require_blocked(name)?;
        }
        if let Some(name) = &saved.callbacks.path_end {
            game.named.require_action(name)?;
        }
        if let Some((_, done)) = &saved.move_done {
            game.named.require_action(done)?;
        }
    }
    for saved in &checkpoint.entities {
        game.attach_existing(saved.token, saved.slot, &saved.classname, None, saved.source_ordinal)?;
        if let Some(actor) = game.entity_mut(saved.token) {
            apply_state(actor, &saved.state);
            actor.fields = saved.fields.iter().cloned().collect();
            // `saved.references` targets re-mint through the host
            // session registry (`referenceSaved`); no identity owner
            // is reachable in this crate, so the map stays empty
            // here (host remainder).
            actor.owner = saved.owner;
            actor.activator = saved.activator;
            actor.door_group = saved.door_group.clone();
            if let Some(monster) = &saved.monster {
                actor.monster_species = monster.species.clone();
                actor.monster_mode = monster.mode.clone();
                actor.monster_enemy = monster.enemy;
                actor.monster_old_enemy = monster.old_enemy;
                actor.monster_path = monster.path.clone();
                actor.monster_pause_until = monster.pause_until;
                actor.monster_attack_finished = monster.attack_finished;
                actor.monster_pain_finished = monster.pain_finished;
                actor.monster_search_until = monster.search_until;
                actor.monster_refired = monster.refired;
            }
            if let Some((destination, done)) = &saved.move_done {
                actor.move_destination = Some(*destination);
                actor.move_done = Some(done.clone());
            }
            actor.think = saved.callbacks.think.clone();
            actor.use_ = saved.callbacks.use_.clone();
            actor.touch = saved.callbacks.touch.clone();
            actor.pain = saved.callbacks.pain.clone();
            actor.die = saved.callbacks.die.clone();
            actor.blocked = saved.callbacks.blocked.clone();
            actor.path_end = saved.callbacks.path_end.clone();
        }
    }
    if let Some(world) = checkpoint.world {
        if game.entity(world).is_none() {
            return Err("Saved Q1 source reference points outside source entities".to_string());
        }
        game.world_token = Some(world);
    }
    game.time = checkpoint.time;
    game.frame_seconds = checkpoint.frame_seconds;
    game.force_retouch = checkpoint.force_retouch;
    game.sequence = checkpoint.sequence;
    game.next_dynamic_slot = checkpoint.next_dynamic_slot;
    game.total_secrets = checkpoint.total_secrets;
    game.found_secrets = checkpoint.found_secrets;
    game.map_name = checkpoint.map_name.clone();
    Ok(())
}

#[cfg(test)]
mod q1_checkpoint_tests {
    use super::*;

    #[test]
    fn tables() {
        assert_eq!(CHECKPOINT_FORMAT, "q1-foundation");
        assert_eq!(CHECKPOINT_VERSIONS, [5, 6]);
        assert_eq!(LEGACY_ANIMATION_MODES.len(), 7);
        assert_eq!(CAPTURED_SCALARS.len(), 28);
        assert_eq!(CAPTURED_VECTORS.len(), 6);
        assert_eq!(CAPTURED_MISC.len(), 6);
        assert_eq!(captured_field_count(), 40);
        assert_eq!(CAPTURED_SCALARS[0], "model");
        assert_eq!(CAPTURED_VECTORS[0], "pos1");
        assert_eq!(CAPTURED_MISC[5], "triggerBounds");
        assert_eq!(foundation_version(true), 5);
        assert_eq!(foundation_version(false), 6);
        assert!(valid_legacy_mode("walk"));
        assert!(!valid_legacy_mode("jump"));
    }

    #[test]
    fn capture_restore_roundtrip() {
        use crate::q1_callbacks::Q1CallbackHandlers;
        use std::sync::Arc;
        let mut game = crate::q1_entity_services::Q1EntityServices::default();
        game.map_name = "start".to_string();
        game.time = 12.5;
        let world = game.create("worldspawn", None, None);
        game.world_token = Some(world);
        let token = game.create("monster_knight", None, None);
        if let Some(actor) = game.entity_mut(token) {
            actor.model = "progs/knight.mdl".to_string();
            actor.frame = 7;
            actor.count = 3.0;
            actor.fields.insert("infected".to_string(), "1".to_string());
            actor.owner = Some(world);
            actor.monster_species = Some("knight".to_string());
            actor.monster_enemy = Some(world);
            actor.think = Some("test:think".to_string());
        }
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(|_, _| Ok(())));
        game.named.register("test:think", h).unwrap();
        let checkpoint = capture_foundation(&game);
        assert_eq!(checkpoint.version, 6);
        assert_eq!(checkpoint.entities.len(), 2);
        assert_eq!(checkpoint.entities[1].token, token);
        assert_eq!(checkpoint.entities[1].state.frame, 7);
        assert_eq!(checkpoint.time, 12.5);
        // Restore into a fresh provider with the same map/edition.
        let mut fresh = crate::q1_entity_services::Q1EntityServices::default();
        fresh.map_name = "start".to_string();
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(|_, _| Ok(())));
        fresh.named.register("test:think", h).unwrap();
        restore_foundation(&mut fresh, &checkpoint).unwrap();
        let restored = fresh.entity(token).expect("restored");
        assert_eq!(restored.model, "progs/knight.mdl");
        assert_eq!(restored.frame, 7);
        assert_eq!(restored.count, 3.0);
        assert_eq!(restored.owner, Some(world));
        assert_eq!(restored.think.as_deref(), Some("test:think"));
        assert_eq!(restored.monster_species.as_deref(), Some("knight"));
        assert_eq!(fresh.time, 12.5);
        assert_eq!(fresh.world_token, Some(world));
        // Incompatible version.
        let mut bad = checkpoint.clone();
        bad.version = 4;
        let mut fresh2 = crate::q1_entity_services::Q1EntityServices::default();
        fresh2.map_name = "start".to_string();
        assert_eq!(
            restore_foundation(&mut fresh2, &bad).unwrap_err(),
            "Incompatible Q1 source checkpoint"
        );
        // Non-fresh provider.
        let mut stale = crate::q1_entity_services::Q1EntityServices::default();
        stale.map_name = "start".to_string();
        stale.create("worldspawn", None, None);
        assert_eq!(
            restore_foundation(&mut stale, &checkpoint).unwrap_err(),
            "Restore Q1 source state into a fresh provider"
        );
        // Unknown callback.
        let mut orphan = crate::q1_entity_services::Q1EntityServices::default();
        orphan.map_name = "start".to_string();
        assert_eq!(
            restore_foundation(&mut orphan, &checkpoint).unwrap_err(),
            "Unknown Q1 saved callback: test:think"
        );
    }
}
