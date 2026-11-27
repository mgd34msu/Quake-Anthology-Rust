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
                [
                    command.angles.x as f64,
                    command.angles.y as f64,
                    command.angles.z as f64,
                ],
                [
                    movement.delta_angles.x as f64,
                    movement.delta_angles.y as f64,
                    movement.delta_angles.z as f64,
                ],
                movement.flags,
                numeric,
            );
            Ok(Vec3 {
                x: view[0] as f32,
                y: view[1] as f32,
                z: view[2] as f32,
            })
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
            Ok(Vec3 {
                x: view[0] as f32,
                y: view[1] as f32,
                z: view[2] as f32,
            })
        }
        (UserCommand::Q3(command), MovementState::Q3(movement)) => {
            let (_, view) = quake_movement::q3_prediction_view::update_q3_prediction_view(
                movement.movement_type,
                movement.delta_angle_words,
                [
                    movement.view_angles.x as f64,
                    movement.view_angles.y as f64,
                    movement.view_angles.z as f64,
                ],
                health as f64,
                command.angle_words,
            );
            Ok(Vec3 {
                x: view[0] as f32,
                y: view[1] as f32,
                z: view[2] as f32,
            })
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
                return Err("QuakeWorld command milliseconds must fit its source byte".to_string());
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
