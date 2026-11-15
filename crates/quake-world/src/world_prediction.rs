// SPDX-License-Identifier: GPL-2.0-or-later
//! Private client movement prediction.
//! Port of the pure remainder of
//! `src/app/bootstrap/simulation/prediction/` (`types`, `step`,
//! `sequence`, `runtime`, `source-state`, `qw-source-state`, and the
//! `presentation` command packing). The per-command movement step itself
//! (movement providers + scene queries) is injected through the
//! `PredictionStepper` trait; Q3 arsenal stepping, source-state read/write,
//! and the cgame presentation adapter stay cross-crate.

use std::collections::VecDeque;

use quake_contracts::gameplay::ArsenalIntent;
use quake_contracts::identity::ActorId;
use quake_contracts::math::{Bounds, Vec3};
use quake_contracts::movement::{
    ActorAnimationState, ArsenalState, MovementEnvironment, MovementState, OrderedMovementEffect,
    QwMovementProfile,
};
use quake_contracts::protocol::{QwPlayerState, UserCommand};
use quake_contracts::scene_trace::TraceHit;

/// Contact captured with the authoritative snapshot
/// (`MovementPredictionSnapshot.contact`).
#[derive(Clone, Debug, PartialEq)]
pub struct PredictionContact {
    pub ground: TraceHit,
    pub water_level: i64,
    pub water_type: i64,
}

/// Private Q3 arsenal runtime carried with a prediction snapshot.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3PredictionArsenal {
    pub product: String,
    pub max_health: i64,
    pub spectator: bool,
    pub persistent_powerup_tag: i64,
    pub holdable_item: i64,
    pub holdable_tag: i64,
    pub respawned: bool,
    pub use_item_held: bool,
    pub event_sequence: i64,
    pub fractional_milliseconds: i64,
    pub external_slot: String,
    pub requested_weapon: Option<i64>,
}

/// `MovementPredictionSnapshot` in `prediction/types.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct MovementPredictionSnapshot {
    pub sequence: i64,
    pub command_time_milliseconds: f64,
    pub state: MovementState,
    pub arsenal: ArsenalState,
    pub animation: ActorAnimationState,
    pub environment: MovementEnvironment,
    pub bounds: Bounds,
    pub view_angles: Vec3,
    pub view_height: f64,
    pub view_offset: Vec3,
    pub contact: Option<PredictionContact>,
    pub q3_arsenal: Option<Q3PredictionArsenal>,
}

/// `PredictionCommand` in `prediction/types.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct PredictionCommand {
    pub sequence: i64,
    pub time_milliseconds: f64,
    pub command: UserCommand,
    pub arsenal: Option<ArsenalIntent>,
}

/// Replay status (`MovementPredictionResult.status`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PredictionStatus {
    Predicted,
    Unchanged,
    Disabled,
    HistoryExhausted,
}

/// `MovementPredictionResult` in `prediction/types.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct MovementPredictionResult {
    pub status: PredictionStatus,
    pub player: MovementPredictionSnapshot,
    pub effects: Vec<OrderedMovementEffect>,
}

/// `copyMovementState` in `prediction/step.ts`. Rust `Clone` is already a
/// deep copy; this mirrors the TS function to lock the contract.
pub fn copy_movement_state(state: &MovementState) -> MovementState {
    state.clone()
}

/// `copyPredictionSnapshot` in `prediction/step.ts`.
pub fn copy_prediction_snapshot(
    snapshot: &MovementPredictionSnapshot,
) -> MovementPredictionSnapshot {
    snapshot.clone()
}

/// `copyPredictionCommand` in `prediction/runtime.ts`.
pub fn copy_prediction_command(command: &UserCommand) -> UserCommand {
    command.clone()
}

/// One movement step injected by the host (the TS `predictMovementCommand`
/// provider dispatch). Must operate only on the copied player state.
pub trait PredictionStepper {
    fn step(
        &mut self,
        snapshot: &MovementPredictionSnapshot,
        entry: &PredictionCommand,
    ) -> Result<(MovementPredictionSnapshot, Vec<OrderedMovementEffect>), String>;
}

/// `predictMovementSequence` in `prediction/sequence.ts`: callers retain the
/// returned state across navigation edges; no actor store is touched.
pub fn predict_movement_sequence(
    initial: &MovementPredictionSnapshot,
    commands: &[PredictionCommand],
    stepper: &mut dyn PredictionStepper,
) -> Result<
    (
        MovementPredictionSnapshot,
        Vec<OrderedMovementEffect>,
        Vec<Vec3>,
        f64,
    ),
    String,
> {
    let mut player = copy_prediction_snapshot(initial);
    let mut trajectory = vec![snapshot_origin(&player)];
    let mut effects = Vec::new();
    for entry in commands {
        let (next, step_effects) = stepper.step(&player, entry)?;
        player = next;
        effects.extend(step_effects);
        trajectory.push(snapshot_origin(&player));
    }
    let seconds = (player.command_time_milliseconds - initial.command_time_milliseconds) / 1000.0;
    Ok((player, effects, trajectory, seconds))
}

/// Origin of a snapshot in world units (Q2 classic stores eighths).
pub fn snapshot_origin(player: &MovementPredictionSnapshot) -> Vec3 {
    match &player.state {
        MovementState::Q2Classic(state) => Vec3 {
            x: state.origin_eighths[0] as f32 / 8.0,
            y: state.origin_eighths[1] as f32 / 8.0,
            z: state.origin_eighths[2] as f32 / 8.0,
        },
        state => match state {
            MovementState::Q1Netquake(inner) => inner.origin,
            MovementState::Q1Quakeworld(inner) => inner.origin,
            MovementState::Q2Rerelease(inner) => inner.origin,
            MovementState::Q3(inner) => inner.origin,
            MovementState::Q2Classic(inner) => Vec3 {
                x: inner.origin_eighths[0] as f32 / 8.0,
                y: inner.origin_eighths[1] as f32 / 8.0,
                z: inner.origin_eighths[2] as f32 / 8.0,
            },
        },
    }
}

/// `SelectedMovementPrediction` in `prediction/runtime.ts`, minus the
/// provider step (injected at replay).
pub struct SelectedMovementPrediction {
    profile_kind: &'static str,
    snapshot: MovementPredictionSnapshot,
    commands: VecDeque<PredictionCommand>,
    discarded_sequence: i64,
    queue_limit: usize,
}

impl SelectedMovementPrediction {
    pub fn new(
        profile_kind: &'static str,
        initial: MovementPredictionSnapshot,
        queue_limit: usize,
    ) -> Result<Self, String> {
        if initial.state.kind() != profile_kind {
            return Err("Prediction snapshot does not match selected movement".to_string());
        }
        Ok(Self {
            profile_kind,
            snapshot: copy_prediction_snapshot(&initial),
            commands: VecDeque::new(),
            discarded_sequence: -1,
            queue_limit,
        })
    }

    pub fn receive(&mut self, snapshot: MovementPredictionSnapshot) -> Result<(), String> {
        if snapshot.state.kind() != self.profile_kind {
            return Err("Prediction snapshot changed movement family".to_string());
        }
        self.snapshot = copy_prediction_snapshot(&snapshot);
        while self
            .commands
            .front()
            .is_some_and(|entry| entry.sequence <= snapshot.sequence)
        {
            self.commands.pop_front();
        }
        Ok(())
    }

    /// `submit` in `prediction/runtime.ts`.
    pub fn submit(&mut self, entry: PredictionCommand) -> Result<(), String> {
        if !entry.sequence.is_integer_or_finite_marker() || !entry.time_milliseconds.is_finite() {
            return Err("Prediction command needs a finite clock and integer sequence".to_string());
        }
        if entry.command.kind() != self.profile_kind {
            return Err("Prediction command does not match selected movement".to_string());
        }
        if let Some(previous) = self.commands.back() {
            if entry.sequence <= previous.sequence {
                return Ok(());
            }
        }
        if entry.sequence <= self.snapshot.sequence {
            return Ok(());
        }
        if self.commands.len() >= self.queue_limit {
            if let Some(dropped) = self.commands.front() {
                self.discarded_sequence = dropped.sequence;
            }
        }
        self.commands.push_back(entry);
        Ok(())
    }

    pub fn profile_kind(&self) -> &'static str {
        self.profile_kind
    }

    pub fn queued(&self) -> usize {
        self.commands.len()
    }

    /// `replay` status selection in `prediction/runtime.ts`. The Q2
    /// disabled-view reconstruction is injected because it needs the
    /// movement-family view fixup (`relativeMovementCommand`).
    pub fn replay_status(
        &self,
        stepper: &mut dyn PredictionStepper,
    ) -> Result<MovementPredictionResult, String> {
        let mut player = copy_prediction_snapshot(&self.snapshot);
        // Q2 disabled check: spectator/noclip flag 64 suppresses prediction.
        let disabled = match &player.state {
            MovementState::Q2Classic(state) => state.flags & 64 != 0,
            MovementState::Q2Rerelease(state) => state.flags & 64 != 0,
            _ => false,
        };
        if disabled {
            return Ok(MovementPredictionResult {
                status: PredictionStatus::Disabled,
                player,
                effects: Vec::new(),
            });
        }
        if self.discarded_sequence > player.sequence
            || (self
                .commands
                .back()
                .map(|e| e.sequence)
                .unwrap_or(player.sequence)
                - player.sequence)
                >= 63
        {
            return Ok(MovementPredictionResult {
                status: PredictionStatus::HistoryExhausted,
                player,
                effects: Vec::new(),
            });
        }
        let mut effects = Vec::new();
        let mut first = true;
        let entries: Vec<PredictionCommand> = self.commands.iter().cloned().collect();
        for entry in &entries {
            let (next, step_effects) = stepper.step(&player, entry)?;
            player = next;
            effects.extend(step_effects);
            first = false;
        }
        Ok(MovementPredictionResult {
            status: if first {
                PredictionStatus::Unchanged
            } else {
                PredictionStatus::Predicted
            },
            player,
            effects,
        })
    }
}

fn integer_or_finite_marker(sequence: i64) -> bool {
    // i64 is always an integer; mirror TS `Number.isSafeInteger`.
    sequence.abs() <= 9_007_199_254_740_991
}

trait SequenceMarker {
    fn is_integer_or_finite_marker(&self) -> bool;
}

impl SequenceMarker for i64 {
    fn is_integer_or_finite_marker(&self) -> bool {
        integer_or_finite_marker(*self)
    }
}

// ---------------------------------------------------------------------------
// QW source-state kernel (`prediction/qw-source-state.ts`).
// ---------------------------------------------------------------------------

/// `qwPredictionProfile` in `prediction/qw-source-state.ts`.
pub fn qw_prediction_profile(base: &QwMovementProfile) -> QwMovementProfile {
    QwMovementProfile {
        fields: quake_contracts::movement::MovementProfileFields {
            id: base.fields.id.clone(),
            clock: quake_contracts::time::ClockProfile::Q1Quakeworld {
                maximum_command_milliseconds: 50,
            },
            numeric: base.fields.numeric.clone(),
        },
        parameters: base.parameters.clone(),
    }
}

/// QW view height from player flags (`qwPredictionSnapshot`).
pub fn qw_view_height(flags: i64) -> f64 {
    if flags & 1024 != 0 {
        8.0
    } else if flags & 512 != 0 {
        -16.0
    } else {
        22.0
    }
}

/// `qwPredictionSnapshot` in `prediction/qw-source-state.ts`.
pub fn qw_prediction_snapshot(
    base: &MovementPredictionSnapshot,
    player: &QwPlayerState,
    health: i64,
    spectator: i64,
    acknowledged: Option<&MovementPredictionSnapshot>,
    sequence: i64,
    command_time_milliseconds: f64,
) -> Result<MovementPredictionSnapshot, String> {
    if spectator != 0 {
        return Err("The native QW graphical player slice does not admit spectators".to_string());
    }
    let continuation = match acknowledged {
        Some(snapshot) => match &snapshot.state {
            MovementState::Q1Quakeworld(state) => state.clone(),
            _ => match &base.state {
                MovementState::Q1Quakeworld(state) => state.clone(),
                _ => return Err("QW prediction requires a QW snapshot".to_string()),
            },
        },
        None => match &base.state {
            MovementState::Q1Quakeworld(state) => state.clone(),
            _ => return Err("QW prediction requires a QW snapshot".to_string()),
        },
    };
    let view_height = qw_view_height(player.flags as i64);
    let mut snapshot = copy_prediction_snapshot(base);
    snapshot.sequence = sequence;
    snapshot.command_time_milliseconds = command_time_milliseconds;
    snapshot.state = MovementState::Q1Quakeworld(quake_contracts::movement::QwMovementState {
        origin: player.origin,
        velocity: player.velocity,
        angles: base.view_angles,
        old_buttons: continuation.old_buttons,
        water_jump_time_seconds: continuation.water_jump_time_seconds,
        dead: health <= 0,
        spectator: 0,
        ground: continuation.ground,
    });
    snapshot.view_height = view_height;
    snapshot.view_offset = Vec3 {
        x: 0.0,
        y: 0.0,
        z: view_height as f32,
    };
    snapshot.environment.health = health as i32;
    snapshot.environment.gravity_multiplier = 1.0;
    snapshot.contact = acknowledged.and_then(|a| a.contact.clone());
    Ok(snapshot)
}

/// `qwPredictionSnapshot` client continuation (`CL_PredictUsercmd`
/// oldbuttons latch): `to.oldbuttons = pmove.cmd.buttons`.
pub fn qw_client_continuation(
    player: &MovementPredictionSnapshot,
    buttons: i64,
    view_height: f64,
) -> MovementPredictionSnapshot {
    let mut next = player.clone();
    next.view_height = view_height;
    next.view_offset = Vec3 {
        x: 0.0,
        y: 0.0,
        z: view_height as f32,
    };
    if let MovementState::Q1Quakeworld(state) = &mut next.state {
        state.old_buttons = buttons as i32;
    }
    next
}

/// `QwPredictionStatus` health/dead rule: dead when health <= 0.
pub fn qw_is_dead(health: i64) -> bool {
    health <= 0
}

// ---------------------------------------------------------------------------
// Q2 source-state kernel (`prediction/source-state.ts`).
// ---------------------------------------------------------------------------

/// `q2PredictionSnapshot` in `prediction/source-state.ts`. Q2 rerelease
/// float movement never passes through the classic eighth-unit form.
pub fn q2_prediction_snapshot(
    base: &MovementPredictionSnapshot,
    movement: MovementState,
    view_angles: Vec3,
    view_offset: Vec3,
    sequence: i64,
    command_time_milliseconds: f64,
    stats_health: i64,
) -> MovementPredictionSnapshot {
    let mut snapshot = copy_prediction_snapshot(base);
    snapshot.sequence = sequence;
    snapshot.command_time_milliseconds = command_time_milliseconds;
    snapshot.state = movement;
    snapshot.view_angles = view_angles;
    snapshot.view_offset = view_offset;
    snapshot.view_height = match &snapshot.state {
        MovementState::Q2Rerelease(state) => state.view_height,
        _ => view_offset.z as f64,
    };
    snapshot.environment.health = stats_health as i32;
    snapshot
}

// ---------------------------------------------------------------------------
// Source hit/number kernel.
// ---------------------------------------------------------------------------

/// `PredictionSourceEntities` in `prediction/source-state.ts`.
pub trait PredictionSourceEntities {
    fn actor_at(&self, number: i64) -> Option<ActorId>;
    fn number_of(&self, actor: &ActorId) -> Option<i64>;
}

/// `predictionSourceHit` in `prediction/source-state.ts`.
pub fn prediction_source_hit(number: i64, entities: &dyn PredictionSourceEntities) -> TraceHit {
    if number == 1022 {
        return TraceHit::World { model: 0 };
    }
    if number == 1023 {
        return TraceHit::None;
    }
    match entities.actor_at(number) {
        None => TraceHit::None,
        Some(actor) => TraceHit::Actor { actor },
    }
}

/// `predictionSourceNumber` in `prediction/source-state.ts`.
pub fn prediction_source_number(hit: &TraceHit, entities: &dyn PredictionSourceEntities) -> i64 {
    match hit {
        TraceHit::World { .. } => 1022,
        TraceHit::None => 1023,
        TraceHit::Actor { actor } => entities.number_of(actor).unwrap_or(1023),
    }
}

// ---------------------------------------------------------------------------
// Presentation command packing (`prediction/presentation.ts`).
// ---------------------------------------------------------------------------

/// Foreign command kinds accepted by `presentationSourceCommand`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ForeignCommandKind {
    Q1Netquake,
    Q1Quakeworld,
    Q2Classic,
    Q2Rerelease,
    Q3,
}

/// `presentationSourceCommand` input view (foreign `ActorCommand.command`
/// plus its arsenal intent).
#[derive(Clone, Debug, PartialEq)]
pub struct ForeignCommand {
    pub kind: ForeignCommandKind,
    pub command: UserCommand,
    pub use_holdable: bool,
}

/// Q3 source command (`UserCommand` in `content/q3/base/shared/player-state.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct SourceCommand {
    pub server_time: i64,
    pub angles: [f64; 3],
    pub buttons: i64,
    pub weapon: i64,
    pub forward_move: i64,
    pub right_move: i64,
    pub up_move: i64,
}

fn quantize_angle(degrees: f64) -> i64 {
    ((degrees * 65536.0 / 360.0).trunc() as i64) & 65535
}

fn quantize_axis(value: f64, speed: f64) -> i64 {
    (value * 127.0 / speed).trunc().clamp(-127.0, 127.0) as i64
}

/// `presentationSourceCommand` in `prediction/presentation.ts`.
pub fn presentation_source_command(
    input: &ForeignCommand,
    milliseconds: f64,
    weapon: i64,
) -> SourceCommand {
    if input.kind == ForeignCommandKind::Q3 {
        if let UserCommand::Q3(command) = &input.command {
            return SourceCommand {
                server_time: command.server_time_milliseconds as i64,
                angles: [
                    command.angle_words[0] as f64,
                    command.angle_words[1] as f64,
                    command.angle_words[2] as f64,
                ],
                buttons: (command.buttons as i64 & !4) | if input.use_holdable { 4 } else { 0 },
                weapon,
                forward_move: command.forward_move as i64,
                right_move: command.right_move as i64,
                up_move: command.up_move as i64,
            };
        }
    }
    let (angles, buttons, forward, side, up) = match &input.command {
        UserCommand::Q2Classic(command) => (
            [
                command.angle_shorts[0] as f64,
                command.angle_shorts[1] as f64,
                command.angle_shorts[2] as f64,
            ],
            command.buttons as i64,
            command.forward_move,
            command.side_move,
            command.up_move,
        ),
        UserCommand::Q1Netquake(command) => (
            [
                quantize_angle(command.view_angles.x as f64) as f64,
                quantize_angle(command.view_angles.y as f64) as f64,
                quantize_angle(command.view_angles.z as f64) as f64,
            ],
            command.buttons as i64,
            command.forward_move,
            command.side_move,
            command.up_move,
        ),
        UserCommand::Q1Quakeworld(command) => (
            [
                quantize_angle(command.angles.x as f64) as f64,
                quantize_angle(command.angles.y as f64) as f64,
                quantize_angle(command.angles.z as f64) as f64,
            ],
            command.buttons as i64,
            command.forward_move,
            command.side_move,
            command.up_move,
        ),
        UserCommand::Q2Rerelease(command) => (
            [
                quantize_angle(command.angles.x as f64) as f64,
                quantize_angle(command.angles.y as f64) as f64,
                quantize_angle(command.angles.z as f64) as f64,
            ],
            command.buttons as i64,
            command.forward_move,
            command.side_move,
            // Q2RereleaseUserCommand carries no up move; its source
            // command derives up from buttons 8/16 below.
            0.0,
        ),
        UserCommand::Q3(command) => (
            [
                command.angle_words[0] as f64,
                command.angle_words[1] as f64,
                command.angle_words[2] as f64,
            ],
            command.buttons as i64,
            command.forward_move,
            command.right_move,
            command.up_move,
        ),
    };
    let speed = if input.kind == ForeignCommandKind::Q1Netquake
        || input.kind == ForeignCommandKind::Q1Quakeworld
    {
        320.0
    } else {
        200.0
    };
    let up_move = match input.kind {
        ForeignCommandKind::Q2Rerelease => {
            if buttons & 8 != 0 {
                127
            } else if buttons & 16 != 0 {
                -127
            } else {
                0
            }
        }
        ForeignCommandKind::Q1Netquake | ForeignCommandKind::Q1Quakeworld => {
            if buttons & 2 != 0 {
                127
            } else {
                quantize_axis(up, speed)
            }
        }
        _ => quantize_axis(up, speed),
    };
    SourceCommand {
        server_time: milliseconds.trunc() as i64,
        angles,
        buttons: (buttons & 1) | if input.use_holdable { 4 } else { 0 },
        weapon,
        forward_move: quantize_axis(forward, speed),
        right_move: quantize_axis(side, speed),
        up_move,
    }
}

/// Q2 short-angle decoding used by the disabled-replay view fixup and
/// `updateViewAngles`: `(((word << 16) >> 16) * 360) / 65536`.
pub fn short_angle(word: i64) -> f64 {
    ((((word as i32) << 16) >> 16) as f64 * 360.0) / 65536.0
}

/// `(word + delta)` short-angle sum variant from `updateViewAngles`.
pub fn short_angle_delta(word: i64, delta: i64) -> f64 {
    ((((word + delta) as i32) << 16) >> 16) as f64 * 360.0 / 65536.0
}

#[cfg(test)]
mod world_prediction_tests {
    use super::*;
    use quake_contracts::movement::{
        AnimationState, MovementEnvironment, Q1MovementState, QwMovementState, WeaponState,
    };
    use quake_contracts::protocol::{Q1UserCommand, QwUserCommand};

    struct TraceEntities;
    impl PredictionSourceEntities for TraceEntities {
        fn actor_at(&self, _number: i64) -> Option<ActorId> {
            None
        }
        fn number_of(&self, _actor: &ActorId) -> Option<i64> {
            None
        }
    }

    #[test]
    fn source_hit_numbers() {
        let entities = TraceEntities;
        assert_eq!(
            prediction_source_hit(1022, &entities),
            TraceHit::World { model: 0 }
        );
        assert_eq!(prediction_source_hit(1023, &entities), TraceHit::None);
        assert_eq!(
            prediction_source_number(&TraceHit::World { model: 3 }, &entities),
            1022
        );
        assert_eq!(prediction_source_number(&TraceHit::None, &entities), 1023);
    }

    #[test]
    fn qw_view_height_flags() {
        assert_eq!(qw_view_height(0), 22.0);
        assert_eq!(qw_view_height(1024), 8.0);
        assert_eq!(qw_view_height(512), -16.0);
        assert!(qw_is_dead(0));
        assert!(!qw_is_dead(10));
    }

    #[test]
    fn short_angle_roundtrip() {
        assert_eq!(short_angle(0), 0.0);
        assert_eq!(short_angle_delta(16384, 0), 90.0);
        assert_eq!(short_angle(-16384), -90.0);
    }

    #[test]
    fn presentation_q1_axis_and_upmove() {
        let input = ForeignCommand {
            kind: ForeignCommandKind::Q1Netquake,
            command: UserCommand::Q1Netquake(Q1UserCommand {
                acknowledged_server_time_seconds: 0.0,
                view_angles: Vec3 {
                    x: 90.0,
                    y: 0.0,
                    z: 0.0,
                },
                forward_move: 320.0,
                side_move: -160.0,
                up_move: 0.0,
                buttons: 2.0,
                impulse: 0.0,
            }),
            use_holdable: true,
        };
        let source = presentation_source_command(&input, 1000.9, 3);
        assert_eq!(source.server_time, 1000);
        assert_eq!(source.angles[0], 16384.0);
        assert_eq!(source.forward_move, 127);
        assert_eq!(source.right_move, -63);
        // Q1 jump button (2) forces full up-move.
        assert_eq!(source.up_move, 127);
        assert_eq!(source.buttons & 4, 4);
        assert_eq!(source.weapon, 3);
    }

    fn snapshot() -> MovementPredictionSnapshot {
        MovementPredictionSnapshot {
            sequence: 10,
            command_time_milliseconds: 100.0,
            state: MovementState::Q1Quakeworld(QwMovementState {
                origin: Vec3 {
                    x: 1.0,
                    y: 2.0,
                    z: 3.0,
                },
                velocity: Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                },
                angles: Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                },
                old_buttons: 0,
                water_jump_time_seconds: 0.0,
                dead: false,
                spectator: 0,
                ground: TraceHit::None,
            }),
            arsenal: ArsenalState {
                provider: "p".to_string(),
                active_weapon: None,
                state: WeaponState::Q1 {
                    frame: 0,
                    attack_finished_seconds: 0.0,
                    source_weapon: 0,
                },
                ammo: Vec::new(),
            },
            animation: ActorAnimationState {
                provider: "p".to_string(),
                state: AnimationState::Q1 {
                    frame: 0,
                    next_frame_seconds: 0.0,
                },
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
            bounds: Bounds {
                min: Vec3 {
                    x: -8.0,
                    y: -8.0,
                    z: -8.0,
                },
                max: Vec3 {
                    x: 8.0,
                    y: 8.0,
                    z: 8.0,
                },
            },
            view_angles: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            view_height: 22.0,
            view_offset: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 22.0,
            },
            contact: None,
            q3_arsenal: None,
        }
    }

    struct IdentityStepper;
    impl PredictionStepper for IdentityStepper {
        fn step(
            &mut self,
            snapshot: &MovementPredictionSnapshot,
            entry: &PredictionCommand,
        ) -> Result<(MovementPredictionSnapshot, Vec<OrderedMovementEffect>), String> {
            let mut next = snapshot.clone();
            next.sequence = entry.sequence;
            next.command_time_milliseconds = entry.time_milliseconds;
            Ok((next, Vec::new()))
        }
    }

    #[test]
    fn sequence_and_queue_status() {
        let base = snapshot();
        let details = |sequence: i64| PredictionCommand {
            sequence,
            time_milliseconds: sequence as f64,
            command: UserCommand::Q1Quakeworld(QwUserCommand {
                milliseconds: 0.0,
                angles: Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                },
                forward_move: 0.0,
                side_move: 0.0,
                up_move: 0.0,
                buttons: 0.0,
                impulse: 0.0,
            }),
            arsenal: None,
        };
        let mut prediction =
            SelectedMovementPrediction::new("q1-quakeworld", base.clone(), 64).unwrap();
        let unchanged = prediction.replay_status(&mut IdentityStepper).unwrap();
        assert_eq!(unchanged.status, PredictionStatus::Unchanged);
        prediction.submit(details(11)).unwrap();
        let predicted = prediction.replay_status(&mut IdentityStepper).unwrap();
        assert_eq!(predicted.status, PredictionStatus::Predicted);
        assert_eq!(predicted.player.sequence, 11);
    }
}
