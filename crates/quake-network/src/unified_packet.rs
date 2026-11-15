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

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

// ---------------------------------------------------------------------------
// Unified channel. Port of `src/network/unified/channel.ts`
// (`UnifiedChannel`: bounded ordered reliable window plus replaceable
// frames, with queue/retry). Times are milliseconds (`u64`), matching
// the TS `now: number` parameters. One established peer: control uses
// the ordered window; snapshots never block control.

/// One delivered message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UnifiedDelivery {
    Reliable {
        sequence: u32,
        payload: Vec<u8>,
    },
    Frame {
        sequence: u32,
        required_reliable_sequence: u32,
        payload: Vec<u8>,
    },
}

struct Outgoing {
    sequence: u32,
    payload: Vec<u8>,
    required: u32,
    fragments: usize,
    sent: BTreeMap<u16, (u64, u32)>,
    acknowledged: HashSet<u16>,
    next: usize,
}

struct Assembly {
    sequence: u32,
    required: u32,
    fragment_bytes: u32,
    fragments: u16,
    payload: Vec<u8>,
    received: HashSet<u16>,
    started: u64,
}

struct AckRecord {
    sequence: u32,
    fragment: u16,
}

struct WaitingFrame {
    sequence: u32,
    required_reliable_sequence: u32,
    payload: Vec<u8>,
}

/// Stateful reliable/frame channel (`UnifiedChannel`). Error strings
/// match the TS `RangeError`/`Error` rejects verbatim.
pub struct UnifiedChannel {
    token: String,
    limits: UnifiedChannelLimits,
    ended: bool,
    lane: u8,
    next_reliable: u64,
    next_frame: u64,
    reliable_received: u32,
    reliable_acknowledged: u32,
    frame_received: u32,
    newest_frame: u32,
    queued_bytes: usize,
    reliable: Vec<Outgoing>,
    reliable_cursor: usize,
    received_bytes: usize,
    frame: Option<Outgoing>,
    pending_frame: Option<Outgoing>,
    reliable_assemblies: HashMap<u32, Assembly>,
    frame_assembly: Option<Assembly>,
    waiting_frame: Option<WaitingFrame>,
    acknowledgments: VecDeque<(String, AckRecord)>,
}

impl UnifiedChannel {
    pub fn new(token: &str) -> Result<Self, String> {
        Self::with_limits(token, UnifiedChannelLimits::default())
    }

    /// Overrides apply by mutating `UnifiedChannelLimits::default()`
    /// before passing it in (the TS constructor merges partial limits;
    /// for the inbound default to follow an overridden message size,
    /// set `inbound_message_bytes` alongside `message_bytes`).
    pub fn with_limits(token: &str, limits: UnifiedChannelLimits) -> Result<Self, String> {
        let token = unified_token(token)?;
        channel_limits_ok(&limits)?;
        Ok(Self {
            token,
            limits,
            ended: false,
            lane: 0,
            next_reliable: 1,
            next_frame: 1,
            reliable_received: 0,
            reliable_acknowledged: 0,
            frame_received: 0,
            newest_frame: 0,
            queued_bytes: 0,
            reliable: Vec::new(),
            reliable_cursor: 0,
            received_bytes: 0,
            frame: None,
            pending_frame: None,
            reliable_assemblies: HashMap::new(),
            frame_assembly: None,
            waiting_frame: None,
            acknowledgments: VecDeque::new(),
        })
    }

    pub fn closed(&self) -> bool {
        self.ended
    }

    pub fn received_reliable_sequence(&self) -> u32 {
        self.reliable_received
    }

    pub fn acknowledged_reliable_sequence(&self) -> u32 {
        self.reliable_acknowledged
    }

    fn window_messages(&self) -> usize {
        self.limits
            .reliable_window_messages
            .min(self.limits.queued_reliable_messages)
    }

    fn open(&self) -> Result<(), String> {
        if self.ended {
            Err("Unified channel is closed".to_string())
        } else {
            Ok(())
        }
    }

    fn outgoing(&self, payload: &[u8], sequence: u64, required: u32) -> Result<Outgoing, String> {
        let content = self
            .limits
            .datagram_bytes
            .saturating_sub(UNIFIED_PACKET_HEADER_BYTES);
        if content == 0 {
            return Err("Unified message exceeds channel capacity".to_string());
        }
        let fragments = ((payload.len() + content - 1) / content).max(1);
        if payload.len() > self.limits.message_bytes || fragments > self.limits.fragments {
            return Err("Unified message exceeds channel capacity".to_string());
        }
        if sequence > UNIFIED_SEQUENCE_MAX as u64 {
            return Err("Unified sequence exhausted; reconnect required".to_string());
        }
        Ok(Outgoing {
            sequence: sequence as u32,
            payload: payload.to_vec(),
            required,
            fragments,
            sent: BTreeMap::new(),
            acknowledged: HashSet::new(),
            next: 0,
        })
    }

    pub fn queue_reliable(&mut self, payload: &[u8]) -> Result<u32, String> {
        self.open()?;
        if self.reliable.len() >= self.limits.queued_reliable_messages
            || self.queued_bytes + payload.len() > self.limits.queued_reliable_bytes
        {
            return Err("Unified reliable queue overflow".to_string());
        }
        let message = self.outgoing(payload, self.next_reliable, 0)?;
        let sequence = message.sequence;
        self.next_reliable += 1;
        self.queued_bytes += payload.len();
        self.reliable.push(message);
        Ok(sequence)
    }

    pub fn queue_frame(&mut self, payload: &[u8], required_reliable_sequence: u32) -> Result<(), String> {
        self.open()?;
        if (required_reliable_sequence as u64) >= self.next_reliable {
            return Err("Frame depends on an unqueued reliable message".to_string());
        }
        let frame = self.outgoing(payload, self.next_frame, required_reliable_sequence)?;
        self.next_frame += 1;
        if self.frame.is_none() {
            self.frame = Some(frame);
        } else {
            // The pending frame replaces any queued-but-unsent one.
            self.pending_frame = Some(frame);
        }
        Ok(())
    }

    fn expire(&mut self, now: u64) -> Result<(), String> {
        if self
            .reliable_assemblies
            .values()
            .any(|assembly| now.saturating_sub(assembly.started) >= self.limits.assembly_milliseconds)
        {
            self.close();
            return Err("Unified reliable assembly timed out".to_string());
        }
        if self
            .frame_assembly
            .as_ref()
            .map(|assembly| now.saturating_sub(assembly.started) >= self.limits.assembly_milliseconds)
            .unwrap_or(false)
        {
            self.frame_assembly = None;
        }
        Ok(())
    }

    fn acknowledge(&mut self, sequence: u32, fragment: u16) {
        // A single cumulative ACK suffices for every delivered duplicate.
        let key = if sequence <= self.reliable_received {
            "delivered".to_string()
        } else {
            format!("{sequence}:{fragment}")
        };
        if let Some((_, stored)) = self
            .acknowledgments
            .iter_mut()
            .find(|(key_, _)| *key_ == key)
        {
            stored.sequence = sequence;
            stored.fragment = fragment;
        } else {
            self.acknowledgments
                .push_back((key, AckRecord { sequence, fragment }));
        }
    }

    fn accept_acknowledgment(&mut self, packet: &UnifiedPacket) {
        let (cumulative, is_ack, ack_sequence, ack_fragment) = match packet {
            UnifiedPacket::Ack {
                sequence,
                acknowledged_reliable,
                fragment,
                ..
            } => (*acknowledged_reliable, true, *sequence, *fragment),
            UnifiedPacket::Data {
                sequence,
                acknowledged_reliable,
                fragment,
                ..
            } => (*acknowledged_reliable, false, *sequence, *fragment),
        };
        if let Some(end) = self
            .reliable
            .iter()
            .position(|message| message.sequence == cumulative)
        {
            if end < self.window_messages()
                && self.reliable[..=end]
                    .iter()
                    .all(|message| message.next == message.fragments)
            {
                let drained: Vec<Outgoing> = self.reliable.drain(..=end).collect();
                for message in drained {
                    self.queued_bytes -= message.payload.len();
                }
                self.reliable_acknowledged = cumulative;
            }
        }
        if is_ack {
            let window = self.window_messages().min(self.reliable.len());
            if let Some(message) = self.reliable[..window]
                .iter_mut()
                .find(|message| message.sequence == ack_sequence)
            {
                if message.sent.contains_key(&ack_fragment) {
                    message.acknowledged.insert(ack_fragment);
                }
            }
        }
    }

    fn assemble(
        &mut self,
        sequence: u32,
        required: u32,
        fragment_bytes: u32,
        fragments: u16,
        total_bytes: u32,
        now: u64,
    ) -> Assembly {
        Assembly {
            sequence,
            required,
            fragment_bytes,
            fragments,
            payload: vec![0u8; total_bytes as usize],
            received: HashSet::new(),
            started: now,
        }
    }

    fn append(
        assembly: &mut Assembly,
        required: u32,
        total_bytes: u32,
        fragment_bytes: u32,
        fragments: u16,
        fragment: u16,
        payload: &[u8],
    ) -> bool {
        if assembly.required != required
            || assembly.payload.len() != total_bytes as usize
            || assembly.fragment_bytes != fragment_bytes
            || assembly.fragments != fragments
        {
            return false;
        }
        if !assembly.received.contains(&fragment) {
            let offset = fragment as usize * fragment_bytes as usize;
            if offset + payload.len() <= assembly.payload.len() {
                assembly.payload[offset..offset + payload.len()].copy_from_slice(payload);
            }
            assembly.received.insert(fragment);
        }
        true
    }

    fn release_frame(&mut self, delivered: &mut Vec<UnifiedDelivery>) {
        let Some(frame) = &self.waiting_frame else {
            return;
        };
        if frame.required_reliable_sequence > self.reliable_received {
            return;
        }
        let frame = self.waiting_frame.take().unwrap();
        if frame.sequence <= self.frame_received {
            return;
        }
        self.frame_received = frame.sequence;
        delivered.push(UnifiedDelivery::Frame {
            sequence: frame.sequence,
            required_reliable_sequence: frame.required_reliable_sequence,
            payload: frame.payload,
        });
    }

    pub fn receive(&mut self, datagram: &[u8], now: u64) -> Result<Vec<UnifiedDelivery>, String> {
        self.open()?;
        self.expire(now)?;
        if datagram.len() > self.limits.datagram_bytes {
            return Ok(Vec::new());
        }
        let Some(packet) = decode_unified_packet(datagram) else {
            return Ok(Vec::new());
        };
        let token = match &packet {
            UnifiedPacket::Ack { token, .. } | UnifiedPacket::Data { token, .. } => token.as_str(),
        };
        if token != self.token {
            return Ok(Vec::new());
        }
        if let UnifiedPacket::Data {
            total_bytes,
            fragments,
            ..
        } = &packet
        {
            if *total_bytes as usize > self.limits.inbound_message_bytes
                || *fragments as usize > self.limits.fragments
            {
                return Ok(Vec::new());
            }
        }
        self.accept_acknowledgment(&packet);
        let mut delivered = Vec::new();
        let UnifiedPacket::Data {
            reliable,
            sequence,
            fragment,
            required_reliable_sequence,
            total_bytes,
            fragment_bytes,
            fragments,
            payload,
            ..
        } = packet
        else {
            return Ok(delivered);
        };
        if reliable {
            if sequence <= self.reliable_received {
                self.acknowledge(sequence, fragment);
                return Ok(delivered);
            }
            let window = self.window_messages();
            if sequence as u64 > self.reliable_received as u64 + window as u64 {
                return Ok(delivered);
            }
            if !self.reliable_assemblies.contains_key(&sequence) {
                // Future assemblies cannot occupy the space needed to
                // close the first gap.
                let mut reserve = 0usize;
                let mut expected = self.reliable_received.wrapping_add(1);
                while expected < sequence {
                    if !self.reliable_assemblies.contains_key(&expected) {
                        reserve = self.limits.inbound_message_bytes;
                        break;
                    }
                    expected = expected.wrapping_add(1);
                }
                if self.received_bytes + total_bytes as usize + reserve
                    > self.limits.queued_reliable_bytes
                {
                    return Ok(delivered);
                }
                let assembly = self.assemble(
                    sequence,
                    required_reliable_sequence,
                    fragment_bytes,
                    fragments,
                    total_bytes,
                    now,
                );
                self.reliable_assemblies.insert(sequence, assembly);
                self.received_bytes += total_bytes as usize;
            }
            let assembly = self.reliable_assemblies.get_mut(&sequence).unwrap();
            if !Self::append(
                assembly,
                required_reliable_sequence,
                total_bytes,
                fragment_bytes,
                fragments,
                fragment,
                &payload,
            ) {
                return Ok(delivered);
            }
            self.acknowledge(sequence, fragment);
            loop {
                let ready = self.reliable_received.wrapping_add(1);
                let complete = self
                    .reliable_assemblies
                    .get(&ready)
                    .map(|assembly| assembly.received.len() == assembly.fragments as usize)
                    .unwrap_or(false);
                if !complete {
                    break;
                }
                let assembly = self.reliable_assemblies.remove(&ready).unwrap();
                self.reliable_received = assembly.sequence;
                self.received_bytes -= assembly.payload.len();
                delivered.push(UnifiedDelivery::Reliable {
                    sequence: assembly.sequence,
                    payload: assembly.payload,
                });
            }
            if !delivered.is_empty() {
                self.acknowledgments
                    .retain(|(_, ack)| ack.sequence > self.reliable_received);
                self.acknowledge(sequence, fragment);
                self.release_frame(&mut delivered);
            }
        } else {
            if sequence <= self.frame_received || sequence < self.newest_frame {
                return Ok(delivered);
            }
            if sequence > self.newest_frame {
                self.newest_frame = sequence;
                self.frame_assembly = None;
            }
            if self
                .waiting_frame
                .as_ref()
                .map(|frame| frame.sequence)
                == Some(sequence)
            {
                return Ok(delivered);
            }
            if self.frame_assembly.is_none() {
                self.frame_assembly = Some(self.assemble(
                    sequence,
                    required_reliable_sequence,
                    fragment_bytes,
                    fragments,
                    total_bytes,
                    now,
                ));
            }
            let complete = {
                let assembly = self.frame_assembly.as_mut().unwrap();
                if !Self::append(
                    assembly,
                    required_reliable_sequence,
                    total_bytes,
                    fragment_bytes,
                    fragments,
                    fragment,
                    &payload,
                ) {
                    return Ok(delivered);
                }
                assembly.received.len() == assembly.fragments as usize
            };
            if complete {
                let assembly = self.frame_assembly.take().unwrap();
                self.waiting_frame = Some(WaitingFrame {
                    sequence: assembly.sequence,
                    required_reliable_sequence: assembly.required,
                    payload: assembly.payload,
                });
                self.release_frame(&mut delivered);
            }
        }
        Ok(delivered)
    }

    fn data_packet(&self, message: &Outgoing, reliable: bool, fragment: u16) -> Vec<u8> {
        let fragment_bytes = (self.limits.datagram_bytes - UNIFIED_PACKET_HEADER_BYTES) as u32;
        let start = fragment as usize * fragment_bytes as usize;
        let end = (start + fragment_bytes as usize).min(message.payload.len());
        encode_unified_packet(&UnifiedPacket::Data {
            reliable,
            token: self.token.clone(),
            sequence: message.sequence,
            acknowledged_reliable: self.reliable_received,
            required_reliable_sequence: message.required,
            total_bytes: message.payload.len() as u32,
            fragment_bytes,
            fragment,
            fragments: message.fragments as u16,
            payload: message.payload[start..end].to_vec(),
        })
        .expect("channel-built data packets encode")
    }

    fn send_reliable(&mut self, now: u64) -> Result<Option<Vec<u8>>, String> {
        let count = self.reliable.len().min(self.window_messages());
        for _ in 0..count {
            let index = self.reliable_cursor % count;
            self.reliable_cursor = (index + 1) % count;
            let Some((fragment, progressive)) =
                Self::pick_fragment(&self.reliable[index], index, now, &self.limits)
            else {
                continue;
            };
            let attempts = self.reliable[index]
                .sent
                .get(&fragment)
                .map(|(_, attempts)| *attempts)
                .unwrap_or(0)
                + 1;
            if (attempts as usize) > self.limits.maximum_transmissions {
                self.close();
                return Err("Unified reliable retry limit exceeded".to_string());
            }
            let message = &mut self.reliable[index];
            message.sent.insert(fragment, (now, attempts));
            if progressive {
                message.next += 1;
            }
            return Ok(Some(self.data_packet(&self.reliable[index], true, fragment)));
        }
        Ok(None)
    }

    fn pick_fragment(
        message: &Outgoing,
        index: usize,
        now: u64,
        limits: &UnifiedChannelLimits,
    ) -> Option<(u16, bool)> {
        if message.next < message.fragments {
            return Some((message.next as u16, true));
        }
        for (candidate, sent) in &message.sent {
            if !message.acknowledged.contains(candidate)
                && now.saturating_sub(sent.0) >= limits.retry_milliseconds
            {
                return Some((*candidate, false));
            }
        }
        if index == 0 && message.acknowledged.len() == message.fragments {
            // Probe only the head for a lost cumulative ACK; buffered
            // successors wait.
            let probe = (message.fragments - 1) as u16;
            if let Some(sent) = message.sent.get(&probe) {
                if now.saturating_sub(sent.0) >= limits.retry_milliseconds {
                    return Some((probe, false));
                }
            }
        }
        None
    }

    fn send_frame(&mut self) -> Option<Vec<u8>> {
        let message = self.frame.as_ref()?;
        let fragment = message.next as u16;
        let packet = self.data_packet(message, false, fragment);
        let message = self.frame.as_mut().unwrap();
        message.next += 1;
        if message.next == message.fragments {
            self.frame = self.pending_frame.take();
        }
        Some(packet)
    }

    fn send_ack(&mut self) -> Option<Vec<u8>> {
        let (_, record) = self.acknowledgments.pop_front()?;
        Some(
            encode_unified_packet(&UnifiedPacket::Ack {
                token: self.token.clone(),
                sequence: record.sequence,
                acknowledged_reliable: self.reliable_received,
                fragment: record.fragment,
            })
            .expect("channel-built acks encode"),
        )
    }

    pub fn flush(&mut self, now: u64) -> Result<Vec<Vec<u8>>, String> {
        self.open()?;
        self.expire(now)?;
        let mut packets = Vec::new();
        while packets.len() < self.limits.packets_per_flush {
            let mut progress = false;
            for _ in 0..3 {
                if packets.len() >= self.limits.packets_per_flush {
                    break;
                }
                let lane = self.lane;
                self.lane = (self.lane + 1) % 3;
                let packet = match lane {
                    0 => self.send_ack(),
                    1 => self.send_reliable(now)?,
                    _ => self.send_frame(),
                };
                if let Some(packet) = packet {
                    packets.push(packet);
                    progress = true;
                }
            }
            if !progress {
                break;
            }
        }
        Ok(packets)
    }

    pub fn close(&mut self) {
        self.ended = true;
        self.reliable.clear();
        self.queued_bytes = 0;
        self.frame = None;
        self.pending_frame = None;
        self.reliable_assemblies.clear();
        self.received_bytes = 0;
        self.frame_assembly = None;
        self.waiting_frame = None;
        self.acknowledgments.clear();
    }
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

#[cfg(test)]
mod tests_unified_channel {
    use super::*;

    const TOKEN: &str = "0123456789abcdef0123456789abcdef";

    fn pair() -> (UnifiedChannel, UnifiedChannel) {
        (
            UnifiedChannel::new(TOKEN).unwrap(),
            UnifiedChannel::new(TOKEN).unwrap(),
        )
    }

    fn small_limits() -> UnifiedChannelLimits {
        let mut limits = UnifiedChannelLimits::default();
        limits.datagram_bytes = 64;
        limits
    }

    #[test]
    fn reliable_round_trip() {
        let (mut a, mut b) = pair();
        assert_eq!(a.queue_reliable(b"alpha").unwrap(), 1);
        let packets = a.flush(1000).unwrap();
        assert_eq!(packets.len(), 1);
        let delivered = b.receive(&packets[0], 1000).unwrap();
        assert_eq!(
            delivered,
            vec![UnifiedDelivery::Reliable {
                sequence: 1,
                payload: b"alpha".to_vec(),
            }]
        );
        assert_eq!(b.received_reliable_sequence(), 1);
        let acks = b.flush(1000).unwrap();
        assert_eq!(acks.len(), 1);
        assert!(a.receive(&acks[0], 1000).unwrap().is_empty());
        assert_eq!(a.acknowledged_reliable_sequence(), 1);
        assert!(a.flush(1000).unwrap().is_empty());
    }

    #[test]
    fn frame_waits_for_required_reliable() {
        let (mut a, mut b) = pair();
        a.queue_reliable(b"control").unwrap();
        a.queue_frame(b"snap", 1).unwrap();
        let packets = a.flush(1000).unwrap();
        assert_eq!(packets.len(), 2);
        let (reliable, frame) = (&packets[0], &packets[1]);
        // Frame first: required reliable sequence not yet received.
        assert!(b.receive(frame, 1000).unwrap().is_empty());
        let delivered = b.receive(reliable, 1000).unwrap();
        assert_eq!(
            delivered,
            vec![
                UnifiedDelivery::Reliable {
                    sequence: 1,
                    payload: b"control".to_vec(),
                },
                UnifiedDelivery::Frame {
                    sequence: 1,
                    required_reliable_sequence: 1,
                    payload: b"snap".to_vec(),
                },
            ]
        );
    }

    #[test]
    fn multi_fragment_reliable_reassembles() {
        let (mut a, mut b) = (
            UnifiedChannel::with_limits(TOKEN, small_limits()).unwrap(),
            UnifiedChannel::with_limits(TOKEN, small_limits()).unwrap(),
        );
        let payload: Vec<u8> = (0..100u32).map(|i| (i % 251) as u8).collect();
        a.queue_reliable(&payload).unwrap();
        let packets = a.flush(1000).unwrap();
        assert!(packets.len() >= 7);
        let mut all = Vec::new();
        for packet in &packets {
            all.extend(b.receive(packet, 1000).unwrap());
        }
        assert_eq!(
            all,
            vec![UnifiedDelivery::Reliable {
                sequence: 1,
                payload: payload.clone(),
            }]
        );
        // One collapsed ack drains the sender queue.
        let acks = b.flush(1000).unwrap();
        for ack in &acks {
            a.receive(ack, 1000).unwrap();
        }
        assert_eq!(a.acknowledged_reliable_sequence(), 1);
        assert!(a.flush(1000).unwrap().is_empty());
    }

    #[test]
    fn retry_after_deadline() {
        let (mut a, mut b) = pair();
        a.queue_reliable(b"again").unwrap();
        let first = a.flush(1000).unwrap();
        assert_eq!(first.len(), 1);
        // Not delivered; nothing is lost, but no retry before the deadline.
        assert!(a.flush(1249).unwrap().is_empty());
        let second = a.flush(1250).unwrap();
        assert_eq!(second.len(), 1);
        let delivered = b.receive(&second[0], 1250).unwrap();
        assert_eq!(delivered.len(), 1);
    }

    #[test]
    fn retry_limit_closes_channel() {
        let mut limits = UnifiedChannelLimits::default();
        limits.retry_milliseconds = 10;
        limits.maximum_transmissions = 2;
        let mut a = UnifiedChannel::with_limits(TOKEN, limits).unwrap();
        a.queue_reliable(b"doomed").unwrap();
        assert_eq!(a.flush(0).unwrap().len(), 1);
        assert_eq!(a.flush(10).unwrap().len(), 1);
        assert_eq!(
            a.flush(20).unwrap_err(),
            "Unified reliable retry limit exceeded"
        );
        assert!(a.closed());
        assert_eq!(a.flush(30).unwrap_err(), "Unified channel is closed");
    }

    #[test]
    fn head_probe_after_fragment_acks() {
        let mut limits = small_limits();
        limits.retry_milliseconds = 10;
        let mut a = UnifiedChannel::with_limits(TOKEN, limits).unwrap();
        let payload = vec![0u8; 100];
        a.queue_reliable(&payload).unwrap();
        // All fragments sent (7 packets); ack every fragment without a
        // cumulative ack, so the head probes on its last fragment.
        let packets = a.flush(0).unwrap();
        assert_eq!(packets.len(), 7);
        for fragment in 0..7u16 {
            let ack = encode_unified_packet(&UnifiedPacket::Ack {
                token: TOKEN.to_string(),
                sequence: 1,
                acknowledged_reliable: 0,
                fragment,
            })
            .unwrap();
            a.receive(&ack, 5).unwrap();
        }
        let probes = a.flush(20).unwrap();
        assert_eq!(probes.len(), 1);
        match decode_unified_packet(&probes[0]).unwrap() {
            UnifiedPacket::Data {
                reliable,
                sequence,
                fragment,
                ..
            } => {
                assert!(reliable);
                assert_eq!(sequence, 1);
                assert_eq!(fragment, 6);
            }
            other => panic!("unexpected probe {other:?}"),
        }
    }

    #[test]
    fn queue_and_capacity_errors() {
        let (mut a, _) = pair();
        for _ in 0..256 {
            a.queue_reliable(b"x").unwrap();
        }
        assert_eq!(
            a.queue_reliable(b"x").unwrap_err(),
            "Unified reliable queue overflow"
        );
        let mut small = UnifiedChannelLimits::default();
        small.message_bytes = 10;
        let mut b = UnifiedChannel::with_limits(TOKEN, small).unwrap();
        assert_eq!(
            b.queue_reliable(&[0u8; 11]).unwrap_err(),
            "Unified message exceeds channel capacity"
        );
        let (mut c, _) = pair();
        assert_eq!(
            c.queue_frame(b"snap", 1).unwrap_err(),
            "Frame depends on an unqueued reliable message"
        );
        assert_eq!(
            UnifiedChannel::new("not-a-token").err().unwrap(),
            "Unified channel token must contain 128 bits of hexadecimal"
        );
        let mut bad = UnifiedChannelLimits::default();
        bad.datagram_bytes = UNIFIED_PACKET_HEADER_BYTES;
        assert_eq!(
            UnifiedChannel::with_limits(TOKEN, bad).err().unwrap(),
            "Invalid unified channel capacity"
        );
    }

    #[test]
    fn malformed_and_foreign_ignored() {
        let (mut a, _) = pair();
        assert!(a.receive(b"garbage", 1000).unwrap().is_empty());
        assert!(a.receive(&[], 1000).unwrap().is_empty());
        // Foreign token.
        let foreign = encode_unified_packet(&UnifiedPacket::Data {
            reliable: true,
            token: "ffffffffffffffffffffffffffffffff".to_string(),
            sequence: 1,
            acknowledged_reliable: 0,
            required_reliable_sequence: 0,
            total_bytes: 3,
            fragment_bytes: 3,
            fragment: 0,
            fragments: 1,
            payload: b"abc".to_vec(),
        })
        .unwrap();
        assert!(a.receive(&foreign, 1000).unwrap().is_empty());
        assert_eq!(a.received_reliable_sequence(), 0);
        // Datagrams beyond the local size budget.
        assert!(a.receive(&vec![0u8; 1201], 1000).unwrap().is_empty());
    }

    #[test]
    fn oversized_inbound_ignored() {
        let mut limits = UnifiedChannelLimits::default();
        limits.inbound_message_bytes = 8;
        let mut b = UnifiedChannel::with_limits(TOKEN, limits).unwrap();
        let mut a = UnifiedChannel::new(TOKEN).unwrap();
        a.queue_reliable(b"0123456789abc").unwrap();
        let packets = a.flush(1000).unwrap();
        assert!(b.receive(&packets[0], 1000).unwrap().is_empty());
        assert_eq!(b.received_reliable_sequence(), 0);
    }

    #[test]
    fn assembly_timeout_closes_channel() {
        let mut limits = small_limits();
        limits.assembly_milliseconds = 100;
        let mut a = UnifiedChannel::with_limits(TOKEN, limits).unwrap();
        let mut b = UnifiedChannel::with_limits(TOKEN, limits).unwrap();
        a.queue_reliable(&vec![0u8; 100]).unwrap();
        let packets = a.flush(1000).unwrap();
        assert!(b.receive(&packets[0], 1000).unwrap().is_empty());
        assert_eq!(
            b.receive(&[], 1100).unwrap_err(),
            "Unified reliable assembly timed out"
        );
        assert!(b.closed());
    }

    #[test]
    fn newest_frame_wins() {
        let limits = small_limits();
        let mut a = UnifiedChannel::with_limits(TOKEN, limits).unwrap();
        let mut b = UnifiedChannel::with_limits(TOKEN, limits).unwrap();
        let first = vec![1u8; 40];
        let second = vec![2u8; 40];
        a.queue_frame(&first, 0).unwrap();
        a.queue_frame(&second, 0).unwrap();
        let packets = a.flush(1000).unwrap();
        let mut first_packets = Vec::new();
        let mut second_packets = Vec::new();
        for packet in &packets {
            match decode_unified_packet(packet).unwrap() {
                UnifiedPacket::Data { sequence, .. } if sequence == 1 => first_packets.push(packet.clone()),
                UnifiedPacket::Data { sequence, .. } if sequence == 2 => second_packets.push(packet.clone()),
                _ => panic!("unexpected packet"),
            }
        }
        // Feed one fragment of the older frame, then the whole newer one.
        assert!(b.receive(&first_packets[0], 1000).unwrap().is_empty());
        let mut delivered = Vec::new();
        for packet in &second_packets {
            delivered.extend(b.receive(packet, 1000).unwrap());
        }
        assert_eq!(
            delivered,
            vec![UnifiedDelivery::Frame {
                sequence: 2,
                required_reliable_sequence: 0,
                payload: second,
            }]
        );
    }

    #[test]
    fn pending_frame_replaces_unsent() {
        let (mut a, _) = pair();
        a.queue_frame(b"one", 0).unwrap();
        a.queue_frame(b"two", 0).unwrap();
        a.queue_frame(b"three", 0).unwrap();
        // TS `queueFrame` replaces `pendingFrame` while the active
        // frame is unsent (channel.ts queueFrame: `else
        // this.pendingFrame = frame`), so "two" is dropped in favour
        // of "three" before any flush. TS `flush` drains everything
        // in one call (channel.ts flush loops until no progress,
        // promoting `pendingFrame` inside `sendFrame` as soon as the
        // active frame completes), so the counted thing -- flushed
        // datagrams -- is 2: [seq1 "one", seq3 "three"], never seq2.
        let flushed = a.flush(1000).unwrap();
        assert_eq!(flushed.len(), 2);
        let decoded: Vec<(u32, Vec<u8>)> = flushed
            .iter()
            .map(|packet| match decode_unified_packet(packet).unwrap() {
                UnifiedPacket::Data {
                    sequence, payload, ..
                } => (sequence, payload),
                other => panic!("unexpected {other:?}"),
            })
            .collect();
        assert_eq!(
            decoded,
            vec![(1, b"one".to_vec()), (3, b"three".to_vec())]
        );
        assert!(a.flush(1000).unwrap().is_empty());
    }

    #[test]
    fn duplicate_delivery_collapses_ack() {
        let (mut a, mut b) = pair();
        a.queue_reliable(b"once").unwrap();
        let packets = a.flush(1000).unwrap();
        assert_eq!(b.receive(&packets[0], 1000).unwrap().len(), 1);
        // Duplicate: no second delivery, ack state stays a single entry.
        assert!(b.receive(&packets[0], 1000).unwrap().is_empty());
        let acks = b.flush(1000).unwrap();
        assert_eq!(acks.len(), 1);
        match decode_unified_packet(&acks[0]).unwrap() {
            UnifiedPacket::Ack {
                sequence,
                acknowledged_reliable,
                ..
            } => {
                assert_eq!(sequence, 1);
                assert_eq!(acknowledged_reliable, 1);
            }
            other => panic!("unexpected {other:?}"),
        }
        a.receive(&acks[0], 1000).unwrap();
        assert_eq!(a.acknowledged_reliable_sequence(), 1);
        assert!(a.flush(1000).unwrap().is_empty());
    }

    #[test]
    fn close_rejects_everything() {
        let (mut a, _) = pair();
        a.queue_reliable(b"x").unwrap();
        a.close();
        assert!(a.closed());
        assert_eq!(
            a.queue_reliable(b"x").unwrap_err(),
            "Unified channel is closed"
        );
        assert_eq!(a.flush(1000).unwrap_err(), "Unified channel is closed");
        assert_eq!(a.receive(&[], 1000).unwrap_err(), "Unified channel is closed");
        a.close();
    }
}
