// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 zpacket compression.
//! Port of `src/network/q2/codecs/zpacket.ts` (`tryWrapZPacket`,
//! `readZPacketPayload`, `ZPACKET_MIN_COMPRESS_SIZE`): Quake II
//! / q2proto algorithms. GPL-2.0-or-later.

use flate2::read::DeflateDecoder;
use flate2::write::DeflateEncoder as WriteEncoder;
use std::io::{Read, Write};

use crate::q2_constants::{SVC_SERVERDATA, SVC_ZPACKET};

/// Minimum input worth compressing (5-byte header + 16).
pub const ZPACKET_MIN_COMPRESS_SIZE: usize = 5 + 16;

const ZPACKET_HEADER_SIZE: usize = 5;

/// Wraps `data` in an `SVC_ZPACKET` packet when compression saves
/// space; null (`None`) otherwise.
pub fn try_wrap_z_packet(data: &[u8], max_out: usize) -> Option<Vec<u8>> {
    let len = data.len();
    if len < ZPACKET_MIN_COMPRESS_SIZE {
        return None;
    }
    if len > 0xffff {
        return None;
    }
    if len > 0 && data[0] as i32 == SVC_SERVERDATA {
        return None;
    }
    let mut encoder = WriteEncoder::new(Vec::new(), flate2::Compression::default());
    encoder.write_all(data).ok()?;
    let compressed = encoder.finish().ok()?;
    if compressed.len() > 0xffff {
        return None;
    }
    let total = ZPACKET_HEADER_SIZE + compressed.len();
    if total >= len {
        return None;
    }
    if total > max_out {
        return None;
    }
    let mut out = Vec::with_capacity(total);
    out.push((SVC_ZPACKET & 0xff) as u8);
    out.push((compressed.len() & 0xff) as u8);
    out.push(((compressed.len() >> 8) & 0xff) as u8);
    out.push((len & 0xff) as u8);
    out.push(((len >> 8) & 0xff) as u8);
    out.extend_from_slice(&compressed);
    Some(out)
}

/// Inflates the payload following the two header words.
pub fn read_z_packet_payload(payload: &[u8]) -> Result<Vec<u8>, String> {
    let header: [u8; 4] = payload
        .get(..4)
        .and_then(|head| head.try_into().ok())
        .ok_or("zpacket: truncated header".to_string())?;
    let compressed_len = u16::from_le_bytes([header[0], header[1]]) as usize;
    let expected_length = u16::from_le_bytes([header[2], header[3]]) as usize;
    let compressed = payload
        .get(4..4 + compressed_len)
        .ok_or("zpacket: truncated payload".to_string())?;
    let mut decoder = DeflateDecoder::new(compressed).take((expected_length as u64) + 1);
    let mut out = Vec::with_capacity(expected_length.min(65536));
    decoder
        .read_to_end(&mut out)
        .map_err(|error| format!("zpacket: raw inflate failed: {error}"))?;
    if out.len() != expected_length {
        return Err("zpacket: inflated length differs from header".to_string());
    }
    Ok(out)
}
