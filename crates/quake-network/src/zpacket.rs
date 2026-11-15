// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 zpacket compression.
//! Port of `src/network/q2/codecs/zpacket.ts` (`tryWrapZPacket`,
//! `readZPacketPayload`, `ZPACKET_MIN_COMPRESS_SIZE`): Quake II
//! / q2proto algorithms. GPL-2.0-or-later.

use flate2::read::{DeflateDecoder, DeflateEncoder};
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
    let mut decoder = DeflateDecoder::new(compressed);
    let mut out = Vec::new();
    decoder
        .read_to_end(&mut out)
        .map_err(|error| format!("zpacket: raw inflate failed: {error}"))?;
    if out.len() != expected_length {
        return Err("zpacket: inflated length differs from header".to_string());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_compression() {
        let data = vec![7u8; 100];
        let wrapped = try_wrap_z_packet(&data, 1024).expect("compresses");
        assert_eq!(wrapped[0], (SVC_ZPACKET & 0xff) as u8);
        let decoded = read_z_packet_payload(&wrapped[1..]).unwrap();
        assert_eq!(decoded, data);
    }

    #[test]
    fn rejects_unprofitable_inputs() {
        assert!(try_wrap_z_packet(&[1u8; 10], 1024).is_none());
        let mut serverdata = vec![0u8; 100];
        serverdata[0] = SVC_SERVERDATA as u8;
        assert!(try_wrap_z_packet(&serverdata, 1024).is_none());
    }
}
