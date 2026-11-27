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
use crate::zpacket::try_wrap_z_packet_for;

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
            || now_milliseconds.wrapping_sub(self.last_sent_milliseconds) > 1000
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
            // Per-protocol `zpacket_cmd` (q2proto `q2proto_maybe_zpacket_end`).
            let compressed = if self.options.side == ChannelSide::Server && self.options.compress {
                try_wrap_z_packet_for(self.options.protocol.kind, &self.queued, self.capacity)
            } else {
                None
            };
            if let Some(wrapped) = compressed {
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
            self.ack_pending = false;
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
        // Only apply reliable acknowledgement after packet/fragment validation
        // succeeds so malformed fragments cannot clear pending reliable data.
        self.incoming_reliable_ack = reliable_ack;
        if reliable_ack == self.reliable_bit {
            self.reliable.clear();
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::q2_server_messages::{Q2ServerEvent, Q2ServerMessageOptions, Q2ServerMessageReader};
    use crate::zpacket::{SVC_Q2REPRO_ZPACKET, SVC_R1Q2_ZPACKET};

    fn compressible_print_message() -> Vec<u8> {
        // svc_print (10), PRINT_HIGH (2), repetitive nul-terminated string.
        let mut msg = vec![10u8, 2];
        msg.extend(std::iter::repeat_n(b'z', 180));
        msg.push(0);
        msg
    }

    #[test]
    fn server_channel_compress_uses_protocol_zpacket_cmd_and_roundtrips() {
        let msg = compressible_print_message();
        let expected_text: String = std::iter::repeat_n('z', 180).collect();

        let cases = [
            (
                Q2ChannelProtocol {
                    kind: Q2ChannelProtocolKind::Classic,
                    version: 34,
                },
                None,
            ),
            (
                Q2ChannelProtocol {
                    kind: Q2ChannelProtocolKind::R1q2,
                    version: 35,
                },
                Some(SVC_R1Q2_ZPACKET),
            ),
            (
                Q2ChannelProtocol {
                    kind: Q2ChannelProtocolKind::Q2pro,
                    version: 36,
                },
                Some(SVC_R1Q2_ZPACKET),
            ),
            (
                Q2ChannelProtocol {
                    kind: Q2ChannelProtocolKind::Rerelease,
                    version: 1038,
                },
                Some(SVC_Q2REPRO_ZPACKET),
            ),
            (
                Q2ChannelProtocol {
                    kind: Q2ChannelProtocolKind::PrivateClassic,
                    version: 4038,
                },
                Some(SVC_Q2REPRO_ZPACKET),
            ),
        ];

        for (protocol, expected_zcmd) in cases {
            let mut srv_opts =
                Q2ChannelOptions::new(ChannelSide::Server, protocol, ChannelKind::Old, 0);
            srv_opts.compress = true;
            let mut server = Q2Channel::new(srv_opts).unwrap();

            let cli_opts =
                Q2ChannelOptions::new(ChannelSide::Client, protocol, ChannelKind::Old, 4242);
            let mut client = Q2Channel::new(cli_opts).unwrap();

            server.queue_reliable(&msg).unwrap();
            let datagram = server.transmit(&[], 100).unwrap();
            let delivered = match client.receive(&datagram, 100) {
                Q2ChannelReceive::Message { bytes, .. } => bytes,
                other => panic!("expected message for {protocol:?}, got {other:?}"),
            };

            match expected_zcmd {
                Some(cmd) => assert_eq!(
                    delivered[0], cmd,
                    "protocol {protocol:?} must emit zpacket opcode {cmd}"
                ),
                None => assert_eq!(
                    delivered, msg,
                    "protocol {protocol:?} must not emit zpacket"
                ),
            }

            let mut reader = Q2ServerMessageReader::new(
                protocol,
                Q2ServerMessageOptions::new(2080, 256).unwrap(),
            );
            let records = reader.read(&delivered).unwrap();
            assert_eq!(records.len(), 1);
            match &records[0].event {
                Q2ServerEvent::Print { level, text } => {
                    assert_eq!(*level, 2);
                    assert_eq!(text, &expected_text);
                }
                other => panic!("expected Print event for {protocol:?}, got {other:?}"),
            }
        }
    }
}
