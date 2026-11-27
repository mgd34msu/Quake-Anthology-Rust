// SPDX-License-Identifier: GPL-2.0-or-later
//! Datagram transport.
//! Port of `src/network/common/transport.ts` onto `std::net`: the
//! `UdpTransport` with its `PacketQueue` pump (drop-oldest bounded
//! queue), SOCKS relay framing (`connectSocks`) and the IPX/serial
//! `UnsupportedTransportError`. Synchronous port: the TS async
//! `bind`/`connectSocks` block here, a background reader thread feeds
//! the queue, and `poll`/`subscribeReadable` keep the TS shapes
//! (`poll` returns `None` on a closed transport instead of throwing).

use std::collections::VecDeque;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::endpoint::NetworkAddress;
use crate::packet_queue::{DropReason, ReceiveEvent};
use crate::socks::{
    is_socks_relay, read_socks_datagram, socks_datagram, SocksAssociation, SocksOptions,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DatagramLimits {
    pub max_bytes: usize,
    pub queue_packets: usize,
}

impl DatagramLimits {
    /// Mirrors the TS `PacketQueue` constructor guard.
    pub fn validate(&self) -> bool {
        self.max_bytes >= 1 && self.queue_packets >= 1
    }
}

pub const Q3_DATAGRAM_LIMITS: DatagramLimits = DatagramLimits {
    max_bytes: 16383,
    queue_packets: 256,
};
pub const Q2_DATAGRAM_LIMITS: DatagramLimits = DatagramLimits {
    max_bytes: 4096,
    queue_packets: 256,
};
pub const UNIFIED_DATAGRAM_LIMITS: DatagramLimits = DatagramLimits {
    max_bytes: 65507,
    queue_packets: 256,
};

/// Transport names carried by `UnsupportedTransportError`.
pub const IPX_NATIVE_TRANSPORT: &str = "ipx-native";
pub const SERIAL_TRANSPORT: &str = "serial";

/// Raised for transports the port deliberately does not implement
/// (`transport.ts` `UnsupportedTransportError`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnsupportedTransportError {
    pub transport: &'static str,
    pub detail: String,
}

impl UnsupportedTransportError {
    pub fn new(transport: &'static str, detail: impl Into<String>) -> Self {
        Self {
            transport,
            detail: detail.into(),
        }
    }
}

impl std::fmt::Display for UnsupportedTransportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.transport, self.detail)
    }
}

impl std::error::Error for UnsupportedTransportError {}

/// Listener notified when a packet becomes readable.
pub type ReadableListener = Arc<dyn Fn() + Send + Sync>;

/// Shared pump state behind the reader thread and the public API.
struct Shared {
    limits: DatagramLimits,
    queue: VecDeque<ReceiveEvent>,
    dropped: u64,
    ended: bool,
    listeners: Vec<(usize, ReadableListener)>,
    next_listener: usize,
}

impl Shared {
    fn new(limits: DatagramLimits) -> Self {
        Self {
            limits,
            queue: VecDeque::new(),
            dropped: 0,
            ended: false,
            listeners: Vec::new(),
            next_listener: 0,
        }
    }

    /// Enqueues an event; at capacity the oldest event is discarded
    /// (TS `BoundedQueue` drop-oldest rule) and listeners fire.
    fn push(&mut self, event: ReceiveEvent) {
        if self.ended {
            return;
        }
        if self.queue.len() == self.limits.queue_packets {
            self.dropped += 1;
        }
        self.queue.push_back(event);
        if self.queue.len() > self.limits.queue_packets {
            self.queue.pop_front();
        }
        let listeners: Vec<ReadableListener> = self
            .listeners
            .iter()
            .map(|(_, listener)| Arc::clone(listener))
            .collect();
        for listener in listeners {
            listener();
        }
    }

    /// Accepts one inbound datagram; oversize/truncated payloads dispatch
    /// a `dropped` event instead of a packet.
    fn accept(&mut self, from: NetworkAddress, payload: &[u8], truncated: bool) {
        if self.ended {
            return;
        }
        if truncated || payload.len() > self.limits.max_bytes {
            self.dropped += 1;
            self.push(ReceiveEvent::Dropped {
                reason: DropReason::Oversize,
                from,
            });
            return;
        }
        self.push(ReceiveEvent::Packet {
            from,
            payload: payload.to_vec(),
            received_at: now_millis(),
        });
    }
}

fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Socket address to endpoint address (source of inbound events).
fn socket_to_network(addr: &SocketAddr) -> Option<NetworkAddress> {
    match addr {
        SocketAddr::V4(addr) => Some(NetworkAddress::Ipv4 {
            host: addr.ip().octets(),
            port: addr.port(),
        }),
        SocketAddr::V6(addr) => Some(NetworkAddress::Ipv6 {
            host: addr.ip().to_string(),
            port: addr.port(),
        }),
    }
}

/// Endpoint address back to a socket address (for the `SocketAddr` send
/// API); `None` for loopback/IPX or unparseable IPv6 forms.
pub fn network_to_socket(addr: &NetworkAddress) -> Option<SocketAddr> {
    match addr {
        NetworkAddress::Ipv4 { host, port } => Some(SocketAddr::new(
            IpAddr::V4(Ipv4Addr::new(host[0], host[1], host[2], host[3])),
            *port,
        )),
        NetworkAddress::Ipv6 { host, port } => {
            let literal = host.split('%').next().unwrap_or(host.as_str());
            Some(SocketAddr::new(IpAddr::V6(literal.parse().ok()?), *port))
        }
        NetworkAddress::Loopback { .. } | NetworkAddress::Ipx { .. } => None,
    }
}

/// Background receive pump: datagrams are queued in arrival order while
/// source port 0 is dropped silently (it cannot be answered or
/// attributed), oversize/truncated datagrams become `dropped` events,
/// and address-conversion failures become `error` events.
fn reader_loop(socket: UdpSocket, shared: Arc<Mutex<Shared>>, limits: DatagramLimits) {
    let mut buffer = vec![0u8; limits.max_bytes.saturating_add(1)];
    loop {
        if shared.lock().map(|state| state.ended).unwrap_or(true) {
            break;
        }
        match socket.recv_from(&mut buffer) {
            Ok((count, from)) => {
                if from.port() == 0 {
                    continue;
                }
                let truncated = count > limits.max_bytes;
                let payload = &buffer[..count.min(buffer.len())];
                let Ok(mut state) = shared.lock() else {
                    break;
                };
                match socket_to_network(&from) {
                    Some(address) => state.accept(address, payload, truncated),
                    None => state.push(ReceiveEvent::Error {
                        message: "UDP callback supplied an invalid source address".to_string(),
                    }),
                }
            }
            Err(err)
                if err.kind() == std::io::ErrorKind::WouldBlock
                    || err.kind() == std::io::ErrorKind::TimedOut =>
            {
                continue;
            }
            Err(err) => {
                if let Ok(mut state) = shared.lock() {
                    state.push(ReceiveEvent::Error {
                        message: err.to_string(),
                    });
                }
            }
        }
    }
}

pub struct UdpTransport {
    socket: UdpSocket,
    shared: Arc<Mutex<Shared>>,
    socks: Mutex<Option<SocksAssociation>>,
    reader: Mutex<Option<std::thread::JoinHandle<()>>>,
}

impl UdpTransport {
    pub fn bind(address: &str, limits: DatagramLimits) -> Result<Self, std::io::Error> {
        if !limits.validate() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "Invalid datagram limits",
            ));
        }
        let socket = UdpSocket::bind(address)?;
        Ok(Self::from_socket(socket, limits))
    }

    /// Binds with broadcast enabled (TS `UdpBindOptions.broadcast`:
    /// failure closes the socket and fails the bind).
    pub fn bind_broadcast(address: &str, limits: DatagramLimits) -> Result<Self, std::io::Error> {
        if !limits.validate() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "Invalid datagram limits",
            ));
        }
        let socket = UdpSocket::bind(address)?;
        socket.set_broadcast(true)?;
        Ok(Self::from_socket(socket, limits))
    }

    fn from_socket(socket: UdpSocket, limits: DatagramLimits) -> Self {
        let shared = Arc::new(Mutex::new(Shared::new(limits.clone())));
        let pump = socket
            .try_clone()
            .expect("UDP socket clone shares the bound socket");
        pump.set_read_timeout(Some(Duration::from_millis(100)))
            .expect("reader timeout applies to the bound socket");
        let feeds = Arc::clone(&shared);
        let reader = std::thread::spawn(move || reader_loop(pump, feeds, limits));
        Self {
            socket,
            shared,
            socks: Mutex::new(None),
            reader: Mutex::new(Some(reader)),
        }
    }

    pub fn local_addr(&self) -> std::io::Result<SocketAddr> {
        self.socket.local_addr()
    }

    /// Local endpoint address (`DatagramTransport.address`).
    pub fn local_network_address(&self) -> Option<NetworkAddress> {
        socket_to_network(&self.socket.local_addr().ok()?)
    }

    pub fn closed(&self) -> bool {
        self.shared.lock().map(|state| state.ended).unwrap_or(true)
    }

    /// Packets dropped by queue rules (oversize, truncation, overflow).
    pub fn dropped_packets(&self) -> u64 {
        self.shared.lock().map(|state| state.dropped).unwrap_or(0)
    }

    fn opened(&self) -> Result<(), String> {
        if self.closed() {
            Err("UDP transport is closed".to_string())
        } else {
            Ok(())
        }
    }

    fn push_event(&self, event: ReceiveEvent) {
        if let Ok(mut state) = self.shared.lock() {
            state.push(event);
        }
    }

    /// Sends one datagram, refusing oversize payloads. With a SOCKS
    /// association, non-broadcast IPv4 destinations are relay-framed and
    /// sent to the relay address; after repeated send errors the send is
    /// reported lost (`Ok(0)`) as in the TS retry loop.
    pub fn send(&self, destination: SocketAddr, payload: &[u8]) -> Result<usize, String> {
        self.opened()?;
        let to =
            socket_to_network(&destination).ok_or_else(|| "Invalid network port".to_string())?;
        if matches!(&to, NetworkAddress::Ipv4 { port, .. } if *port == 0)
            || matches!(&to, NetworkAddress::Ipv6 { port, .. } if *port == 0)
        {
            return Err("Invalid network port".to_string());
        }
        let limits = self
            .shared
            .lock()
            .map(|state| state.limits.clone())
            .map_err(|_| "UDP transport is closed".to_string())?;
        if payload.len() > limits.max_bytes {
            return Err("Datagram exceeds selected transport limit".to_string());
        }
        let (wire_destination, wire_payload): (SocketAddr, Vec<u8>) = {
            let socks_guard = self
                .socks
                .lock()
                .map_err(|_| "UDP transport is closed".to_string())?;
            let relay = socks_guard
                .as_ref()
                .and_then(|assoc| assoc.relay().cloned());
            if socks_guard.is_none() {
                (destination, payload.to_vec())
            } else {
                let Some(relay) = relay else {
                    return Err(
                        "SOCKS association unavailable or destination unsupported".to_string()
                    );
                };
                let NetworkAddress::Ipv4 { host, .. } = to else {
                    return Err(
                        "SOCKS association unavailable or destination unsupported".to_string()
                    );
                };
                let broadcast = host == [255, 255, 255, 255];
                let relay_socket = network_to_socket(&relay).ok_or_else(|| {
                    "SOCKS association unavailable or destination unsupported".to_string()
                })?;
                if broadcast {
                    (destination, payload.to_vec())
                } else {
                    let framed = socks_datagram(&to, payload).unwrap_or_else(|| payload.to_vec());
                    (relay_socket, framed)
                }
            }
        };
        let mut attempt = 0usize;
        loop {
            match self.socket.send_to(&wire_payload, wire_destination) {
                Ok(count) => return Ok(count),
                Err(err) => {
                    self.push_event(ReceiveEvent::Error {
                        message: err.to_string(),
                    });
                    if attempt >= 8 {
                        return Ok(0);
                    }
                    attempt += 1;
                }
            }
        }
    }

    /// Polls one receive event; relay datagrams are decoded, malformed
    /// relay datagrams skipped. Returns `None` when the queue is empty
    /// or the transport is closed.
    pub fn poll(&self) -> Option<ReceiveEvent> {
        loop {
            let event = {
                let mut state = self.shared.lock().ok()?;
                if state.ended {
                    return None;
                }
                state.queue.pop_front()?
            };
            let relay = self
                .socks
                .lock()
                .ok()
                .and_then(|guard| guard.as_ref().and_then(|assoc| assoc.relay().cloned()));
            if let (
                Some(relay),
                ReceiveEvent::Packet {
                    ref from,
                    ref payload,
                    received_at,
                },
            ) = (&relay, &event)
            {
                if is_socks_relay(from, relay) {
                    match read_socks_datagram(payload) {
                        Some((decoded_from, decoded_payload)) => {
                            return Some(ReceiveEvent::Packet {
                                from: decoded_from,
                                payload: decoded_payload,
                                received_at: *received_at,
                            });
                        }
                        None => continue,
                    }
                }
            }
            return Some(event);
        }
    }

    /// Convenience poll of one inbound packet's bytes and source
    /// (skips error/dropped events).
    pub fn recv(&self, buffer: &mut [u8]) -> Option<(usize, SocketAddr)> {
        loop {
            match self.poll() {
                Some(ReceiveEvent::Packet { from, payload, .. }) => {
                    let Some(addr) = network_to_socket(&from) else {
                        continue;
                    };
                    let count = payload.len().min(buffer.len());
                    buffer[..count].copy_from_slice(&payload[..count]);
                    return Some((count, addr));
                }
                Some(ReceiveEvent::Error { .. }) | Some(ReceiveEvent::Dropped { .. }) => continue,
                None => return None,
            }
        }
    }

    /// Subscribes a readable listener; returns its handle.
    pub fn subscribe_readable(
        &self,
        listener: impl Fn() + Send + Sync + 'static,
    ) -> Result<usize, String> {
        let mut state = self
            .shared
            .lock()
            .map_err(|_| "Packet queue is closed".to_string())?;
        if state.ended {
            return Err("Packet queue is closed".to_string());
        }
        let handle = state.next_listener;
        state.next_listener += 1;
        state.listeners.push((handle, Arc::new(listener)));
        Ok(handle)
    }

    pub fn unsubscribe_readable(&self, handle: usize) {
        if let Ok(mut state) = self.shared.lock() {
            state.listeners.retain(|(id, _)| *id != handle);
        }
    }

    /// Opens a SOCKS UDP association for the local data port. The
    /// association replaces any previous one; on failure the relay stays
    /// unavailable.
    pub fn connect_socks(&self, options: &SocksOptions) -> Result<(), String> {
        self.opened()?;
        let local = self.local_addr().map_err(|err| err.to_string())?;
        let SocketAddr::V4(local) = local else {
            return Err("SOCKS UDP association requires IPv4".to_string());
        };
        {
            let mut guard = self
                .socks
                .lock()
                .map_err(|_| "UDP transport is closed".to_string())?;
            *guard = Some(SocksAssociation::new());
        }
        let outcome = {
            let mut guard = self
                .socks
                .lock()
                .map_err(|_| "UDP transport is closed".to_string())?;
            let assoc = guard
                .as_mut()
                .ok_or_else(|| "UDP transport is closed".to_string())?;
            assoc.open(options, local.port())
        };
        match outcome {
            Ok(()) => Ok(()),
            Err(err) => {
                if let Ok(mut guard) = self.socks.lock() {
                    if let Some(assoc) = guard.as_mut() {
                        assoc.close();
                    }
                }
                Err(err.to_string())
            }
        }
    }

    /// Closes the transport: ends the pump, drops buffered events, ends
    /// any SOCKS association and fires remaining listeners.
    pub fn close(&self) {
        let listeners = {
            let mut state = self
                .shared
                .lock()
                .expect("transport shared state is never poisoned mid-close");
            if state.ended {
                return;
            }
            state.ended = true;
            state.queue.clear();
            std::mem::take(&mut state.listeners)
        };
        if let Ok(mut guard) = self.socks.lock() {
            if let Some(assoc) = guard.as_mut() {
                assoc.close();
            }
            *guard = None;
        }
        let handle = self.reader.lock().ok().and_then(|mut guard| guard.take());
        if let Some(handle) = handle {
            if handle.thread().id() != std::thread::current().id() {
                let _ = handle.join();
            }
        }
        for (_, listener) in listeners {
            listener();
        }
    }
}
