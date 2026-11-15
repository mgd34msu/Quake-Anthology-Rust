// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM client game syscall rules.
//! Port of `src/compat/qvm/client-game-syscalls.ts`
//! (`qvmClientGameSyscall`) argument validation.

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
}
