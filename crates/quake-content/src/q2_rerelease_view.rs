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
