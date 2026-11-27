// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 sphere kernels. Pure core of
//! `src/content/q2/missionpacks/spheres.ts`: dopple flags, lifetime,
//! chase speeds, and launch parameters.

use crate::q2_callbacks::CallbackFamily;
use crate::q2_live_callbacks::Q2LiveCallbacks;
use crate::q2_missionpack_projectiles::projectile_mask;
use crate::q2_missionpacks::missionpack_damage;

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

/// Sphere pain activation (hunter): arm the chase unless the owner is
/// alive and either is the attacker or is not the owner in a live sphere.
/// TS `hunterPain` early-returns while
/// `!dopple && ((owner alive) || attacker is owner)`.
pub fn pain_arms(dopple: bool, owner_health: f64, attacker_is_owner: bool) -> bool {
    dopple || (owner_health <= 0.0 && !attacker_is_owner)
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

/// Fly dispatch: destination is owner origin z + max z + 4
/// ([`fly_destination`]).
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

/// Fly destination: owner origin with z = origin.z + bounds max z + 4
/// (TS `fly` `{ ...owner.origin, z: origin.z + bounds.max.z + 4 }`).
pub fn fly_destination(owner_origin: [f64; 3], owner_max_z: f64) -> [f64; 3] {
    [
        owner_origin[0],
        owner_origin[1],
        owner_origin[2] + fly_height(owner_max_z),
    ]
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

/// Hunter camera capture (non-dopple owner only, player, camera hook,
/// not DM flag 1024, target beyond 192). TS `hunterPain` early-returns
/// while `dopple || owner null || !isPlayer || !hook || DM1024`.
pub fn hunter_camera_capture(
    dopple: bool,
    owner_present: bool,
    owner_is_player: bool,
    camera_hook: bool,
    deathmatch_flag1024: bool,
    target_distance: f64,
) -> bool {
    !dopple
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

// ---------------------------------------------------------------------------
// Live layer (`Q2MissionPackSpheres` registration + launch / think / touch /
// pain / die / fire orchestration), following the sibling live pattern
// (`q2_doppleganger` / `q2_missionpack_entities_live`): named callbacks
// over `Q2LiveCallbacks`, a host seam with honest defaults, and pure
// kernels above sequenced in TS order. `SphereState` mirrors the TS
// entity fields the kernels mutate (frame/enemy/delay/wait/effects);
// the host owns bodies, motion, trace, combat and scheduling.
// ---------------------------------------------------------------------------

/// Chase loop sounds (`chase` lurk/active legs).
pub const CHASE_ACTIVE_SOUND: &str = "spheres/h_active.wav";
/// Chase lurk sound (`chase` no-`pos1`/caught legs).
pub const CHASE_LURK_SOUND: &str = "spheres/h_lurk.wav";
/// Hunter camera kill sound (`hunterPain` capture).
pub const HUNTER_CAMERA_KILL_SOUND: &str = "misc/udeath.wav";
/// Hunter camera gibs (`hunterPain` capture, 50 speed).
pub const HUNTER_CAMERA_MEAT: &str = "models/objects/gibs/sm_meat/tris.md2";
/// Hunter camera skull gib.
pub const HUNTER_CAMERA_SKULL: &str = "models/objects/gibs/skull/tris.md2";
/// Hunter camera gib speed.
pub const HUNTER_CAMERA_GIB_SPEED: f64 = 50.0;
/// Hunter camera owner view height.
pub const HUNTER_CAMERA_VIEW: f64 = 8.0;
/// Hunter camera owner bounds half-extent (5).
pub const HUNTER_CAMERA_BOUND: f64 = 5.0;
/// Defender fire effects arg (`fireBlaster2(..., 8)`).
pub const DEFENDER_FIRE_EFFECTS: i32 = 8;
/// Sphere fly cruise scale (`scale(dest - pos, 5)`).
pub const FLY_CRUISE: f64 = 5.0;
/// Sphere sky surface flag (`(surfaceFlags & 4) != 0`).
pub const SKY_FLAG: i32 = 4;
/// Deathmatch flag 1024 (`(deathmatchFlags & 1024) != 0`).
pub const DM_FLAG_1024: i32 = 1024;
/// Sphere touch `bodyque` classname (`touch` ignore leg).
pub const BODYQUE_CLASSNAME: &str = "bodyque";

/// Register this class's callbacks (TS `callbacks` getter: think expire +
/// three kind thinks; three pains; two dies; two touches). Idempotent.
pub fn register_spheres_live(registry: &mut Q2LiveCallbacks) -> Result<(), String> {
    for name in SPHERE_THINK_NAMES {
        registry.register_family(CallbackFamily::Think, &[(*name, *name)])?;
    }
    for name in SPHERE_PAIN_NAMES {
        registry.register_family(CallbackFamily::Pain, &[(*name, *name)])?;
    }
    for name in SPHERE_DIE_NAMES {
        registry.register_family(CallbackFamily::Die, &[(*name, *name)])?;
    }
    for name in SPHERE_TOUCH_NAMES {
        registry.register_family(CallbackFamily::Touch, &[(*name, *name)])?;
    }
    Ok(())
}

/// Live group for a sphere kind (TS `launch` kind + think/touch wiring).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SphereLiveGroup {
    Defender,
    Hunter,
    Vengeance,
}

/// Kind from spawnflags: base bits 1/2/4 (dopple bits never overlap).
pub fn sphere_group_of_spawnflags(spawnflags: i32) -> Option<SphereLiveGroup> {
    if spawnflags & 1 != 0 {
        Some(SphereLiveGroup::Defender)
    } else if spawnflags & 2 != 0 {
        Some(SphereLiveGroup::Hunter)
    } else if spawnflags & 4 != 0 {
        Some(SphereLiveGroup::Vengeance)
    } else {
        None
    }
}

/// Route a classname + spawnflags to its live role; non-sphere names miss.
pub fn live_group(classname: &str, spawnflags: i32) -> Option<SphereLiveGroup> {
    if classname == SPHERE_CLASSNAME {
        sphere_group_of_spawnflags(spawnflags)
    } else {
        None
    }
}

/// Whether the sphere live layer claims the classname at all.
pub fn live_claims(classname: &str) -> bool {
    classname == SPHERE_CLASSNAME
}

/// Live callback role for the host loop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SphereCallbackKind {
    ThinkExpire,
    ThinkDefender,
    ThinkHunter,
    ThinkVengeance,
    PainDefender,
    PainHunter,
    PainVengeance,
    DieExplode,
    DieIdle,
    TouchHunter,
    TouchVengeance,
}

/// Callback role for a name, or `None` when this class does not own it.
pub fn live_callback_kind(name: &str) -> Option<SphereCallbackKind> {
    if name == SPHERE_THINK_NAMES[0] {
        Some(SphereCallbackKind::ThinkExpire)
    } else if name == SPHERE_THINK_NAMES[1] {
        Some(SphereCallbackKind::ThinkDefender)
    } else if name == SPHERE_THINK_NAMES[2] {
        Some(SphereCallbackKind::ThinkHunter)
    } else if name == SPHERE_THINK_NAMES[3] {
        Some(SphereCallbackKind::ThinkVengeance)
    } else if name == SPHERE_PAIN_NAMES[0] {
        Some(SphereCallbackKind::PainDefender)
    } else if name == SPHERE_PAIN_NAMES[1] {
        Some(SphereCallbackKind::PainHunter)
    } else if name == SPHERE_PAIN_NAMES[2] {
        Some(SphereCallbackKind::PainVengeance)
    } else if name == SPHERE_DIE_NAMES[0] {
        Some(SphereCallbackKind::DieExplode)
    } else if name == SPHERE_DIE_NAMES[1] {
        Some(SphereCallbackKind::DieIdle)
    } else if name == SPHERE_TOUCH_NAMES[0] {
        Some(SphereCallbackKind::TouchHunter)
    } else if name == SPHERE_TOUCH_NAMES[1] {
        Some(SphereCallbackKind::TouchVengeance)
    } else {
        None
    }
}

/// Touch means of death by kind + dopple (`vengeanceTouch`/`hunterTouch`).
/// `missionpack_damage` names: vengeanceSphere 48, hunterSphere 49,
/// doppleVengeance 54, doppleHunter 55. Defender has no touch in TS
/// (launch assigns none); the fallback keeps the dispatch total.
pub fn sphere_touch_means(kind: SphereKind, dopple: bool) -> i32 {
    match (kind, dopple) {
        (SphereKind::Vengeance, true) => missionpack_damage("doppleVengeance").unwrap_or(54),
        (SphereKind::Vengeance, false) => missionpack_damage("vengeanceSphere").unwrap_or(48),
        (SphereKind::Hunter, true) => missionpack_damage("doppleHunter").unwrap_or(55),
        (SphereKind::Hunter, false) => missionpack_damage("hunterSphere").unwrap_or(49),
        (SphereKind::Defender, _) => missionpack_damage("defenderSphere").unwrap_or(50),
    }
}

/// Owned-sphere predicate (`ownedSphere` filter leg): classname `sphere`,
/// owner is the actor, and the dopple bit is clear.
pub fn is_owned_sphere(
    classname: &str,
    owner: Option<i32>,
    spawnflags: i32,
    actor: i32,
    rerelease: bool,
) -> bool {
    classname == SPHERE_CLASSNAME
        && owner == Some(actor)
        && (spawnflags & dopple_flag(rerelease)) == 0
}

/// Owned-sphere search over an entity snapshot in `game.entities` order:
/// `(id, classname, owner, spawnflags)` rows, first match wins. The host
/// scans its entity table the same way (`owned_sphere` seam).
pub fn owned_sphere_select(
    entities: &[(i32, &str, Option<i32>, i32)],
    actor: i32,
    rerelease: bool,
) -> Option<i32> {
    entities
        .iter()
        .find(|(_, classname, owner, spawnflags)| {
            is_owned_sphere(classname, *owner, *spawnflags, actor, rerelease)
        })
        .map(|(id, _, _, _)| *id)
}

fn sph_add(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn sph_sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn sph_scale(v: [f64; 3], s: f64) -> [f64; 3] {
    [v[0] * s, v[1] * s, v[2] * s]
}
fn sph_length(v: [f64; 3]) -> f64 {
    v[0].hypot(v[1]).hypot(v[2])
}
fn sph_normalize(v: [f64; 3]) -> [f64; 3] {
    let len = sph_length(v);
    if len == 0.0 {
        [0.0, 0.0, 0.0]
    } else {
        sph_scale(v, 1.0 / len)
    }
}

/// `vectorToAnglesRule(direction, "native")` (full double, wrapped pitch).
fn sph_vector_to_angles(value: [f64; 3]) -> [f64; 3] {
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

/// Live seam for the sphere orchestration (`Q2GameServices` subset).
/// Mirrors `Q2GameServices` (`create` / `entity` / `body` / `move` /
/// `motion` / `solid` / `show` / `schedule` / `remove` / `explode` /
/// `damage` / `radiusDamage` / `sound` / `sight` / `bodies` / `combat` /
/// `actors` / `worldActor`) plus `Q2MissionPackProjectiles`
/// (`fireBlaster2` / `publishProjectile`) and the `Q2SphereHooks`
/// (`hunterCamera` / `playerEffect`). All methods default to honest
/// no-ops / fail-closed reads so in-crate hosts compile; a real host
/// overrides what it executes. Trace, combat damage, sound emit, gib
/// throw, projectile publish and the sphere-camera effect stay
/// host-bound; the `*_live` steps below never invent them.
pub trait SphereLiveHost: SphereHost {
    /// Edition flag (`game.options.edition === "rerelease"`).
    fn rerelease(&self) -> bool {
        false
    }
    /// Deathmatch flags (`game.options.deathmatchFlags`).
    fn deathmatch_flags(&self) -> i32 {
        0
    }
    /// `hooks.hunterCamera` gate.
    fn hunter_camera(&self) -> bool {
        false
    }
    /// World actor id (`game.host.worldActor()`).
    fn world_actor(&self) -> i32 {
        0
    }
    /// Whether the actor is a player (`game.host.isPlayer`).
    fn is_player(&self, _actor: i32) -> bool {
        false
    }
    /// Whether the actor still resolves (`game.host.actors.isLive`).
    fn is_live(&self, _actor: i32) -> bool {
        true
    }
    /// Whether the actor resolves (`game.entity(id)` presence).
    fn has_entity(&self, _actor: i32) -> bool {
        true
    }
    /// Combat health (`game.host.combat.read(id)?.health`).
    fn health(&self, _actor: i32) -> f64 {
        0.0
    }
    /// Whether the actor can take direct damage (`combat.canTakeDamage`).
    fn can_take_damage(&self, _actor: i32) -> bool {
        false
    }
    /// Body origin (`game.body(actor).origin`).
    fn body_origin(&self, _actor: i32) -> [f64; 3] {
        [0.0, 0.0, 0.0]
    }
    /// Body angles (`game.body(actor).angles`).
    fn body_angles(&self, _actor: i32) -> [f64; 3] {
        [0.0, 0.0, 0.0]
    }
    /// Body velocity (`game.body(actor).velocity`).
    fn body_velocity(&self, _actor: i32) -> [f64; 3] {
        [0.0, 0.0, 0.0]
    }
    /// Body bounds (`game.body(actor).bounds`).
    fn body_bounds(&self, _actor: i32) -> ([f64; 3], [f64; 3]) {
        ([0.0, 0.0, 0.0], [0.0, 0.0, 0.0])
    }
    /// Body read (`game.host.bodies.read(actor)`): `None` when unreadable.
    fn read_body_origin(&self, _actor: i32) -> Option<[f64; 3]> {
        None
    }
    /// Entity `viewHeight` (`entity.viewHeight`).
    fn entity_view_height(&self, _actor: i32) -> Option<f64> {
        None
    }
    /// Entity flags (`entity.flags`).
    fn entity_flags(&self, _actor: i32) -> i32 {
        0
    }
    /// Entity `owner` link (`entity.owner`).
    fn owner_of(&self, _actor: i32) -> Option<i32> {
        None
    }
    /// Entity `teamMaster` link (`entity.teamMaster`).
    fn team_master_of(&self, _actor: i32) -> Option<i32> {
        None
    }
    /// Entity classname (`entity.classname`).
    fn classname_of(&self, _actor: i32) -> Option<String> {
        None
    }
    /// Entity spawnflags (`entity.spawnflags`).
    fn spawnflags_of(&self, _actor: i32) -> i32 {
        0
    }
    /// Entity loop sound (`entity.sound`).
    fn entity_sound(&self, _actor: i32) -> String {
        String::new()
    }
    /// Stored chase destination (`entity.pos1`).
    fn pos1_of(&self, _actor: i32) -> [f64; 3] {
        [0.0, 0.0, 0.0]
    }
    /// Entity motion kind (`entity.motion`).
    fn motion_of(&self, _actor: i32) -> String {
        "fly-missile".to_string()
    }
    /// Sight trace (`sight(game, from, target)`, mask 25).
    fn sight_entity(&self, _from: i32, _to: Option<i32>) -> bool {
        false
    }
    /// Owned sphere (`ownedSphere(actor)` scan).
    fn owned_sphere(&self, _actor: i32) -> Option<i32> {
        None
    }
    /// Entity creation (`game.create(classname)`).
    fn create(&mut self, _classname: &str) -> Option<i32> {
        None
    }
    /// Entity removal (`game.remove(actor)`).
    fn remove(&mut self, _actor: i32) {}
    /// `game.move` patch: `None` leaves the channel untouched.
    fn move_entity(
        &mut self,
        _actor: i32,
        _origin: Option<[f64; 3]>,
        _angles: Option<[f64; 3]>,
        _velocity: Option<[f64; 3]>,
        _bounds: Option<([f64; 3], [f64; 3])>,
    ) {
    }
    /// `game.schedule(actor, delay, think)`.
    fn schedule(&mut self, _actor: i32, _delay: f64, _think: &str) {}
    /// `game.show(actor)`.
    fn show(&mut self, _actor: i32) {}
    /// `game.motion(actor, kind)`.
    fn set_motion(&mut self, _actor: i32, _kind: &str) {}
    /// `game.solid(actor, solid)`.
    fn set_solid(&mut self, _actor: i32, _solid: &str) {}
    /// `owner` write.
    fn set_owner(&mut self, _actor: i32, _owner: Option<i32>) {}
    /// `teamMaster` write.
    fn set_team_master(&mut self, _actor: i32, _master: Option<i32>) {}
    /// `enemy` write (pain/think sync).
    fn set_enemy(&mut self, _actor: i32, _enemy: Option<i32>) {}
    /// `spawnflags` write.
    fn set_spawnflags(&mut self, _actor: i32, _flags: i32) {}
    /// `clipMask` write.
    fn set_clip_mask(&mut self, _actor: i32, _mask: i32) {}
    /// `renderFlags` write.
    fn set_render_flags(&mut self, _actor: i32, _flags: i32) {}
    /// `model` write.
    fn set_model(&mut self, _actor: i32, _model: &str) {}
    /// `model2` write.
    fn set_model2(&mut self, _actor: i32, _model: &str) {}
    /// `angularVelocity` write.
    fn set_angular_velocity(&mut self, _actor: i32, _vel: [f64; 3]) {}
    /// `sound` write (loop leg).
    fn set_sound(&mut self, _actor: i32, _sound: &str) {}
    /// `touch` callback write (pain arming).
    fn set_touch(&mut self, _actor: i32, _touch: &str) {}
    /// `pain` callback write (launch).
    fn set_pain(&mut self, _actor: i32, _pain: &str) {}
    /// `die` callback write (launch).
    fn set_die(&mut self, _actor: i32, _die: &str) {}
    /// `viewHeight` write.
    fn set_view_height(&mut self, _actor: i32, _height: f64) {}
    /// `flags` write.
    fn set_flags(&mut self, _actor: i32, _flags: i32) {}
    /// `pos1` write (chase direct leg).
    fn set_pos1(&mut self, _actor: i32, _pos: [f64; 3]) {}
    /// `effects` write (pain arming sync).
    fn set_effects(&mut self, _actor: i32, _effects: i32) {}
    /// `explode(actor, game)` (`explosion1` effect + remove).
    fn explode(&mut self, _actor: i32) {}
    /// `game.damage`; `damage`/`flags` are TS `10000`/`64`, `knockback` `1`.
    fn damage(
        &mut self,
        _target: i32,
        _inflictor: i32,
        _attacker: i32,
        _damage: i32,
        _knockback: i32,
        _velocity: [f64; 3],
        _point: [f64; 3],
        _normal: [f64; 3],
        _means: i32,
        _flags: i32,
    ) {
    }
    /// `game.radiusDamage`; TS `sphere.radiusDamage(entity, owner, 512,
    /// owner, 256, means)`.
    fn radius_damage(
        &mut self,
        _entity: i32,
        _owner: i32,
        _damage: i32,
        _attacker: i32,
        _radius: i32,
        _means: i32,
    ) {
    }
    /// `projectiles.fireBlaster2(shooter, start, direction, damage,
    /// speed, effects)` (defender fire).
    fn fire_blaster2(
        &mut self,
        _shooter: i32,
        _start: [f64; 3],
        _direction: [f64; 3],
        _damage: f64,
        _speed: f64,
        _effects: i32,
    ) {
    }
    /// Loop sound emit (`game.host.emit` sound `loop: start|stop`).
    fn emit_loop(&mut self, _actor: i32, _path: &str, _loop: &str) {}
    /// One-shot sound (`game.sound(actor, path, ...)`).
    fn play_sound(&mut self, _actor: i32, _path: &str) {}
    /// `throwGib(owner, game, model, speed)`.
    fn throw_gib(&mut self, _actor: i32, _model: &str, _speed: f64) {}
    /// `publishProjectile(entity, game)` (solid/motion/show).
    fn publish_projectile(&mut self, _actor: i32) {}
    /// `hooks.playerEffect` sphere camera (`sphere: null` on expire).
    fn player_effect_sphere_camera(
        &mut self,
        _actor: i32,
        _sphere: Option<i32>,
        _origin: [f64; 3],
        _angles: [f64; 3],
    ) {
    }
}

/// Defender `fireBlaster2` args (`defenderThink` sight fire).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DefenderFirePlan {
    pub start: [f64; 3],
    pub direction: [f64; 3],
    pub damage: f64,
    pub speed: f64,
    pub effects: i32,
}

/// Defender fire plan: `start = sphere origin + 2z`, direction
/// `normalize(target - sphere origin)`, damage 10, speed 1000, effects 8.
pub fn defender_fire_plan(origin: [f64; 3], target: [f64; 3]) -> DefenderFirePlan {
    DefenderFirePlan {
        start: [origin[0], origin[1], origin[2] + DEFENDER_FIRE_Z],
        direction: sph_normalize(sph_sub(target, origin)),
        damage: DEFENDER_FIRE_DAMAGE,
        speed: DEFENDER_FIRE_SPEED,
        effects: DEFENDER_FIRE_EFFECTS,
    }
}

/// `loop(entity, game, sound)`: stop the old loop when it differs, then
/// start the new one. No-op when the loop is already `sound`.
pub fn loop_live(host: &mut dyn SphereLiveHost, entity: i32, sound: &str) {
    let current = host.entity_sound(entity);
    if current == sound {
        return;
    }
    if !current.is_empty() {
        host.emit_loop(entity, &current, "stop");
    }
    host.set_sound(entity, sound);
    host.emit_loop(entity, sound, "start");
}

/// `expire` (`sphere_think_explode` / `sphere_explode`): clear a camera
/// owner (zero velocity + stationary + sphere-camera effect), then explode.
pub fn expire_live(host: &mut dyn SphereLiveHost, entity: i32) {
    let owner = host.owner_of(entity);
    let owner_is_camera = match owner {
        Some(owner) if host.has_entity(owner) => (host.entity_flags(owner) & CAMERA_FLAG) != 0,
        _ => false,
    };
    match sphere_expire_action(owner_is_camera) {
        SphereExpire::CameraThenExplode => {
            let owner = owner.unwrap_or(entity);
            host.move_entity(owner, None, None, Some([0.0, 0.0, 0.0]), None);
            host.set_motion(owner, "stationary");
            let origin = host.body_origin(owner);
            let angles = host.body_angles(owner);
            host.player_effect_sphere_camera(owner, None, origin, angles);
            host.explode(entity);
        }
        SphereExpire::Explode => host.explode(entity),
    }
}

/// `sphere_if_idle_die`: expire only while idle (no enemy).
pub fn idle_die_live(host: &mut dyn SphereLiveHost, state: &SphereState, entity: i32) {
    if idle_die_should_expire(state.enemy.is_some()) {
        expire_live(host, entity);
    }
}

/// `fly(entity, game)`: expire on timeout, remove without an owner body,
/// teleport on integer-second sight loss, else cruise toward the owner.
/// `state.wait` is the timeout; the host performs move/motion.
pub fn fly_live(host: &mut dyn SphereLiveHost, state: &SphereState, entity: i32) {
    let now = host.now();
    let owner = host.owner_of(entity);
    let owner_body = owner.and_then(|owner| host.read_body_origin(owner));
    let owner_present = owner.is_some() && owner_body.is_some();
    let integer_second = now == now.trunc();
    // TS short-circuits: sight is traced only on integer ticks with an owner.
    let sight_clear = if integer_second && owner_present {
        host.sight_entity(entity, owner)
    } else {
        true
    };
    match fly_action(now, state.wait, owner_present, integer_second, sight_clear) {
        SphereFlyAction::Expire => expire_live(host, entity),
        SphereFlyAction::Remove => host.remove(entity),
        SphereFlyAction::Teleport => {
            let owner = owner.unwrap_or(entity);
            let owner_origin = owner_body.unwrap_or([0.0, 0.0, 0.0]);
            let (_, max) = host.body_bounds(owner);
            let dest = fly_destination(owner_origin, max[2]);
            host.move_entity(entity, Some(dest), None, None, None);
        }
        SphereFlyAction::Velocity => {
            let owner = owner.unwrap_or(entity);
            let owner_origin = owner_body.unwrap_or([0.0, 0.0, 0.0]);
            let (_, max) = host.body_bounds(owner);
            let dest = fly_destination(owner_origin, max[2]);
            let pos = host.body_origin(entity);
            let vel = sph_scale(sph_sub(dest, pos), FLY_CRUISE);
            host.move_entity(entity, None, None, Some(vel), None);
            let motion = host.motion_of(entity);
            host.set_motion(entity, &motion);
        }
    }
}

/// `chase(entity, game, direct)`: hunter (`direct=false`) and vengeance
/// (`direct=true`) pursuit. Expire on timeout/dead/missing enemy, then
/// aim at the (player-lifted) destination at 500, lurk at 0, or cruise
/// at `chase_speed`. `state.enemy` is the target; `state.wait` the timeout.
pub fn chase_live(host: &mut dyn SphereLiveHost, state: &SphereState, entity: i32, direct: bool) {
    let now = host.now();
    let enemy = state.enemy;
    let body = enemy.and_then(|enemy| host.read_body_origin(enemy));
    let enemy_health = enemy.map(|enemy| host.health(enemy)).unwrap_or(0.0);
    if chase_should_expire(
        now,
        state.wait,
        enemy.is_some(),
        body.is_some(),
        enemy_health,
    ) {
        expire_live(host, entity);
        return;
    }
    let enemy = enemy.unwrap_or(entity);
    let body_origin = body.unwrap_or([0.0, 0.0, 0.0]);
    let destination = if host.is_player(enemy) {
        let lift = host.entity_view_height(enemy).unwrap_or(22.0);
        sph_add(body_origin, [0.0, 0.0, lift])
    } else {
        body_origin
    };
    // TS short-circuits the sight trace when `direct`.
    let sight = if direct {
        true
    } else {
        host.sight_entity(entity, Some(enemy))
    };
    let self_origin = host.body_origin(entity);
    let pos1 = host.pos1_of(entity);
    let pos1_nonzero = sph_length(pos1) != 0.0;
    let delta = sph_sub(pos1, self_origin);
    let distance = sph_length(delta);
    match chase_leg(direct, sight, pos1_nonzero, distance, host.frame_seconds()) {
        SphereChaseLeg::Direct { speed } => {
            if !direct {
                loop_live(host, entity, CHASE_ACTIVE_SOUND);
            }
            let direction = sph_normalize(sph_sub(destination, self_origin));
            let angles = sph_vector_to_angles(direction);
            let vel = sph_scale(direction, speed);
            host.set_pos1(entity, destination);
            host.move_entity(entity, None, Some(angles), Some(vel), None);
            let motion = host.motion_of(entity);
            host.set_motion(entity, &motion);
        }
        SphereChaseLeg::Lurk => {
            loop_live(host, entity, CHASE_LURK_SOUND);
            let direction = sph_normalize(sph_sub(body_origin, self_origin));
            let angles = sph_vector_to_angles(direction);
            host.move_entity(entity, None, Some(angles), Some([0.0, 0.0, 0.0]), None);
            let motion = host.motion_of(entity);
            host.set_motion(entity, &motion);
        }
        SphereChaseLeg::Caught => {
            loop_live(host, entity, CHASE_LURK_SOUND);
            let direction = sph_normalize(sph_sub(body_origin, self_origin));
            let angles = sph_vector_to_angles(direction);
            host.move_entity(entity, None, Some(angles), Some([0.0, 0.0, 0.0]), None);
            let motion = host.motion_of(entity);
            host.set_motion(entity, &motion);
        }
        SphereChaseLeg::Cruise { speed } => {
            let direction = sph_normalize(delta);
            if !direct {
                loop_live(host, entity, CHASE_ACTIVE_SOUND);
            }
            let angles = sph_vector_to_angles(direction);
            let vel = sph_scale(direction, speed);
            host.move_entity(entity, None, Some(angles), Some(vel), None);
            let motion = host.motion_of(entity);
            host.set_motion(entity, &motion);
        }
    }
}

/// `touch(entity, game, contact, means)`: dopple owner transfer, owner/
/// `bodyque` ignore, sky remove, direct vs radius damage, then expire.
/// `plane_normal` is `contact.plane?.normal ?? zero`; `means` comes from
/// [`sphere_touch_means`]. The host performs damage/remove/expire.
pub fn touch_live(
    host: &mut dyn SphereLiveHost,
    state: &SphereState,
    entity: i32,
    other: i32,
    surface_flags: i32,
    plane_normal: [f64; 3],
    means: i32,
) {
    let dopple = state.dopple;
    // Doppler transfer happens before the kernel dispatch (owner swap);
    // the kernel only models the ignore/remove/damage outcome.
    if dopple {
        let master = host.team_master_of(entity);
        if Some(other) == master {
            return;
        }
        host.set_owner(entity, master);
        host.set_team_master(entity, None);
    } else {
        let owner = host.owner_of(entity);
        if Some(other) == owner {
            return;
        }
        if host.classname_of(other).as_deref() == Some(BODYQUE_CLASSNAME) {
            return;
        }
    }
    let is_sky = (surface_flags & SKY_FLAG) != 0;
    let can_take = host.can_take_damage(other);
    // Re-derive the kernel gate after a dopple transfer lowered the owner.
    let owner = host.owner_of(entity);
    let is_owner = Some(other) == owner;
    let is_bodyque = host.classname_of(other).as_deref() == Some(BODYQUE_CLASSNAME);
    let is_team_master = match host.team_master_of(entity) {
        Some(master) => other == master,
        None => false,
    };
    match sphere_touch_action(
        dopple,
        is_team_master,
        is_owner,
        is_bodyque,
        is_sky,
        can_take,
    ) {
        SphereTouchAction::Ignore => {}
        SphereTouchAction::Remove => host.remove(entity),
        SphereTouchAction::DirectDamage => {
            let attacker = owner.unwrap_or(entity);
            let vel = host.body_velocity(entity);
            let point = host.body_origin(entity);
            host.damage(
                other,
                entity,
                attacker,
                TOUCH_DAMAGE,
                TOUCH_KNOCKBACK,
                vel,
                point,
                plane_normal,
                means,
                TOUCH_FLAGS,
            );
            expire_live(host, entity);
        }
        SphereTouchAction::RadiusDamage => {
            let attacker = owner.unwrap_or(entity);
            host.radius_damage(
                entity,
                attacker,
                TOUCH_RADIUS,
                attacker,
                TOUCH_RADIUS_KNOCKBACK,
                means,
            );
            expire_live(host, entity);
        }
    }
}

/// `vengeanceTouch`: shared touch with the vengeance means.
pub fn vengeance_touch_live(
    host: &mut dyn SphereLiveHost,
    state: &SphereState,
    entity: i32,
    other: i32,
    surface_flags: i32,
    plane_normal: [f64; 3],
) {
    let means = sphere_touch_means(SphereKind::Vengeance, state.dopple);
    touch_live(
        host,
        state,
        entity,
        other,
        surface_flags,
        plane_normal,
        means,
    );
}

/// `hunterTouch`: world ignore, owner camera clear, then shared touch
/// with the hunter means.
pub fn hunter_touch_live(
    host: &mut dyn SphereLiveHost,
    state: &SphereState,
    entity: i32,
    other: i32,
    surface_flags: i32,
    plane_normal: [f64; 3],
) {
    if other == host.world_actor() {
        return;
    }
    if let Some(owner) = host.owner_of(entity) {
        if host.has_entity(owner) && (host.entity_flags(owner) & CAMERA_FLAG) != 0 {
            host.move_entity(owner, None, None, Some([0.0, 0.0, 0.0]), None);
            host.set_motion(owner, "stationary");
        }
    }
    let means = sphere_touch_means(SphereKind::Hunter, state.dopple);
    touch_live(
        host,
        state,
        entity,
        other,
        surface_flags,
        plane_normal,
        means,
    );
}

/// `defenderPain`: track any attacker except the owner.
pub fn defender_pain_live(
    host: &mut dyn SphereLiveHost,
    state: &mut SphereState,
    entity: i32,
    attacker: Option<i32>,
) {
    let owner = host.owner_of(entity);
    if attacker == owner {
        return;
    }
    state.enemy = attacker;
    host.set_enemy(entity, attacker);
}

/// `vengeancePain`: arm the chase unless the owner is healthy or the
/// attacker is the owner (non-dopple). Arms wait/effects/touch/enemy/show.
pub fn vengeance_pain_live(
    host: &mut dyn SphereLiveHost,
    state: &mut SphereState,
    entity: i32,
    attacker: Option<i32>,
) {
    if state.enemy.is_some() || attacker.is_none() {
        return;
    }
    let attacker = attacker.unwrap_or(entity);
    let owner = host.owner_of(entity);
    let owner_health = owner.map(|owner| host.health(owner)).unwrap_or(0.0);
    let attacker_is_owner = owner == Some(attacker);
    if !vengeance_pain_arms(state.dopple, owner_health, attacker_is_owner) {
        return;
    }
    let now = host.now();
    state.wait = if state.dopple {
        pain_wait(now)
    } else {
        state.wait.max(pain_wait(now))
    };
    state.effects |= VENGEANCE_EFFECT;
    host.set_effects(entity, state.effects);
    host.set_touch(entity, SPHERE_TOUCH_NAMES[1]);
    state.enemy = Some(attacker);
    host.set_enemy(entity, Some(attacker));
    host.show(entity);
}

/// `hunterPain`: arm the chase, then the player camera capture (player
/// owner, camera hook, no DM 1024, target at 192+). The arm gate routes
/// through [`pain_arms`] and the capture gate through
/// [`hunter_camera_capture`] in TS order.
pub fn hunter_pain_live(
    host: &mut dyn SphereLiveHost,
    state: &mut SphereState,
    entity: i32,
    attacker: Option<i32>,
) {
    if state.enemy.is_some() || attacker.is_none() {
        return;
    }
    let attacker = attacker.unwrap_or(entity);
    let owner = host.owner_of(entity);
    let owner_health = owner.map(|owner| host.health(owner)).unwrap_or(0.0);
    let attacker_is_owner = owner == Some(attacker);
    if !pain_arms(state.dopple, owner_health, attacker_is_owner) {
        return;
    }
    let now = host.now();
    state.wait = if state.dopple {
        pain_wait(now)
    } else {
        state.wait.max(pain_wait(now))
    };
    state.effects |= HUNTER_EFFECT;
    host.set_effects(entity, state.effects);
    host.set_touch(entity, SPHERE_TOUCH_NAMES[0]);
    state.enemy = Some(attacker);
    host.set_enemy(entity, Some(attacker));
    host.show(entity);
    let owner_id = match owner {
        Some(owner) if host.has_entity(owner) => owner,
        _ => return,
    };
    let target = match host.read_body_origin(attacker) {
        Some(origin) => origin,
        None => return,
    };
    let sphere_origin = host.body_origin(entity);
    let distance = sph_length(sph_sub(target, sphere_origin));
    let dm1024 = (host.deathmatch_flags() & DM_FLAG_1024) != 0;
    if !hunter_camera_capture(
        state.dopple,
        owner.is_some(),
        host.is_player(owner_id),
        host.hunter_camera(),
        dm1024,
        distance,
    ) {
        return;
    }
    host.play_sound(owner_id, HUNTER_CAMERA_KILL_SOUND);
    for _ in 0..4 {
        host.throw_gib(owner_id, HUNTER_CAMERA_MEAT, HUNTER_CAMERA_GIB_SPEED);
    }
    host.throw_gib(owner_id, HUNTER_CAMERA_SKULL, HUNTER_CAMERA_GIB_SPEED);
    let owner_origin = host.body_origin(owner_id);
    let lift = host.entity_view_height(owner_id).unwrap_or(0.0);
    let origin = [owner_origin[0], owner_origin[1], owner_origin[2] + lift];
    host.move_entity(entity, Some(origin), None, None, None);
    host.set_model(owner_id, "");
    host.set_model2(owner_id, "");
    host.set_view_height(owner_id, HUNTER_CAMERA_VIEW);
    host.set_flags(owner_id, host.entity_flags(owner_id) | CAMERA_FLAG);
    let sphere_angles = host.body_angles(entity);
    host.move_entity(
        owner_id,
        Some(origin),
        Some(sphere_angles),
        None,
        Some((
            [
                -HUNTER_CAMERA_BOUND,
                -HUNTER_CAMERA_BOUND,
                -HUNTER_CAMERA_BOUND,
            ],
            [
                HUNTER_CAMERA_BOUND,
                HUNTER_CAMERA_BOUND,
                HUNTER_CAMERA_BOUND,
            ],
        )),
    );
    host.set_solid(owner_id, "none");
    host.set_motion(owner_id, "fly-missile");
    host.show(owner_id);
    host.set_solid(entity, "box");
    host.player_effect_sphere_camera(owner_id, Some(entity), origin, sphere_angles);
}

/// `sphere_explode` (`die` for defender): expire.
pub fn die_live(host: &mut dyn SphereLiveHost, entity: i32) {
    expire_live(host, entity);
}

/// Owner died (`ownerDied`): defender explodes, hunter/vengeance expire
/// only while idle. Resolves the owned sphere by actor (TS
/// `ownedSphere(actor)`), then runs its `die` leg. The death `attack`
/// provenance forward is host-bound (the `die` impls ignore it).
pub fn owner_died_live(host: &mut dyn SphereLiveHost, state: &SphereState, actor: i32) {
    let Some(entity) = host.owned_sphere(actor) else {
        return;
    };
    match state.kind {
        SphereKind::Defender => die_live(host, entity),
        SphereKind::Hunter | SphereKind::Vengeance => idle_die_live(host, state, entity),
    }
}

/// `defenderThink`: frame cycle, blaster2 fire at +2z when the enemy is
/// alive, visible, not the owner and due, then fly/show/schedule 0.1.
pub fn defender_think_live(host: &mut dyn SphereLiveHost, state: &mut SphereState, entity: i32) {
    let owner = host.owner_of(entity);
    let owner_id = match owner {
        Some(owner) if host.has_entity(owner) => owner,
        _ => {
            host.remove(entity);
            return;
        }
    };
    let owner_health = host.health(owner_id);
    if host.intermission() || owner_health <= 0.0 {
        expire_live(host, entity);
        return;
    }
    let enemy = state.enemy;
    let enemy_health = enemy.map(|enemy| host.health(enemy)).unwrap_or(0.0);
    let enemy_body_present = enemy
        .and_then(|enemy| host.read_body_origin(enemy))
        .is_some();
    let enemy_is_owner = enemy.is_some() && enemy == Some(owner_id);
    // TS traces only when the enemy is present and not the owner.
    let sight = match enemy {
        Some(enemy) if enemy != owner_id => host.sight_entity(entity, Some(enemy)),
        _ => false,
    };
    let action = defender_think_step(
        state,
        true,
        owner_health,
        enemy.is_some(),
        enemy_health,
        enemy_body_present,
        enemy_is_owner,
        sight,
        host.now(),
    );
    match action {
        DefenderThinkAction::Remove => host.remove(entity),
        DefenderThinkAction::Expire => expire_live(host, entity),
        DefenderThinkAction::FireBlaster2 => {
            let origin = host.body_origin(entity);
            let target = enemy
                .and_then(|enemy| host.read_body_origin(enemy))
                .unwrap_or(origin);
            let plan = defender_fire_plan(origin, target);
            host.fire_blaster2(
                owner_id,
                plan.start,
                plan.direction,
                plan.damage,
                plan.speed,
                plan.effects,
            );
            state.delay = defender_next_delay(host.now());
            fly_live(host, state, entity);
            if host.is_live(entity) {
                host.show(entity);
                host.schedule(entity, THINK_INTERVAL, SPHERE_THINK_NAMES[1]);
            }
        }
        DefenderThinkAction::ClearEnemyFly => {
            host.set_enemy(entity, None);
            fly_live(host, state, entity);
            if host.is_live(entity) {
                host.show(entity);
                host.schedule(entity, THINK_INTERVAL, SPHERE_THINK_NAMES[1]);
            }
        }
        DefenderThinkAction::Fly => {
            fly_live(host, state, entity);
            if host.is_live(entity) {
                host.show(entity);
                host.schedule(entity, THINK_INTERVAL, SPHERE_THINK_NAMES[1]);
            }
        }
    }
}

/// `hunterThink`: yaw steer toward owner/enemy, fly while idle else
/// chase indirect, camera follow, schedule 0.1 while live.
pub fn hunter_think_live(host: &mut dyn SphereLiveHost, state: &SphereState, entity: i32) {
    if host.intermission() {
        expire_live(host, entity);
        return;
    }
    let owner = host.owner_of(entity);
    let owner_present = owner.is_some_and(|owner| host.has_entity(owner));
    if !owner_present && !state.dopple {
        host.remove(entity);
        return;
    }
    let body = host.body_angles(entity);
    let enemy = state.enemy;
    let enemy_origin = enemy.and_then(|enemy| host.read_body_origin(enemy));
    let ideal_y = if owner_present {
        host.body_angles(owner.unwrap_or(entity))[1]
    } else if let Some(origin) = enemy_origin {
        let self_origin = host.body_origin(entity);
        sph_vector_to_angles(sph_sub(origin, self_origin))[1]
    } else {
        body[1]
    };
    let yaw = hunter_yaw_next(body[1], ideal_y);
    host.move_entity(entity, None, Some([body[0], yaw, body[2]]), None, None);
    match sphere_think_mode(state) {
        SphereThinkMode::Fly => fly_live(host, state, entity),
        SphereThinkMode::Chase { direct } => chase_live(host, state, entity, direct),
    }
    if owner_present {
        let owner_id = owner.unwrap_or(entity);
        if (host.entity_flags(owner_id) & CAMERA_FLAG) != 0 && host.is_live(entity) {
            let current = host.body_origin(entity);
            let owner_origin = host.body_origin(owner_id);
            host.set_view_height(owner_id, current[2] - owner_origin[2]);
            let angles = match enemy_origin {
                Some(origin) => [0.0, sph_vector_to_angles(sph_sub(origin, current))[1], 0.0],
                None => host.body_angles(entity),
            };
            let vel = host.body_velocity(entity);
            host.move_entity(
                owner_id,
                Some(current),
                None,
                Some(vel),
                Some(([0.0, 0.0, 0.0], [0.0, 0.0, 0.0])),
            );
            host.set_motion(owner_id, "fly-missile");
            host.player_effect_sphere_camera(owner_id, Some(entity), current, angles);
        }
    }
    if host.is_live(entity) {
        host.schedule(entity, THINK_INTERVAL, SPHERE_THINK_NAMES[2]);
    }
}

/// `vengeanceThink`: expire on intermission, remove when orphaned, fly
/// while idle else chase direct, schedule 0.1 while live.
pub fn vengeance_think_live(host: &mut dyn SphereLiveHost, state: &SphereState, entity: i32) {
    if host.intermission() {
        expire_live(host, entity);
        return;
    }
    let owner = host.owner_of(entity);
    let owner_present = owner.is_some_and(|owner| host.has_entity(owner));
    if !owner_present && !state.dopple {
        host.remove(entity);
        return;
    }
    match sphere_think_mode(state) {
        SphereThinkMode::Fly => fly_live(host, state, entity),
        SphereThinkMode::Chase { direct } => chase_live(host, state, entity, direct),
    }
    if host.is_live(entity) {
        host.schedule(entity, THINK_INTERVAL, SPHERE_THINK_NAMES[3]);
    }
}

/// `launch` spawn spec (host stamps `game.create` / `game.move`).
#[derive(Clone, Debug, PartialEq)]
pub struct SphereSpawnSpec {
    pub classname: &'static str,
    pub kind: SphereKind,
    pub spawnflags: i32,
    pub model: String,
    pub model2: String,
    pub pain_name: &'static str,
    pub die_name: &'static str,
    pub think_name: &'static str,
    pub clip_mask: i32,
    pub render_flags: i32,
    pub motion: &'static str,
    pub angular_velocity: Option<[f64; 3]>,
    pub wait_offset: f64,
    pub schedule_delay: f64,
    pub idle_loop: String,
}

/// Full `launch` spec for a kind + edition.
pub fn sphere_spawn_spec(kind: SphereKind, dopple: bool, rerelease: bool) -> SphereSpawnSpec {
    let (pain_name, die_name) = match kind {
        SphereKind::Defender => (SPHERE_PAIN_NAMES[0], SPHERE_DIE_NAMES[0]),
        SphereKind::Hunter => (SPHERE_PAIN_NAMES[1], SPHERE_DIE_NAMES[1]),
        SphereKind::Vengeance => (SPHERE_PAIN_NAMES[2], SPHERE_DIE_NAMES[1]),
    };
    SphereSpawnSpec {
        classname: SPHERE_CLASSNAME,
        kind,
        spawnflags: sphere_spawnflags(kind.as_str(), dopple, rerelease),
        model: sphere_model(kind.as_str()),
        model2: if kind == SphereKind::Defender {
            "models/items/shell/tris.md2".to_string()
        } else {
            String::new()
        },
        pain_name,
        die_name,
        think_name: sphere_think(kind.as_str()).unwrap_or(SPHERE_THINK_NAMES[0]),
        clip_mask: projectile_mask(rerelease),
        render_flags: SPHERE_RENDER_FLAGS,
        motion: "fly-missile",
        angular_velocity: if kind == SphereKind::Vengeance {
            Some(VENGEANCE_ANGULAR)
        } else {
            None
        },
        wait_offset: LAUNCH_LIFETIME,
        schedule_delay: THINK_INTERVAL,
        idle_loop: idle_sound(kind.as_str()),
    }
}

/// `launch(owner, game, kind, dopple)`: register callbacks, drop the old
/// owned sphere (non-dopple), create the sphere and stamp spawnfields,
/// clip, render, motion, wait, model, pain/die, angular velocity, origin,
/// schedule, publish and idle loop. Returns the sphere actor. `state` is
/// initialized to the launched mirror; `Err` only when creation fails.
pub fn launch_live(
    host: &mut dyn SphereLiveHost,
    registry: &mut Q2LiveCallbacks,
    state: &mut SphereState,
    owner: i32,
    kind: SphereKind,
    dopple: bool,
) -> Result<i32, String> {
    register_spheres_live(registry)?;
    if !dopple {
        if let Some(old) = host.owned_sphere(owner) {
            host.remove(old);
        }
    }
    let spec = sphere_spawn_spec(kind, dopple, host.rerelease());
    let sphere = host
        .create(spec.classname)
        .ok_or_else(|| "sphere launch: cannot create sphere".to_string())?;
    let team_master = if dopple {
        host.team_master_of(owner)
    } else {
        None
    };
    host.set_owner(sphere, if dopple { None } else { Some(owner) });
    host.set_team_master(sphere, team_master);
    host.set_spawnflags(sphere, spec.spawnflags);
    host.set_clip_mask(sphere, spec.clip_mask);
    host.set_render_flags(sphere, spec.render_flags);
    host.set_motion(sphere, spec.motion);
    host.set_model(sphere, &spec.model);
    if !spec.model2.is_empty() {
        host.set_model2(sphere, &spec.model2);
    }
    host.set_pain(sphere, spec.pain_name);
    host.set_die(sphere, spec.die_name);
    if let Some(vel) = spec.angular_velocity {
        host.set_angular_velocity(sphere, vel);
    }
    let body_origin = host.body_origin(owner);
    let (_, bounds_max) = host.body_bounds(owner);
    let body_angles = host.body_angles(owner);
    let origin = [
        body_origin[0],
        body_origin[1],
        body_origin[2] + bounds_max[2],
    ];
    let angles = [0.0, body_angles[1], 0.0];
    host.move_entity(
        sphere,
        Some(origin),
        Some(angles),
        None,
        Some(([0.0, 0.0, 0.0], [0.0, 0.0, 0.0])),
    );
    *state = SphereState {
        kind,
        frame: 0,
        enemy: None,
        delay: 0.0,
        wait: host.now() + spec.wait_offset,
        dopple,
        spawnflags: spec.spawnflags,
        effects: 0,
        owner_present: true,
        owner_health: host.health(owner),
        owner_is_camera: (host.entity_flags(owner) & CAMERA_FLAG) != 0,
    };
    host.schedule(sphere, spec.schedule_delay, spec.think_name);
    host.publish_projectile(sphere);
    loop_live(host, sphere, &spec.idle_loop);
    Ok(sphere)
}

/// `ownerDamaged(actor, attack, game)`: forward the zero-damage pain to
/// the owned sphere. Resolves the owned sphere by actor (TS
/// `ownedSphere(actor)`), then runs its `pain` leg. The opaque `attack`
/// provenance forward is host-bound; the host passes the attacker through.
pub fn owner_damaged_live(
    host: &mut dyn SphereLiveHost,
    state: &mut SphereState,
    actor: i32,
    attacker: Option<i32>,
) {
    let Some(sphere) = host.owned_sphere(actor) else {
        return;
    };
    match state.kind {
        SphereKind::Defender => defender_pain_live(host, state, sphere, attacker),
        SphereKind::Hunter => hunter_pain_live(host, state, sphere, attacker),
        SphereKind::Vengeance => vengeance_pain_live(host, state, sphere, attacker),
    }
}

/// `disconnect(actor, game)`: remove the owned sphere, if any. Returns the
/// removed id when one existed.
pub fn disconnect_live(host: &mut dyn SphereLiveHost, actor: i32) -> Option<i32> {
    let sphere = host.owned_sphere(actor)?;
    host.remove(sphere);
    Some(sphere)
}

/// Think dispatch by callback name (TS `callbacks.think` routing).
pub fn think_dispatch_live(
    host: &mut dyn SphereLiveHost,
    state: &mut SphereState,
    entity: i32,
    name: &str,
) -> Option<SphereCallbackKind> {
    let role = live_callback_kind(name)?;
    match role {
        SphereCallbackKind::ThinkExpire => expire_live(host, entity),
        SphereCallbackKind::ThinkDefender => defender_think_live(host, state, entity),
        SphereCallbackKind::ThinkHunter => hunter_think_live(host, state, entity),
        SphereCallbackKind::ThinkVengeance => vengeance_think_live(host, state, entity),
        _ => return None,
    }
    Some(role)
}

/// Pain dispatch by callback name (TS `callbacks.pain` routing).
pub fn pain_dispatch_live(
    host: &mut dyn SphereLiveHost,
    state: &mut SphereState,
    entity: i32,
    name: &str,
    attacker: Option<i32>,
) -> Option<SphereCallbackKind> {
    let role = live_callback_kind(name)?;
    match role {
        SphereCallbackKind::PainDefender => defender_pain_live(host, state, entity, attacker),
        SphereCallbackKind::PainHunter => hunter_pain_live(host, state, entity, attacker),
        SphereCallbackKind::PainVengeance => vengeance_pain_live(host, state, entity, attacker),
        _ => return None,
    }
    Some(role)
}

/// Die dispatch by callback name (TS `callbacks.die` routing).
pub fn die_dispatch_live(
    host: &mut dyn SphereLiveHost,
    state: &SphereState,
    entity: i32,
    name: &str,
) -> Option<SphereCallbackKind> {
    let role = live_callback_kind(name)?;
    match role {
        SphereCallbackKind::DieExplode => die_live(host, entity),
        SphereCallbackKind::DieIdle => idle_die_live(host, state, entity),
        _ => return None,
    }
    Some(role)
}

/// Touch dispatch by callback name (TS `callbacks.touch` routing).
pub fn touch_dispatch_live(
    host: &mut dyn SphereLiveHost,
    state: &SphereState,
    entity: i32,
    name: &str,
    other: i32,
    surface_flags: i32,
    plane_normal: [f64; 3],
) -> Option<SphereCallbackKind> {
    let role = live_callback_kind(name)?;
    match role {
        SphereCallbackKind::TouchHunter => {
            hunter_touch_live(host, state, entity, other, surface_flags, plane_normal)
        }
        SphereCallbackKind::TouchVengeance => {
            vengeance_touch_live(host, state, entity, other, surface_flags, plane_normal)
        }
        _ => return None,
    }
    Some(role)
}
