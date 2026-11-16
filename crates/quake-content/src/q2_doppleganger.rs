// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 doppleganger kernels. Pure core of
//! `src/content/q2/missionpacks/doppleganger.ts`: spawn offsets,
//! yaw quantization, retaliation sphere choice, timeouts, and the
//! `use` / `fire` / `die` decision and field-stamp cores.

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
