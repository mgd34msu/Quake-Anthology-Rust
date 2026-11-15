// SPDX-License-Identifier: GPL-2.0-or-later
//! KEX LAN reliable channel (`network/q2/kex/channel.ts`).
//!
//! Framing is the [`crate::kex_wire`] codec; the pending reliable
//! backlog is a plain FIFO here. The TS `EventRing` single-cursor
//! retire is equivalent to popping acknowledged entries.
//! Compression mirrors `node:zlib` `deflateSync`/`inflateSync`
//! with the `KEX_MESSAGE_BYTES` output cap.

use crate::kex_wire::{
    read_kex_packet, write_kex_packet, KexPacket, KEX_DATAGRAM_BYTES, KEX_MESSAGE_BYTES,
};
use std::collections::VecDeque;
use std::io::{Read, Write};

/// `KexMessage` in `channel.ts`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KexMessage {
    pub kind: u8,
    pub payload: Vec<u8>,
}

#[derive(Clone, Debug)]
struct Pending {
    reliable: u16,
    bytes: Vec<u8>,
}

struct Fragments {
    kind: u8,
    sequence: u16,
    bytes: Vec<u8>,
}

/// `KexChannel` in `channel.ts`. The `emit` closure sends one
/// framed datagram and reports acceptance, as in TS.
pub struct KexChannel<E: FnMut(&[u8]) -> bool> {
    emit: E,
    sequence: u16,
    reliable: u16,
    incoming_sequence: u16,
    incoming_reliable: u16,
    pending: VecDeque<Pending>,
    pending_bytes: usize,
    retry_at: u64,
    retries: u8,
    received_at: u64,
    acknowledgment: u8,
    fragments: Option<Fragments>,
}

fn deflate(payload: &[u8]) -> Result<Vec<u8>, String> {
    let mut encoder =
        flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
    encoder
        .write_all(payload)
        .map_err(|error| error.to_string())?;
    encoder.finish().map_err(|error| error.to_string())
}

fn inflate(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let mut decoder = flate2::read::DeflateDecoder::new(bytes);
    let mut out = Vec::new();
    decoder
        .read_to_end(&mut out)
        .map_err(|error| error.to_string())?;
    if out.len() > KEX_MESSAGE_BYTES {
        return Err("KEX inflated message exceeds limit".to_string());
    }
    Ok(out)
}

impl<E: FnMut(&[u8]) -> bool> KexChannel<E> {
    pub fn new(emit: E) -> Self {
        Self {
            emit,
            sequence: 0,
            reliable: 0,
            incoming_sequence: 0,
            incoming_reliable: 0,
            pending: VecDeque::new(),
            pending_bytes: 0,
            retry_at: 0,
            retries: 0,
            received_at: 0,
            acknowledgment: 0,
            fragments: None,
        }
    }

    /// `send(kind, payload, mode, now)`. `mode` is 0 (unsequenced),
    /// 2 (sequential), or 3 (reliable).
    pub fn send(&mut self, kind: u8, payload: &[u8], mode: u8, now: u64) -> Result<bool, String> {
        if payload.len() > KEX_MESSAGE_BYTES {
            return Err("Invalid KEX message".to_string());
        }
        let mut data: Vec<u8> = payload.to_vec();
        let mut message_kind = kind;
        if kind < 127 && payload.len() >= 128 {
            let compressed = deflate(payload)?;
            if compressed.len() + 1 < payload.len() {
                data = Vec::with_capacity(compressed.len() + 1);
                data.push(kind);
                data.extend_from_slice(&compressed);
                message_kind = 127;
            }
        }
        let fragmented = data.len() + if mode == 0 { 3 } else { 7 } > KEX_DATAGRAM_BYTES;
        if fragmented && mode == 0 {
            return Err("Unsequenced KEX message cannot be fragmented".to_string());
        }
        if mode == 3
            && self.pending_bytes + data.len() + data.len().div_ceil(1393) * 7
                > KEX_MESSAGE_BYTES * 2
        {
            return Err("KEX reliable queue is full".to_string());
        }
        let mut position = 0usize;
        let mut first = true;
        let mut accepted = true;
        loop {
            let capacity =
                KEX_DATAGRAM_BYTES - if mode == 0 { 2 } else { 6 } - if first { 1 } else { 0 };
            let end = data.len().min(position + capacity);
            let is_final = end == data.len();
            let fragment_flags = if !fragmented {
                0
            } else if first {
                4
            } else if is_final {
                12
            } else {
                8
            };
            if mode != 0 {
                self.sequence = self.sequence.wrapping_add(1);
            }
            if mode == 3 {
                self.reliable = self.reliable.wrapping_add(1);
            }
            let bytes = write_kex_packet(&KexPacket {
                flags: mode | fragment_flags,
                sequence: self.sequence,
                reliable: self.reliable,
                kind: if first { Some(message_kind) } else { None },
                payload: data[position..end].to_vec(),
            })?;
            if mode == 3 {
                if self.pending.is_empty() {
                    self.retry_at = now;
                    self.retries = 0;
                }
                self.pending_bytes += bytes.len();
                self.pending.push_back(Pending {
                    reliable: self.reliable,
                    bytes: bytes.clone(),
                });
            }
            accepted = (self.emit)(&bytes) && accepted;
            position = end;
            first = false;
            if position >= data.len() {
                break;
            }
        }
        Ok(accepted)
    }

    /// `receive(bytes, now)`: one datagram in, at most one message out.
    pub fn receive(&mut self, bytes: &[u8], now: u64) -> Result<Option<KexMessage>, String> {
        let packet = read_kex_packet(bytes)?;
        let reliable = packet.flags & 1 != 0;
        let sequential = packet.flags & 2 != 0;
        if packet.kind == Some(130) && packet.flags == 0 {
            if packet.payload.len() != 3 {
                return Err("Invalid KEX acknowledgment".to_string());
            }
            let acknowledgment = u16::from_be_bytes([packet.payload[1], packet.payload[2]]);
            // Native sender uses an unsigned ordinary comparison, including at wrap.
            while self
                .pending
                .front()
                .is_some_and(|head| head.reliable <= acknowledgment)
            {
                let head = self.pending.pop_front().expect("peeked head");
                self.pending_bytes = self.pending_bytes.saturating_sub(head.bytes.len());
                self.retry_at = now;
                self.retries = 0;
            }
            self.received_at = now;
            return Ok(None);
        }
        if reliable {
            self.acknowledgment |= 4;
            if packet.reliable != self.incoming_reliable.wrapping_add(1) {
                self.acknowledgment |= 2;
                return Ok(None);
            }
            self.incoming_reliable = packet.reliable;
            self.acknowledgment &= !2;
        } else if sequential {
            if packet.sequence == self.incoming_sequence {
                return Ok(None);
            }
            let mut comparison = self.incoming_sequence as u32;
            if ((packet.sequence as u32 ^ comparison) & 32768) != 0
                && (packet.sequence & 32768) != 0
            {
                comparison = (comparison << 16) & 0xffff_ffff;
            } else if packet.sequence as u32 >= comparison {
                comparison = packet.sequence as u32 + 16384;
            }
            if comparison.wrapping_sub(packet.sequence as u32) < 16384
                || packet.reliable != self.incoming_reliable
            {
                return Ok(None);
            }
        }
        if sequential {
            self.incoming_sequence = packet.sequence;
        }
        self.received_at = now;
        let fragment = packet.flags & 12;
        if fragment == 0 {
            let kind = packet.kind.ok_or("Missing KEX kind".to_string())?;
            return Ok(Some(self.expand(kind, packet.payload)?));
        }
        if fragment == 4 {
            let kind = packet.kind.ok_or("Missing KEX fragment kind".to_string())?;
            self.fragments = Some(Fragments {
                kind,
                sequence: packet.sequence,
                bytes: packet.payload.clone(),
            });
            return Ok(None);
        }
        let Some(previous) = self.fragments.take() else {
            return Ok(None);
        };
        if packet.sequence != previous.sequence.wrapping_add(1) {
            return Ok(None);
        }
        let length = previous.bytes.len() + packet.payload.len();
        if length > KEX_MESSAGE_BYTES {
            return Err("KEX fragmented message exceeds limit".to_string());
        }
        let mut joined = Vec::with_capacity(length);
        joined.extend_from_slice(&previous.bytes);
        joined.extend_from_slice(&packet.payload);
        if fragment == 8 {
            self.fragments = Some(Fragments {
                kind: previous.kind,
                sequence: packet.sequence,
                bytes: joined,
            });
            return Ok(None);
        }
        Ok(Some(self.expand(previous.kind, joined)?))
    }

    fn expand(&self, kind: u8, bytes: Vec<u8>) -> Result<KexMessage, String> {
        if kind != 127 {
            return Ok(KexMessage {
                kind,
                payload: bytes,
            });
        }
        let original = *bytes
            .first()
            .ok_or("Invalid compressed KEX game kind".to_string())?;
        if original >= 127 {
            return Err("Invalid compressed KEX game kind".to_string());
        }
        Ok(KexMessage {
            kind: original,
            payload: inflate(&bytes[1..])?,
        })
    }

    /// `tick(now)`: acknowledgements, retransmits, and keepalives.
    pub fn tick(&mut self, now: u64) -> Result<(), String> {
        if self.acknowledgment != 0 {
            let mut payload = vec![0u8; 3];
            payload[0] = if self.acknowledgment & 2 != 0 { 1 } else { 0 };
            payload[1..3].copy_from_slice(&self.incoming_reliable.to_be_bytes());
            let bytes = write_kex_packet(&KexPacket {
                flags: 0,
                sequence: 0,
                reliable: 0,
                kind: Some(130),
                payload,
            })?;
            (self.emit)(&bytes);
            self.acknowledgment = 0;
        }
        if let Some(first) = self.pending.front() {
            if now.wrapping_sub(self.retry_at) >= 500 {
                self.retries = self.retries.wrapping_add(1);
                if self.retries >= 40 {
                    return Err("KEX LAN peer timed out".to_string());
                }
                self.retry_at = now;
                let bytes = first.bytes.clone();
                (self.emit)(&bytes);
            }
        }
        if now.wrapping_sub(self.received_at) >= 5000 && self.pending.is_empty() {
            self.send(129, &[], 3, now)?;
            self.received_at = now;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reliable_send_and_ack_roundtrip() {
        let mut captured: Vec<Vec<u8>> = Vec::new();
        {
            let mut capturing = KexChannel::new(|bytes: &[u8]| {
                captured.push(bytes.to_vec());
                true
            });
            assert_eq!(capturing.send(5, b"hello", 3, 1000).unwrap(), true);
        }
        let mut receiver = KexChannel::new(|_| true);
        let message = receiver.receive(&captured[0], 1001).unwrap().unwrap();
        assert_eq!(message.kind, 5);
        assert_eq!(message.payload, b"hello".to_vec());
        let mut acks: Vec<Vec<u8>> = Vec::new();
        {
            let mut acking = KexChannel::new(|bytes: &[u8]| {
                acks.push(bytes.to_vec());
                true
            });
            acking.receive(&captured[0], 1002).unwrap();
            acking.tick(1003).unwrap();
        }
        assert_eq!(acks.len(), 1);
        let ack = read_kex_packet(&acks[0]).unwrap();
        assert_eq!(ack.kind, Some(130));
    }

    #[test]
    fn unsequenced_rejects_fragmentation() {
        let mut channel = KexChannel::new(|_| true);
        // Use kind >=127 to bypass deflate so length check triggers fragmentation.
        let large: Vec<u8> = (0..KEX_DATAGRAM_BYTES).map(|i| (i * 37 % 251) as u8).collect();
        assert!(channel.send(130, &large, 0, 0).is_err());
    }

    #[test]
    fn compressed_payload_expand_roundtrip() {
        let compressible = vec![7u8; 300];
        let mut captured: Vec<Vec<u8>> = Vec::new();
        {
            let mut capturing = KexChannel::new(|bytes: &[u8]| {
                captured.push(bytes.to_vec());
                true
            });
            capturing.send(9, &compressible, 3, 1000).unwrap();
        }
        let mut receiver = KexChannel::new(|_| true);
        let message = receiver.receive(&captured[0], 1001).unwrap().unwrap();
        assert_eq!(message.kind, 9);
        assert_eq!(message.payload, compressible);
    }

    #[test]
    fn fragmented_message_reassembles() {
        // Incompressible payload with kind >=127 to force fragmentation.
        let large: Vec<u8> = (0..3000).map(|i| (i * 131 + 7) as u8).collect();
        let mut captured: Vec<Vec<u8>> = Vec::new();
        {
            let mut capturing = KexChannel::new(|bytes: &[u8]| {
                captured.push(bytes.to_vec());
                true
            });
            capturing.send(130, &large, 3, 1000).unwrap();
        }
        assert!(captured.len() > 1);
        let mut receiver = KexChannel::new(|_| true);
        let mut result = None;
        for (index, datagram) in captured.iter().enumerate() {
            let decoded = receiver.receive(datagram, 1001 + index as u64).unwrap();
            if decoded.is_some() {
                result = decoded;
            }
        }
        let message = result.expect("reassembled message");
        assert_eq!(message.kind, 130);
        assert_eq!(message.payload, large);
    }
}
