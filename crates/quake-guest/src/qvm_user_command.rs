// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM user command layout.
//! Port of the user-command half of
//! `src/compat/qvm/client-state-record.ts` (`qvmUserCommandLayout`,
//! `writeQvmUserCommand`, `readQvmUserCommand`,
//! `QVM_USER_COMMAND_BYTES`): `usercmd_t` guest ABI.

/// Physical bytes of one QVM `usercmd_t`.
pub const QVM_USER_COMMAND_BYTES: usize = 24;

/// Guest ABI profile: modern (Q3) or legacy (1.16n-base).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QvmAbiProfile {
    Modern,
    LegacyBase,
}

/// One backup user command in guest byte order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QvmUserCommand {
    pub server_time: i32,
    pub angles: [i32; 3],
    pub buttons: i32,
    pub weapon: i32,
    pub forwardmove: i32,
    pub rightmove: i32,
    pub upmove: i32,
}

#[derive(Clone, Copy, Debug)]
struct Layout {
    buttons_offset: usize,
    buttons_bytes: usize,
    angles: usize,
    weapon: usize,
    forward: usize,
    right: usize,
    up: usize,
}

fn layout(profile: QvmAbiProfile) -> Layout {
    match profile {
        QvmAbiProfile::Modern => Layout {
            buttons_offset: 16,
            buttons_bytes: 4,
            angles: 4,
            weapon: 20,
            forward: 21,
            right: 22,
            up: 23,
        },
        QvmAbiProfile::LegacyBase => Layout {
            buttons_offset: 4,
            buttons_bytes: 1,
            angles: 8,
            weapon: 5,
            forward: 20,
            right: 21,
            up: 22,
        },
    }
}

fn require_bytes(view: &[u8]) -> Result<(), String> {
    if view.len() < QVM_USER_COMMAND_BYTES {
        return Err(format!(
            "QVM usercmd_t: record requires {QVM_USER_COMMAND_BYTES} bytes, received {}",
            view.len()
        ));
    }
    Ok(())
}

/// `writeQvmUserCommand`, encode or update mode.
pub fn write_qvm_user_command(
    view: &mut [u8],
    command: &QvmUserCommand,
    profile: QvmAbiProfile,
    update: bool,
) -> Result<(), String> {
    require_bytes(view)?;
    let layout = layout(profile);
    view[0..4].copy_from_slice(&command.server_time.to_le_bytes());
    if layout.buttons_bytes == 1 {
        let base = if update {
            view[layout.buttons_offset] & 96
        } else {
            0
        };
        view[layout.buttons_offset] =
            base | ((command.buttons & 31) as u8) | if (command.buttons & 2048) != 0 { 128 } else { 0 };
    } else {
        view[layout.buttons_offset..layout.buttons_offset + 4]
            .copy_from_slice(&command.buttons.to_le_bytes());
    }
    for (index, angle) in command.angles.iter().enumerate() {
        view[layout.angles + index * 4..layout.angles + index * 4 + 4]
            .copy_from_slice(&angle.to_le_bytes());
    }
    view[layout.weapon] = command.weapon as u8;
    view[layout.forward] = command.forwardmove as i8 as u8;
    view[layout.right] = command.rightmove as i8 as u8;
    view[layout.up] = command.upmove as i8 as u8;
    Ok(())
}

/// `readQvmUserCommand`.
pub fn read_qvm_user_command(view: &[u8], profile: QvmAbiProfile) -> Result<QvmUserCommand, String> {
    require_bytes(view)?;
    let layout = layout(profile);
    let buttons = if layout.buttons_bytes == 1 {
        view[layout.buttons_offset] as i32
    } else {
        i32::from_le_bytes(
            view[layout.buttons_offset..layout.buttons_offset + 4]
                .try_into()
                .unwrap(),
        )
    };
    let buttons = if layout.buttons_bytes == 1 {
        (buttons & 31) | if (buttons & 128) == 0 { 0 } else { 2048 }
    } else {
        buttons
    };
    Ok(QvmUserCommand {
        server_time: i32::from_le_bytes(view[0..4].try_into().unwrap()),
        angles: [
            i32::from_le_bytes(view[layout.angles..layout.angles + 4].try_into().unwrap()),
            i32::from_le_bytes(
                view[layout.angles + 4..layout.angles + 8].try_into().unwrap(),
            ),
            i32::from_le_bytes(
                view[layout.angles + 8..layout.angles + 12].try_into().unwrap(),
            ),
        ],
        buttons,
        weapon: view[layout.weapon] as i32,
        forwardmove: view[layout.forward] as i8 as i32,
        rightmove: view[layout.right] as i8 as i32,
        upmove: view[layout.up] as i8 as i32,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command() -> QvmUserCommand {
        QvmUserCommand {
            server_time: 1000,
            angles: [10, 20, 30],
            buttons: 2051,
            weapon: 3,
            forwardmove: 127,
            rightmove: -5,
            upmove: 0,
        }
    }

    #[test]
    fn round_trips_modern() {
        let mut out = [0u8; QVM_USER_COMMAND_BYTES];
        write_qvm_user_command(&mut out, &command(), QvmAbiProfile::Modern, false).unwrap();
        assert_eq!(read_qvm_user_command(&out, QvmAbiProfile::Modern).unwrap(), command());
    }

    #[test]
    fn round_trips_legacy() {
        let mut out = [0u8; QVM_USER_COMMAND_BYTES];
        write_qvm_user_command(&mut out, &command(), QvmAbiProfile::LegacyBase, false).unwrap();
        assert_eq!(read_qvm_user_command(&out, QvmAbiProfile::LegacyBase).unwrap(), command());
    }

    #[test]
    fn update_preserves_mid_bits() {
        let mut out = [0u8; QVM_USER_COMMAND_BYTES];
        out[4] = 96;
        let mut plain = command();
        plain.buttons = 1;
        write_qvm_user_command(&mut out, &plain, QvmAbiProfile::LegacyBase, true).unwrap();
        assert_ne!(out[4], 1);
    }
}
