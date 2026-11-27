// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 motion types.
//! Port of `src/movement/q3/types.ts`: the locomotion-owned
//! playerState words, command view, animation requests, hooks,
//! and motion options.

use quake_contracts::identity::ActorId;
use quake_contracts::math::{Bounds, Vec3};
use quake_contracts::scene_trace::TraceHit;

/// `Q3Command` in `src/movement/q3/types.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3Command {
    pub server_time: i32,
    pub angles: Vec3,
    pub buttons: i32,
    pub weapon: i32,
    pub forward_move: f32,
    pub right_move: f32,
    pub up_move: f32,
}

/// `Q3Motion`: only locomotion-owned words from playerState_t.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3Motion {
    pub command_time: i32,
    pub pm_type: i32,
    pub bob_cycle: u8,
    pub pm_flags: i32,
    pub pm_time: i32,
    pub origin: Vec3,
    pub velocity: Vec3,
    pub gravity: i32,
    pub speed: i32,
    pub delta_angles: Vec3,
    pub ground: TraceHit,
    pub movement_dir: i32,
    pub grapple_point: Vec3,
    pub e_flags: i32,
    pub view_angles: Vec3,
    pub view_height: i32,
    pub pmove_frame_count: i32,
    pub event_sequence: i32,
    pub actor: ActorId,
    pub health: i32,
    pub flight: bool,
    pub invulnerable: bool,
    pub missionpack: bool,
}

/// `Q3AnimationRequest`.
#[derive(Clone, Debug, PartialEq)]
pub enum Q3AnimationRequest {
    Legs { animation: i32, force: bool },
    LegsTimer { milliseconds: i32 },
    DropTimers,
    Gesture,
}

/// `Q3Postures`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3Postures {
    pub standing_view_height: i32,
    pub crouched: Posture,
    pub dead: Posture,
    pub invulnerability_expanded: Bounds,
}

/// One posture.
#[derive(Clone, Debug, PartialEq)]
pub struct Posture {
    pub bounds: Bounds,
    pub view_height: i32,
}

/// Continuous Q3 hook outputs.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3MotionResult {
    pub contacts: Vec<quake_contracts::scene_trace::TraceResult>,
    pub bounds: Bounds,
    pub water_level: i32,
    pub water_type: i32,
    pub xy_speed: i32,
}

/// `updateViewAngles` in `src/movement/q3/move.ts`: source command
/// angles through `q3ViewAngles` with the intermission types.
pub fn update_view_angles(state: &mut Q3Motion, command: &Q3Command) {
    let (angles, delta) = crate::q3_view::q3_view_angles(
        [
            command.angles.x as f64,
            command.angles.y as f64,
            command.angles.z as f64,
        ],
        [
            state.delta_angles.x as f64,
            state.delta_angles.y as f64,
            state.delta_angles.z as f64,
        ],
        [
            state.view_angles.x as f64,
            state.view_angles.y as f64,
            state.view_angles.z as f64,
        ],
        state.health as f64,
        state.pm_type,
        &[5, 6],
    );
    state.view_angles = Vec3 {
        x: angles[0] as f32,
        y: angles[1] as f32,
        z: angles[2] as f32,
    };
    state.delta_angles = Vec3 {
        x: delta[0] as f32,
        y: delta[1] as f32,
        z: delta[2] as f32,
    };
}
