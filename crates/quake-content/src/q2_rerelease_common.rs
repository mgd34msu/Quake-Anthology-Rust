// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 rerelease monster-common kernels. Pure core of
//! `src/content/q2/rerelease/monsters/common.ts`.

/// Chainfist speed.
pub const CHAINFIST_SPEED: f64 = 550.0;
/// Melee mode for 256/512/768/1024.
pub const MELEE_MODES: [i32; 4] = [256, 512, 768, 1024];
/// Chainfist means of death (`MOD_CHAINFIST = 40`).
pub const CHAINFIST_MEANS: i32 = 40;

/// Chainfist allow: blocked speed 0.
pub fn chainfist_allow(blocked: bool) -> bool {
    !blocked
}
/// Chainfist velocity scale.
pub fn chainfist_scale(blocked: bool) -> f64 {
    if blocked {
        0.0
    } else {
        CHAINFIST_SPEED
    }
}
/// Melee target by level.
pub fn melee_target(z_level: i32) -> i32 {
    let shift = (z_level as f64 / 256.0).floor() as i32;
    MELEE_MODES[shift.clamp(0, 3) as usize]
}
/// Gib check exception: chainfist means.
pub fn gib_means_exception(means: i32) -> bool {
    means == CHAINFIST_MEANS
}
/// Gib due: health below gib health, or dead by chainfist.
pub fn gib_due(health: i32, gib_health: i32, dead: bool, means: i32) -> bool {
    health <= gib_health || (dead && gib_means_exception(means))
}

// ---------------------------------------------------------------------------
// Rerelease common aiming + jump accumulation
// (`src/content/q2/rerelease/monsters/common.ts`:
// `calculatePitchToFire`, `predictAim`/`predictedDirection`,
// `blockedCheckPlatform`, `monsterJumpFinished`, `blockedCheckJump`).
//
// All world traces stay host-bound behind the small traits below; every
// function is real TS logic (pitch sweep, bounce, eye flip, lead,
// down/up gates, yaw turn, `jumpTime` accumulation), never a constant.
// The host supplies the trace outcome and applies the reported
// yaw/velocity/use effects.
// ---------------------------------------------------------------------------

/// Live vector (`Vec3`).
pub type Vec3 = [f64; 3];

fn vec_add(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn vec_subtract(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn vec_scale(a: Vec3, s: f64) -> Vec3 {
    [a[0] * s, a[1] * s, a[2] * s]
}
fn vec_dot(a: Vec3, b: Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn vec_length(a: Vec3) -> f64 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}
fn vec_normalize(a: Vec3) -> Vec3 {
    let len = vec_length(a);
    if len == 0.0 {
        a
    } else {
        vec_scale(a, 1.0 / len)
    }
}

/// Native forward axis (`angleVectorsRule(angles, "native").forward`):
/// yaw/pitch in degrees, roll zero.
pub fn native_forward(pitch_deg: f64, yaw_deg: f64) -> Vec3 {
    let yaw = yaw_deg * std::f64::consts::PI / 180.0;
    let pitch = pitch_deg * std::f64::consts::PI / 180.0;
    let (sy, cy) = (yaw.sin(), yaw.cos());
    let (sp, cp) = (pitch.sin(), pitch.cos());
    [cp * cy, cp * sy, -sp]
}

/// `vectorToAnglesRule(value, "native-ai")` yaw component.
pub fn native_ai_yaw(value: Vec3) -> f64 {
    if value[0] == 0.0 && value[1] == 0.0 {
        0.0
    } else {
        let yaw = value[1].atan2(value[0]) * 180.0 / std::f64::consts::PI;
        if yaw < 0.0 {
            yaw + 360.0
        } else {
            yaw
        }
    }
}

/// `vectorToAnglesRule(value, "native-ai")` pitch component (negated
/// elevation, `angles.x`).
pub fn native_ai_pitch(value: Vec3) -> f64 {
    let pitch = value[2].atan2(value[0].hypot(value[1])) * 180.0 / std::f64::consts::PI;
    -pitch
}

// --- calculatePitchToFire ---

/// Pitch sweep for `calculatePitchToFire`.
pub const PITCHES: [f64; 9] = [-80.0, -70.0, -60.0, -50.0, -40.0, -30.0, -20.0, -10.0, -5.0];
/// Mortar pitch cutoff: `pitch >= -30` breaks the sweep.
pub const MORTAR_MAX_PITCH: f64 = -30.0;
/// `calculatePitchToFire` trace mask (`3 | 0x2000000 | 0x4000000 | 0x40000000`).
pub const PITCH_TRACE_MASK: i32 = 3 | 0x2000000 | 0x4000000 | 0x40000000;
/// Trace step (`0.1`s).
pub const PITCH_STEP: f64 = 0.1;
/// Bounce reflection factor (`dot(velocity, normal) * 1.6`).
pub const PITCH_BOUNCE: f64 = 1.6;
/// Best-hit range squared (`128 * 128`).
pub const PITCH_HIT_RANGE_SQ: f64 = 128.0 * 128.0;
/// Best-hit floor normal (`normal.z >= 0.7`).
pub const PITCH_FLOOR_NORMAL_Z: f64 = 0.7;
/// Surface flag that aborts the step (`flags & 4`).
pub const PITCH_SURFACE_FLAG: i32 = 4;
/// Contents that end the trajectory (`0x2000000 | 0x4000000 | 0x40000000`).
pub const PITCH_CONTENTS_BREAK: i32 = 0x2000000 | 0x4000000 | 0x40000000;

/// Host seam for `calculatePitchToFire`: one `game.host.trace` step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PitchTrace {
    pub fraction: f64,
    pub end: Vec3,
    pub hit_actor: Option<u32>,
    pub hit_is_actor: bool,
    pub surface_flags: i32,
    /// `trace.kind === "q2"` (surface-flag test only applies to q2 hits).
    pub is_q2: bool,
    /// `trace.kind === "q1"` (`traceContents` reads 0).
    pub is_q1: bool,
    pub contents: i32,
    pub contact_normal: Vec3,
    pub contact_is_plane: bool,
}

/// `traceContents(trace)`: q1 hits report 0.
pub fn pitch_trace_contents(trace: &PitchTrace) -> i32 {
    if trace.is_q1 {
        0
    } else {
        trace.contents
    }
}

/// `calculatePitchToFire` host seam: trace + identity + gravity.
pub trait PitchHost {
    fn trace(&self, start: Vec3, end: Vec3, mask: i32) -> PitchTrace;
    fn is_player(&self, actor: u32) -> bool;
    fn enemy_actor(&self) -> Option<u32>;
}

/// Bounce integrator (`velocity - normal * dot * 1.6`, origin pushed
/// out along the normal by 1 unit).
pub fn pitch_bounce(velocity: Vec3, normal: Vec3) -> (Vec3, Vec3) {
    let push = vec_scale(normal, vec_dot(velocity, normal) * PITCH_BOUNCE);
    (vec_subtract(velocity, push), vec_scale(normal, 1.0))
}

/// `calculatePitchToFire` (`common.ts`): sweep pitches, integrate
/// gravity in 0.1s steps, bounce once per hit, keep the closest
/// qualifying bounce. Returns the forward axis at the best pitch, or
/// `None` when no step qualified.
pub fn calculate_pitch_to_fire(
    host: &dyn PitchHost,
    target: Vec3,
    start: Vec3,
    aim: Vec3,
    speed: f64,
    seconds: f64,
    mortar: bool,
    destroy_on_touch: bool,
    gravity: f64,
) -> Option<Vec3> {
    let yaw = native_ai_yaw(aim);
    let mut best_pitch = 0.0;
    let mut best_distance = f64::INFINITY;
    for pitch in PITCHES {
        if mortar && pitch >= MORTAR_MAX_PITCH {
            break;
        }
        let mut velocity = vec_scale(native_forward(pitch, yaw), speed);
        let mut origin = start;
        let mut remaining = seconds;
        while remaining > 0.0 {
            velocity[2] -= gravity * PITCH_STEP;
            let trace = host.trace(
                origin,
                vec_add(origin, vec_scale(velocity, PITCH_STEP)),
                PITCH_TRACE_MASK,
            );
            origin = trace.end;
            if trace.fraction >= 1.0 {
                remaining -= PITCH_STEP;
                continue;
            }
            if trace.is_q2 && (trace.surface_flags & PITCH_SURFACE_FLAG) != 0 {
                break;
            }
            let normal = if trace.contact_is_plane {
                trace.contact_normal
            } else {
                [0.0, 0.0, 0.0]
            };
            origin = vec_add(origin, normal);
            let (bounced, _) = pitch_bounce(velocity, normal);
            velocity = bounced;
            let delta = vec_subtract(origin, target);
            let distance = vec_dot(delta, delta);
            let hits_enemy = trace.hit_is_actor
                && match trace.hit_actor {
                    Some(actor) => host.enemy_actor() == Some(actor) || host.is_player(actor),
                    None => false,
                };
            if hits_enemy
                || (normal[2] >= PITCH_FLOOR_NORMAL_Z
                    && distance < PITCH_HIT_RANGE_SQ
                    && distance < best_distance)
            {
                best_pitch = pitch;
                best_distance = distance;
            }
            if destroy_on_touch || (pitch_trace_contents(&trace) & PITCH_CONTENTS_BREAK) != 0 {
                break;
            }
            remaining -= PITCH_STEP;
        }
    }
    if best_distance.is_finite() {
        Some(native_forward(best_pitch, yaw))
    } else {
        None
    }
}

// --- predictAim / predictedDirection ---

/// Enemy body view for `predictAim` (`enemyBody` + view height).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EnemyBody {
    pub origin: Vec3,
    pub velocity: Vec3,
    pub view_height: f64,
}

/// `predictAim` result (`{ direction, point }`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AimResult {
    pub direction: Vec3,
    pub point: Vec3,
}

/// Host seam for `predictAim`: attack trace + mask.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AimTrace {
    pub fraction: f64,
    pub hit_actor: Option<u32>,
    pub hit_is_actor: bool,
}

/// `predictAim` host seam (rerelease eye trace + fallback trace).
pub trait AimHost {
    fn trace(&self, start: Vec3, end: Vec3, ignore: Option<u32>, mask: i32) -> AimTrace;
    fn attack_mask(&self) -> i32;
    fn self_actor(&self) -> Option<u32>;
    fn enemy_actor(&self) -> Option<u32> {
        None
    }
}

/// `predictAim` (`common.ts`): eye-corrected lead point. `rerelease`
/// flips the eye on a missed trace, leads by `length(direction)/speed
/// - offset`, and falls back to the body origin when the lead points
/// backwards or the fallback trace is blocked. Returns `None` without
/// an enemy body.
#[allow(clippy::too_many_arguments)]
pub fn predict_aim(
    host: &dyn AimHost,
    enemy: Option<&EnemyBody>,
    self_actor: Option<u32>,
    start: Vec3,
    speed: f64,
    eye: bool,
    offset: f64,
    rerelease: bool,
) -> Option<AimResult> {
    let enemy = enemy?;
    let mut eye = eye;
    let base = |eye: bool| {
        [
            enemy.origin[0],
            enemy.origin[1],
            enemy.origin[2] + if eye { enemy.view_height } else { 0.0 },
        ]
    };
    let mut direction = vec_subtract(base(eye), start);
    if rerelease {
        let trace = host.trace(
            start,
            vec_add(start, direction),
            self_actor,
            host.attack_mask(),
        );
        // TS: miss, missing enemy, or hit actor other than the enemy.
        let matched = trace.hit_is_actor
            && host.enemy_actor().is_some()
            && trace.hit_actor == host.enemy_actor();
        if !matched {
            eye = !eye;
            direction = vec_subtract(base(eye), start);
        }
    }
    let time = if rerelease && speed == 0.0 {
        0.0
    } else {
        vec_length(direction) / speed
    };
    let mut target = vec_add(enemy.origin, vec_scale(enemy.velocity, time - offset));
    if rerelease
        && (vec_dot(
            vec_normalize(direction),
            vec_normalize(vec_subtract(target, start)),
        ) < 0.0
            || host.trace(start, target, None, 3).fraction < 0.9)
    {
        target = enemy.origin;
    }
    let point = [
        target[0],
        target[1],
        target[2] + if eye { enemy.view_height } else { 0.0 },
    ];
    Some(AimResult {
        direction: vec_normalize(vec_subtract(point, start)),
        point,
    })
}

/// `predictedDirection` wrapper: direction only.
pub fn predicted_direction(
    host: &dyn AimHost,
    enemy: Option<&EnemyBody>,
    self_actor: Option<u32>,
    start: Vec3,
    speed: f64,
    eye: bool,
    offset: f64,
    rerelease: bool,
) -> Option<Vec3> {
    predict_aim(
        host, enemy, self_actor, start, speed, eye, offset, rerelease,
    )
    .map(|aim| aim.direction)
}

// --- blockedCheckPlatform / monsterJumpFinished / blockedCheckJump ---

/// `MASK_WATER` (`8 | 16 | 32`).
pub const MASK_WATER: i32 = 8 | 16 | 32;
/// Platform probe length (`-384`).
pub const PLATFORM_PROBE: f64 = -384.0;
/// `func_plat` classname prefix.
pub const PLAT_CLASS_PREFIX: &str = "func_plat";
/// Classic jump-finished delay (`now - timestamp > 3`).
pub const JUMP_FINISH_CLASSIC: f64 = 3.0;
/// Rerelease `jumpTime` accumulation (`now + 3`).
pub const JUMP_TIME_ACCUM: f64 = 3.0;
/// Rerelease jump nudge speed (`150`).
pub const JUMP_NUDGE_SPEED: f64 = 150.0;
/// Jump ahead probe (`48`).
pub const JUMP_AHEAD: f64 = 48.0;
/// Jump wall probe (`64`).
pub const JUMP_WALL: f64 = 64.0;
/// Down/up vertical gates (rerelease `18`, classic `16`).
pub const JUMP_RERELEASE_LIFT: f64 = 18.0;
/// Classic down/up vertical gate (`16`).
pub const JUMP_CLASSIC_LIFT: f64 = 16.0;
/// Drop minimum (`minZ - end.z < 24`).
pub const JUMP_DROP_MIN: f64 = 24.0;
/// Landing band (`enemyMin - end.z > 32`).
pub const JUMP_LAND_BAND: f64 = 32.0;
/// Landing floor normal (`normal.z < 0.9`).
pub const JUMP_FLOOR_NORMAL_Z: f64 = 0.9;
/// Contents masks for jump landings (rerelease `35`, classic `3`).
pub const JUMP_CONTENTS_RERELEASE: i32 = 35;
/// Classic jump landing contents (`3`, i.e. `1 | 2`).
pub const JUMP_CONTENTS_CLASSIC: i32 = 3;
/// Lava contents mask (`56`).
pub const JUMP_LAVA_MASK: i32 = 56;
/// Water contents bit for the deep probe (`32`).
pub const JUMP_WATER_BIT: i32 = 32;

/// `waterAboveWaistAt`: feet+1 then +[0,26,48], all water.
pub fn water_above_waist(point_contents: &impl Fn(Vec3) -> i32, point: Vec3, mins_z: f64) -> bool {
    let feet = [point[0], point[1], point[2] + mins_z + 1.0];
    [0.0, 26.0, 48.0]
        .iter()
        .all(|rise| (point_contents([feet[0], feet[1], feet[2] + *rise]) & MASK_WATER) != 0)
}

/// Platform decision (`blockedCheckPlatform` after traces): above/below,
/// platform state and standing resolve whether the platform is used.
pub fn platform_use_decision(
    above: bool,
    below: bool,
    platform_state: Option<&str>,
    standing: bool,
) -> bool {
    if !above && !below {
        return false;
    }
    let state = match platform_state {
        Some(state) => state,
        None => return false,
    };
    if above {
        (standing && state == "bottom") || (!standing && state == "top")
    } else {
        (standing && state == "top") || (!standing && state == "bottom")
    }
}

/// `monsterJumpFinished` (`common.ts`): classic waits 3s; rerelease
/// nudges slow forward velocity to 150 and checks `jumpTime < now`.
/// Returns `(finished, nudge_velocity)`; `nudge_velocity` is
/// `Some(forward*150 with body z)` only when the nudge applies.
pub fn monster_jump_finished(
    rerelease: bool,
    now: f64,
    timestamp: f64,
    jump_time: f64,
    forward: Vec3,
    body_velocity: Vec3,
) -> (bool, Option<Vec3>) {
    if !rerelease {
        return (now - timestamp > JUMP_FINISH_CLASSIC, None);
    }
    let flat = [
        body_velocity[0] * forward[0],
        body_velocity[1] * forward[1],
        body_velocity[2] * forward[2],
    ];
    let nudge = if vec_length(flat) < JUMP_NUDGE_SPEED {
        Some([
            forward[0] * JUMP_NUDGE_SPEED,
            forward[1] * JUMP_NUDGE_SPEED,
            body_velocity[2],
        ])
    } else {
        None
    };
    (jump_time < now, nudge)
}

/// `JumpNavigation` (`common.ts`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum JumpNavigation {
    None,
    Path {
        traversal_pending: bool,
        first: Vec3,
        second: Vec3,
    },
}

/// `JumpResult` (`common.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JumpResult {
    None,
    Up,
    Down,
    Turn,
}

impl JumpResult {
    /// Source string form (`"none" | "up" | "down" | "turn"`).
    pub fn as_str(&self) -> &'static str {
        match self {
            JumpResult::None => "none",
            JumpResult::Up => "up",
            JumpResult::Down => "down",
            JumpResult::Turn => "turn",
        }
    }
}

/// Mutable jump state (`state.idealYaw` / `state.jumpTime`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct JumpState {
    pub ideal_yaw: f64,
    pub jump_time: f64,
}

/// `blockedCheckJump` outcome: the result plus the side effects the
/// host applies (`finishDodge`, `changeYaw`, `jumpTime` accumulation).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct JumpOutcome {
    pub result: JumpResult,
    pub dodge_finished: bool,
    pub yaw_stepped: bool,
}

/// Jump-trace view (`game.host.trace` subset used by `blockedCheckJump`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct JumpTrace {
    pub fraction: f64,
    pub end: Vec3,
    pub all_solid: bool,
    pub start_solid: bool,
    pub contents: i32,
    pub contact_is_plane: bool,
    pub normal_z: f64,
    pub contact_normal: Vec3,
}

/// `blockedCheckJump` host seam: traces, yaw step, dodge finish, time.
pub trait JumpHost {
    fn trace(&self, start: Vec3, end: Vec3, mask: i32) -> JumpTrace;
    fn trace_with_bounds(
        &self,
        start: Vec3,
        end: Vec3,
        bounds: Option<(Vec3, Vec3)>,
        mask: i32,
    ) -> JumpTrace {
        let _ = bounds;
        self.trace(start, end, mask)
    }
    fn point_contents(&self, point: Vec3) -> i32;
    fn now(&self) -> f64;
    fn monster_solid_mask(&self) -> i32;
    fn change_yaw(&mut self, state: &mut JumpState);
    fn finish_dodge(&mut self);
}

/// Path-turn gate: the wrapped yaw delta must lie in `(45, 315)`.
pub fn jump_path_needs_turn(body_yaw: f64, ideal_yaw: f64) -> bool {
    let delta = ((body_yaw - ideal_yaw) % 360.0 + 360.0) % 360.0;
    delta > 45.0 && delta < 315.0
}

/// `blockedCheckJump` (`common.ts`): rerelease path navigation first,
/// then the down/up ledge traces. Mutates `state` (`idealYaw`,
/// `jumpTime = now + 3`) and reports the host-side `finishDodge` /
/// `changeYaw` effects. `body` is `(origin, bounds_min, bounds_max,
/// angles)`; `enemy` is `(origin, bounds_min, bounds_max)`.
#[allow(clippy::too_many_arguments)]
pub fn blocked_check_jump(
    host: &mut dyn JumpHost,
    state: &mut JumpState,
    body_origin: Vec3,
    body_bounds_min: Vec3,
    body_bounds_max: Vec3,
    body_angles: Vec3,
    enemy: Option<(Vec3, Vec3, Vec3)>,
    drop_height: f64,
    jump_height: f64,
    can_jump: bool,
    navigation: JumpNavigation,
    rerelease: bool,
) -> JumpOutcome {
    let no = JumpOutcome {
        result: JumpResult::None,
        dodge_finished: false,
        yaw_stepped: false,
    };
    let (enemy_origin, enemy_min, _enemy_max) = match enemy {
        Some(value) => value,
        None => return no,
    };
    let now = host.now();
    if rerelease && (!can_jump || state.jump_time > now) {
        return no;
    }
    let start_jump = |host: &mut dyn JumpHost, state: &mut JumpState| -> JumpOutcome {
        let mut dodge_finished = false;
        if rerelease {
            host.finish_dodge();
            state.jump_time = host.now() + JUMP_TIME_ACCUM;
            dodge_finished = true;
        }
        JumpOutcome {
            result: JumpResult::None,
            dodge_finished,
            yaw_stepped: false,
        }
    };
    if rerelease {
        if let JumpNavigation::Path {
            traversal_pending,
            first,
            second,
        } = navigation
        {
            if !traversal_pending {
                return no;
            }
            let mut ideal = native_ai_yaw(vec_normalize(vec_subtract(first, second))) + 180.0;
            if ideal > 360.0 {
                ideal -= 360.0;
            }
            state.ideal_yaw = ideal;
            if jump_path_needs_turn(body_angles[1], ideal) {
                host.change_yaw(state);
                return JumpOutcome {
                    result: JumpResult::Turn,
                    dodge_finished: false,
                    yaw_stepped: true,
                };
            }
            let mut outcome = start_jump(host, state);
            outcome.result = if second[2] > first[2] {
                JumpResult::Up
            } else {
                JumpResult::Down
            };
            return outcome;
        }
    }
    let solid = host.monster_solid_mask();
    let min_z = body_origin[2] + body_bounds_min[2];
    let enemy_min_z = enemy_origin[2] + enemy_min[2];
    let forward = native_forward(body_angles[0], body_angles[1]);
    let ahead = vec_add(body_origin, vec_scale(forward, JUMP_AHEAD));
    let lift = if rerelease {
        JUMP_RERELEASE_LIFT
    } else {
        JUMP_CLASSIC_LIFT
    };
    let down = enemy_min_z < min_z - lift;
    let up = enemy_min_z > min_z + lift;
    if down && drop_height != 0.0 {
        let blocked = host.trace_with_bounds(
            body_origin,
            ahead,
            Some((body_bounds_min, body_bounds_max)),
            solid,
        );
        if blocked.fraction < 1.0 {
            return no;
        }
        let end = [
            ahead[0],
            ahead[1],
            (if rerelease { min_z } else { body_bounds_min[2] }) - drop_height - 1.0,
        ];
        let trace = host.trace(ahead, end, solid | JUMP_LAVA_MASK);
        if trace.fraction == 1.0 || trace.all_solid || trace.start_solid {
            return no;
        }
        if rerelease && (trace.contents & JUMP_WATER_BIT) != 0 {
            let deep = host.trace(trace.end, end, solid);
            if water_above_waist(
                &|point| host.point_contents(point),
                deep.end,
                body_bounds_min[2],
            ) {
                return no;
            }
        }
        let contents_mask = if rerelease {
            JUMP_CONTENTS_RERELEASE
        } else {
            JUMP_CONTENTS_CLASSIC
        };
        if min_z - trace.end[2] < JUMP_DROP_MIN
            || (trace.contents & contents_mask) == 0
            || enemy_min_z - trace.end[2] > JUMP_LAND_BAND
            || !trace.contact_is_plane
            || trace.normal_z < JUMP_FLOOR_NORMAL_Z
        {
            return no;
        }
        let mut outcome = start_jump(host, state);
        outcome.result = JumpResult::Down;
        return outcome;
    }
    if up && jump_height != 0.0 {
        let top = [
            ahead[0],
            ahead[1],
            body_origin[2] + body_bounds_max[2] + jump_height,
        ];
        let trace = host.trace(top, ahead, solid | JUMP_LAVA_MASK);
        let contents_mask = if rerelease {
            JUMP_CONTENTS_RERELEASE
        } else {
            JUMP_CONTENTS_CLASSIC
        };
        if trace.fraction == 1.0
            || trace.all_solid
            || trace.start_solid
            || trace.end[2] - min_z > jump_height
            || (trace.contents & contents_mask) == 0
        {
            return no;
        }
        let wall = host.trace(
            body_origin,
            vec_add(body_origin, vec_scale(forward, JUMP_WALL)),
            solid,
        );
        if wall.fraction < 1.0 && !wall.all_solid && !wall.start_solid && wall.contact_is_plane {
            let mut ideal = native_ai_yaw(wall.contact_normal) + 180.0;
            if ideal > 360.0 {
                ideal -= 360.0;
            }
            state.ideal_yaw = ideal;
            host.change_yaw(state);
            let mut outcome = start_jump(host, state);
            outcome.result = JumpResult::Up;
            outcome.yaw_stepped = true;
            return outcome;
        }
        let mut outcome = start_jump(host, state);
        outcome.result = JumpResult::Up;
        return outcome;
    }
    no
}

/// `blockedCheckPlatform` host seam (platform resolution + use).
pub trait PlatformHost {
    fn enemy_body(&self, enemy: Option<u32>) -> Option<(Vec3, Vec3, Vec3)>;
    fn body(&self, self_actor: u32) -> Option<(Vec3, Vec3, Vec3, Vec3, Option<u32>)>;
    fn entity_classname(&self, actor: Option<u32>) -> String;
    fn platform_state(&self, actor: u32) -> Option<&'static str>;
    /// Downward probe trace (`platform resolve` trace with
    /// `monsterSolidMask`): `Some(actor)` only for the TS qualifying
    /// hit (`fraction < 1 && !allSolid && !startSolid && hit actor`).
    fn trace_down(&self, start: Vec3, end: Vec3, mask: i32) -> Option<u32>;
    fn use_platform(&mut self, platform: u32, self_actor: u32);
    fn monster_solid_mask(&self) -> i32;
}

/// `blockedCheckPlatform` (`common.ts`): resolve the platform under the
/// body, then use it when the above/below state matches. Returns
/// `true` when `use_platform` fired.
pub fn blocked_check_platform(
    host: &mut dyn PlatformHost,
    self_actor: u32,
    enemy: Option<u32>,
    distance: f64,
) -> bool {
    let (enemy_origin, enemy_bounds_min, enemy_bounds_max) = match host.enemy_body(enemy) {
        Some(value) => value,
        None => return false,
    };
    let (body_origin, body_bounds_min, body_bounds_max, body_angles, body_ground) =
        match host.body(self_actor) {
            Some(value) => value,
            None => return false,
        };
    let above = enemy_origin[2] + enemy_bounds_min[2] >= body_origin[2] + body_bounds_max[2];
    let below = enemy_origin[2] + enemy_bounds_max[2] <= body_origin[2] + body_bounds_min[2];
    if !above && !below {
        return false;
    }
    let mut platform = body_ground;
    if !host
        .entity_classname(platform)
        .starts_with(PLAT_CLASS_PREFIX)
    {
        let start = vec_add(
            body_origin,
            vec_scale(native_forward(body_angles[0], body_angles[1]), distance),
        );
        let end = [start[0], start[1], start[2] + PLATFORM_PROBE];
        platform = host.trace_down(start, end, host.monster_solid_mask());
    }
    let Some(platform) = platform else {
        return false;
    };
    if !host
        .entity_classname(Some(platform))
        .starts_with(PLAT_CLASS_PREFIX)
    {
        return false;
    }
    let standing = body_ground == Some(platform);
    if platform_use_decision(above, below, host.platform_state(platform), standing) {
        host.use_platform(platform, self_actor);
        return true;
    }
    false
}

// ---------------------------------------------------------------------------
// `checkGib` / `monsterFlash` / `rereleaseRandom`
// (`src/content/q2/rerelease/monsters/common.ts`).
//
// The MT19937 engine itself lives in `quake_core::q2_random`
// (`Q2RereleaseRandom`); this section is the monster-common accessor:
// the missing-stream throw gate, the gib predicate with its exact
// cause shape, and the muzzle-flash emit spec the host stamps.
// ---------------------------------------------------------------------------

/// Message of the missing-stream throw.
pub const RERELEASE_RANDOM_ERROR: &str =
    "Rerelease monster source requires the session random stream";
/// `checkGib` chainfist means (`cause.kind === "q2" && means === 20`).
pub const GIB_MEANS_OF_DEATH: i32 = 20;
/// `chainfist` means (`cause.kind === "q2" && means === 40`).
pub const CHAINFIST_MEANS_OF_DEATH: i32 = 40;
/// `monsterFlash` emit kind.
pub const MONSTER_FLASH_KIND: &str = "monster-muzzleflash";

/// Last-attack cause shape (`entity.lastAttack?.cause`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LastAttackCause {
    pub is_q2: bool,
    pub means_of_death: i32,
}

/// `chainfist(context)`: q2 cause with means 40.
pub fn chainfist_cause(cause: Option<LastAttackCause>) -> bool {
    matches!(cause, Some(c) if c.is_q2 && c.means_of_death == CHAINFIST_MEANS_OF_DEATH)
}

/// `checkGib(context)`: health at/below `gibHealth`, or dead by the
/// q2 chainfist gib (means 20).
pub fn check_gib(health: f64, gib_health: f64, dead: bool, cause: Option<LastAttackCause>) -> bool {
    health <= gib_health
        || (dead && matches!(cause, Some(c) if c.is_q2 && c.means_of_death == GIB_MEANS_OF_DEATH))
}

/// `monsterFlash` emit spec (host emits `{ kind, actor, flash,
/// origin, direction }`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MonsterFlash {
    pub actor: u32,
    pub flash: i32,
    pub origin: Vec3,
    pub direction: Vec3,
}

/// `monsterFlash` spec construction.
pub fn monster_flash(actor: u32, flash: i32, origin: Vec3, direction: Vec3) -> MonsterFlash {
    MonsterFlash {
        actor,
        flash,
        origin,
        direction,
    }
}

/// `rereleaseRandom(context)`: the session stream, or the source
/// throw when the host provides none. Callers pass the host's
/// `Option<&mut Q2RereleaseRandom>` and keep the mutable stream.
pub fn rerelease_random(
    stream: &mut Option<quake_core::q2_random::Q2RereleaseRandom>,
) -> Result<&mut quake_core::q2_random::Q2RereleaseRandom, &'static str> {
    match stream {
        Some(random) => Ok(random),
        None => Err(RERELEASE_RANDOM_ERROR),
    }
}

/// `rereleaseRandom(context).integer(maxExclusive)`: die-roll helper
/// over the shared stream (`integer(2) !== 0` coin flips).
pub fn rerelease_integer(
    random: &mut quake_core::q2_random::Q2RereleaseRandom,
    max_exclusive: i64,
) -> i64 {
    random.integer_max(max_exclusive)
}

/// `rereleaseRandom(context).integer(minInclusive, maxExclusive)`.
pub fn rerelease_integer_range(
    random: &mut quake_core::q2_random::Q2RereleaseRandom,
    minimum: i64,
    maximum: i64,
) -> i64 {
    random.integer_range(minimum, maximum)
}

/// `reactsToPain(context)`: `!ducked && !combatPoint && (skill < 3 || chainfist)`.
pub fn reacts_to_pain(ducked: bool, combat_point: bool, skill: i32, chainfist: bool) -> bool {
    !ducked && !combat_point && (skill < 3 || chainfist)
}

// ---------------------------------------------------------------------------
// Live host-context helpers: the TS `context: MonsterContext` wrappers.
//
// The pure kernels above unwrap `context.entity` / `context.state` field
// reads into explicit arguments (the sibling style used by the rerelease
// monsters). The views below pin the exact TS fields `common.ts` reads
// (`entity.actor`/`entity.enemy`/`entity.lastAttack`, `state.ducked`,
// `state.combatPoint`, `state.gibHealth`, `state.dead`); the live
// wrappers wire those views to the `Q2MonsterHost` seam (health, skill,
// `monster-muzzleflash` emit, aim traces) exactly as the TS bodies do.
// The last-
// attack cause itself stays caller-owned: `Q2MonsterHost` exposes no
// accessor for it, so callers supply it through `RereleaseMonsterEntity`
// (same convention as `tank_pain_gate(chainfist, ...)`).
// ---------------------------------------------------------------------------

/// `MonsterContext.entity` view: identity plus the `lastAttack` cause
/// that `chainfist` / `checkGib` read (`entity.lastAttack?.cause`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RereleaseMonsterEntity {
    /// `entity.actor.id`.
    pub actor: u32,
    /// `entity.enemy`.
    pub enemy: Option<u32>,
    /// `entity.lastAttack?.cause`.
    pub last_attack_cause: Option<LastAttackCause>,
}

/// `MonsterContext.state` view: the fields `common.ts` reads
/// (`state.ducked`, `state.combatPoint`, `state.gibHealth`,
/// `state.dead`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RereleaseMonsterState {
    /// `state.ducked`.
    pub ducked: bool,
    /// `state.combatPoint`.
    pub combat_point: bool,
    /// `state.gibHealth`.
    pub gib_health: f64,
    /// `state.dead`.
    pub dead: bool,
}

/// `chainfist(context)`: q2 cause with means 40
/// (`cause?.kind === "q2" && cause.meansOfDeath === 40`).
pub fn chainfist_live(entity: &RereleaseMonsterEntity) -> bool {
    chainfist_cause(entity.last_attack_cause)
}

/// `checkGib(context)`: `health(game, entity.actor.id) <= state.gibHealth`,
/// or dead by the q2 chainfist gib (means 20). Health reads through
/// the host seam (`Q2MonsterHost::health`, TS `health(game, ...)`).
pub fn check_gib_live(
    host: &dyn crate::q2_monster_director::Q2MonsterHost,
    entity: &RereleaseMonsterEntity,
    state: &RereleaseMonsterState,
) -> bool {
    check_gib(
        host.health(entity.actor),
        state.gib_health,
        state.dead,
        entity.last_attack_cause,
    )
}

/// `reactsToPain(context)`: `!ducked && !combatPoint && (skill < 3 ||
/// chainfist(context))`. Skill reads through the host seam
/// (`Q2MonsterHost::skill`, TS `game.options.skill`).
pub fn reacts_to_pain_live(
    host: &dyn crate::q2_monster_director::Q2MonsterHost,
    entity: &RereleaseMonsterEntity,
    state: &RereleaseMonsterState,
) -> bool {
    reacts_to_pain(
        state.ducked,
        state.combat_point,
        host.skill(),
        chainfist_live(entity),
    )
}

/// `monsterFlash(context, flash, origin, direction)`: emits
/// `{ kind: "monster-muzzleflash", actor, flash, origin, direction }`
/// through the host seam (TS `context.game.host.emit`). Parameter
/// order matches TS (direction is not swapped with origin).
pub fn monster_flash_live(
    host: &mut dyn crate::q2_monster_director::Q2MonsterHost,
    actor: u32,
    flash: i32,
    origin: Vec3,
    direction: Vec3,
) {
    let event = monster_flash(actor, flash, origin, direction);
    host.emit_muzzleflash(
        event.actor,
        event.flash as usize,
        event.origin,
        event.direction,
    );
}

/// `AimHost` over the `Q2MonsterHost` seam for `predictAim`: attack
/// trace via `trace_visible`, mask via `attackTraceMask` (TS
/// `game.host.trace` + `attackTraceMask(game)`). `ignore: null` has no
/// entity form; `0` is the world actor and is never a monster, so it
/// is the lossless `null` equivalent (same convention as
/// `widow_predicted_blaster_dir` in `q2_missionpack_live_ai`).
struct LiveAimHost<'a> {
    host: &'a dyn crate::q2_monster_director::Q2MonsterHost,
    self_actor: u32,
    enemy: Option<u32>,
}

impl AimHost for LiveAimHost<'_> {
    fn trace(&self, start: Vec3, end: Vec3, ignore: Option<u32>, mask: i32) -> AimTrace {
        let result = self
            .host
            .trace_visible(start, end, ignore.unwrap_or(0), mask);
        AimTrace {
            fraction: result.fraction,
            hit_actor: result.hit_actor,
            hit_is_actor: result.hit_actor.is_some(),
        }
    }
    fn attack_mask(&self) -> i32 {
        crate::q2_fields_masks::attack_trace_mask(self.host.edition_rerelease())
    }
    fn self_actor(&self) -> Option<u32> {
        Some(self.self_actor)
    }
    fn enemy_actor(&self) -> Option<u32> {
        self.enemy
    }
}

/// `predictAim(context, start, speed, eye, offset)`: rerelease
/// eye-flip trace and lead through the host seam (`trace_visible`,
/// `origin`/`velocity`/`viewHeight`, `edition`). Returns `None`
/// without an enemy body (`entity.enemy === null`, TS
/// `enemyBody(context) === null`).
pub fn predict_aim_live(
    host: &dyn crate::q2_monster_director::Q2MonsterHost,
    entity: &RereleaseMonsterEntity,
    start: Vec3,
    speed: f64,
    eye: bool,
    offset: f64,
) -> Option<AimResult> {
    let enemy = entity.enemy?;
    let body = EnemyBody {
        origin: host.origin(enemy),
        velocity: host.velocity(enemy),
        view_height: host.view_height(enemy),
    };
    let adapter = LiveAimHost {
        host,
        self_actor: entity.actor,
        enemy: Some(enemy),
    };
    predict_aim(
        &adapter,
        Some(&body),
        Some(entity.actor),
        start,
        speed,
        eye,
        offset,
        host.edition_rerelease(),
    )
}

/// `predictedDirection(context, start, speed, eye, offset)`:
/// direction only.
pub fn predicted_direction_live(
    host: &dyn crate::q2_monster_director::Q2MonsterHost,
    entity: &RereleaseMonsterEntity,
    start: Vec3,
    speed: f64,
    eye: bool,
    offset: f64,
) -> Option<Vec3> {
    predict_aim_live(host, entity, start, speed, eye, offset).map(|aim| aim.direction)
}

// ---------------------------------------------------------------------------
// `q2DebugShape` event construction (`rerelease/debug-shapes.ts` +
// `debug/shapes.ts` `debugShapeLines`).
//
// Host remainder: `game.host.emit` stays host-bound; this section is the
// pure event construction the host stamps (`lines` + `lifetime_ms`).
// ---------------------------------------------------------------------------

/// RGBA color (`Vec4`).
pub type Vec4 = [f64; 4];

/// Debug line (`debug/shapes.ts` `DebugLine`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DebugLine {
    pub start: Vec3,
    pub end: Vec3,
    pub color: Vec4,
    pub depth_test: bool,
}

/// Debug shape (`debug/shapes.ts` `DebugShape`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DebugShape {
    Line {
        start: Vec3,
        end: Vec3,
    },
    Point {
        origin: Vec3,
        size: f64,
    },
    Circle {
        origin: Vec3,
        radius: f64,
    },
    Sphere {
        origin: Vec3,
        radius: f64,
    },
    Bounds {
        min: Vec3,
        max: Vec3,
    },
    Cylinder {
        origin: Vec3,
        half_height: f64,
        radius: f64,
    },
    Ray {
        origin: Vec3,
        direction: Vec3,
        length: f64,
        size: f64,
    },
    Arrow {
        start: Vec3,
        end: Vec3,
        size: f64,
        cap_color: Vec4,
    },
}

/// `debug-shapes` event (`Q2RereleaseEvent` extract).
pub const DEBUG_SHAPES_KIND: &str = "debug-shapes";

/// Debug-shapes event plus lines.
#[derive(Clone, Debug, PartialEq)]
pub struct DebugShapesEvent {
    pub kind: &'static str,
    pub lines: Vec<DebugLine>,
    pub lifetime_ms: u32,
}

/// Error for `rereleaseDebugLifetime` non-finite input.
pub const RERELEASE_DEBUG_LIFETIME_ERROR: &str = "Invalid debug lifetime";

fn fround(v: f64) -> f64 {
    v as f32 as f64
}

/// `rereleaseDebugLifetime(seconds)`:
/// `Math.trunc(Math.fround(Math.fround(seconds) * 1000)) >>> 0`.
pub fn rerelease_debug_lifetime(seconds: f64) -> Result<u32, &'static str> {
    if !seconds.is_finite() {
        return Err(RERELEASE_DEBUG_LIFETIME_ERROR);
    }
    let v = fround(fround(seconds) * 1000.0);
    let t = v.trunc();
    // `>>> 0` wrapping: reinterpret signed trunc as unsigned.
    Ok((t as i64) as u32)
}

/// `debugShapeLines(shape, color, depthTest)`: expands a shape to lines.
pub fn debug_shape_lines(shape: &DebugShape, color: Vec4, depth_test: bool) -> Vec<DebugLine> {
    let mut lines: Vec<DebugLine> = Vec::new();
    let mut push = |start: Vec3, end: Vec3, tint: Vec4| {
        lines.push(DebugLine {
            start,
            end,
            color: tint,
            depth_test,
        });
    };
    // Local fround helpers matching `core/math.ts` `add3`/`sub3`/`scale3`.
    let add = |a: Vec3, b: Vec3| -> Vec3 {
        [
            fround(a[0] + b[0]),
            fround(a[1] + b[1]),
            fround(a[2] + b[2]),
        ]
    };
    let sub = |a: Vec3, b: Vec3| -> Vec3 {
        [
            fround(a[0] - b[0]),
            fround(a[1] - b[1]),
            fround(a[2] - b[2]),
        ]
    };
    let scale =
        |a: Vec3, s: f64| -> Vec3 { [fround(a[0] * s), fround(a[1] * s), fround(a[2] * s)] };
    let dot = |a: Vec3, b: Vec3| -> f64 {
        fround(fround(fround(a[0] * b[0]) + fround(a[1] * b[1])) + fround(a[2] * b[2]))
    };
    let length = |a: Vec3| -> f64 { fround((dot(a, a)).sqrt()) };
    let normalize = |a: Vec3| -> Vec3 {
        let len = length(a);
        if len == 0.0 {
            a
        } else {
            scale(a, fround(1.0 / len))
        }
    };
    let arrow_fn =
        |lines: &mut Vec<DebugLine>, start: Vec3, end: Vec3, size: f64, cap_color: Vec4| {
            let delta = sub(end, start);
            let len = length(delta);
            let dir = normalize(delta);
            let apex = if len > size {
                add(start, scale(dir, fround(len - size)))
            } else {
                end
            };
            if len > size {
                lines.push(DebugLine {
                    start,
                    end: apex,
                    color,
                    depth_test,
                });
            }
            let extent = if len > size { size } else { len };
            let tip = add(apex, scale(dir, extent));
            let rotated = [dir[2], -dir[0], dir[1]];
            let proj = dot(rotated, dir);
            let right_raw = sub(rotated, scale(dir, proj));
            let rlen = length(right_raw);
            let right = if rlen > 0.0 {
                scale(right_raw, fround(1.0 / rlen))
            } else {
                [1.0, 0.0, 0.0]
            };
            lines.push(DebugLine {
                start: apex,
                end: tip,
                color: cap_color,
                depth_test,
            });
            lines.push(DebugLine {
                start: add(apex, scale(right, extent)),
                end: tip,
                color: cap_color,
                depth_test,
            });
            lines.push(DebugLine {
                start: add(apex, scale(right, -extent)),
                end: tip,
                color: cap_color,
                depth_test,
            });
        };
    match shape {
        DebugShape::Line { start, end } => push(*start, *end, color),
        DebugShape::Point { origin, size } => {
            let h = size * 0.5;
            for a in [[h, 0.0, 0.0], [0.0, h, 0.0], [0.0, 0.0, h]] {
                push(sub(*origin, a), add(*origin, a), color);
            }
        }
        DebugShape::Bounds { min, max } => {
            let corner = |i: usize, z: f64| -> Vec3 {
                let x = if i > 1 { min[0] } else { max[0] };
                let y = if (i + 1) % 4 > 1 { min[1] } else { max[1] };
                [x, y, z]
            };
            for i in 0..4 {
                push(corner(i, min[2]), corner(i, max[2]), color);
                for z in [min[2], max[2]] {
                    push(corner(i, z), corner((i + 1) % 4, z), color);
                }
            }
        }
        DebugShape::Circle { origin, radius }
        | DebugShape::Cylinder {
            origin,
            radius,
            half_height: _,
        } => {
            let trunc = ((5.0f64 + *radius / 8.0).min(16.0)).trunc() as i64;
            let count = if trunc <= 0 { 1 } else { trunc as usize };
            let point = |i: usize, z: f64| -> Vec3 {
                let t = (i as f64) * std::f64::consts::PI * 2.0 / count as f64;
                [
                    origin[0] + t.cos() * radius,
                    origin[1] + t.sin() * radius,
                    z,
                ]
            };
            if matches!(shape, DebugShape::Circle { .. }) {
                for i in 0..count {
                    push(
                        point(i, origin[2]),
                        point((i + 1) % count, origin[2]),
                        color,
                    );
                }
            } else if let DebugShape::Cylinder {
                origin,
                half_height,
                ..
            } = shape
            {
                let bottom = origin[2] - *half_height;
                let top = origin[2] + *half_height;
                for i in 0..count {
                    let next = (i + 1) % count;
                    push(point(i, bottom), point(next, bottom), color);
                    push(point(i, top), point(next, top), color);
                    push(point(i, bottom), point(i, top), color);
                }
            }
        }
        DebugShape::Sphere { origin, radius } => {
            let stacks = ((4.0f64 + *radius / 32.0).min(10.0)).trunc() as i64;
            let slices = ((6.0f64 + *radius / 32.0).min(16.0)).trunc() as i64;
            // Guards against 0/1 which would make `ring` undefined; TS assumes
            // positive radius. Fall back to 2/3 like the guest port.
            let stacks = if stacks < 2 { 2 } else { stacks as usize };
            let slices = if slices < 3 { 3 } else { slices as usize };
            let ring = |stack: usize, slice: usize| -> Vec3 {
                let phi = std::f64::consts::PI * (stack as f64 + 1.0) / stacks as f64;
                let theta = std::f64::consts::PI * 2.0 * slice as f64 / slices as f64;
                let v = [phi.sin() * theta.cos(), phi.sin() * theta.sin(), phi.cos()];
                add(*origin, scale(v, *radius))
            };
            let north = add(*origin, [0.0, 0.0, *radius]);
            let south = sub(*origin, [0.0, 0.0, *radius]);
            for i in 0..slices {
                let next = (i + 1) % slices;
                let r0_i = ring(0, i);
                let r0_next = ring(0, next);
                let rs_i = ring(stacks - 2, i);
                let rs_next = ring(stacks - 2, next);
                push(north, r0_next, color);
                push(r0_next, r0_i, color);
                push(r0_i, north, color);
                push(south, rs_i, color);
                push(rs_i, rs_next, color);
                push(rs_next, south, color);
            }
            for j in 0..stacks.saturating_sub(2) {
                for i in 0..slices {
                    let next = (i + 1) % slices;
                    push(ring(j, i), ring(j, next), color);
                    push(ring(j, next), ring(j + 1, next), color);
                    push(ring(j + 1, next), ring(j + 1, i), color);
                    push(ring(j + 1, i), ring(j, i), color);
                }
            }
        }
        DebugShape::Arrow {
            start,
            end,
            size,
            cap_color,
        } => {
            arrow_fn(&mut lines, *start, *end, *size, *cap_color);
        }
        DebugShape::Ray {
            origin,
            direction,
            length,
            size,
        } => {
            let end = add(*origin, scale(*direction, *length));
            arrow_fn(&mut lines, *origin, end, *size, color);
        }
    }
    lines
}

/// `q2DebugShape(shape, color, lifetimeSeconds, depthTest)`.
pub fn q2_debug_shape(
    shape: DebugShape,
    color: Vec4,
    lifetime_seconds: f64,
    depth_test: bool,
) -> Result<DebugShapesEvent, &'static str> {
    let lifetime_ms = rerelease_debug_lifetime(lifetime_seconds)?;
    let lines = debug_shape_lines(&shape, color, depth_test);
    Ok(DebugShapesEvent {
        kind: DEBUG_SHAPES_KIND,
        lines,
        lifetime_ms,
    })
}
