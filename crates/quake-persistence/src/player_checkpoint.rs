// SPDX-License-Identifier: GPL-2.0-or-later
//! Player checkpoint readers.
//! Port of `readAnimation`, `readActorAnimation`, `saveHit` /
//! `readHit`, `readMovement`, `readWeapon`, and `readArsenal` from
//! `src/app/bootstrap/simulation/player-checkpoint.ts`.

use crate::recipe::ProviderReference;
use quake_contracts::gameplay::ArsenalIntent;
use quake_contracts::identity::ActorId;
use quake_contracts::math::{bounds, Vec3};
use quake_contracts::movement::{
    ActorAnimationState, AnimationState, ArsenalState, MovementState, Q1MovementState, Q3MovementState,
    QwMovementState, WeaponState,
};
use quake_contracts::protocol::{Q1UserCommand, Q2MovementState, Q2RereleaseMovementState};
use quake_contracts::scene_trace::TraceHit;

use crate::save_image::SavedActorId;
use crate::save_value::{namespaced, SaveFormatError, SaveReader};

fn number(reader: &SaveReader<'_>) -> Result<f64, SaveFormatError> {
    reader.number()
}

/// `readAnimation`: kind-discriminated animation state.
pub fn read_animation(reader: &SaveReader<'_>) -> Result<AnimationState, SaveFormatError> {
    match reader.field("kind")?.choice(&["q1", "q2", "q3"])?.as_str() {
        "q1" => Ok(AnimationState::Q1 {
            frame: number(&reader.field("frame")?)? as i32,
            next_frame_seconds: number(&reader.field("nextFrameSeconds")?)? as f32,
        }),
        "q2" => Ok(AnimationState::Q2 {
            frame: number(&reader.field("frame")?)? as i32,
            end_frame: number(&reader.field("endFrame")?)? as i32,
            priority: number(&reader.field("priority")?)? as i32,
            duck: reader.field("duck")?.boolean()?,
            run: reader.field("run")?.boolean()?,
        }),
        "q3" => Ok(AnimationState::Q3 {
            legs: number(&reader.field("legs")?)? as i32,
            torso: number(&reader.field("torso")?)? as i32,
            legs_timer_milliseconds: number(&reader.field("legsTimerMilliseconds")?)? as i32,
            torso_timer_milliseconds: number(&reader.field("torsoTimerMilliseconds")?)? as i32,
        }),
        kind => reader.fail(&format!("unsupported animation kind {kind}")),
    }
}

/// `Q3CharacterCheckpoint` in `src/app/bootstrap/simulation/player-checkpoint.ts`.
pub struct Q3CharacterCheckpoint {
    pub product: String,
    pub animation: AnimationState,
    pub flags: f64,
    pub event_sequence: i64,
    pub respawn_time: f64,
    pub spawn_count: i64,
    pub dead: bool,
    pub gibbed: bool,
    pub initialized: bool,
}

/// `readQ3Character` in `src/app/bootstrap/simulation/player-checkpoint.ts`.
pub fn read_q3_character(reader: &SaveReader<'_>) -> Result<Q3CharacterCheckpoint, SaveFormatError> {
    reader.field("version")?.literal_i64(1)?;
    let animation = read_animation(&reader.field("animation")?)?;
    if !matches!(animation, AnimationState::Q3 { .. }) {
        return reader.fail("Q3 character needs Q3 animation state");
    }
    Ok(Q3CharacterCheckpoint {
        product: reader.field("product")?.choice(&["baseq3", "missionpack"])?,
        animation,
        flags: number(&reader.field("flags")?)?,
        event_sequence: reader.field("eventSequence")?.integer(0)?,
        respawn_time: number(&reader.field("respawnTime")?)?,
        spawn_count: reader.field("spawnCount")?.integer(0)?,
        dead: reader.field("dead")?.boolean()?,
        gibbed: reader.field("gibbed")?.boolean()?,
        initialized: reader.field("initialized")?.boolean()?,
    })
}

/// `Q1TravelState` in `src/app/bootstrap/simulation/player-checkpoint.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1TravelState {
    pub health: f64,
    pub max_health: f64,
    pub armor: crate::armor::ArmorState,
    pub inventory: Vec<crate::armor::InventoryEntry>,
    pub weapon: String,
    pub extensions: Vec<Q1TravelExtension>,
}

/// `Q1TravelExtension` in `src/app/bootstrap/simulation/player-checkpoint.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1TravelExtension {
    pub id: String,
    pub bytes: Vec<u8>,
}

/// `readQ1Travel` in `src/app/bootstrap/simulation/player-checkpoint.ts`.
pub fn read_q1_travel(reader: &SaveReader<'_>) -> Result<Q1TravelState, SaveFormatError> {
    let weapon = reader.field("weapon")?.choice(&crate::q1_foundation::Q1_WEAPON_IDS)?;
    Ok(Q1TravelState {
        health: number(&reader.field("health")?)?,
        max_health: number(&reader.field("maxHealth")?)?,
        armor: crate::armor::read_armor(&reader.field("armor")?)?,
        inventory: reader
            .field("inventory")?
            .list(|item| crate::armor::read_inventory_entry(&item))?,
        weapon,
        extensions: reader.field("extensions")?.list(|item| {
            Ok(Q1TravelExtension {
                id: item.field("id")?.string()?,
                bytes: item.field("bytes")?.bytes()?,
            })
        })?,
    })
}

/// `Q2PlayerView` in `src/app/bootstrap/simulation/player-checkpoint.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2PlayerView {
    pub angles: (f64, f64, f64),
    pub offset: (f64, f64, f64),
    pub kick_angles: (f64, f64, f64),
    pub gun_angles: (f64, f64, f64),
    pub gun_offset: (f64, f64, f64),
    pub blend: (f64, f64, f64, f64),
    pub fov: f64,
    pub underwater: bool,
    pub flashes: f64,
    pub health: f64,
    pub armor: f64,
    pub ammo: f64,
    pub score: f64,
    pub selected_item: Option<String>,
    pub timer: Option<Q2ViewTimer>,
    pub spectator: bool,
    pub layouts: f64,
}

/// `Q2ViewTimer` in `src/app/bootstrap/simulation/player-checkpoint.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2ViewTimer {
    pub item: String,
    pub seconds: f64,
}

/// `readQ2View` in `src/app/bootstrap/simulation/player-checkpoint.ts`.
pub fn read_q2_view(reader: &SaveReader<'_>) -> Result<Q2PlayerView, SaveFormatError> {
    let blend = reader.field("blend")?;
    let (bx, by, bz) = crate::save_profiles::read_vector(&blend)?;
    Ok(Q2PlayerView {
        angles: crate::save_profiles::read_vector(&reader.field("angles")?)?,
        offset: crate::save_profiles::read_vector(&reader.field("offset")?)?,
        kick_angles: crate::save_profiles::read_vector(&reader.field("kickAngles")?)?,
        gun_angles: crate::save_profiles::read_vector(&reader.field("gunAngles")?)?,
        gun_offset: crate::save_profiles::read_vector(&reader.field("gunOffset")?)?,
        blend: (bx, by, bz, number(&blend.field("w")?)?),
        fov: number(&reader.field("fov")?)?,
        underwater: reader.field("underwater")?.boolean()?,
        flashes: number(&reader.field("flashes")?)?,
        health: number(&reader.field("health")?)?,
        armor: number(&reader.field("armor")?)?,
        ammo: number(&reader.field("ammo")?)?,
        score: number(&reader.field("score")?)?,
        selected_item: reader
            .field("selectedItem")?
            .nullable(|item| namespaced(&item))?,
        timer: reader.field("timer")?.nullable(|item| {
            Ok(Q2ViewTimer {
                item: namespaced(&item.field("item")?)?,
                seconds: item.field("seconds")?.number()?,
            })
        })?,
        spectator: reader.field("spectator")?.boolean()?,
        layouts: number(&reader.field("layouts")?)?,
    })
}

/// `WorldText` in `src/text/world.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct WorldText {
    pub content: String,
    pub text: String,
    pub origin: (f64, f64, f64),
    pub color: (f64, f64, f64, f64),
    pub cell_size: f64,
    pub fixed_angles: Option<(f64, f64, f64)>,
    pub depth_test: bool,
    pub font: String,
    pub distance_cull_factor: Option<f64>,
}

/// `readWorldText` in `src/app/bootstrap/network/unified-frame-values.ts`.
pub fn read_world_text(reader: &SaveReader<'_>) -> Result<WorldText, SaveFormatError> {
    let orientation = reader.field("orientation")?;
    let kind = orientation.field("kind")?.choice(&["billboard", "fixed"])?;
    Ok(WorldText {
        content: crate::recipe::read_content_id(&reader.field("content")?)?,
        text: reader.field("text")?.string()?,
        origin: crate::save_profiles::read_vector(&reader.field("origin")?)?,
        color: crate::save_value::color(&reader.field("color")?)?,
        cell_size: crate::save_value::positive(&reader.field("cellSize")?)?,
        fixed_angles: if kind == "fixed" {
            Some(crate::save_profiles::read_vector(&orientation.field("angles")?)?)
        } else {
            None
        },
        depth_test: reader.field("depthTest")?.boolean()?,
        font: reader.field("font")?.choice(&["classic", "selected"])?,
        distance_cull_factor: reader
            .field("distanceCullFactor")?
            .nullable(|item| item.finite())?,
    })
}

/// `Q3CharacterView` in `src/content/q3/foundation/presentation.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3CharacterView {
    pub actor: crate::save_image::SavedActorId,
    pub origin: (f64, f64, f64),
    pub angles: (f64, f64, f64),
    pub velocity: (f64, f64, f64),
    pub movement_direction: i64,
    pub legs: i64,
    pub torso: i64,
    pub legs_timer_milliseconds: f64,
    pub torso_timer_milliseconds: f64,
    pub source_flags: i64,
    pub powerups: i64,
    pub team: Option<String>,
    pub color: (f64, f64, f64, f64),
    pub scale: Option<f64>,
    pub opacity: Option<f64>,
}

/// `readCharacterView` in `src/app/bootstrap/network/unified-frame-values.ts`.
pub fn read_character_view(reader: &SaveReader<'_>) -> Result<Q3CharacterView, SaveFormatError> {
    let animation = reader.field("animation")?;
    animation.field("kind")?.choice(&["q3"])?;
    Ok(Q3CharacterView {
        actor: crate::q1_foundation::read_saved_actor(&reader.field("actor")?)?,
        origin: crate::save_profiles::read_vector(&reader.field("origin")?)?,
        angles: crate::save_profiles::read_vector(&reader.field("angles")?)?,
        velocity: crate::save_profiles::read_vector(&reader.field("velocity")?)?,
        movement_direction: reader.field("movementDirection")?.integer(i64::MIN)?,
        legs: animation.field("legs")?.integer(i64::MIN)?,
        torso: animation.field("torso")?.integer(i64::MIN)?,
        legs_timer_milliseconds: animation.field("legsTimerMilliseconds")?.finite()?,
        torso_timer_milliseconds: animation.field("torsoTimerMilliseconds")?.finite()?,
        source_flags: reader.field("sourceFlags")?.integer(i64::MIN)?,
        powerups: reader.field("powerups")?.integer(i64::MIN)?,
        team: reader
            .field("team")?
            .nullable(|item| item.choice(&["red", "blue"]))?,
        color: crate::save_value::color(&reader.field("color")?)?,
        scale: reader.field("scale")?.nullable(|item| item.finite())?,
        opacity: reader.field("opacity")?.nullable(|item| item.finite())?,
    })
}

/// `readActorAnimation`: provider-namespaced animation state.
pub fn read_actor_animation(reader: &SaveReader<'_>) -> Result<ActorAnimationState, SaveFormatError> {
    Ok(ActorAnimationState {
        provider: namespaced(&reader.field("provider")?)?,
        state: read_animation(&reader.field("state")?)?,
    })
}

/// `readHit`.
pub fn read_hit(
    reader: &SaveReader<'_>,
    reference: &dyn Fn(SavedActorId) -> ActorId,
) -> Result<TraceHit, SaveFormatError> {
    match reader.field("kind")?.choice(&["none", "world", "actor"])?.as_str() {
        "none" => Ok(TraceHit::None),
        "world" => Ok(TraceHit::World {
            model: reader.field("model")?.integer(0)? as u32,
        }),
        _ => Ok(TraceHit::Actor {
            actor: reference(crate::q1_foundation::read_saved_actor(&reader.field("actor")?)?),
        }),
    }
}

fn triple(reader: &SaveReader<'_>) -> Result<[i32; 3], SaveFormatError> {
    let values = reader.list(|value| value.number())?;
    if values.len() != 3 {
        return reader.fail("expected three numbers");
    }
    Ok([
        values[0] as i32,
        values[1] as i32,
        values[2] as i32,
    ])
}

/// `readMovement`.
pub fn read_movement(
    reader: &SaveReader<'_>,
    reference: &dyn Fn(SavedActorId) -> ActorId,
) -> Result<MovementState, SaveFormatError> {
    let vector = |name: &str| crate::q3_save_values::read_vector(&reader.field(name)?);
    let number = |name: &str| reader.field(name)?.number();
    match reader.field("kind")?.choice(&[
        "q1-netquake",
        "q1-quakeworld",
        "q2-classic",
        "q2-rerelease",
        "q3",
    ])?.as_str()
    {
        "q1-netquake" => Ok(MovementState::Q1Netquake(Q1MovementState {
            origin: vector("origin")?,
            velocity: vector("velocity")?,
            angles: vector("angles")?,
            old_origin: vector("oldOrigin")?,
            angular_velocity: vector("angularVelocity")?,
            view_angles: vector("viewAngles")?,
            punch_angles: vector("punchAngles")?,
            move_type: number("moveType")? as i32,
            flags: number("flags")? as i32,
            ground: read_hit(&reader.field("ground")?, reference)?,
            water_level: number("waterLevel")? as i32,
            water_type: number("waterType")? as i32,
            teleport_time_seconds: number("teleportTimeSeconds")? as f32,
            water_jump_direction: vector("waterJumpDirection")?,
            ideal_pitch: number("idealPitch")? as f32,
            fix_angle: reader.field("fixAngle")?.boolean()?,
            health: number("health")? as i32,
        })),
        "q1-quakeworld" => Ok(MovementState::Q1Quakeworld(QwMovementState {
            origin: vector("origin")?,
            velocity: vector("velocity")?,
            angles: vector("angles")?,
            old_buttons: number("oldButtons")? as i32,
            water_jump_time_seconds: number("waterJumpTimeSeconds")? as f32,
            dead: reader.field("dead")?.boolean()?,
            spectator: number("spectator")? as i32,
            ground: read_hit(&reader.field("ground")?, reference)?,
        })),
        "q2-classic" => Ok(MovementState::Q2Classic(Q2MovementState {
            state_type: number("type")? as i32,
            origin_eighths: triple(&reader.field("originEighths")?)?,
            velocity_eighths: triple(&reader.field("velocityEighths")?)?,
            flags: number("flags")? as i32,
            time_eight_milliseconds: number("timeEightMilliseconds")? as i32,
            gravity: number("gravity")?,
            delta_angle_shorts: triple(&reader.field("deltaAngleShorts")?)?,
        })),
        "q2-rerelease" => Ok(MovementState::Q2Rerelease(Q2RereleaseMovementState {
            state_type: number("type")? as i32,
            origin: vector("origin")?,
            velocity: vector("velocity")?,
            flags: number("flags")? as i32,
            time_milliseconds: number("timeMilliseconds")? as i32,
            gravity: number("gravity")?,
            delta_angles: vector("deltaAngles")?,
            view_height: number("viewHeight")?,
        })),
        _ => Ok(MovementState::Q3(Q3MovementState {
            command_time_milliseconds: number("commandTimeMilliseconds")? as i32,
            movement_type: number("movementType")? as i32,
            bob_cycle: number("bobCycle")? as i32,
            movement_flags: number("movementFlags")? as i32,
            movement_time_milliseconds: number("movementTimeMilliseconds")? as i32,
            origin: vector("origin")?,
            velocity: vector("velocity")?,
            gravity: number("gravity")? as f32,
            speed: number("speed")? as i32,
            delta_angle_words: triple(&reader.field("deltaAngleWords")?)?,
            movement_direction: number("movementDirection")? as i32,
            grapple_point: vector("grapplePoint")?,
            flags: number("flags")? as i32,
            view_angles: vector("viewAngles")?,
            view_height: number("viewHeight")? as f32,
            ground: read_hit(&reader.field("ground")?, reference)?,
            predictable_event_sequence: number("predictableEventSequence")? as u32,
            jump_pad: reader
                .field("jumpPad")?
                .nullable(|value| Ok(reference(crate::q1_foundation::read_saved_actor(&value)?)))?,
            movement_frame: number("movementFrame")? as i32,
            jump_pad_frame: number("jumpPadFrame")? as i32,
        })),
    }
}

/// `readWeapon`.
pub fn read_weapon(reader: &SaveReader<'_>) -> Result<WeaponState, SaveFormatError> {
    match reader.field("kind")?.choice(&["q1", "q2", "q3"])?.as_str() {
        "q1" => Ok(WeaponState::Q1 {
            frame: reader.field("frame")?.number()? as i32,
            attack_finished_seconds: reader.field("attackFinishedSeconds")?.number()? as f32,
            source_weapon: reader.field("sourceWeapon")?.number()? as i32,
        }),
        "q2" => Ok(WeaponState::Q2 {
            gun_frame: reader.field("gunFrame")?.number()? as i32,
            state: reader.field("state")?.number()? as i32,
            pending_weapon: reader
                .field("pendingWeapon")?
                .nullable(|value| namespaced(&value))?,
            machinegun_shots: reader.field("machinegunShots")?.number()? as i32,
            grenade_time: crate::save_profiles::read_time(&reader.field("grenadeTime")?)?,
            grenade_blew_up: reader.field("grenadeBlewUp")?.boolean()?,
        }),
        _ => Ok(WeaponState::Q3 {
            source_weapon: reader.field("sourceWeapon")?.number()? as i32,
            state: reader.field("state")?.number()? as i32,
            time_milliseconds: reader.field("timeMilliseconds")?.number()? as i32,
        }),
    }
}

/// `readArsenal`.
pub fn read_arsenal(reader: &SaveReader<'_>) -> Result<ArsenalState, SaveFormatError> {
    Ok(ArsenalState {
        provider: namespaced(&reader.field("provider")?)?,
        active_weapon: reader
            .field("activeWeapon")?
            .nullable(|value| namespaced(&value))?,
        state: read_weapon(&reader.field("state")?)?,
        ammo: reader
            .field("ammo")?
            .list(|item| crate::armor::read_inventory_entry(&item))?
            .into_iter()
            .map(|entry| quake_contracts::gameplay::InventoryEntry {
                item: entry.item,
                count: entry.count as i32,
                capacity: entry.capacity as i32,
                count_policy: entry.count_policy.map(|policy| match policy {
                    crate::armor::InventoryCountPolicy::Stack => {
                        quake_contracts::gameplay::InventoryCountPolicy::Stack
                    }
                    crate::armor::InventoryCountPolicy::SourceCounter { arithmetic } => {
                        quake_contracts::gameplay::InventoryCountPolicy::SourceCounter {
                            arithmetic: match arithmetic.as_str() {
                                "binary64" => {
                                    quake_contracts::gameplay::SourceArithmetic::Binary64
                                }
                                "int32" => quake_contracts::gameplay::SourceArithmetic::Int32,
                                _ => quake_contracts::gameplay::SourceArithmetic::Binary32,
                            },
                        }
                    }
                }),
            })
            .collect(),
    })
}

/// Movement cutscene state in a saved movement player.
#[derive(Clone, Debug, PartialEq)]
pub struct MovementCutscene {
    pub origin: Vec3,
    pub angles: Vec3,
    pub view_offset: Vec3,
}

/// Saved movement-player checkpoint.
#[derive(Clone, Debug, PartialEq)]
pub struct SavedMovementPlayer {
    pub character_definition: Option<ProviderReference>,
    pub character_appearance: Option<ProviderReference>,
    pub body_shape_base: Option<quake_contracts::math::Bounds>,
    pub fixed_pose_active: bool,
    pub arsenal_intent: Option<ArsenalIntent>,
    pub net_quake_command: Option<Q1UserCommand>,
    pub flight: bool,
    pub actor: SavedActorId,
    pub client_slot: i64,
    pub state: MovementState,
    pub arsenal: ArsenalState,
    pub animation: ActorAnimationState,
    pub view_angles: Vec3,
    pub command_angles: Vec3,
    pub view_height: f64,
    pub bounds: quake_contracts::math::Bounds,
    pub ground: TraceHit,
    pub water_level: f64,
    pub water_type: f64,
    pub intermission: bool,
    pub gravity_multiplier: f64,
    pub world_gravity: f64,
    pub buttons: f64,
    pub previous_buttons: f64,
    pub last_sequence: i64,
    pub last_weapon_seconds: f64,
    pub cutscene: Option<MovementCutscene>,
}

fn read_contract_bounds(reader: &SaveReader<'_>) -> Result<quake_contracts::math::Bounds, SaveFormatError> {
    let [min, max] = crate::save_profiles::read_bounds(reader)?;
    Ok(bounds(
        Vec3 {
            x: min.0 as f32,
            y: min.1 as f32,
            z: min.2 as f32,
        },
        Vec3 {
            x: max.0 as f32,
            y: max.1 as f32,
            z: max.2 as f32,
        },
    ))
}

/// `readMovementPlayer`.
pub fn read_movement_player(
    reader: &SaveReader<'_>,
    reference: &dyn Fn(SavedActorId) -> ActorId,
) -> Result<SavedMovementPlayer, SaveFormatError> {
    reader.field("version")?.literal_i64(1)?;
    let intent = reader.field("arsenalIntent")?;
    let arsenal_intent = if intent.raw().is_none() {
        None
    } else {
        intent.nullable(|value| {
            let impulse_reader = value.field("impulse")?;
            let impulse = if impulse_reader.raw().is_none() {
                None
            } else {
                let impulse = impulse_reader.integer(0)?;
                if impulse > 255 {
                    return impulse_reader.fail("source impulse exceeds one byte");
                }
                Some(impulse as f64)
            };
            Ok(ArsenalIntent {
                provider: namespaced(&value.field("provider")?)?,
                weapon: value
                    .field("weapon")?
                    .nullable(|item| namespaced(&item))?,
                use_holdable: value.field("useHoldable")?.boolean()?,
                impulse,
            })
        })?
    };
    let net_quake_command = reader
        .field("netQuakeCommand")?
        .nullable(|value| {
            value.field("kind")?.literal_string("q1-netquake")?;
            Ok(Q1UserCommand {
                acknowledged_server_time_seconds: value
                    .field("acknowledgedServerTimeSeconds")?
                    .finite()?,
                view_angles: crate::q3_save_values::read_vector(&value.field("viewAngles")?)?,
                forward_move: value.field("forwardMove")?.finite()?,
                side_move: value.field("sideMove")?.finite()?,
                up_move: value.field("upMove")?.finite()?,
                buttons: value.field("buttons")?.integer(0)? as f64,
                impulse: value.field("impulse")?.integer(0)? as f64,
            })
        })?;
    let character_definition = if reader.field("characterDefinition")?.raw().is_none() {
        None
    } else {
        Some(crate::recipe::read_provider(&reader.field("characterDefinition")?)?)
    };
    let character_appearance = if reader.field("characterAppearance")?.raw().is_none() {
        None
    } else {
        Some(crate::recipe::read_provider(&reader.field("characterAppearance")?)?)
    };
    let body_shape = reader.field("bodyShapeBase")?;
    let body_shape_base = if body_shape.raw().is_none() {
        None
    } else {
        body_shape.nullable(|reader| read_contract_bounds(&reader))?
    };
    let fixed_pose = reader.field("fixedPoseActive")?;
    let flight = reader.field("flight")?;
    Ok(SavedMovementPlayer {
        character_definition,
        character_appearance,
        body_shape_base,
        fixed_pose_active: if fixed_pose.raw().is_none() {
            false
        } else {
            fixed_pose.boolean()?
        },
        arsenal_intent,
        net_quake_command,
        flight: if flight.raw().is_none() {
            false
        } else {
            flight.boolean()?
        },
        actor: crate::q1_foundation::read_saved_actor(&reader.field("actor")?)?,
        client_slot: reader.field("clientSlot")?.integer(0)?,
        state: read_movement(&reader.field("state")?, reference)?,
        arsenal: read_arsenal(&reader.field("arsenal")?)?,
        animation: read_actor_animation(&reader.field("animation")?)?,
        view_angles: crate::q3_save_values::read_vector(&reader.field("viewAngles")?)?,
        command_angles: crate::q3_save_values::read_vector(&reader.field("commandAngles")?)?,
        view_height: reader.field("viewHeight")?.number()?,
        bounds: read_contract_bounds(&reader.field("bounds")?)?,
        ground: read_hit(&reader.field("ground")?, reference)?,
        water_level: reader.field("waterLevel")?.number()?,
        water_type: reader.field("waterType")?.number()?,
        intermission: reader.field("intermission")?.boolean()?,
        gravity_multiplier: reader.field("gravityMultiplier")?.number()?,
        world_gravity: reader.field("worldGravity")?.number()?,
        buttons: reader.field("buttons")?.number()?,
        previous_buttons: reader.field("previousButtons")?.number()?,
        last_sequence: reader.field("lastSequence")?.integer(-1)?,
        last_weapon_seconds: reader.field("lastWeaponSeconds")?.number()?,
        cutscene: reader
            .field("cutscene")?
            .nullable(|value| {
                Ok(MovementCutscene {
                    origin: crate::q3_save_values::read_vector(&value.field("origin")?)?,
                    angles: crate::q3_save_values::read_vector(&value.field("angles")?)?,
                    view_offset: crate::q3_save_values::read_vector(&value.field("viewOffset")?)?,
                })
            })?,
    })
}

#[cfg(test)]
mod player_checkpoint_tests {
    use super::*;

    fn reader(value: &serde_json::Value) -> SaveReader<'_> {
        SaveReader::with_path(value, "animation")
    }

    #[test]
    fn q1_state() {
        let value = serde_json::json!({"kind": "q1", "frame": 12, "nextFrameSeconds": 0.25});
        let state = read_animation(&reader(&value)).unwrap();
        match state {
            AnimationState::Q1 {
                frame,
                next_frame_seconds,
            } => {
                assert_eq!(frame, 12);
                assert_eq!(next_frame_seconds, 0.25);
            }
            _ => panic!("expected q1"),
        }
    }

    #[test]
    fn q2_state() {
        let value = serde_json::json!({"kind": "q2", "frame": 3, "endFrame": 9, "priority": 1, "duck": true, "run": false});
        match read_animation(&reader(&value)).unwrap() {
            AnimationState::Q2 { frame, end_frame, priority, duck, run } => {
                assert_eq!((frame, end_frame, priority, duck, run), (3, 9, 1, true, false));
            }
            _ => panic!("expected q2"),
        }
    }

    #[test]
    fn q3_actor_state() {
        let value = serde_json::json!({
            "provider": "q3:game",
            "state": {"kind": "q3", "legs": 20, "torso": 25, "legsTimerMilliseconds": 100, "torsoTimerMilliseconds": 200}
        });
        let actor = read_actor_animation(&reader(&value)).unwrap();
        assert_eq!(actor.provider, "q3:game");
        match actor.state {
            AnimationState::Q3 { legs, torso, legs_timer_milliseconds, torso_timer_milliseconds } => {
                assert_eq!((legs, torso, legs_timer_milliseconds, torso_timer_milliseconds), (20, 25, 100, 200));
            }
            _ => panic!("expected q3"),
        }
    }

    #[test]
    fn unknown_kind_rejected() {
        let value = serde_json::json!({"kind": "qw"});
        assert!(read_animation(&reader(&value)).is_err());
    }

    #[test]
    fn q3_character() {
        let value = serde_json::json!({
            "version": 1,
            "product": "baseq3",
            "animation": {"kind": "q3", "legs": 20, "torso": 25, "legsTimerMilliseconds": 100, "torsoTimerMilliseconds": 200},
            "flags": 3, "eventSequence": 7, "respawnTime": 1.5, "spawnCount": 2,
            "dead": false, "gibbed": false, "initialized": true,
        });
        let character = read_q3_character(&SaveReader::with_path(&value, "c")).unwrap();
        assert_eq!(character.product, "baseq3");
        assert_eq!(character.event_sequence, 7);
        assert!(character.initialized);
        let wrong = serde_json::json!({
            "version": 1, "product": "baseq3",
            "animation": {"kind": "q1", "frame": 1, "nextFrameSeconds": 0.0},
            "flags": 0, "eventSequence": 0, "respawnTime": 0.0, "spawnCount": 0,
            "dead": false, "gibbed": false, "initialized": false,
        });
        assert!(read_q3_character(&SaveReader::with_path(&wrong, "c")).is_err());
    }

    #[test]
    fn q1_travel() {
        let value = serde_json::json!({
            "health": 100, "maxHealth": 200,
            "armor": {"kind": "q1", "points": 100, "absorption": 0.5, "item": "q1:armor"},
            "inventory": [{"item": "q1:shells", "count": 20, "capacity": 100}],
            "weapon": "axe",
            "extensions": [],
        });
        let travel = read_q1_travel(&SaveReader::with_path(&value, "t")).unwrap();
        assert_eq!(travel.health, 100.0);
        assert_eq!(travel.weapon, "axe");
        assert_eq!(travel.inventory.len(), 1);
        let bad = serde_json::json!({
            "health": 100, "maxHealth": 200, "armor": {"kind": "none"},
            "inventory": [], "weapon": "railgun", "extensions": [],
        });
        assert!(read_q1_travel(&SaveReader::with_path(&bad, "t")).is_err());
    }

    #[test]
    fn world_text() {
        let value = serde_json::json!({
            "content": "q3:classic:baseq3:1",
            "text": "HELLO",
            "origin": {"x": 0.0, "y": 0.0, "z": 0.0},
            "color": {"x": 1.0, "y": 1.0, "z": 1.0, "w": 1.0},
            "cellSize": 8.0,
            "orientation": {"kind": "billboard"},
            "depthTest": true,
            "font": "classic",
        });
        let text = read_world_text(&SaveReader::with_path(&value, "w")).unwrap();
        assert_eq!(text.text, "HELLO");
        assert_eq!(text.fixed_angles, None);
        let fixed = serde_json::json!({
            "content": "q3:classic:baseq3:1",
            "text": "HELLO",
            "origin": {"x": 0.0, "y": 0.0, "z": 0.0},
            "color": {"x": 1.0, "y": 1.0, "z": 1.0, "w": 1.0},
            "cellSize": 8.0,
            "orientation": {"kind": "fixed", "angles": {"x": 0.0, "y": 90.0, "z": 0.0}},
            "depthTest": false,
            "font": "selected",
        });
        let fixed_text = read_world_text(&SaveReader::with_path(&fixed, "w")).unwrap();
        assert_eq!(fixed_text.fixed_angles, Some((0.0, 90.0, 0.0)));
    }

    #[test]
    fn character_view() {
        let v = serde_json::json!({"x": 0.0, "y": 0.0, "z": 0.0});
        let value = serde_json::json!({
            "actor": {"slot": 2, "generation": 1},
            "origin": v, "angles": v, "velocity": v,
            "movementDirection": 90,
            "animation": {"kind": "q3", "legs": 20, "torso": 25, "legsTimerMilliseconds": 100.0, "torsoTimerMilliseconds": 200.0},
            "sourceFlags": 0, "powerups": 1, "team": "red",
            "color": {"x": 1.0, "y": 1.0, "z": 1.0, "w": 1.0},
        });
        let view = read_character_view(&SaveReader::with_path(&value, "c")).unwrap();
        assert_eq!(view.actor.slot, 2);
        assert_eq!(view.legs, 20);
        assert_eq!(view.team.as_deref(), Some("red"));
        assert_eq!(view.scale, None);
    }

    #[test]
    fn movement_and_arsenal_readers() {
        use quake_contracts::identity::create_identity_owner;
        let owner = create_identity_owner("checkpoint-test");
        let actor = owner.actor(1, 0);
        let reference = |saved: SavedActorId| {
            assert_eq!(saved.slot, 1);
            actor.clone()
        };
        let movement = serde_json::json!({
            "kind": "q2-classic", "type": 1,
            "originEighths": [8, 16, 24], "velocityEighths": [0, 8, 0],
            "flags": 3, "timeEightMilliseconds": 100, "gravity": 800.0,
            "deltaAngleShorts": [1, 2, 3],
        });
        let MovementState::Q2Classic(state) = read_movement(&SaveReader::with_path(&movement, "m"), &reference).unwrap() else {
            panic!("expected Q2 classic");
        };
        assert_eq!(state.origin_eighths, [8, 16, 24]);
        let arsenal = serde_json::json!({
            "provider": "q2:game", "activeWeapon": "q2:weapon/shotgun",
            "state": {"kind": "q2", "gunFrame": 3, "state": 1, "pendingWeapon": null, "machinegunShots": 0, "grenadeTime": {"kind": "seconds", "value": 0.0}, "grenadeBlewUp": false},
            "ammo": [{"item": "q2:ammo/shells", "count": 20, "capacity": 100}],
        });
        let arsenal = read_arsenal(&SaveReader::with_path(&arsenal, "a")).unwrap();
        assert_eq!(arsenal.provider, "q2:game");
        assert_eq!(arsenal.ammo[0].count, 20);
    }

    #[test]
    fn saved_movement_player() {
        use quake_contracts::identity::create_identity_owner;
        let owner = create_identity_owner("saved-player-test");
        let actor = owner.actor(1, 0);
        let reference = |_: SavedActorId| actor.clone();
        let movement = serde_json::json!({
            "kind": "q2-classic", "type": 1,
            "originEighths": [8, 16, 24], "velocityEighths": [0, 8, 0],
            "flags": 3, "timeEightMilliseconds": 100, "gravity": 800.0,
            "deltaAngleShorts": [1, 2, 3],
        });
        let arsenal = serde_json::json!({
            "provider": "q2:game", "activeWeapon": null,
            "state": {"kind": "q2", "gunFrame": 3, "state": 1, "pendingWeapon": null, "machinegunShots": 0, "grenadeTime": {"kind": "seconds", "value": 0.0}, "grenadeBlewUp": false},
            "ammo": [],
        });
        let vector = serde_json::json!({"x": 0.0, "y": 0.0, "z": 0.0});
        let bounds = serde_json::json!({"min": vector.clone(), "max": vector.clone()});
        let value = serde_json::json!({
            "version": 1, "actor": {"slot": 1, "generation": 0}, "clientSlot": 2,
            "state": movement, "arsenal": arsenal,
            "animation": {"provider": "q2:game", "state": {"kind": "q2", "frame": 1, "endFrame": 3, "priority": 0, "duck": false, "run": false}},
            "viewAngles": vector, "commandAngles": vector, "viewHeight": 22.0, "bounds": bounds,
            "ground": {"kind": "none"}, "waterLevel": 0, "waterType": 0, "intermission": false,
            "gravityMultiplier": 1.0, "worldGravity": 800.0, "buttons": 0, "previousButtons": 0,
            "lastSequence": -1, "lastWeaponSeconds": 0.0, "cutscene": null,
        });
        let player = read_movement_player(&SaveReader::with_path(&value, "p"), &reference).unwrap();
        assert_eq!(player.client_slot, 2);
        assert_eq!(player.last_sequence, -1);
        assert_eq!(player.ground, TraceHit::None);
    }

    #[test]
    fn q2_view() {
        let v = serde_json::json!({"x": 0.0, "y": 0.0, "z": 0.0});
        let value = serde_json::json!({
            "angles": v, "offset": v, "kickAngles": v, "gunAngles": v, "gunOffset": v,
            "blend": {"x": 0.5, "y": 0.5, "z": 0.5, "w": 1.0},
            "fov": 90, "underwater": false, "flashes": 0, "health": 100, "armor": 50,
            "ammo": 10, "score": 3, "selectedItem": null, "timer": null, "spectator": false, "layouts": 0,
        });
        let view = read_q2_view(&SaveReader::with_path(&value, "v")).unwrap();
        assert_eq!(view.fov, 90.0);
        assert_eq!(view.blend, (0.5, 0.5, 0.5, 1.0));
        assert_eq!(view.selected_item, None);
        assert_eq!(view.timer, None);
    }
}
