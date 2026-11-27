//! Network common kernels. Ports of `src/network/common/endpoint.ts`
//! (port/address/private-host), `rcon-guard.ts`, `movement-budget.ts`,
//! and `diagnostics.ts`.

/// `portNumber`.
pub fn port_number(port: i32, allow_zero: bool) -> Result<i32, String> {
    if port < if allow_zero { 0 } else { 1 } || port > 65535 {
        return Err("Invalid network port".to_string());
    }
    Ok(port)
}

/// `ipv4Address` host check.
pub fn ipv4_host(host: [u8; 4]) -> [u8; 4] {
    host
}

/// `addressKey` for ipv4.
pub fn ipv4_key(host: [u8; 4], port: i32, include_port: bool) -> String {
    if include_port {
        format!("{}.{}.{}.{}:{}", host[0], host[1], host[2], host[3], port)
    } else {
        format!("{}.{}.{}.{}", host[0], host[1], host[2], host[3])
    }
}

/// `addressKey` for ipx.
pub fn ipx_key(network: u32, node: [u8; 6], port: i32, include_port: bool) -> String {
    let node_hex: String = node.iter().map(|b| format!("{b:02x}")).collect();
    if include_port {
        format!("ipx:{network:08x}:{node_hex}:{port}")
    } else {
        format!("ipx:{network:08x}:{node_hex}")
    }
}

/// `isPrivateHost` (loopback/RFC1918/link-local/ULA/mDNS).
pub fn is_private_host(hostname: &str) -> bool {
    let host = hostname.trim_matches(['[', ']']).to_ascii_lowercase();
    if host == "localhost"
        || host.ends_with(".localhost")
        || host.ends_with(".local")
        || host.ends_with(".internal")
    {
        return true;
    }
    let parts: Vec<&str> = host.split('.').collect();
    if parts.len() == 4
        && parts
            .iter()
            .all(|p| p.chars().all(|c| c.is_ascii_digit()) && !p.is_empty())
    {
        let a: u32 = parts[0].parse().unwrap_or(256);
        let b: u32 = parts[1].parse().unwrap_or(256);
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
            || host.starts_with("fc")
            || host.starts_with("fd")
            || host.starts_with("fe8")
            || host.starts_with("fe9")
            || host.starts_with("fea")
            || host.starts_with("feb")
            || host.starts_with("::ffff:");
    }
    false
}

/// `RconGuard` backoff (cap 60s, doubling from free attempts).
pub fn rcon_backoff_ms(failures: i32, free_attempts: i32) -> i64 {
    if failures < free_attempts {
        0
    } else {
        let shift = failures - free_attempts;
        (1000i64 << shift.min(6)).min(60000)
    }
}

/// `MovementBudget` step (cap 1800ms, refill 1.8/ms, cost ≥ 1).
pub struct MovementBudget {
    pub cap: f64,
    pub refill: f64,
    pub balance: f64,
    pub last: Option<i64>,
}

impl Default for MovementBudget {
    fn default() -> Self {
        Self::new()
    }
}

impl MovementBudget {
    pub fn new() -> Self {
        Self {
            cap: 1800.0,
            refill: 1.8,
            balance: 1800.0,
            last: None,
        }
    }

    pub fn admit(&mut self, milliseconds: f64, now: i64) -> bool {
        if let Some(last) = self.last {
            self.balance = self
                .cap
                .min(self.balance + ((now - last).max(0) as f64) * self.refill);
        }
        self.last = Some(now);
        let cost = milliseconds.max(1.0);
        if cost > self.balance {
            return false;
        }
        self.balance -= cost;
        true
    }
}

/// `printablePeerText`.
pub fn printable_peer_text(text: &str, limit: usize) -> String {
    let cleaned: String = text
        .chars()
        .map(|c| {
            if ('\u{0}'..='\u{8}').contains(&c)
                || ('\u{b}'..='\u{1f}').contains(&c)
                || c == '\u{7f}'
            {
                '?'
            } else {
                c
            }
        })
        .collect();
    cleaned.chars().take(limit).collect()
}

// ---------------------------------------------------------------------------
// Composition offer. Port of `src/network/common/session.ts`
// (`compositionIdentity`/`admitCompositionOffer` kernels; canonical form is
// the digest preimage).
pub const COMPOSITION_OFFER_MAGIC: &[u8; 4] = b"QTSU";
pub const COMPOSITION_OFFER_VERSION: u16 = 1;

pub fn composition_offer_header(payload_len: usize) -> Result<Vec<u8>, String> {
    if payload_len > u32::MAX as usize {
        return Err("Invalid unified composition version or length".to_string());
    }
    let mut bytes = vec![0u8; 10];
    bytes[0..4].copy_from_slice(COMPOSITION_OFFER_MAGIC);
    bytes[4..6].copy_from_slice(&COMPOSITION_OFFER_VERSION.to_le_bytes());
    bytes[6..10].copy_from_slice(&(payload_len as u32).to_le_bytes());
    Ok(bytes)
}

pub fn composition_offer_valid(bytes: &[u8]) -> Result<(), String> {
    if bytes.len() < 10 || &bytes[0..4] != COMPOSITION_OFFER_MAGIC {
        return Err("Not a unified composition offer".to_string());
    }
    let version = u16::from_le_bytes([bytes[4], bytes[5]]);
    let len = u32::from_le_bytes([bytes[6], bytes[7], bytes[8], bytes[9]]) as usize;
    if version != COMPOSITION_OFFER_VERSION || len != bytes.len() - 10 {
        return Err("Invalid unified composition version or length".to_string());
    }
    Ok(())
}

/// Wire admission reasons (composition digest / snapshot schema).
pub fn wire_admission_ok(composition_match: bool, schema_match: bool) -> Result<(), String> {
    let mut reasons = Vec::new();
    if !composition_match {
        reasons.push("Session composition differs");
    }
    if !schema_match {
        reasons.push("Snapshot schema differs");
    }
    if reasons.is_empty() {
        Ok(())
    } else {
        Err(reasons.join("; "))
    }
}

// ---------------------------------------------------------------------------
// Rank codec + download types. Ports of `services/rank-codec.ts` and
// `services/download-types.ts`.
pub const RANK_ASCII_ENCODING: &[u8; 64] =
    b"0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ[]";

/// `rankAsciiEncode` (3 bytes → 4 base-64 chars, NUL-terminated).
pub fn rank_ascii_encode(source: &[u8]) -> (String, usize) {
    let mut length = 0;
    let mut text = String::new();
    let mut index = 0;
    while index < source.len() {
        let first = source[index];
        let second = source.get(index + 1).copied().unwrap_or(0);
        let third = source.get(index + 2).copied().unwrap_or(0);
        let values = [
            first >> 2,
            ((first << 4) | (second >> 4)) & 63,
            ((second << 2) | (third >> 6)) & 63,
            third & 63,
        ];
        let count = if index + 2 < source.len() {
            4
        } else {
            ((source.len() - index) * 4) / 3 + 1
        };
        for value in &values[..count] {
            text.push(RANK_ASCII_ENCODING[*value as usize] as char);
            length += 1;
        }
        index += 3;
    }
    (text, length)
}

/// `rankEncodeGameId` (12-byte destination else leading NUL).
pub fn rank_encode_game_id(game_id: u64, buffer_len: usize) -> Option<Vec<u8>> {
    if buffer_len < 12 {
        return None;
    }
    let (text, _) = rank_ascii_encode(&game_id.to_le_bytes());
    Some(text.into_bytes())
}

/// Served download extensions (game assets only).
pub fn is_served_download_type(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    [
        ".bsp", ".ent", ".lit", ".loc", ".mdl", ".md2", ".md3", ".spr", ".sp2", ".lmp", ".wal",
        ".pcx", ".tga", ".png", ".jpg", ".jpeg", ".bmp", ".gif", ".wav", ".ogg", ".cin", ".dm2",
        ".txt",
    ]
    .iter()
    .any(|ext| lower.ends_with(ext))
}

// ---------------------------------------------------------------------------
// Admin. Port of `services/admin.ts` (IPv4 filters, rcon command slice).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Ipv4Filter {
    pub mask: u32,
    pub compare: u32,
}

/// `sourceIpv4Filter` (zero octets are wildcards).
pub fn source_ipv4_filter(text: &str) -> Option<Ipv4Filter> {
    let bytes = text.as_bytes();
    let mut octets = [0u8; 4];
    let mut mask_bytes = [0u8; 4];
    let mut cursor = 0usize;
    for index in 0..4 {
        let start = cursor;
        while cursor < bytes.len() && bytes[cursor].is_ascii_digit() {
            cursor += 1;
        }
        if start == cursor {
            return None;
        }
        let value = text[start..cursor].parse::<u32>().ok()? & 255;
        octets[index] = value as u8;
        if value != 0 {
            mask_bytes[index] = 255;
        }
        if cursor >= bytes.len() {
            break;
        }
        cursor += 1;
    }
    Some(Ipv4Filter {
        mask: u32::from_le_bytes(mask_bytes),
        compare: u32::from_le_bytes(octets),
    })
}

/// `cidrIpv4Filter`.
pub fn cidr_ipv4_filter(host: [u8; 4], prefix_bits: i32) -> Result<Ipv4Filter, String> {
    if !(0..=32).contains(&prefix_bits) {
        return Err("Invalid IPv4 prefix".to_string());
    }
    let mut mask_bytes = [0u8; 4];
    for (index, slot) in mask_bytes.iter_mut().enumerate() {
        let remaining = prefix_bits - (index * 8) as i32;
        *slot = if remaining >= 8 {
            255
        } else if remaining <= 0 {
            0
        } else {
            255u8 << (8 - remaining as u8)
        };
    }
    let mask = u32::from_le_bytes(mask_bytes);
    Ok(Ipv4Filter {
        mask,
        compare: u32::from_le_bytes(host) & mask,
    })
}

/// `q3RconCommand` (skip "rcon " + password token, cap 1023 chars).
pub fn q3_rcon_command(line: &str) -> String {
    let chars: Vec<char> = line.chars().collect();
    let mut cursor = 4usize.min(chars.len());
    while cursor < chars.len() && chars[cursor] == ' ' {
        cursor += 1;
    }
    while cursor < chars.len() && chars[cursor] != ' ' {
        cursor += 1;
    }
    while cursor < chars.len() && chars[cursor] == ' ' {
        cursor += 1;
    }
    let end = (cursor + 1023).min(chars.len());
    chars[cursor..end].iter().collect()
}

// ---------------------------------------------------------------------------
// IPX packets. Port of `src/network/common/ipx.ts` (header codec).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IpxPacket {
    pub from_network: u32,
    pub from_node: [u8; 6],
    pub from_port: u16,
    pub to_network: u32,
    pub to_node: [u8; 6],
    pub to_port: u16,
    pub packet_type: u8,
    pub hops: u8,
    pub payload: Vec<u8>,
}

fn write_ipx_address(bytes: &mut [u8], offset: usize, network: u32, node: &[u8; 6], port: u16) {
    bytes[offset..offset + 4].copy_from_slice(&network.to_be_bytes());
    bytes[offset + 4..offset + 10].copy_from_slice(node);
    bytes[offset + 10..offset + 12].copy_from_slice(&port.to_be_bytes());
}

fn read_ipx_address(bytes: &[u8], offset: usize) -> (u32, [u8; 6], u16) {
    let network = u32::from_be_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ]);
    let mut node = [0u8; 6];
    node.copy_from_slice(&bytes[offset + 4..offset + 10]);
    let port = u16::from_be_bytes([bytes[offset + 10], bytes[offset + 11]]);
    (network, node, port)
}

/// `encodeIpxPacket` (checksum-disabled form, 30-byte header).
pub fn encode_ipx_packet(packet: &IpxPacket) -> Result<Vec<u8>, String> {
    if packet.payload.len() > 65505 {
        return Err("Invalid IPX packet".to_string());
    }
    let length = packet.payload.len() + 30;
    let mut bytes = vec![0u8; length];
    bytes[0..2].copy_from_slice(&65535u16.to_be_bytes());
    bytes[2..4].copy_from_slice(&(length as u16).to_be_bytes());
    bytes[4] = packet.hops;
    bytes[5] = packet.packet_type;
    write_ipx_address(
        &mut bytes,
        6,
        packet.to_network,
        &packet.to_node,
        packet.to_port,
    );
    write_ipx_address(
        &mut bytes,
        18,
        packet.from_network,
        &packet.from_node,
        packet.from_port,
    );
    bytes[30..].copy_from_slice(&packet.payload);
    Ok(bytes)
}

/// `decodeIpxPacket`.
pub fn decode_ipx_packet(bytes: &[u8]) -> Option<IpxPacket> {
    if bytes.len() < 30 {
        return None;
    }
    if u16::from_be_bytes([bytes[0], bytes[1]]) != 65535
        || u16::from_be_bytes([bytes[2], bytes[3]]) as usize != bytes.len()
        || u16::from_be_bytes([bytes[16], bytes[17]]) == 0
        || u16::from_be_bytes([bytes[28], bytes[29]]) == 0
    {
        return None;
    }
    let (to_network, to_node, to_port) = read_ipx_address(bytes, 6);
    let (from_network, from_node, from_port) = read_ipx_address(bytes, 18);
    Some(IpxPacket {
        from_network,
        from_node,
        from_port,
        to_network,
        to_node,
        to_port,
        packet_type: bytes[5],
        hops: bytes[4],
        payload: bytes[30..].to_vec(),
    })
}

// ---------------------------------------------------------------------------
// Online accounts/lobbies. Port of `services/online.ts` (identity validation
// kernels; PBKDF2 hashing is provider-side).
/// `account:<32 hex>` shape.
pub fn account_id_ok(id: &str) -> bool {
    id.strip_prefix("account:")
        .is_some_and(|hex| hex.len() == 32 && hex.chars().all(|c| c.is_ascii_hexdigit()))
}

/// `lobby:<hex>` shape.
pub fn lobby_id_ok(id: &str) -> bool {
    id.strip_prefix("lobby:")
        .is_some_and(|hex| !hex.is_empty() && hex.chars().all(|c| c.is_ascii_hexdigit()))
}

/// `access:<64 hex>` shape.
pub fn access_token_ok(token: &str) -> bool {
    token
        .strip_prefix("access:")
        .is_some_and(|hex| hex.len() == 64 && hex.chars().all(|c| c.is_ascii_hexdigit()))
}

/// Lobby creation bounds (capacity ≥ 1, seats 1..capacity, nonempty name).
pub fn lobby_creation_ok(capacity: i32, seats: i32, name: &str) -> Result<(), String> {
    if capacity < 1 || seats < 1 || seats > capacity || name.trim().is_empty() {
        Err("Lobby capacity, seats and name are invalid".to_string())
    } else {
        Ok(())
    }
}

/// Lobby phases (open/starting/playing).
pub fn lobby_phase(phase: &str) -> bool {
    ["open", "starting", "playing"].contains(&phase)
}

/// Register-account gate (nonempty name/password, unused name).
pub fn account_registration_ok(name: &str, password: &str, taken: bool) -> Result<(), String> {
    if name.trim().is_empty() || password.is_empty() || taken {
        Err("Account requires an unused name and a password".to_string())
    } else {
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Discovery. Port of `services/discovery.ts`
// (`DiscoverySource`/request kinds, `ServerBrowser`,
// `MasterHeartbeat`). Wire encoding and packet sending ride the
// [`DiscoveryWire`] / [`PacketSender`] seams (host remainder for
// sockets); the browser state machine, request lifecycle, and
// heartbeat pacing are the live layer here.
use crate::endpoint::{address_key, NetworkAddress};
use std::collections::{BTreeMap, HashMap};

/// Discovery sources (lan/master/secondary-master/favorite/direct).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiscoverySource {
    Lan,
    Master,
    SecondaryMaster,
    Favorite,
    Direct,
}

impl DiscoverySource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Lan => "lan",
            Self::Master => "master",
            Self::SecondaryMaster => "secondary-master",
            Self::Favorite => "favorite",
            Self::Direct => "direct",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "lan" => Some(Self::Lan),
            "master" => Some(Self::Master),
            "secondary-master" => Some(Self::SecondaryMaster),
            "favorite" => Some(Self::Favorite),
            "direct" => Some(Self::Direct),
            _ => None,
        }
    }
}

/// Discovery sources (lan/master/secondary-master/favorite/direct).
pub fn discovery_source(source: &str) -> bool {
    DiscoverySource::parse(source).is_some()
}

/// Discovery request kinds (info/status).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiscoveryRequestKind {
    Info,
    Status,
}

impl DiscoveryRequestKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Info => "info",
            Self::Status => "status",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "info" => Some(Self::Info),
            "status" => Some(Self::Status),
            _ => None,
        }
    }
}

/// Discovery request kinds (info/status).
pub fn discovery_request_kind(kind: &str) -> bool {
    DiscoveryRequestKind::parse(kind).is_some()
}

/// `DiscoveryWire` in `services/discovery.ts`: per-game codecs
/// retain source text/opcodes; this table never guesses a game's
/// protocol (callers supply the codec).
pub trait DiscoveryWire {
    fn query(&self, kind: DiscoveryRequestKind, challenge: &str) -> Vec<u8>;
    fn master_query(&self) -> Vec<u8>;
    fn heartbeat(&self, active: bool) -> Vec<u8>;
}

/// `PacketSender` in `services/discovery.ts`.
pub trait PacketSender {
    fn send(&self, to: &NetworkAddress, bytes: &[u8]) -> bool;
}

/// One status player row (`ServerStatus.playerDetails[]`).
#[derive(Clone, Debug, PartialEq)]
pub struct StatusPlayer {
    pub name: String,
    pub score: i64,
    pub ping: i64,
}

/// `ServerStatus` in `services/discovery.ts`. `wire` is the wire
/// selection name (`WireSelection`); the codec producing it stays
/// host-provided.
#[derive(Clone, Debug, PartialEq)]
pub struct ServerStatus {
    pub name: String,
    pub map: String,
    pub players: i64,
    pub max_players: i64,
    pub rules: BTreeMap<String, String>,
    pub player_details: Vec<StatusPlayer>,
    pub wire: String,
}

/// `BrowserEntry` in `services/discovery.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct BrowserEntry {
    pub address: NetworkAddress,
    pub sources: Vec<DiscoverySource>,
    pub status: Option<ServerStatus>,
    pub ping_ms: Option<i64>,
    pub updated_at: i64,
}

/// `DiscoveryRequestHandle` (`symbol` in TS; `u64` here).
pub type DiscoveryRequestHandle = u64;

/// `DiscoveryRequestResult` in `services/discovery.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum DiscoveryRequestResult {
    Pending {
        address: NetworkAddress,
        request_kind: DiscoveryRequestKind,
        sent_at: i64,
    },
    Completed {
        address: NetworkAddress,
        request_kind: DiscoveryRequestKind,
        sent_at: i64,
        status: ServerStatus,
        ping_ms: i64,
        completed_at: i64,
    },
    Expired {
        address: NetworkAddress,
        request_kind: DiscoveryRequestKind,
        sent_at: i64,
    },
    Cancelled {
        address: NetworkAddress,
        request_kind: DiscoveryRequestKind,
        sent_at: i64,
    },
}

#[derive(Clone, Debug)]
struct PendingQuery {
    handle: DiscoveryRequestHandle,
    #[allow(dead_code)]
    challenge: String,
    address: NetworkAddress,
    request_kind: DiscoveryRequestKind,
    sent_at: i64,
    retain_result: bool,
    timeout_ms: Option<Option<i64>>,
}

#[derive(Clone, Debug)]
struct PendingBroadcast {
    #[allow(dead_code)]
    challenge: String,
    sent_at: i64,
}

fn browser_key(address: &NetworkAddress) -> String {
    address_key(address, true)
}

/// Encodes one address as the TS `NetworkAddress` JSON object
/// (`restoreFavorites` shape). Hand-rolled: `quake-network` has no
/// `serde_json` dependency (Cargo.toml is out of scope).
fn address_to_json_text(address: &NetworkAddress) -> String {
    match address {
        NetworkAddress::Loopback { id } => format!("{{\"kind\":\"loopback\",\"id\":\"{id}\"}}"),
        NetworkAddress::Ipv4 { host, port } => format!(
            "{{\"kind\":\"ipv4\",\"host\":[{},{},{},{}],\"port\":{port}}}",
            host[0], host[1], host[2], host[3]
        ),
        NetworkAddress::Ipv6 { host, port } => format!("{{\"kind\":\"ipv6\",\"host\":\"{host}\",\"port\":{port}}}"),
        NetworkAddress::Ipx { network, node, port } => format!(
            "{{\"kind\":\"ipx\",\"network\":{network},\"node\":[{},{},{},{},{},{}],\"port\":{port}}}",
            node[0], node[1], node[2], node[3], node[4], node[5]
        ),
    }
}

/// Extracts a `"field":"value"` string field from one address object.
fn json_string_field(object: &str, field: &str) -> Option<String> {
    let marker = format!("\"{field}\"");
    let start = object.find(&marker)? + marker.len();
    let rest = object[start..].trim_start();
    let rest = rest.strip_prefix(':')?.trim_start();
    let rest = rest.strip_prefix('"')?;
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}

/// Extracts a `"field":number` numeric field from one address object.
fn json_number_field(object: &str, field: &str) -> Option<u64> {
    let marker = format!("\"{field}\"");
    let start = object.find(&marker)? + marker.len();
    let rest = object[start..].trim_start();
    let rest = rest.strip_prefix(':')?.trim_start();
    let mut digits = String::new();
    for ch in rest.chars() {
        if ch.is_ascii_digit() {
            digits.push(ch);
        } else if digits.is_empty() {
            return None;
        } else {
            break;
        }
    }
    if digits.is_empty() {
        None
    } else {
        digits.parse().ok()
    }
}

/// Extracts a `"field":[n,n,...]` integer-array field.
fn json_int_array_field(object: &str, field: &str) -> Option<Vec<u64>> {
    let marker = format!("\"{field}\"");
    let start = object.find(&marker)? + marker.len();
    let rest = object[start..].trim_start();
    let rest = rest.strip_prefix(':')?.trim_start();
    let rest = rest.strip_prefix('[')?;
    let end = rest.find(']')?;
    let body = &rest[..end];
    if body.trim().is_empty() {
        return Some(Vec::new());
    }
    body.split(',')
        .map(|part| part.trim().parse::<u64>().ok())
        .collect::<Option<Vec<u64>>>()
}

/// Splits the top-level `[...]` array into its `{...}` objects.
fn split_address_objects(text: &str) -> Result<Vec<String>, String> {
    let trimmed = text.trim();
    if !trimmed.starts_with('[') || !trimmed.ends_with(']') {
        return Err("Invalid favorites save".to_string());
    }
    let inner = trimmed[1..trimmed.len() - 1].trim();
    if inner.is_empty() {
        return Ok(Vec::new());
    }
    let mut objects = Vec::new();
    let mut depth = 0usize;
    let mut start: Option<usize> = None;
    for (index, ch) in inner.char_indices() {
        match ch {
            '{' => {
                if depth == 0 {
                    start = Some(index);
                }
                depth += 1;
            }
            '}' => {
                depth = depth
                    .checked_sub(1)
                    .ok_or_else(|| "Invalid favorites save".to_string())?;
                if depth == 0 {
                    let begin = start
                        .take()
                        .ok_or_else(|| "Invalid favorites save".to_string())?;
                    objects.push(inner[begin..=index].to_string());
                }
            }
            _ => {}
        }
    }
    if depth != 0 {
        return Err("Invalid favorites save".to_string());
    }
    Ok(objects)
}

fn address_from_json_text(object: &str) -> Result<NetworkAddress, String> {
    let kind =
        json_string_field(object, "kind").ok_or_else(|| "Invalid favorites save".to_string())?;
    match kind.as_str() {
        "loopback" => {
            let id = json_string_field(object, "id")
                .filter(|id| !id.is_empty())
                .ok_or_else(|| "Invalid favorites save".to_string())?;
            Ok(NetworkAddress::Loopback { id })
        }
        "ipv4" => {
            let host = json_int_array_field(object, "host")
                .ok_or_else(|| "Invalid favorites save".to_string())?;
            if host.len() != 4 || host.iter().any(|byte| *byte > 255) {
                return Err("Invalid favorites save".to_string());
            }
            let mut octets = [0u8; 4];
            for (index, byte) in host.iter().enumerate() {
                octets[index] = *byte as u8;
            }
            let port = json_number_field(object, "port")
                .ok_or_else(|| "Invalid favorites save".to_string())?;
            if !(1..=65535).contains(&port) {
                return Err("Invalid favorites save".to_string());
            }
            Ok(NetworkAddress::Ipv4 {
                host: octets,
                port: port as u16,
            })
        }
        "ipv6" => {
            let host = json_string_field(object, "host")
                .ok_or_else(|| "Invalid favorites save".to_string())?;
            let port = json_number_field(object, "port")
                .ok_or_else(|| "Invalid favorites save".to_string())?;
            if !(1..=65535).contains(&port) {
                return Err("Invalid favorites save".to_string());
            }
            Ok(NetworkAddress::Ipv6 {
                host,
                port: port as u16,
            })
        }
        "ipx" => {
            let network = json_number_field(object, "network")
                .ok_or_else(|| "Invalid favorites save".to_string())?
                as u32;
            let node = json_int_array_field(object, "node")
                .ok_or_else(|| "Invalid favorites save".to_string())?;
            if node.len() != 6 || node.iter().any(|byte| *byte > 255) {
                return Err("Invalid favorites save".to_string());
            }
            let mut bytes = [0u8; 6];
            for (index, byte) in node.iter().enumerate() {
                bytes[index] = *byte as u8;
            }
            let port = json_number_field(object, "port")
                .ok_or_else(|| "Invalid favorites save".to_string())?;
            if !(1..=65535).contains(&port) {
                return Err("Invalid favorites save".to_string());
            }
            Ok(NetworkAddress::Ipx {
                network,
                node: bytes,
                port: port as u16,
            })
        }
        _ => Err("Invalid favorites save".to_string()),
    }
}

/// `ServerBrowser` in `services/discovery.ts`: entry table,
/// in-flight request/broadcast tracking, challenge matching, and
/// favorites persistence. Codecs never guess a game's protocol;
/// the injected [`DiscoveryWire`] supplies every payload.
pub struct ServerBrowser {
    entries: HashMap<String, BrowserEntry>,
    queries: HashMap<DiscoveryRequestHandle, PendingQuery>,
    results: HashMap<DiscoveryRequestHandle, DiscoveryRequestResult>,
    broadcasts: HashMap<String, PendingBroadcast>,
    sequence: u64,
    next_handle: DiscoveryRequestHandle,
}

impl ServerBrowser {
    pub fn new() -> Self {
        Self {
            entries: HashMap::new(),
            queries: HashMap::new(),
            results: HashMap::new(),
            broadcasts: HashMap::new(),
            sequence: 0,
            next_handle: 1,
        }
    }

    pub fn add(
        &mut self,
        address: NetworkAddress,
        source: DiscoverySource,
        now: i64,
    ) -> BrowserEntry {
        let key = browser_key(&address);
        let entry = match self.entries.get(&key) {
            None => BrowserEntry {
                address: address.clone(),
                sources: vec![source],
                status: None,
                ping_ms: None,
                updated_at: now,
            },
            Some(previous) => {
                let mut sources = previous.sources.clone();
                if !sources.contains(&source) {
                    sources.push(source);
                }
                BrowserEntry {
                    address: previous.address.clone(),
                    sources,
                    status: previous.status.clone(),
                    ping_ms: previous.ping_ms,
                    updated_at: previous.updated_at,
                }
            }
        };
        self.entries.insert(key, entry.clone());
        entry
    }

    pub fn remove_source(&mut self, address: &NetworkAddress, source: DiscoverySource) {
        let key = browser_key(address);
        let Some(entry) = self.entries.remove(&key) else {
            return;
        };
        let sources: Vec<DiscoverySource> = entry
            .sources
            .into_iter()
            .filter(|item| *item != source)
            .collect();
        if !sources.is_empty() {
            self.entries.insert(
                key,
                BrowserEntry {
                    address: entry.address.clone(),
                    sources,
                    status: entry.status,
                    ping_ms: entry.ping_ms,
                    updated_at: entry.updated_at,
                },
            );
        }
    }

    pub fn remove_favorite(&mut self, address: &NetworkAddress) {
        self.remove_source(address, DiscoverySource::Favorite);
    }

    pub fn restore_entry(&mut self, entry: BrowserEntry) {
        let key = browser_key(&entry.address);
        match self.entries.remove(&key) {
            None => {
                self.entries.insert(key, entry);
            }
            Some(existing) => {
                let mut sources = existing.sources.clone();
                for source in &entry.sources {
                    if !sources.contains(source) {
                        sources.push(*source);
                    }
                }
                let merged = if existing.status.is_none() {
                    BrowserEntry {
                        address: existing.address.clone(),
                        sources,
                        status: entry.status,
                        ping_ms: entry.ping_ms,
                        updated_at: entry.updated_at,
                    }
                } else {
                    BrowserEntry {
                        address: existing.address.clone(),
                        sources,
                        ..existing
                    }
                };
                self.entries.insert(key, merged);
            }
        }
    }

    pub fn entry(&self, address: &NetworkAddress) -> Option<BrowserEntry> {
        self.entries.get(&browser_key(address)).cloned()
    }

    pub fn list(&self) -> Vec<BrowserEntry> {
        self.entries.values().cloned().collect()
    }

    pub fn size(&self) -> usize {
        self.entries.len()
    }

    pub fn pending_requests(&self) -> usize {
        self.queries.len()
    }

    fn start_request(
        &mut self,
        wire: &impl DiscoveryWire,
        transport: &impl PacketSender,
        address: NetworkAddress,
        now: i64,
        kind: DiscoveryRequestKind,
        retain_result: bool,
        timeout_ms: Option<Option<i64>>,
    ) -> Option<DiscoveryRequestHandle> {
        let handle = self.next_handle;
        self.next_handle += 1;
        self.sequence += 1;
        let challenge = self.sequence.to_string();
        self.queries.insert(
            handle,
            PendingQuery {
                handle,
                challenge: challenge.clone(),
                address: address.clone(),
                request_kind: kind,
                sent_at: now,
                retain_result,
                timeout_ms,
            },
        );
        if retain_result {
            self.results.insert(
                handle,
                DiscoveryRequestResult::Pending {
                    address: address.clone(),
                    request_kind: kind,
                    sent_at: now,
                },
            );
        }
        if transport.send(&address, &wire.query(kind, &challenge)) {
            Some(handle)
        } else {
            self.queries.remove(&handle);
            self.results.remove(&handle);
            None
        }
    }

    fn finish_request(&mut self, pending: &PendingQuery, result: DiscoveryRequestResult) {
        self.queries.remove(&pending.handle);
        if pending.retain_result {
            self.results.insert(pending.handle, result);
        }
    }

    /// `query()` in `services/discovery.ts`: background (non-retained)
    /// request; replaces an identical in-flight background query.
    pub fn query(
        &mut self,
        wire: &impl DiscoveryWire,
        transport: &impl PacketSender,
        address: NetworkAddress,
        now: i64,
        kind: DiscoveryRequestKind,
    ) -> bool {
        let key = browser_key(&address);
        let stale: Vec<DiscoveryRequestHandle> = self
            .queries
            .values()
            .filter(|pending| {
                !pending.retain_result
                    && pending.request_kind == kind
                    && browser_key(&pending.address) == key
            })
            .map(|pending| pending.handle)
            .collect();
        for handle in stale {
            self.queries.remove(&handle);
            self.results.remove(&handle);
        }
        self.start_request(wire, transport, address, now, kind, false, None)
            .is_some()
    }

    /// `request()` in `services/discovery.ts`: retained request;
    /// adopts an identical in-flight background query instead of a
    /// second challenge.
    pub fn request(
        &mut self,
        wire: &impl DiscoveryWire,
        transport: &impl PacketSender,
        address: NetworkAddress,
        now: i64,
        kind: DiscoveryRequestKind,
        timeout_ms: Option<Option<i64>>,
    ) -> Result<Option<DiscoveryRequestHandle>, String> {
        if let Some(Some(timeout)) = timeout_ms {
            if timeout < 0 {
                return Err("Invalid discovery request timeout".to_string());
            }
        }
        let key = browser_key(&address);
        let adopt = self
            .queries
            .values()
            .find(|pending| {
                !pending.retain_result
                    && pending.request_kind == kind
                    && browser_key(&pending.address) == key
            })
            .map(|pending| pending.handle);
        if let Some(handle) = adopt {
            if let Some(pending) = self.queries.get_mut(&handle) {
                pending.retain_result = true;
                pending.timeout_ms = timeout_ms;
                let result = DiscoveryRequestResult::Pending {
                    address: pending.address.clone(),
                    request_kind: pending.request_kind,
                    sent_at: pending.sent_at,
                };
                self.results.insert(handle, result);
            }
            return Ok(Some(handle));
        }
        Ok(self.start_request(wire, transport, address, now, kind, true, timeout_ms))
    }

    pub fn request_result(&self, handle: DiscoveryRequestHandle) -> Option<DiscoveryRequestResult> {
        self.results.get(&handle).cloned()
    }

    pub fn cancel_request(&mut self, handle: DiscoveryRequestHandle) -> bool {
        let Some(pending) = self.queries.get(&handle).cloned() else {
            return false;
        };
        self.finish_request(
            &pending,
            DiscoveryRequestResult::Cancelled {
                address: pending.address.clone(),
                request_kind: pending.request_kind,
                sent_at: pending.sent_at,
            },
        );
        true
    }

    pub fn release_request(&mut self, handle: DiscoveryRequestHandle) {
        self.queries.remove(&handle);
        self.results.remove(&handle);
    }

    /// `receive()` in `services/discovery.ts`: challenge-matched
    /// direct replies, broadcast-window replies, and bounded
    /// unsolicited LAN entries.
    pub fn receive(
        &mut self,
        address: NetworkAddress,
        status: ServerStatus,
        challenge: Option<&str>,
        now: i64,
        kind: Option<DiscoveryRequestKind>,
    ) -> bool {
        let key = browser_key(&address);
        let direct: Vec<PendingQuery> = self
            .queries
            .values()
            .filter(|query| {
                browser_key(&query.address) == key
                    && kind.is_none_or(|want| query.request_kind == want)
                    && challenge.is_none_or(|want| query.challenge == want)
            })
            .cloned()
            .collect();
        if direct.len() > 1 {
            return false;
        }
        let broadcast = if kind == Some(DiscoveryRequestKind::Status) {
            None
        } else {
            match challenge {
                None => self.broadcasts.values().last().cloned(),
                Some(want) => self.broadcasts.get(want).cloned(),
            }
        };
        let pending_sent_at = direct
            .first()
            .map(|pending| pending.sent_at)
            .or_else(|| broadcast.map(|pending| pending.sent_at));
        let Some(pending_sent_at) = pending_sent_at else {
            return false;
        };
        let direct_pending = direct.first().cloned();
        if direct_pending.is_none()
            && !self.entries.contains_key(&key)
            && self.entries.len() >= 4096
        {
            return false;
        }
        let ping_ms = (now - pending_sent_at).max(0);
        let current = match &direct_pending {
            None => self.add(address.clone(), DiscoverySource::Lan, now),
            Some(_) => self
                .entries
                .get(&key)
                .cloned()
                .unwrap_or_else(|| self.add(address.clone(), DiscoverySource::Direct, now)),
        };
        self.entries.insert(
            key,
            BrowserEntry {
                address: current.address.clone(),
                sources: current.sources.clone(),
                status: Some(status.clone()),
                ping_ms: Some(ping_ms),
                updated_at: now,
            },
        );
        if let Some(direct_pending) = direct_pending {
            self.finish_request(
                &direct_pending,
                DiscoveryRequestResult::Completed {
                    address: direct_pending.address.clone(),
                    request_kind: direct_pending.request_kind,
                    sent_at: direct_pending.sent_at,
                    status,
                    ping_ms,
                    completed_at: now,
                },
            );
        }
        true
    }

    pub fn query_master(
        &self,
        wire: &impl DiscoveryWire,
        transport: &impl PacketSender,
        address: &NetworkAddress,
    ) -> bool {
        transport.send(address, &wire.master_query())
    }

    pub fn receive_master(&mut self, addresses: &[NetworkAddress], now: i64) {
        for address in addresses {
            self.add(address.clone(), DiscoverySource::Master, now);
        }
    }

    pub fn broadcast(
        &mut self,
        wire: &impl DiscoveryWire,
        transport: &impl PacketSender,
        addresses: &[NetworkAddress],
        now: i64,
    ) -> usize {
        self.sequence += 1;
        let challenge = self.sequence.to_string();
        self.broadcasts.insert(
            challenge.clone(),
            PendingBroadcast {
                challenge: challenge.clone(),
                sent_at: now,
            },
        );
        let mut sent = 0;
        for address in addresses {
            if transport.send(address, &wire.query(DiscoveryRequestKind::Info, &challenge)) {
                sent += 1;
            }
        }
        if sent == 0 {
            self.broadcasts.remove(&challenge);
        }
        sent
    }

    pub fn expire_queries(&mut self, now: i64, default_timeout_ms: i64) -> Vec<NetworkAddress> {
        let stale_broadcasts: Vec<String> = self
            .broadcasts
            .iter()
            .filter(|(_, broadcast)| now - broadcast.sent_at >= default_timeout_ms)
            .map(|(key, _)| key.clone())
            .collect();
        for key in stale_broadcasts {
            self.broadcasts.remove(&key);
        }
        let mut expired: Vec<NetworkAddress> = Vec::new();
        let pending: Vec<PendingQuery> = self.queries.values().cloned().collect();
        for query in pending {
            let timeout = match query.timeout_ms {
                None => default_timeout_ms,
                Some(None) => continue,
                Some(Some(timeout)) => timeout,
            };
            if now - query.sent_at < timeout {
                continue;
            }
            let key = browser_key(&query.address);
            if let Some(entry) = self.entries.get(&key) {
                if !expired.iter().any(|address| browser_key(address) == key) {
                    expired.push(entry.address.clone());
                }
            }
            self.finish_request(
                &query,
                DiscoveryRequestResult::Expired {
                    address: query.address.clone(),
                    request_kind: query.request_kind,
                    sent_at: query.sent_at,
                },
            );
        }
        expired
    }

    pub fn favorite_addresses(&self) -> Vec<NetworkAddress> {
        self.entries
            .values()
            .filter(|entry| entry.sources.contains(&DiscoverySource::Favorite))
            .map(|entry| entry.address.clone())
            .collect()
    }

    pub fn save_favorites(&self) -> String {
        let addresses: Vec<String> = self
            .favorite_addresses()
            .iter()
            .map(address_to_json_text)
            .collect();
        format!("[{}]", addresses.join(","))
    }

    pub fn restore_favorites(&mut self, text: &str) -> Result<(), String> {
        let objects = split_address_objects(text)?;
        let addresses: Vec<NetworkAddress> = objects
            .iter()
            .map(|object| address_from_json_text(object))
            .collect::<Result<Vec<_>, _>>()?;
        for address in self.favorite_addresses() {
            self.remove_favorite(&address);
        }
        for address in addresses {
            self.add(address, DiscoverySource::Favorite, 0);
        }
        Ok(())
    }
}

impl Default for ServerBrowser {
    fn default() -> Self {
        Self::new()
    }
}

/// `MasterHeartbeat` (5-minute interval; force bypasses the gate).
pub struct MasterHeartbeat {
    pub interval_ms: i64,
    pub next_time: i64,
}

impl Default for MasterHeartbeat {
    fn default() -> Self {
        Self::new()
    }
}

impl MasterHeartbeat {
    pub fn new() -> Self {
        Self {
            interval_ms: 300_000,
            next_time: i64::MIN,
        }
    }

    /// Returns true when a heartbeat is due (and advances the timer).
    pub fn due(&mut self, now: i64, force: bool) -> bool {
        if !force && now < self.next_time {
            return false;
        }
        self.next_time = now + self.interval_ms;
        true
    }

    /// `send()` in `services/discovery.ts`: paces masters at the
    /// 5-minute interval (`due` gate), then heartbeats every master.
    pub fn send(
        &mut self,
        wire: &impl DiscoveryWire,
        transport: &impl PacketSender,
        masters: &[NetworkAddress],
        now: i64,
        active: bool,
        force: bool,
    ) -> usize {
        if !self.due(now, force) {
            return 0;
        }
        let packet = wire.heartbeat(active);
        masters
            .iter()
            .filter(|address| transport.send(address, &packet))
            .count()
    }
}

// ---------------------------------------------------------------------------
// Reliable channels. Port of `src/network/common/reliability.ts`
// (`ToggleReliableChannel` kernels).
pub fn flip_bit(bit: i32) -> i32 {
    if bit == 0 {
        1
    } else {
        0
    }
}

/// Receive acceptance (sequence > incoming).
pub fn toggle_receive_ok(sequence: i32, incoming: i32) -> Result<i32, String> {
    if sequence <= incoming {
        Err("sequence".to_string())
    } else {
        Ok(sequence - incoming - 1)
    }
}

/// Outgoing advancement bound.
pub fn advance_outgoing(sequence: i32, outgoing: i32) -> Result<i32, String> {
    if !(outgoing..=0x7fff_ffff).contains(&sequence) {
        Err("Invalid outgoing sequence advancement".to_string())
    } else {
        Ok(sequence)
    }
}

/// Queue bound (pending + payload ≤ capacity).
pub fn queue_ok(pending: usize, payload: usize, capacity: usize) -> Result<(), String> {
    if pending + payload > capacity {
        Err("Reliable message overflow".to_string())
    } else {
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// SOCKS5 datagrams. Port of `src/network/common/socks.ts`
// (`socksDatagram`/`readSocksDatagram`).
/// Credential bytes (≤255, non-NUL).
pub fn socks_credential_bytes(text: &str) -> Result<Vec<u8>, String> {
    if text.len() > 255 {
        return Err("SOCKS credential exceeds 255 bytes".to_string());
    }
    let mut bytes = Vec::with_capacity(text.len());
    for character in text.chars() {
        let value = character as u32;
        if value == 0 || value > 255 {
            return Err("SOCKS credentials require non-NUL source bytes".to_string());
        }
        bytes.push(value as u8);
    }
    Ok(bytes)
}

/// SOCKS5 UDP datagram (10-byte IPv4 header).
pub fn socks_datagram(host: [u8; 4], port: u16, payload: &[u8]) -> Vec<u8> {
    let mut bytes = vec![0u8; payload.len() + 10];
    bytes[3] = 1;
    bytes[4..8].copy_from_slice(&host);
    bytes[8..10].copy_from_slice(&port.to_be_bytes());
    bytes[10..].copy_from_slice(payload);
    bytes
}

/// SOCKS5 datagram decode (reserved 3 + atyp 1).
pub fn read_socks_datagram(bytes: &[u8]) -> Option<([u8; 4], u16, Vec<u8>)> {
    if bytes.len() < 10 || bytes[0] != 0 || bytes[1] != 0 || bytes[2] != 0 || bytes[3] != 1 {
        return None;
    }
    let mut host = [0u8; 4];
    host.copy_from_slice(&bytes[4..8]);
    let port = u16::from_be_bytes([bytes[8], bytes[9]]);
    Some((host, port, bytes[10..].to_vec()))
}

// ---------------------------------------------------------------------------
// Datagram limits. Port of `src/network/common/transport.ts`
// (`PacketQueue` admission kernels).
/// Datagram limits (max bytes, queue packets).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DatagramLimits {
    pub max_bytes: usize,
    pub queue_packets: usize,
}

pub const Q3_DATAGRAM_LIMITS: DatagramLimits = DatagramLimits {
    max_bytes: 16383,
    queue_packets: 256,
};
pub const Q2_DATAGRAM_LIMITS: DatagramLimits = DatagramLimits {
    max_bytes: 4096,
    queue_packets: 256,
};
pub const UNIFIED_DATAGRAM_LIMITS: DatagramLimits = DatagramLimits {
    max_bytes: 65507,
    queue_packets: 256,
};

/// Limits validation.
pub fn datagram_limits_ok(limits: &DatagramLimits) -> Result<(), String> {
    if limits.max_bytes < 1 || limits.queue_packets < 1 {
        Err("Invalid datagram limits".to_string())
    } else {
        Ok(())
    }
}

/// Queue admission (0 packet, 1 dropped-oversize, 2 dropped-overflow).
pub fn queue_admit(
    payload_len: usize,
    truncated: bool,
    limits: &DatagramLimits,
    queue_len: usize,
) -> i32 {
    if truncated || payload_len > limits.max_bytes {
        return 1;
    }
    if queue_len >= limits.queue_packets {
        return 2;
    }
    0
}

// ---------------------------------------------------------------------------
// Q2 protocol versions. Port of `src/network/q2/constants.ts` (protocol
// version bands).
pub const Q2_PROTOCOL_VERSION: i32 = 34;
pub const Q2_PROTOCOL_VERSION_RERELEASE: i32 = 1038;
pub const Q2_PROTOCOL_VERSION_RERELEASE_CLASSIC: i32 = 4038;
pub const Q2_PROTOCOL_VERSION_R1Q2: i32 = 35;
pub const Q2_PROTOCOL_VERSION_R1Q2_MINIMUM: i32 = 1903;
pub const Q2_PROTOCOL_VERSION_R1Q2_UCMD: i32 = 1904;
pub const Q2_PROTOCOL_VERSION_R1Q2_LONG_SOLID: i32 = 1905;
pub const Q2_PROTOCOL_VERSION_R1Q2_CURRENT: i32 = 1905;
pub const Q2_PROTOCOL_VERSION_Q2PRO: i32 = 36;
pub const Q2_PROTOCOL_VERSION_Q2PRO_MINIMUM: i32 = 1015;
pub const Q2_PROTOCOL_VERSION_Q2PRO_SERVER_STATE: i32 = 1019;
pub const Q2_PROTOCOL_VERSION_Q2PRO_CURRENT: i32 = 1019;

/// Protocol family (0 vanilla, 1 r1q2, 2 q2pro, 3 rerelease, 4 other).
pub fn q2_protocol_family(version: i32) -> i32 {
    match version {
        34 => 0,
        35 | 1903..=1905 => 1,
        36 | 1015..=1019 => 2,
        1038 | 4038 => 3,
        _ => 4,
    }
}

/// R1Q2 long-solid gate.
pub fn q2_long_solid(version: i32) -> bool {
    version >= Q2_PROTOCOL_VERSION_R1Q2_LONG_SOLID
}

/// Q2PRO server-state gate.
pub fn q2pro_server_state(version: i32) -> bool {
    version >= Q2_PROTOCOL_VERSION_Q2PRO_SERVER_STATE
}

// ---------------------------------------------------------------------------
// Q1 protocol constants. Port of `src/network/q1/constants.ts`
// (PROTOCOL_VERSION, U_* update bits, SU_* stat bits, sound bits).
pub const Q1_PROTOCOL_VERSION: i32 = 15;
pub const U_MOREBITS: u32 = 1 << 0;
pub const U_ORIGIN1: u32 = 1 << 1;
pub const U_ORIGIN2: u32 = 1 << 2;
pub const U_ORIGIN3: u32 = 1 << 3;
pub const U_ANGLE2: u32 = 1 << 4;
pub const U_NOLERP: u32 = 1 << 5;
pub const U_FRAME: u32 = 1 << 6;
pub const U_SIGNAL: u32 = 1 << 7;
pub const U_ANGLE1: u32 = 1 << 8;
pub const U_ANGLE3: u32 = 1 << 9;
pub const U_MODEL: u32 = 1 << 10;
pub const U_COLORMAP: u32 = 1 << 11;
pub const U_SKIN: u32 = 1 << 12;
pub const U_EFFECTS: u32 = 1 << 13;
pub const U_LONGENTITY: u32 = 1 << 14;

pub const SU_VIEWHEIGHT: u32 = 1 << 0;
pub const SU_IDEALPITCH: u32 = 1 << 1;
pub const SU_PUNCH1: u32 = 1 << 2;
pub const SU_PUNCH2: u32 = 1 << 3;
pub const SU_PUNCH3: u32 = 1 << 4;
pub const SU_VELOCITY1: u32 = 1 << 5;
pub const SU_VELOCITY2: u32 = 1 << 6;
pub const SU_VELOCITY3: u32 = 1 << 7;
pub const SU_ITEMS: u32 = 1 << 9;
pub const SU_ONGROUND: u32 = 1 << 10;
pub const SU_INWATER: u32 = 1 << 11;
pub const SU_WEAPONFRAME: u32 = 1 << 12;
pub const SU_ARMOR: u32 = 1 << 13;
pub const SU_WEAPON: u32 = 1 << 14;

pub const SND_VOLUME: u32 = 1 << 0;
pub const SND_ATTENUATION: u32 = 1 << 1;
pub const SND_LOOPING: u32 = 1 << 2;
pub const DEFAULT_VIEWHEIGHT: i32 = 22;

/// Long-entity codec gate.
pub fn q1_long_entity(bits: u32) -> bool {
    (bits & U_LONGENTITY) != 0
}

// ---------------------------------------------------------------------------
// Q3 browser view. Port of `src/network/q3/browser-view.ts` (source
// capacities, list constants, row keys).
/// Browser list capacity by source (0 lan 128, 1 master 128, 2 favorites 4096, 3 direct 128).
pub fn q3_browser_capacity(source: i32) -> usize {
    match source {
        2 => 4096,
        0 | 1 | 3 => 128,
        _ => 0,
    }
}

/// Sources (Abi_*, lan + 3 master variants).
pub const Q3_BROWSER_SOURCES: &[i32] = &[0, 1, 2, 3];
/// Cached sources (master, favorites, direct).
pub const Q3_BROWSER_CACHED: &[i32] = &[1, 2, 3];

/// Row merge key (addressKey equality).
pub fn same_address_key(left: &str, right: &str) -> bool {
    left == right
}

/// `Q_strncpyz` destination copy (size − 1 chars).
pub fn strncpyz(text: &str, size: usize) -> Result<String, String> {
    if size < 1 {
        return Err("Q_strncpyz: destsize < 1".to_string());
    }
    Ok(text.chars().take(size - 1).collect())
}

/// Case-insensitive text compare (a→A folding, NUL terminator).
pub fn case_compare(left: &str, right: &str) -> i32 {
    let l: Vec<i32> = left.chars().map(|c| c as i32).collect();
    let r: Vec<i32> = right.chars().map(|c| c as i32).collect();
    for index in 0..=l.len().max(r.len()) {
        let mut a = l.get(index).copied().unwrap_or(0);
        let mut b = r.get(index).copied().unwrap_or(0);
        if a != b {
            if (97..=122).contains(&a) {
                a -= 32;
            }
            if (97..=122).contains(&b) {
                b -= 32;
            }
            if a != b {
                return if a < b { -1 } else { 1 };
            }
        }
        if a == 0 {
            return 0;
        }
    }
    0
}

// ---------------------------------------------------------------------------
// Q3 state player/product surfaces. Port of
// `src/network/q3/state/player.ts`, `entity.ts`, `product.ts`,
// `trajectory.ts` (named APIs for the discovery-owned module; the
// canonical storage lives in `crate::q3_state` and is reused here).
/// `ENTITYNUM_NONE` (`player.ts`).
pub const Q3_ENTITYNUM_NONE: i32 = 1023;

/// Wire product tag name (`product.ts`). The canonical tag is
/// `crate::q3_state::Product`; this string view keeps the named API
/// reachable from the common-kernels surface.
pub fn q3_product_name(product: crate::q3_state::Product) -> &'static str {
    match product {
        crate::q3_state::Product::Baseq3 => "baseq3",
        crate::q3_state::Product::Missionpack => "missionpack",
    }
}

/// Parse a product tag (`product.ts`).
pub fn q3_product_parse(text: &str) -> Option<crate::q3_state::Product> {
    match text {
        "baseq3" => Some(crate::q3_state::Product::Baseq3),
        "missionpack" => Some(crate::q3_state::Product::Missionpack),
        _ => None,
    }
}

/// Copy entity-state fields (`copyEntityStateFields` in `entity.ts`).
/// Delegates to the canonical `crate::q3_state` field copy.
pub fn copy_entity_state_fields_q3(
    target: &mut crate::q3_state::EntityState,
    source: &crate::q3_state::EntityState,
) {
    crate::q3_state::copy_entity_state_fields(target, source)
}

/// Copy bot player state (`copyBotPlayerState` kernel).
/// Requires equal products; clones all wire fields.
pub fn copy_bot_player_state_q3(
    destination: &mut crate::q3_state::PlayerState,
    source: &crate::q3_state::PlayerState,
) -> Result<(), String> {
    crate::q3_state::copy_bot_player_state(destination, source)
}

// ---------------------------------------------------------------------------
// Download sizes. Port of `services/downloads.ts` (`DownloadSink`
// size/range kernels; fd staging is provider-side).
/// Download size bound (nonnegative; protocol expectations add
/// hash/byteLength equality).
pub fn download_size_ok(limit: i64) -> Result<i64, String> {
    if limit < 0 {
        Err("Invalid download size".to_string())
    } else {
        Ok(limit)
    }
}

/// Ranged span partition (sorted spans tile [0, total) without gaps).
pub fn download_spans_ok(total: i64, spans: &[(i64, i64)]) -> Result<(), String> {
    let mut sorted: Vec<(i64, i64)> = spans.to_vec();
    sorted.sort_by_key(|(start, _)| *start);
    let mut next = 0;
    for (start, end) in &sorted {
        if *start != next || end < start || *end >= total {
            return Err("Download spans must partition the complete file".to_string());
        }
        next = end + 1;
    }
    if next != total {
        return Err("Download spans must partition the complete file".to_string());
    }
    Ok(())
}

/// Sequential append bound.
pub fn append_fits(count: usize, bytes: usize, limit: usize) -> Result<(), String> {
    if count + bytes > limit {
        Err("Download exceeds expected size".to_string())
    } else {
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Diagnostics + rcon guard. Port of `src/network/common/diagnostics.ts` +
// `src/network/common/rcon-guard.ts`.

/// `passwordMatches` (empty expected never matches).
pub fn password_matches(expected: &str, supplied: &str) -> bool {
    !expected.is_empty() && expected == supplied
}

/// Rcon backoff: `min(60000, 1000 * 2^(failures - free))` seconds when
/// failures >= free attempts.
pub fn rcon_backoff_seconds(failures: i64, free_attempts: i64) -> f64 {
    let backoff_ms = (1000.0 * 2f64.powi((failures - free_attempts) as i32)).min(60000.0);
    backoff_ms / 1000.0
}

/// `RconGuard.failed` until timestamp from a failure count.
pub fn rcon_until(now: f64, failures: i64, free_attempts: i64) -> f64 {
    if failures < free_attempts {
        now
    } else {
        now + rcon_backoff_seconds(failures, free_attempts)
    }
}

// ---------------------------------------------------------------------------
// Movement budget + packet rate. Port of `src/network/common/movement-budget.ts`
// + `src/network/common/scheduling.ts`.
/// Movement budget admit: refill by elapsed wall time (capped), spend
/// `max(1, msec)`.
pub fn movement_budget_admit(
    balance: f64,
    last: Option<f64>,
    msec: f64,
    now: f64,
) -> Option<(bool, f64, f64)> {
    let mut balance = balance;
    if let Some(last) = last {
        balance = (balance + (now - last).max(0.0) * 1.8).min(1800.0);
    }
    let cost = msec.max(1.0);
    if cost > balance {
        return Some((false, balance, now));
    }
    Some((true, balance - cost, now))
}

/// `PacketRate.canSend`: paused or `clearTime < now + backup*1000/rate`.
pub fn packet_rate_can_send(
    clear_time: f64,
    now_ms: f64,
    paused: bool,
    backup_bytes: f64,
    bytes_per_second: f64,
) -> bool {
    paused || clear_time < now_ms + (backup_bytes * 1000.0) / bytes_per_second
}

/// `PacketRate.sent`: `clearTime = paused ? now : max(clearTime, now) + bytes*1000/rate`.
pub fn packet_rate_sent(
    clear_time: f64,
    bytes: f64,
    now_ms: f64,
    paused: bool,
    bytes_per_second: f64,
) -> f64 {
    if paused {
        now_ms
    } else {
        clear_time.max(now_ms) + (bytes * 1000.0) / bytes_per_second
    }
}

// ---------------------------------------------------------------------------
// Session composition. Port of `src/network/common/session.ts`
// (canonical numbers, offer header lattice).
/// Canonical number: JSON formatting (`-0` keeps its sign).
pub fn canonical_number(value: f64) -> String {
    if value.is_sign_negative() && value == 0.0 {
        "-0".to_string()
    } else {
        value.to_string()
    }
}
/// Unified wire admission: composition digest + snapshot schema match.
pub fn admit_unified_wire(
    selection_composition: &str,
    local_digest: &str,
    selection_schema: &str,
    local_schema: &str,
) -> Vec<String> {
    let mut reasons = Vec::new();
    if selection_composition != local_digest {
        reasons.push("Session composition differs".to_string());
    }
    if selection_schema != local_schema {
        reasons.push("Snapshot schema differs".to_string());
    }
    reasons
}

// ---------------------------------------------------------------------------
// IPX remote parsing. Port of `src/app/bootstrap/network/transport.ts`
// (`parseIpxRemote`, QuakeWorld transport gate).
/// QuakeWorld uses UDP; IPX is not a QuakeWorld transport.
pub fn transport_family_valid(transport_is_ipx: bool, family: &str) -> bool {
    !(transport_is_ipx && family == "qw")
}

/// Parse `NETWORK.NODE[:SOCKET]` into (network, node bytes, socket).
pub fn parse_ipx_remote(text: &str, default_port: i64) -> Result<(u32, [u8; 6], i64), String> {
    let stripped = text.strip_prefix("ipx:").unwrap_or(text);
    // TS regex `^(?:ipx:)?([0-9a-fA-F]{8})[.:]([0-9a-fA-F]{12})(?::([0-9]+))?$`:
    // the first '.' or ':' ends the 8-digit network; a second ':' ends
    // the 12-digit node and starts the decimal socket (a '.' before the
    // socket is rejected, matching the regex).
    let sep_index = match (stripped.find('.'), stripped.find(':')) {
        (Some(dot), Some(colon)) => dot.min(colon),
        (Some(dot), None) => dot,
        (None, Some(colon)) => colon,
        (None, None) => {
            return Err(
                "IPX address must be NETWORK.NODE[:SOCKET] with 8 and 12 hexadecimal digits"
                    .to_string(),
            );
        }
    };
    let network_hex = &stripped[..sep_index];
    let rest = &stripped[sep_index + 1..];
    let (node_hex, socket) = match rest.split_once(':') {
        Some((node, socket)) => (node, Some(socket)),
        None => (rest, None),
    };
    if network_hex.len() != 8
        || !network_hex.chars().all(|c| c.is_ascii_hexdigit())
        || node_hex.len() != 12
        || !node_hex.chars().all(|c| c.is_ascii_hexdigit())
    {
        return Err(
            "IPX address must be NETWORK.NODE[:SOCKET] with 8 and 12 hexadecimal digits"
                .to_string(),
        );
    }
    let network =
        u32::from_str_radix(network_hex, 16).map_err(|_| "IPX network parse failed".to_string())?;
    let mut node = [0u8; 6];
    for i in 0..6 {
        node[i] = u8::from_str_radix(&node_hex[i * 2..i * 2 + 2], 16)
            .map_err(|_| "IPX node parse failed".to_string())?;
    }
    let port = match socket {
        Some(socket) => {
            if socket.is_empty() || !socket.bytes().all(|b| b.is_ascii_digit()) {
                return Err(
                    "IPX address must be NETWORK.NODE[:SOCKET] with 8 and 12 hexadecimal digits"
                        .to_string(),
                );
            }
            socket
                .parse::<i64>()
                .map_err(|_| "IPX socket parse failed".to_string())?
        }
        None => default_port,
    };
    // `ipxAddress` validates the socket via `portNumber` (1..=65535).
    if !(1..=65535).contains(&port) {
        return Err("Invalid network port".to_string());
    }
    Ok((network, node, port))
}

// ---------------------------------------------------------------------------
// Q3 snapshot assembly caps. Port of
// `src/app/bootstrap/q3-client/visibility.ts` (caps/accumulators).
pub const Q3_MAX_LEAVES: usize = 128;
pub const Q3_MAX_CLUSTERS: usize = 16;

/// Entity count: max(number + 1).
pub fn entity_count(next: usize, number: usize) -> usize {
    next.max(number + 1)
}

/// Area accumulator: sets areanum if unset/equal, else areanum2.
pub fn area_accumulate(areanum: i32, areanum2: i32, area: i32) -> (i32, i32) {
    if area == -1 {
        (areanum, areanum2)
    } else if areanum != -1 && areanum != area {
        (areanum, area)
    } else {
        (area, areanum2)
    }
}

/// Whether cluster list is full (16).
pub fn clusters_full(len: usize) -> bool {
    len == Q3_MAX_CLUSTERS
}

/// PVS byte: 8 visibility bits packed.
pub fn pvs_byte(bits: &[bool]) -> u8 {
    let mut byte = 0u8;
    for (bit, &v) in bits.iter().take(8).enumerate() {
        if v {
            byte |= 1 << bit;
        }
    }
    byte
}

// ---------------------------------------------------------------------------
// Application network transport. Port of
// `src/app/bootstrap/network/transport.ts`
// (`ApplicationNetworkTransport`/`Address`/`Family`,
// `ApplicationUdpSocket`, `ApplicationTransportCapabilities`,
// `ApplicationTransport`, `openApplicationTransport` kernels).
// `parseIpxRemote` and the QuakeWorld gate already live above as
// `parse_ipx_remote` / `transport_family_valid`; this section adds
// the typed selections, address view, socket/capability seams, and
// the `ApplicationTransport` dispatch rules. Host I/O (Bun UDP
// sockets, DOSBox registration, AF_IPX) stays provider-side behind
// the seams.
// ---------------------------------------------------------------------------
/// `ApplicationNetworkFamily` in
/// `src/app/bootstrap/network/transport.ts` ("q1" | "qw" | "q2" | "q3").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApplicationNetworkFamily {
    Q1,
    Qw,
    Q2,
    Q3,
}

impl ApplicationNetworkFamily {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Q1 => "q1",
            Self::Qw => "qw",
            Self::Q2 => "q2",
            Self::Q3 => "q3",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "q1" => Some(Self::Q1),
            "qw" => Some(Self::Qw),
            "q2" => Some(Self::Q2),
            "q3" => Some(Self::Q3),
            _ => None,
        }
    }

    pub fn is_quakeworld(self) -> bool {
        self == Self::Qw
    }

    /// `IpxGame` for the family (`openApplicationTransport` mapping:
    /// q1 -> "quake1", q2 -> "quake2", otherwise "quake3").
    pub fn ipx_game(self) -> &'static str {
        match self {
            Self::Q1 => "quake1",
            Self::Q2 => "quake2",
            Self::Qw | Self::Q3 => "quake3",
        }
    }
}

/// `ApplicationNetworkFamily` text check.
pub fn application_network_family(text: &str) -> bool {
    ApplicationNetworkFamily::parse(text).is_some()
}

/// `ApplicationNetworkTransport` in
/// `src/app/bootstrap/network/transport.ts`: `{ kind: "udp" } |
/// { kind: "ipx-dosbox", relay } | { kind: "ipx-native" }`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ApplicationNetworkTransport {
    Udp,
    IpxDosbox { relay: String },
    IpxNative,
}

impl ApplicationNetworkTransport {
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Udp => "udp",
            Self::IpxDosbox { .. } => "ipx-dosbox",
            Self::IpxNative => "ipx-native",
        }
    }

    pub fn is_ipx(&self) -> bool {
        !matches!(self, Self::Udp)
    }

    pub fn relay(&self) -> Option<&str> {
        match self {
            Self::IpxDosbox { relay } => Some(relay.as_str()),
            _ => None,
        }
    }

    pub fn udp() -> Self {
        Self::Udp
    }

    pub fn ipx_native() -> Self {
        Self::IpxNative
    }

    pub fn ipx_dosbox(relay: impl Into<String>) -> Self {
        Self::IpxDosbox {
            relay: relay.into(),
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        // `ipx-dosbox:<relay>` / `ipx-native` / `udp` text forms for
        // persisted selections; the relay keeps its source spelling.
        if text == "udp" {
            Some(Self::Udp)
        } else if text == "ipx-native" || text == "ipx_native" {
            Some(Self::IpxNative)
        } else {
            text.strip_prefix("ipx-dosbox:")
                .or_else(|| text.strip_prefix("ipx-dosbox="))
                .map(|relay| Self::IpxDosbox {
                    relay: relay.to_string(),
                })
        }
    }
}

/// `ApplicationNetworkAddress` in
/// `src/app/bootstrap/network/transport.ts` (`IpAddress | IpxAddress`).
/// `NetworkAddress` is the sibling address model; the alias keeps
/// the application view while rejecting `Loopback` via
/// [`application_address_valid`].
pub type ApplicationNetworkAddress = NetworkAddress;

// `checkFamily` in `src/app/bootstrap/network/transport.ts`: IPX is
// not a QuakeWorld transport (UDP + QuakeWorld is allowed).
/// Typed `checkFamily` gate with the TS error text.
pub fn check_application_family(
    selection: &ApplicationNetworkTransport,
    family: ApplicationNetworkFamily,
) -> Result<(), String> {
    if selection.is_ipx() && family == ApplicationNetworkFamily::Qw {
        Err("QuakeWorld uses UDP; IPX is not a QuakeWorld transport".to_string())
    } else {
        Ok(())
    }
}

/// `resolveAddress` family hint for `resolveApplicationAddress`:
/// q3 resolves with hint 4, every other family with hint 0.
pub fn application_resolve_family(family: ApplicationNetworkFamily) -> u8 {
    if family == ApplicationNetworkFamily::Q3 {
        4
    } else {
        0
    }
}

/// `application_ipx_game` kernel: `openApplicationTransport` game
/// selection for the IPX drivers.
pub fn application_ipx_game(family: ApplicationNetworkFamily) -> &'static str {
    family.ipx_game()
}

/// Synchronous `AbortSignal.throwIfAborted` gate for
/// `openApplicationTransport` (`aborted` is caller-driven here; the
/// TS abort reason collapses to `"Aborted"`).
pub fn check_not_aborted(aborted: bool) -> Result<(), String> {
    if aborted {
        Err("Aborted".to_string())
    } else {
        Ok(())
    }
}

/// Whether an application address is an IPX destination.
pub fn application_address_is_ipx(address: &ApplicationNetworkAddress) -> bool {
    matches!(address, NetworkAddress::Ipx { .. })
}

/// Whether an application address is an IP destination.
pub fn application_address_is_ip(address: &ApplicationNetworkAddress) -> bool {
    matches!(
        address,
        NetworkAddress::Ipv4 { .. } | NetworkAddress::Ipv6 { .. }
    )
}

/// `IpAddress | IpxAddress` membership: `Loopback` is outside
/// `ApplicationNetworkAddress` (the TS union excludes it).
pub fn application_address_valid(address: &ApplicationNetworkAddress) -> bool {
    !matches!(address, NetworkAddress::Loopback { .. })
}

/// Validates a `NetworkAddress` as an `ApplicationNetworkAddress`.
pub fn check_application_address(address: &ApplicationNetworkAddress) -> Result<(), String> {
    if application_address_valid(address) {
        Ok(())
    } else {
        Err("Invalid application network address".to_string())
    }
}

/// `resolveApplicationAddress` in
/// `src/app/bootstrap/network/transport.ts`: `checkFamily`, then
/// UDP resolves via `endpoint::resolve_address` (hint 4 for q3,
/// else 0) and IPX parses via `parse_ipx_remote` (port must satisfy
/// `portNumber`, 1..=65535).
pub fn resolve_application_address(
    text: &str,
    default_port: u32,
    selection: &ApplicationNetworkTransport,
    family: ApplicationNetworkFamily,
) -> Result<ApplicationNetworkAddress, String> {
    check_application_family(selection, family)?;
    match selection {
        ApplicationNetworkTransport::Udp => {
            crate::endpoint::resolve_address(text, default_port, application_resolve_family(family))
                .map_err(|error| error.to_string())
        }
        _ => {
            let (network, node, port) = parse_ipx_remote(text, default_port as i64)?;
            if !(1..=65535).contains(&port) {
                return Err("Invalid network port".to_string());
            }
            Ok(NetworkAddress::Ipx {
                network,
                node,
                port: port as u16,
            })
        }
    }
}

/// `ApplicationTransport.send` destination gate: an IPX owner
/// requires an IPX destination; a UDP owner rejects IPX
/// destinations. Error text matches `ApplicationTransport`.
pub fn application_send_allowed(owner_is_ipx: bool, dest_is_ipx: bool) -> Result<(), String> {
    if owner_is_ipx {
        if dest_is_ipx {
            Ok(())
        } else {
            Err("An IPX transport requires an IPX destination".to_string())
        }
    } else if dest_is_ipx {
        Err("An IPX destination requires an explicitly selected IPX transport".to_string())
    } else {
        Ok(())
    }
}

/// `ApplicationTransport.maxDatagramBytes` fallback when the owner
/// reports no limit (`?? 65507` in TS).
pub const APPLICATION_DEFAULT_MAX_DATAGRAM: usize = 65507;

/// `openApplicationTransport` DOSBox constants: relay default port
/// 213, ephemeral bind port 0, 1424-byte datagram limit.
pub const APPLICATION_DOSBOX_RELAY_DEFAULT_PORT: u16 = 213;
pub const APPLICATION_DOSBOX_BIND_PORT: u16 = 0;

/// DOSBox datagram capacity (`DOSBOX_PACKET_BYTES` in `ipx-dosbox.ts`).
pub const APPLICATION_DOSBOX_MAX_BYTES: usize = 1424;

/// DOSBox tunnel limits for `openApplicationTransport`: 1424-byte
/// datagrams, queue depth inherited from the caller.
pub fn dosbox_relay_limits(queue_packets: usize) -> crate::transport::DatagramLimits {
    crate::transport::DatagramLimits {
        max_bytes: APPLICATION_DOSBOX_MAX_BYTES,
        queue_packets,
    }
}

/// Whether a resolved relay is IPv4 (required for DOSBox IPX).
pub fn dosbox_relay_is_ipv4(address: &NetworkAddress) -> bool {
    matches!(address, NetworkAddress::Ipv4 { .. })
}

/// DOSBox relay gate: `resolveAddress(selection.relay, 213, 4)`
/// must yield IPv4.
pub fn check_dosbox_relay(address: &NetworkAddress) -> Result<(), String> {
    if dosbox_relay_is_ipv4(address) {
        Ok(())
    } else {
        Err("DOSBox IPX relay must resolve to IPv4".to_string())
    }
}

/// `ApplicationUdpSocket` in
/// `src/app/bootstrap/network/transport.ts`: `DatagramTransport<IpAddress>`
/// plus `connectSocks`. The Bun socket is host material behind this
/// seam; method names mirror [`crate::ipx_host::IpDatagramTransport`].
/// `send_datagram` reports closed/oversize as `Err` (TS `throw`),
/// otherwise `Ok(sent)`.
pub trait ApplicationUdpSocket {
    fn address(&self) -> ApplicationNetworkAddress;
    fn is_closed(&self) -> bool;
    fn max_datagram_bytes(&self) -> Option<usize>;
    fn send_datagram(
        &mut self,
        to: &ApplicationNetworkAddress,
        payload: &[u8],
    ) -> Result<bool, String>;
    fn poll_event(&mut self) -> Option<crate::packet_queue::ReceiveEvent>;
    fn subscribe_readable(&mut self, listener: Box<dyn FnMut()>) -> Result<usize, String>;
    fn unsubscribe_readable(&mut self, handle: usize);
    fn close_transport(&mut self);
    fn connect_socks(&mut self, options: &crate::socks::SocksOptions) -> Result<(), String>;
}

/// `UdpBindOptions` in `src/network/common/transport.ts` as used by
/// `ApplicationTransportCapabilities.bindUdp` (the async `now`
/// clock is host-provided; `limits`/`broadcast` map onto
/// [`crate::transport::UdpTransport`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApplicationUdpBindOptions {
    pub host: String,
    pub port: u16,
    pub limits: crate::transport::DatagramLimits,
    pub broadcast: bool,
}

impl ApplicationUdpBindOptions {
    pub fn new(
        host: impl Into<String>,
        port: u16,
        limits: crate::transport::DatagramLimits,
    ) -> Self {
        Self {
            host: host.into(),
            port,
            limits,
            broadcast: false,
        }
    }

    /// Rust `UdpTransport::bind` address string for host+port.
    pub fn bind_address(&self) -> String {
        application_udp_bind_address(&self.host, self.port)
    }
}

/// Formats a `host:port` Rust bind address (IPv6 bracketed).
pub fn application_udp_bind_address(host: &str, port: u16) -> String {
    if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    }
}

/// `ApplicationTransportCapabilities` in
/// `src/app/bootstrap/network/transport.ts`: `{ nativeIpx, bindUdp }`.
/// `bindUdp` is the host [`crate::transport::UdpTransport::bind`]
/// seam (see [`ApplicationUdpBindOptions`]); `native_ipx` is the
/// [`crate::ipx_host::NativeIpxCapability`] host seam.
pub struct ApplicationTransportCapabilities {
    pub native_ipx: crate::ipx_host::NativeIpxCapability,
}

impl ApplicationTransportCapabilities {
    pub fn native_ipx_available(&self) -> bool {
        matches!(
            self.native_ipx,
            crate::ipx_host::NativeIpxCapability::Available(_)
        )
    }

    pub fn native_unavailable_reason(&self) -> Option<&str> {
        match &self.native_ipx {
            crate::ipx_host::NativeIpxCapability::Unavailable { reason } => Some(reason.as_str()),
            crate::ipx_host::NativeIpxCapability::Available(_) => None,
        }
    }

    pub fn with_unavailable_native(reason: impl Into<String>) -> Self {
        Self {
            native_ipx: crate::ipx_host::NativeIpxCapability::Unavailable {
                reason: reason.into(),
            },
        }
    }

    pub fn with_native(binder: Box<dyn crate::ipx_host::NativeIpxBinder>) -> Self {
        Self {
            native_ipx: crate::ipx_host::NativeIpxCapability::Available(binder),
        }
    }
}

/// `bunApplicationTransports` default: native IPX is unavailable
/// until a host installs an AF_IPX binder (loading never acquires
/// sockets); `bindUdp` remains the host UDP bind seam.
pub fn bun_application_transports() -> ApplicationTransportCapabilities {
    ApplicationTransportCapabilities::with_unavailable_native(
        "Native IPX requires a host AF_IPX binder",
    )
}

/// `SocketOwner` (`ApplicationTransport` owner) in
/// `src/app/bootstrap/network/transport.ts`: a UDP socket, or an
/// IPX socket plus its `closeNetwork` release (DOSBox relay close;
///
/// native is a no-op in TS).
pub enum ApplicationSocketOwner {
    Udp(Box<dyn ApplicationUdpSocket>),
    Ipx {
        socket: Box<dyn crate::ipx_host::IpDatagramTransport>,
        close_network: Box<dyn FnMut()>,
    },
}

/// `openApplicationTransport` options in
/// `src/app/bootstrap/network/transport.ts` (data kernel; the async
/// factory itself is host I/O over the seams).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApplicationOpenOptions {
    pub selection: ApplicationNetworkTransport,
    pub family: ApplicationNetworkFamily,
    pub host: String,
    pub port: u16,
    pub limits: crate::transport::DatagramLimits,
}

/// `ApplicationTransport` in
/// `src/app/bootstrap/network/transport.ts`: dispatches
/// `send`/`poll`/`subscribeReadable`/`connectSocks`/`close` to the
/// UDP or IPX owner with the TS destination gates; both owners
/// close the same object including its DOSBox relay registration.
pub struct ApplicationTransport {
    owner: ApplicationSocketOwner,
}

impl ApplicationTransport {
    pub fn new(owner: ApplicationSocketOwner) -> Self {
        Self { owner }
    }

    pub fn is_udp(&self) -> bool {
        matches!(self.owner, ApplicationSocketOwner::Udp(_))
    }

    pub fn is_ipx(&self) -> bool {
        matches!(self.owner, ApplicationSocketOwner::Ipx { .. })
    }

    /// `maxDatagramBytes` with the `?? 65507` fallback.
    pub fn max_datagram_bytes(&self) -> usize {
        match &self.owner {
            ApplicationSocketOwner::Udp(socket) => socket
                .max_datagram_bytes()
                .unwrap_or(APPLICATION_DEFAULT_MAX_DATAGRAM),
            ApplicationSocketOwner::Ipx { socket, .. } => socket
                .max_datagram_bytes()
                .unwrap_or(APPLICATION_DEFAULT_MAX_DATAGRAM),
        }
    }

    /// Owner socket address.
    pub fn address(&self) -> ApplicationNetworkAddress {
        match &self.owner {
            ApplicationSocketOwner::Udp(socket) => socket.address(),
            ApplicationSocketOwner::Ipx { socket, .. } => socket.address(),
        }
    }

    /// `closed`.
    pub fn closed(&self) -> bool {
        match &self.owner {
            ApplicationSocketOwner::Udp(socket) => socket.is_closed(),
            ApplicationSocketOwner::Ipx { socket, .. } => socket.is_closed(),
        }
    }

    /// `udpSocket()`: errors unless the UDP owner is selected.
    pub fn udp_socket(&mut self) -> Result<&mut Box<dyn ApplicationUdpSocket>, String> {
        match &mut self.owner {
            ApplicationSocketOwner::Udp(socket) => Ok(socket),
            ApplicationSocketOwner::Ipx { .. } => {
                Err("The selected source requires a UDP transport".to_string())
            }
        }
    }

    /// `send(to, payload)` with the TS destination gates.
    pub fn send(&mut self, to: &ApplicationNetworkAddress, payload: &[u8]) -> Result<bool, String> {
        application_send_allowed(self.is_ipx(), application_address_is_ipx(to))?;
        match &mut self.owner {
            ApplicationSocketOwner::Udp(socket) => socket.send_datagram(to, payload),
            ApplicationSocketOwner::Ipx { socket, .. } => Ok(socket.send_datagram(to, payload)),
        }
    }

    /// `poll()`.
    pub fn poll(&mut self) -> Option<crate::packet_queue::ReceiveEvent> {
        match &mut self.owner {
            ApplicationSocketOwner::Udp(socket) => socket.poll_event(),
            ApplicationSocketOwner::Ipx { socket, .. } => socket.poll_event(),
        }
    }

    /// `subscribeReadable(listener)`.
    pub fn subscribe_readable(&mut self, listener: Box<dyn FnMut()>) -> Result<usize, String> {
        match &mut self.owner {
            ApplicationSocketOwner::Udp(socket) => socket.subscribe_readable(listener),
            ApplicationSocketOwner::Ipx { socket, .. } => socket.subscribe_readable(listener),
        }
    }

    /// `subscribeReadable` unsubscribe leg (the TS return value is an
    /// unsubscribe closure; handles are the Rust equivalent).
    pub fn unsubscribe_readable(&mut self, handle: usize) {
        match &mut self.owner {
            ApplicationSocketOwner::Udp(socket) => socket.unsubscribe_readable(handle),
            ApplicationSocketOwner::Ipx { socket, .. } => socket.unsubscribe_readable(handle),
        }
    }

    /// `connectSocks(options)`: UDP only.
    pub fn connect_socks(&mut self, options: &crate::socks::SocksOptions) -> Result<(), String> {
        match &mut self.owner {
            ApplicationSocketOwner::Udp(socket) => socket.connect_socks(options),
            ApplicationSocketOwner::Ipx { .. } => {
                Err("SOCKS proxying is not available for the selected IPX transport".to_string())
            }
        }
    }

    /// `close()`: IPX closes the socket, then the network release
    /// (TS `try/finally`).
    pub fn close(&mut self) {
        match &mut self.owner {
            ApplicationSocketOwner::Udp(socket) => socket.close_transport(),
            ApplicationSocketOwner::Ipx {
                socket,
                close_network,
            } => {
                socket.close_transport();
                close_network();
            }
        }
    }
}

/// `openApplicationTransport` branch plan in
/// `src/app/bootstrap/network/transport.ts`: the synchronous decision
/// kernel the host executes. Socket binding, DOSBox registration, and
/// relay DNS resolution stay host I/O over the seams
/// ([`ApplicationUdpBindOptions`], [`crate::ipx_host::bind_ipx_transport`],
/// [`crate::endpoint::resolve_address`]). The TS post-bind
/// `throwIfAborted` checks collapse to the upfront `aborted` gate (no
/// async interleaving in the sync port); the host aborts/closes what
/// it opened when the gate fails after binding. For `IpxDosbox` the
/// host resolves `relay` with port
/// [`APPLICATION_DOSBOX_RELAY_DEFAULT_PORT`] and family hint 4
/// (IPv4-only), then applies [`check_dosbox_relay`]; a failed open
/// closes the sockets it opened (TS `socket.close()` /
/// `network.close()` on abort or error).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ApplicationOpenPlan {
    Udp {
        bind: ApplicationUdpBindOptions,
    },
    IpxNative {
        game: &'static str,
        port: u16,
    },
    IpxDosbox {
        relay: String,
        bind: ApplicationUdpBindOptions,
        game: &'static str,
        port: u16,
    },
}

/// `openApplicationTransport` decision kernel: `checkFamily`, the
/// abort gate, branch selection, the IPX game mapping, and the UDP /
/// DOSBox bind options (`APPLICATION_DOSBOX_BIND_PORT` with
/// [`dosbox_relay_limits`]).
pub fn application_open_plan(
    options: &ApplicationOpenOptions,
    aborted: bool,
) -> Result<ApplicationOpenPlan, String> {
    check_application_family(&options.selection, options.family)?;
    check_not_aborted(aborted)?;
    match &options.selection {
        ApplicationNetworkTransport::Udp => Ok(ApplicationOpenPlan::Udp {
            bind: ApplicationUdpBindOptions::new(
                options.host.clone(),
                options.port,
                options.limits.clone(),
            ),
        }),
        ApplicationNetworkTransport::IpxNative => Ok(ApplicationOpenPlan::IpxNative {
            game: application_ipx_game(options.family),
            port: options.port,
        }),
        ApplicationNetworkTransport::IpxDosbox { relay } => Ok(ApplicationOpenPlan::IpxDosbox {
            relay: relay.clone(),
            bind: ApplicationUdpBindOptions::new(
                options.host.clone(),
                APPLICATION_DOSBOX_BIND_PORT,
                dosbox_relay_limits(options.limits.queue_packets),
            ),
            game: application_ipx_game(options.family),
            port: options.port,
        }),
    }
}
