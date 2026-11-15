// SPDX-License-Identifier: GPL-2.0-or-later
//! Chat.
//! Port of Q3 `svc_command` chat (subset).

use crate::opcodes::Q3Server;

pub fn encode_q3_chat(text: &str) -> Vec<u8> {
    let nul = text.find('\0').unwrap_or(text.len());
    let text = &text[..nul];
    let mut bytes = Vec::new();
    bytes.push(Q3Server::Command as u8);
    bytes.extend_from_slice(&0u32.to_le_bytes());
    bytes.extend_from_slice(b"chat ");
    bytes.extend_from_slice(text.as_bytes());
    bytes.push(0);
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chat_encodes() {
        let mut bytes = encode_q3_chat("hello");
        assert_eq!(bytes[0], Q3Server::Command as u8);
        assert!(String::from_utf8_lossy(&bytes).contains("hello"));
    }
}
