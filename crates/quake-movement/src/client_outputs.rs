// SPDX-License-Identifier: GPL-2.0-or-later
//! Client movement outputs.
//! Pure core of `src/movement/client-outputs.ts`.

use quake_contracts::mod_client_outputs::{ModClientMovementMode, ModClientMovementOutputs};
use quake_contracts::protocol::UserCommand;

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
pub fn client_stance_command(
    command: &UserCommand,
    crouched: Option<bool>,
) -> Result<UserCommand, String> {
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
