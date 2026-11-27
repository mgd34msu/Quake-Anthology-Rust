// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 doppleganger kernels. Pure core of
//! `src/content/q2/missionpacks/doppleganger.ts`: spawn offsets,
//! yaw quantization, retaliation sphere choice, timeouts, and the
//! `use` / `fire` / `die` decision and field-stamp cores.

use crate::q2_callbacks::CallbackFamily;
use crate::q2_live_callbacks::Q2LiveCallbacks;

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

/// Jitter target yaw spread (`random * 350`, second draw in TS).
pub const JITTER_YAW_SPREAD: f64 = 350.0;

/// Jitter target yaw: `random * 350` (second draw in TS).
pub fn jitter_yaw(random: f64) -> f64 {
    random * JITTER_YAW_SPREAD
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

/// `bodyThink` over the host, with the TS draw order: the steer leg
/// draws neither `now` nor `random`; the tolerance leg draws `now`
/// once, `random` only when the timestamp is due, and a second
/// `random` plus a second `now` only when the jitter fires.
pub fn body_think_over_host(
    state: &mut DopplegangerBodyState,
    host: &mut dyn DopplegangerHost,
    angles_y: f64,
) -> DopplegangerBodyAction {
    let yaw = quantized_yaw(angles_y);
    let action = if (state.pos1_y - yaw).abs() < YAW_TOLERANCE {
        if state.timestamp < host.now() && host.random() < JITTER_CHANCE {
            state.pos1_y = jitter_yaw(host.random());
            state.timestamp = jitter_timestamp(host.now());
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

/// Minimum distance (`> 80.0`) required to spawn a retaliation sphere (`g_rogue_newdm.cpp:176-199`).
pub const DOPPLE_RETALIATE_MIN_DISTANCE: f64 = 80.0;
/// Rerelease doppleganger base alpha (`base->s.alpha = 0.1f`, `g_rogue_newdm.cpp:263`).
pub const DOPPLE_BASE_ALPHA: f64 = 0.1;
/// Rerelease doppleganger spawn sound (`g_rogue_newdm.cpp:298`).
pub const DOPPLE_SPAWN_SOUND: &str = "medic_commander/monsterspawn1.wav";
/// Rerelease `doppleganger_die` explosion (`160` dmg, `140` radius, `MOD_DOPPLE_EXPLODE = 53`).
pub const DOPPLE_EXPLODE_DAMAGE: f64 = 160.0;
pub const DOPPLE_EXPLODE_RADIUS: f64 = 140.0;
pub const MOD_DOPPLE_EXPLODE: i32 = 53;

/// `doppleganger_die` retaliation: launch only when the enemy exists,
/// is not the team master, and `distance > 80.0`; kind by distance (>768 hunter).
pub fn dopple_die_retaliation(
    enemy_present: bool,
    distance: f64,
    enemy_is_team_master: bool,
) -> Option<&'static str> {
    if enemy_present && !enemy_is_team_master && distance > DOPPLE_RETALIATE_MIN_DISTANCE {
        Some(dopple_retaliate(distance))
    } else {
        None
    }
}

/// `doppleganger_pain`: record the attacker as the enemy.
pub fn dopple_pain(attacker: i32) -> i32 {
    attacker
}

/// Base render flags (`0x8000`).
pub const BASE_RENDER_FLAGS: i32 = 0x8000;
/// Base motion kind (`game.motion(base, "toss")`).
pub const BASE_MOTION: &str = "toss";
/// Base solid kind (`game.solid(base, "box")`).
pub const BASE_SOLID: &str = "box";
/// Base combat mass (0).
pub const BASE_MASS: f64 = 0.0;
/// Base armor kind for both channels (`{ kind: "none" }`).
pub const BASE_ARMOR_KIND: &str = "none";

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
    /// `base.renderFlags = 0x8000`.
    pub render_flags: i32,
    /// `base.damageableTarget = true`.
    pub damageable_target: bool,
    /// `base.pain` / `base.die` callback keys.
    pub pain_name: &'static str,
    pub die_name: &'static str,
    /// `game.motion` / `game.solid` kinds for the base.
    pub motion: &'static str,
    pub solid: &'static str,
    /// `game.move` velocity (`zero`).
    pub velocity: [f64; 3],
    /// Combat-create fields: mass 0, no armor, damageable, mortal,
    /// no team (`team: null`).
    pub mass: f64,
    pub armor_regular: &'static str,
    pub armor_powered: &'static str,
    pub can_take_damage: bool,
    pub invulnerable: bool,
    pub team: Option<&'static str>,
    /// Think scheduled after [`DopplegangerFireSpec::timeout`].
    pub timeout_name: &'static str,
    /// Rerelease `base->s.alpha = 0.1f`.
    pub alpha: f64,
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
        render_flags: BASE_RENDER_FLAGS,
        damageable_target: true,
        pain_name: DOPPLE_PAIN_NAMES[0],
        die_name: DOPPLE_DIE_NAMES[0],
        motion: BASE_MOTION,
        solid: BASE_SOLID,
        velocity: [0.0, 0.0, 0.0],
        mass: BASE_MASS,
        armor_regular: BASE_ARMOR_KIND,
        armor_powered: BASE_ARMOR_KIND,
        can_take_damage: true,
        invulnerable: false,
        team: None,
        timeout_name: DOPPLE_THINK_NAMES[0],
        alpha: DOPPLE_BASE_ALPHA,
    }
}

/// `use` spawn point (48 forward) ready for the clearance host checks.
pub fn dopple_use_point(origin: [f64; 3], forward: [f64; 3]) -> [f64; 3] {
    spawn_point(origin, forward)
}

// ---------------------------------------------------------------------------
// Live remainder: `callbacks` / `use` / `fire` stamping / `die`
// (`doppleganger.ts`). The host still performs, in TS order, the
// weapons-input lookup, the `findRogueSpawnPoint` /
// `checkRogueGroundSpawnPoint` traces, the inventory consume,
// `rogueSpawnGrow`, callback registration, `game.create` /
// `game.move` / `game.motion` / `game.solid` / combat create /
// `game.schedule` / `game.show`, the enemy `bodies.read`,
// `spheres.launch` plus the launched sphere's `pain` call (which
// forwards the opaque `reaction.attack` provenance verbatim), and
// `explode`. Below is the pure decision/field core of those steps.
// ---------------------------------------------------------------------------

/// Full `callbacks.think` keys: the spread `rogueSpawnCallbacks`
/// think first, then this class's timeout and body thinks.
pub const DOPPLE_CALLBACK_THINK_NAMES: &[&str] = &[
    "q2:rogue/spawngrow_think",
    "doppleganger_timeout",
    "body_think",
];
/// `use` inventory item and count (`inventory.consume(actor, id, 1)`).
pub const USE_ITEM_ID: &str = "q2:item_doppleganger";
pub const USE_ITEM_COUNT: i32 = 1;
/// `rogueSpawnGrow(game, point, 0)` size on a successful `use`.
pub const USE_SPAWN_GROW_SIZE: i32 = 0;

/// `use` angles: the current weapon-input angles when present, else
/// the owner body angles (`inputs.get(id)?.angles ?? body.angles`).
pub fn dopple_use_angles(input: Option<[f64; 3]>, body: [f64; 3]) -> [f64; 3] {
    input.unwrap_or(body)
}

/// Yaw-only native forward: `angleVectorsRule({x: 0, y: yaw, z: 0},
/// "native").forward` is `[cos(yaw), sin(yaw), 0]` in doubles.
pub fn dopple_yaw_forward(yaw_degrees: f64) -> [f64; 3] {
    let yaw = yaw_degrees * std::f64::consts::PI / 180.0;
    [yaw.cos(), yaw.sin(), 0.0]
}

/// `use` candidate handed to `findRogueSpawnPoint`: the yaw-only
/// forward and `origin + forward * 48`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DopplegangerUseCandidate {
    pub forward: [f64; 3],
    pub point: [f64; 3],
}

/// Build the `use` candidate from the owner origin and the
/// input/body angles. The host runs `findRogueSpawnPoint(point,
/// bounds, 32)`, then `checkRogueGroundSpawnPoint(found, bounds,
/// 64, -1)` ([`SPAWN_CLEARANCE`] / [`SPAWN_GROUND`] / [`SPAWN_DROP`]).
pub fn dopple_use_candidate(
    origin: [f64; 3],
    input_angles: Option<[f64; 3]>,
    body_angles: [f64; 3],
) -> DopplegangerUseCandidate {
    let forward = dopple_yaw_forward(dopple_use_angles(input_angles, body_angles)[1]);
    DopplegangerUseCandidate {
        forward,
        point: spawn_point(origin, forward),
    }
}

/// One `use` outcome, in TS check order. Every reject is the TS
/// `return false`; `Fire` is `return true` after the host runs
/// `rogueSpawnGrow(point, grow_size)` and then `fire(point, forward)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DopplegangerUseOutcome {
    /// `findRogueSpawnPoint` returned null.
    NoSpawnPoint,
    /// `checkRogueGroundSpawnPoint` failed.
    NoGround,
    /// The inventory consume of [`USE_ITEM_ID`] failed.
    NotConsumed,
    /// Grow at `point`, then fire from `point` along `forward`.
    Fire {
        point: [f64; 3],
        forward: [f64; 3],
        grow_size: i32,
    },
}

impl DopplegangerUseOutcome {
    /// The TS `use` return value.
    pub fn fired(&self) -> bool {
        matches!(self, Self::Fire { .. })
    }
}

/// `use` decision order: spawn point, then ground, then consume.
/// The host must keep the TS short-circuits: evaluate `ground_ok`
/// only when `point` is `Some`, and attempt the consume only when
/// the ground check passed.
pub fn dopple_use_outcome(
    point: Option<[f64; 3]>,
    ground_ok: bool,
    consumed: bool,
    forward: [f64; 3],
) -> DopplegangerUseOutcome {
    let Some(point) = point else {
        return DopplegangerUseOutcome::NoSpawnPoint;
    };
    if !ground_ok {
        return DopplegangerUseOutcome::NoGround;
    }
    if !consumed {
        return DopplegangerUseOutcome::NotConsumed;
    }
    DopplegangerUseOutcome::Fire {
        point,
        forward,
        grow_size: USE_SPAWN_GROW_SIZE,
    }
}

/// `fire` base angles: `vectorToAnglesRule(direction, "native")`
/// with pitch overwritten to 0, so only the wrapped yaw survives
/// (yaw 0 for a vertical direction, roll always 0).
pub fn dopple_base_angles(direction: [f64; 3]) -> [f64; 3] {
    if direction[0] == 0.0 && direction[1] == 0.0 {
        return [0.0, 0.0, 0.0];
    }
    let mut yaw = direction[1].atan2(direction[0]) * 180.0 / std::f64::consts::PI;
    if yaw < 0.0 {
        yaw += 360.0;
    }
    [0.0, yaw, 0.0]
}

/// `fire` team links between the owner, base, and body actors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DopplegangerLinks {
    /// `base.teamMaster = owner.actor.id`.
    pub base_team_master: i32,
    /// `body.teamMaster = base.actor.id`.
    pub body_team_master: i32,
    /// `base.teamChain = body.actor.id` (read by `timeout`).
    pub base_team_chain: i32,
}

/// Team links for the three actor ids created/used by `fire`.
pub fn dopple_links(owner_id: i32, base_id: i32, body_id: i32) -> DopplegangerLinks {
    DopplegangerLinks {
        base_team_master: owner_id,
        body_team_master: base_id,
        base_team_chain: body_id,
    }
}

/// Owner fields copied verbatim onto the decoy body in `fire`,
/// in TS order.
pub const BODY_COPY_FIELDS: &[&str] = &[
    "model",
    "model2",
    "model3",
    "model4",
    "frame",
    "oldFrame",
    "skin",
    "effects",
    "renderFlags",
    "scale",
];

/// The copied owner appearance ([`BODY_COPY_FIELDS`]) for the body.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DopplegangerBodyAppearance<'a> {
    pub model: &'a str,
    pub model2: &'a str,
    pub model3: &'a str,
    pub model4: &'a str,
    pub frame: i32,
    pub old_frame: i32,
    pub skin: i32,
    pub effects: i32,
    pub render_flags: i32,
    pub scale: f64,
}

/// `fire` body stamp: copied appearance and speed, moved to
/// `start + 8z` at the owner body angles, shown, and scheduled
/// after one host frame (`frameSeconds()` — not the 0.1-second
/// `bodyThink` reschedule). `body.teamMaster` is in [`dopple_links`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DopplegangerBodySpec<'a> {
    pub classname: &'static str,
    pub appearance: DopplegangerBodyAppearance<'a>,
    pub speed: f64,
    pub origin: [f64; 3],
    /// Owner body angles verbatim (not the pitch-zeroed base angles).
    pub angles: [f64; 3],
    pub first_think_delay: f64,
    pub think_name: &'static str,
}

/// Body spec for `fire(owner, game, start, direction)`.
pub fn dopple_body_spec<'a>(
    appearance: DopplegangerBodyAppearance<'a>,
    start: [f64; 3],
    owner_angles: [f64; 3],
    frame_seconds: f64,
) -> DopplegangerBodySpec<'a> {
    DopplegangerBodySpec {
        classname: DOPPLE_BODY_CLASSNAME,
        appearance,
        speed: BODY_SPEED,
        origin: body_spawn_point(start),
        angles: owner_angles,
        first_think_delay: frame_seconds,
        think_name: DOPPLE_THINK_NAMES[1],
    }
}

/// `length(subtract(enemy.origin, self.origin))` (`Math.hypot`).
pub fn dopple_enemy_distance(enemy_origin: [f64; 3], self_origin: [f64; 3]) -> f64 {
    (enemy_origin[0] - self_origin[0])
        .hypot(enemy_origin[1] - self_origin[1])
        .hypot(enemy_origin[2] - self_origin[2])
}

/// Sphere launched by `die`, plus the pain forwarded to it: the
/// host calls `spheres.launch(entity, game, kind, dopple)` and then,
/// when the sphere has a pain callback, calls it with `self` set to
/// the sphere actor, the death reaction's `attack` provenance
/// forwarded verbatim, and the attacker/damage/kick below.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DopplegangerSphereLaunch {
    pub kind: &'static str,
    /// The `dopple = true` launch flag.
    pub dopple: bool,
    /// `reaction.attacker`, forwarded verbatim (may be absent).
    pub pain_attacker: Option<i32>,
    pub pain_damage: f64,
    pub pain_kick: f64,
}

/// Full `die` outcome: the optional retaliation launch, then the
/// unconditional timeout fall-through.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DopplegangerDieOutcome {
    pub launch: Option<DopplegangerSphereLaunch>,
    pub timeout: DopplegangerTimeout,
}

/// Full `die`: launch only when the recorded enemy body reads back
/// (`enemy_origin` present) and the enemy is not the team master,
/// kind by origin distance (>768 hunter, else vengeance) with the
/// zero-damage pain forward; always fall through to [`dopple_timeout`].
pub fn dopple_die(
    enemy_origin: Option<[f64; 3]>,
    enemy_id: Option<i32>,
    team_master: Option<i32>,
    self_origin: [f64; 3],
    reaction_attacker: Option<i32>,
    body_present: bool,
) -> DopplegangerDieOutcome {
    let launch = match enemy_origin {
        Some(origin) if enemy_id.is_some() && enemy_id != team_master => {
            Some(DopplegangerSphereLaunch {
                kind: dopple_retaliate(dopple_enemy_distance(origin, self_origin)),
                dopple: true,
                pain_attacker: reaction_attacker,
                pain_damage: 0.0,
                pain_kick: 0.0,
            })
        }
        _ => None,
    };
    DopplegangerDieOutcome {
        launch,
        timeout: dopple_timeout(body_present),
    }
}

// ---------------------------------------------------------------------------
// Live layer (`Q2MissionPackDoppleganger` registration + `use` / `fire` /
// `timeout` / `pain` / `die` / `bodyThink` orchestration), following the
// sibling live pattern (`q2_missionpack_entities_live` /
// `q2_base_entities_live`): `register_*_live` over `Q2LiveCallbacks`, a
// `live_claims` / `live_group` dispatch, a stand-alone host seam with
// honest default methods, and orchestration functions that perform the
// host mutations in TS order. The kernels above stay the pure decision
// cores; the functions below only sequence them over
// [`DopplegangerLiveHost`].
//
// HOST REMAINDER: the host implements the [`DopplegangerLiveHost`] seams
// (`find_spawn_point` / `ground_spawn_ok` / `spawn_grow` may delegate to
// `crate::q2_missionpack_spawn::{find_rogue_spawn_point,
// check_rogue_ground_spawn_point, rogue_spawn_grow}` over the host's
// `Q2MonsterHost`; `launch_sphere` to the spheres `launch`; the effect
// bodies in `explode`). TS has no `touch` callback and no map-spawn
// dispatch for this class (`doppleganger` / `doppleganger_body` are
// created only by `fire`); nothing is invented for either.
// ---------------------------------------------------------------------------

/// Register this class's callbacks (TS `callbacks` getter: the spread
/// `rogueSpawnCallbacks` think, then the timeout and body thinks; pain;
/// die). Idempotent: re-registering the same names is `Ok`.
pub fn register_doppleganger_live(registry: &mut Q2LiveCallbacks) -> Result<(), String> {
    for name in DOPPLE_CALLBACK_THINK_NAMES {
        registry.register_family(CallbackFamily::Think, &[(*name, *name)])?;
    }
    for name in DOPPLE_PAIN_NAMES {
        registry.register_family(CallbackFamily::Pain, &[(*name, *name)])?;
    }
    for name in DOPPLE_DIE_NAMES {
        registry.register_family(CallbackFamily::Die, &[(*name, *name)])?;
    }
    Ok(())
}

/// Which live role a classname plays: the exploding base or its decoy
/// body. Only `fire` creates these (no map-spawn dispatch in TS).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DoppleLiveGroup {
    Base,
    Body,
}

/// Route a classname to its live role; unknown classnames return `None`.
pub fn live_group(classname: &str) -> Option<DoppleLiveGroup> {
    if classname == DOPPLE_CLASSNAME {
        Some(DoppleLiveGroup::Base)
    } else if classname == DOPPLE_BODY_CLASSNAME {
        Some(DoppleLiveGroup::Body)
    } else {
        None
    }
}

/// Whether the doppleganger live layer claims the classname at all.
pub fn live_claims(classname: &str) -> bool {
    live_group(classname).is_some()
}

/// Live callback role for the host loop (TS `think` / `pain` / `die`
/// handles). The registered `q2:rogue/spawngrow_think` belongs to the
/// rogue spawn module (`rogueSpawnCallbacks`) and returns `None` here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DoppleCallbackKind {
    Timeout,
    BodyThink,
    Pain,
    Die,
}

/// Callback role for a name, or `None` when this class does not own it.
pub fn live_callback_kind(name: &str) -> Option<DoppleCallbackKind> {
    if name == DOPPLE_THINK_NAMES[0] {
        Some(DoppleCallbackKind::Timeout)
    } else if name == DOPPLE_THINK_NAMES[1] {
        Some(DoppleCallbackKind::BodyThink)
    } else if name == DOPPLE_PAIN_NAMES[0] {
        Some(DoppleCallbackKind::Pain)
    } else if name == DOPPLE_DIE_NAMES[0] {
        Some(DoppleCallbackKind::Die)
    } else {
        None
    }
}

/// Owned owner appearance for [`DopplegangerLiveHost::owner_appearance`]:
/// the [`DopplegangerBodyAppearance`] fields the host reads off the
/// owner, owned so the borrow never crosses a host mutation.
#[derive(Clone, Debug, PartialEq)]
pub struct DopplegangerAppearanceOwned {
    pub model: String,
    pub model2: String,
    pub model3: String,
    pub model4: String,
    pub frame: i32,
    pub old_frame: i32,
    pub skin: i32,
    pub effects: i32,
    pub render_flags: i32,
    pub scale: f64,
}

impl DopplegangerAppearanceOwned {
    /// Borrowed view for the [`dopple_body_spec`] kernel.
    pub fn borrowed(&self) -> DopplegangerBodyAppearance<'_> {
        DopplegangerBodyAppearance {
            model: &self.model,
            model2: &self.model2,
            model3: &self.model3,
            model4: &self.model4,
            frame: self.frame,
            old_frame: self.old_frame,
            skin: self.skin,
            effects: self.effects,
            render_flags: self.render_flags,
            scale: self.scale,
        }
    }
}

/// Live seam for the doppleganger orchestration (`Q2GameServices`
/// subset). Mirrors `Q2GameServices` (`body` / `move` / `motion` /
/// `solid` / `combat.create` / `schedule` / `show` / `explode` /
/// `entity` / `inventory` / `bodies` / `spheres.launch`) plus the
/// weapons-input lookup and the spawn helpers. All methods default to
/// honest no-ops / fail-closed reads so in-crate hosts compile; a real
/// host overrides what it executes.
pub trait DopplegangerLiveHost: DopplegangerHost {
    /// Weapons-input angles (`weapons.inputs.get(id)?.angles`).
    fn input_angles(&self, _owner: i32) -> Option<[f64; 3]> {
        None
    }
    /// Body origin (`game.body(actor).origin`).
    fn body_origin(&self, _actor: i32) -> [f64; 3] {
        [0.0, 0.0, 0.0]
    }
    /// Body angles (`game.body(actor).angles`).
    fn body_angles(&self, _actor: i32) -> [f64; 3] {
        [0.0, 0.0, 0.0]
    }
    /// Body bounds (`game.body(actor).bounds`).
    fn body_bounds(&self, _actor: i32) -> ([f64; 3], [f64; 3]) {
        ([0.0, 0.0, 0.0], [0.0, 0.0, 0.0])
    }
    /// Body read (`game.host.bodies.read(actor).origin`): `None` when
    /// the actor has no readable body.
    fn read_body_origin(&self, _actor: i32) -> Option<[f64; 3]> {
        None
    }
    /// Entity `teamMaster` link (`entity.teamMaster`).
    fn team_master(&self, _actor: i32) -> Option<i32> {
        None
    }
    /// Entity `teamChain` link (`entity.teamChain`, the decoy body id
    /// read by `timeout`).
    fn team_chain(&self, _actor: i32) -> Option<i32> {
        None
    }
    /// Whether the actor still resolves (`game.entity(id)` presence).
    fn is_live(&self, _actor: i32) -> bool {
        true
    }
    /// Owner appearance copied onto the body by `fire`.
    fn owner_appearance(&self, _actor: i32) -> Option<DopplegangerAppearanceOwned> {
        None
    }
    /// Set entity alpha (`base->s.alpha = 0.1f`).
    fn set_alpha(&mut self, _actor: i32, _alpha: f64) {}
    /// Emit spawn sound (`medic_commander/monsterspawn1.wav`).
    fn emit_sound(&mut self, _actor: i32, _sound: &str) {}
    /// Rerelease `T_RadiusDamage(self, self->teammaster, 160, self, 140, DAMAGE_NONE, MOD_DOPPLE_EXPLODE)`.
    fn radius_damage(
        &mut self,
        _inflictor: i32,
        _attacker: Option<i32>,
        _damage: f64,
        _ignore: Option<i32>,
        _radius: f64,
        _mod_id: i32,
    ) {
    }
    /// `findRogueSpawnPoint` (`find_rogue_spawn_point`): the start
    /// point or the elevated trace end, `None` when solid.
    fn find_spawn_point(
        &self,
        _start: [f64; 3],
        _bounds: ([f64; 3], [f64; 3]),
        _max_move_up: f64,
    ) -> Option<[f64; 3]> {
        None
    }
    /// `checkRogueGroundSpawnPoint` (`check_rogue_ground_spawn_point`).
    fn ground_spawn_ok(
        &self,
        _origin: [f64; 3],
        _bounds: ([f64; 3], [f64; 3]),
        _height: f64,
        _gravity: f64,
    ) -> bool {
        false
    }
    /// Whether the launched sphere carries its pain callback
    /// (`sphere.pain?.(…)` guard in `die`).
    fn sphere_has_pain(&self, _sphere: i32) -> bool {
        false
    }
    /// Inventory consume (`inventory.consume(owner, item, count)`).
    fn consume_item(&mut self, _owner: i32, _item: &str, _count: i32) -> bool {
        false
    }
    /// `rogueSpawnGrow` (`rogue_spawn_grow`): creates the `spawngro`.
    fn spawn_grow(&mut self, _origin: [f64; 3], _size: i32) {}
    /// Entity creation (`game.create(classname)`): `None` when the
    /// host cannot create.
    fn create(&mut self, _classname: &str) -> Option<i32> {
        None
    }
    /// `game.move`: `None` leaves velocity / bounds untouched.
    fn move_entity(
        &mut self,
        _actor: i32,
        _origin: [f64; 3],
        _angles: [f64; 3],
        _velocity: Option<[f64; 3]>,
        _bounds: Option<([f64; 3], [f64; 3])>,
    ) {
    }
    /// `game.move` angles-only patch (the `bodyThink` steer leg).
    fn set_angles(&mut self, _actor: i32, _angles: [f64; 3]) {}
    /// `game.motion` kind.
    fn set_motion(&mut self, _actor: i32, _kind: &str) {}
    /// `game.solid` kind.
    fn set_solid(&mut self, _actor: i32, _solid: &str) {}
    /// `renderFlags` write.
    fn set_render_flags(&mut self, _actor: i32, _flags: i32) {}
    /// `damageableTarget` write.
    fn set_damageable_target(&mut self, _actor: i32, _damageable: bool) {}
    /// `pain` callback assignment (callback name the host stores).
    fn set_pain(&mut self, _actor: i32, _name: &str) {}
    /// `die` callback assignment (callback name the host stores).
    fn set_die(&mut self, _actor: i32, _name: &str) {}
    /// `teamMaster` write.
    fn set_team_master(&mut self, _actor: i32, _master: i32) {}
    /// `teamChain` write.
    fn set_team_chain(&mut self, _actor: i32, _chain: i32) {}
    /// `speed` write (the body yaw-steer step).
    fn set_speed(&mut self, _actor: i32, _speed: f64) {}
    /// Copy the [`DopplegangerAppearanceOwned`] fields onto the body.
    fn set_appearance(&mut self, _actor: i32, _appearance: &DopplegangerAppearanceOwned) {}
    /// Combat create (`game.host.combat.create(actor, …)`): the host
    /// stamps the [`DopplegangerFireSpec`] combat fields.
    fn create_combat(&mut self, _actor: i32, _spec: &DopplegangerFireSpec) {}
    /// `game.schedule(actor, delay, think)`.
    fn schedule(&mut self, _actor: i32, _delay: f64, _think: &str) {}
    /// `game.show(actor)`.
    fn show(&mut self, _actor: i32) {}
    /// `enemy` write (`pain`).
    fn set_enemy(&mut self, _actor: i32, _enemy: Option<i32>) {}
    /// `explode(actor, game)`.
    fn explode(&mut self, _actor: i32) {}
    /// `spheres.launch(owner, game, kind, dopple)`: the sphere actor,
    /// or `None` when the launch fails.
    fn launch_sphere(&mut self, _owner: i32, _kind: &str, _dopple: bool) -> Option<i32> {
        None
    }
    /// The launched sphere's pain call (`sphere.pain?.(sphere, game,
    /// …)`): the host forwards the death reaction's `attack`
    /// provenance verbatim with the args below.
    fn run_sphere_pain(&mut self, _sphere: i32, _attacker: Option<i32>, _damage: f64, _kick: f64) {}
}

/// `use`: find the spawn point 48 forward, ground-check it, consume
/// the item, grow, then `fire`. Each reject is the TS `return false`;
/// the TS short-circuits are preserved (ground only on a found point,
/// consume only on a passing ground check). `Err` only when the
/// trailing `fire` cannot proceed (missing owner body or creation
/// failure) — a host invariant, never a gameplay reject.
pub fn use_live(
    host: &mut dyn DopplegangerLiveHost,
    registry: &mut Q2LiveCallbacks,
    owner: i32,
) -> Result<bool, String> {
    let origin = host.body_origin(owner);
    let body_angles = host.body_angles(owner);
    let bounds = host.body_bounds(owner);
    let candidate = dopple_use_candidate(origin, host.input_angles(owner), body_angles);
    let point = host.find_spawn_point(candidate.point, bounds, SPAWN_CLEARANCE as f64);
    let ground_ok = match point {
        Some(found) => host.ground_spawn_ok(found, bounds, SPAWN_GROUND as f64, SPAWN_DROP as f64),
        None => false,
    };
    let consumed = if point.is_some() && ground_ok {
        host.consume_item(owner, USE_ITEM_ID, USE_ITEM_COUNT)
    } else {
        false
    };
    match dopple_use_outcome(point, ground_ok, consumed, candidate.forward) {
        DopplegangerUseOutcome::Fire {
            point,
            forward,
            grow_size,
        } => {
            host.spawn_grow(point, grow_size);
            fire_live(host, registry, owner, point, forward)?;
            Ok(true)
        }
        _ => Ok(false),
    }
}

/// `fire`: register the callbacks, create the base (`doppleganger`)
/// and body (`doppleganger_body`), stamp the [`dopple_fire_spec`]
/// fields in TS order, and link them. Returns the base actor.
pub fn fire_live(
    host: &mut dyn DopplegangerLiveHost,
    registry: &mut Q2LiveCallbacks,
    owner: i32,
    start: [f64; 3],
    direction: [f64; 3],
) -> Result<i32, String> {
    register_doppleganger_live(registry)?;
    let spec = dopple_fire_spec();
    let base = host
        .create(spec.classname)
        .ok_or_else(|| "doppleganger fire: cannot create base".to_string())?;
    host.set_team_master(base, owner);
    host.set_render_flags(base, spec.render_flags);
    host.set_alpha(base, spec.alpha);
    host.set_damageable_target(base, spec.damageable_target);
    host.set_pain(base, spec.pain_name);
    host.set_die(base, spec.die_name);
    host.move_entity(
        base,
        start,
        dopple_base_angles(direction),
        Some([0.0, 0.0, 0.0]),
        Some((spec.bounds_min, spec.bounds_max)),
    );
    host.set_motion(base, spec.motion);
    host.set_solid(base, spec.solid);
    host.create_combat(base, &spec);
    host.schedule(base, spec.timeout, spec.timeout_name);
    let appearance = host
        .owner_appearance(owner)
        .ok_or_else(|| "doppleganger fire: owner appearance missing".to_string())?;
    let owner_angles = host.body_angles(owner);
    let body = host
        .create(spec.body_classname)
        .ok_or_else(|| "doppleganger fire: cannot create body".to_string())?;
    let links = dopple_links(owner, base, body);
    host.set_appearance(body, &appearance);
    let body_spec = dopple_body_spec(
        appearance.borrowed(),
        start,
        owner_angles,
        host.frame_seconds(),
    );
    host.set_speed(body, body_spec.speed);
    host.move_entity(body, body_spec.origin, body_spec.angles, None, None);
    host.show(body);
    host.schedule(body, body_spec.first_think_delay, body_spec.think_name);
    host.set_team_master(body, links.body_team_master);
    host.set_team_chain(base, links.base_team_chain);
    host.emit_sound(body, DOPPLE_SPAWN_SOUND);
    Ok(base)
}

/// `doppleganger_timeout`: explode the chained body (when the link
/// resolves to a live entity) then the base.
pub fn timeout_live(host: &mut dyn DopplegangerLiveHost, entity: i32) {
    let body = host.team_chain(entity).filter(|body| host.is_live(*body));
    match dopple_timeout(body.is_some()) {
        DopplegangerTimeout::ExplodeBoth => {
            if let Some(body) = body {
                host.explode(body);
            }
            host.explode(entity);
        }
        DopplegangerTimeout::ExplodeBase => host.explode(entity),
    }
}

/// `doppleganger_pain`: record the attacker as the enemy.
pub fn pain_live(host: &mut dyn DopplegangerLiveHost, entity: i32, attacker: Option<i32>) {
    match attacker {
        Some(attacker) => host.set_enemy(entity, Some(dopple_pain(attacker))),
        None => host.set_enemy(entity, None),
    }
}

/// `doppleganger_die`: launch the retaliation sphere (when the
/// recorded enemy reads back and is not the team master) with its
/// zero-damage pain forward, then fall through to [`timeout_live`].
pub fn die_live(
    host: &mut dyn DopplegangerLiveHost,
    entity: i32,
    enemy: Option<i32>,
    reaction_attacker: Option<i32>,
) {
    let enemy_origin = enemy.and_then(|enemy| host.read_body_origin(enemy));
    let body_present = host
        .team_chain(entity)
        .filter(|body| host.is_live(*body))
        .is_some();
    let outcome = dopple_die(
        enemy_origin,
        enemy,
        host.team_master(entity),
        host.body_origin(entity),
        reaction_attacker,
        body_present,
    );
    if let Some(launch) = outcome.launch {
        if let Some(sphere) = host.launch_sphere(entity, launch.kind, launch.dopple) {
            if host.sphere_has_pain(sphere) {
                host.run_sphere_pain(
                    sphere,
                    launch.pain_attacker,
                    launch.pain_damage,
                    launch.pain_kick,
                );
            }
        }
    }
    host.radius_damage(
        entity,
        host.team_master(entity),
        DOPPLE_EXPLODE_DAMAGE,
        Some(entity),
        DOPPLE_EXPLODE_RADIUS,
        MOD_DOPPLE_EXPLODE,
    );
    timeout_live(host, entity);
}

/// `bodyThink`: yaw track / steer, jitter gate, frame cycle, show,
/// reschedule 0.1. The pure step is [`body_think_over_host`]; only
/// the steer leg moves, and show + reschedule always run.
pub fn body_think_live(
    host: &mut dyn DopplegangerLiveHost,
    state: &mut DopplegangerBodyState,
    actor: i32,
) -> DopplegangerBodyAction {
    let angles = host.body_angles(actor);
    let action = body_think_over_host(state, &mut *host, angles[1]);
    if let DopplegangerBodyAction::Steer { yaw } = action {
        host.set_angles(actor, [angles[0], yaw, angles[2]]);
    }
    host.show(actor);
    host.schedule(actor, THINK_INTERVAL, DOPPLE_THINK_NAMES[1]);
    action
}

// ---------------------------------------------------------------------------
// Application leg (`Q2MissionPackDoppleganger` singleton surface): the
// namespaced entry points the TS consumers call (`callbacks` / `use` /
// `fire` / `timeout` / `pain` / `die` / `bodyThink`), plus callback-name
// dispatch, mirroring the sibling application pattern (`q2_dabeam::DabeamLive`
// for the singleton, `q2_spheres` free dispatch for routing). The free
// functions above stay the implementation; this layer only names them.
//
// Body-state ownership: [`body_think_live`] mutates the caller-maintained
// [`DopplegangerBodyState`] per `doppleganger_body` actor (the TS entity
// fields `frame` / `pos1.y` / `timestamp` / `speed`). Seed it at `fire`:
// `frame` is the owner frame copied onto the body appearance, `pos1_y` and
// `timestamp` are the fresh-entity defaults (0), `speed` is [`BODY_SPEED`]
// (stamped 30 in TS `fire`).
//
// HOST REMAINDER: a concrete [`DopplegangerLiveHost`] over the shared
// tables (body/combat/inventory/schedule, `find_rogue_spawn_point` /
// `check_rogue_ground_spawn_point` / `rogue_spawn_grow` in
// `q2_missionpack_spawn`, `launch_live` in `q2_spheres`) is the host-loop
// implementor owed (TASKS backlog, same class as `DabeamLiveHost`); nothing
// in this crate implements the trait today. The trait defaults are
// fail-closed (no spawn point, ground check false, no consume, no create),
// so an unimplemented host can never invent a decoy pair.
// ---------------------------------------------------------------------------

/// `Q2MissionPackDoppleganger` application singleton (`doppleganger.ts`):
/// the `callbacks` registration, the `item_doppleganger` `use`, and the
/// `fire` / `timeout` / `pain` / `die` / `bodyThink` lifecycle, all over
/// [`DopplegangerLiveHost`]. Zero-sized: the dependencies (spheres launch,
/// weapons inputs, spawn traces) ride the host seam, not the struct.
pub struct DopplegangerLive;

impl DopplegangerLive {
    /// TS `callbacks` getter registration (see [`register_doppleganger_live`]):
    /// the shared `q2:rogue/spawngrow_think`, then `doppleganger_timeout`,
    /// `body_think`, `doppleganger_pain`, `doppleganger_die`. Idempotent.
    pub fn register(registry: &mut Q2LiveCallbacks) -> Result<(), String> {
        register_doppleganger_live(registry)
    }

    /// TS `use(owner, game)` (see [`use_live`]): the `item_doppleganger`
    /// use hook — find the spawn point 48 forward, ground-check it, consume
    /// the item, grow, then `fire`. Each reject is `Ok(false)`; `Err` only
    /// when the trailing `fire` cannot proceed (missing owner body or
    /// creation failure), never a gameplay reject.
    pub fn use_item(
        host: &mut dyn DopplegangerLiveHost,
        registry: &mut Q2LiveCallbacks,
        owner: i32,
    ) -> Result<bool, String> {
        use_live(host, registry, owner)
    }

    /// TS `fire(owner, game, start, direction)` (see [`fire_live`]): register
    /// the callbacks, create the base (`doppleganger`) and body
    /// (`doppleganger_body`), stamp the [`dopple_fire_spec`] fields in TS
    /// order, and link them. Returns the base actor.
    pub fn fire(
        host: &mut dyn DopplegangerLiveHost,
        registry: &mut Q2LiveCallbacks,
        owner: i32,
        start: [f64; 3],
        direction: [f64; 3],
    ) -> Result<i32, String> {
        fire_live(host, registry, owner, start, direction)
    }

    /// TS `timeout` (see [`timeout_live`]): explode the chained body (when
    /// the link resolves to a live entity) then the base.
    pub fn timeout(host: &mut dyn DopplegangerLiveHost, entity: i32) {
        timeout_live(host, entity);
    }

    /// TS `pain` (see [`pain_live`]): record the attacker as the enemy.
    pub fn pain(host: &mut dyn DopplegangerLiveHost, entity: i32, attacker: Option<i32>) {
        pain_live(host, entity, attacker);
    }

    /// TS `die` (see [`die_live`]): launch the retaliation sphere (when the
    /// recorded enemy reads back and is not the team master) with its
    /// zero-damage pain forward, then fall through to the timeout.
    pub fn die(
        host: &mut dyn DopplegangerLiveHost,
        entity: i32,
        enemy: Option<i32>,
        reaction_attacker: Option<i32>,
    ) {
        die_live(host, entity, enemy, reaction_attacker);
    }

    /// TS `bodyThink` (see [`body_think_live`]): yaw track / steer, jitter
    /// gate, frame cycle, show, reschedule 0.1. Only the steer leg moves;
    /// show + reschedule always run.
    pub fn body_think(
        host: &mut dyn DopplegangerLiveHost,
        state: &mut DopplegangerBodyState,
        actor: i32,
    ) -> DopplegangerBodyAction {
        body_think_live(host, state, actor)
    }
}

/// Whether a callback name is a doppleganger think (`q2_dabeam::is_dabeam_think`
/// parity).
pub fn is_doppleganger_think(name: &str) -> bool {
    DOPPLE_THINK_NAMES.contains(&name)
}

/// Think dispatch by callback name (TS `callbacks.think` routing):
/// `doppleganger_timeout` → [`timeout_live`], `body_think` →
/// [`body_think_live`]; the spread `q2:rogue/spawngrow_think` belongs to the
/// rogue spawn module and returns `None` here.
pub fn think_dispatch_live(
    host: &mut dyn DopplegangerLiveHost,
    state: &mut DopplegangerBodyState,
    entity: i32,
    name: &str,
) -> Option<DoppleCallbackKind> {
    let role = live_callback_kind(name)?;
    match role {
        DoppleCallbackKind::Timeout => {
            timeout_live(host, entity);
            Some(role)
        }
        DoppleCallbackKind::BodyThink => {
            body_think_live(host, state, entity);
            Some(role)
        }
        _ => None,
    }
}

/// Pain dispatch by callback name (TS `callbacks.pain` routing).
pub fn pain_dispatch_live(
    host: &mut dyn DopplegangerLiveHost,
    entity: i32,
    name: &str,
    attacker: Option<i32>,
) -> Option<DoppleCallbackKind> {
    let role = live_callback_kind(name)?;
    match role {
        DoppleCallbackKind::Pain => {
            pain_live(host, entity, attacker);
            Some(role)
        }
        _ => None,
    }
}

/// Die dispatch by callback name (TS `callbacks.die` routing).
pub fn die_dispatch_live(
    host: &mut dyn DopplegangerLiveHost,
    entity: i32,
    name: &str,
    enemy: Option<i32>,
    reaction_attacker: Option<i32>,
) -> Option<DoppleCallbackKind> {
    let role = live_callback_kind(name)?;
    match role {
        DoppleCallbackKind::Die => {
            die_live(host, entity, enemy, reaction_attacker);
            Some(role)
        }
        _ => None,
    }
}
