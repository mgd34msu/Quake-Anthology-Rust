// SPDX-License-Identifier: GPL-2.0-or-later
//! DOSBox IPX network + game payload framing.
//! Ports `network/common/ipx-dosbox.ts`, `network/common/ipx-host.ts`,
//! with the `encodeIpxPacket`/`decodeIpxPacket` wire codec from
//! `network/common/ipx.ts` (no other Rust module carries it).
//!
//! The TS `DatagramTransport` seam is host-shaped (Bun sockets,
//! async registration): it is [`IpDatagramTransport`] here. The
//! TS async `connect` registration (timeout/abort) collapses to a
//! synchronous send+poll loop; the caller drives `receive`.

use crate::endpoint::{port_number, same_address, EndpointError, NetworkAddress};
use crate::packet_queue::{PacketQueue, ReceiveEvent};
use crate::transport::{DatagramLimits, UnsupportedTransportError};
use std::collections::HashMap;

/// DOSBox datagram capacity (`DOSBOX_PACKET_BYTES`).
pub const DOSBOX_PACKET_BYTES: usize = 1424;
/// DOSBox socket payload capacity: datagrams carry a 30-byte IPX header.
pub const DOSBOX_SOCKET_BYTES: usize = DOSBOX_PACKET_BYTES - 30;

/// One IPX datagram (`IpxPacket` in `ipx.ts`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IpxPacket {
    pub from: NetworkAddress,
    pub to: NetworkAddress,
    pub packet_type: u8,
    pub hops: u8,
    pub payload: Vec<u8>,
}

fn ipx_address(network: u32, node: [u8; 6], port: u16) -> NetworkAddress {
    NetworkAddress::Ipx {
        network,
        node,
        port,
    }
}

fn write_address(bytes: &mut [u8], offset: usize, address: &NetworkAddress) {
    let (network, node, port) = match address {
        NetworkAddress::Ipx {
            network,
            node,
            port,
        } => (*network, *node, *port),
        _ => panic!("IPX address write needs an IPX endpoint"),
    };
    bytes[offset..offset + 4].copy_from_slice(&network.to_be_bytes());
    bytes[offset + 4..offset + 10].copy_from_slice(&node);
    bytes[offset + 10..offset + 12].copy_from_slice(&port.to_be_bytes());
}

fn read_address(bytes: &[u8], offset: usize) -> Option<NetworkAddress> {
    let network = u32::from_be_bytes(bytes[offset..offset + 4].try_into().ok()?);
    let node: [u8; 6] = bytes[offset + 4..offset + 10].try_into().ok()?;
    let port = u16::from_be_bytes(bytes[offset + 10..offset + 12].try_into().ok()?);
    Some(ipx_address(network, node, port))
}

/// `encodeIpxPacket` in `ipx.ts`.
pub fn encode_ipx_packet(packet: &IpxPacket) -> Result<Vec<u8>, String> {
    if packet.payload.len() > 65505 {
        return Err("Invalid IPX packet".to_string());
    }
    let mut bytes = vec![0u8; packet.payload.len() + 30];
    bytes[0..2].copy_from_slice(&65535u16.to_be_bytes());
    let total_length = bytes.len() as u16;
    bytes[2..4].copy_from_slice(&total_length.to_be_bytes());
    bytes[4] = packet.hops;
    bytes[5] = packet.packet_type;
    write_address(&mut bytes, 6, &packet.to);
    write_address(&mut bytes, 18, &packet.from);
    bytes[30..].copy_from_slice(&packet.payload);
    Ok(bytes)
}

/// `decodeIpxPacket` in `ipx.ts`: `None` for undecodable datagrams.
pub fn decode_ipx_packet(bytes: &[u8]) -> Option<IpxPacket> {
    if bytes.len() < 30 {
        return None;
    }
    if u16::from_be_bytes(bytes[0..2].try_into().ok()?) != 65535
        || u16::from_be_bytes(bytes[2..4].try_into().ok()?) as usize != bytes.len()
        || u16::from_be_bytes(bytes[16..18].try_into().ok()?) == 0
        || u16::from_be_bytes(bytes[28..30].try_into().ok()?) == 0
    {
        return None;
    }
    Some(IpxPacket {
        from: read_address(bytes, 18)?,
        to: read_address(bytes, 6)?,
        packet_type: bytes[5],
        hops: bytes[4],
        payload: bytes[30..].to_vec(),
    })
}

fn broadcast(address: &NetworkAddress) -> bool {
    matches!(address, NetworkAddress::Ipx { node, .. } if node.iter().all(|byte| *byte == 255))
}

fn ipx_port(address: &NetworkAddress) -> Option<u16> {
    match address {
        NetworkAddress::Ipx { port, .. } => Some(*port),
        _ => None,
    }
}

fn ipx_network(address: &NetworkAddress) -> Option<u32> {
    match address {
        NetworkAddress::Ipx { network, .. } => Some(*network),
        _ => None,
    }
}

/// Datagram transport seam (`DatagramTransport<T>` in
/// `network/common/transport.ts`): the Bun socket pump is host
/// material and stays outside this file.
pub trait IpDatagramTransport {
    fn address(&self) -> NetworkAddress;
    fn is_closed(&self) -> bool;
    fn max_datagram_bytes(&self) -> Option<usize>;
    fn send_datagram(&mut self, to: &NetworkAddress, payload: &[u8]) -> bool;
    fn poll_event(&mut self) -> Option<ReceiveEvent>;
    fn subscribe_readable(&mut self, listener: Box<dyn FnMut()>) -> Result<usize, String>;
    fn unsubscribe_readable(&mut self, handle: usize);
    fn close_transport(&mut self);
}

/// DOSBox registration control address: network 0, zero node, port 2.
fn control_address() -> NetworkAddress {
    ipx_address(0, [0, 0, 0, 0, 0, 0], 2)
}

struct NetworkCore {
    udp: Box<dyn IpDatagramTransport>,
    server: NetworkAddress,
    address: NetworkAddress,
    ended: bool,
    sockets: HashMap<u16, std::rc::Rc<std::cell::RefCell<PacketQueue>>>,
    packet_types: HashMap<u16, u8>,
}

impl NetworkCore {
    fn opened(&self) -> Result<(), String> {
        if self.ended {
            Err("DOSBox IPX network is closed".to_string())
        } else {
            Ok(())
        }
    }

    fn send_packet(&mut self, packet: &IpxPacket) -> Result<bool, String> {
        self.opened()?;
        if packet.payload.len() + 30 > DOSBOX_PACKET_BYTES {
            if let Some(port) = ipx_port(&packet.from) {
                if let Some(queue) = self.sockets.get(&port) {
                    queue.borrow_mut().push(ReceiveEvent::Error {
                        message: "Packet exceeds DOSBox IPX capacity (1394 payload bytes)"
                            .to_string(),
                    });
                }
            }
            return Ok(false);
        }
        let local = same_address(&packet.to, &self.address, false);
        let bytes = encode_ipx_packet(packet)?;
        let sent = local || self.udp.send_datagram(&self.server, &bytes);
        if local || broadcast(&packet.to) {
            self.deliver(packet);
        }
        Ok(sent)
    }

    fn receive(&mut self) {
        if self.ended {
            return;
        }
        if self.udp.is_closed() {
            self.close();
            return;
        }
        loop {
            if self.ended {
                return;
            }
            let Some(event) = self.udp.poll_event() else {
                return;
            };
            match event {
                ReceiveEvent::Error { message } => {
                    for queue in self.sockets.values() {
                        queue.borrow_mut().push(ReceiveEvent::Error {
                            message: message.clone(),
                        });
                    }
                }
                ReceiveEvent::Packet { from, payload, .. } => {
                    if !same_address(&from, &self.server, true)
                        || payload.len() > DOSBOX_PACKET_BYTES
                    {
                        continue;
                    }
                    if let Some(packet) = decode_ipx_packet(&payload) {
                        self.deliver(&packet);
                    }
                }
                ReceiveEvent::Dropped { .. } => {}
            }
        }
    }

    fn deliver(&mut self, packet: &IpxPacket) {
        let local = same_address(&packet.to, &self.address, false);
        if !local
            && !(broadcast(&packet.to)
                && (ipx_network(&packet.to) == Some(0)
                    || ipx_network(&packet.to) == ipx_network(&self.address)))
        {
            return;
        }
        if ipx_port(&packet.to) == Some(2) {
            if broadcast(&packet.to)
                && ipx_port(&packet.from) == Some(2)
                && packet.payload.is_empty()
            {
                if let Ok(reply) = encode_ipx_packet(&IpxPacket {
                    from: self.address.clone(),
                    to: packet.from.clone(),
                    hops: 0,
                    packet_type: 0,
                    payload: Vec::new(),
                }) {
                    self.udp.send_datagram(&self.server, &reply);
                }
            }
            return;
        }
        if let Some(port) = ipx_port(&packet.to) {
            if let Some(queue) = self.sockets.get(&port) {
                queue
                    .borrow_mut()
                    .accept(packet.from.clone(), &packet.payload, false);
            }
        }
    }

    fn close(&mut self) {
        if self.ended {
            return;
        }
        self.ended = true;
        for queue in self.sockets.values() {
            queue.borrow_mut().close();
        }
        self.udp.close_transport();
    }
}

/// `DosBoxIpxNetwork` in `ipx-dosbox.ts`: one DOSBox-assigned
/// node, with the DOS IPX driver's separate application sockets.
pub struct DosBoxIpxNetwork {
    core: std::rc::Rc<std::cell::RefCell<NetworkCore>>,
}

impl DosBoxIpxNetwork {
    fn from_core(core: NetworkCore) -> Self {
        Self {
            core: std::rc::Rc::new(std::cell::RefCell::new(core)),
        }
    }

    /// Registration: sends the control datagram and polls the UDP
    /// socket for the server's assignment reply. The TS async
    /// timeout/abort collapses here; callers with deadlines poll
    /// `receive` themselves.
    pub fn connect(
        mut udp: Box<dyn IpDatagramTransport>,
        server: NetworkAddress,
        now_ms: u64,
    ) -> Result<Self, String> {
        if !matches!(udp.address(), NetworkAddress::Ipv4 { .. }) {
            udp.close_transport();
            return Err("DOSBox IPX requires an IPv4 UDP socket".to_string());
        }
        let control = control_address();
        let registration = encode_ipx_packet(&IpxPacket {
            from: control.clone(),
            to: control.clone(),
            hops: 0,
            packet_type: 0,
            payload: Vec::new(),
        })?;
        if !udp.send_datagram(&server, &registration) {
            udp.close_transport();
            return Err("DOSBox IPX registration send failed".to_string());
        }
        let mut assigned: Option<NetworkAddress> = None;
        loop {
            let Some(event) = udp.poll_event() else {
                break;
            };
            match event {
                ReceiveEvent::Error { message } => {
                    udp.close_transport();
                    return Err(message);
                }
                ReceiveEvent::Packet { from, payload, .. } => {
                    if !same_address(&from, &server, true) {
                        continue;
                    }
                    let Some(packet) = decode_ipx_packet(&payload) else {
                        continue;
                    };
                    if !packet.payload.is_empty()
                        || ipx_port(&packet.from) != Some(2)
                        || ipx_port(&packet.to) != Some(2)
                        || ipx_network(&packet.from) != Some(1)
                        || matches!(&packet.to, NetworkAddress::Ipx { node, .. } if node.iter().all(|byte| *byte == 0))
                        || broadcast(&packet.to)
                    {
                        continue;
                    }
                    assigned = Some(packet.to.clone());
                    break;
                }
                ReceiveEvent::Dropped { .. } => {}
            }
        }
        let Some(address) = assigned else {
            udp.close_transport();
            let _ = now_ms;
            return Err("DOSBox IPX registration timed out".to_string());
        };
        Ok(Self::from_core(NetworkCore {
            udp,
            server,
            address,
            ended: false,
            sockets: HashMap::new(),
            packet_types: HashMap::new(),
        }))
    }

    /// Local node address.
    pub fn address(&self) -> NetworkAddress {
        self.core.borrow().address.clone()
    }

    /// `closed` in TS.
    pub fn is_closed(&self) -> bool {
        self.core.borrow().ended
    }

    pub fn bind(&self, requested_port: u32, packet_type: u8) -> Result<DosBoxIpxSocket, String> {
        let mut core = self.core.borrow_mut();
        core.opened()?;
        port_number(requested_port, true).map_err(|error: EndpointError| error.to_string())?;
        if core.sockets.len() >= 150 {
            return Err("DOSBox IPX socket table is full".to_string());
        }
        let mut port = requested_port as u16;
        if port == 0 {
            port = 0x4002;
            while core.sockets.contains_key(&port) && port < 0x7fff {
                port = port.wrapping_add(1);
            }
        }
        if port == 2 || core.sockets.contains_key(&port) {
            return Err("IPX socket is already bound or reserved".to_string());
        }
        let network = match core.address {
            NetworkAddress::Ipx { network, .. } => network,
            _ => return Err("DOSBox IPX network has no IPX address".to_string()),
        };
        let node = match core.address {
            NetworkAddress::Ipx { node, .. } => node,
            _ => [0, 0, 0, 0, 0, 0],
        };
        let queue = std::rc::Rc::new(std::cell::RefCell::new(
            PacketQueue::new(
                DatagramLimits {
                    max_bytes: DOSBOX_SOCKET_BYTES,
                    queue_packets: 256,
                },
                0,
            )
            .map_err(|error| error.to_string())?,
        ));
        core.sockets.insert(port, queue.clone());
        core.packet_types.insert(port, packet_type);
        let socket = DosBoxIpxSocket {
            core: self.core.clone(),
            port,
            address: ipx_address(network, node, port),
            packet_type,
            queue,
            ended: false,
        };
        drop(core);
        socket.drive();
        Ok(socket)
    }

    /// Sends one framed IPX datagram (`DosBoxIpxNetwork.send`).
    pub fn send(&self, packet: &IpxPacket) -> Result<bool, String> {
        self.core.borrow_mut().send_packet(packet)
    }

    /// Drains the UDP socket into the bound sockets (`receive`).
    pub fn receive(&self) {
        self.core.borrow_mut().receive();
    }

    /// `close()`: closes every socket, then the UDP socket.
    pub fn close(&self) {
        self.core.borrow_mut().close();
    }
}

/// One DOSBox application socket (`DosBoxIpxSocket` in
/// `ipx-dosbox.ts`).
pub struct DosBoxIpxSocket {
    core: std::rc::Rc<std::cell::RefCell<NetworkCore>>,
    port: u16,
    address: NetworkAddress,
    packet_type: u8,
    queue: std::rc::Rc<std::cell::RefCell<PacketQueue>>,
    ended: bool,
}

impl DosBoxIpxSocket {
    /// Socket payload capacity.
    pub const MAX_DATAGRAM_BYTES: usize = DOSBOX_SOCKET_BYTES;

    fn opened(&self) -> Result<(), String> {
        if self.ended {
            Err("DOSBox IPX socket is closed".to_string())
        } else {
            Ok(())
        }
    }

    fn drive(&self) {
        self.core.borrow_mut().receive();
    }

    /// Socket address.
    pub fn socket_address(&self) -> NetworkAddress {
        self.address.clone()
    }

    /// `closed` in TS.
    pub fn socket_closed(&self) -> bool {
        self.ended
    }

    /// Sends a game payload through the owning network.
    pub fn socket_send(&mut self, to: &NetworkAddress, payload: &[u8]) -> Result<bool, String> {
        self.opened()?;
        self.core.borrow_mut().send_packet(&IpxPacket {
            from: self.address.clone(),
            to: to.clone(),
            hops: 0,
            packet_type: self.packet_type,
            payload: payload.to_vec(),
        })
    }

    /// Polls one event for this socket.
    pub fn socket_poll(&mut self) -> Result<Option<ReceiveEvent>, String> {
        self.opened()?;
        self.drive();
        Ok(self.queue.borrow_mut().poll())
    }

    /// Subscribes a readable listener on this socket queue.
    pub fn socket_subscribe(&mut self, listener: Box<dyn FnMut()>) -> Result<usize, String> {
        self.opened()?;
        self.queue
            .borrow_mut()
            .subscribe(listener)
            .map_err(|error| error.to_string())
    }

    /// Releases the port back to the network table.
    pub fn socket_close(&mut self) {
        if self.ended {
            return;
        }
        self.ended = true;
        {
            let mut core = self.core.borrow_mut();
            core.sockets.remove(&self.port);
            core.packet_types.remove(&self.port);
        }
        self.queue.borrow_mut().close();
    }
}

/// Game payload family (`IpxGame` in `ipx-host.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IpxGame {
    Quake1,
    Quake2,
    Quake3,
}

/// Native AF_IPX binder seam (`NativeIpxCapability` in
/// `ipx-host.ts`): the host owns the raw socket, broadcast flag,
/// and packet type exactly as the TS capability does. The TS
/// async `bind` is synchronous here.
pub trait NativeIpxBinder {
    fn bind_ipx(
        &mut self,
        port: u16,
        packet_type: u8,
        broadcast: bool,
    ) -> Result<Box<dyn IpDatagramTransport>, String>;
}

/// `NativeIpxCapability` in `ipx-host.ts`: unavailable, or a
/// binder supplying a raw IPX transport.
pub enum NativeIpxCapability {
    Unavailable { reason: String },
    Available(Box<dyn NativeIpxBinder>),
}

/// `IpxHost` in `ipx-host.ts`.
pub enum IpxHost {
    Native { capability: NativeIpxCapability },
    DosBox { network: DosBoxIpxNetwork },
}

/// `IpxGameTransport` in `ipx-host.ts`: applies only the game
/// payload contract (Quake 1 adds a 4-byte sequencing word);
/// the selected host retains its real IPX addresses.
pub struct IpxGameTransport<S: IpDatagramTransport> {
    socket: S,
    game: IpxGame,
    sequence: u32,
}

impl<S: IpDatagramTransport> IpxGameTransport<S> {
    pub fn new(socket: S, game: IpxGame) -> Self {
        Self {
            socket,
            game,
            sequence: 0,
        }
    }

    pub fn game(&self) -> IpxGame {
        self.game
    }

    pub fn max_datagram_bytes(&self) -> Option<usize> {
        let base = self.socket.max_datagram_bytes().unwrap_or(65507);
        Some(base.saturating_sub(if self.game == IpxGame::Quake1 { 4 } else { 0 }))
    }

    pub fn address(&self) -> NetworkAddress {
        self.socket.address()
    }

    pub fn is_closed(&self) -> bool {
        self.socket.is_closed()
    }

    pub fn send(&mut self, to: &NetworkAddress, payload: &[u8]) -> bool {
        if self.game != IpxGame::Quake1 {
            return self.socket.send_datagram(to, payload);
        }
        let mut packet = Vec::with_capacity(payload.len() + 4);
        packet.extend_from_slice(&self.sequence.to_le_bytes());
        self.sequence = self.sequence.wrapping_add(1);
        packet.extend_from_slice(payload);
        self.socket.send_datagram(to, &packet)
    }

    pub fn poll(&mut self) -> Option<ReceiveEvent> {
        loop {
            let event = self.socket.poll_event()?;
            if self.game != IpxGame::Quake1 {
                return Some(event);
            }
            match event {
                ReceiveEvent::Packet {
                    from,
                    payload,
                    received_at,
                } if payload.len() >= 4 => {
                    return Some(ReceiveEvent::Packet {
                        from,
                        payload: payload[4..].to_vec(),
                        received_at,
                    });
                }
                ReceiveEvent::Packet { .. } => {}
                other => return Some(other),
            }
        }
    }

    pub fn subscribe_readable(&mut self, listener: Box<dyn FnMut()>) -> Result<usize, String> {
        self.socket.subscribe_readable(listener)
    }

    pub fn close(&mut self) {
        self.socket.close_transport();
    }
}

impl IpDatagramTransport for DosBoxIpxSocket {
    fn address(&self) -> NetworkAddress {
        self.address.clone()
    }

    fn is_closed(&self) -> bool {
        self.ended
    }

    fn max_datagram_bytes(&self) -> Option<usize> {
        Some(DOSBOX_SOCKET_BYTES)
    }

    fn send_datagram(&mut self, to: &NetworkAddress, payload: &[u8]) -> bool {
        self.socket_send(to, payload).unwrap_or(false)
    }

    fn poll_event(&mut self) -> Option<ReceiveEvent> {
        self.socket_poll().unwrap_or(None)
    }

    fn subscribe_readable(&mut self, listener: Box<dyn FnMut()>) -> Result<usize, String> {
        self.socket_subscribe(listener)
    }

    fn unsubscribe_readable(&mut self, _handle: usize) {}

    fn close_transport(&mut self) {
        self.socket_close()
    }
}

impl<S: IpDatagramTransport> IpDatagramTransport for IpxGameTransport<S> {
    fn address(&self) -> NetworkAddress {
        self.socket.address()
    }

    fn is_closed(&self) -> bool {
        self.socket.is_closed()
    }

    fn max_datagram_bytes(&self) -> Option<usize> {
        IpxGameTransport::max_datagram_bytes(self)
    }

    fn send_datagram(&mut self, to: &NetworkAddress, payload: &[u8]) -> bool {
        self.send(to, payload)
    }

    fn poll_event(&mut self) -> Option<ReceiveEvent> {
        self.poll()
    }

    fn subscribe_readable(&mut self, listener: Box<dyn FnMut()>) -> Result<usize, String> {
        self.socket.subscribe_readable(listener)
    }

    fn unsubscribe_readable(&mut self, handle: usize) {
        self.socket.unsubscribe_readable(handle)
    }

    fn close_transport(&mut self) {
        self.close()
    }
}

impl IpDatagramTransport for Box<dyn IpDatagramTransport> {
    fn address(&self) -> NetworkAddress {
        (**self).address()
    }

    fn is_closed(&self) -> bool {
        (**self).is_closed()
    }

    fn max_datagram_bytes(&self) -> Option<usize> {
        (**self).max_datagram_bytes()
    }

    fn send_datagram(&mut self, to: &NetworkAddress, payload: &[u8]) -> bool {
        (**self).send_datagram(to, payload)
    }

    fn poll_event(&mut self) -> Option<ReceiveEvent> {
        (**self).poll_event()
    }

    fn subscribe_readable(&mut self, listener: Box<dyn FnMut()>) -> Result<usize, String> {
        (**self).subscribe_readable(listener)
    }

    fn unsubscribe_readable(&mut self, handle: usize) {
        (**self).unsubscribe_readable(handle)
    }

    fn close_transport(&mut self) {
        (**self).close_transport()
    }
}

/// `bindIpxTransport` in `ipx-host.ts`.
pub fn bind_ipx_transport(
    host: &mut IpxHost,
    game: IpxGame,
    port: u32,
) -> Result<Box<dyn IpDatagramTransport>, String> {
    let port = port_number(port, true).map_err(|error: EndpointError| error.to_string())?;
    let packet_type = if game == IpxGame::Quake1 { 4 } else { 0 };
    match host {
        IpxHost::DosBox { network } => Ok(Box::new(IpxGameTransport::new(
            network.bind(port as u32, packet_type)?,
            game,
        ))),
        IpxHost::Native { capability } => match capability {
            NativeIpxCapability::Unavailable { reason } => {
                Err(UnsupportedTransportError::new("ipx-native", reason.clone()).to_string())
            }
            NativeIpxCapability::Available(binder) => {
                let raw = binder.bind_ipx(port, packet_type, true)?;
                Ok(Box::new(IpxGameTransport::new(raw, game)))
            }
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ipx(network: u32, node: [u8; 6], port: u16) -> NetworkAddress {
        ipx_address(network, node, port)
    }

    #[test]
    fn ipx_codec_roundtrip_and_rejects() {
        let packet = IpxPacket {
            from: ipx(1, [1, 2, 3, 4, 5, 6], 100),
            to: ipx(1, [6, 5, 4, 3, 2, 1], 200),
            packet_type: 4,
            hops: 1,
            payload: vec![9, 8, 7],
        };
        let wire = encode_ipx_packet(&packet).unwrap();
        assert_eq!(wire.len(), 33);
        assert_eq!(decode_ipx_packet(&wire).unwrap(), packet);
        assert_eq!(decode_ipx_packet(&[0u8; 10]), None);
        let mut bad = wire.clone();
        bad[0] = 0;
        assert_eq!(decode_ipx_packet(&bad), None);
        let mut zero_port = wire.clone();
        zero_port[28] = 0;
        zero_port[29] = 0;
        assert_eq!(decode_ipx_packet(&zero_port), None);
    }

    #[test]
    fn broadcast_recognizes_ff_nodes() {
        assert!(broadcast(&ipx(0, [255, 255, 255, 255, 255, 255], 2)));
        assert!(!broadcast(&ipx(0, [255, 255, 255, 255, 255, 254], 2)));
    }

    struct MemoryUdp {
        address: NetworkAddress,
        incoming: std::collections::VecDeque<ReceiveEvent>,
        sent: Vec<(NetworkAddress, Vec<u8>)>,
        closed: bool,
    }

    impl MemoryUdp {
        fn new() -> Self {
            Self {
                address: NetworkAddress::Ipv4 {
                    host: [127, 0, 0, 1],
                    port: 9000,
                },
                incoming: std::collections::VecDeque::new(),
                sent: Vec::new(),
                closed: false,
            }
        }
    }

    impl IpDatagramTransport for MemoryUdp {
        fn address(&self) -> NetworkAddress {
            self.address.clone()
        }
        fn is_closed(&self) -> bool {
            self.closed
        }
        fn max_datagram_bytes(&self) -> Option<usize> {
            Some(65507)
        }
        fn send_datagram(&mut self, to: &NetworkAddress, payload: &[u8]) -> bool {
            if self.closed {
                return false;
            }
            self.sent.push((to.clone(), payload.to_vec()));
            true
        }
        fn poll_event(&mut self) -> Option<ReceiveEvent> {
            self.incoming.pop_front()
        }
        fn subscribe_readable(&mut self, _listener: Box<dyn FnMut()>) -> Result<usize, String> {
            Ok(0)
        }
        fn unsubscribe_readable(&mut self, _handle: usize) {}
        fn close_transport(&mut self) {
            self.closed = true;
        }
    }

    #[test]
    fn dosbox_registration_and_game_framing() {
        let server = NetworkAddress::Ipv4 {
            host: [127, 0, 0, 1],
            port: 9001,
        };
        let mut udp = MemoryUdp::new();
        let assigned = ipx(1, [10, 20, 30, 40, 50, 60], 2);
        let reply = encode_ipx_packet(&IpxPacket {
            from: ipx(1, [10, 20, 30, 40, 50, 60], 2),
            to: assigned.clone(),
            hops: 0,
            packet_type: 0,
            payload: Vec::new(),
        })
        .unwrap();
        udp.incoming.push_back(ReceiveEvent::Packet {
            from: server.clone(),
            payload: reply,
            received_at: 1,
        });
        let network = DosBoxIpxNetwork::connect(Box::new(udp), server, 0).unwrap();
        assert_eq!(network.address(), assigned);
        let mut host = IpxHost::DosBox { network };
        let mut transport = bind_ipx_transport(&mut host, IpxGame::Quake1, 0).unwrap();
        assert_eq!(
            transport.max_datagram_bytes(),
            Some(DOSBOX_SOCKET_BYTES - 4)
        );
        let peer = ipx(1, [1, 2, 3, 4, 5, 6], 1000);
        assert!(transport.send_datagram(&peer, b"hi"));
        assert!(transport.send_datagram(&peer, b"hi"));
    }

    #[test]
    fn native_unavailable_faults_like_ts() {
        let mut host = IpxHost::Native {
            capability: NativeIpxCapability::Unavailable {
                reason: "no AF_IPX".to_string(),
            },
        };
        let error = bind_ipx_transport(&mut host, IpxGame::Quake2, 100)
            .err()
            .expect("native unavailable");
        assert!(error.contains("ipx-native"));
    }
}
