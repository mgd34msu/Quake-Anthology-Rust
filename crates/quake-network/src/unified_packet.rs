//! Unified packet framing. Port of `src/network/unified/packet.ts`.

pub const UNIFIED_PACKET_HEADER_BYTES: usize = 48;
pub const UNIFIED_SEQUENCE_MAX: u32 = 0xffff_ffff;
pub const UNIFIED_MAX_DATAGRAM: usize = 65507;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UnifiedPacket {
    Ack {
        token: String,
        sequence: u32,
        acknowledged_reliable: u32,
        fragment: u16,
    },
    Data {
        reliable: bool,
        token: String,
        sequence: u32,
        acknowledged_reliable: u32,
        required_reliable_sequence: u32,
        total_bytes: u32,
        fragment_bytes: u32,
        fragment: u16,
        fragments: u16,
        payload: Vec<u8>,
    },
}

/// `unifiedToken` (32 hex chars, lowercase).
pub fn unified_token(token: &str) -> Result<String, String> {
    if token.len() != 32 || !token.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err("Unified channel token must contain 128 bits of hexadecimal".to_string());
    }
    Ok(token.to_ascii_lowercase())
}

fn fragments_of(total: u32, fragment_bytes: u32) -> u32 {
    let total = total as u64;
    let fragment_bytes = fragment_bytes as u64;
    ((total + fragment_bytes - 1) / fragment_bytes).max(1) as u32
}

/// `encodeUnifiedPacket`.
pub fn encode_unified_packet(packet: &UnifiedPacket) -> Result<Vec<u8>, String> {
    let (token, sequence, acknowledged_reliable, fragment, kind) = match packet {
        UnifiedPacket::Ack {
            token,
            sequence,
            acknowledged_reliable,
            fragment,
        } => (token, *sequence, *acknowledged_reliable, *fragment, 0u8),
        UnifiedPacket::Data {
            reliable,
            token,
            sequence,
            acknowledged_reliable,
            fragment,
            ..
        } => (
            token,
            *sequence,
            *acknowledged_reliable,
            *fragment,
            if *reliable { 1 } else { 2 },
        ),
    };
    let token = unified_token(token)?;
    if sequence == 0 {
        return Err("Invalid unified packet sequence".to_string());
    }
    let payload_len = match packet {
        UnifiedPacket::Ack { .. } => 0,
        UnifiedPacket::Data { payload, .. } => payload.len(),
    };
    let mut bytes = vec![0u8; UNIFIED_PACKET_HEADER_BYTES + payload_len];
    bytes[0..4].copy_from_slice(b"QTUC");
    bytes[4] = 1;
    bytes[5] = kind;
    bytes[6] = 0;
    bytes[7] = 0;
    for index in 0..16 {
        bytes[8 + index] = u8::from_str_radix(&token[index * 2..index * 2 + 2], 16).unwrap_or(0);
    }
    bytes[24..28].copy_from_slice(&sequence.to_le_bytes());
    bytes[28..32].copy_from_slice(&acknowledged_reliable.to_le_bytes());
    bytes[44..46].copy_from_slice(&fragment.to_le_bytes());
    if let UnifiedPacket::Data {
        required_reliable_sequence,
        total_bytes,
        fragment_bytes,
        fragments,
        payload,
        ..
    } = packet
    {
        if *fragment_bytes == 0
            || *fragment_bytes as usize > UNIFIED_MAX_DATAGRAM - UNIFIED_PACKET_HEADER_BYTES
        {
            return Err("Invalid unified packet fragment".to_string());
        }
        if *fragments != fragments_of(*total_bytes, *fragment_bytes).min(u16::MAX as u32) as u16 {
            return Err("Invalid unified packet fragment".to_string());
        }
        let expected = (u64::from(*fragment_bytes)).min(
            (u64::from(*total_bytes))
                .saturating_sub(u64::from(fragment) * u64::from(*fragment_bytes)),
        ) as usize;
        if payload.len() != expected {
            return Err("Invalid unified packet fragment".to_string());
        }
        if kind == 1 && *required_reliable_sequence != 0 {
            return Err("Invalid unified packet fragment".to_string());
        }
        bytes[32..36].copy_from_slice(&required_reliable_sequence.to_le_bytes());
        bytes[36..40].copy_from_slice(&total_bytes.to_le_bytes());
        bytes[40..44].copy_from_slice(&fragment_bytes.to_le_bytes());
        bytes[46..48].copy_from_slice(&fragments.to_le_bytes());
        bytes[UNIFIED_PACKET_HEADER_BYTES..].copy_from_slice(payload);
    }
    Ok(bytes)
}

/// `decodeUnifiedPacket` (malformed/foreign never acquire storage).
pub fn decode_unified_packet(bytes: &[u8]) -> Option<UnifiedPacket> {
    if bytes.len() < UNIFIED_PACKET_HEADER_BYTES || bytes.len() > UNIFIED_MAX_DATAGRAM {
        return None;
    }
    if &bytes[0..4] != b"QTUC" || bytes[4] != 1 || u16::from_le_bytes([bytes[6], bytes[7]]) != 0 {
        return None;
    }
    let kind = bytes[5];
    let sequence = u32::from_le_bytes([bytes[24], bytes[25], bytes[26], bytes[27]]);
    let acknowledged_reliable = u32::from_le_bytes([bytes[28], bytes[29], bytes[30], bytes[31]]);
    let fragment = u16::from_le_bytes([bytes[44], bytes[45]]);
    if kind > 2 || sequence == 0 {
        return None;
    }
    let token: String = bytes[8..24].iter().map(|b| format!("{b:02x}")).collect();
    let required = u32::from_le_bytes([bytes[32], bytes[33], bytes[34], bytes[35]]);
    let total = u32::from_le_bytes([bytes[36], bytes[37], bytes[38], bytes[39]]);
    let fragment_bytes = u32::from_le_bytes([bytes[40], bytes[41], bytes[42], bytes[43]]);
    let fragments = u16::from_le_bytes([bytes[46], bytes[47]]);
    if kind == 0 {
        if bytes.len() == UNIFIED_PACKET_HEADER_BYTES
            && required == 0
            && total == 0
            && fragment_bytes == 0
            && fragments == 0
        {
            return Some(UnifiedPacket::Ack {
                token,
                sequence,
                acknowledged_reliable,
                fragment,
            });
        }
        return None;
    }
    if fragment_bytes == 0
        || fragment_bytes as usize > UNIFIED_MAX_DATAGRAM - UNIFIED_PACKET_HEADER_BYTES
    {
        return None;
    }
    if fragments as u32 != fragments_of(total, fragment_bytes).min(u16::MAX as u32) {
        return None;
    }
    if fragment >= fragments {
        return None;
    }
    let expected = (u64::from(fragment_bytes))
        .min((u64::from(total)).saturating_sub(u64::from(fragment) * u64::from(fragment_bytes)))
        as usize;
    if bytes.len() - UNIFIED_PACKET_HEADER_BYTES != expected {
        return None;
    }
    if kind == 1 && required != 0 {
        return None;
    }
    Some(UnifiedPacket::Data {
        reliable: kind == 1,
        token,
        sequence,
        acknowledged_reliable,
        required_reliable_sequence: required,
        total_bytes: total,
        fragment_bytes,
        fragment,
        fragments,
        payload: bytes[UNIFIED_PACKET_HEADER_BYTES..].to_vec(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let packet = UnifiedPacket::Data {
            reliable: true,
            token: "0123456789abcdef0123456789abcdef".to_string(),
            sequence: 7,
            acknowledged_reliable: 3,
            required_reliable_sequence: 0,
            total_bytes: 10,
            fragment_bytes: 10,
            fragment: 0,
            fragments: 1,
            payload: vec![1, 2, 3, 4, 5, 6, 7, 8, 9, 10],
        };
        let bytes = encode_unified_packet(&packet).expect("encode");
        assert_eq!(decode_unified_packet(&bytes), Some(packet));
        assert!(unified_token("ABC").is_err());
        assert_eq!(
            unified_token("0123456789ABCDEF0123456789ABCDEF").expect("token"),
            "0123456789abcdef0123456789abcdef"
        );
    }
}

// ---------------------------------------------------------------------------
// Unified channel limits. Port of `src/network/unified/channel.ts`
// (`UnifiedChannelLimits` defaults + validation).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UnifiedChannelLimits {
    pub datagram_bytes: usize,
    pub message_bytes: usize,
    pub inbound_message_bytes: usize,
    pub queued_reliable_bytes: usize,
    pub queued_reliable_messages: usize,
    pub reliable_window_messages: usize,
    pub fragments: usize,
    pub packets_per_flush: usize,
    pub retry_milliseconds: u64,
    pub maximum_transmissions: usize,
    pub assembly_milliseconds: u64,
}

impl Default for UnifiedChannelLimits {
    fn default() -> Self {
        Self {
            datagram_bytes: 1200,
            message_bytes: 4 * 1024 * 1024,
            inbound_message_bytes: 4 * 1024 * 1024,
            queued_reliable_bytes: 8 * 1024 * 1024,
            queued_reliable_messages: 256,
            reliable_window_messages: 8,
            fragments: 8192,
            packets_per_flush: 32,
            retry_milliseconds: 250,
            maximum_transmissions: 40,
            assembly_milliseconds: 30000,
        }
    }
}

/// Limit validation (`Invalid unified channel limit/capacity`).
pub fn channel_limits_ok(limits: &UnifiedChannelLimits) -> Result<(), String> {
    let values = [
        limits.datagram_bytes,
        limits.message_bytes,
        limits.inbound_message_bytes,
        limits.queued_reliable_bytes,
        limits.queued_reliable_messages,
        limits.reliable_window_messages,
        limits.fragments,
        limits.packets_per_flush,
        limits.retry_milliseconds as usize,
        limits.maximum_transmissions,
        limits.assembly_milliseconds as usize,
    ];
    if values.iter().any(|v| *v < 1) {
        return Err("Invalid unified channel limit".to_string());
    }
    if limits.datagram_bytes <= UNIFIED_PACKET_HEADER_BYTES
        || limits.datagram_bytes > UNIFIED_MAX_DATAGRAM
        || limits.message_bytes as u64 > UNIFIED_SEQUENCE_MAX as u64
        || limits.fragments > 65535
        || limits.reliable_window_messages > 64
        || limits.queued_reliable_bytes < limits.message_bytes
    {
        return Err("Invalid unified channel capacity".to_string());
    }
    Ok(())
}

#[cfg(test)]
mod tests_channel {
    use super::*;

    #[test]
    fn defaults_validate() {
        assert!(channel_limits_ok(&UnifiedChannelLimits::default()).is_ok());
        let mut bad = UnifiedChannelLimits::default();
        bad.datagram_bytes = UNIFIED_PACKET_HEADER_BYTES;
        assert!(channel_limits_ok(&bad).is_err());
    }
}

// ---------------------------------------------------------------------------
// Channel fragmentation/assembly kernels. Port of
// `src/network/unified/channel.ts` (`outgoing`/`append`/queue bounds).
/// Fragment count (payload / datagram content).
pub fn channel_fragments(payload_len: usize, datagram_bytes: usize) -> Result<usize, String> {
    let content = datagram_bytes.saturating_sub(UNIFIED_PACKET_HEADER_BYTES);
    if content == 0 || payload_len > 4 * 1024 * 1024 {
        return Err("Unified message exceeds channel capacity".to_string());
    }
    let fragments = ((payload_len + content - 1) / content).max(1);
    if fragments > 65535 {
        return Err("Unified message exceeds channel capacity".to_string());
    }
    Ok(fragments)
}

/// `append` consistency (required/total/fragmentBytes/fragments match).
pub fn assembly_append_ok(
    assembly_required: u32,
    assembly_total: usize,
    assembly_fragment_bytes: u32,
    assembly_fragments: u16,
    packet_required: u32,
    packet_total: u32,
    packet_fragment_bytes: u32,
    packet_fragments: u16,
) -> bool {
    assembly_required == packet_required
        && assembly_total == packet_total as usize
        && assembly_fragment_bytes == packet_fragment_bytes
        && assembly_fragments == packet_fragments
}

/// Queue bounds (message count + byte budget).
pub fn queue_fits(
    queued_messages: usize,
    queued_bytes: usize,
    payload: usize,
    limits: &UnifiedChannelLimits,
) -> bool {
    queued_messages < limits.queued_reliable_messages
        && queued_bytes + payload <= limits.queued_reliable_bytes
}

/// Fragment offset into the payload.
pub fn fragment_offset(fragment: u16, fragment_bytes: u32) -> usize {
    fragment as usize * fragment_bytes as usize
}

/// Fragment acceptance window (sequence ≤ received + window).
pub fn in_window(sequence: u32, received: u32, window: usize) -> bool {
    sequence <= received.wrapping_add(window as u32)
}

#[cfg(test)]
mod tests_channel_body {
    use super::*;

    #[test]
    fn fragmentation() {
        assert_eq!(channel_fragments(100, 1200).expect("fragments"), 1);
        assert_eq!(channel_fragments(1200, 1200).expect("fragments"), 2);
        assert!(assembly_append_ok(0, 100, 1152, 1, 0, 100, 1152, 1));
        assert!(!assembly_append_ok(0, 100, 1152, 1, 0, 200, 1152, 1));
        let limits = UnifiedChannelLimits::default();
        assert!(queue_fits(0, 0, 100, &limits));
        assert!(!queue_fits(256, 0, 100, &limits));
        assert_eq!(fragment_offset(2, 1152), 2304);
        assert!(in_window(5, 3, 8));
        assert!(!in_window(20, 3, 8));
    }
}
