// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 animation operations.
//! Pure core of `src/movement/q3/animation.ts` (legs/timer/gesture/torso).

/// PM_DEAD movement type.
pub const PM_DEAD: i32 = 3;
/// EV_TAUNT entity event.
pub const EV_TAUNT: i32 = 76;
/// Gesture button bits.
pub const BTN_GESTURE: i32 = 8;
pub const BTN_AFFIRMATIVE: i32 = 32;
pub const BTN_NEGATIVE: i32 = 64;
pub const BTN_GETFLAG: i32 = 128;
pub const BTN_GUARDBASE: i32 = 256;
pub const BTN_PATROL: i32 = 512;
pub const BTN_FOLLOWME: i32 = 1024;
/// Torso animation ids.
pub const TORSO_GESTURE: i32 = 6;
pub const TORSO_GETFLAG: i32 = 25;
pub const TORSO_GUARDBASE: i32 = 26;
pub const TORSO_PATROL: i32 = 27;
pub const TORSO_FOLLOWME: i32 = 28;
pub const TORSO_AFFIRMATIVE: i32 = 29;
pub const TORSO_NEGATIVE: i32 = 30;

/// Q3 legs/torso animation state.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Q3Anim {
    pub legs: i32,
    pub torso: i32,
    pub legs_timer_ms: i32,
    pub torso_timer_ms: i32,
}

/// Legs operation: sets the legs animation, toggling the 128 flag bit.
pub fn q3_legs(anim: Q3Anim, dead: bool, force: bool, animation: i32) -> Q3Anim {
    let timer = if force { 0 } else { anim.legs_timer_ms };
    if dead || timer > 0 || (!force && (anim.legs & !128) == animation) {
        return Q3Anim {
            legs_timer_ms: timer,
            ..anim
        };
    }
    Q3Anim {
        legs: ((anim.legs & 128) ^ 128) | animation,
        legs_timer_ms: timer,
        ..anim
    }
}

/// Drop legs/torso timers by elapsed milliseconds.
pub fn q3_drop_timers(anim: Q3Anim, elapsed_ms: i32) -> Q3Anim {
    Q3Anim {
        legs_timer_ms: if anim.legs_timer_ms > 0 {
            (anim.legs_timer_ms - elapsed_ms).max(0)
        } else {
            anim.legs_timer_ms
        },
        torso_timer_ms: if anim.torso_timer_ms > 0 {
            (anim.torso_timer_ms - elapsed_ms).max(0)
        } else {
            anim.torso_timer_ms
        },
        ..anim
    }
}

/// Gesture: base gesture emits a taunt, missionpack buttons pick a torso.
/// Returns the new state plus the emitted event, if any.
pub fn q3_gesture(
    anim: Q3Anim,
    dead: bool,
    missionpack: bool,
    buttons: i32,
) -> (Q3Anim, Option<i32>) {
    if anim.torso_timer_ms != 0 {
        return (anim, None);
    }
    if buttons & BTN_GESTURE != 0 {
        let torso = if dead {
            anim.torso
        } else {
            ((anim.torso & 128) ^ 128) | TORSO_GESTURE
        };
        return (
            Q3Anim {
                torso,
                torso_timer_ms: 34 * 66 + 50,
                ..anim
            },
            Some(EV_TAUNT),
        );
    }
    if missionpack {
        for (button, animation) in [
            (BTN_GETFLAG, TORSO_GETFLAG),
            (BTN_GUARDBASE, TORSO_GUARDBASE),
            (BTN_PATROL, TORSO_PATROL),
            (BTN_FOLLOWME, TORSO_FOLLOWME),
            (BTN_AFFIRMATIVE, TORSO_AFFIRMATIVE),
            (BTN_NEGATIVE, TORSO_NEGATIVE),
        ] {
            if buttons & button != 0 {
                let torso = if dead {
                    anim.torso
                } else {
                    ((anim.torso & 128) ^ 128) | animation
                };
                return (
                    Q3Anim {
                        torso,
                        torso_timer_ms: 600,
                        ..anim
                    },
                    None,
                );
            }
        }
    }
    (anim, None)
}

/// Torso operation: starts (or continues) a torso animation.
pub fn q3_torso(anim: Q3Anim, dead: bool, animation: i32, continue_animation: bool) -> Q3Anim {
    if dead || (continue_animation && ((anim.torso & !128) == animation || anim.torso_timer_ms > 0))
    {
        return anim;
    }
    Q3Anim {
        torso: ((anim.torso & 128) ^ 128) | animation,
        ..anim
    }
}

/// `Q3AnimationRequest` in `src/movement/q3/types.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum Q3AnimationRequest {
    Legs { animation: i32, force: bool },
    LegsTimer { milliseconds: i32 },
    DropTimers,
    Gesture,
}

/// `Q3AnimationContext` in `src/movement/q3/animation.ts`.
#[derive(Clone, Debug)]
pub struct Q3AnimationContext {
    pub animation: quake_contracts::movement::ActorAnimationState,
    pub dead: bool,
    pub elapsed_milliseconds: i64,
    pub buttons: i32,
    pub missionpack: bool,
    pub event_sequence: u32,
}

/// `AnimationStepResult` for the request dispatch: Q3 state plus
/// effects (animation-change and event effects).
#[derive(Clone, Debug, PartialEq)]
pub struct Q3AnimationStepResult {
    pub legs: i32,
    pub torso: i32,
    pub legs_timer_ms: i32,
    pub torso_timer_ms: i32,
    pub kinds: Vec<Q3AnimationEffect>,
}

/// Effects of one animation step (ordered like TS `result()`).
#[derive(Clone, Debug, PartialEq)]
pub enum Q3AnimationEffect {
    AnimationChanged,
    Event { event: i32 },
}

fn step_result(
    context: &Q3AnimationContext,
    legs: i32,
    torso: i32,
    legs_timer_ms: i32,
    torso_timer_ms: i32,
    events: &[i32],
) -> Q3AnimationStepResult {
    let before = match &context.animation.state {
        quake_contracts::movement::AnimationState::Q3 {
            legs,
            torso,
            legs_timer_milliseconds,
            torso_timer_milliseconds,
        } => Q3Anim {
            legs: *legs,
            torso: *torso,
            legs_timer_ms: *legs_timer_milliseconds,
            torso_timer_ms: *torso_timer_milliseconds,
        },
        _ => Q3Anim {
            legs: 0,
            torso: 0,
            legs_timer_ms: 0,
            torso_timer_ms: 0,
        },
    };
    let mut kinds = Vec::new();
    if legs != before.legs
        || torso != before.torso
        || legs_timer_ms != before.legs_timer_ms
        || torso_timer_ms != before.torso_timer_ms
    {
        kinds.push(Q3AnimationEffect::AnimationChanged);
    }
    for &event in events {
        kinds.push(Q3AnimationEffect::Event { event });
    }
    Q3AnimationStepResult {
        legs,
        torso,
        legs_timer_ms,
        torso_timer_ms,
        kinds,
    }
}

/// `runQ3AnimationOperation`.
pub fn run_q3_animation_operation(
    request: &Q3AnimationRequest,
    context: &Q3AnimationContext,
) -> Result<Q3AnimationStepResult, String> {
    let state = match &context.animation.state {
        quake_contracts::movement::AnimationState::Q3 {
            legs,
            torso,
            legs_timer_milliseconds,
            torso_timer_milliseconds,
        } => Q3Anim {
            legs: *legs,
            torso: *torso,
            legs_timer_ms: *legs_timer_milliseconds,
            torso_timer_ms: *torso_timer_milliseconds,
        },
        _ => {
            return Err(
                "Q3 animation operations require the selected Q3 character adapter".to_string(),
            );
        }
    };
    let next = match request {
        Q3AnimationRequest::Legs { animation, force } => {
            q3_legs(state, context.dead, *force, *animation)
        }
        Q3AnimationRequest::LegsTimer { milliseconds } => Q3Anim {
            legs_timer_ms: *milliseconds,
            ..state
        },
        Q3AnimationRequest::DropTimers => {
            q3_drop_timers(state, context.elapsed_milliseconds as i32)
        }
        Q3AnimationRequest::Gesture => {
            let (next, event) =
                q3_gesture(state, context.dead, context.missionpack, context.buttons);
            return Ok(step_result(
                context,
                next.legs,
                next.torso,
                next.legs_timer_ms,
                next.torso_timer_ms,
                &[event.unwrap_or(0)][..if event.is_some() { 1 } else { 0 }],
            ));
        }
    };
    Ok(step_result(
        context,
        next.legs,
        next.torso,
        next.legs_timer_ms,
        next.torso_timer_ms,
        &[],
    ))
}

/// `runQ3TorsoOperation`.
pub fn run_q3_torso_operation(
    animation: i32,
    context: &Q3AnimationContext,
    continue_animation: bool,
) -> Result<Q3AnimationStepResult, String> {
    let state = match &context.animation.state {
        quake_contracts::movement::AnimationState::Q3 {
            legs,
            torso,
            legs_timer_milliseconds,
            torso_timer_milliseconds,
        } => Q3Anim {
            legs: *legs,
            torso: *torso,
            legs_timer_ms: *legs_timer_milliseconds,
            torso_timer_ms: *torso_timer_milliseconds,
        },
        _ => {
            return Err(
                "Q3 torso operations require the selected Q3 character adapter".to_string(),
            );
        }
    };
    let next = q3_torso(state, context.dead, animation, continue_animation);
    Ok(step_result(
        context,
        next.legs,
        next.torso,
        next.legs_timer_ms,
        next.torso_timer_ms,
        &[],
    ))
}

/// `Q3HookContext` adapter input (entity-motion subset used by
/// `playerAnimation`).
#[derive(Clone, Debug)]
pub struct Q3HookContext {
    pub pm_type: i32,
    pub frame_input_millis: i64,
    pub frame_input_previous_millis: i64,
    pub command_buttons: i32,
    pub entity_motion_time: i64,
    pub animation: quake_contracts::movement::ActorAnimationState,
}

fn quality_context_of(hook: &Q3HookContext) -> Q3AnimationContext {
    Q3AnimationContext {
        animation: hook.animation.clone(),
        dead: hook.pm_type >= PM_DEAD,
        elapsed_milliseconds: hook.frame_input_millis - hook.frame_input_previous_millis,
        buttons: hook.command_buttons & 96,
        missionpack: false,
        event_sequence: 0,
    }
}

/// `q3SourceAnimation`: context adapter for movement hooks.
pub fn q3_source_animation(
    request: &Q3AnimationRequest,
    hook: &Q3HookContext,
) -> Result<Q3AnimationStepResult, String> {
    run_q3_animation_operation(request, &quality_context_of(hook))
}

/// `q3SourceTorso`: context adapter for the torso operation.
pub fn q3_source_torso(
    animation: i32,
    hook: &Q3HookContext,
    continue_animation: bool,
) -> Result<Q3AnimationStepResult, String> {
    run_q3_torso_operation(animation, &quality_context_of(hook), continue_animation)
}
