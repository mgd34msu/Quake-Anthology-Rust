// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 net channel (`net_chan.c`).
//! Port of `src/network/q2/channel.ts`, including the server
//! `compress` leg (`tryWrapZPacket` via `crate::zpacket`) and
//! `send` transport dispatch.
//!
//! Divergences: TS `send` is generic over `DatagramTransport<TAddress>`;
//! here `send` takes an `emit` closure adapting that seam
//! (`&NetworkAddress`, bytes, acceptance) since the crate's
//! `UdpTransport` sends over `SocketAddr`. `UdpTransport` callers
//! bridge with `transport::network_to_socket`.

use crate::coord::{MessageReader, SizeBuf};
use crate::endpoint::NetworkAddress;
use crate::zpacket::try_wrap_z_packet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q2ChannelProtocolKind {
    Classic,
    R1q2,
    Q2pro,
    Rerelease,
    Kex,
    KexDemo,
    PrivateClassic,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Q2ChannelProtocol {
    pub kind: Q2ChannelProtocolKind,
    pub version: u16,
}

impl Q2ChannelProtocol {
    pub fn classic() -> Self {
        Q2ChannelProtocol {
            kind: Q2ChannelProtocolKind::Classic,
            version: 34,
        }
    }

    pub fn q2pro() -> Self {
        Q2ChannelProtocol {
            kind: Q2ChannelProtocolKind::Q2pro,
            version: 36,
        }
    }

    pub fn kex() -> Self {
        Q2ChannelProtocol {
            kind: Q2ChannelProtocolKind::Kex,
            version: 2023,
        }
    }

    fn is_kex(self) -> bool {
        self.kind == Q2ChannelProtocolKind::Kex
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ChannelSide {
    Client,
    Server,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ChannelKind {
    Old,
    New,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SequenceRecording {
    Id,
    Q2pro,
}

#[derive(Clone, Debug)]
pub struct Q2ChannelOptions {
    pub side: ChannelSide,
    pub protocol: Q2ChannelProtocol,
    pub channel: ChannelKind,
    pub qport: u16,
    pub payload_bytes: Option<usize>,
    pub message_bytes: Option<usize>,
    pub max_datagram_bytes: Option<usize>,
    /// Server-side zpacket compression (`compress` in `channel.ts`).
    pub compress: bool,
    pub sequence_recording: Option<SequenceRecording>,
}

impl Q2ChannelOptions {
    pub fn new(
        side: ChannelSide,
        protocol: Q2ChannelProtocol,
        channel: ChannelKind,
        qport: u16,
    ) -> Self {
        Q2ChannelOptions {
            side,
            protocol,
            channel,
            qport,
            payload_bytes: None,
            message_bytes: None,
            max_datagram_bytes: None,
            compress: false,
            sequence_recording: None,
        }
    }
}

#[derive(Clone, Debug)]
pub enum ChannelRejection {
    Short,
    Sequence,
    FragmentOrder,
    FragmentSize,
    Qport,
}

#[derive(Clone, Debug)]
pub enum Q2ChannelReceive {
    Message {
        sequence: u32,
        acknowledged: u32,
        dropped: u32,
        bytes: Vec<u8>,
    },
    Fragment {
        sequence: u32,
        received_bytes: usize,
    },
    Rejected {
        reason: ChannelRejection,
    },
}

fn write_data(buffer: &mut SizeBuf, data: &[u8]) {
    for &byte in data {
        buffer.write_byte(byte);
    }
}

struct Sending {
    bytes: Vec<u8>,
    reliable: bool,
    offset: usize,
}

/// Q2 `Q2Channel`.
pub struct Q2Channel {
    options: Q2ChannelOptions,
    incoming: u32,
    outgoing: u32,
    incoming_ack: u32,
    incoming_reliable: u32,
    incoming_reliable_ack: u32,
    ack_pending: bool,
    reliable_bit: u32,
    last_reliable: u32,
    queued: Vec<u8>,
    reliable: Vec<u8>,
    sending: Option<Sending>,
    receiving: Vec<u8>,
    receive_sequence: u32,
    receive_length: usize,
    payload_bytes: usize,
    capacity: usize,
    last_sent_milliseconds: u32,
    last_received_milliseconds: u32,
}

impl Q2Channel {
    pub fn new(options: Q2ChannelOptions) -> std::result::Result<Self, String> {
        if options.protocol.is_kex() {
            return Ok(Q2Channel {
                options,
                incoming: 0,
                outgoing: 1,
                incoming_ack: 0,
                incoming_reliable: 0,
                incoming_reliable_ack: 0,
                ack_pending: false,
                reliable_bit: 0,
                last_reliable: 0,
                queued: Vec::new(),
                reliable: Vec::new(),
                sending: None,
                receiving: vec![0; 65527],
                receive_sequence: 0,
                receive_length: 0,
                payload_bytes: 65527,
                capacity: 65527,
                last_sent_milliseconds: 0,
                last_received_milliseconds: 0,
            });
        }
        let datagram_bytes = options.max_datagram_bytes.unwrap_or(65507);
        if !(524..=65507).contains(&datagram_bytes) {
            return Err("Invalid Q2 transport datagram limit".to_string());
        }
        let recording = options
            .sequence_recording
            .unwrap_or(if options.protocol.version == 34 {
                SequenceRecording::Id
            } else {
                SequenceRecording::Q2pro
            });
        let payload_bytes = datagram_bytes.min(options.payload_bytes.unwrap_or(1390) + 12) - 12;
        let capacity = match options.message_bytes {
            Some(message) => message,
            None => {
                if options.channel == ChannelKind::New {
                    32768
                } else if recording == SequenceRecording::Id {
                    1384
                } else {
                    payload_bytes
                }
            }
        };
        let capacity = if options.channel == ChannelKind::New {
            capacity
        } else {
            capacity.min(datagram_bytes - 10)
        };
        if !(512..=4086).contains(&payload_bytes) || !(1..=32768).contains(&capacity) {
            return Err("Invalid Q2 channel limits".to_string());
        }
        Ok(Q2Channel {
            options,
            incoming: 0,
            outgoing: 1,
            incoming_ack: 0,
            incoming_reliable: 0,
            incoming_reliable_ack: 0,
            ack_pending: false,
            reliable_bit: 0,
            last_reliable: 0,
            queued: Vec::new(),
            reliable: Vec::new(),
            sending: None,
            receiving: vec![0; 32768],
            receive_sequence: 0,
            receive_length: 0,
            payload_bytes,
            capacity,
            last_sent_milliseconds: 0,
            last_received_milliseconds: 0,
        })
    }

    pub fn incoming_sequence(&self) -> u32 {
        self.incoming
    }

    pub fn incoming_acknowledged(&self) -> u32 {
        self.incoming_ack
    }

    pub fn outgoing_sequence(&self) -> u32 {
        self.outgoing
    }

    pub fn fragment_pending(&self) -> bool {
        self.sending.is_some()
    }

    pub fn reliable_pending(&self) -> bool {
        !self.queued.is_empty() || !self.reliable.is_empty()
    }

    pub fn acknowledgement_pending(&self) -> bool {
        self.ack_pending
    }

    pub fn should_update(&self, now_milliseconds: u32) -> bool {
        !self.queued.is_empty()
            || self.ack_pending
            || self.sending.is_some()
            || now_milliseconds - self.last_sent_milliseconds > 1000
    }

    pub fn can_reliable(&self) -> bool {
        self.reliable.is_empty()
    }

    pub fn queue_reliable(&mut self, bytes: &[u8]) -> std::result::Result<(), String> {
        if self.queued.len() + bytes.len() > self.capacity {
            return Err("Q2 reliable message overflow".to_string());
        }
        self.queued.extend_from_slice(bytes);
        Ok(())
    }

    fn recording(&self) -> SequenceRecording {
        self.options
            .sequence_recording
            .unwrap_or(if self.options.protocol.version == 34 {
                SequenceRecording::Id
            } else {
                SequenceRecording::Q2pro
            })
    }

    fn qport_bytes(&self) -> usize {
        if self.options.channel == ChannelKind::Old && self.options.protocol.version < 35 {
            2
        } else if self.options.qport == 0 {
            0
        } else {
            1
        }
    }

    fn header(&self, reliable: bool, fragmented: bool) -> SizeBuf {
        let classic_id =
            self.options.channel == ChannelKind::Old && self.recording() == SequenceRecording::Id;
        let maxsize = if classic_id { 1400 } else { 4096 }
            .min(self.options.max_datagram_bytes.unwrap_or(4096));
        let mask = if self.options.channel == ChannelKind::Old {
            0x7fff_ffff
        } else {
            0x3fff_ffff
        };
        let mut message = SizeBuf::new(maxsize);
        message.write_long(
            ((self.outgoing & mask)
                | if reliable { 0x8000_0000 } else { 0 }
                | if fragmented { 0x4000_0000 } else { 0 }) as i32,
        );
        message.write_long(
            ((self.incoming & mask)
                | if self.incoming_reliable != 0 {
                    0x8000_0000
                } else {
                    0
                }) as i32,
        );
        if self.options.side == ChannelSide::Client {
            match self.qport_bytes() {
                2 => message.write_short(self.options.qport as i16),
                1 => message.write_byte(self.options.qport as u8),
                _ => {}
            }
        }
        message
    }

    pub fn next_fragment(&mut self, now_milliseconds: u32) -> Option<Vec<u8>> {
        let (reliable, start, total) = {
            let pending = self.sending.as_ref()?;
            (pending.reliable, pending.offset, pending.bytes.len())
        };
        let mut packet = self.header(reliable, true);
        let maxsize = packet.data.len();
        let cursize = packet.offset;
        let writable = self.payload_bytes.min(maxsize - cursize - 2);
        let end = (start + writable).min(total);
        let more = end < total;
        packet.write_short((start | if more { 0x8000 } else { 0 }) as i16);
        let chunk = self.sending.as_ref()?.bytes[start..end].to_vec();
        write_data(&mut packet, &chunk);
        {
            let pending = self.sending.as_mut()?;
            pending.offset = end;
        }
        if !more {
            self.sending = None;
            self.outgoing += 1;
            self.last_sent_milliseconds = now_milliseconds;
        }
        Some(packet.bytes().to_vec())
    }

    pub fn transmit(
        &mut self,
        unreliable: &[u8],
        now_milliseconds: u32,
    ) -> std::result::Result<Vec<u8>, String> {
        if self.options.protocol.is_kex() {
            return self.kex_packet(unreliable, false, now_milliseconds);
        }
        if let Some(fragment) = self.next_fragment(now_milliseconds) {
            return Ok(fragment);
        }
        let mut send_reliable = self.incoming_ack > self.last_reliable
            && self.incoming_reliable_ack != self.reliable_bit;
        if self.reliable.is_empty() && !self.queued.is_empty() {
            let compressed = if self.options.side == ChannelSide::Server && self.options.compress
            {
                try_wrap_z_packet(&self.queued, self.capacity)
            } else {
                None
            };
            if let Some(mut wrapped) = compressed {
                if matches!(
                    self.options.protocol.kind,
                    Q2ChannelProtocolKind::Rerelease | Q2ChannelProtocolKind::PrivateClassic
                ) {
                    wrapped[0] = 34;
                }
                self.reliable = wrapped;
            } else {
                self.reliable = self.queued.clone();
            }
            self.queued.clear();
            self.reliable_bit ^= 1;
            send_reliable = true;
        }
        let reliable = if send_reliable {
            self.reliable.clone()
        } else {
            Vec::new()
        };
        if self.options.channel == ChannelKind::New
            && reliable.len() + unreliable.len() > self.payload_bytes
        {
            let include = reliable.len() + unreliable.len() <= self.receiving.len();
            let mut bytes = reliable.clone();
            if include {
                bytes.extend_from_slice(unreliable);
            }
            self.sending = Some(Sending {
                bytes,
                reliable: send_reliable,
                offset: 0,
            });
            if send_reliable {
                self.last_reliable = self.outgoing;
            }
            let fragment = self
                .next_fragment(now_milliseconds)
                .ok_or_else(|| "Q2 fragment disappeared".to_string())?;
            return Ok(fragment);
        }
        let mut packet = self.header(send_reliable, false);
        write_data(&mut packet, &reliable);
        if packet.data.len() - packet.offset >= unreliable.len() {
            write_data(&mut packet, unreliable);
        }
        if send_reliable {
            self.last_reliable = self.outgoing
                + if self.recording() == SequenceRecording::Id {
                    1
                } else {
                    0
                };
        }
        self.outgoing += 1;
        self.ack_pending = false;
        self.last_sent_milliseconds = now_milliseconds;
        Ok(packet.bytes().to_vec())
    }

    pub fn receive(&mut self, bytes: &[u8], now_milliseconds: u32) -> Q2ChannelReceive {
        if self.options.protocol.is_kex() {
            if bytes.len() < 8 {
                return Q2ChannelReceive::Rejected {
                    reason: ChannelRejection::Short,
                };
            }
            let sequence_word = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
            let acknowledgment_word = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
            if sequence_word == 0x8000_0000 && acknowledgment_word == 0x8000_0000 {
                self.last_received_milliseconds = now_milliseconds;
                return Q2ChannelReceive::Message {
                    sequence: self.incoming,
                    acknowledged: self.incoming_ack,
                    dropped: 0,
                    bytes: bytes[8..].to_vec(),
                };
            }
            let sequence = sequence_word & 0x7fff_ffff;
            let acknowledged = acknowledgment_word & 0x7fff_ffff;
            if sequence <= self.incoming {
                return Q2ChannelReceive::Rejected {
                    reason: ChannelRejection::Sequence,
                };
            }
            let dropped = sequence - self.incoming - 1;
            self.incoming = sequence;
            self.incoming_ack = acknowledged;
            self.last_received_milliseconds = now_milliseconds;
            return Q2ChannelReceive::Message {
                sequence,
                acknowledged,
                dropped,
                bytes: bytes[8..].to_vec(),
            };
        }
        let mut reader = MessageReader::new(bytes);
        let sequence_word = reader.long() as u32;
        let ack_word = reader.long() as u32;
        if self.options.side == ChannelSide::Server {
            let width = self.qport_bytes();
            let qport: u32 = match width {
                2 => reader.short() as u16 as u32,
                1 => reader.byte() as u32,
                _ => 0,
            };
            if reader.offset > bytes.len() {
                return Q2ChannelReceive::Rejected {
                    reason: ChannelRejection::Short,
                };
            }
            let expected = if width == 2 {
                self.options.qport as u32
            } else {
                (self.options.qport & 0xff) as u32
            };
            if qport != expected {
                return Q2ChannelReceive::Rejected {
                    reason: ChannelRejection::Qport,
                };
            }
        }
        let mask = if self.options.channel == ChannelKind::Old {
            0x7fff_ffff
        } else {
            0x3fff_ffff
        };
        let sequence = sequence_word & mask;
        let acknowledged = ack_word & mask;
        let reliable = sequence_word >> 31;
        let reliable_ack = ack_word >> 31;
        let fragmented =
            self.options.channel == ChannelKind::New && sequence_word & 0x4000_0000 != 0;
        let fragment_word = if fragmented { reader.short() as u16 } else { 0 };
        if reader.offset > bytes.len() {
            return Q2ChannelReceive::Rejected {
                reason: ChannelRejection::Short,
            };
        }
        if sequence <= self.incoming {
            return Q2ChannelReceive::Rejected {
                reason: ChannelRejection::Sequence,
            };
        }
        self.incoming_reliable_ack = reliable_ack;
        if reliable_ack == self.reliable_bit {
            self.reliable.clear();
        }
        let mut payload = bytes[reader.offset..].to_vec();
        if fragmented {
            if sequence != self.receive_sequence {
                self.receive_sequence = sequence;
                self.receive_length = 0;
            }
            let offset = (fragment_word & 0x7fff) as usize;
            if offset != self.receive_length {
                return Q2ChannelReceive::Rejected {
                    reason: ChannelRejection::FragmentOrder,
                };
            }
            if self.receive_length + payload.len() > self.receiving.len() {
                return Q2ChannelReceive::Rejected {
                    reason: ChannelRejection::FragmentSize,
                };
            }
            self.receiving[self.receive_length..self.receive_length + payload.len()]
                .copy_from_slice(&payload);
            self.receive_length += payload.len();
            if fragment_word & 0x8000 != 0 {
                return Q2ChannelReceive::Fragment {
                    sequence,
                    received_bytes: self.receive_length,
                };
            }
            payload = self.receiving[..self.receive_length].to_vec();
            self.receive_length = 0;
        }
        let dropped = sequence - self.incoming - 1;
        self.incoming = sequence;
        self.incoming_ack = acknowledged;
        if reliable != 0 {
            self.ack_pending = true;
            self.incoming_reliable ^= 1;
        }
        self.last_received_milliseconds = now_milliseconds;
        Q2ChannelReceive::Message {
            sequence,
            acknowledged,
            dropped,
            bytes: payload,
        }
    }

    fn kex_packet(
        &mut self,
        payload: &[u8],
        reliable: bool,
        now: u32,
    ) -> std::result::Result<Vec<u8>, String> {
        if payload.len() > self.capacity {
            return Err("KEX game message overflow".to_string());
        }
        let mut bytes = Vec::with_capacity(payload.len() + 8);
        let sequence = if reliable {
            0x8000_0000
        } else {
            let sequence = self.outgoing & 0x7fff_ffff;
            self.outgoing += 1;
            sequence
        };
        bytes.extend_from_slice(&sequence.to_le_bytes());
        let acknowledgment = if reliable {
            0x8000_0000
        } else {
            self.incoming & 0x7fff_ffff
        };
        bytes.extend_from_slice(&acknowledgment.to_le_bytes());
        bytes.extend_from_slice(payload);
        self.last_sent_milliseconds = now;
        Ok(bytes)
    }

    /// `send` (`channel.ts` `Q2Channel.send`): dispatches `transmit`
    /// output through the caller's datagram transport. `emit` adapts
    /// the TS `DatagramTransport<TAddress>::send` seam (`to`, payload
    /// bytes, acceptance); `UdpTransport` callers bridge via
    /// `transport::network_to_socket`.
    pub fn send(
        &mut self,
        to: &NetworkAddress,
        unreliable: &[u8],
        now_milliseconds: u32,
        emit: &mut impl FnMut(&NetworkAddress, &[u8]) -> bool,
    ) -> std::result::Result<bool, String> {
        if self.options.protocol.is_kex() {
            let mut sent = true;
            if !self.queued.is_empty() {
                let queued = self.queued.clone();
                let packet = self.kex_packet(&queued, true, now_milliseconds)?;
                sent = emit(to, &packet);
                if sent {
                    self.queued.clear();
                }
            }
            if !unreliable.is_empty() {
                let packet = self.kex_packet(unreliable, false, now_milliseconds)?;
                sent = emit(to, &packet) && sent;
            }
            return Ok(sent);
        }
        let packet = self.transmit(unreliable, now_milliseconds)?;
        Ok(emit(to, &packet))
    }
}

fn hex_bytes(data: &[u8]) -> String {
    data.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classic_transmit_golden() {
        let mut client = Q2Channel::new(Q2ChannelOptions::new(
            ChannelSide::Client,
            Q2ChannelProtocol::classic(),
            ChannelKind::Old,
            27960,
        ))
        .unwrap();
        let packet = client.transmit(b"hello", 100).unwrap();
        assert_eq!(hex_bytes(&packet), "0100000000000000386d68656c6c6f");
        assert_eq!(client.outgoing_sequence(), 2);

        let mut server = Q2Channel::new(Q2ChannelOptions::new(
            ChannelSide::Server,
            Q2ChannelProtocol::classic(),
            ChannelKind::Old,
            27960,
        ))
        .unwrap();
        match server.receive(&packet, 100) {
            Q2ChannelReceive::Message {
                sequence,
                acknowledged,
                dropped,
                ref bytes,
            } => {
                assert_eq!(sequence, 1);
                assert_eq!(acknowledged, 0);
                assert_eq!(dropped, 0);
                assert_eq!(bytes, b"hello");
            }
            other => panic!("expected message, got {other:?}"),
        }
        assert_eq!(server.incoming_sequence(), 1);
        // Replay rejected.
        assert!(matches!(
            server.receive(&packet, 500),
            Q2ChannelReceive::Rejected {
                reason: ChannelRejection::Sequence,
            }
        ));
    }

    #[test]
    fn new_channel_fragments() {
        let payload: Vec<u8> = (0..3000).map(|i| ((i * 5 + 1) % 256) as u8).collect();
        let mut client = Q2Channel::new(Q2ChannelOptions::new(
            ChannelSide::Client,
            Q2ChannelProtocol::q2pro(),
            ChannelKind::New,
            27960,
        ))
        .unwrap();
        let f0 = client.transmit(&payload, 200).unwrap();
        let f1 = client.next_fragment(200).unwrap();
        let f2 = client.next_fragment(200).unwrap();
        assert_eq!([f0.len(), f1.len(), f2.len()], [1401, 1401, 231]);
        assert!(!client.fragment_pending());
        assert_eq!(hex_bytes(&f0[..16]), "010000400000000038008001060b1015");
        assert_eq!(hex_bytes(&f1[..16]), "0100004000000000386e85272c31363b");
        assert_eq!(hex_bytes(&f2[..16]), "010000400000000038dc0a4d52575c61");

        let mut server = Q2Channel::new(Q2ChannelOptions::new(
            ChannelSide::Server,
            Q2ChannelProtocol::q2pro(),
            ChannelKind::New,
            27960,
        ))
        .unwrap();
        assert!(matches!(
            server.receive(&f0, 200),
            Q2ChannelReceive::Fragment {
                received_bytes: 1390,
                ..
            }
        ));
        assert!(matches!(
            server.receive(&f1, 200),
            Q2ChannelReceive::Fragment {
                received_bytes: 2780,
                ..
            }
        ));
        match server.receive(&f2, 200) {
            Q2ChannelReceive::Message {
                sequence,
                ref bytes,
                ..
            } => {
                assert_eq!(sequence, 1);
                assert_eq!(bytes, &payload);
            }
            other => panic!("expected reassembled message, got {other:?}"),
        }
    }

    #[test]
    fn reliable_queue_and_ack() {
        let mut client = Q2Channel::new(Q2ChannelOptions::new(
            ChannelSide::Client,
            Q2ChannelProtocol::classic(),
            ChannelKind::Old,
            27960,
        ))
        .unwrap();
        let mut server = Q2Channel::new(Q2ChannelOptions::new(
            ChannelSide::Server,
            Q2ChannelProtocol::classic(),
            ChannelKind::Old,
            27960,
        ))
        .unwrap();
        client.queue_reliable(b"reliable-data").unwrap();
        let packet = client.transmit(b"x", 300).unwrap();
        assert_eq!(
            hex_bytes(&packet),
            "0100008000000000386d72656c6961626c652d6461746178"
        );
        match server.receive(&packet, 300) {
            Q2ChannelReceive::Message { ref bytes, .. } => {
                assert_eq!(bytes, b"reliable-datax");
            }
            other => panic!("expected message, got {other:?}"),
        }
        assert!(server.acknowledgement_pending());
    }

    #[test]
    fn server_compresses_reliable_with_zpacket() {
        let data = vec![7u8; 100];
        let mut server = Q2Channel::new({
            let mut options = Q2ChannelOptions::new(
                ChannelSide::Server,
                Q2ChannelProtocol::classic(),
                ChannelKind::Old,
                27960,
            );
            options.compress = true;
            options
        })
        .unwrap();
        server.queue_reliable(&data).unwrap();
        let packet = server.transmit(b"x", 500).unwrap();
        assert_eq!(packet[8], 21);
        let decoded = crate::zpacket::read_z_packet_payload(&packet[9..]).unwrap();
        assert_eq!(decoded, data);
    }

    #[test]
    fn compress_gates_on_side_flag_and_rewrites_rerelease() {
        let data = vec![7u8; 100];
        // Client side never compresses.
        let mut client = Q2Channel::new({
            let mut options = Q2ChannelOptions::new(
                ChannelSide::Client,
                Q2ChannelProtocol::classic(),
                ChannelKind::Old,
                27960,
            );
            options.compress = true;
            options
        })
        .unwrap();
        client.queue_reliable(&data).unwrap();
        let packet = client.transmit(b"", 500).unwrap();
        assert_eq!(packet[10], 7);
        // Server without the flag sends raw.
        let mut server_raw = Q2Channel::new(Q2ChannelOptions::new(
            ChannelSide::Server,
            Q2ChannelProtocol::classic(),
            ChannelKind::Old,
            27960,
        ))
        .unwrap();
        server_raw.queue_reliable(&data).unwrap();
        let packet = server_raw.transmit(b"", 500).unwrap();
        assert_eq!(packet[8], 7);
        // Rerelease rewrites the wrapped opcode to 34.
        let mut rerelease = Q2Channel::new({
            let mut options = Q2ChannelOptions::new(
                ChannelSide::Server,
                Q2ChannelProtocol {
                    kind: Q2ChannelProtocolKind::Rerelease,
                    version: 1038,
                },
                ChannelKind::Old,
                27960,
            );
            options.compress = true;
            options
        })
        .unwrap();
        rerelease.queue_reliable(&data).unwrap();
        let packet = rerelease.transmit(b"", 500).unwrap();
        assert_eq!(packet[8], 34);
    }

    #[test]
    fn send_dispatches_through_emit() {
        let to = NetworkAddress::Ipv4 {
            host: [127, 0, 0, 1],
            port: 27910,
        };
        let mut server = Q2Channel::new(Q2ChannelOptions::new(
            ChannelSide::Server,
            Q2ChannelProtocol::classic(),
            ChannelKind::Old,
            27910,
        ))
        .unwrap();
        let mut captured: Vec<Vec<u8>> = Vec::new();
        let mut emit = |_to: &NetworkAddress, bytes: &[u8]| {
            captured.push(bytes.to_vec());
            true
        };
        let sent = server.send(&to, b"hello", 600, &mut emit).unwrap();
        assert!(sent);
        assert_eq!(captured.len(), 1);
        assert_eq!(hex_bytes(&captured[0]), "010000000000000068656c6c6f");
    }

    #[test]
    fn kex_send_flushes_queued_then_unreliable() {
        let to = NetworkAddress::Ipv4 {
            host: [127, 0, 0, 1],
            port: 27910,
        };
        let mut client = Q2Channel::new(Q2ChannelOptions::new(
            ChannelSide::Client,
            Q2ChannelProtocol::kex(),
            ChannelKind::New,
            0,
        ))
        .unwrap();
        client.queue_reliable(b"rel").unwrap();
        let mut captured: Vec<Vec<u8>> = Vec::new();
        let mut emit = |_to: &NetworkAddress, bytes: &[u8]| {
            captured.push(bytes.to_vec());
            true
        };
        let sent = client.send(&to, b"u", 700, &mut emit).unwrap();
        assert!(sent);
        assert_eq!(captured.len(), 2);
        // Reliable first (0x80000000 sequence), then unreliable (sequence 1).
        assert_eq!(hex_bytes(&captured[0]), "000000800000008072656c");
        assert_eq!(hex_bytes(&captured[1]), "010000000000000075");
        // Failed emit keeps the queued bytes.
        client.queue_reliable(b"rel").unwrap();
        let mut reject = |_to: &NetworkAddress, _bytes: &[u8]| false;
        let sent = client.send(&to, b"", 800, &mut reject).unwrap();
        assert!(!sent);
        assert!(client.reliable_pending());
    }

    #[test]
    fn kex_overflow_errors() {
        let mut client = Q2Channel::new(Q2ChannelOptions::new(
            ChannelSide::Client,
            Q2ChannelProtocol::kex(),
            ChannelKind::New,
            0,
        ))
        .unwrap();
        let huge = vec![0u8; 65528];
        assert!(client.transmit(&huge, 900).is_err());
        let to = NetworkAddress::Ipv4 {
            host: [127, 0, 0, 1],
            port: 27910,
        };
        let mut emit = |_to: &NetworkAddress, _bytes: &[u8]| true;
        assert!(client.send(&to, &huge, 900, &mut emit).is_err());
    }

    #[test]
    fn kex_packets() {
        let mut client = Q2Channel::new(Q2ChannelOptions::new(
            ChannelSide::Client,
            Q2ChannelProtocol::kex(),
            ChannelKind::New,
            0,
        ))
        .unwrap();
        let packet = client.transmit(b"kex-hi", 400).unwrap();
        assert_eq!(hex_bytes(&packet), "01000000000000006b65782d6869");
        assert_eq!(client.outgoing_sequence(), 2);

        let mut server = Q2Channel::new(Q2ChannelOptions::new(
            ChannelSide::Server,
            Q2ChannelProtocol::kex(),
            ChannelKind::New,
            0,
        ))
        .unwrap();
        match server.receive(&packet, 400) {
            Q2ChannelReceive::Message {
                sequence,
                acknowledged,
                ref bytes,
                ..
            } => {
                assert_eq!(sequence, 1);
                assert_eq!(acknowledged, 0);
                assert_eq!(bytes, b"kex-hi");
            }
            other => panic!("expected message, got {other:?}"),
        }
    }
}
