// SPDX-License-Identifier: GPL-2.0-or-later
//! KEX frame decoding.
//! Port of `readFrameHeader`, `readFramePlayerstate`,
//! and `readPacketEntitiesBegin` in
//! `createKexContext` in
//! `src/network/q2/codecs/kexdemo.ts`.

use crate::coord::MessageReader;
use crate::kex_playerstate::{read_kex_flags, read_kex_playerstate_fields};
use crate::mvd::PlayerState;
use crate::q2_constants::{SVC_PACKETENTITIES, SVC_PLAYERINFO};

/// Frame header.
#[derive(Clone, Debug, PartialEq)]
pub struct KexFrameHeader {
    pub server_frame: i64,
    pub delta_frame: i64,
    pub surpress_count: u8,
    pub area_bytes: Vec<u8>,
}

/// `readFrameHeader`.
pub fn read_kex_frame_header(reader: &mut MessageReader<'_>) -> KexFrameHeader {
    let server_frame = reader.long() as i64;
    let delta_frame = reader.long() as i64;
    let surpress_count = reader.byte();
    let len = reader.byte() as usize;
    let mut area_bytes = vec![0u8; len];
    for byte in &mut area_bytes {
        *byte = reader.byte();
    }
    KexFrameHeader {
        server_frame,
        delta_frame,
        surpress_count,
        area_bytes,
    }
}

/// `readFramePlayerstate`.
pub fn read_kex_frame_playerstate(
    reader: &mut MessageReader<'_>,
    from: &PlayerState,
    to: &mut PlayerState,
) -> Result<(), String> {
    let cmd = reader.byte() as i32;
    if cmd != SVC_PLAYERINFO {
        return Err(format!(
            "kexdemo: CL_ParseFrame: not playerinfo (got {cmd})"
        ));
    }
    let flags = read_kex_flags(reader) as i32;
    read_kex_playerstate_fields(reader, from, to, flags);
    Ok(())
}

/// `readPacketEntitiesBegin`.
pub fn read_kex_packet_entities_begin(reader: &mut MessageReader<'_>) -> Result<(), String> {
    let cmd = reader.byte() as i32;
    if cmd != SVC_PACKETENTITIES {
        return Err(format!(
            "kexdemo: CL_ParseFrame: not packetentities (got {cmd})"
        ));
    }
    Ok(())
}
