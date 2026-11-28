// SPDX-License-Identifier: GPL-2.0-or-later
//! Network endpoint address model.
//! Port of `src/network/common/endpoint.ts`, including `resolveAddress`
//! as the blocking `resolve_address` (no async runtime in scope).

use std::net::{IpAddr, Ipv6Addr, ToSocketAddrs};

/// Endpoint errors mirroring the TS `RangeError` rejects.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EndpointError {
    /// `portNumber` bounds.
    InvalidPort,
    /// IPv4 octet outside 0..=255.
    InvalidOctet,
    /// `ipAddress` expected an IP literal.
    ExpectedIpLiteral,
    /// IPv4 dotted string malformed.
    InvalidIpv4Address,
    /// IPX network/node bounds.
    InvalidIpxAddress,
    /// `parseNetworkAddress` saw no usable record.
    InvalidNetworkRecord,
    /// `parseNetworkAddress` record has no port.
    MissingPort,
    /// `parseNetworkAddress` record fields did not match its kind.
    InvalidFields,
    /// `parseNetworkAddress` IPv6 record held a different family.
    Ipv6FamilyMismatch,
    /// `resolveAddress` port suffix is not `:digits`.
    InvalidAddressPort,
    /// `resolveAddress` family selection does not match the literal.
    AddressFamilyMismatch,
    /// `resolveAddress` saw an unclosed `[` IPv6 literal.
    UnclosedIpv6Address,
    /// `resolveAddress` DNS lookup found no usable address.
    LookupFailed,
    /// `resolveAddress` family hint is not 0, 4 or 6.
    InvalidFamily,
}

impl std::fmt::Display for EndpointError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidPort => write!(f, "Invalid network port"),
            Self::InvalidOctet => write!(f, "Invalid IPv4 octet"),
            Self::ExpectedIpLiteral => write!(f, "Expected an IP literal"),
            Self::InvalidIpv4Address => write!(f, "Invalid IPv4 address"),
            Self::InvalidIpxAddress => write!(f, "Invalid IPX address"),
            Self::InvalidNetworkRecord => write!(f, "Invalid network address record"),
            Self::MissingPort => write!(f, "Network address has no port"),
            Self::InvalidFields => write!(f, "Invalid network address fields"),
            Self::Ipv6FamilyMismatch => write!(f, "IPv6 record contains another address family"),
            Self::InvalidAddressPort => write!(f, "Invalid address port"),
            Self::AddressFamilyMismatch => {
                write!(f, "Address family does not match selection")
            }
            Self::UnclosedIpv6Address => write!(f, "Unclosed IPv6 address"),
            Self::LookupFailed => write!(f, "DNS lookup failed"),
            Self::InvalidFamily => write!(f, "Invalid address family"),
        }
    }
}

impl std::error::Error for EndpointError {}

/// Network destination (`endpoint.ts` `NetworkAddress`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NetworkAddress {
    Ipv4 {
        host: [u8; 4],
        port: u16,
    },
    Ipv6 {
        host: String,
        port: u16,
    },
    Loopback {
        id: String,
    },
    Ipx {
        network: u32,
        node: [u8; 6],
        port: u16,
    },
}

/// `portNumber`.
pub fn port_number(port: u32, allow_zero: bool) -> Result<u16, EndpointError> {
    let low = if allow_zero { 0 } else { 1 };
    if port < low || port > 65535 {
        return Err(EndpointError::InvalidPort);
    }
    Ok(port as u16)
}

/// `ipv4Address`.
pub fn ipv4_address(
    host: [u8; 4],
    port: u32,
    allow_zero: bool,
) -> Result<NetworkAddress, EndpointError> {
    Ok(NetworkAddress::Ipv4 {
        host,
        port: port_number(port, allow_zero)?,
    })
}

/// `ipAddress`: an IP literal, canonicalized like the URL normalization.
pub fn ip_address(
    host: &str,
    port: u32,
    allow_zero: bool,
) -> Result<NetworkAddress, EndpointError> {
    if host.contains(':') {
        let (literal, scope) = match host.split_once('%') {
            Some((literal, scope)) => (literal, Some(scope)),
            None => (host, None),
        };
        let addr: Ipv6Addr = literal
            .parse()
            .map_err(|_| EndpointError::ExpectedIpLiteral)?;
        let canonical = addr.to_string();
        let text = match scope {
            Some(scope) => format!("{canonical}%{scope}"),
            None => canonical,
        };
        return Ok(NetworkAddress::Ipv6 {
            host: text,
            port: port_number(port, allow_zero)?,
        });
    }
    let parts: Vec<&str> = host.split('.').collect();
    if parts.len() != 4 {
        return Err(EndpointError::ExpectedIpLiteral);
    }
    let mut octets = [0u8; 4];
    for (i, part) in parts.iter().enumerate() {
        if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
            return Err(EndpointError::InvalidIpv4Address);
        }
        let value: u32 = part.parse().map_err(|_| EndpointError::InvalidOctet)?;
        if value > 255 {
            return Err(EndpointError::InvalidOctet);
        }
        octets[i] = value as u8;
    }
    ipv4_address(octets, port, allow_zero)
}

/// `ipxAddress`.
pub fn ipx_address(
    network: u32,
    node: [u8; 6],
    port: u32,
) -> Result<NetworkAddress, EndpointError> {
    Ok(NetworkAddress::Ipx {
        network,
        node,
        port: port_number(port, false)?,
    })
}

/// `addressHost` for IP addresses; `None` for loopback/IPX.
impl NetworkAddress {
    pub fn ip_host(&self) -> Option<String> {
        match self {
            Self::Ipv4 { host, .. } => {
                Some(host.iter().map(u8::to_string).collect::<Vec<_>>().join("."))
            }
            Self::Ipv6 { host, .. } => Some(host.clone()),
            _ => None,
        }
    }

    pub fn is_ip(&self) -> bool {
        matches!(self, Self::Ipv4 { .. } | Self::Ipv6 { .. })
    }
}

/// `addressKey`.
/// `addressHost` in `network/common/endpoint.ts`.
pub fn address_host(address: &NetworkAddress) -> String {
    match address {
        NetworkAddress::Ipv4 { host, .. } => {
            host.iter().map(u8::to_string).collect::<Vec<_>>().join(".")
        }
        NetworkAddress::Ipv6 { host, .. } => host.clone(),
        NetworkAddress::Loopback { id } => id.clone(),
        NetworkAddress::Ipx { network, node, .. } => format!(
            "ipx:{network:08x}:{}",
            node.iter().map(|v| format!("{v:02x}")).collect::<String>()
        ),
    }
}

pub fn address_key(address: &NetworkAddress, include_port: bool) -> String {
    match address {
        NetworkAddress::Loopback { id } => format!("loopback:{id}"),
        NetworkAddress::Ipv4 { host, port } => {
            let dotted = host.iter().map(u8::to_string).collect::<Vec<_>>().join(".");
            if include_port {
                format!("{dotted}:{port}")
            } else {
                dotted
            }
        }
        NetworkAddress::Ipv6 { host, port } => {
            if include_port {
                format!("[{host}]:{port}")
            } else {
                format!("[{host}]")
            }
        }
        NetworkAddress::Ipx {
            network,
            node,
            port,
        } => {
            let hex: String = node.iter().map(|b| format!("{b:02x}")).collect();
            if include_port {
                format!("ipx:{network:08x}:{hex}:{port}")
            } else {
                format!("ipx:{network:08x}:{hex}")
            }
        }
    }
}

/// `sameAddress`.
pub fn same_address(left: &NetworkAddress, right: &NetworkAddress, include_port: bool) -> bool {
    match (left, right) {
        (NetworkAddress::Loopback { id: a }, NetworkAddress::Loopback { id: b }) => a == b,
        (
            NetworkAddress::Ipv4 { host: a, port: pa },
            NetworkAddress::Ipv4 { host: b, port: pb },
        ) => a == b && (!include_port || pa == pb),
        (
            NetworkAddress::Ipv6 { host: a, port: pa },
            NetworkAddress::Ipv6 { host: b, port: pb },
        ) => a == b && (!include_port || pa == pb),
        (
            NetworkAddress::Ipx {
                network: na,
                node: a,
                port: pa,
            },
            NetworkAddress::Ipx {
                network: nb,
                node: b,
                port: pb,
            },
        ) => na == nb && a == b && (!include_port || pa == pb),
        _ => false,
    }
}

/// Fields of a saved-config address record (`parseNetworkAddress` boundary).
pub struct NetworkAddressFields<'a> {
    pub kind: &'a str,
    pub port: Option<u32>,
    pub host_bytes: Option<&'a [u8]>,
    pub host_text: Option<&'a str>,
    pub node: Option<&'a [u8]>,
    pub network: Option<u32>,
    pub id: Option<&'a str>,
}

/// `parseNetworkAddress` over a typed record mirror.
pub fn parse_network_address(
    fields: &NetworkAddressFields<'_>,
) -> Result<NetworkAddress, EndpointError> {
    if fields.kind == "loopback" {
        if let Some(id) = fields.id {
            if !id.is_empty() {
                return Ok(NetworkAddress::Loopback { id: id.to_string() });
            }
        }
    }
    let Some(port) = fields.port else {
        return Err(EndpointError::MissingPort);
    };
    if fields.kind == "ipv6" {
        if let Some(host) = fields.host_text {
            let address = ip_address(host, port, false)?;
            return match address {
                NetworkAddress::Ipv6 { .. } => Ok(address),
                _ => Err(EndpointError::Ipv6FamilyMismatch),
            };
        }
    }
    if fields.kind == "ipv4" {
        if let Some(bytes) = fields.host_bytes {
            if bytes.len() == 4 {
                return ipv4_address([bytes[0], bytes[1], bytes[2], bytes[3]], port, false);
            }
        }
    }
    if fields.kind == "ipx" {
        if let (Some(bytes), Some(network)) = (fields.node, fields.network) {
            if bytes.len() == 6 {
                return ipx_address(
                    network,
                    [bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5]],
                    port,
                );
            }
        }
    }
    Err(EndpointError::InvalidFields)
}

/// Synchronous port of TS `resolveAddress` (async `node:dns/promises`
/// `lookup` there; this crate has no async runtime in scope, so the DNS
/// resolution blocks the caller). Text parsing, port/family validation
/// and the IP-literal fast path match the TS oracle: `[v6]` and
/// `host:port` spellings, `family` 0 (any), 4 or 6, and the literal
/// family check before falling back to DNS.
pub fn resolve_address(
    text: &str,
    default_port: u32,
    family: u8,
) -> Result<NetworkAddress, EndpointError> {
    if family != 0 && family != 4 && family != 6 {
        return Err(EndpointError::InvalidFamily);
    }
    let (mut host, mut port) = (text, default_port);
    if text.starts_with('[') {
        let end = text.find(']').ok_or(EndpointError::UnclosedIpv6Address)?;
        host = &text[1..end];
        let suffix = &text[end + 1..];
        if !suffix.is_empty() {
            let digits = suffix
                .strip_prefix(':')
                .ok_or(EndpointError::InvalidAddressPort)?;
            if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
                return Err(EndpointError::InvalidAddressPort);
            }
            port = digits
                .parse()
                .map_err(|_| EndpointError::InvalidAddressPort)?;
        }
    } else if text.matches(':').count() == 1 {
        let (h, p) = text
            .split_once(':')
            .ok_or(EndpointError::InvalidAddressPort)?;
        if p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()) {
            return Err(EndpointError::InvalidAddressPort);
        }
        host = h;
        port = p.parse().map_err(|_| EndpointError::InvalidAddressPort)?;
    }
    let port_u16 = port_number(port, false)?;
    if let Ok(literal) = ip_address(host, port, false) {
        if family != 0 {
            let literal_family = match literal {
                NetworkAddress::Ipv4 { .. } => 4u8,
                _ => 6u8,
            };
            if literal_family != family {
                return Err(EndpointError::AddressFamilyMismatch);
            }
        }
        return Ok(literal);
    }
    let resolved = (host, port_u16)
        .to_socket_addrs()
        .map_err(|_| EndpointError::LookupFailed)?;
    for addr in resolved {
        let matches =
            family == 0 || (family == 4 && addr.is_ipv4()) || (family == 6 && addr.is_ipv6());
        if !matches {
            continue;
        }
        return Ok(match addr.ip() {
            IpAddr::V4(ip) => NetworkAddress::Ipv4 {
                host: ip.octets(),
                port: addr.port(),
            },
            IpAddr::V6(ip) => NetworkAddress::Ipv6 {
                host: ip.to_string(),
                port: addr.port(),
            },
        });
    }
    Err(EndpointError::LookupFailed)
}

/// `isPrivateHost`.
pub fn is_private_host(hostname: &str) -> bool {
    let host = hostname
        .strip_prefix('[')
        .unwrap_or(hostname)
        .strip_suffix(']')
        .unwrap_or(hostname)
        .to_lowercase();
    if host == "localhost"
        || host.ends_with(".localhost")
        || host.ends_with(".local")
        || host.ends_with(".internal")
    {
        return true;
    }
    let v4: Vec<&str> = host.split('.').collect();
    if v4.len() == 4
        && v4
            .iter()
            .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
    {
        let a: u32 = v4[0].parse().unwrap_or(0);
        let b: u32 = v4[1].parse().unwrap_or(0);
        return a == 0
            || a == 10
            || a == 127
            || (a == 169 && b == 254)
            || (a == 172 && (16..=31).contains(&b))
            || (a == 192 && b == 168)
            || (a == 100 && (64..=127).contains(&b));
    }
    if host.contains(':') {
        return host == "::"
            || host == "::1"
            || (host.starts_with('f') && host[1..].starts_with(['c', 'd']))
            || (host.starts_with("fe") && host[2..].starts_with(['8', '9', 'a', 'b']))
            || host.starts_with("::ffff:");
    }
    false
}

/// `isPrivateNetworkAddress`.
pub fn is_private_network_address(address: &NetworkAddress) -> bool {
    match address {
        NetworkAddress::Loopback { .. } | NetworkAddress::Ipx { .. } => true,
        NetworkAddress::Ipv4 { host, .. } => {
            let dotted = host.iter().map(u8::to_string).collect::<Vec<_>>().join(".");
            is_private_host(&dotted)
        }
        NetworkAddress::Ipv6 { host, .. } => is_private_host(host),
    }
}
