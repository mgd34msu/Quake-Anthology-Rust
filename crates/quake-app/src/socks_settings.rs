// SPDX-License-Identifier: GPL-2.0-or-later
//! Client SOCKS settings.
//! Port of `src/app/bootstrap/network/socks-settings.ts`
//! (`ClientSocksSettings`) argument rules.

/// SOCKS cvar defaults (archive/latch flags).
pub const SOCKS_CVAR_DEFAULTS: [(&str, &str); 5] = [
    ("net_socksEnabled", "0"),
    ("net_socksServer", ""),
    ("net_socksPort", "1080"),
    ("net_socksUsername", ""),
    ("net_socksPassword", ""),
];

/// Whether SOCKS is enabled.
pub fn socks_enabled(integer_value: i64) -> bool {
    integer_value != 0
}

/// SOCKS connection arguments.
#[derive(Clone, Debug, PartialEq)]
pub struct SocksConnection {
    pub server: String,
    pub port: i64,
    pub username: String,
    pub password: String,
}

/// Assemble the connection from setting values.
///
/// The port is masked to 16 bits; disabled settings return `None`.
pub fn socks_connection(
    enabled: Option<i64>,
    server: &str,
    port: Option<i64>,
    username: &str,
    password: &str,
) -> Option<SocksConnection> {
    if !socks_enabled(enabled.unwrap_or(0)) {
        return None;
    }
    Some(SocksConnection {
        server: server.to_string(),
        port: port.unwrap_or(1080) & 65535,
        username: username.to_string(),
        password: password.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults() {
        assert_eq!(SOCKS_CVAR_DEFAULTS.len(), 5);
        assert_eq!(SOCKS_CVAR_DEFAULTS[2], ("net_socksPort", "1080"));
    }

    #[test]
    fn disabled_returns_none() {
        assert_eq!(socks_connection(None, "s", None, "u", "p"), None);
        assert_eq!(socks_connection(Some(0), "s", None, "u", "p"), None);
    }

    #[test]
    fn assembles_connection() {
        let connection = socks_connection(Some(1), "proxy", Some(1080), "me", "pw").unwrap();
        assert_eq!(connection.server, "proxy");
        assert_eq!(connection.port, 1080);
        assert_eq!(connection.username, "me");
    }

    #[test]
    fn port_masks_to_16_bits() {
        let connection = socks_connection(Some(1), "proxy", Some(65536 + 80), "me", "pw").unwrap();
        assert_eq!(connection.port, 80);
        let connection = socks_connection(Some(1), "proxy", None, "me", "").unwrap();
        assert_eq!(connection.port, 1080);
    }
}
