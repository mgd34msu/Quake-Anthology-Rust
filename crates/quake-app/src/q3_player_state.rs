// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 player-state conversion boundary.
//! Port of `src/app/bootstrap/simulation/q3/player-state.ts`:
//! movement, animation, equipment, and arsenal adapters between the
//! source player record and the movement contract.

use quake_content::game_state::{GameClient, GameEntity};
use quake_content::q3_arsenal::Q3ArsenalRuntimeState;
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
    pub fn new(
        entity: GameEntity,
        body_ground: Option<ActorId>,
        client: Option<GameClient>,
    ) -> Self {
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
        Some(ground)
            if world.map(|world| world.inuse).unwrap_or(false)
                && world
                    .map(|world| same_actor(&world.actor, ground))
                    .unwrap_or(false) =>
        {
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
        delta_angle_words: [
            ps.delta_angles.x as i32,
            ps.delta_angles.y as i32,
            ps.delta_angles.z as i32,
        ],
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
        let persistent = schema.persistent_powerup.ok_or_else(|| {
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

/// `PlayerSlotBinding` (`player-state.ts`): checked-access binding for
/// fixed source arrays, including unused protocol slots. `PlayerStateSlots`
/// itself lives in `quake_content`; this trait is the missing binding seam.
pub trait PlayerSlotBinding {
    /// `read(index)`. Bounds are enforced by `PlayerStateSlots`, so
    /// implementations may index their backing directly.
    fn read(&self, index: usize) -> i32;
    /// `write(index, value)`, called with `value | 0` truncation.
    fn write(&mut self, index: usize, value: i32);
}

/// `PredictableEventDebug` module (`player-state.ts`):
/// `module: "game" | "cgame"`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PredictableEventDebugModule {
    /// `module === "game"` (print label `" game"`).
    Game,
    /// `module === "cgame"` (print label `"Cgame"`).
    Cgame,
}

impl PredictableEventDebugModule {
    /// Exact TS `module` string.
    pub fn as_str(self) -> &'static str {
        match self {
            PredictableEventDebugModule::Game => "game",
            PredictableEventDebugModule::Cgame => "cgame",
        }
    }

    /// `addEvent` print label (`" game"` / `"Cgame"`).
    pub fn label(self) -> &'static str {
        match self {
            PredictableEventDebugModule::Game => " game",
            PredictableEventDebugModule::Cgame => "Cgame",
        }
    }
}

/// `PredictableEventDebug` (`player-state.ts`): `kind: "source-debug"`,
/// `module: "game" | "cgame"`, `showEvents()`, and `print()`.
/// The `addEvent` gate (`nativeAtof(showEvents().slice(0, 255)) !== 0`)
/// and line format (`event_debug_line`) stay with their owners.
pub trait PredictableEventDebug {
    /// `kind: "source-debug"`.
    fn kind(&self) -> &'static str {
        "source-debug"
    }
    /// `module: "game" | "cgame"`.
    fn module(&self) -> PredictableEventDebugModule;
    /// `showEvents()`.
    fn show_events(&self) -> String;
    /// `print(message)`.
    fn print(&mut self, message: &str);
}

/// `UserCommand` (`player-state.ts`): source `usercmd_t` carrying
/// `serverTime`, `angles`, `buttons`, `weapon`, `forwardmove`,
/// `rightmove`, and `upmove`. Re-exported from `quake_content` so the
/// boundary stays single-sourced with the source-like record.
pub use quake_content::game_state::UserCommand;

/// `PlayerStateSlots` (`player-state.ts`): fixed source array with
/// checked access, including unused protocol slots. Re-exported from
/// `quake_content`; the `PlayerSlotBinding` seam above carries the
/// authority-backed delegation.
pub use quake_content::PlayerStateSlots;

/// `PredictableEvent` (`player-state.ts`): one `addEvent` frame
/// (`sequence`, `event`, `parameter`). Re-exported from `quake_content`.
pub use quake_content::PredictableEvent;

/// `PlayerStateFields` (`player-state.ts`):
/// `Omit<PlayerStateRecord, "copy" | "copyFrom" | "health" | "addEvent" | "setEventDebug">`.
/// In Rust the field bag is `PlayerStateRecord` itself; the TS generics
/// `M`/`W`/`S` collapse to `i32` words, and Rust methods are inherent
/// impls, so the alias is exact.
pub type PlayerStateFields = PlayerStateRecord;
