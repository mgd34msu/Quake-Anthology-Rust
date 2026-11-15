// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 source command conversion.
//! Port of `src/app/bootstrap/simulation/q3-commands.ts`: source-relative
//! aim, weapon/holdable controls, wire command conversion, and selected
//! command reconstruction.

use quake_content::game_state::UserCommand as Q3SourceUserCommand;
use quake_contracts::math::Vec3;
use quake_contracts::movement::MovementProfile;
use quake_contracts::protocol::UserCommand;
use quake_contracts::session::{CommandSource, CommandSource as SourceKind};
use quake_network::q3_message::WireUserCommand;

use crate::arsenal_intent::Q3ArsenalControls;
use crate::prediction_data::AngleSpace;

/// `relativeQ3SourceCommand`: foreign local/bot input owns absolute aim;
/// Q3 commands already contain source-relative words.
pub fn relative_q3_source_command(
    source: &SourceKind,
    dialect: &str,
    command: Q3SourceUserCommand,
    delta: Vec3,
    angle_space: Option<AngleSpace>,
) -> Q3SourceUserCommand {
    let local_or_bot = matches!(source, CommandSource::LocalSeat { .. } | CommandSource::Bot { .. });
    if angle_space == Some(AngleSpace::Absolute)
        || (angle_space.is_none() && local_or_bot && dialect != "q3")
    {
        Q3SourceUserCommand {
            angles: Vec3 {
                x: command.angles.x - delta.x,
                y: command.angles.y - delta.y,
                z: command.angles.z - delta.z,
            },
            ..command
        }
    } else {
        command
    }
}

fn command_buttons(command: &UserCommand, use_holdable: bool) -> i32 {
    let buttons = match command {
        UserCommand::Q3(q3) => q3.buttons as i32,
        UserCommand::Q1Netquake(q1) => q1.buttons as i32,
        UserCommand::Q1Quakeworld(qw) => qw.buttons as i32,
        UserCommand::Q2Classic(q2) => q2.buttons as i32,
        UserCommand::Q2Rerelease(rerelease) => rerelease.buttons as i32,
    };
    let preserved = if matches!(command, UserCommand::Q3(_)) {
        buttons & !4
    } else {
        buttons & 1
    };
    preserved | if use_holdable { 4 } else { 0 }
}

fn source_angles(command: &UserCommand) -> Vec3 {
    match command {
        UserCommand::Q3(q3) => Vec3 {
            x: q3.angle_words[0] as f32,
            y: q3.angle_words[1] as f32,
            z: q3.angle_words[2] as f32,
        },
        UserCommand::Q2Classic(q2) => Vec3 {
            x: q2.angle_shorts[0] as f32,
            y: q2.angle_shorts[1] as f32,
            z: q2.angle_shorts[2] as f32,
        },
        UserCommand::Q1Netquake(q1) => Vec3 {
            x: q1.view_angles.x,
            y: q1.view_angles.y,
            z: q1.view_angles.z,
        },
        UserCommand::Q1Quakeworld(qw) => qw.angles,
        UserCommand::Q2Rerelease(rerelease) => rerelease.angles,
    }
}

fn source_move_axis(value: f64, q1: bool) -> i32 {
    let speed = if q1 { 320.0 } else { 200.0 };
    ((value * 127.0 / speed).clamp(-127.0, 127.0)).trunc() as i32
}

/// `q3SourceCommand`: the selected player's Q3 arsenal resolves weapon
/// and holdable controls; a non-Q3 player keeps native weapon controls.
pub fn q3_source_command(
    input: &quake_contracts::session::ActorCommand,
    arsenal: &quake_contracts::movement::ArsenalState,
    product: &str,
    milliseconds: f64,
    native_weapon: i32,
) -> Result<Q3SourceUserCommand, String> {
    let controls = match &arsenal.state {
        quake_contracts::movement::WeaponState::Q3 { source_weapon, .. } => {
            let state = crate::arsenal_intent::ArsenalState {
                provider: arsenal.provider.clone(),
                source_weapon: *source_weapon as i64,
                is_q3: true,
            };
            let command = crate::arsenal_intent::MovementCommand {
                is_q3: matches!(input.command, UserCommand::Q3(_)),
                buttons: q3_buttons(&input.command),
                weapon: match &input.command {
                    UserCommand::Q3(q3) => q3.weapon as i64,
                    _ => 0,
                },
            };
            let intent = input.arsenal.as_ref().map(|intent| crate::arsenal_intent::ArsenalIntent {
                provider: intent.provider.clone(),
                weapon: intent.weapon.clone(),
                use_holdable: intent.use_holdable,
            });
            let resolved = crate::arsenal_intent::resolve_q3_arsenal_controls(
                &state,
                intent.as_ref(),
                &command,
                product,
            )?;
            crate::arsenal_intent::Q3ArsenalControls {
                attack: resolved.attack,
                use_holdable: resolved.use_holdable,
                requested_weapon: resolved.requested_weapon,
            }
        }
        _ => crate::arsenal_intent::Q3ArsenalControls {
            attack: false,
            use_holdable: input
                .arsenal
                .as_ref()
                .map(|intent| intent.use_holdable)
                .unwrap_or(matches!(&input.command, UserCommand::Q3(command) if (command.buttons as i32 & 4) != 0)),
            requested_weapon: native_weapon as i64,
        },
    };
    Ok(q3_command_for_controls(&input.command, milliseconds, &controls))
}

fn q3_buttons(command: &UserCommand) -> i64 {
    match command {
        UserCommand::Q3(q3) => q3.buttons as i64,
        UserCommand::Q1Netquake(q1) => q1.buttons as i64,
        UserCommand::Q1Quakeworld(qw) => qw.buttons as i64,
        UserCommand::Q2Classic(q2) => q2.buttons as i64,
        UserCommand::Q2Rerelease(rerelease) => rerelease.buttons as i64,
    }
}

/// `q3CommandForControls`: source client policy receives command units
/// independently of the selected PMove input.
pub fn q3_command_for_controls(
    command: &UserCommand,
    milliseconds: f64,
    controls: &Q3ArsenalControls,
) -> Q3SourceUserCommand {
    let angles = source_angles(command);
    let (forward, side, up) = match command {
        UserCommand::Q3(q3) => (q3.forward_move as i32, q3.right_move as i32, q3.up_move as i32),
        UserCommand::Q1Netquake(q1) => (
            source_move_axis(q1.forward_move, true),
            source_move_axis(q1.side_move, true),
            source_move_axis(q1.up_move, true),
        ),
        UserCommand::Q1Quakeworld(qw) => (
            source_move_axis(qw.forward_move, true),
            source_move_axis(qw.side_move, true),
            source_move_axis(qw.up_move, true),
        ),
        UserCommand::Q2Classic(q2) => (
            source_move_axis(q2.forward_move, false),
            source_move_axis(q2.side_move, false),
            source_move_axis(q2.up_move, false),
        ),
        UserCommand::Q2Rerelease(rerelease) => {
            let buttons = rerelease.buttons as i32;
            let up = if buttons & 8 != 0 {
                127
            } else if buttons & 16 != 0 {
                -127
            } else {
                0
            };
            (
                source_move_axis(rerelease.forward_move, false),
                source_move_axis(rerelease.side_move, false),
                up,
            )
        }
    };
    let (forwardmove, rightmove, upmove) = if matches!(command, UserCommand::Q3(_)) {
        (forward, side, up)
    } else {
        (forward, side, up)
    };
    Q3SourceUserCommand {
        server_time: match command {
            UserCommand::Q3(q3) => q3.server_time_milliseconds as i32,
            _ => milliseconds.trunc() as i32,
        },
        angles: match command {
            UserCommand::Q3(_) | UserCommand::Q2Classic(_) => angles,
            UserCommand::Q1Netquake(_) | UserCommand::Q1Quakeworld(_) | UserCommand::Q2Rerelease(_) => Vec3 {
                x: ((angles.x * 65536.0 / 360.0).trunc() as i32 & 65535) as f32,
                y: ((angles.y * 65536.0 / 360.0).trunc() as i32 & 65535) as f32,
                z: ((angles.z * 65536.0 / 360.0).trunc() as i32 & 65535) as f32,
            },
        },
        buttons: command_buttons(command, controls.use_holdable),
        weapon: controls.requested_weapon as i32,
        forwardmove,
        rightmove,
        upmove,
    }
}

/// `wireQ3UserCommand`: any selected command dialect as a Q3 wire command.
pub fn wire_q3_user_command(
    command: &UserCommand,
    milliseconds: f64,
    weapon: i32,
) -> WireUserCommand {
    let converted = q3_command_for_controls(
        command,
        milliseconds,
        &Q3ArsenalControls {
            attack: false,
            use_holdable: false,
            requested_weapon: weapon as i64,
        },
    );
    WireUserCommand {
        server_time: converted.server_time,
        angles: [
            converted.angles.x as i32,
            converted.angles.y as i32,
            converted.angles.z as i32,
        ],
        forwardmove: converted.forwardmove,
        rightmove: converted.rightmove,
        upmove: converted.upmove,
        buttons: converted.buttons,
        weapon: converted.weapon,
    }
}

/// `selectedQ3Command`: source spawn/inactivity frames convert a Q3 source
/// command into the selected dialect.
pub fn selected_q3_command(
    command: &Q3SourceUserCommand,
    profile: &MovementProfile,
    milliseconds: f64,
) -> UserCommand {
    let angles = Vec3 {
        x: command.angles.x * 360.0 / 65536.0,
        y: command.angles.y * 360.0 / 65536.0,
        z: command.angles.z * 360.0 / 65536.0,
    };
    let forward_move = command.forwardmove as f64 * 320.0 / 127.0;
    let side_move = command.rightmove as f64 * 320.0 / 127.0;
    let up_move = command.upmove as f64 * 320.0 / 127.0;
    match profile {
        MovementProfile::Q1Netquake(_) => UserCommand::Q1Netquake(quake_contracts::protocol::Q1UserCommand {
            acknowledged_server_time_seconds: command.server_time as f64 / 1000.0,
            view_angles: angles,
            forward_move,
            side_move,
            up_move,
            buttons: ((command.buttons & 1) | if command.upmove > 0 { 2 } else { 0 }) as f64,
            impulse: 0.0,
        }),
        MovementProfile::Q1Quakeworld(_) => UserCommand::Q1Quakeworld(quake_contracts::protocol::QwUserCommand {
            milliseconds,
            angles,
            forward_move,
            side_move,
            up_move,
            buttons: (command.buttons & 1) as f64,
            impulse: 0.0,
        }),
        MovementProfile::Q2Classic(_) => UserCommand::Q2Classic(quake_contracts::protocol::Q2UserCommand {
            milliseconds,
            angle_shorts: [
                command.angles.x as i32,
                command.angles.y as i32,
                command.angles.z as i32,
            ],
            forward_move: command.forwardmove as f64 * 200.0 / 127.0,
            side_move: command.rightmove as f64 * 200.0 / 127.0,
            up_move: command.upmove as f64 * 200.0 / 127.0,
            buttons: (command.buttons & 1) as f64,
            impulse: 0.0,
            light_level: 0.0,
        }),
        MovementProfile::Q2Rerelease(_) => {
            UserCommand::Q2Rerelease(quake_contracts::protocol::Q2RereleaseUserCommand {
                milliseconds,
                angles,
                forward_move: command.forwardmove as f64 * 200.0 / 127.0,
                side_move: command.rightmove as f64 * 200.0 / 127.0,
                buttons: ((command.buttons & 1)
                    | if command.upmove > 0 {
                        8
                    } else if command.upmove < 0 {
                        16
                    } else {
                        0
                    }) as f64,
                server_frame: 0.0,
            })
        }
        MovementProfile::Q3(_) => UserCommand::Q3(quake_contracts::protocol::Q3UserCommand {
            server_time_milliseconds: command.server_time as f64,
            angle_words: [
                command.angles.x as i32,
                command.angles.y as i32,
                command.angles.z as i32,
            ],
            buttons: command.buttons as f64,
            weapon: command.weapon as f64,
            forward_move: command.forwardmove as f64,
            right_move: command.rightmove as f64,
            up_move: command.upmove as f64,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::identity::{create_identity_owner, ProviderId};
    use quake_contracts::movement::{Q3MovementProfile, Q3Product};
    use quake_contracts::numeric::NumericProfile;
    use quake_contracts::protocol::{Q1UserCommand, Q2RereleaseUserCommand, Q2UserCommand, Q3UserCommand};
    use quake_contracts::time::ClockProfile;

    fn test_profile() -> MovementProfile {
        MovementProfile::Q3(Q3MovementProfile {
            fields: quake_contracts::movement::MovementProfileFields {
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
        })
    }

    #[test]
    fn controls_convert_each_dialect() {
        let controls = Q3ArsenalControls {
            attack: true,
            use_holdable: true,
            requested_weapon: 7,
        };
        let q3 = UserCommand::Q3(Q3UserCommand {
            server_time_milliseconds: 123.9,
            angle_words: [10, 20, 30],
            buttons: 5.0,
            weapon: 3.0,
            forward_move: 127.0,
            right_move: -64.0,
            up_move: 32.0,
        });
        let converted = q3_command_for_controls(&q3, 999.0, &controls);
        assert_eq!(converted.server_time, 123);
        assert_eq!(converted.angles, Vec3 { x: 10.0, y: 20.0, z: 30.0 });
        assert_eq!(converted.buttons, 5);
        assert_eq!(converted.weapon, 7);
        assert_eq!(converted.forwardmove, 127);
        assert_eq!(converted.rightmove, -64);
        assert_eq!(converted.upmove, 32);

        let q1 = UserCommand::Q1Netquake(Q1UserCommand {
            acknowledged_server_time_seconds: 0.0,
            view_angles: Vec3 { x: 90.0, y: 180.0, z: 0.0 },
            forward_move: 320.0,
            side_move: -160.0,
            up_move: 160.0,
            buttons: 3.0,
            impulse: 0.0,
        });
        let converted = q3_command_for_controls(&q1, 999.9, &controls);
        assert_eq!(converted.server_time, 999);
        assert_eq!(converted.angles, Vec3 { x: 16384.0, y: 32768.0, z: 0.0 });
        assert_eq!(converted.buttons, 5);
        assert_eq!(converted.forwardmove, 127);
        assert_eq!(converted.rightmove, -63);
        assert_eq!(converted.upmove, 63);

        let rerelease = UserCommand::Q2Rerelease(Q2RereleaseUserCommand {
            milliseconds: 0.0,
            angles: Vec3::default(),
            forward_move: 200.0,
            side_move: -100.0,
            buttons: 9.0,
            server_frame: 0.0,
        });
        let converted = q3_command_for_controls(&rerelease, 999.0, &controls);
        assert_eq!(converted.upmove, 127);
        assert_eq!(converted.forwardmove, 127);
        assert_eq!(converted.rightmove, -63);
    }

    #[test]
    fn wire_and_selected_round_trip_q3() {
        let q3 = UserCommand::Q3(Q3UserCommand {
            server_time_milliseconds: 100.0,
            angle_words: [100, 200, 300],
            buttons: 1.0,
            weapon: 5.0,
            forward_move: 64.0,
            right_move: -32.0,
            up_move: 16.0,
        });
        let wire = wire_q3_user_command(&q3, 100.0, 5);
        assert_eq!(wire.angles, [100, 200, 300]);
        assert_eq!(wire.buttons, 1);
        let source = Q3SourceUserCommand {
            server_time: wire.server_time,
            angles: Vec3 {
                x: wire.angles[0] as f32,
                y: wire.angles[1] as f32,
                z: wire.angles[2] as f32,
            },
            buttons: wire.buttons,
            weapon: wire.weapon,
            forwardmove: wire.forwardmove,
            rightmove: wire.rightmove,
            upmove: wire.upmove,
        };
        let selected = selected_q3_command(&source, &test_profile(), 100.0);
        assert_eq!(selected, q3);
    }

    #[test]
    fn relative_and_q1_selection() {
        let owner = create_identity_owner("source");
        let bot = CommandSource::Bot {
            provider: ProviderId::from("bot"),
        };
        let mut command = Q3SourceUserCommand::default();
        command.angles = Vec3 { x: 100.0, y: 200.0, z: 300.0 };
        let relative = relative_q3_source_command(
            &bot,
            "q1-netquake",
            command,
            Vec3 { x: 10.0, y: 20.0, z: 30.0 },
            None,
        );
        assert_eq!(relative.angles, Vec3 { x: 90.0, y: 180.0, z: 270.0 });
        let unchanged = relative_q3_source_command(
            &bot,
            "q3",
            command,
            Vec3 { x: 10.0, y: 20.0, z: 30.0 },
            None,
        );
        assert_eq!(unchanged.angles, Vec3 { x: 100.0, y: 200.0, z: 300.0 });

        command.server_time = 1000;
        command.buttons = 1 | 2;
        command.forwardmove = 127;
        command.rightmove = -127;
        command.upmove = 127;
        let profile = MovementProfile::Q1Netquake(quake_contracts::movement::Q1MovementProfile {
            fields: quake_contracts::movement::MovementProfileFields {
                id: "q1".to_string(),
                clock: ClockProfile::Q1Netquake {
                    minimum_frame_seconds: 0.001,
                    maximum_frame_seconds: 0.1,
                    fixed_frame_seconds: None,
                },
                numeric: NumericProfile::q1_donor(),
            },
            edition: quake_contracts::movement::Q1MovementEdition::Classic,
            parameters: quake_contracts::movement::Q1MovementParameters {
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
        });
        let selected = selected_q3_command(&command, &profile, 100.0);
        let UserCommand::Q1Netquake(q1) = selected else { panic!() };
        assert_eq!(q1.acknowledged_server_time_seconds, 1.0);
        assert_eq!(q1.view_angles.x, command.angles.x * 360.0 / 65536.0);
        assert_eq!(q1.forward_move, 320.0);
        assert_eq!(q1.side_move, -320.0);
        assert_eq!(q1.buttons, 3.0);
        let _ = owner;
    }

    #[test]
    fn source_command_player_adapter() {
        use quake_contracts::movement::{ArsenalState, WeaponState};
        use quake_contracts::session::ActorCommand;
        let owner = create_identity_owner("source");
        let input = ActorCommand {
            actor: owner.actor(1, 0),
            source: CommandSource::Bot { provider: "q3:bot".to_string() },
            sequence: 1.0,
            angle_space: None,
            command: UserCommand::Q3(Q3UserCommand {
                server_time_milliseconds: 100.0,
                angle_words: [10, 20, 30],
                buttons: 5.0,
                weapon: 3.0,
                forward_move: 127.0,
                right_move: -64.0,
                up_move: 32.0,
            }),
            arsenal: None,
        };
        let arsenal = ArsenalState {
            provider: "q3:provider".to_string(),
            active_weapon: None,
            state: WeaponState::Q3 { source_weapon: 2, state: 0, time_milliseconds: 0 },
            ammo: Vec::new(),
        };
        let source = q3_source_command(&input, &arsenal, "missionpack", 100.0, 9).unwrap();
        assert_eq!(source.weapon, 3);
        assert_eq!(source.buttons, 5);
        let mut non_q3 =  UserCommand::Q1Netquake(Q1UserCommand {
            acknowledged_server_time_seconds: 0.0,
            view_angles: Vec3 { x: 90.0, y: 0.0, z: 0.0 },
            forward_move: 320.0,
            side_move: 0.0,
            up_move: 0.0,
            buttons: 0.0,
            impulse: 0.0,
        });
        let mut input2 = input.clone();
        input2.command = non_q3.clone();
        let source = q3_source_command(&input2, &arsenal, "missionpack", 100.0, 9).unwrap();
        assert_eq!(source.weapon, 2);
    }
}
