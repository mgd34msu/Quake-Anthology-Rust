// SPDX-License-Identifier: GPL-2.0-or-later
//! Client movement outputs.
//! Pure core of `src/movement/client-outputs.ts`.

use quake_contracts::mod_client_outputs::{ModClientMovementMode, ModClientMovementOutputs};
use quake_contracts::protocol::{QwUserCommand, UserCommand};

/// Movement type for a client output mode, by state kind.
/// Classic API3 and rerelease API2023 enumerations differ.
pub fn client_movement_type(kind: &str, mode: &str) -> i32 {
    if kind == "q1-netquake" {
        if mode == "normal" {
            3
        } else if mode == "noclip" {
            8
        } else {
            0
        }
    } else if kind == "q1-quakeworld" {
        if mode == "noclip" {
            1
        } else {
            0
        }
    } else if kind == "q2-rerelease" {
        if mode == "normal" {
            0
        } else if mode == "noclip" {
            2
        } else {
            6
        }
    } else if mode == "normal" {
        0
    } else if mode == "noclip" {
        1
    } else {
        4
    }
}

/// Crouch requests follow each source's ordinary command checks.
/// Returns an error for NetQuake, which has no crouch command.
pub fn client_stance_command(command: &UserCommand, crouched: Option<bool>) -> Result<UserCommand, String> {
    let Some(crouched) = crouched else {
        return Ok(command.clone());
    };
    match command {
        UserCommand::Q1Netquake(_) => Err(
            "NetQuake has no source crouch command; authored bounds require their own qualified movement boundary".to_string(),
        ),
        UserCommand::Q2Rerelease(inner) => {
            let mut inner = inner.clone();
            if crouched {
                inner.buttons = (inner.buttons as i32 | 16) as f64;
            } else {
                inner.buttons = (inner.buttons as i32 & !16) as f64;
            }
            Ok(UserCommand::Q2Rerelease(inner))
        }
        UserCommand::Q1Quakeworld(inner) => {
            let mut inner = inner.clone();
            if crouched {
                inner.up_move = -inner.up_move.abs().max(1.0);
                inner.buttons = (inner.buttons as i32 & !2) as f64;
            } else {
                inner.up_move = inner.up_move.max(0.0);
            }
            Ok(UserCommand::Q1Quakeworld(inner))
        }
        UserCommand::Q2Classic(inner) => {
            let mut inner = inner.clone();
            inner.up_move = if crouched { -inner.up_move.abs().max(1.0) } else { inner.up_move.max(0.0) };
            Ok(UserCommand::Q2Classic(inner))
        }
        UserCommand::Q3(inner) => {
            let mut inner = inner.clone();
            inner.up_move = if crouched { -inner.up_move.abs().max(1.0) } else { inner.up_move.max(0.0) };
            Ok(UserCommand::Q3(inner))
        }
    }
}

/// `clientMovementMode` in `movement/client-outputs.ts`: the mode is
/// hidden when health is not positive.
pub fn client_movement_mode(
    outputs: Option<&ModClientMovementOutputs>,
    health: f64,
) -> Option<ModClientMovementMode> {
    if health > 0.0 {
        outputs.and_then(|outputs| outputs.mode)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::protocol::{Q3UserCommand, QwUserCommand};

    #[test]
    fn types_by_kind() {
        assert_eq!(client_movement_type("q1-netquake", "normal"), 3);
        assert_eq!(client_movement_type("q1-netquake", "noclip"), 8);
        assert_eq!(client_movement_type("q1-netquake", "freeze"), 0);
        assert_eq!(client_movement_type("q1-quakeworld", "normal"), 0);
        assert_eq!(client_movement_type("q1-quakeworld", "noclip"), 1);
        assert_eq!(client_movement_type("q2-rerelease", "normal"), 0);
        assert_eq!(client_movement_type("q2-rerelease", "noclip"), 2);
        assert_eq!(client_movement_type("q2-rerelease", "freeze"), 6);
        assert_eq!(client_movement_type("q2-classic", "normal"), 0);
        assert_eq!(client_movement_type("q3", "noclip"), 1);
        assert_eq!(client_movement_type("q3", "freeze"), 4);
    }

    #[test]
    fn stance_q3_roundtrip() {
        let base = Q3UserCommand {
            server_time_milliseconds: 0.0,
            angle_words: [0, 0, 0],
            buttons: 0.0,
            weapon: 0.0,
            forward_move: 0.0,
            right_move: 0.0,
            up_move: 5.0,
        };
        let crouched = client_stance_command(&UserCommand::Q3(base.clone()), Some(true)).unwrap();
        let UserCommand::Q3(inner) = &crouched else { panic!() };
        assert_eq!(inner.up_move, -5.0);
        let cleared = client_stance_command(&UserCommand::Q3(base.clone()), Some(false)).unwrap();
        let UserCommand::Q3(inner) = &cleared else { panic!() };
        assert_eq!(inner.up_move, 5.0);
        assert_eq!(client_stance_command(&UserCommand::Q3(base.clone()), None).unwrap(), UserCommand::Q3(base));
    }

    #[test]
    fn stance_quakeworld_buttons() {
        let base = QwUserCommand {
            milliseconds: 0.0,
            angles: Default::default(),
            forward_move: 0.0,
            side_move: 0.0,
            up_move: 0.0,
            buttons: 3.0,
            impulse: 0.0,
        };
        let crouched = client_stance_command(&UserCommand::Q1Quakeworld(base), Some(true)).unwrap();
        let UserCommand::Q1Quakeworld(inner) = &crouched else { panic!() };
        assert_eq!(inner.up_move, -1.0);
        assert_eq!(inner.buttons, 1.0);
    }

    #[test]
    fn movement_mode_hidden_when_dead() {
        let outputs = ModClientMovementOutputs {
            view_offset: None,
            mode: Some(ModClientMovementMode::Noclip),
            stance: None,
            body_bounds: None,
        };
        assert_eq!(client_movement_mode(Some(&outputs), 1.0), Some(ModClientMovementMode::Noclip));
        assert_eq!(client_movement_mode(Some(&outputs), 0.0), None);
        assert_eq!(client_movement_mode(Some(&outputs), -5.0), None);
        assert_eq!(client_movement_mode(None, 10.0), None);
    }

    #[test]
    fn stance_netquake_fails() {
        let base = quake_contracts::protocol::Q1UserCommand {
            acknowledged_server_time_seconds: 0.0,
            view_angles: Default::default(),
            forward_move: 0.0,
            side_move: 0.0,
            up_move: 0.0,
            buttons: 0.0,
            impulse: 0.0,
        };
        assert!(client_stance_command(&UserCommand::Q1Netquake(base), Some(true)).is_err());
    }
}
