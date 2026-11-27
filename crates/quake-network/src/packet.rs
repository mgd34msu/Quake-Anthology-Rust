// SPDX-License-Identifier: GPL-2.0-or-later
//! Unified channel packet. Port of `src/network/unified/packet.ts`.
//!
//! 48-byte header, little-endian, magic `QTUC` (51 54 55 43).

pub const HEADER_BYTES: usize = 48;
pub const SEQUENCE_MAX: u32 = u32::MAX;
pub const MAX_DATAGRAM: usize = 65507;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UnifiedPacket {
    Ack {
        token: String,
        sequence: u32,
        acknowledged_reliable: u32,
        fragment: u16,
    },
    Reliable {
        token: String,
        sequence: u32,
        acknowledged_reliable: u32,
        required_reliable_sequence: u32,
        total_bytes: u32,
        fragment_bytes: u32,
        fragment: u16,
        fragments: u16,
        payload: Vec<u8>,
    },
    Frame {
        token: String,
        sequence: u32,
        acknowledged_reliable: u32,
        required_reliable_sequence: u32,
        total_bytes: u32,
        fragment_bytes: u32,
        fragment: u16,
        fragments: u16,
        payload: Vec<u8>,
    },
}

pub fn unified_token(token: &str) -> String {
    assert!(
        token.len() == 32 && token.bytes().all(|b| b.is_ascii_hexdigit()),
        "Unified channel token must contain 128 bits of hexadecimal"
    );
    token.to_lowercase()
}

pub fn encode(packet: &UnifiedPacket) -> Vec<u8> {
    match packet {
        UnifiedPacket::Ack {
            token,
            sequence,
            acknowledged_reliable,
            fragment,
        } => {
            let token = unified_token(token);
            assert!(*sequence != 0, "Invalid unified packet sequence");
            let mut bytes = vec![0u8; HEADER_BYTES];
            bytes[0] = 81;
            bytes[1] = 84;
            bytes[2] = 85;
            bytes[3] = 67;
            bytes[4] = 1;
            bytes[5] = 0;
            for (i, chunk) in token.as_bytes().as_chunks::<2>().0.iter().enumerate() {
                bytes[8 + i] = u8::from_str_radix(std::str::from_utf8(chunk).unwrap(), 16).unwrap();
            }
            bytes[24..28].copy_from_slice(&sequence.to_le_bytes());
            bytes[28..32].copy_from_slice(&acknowledged_reliable.to_le_bytes());
            bytes[44..46].copy_from_slice(&fragment.to_le_bytes());
            bytes
        }
        UnifiedPacket::Reliable {
            token,
            sequence,
            acknowledged_reliable,
            required_reliable_sequence,
            total_bytes,
            fragment_bytes,
            fragment,
            fragments,
            payload,
        }
        | UnifiedPacket::Frame {
            token,
            sequence,
            acknowledged_reliable,
            required_reliable_sequence,
            total_bytes,
            fragment_bytes,
            fragment,
            fragments,
            payload,
        } => {
            let token = unified_token(token);
            assert!(*sequence != 0, "Invalid unified packet sequence");
            assert!(*fragment_bytes > 0 && *fragment_bytes <= (MAX_DATAGRAM - HEADER_BYTES) as u32);
            assert!(
                *fragments
                    == (*total_bytes as usize)
                        .div_ceil(*fragment_bytes as usize)
                        .max(1) as u16
            );
            assert!(*fragment < *fragments);
            let kind: u8 = matches!(packet, UnifiedPacket::Frame { .. }) as u8 + 1;
            if matches!(packet, UnifiedPacket::Reliable { .. }) {
                assert_eq!(*required_reliable_sequence, 0);
            }
            let mut bytes = vec![0u8; HEADER_BYTES + payload.len()];
            bytes[0] = 81;
            bytes[1] = 84;
            bytes[2] = 85;
            bytes[3] = 67;
            bytes[4] = 1;
            bytes[5] = kind;
            for (i, chunk) in token.as_bytes().as_chunks::<2>().0.iter().enumerate() {
                bytes[8 + i] = u8::from_str_radix(std::str::from_utf8(chunk).unwrap(), 16).unwrap();
            }
            bytes[24..28].copy_from_slice(&sequence.to_le_bytes());
            bytes[28..32].copy_from_slice(&acknowledged_reliable.to_le_bytes());
            bytes[32..36].copy_from_slice(&required_reliable_sequence.to_le_bytes());
            bytes[36..40].copy_from_slice(&total_bytes.to_le_bytes());
            bytes[40..44].copy_from_slice(&fragment_bytes.to_le_bytes());
            bytes[44..46].copy_from_slice(&fragment.to_le_bytes());
            bytes[46..48].copy_from_slice(&fragments.to_le_bytes());
            bytes[HEADER_BYTES..].copy_from_slice(payload);
            bytes
        }
    }
}

/// Malformed and foreign protocol datagrams never acquire assembly storage.
pub fn decode(bytes: &[u8]) -> Option<UnifiedPacket> {
    if bytes.len() < HEADER_BYTES || bytes.len() > MAX_DATAGRAM {
        return None;
    }
    if &bytes[0..4] != b"QTUC" || bytes[4] != 1 || u16::from_le_bytes([bytes[6], bytes[7]]) != 0 {
        return None;
    }
    let kind = bytes[5];
    let sequence = u32::from_le_bytes([bytes[24], bytes[25], bytes[26], bytes[27]]);
    let acknowledged_reliable = u32::from_le_bytes([bytes[28], bytes[29], bytes[30], bytes[31]]);
    let fragment = u16::from_le_bytes([bytes[44], bytes[45]]);
    if kind > 2 || sequence == 0 {
        return None;
    }
    let token: String = (0..16).map(|i| format!("{:02x}", bytes[8 + i])).collect();
    let required_reliable_sequence =
        u32::from_le_bytes([bytes[32], bytes[33], bytes[34], bytes[35]]);
    let total_bytes = u32::from_le_bytes([bytes[36], bytes[37], bytes[38], bytes[39]]);
    let fragment_bytes = u32::from_le_bytes([bytes[40], bytes[41], bytes[42], bytes[43]]);
    let fragments = u16::from_le_bytes([bytes[46], bytes[47]]);
    if kind == 0 {
        let valid = bytes.len() == HEADER_BYTES
            && required_reliable_sequence == 0
            && total_bytes == 0
            && fragment_bytes == 0
            && fragments == 0;
        return if valid {
            Some(UnifiedPacket::Ack {
                token,
                sequence,
                acknowledged_reliable,
                fragment,
            })
        } else {
            None
        };
    }
    if fragment_bytes == 0
        || fragment_bytes > (MAX_DATAGRAM - HEADER_BYTES) as u32
        || fragments
            != (((total_bytes as usize + fragment_bytes as usize).saturating_sub(1))
                / (fragment_bytes as usize))
                .max(1) as u16
        || fragment >= fragments
    {
        return None;
    }
    let expected_payload = std::cmp::min(
        fragment_bytes as usize,
        (total_bytes as usize).saturating_sub(fragment as usize * fragment_bytes as usize),
    );
    if bytes.len() - HEADER_BYTES != expected_payload {
        return None;
    }
    if kind == 1 && required_reliable_sequence != 0 {
        return None;
    }
    let payload = bytes[HEADER_BYTES..].to_vec();
    if kind == 1 {
        Some(UnifiedPacket::Reliable {
            token,
            sequence,
            acknowledged_reliable,
            required_reliable_sequence,
            total_bytes,
            fragment_bytes,
            fragment,
            fragments,
            payload,
        })
    } else {
        Some(UnifiedPacket::Frame {
            token,
            sequence,
            acknowledged_reliable,
            required_reliable_sequence,
            total_bytes,
            fragment_bytes,
            fragment,
            fragments,
            payload,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOKEN: &str = "0123456789abcdef0123456789abcdef";

    #[test]
    fn packet_roundtrip() {
        let ack = UnifiedPacket::Ack {
            token: TOKEN.to_string(),
            sequence: 7,
            acknowledged_reliable: 3,
            fragment: 0,
        };
        assert_eq!(decode(&encode(&ack)), Some(ack));

        let reliable = UnifiedPacket::Reliable {
            token: TOKEN.to_string(),
            sequence: 9,
            acknowledged_reliable: 4,
            required_reliable_sequence: 0,
            total_bytes: 5,
            fragment_bytes: 5,
            fragment: 0,
            fragments: 1,
            payload: b"hello".to_vec(),
        };
        assert_eq!(decode(&encode(&reliable)), Some(reliable));
    }

    #[test]
    fn malformed_packets_are_rejected() {
        assert_eq!(decode(b""), None);
        assert_eq!(decode(b"QTUC"), None);
        let mut bad_magic = encode(&UnifiedPacket::Ack {
            token: TOKEN.to_string(),
            sequence: 1,
            acknowledged_reliable: 0,
            fragment: 0,
        });
        bad_magic[0] = b'X';
        assert_eq!(decode(&bad_magic), None);
        let mut truncated = encode(&UnifiedPacket::Ack {
            token: TOKEN.to_string(),
            sequence: 1,
            acknowledged_reliable: 0,
            fragment: 0,
        });
        truncated.truncate(HEADER_BYTES - 1);
        assert_eq!(decode(&truncated), None);
    }
}
