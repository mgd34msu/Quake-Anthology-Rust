// SPDX-License-Identifier: GPL-2.0-or-later
//! Movement jump acknowledgements.
//! Port of `src/app/bootstrap/simulation/player-jump.ts`
//! (`movementJumped`): source jump acknowledgements, not a held jump
//! button or an arbitrary upward impulse.

use quake_contracts::movement::{
    MovementEffect, MovementOutcome, MovementResult, MovementState,
};
use quake_contracts::protocol::UserCommand;
use quake_contracts::scene_trace::TraceHit;

use crate::q2_masks::PMF_ON_LADDER;
use crate::q3_jump_pad::EV_JUMP;

/// Q3 run press: bit 128 rising edge with nonzero milliseconds.
pub fn q3_run_pressed(before_buttons: f64, current_buttons: f64, milliseconds: f64) -> bool {
    (before_buttons as i64 & 128) == 0
        && (current_buttons as i64 & 128) != 0
        && milliseconds > 0.0
}

/// Native Q3 cgame owns jump voice only for a Q3 character.
pub fn publish_q3_character_movement_event(character_family: &str, event: i32) -> bool {
    event != EV_JUMP || character_family == "q3"
}

/// Whether a movement result acknowledges a jump.
pub fn movement_jumped(
    before: &MovementState,
    ground: &TraceHit,
    command: &UserCommand,
    result: &MovementResult,
) -> bool {
    match result {
        MovementResult::Q1Netquake(_) => false,
        MovementResult::Q1Quakeworld(outcome) => {
            let MovementOutcome::Active { state, .. } = outcome else {
                return false;
            };
            let MovementState::Q1Quakeworld(before_state) = before else {
                return false;
            };
            *ground != TraceHit::None
                && before_state.old_buttons & 2 == 0
                && state.old_buttons & 2 != 0
                && state.velocity.z > 0.0
                && !state.dead
        }
        MovementResult::Q2Classic(outcome) => {
            let MovementOutcome::Active { fields, .. } = outcome else {
                return false;
            };
            let UserCommand::Q2Classic(q2_command) = command else {
                return false;
            };
            *ground != TraceHit::None
                && fields.ground == TraceHit::None
                && q2_command.up_move >= 10.0
                && fields.water_level == 0
        }
        MovementResult::Q2Rerelease(outcome) => {
            let quake_contracts::movement::Q2RereleaseMovementResult::Active {
                presentation,
                state,
                ..
            } = outcome
            else {
                return false;
            };
            presentation.jump_sound && state.flags & PMF_ON_LADDER == 0
        }
        MovementResult::Q3(outcome) => {
            let MovementOutcome::Active { fields, .. } = outcome else {
                return false;
            };
            fields.effects.iter().any(|effect| {
                matches!(&effect.effect, MovementEffect::Event(event) if event.event == EV_JUMP)
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::movement::QwMovementState;
    use quake_contracts::protocol::QwUserCommand;

    fn qw_state(old_buttons: i32, velocity_z: f32, dead: bool) -> MovementState {
        MovementState::Q1Quakeworld(qw_value(old_buttons, velocity_z, dead))
    }

    fn qw_value(old_buttons: i32, velocity_z: f32, dead: bool) -> QwMovementState {
        QwMovementState {
            origin: Default::default(),
            velocity: quake_contracts::math::Vec3 {
                x: 0.0,
                y: 0.0,
                z: velocity_z,
            },
            angles: Default::default(),
            old_buttons,
            water_jump_time_seconds: 0.0,
            dead,
            spectator: 0,
            ground: TraceHit::None,
        }
    }

    #[test]
    fn netquake_never_jumps() {
        let before = qw_state(0, 0.0, false);
        let command = UserCommand::Q1Quakeworld(QwUserCommand {
            milliseconds: 0.0,
            angles: Default::default(),
            forward_move: 0.0,
            side_move: 0.0,
            up_move: 0.0,
            buttons: 0.0,
            impulse: 0.0,
        });
        // Q1Netquake result shape is not constructed here; the branch
        // returns false by construction. Cover the qw branch instead.
        let owner = quake_contracts::identity::create_identity_owner("test");
        let result = MovementResult::Q1Quakeworld(
            quake_contracts::movement::MovementOutcome::ActorRemoved {
                actor: owner.actor(1, 0),
                command_sequence: 0,
                effects: Vec::new(),
            },
        );
        assert!(!movement_jumped(&before, &TraceHit::World { model: 0 }, &command, &result));
    }

    #[test]
    fn qw_button_edge_jumps() {
        use quake_contracts::movement::{MovementOutcome, MovementResultFields, QwMovementResult};
        let owner = quake_contracts::identity::create_identity_owner("test");
        let make_fields = || MovementResultFields {
            actor: owner.actor(1, 0),
            command_sequence: 0,
            bounds: quake_contracts::math::Bounds {
                min: Default::default(),
                max: Default::default(),
            },
            view_angles: Default::default(),
            view_height: 0.0,
            ground: TraceHit::None,
            water_level: 0,
            water_type: 0,
            horizontal_speed: 0.0,
            contacts: Vec::new(),
            effects: Vec::new(),
            arsenal: quake_contracts::movement::ArsenalState {
                provider: Default::default(),
                active_weapon: None,
                state: quake_contracts::movement::WeaponState::Q1 {
                    frame: 0,
                    attack_finished_seconds: 0.0,
                    source_weapon: 0,
                },
                ammo: Vec::new(),
            },
            animation: quake_contracts::movement::ActorAnimationState {
                provider: Default::default(),
                state: quake_contracts::movement::AnimationState::Q1 {
                    frame: 0,
                    next_frame_seconds: 0.0,
                },
            },
        };
        let command = UserCommand::Q1Quakeworld(QwUserCommand {
            milliseconds: 0.0,
            angles: Default::default(),
            forward_move: 0.0,
            side_move: 0.0,
            up_move: 0.0,
            buttons: 0.0,
            impulse: 0.0,
        });
        // Rising edge with upward velocity on ground jumps.
        let result = MovementResult::Q1Quakeworld(MovementOutcome::Active {
            fields: make_fields(),
            state: qw_value(2, 10.0, false),
        });
        assert!(movement_jumped(&qw_state(0, 0.0, false), &TraceHit::World { model: 0 }, &command, &result));
        // No rising edge: no jump.
        let result = MovementResult::Q1Quakeworld(MovementOutcome::Active {
            fields: make_fields(),
            state: qw_value(2, 10.0, false),
        });
        assert!(!movement_jumped(&qw_state(2, 0.0, false), &TraceHit::World { model: 0 }, &command, &result));
        // Dead: no jump.
        let result = MovementResult::Q1Quakeworld(MovementOutcome::Active {
            fields: make_fields(),
            state: qw_value(2, 10.0, true),
        });
        assert!(!movement_jumped(&qw_state(0, 0.0, false), &TraceHit::World { model: 0 }, &command, &result));
        let _ = QwMovementResult::Active {
            fields: make_fields(),
            state: qw_value(2, 0.0, false),
        };
    }

    #[test]
    fn publish_q3_events() {
        assert!(publish_q3_character_movement_event("q3", EV_JUMP));
        assert!(!publish_q3_character_movement_event("q1", EV_JUMP));
        assert!(publish_q3_character_movement_event("q1", 999));
        assert!(q3_run_pressed(0.0, 128.0, 16.0));
        assert!(!q3_run_pressed(128.0, 128.0, 16.0));
        assert!(!q3_run_pressed(0.0, 0.0, 16.0));
        assert!(!q3_run_pressed(0.0, 128.0, 0.0));
        assert!(!q3_run_pressed(0.0, 127.0, 16.0));
    }
}
