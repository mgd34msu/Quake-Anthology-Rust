// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 server authorization.
//! Port of `src/network/q3/authorization.ts`
//! (`Q3ServerAuthorization`): the `getIpAuthorize` packet and
//! its gating.

/// Authority host/port.
pub const AUTH_HOST: &str = "authorize.quake3arena.com";
pub const AUTH_PORT: u16 = 27952;

/// `getIpAuthorize <challenge> <client> <game> 0 <strictAuth>`.
pub fn authorization_packet(challenge: i64, client: &str, game_directory: &str, strict_auth: &str) -> Result<String, String> {
    let game = if game_directory.is_empty() {
        "baseq3".to_string()
    } else {
        game_directory.to_string()
    };
    if game.len() >= 1024 {
        return Err("Q3 authorization game directory exceeds source buffer".to_string());
    }
    Ok(format!("getIpAuthorize {challenge} {client} {game} 0 {strict_auth}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn server_authorization() {
        assert_eq!(AUTH_HOST, "authorize.quake3arena.com");
        let packet = authorization_packet(123, "127.0.0.1", "", "0").unwrap();
        assert_eq!(packet, "getIpAuthorize 123 127.0.0.1 baseq3 0 0");
        let packet = authorization_packet(1, "1.2.3.4", "baseq3", "1").unwrap();
        assert_eq!(packet, "getIpAuthorize 1 1.2.3.4 baseq3 0 1");
        assert!(authorization_packet(1, "1.2.3.4", &"x".repeat(1024), "0").is_err());
    }
}
