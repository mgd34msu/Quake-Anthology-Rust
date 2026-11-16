// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 rerelease view kernels. Pure core of
//! `src/content/q2/rerelease/view.ts`: feedback, bob, kick, and gun angles.

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Clamp helper.
pub fn clamp(value: f64, low: f64, high: f64) -> f64 {
    value.max(low).min(high)
}

/// Kick ratio: decaying damage/fall envelope with slack.
pub fn kick_ratio(until: f64, now: f64, duration: f64, slack: f64) -> f64 {
    let remaining = until - now;
    if remaining <= 0.0 {
        0.0
    } else if slack != 0.0 && remaining > duration {
        (duration + slack - remaining) / slack
    } else {
        remaining / duration
    }
}

/// Damage flash count: blood gives max(total, 10), else min(total, 2).
pub fn damage_count(blood: f64, total: f64) -> f64 {
    if blood != 0.0 {
        total.max(10.0)
    } else {
        total.min(2.0)
    }
}

/// Damage alpha: +count*0.06 clamped to 0.06..0.4 (blood always bumps).
pub fn damage_alpha(old: f64, count: f64, blood: f64) -> f64 {
    if blood != 0.0 || old + count * 0.06 < 0.15 {
        clamp(old + count * 0.06, 0.06, 0.4)
    } else {
        old.max(0.0)
    }
}

/// Damage alpha decay: -0.6 * dt, floored at 0.
pub fn damage_alpha_decay(old: f64, dt: f64) -> f64 {
    (old - dt * 0.6).max(0.0)
}

/// Bonus alpha decay: -1 * dt, floored at 0.
pub fn bonus_alpha_decay(old: f64, dt: f64) -> f64 {
    (old - dt).max(0.0)
}

/// Damage blend from blood/armor/power composition.
pub fn damage_blend(blood: f64, armor: f64, power: f64) -> [f64; 3] {
    let total = blood + armor + power;
    if total == 0.0 {
        return [0.0, 0.0, 0.0];
    }
    [
        armor / total
            + if blood != 0.0 {
                (blood / total).max(15.0)
            } else {
                0.0
            },
        (power + armor) / total,
        armor / total,
    ]
}

/// Damage kick amount: clamp(|kick|*100/health, count*0.5, 50).
pub fn kick_amount(kick: f64, health: f64, count: f64) -> f64 {
    clamp((kick.abs() * 100.0) / health, count * 0.5, 50.0)
}

/// Bob time with duck multiplier.
pub fn bob_time(state: f64, duck: bool) -> f64 {
    state * if duck { 4.0 } else { 1.0 }
}

/// Bob sine.
pub fn bob_sine(time: f64) -> f64 {
    f((time * std::f64::consts::PI).sin())
}

/// Bob sign from the truncated cycle.
pub fn bob_sign(time: f64) -> f64 {
    if (time.trunc() as i64 & 1) != 0 {
        -1.0
    } else {
        1.0
    }
}

/// Kick component gains: pitch/roll caps 1.2 with duck multiplier 6.
pub fn kick_pitch(bob: f64, speed: f64, run_pitch: f64, duck: bool) -> f64 {
    (bob * run_pitch * speed * if duck { 6.0 } else { 1.0 }).min(1.2)
}

/// Recoil offset clamps.
pub fn offset_clamp(value: f64, _recoil: f64) -> f64 {
    clamp(value, -14.0, 14.0)
}

/// Offset z clamp.
pub fn offset_z(value: f64) -> f64 {
    clamp(value, -22.0, 30.0)
}

/// Kick angle clamp.
pub fn kick_clamp(value: f64) -> f64 {
    clamp(value, -31.0, 31.0)
}

/// Slow-view reduce: wrap to ±180, clamp ±45, decay toward 0.
pub fn reduce_view(previous: f64, change: f64, dt: f64) -> (f64, f64) {
    let mut value = previous + change;
    if value > 180.0 {
        value -= 360.0;
    }
    if value < -180.0 {
        value += 360.0;
    }
    value = clamp(value, -45.0, 45.0);
    let amount = dt * 1000.0 * if change != 0.0 { 0.05 } else { 0.15 };
    let next = if value > 0.0 {
        (value - amount).max(0.0)
    } else {
        (value + amount).min(0.0)
    };
    (value, next)
}

/// Gun angle x/y/z gains.
pub fn gun_angles(speed: f64, bob: f64, sign: f64, kx: f64, ky: f64, kz: f64) -> [f64; 3] {
    [
        speed * bob * 0.005 + kx * 0.1,
        speed * bob * 0.01 * sign + ky * 0.1,
        -(speed * bob * 0.005 * sign + kz * 0.05),
    ]
}

// ---------------------------------------------------------------------------
// Rerelease orchestration (`src/content/q2/rerelease/view.ts`:
// `q2RereleaseDamageFeedback` / `q2RereleaseBuildView` /
// `q2RereleaseClientAnimation`). The pure kernels above are reused;
// the host supplies the base `q2BuildView` output, combat health,
// body origin/view, weapon kick angles/origin, powerup untils and
// randoms, and owns sound / `noise` emission. Mirrors the
// `q2_view` composition style (`q2_damage_feedback` / `q2_build_view`).
// ---------------------------------------------------------------------------

use crate::q2_view::{
    q2_damage_feedback as base_damage_feedback, q2_build_view as base_build_view,
    BuildViewInputs, BuildViewOutput, BuildViewState, DamageFeedbackState, ViewRules,
};
use quake_core::math::{angle_vectors_rule, AngleMathRule};

fn dot3(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn vec_sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn vec_length(a: [f64; 3]) -> f64 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}

fn vec_normalize(a: [f64; 3]) -> [f64; 3] {
    let len = vec_length(a);
    if len == 0.0 {
        a
    } else {
        [a[0] / len, a[1] / len, a[2] / len]
    }
}

fn native_vectors(view_angles: [f64; 3]) -> ([f64; 3], [f64; 3]) {
    let vectors = angle_vectors_rule(
        quake_contracts::math::Vec3 {
            x: view_angles[0] as f32,
            y: view_angles[1] as f32,
            z: view_angles[2] as f32,
        },
        AngleMathRule::Native,
    );
    (
        [
            vectors.forward.x as f64,
            vectors.forward.y as f64,
            vectors.forward.z as f64,
        ],
        [
            vectors.right.x as f64,
            vectors.right.y as f64,
            vectors.right.z as f64,
        ],
    )
}

/// Rerelease per-player extra state (`Q2RereleasePlayerState` view subset).
#[derive(Clone, Debug, PartialEq)]
pub struct RereleaseExtraState {
    pub flashes: i32,
    pub flash_time: f64,
    pub animation_time: f64,
    pub bob_skip: bool,
    pub quake_time: f64,
    pub slow_view_angles: [f64; 3],
    pub grapple_attached: bool,
}

impl Default for RereleaseExtraState {
    fn default() -> Self {
        Self {
            flashes: 0,
            flash_time: 0.0,
            animation_time: 0.0,
            bob_skip: false,
            quake_time: 0.0,
            slow_view_angles: [0.0, 0.0, 0.0],
            grapple_attached: false,
        }
    }
}

/// `q2RereleaseDamageFeedback` outcome: flashes, pain index, and
/// whether the host should `noise` (pain debounce advanced).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RereleaseDamageOutcome {
    pub flashes: i32,
    pub pain_index: i32,
    pub noise: bool,
}

/// Shared powerup sound suppression (`q2RereleaseBuildView` `shared.game.sound`).
/// Returns true when the rerelease wrapper drops the sound (powerup
/// beep window is not exactly 3.0s remaining).
pub fn rerelease_sound_suppressed(
    path: &str,
    quad_until: f64,
    invuln_until: f64,
    enviro_until: f64,
    breather_until: f64,
    now: f64,
) -> bool {
    let until = match path {
        "items/damage2.wav" => Some(quad_until),
        "items/protect2.wav" => Some(invuln_until),
        "items/airout.wav" => Some(if enviro_until > now {
            enviro_until
        } else {
            breather_until
        }),
        _ => None,
    };
    match until {
        Some(until) => ((until - now) * 1000.0).round() as i64 != 3000,
        None => false,
    }
}

/// Port of `q2RereleaseDamageFeedback`. Runs the base
/// `q2DamageFeedback` first, then applies the rerelease flash,
/// alpha/blend, kick and noise overrides. `frame_seconds` is
/// `game.host.frameSeconds()`; `random` (0..1) feeds the pain variant.
pub fn q2_rerelease_damage_feedback(
    state: &mut DamageFeedbackState,
    extra: &mut RereleaseExtraState,
    pain_index: i32,
    animate_q2: bool,
    ducked: bool,
    health: f64,
    origin: [f64; 3],
    view_angles: [f64; 3],
    now: f64,
    frame_seconds: f64,
    random: f64,
) -> RereleaseDamageOutcome {
    let blood = state.damage_blood;
    let armor = state.damage_armor;
    let power = state.damage_power_armor;
    let kick = state.damage_knockback;
    let total = blood + armor + power;
    let old_alpha = state.damage_alpha;
    let old_pain = state.pain_debounce;
    let result = base_damage_feedback(
        state,
        pain_index,
        animate_q2,
        ducked,
        health,
        origin,
        view_angles,
        now,
        random,
    );
    if result.flashes != 0 {
        extra.flashes = result.flashes;
        extra.flash_time = now + 0.1;
    } else if extra.flash_time < now {
        extra.flashes = 0;
    }
    let mut noise = false;
    if total != 0.0 {
        extra.animation_time = 0.0;
        let count = damage_count(blood, total);
        state.damage_alpha = old_alpha.max(0.0);
        state.damage_alpha = damage_alpha(state.damage_alpha, count, blood);
        state.damage_blend = vec_normalize(damage_blend(blood, armor, power));
        if kick != 0.0 && health > 0.0 {
            let amount = kick_amount(kick, health, count);
            let direction = vec_normalize(vec_sub(state.damage_from, origin));
            let (forward, right) = native_vectors(view_angles);
            state.damage_roll = amount * dot3(direction, right) * 0.3;
            state.damage_pitch = -amount * dot3(direction, forward) * 0.3;
            state.damage_time = now + 0.5 + (0.1 - frame_seconds);
        }
        if state.pain_debounce > old_pain {
            noise = true;
        }
    }
    RereleaseDamageOutcome {
        flashes: extra.flashes,
        pain_index: result.pain_index,
        noise,
    }
}

/// Rerelease build output (`Q2PlayerView` rerelease deltas over base).
#[derive(Clone, Debug, PartialEq)]
pub struct RereleaseViewOutput {
    pub angles: [f64; 3],
    pub offset: [f64; 3],
    pub kick_angles: [f64; 3],
    pub gun_angles: [f64; 3],
    pub blend: [f64; 4],
    pub fov: f64,
    pub underwater: bool,
    pub next_damage_alpha: f64,
    pub next_bonus_alpha: f64,
}

/// Rerelease kick/offset/gun deltas over a base `q2BuildView` output.
/// `base` is the `q2_build_view` result; `randoms` are the three
/// quake-jitter rolls (consumed only when `quake_time > now`).
/// `weapon_name` / `firing` gate the slow-view gun term
/// (heatbeam/grapple while firing suppresses it).
pub struct RereleaseBuildInputs {
    pub base: BuildViewOutput,
    pub velocity: [f64; 3],
    pub view_angles: [f64; 3],
    pub ducked: bool,
    pub dead: bool,
    pub recoil_angles: [f64; 3],
    pub recoil_origin: [f64; 3],
    pub weapon_present: bool,
    pub weapon_name: Option<&'static str>,
    pub firing: bool,
    pub bob_time: f64,
    pub damage_time: f64,
    pub damage_pitch: f64,
    pub damage_roll: f64,
    pub fall_time: f64,
    pub fall_value: f64,
    pub old_view_angles: [f64; 3],
    pub now: f64,
    pub dt: f64,
    pub randoms: [f64; 3],
    pub intermission: bool,
}

/// Port of `q2RereleaseBuildView` rerelease layer. `state_alpha` /
/// `state_bonus` are the pre-base alphas (for dt decay); the caller
/// applies `next_damage_alpha` / `next_bonus_alpha` after.
pub fn q2_rerelease_build_view(
    extra: &mut RereleaseExtraState,
    inputs: &RereleaseBuildInputs,
    rules: ViewRules,
    state_alpha: f64,
    state_bonus: f64,
) -> RereleaseViewOutput {
    let next_damage_alpha = damage_alpha_decay(state_alpha, inputs.dt);
    let next_bonus_alpha = bonus_alpha_decay(state_bonus, inputs.dt);
    let base = &inputs.base;
    if inputs.intermission {
        return RereleaseViewOutput {
            angles: base.angles,
            offset: [0.0, 0.0, 0.0],
            kick_angles: base.kick_angles,
            gun_angles: base.gun_angles,
            blend: base.blend,
            fov: base.fov,
            underwater: base.underwater,
            next_damage_alpha,
            next_bonus_alpha,
        };
    }
    let now = inputs.now;
    let duck = inputs.ducked;
    let bt = bob_time(inputs.bob_time, duck);
    let bob = bob_sine(bt).abs();
    let sign = bob_sign(bt);
    let speed = (inputs.velocity[0] * inputs.velocity[0] + inputs.velocity[1] * inputs.velocity[1]).sqrt();
    // TS bob is `abs(sin(bobTime * PI))`; bob_sine already carries
    // f32 rounding, so abs it here (matches `Math.abs`).
    let fall = kick_ratio(inputs.fall_time, now, 0.3, 0.1 - inputs.dt);
    let damage_ratio = kick_ratio(inputs.damage_time, now, 0.5, 0.1 - inputs.dt);
    let (forward, right) = native_vectors(inputs.view_angles);
    let mut kick = [0.0, 0.0, 0.0];
    if !inputs.dead && !extra.bob_skip {
        let pitch_term = kick_pitch(bob, speed, rules.run_pitch, duck);
        let roll_term = kick_pitch(bob, speed, rules.run_roll, duck);
        kick = [
            inputs.recoil_angles[0]
                + damage_ratio * inputs.damage_pitch
                + fall * inputs.fall_value
                + dot3(inputs.velocity, forward) * rules.run_pitch
                + pitch_term,
            inputs.recoil_angles[1],
            inputs.recoil_angles[2]
                + damage_ratio * inputs.damage_roll
                + dot3(inputs.velocity, right) * rules.run_roll
                + roll_term * sign,
        ];
        if extra.quake_time > now {
            let factor = ((extra.quake_time / now) * 0.25).min(1.0);
            let r = inputs.randoms;
            kick[0] += (r[0] * 2.0 - 1.0) * factor;
            kick[1] += (r[1] * 2.0 - 1.0) * factor;
            kick[2] += (r[2] * 2.0 - 1.0) * factor;
        }
    }
    let mut offset = [0.0, 0.0, 0.0];
    if !extra.bob_skip {
        offset = [
            offset_clamp(inputs.recoil_origin[0], inputs.recoil_origin[0]),
            offset_clamp(inputs.recoil_origin[1], inputs.recoil_origin[1]),
            offset_z(
                -fall * inputs.fall_value * 0.4
                    + (bob * speed * rules.bob_up).min(6.0)
                    + inputs.recoil_origin[2],
            ),
        ];
    }
    let firing_gate = matches!(
        inputs.weapon_name,
        Some("heatbeam") | Some("grapple")
    ) && inputs.firing;
    let mut gun = [0.0, 0.0, 0.0];
    if inputs.weapon_present && !firing_gate {
        let delta = vec_sub(inputs.old_view_angles, base.angles);
        let slow = extra.slow_view_angles;
        let (kx, vx) = reduce_view(slow[0], delta[0], inputs.dt);
        let (ky, vy) = reduce_view(slow[1], delta[1], inputs.dt);
        let (kz, vz) = reduce_view(slow[2], delta[2], inputs.dt);
        extra.slow_view_angles = [vx, vy, vz];
        gun = gun_angles(speed, bob, sign, kx, ky, kz);
    }
    RereleaseViewOutput {
        angles: base.angles,
        offset,
        kick_angles: [
            kick_clamp(kick[0]),
            kick_clamp(kick[1]),
            kick_clamp(kick[2]),
        ],
        gun_angles: gun,
        blend: base.blend,
        fov: base.fov,
        underwater: base.underwater,
        next_damage_alpha,
        next_bonus_alpha,
    }
}

/// Full `q2RereleaseBuildView` sequencing: runs the base `q2BuildView`
/// then layers the rerelease kick/offset/gun over it. `state` is the
/// shared base state (alphas are dt-decayed after, overriding the
/// base fixed-step decay, exactly as TS does). `dt` is
/// `game.host.frameSeconds()`.
pub fn q2_rerelease_build_view_full(
    state: &mut BuildViewState,
    inputs: &BuildViewInputs,
    rules: ViewRules,
    extra: &mut RereleaseExtraState,
    recoil_angles: [f64; 3],
    recoil_origin: [f64; 3],
    weapon_present: bool,
    weapon_name: Option<&'static str>,
    firing: bool,
    randoms: [f64; 3],
    dt: f64,
) -> RereleaseViewOutput {
    let pre_alpha = state.damage_alpha;
    let pre_bonus = state.bonus_alpha;
    let base = base_build_view(state, inputs, rules);
    q2_rerelease_build_view(
        extra,
        &RereleaseBuildInputs {
            base,
            velocity: inputs.velocity,
            view_angles: inputs.view_angles,
            ducked: inputs.ducked,
            dead: state.dead,
            recoil_angles,
            recoil_origin,
            weapon_present,
            weapon_name,
            firing,
            bob_time: state.bob_time,
            damage_time: state.damage_time,
            damage_pitch: state.damage_pitch,
            damage_roll: state.damage_roll,
            fall_time: state.fall_time,
            fall_value: state.fall_value,
            old_view_angles: state.old_view_angles,
            now: inputs.now,
            dt,
            randoms,
            intermission: inputs.intermission,
        },
        rules,
        pre_alpha,
        pre_bonus,
    )
}

/// Rerelease client-animation state (`Q2PlayerState` animation fields).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RereleaseAnimState {
    pub priority: i32,
    pub duck: bool,
    pub run: bool,
    pub end: i32,
}

impl Default for RereleaseAnimState {
    fn default() -> Self {
        Self {
            priority: 0,
            duck: false,
            run: false,
            end: 39,
        }
    }
}

/// Inputs for `q2RereleaseClientAnimation` (`Q2PlayerMovement` subset
/// plus the rerelease grapple gate).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RereleaseAnimInputs {
    pub animate_q2: bool,
    pub gibbed: bool,
    pub grounded: bool,
    pub duck: bool,
    pub run: bool,
    pub grapple_attached: bool,
}

/// Port of `q2RereleaseClientAnimation`. Mutates `state` (+ `frame`
/// and `animation_time` = `extra.animationTime`) exactly as TS.
/// Returns without touching anything when `animateQ2` is off or gibbed.
pub fn q2_rerelease_client_animation(
    state: &mut RereleaseAnimState,
    frame: &mut i32,
    animation_time: &mut f64,
    now: f64,
    inputs: RereleaseAnimInputs,
) {
    if !inputs.animate_q2 || inputs.gibbed {
        return;
    }
    let duck = inputs.duck;
    let run = inputs.run;
    let priority = if state.priority == 6 { 256 } else { state.priority };
    let reversed = (priority & 256) != 0;
    let changed = (duck != state.duck && priority < 5)
        || (run != state.run && priority == 0)
        || (!inputs.grounded && priority <= 1);
    if !changed {
        if *animation_time > now {
            return;
        }
        if (reversed && *frame > state.end) || (!reversed && *frame < state.end) {
            *frame += if reversed { -1 } else { 1 };
            *animation_time = now + 0.1;
            return;
        }
        if priority == 5 {
            return;
        }
        if priority == 2 {
            if !inputs.grounded {
                return;
            }
            state.priority = if duck { 257 } else { 1 };
            *frame = if duck { 71 } else { 68 };
            state.end = if duck { 69 } else { 71 };
            *animation_time = now + 0.1;
            return;
        }
    }
    state.priority = 0;
    state.duck = duck;
    state.run = run;
    *animation_time = now + 0.1;
    if !inputs.grounded && !inputs.grapple_attached {
        state.priority = 2;
        if duck {
            if *frame != 155 {
                *frame = 154;
            }
            state.end = 155;
        } else {
            if *frame != 67 {
                *frame = 66;
            }
            state.end = 67;
        }
    } else if inputs.grounded && run {
        *frame = if duck { 154 } else { 40 };
        state.end = if duck { 159 } else { 45 };
    } else {
        *frame = if duck { 135 } else { 0 };
        state.end = if duck { 153 } else { 39 };
    }
}

#[cfg(test)]
mod q2_rerelease_view_tests {
    use super::*;

    #[test]
    fn feedback() {
        assert_eq!(kick_ratio(5.0, 4.0, 0.5, 0.1), -4.0);
        assert_eq!(kick_ratio(4.0, 4.0, 0.5, 0.1), 0.0);
        assert_eq!(kick_ratio(4.25, 4.0, 0.5, 0.1), 0.5);
        assert_eq!(damage_count(5.0, 8.0), 10.0);
        assert_eq!(damage_count(0.0, 8.0), 2.0);
        assert_eq!(damage_alpha(0.0, 10.0, 5.0), 0.4);
        assert_eq!(damage_alpha(0.2, 2.0, 0.0), 0.2);
        assert_eq!(damage_alpha_decay(0.5, 0.1), 0.44);
        assert_eq!(bonus_alpha_decay(0.05, 0.1), 0.0);
        assert_eq!(damage_blend(0.0, 0.0, 0.0), [0.0, 0.0, 0.0]);
        assert_eq!(damage_blend(10.0, 10.0, 0.0), [15.5, 0.5, 0.5]);
        assert_eq!(kick_amount(10.0, 100.0, 4.0), 10.0);
    }

    #[test]
    fn bob_and_kick() {
        assert_eq!(bob_time(2.0, true), 8.0);
        assert_eq!(bob_time(2.0, false), 2.0);
        assert!((bob_sine(0.5) - 1.0).abs() < 1e-9);
        assert_eq!(bob_sign(2.5), 1.0);
        assert_eq!(bob_sign(3.5), -1.0);
        assert_eq!(kick_pitch(1.0, 100.0, 0.002, false), 0.2);
        assert_eq!(kick_pitch(1.0, 10000.0, 0.002, false), 1.2);
        assert_eq!(offset_clamp(20.0, 0.0), 14.0);
        assert_eq!(offset_z(50.0), 30.0);
        assert_eq!(kick_clamp(40.0), 31.0);
        let (kick, next) = reduce_view(10.0, 0.0, 0.1);
        assert_eq!(kick, 10.0);
        assert_eq!(next, 0.0);
        assert_eq!(gun_angles(100.0, 1.0, 1.0, 0.0, 0.0, 0.0), [0.5, 1.0, -0.5]);
    }
}
