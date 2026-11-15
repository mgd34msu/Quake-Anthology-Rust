// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2/Q3 connectionless subset.
//! Port of `src/network/q2/handshake.ts` (out-of-band) +
//! `src/network/q3/connectionless.ts` (text) + download limits.
//!
//! Copyright (C) 1999-2005 Id Software, Inc. GPL-2.0-or-later.

pub const Q2_MAX_STREAM_DOWNLOAD_BYTES: usize = 64 * 1024 * 1024;
pub const Q3_MAX_DOWNLOAD_BLOCK: usize = 2048;
pub const Q3_MAX_PACKET_LENGTH: usize = 65535 - 1;
pub const Q3_MAX_LINE_LENGTH: usize = 1023;

/// Q2 out-of-band datagram: `0xffffffff` + text (NUL-terminated).
pub fn q2_out_of_band(text: &str) -> Vec<u8> {
    let mut packet = vec![0xffu8; 4];
    packet.extend_from_slice(text.as_bytes());
    packet
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Q2ConnectionlessMessage {
    pub command: String,
    pub arguments: Vec<String>,
    pub text: String,
    pub body: String,
}

pub fn read_q2_out_of_band(bytes: &[u8]) -> Option<Q2ConnectionlessMessage> {
    if bytes.len() < 4 || bytes[0..4] != [0xff, 0xff, 0xff, 0xff] {
        return None;
    }
    let end = bytes[4..]
        .iter()
        .position(|&b| b == 0)
        .map(|i| 4 + i)
        .unwrap_or(bytes.len());
    let text = String::from_utf8_lossy(&bytes[4..end]).to_string();
    let (line, body) = match text.find('\n') {
        Some(newline) => (text[..newline].to_string(), text[newline + 1..].to_string()),
        None => (text.clone(), String::new()),
    };
    let mut tokens = split_q2_tokens(&line);
    let command = if tokens.is_empty() {
        String::new()
    } else {
        tokens.remove(0)
    };
    Some(Q2ConnectionlessMessage {
        command,
        arguments: tokens,
        text,
        body,
    })
}

fn split_q2_tokens(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    let mut has_current = false;
    for ch in line.chars() {
        if ch == '"' {
            quoted = !quoted;
            has_current = true;
        } else if !quoted && (ch.is_whitespace()) {
            if has_current {
                out.push(std::mem::take(&mut current));
                has_current = false;
            }
        } else {
            current.push(ch);
            has_current = true;
        }
    }
    if has_current {
        out.push(current);
    }
    out
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Q2Protocol {
    Classic { version: u32 },
    R1Q2 { version: u32, revision: u32 },
    Q2Pro { version: u32, revision: u32 },
    Rerelease { version: u32 },
}

pub fn q2_protocol(version: u32, minor: u32) -> Q2Protocol {
    match version {
        34 => Q2Protocol::Classic { version: 34 },
        35 => {
            let revision = if minor <= 1903 {
                1903
            } else if minor == 1904 {
                1904
            } else {
                1905
            };
            Q2Protocol::R1Q2 {
                version: 35,
                revision,
            }
        }
        36 => {
            let revision = if minor <= 1016 {
                1015
            } else if minor == 1017 {
                1017
            } else if (1018..=1026).contains(&minor) {
                minor
            } else {
                1026
            };
            Q2Protocol::Q2Pro {
                version: 36,
                revision,
            }
        }
        1038 | 2023 => Q2Protocol::Rerelease { version },
        other => panic!("Unknown Q2 protocol {}", other),
    }
}

/// Q3 connectionless text: `0xffffffff` + Latin-1 line (no NUL).
pub fn q3_encode_text(text: &str) -> Vec<u8> {
    let nul = text.find('\0').unwrap_or(text.len());
    let text = &text[..nul];
    assert!(
        text.len() <= Q3_MAX_PACKET_LENGTH - 4,
        "Connectionless text exceeds {} source bytes",
        Q3_MAX_PACKET_LENGTH - 4
    );
    for c in text.chars() {
        assert!(
            (c as u32) <= 255,
            "Connectionless text must be Latin-1 source bytes"
        );
    }
    let mut packet = vec![0xffu8; 4];
    packet.extend_from_slice(text.as_bytes());
    packet
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Q3Connectionless {
    pub command: String,
    pub arguments: Vec<String>,
    pub line: String,
    pub payload: Vec<u8>,
}

pub fn q3_decode_text(bytes: &[u8]) -> Option<Q3Connectionless> {
    if bytes.len() < 4 || bytes[0..4] != [0xff, 0xff, 0xff, 0xff] {
        return None;
    }
    if bytes.len() > Q3_MAX_PACKET_LENGTH {
        return None;
    }
    let mut line = String::new();
    let mut offset = 4usize;
    while line.len() < Q3_MAX_LINE_LENGTH {
        match bytes.get(offset) {
            None => break,
            Some(&0) | Some(&b'\n') => {
                offset += 1;
                break;
            }
            Some(&b) => {
                // MSG_ReadStringLine: percent becomes dot.
                let ch = if b == 37 { b'.' } else { b };
                line.push(ch as char);
                offset += 1;
            }
        }
    }
    let tokens = split_q3_tokens(&line);
    let command = tokens.first().cloned().unwrap_or_default();
    Some(Q3Connectionless {
        command,
        arguments: tokens.into_iter().skip(1).collect(),
        line,
        payload: bytes[offset.min(bytes.len())..].to_vec(),
    })
}

fn split_q3_tokens(line: &str) -> Vec<String> {
    // Q3 tokenizes like q2 for connectionless commands.
    split_q2_tokens(line)
}

pub fn check_download_block(block_len: usize) -> bool {
    block_len <= Q3_MAX_DOWNLOAD_BLOCK
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn q2_round_trips() {
        let packet = q2_out_of_band("status");
        let parsed = read_q2_out_of_band(&packet).unwrap();
        assert_eq!(parsed.command, "status");
    }

    #[test]
    fn q3_text_round_trips() {
        let packet = q3_encode_text("getinfo");
        let parsed = q3_decode_text(&packet).unwrap();
        assert_eq!(parsed.command, "getinfo");
    }

    #[test]
    fn protocol_selects() {
        assert!(matches!(q2_protocol(34, 0), Q2Protocol::Classic { .. }));
        assert!(matches!(
            q2_protocol(35, 1905),
            Q2Protocol::R1Q2 { revision: 1905, .. }
        ));
    }
}
