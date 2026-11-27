// SPDX-License-Identifier: GPL-2.0-or-later
//! Path-follow state + the move-along-a-path controller. Port of
//! `bots/behavior/rerelease/path-follow.ts`: turns a string-pulled point
//! list into forward/side/jump for one frame, notices when the bot has
//! stopped making progress so the brain can re-plan. Steers in the bot's
//! OWN frame (view forward/right), not the world's.

use super::data::botdata::BotMovementSettings;
use super::math::{angle_vectors, bvec_distance, bvec_distance_2d, clamp};
use super::nav::{nav_link_is_entity, nav_link_is_jump, steer_direction, NavGraphLink, NavPath};

pub use super::nav::BotTransportStep;
use super::rng::Xorshift32;

pub const BOT_RUN_SPEED: f64 = 320.0;
pub const BOT_WALK_SPEED: f64 = 160.0;
pub const BOT_POINT_REACHED: f64 = 32.0;
pub const BOT_TRAVERSAL_REACHED: f64 = 20.0;
pub const CORNER_TURN_DEGREES: f64 = 60.0;
pub const CORNER_SLOW_DISTANCE: f64 = 96.0;
pub const LIFT_BOARD_RADIUS: f64 = 48.0;
pub const LIFT_WAIT_SECONDS: f64 = 4.0;
pub const LEDGE_OVERSHOOT: f64 = 128.0;
pub const SWIM_AIR_RESERVE: f64 = 5.0;
pub const SWIM_SURFACE_PUSH: f64 = 0.7;

pub const BOT_PATH_NO_PATH: i32 = 0;
pub const BOT_PATH_MOVING: i32 = 1;
pub const BOT_PATH_ARRIVED: i32 = 2;
pub const BOT_PATH_STUCK: i32 = 3;

#[derive(Clone, Debug, PartialEq)]
pub struct BotPathState {
    pub path: Option<NavPath>,
    pub index: usize,
    pub stuck_origin: (f64, f64, f64),
    pub stuck_since: f64,
    pub stuck_count: i32,
    pub lift_wait_since: f64,
    pub lift_wait_z: f64,
    pub jump_ready_at: f64,
    pub planned_at: f64,
}

impl BotPathState {
    pub fn new() -> Self {
        BotPathState {
            index: 0,
            stuck_origin: (0.0, 0.0, 0.0),
            stuck_since: 0.0,
            stuck_count: 0,
            lift_wait_since: -1.0,
            lift_wait_z: 0.0,
            jump_ready_at: 0.0,
            planned_at: 0.0,
            path: None,
        }
    }

    pub fn clear(&mut self) {
        self.path = None;
        self.index = 0;
        self.stuck_count = 0;
        self.lift_wait_since = -1.0;
    }
}

pub fn set_path(
    state: &mut BotPathState,
    path: Option<NavPath>,
    origin: (f64, f64, f64),
    now: f64,
) {
    state.path = path;
    state.index = 0;
    // Skip the points the bot has already walked past.
    if let Some(path) = &state.path {
        while state.index + 1 < path.points.len() {
            let here = path.points[state.index];
            let next = path.points[state.index + 1];
            let back = (here.0 - origin.0) * (next.0 - origin.0)
                + (here.1 - origin.1) * (next.1 - origin.1);
            if back >= 0.0 {
                break;
            }
            if (here.2 - origin.2).abs() > 64.0 {
                break;
            }
            let next_link: Option<&NavGraphLink> = path.links[state.index + 1].as_ref();
            if let Some(link) = next_link {
                if nav_link_is_entity(link.link_type) || nav_link_is_jump(link.link_type) {
                    break;
                }
            }
            state.index += 1;
        }
    }
    state.stuck_origin = origin;
    state.stuck_since = now;
    state.stuck_count = 0;
    state.planned_at = now;
}

pub type BotTransportFn<'a> =
    dyn Fn(&NavGraphLink, (f64, f64, f64)) -> Option<BotTransportStep> + 'a;

pub struct BotMoveOutput {
    pub status: i32,
    pub forwardmove: f64,
    pub sidemove: f64,
    pub upmove: f64,
    pub jump: bool,
    pub riding: Option<bool>,
    pub target: Option<(f64, f64, f64)>,
    pub link: Option<NavGraphLink>,
}

impl BotMoveOutput {
    fn idle(status: i32) -> Self {
        BotMoveOutput {
            status,
            forwardmove: 0.0,
            sidemove: 0.0,
            upmove: 0.0,
            jump: false,
            riding: None,
            target: None,
            link: None,
        }
    }
}

pub struct BotFollowInput<'a> {
    pub transport: Option<&'a BotTransportFn<'a>>,
    pub origin: (f64, f64, f64),
    pub yaw: f64,
    pub on_ground: bool,
    pub water_level: i32,
    pub air_seconds: Option<f64>,
    pub air_above: bool,
    pub velocity: Option<(f64, f64, f64)>,
    pub now: f64,
    pub stuck_time: f64,
    pub run_speed: Option<f64>,
    pub walk_speed: Option<f64>,
}

pub fn follow_path(
    state: &mut BotPathState,
    input: &BotFollowInput,
    movement: &BotMovementSettings,
) -> BotMoveOutput {
    let Some(path) = state.path.clone() else {
        return BotMoveOutput::idle(BOT_PATH_NO_PATH);
    };
    if path.points.is_empty() {
        return BotMoveOutput::idle(BOT_PATH_NO_PATH);
    }

    // Retire every point already reached.
    while state.index < path.points.len() {
        let point = path.points[state.index];
        let link: Option<NavGraphLink> = path.links.get(state.index).cloned().flatten();
        let arriving_train: Option<NavGraphLink> = if state.index > 0 {
            path.links.get(state.index - 1).cloned().flatten()
        } else {
            None
        };
        if let Some(train) = &arriving_train {
            if train.link_type == 7 {
                let step = input.transport.and_then(|f| f(train, input.origin));
                match step {
                    Some(BotTransportStep::Move { approach, .. }) if !approach => {}
                    _ => break,
                }
            }
        }
        let tolerance = match &link {
            Some(l) if l.link_type != 0 => BOT_TRAVERSAL_REACHED,
            _ => BOT_POINT_REACHED,
        };
        if bvec_distance_2d(input.origin, point) <= tolerance
            && (input.origin.2 - point.2).abs() <= 64.0
        {
            state.index += 1;
            state.stuck_origin = input.origin;
            state.stuck_since = input.now;
            state.stuck_count = 0;
            continue;
        }
        break;
    }

    if state.index >= path.points.len() {
        return BotMoveOutput::idle(BOT_PATH_ARRIVED);
    }

    let mut target = path.points[state.index];
    let link: Option<NavGraphLink> = path.links.get(state.index).cloned().flatten();
    let previous_transport: Option<NavGraphLink> = if state.index > 0 {
        path.links.get(state.index - 1).cloned().flatten()
    } else {
        None
    };
    let train = match &link {
        Some(l) if l.link_type == 7 => Some(l.clone()),
        _ => match &previous_transport {
            Some(l) if l.link_type == 7 => Some(l.clone()),
            _ => None,
        },
    };
    if let Some(train) = &train {
        let step = input.transport.and_then(|f| f(train, input.origin));
        match step {
            None | Some(BotTransportStep::Unavailable) => {
                let mut out = BotMoveOutput::idle(BOT_PATH_STUCK);
                out.target = Some(target);
                out.link = Some(train.clone());
                return out;
            }
            Some(BotTransportStep::Wait) | Some(BotTransportStep::Ride) => {
                let riding = matches!(step, Some(BotTransportStep::Ride));
                if state.lift_wait_since < 0.0
                    || bvec_distance(input.origin, state.stuck_origin) > 8.0
                {
                    state.lift_wait_since = input.now;
                    state.stuck_origin = input.origin;
                }
                if input.now - state.lift_wait_since > LIFT_WAIT_SECONDS {
                    let mut out = BotMoveOutput::idle(BOT_PATH_STUCK);
                    out.target = Some(target);
                    out.link = Some(train.clone());
                    return out;
                }
                state.stuck_since = input.now;
                let mut out = BotMoveOutput::idle(BOT_PATH_MOVING);
                out.riding = Some(riding);
                out.target = Some(target);
                out.link = Some(train.clone());
                return out;
            }
            Some(BotTransportStep::Move {
                target: step_target,
                ..
            }) => {
                target = step_target;
                state.lift_wait_since = -1.0;
            }
        }
    }

    // Walk-off-ledge: steer past the landing point's shadow while grounded
    // well above it.
    if let Some(l) = &link {
        if l.link_type == 3 && input.on_ground && input.origin.2 - target.2 > 64.0 {
            let prev = if state.index > 0 {
                path.points[state.index - 1]
            } else {
                input.origin
            };
            let mut ax = target.0 - prev.0;
            let mut ay = target.1 - prev.1;
            let mut al = (ax * ax + ay * ay).sqrt();
            if al < 1.0 {
                if let Some(v) = input.velocity {
                    ax = v.0;
                    ay = v.1;
                    al = (ax * ax + ay * ay).sqrt();
                }
            }
            if al >= 1.0 {
                target = (
                    target.0 + (ax / al) * LEDGE_OVERSHOOT,
                    target.1 + (ay / al) * LEDGE_OVERSHOOT,
                    target.2,
                );
            }
        }
    }

    // Riding a lift: stand still on the plat until near the end's height.
    let prev_link: Option<NavGraphLink> = if state.index > 0 {
        path.links.get(state.index - 1).cloned().flatten()
    } else {
        None
    };
    let lift = match &link {
        Some(l) if l.link_type == 6 => Some(l.clone()),
        _ => match &prev_link {
            Some(l) if l.link_type == 6 => Some(l.clone()),
            _ => None,
        },
    };
    if let Some(lift) = &lift {
        if let Some(ride) = &lift.traversal {
            if input.on_ground {
                let below_end = ride.end.2 - input.origin.2 > 64.0;
                if below_end && bvec_distance_2d(input.origin, ride.start) <= LIFT_BOARD_RADIUS {
                    if state.lift_wait_since < 0.0
                        || (input.origin.2 - state.lift_wait_z).abs() > 8.0
                    {
                        state.lift_wait_since = input.now;
                        state.lift_wait_z = input.origin.2;
                    }
                    if input.now - state.lift_wait_since <= LIFT_WAIT_SECONDS {
                        state.stuck_origin = input.origin;
                        state.stuck_since = input.now;
                        let mut out = BotMoveOutput::idle(BOT_PATH_MOVING);
                        out.riding = Some(true);
                        out.target = Some(target);
                        out.link = link.clone();
                        return out;
                    }
                } else {
                    state.lift_wait_since = -1.0;
                }
            } else {
                state.lift_wait_since = -1.0;
            }
        } else {
            state.lift_wait_since = -1.0;
        }
    } else {
        state.lift_wait_since = -1.0;
    }
    // Progress check.
    if bvec_distance(input.origin, state.stuck_origin) > 24.0 {
        state.stuck_origin = input.origin;
        state.stuck_since = input.now;
    } else if input.now - state.stuck_since >= input.stuck_time {
        state.stuck_count += 1;
        state.stuck_origin = input.origin;
        state.stuck_since = input.now;
        let mut out = BotMoveOutput::idle(BOT_PATH_STUCK);
        out.target = Some(target);
        out.link = link.clone();
        return out;
    }

    let speed = if movement.walk_only {
        input.walk_speed.unwrap_or(BOT_WALK_SPEED)
    } else {
        input.run_speed.unwrap_or(BOT_RUN_SPEED)
    };
    let vectors = angle_vectors(0.0, input.yaw, 0.0);

    let swimming = input.water_level >= 2;
    let mut upmove = 0.0;
    let dir = if swimming {
        let dx = target.0 - input.origin.0;
        let dy = target.1 - input.origin.1;
        let dz = target.2 - input.origin.2;
        let len = (dx * dx + dy * dy + dz * dz).sqrt();
        let d = if len > 0.0 {
            (dx / len, dy / len, dz / len)
        } else {
            (0.0, 0.0, 0.0)
        };
        upmove = clamp(d.2 * speed, -speed, speed);
        if let Some(air) = input.air_seconds {
            if air < SWIM_AIR_RESERVE && input.air_above && d.2 > -0.5 {
                upmove = upmove.max(SWIM_SURFACE_PUSH * speed);
            }
        }
        d
    } else {
        steer_direction(input.origin, target)
    };

    // Slow for a sharp corner.
    let mut wish_speed = speed;
    if let Some(next) = path.points.get(state.index + 1) {
        if bvec_distance_2d(input.origin, target) < CORNER_SLOW_DISTANCE {
            let ax = target.0 - input.origin.0;
            let ay = target.1 - input.origin.1;
            let bx = next.0 - target.0;
            let by = next.1 - target.1;
            let la = (ax * ax + ay * ay).sqrt();
            let lb = (bx * bx + by * by).sqrt();
            if la > 1.0 && lb > 1.0 {
                let cos = (ax * bx + ay * by) / (la * lb);
                if cos < (CORNER_TURN_DEGREES * std::f64::consts::PI / 180.0).cos() {
                    wish_speed = wish_speed.min(input.walk_speed.unwrap_or(BOT_WALK_SPEED));
                }
            }
        }
    }

    // Cancel the sideways slide the bot already has (lateral part only).
    let mut wx = dir.0 * wish_speed;
    let mut wy = dir.1 * wish_speed;
    if let Some(v) = input.velocity {
        let along = v.0 * dir.0 + v.1 * dir.1;
        let lateral_x = v.0 - along * dir.0;
        let lateral_y = v.1 - along * dir.1;
        wx -= lateral_x;
        wy -= lateral_y;
        let wl = (wx * wx + wy * wy).sqrt();
        if wl > speed {
            wx *= speed / wl;
            wy *= speed / wl;
        }
    }

    let forwardmove = clamp(
        wx * vectors.forward.0 + wy * vectors.forward.1,
        -speed,
        speed,
    );
    let sidemove = clamp(wx * vectors.right.0 + wy * vectors.right.1, -speed, speed);

    // Q2 posture intents.
    let posture = link.clone().or(prev_link.clone());
    if let Some(p) = &posture {
        if p.link_type == 9 {
            upmove = -speed;
        }
        if p.link_type == 10 {
            upmove = clamp((target.2 - input.origin.2) * 4.0, -speed, speed);
        }
    }

    // Jump when the link says to, or when the next point is a step up.
    let mut jump = false;
    if input.on_ground {
        let needs_jump = match &link {
            Some(l) => nav_link_is_jump(l.link_type),
            None => false,
        };
        let step_up =
            target.2 - input.origin.2 > 24.0 && bvec_distance_2d(input.origin, target) < 96.0;
        let ladder_posture = match &posture {
            Some(p) => p.link_type == 10,
            None => false,
        };
        if needs_jump || (step_up && !ladder_posture) {
            jump = true;
        }
    }

    let mut out = BotMoveOutput::idle(BOT_PATH_MOVING);
    out.forwardmove = forwardmove;
    out.sidemove = sidemove;
    out.upmove = upmove;
    out.jump = jump;
    out.target = Some(target);
    out.link = link.clone();
    out
}

/**
 * The combat jump: `movement.jump_chance` percent, no more often than
 * `movement.jump_cooldown` seconds apart, and only when
 * `movement.allow_jumping_in_combat` is on. Rolls through the injected RNG.
 */
pub fn roll_combat_jump(
    state: &mut BotPathState,
    movement: &BotMovementSettings,
    rng: &mut Xorshift32,
    now: f64,
    on_ground: bool,
) -> bool {
    if !movement.allow_jumping_in_combat {
        return false;
    }
    if !on_ground {
        return false;
    }
    if now < state.jump_ready_at {
        return false;
    }
    state.jump_ready_at = now + movement.jump_cooldown;
    rng.random_chance(movement.jump_chance)
}

/** Straight-line steering with no path at all, for a target the bot can see. */
pub fn steer_direct(
    origin: (f64, f64, f64),
    yaw: f64,
    target: (f64, f64, f64),
    walk_only: bool,
    run_speed: f64,
    walk_speed: f64,
) -> (f64, f64) {
    let dir = steer_direction(origin, target);
    let speed = if walk_only { walk_speed } else { run_speed };
    let vectors = angle_vectors(0.0, yaw, 0.0);
    (
        clamp(
            (dir.0 * vectors.forward.0 + dir.1 * vectors.forward.1) * speed,
            -speed,
            speed,
        ),
        clamp(
            (dir.0 * vectors.right.0 + dir.1 * vectors.right.1) * speed,
            -speed,
            speed,
        ),
    )
}
