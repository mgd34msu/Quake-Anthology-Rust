// SPDX-License-Identifier: GPL-2.0-or-later
// NEEDS-LIB-REGISTRATION: pub mod q2_frames; in crates/quake-network/src/lib.rs
//! Q2 wire frames (`sv_ents.c` / `cl_ents.c` packet entity merge).
//! Port of `src/network/q2/frames.ts` (`encodeQ2Frame`,
//! `Q2FrameHistory`): the `writePacketEntities` merge dispatch
//! lives here, over the `q2_vanilla` / `q2_r1_codec` /
//! `q2_pro_codec` / `q2_rerelease_codec` kernels.
//!
//! Divergences: TS dispatches through a per-wire codec object
//! (`Q2WireCodec` + per-context pending state); here the wrappers
//! are functional. [`encode_q2_frame`] / [`Q2FrameHistory::read`]
//! dispatch on the protocol with default codec state, while
//! [`encode_q2_frame_with_q2pro_features`] and
//! [`Q2FrameHistory::read_with_extrabits`] carry explicit state
//! (Q2Pro revision/flags, R1/Q2Pro opcode extrabits), matching
//! the stateful `Q2WireCodec` port in the `q2_frame_codec` module
//! (kept independent so this module compiles before registration).
//! KEX/KEX-demo wires use a different playerstate and entity codec
//! with no shared `Q2PlayerState` bridge in-crate
//! (`mvd::PlayerState` plus the `kex_*` kernels own that path),
//! so all entry points refuse KEX protocols instead of emitting
//! vanilla bytes on a KEX wire.

use std::collections::{HashMap, VecDeque};

use crate::coord::{MessageReader, SizeBuf};
use crate::q2_channel::{Q2ChannelProtocol, Q2ChannelProtocolKind};
use crate::q2_message::{Q2SzBuf, sz_write};
use crate::q2_pro_codec::{
    encode_q2pro_player_delta, write_q2pro_player_body, Q2ProCodec, Q2ProPlayerState,
};
use crate::q2_r1_codec::{
    read_r1q2_delta_entity, read_r1q2_entity_bits, write_r1q2_delta_entity,
    write_r1q2_entity_remove, write_r1q2_frame,
};
use crate::q2_rerelease_codec::{
    read_delta_entity as rerelease_read_delta, read_entity_bits_wide,
    write_delta_entity as rerelease_write_delta, RereleaseFrameCodec,
};
use crate::q2_vanilla::{
    read_delta_entity, read_entity_bits, read_frame_header, read_frame_playerstate,
    read_packet_entities_begin, write_frame, write_packet_entities,
    write_packet_entities_end as write_packet_end, Q2EntityState, Q2FrameHeader,
    Q2FrameWriteParams, Q2PlayerState, U_REMOVE,
};
use crate::q2pro_entity::EntityState as WideEntity;
use crate::q2pro_scalars::{
    q2pro_extensions, q2pro_extensions_v2, read_q2pro_entity_bits, read_q2pro_fog,
    read_q2pro_int23, read_q2pro_var64,
};

/// One split-screen player block in a KEX frame
/// (`Q2WireFrame.splitPlayers` in TS `frames.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2SplitPlayer {
    pub area_bits: Vec<u8>,
    pub player: Q2PlayerState,
}

/// `Q2WireFrame` in `src/network/q2/frames.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2WireFrame {
    pub valid: bool,
    pub server_frame: i32,
    pub delta_frame: i32,
    pub suppressed_count: u8,
    pub area_bits: Vec<u8>,
    pub player: Q2PlayerState,
    pub split_players: Option<Vec<Q2SplitPlayer>>,
    pub entities: Vec<Q2EntityState>,
}

fn is_kex(protocol: &Q2ChannelProtocol) -> bool {
    matches!(
        protocol.kind,
        Q2ChannelProtocolKind::Kex | Q2ChannelProtocolKind::KexDemo
    )
}

/// Widen a vanilla entity to the Q2Pro / rerelease wide shape.
pub fn widen_entity_state(narrow: &Q2EntityState) -> WideEntity {
    WideEntity {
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
pub fn narrow_entity_state(wide: &WideEntity) -> Q2EntityState {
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

/// Widen a slice of entities.
pub fn widen_entities(narrow: &[Q2EntityState]) -> Vec<WideEntity> {
    narrow.iter().map(widen_entity_state).collect()
}

/// Narrow a slice of entities.
pub fn narrow_entities(wide: &[WideEntity]) -> Vec<Q2EntityState> {
    wide.iter().map(narrow_entity_state).collect()
}

fn widen_player_state(narrow: &Q2PlayerState) -> Q2ProPlayerState {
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

fn narrow_player_state(wide: &Q2ProPlayerState) -> Q2PlayerState {
    wide.base.clone()
}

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

fn sizebuf_to_q2szbuf(src: &SizeBuf) -> Q2SzBuf {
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

fn append_q2szbuf_to_sizebuf(src: &Q2SzBuf, dst: &mut SizeBuf) {
    if src.cursize <= dst.offset {
        return;
    }
    for &byte in &src.data[dst.offset..src.cursize] {
        dst.write_byte(byte);
    }
}

fn q2szbuf_from_message_reader(reader: &MessageReader<'_>) -> Q2SzBuf {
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

fn advance_message_reader(reader: &mut MessageReader<'_>, buf: &Q2SzBuf) {
    if buf.readcount > buf.cursize {
        reader.badread = true;
    }
    reader.offset = (reader.offset + buf.readcount).min(reader.len());
}

/// `encodeQ2Frame` in `src/network/q2/frames.ts` (non-KEX dispatch):
/// writes the frame header, the playerstate delta, and the merged
/// packet entities over the selected codec. KEX wires are refused
/// (see module doc).
pub fn encode_q2_frame(
    protocol: &Q2ChannelProtocol,
    frame: &Q2WireFrame,
    old: Option<&Q2WireFrame>,
    baselines: &HashMap<usize, Q2EntityState>,
    max_clients: usize,
) -> Result<Vec<u8>, String> {
    encode_q2_frame_for_wire(protocol, frame, old, baselines, max_clients, None, None)
}

/// `encodeQ2Frame` with explicit Q2Pro feature state.
pub fn encode_q2_frame_with_q2pro_features(
    protocol: &Q2ChannelProtocol,
    frame: &Q2WireFrame,
    old: Option<&Q2WireFrame>,
    baselines: &HashMap<usize, Q2EntityState>,
    max_clients: usize,
    revision: i64,
    flags: i64,
) -> Result<Vec<u8>, String> {
    encode_q2_frame_for_wire(
        protocol, frame, old, baselines, max_clients, Some(revision), Some(flags),
    )
}

fn encode_q2_frame_for_wire(
    protocol: &Q2ChannelProtocol,
    frame: &Q2WireFrame,
    old: Option<&Q2WireFrame>,
    baselines: &HashMap<usize, Q2EntityState>,
    max_clients: usize,
    q2pro_revision: Option<i64>,
    q2pro_flags: Option<i64>,
) -> Result<Vec<u8>, String> {
    if is_kex(protocol) {
        return Err("Q2 KEX frame encode needs the kex_* codecs".to_string());
    }
    let baseline = |number: usize| baselines.get(&number).cloned();
    let old_entities: &[Q2EntityState] = old.map(|frame| frame.entities.as_slice()).unwrap_or(&[]);
    let new_entities = frame.entities.as_slice();
    let mut writer = SizeBuf::new(65536);
    let params = Q2FrameWriteParams {
        framenum: frame.server_frame,
        lastframe: old.map(|frame| frame.server_frame).unwrap_or(-1),
        suppress_count: frame.suppressed_count,
        areabits: &frame.area_bits,
        ps_from: old.map(|frame| &frame.player),
        ps_to: &frame.player,
    };
    match protocol.kind {
        Q2ChannelProtocolKind::Classic => {
            let mut entity_error: Option<String> = None;
            let mut write_entities = |writer: &mut SizeBuf| {
                if let Err(error) = write_packet_entities(
                    old_entities,
                    new_entities,
                    &baseline,
                    max_clients,
                    writer,
                ) {
                    entity_error = Some(error);
                }
            };
            write_frame(&params, &mut write_entities, &mut writer);
            if let Some(error) = entity_error {
                return Err(error);
            }
            Ok(writer.bytes().to_vec())
        }
        Q2ChannelProtocolKind::R1q2 => {
            let minor = protocol.version as i32;
            let mut entity_error: Option<String> = None;
            let mut write_entities = |writer: &mut SizeBuf| {
                if let Err(error) = write_packet_entities_r1(
                    old_entities,
                    new_entities,
                    &baseline,
                    max_clients,
                    minor,
                    writer,
                ) {
                    entity_error = Some(error);
                }
            };
            write_r1q2_frame(&mut writer, &params, &mut write_entities);
            if let Some(error) = entity_error {
                return Err(error);
            }
            Ok(writer.bytes().to_vec())
        }
        Q2ChannelProtocolKind::Q2pro => {
            let mut codec = Q2ProCodec::new();
            if let (Some(revision), Some(flags)) = (q2pro_revision, q2pro_flags) {
                codec.features.revision = revision;
                codec.features.flags = flags;
            }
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
            let delta =
                encode_q2pro_player_delta(&codec.features, &from_wide, &to_wide);
            codec.write_frame_header(
                &mut writer,
                params.framenum,
                params.lastframe,
                params.suppress_count,
                params.areabits,
                delta.flags,
                delta.extraflags,
            );
            write_q2pro_player_body(
                &codec.features,
                &mut writer,
                &from_wide,
                &to_wide,
                &delta,
            );
            let mut entity_error: Option<String> = None;
            {
                let baseline_wide = baseline;
                let mut write_entities = |writer_inner: &mut SizeBuf| {
                    if let Err(error) = write_packet_entities_q2pro(
                        old_entities,
                        new_entities,
                        &baseline_wide,
                        max_clients,
                        &codec,
                        writer_inner,
                    ) {
                        entity_error = Some(error);
                    }
                };
                write_entities(&mut writer);
            }
            if let Some(error) = entity_error {
                return Err(error);
            }
            Ok(writer.bytes().to_vec())
        }
        Q2ChannelProtocolKind::Rerelease | Q2ChannelProtocolKind::PrivateClassic => {
            let mut codec = RereleaseFrameCodec::new();
            let mut buf = sizebuf_to_q2szbuf(&writer);
            codec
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
            write_packet_entities_rerelease(
                old_entities,
                new_entities,
                &baseline,
                max_clients,
                &mut tmp,
            )?;
            if !tmp.bytes().is_empty() {
                let bytes = tmp.bytes().to_vec();
                sz_write(&mut buf, &bytes).map_err(|error| error.to_string())?;
            }
            append_q2szbuf_to_sizebuf(&buf, &mut writer);
            Ok(writer.bytes().to_vec())
        }
        Q2ChannelProtocolKind::Kex | Q2ChannelProtocolKind::KexDemo => Err(
            "Q2 KEX frame encode needs the kex_* codecs".to_string(),
        ),
    }
}

fn write_packet_entities_r1(
    old: &[Q2EntityState],
    current: &[Q2EntityState],
    baseline: &dyn Fn(usize) -> Option<Q2EntityState>,
    max_clients: usize,
    minor: i32,
    writer: &mut SizeBuf,
) -> Result<(), String> {
    ordered_check(old)?;
    ordered_check(current)?;
    let mut before = 0usize;
    let mut after = 0usize;
    while before < old.len() || after < current.len() {
        let from = old.get(before);
        let to = current.get(after);
        let old_number = from.map(|entity| entity.number).unwrap_or(usize::MAX);
        let new_number = to.map(|entity| entity.number).unwrap_or(usize::MAX);
        if let (Some(from), Some(to)) = (from, to) {
            if old_number == new_number {
                write_r1q2_delta_entity(
                    writer,
                    from,
                    to,
                    false,
                    to.number <= max_clients,
                    minor,
                )?;
                before += 1;
                after += 1;
                continue;
            }
        }
        if let Some(to) = to {
            if new_number < old_number {
                let from = baseline(to.number).unwrap_or_default();
                write_r1q2_delta_entity(writer, &from, to, true, true, minor)?;
                after += 1;
                continue;
            }
        }
        if let Some(from) = from {
            write_r1q2_entity_remove(writer, from.number);
            before += 1;
            continue;
        }
        return Err("Invalid Q2 packet entity merge".to_string());
    }
    write_packet_end(writer);
    Ok(())
}

fn write_packet_entities_q2pro(
    old: &[Q2EntityState],
    current: &[Q2EntityState],
    baseline: &dyn Fn(usize) -> Option<Q2EntityState>,
    max_clients: usize,
    codec: &Q2ProCodec,
    writer: &mut SizeBuf,
) -> Result<(), String> {
    ordered_check(old)?;
    ordered_check(current)?;
    let mut before = 0usize;
    let mut after = 0usize;
    while before < old.len() || after < current.len() {
        let from = old.get(before);
        let to = current.get(after);
        let old_number = from.map(|entity| entity.number).unwrap_or(usize::MAX);
        let new_number = to.map(|entity| entity.number).unwrap_or(usize::MAX);
        if let (Some(from), Some(to)) = (from, to) {
            if old_number == new_number {
                let from_wide = widen_entity_state(from);
                let to_wide = widen_entity_state(to);
                codec.write_delta_entity(writer, &from_wide, &to_wide, false, to.number <= max_clients)?;
                before += 1;
                after += 1;
                continue;
            }
        }
        if let Some(to) = to {
            if new_number < old_number {
                let from = baseline(to.number).unwrap_or_default();
                let from_wide = widen_entity_state(&from);
                let to_wide = widen_entity_state(to);
                codec.write_delta_entity(writer, &from_wide, &to_wide, true, true)?;
                after += 1;
                continue;
            }
        }
        if let Some(from) = from {
            codec.write_entity_remove(writer, from.number as i32);
            before += 1;
            continue;
        }
        return Err("Invalid Q2 packet entity merge".to_string());
    }
    write_packet_end(writer);
    Ok(())
}

fn write_packet_entities_rerelease(
    old: &[Q2EntityState],
    current: &[Q2EntityState],
    baseline: &dyn Fn(usize) -> Option<Q2EntityState>,
    max_clients: usize,
    writer: &mut SizeBuf,
) -> Result<(), String> {
    ordered_check(old)?;
    ordered_check(current)?;
    let old_wide = widen_entities(old);
    let current_wide = widen_entities(current);
    let mut buf = sizebuf_to_q2szbuf(writer);
    let mut before = 0usize;
    let mut after = 0usize;
    while before < old_wide.len() || after < current_wide.len() {
        let from = old_wide.get(before);
        let to = current_wide.get(after);
        let old_number = from.map(|entity| entity.number as usize);
        let new_number = to.map(|entity| entity.number as usize);
        if let (Some(from), Some(to)) = (from, to) {
            if old_number == new_number {
                rerelease_write_delta(
                    &mut buf,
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
                let from =
                    baseline(to.number as usize).map(|s| widen_entity_state(&s)).unwrap_or_default();
                rerelease_write_delta(&mut buf, &from, to, true, true)
                    .map_err(|error| error.to_string())?;
                after += 1;
                continue;
            }
        }
        if let Some(from) = from {
            crate::q2_rerelease_codec::write_entity_remove(&mut buf, from.number)
                .map_err(|error| error.to_string())?;
            before += 1;
            continue;
        }
        append_q2szbuf_to_sizebuf(&buf, writer);
        return Err("Invalid Q2 packet entity merge".to_string());
    }
    crate::q2_rerelease_codec::write_packet_entities_end(&mut buf)
        .map_err(|error| error.to_string())?;
    append_q2szbuf_to_sizebuf(&buf, writer);
    Ok(())
}

/// `Q2FrameHistory` in `src/network/q2/frames.ts`: an insertion-ordered
/// ring of decoded frames plus the spawn `baselines` used to rebuild
/// changed entities.
pub struct Q2FrameHistory {
    /// Spawn baselines by entity number (`Q2FrameHistory.baselines`).
    pub baselines: HashMap<usize, Q2EntityState>,
    capacity: usize,
    frames: HashMap<i32, Q2WireFrame>,
    order: VecDeque<i32>,
    bit_counts: [i32; 32],
}

impl Q2FrameHistory {
    /// `new Q2FrameHistory(capacity = 16)`.
    pub fn new(capacity: usize) -> Result<Self, String> {
        if capacity < 1 {
            return Err("Invalid Q2 frame history".to_string());
        }
        Ok(Self {
            baselines: HashMap::new(),
            capacity,
            frames: HashMap::new(),
            order: VecDeque::new(),
            bit_counts: [0; 32],
        })
    }

    /// Ring capacity.
    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// Diagnostic entity-bit counters (vanilla `readEntityBits`).
    pub fn bit_counts(&self) -> &[i32; 32] {
        &self.bit_counts
    }

    /// `get(number)`: the stored frame for a server frame number.
    pub fn get(&self, number: i32) -> Option<&Q2WireFrame> {
        self.frames.get(&number)
    }

    /// `latest()`: the valid frame with the greatest server frame number.
    pub fn latest(&self) -> Option<&Q2WireFrame> {
        let mut latest: Option<&Q2WireFrame> = None;
        for frame in self.frames.values() {
            if !frame.valid {
                continue;
            }
            if latest.map_or(true, |current| frame.server_frame > current.server_frame) {
                latest = Some(frame);
            }
        }
        latest
    }

    /// `clear()`: drops frames and baselines.
    pub fn clear(&mut self) {
        self.frames.clear();
        self.order.clear();
        self.baselines.clear();
    }

    /// `accept(frame)`: stores a frame, evicting the oldest inserted
    /// frames past capacity.
    pub fn accept(&mut self, frame: Q2WireFrame) {
        if !self.frames.contains_key(&frame.server_frame) {
            self.order.push_back(frame.server_frame);
        }
        self.frames.insert(frame.server_frame, frame);
        while self.frames.len() > self.capacity {
            match self.order.pop_front() {
                Some(oldest) => {
                    self.frames.remove(&oldest);
                }
                None => break,
            }
        }
    }

    /// `read(wire, readSuppressByte)` in `frames.ts` (non-KEX dispatch):
    /// decodes one frame, merging packet entities against the delta
    /// frame, then accepts it. KEX wires are refused (see module doc).
    /// R1/Q2Pro frames are decoded with zero opcode extrabits and
    /// default Q2Pro features; use [`Q2FrameHistory::read_with_extrabits`]
    /// when the opcode carried non-zero extrabits or the features
    /// differ.
    pub fn read(
        &mut self,
        protocol: &Q2ChannelProtocol,
        reader: &mut MessageReader<'_>,
        read_suppress_byte: bool,
    ) -> Result<Q2WireFrame, String> {
        self.read_with_extrabits(
            protocol,
            reader,
            read_suppress_byte,
            0,
            crate::q2_pro_codec::Q2PRO_CURRENT,
            0,
        )
    }

    /// `read` with explicit opcode extrabits and Q2Pro features.
    /// `opcode_extrabits` is the raw `opcode & 0xe0` captured by the
    /// dispatcher before the header (`Q2WireCodec.opcode`).
    pub fn read_with_extrabits(
        &mut self,
        protocol: &Q2ChannelProtocol,
        reader: &mut MessageReader<'_>,
        read_suppress_byte: bool,
        opcode_extrabits: u8,
        q2pro_revision: i64,
        q2pro_flags: i64,
    ) -> Result<Q2WireFrame, String> {
        if is_kex(protocol) {
            return Err("Q2 KEX frame read needs the kex_* codecs".to_string());
        }
        match protocol.kind {
            Q2ChannelProtocolKind::Classic => self.read_vanilla(reader, read_suppress_byte),
            Q2ChannelProtocolKind::R1q2 => {
                self.read_r1(reader, opcode_extrabits, protocol.version as i32)
            }
            Q2ChannelProtocolKind::Q2pro => {
                self.read_q2pro(reader, opcode_extrabits, q2pro_revision, q2pro_flags)
            }
            Q2ChannelProtocolKind::Rerelease | Q2ChannelProtocolKind::PrivateClassic => {
                self.read_rerelease(reader)
            }
            Q2ChannelProtocolKind::Kex | Q2ChannelProtocolKind::KexDemo => Err(
                "Q2 KEX frame read needs the kex_* codecs".to_string(),
            ),
        }
    }

    fn read_vanilla(
        &mut self,
        reader: &mut MessageReader<'_>,
        read_suppress_byte: bool,
    ) -> Result<Q2WireFrame, String> {
        let mut area_bits = vec![0u8; 255];
        let header = read_frame_header(&mut area_bits, read_suppress_byte, reader);
        let old = if header.deltaframe > 0 {
            self.frames.get(&header.deltaframe).cloned()
        } else {
            None
        };
        let valid = header.deltaframe <= 0 || old.as_ref().is_some_and(|old| old.valid);
        let mut player = Q2PlayerState::default();
        let default_player = Q2PlayerState::default();
        read_frame_playerstate(
            old.as_ref().map(|old| &old.player).unwrap_or(&default_player),
            &mut player,
            reader,
        )
        .map_err(|error| error.to_string())?;
        read_packet_entities_begin(reader).map_err(|error| error.to_string())?;
        let previous: Vec<Q2EntityState> = old.map(|frame| frame.entities).unwrap_or_default();
        let mut entities: Vec<Q2EntityState> = Vec::new();
        let mut cursor = 0usize;
        loop {
            let (number, bits) = read_entity_bits(reader, &mut self.bit_counts);
            reader.finish()?;
            if number == 0 {
                break;
            }
            while cursor < previous.len() && previous[cursor].number < number as usize {
                let mut unchanged = Q2EntityState::default();
                read_delta_entity(
                    &previous[cursor],
                    &mut unchanged,
                    previous[cursor].number as u16,
                    0,
                    reader,
                );
                entities.push(unchanged);
                cursor += 1;
            }
            if bits & U_REMOVE != 0 {
                // `CL_ParsePacketEntities` prints a mismatch and still
                // steps past the old entity.
                if cursor < previous.len() {
                    cursor += 1;
                }
                continue;
            }
            let matched = cursor < previous.len() && previous[cursor].number == number as usize;
            let from = if matched {
                previous[cursor].clone()
            } else {
                self.baselines.get(&(number as usize)).cloned().unwrap_or_default()
            };
            let mut entity = Q2EntityState::default();
            read_delta_entity(&from, &mut entity, number, bits, reader);
            entities.push(entity);
            if matched {
                cursor += 1;
            }
        }
        while cursor < previous.len() {
            let mut unchanged = Q2EntityState::default();
            read_delta_entity(
                &previous[cursor],
                &mut unchanged,
                previous[cursor].number as u16,
                0,
                reader,
            );
            entities.push(unchanged);
            cursor += 1;
        }
        reader.finish()?;
        let frame = Q2WireFrame {
            valid,
            server_frame: header.serverframe,
            delta_frame: header.deltaframe,
            suppressed_count: header.suppress_count,
            area_bits: area_bits[..header.area_bytes as usize].to_vec(),
            player,
            split_players: None,
            entities,
        };
        self.accept(frame.clone());
        Ok(frame)
    }

    fn read_r1(
        &mut self,
        reader: &mut MessageReader<'_>,
        opcode_extrabits: u8,
        minor: i32,
    ) -> Result<Q2WireFrame, String> {
        let mut area_bits = vec![0u8; 255];
        let header = read_packed_header(reader, opcode_extrabits, false, &mut area_bits);
        let old = if header.deltaframe > 0 {
            self.frames.get(&header.deltaframe).cloned()
        } else {
            None
        };
        let valid = header.deltaframe <= 0 || old.as_ref().is_some_and(|old| old.valid);
        let mut player = Q2PlayerState::default();
        let default_player = Q2PlayerState::default();
        read_r1_frame_playerstate(
            old.as_ref().map(|old| &old.player).unwrap_or(&default_player),
            &mut player,
            header.extraflags,
            reader,
        );
        let previous: Vec<Q2EntityState> = old.map(|frame| frame.entities).unwrap_or_default();
        let mut entities: Vec<Q2EntityState> = Vec::new();
        let mut cursor = 0usize;
        loop {
            let (number, bits) = read_r1q2_entity_bits(reader);
            reader.finish()?;
            if number == 0 {
                break;
            }
            while cursor < previous.len() && previous[cursor].number < number as usize {
                let mut unchanged = Q2EntityState::default();
                read_r1q2_delta_entity(
                    reader,
                    &previous[cursor],
                    &mut unchanged,
                    previous[cursor].number as u16,
                    0,
                    minor,
                );
                entities.push(unchanged);
                cursor += 1;
            }
            if bits & U_REMOVE != 0 {
                if cursor < previous.len() {
                    cursor += 1;
                }
                continue;
            }
            let matched = cursor < previous.len() && previous[cursor].number == number as usize;
            let from = if matched {
                previous[cursor].clone()
            } else {
                self.baselines.get(&(number as usize)).cloned().unwrap_or_default()
            };
            let mut entity = Q2EntityState::default();
            read_r1q2_delta_entity(reader, &from, &mut entity, number, bits, minor);
            entities.push(entity);
            if matched {
                cursor += 1;
            }
        }
        while cursor < previous.len() {
            let mut unchanged = Q2EntityState::default();
            read_r1q2_delta_entity(
                reader,
                &previous[cursor],
                &mut unchanged,
                previous[cursor].number as u16,
                0,
                minor,
            );
            entities.push(unchanged);
            cursor += 1;
        }
        reader.finish()?;
        let frame = Q2WireFrame {
            valid,
            server_frame: header.serverframe,
            delta_frame: header.deltaframe,
            suppressed_count: header.suppress_count,
            area_bits: area_bits[..header.area_bytes as usize].to_vec(),
            player,
            split_players: None,
            entities,
        };
        self.accept(frame.clone());
        Ok(frame)
    }

    fn read_q2pro(
        &mut self,
        reader: &mut MessageReader<'_>,
        opcode_extrabits: u8,
        revision: i64,
        flags: i64,
    ) -> Result<Q2WireFrame, String> {
        let mut area_bits = vec![0u8; 255];
        let header = read_packed_header(reader, opcode_extrabits, true, &mut area_bits);
        let old = if header.deltaframe > 0 {
            self.frames.get(&header.deltaframe).cloned()
        } else {
            None
        };
        let valid = header.deltaframe <= 0 || old.as_ref().is_some_and(|old| old.valid);
        let mut player = Q2PlayerState::default();
        let default_player = Q2PlayerState::default();
        read_q2pro_frame_playerstate(
            old.as_ref().map(|old| &old.player).unwrap_or(&default_player),
            &mut player,
            header.extraflags,
            revision,
            flags,
            reader,
        );
        let previous: Vec<Q2EntityState> = old.map(|frame| frame.entities).unwrap_or_default();
        let mut entities: Vec<Q2EntityState> = Vec::new();
        let mut cursor = 0usize;
        loop {
            let (number, bits) = read_q2pro_entity_bits(reader);
            reader.finish()?;
            if number == 0 {
                break;
            }
            while cursor < previous.len() && previous[cursor].number < number as usize {
                let from_wide = widen_entity_state(&previous[cursor]);
                let mut to_wide = widen_entity_state(&previous[cursor]);
                crate::q2pro_entity::read_q2pro_entity(
                    reader,
                    revision,
                    flags,
                    &from_wide,
                    &mut to_wide,
                    previous[cursor].number as i32,
                    0,
                );
                entities.push(narrow_entity_state(&to_wide));
                cursor += 1;
            }
            if bits & U_REMOVE != 0 {
                if cursor < previous.len() {
                    cursor += 1;
                }
                continue;
            }
            let matched = cursor < previous.len() && previous[cursor].number == number as usize;
            let from_narrow = if matched {
                previous[cursor].clone()
            } else {
                self.baselines.get(&(number as usize)).cloned().unwrap_or_default()
            };
            let from_wide = widen_entity_state(&from_narrow);
            let mut to_wide = from_wide.clone();
            crate::q2pro_entity::read_q2pro_entity(
                reader,
                revision,
                flags,
                &from_wide,
                &mut to_wide,
                number as i32,
                bits,
            );
            entities.push(narrow_entity_state(&to_wide));
            if matched {
                cursor += 1;
            }
        }
        while cursor < previous.len() {
            let from_wide = widen_entity_state(&previous[cursor]);
            let mut to_wide = from_wide.clone();
            crate::q2pro_entity::read_q2pro_entity(
                reader,
                revision,
                flags,
                &from_wide,
                &mut to_wide,
                previous[cursor].number as i32,
                0,
            );
            entities.push(narrow_entity_state(&to_wide));
            cursor += 1;
        }
        reader.finish()?;
        let frame = Q2WireFrame {
            valid,
            server_frame: header.serverframe,
            delta_frame: header.deltaframe,
            suppressed_count: header.suppress_count,
            area_bits: area_bits[..header.area_bytes as usize].to_vec(),
            player,
            split_players: None,
            entities,
        };
        self.accept(frame.clone());
        Ok(frame)
    }

    fn read_rerelease(
        &mut self,
        reader: &mut MessageReader<'_>,
    ) -> Result<Q2WireFrame, String> {
        let mut codec = RereleaseFrameCodec::new();
        let mut area_bits = vec![0u8; 255];
        let header = {
            let mut buf = q2szbuf_from_message_reader(reader);
            let header = codec.read_frame_header(&mut buf, &mut area_bits);
            advance_message_reader(reader, &buf);
            Q2FrameHeader {
                serverframe: header.serverframe,
                deltaframe: header.deltaframe,
                suppress_count: header.suppress_count as u8,
                area_bytes: header.areabytes as u8,
            }
        };
        let old = if header.deltaframe > 0 {
            self.frames.get(&header.deltaframe).cloned()
        } else {
            None
        };
        let valid = header.deltaframe <= 0 || old.as_ref().is_some_and(|old| old.valid);
        let mut player = Q2PlayerState::default();
        let default_player = Q2PlayerState::default();
        {
            let mut buf = q2szbuf_from_message_reader(reader);
            codec.read_frame_playerstate(
                &mut buf,
                old.as_ref().map(|old| &old.player).unwrap_or(&default_player),
                &mut player,
            );
            advance_message_reader(reader, &buf);
        }
        let previous: Vec<Q2EntityState> = old.map(|frame| frame.entities).unwrap_or_default();
        let previous_wide = widen_entities(&previous);
        let mut entities: Vec<Q2EntityState> = Vec::new();
        let mut cursor = 0usize;
        loop {
            let (number, bits) = {
                let mut buf = q2szbuf_from_message_reader(reader);
                let result = read_entity_bits_wide(&mut buf);
                advance_message_reader(reader, &buf);
                result
            };
            reader.finish()?;
            if number == 0 {
                break;
            }
            while cursor < previous_wide.len() && previous_wide[cursor].number < number {
                let mut to_wide = previous_wide[cursor].clone();
                {
                    let mut buf = q2szbuf_from_message_reader(reader);
                    rerelease_read_delta(
                        &mut buf,
                        &previous_wide[cursor],
                        &mut to_wide,
                        previous_wide[cursor].number,
                        0,
                    );
                    advance_message_reader(reader, &buf);
                }
                entities.push(narrow_entity_state(&to_wide));
                cursor += 1;
            }
            if bits & 0x40 != 0 {
                if cursor < previous_wide.len() {
                    cursor += 1;
                }
                continue;
            }
            let matched =
                cursor < previous_wide.len() && previous_wide[cursor].number == number;
            let from_wide = if matched {
                previous_wide[cursor].clone()
            } else {
                self.baselines
                    .get(&(number as usize))
                    .map(widen_entity_state)
                    .unwrap_or_default()
            };
            let mut to_wide = from_wide.clone();
            {
                let mut buf = q2szbuf_from_message_reader(reader);
                rerelease_read_delta(&mut buf, &from_wide, &mut to_wide, number, bits);
                advance_message_reader(reader, &buf);
            }
            entities.push(narrow_entity_state(&to_wide));
            if matched {
                cursor += 1;
            }
        }
        while cursor < previous_wide.len() {
            let mut to_wide = previous_wide[cursor].clone();
            {
                let mut buf = q2szbuf_from_message_reader(reader);
                rerelease_read_delta(
                    &mut buf,
                    &previous_wide[cursor],
                    &mut to_wide,
                    previous_wide[cursor].number,
                    0,
                );
                advance_message_reader(reader, &buf);
            }
            entities.push(narrow_entity_state(&to_wide));
            cursor += 1;
        }
        reader.finish()?;
        let frame = Q2WireFrame {
            valid,
            server_frame: header.serverframe,
            delta_frame: header.deltaframe,
            suppressed_count: header.suppress_count,
            area_bits: area_bits[..header.area_bytes as usize].to_vec(),
            player,
            split_players: None,
            entities,
        };
        self.accept(frame.clone());
        Ok(frame)
    }
}

struct PackedHeader {
    serverframe: i32,
    deltaframe: i32,
    suppress_count: u8,
    area_bytes: u8,
    extraflags: u8,
}

fn read_packed_header(
    reader: &mut MessageReader<'_>,
    opcode_extrabits: u8,
    q2pro: bool,
    areabits: &mut [u8],
) -> PackedHeader {
    let encoded = reader.long();
    let offset = ((encoded as u32) >> 27) as i32;
    let serverframe = encoded & 0x07ff_ffff;
    let deltaframe = if offset == 31 {
        -1
    } else {
        serverframe - offset
    };
    let high = if q2pro {
        ((opcode_extrabits >> 1) & 0x70) as u8
    } else {
        (opcode_extrabits >> 1) as u8
    };
    let suppress_raw = reader.byte();
    let extraflags = high | ((suppress_raw & 0xf0) >> 4);
    let len = reader.byte();
    for i in 0..len as usize {
        let byte = reader.byte();
        if let Some(slot) = areabits.get_mut(i) {
            *slot = byte;
        }
    }
    for slot in areabits.iter_mut().skip(len as usize) {
        *slot = 0;
    }
    PackedHeader {
        serverframe,
        deltaframe,
        suppress_count: suppress_raw & 0x0f,
        area_bytes: len,
        extraflags,
    }
}

fn read_r1_frame_playerstate(
    from: &Q2PlayerState,
    to: &mut Q2PlayerState,
    extraflags: u8,
    reader: &mut MessageReader<'_>,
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
    *to = from.clone();
    let flags = reader.short() as u16;
    let extraflags = extraflags as u16;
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
                to.stats[i] = reader.short();
            }
        }
    }
}

fn read_q2pro_frame_playerstate(
    from: &Q2PlayerState,
    to: &mut Q2PlayerState,
    extraflags: u8,
    revision: i64,
    flags_gate: i64,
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
    let flags_word = reader.short() as i64 & 0xffff;
    let flags = if flags_word & 0x8000 != 0 {
        flags_word | ((reader.byte() as i64) << 16)
    } else {
        flags_word
    };
    let extraflags = extraflags as i64;
    let from_wide = widen_player_state(from);
    let mut to_wide = from_wide.clone();
    let v2 = q2pro_extensions_v2(revision, flags_gate);
    let extended = q2pro_extensions(revision, flags_gate);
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
        to_wide.clientnum = if revision >= 1022 {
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

impl Default for Q2FrameHistory {
    fn default() -> Self {
        Self::new(16).expect("16 is a valid Q2 frame history capacity")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::q2_channel::Q2ChannelProtocol;

    fn test_frame(server_frame: i32, entities: Vec<Q2EntityState>) -> Q2WireFrame {
        Q2WireFrame {
            valid: true,
            server_frame,
            delta_frame: 0,
            suppressed_count: 0,
            area_bits: vec![0xff],
            player: Q2PlayerState::default(),
            split_players: None,
            entities,
        }
    }

    fn entity(number: usize, frame: i32) -> Q2EntityState {
        Q2EntityState {
            number,
            frame,
            ..Q2EntityState::default()
        }
    }

    #[test]
    fn ring_evicts_oldest_and_latest_skips_invalid() {
        let mut history = Q2FrameHistory::new(2).unwrap();
        history.accept(test_frame(1, vec![]));
        let mut second = test_frame(2, vec![]);
        second.valid = false;
        history.accept(second);
        assert_eq!(history.latest().map(|frame| frame.server_frame), Some(1));
        history.accept(test_frame(3, vec![]));
        assert!(history.get(1).is_none());
        assert!(history.get(2).is_some());
        assert!(history.get(3).is_some());
        assert_eq!(history.latest().map(|frame| frame.server_frame), Some(3));
        history.clear();
        assert!(history.get(3).is_none());
        assert!(history.latest().is_none());
    }

    #[test]
    fn rejects_bad_capacity() {
        assert!(Q2FrameHistory::new(0).is_err());
    }

    #[test]
    fn encode_then_read_roundtrips() {
        let protocol = Q2ChannelProtocol::classic();
        let first = test_frame(10, vec![entity(5, 12), entity(9, 3)]);
        let mut history = Q2FrameHistory::new(16).unwrap();
        let baselines = HashMap::new();
        let bytes = encode_q2_frame(&protocol, &first, None, &baselines, 64).unwrap();
        // TS Q2ServerMessageReader consumes svc_frame (20) before history.read.
        assert_eq!(bytes[0], 20);
        let mut reader = MessageReader::new(&bytes[1..]);
        let back = history.read(&protocol, &mut reader, true).unwrap();
        assert_eq!(back.server_frame, 10);
        assert_eq!(back.delta_frame, -1);
        assert_eq!(back.entities, first.entities);
        assert!(back.valid);
        assert_eq!(history.get(10).map(|frame| frame.server_frame), Some(10));
    }

    #[test]
    fn delta_frame_marks_invalid_without_old() {
        let protocol = Q2ChannelProtocol::classic();
        let baselines = HashMap::new();
        let first = test_frame(10, vec![entity(5, 12)]);
        let next = test_frame(11, vec![entity(5, 13)]);
        let bytes = encode_q2_frame(&protocol, &next, Some(&first), &baselines, 64).unwrap();
        // With the delta parent stored, the frame is valid.
        let mut bounded = Q2FrameHistory::new(16).unwrap();
        bounded.accept(first.clone());
        let mut reader = MessageReader::new(&bytes[1..]);
        let back = bounded.read(&protocol, &mut reader, true).unwrap();
        assert!(back.valid);
        assert_eq!(back.entities, next.entities);
        // Without the parent, the delta is invalid.
        let mut orphan = Q2FrameHistory::new(1).unwrap();
        orphan.accept(test_frame(99, vec![]));
        let mut reader = MessageReader::new(&bytes[1..]);
        let back = orphan.read(&protocol, &mut reader, true).unwrap();
        assert!(!back.valid);
    }

    #[test]
    fn kex_protocols_are_refused() {
        let protocol = Q2ChannelProtocol::kex();
        let frame = test_frame(1, vec![]);
        let baselines = HashMap::new();
        assert!(encode_q2_frame(&protocol, &frame, None, &baselines, 64).is_err());
        let mut history = Q2FrameHistory::new(16).unwrap();
        let bytes = [0u8; 16];
        let mut reader = MessageReader::new(&bytes);
        assert!(history.read(&protocol, &mut reader, true).is_err());
    }

    #[test]
    fn unsorted_entities_are_rejected() {
        let protocol = Q2ChannelProtocol::classic();
        let frame = test_frame(1, vec![entity(9, 1), entity(5, 1)]);
        let baselines = HashMap::new();
        assert!(encode_q2_frame(&protocol, &frame, None, &baselines, 64).is_err());
    }
}
