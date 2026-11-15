// SPDX-License-Identifier: GPL-2.0-or-later
//! Golden tests for QW prediction.
use super::*;
use crate::prediction_data::{MovementPredictionSnapshot, PredictionCommand, PredictionStatus};
use quake_contracts::movement::{ActorAnimationState, AnimationState, ArsenalState, MovementEnvironment, WeaponState};
use quake_network::qw_player::QwPlayerState;

fn base() -> MovementPredictionSnapshot {
    MovementPredictionSnapshot {
        sequence: 3,
        command_time_milliseconds: 48,
        state: MovementState::Q1Quakeworld(QwMovementState {
            origin: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            velocity: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            angles: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            old_buttons: 7,
            water_jump_time_seconds: 0.0,
            dead: false,
            spectator: 0,
            ground: quake_contracts::scene_trace::TraceHit::None,
        }),
        arsenal: ArsenalState {
            provider: "p".to_string(),
            active_weapon: None,
            state: WeaponState::Q1 { frame: 0, attack_finished_seconds: 0.0, source_weapon: 0 },
            ammo: Vec::new(),
        },
        animation: ActorAnimationState {
            provider: "p".to_string(),
            state: AnimationState::Q1 { frame: 0, next_frame_seconds: 0.0 },
        },
        environment: MovementEnvironment {
            client_outputs: None,
            speed_multiplier: None,
            pose: None,
            health: 100,
            flight: false,
            haste: false,
            invulnerable: false,
            gravity_multiplier: 1.0,
        },
        bounds: quake_contracts::math::Bounds {
            min: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            max: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
        },
        view_angles: Vec3 { x: 1.0, y: 2.0, z: 3.0 },
        view_height: 22.0,
        view_offset: Vec3 { x: 0.0, y: 0.0, z: 22.0 },
        contact: None,
        q3_arsenal: None,
    }
}

fn player(flags: i32) -> QwPlayerState {
    QwPlayerState {
        number: 0,
        flags,
        origin: [10.0, 20.0, 30.0],
        velocity: [1.0, 2.0, 3.0],
        model_index: 0,
        frame: 0,
        skin: 0,
        effects: 0,
        weapon_frame: 0,
        milliseconds: 0,
        command: quake_network::qw_delta::QwUsercmd::default(),
    }
}

fn variables() -> Q1MovementParameters {
    Q1MovementParameters {
        gravity: 800.0,
        stop_speed: 100.0,
        max_speed: 300.0,
        spectator_max_speed: 500.0,
        accelerate: 10.0,
        air_accelerate: 0.7,
        water_accelerate: 10.0,
        friction: 4.0,
        water_friction: 4.0,
        entity_gravity: 1.0,
    }
}

#[test]
fn snapshot_continuation() {
    let indexed = qw_prediction_snapshot(&base(), &player(0), QwPredictionStatus { health: 90, spectator: 0 }, None, 4, 64).unwrap();
    assert_eq!(indexed.sequence, 4);
    assert_eq!(indexed.command_time_milliseconds, 64);
    assert_eq!(indexed.view_height, 22.0);
    let MovementState::Q1Quakeworld(state) = &indexed.state else { panic!() };
    assert_eq!(state.old_buttons, 7);
    assert_eq!(state.origin, Vec3 { x: 10.0, y: 20.0, z: 30.0 });
    assert_eq!(state.angles, Vec3 { x: 1.0, y: 2.0, z: 3.0 });
    assert_eq!(indexed.environment.health, 90);
    assert_eq!(indexed.environment.gravity_multiplier, 1.0);
    let ducked = qw_prediction_snapshot(&base(), &player(512), QwPredictionStatus { health: 90, spectator: 0 }, None, 4, 64).unwrap();
    assert_eq!(ducked.view_height, -16.0);
    let prone = qw_prediction_snapshot(&base(), &player(1024), QwPredictionStatus { health: 90, spectator: 0 }, None, 4, 64).unwrap();
    assert_eq!(prone.view_height, 8.0);
    assert!(qw_prediction_snapshot(&base(), &player(0), QwPredictionStatus { health: 90, spectator: 1 }, None, 4, 64).is_err());
}

#[test]
fn prediction_submit() {
    let step = Box::new(|player: &MovementPredictionSnapshot, _entry: &PredictionCommand, _first: bool| {
        (copy_prediction_snapshot(player), Vec::new())
    }) as Box<MovementStepper>;
    let mut prediction = QuakeWorldPrediction::new(
        crate::prediction_data::tests::options(),
        base(),
        &variables(),
        step,
    )
    .unwrap();
    assert_eq!(prediction.replay().status, PredictionStatus::Unchanged);
    let command = QwUserCommand {
        milliseconds: 16.0,
        angles: quake_contracts::math::ZERO_VEC3,
        forward_move: 0.0,
        side_move: 0.0,
        up_move: 0.0,
        buttons: 1.0,
        impulse: 0.0,
    };
    prediction.sent(4, command, 64);
    assert_eq!(prediction.replay().status, PredictionStatus::Predicted);
    prediction.acknowledged(4);
    prediction.receive(&base(), &player(0), &variables(), QwPredictionStatus { health: 100, spectator: 0 }).unwrap();
    assert_eq!(prediction.replay().status, PredictionStatus::Unchanged);
}
