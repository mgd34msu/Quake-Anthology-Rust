// SPDX-License-Identifier: GPL-2.0-or-later
//! Native IPX socket host.
//! Ports of `src/platform/ipx.ts` (`NativeIpxTransport` wrapper and
//! `bunNativeIpxCapability` gating) and `src/platform/ipx-native.ts`
//! (`bindNativeIpxSocket` option checks, AF_IPX address layouts, failure
//! mapping, and the `linuxSocket` / `windowsSocket` bind and datagram
//! logic) onto `std::net`-free local types.
//!
//! This crate cannot depend on `quake-network` (the dependency arrow runs
//! network -> core, never platform -> network), so the IPX address and
//! packet kernels it wraps are reproduced here as small self-contained
//! functions that mirror `endpoint::ipx_address` / `port_number` and the
//! `common_kernels` 30-byte header codec field-for-field. The AF_IPX FFI
//! stays behind the host seams: [`NativeSocket`] is the TS
//! `NativeSocket` interface the bind functions return, and
//! [`LinuxIpxHost`] / [`WindowsIpxHost`] forward each `dlopen` symbol
//! of `ipx-native.ts` (`socket`/`bind`/`sendto`/`recvfrom`/…) to a
//! production host that owns the `libc.so.6` / `ws2_32.dll` handle.
//! [`InMemoryNativeSocket`] is the runnable in-tree stand-in used by the
//! transport tests.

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
    if !(1..=65535).contains(&port) {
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
    if !options.broadcast {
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
        matches!(code, 10049..=10051)
    } else {
        matches!(code, 99..=101)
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
    /// A non-syscall `new Error(message)` fault (partial datagrams,
    /// poll descriptor/device errors, truncated or wrong-family
    /// addresses, invalid `IPX_MAXSIZE`, option violations, or the
    /// null-`__errno_location` message). Displays verbatim.
    Message(String),
    /// `UnsupportedTransportError("ipx-native", ..)` with the detail
    /// text; displays as `ipx-native: <detail>`.
    UnsupportedTransport(String),
    /// Windows `close` cleanup aggregate (`AggregateError` in TS
    /// `windowsSocket` `close`): every `closesocket` / `WSACleanup`
    /// failure. Displays as `Native IPX socket cleanup failed`.
    Aggregate { errors: Vec<IpxFailure> },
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
                        IpxFailure::Message(_)
                        | IpxFailure::UnsupportedTransport(_)
                        | IpxFailure::Aggregate { .. } => false,
                    };
                    if is_windows_code {
                        "Winsock"
                    } else {
                        "Linux"
                    }
                }
                IpxFailure::Message(_)
                | IpxFailure::UnsupportedTransport(_)
                | IpxFailure::Aggregate { .. } => "Linux",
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
            IpxFailure::Message(message) => write!(f, "{message}"),
            IpxFailure::UnsupportedTransport(detail) => {
                write!(f, "ipx-native: {detail}")
            }
            IpxFailure::Aggregate { .. } => {
                write!(f, "Native IPX socket cleanup failed")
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
    /// Closes the socket (best-effort, infallible).
    fn close(&self);
    /// Fallible close (`close()` in `ipx-native.ts` throws on failure):
    /// like [`close`](Self::close) but reports the failure. The default
    /// implementation assumes an infallible socket and always succeeds;
    /// host-bound sockets override it with the real `close` /
    /// `closesocket` error mapping (`EINTR` ignored on Linux, every
    /// `closesocket` / `WSACleanup` failure aggregated on Windows).
    fn close_checked(&self) -> Result<(), IpxFailure> {
        self.close();
        Ok(())
    }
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
            drop(self.listeners.remove(handle));
        }
    }

    fn notify(&mut self) {
        for listener in self.listeners.iter_mut() {
            listener();
        }
    }

    /// Fallible close (idempotent): the socket closes and listeners fire
    /// once; the socket's `close()` error is reported like the TS
    /// `NativeSocket::close()` throw.
    pub fn close_checked(&mut self) -> Result<(), String> {
        if self.ended {
            return Ok(());
        }
        self.ended = true;
        let result = self.socket.close_checked().map_err(|e| e.to_string());
        self.notify();
        self.listeners.clear();
        result
    }

    /// Closes (idempotent): the socket closes and listeners fire once,
    /// discarding any `close` failure. Prefer
    /// [`close_checked`](Self::close_checked) to observe it.
    pub fn close(&mut self) {
        let _ = self.close_checked();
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

/// Linux `SOCK_DGRAM` (also the Winsock `SOCK_DGRAM` type).
pub const SOCK_DGRAM: i32 = 2;
/// Linux `SOCK_NONBLOCK`.
pub const SOCK_NONBLOCK_LINUX: i32 = 0x800;
/// Linux `SOCK_CLOEXEC`.
pub const SOCK_CLOEXEC_LINUX: i32 = 0x80000;
/// Linux `SOL_SOCKET`.
pub const SOL_SOCKET_LINUX: i32 = 1;
/// Linux `SO_BROADCAST` option name.
pub const SO_BROADCAST_LINUX: i32 = 6;
/// Linux `SOL_IPX`.
pub const SOL_IPX: i32 = 256;
/// Linux `IPX_TYPE` option name.
pub const IPX_TYPE_OPT: i32 = 1;
/// Linux `MSG_CONFIRM` send flag.
pub const MSG_CONFIRM: i32 = 0x4000;
/// Linux `poll` event flags (`POLLIN` / `POLLERR` / `POLLHUP` /
/// `POLLNVAL`).
pub const POLLIN: u16 = 1;
/// Linux `POLLERR`.
pub const POLLERR: u16 = 0x08;
/// Linux `POLLHUP`.
pub const POLLHUP: u16 = 0x10;
/// Linux `POLLNVAL`.
pub const POLLNVAL: u16 = 0x20;
/// Linux `EAGAIN` errno.
pub const EAGAIN: i32 = 11;
/// Linux `EINTR` errno.
pub const EINTR: i32 = 4;
/// Linux `ENOBUFS` errno (`sendto` would-block).
pub const ENOBUFS_LINUX: i32 = 105;
/// Receive buffer width in both `linuxSocket` and `windowsSocket`.
pub const IPX_RECEIVE_BUFFER_LEN: usize = 65535;
/// Winsock required version (`WSAStartup(0x0202, ..)`).
pub const WINSOCK_VERSION_22: u16 = 0x0202;
/// Winsock IPX protocol (the socket protocol and the `IPX_PTYPE` /
/// `IPX_MAXSIZE` level).
pub const IPX_PROTOCOL: i32 = 1000;
/// Winsock `FIONBIO` command.
pub const FIONBIO: u32 = 0x8004667e;
/// Winsock `SOL_SOCKET` level.
pub const SOL_SOCKET_WINDOWS: i32 = 0xffff;
/// Winsock `SO_BROADCAST` option name.
pub const SO_BROADCAST_WINDOWS: i32 = 0x20;
/// Winsock `IPX_PTYPE` option name.
pub const IPX_PTYPE_OPT: i32 = 0x4000;
/// Winsock `IPX_MAXSIZE` option name.
pub const IPX_MAXSIZE_OPT: i32 = 0x4006;
/// Winsock `INVALID_SOCKET` sentinel.
pub const INVALID_SOCKET: u64 = u64::MAX;
/// Winsock `WSAEWOULDBLOCK`.
pub const WSAEWOULDBLOCK: i32 = 10035;
/// Winsock `WSAEINTR`.
pub const WSAEINTR: i32 = 10004;
/// Winsock `WSAENOBUFS` (`sendto` would-block).
pub const WSAENOBUFS: i32 = 10055;
/// Smallest valid Winsock `IPX_MAXSIZE`.
pub const WINDOWS_IPX_MIN_DATAGRAM: u32 = 1;
/// Largest valid Winsock `IPX_MAXSIZE`.
pub const WINDOWS_IPX_MAX_DATAGRAM: u32 = 65_505;

fn message_fault(message: String) -> IpxFailure {
    IpxFailure::Message(message)
}

fn linux_host_error<H: LinuxIpxHost>(host: &mut H, operation: &str) -> IpxFailure {
    match host.errno() {
        Some(code) => ipx_failure(operation, code, false),
        None => message_fault("libc returned no errno storage".to_string()),
    }
}

fn windows_host_error<W: WindowsIpxHost>(host: &mut W, operation: &str) -> IpxFailure {
    ipx_failure(operation, host.wsa_get_last_error(), true)
}

fn cleanup_linux_host<H: LinuxIpxHost>(host: &mut H, fd: i32) {
    if fd >= 0 {
        host.close(fd);
    }
}

fn cleanup_windows_host<W: WindowsIpxHost>(host: &mut W, socket: u64, initialized: bool) {
    if socket != INVALID_SOCKET {
        host.closesocket(socket);
    }
    if initialized {
        host.wsa_cleanup();
    }
}

/// Host seam for the `dlopen("libc.so.6")` calls of `linuxSocket` in
/// `ipx-native.ts`. A production host loads `libc.so.6` and forwards
/// each method to the symbol of the same name; the host owns the library
/// handle for the socket lifetime, and dropping the host closes the
/// library (like `library.close()`). Buffer marshaling is host-side,
/// while all TS-side logic stays here: the sockaddr layout
/// ([`sockaddr_linux`] / [`address_from_linux`]), `failure` mapping
/// ([`ipx_failure`]), would-block codes, partial-datagram and
/// poll-event checks.
pub trait LinuxIpxHost {
    /// `socket(domain, socket_type, protocol)`.
    fn socket(&mut self, domain: i32, socket_type: i32, protocol: i32) -> i32;
    /// `close(fd)`.
    fn close(&mut self, fd: i32) -> i32;
    /// `bind(fd, &sockaddr, 16)`.
    fn bind(&mut self, fd: i32, address: &[u8; SOCKADDR_IPX_LINUX_LEN]) -> i32;
    /// `getsockname(fd, buf, &len)` as `(result, length)`.
    fn getsockname(&mut self, fd: i32, address: &mut [u8; SOCKADDR_IPX_LINUX_LEN]) -> (i32, u32);
    /// `setsockopt(fd, level, opt_name, &u32[value], 4)`.
    fn setsockopt(&mut self, fd: i32, level: i32, opt_name: i32, value: i32) -> i32;
    /// `sendto(fd, payload, len, flags, &target, 16)` as the byte
    /// count (or a negative value).
    fn sendto(
        &mut self,
        fd: i32,
        payload: &[u8],
        flags: i32,
        target: &[u8; SOCKADDR_IPX_LINUX_LEN],
    ) -> i64;
    /// `recvfrom(fd, buf, len, 0, from, &from_len)` as
    /// `(size, from_len)`, filling both buffers.
    fn recvfrom(
        &mut self,
        fd: i32,
        payload: &mut [u8],
        from: &mut [u8; SOCKADDR_IPX_LINUX_LEN],
    ) -> (i64, u32);
    /// `poll(&pollfd{fd, POLLIN, 0}, 1, 0)` as `(result, events)`.
    fn poll(&mut self, fd: i32) -> (i32, u16);
    /// `__errno_location()` dereferenced (`None` for a null pointer).
    fn errno(&mut self) -> Option<i32>;
    /// `performance.now()` truncated to whole milliseconds.
    fn now_millis(&mut self) -> u64;
}

/// The `linuxSocket` return value (the TS `NativeSocket`) bound
/// against a [`LinuxIpxHost`] implementation.
pub struct LinuxNativeSocket<H: LinuxIpxHost> {
    host: std::sync::Mutex<H>,
    fd: i32,
    address: IpxAddress,
    packet_type: u8,
    closed: std::sync::atomic::AtomicBool,
}

impl<H: LinuxIpxHost> Drop for LinuxNativeSocket<H> {
    fn drop(&mut self) {
        self.close();
    }
}

impl<H: LinuxIpxHost> NativeSocket for LinuxNativeSocket<H> {
    fn address(&self) -> IpxAddress {
        self.address
    }

    fn max_datagram_bytes(&self) -> usize {
        LINUX_IPX_MAX_DATAGRAM
    }

    fn send(&self, to: &IpxAddress, payload: &[u8]) -> Result<bool, IpxFailure> {
        let fd = self.fd;
        let packet_type = self.packet_type;
        let target = sockaddr_linux(to.port, packet_type, Some(to));
        let mut host = self
            .host
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if self.closed.load(std::sync::atomic::Ordering::Acquire) {
            return Err(message_fault("Linux IPX socket is closed".to_string()));
        }
        let sent = host.sendto(fd, payload, MSG_CONFIRM, &target);
        if sent < 0 {
            match host.errno() {
                Some(code) if code == EAGAIN || code == EINTR || code == ENOBUFS_LINUX => Ok(false),
                Some(code) => Err(ipx_failure("sendto", code, false)),
                None => Err(message_fault("libc returned no errno storage".to_string())),
            }
        } else if sent as usize != payload.len() {
            Err(message_fault(
                "Linux IPX sent a partial datagram".to_string(),
            ))
        } else {
            Ok(true)
        }
    }

    fn receive(&self) -> Result<Option<IpxReceiveEvent>, IpxFailure> {
        let fd = self.fd;
        let mut buffer = vec![0u8; IPX_RECEIVE_BUFFER_LEN];
        let mut from = [0u8; SOCKADDR_IPX_LINUX_LEN];
        let mut host = self
            .host
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if self.closed.load(std::sync::atomic::Ordering::Acquire) {
            return Err(message_fault("Linux IPX socket is closed".to_string()));
        }
        let (size, raw_len) = host.recvfrom(fd, &mut buffer, &mut from);
        if size < 0 {
            return match host.errno() {
                Some(code) if code == EAGAIN || code == EINTR => Ok(None),
                Some(code) => Err(ipx_failure("recvfrom", code, false)),
                None => Err(message_fault("libc returned no errno storage".to_string())),
            };
        }
        let sender = address_from_linux(&from, raw_len as usize).map_err(message_fault)?;
        if size > (LINUX_IPX_MAX_DATAGRAM as i64) {
            return Ok(Some(IpxReceiveEvent::Dropped { from: sender }));
        }
        let count = (size as usize).min(buffer.len());
        Ok(Some(IpxReceiveEvent::Packet {
            from: sender,
            payload: buffer[..count].to_vec(),
            received_at: host.now_millis(),
        }))
    }

    fn readable(&self) -> Result<bool, IpxFailure> {
        let fd = self.fd;
        let mut host = self
            .host
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if self.closed.load(std::sync::atomic::Ordering::Acquire) {
            return Err(message_fault("Linux IPX socket is closed".to_string()));
        }
        let (result, events) = host.poll(fd);
        if result < 0 {
            return match host.errno() {
                Some(code) if code == EINTR => Ok(false),
                Some(code) => Err(ipx_failure("poll", code, false)),
                None => Err(message_fault("libc returned no errno storage".to_string())),
            };
        }
        if (events & POLLNVAL) != 0 {
            return Err(message_fault("Linux IPX descriptor is invalid".to_string()));
        }
        if (events & (POLLERR | POLLHUP)) != 0 {
            return Err(message_fault(
                "Linux IPX socket reported a device error or hangup".to_string(),
            ));
        }
        Ok(result > 0 && (events & POLLIN) != 0)
    }

    fn close_checked(&self) -> Result<(), IpxFailure> {
        let mut host = self
            .host
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if self.closed.swap(true, std::sync::atomic::Ordering::SeqCst) {
            return Ok(());
        }
        let fd = self.fd;
        if host.close(fd) < 0 {
            return match host.errno() {
                Some(code) if code == EINTR => Ok(()),
                Some(code) => Err(ipx_failure("close", code, false)),
                None => Err(message_fault("libc returned no errno storage".to_string())),
            };
        }
        Ok(())
    }

    fn close(&self) {
        let _ = self.close_checked();
    }
}

/// `linuxSocket` (`bindNativeIpxSocket` on Linux): binds an AF_IPX
/// datagram socket through `host`, mirroring the TS call order and the
/// close-and-rethrow cleanup of the TS try/catch. The host moves into
/// the returned socket on success; on failure its `close` runs
/// best-effort and the host is dropped (which closes the library).
pub fn bind_linux_native_ipx_socket<H: LinuxIpxHost>(
    host: H,
    options: &IpxBindOptions,
) -> Result<LinuxNativeSocket<H>, IpxFailure> {
    checked_ipx_options(options).map_err(message_fault)?;
    let mut host = host;
    let fd = host.socket(
        AF_IPX_LINUX as i32,
        SOCK_DGRAM | SOCK_NONBLOCK_LINUX | SOCK_CLOEXEC_LINUX,
        0,
    );
    if fd < 0 {
        return Err(linux_host_error(&mut host, "socket"));
    }
    if host.setsockopt(fd, SOL_SOCKET_LINUX, SO_BROADCAST_LINUX, 1) < 0 {
        let error = linux_host_error(&mut host, "SO_BROADCAST");
        cleanup_linux_host(&mut host, fd);
        return Err(error);
    }
    if host.setsockopt(fd, SOL_IPX, IPX_TYPE_OPT, options.packet_type as i32) < 0 {
        let error = linux_host_error(&mut host, "IPX_TYPE");
        cleanup_linux_host(&mut host, fd);
        return Err(error);
    }
    let mut local = sockaddr_linux(options.port as u16, options.packet_type, None);
    if host.bind(fd, &local) < 0 {
        let error = linux_host_error(&mut host, "bind");
        cleanup_linux_host(&mut host, fd);
        return Err(error);
    }
    let (result, raw_len) = host.getsockname(fd, &mut local);
    if result < 0 {
        let error = linux_host_error(&mut host, "getsockname");
        cleanup_linux_host(&mut host, fd);
        return Err(error);
    }
    let address = match address_from_linux(&local, raw_len as usize) {
        Ok(address) => address,
        Err(message) => {
            cleanup_linux_host(&mut host, fd);
            return Err(message_fault(message));
        }
    };
    Ok(LinuxNativeSocket {
        host: std::sync::Mutex::new(host),
        fd,
        address,
        packet_type: options.packet_type,
        closed: std::sync::atomic::AtomicBool::new(false),
    })
}

/// Host seam for the `dlopen("ws2_32.dll")` calls of `windowsSocket`
/// in `ipx-native.ts`. A production host loads `ws2_32.dll` and
/// forwards each method to the symbol of the same name; the host owns
/// the library handle for the socket lifetime, and dropping the host
/// closes the library (like `library.close()`). Buffer marshaling is
/// host-side, while all TS-side logic stays here: the sockaddr layout
/// ([`sockaddr_windows`] / [`address_from_windows`]), `failure`
/// mapping ([`ipx_failure`]), would-block codes, partial-datagram
/// checks, and the `IPX_MAXSIZE` validation.
pub trait WindowsIpxHost {
    /// `WSAStartup(version, &WSADATA)` as `(result, reported
    /// version)`.
    fn wsa_startup(&mut self, version: u16) -> (i32, u16);
    /// `WSACleanup()`.
    fn wsa_cleanup(&mut self) -> i32;
    /// `WSAGetLastError()`.
    fn wsa_get_last_error(&mut self) -> i32;
    /// `socket(domain, socket_type, protocol)` (`INVALID_SOCKET` for
    /// a failed socket).
    fn socket(&mut self, domain: i32, socket_type: i32, protocol: i32) -> u64;
    /// `closesocket(socket)`.
    fn closesocket(&mut self, socket: u64) -> i32;
    /// `ioctlsocket(socket, FIONBIO, &u32[argument])`.
    fn ioctlsocket(&mut self, socket: u64, command: u32, argument: u32) -> i32;
    /// `bind(socket, &sockaddr, 14)`.
    fn bind(&mut self, socket: u64, address: &[u8; SOCKADDR_IPX_WINDOWS_LEN]) -> i32;
    /// `getsockname(socket, buf, &len)` as `(result, length)`.
    fn getsockname(
        &mut self,
        socket: u64,
        address: &mut [u8; SOCKADDR_IPX_WINDOWS_LEN],
    ) -> (i32, i32);
    /// `setsockopt(socket, level, opt_name, &u32[value], 4)`.
    fn setsockopt(&mut self, socket: u64, level: i32, opt_name: i32, value: i32) -> i32;
    /// `getsockopt(socket, level, opt_name, &out, &optlen)` as
    /// `(result, out, optlen)`.
    fn getsockopt(&mut self, socket: u64, level: i32, opt_name: i32) -> (i32, [u8; 4], i32);
    /// `sendto(socket, payload, len, flags, &target, 14)` as the byte
    /// count (or `-1`).
    fn sendto(
        &mut self,
        socket: u64,
        payload: &[u8],
        flags: i32,
        target: &[u8; SOCKADDR_IPX_WINDOWS_LEN],
    ) -> i32;
    /// `recvfrom(socket, buf, len, 0, from, &from_len)` as
    /// `(size, from_len)`, filling both buffers.
    fn recvfrom(
        &mut self,
        socket: u64,
        payload: &mut [u8],
        from: &mut [u8; SOCKADDR_IPX_WINDOWS_LEN],
    ) -> (i32, i32);
    /// `select(0, &fd_set{socket}, NULL, NULL, &zero timeval)` as the
    /// result count (or `-1`).
    fn select_readable(&mut self, socket: u64) -> i32;
    /// `performance.now()` truncated to whole milliseconds.
    fn now_millis(&mut self) -> u64;
}

/// The `windowsSocket` return value (the TS `NativeSocket`) bound
/// against a [`WindowsIpxHost`] implementation.
pub struct WindowsNativeSocket<H: WindowsIpxHost> {
    host: std::sync::Mutex<H>,
    socket: u64,
    address: IpxAddress,
    max_datagram_bytes: usize,
    closed: std::sync::atomic::AtomicBool,
}

impl<H: WindowsIpxHost> NativeSocket for WindowsNativeSocket<H> {
    fn address(&self) -> IpxAddress {
        self.address
    }

    fn max_datagram_bytes(&self) -> usize {
        self.max_datagram_bytes
    }

    fn send(&self, to: &IpxAddress, payload: &[u8]) -> Result<bool, IpxFailure> {
        let socket = self.socket;
        let target = sockaddr_windows(to.port, Some(to));
        let mut host = self.host.lock().unwrap();
        let sent = host.sendto(socket, payload, 0, &target);
        if sent == -1 {
            let code = host.wsa_get_last_error();
            if code == WSAEWOULDBLOCK || code == WSAEINTR || code == WSAENOBUFS {
                return Ok(false);
            }
            return Err(ipx_failure("sendto", code, true));
        }
        if sent as usize != payload.len() {
            return Err(message_fault(
                "Winsock IPX sent a partial datagram".to_string(),
            ));
        }
        Ok(true)
    }

    fn receive(&self) -> Result<Option<IpxReceiveEvent>, IpxFailure> {
        let socket = self.socket;
        let mut buffer = vec![0u8; IPX_RECEIVE_BUFFER_LEN];
        let mut from = [0u8; SOCKADDR_IPX_WINDOWS_LEN];
        let mut host = self.host.lock().unwrap();
        let (size, raw_len) = host.recvfrom(socket, &mut buffer, &mut from);
        if size == -1 {
            let code = host.wsa_get_last_error();
            if code == WSAEWOULDBLOCK || code == WSAEINTR {
                return Ok(None);
            }
            return Err(ipx_failure("recvfrom", code, true));
        }
        let sender = address_from_windows(&from, raw_len.max(0) as usize).map_err(message_fault)?;
        if size > (self.max_datagram_bytes as i32) {
            return Ok(Some(IpxReceiveEvent::Dropped { from: sender }));
        }
        let count = ((size.max(0)) as usize).min(buffer.len());
        Ok(Some(IpxReceiveEvent::Packet {
            from: sender,
            payload: buffer[..count].to_vec(),
            received_at: host.now_millis(),
        }))
    }

    fn readable(&self) -> Result<bool, IpxFailure> {
        let socket = self.socket;
        let mut host = self.host.lock().unwrap();
        let result = host.select_readable(socket);
        if result == -1 {
            let code = host.wsa_get_last_error();
            if code == WSAEINTR {
                return Ok(false);
            }
            return Err(ipx_failure("select", code, true));
        }
        Ok(result > 0)
    }

    fn close_checked(&self) -> Result<(), IpxFailure> {
        if self.closed.swap(true, std::sync::atomic::Ordering::SeqCst) {
            return Ok(());
        }
        let socket = self.socket;
        let mut host = self.host.lock().unwrap();
        let mut errors = Vec::new();
        if host.closesocket(socket) == -1 {
            errors.push(ipx_failure("closesocket", host.wsa_get_last_error(), true));
        }
        if host.wsa_cleanup() == -1 {
            errors.push(ipx_failure("WSACleanup", host.wsa_get_last_error(), true));
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(IpxFailure::Aggregate { errors })
        }
    }

    fn close(&self) {
        let _ = self.close_checked();
    }
}

/// `windowsSocket` (`bindNativeIpxSocket` on Windows): binds an
/// AF_IPX datagram socket through `host`, mirroring the TS call order
/// and the cleanup of the TS try/catch (close the socket when created,
/// `WSACleanup` once started, then rethrow). The host moves into the
/// returned socket on success; on failure the cleanup runs best-effort
/// and the host is dropped (which closes the library).
pub fn bind_windows_native_ipx_socket<H: WindowsIpxHost>(
    host: H,
    options: &IpxBindOptions,
) -> Result<WindowsNativeSocket<H>, IpxFailure> {
    checked_ipx_options(options).map_err(message_fault)?;
    let mut host = host;
    let (startup, version) = host.wsa_startup(WINSOCK_VERSION_22);
    if startup != 0 {
        return Err(ipx_failure("WSAStartup", startup, true));
    }
    if version != WINSOCK_VERSION_22 {
        host.wsa_cleanup();
        return Err(IpxFailure::UnsupportedTransport(
            "Winsock 2.2 is unavailable".to_string(),
        ));
    }
    let socket = host.socket(AF_IPX_WINDOWS as i32, SOCK_DGRAM, IPX_PROTOCOL);
    if socket == INVALID_SOCKET {
        let error = windows_host_error(&mut host, "socket");
        host.wsa_cleanup();
        return Err(error);
    }
    if host.ioctlsocket(socket, FIONBIO, 1) == -1 {
        let error = windows_host_error(&mut host, "FIONBIO");
        cleanup_windows_host(&mut host, socket, true);
        return Err(error);
    }
    if host.setsockopt(socket, SOL_SOCKET_WINDOWS, SO_BROADCAST_WINDOWS, 1) == -1 {
        let error = windows_host_error(&mut host, "SO_BROADCAST");
        cleanup_windows_host(&mut host, socket, true);
        return Err(error);
    }
    if host.setsockopt(
        socket,
        IPX_PROTOCOL,
        IPX_PTYPE_OPT,
        options.packet_type as i32,
    ) == -1
    {
        let error = windows_host_error(&mut host, "IPX_PTYPE");
        cleanup_windows_host(&mut host, socket, true);
        return Err(error);
    }
    let mut local = sockaddr_windows(options.port as u16, None);
    if host.bind(socket, &local) == -1 {
        let error = windows_host_error(&mut host, "bind");
        cleanup_windows_host(&mut host, socket, true);
        return Err(error);
    }
    let (result, raw_len) = host.getsockname(socket, &mut local);
    if result == -1 {
        let error = windows_host_error(&mut host, "getsockname");
        cleanup_windows_host(&mut host, socket, true);
        return Err(error);
    }
    let (result, raw_max, opt_len) = host.getsockopt(socket, IPX_PROTOCOL, IPX_MAXSIZE_OPT);
    if result == -1 {
        let error = windows_host_error(&mut host, "IPX_MAXSIZE");
        cleanup_windows_host(&mut host, socket, true);
        return Err(error);
    }
    let max_datagram = u32::from_le_bytes(raw_max);
    if opt_len != 4
        || !(WINDOWS_IPX_MIN_DATAGRAM..=WINDOWS_IPX_MAX_DATAGRAM).contains(&max_datagram)
    {
        cleanup_windows_host(&mut host, socket, true);
        return Err(message_fault(
            "Winsock IPX returned an invalid maximum datagram size".to_string(),
        ));
    }
    let address = match address_from_windows(&local, raw_len.max(0) as usize) {
        Ok(address) => address,
        Err(message) => {
            cleanup_windows_host(&mut host, socket, true);
            return Err(message_fault(message));
        }
    };
    Ok(WindowsNativeSocket {
        host: std::sync::Mutex::new(host),
        socket,
        address,
        max_datagram_bytes: max_datagram as usize,
        closed: std::sync::atomic::AtomicBool::new(false),
    })
}

/// A bound native IPX socket (`bindNativeIpxSocket` in
/// `ipx-native.ts`), dispatching on the platform like the TS
/// `process.platform === "win32"` branch.
pub enum NativeIpxSocket<L: LinuxIpxHost, W: WindowsIpxHost> {
    /// A Linux (`linuxSocket`) socket.
    Linux(LinuxNativeSocket<L>),
    /// A Windows (`windowsSocket`) socket.
    Windows(WindowsNativeSocket<W>),
}

impl<L: LinuxIpxHost, W: WindowsIpxHost> NativeSocket for NativeIpxSocket<L, W> {
    fn address(&self) -> IpxAddress {
        match self {
            Self::Linux(socket) => socket.address(),
            Self::Windows(socket) => socket.address(),
        }
    }

    fn max_datagram_bytes(&self) -> usize {
        match self {
            Self::Linux(socket) => socket.max_datagram_bytes(),
            Self::Windows(socket) => socket.max_datagram_bytes(),
        }
    }

    fn send(&self, to: &IpxAddress, payload: &[u8]) -> Result<bool, IpxFailure> {
        match self {
            Self::Linux(socket) => socket.send(to, payload),
            Self::Windows(socket) => socket.send(to, payload),
        }
    }

    fn receive(&self) -> Result<Option<IpxReceiveEvent>, IpxFailure> {
        match self {
            Self::Linux(socket) => socket.receive(),
            Self::Windows(socket) => socket.receive(),
        }
    }

    fn readable(&self) -> Result<bool, IpxFailure> {
        match self {
            Self::Linux(socket) => socket.readable(),
            Self::Windows(socket) => socket.readable(),
        }
    }

    fn close(&self) {
        match self {
            Self::Linux(socket) => socket.close(),
            Self::Windows(socket) => socket.close(),
        }
    }

    fn close_checked(&self) -> Result<(), IpxFailure> {
        match self {
            Self::Linux(socket) => socket.close_checked(),
            Self::Windows(socket) => socket.close_checked(),
        }
    }
}

/// `bindNativeIpxSocket`: checks options, then binds through the
/// Windows host when `windows` is true (`process.platform === "win32"`
/// in TS) and through the Linux host otherwise.
pub fn bind_native_ipx_socket<L: LinuxIpxHost, W: WindowsIpxHost>(
    linux_host: L,
    windows_host: W,
    options: &IpxBindOptions,
    windows: bool,
) -> Result<NativeIpxSocket<L, W>, IpxFailure> {
    checked_ipx_options(options).map_err(message_fault)?;
    if windows {
        bind_windows_native_ipx_socket(windows_host, options).map(NativeIpxSocket::Windows)
    } else {
        bind_linux_native_ipx_socket(linux_host, options).map(NativeIpxSocket::Linux)
    }
}

// ---------------------------------------------------------------------------
// Concrete hosts: the `dlopen("libc.so.6")` / `dlopen("ws2_32.dll")`
// production bindings.
//
// On unix, [`LibcLinuxIpxHost`] calls the `libc.so.6` symbols of the
// TS `linuxSocket` dlopen table (`socket`/`close`/`bind`/`getsockname`/
// `setsockopt`/`sendto`/`recvfrom`/`poll`/`__errno_location`) directly
// through the `libc` crate. Direct `libc` calls are the link-time
// equivalent of Bun's `dlopen("libc.so.6")` for these symbols: the
// binary already links libc, so no `dlopen`/`dlsym` handle dance is
// needed, and every call is exactly the symbol the TS table names.
// All FFI is `unsafe` in the small `impl` blocks below.
// `now_millis` uses wall-clock milliseconds (TS `performance.now()` is
// monotonic; the wrapper only needs a non-decreasing timestamp).
// ---------------------------------------------------------------------------

fn now_millis_wall() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Concrete unix [`LinuxIpxHost`]: calls the `libc.so.6` symbols of the
/// TS `linuxSocket` dlopen table directly via the `libc` crate.
///
/// On non-unix (no `libc` link) this is a stub that reports failure on
/// every call, so [`bind_linux_libc_ipx_socket`] surfaces the existing
/// `libc returned no errno storage` fault instead of panicking.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LibcLinuxIpxHost;

impl LibcLinuxIpxHost {
    /// New host (no library handle; direct libc calls).
    pub fn new() -> Self {
        Self
    }
}

#[cfg(unix)]
impl LinuxIpxHost for LibcLinuxIpxHost {
    fn socket(&mut self, domain: i32, socket_type: i32, protocol: i32) -> i32 {
        // `unsafe`: raw libc FFI; args are the TS dlopen socket() args.
        unsafe { libc::socket(domain, socket_type, protocol) }
    }

    fn close(&mut self, fd: i32) -> i32 {
        // `unsafe`: raw libc FFI.
        unsafe { libc::close(fd) }
    }

    fn bind(&mut self, fd: i32, address: &[u8; SOCKADDR_IPX_LINUX_LEN]) -> i32 {
        // `unsafe`: raw libc FFI; `address` outlives the call, len is 16.
        unsafe {
            libc::bind(
                fd,
                address.as_ptr() as *const libc::sockaddr,
                SOCKADDR_IPX_LINUX_LEN as libc::socklen_t,
            )
        }
    }

    fn getsockname(&mut self, fd: i32, address: &mut [u8; SOCKADDR_IPX_LINUX_LEN]) -> (i32, u32) {
        let mut len = SOCKADDR_IPX_LINUX_LEN as libc::socklen_t;
        // `unsafe`: raw libc FFI; `address` (16 bytes) outlives the call.
        let result =
            unsafe { libc::getsockname(fd, address.as_mut_ptr() as *mut libc::sockaddr, &mut len) };
        (result, len as u32)
    }

    fn setsockopt(&mut self, fd: i32, level: i32, opt_name: i32, value: i32) -> i32 {
        // `unsafe`: raw libc FFI; `value` is passed as a 4-byte int,
        // exactly like the TS `Int32Array([value])` optval.
        unsafe {
            libc::setsockopt(
                fd,
                level,
                opt_name,
                &value as *const i32 as *const libc::c_void,
                4 as libc::socklen_t,
            )
        }
    }

    fn sendto(
        &mut self,
        fd: i32,
        payload: &[u8],
        flags: i32,
        target: &[u8; SOCKADDR_IPX_LINUX_LEN],
    ) -> i64 {
        // `unsafe`: raw libc FFI. TS substitutes a 1-byte dummy buffer
        // for an empty payload while still sending length 0; a null-free
        // `as_ptr()` with length 0 is equivalent.
        unsafe {
            libc::sendto(
                fd,
                payload.as_ptr() as *const libc::c_void,
                payload.len(),
                flags,
                target.as_ptr() as *const libc::sockaddr,
                SOCKADDR_IPX_LINUX_LEN as libc::socklen_t,
            ) as i64
        }
    }

    fn recvfrom(
        &mut self,
        fd: i32,
        payload: &mut [u8],
        from: &mut [u8; SOCKADDR_IPX_LINUX_LEN],
    ) -> (i64, u32) {
        let mut from_len = SOCKADDR_IPX_LINUX_LEN as libc::socklen_t;
        // `unsafe`: raw libc FFI; both buffers outlive the call.
        let size = unsafe {
            libc::recvfrom(
                fd,
                payload.as_mut_ptr() as *mut libc::c_void,
                payload.len(),
                0,
                from.as_mut_ptr() as *mut libc::sockaddr,
                &mut from_len,
            ) as i64
        };
        (size, from_len as u32)
    }

    fn poll(&mut self, fd: i32) -> (i32, u16) {
        let mut poll_fd = libc::pollfd {
            fd,
            events: POLLIN as libc::c_short,
            revents: 0,
        };
        // `unsafe`: raw libc FFI; `poll_fd` outlives the call, timeout 0.
        let result = unsafe { libc::poll(&mut poll_fd, 1, 0) };
        (result, poll_fd.revents as u16)
    }

    fn errno(&mut self) -> Option<i32> {
        // `unsafe`: `__errno_location` returns a thread-local `int*`
        // (or NULL per the TS null check); dereference only if non-null.
        unsafe {
            let pointer = libc::__errno_location();
            if pointer.is_null() {
                None
            } else {
                Some(*pointer)
            }
        }
    }

    fn now_millis(&mut self) -> u64 {
        now_millis_wall()
    }
}

#[cfg(not(unix))]
impl LinuxIpxHost for LibcLinuxIpxHost {
    fn socket(&mut self, _domain: i32, _socket_type: i32, _protocol: i32) -> i32 {
        -1
    }

    fn close(&mut self, _fd: i32) -> i32 {
        -1
    }

    fn bind(&mut self, _fd: i32, _address: &[u8; SOCKADDR_IPX_LINUX_LEN]) -> i32 {
        -1
    }

    fn getsockname(&mut self, _fd: i32, _address: &mut [u8; SOCKADDR_IPX_LINUX_LEN]) -> (i32, u32) {
        (-1, 0)
    }

    fn setsockopt(&mut self, _fd: i32, _level: i32, _opt_name: i32, _value: i32) -> i32 {
        -1
    }

    fn sendto(
        &mut self,
        _fd: i32,
        _payload: &[u8],
        _flags: i32,
        _target: &[u8; SOCKADDR_IPX_LINUX_LEN],
    ) -> i64 {
        -1
    }

    fn recvfrom(
        &mut self,
        _fd: i32,
        _payload: &mut [u8],
        _from: &mut [u8; SOCKADDR_IPX_LINUX_LEN],
    ) -> (i64, u32) {
        (-1, 0)
    }

    fn poll(&mut self, _fd: i32) -> (i32, u16) {
        (-1, 0)
    }

    fn errno(&mut self) -> Option<i32> {
        None
    }

    fn now_millis(&mut self) -> u64 {
        now_millis_wall()
    }
}

/// Binds `linuxSocket` through the concrete [`LibcLinuxIpxHost`]
/// (`libc.so.6` direct calls on unix; the failure stub elsewhere).
pub fn bind_linux_libc_ipx_socket(
    options: &IpxBindOptions,
) -> Result<LinuxNativeSocket<LibcLinuxIpxHost>, IpxFailure> {
    bind_linux_native_ipx_socket(LibcLinuxIpxHost::new(), options)
}

// ---------------------------------------------------------------------------
// Windows host: `ws2_32.dll` is not reachable through the `libc` crate
// (it has no Windows target bindings), so the real Winsock FFI cannot be
// bound from this crate. [`StubWindowsIpxHost`] implements the
// [`WindowsIpxHost`] seam as a stub returning the WSA failure codes, so
// `bind_windows_stub_ipx_socket` surfaces the existing `WSAStartup`
// failure mapped by [`ipx_failure`] (here WSAPROTONOSUPPORT, i.e. "the
// OS has no installed IPX datagram provider").
// ---------------------------------------------------------------------------

/// Stub [`WindowsIpxHost`]: reports `WSAStartup` failure with
/// WSAPROTONOSUPPORT (10047) so binding surfaces the existing
/// unsupported-provider error. Replace with real `ws2_32.dll` FFI
/// (e.g. a `windows-sys` dependency) to bind real sockets.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StubWindowsIpxHost;

impl StubWindowsIpxHost {
    /// New stub host.
    pub fn new() -> Self {
        Self
    }
}

impl WindowsIpxHost for StubWindowsIpxHost {
    fn wsa_startup(&mut self, _version: u16) -> (i32, u16) {
        (10047, 0)
    }

    fn wsa_cleanup(&mut self) -> i32 {
        -1
    }

    fn wsa_get_last_error(&mut self) -> i32 {
        10047
    }

    fn socket(&mut self, _domain: i32, _socket_type: i32, _protocol: i32) -> u64 {
        INVALID_SOCKET
    }

    fn closesocket(&mut self, _socket: u64) -> i32 {
        -1
    }

    fn ioctlsocket(&mut self, _socket: u64, _command: u32, _argument: u32) -> i32 {
        -1
    }

    fn bind(&mut self, _socket: u64, _address: &[u8; SOCKADDR_IPX_WINDOWS_LEN]) -> i32 {
        -1
    }

    fn getsockname(
        &mut self,
        _socket: u64,
        _address: &mut [u8; SOCKADDR_IPX_WINDOWS_LEN],
    ) -> (i32, i32) {
        (-1, 0)
    }

    fn setsockopt(&mut self, _socket: u64, _level: i32, _opt_name: i32, _value: i32) -> i32 {
        -1
    }

    fn getsockopt(&mut self, _socket: u64, _level: i32, _opt_name: i32) -> (i32, [u8; 4], i32) {
        (-1, [0; 4], 0)
    }

    fn sendto(
        &mut self,
        _socket: u64,
        _payload: &[u8],
        _flags: i32,
        _target: &[u8; SOCKADDR_IPX_WINDOWS_LEN],
    ) -> i32 {
        -1
    }

    fn recvfrom(
        &mut self,
        _socket: u64,
        _payload: &mut [u8],
        _from: &mut [u8; SOCKADDR_IPX_WINDOWS_LEN],
    ) -> (i32, i32) {
        (-1, 0)
    }

    fn select_readable(&mut self, _socket: u64) -> i32 {
        -1
    }

    fn now_millis(&mut self) -> u64 {
        now_millis_wall()
    }
}

/// Binds `windowsSocket` through the stub [`StubWindowsIpxHost`].
/// Returns the existing `WSAStartup` failure (see
/// [`StubWindowsIpxHost`]): `ws2_32.dll` cannot be bound via `libc`.
pub fn bind_windows_stub_ipx_socket(
    options: &IpxBindOptions,
) -> Result<WindowsNativeSocket<StubWindowsIpxHost>, IpxFailure> {
    bind_windows_native_ipx_socket(StubWindowsIpxHost::new(), options)
}

/// `bindNativeIpxSocket` over the concrete hosts: libc-backed on
/// Linux, the unsupported stub on Windows (see
/// [`StubWindowsIpxHost`]). `windows` selects the branch like the TS
/// `process.platform === "win32"` check.
pub fn bind_native_ipx_socket_concrete(
    options: &IpxBindOptions,
    windows: bool,
) -> Result<NativeIpxSocket<LibcLinuxIpxHost, StubWindowsIpxHost>, IpxFailure> {
    bind_native_ipx_socket(
        LibcLinuxIpxHost::new(),
        StubWindowsIpxHost::new(),
        options,
        windows,
    )
}
