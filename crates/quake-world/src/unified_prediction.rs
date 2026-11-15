// SPDX-License-Identifier: GPL-2.0-or-later
//! Unified prediction codec.
//! Port of `src/app/bootstrap/network/unified-prediction.ts`
//! (`encodeUnifiedPrediction` / `decodeUnifiedPrediction`).
//!
//! Codec shape plus the pure state mapping; the `SharedSimulation`
//! projection (`projectUnifiedPrediction`) stays host-bound.

use serde_json::{json, Value};

use quake_contracts::gameplay::{InventoryCountPolicy, InventoryEntry, SourceArithmetic};
use quake_contracts::identity::{ActorId, IdentityOwner};
use quake_contracts::math::{Bounds, Vec3};
use quake_contracts::mod_client_outputs::ModClientMovementOutputs;
use quake_contracts::movement::{
    ActorAnimationState, AnimationState, ArsenalState, MovementProfile, MovementState,
    Q1MovementEdition, Q1MovementParameters, Q1MovementProfile, Q3MovementProfile, Q3Product,
    WeaponState,
};
use quake_contracts::protocol::{Q2MovementState, Q2RereleaseMovementState};
use quake_contracts::scene_trace::TraceHit;
use quake_contracts::time::SourceTime;
use quake_persistence::save_profiles::{read_clock, read_numeric, read_time};
use quake_persistence::save_value::{namespaced, SaveFormatError, SaveReader};

use crate::body::{BodyState, LinkedBody};
use crate::collision2::CollisionFamily;
use crate::spatial::{ActorCollision, ActorCollisionShape, CollisionRole, Q3Owner, SpatialActor};

// ---------------------------------------------------------------------------
// Local shape types (host-side snapshot mirrors)
// ---------------------------------------------------------------------------

pub const MAX_PREDICTION_BYTES: usize = 32 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq)]
pub struct UnifiedEnvironment {
    pub health: f32,
    pub flight: bool,
    pub haste: bool,
    pub invulnerable: bool,
    pub gravity_multiplier: f32,
    pub client_outputs: Option<ModClientMovementOutputs>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct UnifiedContact {
    pub ground: TraceHit,
    pub water_level: i64,
    pub water_type: i64,
}

pub struct UnifiedPredictionProjection {
    pub actor: ActorId,
    pub sequence: i64,
    pub command_time_milliseconds: f64,
    pub state: MovementState,
    pub profile: MovementProfile,
    pub arsenal: ArsenalState,
    pub animation: ActorAnimationState,
    pub standing_bounds: Bounds,
    pub standing_view_height: f64,
    pub bounds: Bounds,
    pub view_angles: Vec3,
    pub view_height: f64,
    pub view_offset: Vec3,
    pub environment: UnifiedEnvironment,
    pub contact: Option<UnifiedContact>,
    pub collisions: Vec<SpatialActor>,
}

impl std::fmt::Debug for UnifiedPredictionProjection {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("UnifiedPredictionProjection")
            .field("actor", &self.actor)
            .field("sequence", &self.sequence)
            .field("commandTimeMilliseconds", &self.command_time_milliseconds)
            .field("state", &self.state.kind())
            .field("profile", &profile_kind(&self.profile))
            .field("standingBounds", &self.standing_bounds)
            .field("standingViewHeight", &self.standing_view_height)
            .field("bounds", &self.bounds)
            .field("viewAngles", &self.view_angles)
            .field("viewHeight", &self.view_height)
            .field("viewOffset", &self.view_offset)
            .field("environment", &self.environment)
            .field("contact", &self.contact)
            .field("collisionCount", &self.collisions.len())
            .finish()
    }
}

// ---------------------------------------------------------------------------
// Wire helpers
// ---------------------------------------------------------------------------

pub fn error(message: impl Into<String>) -> SaveFormatError {
    SaveFormatError {
        path: "unified-prediction".to_string(),
        message: message.into(),
    }
}

fn wire_vec3(value: &Vec3) -> Value {
    json!({ "x": value.x, "y": value.y, "z": value.z })
}

fn read_vector(reader: &SaveReader<'_>) -> Result<Vec3, SaveFormatError> {
    Ok(Vec3 {
        x: reader.field("x")?.finite()? as f32,
        y: reader.field("y")?.finite()? as f32,
        z: reader.field("z")?.finite()? as f32,
    })
}

fn wire_bounds(bounds: &Bounds) -> Value {
    json!({ "min": wire_vec3(&bounds.min), "max": wire_vec3(&bounds.max) })
}

fn read_bounds(reader: &SaveReader<'_>) -> Result<Bounds, SaveFormatError> {
    Ok(Bounds {
        min: read_vector(&reader.field("min")?)?,
        max: read_vector(&reader.field("max")?)?,
    })
}

pub fn wire_actor(actor: &ActorId) -> Value {
    json!({ "slot": actor.slot(), "generation": actor.generation() })
}

fn read_actor(reader: &SaveReader<'_>, owner: &IdentityOwner) -> Result<ActorId, SaveFormatError> {
    Ok(owner.actor(
        reader.field("slot")?.integer(0)? as u32,
        reader.field("generation")?.integer(0)? as u32,
    ))
}

fn write_hit(hit: &TraceHit) -> Value {
    match hit {
        TraceHit::None => json!({ "kind": "none" }),
        TraceHit::World { model } => json!({ "kind": "world", "model": model }),
        TraceHit::Actor { actor } => json!({ "kind": "actor", "actor": wire_actor(actor) }),
    }
}

fn read_hit(reader: &SaveReader<'_>, owner: &IdentityOwner) -> Result<TraceHit, SaveFormatError> {
    match reader.field("kind")?.choice(&["none", "world", "actor"])?.as_str() {
        "none" => Ok(TraceHit::None),
        "world" => {
            let model = reader.field("model")?.integer(0)?;
            if model > u32::MAX as i64 {
                return Err(error("trace hit model out of range"));
            }
            Ok(TraceHit::World { model: model as u32 })
        }
        _ => Ok(TraceHit::Actor {
            actor: read_actor(&reader.field("actor")?, owner)?,
        }),
    }
}

fn read_triple(reader: &SaveReader<'_>) -> Result<[i64; 3], SaveFormatError> {
    let values = reader.list(|item| item.finite())?;
    if values.len() != 3 {
        return Err(error("expected three numbers"));
    }
    Ok([values[0] as i64, values[1] as i64, values[2] as i64])
}

// ---------------------------------------------------------------------------
// Movement read/write
// ---------------------------------------------------------------------------

fn write_movement(state: &MovementState) -> Value {
    match state {
        MovementState::Q1Netquake(inner) => json!({
            "kind": "q1-netquake",
            "origin": wire_vec3(&inner.origin),
            "velocity": wire_vec3(&inner.velocity),
            "angles": wire_vec3(&inner.angles),
            "oldOrigin": wire_vec3(&inner.old_origin),
            "angularVelocity": wire_vec3(&inner.angular_velocity),
            "viewAngles": wire_vec3(&inner.view_angles),
            "punchAngles": wire_vec3(&inner.punch_angles),
            "moveType": inner.move_type,
            "flags": inner.flags,
            "ground": write_hit(&inner.ground),
            "waterLevel": inner.water_level,
            "waterType": inner.water_type,
            "teleportTimeSeconds": inner.teleport_time_seconds,
            "waterJumpDirection": wire_vec3(&inner.water_jump_direction),
            "idealPitch": inner.ideal_pitch,
            "fixAngle": inner.fix_angle,
            "health": inner.health,
        }),
        MovementState::Q1Quakeworld(inner) => json!({
            "kind": "q1-quakeworld",
            "origin": wire_vec3(&inner.origin),
            "velocity": wire_vec3(&inner.velocity),
            "angles": wire_vec3(&inner.angles),
            "oldButtons": inner.old_buttons,
            "waterJumpTimeSeconds": inner.water_jump_time_seconds,
            "dead": inner.dead,
            "spectator": inner.spectator,
            "ground": write_hit(&inner.ground),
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
            "origin": wire_vec3(&inner.origin),
            "velocity": wire_vec3(&inner.velocity),
            "flags": inner.flags,
            "timeMilliseconds": inner.time_milliseconds,
            "gravity": inner.gravity,
            "deltaAngles": wire_vec3(&inner.delta_angles),
            "viewHeight": inner.view_height,
        }),
        MovementState::Q3(inner) => json!({
            "kind": "q3",
            "commandTimeMilliseconds": inner.command_time_milliseconds,
            "movementType": inner.movement_type,
            "bobCycle": inner.bob_cycle,
            "movementFlags": inner.movement_flags,
            "movementTimeMilliseconds": inner.movement_time_milliseconds,
            "origin": wire_vec3(&inner.origin),
            "velocity": wire_vec3(&inner.velocity),
            "gravity": inner.gravity,
            "speed": inner.speed,
            "deltaAngleWords": [inner.delta_angle_words[0], inner.delta_angle_words[1], inner.delta_angle_words[2]],
            "movementDirection": inner.movement_direction,
            "grapplePoint": wire_vec3(&inner.grapple_point),
            "flags": inner.flags,
            "viewAngles": wire_vec3(&inner.view_angles),
            "viewHeight": inner.view_height,
            "ground": write_hit(&inner.ground),
            "predictableEventSequence": inner.predictable_event_sequence,
            "jumpPad": inner.jump_pad.as_ref().map(wire_actor),
            "movementFrame": inner.movement_frame,
            "jumpPadFrame": inner.jump_pad_frame,
        }),
    }
}

fn read_movement(reader: &SaveReader<'_>, owner: &IdentityOwner) -> Result<MovementState, SaveFormatError> {
    let kind = reader
        .field("kind")?
        .choice(&["q1-netquake", "q1-quakeworld", "q2-classic", "q2-rerelease", "q3"])?;
    match kind.as_str() {
        "q1-netquake" => Ok(MovementState::Q1Netquake(
            quake_contracts::movement::Q1MovementState {
                origin: read_vector(&reader.field("origin")?)?,
                velocity: read_vector(&reader.field("velocity")?)?,
                angles: read_vector(&reader.field("angles")?)?,
                old_origin: read_vector(&reader.field("oldOrigin")?)?,
                angular_velocity: read_vector(&reader.field("angularVelocity")?)?,
                view_angles: read_vector(&reader.field("viewAngles")?)?,
                punch_angles: read_vector(&reader.field("punchAngles")?)?,
                move_type: reader.field("moveType")?.finite()? as i32,
                flags: reader.field("flags")?.finite()? as i32,
                ground: read_hit(&reader.field("ground")?, owner)?,
                water_level: reader.field("waterLevel")?.finite()? as i32,
                water_type: reader.field("waterType")?.finite()? as i32,
                teleport_time_seconds: reader.field("teleportTimeSeconds")?.finite()? as f32,
                water_jump_direction: read_vector(&reader.field("waterJumpDirection")?)?,
                ideal_pitch: reader.field("idealPitch")?.finite()? as f32,
                fix_angle: reader.field("fixAngle")?.boolean()?,
                health: reader.field("health")?.finite()? as i32,
            },
        )),
        "q1-quakeworld" => Ok(MovementState::Q1Quakeworld(
            quake_contracts::movement::QwMovementState {
                origin: read_vector(&reader.field("origin")?)?,
                velocity: read_vector(&reader.field("velocity")?)?,
                angles: read_vector(&reader.field("angles")?)?,
                old_buttons: reader.field("oldButtons")?.finite()? as i32,
                water_jump_time_seconds: reader.field("waterJumpTimeSeconds")?.finite()? as f32,
                dead: reader.field("dead")?.boolean()?,
                spectator: reader.field("spectator")?.finite()? as i32,
                ground: read_hit(&reader.field("ground")?, owner)?,
            },
        )),
        "q2-classic" => Ok(MovementState::Q2Classic(Q2MovementState {
            state_type: reader.field("type")?.finite()? as i32,
            origin_eighths: {
                let triple = read_triple(&reader.field("originEighths")?)?;
                [triple[0] as i32, triple[1] as i32, triple[2] as i32]
            },
            velocity_eighths: {
                let triple = read_triple(&reader.field("velocityEighths")?)?;
                [triple[0] as i32, triple[1] as i32, triple[2] as i32]
            },
            flags: reader.field("flags")?.finite()? as i32,
            time_eight_milliseconds: reader.field("timeEightMilliseconds")?.finite()? as i32,
            gravity: reader.field("gravity")?.finite()?,
            delta_angle_shorts: {
                let triple = read_triple(&reader.field("deltaAngleShorts")?)?;
                [triple[0] as i32, triple[1] as i32, triple[2] as i32]
            },
        })),
        "q2-rerelease" => Ok(MovementState::Q2Rerelease(Q2RereleaseMovementState {
            state_type: reader.field("type")?.finite()? as i32,
            origin: read_vector(&reader.field("origin")?)?,
            velocity: read_vector(&reader.field("velocity")?)?,
            flags: reader.field("flags")?.finite()? as i32,
            time_milliseconds: reader.field("timeMilliseconds")?.finite()? as i32,
            gravity: reader.field("gravity")?.finite()?,
            delta_angles: read_vector(&reader.field("deltaAngles")?)?,
            view_height: reader.field("viewHeight")?.finite()?,
        })),
        _ => Ok(MovementState::Q3(quake_contracts::movement::Q3MovementState {
            command_time_milliseconds: reader.field("commandTimeMilliseconds")?.finite()? as i32,
            movement_type: reader.field("movementType")?.finite()? as i32,
            bob_cycle: reader.field("bobCycle")?.finite()? as i32,
            movement_flags: reader.field("movementFlags")?.finite()? as i32,
            movement_time_milliseconds: reader.field("movementTimeMilliseconds")?.finite()? as i32,
            origin: read_vector(&reader.field("origin")?)?,
            velocity: read_vector(&reader.field("velocity")?)?,
            gravity: reader.field("gravity")?.finite()? as f32,
            speed: reader.field("speed")?.finite()? as i32,
            delta_angle_words: {
                let triple = read_triple(&reader.field("deltaAngleWords")?)?;
                [triple[0] as i32, triple[1] as i32, triple[2] as i32]
            },
            movement_direction: reader.field("movementDirection")?.finite()? as i32,
            grapple_point: read_vector(&reader.field("grapplePoint")?)?,
            flags: reader.field("flags")?.finite()? as i32,
            view_angles: read_vector(&reader.field("viewAngles")?)?,
            view_height: reader.field("viewHeight")?.finite()? as f32,
            ground: read_hit(&reader.field("ground")?, owner)?,
            predictable_event_sequence: reader.field("predictableEventSequence")?.finite()? as u32,
            jump_pad: reader
                .field("jumpPad")?
                .nullable(|value| read_actor(&value, owner))?,
            movement_frame: reader.field("movementFrame")?.finite()? as i32,
            jump_pad_frame: reader.field("jumpPadFrame")?.finite()? as i32,
        })),
    }
}

// ---------------------------------------------------------------------------
// Weapon / arsenal / animation
// ---------------------------------------------------------------------------

fn write_weapon(weapon: &WeaponState) -> Value {
    match weapon {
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
            "grenadeTime": match grenade_time {
                SourceTime::Seconds(value) => json!({ "kind": "seconds", "value": value }),
                SourceTime::Milliseconds(value) => json!({ "kind": "milliseconds", "value": value }),
            },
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

fn read_weapon(reader: &SaveReader<'_>) -> Result<WeaponState, SaveFormatError> {
    let kind = reader.field("kind")?.choice(&["q1", "q2", "q3"])?;
    match kind.as_str() {
        "q1" => Ok(WeaponState::Q1 {
            frame: reader.field("frame")?.finite()? as i32,
            attack_finished_seconds: reader.field("attackFinishedSeconds")?.finite()? as f32,
            source_weapon: reader.field("sourceWeapon")?.finite()? as i32,
        }),
        "q2" => Ok(WeaponState::Q2 {
            gun_frame: reader.field("gunFrame")?.finite()? as i32,
            state: reader.field("state")?.finite()? as i32,
            pending_weapon: reader.field("pendingWeapon")?.nullable(|value| namespaced(&value))?,
            machinegun_shots: reader.field("machinegunShots")?.finite()? as i32,
            grenade_time: read_time(&reader.field("grenadeTime")?)?,
            grenade_blew_up: reader.field("grenadeBlewUp")?.boolean()?,
        }),
        _ => Ok(WeaponState::Q3 {
            source_weapon: reader.field("sourceWeapon")?.finite()? as i32,
            state: reader.field("state")?.finite()? as i32,
            time_milliseconds: reader.field("timeMilliseconds")?.finite()? as i32,
        }),
    }
}

fn write_inventory_entry(entry: &InventoryEntry) -> Value {
    json!({
        "item": entry.item,
        "count": entry.count,
        "capacity": entry.capacity,
        "countPolicy": entry.count_policy.as_ref().map(|policy| match policy {
            InventoryCountPolicy::Stack => json!({ "kind": "stack" }),
            InventoryCountPolicy::SourceCounter { arithmetic } => json!({
                "kind": "source-counter",
                "arithmetic": match arithmetic {
                    SourceArithmetic::Binary32 => "binary32",
                    SourceArithmetic::Binary64 => "binary64",
                    SourceArithmetic::Int32 => "int32",
                },
            }),
        }),
    })
}

fn read_inventory_entry(reader: &SaveReader<'_>) -> Result<InventoryEntry, SaveFormatError> {
    let policy = reader.field("countPolicy")?;
    let count_policy = if policy.raw().is_none() {
        None
    } else {
        let kind = policy.field("kind")?.choice(&["stack", "source-counter"])?;
        Some(if kind == "stack" {
            InventoryCountPolicy::Stack
        } else {
            InventoryCountPolicy::SourceCounter {
                arithmetic: match policy.field("arithmetic")?.choice(&["binary32", "binary64", "int32"])?.as_str() {
                    "binary32" => SourceArithmetic::Binary32,
                    "binary64" => SourceArithmetic::Binary64,
                    _ => SourceArithmetic::Int32,
                },
            }
        })
    };
    Ok(InventoryEntry {
        item: namespaced(&reader.field("item")?)?,
        count: reader.field("count")?.number()? as i32,
        capacity: reader.field("capacity")?.number()? as i32,
        count_policy,
    })
}

fn write_arsenal(arsenal: &ArsenalState) -> Value {
    json!({
        "provider": arsenal.provider,
        "activeWeapon": arsenal.active_weapon,
        "state": write_weapon(&arsenal.state),
        "ammo": arsenal.ammo.iter().map(write_inventory_entry).collect::<Vec<_>>(),
    })
}

fn read_arsenal(reader: &SaveReader<'_>) -> Result<ArsenalState, SaveFormatError> {
    Ok(ArsenalState {
        provider: namespaced(&reader.field("provider")?)?,
        active_weapon: reader.field("activeWeapon")?.nullable(|value| namespaced(&value))?,
        state: read_weapon(&reader.field("state")?)?,
        ammo: reader.field("ammo")?.list(|value| read_inventory_entry(&value))?,
    })
}

fn write_animation(state: &AnimationState) -> Value {
    match state {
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
    }
}

fn read_animation(reader: &SaveReader<'_>) -> Result<AnimationState, SaveFormatError> {
    let kind = reader.field("kind")?.choice(&["q1", "q2", "q3"])?;
    match kind.as_str() {
        "q1" => Ok(AnimationState::Q1 {
            frame: reader.field("frame")?.finite()? as i32,
            next_frame_seconds: reader.field("nextFrameSeconds")?.finite()? as f32,
        }),
        "q2" => Ok(AnimationState::Q2 {
            frame: reader.field("frame")?.finite()? as i32,
            end_frame: reader.field("endFrame")?.finite()? as i32,
            priority: reader.field("priority")?.finite()? as i32,
            duck: reader.field("duck")?.boolean()?,
            run: reader.field("run")?.boolean()?,
        }),
        _ => Ok(AnimationState::Q3 {
            legs: reader.field("legs")?.finite()? as i32,
            torso: reader.field("torso")?.finite()? as i32,
            legs_timer_milliseconds: reader.field("legsTimerMilliseconds")?.finite()? as i32,
            torso_timer_milliseconds: reader.field("torsoTimerMilliseconds")?.finite()? as i32,
        }),
    }
}

fn write_actor_animation(animation: &ActorAnimationState) -> Value {
    json!({
        "provider": animation.provider,
        "state": write_animation(&animation.state),
    })
}

fn read_actor_animation(reader: &SaveReader<'_>) -> Result<ActorAnimationState, SaveFormatError> {
    Ok(ActorAnimationState {
        provider: namespaced(&reader.field("provider")?)?,
        state: read_animation(&reader.field("state")?)?,
    })
}

// ---------------------------------------------------------------------------
// Profile
// ---------------------------------------------------------------------------

fn clock_kind(clock: &quake_contracts::time::ClockProfile) -> &'static str {
    match clock {
        quake_contracts::time::ClockProfile::Q1Netquake { .. } => "q1-netquake",
        quake_contracts::time::ClockProfile::Q1Quakeworld { .. } => "q1-quakeworld",
        quake_contracts::time::ClockProfile::Q2Classic { .. } => "q2-classic",
        quake_contracts::time::ClockProfile::Q2Rerelease { .. } => "q2-rerelease",
        quake_contracts::time::ClockProfile::Q3 { .. } => "q3",
    }
}

fn profile_kind(profile: &MovementProfile) -> &'static str {
    match profile {
        MovementProfile::Q1Netquake(_) => "q1-netquake",
        MovementProfile::Q1Quakeworld(_) => "q1-quakeworld",
        MovementProfile::Q2Classic(_) => "q2-classic",
        MovementProfile::Q2Rerelease(_) => "q2-rerelease",
        MovementProfile::Q3(_) => "q3",
    }
}

fn write_profile(profile: &MovementProfile) -> Value {
    match profile {
        MovementProfile::Q1Netquake(inner) => json!({
            "kind": "q1-netquake",
            "id": inner.fields.id,
            "clock": write_clock(&inner.fields.clock),
            "numeric": write_numeric(&inner.fields.numeric),
            "parameters": write_parameters(&inner.parameters),
            "edition": match inner.edition {
                Q1MovementEdition::Classic => "classic",
                Q1MovementEdition::Rerelease => "rerelease",
                Q1MovementEdition::Quake64 => "quake64",
            },
            "edgeFriction": inner.edge_friction,
            "noClipAngleHack": inner.no_clip_angle_hack,
        }),
        MovementProfile::Q1Quakeworld(inner) => json!({
            "kind": "q1-quakeworld",
            "id": inner.fields.id,
            "clock": write_clock(&inner.fields.clock),
            "numeric": write_numeric(&inner.fields.numeric),
            "parameters": write_parameters(&inner.parameters),
        }),
        MovementProfile::Q2Classic(inner) => {
            let mut value = json!({
                "kind": "q2-classic",
                "id": inner.fields.id,
                "clock": write_clock(&inner.fields.clock),
                "numeric": write_numeric(&inner.fields.numeric),
                "airAccelerate": inner.air_accelerate,
                "snapInitial": inner.snap_initial,
            });
            if let Some(strafejump_hack) = inner.strafejump_hack {
                value["strafejumpHack"] = json!(strafejump_hack);
            }
            value
        }
        MovementProfile::Q2Rerelease(inner) => json!({
            "kind": "q2-rerelease",
            "id": inner.fields.id,
            "clock": write_clock(&inner.fields.clock),
            "numeric": write_numeric(&inner.fields.numeric),
            "airAccelerate": inner.air_accelerate,
            "n64Physics": inner.n64_physics,
        }),
        MovementProfile::Q3(inner) => {
            let mut value = json!({
                "kind": "q3",
                "id": inner.fields.id,
                "clock": write_clock(&inner.fields.clock),
                "numeric": write_numeric(&inner.fields.numeric),
                "product": match inner.product {
                    Q3Product::Baseq3 => "baseq3",
                    Q3Product::Missionpack => "missionpack",
                },
                "fixedMilliseconds": inner.fixed_milliseconds,
                "noFootsteps": inner.no_footsteps,
            });
            if let Some(ladders) = inner.ladders {
                value["ladders"] = json!(ladders);
            }
            value
        }
    }
}

fn write_clock(clock: &quake_contracts::time::ClockProfile) -> Value {
    match clock {
        quake_contracts::time::ClockProfile::Q1Netquake {
            minimum_frame_seconds,
            maximum_frame_seconds,
            fixed_frame_seconds,
        } => json!({
            "kind": "q1-netquake",
            "minimumFrameSeconds": minimum_frame_seconds,
            "maximumFrameSeconds": maximum_frame_seconds,
            "fixedFrameSeconds": fixed_frame_seconds,
        }),
        quake_contracts::time::ClockProfile::Q1Quakeworld { maximum_command_milliseconds } => json!({
            "kind": "q1-quakeworld",
            "maximumCommandMilliseconds": maximum_command_milliseconds,
        }),
        quake_contracts::time::ClockProfile::Q2Classic { frame_milliseconds } => json!({
            "kind": "q2-classic",
            "frameMilliseconds": frame_milliseconds,
        }),
        quake_contracts::time::ClockProfile::Q2Rerelease { frame_milliseconds } => json!({
            "kind": "q2-rerelease",
            "preparation": "before-frame",
            "frameMilliseconds": frame_milliseconds,
        }),
        quake_contracts::time::ClockProfile::Q3 {
            server_frame_milliseconds,
            fixed_movement_milliseconds,
            maximum_command_milliseconds,
        } => json!({
            "kind": "q3",
            "serverFrameMilliseconds": server_frame_milliseconds,
            "fixedMovementMilliseconds": fixed_movement_milliseconds,
            "maximumCommandMilliseconds": maximum_command_milliseconds,
        }),
    }
}

fn write_numeric(numeric: &quake_contracts::numeric::NumericProfile) -> Value {
    json!({
        "id": numeric.id,
        "arithmetic": match &numeric.arithmetic {
            quake_contracts::numeric::ArithmeticProfile::Binary32 => json!({
                "kind": "binary32",
                "round": "each-operation",
            }),
            quake_contracts::numeric::ArithmeticProfile::DonorBinary64 { source } => json!({
                "kind": "donor-binary64",
                "source": source,
            }),
            quake_contracts::numeric::ArithmeticProfile::X87 { precision_bits } => json!({
                "kind": "x87",
                "precisionBits": precision_bits,
            }),
            quake_contracts::numeric::ArithmeticProfile::Sse { flush_to_zero, denormals_are_zero } => json!({
                "kind": "sse",
                "flushToZero": flush_to_zero,
                "denormalsAreZero": denormals_are_zero,
            }),
        },
        "scalarStorage": "binary32",
        "integerOverflow": "wrap32",
        "floatToInt": match numeric.float_to_int {
            quake_contracts::numeric::FloatToIntProfile::QvmIndefinite => "qvm-indefinite",
            quake_contracts::numeric::FloatToIntProfile::X86Indefinite => "x86-indefinite",
            quake_contracts::numeric::FloatToIntProfile::CheckedCTruncation => "checked-c-truncation",
        },
    })
}

fn write_parameters(parameters: &Q1MovementParameters) -> Value {
    json!({
        "gravity": parameters.gravity,
        "stopSpeed": parameters.stop_speed,
        "maxSpeed": parameters.max_speed,
        "spectatorMaxSpeed": parameters.spectator_max_speed,
        "accelerate": parameters.accelerate,
        "airAccelerate": parameters.air_accelerate,
        "waterAccelerate": parameters.water_accelerate,
        "friction": parameters.friction,
        "waterFriction": parameters.water_friction,
        "entityGravity": parameters.entity_gravity,
    })
}

fn read_profile(reader: &SaveReader<'_>) -> Result<MovementProfile, SaveFormatError> {
    let kind = reader
        .field("kind")?
        .choice(&["q1-netquake", "q1-quakeworld", "q2-classic", "q2-rerelease", "q3"])?;
    let id = namespaced(&reader.field("id")?)?;
    let clock = read_clock(&reader.field("clock")?)?;
    let numeric = read_numeric(&reader.field("numeric")?)?;
    if clock_kind(&clock) != kind.as_str() {
        return reader.fail("movement clock differs from profile");
    }
    let fields = quake_contracts::movement::MovementProfileFields { id, clock, numeric };
    match kind.as_str() {
        "q1-netquake" | "q1-quakeworld" => {
            let parameters = reader.field("parameters")?;
            let parameters = Q1MovementParameters {
                gravity: parameters.field("gravity")?.finite()? as f32,
                stop_speed: parameters.field("stopSpeed")?.finite()? as f32,
                max_speed: parameters.field("maxSpeed")?.finite()? as f32,
                spectator_max_speed: parameters.field("spectatorMaxSpeed")?.finite()? as f32,
                accelerate: parameters.field("accelerate")?.finite()? as f32,
                air_accelerate: parameters.field("airAccelerate")?.finite()? as f32,
                water_accelerate: parameters.field("waterAccelerate")?.finite()? as f32,
                friction: parameters.field("friction")?.finite()? as f32,
                water_friction: parameters.field("waterFriction")?.finite()? as f32,
                entity_gravity: parameters.field("entityGravity")?.finite()? as f32,
            };
            if kind == "q1-quakeworld" {
                Ok(MovementProfile::Q1Quakeworld(
                    quake_contracts::movement::QwMovementProfile { fields, parameters },
                ))
            } else {
                Ok(MovementProfile::Q1Netquake(Q1MovementProfile {
                    fields,
                    edition: match reader.field("edition")?.choice(&["classic", "rerelease", "quake64"])?.as_str() {
                        "classic" => Q1MovementEdition::Classic,
                        "rerelease" => Q1MovementEdition::Rerelease,
                        _ => Q1MovementEdition::Quake64,
                    },
                    edge_friction: reader.field("edgeFriction")?.finite()? as f32,
                    no_clip_angle_hack: reader.field("noClipAngleHack")?.boolean()?,
                    parameters,
                }))
            }
        }
        "q2-classic" => Ok(MovementProfile::Q2Classic(
            quake_contracts::movement::Q2MovementProfile {
                fields,
                strafejump_hack: reader.field("strafejumpHack")?.nullable(|value| value.boolean())?,
                air_accelerate: reader.field("airAccelerate")?.finite()? as f32,
                snap_initial: reader.field("snapInitial")?.boolean()?,
            },
        )),
        "q2-rerelease" => Ok(MovementProfile::Q2Rerelease(
            quake_contracts::movement::Q2RereleaseMovementProfile {
                fields,
                air_accelerate: reader.field("airAccelerate")?.finite()? as f32,
                n64_physics: reader.field("n64Physics")?.boolean()?,
            },
        )),
        _ => Ok(MovementProfile::Q3(Q3MovementProfile {
            fields,
            product: match reader.field("product")?.choice(&["baseq3", "missionpack"])?.as_str() {
                "baseq3" => Q3Product::Baseq3,
                _ => Q3Product::Missionpack,
            },
            fixed_milliseconds: reader.field("fixedMilliseconds")?.nullable(|value| value.finite())?.map(|v| v as i32),
            no_footsteps: reader.field("noFootsteps")?.boolean()?,
            ladders: reader.field("ladders")?.nullable(|value| value.boolean())?,
        })),
    }
}

// ---------------------------------------------------------------------------
// Environment / contact / collisions
// ---------------------------------------------------------------------------

fn write_client_outputs(outputs: &ModClientMovementOutputs) -> Value {
    let mut value = json!({});
    if let Some(view_offset) = &outputs.view_offset {
        value["viewOffset"] = wire_vec3(view_offset);
    }
    if let Some(mode) = &outputs.mode {
        value["mode"] = json!(match mode {
            quake_contracts::mod_client_outputs::ModClientMovementMode::Normal => "normal",
            quake_contracts::mod_client_outputs::ModClientMovementMode::Noclip => "noclip",
            quake_contracts::mod_client_outputs::ModClientMovementMode::Freeze => "freeze",
        });
    }
    if let Some(stance) = outputs.stance {
        value["stance"] = json!(stance);
    }
    if let Some(body_bounds) = &outputs.body_bounds {
        value["bodyBounds"] = wire_bounds(body_bounds);
    }
    value
}

fn read_client_outputs(reader: &SaveReader<'_>) -> Result<ModClientMovementOutputs, SaveFormatError> {
    Ok(ModClientMovementOutputs {
        view_offset: reader.field("viewOffset")?.nullable(|value| read_vector(&value))?,
        mode: reader.field("mode")?.nullable(|value| {
            Ok(match value.choice(&["normal", "noclip", "freeze"])?.as_str() {
                "normal" => quake_contracts::mod_client_outputs::ModClientMovementMode::Normal,
                "noclip" => quake_contracts::mod_client_outputs::ModClientMovementMode::Noclip,
                _ => quake_contracts::mod_client_outputs::ModClientMovementMode::Freeze,
            })
        })?,
        stance: reader.field("stance")?.nullable(|value| value.boolean())?,
        body_bounds: reader.field("bodyBounds")?.nullable(|value| read_bounds(&value))?,
    })
}

fn write_environment(environment: &UnifiedEnvironment) -> Value {
    let mut value = json!({
        "health": environment.health,
        "flight": environment.flight,
        "haste": environment.haste,
        "invulnerable": environment.invulnerable,
        "gravityMultiplier": environment.gravity_multiplier,
    });
    if let Some(client_outputs) = &environment.client_outputs {
        value["clientOutputs"] = write_client_outputs(client_outputs);
    }
    value
}

fn read_environment(reader: &SaveReader<'_>) -> Result<UnifiedEnvironment, SaveFormatError> {
    Ok(UnifiedEnvironment {
        health: reader.field("health")?.finite()? as f32,
        flight: reader.field("flight")?.boolean()?,
        haste: reader.field("haste")?.boolean()?,
        invulnerable: reader.field("invulnerable")?.boolean()?,
        gravity_multiplier: reader.field("gravityMultiplier")?.finite()? as f32,
        client_outputs: reader.field("clientOutputs")?.nullable(|value| read_client_outputs(&value))?,
    })
}

fn write_contact(contact: &UnifiedContact) -> Value {
    json!({
        "ground": write_hit(&contact.ground),
        "waterLevel": contact.water_level,
        "waterType": contact.water_type,
    })
}

fn read_contact(reader: &SaveReader<'_>, owner: &IdentityOwner) -> Result<UnifiedContact, SaveFormatError> {
    Ok(UnifiedContact {
        ground: read_hit(&reader.field("ground")?, owner)?,
        water_level: reader.field("waterLevel")?.integer(i64::MIN)?,
        water_type: reader.field("waterType")?.integer(i64::MIN)?,
    })
}

fn write_collision(spatial: &SpatialActor) -> Value {
    let body = &spatial.body;
    let collision = &spatial.collision;
    let mut collision_value = json!({
        "family": match collision.family {
            CollisionFamily::Q1 => "q1",
            CollisionFamily::Q2 => "q2",
            CollisionFamily::Q3 => "q3",
        },
        "shape": match &collision.shape {
            ActorCollisionShape::Box => json!({ "kind": "box" }),
            ActorCollisionShape::Capsule => json!({ "kind": "capsule" }),
            ActorCollisionShape::Model(model) => json!({ "kind": "model", "model": model }),
        },
        "contents": collision.contents,
        "owner": collision.owner.as_ref().map(wire_actor),
        "role": match collision.role {
            CollisionRole::Solid => "solid",
            CollisionRole::Trigger => "trigger",
        },
        "monster": collision.monster,
        "deadMonster": collision.dead_monster,
    });
    if collision.q1_corpse {
        collision_value["q1Corpse"] = json!(true);
    }
    if let Some(q3_owner) = &collision.q3_owner {
        collision_value["q3Owner"] = json!({
            "entityNumber": q3_owner.entity_number,
            "ownerNumber": q3_owner.owner_number,
        });
    }
    json!({
        "body": {
            "actor": wire_actor(&body.actor),
            "state": {
                "origin": wire_vec3(&body.state.origin),
                "angles": wire_vec3(&body.state.angles),
                "velocity": wire_vec3(&body.state.velocity),
                "bounds": wire_bounds(&body.state.bounds),
                "ground": body.state.ground.as_ref().map(wire_actor),
            },
            "linkCount": body.link_count,
            "absoluteBounds": wire_bounds(&body.absolute_bounds),
        },
        "collision": collision_value,
    })
}

fn read_collision(reader: &SaveReader<'_>, owner: &IdentityOwner) -> Result<SpatialActor, SaveFormatError> {
    let body_reader = reader.field("body")?;
    let state_reader = body_reader.field("state")?;
    let collision_reader = reader.field("collision")?;
    let shape_reader = collision_reader.field("shape")?;
    let shape_kind = shape_reader.field("kind")?.choice(&["box", "capsule", "model"])?;
    Ok(SpatialActor {
        body: LinkedBody {
            actor: read_actor(&body_reader.field("actor")?, owner)?,
            state: BodyState {
                origin: read_vector(&state_reader.field("origin")?)?,
                angles: read_vector(&state_reader.field("angles")?)?,
                velocity: read_vector(&state_reader.field("velocity")?)?,
                bounds: read_bounds(&state_reader.field("bounds")?)?,
                ground: state_reader.field("ground")?.nullable(|value| read_actor(&value, owner))?,
            },
            link_count: body_reader.field("linkCount")?.integer(0)? as u32,
            absolute_bounds: read_bounds(&body_reader.field("absoluteBounds")?)?,
        },
        collision: ActorCollision {
            family: match collision_reader.field("family")?.choice(&["q1", "q2", "q3"])?.as_str() {
                "q1" => CollisionFamily::Q1,
                "q2" => CollisionFamily::Q2,
                _ => CollisionFamily::Q3,
            },
            shape: match shape_kind.as_str() {
                "model" => ActorCollisionShape::Model(shape_reader.field("model")?.integer(0)? as u32),
                "capsule" => ActorCollisionShape::Capsule,
                _ => ActorCollisionShape::Box,
            },
            contents: collision_reader.field("contents")?.integer(i64::MIN)? as i32,
            owner: collision_reader.field("owner")?.nullable(|value| read_actor(&value, owner))?,
            role: match collision_reader.field("role")?.choice(&["solid", "trigger"])?.as_str() {
                "solid" => CollisionRole::Solid,
                _ => CollisionRole::Trigger,
            },
            monster: collision_reader.field("monster")?.boolean()?,
            dead_monster: collision_reader.field("deadMonster")?.boolean()?,
            q1_corpse: match collision_reader.field("q1Corpse") {
                Ok(value) => value.literal_bool(true)?,
                Err(_) => false,
            },
            q3_owner: collision_reader.field("q3Owner")?.nullable(|value| {
                Ok(Q3Owner {
                    entity_number: value.field("entityNumber")?.integer(i64::MIN)? as i32,
                    owner_number: value.field("ownerNumber")?.integer(i64::MIN)? as i32,
                })
            })?,
        },
    })
}

// ---------------------------------------------------------------------------
// encodeUnifiedPrediction / decodeUnifiedPrediction
// ---------------------------------------------------------------------------

pub fn encode_unified_prediction(projection: &UnifiedPredictionProjection) -> Result<Vec<u8>, SaveFormatError> {
    let bytes = quake_persistence::save_value::encode_checkpoint_value(&json!({
        "schema": "qts-unified-prediction",
        "version": 1,
        "actor": wire_actor(&projection.actor),
        "sequence": projection.sequence,
        "commandTimeMilliseconds": projection.command_time_milliseconds,
        "profile": write_profile(&projection.profile),
        "state": write_movement(&projection.state),
        "arsenal": write_arsenal(&projection.arsenal),
        "animation": write_actor_animation(&projection.animation),
        "standingBounds": wire_bounds(&projection.standing_bounds),
        "standingViewHeight": projection.standing_view_height,
        "bounds": wire_bounds(&projection.bounds),
        "viewAngles": wire_vec3(&projection.view_angles),
        "viewHeight": projection.view_height,
        "viewOffset": wire_vec3(&projection.view_offset),
        "environment": write_environment(&projection.environment),
        "contact": projection.contact.as_ref().map(write_contact),
        "collisions": projection.collisions.iter().map(write_collision).collect::<Vec<_>>(),
    }))?;
    if bytes.len() > MAX_PREDICTION_BYTES {
        return Err(error("Unified prediction exceeds byte limit"));
    }
    Ok(bytes)
}

pub fn decode_unified_prediction(bytes: &[u8], owner: &IdentityOwner) -> Result<UnifiedPredictionProjection, SaveFormatError> {
    if bytes.len() > MAX_PREDICTION_BYTES {
        return Err(error("Unified prediction exceeds byte limit"));
    }
    let value = quake_persistence::save_value::decode_checkpoint_value(bytes)?;
    let reader = SaveReader::new(&value);
    reader.field("schema")?.literal_string("qts-unified-prediction")?;
    reader.field("version")?.literal_i64(1)?;
    let state = read_movement(&reader.field("state")?, owner)?;
    let profile = read_profile(&reader.field("profile")?)?;
    if state.kind() != profile_kind(&profile) {
        return reader.fail("movement state differs from profile");
    }
    Ok(UnifiedPredictionProjection {
        actor: read_actor(&reader.field("actor")?, owner)?,
        sequence: reader.field("sequence")?.integer(-1)?,
        command_time_milliseconds: reader.field("commandTimeMilliseconds")?.finite()?,
        state,
        profile,
        arsenal: read_arsenal(&reader.field("arsenal")?)?,
        animation: read_actor_animation(&reader.field("animation")?)?,
        standing_bounds: read_bounds(&reader.field("standingBounds")?)?,
        standing_view_height: reader.field("standingViewHeight")?.finite()?,
        bounds: read_bounds(&reader.field("bounds")?)?,
        view_angles: read_vector(&reader.field("viewAngles")?)?,
        view_height: reader.field("viewHeight")?.finite()?,
        view_offset: read_vector(&reader.field("viewOffset")?)?,
        environment: read_environment(&reader.field("environment")?)?,
        contact: reader.field("contact")?.nullable(|value| read_contact(&value, owner))?,
        collisions: reader.field("collisions")?.list(|item| read_collision(&item, owner))?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::gameplay::InventoryEntry;

    fn test_owner() -> IdentityOwner {
        quake_contracts::identity::create_identity_owner("test-session")
    }

    fn test_state() -> MovementState {
        MovementState::Q1Netquake(quake_contracts::movement::Q1MovementState {
            origin: Vec3 { x: 1.0, y: 2.0, z: 3.0 },
            velocity: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            angles: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            old_origin: Vec3 { x: 1.0, y: 2.0, z: 3.0 },
            angular_velocity: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            view_angles: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            punch_angles: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            move_type: 0,
            flags: 0,
            ground: TraceHit::None,
            water_level: 1,
            water_type: 2,
            teleport_time_seconds: 0.0,
            water_jump_direction: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            ideal_pitch: 0.0,
            fix_angle: false,
            health: 100,
        })
    }

    fn test_profile() -> MovementProfile {
        MovementProfile::Q1Netquake(Q1MovementProfile {
            fields: quake_contracts::movement::MovementProfileFields {
                id: "q1:classic".to_string(),
                clock: quake_contracts::time::ClockProfile::Q1Netquake {
                    minimum_frame_seconds: 0.001,
                    maximum_frame_seconds: 0.1,
                    fixed_frame_seconds: None,
                },
                numeric: quake_contracts::numeric::NumericProfile {
                    id: "q1:binary32".to_string(),
                    arithmetic: quake_contracts::numeric::ArithmeticProfile::Binary32,
                    float_to_int: quake_contracts::numeric::FloatToIntProfile::QvmIndefinite,
                },
            },
            edition: Q1MovementEdition::Classic,
            parameters: Q1MovementParameters {
                gravity: 800.0,
                stop_speed: 100.0,
                max_speed: 320.0,
                spectator_max_speed: 320.0,
                accelerate: 10.0,
                air_accelerate: 10.0,
                water_accelerate: 4.0,
                friction: 6.0,
                water_friction: 4.0,
                entity_gravity: 1.0,
            },
            edge_friction: 1.0,
            no_clip_angle_hack: false,
        })
    }

    fn test_projection(owner: &IdentityOwner) -> UnifiedPredictionProjection {
        UnifiedPredictionProjection {
            actor: owner.actor(1, 1),
            sequence: 42,
            command_time_milliseconds: 123.5,
            state: test_state(),
            profile: test_profile(),
            arsenal: ArsenalState {
                provider: "q1:classic".to_string(),
                active_weapon: Some("q1:lightning".to_string()),
                state: WeaponState::Q1 {
                    frame: 1,
                    attack_finished_seconds: 0.1,
                    source_weapon: 3,
                },
                ammo: vec![InventoryEntry {
                    item: "q1:cells".to_string(),
                    count: 50,
                    capacity: 100,
                    count_policy: Some(InventoryCountPolicy::Stack),
                }],
            },
            animation: ActorAnimationState {
                provider: "q1:classic".to_string(),
                state: AnimationState::Q1 {
                    frame: 2,
                    next_frame_seconds: 0.2,
                },
            },
            standing_bounds: Bounds {
                min: Vec3 { x: -1.0, y: -1.0, z: 0.0 },
                max: Vec3 { x: 1.0, y: 1.0, z: 2.0 },
            },
            standing_view_height: 22.0,
            bounds: Bounds {
                min: Vec3 { x: -1.0, y: -1.0, z: 0.0 },
                max: Vec3 { x: 1.0, y: 1.0, z: 2.0 },
            },
            view_angles: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            view_height: 22.0,
            view_offset: Vec3 { x: 0.0, y: 0.0, z: 22.0 },
            environment: UnifiedEnvironment {
                health: 100.0,
                flight: false,
                haste: false,
                invulnerable: false,
                gravity_multiplier: 1.0,
                client_outputs: None,
            },
            contact: Some(UnifiedContact {
                ground: TraceHit::Actor { actor: owner.actor(2, 1) },
                water_level: 1,
                water_type: 2,
            }),
            collisions: vec![],
        }
    }

    #[test]
    fn prediction_round_trip() {
        let owner = test_owner();
        let projection = test_projection(&owner);
        let bytes = encode_unified_prediction(&projection).unwrap();
        let decoded = decode_unified_prediction(&bytes, &owner).unwrap();
        assert_eq!(decoded.sequence, 42);
        assert_eq!(decoded.command_time_milliseconds, 123.5);
        assert_eq!(decoded.state.kind(), "q1-netquake");
        assert_eq!(decoded.standing_view_height, 22.0);
        match &decoded.contact {
            Some(contact) => assert_eq!(contact.ground, TraceHit::Actor { actor: owner.actor(2, 1) }),
            None => panic!("contact missing"),
        }
        // Contracts state/profile lack PartialEq; byte-stability of a
        // re-encode proves the full decode preserved every field.
        let reencoded = encode_unified_prediction(&decoded).unwrap();
        assert_eq!(reencoded, bytes);
    }

    #[test]
    fn prediction_state_profile_kind_mismatch_rejected() {
        let owner = test_owner();
        let mut projection = test_projection(&owner);
        projection.profile = MovementProfile::Q1Quakeworld(
            quake_contracts::movement::QwMovementProfile {
                fields: quake_contracts::movement::MovementProfileFields {
                    id: "qw:classic".to_string(),
                    clock: quake_contracts::time::ClockProfile::Q1Quakeworld {
                        maximum_command_milliseconds: 180,
                    },
                    numeric: quake_contracts::numeric::NumericProfile {
                    id: "q1:binary32".to_string(),
                    arithmetic: quake_contracts::numeric::ArithmeticProfile::Binary32,
                    float_to_int: quake_contracts::numeric::FloatToIntProfile::QvmIndefinite,
                },
                },
                parameters: Q1MovementParameters {
                    gravity: 800.0,
                    stop_speed: 100.0,
                    max_speed: 320.0,
                    spectator_max_speed: 320.0,
                    accelerate: 10.0,
                    air_accelerate: 10.0,
                    water_accelerate: 4.0,
                    friction: 6.0,
                    water_friction: 4.0,
                    entity_gravity: 1.0,
                },
            },
        );
        let bytes = encode_unified_prediction(&projection).unwrap();
        let error = decode_unified_prediction(&bytes, &owner).unwrap_err();
        assert!(error.message.contains("differs from profile"), "{}", error.message);
    }

    #[test]
    fn prediction_q3_state_round_trip() {
        let owner = test_owner();
        let mut projection = test_projection(&owner);
        projection.state = MovementState::Q3(quake_contracts::movement::Q3MovementState {
            command_time_milliseconds: 16000,
            movement_type: 0,
            bob_cycle: 0,
            movement_flags: 0,
            movement_time_milliseconds: 16000,
            origin: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            velocity: Vec3 { x: 1.0, y: 0.0, z: 0.0 },
            gravity: 800.0,
            speed: 320,
            delta_angle_words: [0, 0, 0],
            movement_direction: 0,
            grapple_point: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            flags: 0,
            view_angles: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            view_height: 26.0,
            ground: TraceHit::World { model: 1 },
            predictable_event_sequence: 0,
            jump_pad: Some(owner.actor(3, 1)),
            movement_frame: 1,
            jump_pad_frame: 0,
        });
        projection.profile = MovementProfile::Q3(Q3MovementProfile {
            fields: quake_contracts::movement::MovementProfileFields {
                id: "q3:baseq3".to_string(),
                clock: quake_contracts::time::ClockProfile::Q3 {
                    server_frame_milliseconds: 50,
                    fixed_movement_milliseconds: None,
                    maximum_command_milliseconds: 200,
                },
                numeric: quake_contracts::numeric::NumericProfile {
                    id: "q1:binary32".to_string(),
                    arithmetic: quake_contracts::numeric::ArithmeticProfile::Binary32,
                    float_to_int: quake_contracts::numeric::FloatToIntProfile::QvmIndefinite,
                },
            },
            product: Q3Product::Baseq3,
            fixed_milliseconds: None,
            no_footsteps: false,
            ladders: None,
        });
        let bytes = encode_unified_prediction(&projection).unwrap();
        let decoded = decode_unified_prediction(&bytes, &owner).unwrap();
        assert_eq!(decoded.state.kind(), "q3");
        // Byte-stability proves every Q3 field survives the round trip.
        let reencoded = encode_unified_prediction(&decoded).unwrap();
        assert_eq!(reencoded, bytes);
    }
}
