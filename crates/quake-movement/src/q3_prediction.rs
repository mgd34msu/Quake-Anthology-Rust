// NEEDS-LIB-REGISTRATION
// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 predicted-actor stepping and snapshot interpolation.
//! Port of `src/movement/q3/prediction.ts`: `Q3PredictionRuntime`
//! (`predict`, `interpolate`, predicted-actor replay) plus the
//! `Q3PredictedActor` / `Q3PredictionSnapshot` / `Q3PredictionFrame` /
//! `Q3PredictionTriggers` / `Q3PredictionHost` types. The kernels
//! (`Q3CommandHistory`, `interpolate_vector`, `update_q3_prediction_view`)
//! live in their own modules and are reused here.

use quake_contracts::math::{Bounds, Vec3};
use quake_contracts::movement::{
    ActorAnimationState, ArsenalState, MovementServices, OrderedMovementEffect, Q3MovementInput,
    Q3MovementState,
};
use quake_contracts::protocol::Q3UserCommand;
use quake_contracts::scene_trace::TraceHit;
use quake_core::math::{add3, length3, lerp_angle_rule, scale3, sub3, LerpAngleRule};

use crate::q3_prediction_interp::{
    clamp_movement_milliseconds, in_command_window, interpolate_bob_cycle, interpolate_vector,
    interpolation_fraction, is_backup_exceeded, round_up_fixed_time,
};
use crate::q3_prediction_view::update_q3_prediction_view;

/// `MoveFlags.FOLLOW` (src/movement/q3/constants.ts).
pub const MOVE_FLAG_FOLLOW: i32 = 4096;

/// Source command shape: zeroed CMD_BACKUP ring behind `CL_GetUserCmd`.
pub trait Q3CommandSource {
    fn current_number(&self) -> i64;
    fn read(&self, number: i64) -> Option<Q3UserCommand>;
}

impl Q3CommandSource for crate::q3_history::Q3CommandHistory {
    fn current_number(&self) -> i64 {
        crate::q3_history::Q3CommandHistory::current_number(self)
    }
    fn read(&self, number: i64) -> Option<Q3UserCommand> {
        // `Q3CommandHistory::read` takes f64; convert.
        crate::q3_history::Q3CommandHistory::read(self, number as f64).unwrap_or_default()
    }
}

/// Movement, weapon/ammo and animation rewind together; the host restores
/// other owner state.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3PredictedActor {
    pub movement: Q3MovementState,
    pub arsenal: ArsenalState,
    pub animation: ActorAnimationState,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Q3PredictionSnapshot {
    pub server_time_milliseconds: i32,
    pub actor: Q3PredictedActor,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Q3PredictionSettings {
    pub demo_playback: bool,
    pub no_predict: bool,
    pub synchronous_clients: bool,
    pub fixed: bool,
    pub movement_milliseconds: i32,
    pub error_decay_integer: i32,
    pub error_decay_value: f32,
    pub show_miss: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Q3PredictionFrame {
    pub time_milliseconds: i32,
    pub previous_time_milliseconds: i32,
    pub snapshot: Q3PredictionSnapshot,
    pub next_snapshot: Option<Q3PredictionSnapshot>,
    pub next_frame_teleport: bool,
    pub this_frame_teleport: bool,
    pub health: f64,
}

#[derive(Clone, Debug)]
pub struct Q3PredictionTriggers {
    pub actor: Q3PredictedActor,
    pub hyperspace: bool,
    pub effects: Vec<OrderedMovementEffect>,
}

/// Host hooks around the runtime. `commands` is the CMD_BACKUP source;
/// `movement_provider` is the Q3 `MovementProvider` (`kind: "q3"`).
pub trait Q3PredictionHost {
    fn commands(&self) -> &dyn Q3CommandSource;
    fn provider(&self) -> &dyn quake_contracts::movement::MovementProvider;
    fn settings(&self) -> Q3PredictionSettings;
    fn set_movement_milliseconds(&mut self, value: i32);
    fn restore_snapshot(&mut self, snapshot: &Q3PredictionSnapshot);
    fn movement_input(
        &self,
        actor: &Q3PredictedActor,
        command: &Q3UserCommand,
        command_number: i64,
        physics_time_milliseconds: i32,
    ) -> Q3MovementInput;
    fn movement_services(&self, physics_time_milliseconds: i32) -> Box<dyn MovementServices>;
    fn touch_triggers(
        &mut self,
        actor: &Q3PredictedActor,
        bounds: Bounds,
        physics_time_milliseconds: i32,
    ) -> Q3PredictionTriggers;
    fn adjust_for_mover(
        &self,
        origin: Vec3,
        ground: &TraceHit,
        from_milliseconds: i32,
        to_milliseconds: i32,
    ) -> Vec3;
    fn transition(
        &mut self,
        current: &Q3PredictedActor,
        previous: &Q3PredictedActor,
        effects: &[OrderedMovementEffect],
    );
    fn warn(&self, message: &str);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q3PredictionStatus {
    Predicted,
    Interpolated,
    Unchanged,
    CommandBackupExceeded,
}

#[derive(Clone, Debug)]
pub enum Q3PredictionOutput {
    Active {
        status: Q3PredictionStatus,
        actor: Q3PredictedActor,
        hyperspace: bool,
        effects: Vec<OrderedMovementEffect>,
        consumed_teleport: bool,
    },
    ActorRemoved {
        effects: Vec<OrderedMovementEffect>,
        consumed_teleport: bool,
    },
}

fn empty_command() -> Q3UserCommand {
    Q3UserCommand {
        server_time_milliseconds: 0.0,
        angle_words: [0, 0, 0],
        buttons: 0.0,
        weapon: 0.0,
        forward_move: 0.0,
        right_move: 0.0,
        up_move: 0.0,
    }
}

fn command_time(command: &Q3UserCommand) -> i32 {
    command.server_time_milliseconds as i32
}

fn update_view_from_command(movement: &mut Q3MovementState, health: f64, command: &Q3UserCommand) {
    let delta = movement.delta_angle_words;
    let view = [
        movement.view_angles.x as f64,
        movement.view_angles.y as f64,
        movement.view_angles.z as f64,
    ];
    let (new_delta, new_view) = update_q3_prediction_view(
        movement.movement_type,
        delta,
        view,
        health,
        command.angle_words,
    );
    movement.delta_angle_words = new_delta;
    movement.view_angles = Vec3 {
        x: new_view[0] as f32,
        y: new_view[1] as f32,
        z: new_view[2] as f32,
    };
}

/// `Q3PredictionRuntime` in `src/movement/q3/prediction.ts`.
pub struct Q3PredictionRuntime<H> {
    host: H,
    predicted: Option<Q3PredictedActor>,
    command: Q3UserCommand,
    error: Vec3,
    error_time: i32,
}

impl<H: Q3PredictionHost> Q3PredictionRuntime<H> {
    pub fn new(host: H) -> Self {
        Self {
            host,
            predicted: None,
            command: empty_command(),
            error: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            error_time: 0,
        }
    }

    pub fn actor(&self) -> Option<&Q3PredictedActor> {
        self.predicted.as_ref()
    }

    pub fn predicted_error(&self) -> Vec3 {
        self.error
    }

    pub fn predicted_error_time(&self) -> i32 {
        self.error_time
    }

    pub fn host(&self) -> &H {
        &self.host
    }

    pub fn host_mut(&mut self) -> &mut H {
        &mut self.host
    }

    fn required_command(&self, number: i64) -> Q3UserCommand {
        let commands: &dyn Q3CommandSource = self.host.commands();
        commands
            .read(number)
            .unwrap_or_else(|| panic!("Prediction command source violated its CMD_BACKUP window"))
    }

    fn interpolate(&self, frame: &Q3PredictionFrame, grab_angles: bool) -> Q3PredictedActor {
        let previous = &frame.snapshot;
        let mut movement = previous.actor.movement.clone();
        if grab_angles {
            let command = self.required_command(self.host.commands().current_number());
            update_view_from_command(&mut movement, frame.health, &command);
        }
        let next = frame.next_snapshot.as_ref();
        if frame.next_frame_teleport || next.is_none() {
            return Q3PredictedActor {
                movement,
                arsenal: previous.actor.arsenal.clone(),
                animation: previous.actor.animation.clone(),
            };
        }
        let next = next.unwrap();
        if next.server_time_milliseconds <= previous.server_time_milliseconds {
            return Q3PredictedActor {
                movement,
                arsenal: previous.actor.arsenal.clone(),
                animation: previous.actor.animation.clone(),
            };
        }
        let fraction = match interpolation_fraction(
            frame.time_milliseconds,
            previous.server_time_milliseconds,
            next.server_time_milliseconds,
        ) {
            Some(f) => f,
            None => {
                return Q3PredictedActor {
                    movement,
                    arsenal: previous.actor.arsenal.clone(),
                    animation: previous.actor.animation.clone(),
                };
            }
        };
        let a = &previous.actor.movement;
        let b = &next.actor.movement;
        let bob = interpolate_bob_cycle(a.bob_cycle, b.bob_cycle, fraction);
        let origin = interpolate_vector(
            [a.origin.x as f64, a.origin.y as f64, a.origin.z as f64],
            [b.origin.x as f64, b.origin.y as f64, b.origin.z as f64],
            fraction,
        );
        let velocity = interpolate_vector(
            [
                a.velocity.x as f64,
                a.velocity.y as f64,
                a.velocity.z as f64,
            ],
            [
                b.velocity.x as f64,
                b.velocity.y as f64,
                b.velocity.z as f64,
            ],
            fraction,
        );
        let view_angles = if grab_angles {
            movement.view_angles
        } else {
            Vec3 {
                x: lerp_angle_rule(
                    a.view_angles.x,
                    b.view_angles.x,
                    fraction,
                    LerpAngleRule::Float,
                ),
                y: lerp_angle_rule(
                    a.view_angles.y,
                    b.view_angles.y,
                    fraction,
                    LerpAngleRule::Float,
                ),
                z: lerp_angle_rule(
                    a.view_angles.z,
                    b.view_angles.z,
                    fraction,
                    LerpAngleRule::Float,
                ),
            }
        };
        Q3PredictedActor {
            movement: Q3MovementState {
                bob_cycle: bob,
                origin: Vec3 {
                    x: origin[0] as f32,
                    y: origin[1] as f32,
                    z: origin[2] as f32,
                },
                velocity: Vec3 {
                    x: velocity[0] as f32,
                    y: velocity[1] as f32,
                    z: velocity[2] as f32,
                },
                view_angles,
                ..movement
            },
            arsenal: previous.actor.arsenal.clone(),
            animation: previous.actor.animation.clone(),
        }
    }

    pub fn predict(&mut self, frame: &Q3PredictionFrame) -> Q3PredictionOutput {
        let settings = self.host.settings();
        let snapshot = &frame.snapshot;
        if self.predicted.is_none() {
            self.predicted = Some(snapshot.actor.clone());
        }
        let follow = (snapshot.actor.movement.movement_flags & MOVE_FLAG_FOLLOW) != 0;
        if settings.demo_playback || follow || settings.no_predict || settings.synchronous_clients {
            let grab_angles = !settings.demo_playback && !follow;
            let actor = self.interpolate(frame, grab_angles);
            self.predicted = Some(actor.clone());
            return Q3PredictionOutput::Active {
                status: Q3PredictionStatus::Interpolated,
                actor,
                hyperspace: false,
                effects: Vec::new(),
                consumed_teleport: false,
            };
        }

        let old = self.predicted.clone().unwrap();
        let current = self.host.commands().current_number();
        let oldest = self.required_command(current - 63);
        if is_backup_exceeded(
            command_time(&oldest),
            snapshot.actor.movement.command_time_milliseconds,
            frame.time_milliseconds,
        ) {
            if settings.show_miss != 0 {
                self.host.warn("exceeded PACKET_BACKUP on commands\n");
            }
            return Q3PredictionOutput::Active {
                status: Q3PredictionStatus::CommandBackupExceeded,
                actor: old,
                hyperspace: false,
                effects: Vec::new(),
                consumed_teleport: false,
            };
        }

        let latest = self.required_command(current);
        let latest_time = command_time(&latest);
        let selected: &Q3PredictionSnapshot = match &frame.next_snapshot {
            Some(next) if !frame.next_frame_teleport && !frame.this_frame_teleport => next,
            _ => snapshot,
        };
        self.host.restore_snapshot(selected);
        self.predicted = Some(selected.actor.clone());
        let physics_time = selected.server_time_milliseconds;
        let (clamped_ms, _changed) = clamp_movement_milliseconds(settings.movement_milliseconds);
        if _changed {
            self.host.set_movement_milliseconds(clamped_ms);
        }

        let mut effects: Vec<OrderedMovementEffect> = Vec::new();
        let mut moved = false;
        let mut hyperspace = false;
        let mut consumed_teleport = false;

        for number in (current - 63)..=current {
            if let Some(cmd) = self.host.commands().read(number) {
                self.command = cmd;
            }
            if settings.fixed {
                let mut movement = self.predicted.as_ref().unwrap().movement.clone();
                update_view_from_command(&mut movement, frame.health, &self.command);
                self.predicted.as_mut().unwrap().movement = movement;
            }
            let ps = self.predicted.as_ref().unwrap().movement.clone();
            if !in_command_window(
                command_time(&self.command),
                ps.command_time_milliseconds,
                latest_time,
            ) {
                continue;
            }
            if ps.command_time_milliseconds == old.movement.command_time_milliseconds {
                if frame.this_frame_teleport && !consumed_teleport {
                    self.error = Vec3 {
                        x: 0.0,
                        y: 0.0,
                        z: 0.0,
                    };
                    consumed_teleport = true;
                    if settings.show_miss != 0 {
                        self.host.warn("PredictionTeleport\n");
                    }
                } else {
                    let adjusted = self.host.adjust_for_mover(
                        ps.origin,
                        &ps.ground,
                        physics_time,
                        frame.previous_time_milliseconds,
                    );
                    let delta = sub3(old.movement.origin, adjusted);
                    let len = length3(delta);
                    if len > 0.1 {
                        if settings.show_miss != 0 {
                            self.host.warn(&format!("Prediction miss: {:.6}\n", len));
                        }
                        if settings.error_decay_integer != 0
                            && settings.error_decay_value.is_finite()
                            && settings.error_decay_value > 0.0
                        {
                            let elapsed = frame.time_milliseconds - self.error_time;
                            let mut fraction = (settings.error_decay_value - elapsed as f32)
                                / settings.error_decay_value;
                            if !fraction.is_finite() || fraction < 0.0 {
                                fraction = 0.0;
                            }
                            self.error = scale3(self.error, fraction);
                        } else {
                            self.error = Vec3 {
                                x: 0.0,
                                y: 0.0,
                                z: 0.0,
                            };
                        }
                        self.error = add3(delta, self.error);
                        self.error_time = frame.previous_time_milliseconds;
                    }
                }
            }
            if settings.fixed {
                let rounded = round_up_fixed_time(
                    command_time(&self.command),
                    settings.movement_milliseconds,
                );
                self.command.server_time_milliseconds = rounded as f64;
            }

            let predicted_clone = self.predicted.clone().unwrap();
            let mut input =
                self.host
                    .movement_input(&predicted_clone, &self.command, number, physics_time);
            input.state = predicted_clone.movement.clone();
            input.fields.arsenal = predicted_clone.arsenal.clone();
            input.fields.animation = predicted_clone.animation.clone();
            input.command = self.command.clone();
            input.fields.command_sequence = number as u32;
            input.fields.prediction = true;
            input.profile.fixed_milliseconds = if settings.fixed {
                Some(settings.movement_milliseconds)
            } else {
                None
            };

            // Collect expected names to avoid unused import warning via inert reference.
            let _ = Bounds {
                min: Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                },
                max: Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                },
            };

            let services = self.host.movement_services(physics_time);
            let result = self.host.provider().move_q3(&input, services.as_ref());
            // `move_q3` is the provider entry; helpers kept for future host impls.
            let (state, arsenal, animation, bounds, result_effects) = match result {
                quake_contracts::movement::MovementOutcome::Active { fields, state } => (
                    state,
                    fields.arsenal,
                    fields.animation,
                    fields.bounds,
                    fields.effects,
                ),
                quake_contracts::movement::MovementOutcome::ActorRemoved {
                    actor: _,
                    command_sequence: _,
                    effects: removed_effects,
                } => {
                    let mut all_effects = effects;
                    all_effects.extend(removed_effects);
                    return Q3PredictionOutput::ActorRemoved {
                        effects: all_effects,
                        consumed_teleport,
                    };
                }
            };
            effects.extend(result_effects);
            self.predicted = Some(Q3PredictedActor {
                movement: state,
                arsenal,
                animation,
            });
            moved = true;
            let current_actor = self.predicted.clone().unwrap();
            let triggers = self
                .host
                .touch_triggers(&current_actor, bounds, physics_time);
            self.predicted = Some(triggers.actor);
            hyperspace = hyperspace || triggers.hyperspace;
            effects.extend(triggers.effects);
            // Silence unused warning for the second move entry point name.
            let _ = crate::q3_prediction_interp::prediction_gate;
        }

        if !moved {
            let actor = self.predicted.clone().unwrap();
            return Q3PredictionOutput::Active {
                status: Q3PredictionStatus::Unchanged,
                actor,
                hyperspace,
                effects,
                consumed_teleport,
            };
        }

        let final_actor = self.predicted.clone().unwrap();
        let adjusted_origin = self.host.adjust_for_mover(
            final_actor.movement.origin,
            &final_actor.movement.ground,
            physics_time,
            frame.time_milliseconds,
        );
        let mut final_with_adjust = final_actor.clone();
        final_with_adjust.movement.origin = adjusted_origin;
        self.predicted = Some(final_with_adjust.clone());

        if settings.show_miss != 0
            && final_with_adjust.movement.predictable_event_sequence
                > old.movement.predictable_event_sequence.wrapping_add(2)
        {
            self.host.warn("WARNING: dropped event\n");
        }

        let prev_for_transition = old.clone();
        self.host
            .transition(&final_with_adjust, &prev_for_transition, &effects);
        Q3PredictionOutput::Active {
            status: Q3PredictionStatus::Predicted,
            actor: final_with_adjust,
            hyperspace,
            effects,
            consumed_teleport,
        }
    }
}
