// SPDX-License-Identifier: GPL-2.0-or-later
//! Shared QuakeWorld movement posture.
//! Port of `src/app/bootstrap/simulation/shared-quakeworld-movement.ts`
//! (`createSharedQuakeWorldMovement`): upstairs requests behave as
//! jump, and crouch requests keep their stance while the collision
//! shape clears. Physics reuses the existing QuakeWorld kernel
//! (`QuakeWorldStep`) from `quake-movement`; this module only layers
//! the shared posture, jump bit, and crouch animation on top.
//!
//! Host remainder: the TS provider merges caller `Q1MovementHooks`
//! (`shape`/`bodyShape` returning the live posture bounds,
//! `beforePhysics` re-running the posture per slice, `qwState` /
//! `sound` / `playerAction`) with the posture. Rust carries the
//! kernel-supported hooks (`link` / `isBsp` / `beforePhysics` /
//! `think` / `afterPhysics`) on `MovementContext` options and the
//! touch / weapon / animation / input effects on the
//! `MovementServices` seam, so callers needing them drive the kernel
//! directly. `shape` / `bodyShape`, per-slice dynamic height/shape,
//! and the unmodelled QW sound / player callbacks have no provider
//! seam here and stay host remainder; the initial posture
//! bounds/height below is the portable shared surface.
//! `publishPosture` rides the stored `publish_posture` callback,
//! invoked once with the initial posture when it changes.

use quake_contracts::identity::ProviderId;
use quake_contracts::math::Bounds;
use quake_contracts::movement::{
    AnimationStepInput, AnimationStepResult, LocomotionAnimation, MovementContinuation,
    MovementInputApplication, MovementProvider, MovementServices, MovementState,
    MovementTouchContact, QwMovementInput, QwMovementResult, WeaponStepInput, WeaponStepResult,
};
use quake_contracts::numeric::NumericOperations;
use quake_contracts::protocol::{QwUserCommand, UserCommand};
use quake_contracts::scene_trace::{SceneQueries, TraceShape};
use quake_movement::client_outputs::client_stance_command;
use quake_movement::context::{MovementContext, MovementOptions};
use quake_movement::q3_types::Q3Postures;
use quake_movement::quakeworld::QuakeWorldStep;

fn movement_bounds(previous: &Bounds, requested: &Bounds, clear: bool) -> Bounds {
    let expands = requested.min.x < previous.min.x
        || requested.min.y < previous.min.y
        || requested.min.z < previous.min.z
        || requested.max.x > previous.max.x
        || requested.max.y > previous.max.y
        || requested.max.z > previous.max.z;
    if expands && !clear {
        *previous
    } else {
        *requested
    }
}

fn shared_quakeworld_posture_core(
    client_outputs: Option<&quake_contracts::mod_client_outputs::ModClientMovementOutputs>,
    _state_pos: i32,
    command: &QwUserCommand,
    flight: bool,
    _health: f64,
    current_bounds: Bounds,
    standing_bounds: Bounds,
    postures: &Q3Postures,
    is_free: &dyn Fn(Bounds) -> bool,
) -> (UserCommand, Option<Bounds>, Option<f32>, bool) {
    let mut cmd = UserCommand::Q1Quakeworld(command.clone());
    if command.up_move > 0.0 {
        if let UserCommand::Q1Quakeworld(c) = &mut cmd {
            c.buttons = (c.buttons as i32 | 2) as f64;
        }
    }
    let crouched_initial = current_bounds.max.z < standing_bounds.max.z;
    // `clientStanceCommand` in shared-quakeworld-movement.ts: the
    // crouch decision reads the stance-projected upMove.
    let stance = client_outputs.and_then(|outputs| outputs.stance);
    let effective_up_move =
        match client_stance_command(&UserCommand::Q1Quakeworld(command.clone()), stance) {
            Ok(UserCommand::Q1Quakeworld(effective)) => effective.up_move,
            Ok(_) => panic!("Client stance changed movement dialect"),
            Err(error) => panic!("{error}"),
        };
    let mut requested = !flight && effective_up_move < 0.0;
    if !requested && crouched_initial {
        // `is_free` stands in for the source clearance trace:
        // requested unless the standing hull is already blocked.
        requested = !is_free(standing_bounds);
    }
    // The TS provider applies this posture regardless of client
    // outputs: stance/crouch derive from the requested upMove and the
    // `bodyBounds` override is optional, and health only routes the
    // dead/spectator/pose delegate above. Flight only suppresses the
    // crouch request (handled in `requested`), never the posture.
    let desired = client_outputs
        .and_then(|outputs| outputs.body_bounds)
        .unwrap_or({
            if requested {
                postures.crouched.bounds
            } else {
                standing_bounds
            }
        });
    // `movementBounds` in shared-quakeworld-movement.ts: keep the
    // requested stance unless the expansion was blocked, in which
    // case the stance reverts to the incoming hull.
    let mut crouched = requested;
    let next = movement_bounds(&current_bounds, &desired, (is_free)(desired));
    if next != desired {
        crouched = crouched_initial;
    }
    let view_height = if crouched {
        Some(postures.crouched.view_height as f32)
    } else {
        Some(postures.standing_view_height as f32)
    };
    (cmd, Some(next), view_height, crouched)
}

pub fn shared_quakeworld_posture(
    client_outputs: Option<&quake_contracts::mod_client_outputs::ModClientMovementOutputs>,
    _state_pos: i32,
    command: &QwUserCommand,
    flight: bool,
    health: f64,
    current_bounds: Bounds,
    standing_bounds: Bounds,
    postures: &Q3Postures,
    is_free: &dyn Fn(Bounds) -> bool,
) -> (UserCommand, Option<Bounds>, Option<f32>) {
    let (command, bounds, height, _crouched) = shared_quakeworld_posture_core(
        client_outputs,
        _state_pos,
        command,
        flight,
        health,
        current_bounds,
        standing_bounds,
        postures,
        is_free,
    );
    // This helper keeps the portable-surface `None = no posture`
    // contract: without client outputs (or while dead/flight) it
    // reports no posture layer. The provider path uses the core
    // directly and stays faithful to the TS provider, which posts
    // the posture in those states too.
    if client_outputs.is_none() || health <= 0.0 || flight {
        return (command, None, None);
    }
    (command, bounds, height)
}

pub struct SharedQuakeWorldMovement {
    pub id: ProviderId,
    pub standing_bounds: Bounds,
    pub postures: Q3Postures,
    /// `Q1MovementOptions.viewHeight`: the starting height the TS
    /// provider observes before the first posture overwrites it and
    /// the height the peeled-off QuakeWorld delegate keeps.
    pub view_height: Option<f32>,
    /// `publishPosture` in `createSharedQuakeWorldMovement`: invoked
    /// with the posture bounds and height when the posture changes.
    pub publish_posture: Option<Box<dyn Fn(Bounds, f32)>>,
}

/// `createSharedQuakeWorldMovement` in
/// `src/app/bootstrap/simulation/shared-quakeworld-movement.ts`.
/// `view_height` is `Q1MovementOptions.viewHeight`; the remaining
/// `Q1MovementOptions` scalars are consumed by the kernel and ride
/// `MovementContext` options when the host drives the kernel
/// directly, while the `Q1MovementHooks` merge (`shape` /
/// `bodyShape` / `beforePhysics` / `qwState` / `sound` /
/// `playerAction`) has no provider seam here and stays host
/// remainder, as documented at the top of this module.
pub fn create_shared_quakeworld_movement(
    id: ProviderId,
    view_height: Option<f32>,
    standing_bounds: Bounds,
    postures: Q3Postures,
    publish_posture: Option<Box<dyn Fn(Bounds, f32)>>,
) -> Box<dyn MovementProvider> {
    Box::new(SharedQuakeWorldMovement {
        id,
        standing_bounds,
        postures,
        view_height,
        publish_posture,
    })
}

/// `animationStep` wrapper in `createSharedQuakeWorldMovement`:
/// forces the crouch locomotion while the shared posture is
/// crouched, over an otherwise pass-through `MovementServices`.
struct CrouchAnimationServices<'a> {
    inner: &'a dyn MovementServices,
    crouched: std::cell::Cell<bool>,
}

impl MovementServices for CrouchAnimationServices<'_> {
    fn input_application(&self) -> Option<&MovementInputApplication> {
        self.inner.input_application()
    }

    fn scene(&self) -> &dyn SceneQueries {
        self.inner.scene()
    }

    fn numeric(&self) -> &dyn NumericOperations {
        self.inner.numeric()
    }

    fn touch(&self, contact: &MovementTouchContact, state: &MovementState) -> MovementContinuation {
        self.inner.touch(contact, state)
    }

    fn weapon_step(&self, input: &WeaponStepInput, state: &MovementState) -> WeaponStepResult {
        self.inner.weapon_step(input, state)
    }

    fn animation_step(&self, input: &AnimationStepInput) -> AnimationStepResult {
        if !self.crouched.get() {
            return self.inner.animation_step(input);
        }
        self.inner.animation_step(&AnimationStepInput {
            actor: input.actor.clone(),
            frame: input.frame.clone(),
            animation: input.animation.clone(),
            locomotion: LocomotionAnimation::Crouch,
            backwards: input.backwards,
            force: input.force,
        })
    }
}

impl MovementProvider for SharedQuakeWorldMovement {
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
        // `createSharedQuakeWorldMovement` delegates to the plain
        // QuakeWorld provider for pose / dead / spectator inputs.
        if input.fields.environment.pose.is_some() || input.state.dead || input.state.spectator != 0
        {
            let delegate_height = input
                .fields
                .environment
                .pose
                .as_ref()
                .map(|pose| pose.view_height)
                .unwrap_or_else(|| self.view_height.unwrap_or(22.0));
            let context = MovementContext::new(
                services,
                input.fields.actor.clone(),
                input.fields.environment.clone(),
                input.fields.shape.clone(),
                input.fields.current_bounds,
                input.state.spectator,
                MovementOptions {
                    view_height: Some(delegate_height),
                    ..Default::default()
                },
            );
            let mut step = QuakeWorldStep::new(context, input)
                .expect("QuakeWorld movement requires a QuakeWorld frame clock");
            return step
                .run(input, delegate_height)
                .expect("QuakeWorld movement produced an invalid command slice");
        }
        let origin = input.state.origin;
        // `currentBounds ?? (shape.kind === "point" ? standingBounds : shape.bounds)`.
        let current = input.fields.current_bounds.unwrap_or({
            match &input.fields.shape {
                TraceShape::Point => self.standing_bounds,
                TraceShape::Box { bounds } | TraceShape::Capsule { bounds } => *bounds,
            }
        });
        let (command, posture_bounds, view_height_from_posture, crouched) =
            shared_quakeworld_posture_core(
                input.fields.environment.client_outputs.as_ref(),
                0,
                &input.command,
                input.fields.environment.flight,
                input.fields.environment.health as f64,
                current,
                self.standing_bounds,
                &self.postures,
                &|desired| {
                    let trace = services
                        .scene()
                        .trace(&quake_contracts::scene_trace::TraceQuery {
                            start: origin,
                            end: origin,
                            shape: match input.fields.shape.clone() {
                                TraceShape::Capsule { .. } => {
                                    TraceShape::Capsule { bounds: desired }
                                }
                                _ => TraceShape::Box { bounds: desired },
                            },
                            target: quake_contracts::scene_trace::QueryTarget::World,
                            policy: quake_contracts::scene_trace::TracePolicy::Q1 {
                                movement: quake_contracts::scene_trace::Q1MoveKind::Normal,
                                hull: None,
                                derived: false,
                            },
                            pass_actor: Some(input.fields.actor.id().clone()),
                        });
                    !trace.fields().start_solid && !trace.fields().all_solid
                },
            );
        let UserCommand::Q1Quakeworld(command) = command else {
            panic!("Client stance changed movement dialect");
        };
        let mut updated = input.clone();
        updated.command = command;
        let active_bounds = posture_bounds.unwrap_or(current);
        updated.fields.current_bounds = Some(active_bounds);
        updated.fields.shape = match updated.fields.shape.clone() {
            TraceShape::Capsule { .. } => TraceShape::Capsule {
                bounds: active_bounds,
            },
            _ => TraceShape::Box {
                bounds: active_bounds,
            },
        };
        let height = view_height_from_posture.unwrap_or(self.postures.standing_view_height as f32);
        // `publishPosture` fires on the first posture evaluation.
        if let (Some(bounds_for_publish), Some(height_for_publish)) =
            (posture_bounds, view_height_from_posture)
        {
            if let Some(publish) = &self.publish_posture {
                (*publish)(bounds_for_publish, height_for_publish);
            }
        }
        let wrapped = CrouchAnimationServices {
            inner: services,
            crouched: std::cell::Cell::new(crouched),
        };
        let context = MovementContext::new(
            &wrapped,
            updated.fields.actor.clone(),
            updated.fields.environment.clone(),
            updated.fields.shape.clone(),
            Some(active_bounds),
            updated.state.spectator,
            MovementOptions {
                view_height: Some(height),
                ..Default::default()
            },
        );
        let mut step = QuakeWorldStep::new(context, &updated)
            .expect("QuakeWorld movement requires a QuakeWorld frame clock");
        step.run(&updated, height)
            .expect("QuakeWorld movement produced an invalid command slice")
    }
}
