// NEEDS-LIB-REGISTRATION
// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 live movement factories over the existing kernels.
//! Port of `createQ1MonsterMovement` in
//! `src/movement/q1/monsters.ts`, `moveNetQuake` (+ `prepareNetQuake` /
//! `physicsNetQuake`) in `src/movement/q1/netquake.ts`, and
//! `moveQuakeWorld` in `src/movement/q1/quakeworld.ts`, plus the
//! `createQ1MovementProvider` / `createQwMovementProvider` provider
//! factories in the same files.
//!
//! The physics kernels live in [`crate::netquake::NetQuakeStep`],
//! [`crate::quakeworld::QuakeWorldStep`], and
//! [`crate::q1_monster_decisions`]; this module only wires them into
//! the live entry points the host calls: [`move_net_quake`],
//! [`prepare_net_quake`], [`physics_net_quake`], [`move_quake_world`],
//! the [`MovementProvider`] factories [`create_q1_movement_provider`] /
//! [`create_qw_movement_provider`], and the [`Q1MonsterMovement`]
//! wrapper behind [`create_q1_monster_movement`].
//!
//! Lifecycle-hook options use [`MovementOptions::default`]: the
//! sound/extension hooks and the per-slice body-shape updates ride
//! the [`MovementServices`] seam the host implements, and callers
//! needing them construct [`MovementContext`] directly. The
//! authoritative input-application wrap follows the TS drivers:
//! NetQuake runs `begin` → prepare → physics → `end` once per call,
//! QuakeWorld runs it once per command slice.

use crate::context::{LifecyclePhase, MovementContext, MovementOptions};
use crate::netquake::{self, NetQuakeStep};
use crate::quakeworld::QuakeWorldStep;
use quake_contracts::identity::ProviderId;
use quake_contracts::movement::{
    MovementContinuation, MovementOutcome, MovementProvider, MovementServices, MovementState,
    Q1MovementInput, Q1MovementResult, Q1MovementState, QwMovementInput, QwMovementResult,
};
use quake_contracts::protocol::UserCommand;
use quake_contracts::time::{ClockProfile, SourceTime};

fn actor_removed_q1(
    input: &Q1MovementInput,
    effects: Vec<quake_contracts::movement::OrderedMovementEffect>,
) -> Q1MovementResult {
    MovementOutcome::ActorRemoved {
        actor: input.fields.actor.id().clone(),
        command_sequence: input.fields.command_sequence,
        effects,
    }
}

fn actor_removed_qw(
    input: &QwMovementInput,
    effects: Vec<quake_contracts::movement::OrderedMovementEffect>,
) -> QwMovementResult {
    MovementOutcome::ActorRemoved {
        actor: input.fields.actor.id().clone(),
        command_sequence: input.fields.command_sequence,
        effects,
    }
}

/// View height (`MovementContext.viewHeight` in
/// `src/movement/q1/common.ts`): pose height, else 22.
fn view_height(input: &QwMovementInput) -> f32 {
    input
        .fields
        .environment
        .pose
        .as_ref()
        .map(|pose| pose.view_height)
        .unwrap_or(22.0)
}

fn netquake_context<'a>(
    input: &Q1MovementInput,
    services: &'a dyn MovementServices,
) -> MovementContext<'a> {
    MovementContext::new(
        services,
        input.fields.actor.clone(),
        input.fields.environment.clone(),
        input.fields.shape.clone(),
        input.fields.current_bounds,
        input.state.move_type,
        MovementOptions::default(),
    )
}

fn quakeworld_context<'a>(
    input: &QwMovementInput,
    services: &'a dyn MovementServices,
) -> MovementContext<'a> {
    MovementContext::new(
        services,
        input.fields.actor.clone(),
        input.fields.environment.clone(),
        input.fields.shape.clone(),
        input.fields.current_bounds,
        input.state.spectator,
        MovementOptions::default(),
    )
}

/// `prepareNetQuake` in `src/movement/q1/netquake.ts`.
pub fn prepare_net_quake(
    input: &Q1MovementInput,
    services: &dyn MovementServices,
) -> Result<Q1MovementState, String> {
    let time_seconds = netquake::source_seconds(&input.fields.frame.time);
    let context = netquake_context(input, services);
    let mut step = NetQuakeStep::new(context, input, time_seconds)?;
    step.prepare(input)
}

/// `physicsNetQuake` in `src/movement/q1/netquake.ts`. `input.state`
/// must already be the prepared state (the sound hook for the splash
/// and step-impact sounds needs a host audio service and stays
/// host-only).
pub fn physics_net_quake(
    input: &Q1MovementInput,
    services: &dyn MovementServices,
) -> Result<Q1MovementResult, String> {
    let time_seconds = netquake::source_seconds(&input.fields.frame.time);
    let context = netquake_context(input, services);
    let mut step = NetQuakeStep::new(context, input, time_seconds)?;
    step.physics_step(input, &input.command, &mut || {})
}

/// `moveNetQuake` in `src/movement/q1/netquake.ts`.
pub fn move_net_quake(
    input: &Q1MovementInput,
    services: &dyn MovementServices,
) -> Result<Q1MovementResult, String> {
    let application = if input.fields.prediction {
        None
    } else {
        services.input_application()
    };
    let Some(application) = application else {
        let prepared = prepare_net_quake(input, services)?;
        let mut current = input.clone();
        current.state = prepared;
        return physics_net_quake(&current, services);
    };
    let begin_state = MovementState::Q1Netquake(input.state.clone());
    let continuation = (application.begin)(
        UserCommand::Q1Netquake(input.command.clone()),
        &input.fields.frame,
        &begin_state,
    );
    let (state, command) = match continuation {
        quake_contracts::movement::MovementInputContinuation::ActorRemoved => {
            // TS `moveNetQuake` (netquake.ts:661-664) still closes the
            // application with the input state; the actor-removed result
            // wins either way and carries empty effects.
            let _ = (application.end)(&MovementState::Q1Netquake(input.state.clone()), false, None);
            return Ok(actor_removed_q1(input, Vec::new()));
        }
        quake_contracts::movement::MovementInputContinuation::Continue { state, command } => {
            (state, command)
        }
    };
    let end_on_error = |state: &Q1MovementState| {
        let _ = (application.end)(&MovementState::Q1Netquake(state.clone()), true, None);
    };
    let MovementState::Q1Netquake(next_state) = state else {
        // TS catches the dialect throw and ends the application with the
        // input state (the pre-`begin` state; rebinding happens after).
        end_on_error(&input.state);
        return Err("Input output changed NetQuake dialect".to_string());
    };
    let UserCommand::Q1Netquake(next_command) = command else {
        end_on_error(&input.state);
        return Err("Input output changed NetQuake dialect".to_string());
    };
    let mut current = input.clone();
    current.state = next_state;
    current.command = next_command;
    let prepared = match prepare_net_quake(&current, services) {
        Ok(prepared) => prepared,
        Err(error) => {
            end_on_error(&current.state);
            return Err(error);
        }
    };
    // Pre-prepare state stays in `current` for the error/end paths:
    // TS builds the physics input as `{...current, state: prepare(...)}`
    // without rebinding, so those paths end with the `begin` state.
    let mut physics_input = current.clone();
    physics_input.state = prepared;
    let result = match physics_net_quake(&physics_input, services) {
        Ok(result) => result,
        Err(error) => {
            end_on_error(&current.state);
            return Err(error);
        }
    };
    let end_state = match &result {
        MovementOutcome::Active { state, .. } => MovementState::Q1Netquake(state.clone()),
        MovementOutcome::ActorRemoved { .. } => MovementState::Q1Netquake(current.state.clone()),
    };
    let after = (application.end)(&end_state, false, None);
    if matches!(after, MovementContinuation::ActorRemoved) {
        let effects = match &result {
            MovementOutcome::Active { fields, .. } => fields.effects.clone(),
            MovementOutcome::ActorRemoved { effects, .. } => effects.clone(),
        };
        return Ok(actor_removed_q1(input, effects));
    }
    let MovementContinuation::Continue { state: after_state } = after else {
        return Err("Input completion changed NetQuake dialect".to_string());
    };
    match result {
        MovementOutcome::Active { fields, .. } => {
            let MovementState::Q1Netquake(after_netquake) = after_state else {
                return Err("Input completion changed NetQuake dialect".to_string());
            };
            Ok(MovementOutcome::Active {
                fields,
                state: after_netquake,
            })
        }
        MovementOutcome::ActorRemoved { effects, .. } => Ok(actor_removed_q1(input, effects)),
    }
}

/// `moveQuakeWorld` in `src/movement/q1/quakeworld.ts`: the
/// command-sliced driver over `step_physics` with the authoritative
/// input-application wrap per slice (`step` in the TS driver).
pub fn move_quake_world(
    input: &QwMovementInput,
    services: &dyn MovementServices,
) -> Result<QwMovementResult, String> {
    let milliseconds = input.command.milliseconds;
    if !milliseconds.is_finite()
        || milliseconds != milliseconds.trunc()
        || !(0.0..=255.0).contains(&milliseconds)
    {
        return Err("QuakeWorld command milliseconds must fit its source byte".to_string());
    }
    let ClockProfile::Q1Quakeworld {
        maximum_command_milliseconds,
    } = input.profile.fields.clock
    else {
        return Err("QuakeWorld movement needs a QuakeWorld command clock".to_string());
    };
    let slices = crate::q1_quakeworld_decisions::command_slices(
        milliseconds as i32,
        maximum_command_milliseconds as i32,
    )?;
    let height = view_height(input);
    let context = quakeworld_context(input, services);
    let mut step = QuakeWorldStep::new(context, input)?;
    let application = if input.fields.prediction {
        None
    } else {
        services.input_application()
    };
    for slice in slices {
        if step.context.removed {
            break;
        }
        let mut slice_command = input.command.clone();
        slice_command.milliseconds = slice.milliseconds as f64;
        if slice.impulse_cleared {
            slice_command.impulse = 0.0;
        }
        if let Some(application) = application {
            let mut frame = input.fields.frame.clone();
            frame.elapsed = SourceTime::Milliseconds(slice.milliseconds as f64);
            let begin_state = MovementState::Q1Quakeworld(step.state.clone());
            match (application.begin)(
                UserCommand::Q1Quakeworld(slice_command.clone()),
                &frame,
                &begin_state,
            ) {
                quake_contracts::movement::MovementInputContinuation::ActorRemoved => {
                    step.context.removed = true;
                    // TS `step` (quakeworld.ts:387-389) still closes the
                    // application with the unchanged state below.
                    let end_state = MovementState::Q1Quakeworld(step.state.clone());
                    match (application.end)(&end_state, false, None) {
                        MovementContinuation::ActorRemoved => {
                            step.context.removed = true;
                        }
                        MovementContinuation::Continue { state: after_state } => {
                            let MovementState::Q1Quakeworld(after_quakeworld) = after_state else {
                                return Err(
                                    "Input completion changed QuakeWorld dialect".to_string()
                                );
                            };
                            step.state = after_quakeworld;
                        }
                    }
                }
                quake_contracts::movement::MovementInputContinuation::Continue {
                    state,
                    command,
                } => {
                    let MovementState::Q1Quakeworld(next_state) = state else {
                        // TS catches the dialect throw and ends the
                        // application with the pre-slice state first.
                        let end_state = MovementState::Q1Quakeworld(step.state.clone());
                        let _ = (application.end)(&end_state, true, None);
                        return Err("Input output changed command dialect".to_string());
                    };
                    let UserCommand::Q1Quakeworld(next_command) = command else {
                        let end_state = MovementState::Q1Quakeworld(step.state.clone());
                        let _ = (application.end)(&end_state, true, None);
                        return Err("Input output changed command dialect".to_string());
                    };
                    step.state = next_state;
                    step.step_physics(input, next_command, height);
                    // TS calls `end` unconditionally after `stepPhysics`,
                    // even when the slice made the actor removed.
                    let end_state = MovementState::Q1Quakeworld(step.state.clone());
                    match (application.end)(&end_state, false, None) {
                        MovementContinuation::ActorRemoved => {
                            step.context.removed = true;
                        }
                        MovementContinuation::Continue { state: after_state } => {
                            let MovementState::Q1Quakeworld(after_quakeworld) = after_state else {
                                return Err(
                                    "Input completion changed QuakeWorld dialect".to_string()
                                );
                            };
                            step.state = after_quakeworld;
                        }
                    }
                }
            }
        } else {
            step.step_physics(input, slice_command, height);
        }
        step.context.substep += 1;
    }
    let after = step.context.lifecycle(
        MovementState::Q1Quakeworld(step.state.clone()),
        LifecyclePhase::AfterPhysics,
    );
    let MovementState::Q1Quakeworld(after_quakeworld) = after else {
        return Err("QuakeWorld lifecycle changed movement dialect".to_string());
    };
    step.state = after_quakeworld;
    if step.context.removed {
        return Ok(actor_removed_qw(input, step.context.effects.clone()));
    }
    step.finish(input, step.state.angles, step.state.ground.clone(), height)
}

// ---------------------------------------------------------------------------
// Live providers (`createQ1MovementProvider` / `createQwMovementProvider`).
// ---------------------------------------------------------------------------

/// Live NetQuake provider (`createQ1MovementProvider` in
/// `src/movement/q1/netquake.ts`).
#[derive(Debug)]
pub struct NetquakeMovementProvider {
    pub id: ProviderId,
}

impl MovementProvider for NetquakeMovementProvider {
    fn kind(&self) -> &'static str {
        "q1-netquake"
    }

    fn id(&self) -> &ProviderId {
        &self.id
    }

    fn move_q1(
        &self,
        input: &Q1MovementInput,
        services: &dyn MovementServices,
    ) -> Q1MovementResult {
        move_net_quake(input, services)
            .unwrap_or_else(|error| panic!("NetQuake move failed: {error}"))
    }
}

/// Live QuakeWorld provider (`createQwMovementProvider` in
/// `src/movement/q1/quakeworld.ts`).
#[derive(Debug)]
pub struct QuakeworldMovementProvider {
    pub id: ProviderId,
}

impl MovementProvider for QuakeworldMovementProvider {
    fn kind(&self) -> &'static str {
        "q1-quakeworld"
    }

    fn id(&self) -> &ProviderId {
        &self.id
    }

    fn move_qw(
        &self,
        input: &QwMovementInput,
        services: &dyn MovementServices,
    ) -> QwMovementResult {
        move_quake_world(input, services)
            .unwrap_or_else(|error| panic!("QuakeWorld move failed: {error}"))
    }
}

/// `createQ1MovementProvider` in `src/movement/q1/netquake.ts`.
pub fn create_q1_movement_provider(id: ProviderId) -> Box<dyn MovementProvider> {
    Box::new(NetquakeMovementProvider { id })
}

/// `createQwMovementProvider` in `src/movement/q1/quakeworld.ts`.
pub fn create_qw_movement_provider(id: ProviderId) -> Box<dyn MovementProvider> {
    Box::new(QuakeworldMovementProvider { id })
}

// ---------------------------------------------------------------------------
// Monster movement factory (`createQ1MonsterMovement` in
// `src/movement/q1/monsters.ts`): the live wrapper over the
// [`crate::q1_monster_decisions`] kernels behind the host's
// [`crate::q1_monster_decisions::MonsterServices`] seam.
// ---------------------------------------------------------------------------

/// `Q1MonsterMovement` in `src/movement/q1/monsters.ts`.
pub struct Q1MonsterMovement<S> {
    services: S,
}

impl<S: crate::q1_monster_decisions::MonsterServices> Q1MonsterMovement<S> {
    /// `new Q1MonsterMovement(services)` (`MovementMath` is the
    /// numeric kernel the host supplies through the services seam).
    pub fn new(services: S) -> Self {
        Q1MonsterMovement { services }
    }

    /// Borrow the host services.
    pub fn services(&mut self) -> &mut S {
        &mut self.services
    }

    /// `changeYaw` (`PF_changeyaw`).
    pub fn change_yaw(&mut self, actor: &str) -> Option<()> {
        crate::q1_monster_decisions::change_yaw(&mut self.services, actor)
    }

    /// `checkBottom`.
    pub fn check_bottom(&mut self, actor: &str) -> bool {
        crate::q1_monster_decisions::check_bottom(&mut self.services, actor)
    }

    /// `moveStep`.
    pub fn move_step(&mut self, actor: &str, movement: [f64; 3], relink: bool) -> bool {
        crate::q1_monster_decisions::move_step(&mut self.services, actor, movement, relink)
    }

    /// `stepDirection`.
    pub fn step_direction(&mut self, actor: &str, yaw: f64, distance: f64) -> bool {
        crate::q1_monster_decisions::step_direction(&mut self.services, actor, yaw, distance)
    }

    /// `walkMove` (`PF_walkmove`).
    pub fn walk_move(&mut self, actor: &str, yaw: f64, distance: f64) -> bool {
        crate::q1_monster_decisions::walk_move(&mut self.services, actor, yaw, distance)
    }

    /// `closeEnough`.
    pub fn close_enough(&mut self, actor: &str, goal: &str, distance: f64) -> bool {
        let (Some(self_state), Some(target)) =
            (self.services.read(actor), self.services.read_target(goal))
        else {
            return false;
        };
        crate::q1_monster_decisions::close_enough(
            &self_state.absolute_bounds,
            &target.absolute_bounds,
            distance,
        )
    }

    /// `newChaseDirection`.
    pub fn new_chase_direction(&mut self, actor: &str, goal: &str, distance: f64) {
        crate::q1_monster_decisions::new_chase_direction(&mut self.services, actor, goal, distance)
    }

    /// `moveToGoal` (range mode; `contact = true` is contact mode).
    pub fn move_to_goal(&mut self, actor: &str, goal: &str, distance: f64, contact: bool) {
        crate::q1_monster_decisions::move_to_goal(
            &mut self.services,
            actor,
            goal,
            distance,
            contact,
        )
    }
}

/// `createQ1MonsterMovement` in `src/movement/q1/monsters.ts`.
pub fn create_q1_monster_movement<S: crate::q1_monster_decisions::MonsterServices>(
    services: S,
) -> Q1MonsterMovement<S> {
    Q1MonsterMovement::new(services)
}
