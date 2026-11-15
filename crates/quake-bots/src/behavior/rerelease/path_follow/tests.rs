// SPDX-License-Identifier: GPL-2.0-or-later
//! Golden tests for rerelease path follow.
use super::*;
use crate::behavior::rerelease::nav::{NavGraphLink, NavPath};

fn walk_path(points: Vec<(f64, f64, f64)>) -> NavPath {
    let mut links = Vec::new();
    for _ in 0..points.len() {
        links.push(None::<NavGraphLink>);
    }
    NavPath {
        nodes: Vec::new(),
        points,
        links,
        cost: 0.0,
        generation: 0,
        map_digest: String::new(),
    }
}

fn flat_input<'a>(
    origin: (f64, f64, f64),
    yaw: f64,
    now: f64,
    transport: Option<&'a BotTransportFn<'a>>,
) -> BotFollowInput<'a> {
    BotFollowInput {
        transport,
        origin,
        yaw,
        on_ground: true,
        water_level: 0,
        air_seconds: None,
        air_above: false,
        velocity: None,
        now,
        stuck_time: 2.0,
        run_speed: None,
        walk_speed: None,
    }
}

#[test]
fn path_state_defaults() {
    assert_eq!(BOT_RUN_SPEED, 320.0);
    assert_eq!(BOT_POINT_REACHED, 32.0);
    let s = BotPathState::new();
    assert_eq!(s.index, 0);
    assert_eq!(s.lift_wait_since, -1.0);
}

#[test]
fn set_path_skips_passed_points() {
    let mut state = BotPathState::new();
    // Origin between point 0 and point 1: point 0 is behind the bot.
    let path = walk_path(vec![
        (0.0, 0.0, 0.0),
        (150.0, 0.0, 0.0),
        (200.0, 0.0, 0.0),
        (250.0, 0.0, 0.0),
    ]);
    set_path(&mut state, Some(path), (100.0, 0.0, 0.0), 10.0);
    assert_eq!(state.index, 1);
    assert_eq!(state.stuck_since, 10.0);
    assert_eq!(state.planned_at, 10.0);
    assert_eq!(state.stuck_count, 0);
    // A bot before the first point skips nothing.
    let mut state = BotPathState::new();
    let path = walk_path(vec![(100.0, 0.0, 0.0), (200.0, 0.0, 0.0)]);
    set_path(&mut state, Some(path), (0.0, 0.0, 0.0), 0.0);
    assert_eq!(state.index, 0);
}

#[test]
fn set_path_keeps_traversal_points() {
    let mut state = BotPathState::new();
    let mut path = walk_path(vec![(0.0, 0.0, 0.0), (50.0, 0.0, 0.0), (200.0, 0.0, 0.0)]);
    // A jump link ahead of the skip stops it.
    path.links[1] = Some(NavGraphLink {
        from: 0,
        to: 1,
        link_type: 1,
        traversal: None,
        entity_bounds: None,
    });
    set_path(&mut state, Some(path), (60.0, 0.0, 0.0), 0.0);
    assert_eq!(state.index, 0);
}

#[test]
fn follow_arrives_and_retires_points() {
    let movement = BotMovementSettings::new();
    let mut state = BotPathState::new();
    let path = walk_path(vec![(0.0, 0.0, 0.0), (100.0, 0.0, 0.0)]);
    set_path(&mut state, Some(path), (0.0, 0.0, 0.0), 0.0);
    let out = follow_path(
        &mut state,
        &flat_input((25.0, 0.0, 0.0), 0.0, 0.1, None),
        &movement,
    );
    assert_eq!(out.status, BOT_PATH_MOVING);
    assert!(out.forwardmove.abs() > 0.0);
    assert_eq!(out.jump, false);
    let out = follow_path(
        &mut state,
        &flat_input((70.0, 0.0, 0.0), 0.0, 0.2, None),
        &movement,
    );
    assert_eq!(out.status, BOT_PATH_ARRIVED);
}

#[test]
fn follow_stuck_trips_after_timer() {
    let movement = BotMovementSettings::new();
    let mut state = BotPathState::new();
    let path = walk_path(vec![(500.0, 0.0, 0.0)]);
    set_path(&mut state, Some(path), (0.0, 0.0, 0.0), 0.0);
    let out = follow_path(
        &mut state,
        &flat_input((0.0, 0.0, 0.0), 0.0, 1.0, None),
        &movement,
    );
    assert_eq!(out.status, BOT_PATH_MOVING);
    let out = follow_path(
        &mut state,
        &flat_input((0.0, 0.0, 0.0), 0.0, 2.5, None),
        &movement,
    );
    assert_eq!(out.status, BOT_PATH_STUCK);
    assert_eq!(state.stuck_count, 1);
}

#[test]
fn follow_swim_pushes_upmove() {
    let movement = BotMovementSettings::new();
    let mut state = BotPathState::new();
    let path = walk_path(vec![(0.0, 0.0, 100.0)]);
    set_path(&mut state, Some(path), (0.0, 0.0, 0.0), 0.0);
    let mut input = flat_input((0.0, 0.0, 0.0), 0.0, 0.1, None);
    input.water_level = 3;
    let out = follow_path(&mut state, &input, &movement);
    assert_eq!(out.status, BOT_PATH_MOVING);
    assert!(out.upmove > 300.0);
}

#[test]
fn follow_jump_link_and_step_up() {
    let movement = BotMovementSettings::new();
    let mut state = BotPathState::new();
    let mut path = walk_path(vec![(100.0, 0.0, 40.0)]);
    path.links[0] = Some(NavGraphLink {
        from: 0,
        to: 1,
        link_type: 1,
        traversal: None,
        entity_bounds: None,
    });
    set_path(&mut state, Some(path), (0.0, 0.0, 0.0), 0.0);
    let out = follow_path(
        &mut state,
        &flat_input((0.0, 0.0, 0.0), 0.0, 0.1, None),
        &movement,
    );
    assert_eq!(out.jump, true);
}

#[test]
fn steer_direct_projects_onto_view() {
    // Target on +x, yaw 0 looks +x: full forward.
    let (f, s) = steer_direct((0.0, 0.0, 0.0), 0.0, (100.0, 0.0, 0.0), false, 320.0, 160.0);
    assert!((f - 320.0).abs() < 1.0);
    assert!(s.abs() < 1.0);
    // Same target, walk-only halves.
    let (f, _) = steer_direct((0.0, 0.0, 0.0), 0.0, (100.0, 0.0, 0.0), true, 320.0, 160.0);
    assert!((f - 160.0).abs() < 1.0);
}

#[test]
fn combat_jump_gating() {
    let mut movement = BotMovementSettings::new();
    movement.allow_jumping_in_combat = true;
    movement.jump_chance = 100.0;
    movement.jump_cooldown = 1.0;
    let mut state = BotPathState::new();
    let mut rng = Xorshift32::new(7);
    assert!(roll_combat_jump(
        &mut state, &movement, &mut rng, 10.0, true
    ));
    assert!(!roll_combat_jump(
        &mut state, &movement, &mut rng, 10.5, true
    ));
    assert!(!roll_combat_jump(
        &mut state, &movement, &mut rng, 20.0, false
    ));
    movement.allow_jumping_in_combat = false;
    assert!(!roll_combat_jump(
        &mut state, &movement, &mut rng, 20.0, true
    ));
}
