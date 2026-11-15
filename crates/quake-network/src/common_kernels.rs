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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kernels() {
        assert_eq!(port_number(0, true), Ok(0));
        assert!(port_number(0, false).is_err());
        assert_eq!(ipv4_key([127, 0, 0, 1], 27960, true), "127.0.0.1:27960");
        assert_eq!(
            ipx_key(0x1, [0xaa; 6], 466, true).starts_with("ipx:00000001:"),
            true
        );
        assert!(is_private_host("127.0.0.1"));
        assert!(is_private_host("10.0.0.5"));
        assert!(!is_private_host("8.8.8.8"));
        assert!(is_private_host("::1"));
        assert_eq!(rcon_backoff_ms(2, 3), 0);
        assert_eq!(rcon_backoff_ms(3, 3), 1000);
        assert_eq!(rcon_backoff_ms(10, 3), 60000);
        let mut budget = MovementBudget::new();
        assert!(budget.admit(100.0, 0));
        assert!(!budget.admit(5000.0, 100));
        assert_eq!(printable_peer_text("a\x1b[31mb", 64), "a?[31mb");
    }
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

#[cfg(test)]
mod tests_session {
    use super::*;

    #[test]
    fn offer_headers() {
        let header = composition_offer_header(5).expect("header");
        assert_eq!(&header[0..4], b"QTSU");
        let mut offer = header.clone();
        offer.extend_from_slice(b"hello");
        assert!(composition_offer_valid(&offer).is_ok());
        assert!(composition_offer_valid(&header[..5]).is_err());
        assert!(wire_admission_ok(true, true).is_ok());
        assert!(wire_admission_ok(true, false).is_err());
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

#[cfg(test)]
mod tests_rank {
    use super::*;

    #[test]
    fn codec_and_downloads() {
        let (text, length) = rank_ascii_encode(&[0xff, 0xff, 0xff]);
        assert_eq!(length, 4);
        assert_eq!(text.len(), 4);
        let encoded = rank_encode_game_id(1u64, 12).expect("id");
        assert!(!encoded.is_empty());
        assert_eq!(rank_encode_game_id(1u64, 5), None);
        assert!(is_served_download_type("models/player.md3"));
        assert!(!is_served_download_type("server.cfg"));
        assert!(!is_served_download_type("game.qvm"));
    }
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
    for index in 0..4 {
        let remaining = prefix_bits - (index * 8) as i32;
        mask_bytes[index] = if remaining >= 8 {
            255
        } else if remaining <= 0 {
            0
        } else {
            (255u8 << (8 - remaining as u8)) & 255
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

#[cfg(test)]
mod tests_admin {
    use super::*;

    #[test]
    fn filters_and_rcon() {
        assert_eq!(
            source_ipv4_filter("10.20.30.40").expect("f").mask,
            0xffff_ffff
        );
        let wildcard = source_ipv4_filter("192.168").expect("f");
        assert_ne!(wildcard.mask, 0xffff_ffff);
        let cidr = cidr_ipv4_filter([192, 168, 0, 1], 16).expect("cidr");
        assert_eq!(cidr.mask, 0xffff);
        assert_eq!(q3_rcon_command("rcon secret status"), "status");
        assert_eq!(
            q3_rcon_command("rcon pw cmd with spaces"),
            "cmd with spaces"
        );
    }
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

#[cfg(test)]
mod tests_ipx {
    use super::*;

    #[test]
    fn round_trip() {
        let packet = IpxPacket {
            from_network: 1,
            from_node: [0xaa; 6],
            from_port: 466,
            to_network: 2,
            to_node: [0xbb; 6],
            to_port: 466,
            packet_type: 7,
            hops: 2,
            payload: vec![1, 2, 3],
        };
        let bytes = encode_ipx_packet(&packet).expect("encode");
        assert_eq!(decode_ipx_packet(&bytes), Some(packet));
        assert!(decode_ipx_packet(&bytes[..20]).is_none());
    }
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

#[cfg(test)]
mod tests_online {
    use super::*;

    #[test]
    fn identities() {
        assert!(account_id_ok("account:0123456789abcdef0123456789abcdef"));
        assert!(!account_id_ok("account:xyz"));
        assert!(lobby_id_ok("lobby:ab12"));
        assert!(access_token_ok(&format!("access:{}", "a".repeat(64))));
        assert!(lobby_creation_ok(4, 1, "room").is_ok());
        assert!(lobby_creation_ok(4, 5, "room").is_err());
        assert!(lobby_phase("playing"));
        assert!(account_registration_ok("n", "p", false).is_ok());
        assert!(account_registration_ok("n", "p", true).is_err());
    }
}

// ---------------------------------------------------------------------------
// Discovery. Port of `services/discovery.ts`
// (`DiscoverySource`/request kinds, `MasterHeartbeat`).
/// Discovery sources (lan/master/secondary-master/favorite/direct).
pub fn discovery_source(source: &str) -> bool {
    ["lan", "master", "secondary-master", "favorite", "direct"].contains(&source)
}

/// Discovery request kinds (info/status).
pub fn discovery_request_kind(kind: &str) -> bool {
    ["info", "status"].contains(&kind)
}

/// `MasterHeartbeat` (5-minute interval; force bypasses the gate).
pub struct MasterHeartbeat {
    pub interval_ms: i64,
    pub next_time: i64,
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
}

#[cfg(test)]
mod tests_discovery {
    use super::*;

    #[test]
    fn sources_and_heartbeat() {
        assert!(discovery_source("master"));
        assert!(!discovery_source("bogus"));
        assert!(discovery_request_kind("info"));
        let mut heartbeat = MasterHeartbeat::new();
        assert!(heartbeat.due(0, false));
        assert!(!heartbeat.due(100, false));
        assert!(heartbeat.due(100, true));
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

#[cfg(test)]
mod tests_reliable {
    use super::*;

    #[test]
    fn toggle_kernels() {
        assert_eq!(flip_bit(0), 1);
        assert_eq!(flip_bit(1), 0);
        assert_eq!(toggle_receive_ok(5, 3), Ok(1));
        assert!(toggle_receive_ok(3, 3).is_err());
        assert!(advance_outgoing(5, 3).is_ok());
        assert!(advance_outgoing(2, 3).is_err());
        assert!(queue_ok(10, 5, 20).is_ok());
        assert!(queue_ok(10, 15, 20).is_err());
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

#[cfg(test)]
mod tests_socks {
    use super::*;

    #[test]
    fn datagrams() {
        assert!(socks_credential_bytes("user").is_ok());
        assert!(socks_credential_bytes(&"a".repeat(256)).is_err());
        let bytes = socks_datagram([127, 0, 0, 1], 27960, &[9, 9]);
        assert_eq!(bytes.len(), 12);
        let (host, port, payload) = read_socks_datagram(&bytes).expect("decode");
        assert_eq!(host, [127, 0, 0, 1]);
        assert_eq!(port, 27960);
        assert_eq!(payload, vec![9, 9]);
        assert!(read_socks_datagram(&bytes[..5]).is_none());
    }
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

#[cfg(test)]
mod tests_datagram {
    use super::*;

    #[test]
    fn limits() {
        assert!(datagram_limits_ok(&Q3_DATAGRAM_LIMITS).is_ok());
        assert!(datagram_limits_ok(&DatagramLimits {
            max_bytes: 0,
            queue_packets: 1
        })
        .is_err());
        assert_eq!(queue_admit(100, false, &Q3_DATAGRAM_LIMITS, 0), 0);
        assert_eq!(queue_admit(20000, false, &Q3_DATAGRAM_LIMITS, 0), 1);
        assert_eq!(queue_admit(100, false, &Q3_DATAGRAM_LIMITS, 256), 2);
    }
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

#[cfg(test)]
mod tests_q2_versions {
    use super::*;

    #[test]
    fn families() {
        assert_eq!(q2_protocol_family(34), 0);
        assert_eq!(q2_protocol_family(1905), 1);
        assert_eq!(q2_protocol_family(1019), 2);
        assert!(q2_long_solid(1905));
        assert!(!q2_long_solid(1904));
        assert!(q2pro_server_state(1019));
        assert_eq!(
            Q2_PROTOCOL_VERSION_Q2PRO_CURRENT,
            Q2_PROTOCOL_VERSION_Q2PRO_SERVER_STATE
        );
    }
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

#[cfg(test)]
mod tests_q1_constants {
    use super::*;

    #[test]
    fn bits() {
        assert_eq!(Q1_PROTOCOL_VERSION, 15);
        assert!(q1_long_entity(U_LONGENTITY));
        assert!(!q1_long_entity(0));
        assert_eq!(DEFAULT_VIEWHEIGHT, 22);
        assert_eq!(SU_ITEMS, 1 << 9);
    }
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

#[cfg(test)]
mod tests_browser_view {
    use super::*;

    #[test]
    fn capacities_and_compare() {
        assert_eq!(q3_browser_capacity(2), 4096);
        assert_eq!(q3_browser_capacity(1), 128);
        assert_eq!(q3_browser_capacity(9), 0);
        assert_eq!(Q3_BROWSER_CACHED, &[1, 2, 3]);
        assert!(same_address_key("a", "a"));
        assert_eq!(strncpyz("abcdef", 4).expect("copy"), "abc");
        assert_eq!(case_compare("a", "A"), 0);
        assert_eq!(case_compare("b", "A"), 1);
    }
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

#[cfg(test)]
mod tests_downloads {
    use super::*;

    #[test]
    fn bounds() {
        assert!(download_size_ok(100).is_ok());
        assert!(download_size_ok(-1).is_err());
        assert!(download_spans_ok(100, &[(0, 49), (50, 99)]).is_ok());
        assert!(download_spans_ok(100, &[(0, 49), (60, 99)]).is_err());
        assert!(download_spans_ok(100, &[(0, 99)]).is_ok());
        assert!(append_fits(50, 50, 100).is_ok());
        assert!(append_fits(50, 51, 100).is_err());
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

#[cfg(test)]
mod guard_tests {
    use super::*;

    #[test]
    fn guards() {
        assert_eq!(printable_peer_text("hi\x1bthere", 256), "hi?there");
        assert!(printable_peer_text("abcd", 2) == "ab");
        assert!(password_matches("secret", "secret"));
        assert!(!password_matches("", "x"));
        assert!(!password_matches("a", "b"));
        assert_eq!(rcon_backoff_seconds(3, 3), 1.0);
        assert_eq!(rcon_backoff_seconds(4, 3), 2.0);
        assert_eq!(rcon_backoff_seconds(20, 3), 60.0);
        assert_eq!(rcon_until(100.0, 3, 3), 101.0);
        assert_eq!(rcon_until(100.0, 2, 3), 100.0);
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

#[cfg(test)]
mod budget_tests {
    use super::*;

    #[test]
    fn budgets() {
        let (ok, balance, _) = movement_budget_admit(1800.0, None, 100.0, 0.0).unwrap();
        assert!(ok);
        assert_eq!(balance, 1700.0);
        let (ok, _, _) = movement_budget_admit(10.0, Some(0.0), 100.0, 0.0).unwrap();
        assert!(!ok);
        assert!(packet_rate_can_send(0.0, 0.0, true, 200.0, 1000.0));
        assert!(packet_rate_can_send(0.0, 0.0, false, 200.0, 1000.0));
        assert!(!packet_rate_can_send(10000.0, 0.0, false, 200.0, 1000.0));
        assert_eq!(packet_rate_sent(0.0, 100.0, 0.0, false, 1000.0), 100.0);
        assert_eq!(packet_rate_sent(0.0, 100.0, 500.0, true, 1000.0), 500.0);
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

#[cfg(test)]
mod session_tests {
    use super::*;

    #[test]
    fn sessions() {
        assert_eq!(canonical_number(-0.0), "-0");
        assert_eq!(canonical_number(1.5), "1.5");
        assert!(admit_unified_wire("a", "a", "s", "s").is_empty());
        assert_eq!(admit_unified_wire("a", "b", "s", "s").len(), 1);
    }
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
    let parts: Vec<&str> = stripped.split(&['.', ':'][..]).collect();
    if parts.len() < 2 || parts.len() > 3 {
        return Err(
            "IPX address must be NETWORK.NODE[:SOCKET] with 8 and 12 hexadecimal digits"
                .to_string(),
        );
    }
    let network_hex = parts[0];
    let node_hex = parts[1];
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
    let port = if parts.len() == 3 {
        parts[2]
            .parse::<i64>()
            .map_err(|_| "IPX socket parse failed".to_string())?
    } else {
        default_port
    };
    Ok((network, node, port))
}

#[cfg(test)]
mod ipxremote_tests {
    use super::*;

    #[test]
    fn remotes() {
        assert!(transport_family_valid(false, "qw"));
        assert!(!transport_family_valid(true, "qw"));
        assert!(transport_family_valid(true, "q1"));
        let (network, node, port) = parse_ipx_remote("deadbeef.0123456789ab:60", 2345).unwrap();
        assert_eq!(network, 0xdeadbeef);
        assert_eq!(node, [0x01, 0x23, 0x45, 0x67, 0x89, 0xab]);
        assert_eq!(port, 60);
        let (_, _, port) = parse_ipx_remote("ipx:deadbeef.0123456789ab", 2345).unwrap();
        assert_eq!(port, 2345);
        assert!(parse_ipx_remote("bogus", 2345).is_err());
        assert!(parse_ipx_remote("zzzz.nothex", 2345).is_err());
    }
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

#[cfg(test)]
mod q3vis_tests {
    use super::*;

    #[test]
    fn q3_visibility_caps() {
        assert_eq!(Q3_MAX_LEAVES, 128);
        assert_eq!(entity_count(0, 5), 6);
        assert_eq!(entity_count(6, 5), 6);
        assert_eq!(area_accumulate(-1, -1, 3), (3, -1));
        assert_eq!(area_accumulate(3, -1, 4), (3, 4));
        assert_eq!(area_accumulate(3, -1, 3), (3, -1));
        assert!(clusters_full(16));
        assert!(!clusters_full(15));
        assert_eq!(
            pvs_byte(&[true, false, true, false, false, false, false, true]),
            0b1000_0101
        );
    }
}
