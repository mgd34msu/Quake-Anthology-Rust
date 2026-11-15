// SPDX-License-Identifier: GPL-2.0-or-later
//! Datagram transport.
//! Port of `src/network/common/transport.ts` (`UdpTransport` subset).

use std::net::{SocketAddr, UdpSocket};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DatagramLimits {
    pub max_bytes: usize,
    pub queue_packets: usize,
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

pub struct UdpTransport {
    socket: UdpSocket,
    limits: DatagramLimits,
}

impl UdpTransport {
    pub fn bind(address: &str, limits: DatagramLimits) -> Result<Self, std::io::Error> {
        let socket = UdpSocket::bind(address)?;
        socket.set_nonblocking(true)?;
        Ok(Self { socket, limits })
    }

    pub fn local_addr(&self) -> std::io::Result<SocketAddr> {
        self.socket.local_addr()
    }

    /// Sends one datagram, refusing oversize payloads.
    pub fn send(&self, destination: SocketAddr, payload: &[u8]) -> Result<usize, String> {
        if payload.len() > self.limits.max_bytes {
            return Err(format!("Datagram exceeds selected transport limit"));
        }
        self.socket
            .send_to(payload, destination)
            .map_err(|e| e.to_string())
    }

    pub fn recv(&self, buffer: &mut [u8]) -> Option<(usize, SocketAddr)> {
        let buffer = &mut buffer[..self.limits.max_bytes];
        match self.socket.recv_from(buffer) {
            Ok((count, address)) => Some((count, address)),
            Err(_) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_match_sources() {
        assert_eq!(Q3_DATAGRAM_LIMITS.max_bytes, 16383);
        assert_eq!(Q2_DATAGRAM_LIMITS.max_bytes, 4096);
        assert_eq!(UNIFIED_DATAGRAM_LIMITS.max_bytes, 65507);
    }

    #[test]
    fn rejects_oversize() {
        // Bind is not needed to check the length guard path via send on a bound socket.
        let transport = UdpTransport::bind("127.0.0.1:0", Q2_DATAGRAM_LIMITS).unwrap();
        let addr: SocketAddr = "127.0.0.1:27910".parse().unwrap();
        let oversize = vec![0u8; Q2_DATAGRAM_LIMITS.max_bytes + 1];
        assert!(transport.send(addr, &oversize).is_err());
    }
}
