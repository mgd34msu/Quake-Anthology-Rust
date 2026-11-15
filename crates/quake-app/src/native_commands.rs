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
    let (milliseconds, forward_move, side_move, up_move, buttons, impulse, server_frame) = match command {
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
    let jump = if classic { up_move > 0.0 } else { buttons & 8 != 0 };
    let crouch = if classic { up_move < 0.0 } else { buttons & 16 != 0 };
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
    let word = |angle: f64| ((angle * 65536.0 / 360.0).trunc() as i32 & 65535) as i32;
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
            buttons: ((if attack { 1 } else { 0 }) | if jump { 8 } else { 0 } | if crouch { 16 } else { 0 }) as f64,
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
                up_move: if jump { 127.0 } else if crouch { -127.0 } else { 0.0 },
            }))
        }
    }
}

/// `nativeMoveSlices`: quote one guest interval in provider quanta.
pub fn native_move_slices(
    clock: &ClockProfile,
    milliseconds: f64,
    carry: f64,
) -> (Vec<f64>, f64) {
    let fixed = match clock {
        ClockProfile::Q1Netquake {
            fixed_frame_seconds: Some(seconds),
            ..
        } if *seconds > 0.0 => Some(seconds * 1000.0),
        _ => None,
    };
    let maximum = match clock {
        ClockProfile::Q1Netquake {
            maximum_frame_seconds, ..
        } => Some(maximum_frame_seconds * 1000.0),
        ClockProfile::Q1Quakeworld {
            maximum_command_milliseconds,
        } => Some(*maximum_command_milliseconds as f64),
        _ => None,
    };
    if let Some(fixed) = fixed {
        let total = carry + milliseconds;
        let count = ((total / fixed) + 1e-9).floor().max(0.0) as usize;
        return (
            vec![fixed; count],
            (total - count as f64 * fixed).max(0.0),
        );
    }
    if maximum.is_none() || !(maximum.unwrap_or(0.0) > 0.0) || milliseconds <= maximum.unwrap_or(0.0) {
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

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::movement::{MovementProfileFields, Q1MovementEdition, Q1MovementParameters, Q1MovementProfile, Q3MovementProfile, Q3Product};
    use quake_contracts::numeric::NumericProfile;
    use quake_contracts::protocol::Q2UserCommand;

    fn profile(kind: &str) -> MovementProfile {
        match kind {
            "q1-netquake" => MovementProfile::Q1Netquake(Q1MovementProfile {
                fields: MovementProfileFields {
                    id: "q1".to_string(),
                    clock: ClockProfile::Q1Netquake {
                        minimum_frame_seconds: 0.001,
                        maximum_frame_seconds: 0.1,
                        fixed_frame_seconds: None,
                    },
                    numeric: NumericProfile::q1_donor(),
                },
                edition: Q1MovementEdition::Classic,
                parameters: Q1MovementParameters {
                    gravity: 800.0,
                    stop_speed: 100.0,
                    max_speed: 320.0,
                    spectator_max_speed: 500.0,
                    accelerate: 10.0,
                    air_accelerate: 1.0,
                    water_accelerate: 10.0,
                    friction: 4.0,
                    water_friction: 4.0,
                    entity_gravity: 1.0,
                },
                edge_friction: 2.0,
                no_clip_angle_hack: false,
            }),
            _ => MovementProfile::Q3(Q3MovementProfile {
                fields: MovementProfileFields {
                    id: "q3".to_string(),
                    clock: ClockProfile::Q1Netquake {
                        minimum_frame_seconds: 0.001,
                        maximum_frame_seconds: 0.1,
                        fixed_frame_seconds: None,
                    },
                    numeric: NumericProfile::q3_binary32(),
                },
                product: Q3Product::Baseq3,
                fixed_milliseconds: None,
                no_footsteps: false,
                ladders: None,
            }),
        }
    }

    fn arsenal() -> ArsenalState {
        ArsenalState {
            provider: "q3".to_string(),
            active_weapon: None,
            state: WeaponState::Q3 {
                source_weapon: 7,
                state: 0,
                time_milliseconds: 0,
            },
            ammo: Vec::new(),
        }
    }

    #[test]
    fn native_command_dialects() {
        let command = UserCommand::Q2Classic(Q2UserCommand {
            milliseconds: 16.0,
            angle_shorts: [0; 3],
            forward_move: 200.0,
            side_move: -100.0,
            up_move: 50.0,
            buttons: 1.0,
            impulse: 3.0,
            light_level: 0.0,
        });
        let aim = Vec3 { x: 90.0, y: 180.0, z: 0.0 };
        let q1 = selected_native_command(&command, aim, &profile("q1-netquake"), &arsenal(), 1000.0).unwrap();
        let UserCommand::Q1Netquake(q1) = q1 else { panic!() };
        assert_eq!(q1.acknowledged_server_time_seconds, 1.0);
        assert_eq!(q1.view_angles, aim);
        assert_eq!(q1.forward_move, 320.0);
        assert_eq!(q1.side_move, -160.0);
        assert_eq!(q1.up_move, 80.0);
        assert_eq!(q1.buttons, 3.0);
        assert_eq!(q1.impulse, 3.0);

        let q3 = selected_native_command(&command, aim, &profile("q3"), &arsenal(), 1000.0).unwrap();
        let UserCommand::Q3(q3) = q3 else { panic!() };
        assert_eq!(q3.angle_words, [16384, 32768, 0]);
        assert_eq!(q3.buttons, 1.0);
        assert_eq!(q3.weapon, 7.0);
        assert_eq!(q3.forward_move, 127.0);
        assert_eq!(q3.right_move, -63.0);
        assert_eq!(q3.up_move, 127.0);
    }

    #[test]
    fn native_move_slice_capacity() {
        let fixed = ClockProfile::Q1Netquake {
            minimum_frame_seconds: 0.001,
            maximum_frame_seconds: 0.1,
            fixed_frame_seconds: Some(0.016),
        };
        let (slices, carry) = native_move_slices(&fixed, 40.0, 2.0);
        assert_eq!(slices, vec![16.0, 16.0]);
        assert_eq!(carry, 10.0);
        let maximum = ClockProfile::Q1Quakeworld {
            maximum_command_milliseconds: 50,
        };
        let (slices, carry) = native_move_slices(&maximum, 120.0, 2.0);
        assert_eq!(slices, vec![50.0, 50.0, 20.0]);
        assert_eq!(carry, 0.0);
        let unbounded = native_move_slices(&ClockProfile::Q2Classic { frame_milliseconds: 17 }, 120.0, 2.0);
        assert_eq!(unbounded, (vec![120.0], 0.0));
    }
}
