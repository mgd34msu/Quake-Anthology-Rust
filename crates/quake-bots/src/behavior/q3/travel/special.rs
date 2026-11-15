// SPDX-License-Identifier: GPL-2.0-or-later
//! Port of id Software's botlib `be_ai_move.c` mover, grapple and
//! weapon travel. Port of `bots/behavior/q3/travel/special.ts`.

use quake_contracts::math::Vec3;
use quake_core::math::{add3, dot3, length3, normalize3, sub3, vec3};

use crate::behavior::q3::movement_state::{
    BotMoveFlag, BotMoveResult, BotMoveResultFlag, BotMoveResultType, BotMoveState,
};
use crate::behavior::q3::travel::controller::BotTravelHost;
use crate::behavior::q3::travel::controller::TravelStep;
use crate::behavior::q3::travel::controller::TravelWeaponMode;
use crate::behavior::q3::travel::{movement_angle_difference, travel_type, TravelReachability};

fn f(value: f64) -> f64 {
    value as f32 as f64
}

fn mover_bottom_center<
    'a,
    's,
    H: BotTravelHost + crate::behavior::q3::navigation::SourceBotNavigationHost,
>(
    step: &TravelStep<'a, 's, H>,
    reach: &TravelReachability,
) -> Vec3 {
    let model = step
        .model_info(reach.face & 0xffff)
        .expect("Source mover has no shared entity/model binding");
    let middle = add3(model.bounds.min, model.bounds.max);
    vec3(
        model.origin.x + 0.5 * middle.x,
        model.origin.y + 0.5 * middle.y,
        reach.start.z,
    )
}

pub fn travel_elevator<
    'a,
    's,
    H: BotTravelHost + crate::behavior::q3::navigation::SourceBotNavigationHost,
>(
    step: &mut TravelStep<'a, 's, H>,
    state: &mut BotMoveState,
    reach: &TravelReachability,
) -> BotMoveResult {
    let mut result = BotMoveResult::new();
    if step.on_mover(state, reach) {
        // The source calls integer abs(), truncating the float subtraction first.
        if f(state.origin().z as f64 - reach.end.z as f64)
            .trunc()
            .abs()
            < step.variable("svMaxBarrier") as f64
        {
            let direction = normalize3(vec3(
                reach.end.x - state.origin().x,
                reach.end.y - state.origin().y,
                0.0,
            ));
            if !step.check_barrier_jump(state, direction, 100.0) {
                step.actions()
                    .r#move(state.client() as usize, direction, 400.0);
            }
            result.move_direction = direction;
        } else {
            let center = mover_bottom_center(step, reach);
            let offset = vec3(
                center.x - state.origin().x,
                center.y - state.origin().y,
                0.0,
            );
            let mut distance = length3(offset) as f64;
            let direction = normalize3(offset);
            if distance > 10.0 {
                if distance > 100.0 {
                    distance = 100.0;
                }
                step.actions().r#move(
                    state.client() as usize,
                    direction,
                    f(400.0 - f(400.0 - f(4.0 * distance))) as f32,
                );
                result.move_direction = direction;
            }
        }
        return result;
    }
    let mut direction = sub3(reach.end, state.origin());
    let mut distance = length3(direction) as f64;
    if distance < 64.0 {
        if distance > 60.0 {
            distance = 60.0;
        }
        let speed = f(360.0 - f(360.0 - f(6.0 * distance)));
        if ((state.move_flags() & BotMoveFlag::Swimming as i32) != 0
            || !step.check_barrier_jump(state, direction, 50.0))
            && speed > 5.0
        {
            step.actions()
                .r#move(state.client() as usize, direction, speed as f32);
        }
        result.move_direction = direction;
        if (state.move_flags() & BotMoveFlag::Swimming as i32) != 0 {
            result.flags |= BotMoveResultFlag::SwimView as i32;
        }
        state.set_reachability_time(0.0);
        return result;
    }
    let start_offset = sub3(reach.start, state.origin());
    let start_direction = if (state.move_flags() & BotMoveFlag::Swimming as i32) != 0 {
        start_offset
    } else {
        vec3(start_offset.x, start_offset.y, 0.0)
    };
    let start_distance = length3(start_direction) as f64;
    let first = normalize3(start_direction);
    if !step.mover_down(reach) {
        distance = start_distance;
        direction = first;
        step.check_blocked(state, direction, false, &mut result);
        if distance > 60.0 {
            distance = 60.0;
        }
        let speed = f(360.0 - f(360.0 - f(6.0 * distance)));
        if ((state.move_flags() & BotMoveFlag::Swimming as i32) == 0
            && !step.check_barrier_jump(state, direction, 50.0))
            && speed > 5.0
        {
            step.actions()
                .r#move(state.client() as usize, direction, speed as f32);
        }
        result.move_direction = direction;
        if (state.move_flags() & BotMoveFlag::Swimming as i32) != 0 {
            result.flags |= BotMoveResultFlag::SwimView as i32;
        }
        result.result_type = BotMoveResultType::ElevatorUp as i32;
        result.flags |= BotMoveResultFlag::Waiting as i32;
        return result;
    }
    let center_offset = sub3(mover_bottom_center(step, reach), state.origin());
    let center_direction = if (state.move_flags() & BotMoveFlag::Swimming as i32) != 0 {
        center_offset
    } else {
        vec3(center_offset.x, center_offset.y, 0.0)
    };
    let center_distance = length3(center_direction) as f64;
    let second = normalize3(center_direction);
    if start_distance < 20.0 || center_distance < start_distance || dot3(first, second) < 0.0 {
        distance = center_distance;
        direction = second;
    } else {
        distance = start_distance;
        direction = first;
    }
    step.check_blocked(state, direction, false, &mut result);
    if distance > 60.0 {
        distance = 60.0;
    }
    let speed = f(400.0 - f(400.0 - f(6.0 * distance)));
    if (state.move_flags() & BotMoveFlag::Swimming as i32) == 0
        && !step.check_barrier_jump(state, direction, 50.0)
    {
        step.actions()
            .r#move(state.client() as usize, direction, speed as f32);
    }
    result.move_direction = direction;
    if (state.move_flags() & BotMoveFlag::Swimming as i32) != 0 {
        result.flags |= BotMoveResultFlag::SwimView as i32;
    }
    result
}

pub fn finish_travel_elevator<
    'a,
    's,
    H: BotTravelHost + crate::behavior::q3::navigation::SourceBotNavigationHost,
>(
    step: &mut TravelStep<'a, 's, H>,
    state: &mut BotMoveState,
    reach: &TravelReachability,
) -> BotMoveResult {
    let result = BotMoveResult::new();
    let bottom_direction = sub3(mover_bottom_center(step, reach), state.origin());
    let top_direction = sub3(reach.end, state.origin());
    let direction = if bottom_direction.z.abs() < top_direction.z.abs() {
        bottom_direction
    } else {
        top_direction
    };
    step.actions()
        .r#move(state.client() as usize, normalize3(direction), 300.0);
    result
}

struct BobEnds {
    start: Vec3,
    end: Vec3,
    origin: Option<Vec3>,
}

fn func_bob_start_end<
    'a,
    's,
    H: BotTravelHost + crate::behavior::q3::navigation::SourceBotNavigationHost,
>(
    step: &TravelStep<'a, 's, H>,
    reach: &TravelReachability,
) -> BobEnds {
    let model = reach.face & 0xffff;
    let info = step.model_info(model);
    let origin = info.map(|m| m.origin);
    if origin.is_none() {
        step.print(
            1,
            &format!("BotFuncBobStartEnd: no entity with model {model}\n"),
        );
        return BobEnds {
            start: vec3(0.0, 0.0, 0.0),
            end: vec3(0.0, 0.0, 0.0),
            origin: None,
        };
    }
    let info = info.expect("Source bobbing mover has no shared model binding");
    let origin = info.origin;
    let bounds = info.bounds;
    let sum = add3(bounds.min, bounds.max);
    let middle = vec3(sum.x * 0.5, sum.y * 0.5, sum.z * 0.5);
    let flags = reach.face >> 16;
    let first = reach.edge >> 16;
    let second = (reach.edge << 16) >> 16;
    if flags & 1 != 0 {
        return BobEnds {
            start: vec3(first as f32, middle.y, middle.z),
            end: vec3(second as f32, middle.y, middle.z),
            origin: Some(vec3(origin.x + middle.x, middle.y, middle.z)),
        };
    }
    if flags & 2 != 0 {
        return BobEnds {
            start: vec3(middle.x, first as f32, middle.z),
            end: vec3(middle.x, second as f32, middle.z),
            origin: Some(vec3(middle.x, origin.y + middle.y, middle.z)),
        };
    }
    BobEnds {
        start: vec3(middle.x, middle.y, first as f32),
        end: vec3(middle.x, middle.y, second as f32),
        origin: Some(vec3(middle.x, middle.y, origin.z + middle.z)),
    }
}

pub fn travel_func_bobbing<
    'a,
    's,
    H: BotTravelHost + crate::behavior::q3::navigation::SourceBotNavigationHost,
>(
    step: &mut TravelStep<'a, 's, H>,
    state: &mut BotMoveState,
    reach: &TravelReachability,
) -> BotMoveResult {
    let mut result = BotMoveResult::new();
    let bob = func_bob_start_end(step, reach);
    if step.on_mover(state, reach) {
        let bob_origin = bob
            .origin
            .expect("BotTravel_FuncBobbing consumes an undefined mover origin");
        if (length3(sub3(bob_origin, bob.end)) as f64) < 24.0 {
            let direction = normalize3(vec3(
                reach.end.x - state.origin().x,
                reach.end.y - state.origin().y,
                0.0,
            ));
            if !step.check_barrier_jump(state, direction, 100.0) {
                step.actions()
                    .r#move(state.client() as usize, direction, 400.0);
            }
            result.move_direction = direction;
        } else {
            let center = mover_bottom_center(step, reach);
            let offset = vec3(
                center.x - state.origin().x,
                center.y - state.origin().y,
                0.0,
            );
            let mut distance = length3(offset) as f64;
            let direction = normalize3(offset);
            if distance > 10.0 {
                if distance > 100.0 {
                    distance = 100.0;
                }
                step.actions().r#move(
                    state.client() as usize,
                    direction,
                    f(400.0 - f(400.0 - f(4.0 * distance))) as f32,
                );
                result.move_direction = direction;
            }
        }
        return result;
    }
    let mut direction = sub3(reach.end, state.origin());
    let mut distance = length3(direction) as f64;
    if distance < 64.0 {
        if distance > 60.0 {
            distance = 60.0;
        }
        let speed = f(360.0 - f(360.0 - f(6.0 * distance)));
        if ((state.move_flags() & BotMoveFlag::Swimming as i32) != 0
            || !step.check_barrier_jump(state, direction, 50.0))
            && speed > 5.0
        {
            step.actions()
                .r#move(state.client() as usize, direction, speed as f32);
        }
        result.move_direction = direction;
        if (state.move_flags() & BotMoveFlag::Swimming as i32) != 0 {
            result.flags |= BotMoveResultFlag::SwimView as i32;
        }
        state.set_reachability_time(0.0);
        return result;
    }
    let start_offset = sub3(reach.start, state.origin());
    let start_direction = if (state.move_flags() & BotMoveFlag::Swimming as i32) != 0 {
        start_offset
    } else {
        vec3(start_offset.x, start_offset.y, 0.0)
    };
    let start_distance = length3(start_direction) as f64;
    let first = normalize3(start_direction);
    let bob_origin = bob
        .origin
        .expect("BotTravel_FuncBobbing consumes an undefined mover origin");
    if length3(sub3(bob_origin, bob.start)) as f64 > 16.0 {
        distance = start_distance;
        direction = first;
        step.check_blocked(state, direction, false, &mut result);
        if distance > 60.0 {
            distance = 60.0;
        }
        let speed = f(360.0 - f(360.0 - f(6.0 * distance)));
        if ((state.move_flags() & BotMoveFlag::Swimming as i32) == 0
            && !step.check_barrier_jump(state, direction, 50.0))
            && speed > 5.0
        {
            step.actions()
                .r#move(state.client() as usize, direction, speed as f32);
        }
        result.move_direction = direction;
        if (state.move_flags() & BotMoveFlag::Swimming as i32) != 0 {
            result.flags |= BotMoveResultFlag::SwimView as i32;
        }
        result.result_type = BotMoveResultType::WaitForFuncBobbing as i32;
        result.flags |= BotMoveResultFlag::Waiting as i32;
        return result;
    }
    let center_offset = sub3(mover_bottom_center(step, reach), state.origin());
    let center_direction = if (state.move_flags() & BotMoveFlag::Swimming as i32) != 0 {
        center_offset
    } else {
        vec3(center_offset.x, center_offset.y, 0.0)
    };
    let center_distance = length3(center_direction) as f64;
    let second = normalize3(center_direction);
    if start_distance < 20.0 || center_distance < start_distance || dot3(first, second) < 0.0 {
        distance = center_distance;
        direction = second;
    } else {
        distance = start_distance;
        direction = first;
    }
    step.check_blocked(state, direction, false, &mut result);
    if distance > 60.0 {
        distance = 60.0;
    }
    let speed = f(400.0 - f(400.0 - f(6.0 * distance)));
    if (state.move_flags() & BotMoveFlag::Swimming as i32) == 0
        && !step.check_barrier_jump(state, direction, 50.0)
    {
        step.actions()
            .r#move(state.client() as usize, direction, speed as f32);
    }
    result.move_direction = direction;
    if (state.move_flags() & BotMoveFlag::Swimming as i32) != 0 {
        result.flags |= BotMoveResultFlag::SwimView as i32;
    }
    result
}

pub fn finish_travel_func_bobbing<
    'a,
    's,
    H: BotTravelHost + crate::behavior::q3::navigation::SourceBotNavigationHost,
>(
    step: &mut TravelStep<'a, 's, H>,
    state: &mut BotMoveState,
    reach: &TravelReachability,
) -> BotMoveResult {
    let mut result = BotMoveResult::new();
    let bob = func_bob_start_end(step, reach);
    let bob_origin = bob
        .origin
        .expect("BotFinishTravel_FuncBobbing consumes an undefined mover origin");
    let direction = sub3(bob_origin, bob.end);
    if (length3(direction) as f64) < 16.0 {
        let offset = sub3(reach.end, state.origin());
        let mut distance = length3(
            if (state.move_flags() & BotMoveFlag::Swimming as i32) != 0 {
                offset
            } else {
                vec3(offset.x, offset.y, 0.0)
            },
        ) as f64;
        if distance > 60.0 {
            distance = 60.0;
        }
        let speed = f(360.0 - f(360.0 - f(6.0 * distance)));
        // Source consumes dir here, not the normalized hordir.
        if speed > 5.0 {
            step.actions()
                .r#move(state.client() as usize, direction, speed as f32);
        }
        result.move_direction = direction;
        if (state.move_flags() & BotMoveFlag::Swimming as i32) != 0 {
            result.flags |= BotMoveResultFlag::SwimView as i32;
        }
    } else {
        let offset = sub3(mover_bottom_center(step, reach), state.origin());
        let horizontal = if (state.move_flags() & BotMoveFlag::Swimming as i32) != 0 {
            offset
        } else {
            vec3(offset.x, offset.y, 0.0)
        };
        let mut distance = length3(horizontal) as f64;
        let normalized = normalize3(horizontal);
        if distance > 5.0 {
            if distance > 100.0 {
                distance = 100.0;
            }
            step.actions().r#move(
                state.client() as usize,
                normalized,
                f(400.0 - f(400.0 - f(4.0 * distance))) as f32,
            );
            result.move_direction = normalized;
        }
    }
    result
}

fn grapple_state<
    'a,
    's,
    H: BotTravelHost + crate::behavior::q3::navigation::SourceBotNavigationHost,
>(
    step: &TravelStep<'a, 's, H>,
    state: &BotMoveState,
) -> i32 {
    if (state.move_flags() & BotMoveFlag::GrapplePull as i32) != 0 {
        return 2;
    }
    let grapple_weapon = step
        .host
        .travel_weapon(state.client(), TravelWeaponMode::Grapple)
        .unwrap_or((step.variable("grappleIndex") as i64) as i32);
    let mut entity = BotTravelHost::next_entity(&step.host, 0);
    while entity != 0 {
        if BotTravelHost::entity_type(&step.host, entity)
            == (step.variable("missileEntityType") as i64) as i32
            && BotTravelHost::entity_weapon(&step.host, entity) == grapple_weapon
        {
            return 1;
        }
        entity = BotTravelHost::next_entity(&step.host, entity);
    }
    0
}

pub fn reset_grapple_calls<
    'a,
    's,
    H: BotTravelHost + crate::behavior::q3::navigation::SourceBotNavigationHost,
>(
    step: &mut TravelStep<'a, 's, H>,
    state: &mut BotMoveState,
) {
    let reach = step.reachability(state.last_reachability());
    // AAS_ReachabilityFromNum zeroes its result when the number is out of range.
    let is_grapple = reach
        .as_ref()
        .is_some_and(|r| (r.travel_type & travel_type::MASK) == travel_type::GRAPPLEHOOK);
    if !is_grapple
        && ((state.move_flags() & BotMoveFlag::ActiveGrapple as i32) != 0
            || state.grapple_visible_time() != 0.0)
    {
        if step.variable("offhandGrapple") != 0.0 {
            let command = step.variable_str("grappleOffCommand");
            step.actions().command(state.client() as usize, &command);
        }
        state.set_move_flags(state.move_flags() & !(BotMoveFlag::ActiveGrapple as i32));
        state.set_grapple_visible_time(0.0);
    }
}

pub fn travel_grapple_calls<
    'a,
    's,
    H: BotTravelHost + crate::behavior::q3::navigation::SourceBotNavigationHost,
>(
    step: &mut TravelStep<'a, 's, H>,
    state: &mut BotMoveState,
    reach: &TravelReachability,
) -> BotMoveResult {
    let mut result = BotMoveResult::new();
    if (state.move_flags() & BotMoveFlag::GrappleReset as i32) != 0 {
        if step.variable("offhandGrapple") != 0.0 {
            let command = step.variable_str("grappleOffCommand");
            step.actions().command(state.client() as usize, &command);
        }
        state.set_move_flags(state.move_flags() & !(BotMoveFlag::ActiveGrapple as i32));
        return result;
    }
    if (step.variable("offhandGrapple") as i64) == 0 {
        result.weapon = step.weapon(state.client(), TravelWeaponMode::Grapple);
        result.flags |= BotMoveResultFlag::MovementWeapon as i32;
    }
    if (state.move_flags() & BotMoveFlag::ActiveGrapple as i32) != 0 {
        let hook_state = grapple_state(step, state);
        let distance = length3(vec3(
            reach.end.x - state.origin().x,
            reach.end.y - state.origin().y,
            0.0,
        )) as f64;
        if hook_state != 0 && distance < 48.0 {
            if f(state.last_grapple_distance() as f64 - distance) < 1.0 {
                if step.variable("offhandGrapple") != 0.0 {
                    let command = step.variable_str("grappleOffCommand");
                    step.actions().command(state.client() as usize, &command);
                }
                state.set_move_flags(state.move_flags() & !(BotMoveFlag::ActiveGrapple as i32));
                state.set_move_flags(state.move_flags() | BotMoveFlag::GrappleReset as i32);
                state.set_reachability_time(0.0);
                return result;
            }
        } else if hook_state == 0
            || (hook_state == 2 && distance > f(state.last_grapple_distance() as f64 - 2.0))
        {
            if (state.grapple_visible_time() as f64) < f(step.time()) - 0.4 {
                if step.variable("offhandGrapple") != 0.0 {
                    let command = step.variable_str("grappleOffCommand");
                    step.actions().command(state.client() as usize, &command);
                }
                state.set_move_flags(state.move_flags() & !(BotMoveFlag::ActiveGrapple as i32));
                state.set_move_flags(state.move_flags() | BotMoveFlag::GrappleReset as i32);
                state.set_reachability_time(0.0);
                return result;
            }
        } else {
            state.set_grapple_visible_time(step.time());
        }
        if (step.variable("offhandGrapple") as i64) == 0 {
            step.actions().attack(state.client() as usize);
        }
        state.set_last_grapple_distance(distance);
    } else {
        state.set_grapple_visible_time(step.time());
        let offset = sub3(reach.start, state.origin());
        let move_offset = if (state.move_flags() & BotMoveFlag::Swimming as i32) != 0 {
            offset
        } else {
            vec3(offset.x, offset.y, 0.0)
        };
        let view_direction = sub3(reach.end, add3(state.origin(), state.view_offset()));
        let distance = length3(move_offset) as f64;
        let direction = normalize3(move_offset);
        result.ideal_view_angles = step.vector_to_angles(view_direction);
        result.flags |= BotMoveResultFlag::MovementView as i32;
        if distance < 5.0
            && movement_angle_difference(
                result.ideal_view_angles.x as f64,
                state.view_angles().x as f64,
            )
            .abs()
                < 2.0
            && movement_angle_difference(
                result.ideal_view_angles.y as f64,
                state.view_angles().y as f64,
            )
            .abs()
                < 2.0
        {
            let trace = BotTravelHost::server_trace(
                &step.host,
                add3(state.origin(), state.view_offset()),
                reach.end,
                None,
                state.entity_num(),
                1,
            );
            if length3(sub3(reach.end, trace.end)) as f64 > 16.0 {
                result.failure = true;
                return result;
            }
            if step.variable("offhandGrapple") != 0.0 {
                let command = step.variable_str("grappleOnCommand");
                step.actions().command(state.client() as usize, &command);
            } else {
                step.actions().attack(state.client() as usize);
            }
            state.set_move_flags(state.move_flags() | BotMoveFlag::ActiveGrapple as i32);
            state.set_last_grapple_distance(999999.0);
        } else {
            let speed = if distance < 70.0 {
                f(300.0 - f(300.0 - f(4.0 * distance)))
            } else {
                400.0
            };
            step.check_blocked(state, direction, true, &mut result);
            step.actions()
                .r#move(state.client() as usize, direction, speed as f32);
            result.move_direction = direction;
        }
        let area = step.point_area(state.origin());
        if area != 0 && area != state.reach_area() {
            state.set_reachability_time(0.0);
        }
    }
    result
}

pub fn travel_rocket_jump<
    'a,
    's,
    H: BotTravelHost + crate::behavior::q3::navigation::SourceBotNavigationHost,
>(
    step: &mut TravelStep<'a, 's, H>,
    state: &mut BotMoveState,
    reach: &TravelReachability,
) -> BotMoveResult {
    let mut result = BotMoveResult::new();
    let offset = vec3(
        reach.start.x - state.origin().x,
        reach.start.y - state.origin().y,
        0.0,
    );
    let mut distance = length3(offset) as f64;
    let mut direction = normalize3(offset);
    let initial_angles = step.vector_to_angles(direction);
    result.ideal_view_angles = vec3(90.0, initial_angles.y, initial_angles.z);
    if distance < 5.0
        && movement_angle_difference(
            result.ideal_view_angles.x as f64,
            state.view_angles().x as f64,
        )
        .abs()
            < 5.0
        && movement_angle_difference(
            result.ideal_view_angles.y as f64,
            state.view_angles().y as f64,
        )
        .abs()
            < 5.0
    {
        direction = normalize3(vec3(
            reach.end.x - state.origin().x,
            reach.end.y - state.origin().y,
            0.0,
        ));
        step.actions().jump(state.client() as usize);
        step.actions().attack(state.client() as usize);
        step.actions()
            .r#move(state.client() as usize, direction, 800.0);
        state.set_jump_reach(state.last_reachability());
    } else {
        if distance > 80.0 {
            distance = 80.0;
        }
        step.actions().r#move(
            state.client() as usize,
            direction,
            f(400.0 - f(400.0 - f(5.0 * distance))) as f32,
        );
    }
    let angles = step.vector_to_angles(direction);
    result.ideal_view_angles = vec3(90.0, angles.y, angles.z);
    step.actions()
        .view(state.client() as usize, result.ideal_view_angles);
    result.flags |= BotMoveResultFlag::MovementViewSet as i32;
    let rocket = step.weapon(state.client(), TravelWeaponMode::RocketJump);
    step.actions()
        .select_weapon(state.client() as usize, rocket);
    result.weapon = step.weapon(state.client(), TravelWeaponMode::RocketJump);
    result.flags |= BotMoveResultFlag::MovementWeapon as i32;
    result.move_direction = direction;
    result
}

pub fn travel_bfg_jump<
    'a,
    's,
    H: BotTravelHost + crate::behavior::q3::navigation::SourceBotNavigationHost,
>(
    step: &mut TravelStep<'a, 's, H>,
    state: &mut BotMoveState,
    reach: &TravelReachability,
) -> BotMoveResult {
    let mut result = BotMoveResult::new();
    let offset = vec3(
        reach.start.x - state.origin().x,
        reach.start.y - state.origin().y,
        0.0,
    );
    let mut distance = length3(offset) as f64;
    let mut direction = normalize3(offset);
    // The donor initializes native BFG's indeterminate aim with the neighboring rocket calculation.
    let initial_angles = step.vector_to_angles(direction);
    result.ideal_view_angles = vec3(90.0, initial_angles.y, initial_angles.z);
    if distance < 5.0
        && movement_angle_difference(
            result.ideal_view_angles.x as f64,
            state.view_angles().x as f64,
        )
        .abs()
            < 5.0
        && movement_angle_difference(
            result.ideal_view_angles.y as f64,
            state.view_angles().y as f64,
        )
        .abs()
            < 5.0
    {
        direction = normalize3(vec3(
            reach.end.x - state.origin().x,
            reach.end.y - state.origin().y,
            0.0,
        ));
        step.actions().jump(state.client() as usize);
        step.actions().attack(state.client() as usize);
        step.actions()
            .r#move(state.client() as usize, direction, 800.0);
        state.set_jump_reach(state.last_reachability());
    } else {
        if distance > 80.0 {
            distance = 80.0;
        }
        step.actions().r#move(
            state.client() as usize,
            direction,
            f(400.0 - f(400.0 - f(5.0 * distance))) as f32,
        );
    }
    let angles = step.vector_to_angles(direction);
    result.ideal_view_angles = vec3(90.0, angles.y, angles.z);
    step.actions()
        .view(state.client() as usize, result.ideal_view_angles);
    result.flags |= BotMoveResultFlag::MovementViewSet as i32;
    let bfg = step.weapon(state.client(), TravelWeaponMode::BfgJump);
    step.actions().select_weapon(state.client() as usize, bfg);
    result.weapon = step.weapon(state.client(), TravelWeaponMode::BfgJump);
    result.flags |= BotMoveResultFlag::MovementWeapon as i32;
    result.move_direction = direction;
    result
}

pub fn finish_travel_weapon_jump<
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
    let (controlled, control_direction, control_speed) = step.air_control(state, reach.end);
    let direction = if controlled {
        control_direction
    } else {
        normalize3(vec3(
            reach.end.x - state.origin().x,
            reach.end.y - state.origin().y,
            0.0,
        ))
    };
    step.actions().r#move(
        state.client() as usize,
        direction,
        if controlled { control_speed } else { 400.0 } as f32,
    );
    result.move_direction = direction;
    result
}
