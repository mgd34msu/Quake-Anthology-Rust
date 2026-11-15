// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeC client command adapter.
//! Port of `src/app/bootstrap/simulation/quakec-client-adapter.ts`:
//! translates physical actions into the source QC ABI while retaining
//! source weapon impulses, detects source jumps across a client
//! transition, consumes held jump inputs, and forces free movement.

use quake_contracts::math::Vec3;
use quake_contracts::movement::MovementState;
use quake_contracts::protocol::{Q1UserCommand, UserCommand};

fn angle_short_shorts_to_degrees(words: &[i32; 3]) -> Vec3 {
    Vec3 {
        x: (words[0] as f64 * 360.0 / 65536.0) as f32,
        y: (words[1] as f64 * 360.0 / 65536.0) as f32,
        z: (words[2] as f64 * 360.0 / 65536.0) as f32,
    }
}

/// `quakeCClientCommand`.
pub fn quake_c_client_command(command: &UserCommand) -> Q1UserCommand {
    match command {
        UserCommand::Q1Netquake(command) => command.clone(),
        UserCommand::Q1Quakeworld(command) => Q1UserCommand {
            acknowledged_server_time_seconds: 0.0,
            view_angles: command.angles,
            forward_move: command.forward_move,
            side_move: command.side_move,
            up_move: command.up_move,
            buttons: ((command.buttons as i32 & 1) | if (command.buttons as i32 & 2) != 0 { 2 } else { 0 }) as f64,
            impulse: command.impulse,
        },
        UserCommand::Q2Rerelease(command) => {
            let jump = (command.buttons as i32 & 8) != 0;
            Q1UserCommand {
                acknowledged_server_time_seconds: 0.0,
                view_angles: command.angles,
                forward_move: command.forward_move,
                side_move: command.side_move,
                up_move: if jump { 1.0 } else { 0.0 },
                buttons: ((command.buttons as i32 & 1) | if jump { 2 } else { 0 }) as f64,
                impulse: 0.0,
            }
        }
        UserCommand::Q2Classic(command) => {
            let jump = command.up_move >= 10.0;
            Q1UserCommand {
                acknowledged_server_time_seconds: 0.0,
                view_angles: angle_short_shorts_to_degrees(&command.angle_shorts),
                forward_move: command.forward_move,
                side_move: command.side_move,
                up_move: command.up_move,
                buttons: ((command.buttons as i32 & 1) | if jump { 2 } else { 0 }) as f64,
                impulse: command.impulse,
            }
        }
        UserCommand::Q3(command) => {
            let jump = command.up_move >= 10.0;
            Q1UserCommand {
                acknowledged_server_time_seconds: 0.0,
                view_angles: angle_short_shorts_to_degrees(&command.angle_words),
                forward_move: command.forward_move,
                side_move: command.right_move,
                up_move: command.up_move,
                buttons: ((command.buttons as i32 & 1) | if jump { 2 } else { 0 }) as f64,
                impulse: 0.0,
            }
        }
    }
}

/// `QuakeCClientTransitionState`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct QuakeCClientTransitionState {
    pub flags: i32,
    pub velocity: Vec3,
}

/// `QuakeCClientMovement`.
#[derive(Clone, Debug, PartialEq)]
pub struct QuakeCClientMovement {
    pub command: UserCommand,
    pub source_jump: bool,
}

/// `quakeCSourceJump`: a source jump is a translated jump button whose
/// before/after flags clear the 512/4096 jump mask pair while the
/// vertical velocity rises.
pub fn quake_c_source_jump(
    command: &UserCommand,
    before: &QuakeCClientTransitionState,
    after: &QuakeCClientTransitionState,
) -> bool {
    const JUMP_FLAGS: i32 = 512 | 4096;
    (quake_c_client_command(command).buttons as i32 & 2) != 0
        && (before.flags & JUMP_FLAGS) == JUMP_FLAGS
        && (after.flags & JUMP_FLAGS) == 0
        && after.velocity.z > before.velocity.z
}

/// `consumeQuakeCJump`: clear the held jump input for the selected
/// dialect after the source transition has consumed it.
pub fn consume_quake_c_jump(command: &UserCommand) -> UserCommand {
    match command {
        UserCommand::Q1Netquake(command) => UserCommand::Q1Netquake(Q1UserCommand {
            buttons: (command.buttons as i32 & !2) as f64,
            ..command.clone()
        }),
        UserCommand::Q1Quakeworld(command) => UserCommand::Q1Quakeworld(quake_contracts::protocol::QwUserCommand {
            buttons: (command.buttons as i32 & !2) as f64,
            ..command.clone()
        }),
        UserCommand::Q2Rerelease(command) => UserCommand::Q2Rerelease(quake_contracts::protocol::Q2RereleaseUserCommand {
            buttons: (command.buttons as i32 & !8) as f64,
            ..command.clone()
        }),
        UserCommand::Q2Classic(command) => UserCommand::Q2Classic(quake_contracts::protocol::Q2UserCommand {
            up_move: if command.up_move > 0.0 { 0.0 } else { command.up_move },
            ..command.clone()
        }),
        UserCommand::Q3(command) => UserCommand::Q3(quake_contracts::protocol::Q3UserCommand {
            up_move: if command.up_move > 0.0 { 0.0 } else { command.up_move },
            ..command.clone()
        }),
    }
}

/// `quakeCFreeMovement`: QW spectators own free flight independently
/// of the selected physics dialect.
pub fn quake_c_free_movement(state: &MovementState) -> MovementState {
    match state {
        MovementState::Q1Netquake(state) => MovementState::Q1Netquake(quake_contracts::movement::Q1MovementState {
            move_type: 8,
            ..state.clone()
        }),
        MovementState::Q1Quakeworld(state) => MovementState::Q1Quakeworld(quake_contracts::movement::QwMovementState {
            spectator: 1,
            ..state.clone()
        }),
        MovementState::Q2Classic(state) => MovementState::Q2Classic(quake_contracts::protocol::Q2MovementState {
            state_type: 1,
            ..state.clone()
        }),
        MovementState::Q2Rerelease(state) => MovementState::Q2Rerelease(quake_contracts::protocol::Q2RereleaseMovementState {
            state_type: 2,
            ..state.clone()
        }),
        MovementState::Q3(state) => MovementState::Q3(quake_contracts::movement::Q3MovementState {
            movement_type: 1,
            ..state.clone()
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::math::Vec3;
    use quake_contracts::protocol::{
        Q1UserCommand, Q2RereleaseUserCommand, Q2UserCommand, Q3UserCommand, QwUserCommand,
    };
    use quake_contracts::scene_trace::TraceHit;

    fn angles() -> Vec3 {
        Vec3 { x: 1.0, y: 2.0, z: 3.0 }
    }

    #[test]
    fn classic_and_q3_angles_use_short_words() {
        let classic = UserCommand::Q2Classic(Q2UserCommand {
            milliseconds: 16.0,
            angle_shorts: [0, 16384, 32768],
            forward_move: 10.0,
            side_move: 20.0,
            up_move: 11.0,
            buttons: 3.0,
            impulse: 4.0,
            light_level: 0.0,
        });
        let converted = quake_c_client_command(&classic);
        assert_eq!(converted.view_angles, Vec3 { x: 0.0, y: 90.0, z: 180.0 });
        assert_eq!(converted.buttons, 3.0);
        assert_eq!(converted.impulse, 4.0);

        let q3 = UserCommand::Q3(Q3UserCommand {
            server_time_milliseconds: 100.0,
            angle_words: [16384, 0, 0],
            buttons: 1.0,
            weapon: 2.0,
            forward_move: 10.0,
            right_move: 20.0,
            up_move: 0.0,
        });
        let converted = quake_c_client_command(&q3);
        assert_eq!(converted.view_angles, Vec3 { x: 90.0, y: 0.0, z: 0.0 });
        assert_eq!(converted.side_move, 20.0);
        assert_eq!(converted.buttons, 1.0);
        assert_eq!(converted.impulse, 0.0);
    }

    #[test]
    fn rerelease_jump_maps_to_netquake_button() {
        let command = UserCommand::Q2Rerelease(Q2RereleaseUserCommand {
            milliseconds: 16.0,
            angles: angles(),
            forward_move: 10.0,
            side_move: 20.0,
            buttons: 9.0,
            server_frame: 0.0,
        });
        let converted = quake_c_client_command(&command);
        assert_eq!(converted.up_move, 1.0);
        assert_eq!(converted.buttons, 3.0);
        assert_eq!(converted.impulse, 0.0);
    }

    #[test]
    fn source_jump_requires_flag_clear_and_rising_velocity() {
        let command = UserCommand::Q1Quakeworld(QwUserCommand {
            milliseconds: 16.0,
            angles: angles(),
            forward_move: 0.0,
            side_move: 0.0,
            up_move: 0.0,
            buttons: 2.0,
            impulse: 0.0,
        });
        let before = QuakeCClientTransitionState { flags: 512 | 4096, velocity: Vec3 { x: 0.0, y: 0.0, z: 0.0 } };
        let after = QuakeCClientTransitionState { flags: 0, velocity: Vec3 { x: 0.0, y: 0.0, z: 1.0 } };
        assert!(quake_c_source_jump(&command, &before, &after));
        assert!(!quake_c_source_jump(&command, &before, &QuakeCClientTransitionState { flags: 0, velocity: Vec3 { x: 0.0, y: 0.0, z: 0.0 } }));
    }

    #[test]
    fn consume_jump_clears_selected_input() {
        let classic = UserCommand::Q2Classic(Q2UserCommand {
            milliseconds: 16.0,
            angle_shorts: [0, 0, 0],
            forward_move: 0.0,
            side_move: 0.0,
            up_move: 11.0,
            buttons: 0.0,
            impulse: 0.0,
            light_level: 0.0,
        });
        let consumed = consume_quake_c_jump(&classic);
        let UserCommand::Q2Classic(command) = consumed else { panic!() };
        assert_eq!(command.up_move, 0.0);

        let rerelease = UserCommand::Q2Rerelease(Q2RereleaseUserCommand {
            milliseconds: 16.0,
            angles: angles(),
            forward_move: 0.0,
            side_move: 0.0,
            buttons: 9.0,
            server_frame: 0.0,
        });
        let consumed = consume_quake_c_jump(&rerelease);
        let UserCommand::Q2Rerelease(command) = consumed else { panic!() };
        assert_eq!(command.buttons, 1.0);
    }

    #[test]
    fn free_movement_sets_spectator_or_noclip_type() {
        let netquake = MovementState::Q1Netquake(quake_contracts::movement::Q1MovementState {
            origin: Vec3::default(),
            velocity: Vec3::default(),
            angles: Vec3::default(),
            old_origin: Vec3::default(),
            angular_velocity: Vec3::default(),
            view_angles: Vec3::default(),
            punch_angles: Vec3::default(),
            move_type: 0,
            flags: 0,
            ground: TraceHit::None,
            water_level: 0,
            water_type: 0,
            teleport_time_seconds: 0.0,
            water_jump_direction: Vec3::default(),
            ideal_pitch: 0.0,
            fix_angle: false,
            health: 100,
        });
        let MovementState::Q1Netquake(state) = quake_c_free_movement(&netquake) else { panic!() };
        assert_eq!(state.move_type, 8);

        let quakeworld = MovementState::Q1Quakeworld(quake_contracts::movement::QwMovementState {
            origin: Vec3::default(),
            velocity: Vec3::default(),
            angles: Vec3::default(),
            old_buttons: 0,
            water_jump_time_seconds: 0.0,
            dead: false,
            spectator: 0,
            ground: TraceHit::None,
        });
        let MovementState::Q1Quakeworld(state) = quake_c_free_movement(&quakeworld) else { panic!() };
        assert_eq!(state.spectator, 1);

        let netquake_command = UserCommand::Q1Netquake(Q1UserCommand {
            acknowledged_server_time_seconds: 1.0,
            view_angles: angles(),
            forward_move: 0.0,
            side_move: 0.0,
            up_move: 0.0,
            buttons: 0.0,
            impulse: 0.0,
        });
        assert_eq!(quake_c_client_command(&netquake_command).acknowledged_server_time_seconds, 1.0);
    }
}
