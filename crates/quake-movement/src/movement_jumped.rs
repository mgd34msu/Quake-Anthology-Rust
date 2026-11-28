// SPDX-License-Identifier: GPL-2.0-or-later
//! Movement jump acknowledgements.
//! Port of `src/app/bootstrap/simulation/player-jump.ts`
//! (`movementJumped`): source jump acknowledgements, not a held jump
//! button or an arbitrary upward impulse.

use quake_contracts::movement::{MovementEffect, MovementOutcome, MovementResult, MovementState};
use quake_contracts::protocol::UserCommand;
use quake_contracts::scene_trace::TraceHit;

use crate::q2_masks::PMF_ON_LADDER;
use crate::q3_jump_pad::EV_JUMP;

/// Q3 run press: bit 128 rising edge with nonzero milliseconds.
pub fn q3_run_pressed(before_buttons: f64, current_buttons: f64, milliseconds: f64) -> bool {
    (before_buttons as i64 & 128) == 0 && (current_buttons as i64 & 128) != 0 && milliseconds > 0.0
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
