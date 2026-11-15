// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 player-state conversion boundary.
//! Port of `src/app/bootstrap/simulation/q3/player-state.ts`:
//! movement, animation, equipment, and arsenal adapters between the
//! source player record and the movement contract.

use quake_content::game_state::{GameClient, GameEntity};
use quake_content::q3_arsenal::{ExternalSlot, Q3ArsenalRuntimeState};
use quake_content::{item_list, stat_schema, PlayerStateRecord, Team};
use quake_contracts::identity::{same_actor, ActorId};
use quake_contracts::movement::{
    ActorAnimationState, AnimationState, MovementEnvironment, Q3MovementState,
};
use quake_contracts::scene_trace::TraceHit;
use quake_movement::constants::{MoveType, Powerup};
use quake_movement::q3_timers::{MF_RESPAWNED, MF_USE_ITEM_HELD};

/// Source entity numbers recognized by the Q3 player-state boundary.
pub const ENTITYNUM_WORLD: i32 = 1022;
pub const ENTITYNUM_NONE: i32 = 1023;

/// Actor/in-use projection of one source entity record.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3EntityRecord {
    pub actor: ActorId,
    pub inuse: bool,
}

/// Source-slot entity records used by the player-state converters.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Q3EntityRecords {
    records: Vec<Option<Q3EntityRecord>>,
}

impl Q3EntityRecords {
    /// Records indexed by source entity slot.
    pub fn new() -> Self {
        Q3EntityRecords {
            records: vec![None; 1024],
        }
    }

    /// Insert or replace one source-slot record.
    pub fn set(&mut self, slot: i32, actor: ActorId, inuse: bool) {
        if slot < 0 || slot >= self.records.len() as i32 {
            panic!("Q3 entity {slot} outside 0..1023");
        }
        self.records[slot as usize] = Some(Q3EntityRecord { actor, inuse });
    }

    /// `Q3EntityRecords.get`.
    pub fn get(&self, slot: i32) -> Option<&Q3EntityRecord> {
        if slot < 0 || slot >= self.records.len() as i32 {
            return None;
        }
        self.records[slot as usize].as_ref()
    }

    /// `Q3EntityRecords.nativeByActor`, returning the source slot.
    pub fn native_by_actor(&self, actor: &ActorId) -> Option<(i32, &Q3EntityRecord)> {
        self.records.iter().enumerate().find_map(|(slot, record)| {
            record.as_ref().and_then(|record| {
                if same_actor(&record.actor, actor) {
                    Some((slot as i32, record))
                } else {
                    None
                }
            })
        })
    }
}

/// Player entity plus the body ground and admitted client used by the
/// source boundary.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3PlayerEntity {
    pub entity: GameEntity,
    pub body_ground: Option<ActorId>,
    pub client: Option<GameClient>,
}

impl Q3PlayerEntity {
    pub fn new(entity: GameEntity, body_ground: Option<ActorId>, client: Option<GameClient>) -> Self {
        Q3PlayerEntity {
            entity,
            body_ground,
            client,
        }
    }

    fn player_state(&self) -> Result<&PlayerStateRecord, String> {
        self.client
            .as_ref()
            .map(|client| &client.ps)
            .ok_or_else(|| "Q3 player state requires an admitted client".to_string())
    }

    fn player_state_mut(&mut self) -> Result<&mut PlayerStateRecord, String> {
        self.client
            .as_mut()
            .map(|client| &mut client.ps)
            .ok_or_else(|| "Q3 player state requires an admitted client".to_string())
    }

    fn client(&self) -> Result<&GameClient, String> {
        self.client
            .as_ref()
            .ok_or_else(|| "Q3 player state requires an admitted client".to_string())
    }
}

fn trace_source_number(hit: &TraceHit, records: &Q3EntityRecords) -> i32 {
    match hit {
        TraceHit::World { .. } => ENTITYNUM_WORLD,
        TraceHit::None => ENTITYNUM_NONE,
        TraceHit::Actor { actor } => records
            .native_by_actor(actor)
            .map(|(slot, _)| slot)
            .unwrap_or(ENTITYNUM_NONE),
    }
}

fn item_tag(product: &str, index: i32) -> Result<i32, String> {
    if index < 0 {
        return Err(format!("Item index out of range: {index}"));
    }
    item_list(product)
        .get(index as usize)
        .map(|item| item.tag)
        .ok_or_else(|| format!("Item index out of range: {index}"))
}

/// `readQ3MovementState`: read immediately before selected Q3 PMove, after
/// game-side triggers, teleport, and client policy.
pub fn read_q3_movement_state(
    entity: &Q3PlayerEntity,
    records: &Q3EntityRecords,
) -> Result<Q3MovementState, String> {
    let ps = entity.player_state()?;
    let jump_pad = if ps.jumppad_ent == 0 {
        None
    } else {
        records
            .get(ps.jumppad_ent)
            .filter(|record| record.inuse)
            .map(|record| record.actor.clone())
    };
    let world = records.get(ENTITYNUM_WORLD);
    let ground = match &entity.body_ground {
        None => TraceHit::None,
        Some(ground) if world.map(|world| world.inuse).unwrap_or(false) && world.map(|world| same_actor(&world.actor, ground)).unwrap_or(false) => {
            TraceHit::World { model: 0 }
        }
        Some(ground) => TraceHit::Actor {
            actor: ground.clone(),
        },
    };
    Ok(Q3MovementState {
        command_time_milliseconds: ps.command_time,
        movement_type: ps.pm_type,
        bob_cycle: ps.bob_cycle,
        movement_flags: ps.pm_flags,
        movement_time_milliseconds: ps.pm_time,
        origin: ps.origin,
        velocity: ps.velocity,
        gravity: ps.gravity as f32,
        speed: ps.speed,
        delta_angle_words: [ps.delta_angles.x as i32, ps.delta_angles.y as i32, ps.delta_angles.z as i32],
        movement_direction: ps.movement_dir,
        grapple_point: ps.grapple_point,
        flags: ps.e_flags,
        view_angles: ps.viewangles,
        view_height: ps.viewheight as f32,
        ground,
        predictable_event_sequence: ps.event_sequence as u32,
        jump_pad,
        movement_frame: ps.pmove_framecount,
        jump_pad_frame: ps.jumppad_frame,
    })
}

/// `writeQ3MovementState`: PMove's scalar results return to the source
/// record; body vectors already belong to the shared body table.
pub fn write_q3_movement_state(
    entity: &mut Q3PlayerEntity,
    state: &Q3MovementState,
    records: &Q3EntityRecords,
) -> Result<(), String> {
    let ps = entity.player_state_mut()?;
    ps.command_time = state.command_time_milliseconds;
    ps.pm_type = state.movement_type;
    ps.bob_cycle = state.bob_cycle;
    ps.pm_flags = state.movement_flags;
    ps.pm_time = state.movement_time_milliseconds;
    ps.gravity = state.gravity as i32;
    ps.speed = state.speed;
    ps.delta_angles.x = state.delta_angle_words[0] as f32;
    ps.delta_angles.y = state.delta_angle_words[1] as f32;
    ps.delta_angles.z = state.delta_angle_words[2] as f32;
    ps.ground_entity_num = trace_source_number(&state.ground, records);
    ps.movement_dir = state.movement_direction;
    ps.grapple_point = state.grapple_point;
    ps.e_flags = state.flags;
    ps.viewangles = state.view_angles;
    ps.viewheight = state.view_height as i32;
    ps.pmove_framecount = state.movement_frame;
    ps.jumppad_frame = state.jump_pad_frame;
    ps.jumppad_ent = state
        .jump_pad
        .as_ref()
        .and_then(|actor| records.native_by_actor(actor))
        .map(|(slot, _)| slot)
        .unwrap_or(0);
    Ok(())
}

/// `writeQ3CharacterAnimation`.
pub fn write_q3_character_animation(
    entity: &mut Q3PlayerEntity,
    animation: &ActorAnimationState,
) -> Result<(), String> {
    let AnimationState::Q3 {
        legs,
        torso,
        legs_timer_milliseconds,
        torso_timer_milliseconds,
    } = animation.state
    else {
        return Ok(());
    };
    let ps = entity.player_state_mut()?;
    ps.legs_anim = legs;
    ps.torso_anim = torso;
    ps.legs_timer = legs_timer_milliseconds;
    ps.torso_timer = torso_timer_milliseconds;
    Ok(())
}

/// `readQ3MovementEnvironment`.
pub fn read_q3_movement_environment(
    entity: &Q3PlayerEntity,
    base: MovementEnvironment,
) -> Result<MovementEnvironment, String> {
    let ps = entity.player_state()?;
    Ok(MovementEnvironment {
        client_outputs: base.client_outputs,
        speed_multiplier: base.speed_multiplier,
        pose: base.pose,
        health: ps.health(),
        flight: ps.powerups.get(Powerup::Flight as usize) != 0,
        haste: ps.powerups.get(Powerup::Haste as usize) != 0,
        invulnerable: base.invulnerable
            || (ps.product == "missionpack"
                && ps.powerups.get(Powerup::Invulnerability as usize) != 0),
        gravity_multiplier: base.gravity_multiplier,
    })
}

/// `readQ3ArsenalRuntime`: item pickups and holdable use change these fields
/// between weapon commands.
pub fn read_q3_arsenal_runtime(
    entity: &Q3PlayerEntity,
    previous: Q3ArsenalRuntimeState,
) -> Result<Q3ArsenalRuntimeState, String> {
    let client = entity.client()?;
    let ps = &client.ps;
    let schema = stat_schema(&ps.product);
    let holdable_item = ps.stats.get(schema.holdable_item);
    let persistent_powerup_tag = if ps.product == "missionpack" {
        let persistent = schema
            .persistent_powerup
            .ok_or_else(|| {
                "Q3 persistent powerup schema is missing its missionpack index".to_string()
            })?;
        item_tag(&ps.product, ps.stats.get(persistent))?
    } else {
        0
    };
    Ok(Q3ArsenalRuntimeState {
        missionpack: ps.product == "missionpack",
        max_health: ps.stats.get(schema.max_health),
        spectator: ps.pm_type == MoveType::PMSpectator as i32
            || client.sess.session_team == Team::Spectator as i32,
        persistent_powerup_tag,
        holdable_item,
        holdable_tag: item_tag(&ps.product, holdable_item)?,
        respawned: (ps.pm_flags & MF_RESPAWNED) != 0,
        use_item_held: (ps.pm_flags & MF_USE_ITEM_HELD) != 0,
        event_sequence: ps.event_sequence as i64,
        fractional_milliseconds: previous.fractional_milliseconds,
        external_slot: previous.external_slot,
        requested_weapon: previous.requested_weapon,
    })
}

/// `writeQ3ArsenalRuntime`.
pub fn write_q3_arsenal_runtime(
    entity: &mut Q3PlayerEntity,
    runtime: &Q3ArsenalRuntimeState,
) -> Result<(), String> {
    let ps = entity.player_state_mut()?;
    let schema = stat_schema(&ps.product);
    ps.stats.set(schema.holdable_item, runtime.holdable_item);
    ps.pm_flags = (ps.pm_flags & !(MF_RESPAWNED | MF_USE_ITEM_HELD))
        | if runtime.respawned { MF_RESPAWNED } else { 0 }
        | if runtime.use_item_held {
            MF_USE_ITEM_HELD
        } else {
            0
        };
    Ok(())
}

#[cfg(test)]
mod q3_player_state_tests {
    use super::*;
    use quake_contracts::identity::create_identity_owner;
    use quake_contracts::math::Vec3;

    fn runtime() -> Q3ArsenalRuntimeState {
        Q3ArsenalRuntimeState {
            missionpack: false,
            max_health: 100,
            spectator: false,
            persistent_powerup_tag: 0,
            holdable_item: 0,
            holdable_tag: 0,
            respawned: false,
            use_item_held: false,
            event_sequence: 100,
            fractional_milliseconds: 19.5,
            external_slot: ExternalSlot::Idle,
            requested_weapon: None,
        }
    }

    fn entity() -> Q3PlayerEntity {
        let mut client = GameClient::new("missionpack");
        client.ps.command_time = 16000;
        client.ps.pm_type = MoveType::PMNormal as i32;
        client.ps.bob_cycle = 17;
        client.ps.pm_flags = MF_RESPAWNED | MF_USE_ITEM_HELD | 3;
        client.ps.pm_time = -32;
        client.ps.origin = Vec3 { x: 1.0, y: 2.0, z: 3.0 };
        client.ps.velocity = Vec3 { x: 4.0, y: 5.0, z: 6.0 };
        client.ps.gravity = 800;
        client.ps.speed = 320;
        client.ps.delta_angles = Vec3 { x: 7.0, y: 8.0, z: 9.0 };
        client.ps.movement_dir = 12;
        client.ps.grapple_point = Vec3 { x: 10.0, y: 11.0, z: 12.0 };
        client.ps.e_flags = 13;
        client.ps.viewangles = Vec3 { x: 14.0, y: 15.0, z: 16.0 };
        client.ps.viewheight = 26;
        client.ps.event_sequence = 19;
        client.ps.jumppad_ent = 42;
        client.ps.pmove_framecount = 23;
        client.ps.jumppad_frame = 24;
        client.ps.stats.set(stat_schema("missionpack").max_health, 123);
        client.ps
            .stats
            .set(stat_schema("missionpack").holdable_item, 26);
        client
            .ps
            .stats
            .set(stat_schema("missionpack").persistent_powerup.unwrap(), 43);
        client.ps.powerups.set(Powerup::Flight as usize, 1);
        client.ps.powerups.set(Powerup::Haste as usize, 2);
        client
            .ps
            .powerups
            .set(Powerup::Invulnerability as usize, 3);
        client.sess.session_team = Team::Red as i32;
        Q3PlayerEntity::new(GameEntity::new(1), None, Some(client))
    }

    #[test]
    fn movement_round_trip_covers_source_numbers() {
        let owner = create_identity_owner("q3-player-state");
        let ground_actor = owner.actor(5, 0);
        let pad_actor = owner.actor(42, 0);
        let world_actor = owner.actor(1022, 0);
        let mut records = Q3EntityRecords::new();
        records.set(5, ground_actor.clone(), true);
        records.set(42, pad_actor.clone(), true);
        records.set(ENTITYNUM_WORLD, world_actor.clone(), true);
        let mut source = entity();
        source.body_ground = Some(ground_actor.clone());
        let state = read_q3_movement_state(&source, &records).unwrap();
        assert_eq!(state.command_time_milliseconds, 16000);
        assert_eq!(state.movement_type, MoveType::PMNormal as i32);
        assert_eq!(state.bob_cycle, 17);
        assert_eq!(state.movement_flags, MF_RESPAWNED | MF_USE_ITEM_HELD | 3);
        assert_eq!(state.movement_time_milliseconds, -32);
        assert_eq!(state.origin, Vec3 { x: 1.0, y: 2.0, z: 3.0 });
        assert_eq!(state.velocity, Vec3 { x: 4.0, y: 5.0, z: 6.0 });
        assert_eq!(state.gravity, 800.0);
        assert_eq!(state.speed, 320);
        assert_eq!(state.delta_angle_words, [7, 8, 9]);
        assert_eq!(state.movement_direction, 12);
        assert_eq!(state.grapple_point, Vec3 { x: 10.0, y: 11.0, z: 12.0 });
        assert_eq!(state.flags, 13);
        assert_eq!(state.view_angles, Vec3 { x: 14.0, y: 15.0, z: 16.0 });
        assert_eq!(state.view_height, 26.0);
        assert_eq!(state.ground, TraceHit::Actor { actor: ground_actor.clone() });
        assert_eq!(state.jump_pad, Some(pad_actor.clone()));
        assert_eq!(state.predictable_event_sequence, 19);
        assert_eq!(state.movement_frame, 23);
        assert_eq!(state.jump_pad_frame, 24);

        let mut output = entity();
        let mut written = state.clone();
        written.ground = TraceHit::World { model: 9 };
        write_q3_movement_state(&mut output, &written, &records).unwrap();
        let ps = output.player_state().unwrap();
        assert_eq!(ps.command_time, 16000);
        assert_eq!(ps.gravity, 800);
        assert_eq!(ps.delta_angles, Vec3 { x: 7.0, y: 8.0, z: 9.0 });
        assert_eq!(ps.ground_entity_num, ENTITYNUM_WORLD);
        assert_eq!(ps.jumppad_ent, 42);

        source.body_ground = Some(world_actor);
        let world_ground = read_q3_movement_state(&source, &records).unwrap().ground;
        assert_eq!(world_ground, TraceHit::World { model: 0 });

        written.ground = TraceHit::Actor { actor: ground_actor };
        write_q3_movement_state(&mut output, &written, &records).unwrap();
        assert_eq!(output.player_state().unwrap().ground_entity_num, 5);

        written.ground = TraceHit::None;
        write_q3_movement_state(&mut output, &written, &records).unwrap();
        assert_eq!(output.player_state().unwrap().ground_entity_num, ENTITYNUM_NONE);
    }

    #[test]
    fn environment_animation_and_arsenal_converters() {
        let mut source = entity();
        let environment = read_q3_movement_environment(
            &source,
            MovementEnvironment {
                client_outputs: None,
                speed_multiplier: Some(1.25),
                pose: None,
                health: 1,
                flight: false,
                haste: false,
                invulnerable: false,
                gravity_multiplier: 1.0,
            },
        )
        .unwrap();
        assert_eq!(environment.health, 0);
        assert!(environment.flight);
        assert!(environment.haste);
        assert!(environment.invulnerable);
        assert_eq!(environment.speed_multiplier, Some(1.25));

        let animation = ActorAnimationState {
            provider: "q3".to_string(),
            state: AnimationState::Q3 {
                legs: 14,
                torso: 7,
                legs_timer_milliseconds: 200,
                torso_timer_milliseconds: 300,
            },
        };
        write_q3_character_animation(&mut source, &animation).unwrap();
        let ps = source.player_state().unwrap();
        assert_eq!(ps.legs_anim, 14);
        assert_eq!(ps.torso_anim, 7);
        assert_eq!(ps.legs_timer, 200);
        assert_eq!(ps.torso_timer, 300);

        let read = read_q3_arsenal_runtime(&source, runtime()).unwrap();
        assert!(read.missionpack);
        assert_eq!(read.max_health, 123);
        assert!(!read.spectator);
        assert_ne!(read.persistent_powerup_tag, 0);
        assert_eq!(read.holdable_item, 26);
        assert_ne!(read.holdable_tag, 0);
        assert!(read.respawned);
        assert!(read.use_item_held);
        assert_eq!(read.event_sequence, 19);
        assert_eq!(read.fractional_milliseconds, 19.5);

        let mut runtime = runtime();
        runtime.holdable_item = 3;
        runtime.respawned = false;
        runtime.use_item_held = false;
        write_q3_arsenal_runtime(&mut source, &runtime).unwrap();
        let ps = source.player_state().unwrap();
        assert_eq!(
            ps.stats.get(stat_schema("missionpack").holdable_item),
            3
        );
        assert_eq!(ps.pm_flags, 3);
    }

    #[test]
    fn spectator_and_unadmitted_client_edges() {
        let mut source = entity();
        source.client.as_mut().unwrap().sess.session_team = Team::Spectator as i32;
        let read = read_q3_arsenal_runtime(&source, runtime()).unwrap();
        assert!(read.spectator);

        let unadmitted = Q3PlayerEntity::new(GameEntity::new(10), None, None);
        let error = read_q3_movement_state(&unadmitted, &Q3EntityRecords::new()).unwrap_err();
        assert_eq!(error, "Q3 player state requires an admitted client");
    }
}
