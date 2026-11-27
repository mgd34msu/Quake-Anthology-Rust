// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 trap projectile kernels. Pure core of
//! `src/content/q2/missionpacks/projectiles/trap.ts`: capture ranges,
//! gib spin, and fire parameters.

use crate::q2_missionpack_runtime::{CallbackKind, CallbackOutcome};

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
    /// In range and mass >= 400: the trap bursts instead of swallowing.
    Explode,
    /// Within the swallow range: damage 100000, arm frame 5.
    Swallow,
    /// Track/suck only; the host applies velocity.
    Track,
}

/// Suck dispatch by distance + mass (classic 32, rerelease 48). The mass
/// check runs only inside the swallow range, matching the TS nested
/// `if (distance < range) { if (mass >= 400) explode ... }` gate.
pub fn trap_suck_action(distance: f64, mass: i32, rerelease: bool) -> TrapSuckAction {
    if !trap_suck_distance(distance, rerelease) {
        return TrapSuckAction::Track;
    }
    if mass_breaks(mass) {
        return TrapSuckAction::Explode;
    }
    TrapSuckAction::Swallow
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

/// Scan gate (`Trap_Think` / `rerelease/Trap_Think`): the `nearby` capture
/// scan runs only on ticks whose frame dispatch falls through to it.
/// Classic scans from frame 0 through the armed frame 4 (frames < 4
/// increment and still scan; frames > 4 countdown/finish and return),
/// while rerelease scans only on the armed frame 4 (frames < 4 increment
/// and early-return; frames > 4 countdown/finish and early-return).
/// The host performs the `nearby` iteration, `sight`, and suck writes.
pub fn trap_scan_active(frame: i32, rerelease: bool) -> bool {
    if rerelease {
        frame == FRAME_ARMED
    } else {
        frame <= FRAME_ARMED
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

// ---------------------------------------------------------------------------
// Live execution + registration/dispatch (`trap.ts`
// `Q2MissionPackProjectiles::callbacks` getter, `fireTrap`, `Trap_Think`,
// `rerelease/Trap_Think`, `Trap_Gib_Think`, `trapDie`).
//
// Already-owned behavior is reused, not redefined: the swallow damage is
// [`crate::q2_missionpack_projectiles::TRAP_DAMAGE`] (100000), the die
// explode is
// [`crate::q2_missionpack_projectiles::explode_plan`] (`q2:explosion1`),
// the throw-mine clip mask is
// [`crate::q2_missionpack_projectiles::projectile_mask`], the player-
// collision strip is
// [`crate::q2_missionpack_projectiles::player_collision_mask`], the
// throw-mine gravity scale is
// [`crate::q2_mines::mine_gravity_scale`], the trap MOD 39 is the
// `("trap", 39)` entry of
// [`crate::q2_missionpack_damage::MISSION_DAMAGE`], and the
// classname->seed registration rows are
// [`crate::q2_missionpack_ai::live_projectile_registrations`]
// (`food_cube_trap` / `htrap`). The kernels above
// ([`trap_expired`], [`trap_frame_phase`], [`trap_countdown_classic`],
// [`trap_countdown_rerelease`], [`trap_finish_classic`],
// [`trap_finish_rerelease`], [`trap_suck_action`], [`trap_swallow`],
// [`trap_gib_action`], [`trap_gib_degrees`], [`trap_gib_close`],
// [`trap_tick_action`], [`trap_scan_active`], [`trap_fire_spec`],
// [`trap_instant`]) stay the
// decision kernels; plans below mirror one TS method each (spawn fields,
// schedule, sound/behavior, capture/suck/swallow, gib/food legs) and the
// host performs `game.create` / `game.move` / `game.schedule` /
// `game.remove` / `game.damage` / `nearby` / `sight` / `trace` / sounds /
// effects.
//
// HOST REMAINDER (documented, not faked): `throwMine` spawn
// (`game.create`, velocity lob with gravity scale, `teamMaster`,
// `damageableTarget`), `game.move` bounds/velocity writes, `game.schedule`
// / `game.remove`, `game.damage` / `radiusDamage`, `nearby` iteration
// order, `sight` / `trace` outcomes, combat `create` / `setTraits`,
// `canTarget`, `changeYaw`, `playerNoise`, `grenadeEffect`,
// `publishProjectile`, spawn/think/cancel/show for the foodcube, and
// `Q2GameServices` body writes stay host-bound. Plans take those
// outcomes as explicit facts and never invent a trace result.
// ---------------------------------------------------------------------------

/// Classic think seed (`callbacks.think.Trap_Think`).
pub const TRAP_THINK_CLASSIC: &str = "Trap_Think";
/// Rerelease think seed (`callbacks.think["rerelease/Trap_Think"]`).
pub const TRAP_THINK_RERELEASE: &str = "rerelease/Trap_Think";
/// Gib orbit think seed (`callbacks.think.Trap_Gib_Think`).
pub const TRAP_GIB_THINK_NAME: &str = "Trap_Gib_Think";
/// Trap die seed (`callbacks.die.trap_die`); `explode` default.
pub const TRAP_DIE_NAME: &str = "trap_die";
/// Suck sound (`weapons/trapsuck.wav`).
pub const TRAP_SUCK_SOUND: &str = "weapons/trapsuck.wav";
/// Swallowed countdown down sound (`weapons/trapdown.wav`).
pub const TRAP_DOWN_SOUND: &str = "weapons/trapdown.wav";
/// Rerelease foodcube finish sound (`misc/fhit3.wav`).
pub const TRAP_FOOD_SOUND: &str = "misc/fhit3.wav";
/// Publish weapon item (`q2:ammo_trap`).
pub const TRAP_FIRE_WEAPON: &str = "q2:ammo_trap";
/// Publish role (`grenade`).
pub const TRAP_FIRE_ROLE: &str = "grenade";
/// Swallow means-of-death (`mod.trap` 39).
pub const TRAP_MOD: i32 = 39;
/// Rerelease foodcube classname (`item_foodcube`).
pub const TRAP_FOOD_CLASSNAME: &str = "item_foodcube";
/// Classic foodcube classname after spawn rename (`foodcube`).
pub const TRAP_FOOD_CLASSNAME_CLASSIC: &str = "foodcube";
/// Classic countdown gib classname (`trap_gib`).
pub const TRAP_GIB_CLASSNAME: &str = "trap_gib";
/// Rerelease orbit gib classname (`gib`).
pub const TRAP_RERELEASE_GIB_CLASSNAME: &str = "gib";
/// Gib orbit trace mask (`mask: 3`).
pub const TRAP_GIB_TRACE_MASK: i32 = 3;
/// Foodcube spawnflags (`65536`).
pub const TRAP_FOOD_SPAWNFLAGS: i32 = 65536;
/// Rerelease gib capture radius (128).
pub const TRAP_GIB_RADIUS: f64 = 128.0;
/// Classic instant-trap falloff (24 held, 16 otherwise).
pub const TRAP_INSTANT_FALLOFF_HELD: f64 = 24.0;
/// Classic instant-trap falloff (not held).
pub const TRAP_INSTANT_FALLOFF: f64 = 16.0;
/// Classic foodcube z offset (+16).
pub const TRAP_FOOD_Z_CLASSIC: f64 = 16.0;
/// Rerelease fire clip mask (`0x42004003`).
pub const TRAP_CLIP_RERELEASE: i32 = 0x42004003;
/// Rerelease fire flags (`0x20000 | 0x2000` plus the `2**32` high bit).
pub const TRAP_FLAGS_RERELEASE: i64 = (0x20000 | 0x2000) + (1_i64 << 32);
/// Gekk gib model (style 1).
pub const TRAP_GIB_MODEL_GEKK: &str = "models/objects/gekkgib/torso/tris.md2";
/// Chest gib model (mass > 200).
pub const TRAP_GIB_MODEL_CHEST: &str = "models/objects/gibs/chest/tris.md2";
/// Meat gib model (default).
pub const TRAP_GIB_MODEL_MEAT: &str = "models/objects/gibs/sm_meat/tris.md2";
/// Gekk gib effects (`26 | 2`).
pub const TRAP_GIB_EFFECTS_GEKK: i32 = 26 | 2;
/// Plain gib effects (`1 | 2`).
pub const TRAP_GIB_EFFECTS: i32 = 1 | 2;
/// Instant-trap noise kind (`impact`).
pub const TRAP_INSTANT_NOISE: &str = "impact";
/// Rerelease foodcube yaw upper bound (random * 360).
pub const TRAP_FOOD_YAW_MAX: f64 = 360.0;

/// `add` (`*3Double`), reused from `q2_missionpack_state`.
fn add3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    crate::q2_missionpack_state::vec_add(a, b)
}
/// `subtract` (`sub3Double`), reused from `q2_missionpack_state`.
fn sub3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    crate::q2_missionpack_state::vec_subtract(a, b)
}
/// `scale` (`scale3Double`), reused from `q2_missionpack_state`.
fn scale3(a: [f64; 3], s: f64) -> [f64; 3] {
    crate::q2_missionpack_state::vec_scale(a, s)
}
/// `length` (`hypot3`): `Math.hypot` precision.
fn len3(v: [f64; 3]) -> f64 {
    v[0].hypot(v[1]).hypot(v[2])
}
/// `normalize` (`normalize3DoubleHypot`): a zero vector returns itself.
fn norm3(v: [f64; 3]) -> [f64; 3] {
    let magnitude = len3(v);
    if magnitude == 0.0 {
        v
    } else {
        scale3(v, 1.0 / magnitude)
    }
}
/// `dot` (`dot3Double`): full-double dot.
fn dot3(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
/// `cross` (`cross3Double`): full-double cross product.
fn cross3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
/// `angleVectorsRule(angles, "native")` (full double): (forward, right, up).
fn angle_axes_native(angles: [f64; 3]) -> ([f64; 3], [f64; 3], [f64; 3]) {
    let yaw = angles[1] * std::f64::consts::PI / 180.0;
    let pitch = angles[0] * std::f64::consts::PI / 180.0;
    let roll = angles[2] * std::f64::consts::PI / 180.0;
    let (sy, cy) = (yaw.sin(), yaw.cos());
    let (sp, cp) = (pitch.sin(), pitch.cos());
    let (sr, cr) = (roll.sin(), roll.cos());
    let forward = [cp * cy, cp * sy, -sp];
    let right = [-sr * sp * cy + cr * sy, -sr * sp * sy - cr * cy, -sr * cp];
    let up = [cr * sp * cy + sr * sy, cr * sp * sy - sr * cy, cr * cp];
    (forward, right, up)
}
/// `vectorToAnglesRule(value, "native")` (full double, wrapped pitch).
fn vector_to_angles_native(value: [f64; 3]) -> [f64; 3] {
    if value[0] == 0.0 && value[1] == 0.0 {
        return [if value[2] > 0.0 { -90.0 } else { -270.0 }, 0.0, 0.0];
    }
    let mut yaw = (value[1].atan2(value[0]) * 180.0) / std::f64::consts::PI;
    if yaw < 0.0 {
        yaw += 360.0;
    }
    let forward = (value[0] * value[0] + value[1] * value[1]).sqrt();
    let mut pitch = (value[2].atan2(forward) * 180.0) / std::f64::consts::PI;
    if pitch < 0.0 {
        pitch += 360.0;
    }
    [-pitch, yaw, 0.0]
}
/// Rodrigues rotation of `v` about `up` by `radians` (TS orbit/gib form).
fn rotate_around_up(v: [f64; 3], up: [f64; 3], radians: f64) -> [f64; 3] {
    add3(
        add3(
            scale3(v, radians.cos()),
            scale3(cross3(up, v), radians.sin()),
        ),
        scale3(up, dot3(up, v) * (1.0 - radians.cos())),
    )
}

/// Classic capture gate (`Trap_Think` scan): self, non-player/non-monster,
/// dead, or unseen actors skip. The host supplies `health` as
/// `combat.read()?.health ?? 0` and `sight_clear` as `sight(trap, actor)`.
/// The body-presence leg lives in [`trap_classic_pick`], matching TS.
pub fn trap_classic_capture(
    is_self: bool,
    is_player: bool,
    is_monster: bool,
    health: f64,
    sight_clear: bool,
) -> bool {
    !is_self && (is_player || is_monster) && health > 0.0 && sight_clear
}

/// Rerelease deathmatch explode gate (`rerelease/Trap_Think` scan head):
/// a deathmatch `info_player_*` / `misc_teleporter_dest` / `item_flag_*`
/// classname in sight detonates the trap immediately. The host supplies
/// `target_classname` as `game.entity(actor)?.classname` (`None` when
/// missing) and `sight_clear` as `sight(target, trap)`.
pub fn trap_rerelease_dm_explode(
    deathmatch: bool,
    target_classname: Option<&str>,
    sight_clear: bool,
) -> bool {
    if !deathmatch {
        return false;
    }
    let classname = match target_classname {
        Some(classname) => classname,
        None => return false,
    };
    (classname.starts_with("info_player_")
        || classname == "misc_teleporter_dest"
        || classname.starts_with("item_flag_"))
        && sight_clear
}

/// Rerelease capture gate (`rerelease/Trap_Think` scan): self, non-player/
/// non-monster, non-deathmatch player, untargetable (non-team-master with
/// `canTarget` false), dead, bodiless, or unseen actors skip. The host
/// supplies `is_team_master` as `actor == teamMaster` and `can_target` as
/// `hooks.canTarget(teamMaster, actor)`.
#[allow(clippy::too_many_arguments)]
pub fn trap_rerelease_capture(
    is_self: bool,
    is_player: bool,
    is_monster: bool,
    deathmatch: bool,
    is_team_master: bool,
    can_target: bool,
    health: f64,
    body_present: bool,
    sight_clear: bool,
) -> bool {
    if is_self {
        return false;
    }
    if !is_player && !is_monster {
        return false;
    }
    if !deathmatch && is_player {
        return false;
    }
    if !is_team_master && !can_target {
        return false;
    }
    health > 0.0 && body_present && sight_clear
}

/// Classic nearest pick (`Trap_Think` scan): the first valid candidate
/// wins immediately without a body/distance check (`best === null` leg);
/// later candidates need a body and a truncated distance below the
/// running `oldLength` (initial [`NEAREST_INITIAL`]). Each entry is
/// (gate-passed, trap-to-target-origin distance); `None` distance means
/// no body. Returns the winning candidate index.
pub fn trap_classic_pick(candidates: &[(bool, Option<f64>)]) -> Option<usize> {
    let mut best: Option<usize> = None;
    let mut old_length = NEAREST_INITIAL as f64;
    for (index, (gate, distance)) in candidates.iter().enumerate() {
        if !gate {
            continue;
        }
        if best.is_none() {
            best = Some(index);
            continue;
        }
        let Some(distance) = distance else {
            continue;
        };
        let truncated = distance.trunc();
        if truncated < old_length {
            old_length = truncated;
            best = Some(index);
        }
    }
    best
}

/// Rerelease nearest pick (`rerelease/Trap_Think` scan): the smallest raw
/// distance below the running nearest (initial [`NEAREST_INITIAL`]).
/// Each entry is (gate-passed, trap-to-target-origin distance). Returns
/// the winning candidate index.
pub fn trap_rerelease_pick(candidates: &[(bool, f64)]) -> Option<usize> {
    let mut best: Option<usize> = None;
    let mut nearest = NEAREST_INITIAL as f64;
    for (index, (gate, distance)) in candidates.iter().enumerate() {
        if !gate {
            continue;
        }
        if best.is_none() || *distance < nearest {
            nearest = *distance;
            best = Some(index);
        }
    }
    best
}

/// Suck origin (`Trap_Think` / `rerelease/Trap_Think`): grounded targets
/// float 1 unit above the origin; airborne targets keep their origin.
pub fn trap_suck_origin(origin: [f64; 3], ground_null: bool) -> [f64; 3] {
    if ground_null {
        origin
    } else {
        [origin[0], origin[1], origin[2] + 1.0]
    }
}

/// Classic swallow distance: the TS gate truncates the trap-to-suck-origin
/// length before comparing against [`SWALLOW_RANGE`].
pub fn trap_classic_swallow_distance(raw_distance: f64) -> f64 {
    raw_distance.trunc()
}

/// Suck velocity write (`velocity(..., liftGround = true)`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrapSuckVelocity {
    pub velocity: [f64; 3],
}

/// Classic player suck: target velocity plus the trap direction at 250.
/// `delta` is the trap origin minus the [`trap_suck_origin`].
pub fn trap_classic_player_velocity(
    target_velocity: [f64; 3],
    delta: [f64; 3],
) -> TrapSuckVelocity {
    TrapSuckVelocity {
        velocity: add3(target_velocity, scale3(norm3(delta), SUCK_PLAYER)),
    }
}

/// Classic monster suck: ideal yaw from `delta`, then forward at 256.
/// `target_angles` are the post-write body angles the TS read-back sees.
pub fn trap_classic_monster_velocity(delta: [f64; 3], target_angles: [f64; 3]) -> (f64, [f64; 3]) {
    let yaw = vector_to_angles_native(delta)[1];
    let (forward, _, _) = angle_axes_native(target_angles);
    (yaw, scale3(forward, SUCK_MONSTER))
}

/// Rerelease suck: target velocity plus the trap direction at
/// `max(64, min(cap, cap - raw_distance))`. `delta` is the trap origin
/// minus the [`trap_suck_origin`]; the host passes the raw length.
pub fn trap_rerelease_velocity(
    target_velocity: [f64; 3],
    delta: [f64; 3],
    is_player: bool,
) -> TrapSuckVelocity {
    TrapSuckVelocity {
        velocity: add3(
            target_velocity,
            scale3(
                norm3(delta),
                rerelease_suck(rerelease_suck_cap(is_player), len3(delta)),
            ),
        ),
    }
}

/// Classic swallow style (`Trap_Think`): a `monster_gekk` victim arms
/// style 1 (gekkgib gibs), anything else style 0.
pub fn trap_classic_style(target_classname: Option<&str>) -> i32 {
    if target_classname == Some("monster_gekk") {
        1
    } else {
        0
    }
}

/// Frame-5 down-sound gate: only the first countdown tick (`wait === 64`
/// before the decrement) plays `weapons/trapdown.wav`.
pub fn trap_down_due(wait: i32) -> bool {
    wait == WAIT_RESET
}

/// Rerelease latched-sound gate: the `weapons/trapsuck.wav` loop starts
/// only when the entity sound is not already that path.
pub fn trap_rerelease_needs_sound(current_sound: &str) -> bool {
    current_sound != TRAP_SUCK_SOUND
}

/// Armed effects bit (`effects & ~0x2000000` cleared, then set when
/// armed while `frame == 4` / `frame >= 4`).
pub fn trap_effects_armed(effects: i32, armed: bool) -> i32 {
    if armed {
        effects | EFFECT_ARMED
    } else {
        effects & !EFFECT_ARMED
    }
}

/// Swallow `game.damage` record (`Trap_Think` / `rerelease/Trap_Think`):
/// `damage(target, trap, attacker, 100000, 1, zero, point, zero,
/// mod.trap, 0, "q2:ammo_trap")`. The attacker is the trap owner
/// (classic) or the team master (rerelease); the host performs the call.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrapSwallowDamage {
    pub target: i32,
    pub inflictor: i32,
    pub attacker: i32,
    pub amount: f64,
    pub kick: f64,
    pub point: [f64; 3],
    pub means: i32,
    pub flags: i32,
    pub weapon: &'static str,
}

/// Swallow damage from the suck point at the projectile `TRAP_DAMAGE`.
pub fn trap_swallow_damage(
    target: i32,
    inflictor: i32,
    attacker: i32,
    point: [f64; 3],
) -> TrapSwallowDamage {
    TrapSwallowDamage {
        target,
        inflictor,
        attacker,
        amount: crate::q2_missionpack_projectiles::TRAP_DAMAGE,
        kick: 1.0,
        point,
        means: TRAP_MOD,
        flags: 0,
        weapon: TRAP_FIRE_WEAPON,
    }
}

/// Classic countdown gib spawn (`Trap_Think` frame 5): one of three
/// `trap_gib` entities tossed from the trap origin. The host performs
/// `game.create`, the move/bounds write, combat create, solid/motion,
/// show, and the 0.1 `freeProjectile` schedule.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrapGibSpawn {
    pub origin: [f64; 3],
    pub angles: [f64; 3],
    pub model: &'static str,
    pub effects: i32,
    pub schedule_free: f64,
}

/// Countdown gib for `index` (0..3) at `wait`/`delay`. The orbit point is
/// `origin + rotated * (1 + wait / 2) + forward` with `z` pinned to
/// `trap_origin.z + wait`; the model is the gekk torso (style 1), chest
/// (mass > 200), or meat gib.
pub fn trap_gib_spawn(
    index: i32,
    wait: i32,
    delay: f64,
    trap_angles: [f64; 3],
    trap_origin: [f64; 3],
    style: i32,
    mass: i32,
) -> TrapGibSpawn {
    let (forward, right, up) = angle_axes_native(trap_angles);
    let radians = ((120.0 * index as f64 + delay) * std::f64::consts::PI) / 180.0;
    let rotated = rotate_around_up(right, up, radians);
    let base = add3(
        add3(trap_origin, scale3(rotated, 1.0 + wait as f64 / 2.0)),
        forward,
    );
    let model = if style == 1 {
        TRAP_GIB_MODEL_GEKK
    } else if mass > 200 {
        TRAP_GIB_MODEL_CHEST
    } else {
        TRAP_GIB_MODEL_MEAT
    };
    TrapGibSpawn {
        origin: [base[0], base[1], trap_origin[2] + wait as f64],
        angles: trap_angles,
        model,
        effects: if style == 1 {
            TRAP_GIB_EFFECTS_GEKK
        } else {
            TRAP_GIB_EFFECTS
        },
        schedule_free: THINK_INTERVAL,
    }
}

/// Rerelease gib capture gate (`rerelease/Trap_Think` swallow tail): a
/// `gib` entity within 128 of the trap joins the orbit.
pub fn trap_rerelease_gib_capture(classname: &str, distance: f64) -> bool {
    classname == TRAP_RERELEASE_GIB_CLASSNAME && distance <= TRAP_GIB_RADIUS
}

/// Foodcube spawn record (`Trap_Think` / `rerelease/Trap_Think` frame 8).
/// The host performs `game.spawn`, the move, and the edition tail
/// (classic: classname rename + toss motion; rerelease: scale, random
/// yaw, `think`/`cancel`/`show`, `misc/fhit3.wav`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrapFoodPlan {
    pub classname: &'static str,
    pub count: i32,
    pub spawnflags: i32,
    pub z_offset: f64,
    pub scale: f64,
    pub angles_y: Option<f64>,
    pub velocity_z: f64,
    pub motion: Option<&'static str>,
    pub think_cancel_show: bool,
    pub sound: Option<&'static str>,
}

/// Classic finish foodcube: `foodcube` at `+16`, up 400, toss motion.
pub fn trap_food_classic(count: i32) -> TrapFoodPlan {
    TrapFoodPlan {
        classname: TRAP_FOOD_CLASSNAME_CLASSIC,
        count,
        spawnflags: TRAP_FOOD_SPAWNFLAGS,
        z_offset: TRAP_FOOD_Z_CLASSIC,
        scale: 1.0,
        angles_y: None,
        velocity_z: FOODCUBE_SPEED,
        motion: Some("toss"),
        think_cancel_show: false,
        sound: None,
    }
}

/// Rerelease finish foodcube: `item_foodcube` at `+24 * scale`, scaled
/// by `1 + (accel - 100) / 300`, random yaw from `random_yaw` (0..360),
/// up 400, think/cancel/show, `misc/fhit3.wav`.
pub fn trap_food_rerelease(count: i32, accel: f64, random_yaw: f64) -> TrapFoodPlan {
    TrapFoodPlan {
        classname: TRAP_FOOD_CLASSNAME,
        count,
        spawnflags: TRAP_FOOD_SPAWNFLAGS,
        z_offset: TRAP_FOOD_OFFSET * foodcube_scale(accel),
        scale: foodcube_scale(accel),
        angles_y: Some(random_yaw * TRAP_FOOD_YAW_MAX),
        velocity_z: FOODCUBE_SPEED,
        motion: None,
        think_cancel_show: true,
        sound: Some(TRAP_FOOD_SOUND),
    }
}

/// Gib orbit move (`Trap_Gib_Think`): the `150 * frame_seconds + delay`
/// degree rotation about the trap up axis. The host traces
/// `gib_origin -> trap_origin - rotated` with [`TRAP_GIB_TRACE_MASK`]
/// and supplies the `trace_end`; the move closes `15 * frame_seconds`
/// along the original delta with yaw plus degrees.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrapGibOrbit {
    pub degrees: f64,
    pub rotated: [f64; 3],
    pub new_origin: [f64; 3],
    pub new_yaw: f64,
    pub schedule: f64,
}

/// Gib orbit tick from the trace end.
pub fn trap_gib_orbit(
    trap_origin: [f64; 3],
    trap_angles: [f64; 3],
    gib_origin: [f64; 3],
    gib_angles: [f64; 3],
    delay: f64,
    frame_seconds: f64,
    trace_end: [f64; 3],
) -> TrapGibOrbit {
    let (_, _, up) = angle_axes_native(trap_angles);
    let degrees = trap_gib_degrees(frame_seconds, delay);
    let radians = (degrees * std::f64::consts::PI) / 180.0;
    let delta = sub3(trap_origin, gib_origin);
    let rotated = rotate_around_up(delta, up, radians);
    TrapGibOrbit {
        degrees,
        rotated,
        new_origin: add3(
            trace_end,
            scale3(norm3(delta), trap_gib_close(frame_seconds)),
        ),
        new_yaw: gib_angles[1] + degrees,
        schedule: frame_seconds,
    }
}

/// Trap die record (`trapDie`): a plain `explode` (`q2:explosion1` +
/// remove), reused from `q2_missionpack_projectiles`.
pub fn trap_die_plan() -> crate::q2_missionpack_projectiles::ExplodePlan {
    crate::q2_missionpack_projectiles::explode_plan(None)
}

/// `fireTrap` spawn plan over `throwMine`: classname, callback seeds,
/// bomb fields, collision box, and the `publishProjectile` behavior.
/// The `throwMine` remainder (model `g_trap`, velocity lob with
/// [`crate::q2_mines::THROW_RENDER_FLAGS`] / `teamMaster` /
/// `damageableTarget`), the rerelease `die` assignment
/// ([`TRAP_DIE_NAME`]), the combat creates (health 20 damageable vs
/// health 0 not damageable), the first think after 1s, and the classic
/// instant leg (`playerNoise`, `radiusDamage`, `grenadeEffect`, remove)
/// stay host-bound behind [`trap_fire_spec`] and [`trap_instant`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrapFirePlan {
    pub classname: &'static str,
    pub think_seed: &'static str,
    pub touch_seed: &'static str,
    pub die_seed: &'static str,
    pub model: &'static str,
    pub effects: i32,
    pub render_flags: i32,
    pub flags: i64,
    pub clip_mask: i32,
    pub angular_y: i32,
    pub bounds_min: [f64; 3],
    pub bounds_max: [f64; 3],
    pub sound: &'static str,
    pub weapon: &'static str,
    pub role: &'static str,
    pub health: i32,
    pub can_take_damage: bool,
    pub timestamp_offset: f64,
    pub think_delay: f64,
    pub damage: f64,
    pub damage_radius: f64,
    pub spawnflags: i32,
    pub damageable_target: bool,
    pub team_master_null: bool,
    pub gravity_scale: f64,
    pub instant: bool,
    pub instant_falloff: f64,
    pub instant_noise: &'static str,
}

/// Rerelease `fireTrap` up axis: `angleVectorsRule` of the shot
/// `direction` (forward/right/up triple).
pub fn trap_direction_axes(direction: [f64; 3]) -> ([f64; 3], [f64; 3], [f64; 3]) {
    angle_axes_native(vector_to_angles_native(direction))
}

/// Rerelease `fireTrap` base-up: `dot(velocity - direction * speed, up)`.
pub fn trap_rerelease_base_up(
    body_velocity: [f64; 3],
    direction: [f64; 3],
    speed: f64,
    up: [f64; 3],
) -> f64 {
    dot3(sub3(body_velocity, scale3(direction, speed)), up)
}

/// Rerelease `fireTrap` up-velocity correction:
/// `base_up * (gravity / 800 - 1)` along the up axis.
pub fn trap_rerelease_up_adjust(base_up: f64, gravity: f64) -> f64 {
    base_up * (gravity / 800.0 - 1.0)
}

/// `fireTrap` spawn plan: rerelease `food_cube_trap` (flags
/// [`TRAP_FLAGS_RERELEASE`], clip [`TRAP_CLIP_RERELEASE`] with the
/// player-collide strip, health 20 damageable) vs classic `htrap`
/// (held spawnflags, damage/radius passthrough, health 0 not
/// damageable, `teamMaster`/`damageableTarget` cleared). `gravity` is
/// the resolved `hooks.gravity ?? inputs.gravity ?? 800` value.
#[allow(clippy::too_many_arguments)]
pub fn trap_fire_plan(
    rerelease: bool,
    held: bool,
    timer: f64,
    damage: f64,
    radius: f64,
    gravity: f64,
    is_player: bool,
    players_collide: bool,
) -> TrapFirePlan {
    let spec = trap_fire_spec(rerelease, held);
    let instant = !rerelease && trap_instant(timer);
    TrapFirePlan {
        classname: spec.classname,
        think_seed: if rerelease {
            TRAP_THINK_RERELEASE
        } else {
            TRAP_THINK_CLASSIC
        },
        touch_seed: "",
        die_seed: TRAP_DIE_NAME,
        model: spec.model,
        effects: 0,
        render_flags: 0,
        flags: if rerelease { TRAP_FLAGS_RERELEASE } else { 0 },
        clip_mask: if rerelease {
            crate::q2_missionpack_projectiles::player_collision_mask(
                true,
                is_player,
                players_collide,
                TRAP_CLIP_RERELEASE,
            )
        } else {
            crate::q2_missionpack_projectiles::projectile_mask(false)
        },
        angular_y: TRAP_ANGULAR,
        bounds_min: TRAP_BOUNDS_MIN,
        bounds_max: TRAP_BOUNDS_MAX,
        sound: TRAP_LOOP,
        weapon: TRAP_FIRE_WEAPON,
        role: TRAP_FIRE_ROLE,
        health: spec.health,
        can_take_damage: rerelease,
        timestamp_offset: TRAP_LIFETIME,
        think_delay: 1.0,
        damage: if rerelease { 0.0 } else { damage },
        damage_radius: if rerelease { 0.0 } else { radius },
        spawnflags: if rerelease { 0 } else { spec.spawnflags },
        damageable_target: rerelease,
        team_master_null: !rerelease,
        gravity_scale: crate::q2_mines::mine_gravity_scale(rerelease, false, gravity),
        instant,
        instant_falloff: if held {
            TRAP_INSTANT_FALLOFF_HELD
        } else {
            TRAP_INSTANT_FALLOFF
        },
        instant_noise: TRAP_INSTANT_NOISE,
    }
}

/// Dispatch a trap callback by name: think/die names from the
/// `callbacks` tables; touch/pain (absent in `trap.ts`) are Unknown.
pub fn dispatch_callback(kind: CallbackKind, name: &str) -> CallbackOutcome {
    let known = match kind {
        CallbackKind::Think => TRAP_THINK_NAMES.contains(&name),
        CallbackKind::Touch => false,
        CallbackKind::Die => TRAP_DIE_NAMES.contains(&name),
        CallbackKind::Pain => false,
    };
    if known {
        CallbackOutcome::Handled {
            kind,
            name: name.to_string(),
        }
    } else {
        CallbackOutcome::Unknown {
            kind,
            name: name.to_string(),
        }
    }
}

/// Assembled trap module (`Q2MissionPackProjectiles` trap slice):
/// registration lists, callback dispatch, and the fire plan. Step
/// execution stays in the free kernels above; reason state travels in
/// [`TrapState`]. The swallow `setTraits`/`solid`/`die = null` writes,
/// the DM `owner = null` write, `motion`/`show`, the gib
/// `serverFlags`/combat/solid/motion/show writes, the classic
/// foodcube `classname` rename, and the rerelease
/// `scale`/`think`/`cancel`/`show` tail stay host-bound behind the
/// plans above.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrapModule {
    pub rerelease: bool,
    pub deathmatch: bool,
}

impl TrapModule {
    /// Trap think callback names (`callbacks.think` additions).
    pub fn think_names(&self) -> Vec<&'static str> {
        TRAP_THINK_NAMES.to_vec()
    }

    /// Trap touch callback names (`callbacks.touch` additions; none in
    /// `trap.ts`, always empty).
    pub fn touch_names(&self) -> Vec<&'static str> {
        Vec::new()
    }

    /// Trap die callback names (`callbacks.die` additions).
    pub fn die_names(&self) -> Vec<&'static str> {
        TRAP_DIE_NAMES.to_vec()
    }

    /// `fireTrap` spawn plan: `food_cube_trap` off
    /// `rerelease/Trap_Think` (rerelease) or `htrap` off `Trap_Think`
    /// (classic); both off a 1s delay with `timestamp = now + 30`.
    pub fn fire_trap(
        &self,
        damage: f64,
        radius: f64,
        timer: f64,
        held: bool,
        gravity: f64,
        is_player: bool,
        players_collide: bool,
    ) -> TrapFirePlan {
        trap_fire_plan(
            self.rerelease,
            held,
            timer,
            damage,
            radius,
            gravity,
            is_player,
            players_collide,
        )
    }
}
