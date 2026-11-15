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
        let length = FRAGMENT_SIZE.min(self.unsent_length - self.unsent_start);
        let start = self.unsent_start;
        let packet = self.packet(
            &self.unsent_buffer[start..start + length].to_vec(),
            true,
            start,
        );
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
        }
        if start as usize != self.fragment_length {
            if let Some(diagnostics) = diagnostics.as_deref_mut() {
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
        let header = base_header + 4;
        if length < 0
            || length as usize > packet.len() - header
            || self.fragment_length + length as usize > MAX_MESSAGE_LENGTH
        {
            if let Some(diagnostics) = diagnostics.as_deref_mut() {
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
        let length = length as usize;
        self.fragments[self.fragment_length..self.fragment_length + length]
            .copy_from_slice(&packet[header..header + length]);
        self.fragment_length += length;
        if length == FRAGMENT_SIZE {
            return ChannelResult::Fragment {
                sequence,
                received: self.fragment_length,
            };
        }
        let payload = self.fragments[..self.fragment_length].to_vec();
        self.fragment_length = 0;
        self.incoming = sequence;
        ChannelResult::Accepted {
            sequence,
            qport,
            dropped: self.dropped,
            payload,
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
    for i in start..output.len() {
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
        output[i] ^= key as u8;
    }
    output
}

fn read_long(payload: &[u8], offset: usize) -> i32 {
    i32::from_le_bytes([
        payload[offset],
        payload[offset + 1],
        payload[offset + 2],
        payload[offset + 3],
    ])
}

/// CL_Encode / SV_Decode on a payload without the netchannel header.
pub fn xor_client_message(
    payload: &[u8],
    challenge: u32,
    server_command: &dyn Fn(i32) -> String,
) -> Vec<u8> {
    if payload.len() <= 12 {
        return payload.to_vec();
    }
    let server_id = read_long(payload, 0);
    let acknowledge = read_long(payload, 4);
    let reliable = read_long(payload, 8);
    xor_payload(
        payload,
        12,
        challenge ^ server_id as u32 ^ acknowledge as u32,
        &server_command(reliable),
    )
}

/// SV_Encode / CL_Decode.
pub fn xor_server_message(
    payload: &[u8],
    challenge: u32,
    sequence: u32,
    client_command: &str,
) -> Vec<u8> {
    xor_payload(payload, 4, challenge ^ sequence, client_command)
}

fn hex_bytes(data: &[u8]) -> String {
    data.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channel_delivery_uses_shared_transport() {
        struct MemoryTransport {
            sent: Vec<(String, Vec<u8>)>,
        }
        impl DatagramTransport for MemoryTransport {
            fn send(&mut self, address: String, payload: &[u8]) {
                self.sent.push((address, payload.to_vec()));
            }
        }
        let mut delivery = Q3ChannelDelivery {
            transport: MemoryTransport { sent: Vec::new() },
            remote: "127.0.0.1:27960".to_string(),
            trace: Box::new(|_| {}),
        };
        delivery.send(b"packet");
        assert_eq!(delivery.transport.sent, [("127.0.0.1:27960".to_string(), b"packet".to_vec())]);
    }

    #[test]
    fn small_packet_golden() {
        let mut client = Netchannel::new(ChannelRole::Client, 27960).unwrap();
        let packets = client.transmit(b"hello").unwrap();
        assert_eq!(hex_bytes(&packets[0]), "01000000386d68656c6c6f");
        assert_eq!(client.outgoing_sequence(), 2);
        let second = client.transmit(b"hello").unwrap();
        assert_eq!(hex_bytes(&second[0]), "02000000386d68656c6c6f");
    }

    #[test]
    fn fragment_round_trip() {
        let payload: Vec<u8> = (0..3000).map(|i| ((i * 7 + 3) % 256) as u8).collect();
        let mut client = Netchannel::new(ChannelRole::Client, 27960).unwrap();
        let packets = client.transmit(&payload).unwrap();
        assert_eq!(packets.len(), 3);
        assert_eq!(packets[0].len(), 1310);
        assert_eq!(packets[2].len(), 410);
        assert_eq!(
            hex_bytes(&packets[0][..20]),
            "01000080386d00001405030a11181f262d343b42"
        );
        assert_eq!(
            hex_bytes(&packets[1][..20]),
            "01000080386d140514058f969da4abb2b9c0c7ce"
        );
        assert_eq!(
            hex_bytes(&packets[2][..20]),
            "01000080386d280a90011b222930373e454c535a"
        );
        assert_eq!(client.outgoing_sequence(), 2);

        let mut server = Netchannel::new(ChannelRole::Server, 27960).unwrap();
        assert!(matches!(
            server.receive(&packets[0], None),
            ChannelResult::Fragment { received: 1300, .. }
        ));
        assert!(matches!(
            server.receive(&packets[1], None),
            ChannelResult::Fragment { received: 2600, .. }
        ));
        match server.receive(&packets[2], None) {
            ChannelResult::Accepted { payload: p, .. } => assert_eq!(p, payload),
            other => panic!("expected accepted, got {other:?}"),
        }
        // Duplicate fragment sequence rejected.
        assert!(matches!(
            server.receive(&packets[0], None),
            ChannelResult::Rejected {
                reason: Rejection::Sequence
            }
        ));
    }

    #[test]
    fn server_send_golden() {
        let mut server = Netchannel::new(ChannelRole::Server, 27960).unwrap();
        let packets = server.transmit(b"world").unwrap();
        assert_eq!(hex_bytes(&packets[0]), "01000000776f726c64");
    }

    #[test]
    fn xor_goldens() {
        let mut payload = vec![0u8; 12];
        payload.extend_from_slice(b"HELLOWORLD12");
        let encoded = xor_client_message(&payload, 0x1234, &|_| "GETINFO".to_string());
        assert_eq!(
            hex_bytes(&encoded),
            "0000000000000000000000003bbce1733eaafd6e3595a936"
        );
        let mut server_payload = vec![9u8; 4];
        server_payload.extend_from_slice(b"HELLOWORLD12");
        let encoded_server = xor_server_message(&server_payload, 0x1234, 0x55, "GETINFO");
        assert_eq!(
            hex_bytes(&encoded_server),
            "090909096ee9b4266bffa83b60c0fc63"
        );
        assert_eq!(
            xor_client_message(&[1, 2, 3], 0x1234, &|_| "GETINFO".to_string()),
            vec![1, 2, 3]
        );
    }

    #[test]
    fn source_zero_and_limits() {
        assert_eq!(Netchannel::source_zero().outgoing_sequence(), 0);
        assert!(Netchannel::new(ChannelRole::Client, 27960)
            .unwrap()
            .begin_transmit(
                &vec![0u8; MAX_MESSAGE_LENGTH + 1],
                &mut CollectDelivery::default()
            )
            .is_err());
    }
}
