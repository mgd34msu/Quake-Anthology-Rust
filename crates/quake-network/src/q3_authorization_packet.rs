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
