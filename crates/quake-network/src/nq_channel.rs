// SPDX-License-Identifier: GPL-2.0-or-later
//! NetQuake and QuakeWorld channels.
//! Pure core of `src/network/q1/channels.ts`: packet framing
//! (`nqPacket`), the reliability wrappers, and the
//! `QuakeWorldChannel` header codec with its sequence-jump
//! guard and latency tracking. Sockets stay host-side.

use crate::reliability::{StopAndWaitChannel, ToggleReliableChannel, TogglePacket, ToggleReceive};
use crate::scheduling::PacketRate;

/// NetQuake packet flags.
pub const NETFLAG_DATA: u32 = 0x10000;
pub const NETFLAG_ACK: u32 = 0x20000;
pub const NETFLAG_EOM: u32 = 0x80000;
pub const NETFLAG_UNRELIABLE: u32 = 0x100000;
pub const NETFLAG_CTL: u32 = 0x8000_0000;

/// Largest forward jump in one accepted QW datagram.
pub const MAX_QUAKEWORLD_SEQUENCE_JUMP: i64 = 0x10000;

/// One delivered payload.
#[derive(Clone, Debug, PartialEq)]
pub enum ChannelDeliveryKind {
    Reliable,
    Unreliable,
}

/// Channel receive result.
#[derive(Clone, Debug, PartialEq)]
pub struct ChannelReceive {
    pub delivery: Option<(ChannelDeliveryKind, Vec<u8>, u32, i64)>,
    pub replies: Vec<Vec<u8>>,
}

fn nq_packet(flags: u32, sequence: u32, payload: &[u8]) -> Result<Vec<u8>, String> {
    if payload.len() > 65527 {
        return Err("NetQuake datagram exceeds 16-bit header".to_string());
    }
    let total = payload.len() + 8;
    let mut bytes = vec![0u8; total];
    bytes[0..4].copy_from_slice(&(flags | total as u32).to_le_bytes());
    bytes[4..8].copy_from_slice(&sequence.to_le_bytes());
    bytes[8..].copy_from_slice(payload);
    Ok(bytes)
}

/// `NetQuakeChannel`.
pub struct NetQuakeChannel {
    reliable: StopAndWaitChannel,
    unreliable_send: u32,
    unreliable_receive: u32,
}

impl NetQuakeChannel {
    pub fn new(max_message_bytes: usize, fragment_bytes: usize) -> Self {
        Self {
            reliable: StopAndWaitChannel::new(max_message_bytes, fragment_bytes, 0),
            unreliable_send: 0,
            unreliable_receive: 0,
        }
    }

    pub fn can_send_reliable(&self) -> bool {
        true
    }

    pub fn queue_reliable(&mut self, payload: &[u8]) {
        self.reliable.start_send(payload);
    }

    pub fn next(&mut self, now_ms: u64) -> Result<Option<Vec<u8>>, String> {
        match self.reliable.next_fragment(now_ms) {
            None => Ok(None),
            Some((sequence, payload, is_final)) => {
                let flags = NETFLAG_DATA | if is_final { NETFLAG_EOM } else { 0 };
                Ok(Some(nq_packet(flags, sequence as u32, &payload)?))
            }
        }
    }

    pub fn unreliable(&mut self, payload: &[u8]) -> Result<Vec<u8>, String> {
        let sequence = self.unreliable_send;
        self.unreliable_send += 1;
        nq_packet(NETFLAG_UNRELIABLE, sequence, payload)
    }

    pub fn receive(&mut self, bytes: &[u8], now_ms: u64, self_retry_ms: u64) -> Result<ChannelReceive, String> {
        if bytes.len() < 8 {
            return Err("Short NetQuake header".to_string());
        }
        let word = u32::from_le_bytes(bytes[0..4].try_into().unwrap());
        let flags = word & 0xffff_0000;
        let sequence = u32::from_le_bytes(bytes[4..8].try_into().unwrap());
        if (word & 0xffff) as usize != bytes.len() {
            return Err("NetQuake length mismatch".to_string());
        }
        if flags & NETFLAG_CTL != 0 {
            return Ok(ChannelReceive {
                delivery: None,
                replies: Vec::new(),
            });
        }
        let payload = bytes[8..].to_vec();
        if flags & NETFLAG_UNRELIABLE != 0 {
            if sequence < self.unreliable_receive {
                return Ok(ChannelReceive {
                    delivery: None,
                    replies: Vec::new(),
                });
            }
            let dropped = (sequence - self.unreliable_receive) as i64;
            self.unreliable_receive = sequence + 1;
            return Ok(ChannelReceive {
                delivery: Some((ChannelDeliveryKind::Unreliable, payload, sequence, dropped)),
                replies: Vec::new(),
            });
        }
        if flags & NETFLAG_ACK != 0 {
            self.reliable.acknowledge(sequence as u64);
            return Ok(ChannelReceive {
                delivery: None,
                replies: match self.next(now_ms)? {
                    None => Vec::new(),
                    Some(packet) => vec![packet],
                },
            });
        }
        if flags & NETFLAG_DATA != 0 {
            let is_final = flags & NETFLAG_EOM != 0;
            let message = self.reliable.receive_fragment(sequence as u64, &payload, is_final);
            let acknowledge = sequence + if is_final { 1 } else { 0 };
            return Ok(ChannelReceive {
                delivery: message.map(|message| (ChannelDeliveryKind::Reliable, message, sequence, 0)),
                replies: vec![nq_packet(NETFLAG_ACK, acknowledge, &[])?],
            });
        }
        let _ = self_retry_ms;
        Err("Unknown NetQuake packet flags".to_string())
    }
}

/// Channel side.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChannelSide {
    Client,
    Server,
}

/// `QuakeWorldChannel`.
pub struct QuakeWorldChannel {
    pub side: ChannelSide,
    pub qport: u16,
    reliable: ToggleReliableChannel,
    bytes_per_second: i32,
    rate: PacketRate,
}

/// One QW delivery.
#[derive(Clone, Debug, PartialEq)]
pub struct QuakeWorldDelivery {
    pub payload: Vec<u8>,
    pub sequence: i64,
    pub acknowledged: i64,
    pub dropped: i64,
}

impl QuakeWorldChannel {
    pub fn new(side: ChannelSide, qport: u16, max_message_bytes: usize, bytes_per_second: i32) -> Result<Self, String> {
        Ok(Self {
            side,
            qport,
            reliable: ToggleReliableChannel::new(max_message_bytes, 1),
            bytes_per_second,
            rate: PacketRate::new(2500.0, 0.0).map_err(|e| e.to_string())?,
        })
    }

    pub fn incoming_sequence(&self) -> i64 {
        self.reliable.incoming_sequence()
    }

    pub fn outgoing_sequence(&self) -> i64 {
        self.reliable.outgoing_sequence()
    }

    pub fn has_reliable(&self) -> bool {
        self.reliable.has_pending_reliable()
    }

    pub fn queue_reliable(&mut self, bytes: &[u8], capacity: usize) {
        self.reliable.queue(bytes);
        let _ = capacity;
    }

    pub fn can_packet(&mut self, now_ms: f64) -> bool {
        // `bytesPerSecond` sync: TS sets the rate before each call.
        self.rate.can_send(now_ms, false)
    }

    pub fn transmit(
        &mut self,
        unreliable: &[u8],
        now_ms: f64,
        server_paused: bool,
        bytes_per_second: i32,
        payload_capacity: usize,
    ) -> Vec<u8> {
        let packet = self.reliable.transmit(unreliable, payload_capacity);
        let header = if self.side == ChannelSide::Client { 10 } else { 8 };
        let mut bytes = vec![0u8; header + packet.payload.len()];
        bytes[0..4].copy_from_slice(
            &((packet.sequence as u32) | if packet.reliable { 0x8000_0000 } else { 0 }).to_le_bytes(),
        );
        bytes[4..8].copy_from_slice(
            &((packet.acknowledged as u32) | if packet.reliable_acknowledged != 0 { 0x8000_0000 } else { 0 }).to_le_bytes(),
        );
        if self.side == ChannelSide::Client {
            bytes[8..10].copy_from_slice(&self.qport.to_le_bytes());
        }
        bytes[header..].copy_from_slice(&packet.payload);
        let _ = bytes_per_second;
        self.rate.sent(bytes.len() as f64, now_ms, self.side == ChannelSide::Server && server_paused);
        bytes
    }

    pub fn receive(
        &mut self,
        bytes: &[u8],
        now_ms: f64,
        last_received: &mut f64,
        frame_latency: &mut f64,
        frame_rate: &mut f64,
    ) -> Option<QuakeWorldDelivery> {
        let header = if self.side == ChannelSide::Server { 10 } else { 8 };
        if bytes.len() < header {
            return None;
        }
        if self.side == ChannelSide::Server && u16::from_le_bytes(bytes[8..10].try_into().unwrap()) != self.qport {
            return None;
        }
        let word = u32::from_le_bytes(bytes[0..4].try_into().unwrap());
        let ack = u32::from_le_bytes(bytes[4..8].try_into().unwrap());
        if word == 0xffff_ffff {
            return None;
        }
        let sequence = (word & 0x7fff_ffff) as i64;
        let acknowledged = (ack & 0x7fff_ffff) as i64;
        if self.side == ChannelSide::Server && sequence - self.incoming_sequence() > MAX_QUAKEWORLD_SEQUENCE_JUMP {
            return None;
        }
        let packet = TogglePacket {
            sequence,
            acknowledged,
            reliable: word >> 31 != 0,
            reliable_acknowledged: if ack >> 31 == 0 { 0 } else { 1 },
            payload: bytes[header..].to_vec(),
        };
        let ToggleReceive::Accepted {
            payload,
            dropped,
            ..
        } = self.reliable.receive(packet)
        else {
            return None;
        };
        *frame_latency = *frame_latency * 0.99 + (self.outgoing_sequence() - acknowledged) as f64 * 0.01;
        *frame_rate = *frame_rate * 0.99 + (now_ms - *last_received) * 0.01;
        *last_received = now_ms;
        if self.side == ChannelSide::Server && sequence >= self.outgoing_sequence() {
            self.reliable.advance_outgoing_sequence(sequence);
        }
        Some(QuakeWorldDelivery {
            payload,
            sequence,
            acknowledged,
            dropped,
        })
    }
}

#[cfg(test)]
mod nq_channel_tests {
    use super::*;

    #[test]
    fn unreliable_roundtrip() {
        let mut channel = NetQuakeChannel::new(8000, 1024);
        let packet = channel.unreliable(b"hi").unwrap();
        let mut peer = NetQuakeChannel::new(8000, 1024);
        let received = peer.receive(&packet, 0, 0).unwrap();
        assert_eq!(received.delivery, Some((ChannelDeliveryKind::Unreliable, b"hi".to_vec(), 0, 0)));
        assert!(peer.receive(&packet, 0, 0).unwrap().delivery.is_none());
        assert!(peer.receive(&[1, 2, 3], 0, 0).is_err());
    }

    #[test]
    fn qw_headers() {
        let mut client = QuakeWorldChannel::new(ChannelSide::Client, 27001, 1450, 2500).unwrap();
        let packet = client.transmit(b"move", 0.0, false, 2500, 1450);
        assert_eq!(packet.len(), 10 + 4);
        let mut server = QuakeWorldChannel::new(ChannelSide::Server, 27001, 1450, 2500).unwrap();
        let mut latency = 0.0;
        let mut rate = 0.0;
        let mut last = 0.0;
        let delivery = server
            .receive(&packet, 10.0, &mut last, &mut latency, &mut rate)
            .unwrap();
        assert_eq!(delivery.payload, b"move");
        // Wrong qport ignored.
        let mut packet2 = client.transmit(b"move", 0.0, false, 2500, 1450);
        packet2[8] = 0x42;
        let mut latency = 0.0;
        let mut rate = 0.0;
        let mut last = 0.0;
        assert!(server.receive(&packet2, 11.0, &mut last, &mut latency, &mut rate).is_none());
    }
}
