// SPDX-License-Identifier: GPL-2.0-or-later
//! Reliable sequencing from Quake/QW and Quake II net_chan.c.
//! Port of `src/network/common/reliability.ts` (channels subset).

#[derive(Debug, Clone)]
pub struct TogglePacket {
    pub sequence: i64,
    pub acknowledged: i64,
    pub reliable: bool,
    pub reliable_acknowledged: u8,
    pub payload: Vec<u8>,
}

#[derive(Debug, Clone)]
pub enum ToggleReceive {
    Accepted { dropped: i64, payload: Vec<u8> },
    Rejected,
}

fn flip(value: u8) -> u8 {
    if value == 0 {
        1
    } else {
        0
    }
}

/// QW/Q2's reliable bit protocol; the adapter writes its own header and qport.
pub struct ToggleReliableChannel {
    capacity: usize,
    pending: Vec<u8>,
    reliable: Vec<u8>,
    reliable_sequence: u8,
    incoming_reliable: u8,
    incoming_reliable_ack: u8,
    incoming_ack: i64,
    last_reliable: i64,
    incoming: i64,
    outgoing: i64,
}

impl ToggleReliableChannel {
    pub fn new(capacity: usize, first_sequence: i64) -> Self {
        assert!(capacity > 0, "Invalid reliable capacity");
        Self {
            capacity,
            pending: Vec::new(),
            reliable: Vec::new(),
            reliable_sequence: 0,
            incoming_reliable: 0,
            incoming_reliable_ack: 0,
            incoming_ack: 0,
            last_reliable: 0,
            incoming: 0,
            outgoing: first_sequence,
        }
    }

    pub fn incoming_sequence(&self) -> i64 {
        self.incoming
    }
    pub fn outgoing_sequence(&self) -> i64 {
        self.outgoing
    }

    pub fn advance_outgoing_sequence(&mut self, sequence: i64) {
        assert!(
            sequence >= self.outgoing && sequence <= 0x7fff_ffff,
            "Invalid outgoing sequence advancement"
        );
        self.outgoing = sequence;
    }

    pub fn has_pending_reliable(&self) -> bool {
        !self.pending.is_empty() || !self.reliable.is_empty()
    }

    pub fn queue(&mut self, payload: &[u8]) {
        assert!(
            self.pending.len() + payload.len() <= self.capacity,
            "Reliable message overflow"
        );
        self.pending.extend_from_slice(payload);
    }

    pub fn transmit(&mut self, unreliable: &[u8], payload_capacity: usize) -> TogglePacket {
        assert!(
            payload_capacity <= self.capacity,
            "Invalid packet payload capacity"
        );
        assert!(
            self.outgoing <= 0x7fff_ffff,
            "Channel sequence exhausted; reconnect required"
        );
        let mut send_reliable = self.incoming_ack > self.last_reliable
            && self.incoming_reliable_ack != self.reliable_sequence;
        if self.reliable.is_empty() && !self.pending.is_empty() {
            self.reliable = std::mem::take(&mut self.pending);
            self.reliable_sequence = flip(self.reliable_sequence);
            send_reliable = true;
        }
        let reliable_bytes: &[u8] = if send_reliable { &self.reliable } else { &[] };
        assert!(
            reliable_bytes.len() <= payload_capacity,
            "Reliable payload does not fit packet"
        );
        let include_unreliable = reliable_bytes.len() + unreliable.len() <= payload_capacity;
        let mut payload = Vec::with_capacity(
            reliable_bytes.len()
                + if include_unreliable {
                    unreliable.len()
                } else {
                    0
                },
        );
        payload.extend_from_slice(reliable_bytes);
        if include_unreliable {
            payload.extend_from_slice(unreliable);
        }
        let sequence = self.outgoing;
        self.outgoing += 1;
        if send_reliable {
            self.last_reliable = self.outgoing;
        }
        TogglePacket {
            sequence,
            acknowledged: self.incoming,
            reliable: send_reliable,
            reliable_acknowledged: self.incoming_reliable,
            payload,
        }
    }

    pub fn receive(&mut self, packet: TogglePacket) -> ToggleReceive {
        if packet.sequence <= self.incoming {
            return ToggleReceive::Rejected;
        }
        let dropped = packet.sequence - self.incoming - 1;
        if packet.reliable_acknowledged == self.reliable_sequence {
            self.reliable.clear();
        }
        self.incoming = packet.sequence;
        self.incoming_ack = packet.acknowledged;
        self.incoming_reliable_ack = packet.reliable_acknowledged;
        if packet.reliable {
            self.incoming_reliable = flip(self.incoming_reliable);
        }
        ToggleReceive::Accepted {
            dropped,
            payload: packet.payload,
        }
    }
}

/// NetQuake acknowledges every data packet, including duplicates.
pub struct StopAndWaitChannel {
    max_message_bytes: usize,
    fragment_bytes: usize,
    retry_ms: u64,
    outgoing: u64,
    incoming: u64,
    sending: Option<(Vec<u8>, usize, Option<u64>)>,
    received: Vec<u8>,
    received_len: usize,
}

impl StopAndWaitChannel {
    pub fn new(max_message_bytes: usize, fragment_bytes: usize, retry_ms: u64) -> Self {
        assert!(max_message_bytes > 0, "Invalid max message bytes");
        assert!(
            fragment_bytes > 0 && fragment_bytes <= max_message_bytes,
            "Invalid fragment bytes"
        );
        Self {
            max_message_bytes,
            fragment_bytes,
            retry_ms,
            outgoing: 0,
            incoming: 0,
            sending: None,
            received: vec![0u8; max_message_bytes],
            received_len: 0,
        }
    }

    pub fn retry_ms(&self) -> u64 {
        self.retry_ms
    }

    pub fn start_send(&mut self, message: &[u8]) {
        assert!(
            message.len() <= self.max_message_bytes,
            "Message exceeds maximum"
        );
        self.sending = Some((message.to_vec(), 0, None));
    }

    pub fn is_idle(&self) -> bool {
        self.sending.is_none()
    }

    /// Next fragment to send, or None when idle/acknowledged.
    pub fn next_fragment(&mut self, now_ms: u64) -> Option<(u64, Vec<u8>, bool)> {
        let (bytes, offset, sent_at) = self.sending.as_ref()?;
        if let Some(sent) = *sent_at {
            if now_ms < sent.saturating_add(self.retry_ms) {
                return None;
            }
        }
        let total = bytes.len();
        let end = offset.saturating_add(self.fragment_bytes).min(total);
        let fragment = bytes[*offset..end].to_vec();
        let is_final = end >= total;
        let seq = self.outgoing;
        if let Some((_, _, sent)) = self.sending.as_mut() {
            *sent = Some(now_ms);
        }
        Some((seq, fragment, is_final))
    }

    pub fn acknowledge(&mut self, seq: u64) {
        if self.sending.is_none() {
            return;
        }
        if seq != self.outgoing {
            return;
        }
        let (bytes, offset, _) = self.sending.as_ref().unwrap();
        let total = bytes.len();
        let end = offset.saturating_add(self.fragment_bytes).min(total);
        self.outgoing = self.outgoing.wrapping_add(1);
        if end >= total {
            self.sending = None;
        } else if let Some((_, off, sent)) = self.sending.as_mut() {
            *off = end;
            *sent = None;
        }
    }

    /// Accept a fragment; returns the assembled message when final.
    pub fn receive_fragment(
        &mut self,
        seq: u64,
        fragment: &[u8],
        is_final: bool,
    ) -> Option<Vec<u8>> {
        if seq != self.incoming {
            return None;
        }
        self.incoming = self.incoming.wrapping_add(1);
        let start = self.received_len;
        let end = (start + fragment.len()).min(self.received.len());
        self.received[start..end].copy_from_slice(&fragment[..end - start]);
        self.received_len = end;
        if is_final {
            let message = self.received[..self.received_len].to_vec();
            self.received_len = 0;
            Some(message)
        } else {
            None
        }
    }
}
