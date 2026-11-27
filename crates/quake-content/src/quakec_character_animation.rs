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
    (
        (if ducked { 160 } else { 46 }) - offset,
        if ducked { 168 } else { 53 },
    )
}

fn passthrough(animation: &ActorAnimationState) -> ActorAnimationState {
    match &animation.state {
        AnimationState::Q2 {
            frame,
            end_frame,
            priority,
            duck,
            run,
        } => ActorAnimationState {
            provider: animation.provider.clone(),
            state: AnimationState::Q2 {
                frame: *frame,
                end_frame: *end_frame,
                priority: *priority,
                duck: *duck,
                run: *run,
            },
        },
        AnimationState::Q1 {
            frame,
            next_frame_seconds,
        } => ActorAnimationState {
            provider: animation.provider.clone(),
            state: AnimationState::Q1 {
                frame: *frame,
                next_frame_seconds: *next_frame_seconds,
            },
        },
        AnimationState::Q3 {
            legs,
            torso,
            legs_timer_milliseconds,
            torso_timer_milliseconds,
        } => ActorAnimationState {
            provider: animation.provider.clone(),
            state: AnimationState::Q3 {
                legs: *legs,
                torso: *torso,
                legs_timer_milliseconds: *legs_timer_milliseconds,
                torso_timer_milliseconds: *torso_timer_milliseconds,
            },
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
        _ => return passthrough(animation),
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
