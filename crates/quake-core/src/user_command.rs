// SPDX-License-Identifier: GPL-2.0-or-later
//! CL_AdjustAngles, CL_BaseMove and CL_FinishMove from Quake I/II/III
//! cl_input.c.
//! Port of `src/input/user-command.ts`.

use quake_contracts::common::CommandDialect;
use quake_contracts::math::Vec3;
use quake_contracts::protocol::UserCommand;
use quake_contracts::ui::InputAction;

use crate::mouse::MouseInput;
use crate::pitch_drift::{PitchDrift, PitchDriftState};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SourceAction {
    Input(InputAction),
    TurnLeft,
    TurnRight,
    LookUp,
    LookDown,
    Strafe,
    Mlook,
    Klook,
    Holster,
    Button(u32),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ButtonSample {
    pub action: SourceAction,
    pub fraction: f64,
    pub active: bool,
    pub pressed: bool,
}

#[derive(Clone, Debug)]
pub struct SeatInputSample {
    pub focus_game: bool,
    pub buttons: Vec<ButtonSample>,
    pub mouse: (f64, f64),
    pub gamepad_move: (f64, f64),
    pub gamepad_look_degrees: (f64, f64),
    pub impulse: f64,
    pub any_key_down: f64,
    pub frame_milliseconds: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum UserCommandFrame {
    Q1Netquake {
        acknowledged_server_time_seconds: f64,
    },
    Q1Quakeworld,
    Q2Classic {
        delta_angles: [f64; 3],
        light_level: f64,
        attack_allowed: bool,
    },
    Q2Rerelease {
        delta_angles: [f64; 3],
        server_frame: f64,
        attack_allowed: bool,
    },
    Q3 {
        server_time_milliseconds: f64,
        weapon: f64,
        sensitivity: f64,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UserCommandFrameFull {
    pub frame: UserCommandFrame,
    pub pitch_drift: Option<PitchDriftState>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewInputTuning {
    pub forward_speed: f64,
    pub back_speed: f64,
    pub side_speed: f64,
    pub up_speed: f64,
    pub yaw_speed: f64,
    pub pitch_speed: f64,
    pub angle_speed_multiplier: f64,
    pub move_speed_multiplier: f64,
    pub always_run: bool,
}

pub fn default_view_input_tuning(dialect: CommandDialect) -> ViewInputTuning {
    ViewInputTuning {
        forward_speed: 200.0,
        back_speed: 200.0,
        side_speed: if matches!(
            dialect,
            CommandDialect::Q1Netquake | CommandDialect::Q1Quakeworld
        ) {
            350.0
        } else {
            200.0
        },
        up_speed: 200.0,
        yaw_speed: 140.0,
        pitch_speed: 150.0,
        angle_speed_multiplier: 1.5,
        move_speed_multiplier: 2.0,
        always_run: !matches!(
            dialect,
            CommandDialect::Q1Netquake | CommandDialect::Q1Quakeworld
        ),
    }
}

fn word(angle: f64) -> i32 {
    ((angle * 65536.0 / 360.0) as i64 & 0xffff) as i32
}

fn words(angles: &[f64; 3]) -> [i32; 3] {
    [word(angles[0]), word(angles[1]), word(angles[2])]
}

fn q1_yaw(angle: f64) -> f64 {
    word(angle) as f64 * (360.0 / 65536.0)
}

fn clamp(value: f64, maximum: f64) -> f64 {
    value.max(-maximum).min(maximum)
}

#[allow(dead_code)]
const INPUT_ACTIONS: [(SourceAction, &str); 24] = [
    (SourceAction::Input(InputAction::Attack), "attack"),
    (SourceAction::Input(InputAction::Jump), "jump"),
    (SourceAction::Input(InputAction::Forward), "forward"),
    (SourceAction::Input(InputAction::Back), "back"),
    (SourceAction::Input(InputAction::MoveLeft), "move-left"),
    (SourceAction::Input(InputAction::MoveRight), "move-right"),
    (SourceAction::Input(InputAction::MoveUp), "move-up"),
    (SourceAction::Input(InputAction::MoveDown), "move-down"),
    (SourceAction::Input(InputAction::Use), "use"),
    (SourceAction::Input(InputAction::Crouch), "crouch"),
    (SourceAction::Input(InputAction::Walk), "walk"),
    (SourceAction::Input(InputAction::Scores), "scores"),
    (SourceAction::Input(InputAction::NextWeapon), "next-weapon"),
    (
        SourceAction::Input(InputAction::PreviousWeapon),
        "previous-weapon",
    ),
    (SourceAction::Input(InputAction::Menu), "menu"),
    (SourceAction::TurnLeft, "turn-left"),
    (SourceAction::TurnRight, "turn-right"),
    (SourceAction::LookUp, "look-up"),
    (SourceAction::LookDown, "look-down"),
    (SourceAction::Strafe, "strafe"),
    (SourceAction::Mlook, "mlook"),
    (SourceAction::Klook, "klook"),
    (SourceAction::Holster, "holster"),
    (SourceAction::Button(0), "button0"),
];

pub struct InputCommandBuilder {
    dialect: CommandDialect,
    mouse: MouseInput,
    tuning: ViewInputTuning,
    pitch_drift: PitchDrift,
    pitch_drift_settings: (f64, f64),
    angles: [f64; 3],
    previous_mouse_look: bool,
}

impl InputCommandBuilder {
    pub fn new(dialect: CommandDialect) -> Self {
        Self {
            dialect,
            mouse: MouseInput::new(),
            tuning: default_view_input_tuning(dialect),
            pitch_drift: PitchDrift::new(),
            pitch_drift_settings: (500.0, 0.15),
            angles: [0.0; 3],
            previous_mouse_look: false,
        }
    }

    pub fn set_tuning(&mut self, tuning: ViewInputTuning) {
        self.tuning = tuning;
    }

    pub fn bind_pitch_drift(&mut self, speed: f64, delay: f64) {
        self.pitch_drift_settings = (speed, delay);
    }

    pub fn view_angles(&self) -> [f64; 3] {
        self.angles
    }

    pub fn set_view_angles(&mut self, angles: [f64; 3]) -> Result<(), UserCommandError> {
        if angles.iter().any(|value| !value.is_finite()) {
            return Err(UserCommandError::NonFiniteAngles);
        }
        self.angles = angles;
        Ok(())
    }

    pub fn center_view(&mut self, delta_pitch: f64) {
        self.angles[0] = -delta_pitch;
    }

    pub fn clear(&mut self) {
        self.angles = [0.0; 3];
        self.mouse.clear();
        self.pitch_drift.clear();
        self.previous_mouse_look = false;
    }

    pub fn build(
        &mut self,
        sample: &SeatInputSample,
        frame: &UserCommandFrameFull,
        source_frame_milliseconds: Option<f64>,
    ) -> Result<UserCommand, UserCommandError> {
        if frame.dialect() != self.dialect {
            return Err(UserCommandError::DialectMismatch);
        }
        let source_frame_milliseconds =
            source_frame_milliseconds.unwrap_or(sample.frame_milliseconds);
        let kind = frame.frame;
        let q3 = matches!(kind, UserCommandFrame::Q3 { .. });
        let q1 = matches!(
            kind,
            UserCommandFrame::Q1Netquake { .. } | UserCommandFrame::Q1Quakeworld
        );
        let round = |value: f64| if q3 { (value as f32) as f64 } else { value };
        let state_of =
            |action: SourceAction| sample.buttons.iter().find(|button| button.action == action);
        let fraction = |action: SourceAction| {
            state_of(action)
                .map(|button| button.fraction)
                .unwrap_or(0.0)
        };
        let active = |action: SourceAction| {
            state_of(action)
                .map(|button| button.active)
                .unwrap_or(false)
        };
        let pressed = |action: SourceAction| {
            active(action)
                || state_of(action)
                    .map(|button| button.pressed)
                    .unwrap_or(false)
        };
        let walk = active(turn_action_walk());
        let strafe = active(SourceAction::Strafe);
        let klook = active(SourceAction::Klook);
        let angle_speed = round(
            (source_frame_milliseconds / 1000.0)
                * if walk {
                    self.tuning.angle_speed_multiplier
                } else {
                    1.0
                },
        );
        let previous_pitch = self.angles[0];
        let mut pitch = self.angles[0];
        let mut yaw = self.angles[1];
        let mut roll = self.angles[2];
        if !strafe {
            yaw = round(
                yaw - round(
                    round(angle_speed * self.tuning.yaw_speed) * fraction(SourceAction::TurnRight),
                ),
            );
            yaw = round(
                yaw + round(
                    round(angle_speed * self.tuning.yaw_speed) * fraction(SourceAction::TurnLeft),
                ),
            );
            if q1 {
                yaw = q1_yaw(yaw);
            }
        }
        if klook && !q3 {
            pitch = round(
                pitch - round(angle_speed * self.tuning.pitch_speed * fraction(forward_action())),
            );
            pitch = round(
                pitch + round(angle_speed * self.tuning.pitch_speed * fraction(back_action())),
            );
        }
        pitch = round(
            pitch
                - round(
                    round(angle_speed * self.tuning.pitch_speed) * fraction(SourceAction::LookUp),
                ),
        );
        pitch = round(
            pitch
                + round(
                    round(angle_speed * self.tuning.pitch_speed) * fraction(SourceAction::LookDown),
                ),
        );
        if q1 {
            pitch = pitch.clamp(-70.0, 80.0);
            roll = clamp(roll, 50.0);
        }
        let running = walk != self.tuning.always_run;
        let move_speed = if q3 {
            if running {
                127.0
            } else {
                64.0
            }
        } else {
            1.0
        };
        let add = |value: f64, amount: f64| {
            if q3 {
                (round(round(value) + round(amount))) as i32 as f64
            } else {
                value + amount
            }
        };
        let mut forward = 0.0;
        let mut side = 0.0;
        let mut up = 0.0;
        if strafe {
            side = add(
                side,
                round(
                    (if q3 {
                        move_speed
                    } else {
                        self.tuning.side_speed
                    }) * fraction(SourceAction::TurnRight),
                ),
            );
            side = add(
                side,
                -round(
                    (if q3 {
                        move_speed
                    } else {
                        self.tuning.side_speed
                    }) * fraction(SourceAction::TurnLeft),
                ),
            );
        }
        side = add(
            side,
            round(
                (if q3 {
                    move_speed
                } else {
                    self.tuning.side_speed
                }) * fraction(SourceAction::Input(InputAction::MoveRight)),
            ),
        );
        side = add(
            side,
            -round(
                (if q3 {
                    move_speed
                } else {
                    self.tuning.side_speed
                }) * fraction(SourceAction::Input(InputAction::MoveLeft)),
            ),
        );
        let jump = if q1 {
            fraction(SourceAction::Input(InputAction::MoveUp))
        } else {
            fraction(SourceAction::Input(InputAction::Jump))
                .max(fraction(SourceAction::Input(InputAction::MoveUp)))
        };
        let crouch = if q1 {
            fraction(SourceAction::Input(InputAction::MoveDown))
        } else {
            fraction(SourceAction::Input(InputAction::Crouch))
                .max(fraction(SourceAction::Input(InputAction::MoveDown)))
        };
        up = add(
            up,
            round((if q3 { move_speed } else { self.tuning.up_speed }) * jump),
        );
        up = add(
            up,
            -round((if q3 { move_speed } else { self.tuning.up_speed }) * crouch),
        );
        if !klook || q3 {
            forward = add(
                forward,
                round(
                    (if q3 {
                        move_speed
                    } else {
                        self.tuning.forward_speed
                    }) * fraction(forward_action()),
                ),
            );
            forward = add(
                forward,
                -round(
                    (if q3 {
                        move_speed
                    } else {
                        self.tuning.back_speed
                    }) * fraction(back_action()),
                ),
            );
        }
        if !q3 && running {
            forward *= self.tuning.move_speed_multiplier;
            side *= self.tuning.move_speed_multiplier;
            up *= self.tuning.move_speed_multiplier;
        }
        let sensitivity = match kind {
            UserCommandFrame::Q3 { sensitivity, .. } => sensitivity,
            _ => 1.0,
        };
        let mouse = self
            .mouse
            .sample(
                sample.mouse,
                sample.frame_milliseconds,
                strafe,
                active(SourceAction::Mlook),
                sensitivity,
                q3,
            )
            .map_err(|_| UserCommandError::Sample)?;
        forward = add(forward, mouse.forward);
        side = add(side, mouse.side);
        yaw = round(yaw + mouse.yaw - sample.gamepad_look_degrees.0);
        pitch = round(pitch + mouse.pitch + sample.gamepad_look_degrees.1);
        let pad_forward = if q3 {
            move_speed
        } else {
            self.tuning.forward_speed
                * if running {
                    self.tuning.move_speed_multiplier
                } else {
                    1.0
                }
        };
        let pad_side = if q3 {
            move_speed
        } else {
            self.tuning.side_speed
                * if running {
                    self.tuning.move_speed_multiplier
                } else {
                    1.0
                }
        };
        forward = add(forward, sample.gamepad_move.1 * pad_forward);
        side = add(side, sample.gamepad_move.0 * pad_side);
        if q1 {
            if let Some(drift) = frame.pitch_drift {
                let mouse_look = active(SourceAction::Mlook);
                let (speed, delay) = self.pitch_drift_settings;
                let manual = mouse_look
                    || self.mouse.tuning().free_look
                    || (klook && (active(forward_action()) || active(back_action())))
                    || fraction(SourceAction::LookUp) != 0.0
                    || fraction(SourceAction::LookDown) != 0.0
                    || sample.gamepad_look_degrees.1 != 0.0;
                let threshold = if matches!(kind, UserCommandFrame::Q1Quakeworld) {
                    200.0
                } else {
                    self.tuning.forward_speed
                };
                pitch = self.pitch_drift.sample(
                    pitch,
                    source_frame_milliseconds,
                    &drift,
                    manual,
                    !mouse_look
                        && (self.previous_mouse_look || pressed(SourceAction::Mlook))
                        && self.mouse.tuning().look_spring,
                    forward,
                    threshold,
                    speed,
                    delay,
                );
            }
        }
        self.previous_mouse_look = active(SourceAction::Mlook);
        let mut buttons = 0u32;
        let any = sample.any_key_down != 0.0;
        if q3 {
            for index in 0..15 {
                if pressed(SourceAction::Button(index)) {
                    buttons |= 1 << index;
                }
            }
            if pressed(SourceAction::Input(InputAction::Attack)) {
                buttons |= 1;
            }
            if pressed(SourceAction::Input(InputAction::Use)) {
                buttons |= 4;
            }
            if !running {
                buttons |= 16;
            }
            if !sample.focus_game {
                buttons |= 2;
            } else if any {
                buttons |= 2048;
            }
            pitch = pitch.max(previous_pitch - 90.0).min(previous_pitch + 90.0);
        } else {
            let attack_allowed = match kind {
                UserCommandFrame::Q1Netquake { .. } | UserCommandFrame::Q1Quakeworld => true,
                UserCommandFrame::Q2Classic { attack_allowed, .. } => attack_allowed,
                UserCommandFrame::Q2Rerelease { attack_allowed, .. } => attack_allowed,
                UserCommandFrame::Q3 { .. } => false,
            };
            if pressed(SourceAction::Input(InputAction::Attack)) && attack_allowed {
                buttons |= 1;
            }
            if (q1
                && (pressed(SourceAction::Input(InputAction::Jump))
                    || pressed(SourceAction::Input(InputAction::MoveUp))))
                || (!q1 && pressed(SourceAction::Input(InputAction::Use)))
            {
                buttons |= 2;
            }
            if !q1 && any && sample.focus_game {
                buttons |= 128;
            }
            if matches!(kind, UserCommandFrame::Q2Rerelease { .. }) {
                if pressed(SourceAction::Holster) {
                    buttons |= 4;
                }
                if pressed(SourceAction::Input(InputAction::Jump))
                    || pressed(SourceAction::Input(InputAction::MoveUp))
                {
                    buttons |= 8;
                }
                if pressed(SourceAction::Input(InputAction::Crouch))
                    || pressed(SourceAction::Input(InputAction::MoveDown))
                {
                    buttons |= 16;
                }
            }
        }
        if q1 {
            pitch = pitch.clamp(-70.0, 80.0);
        }
        if matches!(
            kind,
            UserCommandFrame::Q2Classic { .. } | UserCommandFrame::Q2Rerelease { .. }
        ) {
            let delta_angles = match kind {
                UserCommandFrame::Q2Classic { delta_angles, .. } => delta_angles,
                UserCommandFrame::Q2Rerelease { delta_angles, .. } => delta_angles,
                _ => [0.0; 3],
            };
            let mut delta = delta_angles[0];
            if delta > 180.0 {
                delta -= 360.0;
            }
            if pitch + delta < -360.0 {
                pitch += 360.0;
            }
            if pitch + delta > 360.0 {
                pitch -= 360.0;
            }
            pitch = pitch.max(-89.0 - delta).min(89.0 - delta);
            forward = clamp(forward, 400.0);
            side = clamp(side, 400.0);
        }
        self.angles = [pitch, yaw, roll];
        let milliseconds = (if source_frame_milliseconds > 250.0 {
            100.0
        } else {
            source_frame_milliseconds
        }) as i64;
        let vec3 = |angles: &[f64; 3]| Vec3 {
            x: angles[0] as f32,
            y: angles[1] as f32,
            z: angles[2] as f32,
        };
        Ok(match kind {
            UserCommandFrame::Q1Netquake {
                acknowledged_server_time_seconds,
            } => UserCommand::Q1Netquake(quake_contracts::protocol::Q1UserCommand {
                acknowledged_server_time_seconds,
                view_angles: vec3(&self.angles),
                forward_move: forward as i64 as f64,
                side_move: side as i64 as f64,
                up_move: up as i64 as f64,
                buttons: buttons as f64,
                impulse: sample.impulse,
            }),
            UserCommandFrame::Q1Quakeworld => {
                UserCommand::Q1Quakeworld(quake_contracts::protocol::QwUserCommand {
                    milliseconds: milliseconds as f64,
                    angles: vec3(&self.angles),
                    forward_move: forward as i64 as f64,
                    side_move: side as i64 as f64,
                    up_move: up as i64 as f64,
                    buttons: buttons as f64,
                    impulse: sample.impulse,
                })
            }
            UserCommandFrame::Q2Classic { light_level, .. } => {
                UserCommand::Q2Classic(quake_contracts::protocol::Q2UserCommand {
                    milliseconds: milliseconds as f64,
                    angle_shorts: words(&self.angles),
                    forward_move: forward as i64 as f64,
                    side_move: side as i64 as f64,
                    up_move: up as i64 as f64,
                    buttons: buttons as f64,
                    impulse: sample.impulse,
                    light_level,
                })
            }
            UserCommandFrame::Q2Rerelease { server_frame, .. } => {
                UserCommand::Q2Rerelease(quake_contracts::protocol::Q2RereleaseUserCommand {
                    milliseconds: milliseconds as f64,
                    angles: vec3(&self.angles),
                    forward_move: forward,
                    side_move: side,
                    buttons: buttons as f64,
                    server_frame,
                })
            }
            UserCommandFrame::Q3 {
                server_time_milliseconds,
                weapon,
                ..
            } => UserCommand::Q3(quake_contracts::protocol::Q3UserCommand {
                server_time_milliseconds,
                angle_words: words(&self.angles),
                buttons: buttons as f64,
                weapon,
                forward_move: clamp(forward, 127.0) as i64 as f64,
                right_move: clamp(side, 127.0) as i64 as f64,
                up_move: clamp(up, 127.0) as i64 as f64,
            }),
        })
    }
}

fn turn_action_walk() -> SourceAction {
    SourceAction::Input(InputAction::Walk)
}

fn forward_action() -> SourceAction {
    SourceAction::Input(InputAction::Forward)
}

fn back_action() -> SourceAction {
    SourceAction::Input(InputAction::Back)
}

impl UserCommandFrameFull {
    pub fn dialect(&self) -> CommandDialect {
        match self.frame {
            UserCommandFrame::Q1Netquake { .. } => CommandDialect::Q1Netquake,
            UserCommandFrame::Q1Quakeworld => CommandDialect::Q1Quakeworld,
            UserCommandFrame::Q2Classic { .. } => CommandDialect::Q2Classic,
            UserCommandFrame::Q2Rerelease { .. } => CommandDialect::Q2Rerelease,
            UserCommandFrame::Q3 { .. } => CommandDialect::Q3,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum UserCommandError {
    DialectMismatch,
    NonFiniteAngles,
    Sample,
}
