// SPDX-License-Identifier: GPL-2.0-or-later
//! SOCKS5 UDP relay framing and TCP control.
//! Port of `src/network/common/socks.ts`: the pure byte framing
//! (`socksDatagram`/`readSocksDatagram`), the handshake byte
//! builders/validators, and `SocksAssociation` over a real
//! `std::net::TcpStream` (blocking port of the async `node:net` control
//! socket; the same 5-second negotiation deadline and 1024-byte control
//! cap apply).

use std::io::{Read, Write};
use std::net::{IpAddr, TcpStream, ToSocketAddrs};
use std::time::Duration;

use crate::endpoint::NetworkAddress;

/// Negotiation deadline (`socks.ts` 5000 ms timer; failure surfaces as a
/// read/write timeout on the control socket).
const NEGOTIATION_TIMEOUT: Duration = Duration::from_secs(5);
/// Bounded handshake replies (`socks.ts` `bytes.length > 1024` guard).
const CONTROL_RESPONSE_LIMIT: usize = 1024;

/// SOCKS5 server options (`socks.ts` `SocksOptions`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SocksOptions {
    pub server: String,
    pub port: u16,
    pub username: String,
    pub password: String,
}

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
    /// Server name empty or port zero.
    InvalidServer,
    /// `open` called twice on one association.
    AlreadyStarted,
    /// Negotiation exceeded the 5-second deadline.
    Timeout,
    /// Control connection failed or closed mid-handshake.
    ControlFailed,
    /// Control response exceeded the 1024-byte cap.
    ResponseTooLarge,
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
            Self::InvalidServer => write!(f, "SOCKS server and port are invalid"),
            Self::AlreadyStarted => write!(f, "SOCKS association has already started"),
            Self::Timeout => write!(f, "SOCKS negotiation timed out"),
            Self::ControlFailed => write!(f, "SOCKS control connection failed"),
            Self::ResponseTooLarge => write!(f, "SOCKS control response exceeds limit"),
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

/// Stateful SOCKS5 UDP association over an owned TCP control socket
/// (`socks.ts` `SocksAssociation`). The relay address lasts exactly as
/// long as the control socket: `close` (or any handshake failure) clears
/// it. Synchronous port of the async `node:net` socket; error values
/// deliberately avoid native messages, hostnames and credentials, as in
/// the TS error handler. One-shot: `open` may only be called once.
pub struct SocksAssociation {
    stream: Option<TcpStream>,
    relay: Option<NetworkAddress>,
    started: bool,
    failed: bool,
}

impl SocksAssociation {
    pub fn new() -> Self {
        Self {
            stream: None,
            relay: None,
            started: false,
            failed: false,
        }
    }

    /// Relay address while the control socket lives; `None` after
    /// `close` or any failure.
    pub fn relay(&self) -> Option<&NetworkAddress> {
        if self.failed {
            None
        } else {
            self.relay.as_ref()
        }
    }

    /// Negotiates the UDP association for `local_port` (the local UDP
    /// data port, as in `UdpTransport.connectSocks`).
    pub fn open(&mut self, options: &SocksOptions, local_port: u16) -> Result<(), SocksError> {
        if self.started {
            return Err(SocksError::AlreadyStarted);
        }
        self.started = true;
        let result = self.negotiate(options, local_port);
        if result.is_err() {
            self.close();
        }
        result
    }

    /// Ends the association; drops the control socket.
    pub fn close(&mut self) {
        self.failed = true;
        self.relay = None;
        self.stream = None;
    }

    fn negotiate(&mut self, options: &SocksOptions, local_port: u16) -> Result<(), SocksError> {
        if options.server.is_empty() || options.port == 0 {
            return Err(SocksError::InvalidServer);
        }
        let username = credential_bytes(&options.username)?;
        let password = credential_bytes(&options.password)?;
        let authenticated = !username.is_empty() || !password.is_empty();
        // TS connects the control socket with `family: 4`.
        let addresses: Vec<IpAddr> = (options.server.as_str(), options.port)
            .to_socket_addrs()
            .map_err(|_| SocksError::ControlFailed)?
            .map(|addr| addr.ip())
            .collect();
        let Some(ip) = addresses.iter().find(|ip| ip.is_ipv4()).copied() else {
            return Err(SocksError::ControlFailed);
        };
        let mut stream = TcpStream::connect_timeout(
            &std::net::SocketAddr::new(ip, options.port),
            NEGOTIATION_TIMEOUT,
        )
        .map_err(|err| control_err(err.kind()))?;
        stream
            .set_read_timeout(Some(NEGOTIATION_TIMEOUT))
            .map_err(|_| SocksError::ControlFailed)?;
        stream
            .set_write_timeout(Some(NEGOTIATION_TIMEOUT))
            .map_err(|_| SocksError::ControlFailed)?;
        // Read with the same bounded-buffer semantics as the TS handler:
        // leftover bytes stay buffered for the next read, and the running
        // total may not exceed 1024 bytes.
        let mut buffered: Vec<u8> = Vec::new();
        write_control(&mut stream, &greeting(authenticated))?;
        let method = read_control(&mut stream, &mut buffered, 2)?;
        validate_method_reply(&method, authenticated)?;
        if method[1] == 2 {
            write_control(&mut stream, &auth_request(&username, &password))?;
            let reply = read_control(&mut stream, &mut buffered, 2)?;
            validate_auth_reply(&reply)?;
        }
        write_control(&mut stream, &associate_request(local_port))?;
        let header = read_control(&mut stream, &mut buffered, 4)?;
        validate_associate_header(&header)?;
        let reply = read_control(&mut stream, &mut buffered, 6)?;
        let relay = parse_relay(&reply)?;
        // The association outlives the handshake without timeouts, as the
        // TS socket does (its failure detector is the socket lifecycle).
        let _ = stream.set_read_timeout(None);
        let _ = stream.set_write_timeout(None);
        self.stream = Some(stream);
        self.relay = Some(relay);
        Ok(())
    }
}

impl Default for SocksAssociation {
    fn default() -> Self {
        Self::new()
    }
}

fn control_err(kind: std::io::ErrorKind) -> SocksError {
    if kind == std::io::ErrorKind::TimedOut {
        SocksError::Timeout
    } else {
        SocksError::ControlFailed
    }
}

fn write_control(stream: &mut TcpStream, bytes: &[u8]) -> Result<(), SocksError> {
    stream
        .write_all(bytes)
        .map_err(|err| control_err(err.kind()))
}

fn read_control(
    stream: &mut TcpStream,
    buffered: &mut Vec<u8>,
    len: usize,
) -> Result<Vec<u8>, SocksError> {
    // Mirrors the TS `data` handler: every arrived chunk counts against
    // the 1024-byte cap before any reply byte is validated, so an
    // oversize blast surfaces as `ResponseTooLarge` even when its
    // first bytes would also fail validation. Reads use a large
    // chunk (the TS chunk is OS-sized), and after `len` bytes arrive
    // we drain whatever else has already arrived into `buffered` so a
    // single oversize write is seen whole, as one TS `data` event.
    let mut chunk = [0u8; 4096];
    while buffered.len() < len {
        let n = stream
            .read(&mut chunk)
            .map_err(|err| control_err(err.kind()))?;
        if n == 0 {
            return Err(SocksError::ControlFailed);
        }
        if buffered.len() + n > CONTROL_RESPONSE_LIMIT {
            return Err(SocksError::ResponseTooLarge);
        }
        buffered.extend_from_slice(&chunk[..n]);
    }
    // Drain already-arrived bytes non-blockingly; leftover stays
    // buffered for the next stage, as in the TS `this.bytes`.
    let _ = stream.set_nonblocking(true);
    loop {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                if buffered.len() + n > CONTROL_RESPONSE_LIMIT {
                    let _ = stream.set_nonblocking(false);
                    return Err(SocksError::ResponseTooLarge);
                }
                buffered.extend_from_slice(&chunk[..n]);
            }
            Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => break,
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => {
                let _ = stream.set_nonblocking(false);
                return Err(SocksError::ControlFailed);
            }
        }
    }
    let _ = stream.set_nonblocking(false);
    Ok(buffered.drain(..len).collect())
}
