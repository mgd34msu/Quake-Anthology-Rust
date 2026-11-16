// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 trap projectile kernels. Pure core of
//! `src/content/q2/missionpacks/projectiles/trap.ts`: capture ranges,
//! gib spin, and fire parameters.

/// Trap capture range.
pub const CAPTURE_RANGE: i32 = 256;
/// Trap initial nearest.
pub const NEAREST_INITIAL: i32 = 8000;
/// Trap swallow range.
pub const SWALLOW_RANGE: i32 = 32;
/// Trap swallow range (rerelease).
pub const SWALLOW_RANGE_RERELEASE: i32 = 48;
/// Trap mass limit.
pub const MASS_LIMIT: i32 = 400;
/// Trap mass divisors: deathmatch 4, else 10.
pub const MASS_DIV_DM: i32 = 4;
pub const MASS_DIV: i32 = 10;
/// Trap lifetime.
pub const TRAP_LIFETIME: f64 = 30.0;
/// Trap frame thresholds.
pub const FRAME_ARMED: i32 = 4;
pub const FRAME_SWALLOWED: i32 = 5;
pub const FRAME_FINISH: i32 = 8;
/// Trap wait reset.
pub const WAIT_RESET: i32 = 64;
/// Trap wait decrement.
pub const WAIT_STEP: i32 = 2;
/// Trap wait floor for the final frame.
pub const WAIT_FLOOR: i32 = 19;
/// Trap think interval.
pub const THINK_INTERVAL: f64 = 0.1;
/// Trap suck speed (classic player).
pub const SUCK_PLAYER: f64 = 250.0;
/// Trap suck speed (monster).
pub const SUCK_MONSTER: f64 = 256.0;
/// Trap rerelease suck cap (player).
pub const SUCK_PLAYER_MAX: f64 = 290.0;
/// Trap rerelease suck cap (monster).
pub const SUCK_MONSTER_MAX: f64 = 150.0;
/// Trap suck floor.
pub const SUCK_FLOOR: f64 = 64.0;
/// Trap gib spin degrees per second.
pub const GIB_SPIN: f64 = 150.0;
/// Trap foodcube launch speed.
pub const FOODCUBE_SPEED: f64 = 400.0;
/// Trap health.
pub const TRAP_HEALTH: i32 = 20;
/// Trap angular velocity y.
pub const TRAP_ANGULAR: i32 = 300;
/// Trap effects armed bit.
pub const EFFECT_ARMED: i32 = 0x2000000;

/// Trap swallow range by edition: rerelease 48, classic 32.
pub fn swallow_range(rerelease: bool) -> i32 {
    if rerelease {
        SWALLOW_RANGE_RERELEASE
    } else {
        SWALLOW_RANGE
    }
}

/// Suck speed: classic player 250, monster 256.
pub fn suck_speed(is_player: bool) -> f64 {
    if is_player {
        SUCK_PLAYER
    } else {
        SUCK_MONSTER
    }
}

/// Rerelease suck speed: max(64, min(cap, cap - distance)).
pub fn rerelease_suck(cap: f64, distance: f64) -> f64 {
    (cap - distance).max(SUCK_FLOOR).min(cap)
}

/// Rerelease suck cap: player 290, monster 150.
pub fn rerelease_suck_cap(is_player: bool) -> f64 {
    if is_player {
        SUCK_PLAYER_MAX
    } else {
        SUCK_MONSTER_MAX
    }
}

/// Mass absorbed by the trap.
pub fn absorbed_mass(mass: i32, deathmatch: bool) -> i32 {
    let divisor = if deathmatch { MASS_DIV_DM } else { MASS_DIV };
    mass.div_euclid(divisor)
}

/// Trap girth: breaks at mass >= 400.
pub fn mass_breaks(mass: i32) -> bool {
    mass >= MASS_LIMIT
}

/// Gib spin degrees for a frame.
pub fn gib_spin(frame_seconds: f64, delay: f64) -> f64 {
    GIB_SPIN * frame_seconds + delay
}

/// Foodcube scale from absorbed mass.
pub fn foodcube_scale(accel: f64) -> f64 {
    1.0 + (accel - 100.0) / 300.0
}

/// Held spawnflags: held 3, else 1.
pub fn held_spawnflags(held: bool) -> i32 {
    if held {
        3
    } else {
        1
    }
}

// ---------------------------------------------------------------------------
// Live lifecycle (`trap.ts`): think/touch/die dispatch.
// ---------------------------------------------------------------------------

/// Trap think callbacks: classic, rerelease, gib orbit.
pub const TRAP_THINK_NAMES: &[&str] = &["Trap_Think", "rerelease/Trap_Think", "Trap_Gib_Think"];
/// Trap die (explode).
pub const TRAP_DIE_NAMES: &[&str] = &["trap_die"];
/// Trap spawn model + loop.
pub const TRAP_MODEL: &str = "models/weapons/z_trap/tris.md2";
pub const TRAP_LOOP: &str = "weapons/traploop.wav";
/// Trap mass for the foodcube count.
pub const TRAP_FOOD_OFFSET: f64 = 24.0;

/// Classic suck: static 32, speed 250/256; rerelease suck 48, caps 290/150.
pub fn trap_suck_distance(distance: f64, rerelease: bool) -> bool {
    distance < if rerelease { 48.0 } else { 32.0 }
}

/// Trap frame 5 countdown: wait 64 -> 19 then finish at 8.
pub fn trap_wait_done(wait: i32) -> bool {
    wait < WAIT_FLOOR
}

/// Trap air check: airborne traps tick but do not suck.
pub fn trap_grounded(ground_null: bool) -> bool {
    !ground_null
}

/// Trap bounds.
pub const TRAP_BOUNDS_MIN: [f64; 3] = [-4.0, -4.0, 0.0];
pub const TRAP_BOUNDS_MAX: [f64; 3] = [4.0, 4.0, 8.0];

// ---------------------------------------------------------------------------
// Executing state machines over host traits (`trap.ts` `fireTrap` /
// `Trap_Think` / `rerelease/Trap_Think` / `Trap_Gib_Think` / `trapDie`).
//
// HOST REMAINDER (documented, not faked): `game.create` / `game.move` /
// `game.schedule` / `game.remove` / `game.damage` / `nearby` / `sight` /
// `trace` / `throwGib`-equivalents / sounds stay host-bound. Steps below
// are pure kernels over `TrapHost` (now/frame clock/mode) and never
// invent a trace result.
// ---------------------------------------------------------------------------

/// Live trap state (`Trap_Think` fields).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TrapState {
    pub frame: i32,
    pub wait: i32,
    pub delay: f64,
    pub timestamp: f64,
    pub accel: f64,
    pub mass: i32,
    pub effects: i32,
}

/// Trap host seam (`Q2GameServices` subset).
pub trait TrapHost {
    fn now(&self) -> f64;
    fn frame_seconds(&self) -> f64;
    fn deathmatch(&self) -> bool;
    fn random(&mut self) -> f64;
}

/// Expiry: `timestamp < now` explodes.
pub fn trap_expired(now: f64, timestamp: f64) -> bool {
    timestamp < now
}

/// Frame phase (armed 4, swallowed 5, finish 8).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrapFramePhase {
    /// 0..4: arm (effects clear, frame++).
    Arm,
    /// 4: arm the effects bit (classic zeroes bounds).
    ArmBit,
    /// 5: swallow countdown (wait 64, delay accumulates).
    Countdown,
    /// 6..8: finish countdown (free + foodcube at 8).
    Finishing,
    /// Past 8: free.
    Free,
}

/// Frame phase dispatch.
pub fn trap_frame_phase(frame: i32) -> TrapFramePhase {
    if frame < FRAME_ARMED {
        TrapFramePhase::Arm
    } else if frame == FRAME_ARMED {
        TrapFramePhase::ArmBit
    } else if frame == FRAME_SWALLOWED {
        TrapFramePhase::Countdown
    } else if frame < FRAME_FINISH {
        TrapFramePhase::Finishing
    } else {
        TrapFramePhase::Free
    }
}

/// Countdown step (`Trap_Think` frame 5). Classic accumulates `delay`
/// by `now`; rerelease by a fixed `2`. Returns the finish gate
/// (`wait < 19` advances to frame 6).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrapCountdown {
    pub wait: i32,
    pub delay: f64,
    pub finish: bool,
}

/// Classic countdown: wait-2, delay+now.
pub fn trap_countdown_classic(wait: i32, delay: f64, now: f64) -> TrapCountdown {
    let next = wait - WAIT_STEP;
    TrapCountdown {
        wait: next,
        delay: delay + now,
        finish: trap_wait_done(next),
    }
}

/// Rerelease countdown: wait-2, delay+2.
pub fn trap_countdown_rerelease(wait: i32, delay: f64) -> TrapCountdown {
    let next = wait - WAIT_STEP;
    TrapCountdown {
        wait: next,
        delay: delay + 2.0,
        finish: trap_wait_done(next),
    }
}

/// Finish step (frame reaches 8): free after 1s + foodcube.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrapFinish {
    pub frame: i32,
    pub schedule_free: f64,
    pub food_z_offset: f64,
    pub food_speed_z: f64,
}

/// Rerelease finish: free in 1s, foodcube at z + 24*scale, up 400.
pub fn trap_finish_rerelease(accel: f64) -> TrapFinish {
    TrapFinish {
        frame: FRAME_FINISH,
        schedule_free: 1.0,
        food_z_offset: TRAP_FOOD_OFFSET * foodcube_scale(accel),
        food_speed_z: FOODCUBE_SPEED,
    }
}

/// Classic finish: free in 1s, foodcube at z + 16, up 400.
pub fn trap_finish_classic() -> TrapFinish {
    TrapFinish {
        frame: FRAME_FINISH,
        schedule_free: 1.0,
        food_z_offset: 16.0,
        food_speed_z: FOODCUBE_SPEED,
    }
}

/// Suck/swallow dispatch (nearest target within the capture range).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrapSuckAction {
    /// Mass >= 400: the trap bursts first.
    Explode,
    /// Within the swallow range: damage 100000, arm frame 5.
    Swallow,
    /// Track/suck only; the host applies velocity.
    Track,
}

/// Suck dispatch by distance + mass (classic 32, rerelease 48).
pub fn trap_suck_action(distance: f64, mass: i32, rerelease: bool) -> TrapSuckAction {
    if mass_breaks(mass) {
        return TrapSuckAction::Explode;
    }
    if trap_suck_distance(distance, rerelease) {
        TrapSuckAction::Swallow
    } else {
        TrapSuckAction::Track
    }
}

/// Classic suck speed: player 250 toward the trap, monster 256 along
/// its own forward (host applies the yaw).
pub fn trap_classic_suck(is_player: bool) -> f64 {
    suck_speed(is_player)
}

/// Rerelease suck speed: `max(64, min(cap, cap - distance))`.
pub fn trap_rerelease_suck(is_player: bool, distance: f64) -> f64 {
    rerelease_suck(rerelease_suck_cap(is_player), distance)
}

/// Swallow setup (`frame = 5`, wait 64, timestamp now+30).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrapSwallow {
    pub frame: i32,
    pub wait: i32,
    pub timestamp_offset: f64,
    pub accel_mass: f64,
    pub absorbed: i32,
}

/// Swallow setup: mass divisor 4 in DM, else 10.
pub fn trap_swallow(mass: i32, deathmatch: bool) -> TrapSwallow {
    TrapSwallow {
        frame: FRAME_SWALLOWED,
        wait: WAIT_RESET,
        timestamp_offset: TRAP_LIFETIME,
        accel_mass: mass as f64,
        absorbed: absorbed_mass(mass, deathmatch),
    }
}

/// Gib orbit tick (`Trap_Gib_Think`): the trap must sit at frame 5.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrapGibAction {
    /// Trap missing or not at frame 5: remove.
    Remove,
    /// Orbit: rotate `gib_spin` degrees and close 15*frame.
    Orbit,
}

/// Gib tick dispatch.
pub fn trap_gib_action(trap_present: bool, trap_frame: i32) -> TrapGibAction {
    if trap_present && trap_frame == FRAME_SWALLOWED {
        TrapGibAction::Orbit
    } else {
        TrapGibAction::Remove
    }
}

/// Gib orbit degrees for one tick.
pub fn trap_gib_degrees(frame_seconds: f64, delay: f64) -> f64 {
    gib_spin(frame_seconds, delay)
}

/// Gib closing step: `15 * frame_seconds`.
pub fn trap_gib_close(frame_seconds: f64) -> f64 {
    15.0 * frame_seconds
}

/// Airborne gate: grounded ticks suck; airborne ticks only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrapTickAction {
    /// Expired: explode.
    Explode,
    /// Airborne: tick only (no suck).
    Idle,
    /// Grounded: run the frame/suck dispatch.
    Live,
}

/// Tick dispatch: expiry first, then the grounded gate.
pub fn trap_tick_action(now: f64, timestamp: f64, ground_null: bool) -> TrapTickAction {
    if trap_expired(now, timestamp) {
        return TrapTickAction::Explode;
    }
    if !trap_grounded(ground_null) {
        TrapTickAction::Idle
    } else {
        TrapTickAction::Live
    }
}

/// `fireTrap` spawn spec (host performs `throwMine`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrapFireSpec {
    pub classname: &'static str,
    pub model: &'static str,
    pub health: i32,
    pub timestamp_offset: f64,
    pub spawnflags: i32,
    pub rerelease: bool,
}

/// Trap fire spec: rerelease `food_cube_trap` (health 20, flags
/// 0x20000|0x2000) vs classic `htrap` (health 0, held flags).
pub fn trap_fire_spec(rerelease: bool, held: bool) -> TrapFireSpec {
    if rerelease {
        TrapFireSpec {
            classname: "food_cube_trap",
            model: TRAP_MODEL,
            health: TRAP_HEALTH,
            timestamp_offset: TRAP_LIFETIME,
            spawnflags: 0x20000 | 0x2000,
            rerelease: true,
        }
    } else {
        TrapFireSpec {
            classname: "htrap",
            model: TRAP_MODEL,
            health: 0,
            timestamp_offset: TRAP_LIFETIME,
            spawnflags: held_spawnflags(held),
            rerelease: false,
        }
    }
}

/// Instant-trap gate (`timer <= 0`): radius damage instead of a trap.
pub fn trap_instant(timer: f64) -> bool {
    timer <= 0.0
}

#[cfg(test)]
mod q2_trap_tests {
    use super::*;

    #[test]
    fn ranges() {
        assert_eq!(CAPTURE_RANGE, 256);
        assert_eq!(NEAREST_INITIAL, 8000);
        assert_eq!(swallow_range(false), 32);
        assert_eq!(swallow_range(true), 48);
        assert_eq!(suck_speed(true), 250.0);
        assert_eq!(suck_speed(false), 256.0);
        assert_eq!(rerelease_suck(290.0, 100.0), 190.0);
        assert_eq!(rerelease_suck(290.0, 500.0), 64.0);
        assert_eq!(rerelease_suck_cap(true), 290.0);
        assert_eq!(rerelease_suck_cap(false), 150.0);
        assert_eq!(absorbed_mass(400, true), 100);
        assert_eq!(absorbed_mass(400, false), 40);
        assert!(mass_breaks(400));
        assert!(!mass_breaks(399));
        assert_eq!(TRAP_LIFETIME, 30.0);
        assert_eq!(FRAME_FINISH, 8);
        assert_eq!(WAIT_RESET, 64);
    }

    #[test]
    fn spin_and_scale() {
        assert_eq!(gib_spin(0.1, 0.0), 15.0);
        assert_eq!(foodcube_scale(100.0), 1.0);
        assert_eq!(foodcube_scale(400.0), 2.0);
        assert_eq!(held_spawnflags(true), 3);
        assert_eq!(held_spawnflags(false), 1);
        assert_eq!(TRAP_BOUNDS_MIN, [-4.0, -4.0, 0.0]);
        assert_eq!(TRAP_BOUNDS_MAX, [4.0, 4.0, 8.0]);
        assert_eq!(FOODCUBE_SPEED, 400.0);
        assert_eq!(TRAP_ANGULAR, 300);
        assert_eq!(EFFECT_ARMED, 0x2000000);
    }
}
