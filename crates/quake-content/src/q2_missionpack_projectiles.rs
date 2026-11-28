// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 missionpack projectiles. Pure core of
//! `src/content/q2/missionpacks/projectiles/common.ts`, `bolts.ts`,
//! `mines.ts`, and `trap.ts`, plus the live execution plans for
//! `Q2MissionPackBolts` (registration + spawn/think/touch/pain/fire
//! orchestration). Entity wiring and trace stay host-bound.

/// Shared shot trace mask.
pub const SHOT_MASK: i32 = 0x6000003;
/// Bolt lifetime: 8000 / speed.
pub fn bolt_lifetime(speed: f64) -> f64 {
    8000.0 / speed
}
// ---------------------------------------------------------------------------
// Live projectile lifecycle (`bolts.ts` + `common.ts`). Decision kernels the
// host calls around `game.create` / `game.schedule` / `game.damage`; each
// function mirrors one TS touch/think arm and never invents a trace result.
// ---------------------------------------------------------------------------

/// Bolt think callbacks by kind.
pub const BOLT_THINK: &[&str] = &[
    "ionSparks",
    "heatThink",
    "heatThinkRerelease",
    "trackerFly",
    "trackerPain",
];
/// Bolt touch callbacks by kind.
pub const BOLT_TOUCH: &[&str] = &[
    "ionTouch",
    "plasmaTouch",
    "flechetteTouch",
    "greenTouch",
    "trackerTouch",
];
/// Bolt die callbacks.
pub const BOLT_DIE: &[&str] = &["tracker_explosion"];

/// Tracker pain damage rate: `trunc(damage * (0.1 rerelease | frameSeconds)) / 0.5`.
pub fn tracker_pain_damage(damage: f64, frame_seconds: f64, rerelease: bool) -> f64 {
    (damage * if rerelease { 0.1 } else { frame_seconds } / 0.5).trunc()
}

/// Tracker touch: live creature pays 0 direct (pain daemon instead), dead pays
/// `damage * 4`, non-creature pays `damage`; knock radius `damage * 3`.
pub fn tracker_touch_damage(damage: f64, is_creature: bool, alive: bool) -> (f64, bool) {
    if alive {
        (0.0, true)
    } else if is_creature {
        (damage * 4.0, false)
    } else {
        (damage, false)
    }
}

/// Tracker latched: fly while enemy lives, else explode.
pub fn tracker_fly_ok(enemy_alive: bool) -> bool {
    enemy_alive
}

/// Heat rocket homing dot gate (0.3): steer when the target is ahead.
pub fn heat_hot(dot_value: f64) -> bool {
    dot_value > HOMING_DOT
}

/// Heat think steering speed (500).
pub const HEAT_SPEED: f64 = 500.0;
/// Heat beam range (8192).
pub const HEAT_BEAM_RANGE: f64 = 8192.0;
/// Heat beam water mask (56).
pub const WATER_MASK: i32 = 56;

/// Heat beam damage in water (halved).
pub fn heatbeam_water(damage: f64) -> f64 {
    (damage / 2.0).trunc()
}

/// Plasma bolt: radius 120, effects `0x1000000 | 0x2000` (kernel alias).
pub const PHALANX_RADIUS: f64 = 120.0;
/// Phalanx second-shot radius damage (30).
pub const PHALANX_SECOND_DAMAGE: f64 = 30.0;

/// Ion ripper bolt: radius 100, render 8, loop `misc/lasfly.wav`.
pub const ION_RADIUS: f64 = 100.0;
/// Blaster2 bolt: radius 128, lifetime 2s.
pub const BLASTER2_RADIUS: f64 = 128.0;

/// Rerelease `fire_blaster2` skin (`2`) and scale (`2.5`).
pub const BLASTER2_SKIN: i32 = 2;
pub const BLASTER2_SCALE: f64 = 2.5;
/// Rerelease `fire_blueblaster` skin (`1`).
pub const BLASER_SKIN: i32 = 1;

/// Bolt entity fields the host stamps: (classname, model, motion).
pub fn bolt_model(kind: &str) -> Option<&'static str> {
    match kind {
        "ion" => Some("models/objects/boomrang/tris.md2"),
        "plasma" => Some("sprites/s_photon.sp2"),
        "flechette" => Some("models/proj/flechette/tris.md2"),
        "bolt" => Some("models/objects/laser/tris.md2"),
        "tracker" => Some("models/proj/disintegrator/tris.md2"),
        _ => None,
    }
}

/// Ion ripper damage radius (100) and render flag (8).
pub const RIPPER_RADIUS: f64 = 100.0;
pub const BOLT_RENDER_FLAGS: i32 = 8;
/// Green blast: damage * (2 rerelease, 3 classic) - 0.5 * distance; MOD 5/1.
pub fn green_points(damage: f64, distance: f64, rerelease: bool) -> f64 {
    damage * if rerelease { 2.0 } else { 3.0 } - 0.5 * distance
}
/// Green blast gate: entity damage >= 5.
pub const GREEN_GATE: f64 = 5.0;
/// Green blast MODs and direct MODs.
pub const GREEN_MOD_RERELEASE: i32 = 5;
pub const GREEN_MOD_CLASSIC: i32 = 1;
/// Homing dot gate (0.3).
pub const HOMING_DOT: f64 = 0.3;
/// Plasma effects mask (0x1000000 | 0x2000).
pub const PLASMA_EFFECTS: i32 = 0x1000000 | 0x2000;
/// Flechette effects (0).
pub const FLECHETTE_EFFECTS: i32 = 0;
/// Blue blaster flash: rerelease 58, classic 1.
pub fn blue_blaster_flash(rerelease: bool) -> i32 {
    if rerelease {
        58
    } else {
        1
    }
}

/// Prox mine damage (90 * multiplier) and kill radius 192.
pub const PROX_DAMAGE: f64 = 90.0;
pub const PROX_RADIUS: f64 = 192.0;
/// Prox knife multiplier (+50 damage, radius 200).
pub const KNIFE_MULTIPLIER: f64 = 50.0;
pub const KNIFE_RADIUS: f64 = 200.0;
/// Knife sound gate (damage > 150).
pub const KNIFE_SOUND: f64 = 150.0;
/// Mine lifetime: 45s (1x / strong), 30s (2x), 15s (4x), 10s (8x) per `prox_open`.
pub fn mine_life(damage: f64, strong: bool) -> f64 {
    if strong {
        45.0
    } else {
        match (damage / PROX_DAMAGE).round() as i32 {
            2 => 30.0,
            4 => 15.0,
            8 => 10.0,
            _ => 45.0,
        }
    }
}
/// Mine lob: 200 + (2r - 1) * 10 vertical pop.
pub fn mine_pop(random: f64) -> f64 {
    200.0 + (random * 2.0 - 1.0) * 10.0
}
/// Mine sound gate (damage > 90).
pub const MINE_SOUND: f64 = 90.0;
/// Trap damage (100000) and spin rate (150 deg/s).
pub const TRAP_DAMAGE: f64 = 100000.0;
pub const TRAP_SPIN: f64 = 150.0;

// ---------------------------------------------------------------------------
// Executing state machines over host traits (`common.ts` `projectile` /
// `projectileMask` / `explode` + `bolts.ts` ion/plasma/flechette/green/
// tracker/heat loops).
//
// HOST REMAINDER (documented, not faked): `game.create` / `game.move` /
// `game.schedule` / `game.remove` / `game.damage` / `radiusDamage` /
// `trace` / `sight` / `nearby` / sounds / effects stay host-bound. Steps
// below are pure kernels over `BoltHost` (now/frame clock/random) and
// never invent a trace result.
// ---------------------------------------------------------------------------

/// Projectile trace mask by edition (`projectileMask`).
pub fn projectile_mask(rerelease: bool) -> i32 {
    if rerelease {
        0x46004003
    } else {
        SHOT_MASK
    }
}

/// Sight mask (`common.ts` `sight`).
pub const SIGHT_MASK: i32 = 25;

/// Explode effect name (`common.ts` `explode`, default `explosion1`).
pub fn explode_effect(name: Option<&str>) -> String {
    format!("q2:{}", name.unwrap_or("explosion1"))
}

/// Bolt kind (`Q2MissionPackBolts` fire surface).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoltKind {
    Ion,
    Plasma,
    Flechette,
    Blaster2,
    Tracker,
    HeatBeam,
}

impl BoltKind {
    pub fn as_str(self) -> &'static str {
        match self {
            BoltKind::Ion => "ion",
            BoltKind::Plasma => "plasma",
            BoltKind::Flechette => "flechette",
            BoltKind::Blaster2 => "bolt",
            BoltKind::Tracker => "tracker",
            BoltKind::HeatBeam => "heatbeam",
        }
    }
    pub fn parse(value: &str) -> Option<BoltKind> {
        match value {
            "ion" => Some(BoltKind::Ion),
            "plasma" => Some(BoltKind::Plasma),
            "flechette" => Some(BoltKind::Flechette),
            "bolt" | "blaster2" => Some(BoltKind::Blaster2),
            "tracker" => Some(BoltKind::Tracker),
            "heatbeam" => Some(BoltKind::HeatBeam),
            _ => None,
        }
    }
    pub fn model(self) -> Option<&'static str> {
        bolt_model(self.as_str())
    }
}

/// Bolt host seam (`Q2GameServices` subset).
pub trait BoltHost {
    fn now(&self) -> f64;
    fn frame_seconds(&self) -> f64;
    fn random(&mut self) -> f64;
    fn rerelease(&self) -> bool;
}

/// Bolt fire spec (`fire*` post-`projectile` fields).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoltFireSpec {
    pub kind: BoltKind,
    pub model: Option<&'static str>,
    pub lifetime: f64,
    pub render_flags: i32,
    pub damage_radius: f64,
}

/// Bolt fire spec by kind + speed.
pub fn bolt_fire_spec(kind: BoltKind, speed: f64) -> BoltFireSpec {
    let (lifetime, render_flags, damage_radius) = match kind {
        BoltKind::Ion => (3.0, BOLT_RENDER_FLAGS, ION_RADIUS),
        BoltKind::Plasma => (bolt_lifetime(speed), 0, PHALANX_RADIUS),
        BoltKind::Flechette => (bolt_lifetime(speed), BOLT_RENDER_FLAGS, RIPPER_RADIUS),
        BoltKind::Blaster2 => (2.0, 0, BLASTER2_RADIUS),
        BoltKind::Tracker => (10.0, 0, 0.0),
        BoltKind::HeatBeam => (0.0, 0, 0.0),
    };
    BoltFireSpec {
        kind,
        model: bolt_model(kind.as_str()),
        lifetime,
        render_flags,
        damage_radius,
    }
}

/// Ion/plasma/flechette/green touch dispatch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoltTouchAction {
    /// Owner self-touch.
    Ignore,
    /// Sky (nativeFlags bit 4): remove.
    Remove,
    /// Damageable target: direct damage + remove.
    DirectDamage,
    /// Non-damageable: effect only + remove.
    EffectOnly,
    /// Plasma only: radius damage variant.
    RadiusDamage,
}

/// Shared bolt touch dispatch: owner gate, sky gate, damage leg.
pub fn bolt_touch_action(
    is_owner_touch: bool,
    is_sky: bool,
    can_take_damage: bool,
) -> BoltTouchAction {
    if is_owner_touch {
        return BoltTouchAction::Ignore;
    }
    if is_sky {
        return BoltTouchAction::Remove;
    }
    if can_take_damage {
        BoltTouchAction::DirectDamage
    } else {
        BoltTouchAction::EffectOnly
    }
}

/// Plasma follow-up: radius damage at the impact point.
pub fn plasma_radius_action() -> BoltTouchAction {
    BoltTouchAction::RadiusDamage
}

/// Green splash point (`greenTouch`): damage*(2 rerelease|3 classic)
/// minus half the center distance.
pub fn green_splash(damage: f64, distance: f64, rerelease: bool) -> Option<f64> {
    if damage < GREEN_GATE {
        return None;
    }
    let points = green_points(damage, distance, rerelease);
    if points > 0.0 {
        Some(points)
    } else {
        None
    }
}

/// Green MOD by edition.
pub fn green_mod(rerelease: bool) -> i32 {
    if rerelease {
        GREEN_MOD_RERELEASE
    } else {
        GREEN_MOD_CLASSIC
    }
}

/// Tracker latched state (`trackerFly` / `trackerPain`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TrackerState {
    pub enemy: Option<i32>,
    pub damage: f64,
    pub speed: f64,
    pub timestamp: f64,
}

/// Tracker fly tick (`trackerFly`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrackerFlyAction {
    /// No enemy, dead enemy, or no body: explode.
    Explode,
    /// Home on the destination and reschedule 0.1.
    Home,
}

/// Tracker fly dispatch: latched while the enemy lives.
pub fn tracker_fly_step(
    enemy_present: bool,
    enemy_alive: bool,
    body_present: bool,
) -> TrackerFlyAction {
    if !enemy_present || !body_present || !tracker_fly_ok(enemy_alive) {
        TrackerFlyAction::Explode
    } else {
        TrackerFlyAction::Home
    }
}

/// Tracker destination: player eye (+ view height) vs bounds center.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrackerDestination {
    pub point: [f64; 3],
}

/// Tracker destination helper: players at origin+view, others at the
/// bounds center (host supplies `view_height` / `bounds_center`).
pub fn tracker_destination(
    origin: [f64; 3],
    view_height: f64,
    bounds_center: [f64; 3],
    is_player: bool,
) -> [f64; 3] {
    if is_player {
        [origin[0], origin[1], origin[2] + view_height]
    } else {
        bounds_center
    }
}

/// Tracker pain tick (`tracker_pain_daemon_think`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrackerPainAction {
    /// Expired (>0.5s), dead, or missing: clear effects + remove.
    Remove,
    /// Damage tick at the pain interval.
    Damage,
}

/// Tracker pain dispatch: `now - timestamp > 0.5` or a dead target
/// ends the daemon.
pub fn tracker_pain_step(now: f64, timestamp: f64, enemy_alive: bool) -> TrackerPainAction {
    if now - timestamp > 0.5 || !enemy_alive {
        TrackerPainAction::Remove
    } else {
        TrackerPainAction::Damage
    }
}

/// Tracker touch knock radius: `damage * 3`.
pub fn tracker_knock_radius(damage: f64) -> f64 {
    damage * 3.0
}

/// Tracker daemon spawn (live creature arm): gib-aware follow-up flag
/// is host-owned; the daemon damage is one pain tick.
pub fn tracker_daemon_damage(damage: f64, frame_seconds: f64, rerelease: bool) -> f64 {
    tracker_pain_damage(damage, frame_seconds, rerelease)
}

/// Heat classic think pick: nearest player within 1024 with
/// dot > 0.3 (host filters by `sight`). Input is (index, distance, dot).
pub fn heat_nearest_pick(candidates: &[(usize, f64, f64)]) -> Option<usize> {
    let mut best: Option<(usize, f64)> = None;
    for (index, distance, dot_value) in candidates {
        if !heat_hot(*dot_value) {
            continue;
        }
        if best.is_none_or(|(_, d)| *distance < d) {
            best = Some((*index, *distance));
        }
    }
    best.map(|(index, _)| index)
}

/// Heat classic steer speed (500).
pub fn heat_steer_speed() -> f64 {
    HEAT_SPEED
}

/// Heat rerelease flip gate: alignment in (-0.45, 0.45) reverses the
/// desired vector before the slerp.
pub fn heat_rerelease_flip(alignment: f64) -> bool {
    alignment < 0.45 && alignment > -0.45
}

/// Heat beam end: `start + normalize(direction) * 8192`.
pub fn heatbeam_end(start: [f64; 3], direction: [f64; 3]) -> [f64; 3] {
    let len =
        (direction[0] * direction[0] + direction[1] * direction[1] + direction[2] * direction[2])
            .sqrt();
    if len == 0.0 {
        return start;
    }
    [
        start[0] + direction[0] / len * HEAT_BEAM_RANGE,
        start[1] + direction[1] / len * HEAT_BEAM_RANGE,
        start[2] + direction[2] / len * HEAT_BEAM_RANGE,
    ]
}

/// Heat beam damage: water halves the direct leg.
pub fn heatbeam_damage(damage: f64, water: bool) -> f64 {
    if water {
        heatbeam_water(damage)
    } else {
        damage
    }
}

/// Ion sparks think: effect + remove.
pub const ION_SPARKS_SCHEDULE: f64 = 3.0;

/// Tracker daemon interval: 0.1 rerelease, frame seconds classic.
pub fn tracker_pain_interval(rerelease: bool, frame_seconds: f64) -> f64 {
    if rerelease {
        0.1
    } else {
        frame_seconds
    }
}

/// Tracker fly think interval (`0.1s`, `g_newweap.c:tracker_fly`).
pub fn tracker_fly_schedule() -> f64 {
    0.1
}

// ---------------------------------------------------------------------------
// Live execution plans (`bolts.ts` `Q2MissionPackBolts` + `common.ts`
// `projectile` / `publishProjectile` / `effect` / `explode` / `sight` /
// `velocity`).
//
// Registration mirrors the q1 live pattern: TS source callback names
// (`BOLT_CALLBACK_*`) plus `register_bolts` over the `Q2Foundation` seam
// (same shape as `register_missionpack_projectiles` in
// `q2_missionpack_ai`). Plans are ordered, host-executed records in the
// spirit of the missionpack live-AI `ShotPlan`: each `fire_*_plan` /
// `*_touch_plan` / `*_think_plan` mirrors one TS method exactly (spawn
// fields, schedule, sound/behavior, dodge leg, initial-touch leg) and the
// host performs `game.create` / `game.move` / `game.schedule` /
// `game.damage`; nothing here invents a trace result or a spawned entity.
//
// HOST REMAINDER (documented, not faked): the `trackerPain` monster-gib
// leg (`hooks.monster` gibHealth) and the base-ballistics legs
// (`checkDodge`, `playerNoiseForActor`) have no `MissionPackBallistics`
// seam, so they are returned as plan fields (`BoltDodge`, `impact_noise`,
// `gib_health` inputs) for the host to run against `Q2BallisticsLive` /
// `Q2BallisticsHost` (`q2_ballistics.rs`). The `Q2MissionPackMonsterWeapons`
// `fire_*` trait surface therefore stays with `NoopMissionPackWeapons` as
// the host fallback; these plans carry the full `Q2MissionPackBolts`
// orchestration until that trait gains create/schedule/damage seams.
// ---------------------------------------------------------------------------

/// TS source think names (`bolts.ts` `callbacks.think`).
pub const BOLT_CALLBACK_THINK: &[&str] = &[
    "missionpack.free",
    "ionripper_sparks",
    "heat_think",
    "rerelease/heat_think",
    "tracker_fly",
    "tracker_pain_daemon_think",
];
/// TS source touch names (`bolts.ts` `callbacks.touch`).
pub const BOLT_CALLBACK_TOUCH: &[&str] = &[
    "ionripper_touch",
    "plasma_touch",
    "flechette_touch",
    "blaster2_touch",
    "tracker_touch",
];
/// Trajectory touches steered by `projectSteering` (`callbacks.trajectory`):
/// ion / plasma / flechette / tracker. Blaster2 is not steered.
pub const BOLT_CALLBACK_TRAJECTORY: &[&str] = &[
    "ionripper_touch",
    "plasma_touch",
    "flechette_touch",
    "tracker_touch",
];
/// `freeProjectile` source name (`callbacks.think["missionpack.free"]`).
pub const FREE_PROJECTILE_THINK: &str = "missionpack.free";
/// Ion sparks think (`callbacks.think["ionripper_sparks"]`).
pub const ION_SPARKS_THINK: &str = "ionripper_sparks";
/// Heat classic think.
pub const HEAT_THINK_NAME: &str = "heat_think";
/// Heat rerelease think.
pub const HEAT_THINK_RERELEASE_NAME: &str = "rerelease/heat_think";
/// Tracker fly think.
pub const TRACKER_FLY_NAME: &str = "tracker_fly";
/// Tracker pain think.
pub const TRACKER_PAIN_THINK: &str = "tracker_pain_daemon_think";
/// Touch names (singulars mirror [`BOLT_CALLBACK_TOUCH`]).
pub const ION_TOUCH_NAME: &str = "ionripper_touch";
pub const PLASMA_TOUCH_NAME: &str = "plasma_touch";
pub const FLECHETTE_TOUCH_NAME: &str = "flechette_touch";
pub const BLASTER2_TOUCH_NAME: &str = "blaster2_touch";
pub const TRACKER_TOUCH_NAME: &str = "tracker_touch";
/// Entity classnames stamped by `projectile()` at each `fire*` site.
pub const ION_CLASSNAME: &str = "ion";
pub const PLASMA_CLASSNAME: &str = "plasma";
pub const FLECHETTE_CLASSNAME: &str = "flechette";
pub const BLASTER2_CLASSNAME: &str = "bolt";
pub const TRACKER_CLASSNAME: &str = "tracker";
/// Tracker pain-daemon classname (`game.create("pain daemon")`).
pub const PAIN_DAEMON_CLASSNAME: &str = "pain daemon";
/// Ion ripper motion (`wall-bounce`); every other bolt uses `fly-missile`.
pub const ION_MOTION: &str = "wall-bounce";
/// Shared bolt motion (`fly-missile`).
pub const BOLT_MOTION: &str = "fly-missile";
/// Sounds emitted by `publishProjectile` at each `fire*` site.
pub const ION_SOUND: &str = "misc/lasfly.wav";
pub const PLASMA_SOUND: &str = "weapons/rockfly.wav";
pub const TRACKER_SOUND: &str = "weapons/disrupt.wav";
/// Heat rerelease first-acquire sound (`weapons/railgr1a.wav`).
pub const HEAT_ACQUIRE_SOUND: &str = "weapons/railgr1a.wav";
/// Effect records (`common.ts` `effect`: `q2:`-prefixed). Beams are unprefixed.
pub const ION_SPARKS_EFFECT: &str = "q2:welding_sparks";
pub const PLASMA_EXPLOSION_EFFECT: &str = "q2:plasma_explosion";
pub const FLECHETTE_EFFECT: &str = "q2:flechette";
pub const BLASTER2_EFFECT: &str = "q2:blaster2";
pub const TRACKER_EXPLOSION_EFFECT: &str = "q2:tracker_explosion";
pub const HEATBEAM_SPARKS_EFFECT: &str = "q2:heatbeam_sparks";
pub const HEATBEAM_STEAM_EFFECT: &str = "q2:heatbeam_steam";
/// Beam effects for `fireHeatBeam` (bubble-trail + main beam).
pub const BUBBLE_BEAM_EFFECT: &str = "bubble-trail";
pub const HEATBEAM_BEAM_PLAYER: &str = "heatbeam";
pub const HEATBEAM_BEAM_MONSTER: &str = "monster-heatbeam";
/// Damage MODs (`types.ts` `q2MissionPackDamage`; same values as
/// `MISSION_DAMAGE` in `q2_missionpack_damage`).
pub const MOD_RIPPER: i32 = 34;
pub const MOD_PHALANX: i32 = 35;
pub const MOD_FLECHETTE: i32 = 42;
pub const MOD_BLASTER2: i32 = 43;
pub const MOD_HEATBEAM: i32 = 44;
pub const MOD_DEFENDER_SPHERE: i32 = 50;
pub const MOD_TRACKER: i32 = 51;
/// Weapon item ids carried by `game.damage` / `publishProjectile`.
pub const WEAPON_BOOMER: &str = "q2:weapon_boomer";
pub const WEAPON_PHALANX: &str = "q2:weapon_phalanx";
pub const WEAPON_ETF_RIFLE: &str = "q2:weapon_etf_rifle";
pub const WEAPON_DISINTEGRATOR: &str = "q2:weapon_disintegrator";
pub const WEAPON_PLASMABEAM: &str = "q2:weapon_plasmabeam";
/// Projectile roles carried by `publishProjectile` behavior.
pub const ROLE_BOLT: &str = "bolt";
pub const ROLE_PLASMA: &str = "plasma";
pub const ROLE_NAIL: &str = "nail";
pub const ROLE_ENERGY: &str = "energy";
/// Rerelease `fire_blueblaster` model (`models/objects/laser/tris.md2` with `skinnum = 1`).
pub const BLASER_MODEL: &str = "models/objects/laser/tris.md2";
/// Rerelease `fireBlaster2` model (base-blaster twin in `q2_ballistics`).
pub const LASER_MODEL: &str = "models/objects/laser/tris.md2";
/// Heat-rocket base spawn names (base `fireRocket` in `q2_ballistics`).
pub const ROCKET_CLASSNAME: &str = "rocket";
pub const ROCKET_MODEL: &str = "models/objects/rocket/tris.md2";
pub const ROCKET_EFFECTS: i32 = 16;
/// Tracker bolt effects (`0x4000000`).
pub const TRACKER_EFFECTS: i32 = 0x4000000;
/// Blaster2 effect boost bit (`0x4000000`, only when effects != 0).
pub const BLASTER2_BOOST: i32 = 0x4000000;
/// Player-collision mask bit stripped by `playerCollision` (0x40000000).
pub const PLAYER_COLLIDE_BIT: i32 = 0x40000000;
/// Tracker-pain effect bit (0x80000000) set on non-player targets.
pub const TRACKER_PAIN_FLAG: i32 = -2147483648;
/// Classic `initialTouch` back-off (`scale(movedir, -10)`).
pub const INITIAL_TOUCH_BACKOFF: f64 = 10.0;
/// Heat classic think cadence; rerelease uses the frame clock.
pub const HEAT_THINK_INTERVAL: f64 = 0.1;
/// Unlatched tracker lifetime (`enemy === null ? 10 : 0.1`).
pub const TRACKER_FREE_LIFETIME: f64 = 10.0;

/// `add`/`subtract`/`scale` (`*3Double`): full-double arithmetic, reused
/// from the missionpack-state vector helpers (`q2_missionpack_state`).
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
/// `length` (`hypot3`): `Math.hypot` precision. No open f64 `length` with
/// hypot semantics exists (`q1_types::length` rounds to binary32); the
/// `q2_missionpack_state::vec_length` sqrt form differs only on overflow.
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
/// `dot` (`dot3Double`): full-double dot (no binary32 staging).
fn dot3(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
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
/// `angleVectorsRule(angles, "native").forward` (full double).
fn angle_forward_native(angles: [f64; 3]) -> [f64; 3] {
    let yaw = angles[1] * std::f64::consts::PI / 180.0;
    let pitch = angles[0] * std::f64::consts::PI / 180.0;
    let (sy, cy) = (yaw.sin(), yaw.cos());
    let (sp, cp) = (pitch.sin(), pitch.cos());
    [cp * cy, cp * sy, -sp]
}
/// `TraceResult` kind selectors for [`BoltTrace::kind`].
pub const TRACE_Q1: i32 = 0;
pub const TRACE_Q2: i32 = 1;
pub const TRACE_Q3: i32 = 2;

/// Host trace outcome view: only the fields `initialTouch` / `sight` /
/// `fireHeatBeam` read. `kind` selects the q1/q2/q3 leg; `surface` folds
/// the TS nullable q2 surface (name / flags / value), and
/// `q3_surface_flags` the q3 leg (see TS `TraceResult`).
#[derive(Clone, Debug, PartialEq)]
pub struct BoltTrace {
    pub fraction: f64,
    pub end: [f64; 3],
    pub contents: i32,
    pub kind: i32,
    pub hit: Option<i32>,
    pub plane: bool,
    pub plane_normal: [f64; 3],
    pub surface: bool,
    pub surface_name: String,
    pub surface_flags: i32,
    pub surface_value: i32,
    pub q3_surface_flags: i32,
}

/// `initialTouch()` outcome (`bolts.ts`): after the host moves the bolt to
/// `new_origin` it fires the bolt touch with the recorded contact
/// (`other`: hit actor, or the world actor when `None`). `None` means no
/// touch fires (full trace or a touchless bolt).
#[derive(Clone, Debug, PartialEq)]
pub struct InitialTouch {
    pub new_origin: [f64; 3],
    pub other: Option<i32>,
    pub plane: Option<[f64; 3]>,
    pub surface: Option<(String, i32, i32)>,
}

/// `projectile()` spawn record (`common.ts`): `game.create` fills the
/// entity fields; the host stamps `origin/velocity/angles` from it. The
/// owner/projectile/dodgeable flags ride with the spawn (host-owned).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProjectileSpawn {
    pub classname: &'static str,
    pub owner: i32,
    pub origin: [f64; 3],
    pub movedir: [f64; 3],
    pub velocity: [f64; 3],
    pub angles: [f64; 3],
    pub speed: f64,
    pub model: &'static str,
    pub motion: &'static str,
    pub effects: i32,
    /// Pre-strip trace mask ([`projectile_mask`]); the host strips the
    /// player bit via [`player_collision_mask`] after create, matching TS
    /// post-spawn `playerCollision` order.
    pub clip_mask: i32,
}

/// `publishProjectile()` record (`common.ts`): solid `box`, full motion,
/// weapon-behavior launch for player shooters, show, loop sound when set
/// (`sound`: the `loop: "start"` emit; empty sound emits nothing).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PublishPlan {
    pub solid: &'static str,
    pub motion: &'static str,
    pub sound: Option<&'static str>,
    pub weapon: Option<&'static str>,
    pub role: Option<&'static str>,
}

/// `effect()` record (`common.ts`): `q2:`-prefixed effect emit.
#[derive(Clone, Debug, PartialEq)]
pub struct EffectPlan {
    pub effect: String,
    pub direction: [f64; 3],
    pub count: i32,
    pub color: i32,
}

/// `explode()` record (`common.ts`): effect emit + remove.
#[derive(Clone, Debug, PartialEq)]
pub struct ExplodePlan {
    pub effect: EffectPlan,
    pub remove: bool,
}

/// `sight()` trace record (`common.ts`): eye heights feed `end`/`start`,
/// the host traces with `mask` ([`SIGHT_MASK`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SightPlan {
    pub start: [f64; 3],
    pub end: [f64; 3],
    pub mask: i32,
}

/// `velocity()` record (`common.ts`): body velocity write (ground lifts
/// only when `lift_ground`) plus the entity motion refresh.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VelocityPlan {
    pub actor: i32,
    pub value: [f64; 3],
    pub lift_ground: bool,
}

/// `game.damage` call record (every bolt touch/beam leg). `weapon` is
/// `None` for the green legs (TS passes no item id there).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoltDamage {
    pub target: i32,
    pub inflictor: i32,
    pub attacker: Option<i32>,
    pub amount: f64,
    pub kick: f64,
    pub direction: [f64; 3],
    pub point: [f64; 3],
    pub normal: [f64; 3],
    pub means: i32,
    pub flags: i32,
    pub weapon: Option<&'static str>,
}

/// `game.radiusDamage` call record (plasma second shot).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoltRadiusDamage {
    pub inflictor: i32,
    pub attacker: Option<i32>,
    pub amount: f64,
    pub ignore: i32,
    pub radius: f64,
    pub means: i32,
    pub flags: i32,
    pub weapon: Option<&'static str>,
}

/// Base-ballistics dodge leg (`this.hooks.base.checkDodge`): returned for
/// the host, which runs it via `Q2BallisticsLive::check_dodge`; there is
/// no `MissionPackBallistics` seam (see module header).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoltDodge {
    pub shooter: i32,
    pub start: [f64; 3],
    pub direction: [f64; 3],
    pub speed: f64,
}

/// `fireHeatBeam` beam record (unprefixed effect, duration 0).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BeamPlan {
    pub effect: &'static str,
    pub actor: i32,
    pub start: [f64; 3],
    pub end: [f64; 3],
    pub duration: f64,
}

/// `projectSteering` (`bolts.ts`): `movedir = normalize(velocity)`,
/// `speed = length(velocity)` where length is `hypot3` ([`len3`]).
pub fn trajectory_project(velocity: [f64; 3]) -> ([f64; 3], f64) {
    (norm3(velocity), len3(velocity))
}

/// `projectile()` spawn record (`common.ts`): `clipMask = projectileMask`,
/// `velocity = direction * speed`, `angles = vectorToAnglesRule(direction,
/// "native")`, zero bounds (host-owned). `direction` is kept as passed:
/// ion/flechette/blaster2/tracker callers normalize, plasma does not.
#[allow(clippy::too_many_arguments)]
pub fn projectile_spawn(
    classname: &'static str,
    owner: i32,
    start: [f64; 3],
    direction: [f64; 3],
    speed: f64,
    model: &'static str,
    motion: &'static str,
    effects: i32,
    rerelease: bool,
) -> ProjectileSpawn {
    ProjectileSpawn {
        classname,
        owner,
        origin: start,
        movedir: direction,
        velocity: scale3(direction, speed),
        angles: vector_to_angles_native(direction),
        speed,
        model,
        motion,
        effects,
        clip_mask: projectile_mask(rerelease),
    }
}

/// `publishProjectile()` record (`common.ts`): solid `box`, full motion of
/// the entity, optional weapon-behavior launch + loop sound.
pub fn publish_plan(
    motion: &'static str,
    sound: Option<&'static str>,
    weapon: Option<&'static str>,
    role: Option<&'static str>,
) -> PublishPlan {
    PublishPlan {
        solid: "box",
        motion,
        sound,
        weapon,
        role,
    }
}

/// `publishProjectile()` weapon-behavior launch gate (`common.ts`):
/// behavior defined, owner set, and owner is a player. The launch update
/// (`timeSeconds: game.host.now()`, host-owned) feeds trajectory
/// projection when the host returns one.
pub fn publish_launch(has_behavior: bool, owner_present: bool, shooter_is_player: bool) -> bool {
    has_behavior && owner_present && shooter_is_player
}

/// `publishProjectile()` loop-sound emit (`common.ts`): the `loop:
/// "start"` record (actor/origin are host-owned entity fields). An empty
/// sound emits nothing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PublishSound {
    pub path: &'static str,
    pub channel: i32,
    pub volume: f64,
    pub attenuation: f64,
    pub reliable: bool,
    pub loop_start: bool,
}

/// `publishProjectile()` sound emit (`common.ts`): channel 0, volume 1,
/// attenuation 1, unreliable, loop-start.
pub fn publish_sound(sound: Option<&'static str>) -> Option<PublishSound> {
    sound.map(|path| PublishSound {
        path,
        channel: 0,
        volume: 1.0,
        attenuation: 1.0,
        reliable: false,
        loop_start: true,
    })
}

/// `effect()` record (`common.ts`): `q2:`-prefixed, caller-supplied
/// direction / count / color.
pub fn effect_plan(name: &str, direction: [f64; 3], count: i32, color: i32) -> EffectPlan {
    EffectPlan {
        effect: format!("q2:{name}"),
        direction,
        count,
        color,
    }
}

/// `effect()` with TS defaults (`direction = zero`, `count = 1`,
/// `color = 0`).
pub fn effect_plan_default(name: &str) -> EffectPlan {
    effect_plan(name, [0.0, 0.0, 0.0], 1, 0)
}

/// `explode()` record (`common.ts`): effect emit + remove. Default name
/// `explosion1` ([`explode_effect`]).
pub fn explode_plan(name: Option<&str>) -> ExplodePlan {
    ExplodePlan {
        effect: EffectPlan {
            effect: explode_effect(name),
            direction: [0.0, 0.0, 0.0],
            count: 1,
            color: 0,
        },
        remove: true,
    }
}

/// `sight()` trace record (`common.ts`): `start = from origin + from view
/// height`, `end = target origin + eye`.
pub fn sight_plan(
    from_origin: [f64; 3],
    from_view_height: f64,
    target_origin: [f64; 3],
    target_eye: f64,
) -> SightPlan {
    SightPlan {
        start: add3(from_origin, [0.0, 0.0, from_view_height]),
        end: add3(target_origin, [0.0, 0.0, target_eye]),
        mask: SIGHT_MASK,
    }
}

/// `sight()` decision: true when the trace is unblocked (`fraction == 1`).
pub fn sight_visible(fraction: f64) -> bool {
    fraction == 1.0
}

/// `sight()` eye height (`common.ts`): entity view height, else 22 for a
/// player, 0 otherwise.
pub fn sight_eye(view_height: Option<f64>, is_player: bool) -> f64 {
    view_height.unwrap_or(if is_player { 22.0 } else { 0.0 })
}

/// `sight()` verdict (`common.ts`): a missing target body is never
/// visible; otherwise the trace must reach the target.
pub fn sight_check(body_present: bool, fraction: f64) -> bool {
    body_present && sight_visible(fraction)
}

/// `velocity()` record (`common.ts`): body velocity write (ground lifts
/// only when `lift_ground`) plus the entity motion refresh.
pub fn velocity_plan(actor: i32, value: [f64; 3], lift_ground: bool) -> VelocityPlan {
    VelocityPlan {
        actor,
        value,
        lift_ground,
    }
}

/// `velocity()` guard (`common.ts`): a missing body or an unresolvable
/// owned actor makes the write a no-op.
pub fn velocity_writable(body_present: bool, owned_present: bool) -> bool {
    body_present && owned_present
}

/// `freeProjectile` outcome (`common.ts`): think that removes the entity.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FreeProjectilePlan {
    pub remove: bool,
}

/// `freeProjectile` (`common.ts`): unconditional remove.
pub fn free_projectile_plan() -> FreeProjectilePlan {
    FreeProjectilePlan { remove: true }
}

/// Live bolt registration rows: (classname, think, touch, die). The die
/// leg is empty: `bolts.ts` registers no bolt die callbacks (the explode
/// effects are emits, not callbacks). Entity classnames are the
/// `projectile()` stamps (`ion`, `plasma`, `flechette`, `bolt`,
/// `tracker`); the gameplay-id mapping lives in `q2_missionpack_ai`.
pub fn live_bolt_registrations() -> Vec<(&'static str, &'static str, &'static str, &'static str)> {
    vec![
        (ION_CLASSNAME, ION_SPARKS_THINK, ION_TOUCH_NAME, ""),
        (
            PLASMA_CLASSNAME,
            FREE_PROJECTILE_THINK,
            PLASMA_TOUCH_NAME,
            "",
        ),
        (
            FLECHETTE_CLASSNAME,
            FREE_PROJECTILE_THINK,
            FLECHETTE_TOUCH_NAME,
            "",
        ),
        (
            BLASTER2_CLASSNAME,
            FREE_PROJECTILE_THINK,
            BLASTER2_TOUCH_NAME,
            "",
        ),
        (TRACKER_CLASSNAME, TRACKER_FLY_NAME, TRACKER_TOUCH_NAME, ""),
    ]
}

/// Register bolt classnames into a foundation and return the ordered rows
/// actually registered. Fails closed: unknown rows never register (the
/// host remainder covers movers/projectiles). Mirrors
/// `register_missionpack_projectiles` in `q2_missionpack_ai`.
pub fn register_bolts<H: crate::q2_runtime::Q2Host>(
    foundation: &mut crate::q2_runtime::Q2Foundation<H>,
) -> Vec<(&'static str, &'static str, &'static str, &'static str)> {
    let rows = live_bolt_registrations();
    for (classname, _, _, _) in &rows {
        foundation.register_classname(classname);
    }
    rows
}

/// `Q2MissionPackBolts::register(game)` (`bolts.ts`): binds the source
/// callback definitions (`game.sourceCallbacks.register(this.callbacks)`).
/// Think/touch names bind to themselves (checkpoint identity pattern) and
/// each trajectory touch projects through `projectSteering`
/// ([`trajectory_project`]); the named functions are host-scheduled.
pub fn register_bolt_callbacks<H: crate::q2_runtime::Q2Host>(
    foundation: &mut crate::q2_runtime::Q2Foundation<H>,
) -> Result<(), String> {
    let think: Vec<(&str, &str)> = BOLT_CALLBACK_THINK
        .iter()
        .map(|name| (*name, *name))
        .collect();
    foundation.register_callbacks(crate::q2_callbacks::CallbackFamily::Think, &think)?;
    let touch: Vec<(&str, &str)> = BOLT_CALLBACK_TOUCH
        .iter()
        .map(|name| (*name, *name))
        .collect();
    foundation.register_callbacks(crate::q2_callbacks::CallbackFamily::Touch, &touch)?;
    for touch_name in BOLT_CALLBACK_TRAJECTORY {
        foundation.register_trajectory(touch_name, "projectSteering")?;
    }
    Ok(())
}

/// `playerCollision()` mask (`bolts.ts`): strip the player-contents bit
/// only in rerelease for a player shooter with `playersCollide === false`
/// (`players_collide` false maps the TS `inputs.get(...) === false` leg;
/// a missing input reads as collide).
pub fn player_collision_mask(
    rerelease: bool,
    is_player: bool,
    players_collide: bool,
    mask: i32,
) -> i32 {
    if rerelease && is_player && !players_collide {
        mask & !PLAYER_COLLIDE_BIT
    } else {
        mask
    }
}

/// `initialTouch()` outcome (`bolts.ts`): the host traces shooter-origin
/// to bolt-origin; a full trace (`fraction == 1`) or a bolt with no touch
/// fires nothing. Otherwise the host moves the bolt to `new_origin`, then
/// fires its touch with the recorded contact (`other`: hit actor, or the
/// world actor when `None`; rerelease-only plane + q2 surface).
pub fn initial_touch_plan(
    rerelease: bool,
    trace: &BoltTrace,
    bolt_origin: [f64; 3],
    movedir: [f64; 3],
    has_touch: bool,
) -> Option<InitialTouch> {
    if trace.fraction == 1.0 || !has_touch {
        return None;
    }
    let new_origin = if rerelease {
        let normal = if trace.plane {
            trace.plane_normal
        } else {
            [0.0, 0.0, 0.0]
        };
        add3(trace.end, normal)
    } else {
        add3(bolt_origin, scale3(movedir, -INITIAL_TOUCH_BACKOFF))
    };
    let plane = if rerelease && trace.plane {
        Some(trace.plane_normal)
    } else {
        None
    };
    let surface = if rerelease && trace.kind == TRACE_Q2 && trace.surface {
        Some((
            trace.surface_name.clone(),
            trace.surface_flags,
            trace.surface_value,
        ))
    } else {
        None
    };
    Some(InitialTouch {
        new_origin,
        other: trace.hit,
        plane,
        surface,
    })
}

/// `ionSparks` outcome (`bolts.ts`): welding-sparks emit (count 0, color
/// `0xe4 + floor(random * 4)`) + remove.
#[derive(Clone, Debug, PartialEq)]
pub struct IonSparksPlan {
    pub effect: EffectPlan,
    pub remove: bool,
}

/// `ionSparks` think (`bolts.ts`): effect color draws one random.
pub fn ion_sparks_plan(host: &mut dyn BoltHost) -> IonSparksPlan {
    let color = 0xe4 + (host.random() * 4.0).floor() as i32;
    IonSparksPlan {
        effect: EffectPlan {
            effect: ION_SPARKS_EFFECT.to_string(),
            direction: [0.0, 0.0, 0.0],
            count: 0,
            color,
        },
        remove: true,
    }
}

/// `ionTouch` outcome (`bolts.ts`): owner/sky gates, impact noise, then
/// direct damage (MOD ripper, flags 4) + remove. A non-damageable hit
/// keeps the bolt flying (no effect, no remove).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IonTouchPlan {
    pub remove: bool,
    pub damage: Option<BoltDamage>,
    pub impact_noise: bool,
}

/// `ionTouch` (`bolts.ts`). `sky` folds `(surface.nativeFlags & 4) != 0`.
#[allow(clippy::too_many_arguments)]
pub fn ion_touch_plan(
    bolt: i32,
    target: i32,
    owner: Option<i32>,
    is_owner_touch: bool,
    sky: bool,
    can_take_damage: bool,
    plane: Option<[f64; 3]>,
    damage: f64,
    velocity: [f64; 3],
    origin: [f64; 3],
) -> IonTouchPlan {
    if is_owner_touch {
        return IonTouchPlan {
            remove: false,
            damage: None,
            impact_noise: false,
        };
    }
    if sky {
        return IonTouchPlan {
            remove: true,
            damage: None,
            impact_noise: false,
        };
    }
    if !can_take_damage {
        return IonTouchPlan {
            remove: false,
            damage: None,
            impact_noise: true,
        };
    }
    IonTouchPlan {
        remove: true,
        damage: Some(BoltDamage {
            target,
            inflictor: bolt,
            attacker: owner,
            amount: damage,
            kick: 1.0,
            direction: velocity,
            point: origin,
            normal: plane.unwrap_or([0.0, 0.0, 0.0]),
            means: MOD_RIPPER,
            flags: 4,
            weapon: Some(WEAPON_BOOMER),
        }),
        impact_noise: true,
    }
}

/// `plasmaTouch` outcome (`bolts.ts`): optional direct damage (MOD
/// phalanx, flags 0), always radius damage + `q2:plasma_explosion` +
/// remove.
#[derive(Clone, Debug, PartialEq)]
pub struct PlasmaTouchPlan {
    pub remove: bool,
    pub damage: Option<BoltDamage>,
    pub radius: Option<BoltRadiusDamage>,
    pub explosion_origin: [f64; 3],
    pub impact_noise: bool,
}

/// `plasmaTouch` (`bolts.ts`). The explosion origin is
/// `origin + velocity * -0.02` (see `grenade_effect_origin` in `q2_mines`).
#[allow(clippy::too_many_arguments)]
pub fn plasma_touch_plan(
    bolt: i32,
    target: i32,
    owner: Option<i32>,
    is_owner_touch: bool,
    sky: bool,
    can_take_damage: bool,
    plane: Option<[f64; 3]>,
    damage: f64,
    radius_damage: f64,
    damage_radius: f64,
    velocity: [f64; 3],
    origin: [f64; 3],
) -> PlasmaTouchPlan {
    let gated = is_owner_touch || sky;
    let explosion_origin = add3(origin, scale3(velocity, -0.02));
    if gated {
        return PlasmaTouchPlan {
            remove: sky,
            damage: None,
            radius: None,
            explosion_origin,
            impact_noise: false,
        };
    }
    let damage_leg = if can_take_damage {
        Some(BoltDamage {
            target,
            inflictor: bolt,
            attacker: owner,
            amount: damage,
            kick: 0.0,
            direction: velocity,
            point: origin,
            normal: plane.unwrap_or([0.0, 0.0, 0.0]),
            means: MOD_PHALANX,
            flags: 0,
            weapon: Some(WEAPON_PHALANX),
        })
    } else {
        None
    };
    PlasmaTouchPlan {
        remove: true,
        damage: damage_leg,
        radius: Some(BoltRadiusDamage {
            inflictor: bolt,
            attacker: owner,
            amount: radius_damage,
            ignore: target,
            radius: damage_radius,
            means: MOD_PHALANX,
            flags: 0,
            weapon: Some(WEAPON_PHALANX),
        }),
        explosion_origin,
        impact_noise: true,
    }
}

/// `flechetteTouch` outcome (`bolts.ts`): no impact noise; damageable
/// targets take direct damage (MOD flechette, flags 128), anything else
/// takes the `q2:flechette` effect. Always removes.
#[derive(Clone, Debug, PartialEq)]
pub struct FlechetteTouchPlan {
    pub remove: bool,
    pub damage: Option<BoltDamage>,
    pub effect: Option<EffectPlan>,
}

/// `flechetteTouch` (`bolts.ts`). Kick mirrors `damage_radius`, which is
/// where `fireFlechette` stores the kick.
#[allow(clippy::too_many_arguments)]
pub fn flechette_touch_plan(
    bolt: i32,
    target: i32,
    owner: Option<i32>,
    is_owner_touch: bool,
    sky: bool,
    can_take_damage: bool,
    plane: Option<[f64; 3]>,
    damage: f64,
    damage_radius: f64,
    velocity: [f64; 3],
    origin: [f64; 3],
) -> FlechetteTouchPlan {
    if is_owner_touch {
        return FlechetteTouchPlan {
            remove: false,
            damage: None,
            effect: None,
        };
    }
    if sky {
        return FlechetteTouchPlan {
            remove: true,
            damage: None,
            effect: None,
        };
    }
    let normal = plane.unwrap_or([0.0, 0.0, 0.0]);
    if can_take_damage {
        FlechetteTouchPlan {
            remove: true,
            damage: Some(BoltDamage {
                target,
                inflictor: bolt,
                attacker: owner,
                amount: damage,
                kick: damage_radius,
                direction: velocity,
                point: origin,
                normal,
                means: MOD_FLECHETTE,
                flags: 128,
                weapon: Some(WEAPON_ETF_RIFLE),
            }),
            effect: None,
        }
    } else {
        FlechetteTouchPlan {
            remove: true,
            damage: None,
            effect: Some(effect_plan("flechette", normal, 1, 0)),
        }
    }
}

/// One nearby candidate for the green splash loop (`greenTouch`). `is_target`
/// marks the direct hit (skipped from splash only when it takes damage),
/// `center_present` is a non-null host body read.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GreenCandidate {
    pub actor: i32,
    pub body_origin: [f64; 3],
    pub center_distance: f64,
    pub can_take_damage: bool,
    pub can_damage_ok: bool,
    pub center_present: bool,
    pub is_owner: bool,
    pub is_target: bool,
}

/// `greenTouch` outcome (`bolts.ts`): splash damage to neighbors (damage
/// >= 5 only), then direct damage (MOD defender-sphere for player owners,
/// > else blaster2) or the `q2:blaster2` effect. Always removes on a hit.
#[derive(Clone, Debug, PartialEq)]
pub struct GreenTouchPlan {
    pub splash: Vec<BoltDamage>,
    pub direct: Option<BoltDamage>,
    pub effect: Option<EffectPlan>,
    pub impact_noise: bool,
    pub remove: bool,
}

/// `greenTouch` (`bolts.ts`). The splash runs regardless of `hurt` (the
/// direct target's damageability); a positive-point splash is
/// `trunc`ed into both amount and kick. Splash MOD is 0 with the edition
/// flag (5 rerelease, 1 classic) — see `game.damage` means/flags order.
#[allow(clippy::too_many_arguments)]
pub fn green_touch_plan(
    bolt: i32,
    target: i32,
    owner: Option<i32>,
    owner_is_player: bool,
    is_owner_touch: bool,
    sky: bool,
    can_take_damage: bool,
    plane: Option<[f64; 3]>,
    damage: f64,
    rerelease: bool,
    velocity: [f64; 3],
    origin: [f64; 3],
    candidates: &[GreenCandidate],
) -> GreenTouchPlan {
    if is_owner_touch {
        return GreenTouchPlan {
            splash: Vec::new(),
            direct: None,
            effect: None,
            impact_noise: false,
            remove: false,
        };
    }
    if sky {
        return GreenTouchPlan {
            splash: Vec::new(),
            direct: None,
            effect: None,
            impact_noise: false,
            remove: true,
        };
    }
    let mut splash = Vec::new();
    if damage >= GREEN_GATE {
        for candidate in candidates {
            if candidate.is_owner
                || (can_take_damage && candidate.is_target)
                || !candidate.can_take_damage
                || !candidate.center_present
                || !candidate.can_damage_ok
            {
                continue;
            }
            let Some(points) = green_splash(damage, candidate.center_distance, rerelease) else {
                continue;
            };
            splash.push(BoltDamage {
                target: candidate.actor,
                inflictor: bolt,
                attacker: owner,
                amount: points.trunc(),
                kick: points.trunc(),
                direction: sub3(candidate.body_origin, origin),
                point: origin,
                normal: [0.0, 0.0, 0.0],
                means: 0,
                flags: green_mod(rerelease),
                weapon: None,
            });
        }
    }
    let normal = plane.unwrap_or([0.0, 0.0, 0.0]);
    let (direct, effect) = if can_take_damage {
        (
            Some(BoltDamage {
                target,
                inflictor: bolt,
                attacker: owner,
                amount: damage,
                kick: 1.0,
                direction: velocity,
                point: origin,
                normal,
                means: if owner.is_some() && owner_is_player {
                    MOD_DEFENDER_SPHERE
                } else {
                    MOD_BLASTER2
                },
                flags: 4,
                weapon: None,
            }),
            None,
        )
    } else {
        (None, Some(effect_plan("blaster2", normal, 1, 0)))
    };
    GreenTouchPlan {
        splash,
        direct,
        effect,
        impact_noise: true,
        remove: true,
    }
}

/// Tracker pain-daemon spawn (`trackerTouch` live leg): `pain daemon`
/// stamped with owner/enemy, one pain-tick damage, `now` timestamp.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrackerDaemonPlan {
    pub owner: Option<i32>,
    pub enemy: i32,
    pub damage: f64,
    pub timestamp: f64,
    pub schedule: f64,
}

/// `trackerTouch` outcome (`bolts.ts`): optional direct damage (live
/// creatures pay 0; dead creatures `damage * 4`; others `damage`), an
/// optional knock-velocity write, an optional daemon spawn, then
/// `q2:tracker_explosion` + remove. Gated hits have no explosion.
#[derive(Clone, Debug, PartialEq)]
pub struct TrackerTouchPlan {
    pub damage: Option<BoltDamage>,
    pub knock: Option<VelocityPlan>,
    pub daemon: Option<TrackerDaemonPlan>,
    pub explosion: Option<ExplodePlan>,
    pub remove: bool,
}

/// `trackerTouch` (`bolts.ts`). `sky` folds `(surface.nativeFlags & 4) != 0`.
#[allow(clippy::too_many_arguments)]
pub fn tracker_touch_plan(
    bolt: i32,
    target: i32,
    owner: Option<i32>,
    is_owner_touch: bool,
    sky: bool,
    can_take_damage: bool,
    plane: Option<[f64; 3]>,
    damage: f64,
    velocity: [f64; 3],
    origin: [f64; 3],
    is_creature: bool,
    health: f64,
    target_has_body: bool,
    target_flags: i32,
    target_velocity: [f64; 3],
    frame_seconds: f64,
    rerelease: bool,
    now: f64,
) -> TrackerTouchPlan {
    if is_owner_touch {
        return TrackerTouchPlan {
            damage: None,
            knock: None,
            daemon: None,
            explosion: None,
            remove: false,
        };
    }
    if sky {
        return TrackerTouchPlan {
            damage: None,
            knock: None,
            daemon: None,
            explosion: None,
            remove: true,
        };
    }
    let live = is_creature && health > 0.0;
    let (amount, spawns) = tracker_touch_damage(damage, is_creature, live);
    let damage_leg = if can_take_damage {
        Some(BoltDamage {
            target,
            inflictor: bolt,
            attacker: owner,
            amount,
            kick: tracker_knock_radius(damage),
            direction: velocity,
            point: origin,
            normal: plane.unwrap_or([0.0, 0.0, 0.0]),
            means: MOD_TRACKER,
            flags: 260,
            weapon: Some(WEAPON_DISINTEGRATOR),
        })
    } else {
        None
    };
    let knock = if can_take_damage && live && target_has_body && (target_flags & 3) == 0 {
        Some(velocity_plan(
            target,
            add3(target_velocity, [0.0, 0.0, 140.0]),
            false,
        ))
    } else {
        None
    };
    let daemon = if can_take_damage && spawns {
        Some(TrackerDaemonPlan {
            owner,
            enemy: target,
            damage: tracker_daemon_damage(damage, frame_seconds, rerelease),
            timestamp: now,
            schedule: if rerelease { 0.0 } else { frame_seconds },
        })
    } else {
        None
    };
    TrackerTouchPlan {
        damage: damage_leg,
        knock,
        daemon,
        explosion: Some(explode_plan(Some("tracker_explosion"))),
        remove: true,
    }
}

/// `trackerFly` outcome (`bolts.ts`): explode when the enemy is missing,
/// dead, or bodiless; else home (optional move) and reschedule.
#[derive(Clone, Debug, PartialEq)]
pub struct TrackerFlyPlan {
    pub explode: Option<ExplodePlan>,
    pub movedir: [f64; 3],
    pub velocity: [f64; 3],
    pub angles: [f64; 3],
    pub apply_move: bool,
    pub schedule: Option<f64>,
}

/// `trackerFly` (`bolts.ts`): players at origin + view height, others at
/// the bounds center (host-joined to the origin); a zero min or max
/// collapses to the origin ([`tracker_destination`]).
pub fn tracker_fly_plan(
    bolt_origin: [f64; 3],
    state: &TrackerState,
    target_origin: [f64; 3],
    bounds_min: [f64; 3],
    bounds_max: [f64; 3],
    is_player: bool,
    view_height: f64,
    enemy_alive: bool,
    body_present: bool,
    controls_trajectory: bool,
) -> TrackerFlyPlan {
    let enemy_present = state.enemy.is_some();
    if tracker_fly_step(enemy_present, enemy_alive, body_present) == TrackerFlyAction::Explode {
        return TrackerFlyPlan {
            explode: Some(explode_plan(Some("tracker_explosion"))),
            movedir: [0.0, 0.0, 0.0],
            velocity: [0.0, 0.0, 0.0],
            angles: [0.0, 0.0, 0.0],
            apply_move: false,
            schedule: None,
        };
    }
    let min = add3(target_origin, bounds_min);
    let max = add3(target_origin, bounds_max);
    let center = if len3(min) == 0.0 || len3(max) == 0.0 {
        target_origin
    } else {
        scale3(add3(min, max), 0.5)
    };
    let destination = tracker_destination(target_origin, view_height, center, is_player);
    let movedir = norm3(sub3(destination, bolt_origin));
    TrackerFlyPlan {
        explode: None,
        movedir,
        velocity: scale3(movedir, state.speed),
        angles: vector_to_angles_native(movedir),
        apply_move: !controls_trajectory,
        schedule: Some(tracker_fly_schedule()),
    }
}

/// `trackerPain` outcome (`bolts.ts`): cleared-remove, or one damage tick
/// with optional gib follow-up and player/flag side effects.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrackerPainPlan {
    pub remove: bool,
    pub clear_flag: bool,
    pub show: bool,
    pub point: [f64; 3],
    pub interval: f64,
    pub damage: Option<BoltDamage>,
    pub gib_damage: Option<f64>,
    pub player_until: Option<f64>,
    pub set_flag: bool,
    pub schedule: Option<f64>,
}

/// `trackerPain` (`bolts.ts`). `enemy_health` is `combat.health ?? 0`;
/// `gib_health` is `hooks.monster` gibHealth (`0` when no monster context;
/// host-owned, no Rust seam yet — see module header).
#[allow(clippy::too_many_arguments)]
pub fn tracker_pain_plan(
    bolt: i32,
    owner: Option<i32>,
    state: &TrackerState,
    now: f64,
    frame_seconds: f64,
    rerelease: bool,
    enemy_health: f64,
    enemy_is_player: bool,
    body_origin: [f64; 3],
    bounds_min: [f64; 3],
    bounds_max: [f64; 3],
    target_present: bool,
    bolt_live: bool,
    gib_health: f64,
) -> TrackerPainPlan {
    let expired = state.enemy.is_none()
        || tracker_pain_step(now, state.timestamp, enemy_health > 0.0) == TrackerPainAction::Remove;
    if expired {
        let show_side = target_present && !enemy_is_player;
        return TrackerPainPlan {
            remove: true,
            clear_flag: show_side,
            show: show_side,
            point: [0.0, 0.0, 0.0],
            interval: 0.0,
            damage: None,
            gib_damage: None,
            player_until: None,
            set_flag: false,
            schedule: None,
        };
    }
    let enemy = state.enemy.unwrap_or(0);
    let point = if rerelease {
        add3(body_origin, scale3(add3(bounds_min, bounds_max), 0.5))
    } else {
        body_origin
    };
    let interval = tracker_pain_interval(rerelease, frame_seconds);
    let damage_leg = BoltDamage {
        target: enemy,
        inflictor: bolt,
        attacker: owner,
        amount: state.damage,
        kick: 0.0,
        direction: [0.0, 0.0, 0.0],
        point,
        normal: [0.0, 0.0, 1.0],
        means: MOD_TRACKER,
        flags: 268,
        weapon: Some(WEAPON_DISINTEGRATOR),
    };
    if !bolt_live {
        return TrackerPainPlan {
            remove: false,
            clear_flag: false,
            show: false,
            point,
            interval,
            damage: Some(damage_leg),
            gib_damage: None,
            player_until: None,
            set_flag: false,
            schedule: None,
        };
    }
    let gib_damage = if enemy_health < 1.0 {
        Some(if gib_health == 0.0 {
            500.0
        } else {
            -gib_health
        })
    } else {
        None
    };
    let (player_until, set_flag, show_target) = if enemy_is_player {
        (Some(now + interval), false, false)
    } else if target_present {
        (None, true, true)
    } else {
        (None, false, false)
    };
    TrackerPainPlan {
        remove: false,
        clear_flag: false,
        show: show_target,
        point,
        interval,
        damage: Some(damage_leg),
        gib_damage,
        player_until,
        set_flag,
        schedule: Some(interval),
    }
}

/// One candidate scan row for the heat think loops. The host gathers
/// nearby living players with a clear `sight` (players, health > 0, owner
/// skipped). Classic reads `distance` (`Math.trunc` applied here) and
/// `dot`; rerelease recomputes delta/alignment from `origin`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HeatCandidate {
    pub index: usize,
    pub origin: [f64; 3],
    pub distance: f64,
    pub dot: f64,
}

/// `heatThink` outcome (classic): nearest player ahead (`heat_nearest_pick`
/// over truncated distances, `dot > 0.3`), steered at speed 500.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HeatThinkPlan {
    pub target: Option<usize>,
    pub movedir: [f64; 3],
    pub velocity: [f64; 3],
    pub angles: [f64; 3],
    pub apply_move: bool,
    pub schedule: f64,
}

/// `heatThink` (classic, `bolts.ts`): nearest ahead player within 1024
/// (host-filtered, `dot` precomputed by the host), steer at exactly
/// [`HEAT_SPEED`], reschedule 0.1.
pub fn heat_think_plan(
    origin: [f64; 3],
    candidates: &[HeatCandidate],
    controls_trajectory: bool,
) -> HeatThinkPlan {
    let rows: Vec<(usize, f64, f64)> = candidates
        .iter()
        .map(|c| (c.index, c.distance.trunc(), c.dot))
        .collect();
    let target = heat_nearest_pick(&rows);
    let target_origin =
        target.and_then(|t| candidates.iter().find(|c| c.index == t).map(|c| c.origin));
    let (movedir, velocity, angles) = match target_origin {
        Some(to) => {
            let movedir = norm3(sub3(to, origin));
            (
                movedir,
                scale3(movedir, heat_steer_speed()),
                vector_to_angles_native(movedir),
            )
        }
        None => ([0.0, 0.0, 0.0], [0.0, 0.0, 0.0], [0.0, 0.0, 0.0]),
    };
    HeatThinkPlan {
        target,
        movedir,
        velocity,
        angles,
        apply_move: target.is_some() && !controls_trajectory,
        schedule: HEAT_THINK_INTERVAL,
    }
}

/// Rerelease heat think pick (`heatThinkRerelease` loop, bug-compatible:
/// `delta = origin - target.origin`, so alignment measures *behind* the
/// rocket. Lower alignment wins; ties fall back to the shorter distance,
/// exactly as in TS). Returns `(index, alignment, distance)`.
pub fn heat_rerelease_acquire(
    origin: [f64; 3],
    forward: [f64; 3],
    candidates: &[HeatCandidate],
) -> Option<(usize, f64, f64)> {
    let mut acquire: Option<(usize, f64, f64)> = None;
    let mut old_dot = 1.0;
    let mut old_distance = 0.0;
    for candidate in candidates {
        let delta = sub3(origin, candidate.origin);
        let distance = len3(delta);
        let alignment = dot3(norm3(delta), forward);
        if alignment >= old_dot {
            continue;
        }
        if acquire.is_none() || alignment < old_dot || distance < old_distance {
            acquire = Some((candidate.index, alignment, distance));
            old_dot = alignment;
            old_distance = distance;
        }
    }
    acquire
}

/// Rerelease heat slerp (`heatThinkRerelease`): reverse `desired` when the
/// alignment sits in (-0.45, 0.45), then blend `movedir` toward `desired`
/// by `accel` (the near-parallel leg uses `accel` directly).
pub fn heat_rerelease_slerp(movedir: [f64; 3], desired_raw: [f64; 3], accel: f64) -> [f64; 3] {
    let mut desired = norm3(desired_raw);
    if heat_rerelease_flip(dot3(movedir, desired)) {
        desired = scale3(desired, -1.0);
    }
    let cosine = dot3(movedir, desired);
    let angle = cosine.acos();
    let sine = angle.sin();
    let (from, to) = if cosine.abs() > 0.9995 {
        (1.0 - accel, accel)
    } else {
        (
            ((1.0 - accel) * angle).sin() / sine,
            (accel * angle).sin() / sine,
        )
    };
    norm3(add3(scale3(movedir, from), scale3(desired, to)))
}

/// `heatThinkRerelease` outcome (`bolts.ts`): optional slerped steer, a
/// first-acquire sound + enemy stamp when the bolt had no enemy, an enemy
/// clear when nothing is acquired, full-speed velocity motion, and a
/// frame-clock reschedule. `set_enemy` is the acquired index only when
/// `enemy` was null (TS keeps an existing enemy unchanged).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HeatThinkRereleasePlan {
    pub set_enemy: Option<usize>,
    pub clear_enemy: bool,
    pub movedir: [f64; 3],
    pub angles: [f64; 3],
    pub velocity: [f64; 3],
    pub apply_angles: bool,
    pub apply_velocity: bool,
    pub acquire_sound: bool,
    pub schedule: f64,
}

/// `heatThinkRerelease` (`bolts.ts`). `had_enemy` is `enemy !== null`
/// before the tick; `frame_seconds` is the rerelease cadence.
pub fn heat_think_rerelease_plan(
    origin: [f64; 3],
    angles: [f64; 3],
    movedir: [f64; 3],
    speed: f64,
    accel: f64,
    had_enemy: bool,
    candidates: &[HeatCandidate],
    controls_trajectory: bool,
    frame_seconds: f64,
) -> HeatThinkRereleasePlan {
    let forward = angle_forward_native(angles);
    let acquired = heat_rerelease_acquire(origin, forward, candidates);
    let mut new_movedir = movedir;
    let mut new_angles = vector_to_angles_native(movedir);
    let mut acquire_sound = false;
    if let Some((index, _, _)) = acquired {
        if let Some(target_origin) = candidates
            .iter()
            .find(|c| c.index == index)
            .map(|c| c.origin)
        {
            if !controls_trajectory {
                new_movedir = heat_rerelease_slerp(new_movedir, sub3(target_origin, origin), accel);
            }
        }
        if !had_enemy {
            acquire_sound = true;
        }
    }
    if acquired.is_some() {
        new_angles = vector_to_angles_native(new_movedir);
    }
    HeatThinkRereleasePlan {
        set_enemy: if acquired.is_some() && !had_enemy {
            acquired.map(|(index, _, _)| index)
        } else {
            None
        },
        clear_enemy: acquired.is_none(),
        movedir: new_movedir,
        angles: new_angles,
        velocity: scale3(new_movedir, speed),
        apply_angles: acquired.is_some() && !controls_trajectory,
        apply_velocity: !controls_trajectory,
        acquire_sound,
        schedule: frame_seconds,
    }
}

/// `fireIonRipper` outcome (`bolts.ts`): spawn, fields, sparks schedule,
/// publish (loop sound + behavior), dodge leg, initial touch.
#[derive(Clone, Debug, PartialEq)]
pub struct IonFirePlan {
    pub spawn: ProjectileSpawn,
    pub damage: f64,
    pub damage_radius: f64,
    pub render_flags: i32,
    pub touch: &'static str,
    pub spark_schedule: f64,
    pub spark_think: &'static str,
    pub publish: PublishPlan,
    pub dodge: Option<BoltDodge>,
    pub initial_touch: bool,
}

/// `fireIonRipper` (`bolts.ts`): `wall-bounce` motion, render flag 8,
/// radius 100, sparks at 3.0, `misc/lasfly.wav` + boomer/bolt behavior.
pub fn fire_ion_ripper_plan(
    shooter: i32,
    start: [f64; 3],
    direction: [f64; 3],
    damage: f64,
    speed: f64,
    effects: i32,
    rerelease: bool,
) -> IonFirePlan {
    let movedir = norm3(direction);
    IonFirePlan {
        spawn: projectile_spawn(
            ION_CLASSNAME,
            shooter,
            start,
            movedir,
            speed,
            bolt_model(ION_CLASSNAME).unwrap_or(""),
            ION_MOTION,
            effects,
            rerelease,
        ),
        damage,
        damage_radius: ION_RADIUS,
        render_flags: BOLT_RENDER_FLAGS,
        touch: ION_TOUCH_NAME,
        spark_schedule: ION_SPARKS_SCHEDULE,
        spark_think: ION_SPARKS_THINK,
        publish: publish_plan(
            ION_MOTION,
            Some(ION_SOUND),
            Some(WEAPON_BOOMER),
            Some(ROLE_BOLT),
        ),
        dodge: Some(BoltDodge {
            shooter,
            start,
            direction: movedir,
            speed,
        }),
        initial_touch: true,
    }
}

/// `fireBlaster` base-delegate call record (`Q2Ballistics::fireBlaster`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BaseBlasterCall {
    pub shooter: i32,
    pub start: [f64; 3],
    pub direction: [f64; 3],
    pub damage: f64,
    pub speed: f64,
    pub effects: i32,
    pub hyper: bool,
    pub means_of_death: i32,
}

/// `fireBlueBlaster` outcome (`bolts.ts`): base `fireBlaster` (non-hyper,
/// edition flash MOD) plus model swap + show when the bolt is live.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BlueBlasterPlan {
    pub base: BaseBlasterCall,
    pub swap_model: &'static str,
    pub show_if_live: bool,
}

/// `fireBlueBlaster` (`bolts.ts`). `direction` stays raw: base normalizes
/// classic only (base-owned).
pub fn fire_blue_blaster_plan(
    shooter: i32,
    start: [f64; 3],
    direction: [f64; 3],
    damage: f64,
    speed: f64,
    effects: i32,
    rerelease: bool,
) -> BlueBlasterPlan {
    BlueBlasterPlan {
        base: BaseBlasterCall {
            shooter,
            start,
            direction,
            damage,
            speed,
            effects,
            hyper: false,
            means_of_death: blue_blaster_flash(rerelease),
        },
        swap_model: BLASER_MODEL,
        show_if_live: true,
    }
}

/// `fireRocket` base-delegate call record (`Q2Ballistics::fireRocket`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BaseRocketCall {
    pub shooter: i32,
    pub start: [f64; 3],
    pub direction: [f64; 3],
    pub damage: f64,
    pub speed: f64,
    pub radius: f64,
    pub radius_damage: f64,
}

/// `fireHeatRocket` outcome (`bolts.ts`): base `fireRocket` stamped live
/// with accel / speed / movedir (raw direction) + a heat think schedule.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HeatRocketPlan {
    pub base: BaseRocketCall,
    pub accel: f64,
    pub speed: f64,
    pub movedir: [f64; 3],
    pub think: &'static str,
    pub schedule: f64,
}

/// `fireHeatRocket` (`bolts.ts`): `turn_fraction` defaults to 0.075
/// (default applied by the caller); rerelease schedules the rerelease
/// think on the frame clock, classic the classic think at 0.1.
pub fn fire_heat_rocket_plan(
    shooter: i32,
    start: [f64; 3],
    direction: [f64; 3],
    damage: f64,
    speed: f64,
    radius: f64,
    radius_damage: f64,
    turn_fraction: f64,
    rerelease: bool,
    frame_seconds: f64,
) -> HeatRocketPlan {
    let (think, schedule) = if rerelease {
        (HEAT_THINK_RERELEASE_NAME, frame_seconds)
    } else {
        (HEAT_THINK_NAME, HEAT_THINK_INTERVAL)
    };
    HeatRocketPlan {
        base: BaseRocketCall {
            shooter,
            start,
            direction,
            damage,
            speed,
            radius,
            radius_damage,
        },
        accel: turn_fraction,
        speed,
        movedir: direction,
        think,
        schedule,
    }
}

/// `firePlasma` outcome (`bolts.ts`): spawn, fields, free lifetime,
/// publish (loop sound + behavior), dodge leg. `direction` stays raw.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlasmaFirePlan {
    pub spawn: ProjectileSpawn,
    pub damage: f64,
    pub damage_radius: f64,
    pub radius_damage: f64,
    pub touch: &'static str,
    pub lifetime: f64,
    pub lifetime_think: &'static str,
    pub publish: PublishPlan,
    pub dodge: Option<BoltDodge>,
    pub initial_touch: bool,
}

/// `firePlasma` (`bolts.ts`): `fly-missile`, photon sprite, effects
/// `0x1000000 | 0x2000`, `weapons/rockfly.wav` + phalanx/plasma behavior.
pub fn fire_plasma_plan(
    shooter: i32,
    start: [f64; 3],
    direction: [f64; 3],
    damage: f64,
    speed: f64,
    radius: f64,
    radius_damage: f64,
    rerelease: bool,
) -> PlasmaFirePlan {
    PlasmaFirePlan {
        spawn: projectile_spawn(
            PLASMA_CLASSNAME,
            shooter,
            start,
            direction,
            speed,
            bolt_model(PLASMA_CLASSNAME).unwrap_or(""),
            BOLT_MOTION,
            PLASMA_EFFECTS,
            rerelease,
        ),
        damage,
        damage_radius: radius,
        radius_damage,
        touch: PLASMA_TOUCH_NAME,
        lifetime: bolt_lifetime(speed),
        lifetime_think: FREE_PROJECTILE_THINK,
        publish: publish_plan(
            BOLT_MOTION,
            Some(PLASMA_SOUND),
            Some(WEAPON_PHALANX),
            Some(ROLE_PLASMA),
        ),
        dodge: Some(BoltDodge {
            shooter,
            start,
            direction,
            speed,
        }),
        initial_touch: false,
    }
}

/// `fireFlechette` outcome (`bolts.ts`): spawn, fields, free lifetime,
/// publish (behavior, no sound), then rerelease-initial-touch or the
/// classic dodge leg (exactly one).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlechetteFirePlan {
    pub spawn: ProjectileSpawn,
    pub damage: f64,
    pub damage_radius: f64,
    pub render_flags: i32,
    pub touch: &'static str,
    pub lifetime: f64,
    pub lifetime_think: &'static str,
    pub publish: PublishPlan,
    pub dodge: Option<BoltDodge>,
    pub initial_touch: bool,
}

/// `fireFlechette` (`bolts.ts`): normalized direction, render flag 8,
/// kick stored in `damage_radius`, empty sound with ETF-rifle/nail
/// behavior; rerelease takes `initialTouch`, classic takes `checkDodge`.
pub fn fire_flechette_plan(
    shooter: i32,
    start: [f64; 3],
    direction: [f64; 3],
    damage: f64,
    speed: f64,
    kick: f64,
    rerelease: bool,
) -> FlechetteFirePlan {
    let movedir = norm3(direction);
    FlechetteFirePlan {
        spawn: projectile_spawn(
            FLECHETTE_CLASSNAME,
            shooter,
            start,
            movedir,
            speed,
            bolt_model(FLECHETTE_CLASSNAME).unwrap_or(""),
            BOLT_MOTION,
            FLECHETTE_EFFECTS,
            rerelease,
        ),
        damage,
        damage_radius: kick,
        render_flags: BOLT_RENDER_FLAGS,
        touch: FLECHETTE_TOUCH_NAME,
        lifetime: bolt_lifetime(speed),
        lifetime_think: FREE_PROJECTILE_THINK,
        publish: publish_plan(BOLT_MOTION, None, Some(WEAPON_ETF_RIFLE), Some(ROLE_NAIL)),
        dodge: if rerelease {
            None
        } else {
            Some(BoltDodge {
                shooter,
                start,
                direction: movedir,
                speed,
            })
        },
        initial_touch: rerelease,
    }
}

/// `fireBlaster2` outcome (`bolts.ts`): spawn, fields, free lifetime,
/// silent publish (solid/motion/show only), dodge leg, initial touch.
/// `skin`/`model_scale` are the rerelease-only stamps; `spawn.model`
/// carries the final stamped model (laser rerelease, laser2 classic).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Blaster2FirePlan {
    pub spawn: ProjectileSpawn,
    pub damage: f64,
    pub damage_radius: f64,
    pub skin: Option<i32>,
    pub model_scale: Option<f64>,
    pub touch: &'static str,
    pub lifetime: f64,
    pub lifetime_think: &'static str,
    pub publish: PublishPlan,
    pub dodge: Option<BoltDodge>,
    pub initial_touch: bool,
}

/// `fireBlaster2` (`bolts.ts`): normalized direction, effects boosted by
/// `0x4000000` when nonzero, radius 128, free after 2.0.
pub fn fire_blaster2_plan(
    shooter: i32,
    start: [f64; 3],
    direction: [f64; 3],
    damage: f64,
    speed: f64,
    effects: i32,
    rerelease: bool,
) -> Blaster2FirePlan {
    let movedir = norm3(direction);
    let boosted = effects | (if effects == 0 { 0 } else { BLASTER2_BOOST });
    Blaster2FirePlan {
        spawn: projectile_spawn(
            BLASTER2_CLASSNAME,
            shooter,
            start,
            movedir,
            speed,
            if rerelease {
                LASER_MODEL
            } else {
                bolt_model(BLASTER2_CLASSNAME).unwrap_or("")
            },
            BOLT_MOTION,
            boosted,
            rerelease,
        ),
        damage,
        damage_radius: BLASTER2_RADIUS,
        skin: if rerelease { Some(2) } else { None },
        model_scale: if rerelease { Some(2.5) } else { None },
        touch: BLASTER2_TOUCH_NAME,
        lifetime: 2.0,
        lifetime_think: FREE_PROJECTILE_THINK,
        publish: publish_plan(BOLT_MOTION, None, None, None),
        dodge: Some(BoltDodge {
            shooter,
            start,
            direction: movedir,
            speed,
        }),
        initial_touch: true,
    }
}

/// `fireTracker` outcome (`bolts.ts`): spawn, fields, latched (<0.1 fly>)
/// or unlatched (10.0 free) schedule, publish, dodge leg, initial touch.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrackerFirePlan {
    pub spawn: ProjectileSpawn,
    pub damage: f64,
    pub enemy: Option<i32>,
    pub touch: &'static str,
    pub schedule: f64,
    pub schedule_think: &'static str,
    pub publish: PublishPlan,
    pub dodge: Option<BoltDodge>,
    pub initial_touch: bool,
}

/// `fireTracker` (`bolts.ts`): normalized direction, effects `0x4000000`,
/// `weapons/disrupt.wav` + disintegrator/energy behavior.
pub fn fire_tracker_plan(
    shooter: i32,
    start: [f64; 3],
    direction: [f64; 3],
    damage: f64,
    speed: f64,
    enemy: Option<i32>,
    rerelease: bool,
) -> TrackerFirePlan {
    let movedir = norm3(direction);
    let (schedule, schedule_think) = if enemy.is_none() {
        (TRACKER_FREE_LIFETIME, FREE_PROJECTILE_THINK)
    } else {
        (tracker_fly_schedule(), TRACKER_FLY_NAME)
    };
    TrackerFirePlan {
        spawn: projectile_spawn(
            TRACKER_CLASSNAME,
            shooter,
            start,
            movedir,
            speed,
            bolt_model(TRACKER_CLASSNAME).unwrap_or(""),
            BOLT_MOTION,
            TRACKER_EFFECTS,
            rerelease,
        ),
        damage,
        enemy,
        touch: TRACKER_TOUCH_NAME,
        schedule,
        schedule_think,
        publish: publish_plan(
            BOLT_MOTION,
            Some(TRACKER_SOUND),
            Some(WEAPON_DISINTEGRATOR),
            Some(ROLE_ENERGY),
        ),
        dodge: Some(BoltDodge {
            shooter,
            start,
            direction: movedir,
            speed,
        }),
        initial_touch: true,
    }
}

/// `fireHeatBeam` outcome (`bolts.ts`): two-leg water trace, steam leg,
/// bubble-trail beam, main beam. Host inputs: `underwater` is
/// `pointContents(start) & 56 != 0`; `water_trace` is `Some` only when
/// the first trace splits water (host-omitted falls back to first trace);
/// `water_probe_*` answer the bubble-trail probe from `pos`.
#[derive(Clone, Debug, PartialEq)]
pub struct HeatBeamPlan {
    pub end: [f64; 3],
    pub mask: i32,
    pub first_mask: i32,
    pub water: bool,
    pub water_start: [f64; 3],
    pub sparks: Option<EffectPlan>,
    pub trace_fraction: f64,
    pub trace_end: [f64; 3],
    pub normal: [f64; 3],
    pub sky: bool,
    pub sky_named: bool,
    pub actor: Option<i32>,
    pub damage_leg: Option<BoltDamage>,
    pub steam: Option<EffectPlan>,
    pub impact_noise: bool,
    pub water_end: Option<[f64; 3]>,
    pub bubble_beam: Option<BeamPlan>,
    pub main_beam: BeamPlan,
}

/// `fireHeatBeam` (`bolts.ts`). The TS `_offset` parameter is unused.
/// `actor_can_take_damage` folds the `combat.read(actor)?.canTakeDamage`
/// check on the resolved hit.
#[allow(clippy::too_many_arguments)]
pub fn heat_beam_plan(
    shooter: i32,
    start: [f64; 3],
    direction: [f64; 3],
    damage: f64,
    kick: f64,
    rerelease: bool,
    shooter_is_player: bool,
    players_collide: bool,
    underwater: bool,
    first_trace: &BoltTrace,
    water_trace: Option<&BoltTrace>,
    water_probe_contents: i32,
    water_probe_end: [f64; 3],
    actor_can_take_damage: bool,
) -> HeatBeamPlan {
    let end = heatbeam_end(start, direction);
    let mask = player_collision_mask(
        rerelease,
        shooter_is_player,
        players_collide,
        projectile_mask(rerelease),
    );
    let first_mask = mask | if underwater { 0 } else { WATER_MASK };
    let in_water = first_trace.kind != TRACE_Q1 && (first_trace.contents & WATER_MASK) != 0;
    let (water_start, sparks, trace): ([f64; 3], Option<EffectPlan>, &BoltTrace) = if in_water {
        let ws = first_trace.end;
        let sparks = if len3(sub3(start, ws)) != 0.0 {
            Some(EffectPlan {
                effect: HEATBEAM_SPARKS_EFFECT.to_string(),
                direction: if first_trace.plane {
                    first_trace.plane_normal
                } else {
                    [0.0, 0.0, 0.0]
                },
                count: 0,
                color: 0,
            })
        } else {
            None
        };
        let t = water_trace.unwrap_or(first_trace);
        (ws, sparks, t)
    } else {
        (start, None, first_trace)
    };
    let normal = if trace.plane {
        trace.plane_normal
    } else {
        [0.0, 0.0, 0.0]
    };
    let sky = if trace.kind == TRACE_Q2 {
        ((if trace.surface {
            trace.surface_flags
        } else {
            0
        }) & 4)
            != 0
    } else if trace.kind == TRACE_Q3 {
        (trace.q3_surface_flags & 4) != 0
    } else {
        false
    };
    let sky_named = trace.kind == TRACE_Q2 && trace.surface_name.starts_with("sky");
    let actor = trace.hit;
    let mut damage_leg: Option<BoltDamage> = None;
    let mut steam: Option<EffectPlan> = None;
    let mut impact_noise = false;
    let hit_can_damage = actor.is_some() && actor_can_take_damage;
    if !sky && trace.fraction < 1.0 {
        if hit_can_damage {
            damage_leg = Some(BoltDamage {
                target: actor.unwrap(),
                inflictor: shooter,
                attacker: Some(shooter),
                amount: heatbeam_damage(damage, in_water),
                kick,
                direction,
                point: trace.end,
                normal,
                means: MOD_HEATBEAM,
                flags: 4,
                weapon: Some(WEAPON_PLASMABEAM),
            });
        } else if !in_water && !sky_named {
            steam = Some(EffectPlan {
                effect: HEATBEAM_STEAM_EFFECT.to_string(),
                direction: normal,
                count: 0,
                color: 0,
            });
            impact_noise = true;
        }
    }
    let (water_end, bubble_beam) = if in_water || underwater {
        let pos = add3(trace.end, scale3(norm3(sub3(trace.end, water_start)), -2.0));
        let resolved_end = if (water_probe_contents & WATER_MASK) != 0 {
            pos
        } else {
            water_probe_end
        };
        let beam = BeamPlan {
            effect: BUBBLE_BEAM_EFFECT,
            actor: shooter,
            start: water_start,
            end: resolved_end,
            duration: 0.0,
        };
        (Some(resolved_end), Some(beam))
    } else {
        (None, None)
    };
    HeatBeamPlan {
        end,
        mask,
        first_mask,
        water: in_water,
        water_start,
        sparks,
        trace_fraction: trace.fraction,
        trace_end: trace.end,
        normal,
        sky,
        sky_named,
        actor,
        damage_leg,
        steam,
        impact_noise,
        water_end,
        bubble_beam,
        main_beam: BeamPlan {
            effect: if shooter_is_player {
                HEATBEAM_BEAM_PLAYER
            } else {
                HEATBEAM_BEAM_MONSTER
            },
            actor: shooter,
            start,
            end: trace.end,
            duration: 0.0,
        },
    }
}

// ---------------------------------------------------------------------------
// Live `BoltPlan` / `Q2MissionPackMonsterWeapons` execution backed by
// `Q2BallisticsLive` / `Q2Foundation` seams: wires entity creation, 0.1s
// `tracker_fly` scheduling, `tracker_pain_daemon_think` `gib_health` checks,
// `check_dodge`, and `player_noise_for_actor`.
// ---------------------------------------------------------------------------

/// Live host seam executing missionpack `BoltPlan`s against `Q2Foundation`
/// and `Q2BallisticsLive`.
pub trait BoltLiveHost {
    fn now(&self) -> f64;
    fn frame_seconds(&self) -> f64;
    fn rerelease(&self) -> bool;
    /// Spawn a projectile entity from `ProjectileSpawn` and return its actor id.
    fn spawn_projectile(&mut self, spawn: &ProjectileSpawn, touch: Option<&str>) -> i32;
    /// Spawn a non-solid pain-daemon entity (`"pain daemon"`) and return its actor id.
    fn spawn_pain_daemon(&mut self, owner: i32, enemy: i32, damage: f64, timestamp: f64) -> i32;
    /// Schedule `think` on `entity` after `delay_seconds`.
    fn schedule(&mut self, entity: i32, delay_seconds: f64, think: &str);
    /// Remove `entity` from the world.
    fn remove(&mut self, entity: i32);
    /// Update `entity` velocity and angles (for homing `tracker_fly`).
    fn set_velocity_and_angles(&mut self, entity: i32, velocity: [f64; 3], angles: [f64; 3]);
    /// Set or clear an effect flag bit on `entity` (e.g. `TRACKER_PAIN_FLAG`).
    fn set_effect_bit(&mut self, entity: i32, bit: i32, enabled: bool);
    /// Emit an effect (`q2:tracker_explosion`, etc.).
    fn emit_effect(&mut self, origin: [f64; 3], plan: &EffectPlan);
    /// Emit a looping or one-shot sound on `entity`.
    fn emit_sound(&mut self, entity: i32, sound: &str);
    /// Deliver direct damage (`game.damage`).
    fn apply_damage(&mut self, damage: &BoltDamage);
    /// Deliver radius damage (`game.radiusDamage`).
    fn apply_radius_damage(&mut self, radius: &BoltRadiusDamage);
    /// Invoke monster dodge check (`Q2BallisticsLive::check_dodge`).
    fn check_dodge(&mut self, dodge: &BoltDodge);
    /// Emit player impact noise (`playerNoiseForActor`).
    fn player_noise_for_actor(&mut self, shooter: i32, point: [f64; 3]);
    /// Read entity origin, health, view height, bounds center, player flag, and monster `gib_health`.
    fn entity_origin(&self, entity: i32) -> Option<[f64; 3]>;
    fn entity_health(&self, entity: i32) -> Option<f64>;
    fn entity_is_player(&self, entity: i32) -> bool;
    fn entity_view_height(&self, entity: i32) -> f64;
    fn entity_bounds_center(&self, entity: i32) -> [f64; 3];
    fn monster_gib_health(&self, entity: i32) -> f64;
    /// Perform a world/entity trace (`gi.trace`) for hitscan/beam weapons such as `fire_heat_beam`.
    fn trace(&self, start: [f64; 3], end: [f64; 3], ignore: i32, mask: i32) -> BoltTrace {
        let _ = (start, ignore, mask);
        BoltTrace {
            fraction: 1.0,
            end,
            contents: 0,
            kind: TRACE_Q2,
            hit: None,
            plane: false,
            plane_normal: [0.0; 3],
            surface: false,
            surface_name: String::new(),
            surface_flags: 0,
            surface_value: 0,
            q3_surface_flags: 0,
        }
    }
    /// Whether `entity` can take damage (`takedamage != 0`).
    fn entity_can_take_damage(&self, entity: i32) -> bool {
        self.entity_health(entity).is_some_and(|h| h > 0.0)
    }
    /// Read point contents (`gi.pointcontents`) for underwater/water-surface beam checks.
    fn point_contents(&self, _point: [f64; 3]) -> i32 {
        0
    }
    /// Emit a heat beam visual.
    fn emit_beam(&mut self, beam: &BeamPlan);
}

/// Active tracker projectile runtime record (`tracker_fly`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LiveTrackerBolt {
    pub entity: i32,
    pub owner: i32,
    pub enemy: Option<i32>,
    pub speed: f64,
    pub damage: f64,
}

/// Active tracker pain-daemon record (`tracker_pain_daemon_think`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LiveTrackerPainDaemon {
    pub entity: i32,
    pub owner: i32,
    pub enemy: i32,
    pub damage: f64,
    pub timestamp: f64,
}

/// Live executor for `Q2MissionPackBolts` implementing
/// [`crate::q2_missionpack_weapons::Q2MissionPackMonsterWeapons`].
pub struct Q2MissionPackBoltsLive<H: BoltLiveHost> {
    pub host: H,
    pub trackers: std::collections::HashMap<i32, LiveTrackerBolt>,
    pub pain_daemons: std::collections::HashMap<i32, LiveTrackerPainDaemon>,
}

impl<H: BoltLiveHost> Q2MissionPackBoltsLive<H> {
    pub fn new(host: H) -> Self {
        Self {
            host,
            trackers: std::collections::HashMap::new(),
            pain_daemons: std::collections::HashMap::new(),
        }
    }

    fn execute_dodge(&mut self, dodge: Option<BoltDodge>) {
        if let Some(d) = dodge {
            self.host.check_dodge(&d);
        }
    }

    /// Execute `tracker_fly` (`g_newweap.c:tracker_fly`): homes toward the
    /// tracked target every `0.1s` (`tracker_fly_schedule()`), or explodes
    /// when the target dies or vanishes.
    pub fn tracker_fly_think(&mut self, bolt_id: i32) -> TrackerFlyAction {
        let Some(bolt) = self.trackers.get(&bolt_id).copied() else {
            return TrackerFlyAction::Explode;
        };
        let bolt_origin = self.host.entity_origin(bolt_id);
        let enemy_id = bolt.enemy;
        let enemy_health = enemy_id.and_then(|e| self.host.entity_health(e));
        let enemy_origin = enemy_id.and_then(|e| self.host.entity_origin(e));
        let action = tracker_fly_step(
            enemy_id.is_some() && enemy_origin.is_some(),
            enemy_health.is_some_and(|h| h > 0.0),
            bolt_origin.is_some(),
        );
        match action {
            TrackerFlyAction::Explode => {
                if let Some(origin) = bolt_origin {
                    self.host.emit_effect(
                        origin,
                        &EffectPlan {
                            effect: TRACKER_EXPLOSION_EFFECT.to_string(),
                            direction: [0.0, 0.0, 0.0],
                            count: 0,
                            color: 0,
                        },
                    );
                }
                self.trackers.remove(&bolt_id);
                self.host.remove(bolt_id);
            }
            TrackerFlyAction::Home => {
                let origin = bolt_origin.unwrap_or([0.0; 3]);
                let enemy = enemy_id.unwrap();
                let dest = tracker_destination(
                    enemy_origin.unwrap_or([0.0; 3]),
                    self.host.entity_view_height(enemy),
                    self.host.entity_bounds_center(enemy),
                    self.host.entity_is_player(enemy),
                );
                let dir = norm3(sub3(dest, origin));
                let vel = scale3(dir, bolt.speed);
                let angles = vector_to_angles_native(dir);
                self.host.set_velocity_and_angles(bolt_id, vel, angles);
                self.host
                    .schedule(bolt_id, tracker_fly_schedule(), TRACKER_FLY_NAME);
            }
        }
        action
    }

    /// Spawn a tracker pain daemon on live-creature impact (`tracker_touch`).
    pub fn spawn_tracker_pain_daemon(
        &mut self,
        owner: i32,
        enemy: i32,
        damage: f64,
        impact_point: [f64; 3],
    ) -> i32 {
        let now = self.host.now();
        let id = self.host.spawn_pain_daemon(owner, enemy, damage, now);
        self.pain_daemons.insert(
            id,
            LiveTrackerPainDaemon {
                entity: id,
                owner,
                enemy,
                damage,
                timestamp: now,
            },
        );
        if self.host.entity_is_player(owner) {
            self.host.player_noise_for_actor(owner, impact_point);
        }
        let interval = tracker_pain_interval(self.host.rerelease(), self.host.frame_seconds());
        self.host.schedule(id, interval, TRACKER_PAIN_THINK);
        id
    }

    /// Execute `tracker_pain_daemon_think` (`g_newweap.c`): deals periodic
    /// tracker pain damage, triggers monster `gib_health` overkill when target
    /// drops below 1 HP, and clears `TRACKER_PAIN_FLAG` on completion.
    pub fn tracker_pain_daemon_think(&mut self, daemon_id: i32) -> TrackerPainAction {
        let Some(daemon) = self.pain_daemons.get(&daemon_id).copied() else {
            return TrackerPainAction::Remove;
        };
        let now = self.host.now();
        let enemy_health = self.host.entity_health(daemon.enemy);
        let enemy_alive = enemy_health.is_some_and(|h| h > 0.0);
        let action = tracker_pain_step(now, daemon.timestamp, enemy_alive);
        if action == TrackerPainAction::Remove {
            self.host
                .set_effect_bit(daemon.enemy, TRACKER_PAIN_FLAG, false);
            self.pain_daemons.remove(&daemon_id);
            self.host.remove(daemon_id);
            return TrackerPainAction::Remove;
        }
        let rerelease = self.host.rerelease();
        let frame_seconds = self.host.frame_seconds();
        let interval = tracker_pain_interval(rerelease, frame_seconds);
        let tick_damage = tracker_pain_damage(daemon.damage, frame_seconds, rerelease);
        let point = self
            .host
            .entity_origin(daemon.enemy)
            .unwrap_or([0.0, 0.0, 0.0]);
        self.host.apply_damage(&BoltDamage {
            target: daemon.enemy,
            inflictor: daemon_id,
            attacker: Some(daemon.owner),
            amount: tick_damage,
            kick: 0.0,
            direction: [0.0, 0.0, 0.0],
            point,
            normal: [0.0, 0.0, 1.0],
            means: MOD_TRACKER,
            flags: 8,
            weapon: Some(WEAPON_DISINTEGRATOR),
        });
        let post_health = self.host.entity_health(daemon.enemy).unwrap_or(0.0);
        if post_health < 1.0 {
            let gib_health = self.host.monster_gib_health(daemon.enemy);
            let overkill = if gib_health == 0.0 {
                500.0
            } else {
                -gib_health
            };
            self.host.apply_damage(&BoltDamage {
                target: daemon.enemy,
                inflictor: daemon_id,
                attacker: Some(daemon.owner),
                amount: overkill,
                kick: 0.0,
                direction: [0.0, 0.0, 0.0],
                point,
                normal: [0.0, 0.0, 1.0],
                means: MOD_TRACKER,
                flags: 8,
                weapon: Some(WEAPON_DISINTEGRATOR),
            });
            self.host
                .set_effect_bit(daemon.enemy, TRACKER_PAIN_FLAG, false);
            self.pain_daemons.remove(&daemon_id);
            self.host.remove(daemon_id);
            return TrackerPainAction::Damage;
        }
        if !self.host.entity_is_player(daemon.enemy) {
            self.host
                .set_effect_bit(daemon.enemy, TRACKER_PAIN_FLAG, true);
        }
        self.host.schedule(daemon_id, interval, TRACKER_PAIN_THINK);
        TrackerPainAction::Damage
    }
}

impl<H: BoltLiveHost> crate::q2_missionpack_weapons::Q2MissionPackMonsterWeapons
    for Q2MissionPackBoltsLive<H>
{
    fn fire_ion_ripper(
        &mut self,
        self_actor: crate::q2_missionpack_state::ActorId,
        _game: &crate::q2_missionpack_state::Q2GameServices,
        start: crate::q2_missionpack_state::Vec3,
        direction: crate::q2_missionpack_state::Vec3,
        damage: f64,
        speed: f64,
        effects: i32,
    ) -> crate::q2_missionpack_state::Q2Entity {
        let plan = fire_ion_ripper_plan(
            self_actor.0,
            start,
            direction,
            damage,
            speed,
            effects,
            self.host.rerelease(),
        );
        let id = self.host.spawn_projectile(&plan.spawn, Some(plan.touch));
        if let Some(snd) = plan.publish.sound {
            self.host.emit_sound(id, snd);
        }
        self.host
            .schedule(id, plan.spark_schedule, plan.spark_think);
        self.execute_dodge(plan.dodge);
        crate::q2_missionpack_state::Q2Entity {
            actor: (id, 0),
            classname: plan.spawn.classname.to_string(),
        }
    }

    fn fire_blue_blaster(
        &mut self,
        self_actor: crate::q2_missionpack_state::ActorId,
        _game: &crate::q2_missionpack_state::Q2GameServices,
        start: crate::q2_missionpack_state::Vec3,
        direction: crate::q2_missionpack_state::Vec3,
        damage: f64,
        speed: f64,
        effects: i32,
    ) -> crate::q2_missionpack_state::Q2Entity {
        let plan = fire_blue_blaster_plan(
            self_actor.0,
            start,
            direction,
            damage,
            speed,
            effects,
            self.host.rerelease(),
        );
        let spawn = projectile_spawn(
            BLASTER2_CLASSNAME,
            self_actor.0,
            start,
            norm3(direction),
            speed,
            plan.swap_model,
            BOLT_MOTION,
            effects,
            self.host.rerelease(),
        );
        let id = self
            .host
            .spawn_projectile(&spawn, Some(BLASTER2_TOUCH_NAME));
        self.host.schedule(id, 2.0, FREE_PROJECTILE_THINK);
        self.execute_dodge(Some(BoltDodge {
            shooter: self_actor.0,
            start,
            direction: spawn.movedir,
            speed,
        }));
        crate::q2_missionpack_state::Q2Entity {
            actor: (id, 0),
            classname: spawn.classname.to_string(),
        }
    }

    fn fire_heat_rocket(
        &mut self,
        self_actor: crate::q2_missionpack_state::ActorId,
        _game: &crate::q2_missionpack_state::Q2GameServices,
        start: crate::q2_missionpack_state::Vec3,
        direction: crate::q2_missionpack_state::Vec3,
        damage: f64,
        speed: f64,
        radius: f64,
        radius_damage: f64,
        turn_fraction: f64,
    ) -> crate::q2_missionpack_state::Q2Entity {
        let plan = fire_heat_rocket_plan(
            self_actor.0,
            start,
            direction,
            damage,
            speed,
            radius,
            radius_damage,
            turn_fraction,
            self.host.rerelease(),
            self.host.frame_seconds(),
        );
        let spawn = projectile_spawn(
            ROCKET_CLASSNAME,
            self_actor.0,
            start,
            norm3(direction),
            speed,
            ROCKET_MODEL,
            BOLT_MOTION,
            ROCKET_EFFECTS,
            self.host.rerelease(),
        );
        let id = self.host.spawn_projectile(&spawn, Some("rocket_touch"));
        self.host.schedule(id, plan.schedule, plan.think);
        self.execute_dodge(Some(BoltDodge {
            shooter: self_actor.0,
            start,
            direction: spawn.movedir,
            speed,
        }));
        crate::q2_missionpack_state::Q2Entity {
            actor: (id, 0),
            classname: ROCKET_CLASSNAME.to_string(),
        }
    }

    fn fire_plasma(
        &mut self,
        self_actor: crate::q2_missionpack_state::ActorId,
        _game: &crate::q2_missionpack_state::Q2GameServices,
        start: crate::q2_missionpack_state::Vec3,
        direction: crate::q2_missionpack_state::Vec3,
        damage: f64,
        speed: f64,
        radius: f64,
        radius_damage: f64,
    ) -> crate::q2_missionpack_state::Q2Entity {
        let plan = fire_plasma_plan(
            self_actor.0,
            start,
            direction,
            damage,
            speed,
            radius,
            radius_damage,
            self.host.rerelease(),
        );
        let id = self.host.spawn_projectile(&plan.spawn, Some(plan.touch));
        if let Some(snd) = plan.publish.sound {
            self.host.emit_sound(id, snd);
        }
        self.host.schedule(id, plan.lifetime, plan.lifetime_think);
        self.execute_dodge(plan.dodge);
        crate::q2_missionpack_state::Q2Entity {
            actor: (id, 0),
            classname: plan.spawn.classname.to_string(),
        }
    }

    fn fire_blaster2(
        &mut self,
        self_actor: crate::q2_missionpack_state::ActorId,
        _game: &crate::q2_missionpack_state::Q2GameServices,
        start: crate::q2_missionpack_state::Vec3,
        direction: crate::q2_missionpack_state::Vec3,
        damage: f64,
        speed: f64,
        effects: i32,
    ) -> crate::q2_missionpack_state::Q2Entity {
        let plan = fire_blaster2_plan(
            self_actor.0,
            start,
            direction,
            damage,
            speed,
            effects,
            self.host.rerelease(),
        );
        let id = self.host.spawn_projectile(&plan.spawn, Some(plan.touch));
        self.host.schedule(id, plan.lifetime, plan.lifetime_think);
        self.execute_dodge(plan.dodge);
        crate::q2_missionpack_state::Q2Entity {
            actor: (id, 0),
            classname: plan.spawn.classname.to_string(),
        }
    }

    fn fire_tracker(
        &mut self,
        self_actor: crate::q2_missionpack_state::ActorId,
        _game: &crate::q2_missionpack_state::Q2GameServices,
        start: crate::q2_missionpack_state::Vec3,
        direction: crate::q2_missionpack_state::Vec3,
        damage: f64,
        speed: f64,
        enemy: Option<crate::q2_missionpack_state::ActorId>,
    ) -> crate::q2_missionpack_state::Q2Entity {
        let plan = fire_tracker_plan(
            self_actor.0,
            start,
            direction,
            damage,
            speed,
            enemy.map(|e| e.0),
            self.host.rerelease(),
        );
        let id = self.host.spawn_projectile(&plan.spawn, Some(plan.touch));
        if let Some(snd) = plan.publish.sound {
            self.host.emit_sound(id, snd);
        }
        self.host.schedule(id, plan.schedule, plan.schedule_think);
        self.trackers.insert(
            id,
            LiveTrackerBolt {
                entity: id,
                owner: self_actor.0,
                enemy: plan.enemy,
                speed,
                damage,
            },
        );
        self.execute_dodge(plan.dodge);
        crate::q2_missionpack_state::Q2Entity {
            actor: (id, 0),
            classname: plan.spawn.classname.to_string(),
        }
    }

    fn fire_flechette(
        &mut self,
        self_actor: crate::q2_missionpack_state::ActorId,
        _game: &crate::q2_missionpack_state::Q2GameServices,
        start: crate::q2_missionpack_state::Vec3,
        direction: crate::q2_missionpack_state::Vec3,
        damage: f64,
        speed: f64,
        kick: f64,
    ) -> crate::q2_missionpack_state::Q2Entity {
        let plan = fire_flechette_plan(
            self_actor.0,
            start,
            direction,
            damage,
            speed,
            kick,
            self.host.rerelease(),
        );
        let id = self.host.spawn_projectile(&plan.spawn, Some(plan.touch));
        self.host.schedule(id, plan.lifetime, plan.lifetime_think);
        self.execute_dodge(plan.dodge);
        crate::q2_missionpack_state::Q2Entity {
            actor: (id, 0),
            classname: plan.spawn.classname.to_string(),
        }
    }

    fn fire_heat_beam(
        &mut self,
        self_actor: crate::q2_missionpack_state::ActorId,
        _game: &crate::q2_missionpack_state::Q2GameServices,
        start: crate::q2_missionpack_state::Vec3,
        direction: crate::q2_missionpack_state::Vec3,
        _offset: crate::q2_missionpack_state::Vec3,
        damage: f64,
        kick: f64,
    ) {
        let rerelease = self.host.rerelease();
        let shooter_is_player = self.host.entity_is_player(self_actor.0);
        let players_collide = true;
        let end = heatbeam_end(start, direction);
        let underwater = (self.host.point_contents(start) & WATER_MASK) != 0;
        let base_mask = player_collision_mask(
            rerelease,
            shooter_is_player,
            players_collide,
            projectile_mask(rerelease),
        );
        let first_mask = base_mask | if underwater { 0 } else { WATER_MASK };
        let first_trace = self.host.trace(start, end, self_actor.0, first_mask);
        let entered_water =
            first_trace.kind != TRACE_Q1 && (first_trace.contents & WATER_MASK) != 0;
        let water_trace = if entered_water {
            Some(
                self.host
                    .trace(first_trace.end, end, self_actor.0, base_mask),
            )
        } else {
            None
        };
        let final_trace = water_trace.as_ref().unwrap_or(&first_trace);
        let water_probe_end = final_trace.end;
        let water_probe_contents = self.host.point_contents(water_probe_end);
        let actor_can_take_damage = final_trace
            .hit
            .is_some_and(|hit_id| self.host.entity_can_take_damage(hit_id));
        let plan = heat_beam_plan(
            self_actor.0,
            start,
            direction,
            damage,
            kick,
            rerelease,
            shooter_is_player,
            players_collide,
            underwater,
            &first_trace,
            water_trace.as_ref(),
            water_probe_contents,
            water_probe_end,
            actor_can_take_damage,
        );
        if let Some(sparks) = plan.sparks {
            self.host.emit_effect(plan.water_start, &sparks);
        }
        if let Some(dmg) = plan.damage_leg {
            self.host.apply_damage(&dmg);
        }
        if let Some(steam) = plan.steam {
            self.host.emit_effect(plan.trace_end, &steam);
        }
        if plan.impact_noise && shooter_is_player {
            self.host
                .player_noise_for_actor(self_actor.0, plan.trace_end);
        }
        if let Some(bubble) = plan.bubble_beam {
            self.host.emit_beam(&bubble);
        }
        self.host.emit_beam(&plan.main_beam);
    }
}
