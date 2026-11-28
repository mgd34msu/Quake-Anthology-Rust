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
