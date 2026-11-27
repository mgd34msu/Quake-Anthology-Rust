// NEEDS-LIB-REGISTRATION: add `pub mod sim_prediction;` to lib.rs (breadth-first: host remainder wires via lib.rs in Wire step)
// SPDX-License-Identifier: GPL-2.0-or-later
//! Prediction barrel (`simulation/prediction.ts`): the public surface
//! of movement prediction.
//!
//! TS re-exports the prediction types from `./prediction/types.ts`,
//! `SelectedMovementPrediction` from `./prediction/runtime.ts`, the
//! snapshot/step helpers from `./prediction/step.ts`, the
//! presentation adapter from `./prediction/presentation.ts`, and
//! `q2PredictionSnapshot` / `predictMovementSequence` from the source
//! state and sequence modules. Rust keeps the data and runtime in
//! `prediction_data.rs`; this module re-exports them and adds the
//! [`PresentationPredictionAdapter`] (presentation.ts host) so
//! `crate::sim_prediction::SelectedMovementPrediction` matches the
//! TS barrel shape for the Wire step.

pub use crate::prediction_data::PredictionStatus;
pub use crate::prediction_data::{
    copy_movement_state, copy_prediction_command, copy_prediction_snapshot,
    predict_movement_command, predict_movement_sequence, prediction_source_hit,
    prediction_source_number, presentation_source_command, q2_prediction_snapshot,
    read_prediction_source_state, relative_movement_command, write_prediction_source_state,
    MovementPredictionOptions, MovementPredictionResult, MovementPredictionSnapshot,
    PredictionCommand, PredictionSourceEntities, SelectedMovementPrediction, SequencePrediction,
};

use std::collections::VecDeque;

use quake_contracts::math::Bounds;
use quake_contracts::scene_trace::{SceneQueries, TraceHit};
use quake_contracts::session::ActorCommand;

/// `MovementProbeOptions` from `./prediction/types.ts`: the same
/// genuine actor reference without manufacturing a local seat.
/// Rust carries the seat in [`MovementPredictionOptions`]; probes
/// reuse the genuine session seat the host supplies, so this is a
/// type alias (a probe is an options value).
pub type MovementProbeOptions = MovementPredictionOptions;

/// `PresentationPredictionOptions` from `./prediction/presentation.ts`:
/// the movement configuration plus the initial snapshot and the
/// source entity lookup. Rust additionally carries the shared scene
/// and `isBrush` predicate the movement stepping reads
/// (`prediction_data::predict_movement_command` takes them as
/// stepping inputs, not stored options).
pub struct PresentationPredictionOptions<'a> {
    pub movement: MovementPredictionOptions,
    pub initial: MovementPredictionSnapshot,
    pub scene: &'static dyn SceneQueries,
    pub is_brush: Option<&'a dyn Fn(&TraceHit) -> bool>,
    pub entities: PredictionSourceEntities<'a>,
}

/// One instance belongs to one cgame seat and one world lifetime
/// (`PresentationPredictionAdapter` in `presentation.ts`).
///
/// Buffers (64 entries, FIFO eviction like TS): authoritative
/// snapshots by command time, retained prediction commands by source
/// server time, and per-client stepped snapshots. Scene queries
/// delegate to the stored shared scene; the Q3 cgame trace wrap
/// (`scene()` in TS, routing world queries through the
/// `PresentationMovementOptions` trace) is carried by the shared
/// scene itself, which is the same world the cgame clock reads.
pub struct PresentationPredictionAdapter<'a> {
    movement: MovementPredictionOptions,
    scene: &'static dyn SceneQueries,
    is_brush: Option<&'a dyn Fn(&TraceHit) -> bool>,
    entities: PredictionSourceEntities<'a>,
    latest: MovementPredictionSnapshot,
    snapshots: VecDeque<(i64, MovementPredictionSnapshot)>,
    commands: VecDeque<(i64, PredictionCommand)>,
    states: Vec<(i32, MovementPredictionSnapshot)>,
}

impl<'a> PresentationPredictionAdapter<'a> {
    /// Construction validates the actor/seat session pairing and the
    /// initial snapshot family, then captures the initial snapshot
    /// (TS constructor + [`Self::capture`]).
    pub fn new(options: PresentationPredictionOptions<'a>) -> Result<Self, String> {
        if options.movement.actor.id().token() != options.movement.seat.token() {
            return Err("Prediction actor and seat belong to different sessions".to_string());
        }
        if options.initial.state.kind() != options.movement.profile.kind() {
            return Err("Cgame prediction snapshot changed selected movement".to_string());
        }
        let latest = copy_prediction_snapshot(&options.initial);
        let mut adapter = Self {
            movement: options.movement,
            scene: options.scene,
            is_brush: options.is_brush,
            entities: options.entities,
            latest: latest.clone(),
            snapshots: VecDeque::new(),
            commands: VecDeque::new(),
            states: Vec::new(),
        };
        adapter.capture(latest)?;
        Ok(adapter)
    }

    /// `commandTiming`: `q3` when the selected profile is Q3, else
    /// `provider`.
    pub fn command_timing(&self) -> &'static str {
        if self.movement.profile.kind() == "q3" {
            "q3"
        } else {
            "provider"
        }
    }

    /// `capture`: store the authoritative snapshot as latest.
    pub fn capture(&mut self, snapshot: MovementPredictionSnapshot) -> Result<(), String> {
        if snapshot.state.kind() != self.movement.profile.kind() {
            return Err("Cgame prediction snapshot changed selected movement".to_string());
        }
        self.latest = copy_prediction_snapshot(&snapshot);
        self.states.clear();
        let key = snapshot.command_time_milliseconds;
        if let Some(slot) = self.snapshots.iter_mut().find(|(k, _)| *k == key) {
            slot.1 = copy_prediction_snapshot(&snapshot);
        } else {
            self.snapshots
                .push_back((key, copy_prediction_snapshot(&snapshot)));
            if self.snapshots.len() > 64 {
                self.snapshots.pop_front();
            }
        }
        Ok(())
    }

    /// `submit`: retain the foreign command and return the source
    /// command that feeds the cgame clock.
    pub fn submit(
        &mut self,
        input: &ActorCommand,
        milliseconds: f64,
    ) -> Result<quake_content::game_state::UserCommand, String> {
        if !input.actor.equals(self.movement.actor.id()) {
            return Err("Cgame prediction command belongs to another actor".to_string());
        }
        let arsenal = &self.latest.arsenal;
        let runtime = &self.latest.q3_arsenal;
        let weapon: i32 = if matches!(
            arsenal.state,
            quake_contracts::movement::WeaponState::Q3 { .. }
        ) && runtime.is_some()
        {
            let source_weapon = match &arsenal.state {
                quake_contracts::movement::WeaponState::Q3 { source_weapon, .. } => *source_weapon,
                _ => unreachable!(),
            };
            let product = if runtime.as_ref().unwrap().missionpack {
                "missionpack"
            } else {
                "baseq3"
            };
            let controls = crate::arsenal_intent::resolve_q3_arsenal_controls(
                &crate::arsenal_intent::ArsenalState {
                    provider: arsenal.provider.clone(),
                    source_weapon: source_weapon as i64,
                    is_q3: true,
                },
                input
                    .arsenal
                    .as_ref()
                    .map(|intent| crate::arsenal_intent::ArsenalIntent {
                        provider: intent.provider.clone(),
                        weapon: intent.weapon.clone(),
                        use_holdable: intent.use_holdable,
                    })
                    .as_ref(),
                &crate::arsenal_intent::MovementCommand {
                    is_q3: matches!(input.command, quake_contracts::protocol::UserCommand::Q3(_)),
                    buttons: match &input.command {
                        quake_contracts::protocol::UserCommand::Q3(c) => c.buttons as i64,
                        quake_contracts::protocol::UserCommand::Q1Netquake(c) => c.buttons as i64,
                        quake_contracts::protocol::UserCommand::Q1Quakeworld(c) => c.buttons as i64,
                        quake_contracts::protocol::UserCommand::Q2Classic(c) => c.buttons as i64,
                        quake_contracts::protocol::UserCommand::Q2Rerelease(c) => c.buttons as i64,
                    },
                    weapon: match &input.command {
                        quake_contracts::protocol::UserCommand::Q3(c) => c.weapon as i64,
                        _ => source_weapon as i64,
                    },
                },
                product,
            )?;
            controls.requested_weapon as i32
        } else {
            0
        };
        if let Some(intent) = &input.arsenal {
            if intent.provider != arsenal.provider {
                return Err("Arsenal command belongs to a different provider".to_string());
            }
            if matches!(
                arsenal.state,
                quake_contracts::movement::WeaponState::Q3 { .. }
            ) && runtime.is_none()
            {
                return Err("Cgame has no selected arsenal owner for this intent".to_string());
            }
        }
        let presented = presentation_source_command(input, milliseconds, weapon);
        let source = match &self.latest.state {
            quake_contracts::movement::MovementState::Q3(q3) => {
                let dialect = input.command.kind();
                crate::q3_commands::relative_q3_source_command(
                    &input.source,
                    dialect,
                    presented,
                    quake_contracts::math::Vec3 {
                        x: q3.delta_angle_words[0] as f32,
                        y: q3.delta_angle_words[1] as f32,
                        z: q3.delta_angle_words[2] as f32,
                    },
                    input.angle_space.map(|space| match space {
                        quake_contracts::session::ActorCommandAngleSpace::Absolute => {
                            crate::prediction_data::AngleSpace::Absolute
                        }
                        quake_contracts::session::ActorCommandAngleSpace::SourceRelative => {
                            crate::prediction_data::AngleSpace::SourceRelative
                        }
                    }),
                )
            }
            _ => presented,
        };
        let server_time = source.server_time as i64;
        let entry = PredictionCommand {
            angle_space: None,
            sequence: input.sequence as i64,
            time_milliseconds: server_time,
            command: copy_prediction_command(&input.command),
            arsenal: input.arsenal.clone(),
        };
        if let Some(slot) = self.commands.iter_mut().find(|(k, _)| *k == server_time) {
            slot.1 = entry;
        } else {
            self.commands.push_back((server_time, entry));
            if self.commands.len() > 64 {
                self.commands.pop_front();
            }
        }
        Ok(source)
    }

    fn seed(
        &self,
        ps: &quake_content::PlayerStateRecord,
    ) -> Result<MovementPredictionSnapshot, String> {
        let prior = self
            .states
            .iter()
            .find(|(client, _)| *client == ps.client_num)
            .map(|(_, snap)| snap.clone());
        let baseline: Option<MovementPredictionSnapshot> = if self.movement.profile.kind() == "q3" {
            Some(copy_prediction_snapshot(&self.latest))
        } else if prior
            .as_ref()
            .is_some_and(|snap| snap.command_time_milliseconds == ps.command_time as i64)
        {
            prior
        } else if let Some((_, snap)) = self
            .snapshots
            .iter()
            .find(|(key, _)| *key == ps.command_time as i64)
        {
            Some(copy_prediction_snapshot(snap))
        } else {
            None
        };
        let baseline = baseline.ok_or_else(|| {
            format!(
                "No selected movement snapshot for source command time {}",
                ps.command_time
            )
        })?;
        read_prediction_source_state(&baseline, ps, &self.entities)
    }

    /// `movePlayer`: seed from the source record, step the retained
    /// command, write back, and return the prediction bounds.
    pub fn move_player(
        &mut self,
        ps: &mut quake_content::PlayerStateRecord,
        command: &quake_content::game_state::UserCommand,
    ) -> Result<Bounds, String> {
        let seed = self.seed(ps)?;
        let original = self
            .commands
            .iter()
            .find(|(key, _)| *key == command.server_time as i64)
            .map(|(_, entry)| entry.clone());
        let entry: PredictionCommand = if self.movement.profile.kind() != "q3" {
            original.ok_or_else(|| {
                format!(
                    "No original selected command for cgame time {}",
                    command.server_time
                )
            })?
        } else {
            PredictionCommand {
                angle_space: None,
                sequence: original
                    .as_ref()
                    .map(|entry| entry.sequence)
                    .unwrap_or(command.server_time as i64),
                time_milliseconds: command.server_time as i64,
                arsenal: original.as_ref().and_then(|entry| entry.arsenal.clone()),
                command: quake_contracts::protocol::UserCommand::Q3(
                    quake_contracts::protocol::Q3UserCommand {
                        server_time_milliseconds: command.server_time as f64,
                        angle_words: [
                            command.angles.x as i32,
                            command.angles.y as i32,
                            command.angles.z as i32,
                        ],
                        buttons: command.buttons as f64,
                        weapon: command.weapon as f64,
                        forward_move: command.forwardmove as f64,
                        right_move: command.rightmove as f64,
                        up_move: command.upmove as f64,
                    },
                ),
            }
        };
        let output =
            predict_movement_command(&self.movement, &seed, &entry, self.scene, self.is_brush)?;
        write_prediction_source_state(ps, &output.player, &self.entities);
        // Port of presentation.ts: Q3 character movement events re-enter the source record.
        if let quake_contracts::movement::MovementOutcome::Active { fields, .. } = &output.result {
            let character = match &output.player.animation.state {
                quake_contracts::movement::AnimationState::Q3 { .. } => "q3",
                quake_contracts::movement::AnimationState::Q1 { .. } => "q1",
                quake_contracts::movement::AnimationState::Q2 { .. } => "q2",
            };
            for ordered in &fields.effects {
                if let quake_contracts::movement::MovementEffect::Event(event) = &ordered.effect {
                    if event.provider.starts_with("q3:")
                        && crate::sim_host_player::publish_q3_character_movement_event_host(
                            character,
                            event.event,
                        )
                    {
                        ps.add_event(event.event, event.parameter);
                    }
                }
            }
        }
        let client = ps.client_num;
        if let Some(slot) = self.states.iter_mut().find(|(key, _)| *key == client) {
            slot.1 = copy_prediction_snapshot(&output.player);
        } else {
            self.states
                .push((client, copy_prediction_snapshot(&output.player)));
        }
        Ok(output.player.bounds)
    }

    /// `updateViewAngles`: per-dialect view projection for Q1/Q2,
    /// Q3 prediction view for Q3.
    pub fn update_view_angles(
        &mut self,
        ps: &mut quake_content::PlayerStateRecord,
        command: &quake_content::game_state::UserCommand,
    ) -> Result<(), String> {
        let seed = self.seed(ps)?;
        if seed.state.kind() != "q3" {
            let original = self
                .commands
                .iter()
                .find(|(key, _)| *key == command.server_time as i64)
                .map(|(_, entry)| entry.command.clone());
            match (&original, &seed.state) {
                (
                    Some(quake_contracts::protocol::UserCommand::Q1Netquake(q1)),
                    quake_contracts::movement::MovementState::Q1Netquake(state),
                ) => {
                    ps.viewangles = if state.fix_angle {
                        state.view_angles
                    } else {
                        q1.view_angles
                    };
                }
                (Some(quake_contracts::protocol::UserCommand::Q1Quakeworld(qw)), _) => {
                    ps.viewangles = qw.angles;
                }
                (
                    Some(quake_contracts::protocol::UserCommand::Q2Rerelease(rerelease)),
                    quake_contracts::movement::MovementState::Q2Rerelease(state),
                ) => {
                    ps.viewangles = quake_contracts::math::Vec3 {
                        x: rerelease.angles.x + state.delta_angles.x,
                        y: rerelease.angles.y + state.delta_angles.y,
                        z: rerelease.angles.z + state.delta_angles.z,
                    };
                }
                (
                    Some(quake_contracts::protocol::UserCommand::Q2Classic(q2)),
                    quake_contracts::movement::MovementState::Q2Classic(state),
                ) => {
                    let angle = |word: i32, delta: i32| {
                        ((((word + delta) << 16) >> 16) as f64 * 360.0 / 65536.0) as f32
                    };
                    ps.viewangles = quake_contracts::math::Vec3 {
                        x: angle(q2.angle_shorts[0], state.delta_angle_shorts[0]),
                        y: angle(q2.angle_shorts[1], state.delta_angle_shorts[1]),
                        z: angle(q2.angle_shorts[2], state.delta_angle_shorts[2]),
                    };
                }
                _ => {}
            }
            return Ok(());
        }
        let quake_contracts::movement::MovementState::Q3(q3_state) = &seed.state else {
            return Ok(());
        };
        let (delta, view) = quake_movement::q3_prediction_view::update_q3_prediction_view(
            q3_state.movement_type,
            q3_state.delta_angle_words,
            [
                q3_state.view_angles.x as f64,
                q3_state.view_angles.y as f64,
                q3_state.view_angles.z as f64,
            ],
            ps.health() as f64,
            [
                command.angles.x as i32,
                command.angles.y as i32,
                command.angles.z as i32,
            ],
        );
        ps.viewangles = quake_contracts::math::Vec3 {
            x: view[0] as f32,
            y: view[1] as f32,
            z: view[2] as f32,
        };
        ps.delta_angles = quake_contracts::math::Vec3 {
            x: delta[0] as f32,
            y: delta[1] as f32,
            z: delta[2] as f32,
        };
        Ok(())
    }
}

/// `createPresentationMovementHost` from `presentation.ts`.
pub fn create_presentation_movement_host<'a>(
    options: PresentationPredictionOptions<'a>,
) -> Result<PresentationPredictionAdapter<'a>, String> {
    PresentationPredictionAdapter::new(options)
}

/// `createSimulationPredictionHost` from `presentation.ts`: bind one
/// cgame seat to the live simulation. TS reads the simulation's
/// movement player, Q3 source records, recipe, and scene; the Rust
/// `SharedSimulation` carries no movement-player store, so the host
/// supplies the movement options and `initial` snapshot at the call
/// site (the adapter itself is real either way). The `simulation`
/// reference validates the movement actor is admitted before
/// building.
pub fn create_simulation_prediction_host<'a>(
    simulation: &crate::simulation_runtime::SharedSimulation,
    movement: MovementPredictionOptions,
    initial: MovementPredictionSnapshot,
    scene: &'static dyn SceneQueries,
    is_brush: Option<&'a dyn Fn(&TraceHit) -> bool>,
    entities: PredictionSourceEntities<'a>,
) -> Result<PresentationPredictionAdapter<'a>, String> {
    let actor = movement.actor.id();
    let admitted = simulation
        .client_records()
        .iter()
        .any(|record| record.actor.equals(actor));
    if !admitted {
        return Err("Cgame prediction requires an admitted source player".to_string());
    }
    create_presentation_movement_host(PresentationPredictionOptions {
        movement,
        initial,
        scene,
        is_brush,
        entities,
    })
}

/// Names the barrel provides, in TS export order
/// (`src/app/bootstrap/simulation/prediction.ts`).
pub const PREDICTION_EXPORTS: [&str; 15] = [
    "MovementPredictionSnapshot",
    "MovementPredictionOptions",
    "MovementProbeOptions",
    "MovementPredictionResult",
    "PredictionCommand",
    "SelectedMovementPrediction",
    "copyPredictionSnapshot",
    "predictMovementCommand",
    "PresentationPredictionAdapter",
    "createPresentationMovementHost",
    "createSimulationPredictionHost",
    "presentationSourceCommand",
    "PresentationPredictionOptions",
    "q2PredictionSnapshot",
    "predictMovementSequence",
];

// ---------------------------------------------------------------------------
// bot-prediction.ts: `projectBotMovement` / AAS-stop composition.
// The core replay (`projectBotMovement` in `quake-bots`) and the area
// stop (`aas_prediction_stop` in `quake-bots`) already exist; this
// ports the `predictApplicationBotMovement` composition that sits on
// top: the numeric-policy lookup, the presence-4 sail pose override,
// and the per-frame stop-flags merge (AAS crossing first, then
// ground/medium/stop-area/gap/hitbox). The probes themselves live in
// `crate::bot_prediction` and are reused, not duplicated.
// ---------------------------------------------------------------------------

use crate::bot_prediction as bot_pred;

/// One frame of the stop-flags merge in `predictApplicationBotMovement`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BotPredictionStopInput {
    pub status: String,
    pub grounded: bool,
    pub medium: String,
    pub damaging_fall: bool,
    pub stop_area: i32,
    pub stop_events: i32,
    pub was_grounded: bool,
    pub at_gap: bool,
    pub hit_box: Option<([f64; 3], [f64; 3])>,
    pub body: Option<([f64; 3], [f64; 3])>,
    pub area: Option<i32>,
}

/// AAS crossing stop, when the `aas_prediction_stop` closure fires.
/// The closure mirrors `aasPredictionStop(asset, start, origin, frame,
/// query.stopEvents, query.stopArea)`; `None` falls through to the
/// flag merge below, exactly like TS.
pub type AasStop = Option<i32>;

/// Stop-flags merge: the projection removed its actor unless the
/// status is `active` (TS throws), then AAS origin-events are
/// layered over the ground/medium/stop-area/gap/hitbox tests.
/// `aas` carries the AAS-stop closure result for this frame.
pub fn predict_bot_stop(input: &BotPredictionStopInput, aas: AasStop) -> Result<i32, String> {
    if input.status != "active" {
        return Err("Navigation projection removed its actor".to_string());
    }
    if let Some(stop) = aas {
        return Ok(stop);
    }
    let mut flags = if input.grounded { 1 } else { 2 };
    if input.medium != "dry" {
        flags |= match input.medium.as_str() {
            "slime" => 8,
            "lava" => 16,
            _ => 4,
        };
    }
    if input.stop_area != 0 && input.area == Some(input.stop_area) {
        flags |= 512
            | if !input.was_grounded && input.grounded {
                1024
            } else {
                0
            };
    }
    if input.damaging_fall {
        flags |= 32;
    }
    if input.stop_events & bot_pred::SE_GAP != 0 && input.at_gap {
        flags |= bot_pred::SE_GAP;
    }
    if input.stop_events & bot_pred::SE_HITBOUNDINGBOX != 0 {
        if let (Some((bmin, bmax)), Some((hmin, hmax))) = (input.body, input.hit_box) {
            if bot_pred::boxes_overlap(bmin, bmax, hmin, hmax) {
                flags |= bot_pred::SE_HITBOUNDINGBOX;
            }
        }
    }
    Ok(flags)
}

/// Presence pose override: presence 4 forces sail pose z = -400
/// (`input()` maps `query.presence === 4` to `{ ...command, z: -400 }`).
pub fn predict_input_z(presence: i32, command_z: f64) -> f64 {
    bot_pred::presence_pose_z(presence, command_z)
}

/// Frame milliseconds for the movement replay
/// (`Math.round(query.frameTime * 1000)`).
pub fn predict_frame_milliseconds(frame_seconds: f64) -> i64 {
    bot_pred::frame_milliseconds(frame_seconds)
}

/// Numeric-policy gate: bot prediction requires its source numeric
/// profile (`recipe.timing` lookup in TS).
pub fn predict_numeric_policy(numeric_present: bool) -> Result<(), String> {
    if numeric_present {
        Ok(())
    } else {
        Err("Bot prediction has no source numeric policy".to_string())
    }
}

/// Gap probe composition (`atGap`): crouch-box floor search below
/// the origin, reusing the `crate::bot_prediction` probes.
pub fn predict_at_gap(start_solid: bool, end_z: f64, origin_z: f64, liquid_below: bool) -> bool {
    bot_pred::at_gap(start_solid, end_z, origin_z, liquid_below)
}

/// Liquid-below probe (`liquidBelow`): Q1 uses contents == -3, Q2/Q3
/// use bit 32.
pub fn predict_liquid_below(kind: &str, contents: i32, merged: Option<i32>) -> bool {
    bot_pred::liquid_below(kind, contents, merged)
}
