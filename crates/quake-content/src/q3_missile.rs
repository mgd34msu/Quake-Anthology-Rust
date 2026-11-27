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

/// `MissileDirection` in `missile.ts`: mutable direction normalized in
/// place by every `fire_*`. Distinct from the immutable `Vec3` read it
/// becomes after normalization.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MissileDirection {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl MissileDirection {
    pub fn new(x: f64, y: f64, z: f64) -> Self {
        Self { x, y, z }
    }

    pub fn from_array(value: [f64; 3]) -> Self {
        Self {
            x: value[0],
            y: value[1],
            z: value[2],
        }
    }

    pub fn to_array(self) -> [f64; 3] {
        [self.x, self.y, self.z]
    }

    /// Normalize in place; the zero vector stays zero.
    pub fn normalize(&mut self) -> [f64; 3] {
        normalize_missile_direction(self)
    }
}

/// `normalizeDirection` in `missile.ts`: normalizes the
/// `MissileDirection` in place and returns the normalized read.
pub fn normalize_missile_direction(direction: &mut MissileDirection) -> [f64; 3] {
    let mut array = direction.to_array();
    normalize_direction(&mut array);
    *direction = MissileDirection::from_array(array);
    array
}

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

// --- Live layer: MissileRuntime host seam ---
// Port of `MissileHost` / `MissileRuntime` fire/launch/step decisions in
// `src/content/q3/base/game/missile.ts` over the kernels above.
// Actor/body/world effects stay host-bound.

/// `MissileHost` state in `missile.ts` (subset: time + expiry + bounce
/// gates). Renamed from `MissileHost` to avoid colliding with the
/// `MissileHost` trait seam below.
#[derive(Clone, Copy, Debug)]
pub struct MissileHostState {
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

// ---------------------------------------------------------------------------
// Live layer: MissileRuntime host-loop dispatch.
// Port of live `MissileRuntime` host/registration behavior in
// `src/content/q3/base/game/missile.ts`: projectile registry, released()
// cleanup, runOwned/step/bounce/explode/impact dispatch, specialImpact
// (prox stick / grapple attach), hookThink/hookFree, proximity*
// (activate/trigger/explode/die/player), fire* launch, save
// capture/restore, and bindSaveCallbacks think/touch routing over
// `EntityPool`. Sibling crate pattern: trait host seam for effects with
// no pool field, returned plans for pure decisions, registered named
// callbacks for think/touch routing.
//
// `q3_game_runtime::MissileRuntime` keeps the fire/step decision kernels;
// this runtime adds the stateful host-loop dispatch (registry + pool
// mutations + host seams). `weaponBehavior`/body orientation (`bodies`,
// `apos`, `eType`, `s.pos`, `mins`/`maxs`, `svFlags`, callback refs) have
// no `EntityPool` field and stay host-bound: body steps and behavior
// launches flow through `MissileHost::{step_body,launch_behavior}`, the
// client grapple `hook` slot through `{grapple_hook,set_grapple_hook}`,
// traces/damage through the seam, and the actor-id save mapping through
// pool `SavedMissile` records (the pool has no `s.pos`, so the saved
// record also persists the trajectory snapshot TS re-reads live).
// ---------------------------------------------------------------------------

use crate::game_state::EntityPool;
use crate::q3_projectile as projectile;
use crate::q3_weapon::{EV_MISSILE_HIT, EV_MISSILE_MISS};
use crate::{evaluate_trajectory, evaluate_trajectory_delta, Trajectory, TrajectoryType};
use quake_contracts::math::Vec3;

/// `EntityEvent.EV_GRENADE_BOUNCE` (`movement/q3/constants.ts`; no crate
/// const carries it).
pub const EV_GRENADE_BOUNCE: i32 = 44;
/// `EntityEvent.EV_MISSILE_MISS_METAL`.
pub const EV_MISSILE_MISS_METAL: i32 = 52;
/// `EntityEvent.EV_PROXIMITY_MINE_STICK`.
pub const EV_PROXIMITY_MINE_STICK: i32 = 66;
/// `EntityEvent.EV_PROXIMITY_MINE_TRIGGER`.
pub const EV_PROXIMITY_MINE_TRIGGER: i32 = 67;
/// `EntityEvent.EV_JUICED`.
pub const EV_JUICED: i32 = 72;

/// `MoveFlags.GRAPPLE_PULL` (`movement/q3/constants.ts`: 2048). Reused
/// from `quake-movement` where it already exists as `MF_GRAPPLE_PULL`.
pub(crate) use quake_movement::q3_timers::MF_GRAPPLE_PULL as GRAPPLE_PULL;

fn cb(value: [f64; 3]) -> Vec3 {
    Vec3 {
        x: value[0] as f32,
        y: value[1] as f32,
        z: value[2] as f32,
    }
}

fn arr(value: Vec3) -> [f64; 3] {
    [value.x as f64, value.y as f64, value.z as f64]
}

fn magnitude(value: [f64; 3]) -> f64 {
    (value[0] * value[0] + value[1] * value[1] + value[2] * value[2]).sqrt()
}

/// `MissileHost` in `missile.ts`: the live effect seam the host
/// implements. `MissileConstants`/kernels above stay pure; every effect
/// with no `EntityPool` field flows through this trait.
pub trait MissileHost {
    fn host_time(&self) -> i32;
    fn host_previous_time(&self) -> i32;
    /// `combat.product` (`baseq3` / `missionpack`).
    fn host_product(&self) -> &str;
    fn host_game_type(&self) -> i32;
    fn is_missionpack(&self) -> bool;
    fn map_start_time(&self) -> i32;
    /// `missionpack.soundIndex(path)` (index lookup, no I/O).
    fn play_sound(&self, path: &str) -> i32;
    /// `MissionpackMissileServices.proxMineTimeout`.
    fn prox_mine_timeout(&self) -> i32;
    /// `missionpack.random.random()`.
    fn nail_random(&self) -> f64;
    /// `missionpack.random.crandom()`.
    fn nail_crandom(&self) -> f64;
    /// `combat.spatial.traceActor` (box mins/maxs have no pool field).
    fn trace(&self, start: [f64; 3], end: [f64; 3], pass: Option<i32>) -> MissileTrace;
    /// `host.target(actor)` reads (damageable/player/invulnerable).
    fn target_info(&self, slot: usize) -> Option<MissileTarget>;
    /// `damage()` with the projectile inflictor.
    fn damage(
        &mut self,
        target: usize,
        owner: i32,
        direction: [f64; 3],
        point: [f64; 3],
        amount: i32,
        no_knockback: bool,
        method: i32,
    );
    /// `radiusDamage()`; returns true on a hit (accuracy gate).
    fn radius_damage(
        &mut self,
        origin: [f64; 3],
        owner: i32,
        amount: i32,
        radius: i32,
        ignore: Option<usize>,
        method: i32,
    ) -> bool;
    /// `canDamage(combat, other, point)`.
    fn can_damage(&self, other: usize, point: [f64; 3]) -> bool;
    /// `missionpack.invulnerabilityImpact`: `Some` carries the bounce
    /// direction (TS `kind: "hit"`), `None` is a plain miss.
    fn invulnerability_impact(
        &self,
        target: usize,
        direction: [f64; 3],
        point: [f64; 3],
    ) -> Option<[f64; 3]>;
    /// `client.hook`: client grapple slot (no pool players field).
    fn grapple_hook(&self, owner: i32) -> Option<usize>;
    fn set_grapple_hook(&mut self, owner: i32, hook: Option<usize>);
    /// Remaining think dispatch (`runThink` for unregistered names).
    fn run_think(&mut self, slot: usize);
    /// `host.move` body write + `apos` mirror (host remainder, noop
    /// default). Un-tumbling only; grenades/prox tumble, like TS.
    fn moved(&mut self, _slot: usize, _origin: [f64; 3], _velocity: [f64; 3]) {}
    /// `weaponBehavior.step` (TS `?.` optional: `None` skips the step).
    fn step_body(&mut self, _slot: usize, _previous_time: i32) -> Option<BodyStep> {
        None
    }
    /// `applyBehaviorLaunch` (`None` skips; host errors mirror the TS
    /// lost-body throw).
    fn launch_behavior(
        &mut self,
        _slot: usize,
        _owner: i32,
        _weapon: i32,
    ) -> Result<Option<BodyStep>, String> {
        Ok(None)
    }
}

/// `host.trace` result (only reads `missile.ts` performs).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MissileTrace {
    pub fraction: f64,
    pub end: [f64; 3],
    pub surface_flags: i32,
    pub hit: Option<usize>,
    pub normal: [f64; 3],
    /// TS `trace.solidity === "clear"`.
    pub clear: bool,
}

/// `host.target(actor)` reads.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MissileTarget {
    pub damageable: bool,
    pub player: bool,
    pub invulnerable: bool,
    pub accuracy_eligible: bool,
}

/// `weaponBehavior.step/launch` body update.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BodyStep {
    pub origin: [f64; 3],
    pub velocity: [f64; 3],
}

/// `NativeProjectile` in `missile.ts`: pooled missile state. `weapon`,
/// `generic1` (prox team), the trajectory (`s.pos`) and the flight phase
/// (derived from `s.eType`, which has no pool field) live here; damage
/// reads the pool entity, like TS binding to live `bolt` fields.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NativeMissile {
    pub slot: usize,
    pub owner: i32,
    pub pass: Option<i32>,
    pub trigger: Option<usize>,
    pub attached: Option<usize>,
    pub weapon: i32,
    pub generic1: i32,
    /// `s.eType === ET_MISSILE` (`false` once a grapple attaches).
    pub flight: bool,
    pub trajectory: Trajectory,
}

/// `captureSaveState` record (`q3.missiles`): slot-keyed; actor ids map
/// to pool slots (the pool has no `s.pos`, so the trajectory snapshot
/// TS re-reads live is persisted instead). `generic1` (prox team) and the
/// flight phase (`s.eType === ET_MISSILE`) also live only in
/// `NativeMissile`, so they are persisted here: TS re-reads them live
/// from the bolt, and inference from the classname alone would lose the
/// team tag and misclassify a flying hook as attached.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SavedMissile {
    pub slot: usize,
    pub owner: i32,
    pub pass: Option<i32>,
    pub trigger: Option<usize>,
    pub attached: Option<usize>,
    pub generic1: i32,
    pub flight: bool,
    pub trajectory: Trajectory,
}

/// Inverse of the launch classnames (restore binds from the live pool).
fn weapon_from_classname(classname: &str) -> Option<i32> {
    match classname {
        "grenade" => Some(WP_GRENADE_LAUNCHER),
        "rocket" => Some(WP_ROCKET_LAUNCHER),
        "plasma" => Some(WP_PLASMAGUN),
        "bfg" => Some(WP_BFG),
        "hook" => Some(WP_GRAPPLING_HOOK),
        "prox mine" => Some(WP_PROX_LAUNCHER),
        "nail" => Some(WP_NAILGUN),
        _ => None,
    }
}

/// Live `missile.ts` `MissileRuntime` host-loop dispatch over `EntityPool`.
/// Registered think/touch names route through `dispatch_think`/
/// `dispatch_touch`; the host drives them from `EntityPool::run_thinks`
/// (or its own schedule) and owns callback refs, body/persistence, and
/// orientation effects with no pool field.
#[derive(Clone, Debug, Default)]
pub struct MissileRuntime {
    projectiles: std::collections::HashMap<usize, NativeMissile>,
    proximity_triggers: std::collections::HashSet<usize>,
}

impl MissileRuntime {
    pub fn new() -> Self {
        Self::default()
    }

    /// `close()`: drop the registry and the prox-trigger set so a
    /// fresh runtime starts empty. The TS actor-release subscription
    /// (`actors.onRelease`) has no Rust handle — the host drives
    /// `released()` — so only the maps are cleared here.
    pub fn close(&mut self) {
        self.projectiles.clear();
        self.proximity_triggers.clear();
    }

    fn projectile(&self, slot: usize) -> Result<NativeMissile, String> {
        self.projectiles
            .get(&slot)
            .copied()
            .ok_or_else(|| "Missile continuation does not own this actor lifetime".to_string())
    }

    fn live(&self, pool: &EntityPool, slot: usize) -> bool {
        pool.entities.get(slot).is_some_and(|entity| entity.inuse)
    }

    fn accuracy(pool: &mut EntityPool, owner: i32) {
        let owner = owner as usize;
        if let Some(client) = pool.clients.get_mut(owner) {
            client.accuracy_hits = client.accuracy_hits.wrapping_add(1);
        }
    }

    /// `ownerOf(actor)`: the live owner of a projectile slot.
    pub fn owner_of(&self, slot: usize) -> Option<i32> {
        self.projectiles
            .get(&slot)
            .map(|projectile| projectile.owner)
    }

    /// `isProximityTrigger(entity)` (`touch === proximityTouch`).
    /// Prox triggers are tagged at activation; the pool has no touch
    /// field, so `proximity_touch` dispatches on this flag instead.
    pub fn is_proximity_trigger(&self, slot: usize) -> bool {
        self.proximity_triggers.contains(&slot)
    }

    pub fn capture_save(&self) -> Vec<SavedMissile> {
        let mut saved: Vec<SavedMissile> = self
            .projectiles
            .values()
            .map(|projectile| SavedMissile {
                slot: projectile.slot,
                owner: projectile.owner,
                pass: projectile.pass,
                trigger: projectile.trigger,
                attached: projectile.attached,
                generic1: projectile.generic1,
                flight: projectile.flight,
                trajectory: projectile.trajectory,
            })
            .collect();
        saved.sort_by_key(|entry| entry.slot);
        saved
    }

    /// `restoreSaveState`: rebinds live pool records; the source record
    /// must still own the slot (TS actor-equality check).
    pub fn restore_save(
        &mut self,
        pool: &EntityPool,
        saved: Vec<SavedMissile>,
    ) -> Result<(), String> {
        let mut entries: std::collections::HashMap<usize, NativeMissile> =
            std::collections::HashMap::new();
        let saved_len = saved.len();
        for entry in saved {
            let entity = pool
                .entities
                .get(entry.slot)
                .filter(|entity| entity.inuse)
                .ok_or_else(|| {
                    "Missile continuation does not own this actor lifetime".to_string()
                })?;
            let classname = entity.classname.as_deref().unwrap_or("");
            let weapon = weapon_from_classname(classname)
                .ok_or_else(|| format!("Unknown missile classname: {classname}"))?;
            entries.insert(
                entry.slot,
                NativeMissile {
                    slot: entry.slot,
                    owner: entry.owner,
                    pass: entry.pass,
                    trigger: entry.trigger,
                    attached: entry.attached,
                    weapon,
                    generic1: entry.generic1,
                    flight: entry.flight,
                    trajectory: entry.trajectory,
                },
            );
        }
        if entries.len() != saved_len {
            return Err("duplicate native projectile".to_string());
        }
        self.proximity_triggers = entries
            .values()
            .filter_map(|projectile| projectile.trigger)
            .collect();
        self.projectiles = entries;
        Ok(())
    }

    /// `released(actor)`: actor-release cleanup (grapple hook pull
    /// clear, prox ticking clear, trigger free, owner/attached release).
    pub fn released<H: MissileHost>(
        &mut self,
        pool: &mut EntityPool,
        host: &mut H,
        released_slot: usize,
    ) {
        let time = host.host_time();
        for slot in {
            let mut slots: Vec<usize> = self.projectiles.keys().copied().collect();
            slots.sort_unstable();
            slots
        } {
            let Some(projectile) = self.projectiles.get(&slot).copied() else {
                continue;
            };
            if slot == released_slot {
                self.projectiles.remove(&slot);
                if projectile.weapon == WP_GRAPPLING_HOOK
                    && host.grapple_hook(projectile.owner) == Some(slot)
                {
                    host.set_grapple_hook(projectile.owner, None);
                    let owner = projectile.owner as usize;
                    if let Some(client) = pool.clients.get_mut(owner) {
                        client.ps.pm_flags &= !GRAPPLE_PULL;
                    }
                }
                if let Some(target) = projectile.attached {
                    if projectile.weapon == WP_PROX_LAUNCHER
                        && pool
                            .entities
                            .get(target)
                            .and_then(|entity| entity.activator)
                            == Some(slot)
                    {
                        if let Some(target_entity) = pool.entities.get_mut(target) {
                            target_entity.activator = None;
                        }
                        if target < pool.clients.len() {
                            pool.clients[target].ps.e_flags &= !EF_TICKING;
                        }
                    }
                }
                if let Some(trigger) = projectile.trigger {
                    pool.free(trigger, time as i64);
                    self.proximity_triggers.remove(&trigger);
                }
            } else if (projectile.weapon == WP_GRAPPLING_HOOK
                && projectile.owner as usize == released_slot)
                || projectile.attached == Some(released_slot)
            {
                self.release_projectile(pool, host, projectile);
            } else if projectile.trigger == Some(released_slot) {
                if let Some(projectile) = self.projectiles.get_mut(&slot) {
                    projectile.trigger = None;
                }
                if pool.entities.get(slot).and_then(|entity| entity.activator)
                    == Some(released_slot)
                {
                    pool.entities[slot].activator = None;
                }
            }
        }
    }

    /// `releaseProjectile`: frees the entity. The registry entry stays,
    /// mirroring TS lazy cleanup (`runOwned` then reports unowned).
    fn release_projectile<H: MissileHost>(
        &mut self,
        pool: &mut EntityPool,
        host: &H,
        projectile: NativeMissile,
    ) {
        pool.free(projectile.slot, host.host_time() as i64);
    }

    /// `owned(self)`: the launch source must belong to this pool.
    fn owned(&self, pool: &EntityPool, slot: usize) -> Result<(), String> {
        if !self.live(pool, slot) {
            return Err("Missile entity does not belong to this pool".to_string());
        }
        Ok(())
    }

    /// `launch()` shared by every `fire_*`: spawn the bolt, assign live
    /// fields, register the projectile, then run the behavior launch.
    /// Normalize is idempotent, so `fire_*` pass the raw direction and
    /// this normalizes as in TS `fire_*`. `apos`/body orientation stay
    /// host-bound (`MissileHost::moved` + body launch update).
    #[allow(clippy::too_many_arguments)]
    fn spawn_bolt<H: MissileHost>(
        &mut self,
        pool: &mut EntityPool,
        host: &mut H,
        owner_slot: usize,
        weapon: i32,
        classname: &str,
        start: [f64; 3],
        direction: [f64; 3],
        speed: f64,
        duration: i32,
        gravity: bool,
        direct: i32,
        splash: i32,
        radius: f64,
        method: i32,
        splash_method: i32,
    ) -> Result<usize, String> {
        self.owned(pool, owner_slot)?;
        let time = host.host_time();
        let owner_number = pool.entities[owner_slot].number;
        let mut normalized = direction;
        normalize_direction(&mut normalized);
        let slot = pool.spawn(host.map_start_time(), time as i64);
        let delta = launch_delta(normalized, speed);
        {
            let bolt = &mut pool.entities[slot];
            bolt.classname = Some(classname.to_string());
            bolt.nextthink = launch_expires(time, duration);
            bolt.clipmask = MASK_SHOT;
            bolt.owner_num = owner_number;
            bolt.target_ent = None;
            bolt.flags = 0;
            bolt.damage = direct;
            bolt.splash_damage = splash;
            bolt.splash_radius = radius as i32;
            bolt.method_of_death = method;
            bolt.splash_method_of_death = splash_method;
            bolt.movedir = cb(delta);
            if weapon == WP_GRAPPLING_HOOK || weapon == WP_PROX_LAUNCHER {
                bolt.parent = Some(owner_slot);
            }
            crate::game_state::set_origin(bolt, cb(start));
        }
        let trajectory = Trajectory {
            tr_type: if gravity {
                TrajectoryType::Gravity
            } else {
                TrajectoryType::Linear
            },
            time: launch_time(time),
            duration: 0,
            base: cb(start),
            delta: cb(delta),
        };
        self.projectiles.insert(
            slot,
            NativeMissile {
                slot,
                owner: owner_slot as i32,
                pass: Some(owner_slot as i32),
                trigger: None,
                attached: None,
                weapon,
                generic1: 0,
                flight: true,
                trajectory,
            },
        );
        if weapon != WP_NAILGUN {
            self.apply_behavior_launch(pool, host, slot)?;
        }
        Ok(slot)
    }

    /// `applyBehaviorLaunch`: mirrors the body update onto the pool bolt
    /// (`bodies.write` + trajectory/origin). `None` keeps the launch.
    fn apply_behavior_launch<H: MissileHost>(
        &mut self,
        pool: &mut EntityPool,
        host: &mut H,
        slot: usize,
    ) -> Result<(), String> {
        let projectile = self.projectile(slot)?;
        if let Some(update) = host.launch_behavior(slot, projectile.owner, projectile.weapon)? {
            let projectile = self.projectiles.get_mut(&slot).expect("projectile checked");
            projectile.trajectory.base = cb(update.origin);
            projectile.trajectory.delta = cb(update.velocity);
            pool.entities[slot].movedir = cb(update.velocity);
            crate::game_state::set_origin(&mut pool.entities[slot], cb(update.origin));
        }
        Ok(())
    }

    fn fire_spec<H: MissileHost>(
        &mut self,
        pool: &mut EntityPool,
        host: &mut H,
        owner_slot: usize,
        weapon: i32,
        classname: &str,
        start: [f64; 3],
        direction: [f64; 3],
    ) -> Result<usize, String> {
        let (speed, duration, gravity, direct, splash, radius, method, splash_method) =
            missile_parameters(weapon)
                .ok_or_else(|| format!("Unknown projectile weapon: {weapon}"))?;
        self.spawn_bolt(
            pool,
            host,
            owner_slot,
            weapon,
            classname,
            start,
            direction,
            speed,
            duration,
            gravity,
            direct,
            splash,
            radius,
            method,
            splash_method,
        )
    }

    pub fn fire_plasma(
        &mut self,
        pool: &mut EntityPool,
        host: &mut impl MissileHost,
        owner_slot: usize,
        start: [f64; 3],
        direction: [f64; 3],
    ) -> Result<usize, String> {
        self.fire_spec(
            pool,
            host,
            owner_slot,
            WP_PLASMAGUN,
            "plasma",
            start,
            direction,
        )
    }

    pub fn fire_grenade(
        &mut self,
        pool: &mut EntityPool,
        host: &mut impl MissileHost,
        owner_slot: usize,
        start: [f64; 3],
        direction: [f64; 3],
    ) -> Result<usize, String> {
        let slot = self.fire_spec(
            pool,
            host,
            owner_slot,
            WP_GRENADE_LAUNCHER,
            "grenade",
            start,
            direction,
        )?;
        pool.entities[slot].flags = EF_BOUNCE_HALF;
        Ok(slot)
    }

    pub fn fire_rocket(
        &mut self,
        pool: &mut EntityPool,
        host: &mut impl MissileHost,
        owner_slot: usize,
        start: [f64; 3],
        direction: [f64; 3],
    ) -> Result<usize, String> {
        self.fire_spec(
            pool,
            host,
            owner_slot,
            WP_ROCKET_LAUNCHER,
            "rocket",
            start,
            direction,
        )
    }

    pub fn fire_bfg(
        &mut self,
        pool: &mut EntityPool,
        host: &mut impl MissileHost,
        owner_slot: usize,
        start: [f64; 3],
        direction: [f64; 3],
    ) -> Result<usize, String> {
        self.fire_spec(pool, host, owner_slot, WP_BFG, "bfg", start, direction)
    }

    pub fn fire_grapple(
        &mut self,
        pool: &mut EntityPool,
        host: &mut impl MissileHost,
        owner_slot: usize,
        start: [f64; 3],
        direction: [f64; 3],
    ) -> Result<usize, String> {
        let method = if host.host_product() == "baseq3" {
            GRAPPLE_METHOD_BASE
        } else {
            GRAPPLE_METHOD_MISSIONPACK
        };
        let slot = self.spawn_bolt(
            pool,
            host,
            owner_slot,
            WP_GRAPPLING_HOOK,
            "hook",
            start,
            direction,
            GRAPPLE_SPEED,
            GRAPPLE_LIFETIME,
            false,
            0,
            0,
            0.0,
            method,
            0,
        )?;
        host.set_grapple_hook(owner_slot as i32, Some(slot));
        Ok(slot)
    }

    pub fn fire_prox(
        &mut self,
        pool: &mut EntityPool,
        host: &mut impl MissileHost,
        owner_slot: usize,
        start: [f64; 3],
        direction: [f64; 3],
    ) -> Result<usize, String> {
        if !host.is_missionpack() {
            return Err("Projectile requires missionpack".to_string());
        }
        let slot = self.spawn_bolt(
            pool,
            host,
            owner_slot,
            WP_PROX_LAUNCHER,
            "prox mine",
            start,
            direction,
            PROX_SPEED,
            PROX_DURATION,
            true,
            0,
            PROX_SPLASH,
            PROX_RADIUS,
            PROX_METHOD,
            PROX_SPLASH_METHOD,
        )?;
        let team = pool
            .clients
            .get(owner_slot)
            .map(|client| client.sess.session_team)
            .unwrap_or(0);
        if let Some(projectile) = self.projectiles.get_mut(&slot) {
            projectile.generic1 = team;
        }
        Ok(slot)
    }

    pub fn fire_nail(
        &mut self,
        pool: &mut EntityPool,
        host: &mut impl MissileHost,
        owner_slot: usize,
        start: [f64; 3],
        forward: [f64; 3],
        right: [f64; 3],
        up: [f64; 3],
    ) -> Result<usize, String> {
        if !host.is_missionpack() {
            return Err("Projectile requires missionpack".to_string());
        }
        let slot = self.spawn_bolt(
            pool,
            host,
            owner_slot,
            WP_NAILGUN,
            "nail",
            start,
            [0.0, 0.0, 0.0],
            0.0,
            NAIL_DURATION,
            false,
            NAIL_DIRECT,
            0,
            0.0,
            NAIL_METHOD,
            0,
        )?;
        struct NailRandom<'a, H>(&'a H);
        impl<H: MissileHost> crate::game_state::RandomHost for NailRandom<'_, H> {
            fn random(&self) -> f64 {
                self.0.nail_random()
            }
            fn crandom(&self) -> f64 {
                self.0.nail_crandom()
            }
        }
        let velocity = crate::game_state::q3_nail_velocity(
            cb(start),
            cb(forward),
            cb(right),
            cb(up),
            &NailRandom(host),
        );
        let delta = snap_vector(arr(velocity));
        let time = host.host_time();
        if let Some(projectile) = self.projectiles.get_mut(&slot) {
            projectile.trajectory.delta = cb(delta);
            projectile.trajectory.time = time;
            pool.entities[slot].movedir = cb(delta);
        }
        self.apply_behavior_launch(pool, host, slot)?;
        Ok(slot)
    }

    /// `move()` pool half: velocity mirrors the trajectory delta.
    /// Body/apos write stays host-bound (`MissileHost::moved`).
    fn move_missile<H: MissileHost>(
        &mut self,
        pool: &mut EntityPool,
        host: &mut H,
        slot: usize,
        origin: [f64; 3],
        velocity: [f64; 3],
    ) {
        pool.entities[slot].movedir = cb(velocity);
        host.moved(slot, origin, velocity);
    }

    /// `bounce(entity, trace)` (`q3BounceProjectile`).
    pub fn bounce(
        &mut self,
        pool: &mut EntityPool,
        host: &mut impl MissileHost,
        slot: usize,
        trace: MissileTrace,
    ) -> Result<(), String> {
        let projectile = self.projectile(slot)?;
        let time = host.host_time();
        let hit_time = missile_hit_time(host.host_previous_time(), time, trace.fraction);
        let half = (pool.entities[slot].flags & EF_BOUNCE_HALF) != 0;
        let velocity = evaluate_trajectory_delta(&projectile.trajectory, hit_time);
        let delta = bounce_velocity(arr(velocity), trace.normal, half);
        if let Some(projectile) = self.projectiles.get_mut(&slot) {
            projectile.trajectory.delta = cb(delta);
        }
        if bounce_rests(trace.normal[2], magnitude(delta), half) {
            crate::game_state::set_origin(&mut pool.entities[slot], cb(trace.end));
            return Ok(());
        }
        let origin = [
            arr(pool.entities[slot].origin)[0] + trace.normal[0],
            arr(pool.entities[slot].origin)[1] + trace.normal[1],
            arr(pool.entities[slot].origin)[2] + trace.normal[2],
        ];
        self.move_missile(pool, host, slot, origin, delta);
        if let Some(projectile) = self.projectiles.get_mut(&slot) {
            projectile.trajectory.base = cb(origin);
            projectile.trajectory.time = time;
        }
        Ok(())
    }

    /// `explode(entity)` (`q3ExplodeProjectile`): settle event, retain,
    /// radius damage, relink.
    pub fn explode(
        &mut self,
        pool: &mut EntityPool,
        host: &mut impl MissileHost,
        slot: usize,
    ) -> Result<(), String> {
        let projectile = self.projectile(slot)?;
        let time = host.host_time();
        let origin = snap_vector(arr(evaluate_trajectory(&projectile.trajectory, time)));
        crate::game_state::set_origin(&mut pool.entities[slot], cb(origin));
        pool.add_event(
            slot,
            EV_MISSILE_MISS,
            crate::direction_to_byte(Some(cb([0.0, 0.0, 1.0]))),
            time as i64,
        );
        if !self.live(pool, slot) {
            return Ok(());
        }
        pool.entities[slot].free_after_event = true;
        let (splash, radius) = (
            pool.entities[slot].splash_damage,
            pool.entities[slot].splash_radius,
        );
        let method = pool.entities[slot].splash_method_of_death;
        if splash != 0
            && host.radius_damage(origin, projectile.owner, splash, radius, Some(slot), method)
        {
            Self::accuracy(pool, projectile.owner);
        }
        if self.live(pool, slot) {
            let _ = pool.link(slot);
        }
        Ok(())
    }

    /// `impact(entity, trace)` (`q3ImpactProjectile`): bounce gate,
    /// invulnerability reflection, direct damage, special impact, event,
    /// retain, radius damage.
    pub fn impact(
        &mut self,
        pool: &mut EntityPool,
        host: &mut impl MissileHost,
        slot: usize,
        trace: MissileTrace,
    ) -> Result<(), String> {
        let projectile = self.projectile(slot)?;
        let time = host.host_time();
        let flags = pool.entities[slot].flags;
        let target_slot = trace.hit.unwrap_or(1022);
        let target = host.target_info(target_slot);
        let damageable = target.is_some_and(|target| target.damageable);
        if !damageable && (flags & 0x30) != 0 {
            self.bounce(pool, host, slot, trace)?;
            pool.add_event(slot, EV_GRENADE_BOUNCE, 0, time as i64);
            return Ok(());
        }
        if host.is_missionpack()
            && damageable
            && target.is_some_and(|target| target.invulnerable)
            && projectile.weapon != WP_PROX_LAUNCHER
        {
            let mut direction = arr(projectile.trajectory.delta);
            normalize_direction(&mut direction);
            let point = arr(projectile.trajectory.base);
            if let Some(bounce_direction) =
                host.invulnerability_impact(target_slot, direction, point)
            {
                if !self.live(pool, slot) {
                    return Ok(());
                }
                let flags = pool.entities[slot].flags;
                pool.entities[slot].flags &= !EF_BOUNCE_HALF;
                let reflected = MissileTrace {
                    normal: bounce_direction,
                    ..trace
                };
                self.bounce(pool, host, slot, reflected)?;
                pool.entities[slot].flags |= flags & EF_BOUNCE_HALF;
            }
            if let Some(projectile) = self.projectiles.get_mut(&slot) {
                projectile.pass = Some(target_slot as i32);
            }
            return Ok(());
        }
        let mut hit_client = false;
        if damageable && pool.entities[slot].damage != 0 {
            if target.is_some_and(|target| target.accuracy_eligible) {
                Self::accuracy(pool, projectile.owner);
                hit_client = true;
            }
            let velocity = evaluate_trajectory_delta(&projectile.trajectory, time);
            let velocity = projectile::direct_velocity_fallback(arr(velocity));
            let point = arr(projectile.trajectory.base);
            let method = pool.entities[slot].method_of_death;
            host.damage(
                target_slot,
                projectile.owner,
                velocity,
                point,
                pool.entities[slot].damage,
                false,
                method,
            );
            if !self.live(pool, slot) {
                return Ok(());
            }
        }
        if self.special_impact(pool, host, slot, trace, trace.hit)? || !self.live(pool, slot) {
            return Ok(());
        }
        let current = host.target_info(target_slot);
        let flesh = current.is_some_and(|target| target.damageable && target.player);
        let event = if flesh {
            EV_MISSILE_HIT
        } else {
            match miss_event(trace.surface_flags) {
                MissileEvent::MissMetal => EV_MISSILE_MISS_METAL,
                _ => EV_MISSILE_MISS,
            }
        };
        pool.add_event(
            slot,
            event,
            crate::direction_to_byte(Some(cb(trace.normal))),
            time as i64,
        );
        if !self.live(pool, slot) {
            return Ok(());
        }
        pool.entities[slot].free_after_event = true;
        let origin = snap_vector_towards(trace.end, arr(projectile.trajectory.base));
        crate::game_state::set_origin(&mut pool.entities[slot], cb(origin));
        let (splash, radius) = (
            pool.entities[slot].splash_damage,
            pool.entities[slot].splash_radius,
        );
        let method = pool.entities[slot].splash_method_of_death;
        if splash != 0
            && host.radius_damage(
                origin,
                projectile.owner,
                splash,
                radius,
                Some(target_slot),
                method,
            )
            && !hit_client
        {
            Self::accuracy(pool, projectile.owner);
        }
        if self.live(pool, slot) {
            let _ = pool.link(slot);
        }
        Ok(())
    }

    /// `specialImpact(entity, trace, actor)`: prox stick/player attach
    /// and grapple attach; `true` when handled. Angles (`s.angles`),
    /// `mins`/`maxs`, `svFlags`, and callback refs (`think`/`die`) have
    /// no pool field: the host must schedule `dispatch_think` under the
    /// `bindSaveCallbacks` names for the nextthink values set here.
    fn special_impact(
        &mut self,
        pool: &mut EntityPool,
        host: &mut impl MissileHost,
        slot: usize,
        trace: MissileTrace,
        other: Option<usize>,
    ) -> Result<bool, String> {
        let projectile = self.projectile(slot)?;
        let time = host.host_time();
        if host.is_missionpack() && projectile.weapon == WP_PROX_LAUNCHER {
            if projectile.trajectory.tr_type != TrajectoryType::Gravity {
                return Ok(true);
            }
            if let Some(other_slot) = other {
                if self.live(pool, other_slot)
                    && other_slot < pool.clients.len()
                    && pool.entities[other_slot].health > 0
                {
                    self.proximity_player(pool, host, slot, other_slot)?;
                    return Ok(true);
                }
            }
            let position = snap_vector_towards(trace.end, arr(projectile.trajectory.base));
            crate::game_state::set_origin(&mut pool.entities[slot], cb(position));
            pool.add_event(
                slot,
                EV_PROXIMITY_MINE_STICK,
                trace.surface_flags,
                time as i64,
            );
            pool.entities[slot].nextthink = time.wrapping_add(2000);
            pool.entities[slot].enemy = other;
            pool.entities[slot].movedir = cb(trace.normal);
            let _ = pool.link(slot);
            return Ok(true);
        }
        if pool.entities[slot].classname.as_deref() == Some("hook") {
            let time = host.host_time();
            let event = pool.spawn(host.map_start_time(), time as i64);
            let mut position;
            let mut attached_player = false;
            if let Some(other_slot) = other {
                if self.live(pool, other_slot)
                    && pool.entities[other_slot].takedamage
                    && other_slot < pool.clients.len()
                {
                    pool.add_event(
                        event,
                        EV_MISSILE_HIT,
                        crate::direction_to_byte(Some(cb(trace.normal))),
                        time as i64,
                    );
                    position = snap_vector_towards(
                        arr(pool.entities[other_slot].origin),
                        arr(projectile.trajectory.base),
                    );
                    attached_player = true;
                } else {
                    position = trace.end;
                    pool.add_event(
                        event,
                        EV_MISSILE_MISS,
                        crate::direction_to_byte(Some(cb(trace.normal))),
                        time as i64,
                    );
                    pool.entities[slot].enemy = None;
                }
            } else {
                position = trace.end;
                pool.add_event(
                    event,
                    EV_MISSILE_MISS,
                    crate::direction_to_byte(Some(cb(trace.normal))),
                    time as i64,
                );
                pool.entities[slot].enemy = None;
            }
            position = snap_vector_towards(position, arr(projectile.trajectory.base));
            pool.entities[event].free_after_event = true;
            {
                let projectile = self.projectiles.get_mut(&slot).expect("projectile checked");
                projectile.flight = false;
                if attached_player {
                    projectile.attached = other;
                }
            }
            crate::game_state::set_origin(&mut pool.entities[slot], cb(position));
            crate::game_state::set_origin(&mut pool.entities[event], cb(position));
            pool.entities[slot].nextthink = time.wrapping_add(GRAPPLE_THINK_INTERVAL);
            if host.grapple_hook(projectile.owner).is_none() {
                pool.free(slot, time as i64);
                pool.free(event, time as i64);
                return Ok(true);
            }
            let owner = projectile.owner as usize;
            if owner < pool.clients.len() {
                pool.clients[owner].ps.pm_flags |= GRAPPLE_PULL;
                pool.clients[owner].ps.grapple_point = cb(position);
            }
            let _ = pool.link(slot);
            let _ = pool.link(event);
            return Ok(true);
        }
        Ok(false)
    }

    /// `hookFree(entity)`: expiry release for grapples.
    pub fn hook_free(
        &mut self,
        pool: &mut EntityPool,
        host: &mut impl MissileHost,
        slot: usize,
    ) -> Result<(), String> {
        self.owned(pool, slot)?;
        let projectile = self.projectile(slot)?;
        pool.free(projectile.slot, host.host_time() as i64);
        Ok(())
    }

    /// `hookThink(entity)`: follow the attached player, refresh the
    /// grapple point; release when the owner or target is gone.
    pub fn hook_think(
        &mut self,
        pool: &mut EntityPool,
        host: &mut impl MissileHost,
        slot: usize,
    ) -> Result<(), String> {
        let projectile = self.projectile(slot)?;
        if host.grapple_hook(projectile.owner).is_none() {
            pool.free(slot, host.host_time() as i64);
            return Ok(());
        }
        if let Some(target) = projectile.attached {
            if !self.live(pool, target) {
                pool.free(slot, host.host_time() as i64);
                return Ok(());
            }
            let position = snap_vector_towards(
                arr(pool.entities[target].origin),
                arr(pool.entities[slot].origin),
            );
            crate::game_state::set_origin(&mut pool.entities[slot], cb(position));
        }
        let owner = projectile.owner as usize;
        if owner < pool.clients.len() {
            pool.clients[owner].ps.grapple_point = pool.entities[slot].origin;
        }
        Ok(())
    }

    /// `proximityActivate(mine)`: arm the mine and spawn its
    /// `proxmine_trigger` (`r.contents`/bounds stay host-bound).
    pub fn proximity_activate(
        &mut self,
        pool: &mut EntityPool,
        host: &mut impl MissileHost,
        slot: usize,
    ) -> Result<(), String> {
        if !host.is_missionpack() {
            return Err("Projectile requires missionpack".to_string());
        }
        let projectile = self.projectile(slot)?;
        let time = host.host_time();
        pool.entities[slot].nextthink = time.wrapping_add(host.prox_mine_timeout());
        pool.entities[slot].takedamage = true;
        pool.entities[slot].health = 1;
        pool.entities[slot].sound_loop = host.play_sound("sound/weapons/proxmine/wstbtick.wav");
        let trigger = pool.spawn(host.map_start_time(), time as i64);
        pool.entities[trigger].classname = Some("proxmine_trigger".to_string());
        crate::game_state::set_origin(&mut pool.entities[trigger], projectile.trajectory.base);
        pool.entities[trigger].parent = Some(slot);
        let _ = pool.link(trigger);
        pool.entities[slot].activator = Some(trigger);
        self.proximity_triggers.insert(trigger);
        if let Some(projectile) = self.projectiles.get_mut(&slot) {
            projectile.trigger = Some(trigger);
        }
        Ok(())
    }

    /// `proximityTrigger(trigger, other)` touch: range/team/`canDamage`
    /// gates, then audio-neutralize + detonation schedule.
    pub fn proximity_touch(
        &mut self,
        pool: &mut EntityPool,
        host: &mut impl MissileHost,
        trigger: usize,
        other: usize,
    ) -> Result<(), String> {
        if other >= pool.clients.len() {
            return Ok(());
        }
        let mine = pool
            .entities
            .get(trigger)
            .and_then(|entity| entity.parent)
            .ok_or_else(|| "Missile rule requires its source parent".to_string())?;
        let projectile = self.projectile(mine)?;
        let origin = arr(pool.entities[trigger].origin);
        let target = arr(pool.entities[other].origin);
        let distance = magnitude([
            origin[0] - target[0],
            origin[1] - target[1],
            origin[2] - target[2],
        ]);
        if distance > pool.entities[mine].splash_radius as f64 {
            return Ok(());
        }
        if host.host_game_type() >= crate::q3_def::GT_TEAM
            && projectile.generic1 == pool.clients[other].sess.session_team
        {
            return Ok(());
        }
        if !host.can_damage(other, origin) {
            return Ok(());
        }
        let time = host.host_time();
        pool.entities[mine].sound_loop = 0;
        pool.add_event(mine, EV_PROXIMITY_MINE_TRIGGER, 0, time as i64);
        pool.entities[mine].nextthink = time.wrapping_add(500);
        pool.free(trigger, time as i64);
        self.proximity_triggers.remove(&trigger);
        Ok(())
    }

    /// `proximityExplode(mine)`: explode and free the trigger.
    pub fn proximity_explode(
        &mut self,
        pool: &mut EntityPool,
        host: &mut impl MissileHost,
        slot: usize,
    ) -> Result<(), String> {
        let trigger = self.projectile(slot)?.trigger;
        self.explode(pool, host, slot)?;
        if let Some(trigger) = trigger {
            pool.free(trigger, host.host_time() as i64);
            self.proximity_triggers.remove(&trigger);
        }
        Ok(())
    }

    /// `proximityDie(mine)`: near-instant detonation schedule.
    pub fn proximity_die(
        &mut self,
        pool: &mut EntityPool,
        host: &mut impl MissileHost,
        slot: usize,
    ) -> Result<(), String> {
        self.owned(pool, slot)?;
        pool.entities[slot].nextthink = host.host_time().wrapping_add(1);
        Ok(())
    }

    /// `proximityPlayer(mine, player)`: attach (ticking) or stack onto
    /// the active mine.
    pub fn proximity_player(
        &mut self,
        pool: &mut EntityPool,
        host: &mut impl MissileHost,
        slot: usize,
        player: usize,
    ) -> Result<(), String> {
        if player >= pool.clients.len() {
            return Err("Missile rule requires a client entity".to_string());
        }
        if (pool.entities[slot].flags & EF_NODRAW) != 0 {
            return Ok(());
        }
        let time = host.host_time();
        pool.add_event(slot, EV_PROXIMITY_MINE_STICK, 0, time as i64);
        if (pool.clients[player].ps.e_flags & EF_TICKING) != 0 {
            let activator = pool.entities[player]
                .activator
                .ok_or_else(|| "Ticking player requires its proximity mine".to_string())?;
            pool.entities[activator].splash_damage = pool.entities[activator]
                .splash_damage
                .wrapping_add(pool.entities[slot].splash_damage);
            let radius = prox_radius_stack(f(pool.entities[activator].splash_radius as f64));
            pool.entities[activator].splash_radius = radius as i32;
            pool.entities[slot].nextthink = time;
            return Ok(());
        }
        pool.clients[player].ps.e_flags |= EF_TICKING;
        pool.entities[player].activator = Some(slot);
        pool.entities[slot].flags |= EF_NODRAW;
        {
            let projectile = self.projectiles.get_mut(&slot).expect("projectile checked");
            projectile.trajectory.tr_type = TrajectoryType::Linear;
            projectile.trajectory.delta = Vec3::default();
            projectile.attached = Some(player);
        }
        let stuck = if pool.clients[player].invulnerability_time > time {
            PROX_STUCK_DELAY
        } else {
            PROX_STUCK_DELAY_INVULN
        };
        pool.entities[slot].nextthink = time.wrapping_add(stuck);
        Ok(())
    }

    /// `proximityExplodeOnPlayer(mine)`: invulnerability juice hit or
    /// center-mass explode.
    pub fn proximity_explode_on_player(
        &mut self,
        pool: &mut EntityPool,
        host: &mut impl MissileHost,
        slot: usize,
    ) -> Result<(), String> {
        let projectile = self.projectile(slot)?;
        let player = projectile
            .attached
            .ok_or_else(|| "Attached proximity mine requires its player lifetime".to_string())?;
        if !self.live(pool, player) || player >= pool.clients.len() {
            pool.free(slot, host.host_time() as i64);
            return Ok(());
        }
        let time = host.host_time();
        pool.clients[player].ps.e_flags &= !EF_TICKING;
        if pool.clients[player].invulnerability_time > time {
            let origin = arr(pool.entities[slot].origin);
            host.damage(
                player,
                projectile.owner,
                [0.0, 0.0, 0.0],
                origin,
                PROX_JUICED_DAMAGE,
                true,
                27,
            );
            if self.projectile(slot)?.attached != Some(player) {
                return Ok(());
            }
            pool.clients[player].invulnerability_time = 0;
            pool.temp_entity(
                host.map_start_time(),
                time as i64,
                pool.entities[player].origin,
                EV_JUICED,
            );
        } else {
            let player_origin = pool.entities[player].origin;
            crate::game_state::set_origin(&mut pool.entities[slot], player_origin);
            pool.entities[slot].splash_method_of_death = PROX_SPLASH_METHOD;
            self.explode(pool, host, slot)?;
        }
        Ok(())
    }
}

impl MissileRuntime {
    /// `runOwned(actor)`: dispatch one live projectile slot.
    pub fn run_owned(
        &mut self,
        pool: &mut EntityPool,
        host: &mut impl MissileHost,
        slot: usize,
    ) -> Result<bool, String> {
        if !self.live(pool, slot) || !self.projectiles.contains_key(&slot) {
            return Ok(false);
        }
        self.step(pool, host, slot)?;
        Ok(true)
    }

    /// `run(entity)`: step dispatch for one slot.
    pub fn run(
        &mut self,
        pool: &mut EntityPool,
        host: &mut impl MissileHost,
        slot: usize,
    ) -> Result<(), String> {
        self.step(pool, host, slot)
    }

    /// `step(entity)` (`MissileRuntime.step` + `q3StepProjectile` phase
    /// order): behavior step, event expiry, attached think, flight
    /// trace/move, impact, prox re-arm, moved, think.
    pub fn step(
        &mut self,
        pool: &mut EntityPool,
        host: &mut impl MissileHost,
        slot: usize,
    ) -> Result<(), String> {
        let projectile = self.projectile(slot)?;
        let time = host.host_time();
        let previous = host.host_previous_time();
        if projectile.flight && !pool.entities[slot].free_after_event {
            if let Some(update) = host.step_body(slot, previous) {
                if let Some(projectile) = self.projectiles.get_mut(&slot) {
                    projectile.trajectory.base = cb(update.origin);
                    projectile.trajectory.delta = cb(update.velocity);
                    projectile.trajectory.time = previous;
                }
                crate::game_state::set_origin(&mut pool.entities[slot], cb(update.origin));
            }
        }
        if !self.live(pool, slot) {
            return Ok(());
        }
        let (free_after_event, event_time) = (
            pool.entities[slot].free_after_event,
            pool.entities[slot].event_time,
        );
        if free_after_event {
            if !projectile::event_valid(time, event_time) {
                pool.free(slot, time as i64);
            }
            return Ok(());
        }
        if !projectile::event_valid(time, event_time) {
            pool.entities[slot].event = 0;
        }
        let flight = self.projectile(slot)?.flight;
        if !flight {
            if pool.entities[slot].classname.as_deref() == Some("hook") {
                self.hook_think(pool, host, slot)?;
            } else {
                host.run_think(slot);
            }
            return Ok(());
        }
        let origin = arr(pool.entities[slot].origin);
        let trajectory = self.projectile(slot)?.trajectory;
        let destination = evaluate_trajectory(&trajectory, time);
        let velocity = evaluate_trajectory_delta(&trajectory, time);
        let pass = self.projectile(slot)?.pass;
        let trace = host.trace(origin, arr(destination), pass);
        if trace.clear {
            self.move_missile(pool, host, slot, trace.end, arr(velocity));
            let _ = pool.link(slot);
            if self.live(pool, slot) && pool.entities[slot].free_after_event {
                return Ok(());
            }
        } else {
            let hit_trace = MissileTrace {
                fraction: 0.0,
                ..host.trace(origin, origin, pass)
            };
            if projectile::no_impact(hit_trace.surface_flags) {
                if host.grapple_hook(self.projectile(slot)?.owner) == Some(slot) {
                    host.set_grapple_hook(self.projectile(slot)?.owner, None);
                }
                if self.live(pool, slot) {
                    pool.free(slot, time as i64);
                }
                return Ok(());
            }
            self.impact(pool, host, slot, hit_trace)?;
            if !self.live(pool, slot) || pool.entities[slot].free_after_event {
                return Ok(());
            }
        }
        // `special.afterMove` (prox re-arm glass, only while stuck-clear).
        if host.is_missionpack() {
            let projectile = self.projectile(slot)?;
            if projectile.weapon == WP_PROX_LAUNCHER && pool.entities[slot].count == 0 {
                let origin = arr(pool.entities[slot].origin);
                let self_trace = host.trace(origin, origin, None);
                let owner = projectile.owner as usize;
                if self_trace.clear || self_trace.hit != Some(owner) {
                    pool.entities[slot].count = 1;
                    if let Some(projectile) = self.projectiles.get_mut(&slot) {
                        projectile.pass = None;
                    }
                }
            }
        }
        if !self.live(pool, slot) {
            return Ok(());
        }
        host.run_think(slot);
        Ok(())
    }

    /// `bindSaveCallbacks` think routing: the host calls this from
    /// `EntityPool::run_thinks` (or its own schedule) for due slots.
    /// Think/die callback refs stay host-bound; this maps each TS name
    /// to its runtime action.
    pub fn dispatch_think(
        &mut self,
        pool: &mut EntityPool,
        host: &mut impl MissileHost,
        name: &str,
        slot: usize,
    ) -> Result<(), String> {
        match name {
            "q3.base.game.missile.specialImpact.think" => self.proximity_activate(pool, host, slot),
            "q3.base.game.missile.specialImpact.die" => self.proximity_die(pool, host, slot),
            "q3.base.game.missile.hookThink" => self.hook_think(pool, host, slot),
            "q3.base.game.missile.proximityDie.think" => self.proximity_explode(pool, host, slot),
            "q3.base.game.missile.proximityPlayer.think" => {
                pool.free(slot, host.host_time() as i64);
                Ok(())
            }
            "q3.base.game.missile.proximityExplodeOnPlayer" => {
                self.proximity_explode_on_player(pool, host, slot)
            }
            "q3.base.game.missile.launch.think" => self.explode(pool, host, slot),
            "q3.base.game.missile.fireGrapple.think" => self.hook_free(pool, host, slot),
            _ => Err(format!("Unknown missile think callback: {name}")),
        }
    }

    /// `bindSaveCallbacks` touch routing (`proximityActivate.touch`).
    pub fn dispatch_touch(
        &mut self,
        pool: &mut EntityPool,
        host: &mut impl MissileHost,
        name: &str,
        trigger: usize,
        other: usize,
    ) -> Result<(), String> {
        match name {
            "q3.base.game.missile.proximityActivate.touch" => {
                self.proximity_touch(pool, host, trigger, other)
            }
            _ => Err(format!("Unknown missile touch callback: {name}")),
        }
    }
}
