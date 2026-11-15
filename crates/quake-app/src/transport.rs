// SPDX-License-Identifier: GPL-2.0-or-later
//! Unified transport endpoint and application transport selection.
//! Port of `src/network/unified/` (qts:// URI subset) and
//! `src/app/bootstrap/network/transport.ts` (selection, family gate,
//! IPX remote parsing, address resolution).

use std::fmt;
use std::sync::{Arc, Mutex};

use quake_network::endpoint::{resolve_address, NetworkAddress};
use quake_network::packet_queue::ReceiveEvent;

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

/// `ApplicationNetworkTransport` (`transport.ts`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ApplicationTransportKind {
    Udp,
    IpxDosbox { relay: String },
    IpxNative,
}

/// `ApplicationNetworkFamily` (`transport.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApplicationFamily {
    Q1,
    Qw,
    Q2,
    Q3,
}

/// `checkFamily` (`transport.ts`): QuakeWorld uses UDP only.
pub fn check_family(selection: &ApplicationTransportKind, family: ApplicationFamily) -> Result<(), String> {
    if *selection != ApplicationTransportKind::Udp && family == ApplicationFamily::Qw {
        return Err("QuakeWorld uses UDP; IPX is not a QuakeWorld transport".to_string());
    }
    Ok(())
}

fn hex_byte(value: &str) -> Result<u8, String> {
    u8::from_str_radix(value, 16).map_err(|_| "IPX address must be NETWORK.NODE[:SOCKET] with 8 and 12 hexadecimal digits".to_string())
}

/// `parseIpxRemote` (`transport.ts`): `NETWORK.NODE[:SOCKET]`, 8 and 12
/// hexadecimal digits. Returns the IPX network address.
pub fn parse_ipx_remote(text: &str, default_port: u32) -> Result<NetworkAddress, String> {
    let stripped = text.strip_prefix("ipx:").unwrap_or(text);
    // TS regex `^(?:ipx:)?([0-9a-fA-F]{8})[.:]([0-9a-fA-F]{12})(?::([0-9]+))?$`:
    // the first '.' or ':' ends the 8-digit network; a second ':' ends
    // the 12-digit node and starts the decimal socket.
    let sep_index = match (stripped.find('.'), stripped.find(':')) {
        (Some(dot), Some(colon)) => dot.min(colon),
        (Some(dot), None) => dot,
        (None, Some(colon)) => colon,
        (None, None) => {
            return Err("IPX address must be NETWORK.NODE[:SOCKET] with 8 and 12 hexadecimal digits".to_string());
        }
    };
    let network = &stripped[..sep_index];
    let rest = &stripped[sep_index + 1..];
    let (node, socket) = match rest.split_once(':') {
        Some((node, socket)) => {
            if socket.is_empty() || !socket.bytes().all(|b| b.is_ascii_digit()) {
                return Err("IPX address must be NETWORK.NODE[:SOCKET] with 8 and 12 hexadecimal digits".to_string());
            }
            (node, Some(socket.parse::<u32>().map_err(|_| "Invalid IPX socket".to_string())?))
        }
        None => (rest, None),
    };
    if network.len() != 8 || node.len() != 12 || !network.chars().all(|c| c.is_ascii_hexdigit()) || !node.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err("IPX address must be NETWORK.NODE[:SOCKET] with 8 and 12 hexadecimal digits".to_string());
    }
    let network_id = u32::from_str_radix(network, 16).map_err(|_| "Invalid IPX network".to_string())?;
    let node_bytes: [u8; 6] = [
        hex_byte(&node[0..2])?,
        hex_byte(&node[2..4])?,
        hex_byte(&node[4..6])?,
        hex_byte(&node[6..8])?,
        hex_byte(&node[8..10])?,
        hex_byte(&node[10..12])?,
    ];
    let port = socket.unwrap_or(default_port);
    if port > u16::MAX as u32 {
        return Err("Invalid IPX socket".to_string());
    }
    Ok(NetworkAddress::Ipx {
        network: network_id,
        node: node_bytes,
        port: port as u16,
    })
}

/// `resolveApplicationAddress` (`transport.ts`): UDP resolves via the
/// network endpoint resolver (Q3 prefers IPv4); IPX parses directly.
pub fn resolve_application_address(
    text: &str,
    default_port: u32,
    selection: &ApplicationTransportKind,
    family: ApplicationFamily,
) -> Result<NetworkAddress, String> {
    check_family(selection, family)?;
    match selection {
        ApplicationTransportKind::Udp => {
            let preference = if family == ApplicationFamily::Q3 { 4 } else { 0 };
            resolve_address(text, default_port, preference).map_err(|error| error.to_string())
        }
        _ => parse_ipx_remote(text, default_port),
    }
}

/// In-process datagram transport for unified loopback tests and local
/// seats: one shared queue routes datagrams by loopback address id, so a
/// server and client endpoint exchange real datagrams without sockets.
#[derive(Clone, Debug, Default)]
pub struct LoopbackTransport {
    id: String,
    queue: Arc<Mutex<Vec<(String, String, Vec<u8>)>>>,
}

impl LoopbackTransport {
    pub fn new(id: impl Into<String>, queue: Arc<Mutex<Vec<(String, String, Vec<u8>)>>>) -> Self {
        Self {
            id: id.into(),
            queue,
        }
    }

    pub fn paired(first: &str, second: &str) -> (Self, Self) {
        let queue = Arc::new(Mutex::new(Vec::new()));
        (
            Self::new(first, queue.clone()),
            Self::new(second, queue),
        )
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn max_datagram_bytes(&self) -> usize {
        65507
    }

    pub fn send(&self, to: &str, payload: &[u8]) -> Result<(), String> {
        self.queue
            .lock()
            .unwrap()
            .push((self.id.clone(), to.to_string(), payload.to_vec()));
        Ok(())
    }

    pub fn poll(&self) -> Option<ReceiveEvent> {
        let mut queue = self.queue.lock().unwrap();
        let index = queue.iter().position(|(_, to, _)| to == &self.id)?;
        let (from, _, payload) = queue.remove(index);
        Some(ReceiveEvent::Packet {
            from: NetworkAddress::Loopback { id: from },
            payload,
            received_at: 0,
        })
    }

    pub fn poll_all(&self) -> Vec<ReceiveEvent> {
        let mut out = Vec::new();
        while let Some(event) = self.poll() {
            out.push(event);
        }
        out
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

    #[test]
    fn family_gate_rejects_qw_ipx() {
        assert!(check_family(&ApplicationTransportKind::Udp, ApplicationFamily::Qw).is_ok());
        assert!(check_family(&ApplicationTransportKind::IpxNative, ApplicationFamily::Qw).is_err());
        assert!(check_family(&ApplicationTransportKind::IpxNative, ApplicationFamily::Q1).is_ok());
    }

    #[test]
    fn parses_ipx_remote_with_socket_and_default() {
        let address = parse_ipx_remote("ipx:00000001.001122334455:1000", 27960).unwrap();
        assert_eq!(
            address,
            NetworkAddress::Ipx {
                network: 1,
                node: [0x00, 0x11, 0x22, 0x33, 0x44, 0x55],
                port: 1000,
            }
        );
        let without_socket = parse_ipx_remote("00000001:001122334455", 27960).unwrap();
        match without_socket {
            NetworkAddress::Ipx { port, .. } => assert_eq!(port, 27960),
            other => panic!("unexpected {other:?}"),
        }
        assert!(parse_ipx_remote("not-an-address", 27960).is_err());
    }

    #[test]
    fn resolves_loopback_literal() {
        let address = resolve_application_address("127.0.0.1:27960", 27960, &ApplicationTransportKind::Udp, ApplicationFamily::Q2).unwrap();
        assert_eq!(
            address,
            NetworkAddress::Ipv4 {
                host: [127, 0, 0, 1],
                port: 27960,
            }
        );
    }

    #[test]
    fn loopback_pair_routes_by_id() {
        let (first, second) = LoopbackTransport::paired("server", "client");
        second.send("server", b"hello").unwrap();
        let received = first.poll().expect("server receives");
        match received {
            ReceiveEvent::Packet { from, payload, .. } => {
                assert_eq!(from, NetworkAddress::Loopback { id: "client".to_string() });
                assert_eq!(payload, b"hello");
            }
            other => panic!("unexpected {other:?}"),
        }
        assert!(first.poll().is_none());
        first.send("client", b"world").unwrap();
        assert_eq!(second.poll_all().len(), 1);
    }
}
