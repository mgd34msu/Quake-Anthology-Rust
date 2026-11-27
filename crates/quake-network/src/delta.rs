// SPDX-License-Identifier: GPL-2.0-or-later
//! Entity delta codecs.
//! Port of Q1 delta entities + Q2 frame header subset.

use crate::opcodes::{Q1Svc, Q2Svc};

/// Minimal Q1 entity state for delta encoding.
#[derive(Debug, Clone, PartialEq)]
pub struct Q1EntityDelta {
    pub number: u16,
    pub bits: u32,
    pub origin: [f32; 3],
}

/// Encodes a full (non-delta) Q1 entity into `svc_update` bytes.
/// Bits mark which fields are present; absent fields take defaults.
pub fn encode_q1_entity(entity: &Q1EntityDelta) -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.push(Q1Svc::Packetentities as u8);
    bytes.extend_from_slice(&entity.number.to_le_bytes());
    bytes.extend_from_slice(&entity.bits.to_le_bytes());
    for component in entity.origin {
        bytes.extend_from_slice(&component.to_le_bytes());
    }
    bytes
}

pub fn decode_q1_entity(bytes: &[u8]) -> Result<Q1EntityDelta, String> {
    if bytes.len() < 19 {
        return Err("Truncated Q1 entity".to_string());
    }
    if bytes[0] != Q1Svc::Packetentities as u8 {
        return Err("Unsupported Q1 opcode".to_string());
    }
    let number = u16::from_le_bytes([bytes[1], bytes[2]]);
    let bits = u32::from_le_bytes([bytes[3], bytes[4], bytes[5], bytes[6]]);
    let mut origin = [0.0f32; 3];
    for (i, chunk) in bytes[7..19].as_chunks::<4>().0.iter().enumerate() {
        origin[i] = f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
    }
    Ok(Q1EntityDelta {
        number,
        bits,
        origin,
    })
}

/// Q2 server frame header: `svc_frame` + frame number + server time.
pub fn encode_q2_frame(frame: u32, server_time: u32) -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.push(Q2Svc::Frame as u8);
    bytes.extend_from_slice(&frame.to_le_bytes());
    bytes.extend_from_slice(&server_time.to_le_bytes());
    bytes
}

pub fn decode_q2_frame(bytes: &[u8]) -> Result<(u32, u32), String> {
    if bytes.len() < 9 {
        return Err("Truncated Q2 frame".to_string());
    }
    if bytes[0] != Q2Svc::Frame as u8 {
        return Err("Unsupported Q2 opcode".to_string());
    }
    let frame = u32::from_le_bytes([bytes[1], bytes[2], bytes[3], bytes[4]]);
    let server_time = u32::from_le_bytes([bytes[5], bytes[6], bytes[7], bytes[8]]);
    Ok((frame, server_time))
}
