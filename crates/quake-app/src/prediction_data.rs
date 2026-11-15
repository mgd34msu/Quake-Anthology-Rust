// SPDX-License-Identifier: GPL-2.0-or-later
//! Movement prediction data.
//! Port of `src/app/bootstrap/simulation/prediction/types.ts`:
//! snapshot, command, options, and result shapes, plus the
//! copy helpers from `runtime.ts`/`step.ts`. The prediction
//! stepping itself stays host-bound on the movement crate.

use quake_content::q3_arsenal::Q3ArsenalRuntimeState;
use quake_contracts::gameplay::ArsenalIntent;
use quake_contracts::identity::{OwnedActor, SeatId};
use quake_contracts::math::{Bounds, Vec3};
use quake_contracts::movement::{
    ActorAnimationState, ArsenalState, MovementEnvironment, MovementProfile, MovementState,
    OrderedMovementEffect,
};
use quake_contracts::protocol::UserCommand;
use quake_contracts::scene_trace::TraceHit;
use quake_persistence::recipe::ExecutableRecipe;

/// Prediction status.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PredictionStatus {
    Predicted,
    Unchanged,
    Disabled,
    HistoryExhausted,
}

impl PredictionStatus {
    pub fn name(self) -> &'static str {
        match self {
            PredictionStatus::Predicted => "predicted",
            PredictionStatus::Unchanged => "unchanged",
            PredictionStatus::Disabled => "disabled",
            PredictionStatus::HistoryExhausted => "history-exhausted",
        }
    }
}

/// Ground/water contact captured with the snapshot.
#[derive(Clone, Debug, PartialEq)]
pub struct SnapshotContact {
    pub ground: TraceHit,
    pub water_level: i32,
    pub water_type: i32,
}

/// `MovementPredictionSnapshot` in `src/app/bootstrap/simulation/prediction/types.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct MovementPredictionSnapshot {
    pub sequence: i64,
    pub command_time_milliseconds: i64,
    pub state: MovementState,
    pub arsenal: ArsenalState,
    pub animation: ActorAnimationState,
    pub environment: MovementEnvironment,
    pub bounds: Bounds,
    pub view_angles: Vec3,
    pub view_height: f64,
    pub view_offset: Vec3,
    pub contact: Option<SnapshotContact>,
    pub q3_arsenal: Option<Q3ArsenalRuntimeState>,
}

/// `PredictionCommand` in `src/app/bootstrap/simulation/prediction/types.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct PredictionCommand {
    pub angle_space: Option<AngleSpace>,
    pub sequence: i64,
    pub time_milliseconds: i64,
    pub command: UserCommand,
    pub arsenal: Option<ArsenalIntent>,
}

/// Angle space of a prediction command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AngleSpace {
    Absolute,
    SourceRelative,
}

impl AngleSpace {
    pub fn name(self) -> &'static str {
        match self {
            AngleSpace::Absolute => "absolute",
            AngleSpace::SourceRelative => "source-relative",
        }
    }
}

/// `MovementPredictionOptions` (data fields; the shared scene
/// queries and `is_brush` predicate are host stepping inputs and
/// are not stored here).
#[derive(Clone, Debug, PartialEq)]
pub struct MovementPredictionOptions {
    pub movement_only: bool,
    pub actor: OwnedActor,
    pub seat: SeatId,
    pub recipe: ExecutableRecipe,
    pub profile: MovementProfile,
    pub standing_bounds: Bounds,
    pub standing_view_height: f64,
}

/// `MovementPredictionResult`.
#[derive(Clone, Debug, PartialEq)]
pub struct MovementPredictionResult {
    pub status: PredictionStatus,
    pub player: MovementPredictionSnapshot,
    pub effects: Vec<OrderedMovementEffect>,
}

/// `copyMovementState` in `src/app/bootstrap/simulation/prediction/step.ts`:
/// every nested vector/array is copied, which `Clone` does throughout.
pub fn copy_movement_state(state: &MovementState) -> MovementState {
    state.clone()
}

/// `copyPredictionSnapshot`: the snapshot owns every value, so a
/// clone is the deep copy the source spreads produce.
pub fn copy_prediction_snapshot(snapshot: &MovementPredictionSnapshot) -> MovementPredictionSnapshot {
    snapshot.clone()
}

/// `copyPredictionCommand` in `src/app/bootstrap/simulation/prediction/runtime.ts`:
/// angle arrays are copied with the command, which `Clone` does.
pub fn copy_prediction_command(command: &UserCommand) -> UserCommand {
    command.clone()
}

/// `relativeMovementCommand` in `src/app/bootstrap/simulation/q3-commands.ts`:
/// an absolute input has its state deltas subtracted by kind, becoming
/// source-relative; anything else is returned unchanged.
pub fn relative_movement_command(input: &PredictionCommand, state: &MovementState) -> PredictionCommand {
    if input.angle_space != Some(AngleSpace::Absolute) {
        return input.clone();
    }
    let mut out = input.clone();
    match (&input.command, state) {
        (UserCommand::Q3(command), MovementState::Q3(movement)) => {
            let mut command = command.clone();
            command.angle_words = [
                command.angle_words[0] - movement.delta_angle_words[0],
                command.angle_words[1] - movement.delta_angle_words[1],
                command.angle_words[2] - movement.delta_angle_words[2],
            ];
            out.command = UserCommand::Q3(command);
        }
        (UserCommand::Q2Classic(command), MovementState::Q2Classic(movement)) => {
            let mut command = command.clone();
            command.angle_shorts = [
                command.angle_shorts[0] - movement.delta_angle_shorts[0],
                command.angle_shorts[1] - movement.delta_angle_shorts[1],
                command.angle_shorts[2] - movement.delta_angle_shorts[2],
            ];
            out.command = UserCommand::Q2Classic(command);
        }
        (UserCommand::Q2Rerelease(command), MovementState::Q2Rerelease(movement)) => {
            let mut command = command.clone();
            command.angles = Vec3 {
                x: command.angles.x - movement.delta_angles.x,
                y: command.angles.y - movement.delta_angles.y,
                z: command.angles.z - movement.delta_angles.z,
            };
            out.command = UserCommand::Q2Rerelease(command);
        }
        _ => return input.clone(),
    }
    out.angle_space = Some(AngleSpace::SourceRelative);
    out
}

/// Movement stepping seam: one prediction step over the copied player
/// state, returning the stepped snapshot and its effects. The real
/// host dispatches through the movement providers.
pub type MovementStepper = dyn Fn(&MovementPredictionSnapshot, &PredictionCommand, bool) -> (MovementPredictionSnapshot, Vec<OrderedMovementEffect>);

/// `SelectedMovementPrediction` in
/// `src/app/bootstrap/simulation/prediction/runtime.ts`: the bounded
/// command history and replay gating; stepping is the host seam above.
pub struct SelectedMovementPrediction {
    options: MovementPredictionOptions,
    snapshot: MovementPredictionSnapshot,
    commands: quake_foundation::BoundedQueue<PredictionCommand>,
    discarded_sequence: i64,
}

impl SelectedMovementPrediction {
    pub fn new(options: MovementPredictionOptions, initial: MovementPredictionSnapshot) -> Result<Self, String> {
        if options.actor.id().token() != options.seat.token() {
            return Err("Prediction actor and seat belong to different sessions".to_string());
        }
        if initial.state.kind() != options.profile.kind() {
            return Err("Prediction snapshot does not match selected movement".to_string());
        }
        Ok(Self {
            snapshot: copy_prediction_snapshot(&initial),
            commands: quake_foundation::BoundedQueue::new(64),
            discarded_sequence: -1,
            options,
        })
    }

    pub fn set_profile(&mut self, profile: MovementProfile) {
        self.options.profile = profile;
    }

    pub fn receive(&mut self, snapshot: MovementPredictionSnapshot) -> Result<(), String> {
        if snapshot.state.kind() != self.options.profile.kind() {
            return Err("Prediction snapshot changed movement family".to_string());
        }
        self.snapshot = copy_prediction_snapshot(&snapshot);
        while self.commands.peek_oldest().map_or(false, |entry| entry.sequence <= snapshot.sequence) {
            let _ = self.commands.shift();
        }
        Ok(())
    }

    pub fn submit(&mut self, entry: PredictionCommand) -> Result<(), String> {
        // The TS rejects non-integer sequences and non-finite clocks;
        // the Rust fields are i64 and always satisfy both.
        if entry.command.kind() != self.options.profile.kind() {
            return Err("Prediction command does not match selected movement".to_string());
        }
        let previous = self.commands.peek_newest().map(|entry| entry.sequence);
        if entry.sequence <= self.snapshot.sequence || previous.map_or(false, |seq| entry.sequence <= seq) {
            return Ok(());
        }
        if self.commands.len() >= 64 {
            if let Some(dropped) = self.commands.peek_oldest() {
                self.discarded_sequence = dropped.sequence;
            }
        }
        self.commands.push(PredictionCommand {
            command: copy_prediction_command(&entry.command),
            ..entry
        });
        Ok(())
    }

    pub fn replay(
        &mut self,
        stepper: &MovementStepper,
        observe: &mut dyn FnMut(MovementPredictionSnapshot),
    ) -> MovementPredictionResult {
        let mut player = copy_prediction_snapshot(&self.snapshot);
        let mut effects = Vec::new();
        let disabled = match &player.state {
            MovementState::Q2Classic(movement) => movement.flags & 64 != 0,
            MovementState::Q2Rerelease(movement) => movement.flags & 64 != 0,
            _ => false,
        };
        if disabled {
            let latest = self.commands.peek_newest().cloned();
            if let Some(latest) = latest {
                let relative = relative_movement_command(&latest, &player.state);
                match (&player.state, &relative.command) {
                    (MovementState::Q2Classic(state), UserCommand::Q2Classic(command)) => {
                        let short_angle = |word: i32| ((((word << 16) >> 16) as f64) * 360.0 / 65536.0) as f32;
                        player.view_angles = Vec3 {
                            x: short_angle(command.angle_shorts[0]) + short_angle(state.delta_angle_shorts[0]),
                            y: short_angle(command.angle_shorts[1]) + short_angle(state.delta_angle_shorts[1]),
                            z: short_angle(command.angle_shorts[2]) + short_angle(state.delta_angle_shorts[2]),
                        };
                    }
                    (MovementState::Q2Rerelease(state), UserCommand::Q2Rerelease(command)) => {
                        player.view_angles = Vec3 {
                            x: command.angles.x + state.delta_angles.x,
                            y: command.angles.y + state.delta_angles.y,
                            z: command.angles.z + state.delta_angles.z,
                        };
                    }
                    _ => {}
                }
            }
            return MovementPredictionResult { status: PredictionStatus::Disabled, player, effects };
        }
        let newest = self.commands.peek_newest().map(|entry| entry.sequence).unwrap_or(player.sequence);
        if self.discarded_sequence > player.sequence || newest - player.sequence >= 63 {
            return MovementPredictionResult { status: PredictionStatus::HistoryExhausted, player, effects };
        }
        let count = self.commands.len();
        let mut first = true;
        for index in 0..count {
            let Some(entry) = self.commands.at(index).cloned() else {
                break;
            };
            let (next, mut step_effects) = stepper(&player, &entry, first);
            player = next;
            effects.append(&mut step_effects);
            first = false;
            observe(copy_prediction_snapshot(&player));
        }
        MovementPredictionResult {
            status: if first { PredictionStatus::Unchanged } else { PredictionStatus::Predicted },
            player,
            effects,
        }
    }
}

use quake_contracts::protocol::{Q2MovementState, Q2RereleaseMovementState, Q2RereleasePlayerState};

/// Classic Q2 player view for prediction snapshots: the fields
/// `q2PredictionSnapshot` reads (`playerState_t` is decoded elsewhere).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2ClassicPredictionPlayer {
    pub movement: Q2MovementState,
    pub view_angles: Vec3,
    pub view_offset: Vec3,
    pub stats: Vec<i16>,
}

/// `Q2PlayerState | Q2RereleasePlayerState` input to `q2PredictionSnapshot`.
#[derive(Clone, Debug, PartialEq)]
pub enum Q2PredictionPlayer {
    Classic(Q2ClassicPredictionPlayer),
    Rerelease(Q2RereleasePlayerState),
}

impl Q2PredictionPlayer {
    fn movement(&self) -> MovementState {
        match self {
            Q2PredictionPlayer::Classic(player) => MovementState::Q2Classic(player.movement.clone()),
            Q2PredictionPlayer::Rerelease(player) => MovementState::Q2Rerelease(player.movement.clone()),
        }
    }
}

/// `q2PredictionSnapshot` in
/// `src/app/bootstrap/simulation/prediction/source-state.ts`: rerelease
/// float movement never passes through the classic eighth-unit
/// representation. Health reads `stats[1]`, zero when absent.
pub fn q2_prediction_snapshot(
    base: &MovementPredictionSnapshot,
    player: &Q2PredictionPlayer,
    sequence: i64,
    command_time_milliseconds: i64,
) -> MovementPredictionSnapshot {
    let mut out = copy_prediction_snapshot(base);
    out.sequence = sequence;
    out.command_time_milliseconds = command_time_milliseconds;
    out.state = player.movement();
    match player {
        Q2PredictionPlayer::Classic(classic) => {
            out.view_angles = classic.view_angles;
            out.view_offset = classic.view_offset;
            out.view_height = classic.view_offset.z as f64;
            out.environment.health = classic.stats.get(1).copied().unwrap_or(0) as i32;
        }
        Q2PredictionPlayer::Rerelease(rerelease) => {
            out.view_angles = rerelease.view_angles;
            out.view_offset = rerelease.view_offset;
            out.view_height = rerelease.movement.view_height;
            out.environment.health = rerelease.stats.get(1).copied().unwrap_or(0) as i32;
        }
    }
    out
}

use quake_contracts::identity::ActorId;

/// `PredictionSourceEntities`: entity-number lookups for source
/// ground/.jump-pad hits.
pub struct PredictionSourceEntities<'a> {
    pub actor_at: &'a dyn Fn(i32) -> Option<ActorId>,
    pub number_of: &'a dyn Fn(&ActorId) -> Option<i32>,
}

/// `predictionSourceHit`: 1022 is world, 1023 is none, anything
/// else maps to its actor or none.
pub fn prediction_source_hit(number: i32, entities: &PredictionSourceEntities) -> TraceHit {
    if number == 1022 {
        return TraceHit::World { model: 0 };
    }
    if number == 1023 {
        return TraceHit::None;
    }
    match (entities.actor_at)(number) {
        Some(actor) => TraceHit::Actor { actor },
        None => TraceHit::None,
    }
}

/// `predictionSourceNumber`: the inverse mapping, defaulting to
/// the none sentinel.
pub fn prediction_source_number(hit: &TraceHit, entities: &PredictionSourceEntities) -> i32 {
    match hit {
        TraceHit::World { .. } => 1022,
        TraceHit::None => 1023,
        TraceHit::Actor { actor } => (entities.number_of)(actor).unwrap_or(1023),
    }
}

fn source_item_tag(product: &str, index: i32) -> Result<i32, String> {
    if index < 0 {
        return Err(format!("Item index out of range: {index}"));
    }
    quake_content::item_list(product)
        .get(index as usize)
        .map(|item| item.tag)
        .ok_or_else(|| format!("Item index out of range: {index}"))
}

/// `readPredictionSourceState`: project the source player record into a
/// private prediction snapshot.
pub fn read_prediction_source_state(
    base: &MovementPredictionSnapshot,
    ps: &quake_content::PlayerStateRecord,
    entities: &PredictionSourceEntities,
) -> Result<MovementPredictionSnapshot, String> {
    use quake_contracts::movement::{AnimationState, Q3MovementState};
    let mut out = copy_prediction_snapshot(base);
    let schema = quake_content::stat_schema(&ps.product);
    let missionpack = ps.product == "missionpack";
    let q3_state = Q3MovementState {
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
        ground: prediction_source_hit(ps.ground_entity_num, entities),
        predictable_event_sequence: ps.event_sequence as u32,
        jump_pad: if ps.jumppad_ent == 0 {
            None
        } else {
            (entities.actor_at)(ps.jumppad_ent)
        },
        movement_frame: ps.pmove_framecount,
        jump_pad_frame: ps.jumppad_frame,
    };
    let arsenal = if !matches!(out.arsenal.state, quake_contracts::movement::WeaponState::Q3 { .. }) {
        out.arsenal.clone()
    } else {
        let mut ammo = Vec::new();
        for (weapon, item, ammo_item) in quake_content::q3_arsenal::WEAPON_ITEMS {
            if !missionpack && weapon >= quake_content::q3_arsenal::WP_NAILGUN {
                continue;
            }
            ammo.push(quake_contracts::gameplay::InventoryEntry {
                item: item.to_string(),
                count: if (ps.stats.get(schema.weapons) & (1 << weapon)) != 0 { 1 } else { 0 },
                capacity: 1,
                count_policy: None,
            });
            if let Some(ammo_item) = ammo_item {
                ammo.push(quake_contracts::gameplay::InventoryEntry {
                    item: ammo_item.to_string(),
                    count: ps.ammo.get(weapon as usize),
                    capacity: 200,
                    count_policy: None,
                });
            }
        }
        quake_contracts::movement::ArsenalState {
            provider: out.arsenal.provider.clone(),
            active_weapon: quake_content::q3_arsenal::weapon_item(ps.weapon).map(|(item, _)| item.to_string()),
            state: quake_contracts::movement::WeaponState::Q3 {
                source_weapon: ps.weapon,
                state: ps.weapon_state,
                time_milliseconds: ps.weapon_time,
            },
            ammo,
        }
    };
    let state = match &out.state {
        MovementState::Q3(_) => MovementState::Q3(q3_state),
        MovementState::Q2Classic(classic) => {
            let mut classic = classic.clone();
            classic.origin_eighths = [
                (ps.origin.x as f64 * 8.0).trunc() as i32,
                (ps.origin.y as f64 * 8.0).trunc() as i32,
                (ps.origin.z as f64 * 8.0).trunc() as i32,
            ];
            classic.velocity_eighths = [
                (ps.velocity.x as f64 * 8.0).trunc() as i32,
                (ps.velocity.y as f64 * 8.0).trunc() as i32,
                (ps.velocity.z as f64 * 8.0).trunc() as i32,
            ];
            MovementState::Q2Classic(classic)
        }
        MovementState::Q1Quakeworld(qw) => {
            let mut qw = qw.clone();
            qw.origin = ps.origin;
            qw.velocity = ps.velocity;
            MovementState::Q1Quakeworld(qw)
        }
        MovementState::Q2Rerelease(rerelease) => {
            let mut rerelease = rerelease.clone();
            rerelease.origin = ps.origin;
            rerelease.velocity = ps.velocity;
            MovementState::Q2Rerelease(rerelease)
        }
        MovementState::Q1Netquake(q1) => {
            let mut q1 = q1.clone();
            q1.origin = ps.origin;
            q1.velocity = ps.velocity;
            MovementState::Q1Netquake(q1)
        }
    };
    let holdable_item = ps.stats.get(schema.holdable_item);
    out.command_time_milliseconds = ps.command_time as i64;
    out.state = state;
    out.arsenal = arsenal.clone();
    if matches!(out.animation.state, AnimationState::Q3 { .. }) {
        out.animation.state = AnimationState::Q3 {
            legs: ps.legs_anim,
            torso: ps.torso_anim,
            legs_timer_milliseconds: ps.legs_timer,
            torso_timer_milliseconds: ps.torso_timer,
        };
    }
    out.view_angles = ps.viewangles;
    out.view_height = ps.viewheight as f64;
    out.environment.health = ps.health();
    out.environment.flight = ps.powerups.get(quake_movement::constants::Powerup::Flight as usize) != 0;
    out.environment.haste = ps.powerups.get(quake_movement::constants::Powerup::Haste as usize) != 0;
    out.environment.invulnerable = missionpack
        && ps
            .powerups
            .get(quake_movement::constants::Powerup::Invulnerability as usize)
            != 0;
    if matches!(out.state, MovementState::Q3(_)) {
        out.environment.gravity_multiplier = 1.0;
    }
    out.q3_arsenal = if matches!(arsenal.state, quake_contracts::movement::WeaponState::Q3 { .. }) {
        Some(Q3ArsenalRuntimeState {
            missionpack,
            max_health: ps.stats.get(schema.max_health),
            spectator: ps.pm_type == quake_movement::constants::MoveType::PMNoclip as i32,
            persistent_powerup_tag: if missionpack {
                source_item_tag(&ps.product, ps.stats.get(schema.persistent_powerup.unwrap()))?
            } else {
                0
            },
            holdable_item,
            holdable_tag: source_item_tag(&ps.product, holdable_item)?,
            respawned: (ps.pm_flags & quake_movement::q3_timers::MF_RESPAWNED) != 0,
            use_item_held: (ps.pm_flags & quake_movement::q3_timers::MF_USE_ITEM_HELD) != 0,
            event_sequence: ps.event_sequence as i64,
            fractional_milliseconds: out.q3_arsenal.as_ref().map_or(0.0, |runtime| runtime.fractional_milliseconds),
            external_slot: out.q3_arsenal.as_ref().map_or(quake_content::q3_arsenal::ExternalSlot::Active, |runtime| runtime.external_slot),
            requested_weapon: out.q3_arsenal.as_ref().and_then(|runtime| runtime.requested_weapon),
        })
    } else {
        None
    };
    Ok(out)
}

/// `writePredictionSourceState`: project a prediction snapshot back into
/// the source player record.
pub fn write_prediction_source_state(
    ps: &mut quake_content::PlayerStateRecord,
    output: &MovementPredictionSnapshot,
    entities: &PredictionSourceEntities,
) {
    let state = &output.state;
    ps.command_time = output.command_time_milliseconds as i32;
    ps.origin = match state {
        MovementState::Q2Classic(classic) => Vec3 {
            x: classic.origin_eighths[0] as f32 / 8.0,
            y: classic.origin_eighths[1] as f32 / 8.0,
            z: classic.origin_eighths[2] as f32 / 8.0,
        },
        MovementState::Q1Netquake(q1) => q1.origin,
        MovementState::Q1Quakeworld(qw) => qw.origin,
        MovementState::Q2Rerelease(rerelease) => rerelease.origin,
        MovementState::Q3(q3) => q3.origin,
    };
    ps.velocity = match state {
        MovementState::Q2Classic(classic) => Vec3 {
            x: classic.velocity_eighths[0] as f32 / 8.0,
            y: classic.velocity_eighths[1] as f32 / 8.0,
            z: classic.velocity_eighths[2] as f32 / 8.0,
        },
        MovementState::Q1Netquake(q1) => q1.velocity,
        MovementState::Q1Quakeworld(qw) => qw.velocity,
        MovementState::Q2Rerelease(rerelease) => rerelease.velocity,
        MovementState::Q3(q3) => q3.velocity,
    };
    ps.viewangles = output.view_angles;
    ps.viewheight = output.view_height as i32;
    if let Some(contact) = &output.contact {
        ps.ground_entity_num = prediction_source_number(&contact.ground, entities);
    }
    if let MovementState::Q3(q3) = state {
        ps.command_time = q3.command_time_milliseconds;
        ps.pm_type = q3.movement_type;
        ps.pm_flags = q3.movement_flags;
        ps.pm_time = q3.movement_time_milliseconds;
        ps.bob_cycle = q3.bob_cycle;
        ps.delta_angles = Vec3 {
            x: q3.delta_angle_words[0] as f32,
            y: q3.delta_angle_words[1] as f32,
            z: q3.delta_angle_words[2] as f32,
        };
        ps.ground_entity_num = prediction_source_number(&q3.ground, entities);
        ps.movement_dir = q3.movement_direction;
        ps.e_flags = q3.flags;
        ps.pmove_framecount = q3.movement_frame;
        ps.jumppad_frame = q3.jump_pad_frame;
        ps.jumppad_ent = q3
            .jump_pad
            .as_ref()
            .and_then(|actor| (entities.number_of)(actor))
            .unwrap_or(0);
    }
    if let quake_contracts::movement::WeaponState::Q3 {
        source_weapon,
        state: weapon_state,
        time_milliseconds,
    } = &output.arsenal.state
    {
        ps.weapon = *source_weapon;
        ps.weapon_state = *weapon_state;
        ps.weapon_time = *time_milliseconds;
        let mut owned = 0;
        for (weapon, item, ammo_item) in quake_content::q3_arsenal::WEAPON_ITEMS {
            let count = |name: &str| {
                output
                    .arsenal
                    .ammo
                    .iter()
                    .find(|entry| entry.item == name)
                    .map(|entry| entry.count)
                    .unwrap_or(0)
            };
            if count(item) > 0 {
                owned |= 1 << weapon;
            }
            if let Some(ammo_item) = ammo_item {
                ps.ammo.set(weapon as usize, count(ammo_item));
            }
        }
        let schema = quake_content::stat_schema(&ps.product);
        ps.stats.set(schema.weapons, owned);
        if let Some(runtime) = &output.q3_arsenal {
            ps.stats.set(schema.holdable_item, runtime.holdable_item);
            ps.pm_flags = (ps.pm_flags & !(quake_movement::q3_timers::MF_RESPAWNED | quake_movement::q3_timers::MF_USE_ITEM_HELD))
                | if runtime.respawned { quake_movement::q3_timers::MF_RESPAWNED } else { 0 }
                | if runtime.use_item_held { quake_movement::q3_timers::MF_USE_ITEM_HELD } else { 0 };
        }
    }
    if let quake_contracts::movement::AnimationState::Q3 {
        legs,
        torso,
        legs_timer_milliseconds,
        torso_timer_milliseconds,
    } = output.animation.state
    {
        ps.legs_anim = legs;
        ps.torso_anim = torso;
        ps.legs_timer = legs_timer_milliseconds;
        ps.torso_timer = torso_timer_milliseconds;
    }
}

/// `presentationSourceCommand` in
/// `src/app/bootstrap/simulation/prediction/presentation.ts`: foreign
/// commands are retained separately; this representation feeds the
/// source cgame clock.
pub fn presentation_source_command(
    input: &quake_contracts::session::ActorCommand,
    milliseconds: f64,
    weapon: i32,
) -> quake_content::game_state::UserCommand {
    let command = &input.command;
    if let UserCommand::Q3(q3) = command {
        return quake_content::game_state::UserCommand {
            server_time: (q3.server_time_milliseconds.trunc()) as i32,
            angles: Vec3 { x: q3.angle_words[0] as f32, y: q3.angle_words[1] as f32, z: q3.angle_words[2] as f32 },
            buttons: match &input.arsenal {
                None => q3.buttons as i32,
                Some(intent) => ((q3.buttons as i32) & !4) | if intent.use_holdable { 4 } else { 0 },
            },
            weapon: match &input.arsenal {
                None => q3.weapon as i32,
                Some(_) => weapon,
            },
            forwardmove: q3.forward_move as i32,
            rightmove: q3.right_move as i32,
            upmove: q3.up_move as i32,
        };
    }
    let angles = match command {
        UserCommand::Q2Classic(q2) => Vec3 { x: q2.angle_shorts[0] as f32, y: q2.angle_shorts[1] as f32, z: q2.angle_shorts[2] as f32 },
        UserCommand::Q1Netquake(q1) => {
            let trunc = |value: f32| ((value * 65536.0 / 360.0).trunc() as i32 & 65535) as f32;
            Vec3 { x: trunc(q1.view_angles.x), y: trunc(q1.view_angles.y), z: trunc(q1.view_angles.z) }
        }
        UserCommand::Q1Quakeworld(qw) => {
            let trunc = |value: f32| ((value * 65536.0 / 360.0).trunc() as i32 & 65535) as f32;
            Vec3 { x: trunc(qw.angles.x), y: trunc(qw.angles.y), z: trunc(qw.angles.z) }
        }
        UserCommand::Q2Rerelease(rerelease) => {
            let trunc = |value: f32| ((value * 65536.0 / 360.0).trunc() as i32 & 65535) as f32;
            Vec3 { x: trunc(rerelease.angles.x), y: trunc(rerelease.angles.y), z: trunc(rerelease.angles.z) }
        }
        UserCommand::Q3(_) => unreachable!(),
    };
    let (forward, side, up, buttons) = match command {
        UserCommand::Q1Netquake(q1) => (q1.forward_move, q1.side_move, q1.up_move, q1.buttons),
        UserCommand::Q1Quakeworld(qw) => (qw.forward_move, qw.side_move, qw.up_move, qw.buttons),
        UserCommand::Q2Classic(q2) => (q2.forward_move, q2.side_move, q2.up_move, q2.buttons),
        UserCommand::Q2Rerelease(rerelease) => (rerelease.forward_move, rerelease.side_move, 0.0, rerelease.buttons),
        UserCommand::Q3(q3) => (q3.forward_move, q3.right_move, q3.up_move, q3.buttons),
    };
    let speed = if matches!(command, UserCommand::Q1Netquake(_) | UserCommand::Q1Quakeworld(_)) { 320.0 } else { 200.0 };
    let axis = |value: f64| (value * 127.0 / speed).clamp(-127.0, 127.0).trunc() as i32;
    let upmove = match command {
        UserCommand::Q2Rerelease(_) => {
            if buttons as i32 & 8 != 0 {
                127
            } else if buttons as i32 & 16 != 0 {
                -127
            } else {
                0
            }
        }
        UserCommand::Q1Netquake(_) | UserCommand::Q1Quakeworld(_) => {
            if buttons as i32 & 2 != 0 { 127 } else { axis(up) }
        }
        _ => axis(up),
    };
    quake_content::game_state::UserCommand {
        server_time: milliseconds.trunc() as i32,
        angles,
        buttons: (buttons as i32 & 1) | if input.arsenal.as_ref().map_or(false, |intent| intent.use_holdable) { 4 } else { 0 },
        weapon,
        forwardmove: axis(forward),
        rightmove: axis(side),
        upmove,
    }
}

use quake_contracts::time::{FrameContext, FramePhase, SourceTime};

/// Stepped movement output for one prediction command.
#[derive(Clone, Debug, PartialEq)]
pub struct PredictionStepOutput {
    pub player: MovementPredictionSnapshot,
    pub result: quake_contracts::movement::MovementOutcome<MovementState>,
}

/// `predictMovementCommand` for the Q1 families (see step.ts).
/// Command pre-processing, duration/frame derivation, the driver
/// dispatch, and snapshot assembly. The Q2/Q3 providers are
/// identical in shape but land with their drivers; unsupported
/// combinations error. Arsenal stepping for Q1 shapes is a no-op
/// echo, matching native Q1/Q2 client prediction.
pub fn predict_movement_command(
    options: &MovementPredictionOptions,
    snapshot: &MovementPredictionSnapshot,
    entry: &PredictionCommand,
    scene: &'static dyn quake_contracts::scene_trace::SceneQueries,
    is_brush: Option<&dyn Fn(&TraceHit) -> bool>,
) -> Result<PredictionStepOutput, String> {
    let mut command = entry.command.clone();
    if entry.angle_space == Some(AngleSpace::Absolute) {
        let relative = relative_movement_command(entry, &snapshot.state);
        command = relative.command;
    }
    if !options.movement_only {
        if let Some(intent) = entry.arsenal.clone() {
            if intent.provider == snapshot.arsenal.provider {
                // Q1/Q2 intents are stepped authoritatively upstream.
            } else if matches!(snapshot.arsenal.state, quake_contracts::movement::WeaponState::Q3 { .. }) {
                return Err("Prediction has no selected arsenal owner for this intent".to_string());
            } else {
                return Err("Arsenal command belongs to a different provider".to_string());
            }
        }
    }
    let mut environment = snapshot.environment.clone();
    if matches!(snapshot.state, MovementState::Q3(_)) {
        environment.gravity_multiplier = 1.0;
    }
    let profile = &options.profile;
    let source_seconds = matches!(profile, MovementProfile::Q1Netquake(_) | MovementProfile::Q1Quakeworld(_));
    let duration = match &command {
        UserCommand::Q1Netquake(_) | UserCommand::Q3(_) => (entry.time_milliseconds - snapshot.command_time_milliseconds).max(0),
        UserCommand::Q1Quakeworld(inner) => inner.milliseconds as i64,
        UserCommand::Q2Classic(inner) => inner.milliseconds as i64,
        UserCommand::Q2Rerelease(inner) => inner.milliseconds as i64,
    };
    let frame = FrameContext {
        frame: entry.sequence as u64,
        phase: FramePhase::ClientCommand,
        time: if source_seconds {
            SourceTime::Seconds(entry.time_milliseconds as f64 / 1000.0)
        } else {
            SourceTime::Milliseconds(entry.time_milliseconds as f64)
        },
        elapsed: if source_seconds {
            SourceTime::Seconds(duration as f64 / 1000.0)
        } else {
            SourceTime::Milliseconds(duration as f64)
        },
    };
    let services = PredictionServices { scene, is_brush: None };
    let base_fields = quake_contracts::movement::MovementInputFields {
        actor: options.actor.clone(),
        command_sequence: entry.sequence as u32,
        frame: frame.clone(),
        shape: quake_contracts::scene_trace::TraceShape::Box { bounds: options.standing_bounds },
        current_bounds: Some(snapshot.bounds),
        environment,
        arsenal: snapshot.arsenal.clone(),
        animation: snapshot.animation.clone(),
        prediction: true,
    };
    let result = match (profile, &snapshot.state, &command) {
        (MovementProfile::Q1Netquake(netquake_profile), MovementState::Q1Netquake(netquake_state), UserCommand::Q1Netquake(q1_command)) => {
            let context = quake_movement::context::MovementContext::new(
                &services,
                options.actor.clone(),
                base_fields.environment.clone(),
                base_fields.shape.clone(),
                base_fields.current_bounds,
                netquake_state.move_type,
                quake_movement::context::MovementOptions { is_bsp: is_brush, ..Default::default() },
            );
            let input = quake_contracts::movement::Q1MovementInput {
                fields: base_fields.clone(),
                command: q1_command.clone(),
                state: netquake_state.clone(),
                profile: netquake_profile.clone(),
            };
            let mut step = quake_movement::netquake::NetQuakeStep::new(context, &input, source_seconds_as_f32(&frame))?;
            step.prepare(&input)?;
            match step.physics_step(&input, q1_command, &mut || {})? {
                quake_contracts::movement::MovementOutcome::Active { fields, state } => {
                    quake_contracts::movement::MovementOutcome::Active {
                        fields,
                        state: MovementState::Q1Netquake(state),
                    }
                }
                quake_contracts::movement::MovementOutcome::ActorRemoved { actor, command_sequence, effects } => {
                    quake_contracts::movement::MovementOutcome::ActorRemoved { actor, command_sequence, effects }
                }
            }
        }
        (MovementProfile::Q1Quakeworld(quakeworld_profile), MovementState::Q1Quakeworld(quakeworld_state), UserCommand::Q1Quakeworld(qw_command)) => {
            let context = quake_movement::context::MovementContext::new(
                &services,
                options.actor.clone(),
                base_fields.environment.clone(),
                base_fields.shape.clone(),
                base_fields.current_bounds,
                quakeworld_state.spectator,
                quake_movement::context::MovementOptions { is_bsp: None, ..Default::default() },
            );
            let input = quake_contracts::movement::QwMovementInput {
                fields: base_fields.clone(),
                command: qw_command.clone(),
                state: quakeworld_state.clone(),
                profile: quakeworld_profile.clone(),
            };
            let mut step = quake_movement::quakeworld::QuakeWorldStep::new(context, &input)?;
            match step.run(&input, options.standing_view_height as f32)? {
                quake_contracts::movement::MovementOutcome::Active { fields, state } => {
                    quake_contracts::movement::MovementOutcome::Active {
                        fields,
                        state: MovementState::Q1Quakeworld(state),
                    }
                }
                quake_contracts::movement::MovementOutcome::ActorRemoved { actor, command_sequence, effects } => {
                    quake_contracts::movement::MovementOutcome::ActorRemoved { actor, command_sequence, effects }
                }
            }
        }
        (MovementProfile::Q2Classic(q2_profile), MovementState::Q2Classic(q2_state), UserCommand::Q2Classic(q2_command)) => {
            let (state, viewangles, viewheight, ground, water_level, water_type) = q2_classic_state(scene, q2_profile, q2_state, q2_command, &base_fields.environment, &options.standing_bounds, duration);
            quake_contracts::movement::MovementOutcome::Active {
                fields: quake_contracts::movement::MovementResultFields {
                    actor: options.actor.id().clone(),
                    command_sequence: entry.sequence as u32,
                    arsenal: snapshot.arsenal.clone(),
                    animation: snapshot.animation.clone(),
                    bounds: options.standing_bounds,
                    view_angles: Vec3 { x: viewangles[0] as f32, y: viewangles[1] as f32, z: viewangles[2] as f32 },
                    view_height: viewheight as f32,
                    ground,
                    water_level,
                    water_type,
                    horizontal_speed: 0.0,
                    contacts: Vec::new(),
                    effects: Vec::new(),
                },
                state: MovementState::Q2Classic(state),
            }
        }
        (MovementProfile::Q2Rerelease(q2_profile), MovementState::Q2Rerelease(q2_state), UserCommand::Q2Rerelease(q2_command)) => {
            let (state, viewangles, viewheight, ground, water_level, water_type) = q2_rerelease_state(scene, q2_profile, q2_state, q2_command, &base_fields.environment, &options.standing_bounds, duration);
            quake_contracts::movement::MovementOutcome::Active {
                fields: quake_contracts::movement::MovementResultFields {
                    actor: options.actor.id().clone(),
                    command_sequence: entry.sequence as u32,
                    arsenal: snapshot.arsenal.clone(),
                    animation: snapshot.animation.clone(),
                    bounds: options.standing_bounds,
                    view_angles: Vec3 { x: viewangles[0] as f32, y: viewangles[1] as f32, z: viewangles[2] as f32 },
                    view_height: viewheight as f32,
                    ground,
                    water_level,
                    water_type,
                    horizontal_speed: 0.0,
                    contacts: Vec::new(),
                    effects: Vec::new(),
                },
                state: MovementState::Q2Rerelease(state),
            }
        }
        (MovementProfile::Q3(q3_profile), MovementState::Q3(q3_state), UserCommand::Q3(q3_command)) => {
            let services = q3_prediction_services(scene);
            let input = quake_contracts::movement::Q3MovementInput {
                fields: base_fields.clone(),
                command: q3_command.clone(),
                state: q3_state.clone(),
                profile: q3_profile.clone(),
            };
            let standing_bounds = options.standing_bounds;
            let standing_view_height = options.standing_view_height as i32;
            quake_movement::q3_provider::q3_movement_move(
                &input,
                services,
                move |_| quake_movement::q3_types::Q3Postures {
                    standing_view_height,
                    crouched: quake_movement::q3_types::Posture {
                        bounds: Bounds {
                            min: Vec3 { x: -16.0, y: -16.0, z: -24.0 },
                            max: Vec3 { x: 16.0, y: 16.0, z: 8.0 },
                        },
                        view_height: 24,
                    },
                    dead: quake_movement::q3_types::Posture {
                        bounds: Bounds {
                            min: Vec3 { x: -16.0, y: -16.0, z: -24.0 },
                            max: Vec3 { x: 16.0, y: 16.0, z: 8.0 },
                        },
                        view_height: 18,
                    },
                    invulnerability_expanded: Bounds {
                        min: Vec3 { x: -42.0, y: -42.0, z: -42.0 },
                        max: Vec3 { x: 42.0, y: 42.0, z: 42.0 },
                    },
                },
                move || {
                    let animation = snapshot.animation.clone();
                    let arsenal = snapshot.arsenal.clone();
                    let animation2 = animation.clone();
                    let animation3 = animation.clone();
                    quake_movement::q3_provider::Q3MovementHooks {
                        firing: Box::new(|_| false),
                        animation: Box::new(move |_, _| quake_contracts::movement::AnimationStepResult {
                            animation: animation.clone(),
                            effects: Vec::new(),
                        }),
                        weapon: Box::new(move |_| quake_movement::q3_provider::Q3WeaponPhaseResult {
                            continuation: None,
                            arsenal: arsenal.clone(),
                            animation: animation2.clone(),
                            movement_flags: 0,
                            effects: Vec::new(),
                        }),
                        torso: Box::new(move |_| quake_contracts::movement::AnimationStepResult {
                            animation: animation3.clone(),
                            effects: Vec::new(),
                        }),
                    }
                }
            ).map(|result| match result {
                quake_contracts::movement::MovementOutcome::Active { fields, state } => quake_contracts::movement::MovementOutcome::Active {
                    fields,
                    state: MovementState::Q3(state),
                },
                quake_contracts::movement::MovementOutcome::ActorRemoved { actor, command_sequence, effects } => quake_contracts::movement::MovementOutcome::ActorRemoved { actor, command_sequence, effects },
            })?
        }
        _ => return Err(format!("Prediction command and state do not match selected {}", profile.kind())),
    };
    let mut player = copy_prediction_snapshot(snapshot);
    match &result {
        quake_contracts::movement::MovementOutcome::Active { fields, state } => {
            player.environment = environment_for_snapshot(&snapshot, &options);
            player.sequence = entry.sequence;
            player.command_time_milliseconds = entry.time_milliseconds;
            player.state = clone_state_state(state);
            player.arsenal = fields.arsenal.clone();
            player.animation = fields.animation.clone();
            player.bounds = fields.bounds;
            player.view_angles = fields.view_angles;
            player.view_height = fields.view_height as f64;
            player.contact = Some(SnapshotContact {
                ground: fields.ground.clone(),
                water_level: fields.water_level,
                water_type: fields.water_type,
            });
        }
        quake_contracts::movement::MovementOutcome::ActorRemoved { .. } => {
            return Err("Private movement prediction cannot remove an authoritative actor".to_string());
        }
    }
    if options.movement_only {
        player.arsenal = snapshot.arsenal.clone();
        player.animation = snapshot.animation.clone();
    }
    Ok(PredictionStepOutput { player, result })
}

fn clone_state_state(state: &quake_contracts::movement::MovementState) -> MovementState {
    state.clone()
}

/// Binary64/binary32 numeric implementation selected by a profile.
fn q3_prediction_services(scene: &'static dyn quake_contracts::scene_trace::SceneQueries) -> &'static dyn quake_contracts::movement::MovementServices {
    Box::leak(Box::new(Q3PredictionServices(scene)))
}

struct Q3PredictionServices(&'static dyn quake_contracts::scene_trace::SceneQueries);

impl quake_contracts::movement::MovementServices for Q3PredictionServices {
    fn input_application(&self) -> Option<&quake_contracts::movement::MovementInputApplication> {
        None
    }

    fn scene(&self) -> &dyn quake_contracts::scene_trace::SceneQueries {
        self.0
    }

    fn numeric(&self) -> &dyn quake_contracts::numeric::NumericOperations {
        static NUMERIC: quake_contracts::numeric::Binary32Numeric = quake_contracts::numeric::Binary32Numeric;
        &NUMERIC
    }

    fn touch(&self, _contact: &quake_contracts::movement::MovementTouchContact, state: &MovementState) -> quake_contracts::movement::MovementContinuation {
        quake_contracts::movement::MovementContinuation::Continue { state: state.clone() }
    }

    fn weapon_step(&self, input: &quake_contracts::movement::WeaponStepInput, _state: &MovementState) -> quake_contracts::movement::WeaponStepResult {
        quake_contracts::movement::WeaponStepResult {
            continuation: None,
            arsenal: input.arsenal.clone(),
            animation: input.animation.clone(),
            effects: Vec::new(),
        }
    }

    fn animation_step(&self, input: &quake_contracts::movement::AnimationStepInput) -> quake_contracts::movement::AnimationStepResult {
        quake_contracts::movement::AnimationStepResult { animation: input.animation.clone(), effects: Vec::new() }
    }
}

fn numeric_for_profile(profile: &quake_contracts::numeric::NumericProfile) -> &'static dyn quake_contracts::numeric::NumericOperations {
    match profile.arithmetic {
        quake_contracts::numeric::ArithmeticProfile::Binary32 => {
            static BINARY32: quake_contracts::numeric::Binary32Numeric = quake_contracts::numeric::Binary32Numeric;
            &BINARY32
        }
        _ => {
            static BINARY64: quake_contracts::numeric::Binary64Numeric = quake_contracts::numeric::Binary64Numeric;
            &BINARY64
        }
    }
}

fn trace_plane(plane: &quake_contracts::math::Plane) -> quake_movement::q2_types::CplaneT {
    quake_movement::q2_types::CplaneT {
        normal: [plane.normal.x as f64, plane.normal.y as f64, plane.normal.z as f64],
        dist: plane.distance as f64,
        kind: 0,
        signbits: 0,
    }
}

fn surface_info(surface: &quake_contracts::scene_trace::Q2SurfaceInfo) -> quake_movement::q2_types::CsurfaceT {
    quake_movement::q2_types::CsurfaceT {
        name: surface.name.clone(),
        flags: surface.flags,
        value: surface.value,
        material: surface.material.clone(),
    }
}

fn trace_result_to_trace_t(
    result: quake_contracts::scene_trace::TraceResult,
) -> quake_movement::q2_types::TraceT {
    use quake_contracts::scene_trace::{TraceContact, TraceResult};
    let fields = result.fields();
    let mut trace = quake_movement::q2_types::TraceT {
        all_solid: fields.all_solid,
        start_solid: fields.start_solid,
        fraction: fields.fraction as f64,
        end_pos: [fields.end.x as f64, fields.end.y as f64, fields.end.z as f64],
        plane: quake_movement::q2_types::plane(),
        surface: None,
        contents: -1,
        ent: match &fields.hit {
            TraceHit::World { .. } | TraceHit::Actor { .. } => Some(fields.hit.clone()),
            TraceHit::None => None,
        },
        plane2: quake_movement::q2_types::plane(),
        surface2: None,
        source: result.clone(),
    };
    match &result {
        TraceResult::Q2 { contents, surface, source_plane, secondary, .. } => {
            trace.contents = *contents;
            trace.surface = surface.as_ref().map(surface_info);
            trace.plane = quake_movement::q2_types::CplaneT {
                normal: [
                    source_plane.plane.normal.x as f64,
                    source_plane.plane.normal.y as f64,
                    source_plane.plane.normal.z as f64,
                ],
                dist: source_plane.plane.distance as f64,
                kind: source_plane.plane_type,
                signbits: source_plane.signbits,
            };
            if let Some((plane2, surface2)) = secondary {
                trace.plane2 = quake_movement::q2_types::CplaneT {
                    normal: [
                        plane2.plane.normal.x as f64,
                        plane2.plane.normal.y as f64,
                        plane2.plane.normal.z as f64,
                    ],
                    dist: plane2.plane.distance as f64,
                    kind: plane2.plane_type,
                    signbits: plane2.signbits,
                };
                trace.surface2 = surface2.as_ref().map(surface_info);
            }
        }
        TraceResult::Q1 { fields, contents, surface_flags, .. } => {
            trace.contents = contents.unwrap_or(-1);
            trace.plane = trace_plane(&match &fields.contact {
                TraceContact::Plane { plane } => plane.clone(),
                TraceContact::None => quake_contracts::math::Plane {
                    normal: Vec3 { x: 0.0, y: 0.0, z: 1.0 },
                    distance: 0.0,
                },
            });
            if let Some(flags) = surface_flags {
                trace.surface = Some(quake_movement::q2_types::CsurfaceT {
                    name: String::new(),
                    flags: *flags,
                    value: 0,
                    material: String::new(),
                });
            }
        }
        TraceResult::Q3 { fields, contents, surface_flags, source_plane } => {
            trace.contents = *contents;
            trace.plane = quake_movement::q2_types::CplaneT {
                normal: [
                    source_plane.plane.normal.x as f64,
                    source_plane.plane.normal.y as f64,
                    source_plane.plane.normal.z as f64,
                ],
                dist: source_plane.plane.distance as f64,
                kind: source_plane.plane_type,
                signbits: source_plane.signbits,
            };
            trace.surface = Some(quake_movement::q2_types::CsurfaceT {
                name: String::new(),
                flags: *surface_flags,
                value: 0,
                material: String::new(),
            });
            let _ = fields;
        }
    }
    trace
}

fn q2_contents_mask() -> i32 {
    quake_movement::q2_masks::MASK_WATER | quake_movement::q2_masks::CONTENTS_SOLID
}

fn q2_point_contents(result: quake_contracts::scene_trace::PointContentsResult) -> i32 {
    match result {
        quake_contracts::scene_trace::PointContentsResult::Q1 { contents } => contents,
        quake_contracts::scene_trace::PointContentsResult::Q2 { stored, .. } => stored,
        quake_contracts::scene_trace::PointContentsResult::Q3 { contents } => contents,
    }
}

fn classic_pm_type(value: i32) -> quake_movement::q2_types::PmTypeT {
    use quake_movement::q2_types::PmTypeT;
    match value {
        1 => PmTypeT::Spectator,
        2 => PmTypeT::Dead,
        3 => PmTypeT::Gib,
        4 => PmTypeT::Freeze,
        _ => PmTypeT::Normal,
    }
}

fn classic_pm_value(value: quake_movement::q2_types::PmTypeT) -> i32 {
    use quake_movement::q2_types::PmTypeT;
    match value {
        PmTypeT::Normal => 0,
        PmTypeT::Spectator => 1,
        PmTypeT::Dead => 2,
        PmTypeT::Gib => 3,
        PmTypeT::Freeze => 4,
    }
}

fn kex_pm_type(value: i32) -> quake_movement::q2_types::KexPmTypeT {
    use quake_movement::q2_types::KexPmTypeT;
    match value {
        1 => KexPmTypeT::Grapple,
        2 => KexPmTypeT::Noclip,
        3 => KexPmTypeT::Spectator,
        4 => KexPmTypeT::Dead,
        5 => KexPmTypeT::Gib,
        6 => KexPmTypeT::Freeze,
        _ => KexPmTypeT::Normal,
    }
}

fn kex_pm_value(value: quake_movement::q2_types::KexPmTypeT) -> i32 {
    use quake_movement::q2_types::KexPmTypeT;
    match value {
        KexPmTypeT::Normal => 0,
        KexPmTypeT::Grapple => 1,
        KexPmTypeT::Noclip => 2,
        KexPmTypeT::Spectator => 3,
        KexPmTypeT::Dead => 4,
        KexPmTypeT::Gib => 5,
        KexPmTypeT::Freeze => 6,
    }
}

fn q2_bounds(bounds: &quake_contracts::math::Bounds) -> ([f64; 3], [f64; 3]) {
    (
        [bounds.min.x as f64, bounds.min.y as f64, bounds.min.z as f64],
        [bounds.max.x as f64, bounds.max.y as f64, bounds.max.z as f64],
    )
}

fn q2_classic_state(scene: &'static dyn quake_contracts::scene_trace::SceneQueries, profile: &quake_contracts::movement::Q2MovementProfile, state: &quake_contracts::protocol::Q2MovementState, command: &quake_contracts::protocol::Q2UserCommand, environment: &quake_contracts::movement::MovementEnvironment, bounds: &quake_contracts::math::Bounds, duration_milliseconds: i64) -> (quake_contracts::protocol::Q2MovementState, [f64; 3], f64, TraceHit, i32, i32) {
    use quake_contracts::protocol::Q2MovementState;
    let numeric = numeric_for_profile(&profile.fields.numeric);
    let math = quake_movement::q2_math::MovementMath::new(numeric, quake_movement::q2_math::Edition::Classic);
    let (mins, maxs) = q2_bounds(bounds);
    let pm = quake_movement::q2_types::ClassicPmove {
        state: quake_movement::q2_types::ClassicPmoveState {
            pm_type: classic_pm_type(state.state_type),
            origin: [state.origin_eighths[0] as f64, state.origin_eighths[1] as f64, state.origin_eighths[2] as f64],
            velocity: [state.velocity_eighths[0] as f64, state.velocity_eighths[1] as f64, state.velocity_eighths[2] as f64],
            pm_flags: state.flags,
            pm_time: state.time_eight_milliseconds,
            gravity: state.gravity,
            delta_angles: [state.delta_angle_shorts[0] as f64, state.delta_angle_shorts[1] as f64, state.delta_angle_shorts[2] as f64],
        },
        cmd: quake_movement::q2_types::ClassicCommand {
            msec: duration_milliseconds as i32,
            angles: [command.angle_shorts[0] as f64, command.angle_shorts[1] as f64, command.angle_shorts[2] as f64],
            forward_move: command.forward_move,
            side_move: command.side_move,
            up_move: command.up_move,
            buttons: command.buttons as i32,
            impulse: command.impulse as i32,
            light_level: 0,
        },
        snapinitial: profile.snap_initial,
        num_touch: 0,
        touch_ents: Vec::new(),
        touch_traces: Vec::new(),
        viewangles: [0.0; 3],
        viewheight: 0.0,
        mins,
        maxs,
        ground_entity: None,
        water_type: 0,
        water_level: 0,
        character_bounds: *bounds,
        body_bounds: None,
        previous_bounds: None,
        trace: Box::new(move |start, mins, maxs, end| {
            let result = scene.trace(&quake_contracts::scene_trace::TraceQuery {
                start: Vec3 { x: start[0] as f32, y: start[1] as f32, z: start[2] as f32 },
                end: Vec3 { x: end[0] as f32, y: end[1] as f32, z: end[2] as f32 },
                shape: quake_contracts::scene_trace::TraceShape::Box { bounds: Bounds { min: Vec3 { x: mins[0] as f32, y: mins[1] as f32, z: mins[2] as f32 }, max: Vec3 { x: maxs[0] as f32, y: maxs[1] as f32, z: maxs[2] as f32 } } },
                target: quake_contracts::scene_trace::QueryTarget::World,
                policy: quake_contracts::scene_trace::TracePolicy::Q2 { contents_mask: q2_contents_mask(), leaf_contents: quake_contracts::scene_trace::LeafContentsKind::Stored },
                pass_actor: None,
            });
            trace_result_to_trace_t(result)
        }),
        pointcontents: Box::new(move |point| {
            let result = scene.point_contents(&quake_contracts::scene_trace::PointContentsQuery {
                point: Vec3 { x: point[0] as f32, y: point[1] as f32, z: point[2] as f32 },
                target: quake_contracts::scene_trace::QueryTarget::World,
                policy: quake_contracts::scene_trace::TracePolicy::Q2 { contents_mask: q2_contents_mask(), leaf_contents: quake_contracts::scene_trace::LeafContentsKind::Stored },
                pass_actor: None,
            });
            q2_point_contents(result)
        }),
    };
    let out = quake_movement::q2_classic::ClassicMove::run(pm, math, profile.air_accelerate as f64, profile.strafejump_hack.unwrap_or(false), environment.flight, environment.speed_multiplier.unwrap_or(1.0) as f64);
    (
        Q2MovementState {
            state_type: classic_pm_value(out.state.pm_type),
            origin_eighths: [out.state.origin[0] as i32, out.state.origin[1] as i32, out.state.origin[2] as i32],
            velocity_eighths: [out.state.velocity[0] as i32, out.state.velocity[1] as i32, out.state.velocity[2] as i32],
            flags: out.state.pm_flags,
            time_eight_milliseconds: out.state.pm_time,
            gravity: out.state.gravity,
            delta_angle_shorts: [out.state.delta_angles[0] as i32, out.state.delta_angles[1] as i32, out.state.delta_angles[2] as i32],
        },
        out.viewangles,
        out.viewheight,
        out.ground_entity.unwrap_or(TraceHit::None),
        out.water_level,
        out.water_type,
    )
}

fn q2_rerelease_state(scene: &'static dyn quake_contracts::scene_trace::SceneQueries, profile: &quake_contracts::movement::Q2RereleaseMovementProfile, state: &quake_contracts::protocol::Q2RereleaseMovementState, command: &quake_contracts::protocol::Q2RereleaseUserCommand, environment: &quake_contracts::movement::MovementEnvironment, bounds: &quake_contracts::math::Bounds, duration_milliseconds: i64) -> (quake_contracts::protocol::Q2RereleaseMovementState, [f64; 3], f64, TraceHit, i32, i32) {
    use quake_contracts::protocol::Q2RereleaseMovementState;
    let numeric = numeric_for_profile(&profile.fields.numeric);
    let math = quake_movement::q2_math::MovementMath::new(numeric, quake_movement::q2_math::Edition::Rerelease);
    let (mins, maxs) = q2_bounds(bounds);
    let pm = quake_movement::q2_types::KexPmoveT {
        state: quake_movement::q2_types::KexPmoveState {
            pm_type: kex_pm_type(state.state_type),
            origin: [state.origin.x as f64, state.origin.y as f64, state.origin.z as f64],
            velocity: [state.velocity.x as f64, state.velocity.y as f64, state.velocity.z as f64],
            pm_flags: state.flags,
            pm_time: state.time_milliseconds,
            gravity: state.gravity,
            delta_angles: [state.delta_angles.x as f64, state.delta_angles.y as f64, state.delta_angles.z as f64],
            viewheight: state.view_height,
        },
        cmd: quake_movement::q2_types::KexPmoveCmd {
            msec: duration_milliseconds as i32,
            angles: [command.angles.x as f64, command.angles.y as f64, command.angles.z as f64],
            forwardmove: command.forward_move,
            sidemove: command.side_move,
            buttons: command.buttons as i32,
            server_frame: command.server_frame as i32,
        },
        snapinitial: state.state_type == 0,
        touch: quake_movement::q2_types::TouchListT::default(),
        viewangles: [0.0; 3],
        mins,
        maxs,
        groundentity: None,
        groundplane: quake_movement::q2_types::plane(),
        watertype: 0,
        waterlevel: 0,
        player: None,
        viewoffset: [0.0; 3],
        screen_blend: [0.0; 4],
        rdflags: 0,
        jump_sound: false,
        step_clip: false,
        impact_delta: 0.0,
        character_bounds: *bounds,
        body_bounds: None,
        previous_bounds: None,
        trace: Box::new(move |start, mins, maxs, end| {
            let result = scene.trace(&quake_contracts::scene_trace::TraceQuery {
                start: Vec3 { x: start[0] as f32, y: start[1] as f32, z: start[2] as f32 },
                end: Vec3 { x: end[0] as f32, y: end[1] as f32, z: end[2] as f32 },
                shape: quake_contracts::scene_trace::TraceShape::Box { bounds: Bounds { min: Vec3 { x: mins[0] as f32, y: mins[1] as f32, z: mins[2] as f32 }, max: Vec3 { x: maxs[0] as f32, y: maxs[1] as f32, z: maxs[2] as f32 } } },
                target: quake_contracts::scene_trace::QueryTarget::World,
                policy: quake_contracts::scene_trace::TracePolicy::Q2 { contents_mask: q2_contents_mask(), leaf_contents: quake_contracts::scene_trace::LeafContentsKind::Stored },
                pass_actor: None,
            });
            trace_result_to_trace_t(result)
        }),
        pointcontents: Box::new(move |point| {
            let result = scene.point_contents(&quake_contracts::scene_trace::PointContentsQuery {
                point: Vec3 { x: point[0] as f32, y: point[1] as f32, z: point[2] as f32 },
                target: quake_contracts::scene_trace::QueryTarget::World,
                policy: quake_contracts::scene_trace::TracePolicy::Q2 { contents_mask: q2_contents_mask(), leaf_contents: quake_contracts::scene_trace::LeafContentsKind::Stored },
                pass_actor: None,
            });
            q2_point_contents(result)
        }),
    };
    let (out, _context) = quake_movement::q2_rerelease_driver::RereleaseMove::run(
        pm,
        math,
        quake_movement::q2_types::PmConfigT { airaccel: profile.air_accelerate as f64, n64_physics: profile.n64_physics },
        quake_movement::q2_rerelease::RereleaseMovementContext::default(),
        environment.flight,
        environment.speed_multiplier.unwrap_or(1.0) as f64,
    );
    (
        Q2RereleaseMovementState {
            state_type: kex_pm_value(out.state.pm_type),
            origin: Vec3 { x: out.state.origin[0] as f32, y: out.state.origin[1] as f32, z: out.state.origin[2] as f32 },
            velocity: Vec3 { x: out.state.velocity[0] as f32, y: out.state.velocity[1] as f32, z: out.state.velocity[2] as f32 },
            flags: out.state.pm_flags,
            time_milliseconds: out.state.pm_time,
            gravity: out.state.gravity,
            delta_angles: Vec3 { x: out.state.delta_angles[0] as f32, y: out.state.delta_angles[1] as f32, z: out.state.delta_angles[2] as f32 },
            view_height: out.state.viewheight,
        },
        out.viewangles,
        out.state.viewheight,
        out.groundentity.unwrap_or(TraceHit::None),
        out.waterlevel,
        out.watertype,
    )
}


fn environment_for_snapshot(
    snapshot: &MovementPredictionSnapshot,
    options: &MovementPredictionOptions,
) -> quake_contracts::movement::MovementEnvironment {
    let _ = options;
    snapshot.environment.clone()
}

fn source_seconds_as_f32(frame: &FrameContext) -> f32 {
    match frame.elapsed {
        SourceTime::Seconds(seconds) => seconds as f32,
        SourceTime::Milliseconds(milliseconds) => (milliseconds / 1000.0) as f32,
    }
}

/// Prediction-services host: the shared scene with the private
/// touch continuation (private prediction only moves the body).
struct PredictionServices<'a> {
    scene: &'a dyn quake_contracts::scene_trace::SceneQueries,
    is_brush: Option<Box<dyn Fn(&TraceHit) -> bool>>,
}

impl<'a> quake_contracts::movement::MovementServices for PredictionServices<'a> {
    fn input_application(&self) -> Option<&quake_contracts::movement::MovementInputApplication> {
        None
    }

    fn scene(&self) -> &dyn quake_contracts::scene_trace::SceneQueries {
        self.scene
    }

    fn numeric(&self) -> &dyn quake_contracts::numeric::NumericOperations {
        panic!("prediction numeric unused")
    }

    fn touch(&self, _contact: &quake_contracts::movement::MovementTouchContact, state: &MovementState) -> quake_contracts::movement::MovementContinuation {
        quake_contracts::movement::MovementContinuation::Continue { state: state.clone() }
    }

    fn weapon_step(&self, input: &quake_contracts::movement::WeaponStepInput, _state: &MovementState) -> quake_contracts::movement::WeaponStepResult {
        quake_contracts::movement::WeaponStepResult {
            continuation: None,
            arsenal: input.arsenal.clone(),
            animation: input.animation.clone(),
            effects: Vec::new(),
        }
    }

    fn animation_step(&self, input: &quake_contracts::movement::AnimationStepInput) -> quake_contracts::movement::AnimationStepResult {
        quake_contracts::movement::AnimationStepResult { animation: input.animation.clone(), effects: Vec::new() }
    }
}

/// `predictMovementSequence` in
/// `src/app/bootstrap/simulation/prediction/sequence.ts`: step the
/// saved state through `commands`, collecting the trajectory and
/// ordered effects. Callers retain the returned state across
/// accepted navigation edges; no actor store is changed.
pub fn predict_movement_sequence(
    options: &MovementPredictionOptions,
    initial: &MovementPredictionSnapshot,
    commands: &[PredictionCommand],
    scene: &'static dyn quake_contracts::scene_trace::SceneQueries,
    is_brush: Option<&dyn Fn(&TraceHit) -> bool>,
) -> Result<SequencePrediction, String> {
    let mut player = copy_prediction_snapshot(initial);
    let mut trajectory = vec![snapshot_origin(&player)];
    let mut effects = Vec::new();
    for command in commands {
        let output = predict_movement_command(options, &player, command, scene, is_brush)?;
        player = output.player;
        if let quake_contracts::movement::MovementOutcome::Active { fields, .. } = &output.result {
            effects.extend(fields.effects.clone());
        }
        trajectory.push(snapshot_origin(&player));
    }
    let seconds = (player.command_time_milliseconds - initial.command_time_milliseconds) as f64 / 1000.0;
    Ok(SequencePrediction { player, effects, trajectory, seconds })
}

/// `predictMovementSequence` output.
#[derive(Clone, Debug, PartialEq)]
pub struct SequencePrediction {
    pub player: MovementPredictionSnapshot,
    pub effects: Vec<OrderedMovementEffect>,
    pub trajectory: Vec<Vec3>,
    pub seconds: f64,
}

fn snapshot_origin(snapshot: &MovementPredictionSnapshot) -> Vec3 {
    match &snapshot.state {
        MovementState::Q2Classic(classic) => Vec3 {
            x: classic.origin_eighths[0] as f32 / 8.0,
            y: classic.origin_eighths[1] as f32 / 8.0,
            z: classic.origin_eighths[2] as f32 / 8.0,
        },
        MovementState::Q1Netquake(netquake) => netquake.origin,
        MovementState::Q1Quakeworld(quakeworld) => quakeworld.origin,
        MovementState::Q2Rerelease(rerelease) => rerelease.origin,
        MovementState::Q3(q3) => q3.origin,
    }
}

/// Trajectory seconds: command-time delta in seconds.
pub fn trajectory_seconds(command_time_ms: i64, initial_ms: i64) -> f64 {
    (command_time_ms - initial_ms) as f64 / 1000.0
}

/// `predictMovementSequence` duration accounting: sum of
/// command milliseconds.
pub fn sequence_duration_milliseconds(commands: &[PredictionCommand]) -> i64 {
    commands.iter().map(|command| command.time_milliseconds).sum()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use quake_contracts::identity::create_identity_owner;
    use quake_contracts::movement::{
        MovementProfileFields, Q1MovementEdition, Q1MovementParameters, Q1MovementProfile,
        Q1MovementState,
    };
    use quake_contracts::numeric::NumericProfile;
    use quake_contracts::time::ClockProfile;
    use quake_persistence::recipe::{
        CampaignSelection, CharacterSelection, EnvironmentSelection, EquipmentSelection, ExecutableRecipe,
        GrappleSelection, HandGrenadeSelection, PresentationSelection, ProviderReference,
        ResolvedMountPlan, ResolvedResourceReference,
    };

    fn snapshot(sequence: i64) -> MovementPredictionSnapshot {
        MovementPredictionSnapshot {
            sequence,
            command_time_milliseconds: sequence * 16,
            state: MovementState::Q1Netquake(Q1MovementState {
                origin: Vec3 { x: 1.0, y: 2.0, z: 3.0 },
                velocity: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
                angles: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
                old_origin: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
                angular_velocity: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
                view_angles: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
                punch_angles: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
                move_type: 0,
                flags: 0,
                ground: TraceHit::None,
                water_level: 0,
                water_type: 0,
                teleport_time_seconds: 0.0,
                water_jump_direction: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
                ideal_pitch: 0.0,
                fix_angle: false,
                health: 100,
            }),
            arsenal: ArsenalState {
                provider: "q1-netquake".to_string(),
                active_weapon: None,
                state: quake_contracts::movement::WeaponState::Q1 { frame: 0, attack_finished_seconds: 0.0, source_weapon: 0 },
                ammo: Vec::new(),
            },
            animation: ActorAnimationState {
                provider: "q1-netquake".to_string(),
                state: quake_contracts::movement::AnimationState::Q1 { frame: 0, next_frame_seconds: 0.0 },
            },
            environment: MovementEnvironment {
                client_outputs: None,
                speed_multiplier: None,
                pose: None,
                health: 100,
                flight: false,
                haste: false,
                invulnerable: false,
                gravity_multiplier: 1.0,
            },
            bounds: Bounds { min: Vec3 { x: -16.0, y: -16.0, z: -24.0 }, max: Vec3 { x: 16.0, y: 16.0, z: 32.0 } },
            view_angles: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            view_height: 22.0,
            view_offset: Vec3 { x: 0.0, y: 0.0, z: 22.0 },
            contact: None,
            q3_arsenal: None,
        }
    }

    fn q3_snapshot(sequence: i64) -> MovementPredictionSnapshot {
        let mut out = snapshot(sequence);
        out.state = MovementState::Q3(quake_contracts::movement::Q3MovementState {
            command_time_milliseconds: 16000,
            movement_type: 0,
            bob_cycle: 0,
            movement_flags: 0,
            movement_time_milliseconds: 0,
            origin: Vec3::default(),
            velocity: Vec3::default(),
            gravity: 800.0,
            speed: 0,
            delta_angle_words: [0; 3],
            movement_direction: 0,
            grapple_point: Vec3::default(),
            flags: 0,
            view_angles: Vec3::default(),
            view_height: 26.0,
            ground: TraceHit::None,
            predictable_event_sequence: 0,
            jump_pad: None,
            movement_frame: 0,
            jump_pad_frame: 0,
        });
        out.arsenal = ArsenalState {
            provider: "q3".to_string(),
            active_weapon: None,
            state: quake_contracts::movement::WeaponState::Q3 {
                source_weapon: 0,
                state: 0,
                time_milliseconds: 0,
            },
            ammo: Vec::new(),
        };
        out.animation = ActorAnimationState {
            provider: "q3".to_string(),
            state: quake_contracts::movement::AnimationState::Q3 {
                legs: 0,
                torso: 0,
                legs_timer_milliseconds: 0,
                torso_timer_milliseconds: 0,
            },
        };
        out.q3_arsenal = Some(Q3ArsenalRuntimeState {
            missionpack: true,
            max_health: 100,
            spectator: false,
            persistent_powerup_tag: 0,
            holdable_item: 0,
            holdable_tag: 0,
            respawned: false,
            use_item_held: false,
            event_sequence: 0,
            fractional_milliseconds: 16.25,
            external_slot: quake_content::q3_arsenal::ExternalSlot::Active,
            requested_weapon: Some(2),
        });
        out
    }

    fn source_player() -> quake_content::PlayerStateRecord {
        let mut ps = quake_content::PlayerState::create("missionpack").record;
        ps.command_time = 16000;
        ps.pm_type = quake_movement::constants::MoveType::PMNoclip as i32;
        ps.bob_cycle = 17;
        ps.pm_flags = quake_movement::q3_timers::MF_RESPAWNED
            | quake_movement::q3_timers::MF_USE_ITEM_HELD
            | 3;
        ps.pm_time = -32;
        ps.origin = Vec3 { x: 10.5, y: 20.25, z: 30.75 };
        ps.velocity = Vec3 { x: 1.0, y: 2.0, z: 3.0 };
        ps.gravity = 800;
        ps.speed = 320;
        ps.delta_angles = Vec3 { x: 7.0, y: 8.0, z: 9.0 };
        ps.ground_entity_num = 42;
        ps.movement_dir = 12;
        ps.grapple_point = Vec3 { x: 10.0, y: 11.0, z: 12.0 };
        ps.e_flags = 13;
        ps.viewangles = Vec3 { x: 14.0, y: 15.0, z: 16.0 };
        ps.viewheight = 26;
        ps.event_sequence = 19;
        ps.jumppad_ent = 42;
        ps.pmove_framecount = 23;
        ps.jumppad_frame = 24;
        ps.weapon = 2;
        ps.weapon_state = 3;
        ps.weapon_time = 16016;
        ps.legs_anim = 14;
        ps.torso_anim = 7;
        ps.legs_timer = 200;
        ps.torso_timer = 300;
        let schema = quake_content::stat_schema("missionpack");
        ps.stats.set(schema.health, 87);
        ps.stats.set(schema.weapons, (1 << 2) | (1 << 3));
        ps.stats.set(schema.max_health, 123);
        ps.stats.set(schema.holdable_item, 26);
        ps.stats
            .set(schema.persistent_powerup.unwrap(), 43);
        ps.ammo.set(2, 50);
        ps.ammo.set(3, 60);
        ps.powerups.set(quake_movement::constants::Powerup::Flight as usize, 1);
        ps.powerups.set(quake_movement::constants::Powerup::Haste as usize, 1);
        ps.powerups
            .set(quake_movement::constants::Powerup::Invulnerability as usize, 1);
        ps
    }

    #[test]
    fn source_state_round_trip() {
        use quake_contracts::movement::WeaponState;
        let owner = create_identity_owner("source-state");
        let actor = owner.actor(42, 0);
        let entities = PredictionSourceEntities {
            actor_at: &|number| if number == 42 { Some(actor.clone()) } else { None },
            number_of: &|id| if id.equals(&actor) { Some(42) } else { None },
        };
        let ps = source_player();
        let out = read_prediction_source_state(&q3_snapshot(9), &ps, &entities).unwrap();
        assert_eq!(out.command_time_milliseconds, 16000);
        let MovementState::Q3(state) = &out.state else { panic!() };
        assert_eq!(state.origin, Vec3 { x: 10.5, y: 20.25, z: 30.75 });
        assert_eq!(state.ground, TraceHit::Actor { actor: actor.clone() });
        assert_eq!(state.jump_pad, Some(actor.clone()));
        assert_eq!(state.predictable_event_sequence, 19);
        assert!(matches!(out.arsenal.state, WeaponState::Q3 { source_weapon: 2, state: 3, time_milliseconds: 16016 }));
        assert_eq!(out.arsenal.active_weapon.as_deref(), Some("q3:weapon/machinegun"));
        let machinegun_ammo = out
            .arsenal
            .ammo
            .iter()
            .find(|entry| entry.item == "q3:ammo/machinegun")
            .unwrap();
        assert_eq!(machinegun_ammo.count, 50);
        let runtime = out.q3_arsenal.as_ref().unwrap();
        assert!(runtime.spectator);
        assert_eq!(runtime.persistent_powerup_tag, 11);
        assert_eq!(runtime.holdable_tag, 1);
        assert!(runtime.respawned);
        assert!(runtime.use_item_held);
        assert_eq!(runtime.fractional_milliseconds, 16.25);
        assert_eq!(runtime.external_slot, quake_content::q3_arsenal::ExternalSlot::Active);
        assert_eq!(runtime.requested_weapon, Some(2));
        assert!(out.environment.flight);
        assert!(out.environment.haste);
        assert!(out.environment.invulnerable);
        assert_eq!(out.environment.health, 87);

        let mut restored = source_player();
        restored.origin = Vec3::default();
        restored.velocity = Vec3::default();
        restored.weapon = 0;
        restored.stats.set(quake_content::stat_schema("missionpack").weapons, 0);
        restored.ammo.set(2, 0);
        write_prediction_source_state(&mut restored, &out, &entities);
        assert_eq!(restored.origin, ps.origin);
        assert_eq!(restored.velocity, ps.velocity);
        assert_eq!(restored.weapon, 2);
        assert_eq!(restored.weapon_state, 3);
        assert_eq!(restored.weapon_time, 16016);
        assert_eq!(
            restored.stats.get(quake_content::stat_schema("missionpack").weapons),
            (1 << 2) | (1 << 3)
        );
        assert_eq!(restored.ammo.get(2), 50);
        assert_eq!(restored.ammo.get(3), 60);
        assert_eq!(
            restored
                .stats
                .get(quake_content::stat_schema("missionpack").holdable_item),
            26
        );
        assert_eq!(restored.legs_anim, 14);
        assert_eq!(restored.torso_anim, 7);
    }

    #[test]
    fn prediction_data() {
        assert_eq!(PredictionStatus::Predicted.name(), "predicted");
        assert_eq!(PredictionStatus::HistoryExhausted.name(), "history-exhausted");
        assert_eq!(AngleSpace::Absolute.name(), "absolute");
        assert_eq!(trajectory_seconds(1500, 1000), 0.5);
        let source = snapshot(7);
        let copy = copy_prediction_snapshot(&source);
        assert_eq!(copy.sequence, 7);
        let MovementState::Q1Netquake(mut state) = copy.state else { panic!() };
        state.origin.x = 99.0;
        let MovementState::Q1Netquake(original) = source.state else { panic!() };
        assert_eq!(original.origin.x, 1.0);
        let via_copy = copy_movement_state(&MovementState::Q1Netquake(original));
        assert_eq!(via_copy.kind(), "q1-netquake");
    }

    fn recipe() -> ExecutableRecipe {
        let reference = |content: &str| ProviderReference { provider: "p".to_string(), content: content.to_string() };
        ExecutableRecipe {
            schema_version: 3,
            id: "r".to_string(),
            preset: "r".to_string(),
            map_geometry_content: "g".to_string(),
            map_geometry: ResolvedResourceReference {
                id: "g".to_string(),
                requested_path: String::new(),
                provenance: quake_contracts::content::ResourceProvenance::Loose {
                    mount: quake_contracts::content::MountIdentity { content: String::new(), id: String::new(), generation: 0 },
                    root_path: String::new(),
                    member_path: String::new(),
                },
                digest: String::new(),
                byte_length: 0,
                resolution: quake_contracts::content::ResourceResolution::DefaultOrder { plan: String::new(), rank: 0 },
            },
            map_entities: reference("q1:classic:id1:1"),
            campaign: CampaignSelection::None,
            movement: reference("q1:classic:id1:2"),
            character: CharacterSelection { definition: reference("d"), appearance: reference("a") },
            weapons: Vec::new(),
            equipment: EquipmentSelection { grapple: GrappleSelection::Disabled, hand_grenades: HandGrenadeSelection::Disabled },
            enemies: quake_persistence::recipe::EnemySelection::MapDefined,
            presentation: PresentationSelection {
                doppler: String::new(),
                environment: EnvironmentSelection::Disabled,
                assets: String::new(),
                hud: reference("h"),
                effects: reference("e"),
                audio: reference("a2"),
            },
            engine_behavior: reference("q1:classic:id1:3"),
            combat: reference("q1:classic:id1:4"),
            inventory: reference("q1:classic:id1:5"),
            match_provider: reference("q1:classic:id1:6"),
            transition: reference("q1:classic:id1:7"),
            execution: Vec::new(),
            mounts: ResolvedMountPlan { id: "m".to_string(), mounts: Vec::new(), default_order: Vec::new(), prefix_orders: Vec::new() },
            resources: Vec::new(),
            timing: Vec::new(),
            ordering: "r".to_string(),
        }
    }

    pub(crate) fn options() -> MovementPredictionOptions {
        let owner = create_identity_owner("test");
        MovementPredictionOptions {
            movement_only: false,
            actor: owner.owned_actor(owner.actor(0, 0), "p".to_string()),
            seat: owner.seat(0),
            recipe: recipe(),
            profile: MovementProfile::Q1Netquake(Q1MovementProfile {
                fields: MovementProfileFields {
                    id: "p".to_string(),
                    clock: ClockProfile::Q1Netquake {
                        minimum_frame_seconds: 0.001,
                        maximum_frame_seconds: 0.1,
                        fixed_frame_seconds: None,
                    },
                    numeric: NumericProfile::q1_donor(),
                },
                edition: Q1MovementEdition::Classic,
                parameters: Q1MovementParameters {
                    gravity: 800.0,
                    stop_speed: 100.0,
                    max_speed: 320.0,
                    spectator_max_speed: 500.0,
                    accelerate: 10.0,
                    air_accelerate: 1.0,
                    water_accelerate: 10.0,
                    friction: 4.0,
                    water_friction: 4.0,
                    entity_gravity: 1.0,
                },
                edge_friction: 2.0,
                no_clip_angle_hack: false,
            }),
            standing_bounds: Bounds { min: Vec3 { x: -16.0, y: -16.0, z: -24.0 }, max: Vec3 { x: 16.0, y: 16.0, z: 32.0 } },
            standing_view_height: 22.0,
        }
    }

    fn entry(sequence: i64) -> PredictionCommand {
        PredictionCommand {
            angle_space: None,
            sequence,
            time_milliseconds: sequence * 16,
            command: UserCommand::Q1Netquake(quake_contracts::protocol::Q1UserCommand {
                acknowledged_server_time_seconds: 0.0,
                view_angles: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
                forward_move: 0.0,
                side_move: 0.0,
                up_move: 0.0,
                buttons: 0.0,
                impulse: 0.0,
            }),
            arsenal: None,
        }
    }

    #[test]
    fn replay_gating() {
        let mut prediction = SelectedMovementPrediction::new(options(), snapshot(10)).unwrap();
        let step = |player: &MovementPredictionSnapshot, _entry: &PredictionCommand, _first: bool| (copy_prediction_snapshot(player), Vec::new());
        // Empty history replays unchanged.
        let result = prediction.replay(&step, &mut |_| {});
        assert_eq!(result.status, PredictionStatus::Unchanged);
        // Stale and duplicate sequences are dropped.
        prediction.submit(entry(5)).unwrap();
        prediction.submit(entry(10)).unwrap();
        prediction.submit(entry(11)).unwrap();
        prediction.submit(entry(11)).unwrap();
        let mut observed = Vec::new();
        let result = prediction.replay(&step, &mut |snapshot| observed.push(snapshot.sequence));
        assert_eq!(result.status, PredictionStatus::Predicted);
        assert_eq!(observed, vec![10]);
        // A fresh authoritative snapshot drains the accepted queue.
        prediction.receive(snapshot(11)).unwrap();
        let result = prediction.replay(&step, &mut |_| {});
        assert_eq!(result.status, PredictionStatus::Unchanged);
    }

    #[test]
    fn q2_snapshot() {
        let classic = Q2ClassicPredictionPlayer {
            movement: quake_contracts::protocol::Q2MovementState {
                state_type: 1,
                origin_eighths: [8, 16, 24],
                velocity_eighths: [0, 0, 0],
                flags: 0,
                time_eight_milliseconds: 0,
                gravity: 800.0,
                delta_angle_shorts: [0, 0, 0],
            },
            view_angles: Vec3 { x: 1.0, y: 2.0, z: 3.0 },
            view_offset: Vec3 { x: 0.0, y: 0.0, z: 22.0 },
            stats: vec![0, 75],
        };
        let out = q2_prediction_snapshot(&snapshot(2), &Q2PredictionPlayer::Classic(classic), 5, 80);
        assert_eq!(out.sequence, 5);
        assert_eq!(out.command_time_milliseconds, 80);
        assert_eq!(out.view_height, 22.0);
        assert_eq!(out.environment.health, 75);
        assert_eq!(out.state.kind(), "q2-classic");
        let rerelease = Q2RereleasePlayerState {
            movement: quake_contracts::protocol::Q2RereleaseMovementState {
                state_type: 1,
                origin: Vec3 { x: 1.0, y: 2.0, z: 3.0 },
                velocity: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
                flags: 0,
                time_milliseconds: 0,
                gravity: 800.0,
                delta_angles: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
                view_height: 26.0,
            },
            view_angles: Vec3 { x: 4.0, y: 5.0, z: 6.0 },
            view_offset: Vec3 { x: 0.0, y: 0.0, z: 26.0 },
            kick_angles: Vec3::default(),
            gun_angles: Vec3::default(),
            gun_offset: Vec3::default(),
            gun_index: 0,
            gun_skin: 0,
            gun_frame: 0,
            gun_rate: 0,
            screen_blend: quake_contracts::math::Vec4::default(),
            damage_blend: quake_contracts::math::Vec4::default(),
            fov: 90.0,
            render_flags: 0,
            stats: vec![0, 100],
            team_id: 0,
        };
        let out = q2_prediction_snapshot(&snapshot(2), &Q2PredictionPlayer::Rerelease(rerelease), 5, 80);
        assert_eq!(out.view_height, 26.0);
        assert_eq!(out.environment.health, 100);
        assert_eq!(out.state.kind(), "q2-rerelease");
        assert_eq!(out.view_angles, Vec3 { x: 4.0, y: 5.0, z: 6.0 });
    }

    #[test]
    fn q2_classic_dispatch() {
        use quake_contracts::movement::Q2MovementProfile;
        let mut options = options();
        options.profile = MovementProfile::Q2Classic(Q2MovementProfile {
            fields: MovementProfileFields {
                id: "p".to_string(),
                clock: ClockProfile::Q2Classic { frame_milliseconds: 16 },
                numeric: NumericProfile::q2_donor(),
            },
            strafejump_hack: Some(false),
            air_accelerate: 0.6,
            snap_initial: false,
        });
        let mut snapshot = snapshot(2);
        snapshot.state = MovementState::Q2Classic(quake_contracts::protocol::Q2MovementState {
            state_type: 0,
            origin_eighths: [0, 0, 0],
            velocity_eighths: [0, 0, 0],
            flags: 0,
            time_eight_milliseconds: 0,
            gravity: 800.0,
            delta_angle_shorts: [0, 0, 0],
        });
        let command = PredictionCommand {
            angle_space: None,
            sequence: 3,
            time_milliseconds: 48,
            command: UserCommand::Q2Classic(quake_contracts::protocol::Q2UserCommand {
                milliseconds: 16.0,
                angle_shorts: [0, 0, 0],
                forward_move: 200.0,
                side_move: 0.0,
                up_move: 0.0,
                buttons: 0.0,
                impulse: 0.0,
                light_level: 0.0,
            }),
            arsenal: None,
        };
        let output = predict_movement_command(&options, &snapshot, &command, &FAKE_SCENE, None).unwrap();
        assert_eq!(output.player.sequence, 3);
        assert_eq!(output.player.command_time_milliseconds, 48);
        assert!(matches!(output.player.state, MovementState::Q2Classic(_)));
        assert_eq!(output.player.view_height, 0.0);
    }

    #[test]
    fn presentation_command() {
        let owner = create_identity_owner("test");
        let input = quake_contracts::session::ActorCommand {
            actor: owner.actor(0, 0),
            source: quake_contracts::session::CommandSource::Bot { provider: "p".to_string() },
            sequence: 1.0,
            angle_space: None,            command: UserCommand::Q1Netquake(quake_contracts::protocol::Q1UserCommand {
                acknowledged_server_time_seconds: 0.0,
                view_angles: Vec3 { x: 90.0, y: 0.0, z: 0.0 },
                forward_move: 320.0,
                side_move: 160.0,
                up_move: 320.0,
                buttons: 0.0,
                impulse: 0.0,
            }),
            arsenal: None,
        };
        let out = presentation_source_command(&input, 100.0, 2);
        assert_eq!(out.server_time, 100);
        assert_eq!(out.angles.x, 16384.0);
        assert_eq!(out.forwardmove, 127);
        assert_eq!(out.rightmove, 63);
        assert_eq!(out.upmove, 127);
        assert_eq!(out.weapon, 2);
        let mut jumped = input.clone();
        jumped.command = entry(1).command;
        if let UserCommand::Q1Netquake(q1) = &mut jumped.command {
            q1.buttons = 2.0;
        }
        let out = presentation_source_command(&jumped, 100.0, 2);
        assert_eq!(out.upmove, 127);
        assert_eq!(out.buttons, 0);
    }

    struct FakeScene;

    static FAKE_SCENE: FakeScene = FakeScene;

    impl quake_contracts::scene_trace::SceneQueries for FakeScene {
        fn trace(&self, _query: &quake_contracts::scene_trace::TraceQuery) -> quake_contracts::scene_trace::TraceResult {
            quake_contracts::scene_trace::TraceResult::Q1 {
                fields: quake_contracts::scene_trace::TraceFields {
                    fraction: 1.0,
                    end: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
                    start_solid: false,
                    all_solid: false,
                    contact: quake_contracts::scene_trace::TraceContact::None,
                    hit: TraceHit::None,
                },
                in_open: true,
                in_water: false,
                source_plane: quake_contracts::math::Plane { normal: Vec3 { x: 0.0, y: 0.0, z: 1.0 }, distance: 0.0 },
                surface_flags: None,
                contents: None,
            }
        }

        fn point_contents(&self, _query: &quake_contracts::scene_trace::PointContentsQuery) -> quake_contracts::scene_trace::PointContentsResult {
            quake_contracts::scene_trace::PointContentsResult::Q1 { contents: -1 }
        }

        fn box_leaves(&self, _bounds: &Bounds, _limit: usize) -> quake_contracts::scene_trace::LeafQueryResult {
            quake_contracts::scene_trace::LeafQueryResult { leaves: Vec::new(), topnode: None, overflow: false }
        }

        fn areas_connected(&self, _first: i32, _second: i32) -> bool {
            true
        }

        fn cluster_visible(&self, _from: i32, _to: i32, _phs: bool) -> bool {
            true
        }
    }

    #[test]
    fn predict_dispatch() {
        let options = options();
        let output = predict_movement_command(&options, &snapshot(10), &entry(11), &FAKE_SCENE, None).unwrap();
        assert_eq!(output.player.sequence, 11);
        assert_eq!(output.player.command_time_milliseconds, 176);
    }

    #[test]
    fn predict_sequence() {
        let options = options();
        let output = predict_movement_sequence(&options, &snapshot(10), &[entry(11), entry(12)], &FAKE_SCENE, None).unwrap();
        assert_eq!(output.trajectory.len(), 3);
        assert_eq!(output.seconds, 0.032);
        assert_eq!(output.player.sequence, 12);
    }

    #[test]
    fn source_hits() {
        let owner = create_identity_owner("test");
        let actor = owner.actor(4, 0);
        let entities = PredictionSourceEntities {
            actor_at: &|number: i32| if number == 4 { Some(actor.clone()) } else { None },
            number_of: &|id: &quake_contracts::identity::ActorId| if id.equals(&actor) { Some(4) } else { None },
        };
        assert_eq!(prediction_source_hit(1022, &entities), TraceHit::World { model: 0 });
        assert_eq!(prediction_source_hit(1023, &entities), TraceHit::None);
        assert_eq!(prediction_source_hit(4, &entities), TraceHit::Actor { actor: actor.clone() });
        assert_eq!(prediction_source_hit(9, &entities), TraceHit::None);
        assert_eq!(prediction_source_number(&TraceHit::World { model: 3 }, &entities), 1022);
        assert_eq!(prediction_source_number(&TraceHit::Actor { actor: actor.clone() }, &entities), 4);
        assert_eq!(prediction_source_number(&TraceHit::None, &entities), 1023);
    }
}
