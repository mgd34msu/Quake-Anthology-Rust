// SPDX-License-Identifier: GPL-2.0-or-later
//! Chat over datagrams.
//! Port of the Q3 chat transport (subset).

use std::net::SocketAddr;

use crate::chat::encode_q3_chat;
use crate::transport::UdpTransport;

pub struct ChatSocket {
    transport: UdpTransport,
}

impl ChatSocket {
    pub fn new(transport: UdpTransport) -> Self {
        Self { transport }
    }

    pub fn send_chat(&self, destination: SocketAddr, text: &str) -> Result<usize, String> {
        let datagram = encode_q3_chat(text);
        self.transport.send(destination, &datagram)
    }

    pub fn poll_chat(&self, buffer: &mut [u8]) -> Option<(usize, SocketAddr)> {
        self.transport.recv(buffer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transport::{UdpTransport, Q3_DATAGRAM_LIMITS};

    #[test]
    fn binds_and_refuses_oversize() {
        let transport = UdpTransport::bind("127.0.0.1:0", Q3_DATAGRAM_LIMITS).unwrap();
        let socket = ChatSocket::new(transport);
        let addr: SocketAddr = "127.0.0.1:27910".parse().unwrap();
        // Oversize text exceeds the 16383 limit after framing.
        let oversize = "x".repeat(20_000);
        assert!(socket.send_chat(addr, &oversize).is_err());
    }
}
