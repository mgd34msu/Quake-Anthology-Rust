// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 jump-pad touch.
//! Port of `src/movement/q3/jump-pad.ts` (`touchQ3JumpPad`,
//! `finishQ3JumpPadPrediction`): `BG_TouchJumpPad` from
//! `bg_misc.c` (id Software, GPL-2.0-or-later).

use quake_contracts::identity::{same_actor, ActorId, ProviderId};
use quake_contracts::math::Vec3;
use quake_contracts::movement::{PredictableMovementEvent, Q3MovementState};
use quake_core::math::{angle_normalize_180, vector_to_angles};

use crate::constants::MoveType;

/// `EntityEvent.EV_JUMP_PAD` from `src/movement/q3/constants.ts`.
pub const EV_JUMP_PAD: i32 = 13;

/// `EntityEvent.EV_JUMP` from `src/movement/q3/constants.ts`.
pub const EV_JUMP: i32 = 14;

/// Result of a jump-pad touch.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3JumpPadResult {
    pub state: Q3MovementState,
    pub event: Option<PredictableMovementEvent>,
}

/// Port of `touchQ3JumpPad`.
pub fn touch_q3_jump_pad(
    state: &Q3MovementState,
    pad: &ActorId,
    velocity: Vec3,
    flight: bool,
    provider: &ProviderId,
) -> Q3JumpPadResult {
    if state.movement_type != MoveType::PMNormal as i32 || flight {
        return Q3JumpPadResult {
            state: state.clone(),
            event: None,
        };
    }
    let changed = match &state.jump_pad {
        None => true,
        Some(current) => !same_actor(current, pad),
    };
    let pitch = angle_normalize_180(vector_to_angles(velocity).x).abs();
    let mut next = state.clone();
    next.jump_pad = Some(pad.clone());
    next.jump_pad_frame = next.movement_frame;
    next.velocity = velocity;
    if changed {
        next.predictable_event_sequence =
            next.predictable_event_sequence.wrapping_add(1) as i32 as u32;
    }
    let event = if changed {
        Some(PredictableMovementEvent {
            provider: provider.clone(),
            sequence: state.predictable_event_sequence,
            event: EV_JUMP_PAD,
            parameter: if pitch < 45.0 { 0 } else { 1 },
        })
    } else {
        None
    };
    Q3JumpPadResult { state: next, event }
}

/// Port of `finishQ3JumpPadPrediction`: end of trigger prediction,
/// after all eligible source triggers have run.
/// Game family selector for movement events.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameFamily {
    Q1,
    Q2,
    Q3,
}

/// Native Q3 cgame owns jump voice only for a Q3 character; foreign
/// characters use their shared source cue.
pub fn publish_q3_character_movement_event(character: GameFamily, event: i32) -> bool {
    event != EV_JUMP || character == GameFamily::Q3
}

pub fn finish_q3_jump_pad_prediction(state: &Q3MovementState) -> Q3MovementState {
    if state.jump_pad_frame == state.movement_frame {
        state.clone()
    } else {
        let mut next = state.clone();
        next.jump_pad = None;
        next.jump_pad_frame = 0;
        next
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::identity::create_identity_owner;
    use quake_contracts::scene_trace::TraceHit;

    #[test]
    fn jump_voice_only_for_q3_characters() {
        assert_eq!(EV_JUMP, 14);
        assert!(publish_q3_character_movement_event(GameFamily::Q3, EV_JUMP));
        assert!(!publish_q3_character_movement_event(GameFamily::Q1, EV_JUMP));
        assert!(!publish_q3_character_movement_event(GameFamily::Q2, EV_JUMP));
        assert!(publish_q3_character_movement_event(GameFamily::Q1, 0));
    }


    fn state() -> Q3MovementState {
        Q3MovementState {
            command_time_milliseconds: 0,
            movement_type: MoveType::PMNormal as i32,
            bob_cycle: 0,
            movement_flags: 0,
            movement_time_milliseconds: 0,
            origin: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            velocity: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            gravity: 0.0,
            speed: 0,
            delta_angle_words: [0, 0, 0],
            movement_direction: 0,
            grapple_point: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            flags: 0,
            view_angles: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            view_height: 0.0,
            ground: TraceHit::None,
            predictable_event_sequence: 0,
            jump_pad: None,
            movement_frame: 0,
            jump_pad_frame: 0,
        }
    }

    #[test]
    fn leaves_state_alone_when_ineligible() {
        let mut base = state();
        base.movement_type = MoveType::PMNoclip as i32;
        let owner = create_identity_owner("pad-test");
        let pad = owner.actor(1, 0);
        let provider = "world:test".to_string();
        let result = touch_q3_jump_pad(&base, &pad, Vec3 { x: 0.0, y: 0.0, z: 0.0 }, false, &provider);
        assert_eq!(result.event, None);
    }

    #[test]
    fn emits_event_and_latches_pad() {
        let base = state();
        let owner = create_identity_owner("pad-test");
        let pad = owner.actor(1, 0);
        let provider = "world:test".to_string();
        let result = touch_q3_jump_pad(&base, &pad, Vec3 { x: 0.0, y: 0.0, z: 300.0 }, false, &provider);
        assert!(result.event.is_some());
        assert_eq!(result.event.as_ref().unwrap().event, EV_JUMP_PAD);
        assert!(result.state.jump_pad.is_some());
        let again = touch_q3_jump_pad(&result.state, &pad, Vec3 { x: 0.0, y: 0.0, z: 300.0 }, false, &provider);
        assert_eq!(again.event, None);
    }

    #[test]
    fn finish_prediction_clears_stale_pad() {
        let mut base = state();
        base.jump_pad_frame = 3;
        let finished = finish_q3_jump_pad_prediction(&base);
        assert_eq!(finished.jump_pad, None);
        let mut current = state();
        current.jump_pad_frame = current.movement_frame;
        let kept = finish_q3_jump_pad_prediction(&current);
        assert_eq!(kept.jump_pad_frame, kept.movement_frame);
    }
}
