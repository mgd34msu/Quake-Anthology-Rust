// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 projectile step kernels. Pure core of
//! `src/content/q3/base/game/projectile.ts` (G_RunMissile et al): launch
//! timing, bounce/reflection gates, and step ordering.

pub const EF_BOUNCE_HALF: i32 = 0x20;
pub const EF_BOUNCE_MASK: i32 = 0x30;
pub const EVENT_VALID_MSEC: i32 = 300;
pub const SURF_NOIMPACT: i32 = 16;
pub const SETTLE_PLANE_Z: f64 = 0.2;
pub const SETTLE_MAX_SPEED: f64 = 40.0;
pub const LAUNCH_BACKDATE: i32 = 50;
pub const WP_PROX_LAUNCHER: i32 = 12;
pub const TR_GRAVITY: i32 = 1;
pub const TR_LINEAR: i32 = 2;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Launch expiry: (time + duration) wrapping.
pub fn launch_expires(time: i32, duration: i32) -> i32 {
    time.wrapping_add(duration)
}

/// Launch trajectory time: (time - 50) wrapping.
pub fn launch_time(time: i32) -> i32 {
    time.wrapping_sub(LAUNCH_BACKDATE)
}

/// Launch delta: snapped direction * speed.
pub fn launch_delta(direction: [f64; 3], speed: f64) -> [f64; 3] {
    let scaled = [
        direction[0] * speed,
        direction[1] * speed,
        direction[2] * speed,
    ];
    [
        scaled[0] as i32 as f64,
        scaled[1] as i32 as f64,
        scaled[2] as i32 as f64,
    ]
}

/// Launch trajectory type.
pub fn trajectory_type(gravity: bool) -> i32 {
    if gravity {
        TR_GRAVITY
    } else {
        TR_LINEAR
    }
}

/// Bounce gate: flags 0x30 set and target not damageable.
pub fn bounce_on_impact(flags: i32, damageable: bool) -> bool {
    (flags & EF_BOUNCE_MASK) != 0 && !damageable
}

/// Reflection gate: damageable invulnerable player, not prox weapon.
pub fn reflection_on_impact(damageable: bool, invulnerable: bool, weapon: i32) -> bool {
    damageable && invulnerable && weapon != WP_PROX_LAUNCHER
}

/// Settle gate: shallow planes with slow deltas settle.
pub fn settle_bounce(plane_z: f64, delta_len: f64, half: bool) -> bool {
    half && plane_z > f(SETTLE_PLANE_Z) && delta_len < SETTLE_MAX_SPEED
}

/// Event validity: within 300 ms of the event time.
pub fn event_valid(time: i32, event_time: i32) -> bool {
    (time.wrapping_sub(event_time)) <= EVENT_VALID_MSEC
}

/// No-impact surface gate.
pub fn no_impact(surface_flags: i32) -> bool {
    (surface_flags & SURF_NOIMPACT) != 0
}

/// `q3LaunchProjectile` in `projectile.ts`: expiry, backdated trajectory
/// time, snapped launch delta, and trajectory kind in one value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LaunchSpec {
    pub expires: i32,
    pub trajectory_time: i32,
    pub base: [f64; 3],
    pub delta: [f64; 3],
    pub trajectory_kind: i32,
}

pub fn launch_spec(
    start: [f64; 3],
    direction: [f64; 3],
    speed: f64,
    gravity: bool,
    duration: i32,
    time: i32,
) -> LaunchSpec {
    LaunchSpec {
        expires: launch_expires(time, duration),
        trajectory_time: launch_time(time),
        base: start,
        delta: launch_delta(direction, speed),
        trajectory_kind: trajectory_type(gravity),
    }
}

/// `q3ImpactProjectile` direct-hit fallback: a zero velocity becomes
/// horizontal (`(x, y, 1)`) so the damage direction stays valid.
pub fn direct_velocity_fallback(velocity: [f64; 3]) -> [f64; 3] {
    let length =
        (velocity[0] * velocity[0] + velocity[1] * velocity[1] + velocity[2] * velocity[2]).sqrt();
    if length == 0.0 {
        [velocity[0], velocity[1], 1.0]
    } else {
        velocity
    }
}
