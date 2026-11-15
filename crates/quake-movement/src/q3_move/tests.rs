// SPDX-License-Identifier: GPL-2.0-or-later
//! Golden tests for the Q3 motion driver.
use super::*;
use quake_contracts::identity::create_identity_owner;
use quake_contracts::math::{Bounds, Vec3};
use quake_contracts::scene_trace::{TraceContact, TraceFields, TraceHit};

fn free_trace(_start: Vec3, end: Vec3, _bounds: Bounds, _actor: quake_contracts::identity::ActorId, _mask: i32) -> TraceResult {
    TraceResult::Q1 {
        fields: TraceFields {
            fraction: 1.0,
            end,
            start_solid: false,
            all_solid: false,
            contact: TraceContact::None,
            hit: TraceHit::None,
        },
        in_open: true,
        in_water: false,
        source_plane: quake_contracts::math::Plane { normal: Vec3 { x: 0.0, y: 0.0, z: 1.0 }, distance: 0.0 },
        surface_flags: None,
        contents: None,
    }
}

fn motion(actor: quake_contracts::identity::ActorId) -> Q3Motion {
    Q3Motion {
        command_time: 0,
        pm_type: 0,
        bob_cycle: 0,
        pm_flags: 0,
        pm_time: 0,
        origin: Vec3::default(),
        velocity: Vec3::default(),
        gravity: 800,
        speed: 320,
        delta_angles: Vec3::default(),
        ground: TraceHit::None,
        movement_dir: 0,
        grapple_point: Vec3::default(),
        e_flags: 0,
        view_angles: Vec3::default(),
        view_height: 64,
        pmove_frame_count: 0,
        event_sequence: 0,
        actor,
        health: 100,
        flight: false,
        invulnerable: false,
        missionpack: false,
    }
}

fn options() -> Q3MotionOptions {
    Q3MotionOptions::new_hooks(
        Box::new(free_trace),
        Box::new(|_, _| 0),
        Bounds { min: Vec3 { x: -16.0, y: -16.0, z: -24.0 }, max: Vec3 { x: 16.0, y: 16.0, z: 32.0 } },
        crate::q3_types::Q3Postures {
            standing_view_height: 64,
            crouched: crate::q3_types::Posture {
                bounds: Bounds { min: Vec3 { x: -16.0, y: -16.0, z: -24.0 }, max: Vec3 { x: 16.0, y: 16.0, z: 8.0 } },
                view_height: 24,
            },
            dead: crate::q3_types::Posture {
                bounds: Bounds { min: Vec3 { x: -16.0, y: -16.0, z: -24.0 }, max: Vec3 { x: 16.0, y: 16.0, z: 8.0 } },
                view_height: 18,
            },
            invulnerability_expanded: Bounds { min: Vec3 { x: -16.0, y: -16.0, z: -24.0 }, max: Vec3 { x: 16.0, y: 16.0, z: 36.0 } },
        },
        1,
        Q3MotionHooks {
            event: Box::new(|_| {}),
            animation: Box::new(|_| {}),
            weapon: Box::new(|| true),
            torso: Box::new(|| {}),
            firing: Box::new(|| false),
            contact: Box::new(|_| {}),
        },
        Box::new(|_| {}),
    )
}

#[test]
fn open_step() {
    let owner = create_identity_owner("test");
    let mut state = motion(owner.actor(0, 0));
    let command = Q3Command {
        server_time: 16,
        angles: Vec3::default(),
        buttons: 0,
        weapon: 0,
        forward_move: 0.0,
        right_move: 0.0,
        up_move: 0.0,
    };
    let result = move_player(&mut state, command, options()).unwrap();
    assert_eq!(result.contacts.len(), 0);
    assert_eq!(state.command_time, 16);
}
