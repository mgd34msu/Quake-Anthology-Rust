// SPDX-License-Identifier: GPL-2.0-or-later
//! Demo playback layers across Q1/Q2/Q3/MVD.
//! Playback side of the assigned demo files: the Q2 dm2 preamble scan
//! and server-demo signon decode from `network/q2/demo.ts` and
//! `network/q2/server-demo.ts`, the Q3 demo-recording lifecycle from
//! `network/q3/recording.ts` (`Q3DemoRecording`), the MVD message
//! framer from `network/q2/mvd-recording.ts` (`MvdMessageFramer`), and
//! the `MvdPlayback` selection rules from `network/q2/mvd-playback.ts`.
//! Already-ported counterparts are not duplicated: Q1 `.dem`/`.qwd`
//! framing + `QuakeWorldDemoPlayback` live in `crate::q1_demo`, Q2 dm2
//! record framing + `recorded_protocol` in `crate::q2_demo`, Q3 demo
//! framing in `crate::q3_demo`, Q3 gamestate seeds in
//! `crate::q3_recording`, and MVD magic/recording/profile in
//! `crate::mvd`. Wire decoding through `Q2WireCodec` stays cross-crate
//! behind injected closures.

use crate::coord::MessageReader;
use crate::mvd::{MVD_MAGIC as MVD_MAGIC_CONST, PROTOCOL_MVD};

/// MVD magic as bytes (`mvdMagic` in `network/q2/mvd-recording.ts`).
pub fn mvd_magic_bytes() -> [u8; 4] {
    MVD_MAGIC_CONST.to_le_bytes()
}

/// `MVD_MAX_MESSAGE` in `network/q2/mvd-recording.ts`.
pub const MVD_MAX_MESSAGE: usize = 0x8000;

/// Client/server demo opcodes in the Q2 dm2 preamble
/// (`readQ2DemoHeader` in `network/q2/demo.ts`).
pub const Q2_SVC_PRINT: u8 = 10;
pub const Q2_SVC_CENTERPRINT: u8 = 11;
pub const Q2_SVC_SERVERDATA: u8 = 12;
pub const Q2_SVC_CONFIGSTRING: u8 = 13;
pub const Q2_SVC_FRAME: u8 = 20;
pub const Q2_SVC_STUFFTEXT: u8 = 15;

/// Q2 demo preamble scan result: where the recorded serverdata begins.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2DemoPreamble {
    /// Index into the unpacked demo records.
    pub record_index: usize,
    /// Recorded protocol version word (opcode 12 long).
    pub recorded_version: i64,
    /// Byte offset inside the record just past the version word.
    pub header_offset: usize,
}

/// Scan the Q2 demo preamble without consuming the replay input
/// (`readQ2DemoHeader` in `network/q2/demo.ts`). Recognizes nop (6),
/// print (10), centerprint/stufftext strings (11/15), and stops at the
/// first serverdata (12). Unknown opcodes fail with the TS error text.
pub fn scan_q2_demo_preamble(records: &[Vec<u8>]) -> Result<Q2DemoPreamble, String> {
    for (index, record) in records.iter().enumerate() {
        let mut reader = MessageReader::new(record);
        while reader.offset < record.len() {
            let opcode = reader.byte();
            match opcode {
                6 => {}
                Q2_SVC_PRINT => {
                    reader.byte();
                    reader.string(1024);
                }
                Q2_SVC_CENTERPRINT | Q2_SVC_STUFFTEXT => {
                    reader.string(1024);
                }
                Q2_SVC_SERVERDATA => {
                    let recorded_version = reader.long() as i64;
                    let header_offset = reader.offset;
                    return Ok(Q2DemoPreamble {
                        record_index: index,
                        recorded_version,
                        header_offset,
                    });
                }
                other => {
                    return Err(format!(
                        "Q2 demo preamble opcode {other} requires serverdata first"
                    ));
                }
            }
            check_reader(&reader)?;
        }
    }
    Err("Q2 demo has no serverdata".to_string())
}

fn check_reader(reader: &MessageReader<'_>) -> Result<(), String> {
    if reader.badread {
        Err("Truncated Quake II demo".to_string())
    } else {
        Ok(())
    }
}

/// Native-serverrecord footage (protocol 34 with a player view word)
/// must use the server-demo reader instead of ordinary playback.
pub fn reject_native_serverrecord(
    recorded_version: i64,
    record: &[u8],
    body_offset: usize,
) -> Result<(), String> {
    if recorded_version == 34 && record.get(body_offset + 4) == Some(&2) {
        return Err(
            "Native serverrecord footage has no player view; use the Q2 server-demo reader, not ordinary demo playback"
                .to_string(),
        );
    }
    Ok(())
}

/// `playQ2Demo` in `network/q2/demo.ts`: frame-by-frame record replay.
/// The record reader is injected because it routes through the server
/// message reader in the host.
pub fn play_q2_demo(
    records: &[Vec<u8>],
    read: &mut dyn FnMut(&[u8]) -> Result<Vec<String>, String>,
) -> Result<Vec<Vec<String>>, String> {
    let mut played = Vec::new();
    for record in records {
        played.push(read(record)?);
    }
    Ok(played)
}

/// Q2 server demo signon state (`Q2ServerDemoState`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2ServerDemoState {
    pub server_count: i64,
    pub game_dir: String,
    pub config_strings: Vec<(i64, String)>,
}

/// Q2 server demo record (`Q2ServerDemoRecord`).
#[derive(Clone, Debug, PartialEq)]
pub enum Q2ServerDemoRecord {
    Signon { state: Q2ServerDemoState },
    Frame { server_frame: i64 },
}

/// Decode a native server-demo signon record (opcode 12, protocol 34,
/// player flag 2, `-1` view short, level string, configstrings to EOF).
/// Frame entity bodies are injected (they route through the wire codec).
pub fn decode_q2_server_demo_signon(record: &[u8]) -> Result<Q2ServerDemoRecord, String> {
    let mut reader = MessageReader::new(record);
    let opcode = reader.byte();
    if opcode != Q2_SVC_SERVERDATA {
        return Err("Server demo requires signon followed by entity frames".to_string());
    }
    if reader.long() != 34 {
        return Err("Server demo requires classic protocol34".to_string());
    }
    let server_count = reader.long() as i64;
    if reader.byte() != 2 {
        return Err("Not a native server demo".to_string());
    }
    let game_dir = reader.string(2047);
    if reader.short() != -1 {
        return Err("Server demo cannot contain a player view".to_string());
    }
    reader.string(2047);
    let mut config_strings = Vec::new();
    while reader.offset < record.len() {
        if reader.byte() != Q2_SVC_CONFIGSTRING {
            return Err("Invalid server demo signon opcode".to_string());
        }
        let index = reader.short() as i64;
        if !(0..2080).contains(&index) {
            return Err("Invalid server demo configstring".to_string());
        }
        let value = reader.string(2047);
        check_reader(&reader)?;
        config_strings.push((index, value));
    }
    check_reader(&reader)?;
    Ok(Q2ServerDemoRecord::Signon {
        state: Q2ServerDemoState {
            server_count,
            game_dir,
            config_strings,
        },
    })
}

/// Validate a server-demo frame header (opcode 20 after signon).
pub fn decode_q2_server_demo_frame_header(record: &[u8]) -> Result<i64, String> {
    let mut reader = MessageReader::new(record);
    let opcode = reader.byte();
    if opcode != Q2_SVC_FRAME {
        return Err("Server demo requires signon followed by entity frames".to_string());
    }
    let server_frame = reader.long() as i64;
    if server_frame < 0 {
        return Err("Invalid server demo frame".to_string());
    }
    Ok(server_frame)
}

/// Q2 server demos require the signon first (`readQ2ServerDemo`).
pub fn q2_server_demo_ready(seen_signon: bool) -> Result<(), String> {
    if !seen_signon {
        return Err("Server demo has no signon".to_string());
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Q3 demo recording lifecycle (`network/q3/recording.ts`).
// ---------------------------------------------------------------------------

/// Filesystem sink for Q3 demo recordings (`Q3DemoSink`).
pub trait Q3DemoSink {
    fn write_bytes(&mut self, bytes: &[u8]) -> Result<(), String>;
    fn close(&mut self);
}

/// `Q3DemoRecording` from `network/q3/recording.ts`: seed gamestate,
/// per-payload append gated on `demo_waiting`, terminator on stop.
pub struct Q3DemoRecording<S: Q3DemoSink> {
    sink: S,
    ended: bool,
    demo_waiting: bool,
    server_message_sequence: i32,
}

impl<S: Q3DemoSink> Q3DemoRecording<S> {
    /// `new`: opens the demo (waiting gate) and writes the seed message.
    pub fn new(
        mut sink: S,
        seed_sequence: i32,
        seed_message: &[u8],
        server_message_sequence: i32,
    ) -> Result<Self, String> {
        let mut recording = Self {
            sink,
            ended: false,
            demo_waiting: true,
            server_message_sequence,
        };
        recording
            .sink
            .write_bytes(&encode_q3_demo_frame_header(seed_sequence, seed_message))?;
        Ok(recording)
    }

    /// `append`: called after parsing each decrypted server payload.
    pub fn append(&mut self, bytes: &[u8]) -> Result<(), String> {
        if self.ended {
            return Err("Q3 demo recording is closed".to_string());
        }
        if !self.demo_waiting {
            let header = encode_q3_demo_frame_header(self.server_message_sequence, bytes);
            self.sink.write_bytes(&header)?;
        }
        Ok(())
    }

    /// `stop`: terminator + close. Idempotent.
    pub fn stop(&mut self) {
        if self.ended {
            return;
        }
        self.ended = true;
        let _ = self.sink.write_bytes(&[0xff; 8]);
        self.sink.close();
    }

    /// `close`: close without a terminator.
    pub fn close(&mut self) {
        if !self.ended {
            self.ended = true;
            self.sink.close();
        }
    }

    pub fn set_demo_waiting(&mut self, waiting: bool) {
        self.demo_waiting = waiting;
    }

    pub fn set_sequence(&mut self, sequence: i32) {
        self.server_message_sequence = sequence;
    }

    pub fn ended(&self) -> bool {
        self.ended
    }
}

/// 8-byte little-endian frame header (sequence, length) + payload.
pub fn encode_q3_demo_frame_header(sequence: i32, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(8 + payload.len());
    out.extend_from_slice(&sequence.to_le_bytes());
    out.extend_from_slice(&(payload.len() as i32).to_le_bytes());
    out.extend_from_slice(payload);
    out
}

// ---------------------------------------------------------------------------
// MVD message framer (`network/q2/mvd-recording.ts`).
// ---------------------------------------------------------------------------

/// Incremental MVD/GTV framing (`MvdMessageFramer`).
#[derive(Debug)]
pub struct MvdMessageFramer {
    pending: Vec<u8>,
    magic_read: bool,
    ended: bool,
    limit: usize,
}

impl MvdMessageFramer {
    /// `new(magic, limit)`: validates the frame limit.
    pub fn new(magic: bool, limit: usize) -> Result<Self, String> {
        if limit < 1 || limit > MVD_MAX_MESSAGE {
            return Err("Invalid MVD/GTV frame limit".to_string());
        }
        Ok(Self {
            pending: Vec::new(),
            magic_read: !magic,
            ended: false,
            limit,
        })
    }

    pub fn identified(&self) -> bool {
        self.magic_read
    }

    pub fn finished(&self) -> bool {
        self.ended
    }

    pub fn take_pending(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.pending)
    }

    /// `push` in `network/q2/mvd-recording.ts`. Returns `false` from the
    /// callback to stop consuming this buffer (remainder stays pending).
    pub fn push(
        &mut self,
        bytes: &[u8],
        message: &mut dyn FnMut(Vec<u8>) -> bool,
    ) -> Result<(), String> {
        if self.ended && !bytes.is_empty() {
            return Err("Data after MVD terminator".to_string());
        }
        let mut offset = 0;
        while offset < bytes.len() {
            let need = if !self.magic_read {
                4
            } else if self.pending.len() < 2 {
                2
            } else {
                u16::from_le_bytes([self.pending[0], self.pending[1]]) as usize + 2
            };
            let count = (need - self.pending.len()).min(bytes.len() - offset);
            self.pending
                .extend_from_slice(&bytes[offset..offset + count]);
            offset += count;
            if self.pending.len() < need {
                break;
            }
            if !self.magic_read {
                let magic = u32::from_le_bytes([
                    self.pending[0],
                    self.pending[1],
                    self.pending[2],
                    self.pending[3],
                ]);
                if magic != MVD_MAGIC_CONST {
                    return Err("Not an MVD/GTV stream".to_string());
                }
                self.magic_read = true;
                self.pending.clear();
                continue;
            }
            let length = u16::from_le_bytes([self.pending[0], self.pending[1]]) as usize;
            if length > self.limit {
                return Err("Oversize MVD/GTV message".to_string());
            }
            if length == 0 {
                self.ended = true;
                self.pending.clear();
                if offset != bytes.len() {
                    return Err("Data after MVD terminator".to_string());
                }
                break;
            }
            if self.pending.len() < length + 2 {
                continue;
            }
            let payload = self.pending[2..].to_vec();
            self.pending.clear();
            if !message(payload) {
                self.pending.extend_from_slice(&bytes[offset..]);
                return Ok(());
            }
        }
        Ok(())
    }

    /// `finish` in `network/q2/mvd-recording.ts`.
    pub fn finish(&self, require_terminator: bool) -> Result<(), String> {
        if !self.magic_read || !self.pending.is_empty() || (require_terminator && !self.ended) {
            return Err("Truncated MVD/GTV stream".to_string());
        }
        Ok(())
    }
}

/// `readMvdRecording` in `network/q2/mvd-recording.ts`.
pub fn read_mvd_recording(bytes: &[u8]) -> Result<Vec<Vec<u8>>, String> {
    let mut framer = MvdMessageFramer::new(true, MVD_MAX_MESSAGE)?;
    let mut messages = Vec::new();
    framer.push(bytes, &mut |message| {
        messages.push(message);
        true
    })?;
    framer.finish(true)?;
    Ok(messages)
}

/// MVD protocol marker expected in MVD serverdata (`PROTOCOL_MVD`).
pub fn mvd_protocol_marker() -> i64 {
    PROTOCOL_MVD
}

// ---------------------------------------------------------------------------
// MVD playback selection rules (`network/q2/mvd-playback.ts`).
// ---------------------------------------------------------------------------

/// `MvdPlayback` selection state. Full frame parsing stays cross-crate
/// (it routes through `Q2WireCodec`); this owns the observable rules.
#[derive(Debug, Default)]
pub struct MvdPlaybackState {
    selected: i64,
    max_clients: i64,
    players: Vec<i64>,
    has_server_data: bool,
}

impl MvdPlaybackState {
    pub fn new() -> Self {
        Self {
            selected: 0,
            max_clients: 0,
            players: Vec::new(),
            has_server_data: false,
        }
    }

    /// `selectPlayer` validation.
    pub fn select_player(&mut self, number: i64) -> Result<(), String> {
        if number < 0 || number >= self.max_clients || !self.players.contains(&number) {
            return Err("MVD player is not active".to_string());
        }
        self.selected = number;
        Ok(())
    }

    /// Serverdata resets selection to the first active player unless the
    /// current selection survives the reset.
    pub fn on_server_data(&mut self, players: Vec<i64>, max_clients: i64) {
        self.has_server_data = true;
        self.players = players;
        self.max_clients = max_clients;
        if !self.players.contains(&self.selected) {
            self.selected = self.players.first().copied().unwrap_or(0);
        }
    }

    pub fn read_frame(&self) -> Result<(), String> {
        if !self.has_server_data {
            return Err("MVD frame before serverdata".to_string());
        }
        Ok(())
    }

    pub fn selected(&self) -> i64 {
        self.selected
    }
}

#[cfg(test)]
mod demo_playback_tests {
    use super::*;

    #[test]
    fn mvd_framer_round_trip() {
        let mut framer = MvdMessageFramer::new(true, MVD_MAX_MESSAGE).unwrap();
        let mut messages = Vec::new();
        framer
            .push(&mvd_magic_bytes(), &mut |m| {
                messages.push(m);
                true
            })
            .unwrap();
        framer
            .push(&[3, 0, 1, 2, 3], &mut |m| {
                messages.push(m);
                true
            })
            .unwrap();
        framer
            .push(&[0, 0], &mut |m| {
                messages.push(m);
                true
            })
            .unwrap();
        assert_eq!(messages, vec![vec![1, 2, 3]]);
        assert!(framer.finished());
        assert!(framer.finish(true).is_ok());
    }

    #[test]
    fn q3_recording_lifecycle() {
        struct VecSink(Vec<u8>);
        impl Q3DemoSink for VecSink {
            fn write_bytes(&mut self, bytes: &[u8]) -> Result<(), String> {
                self.0.extend_from_slice(bytes);
                Ok(())
            }
            fn close(&mut self) {}
        }
        let mut recording = Q3DemoRecording::new(VecSink(Vec::new()), 99, &[7], 100).unwrap();
        // demo_waiting gate: appends are suppressed until cleared.
        recording.append(&[1, 2]).unwrap();
        recording.set_demo_waiting(false);
        recording.append(&[1, 2]).unwrap();
        assert!(recording.append(&[1]).is_err() == false); // still open
        recording.stop();
        recording.stop();
        assert!(recording.ended());
        assert!(recording.append(&[1]).is_err());
    }

    #[test]
    fn q2_preamble_scan() {
        // nop, print, serverdata(version 34)
        let mut record = vec![6];
        record.extend([10, 0, b'h', b'i', 0]);
        record.extend([12, 34, 0, 0, 0]);
        let preamble = scan_q2_demo_preamble(&[record.clone()]).unwrap();
        assert_eq!(preamble.recorded_version, 34);
        assert!(reject_native_serverrecord(34, &record, preamble.header_offset).is_ok());
        assert!(scan_q2_demo_preamble(&[vec![99]]).is_err());
    }

    #[test]
    fn mvd_selection_rules() {
        let mut playback = MvdPlaybackState::new();
        assert!(playback.read_frame().is_err());
        playback.on_server_data(vec![2, 5], 16);
        assert!(playback.select_player(5).is_ok());
        assert_eq!(playback.selected(), 5);
        assert!(playback.select_player(9).is_err());
    }
}
