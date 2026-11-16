// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 animation kernels. Pure core of
//! `src/content/q3/foundation/animation.ts` and `animation-config.ts`:
//! lerp-frame stepping state machine and animation-config bounds.

/// Animation toggle bit.
pub const ANIMATION_TOGGLE_BIT: i32 = 128;
/// Total animations: FLAG_STAND2RUN (36) + 1.
pub const MAX_TOTAL_ANIMATIONS: i32 = 37;
/// Source animation count: TORSO_NEGATIVE (30) + 1.
pub const SOURCE_ANIMATION_COUNT: i32 = 31;
/// Max animation.cfg text bytes.
pub const MAX_TEXT_BYTES: usize = 19_998;
/// Back-lerp lookahead window.
pub const BACK_LERP_WINDOW: i32 = 200;

/// Animation record: frames + lerp times + direction flags.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Animation {
    pub first_frame: i32,
    pub num_frames: i32,
    pub loop_frames: i32,
    pub frame_lerp: i32,
    pub initial_lerp: i32,
    pub reversed_flag: bool,
    pub flipflop: bool,
}

/// Lerp-frame state. `current` is the selected `Animation`
/// (`LerpFrame.currentAnimation` in `src/content/q3/foundation/animation.ts`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LerpFrame {
    pub old_frame: i32,
    pub old_frame_time: i32,
    pub frame: i32,
    pub frame_time: i32,
    pub back_lerp: f64,
    pub animation_number: i32,
    pub current: Option<Animation>,
    pub animation_time: i32,
}

impl LerpFrame {
    pub fn new() -> LerpFrame {
        LerpFrame {
            old_frame: 0,
            old_frame_time: 0,
            frame: 0,
            frame_time: 0,
            back_lerp: 0.0,
            animation_number: 0,
            current: None,
            animation_time: 0,
        }
    }
}

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Animation index after stripping the toggle bit.
pub fn animation_index(value: i32) -> i32 {
    value & !ANIMATION_TOGGLE_BIT
}

/// Clock validity: int32 milliseconds.
pub fn valid_clock(value: i64) -> bool {
    (i32::MIN as i64..=i32::MAX as i64).contains(&value)
}

/// Animation index bounds: 0..37.
pub fn valid_animation_index(index: i32) -> bool {
    (0..MAX_TOTAL_ANIMATIONS).contains(&index)
}

/// `setLerpFrameAnimation`: animationTime = frameTime + initialLerp.
pub fn set_animation_time(frame_time: i32, animation: &Animation) -> i32 {
    frame_time.wrapping_add(animation.initial_lerp)
}

/// `clearLerpFrame`: both clocks reset to timeMs.
pub fn clear_clocks(time_ms: i32) -> (i32, i32) {
    (time_ms, time_ms)
}

/// Frame advance after lerp timing: (frameTime - animationTime) / frameLerp,
/// scaled by speedScale, wrapped at frameCount with loop handling.
pub fn frame_offset(
    frame_time: i32,
    animation_time: i32,
    animation: &Animation,
    speed_scale: f64,
) -> (i32, i32) {
    if animation.frame_lerp == 0 {
        return (0, frame_time);
    }
    let raw = (frame_time - animation_time) / animation.frame_lerp;
    let scaled = f(f(raw as f64) * f(speed_scale)) as i32;
    let mut frame_count = animation.num_frames;
    if animation.flipflop {
        frame_count *= 2;
    }
    if scaled >= frame_count {
        let mut offset = scaled - frame_count;
        if animation.loop_frames != 0 {
            offset %= animation.loop_frames;
            offset = offset + animation.num_frames - animation.loop_frames;
            (offset, frame_time)
        } else {
            (frame_count - 1, frame_time)
        }
    } else {
        (scaled, frame_time)
    }
}

/// Final frame after direction handling.
pub fn final_frame(animation: &Animation, offset: i32) -> i32 {
    if animation.reversed_flag {
        animation.first_frame + animation.num_frames - 1 - offset
    } else if animation.flipflop && offset >= animation.num_frames {
        animation.first_frame + animation.num_frames - 1 - (offset % animation.num_frames)
    } else {
        animation.first_frame + offset
    }
}

/// Back-lerp fraction: 1 - elapsed/duration.
pub fn back_lerp(time_ms: i32, old_frame_time: i32, frame_time: i32) -> f64 {
    if frame_time == old_frame_time {
        0.0
    } else {
        let elapsed = f((time_ms - old_frame_time) as f64);
        let duration = f((frame_time - old_frame_time) as f64);
        f(1.0 - f(elapsed / duration))
    }
}

/// Gender from the first character.
pub fn gender_from(text: &str) -> &'static str {
    match text.chars().next() {
        Some('f') => "female",
        Some('n') => "neuter",
        _ => "male",
    }
}

// ---------------------------------------------------------------------------
// Lerp-frame stepping (`createLerpFrame` / `runLerpFrame`).
// Port of `src/content/q3/foundation/animation.ts`
// (`createLerpFrame`, `setLerpFrameAnimation`, `runLerpFrame`,
// `clearLerpFrame`). Animations are indexed by `PlayerAnimation`; the
// `None` sentinel slot is not playable. `prints` collects the source
// print callbacks (`Anim: N\n`, `Clamp lf->frameTime\n`).
// ---------------------------------------------------------------------------

/// `RunLerpFrameInput` in `src/content/q3/foundation/animation.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RunLerpFrameInput {
    pub time_ms: i64,
    pub new_animation: i64,
    pub speed_scale: f64,
    pub no_player_animations: bool,
}

fn check_clock(value: i64) -> Result<i32, String> {
    if !(i32::MIN as i64..=i32::MAX as i64).contains(&value) {
        return Err(format!("animation clock {value} is outside int32 milliseconds"));
    }
    Ok(value as i32)
}

fn check_animation_number(value: i64) -> Result<i32, String> {
    if !(i32::MIN as i64..=i32::MAX as i64).contains(&value) {
        return Err(format!("animation number {value} is outside int32"));
    }
    Ok(value as i32)
}

/// `animationAt`: bounds check plus playable-slot lookup.
pub fn animation_at(animations: &[Option<Animation>], index: i32) -> Result<Animation, String> {
    if index < 0 || index >= MAX_TOTAL_ANIMATIONS {
        return Err(format!("Bad animation number: {index}"));
    }
    match animations.get(index as usize) {
        Some(Some(animation)) => Ok(*animation),
        _ => Err(format!("animation slot {index} is not playable")),
    }
}

/// `createLerpFrame`: zeroed lerp-frame state.
pub fn create_lerp_frame() -> LerpFrame {
    LerpFrame::new()
}

/// `setLerpFrameAnimation`: select an animation and schedule its first
/// exact frame after the current frame.
pub fn set_lerp_frame_animation(
    animations: &[Option<Animation>],
    state: &mut LerpFrame,
    new_animation: i64,
    prints: &mut Vec<String>,
) -> Result<(), String> {
    let new_animation = check_animation_number(new_animation)?;
    state.animation_number = new_animation;
    let index = new_animation & !ANIMATION_TOGGLE_BIT;
    let animation = animation_at(animations, index)?;
    state.current = Some(animation);
    state.animation_time = state.frame_time.wrapping_add(animation.initial_lerp);
    prints.push(format!("Anim: {index}\n"));
    Ok(())
}

/// The current animation or the source error.
fn current_animation(state: &LerpFrame) -> Result<Animation, String> {
    state
        .current
        .ok_or_else(|| "lerp frame has no current animation".to_string())
}

/// `runLerpFrame`: advance one source lerp-frame step for an explicit
/// cgame clock value.
#[allow(clippy::too_many_lines)]
pub fn run_lerp_frame(
    animations: &[Option<Animation>],
    state: &mut LerpFrame,
    input: &RunLerpFrameInput,
    prints: &mut Vec<String>,
) -> Result<(), String> {
    if input.no_player_animations {
        state.old_frame = 0;
        state.frame = 0;
        state.back_lerp = 0.0;
        return Ok(());
    }
    let time_ms = check_clock(input.time_ms)?;
    let new_animation = check_animation_number(input.new_animation)?;
    if !input.speed_scale.is_finite() || input.speed_scale < 0.0 {
        return Err(format!(
            "animation speed scale {} must be finite and non-negative",
            input.speed_scale
        ));
    }
    if new_animation != state.animation_number || state.current.is_none() {
        set_lerp_frame_animation(animations, state, new_animation as i64, prints)?;
    }
    if time_ms >= state.frame_time {
        state.old_frame = state.frame;
        state.old_frame_time = state.frame_time;
        let animation = current_animation(state);
        let animation = match animation {
            Ok(animation) => animation,
            Err(error) => return Err(error),
        };
        if animation.frame_lerp == 0 {
            return Ok(());
        }
        if time_ms < state.animation_time {
            state.frame_time = state.animation_time;
        } else {
            state.frame_time = state.old_frame_time.wrapping_add(animation.frame_lerp);
        }
        let raw = state.frame_time.wrapping_sub(state.animation_time) as i64 / animation.frame_lerp as i64;
        let mut frame_offset = quake_core::numeric::qvm_float_to_int(f(f(raw as f64) * f(input.speed_scale)));
        let mut frame_count = animation.num_frames;
        if animation.flipflop {
            frame_count = frame_count.wrapping_mul(2);
        }
        if frame_offset >= frame_count {
            frame_offset = frame_offset.wrapping_sub(frame_count);
            if animation.loop_frames != 0 {
                frame_offset = (frame_offset as i64 % animation.loop_frames as i64) as i32;
                frame_offset = frame_offset
                    .wrapping_add(animation.num_frames)
                    .wrapping_sub(animation.loop_frames);
            } else {
                frame_offset = frame_count - 1;
                state.frame_time = time_ms;
            }
        }
        if animation.reversed_flag {
            state.frame = animation
                .first_frame
                .wrapping_add(animation.num_frames)
                .wrapping_sub(1)
                .wrapping_sub(frame_offset);
        } else if animation.flipflop && frame_offset >= animation.num_frames {
            state.frame = animation
                .first_frame
                .wrapping_add(animation.num_frames)
                .wrapping_sub(1)
                .wrapping_sub((frame_offset as i64 % animation.num_frames as i64) as i32);
        } else {
            state.frame = animation.first_frame.wrapping_add(frame_offset);
        }
        if time_ms > state.frame_time {
            state.frame_time = time_ms;
            prints.push("Clamp lf->frameTime\n".to_string());
        }
    }
    if state.frame_time > time_ms.wrapping_add(200) {
        state.frame_time = time_ms;
    }
    if state.old_frame_time > time_ms {
        state.old_frame_time = time_ms;
    }
    if state.frame_time == state.old_frame_time {
        state.back_lerp = 0.0;
    } else {
        let elapsed = f(time_ms.wrapping_sub(state.old_frame_time) as f64);
        let duration = f(state.frame_time.wrapping_sub(state.old_frame_time) as f64);
        let fraction = f(elapsed / duration);
        state.back_lerp = f(1.0 - fraction);
    }
    Ok(())
}

/// `clearLerpFrame`: reset interpolation to an animation's first stored
/// frame at the supplied clock.
pub fn clear_lerp_frame(
    animations: &[Option<Animation>],
    state: &mut LerpFrame,
    animation: i64,
    time_ms: i64,
    prints: &mut Vec<String>,
) -> Result<(), String> {
    let time_ms = check_clock(time_ms)?;
    state.frame_time = time_ms;
    state.old_frame_time = time_ms;
    set_lerp_frame_animation(animations, state, animation, prints)?;
    let selected = current_animation(state)?;
    state.old_frame = selected.first_frame;
    state.frame = selected.first_frame;
    Ok(())
}

#[cfg(test)]
mod q3_animation_tests {
    use super::*;

    #[test]
    fn bounds() {
        assert_eq!(ANIMATION_TOGGLE_BIT, 128);
        assert_eq!(MAX_TOTAL_ANIMATIONS, 37);
        assert_eq!(SOURCE_ANIMATION_COUNT, 31);
        assert_eq!(MAX_TEXT_BYTES, 19_998);
        assert_eq!(animation_index(132), 4);
        assert_eq!(animation_index(4), 4);
        assert!(valid_clock(0));
        assert!(valid_clock(i32::MAX as i64));
        assert!(!valid_clock(i32::MAX as i64 + 1));
        assert!(valid_animation_index(36));
        assert!(!valid_animation_index(37));
        assert!(!valid_animation_index(-1));
    }

    #[test]
    fn stepping() {
        let anim = Animation {
            first_frame: 10,
            num_frames: 6,
            loop_frames: 0,
            frame_lerp: 100,
            initial_lerp: 50,
            reversed_flag: false,
            flipflop: false,
        };
        assert_eq!(set_animation_time(1000, &anim), 1050);
        assert_eq!(clear_clocks(500), (500, 500));
        let (offset, _) = frame_offset(1500, 1050, &anim, 1.0);
        assert_eq!(offset, 4);
        assert_eq!(final_frame(&anim, 4), 14);
        let rev = Animation {
            reversed_flag: true,
            ..anim
        };
        assert_eq!(final_frame(&rev, 4), 11);
        let loop_anim = Animation {
            loop_frames: 4,
            ..anim
        };
        let (loop_offset, _) = frame_offset(1750, 1050, &loop_anim, 1.0);
        assert_eq!(loop_offset, 3);
        assert_eq!(back_lerp(1200, 1000, 1400), f(1.0 - f(200.0 / 400.0)));
        assert_eq!(back_lerp(1200, 1000, 1000), 0.0);
        assert_eq!(gender_from("female"), "female");
        assert_eq!(gender_from("neuter"), "neuter");
        assert_eq!(gender_from("male"), "male");
        assert_eq!(gender_from(""), "male");
    }
}
