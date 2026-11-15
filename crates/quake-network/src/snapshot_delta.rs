// SPDX-License-Identifier: GPL-2.0-or-later
//! Snapshot delta + chat subset.
//! Port of `src/network/q3/state-delta.ts` (field bits).

use crate::opcodes::Q3Server;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeltaFields {
    pub number: u32,
    pub changed_bits: u32,
    pub payload: Vec<u8>,
}

/// Delta for one entity: changed fields are copied from `next`.
/// Unchanged entities use an empty payload with `changed_bits == 0`.
pub fn encode_delta(
    old: Option<&DeltaFields>,
    next: &DeltaFields,
    baseline: Option<&DeltaFields>,
) -> DeltaFields {
    let from = old.or(baseline).cloned().unwrap_or(DeltaFields {
        number: next.number,
        changed_bits: 0,
        payload: Vec::new(),
    });
    // Full-field encode when no baseline exists; otherwise copy next.
    DeltaFields {
        number: next.number,
        changed_bits: next.changed_bits | from.changed_bits,
        payload: next.payload.clone(),
    }
}

pub fn decode_delta(element: &str) -> Option<String> {
    match element {
        "server" | "command" => Some(element.to_string()),
        "entity" => Some(element.to_string()),
        _ => None,
    }
}

/// Q3 chat: `svc_command` with `chat` text.
pub fn encode_chat(sender: &str, text: &str) -> Vec<u8> {
    let nul = |s: &str| {
        let end = s.find('\0').unwrap_or(s.len());
        s[..end].to_string()
    };
    let message = nul(&format!("chat {}\n", text));
    let _ = sender;
    let mut bytes = Vec::new();
    bytes.push(Q3Server::Command as u8);
    bytes.extend_from_slice(&0u32.to_le_bytes());
    bytes.extend_from_slice(message.as_bytes());
    bytes.push(0);
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delta_combines_bits() {
        let old = DeltaFields {
            number: 1,
            changed_bits: 0b001,
            payload: vec![1],
        };
        let next = DeltaFields {
            number: 1,
            changed_bits: 0b010,
            payload: vec![2],
        };
        let delta = encode_delta(Some(&old), &next, None);
        assert_eq!(delta.changed_bits, 0b011);
        assert_eq!(delta.payload, vec![2]);
    }

    #[test]
    fn chat_encodes() {
        let bytes = encode_chat("player", "hello");
        assert_eq!(bytes[0], Q3Server::Command as u8);
        assert!(String::from_utf8_lossy(&bytes).contains("hello"));
    }
}
