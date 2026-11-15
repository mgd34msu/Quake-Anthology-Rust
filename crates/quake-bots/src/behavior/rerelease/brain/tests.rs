// SPDX-License-Identifier: GPL-2.0-or-later
//! Golden tests for rerelease brain memory.
use super::*;
#[test]
fn memory_defaults() {
    assert_eq!(GOAL_STATUS_ERROR, 0);
    assert_eq!(GOAL_STATUS_IN_PROGRESS, 2);
    let m = BotBrainMemory::new();
    assert_eq!(m.target_id, -1);
    assert_eq!(m.goal_entity_id, -1);
    assert_eq!(m.wedge_since, -1.0);
    assert_eq!(m.gate_fired_at, -1.0);
    assert!(m.goal_point.is_none());
    let s = default_aim_settings();
    assert_eq!(s.max_acceleration, 0.0);
    assert_eq!(STUCK_SECONDS, 0.6);
    assert_eq!(STUCK_GIVE_UP, 3);
    assert_eq!(JUMP_VELOCITY, 270.0);
}

#[test]
fn checkpoint_restore_round_trip() {
    use crate::behavior::rerelease::profile::BrainHost;
    let mut brain = brain_tests::new_brain();
    brain.state.trigger_weapon = 3;
    brain.state.gap_jumps = 2;
    brain
        .state
        .said_this_level
        .insert("ctf_delivering_flag".to_string());
    brain.state.stuck_trips = 1;
    brain.state.objective_role = "carrier".to_string();
    brain.request_move_to_point((10.0, 20.0, 30.0));
    let saved = brain.checkpoint();
    assert_eq!(saved["version"], 1);
    assert_eq!(saved["skill"], "skill");
    let mut restored = brain_tests::new_brain();
    restored.restore(&saved);
    let again = restored.checkpoint();
    assert_eq!(saved, again);
    assert_eq!(restored.state.gap_jumps, 2);
    assert!(restored
        .state
        .said_this_level
        .contains("ctf_delivering_flag"));
    match restored.explicit_goal {
        Some(ExplicitGoal::Point { point, .. }) => assert_eq!(point, (10.0, 20.0, 30.0)),
        _ => panic!("explicit goal lost"),
    }
}

use crate::behavior::rerelease::profile::BrainHost;
use crate::behavior::rerelease::world::{BotSelfState, BotSound, BotUsercmd};

struct TestWorld {
    time: f64,
    self_state: BotSelfState,
    entities: Vec<super::super::world::BotEntity>,
    contents: i32,
}

impl crate::behavior::rerelease::world::BotWorld for TestWorld {
    fn time(&self) -> f64 {
        self.time
    }
    fn frame_time(&self) -> f64 {
        0.016
    }
    fn self_state(&self) -> BotSelfState {
        self.self_state.clone()
    }
    fn trace_line(
        &self,
        _start: (f64, f64, f64),
        end: (f64, f64, f64),
    ) -> super::super::world::BotTrace {
        super::super::world::BotTrace {
            fraction: 1.0,
            endpos: end,
            startsolid: false,
            hit_id: -1,
        }
    }
    fn trace_box(
        &self,
        _start: (f64, f64, f64),
        _mins: (f64, f64, f64),
        _maxs: (f64, f64, f64),
        end: (f64, f64, f64),
    ) -> super::super::world::BotTrace {
        super::super::world::BotTrace {
            fraction: 1.0,
            endpos: end,
            startsolid: false,
            hit_id: -1,
        }
    }
    fn point_contents(&self, _point: (f64, f64, f64)) -> i32 {
        self.contents
    }
    fn entities(&self) -> Vec<super::super::world::BotEntity> {
        self.entities.clone()
    }
    fn hearing(&self) -> Vec<BotSound> {
        vec![]
    }
    fn nav(&self) -> Option<Box<dyn super::super::nav::BotNavigation>> {
        None
    }
}

fn self_state() -> BotSelfState {
    BotSelfState {
        id: 3,
        origin: (0.0, 0.0, 0.0),
        velocity: (0.0, 0.0, 0.0),
        view_angles: (0.0, 0.0, 0.0),
        eye: (0.0, 0.0, 64.0),
        health: 100,
        armor: 0,
        items: 0,
        ammo: vec![],
        current_weapon: 0,
        on_ground: true,
        water_level: 0,
        air_seconds: None,
        on_lift: None,
        team: 0,
        dead: false,
        has_protection: false,
        max_armor: None,
        carrying_objective: None,
    }
}

fn brain() -> BotBrain {
    brain_tests::new_brain()
}

#[test]
fn think_dead_toggles_attack_after_pause() {
    let mut brain = brain();
    let mut world = TestWorld {
        time: 1.0,
        self_state: self_state(),
        entities: vec![],
        contents: super::super::world::CONTENTS_EMPTY,
    };
    world.self_state.dead = true;
    // The fixture skill's pause is 0, so every frame past death toggles:
    // press, release, press (release-then-press respawn).
    let cmd = brain.think(&world);
    assert_eq!(brain.state.dead_since, 1.0);
    assert!(cmd.buttons & super::super::world::BOT_BUTTON_ATTACK != 0);
    let cmd = brain.think(&world);
    assert_eq!(cmd.buttons, 0);
    let cmd = brain.think(&world);
    assert!(cmd.buttons & super::super::world::BOT_BUTTON_ATTACK != 0);
    // A long pause holds attack off.
    brain.state.respawn_wait = 1000.0;
    brain.state.dead_since = 1.0;
    let cmd = brain.think(&world);
    assert_eq!(cmd.buttons, 0);
}

#[test]
fn think_live_stores_last_cmd_and_completes_spawn() {
    let mut brain = brain();
    let world = TestWorld {
        time: 2.0,
        self_state: self_state(),
        entities: vec![],
        contents: super::super::world::CONTENTS_EMPTY,
    };
    let cmd: BotUsercmd = brain.think(&world);
    assert!(brain.state.spawned_once);
    assert!(brain.state.level_started);
    assert_eq!(brain.state.last_cmd.view_angles, cmd.view_angles);
}

#[test]
fn think_lava_escape_faces_safe_ground() {
    let mut brain = brain();
    brain.state.last_safe_origin = Some((100.0, 0.0, 0.0));
    let world = TestWorld {
        time: 2.0,
        self_state: self_state(),
        entities: vec![],
        contents: super::super::world::CONTENTS_LAVA,
    };
    let cmd = brain.think(&world);
    assert_eq!(brain.state.hazard_frames, 1);
    // Facing +x toward the safe origin: yaw 0 presses forward.
    assert!(cmd.forwardmove > 0);
    assert_eq!(cmd.buttons & super::super::world::BOT_BUTTON_JUMP, 0);
}

#[test]
fn think_explicit_goal_direct_steer() {
    let mut brain = brain();
    brain.request_move_to_point((400.0, 0.0, 0.0));
    let world = TestWorld {
        time: 2.0,
        self_state: self_state(),
        entities: vec![],
        contents: super::super::world::CONTENTS_EMPTY,
    };
    let cmd = brain.think(&world);
    // No nav: direct steer toward +x at yaw 0 reads as forward.
    assert!(cmd.forwardmove > 0);
}

#[test]
fn rerelease_contents_and_lift() {
    assert_eq!(super::rerelease_bot_contents(8), super::BOT_CONTENTS_LAVA);
    assert_eq!(super::rerelease_bot_contents(16), super::BOT_CONTENTS_SLIME);
    assert_eq!(super::rerelease_bot_contents(32), 2);
    assert_eq!(super::rerelease_bot_contents(1), super::BOT_CONTENTS_SOLID);
    assert_eq!(super::rerelease_bot_contents(0), super::BOT_CONTENTS_EMPTY);
    assert!(super::on_lift(Some("func_plat")));
    assert!(super::on_lift(Some("func_train")));
    assert!(!super::on_lift(Some("monster_ogre")));
    assert!(!super::on_lift(None));
}
