// SPDX-License-Identifier: GPL-2.0-or-later
//! Mod client command transforms.
//! Port of `src/world/session/mod-client-command.ts`.

use quake_contracts::math::Vec3;
use quake_contracts::mod_callbacks::{ModClientInputOutput, ModClientScalarInput};
use quake_contracts::protocol::{AngleWords, UserCommand};

/// The same units used by the existing cross-game source command translators.
pub fn mod_client_move_scale(command: &UserCommand) -> f64 {
    match command {
        UserCommand::Q3(_) => 127.0,
        UserCommand::Q1Netquake(_) | UserCommand::Q1Quakeworld(_) => 320.0,
        _ => 200.0,
    }
}

pub fn mod_client_command_impulse(command: &UserCommand) -> f64 {
    match command {
        UserCommand::Q3(_) | UserCommand::Q2Rerelease(_) => 0.0,
        UserCommand::Q1Netquake(cmd) => cmd.impulse,
        UserCommand::Q1Quakeworld(cmd) => cmd.impulse,
        UserCommand::Q2Classic(cmd) => cmd.impulse,
    }
}

pub fn mod_client_command_aim(command: &UserCommand, aim: Vec3, previous: Vec3) -> UserCommand {
    match command {
        UserCommand::Q1Netquake(cmd) => {
            let mut out = cmd.clone();
            out.view_angles = aim;
            UserCommand::Q1Netquake(out)
        }
        UserCommand::Q1Quakeworld(cmd) => {
            let mut out = cmd.clone();
            out.angles = aim_shift(cmd.angles, aim, previous);
            UserCommand::Q1Quakeworld(out)
        }
        UserCommand::Q2Rerelease(cmd) => {
            let mut out = cmd.clone();
            out.angles = aim_shift(cmd.angles, aim, previous);
            UserCommand::Q2Rerelease(out)
        }
        UserCommand::Q2Classic(cmd) => {
            let mut out = cmd.clone();
            out.angle_shorts = angle_word_shift(cmd.angle_shorts, aim, previous);
            UserCommand::Q2Classic(out)
        }
        UserCommand::Q3(cmd) => {
            let mut out = cmd.clone();
            out.angle_words = angle_word_shift(cmd.angle_words, aim, previous);
            UserCommand::Q3(out)
        }
    }
}

fn aim_shift(angles: Vec3, aim: Vec3, previous: Vec3) -> Vec3 {
    // Donor-binary64 math: f64 intermediates, f32 only at the store.
    Vec3 {
        x: (angles.x as f64 + aim.x as f64 - previous.x as f64) as f32,
        y: (angles.y as f64 + aim.y as f64 - previous.y as f64) as f32,
        z: (angles.z as f64 + aim.z as f64 - previous.z as f64) as f32,
    }
}

fn angle_word_shift(source: AngleWords, aim: Vec3, previous: Vec3) -> AngleWords {
    let delta =
        |aim: f32, previous: f32| ((aim as f64 - previous as f64) * 65536.0 / 360.0).trunc() as i64;
    [
        (source[0] as i64 + delta(aim.x, previous.x)) as i32,
        (source[1] as i64 + delta(aim.y, previous.y)) as i32,
        (source[2] as i64 + delta(aim.z, previous.z)) as i32,
    ]
}

pub fn mod_client_command_scalar(
    command: &UserCommand,
    input: ModClientScalarInput,
    value: f64,
) -> Result<UserCommand, String> {
    if !value.is_finite() {
        return Err("Source input output must be finite".to_string());
    }
    let bit = |buttons: f64, mask: f64, enabled: bool| {
        if enabled {
            (buttons as i32 | mask as i32) as f64
        } else {
            (buttons as i32 & !(mask as i32)) as f64
        }
    };
    match input {
        ModClientScalarInput::Attack => Ok(match command {
            UserCommand::Q1Netquake(cmd) => {
                let mut out = cmd.clone();
                out.buttons = bit(cmd.buttons, 1.0, value != 0.0);
                UserCommand::Q1Netquake(out)
            }
            UserCommand::Q1Quakeworld(cmd) => {
                let mut out = cmd.clone();
                out.buttons = bit(cmd.buttons, 1.0, value != 0.0);
                UserCommand::Q1Quakeworld(out)
            }
            UserCommand::Q2Classic(cmd) => {
                let mut out = cmd.clone();
                out.buttons = bit(cmd.buttons, 1.0, value != 0.0);
                UserCommand::Q2Classic(out)
            }
            UserCommand::Q2Rerelease(cmd) => {
                let mut out = cmd.clone();
                out.buttons = bit(cmd.buttons, 1.0, value != 0.0);
                UserCommand::Q2Rerelease(out)
            }
            UserCommand::Q3(cmd) => {
                let mut out = cmd.clone();
                out.buttons = bit(cmd.buttons, 1.0, value != 0.0);
                UserCommand::Q3(out)
            }
        }),
        ModClientScalarInput::Jump => match command {
            UserCommand::Q1Netquake(cmd) => {
                let mut out = cmd.clone();
                out.buttons = bit(cmd.buttons, 2.0, value != 0.0);
                Ok(UserCommand::Q1Netquake(out))
            }
            UserCommand::Q1Quakeworld(cmd) => {
                let mut out = cmd.clone();
                out.buttons = bit(cmd.buttons, 2.0, value != 0.0);
                Ok(UserCommand::Q1Quakeworld(out))
            }
            UserCommand::Q2Rerelease(cmd) => {
                let mut out = cmd.clone();
                out.buttons = bit(cmd.buttons, 8.0, value != 0.0);
                Ok(UserCommand::Q2Rerelease(out))
            }
            UserCommand::Q2Classic(cmd) => {
                let mut out = cmd.clone();
                out.up_move = if value == 0.0 {
                    cmd.up_move.min(0.0)
                } else {
                    cmd.up_move.max(10.0).max(mod_client_move_scale(command))
                };
                Ok(UserCommand::Q2Classic(out))
            }
            UserCommand::Q3(cmd) => {
                let mut out = cmd.clone();
                out.up_move = if value == 0.0 {
                    cmd.up_move.min(0.0)
                } else {
                    cmd.up_move.max(10.0).max(mod_client_move_scale(command))
                };
                Ok(UserCommand::Q3(out))
            }
        },
        ModClientScalarInput::Impulse => {
            if value.fract() != 0.0 || value < 0.0 || value > 255.0 {
                return Err("Source impulse output must fit one byte".to_string());
            }
            Ok(match command {
                UserCommand::Q3(_) | UserCommand::Q2Rerelease(_) => command.clone(),
                UserCommand::Q1Netquake(cmd) => {
                    let mut out = cmd.clone();
                    out.impulse = value;
                    UserCommand::Q1Netquake(out)
                }
                UserCommand::Q1Quakeworld(cmd) => {
                    let mut out = cmd.clone();
                    out.impulse = value;
                    UserCommand::Q1Quakeworld(out)
                }
                UserCommand::Q2Classic(cmd) => {
                    let mut out = cmd.clone();
                    out.impulse = value;
                    UserCommand::Q2Classic(out)
                }
            })
        }
        ModClientScalarInput::ForwardMove => Ok(match command {
            UserCommand::Q1Netquake(cmd) => {
                let mut out = cmd.clone();
                out.forward_move = move_scalar(value, command)?;
                UserCommand::Q1Netquake(out)
            }
            UserCommand::Q1Quakeworld(cmd) => {
                let mut out = cmd.clone();
                out.forward_move = move_scalar(value, command)?;
                UserCommand::Q1Quakeworld(out)
            }
            UserCommand::Q2Classic(cmd) => {
                let mut out = cmd.clone();
                out.forward_move = move_scalar(value, command)?;
                UserCommand::Q2Classic(out)
            }
            UserCommand::Q2Rerelease(cmd) => {
                let mut out = cmd.clone();
                out.forward_move = move_scalar(value, command)?;
                UserCommand::Q2Rerelease(out)
            }
            UserCommand::Q3(cmd) => {
                let mut out = cmd.clone();
                out.forward_move = move_scalar(value, command)?;
                UserCommand::Q3(out)
            }
        }),
        ModClientScalarInput::SideMove => Ok(match command {
            UserCommand::Q1Netquake(cmd) => {
                let mut out = cmd.clone();
                out.side_move = move_scalar(value, command)?;
                UserCommand::Q1Netquake(out)
            }
            UserCommand::Q1Quakeworld(cmd) => {
                let mut out = cmd.clone();
                out.side_move = move_scalar(value, command)?;
                UserCommand::Q1Quakeworld(out)
            }
            UserCommand::Q2Classic(cmd) => {
                let mut out = cmd.clone();
                out.side_move = move_scalar(value, command)?;
                UserCommand::Q2Classic(out)
            }
            UserCommand::Q2Rerelease(cmd) => {
                let mut out = cmd.clone();
                out.side_move = move_scalar(value, command)?;
                UserCommand::Q2Rerelease(out)
            }
            UserCommand::Q3(cmd) => {
                let mut out = cmd.clone();
                out.right_move = move_scalar(value, command)?;
                UserCommand::Q3(out)
            }
        }),
        ModClientScalarInput::UpMove => match command {
            UserCommand::Q2Rerelease(cmd) => {
                let mut out = cmd.clone();
                out.buttons = ((cmd.buttons as i32 & !(8 | 16))
                    | if value > 0.0 {
                        8
                    } else if value < 0.0 {
                        16
                    } else {
                        0
                    }) as f64;
                Ok(UserCommand::Q2Rerelease(out))
            }
            UserCommand::Q3(cmd) => {
                let mut out = cmd.clone();
                out.up_move = move_scalar(value, command)?;
                Ok(UserCommand::Q3(out))
            }
            UserCommand::Q1Netquake(cmd) => {
                let mut out = cmd.clone();
                out.up_move = move_scalar(value, command)?;
                Ok(UserCommand::Q1Netquake(out))
            }
            UserCommand::Q1Quakeworld(cmd) => {
                let mut out = cmd.clone();
                out.up_move = move_scalar(value, command)?;
                Ok(UserCommand::Q1Quakeworld(out))
            }
            UserCommand::Q2Classic(cmd) => {
                let mut out = cmd.clone();
                out.up_move = move_scalar(value, command)?;
                Ok(UserCommand::Q2Classic(out))
            }
        },
    }
}

fn move_scalar(value: f64, command: &UserCommand) -> Result<f64, String> {
    let scaled = value * mod_client_move_scale(command);
    if matches!(command, UserCommand::Q2Rerelease(_)) {
        if !(scaled as f32).is_finite() {
            return Err("Source movement output exceeds destination command ABI".to_string());
        }
        return Ok(scaled);
    }
    let (minimum, maximum) = match command {
        UserCommand::Q3(_) => (-127.0, 127.0),
        _ => (-32768.0, 32767.0),
    };
    if scaled < minimum || scaled > maximum {
        return Err("Source movement output exceeds destination command ABI".to_string());
    }
    Ok(scaled.trunc())
}

pub fn mod_client_output_changes(output: ModClientInputOutput) -> Vec<ModClientInputOutput> {
    match output {
        ModClientInputOutput::Consume { inputs } => inputs
            .into_iter()
            .map(|input| ModClientInputOutput::SetScalar { input, value: 0.0 })
            .collect(),
        other => vec![other],
    }
}
