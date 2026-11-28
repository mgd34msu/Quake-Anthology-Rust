// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 netchan fragmentation + XOR message obfuscation.
//! Port of `src/network/q3/netchan.ts` (itself a port of id
//! Software's `net_chan.c`, `cl_net_chan.c`, `sv_net_chan.c`).

pub const FRAGMENT_SIZE: usize = 1300;
pub const MAX_PACKET_LENGTH: usize = 1400;
/// `MAX_MESSAGE_LENGTH` in `q3/message.ts`.
pub const MAX_MESSAGE_LENGTH: usize = 16384;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChannelRole {
    Client,
    Server,
}

impl ChannelRole {
    fn as_str(self) -> &'static str {
        match self {
            ChannelRole::Client => "client",
            ChannelRole::Server => "server",
        }
    }
}

/// Delivery callbacks for transmitted datagrams.
pub trait ChannelDelivery {
    fn send(&mut self, packet: &[u8]);
    fn trace(&mut self, message: String);
}

/// Collecting delivery (loopback/test owner).
#[derive(Default)]
pub struct CollectDelivery {
    pub packets: Vec<Vec<u8>>,
    pub traces: Vec<String>,
}

impl ChannelDelivery for CollectDelivery {
    fn send(&mut self, packet: &[u8]) {
        self.packets.push(packet.to_vec());
    }

    fn trace(&mut self, message: String) {
        self.traces.push(message);
    }
}

/// Diagnostics for [`Netchannel::receive`].
pub struct Diagnostics {
    pub show_packets: bool,
    pub show_drop: bool,
    pub remote_address: String,
    pub print: Box<dyn FnMut(String)>,
}

/// Datagram transport surface for [`Q3ChannelDelivery`].
pub trait DatagramTransport {
    fn send(&mut self, address: String, payload: &[u8]);
}

/// `q3ChannelDelivery`: uses the shared transport and forwards trace
/// text to the channel trace callback.
pub struct Q3ChannelDelivery<T: DatagramTransport> {
    pub transport: T,
    pub remote: String,
    pub trace: Box<dyn FnMut(String)>,
}

impl<T: DatagramTransport> ChannelDelivery for Q3ChannelDelivery<T> {
    fn send(&mut self, packet: &[u8]) {
        self.transport.send(self.remote.clone(), packet);
    }

    fn trace(&mut self, message: String) {
        (self.trace)(message);
    }
}

#[derive(Clone, Debug)]
pub enum Rejection {
    Malformed,
    Sequence,
    FragmentOrder,
    FragmentLength,
}

#[derive(Clone, Debug)]
pub enum ChannelResult {
    Accepted {
        sequence: u32,
        qport: Option<u16>,
        dropped: u32,
        payload: Vec<u8>,
    },
    Fragment {
        sequence: u32,
        received: usize,
    },
    Rejected {
        reason: Rejection,
    },
}

/// Q3 `Netchannel`.
pub struct Netchannel {
    role: ChannelRole,
    qport: u16,
    transmit_qport: u16,
    incoming: u32,
    outgoing: u32,
    dropped: u32,
    fragment_sequence: u32,
    fragment_length: usize,
    fragment_received_mask: u32,
    fragment_total_length: Option<usize>,
    fragments: Vec<u8>,
    unsent_buffer: Vec<u8>,
    unsent_length: usize,
    unsent_start: usize,
    unsent_fragments: bool,
    delivering: bool,
}

impl Netchannel {
    pub fn new(role: ChannelRole, qport: u16) -> std::result::Result<Self, String> {
        Ok(Netchannel {
            role,
            qport,
            transmit_qport: qport,
            incoming: 0,
            outgoing: 1,
            dropped: 0,
            fragment_sequence: 0,
            fragment_length: 0,
            fragment_received_mask: 0,
            fragment_total_length: None,
            fragments: vec![0; MAX_MESSAGE_LENGTH],
            unsent_buffer: vec![0; MAX_MESSAGE_LENGTH],
            unsent_length: 0,
            unsent_start: 0,
            unsent_fragments: false,
            delivering: false,
        })
    }

    /// A cleared client channel never passes through setup.
    pub fn source_zero() -> Self {
        let mut channel = Netchannel {
            role: ChannelRole::Client,
            qport: 0,
            transmit_qport: 0,
            incoming: 0,
            outgoing: 0,
            dropped: 0,
            fragment_sequence: 0,
            fragment_length: 0,
            fragment_received_mask: 0,
            fragment_total_length: None,
            fragments: vec![0; MAX_MESSAGE_LENGTH],
            unsent_buffer: vec![0; MAX_MESSAGE_LENGTH],
            unsent_length: 0,
            unsent_start: 0,
            unsent_fragments: false,
            delivering: false,
        };
        channel.outgoing = 0;
        channel
    }

    /// Channel `qport` (`netchan_t.qport`) the channel was set up with.
    pub fn qport(&self) -> u16 {
        self.qport
    }

    pub fn set_transmit_qport(&mut self, qport: u16) {
        self.transmit_qport = qport;
    }

    pub fn incoming_sequence(&self) -> u32 {
        self.incoming
    }

    pub fn outgoing_sequence(&self) -> u32 {
        self.outgoing
    }

    pub fn has_unsent_fragments(&self) -> bool {
        self.unsent_fragments
    }

    pub fn remaining_unsent_bytes(&self) -> usize {
        self.unsent_length - self.unsent_start
    }

    /// Emits only the first fragment; the owner controls pacing.
    pub fn begin_transmit(
        &mut self,
        payload: &[u8],
        delivery: &mut impl ChannelDelivery,
    ) -> std::result::Result<(), String> {
        self.assert_delivery_entry()?;
        if payload.len() > MAX_MESSAGE_LENGTH {
            return Err("Netchannel message too large".to_string());
        }
        if self.outgoing > 0x7fff_ffff {
            return Err("Netchannel sequence exhausted; reconnect required".to_string());
        }
        self.unsent_start = 0;
        if payload.len() >= FRAGMENT_SIZE {
            self.unsent_fragments = true;
            self.unsent_length = payload.len();
            self.unsent_buffer[..payload.len()].copy_from_slice(payload);
            self.transmit_next_fragment(delivery)?;
            return Ok(());
        }
        let packet = self.packet(payload, false, 0);
        self.outgoing += 1;
        self.delivering = true;
        let trace_seq = self.outgoing - 1;
        let incoming = self.incoming;
        let role = self.role;
        delivery.send(&packet);
        delivery.trace(format!(
            "{} send {:4} : s={} ack={}\n",
            role.as_str(),
            packet.len(),
            trace_seq,
            incoming
        ));
        self.delivering = false;
        Ok(())
    }

    pub fn transmit_next_fragment(
        &mut self,
        delivery: &mut impl ChannelDelivery,
    ) -> std::result::Result<bool, String> {
        self.assert_delivery_entry()?;
        if !self.unsent_fragments {
            return Ok(false);
        }
        let length = FRAGMENT_SIZE.min(self.unsent_length.saturating_sub(self.unsent_start));
        let start = self.unsent_start;
        let packet = self.packet(&self.unsent_buffer[start..start + length], true, start);
        self.delivering = true;
        let role = self.role;
        let sequence = self.outgoing;
        delivery.send(&packet);
        delivery.trace(format!(
            "{} send {:4} : s={} fragment={},{}\n",
            role.as_str(),
            packet.len(),
            sequence,
            start,
            length
        ));
        self.delivering = false;
        self.unsent_start += length;
        if self.unsent_start == self.unsent_length && length != FRAGMENT_SIZE {
            self.outgoing += 1;
            self.unsent_fragments = false;
        }
        Ok(true)
    }

    /// Convenience for loopback/testing owners.
    pub fn transmit(&mut self, payload: &[u8]) -> std::result::Result<Vec<Vec<u8>>, String> {
        let mut delivery = CollectDelivery::default();
        self.begin_transmit(payload, &mut delivery)?;
        while self.has_unsent_fragments() {
            self.transmit_next_fragment(&mut delivery)?;
        }
        Ok(delivery.packets)
    }

    fn assert_delivery_entry(&self) -> std::result::Result<(), String> {
        if self.delivering {
            return Err("Cannot reenter channel delivery".to_string());
        }
        Ok(())
    }

    fn packet(&self, payload: &[u8], fragmented: bool, start: usize) -> Vec<u8> {
        let mut packet = Vec::with_capacity(MAX_PACKET_LENGTH);
        let sequence = if fragmented {
            self.outgoing | 0x8000_0000
        } else {
            self.outgoing
        };
        packet.extend_from_slice(&sequence.to_le_bytes());
        if self.role == ChannelRole::Client {
            packet.extend_from_slice(&self.transmit_qport.to_le_bytes());
        }
        if fragmented {
            packet.extend_from_slice(&(start as i16).to_le_bytes());
            packet.extend_from_slice(&(payload.len() as i16).to_le_bytes());
        }
        packet.extend_from_slice(payload);
        packet
    }

    /// Address and qport routing precede this operation.
    pub fn receive(
        &mut self,
        packet: &[u8],
        mut diagnostics: Option<&mut Diagnostics>,
    ) -> ChannelResult {
        let base_header = if self.role == ChannelRole::Server {
            6
        } else {
            4
        };
        if packet.len() < base_header || packet.len() > MAX_MESSAGE_LENGTH {
            return ChannelResult::Rejected {
                reason: Rejection::Malformed,
            };
        }
        let wire_sequence = u32::from_le_bytes([packet[0], packet[1], packet[2], packet[3]]);
        let fragmented = wire_sequence & 0x8000_0000 != 0;
        let sequence = wire_sequence & 0x7fff_ffff;
        let qport = if self.role == ChannelRole::Server {
            Some(u16::from_le_bytes([packet[4], packet[5]]))
        } else {
            None
        };
        if fragmented && packet.len() < base_header + 4 {
            return ChannelResult::Rejected {
                reason: Rejection::Malformed,
            };
        }
        let start = if fragmented {
            i16::from_le_bytes([packet[base_header], packet[base_header + 1]]) as i32
        } else {
            0
        };
        let length = if fragmented {
            i16::from_le_bytes([packet[base_header + 2], packet[base_header + 3]]) as i32
        } else {
            0
        };
        if let Some(diagnostics) = diagnostics.as_deref_mut() {
            if diagnostics.show_packets {
                if fragmented {
                    (*diagnostics.print)(format!(
                        "{} recv {:4} : s={} fragment={},{}\n",
                        self.role.as_str(),
                        packet.len(),
                        sequence,
                        start,
                        length
                    ));
                } else {
                    (*diagnostics.print)(format!(
                        "{} recv {:4} : s={}\n",
                        self.role.as_str(),
                        packet.len(),
                        sequence
                    ));
                }
            }
        }
        if sequence <= self.incoming {
            if let Some(diagnostics) = diagnostics.as_deref_mut() {
                if diagnostics.show_drop || diagnostics.show_packets {
                    (*diagnostics.print)(format!(
                        "{}:Out of order packet {} at {}\n",
                        diagnostics.remote_address, sequence, self.incoming
                    ));
                }
            }
            return ChannelResult::Rejected {
                reason: Rejection::Sequence,
            };
        }
        self.dropped = sequence - (self.incoming + 1);
        if let Some(diagnostics) = diagnostics.as_deref_mut() {
            if self.dropped > 0 && (diagnostics.show_drop || diagnostics.show_packets) {
                (*diagnostics.print)(format!(
                    "{}:Dropped {} packets at {}\n",
                    diagnostics.remote_address, self.dropped, sequence
                ));
            }
        }
        if !fragmented {
            self.incoming = sequence;
            return ChannelResult::Accepted {
                sequence,
                qport,
                dropped: self.dropped,
                payload: packet[base_header..].to_vec(),
            };
        }
        if sequence != self.fragment_sequence {
            self.fragment_sequence = sequence;
            self.fragment_length = 0;
            self.fragment_received_mask = 0;
            self.fragment_total_length = None;
        }
        let header = base_header + 4;
        if start < 0
            || length < 0
            || (length as usize) > FRAGMENT_SIZE
            || (length as usize) > packet.len() - header
            || (start as usize).saturating_add(length as usize) > MAX_MESSAGE_LENGTH
        {
            if let Some(diagnostics) = diagnostics {
                if diagnostics.show_drop || diagnostics.show_packets {
                    (*diagnostics.print)(format!(
                        "{}:illegal fragment length\n",
                        diagnostics.remote_address
                    ));
                }
            }
            return ChannelResult::Rejected {
                reason: Rejection::FragmentLength,
            };
        }
        let start = start as usize;
        let length = length as usize;
        if !start.is_multiple_of(FRAGMENT_SIZE) {
            if let Some(diagnostics) = diagnostics {
                if diagnostics.show_drop || diagnostics.show_packets {
                    (*diagnostics.print)(format!(
                        "{}:Dropped a message fragment\n",
                        diagnostics.remote_address
                    ));
                }
            }
            return ChannelResult::Rejected {
                reason: Rejection::FragmentOrder,
            };
        }
        let slot = start / FRAGMENT_SIZE;
        if slot >= 32 {
            return ChannelResult::Rejected {
                reason: Rejection::FragmentLength,
            };
        }
        if let Some(total) = self.fragment_total_length {
            if start + length > total {
                return ChannelResult::Rejected {
                    reason: Rejection::FragmentLength,
                };
            }
        }
        let slot_bit = 1u32 << slot;
        if self.fragment_received_mask & slot_bit == 0 {
            self.fragments[start..start + length].copy_from_slice(&packet[header..header + length]);
            self.fragment_received_mask |= slot_bit;
            self.fragment_length += length;
        }
        if length < FRAGMENT_SIZE {
            self.fragment_total_length = Some(start + length);
        }
        if let Some(total) = self.fragment_total_length {
            let slots_needed = (total / FRAGMENT_SIZE) + 1;
            let needed_mask = if slots_needed >= 32 {
                u32::MAX
            } else {
                (1u32 << slots_needed) - 1
            };
            if (self.fragment_received_mask & needed_mask) == needed_mask {
                let payload = self.fragments[..total].to_vec();
                self.fragment_length = 0;
                self.fragment_received_mask = 0;
                self.fragment_total_length = None;
                self.incoming = sequence;
                return ChannelResult::Accepted {
                    sequence,
                    qport,
                    dropped: self.dropped,
                    payload,
                };
            }
        }
        ChannelResult::Fragment {
            sequence,
            received: self.fragment_length,
        }
    }
}

fn xor_payload(payload: &[u8], start: usize, initial_key: u32, command: &str) -> Vec<u8> {
    let mut output = payload.to_vec();
    let nul = command.find('\0');
    let length = nul.unwrap_or(command.len());
    let bytes = command.as_bytes();
    let mut key = initial_key & 0xff;
    let mut index = 0;
    for (i, slot) in output.iter_mut().enumerate().skip(start) {
        if index >= length {
            index = 0;
        }
        let char = if length == 0 {
            0
        } else {
            bytes.get(index).copied().unwrap_or(0) as u32
        };
        let value = if char > 127 || char == 37 { 46 } else { char };
        key ^= (value << (i & 1)) & 0xff;
        index += 1;
        *slot ^= key as u8;
    }
    output
}

/// Reads the leading Huffman-encoded `reliableAcknowledge` long (`oob = 0`)
/// from a server->client payload, matching `cl_net_chan.c:101-103` and
/// `sv_net_chan.c:51-53`.
pub fn read_server_reliable_acknowledge(payload: &[u8]) -> Result<i32, String> {
    let mut reader = crate::q3_message::MessageReader::new(payload);
    let acknowledge = reader.read_long()?;
    Ok(acknowledge as i32)
}

/// CL_Encode / SV_Decode on a payload without the netchannel header.
/// Reads `serverId`, `messageAcknowledge`, and `reliableAcknowledge` via
/// Huffman-decoded `MSG_ReadLong` (`oob = 0`), matching `cl_net_chan.c:51-57`
/// and `sv_net_chan.c:99-103`.
pub fn xor_client_message(
    payload: &[u8],
    challenge: u32,
    server_command: &dyn Fn(i32) -> String,
) -> Vec<u8> {
    if payload.len() <= 12 {
        return payload.to_vec();
    }
    let mut reader = crate::q3_message::MessageReader::new(payload);
    let Ok(server_id) = reader.read_long() else {
        return payload.to_vec();
    };
    let Ok(acknowledge) = reader.read_long() else {
        return payload.to_vec();
    };
    let Ok(reliable) = reader.read_long() else {
        return payload.to_vec();
    };
    xor_payload(
        payload,
        12,
        challenge ^ (server_id as u32) ^ (acknowledge as u32),
        &server_command(reliable as i32),
    )
}

/// SV_Encode / CL_Decode given an already-resolved client command string.
pub fn xor_server_message(
    payload: &[u8],
    challenge: u32,
    sequence: u32,
    client_command: &str,
) -> Vec<u8> {
    xor_payload(payload, 4, challenge ^ sequence, client_command)
}

/// CL_Decode on a server->client payload without the 4-byte netchan header:
/// reads Huffman-encoded `reliableAcknowledge` (`oob = 0`), resolves the
/// acknowledged client command, and XOR-decodes bytes `4..`.
pub fn xor_server_message_for_client(
    payload: &[u8],
    challenge: u32,
    sequence: u32,
    client_command: &dyn Fn(i32) -> String,
) -> Result<Vec<u8>, String> {
    if payload.is_empty() {
        return Err("Server message acknowledgement is truncated".to_string());
    }
    let acknowledge = read_server_reliable_acknowledge(payload)?;
    let command = client_command(acknowledge);
    Ok(xor_server_message(payload, challenge, sequence, &command))
}

/// Peeks the 16-bit client `qport` from a sequenced Q3 client->server datagram.
/// Returns `None` for connectionless (`0xffff_ffff`) or short packets.
pub fn peek_q3_client_qport(packet: &[u8]) -> Option<u16> {
    if packet.len() < 6 {
        return None;
    }
    if packet[0..4] == [0xff, 0xff, 0xff, 0xff] {
        return None;
    }
    Some(u16::from_le_bytes([packet[4], packet[5]]))
}

/// Server-side `(IP, qport)` peer routing table with NAT port-remapping
/// recovery, matching `SV_PacketEvent` (`sv_main.c:570-585`).
#[derive(Clone, Debug, Default)]
pub struct QportPeerRouter<T> {
    entries: std::collections::HashMap<(std::net::IpAddr, u16), (std::net::SocketAddr, T)>,
}

impl<T> QportPeerRouter<T> {
    pub fn new() -> Self {
        Self {
            entries: std::collections::HashMap::new(),
        }
    }

    pub fn insert(&mut self, addr: std::net::SocketAddr, qport: u16, peer: T) -> Option<T> {
        self.entries
            .insert((addr.ip(), qport), (addr, peer))
            .map(|(_, old)| old)
    }

    pub fn remove(&mut self, ip: std::net::IpAddr, qport: u16) -> Option<T> {
        self.entries.remove(&(ip, qport)).map(|(_, peer)| peer)
    }

    /// Look up a peer by `(from.ip(), qport)`. If the peer's UDP port changed
    /// behind a NAT router, updates the stored `SocketAddr` and reports
    /// `remapped = true`.
    pub fn route_and_remap(
        &mut self,
        from: std::net::SocketAddr,
        qport: u16,
    ) -> Option<(&mut T, bool)> {
        let (stored_addr, peer) = self.entries.get_mut(&(from.ip(), qport))?;
        let remapped = stored_addr.port() != from.port();
        if remapped {
            *stored_addr = from;
        }
        Some((peer, remapped))
    }

    pub fn peer_addr(&self, ip: std::net::IpAddr, qport: u16) -> Option<std::net::SocketAddr> {
        self.entries.get(&(ip, qport)).map(|(addr, _)| *addr)
    }
}
