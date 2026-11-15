// SPDX-License-Identifier: GPL-2.0-or-later
//! Mod client application values.
//! Port of `src/world/session/mod-clients.ts` (application shape) +
//! `src/world/session/mod-client-input-values.ts`.

use quake_contracts::gameplay::ArsenalIntent;
use quake_contracts::identity::{ActorId, ClientId};
use quake_contracts::math::Vec3;
use quake_contracts::mod_callbacks::{ModCallbackInput, ModRuntimeValue};
use quake_contracts::protocol::UserCommand;
use quake_contracts::session::ModClientCommand;
use quake_contracts::time::FrameContext;

use crate::mod_client_command::mod_client_move_scale;

#[path = "inputvals_goldens.rs"]
mod inputvals_goldens;

#[derive(Clone, Debug)]
pub struct ModClientIdentity {
    pub client: ClientId,
    pub actor: ActorId,
}

pub use quake_contracts::mod_callbacks::ModClientScope;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModClientAngleSpace {
    Absolute,
    SourceRelative,
}

#[derive(Clone, Debug)]
pub struct ModClientApplication {
    pub identity: ModClientIdentity,
    pub invocation: u64,
    pub parent_invocation: Option<u64>,
    pub scope: ModClientScope,
    pub command: UserCommand,
    pub angle_space: ModClientAngleSpace,
    pub absolute_aim: Vec3,
    pub frame: FrameContext,
    pub accepted: Option<ModClientCommand>,
    pub arsenal: Option<ArsenalIntent>,
    pub controls_impulse: Option<f64>,
}

/// The effective source command may be retained or subdivided without a new packet.
pub fn mod_client_input_values(
    application: &ModClientApplication,
) -> Vec<(ModCallbackInput, ModRuntimeValue)> {
    let command = &application.command;
    let jump = match command {
        UserCommand::Q1Netquake(cmd) => (cmd.buttons as i32 & 2) != 0,
        UserCommand::Q1Quakeworld(cmd) => (cmd.buttons as i32 & 2) != 0,
        UserCommand::Q2Rerelease(cmd) => (cmd.buttons as i32 & 8) != 0,
        _ => {
            let up_move = match command {
                UserCommand::Q2Classic(cmd) => cmd.up_move,
                UserCommand::Q3(cmd) => cmd.up_move,
                _ => 0.0,
            };
            up_move >= 10.0
        }
    };
    let impulse = application
        .controls_impulse
        .or_else(|| {
            application
                .arsenal
                .as_ref()
                .and_then(|arsenal| arsenal.impulse)
        })
        .unwrap_or_else(|| match command {
            UserCommand::Q3(_) | UserCommand::Q2Rerelease(_) => application
                .accepted
                .as_ref()
                .and_then(|accepted| accepted.input.arsenal.as_ref())
                .and_then(|arsenal| arsenal.impulse)
                .unwrap_or(0.0),
            UserCommand::Q1Netquake(cmd) => cmd.impulse,
            UserCommand::Q1Quakeworld(cmd) => cmd.impulse,
            UserCommand::Q2Classic(cmd) => cmd.impulse,
        });
    let time = application.frame.time.to_seconds();
    let elapsed = application.frame.elapsed.to_seconds();
    let side_move = match command {
        UserCommand::Q3(cmd) => cmd.right_move,
        UserCommand::Q1Netquake(cmd) => cmd.side_move,
        UserCommand::Q1Quakeworld(cmd) => cmd.side_move,
        UserCommand::Q2Classic(cmd) => cmd.side_move,
        UserCommand::Q2Rerelease(cmd) => cmd.side_move,
    };
    let (forward_move, up_move) = match command {
        UserCommand::Q1Netquake(cmd) => (cmd.forward_move, cmd.up_move),
        UserCommand::Q1Quakeworld(cmd) => (cmd.forward_move, cmd.up_move),
        UserCommand::Q2Classic(cmd) => (cmd.forward_move, cmd.up_move),
        UserCommand::Q2Rerelease(cmd) => (cmd.forward_move, 0.0),
        UserCommand::Q3(cmd) => (cmd.forward_move, cmd.up_move),
    };
    let up_move_value = match command {
        UserCommand::Q2Rerelease(cmd) => {
            if (cmd.buttons as i32 & 8) != 0 {
                1.0
            } else if (cmd.buttons as i32 & 16) != 0 {
                -1.0
            } else {
                0.0
            }
        }
        _ => up_move / mod_client_move_scale(command),
    };
    let buttons = match command {
        UserCommand::Q1Netquake(cmd) => cmd.buttons,
        UserCommand::Q1Quakeworld(cmd) => cmd.buttons,
        UserCommand::Q2Classic(cmd) => cmd.buttons,
        UserCommand::Q2Rerelease(cmd) => cmd.buttons,
        UserCommand::Q3(cmd) => cmd.buttons,
    };
    let scale = mod_client_move_scale(command);
    vec![
        (
            ModCallbackInput::SelfActor,
            ModRuntimeValue::Actor(Some(application.identity.actor.clone())),
        ),
        (ModCallbackInput::Time, ModRuntimeValue::Float(time)),
        (ModCallbackInput::Elapsed, ModRuntimeValue::Float(elapsed)),
        (
            ModCallbackInput::ViewAngles,
            ModRuntimeValue::Vector(application.absolute_aim),
        ),
        (
            ModCallbackInput::Attack,
            ModRuntimeValue::Float((buttons as i32 & 1) as f64),
        ),
        (
            ModCallbackInput::Jump,
            ModRuntimeValue::Float(if jump { 1.0 } else { 0.0 }),
        ),
        (ModCallbackInput::Impulse, ModRuntimeValue::Float(impulse)),
        (
            ModCallbackInput::ForwardMove,
            ModRuntimeValue::Float(forward_move / scale),
        ),
        (
            ModCallbackInput::SideMove,
            ModRuntimeValue::Float(side_move / scale),
        ),
        (
            ModCallbackInput::UpMove,
            ModRuntimeValue::Float(up_move_value),
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::gameplay::ArsenalIntent;
    use quake_contracts::identity::create_identity_owner;
    use quake_contracts::math::vec3;
    use quake_contracts::protocol::{
        Q1UserCommand, Q2RereleaseUserCommand, Q2UserCommand, Q3UserCommand, QwUserCommand,
    };
    use quake_contracts::session::{ActorCommand, CommandSource, ModClientCommand};
    use quake_contracts::time::{FrameContext, FramePhase, SourceTime};

    fn application(command: UserCommand) -> ModClientApplication {
        let owner = create_identity_owner("inputvals-oracle");
        ModClientApplication {
            identity: ModClientIdentity {
                client: owner.client(3, 0),
                actor: owner.actor(5, 2),
            },
            invocation: 1,
            parent_invocation: None,
            scope: ModClientScope::ClientCommand,
            command,
            angle_space: ModClientAngleSpace::Absolute,
            absolute_aim: vec3(45.0, 90.5, 180.0),
            frame: FrameContext {
                frame: 1,
                time: SourceTime::Seconds(1.0),
                elapsed: SourceTime::Seconds(0.5),
                phase: FramePhase::FrameEntry,
            },
            accepted: None,
            arsenal: None,
            controls_impulse: None,
        }
    }

    fn render(values: &[(ModCallbackInput, ModRuntimeValue)]) -> String {
        values
            .iter()
            .map(|(input, value)| {
                let key = match input {
                    ModCallbackInput::SelfActor => "self",
                    ModCallbackInput::Time => "time",
                    ModCallbackInput::Elapsed => "elapsed",
                    ModCallbackInput::ViewAngles => "view-angles",
                    ModCallbackInput::Attack => "attack",
                    ModCallbackInput::Jump => "jump",
                    ModCallbackInput::Impulse => "impulse",
                    ModCallbackInput::ForwardMove => "forward-move",
                    ModCallbackInput::SideMove => "side-move",
                    ModCallbackInput::UpMove => "up-move",
                    _ => "other",
                };
                let rendered = match value {
                    ModRuntimeValue::Actor(actor) => match actor {
                        Some(id) => format!("actor:{}:{}", id.slot(), id.generation()),
                        None => "actor:null".to_string(),
                    },
                    ModRuntimeValue::Float(v) => format!("{v}"),
                    ModRuntimeValue::Vector(v) => format!("{{x:{},y:{},z:{}}}", v.x, v.y, v.z),
                    ModRuntimeValue::String(v) => v.clone(),
                };
                format!("{key}={rendered}")
            })
            .collect::<Vec<_>>()
            .join(";")
    }

    fn run_case(case: &inputvals_goldens::InputValsCase) -> Vec<(String, String)> {
        let mut app = match case.name {
            "q1-basics" => {
                let mut app = application(UserCommand::Q1Netquake(Q1UserCommand {
                    acknowledged_server_time_seconds: 0.0,
                    view_angles: vec3(0.0, 0.0, 0.0),
                    forward_move: 160.0,
                    side_move: -80.0,
                    up_move: 32.0,
                    buttons: 3.0,
                    impulse: 9.0,
                }));
                app.frame.time = SourceTime::Seconds(12.5);
                app.frame.elapsed = SourceTime::Seconds(0.25);
                app
            }
            "q1-millis" => {
                let mut app = application(UserCommand::Q1Netquake(Q1UserCommand {
                    acknowledged_server_time_seconds: 0.0,
                    view_angles: vec3(0.0, 0.0, 0.0),
                    forward_move: 160.0,
                    side_move: -80.0,
                    up_move: 32.0,
                    buttons: 0.0,
                    impulse: 9.0,
                }));
                app.frame.time = SourceTime::Milliseconds(12500.0);
                app.frame.elapsed = SourceTime::Milliseconds(250.0);
                app
            }
            "qw-side" => application(UserCommand::Q1Quakeworld(QwUserCommand {
                milliseconds: 0.0,
                angles: vec3(0.0, 0.0, 0.0),
                forward_move: 320.0,
                side_move: 160.0,
                up_move: 0.0,
                buttons: 2.0,
                impulse: 4.0,
            })),
            "q3-side-accepted" => {
                let mut app = application(UserCommand::Q3(Q3UserCommand {
                    server_time_milliseconds: 0.0,
                    angle_words: [0, 0, 0],
                    buttons: 1.0,
                    weapon: 0.0,
                    forward_move: 127.0,
                    right_move: 63.5,
                    up_move: 64.0,
                }));
                app.accepted = Some(ModClientCommand {
                    input: ActorCommand {
                        actor: app.identity.actor.clone(),
                        source: CommandSource::RemoteClient {
                            client: app.identity.client.clone(),
                        },
                        sequence: 0.0,
                        angle_space: None,                        command: app.command.clone(),
                        arsenal: Some(ArsenalIntent {
                            provider: "test:mod".to_string(),
                            weapon: None,
                            use_holdable: false,
                            impulse: Some(42.0),
                        }),
                    },
                    time: SourceTime::Seconds(1.0),
                });
                app
            }
            "q2rr-upmove" => application(UserCommand::Q2Rerelease(Q2RereleaseUserCommand {
                milliseconds: 0.0,
                angles: vec3(0.0, 0.0, 0.0),
                forward_move: 100.0,
                side_move: 50.0,
                buttons: 24.0,
                server_frame: 7.0,
            })),
            "q2rr-jump" => application(UserCommand::Q2Rerelease(Q2RereleaseUserCommand {
                milliseconds: 0.0,
                angles: vec3(0.0, 0.0, 0.0),
                forward_move: 100.0,
                side_move: 50.0,
                buttons: 8.0,
                server_frame: 7.0,
            })),
            "controls-precedence" => {
                let mut app = application(UserCommand::Q1Netquake(Q1UserCommand {
                    acknowledged_server_time_seconds: 0.0,
                    view_angles: vec3(0.0, 0.0, 0.0),
                    forward_move: 0.0,
                    side_move: 0.0,
                    up_move: 0.0,
                    buttons: 0.0,
                    impulse: 9.0,
                }));
                app.controls_impulse = Some(77.0);
                app.arsenal = Some(ArsenalIntent {
                    provider: "test:mod".to_string(),
                    weapon: None,
                    use_holdable: false,
                    impulse: Some(66.0),
                });
                app
            }
            "arsenal-precedence" => {
                let mut app = application(UserCommand::Q1Netquake(Q1UserCommand {
                    acknowledged_server_time_seconds: 0.0,
                    view_angles: vec3(0.0, 0.0, 0.0),
                    forward_move: 0.0,
                    side_move: 0.0,
                    up_move: 0.0,
                    buttons: 0.0,
                    impulse: 9.0,
                }));
                app.arsenal = Some(ArsenalIntent {
                    provider: "test:mod".to_string(),
                    weapon: None,
                    use_holdable: false,
                    impulse: Some(66.0),
                });
                app
            }
            "accepted-default-zero" => application(UserCommand::Q3(Q3UserCommand {
                server_time_milliseconds: 0.0,
                angle_words: [0, 0, 0],
                buttons: 0.0,
                weapon: 0.0,
                forward_move: 0.0,
                right_move: 0.0,
                up_move: 0.0,
            })),
            "q2-jump-upmove" => application(UserCommand::Q2Classic(Q2UserCommand {
                milliseconds: 0.0,
                angle_shorts: [0, 0, 0],
                forward_move: 0.0,
                side_move: 0.0,
                up_move: 15.0,
                buttons: 0.0,
                impulse: 9.0,
                light_level: 0.0,
            })),
            _ => return Vec::new(),
        };
        let _ = &mut app;
        vec![("values".to_string(), render(&mod_client_input_values(&app)))]
    }

    #[test]
    fn inputvals_goldens() {
        for &case in inputvals_goldens::INPUTVALS_CASES {
            let mut expected: Vec<(String, String)> = case
                .obs
                .iter()
                .map(|obs| (obs.key.to_string(), obs.value.to_string()))
                .collect();
            expected.sort();
            assert_eq!(run_case(case), expected, "inputvals case {}", case.name);
        }
    }
}
