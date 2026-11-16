// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 alternate fly kernels. Pure core of
//! `src/content/q2/foundation/monsters/alternate-fly-state.ts`,
//! `alternate-fly.ts` (`steerQ2AlternateFly` decision steps and
//! `idealHover` sampling, decomposed over caller-gathered trace,
//! random, contents and visibility results).
//!
//! Host remainder: steer orchestration (state mutation order,
//! trace/random/point-contents service calls in source order with
//! source short-circuit gathers) and `alternateFlyStep` (rerelease
//! random presence check, body/goal reads, `game.move` writes) stay
//! host-bound; the live composition lives in
//! `q2_alternate_fly_live`. Fly state storage
//! (`createAlternateFlyState`) lives in `q2_monster_types` /
//! `q2_monster_checkpoint`.

fn f(value: f64) -> f64 {
    f32::from_le_bytes((value as f32).to_le_bytes()) as f64
}
fn fmin(a: f64, b: f64) -> f64 {
    if a < b {
        a
    } else if b < a {
        b
    } else {
        a
    }
}
fn fmax(a: f64, b: f64) -> f64 {
    if a > b {
        a
    } else if b > a {
        b
    } else {
        a
    }
}

/// Fly position deadline window: 3000..=10000 ms.
pub const FLY_TIME_MIN_MS: i64 = 3000;
pub const FLY_TIME_MAX_MS: i64 = 10000;
/// Fit bounds.
pub const FLY_FIT: f64 = 8.0;
/// Solid mask: 1|2|0x20000.
pub const FLY_SOLID_MASK: i32 = 1 | 2 | 0x20000;
/// Water gate flag.
pub const FLY_WATER_FLAG: i32 = 2;
/// Water level gate.
pub const FLY_WATER_LEVEL: i32 = 3;
/// Flying gate flag (`flags & 1`).
pub const FLY_FLYING_FLAG: i32 = 1;
/// Water contents bit (`pointContents & 32`).
pub const FLY_WATER_CONTENTS: i32 = 32;
/// Step visible-enemy trace mask: 1|8|16.
pub const FLY_VISIBLE_MASK: i32 = 1 | 8 | 16;
/// Recovery reroll window: 1000 ms.
pub const FLY_RECOVERY_MS: i64 = 1000;
/// Fallback enemy view height in the step visibility trace.
pub const FLY_DEFAULT_VIEW_HEIGHT: f64 = 22.0;
/// World up.
pub const FLY_UP: [f64; 3] = [0.0, 0.0, 1.0];
/// Zero vector (`zeroVec3`).
pub const FLY_ZERO: [f64; 3] = [0.0, 0.0, 0.0];
/// Fit trace bounds: +/-8 on every axis.
pub const FLY_FIT_BOUNDS: ([f64; 3], [f64; 3]) =
    ([-FLY_FIT, -FLY_FIT, -FLY_FIT], [FLY_FIT, FLY_FIT, FLY_FIT]);
/// Pi constant (binary32).
pub fn pi_f() -> f64 {
    f(std::f64::consts::PI)
}

/// Yaw of a vector: degrees, 0..360.
pub fn vec_yaw(vector: [f64; 3]) -> f64 {
    if vector[0] == 0.0 {
        return if vector[1] == 0.0 {
            0.0
        } else if vector[1] > 0.0 {
            90.0
        } else {
            270.0
        };
    }
    let pi = pi_f();
    let angle = f(f(vector[1].atan2(vector[0])) * f(180.0 / pi));
    if angle < 0.0 {
        f(angle + 360.0)
    } else {
        angle
    }
}
/// Pitch of a vector: degrees, negated.
pub fn vec_pitch(vector: [f64; 3]) -> f64 {
    if vector[0] == 0.0 && vector[1] == 0.0 {
        return if vector[2] > 0.0 { -90.0 } else { -270.0 };
    }
    let pi = pi_f();
    let forward = f(f(f(vector[0] * vector[0]) + f(vector[1] * vector[1])).sqrt());
    let angle = f(f(vector[2].atan2(forward)) * f(180.0 / pi));
    -(if angle < 0.0 { f(angle + 360.0) } else { angle })
}
/// Fly deadline: round(now*1000) + page milliseconds.
pub fn fly_deadline(now: f64, offset_ms: i64) -> f64 {
    (((now * 1000.0).round() as i64).wrapping_add(offset_ms) as f64) / 1000.0
}
/// Fly minimum/maximum clamp helpers.
pub fn fly_clamp(value: f64, low: f64, high: f64) -> f64 {
    fmax(fmin(value, high), low)
}

// ---------------------------------------------------------------------------
// Vector helpers (`alternate-fly.ts` file-private `add`/`sub`/`scale`/
// `scaled`/`dot`/`nonzero`/`nan`/`normal`/`slerp`). Every arithmetic
// step rounds through binary32 exactly where the source calls `f`.
// ---------------------------------------------------------------------------

/// Component sum.
pub fn vec_add(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [f(a[0] + b[0]), f(a[1] + b[1]), f(a[2] + b[2])]
}
/// Component difference.
pub fn vec_sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [f(a[0] - b[0]), f(a[1] - b[1]), f(a[2] - b[2])]
}
/// Scalar product; the scalar itself is not pre-rounded.
pub fn vec_scale(a: [f64; 3], b: f64) -> [f64; 3] {
    [f(a[0] * b), f(a[1] * b), f(a[2] * b)]
}
/// Component-wise product (`scaled`).
pub fn vec_mul(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [f(a[0] * b[0]), f(a[1] * b[1]), f(a[2] * b[2])]
}
/// Dot product, rounded after each product and partial sum.
pub fn vec_dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    f(f(f(a[0] * b[0]) + f(a[1] * b[1])) + f(a[2] * b[2]))
}
/// Any component non-zero (NaN counts as non-zero, -0 does not).
pub fn vec_nonzero(v: [f64; 3]) -> bool {
    v[0] != 0.0 || v[1] != 0.0 || v[2] != 0.0
}
/// Any component NaN.
pub fn vec_has_nan(v: [f64; 3]) -> bool {
    v[0].is_nan() || v[1].is_nan() || v[2].is_nan()
}
/// Unit direction + length; zero length passes the vector through.
pub fn vec_normal(v: [f64; 3]) -> ([f64; 3], f64) {
    let length = f(vec_dot(v, v).sqrt());
    if length == 0.0 {
        (v, length)
    } else {
        (vec_scale(v, f(1.0 / length)), length)
    }
}
/// Spherical lerp. Near-parallel inputs (including NaN products,
/// which fail the `> f(0.9995)` test) take the angle/sine branch;
/// otherwise weights are `f(1 - t)` and the unrounded `t`.
pub fn vec_slerp(from: [f64; 3], to: [f64; 3], t: f64) -> [f64; 3] {
    let product = vec_dot(from, to);
    let mut a = f(1.0 - t);
    let mut b = t;
    if !(product.abs() > f(0.9995)) {
        let angle = f(product.acos());
        let sine = f(angle.sin());
        a = f(f(f(f(1.0 - t) * angle).sin()) / sine);
        b = f(f(f(t * angle).sin()) / sine);
    }
    vec_add(vec_scale(from, a), vec_scale(to, b))
}

/// Raised point (`add(point, {0, 0, height})`).
pub fn fly_raised(point: [f64; 3], height: f64) -> [f64; 3] {
    vec_add(point, [0.0, 0.0, height])
}

// ---------------------------------------------------------------------------
// Steer decision steps (`steerQ2AlternateFly` / `idealHover`), in
// source order. Service results (random draws, trace fractions/ends,
// point contents, enemy visibility) arrive as parameters; callers
// must gather them lazily in source order so short-circuited draws
// and traces stay ungathered exactly as in the source.
// ---------------------------------------------------------------------------

/// Swimming hold: swim flag set above deep water keeps the body
/// velocity and yields no pitch, before any ideal refresh.
pub fn fly_holds_for_water(flags: i32, water_level: i32) -> bool {
    (flags & FLY_WATER_FLAG) != 0 && water_level < FLY_WATER_LEVEL
}
/// Ideal refresh gate: deadline reached, or a pinned flyer lost
/// sight of its enemy. Gather `visible_enemy` only when the enemy
/// and pin hold and the deadline has not already fired.
pub fn fly_needs_ideal_refresh(
    fly_position_time: f64,
    now: f64,
    has_enemy: bool,
    fly_pinned: bool,
    visible_enemy: bool,
) -> bool {
    fly_position_time <= now || (has_enemy && fly_pinned && !visible_enemy)
}
/// `idealHover` zero gate: no enemy for a non-medic, or any
/// combat-point / sound-target / hint-path / pathing override.
pub fn fly_ideal_is_zero(
    has_enemy: bool,
    medic: bool,
    combat_point: bool,
    has_sound_target: bool,
    hint_path: bool,
    has_pathing: bool,
) -> bool {
    (!has_enemy && !medic) || combat_point || has_sound_target || hint_path || has_pathing
}
/// Hover theta bound: `random.float(f(2 * pi))` gathers in
/// `[0, fly_hover_max_theta())`.
pub fn fly_hover_max_theta() -> f64 {
    f(2.0 * pi_f())
}
/// Hover phi from one gathered draw: above gathers
/// `random.float(f(0.3))` over `f(0.7)`, buzzard/medic gathers
/// `random.float()`, otherwise `random.float(-1, 1)` scaled by
/// `f(0.06)`; the arccosine rounds once at the end.
pub fn fly_hover_phi(fly_above: bool, fly_buzzard: bool, medic: bool, draw: f64) -> f64 {
    let cosine = if fly_above {
        f(f(0.7) + draw)
    } else if fly_buzzard || medic {
        draw
    } else {
        f(draw * f(0.06))
    };
    f(cosine.acos())
}
/// Ideal hover offset: spherical unit vector at (`theta`, `phi`)
/// scaled by the gathered min/max distance draw.
pub fn fly_ideal_hover(theta: f64, phi: f64, distance: f64) -> [f64; 3] {
    let sine = f(phi.sin());
    let unit = [
        f(sine * f(theta.cos())),
        f(sine * f(theta.sin())),
        f(phi.cos()),
    ];
    vec_scale(unit, distance)
}
/// Pathing target: second move point while traversal is pending.
pub fn fly_pathing_target(
    first_move_point: [f64; 3],
    second_move_point: [f64; 3],
    traversal_pending: bool,
) -> [f64; 3] {
    if traversal_pending {
        second_move_point
    } else {
        first_move_point
    }
}
/// Enemy target gate: live enemy with no combat point, sound
/// target or lost sight (pathing already outranks this branch).
/// This is the only branch with a non-zero target velocity.
pub fn fly_uses_enemy_target(
    has_enemy: bool,
    combat_point: bool,
    has_sound_target: bool,
    lost_sight: bool,
) -> bool {
    has_enemy && !combat_point && !has_sound_target && !lost_sight
}
/// No-target coast: bleed speed toward zero by the fly
/// acceleration without crossing it.
pub fn fly_coast_speed(current_speed: f64, fly_acceleration: f64) -> f64 {
    if current_speed > 0.0 {
        fmax(0.0, f(current_speed - fly_acceleration))
    } else if current_speed < 0.0 {
        fmin(0.0, f(current_speed + fly_acceleration))
    } else {
        current_speed
    }
}
/// Coast velocity: unchanged body velocity when the coast left
/// the speed exactly equal, else direction rescaled. This early
/// steered result yields no pitch, like the swimming hold.
pub fn fly_coast_velocity(
    body_velocity: [f64; 3],
    direction: [f64; 3],
    coast_speed: f64,
    initial_length: f64,
) -> [f64; 3] {
    if coast_speed == initial_length {
        body_velocity
    } else {
        vec_scale(direction, coast_speed)
    }
}
/// Wanted-is-target override for the wanted position: pathing,
/// combat point, sound target or lost sight (sound included,
/// unlike the later direct-turn test).
pub fn fly_wanted_is_target(
    has_pathing: bool,
    combat_point: bool,
    has_sound_target: bool,
    lost_sight: bool,
) -> bool {
    has_pathing || combat_point || has_sound_target || lost_sight
}
/// Wanted position: pinned ideal, bare target under the override,
/// else target led by a quarter-second of target velocity plus
/// the ideal hover offset.
pub fn fly_wanted_position(
    target: [f64; 3],
    target_velocity: [f64; 3],
    fly_ideal_position: [f64; 3],
    fly_pinned: bool,
    wanted_is_target: bool,
) -> [f64; 3] {
    if fly_pinned {
        fly_ideal_position
    } else if wanted_is_target {
        target
    } else {
        vec_add(
            vec_add(target, vec_scale(target_velocity, f(0.25))),
            fly_ideal_position,
        )
    }
}
/// Fit trace application: an all-solid fit keeps the wanted
/// position, otherwise the trace end replaces it. The fit traces
/// target -> wanted with `FLY_FIT_BOUNDS` / `FLY_SOLID_MASK`.
pub fn fly_fit_position(wanted_position: [f64; 3], fit_end: [f64; 3], all_solid: bool) -> [f64; 3] {
    if all_solid {
        wanted_position
    } else {
        fit_end
    }
}
/// Wanted difference with in-bounds z flattened (strict bounds).
pub fn fly_wanted_difference(
    wanted_position: [f64; 3],
    body_origin: [f64; 3],
    bounds_min_z: f64,
    bounds_max_z: f64,
) -> [f64; 3] {
    let mut difference = vec_sub(wanted_position, body_origin);
    if difference[2] > bounds_min_z && difference[2] < bounds_max_z {
        difference[2] = 0.0;
    }
    difference
}
/// Ideal yaw tracking: manual steering keeps the current value.
pub fn fly_ideal_yaw(
    target: [f64; 3],
    body_origin: [f64; 3],
    manual_steering: bool,
    current_ideal_yaw: f64,
) -> f64 {
    if manual_steering {
        current_ideal_yaw
    } else {
        vec_yaw(vec_normal(vec_sub(target, body_origin)).0)
    }
}
/// Yaw forward/right pair from the body yaw angle (z is -0).
pub fn fly_forward_right(angles_y: f64) -> ([f64; 3], [f64; 3]) {
    let angle = f(angles_y * f(f(pi_f() * 2.0) / 360.0));
    let sine = f(angle.sin());
    let cosine = f(angle.cos());
    ([cosine, sine, -0.0], [sine, -cosine, -0.0])
}
/// Obstruction trace end: one acceleration step along the wanted
/// direction, traced with the body bounds / `FLY_SOLID_MASK`.
pub fn fly_obstruction_end(
    body_origin: [f64; 3],
    wanted_direction: [f64; 3],
    fly_acceleration: f64,
) -> [f64; 3] {
    vec_add(body_origin, vec_scale(wanted_direction, fly_acceleration))
}
/// Obstruction gate: trace blocked before a quarter of the step.
pub fn fly_is_obstructed(fraction: f64) -> bool {
    fraction < f(0.25)
}
/// Clear-trace test: the fraction reached the end exactly.
pub fn fly_trace_clear(fraction: f64) -> bool {
    fraction == 1.0
}
/// Dodge probe end heights: one acceleration past each z bound.
/// Each probe traces the raised start (`fly_raised` by the bound
/// itself) to the wanted position as a point, plus the body
/// bounds from its origin to the raised end height, both with
/// `FLY_SOLID_MASK`; bottom gathers before top.
pub fn fly_dodge_end_heights(
    bounds_min_z: f64,
    bounds_max_z: f64,
    fly_acceleration: f64,
) -> (f64, f64) {
    (
        f(bounds_min_z - fly_acceleration),
        f(bounds_max_z + fly_acceleration),
    )
}
/// Dodge side starts (left, right) around the front point,
/// component-scaled by the max bounds. Gathered only when the
/// bottom/top probes agree; left traces before right, each to
/// the wanted position as a point with `FLY_SOLID_MASK`.
pub fn fly_dodge_side_starts(
    body_origin: [f64; 3],
    forward: [f64; 3],
    right: [f64; 3],
    bounds_max: [f64; 3],
) -> ([f64; 3], [f64; 3]) {
    let front = vec_add(body_origin, vec_mul(forward, bounds_max));
    let side = vec_mul(right, bounds_max);
    (vec_sub(front, side), vec_add(front, side))
}
/// Obstruction dodge: agreeing height probes fall to the side
/// probes (open side wins, both/neither takes the source plane
/// normal), otherwise step toward the open height; the result
/// is always renormalized.
pub fn fly_dodge_direction(
    wanted_direction: [f64; 3],
    right: [f64; 3],
    source_plane_normal: [f64; 3],
    bottom_visible: bool,
    top_visible: bool,
    left_visible: bool,
    right_visible: bool,
) -> [f64; 3] {
    let dodged = if bottom_visible == top_visible {
        if left_visible != right_visible {
            if right_visible {
                vec_add(wanted_direction, right)
            } else {
                vec_sub(wanted_direction, right)
            }
        } else {
            source_plane_normal
        }
    } else if top_visible {
        vec_add(wanted_direction, FLY_UP)
    } else {
        vec_sub(wanted_direction, FLY_UP)
    };
    vec_normal(dodged).0
}
/// Direct steering: thrusters unpinned, pathing, combat point
/// or lost sight (sound target excluded, unlike the wanted
/// position override).
pub fn fly_is_direct(
    fly_thrusters: bool,
    fly_pinned: bool,
    has_pathing: bool,
    combat_point: bool,
    lost_sight: bool,
) -> bool {
    (fly_thrusters && !fly_pinned) || has_pathing || combat_point || lost_sight
}
/// Turn factor: direct flight already facing the wanted
/// direction turns at `f(0.45)`, else the speed-scaled blend
/// capped at 1 (zero fly speed flows through as Inf/NaN).
pub fn fly_turn_factor(
    direct: bool,
    direction: [f64; 3],
    wanted_direction: [f64; 3],
    current_speed: f64,
    fly_speed: f64,
) -> f64 {
    if direct && vec_dot(direction, wanted_direction) > 0.0 {
        f(0.45)
    } else {
        fmin(1.0, f(f(0.84) + f(f(0.08) * f(current_speed / fly_speed))))
    }
}
/// Starting final direction: current heading when moving,
/// else the wanted direction outright.
pub fn fly_initial_direction(direction: [f64; 3], wanted_direction: [f64; 3]) -> [f64; 3] {
    if vec_nonzero(direction) {
        direction
    } else {
        wanted_direction
    }
}
/// Water avoidance activity: swimmers always, flyers only above
/// deep water. Gather point contents only when this holds.
pub fn fly_avoids_water(flags: i32, water_level: i32) -> bool {
    let swimming = (flags & FLY_WATER_FLAG) != 0;
    let flying = (flags & FLY_FLYING_FLAG) != 0;
    swimming || (flying && water_level < FLY_WATER_LEVEL)
}
/// Contents probe point: one current-speed step ahead.
pub fn fly_water_probe(
    body_origin: [f64; 3],
    wanted_direction: [f64; 3],
    current_speed: f64,
) -> [f64; 3] {
    vec_add(body_origin, vec_scale(wanted_direction, current_speed))
}
/// Water contents test for the gathered probe contents.
pub fn fly_contents_is_water(contents: i32) -> bool {
    (contents & FLY_WATER_CONTENTS) != 0
}
/// Bad heading: swimmers leaving water, dry flyers entering it.
pub fn fly_is_bad_direction(flags: i32, water_level: i32, water_ahead: bool) -> bool {
    if (flags & FLY_WATER_FLAG) != 0 {
        !water_ahead
    } else {
        (flags & FLY_FLYING_FLAG) != 0 && water_level < FLY_WATER_LEVEL && water_ahead
    }
}
/// Recovery reroll gate: strictly past the stored deadline.
pub fn fly_needs_recovery_roll(fly_recovery_time: f64, now: f64) -> bool {
    fly_recovery_time < now
}
/// Recovery deadline: one second past `now` on the page clock.
pub fn fly_recovery_deadline(now: f64) -> f64 {
    fly_deadline(now, FLY_RECOVERY_MS)
}
/// Recovery direction from three `random.float(-1, 1)` draws in
/// x, y, z order, normalized (zero draws pass through).
pub fn fly_recovery_direction(draws: [f64; 3]) -> [f64; 3] {
    vec_normal(draws).0
}
/// Slerp gate: a moving heading and a positive turn factor.
pub fn fly_should_slerp(direction: [f64; 3], turn_factor: f64) -> bool {
    vec_nonzero(direction) && turn_factor > 0.0
}
/// Turned heading: slerp by the rounded complement, renormalized.
pub fn fly_slerp_direction(
    direction: [f64; 3],
    wanted_direction: [f64; 3],
    turn_factor: f64,
) -> [f64; 3] {
    vec_normal(vec_slerp(direction, wanted_direction, f(1.0 - turn_factor))).0
}
/// Speed factor: full without an enemy or when direct, zero
/// when the wanted heading is behind a moving flyer, else the
/// wanted-distance ratio capped at 1; bad headings reverse it.
/// `wanted_length` is the pre-dodge difference length.
#[allow(clippy::too_many_arguments)]
pub fn fly_speed_factor(
    has_enemy: bool,
    direct: bool,
    forward: [f64; 3],
    wanted_direction: [f64; 3],
    direction: [f64; 3],
    wanted_length: f64,
    fly_speed: f64,
    bad_direction: bool,
) -> f64 {
    let mut factor = if !has_enemy || direct {
        1.0
    } else if vec_dot(forward, wanted_direction) < -0.25 && vec_nonzero(direction) {
        0.0
    } else {
        fmin(1.0, f(wanted_length / fly_speed))
    };
    if bad_direction {
        factor = -factor;
    }
    factor
}
/// Step acceleration: doubled when the final heading still
/// diverges from the wanted heading past the quarter dot.
pub fn fly_step_acceleration(
    final_direction: [f64; 3],
    wanted_direction: [f64; 3],
    fly_acceleration: f64,
) -> f64 {
    if vec_dot(final_direction, wanted_direction) < f(0.25) {
        f(fly_acceleration * 2.0)
    } else {
        fly_acceleration
    }
}
/// Wanted speed: manual steering holds still.
pub fn fly_wanted_speed(manual_steering: bool, fly_speed: f64, speed_factor: f64) -> f64 {
    if manual_steering {
        0.0
    } else {
        f(fly_speed * speed_factor)
    }
}
/// Speed step toward the wanted speed without overshoot. The
/// steered velocity is then `vec_scale(final_direction, speed)`.
pub fn fly_step_speed(current_speed: f64, wanted_speed: f64, acceleration: f64) -> f64 {
    if current_speed > wanted_speed {
        fmax(wanted_speed, f(current_speed - acceleration))
    } else if current_speed < wanted_speed {
        fmin(wanted_speed, f(current_speed + acceleration))
    } else {
        current_speed
    }
}
/// Buzzard/medic pitch: eased a frame-scaled quarter-turn rate
/// toward the target elevation (short way around); every other
/// steered result levels to pitch 0.
#[allow(clippy::too_many_arguments)]
pub fn fly_buzzard_pitch(
    has_enemy: bool,
    fly_buzzard: bool,
    medic: bool,
    body_origin: [f64; 3],
    target: [f64; 3],
    body_pitch: f64,
    frame_seconds: f64,
) -> f64 {
    if !(has_enemy && (fly_buzzard || medic)) {
        return 0.0;
    }
    let mut desired = -vec_pitch(vec_normal(vec_sub(body_origin, target)).0);
    if f(desired - body_pitch) > 180.0 {
        desired = f(desired - 360.0);
    }
    if f(desired - body_pitch) < -180.0 {
        desired = f(desired + 360.0);
    }
    f(body_pitch + f(f(f(frame_seconds) * 4.0) * f(desired - body_pitch)))
}
/// Step visibility endpoints (start, end): eye points over each
/// origin, enemy eye falling back to `FLY_DEFAULT_VIEW_HEIGHT`.
/// Traced as points with `FLY_VISIBLE_MASK`; visible is
/// `fly_trace_clear` on the fraction.
pub fn fly_visible_points(
    body_origin: [f64; 3],
    view_height: f64,
    enemy_origin: [f64; 3],
    enemy_view_height: Option<f64>,
) -> ([f64; 3], [f64; 3]) {
    (
        fly_raised(body_origin, view_height),
        fly_raised(
            enemy_origin,
            enemy_view_height.unwrap_or(FLY_DEFAULT_VIEW_HEIGHT),
        ),
    )
}

#[cfg(test)]
mod q2_fly_tests {
    use super::*;

    #[test]
    fn angles() {
        assert_eq!(vec_yaw([1.0, 0.0, 0.0]), 0.0);
        assert_eq!(vec_yaw([0.0, 1.0, 0.0]), 90.0);
        assert_eq!(vec_yaw([0.0, -1.0, 0.0]), 270.0);
        assert_eq!(vec_yaw([0.0, 0.0, 0.0]), 0.0);
        assert_eq!(vec_pitch([0.0, 0.0, 1.0]), -90.0);
        assert_eq!(vec_pitch([0.0, 0.0, -1.0]), -270.0);
        let pitch = vec_pitch([1.0, 0.0, 1.0]);
        assert_eq!(pitch, -45.0);
    }

    #[test]
    fn deadlines() {
        assert_eq!(FLY_TIME_MIN_MS, 3000);
        assert_eq!(FLY_TIME_MAX_MS, 10000);
        assert_eq!(FLY_FIT, 8.0);
        assert_eq!(FLY_SOLID_MASK, 1 | 2 | 0x20000);
        assert_eq!(fly_deadline(1.5, 3000), 4.5);
        assert_eq!(fly_clamp(50.0, 0.0, 100.0), 50.0);
        assert_eq!(fly_clamp(150.0, 0.0, 100.0), 100.0);
        assert_eq!(fly_clamp(-5.0, 0.0, 100.0), 0.0);
        assert!((pi_f() - std::f64::consts::PI).abs() < 1e-7);
    }
}
