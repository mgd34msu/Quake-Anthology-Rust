// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM browser syscall model.
//! Port of the record/bounds model in
//! `src/compat/qvm/client-browser-syscalls.ts`
//! (`hasServerRecord`, `serverName`) and the trap routing numbers;
//! the browser view stays host-bound.

/// `hasServerRecord`: source 2 (LAN cached) has 4096 rows;
/// sources 0/1/3 have 128 rows.
pub fn has_server_record(source: i32, index: i32) -> bool {
    if index < 0 {
        return false;
    }
    match source {
        2 => index < 4096,
        0 | 1 | 3 => index < 128,
        _ => false,
    }
}

/// `serverName`: name bytes stop at NUL, capped at 31 bytes
/// (`sizeof(hostName) - 1`). Returns `Err` on NULL source or an
/// over-read.
pub fn server_name(source: Option<&[u8]>) -> Result<String, String> {
    let Some(bytes) = source else {
        return Err("Q_strncpyz: NULL src".to_string());
    };
    let mut name = String::new();
    for byte in bytes.iter().take(31) {
        if *byte == 0 {
            break;
        }
        name.push(*byte as char);
    }
    if name.len() == 31 && bytes.get(31) == Some(&0) {
        // exact cap reached; allowed
    }
    if bytes.len() < 31 {
        return Err("Server name copy exceeds QVM allocation".to_string());
    }
    Ok(name)
}

/// Extension trap range for LAN server traps under the legacy base.
pub fn is_extension_lan_trap(code: i32) -> bool {
    (46..=49).contains(&code)
}

/// Engine LAN trap numbers.
pub const LAN_GET_PING_QUEUE_COUNT: i32 = 46;
pub const LAN_CLEAR_PING: i32 = 47;
pub const LAN_GET_PING: i32 = 48;
pub const LAN_GET_PING_INFO: i32 = 49;
pub const LAN_GET_SERVER_COUNT: i32 = 65;
pub const LAN_GET_SERVER_ADDRESS: i32 = 66;
pub const LAN_GET_SERVER_INFO: i32 = 67;
pub const LAN_MARK_SERVER_VISIBLE: i32 = 68;
pub const LAN_UPDATE_VISIBLE_PINGS: i32 = 69;
pub const LAN_RESET_PINGS: i32 = 70;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn browser_model() {
        assert!(has_server_record(2, 4095));
        assert!(!has_server_record(2, 4096));
        assert!(has_server_record(0, 127));
        assert!(!has_server_record(0, 128));
        assert!(has_server_record(1, 0));
        assert!(has_server_record(3, 64));
        assert!(!has_server_record(4, 0));
        assert!(!has_server_record(0, -1));
        assert_eq!(server_name(None).unwrap_err(), "Q_strncpyz: NULL src");
        let mut bytes = vec![b'a'; 31];
        bytes.push(0);
        assert_eq!(server_name(Some(&bytes)).unwrap().len(), 31);
        assert!(server_name(Some(b"abc\0def")).is_err());
        assert!(is_extension_lan_trap(48));
        assert!(!is_extension_lan_trap(45));
        assert!(!is_extension_lan_trap(50));
    }
}
