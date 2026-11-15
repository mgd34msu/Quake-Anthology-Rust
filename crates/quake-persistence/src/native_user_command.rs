// SPDX-License-Identifier: GPL-2.0-or-later
//! Native user-command writers.
//! Port of `writeNativeUserCommand` / `writeRereleaseUserCommand`
//! in `compat/q2/native-mod-client-stages.ts` +
//! `compat/q2/rerelease/player-state.ts`.

/// Classic Q2 user command (`Q2UserCommand`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2UserCommand {
    pub milliseconds: u8,
    pub buttons: u8,
    pub angle_shorts: [i16; 3],
    pub forward_move: i16,
    pub side_move: i16,
    pub up_move: i16,
    pub impulse: u8,
    pub light_level: u8,
}

/// Rerelease user command (`Q2RereleaseUserCommand`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2RereleaseUserCommand {
    pub milliseconds: u8,
    pub buttons: u8,
    pub angles: (f32, f32, f32),
    pub forward_move: f32,
    pub side_move: f32,
    pub server_frame: u32,
}

/// `writeRereleaseUserCommand` in
/// `compat/q2/rerelease/player-state.ts` (28 bytes).
pub fn write_rerelease_user_command(command: &Q2RereleaseUserCommand) -> Vec<u8> {
    let mut bytes = vec![0u8; 28];
    bytes[0] = command.milliseconds;
    bytes[1] = command.buttons;
    for (axis, component) in [command.angles.0, command.angles.1, command.angles.2]
        .iter()
        .enumerate()
    {
        bytes[4 + axis * 4..8 + axis * 4].copy_from_slice(&component.to_le_bytes());
    }
    bytes[16..20].copy_from_slice(&command.forward_move.to_le_bytes());
    bytes[20..24].copy_from_slice(&command.side_move.to_le_bytes());
    bytes[24..28].copy_from_slice(&command.server_frame.to_le_bytes());
    bytes
}

/// `writeNativeUserCommand` in
/// `compat/q2/native-mod-client-stages.ts`: finite-float gate, then
/// the rerelease or classic layout.
pub fn write_native_user_command(command: &NativeUserCommand) -> Result<Vec<u8>, String> {
    match command {
        NativeUserCommand::Rerelease(value) => {
            for component in [
                value.angles.0,
                value.angles.1,
                value.angles.2,
                value.forward_move,
                value.side_move,
            ] {
                if !component.is_finite() {
                    return Err("Native input output exceeds the float32 command ABI".to_owned());
                }
            }
            Ok(write_rerelease_user_command(value))
        }
        NativeUserCommand::Classic(value) => {
            for short in value.angle_shorts {
                if (short as f64) != (short as i32) as f64 {
                    return Err("Native input aim exceeds the integer command ABI".to_owned());
                }
            }
            for move_ in [value.forward_move, value.side_move, value.up_move] {
                if !(-32768..=32767).contains(&move_) {
                    return Err("Native input movement exceeds the int16 command ABI".to_owned());
                }
            }
            let mut bytes = vec![0u8; 16];
            bytes[0] = value.milliseconds;
            bytes[1] = value.buttons;
            for (axis, short) in value.angle_shorts.iter().enumerate() {
                bytes[2 + axis * 2..4 + axis * 2].copy_from_slice(&short.to_le_bytes());
            }
            bytes[8..10].copy_from_slice(&value.forward_move.to_le_bytes());
            bytes[10..12].copy_from_slice(&value.side_move.to_le_bytes());
            bytes[12..14].copy_from_slice(&value.up_move.to_le_bytes());
            bytes[14] = value.impulse;
            bytes[15] = value.light_level;
            Ok(bytes)
        }
    }
}

/// One native user command.
#[derive(Clone, Debug, PartialEq)]
pub enum NativeUserCommand {
    Classic(Q2UserCommand),
    Rerelease(Q2RereleaseUserCommand),
}

/// `readRereleaseUserCommand` in
/// `compat/q2/rerelease/player-state.ts` (inverse of the writer).
pub fn read_rerelease_user_command(bytes: &[u8]) -> Result<Q2RereleaseUserCommand, String> {
    if bytes.len() < 28 {
        return Err("rerelease user command is truncated".to_owned());
    }
    Ok(Q2RereleaseUserCommand {
        milliseconds: bytes[0],
        buttons: bytes[1],
        angles: (
            f32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]),
            f32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]),
            f32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]),
        ),
        forward_move: f32::from_le_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]),
        side_move: f32::from_le_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]),
        server_frame: u32::from_le_bytes([bytes[24], bytes[25], bytes[26], bytes[27]]),
    })
}

/// `readNativeDeferredDamage` field-shape half in
/// `compat/q2/native-mod-deferred.ts` (target/attack bodies route
/// through their own checkpoint readers in persistence).
pub fn read_native_deferred_mod(
    reader: &crate::save_value::SaveReader<'_>,
) -> std::result::Result<Vec<i64>, crate::save_value::SaveFormatError> {
    let bytes = reader.field("mod")?.list(|value| value.integer(0))?;
    if bytes.len() != 3 || bytes.iter().any(|value| *value > 255) {
        return Err(crate::save_value::SaveFormatError {
            path: "mod".to_owned(),
            message: "native deferred damage requires its three-byte mod_t".to_owned(),
        });
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classic_layout() {
        let command = NativeUserCommand::Classic(Q2UserCommand {
            milliseconds: 33,
            buttons: 1,
            angle_shorts: [100, -200, 300],
            forward_move: 200,
            side_move: -100,
            up_move: 50,
            impulse: 3,
            light_level: 0,
        });
        let bytes = write_native_user_command(&command).unwrap();
        assert_eq!(bytes.len(), 16);
        assert_eq!(bytes[0], 33);
        assert_eq!(bytes[2..4], [100u8, 0]);
        assert_eq!(bytes[8..10], [200u8, 0]);
        assert_eq!(bytes[14], 3);
    }

    #[test]
    fn rerelease_roundtrip() {
        let command = Q2RereleaseUserCommand {
            milliseconds: 16,
            buttons: 9,
            angles: (1.5, -2.5, 0.25),
            forward_move: 100.0,
            side_move: -50.0,
            server_frame: 12345,
        };
        let bytes = write_rerelease_user_command(&command);
        assert_eq!(read_rerelease_user_command(&bytes).unwrap(), command);
    }

    #[test]
    fn gates() {
        let bad = NativeUserCommand::Rerelease(Q2RereleaseUserCommand {
            milliseconds: 0,
            buttons: 0,
            angles: (f32::NAN, 0.0, 0.0),
            forward_move: 0.0,
            side_move: 0.0,
            server_frame: 0,
        });
        assert!(write_native_user_command(&bad).is_err());
    }
}
