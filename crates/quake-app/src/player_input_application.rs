// SPDX-License-Identifier: GPL-2.0-or-later
//! Movement application along frame clocks.
//! Port of `src/app/bootstrap/simulation/player-input-application.ts`:
//! `movementApplicationAim` and the frame-clock leg of
//! `movementApplicationFrame`.

use quake_contracts::math::Vec3;
use quake_contracts::movement::MovementState;
use quake_contracts::numeric::NumericOperations;
use quake_contracts::protocol::UserCommand;

/// `movementApplicationAim`: movement entrypoints use native delta-angle
/// conventions; the observer also receives world aim.
pub fn movement_application_aim(
    command: &UserCommand,
    state: &MovementState,
    health: i32,
    numeric: &dyn NumericOperations,
) -> Result<Vec3, String> {
    match (command, state) {
        (UserCommand::Q1Netquake(command), _) => Ok(command.view_angles),
        (UserCommand::Q1Quakeworld(command), _) => Ok(command.angles),
        (UserCommand::Q2Rerelease(command), MovementState::Q2Rerelease(movement)) => {
            let view = quake_movement::q2_view::rerelease_view_angles_f64(
                [command.angles.x as f64, command.angles.y as f64, command.angles.z as f64],
                [movement.delta_angles.x as f64, movement.delta_angles.y as f64, movement.delta_angles.z as f64],
                movement.flags,
                numeric,
            );
            Ok(Vec3 { x: view[0] as f32, y: view[1] as f32, z: view[2] as f32 })
        }
        (UserCommand::Q2Classic(command), MovementState::Q2Classic(movement)) => {
            let view = quake_movement::q2_view::classic_view_angles_f64(
                [
                    command.angle_shorts[0] as f64,
                    command.angle_shorts[1] as f64,
                    command.angle_shorts[2] as f64,
                ],
                [
                    movement.delta_angle_shorts[0] as f64,
                    movement.delta_angle_shorts[1] as f64,
                    movement.delta_angle_shorts[2] as f64,
                ],
                movement.flags,
                numeric,
            );
            Ok(Vec3 { x: view[0] as f32, y: view[1] as f32, z: view[2] as f32 })
        }
        (UserCommand::Q3(command), MovementState::Q3(movement)) => {
            let (_, view) = quake_movement::q3_prediction_view::update_q3_prediction_view(
                movement.movement_type,
                movement.delta_angle_words,
                [movement.view_angles.x as f64, movement.view_angles.y as f64, movement.view_angles.z as f64],
                health as f64,
                command.angle_words,
            );
            Ok(Vec3 { x: view[0] as f32, y: view[1] as f32, z: view[2] as f32 })
        }
        _ => Err("Input application command does not match movement state".to_string()),
    }
}

/// Movement command kinds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommandKind {
    Q1Netquake,
    Q1Quakeworld,
    Q2Classic,
    Q2Rerelease,
    Q3,
}

/// `movementApplicationFrame` clock leg: Q3 clamps the command
/// delta to 0..=1000 ms; QW sums command slices; NetQuake and QW
/// reuse the frame.
///
/// For QW the clock total is the sum over `quakeWorldCommandSlices`
/// leaves (`command.milliseconds` split by the profile clock's
/// `maximumCommandMilliseconds`), exactly as TS
/// `player-input-application.ts` accumulates `slice.milliseconds`.
/// The floor-halving split drops remainders, so a 255 ms command
/// under a 100 ms maximum sums to 4×63 = 252 ms (never the raw
/// command milliseconds and never a constant zero).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FrameClock {
    Unchanged,
    Milliseconds(f64),
}

pub fn frame_clock(
    kind: CommandKind,
    command_server_ms: i64,
    state_command_ms: i64,
    quakworld_clock: Option<i32>,
    command_milliseconds: f64,
) -> Result<FrameClock, String> {
    match kind {
        CommandKind::Q1Netquake => Ok(FrameClock::Unchanged),
        CommandKind::Q3 => {
            let milliseconds = (command_server_ms - state_command_ms).clamp(0, 1000);
            Ok(FrameClock::Milliseconds(milliseconds as f64))
        }
        CommandKind::Q1Quakeworld => {
            let Some(maximum) = quakworld_clock else {
                return Ok(FrameClock::Unchanged);
            };
            // TS validates the source byte before slicing: integer
            // 0..=255, positive maximum (RangeError otherwise).
            if !command_milliseconds.is_finite()
                || command_milliseconds.fract() != 0.0
                || !(0.0..=255.0).contains(&command_milliseconds)
            {
                return Err(
                    "QuakeWorld command milliseconds must fit its source byte".to_string()
                );
            }
            let slices = quake_movement::q1_quakeworld_decisions::command_slices(
                command_milliseconds as i32,
                maximum,
            )?;
            let total: f64 = slices.iter().map(|slice| slice.milliseconds as f64).sum();
            Ok(FrameClock::Milliseconds(total))
        }
        CommandKind::Q2Classic | CommandKind::Q2Rerelease => {
            Ok(FrameClock::Milliseconds(command_milliseconds))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::movement::{Q1MovementState, Q3MovementState};
    use quake_contracts::numeric::{Binary64Numeric, Binary32Numeric};
    use quake_contracts::protocol::{
        Q1UserCommand, Q2MovementState, Q2RereleaseMovementState, Q2RereleaseUserCommand, Q2UserCommand,
        Q3UserCommand, QwUserCommand,
    };

    #[test]
    fn aim_dispatch() {
        let numeric = Binary64Numeric;
        let q1 = UserCommand::Q1Netquake(Q1UserCommand {
            acknowledged_server_time_seconds: 0.0,
            view_angles: Vec3 { x: 1.0, y: 2.0, z: 3.0 },
            forward_move: 0.0,
            side_move: 0.0,
            up_move: 0.0,
            buttons: 0.0,
            impulse: 0.0,
        });
        let q1_state = MovementState::Q1Netquake(Q1MovementState {
            origin: Vec3::default(),
            velocity: Vec3::default(),
            angles: Vec3::default(),
            old_origin: Vec3::default(),
            angular_velocity: Vec3::default(),
            view_angles: Vec3::default(),
            punch_angles: Vec3::default(),
            move_type: 0,
            flags: 0,
            ground: quake_contracts::scene_trace::TraceHit::None,
            water_level: 0,
            water_type: 0,
            teleport_time_seconds: 0.0,
            water_jump_direction: Vec3::default(),
            ideal_pitch: 0.0,
            fix_angle: false,
            health: 0,
        });
        assert_eq!(movement_application_aim(&q1, &q1_state, 0, &numeric).unwrap(), Vec3 { x: 1.0, y: 2.0, z: 3.0 });

        let qw = UserCommand::Q1Quakeworld(QwUserCommand {
            milliseconds: 0.0,
            angles: Vec3 { x: 4.0, y: 5.0, z: 6.0 },
            forward_move: 0.0,
            side_move: 0.0,
            up_move: 0.0,
            buttons: 0.0,
            impulse: 0.0,
        });
        assert_eq!(movement_application_aim(&qw, &q1_state, 0, &numeric).unwrap(), Vec3 { x: 4.0, y: 5.0, z: 6.0 });

        let classic = UserCommand::Q2Classic(Q2UserCommand {
            milliseconds: 0.0,
            angle_shorts: [0, 16384, 0],
            forward_move: 0.0,
            side_move: 0.0,
            up_move: 0.0,
            buttons: 0.0,
            impulse: 0.0,
            light_level: 0.0,
        });
        let classic_state = MovementState::Q2Classic(Q2MovementState {
            state_type: 0,
            origin_eighths: [0; 3],
            velocity_eighths: [0; 3],
            flags: 0,
            time_eight_milliseconds: 0,
            gravity: 800.0,
            delta_angle_shorts: [0; 3],
        });
        assert_eq!(movement_application_aim(&classic, &classic_state, 0, &numeric).unwrap(), Vec3 { x: 0.0, y: 90.0, z: 0.0 });

        let rerelease = UserCommand::Q2Rerelease(Q2RereleaseUserCommand {
            milliseconds: 0.0,
            angles: Vec3 { x: 10.0, y: 20.0, z: 30.0 },
            forward_move: 0.0,
            side_move: 0.0,
            buttons: 0.0,
            server_frame: 0.0,
        });
        let rerelease_state = MovementState::Q2Rerelease(Q2RereleaseMovementState {
            state_type: 0,
            origin: Vec3::default(),
            velocity: Vec3::default(),
            flags: 0,
            time_milliseconds: 0,
            gravity: 800.0,
            delta_angles: Vec3 { x: 1.0, y: 2.0, z: 3.0 },
            view_height: 0.0,
        });
        assert_eq!(movement_application_aim(&rerelease, &rerelease_state, 0, &numeric).unwrap(), Vec3 { x: 11.0, y: 22.0, z: 33.0 });

        let q3 = UserCommand::Q3(Q3UserCommand {
            server_time_milliseconds: 0.0,
            angle_words: [0, 16384, 0],
            buttons: 0.0,
            weapon: 0.0,
            forward_move: 0.0,
            right_move: 0.0,
            up_move: 0.0,
        });
        let q3_state = MovementState::Q3(Q3MovementState {
            command_time_milliseconds: 0,
            movement_type: 0,
            bob_cycle: 0,
            movement_flags: 0,
            movement_time_milliseconds: 0,
            origin: Vec3::default(),
            velocity: Vec3::default(),
            gravity: 800.0,
            speed: 0,
            delta_angle_words: [0; 3],
            movement_direction: 0,
            grapple_point: Vec3::default(),
            flags: 0,
            view_angles: Vec3::default(),
            view_height: 0.0,
            ground: quake_contracts::scene_trace::TraceHit::None,
            predictable_event_sequence: 0,
            jump_pad: None,
            movement_frame: 0,
            jump_pad_frame: 0,
        });
        assert_eq!(movement_application_aim(&q3, &q3_state, 100, &Binary32Numeric).unwrap(), Vec3 { x: 0.0, y: 90.0, z: 0.0 });

        assert_eq!(
            movement_application_aim(&q3, &classic_state, 100, &numeric).unwrap_err(),
            "Input application command does not match movement state"
        );
    }

    #[test]
    fn clocks() {
        assert_eq!(
            frame_clock(CommandKind::Q1Netquake, 0, 0, None, 0.0).unwrap(),
            FrameClock::Unchanged
        );
        assert_eq!(
            frame_clock(CommandKind::Q3, 1500, 1000, None, 0.0).unwrap(),
            FrameClock::Milliseconds(500.0)
        );
        assert_eq!(
            frame_clock(CommandKind::Q3, 900, 1000, None, 0.0).unwrap(),
            FrameClock::Milliseconds(0.0)
        );
        assert_eq!(
            frame_clock(CommandKind::Q1Quakeworld, 0, 0, None, 0.0).unwrap(),
            FrameClock::Unchanged
        );
        assert_eq!(
            frame_clock(CommandKind::Q2Classic, 0, 0, None, 16.0).unwrap(),
            FrameClock::Milliseconds(16.0)
        );
    }

    #[test]
    fn qw_clock_sums_command_slices() {
        use quake_movement::q1_quakeworld_decisions::command_slices;
        // Small commands pass through as one leaf.
        assert_eq!(
            frame_clock(CommandKind::Q1Quakeworld, 0, 0, Some(100), 50.0).unwrap(),
            FrameClock::Milliseconds(50.0)
        );
        assert_eq!(
            frame_clock(CommandKind::Q1Quakeworld, 0, 0, Some(100), 0.0).unwrap(),
            FrameClock::Milliseconds(0.0)
        );
        // Over-maximum commands are halved (floor), so the leaf sum
        // can be less than the raw command milliseconds.
        let cases = [(200i32, 100i32, 200.0f64), (101, 100, 100.0), (255, 100, 252.0)];
        for (ms, maximum, expected) in cases {
            let slices = command_slices(ms, maximum).unwrap();
            let sum: f64 = slices.iter().map(|s| s.milliseconds as f64).sum();
            assert_eq!(sum, expected, "slice sum for {ms} under {maximum}");
            assert_eq!(
                frame_clock(
                    CommandKind::Q1Quakeworld,
                    0,
                    0,
                    Some(maximum),
                    ms as f64
                )
                .unwrap(),
                FrameClock::Milliseconds(expected)
            );
        }
        // TS RangeError legs: non-integer, out-of-byte, bad maximum.
        assert!(frame_clock(CommandKind::Q1Quakeworld, 0, 0, Some(100), 12.5).is_err());
        assert!(frame_clock(CommandKind::Q1Quakeworld, 0, 0, Some(100), 256.0).is_err());
        assert!(frame_clock(CommandKind::Q1Quakeworld, 0, 0, Some(100), -1.0).is_err());
        assert!(frame_clock(CommandKind::Q1Quakeworld, 0, 0, Some(0), 10.0).is_err());
    }
}
