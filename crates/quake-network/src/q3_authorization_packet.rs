// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 client authorization.
//! Port of the request packet in
//! `src/network/q3/client-authorization.ts`
//! (`Q3ClientAuthorization`): authority address, demo-key
//! handling, and the `getKeyAuthorize` packet text.

/// Authorization server host/port.
pub const AUTH_HOST: &str = "authorize.quake3arena.com";
pub const AUTH_PORT: u16 = 27952;

/// Demo authorization key.
pub const DEMO_KEY: &str = "demota";

/// `request` packet: `getKeyAuthorize <anonymous> <key>`.
/// The key travels in cleartext to a legacy authority and only
/// leaves the machine when the player opts in.
pub fn authorization_packet(anonymous: i32, key: &str) -> String {
    format!("getKeyAuthorize {anonymous} {key}")
}

/// Demo key: the stock key is sent for restricted demos.
pub fn authorization_key(demo_restricted: bool, key_bytes: &[u8]) -> String {
    if demo_restricted {
        return DEMO_KEY.to_string();
    }
    let mut key = String::new();
    for byte in key_bytes.iter().take(32) {
        if *byte == 0 {
            break;
        }
        if byte.is_ascii_alphanumeric() {
            key.push(*byte as char);
        }
    }
    key
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn authorization() {
        assert_eq!(AUTH_HOST, "authorize.quake3arena.com");
        assert_eq!(AUTH_PORT, 27952);
        assert_eq!(authorization_packet(0, DEMO_KEY), "getKeyAuthorize 0 demota");
        assert_eq!(authorization_key(true, b"abcdefghijklmnop"), DEMO_KEY);
        assert_eq!(authorization_key(false, b"ABCDEFGH12345678"), "ABCDEFGH12345678");
        assert_eq!(authorization_key(false, b"ab cd\0ef"), "abcd");
    }
}
