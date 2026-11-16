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
    PredictionCommand, PredictionSourceEntities, SequencePrediction, SelectedMovementPrediction,
};

use std::collections::VecDeque;

use quake_contracts::identity::ActorId;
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
            self.snapshots.push_back((key, copy_prediction_snapshot(&snapshot)));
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
        let weapon: i32 = if matches!(arsenal.state, quake_contracts::movement::WeaponState::Q3 { .. }) && runtime.is_some() {
            let source_weapon = match &arsenal.state {
                quake_contracts::movement::WeaponState::Q3 { source_weapon, .. } => *source_weapon,
                _ => unreachable!(),
            };
            let product = if runtime.as_ref().unwrap().missionpack { "missionpack" } else { "baseq3" };
            let controls = crate::arsenal_intent::resolve_q3_arsenal_controls(
                &crate::arsenal_intent::ArsenalState {
                    provider: arsenal.provider.clone(),
                    source_weapon: source_weapon as i64,
                    is_q3: true,
                },
                input.arsenal.as_ref().map(|intent| crate::arsenal_intent::ArsenalIntent {
                    provider: intent.provider.clone(),
                    weapon: intent.weapon.clone(),
                    use_holdable: intent.use_holdable,
                }).as_ref(),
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
            if matches!(arsenal.state, quake_contracts::movement::WeaponState::Q3 { .. }) && runtime.is_none() {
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
                        quake_contracts::session::ActorCommandAngleSpace::Absolute => crate::prediction_data::AngleSpace::Absolute,
                        quake_contracts::session::ActorCommandAngleSpace::SourceRelative => crate::prediction_data::AngleSpace::SourceRelative,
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

    fn seed(&self, ps: &quake_content::PlayerStateRecord) -> Result<MovementPredictionSnapshot, String> {
        let prior = self.states.iter().find(|(client, _)| *client == ps.client_num).map(|(_, snap)| snap.clone());
        let baseline: Option<MovementPredictionSnapshot> = if self.movement.profile.kind() == "q3" {
            Some(copy_prediction_snapshot(&self.latest))
        } else if prior.as_ref().map_or(false, |snap| snap.command_time_milliseconds == ps.command_time as i64) {
            prior
        } else if let Some((_, snap)) = self.snapshots.iter().find(|(key, _)| *key == ps.command_time as i64) {
            Some(copy_prediction_snapshot(snap))
        } else {
            None
        };
        let baseline = baseline.ok_or_else(|| format!("No selected movement snapshot for source command time {}", ps.command_time))?;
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
        let original = self.commands.iter().find(|(key, _)| *key == command.server_time as i64).map(|(_, entry)| entry.clone());
        let entry: PredictionCommand = if self.movement.profile.kind() != "q3" {
            original.ok_or_else(|| format!("No original selected command for cgame time {}", command.server_time))?
        } else {
            PredictionCommand {
                angle_space: None,
                sequence: original.as_ref().map(|entry| entry.sequence).unwrap_or(command.server_time as i64),
                time_milliseconds: command.server_time as i64,
                arsenal: original.as_ref().and_then(|entry| entry.arsenal.clone()),
                command: quake_contracts::protocol::UserCommand::Q3(quake_contracts::protocol::Q3UserCommand {
                    server_time_milliseconds: command.server_time as f64,
                    angle_words: [command.angles.x as i32, command.angles.y as i32, command.angles.z as i32],
                    buttons: command.buttons as f64,
                    weapon: command.weapon as f64,
                    forward_move: command.forwardmove as f64,
                    right_move: command.rightmove as f64,
                    up_move: command.upmove as f64,
                }),
            }
        };
        let output = predict_movement_command(&self.movement, &seed, &entry, self.scene, self.is_brush)?;
        write_prediction_source_state(ps, &output.player, &self.entities);
        let client = ps.client_num;
        if let Some(slot) = self.states.iter_mut().find(|(key, _)| *key == client) {
            slot.1 = copy_prediction_snapshot(&output.player);
        } else {
            self.states.push((client, copy_prediction_snapshot(&output.player)));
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
            let original = self.commands.iter().find(|(key, _)| *key == command.server_time as i64).map(|(_, entry)| entry.command.clone());
            match (&original, &seed.state) {
                (Some(quake_contracts::protocol::UserCommand::Q1Netquake(q1)), quake_contracts::movement::MovementState::Q1Netquake(state)) => {
                    ps.viewangles = if state.fix_angle { state.view_angles } else { q1.view_angles };
                }
                (Some(quake_contracts::protocol::UserCommand::Q1Quakeworld(qw)), _) => {
                    ps.viewangles = qw.angles;
                }
                (Some(quake_contracts::protocol::UserCommand::Q2Rerelease(rerelease)), quake_contracts::movement::MovementState::Q2Rerelease(state)) => {
                    ps.viewangles = quake_contracts::math::Vec3 {
                        x: rerelease.angles.x + state.delta_angles.x,
                        y: rerelease.angles.y + state.delta_angles.y,
                        z: rerelease.angles.z + state.delta_angles.z,
                    };
                }
                (Some(quake_contracts::protocol::UserCommand::Q2Classic(q2)), quake_contracts::movement::MovementState::Q2Classic(state)) => {
                    let angle = |word: i32, delta: i32| ((((word + delta) << 16) >> 16) as f64 * 360.0 / 65536.0) as f32;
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
        let (delta, view) = quake_movement::q3_prediction_view::update_q3_prediction_view(
            ps.pm_type,
            [0, 0, 0],
            [0.0, 0.0, 0.0],
            ps.health() as f64,
            [command.angles.x as i32, command.angles.y as i32, command.angles.z as i32],
        );
        let _ = delta;
        ps.viewangles = quake_contracts::math::Vec3 {
            x: view[0] as f32,
            y: view[1] as f32,
            z: view[2] as f32,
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
    let admitted = simulation.client_records().iter().any(|record| record.actor.equals(actor));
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
        flags |= 512 | if !input.was_grounded && input.grounded { 1024 } else { 0 };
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

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::identity::create_identity_owner;
    use quake_contracts::math::Vec3;
    use quake_contracts::movement::{MovementProfileFields, Q1MovementEdition, Q1MovementParameters, Q1MovementProfile, Q1MovementState};
    use quake_contracts::numeric::NumericProfile;
    use quake_contracts::time::ClockProfile;

    struct FakeScene;

    impl SceneQueries for FakeScene {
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
        fn areas_connected(&self, _first: i32, _second: i32) -> bool { true }
        fn cluster_visible(&self, _from: i32, _to: i32, _phs: bool) -> bool { true }
    }

    static SCENE: FakeScene = FakeScene;

    fn recipe() -> quake_persistence::recipe::ExecutableRecipe {
        let reference = |content: &str| quake_persistence::recipe::ProviderReference { provider: "p".to_string(), content: content.to_string() };
        quake_persistence::recipe::ExecutableRecipe {
            schema_version: 3,
            id: "r".to_string(),
            preset: "r".to_string(),
            map_geometry_content: "g".to_string(),
            map_geometry: quake_persistence::recipe::ResolvedResourceReference {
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
            campaign: quake_persistence::recipe::CampaignSelection::None,
            movement: reference("q1:classic:id1:2"),
            character: quake_persistence::recipe::CharacterSelection { definition: reference("d"), appearance: reference("a") },
            weapons: Vec::new(),
            equipment: quake_persistence::recipe::EquipmentSelection { grapple: quake_persistence::recipe::GrappleSelection::Disabled, hand_grenades: quake_persistence::recipe::HandGrenadeSelection::Disabled },
            enemies: quake_persistence::recipe::EnemySelection::MapDefined,
            presentation: quake_persistence::recipe::PresentationSelection {
                doppler: String::new(),
                environment: quake_persistence::recipe::EnvironmentSelection::Disabled,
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
            mounts: quake_persistence::recipe::ResolvedMountPlan { id: "m".to_string(), mounts: Vec::new(), default_order: Vec::new(), prefix_orders: Vec::new() },
            resources: Vec::new(),
            timing: Vec::new(),
            ordering: "r".to_string(),
        }
    }

    fn profile() -> quake_contracts::movement::MovementProfile {
        quake_contracts::movement::MovementProfile::Q1Netquake(Q1MovementProfile {
            fields: MovementProfileFields {
                id: "p".to_string(),
                clock: ClockProfile::Q1Netquake { minimum_frame_seconds: 0.001, maximum_frame_seconds: 0.1, fixed_frame_seconds: None },
                numeric: NumericProfile::q1_donor(),
            },
            edition: Q1MovementEdition::Classic,
            parameters: Q1MovementParameters {
                gravity: 800.0, stop_speed: 100.0, max_speed: 320.0, spectator_max_speed: 500.0,
                accelerate: 10.0, air_accelerate: 1.0, water_accelerate: 10.0, friction: 4.0, water_friction: 4.0,
                entity_gravity: 1.0,
            },
            edge_friction: 2.0,
            no_clip_angle_hack: false,
        })
    }

    fn snapshot(sequence: i64) -> MovementPredictionSnapshot {
        MovementPredictionSnapshot {
            sequence,
            command_time_milliseconds: sequence * 16,
            state: quake_contracts::movement::MovementState::Q1Netquake(Q1MovementState {
                origin: Vec3 { x: 1.0, y: 2.0, z: 3.0 }, velocity: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
                angles: Vec3 { x: 0.0, y: 0.0, z: 0.0 }, old_origin: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
                angular_velocity: Vec3 { x: 0.0, y: 0.0, z: 0.0 }, view_angles: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
                punch_angles: Vec3 { x: 0.0, y: 0.0, z: 0.0 }, move_type: 0, flags: 0, ground: TraceHit::None,
                water_level: 0, water_type: 0, teleport_time_seconds: 0.0, water_jump_direction: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
                ideal_pitch: 0.0, fix_angle: false, health: 100,
            }),
            arsenal: quake_contracts::movement::ArsenalState {
                provider: "q1-netquake".to_string(), active_weapon: None,
                state: quake_contracts::movement::WeaponState::Q1 { frame: 0, attack_finished_seconds: 0.0, source_weapon: 0 },
                ammo: Vec::new(),
            },
            animation: quake_contracts::movement::ActorAnimationState {
                provider: "q1-netquake".to_string(),
                state: quake_contracts::movement::AnimationState::Q1 { frame: 0, next_frame_seconds: 0.0 },
            },
            environment: quake_contracts::movement::MovementEnvironment {
                client_outputs: None, speed_multiplier: None, pose: None, health: 100,
                flight: false, haste: false, invulnerable: false, gravity_multiplier: 1.0,
            },
            bounds: Bounds { min: Vec3 { x: -16.0, y: -16.0, z: -24.0 }, max: Vec3 { x: 16.0, y: 16.0, z: 32.0 } },
            view_angles: Vec3 { x: 0.0, y: 0.0, z: 0.0 }, view_height: 22.0,
            view_offset: Vec3 { x: 0.0, y: 0.0, z: 22.0 }, contact: None, q3_arsenal: None,
        }
    }

    fn adapter(initial: MovementPredictionSnapshot) -> PresentationPredictionAdapter<'static> {
        let owner = create_identity_owner("pred");
        let movement = MovementPredictionOptions {
            movement_only: false,
            actor: owner.owned_actor(owner.actor(0, 0), "p".to_string()),
            seat: owner.seat(0),
            recipe: recipe(),
            profile: profile(),
            standing_bounds: Bounds { min: Vec3 { x: -16.0, y: -16.0, z: -24.0 }, max: Vec3 { x: 16.0, y: 16.0, z: 32.0 } },
            standing_view_height: 22.0,
        };
        let entities = PredictionSourceEntities { actor_at: &|_| None, number_of: &|_| None };
        create_presentation_movement_host(PresentationPredictionOptions {
            movement, initial, scene: &SCENE, is_brush: None, entities,
        }).unwrap()
    }

    #[test]
    fn barrel_names_cover_ts() {
        for name in PREDICTION_EXPORTS {
            assert!(!name.is_empty());
        }
        for name in [
            "MovementPredictionSnapshot", "MovementPredictionOptions", "MovementProbeOptions",
            "MovementPredictionResult", "PredictionCommand", "SelectedMovementPrediction",
            "copyPredictionSnapshot", "predictMovementCommand", "PresentationPredictionAdapter",
            "createPresentationMovementHost", "createSimulationPredictionHost",
            "presentationSourceCommand", "PresentationPredictionOptions", "q2PredictionSnapshot",
            "predictMovementSequence",
        ] {
            assert!(PREDICTION_EXPORTS.contains(&name), "missing {name}");
        }
    }

    #[test]
    fn barrel_status_names() {
        assert_eq!(PredictionStatus::Predicted.name(), "predicted");
        assert_eq!(PredictionStatus::HistoryExhausted.name(), "history-exhausted");
    }

    #[test]
    fn adapter_capture_validates_family() {
        let mut adapter = adapter(snapshot(10));
        assert_eq!(adapter.command_timing(), "provider");
        // A Q1 snapshot captures; a Q3-state snapshot (family
        // mismatch) is refused (`Cgame prediction snapshot changed
        // selected movement` in `presentation.ts` `capture`).
        adapter.capture(snapshot(11)).unwrap();
        let mut mismatched = snapshot(12);
        mismatched.state = quake_contracts::movement::MovementState::Q3(quake_contracts::movement::Q3MovementState {
            command_time_milliseconds: 192,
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
        assert!(adapter.capture(mismatched).is_err());
    }

    #[test]
    fn adapter_submit_and_move_step() {
        let owner = create_identity_owner("pred-submit");
        let actor = owner.actor(0, 0);
        let mut adapter = {
            let movement = MovementPredictionOptions {
                movement_only: false,
                actor: owner.owned_actor(actor.clone(), "p".to_string()),
                seat: owner.seat(0),
                recipe: recipe(),
                profile: profile(),
                standing_bounds: Bounds { min: Vec3 { x: -16.0, y: -16.0, z: -24.0 }, max: Vec3 { x: 16.0, y: 16.0, z: 32.0 } },
                standing_view_height: 22.0,
            };
            let entities = PredictionSourceEntities { actor_at: &|_| None, number_of: &|_| None };
            create_presentation_movement_host(PresentationPredictionOptions {
                movement, initial: snapshot(10), scene: &SCENE, is_brush: None, entities,
            }).unwrap()
        };
        let input = ActorCommand {
            actor: actor.clone(),
            source: quake_contracts::session::CommandSource::Bot { provider: "p".to_string() },
            sequence: 11.0,
            angle_space: None,
            command: quake_contracts::protocol::UserCommand::Q1Netquake(quake_contracts::protocol::Q1UserCommand {
                acknowledged_server_time_seconds: 0.0, view_angles: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
                forward_move: 320.0, side_move: 0.0, up_move: 0.0, buttons: 0.0, impulse: 0.0,
            }),
            arsenal: None,
        };
        let source = adapter.submit(&input, 176.0).unwrap();
        assert_eq!(source.server_time, 176);
        // The authoritative snapshot for the cgame time must be
        // captured before stepping (`seed` reads it by command
        // time in `presentation.ts`).
        adapter.capture(snapshot(11)).unwrap();
        let mut ps = quake_content::PlayerStateRecord::new("baseq3", 0, 2, 0);
        ps.command_time = 176;
        ps.client_num = 0;
        ps.origin = Vec3 { x: 1.0, y: 2.0, z: 3.0 };
        let bounds = adapter.move_player(&mut ps, &source).unwrap();
        assert_eq!(bounds, snapshot(10).bounds);
        adapter.update_view_angles(&mut ps, &source).unwrap();
    }
}
