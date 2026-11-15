// SPDX-License-Identifier: GPL-2.0-or-later
//! Native mod client command stages.
//! Port of the user-command writer half of
//! `src/compat/q2/native-mod-client-stages.ts`.

use quake_contracts::mod_callbacks::{ModCallbackInput, ModRuntimeValue};
use quake_contracts::time::SourceTime;
use quake_persistence::native_user_command::{
    write_native_user_command, NativeUserCommand, Q2RereleaseUserCommand, Q2UserCommand,
};
use quake_world::mod_client_input_values::{mod_client_input_values, ModClientApplication};

fn input(
    values: &[(ModCallbackInput, ModRuntimeValue)],
    name: ModCallbackInput,
) -> Result<f64, String> {
    values
        .iter()
        .find(|(input, _)| *input == name)
        .and_then(|(_, value)| match value {
            ModRuntimeValue::Float(value) => Some(*value),
            _ => None,
        })
        .filter(|value| value.is_finite())
        .ok_or_else(|| format!("Missing native command input {}", name.name()))
}

fn move16(value: f64) -> Result<i16, String> {
    if !value.is_finite() || value < -32768.0 || value > 32767.0 {
        return Err("Native input movement exceeds the int16 command ABI".to_string());
    }
    Ok(value as i16)
}

fn angle_short(degrees: f32) -> i16 {
    let value = (degrees as f64 * 65536.0 / 360.0).trunc();
    value.rem_euclid(65536.0) as u16 as i16
}

/// `nativeModUserCommand`.
pub fn native_mod_user_command(
    application: &ModClientApplication,
    rerelease: bool,
    frame: u32,
) -> Result<Vec<u8>, String> {
    let values = mod_client_input_values(application);
    let attack = input(&values, ModCallbackInput::Attack)?;
    let jump = input(&values, ModCallbackInput::Jump)?;
    let impulse = input(&values, ModCallbackInput::Impulse)?;
    let forward_move = input(&values, ModCallbackInput::ForwardMove)? * 200.0;
    let side_move = input(&values, ModCallbackInput::SideMove)? * 200.0;
    let up_move = input(&values, ModCallbackInput::UpMove)? * 200.0;
    let milliseconds = match application.frame.elapsed {
        SourceTime::Seconds(value) => (value * 1000.0).round(),
        SourceTime::Milliseconds(value) => value.round(),
    };
    if !(0.0..=255.0).contains(&milliseconds) {
        return Err("Native command interval exceeds its original byte ABI".to_string());
    }
    let milliseconds = milliseconds as u8;
    let aim = application.absolute_aim;

    if rerelease {
        let mut buttons = 0u8;
        if attack != 0.0 {
            buttons |= 1;
        }
        if jump != 0.0 {
            buttons |= 8;
        }
        if up_move < 0.0 {
            buttons |= 16;
        }
        write_native_user_command(&NativeUserCommand::Rerelease(Q2RereleaseUserCommand {
            milliseconds,
            buttons,
            angles: (aim.x as f32, aim.y as f32, aim.z as f32),
            forward_move: forward_move as f32,
            side_move: side_move as f32,
            server_frame: frame,
        }))
    } else {
        let up_move = if jump != 0.0 {
            up_move.max(200.0)
        } else {
            up_move
        };
        write_native_user_command(&NativeUserCommand::Classic(Q2UserCommand {
            milliseconds,
            buttons: if attack != 0.0 { 1 } else { 0 },
            angle_shorts: [
                angle_short(aim.x),
                angle_short(aim.y),
                angle_short(aim.z),
            ],
            forward_move: move16(forward_move)?,
            side_move: move16(side_move)?,
            up_move: move16(up_move)?,
            impulse: impulse as u8,
            light_level: 0,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::identity::create_identity_owner;
    use quake_contracts::math::vec3;
    use quake_contracts::mod_callbacks::ModClientScope;
    use quake_contracts::protocol::{Q2UserCommand as ProtocolQ2Command, UserCommand};
    use quake_contracts::time::{FrameContext, FramePhase};
    use quake_world::mod_client_input_values::{ModClientAngleSpace, ModClientIdentity};

    fn application() -> ModClientApplication {
        let owner = create_identity_owner("native-stage-test");
        ModClientApplication {
            identity: ModClientIdentity {
                client: owner.client(0, 0),
                actor: owner.actor(0, 0),
            },
            invocation: 0,
            parent_invocation: None,
            scope: ModClientScope::ClientCommand,
            command: UserCommand::Q2Classic(ProtocolQ2Command {
                milliseconds: 10.0,
                angle_shorts: [0, 0, 0],
                forward_move: 200.0,
                side_move: -400.0,
                up_move: 0.0,
                buttons: 1.0,
                impulse: 3.0,
                light_level: 0.0,
            }),
            angle_space: ModClientAngleSpace::Absolute,
            absolute_aim: vec3(90.0, 45.0, 0.0),
            frame: FrameContext {
                frame: 1,
                time: SourceTime::Seconds(1.0),
                elapsed: SourceTime::Seconds(0.016),
                phase: FramePhase::FrameEntry,
            },
            accepted: None,
            arsenal: None,
            controls_impulse: None,
        }
    }

    #[test]
    fn classic_command_bytes() {
        let bytes = native_mod_user_command(&application(), false, 0).unwrap();
        assert_eq!(bytes.len(), 16);
        assert_eq!(bytes[0], 16);
        assert_eq!(bytes[1], 1);
        assert_eq!(i16::from_le_bytes([bytes[2], bytes[3]]), 16384);
        assert_eq!(i16::from_le_bytes([bytes[4], bytes[5]]), 8192);
        assert_eq!(i16::from_le_bytes([bytes[8], bytes[9]]), 200);
        assert_eq!(i16::from_le_bytes([bytes[10], bytes[11]]), -400);
        assert_eq!(bytes[14], 3);
    }

    #[test]
    fn rerelease_command_bytes() {
        let bytes = native_mod_user_command(&application(), true, 77).unwrap();
        assert_eq!(bytes.len(), 28);
        assert_eq!(bytes[0], 16);
        assert_eq!(bytes[1], 1);
        assert_eq!(u32::from_le_bytes([bytes[24], bytes[25], bytes[26], bytes[27]]), 77);
    }

    #[test]
    fn interval_out_of_byte_range_fails() {
        let mut app = application();
        app.frame.elapsed = SourceTime::Seconds(0.3);
        assert_eq!(
            native_mod_user_command(&app, false, 0).unwrap_err(),
            "Native command interval exceeds its original byte ABI"
        );
    }
}
