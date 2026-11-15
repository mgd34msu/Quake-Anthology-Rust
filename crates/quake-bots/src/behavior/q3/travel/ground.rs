// SPDX-License-Identifier: GPL-2.0-or-later
//! Ground and air travel from id Software's botlib `be_ai_move.c`.
//! Port of `bots/behavior/q3/travel/ground.ts`.

use quake_contracts::math::Vec3;
use quake_core::math::{add3, dot3, length3, normalize3, scale3, sub3, vec3};

use crate::behavior::q3::movement_state::{
    BotMoveFlag, BotMoveResult, BotMoveResultFlag, BotMoveState,
};
use crate::behavior::q3::travel::controller::{BotTravelHost, TravelStep};
use crate::behavior::q3::travel::TravelReachability;

fn f(value: f64) -> f64 {
    value as f32 as f64
}

fn horizontal(from: Vec3, to: Vec3) -> Vec3 {
    vec3(to.x - from.x, to.y - from.y, 0.0)
}

fn ma(origin: Vec3, distance: f64, direction: Vec3) -> Vec3 {
    add3(origin, scale3(direction, distance as f32))
}

pub fn travel_walk<
    'a,
    's,
    H: BotTravelHost + crate::behavior::q3::navigation::SourceBotNavigationHost,
>(
    step: &mut TravelStep<'a, 's, H>,
    state: &mut BotMoveState,
    reach: &TravelReachability,
) -> BotMoveResult {
    let mut result = BotMoveResult::new();
    let mut direction = horizontal(state.origin(), reach.start);
    let mut distance = length3(direction) as f64;
    direction = normalize3(direction);
    let waypoint = reach.graph_edge.source.is_constructed();
    if !waypoint {
        step.check_blocked(state, direction, true, &mut result);
    }
    if waypoint
        && state
            .walk_edge()
            .is_some_and(|edge| edge != &reach.graph_edge)
    {
        state.set_walk_edge(None);
    }
    if waypoint && distance < 10.0 {
        state.set_walk_edge(Some(reach.graph_edge.clone()));
    }
    if distance < 10.0 || (waypoint && state.walk_edge().is_some()) {
        direction = horizontal(state.origin(), reach.end);
        distance = length3(direction) as f64;
        direction = normalize3(direction);
    }
    if waypoint {
        step.check_blocked(state, direction, true, &mut result);
    }
    if (step.area_presence(reach.area) & 2) == 0 && distance < 20.0 {
        step.actions().crouch(state.client() as usize);
    }
    let gap = step.gap_distance(state.origin(), direction, state.entity_num());
    let speed = if (state.move_flags() & BotMoveFlag::Walk as i32) != 0 {
        if gap > 0.0 {
            f(200.0 - f(180.0 - f(1.0 * gap)))
        } else {
            200.0
        }
    } else {
        if gap > 0.0 {
            f(400.0 - f(360.0 - f(2.0 * gap)))
        } else {
            400.0
        }
    };
    if (state.move_flags() & BotMoveFlag::Walk as i32) != 0 {
        step.actions().walk(state.client() as usize);
    }
    step.actions()
        .r#move(state.client() as usize, direction, speed as f32);
    result.move_direction = direction;
    result
}

pub fn finish_travel_walk<
    'a,
    's,
    H: BotTravelHost + crate::behavior::q3::navigation::SourceBotNavigationHost,
>(
    step: &mut TravelStep<'a, 's, H>,
    state: &mut BotMoveState,
    reach: &TravelReachability,
) -> BotMoveResult {
    let mut result = BotMoveResult::new();
    let direction = horizontal(state.origin(), reach.end);
    let distance = (length3(direction) as f64).min(100.0);
    let normalized = normalize3(direction);
    step.actions().r#move(
        state.client() as usize,
        normalized,
        f(400.0 - f(400.0 - f(3.0 * distance))) as f32,
    );
    result.move_direction = normalized;
    result
}

pub fn travel_crouch<
    'a,
    's,
    H: BotTravelHost + crate::behavior::q3::navigation::SourceBotNavigationHost,
>(
    step: &mut TravelStep<'a, 's, H>,
    state: &mut BotMoveState,
    reach: &TravelReachability,
) -> BotMoveResult {
    let mut result = BotMoveResult::new();
    let direction = normalize3(horizontal(state.origin(), reach.end));
    step.check_blocked(state, direction, true, &mut result);
    step.actions().crouch(state.client() as usize);
    step.actions()
        .r#move(state.client() as usize, direction, 400.0);
    result.move_direction = direction;
    result
}

pub fn travel_barrier_jump<
    'a,
    's,
    H: BotTravelHost + crate::behavior::q3::navigation::SourceBotNavigationHost,
>(
    step: &mut TravelStep<'a, 's, H>,
    state: &mut BotMoveState,
    reach: &TravelReachability,
) -> BotMoveResult {
    let mut result = BotMoveResult::new();
    let horizontal_direction = horizontal(state.origin(), reach.start);
    let distance = length3(horizontal_direction) as f64;
    let direction = normalize3(horizontal_direction);
    step.check_blocked(state, direction, true, &mut result);
    if distance < 9.0 {
        step.actions().jump(state.client() as usize);
    } else {
        step.actions().r#move(
            state.client() as usize,
            direction,
            f(360.0 - f(360.0 - f(6.0 * distance.min(60.0)))) as f32,
        );
    }
    result.move_direction = direction;
    result
}

pub fn finish_travel_barrier_jump<
    'a,
    's,
    H: BotTravelHost + crate::behavior::q3::navigation::SourceBotNavigationHost,
>(
    step: &mut TravelStep<'a, 's, H>,
    state: &mut BotMoveState,
    reach: &TravelReachability,
) -> BotMoveResult {
    let mut result = BotMoveResult::new();
    if state.velocity().z < 250.0 {
        let direction = normalize3(horizontal(state.origin(), reach.end));
        step.check_blocked(state, direction, true, &mut result);
        step.actions()
            .r#move(state.client() as usize, direction, 400.0);
        result.move_direction = direction;
    }
    result
}

pub fn travel_swim<
    'a,
    's,
    H: BotTravelHost + crate::behavior::q3::navigation::SourceBotNavigationHost,
>(
    step: &mut TravelStep<'a, 's, H>,
    state: &mut BotMoveState,
    reach: &TravelReachability,
) -> BotMoveResult {
    let mut result = BotMoveResult::new();
    let direction = normalize3(sub3(reach.start, state.origin()));
    step.check_blocked(state, direction, true, &mut result);
    step.actions()
        .r#move(state.client() as usize, direction, 400.0);
    result.move_direction = direction;
    result.ideal_view_angles = step.vector_to_angles(direction);
    result.flags |= BotMoveResultFlag::SwimView as i32;
    result
}

pub fn travel_water_jump<
    'a,
    's,
    H: BotTravelHost + crate::behavior::q3::navigation::SourceBotNavigationHost,
>(
    step: &mut TravelStep<'a, 's, H>,
    state: &mut BotMoveState,
    reach: &TravelReachability,
) -> BotMoveResult {
    let mut result = BotMoveResult::new();
    let offset = sub3(reach.end, state.origin());
    let horizontal_distance = length3(vec3(offset.x, offset.y, 0.0)) as f64;
    let direction = normalize3(vec3(
        offset.x,
        offset.y,
        offset.z + (15.0 + step.random_centered() * 40.0) as f32,
    ));
    step.actions().move_forward(state.client() as usize);
    if horizontal_distance < 40.0 {
        step.actions().move_up(state.client() as usize);
    }
    result.ideal_view_angles = step.vector_to_angles(direction);
    result.flags |= BotMoveResultFlag::MovementView as i32;
    result.move_direction = direction;
    result
}

pub fn finish_travel_water_jump<
    'a,
    's,
    H: BotTravelHost + crate::behavior::q3::navigation::SourceBotNavigationHost,
>(
    step: &mut TravelStep<'a, 's, H>,
    state: &mut BotMoveState,
    reach: &TravelReachability,
) -> BotMoveResult {
    let mut result = BotMoveResult::new();
    if (state.move_flags() & BotMoveFlag::WaterJump as i32) != 0 {
        return result;
    }
    if (step.point_contents(vec3(
        state.origin().x,
        state.origin().y,
        state.origin().z - 32.0,
    )) & 56)
        == 0
    {
        return result;
    }
    let offset = sub3(reach.end, state.origin());
    let x = f(offset.x as f64 + step.random_centered() * 10.0);
    let y = f(offset.y as f64 + step.random_centered() * 10.0);
    let z = f(offset.z as f64 + (70.0 + step.random_centered() * 10.0));
    let direction = normalize3(vec3(x as f32, y as f32, z as f32));
    step.actions()
        .r#move(state.client() as usize, direction, 400.0);
    result.ideal_view_angles = step.vector_to_angles(direction);
    result.flags |= BotMoveResultFlag::MovementView as i32;
    result.move_direction = direction;
    result
}

pub fn travel_walk_off_ledge<
    'a,
    's,
    H: BotTravelHost + crate::behavior::q3::navigation::SourceBotNavigationHost,
>(
    step: &mut TravelStep<'a, 's, H>,
    state: &mut BotMoveState,
    reach: &TravelReachability,
) -> BotMoveResult {
    let mut result = BotMoveResult::new();
    step.check_blocked(
        state,
        normalize3(sub3(reach.start, state.origin())),
        true,
        &mut result,
    );
    let reach_distance = length3(horizontal(reach.start, reach.end)) as f64;
    let start_direction = horizontal(state.origin(), reach.start);
    let distance = length3(start_direction) as f64;
    let mut direction = normalize3(start_direction);
    let speed = if distance < 48.0 {
        direction = normalize3(horizontal(state.origin(), reach.end));
        if reach_distance < 20.0 {
            100.0
        } else {
            let (success, velocity) = step.jump_speed(reach.start, reach.end, 0.0);
            if success {
                velocity
            } else {
                400.0
            }
        }
    } else if reach_distance < 20.0 {
        f(400.0 - f(256.0 - f(4.0 * distance.min(64.0))))
    } else {
        400.0
    };
    step.check_blocked(state, direction, true, &mut result);
    step.actions()
        .r#move(state.client() as usize, direction, speed as f32);
    result.move_direction = direction;
    result
}

pub fn finish_travel_walk_off_ledge<
    'a,
    's,
    H: BotTravelHost + crate::behavior::q3::navigation::SourceBotNavigationHost,
>(
    step: &mut TravelStep<'a, 's, H>,
    state: &mut BotMoveState,
    reach: &TravelReachability,
) -> BotMoveResult {
    let mut result = BotMoveResult::new();
    let direction = sub3(reach.end, state.origin());
    step.check_blocked(state, direction, true, &mut result);
    let horizontal_direction = horizontal(state.origin(), reach.end);
    let distance = length3(horizontal_direction) as f64;
    let end = if distance > 16.0 {
        ma(reach.end, 16.0, normalize3(horizontal_direction))
    } else {
        reach.end
    };
    let (controlled, control_direction, control_speed) = step.air_control(state, end);
    let move_direction = if controlled {
        control_direction
    } else {
        normalize3(vec3(direction.x, direction.y, 0.0))
    };
    step.actions().r#move(
        state.client() as usize,
        move_direction,
        if controlled { control_speed } else { 400.0 } as f32,
    );
    result.move_direction = move_direction;
    result
}

/// The third Jump body is the active source implementation; the first two are comments.
pub fn travel_jump<
    'a,
    's,
    H: BotTravelHost + crate::behavior::q3::navigation::SourceBotNavigationHost,
>(
    step: &mut TravelStep<'a, 's, H>,
    state: &mut BotMoveState,
    reach: &TravelReachability,
) -> BotMoveResult {
    let mut result = BotMoveResult::new();
    let mut run_start = step.jump_run_start(state, reach);
    let mut direction = normalize3(horizontal(reach.start, run_start));
    if !reach.graph_edge.source.is_constructed() {
        let start = vec3(reach.start.x, reach.start.y, reach.start.z + 1.0);
        run_start = ma(reach.start, 80.0, direction);
        let mut scan_distance = 0.0;
        while scan_distance < 80.0 {
            let end = ma(start, scan_distance + 10.0, direction);
            if step.point_area(vec3(end.x, end.y, end.z + 1.0)) != state.reach_area() {
                break;
            }
            scan_distance += 10.0;
        }
        if scan_distance < 80.0 {
            run_start = ma(reach.start, scan_distance, direction);
        }
    }
    let from_start = horizontal(reach.start, state.origin());
    let from_run_start = horizontal(run_start, state.origin());
    let start_distance = length3(from_start) as f64;
    let run_distance = length3(from_run_start) as f64;
    if dot3(normalize3(from_start), normalize3(from_run_start)) < -0.8 || run_distance < 5.0 {
        direction = normalize3(horizontal(state.origin(), reach.end));
        if start_distance < 24.0 {
            step.actions().jump(state.client() as usize);
        } else if start_distance < 32.0 {
            step.actions().delayed_jump(state.client() as usize);
        }
        step.actions()
            .r#move(state.client() as usize, direction, 600.0);
        state.set_jump_reach(state.last_reachability());
    } else {
        direction = normalize3(horizontal(state.origin(), run_start));
        step.actions().r#move(
            state.client() as usize,
            direction,
            f(400.0 - f(400.0 - f(5.0 * run_distance.min(80.0)))) as f32,
        );
    }
    result.move_direction = direction;
    result
}

pub fn finish_travel_jump<
    'a,
    's,
    H: BotTravelHost + crate::behavior::q3::navigation::SourceBotNavigationHost,
>(
    step: &mut TravelStep<'a, 's, H>,
    state: &mut BotMoveState,
    reach: &TravelReachability,
) -> BotMoveResult {
    let mut result = BotMoveResult::new();
    if state.jump_reach() == 0 {
        return result;
    }
    let offset = horizontal(state.origin(), reach.end);
    let distance = length3(offset) as f64;
    let direction = normalize3(offset);
    if dot3(direction, normalize3(horizontal(reach.start, reach.end))) < -0.5 && distance < 24.0 {
        return result;
    }
    step.actions()
        .r#move(state.client() as usize, direction, 800.0);
    result.move_direction = direction;
    result
}

pub fn travel_ladder<
    'a,
    's,
    H: BotTravelHost + crate::behavior::q3::navigation::SourceBotNavigationHost,
>(
    step: &mut TravelStep<'a, 's, H>,
    state: &mut BotMoveState,
    reach: &TravelReachability,
) -> BotMoveResult {
    let mut result = BotMoveResult::new();
    let direction = normalize3(sub3(reach.end, state.origin()));
    result.ideal_view_angles =
        step.vector_to_angles(vec3(direction.x, direction.y, 3.0 * direction.z));
    step.actions()
        .r#move(state.client() as usize, vec3(0.0, 0.0, 0.0), 0.0);
    step.actions().move_forward(state.client() as usize);
    result.flags |= BotMoveResultFlag::MovementView as i32;
    result.move_direction = direction;
    result
}

pub fn travel_teleport<
    'a,
    's,
    H: BotTravelHost + crate::behavior::q3::navigation::SourceBotNavigationHost,
>(
    step: &mut TravelStep<'a, 's, H>,
    state: &mut BotMoveState,
    reach: &TravelReachability,
) -> BotMoveResult {
    let mut result = BotMoveResult::new();
    if (state.move_flags() & BotMoveFlag::Teleported as i32) != 0 {
        return result;
    }
    let offset = if (state.move_flags() & BotMoveFlag::Swimming as i32) != 0 {
        sub3(reach.start, state.origin())
    } else {
        horizontal(state.origin(), reach.start)
    };
    let distance = length3(offset) as f64;
    let direction = normalize3(offset);
    step.check_blocked(state, direction, true, &mut result);
    step.actions().r#move(
        state.client() as usize,
        direction,
        if distance < 30.0 { 200.0 } else { 400.0 } as f32,
    );
    if (state.move_flags() & BotMoveFlag::Swimming as i32) != 0 {
        result.flags |= BotMoveResultFlag::SwimView as i32;
    }
    result.move_direction = direction;
    result
}

pub fn travel_jump_pad<
    'a,
    's,
    H: BotTravelHost + crate::behavior::q3::navigation::SourceBotNavigationHost,
>(
    step: &mut TravelStep<'a, 's, H>,
    state: &mut BotMoveState,
    reach: &TravelReachability,
) -> BotMoveResult {
    let mut result = BotMoveResult::new();
    let direction = normalize3(horizontal(state.origin(), reach.start));
    step.check_blocked(state, direction, true, &mut result);
    step.actions()
        .r#move(state.client() as usize, direction, 400.0);
    result.move_direction = direction;
    result
}

pub fn finish_travel_jump_pad<
    'a,
    's,
    H: BotTravelHost + crate::behavior::q3::navigation::SourceBotNavigationHost,
>(
    step: &mut TravelStep<'a, 's, H>,
    state: &mut BotMoveState,
    reach: &TravelReachability,
) -> BotMoveResult {
    let mut result = BotMoveResult::new();
    let (controlled, control_direction, control_speed) = step.air_control(state, reach.end);
    let direction = if controlled {
        control_direction
    } else {
        normalize3(horizontal(state.origin(), reach.end))
    };
    step.check_blocked(state, direction, true, &mut result);
    step.actions().r#move(
        state.client() as usize,
        direction,
        if controlled { control_speed } else { 400.0 } as f32,
    );
    result.move_direction = direction;
    result
}
