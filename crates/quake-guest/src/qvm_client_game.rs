// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM client game syscall dispatch.
//! Port of `src/compat/qvm/client-game-syscalls.ts`
//! (`qvmClientGameSyscall`): the `G_DROP_CLIENT` /
//! `G_SEND_SERVER_COMMAND` / userinfo / usercmd traps, with the
//! argument-validation rules (`client_slot_error`,
//! `drop_client_accepted`, `send_gate`, `userinfo_buffer_error`)
//! kept as the shared kernels behind the dispatcher. `None`
//! means another trap owner holds the code.

use crate::qvm_memory::QvmMemory;
use crate::qvm_user_command::{write_qvm_user_command, QvmAbiProfile, QvmUserCommand, QVM_USER_COMMAND_BYTES};

/// `QvmGameImport` values used here (`src/compat/qvm/abi.ts`).
pub const G_DROP_CLIENT: i32 = 16;
pub const G_SEND_SERVER_COMMAND: i32 = 17;
pub const G_GET_USERINFO: i32 = 20;
pub const G_SET_USERINFO: i32 = 21;
pub const G_GET_USERCMD: i32 = 36;

/// Services the client-game traps need (`QvmClientGameServices`
/// in `client-game-syscalls.ts`). The host owns client state,
/// the drop/send effects, and the backup user command; slot
/// validation stays here.
pub trait QvmClientGameServices {
    fn abi_profile(&self) -> QvmAbiProfile;
    fn max_clients(&self) -> i64;
    fn get_userinfo(&self, slot: i64) -> String;
    fn set_userinfo(&mut self, slot: i64, value: &str);
    fn get_user_command(&self, slot: i64) -> QvmUserCommand;
    fn drop_client(&mut self, slot: i64, reason: &str);
    fn send_server_command(&mut self, slot: i64, text: &str);
}

fn word(words: &[u8], index: usize) -> i32 {
    i32::from_le_bytes(words[index * 4..index * 4 + 4].try_into().unwrap())
}

fn write_guest_string(
    memory: &mut QvmMemory,
    word: i32,
    text: &str,
    capacity: usize,
) -> Result<(), String> {
    let Some(offset) = memory.pointer(word)? else {
        return Err("QVM string requires a nonnull pointer".to_string());
    };
    let mut buffer = vec![0u8; capacity];
    crate::qvm_memory::q_strncpyz(&mut buffer, text, capacity)?;
    memory.write_bytes(offset, &buffer)?;
    Ok(())
}

/// `qvmClientGameSyscall`: `None` means unhandled. `words` is the
/// live trap window (trap number first); `code` is the classified
/// engine import. Out-of-range drop/send slots are silent
/// no-ops returning zero, matching the TS gates.
pub fn qvm_client_game_syscall(
    memory: &mut QvmMemory,
    code: i32,
    words: &[u8],
    services: &mut dyn QvmClientGameServices,
) -> Result<Option<i32>, String> {
    match code {
        G_DROP_CLIENT => {
            let slot = word(words, 1) as i64;
            if !drop_client_accepted(slot, services.max_clients()) {
                return Ok(Some(0));
            }
            let reason = memory.read_string(word(words, 2))?;
            services.drop_client(slot, &reason);
            Ok(Some(0))
        }
        G_SEND_SERVER_COMMAND => {
            let slot = word(words, 1) as i64;
            if send_gate(slot, services.max_clients()) == SendGate::Noop {
                return Ok(Some(0));
            }
            let text = memory.read_string(word(words, 2))?;
            services.send_server_command(slot, &text);
            Ok(Some(0))
        }
        G_GET_USERINFO => {
            if let Some(error) = userinfo_buffer_error(word(words, 3) as i64) {
                return Err(error);
            }
            let slot = word(words, 1) as i64;
            if let Some(error) = client_slot_error(slot, services.max_clients(), "SV_GetUserinfo") {
                return Err(error);
            }
            let text = services.get_userinfo(slot);
            write_guest_string(memory, word(words, 2), &text, word(words, 3) as usize)?;
            Ok(Some(0))
        }
        G_SET_USERINFO => {
            let slot = word(words, 1) as i64;
            if let Some(error) = client_slot_error(slot, services.max_clients(), "SV_SetUserinfo") {
                return Err(error);
            }
            let value = if word(words, 2) == 0 {
                String::new()
            } else {
                memory.read_string(word(words, 2))?
            };
            services.set_userinfo(slot, &value);
            Ok(Some(0))
        }
        G_GET_USERCMD => {
            let slot = word(words, 1) as i64;
            if let Some(error) = client_slot_error(slot, services.max_clients(), "SV_GetUsercmd") {
                return Err(error);
            }
            let command = services.get_user_command(slot);
            let (start, _) = memory.span(word(words, 2), QVM_USER_COMMAND_BYTES, 0)?;
            let mut buffer = vec![0u8; QVM_USER_COMMAND_BYTES];
            write_qvm_user_command(&mut buffer, &command, services.abi_profile(), false)?;
            memory.write_bytes(start, &buffer)?;
            Ok(Some(0))
        }
        _ => Ok(None),
    }
}

/// Client slot check for userinfo/usercmd operations.
///
/// Returns the drop error detail on an out-of-range slot.
pub fn client_slot_error(slot: i64, max_clients: i64, operation: &str) -> Option<String> {
    if slot < 0 || slot >= max_clients {
        if operation == "SV_GetUsercmd" {
            Some(format!("{operation}: bad clientNum:{slot}"))
        } else {
            Some(format!("{operation}: bad index {slot}\n"))
        }
    } else {
        None
    }
}

/// `G_DROP_CLIENT` gate: out-of-range slots are a silent no-op.
pub fn drop_client_accepted(slot: i64, max_clients: i64) -> bool {
    (0..max_clients).contains(&slot)
}

/// `G_SEND_SERVER_COMMAND` gate: -1 is broadcast, out-of-range is a no-op.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SendGate {
    Broadcast,
    Client,
    Noop,
}

pub fn send_gate(slot: i64, max_clients: i64) -> SendGate {
    if slot == -1 {
        SendGate::Broadcast
    } else if (0..max_clients).contains(&slot) {
        SendGate::Client
    } else {
        SendGate::Noop
    }
}

/// `G_GET_USERINFO` buffer size check.
pub fn userinfo_buffer_error(buffer_size: i64) -> Option<String> {
    if buffer_size < 1 {
        Some(format!("SV_GetUserinfo: bufferSize == {buffer_size}"))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slot_errors() {
        assert_eq!(client_slot_error(3, 8, "SV_GetUserinfo"), None);
        assert_eq!(
            client_slot_error(8, 8, "SV_GetUserinfo"),
            Some("SV_GetUserinfo: bad index 8\n".to_string())
        );
        assert_eq!(
            client_slot_error(-1, 8, "SV_GetUsercmd"),
            Some("SV_GetUsercmd: bad clientNum:-1".to_string())
        );
    }

    #[test]
    fn drop_and_send_gates() {
        assert!(drop_client_accepted(0, 8));
        assert!(drop_client_accepted(7, 8));
        assert!(!drop_client_accepted(8, 8));
        assert!(!drop_client_accepted(-1, 8));
        assert_eq!(send_gate(-1, 8), SendGate::Broadcast);
        assert_eq!(send_gate(2, 8), SendGate::Client);
        assert_eq!(send_gate(8, 8), SendGate::Noop);
        assert_eq!(send_gate(-2, 8), SendGate::Noop);
    }

    #[test]
    fn buffer_size_check() {
        assert_eq!(userinfo_buffer_error(0), Some("SV_GetUserinfo: bufferSize == 0".to_string()));
        assert_eq!(userinfo_buffer_error(1), None);
    }

    struct MockServices {
        dropped: Vec<(i64, String)>,
        sent: Vec<(i64, String)>,
        userinfo: String,
        set_userinfo: Vec<(i64, String)>,
        command: QvmUserCommand,
    }

    impl QvmClientGameServices for MockServices {
        fn abi_profile(&self) -> QvmAbiProfile {
            QvmAbiProfile::Modern
        }
        fn max_clients(&self) -> i64 {
            8
        }
        fn get_userinfo(&self, _slot: i64) -> String {
            self.userinfo.clone()
        }
        fn set_userinfo(&mut self, slot: i64, value: &str) {
            self.set_userinfo.push((slot, value.to_string()));
        }
        fn get_user_command(&self, _slot: i64) -> QvmUserCommand {
            self.command
        }
        fn drop_client(&mut self, slot: i64, reason: &str) {
            self.dropped.push((slot, reason.to_string()));
        }
        fn send_server_command(&mut self, slot: i64, text: &str) {
            self.sent.push((slot, text.to_string()));
        }
    }

    fn mock() -> MockServices {
        MockServices {
            dropped: vec![],
            sent: vec![],
            userinfo: "player\\name\\test".to_string(),
            set_userinfo: vec![],
            command: QvmUserCommand {
                server_time: 1000,
                angles: [10, 20, 30],
                buttons: 2051,
                weapon: 3,
                forwardmove: 127,
                rightmove: -5,
                upmove: 0,
            },
        }
    }

    fn words(values: &[i32]) -> Vec<u8> {
        values.iter().flat_map(|value| value.to_le_bytes()).collect()
    }

    fn memory() -> QvmMemory {
        let mut memory = QvmMemory::new(vec![0u8; 4096]).unwrap();
        memory.write_bytes(256, b"bye\0").unwrap();
        memory.write_bytes(512, b"say hi\0").unwrap();
        memory
    }

    #[test]
    fn drop_gates_out_of_range_slots() {
        let mut memory = memory();
        let mut services = mock();
        let out = qvm_client_game_syscall(&mut memory, G_DROP_CLIENT, &words(&[G_DROP_CLIENT, 99, 256]), &mut services).unwrap();
        assert_eq!(out, Some(0));
        assert!(services.dropped.is_empty());
        let out = qvm_client_game_syscall(&mut memory, G_DROP_CLIENT, &words(&[G_DROP_CLIENT, 2, 256]), &mut services).unwrap();
        assert_eq!(out, Some(0));
        assert_eq!(services.dropped, vec![(2, "bye".to_string())]);
    }

    #[test]
    fn send_broadcasts_and_noops() {
        let mut memory = memory();
        let mut services = mock();
        let out = qvm_client_game_syscall(&mut memory, G_SEND_SERVER_COMMAND, &words(&[G_SEND_SERVER_COMMAND, -1, 512]), &mut services).unwrap();
        assert_eq!(out, Some(0));
        assert_eq!(services.sent, vec![(-1, "say hi".to_string())]);
        let out = qvm_client_game_syscall(&mut memory, G_SEND_SERVER_COMMAND, &words(&[G_SEND_SERVER_COMMAND, 42, 512]), &mut services).unwrap();
        assert_eq!(out, Some(0));
        assert_eq!(services.sent.len(), 1);
    }

    #[test]
    fn userinfo_round_trip_and_errors() {
        let mut memory = memory();
        let mut services = mock();
        let out = qvm_client_game_syscall(&mut memory, G_GET_USERINFO, &words(&[G_GET_USERINFO, 1, 768, 64]), &mut services).unwrap();
        assert_eq!(out, Some(0));
        assert_eq!(memory.read_string(768).unwrap(), "player\\name\\test");
        assert!(qvm_client_game_syscall(&mut memory, G_GET_USERINFO, &words(&[G_GET_USERINFO, 1, 768, 0]), &mut services).is_err());
        assert!(qvm_client_game_syscall(&mut memory, G_GET_USERINFO, &words(&[G_GET_USERINFO, 8, 768, 64]), &mut services).is_err());
        let out = qvm_client_game_syscall(&mut memory, G_SET_USERINFO, &words(&[G_SET_USERINFO, 3, 512]), &mut services).unwrap();
        assert_eq!(out, Some(0));
        assert_eq!(services.set_userinfo, vec![(3, "say hi".to_string())]);
        let out = qvm_client_game_syscall(&mut memory, G_SET_USERINFO, &words(&[G_SET_USERINFO, 3, 0]), &mut services).unwrap();
        assert_eq!(out, Some(0));
        assert_eq!(services.set_userinfo[1], (3, String::new()));
    }

    #[test]
    fn usercmd_writes_guest_bytes() {
        let mut memory = memory();
        let mut services = mock();
        let out = qvm_client_game_syscall(&mut memory, G_GET_USERCMD, &words(&[G_GET_USERCMD, 0, 1024]), &mut services).unwrap();
        assert_eq!(out, Some(0));
        let bytes = &memory.bytes()[1024..1024 + QVM_USER_COMMAND_BYTES];
        assert_eq!(crate::qvm_user_command::read_qvm_user_command(bytes, QvmAbiProfile::Modern).unwrap(), services.command);
    }

    #[test]
    fn foreign_traps_delegate() {
        let mut memory = memory();
        let mut services = mock();
        let out = qvm_client_game_syscall(&mut memory, 24, &words(&[24, 0]), &mut services).unwrap();
        assert_eq!(out, None);
    }
}
