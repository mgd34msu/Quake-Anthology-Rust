// SPDX-License-Identifier: GPL-2.0-or-later
//! Unified transport endpoint.
//! Port of `src/network/unified/` (qts:// URI subset).

use std::fmt;

/// A `qts://` endpoint: mixed-game traffic between endpoints.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnifiedEndpoint {
    pub host: String,
    pub port: u16,
    pub token: String,
}

impl UnifiedEndpoint {
    pub fn parse(uri: &str) -> Result<Self, String> {
        let rest = uri
            .strip_prefix("qts://")
            .ok_or("Unified URI must use qts://")?;
        let (host_port, token) = rest
            .rsplit_once('?')
            .map(|(h, t)| (h, Some(t)))
            .unwrap_or((rest, None));
        // `qts://host:port` — the token comes from the session, not the URI.
        if let Some((host, port)) = host_port.rsplit_once(':') {
            let port: u16 = port.parse().map_err(|_| "Invalid unified port")?;
            return Ok(Self {
                host: host.to_string(),
                port,
                token: token.unwrap_or("").to_string(),
            });
        }
        Err("Unified URI requires host:port".to_string())
    }
}

impl fmt::Display for UnifiedEndpoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "qts://{}:{}", self.host, self.port)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_host_port() {
        let endpoint = UnifiedEndpoint::parse("qts://127.0.0.1:27910").unwrap();
        assert_eq!(endpoint.host, "127.0.0.1");
        assert_eq!(endpoint.port, 27910);
        assert_eq!(endpoint.to_string(), "qts://127.0.0.1:27910");
    }

    #[test]
    fn rejects_wrong_scheme() {
        assert!(UnifiedEndpoint::parse("quic://host:1").is_err());
    }
}
