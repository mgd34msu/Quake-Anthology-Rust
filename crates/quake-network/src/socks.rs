// SPDX-License-Identifier: GPL-2.0-or-later
//! SOCKS5 UDP relay framing.
//! Port of the pure byte framing in `src/network/common/socks.ts`
//! (`socksDatagram`/`readSocksDatagram` plus the `SocksAssociation.open`
//! handshake byte builders/validators). The async TCP control socket is
//! not ported.

use crate::endpoint::NetworkAddress;

/// SOCKS protocol/credential errors.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SocksError {
    /// `credentialBytes` length guard (255).
    CredentialTooLong,
    /// `credentialBytes` NUL or non-byte char.
    CredentialInvalidByte,
    /// Authentication method reply rejected.
    MethodRejected,
    /// Username/password reply not `[1, 0]`.
    AuthFailed,
    /// UDP-associate reply header not `[5, 0, 0, ...]`.
    AssociationRejected,
    /// Relay address type not IPv4.
    RelayNotIpv4,
    /// Relay port zero.
    RelayPortZero,
}

impl std::fmt::Display for SocksError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::CredentialTooLong => write!(f, "SOCKS credential exceeds 255 bytes"),
            Self::CredentialInvalidByte => {
                write!(f, "SOCKS credentials require non-NUL source bytes")
            }
            Self::MethodRejected => write!(f, "SOCKS authentication method rejected"),
            Self::AuthFailed => write!(f, "SOCKS authentication failed"),
            Self::AssociationRejected => write!(f, "SOCKS UDP association rejected"),
            Self::RelayNotIpv4 => write!(f, "SOCKS relay address is not IPv4"),
            Self::RelayPortZero => write!(f, "SOCKS relay port is zero"),
        }
    }
}

impl std::error::Error for SocksError {}

/// `credentialBytes`: UTF-16 length guard, then byte-per-char (Latin-1 range).
pub fn credential_bytes(text: &str) -> Result<Vec<u8>, SocksError> {
    if text.encode_utf16().count() > 255 {
        return Err(SocksError::CredentialTooLong);
    }
    let mut bytes = Vec::with_capacity(text.len());
    for ch in text.chars() {
        let value = ch as u32;
        if value == 0 || value > 255 {
            return Err(SocksError::CredentialInvalidByte);
        }
        bytes.push(value as u8);
    }
    Ok(bytes)
}

/// `socksDatagram`: `[0, 0, 0, 1, host(4), portBE(2), payload]`.
pub fn socks_datagram(to: &NetworkAddress, payload: &[u8]) -> Option<Vec<u8>> {
    let (host, port) = match to {
        NetworkAddress::Ipv4 { host, port } => (*host, *port),
        _ => return None,
    };
    let mut bytes = vec![0u8; payload.len() + 10];
    bytes[3] = 1;
    bytes[4..8].copy_from_slice(&host);
    bytes[8..10].copy_from_slice(&port.to_be_bytes());
    bytes[10..].copy_from_slice(payload);
    Some(bytes)
}

/// `readSocksDatagram`; `None` on any malformed header.
pub fn read_socks_datagram(bytes: &[u8]) -> Option<(NetworkAddress, Vec<u8>)> {
    if bytes.len() < 10 || bytes[0] != 0 || bytes[1] != 0 || bytes[2] != 0 || bytes[3] != 1 {
        return None;
    }
    let from = NetworkAddress::Ipv4 {
        host: [bytes[4], bytes[5], bytes[6], bytes[7]],
        port: u16::from_be_bytes([bytes[8], bytes[9]]),
    };
    Some((from, bytes[10..].to_vec()))
}

/// Transport poll relay predicate (packet from the SOCKS relay address).
pub fn is_socks_relay(from: &NetworkAddress, relay: &NetworkAddress) -> bool {
    match (from, relay) {
        (
            NetworkAddress::Ipv4 {
                host: from_host,
                port: from_port,
            },
            NetworkAddress::Ipv4 {
                host: relay_host,
                port: relay_port,
            },
        ) => from_host == relay_host && from_port == relay_port,
        _ => false,
    }
}

/// Greeting: RFC 1928 no-auth (`[5, 1, 0]`) or username/password (`[5, 2, 0, 2]`).
pub fn greeting(authenticated: bool) -> Vec<u8> {
    if authenticated {
        vec![5, 2, 0, 2]
    } else {
        vec![5, 1, 0]
    }
}

/// Validates the method reply; `authenticated` gates the `0x02` method.
pub fn validate_method_reply(reply: &[u8], authenticated: bool) -> Result<(), SocksError> {
    if reply.len() < 2 || reply[0] != 5 || (reply[1] != 0 && (reply[1] != 2 || !authenticated)) {
        return Err(SocksError::MethodRejected);
    }
    Ok(())
}

/// Username/password request `[1, ulen, user, plen, pass]`.
pub fn auth_request(username: &[u8], password: &[u8]) -> Vec<u8> {
    let mut request = vec![0u8; 3 + username.len() + password.len()];
    request[0] = 1;
    request[1] = username.len() as u8;
    request[2..2 + username.len()].copy_from_slice(username);
    request[2 + username.len()] = password.len() as u8;
    request[3 + username.len()..].copy_from_slice(password);
    request
}

/// Validates the auth reply (`[1, 0]`).
pub fn validate_auth_reply(reply: &[u8]) -> Result<(), SocksError> {
    if reply.len() < 2 || reply[0] != 1 || reply[1] != 0 {
        return Err(SocksError::AuthFailed);
    }
    Ok(())
}

/// UDP-associate request for the local data port.
pub fn associate_request(local_port: u16) -> Vec<u8> {
    let mut request = vec![5u8, 3, 0, 1, 0, 0, 0, 0, 0, 0];
    request[8..10].copy_from_slice(&local_port.to_be_bytes());
    request
}

/// Validates the associate header (`[5, 0, 0, 1]`).
pub fn validate_associate_header(header: &[u8]) -> Result<(), SocksError> {
    if header.len() < 4 || header[0] != 5 || header[1] != 0 || header[2] != 0 {
        return Err(SocksError::AssociationRejected);
    }
    if header[3] != 1 {
        return Err(SocksError::RelayNotIpv4);
    }
    Ok(())
}

/// Parses the relay BND.ADDR/PORT following a valid header.
pub fn parse_relay(reply: &[u8]) -> Result<NetworkAddress, SocksError> {
    if reply.len() < 6 {
        return Err(SocksError::AssociationRejected);
    }
    let port = u16::from_be_bytes([reply[4], reply[5]]);
    if port == 0 {
        return Err(SocksError::RelayPortZero);
    }
    Ok(NetworkAddress::Ipv4 {
        host: [reply[0], reply[1], reply[2], reply[3]],
        port,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn host() -> NetworkAddress {
        NetworkAddress::Ipv4 {
            host: [192, 168, 0, 5],
            port: 27910,
        }
    }

    fn unhex(text: &str) -> Vec<u8> {
        (0..text.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
            .collect()
    }

    #[test]
    fn datagram_frames_byte_exact() {
        assert_eq!(
            socks_datagram(&host(), &[0xde, 0xad]).unwrap(),
            unhex("00000001c0a800056d06dead")
        );
        assert_eq!(
            socks_datagram(&host(), &[]).unwrap(),
            unhex("00000001c0a800056d06")
        );
        assert_eq!(
            socks_datagram(
                &NetworkAddress::Ipx {
                    network: 0,
                    node: [0; 6],
                    port: 1
                },
                &[1]
            ),
            None
        );
    }

    #[test]
    fn datagrams_decode_back() {
        let framed = socks_datagram(
            &NetworkAddress::Ipv4 {
                host: [10, 1, 2, 3],
                port: 1234,
            },
            &[7, 8, 9],
        )
        .unwrap();
        assert_eq!(
            read_socks_datagram(&framed),
            Some((
                NetworkAddress::Ipv4 {
                    host: [10, 1, 2, 3],
                    port: 1234
                },
                vec![7, 8, 9]
            ))
        );
        assert_eq!(
            read_socks_datagram(&unhex("00000001cb0071073039")),
            Some((
                NetworkAddress::Ipv4 {
                    host: [203, 0, 113, 7],
                    port: 12345
                },
                vec![]
            ))
        );
    }

    #[test]
    fn malformed_datagrams_rejected() {
        assert_eq!(read_socks_datagram(&unhex("0000010102")), None);
        assert_eq!(read_socks_datagram(&unhex("00000003010203040001")), None);
        assert_eq!(read_socks_datagram(&unhex("0909090901020304000105")), None);
    }

    #[test]
    fn credentials_validate() {
        assert_eq!(credential_bytes("user"), Ok(vec![117, 115, 101, 114]));
        assert_eq!(
            credential_bytes("p\u{00e9}ss"),
            Ok(vec![112, 233, 115, 115])
        );
        assert_eq!(
            credential_bytes("a\0b"),
            Err(SocksError::CredentialInvalidByte)
        );
        assert_eq!(
            credential_bytes("Ā"),
            Err(SocksError::CredentialInvalidByte)
        );
        assert_eq!(
            credential_bytes(&"x".repeat(256)),
            Err(SocksError::CredentialTooLong)
        );
        assert_eq!(credential_bytes(""), Ok(vec![]));
    }

    #[test]
    fn handshake_builders_are_byte_exact() {
        assert_eq!(greeting(false), vec![5, 1, 0]);
        assert_eq!(greeting(true), vec![5, 2, 0, 2]);
        assert_eq!(
            auth_request(b"u1", b"p1"),
            vec![1, 2, b'u', b'1', 2, b'p', b'1']
        );
        assert_eq!(associate_request(27910), unhex("05030001000000006d06"));
    }

    #[test]
    fn handshake_replies_validate() {
        assert_eq!(validate_method_reply(&[5, 0], false), Ok(()));
        assert_eq!(validate_method_reply(&[5, 2], true), Ok(()));
        assert_eq!(
            validate_method_reply(&[5, 2], false),
            Err(SocksError::MethodRejected)
        );
        assert_eq!(
            validate_method_reply(&[4, 0], true),
            Err(SocksError::MethodRejected)
        );
        assert_eq!(validate_auth_reply(&[1, 0]), Ok(()));
        assert_eq!(validate_auth_reply(&[1, 1]), Err(SocksError::AuthFailed));
        assert_eq!(validate_associate_header(&[5, 0, 0, 1]), Ok(()));
        assert_eq!(
            validate_associate_header(&[5, 1, 0, 1]),
            Err(SocksError::AssociationRejected)
        );
        assert_eq!(
            validate_associate_header(&[5, 0, 0, 3]),
            Err(SocksError::RelayNotIpv4)
        );
        assert_eq!(
            parse_relay(&[203, 0, 113, 7, 0x6d, 0x06]),
            Ok(NetworkAddress::Ipv4 {
                host: [203, 0, 113, 7],
                port: 27910,
            })
        );
        assert_eq!(
            parse_relay(&[203, 0, 113, 7, 0, 0]),
            Err(SocksError::RelayPortZero)
        );
    }

    #[test]
    fn relay_match_predicate() {
        let relay = host();
        assert!(is_socks_relay(&host(), &relay));
        assert!(!is_socks_relay(
            &NetworkAddress::Ipv4 {
                host: [192, 168, 0, 5],
                port: 27911
            },
            &relay
        ));
        assert!(!is_socks_relay(
            &NetworkAddress::Ipv4 {
                host: [192, 168, 0, 6],
                port: 27910
            },
            &relay
        ));
        assert!(!is_socks_relay(
            &NetworkAddress::Ipx {
                network: 0,
                node: [0; 6],
                port: 27910
            },
            &relay
        ));
    }
}
