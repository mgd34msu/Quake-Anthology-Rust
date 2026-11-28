// SPDX-License-Identifier: GPL-2.0-or-later
//! Aim tracker. Port of `bots/behavior/rerelease/aim.ts` (pure).

use super::math::{angle_delta, angle_mod, clamp, vector_to_angles};

pub struct BotAimingSettings {
    pub max_acceleration: f64,
    pub spring_stiffness: f64,
    pub damping: f64,
    pub velocity_offset: f64,
    pub lead_targets: bool,
    pub modifier_max_angle: f64,
    pub modifier_apply_time: f64,
    pub modifier_accel_scalar: f64,
    pub modifier_spring_scalar: f64,
    pub modifier_damping_scalar: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BotAimState {
    pub pitch: f64,
    pub yaw: f64,
    pub pitch_velocity: f64,
    pub yaw_velocity: f64,
    pub modifier_until: f64,
}

impl BotAimState {
    pub fn new(pitch: f64, yaw: f64) -> Self {
        BotAimState {
            pitch,
            yaw,
            pitch_velocity: 0.0,
            yaw_velocity: 0.0,
            modifier_until: 0.0,
        }
    }
}

pub fn aim_lead_point(
    target: (f64, f64, f64),
    target_velocity: (f64, f64, f64),
    settings: &BotAimingSettings,
) -> (f64, f64, f64) {
    if settings.velocity_offset == 0.0 {
        return target;
    }
    (
        target.0 + settings.velocity_offset * target_velocity.0,
        target.1 + settings.velocity_offset * target_velocity.1,
        target.2 + settings.velocity_offset * target_velocity.2,
    )
}

pub fn aim_step(
    state: &mut BotAimState,
    ideal_dir: (f64, f64, f64),
    settings: &BotAimingSettings,
    dt: f64,
    now: f64,
) -> (f64, f64) {
    if dt <= 0.0 {
        return (state.pitch, state.yaw);
    }
    let ideal = vector_to_angles(ideal_dir.0, ideal_dir.1, ideal_dir.2);
    let pitch_error = angle_delta(state.pitch, ideal.0);
    let yaw_error = angle_delta(state.yaw, ideal.1);
    let worst = pitch_error.abs().max(yaw_error.abs());
    if settings.modifier_apply_time > 0.0
        && settings.modifier_max_angle > 0.0
        && worst > settings.modifier_max_angle
    {
        state.modifier_until = now + settings.modifier_apply_time;
    }
    let modified = state.modifier_until > now;
    let max_speed = settings.max_acceleration
        * if modified {
            settings.modifier_accel_scalar
        } else {
            1.0
        };
    let stiffness = settings.spring_stiffness
        * if modified {
            settings.modifier_spring_scalar
        } else {
            1.0
        };
    let damping = settings.damping
        * if modified {
            settings.modifier_damping_scalar
        } else {
            1.0
        };
    let omega = stiffness.max(1.0).sqrt();
    let substeps = (1.0f64).max(((dt * omega) / 0.25).ceil()).min(64.0) as usize;
    let h = dt / substeps as f64;
    let advance = |angle: f64, velocity: f64, error_to: f64| -> (f64, f64) {
        let mut a = angle;
        let mut v = velocity;
        for _ in 0..substeps {
            let error = error_to - (a - angle);
            let accel = stiffness * error - damping * v;
            v += accel * h;
            if max_speed > 0.0 {
                v = clamp(v, -max_speed, max_speed);
            }
            a += v * h;
        }
        (a, v)
    };
    let (p_angle, p_vel) = advance(state.pitch, state.pitch_velocity, pitch_error);
    let (y_angle, y_vel) = advance(state.yaw, state.yaw_velocity, yaw_error);
    state.pitch = clamp(p_angle, -80.0, 80.0);
    state.pitch_velocity = if state.pitch == p_angle { p_vel } else { 0.0 };
    state.yaw = angle_mod(y_angle);
    state.yaw_velocity = y_vel;
    (state.pitch, state.yaw)
}

pub fn aim_error(state: &BotAimState, ideal_dir: (f64, f64, f64)) -> f64 {
    let ideal = vector_to_angles(ideal_dir.0, ideal_dir.1, ideal_dir.2);
    angle_delta(state.pitch, ideal.0)
        .abs()
        .max(angle_delta(state.yaw, ideal.1).abs())
}

impl From<&super::data::botdata::BotAimingSettings2> for BotAimingSettings {
    fn from(s: &super::data::botdata::BotAimingSettings2) -> Self {
        BotAimingSettings {
            max_acceleration: s.max_acceleration,
            spring_stiffness: s.spring_stiffness,
            damping: s.damping,
            velocity_offset: s.velocity_offset,
            lead_targets: s.lead_targets,
            modifier_max_angle: s.modifier_max_angle,
            modifier_apply_time: s.modifier_apply_time,
            modifier_accel_scalar: s.modifier_accel_scalar,
            modifier_spring_scalar: s.modifier_spring_scalar,
            modifier_damping_scalar: s.modifier_damping_scalar,
        }
    }
}
