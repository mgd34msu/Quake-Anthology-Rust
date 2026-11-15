// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeC character animation reactions.
//! Port of `src/app/bootstrap/simulation/quakec-character-animation.ts`
//! (`quakeCCharacterAnimation`).

use quake_contracts::movement::{ActorAnimationState, AnimationState};

use crate::q2_view::{q2_death_animation_frames, q2_pain_animation_frames};

/// Character reaction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CharacterReaction {
    Attack,
    Pain,
    Death,
    Alive,
}

/// Attack frames: `(ducked ? 160 : 46) - offset .. (ducked ? 168 : 53)`.
pub fn q2_attack_frames(ducked: bool, offset: i32) -> (i32, i32) {
    ((if ducked { 160 } else { 46 }) - offset, if ducked { 168 } else { 53 })
}

fn passthrough(animation: &ActorAnimationState) -> ActorAnimationState {
    match &animation.state {
        AnimationState::Q2 { frame, end_frame, priority, duck, run } => ActorAnimationState {
            provider: animation.provider.clone(),
            state: AnimationState::Q2 { frame: *frame, end_frame: *end_frame, priority: *priority, duck: *duck, run: *run },
        },
        AnimationState::Q1 { frame, next_frame_seconds } => ActorAnimationState {
            provider: animation.provider.clone(),
            state: AnimationState::Q1 { frame: *frame, next_frame_seconds: *next_frame_seconds },
        },
        AnimationState::Q3 { legs, torso, legs_timer_milliseconds, torso_timer_milliseconds } => ActorAnimationState {
            provider: animation.provider.clone(),
            state: AnimationState::Q3 { legs: *legs, torso: *torso, legs_timer_milliseconds: *legs_timer_milliseconds, torso_timer_milliseconds: *torso_timer_milliseconds },
        },
    }
}

/// Source events select visual clips only; no damage, sound or life
/// callback is owned here.
pub fn quakec_character_animation(
    animation: &ActorAnimationState,
    reaction: CharacterReaction,
    ducked: bool,
) -> ActorAnimationState {
    let (priority, run) = match &animation.state {
        AnimationState::Q2 { priority, run, .. } => (*priority, *run),
        _ => {
            return ActorAnimationState {
                provider: animation.provider.clone(),
                state: AnimationState::Q1 {
                    frame: match &animation.state {
                        AnimationState::Q1 { frame, .. } => *frame,
                        _ => 0,
                    },
                    next_frame_seconds: 0.0,
                },
            }
        }
    };
    if reaction == CharacterReaction::Alive {
        if priority != 5 {
            return passthrough(animation);
        }
        return ActorAnimationState {
            provider: animation.provider.clone(),
            state: AnimationState::Q2 {
                frame: 0,
                end_frame: 39,
                priority: 0,
                duck: false,
                run: false,
            },
        };
    }
    if priority == 5 || (reaction == CharacterReaction::Pain && priority >= 3) {
        return passthrough(animation);
    }
    let (first, last) = match reaction {
        CharacterReaction::Attack => q2_attack_frames(ducked, 1),
        CharacterReaction::Pain => q2_pain_animation_frames(ducked, 1),
        CharacterReaction::Death => q2_death_animation_frames(ducked, 1),
        CharacterReaction::Alive => unreachable!(),
    };
    let next_priority = match reaction {
        CharacterReaction::Death => 5,
        CharacterReaction::Pain => 3,
        _ => 4,
    };
    ActorAnimationState {
        provider: animation.provider.clone(),
        state: AnimationState::Q2 {
            frame: first,
            end_frame: last,
            priority: next_priority,
            duck: ducked,
            run,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn animation(priority: i32) -> ActorAnimationState {
        ActorAnimationState {
            provider: String::new(),
            state: AnimationState::Q2 {
                frame: 10,
                end_frame: 20,
                priority,
                duck: false,
                run: true,
            },
        }
    }

    fn assert_state(state: &AnimationState, frame: i32, end: i32, priority: i32, duck: bool, run: bool) {
        match state {
            AnimationState::Q2 { frame: f, end_frame: e, priority: p, duck: d, run: r } => {
                assert_eq!((*f, *e, *p, *d, *r), (frame, end, priority, duck, run));
            }
            _ => panic!("expected q2 state"),
        }
    }

    #[test]
    fn non_q2_passes_through() {
        let animation = ActorAnimationState {
            provider: String::new(),
            state: AnimationState::Q1 {
                frame: 1,
                next_frame_seconds: 0.0,
            },
        };
        let next = quakec_character_animation(&animation, CharacterReaction::Attack, false);
        match next.state {
            AnimationState::Q1 { frame, .. } => assert_eq!(frame, 1),
            _ => panic!("expected q1 state"),
        }
    }

    #[test]
    fn alive_resets_death() {
        let next = quakec_character_animation(&animation(5), CharacterReaction::Alive, false);
        assert_state(&next.state, 0, 39, 0, false, false);
        // Non-death alive state passes through.
        let next = quakec_character_animation(&animation(0), CharacterReaction::Alive, false);
        assert_state(&next.state, 10, 20, 0, false, true);
    }

    #[test]
    fn death_locks_out_reactions() {
        let dead = animation(5);
        let next = quakec_character_animation(&dead, CharacterReaction::Pain, false);
        assert_state(&next.state, 10, 20, 5, false, true);
        let next = quakec_character_animation(&dead, CharacterReaction::Attack, false);
        assert_state(&next.state, 10, 20, 5, false, true);
    }

    #[test]
    fn pain_blocked_at_pain_priority() {
        let state = animation(3);
        let next = quakec_character_animation(&state, CharacterReaction::Pain, false);
        assert_state(&next.state, 10, 20, 3, false, true);
    }

    #[test]
    fn attack_and_death_select_clips() {
        let next = quakec_character_animation(&animation(0), CharacterReaction::Attack, false);
        assert_state(&next.state, 45, 53, 4, false, true);
        let next = quakec_character_animation(&animation(0), CharacterReaction::Death, false);
        assert_state(&next.state, 183, 189, 5, false, true);
    }
}
