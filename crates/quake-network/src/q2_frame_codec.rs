// SPDX-License-Identifier: GPL-2.0-or-later
// NEEDS-LIB-REGISTRATION: add `pub mod q2_frame_codec;` to crates/quake-network/src/lib.rs (orchestrator step).
//! Q2 non-KEX frame codec dispatch.
//! Port of the dispatch shell in `src/network/q2/codec.ts`
//! (`Q2WireCodec`) and `src/network/q2/frames.ts` (`encodeQ2Frame`,
//! `Q2FrameHistory`): a stateful per-connection wrapper selecting the
//! vanilla / r1q2 / q2pro / rerelease kernels for frame headers,
//! player-state deltas and packet entities.
//!
//! The wrapper is additive; `crate::q2_frames` keeps its historic
//! vanilla-only entry points for compatibility and gains dispatch
//! entry points on its own (without depending on this module, so the
//! tree still compiles before registration).
//!
//! Divergences: KEX / KEX-demo wires are refused (they need the
//! `kex_*` split-player codecs, as in `q2_frames`). Q2Pro fog and
//! clientnum are not represented in `Q2PlayerState`, so the Q2Pro
//! leg widens with defaults and narrows them back away.

use crate::coord::{MessageReader, SizeBuf};
use crate::q2_channel::{Q2ChannelProtocol, Q2ChannelProtocolKind};
use crate::q2_message::{Q2SzBuf, sz_write};
use crate::q2_r1_codec::{
    read_r1q2_delta_entity, read_r1q2_entity_bits, read_r1q2_player_state_delta,
    write_r1q2_delta_entity, write_r1q2_entity_remove, write_r1q2_frame,
    write_r1q2_packet_begin, write_r1q2_player_state_delta, write_r1q2_spawn_baseline,
};
use crate::q2_vanilla::{
    read_delta_entity as read_vanilla_delta_entity,
    read_entity_bits as read_vanilla_entity_bits,
    read_frame_header as read_vanilla_frame_header,
    read_frame_playerstate as read_vanilla_frame_playerstate,
    read_packet_entities_begin as read_vanilla_packet_begin,
    read_player_state_delta as read_vanilla_player_delta,
    write_delta_entity as write_vanilla_delta_entity,
    write_frame as write_vanilla_frame,
    write_packet_entities_begin as write_vanilla_packet_begin,
    write_packet_entities_end as write_packet_end,
    write_entity_remove as write_vanilla_entity_remove,
    write_player_state_delta as write_vanilla_player_delta,
    write_spawn_baseline as write_vanilla_spawn_baseline,
    Q2EntityState, Q2FrameHeader, Q2FrameWriteParams, Q2PlayerState, U_REMOVE,
};
use crate::q2pro_entity::EntityState as WideEntityState;
use crate::q2pro_scalars::{
    q2pro_extensions, q2pro_extensions_v2, read_q2pro_entity_bits, read_q2pro_fog,
    read_q2pro_int23, read_q2pro_var64,
};
use crate::q2_pro_codec::{
    encode_q2pro_player_delta, write_q2pro_player_body, Q2ProCodec, Q2ProPlayerState,
};
use crate::q2_rerelease_codec::{
    read_delta_entity as read_rerelease_delta_entity,
    read_entity_bits_wide, write_delta_entity as write_rerelease_delta_entity,
    RereleaseFrameCodec,
};

/// Widen a vanilla entity to the Q2Pro / rerelease wide shape.
/// Extra wide fields (alpha/scale/loop/morefx) default to zero.
pub fn widen_entity_state(narrow: &Q2EntityState) -> WideEntityState {
    WideEntityState {
        number: narrow.number as i32,
        origin: [
            narrow.origin[0] as f64,
            narrow.origin[1] as f64,
            narrow.origin[2] as f64,
        ],
        angles: [
            narrow.angles[0] as f64,
            narrow.angles[1] as f64,
            narrow.angles[2] as f64,
        ],
        old_origin: [
            narrow.old_origin[0] as f64,
            narrow.old_origin[1] as f64,
            narrow.old_origin[2] as f64,
        ],
        modelindex: narrow.modelindex as i32,
        modelindex2: narrow.modelindex2 as i32,
        modelindex3: narrow.modelindex3 as i32,
        modelindex4: narrow.modelindex4 as i32,
        frame: narrow.frame,
        skinnum: narrow.skinnum,
        effects: narrow.effects,
        renderfx: narrow.renderfx,
        solid: narrow.solid as i32,
        sound: narrow.sound as i32,
        event: narrow.event as i32,
        alpha: 0.0,
        scale: 0.0,
        loop_volume: 0.0,
        loop_attenuation: 0.0,
        morefx: 0,
    }
}

/// Narrow a wide entity back to the vanilla shape.
/// Wide-only fields are dropped; out-of-range numbers clamp to zero
/// and wider ints truncate like the TS `as u8` / `as i16` casts.
pub fn narrow_entity_state(wide: &WideEntityState) -> Q2EntityState {
    Q2EntityState {
        number: if wide.number < 0 {
            0
        } else {
            wide.number as usize
        },
        origin: [
            wide.origin[0] as f32,
            wide.origin[1] as f32,
            wide.origin[2] as f32,
        ],
        angles: [
            wide.angles[0] as f32,
            wide.angles[1] as f32,
            wide.angles[2] as f32,
        ],
        old_origin: [
            wide.old_origin[0] as f32,
            wide.old_origin[1] as f32,
            wide.old_origin[2] as f32,
        ],
        modelindex: wide.modelindex as u8,
        modelindex2: wide.modelindex2 as u8,
        modelindex3: wide.modelindex3 as u8,
        modelindex4: wide.modelindex4 as u8,
        frame: wide.frame,
        skinnum: wide.skinnum,
        effects: wide.effects,
        renderfx: wide.renderfx,
        solid: wide.solid as i16,
        sound: wide.sound as u8,
        event: wide.event as u8,
    }
}

/// Widen a slice of entities (Q2Pro / rerelease merge input).
pub fn widen_entities(narrow: &[Q2EntityState]) -> Vec<WideEntityState> {
    narrow.iter().map(widen_entity_state).collect()
}

/// Narrow a slice of entities back to the vanilla shape.
pub fn narrow_entities(wide: &[WideEntityState]) -> Vec<Q2EntityState> {
    wide.iter().map(narrow_entity_state).collect()
}

/// Widen a player state to the Q2Pro shape (fog/clientnum default).
pub fn widen_player_state(narrow: &Q2PlayerState) -> Q2ProPlayerState {
    Q2ProPlayerState {
        base: narrow.clone(),
        fog: crate::q2pro_scalars::Q2ProFog {
            color: [0; 3],
            density: 0,
            sky_factor: 0,
            height_density: 0,
            height_falloff: 0,
            height_start_color: [0; 3],
            height_end_color: [0; 3],
            height_start_distance: 0,
            height_end_distance: 0,
        },
        clientnum: 0,
    }
}

/// Narrow a Q2Pro player state (fog/clientnum are not represented).
pub fn narrow_player_state(wide: &Q2ProPlayerState) -> Q2PlayerState {
    wide.base.clone()
}

/// `SizeBuf` -> `Q2SzBuf` bridge for the rerelease leg.
/// `Q2SzBuf` is fixed-capacity, so the bridge reserves headroom.
pub fn sizebuf_to_q2szbuf(src: &SizeBuf) -> Q2SzBuf {
    let offset = src.offset;
    let mut data = src.bytes().to_vec();
    let capacity = offset + 1_048_576;
    data.resize(capacity, 0);
    Q2SzBuf {
        allowoverflow: false,
        overflowed: false,
        data,
        maxsize: capacity,
        cursize: offset,
        readcount: 0,
    }
}

/// `Q2SzBuf` -> `SizeBuf` bridge (standalone copy).
pub fn q2szbuf_to_sizebuf(src: &Q2SzBuf) -> SizeBuf {
    let capacity = src.maxsize.max(1).max(src.cursize);
    let mut out = SizeBuf::new(capacity);
    out.data[..src.cursize].copy_from_slice(&src.data[..src.cursize]);
    out.offset = src.cursize;
    out
}

/// Append the unread tail of `src` (from `dst.offset` onward) to `dst`.
pub fn append_q2szbuf_to_sizebuf(src: &Q2SzBuf, dst: &mut SizeBuf) {
    if src.cursize <= dst.offset {
        return;
    }
    for &byte in &src.data[dst.offset..src.cursize] {
        dst.write_byte(byte);
    }
}

/// Build a readable `Q2SzBuf` over a reader's unread remainder.
pub fn q2szbuf_from_message_reader(reader: &MessageReader<'_>) -> Q2SzBuf {
    let total = reader.len();
    let offset = reader.offset.min(total);
    let data = reader.data_slice(offset, total).to_vec();
    let len = data.len();
    Q2SzBuf {
        allowoverflow: false,
        overflowed: false,
        data,
        maxsize: len,
        cursize: len,
        readcount: 0,
    }
}

/// Advance `reader` by whatever `buf` consumed, flagging truncation.
pub fn advance_message_reader(reader: &mut MessageReader<'_>, buf: &Q2SzBuf) {
    if buf.readcount > buf.cursize {
        reader.badread = true;
    }
    reader.offset = (reader.offset + buf.readcount).min(reader.len());
}

/// Stateful Q2 frame codec (`Q2WireCodec` in `codec.ts`).
///
/// The caller drives the opcode first (`opcode`) so the R1/Q2Pro
/// extrabits are pending before `read_frame_header`; the header
/// stores the split extraflags for `read_frame_playerstate`. The
/// rerelease pending word lives in its inner `RereleaseFrameCodec`.
pub struct Q2FrameCodec {
    protocol: Q2ChannelProtocol,
    q2pro: Q2ProCodec,
    rerelease: RereleaseFrameCodec,
    pending_opcode_extrabits: u8,
    pending_extraflags: u8,
    vanilla_bitcounts: [i32; 32],
}

impl Q2FrameCodec {
    /// `new Q2WireCodec(protocol)` (non-KEX dispatch).
    pub fn new(protocol: Q2ChannelProtocol) -> Self {
        Self {
            protocol,
            q2pro: Q2ProCodec::new(),
            rerelease: RereleaseFrameCodec::new(),
            pending_opcode_extrabits: 0,
            pending_extraflags: 0,
            vanilla_bitcounts: [0; 32],
        }
    }

    /// Non-KEX protocol for this codec.
    pub fn protocol(&self) -> Q2ChannelProtocol {
        self.protocol
    }

    /// Selected codec name (`Q2WireCodec` constructor switch).
    pub fn codec_kind(&self) -> &'static str {
        match self.protocol.kind {
            Q2ChannelProtocolKind::Classic => "vanilla",
            Q2ChannelProtocolKind::R1q2 => "r1q2",
            Q2ChannelProtocolKind::Q2pro => "q2pro",
            Q2ChannelProtocolKind::Rerelease => "rerelease",
            Q2ChannelProtocolKind::PrivateClassic => "private-classic",
            Q2ChannelProtocolKind::Kex | Q2ChannelProtocolKind::KexDemo => "kex",
        }
    }

    /// True for KEX wires (refused by the frame dispatch).
    pub fn is_kex(&self) -> bool {
        matches!(
            self.protocol.kind,
            Q2ChannelProtocolKind::Kex | Q2ChannelProtocolKind::KexDemo
        )
    }

    /// R1Q2 minor version from the protocol identity (1903..1905).
    pub fn r1_minor_version(&self) -> i32 {
        self.protocol.version as i32
    }

    /// `q2proRevision` (`codec.ts`).
    pub fn q2pro_revision(&self) -> i64 {
        self.q2pro.features.revision
    }

    /// Negotiated Q2Pro flags.
    pub fn q2pro_flags(&self) -> i64 {
        self.q2pro.features.flags
    }

    /// `q2proExtended` (`codec.ts`).
    pub fn q2pro_extended(&self) -> bool {
        self.protocol.kind == Q2ChannelProtocolKind::Q2pro
            && q2pro_extensions(self.q2pro.features.revision, self.q2pro.features.flags)
    }

    /// `q2proExtendedV2` (`codec.ts`).
    pub fn q2pro_extended_v2(&self) -> bool {
        self.protocol.kind == Q2ChannelProtocolKind::Q2pro
            && q2pro_extensions_v2(self.q2pro.features.revision, self.q2pro.features.flags)
    }

    /// `acceptQ2ProFeatures` (`codec.ts`). The wire minor (`36`)
    /// is not the feature revision, so only the kind + flag width
    /// are validated (divergence from TS, see module doc).
    pub fn accept_q2pro_features(&mut self, revision: i64, flags: i64) -> Result<(), String> {
        if self.protocol.kind != Q2ChannelProtocolKind::Q2pro || !(0..=65535).contains(&flags) {
            return Err(
                "Recorded Q2PRO features disagree with protocol identity".to_string(),
            );
        }
        self.q2pro.features.revision = revision;
        self.q2pro.features.flags = flags;
        Ok(())
    }

    /// `opcode` (`codec.ts`): masks to five bits and, for R1/Q2Pro,
    /// captures the top three bits as pending extrabits.
    pub fn opcode(&mut self, raw: u8) -> u8 {
        match self.protocol.kind {
            Q2ChannelProtocolKind::R1q2 | Q2ChannelProtocolKind::Q2pro => {
                self.pending_opcode_extrabits = raw & 0xe0;
                raw & 31
            }
            _ => raw,
        }
    }

    /// Pending opcode extrabits (`raw & 0xe0`).
    pub fn pending_opcode_extrabits(&self) -> u8 {
        self.pending_opcode_extrabits
    }

    /// Pending frame extraflags (R1/Q2Pro header -> playerstate).
    pub fn pending_extraflags(&self) -> u8 {
        self.pending_extraflags
    }

    /// Rerelease pending extraflags word.
    pub fn rerelease_pending_extraflags(&self) -> i32 {
        self.rerelease.pending_extraflags
    }

    /// Vanilla entity-bit diagnostic counters.
    pub fn bit_counts(&self) -> &[i32; 32] {
        &self.vanilla_bitcounts
    }

    fn kex_error() -> String {
        "Q2 KEX frame needs the kex_* codecs, not the frame codec dispatch".to_string()
    }

    /// `readFrameHeader` (non-KEX dispatch).
    pub fn read_frame_header(
        &mut self,
        areabits: &mut [u8],
        read_suppress_byte: bool,
        reader: &mut MessageReader<'_>,
    ) -> Result<Q2FrameHeader, String> {
        match self.protocol.kind {
            Q2ChannelProtocolKind::Classic => Ok(read_vanilla_frame_header(
                areabits,
                read_suppress_byte,
                reader,
            )),
            Q2ChannelProtocolKind::R1q2 => {
                let encoded = reader.long();
                let offset = ((encoded as u32) >> 27) as i32;
                let serverframe = encoded & 0x07ff_ffff;
                let deltaframe = if offset == 31 {
                    -1
                } else {
                    serverframe - offset
                };
                let high = (self.pending_opcode_extrabits >> 1) as u16;
                self.pending_opcode_extrabits = 0;
                let suppress_raw = reader.byte();
                let extraflags = high | (((suppress_raw & 0xf0) >> 4) as u16);
                self.pending_extraflags = extraflags as u8;
                let len = reader.byte();
                self.copy_areabits(areabits, len, reader);
                Ok(Q2FrameHeader {
                    serverframe,
                    deltaframe,
                    suppress_count: suppress_raw & 0x0f,
                    area_bytes: len,
                })
            }
            Q2ChannelProtocolKind::Q2pro => {
                let encoded = reader.long();
                let offset = ((encoded as u32) >> 27) as i32;
                let serverframe = encoded & 0x07ff_ffff;
                let deltaframe = if offset == 31 {
                    -1
                } else {
                    serverframe - offset
                };
                let high = (((self.pending_opcode_extrabits >> 1) & 0x70) as u64) as u8;
                self.pending_opcode_extrabits = 0;
                let suppress_raw = reader.byte();
                let extraflags = high | ((suppress_raw & 0xf0) >> 4);
                self.pending_extraflags = extraflags;
                let len = reader.byte();
                self.copy_areabits(areabits, len, reader);
                Ok(Q2FrameHeader {
                    serverframe,
                    deltaframe,
                    suppress_count: suppress_raw & 0x0f,
                    area_bytes: len,
                })
            }
            Q2ChannelProtocolKind::Rerelease | Q2ChannelProtocolKind::PrivateClassic => {
                let mut buf = q2szbuf_from_message_reader(reader);
                let header = self.rerelease.read_frame_header(&mut buf, areabits);
                advance_message_reader(reader, &buf);
                for slot in areabits.iter_mut().skip(header.areabytes.max(0) as usize) {
                    *slot = 0;
                }
                Ok(Q2FrameHeader {
                    serverframe: header.serverframe,
                    deltaframe: header.deltaframe,
                    suppress_count: header.suppress_count as u8,
                    area_bytes: header.areabytes as u8,
                })
            }
            Q2ChannelProtocolKind::Kex | Q2ChannelProtocolKind::KexDemo => {
                Err(Self::kex_error())
            }
        }
    }

    fn copy_areabits(&self, areabits: &mut [u8], len: u8, reader: &mut MessageReader<'_>) {
        for i in 0..len as usize {
            let byte = reader.byte();
            if let Some(slot) = areabits.get_mut(i) {
                *slot = byte;
            }
        }
        for slot in areabits.iter_mut().skip(len as usize) {
            *slot = 0;
        }
    }

    /// `readFramePlayerstate` (non-KEX dispatch).
    pub fn read_frame_playerstate(
        &mut self,
        from: &Q2PlayerState,
        to: &mut Q2PlayerState,
        reader: &mut MessageReader<'_>,
    ) -> Result<usize, String> {
        match self.protocol.kind {
            Q2ChannelProtocolKind::Classic => read_vanilla_frame_playerstate(from, to, reader)
                .map_err(|error| error.to_string()),
            Q2ChannelProtocolKind::R1q2 => {
                let start = reader.offset;
                *to = from.clone();
                let flags = reader.short() as u16;
                let extraflags = self.pending_extraflags as u16;
                self.read_r1_player_fields(reader, to, flags, extraflags);
                Ok(reader.offset - start)
            }
            Q2ChannelProtocolKind::Q2pro => {
                let start = reader.offset;
                self.read_q2pro_player_fields(from, to, reader);
                Ok(reader.offset - start)
            }
            Q2ChannelProtocolKind::Rerelease | Q2ChannelProtocolKind::PrivateClassic => {
                let mut buf = q2szbuf_from_message_reader(reader);
                self.rerelease
                    .read_frame_playerstate(&mut buf, from, to);
                advance_message_reader(reader, &buf);
                Ok(buf.readcount)
            }
            Q2ChannelProtocolKind::Kex | Q2ChannelProtocolKind::KexDemo => {
                Err(Self::kex_error())
            }
        }
    }

    /// `readPacketEntitiesBegin` (no-op except vanilla).
    pub fn read_packet_entities_begin(
        &self,
        reader: &mut MessageReader<'_>,
    ) -> Result<(), String> {
        match self.protocol.kind {
            Q2ChannelProtocolKind::Classic => {
                read_vanilla_packet_begin(reader).map_err(|error| error.to_string())
            }
            Q2ChannelProtocolKind::Kex | Q2ChannelProtocolKind::KexDemo => {
                Err(Self::kex_error())
            }
            _ => Ok(()),
        }
    }

    /// `readEntityBits` for the `SizeBuf` carriers.
    pub fn read_entity_bits(
        &mut self,
        reader: &mut MessageReader<'_>,
    ) -> Result<(u16, u32), String> {
        match self.protocol.kind {
            Q2ChannelProtocolKind::Classic => Ok(read_vanilla_entity_bits(
                reader,
                &mut self.vanilla_bitcounts,
            )),
            Q2ChannelProtocolKind::R1q2 => Ok(read_r1q2_entity_bits(reader)),
            Q2ChannelProtocolKind::Q2pro => Ok(read_q2pro_entity_bits(reader)),
            Q2ChannelProtocolKind::Rerelease | Q2ChannelProtocolKind::PrivateClassic => Err(
                "Rerelease entity bits use read_entity_bits_wide".to_string(),
            ),
            Q2ChannelProtocolKind::Kex | Q2ChannelProtocolKind::KexDemo => {
                Err(Self::kex_error())
            }
        }
    }

    /// `readEntityBits` for the rerelease wire (wide bits).
    pub fn read_entity_bits_wide(
        &self,
        reader: &mut MessageReader<'_>,
    ) -> Result<(i32, u64), String> {
        match self.protocol.kind {
            Q2ChannelProtocolKind::Rerelease | Q2ChannelProtocolKind::PrivateClassic => {
                let mut buf = q2szbuf_from_message_reader(reader);
                let result = read_entity_bits_wide(&mut buf);
                advance_message_reader(reader, &buf);
                Ok(result)
            }
            Q2ChannelProtocolKind::Kex | Q2ChannelProtocolKind::KexDemo => {
                Err(Self::kex_error())
            }
            _ => Err("read_entity_bits_wide needs the rerelease wire".to_string()),
        }
    }

    /// `readDeltaEntity` for the `SizeBuf` carriers.
    pub fn read_delta_entity(
        &self,
        from: &Q2EntityState,
        to: &mut Q2EntityState,
        number: u16,
        bits: u32,
        reader: &mut MessageReader<'_>,
    ) -> Result<(), String> {
        match self.protocol.kind {
            Q2ChannelProtocolKind::Classic => {
                read_vanilla_delta_entity(from, to, number, bits, reader);
                Ok(())
            }
            Q2ChannelProtocolKind::R1q2 => {
                read_r1q2_delta_entity(
                    reader,
                    from,
                    to,
                    number,
                    bits,
                    self.r1_minor_version(),
                );
                Ok(())
            }
            Q2ChannelProtocolKind::Q2pro => {
                let from_wide = widen_entity_state(from);
                let mut to_wide = widen_entity_state(from);
                crate::q2pro_entity::read_q2pro_entity(
                    reader,
                    self.q2pro.features.revision,
                    self.q2pro.features.flags,
                    &from_wide,
                    &mut to_wide,
                    number as i32,
                    bits,
                );
                *to = narrow_entity_state(&to_wide);
                Ok(())
            }
            Q2ChannelProtocolKind::Rerelease | Q2ChannelProtocolKind::PrivateClassic => Err(
                "Rerelease entity deltas use read_delta_entity_wide".to_string(),
            ),
            Q2ChannelProtocolKind::Kex | Q2ChannelProtocolKind::KexDemo => {
                Err(Self::kex_error())
            }
        }
    }

    /// `readDeltaEntity` for the rerelease wire (wide bits).
    pub fn read_delta_entity_wide(
        &self,
        from: &WideEntityState,
        to: &mut WideEntityState,
        number: i32,
        bits: u64,
        reader: &mut MessageReader<'_>,
    ) -> Result<(), String> {
        match self.protocol.kind {
            Q2ChannelProtocolKind::Rerelease | Q2ChannelProtocolKind::PrivateClassic => {
                let mut buf = q2szbuf_from_message_reader(reader);
                read_rerelease_delta_entity(&mut buf, from, to, number, bits);
                advance_message_reader(reader, &buf);
                Ok(())
            }
            Q2ChannelProtocolKind::Kex | Q2ChannelProtocolKind::KexDemo => {
                Err(Self::kex_error())
            }
            _ => Err("read_delta_entity_wide needs the rerelease wire".to_string()),
        }
    }

    fn read_r1_player_fields(
        &self,
        reader: &mut MessageReader<'_>,
        to: &mut Q2PlayerState,
        flags: u16,
        extraflags: u16,
    ) {
        const PS_M_TYPE: u16 = 1 << 0;
        const PS_M_ORIGIN: u16 = 1 << 1;
        const PS_M_VELOCITY: u16 = 1 << 2;
        const PS_M_TIME: u16 = 1 << 3;
        const PS_M_FLAGS: u16 = 1 << 4;
        const PS_M_GRAVITY: u16 = 1 << 5;
        const PS_M_DELTA_ANGLES: u16 = 1 << 6;
        const PS_VIEWOFFSET: u16 = 1 << 7;
        const PS_VIEWANGLES: u16 = 1 << 8;
        const PS_KICKANGLES: u16 = 1 << 9;
        const PS_BLEND: u16 = 1 << 10;
        const PS_FOV: u16 = 1 << 11;
        const PS_WEAPONINDEX: u16 = 1 << 12;
        const PS_WEAPONFRAME: u16 = 1 << 13;
        const PS_RDFLAGS: u16 = 1 << 14;
        const EPS_GUNOFFSET: u16 = 1;
        const EPS_GUNANGLES: u16 = 2;
        const EPS_M_VELOCITY2: u16 = 4;
        const EPS_M_ORIGIN2: u16 = 8;
        const EPS_VIEWANGLE2: u16 = 16;
        const EPS_STATS: u16 = 32;
        if flags & PS_M_TYPE != 0 {
            to.pmove.pm_type = reader.byte() as i32;
        }
        if flags & PS_M_ORIGIN != 0 {
            to.pmove.origin[0] = reader.short() as i32;
            to.pmove.origin[1] = reader.short() as i32;
        }
        if extraflags & EPS_M_ORIGIN2 != 0 {
            to.pmove.origin[2] = reader.short() as i32;
        }
        if flags & PS_M_VELOCITY != 0 {
            to.pmove.velocity[0] = reader.short() as i32;
            to.pmove.velocity[1] = reader.short() as i32;
        }
        if extraflags & EPS_M_VELOCITY2 != 0 {
            to.pmove.velocity[2] = reader.short() as i32;
        }
        if flags & PS_M_TIME != 0 {
            to.pmove.pm_time = reader.byte() as i32;
        }
        if flags & PS_M_FLAGS != 0 {
            to.pmove.pm_flags = reader.byte() as i32;
        }
        if flags & PS_M_GRAVITY != 0 {
            to.pmove.gravity = reader.short() as i32;
        }
        if flags & PS_M_DELTA_ANGLES != 0 {
            for axis in &mut to.pmove.delta_angles {
                *axis = reader.short();
            }
        }
        if flags & PS_VIEWOFFSET != 0 {
            for axis in &mut to.viewoffset {
                *axis = reader.char() as f32 * 0.25;
            }
        }
        if flags & PS_VIEWANGLES != 0 {
            to.viewangles[0] = reader.short() as f32 * (360.0 / 65536.0);
            to.viewangles[1] = reader.short() as f32 * (360.0 / 65536.0);
        }
        if extraflags & EPS_VIEWANGLE2 != 0 {
            to.viewangles[2] = reader.short() as f32 * (360.0 / 65536.0);
        }
        if flags & PS_KICKANGLES != 0 {
            for axis in &mut to.kick_angles {
                *axis = reader.char() as f32 * 0.25;
            }
        }
        if flags & PS_WEAPONINDEX != 0 {
            to.gunindex = reader.byte() as i32;
        }
        if flags & PS_WEAPONFRAME != 0 {
            to.gunframe = reader.byte() as i32;
        }
        if extraflags & EPS_GUNOFFSET != 0 {
            for axis in &mut to.gunoffset {
                *axis = reader.char() as f32 * 0.25;
            }
        }
        if extraflags & EPS_GUNANGLES != 0 {
            for axis in &mut to.gunangles {
                *axis = reader.char() as f32 * 0.25;
            }
        }
        if flags & PS_BLEND != 0 {
            for axis in &mut to.blend {
                *axis = reader.byte() as f32 / 255.0;
            }
        }
        if flags & PS_FOV != 0 {
            to.fov = reader.byte() as i32;
        }
        if flags & PS_RDFLAGS != 0 {
            to.rdflags = reader.byte() as i32;
        }
        if extraflags & EPS_STATS != 0 {
            let statbits = reader.long() as u32;
            for i in 0..32 {
                if statbits & (1u32 << i) != 0 && i < to.stats.len() {
                    // Stats are assigned (see module divergence note on the
                    // standalone R1 helper, which discards them).
                    to.stats[i] = reader.short();
                }
            }
        }
    }

    fn read_q2pro_player_fields(
        &self,
        from: &Q2PlayerState,
        to: &mut Q2PlayerState,
        reader: &mut MessageReader<'_>,
    ) {
        const PS_M_TYPE: i64 = 1 << 0;
        const PS_M_ORIGIN: i64 = 1 << 1;
        const PS_M_VELOCITY: i64 = 1 << 2;
        const PS_M_TIME: i64 = 1 << 3;
        const PS_M_FLAGS: i64 = 1 << 4;
        const PS_M_GRAVITY: i64 = 1 << 5;
        const PS_M_DELTA_ANGLES: i64 = 1 << 6;
        const PS_VIEWOFFSET: i64 = 1 << 7;
        const PS_VIEWANGLES: i64 = 1 << 8;
        const PS_KICKANGLES: i64 = 1 << 9;
        const PS_BLEND: i64 = 1 << 10;
        const PS_FOV: i64 = 1 << 11;
        const PS_WEAPONINDEX: i64 = 1 << 12;
        const PS_WEAPONFRAME: i64 = 1 << 13;
        const PS_RDFLAGS: i64 = 1 << 14;
        const EPS_GUNOFFSET: i64 = 1;
        const EPS_GUNANGLES: i64 = 2;
        const EPS_M_VELOCITY2: i64 = 4;
        const EPS_M_ORIGIN2: i64 = 8;
        const EPS_VIEWANGLE2: i64 = 16;
        const EPS_STATS: i64 = 32;
        let flags = reader.short() as i64 & 0xffff;
        let flags = if flags & 0x8000 != 0 {
            flags | ((reader.byte() as i64) << 16)
        } else {
            flags
        };
        let extraflags = self.pending_extraflags as i64;
        let from_wide = widen_player_state(from);
        let mut to_wide = from_wide.clone();
        let v2 = q2pro_extensions_v2(
            self.q2pro.features.revision,
            self.q2pro.features.flags,
        );
        let extended = q2pro_extensions(
            self.q2pro.features.revision,
            self.q2pro.features.flags,
        );
        let previous = from_wide.base.pmove.origin;
        let previous_vel = from_wide.base.pmove.velocity;
        if flags & PS_M_TYPE != 0 {
            to_wide.base.pmove.pm_type = reader.byte() as i32;
        }
        if flags & PS_M_ORIGIN != 0 {
            to_wide.base.pmove.origin[0] = if v2 {
                read_q2pro_int23(reader, previous[0])
            } else {
                reader.short() as i32
            };
            to_wide.base.pmove.origin[1] = if v2 {
                read_q2pro_int23(reader, previous[1])
            } else {
                reader.short() as i32
            };
        }
        if extraflags & EPS_M_ORIGIN2 != 0 {
            to_wide.base.pmove.origin[2] = if v2 {
                read_q2pro_int23(reader, previous[2])
            } else {
                reader.short() as i32
            };
        }
        if flags & PS_M_VELOCITY != 0 {
            to_wide.base.pmove.velocity[0] = if v2 {
                read_q2pro_int23(reader, previous_vel[0])
            } else {
                reader.short() as i32
            };
            to_wide.base.pmove.velocity[1] = if v2 {
                read_q2pro_int23(reader, previous_vel[1])
            } else {
                reader.short() as i32
            };
        }
        if extraflags & EPS_M_VELOCITY2 != 0 {
            to_wide.base.pmove.velocity[2] = if v2 {
                read_q2pro_int23(reader, previous_vel[2])
            } else {
                reader.short() as i32
            };
        }
        if flags & PS_M_TIME != 0 {
            to_wide.base.pmove.pm_time = if v2 {
                reader.short() as i32
            } else {
                reader.byte() as i32
            };
        }
        if flags & PS_M_FLAGS != 0 {
            to_wide.base.pmove.pm_flags = if v2 {
                reader.short() as i32
            } else {
                reader.byte() as i32
            };
        }
        if flags & PS_M_GRAVITY != 0 {
            to_wide.base.pmove.gravity = reader.short() as i32;
        }
        if flags & PS_M_DELTA_ANGLES != 0 {
            for axis in &mut to_wide.base.pmove.delta_angles {
                *axis = reader.short();
            }
        }
        if flags & PS_VIEWOFFSET != 0 {
            for axis in &mut to_wide.base.viewoffset {
                *axis = reader.char() as f32 * 0.25;
            }
        }
        if flags & PS_VIEWANGLES != 0 {
            to_wide.base.viewangles[0] = reader.short() as f32 * (360.0 / 65536.0);
            to_wide.base.viewangles[1] = reader.short() as f32 * (360.0 / 65536.0);
        }
        if extraflags & EPS_VIEWANGLE2 != 0 {
            to_wide.base.viewangles[2] = reader.short() as f32 * (360.0 / 65536.0);
        }
        if flags & PS_KICKANGLES != 0 {
            for axis in &mut to_wide.base.kick_angles {
                *axis = reader.char() as f32 * 0.25;
            }
        }
        if flags & PS_WEAPONINDEX != 0 {
            if extended {
                let packed = reader.short() as u16;
                to_wide.base.gunindex = (packed & 0x1fff) as i32;
                to_wide.base.gunskin = ((packed >> 13) & 0x7) as i32;
            } else {
                to_wide.base.gunindex = reader.byte() as i32;
            }
        }
        if flags & PS_WEAPONFRAME != 0 {
            to_wide.base.gunframe = reader.byte() as i32;
        }
        if extraflags & EPS_GUNOFFSET != 0 {
            for axis in &mut to_wide.base.gunoffset {
                *axis = reader.char() as f32 * 0.25;
            }
        }
        if extraflags & EPS_GUNANGLES != 0 {
            for axis in &mut to_wide.base.gunangles {
                *axis = reader.char() as f32 * 0.25;
            }
        }
        if flags & PS_BLEND != 0 {
            if v2 {
                let bits = reader.byte();
                for i in 0..4 {
                    if bits & (1 << i) != 0 {
                        to_wide.base.blend[i] = reader.byte() as f32 / 255.0;
                    }
                }
                for i in 0..4 {
                    if bits & (16 << i) != 0 {
                        to_wide.base.damage_blend[i] = reader.byte() as f32 / 255.0;
                    }
                }
            } else {
                for axis in &mut to_wide.base.blend {
                    *axis = reader.byte() as f32 / 255.0;
                }
            }
        }
        if flags & PS_FOV != 0 {
            to_wide.base.fov = reader.byte() as i32;
        }
        if flags & PS_RDFLAGS != 0 {
            to_wide.base.rdflags = reader.byte() as i32;
        }
        if extraflags & EPS_STATS != 0 {
            let statbits = if v2 {
                read_q2pro_var64(reader).unwrap_or(0)
            } else {
                (reader.long() as u32) as u64
            };
            let n = if v2 { 64 } else { 32 };
            for i in 0..n {
                if statbits & (1u64 << i) != 0 && i < to_wide.base.stats.len() {
                    to_wide.base.stats[i] = reader.short();
                }
            }
        }
        if extraflags & 64 != 0 {
            to_wide.clientnum = if self.q2pro.features.revision >= 1022 {
                reader.short() as i32
            } else {
                reader.byte() as i32
            };
        }
        if flags & 0x18000 != 0 {
            to_wide.fog = read_q2pro_fog(reader, &to_wide.fog);
        }
        *to = narrow_player_state(&to_wide);
    }

    /// `writeFrame` (non-KEX dispatch). Takes `&self` so the
    /// entity closure may borrow the codec for entity writes.
    pub fn write_frame(
        &self,
        params: &Q2FrameWriteParams<'_>,
        write_entities: &mut dyn FnMut(&mut SizeBuf),
        writer: &mut SizeBuf,
    ) -> Result<usize, String> {
        let start = writer.offset;
        match self.protocol.kind {
            Q2ChannelProtocolKind::Classic => {
                Ok(write_vanilla_frame(params, write_entities, writer))
            }
            Q2ChannelProtocolKind::R1q2 => {
                write_r1q2_frame(writer, params, write_entities);
                Ok(writer.offset - start)
            }
            Q2ChannelProtocolKind::Q2pro => {
                let from_owned;
                let from_narrow = match params.ps_from {
                    Some(player) => player,
                    None => {
                        from_owned = Q2PlayerState::default();
                        &from_owned
                    }
                };
                let from_wide = widen_player_state(from_narrow);
                let to_wide = widen_player_state(params.ps_to);
                let delta = encode_q2pro_player_delta(
                    &self.q2pro.features,
                    &from_wide,
                    &to_wide,
                );
                self.q2pro.write_frame_header(
                    writer,
                    params.framenum,
                    params.lastframe,
                    params.suppress_count,
                    params.areabits,
                    delta.flags,
                    delta.extraflags,
                );
                write_q2pro_player_body(
                    &self.q2pro.features,
                    writer,
                    &from_wide,
                    &to_wide,
                    &delta,
                );
                write_entities(writer);
                Ok(writer.offset - start)
            }
            Q2ChannelProtocolKind::Rerelease | Q2ChannelProtocolKind::PrivateClassic => {
                let mut buf = sizebuf_to_q2szbuf(writer);
                // Write-side pending is unused (read overwrites it), so
                // write through a clone to keep `write_frame` as `&self`.
                let mut rerelease = self.rerelease.clone();
                rerelease
                    .write_frame(
                        &mut buf,
                        params.framenum,
                        params.lastframe,
                        params.suppress_count as i32,
                        params.areabits,
                        params.ps_from,
                        params.ps_to,
                    )
                    .map_err(|error| error.to_string())?;
                let mut tmp = SizeBuf::new(65536);
                write_entities(&mut tmp);
                if !tmp.bytes().is_empty() {
                    sz_write(&mut buf, tmp.bytes()).map_err(|error| error.to_string())?;
                }
                append_q2szbuf_to_sizebuf(&buf, writer);
                Ok(writer.offset - start)
            }
            Q2ChannelProtocolKind::Kex | Q2ChannelProtocolKind::KexDemo => {
                Err(Self::kex_error())
            }
        }
    }

    /// `writeDeltaEntity` for the `SizeBuf` carriers.
    pub fn write_delta_entity(
        &self,
        from: &Q2EntityState,
        to: &Q2EntityState,
        force: bool,
        new_entity: bool,
        writer: &mut SizeBuf,
    ) -> Result<bool, String> {
        match self.protocol.kind {
            Q2ChannelProtocolKind::Classic => write_vanilla_delta_entity(
                from, to, writer, force, new_entity,
            )
            .map(|written| written != 0)
            .map_err(|error| error.to_string()),
            Q2ChannelProtocolKind::R1q2 => write_r1q2_delta_entity(
                writer,
                from,
                to,
                force,
                new_entity,
                self.r1_minor_version(),
            ),
            Q2ChannelProtocolKind::Q2pro => {
                let from_wide = widen_entity_state(from);
                let to_wide = widen_entity_state(to);
                self.q2pro.write_delta_entity(writer, &from_wide, &to_wide, force, new_entity)
            }
            Q2ChannelProtocolKind::Rerelease | Q2ChannelProtocolKind::PrivateClassic => Err(
                "Rerelease entity deltas use write_delta_entity_wide".to_string(),
            ),
            Q2ChannelProtocolKind::Kex | Q2ChannelProtocolKind::KexDemo => {
                Err(Self::kex_error())
            }
        }
    }

    /// `writeDeltaEntity` for the rerelease wire (wide bits).
    pub fn write_delta_entity_wide(
        &self,
        buf: &mut Q2SzBuf,
        from: &WideEntityState,
        to: &WideEntityState,
        force: bool,
        new_entity: bool,
    ) -> Result<(), String> {
        match self.protocol.kind {
            Q2ChannelProtocolKind::Rerelease | Q2ChannelProtocolKind::PrivateClassic => {
                write_rerelease_delta_entity(buf, from, to, force, new_entity)
                    .map_err(|error| error.to_string())
            }
            Q2ChannelProtocolKind::Kex | Q2ChannelProtocolKind::KexDemo => {
                Err(Self::kex_error())
            }
            _ => Err("write_delta_entity_wide needs the rerelease wire".to_string()),
        }
    }

    /// `writeEntityRemove` (non-KEX dispatch).
    pub fn write_entity_remove(&self, oldnum: usize, writer: &mut SizeBuf) {
        match self.protocol.kind {
            Q2ChannelProtocolKind::Classic => write_vanilla_entity_remove(oldnum, writer),
            Q2ChannelProtocolKind::R1q2 => write_r1q2_entity_remove(writer, oldnum),
            Q2ChannelProtocolKind::Q2pro => {
                self.q2pro.write_entity_remove(writer, oldnum as i32)
            }
            Q2ChannelProtocolKind::Rerelease | Q2ChannelProtocolKind::PrivateClassic => {
                let mut buf = sizebuf_to_q2szbuf(writer);
                let _ = crate::q2_rerelease_codec::write_entity_remove(
                    &mut buf,
                    oldnum as i32,
                );
                append_q2szbuf_to_sizebuf(&buf, writer);
            }
            Q2ChannelProtocolKind::Kex | Q2ChannelProtocolKind::KexDemo => {}
        }
    }

    /// `writePacketEntitiesBegin` (vanilla framing byte only).
    pub fn write_packet_entities_begin(&self, writer: &mut SizeBuf) {
        match self.protocol.kind {
            Q2ChannelProtocolKind::Classic => write_vanilla_packet_begin(writer),
            _ => write_r1q2_packet_begin(writer),
        }
    }

    /// `writePacketEntitiesEnd` (`short 0` terminator).
    pub fn write_packet_entities_end(&self, writer: &mut SizeBuf) {
        match self.protocol.kind {
            Q2ChannelProtocolKind::Rerelease | Q2ChannelProtocolKind::PrivateClassic => {
                let mut buf = sizebuf_to_q2szbuf(writer);
                let _ = crate::q2_rerelease_codec::write_packet_entities_end(&mut buf);
                append_q2szbuf_to_sizebuf(&buf, writer);
            }
            _ => {
                write_packet_end(writer);
            }
        }
    }

    /// `writeSpawnBaseline` (non-KEX dispatch).
    pub fn write_spawn_baseline(
        &self,
        base: &Q2EntityState,
        writer: &mut SizeBuf,
    ) -> Result<usize, String> {
        let start = writer.offset;
        match self.protocol.kind {
            Q2ChannelProtocolKind::Classic => write_vanilla_spawn_baseline(base, writer)
                .map_err(|error| error.to_string()),
            Q2ChannelProtocolKind::R1q2 => {
                write_r1q2_spawn_baseline(writer, base, self.r1_minor_version());
                Ok(writer.offset - start)
            }
            Q2ChannelProtocolKind::Q2pro => {
                writer.write_byte(crate::q2_vanilla::Q2_SVC_SPAWNBASELINE);
                let base_wide = widen_entity_state(base);
                let empty = crate::q2pro_entity::EntityState::default();
                self.q2pro.write_delta_entity(writer, &empty, &base_wide, true, true)?;
                Ok(writer.offset - start)
            }
            Q2ChannelProtocolKind::Rerelease | Q2ChannelProtocolKind::PrivateClassic => {
                let mut buf = sizebuf_to_q2szbuf(writer);
                let base_wide = widen_entity_state(base);
                crate::q2_rerelease_codec::write_spawn_baseline(&mut buf, &base_wide)
                    .map_err(|error| error.to_string())?;
                append_q2szbuf_to_sizebuf(&buf, writer);
                Ok(writer.offset - start)
            }
            Q2ChannelProtocolKind::Kex | Q2ChannelProtocolKind::KexDemo => {
                Err(Self::kex_error())
            }
        }
    }

    /// `writePlayerStateDelta` (standalone `svc_playerinfo`).
    pub fn write_player_state_delta(
        &self,
        from: &Q2PlayerState,
        to: &Q2PlayerState,
        writer: &mut SizeBuf,
    ) -> Result<usize, String> {
        match self.protocol.kind {
            Q2ChannelProtocolKind::Classic => {
                Ok(write_vanilla_player_delta(from, to, writer))
            }
            Q2ChannelProtocolKind::R1q2 => {
                let start = writer.offset;
                write_r1q2_player_state_delta(writer, from, to);
                Ok(writer.offset - start)
            }
            Q2ChannelProtocolKind::Q2pro => {
                let start = writer.offset;
                let from_wide = widen_player_state(from);
                let to_wide = widen_player_state(to);
                self.q2pro.write_player_state_delta(writer, &from_wide, &to_wide);
                Ok(writer.offset - start)
            }
            Q2ChannelProtocolKind::Rerelease | Q2ChannelProtocolKind::PrivateClassic => {
                let mut buf = sizebuf_to_q2szbuf(writer);
                crate::q2_rerelease_codec::write_player_state_delta(&mut buf, from, to)
                    .map_err(|error| error.to_string())?;
                let start = writer.offset;
                append_q2szbuf_to_sizebuf(&buf, writer);
                Ok(writer.offset - start)
            }
            Q2ChannelProtocolKind::Kex | Q2ChannelProtocolKind::KexDemo => {
                Err(Self::kex_error())
            }
        }
    }

    /// `readPlayerStateDelta` (standalone; opcode already consumed).
    pub fn read_player_state_delta(
        &self,
        from: &Q2PlayerState,
        to: &mut Q2PlayerState,
        reader: &mut MessageReader<'_>,
    ) -> Result<usize, String> {
        match self.protocol.kind {
            Q2ChannelProtocolKind::Classic => {
                Ok(read_vanilla_player_delta(from, to, reader))
            }
            Q2ChannelProtocolKind::R1q2 => {
                let start = reader.offset;
                read_r1q2_player_state_delta(reader, from, to);
                Ok(reader.offset - start)
            }
            Q2ChannelProtocolKind::Q2pro => {
                let start = reader.offset;
                let from_wide = widen_player_state(from);
                let mut to_wide = widen_player_state(to);
                self.q2pro.read_player_state_delta(reader, &from_wide, &mut to_wide);
                *to = narrow_player_state(&to_wide);
                Ok(reader.offset - start)
            }
            Q2ChannelProtocolKind::Rerelease | Q2ChannelProtocolKind::PrivateClassic => {
                let mut buf = q2szbuf_from_message_reader(reader);
                crate::q2_rerelease_codec::read_player_state_delta(&mut buf, from, to);
                advance_message_reader(reader, &buf);
                Ok(buf.readcount)
            }
            Q2ChannelProtocolKind::Kex | Q2ChannelProtocolKind::KexDemo => {
                Err(Self::kex_error())
            }
        }
    }

    /// `writePacketEntities` (non-KEX dispatch, `frames.ts` merge).
    pub fn write_packet_entities(
        &self,
        old: &[Q2EntityState],
        current: &[Q2EntityState],
        baseline: &dyn Fn(usize) -> Option<Q2EntityState>,
        max_clients: usize,
        writer: &mut SizeBuf,
    ) -> Result<(), String> {
        ordered_check(old)?;
        ordered_check(current)?;
        match self.protocol.kind {
            Q2ChannelProtocolKind::Classic => self.write_packet_narrow(
                old, current, baseline, max_clients, writer,
            ),
            Q2ChannelProtocolKind::R1q2 => self.write_packet_narrow(
                old, current, baseline, max_clients, writer,
            ),
            Q2ChannelProtocolKind::Q2pro => {
                let old_wide = widen_entities(old);
                let current_wide = widen_entities(current);
                let baseline_wide = |number: usize| {
                    baseline(number).map(|state| widen_entity_state(&state))
                };
                self.write_packet_wide(
                    &old_wide,
                    &current_wide,
                    &baseline_wide,
                    max_clients,
                    writer,
                )
            }
            Q2ChannelProtocolKind::Rerelease | Q2ChannelProtocolKind::PrivateClassic => {
                let old_wide = widen_entities(old);
                let current_wide = widen_entities(current);
                let baseline_wide = |number: usize| {
                    baseline(number).map(|state| widen_entity_state(&state))
                };
                let mut buf = sizebuf_to_q2szbuf(writer);
                self.write_packet_wide_szbuf(
                    &mut buf,
                    &old_wide,
                    &current_wide,
                    &baseline_wide,
                    max_clients,
                )?;
                append_q2szbuf_to_sizebuf(&buf, writer);
                Ok(())
            }
            Q2ChannelProtocolKind::Kex | Q2ChannelProtocolKind::KexDemo => {
                Err(Self::kex_error())
            }
        }
    }

    fn write_packet_narrow(
        &self,
        old: &[Q2EntityState],
        current: &[Q2EntityState],
        baseline: &dyn Fn(usize) -> Option<Q2EntityState>,
        max_clients: usize,
        writer: &mut SizeBuf,
    ) -> Result<(), String> {
        if self.protocol.kind == Q2ChannelProtocolKind::Classic {
            // Vanilla framing byte (svc_packetentities); R1 begin is a no-op.
            self.write_packet_entities_begin(writer);
        }
        let mut before = 0usize;
        let mut after = 0usize;
        while before < old.len() || after < current.len() {
            let from = old.get(before);
            let to = current.get(after);
            let old_number = from.map(|entity| entity.number).unwrap_or(usize::MAX);
            let new_number = to.map(|entity| entity.number).unwrap_or(usize::MAX);
            if let (Some(from), Some(to)) = (from, to) {
                if old_number == new_number {
                    self.write_delta_entity(from, to, false, to.number <= max_clients, writer)?;
                    before += 1;
                    after += 1;
                    continue;
                }
            }
            if let Some(to) = to {
                if new_number < old_number {
                    let from = baseline(to.number).unwrap_or_default();
                    self.write_delta_entity(&from, to, true, true, writer)?;
                    after += 1;
                    continue;
                }
            }
            if let Some(from) = from {
                self.write_entity_remove(from.number, writer);
                before += 1;
                continue;
            }
            return Err("Invalid Q2 packet entity merge".to_string());
        }
        self.write_packet_entities_end(writer);
        Ok(())
    }

    fn write_packet_wide(
        &self,
        old: &[WideEntityState],
        current: &[WideEntityState],
        baseline: &dyn Fn(usize) -> Option<WideEntityState>,
        max_clients: usize,
        writer: &mut SizeBuf,
    ) -> Result<(), String> {
        fn ordered(entities: &[WideEntityState]) -> Result<(), String> {
            let mut previous = 0i32;
            for entity in entities {
                if entity.number <= previous || entity.number > 65535 {
                    return Err(
                        "Q2 frame entity numbers must be unique and sorted".to_string(),
                    );
                }
                previous = entity.number;
            }
            Ok(())
        }
        ordered(old)?;
        ordered(current)?;
        let mut before = 0usize;
        let mut after = 0usize;
        while before < old.len() || after < current.len() {
            let from = old.get(before);
            let to = current.get(after);
            let old_number = from.map(|entity| entity.number as usize);
            let new_number = to.map(|entity| entity.number as usize);
            if let (Some(from), Some(to)) = (from, to) {
                if old_number == new_number {
                    let from_narrow = narrow_entity_state(from);
                    let to_narrow = narrow_entity_state(to);
                    self.write_delta_entity(
                        &from_narrow,
                        &to_narrow,
                        false,
                        (to.number as usize) <= max_clients,
                        writer,
                    )?;
                    before += 1;
                    after += 1;
                    continue;
                }
            }
            if let Some(to) = to {
                let new_usize = to.number as usize;
                if new_number.map_or(false, |n| n < old_number.unwrap_or(usize::MAX)) {
                    let from = baseline(new_usize).unwrap_or_default();
                    let from_narrow = narrow_entity_state(&from);
                    let to_narrow = narrow_entity_state(to);
                    self.write_delta_entity(&from_narrow, &to_narrow, true, true, writer)?;
                    after += 1;
                    continue;
                }
            }
            if let Some(from) = from {
                self.write_entity_remove(from.number as usize, writer);
                before += 1;
                continue;
            }
            return Err("Invalid Q2 packet entity merge".to_string());
        }
        self.write_packet_entities_end(writer);
        Ok(())
    }

    fn write_packet_wide_szbuf(
        &self,
        buf: &mut Q2SzBuf,
        old: &[WideEntityState],
        current: &[WideEntityState],
        baseline: &dyn Fn(usize) -> Option<WideEntityState>,
        max_clients: usize,
    ) -> Result<(), String> {
        let mut before = 0usize;
        let mut after = 0usize;
        while before < old.len() || after < current.len() {
            let from = old.get(before);
            let to = current.get(after);
            let old_number = from.map(|entity| entity.number as usize);
            let new_number = to.map(|entity| entity.number as usize);
            if let (Some(from), Some(to)) = (from, to) {
                if old_number == new_number {
                    write_rerelease_delta_entity(
                        buf,
                        from,
                        to,
                        false,
                        (to.number as usize) <= max_clients,
                    )
                    .map_err(|error| error.to_string())?;
                    before += 1;
                    after += 1;
                    continue;
                }
            }
            if let Some(to) = to {
                if new_number.map_or(false, |n| n < old_number.unwrap_or(usize::MAX)) {
                    let from = baseline(to.number as usize).unwrap_or_default();
                    write_rerelease_delta_entity(buf, &from, to, true, true)
                        .map_err(|error| error.to_string())?;
                    after += 1;
                    continue;
                }
            }
            if let Some(from) = from {
                crate::q2_rerelease_codec::write_entity_remove(buf, from.number)
                    .map_err(|error| error.to_string())?;
                before += 1;
                continue;
            }
            return Err("Invalid Q2 packet entity merge".to_string());
        }
        crate::q2_rerelease_codec::write_packet_entities_end(buf)
            .map_err(|error| error.to_string())?;
        Ok(())
    }
}

/// Unique-sorted entity numbers (`ordered` in `frames.ts`).
fn ordered_check(entities: &[Q2EntityState]) -> Result<(), String> {
    let mut previous = 0usize;
    for entity in entities {
        if entity.number <= previous || entity.number > 65535 {
            return Err(
                "Q2 frame entity numbers must be unique and sorted".to_string(),
            );
        }
        previous = entity.number;
    }
    Ok(())
}

/// True when `bits` carries `U_REMOVE`.
pub fn is_remove_bits(bits: u32) -> bool {
    bits & U_REMOVE != 0
}
