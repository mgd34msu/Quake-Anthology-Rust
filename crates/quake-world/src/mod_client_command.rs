// SPDX-License-Identifier: GPL-2.0-or-later
//! Mod client command transforms.
//! Port of `src/world/session/mod-client-command.ts`.

use quake_contracts::math::Vec3;
use quake_contracts::mod_callbacks::{ModClientInputOutput, ModClientScalarInput};
use quake_contracts::protocol::{AngleWords, UserCommand};

#[path = "modcmd_goldens.rs"]
mod modcmd_goldens;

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

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::math::vec3;
    use quake_contracts::mod_callbacks::ModClientScalarInput;
    use quake_contracts::protocol::{
        Q1UserCommand, Q2RereleaseUserCommand, Q2UserCommand, Q3UserCommand, QwUserCommand,
    };

    fn vec3_bits(v: Vec3) -> String {
        format!("{{\"x\":{}, \"y\":{}, \"z\":{}}}", v.x, v.y, v.z)
    }

    fn cmd_bits(command: &UserCommand) -> String {
        let mut parts: Vec<String> = Vec::new();
        parts.push(format!("\"kind\":{}", command.kind()));
        match command {
            UserCommand::Q1Netquake(cmd) => {
                parts.push(format!("\"buttons\":{}", cmd.buttons));
                parts.push(format!("\"impulse\":{}", cmd.impulse));
                parts.push(format!("\"forwardMove\":{}", cmd.forward_move));
                parts.push(format!("\"sideMove\":{}", cmd.side_move));
                parts.push(format!("\"upMove\":{}", cmd.up_move));
                parts.push(format!(
                    "\"acknowledgedServerTimeSeconds\":{}",
                    cmd.acknowledged_server_time_seconds
                ));
                parts.push(format!("\"viewAngles\":{}", vec3_bits(cmd.view_angles)));
            }
            UserCommand::Q1Quakeworld(cmd) => {
                parts.push(format!("\"buttons\":{}", cmd.buttons));
                parts.push(format!("\"impulse\":{}", cmd.impulse));
                parts.push(format!("\"forwardMove\":{}", cmd.forward_move));
                parts.push(format!("\"sideMove\":{}", cmd.side_move));
                parts.push(format!("\"upMove\":{}", cmd.up_move));
                parts.push(format!("\"milliseconds\":{}", cmd.milliseconds));
                parts.push(format!("\"angles\":{}", vec3_bits(cmd.angles)));
            }
            UserCommand::Q2Classic(cmd) => {
                parts.push(format!("\"buttons\":{}", cmd.buttons));
                parts.push(format!("\"impulse\":{}", cmd.impulse));
                parts.push(format!("\"forwardMove\":{}", cmd.forward_move));
                parts.push(format!("\"sideMove\":{}", cmd.side_move));
                parts.push(format!("\"upMove\":{}", cmd.up_move));
                parts.push(format!("\"lightLevel\":{}", cmd.light_level));
                parts.push(format!("\"milliseconds\":{}", cmd.milliseconds));
                parts.push(format!(
                    "\"angleShorts\":[{}, {}, {}]",
                    cmd.angle_shorts[0], cmd.angle_shorts[1], cmd.angle_shorts[2]
                ));
            }
            UserCommand::Q2Rerelease(cmd) => {
                parts.push(format!("\"buttons\":{}", cmd.buttons));
                parts.push(format!("\"forwardMove\":{}", cmd.forward_move));
                parts.push(format!("\"sideMove\":{}", cmd.side_move));
                parts.push(format!("\"serverFrame\":{}", cmd.server_frame));
                parts.push(format!("\"milliseconds\":{}", cmd.milliseconds));
                parts.push(format!("\"angles\":{}", vec3_bits(cmd.angles)));
            }
            UserCommand::Q3(cmd) => {
                parts.push(format!("\"buttons\":{}", cmd.buttons));
                parts.push(format!("\"forwardMove\":{}", cmd.forward_move));
                parts.push(format!("\"upMove\":{}", cmd.up_move));
                parts.push(format!("\"rightMove\":{}", cmd.right_move));
                parts.push(format!("\"weapon\":{}", cmd.weapon));
                parts.push(format!(
                    "\"serverTimeMilliseconds\":{}",
                    cmd.server_time_milliseconds
                ));
                parts.push(format!(
                    "\"angleWords\":[{}, {}, {}]",
                    cmd.angle_words[0], cmd.angle_words[1], cmd.angle_words[2]
                ));
            }
        }
        format!("{{{}}}", parts.join(", "))
    }

    fn wrapped(result: Result<UserCommand, String>) -> String {
        match result {
            Ok(command) => format!("{{\"value\":{}}}", cmd_bits(&command)),
            Err(error) => format!("{{\"error\":{}}}", error),
        }
    }

    fn q1() -> UserCommand {
        UserCommand::Q1Netquake(Q1UserCommand {
            acknowledged_server_time_seconds: 0.0,
            view_angles: vec3(0.0, 0.0, 0.0),
            forward_move: 0.0,
            side_move: 0.0,
            up_move: 0.0,
            buttons: 0.0,
            impulse: 9.0,
        })
    }

    fn qw() -> UserCommand {
        UserCommand::Q1Quakeworld(QwUserCommand {
            milliseconds: 0.0,
            angles: vec3(10.0, 20.0, 30.0),
            forward_move: 0.0,
            side_move: 0.0,
            up_move: 0.0,
            buttons: 0.0,
            impulse: 9.0,
        })
    }

    fn q2() -> UserCommand {
        UserCommand::Q2Classic(Q2UserCommand {
            milliseconds: 0.0,
            angle_shorts: [100, 200, 300],
            forward_move: 0.0,
            side_move: 0.0,
            up_move: 5.0,
            buttons: 0.0,
            impulse: 9.0,
            light_level: 0.0,
        })
    }

    fn q2rr() -> UserCommand {
        UserCommand::Q2Rerelease(Q2RereleaseUserCommand {
            milliseconds: 0.0,
            angles: vec3(10.0, 20.0, 30.0),
            forward_move: 0.0,
            side_move: 0.0,
            buttons: 0.0,
            server_frame: 7.0,
        })
    }

    fn q3() -> UserCommand {
        UserCommand::Q3(Q3UserCommand {
            server_time_milliseconds: 0.0,
            angle_words: [100, 200, 300],
            buttons: 0.0,
            weapon: 0.0,
            forward_move: 0.0,
            right_move: 0.0,
            up_move: 5.0,
        })
    }

    fn with_buttons(command: &UserCommand, buttons: f64) -> UserCommand {
        let mut out = command.clone();
        match &mut out {
            UserCommand::Q1Netquake(cmd) => cmd.buttons = buttons,
            UserCommand::Q1Quakeworld(cmd) => cmd.buttons = buttons,
            UserCommand::Q2Classic(cmd) => cmd.buttons = buttons,
            UserCommand::Q2Rerelease(cmd) => cmd.buttons = buttons,
            UserCommand::Q3(cmd) => cmd.buttons = buttons,
        }
        out
    }

    fn with_up_move(command: &UserCommand, up_move: f64) -> UserCommand {
        let mut out = command.clone();
        match &mut out {
            UserCommand::Q1Netquake(cmd) => cmd.up_move = up_move,
            UserCommand::Q1Quakeworld(cmd) => cmd.up_move = up_move,
            UserCommand::Q2Classic(cmd) => cmd.up_move = up_move,
            UserCommand::Q3(cmd) => cmd.up_move = up_move,
            UserCommand::Q2Rerelease(_) => {}
        }
        out
    }

    fn run_case(case: &modcmd_goldens::ModCmdCase) -> Vec<(String, String)> {
        let mut obs: Vec<(String, String)> = Vec::new();
        match case.name {
            "move-scale" => {
                obs.push(("q1".to_string(), mod_client_move_scale(&q1()).to_string()));
                obs.push(("qw".to_string(), mod_client_move_scale(&qw()).to_string()));
                obs.push(("q2".to_string(), mod_client_move_scale(&q2()).to_string()));
                obs.push((
                    "q2rr".to_string(),
                    mod_client_move_scale(&q2rr()).to_string(),
                ));
                obs.push(("q3".to_string(), mod_client_move_scale(&q3()).to_string()));
            }
            "command-impulse" => {
                obs.push((
                    "q1".to_string(),
                    mod_client_command_impulse(&q1()).to_string(),
                ));
                obs.push((
                    "qw".to_string(),
                    mod_client_command_impulse(&qw()).to_string(),
                ));
                obs.push((
                    "q2".to_string(),
                    mod_client_command_impulse(&q2()).to_string(),
                ));
                obs.push((
                    "q2rr".to_string(),
                    mod_client_command_impulse(&q2rr()).to_string(),
                ));
                obs.push((
                    "q3".to_string(),
                    mod_client_command_impulse(&q3()).to_string(),
                ));
            }
            "command-aim" => {
                obs.push((
                    "q1".to_string(),
                    cmd_bits(&mod_client_command_aim(
                        &q1(),
                        vec3(45.0, 90.5, 180.0),
                        vec3(0.0, 0.0, 0.0),
                    )),
                ));
                obs.push((
                    "qw".to_string(),
                    cmd_bits(&mod_client_command_aim(
                        &qw(),
                        vec3(15.0, 25.5, 30.0),
                        vec3(5.0, 5.0, 1.0),
                    )),
                ));
                obs.push((
                    "q2".to_string(),
                    cmd_bits(&mod_client_command_aim(
                        &q2(),
                        vec3(10.0, 20.0, 30.5),
                        vec3(0.0, 0.0, 0.5),
                    )),
                ));
                obs.push((
                    "q2rr".to_string(),
                    cmd_bits(&mod_client_command_aim(
                        &q2rr(),
                        vec3(12.5, 22.0, 30.0),
                        vec3(2.5, 2.0, 0.0),
                    )),
                ));
                obs.push((
                    "q3".to_string(),
                    cmd_bits(&mod_client_command_aim(
                        &q3(),
                        vec3(10.0, 20.0, 30.5),
                        vec3(1.0, 2.0, 3.0),
                    )),
                ));
            }
            "scalar-attack" => {
                obs.push((
                    "q1on".to_string(),
                    cmd_bits(
                        &mod_client_command_scalar(&q1(), ModClientScalarInput::Attack, 1.0)
                            .expect("scalar"),
                    ),
                ));
                obs.push((
                    "q1off".to_string(),
                    cmd_bits(
                        &mod_client_command_scalar(
                            &with_buttons(&q1(), 3.0),
                            ModClientScalarInput::Attack,
                            0.0,
                        )
                        .expect("scalar"),
                    ),
                ));
                obs.push((
                    "q3on".to_string(),
                    cmd_bits(
                        &mod_client_command_scalar(&q3(), ModClientScalarInput::Attack, 2.0)
                            .expect("scalar"),
                    ),
                ));
            }
            "scalar-jump" => {
                obs.push((
                    "q1on".to_string(),
                    cmd_bits(
                        &mod_client_command_scalar(&q1(), ModClientScalarInput::Jump, 1.0)
                            .expect("scalar"),
                    ),
                ));
                obs.push((
                    "q1off".to_string(),
                    cmd_bits(
                        &mod_client_command_scalar(
                            &with_buttons(&q1(), 2.0),
                            ModClientScalarInput::Jump,
                            0.0,
                        )
                        .expect("scalar"),
                    ),
                ));
                obs.push((
                    "q2rron".to_string(),
                    cmd_bits(
                        &mod_client_command_scalar(&q2rr(), ModClientScalarInput::Jump, 1.0)
                            .expect("scalar"),
                    ),
                ));
                obs.push((
                    "q2on".to_string(),
                    cmd_bits(
                        &mod_client_command_scalar(
                            &with_up_move(&q2(), 5.0),
                            ModClientScalarInput::Jump,
                            1.0,
                        )
                        .expect("scalar"),
                    ),
                ));
                obs.push((
                    "q2zero".to_string(),
                    cmd_bits(
                        &mod_client_command_scalar(
                            &with_up_move(&q2(), 5.0),
                            ModClientScalarInput::Jump,
                            0.0,
                        )
                        .expect("scalar"),
                    ),
                ));
                obs.push((
                    "q2neg".to_string(),
                    cmd_bits(
                        &mod_client_command_scalar(
                            &with_up_move(&q2(), -3.0),
                            ModClientScalarInput::Jump,
                            0.0,
                        )
                        .expect("scalar"),
                    ),
                ));
                obs.push((
                    "q3on".to_string(),
                    cmd_bits(
                        &mod_client_command_scalar(&q3(), ModClientScalarInput::Jump, 1.0)
                            .expect("scalar"),
                    ),
                ));
            }
            "scalar-impulse" => {
                obs.push((
                    "q1set".to_string(),
                    wrapped(mod_client_command_scalar(
                        &q1(),
                        ModClientScalarInput::Impulse,
                        200.0,
                    )),
                ));
                obs.push((
                    "q3noop".to_string(),
                    wrapped(mod_client_command_scalar(
                        &q3(),
                        ModClientScalarInput::Impulse,
                        200.0,
                    )),
                ));
                obs.push((
                    "q2rrnoop".to_string(),
                    wrapped(mod_client_command_scalar(
                        &q2rr(),
                        ModClientScalarInput::Impulse,
                        200.0,
                    )),
                ));
                obs.push((
                    "tooBig".to_string(),
                    wrapped(mod_client_command_scalar(
                        &q1(),
                        ModClientScalarInput::Impulse,
                        256.0,
                    )),
                ));
                obs.push((
                    "negative".to_string(),
                    wrapped(mod_client_command_scalar(
                        &q1(),
                        ModClientScalarInput::Impulse,
                        -1.0,
                    )),
                ));
                obs.push((
                    "fraction".to_string(),
                    wrapped(mod_client_command_scalar(
                        &q1(),
                        ModClientScalarInput::Impulse,
                        1.5,
                    )),
                ));
            }
            "scalar-move" => {
                obs.push((
                    "q1fwd".to_string(),
                    wrapped(mod_client_command_scalar(
                        &q1(),
                        ModClientScalarInput::ForwardMove,
                        0.5,
                    )),
                ));
                obs.push((
                    "q1fwdTrunc".to_string(),
                    wrapped(mod_client_command_scalar(
                        &q1(),
                        ModClientScalarInput::ForwardMove,
                        0.333,
                    )),
                ));
                obs.push((
                    "q1fwdNeg".to_string(),
                    wrapped(mod_client_command_scalar(
                        &q1(),
                        ModClientScalarInput::ForwardMove,
                        -0.5,
                    )),
                ));
                obs.push((
                    "q3side".to_string(),
                    wrapped(mod_client_command_scalar(
                        &q3(),
                        ModClientScalarInput::SideMove,
                        0.5,
                    )),
                ));
                obs.push((
                    "q1fwdErr".to_string(),
                    wrapped(mod_client_command_scalar(
                        &q1(),
                        ModClientScalarInput::ForwardMove,
                        200.0,
                    )),
                ));
                obs.push((
                    "q3fwdErr".to_string(),
                    wrapped(mod_client_command_scalar(
                        &q3(),
                        ModClientScalarInput::ForwardMove,
                        2.0,
                    )),
                ));
                obs.push((
                    "q2rrfwd".to_string(),
                    wrapped(mod_client_command_scalar(
                        &q2rr(),
                        ModClientScalarInput::ForwardMove,
                        0.5,
                    )),
                ));
                obs.push((
                    "q2rrfwdFrac".to_string(),
                    wrapped(mod_client_command_scalar(
                        &q2rr(),
                        ModClientScalarInput::ForwardMove,
                        0.333,
                    )),
                ));
                obs.push((
                    "q2rrfwdErr".to_string(),
                    wrapped(mod_client_command_scalar(
                        &q2rr(),
                        ModClientScalarInput::ForwardMove,
                        1e40,
                    )),
                ));
                obs.push((
                    "nonFinite".to_string(),
                    wrapped(mod_client_command_scalar(
                        &q1(),
                        ModClientScalarInput::Attack,
                        f64::NAN,
                    )),
                ));
            }
            "scalar-upmove" => {
                obs.push((
                    "q2rrpos".to_string(),
                    cmd_bits(
                        &mod_client_command_scalar(
                            &with_buttons(&q2rr(), 255.0),
                            ModClientScalarInput::UpMove,
                            1.0,
                        )
                        .expect("scalar"),
                    ),
                ));
                obs.push((
                    "q2rrneg".to_string(),
                    cmd_bits(
                        &mod_client_command_scalar(
                            &with_buttons(&q2rr(), 255.0),
                            ModClientScalarInput::UpMove,
                            -1.0,
                        )
                        .expect("scalar"),
                    ),
                ));
                obs.push((
                    "q2rrzero".to_string(),
                    cmd_bits(
                        &mod_client_command_scalar(
                            &with_buttons(&q2rr(), 255.0),
                            ModClientScalarInput::UpMove,
                            0.0,
                        )
                        .expect("scalar"),
                    ),
                ));
                obs.push((
                    "q1up".to_string(),
                    cmd_bits(
                        &mod_client_command_scalar(&q1(), ModClientScalarInput::UpMove, 0.5)
                            .expect("scalar"),
                    ),
                ));
            }
            "output-changes" => {
                fn output_bits(outputs: &[ModClientInputOutput]) -> Vec<String> {
                    outputs
                        .iter()
                        .map(|o| match o {
                            ModClientInputOutput::SetScalar { input, value } => {
                                let name = match input {
                                    ModClientScalarInput::Attack => "attack",
                                    ModClientScalarInput::Jump => "jump",
                                    ModClientScalarInput::Impulse => "impulse",
                                    ModClientScalarInput::ForwardMove => "forward-move",
                                    ModClientScalarInput::SideMove => "side-move",
                                    ModClientScalarInput::UpMove => "up-move",
                                };
                                format!(
                                    "{{\"kind\":\"set\",\"input\":\"{name}\",\"value\":{value}}}"
                                )
                            }
                            _ => "other".to_string(),
                        })
                        .collect()
                }
                let set = mod_client_output_changes(ModClientInputOutput::SetScalar {
                    input: ModClientScalarInput::Attack,
                    value: 3.0,
                });
                obs.push((
                    "set".to_string(),
                    format!("[{}]", output_bits(&set).join(", ")),
                ));
                let consume = mod_client_output_changes(ModClientInputOutput::Consume {
                    inputs: vec![ModClientScalarInput::Attack, ModClientScalarInput::Jump],
                });
                obs.push((
                    "consume".to_string(),
                    format!("[{}]", output_bits(&consume).join(", ")),
                ));
            }
            _ => {}
        }
        obs.sort();
        obs
    }

    #[test]
    fn modcmd_goldens() {
        for &case in modcmd_goldens::MODCMD_CASES {
            let mut expected: Vec<(String, String)> = case
                .obs
                .iter()
                .map(|obs| (obs.key.to_string(), obs.value.to_string()))
                .collect();
            expected.sort();
            assert_eq!(run_case(case), expected, "modcmd case {}", case.name);
        }
    }
}
