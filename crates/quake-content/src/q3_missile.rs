// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 missile kernels. Pure core of
//! `src/content/q3/base/game/missile.ts` + `ballistics-math.ts` +
//! `projectile.ts` + `movement/q3/grapple.ts`: missile parameter tables,
//! snap vectors, launch timing, bounce and prox/nail/grapple terms.

pub const MASK_SHOT: i32 = 0x1 | 0x200_0000 | 0x400_0000;
pub const EF_BOUNCE_HALF: i32 = 0x20;
pub const EF_NODRAW: i32 = 0x80;
pub const EF_TICKING: i32 = 2;
pub const SURF_METALSTEPS: i32 = 0x1000;
pub const TR_GRAVITY: i32 = 1;
pub const TR_LINEAR: i32 = 2;
pub const WP_GRENADE_LAUNCHER: i32 = 4;
pub const WP_ROCKET_LAUNCHER: i32 = 5;
pub const WP_PLASMAGUN: i32 = 8;
pub const WP_BFG: i32 = 9;
pub const WP_GRAPPLING_HOOK: i32 = 10;
pub const WP_NAILGUN: i32 = 11;
pub const WP_PROX_LAUNCHER: i32 = 12;
pub const PROX_SPEED: f64 = 700.0;
pub const PROX_DURATION: i32 = 3000;
pub const PROX_TRIGGER_DELAY: i32 = 500;
pub const PROX_STUCK_DELAY: i32 = 2000;
pub const PROX_STUCK_DELAY_INVULN: i32 = 10000;
pub const PROX_JUICED_DAMAGE: i32 = 1000;
pub const NAIL_DURATION: i32 = 10000;
pub const NAIL_DIRECT: i32 = 20;
pub const NAIL_METHOD: i32 = 23;
pub const NAIL_SPREAD: f64 = 500.0;
pub const NAIL_REACH_METERS: f64 = 8192.0;
pub const NAIL_SPEED_BASE: f64 = 555.0;
pub const NAIL_SPEED_RAND: f64 = 1800.0;
pub const GRAPPLE_METHOD_BASE: i32 = 23;
pub const GRAPPLE_METHOD_MISSIONPACK: i32 = 28;
pub const GRAPPLE_SPEED: f64 = 800.0;
pub const GRAPPLE_LIFETIME: i32 = 10000;
pub const GRAPPLE_THINK_INTERVAL: i32 = 100;
pub const GRAPPLE_PULL_OFFSET: f64 = 16.0;
pub const BULLET_RANGE: f64 = 131072.0;
pub const SHOTGUN_PELLETS: i32 = 11;
pub const SHOTGUN_SPREAD: f64 = 700.0;
pub const LAUNCH_BACKDATE: i32 = 50;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

pub type MissileParams = (f64, i32, bool, i32, i32, f64, i32, i32);

/// Missile parameters (speed, duration, gravity, direct, splash, radius,
/// method, splash method) for the four projectile weapons.
pub fn missile_parameters(weapon: i32) -> Option<MissileParams> {
    match weapon {
        WP_GRENADE_LAUNCHER => Some((700.0, 2500, true, 100, 100, 150.0, 4, 5)),
        WP_ROCKET_LAUNCHER => Some((900.0, 15000, false, 100, 100, 120.0, 6, 7)),
        WP_PLASMAGUN => Some((2000.0, 10000, false, 20, 15, 20.0, 8, 9)),
        WP_BFG => Some((2000.0, 10000, false, 100, 100, 120.0, 12, 13)),
        _ => None,
    }
}

/// Snap a vector to ints (truncation towards zero per axis).
pub fn snap_vector(value: [f64; 3]) -> [f64; 3] {
    [
        value[0] as i32 as f64,
        value[1] as i32 as f64,
        value[2] as i32 as f64,
    ]
}

/// Snap a vector towards another (truncation plus one unless descending).
pub fn snap_vector_towards(value: [f64; 3], toward: [f64; 3]) -> [f64; 3] {
    let axis = |v: f64, to: f64| -> f64 { ((v as i32) + if to <= v { 0 } else { 1 }) as f64 };
    [
        axis(value[0], toward[0]),
        axis(value[1], toward[1]),
        axis(value[2], toward[2]),
    ]
}

/// Launch expiry: (time + duration) wrapping.
pub fn launch_expires(time: i32, duration: i32) -> i32 {
    time.wrapping_add(duration)
}

/// Launch trajectory time: (time - 50) wrapping.
pub fn launch_time(time: i32) -> i32 {
    time.wrapping_sub(LAUNCH_BACKDATE)
}

/// Launch trajectory delta: snapped direction * speed.
pub fn launch_delta(direction: [f64; 3], speed: f64) -> [f64; 3] {
    snap_vector([
        direction[0] * speed,
        direction[1] * speed,
        direction[2] * speed,
    ])
}

/// Trajectory type for a launch: gravity or linear.
pub fn trajectory_type(gravity: bool) -> i32 {
    if gravity {
        TR_GRAVITY
    } else {
        TR_LINEAR
    }
}

/// Bounce velocity: reflect off the plane, halvings at 0.65.
pub fn bounce_velocity(velocity: [f64; 3], normal: [f64; 3], half: bool) -> [f64; 3] {
    let dot = velocity[0] * normal[0] + velocity[1] * normal[1] + velocity[2] * normal[2];
    let mut delta = [
        velocity[0] + normal[0] * (-2.0 * dot),
        velocity[1] + normal[1] * (-2.0 * dot),
        velocity[2] + normal[2] * (-2.0 * dot),
    ];
    if half {
        delta = [delta[0] * 0.65, delta[1] * 0.65, delta[2] * 0.65];
    }
    delta
}

/// Bounce rest gate: shallow planes with slow deltas settle.
pub fn bounce_rests(plane_z: f64, delta_len: f64, half: bool) -> bool {
    half && plane_z > f(0.2) && delta_len < 40.0
}

/// Bullet endpoint offset: sin/cos angle pairs times spread * 16.
pub fn bullet_offsets(angle: f64, crandom_v: f64, crandom_h: f64, spread: f64) -> (f64, f64) {
    let vertical = f(f(f(f(angle.sin()) * crandom_v) * spread) * 16.0);
    let horizontal = f(f(f(f(angle.cos()) * crandom_h) * spread) * 16.0);
    (horizontal, vertical)
}

/// Shotgun pellet offset: crandom * 700 * 16.
pub fn shotgun_offset(crandom: f64) -> f64 {
    f(f(crandom * SHOTGUN_SPREAD) * 16.0)
}

/// Nail velocity speed: 555 + random * 1800.
pub fn nail_speed(unit: f64) -> f64 {
    f(NAIL_SPEED_BASE + f(unit * NAIL_SPEED_RAND))
}

/// Nail endpoint offset: crandom * 500 * 16, reach 8192*16.
pub fn nail_offsets(crandom_v: f64, crandom_h: f64) -> (f64, f64) {
    let vertical = f(f(f(f(crandom_v) * NAIL_SPREAD)) * 16.0);
    let horizontal = f(f(f(f(crandom_h) * NAIL_SPREAD)) * 16.0);
    (horizontal, vertical)
}

/// Grapple pull speed: 10 * distance up to 100, else full grapple speed.
pub fn grapple_pull_speed(distance: f64) -> f64 {
    if distance <= 100.0 {
        f(10.0 * distance)
    } else {
        GRAPPLE_SPEED
    }
}

/// Prox mine splash radius stack factor on re-stick.
pub fn prox_radius_stack(radius: f64) -> f64 {
    f(radius * f(1.5))
}

pub const PROX_SPLASH: i32 = 100;
pub const PROX_RADIUS: f64 = 150.0;
pub const PROX_METHOD: i32 = 25;
pub const PROX_SPLASH_METHOD: i32 = 25;

/// `normalizeDirection` in `missile.ts`: normalize in place; the zero vector
/// stays zero (no division by zero).
pub fn normalize_direction(direction: &mut [f64; 3]) {
    let length =
        (direction[0] * direction[0] + direction[1] * direction[1] + direction[2] * direction[2])
            .sqrt();
    if length != 0.0 {
        direction[0] /= length;
        direction[1] /= length;
        direction[2] /= length;
    }
}

/// `q3MissileHitTime` in `ballistics-math.ts`: fround of the previous time
/// plus the elapsed fraction, converted with QVM range-checked truncation.
pub fn missile_hit_time(previous: i32, time: i32, fraction: f64) -> i32 {
    let elapsed = f(time.wrapping_sub(previous) as f64);
    let stored = f(f(previous as f64) + f(elapsed * f(fraction)));
    if (-2147483648.0..2147483648.0).contains(&stored) {
        stored.trunc() as i32
    } else {
        i32::MIN
    }
}

#[cfg(test)]
mod q3_missile_tests {
    use super::*;

    #[test]
    fn parameters() {
        assert_eq!(MASK_SHOT, 0x1 | 0x2000000 | 0x4000000);
        assert_eq!(EF_BOUNCE_HALF, 0x20);
        assert_eq!(EF_NODRAW, 0x80);
        assert_eq!(EF_TICKING, 2);
        assert_eq!(SURF_METALSTEPS, 0x1000);
        assert_eq!(
            missile_parameters(WP_GRENADE_LAUNCHER),
            Some((700.0, 2500, true, 100, 100, 150.0, 4, 5))
        );
        assert_eq!(
            missile_parameters(WP_ROCKET_LAUNCHER),
            Some((900.0, 15000, false, 100, 100, 120.0, 6, 7))
        );
        assert_eq!(
            missile_parameters(WP_PLASMAGUN),
            Some((2000.0, 10000, false, 20, 15, 20.0, 8, 9))
        );
        assert_eq!(
            missile_parameters(WP_BFG),
            Some((2000.0, 10000, false, 100, 100, 120.0, 12, 13))
        );
        assert_eq!(missile_parameters(WP_NAILGUN), None);
        assert_eq!(trajectory_type(true), TR_GRAVITY);
        assert_eq!(trajectory_type(false), TR_LINEAR);
    }

    #[test]
    fn snaps_and_launches() {
        assert_eq!(snap_vector([1.9, -1.9, 3.0]), [1.0, -1.0, 3.0]);
        assert_eq!(
            snap_vector_towards([1.9, 5.0, 0.0], [3.0, 1.0, 0.0]),
            [2.0, 5.0, 0.0]
        );
        assert_eq!(launch_expires(1000, 2500), 3500);
        assert_eq!(launch_time(1000), 950);
        assert_eq!(launch_delta([1.0, 0.0, 0.0], 700.0), [700.0, 0.0, 0.0]);
        assert_eq!(launch_delta([0.0, 0.0, 1.0], 900.0), [0.0, 0.0, 900.0]);
        // Bounce: falling straight onto the floor reflects up.
        let bounced = bounce_velocity([0.0, 0.0, -100.0], [0.0, 0.0, 1.0], false);
        assert_eq!(bounced, [0.0, 0.0, 100.0]);
        let halved = bounce_velocity([0.0, 0.0, -100.0], [0.0, 0.0, 1.0], true);
        assert!((halved[2] - 65.0).abs() < 1e-9);
        assert!(bounce_rests(0.5, 30.0, true));
        assert!(!bounce_rests(0.1, 30.0, true));
        assert!(!bounce_rests(0.5, 50.0, true));
        assert!(!bounce_rests(0.5, 30.0, false));
    }

    #[test]
    fn spreads_and_special() {
        let (h, v) = bullet_offsets(0.0, 1.0, -1.0, 200.0);
        assert_eq!(h, -3200.0);
        assert_eq!(v, 0.0);
        assert_eq!(shotgun_offset(1.0), 11200.0);
        assert_eq!(shotgun_offset(0.5), 5600.0);
        assert_eq!(nail_speed(0.5), 1455.0);
        assert_eq!(nail_speed(0.0), 555.0);
        let (nh, nv) = nail_offsets(0.5, -0.5);
        assert_eq!(nh, -4000.0);
        assert_eq!(nv, 4000.0);
        assert_eq!(grapple_pull_speed(50.0), 500.0);
        assert_eq!(grapple_pull_speed(100.0), 1000.0);
        assert_eq!(grapple_pull_speed(200.0), 800.0);
        assert_eq!(prox_radius_stack(100.0), 150.0);
        assert_eq!(GRAPPLE_SPEED, 800.0);
        assert_eq!(GRAPPLE_LIFETIME, 10000);
        assert_eq!(GRAPPLE_THINK_INTERVAL, 100);
        assert_eq!(GRAPPLE_PULL_OFFSET, 16.0);
        assert_eq!(PROX_SPEED, 700.0);
        assert_eq!(PROX_DURATION, 3000);
        assert_eq!(PROX_TRIGGER_DELAY, 500);
        assert_eq!(PROX_STUCK_DELAY, 2000);
        assert_eq!(PROX_STUCK_DELAY_INVULN, 10000);
        assert_eq!(PROX_JUICED_DAMAGE, 1000);
        assert_eq!(NAIL_DURATION, 10000);
        assert_eq!(NAIL_DIRECT, 20);
        assert_eq!(NAIL_METHOD, 23);
        assert_eq!(BULLET_RANGE, 131072.0);
        assert_eq!(SHOTGUN_PELLETS, 11);
        assert_eq!(SHOTGUN_SPREAD, 700.0);
        assert_eq!(LAUNCH_BACKDATE, 50);
    }

    #[test]
    fn prox_and_normalize() {
        assert_eq!(PROX_SPLASH, 100);
        assert_eq!(PROX_RADIUS, 150.0);
        assert_eq!(PROX_METHOD, 25);
        assert_eq!(PROX_SPLASH_METHOD, 25);
        let mut dir = [3.0f64, 4.0, 0.0];
        normalize_direction(&mut dir);
        assert!((dir[0] - 0.6).abs() < 1e-9);
        assert!((dir[1] - 0.8).abs() < 1e-9);
        let mut zero = [0.0f64, 0.0, 0.0];
        normalize_direction(&mut zero);
        assert_eq!(zero, [0.0, 0.0, 0.0]);
        assert_eq!(missile_hit_time(1000, 1100, 0.5), 1050);
        assert_eq!(missile_hit_time(1000, 1100, 1.0), 1100);
        assert_eq!(missile_hit_time(1000, 1100, 0.0), 1000);
        assert_eq!(missile_hit_time(1000, 1200, 0.25), 1050);
    }
}

// --- Live layer: MissileRuntime host seam ---
// Port of `MissileHost` / `MissileRuntime` fire/launch/step decisions in
// `src/content/q3/base/game/missile.ts` over the kernels above.
// Actor/body/world effects stay host-bound.

/// `MissileHost` in `missile.ts` (subset: time + expiry + bounce gates).
#[derive(Clone, Copy, Debug)]
pub struct MissileHost {
    pub time: i32,
    pub previous_time: i32,
    pub missionpack: bool,
}

/// `fire*` launch bundle over `missile_parameters`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LaunchBundle {
    pub speed: f64,
    pub duration: i32,
    pub gravity: bool,
    pub direct: i32,
    pub splash: i32,
    pub radius: f64,
    pub method: i32,
    pub splash_method: i32,
    pub expires: i32,
    pub trajectory_time: i32,
    pub trajectory_type: i32,
    pub delta: [f64; 3],
}

/// `WeaponRuntime::attack` launch assembly decision.
pub fn launch_bundle(weapon: i32, time: i32, direction: [f64; 3]) -> Option<LaunchBundle> {
    let (speed, duration, gravity, direct, splash, radius, method, splash_method) =
        missile_parameters(weapon)?;
    Some(LaunchBundle {
        speed,
        duration,
        gravity,
        direct,
        splash,
        radius,
        method,
        splash_method,
        expires: launch_expires(time, duration),
        trajectory_time: launch_time(time),
        trajectory_type: trajectory_type(gravity),
        delta: launch_delta(direction, speed),
    })
}

/// Prox mine trigger delay stack.
pub fn prox_trigger_time(time: i32) -> i32 {
    time.wrapping_add(PROX_TRIGGER_DELAY)
}

/// Grapple think interval step.
pub fn grapple_think_time(time: i32) -> i32 {
    time.wrapping_add(GRAPPLE_THINK_INTERVAL)
}

/// Missile hit-time emission (`q3MissileHitTime`).
pub fn hit_time(previous: i32, time: i32, fraction: f64) -> i32 {
    missile_hit_time(previous, time, fraction)
}

/// Impact event selection for missile misses.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MissileEvent {
    Bounce,
    MissMetal,
    Miss,
}

pub fn miss_event(surface_flags: i32) -> MissileEvent {
    if (surface_flags & SURF_METALSTEPS) != 0 {
        MissileEvent::MissMetal
    } else {
        MissileEvent::Miss
    }
}

// ---------------------------------------------------------------------------
// Live layer: MissileRuntime fire/launch over EntityPool.
// Ports `MissileRuntime.fire*` + `launch` in
// `src/content/q3/base/game/missile.ts`: direction normalization,
// parameter lookup, spawn, and field assignment. Body/behavior
// mirrors (`bodies.write`, `weaponBehavior.launch`) stay host-bound.
// ---------------------------------------------------------------------------

/// `MissileRuntime.launch` schedule/fields mirrored onto a pool slot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LaunchedMissile {
    pub slot: usize,
    pub classname: &'static str,
    pub expires: i32,
    pub delta: [f64; 3],
}

/// Classname for the four projectile weapons (`fireRocket` etc.).
pub fn missile_classname(weapon: i32) -> Option<&'static str> {
    match weapon {
        WP_GRENADE_LAUNCHER => Some("grenade"),
        WP_ROCKET_LAUNCHER => Some("rocket"),
        WP_PLASMAGUN => Some("plasma"),
        WP_BFG => Some("bfg"),
        _ => None,
    }
}

/// `fire*` launch over `EntityPool`: normalize the direction in the
/// source's sense, assemble the bundle, spawn the bolt, and assign
/// classname / damage / expiry / movedir. Unknown weapons fail
/// (the source `q3MissileParameters` throw). Grenades carry
/// `EF_BOUNCE_HALF` like `fireGrenade`.
pub fn launch_missile(
    pool: &mut crate::game_state::EntityPool,
    map_start_time: i32,
    now: i32,
    weapon: i32,
    origin: quake_contracts::math::Vec3,
    direction: [f64; 3],
) -> Result<LaunchedMissile, String> {
    let mut normalized = direction;
    normalize_direction(&mut normalized);
    let bundle = launch_bundle(weapon, now, normalized)
        .ok_or_else(|| format!("Unknown projectile weapon: {weapon}"))?;
    let classname =
        missile_classname(weapon).ok_or_else(|| format!("Unknown projectile weapon: {weapon}"))?;
    let slot = pool.spawn(map_start_time, now as i64);
    {
        let bolt = &mut pool.entities[slot];
        bolt.classname = Some(classname.to_string());
        bolt.damage = bundle.direct;
        bolt.splash_damage = bundle.splash;
        bolt.splash_radius = bundle.radius as i32;
        bolt.method_of_death = bundle.method;
        bolt.splash_method_of_death = bundle.splash_method;
        bolt.movedir = quake_contracts::math::Vec3 {
            x: bundle.delta[0] as f32,
            y: bundle.delta[1] as f32,
            z: bundle.delta[2] as f32,
        };
        crate::game_state::set_origin(bolt, origin);
        bolt.nextthink = bundle.expires;
        if weapon == WP_GRENADE_LAUNCHER {
            bolt.flags = EF_BOUNCE_HALF;
        }
    }
    Ok(LaunchedMissile {
        slot,
        classname,
        expires: bundle.expires,
        delta: bundle.delta,
    })
}

#[cfg(test)]
mod live_missile_tests {
    use super::*;

    #[test]
    fn launch_and_events() {
        let bundle = launch_bundle(WP_ROCKET_LAUNCHER, 1000, [1.0, 0.0, 0.0]).unwrap();
        assert_eq!(bundle.speed, 900.0);
        assert_eq!(bundle.expires, 16000);
        assert_eq!(bundle.trajectory_time, 950);
        assert_eq!(bundle.delta, [900.0, 0.0, 0.0]);
        assert!(launch_bundle(WP_NAILGUN, 1000, [1.0, 0.0, 0.0]).is_none());
        let grenade = launch_bundle(WP_GRENADE_LAUNCHER, 1000, [0.0, 0.0, 1.0]).unwrap();
        assert_eq!(grenade.trajectory_type, TR_GRAVITY);
        assert_eq!(prox_trigger_time(1000), 1500);
        assert_eq!(grapple_think_time(1000), 1100);
        assert_eq!(hit_time(1000, 1100, 0.5), 1050);
        assert_eq!(miss_event(0x1000), MissileEvent::MissMetal);
        assert_eq!(miss_event(0), MissileEvent::Miss);
        let host = MissileHost {
            time: 1000,
            previous_time: 950,
            missionpack: false,
        };
        assert_eq!(host.time, 1000);
    }

    #[test]
    fn launch_mutates_pool() {
        use quake_contracts::math::Vec3;
        let mut pool = crate::game_state::EntityPool::new("baseq3", 4);
        let origin = Vec3 { x: 1.0, y: 2.0, z: 3.0 };
        let launched = launch_missile(&mut pool, 0, 1000, WP_ROCKET_LAUNCHER, origin, [10.0, 0.0, 0.0]).unwrap();
        assert_eq!(launched.classname, "rocket");
        assert_eq!(launched.expires, 16000);
        let bolt = pool.get(launched.slot as i32).unwrap();
        assert!(bolt.inuse);
        assert_eq!(bolt.classname.as_deref(), Some("rocket"));
        assert_eq!(bolt.damage, 100);
        assert_eq!(bolt.splash_damage, 100);
        assert_eq!(bolt.splash_radius, 120);
        assert_eq!(bolt.nextthink, 16000);
        // Direction was normalized before delta computation.
        assert!((bolt.movedir.x - 900.0).abs() < 0.01);
        assert_eq!(bolt.origin.x, 1.0);
        let grenade = launch_missile(&mut pool, 0, 1000, WP_GRENADE_LAUNCHER, origin, [0.0, 0.0, 5.0]).unwrap();
        assert_eq!(grenade.classname, "grenade");
        let grenade = pool.get(grenade.slot as i32).unwrap();
        assert_eq!(grenade.flags, EF_BOUNCE_HALF);
        assert!((grenade.movedir.z - 700.0).abs() < 0.01);
        assert!(launch_missile(&mut pool, 0, 1000, WP_NAILGUN, origin, [1.0, 0.0, 0.0]).is_err());
        assert_eq!(missile_classname(WP_PLASMAGUN), Some("plasma"));
        assert_eq!(missile_classname(WP_BFG), Some("bfg"));
    }
}
