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
    (if speed == 0.0 { EYE_SPEED_DEFAULT } else { speed }) * frame_seconds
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
pub fn eye_wanted_tracking(body_origin: [f64; 3], body_angles: [f64; 3], offset: [f64; 3], target_origin: [f64; 3]) -> [f64; 3] {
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
    vec_add(body_origin, vec_scale(vec_sub(target_origin, body_origin), fraction))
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
