// SPDX-License-Identifier: GPL-2.0-or-later
// NEEDS-LIB-REGISTRATION: pub mod q2_frames; in crates/quake-network/src/lib.rs
//! Q2 wire frames (`sv_ents.c` / `cl_ents.c` packet entity merge).
//! Port of `src/network/q2/frames.ts` (`encodeQ2Frame`,
//! `Q2FrameHistory`): the `writePacketEntities` merge itself lives in
//! [`crate::q2_vanilla`] (`write_packet_entities`), the frame header /
//! playerstate / entity kernels in `q2_vanilla` as well.
//!
//! Divergences: TS dispatches through a per-wire codec object; here
//! [`encode_q2_frame`] / [`Q2FrameHistory::read`] take the wire
//! protocol and run the vanilla kernels. KEX/KEX-demo wires use a
//! different playerstate and entity codec with no shared
//! `Q2PlayerState` bridge in-crate (`mvd::PlayerState` plus the
//! `kex_*` kernels own that path), so both functions refuse KEX
//! protocols instead of emitting vanilla bytes on a KEX wire.

use std::collections::{HashMap, VecDeque};

use crate::coord::{MessageReader, SizeBuf};
use crate::q2_channel::{Q2ChannelProtocol, Q2ChannelProtocolKind};
use crate::q2_vanilla::{
    read_delta_entity, read_entity_bits, read_frame_header, read_frame_playerstate,
    read_packet_entities_begin, write_frame, write_packet_entities, Q2EntityState, Q2FrameWriteParams,
    Q2PlayerState, U_REMOVE,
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

/// `encodeQ2Frame` in `src/network/q2/frames.ts` (vanilla arm):
/// writes the frame header, the playerstate delta, and the merged
/// packet entities. KEX wires are refused (see module doc).
pub fn encode_q2_frame(
    protocol: &Q2ChannelProtocol,
    frame: &Q2WireFrame,
    old: Option<&Q2WireFrame>,
    baselines: &HashMap<usize, Q2EntityState>,
    max_clients: usize,
) -> Result<Vec<u8>, String> {
    if is_kex(protocol) {
        return Err(
            "Q2 KEX frame encode needs the kex_* codecs, not the vanilla kernels".to_string(),
        );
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

    /// `read(wire, readSuppressByte)` in `frames.ts` (vanilla arm):
    /// decodes one frame, merging packet entities against the delta
    /// frame, then accepts it. KEX wires are refused (see module doc).
    pub fn read(
        &mut self,
        protocol: &Q2ChannelProtocol,
        reader: &mut MessageReader<'_>,
        read_suppress_byte: bool,
    ) -> Result<Q2WireFrame, String> {
        if is_kex(protocol) {
            return Err(
                "Q2 KEX frame read needs the kex_* codecs, not the vanilla kernels".to_string(),
            );
        }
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
