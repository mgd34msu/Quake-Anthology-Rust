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
            buttons: ((command.buttons as i32 & 1)
                | if (command.buttons as i32 & 2) != 0 {
                    2
                } else {
                    0
                }) as f64,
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
        UserCommand::Q1Quakeworld(command) => {
            UserCommand::Q1Quakeworld(quake_contracts::protocol::QwUserCommand {
                buttons: (command.buttons as i32 & !2) as f64,
                ..command.clone()
            })
        }
        UserCommand::Q2Rerelease(command) => {
            UserCommand::Q2Rerelease(quake_contracts::protocol::Q2RereleaseUserCommand {
                buttons: (command.buttons as i32 & !8) as f64,
                ..command.clone()
            })
        }
        UserCommand::Q2Classic(command) => {
            UserCommand::Q2Classic(quake_contracts::protocol::Q2UserCommand {
                up_move: if command.up_move > 0.0 {
                    0.0
                } else {
                    command.up_move
                },
                ..command.clone()
            })
        }
        UserCommand::Q3(command) => UserCommand::Q3(quake_contracts::protocol::Q3UserCommand {
            up_move: if command.up_move > 0.0 {
                0.0
            } else {
                command.up_move
            },
            ..command.clone()
        }),
    }
}

/// `quakeCFreeMovement`: QW spectators own free flight independently
/// of the selected physics dialect.
pub fn quake_c_free_movement(state: &MovementState) -> MovementState {
    match state {
        MovementState::Q1Netquake(state) => {
            MovementState::Q1Netquake(quake_contracts::movement::Q1MovementState {
                move_type: 8,
                ..state.clone()
            })
        }
        MovementState::Q1Quakeworld(state) => {
            MovementState::Q1Quakeworld(quake_contracts::movement::QwMovementState {
                spectator: 1,
                ..state.clone()
            })
        }
        MovementState::Q2Classic(state) => {
            MovementState::Q2Classic(quake_contracts::protocol::Q2MovementState {
                state_type: 1,
                ..state.clone()
            })
        }
        MovementState::Q2Rerelease(state) => {
            MovementState::Q2Rerelease(quake_contracts::protocol::Q2RereleaseMovementState {
                state_type: 2,
                ..state.clone()
            })
        }
        MovementState::Q3(state) => MovementState::Q3(quake_contracts::movement::Q3MovementState {
            movement_type: 1,
            ..state.clone()
        }),
    }
}
