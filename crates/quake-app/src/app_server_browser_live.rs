// NEEDS-LIB-REGISTRATION: pub mod app_server_browser_live; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Server browser query execution live layer.
//! Port of `src/app/bootstrap/server-browser.ts`
//! (`StartupServerBrowser`, `browserAddress`, `browserSortOrders`)
//! over the network seams: per-protocol `ServerBrowser` cores
//! (`quake_network::common_kernels`), UDP broadcast transport
//! (`quake_network::transport`), HTTP master lists through
//! [`crate::app_startup_masterlist`], `ConfigStore` persistence
//! (`quake_core::settings_store`), and Q3 cache read/write
//! kernels (`crate::server_browser_cache`).
//!
//! HTTPS master lists stay the named TLS remainder (`std` has no
//! TLS client): the HTTP-list leg reuses
//! `fetch_server_master_list_with_skipped`, whose `https://`
//! failure reports TLS instead of a generic reach error.
//! KEX mDNS LAN discovery has no kernel in `quake-network`; the
//! host supplies it through the [`KexMdnsFactory`] seam and
//! reports found endpoints via
//! [`StartupServerBrowser::note_kex_endpoint`].
//!
//! The Q3 list surface also implements
//! `quake_network::q3_browser_view::Q3BrowserHost` (TS
//! `Q3BrowserHost`: `q3Core.request`/`requestResult`/
//! `releaseRequest` plus entry-status reads over the `q3Core`
//! getter), so `Q3BrowserView` can drive this browser directly.
//! Retained Q3 requests pass the TS `null` timeout (`Some(None)`
//! in the core: never expires under `expire_queries`).

use std::collections::HashMap;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use quake_core::settings_store::ConfigStore;
use quake_network::common_kernels::{
    BrowserEntry, DiscoveryRequestKind, DiscoveryRequestResult, DiscoverySource, DiscoveryWire,
    PacketSender, ServerBrowser, ServerStatus, StatusPlayer,
};
use quake_network::endpoint::{address_host, address_key, resolve_address, NetworkAddress};
use quake_network::kex_discovery::{kex_discovery_query, read_kex_discovery};
use quake_network::packet_queue::ReceiveEvent;
use quake_network::q1_discovery::{
    net_quake_discovery_query, quake_world_discovery_query, read_net_quake_discovery,
    read_quake_world_discovery,
};
use quake_network::q2_connectionless::{read_q2_master_reply, read_q2_status};
use quake_network::q2_q3::{q2_out_of_band, read_q2_out_of_band};
use quake_network::q3_browser_view::{
    DiscoveryResult, Q3BrowserCacheList, Q3BrowserCacheRow, Q3BrowserCacheView, Q3BrowserListState,
};
use quake_network::q3_discovery::{
    decode_q3_master_packet, decode_q3_server_status, q3_discovery_wire, Ipv4Address,
    ServerStatusView,
};
use quake_network::transport::{network_to_socket, UdpTransport, UNIFIED_DATAGRAM_LIMITS};

use crate::app_startup_masterlist::fetch_server_master_list_with_skipped;
use crate::server_browser_addresses::{
    direct_server_text, read_direct_servers, DirectServerAddress, MAXIMUM_DIRECT_SERVERS,
};
use crate::server_browser_cache::{
    read_q3_browser_cache, write_q3_browser_cache, BrowserEntry as CacheEntry, BrowserPlayer,
    BrowserStatus as CacheStatus,
};

/// Browser protocols (`BrowserProtocol` in `server-browser.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BrowserProtocol {
    Q1,
    Qw,
    Q2,
    Q3,
}

impl BrowserProtocol {
    pub fn name(self) -> &'static str {
        match self {
            BrowserProtocol::Q1 => "q1",
            BrowserProtocol::Qw => "qw",
            BrowserProtocol::Q2 => "q2",
            BrowserProtocol::Q3 => "q3",
        }
    }

    /// Default server port (`ports` in `server-browser.ts`).
    pub fn port(self) -> u32 {
        match self {
            BrowserProtocol::Q1 => 26000,
            BrowserProtocol::Qw => 27500,
            BrowserProtocol::Q2 => 27910,
            BrowserProtocol::Q3 => 27960,
        }
    }

    pub fn from_name(text: &str) -> Option<Self> {
        match text {
            "q1" => Some(BrowserProtocol::Q1),
            "qw" => Some(BrowserProtocol::Qw),
            "q2" => Some(BrowserProtocol::Q2),
            "q3" => Some(BrowserProtocol::Q3),
            _ => None,
        }
    }
}

/// Sort orders (`BrowserSortOrder` in `server-browser.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrowserSortOrder {
    PingLow,
    PingHigh,
    NameAz,
    NameZa,
    MapAz,
    MapZa,
    PlayersMost,
    PlayersFewest,
}

impl BrowserSortOrder {
    pub fn name(self) -> &'static str {
        match self {
            BrowserSortOrder::PingLow => "ping-low",
            BrowserSortOrder::PingHigh => "ping-high",
            BrowserSortOrder::NameAz => "name-az",
            BrowserSortOrder::NameZa => "name-za",
            BrowserSortOrder::MapAz => "map-az",
            BrowserSortOrder::MapZa => "map-za",
            BrowserSortOrder::PlayersMost => "players-most",
            BrowserSortOrder::PlayersFewest => "players-fewest",
        }
    }

    /// Menu label (`browserSortOrders[].label` in
    /// `server-browser.ts`).
    pub fn label(self) -> &'static str {
        match self {
            BrowserSortOrder::PingLow => "Ping: lowest first",
            BrowserSortOrder::PingHigh => "Ping: highest first",
            BrowserSortOrder::NameAz => "Name: A to Z",
            BrowserSortOrder::NameZa => "Name: Z to A",
            BrowserSortOrder::MapAz => "Map: A to Z",
            BrowserSortOrder::MapZa => "Map: Z to A",
            BrowserSortOrder::PlayersMost => "Players: most first",
            BrowserSortOrder::PlayersFewest => "Players: fewest first",
        }
    }

    pub fn from_name(text: &str) -> Option<Self> {
        Some(match text {
            "ping-low" => BrowserSortOrder::PingLow,
            "ping-high" => BrowserSortOrder::PingHigh,
            "name-az" => BrowserSortOrder::NameAz,
            "name-za" => BrowserSortOrder::NameZa,
            "map-az" => BrowserSortOrder::MapAz,
            "map-za" => BrowserSortOrder::MapZa,
            "players-most" => BrowserSortOrder::PlayersMost,
            "players-fewest" => BrowserSortOrder::PlayersFewest,
            _ => return None,
        })
    }
}

/// Ordered sort list (`browserSortOrders` in `server-browser.ts`).
pub const BROWSER_SORT_ORDERS: [BrowserSortOrder; 8] = [
    BrowserSortOrder::PingLow,
    BrowserSortOrder::PingHigh,
    BrowserSortOrder::NameAz,
    BrowserSortOrder::NameZa,
    BrowserSortOrder::MapAz,
    BrowserSortOrder::MapZa,
    BrowserSortOrder::PlayersMost,
    BrowserSortOrder::PlayersFewest,
];

/// A selected server (`BrowserConnection` in `server-browser.ts`).
/// `q2_kex` carries the connectionless wire identity (`q2Protocol`
/// in TS: `{ kind: "q2-kex", version: 2023 }`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowserConnection {
    pub protocol: BrowserProtocol,
    pub remote: String,
    pub q2_kex: bool,
}

/// `browserAddress` in `server-browser.ts`: IPv6 literals are
/// bracketed; non-IP endpoints are rejected.
pub fn browser_address(address: &NetworkAddress) -> Result<String, String> {
    match address {
        NetworkAddress::Ipv4 { .. } => Ok(format!(
            "{}:{}",
            address_host(address),
            address_port(address)
        )),
        NetworkAddress::Ipv6 { .. } => Ok(format!(
            "[{}]:{}",
            address_host(address),
            address_port(address)
        )),
        _ => Err("Server requires an IP address".to_string()),
    }
}

fn address_port(address: &NetworkAddress) -> u16 {
    match address {
        NetworkAddress::Ipv4 { port, .. } | NetworkAddress::Ipv6 { port, .. } => *port,
        _ => 0,
    }
}

/// Source of inbound datagrams (`UdpTransport` in
/// `network/common/transport.ts`): the `poll`/`send` pair the
/// browser session drives. Production binds a broadcast
/// `UdpTransport`; hosts may inject a fake (which must also
/// implement [`PacketSender`] for the browser cores).
pub trait BrowserTransport: PacketSender {
    fn poll_event(&self) -> Option<ReceiveEvent>;
    fn close(&self);
}

/// `PacketSender` for the broadcast `UdpTransport` (`sender` in
/// the `StartupServerBrowser` constructor: IPv4/IPv6 only).
pub struct UdpBrowserTransport {
    transport: UdpTransport,
}

impl UdpBrowserTransport {
    pub fn bind_broadcast() -> Result<Self, String> {
        UdpTransport::bind_broadcast("0.0.0.0:0", UNIFIED_DATAGRAM_LIMITS)
            .map(|transport| UdpBrowserTransport { transport })
            .map_err(|error| error.to_string())
    }
}

impl PacketSender for UdpBrowserTransport {
    fn send(&self, to: &NetworkAddress, bytes: &[u8]) -> bool {
        if !matches!(
            to,
            NetworkAddress::Ipv4 { .. } | NetworkAddress::Ipv6 { .. }
        ) {
            return false;
        }
        match network_to_socket(to) {
            Some(socket) => self.transport.send(socket, bytes).is_ok(),
            None => false,
        }
    }
}

impl BrowserTransport for UdpBrowserTransport {
    fn poll_event(&self) -> Option<ReceiveEvent> {
        self.transport.poll()
    }

    fn close(&self) {
        self.transport.close();
    }
}

// ---------------------------------------------------------------------------
// Discovery wires (TS `netQuakeDiscoveryWire` /
// `quakeWorldDiscoveryWire` / `q2DiscoveryWire` / `q3DiscoveryWire`):
// query payloads ride the `quake-network` codec kernels; Q1/QW
// master queries are never issued by the browser (TS throws), so
// they stay empty here.
// ---------------------------------------------------------------------------

/// Per-protocol discovery wire (Sized; the browser cores take
/// `&impl DiscoveryWire`).
#[derive(Clone, Debug)]
pub enum ProtocolWire {
    NetQuake,
    QuakeWorld,
    Q2Classic,
    Q3 {
        keywords: Vec<String>,
        protocol: i64,
    },
}

impl DiscoveryWire for ProtocolWire {
    fn query(&self, kind: DiscoveryRequestKind, challenge: &str) -> Vec<u8> {
        match self {
            ProtocolWire::NetQuake => net_quake_discovery_query(),
            ProtocolWire::QuakeWorld => quake_world_discovery_query(),
            // The browser wraps `q2DiscoveryWire` (classic,
            // version 34) so every query, broadcasts included,
            // sends the `status` payload regardless of kind
            // (`StartupServerBrowser` constructor in TS).
            ProtocolWire::Q2Classic => q2_out_of_band("status"),
            ProtocolWire::Q3 { keywords, protocol } => {
                let kind = match kind {
                    DiscoveryRequestKind::Status => "status",
                    DiscoveryRequestKind::Info => "info",
                };
                q3_discovery_wire(Some(keywords), Some(*protocol))
                    .and_then(|wire| wire.query(kind, challenge))
                    .unwrap_or_default()
            }
        }
    }

    fn master_query(&self) -> Vec<u8> {
        match self {
            // Q1/QW master queries are never issued (TS throws).
            ProtocolWire::NetQuake | ProtocolWire::QuakeWorld => Vec::new(),
            // Bare `query` bytes outside OOB framing (donor master).
            ProtocolWire::Q2Classic => q2_master_query(),
            ProtocolWire::Q3 { keywords, protocol } => {
                q3_discovery_wire(Some(keywords), Some(*protocol))
                    .and_then(|wire| wire.master_query())
                    .unwrap_or_default()
            }
        }
    }

    fn heartbeat(&self, active: bool) -> Vec<u8> {
        match self {
            ProtocolWire::NetQuake | ProtocolWire::QuakeWorld => Vec::new(),
            ProtocolWire::Q2Classic => {
                if active {
                    q2_out_of_band("heartbeat\n")
                } else {
                    q2_out_of_band("shutdown")
                }
            }
            ProtocolWire::Q3 { keywords, protocol } => {
                q3_discovery_wire(Some(keywords), Some(*protocol))
                    .and_then(|wire| wire.heartbeat())
                    .unwrap_or_default()
            }
        }
    }
}

/// Bare Q2 master query bytes (donor master outside OOB framing).
pub fn q2_master_query() -> Vec<u8> {
    b"query".to_vec()
}

fn wire_for(protocol: BrowserProtocol) -> ProtocolWire {
    match protocol {
        BrowserProtocol::Q1 => ProtocolWire::NetQuake,
        BrowserProtocol::Qw => ProtocolWire::QuakeWorld,
        BrowserProtocol::Q2 => ProtocolWire::Q2Classic,
        BrowserProtocol::Q3 => ProtocolWire::Q3 {
            keywords: Vec::new(),
            protocol: 68,
        },
    }
}

// ---------------------------------------------------------------------------
// KEX mDNS seam (`KexMdns` in `network/q2/kex/discovery.ts`): the
// query/close handle; found endpoints are reported back through
// `note_kex_endpoint` by the host's receive pump.
// The wire codec below (domain/record/DnsReader + query/announce
// builders + `KexMdnsState::receive`) is the pure protocol half of
// that class; the host owns the UDP socket at 224.0.0.251:5353.
// ---------------------------------------------------------------------------

/// DNS-SD service (`service` in TS).
pub const KEX_MDNS_SERVICE: &str = "_game._udp.local";
/// DNS-SD instance (`instance` in TS).
pub const KEX_MDNS_INSTANCE: &str = "Quake II._game._udp.local";
/// mDNS multicast group (`multicast` in TS).
pub const KEX_MDNS_MULTICAST: [u8; 4] = [224, 0, 0, 251];
/// mDNS port (`5353` in `KexMdns.open`/`query`/`announce`).
pub const KEX_MDNS_PORT: u16 = 5353;
/// Announce TTL for live records (`120` in TS).
pub const KEX_MDNS_ANNOUNCE_TTL: u32 = 120;

/// One open KEX mDNS discovery (`KexMdns` in TS).
pub trait KexMdns {
    fn query(&mut self);
    fn close(&mut self);
}

/// KEX mDNS factory (host-owned mDNS socket).
pub trait KexMdnsFactory: Send + Sync {
    fn open(&self) -> Result<Box<dyn KexMdns>, String>;
}

/// `domain` in TS: length-prefixed labels plus root zero.
pub fn kex_mdns_domain(value: &str) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    for label in value.split('.') {
        let encoded = label.as_bytes();
        if encoded.is_empty() || encoded.len() > 63 {
            return Err("Invalid mDNS label".to_string());
        }
        bytes.push(encoded.len() as u8);
        bytes.extend_from_slice(encoded);
    }
    bytes.push(0);
    Ok(bytes)
}

/// `short` in TS: big-endian u16 pair.
pub fn kex_mdns_short(value: u32) -> [u8; 2] {
    [((value >> 8) & 0xff) as u8, (value & 0xff) as u8]
}

/// `record` in TS: one resource record (PTR uses class 1, others 0x8001).
pub fn kex_mdns_record(
    name: &str,
    record_type: u16,
    data: &[u8],
    ttl: u32,
) -> Result<Vec<u8>, String> {
    let mut out = kex_mdns_domain(name)?;
    out.extend_from_slice(&kex_mdns_short(record_type as u32));
    let class = if record_type == 12 { 1u32 } else { 0x8001u32 };
    out.extend_from_slice(&kex_mdns_short(class));
    out.extend_from_slice(&[0, 0]);
    out.extend_from_slice(&kex_mdns_short(ttl));
    out.extend_from_slice(&kex_mdns_short(data.len() as u32));
    out.extend_from_slice(data);
    Ok(out)
}

/// `announce` target: `hostname().replace(/[^A-Za-z0-9-]/g, "-").slice(0,63)` + `.local`.
pub fn kex_mdns_target(hostname: &str) -> String {
    let sanitized: String = hostname
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '-'
            }
        })
        .take(63)
        .collect();
    format!("{sanitized}.local")
}

/// `KexMdns.query` packet for the `_game._udp.local` PTR question.
pub fn kex_mdns_query_packet() -> Result<Vec<u8>, String> {
    let mut bytes = vec![0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0];
    bytes.extend_from_slice(&kex_mdns_domain(KEX_MDNS_SERVICE)?);
    bytes.extend_from_slice(&[0, 12, 0, 1]);
    Ok(bytes)
}

/// `KexMdns.announce` payload: PTR + SRV + TXT (+ A for each IPv4).
pub fn kex_mdns_announce_packet(
    advertised_port: u16,
    target: &str,
    ipv4: &[[u8; 4]],
    ttl: u32,
) -> Result<Vec<u8>, String> {
    let instance_data = kex_mdns_domain(KEX_MDNS_INSTANCE)?;
    let mut srv = vec![0, 0, 0, 0];
    srv.extend_from_slice(&kex_mdns_short(advertised_port as u32));
    srv.extend_from_slice(&kex_mdns_domain(target)?);
    let mut records: Vec<Vec<u8>> = vec![
        kex_mdns_record(KEX_MDNS_SERVICE, 12, &instance_data, ttl)?,
        kex_mdns_record(KEX_MDNS_INSTANCE, 33, &srv, ttl)?,
        kex_mdns_record(KEX_MDNS_INSTANCE, 16, &[0], ttl)?,
    ];
    for host in ipv4 {
        records.push(kex_mdns_record(target, 1, host, ttl)?);
    }
    let mut bytes = vec![0, 0, 0x84, 0, 0, 0];
    bytes.extend_from_slice(&kex_mdns_short(records.len() as u32));
    bytes.extend_from_slice(&[0, 0, 0, 0]);
    for record in records {
        bytes.extend_from_slice(&record);
    }
    Ok(bytes)
}

/// One parsed resource record (`DnsRecord` in TS).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KexDnsRecord {
    pub name: String,
    pub record_type: u16,
    pub start: usize,
    pub length: usize,
}

/// Parsed mDNS message (`DnsReader.read` in TS).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KexDnsMessage {
    pub question: bool,
    pub records: Vec<KexDnsRecord>,
}

/// `DnsReader` in TS: DNS name decoder with compression-pointer support.
#[derive(Clone, Debug)]
pub struct KexDnsReader<'a> {
    /// Datagram bytes (`bytes` in TS).
    pub bytes: &'a [u8],
    /// Read cursor (`position` in TS, starts at 12).
    pub position: usize,
}

impl<'a> KexDnsReader<'a> {
    /// `DnsReader` constructor: rejects packets outside 12..=9000 bytes.
    pub fn new(bytes: &'a [u8]) -> Result<Self, String> {
        if bytes.len() < 12 || bytes.len() > 9000 {
            return Err("Invalid mDNS packet".to_string());
        }
        Ok(KexDnsReader {
            bytes,
            position: 12,
        })
    }

    fn u16_at(&self, offset: usize) -> Result<u16, String> {
        let high = *self
            .bytes
            .get(offset)
            .ok_or_else(|| "Invalid mDNS packet".to_string())? as u16;
        let low = *self
            .bytes
            .get(offset + 1)
            .ok_or_else(|| "Invalid mDNS packet".to_string())? as u16;
        Ok((high << 8) | low)
    }

    /// `word` in TS: next big-endian u16.
    pub fn word(&mut self) -> Result<u16, String> {
        let value = self.u16_at(self.position)?;
        self.position += 2;
        Ok(value)
    }

    /// `name` in TS: decode a (possibly compressed) DNS name.
    /// `offset` defaults to the current position; `advance` moves
    /// the cursor past the on-wire name (not past a pointer target).
    pub fn name(&mut self, offset: Option<usize>, advance: bool) -> Result<String, String> {
        let mut offset = offset.unwrap_or(self.position);
        let mut labels: Vec<String> = Vec::new();
        let mut seen: std::collections::HashSet<usize> = std::collections::HashSet::new();
        let mut end: Option<usize> = None;
        loop {
            if seen.contains(&offset) || seen.len() >= 128 {
                return Err("Invalid mDNS compression".to_string());
            }
            seen.insert(offset);
            let size = *self
                .bytes
                .get(offset)
                .ok_or_else(|| "Truncated mDNS name".to_string())? as usize;
            offset += 1;
            if size == 0 {
                if advance {
                    self.position = end.unwrap_or(offset);
                }
                return Ok(labels.join("."));
            }
            if (size & 192) == 192 {
                let low = *self
                    .bytes
                    .get(offset)
                    .ok_or_else(|| "Truncated mDNS pointer".to_string())?
                    as usize;
                offset += 1;
                if end.is_none() {
                    end = Some(offset);
                }
                offset = ((size & 63) << 8) | low;
                continue;
            }
            if size > 63 || offset + size > self.bytes.len() {
                return Err("Invalid mDNS label".to_string());
            }
            let label = std::str::from_utf8(&self.bytes[offset..offset + size])
                .map_err(|_| "Invalid mDNS label".to_string())?
                .to_string();
            labels.push(label);
            offset += size;
        }
    }

    /// `read` in TS: questions + answer/additional records.
    pub fn read(&mut self) -> Result<KexDnsMessage, String> {
        let questions = self.u16_at(4)? as usize;
        let count =
            (self.u16_at(6)? as usize) + (self.u16_at(8)? as usize) + (self.u16_at(10)? as usize);
        if questions + count > 256 {
            return Err("Too many mDNS records".to_string());
        }
        let mut question = false;
        for _ in 0..questions {
            let name = self.name(None, true)?;
            let record_type = self.word()?;
            self.word()?;
            if name.to_ascii_lowercase() == KEX_MDNS_SERVICE
                && (record_type == 12 || record_type == 255)
            {
                question = true;
            }
        }
        let mut records = Vec::with_capacity(count);
        for _ in 0..count {
            let name = self.name(None, true)?;
            let record_type = self.word()?;
            self.word()?;
            self.position += 4;
            let length = self.word()? as usize;
            let start = self.position;
            self.position += length;
            if self.position > self.bytes.len() {
                return Err("Truncated mDNS record".to_string());
            }
            records.push(KexDnsRecord {
                name,
                record_type,
                start,
                length,
            });
        }
        Ok(KexDnsMessage { question, records })
    }
}

/// Stateful mDNS discovery (`KexMdns.endpoints`/`addresses` + `receive` in TS).
#[derive(Clone, Debug, Default)]
pub struct KexMdnsState {
    endpoints: HashMap<String, (String, u16)>,
    addresses: HashMap<String, NetworkAddress>,
}

impl KexMdnsState {
    pub fn new() -> Self {
        Self::default()
    }

    /// `receive` in TS: fold one datagram into the endpoint/address
    /// tables and return `(needs_announce, found)`. Malformed
    /// datagrams error (the host `message` handler swallows them).
    pub fn receive(&mut self, bytes: &[u8]) -> Result<(bool, Vec<NetworkAddress>), String> {
        let mut reader = KexDnsReader::new(bytes)?;
        let message = reader.read()?;
        let needs_announce = message.question;
        for entry in &message.records {
            if entry.record_type == 33
                && entry
                    .name
                    .to_ascii_lowercase()
                    .ends_with(&format!(".{KEX_MDNS_SERVICE}"))
                && entry.length >= 7
            {
                let port = reader.u16_at(entry.start + 4)?;
                let target = reader
                    .name(Some(entry.start + 6), false)?
                    .to_ascii_lowercase();
                if port != 0 && self.endpoints.len() < 256 {
                    self.endpoints.insert(entry.name.clone(), (target, port));
                }
            } else if entry.record_type == 1 && entry.length == 4 && self.addresses.len() < 256 {
                let octets = reader
                    .bytes
                    .get(entry.start..entry.start + 4)
                    .ok_or_else(|| "Truncated mDNS record".to_string())?;
                let dotted = octets
                    .iter()
                    .map(|b| b.to_string())
                    .collect::<Vec<_>>()
                    .join(".");
                if let Ok(address) = quake_network::endpoint::ip_address(&dotted, 5069, true) {
                    self.addresses
                        .insert(entry.name.to_ascii_lowercase(), address);
                }
            } else if entry.record_type == 28 && entry.length == 16 && self.addresses.len() < 256 {
                let raw = reader
                    .bytes
                    .get(entry.start..entry.start + 16)
                    .ok_or_else(|| "Truncated mDNS record".to_string())?;
                let parts: Vec<String> = (0..8)
                    .map(|index| {
                        let hi = raw[index * 2] as u16;
                        let lo = raw[index * 2 + 1] as u16;
                        format!("{:x}", (hi << 8) | lo)
                    })
                    .collect();
                if let Ok(address) =
                    quake_network::endpoint::ip_address(&parts.join(":"), 5069, true)
                {
                    self.addresses
                        .insert(entry.name.to_ascii_lowercase(), address);
                }
            }
        }
        let mut found = Vec::new();
        for (target, port) in self.endpoints.values() {
            if let Some(address) = self.addresses.get(target) {
                let resolved = match address {
                    NetworkAddress::Ipv4 { host, .. } => NetworkAddress::Ipv4 {
                        host: *host,
                        port: *port,
                    },
                    NetworkAddress::Ipv6 { host, .. } => NetworkAddress::Ipv6 {
                        host: host.clone(),
                        port: *port,
                    },
                    other => other.clone(),
                };
                found.push(resolved);
            }
        }
        Ok((needs_announce, found))
    }
}

/// Monotonic browser clock in milliseconds (`performance.now()`).
fn now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as i64)
        .unwrap_or(0)
}

/// TS `addressKey` identity (with port).
fn browser_key(address: &NetworkAddress) -> String {
    address_key(address, true)
}

/// Q3 browser list source (`Q3BrowserSource` in
/// `network/q3/browser-view.ts`: 0 lan, 1 secondary-master,
/// 2 master, 3 favorite).
pub fn q3_source(source: u8) -> Option<DiscoverySource> {
    match source {
        0 => Some(DiscoverySource::Lan),
        1 => Some(DiscoverySource::SecondaryMaster),
        2 => Some(DiscoverySource::Master),
        3 => Some(DiscoverySource::Favorite),
        _ => None,
    }
}

/// Q3 cache status (`server-browser-cache.ts`) to core status.
fn core_status(status: &CacheStatus) -> ServerStatus {
    ServerStatus {
        name: status.name.clone(),
        map: status.map.clone(),
        players: status.players,
        max_players: status.max_players,
        rules: status.rules.iter().cloned().collect(),
        player_details: status
            .player_details
            .iter()
            .map(|player| StatusPlayer {
                name: player.name.clone(),
                score: player.score,
                ping: player.ping,
            })
            .collect(),
        wire: "q3".to_string(),
    }
}

/// Core status to Q3 cache status.
fn cache_status(status: &ServerStatus) -> CacheStatus {
    CacheStatus {
        name: status.name.clone(),
        map: status.map.clone(),
        players: status.players,
        max_players: status.max_players,
        rules: status
            .rules
            .iter()
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect(),
        player_details: status
            .player_details
            .iter()
            .map(|player| BrowserPlayer {
                name: player.name.clone(),
                score: player.score,
                ping: player.ping,
            })
            .collect(),
    }
}

/// Q3 cache entry to core entry (sources split on `,`-joined
/// names in the cache table are space-joined rows of single names).
fn core_entry(entry: &CacheEntry) -> BrowserEntry {
    BrowserEntry {
        address: entry.address.clone(),
        sources: entry
            .sources
            .iter()
            .filter_map(|source| DiscoverySource::parse(source))
            .collect(),
        status: entry.status.as_ref().map(core_status),
        ping_ms: entry.ping_milliseconds.map(|ping| ping as i64),
        updated_at: entry.updated_at as i64,
    }
}

/// Core entry to Q3 cache entry.
fn cache_entry(entry: &BrowserEntry) -> CacheEntry {
    CacheEntry {
        address: entry.address.clone(),
        sources: entry
            .sources
            .iter()
            .map(|source| source.as_str().to_string())
            .collect(),
        status: entry.status.as_ref().map(cache_status),
        ping_milliseconds: entry.ping_ms.map(|ping| ping as f64),
        updated_at: entry.updated_at as f64,
    }
}

/// In-memory IPv4 address JSON for the direct-server list
/// (`{ version: 1, servers: [{ remote, address }] }`).
fn address_to_json(address: &NetworkAddress) -> serde_json::Value {
    match address {
        NetworkAddress::Ipv4 { host, port } => serde_json::json!({
            "kind": "ipv4",
            "host": host,
            "port": port,
        }),
        NetworkAddress::Ipv6 { host, port } => serde_json::json!({
            "kind": "ipv6",
            "host": host,
            "port": port,
        }),
        _ => serde_json::Value::Null,
    }
}

fn direct_list_json(servers: &[DirectServerAddress]) -> String {
    let rows: Vec<serde_json::Value> = servers
        .iter()
        .map(|server| {
            serde_json::json!({
                "remote": server.remote,
                "address": address_to_json(&server.address),
            })
        })
        .collect();
    format!("{}\n", serde_json::json!({ "version": 1, "servers": rows }))
}

/// Q3 master query state (`master` in `server-browser.ts`).
#[derive(Clone, Debug)]
struct Q3Master {
    source: u8,
    address: Option<NetworkAddress>,
    started_at: i64,
    received: bool,
}

/// Q2 UDP master state (`q2Master` in `server-browser.ts`).
#[derive(Clone, Debug)]
struct Q2Master {
    address: NetworkAddress,
    started_at: i64,
}

/// Row-rendering cache (`rowsCache` in `server-browser.ts`):
/// entries are replaced, never edited, so the fingerprint of the
/// source table validates the cached sort/filter output.
#[derive(Clone, Debug)]
struct RowsCache {
    protocol: BrowserProtocol,
    inputs: String,
    fingerprint: Vec<(String, i64, Option<i64>, usize, i64, i64)>,
    rows: Vec<BrowserEntry>,
}

/// Server browser session (`StartupServerBrowser` in
/// `server-browser.ts`): one `ServerBrowser` core per protocol,
/// saved-state restoration, query execution, and the Q3 list
/// surface. Writes are synchronous; the generation gate replaces
/// the TS `persist` promise chain (a write that runs after close
/// fails closed). `T` is the [`BrowserTransport`] (production:
/// [`UdpBrowserTransport`]; hosts inject fakes).
pub struct StartupServerBrowser<T: BrowserTransport = UdpBrowserTransport> {
    browsers: HashMap<BrowserProtocol, ServerBrowser>,
    direct_servers: HashMap<BrowserProtocol, Vec<DirectServerAddress>>,
    addresses: HashMap<BrowserProtocol, String>,
    master_addresses: HashMap<BrowserProtocol, String>,
    transport: T,
    config: ConfigStore,
    kex_factory: Option<Box<dyn KexMdnsFactory>>,
    kex: Option<Box<dyn KexMdns>>,
    pub protocol: BrowserProtocol,
    pub filter: String,
    pub favorites_only: bool,
    pub sort_order: BrowserSortOrder,
    pub hide_empty: bool,
    pub hide_full: bool,
    pub selected: Option<String>,
    pub status: String,
    generation: u64,
    closing: bool,
    closed: bool,
    list_generations: [u64; 4],
    list_snapshots: HashMap<u8, (u64, Vec<NetworkAddress>)>,
    list_resets: [u64; 4],
    master_epoch: u64,
    master: Option<Q3Master>,
    cached_view: Option<serde_json::Value>,
    q2_master: Option<Q2Master>,
    kex_queries: HashMap<String, i64>,
    // Insertion-ordered like the TS `Map` (`pendingStatus`):
    // re-queueing a key keeps its original position.
    pending_status: Vec<(String, (BrowserProtocol, NetworkAddress))>,
    rows_cache: Option<RowsCache>,
}

impl StartupServerBrowser<UdpBrowserTransport> {
    /// `open` in `server-browser.ts`: bind the broadcast
    /// transport, then restore favorites, master addresses,
    /// direct servers, and the Q3 cache, tolerating (and
    /// reporting) invalid saved slices without failing the open.
    pub fn open(config: &ConfigStore) -> Result<Self, String> {
        let transport = UdpBrowserTransport::bind_broadcast()?;
        Self::open_with_transport(config, transport, None)
    }
}

impl<T: BrowserTransport> StartupServerBrowser<T> {
    /// Open over a host-supplied transport and KEX factory.
    pub fn open_with_transport(
        config: &ConfigStore,
        transport: T,
        kex_factory: Option<Box<dyn KexMdnsFactory>>,
    ) -> Result<Self, String> {
        let mut browsers = HashMap::new();
        for protocol in [
            BrowserProtocol::Q1,
            BrowserProtocol::Qw,
            BrowserProtocol::Q2,
            BrowserProtocol::Q3,
        ] {
            browsers.insert(protocol, ServerBrowser::new());
        }
        let mut browser = StartupServerBrowser {
            browsers,
            direct_servers: HashMap::new(),
            addresses: HashMap::new(),
            master_addresses: HashMap::new(),
            transport,
            config: config.clone(),
            kex_factory,
            kex: None,
            protocol: BrowserProtocol::Q1,
            filter: String::new(),
            favorites_only: false,
            sort_order: BrowserSortOrder::PingLow,
            hide_empty: false,
            hide_full: false,
            selected: None,
            status: String::new(),
            generation: 0,
            closing: false,
            closed: false,
            list_generations: [0; 4],
            list_snapshots: HashMap::new(),
            list_resets: [0; 4],
            master_epoch: 0,
            master: None,
            cached_view: None,
            q2_master: None,
            kex_queries: HashMap::new(),
            pending_status: Vec::new(),
            rows_cache: None,
        };
        browser.restore_saved_state()?;
        Ok(browser)
    }

    /// Saved-state leg of `open`: favorites with rollback, master
    /// addresses, direct servers, and the Q3 cache.
    fn restore_saved_state(&mut self) -> Result<(), String> {
        let mut skipped: Vec<String> = Vec::new();
        let is_json = |text: &str| serde_json::from_str::<serde_json::Value>(text).is_ok();
        for protocol in [
            BrowserProtocol::Q1,
            BrowserProtocol::Qw,
            BrowserProtocol::Q2,
            BrowserProtocol::Q3,
        ] {
            let name = format!("servers-{}", protocol.name());
            if let Some(saved) = self.config.load_text(&name) {
                if is_json(&saved) {
                    if let Err(error) = self.restore_favorites(protocol, &saved) {
                        skipped.push(format!("{name}: {error}"));
                    }
                }
            }
        }
        for protocol in [
            BrowserProtocol::Q1,
            BrowserProtocol::Qw,
            BrowserProtocol::Q2,
            BrowserProtocol::Q3,
        ] {
            if let Some(master) = self
                .config
                .load_text(&format!("servers-master-{}", protocol.name()))
            {
                if master.trim().len() <= 2048 {
                    self.master_addresses
                        .insert(protocol, master.trim().to_string());
                }
            }
            let name = format!("servers-direct-{}", protocol.name());
            if let Some(saved) = self.config.load_text(&name) {
                if is_json(&saved) {
                    if let Err(error) = self.restore_direct(protocol, &saved) {
                        skipped.push(format!("{name}: {error}"));
                    }
                }
            }
        }
        if let Err(error) = self.load_q3_cache() {
            skipped.push(format!("servers-cache-q3: {error}"));
        }
        if !skipped.is_empty() {
            self.status = format!("Ignored invalid saved server data ({})", skipped.join("; "));
        }
        Ok(())
    }

    /// Favorite restoration for one protocol, with the
    /// half-valid-list rollback (`open` in `server-browser.ts`).
    fn restore_favorites(&mut self, protocol: BrowserProtocol, saved: &str) -> Result<(), String> {
        let core = self.browser_mut(protocol);
        core.restore_favorites(saved)?;
        let favorites = core.favorite_addresses();
        for address in &favorites {
            if let Err(error) = browser_address(address) {
                for address in favorites {
                    core.remove_favorite(&address);
                }
                return Err(error);
            }
        }
        Ok(())
    }

    /// Direct-server restoration for one protocol.
    fn restore_direct(&mut self, protocol: BrowserProtocol, saved: &str) -> Result<(), String> {
        let servers = read_direct_servers(saved)?;
        for server in &servers {
            self.browser_mut(protocol)
                .add(server.address.clone(), DiscoverySource::Direct, 0);
        }
        if let Some(last) = servers.first() {
            self.addresses.insert(protocol, last.remote.clone());
        }
        self.direct_servers.insert(protocol, servers);
        Ok(())
    }

    fn browser(&self, protocol: BrowserProtocol) -> &ServerBrowser {
        self.browsers.get(&protocol).expect("browser core present")
    }

    fn browser_mut(&mut self, protocol: BrowserProtocol) -> &mut ServerBrowser {
        self.browsers
            .get_mut(&protocol)
            .expect("browser core present")
    }

    fn core(&self) -> &ServerBrowser {
        self.browser(self.protocol)
    }

    fn core_mut(&mut self) -> &mut ServerBrowser {
        let protocol = self.protocol;
        self.browser_mut(protocol)
    }

    /// `assertOpen` in `server-browser.ts`.
    pub fn assert_open(&self) -> Result<(), String> {
        if self.closing || self.closed {
            return Err("Server browser is closed".to_string());
        }
        Ok(())
    }

    /// `assertGeneration` in `server-browser.ts` (synchronous
    /// writes run closed-checks only; `generation` is captured at
    /// entry and re-checked after blocking fetches).
    fn assert_generation(&self, generation: u64, draining: bool) -> Result<(), String> {
        if self.closed || (!draining && self.closing) || generation != self.generation {
            return Err("Server browser operation was retired".to_string());
        }
        Ok(())
    }

    /// `masterAddress` getter.
    pub fn master_address(&self) -> String {
        self.master_addresses
            .get(&self.protocol)
            .cloned()
            .unwrap_or_default()
    }

    /// `masterAddress` setter.
    pub fn set_master_address(&mut self, value: String) {
        self.master_addresses.insert(self.protocol, value);
    }

    /// `address` getter (default `localhost:<port>`).
    pub fn address_text(&self) -> String {
        self.addresses
            .get(&self.protocol)
            .cloned()
            .unwrap_or_else(|| format!("localhost:{}", self.protocol.port()))
    }

    /// `address` setter.
    pub fn set_address_text(&mut self, value: String) {
        self.addresses.insert(self.protocol, value);
    }

    /// `choose` in `server-browser.ts`.
    pub fn choose(&mut self, protocol: &str) -> Result<(), String> {
        let protocol = BrowserProtocol::from_name(protocol)
            .ok_or_else(|| "Unsupported server protocol".to_string())?;
        self.protocol = protocol;
        self.selected = None;
        Ok(())
    }

    /// `chooseSort` in `server-browser.ts`.
    pub fn choose_sort(&mut self, order: &str) -> Result<(), String> {
        let order = BrowserSortOrder::from_name(order)
            .ok_or_else(|| "Unsupported server sort order".to_string())?;
        self.sort_order = order;
        Ok(())
    }

    /// `selectedEntry` in `server-browser.ts`.
    pub fn selected_entry(&self) -> Option<BrowserEntry> {
        let selected = self.selected.as_deref()?;
        self.core()
            .list()
            .into_iter()
            .find(|entry| browser_key(&entry.address) == selected)
    }

    /// `details` in `server-browser.ts`.
    pub fn details(&self) -> Vec<String> {
        let Some(entry) = self.selected_entry() else {
            return vec!["Select a server first.".to_string()];
        };
        let Ok(address) = browser_address(&entry.address) else {
            return vec!["Select a server first.".to_string()];
        };
        let Some(status) = &entry.status else {
            return vec![address, "No status response yet.".to_string()];
        };
        let clean = |text: &str| {
            text.chars()
                .map(|c| {
                    if (c as u32) < 0x20 || (c as u32) == 0x7f {
                        ' '
                    } else {
                        c
                    }
                })
                .collect::<String>()
        };
        let mut lines = vec![
            clean(&status.name),
            address,
            format!(
                "Map: {}  Players: {}/{}",
                clean(&status.map),
                status.players,
                status.max_players
            ),
        ];
        for player in &status.player_details {
            lines.push(format!(
                "{}  score {}  ping {}",
                clean(&player.name),
                player.score,
                player.ping
            ));
        }
        let mut rules: Vec<(&String, &String)> = status.rules.iter().collect();
        rules.sort_by(|left, right| left.0.cmp(right.0));
        for (key, value) in rules {
            lines.push(format!("{}: {}", clean(key), clean(value)));
        }
        lines
    }

    /// `emptyMessage` in `server-browser.ts`.
    pub fn empty_message(&self) -> String {
        if self.core().list().is_empty() {
            "No servers yet. Enter an address or find LAN.".to_string()
        } else {
            "No servers match these filters.".to_string()
        }
    }

    /// `rows` in `server-browser.ts` (cached; see [`RowsCache`]).
    pub fn rows(&mut self) -> Vec<BrowserEntry> {
        let source = self.core().list();
        let inputs = format!(
            "{}\0{}\0{}\0{}\0{}",
            self.filter,
            self.favorites_only,
            self.sort_order.name(),
            self.hide_empty,
            self.hide_full
        );
        let fingerprint = source
            .iter()
            .map(|entry| {
                let status = entry.status.as_ref();
                (
                    browser_key(&entry.address),
                    entry.updated_at,
                    entry.ping_ms,
                    entry.sources.len(),
                    status.map(|status| status.players).unwrap_or(-1),
                    status.map(|status| status.max_players).unwrap_or(-1),
                )
            })
            .collect::<Vec<_>>();
        if let Some(cached) = &self.rows_cache {
            if cached.protocol == self.protocol
                && cached.inputs == inputs
                && cached.fingerprint == fingerprint
            {
                return cached.rows.clone();
            }
        }
        let rows = self.compute_rows(source);
        self.rows_cache = Some(RowsCache {
            protocol: self.protocol,
            inputs,
            fingerprint,
            rows: rows.clone(),
        });
        rows
    }

    /// `computeRows` in `server-browser.ts`: favorites-only,
    /// empty/full hiding, substring search, and the sort chain
    /// with address tie-break.
    fn compute_rows(&self, entries: Vec<BrowserEntry>) -> Vec<BrowserEntry> {
        let search = self.filter.trim().to_lowercase();
        let mut rows: Vec<BrowserEntry> = entries
            .into_iter()
            .filter(|entry| {
                if self.favorites_only && !entry.sources.contains(&DiscoverySource::Favorite) {
                    return false;
                }
                if let Some(status) = &entry.status {
                    if status.max_players > 0 {
                        if self.hide_empty && status.players <= 0 {
                            return false;
                        }
                        if self.hide_full && status.players >= status.max_players {
                            return false;
                        }
                    }
                }
                if search.is_empty() {
                    return true;
                }
                let mut haystack = String::new();
                if let Some(status) = &entry.status {
                    haystack.push_str(&status.name);
                    haystack.push(' ');
                    haystack.push_str(&status.map);
                    haystack.push(' ');
                    if let Some(game) = status
                        .rules
                        .get("gamedir")
                        .or_else(|| status.rules.get("game"))
                    {
                        haystack.push_str(game);
                    }
                    haystack.push(' ');
                    for player in &status.player_details {
                        haystack.push_str(&strip_color(&player.name));
                        haystack.push(' ');
                    }
                }
                if let Ok(address) = browser_address(&entry.address) {
                    haystack.push_str(&address);
                }
                haystack.to_lowercase().contains(&search)
            })
            .collect();
        rows.sort_by(|left, right| self.compare_rows(left, right));
        rows
    }

    fn compare_rows(&self, left: &BrowserEntry, right: &BrowserEntry) -> std::cmp::Ordering {
        use std::cmp::Ordering;
        // Unanswered rows stay last in either direction.
        match (left.status.is_none(), right.status.is_none()) {
            (true, false) => return Ordering::Greater,
            (false, true) => return Ordering::Less,
            _ => {}
        }
        let compared = match self.sort_order {
            BrowserSortOrder::PingLow | BrowserSortOrder::PingHigh => {
                let descending = self.sort_order == BrowserSortOrder::PingHigh;
                compare_ping(left.ping_ms, right.ping_ms, descending)
            }
            BrowserSortOrder::NameAz | BrowserSortOrder::NameZa => {
                let descending = self.sort_order == BrowserSortOrder::NameZa;
                compare_text(
                    left.status
                        .as_ref()
                        .map(|status| status.name.as_str())
                        .unwrap_or(""),
                    right
                        .status
                        .as_ref()
                        .map(|status| status.name.as_str())
                        .unwrap_or(""),
                    descending,
                )
            }
            BrowserSortOrder::MapAz | BrowserSortOrder::MapZa => {
                let descending = self.sort_order == BrowserSortOrder::MapZa;
                compare_text(
                    left.status
                        .as_ref()
                        .map(|status| status.map.as_str())
                        .unwrap_or(""),
                    right
                        .status
                        .as_ref()
                        .map(|status| status.map.as_str())
                        .unwrap_or(""),
                    descending,
                )
            }
            BrowserSortOrder::PlayersMost | BrowserSortOrder::PlayersFewest => {
                // TS: `(a - b) * (fewest ? 1 : -1)` — most first
                // is the descending direction.
                let descending = self.sort_order == BrowserSortOrder::PlayersMost;
                compare_players(
                    left.status
                        .as_ref()
                        .map(|status| status.players)
                        .unwrap_or(0),
                    right
                        .status
                        .as_ref()
                        .map(|status| status.players)
                        .unwrap_or(0),
                    descending,
                )
            }
        };
        if compared != Ordering::Equal {
            return compared;
        }
        let left_address = browser_address(&left.address).unwrap_or_default();
        let right_address = browser_address(&right.address).unwrap_or_default();
        left_address.cmp(&right_address)
    }

    /// `select` in `server-browser.ts`.
    pub fn select(&mut self, key: &str) {
        let rows = self.rows();
        let Some(entry) = rows
            .iter()
            .find(|entry| browser_key(&entry.address) == key)
            .cloned()
        else {
            return;
        };
        let protocol = self.protocol;
        let direct = if entry.sources.contains(&DiscoverySource::Direct) {
            self.direct_servers
                .get(&protocol)
                .and_then(|servers| {
                    servers
                        .iter()
                        .find(|server| browser_key(&server.address) == key)
                })
                .map(|server| server.remote.clone())
        } else {
            None
        };
        self.selected = Some(key.to_string());
        self.set_address_text(
            direct.unwrap_or_else(|| browser_address(&entry.address).unwrap_or_default()),
        );
    }
}

/// Strip Q3 color codes from a player name for search (TS
/// `/\^[0-9]/g`: only `^` followed by a digit is removed; a
/// lone or non-digit `^` is kept).
fn strip_color(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut chars = name.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '^' && chars.peek().is_some_and(|next| next.is_ascii_digit()) {
            chars.next();
        } else {
            out.push(c);
        }
    }
    out
}

fn compare_ping(left: Option<i64>, right: Option<i64>, descending: bool) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    match (left, right) {
        (None, Some(_)) => Ordering::Greater,
        (Some(_), None) => Ordering::Less,
        (Some(a), Some(b)) => {
            if descending {
                b.cmp(&a)
            } else {
                a.cmp(&b)
            }
        }
        (None, None) => Ordering::Equal,
    }
}

fn compare_text(left: &str, right: &str, descending: bool) -> std::cmp::Ordering {
    let order = left.to_lowercase().cmp(&right.to_lowercase());
    if descending {
        order.reverse()
    } else {
        order
    }
}

fn compare_players(left: i64, right: i64, descending: bool) -> std::cmp::Ordering {
    if descending {
        right.cmp(&left)
    } else {
        left.cmp(&right)
    }
}

// ---------------------------------------------------------------------------
// Query execution (`query` / `scan` / `favorite` / `connection` /
// `discover` / Q3 list surface / `close`): the network seams are the
// `BrowserTransport` send/poll pair, `resolve_address`, and the
// master-list fetch (TLS remainder for `https://`).
// ---------------------------------------------------------------------------

impl<T: BrowserTransport> StartupServerBrowser<T> {
    fn dump(&self, name: &str, contents: &str) -> Result<(), String> {
        self.config
            .dump_text(name, contents)
            .map_err(|error| error.to_string())
    }

    fn resolve(&self, text: &str, port: u32) -> Result<NetworkAddress, String> {
        resolve_address(text, port, 4).map_err(|error| error.to_string())
    }

    fn queue_status(&mut self, protocol: BrowserProtocol, address: NetworkAddress) {
        let key = format!("{}:{}", protocol.name(), browser_key(&address));
        // `Map.set` on an existing key replaces the value but
        // keeps the original insertion position.
        if let Some(slot) = self
            .pending_status
            .iter_mut()
            .find(|(queued, _)| *queued == key)
        {
            slot.1 = (protocol, address);
        } else {
            self.pending_status.push((key, (protocol, address)));
        }
    }

    /// `rememberDirect` in `server-browser.ts` (dedup, newest
    /// first, capped at `maximumDirectServers`).
    fn remember_direct(
        &mut self,
        protocol: BrowserProtocol,
        server: DirectServerAddress,
    ) -> Result<(), String> {
        let generation = self.generation;
        let mut servers = vec![server.clone()];
        if let Some(existing) = self.direct_servers.get(&protocol) {
            for entry in existing {
                if browser_key(&entry.address) != browser_key(&server.address)
                    && !servers
                        .iter()
                        .any(|queued| browser_key(&queued.address) == browser_key(&entry.address))
                {
                    servers.push(entry.clone());
                }
            }
        }
        servers.truncate(MAXIMUM_DIRECT_SERVERS);
        self.dump(
            &format!("servers-direct-{}", protocol.name()),
            &direct_list_json(&servers),
        )?;
        self.assert_generation(generation, true)?;
        self.direct_servers.insert(protocol, servers);
        self.browser_mut(protocol)
            .add(server.address, DiscoverySource::Direct, 0);
        Ok(())
    }

    /// `query` in `server-browser.ts`: resolve the typed address,
    /// remember it as direct, then send one status query.
    pub fn query(&mut self) -> Result<(), String> {
        self.assert_open()?;
        let protocol = self.protocol;
        let remote = direct_server_text(self.address_text().trim())?;
        let generation = self.generation;
        let address = self.resolve(&remote, protocol.port())?;
        self.assert_generation(generation, true)?;
        self.remember_direct(
            protocol,
            DirectServerAddress {
                remote: remote.clone(),
                address: address.clone(),
            },
        )?;
        self.assert_generation(generation, true)?;
        let wire = wire_for(protocol);
        let transport = &self.transport;
        let core = self
            .browsers
            .get_mut(&protocol)
            .expect("browser core present");
        let sent = core.query(
            &wire,
            transport,
            address,
            now_millis(),
            DiscoveryRequestKind::Status,
        );
        if !sent {
            return Err("Could not send server query".to_string());
        }
        self.status = "Query sent".to_string();
        Ok(())
    }

    /// `scan` in `server-browser.ts`: Q3 LAN broadcast, Q2 KEX
    /// mDNS plus broadcast, and the Q1/QW broadcast.
    pub fn scan(&mut self) {
        if self.closing || self.closed {
            return;
        }
        if self.protocol == BrowserProtocol::Q3 {
            self.scan_q3();
            self.status = "Searching local network...".to_string();
            return;
        }
        let kex_error = if self.protocol == BrowserProtocol::Q2 {
            self.scan_kex()
        } else {
            None
        };
        let wire = wire_for(self.protocol);
        let address = NetworkAddress::Ipv4 {
            host: [255, 255, 255, 255],
            port: self.protocol.port() as u16,
        };
        let transport = &self.transport;
        let protocol = self.protocol;
        let core = self
            .browsers
            .get_mut(&protocol)
            .expect("browser core present");
        core.broadcast(&wire, transport, &[address], now_millis());
        // TS sets `Searching...` synchronously, then the async
        // `KexMdns.open` rejection lands afterwards as the final
        // status (`failed` callback).
        if let Some(error) = kex_error {
            self.status = error;
        } else {
            self.status = "Searching local network...".to_string();
        }
    }

    /// KEX mDNS leg of `scan` for Q2 (lazy open, then query).
    /// Returns the factory-open error, if any (the caller sends
    /// it after the broadcast, matching the TS async order).
    fn scan_kex(&mut self) -> Option<String> {
        if self.kex.is_none() {
            match self.kex_factory.as_ref().map(|factory| factory.open()) {
                Some(Ok(handle)) => self.kex = Some(handle),
                Some(Err(error)) => {
                    return Some(error);
                }
                None => return None,
            }
        }
        if let Some(kex) = self.kex.as_mut() {
            kex.query();
        }
        None
    }

    /// `note_kex_endpoint`: host-delivered KEX mDNS endpoint
    /// (`found` in `KexMdns.open`): throttled 1000 ms per
    /// endpoint, capped at 256, then the discovery query is sent
    /// and the reply handled by `poll`.
    pub fn note_kex_endpoint(&mut self, address: NetworkAddress) {
        if self.closing || self.closed {
            return;
        }
        let key = browser_key(&address);
        let now = now_millis();
        if now.saturating_sub(self.kex_queries.get(&key).copied().unwrap_or(i64::MIN)) < 1000
            || self.kex_queries.len() >= 256
        {
            return;
        }
        self.kex_queries.insert(key, now);
        if let Ok(query) = kex_discovery_query() {
            self.transport.send(&address, &query);
        }
    }

    /// `note_kex_failure` (`failed` in `KexMdns.open`).
    pub fn note_kex_failure(&mut self, message: String) {
        if !self.closing && !self.closed {
            self.status = message;
        }
    }

    /// `favorite` in `server-browser.ts`: toggle the favorite
    /// source for the typed address and persist (rolling back
    /// the in-memory toggle when the write fails).
    pub fn favorite(&mut self) -> Result<(), String> {
        self.assert_open()?;
        let protocol = self.protocol;
        let remote = direct_server_text(self.address_text().trim())?;
        let generation = self.generation;
        let address = self.resolve(&remote, protocol.port())?;
        self.assert_generation(generation, true)?;
        let before = self.core().save_favorites();
        let removing = self
            .core()
            .list()
            .iter()
            .find(|entry| browser_key(&entry.address) == browser_key(&address))
            .is_some_and(|entry| entry.sources.contains(&DiscoverySource::Favorite));
        if removing {
            self.core_mut().remove_favorite(&address);
        } else {
            self.core_mut()
                .add(address.clone(), DiscoverySource::Favorite, 0);
        }
        if protocol == BrowserProtocol::Q3 {
            self.list_generations[3] += 1;
        }
        let view = if protocol == BrowserProtocol::Q3 {
            self.current_cache_view()
        } else {
            None
        };
        let write = if protocol == BrowserProtocol::Q3 {
            let entries = self
                .browser(BrowserProtocol::Q3)
                .list()
                .iter()
                .map(cache_entry)
                .collect::<Vec<_>>();
            write_q3_browser_cache(&entries, view.as_ref())
        } else {
            Ok(self.core().save_favorites())
        };
        match write {
            Ok(text) => {
                let name = if protocol == BrowserProtocol::Q3 {
                    "servers-cache-q3".to_string()
                } else {
                    format!("servers-{}", protocol.name())
                };
                if let Err(error) = self.dump(&name, &text) {
                    self.core_mut().restore_favorites(&before).ok();
                    if protocol == BrowserProtocol::Q3 {
                        self.list_generations[3] += 1;
                    }
                    return Err(error);
                }
            }
            Err(error) => {
                self.core_mut().restore_favorites(&before).ok();
                if protocol == BrowserProtocol::Q3 {
                    self.list_generations[3] += 1;
                }
                return Err(error);
            }
        }
        self.assert_generation(generation, true)?;
        if protocol == BrowserProtocol::Q3 {
            self.cached_view = view;
        }
        self.status = if removing {
            "Favorite removed".to_string()
        } else {
            "Favorite added".to_string()
        };
        Ok(())
    }

    /// `connection` in `server-browser.ts`: resolve, remember as
    /// direct, then report the protocol plus the KEX wire
    /// identity when the answered entry used it.
    pub fn connection(&mut self) -> Result<BrowserConnection, String> {
        self.assert_open()?;
        let protocol = self.protocol;
        let remote = direct_server_text(self.address_text().trim())?;
        let generation = self.generation;
        let address = self.resolve(&remote, protocol.port())?;
        self.assert_generation(generation, true)?;
        self.remember_direct(
            protocol,
            DirectServerAddress {
                remote: remote.clone(),
                address: address.clone(),
            },
        )?;
        self.assert_generation(generation, true)?;
        let target = browser_key(&address);
        let port = protocol.port();
        let entry = self
            .browser(protocol)
            .list()
            .into_iter()
            .find(|entry| browser_key(&entry.address) == target);
        let q2_kex = protocol == BrowserProtocol::Q2
            && entry.as_ref().is_some_and(|entry| {
                entry
                    .status
                    .as_ref()
                    .is_some_and(|status| status.wire == "q2-kex")
            });
        let _ = port;
        Ok(BrowserConnection {
            protocol,
            remote,
            q2_kex,
        })
    }

    /// `close` in `server-browser.ts` (idempotent).
    pub fn close(&mut self) {
        if self.closed {
            return;
        }
        self.closing = true;
        if let Some(kex) = self.kex.as_mut() {
            kex.close();
        }
        self.kex = None;
        self.kex_queries.clear();
        self.q2_master = None;
        self.pending_status.clear();
        self.master_epoch += 1;
        self.master = None;
        self.transport.close();
        self.closed = true;
        self.generation += 1;
    }

    /// `Q3BrowserCacheView` live mirror (`currentCacheView` in
    /// `server-browser.ts`): retained rows stay filtered to
    /// known addresses; new entries fill up to capacity.
    fn current_cache_view(&self) -> Option<serde_json::Value> {
        let cached = self.cached_view.as_ref()?;
        let lists = cached.get("lists")?.as_array()?;
        let core = self.browser(BrowserProtocol::Q3);
        let mut output = Vec::new();
        for list in lists {
            let source = list
                .get("source")
                .and_then(|value| value.as_u64())
                .unwrap_or(0) as u8;
            let Some(want) = q3_source(source) else {
                continue;
            };
            let listed = core.list();
            let entries: Vec<&BrowserEntry> = listed
                .iter()
                .filter(|entry| entry.sources.contains(&want))
                .collect();
            let mut rows: Vec<serde_json::Value> = Vec::new();
            if let Some(existing) = list.get("rows").and_then(|value| value.as_array()) {
                for row in existing {
                    rows.push(row.clone());
                }
            }
            // Retain rows whose address is still known; then fill
            // from new entries up to the source capacity.
            let known: Vec<String> = entries
                .iter()
                .map(|entry| browser_key(&entry.address))
                .collect();
            rows.retain(|row| {
                row.get("address").is_some_and(|address| {
                    known
                        .iter()
                        .any(|key| address_row_key(address) == Some(key.clone()))
                })
            });
            let capacity = if source == 2 { 4096 } else { 128 };
            for entry in &entries {
                if rows.len() >= capacity {
                    break;
                }
                let key = browser_key(&entry.address);
                if rows.iter().any(|row| {
                    row.get("address")
                        .is_some_and(|address| address_row_key(address) == Some(key.clone()))
                }) {
                    continue;
                }
                rows.push(serde_json::json!({
                    "address": address_to_json(&entry.address),
                    "name": entry.status.as_ref().map(|status| status.name.chars().take(31).collect::<String>()).unwrap_or_default(),
                    "visible": 1,
                    "ping": -1,
                }));
            }
            output.push(serde_json::json!({ "source": source, "rows": rows }));
        }
        Some(serde_json::json!({ "lists": output }))
    }

    /// `loadQ3Cache` in `server-browser.ts`: non-JSON saved
    /// caches mean "no cache"; parsed caches face full
    /// validation. Live statuses merge into restored entries.
    pub fn load_q3_cache(&mut self) -> Result<Option<serde_json::Value>, String> {
        self.assert_open()?;
        let generation = self.generation;
        let Some(saved) = self.config.load_text("servers-cache-q3") else {
            return Ok(None);
        };
        self.assert_generation(generation, true)?;
        if serde_json::from_str::<serde_json::Value>(&saved).is_err() {
            return Ok(None);
        }
        let cache = read_q3_browser_cache(&saved)?;
        let live: HashMap<String, BrowserEntry> = self
            .browser(BrowserProtocol::Q3)
            .list()
            .into_iter()
            .filter(|entry| entry.status.is_some())
            .map(|entry| (browser_key(&entry.address), entry))
            .collect();
        for source in [1u8, 2, 3] {
            self.clear_q3(source);
        }
        self.master_epoch += 1;
        self.master = None;
        for entry in &cache.entries {
            let mut restored = core_entry(entry);
            if let Some(current) = live.get(&browser_key(&restored.address)) {
                restored.status = current.status.clone();
                restored.ping_ms = current.ping_ms;
                restored.updated_at = current.updated_at;
            }
            self.browser_mut(BrowserProtocol::Q3)
                .restore_entry(restored);
        }
        self.cached_view = cache.view.clone();
        Ok(cache.view)
    }

    /// `saveQ3Cache` in `server-browser.ts`.
    pub fn save_q3_cache(&mut self, view: serde_json::Value) -> Result<(), String> {
        self.assert_open()?;
        let generation = self.generation;
        let entries = self
            .browser(BrowserProtocol::Q3)
            .list()
            .iter()
            .map(cache_entry)
            .collect::<Vec<_>>();
        let text = write_q3_browser_cache(&entries, Some(&view))?;
        self.dump("servers-cache-q3", &text)?;
        self.assert_generation(generation, true)?;
        self.cached_view = Some(view);
        Ok(())
    }

    /// `q3Core` getter in `server-browser.ts` (asserts open,
    /// then exposes the Q3 `ServerBrowser` core).
    pub fn q3_core(&self) -> Result<&ServerBrowser, String> {
        self.assert_open()?;
        Ok(self.browser(BrowserProtocol::Q3))
    }

    /// Mutable `q3Core` (the TS getter returns the core itself,
    /// whose request surface is mutable).
    pub fn q3_core_mut(&mut self) -> Result<&mut ServerBrowser, String> {
        self.assert_open()?;
        Ok(self.browser_mut(BrowserProtocol::Q3))
    }

    /// `q3List` in `server-browser.ts` (addresses, pending
    /// flag, generations).
    pub fn q3_list(&mut self, source: u8) -> Result<Q3List, String> {
        self.assert_open()?;
        let want = q3_source(source).ok_or_else(|| "Invalid Q3 browser source".to_string())?;
        let generation = self
            .list_generations
            .get(source as usize)
            .copied()
            .unwrap_or(0);
        let addresses = match self.list_snapshots.get(&source) {
            Some((snapshot_generation, snapshot)) if *snapshot_generation == generation => {
                snapshot.clone()
            }
            _ => {
                let addresses = self
                    .browser(BrowserProtocol::Q3)
                    .list()
                    .into_iter()
                    .filter(|entry| entry.sources.contains(&want))
                    .map(|entry| entry.address)
                    .collect::<Vec<_>>();
                self.list_snapshots
                    .insert(source, (generation, addresses.clone()));
                addresses
            }
        };
        let pending = self
            .master
            .as_ref()
            .is_some_and(|master| master.source == source && !master.received);
        Ok(Q3List {
            addresses,
            pending,
            generation,
            reset_generation: self.list_resets.get(source as usize).copied().unwrap_or(0),
        })
    }

    /// `clearQ3` in `server-browser.ts`.
    fn clear_q3(&mut self, source: u8) {
        let Some(want) = q3_source(source) else {
            return;
        };
        let core = self.browser_mut(BrowserProtocol::Q3);
        for entry in core.list() {
            core.remove_source(&entry.address, want);
        }
        self.list_generations[source as usize] += 1;
        self.list_resets[source as usize] += 1;
    }

    /// `resolveQ3` in `server-browser.ts`: the text first
    /// passes `directServerText`; a validation or resolve
    /// failure yields `None` (the TS `catch` covers both),
    /// while a retired generation still errors.
    pub fn resolve_q3(&self, text: &str) -> Result<Option<NetworkAddress>, String> {
        self.assert_open()?;
        let generation = self.generation;
        let resolved = direct_server_text(text).and_then(|remote| self.resolve(&remote, 27960));
        let address = match resolved {
            Ok(address) => address,
            Err(_) => {
                self.assert_generation(generation, false)?;
                return Ok(None);
            }
        };
        self.assert_generation(generation, false)?;
        Ok(match address {
            NetworkAddress::Ipv4 { host, port } if port != 0 && host != [255, 255, 255, 255] => {
                Some(address)
            }
            _ => None,
        })
    }

    /// `addQ3` in `server-browser.ts`.
    pub fn add_q3(&mut self, source: u8, address: NetworkAddress) -> Result<(), String> {
        self.assert_open()?;
        let want = q3_source(source).ok_or_else(|| "Invalid Q3 browser source".to_string())?;
        if !matches!(&address, NetworkAddress::Ipv4 { port, .. } if *port != 0) {
            return Err("Q3 browser requires an IPv4 endpoint".to_string());
        }
        let core = self.browser_mut(BrowserProtocol::Q3);
        let entries: Vec<BrowserEntry> = core
            .list()
            .into_iter()
            .filter(|entry| entry.sources.contains(&want))
            .collect();
        if entries
            .iter()
            .any(|entry| browser_key(&entry.address) == browser_key(&address))
        {
            return Ok(());
        }
        let limit = if source == 2 { 8192 } else { 128 };
        if entries.len() >= limit {
            return Err("Q3 browser list is full".to_string());
        }
        core.add(address, want, 0);
        self.list_generations[source as usize] += 1;
        Ok(())
    }

    /// `addQ3Many` in `server-browser.ts` (single pass up to the
    /// source capacity; returns the newly added addresses).
    fn add_q3_many(&mut self, source: u8, addresses: Vec<NetworkAddress>) -> Vec<NetworkAddress> {
        let Some(want) = q3_source(source) else {
            return Vec::new();
        };
        let core = self.browser_mut(BrowserProtocol::Q3);
        let mut known: Vec<String> = core
            .list()
            .into_iter()
            .filter(|entry| entry.sources.contains(&want))
            .map(|entry| browser_key(&entry.address))
            .collect();
        let limit = if source == 2 { 8192 } else { 128 };
        let mut added = Vec::new();
        for address in addresses {
            if known.len() >= limit {
                break;
            }
            if !matches!(&address, NetworkAddress::Ipv4 { port, .. } if *port != 0) {
                continue;
            }
            let key = browser_key(&address);
            if known.contains(&key) {
                continue;
            }
            core.add(address.clone(), want, 0);
            known.push(key);
            added.push(address);
        }
        if !added.is_empty() {
            self.list_generations[source as usize] += 1;
        }
        added
    }

    /// `removeQ3` in `server-browser.ts`.
    pub fn remove_q3(&mut self, source: u8, address: &NetworkAddress) -> Result<(), String> {
        self.assert_open()?;
        let want = q3_source(source).ok_or_else(|| "Invalid Q3 browser source".to_string())?;
        self.browser_mut(BrowserProtocol::Q3)
            .remove_source(address, want);
        self.list_generations[source as usize] += 1;
        Ok(())
    }

    /// `scanQ3` in `server-browser.ts`: 255.255.255.255 broadcast
    /// over the four Q3 ports 27960..27963.
    pub fn scan_q3(&mut self) {
        if self.closing || self.closed {
            return;
        }
        self.clear_q3(0);
        let wire = wire_for(BrowserProtocol::Q3);
        let addresses: Vec<NetworkAddress> = (0..4)
            .map(|index| NetworkAddress::Ipv4 {
                host: [255, 255, 255, 255],
                port: (27960u32 + index as u32) as u16,
            })
            .collect();
        let transport = &self.transport;
        let core = self
            .browsers
            .get_mut(&BrowserProtocol::Q3)
            .expect("browser core present");
        core.broadcast(&wire, transport, &addresses, now_millis());
    }

    /// `requestQ3Master` in `server-browser.ts` (sources 1
    /// and 2 only): the query bytes are built before any state
    /// changes, the epoch is bumped and the list cleared, then
    /// the remote passes `directServerText` and resolves. Any
    /// failure after the bump clears `master` when this epoch
    /// is still current (the TS `catch`); a superseded epoch
    /// returns silently.
    pub fn request_q3_master(
        &mut self,
        source: u8,
        remote: &str,
        protocol: i64,
        keywords: &[String],
    ) -> Result<(), String> {
        self.assert_open()?;
        if source != 1 && source != 2 {
            return Err("Invalid Q3 browser master source".to_string());
        }
        let generation = self.generation;
        let wire = q3_discovery_wire(Some(keywords), Some(protocol))?;
        let bytes = wire.master_query()?;
        self.master_epoch += 1;
        let epoch = self.master_epoch;
        self.clear_q3(source);
        self.master = Some(Q3Master {
            source,
            address: None,
            started_at: now_millis(),
            received: false,
        });
        let outcome = (|browser: &mut Self| -> Result<Option<()>, String> {
            let remote = direct_server_text(remote)?;
            let address = browser.resolve(&remote, 27950)?;
            browser.assert_generation(generation, false)?;
            if epoch != browser.master_epoch {
                return Ok(None);
            }
            browser.master = Some(Q3Master {
                source,
                address: Some(address.clone()),
                started_at: now_millis(),
                received: false,
            });
            if !browser.transport.send(&address, &bytes) {
                return Err("Could not send Q3 master query".to_string());
            }
            Ok(Some(()))
        })(self);
        match outcome {
            Ok(_) => Ok(()),
            Err(error) => {
                if epoch == self.master_epoch {
                    self.master = None;
                }
                Err(error)
            }
        }
    }
}

/// `q3List` result in `server-browser.ts`.
#[derive(Clone, Debug)]
pub struct Q3List {
    pub addresses: Vec<NetworkAddress>,
    pub pending: bool,
    pub generation: u64,
    pub reset_generation: u64,
}

/// Network address from a JSON address row (the cache
/// `address` record written by [`address_to_json`]).
fn address_from_json(value: &serde_json::Value) -> Option<NetworkAddress> {
    let kind = value.get("kind")?.as_str()?;
    let port = u16::try_from(value.get("port")?.as_u64()?).ok()?;
    match kind {
        "ipv4" => {
            let host = value.get("host")?.as_array()?;
            if host.len() != 4 {
                return None;
            }
            let mut octets = [0u8; 4];
            for (index, part) in host.iter().enumerate() {
                octets[index] = u8::try_from(part.as_u64()?).ok()?;
            }
            Some(NetworkAddress::Ipv4 { host: octets, port })
        }
        "ipv6" => Some(NetworkAddress::Ipv6 {
            host: value.get("host")?.as_str()?.to_string(),
            port,
        }),
        _ => None,
    }
}

/// Address key of a JSON address row (browser-address text over
/// the cache `address` record).
fn address_row_key(value: &serde_json::Value) -> Option<String> {
    address_from_json(value).map(|address| browser_key(&address))
}

// ---------------------------------------------------------------------------
// `discover` (HTTP list / Q2 UDP master / Q3 master) and the packet
// dispatch (`poll`): decode, validate, and queue status probes.
// ---------------------------------------------------------------------------

impl<T: BrowserTransport> StartupServerBrowser<T> {
    /// `discover` in `server-browser.ts`. The HTTP-list leg
    /// fetches plain-text server names (with the named TLS
    /// remainder for `https://`), resolves them in batches of
    /// 16, adds them to the core, and queues status probes.
    pub fn discover(&mut self) -> Result<(), String> {
        self.assert_open()?;
        let protocol = self.protocol;
        let remote = self.master_address();
        let remote = remote.trim().to_string();
        if remote.is_empty() {
            return Err("Enter a master address or HTTP list URL".to_string());
        }
        let generation = self.generation;
        if remote.to_ascii_lowercase().starts_with("http://")
            || remote.to_ascii_lowercase().starts_with("https://")
        {
            let cancelled = AtomicBool::new(false);
            let skipped = std::cell::Cell::new(0usize);
            let names = fetch_server_master_list_with_skipped(
                &remote,
                &cancelled,
                Duration::from_millis(4000),
                Some(&|count| skipped.set(skipped.get() + count)),
            )?;
            self.assert_generation(generation, false)?;
            let mut addresses: Vec<NetworkAddress> = Vec::new();
            for batch in names.chunks(16) {
                for name in batch {
                    match self.resolve(name, protocol.port()) {
                        Ok(address) => addresses.push(address),
                        Err(_) => skipped.set(skipped.get() + 1),
                    }
                }
                self.assert_generation(generation, false)?;
            }
            let skipped = skipped.get();
            let count = addresses.len();
            for address in addresses {
                let core_size = self.browser(protocol).size();
                if core_size >= 4096 && self.browser(protocol).entry(&address).is_none() {
                    break;
                }
                if protocol == BrowserProtocol::Q3 {
                    self.add_q3(2, address.clone())?;
                } else {
                    self.browser_mut(protocol)
                        .add(address.clone(), DiscoverySource::Master, 0);
                }
                self.queue_status(protocol, address);
            }
            self.status = if skipped == 0 {
                format!("Found {count} servers; querying status")
            } else {
                format!("Found {count} servers; querying status ({skipped} skipped)")
            };
        } else if protocol == BrowserProtocol::Q2 {
            let host = direct_server_text(remote.strip_prefix("udp://").unwrap_or(&remote))?;
            let address = self.resolve(&host, 27900)?;
            self.assert_generation(generation, false)?;
            self.q2_master = Some(Q2Master {
                address: address.clone(),
                started_at: now_millis(),
            });
            let wire = wire_for(protocol);
            let transport = &self.transport;
            if !self
                .browser(protocol)
                .query_master(&wire, transport, &address)
            {
                return Err("Could not send master query".to_string());
            }
            self.status = "Querying master...".to_string();
        } else if protocol == BrowserProtocol::Q3 {
            let host = remote.strip_prefix("udp://").unwrap_or(&remote);
            self.request_q3_master(2, host, 68, &["empty".to_string(), "full".to_string()])?;
            self.status = "Querying master...".to_string();
        } else {
            return Err("Use an HTTP master list for Quake or QuakeWorld".to_string());
        }
        self.assert_generation(generation, false)?;
        self.dump(&format!("servers-master-{}", protocol.name()), &remote)?;
        self.assert_generation(generation, false)?;
        Ok(())
    }

    /// `poll` in `server-browser.ts`: drain transport events,
    /// dispatch master/KEX/status packets, expire stale
    /// queries, drain the pending-status queue (up to 4 per
    /// poll, 16 in flight per core), and retire masters.
    pub fn poll(&mut self) {
        if self.closing || self.closed {
            return;
        }
        while let Some(event) = self.transport.poll_event() {
            match event {
                ReceiveEvent::Error { message } => {
                    self.status = message;
                }
                ReceiveEvent::Dropped { .. } => {}
                ReceiveEvent::Packet {
                    from,
                    payload,
                    received_at,
                } => {
                    let received_at = received_at as i64;
                    self.poll_packet(&from, &payload, received_at);
                }
            }
        }
        // Expire stale queries (3000 ms window in TS).
        for protocol in [
            BrowserProtocol::Q1,
            BrowserProtocol::Qw,
            BrowserProtocol::Q2,
            BrowserProtocol::Q3,
        ] {
            let expired = self
                .browser_mut(protocol)
                .expire_queries(now_millis(), 3000);
            if !expired.is_empty() && protocol == self.protocol {
                self.status = "No response from server".to_string();
            }
        }
        // Drain pending status probes in insertion order (TS
        // iterates the `Map`): saturated cores keep their slot
        // without counting toward the 4-per-poll cap.
        let mut sent = 0;
        let mut index = 0;
        while index < self.pending_status.len() {
            let (protocol, address) = self.pending_status[index].1.clone();
            if self.browser(protocol).pending_requests() >= 16 {
                index += 1;
                continue;
            }
            self.pending_status.remove(index);
            let wire = wire_for(protocol);
            let transport = &self.transport;
            let core = self
                .browsers
                .get_mut(&protocol)
                .expect("browser core present");
            core.query(
                &wire,
                transport,
                address,
                now_millis(),
                DiscoveryRequestKind::Status,
            );
            sent += 1;
            if sent == 4 {
                break;
            }
        }
        let now = now_millis();
        if self
            .q2_master
            .as_ref()
            .is_some_and(|master| now - master.started_at >= 3000)
        {
            self.q2_master = None;
        }
        if self
            .master
            .as_ref()
            .is_some_and(|master| now - master.started_at >= 3000)
        {
            self.master = None;
            self.master_epoch += 1;
        }
    }

    fn poll_packet(&mut self, from: &NetworkAddress, payload: &[u8], received_at: i64) {
        // Q2 UDP-master reply.
        if self
            .q2_master
            .as_ref()
            .is_some_and(|master| browser_key(&master.address) == browser_key(from))
        {
            match read_q2_master_reply(payload) {
                Ok(Some(addresses)) => {
                    // TS reports the full reply length, even
                    // when the 4096-entry cap stops the adds.
                    let total = addresses.len();
                    for (host, port) in addresses {
                        let address = NetworkAddress::Ipv4 { host, port };
                        if self.browser(BrowserProtocol::Q2).size() >= 4096
                            && self.browser(BrowserProtocol::Q2).entry(&address).is_none()
                        {
                            break;
                        }
                        self.add_q2_master_address(address.clone());
                        self.queue_status(BrowserProtocol::Q2, address);
                    }
                    self.status = format!("Found {total} servers; querying status");
                    return;
                }
                Ok(None) => {}
                Err(_) => {
                    self.status = "Malformed master reply".to_string();
                    return;
                }
            }
        }
        // Q3 master packet.
        if let Some(master) = self.master.clone() {
            if master
                .address
                .as_ref()
                .is_some_and(|address| browser_key(address) == browser_key(from))
            {
                if let Ok((addresses, complete)) = decode_q3_master_packet(payload) {
                    let converted = addresses
                        .into_iter()
                        .map(|address: Ipv4Address| NetworkAddress::Ipv4 {
                            host: address.host,
                            port: address.port.clamp(0, 65535) as u16,
                        })
                        .collect::<Vec<_>>();
                    let added = self.add_q3_many(master.source, converted);
                    for address in added {
                        self.queue_status(BrowserProtocol::Q3, address);
                    }
                    self.master = if complete {
                        None
                    } else {
                        Some(Q3Master {
                            received: true,
                            ..master
                        })
                    };
                    return;
                }
                // A queried master may also answer a direct query.
            }
        }
        // KEX discovery reply (throttled 1000 ms per endpoint).
        if let Some(kex_sent) = self.kex_queries.get(&browser_key(from)).copied() {
            if let Ok(status) = read_kex_discovery(payload) {
                let now = received_at;
                let entry = self.browser_mut(BrowserProtocol::Q2).add(
                    from.clone(),
                    DiscoverySource::Lan,
                    now,
                );
                let mut restored = entry.clone();
                restored.status = Some(ServerStatus {
                    name: status.name,
                    map: status.map,
                    players: status.players as i64,
                    max_players: status.max_players as i64,
                    rules: status.rules.into_iter().collect(),
                    player_details: Vec::new(),
                    wire: "q2-kex".to_string(),
                });
                restored.ping_ms = Some((now - kex_sent).max(0));
                restored.updated_at = now;
                self.browser_mut(BrowserProtocol::Q2)
                    .restore_entry(restored);
                self.kex_queries.remove(&browser_key(from));
                self.status = "Server updated".to_string();
                return;
            }
            // A discovered endpoint may also answer a legacy query.
        }
        // Per-protocol status decodes with the poll validation
        // bounds (1024/1024, rule-byte budget, control cleaning).
        for protocol in [
            BrowserProtocol::Q1,
            BrowserProtocol::Qw,
            BrowserProtocol::Q2,
            BrowserProtocol::Q3,
        ] {
            let decoded = decode_status(protocol, payload);
            let Some((status, challenge)) = decoded else {
                continue;
            };
            if !valid_status(&status) {
                continue;
            }
            let status = sanitize_status(status);
            let was_lan = self
                .browser(protocol)
                .entry(from)
                .is_some_and(|entry| entry.sources.contains(&DiscoverySource::Lan));
            let received = self.browser_mut(protocol).receive(
                from.clone(),
                status,
                challenge.as_deref(),
                received_at,
                None,
            );
            if received {
                self.status = "Server updated".to_string();
                if protocol == BrowserProtocol::Q3
                    && !was_lan
                    && self
                        .browser(protocol)
                        .entry(from)
                        .is_some_and(|entry| entry.sources.contains(&DiscoverySource::Lan))
                {
                    self.list_generations[0] += 1;
                }
            }
        }
    }

    fn add_q2_master_address(&mut self, address: NetworkAddress) {
        self.browser_mut(BrowserProtocol::Q2)
            .add(address, DiscoverySource::Master, 0);
    }
}

/// Decode one status packet for a protocol, returning the core
/// status plus the match challenge (Q3 only).
fn decode_status(
    protocol: BrowserProtocol,
    payload: &[u8],
) -> Option<(ServerStatus, Option<String>)> {
    match protocol {
        BrowserProtocol::Q1 => read_net_quake_discovery(payload).ok().map(|status| {
            (
                ServerStatus {
                    name: status.name,
                    map: status.map,
                    players: status.players as i64,
                    max_players: status.max_players,
                    rules: status.rules,
                    player_details: Vec::new(),
                    wire: "netquake".to_string(),
                },
                None,
            )
        }),
        BrowserProtocol::Qw => read_quake_world_discovery(payload).ok().map(|status| {
            (
                ServerStatus {
                    name: status.name,
                    map: status.map,
                    players: status.players as i64,
                    max_players: status.max_players,
                    rules: status.rules,
                    player_details: Vec::new(),
                    wire: "quakeworld".to_string(),
                },
                None,
            )
        }),
        BrowserProtocol::Q2 => {
            let message = read_q2_out_of_band(payload)?;
            let status = read_q2_status(&message.body)?;
            Some((
                ServerStatus {
                    name: status.name,
                    map: status.map,
                    players: status.players as i64,
                    max_players: status.max_players,
                    rules: status.rules,
                    player_details: status
                        .player_details
                        .into_iter()
                        .map(|player| StatusPlayer {
                            name: player.name,
                            score: player.score,
                            ping: player.ping,
                        })
                        .collect(),
                    wire: "q2-classic".to_string(),
                },
                None,
            ))
        }
        BrowserProtocol::Q3 => {
            let view = decode_q3_server_status(payload).ok()?;
            Some((
                ServerStatus {
                    name: view.name,
                    map: view.map,
                    players: view.players as i64,
                    max_players: view.max_players as i64,
                    rules: view.rules.into_iter().collect(),
                    player_details: view
                        .player_details
                        .into_iter()
                        .map(|(name, score, ping)| StatusPlayer {
                            name,
                            score: score as i64,
                            ping: ping as i64,
                        })
                        .collect(),
                    wire: "q3".to_string(),
                },
                Some(view.challenge),
            ))
        }
    }
}

/// Poll validation (`Number.isSafeInteger` + 0..1024 + 1024-char
/// caps in `server-browser.ts`).
fn valid_status(status: &ServerStatus) -> bool {
    (0..=1024).contains(&status.players)
        && (0..=1024).contains(&status.max_players)
        && status.name.len() <= 1024
        && status.map.len() <= 1024
}

/// Clean control characters, cap rules (1000-byte budget), and
/// cap player rows/names (`Server updated` leg in `poll`).
fn sanitize_status(mut status: ServerStatus) -> ServerStatus {
    let clean = |text: &str| {
        text.chars()
            .map(|c| {
                if (c as u32) < 0x20 || (c as u32) == 0x7f {
                    ' '
                } else {
                    c
                }
            })
            .collect::<String>()
    };
    let mut rules = std::collections::BTreeMap::new();
    let mut rule_bytes = 0usize;
    for (key, value) in status.rules {
        rule_bytes += key.len() + value.len() + 2;
        if rule_bytes > 1000 {
            break;
        }
        rules.insert(key, value);
    }
    status.rules = rules;
    status.name = clean(&status.name);
    status.map = clean(&status.map);
    // Player names are only truncated here; TS cleans control
    // characters at display time (`details`), not in `poll`.
    status.player_details = status
        .player_details
        .into_iter()
        .take(1024)
        .map(|mut player| {
            if player.name.len() > 1024 {
                player.name = player.name.chars().take(1024).collect();
            }
            player
        })
        .collect();
    status
}

// ---------------------------------------------------------------------------
// `Q3BrowserHost` surface (`src/network/q3/browser-view.ts`):
// the Q3 browser view drives the shared Q3 core through
// retained requests (`q3Core.request(address, now, kind,
// null)`), entry-status reads, the list surface, and typed
// cache views. The inherent methods above keep the wider,
// menu-facing signatures; this impl adapts them. Trait
// methods whose TS counterparts throw (`addQ3`, `removeQ3`,
// `scanQ3` on a closed browser) panic with the TS message,
// as the trait gives them no error channel.
// ---------------------------------------------------------------------------

/// Core `ServerStatus` to the Q3 view status (rules map to
/// ordered pairs, players to triples; the Q3 wire protocol is
/// 68, and stored entries carry no challenge).
fn q3_status_view(status: &ServerStatus) -> ServerStatusView {
    ServerStatusView {
        challenge: String::new(),
        name: status.name.clone(),
        map: status.map.clone(),
        players: status.players as i32,
        max_players: status.max_players as i32,
        rules: status
            .rules
            .iter()
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect(),
        player_details: status
            .player_details
            .iter()
            .map(|player| (player.name.clone(), player.score as i32, player.ping as i32))
            .collect(),
        wire_protocol: 68,
    }
}

/// Typed cache view to the JSON view `write_q3_browser_cache`
/// persists (`view` in `server-browser-cache.ts`).
fn cache_view_to_json(view: &Q3BrowserCacheView) -> serde_json::Value {
    let lists: Vec<serde_json::Value> = view
        .lists
        .iter()
        .map(|list| {
            let rows: Vec<serde_json::Value> = list
                .rows
                .iter()
                .map(|row| {
                    serde_json::json!({
                        "address": address_to_json(&row.address),
                        "name": row.name,
                        "visible": row.visible,
                        "ping": row.ping,
                    })
                })
                .collect();
            serde_json::json!({ "source": list.source, "rows": rows })
        })
        .collect();
    serde_json::json!({ "lists": lists })
}

/// JSON cache view back to the typed view. The Rust cache
/// reader passes `view` through unvalidated, so malformed
/// shapes error here with the cache module's messages (the
/// TS reader validates the view inside `readQ3BrowserCache`).
fn cache_view_from_json(value: &serde_json::Value) -> Result<Q3BrowserCacheView, String> {
    let lists = value
        .get("lists")
        .and_then(|lists| lists.as_array())
        .ok_or_else(|| "Invalid browser cache array".to_string())?;
    let mut output = Vec::with_capacity(lists.len());
    for list in lists {
        let source = list
            .get("source")
            .and_then(|source| source.as_i64())
            .and_then(|source| i32::try_from(source).ok())
            .ok_or_else(|| "Invalid browser cache integer".to_string())?;
        let rows = list
            .get("rows")
            .and_then(|rows| rows.as_array())
            .ok_or_else(|| "Invalid browser cache array".to_string())?;
        let mut output_rows = Vec::with_capacity(rows.len());
        for row in rows {
            let integer = |field: &str| {
                row.get(field)
                    .and_then(|value| value.as_i64())
                    .and_then(|value| i32::try_from(value).ok())
                    .ok_or_else(|| "Invalid browser cache integer".to_string())
            };
            output_rows.push(Q3BrowserCacheRow {
                address: row
                    .get("address")
                    .and_then(address_from_json)
                    .ok_or_else(|| "Invalid browser cache object".to_string())?,
                name: row
                    .get("name")
                    .and_then(|name| name.as_str())
                    .ok_or_else(|| "Invalid browser cache text".to_string())?
                    .to_string(),
                visible: integer("visible")?,
                ping: integer("ping")?,
            });
        }
        output.push(Q3BrowserCacheList {
            source,
            rows: output_rows,
        });
    }
    Ok(Q3BrowserCacheView { lists: output })
}

impl<T: BrowserTransport> quake_network::q3_browser_view::Q3BrowserHost
    for StartupServerBrowser<T>
{
    fn entry_status(&self, address: &NetworkAddress) -> Option<ServerStatusView> {
        let entry = self.browser(BrowserProtocol::Q3).entry(address)?;
        entry.status.as_ref().map(q3_status_view)
    }

    fn request(&mut self, address: &NetworkAddress, now: i64, kind: &str) -> Option<u64> {
        let kind = DiscoveryRequestKind::parse(kind)?;
        let wire = wire_for(BrowserProtocol::Q3);
        let transport = &self.transport;
        let core = self
            .browsers
            .get_mut(&BrowserProtocol::Q3)
            .expect("browser core present");
        // TS passes a `null` timeout (never expires), which is
        // `Some(None)` in the core's two-level encoding.
        core.request(&wire, transport, address.clone(), now, kind, Some(None))
            .ok()
            .flatten()
    }

    fn request_result(&self, handle: u64) -> Option<DiscoveryResult> {
        match self.browser(BrowserProtocol::Q3).request_result(handle)? {
            DiscoveryRequestResult::Pending { .. } => Some(DiscoveryResult::Pending),
            DiscoveryRequestResult::Completed {
                status, ping_ms, ..
            } => Some(DiscoveryResult::Completed {
                status: q3_status_view(&status),
                ping_milliseconds: ping_ms,
            }),
            DiscoveryRequestResult::Expired { .. } => Some(DiscoveryResult::Expired),
            DiscoveryRequestResult::Cancelled { .. } => Some(DiscoveryResult::Cancelled),
        }
    }

    fn release_request(&mut self, handle: u64) {
        self.browser_mut(BrowserProtocol::Q3)
            .release_request(handle);
    }

    fn q3_list(&self, source: i32) -> Q3BrowserListState {
        let Some(source_key) = u8::try_from(source).ok() else {
            return Q3BrowserListState {
                addresses: Vec::new(),
                pending: false,
                generation: 0,
                reset_generation: 0,
            };
        };
        let Some(want) = q3_source(source_key) else {
            return Q3BrowserListState {
                addresses: Vec::new(),
                pending: false,
                generation: 0,
                reset_generation: 0,
            };
        };
        // The inherent `q3_list` caches snapshots behind
        // `&mut self`; the snapshot is a pure cache, so this
        // `&self` read computes the same addresses directly.
        let addresses = self
            .browser(BrowserProtocol::Q3)
            .list()
            .into_iter()
            .filter(|entry| entry.sources.contains(&want))
            .map(|entry| entry.address)
            .collect();
        Q3BrowserListState {
            addresses,
            pending: self
                .master
                .as_ref()
                .is_some_and(|master| master.source == source_key && !master.received),
            generation: self.list_generations[source_key as usize] as i64,
            reset_generation: self.list_resets[source_key as usize] as i64,
        }
    }

    fn resolve_q3(&mut self, text: &str) -> Option<NetworkAddress> {
        StartupServerBrowser::resolve_q3(self, text).ok().flatten()
    }

    fn add_q3(&mut self, source: i32, address: &NetworkAddress) {
        let source = u8::try_from(source)
            .ok()
            .filter(|source| q3_source(*source).is_some())
            .expect("Invalid Q3 browser source");
        StartupServerBrowser::add_q3(self, source, address.clone())
            .unwrap_or_else(|error| panic!("{error}"));
    }

    fn remove_q3(&mut self, source: i32, address: &NetworkAddress) {
        let source = u8::try_from(source)
            .ok()
            .filter(|source| q3_source(*source).is_some())
            .expect("Invalid Q3 browser source");
        StartupServerBrowser::remove_q3(self, source, address)
            .unwrap_or_else(|error| panic!("{error}"));
    }

    fn scan_q3(&mut self) {
        if self.closing || self.closed {
            panic!("Server browser is closed");
        }
        StartupServerBrowser::scan_q3(self);
    }

    fn request_q3_master(
        &mut self,
        source: i32,
        remote: &str,
        protocol: i32,
        keywords: &[String],
    ) -> Result<(), String> {
        let source = u8::try_from(source)
            .ok()
            .filter(|source| *source == 1 || *source == 2)
            .ok_or_else(|| "Invalid Q3 browser master source".to_string())?;
        StartupServerBrowser::request_q3_master(self, source, remote, protocol as i64, keywords)
    }

    fn load_q3_cache(&mut self) -> Result<Option<Q3BrowserCacheView>, String> {
        match StartupServerBrowser::load_q3_cache(self)? {
            Some(view) => Ok(Some(cache_view_from_json(&view)?)),
            None => Ok(None),
        }
    }

    fn save_q3_cache(&mut self, view: &Q3BrowserCacheView) -> Result<(), String> {
        StartupServerBrowser::save_q3_cache(self, cache_view_to_json(view))
    }

    fn assert_open(&self) -> Result<(), String> {
        if self.closing || self.closed {
            return Err("Server browser is closed".to_string());
        }
        Ok(())
    }
}
