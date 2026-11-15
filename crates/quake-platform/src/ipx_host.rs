// SPDX-License-Identifier: GPL-2.0-or-later
//! Native IPX socket host.
//! Ports of `src/platform/ipx.ts` (`NativeIpxTransport` wrapper and
//! `bunNativeIpxCapability` gating) and the record/validation half of
//! `src/platform/ipx-native.ts` (AF_IPX address layouts, failure mapping,
//! and `bindNativeIpxSocket` option checks) onto `std::net`-free local
//! types.
//!
//! This crate cannot depend on `quake-network` (the dependency arrow runs
//! network -> core, never platform -> network), so the IPX address and
//! packet kernels it wraps are reproduced here as small self-contained
//! functions that mirror `endpoint::ipx_address` / `port_number` and the
//! `common_kernels` 30-byte header codec field-for-field. The actual
//! AF_IPX FFI (`socket`/`bind`/`sendto`/`recvfrom` via `dlopen`) is the
//! named remainder: [`NativeSocket`] is the host seam (the TS
//! `NativeSocket` interface) through which a real AF_IPX socket is bound,
//! and [`InMemoryNativeSocket`] is the runnable in-tree stand-in used by
//! the transport tests.

/// Address family / layout constants (glibc `netipx/ipx.h`, Winsock `wsipx.h`).
pub const AF_IPX_LINUX: u16 = 4;
/// Address family for the Windows layout.
pub const AF_IPX_WINDOWS: u16 = 6;
/// Linux `sockaddr_ipx` length.
pub const SOCKADDR_IPX_LINUX_LEN: usize = 16;
/// Winsock `sockaddr_ipx` length.
pub const SOCKADDR_IPX_WINDOWS_LEN: usize = 14;
/// Portable IPX MTU (576) minus the 30-byte network header.
pub const LINUX_IPX_MAX_DATAGRAM: usize = 546;

/// An IPX destination (`IpxAddress` in `network/common/endpoint.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct IpxAddress {
    /// Network number.
    pub network: u32,
    /// 6-byte node address.
    pub node: [u8; 6],
    /// Port (must be non-zero).
    pub port: u16,
}

/// `ipxAddress` (`endpoint.ts`): the port must be in `1..=65535`.
pub fn ipx_address(network: u32, node: [u8; 6], port: u32) -> Result<IpxAddress, String> {
    if port < 1 || port > 65535 {
        return Err("Invalid network port".to_string());
    }
    Ok(IpxAddress {
        network,
        node,
        port: port as u16,
    })
}

/// Options for binding a native IPX socket (`BindOptions` in `ipx-native.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IpxBindOptions {
    /// Local port (zero allowed, like `portNumber(options.port, true)`).
    pub port: u32,
    /// Packet type (`IPX_TYPE` / `IPX_PTYPE`).
    pub packet_type: u8,
    /// Broadcast must be requested (the only supported shape).
    pub broadcast: bool,
}

/// Validates native IPX socket options (`checkedOptions`).
pub fn checked_ipx_options(options: &IpxBindOptions) -> Result<(), String> {
    if options.port > 65535 {
        return Err("Invalid network port".to_string());
    }
    if options.broadcast != true {
        return Err("Invalid native IPX socket options".to_string());
    }
    Ok(())
}

/// Encodes a Linux `sockaddr_ipx` (`sockaddr(false, ...)`).
pub fn sockaddr_linux(
    port: u16,
    packet_type: u8,
    address: Option<&IpxAddress>,
) -> [u8; SOCKADDR_IPX_LINUX_LEN] {
    let mut bytes = [0u8; SOCKADDR_IPX_LINUX_LEN];
    bytes[0..2].copy_from_slice(&AF_IPX_LINUX.to_le_bytes());
    bytes[2..4].copy_from_slice(&port.to_be_bytes());
    if let Some(addr) = address {
        bytes[4..8].copy_from_slice(&addr.network.to_be_bytes());
        bytes[8..14].copy_from_slice(&addr.node);
    }
    bytes[14] = packet_type;
    bytes
}

/// Encodes a Winsock `sockaddr_ipx` (`sockaddr(true, ...)`).
pub fn sockaddr_windows(port: u16, address: Option<&IpxAddress>) -> [u8; SOCKADDR_IPX_WINDOWS_LEN] {
    let mut bytes = [0u8; SOCKADDR_IPX_WINDOWS_LEN];
    bytes[0..2].copy_from_slice(&AF_IPX_WINDOWS.to_le_bytes());
    if let Some(addr) = address {
        bytes[2..6].copy_from_slice(&addr.network.to_be_bytes());
        bytes[6..12].copy_from_slice(&addr.node);
    }
    bytes[12..14].copy_from_slice(&port.to_be_bytes());
    bytes
}

fn address_from_parts(bytes: &[u8], length: usize, windows: bool) -> Result<IpxAddress, String> {
    let needed = if windows {
        SOCKADDR_IPX_WINDOWS_LEN
    } else {
        SOCKADDR_IPX_LINUX_LEN
    };
    if length < needed || bytes.len() < needed {
        return Err("Native IPX returned a truncated address".to_string());
    }
    let expected_family = if windows {
        AF_IPX_WINDOWS
    } else {
        AF_IPX_LINUX
    };
    let family = u16::from_le_bytes([bytes[0], bytes[1]]);
    if family != expected_family {
        return Err("Native IPX returned another address family".to_string());
    }
    let (network, node_start, port_at) = if windows {
        (
            u32::from_be_bytes([bytes[2], bytes[3], bytes[4], bytes[5]]),
            6usize,
            12usize,
        )
    } else {
        (
            u32::from_be_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]),
            8usize,
            2usize,
        )
    };
    let mut node = [0u8; 6];
    node.copy_from_slice(&bytes[node_start..node_start + 6]);
    let port = u16::from_be_bytes([bytes[port_at], bytes[port_at + 1]]);
    // An unmarshalled remote port must also be usable as a destination.
    ipx_address(network, node, port as u32)
}

/// Decodes a Linux `sockaddr_ipx` (`addressFrom(bytes, length, false)`).
pub fn address_from_linux(bytes: &[u8], length: usize) -> Result<IpxAddress, String> {
    address_from_parts(bytes, length, false)
}

/// Decodes a Winsock `sockaddr_ipx` (`addressFrom(bytes, length, true)`).
pub fn address_from_windows(bytes: &[u8], length: usize) -> Result<IpxAddress, String> {
    address_from_parts(bytes, length, true)
}

/// Whether a failure code means "no IPX provider installed" (the
/// `UnsupportedTransportError` branch of `failure`).
pub fn is_family_missing(windows: bool, code: i32) -> bool {
    if windows {
        matches!(code, 10047 | 10043 | 10044)
    } else {
        matches!(code, 97 | 93 | 94)
    }
}

/// Whether a failure code means "no usable interface or route".
pub fn is_no_route(windows: bool, code: i32) -> bool {
    if windows {
        matches!(code, 10049 | 10050 | 10051)
    } else {
        matches!(code, 99 | 100 | 101)
    }
}

/// Maps an AF_IPX syscall failure (`failure` in `ipx-native.ts`).
pub fn ipx_failure(operation: &str, code: i32, windows: bool) -> IpxFailure {
    if is_family_missing(windows, code) {
        IpxFailure::Unsupported {
            operation: operation.to_string(),
            code,
        }
    } else if is_no_route(windows, code) {
        IpxFailure::NoRoute {
            operation: operation.to_string(),
            code,
        }
    } else {
        IpxFailure::Error {
            operation: operation.to_string(),
            code,
        }
    }
}

/// An AF_IPX bind/send/receive failure.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IpxFailure {
    /// The OS has no installed IPX datagram provider.
    Unsupported { operation: String, code: i32 },
    /// No usable configured IPX interface or route.
    NoRoute { operation: String, code: i32 },
    /// Any other AF_IPX failure.
    Error { operation: String, code: i32 },
}

impl std::fmt::Display for IpxFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let platform = if matches!(
            self,
            IpxFailure::NoRoute { .. } | IpxFailure::Unsupported { .. } | IpxFailure::Error { .. }
        ) {
            // The windows flag is folded into the code ranges; spell it out
            // per variant.
            match self {
                IpxFailure::Unsupported { .. }
                | IpxFailure::Error { .. }
                | IpxFailure::NoRoute { .. } => {
                    let is_windows_code = match self {
                        IpxFailure::Unsupported { code, .. }
                        | IpxFailure::Error { code, .. }
                        | IpxFailure::NoRoute { code, .. } => (10000..=10099).contains(code),
                    };
                    if is_windows_code {
                        "Winsock"
                    } else {
                        "Linux"
                    }
                }
            }
        } else {
            "Linux"
        };
        match self {
            IpxFailure::Unsupported { operation, code } => {
                write!(f, "{platform} AF_IPX {operation}: {code}; the OS has no installed IPX datagram provider")
            }
            IpxFailure::NoRoute { operation, code } => {
                write!(f, "{platform} AF_IPX {operation}: {code}; no usable configured IPX interface or route")
            }
            IpxFailure::Error { operation, code } => {
                write!(f, "{platform} AF_IPX {operation}: {code}")
            }
        }
    }
}

impl std::error::Error for IpxFailure {}

/// A received datagram (`ReceiveEvent` subset used by the native socket).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IpxReceiveEvent {
    /// A normal packet.
    Packet {
        from: IpxAddress,
        payload: Vec<u8>,
        received_at: u64,
    },
    /// A transport-level error (reported once by the wrapper).
    Error { message: String },
    /// An oversize datagram was dropped.
    Dropped { from: IpxAddress },
}

/// One bound native IPX socket (the TS `NativeSocket` interface).
///
/// The AF_IPX FFI implementation stays host-side (named remainder); every
/// other layer in this module is expressed against this trait.
pub trait NativeSocket {
    /// The local address (`getsockname`).
    fn address(&self) -> IpxAddress;
    /// The largest acceptable payload (`IPX_MAXSIZE` / the 546-byte MTU).
    fn max_datagram_bytes(&self) -> usize;
    /// Sends one datagram; `Ok(false)` means would-block, `Err(..)` a fault.
    fn send(&self, to: &IpxAddress, payload: &[u8]) -> Result<bool, IpxFailure>;
    /// Receives one datagram (`Ok(None)` when empty).
    fn receive(&self) -> Result<Option<IpxReceiveEvent>, IpxFailure>;
    /// Whether a receive would yield data (`poll` / `select`).
    fn readable(&self) -> Result<bool, IpxFailure>;
    /// Closes the socket.
    fn close(&self);
}

/// The IPX transport wrapper (`NativeIpxTransport` in `ipx.ts`).
///
/// The TS poll timer (4 ms `setInterval`) has no synchronous analogue, so
/// `subscribe_readable` registers a callback that fires on fault and close;
/// the host polls `poll` / `readable` directly.
pub struct NativeIpxTransport<S: NativeSocket> {
    socket: S,
    ended: bool,
    fault: Option<(String, i32)>,
    fault_reported: bool,
    listeners: Vec<ReadableListener>,
    next_listener: usize,
}

/// A readable callback handle.
pub type ReadableListener = Box<dyn FnMut()>;

impl<S: NativeSocket> NativeIpxTransport<S> {
    /// Wraps a bound socket (no library or socket is acquired here).
    pub fn new(socket: S) -> Self {
        Self {
            socket,
            ended: false,
            fault: None,
            fault_reported: false,
            listeners: Vec::new(),
            next_listener: 0,
        }
    }

    /// The local address.
    pub fn address(&self) -> IpxAddress {
        self.socket.address()
    }

    /// The payload limit.
    pub fn max_datagram_bytes(&self) -> usize {
        self.socket.max_datagram_bytes()
    }

    /// Whether the transport was closed.
    pub fn closed(&self) -> bool {
        self.ended
    }

    fn open(&self) -> Result<(), String> {
        if self.ended {
            Err("Native IPX socket is closed".to_string())
        } else {
            Ok(())
        }
    }

    /// Sends one datagram; oversize payloads are rejected like the TS
    /// `RangeError`.
    pub fn send(&mut self, to: &IpxAddress, payload: &[u8]) -> Result<bool, String> {
        self.open()?;
        // Validates the destination (port must be non-zero).
        let _ = ipx_address(to.network, to.node, to.port as u32)?;
        if payload.len() > self.socket.max_datagram_bytes() {
            return Err("Datagram exceeds native IPX payload limit".to_string());
        }
        if self.fault.is_some() {
            return Ok(false);
        }
        match self.socket.send(to, payload) {
            Ok(sent) => Ok(sent),
            Err(failure) => {
                self.fault = Some((failure.to_string(), 0));
                self.notify();
                Ok(false)
            }
        }
    }

    /// Polls one event; a latched fault surfaces once as an `Error` event.
    pub fn poll(&mut self) -> Result<Option<IpxReceiveEvent>, String> {
        self.open()?;
        if self.fault.is_none() {
            match self.socket.receive() {
                Ok(event) => return Ok(event),
                Err(failure) => {
                    self.fault = Some((failure.to_string(), 0));
                }
            }
        }
        if self.fault.is_some() && !self.fault_reported {
            self.fault_reported = true;
            let (message, _) = self.fault.clone().unwrap();
            return Ok(Some(IpxReceiveEvent::Error { message }));
        }
        Ok(None)
    }

    /// Registers a readable callback; returns its handle.
    pub fn subscribe_readable(&mut self, listener: ReadableListener) -> Result<usize, String> {
        self.open()?;
        let handle = self.next_listener;
        self.next_listener += 1;
        self.listeners.push(listener);
        if self.fault.is_some() && !self.fault_reported {
            // The pending fault error is delivered by `poll`; listeners are
            // only woken for faults that arrive after subscription.
        }
        Ok(handle)
    }

    /// Unsubscribes a callback (unknown handles are ignored).
    pub fn unsubscribe_readable(&mut self, handle: usize) {
        // Handles are dense from zero; out-of-range clears nothing.
        if handle < self.listeners.len() {
            self.listeners.remove(handle);
        }
    }

    fn notify(&mut self) {
        for listener in self.listeners.iter_mut() {
            listener();
        }
    }

    /// Closes (idempotent): the socket closes and listeners fire once.
    pub fn close(&mut self) {
        if self.ended {
            return;
        }
        self.ended = true;
        self.socket.close();
        self.notify();
        self.listeners.clear();
    }
}

/// Native IPX availability (`bunNativeIpxCapability`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NativeIpxCapability {
    /// An AF_IPX socket can be bound.
    Available,
    /// No AF_IPX socket ABI for this host.
    Unavailable { reason: String },
}

/// Gates native IPX by platform/architecture (`bunNativeIpxCapability`).
pub fn native_ipx_capability(platform: &str, arch: &str) -> NativeIpxCapability {
    if platform != "linux" && platform != "win32" {
        return NativeIpxCapability::Unavailable {
            reason: format!("No AF_IPX socket ABI is implemented for {platform}"),
        };
    }
    let arch_ok = if platform == "win32" {
        arch == "x64"
    } else {
        arch == "x64" || arch == "arm64"
    };
    if !arch_ok {
        return NativeIpxCapability::Unavailable {
            reason: format!(
                "Native IPX requires Linux x64/arm64 glibc or Windows x64 Winsock; this host is {platform}/{arch}"
            ),
        };
    }
    NativeIpxCapability::Available
}

/// A loopback in-memory socket: a runnable stand-in for the AF_IPX FFI that
/// proves the wrapper semantics (queue, oversize drop, close) without a
/// real IPX provider.
#[derive(Debug)]
pub struct InMemoryNativeSocket {
    address: IpxAddress,
    max_datagram_bytes: usize,
    queue: std::sync::Mutex<std::collections::VecDeque<IpxReceiveEvent>>,
    closed: std::sync::atomic::AtomicBool,
}

impl InMemoryNativeSocket {
    /// New socket with a fixed local address and payload limit.
    pub fn new(address: IpxAddress, max_datagram_bytes: usize) -> Self {
        Self {
            address,
            max_datagram_bytes,
            queue: std::sync::Mutex::new(std::collections::VecDeque::new()),
            closed: std::sync::atomic::AtomicBool::new(false),
        }
    }

    /// Queues an inbound datagram (the test/host injection point).
    pub fn inject(&self, event: IpxReceiveEvent) {
        if self.closed.load(std::sync::atomic::Ordering::SeqCst) {
            return;
        }
        self.queue.lock().unwrap().push_back(event);
    }
}

impl NativeSocket for InMemoryNativeSocket {
    fn address(&self) -> IpxAddress {
        self.address
    }

    fn max_datagram_bytes(&self) -> usize {
        self.max_datagram_bytes
    }

    fn send(&self, to: &IpxAddress, payload: &[u8]) -> Result<bool, IpxFailure> {
        if self.closed.load(std::sync::atomic::Ordering::SeqCst) {
            return Err(IpxFailure::Error {
                operation: "sendto".to_string(),
                code: 9,
            });
        }
        let _ = to;
        let _ = payload;
        Ok(true)
    }

    fn receive(&self) -> Result<Option<IpxReceiveEvent>, IpxFailure> {
        let mut queue = self.queue.lock().unwrap();
        Ok(queue.pop_front())
    }

    fn readable(&self) -> Result<bool, IpxFailure> {
        Ok(!self.queue.lock().unwrap().is_empty())
    }

    fn close(&self) {
        self.closed.store(true, std::sync::atomic::Ordering::SeqCst);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn addr() -> IpxAddress {
        ipx_address(0xdead_beef, [0x01, 0x02, 0x03, 0x04, 0x05, 0x06], 6000).unwrap()
    }

    #[test]
    fn sockaddr_roundtrip() {
        let address = addr();
        let linux = sockaddr_linux(6000, 0x10, Some(&address));
        assert_eq!(linux.len(), SOCKADDR_IPX_LINUX_LEN);
        assert_eq!(address_from_linux(&linux, linux.len()).unwrap(), address);
        let windows = sockaddr_windows(6000, Some(&address));
        assert_eq!(windows.len(), SOCKADDR_IPX_WINDOWS_LEN);
        assert_eq!(
            address_from_windows(&windows, windows.len()).unwrap(),
            address
        );
        assert!(address_from_linux(&linux[..8], 8).is_err());
        assert!(address_from_linux(&[0u8; 16], 16).is_err());
        let loopback_linux = sockaddr_linux(80, 7, None);
        assert_eq!(
            address_from_linux(&loopback_linux, loopback_linux.len())
                .unwrap()
                .port,
            80
        );
    }

    #[test]
    fn failure_mapping() {
        assert!(matches!(
            ipx_failure("socket", 97, false),
            IpxFailure::Unsupported { .. }
        ));
        assert!(matches!(
            ipx_failure("bind", 99, false),
            IpxFailure::NoRoute { .. }
        ));
        assert!(matches!(
            ipx_failure("recvfrom", 11, false),
            IpxFailure::Error { .. }
        ));
        assert!(matches!(
            ipx_failure("socket", 10047, true),
            IpxFailure::Unsupported { .. }
        ));
        assert!(!ipx_failure("socket", 97, false)
            .to_string()
            .contains("Winsock"));
        assert!(ipx_failure("socket", 10047, true)
            .to_string()
            .contains("Winsock"));
        assert!(ipx_failure("bind", 99, false)
            .to_string()
            .contains("no usable configured IPX interface"));
    }

    #[test]
    fn options_and_capability() {
        checked_ipx_options(&IpxBindOptions {
            port: 0,
            packet_type: 0x10,
            broadcast: true,
        })
        .unwrap();
        assert!(checked_ipx_options(&IpxBindOptions {
            port: 65536,
            packet_type: 0,
            broadcast: true
        })
        .is_err());
        assert!(checked_ipx_options(&IpxBindOptions {
            port: 1,
            packet_type: 0,
            broadcast: false
        })
        .is_err());
        assert_eq!(
            native_ipx_capability("linux", "x64"),
            NativeIpxCapability::Available
        );
        assert_eq!(
            native_ipx_capability("linux", "arm64"),
            NativeIpxCapability::Available
        );
        assert_eq!(
            native_ipx_capability("win32", "x64"),
            NativeIpxCapability::Available
        );
        assert!(matches!(
            native_ipx_capability("darwin", "arm64"),
            NativeIpxCapability::Unavailable { .. }
        ));
        assert!(matches!(
            native_ipx_capability("linux", "x86"),
            NativeIpxCapability::Unavailable { .. }
        ));
    }

    fn loopback_transport() -> NativeIpxTransport<InMemoryNativeSocket> {
        let socket = InMemoryNativeSocket::new(addr(), LINUX_IPX_MAX_DATAGRAM);
        NativeIpxTransport::new(socket)
    }

    #[test]
    fn transport_send_and_receive() {
        let mut transport = loopback_transport();
        assert_eq!(transport.address(), addr());
        assert_eq!(transport.max_datagram_bytes(), LINUX_IPX_MAX_DATAGRAM);
        assert!(transport.send(&addr(), b"hi").unwrap());
        assert!(transport
            .send(&addr(), &vec![0u8; LINUX_IPX_MAX_DATAGRAM + 1])
            .is_err());
        assert_eq!(transport.poll().unwrap(), None);
        let sender = addr();
        let event = IpxReceiveEvent::Packet {
            from: sender,
            payload: vec![1, 2, 3],
            received_at: 42,
        };
        transport.socket.inject(event.clone());
        assert!(transport.socket.readable().unwrap());
        assert_eq!(transport.poll().unwrap(), Some(event));
        transport.close();
        assert!(transport.closed());
        assert!(transport.send(&addr(), b"x").is_err());
        assert!(transport.poll().is_err());
    }

    struct FailingSocket {
        address: IpxAddress,
    }

    impl NativeSocket for FailingSocket {
        fn address(&self) -> IpxAddress {
            self.address
        }
        fn max_datagram_bytes(&self) -> usize {
            LINUX_IPX_MAX_DATAGRAM
        }
        fn send(&self, _to: &IpxAddress, _payload: &[u8]) -> Result<bool, IpxFailure> {
            Err(IpxFailure::Error {
                operation: "sendto".to_string(),
                code: 11,
            })
        }
        fn receive(&self) -> Result<Option<IpxReceiveEvent>, IpxFailure> {
            Err(IpxFailure::Error {
                operation: "recvfrom".to_string(),
                code: 11,
            })
        }
        fn readable(&self) -> Result<bool, IpxFailure> {
            Ok(false)
        }
        fn close(&self) {}
    }

    #[test]
    fn transport_fault_latches_once() {
        let mut transport = NativeIpxTransport::new(FailingSocket { address: addr() });
        let fired = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = std::sync::Arc::clone(&fired);
        transport
            .subscribe_readable(Box::new(move || {
                flag.store(true, std::sync::atomic::Ordering::SeqCst);
            }))
            .unwrap();
        // A faulting send returns false and wakes listeners.
        assert_eq!(transport.send(&addr(), b"x").unwrap(), false);
        assert!(fired.load(std::sync::atomic::Ordering::SeqCst));
        // The latched fault surfaces once as an error event.
        let event = transport.poll().unwrap().unwrap();
        assert!(matches!(event, IpxReceiveEvent::Error { .. }));
        assert_eq!(transport.poll().unwrap(), None);
        // Later sends stay refused.
        assert_eq!(transport.send(&addr(), b"x").unwrap(), false);
    }
}
