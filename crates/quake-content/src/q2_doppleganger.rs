// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 doppleganger kernels. Pure core of
//! `src/content/q2/missionpacks/doppleganger.ts`: spawn offsets,
//! yaw quantization, retaliation sphere choice, and timeouts.

/// Spawn forward distance.
pub const FORWARD_DISTANCE: f64 = 48.0;
/// Spawn clearance radius.
pub const SPAWN_CLEARANCE: i32 = 32;
/// Spawn ground clearance.
pub const SPAWN_GROUND: i32 = 64;
/// Spawn drop offset.
pub const SPAWN_DROP: i32 = -1;
/// Base health.
pub const BASE_HEALTH: i32 = 30;
/// Base timeout.
pub const BASE_TIMEOUT: f64 = 30.0;
/// Body speed.
pub const BODY_SPEED: f64 = 30.0;
/// Body z offset.
pub const BODY_Z_OFFSET: f64 = 8.0;
/// Retaliation range split.
pub const RETALIATION_RANGE: f64 = 768.0;
/// Body yaw word count.
pub const YAW_WORD: i32 = 65536;
/// Body yaw tolerance.
pub const YAW_TOLERANCE: f64 = 2.0;
/// Body jitter chance.
pub const JITTER_CHANCE: f64 = 0.1;
/// Body jitter delay.
pub const JITTER_DELAY: f64 = 1.0;
/// Body frame cycle cap.
pub const FRAME_CAP: i32 = 39;
/// Body think interval.
pub const THINK_INTERVAL: f64 = 0.1;
/// Base bounds.
pub const BASE_BOUNDS_MIN: [f64; 3] = [-16.0, -16.0, -24.0];
pub const BASE_BOUNDS_MAX: [f64; 3] = [16.0, 16.0, 32.0];

/// Yaw word quantization: trunc(y * 65536 / 360) & 65535, back-scaled.
pub fn quantized_yaw(yaw: f64) -> f64 {
    let word = ((yaw * 65536.0 / 360.0).trunc() as i64 & 65535) as f64;
    word * (360.0 / 65536.0)
}

/// Body yaw step: clamped move toward the target yaw.
pub fn body_yaw_step(current: f64, target: f64, speed: f64) -> f64 {
    let yaw = quantized_yaw(current);
    if (target - yaw).abs() < YAW_TOLERANCE {
        return current;
    }
    let mut step = target - yaw;
    if target > yaw && step >= 180.0 {
        step -= 360.0;
    } else if target <= yaw && step <= -180.0 {
        step += 360.0;
    }
    (yaw + step.max(-speed).min(speed) + 360.0) % 360.0
}

/// Body frame cycle: ++frame, wrap past 39.
pub fn body_frame(frame: i32) -> i32 {
    let next = frame + 1;
    if next > FRAME_CAP {
        0
    } else {
        next
    }
}

/// Retaliation sphere: hunter beyond 768, else vengeance.
pub fn retaliation_kind(distance: f64) -> &'static str {
    if distance > RETALIATION_RANGE {
        "hunter"
    } else {
        "vengeance"
    }
}

/// Spawn point: origin + forward * 48.
pub fn spawn_point(origin: [f64; 3], forward: [f64; 3]) -> [f64; 3] {
    [
        origin[0] + forward[0] * FORWARD_DISTANCE,
        origin[1] + forward[1] * FORWARD_DISTANCE,
        origin[2] + forward[2] * FORWARD_DISTANCE,
    ]
}

/// Body spawn point: start + 8 z.
pub fn body_spawn_point(start: [f64; 3]) -> [f64; 3] {
    [start[0], start[1], start[2] + BODY_Z_OFFSET]
}

// ---------------------------------------------------------------------------
// Live lifecycle (`doppleganger.ts`): think/touch/die + fire dispatch.
// ---------------------------------------------------------------------------

/// Doppler callbacks.
pub const DOPPLE_THINK_NAMES: &[&str] = &["doppleganger_timeout", "body_think"];
pub const DOPPLE_PAIN_NAMES: &[&str] = &["doppleganger_pain"];
pub const DOPPLE_DIE_NAMES: &[&str] = &["doppleganger_die"];
/// Doppler classnames.
pub const DOPPLE_CLASSNAME: &str = "doppleganger";
pub const DOPPLE_BODY_CLASSNAME: &str = "doppleganger_body";
/// Spawn clearance radius (32) and ground clearance (64).
pub const DOPPLE_CLEARANCE: i32 = 32;
pub const DOPPLE_GROUND: i32 = 64;

/// Doppler `use`: spawn point 48 forward then clearance checks; item consumed.
pub fn dopple_spawn_ok(clearance: bool, ground: bool, inventory: bool) -> bool {
    clearance && ground && inventory
}

/// Body jitter: random yaw below 0.1 once the timestamp is due.
pub fn dopple_jitter(timestamp: f64, now: f64, random: f64) -> bool {
    timestamp < now && random < JITTER_CHANCE
}

/// Retaliation sphere by distance (hunter past 768, else vengeance).
pub fn dopple_retaliate(distance: f64) -> &'static str {
    retaliation_kind(distance)
}

/// Jitter eligibility: timestamp due and random below 0.1.
pub fn jitter_due(timestamp: f64, now: f64, random: f64) -> bool {
    timestamp < now && random < JITTER_CHANCE
}

// ---------------------------------------------------------------------------
// Executing state machine over host traits (`doppleganger.ts` `use` /
// `fire` / `bodyThink` / `timeout` / `die` / `pain`).
//
// HOST REMAINDER (documented, not faked): `findRogueSpawnPoint` /
// `checkRogueGroundSpawnPoint` / inventory consume / `rogueSpawnGrow`,
// `game.create` / `game.move` / `game.schedule` / `explode`, and
// `spheres.launch` stay host-bound. The structs and steps below are
// pure decision/execution kernels over `DopplegangerHost` (now/random)
// they never invent a spawn trace or a spawned entity.
// ---------------------------------------------------------------------------

/// Live doppleganger body state (`bodyThink` fields).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DopplegangerBodyState {
    pub frame: i32,
    pub pos1_y: f64,
    pub timestamp: f64,
    pub speed: f64,
}

/// Body think outcome (`bodyThink` yaw leg).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DopplegangerBodyAction {
    /// Jitter fired: new target yaw + next jitter timestamp.
    Jitter { yaw: f64, timestamp: f64 },
    /// Yaw steer toward the target.
    Steer { yaw: f64 },
    /// Within tolerance and not due: frame tick only.
    FrameOnly,
}

/// Jitter target yaw: `random * 350` (second draw in TS).
pub fn jitter_yaw(random: f64) -> f64 {
    random * 350.0
}

/// Jitter timestamp after a jitter: `now + 1`.
pub fn jitter_timestamp(now: f64) -> f64 {
    now + JITTER_DELAY
}

/// One `bodyThink` step: quantized yaw, jitter gate, yaw steer, frame
/// cycle. `roll` is the first random draw (the 0.1 gate); `jitter_draw`
/// is the second draw used only when the gate fires. Mutates `state`
/// (frame, and jitter yaw/timestamp when firing); the host performs
/// `game.move` / `game.show` / `game.schedule(THINK_INTERVAL)`.
pub fn body_think_step(
    state: &mut DopplegangerBodyState,
    angles_y: f64,
    now: f64,
    roll: f64,
    jitter_draw: f64,
) -> DopplegangerBodyAction {
    let yaw = quantized_yaw(angles_y);
    let action = if (state.pos1_y - yaw).abs() < YAW_TOLERANCE {
        if jitter_due(state.timestamp, now, roll) {
            state.pos1_y = jitter_yaw(jitter_draw);
            state.timestamp = jitter_timestamp(now);
            DopplegangerBodyAction::Jitter {
                yaw: state.pos1_y,
                timestamp: state.timestamp,
            }
        } else {
            DopplegangerBodyAction::FrameOnly
        }
    } else {
        DopplegangerBodyAction::Steer {
            yaw: body_yaw_step(angles_y, state.pos1_y, state.speed),
        }
    };
    state.frame = body_frame(state.frame);
    action
}

/// Reschedule interval for `bodyThink` (0.1).
pub fn body_think_schedule() -> f64 {
    THINK_INTERVAL
}

/// Host seam for [`body_think_step`] (`Q2GameServices` subset).
pub trait DopplegangerHost {
    fn now(&self) -> f64;
    fn random(&mut self) -> f64;
    fn frame_seconds(&self) -> f64;
}

/// `bodyThink` over the host: draws now/roll/jitter and steps.
pub fn body_think_over_host(
    state: &mut DopplegangerBodyState,
    host: &mut dyn DopplegangerHost,
    angles_y: f64,
) -> DopplegangerBodyAction {
    let now = host.now();
    let roll = host.random();
    let jitter_draw = host.random();
    body_think_step(state, angles_y, now, roll, jitter_draw)
}

/// `doppleganger_timeout`: explode the chained body then the base.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DopplegangerTimeout {
    /// Body present: explode body, then base.
    ExplodeBoth,
    /// No body: explode base only.
    ExplodeBase,
}

/// Timeout dispatch by body presence.
pub fn dopple_timeout(body_present: bool) -> DopplegangerTimeout {
    if body_present {
        DopplegangerTimeout::ExplodeBoth
    } else {
        DopplegangerTimeout::ExplodeBase
    }
}

/// `doppleganger_die` retaliation: launch only when the enemy exists
/// and is not the team master; kind by distance (>768 hunter).
pub fn dopple_die_retaliation(
    enemy_present: bool,
    distance: f64,
    enemy_is_team_master: bool,
) -> Option<&'static str> {
    if enemy_present && !enemy_is_team_master {
        Some(dopple_retaliate(distance))
    } else {
        None
    }
}

/// `doppleganger_pain`: record the attacker as the enemy.
pub fn dopple_pain(attacker: i32) -> i32 {
    attacker
}

/// `fire` spawn spec (host stamps `game.create` / `game.move`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DopplegangerFireSpec {
    pub classname: &'static str,
    pub body_classname: &'static str,
    pub health: i32,
    pub timeout: f64,
    pub body_speed: f64,
    pub body_z_offset: f64,
    pub bounds_min: [f64; 3],
    pub bounds_max: [f64; 3],
    pub addressable: bool,
}

/// `fire` spec: base `doppleganger` (health 30, timeout 30) + body.
pub fn dopple_fire_spec() -> DopplegangerFireSpec {
    DopplegangerFireSpec {
        classname: DOPPLE_CLASSNAME,
        body_classname: DOPPLE_BODY_CLASSNAME,
        health: BASE_HEALTH,
        timeout: BASE_TIMEOUT,
        body_speed: BODY_SPEED,
        body_z_offset: BODY_Z_OFFSET,
        bounds_min: BASE_BOUNDS_MIN,
        bounds_max: BASE_BOUNDS_MAX,
        addressable: true,
    }
}

/// `use` spawn point (48 forward) ready for the clearance host checks.
pub fn dopple_use_point(origin: [f64; 3], forward: [f64; 3]) -> [f64; 3] {
    spawn_point(origin, forward)
}

#[cfg(test)]
mod q2_doppleganger_tests {
    use super::*;

    #[test]
    fn yaw_and_frames() {
        assert_eq!(quantized_yaw(90.0), 90.0);
        assert!((quantized_yaw(1.0) - 0.999755859375).abs() < 1e-6);
        assert_eq!(body_frame(39), 0);
        assert_eq!(body_frame(0), 1);
        let stepped = body_yaw_step(90.0, 120.0, 30.0);
        assert!((stepped - 120.0).abs() < 1e-6);
        assert_eq!(body_yaw_step(90.0, 91.0, 30.0), 90.0);
        assert_eq!(retaliation_kind(800.0), "hunter");
        assert_eq!(retaliation_kind(768.0), "vengeance");
        assert_eq!(retaliation_kind(100.0), "vengeance");
    }

    #[test]
    fn spawn() {
        assert_eq!(
            spawn_point([0.0, 0.0, 0.0], [1.0, 0.0, 0.0]),
            [48.0, 0.0, 0.0]
        );
        assert_eq!(body_spawn_point([1.0, 2.0, 3.0]), [1.0, 2.0, 11.0]);
        assert_eq!(BASE_BOUNDS_MIN, [-16.0, -16.0, -24.0]);
        assert_eq!(BASE_BOUNDS_MAX, [16.0, 16.0, 32.0]);
        assert!(jitter_due(5.0, 6.0, 0.05));
        assert!(!jitter_due(7.0, 6.0, 0.05));
        assert!(!jitter_due(5.0, 6.0, 0.5));
        assert_eq!(BASE_HEALTH, 30);
        assert_eq!(BASE_TIMEOUT, 30.0);
        assert_eq!(BODY_SPEED, 30.0);
        assert_eq!(RETALIATION_RANGE, 768.0);
    }
}
