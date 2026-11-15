// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 connectionless packets (`NET_OutOfBandPrint/Data`,
//! `CL_CheckForResend` reads).
//! Port of `src/network/q3/connectionless.ts`.

use crate::q3_huffman::{compress_adaptive, decompress_adaptive};
use crate::q3_message::MAX_MESSAGE_LENGTH;
use crate::q3_tokenize::tokenize_command;

const MAX_PACKET_LENGTH: usize = MAX_MESSAGE_LENGTH - 1;
const CONNECT_OFFSET: usize = 12;
const MAX_LINE_LENGTH: usize = 1023;
const MAX_CONNECT_INFO_LENGTH: usize = 1013;
const CONNECT_WORD: [u8; 7] = [99, 111, 110, 110, 101, 99, 116];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Receiver {
    Client,
    Server,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LineEnding {
    Newline,
    Nul,
    End,
    Limit,
}

#[derive(Clone, Debug)]
pub struct ConnectionlessPacket {
    pub command: String,
    pub arguments: Vec<String>,
    pub line: String,
    pub payload: Vec<u8>,
    pub compression: &'static str,
    pub line_ending: LineEnding,
    pub read_count: usize,
}

fn c_string(text: &str) -> &str {
    match text.find('\0') {
        Some(index) => &text[..index],
        None => text,
    }
}

fn latin1(text: &str, maximum: usize) -> Result<Vec<u8>, String> {
    if text.len() > maximum {
        return Err(format!(
            "Connectionless text exceeds {maximum} source bytes"
        ));
    }
    let mut bytes = Vec::with_capacity(text.len());
    for character in text.chars() {
        if character as u32 > 255 {
            return Err("Connectionless text must be Latin-1 source bytes".to_string());
        }
        bytes.push(character as u8);
    }
    Ok(bytes)
}

/// NET_OutOfBandPrint sends the bytes without terminating NUL.
pub fn encode_connectionless_text(text: &str) -> Result<Vec<u8>, String> {
    let body = latin1(c_string(text), MAX_PACKET_LENGTH - 4)?;
    let mut packet = Vec::with_capacity(body.len() + 4);
    packet.extend_from_slice(&[0xff; 4]);
    packet.extend_from_slice(&body);
    Ok(packet)
}

/// Connect datagrams carry Huffman-compressed userinfo.
pub fn encode_connect(userinfo: &str) -> Result<Vec<u8>, String> {
    let info = c_string(userinfo);
    if info.contains('"') || info.contains('\n') {
        return Err("Connect userinfo cannot contain a quote or newline".to_string());
    }
    latin1(info, MAX_CONNECT_INFO_LENGTH)?;
    let packet = encode_connectionless_text(&format!("connect \"{info}\""))?;
    let compressed = compress_adaptive(&packet[CONNECT_OFFSET..])?;
    let mut encoded = Vec::with_capacity(CONNECT_OFFSET + compressed.len());
    encoded.extend_from_slice(&packet[..CONNECT_OFFSET]);
    encoded.extend_from_slice(&compressed);
    Ok(encoded)
}

fn command_whitespace(line: &str) -> String {
    let mut mode = 0u8; // 0 regular, 1 quoted, 2 comment
    let mut normalized = String::new();
    let mut index = 0usize;
    let bytes = line.as_bytes();
    while index < bytes.len() {
        let character = bytes[index] as char;
        if mode == 2 {
            normalized.push(character);
            if line[index..].starts_with("*/") {
                normalized.push('/');
                index += 1;
                mode = 0;
            }
        } else if mode == 1 {
            normalized.push(character);
            if character == '"' {
                mode = 0;
            }
        } else if line[index..].starts_with("//") {
            normalized.push_str(&line[index..]);
            break;
        } else if line[index..].starts_with("/*") {
            normalized.push_str("/*");
            index += 1;
            mode = 2;
        } else {
            let byte = bytes[index] as u32;
            normalized.push(if byte > 127 { ' ' } else { character });
            if character == '"' {
                mode = 1;
            }
        }
        index += 1;
    }
    normalized
}

/// Decodes one connectionless datagram.
pub fn decode_connectionless(
    packet: &[u8],
    receiver: Receiver,
    source: &str,
) -> Result<ConnectionlessPacket, String> {
    if packet.len() < 4 {
        return Err(format!("{source}:0: Truncated connectionless marker"));
    }
    if packet.len() > MAX_PACKET_LENGTH {
        return Err(format!(
            "{source}:0: Connectionless datagram exceeds source receive limit"
        ));
    }
    for (index, byte) in packet[..4].iter().enumerate() {
        if *byte != 0xff {
            return Err(format!("{source}:{index}: Invalid connectionless marker"));
        }
    }
    let mut data = packet.to_vec();
    let mut compression = "none";
    // Check length before slicing to match TS connectWord.every guard.
    if receiver == Receiver::Server
        && packet.len() > CONNECT_OFFSET
        && packet[4..CONNECT_OFFSET].starts_with(&CONNECT_WORD)
    {
        let expanded = decompress_adaptive_with_offset(
            &packet[CONNECT_OFFSET..],
            MAX_MESSAGE_LENGTH - CONNECT_OFFSET,
        )
        .map_err(|error| {
            format!(
                "{source}:{CONNECT_OFFSET}: Malformed compressed connectionless payload: {error}"
            )
        })?;
        let mut rebuilt = packet[..CONNECT_OFFSET].to_vec();
        rebuilt.extend_from_slice(&expanded);
        data = rebuilt;
        compression = "adaptive";
    }
    let mut line = String::new();
    let mut offset = 4usize;
    let mut line_ending = LineEnding::Limit;
    while line.len() < MAX_LINE_LENGTH {
        let Some(byte) = data.get(offset).copied() else {
            line_ending = LineEnding::End;
            offset += 1;
            break;
        };
        offset += 1;
        if byte == 0 {
            line_ending = LineEnding::Nul;
            break;
        }
        if byte == 10 {
            line_ending = LineEnding::Newline;
            break;
        }
        line.push(if byte == 37 { '.' } else { byte as char });
    }
    let tokens = tokenize_command(&command_whitespace(&line))?;
    Ok(ConnectionlessPacket {
        command: tokens.argv.first().cloned().unwrap_or_default(),
        arguments: tokens.argv[1..].to_vec(),
        line,
        payload: data[offset.min(data.len())..].to_vec(),
        compression,
        line_ending,
        read_count: offset,
    })
}

fn decompress_adaptive_with_offset(data: &[u8], max_length: usize) -> Result<Vec<u8>, String> {
    crate::q3_huffman::decompress_adaptive_with_limit(data, max_length)
}

fn hex_bytes(data: &[u8]) -> String {
    data.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_text_golden() {
        let packet = encode_connectionless_text("getinfo XYZ").unwrap();
        assert_eq!(hex_bytes(&packet), "ffffffff676574696e666f2058595a");
        let decoded = decode_connectionless(&packet, Receiver::Client, "<connectionless>").unwrap();
        assert_eq!(decoded.command, "getinfo");
        assert_eq!(decoded.arguments, vec!["XYZ"]);
        assert_eq!(decoded.line, "getinfo XYZ");
        assert_eq!(decoded.compression, "none");
        assert_eq!(decoded.line_ending, LineEnding::End);
        assert_eq!(decoded.read_count, 16);
    }

    #[test]
    fn connect_server_golden() {
        let packet = encode_connect("protocol 68").unwrap();
        assert_eq!(
            hex_bytes(&packet),
            "ffffffff636f6e6e65637420000d441c708a3d5c3ec6890d1014b6c101"
        );
        let decoded = decode_connectionless(&packet, Receiver::Server, "<connectionless>").unwrap();
        assert_eq!(decoded.command, "connect");
        assert_eq!(decoded.arguments, vec!["protocol 68"]);
        assert_eq!(decoded.compression, "adaptive");
        assert_eq!(decoded.read_count, 26);
        // Receiver matters: client must not decompress.
        let plain = decode_connectionless(&packet, Receiver::Client, "<connectionless>").unwrap();
        assert_eq!(plain.compression, "none");
        assert_eq!(plain.payload.len(), 16);
    }

    #[test]
    fn newline_payload_golden() {
        let mut raw = vec![0xff, 0xff, 0xff, 0xff];
        raw.extend_from_slice(b"echo hello world\nTAILBYTES");
        let decoded = decode_connectionless(&raw, Receiver::Server, "<connectionless>").unwrap();
        assert_eq!(decoded.command, "echo");
        assert_eq!(decoded.arguments, vec!["hello", "world"]);
        assert_eq!(decoded.line_ending, LineEnding::Newline);
        assert_eq!(hex_bytes(&decoded.payload), "5441494c4259544553");
    }

    #[test]
    fn truncated_marker_rejected() {
        assert!(
            decode_connectionless(&[0xff, 0xff], Receiver::Server, "<connectionless>").is_err()
        );
        let bytes = unhex("ffffffff676574696e666f2058595a");
        assert!(decode_connectionless(&bytes, Receiver::Server, "<connectionless>").is_ok());
    }
}
