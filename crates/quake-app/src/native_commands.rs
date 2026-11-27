// SPDX-License-Identifier: GPL-2.0-or-later
//! Native Q2 command conversion.
//! Port of `src/app/bootstrap/simulation/native-commands.ts`:
//! selected native command and guest interval slicing.

use quake_contracts::math::Vec3;
use quake_contracts::movement::{ArsenalState, MovementProfile, WeaponState};
use quake_contracts::protocol::{
    Q1UserCommand, Q2RereleaseUserCommand, Q2UserCommand, Q3UserCommand, QwUserCommand, UserCommand,
};
use quake_contracts::time::ClockProfile;

/// `selectedNativeCommand`: a native Q2 client command re-expressed in the
/// selected movement dialect.
pub fn selected_native_command(
    command: &UserCommand,
    aim: Vec3,
    profile: &MovementProfile,
    arsenal: &ArsenalState,
    server_time_milliseconds: f64,
) -> Result<UserCommand, String> {
    let (milliseconds, forward_move, side_move, up_move, buttons, impulse, server_frame) =
        match command {
            UserCommand::Q2Classic(q2) => (
                q2.milliseconds,
                q2.forward_move,
                q2.side_move,
                q2.up_move,
                q2.buttons as i32,
                q2.impulse,
                0.0,
            ),
            UserCommand::Q2Rerelease(rerelease) => (
                rerelease.milliseconds,
                rerelease.forward_move,
                rerelease.side_move,
                0.0,
                rerelease.buttons as i32,
                0.0,
                rerelease.server_frame,
            ),
            _ => return Err("Native command requires a Q2 command".to_string()),
        };
    let classic = matches!(command, UserCommand::Q2Classic(_));
    let jump = if classic {
        up_move > 0.0
    } else {
        buttons & 8 != 0
    };
    let crouch = if classic {
        up_move < 0.0
    } else {
        buttons & 16 != 0
    };
    let attack = buttons & 1 != 0;
    let up = if classic {
        up_move * 320.0 / 200.0
    } else if jump {
        320.0
    } else if crouch {
        -320.0
    } else {
        0.0
    };
    let quintic = |value: f64| (value * 320.0) / 200.0;
    let word = |angle: f64| (angle * 65536.0 / 360.0).trunc() as i32 & 65535;
    let axis127 = |value: f64| ((value * 127.0 / 200.0).clamp(-127.0, 127.0)).trunc() as i32;
    match profile {
        MovementProfile::Q1Netquake(_) => Ok(UserCommand::Q1Netquake(Q1UserCommand {
            acknowledged_server_time_seconds: server_time_milliseconds / 1000.0,
            view_angles: aim,
            forward_move: quintic(forward_move),
            side_move: quintic(side_move),
            up_move: up,
            buttons: ((if attack { 1 } else { 0 }) | if jump { 2 } else { 0 }) as f64,
            impulse: if classic { impulse } else { 0.0 },
        })),
        MovementProfile::Q1Quakeworld(_) => Ok(UserCommand::Q1Quakeworld(QwUserCommand {
            milliseconds,
            angles: aim,
            forward_move: quintic(forward_move),
            side_move: quintic(side_move),
            up_move: up,
            buttons: ((if attack { 1 } else { 0 }) | if jump { 2 } else { 0 }) as f64,
            impulse: if classic { impulse } else { 0.0 },
        })),
        MovementProfile::Q2Classic(_) => Ok(UserCommand::Q2Classic(Q2UserCommand {
            milliseconds,
            angle_shorts: [word(aim.x as f64), word(aim.y as f64), word(aim.z as f64)],
            forward_move: forward_move.trunc(),
            side_move: side_move.trunc(),
            up_move: if classic {
                up_move
            } else if jump {
                200.0
            } else if crouch {
                -200.0
            } else {
                0.0
            },
            buttons: if attack { 1.0 } else { 0.0 },
            impulse: if classic { impulse } else { 0.0 },
            light_level: 0.0,
        })),
        MovementProfile::Q2Rerelease(_) => Ok(UserCommand::Q2Rerelease(Q2RereleaseUserCommand {
            milliseconds,
            angles: aim,
            forward_move,
            side_move,
            buttons: ((if attack { 1 } else { 0 })
                | if jump { 8 } else { 0 }
                | if crouch { 16 } else { 0 }) as f64,
            server_frame: if classic { 0.0 } else { server_frame },
        })),
        MovementProfile::Q3(_) => {
            let weapon = match &arsenal.state {
                WeaponState::Q3 { source_weapon, .. } => *source_weapon,
                _ => 0,
            };
            Ok(UserCommand::Q3(Q3UserCommand {
                server_time_milliseconds,
                angle_words: [word(aim.x as f64), word(aim.y as f64), word(aim.z as f64)],
                buttons: if attack { 1.0 } else { 0.0 },
                weapon: weapon as f64,
                forward_move: axis127(forward_move) as f64,
                right_move: axis127(side_move) as f64,
                up_move: if jump {
                    127.0
                } else if crouch {
                    -127.0
                } else {
                    0.0
                },
            }))
        }
    }
}

/// `nativeMoveSlices`: quote one guest interval in provider quanta.
pub fn native_move_slices(clock: &ClockProfile, milliseconds: f64, carry: f64) -> (Vec<f64>, f64) {
    let fixed = match clock {
        ClockProfile::Q1Netquake {
            fixed_frame_seconds: Some(seconds),
            ..
        } if *seconds > 0.0 => Some(seconds * 1000.0),
        _ => None,
    };
    let maximum = match clock {
        ClockProfile::Q1Netquake {
            maximum_frame_seconds,
            ..
        } => Some(maximum_frame_seconds * 1000.0),
        ClockProfile::Q1Quakeworld {
            maximum_command_milliseconds,
        } => Some(*maximum_command_milliseconds as f64),
        _ => None,
    };
    if let Some(fixed) = fixed {
        let total = carry + milliseconds;
        let count = ((total / fixed) + 1e-9).floor().max(0.0) as usize;
        return (vec![fixed; count], (total - count as f64 * fixed).max(0.0));
    }
    if maximum.is_none()
        || !matches!(
            maximum.unwrap_or(0.0).partial_cmp(&0.0),
            Some(std::cmp::Ordering::Greater)
        )
        || milliseconds <= maximum.unwrap_or(0.0)
    {
        return (vec![milliseconds], 0.0);
    }
    let maximum = maximum.unwrap();
    let mut slices = Vec::new();
    let mut left = milliseconds;
    while left > maximum {
        slices.push(maximum);
        left -= maximum;
    }
    if left > 0.0 {
        slices.push(left);
    }
    (slices, 0.0)
}
