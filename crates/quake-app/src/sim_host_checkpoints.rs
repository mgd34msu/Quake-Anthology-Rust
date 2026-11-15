// SPDX-License-Identifier: GPL-2.0-or-later
//! Checkpoint simulation hosts (app-level registration + capture).
//! NEEDS-LIB-REGISTRATION: pub mod sim_host_checkpoints; in crates/quake-app/src/lib.rs
//!
//! Ports the live registration/host/dispatch layer for the
//! simulation checkpoints that had no Rust counterpart under
//! `src/app/bootstrap/simulation/`:
//! - `equipment-checkpoint.ts` (`readHandGrenadeRuntimeCheckpoint`)
//! - `grapple-checkpoint.ts` (`readGrappleRuntimeCheckpoint`)
//! - `monster-checkpoint.ts` (foreign Q1/Q2 + selected readers)
//! - `player-checkpoint.ts` (`captureMovementPlayer`,
//!   `readMovementPlayer`, `readQ3Character`, `readQ1Travel`,
//!   `readQ2View`, `saveHit`/`readHit`)
//! - `weapon-slot-checkpoint.ts` (`readWeaponSlotState`,
//!   `readWeaponSlots`, `readGrappleWeaponState`)
//!
//! `quake-persistence` already owns every field-level reader
//! (`equipment_checkpoint`, `grapple_checkpoint`,
//! `monster_checkpoint`, `player_checkpoint`,
//! `weapon_slot_checkpoints`). This module owns the app-level
//! layer the TS files provide: the checkpoint kind registry,
//! source-kind dispatch, version gates, and the capture-side
//! writers (`captureMovementPlayer` / `saveHit` / `saveMovement`)
//! that the persistence readers round-trip through.

use serde_json::{json, Value};

use quake_contracts::gameplay::{
    ArsenalIntent, InventoryCountPolicy, InventoryEntry, SourceArithmetic,
};
use quake_contracts::identity::{ActorId, IdentityOwner};
use quake_contracts::math::{bounds, vec3, Bounds, Vec3};
use quake_contracts::movement::{
    ActorAnimationState, AnimationState, ArsenalState, MovementState, Q1MovementState,
    Q3MovementState, QwMovementState, WeaponState,
};
use quake_contracts::protocol::{Q1UserCommand, Q2MovementState as ContractQ2State};
use quake_contracts::scene_trace::TraceHit;
use quake_contracts::time::SourceTime;

use quake_persistence::equipment_checkpoint::{
    read_hand_grenade_runtime_checkpoint, HandGrenadeRuntimeCheckpoint,
};
use quake_persistence::grapple_checkpoint::read_grapple_runtime_checkpoint;
use quake_persistence::monster_checkpoint::{
    read_foreign_q1_world_checkpoint, read_foreign_q2_world_checkpoint,
    read_selected_monsters_checkpoint,
};
use quake_persistence::player_checkpoint::{
    read_animation, read_hit, read_movement, read_q1_travel, read_q2_view, read_q3_character,
    read_weapon, SavedMovementPlayer,
};
use quake_persistence::save_image::SavedActorId;
use quake_persistence::save_value::{SaveFormatError, SaveReader};
use quake_persistence::weapon_slot_checkpoints::{
    read_grapple_weapon_state, read_weapon_slot_state, read_weapon_slots, GrappleWeaponState,
    WeaponSlotCheckpoint, WeaponSlotState,
};

// ---------------------------------------------------------------------------
// Registration: checkpoint kinds, names and versions
// ---------------------------------------------------------------------------

/// Registered simulation checkpoint kinds (TS module of origin).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckpointKind {
    EquipmentRuntime,
    GrappleRuntime,
    ForeignQ1World,
    ForeignQ2World,
    SelectedMonsters,
    MovementPlayer,
    Q3Character,
    Q1Travel,
    Q2PlayerView,
    WeaponSlotState,
    GrappleWeaponState,
}

impl CheckpointKind {
    /// Registry name matching the TS reader file stem.
    pub fn name(self) -> &'static str {
        match self {
            CheckpointKind::EquipmentRuntime => "equipment-checkpoint",
            CheckpointKind::GrappleRuntime => "grapple-checkpoint",
            CheckpointKind::ForeignQ1World => "foreign-q1-world",
            CheckpointKind::ForeignQ2World => "foreign-q2-world",
            CheckpointKind::SelectedMonsters => "selected-monsters",
            CheckpointKind::MovementPlayer => "movement-player",
            CheckpointKind::Q3Character => "q3-character",
            CheckpointKind::Q1Travel => "q1-travel",
            CheckpointKind::Q2PlayerView => "q2-player-view",
            CheckpointKind::WeaponSlotState => "weapon-slot-state",
            CheckpointKind::GrappleWeaponState => "grapple-weapon-state",
        }
    }

    /// Checkpoint version literal asserted by the TS reader.
    pub fn version(self) -> i64 {
        match self {
            CheckpointKind::EquipmentRuntime => 1,
            CheckpointKind::GrappleRuntime => 2,
            CheckpointKind::ForeignQ1World => 1,
            CheckpointKind::ForeignQ2World => 1,
            CheckpointKind::SelectedMonsters => 2,
            CheckpointKind::MovementPlayer => 1,
            CheckpointKind::Q3Character => 1,
            CheckpointKind::Q1Travel => 1,
            CheckpointKind::Q2PlayerView => 1,
            CheckpointKind::WeaponSlotState => 1,
            CheckpointKind::GrappleWeaponState => 1,
        }
    }
}

/// One registry row: checkpoint kind plus its version literal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CheckpointRegistration {
    pub kind: CheckpointKind,
    pub name: &'static str,
    pub version: i64,
}

/// The checkpoint registry, in TS audit order.
pub fn checkpoint_registrations() -> Vec<CheckpointRegistration> {
    vec![
        CheckpointRegistration {
            kind: CheckpointKind::EquipmentRuntime,
            name: CheckpointKind::EquipmentRuntime.name(),
            version: CheckpointKind::EquipmentRuntime.version(),
        },
        CheckpointRegistration {
            kind: CheckpointKind::GrappleRuntime,
            name: CheckpointKind::GrappleRuntime.name(),
            version: CheckpointKind::GrappleRuntime.version(),
        },
        CheckpointRegistration {
            kind: CheckpointKind::ForeignQ1World,
            name: CheckpointKind::ForeignQ1World.name(),
            version: CheckpointKind::ForeignQ1World.version(),
        },
        CheckpointRegistration {
            kind: CheckpointKind::ForeignQ2World,
            name: CheckpointKind::ForeignQ2World.name(),
            version: CheckpointKind::ForeignQ2World.version(),
        },
        CheckpointRegistration {
            kind: CheckpointKind::SelectedMonsters,
            name: CheckpointKind::SelectedMonsters.name(),
            version: CheckpointKind::SelectedMonsters.version(),
        },
        CheckpointRegistration {
            kind: CheckpointKind::MovementPlayer,
            name: CheckpointKind::MovementPlayer.name(),
            version: CheckpointKind::MovementPlayer.version(),
        },
        CheckpointRegistration {
            kind: CheckpointKind::Q3Character,
            name: CheckpointKind::Q3Character.name(),
            version: CheckpointKind::Q3Character.version(),
        },
        CheckpointRegistration {
            kind: CheckpointKind::Q1Travel,
            name: CheckpointKind::Q1Travel.name(),
            version: CheckpointKind::Q1Travel.version(),
        },
        CheckpointRegistration {
            kind: CheckpointKind::Q2PlayerView,
            name: CheckpointKind::Q2PlayerView.name(),
            version: CheckpointKind::Q2PlayerView.version(),
        },
        CheckpointRegistration {
            kind: CheckpointKind::WeaponSlotState,
            name: CheckpointKind::WeaponSlotState.name(),
            version: CheckpointKind::WeaponSlotState.version(),
        },
        CheckpointRegistration {
            kind: CheckpointKind::GrappleWeaponState,
            name: CheckpointKind::GrappleWeaponState.name(),
            version: CheckpointKind::GrappleWeaponState.version(),
        },
    ]
}

/// Fail closed when two registry rows share a name.
pub fn validate_checkpoint_registrations() -> Result<Vec<CheckpointRegistration>, String> {
    let registrations = checkpoint_registrations();
    let mut names: Vec<&str> = Vec::new();
    for registration in &registrations {
        if names.contains(&registration.name) {
            return Err(format!(
                "duplicate checkpoint registration {}",
                registration.name
            ));
        }
        names.push(registration.name);
    }
    Ok(registrations)
}

/// Assert the envelope version literal for a checkpoint kind.
pub fn check_checkpoint_version(kind: CheckpointKind, version: i64) -> Result<(), String> {
    if version != kind.version() {
        return Err(format!(
            "unsupported {} checkpoint version {version}",
            kind.name()
        ));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// equipment-checkpoint.ts
// ---------------------------------------------------------------------------

/// `readHandGrenadeRuntimeCheckpoint` dispatch (persistence reader
/// owns the version-1 literal and the glibc/mt19937 random gate).
pub fn read_equipment_runtime_checkpoint(
    reader: &SaveReader<'_>,
) -> Result<HandGrenadeRuntimeCheckpoint, SaveFormatError> {
    read_hand_grenade_runtime_checkpoint(reader)
}

// ---------------------------------------------------------------------------
// grapple-checkpoint.ts
// ---------------------------------------------------------------------------

/// Grapple checkpoint source kinds
/// (`source.kind` choice in `grapple-checkpoint.ts`).
pub const GRAPPLE_SOURCE_KINDS: [&str; 4] = ["q1-threewave", "q2-ctf", "q2-lmctf", "q3-qvm"];

/// Read the grapple source kind from a checkpoint value.
pub fn grapple_checkpoint_kind(value: &Value) -> Result<String, String> {
    let reader = SaveReader::new(value);
    let source = reader.field("source").map_err(|error| error.to_string())?;
    let kind = source.field("kind").map_err(|error| error.to_string())?;
    kind.choice(&GRAPPLE_SOURCE_KINDS)
        .map(|kind| kind.to_string())
        .map_err(|error| error.to_string())
}

/// `readGrappleRuntimeCheckpoint` dispatch. The persistence reader
/// owns the version-2 literal, the random gate, and the per-kind
/// source dispatch (`q1-threewave` / `q2-ctf` / `q2-lmctf` /
/// `q3-qvm`); this host only routes the call.
pub fn read_grapple_runtime_checkpoint_host(
    reader: &SaveReader<'_>,
) -> Result<quake_persistence::grapple_checkpoint::GrappleRuntimeCheckpoint, SaveFormatError> {
    read_grapple_runtime_checkpoint(reader)
}

// ---------------------------------------------------------------------------
// monster-checkpoint.ts
// ---------------------------------------------------------------------------

/// `readForeignQ2WorldCheckpoint` dispatch.
pub fn read_foreign_q2_world_checkpoint_host(
    reader: &SaveReader<'_>,
) -> Result<quake_persistence::monster_checkpoint::ForeignQ2WorldCheckpoint, SaveFormatError> {
    read_foreign_q2_world_checkpoint(reader)
}

/// `readForeignQ1WorldCheckpoint` dispatch.
pub fn read_foreign_q1_world_checkpoint_host(
    reader: &SaveReader<'_>,
) -> Result<quake_persistence::monster_checkpoint::ForeignQ1WorldCheckpoint, SaveFormatError> {
    read_foreign_q1_world_checkpoint(reader)
}

/// `readSelectedMonstersCheckpoint` dispatch.
pub fn read_selected_monsters_checkpoint_host(
    reader: &SaveReader<'_>,
) -> Result<quake_persistence::monster_checkpoint::SelectedMonstersCheckpoint, SaveFormatError> {
    read_selected_monsters_checkpoint(reader)
}

// ---------------------------------------------------------------------------
// player-checkpoint.ts: capture side (`saveHit`, `saveMovement`,
// `captureMovementPlayer`)
// ---------------------------------------------------------------------------

/// `savedActorId(actor)`: live actor → saved id wire form.
pub fn save_actor_id(actor: &ActorId) -> Value {
    json!({ "slot": actor.slot(), "generation": actor.generation() })
}

/// `saveHit`: live trace hit → saved wire form.
pub fn save_hit(hit: &TraceHit) -> Value {
    match hit {
        TraceHit::None => json!({ "kind": "none" }),
        TraceHit::World { model } => json!({ "kind": "world", "model": model }),
        TraceHit::Actor { actor } => json!({ "kind": "actor", "actor": save_actor_id(actor) }),
    }
}

fn save_vector(value: &Vec3) -> Value {
    json!({ "x": value.x, "y": value.y, "z": value.z })
}

fn save_bounds(value: &Bounds) -> Value {
    json!({ "min": save_vector(&value.min), "max": save_vector(&value.max) })
}

/// `saveMovement`: live movement state → saved wire form.
pub fn save_movement(state: &MovementState) -> Value {
    match state {
        MovementState::Q1Netquake(inner) => json!({
            "kind": "q1-netquake",
            "origin": save_vector(&inner.origin),
            "velocity": save_vector(&inner.velocity),
            "angles": save_vector(&inner.angles),
            "oldOrigin": save_vector(&inner.old_origin),
            "angularVelocity": save_vector(&inner.angular_velocity),
            "viewAngles": save_vector(&inner.view_angles),
            "punchAngles": save_vector(&inner.punch_angles),
            "moveType": inner.move_type,
            "flags": inner.flags,
            "ground": save_hit(&inner.ground),
            "waterLevel": inner.water_level,
            "waterType": inner.water_type,
            "teleportTimeSeconds": inner.teleport_time_seconds,
            "waterJumpDirection": save_vector(&inner.water_jump_direction),
            "idealPitch": inner.ideal_pitch,
            "fixAngle": inner.fix_angle,
            "health": inner.health,
        }),
        MovementState::Q1Quakeworld(inner) => json!({
            "kind": "q1-quakeworld",
            "origin": save_vector(&inner.origin),
            "velocity": save_vector(&inner.velocity),
            "angles": save_vector(&inner.angles),
            "oldButtons": inner.old_buttons,
            "waterJumpTimeSeconds": inner.water_jump_time_seconds,
            "dead": inner.dead,
            "spectator": inner.spectator,
            "ground": save_hit(&inner.ground),
        }),
        MovementState::Q2Classic(inner) => json!({
            "kind": "q2-classic",
            "type": inner.state_type,
            "originEighths": [inner.origin_eighths[0], inner.origin_eighths[1], inner.origin_eighths[2]],
            "velocityEighths": [inner.velocity_eighths[0], inner.velocity_eighths[1], inner.velocity_eighths[2]],
            "flags": inner.flags,
            "timeEightMilliseconds": inner.time_eight_milliseconds,
            "gravity": inner.gravity,
            "deltaAngleShorts": [inner.delta_angle_shorts[0], inner.delta_angle_shorts[1], inner.delta_angle_shorts[2]],
        }),
        MovementState::Q2Rerelease(inner) => json!({
            "kind": "q2-rerelease",
            "type": inner.state_type,
            "origin": save_vector(&inner.origin),
            "velocity": save_vector(&inner.velocity),
            "flags": inner.flags,
            "timeMilliseconds": inner.time_milliseconds,
            "gravity": inner.gravity,
            "deltaAngles": save_vector(&inner.delta_angles),
            "viewHeight": inner.view_height,
        }),
        MovementState::Q3(inner) => json!({
            "kind": "q3",
            "commandTimeMilliseconds": inner.command_time_milliseconds,
            "movementType": inner.movement_type,
            "bobCycle": inner.bob_cycle,
            "movementFlags": inner.movement_flags,
            "movementTimeMilliseconds": inner.movement_time_milliseconds,
            "origin": save_vector(&inner.origin),
            "velocity": save_vector(&inner.velocity),
            "gravity": inner.gravity,
            "speed": inner.speed,
            "deltaAngleWords": [inner.delta_angle_words[0], inner.delta_angle_words[1], inner.delta_angle_words[2]],
            "movementDirection": inner.movement_direction,
            "grapplePoint": save_vector(&inner.grapple_point),
            "flags": inner.flags,
            "viewAngles": save_vector(&inner.view_angles),
            "viewHeight": inner.view_height,
            "ground": save_hit(&inner.ground),
            "predictableEventSequence": inner.predictable_event_sequence,
            "jumpPad": inner.jump_pad.as_ref().map(save_actor_id),
            "movementFrame": inner.movement_frame,
            "jumpPadFrame": inner.jump_pad_frame,
        }),
    }
}

fn save_time(time: &SourceTime) -> Value {
    match time {
        SourceTime::Seconds(value) => json!({ "kind": "seconds", "value": value }),
        SourceTime::Milliseconds(value) => json!({ "kind": "milliseconds", "value": value }),
    }
}

fn save_weapon(state: &WeaponState) -> Value {
    match state {
        WeaponState::Q1 {
            frame,
            attack_finished_seconds,
            source_weapon,
        } => json!({
            "kind": "q1",
            "frame": frame,
            "attackFinishedSeconds": attack_finished_seconds,
            "sourceWeapon": source_weapon,
        }),
        WeaponState::Q2 {
            gun_frame,
            state,
            pending_weapon,
            machinegun_shots,
            grenade_time,
            grenade_blew_up,
        } => json!({
            "kind": "q2",
            "gunFrame": gun_frame,
            "state": state,
            "pendingWeapon": pending_weapon,
            "machinegunShots": machinegun_shots,
            "grenadeTime": save_time(grenade_time),
            "grenadeBlewUp": grenade_blew_up,
        }),
        WeaponState::Q3 {
            source_weapon,
            state,
            time_milliseconds,
        } => json!({
            "kind": "q3",
            "sourceWeapon": source_weapon,
            "state": state,
            "timeMilliseconds": time_milliseconds,
        }),
    }
}

fn save_inventory_entry(entry: &InventoryEntry) -> Value {
    let count_policy = match &entry.count_policy {
        None => Value::Null,
        Some(InventoryCountPolicy::Stack) => json!({ "kind": "stack" }),
        Some(InventoryCountPolicy::SourceCounter { arithmetic }) => json!({
            "kind": "source-counter",
            "arithmetic": match arithmetic {
                SourceArithmetic::Binary32 => "binary32",
                SourceArithmetic::Binary64 => "binary64",
                SourceArithmetic::Int32 => "int32",
            },
        }),
    };
    json!({
        "item": entry.item,
        "count": entry.count,
        "capacity": entry.capacity,
        "countPolicy": count_policy,
    })
}

fn save_arsenal(arsenal: &ArsenalState) -> Value {
    json!({
        "provider": arsenal.provider,
        "activeWeapon": arsenal.active_weapon,
        "state": save_weapon(&arsenal.state),
        "ammo": arsenal.ammo.iter().map(save_inventory_entry).collect::<Vec<_>>(),
    })
}

fn save_animation(animation: &ActorAnimationState) -> Value {
    let state = match &animation.state {
        AnimationState::Q1 {
            frame,
            next_frame_seconds,
        } => json!({ "kind": "q1", "frame": frame, "nextFrameSeconds": next_frame_seconds }),
        AnimationState::Q2 {
            frame,
            end_frame,
            priority,
            duck,
            run,
        } => json!({
            "kind": "q2",
            "frame": frame,
            "endFrame": end_frame,
            "priority": priority,
            "duck": duck,
            "run": run,
        }),
        AnimationState::Q3 {
            legs,
            torso,
            legs_timer_milliseconds,
            torso_timer_milliseconds,
        } => json!({
            "kind": "q3",
            "legs": legs,
            "torso": torso,
            "legsTimerMilliseconds": legs_timer_milliseconds,
            "torsoTimerMilliseconds": torso_timer_milliseconds,
        }),
    };
    json!({ "provider": animation.provider, "state": state })
}

/// Live movement-player snapshot captured by `captureMovementPlayer`.
#[derive(Clone, Debug, PartialEq)]
pub struct LiveMovementPlayer {
    pub character_definition: Option<(String, String)>,
    pub character_appearance: Option<(String, String)>,
    pub body_shape_base: Option<Bounds>,
    pub fixed_pose_active: bool,
    pub arsenal_intent: Option<ArsenalIntent>,
    pub net_quake_command: Option<Q1UserCommand>,
    pub actor: ActorId,
    pub client_slot: i64,
    pub state: MovementState,
    pub arsenal: ArsenalState,
    pub animation: ActorAnimationState,
    pub view_angles: Vec3,
    pub command_angles: Vec3,
    pub view_height: f64,
    pub bounds: Bounds,
    pub ground: TraceHit,
    pub water_level: f64,
    pub water_type: f64,
    pub intermission: bool,
    pub cutscene: Option<(Vec3, Vec3, Vec3)>,
    pub flight: bool,
    pub gravity_multiplier: f64,
    pub world_gravity: f64,
    pub buttons: f64,
    pub previous_buttons: f64,
    pub last_sequence: i64,
    pub last_weapon_seconds: f64,
}

/// `captureMovementPlayer` in `player-checkpoint.ts`: live player
/// → checkpoint value. Emits the version-1 envelope with explicit
/// nulls where the TS capture does.
pub fn capture_movement_player(player: &LiveMovementPlayer) -> Value {
    let arsenal_intent = match &player.arsenal_intent {
        None => Value::Null,
        Some(intent) => {
            let impulse = intent.impulse.unwrap_or(0.0);
            if impulse == 0.0 {
                Value::Null
            } else {
                json!({
                    "provider": intent.provider,
                    "weapon": null,
                    "useHoldable": false,
                    "impulse": impulse,
                })
            }
        }
    };
    let net_quake_command = match &player.net_quake_command {
        None => Value::Null,
        Some(command) => json!({
            "kind": "q1-netquake",
            "acknowledgedServerTimeSeconds": command.acknowledged_server_time_seconds,
            "viewAngles": save_vector(&command.view_angles),
            "forwardMove": command.forward_move,
            "sideMove": command.side_move,
            "upMove": command.up_move,
            "buttons": command.buttons,
            "impulse": command.impulse,
        }),
    };
    let character_definition = match &player.character_definition {
        None => Value::Null,
        Some((provider, content)) => json!({ "provider": provider, "content": content }),
    };
    let character_appearance = match &player.character_appearance {
        None => Value::Null,
        Some((provider, content)) => json!({ "provider": provider, "content": content }),
    };
    let body_shape_base = match &player.body_shape_base {
        None => Value::Null,
        Some(value) => save_bounds(value),
    };
    let cutscene = match &player.cutscene {
        None => Value::Null,
        Some((origin, angles, view_offset)) => json!({
            "origin": save_vector(origin),
            "angles": save_vector(angles),
            "viewOffset": save_vector(view_offset),
        }),
    };
    let mut out = json!({
        "version": 1,
        "bodyShapeBase": body_shape_base,
        "fixedPoseActive": player.fixed_pose_active,
        "arsenalIntent": arsenal_intent,
        "netQuakeCommand": net_quake_command,
        "actor": save_actor_id(&player.actor),
        "clientSlot": player.client_slot,
        "state": save_movement(&player.state),
        "arsenal": save_arsenal(&player.arsenal),
        "animation": save_animation(&player.animation),
        "viewAngles": save_vector(&player.view_angles),
        "commandAngles": save_vector(&player.command_angles),
        "viewHeight": player.view_height,
        "bounds": save_bounds(&player.bounds),
        "ground": save_hit(&player.ground),
        "waterLevel": player.water_level,
        "waterType": player.water_type,
        "intermission": player.intermission,
        "cutscene": cutscene,
        "flight": player.flight,
        "gravityMultiplier": player.gravity_multiplier,
        "worldGravity": player.world_gravity,
        "buttons": player.buttons,
        "previousButtons": player.previous_buttons,
        "lastSequence": player.last_sequence,
        "lastWeaponSeconds": player.last_weapon_seconds,
    });
    // TS readMovementPlayer omits characterDefinition when undefined;
    // writing explicit null fails "expected a record", so omit when None.
    if character_definition != Value::Null {
        out["characterDefinition"] = character_definition;
    }
    if character_appearance != Value::Null {
        out["characterAppearance"] = character_appearance;
    }
    out
}

/// `readHit`/`readMovement`/`readWeapon`/`readArsenal`/`readAnimation`
/// dispatch companions keep the persistence readers as the single
/// field-level implementation; these helpers re-export them under
/// the TS names for the host layer.
pub fn read_movement_hit(
    reader: &SaveReader<'_>,
    reference: &dyn Fn(SavedActorId) -> ActorId,
) -> Result<TraceHit, SaveFormatError> {
    read_hit(reader, reference)
}

pub fn read_movement_state(
    reader: &SaveReader<'_>,
    reference: &dyn Fn(SavedActorId) -> ActorId,
) -> Result<MovementState, SaveFormatError> {
    read_movement(reader, reference)
}

pub fn read_movement_weapon(reader: &SaveReader<'_>) -> Result<WeaponState, SaveFormatError> {
    read_weapon(reader)
}

/// `readMovementPlayer` with an identity owner resolving saved ids.
pub fn restore_movement_player(
    value: &Value,
    owner: &IdentityOwner,
) -> Result<SavedMovementPlayer, SaveFormatError> {
    let reader = SaveReader::new(value);
    quake_persistence::player_checkpoint::read_movement_player(&reader, &|saved: SavedActorId| {
        owner.actor(saved.slot as u32, saved.generation as u32)
    })
}

/// `readQ3Character` dispatch (persistence enforces the Q3
/// animation gate).
pub fn read_q3_character_checkpoint(
    reader: &SaveReader<'_>,
) -> Result<quake_persistence::player_checkpoint::Q3CharacterCheckpoint, SaveFormatError> {
    read_q3_character(reader)
}

/// `readQ1Travel` dispatch (persistence enforces the
/// `Q1_WEAPON_IDS` weapon gate).
pub fn read_q1_travel_checkpoint(
    reader: &SaveReader<'_>,
) -> Result<quake_persistence::player_checkpoint::Q1TravelState, SaveFormatError> {
    read_q1_travel(reader)
}

/// `readQ2View` dispatch.
pub fn read_q2_view_checkpoint(
    reader: &SaveReader<'_>,
) -> Result<quake_persistence::player_checkpoint::Q2PlayerView, SaveFormatError> {
    read_q2_view(reader)
}

/// `readAnimation` dispatch second use (character checkpoints).
pub fn read_actor_animation_state(
    reader: &SaveReader<'_>,
) -> Result<ActorAnimationState, SaveFormatError> {
    quake_persistence::player_checkpoint::read_actor_animation(reader)
}

#[allow(dead_code)]
fn _read_animation_keep(reader: &SaveReader<'_>) -> Result<AnimationState, SaveFormatError> {
    read_animation(reader)
}

// ---------------------------------------------------------------------------
// weapon-slot-checkpoint.ts
// ---------------------------------------------------------------------------

/// Weapon slot state kinds (`readWeaponSlotState` choice).
pub const WEAPON_SLOT_KINDS: [&str; 7] = [
    "active",
    "switching",
    "activating",
    "primary",
    "equipment",
    "holstering-primary",
    "holstering-equipment",
];

/// Read the weapon slot state kind from a checkpoint value.
pub fn weapon_slot_state_kind(value: &Value) -> Result<String, String> {
    SaveReader::new(value)
        .field("kind")
        .map_err(|error| error.to_string())
        .and_then(|kind| {
            kind.choice(&WEAPON_SLOT_KINDS)
                .map(|kind| kind.to_string())
                .map_err(|error| error.to_string())
        })
}

/// `readWeaponSlotState` dispatch.
pub fn read_weapon_slot_state_checkpoint(
    reader: &SaveReader<'_>,
) -> Result<WeaponSlotState, SaveFormatError> {
    read_weapon_slot_state(reader)
}

/// `readWeaponSlots` dispatch.
pub fn read_weapon_slots_checkpoint(
    reader: &SaveReader<'_>,
) -> Result<Vec<WeaponSlotCheckpoint>, SaveFormatError> {
    read_weapon_slots(reader)
}

/// `readGrappleWeaponState` dispatch.
pub fn read_grapple_weapon_state_checkpoint(
    reader: &SaveReader<'_>,
) -> Result<GrappleWeaponState, SaveFormatError> {
    read_grapple_weapon_state(reader)
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::math::Vec3 as V3;
    use quake_contracts::movement::Q1MovementState;

    fn qw_player(owner: &IdentityOwner) -> LiveMovementPlayer {
        LiveMovementPlayer {
            character_definition: None,
            character_appearance: None,
            body_shape_base: None,
            fixed_pose_active: false,
            arsenal_intent: None,
            net_quake_command: None,
            actor: owner.actor(4, 2),
            client_slot: 0,
            state: MovementState::Q1Quakeworld(QwMovementState {
                origin: V3 {
                    x: 1.0,
                    y: 2.0,
                    z: 3.0,
                },
                velocity: V3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                },
                angles: V3 {
                    x: 0.0,
                    y: 90.0,
                    z: 0.0,
                },
                old_buttons: 2,
                water_jump_time_seconds: 0.0,
                dead: false,
                spectator: 0,
                ground: TraceHit::World { model: 0 },
            }),
            arsenal: ArsenalState {
                provider: "q1:base".to_string(),
                active_weapon: None,
                state: WeaponState::Q1 {
                    frame: 1,
                    attack_finished_seconds: 0.0,
                    source_weapon: 2,
                },
                ammo: Vec::new(),
            },
            animation: ActorAnimationState {
                provider: "q1:base".to_string(),
                state: AnimationState::Q1 {
                    frame: 5,
                    next_frame_seconds: 0.5,
                },
            },
            view_angles: V3 {
                x: 0.0,
                y: 90.0,
                z: 0.0,
            },
            command_angles: V3 {
                x: 0.0,
                y: 90.0,
                z: 0.0,
            },
            view_height: 56.0,
            bounds: bounds(
                V3 {
                    x: -16.0,
                    y: -16.0,
                    z: -24.0,
                },
                V3 {
                    x: 16.0,
                    y: 16.0,
                    z: 32.0,
                },
            ),
            ground: TraceHit::World { model: 0 },
            water_level: 0.0,
            water_type: 0.0,
            intermission: false,
            cutscene: None,
            flight: false,
            gravity_multiplier: 1.0,
            world_gravity: 1.0,
            buttons: 2.0,
            previous_buttons: 0.0,
            last_sequence: 10,
            last_weapon_seconds: 0.0,
        }
    }

    #[test]
    fn capture_restore_round_trip() {
        let owner = quake_contracts::identity::create_identity_owner("checkpoint-test");
        let player = qw_player(&owner);
        let value = capture_movement_player(&player);
        assert_eq!(value["version"], 1);
        let restored = restore_movement_player(&value, &owner).unwrap();
        assert_eq!(restored.actor.slot, 4);
        assert_eq!(restored.actor.generation, 2);
        assert_eq!(restored.client_slot, 0);
        assert_eq!(restored.last_sequence, 10);
        assert_eq!(restored.state, player.state);
        assert_eq!(restored.arsenal, player.arsenal);
        assert_eq!(restored.animation, player.animation);
    }

    #[test]
    fn capture_q1_netquake_movement_shape() {
        let owner = quake_contracts::identity::create_identity_owner("checkpoint-test");
        let mut player = qw_player(&owner);
        player.state = MovementState::Q1Netquake(Q1MovementState {
            origin: V3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            velocity: V3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            angles: V3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            old_origin: V3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            angular_velocity: V3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            view_angles: V3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            punch_angles: V3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            move_type: 0,
            flags: 0,
            ground: TraceHit::None,
            water_level: 1,
            water_type: -1,
            teleport_time_seconds: 0.0,
            water_jump_direction: V3 {
                x: 1.0,
                y: 0.0,
                z: 0.0,
            },
            ideal_pitch: 0.0,
            fix_angle: false,
            health: 100,
        });
        let value = capture_movement_player(&player);
        let restored = restore_movement_player(&value, &owner).unwrap();
        assert_eq!(restored.state, player.state);
    }

    #[test]
    fn registry_and_dispatch() {
        let registrations = validate_checkpoint_registrations().unwrap();
        assert_eq!(registrations.len(), 11);
        assert_eq!(CheckpointKind::GrappleRuntime.version(), 2);
        assert!(check_checkpoint_version(CheckpointKind::MovementPlayer, 1).is_ok());
        assert!(check_checkpoint_version(CheckpointKind::MovementPlayer, 2).is_err());
        let grapple = json!({ "source": { "kind": "q2-ctf" } });
        assert_eq!(grapple_checkpoint_kind(&grapple).unwrap(), "q2-ctf");
        assert!(grapple_checkpoint_kind(&json!({ "source": { "kind": "bogus" } })).is_err());
        let slot = json!({ "kind": "activating" });
        assert_eq!(weapon_slot_state_kind(&slot).unwrap(), "activating");
        assert!(weapon_slot_state_kind(&json!({ "kind": "bogus" })).is_err());
    }

    #[test]
    fn equipment_rejects_bad_version() {
        let value = json!({ "version": 2 });
        assert!(SaveReader::new(&value).field("version").is_ok());
        let reader = SaveReader::new(&value);
        assert!(read_equipment_runtime_checkpoint(&reader).is_err());
    }

    #[test]
    fn q3_character_requires_q3_animation() {
        let value = json!({
            "version": 1,
            "product": "baseq3",
            "animation": { "kind": "q1", "frame": 1, "nextFrameSeconds": 0.5 },
            "flags": 0.0,
            "eventSequence": 0,
            "respawnTime": 0.0,
            "spawnCount": 0,
            "dead": false,
            "gibbed": false,
            "initialized": true,
        });
        let reader = SaveReader::new(&value);
        assert!(read_q3_character_checkpoint(&reader).is_err());
    }

    #[test]
    fn unused_helpers_compile() {
        // `read_animation` is re-exported for character checkpoints.
        let _ = ContractQ2State {
            state_type: 0,
            origin_eighths: [0, 0, 0],
            velocity_eighths: [0, 0, 0],
            flags: 0,
            time_eight_milliseconds: 0,
            gravity: 1.0,
            delta_angle_shorts: [0, 0, 0],
        };
        let _ = vec3(0.0, 0.0, 0.0);
    }
}
