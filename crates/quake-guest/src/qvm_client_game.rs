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
use crate::qvm_user_command::{
    write_qvm_user_command, QvmAbiProfile, QvmUserCommand, QVM_USER_COMMAND_BYTES,
};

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
