// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 zpacket compression.
//! Port of `src/network/q2/codecs/zpacket.ts` (`tryWrapZPacket`,
//! `readZPacketPayload`, `ZPACKET_MIN_COMPRESS_SIZE`): Quake II
//! / q2proto algorithms. GPL-2.0-or-later.
//!
//! The zpacket server command differs per protocol, exactly as
//! `q2proto_servercontext_t::zpacket_cmd` does in q2proto
//! (`q2proto_internal_maybe_zpacket.c`, `q2proto_server.c`
//! `q2proto_server_write_zpacket`):
//!
//! | protocol            | netver | zpacket command                     |
//! |---------------------|--------|-------------------------------------|
//! | vanilla             | 34     | none (no deflate support)           |
//! | R1Q2                | 35     | `svc_r1q2_zpacket` (21)             |
//! | Q2PRO               | 36     | `svc_r1q2_zpacket` (21)             |
//! | Q2rePRO             | 1038   | `svc_q2repro_zpacket` (34)          |
//! | KEX                 | 2023   | none (`enable_deflate = false`)     |
//!
//! (`q2proto_proto_r1q2.c:818`, `q2proto_proto_q2pro.c:1347`,
//! `q2proto_proto_q2repro.c:1356`, `q2proto_proto_kex.c:942`.)

use flate2::read::DeflateDecoder;
use flate2::write::DeflateEncoder as WriteEncoder;
use std::io::{Read, Write};

use crate::q2_channel::Q2ChannelProtocolKind;
use crate::q2_constants::SVC_SERVERDATA;

/// `svc_r1q2_zpacket` (`q2proto_internal_protocol.h`): R1Q2 and Q2PRO.
pub const SVC_R1Q2_ZPACKET: u8 = 21;
/// `svc_q2repro_zpacket` (`q2proto_internal_protocol.h`): Q2rePRO.
pub const SVC_Q2REPRO_ZPACKET: u8 = 34;

/// Minimum input worth compressing (`MIN_COMPRESS_SIZE`:
/// `SVC_ZPACKET_SIZE` + 16).
pub const ZPACKET_MIN_COMPRESS_SIZE: usize = ZPACKET_HEADER_SIZE + 16;

/// `SVC_ZPACKET_SIZE`: command byte + compressed length + uncompressed length.
const ZPACKET_HEADER_SIZE: usize = 5;

/// Per-protocol zpacket server command (`context->zpacket_cmd`);
/// `None` when the protocol never deflates server messages.
pub fn zpacket_cmd(kind: Q2ChannelProtocolKind) -> Option<u8> {
    match kind {
        Q2ChannelProtocolKind::R1q2 | Q2ChannelProtocolKind::Q2pro => Some(SVC_R1Q2_ZPACKET),
        // The private-classic carrier rides the Q2rePRO command space.
        Q2ChannelProtocolKind::Rerelease | Q2ChannelProtocolKind::PrivateClassic => {
            Some(SVC_Q2REPRO_ZPACKET)
        }
        Q2ChannelProtocolKind::Classic
        | Q2ChannelProtocolKind::Kex
        | Q2ChannelProtocolKind::KexDemo => None,
    }
}

/// True when `opcode` is the zpacket command of `kind`.
pub fn is_zpacket_cmd(kind: Q2ChannelProtocolKind, opcode: u8) -> bool {
    zpacket_cmd(kind) == Some(opcode)
}

/// Wraps `data` in a zpacket using the protocol's own command
/// (`q2proto_server_write_zpacket`); `None` when the protocol has
/// no zpacket or compression does not pay off.
pub fn try_wrap_z_packet_for(
    kind: Q2ChannelProtocolKind,
    data: &[u8],
    max_out: usize,
) -> Option<Vec<u8>> {
    try_wrap_z_packet(data, max_out, zpacket_cmd(kind)?)
}

/// Wraps `data` in a `zpacket_cmd` packet when compression saves
/// space; `None` otherwise.
pub fn try_wrap_z_packet(data: &[u8], max_out: usize, zpacket_cmd: u8) -> Option<Vec<u8>> {
    let len = data.len();
    if len < ZPACKET_MIN_COMPRESS_SIZE {
        return None;
    }
    if len > 0xffff {
        return None;
    }
    // Don't double-compress messages (`Q2P_ERR_ALREADY_COMPRESSED`),
    // and keep serverdata readable before the codec is negotiated.
    if data[0] == zpacket_cmd || data[0] as i32 == SVC_SERVERDATA {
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
    out.push(zpacket_cmd);
    out.extend_from_slice(&(compressed.len() as u16).to_le_bytes());
    out.extend_from_slice(&(len as u16).to_le_bytes());
    out.extend_from_slice(&compressed);
    Some(out)
}

/// Inflates the payload following the command byte (the two
/// little-endian header words, then raw deflate data).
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

#[cfg(test)]
mod tests {
    use super::*;

    fn compressible() -> Vec<u8> {
        // svc_print (10) followed by a highly repetitive string.
        let mut data = vec![10u8, 2];
        data.extend(std::iter::repeat_n(b'a', 200));
        data.push(0);
        data
    }

    #[test]
    fn per_protocol_commands_match_q2proto() {
        assert_eq!(zpacket_cmd(Q2ChannelProtocolKind::Classic), None);
        assert_eq!(zpacket_cmd(Q2ChannelProtocolKind::R1q2), Some(21));
        assert_eq!(zpacket_cmd(Q2ChannelProtocolKind::Q2pro), Some(21));
        assert_eq!(zpacket_cmd(Q2ChannelProtocolKind::Rerelease), Some(34));
        assert_eq!(zpacket_cmd(Q2ChannelProtocolKind::Kex), None);
        assert_eq!(zpacket_cmd(Q2ChannelProtocolKind::KexDemo), None);
        assert!(is_zpacket_cmd(Q2ChannelProtocolKind::R1q2, 21));
        assert!(!is_zpacket_cmd(Q2ChannelProtocolKind::R1q2, 34));
        assert!(is_zpacket_cmd(Q2ChannelProtocolKind::Rerelease, 34));
        assert!(!is_zpacket_cmd(Q2ChannelProtocolKind::Rerelease, 21));
        assert!(!is_zpacket_cmd(Q2ChannelProtocolKind::Kex, 21));
    }

    #[test]
    fn wrap_roundtrips_with_protocol_command() {
        let data = compressible();
        for (kind, cmd) in [
            (Q2ChannelProtocolKind::R1q2, SVC_R1Q2_ZPACKET),
            (Q2ChannelProtocolKind::Q2pro, SVC_R1Q2_ZPACKET),
            (Q2ChannelProtocolKind::Rerelease, SVC_Q2REPRO_ZPACKET),
        ] {
            let wrapped = try_wrap_z_packet_for(kind, &data, 1400).expect("compresses");
            assert_eq!(wrapped[0], cmd);
            let compressed_len = u16::from_le_bytes([wrapped[1], wrapped[2]]) as usize;
            let uncompressed_len = u16::from_le_bytes([wrapped[3], wrapped[4]]) as usize;
            assert_eq!(compressed_len, wrapped.len() - 5);
            assert_eq!(uncompressed_len, data.len());
            assert_eq!(read_z_packet_payload(&wrapped[1..]).unwrap(), data);
        }
    }

    #[test]
    fn protocols_without_deflate_never_wrap() {
        let data = compressible();
        assert!(try_wrap_z_packet_for(Q2ChannelProtocolKind::Classic, &data, 1400).is_none());
        assert!(try_wrap_z_packet_for(Q2ChannelProtocolKind::Kex, &data, 1400).is_none());
    }

    #[test]
    fn refuses_small_serverdata_double_compress_and_overflow() {
        let data = compressible();
        assert!(try_wrap_z_packet(&data[..ZPACKET_MIN_COMPRESS_SIZE - 1], 1400, 21).is_none());
        let mut serverdata = data.clone();
        serverdata[0] = SVC_SERVERDATA as u8;
        assert!(try_wrap_z_packet(&serverdata, 1400, 21).is_none());
        let mut already = data.clone();
        already[0] = 34;
        assert!(try_wrap_z_packet(&already, 1400, 34).is_none());
        // 34 is an ordinary command for R1Q2, so it may be wrapped there.
        assert!(try_wrap_z_packet(&already, 1400, 21).is_some());
        assert!(try_wrap_z_packet(&data, 8, 21).is_none());
    }

    #[test]
    fn incompressible_data_is_not_wrapped() {
        let mut state = 0x1234_5678u32;
        let data: Vec<u8> = (0..256)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                (state & 0xff) as u8 | 0x40
            })
            .collect();
        assert!(try_wrap_z_packet(&data, 1400, 21).is_none());
    }

    #[test]
    fn rejects_truncated_and_mismatched_payloads() {
        let data = compressible();
        let wrapped = try_wrap_z_packet(&data, 1400, 21).unwrap();
        assert!(read_z_packet_payload(&wrapped[1..3]).is_err());
        assert!(read_z_packet_payload(&wrapped[1..wrapped.len() - 1]).is_err());
        let mut wrong = wrapped[1..].to_vec();
        wrong[2] = wrong[2].wrapping_add(1);
        assert!(read_z_packet_payload(&wrong).is_err());
    }
}
