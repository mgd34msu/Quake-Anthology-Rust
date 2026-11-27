// SPDX-License-Identifier: GPL-2.0-or-later
//! NEEDS-LIB-REGISTRATION: add `pub mod q2_rerelease_q64;` to lib.rs (orchestrator step).
//! Q2 rerelease Q64 kernels. Pure core of
//! `src/content/q2/rerelease/q64/index.ts`
//! (`Q2RereleaseQ64`: `target_camera`, `func_eye`, `func_spinning`,
//! eye/camera/dummy thinks). Pure decision kernels; the host owns
//! mutation, scheduling, and emission. Angle math mirrors the TS
//! `angleVectorsRule(..., "native")` / `vectorToAnglesRule(..., "native")`
//! double forms in f64.

/// Spawn classnames handled by `Q2RereleaseQ64::spawn` (TS order).
pub const Q64_CLASSNAMES: &[&str] = &["target_camera", "func_eye", "func_spinning"];
/// Think callback keys (`Q2RereleaseQ64::callbacks`), TS order.
pub const Q64_THINK: &[&str] = &[
    "rr.func_eye_setup",
    "rr.func_eye_think",
    "rr.func_spinning_think",
    "rr.update_target_camera",
    "rr.target_camera_dummy_think",
];
/// Use callback keys (`Q2RereleaseQ64::callbacks`).
pub const Q64_USE: &[&str] = &["rr.use_target_camera"];
/// Spinning speed default (`speed ||= 100`).
pub const SPINNING_SPEED_DEFAULT: f64 = 100.0;
/// Spinning damage default (`damage ||= 2`).
pub const SPINNING_DAMAGE_DEFAULT: i32 = 2;
/// Eye damage radius default (`radius || 512`).
pub const EYE_RADIUS_DEFAULT: f64 = 512.0;
/// Eye speed default (`speed || 45`).
pub const EYE_SPEED_DEFAULT: f64 = 45.0;
/// Eye wait (`entity.wait = 1`).
pub const EYE_WAIT: f64 = 1.0;
/// Eye vision-cone default (`vision_cone || 0.5`).
pub const EYE_CONE_DEFAULT: f64 = 0.5;
/// Camera next-leg speed default (`next.speed || 55`).
pub const CAMERA_NEXT_SPEED: f64 = 55.0;
/// Dummy/camera alpha floor (`1 / 255`).
pub const ALPHA_FLOOR: f64 = 1.0 / 255.0;
/// Eye/camera/dummy setup step (seconds).
pub const Q64_SETUP_DELAY: f64 = 0.1;
/// Camera skip hackflag (spawnflag field `hackflags & 64`).
pub const CAMERA_SKIP_HACK: i32 = 64;
/// Camera end-of-unit hackflag (`hackflags & 128`).
pub const CAMERA_EOO_HACK: i32 = 128;
/// Camera fade-leg hackflag (`hackflags & 2`).
pub const CAMERA_FADE_HACK: i32 = 2;
/// Eye one-shot use flag (`spawnflags & 0x20000`).
pub const EYE_USED_FLAG: i32 = 0x20000;
/// Dummy spawn render flags.
pub const DUMMY_RENDER_FLAGS: i32 = 1;
/// Camera segment progress factor (`frameSeconds * 0.8`).
pub const CAMERA_PROGRESS: f64 = 0.8;

/// `func_eye` source state (`EyeState`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EyeState {
    pub neutral_angles: [f64; 3],
    pub eye_position: [f64; 3],
    pub vision_cone: f64,
}

/// `target_camera` source state (`CameraState`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CameraState {
    pub remaining: f64,
    pub distance: f64,
    pub speed: f64,
    pub angles: [f64; 3],
}

/// `target_camera_dummy` state (`DummyState`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DummyState {
    pub fading: bool,
    pub fade_duration: f64,
    pub fade_remaining: f64,
}

fn vec_add(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn vec_sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn vec_scale(a: [f64; 3], s: f64) -> [f64; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}
fn vec_dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn vec_length(a: [f64; 3]) -> f64 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}
fn vec_normalize(a: [f64; 3]) -> [f64; 3] {
    let len = vec_length(a);
    if len == 0.0 {
        a
    } else {
        vec_scale(a, 1.0 / len)
    }
}

/// `angleVectorsRule(angles, "native")` forward/right/up in f64.
pub fn native_vectors(angles: [f64; 3]) -> ([f64; 3], [f64; 3], [f64; 3]) {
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

/// `vectorToAnglesRule(value, "native")` in f64 (wrapped pitch).
pub fn native_vector_to_angles(value: [f64; 3]) -> [f64; 3] {
    if value[0] == 0.0 && value[1] == 0.0 {
        return [if value[2] > 0.0 { -90.0 } else { -270.0 }, 0.0, 0.0];
    }
    let mut yaw = value[1].atan2(value[0]) * 180.0 / std::f64::consts::PI;
    if yaw < 0.0 {
        yaw += 360.0;
    }
    let mut pitch = value[2].atan2(value[0].hypot(value[1])) * 180.0 / std::f64::consts::PI;
    if pitch < 0.0 {
        pitch += 360.0;
    }
    [-pitch, yaw, 0.0]
}

/// Q64-local `anglemod` (`65536`-quantized angle wrap).
pub fn q64_anglemod(angle: f64) -> f64 {
    ((angle * 65536.0 / 360.0).trunc() as i64 & 0xffff) as f64 * 360.0 / 65536.0
}

/// Q64 `turn`: shortest-path step with the 180-degree wrap.
pub fn q64_turn(current: f64, ideal: f64, speed: f64) -> f64 {
    let current = q64_anglemod(current);
    let mut step = ideal - current;
    if ideal > current && step >= 180.0 {
        step -= 360.0;
    } else if ideal <= current && step <= -180.0 {
        step += 360.0;
    }
    q64_anglemod(current + step.max(-speed).min(speed))
}

/// Whether Q64 handles a classname (host falls through on false).
pub fn q64_spawn(classname: &str) -> bool {
    Q64_CLASSNAMES.contains(&classname)
}

/// `target_camera` is removed in deathmatch instead of spawned.
pub fn camera_removed_in_deathmatch(deathmatch: bool) -> bool {
    deathmatch
}

/// `func_spinning` speed default (`speed ||= 100`).
pub fn spinning_speed(speed: f64) -> f64 {
    if speed == 0.0 {
        SPINNING_SPEED_DEFAULT
    } else {
        speed
    }
}

/// `func_spinning` damage default (`damage ||= 2`).
pub fn spinning_damage(damage: i32) -> i32 {
    if damage == 0 {
        SPINNING_DAMAGE_DEFAULT
    } else {
        damage
    }
}

/// `func_spinning` retarget delay (`1 + random * 5`).
pub fn spinning_retarget_delay(random: f64) -> f64 {
    1.0 + random * 5.0
}

/// `func_spinning` retarget component (`decel + random * (speed - decel)`).
pub fn spinning_component(decel: f64, speed: f64, random: f64) -> f64 {
    decel + random * (speed - decel)
}

/// `func_spinning` angular step toward the wanted value.
pub fn spinning_step(current: f64, wanted: f64, accel: f64) -> f64 {
    if current < wanted {
        wanted.min(current + accel)
    } else {
        wanted.max(current - accel)
    }
}

/// `func_eye` damage radius (`radius || 512`).
pub fn eye_radius(radius: f64) -> f64 {
    if radius == 0.0 {
        EYE_RADIUS_DEFAULT
    } else {
        radius
    }
}

/// `func_eye` speed: `(speed || 45) * frameSeconds`.
pub fn eye_speed(speed: f64, frame_seconds: f64) -> f64 {
    (if speed == 0.0 {
        EYE_SPEED_DEFAULT
    } else {
        speed
    }) * frame_seconds
}

/// `func_eye` vision cone (`vision_cone || 0.5`).
pub fn eye_vision_cone(cone: f64) -> f64 {
    if cone == 0.0 {
        EYE_CONE_DEFAULT
    } else {
        cone
    }
}

/// `func_eye` setup branch: a `pathtarget` schedules `eyeSetup`.
pub fn eye_needs_setup(pathtarget: &str) -> bool {
    !pathtarget.is_empty()
}

/// `func_eye` no-pathtarget transform: `(movedir, eye_position)`.
pub fn eye_transform(point: [f64; 3], neutral_angles: [f64; 3]) -> ([f64; 3], [f64; 3]) {
    let (forward, right, up) = native_vectors(neutral_angles);
    let eye = vec_add(
        vec_add(vec_scale(forward, point[0]), vec_scale(right, point[1])),
        vec_scale(up, point[2]),
    );
    (forward, eye)
}

/// `func_eye` `eyeSetup`: `eye_position = target - body` (target found).
pub fn eye_setup_position(target_origin: [f64; 3], body_origin: [f64; 3]) -> [f64; 3] {
    vec_sub(target_origin, body_origin)
}

/// `func_eye` spawn movedir after setup (`normalize(eye_position)`).
pub fn eye_setup_movedir(eye_position: [f64; 3]) -> [f64; 3] {
    vec_normalize(eye_position)
}

/// `func_eye` facing dot: `dot(normalize(direction), movedir)`.
pub fn eye_facing(direction: [f64; 3], movedir: [f64; 3]) -> f64 {
    vec_dot(vec_normalize(direction), movedir)
}

/// `func_eye` closest-player candidate gate: in cone, in range, nearer.
pub fn eye_candidate(
    facing: f64,
    vision_cone: f64,
    distance: f64,
    damage_radius: f64,
    closest_distance: f64,
) -> bool {
    facing >= vision_cone && distance < damage_radius && distance < closest_distance
}

/// `func_eye` one-shot `useTargets` gate (`spawnflags & 0x20000 == 0`).
pub fn eye_use_gate(spawnflags: i32) -> bool {
    (spawnflags & EYE_USED_FLAG) == 0
}

/// `func_eye` eye world point: `origin + forward*x + right*y + up*z`.
pub fn eye_world_point(body_origin: [f64; 3], body_angles: [f64; 3], offset: [f64; 3]) -> [f64; 3] {
    let (forward, right, up) = native_vectors(body_angles);
    vec_add(
        body_origin,
        vec_add(
            vec_add(vec_scale(forward, offset[0]), vec_scale(right, offset[1])),
            vec_scale(up, offset[2]),
        ),
    )
}

/// `func_eye` wanted angles when tracking: look from the eye at the target.
pub fn eye_wanted_tracking(
    body_origin: [f64; 3],
    body_angles: [f64; 3],
    offset: [f64; 3],
    target_origin: [f64; 3],
) -> [f64; 3] {
    let eye = eye_world_point(body_origin, body_angles, offset);
    native_vector_to_angles(vec_normalize(vec_sub(target_origin, eye)))
}

/// `func_eye` lost-target gate: idle back to neutral after `wait`.
pub fn eye_returns_neutral(timestamp: f64, now: f64) -> bool {
    timestamp <= now
}

/// `func_eye` lost-target frame (0 when idle, 2 when tracking).
pub fn eye_frame(tracking: bool) -> i32 {
    if tracking {
        2
    } else {
        0
    }
}

/// `func_eye` tracking deadline (`now + wait`).
pub fn eye_tracking_deadline(now: f64, wait: f64) -> f64 {
    now + wait
}

/// Camera `lookAt` math: angles from `origin` toward the target. The
/// host resolves the first `pathtarget`; an absent target keeps the
/// previous angles (TS `return previous`).
pub fn look_at(origin: [f64; 3], target_origin: [f64; 3]) -> [f64; 3] {
    let delta = vec_sub(target_origin, origin);
    let planar = delta[0].hypot(delta[1]);
    if planar == 0.0 {
        return [if delta[2] > 0.0 { -90.0 } else { 90.0 }, 0.0, 0.0];
    }
    [
        -delta[2].atan2(planar) * 180.0 / std::f64::consts::PI,
        delta[1].atan2(delta[0]) * 180.0 / std::f64::consts::PI,
        0.0,
    ]
}

/// Camera skip gate: `hackflags & 64`, past 2s, a player pressing buttons.
pub fn camera_skip(hackflags: i32, now: f64, any_buttons: bool) -> bool {
    (hackflags & CAMERA_SKIP_HACK) != 0 && now > 2.0 && any_buttons
}

/// Camera distance for a leg (`length(target - origin)`).
pub fn camera_distance(origin: [f64; 3], target_origin: [f64; 3]) -> f64 {
    vec_length(vec_sub(target_origin, origin))
}

/// Camera leg progress (`remaining -= speed * frameSeconds * 0.8`).
pub fn camera_remaining(remaining: f64, speed: f64, frame_seconds: f64) -> f64 {
    remaining - speed * frame_seconds * CAMERA_PROGRESS
}

/// Camera leg fraction (`1 - remaining / distance`, guarded).
pub fn camera_fraction(remaining: f64, distance: f64) -> f64 {
    if distance == 0.0 {
        1.0
    } else {
        1.0 - remaining / distance
    }
}

/// Camera interpolated origin (`body + (target - body) * fraction`).
pub fn camera_origin(body_origin: [f64; 3], target_origin: [f64; 3], fraction: f64) -> [f64; 3] {
    vec_add(
        body_origin,
        vec_scale(vec_sub(target_origin, body_origin), fraction),
    )
}

/// Camera/dummy alpha from a fraction (`max(1/255, fraction)`).
pub fn camera_alpha(fraction: f64) -> f64 {
    ALPHA_FLOOR.max(fraction)
}

/// Camera next-leg speed (`next.speed || 55`).
pub fn camera_next_speed(speed: f64) -> f64 {
    if speed == 0.0 {
        CAMERA_NEXT_SPEED
    } else {
        speed
    }
}

/// Camera fade-leg gate (`hackflags & 2` on the arrived leg).
pub fn camera_fade_leg(hackflags: i32) -> bool {
    (hackflags & CAMERA_FADE_HACK) != 0
}

/// Camera end-of-unit gate (`hackflags & 128` on spawn).
pub fn camera_end_of_unit(hackflags: i32) -> bool {
    (hackflags & CAMERA_EOO_HACK) != 0
}

/// Camera music gate: `sounds != 0` emits a music track.
pub fn camera_music(sounds: f64) -> bool {
    sounds != 0.0
}

/// Camera music track (`String(sounds)`).
pub fn camera_music_track(sounds: f64) -> String {
    sounds.to_string()
}

/// Dummy fade step (`max(0, fadeRemaining - 0.1)`).
pub fn dummy_fade_remaining(remaining: f64) -> f64 {
    (remaining - Q64_SETUP_DELAY).max(0.0)
}

/// Dummy alpha (`max(1/255, remaining / duration)`, 0-duration guards).
pub fn dummy_alpha(remaining: f64, duration: f64) -> f64 {
    if duration == 0.0 {
        0.0
    } else {
        ALPHA_FLOOR.max(remaining / duration)
    }
}

/// Dummy removal gate: source gone or fade state missing.
pub fn dummy_removed(has_source: bool, has_state: bool) -> bool {
    !has_source || !has_state
}

/// `func_spinning` retarget gate: `timestamp <= now`.
pub fn spinning_retarget_gate(timestamp: f64, now: f64) -> bool {
    timestamp <= now
}

/// `func_spinning` retarget deadline: `now + 1 + random * 5`.
pub fn spinning_retarget_timestamp(now: f64, random: f64) -> f64 {
    now + spinning_retarget_delay(random)
}

/// `func_spinning` sign flip: `random < 0.5 ? -value : value`.
pub fn spinning_signed(value: f64, random: f64) -> f64 {
    if random < 0.5 {
        -value
    } else {
        value
    }
}

/// `func_spinning` retarget `movedir`: per-axis
/// `decel + component_random * (speed - decel)` with an independent sign
/// draw per axis (component draws first, then sign draws, TS order).
pub fn spinning_movedir(
    decel: f64,
    speed: f64,
    component_randoms: [f64; 3],
    sign_randoms: [f64; 3],
) -> [f64; 3] {
    let component = |axis: usize| spinning_component(decel, speed, component_randoms[axis]);
    [
        spinning_signed(component(0), sign_randoms[0]),
        spinning_signed(component(1), sign_randoms[1]),
        spinning_signed(component(2), sign_randoms[2]),
    ]
}

/// `func_spinning` angular velocity step toward `movedir` by `accel`.
pub fn spinning_angular_velocity(current: [f64; 3], wanted: [f64; 3], accel: f64) -> [f64; 3] {
    [
        spinning_step(current[0], wanted[0], accel),
        spinning_step(current[1], wanted[1], accel),
        spinning_step(current[2], wanted[2], accel),
    ]
}

/// `func_eye` player validity gate: connected with a readable body.
pub fn eye_player_valid(connected: bool, has_target: bool) -> bool {
    connected && has_target
}

/// `func_eye` abort gate: the eye is no longer live after the one-shot use.
pub fn eye_aborted(is_live: bool) -> bool {
    !is_live
}

/// `func_eye` `eyeSetup` target gate: present keeps the computed
/// `eye_position`; absent only emits the bad-target diagnostic.
pub fn eye_setup_uses_target(target_found: bool) -> bool {
    target_found
}

/// `func_eye` wanted angles: tracking angles while tracking, neutral
/// angles once idle past `wait`, otherwise hold the current angles.
pub fn eye_wanted(
    body_angles: [f64; 3],
    neutral_angles: [f64; 3],
    tracking: bool,
    tracking_wanted: [f64; 3],
    timestamp: f64,
    now: f64,
) -> [f64; 3] {
    if tracking {
        tracking_wanted
    } else if eye_returns_neutral(timestamp, now) {
        neutral_angles
    } else {
        body_angles
    }
}

/// `func_eye` move angles: `turn` pitch/yaw toward `wanted`, roll held.
pub fn eye_turn_angles(body_angles: [f64; 3], wanted: [f64; 3], speed: f64) -> [f64; 3] {
    [
        q64_turn(body_angles[0], wanted[0], speed),
        q64_turn(body_angles[1], wanted[1], speed),
        body_angles[2],
    ]
}

/// `lookAt` with the missing-target fallback (`return previous`).
pub fn look_at_or(previous: [f64; 3], origin: [f64; 3], target: Option<[f64; 3]>) -> [f64; 3] {
    match target {
        Some(target_origin) => look_at(origin, target_origin),
        None => previous,
    }
}

/// `target_camera` use target gate: an empty `target` returns undefined.
pub fn camera_activate_target(target: &str) -> bool {
    !target.is_empty()
}

/// `target_camera` dummy gate: activator exists and is a player.
pub fn camera_dummy_gate(has_source: bool, is_player: bool) -> bool {
    has_source && is_player
}

/// `target_camera_dummy` fresh state (`fading = false`, zero timers).
pub fn dummy_initial_state() -> DummyState {
    DummyState {
        fading: false,
        fade_duration: 0.0,
        fade_remaining: 0.0,
    }
}

/// `target_camera` cancel gate: skipped or the leg target is gone.
pub fn camera_cancel_gate(skip: bool, has_target: bool) -> bool {
    skip || !has_target
}

/// `target_camera` killtarget gate: fires `killtarget` on cancel.
pub fn camera_uses_killtarget(killtarget: &str) -> bool {
    !killtarget.is_empty()
}

/// `target_camera` leg-arrival gate: `remaining <= 0`.
pub fn camera_leg_complete(remaining: f64) -> bool {
    remaining <= 0.0
}

/// `target_camera` next-leg gate: the arrived target names a successor.
pub fn camera_has_next(target: &str) -> bool {
    !target.is_empty()
}

/// `target_camera` fade-leg start: `fading` with both timers at `wait`.
pub fn camera_fade_started(wait: f64) -> DummyState {
    DummyState {
        fading: true,
        fade_duration: wait,
        fade_remaining: wait,
    }
}

/// `target_camera` dummy alpha gate: dummy exists and is fading.
pub fn camera_dummy_alpha_gate(has_dummy: bool, fading: bool) -> bool {
    has_dummy && fading
}

/// `target_camera_dummy` grounded flag (`ground !== null`).
pub fn dummy_grounded(has_ground: bool) -> bool {
    has_ground
}

// ---------------------------------------------------------------------------
// Live state + checkpoint (`Q2RereleaseQ64::capture`/`restore`). The
// checkpoint type itself (`Q2RereleaseQ64Checkpoint` in
// `q2_missionpack_state`, also the `q64` leg of
// `Q2RereleaseModuleCheckpoint` there) is reused, not duplicated here.
// ---------------------------------------------------------------------------

use std::collections::HashMap;

use crate::q2_checkpoint::{checkpoint_error, SavedActor};
use crate::q2_missionpack_state::{
    ActorId, Q2RereleaseQ64Checkpoint, Q64CameraState, Q64DummyState, Q64EyeState,
};

/// Live Q64 state (`Q2RereleaseQ64` eye/camera/dummy maps).
#[derive(Clone, Debug, Default)]
pub struct Q2RereleaseQ64State {
    pub eyes: HashMap<ActorId, EyeState>,
    pub cameras: HashMap<ActorId, CameraState>,
    pub dummies: HashMap<ActorId, DummyState>,
}

impl Q2RereleaseQ64State {
    /// `capture()`: deep-copies the eye/camera/dummy maps with saved actor
    /// ids (`structuredClone` legs; the state values are `Copy`).
    pub fn capture(&self) -> Q2RereleaseQ64Checkpoint {
        let mut checkpoint = Q2RereleaseQ64Checkpoint {
            eyes: Vec::new(),
            cameras: Vec::new(),
            dummies: Vec::new(),
        };
        for (actor, state) in &self.eyes {
            checkpoint.eyes.push((
                SavedActor {
                    slot: actor.0,
                    generation: actor.1,
                },
                Q64EyeState {
                    neutral_angles: state.neutral_angles,
                    eye_position: state.eye_position,
                    vision_cone: state.vision_cone,
                },
            ));
        }
        for (actor, state) in &self.cameras {
            checkpoint.cameras.push((
                SavedActor {
                    slot: actor.0,
                    generation: actor.1,
                },
                Q64CameraState {
                    remaining: state.remaining,
                    distance: state.distance,
                    speed: state.speed,
                    angles: state.angles,
                },
            ));
        }
        for (actor, state) in &self.dummies {
            checkpoint.dummies.push((
                SavedActor {
                    slot: actor.0,
                    generation: actor.1,
                },
                Q64DummyState {
                    fade_remaining: state.fade_remaining,
                    fade_duration: state.fade_duration,
                    fading: state.fading,
                },
            ));
        }
        checkpoint
    }

    /// `restore(game, checkpoint)`: clears, then re-admits each saved
    /// actor through `restoreQ2Actor` (`resolve` fails the whole restore).
    pub fn restore(
        &mut self,
        checkpoint: &Q2RereleaseQ64Checkpoint,
        resolve: &impl Fn(&SavedActor) -> Option<ActorId>,
    ) -> Result<(), String> {
        self.eyes.clear();
        self.cameras.clear();
        self.dummies.clear();
        for (saved, state) in &checkpoint.eyes {
            let actor = resolve(saved).ok_or_else(|| checkpoint_error(saved))?;
            self.eyes.insert(
                actor,
                EyeState {
                    neutral_angles: state.neutral_angles,
                    eye_position: state.eye_position,
                    vision_cone: state.vision_cone,
                },
            );
        }
        for (saved, state) in &checkpoint.cameras {
            let actor = resolve(saved).ok_or_else(|| checkpoint_error(saved))?;
            self.cameras.insert(
                actor,
                CameraState {
                    remaining: state.remaining,
                    distance: state.distance,
                    speed: state.speed,
                    angles: state.angles,
                },
            );
        }
        for (saved, state) in &checkpoint.dummies {
            let actor = resolve(saved).ok_or_else(|| checkpoint_error(saved))?;
            self.dummies.insert(
                actor,
                DummyState {
                    fading: state.fading,
                    fade_duration: state.fade_duration,
                    fade_remaining: state.fade_remaining,
                },
            );
        }
        Ok(())
    }
}
