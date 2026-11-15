// SPDX-License-Identifier: GPL-2.0-or-later
//! Shared QuakeWorld movement posture.
//! Port of `src/app/bootstrap/simulation/shared-quakeworld-movement.ts`:
//! upstairs requests behave as jump, and crouch requests keep
//! their stance while the collision shape clears.

use quake_contracts::identity::ProviderId;
use quake_contracts::math::Bounds;
use quake_contracts::movement::{MovementProvider, QwMovementInput, QwMovementResult};
use quake_contracts::protocol::{QwUserCommand, UserCommand};
use quake_contracts::scene_trace::TraceShape;
use quake_movement::context::{MovementContext, MovementOptions};
use quake_movement::quakeworld::QuakeWorldStep;
use quake_movement::q3_types::Q3Postures;

fn movement_bounds(previous: &Bounds, requested: &Bounds, clear: bool) -> Bounds {
    let expands = requested.min.x < previous.min.x
        || requested.min.y < previous.min.y
        || requested.min.z < previous.min.z
        || requested.max.x > previous.max.x
        || requested.max.y > previous.max.y
        || requested.max.z > previous.max.z;
    if expands && !clear {
        previous.clone()
    } else {
        requested.clone()
    }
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
    let mut cmd = UserCommand::Q1Quakeworld(command.clone());
    if command.up_move > 0.0 {
        if let UserCommand::Q1Quakeworld(c) = &mut cmd {
            c.buttons = (c.buttons as i32 | 2) as f64;
        }
    }
    let mut crouched = current_bounds.max.z < standing_bounds.max.z;
    let mut requested = !flight && command.up_move < 0.0;
    if !requested && crouched {
        // `is_free` stands in for the source clearance trace:
        // requested unless the standing hull is already blocked.
        requested = !is_free(standing_bounds.clone());
    }
    if client_outputs.is_none() || health <= 0.0 || flight {
        return (cmd, None, None);
    }
    let client_outputs = client_outputs.unwrap();
    let desired = client_outputs
        .body_bounds
        .clone()
        .unwrap_or_else(|| {
            if requested {
                postures.crouched.bounds.clone()
            } else {
                standing_bounds.clone()
            }
        });
    crouched = requested;
    let next = movement_bounds(&current_bounds, &desired, (is_free)(desired.clone()));
    crouched = next.max.z < standing_bounds.max.z;
    let view_height = if crouched {
        Some(postures.crouched.view_height as f32)
    } else {
        Some(postures.standing_view_height as f32)
    };
    (cmd, Some(next), view_height)
}

pub struct SharedQuakeWorldMovement {
    pub id: ProviderId,
    pub standing_bounds: Bounds,
    pub postures: Q3Postures,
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
        services: &dyn quake_contracts::movement::MovementServices,
    ) -> QwMovementResult {
        let origin = input.state.origin;
        let current = input
            .fields
            .current_bounds
            .clone()
            .unwrap_or(self.standing_bounds.clone());
        let (command, posture_bounds, view_height) = shared_quakeworld_posture(
            input.fields.environment.client_outputs.as_ref(),
            0,
            &input.command,
            input.fields.environment.flight,
            input.fields.environment.health as f64,
            current.clone(),
            self.standing_bounds.clone(),
            &self.postures,
            &|desired| {
                let trace = services.scene().trace(&quake_contracts::scene_trace::TraceQuery {
                    start: origin,
                    end: origin,
                    shape: match input.fields.shape.clone() {
                        TraceShape::Capsule { .. } => TraceShape::Capsule { bounds: desired.clone() },
                        _ => TraceShape::Box { bounds: desired.clone() },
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
            panic!("Shared QuakeWorld posture changed movement dialect");
        };
        let mut updated = input.clone();
        updated.command = command;
        let active_bounds = posture_bounds.unwrap_or(current);
        updated.fields.current_bounds = Some(active_bounds.clone());
        updated.fields.shape = match updated.fields.shape.clone() {
            TraceShape::Capsule { .. } => TraceShape::Capsule { bounds: active_bounds.clone() },
            _ => TraceShape::Box { bounds: active_bounds.clone() },
        };
        let height = view_height.unwrap_or(self.postures.standing_view_height as f32);
        let context = MovementContext::new(
            services,
            input.fields.actor.clone(),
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

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::math::vec3;
    use quake_movement::q3_types::Posture;

    fn standing_bounds() -> Bounds {
        Bounds {
            min: vec3(-8.0, -8.0, -24.0),
            max: vec3(8.0, 8.0, 24.0),
        }
    }

    fn postures() -> Q3Postures {
        Q3Postures {
            standing_view_height: 26,
            crouched: Posture {
                bounds: Bounds {
                    min: vec3(-8.0, -8.0, -12.0),
                    max: vec3(8.0, 8.0, 12.0),
                },
                view_height: 14,
            },
            dead: Posture {
                bounds: standing_bounds(),
                view_height: 26,
            },
            invulnerability_expanded: standing_bounds(),
        }
    }

    #[test]
    fn posture_requests() {
        let bounds = standing_bounds();
        let (cmd, next, height) = shared_quakeworld_posture(
            None,
            0,
            &QwUserCommand {
                buttons: 0.0,
                up_move: 1.0,
                milliseconds: 0.0,
                angles: vec3(0.0, 0.0, 0.0),
                forward_move: 0.0,
                side_move: 0.0,
                impulse: 0.0,
            },
            false,
            100.0,
            bounds.clone(),
            standing_bounds(),
            &postures(),
            &|_| true,
        );
        if let UserCommand::Q1Quakeworld(c) = cmd {
            assert_eq!(c.buttons, 2.0);
        } else {
            panic!();
        }
        assert!(next.is_none());
        assert!(height.is_none());
    }
}
