// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 sphere kernels. Pure core of
//! `src/content/q2/missionpacks/spheres.ts`: dopple flags, lifetime,
//! chase speeds, and launch parameters.

/// Doppler flag: classic 0x100, rerelease 0x10000.
pub const DOPPLE_FLAG_CLASSIC: i32 = 0x100;
pub const DOPPLE_FLAG_RERELEASE: i32 = 0x10000;
/// Sphere lifetime.
pub const SPHERE_LIFETIME: f64 = 30.0;
/// Sphere chase speed.
pub const CHASE_SPEED: f64 = 500.0;
/// Sphere catch distance.
pub const CATCH_DISTANCE: f64 = 1.0;
/// Defender fire delay.
pub const DEFENDER_FIRE_DELAY: f64 = 0.4;
/// Sphere think interval.
pub const THINK_INTERVAL: f64 = 0.1;
/// Defender frame cycle cap.
pub const FRAME_CAP: i32 = 19;
/// Hunter yaw clamp.
pub const HUNTER_YAW_CLAMP: f64 = 40.0;
/// Sphere touch direct damage.
pub const TOUCH_DAMAGE: i32 = 10000;
/// Sphere touch radius damage.
pub const TOUCH_RADIUS: i32 = 512;
/// Sphere touch knockback.
pub const TOUCH_KNOCKBACK: i32 = 1;
/// Sphere touch radius knockback.
pub const TOUCH_RADIUS_KNOCKBACK: i32 = 256;
/// Sphere touch flags.
pub const TOUCH_FLAGS: i32 = 64;
/// Pain effects bits: vengeance 16, hunter 8|0x4000000.
pub const VENGEANCE_EFFECT: i32 = 16;
pub const HUNTER_EFFECT: i32 = 8 | 0x4000000;
/// Sphere camera owner flag.
pub const CAMERA_FLAG: i32 = 0x4000;
/// Sphere render flags.
pub const SPHERE_RENDER_FLAGS: i32 = 8 | 0x8000;
/// Sphere pain lifetime.
pub const PAIN_LIFETIME: f64 = 15.0;
/// Hunter camera range.
pub const HUNTER_CAMERA_RANGE: f64 = 192.0;
/// Vengeance angular velocity.
pub const VENGEANCE_ANGULAR: [f64; 3] = [30.0, 30.0, 0.0];

/// Doppler flag by edition.
pub fn dopple_flag(rerelease: bool) -> i32 {
    if rerelease {
        DOPPLE_FLAG_RERELEASE
    } else {
        DOPPLE_FLAG_CLASSIC
    }
}

/// Launch spawnflag by kind: defender 1, hunter 2, vengeance 4.
pub fn sphere_spawnflags(kind: &str, dopple: bool, rerelease: bool) -> i32 {
    let base = match kind {
        "defender" => 1,
        "hunter" => 2,
        _ => 4,
    };
    if dopple {
        base | dopple_flag(rerelease)
    } else {
        base
    }
}

/// Sphere model path.
pub fn sphere_model(kind: &str) -> String {
    let name = if kind == "vengeance" { "vengnce" } else { kind };
    format!("models/items/{name}/tris.md2")
}

/// Idle loop sound.
pub fn idle_sound(kind: &str) -> String {
    let prefix = match kind {
        "defender" => "d",
        "hunter" => "h",
        _ => "v",
    };
    format!("spheres/{prefix}_idle.wav")
}

/// Chase speed by distance: 500 beyond 500, distance/frame below 20,
/// else distance.
pub fn chase_speed(distance: f64, frame_seconds: f64) -> f64 {
    if distance > 500.0 {
        500.0
    } else if distance < 20.0 {
        distance / frame_seconds
    } else {
        distance
    }
}

/// Caught when within 1 unit.
pub fn caught(distance: f64) -> bool {
    distance <= CATCH_DISTANCE
}

/// Hunter yaw step: clamp(delta, -40, 40) after ±180 wrap.
pub fn hunter_yaw_delta(current: f64, ideal: f64) -> f64 {
    let mut delta = ideal - (((current % 360.0) + 360.0) % 360.0);
    if delta > 180.0 {
        delta -= 360.0;
    }
    if delta < -180.0 {
        delta += 360.0;
    }
    delta.clamp(-HUNTER_YAW_CLAMP, HUNTER_YAW_CLAMP)
}

/// Defender frame cycle: ++frame, wrap past 19.
pub fn defender_frame(frame: i32) -> i32 {
    let next = frame + 1;
    if next > FRAME_CAP {
        0
    } else {
        next
    }
}

/// Defender fire eligibility: enemy alive, delay due, sight clear.
pub fn defender_fires(enemy_alive: bool, delay: f64, now: f64, sight: bool) -> bool {
    enemy_alive && delay <= now && sight
}

// ---------------------------------------------------------------------------
// Live lifecycle (`spheres.ts`): think/touch/pain/die + launch dispatch.
// ---------------------------------------------------------------------------

/// Sphere callbacks.
pub const SPHERE_THINK_NAMES: &[&str] = &[
    "sphere_think_explode",
    "defender_think",
    "hunter_think",
    "vengeance_think",
];
pub const SPHERE_PAIN_NAMES: &[&str] = &["defender_pain", "hunter_pain", "vengeance_pain"];
pub const SPHERE_DIE_NAMES: &[&str] = &["sphere_explode", "sphere_if_idle_die"];
pub const SPHERE_TOUCH_NAMES: &[&str] = &["hunter_touch", "vengeance_touch"];
/// Sphere classnames + launch loops.
pub const SPHERE_CLASSNAME: &str = "sphere";
/// Launch lifetime (30s).
pub const LAUNCH_LIFETIME: f64 = 30.0;
/// Defender fire point z offset (+2) and blaster2 fire params (10 dmg, 1000 speed).
pub const DEFENDER_FIRE_Z: f64 = 2.0;
pub const DEFENDER_FIRE_DAMAGE: f64 = 10.0;
pub const DEFENDER_FIRE_SPEED: f64 = 1000.0;
/// Hunter camera range (192).
pub const CAMERA_RANGE: f64 = 192.0;

/// Sphere think name by kind.
pub fn sphere_think(kind: &str) -> Option<&'static str> {
    match kind {
        "defender" => Some("defender_think"),
        "hunter" => Some("hunter_think"),
        "vengeance" => Some("vengeance_think"),
        _ => None,
    }
}

/// Sphere pain activation (hunter/vengeance): arm the chase unless the owner
/// is alive and either is the attacker or is not the owner in a live sphere.
pub fn pain_arms(dopple: bool, owner_health: f64, attacker_is_owner: bool) -> bool {
    dopple || owner_health <= 0.0 || !attacker_is_owner
}

/// Fly altitude: owner max z + 4.
pub fn fly_height(owner: f64) -> f64 {
    owner + 4.0
}

// ---------------------------------------------------------------------------
// Executing state machines over host traits (`spheres.ts`
// `launch` / `defenderThink` / `hunterThink` / `vengeanceThink` /
// `fly` / `chase` / `touch` / `*_pain` / `expire` / `die`).
//
// HOST REMAINDER (documented, not faked): `game.create` / `game.move` /
// `game.schedule` / `game.remove` / `game.damage` / `radiusDamage` /
// `sight` / `publishProjectile` / `loop` sounds / `throwGib` /
// `playerEffect` (sphere-camera) stay host-bound. Steps below are pure
// kernels over `SphereHost` (now/intermission/frame clock) and never
// invent a trace result.
// ---------------------------------------------------------------------------

/// Sphere kind (`Q2SphereKind`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SphereKind {
    Defender,
    Hunter,
    Vengeance,
}

impl SphereKind {
    pub fn as_str(self) -> &'static str {
        match self {
            SphereKind::Defender => "defender",
            SphereKind::Hunter => "hunter",
            SphereKind::Vengeance => "vengeance",
        }
    }
    pub fn parse(value: &str) -> Option<SphereKind> {
        match value {
            "defender" => Some(SphereKind::Defender),
            "hunter" => Some(SphereKind::Hunter),
            "vengeance" => Some(SphereKind::Vengeance),
            _ => None,
        }
    }
    pub fn think_name(self) -> Option<&'static str> {
        sphere_think(self.as_str())
    }
    pub fn model(self) -> String {
        sphere_model(self.as_str())
    }
    pub fn idle_sound(self) -> String {
        idle_sound(self.as_str())
    }
}

/// Live sphere state (think/pain/touch fields).
#[derive(Clone, Debug, PartialEq)]
pub struct SphereState {
    pub kind: SphereKind,
    pub frame: i32,
    pub enemy: Option<i32>,
    pub delay: f64,
    pub wait: f64,
    pub dopple: bool,
    pub spawnflags: i32,
    pub effects: i32,
    pub owner_present: bool,
    pub owner_health: f64,
    pub owner_is_camera: bool,
}

impl Default for SphereState {
    fn default() -> Self {
        SphereState {
            kind: SphereKind::Hunter,
            frame: 0,
            enemy: None,
            delay: 0.0,
            wait: 0.0,
            dopple: false,
            spawnflags: 0,
            effects: 0,
            owner_present: false,
            owner_health: 0.0,
            owner_is_camera: false,
        }
    }
}

/// Host seam for sphere thinks (`Q2GameServices` subset).
pub trait SphereHost {
    fn now(&self) -> f64;
    fn intermission(&self) -> bool;
    fn frame_seconds(&self) -> f64;
    fn sight(&self, target_present: bool) -> bool {
        target_present
    }
}

/// Expire helper: `now >= wait` immediately expires.
pub fn sphere_expired(now: f64, wait: f64) -> bool {
    now >= wait
}

/// Touch outcome (`touch` in `spheres.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SphereTouchAction {
    /// Doppler self-touch or non-dopple owner/bodyque touch.
    Ignore,
    /// Sky (surface flag 4): remove without damage.
    Remove,
    /// Direct damage (10000, knock 1, flags 64) + expire.
    DirectDamage,
    /// Radius damage (512, knock 256) + expire.
    RadiusDamage,
}

/// Sphere touch dispatch. `dopple_touched` means the touch is alien
/// transfer handled by the host (owner swap) before damage; here it is
/// the dopple-flag gate only.
pub fn sphere_touch_action(
    dopple_flag_bit: bool,
    is_team_master: bool,
    is_owner: bool,
    is_bodyque: bool,
    is_sky: bool,
    can_take_damage: bool,
) -> SphereTouchAction {
    if dopple_flag_bit && is_team_master {
        return SphereTouchAction::Ignore;
    }
    if !dopple_flag_bit && (is_owner || is_bodyque) {
        return SphereTouchAction::Ignore;
    }
    if is_sky {
        return SphereTouchAction::Remove;
    }
    if can_take_damage {
        SphereTouchAction::DirectDamage
    } else {
        SphereTouchAction::RadiusDamage
    }
}

/// `expire` / `die` outcome: owner camera cleared + explode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SphereExpire {
    /// Owner is in camera mode: clear velocity, then explode.
    CameraThenExplode,
    /// Plain explode.
    Explode,
}

/// Expire dispatch by the owner camera flag.
pub fn sphere_expire_action(owner_is_camera: bool) -> SphereExpire {
    if owner_is_camera {
        SphereExpire::CameraThenExplode
    } else {
        SphereExpire::Explode
    }
}

/// `sphere_if_idle_die`: expire only while idle (no enemy).
pub fn idle_die_should_expire(enemy_present: bool) -> bool {
    !enemy_present
}

/// Fly outcome (`fly` in `spheres.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SphereFlyAction {
    /// `now >= wait`: expire.
    Expire,
    /// Owner gone: remove.
    Remove,
    /// Integer-second sight loss: teleport to the fly destination.
    Teleport,
    /// Cruise: velocity toward the destination.
    Velocity,
}

/// Fly dispatch: destination is owner max z + 4 ([`fly_height`]).
/// `integer_second` is `now == trunc(now)`; the teleport leg needs
/// sight loss on that tick.
pub fn fly_action(
    now: f64,
    wait: f64,
    owner_present: bool,
    integer_second: bool,
    sight_clear: bool,
) -> SphereFlyAction {
    if sphere_expired(now, wait) {
        return SphereFlyAction::Expire;
    }
    if !owner_present {
        return SphereFlyAction::Remove;
    }
    if integer_second && !sight_clear {
        return SphereFlyAction::Teleport;
    }
    SphereFlyAction::Velocity
}

/// Fly destination: owner origin with z = [`fly_height`].
pub fn fly_destination(owner_origin: [f64; 3], owner_max_z: f64) -> [f64; 3] {
    [owner_origin[0], owner_origin[1], fly_height(owner_max_z)]
}

/// Chase leg (`chase` direct vs lurk). Sound + speed are host-applied.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SphereChaseLeg {
    /// Enemy visible (or direct): aim at the destination at 500.
    Direct { speed: f64 },
    /// No stored `pos1`: aim at the body at 0 (lurk).
    Lurk,
    /// Stored `pos1` within 1 (`caught`): re-aim at the body at 0.
    Caught,
    /// Stored `pos1` cruise: `chase_speed(distance, frame)`.
    Cruise { speed: f64 },
}

/// Chase leg dispatch. `direct` is vengeance (always direct); `sight`
/// is the `sight(game, entity, enemy)` gate for hunter.
pub fn chase_leg(
    direct: bool,
    sight: bool,
    pos1_nonzero: bool,
    distance: f64,
    frame_seconds: f64,
) -> SphereChaseLeg {
    if direct || sight {
        return SphereChaseLeg::Direct { speed: CHASE_SPEED };
    }
    if !pos1_nonzero {
        return SphereChaseLeg::Lurk;
    }
    if distance <= CATCH_DISTANCE {
        return SphereChaseLeg::Caught;
    }
    SphereChaseLeg::Cruise {
        speed: chase_speed(distance, frame_seconds),
    }
}

/// Chase should expire: timeout, no enemy, dead enemy, or no body.
pub fn chase_should_expire(
    now: f64,
    wait: f64,
    enemy_present: bool,
    body_present: bool,
    enemy_health: f64,
) -> bool {
    sphere_expired(now, wait) || !enemy_present || !body_present || enemy_health < 1.0
}

/// Defender think outcome.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DefenderThinkAction {
    /// Intermission or dead owner: expire.
    Expire,
    /// No owner: remove.
    Remove,
    /// Enemy sight fire: blaster2 (10 dmg, 1000 speed) at +2 z.
    FireBlaster2,
    /// Enemy invalid: clear enemy, then fly.
    ClearEnemyFly,
    /// Fly only.
    Fly,
}

/// Defender think dispatch (frame cycle + enemy fire gate). Mutates
/// `state.frame`; the host runs `fly` then reschedules 0.1 when live.
pub fn defender_think_step(
    state: &mut SphereState,
    owner_present: bool,
    owner_health: f64,
    enemy_present: bool,
    enemy_health: f64,
    enemy_body_present: bool,
    enemy_is_owner: bool,
    sight: bool,
    now: f64,
) -> DefenderThinkAction {
    if !owner_present {
        return DefenderThinkAction::Remove;
    }
    if owner_health <= 0.0 {
        return DefenderThinkAction::Expire;
    }
    state.frame = defender_frame(state.frame);
    if !enemy_present {
        return DefenderThinkAction::Fly;
    }
    if enemy_health <= 0.0 || !enemy_body_present {
        state.enemy = None;
        return DefenderThinkAction::ClearEnemyFly;
    }
    if !enemy_is_owner && defender_fires(true, state.delay, now, sight) {
        DefenderThinkAction::FireBlaster2
    } else {
        DefenderThinkAction::Fly
    }
}

/// Next defender fire delay: `now + 0.4`.
pub fn defender_next_delay(now: f64) -> f64 {
    now + DEFENDER_FIRE_DELAY
}

/// Hunter think yaw next: current plus the clamped delta.
pub fn hunter_yaw_next(current: f64, ideal: f64) -> f64 {
    (current + hunter_yaw_delta(current, ideal) + 360.0) % 360.0
}

/// Hunter/vengeance think mode: fly while idle, chase once armed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SphereThinkMode {
    Fly,
    Chase { direct: bool },
}

/// Think mode dispatch: defender never reaches here (it has its own
/// step); hunter chases indirect, vengeance chases direct.
pub fn sphere_think_mode(state: &SphereState) -> SphereThinkMode {
    if state.enemy.is_none() {
        SphereThinkMode::Fly
    } else {
        match state.kind {
            SphereKind::Hunter => SphereThinkMode::Chase { direct: false },
            SphereKind::Vengeance => SphereThinkMode::Chase { direct: true },
            SphereKind::Defender => SphereThinkMode::Fly,
        }
    }
}

/// Defender pain: track any attacker except the owner.
pub fn defender_pain(attacker: i32, owner: i32) -> Option<i32> {
    if attacker != owner {
        Some(attacker)
    } else {
        None
    }
}

/// Vengeance pain arm (owner-health gate 25). Mirrors
/// `vengeance_pain`: arm unless the owner is healthy (>=25) in a
/// non-dopple sphere or the attacker is the owner.
pub fn vengeance_pain_arms(dopple: bool, owner_health: f64, attacker_is_owner: bool) -> bool {
    dopple || (owner_health < 25.0 && !attacker_is_owner)
}

/// Hunter camera capture (dopple owner only, player, camera hook,
/// not DM flag 1024, target beyond 192).
pub fn hunter_camera_capture(
    dopple: bool,
    owner_present: bool,
    owner_is_player: bool,
    camera_hook: bool,
    deathmatch_flag1024: bool,
    target_distance: f64,
) -> bool {
    dopple
        && owner_present
        && owner_is_player
        && camera_hook
        && !deathmatch_flag1024
        && target_distance >= CAMERA_RANGE
}

/// Pain wait after arming: `now + 15` (dopple); non-dopple takes
/// `max(wait, now + 15)` in TS — the kernel returns the dopple leg and
/// the host maxes it.
pub fn pain_wait(now: f64) -> f64 {
    now + PAIN_LIFETIME
}

/// `launch` spawn spec (host performs `game.create` / schedule).
#[derive(Clone, Debug, PartialEq)]
pub struct SphereLaunch {
    pub kind: SphereKind,
    pub spawnflags: i32,
    pub model: String,
    pub idle_loop: String,
    pub wait_offset: f64,
    pub think_name: Option<&'static str>,
    pub effects: i32,
}

/// Launch spec for a kind + edition.
pub fn sphere_launch(kind: SphereKind, dopple: bool, rerelease: bool) -> SphereLaunch {
    SphereLaunch {
        kind,
        spawnflags: sphere_spawnflags(kind.as_str(), dopple, rerelease),
        model: sphere_model(kind.as_str()),
        idle_loop: idle_sound(kind.as_str()),
        wait_offset: LAUNCH_LIFETIME,
        think_name: sphere_think(kind.as_str()),
        effects: if kind == SphereKind::Vengeance {
            VENGEANCE_ANGULAR[0] as i32
        } else {
            0
        },
    }
}

#[cfg(test)]
mod q2_spheres_tests {
    use super::*;

    #[test]
    fn flags_and_models() {
        assert_eq!(dopple_flag(true), 0x10000);
        assert_eq!(dopple_flag(false), 0x100);
        assert_eq!(sphere_spawnflags("defender", false, false), 1);
        assert_eq!(sphere_spawnflags("hunter", false, false), 2);
        assert_eq!(sphere_spawnflags("vengeance", false, false), 4);
        assert_eq!(sphere_spawnflags("hunter", true, true), 2 | 0x10000);
        assert_eq!(sphere_model("vengeance"), "models/items/vengnce/tris.md2");
        assert_eq!(sphere_model("hunter"), "models/items/hunter/tris.md2");
        assert_eq!(idle_sound("defender"), "spheres/d_idle.wav");
        assert_eq!(idle_sound("vengeance"), "spheres/v_idle.wav");
        assert_eq!(SPHERE_RENDER_FLAGS, 0x8008);
    }

    #[test]
    fn motion() {
        assert_eq!(chase_speed(600.0, 0.1), 500.0);
        assert_eq!(chase_speed(10.0, 0.1), 100.0);
        assert_eq!(chase_speed(100.0, 0.1), 100.0);
        assert!(caught(1.0));
        assert!(!caught(2.0));
        assert_eq!(defender_frame(19), 0);
        assert_eq!(defender_frame(0), 1);
        assert!(defender_fires(true, 5.0, 6.0, true));
        assert!(!defender_fires(true, 7.0, 6.0, true));
        assert!(!defender_fires(false, 5.0, 6.0, true));
        assert_eq!(fly_height(100.0), 104.0);
        assert_eq!(hunter_yaw_delta(350.0, 10.0), 20.0);
        assert_eq!(hunter_yaw_delta(0.0, 100.0), 40.0);
        assert_eq!(TOUCH_DAMAGE, 10000);
        assert_eq!(HUNTER_EFFECT, 0x4000008);
        assert_eq!(PAIN_LIFETIME, 15.0);
    }
}
