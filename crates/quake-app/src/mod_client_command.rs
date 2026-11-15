// SPDX-License-Identifier: GPL-2.0-or-later
//! Mod client command scalars.
//! Port of `src/world/session/mod-client-command.ts`: move
//! scales, command impulses, and destination command encodings.

/// Command families.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommandFamily {
    Q1Netquake,
    Q1Quakeworld,
    Q2Classic,
    Q2Rerelease,
    Q3,
}

/// `modClientMoveScale`: Q3 uses 127, Q1 uses 320, Q2 uses 200.
pub fn mod_client_move_scale(family: CommandFamily) -> f64 {
    match family {
        CommandFamily::Q3 => 127.0,
        CommandFamily::Q1Netquake | CommandFamily::Q1Quakeworld => 320.0,
        CommandFamily::Q2Classic | CommandFamily::Q2Rerelease => 200.0,
    }
}

/// `modClientCommandImpulse`: Q3 and Q2 rerelease carry no impulse.
pub fn mod_client_command_impulse(family: CommandFamily, impulse: i32) -> i32 {
    if matches!(family, CommandFamily::Q3 | CommandFamily::Q2Rerelease) {
        0
    } else {
        impulse
    }
}

/// Client input kinds (excluding view-angles).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScalarInput {
    Attack,
    Jump,
    Impulse,
    ForwardMove,
    SideMove,
    UpMove,
}

/// `modClientCommandScalar` jump/up legs.
pub fn jump_buttons(family: CommandFamily, buttons: i32, value: f64) -> (i32, Option<f64>) {
    let enabled = value != 0.0;
    match family {
        CommandFamily::Q1Netquake | CommandFamily::Q1Quakeworld => {
            (if enabled { buttons | 2 } else { buttons & !2 }, None)
        }
        CommandFamily::Q2Rerelease => (if enabled { buttons | 8 } else { buttons & !8 }, None),
        CommandFamily::Q2Classic | CommandFamily::Q3 => (buttons, None),
    }
}

/// `move`: scale and bound one movement axis.
pub fn move_axis(value: f64, family: CommandFamily) -> Result<f64, String> {
    let scaled = value * mod_client_move_scale(family);
    if family == CommandFamily::Q2Rerelease {
        if !(scaled as f32).is_finite() {
            return Err("Source movement output exceeds destination command ABI".to_string());
        }
        return Ok(scaled);
    }
    let (minimum, maximum) = if family == CommandFamily::Q3 {
        (-127.0, 127.0)
    } else {
        (-32768.0, 32767.0)
    };
    if scaled < minimum || scaled > maximum {
        return Err("Source movement output exceeds destination command ABI".to_string());
    }
    Ok(scaled.trunc())
}

/// Rerelease up-move from buttons.
pub fn rerelease_up_buttons(buttons: i32, value: f64) -> i32 {
    (buttons & !(8 | 16)) | if value > 0.0 {
        8
    } else if value < 0.0 {
        16
    } else {
        0
    }
}

/// Impulse byte check.
pub fn check_impulse(value: f64) -> Result<i32, String> {
    if !value.is_finite() || value.fract() != 0.0 || !(0.0..=255.0).contains(&value) {
        return Err("Source impulse output must fit one byte".to_string());
    }
    Ok(value as i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_scalars() {
        assert_eq!(mod_client_move_scale(CommandFamily::Q3), 127.0);
        assert_eq!(mod_client_move_scale(CommandFamily::Q1Netquake), 320.0);
        assert_eq!(mod_client_move_scale(CommandFamily::Q2Classic), 200.0);
        assert_eq!(mod_client_command_impulse(CommandFamily::Q3, 7), 0);
        assert_eq!(mod_client_command_impulse(CommandFamily::Q1Netquake, 7), 7);
        assert_eq!(jump_buttons(CommandFamily::Q1Netquake, 0, 1.0).0, 2);
        assert_eq!(jump_buttons(CommandFamily::Q1Netquake, 2, 0.0).0, 0);
        assert_eq!(move_axis(1.0, CommandFamily::Q3).unwrap(), 127.0);
        assert!(move_axis(2.0, CommandFamily::Q3).is_err());
        assert_eq!(move_axis(1.0, CommandFamily::Q2Rerelease).unwrap(), 200.0);
        assert_eq!(rerelease_up_buttons(0, 1.0), 8);
        assert_eq!(rerelease_up_buttons(0, -1.0), 16);
        assert_eq!(rerelease_up_buttons(0, 0.0), 0);
        assert_eq!(check_impulse(200.0).unwrap(), 200);
        assert!(check_impulse(256.0).is_err());
        assert!(check_impulse(1.5).is_err());
    }
}
