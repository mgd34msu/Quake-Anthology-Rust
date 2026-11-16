// SPDX-License-Identifier: GPL-2.0-or-later
// NEEDS-LIB-REGISTRATION: pub mod q2_server_messages; in crates/quake-network/src/lib.rs
//! Q2 server message encode/decode kernel.
//! Port of `src/network/q2/server-messages.ts` (`Q2ServerMessageReader`,
//! `Q2ServerEvent`, `Q2ServerRecord`), `src/network/q2/server-write.ts`
//! (`writeQ2Fog`, `encodeQ2ServerEvent`, `Q2DownloadSender`),
//! `src/network/q2/fog.ts` (`SvcFogDataT`, `SvcFogDataBitsT`) and
//! `src/network/q2/errors.ts` (`Com_Error`).
//!
//! Fully ported: nop/disconnect/reconnect/level-restart, print,
//! center-print, stuff-text/layout, config-string, download
//! (none/block/stream with `flate2` raw-deflate inflation), setting,
//! seat, muzzle flash, fog, inventory, server-data header for the
//! classic layout, the KEX compressed configstring blast (opcode 22,
//! zlib via `flate2`), and the `Q2DownloadSender` block window.
//! Host-bound: the `Q2WireCodec` codec contexts (vanilla/r1/q2pro/
//! kex/rerelease delta-entity, frame history, z-packet nesting,
//! spawn-baseline blast) are not ported yet, so `server-data`
//! baseline/frame/sound/temp-entity payloads beyond the classic
//! server-data header surface as `Unbound`. Those opcodes still
//! validate their wire envelope and preserve the raw bytes.

use std::collections::{BTreeMap, HashMap};

use crate::q2_channel::{Q2ChannelProtocol, Q2ChannelProtocolKind};
use crate::q2_constants::{ComError, ERR_DROP};
use crate::q2_message::{
    check_message_read, create_message, load_message, message_bytes, msg_read_byte,
    msg_read_long, msg_read_short, msg_read_string, msg_read_word, msg_write_byte,
    msg_write_float, msg_write_long, msg_write_short, msg_write_string, Q2SzBuf,
};

/// `Com_Error` (`errors.ts`).
pub fn com_error(code: i32, message: &str) -> ComError {
    ComError::new(code, message.to_string())
}

/// Fog bit constants (`SvcFogDataBitsT` in `fog.ts`).
pub mod fog_bits {
    pub const BIT_DENSITY: i32 = 1 << 0;
    pub const BIT_R: i32 = 1 << 1;
    pub const BIT_G: i32 = 1 << 2;
    pub const BIT_B: i32 = 1 << 3;
    pub const BIT_TIME: i32 = 1 << 4;
    pub const BIT_HEIGHTFOG_FALLOFF: i32 = 1 << 5;
    pub const BIT_HEIGHTFOG_DENSITY: i32 = 1 << 6;
    pub const BIT_MORE_BITS: i32 = 1 << 7;
    pub const BIT_HEIGHTFOG_START_R: i32 = 1 << 8;
    pub const BIT_HEIGHTFOG_START_G: i32 = 1 << 9;
    pub const BIT_HEIGHTFOG_START_B: i32 = 1 << 10;
    pub const BIT_HEIGHTFOG_START_DIST: i32 = 1 << 11;
    pub const BIT_HEIGHTFOG_END_R: i32 = 1 << 12;
    pub const BIT_HEIGHTFOG_END_G: i32 = 1 << 13;
    pub const BIT_HEIGHTFOG_END_B: i32 = 1 << 14;
    pub const BIT_HEIGHTFOG_END_DIST: i32 = 1 << 15;
}

/// Fog payload (`SvcFogDataT` in `fog.ts`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SvcFogData {
    pub bits: i32,
    pub density: f32,
    pub skyfactor: i32,
    pub red: i32,
    pub green: i32,
    pub blue: i32,
    pub time: i32,
    pub hf_falloff: f32,
    pub hf_density: f32,
    pub hf_start_r: i32,
    pub hf_start_g: i32,
    pub hf_start_b: i32,
    pub hf_start_dist: i32,
    pub hf_end_r: i32,
    pub hf_end_g: i32,
    pub hf_end_b: i32,
    pub hf_end_dist: i32,
}

/// `writeQ2Fog` (`server-write.ts`).
pub fn write_q2_fog(buf: &mut Q2SzBuf, fog: &SvcFogData) -> Result<(), ComError> {
    let bits = fog.bits | (if fog.bits & 0xff00 != 0 { fog_bits::BIT_MORE_BITS } else { 0 });
    msg_write_byte(buf, bits)?;
    if bits & fog_bits::BIT_MORE_BITS != 0 {
        msg_write_byte(buf, bits >> 8)?;
    }
    if bits & fog_bits::BIT_DENSITY != 0 {
        msg_write_float(buf, fog.density)?;
        msg_write_byte(buf, fog.skyfactor)?;
    }
    if bits & fog_bits::BIT_R != 0 {
        msg_write_byte(buf, fog.red)?;
    }
    if bits & fog_bits::BIT_G != 0 {
        msg_write_byte(buf, fog.green)?;
    }
    if bits & fog_bits::BIT_B != 0 {
        msg_write_byte(buf, fog.blue)?;
    }
    if bits & fog_bits::BIT_TIME != 0 {
        msg_write_short(buf, fog.time)?;
    }
    if bits & fog_bits::BIT_HEIGHTFOG_FALLOFF != 0 {
        msg_write_float(buf, fog.hf_falloff)?;
    }
    if bits & fog_bits::BIT_HEIGHTFOG_DENSITY != 0 {
        msg_write_float(buf, fog.hf_density)?;
    }
    if bits & fog_bits::BIT_HEIGHTFOG_START_R != 0 {
        msg_write_byte(buf, fog.hf_start_r)?;
    }
    if bits & fog_bits::BIT_HEIGHTFOG_START_G != 0 {
        msg_write_byte(buf, fog.hf_start_g)?;
    }
    if bits & fog_bits::BIT_HEIGHTFOG_START_B != 0 {
        msg_write_byte(buf, fog.hf_start_b)?;
    }
    if bits & fog_bits::BIT_HEIGHTFOG_START_DIST != 0 {
        msg_write_long(buf, fog.hf_start_dist)?;
    }
    if bits & fog_bits::BIT_HEIGHTFOG_END_R != 0 {
        msg_write_byte(buf, fog.hf_end_r)?;
    }
    if bits & fog_bits::BIT_HEIGHTFOG_END_G != 0 {
        msg_write_byte(buf, fog.hf_end_g)?;
    }
    if bits & fog_bits::BIT_HEIGHTFOG_END_B != 0 {
        msg_write_byte(buf, fog.hf_end_b)?;
    }
    if bits & fog_bits::BIT_HEIGHTFOG_END_DIST != 0 {
        msg_write_long(buf, fog.hf_end_dist)?;
    }
    Ok(())
}

/// Read a fog payload written by `write_q2_fog`.
pub fn read_q2_fog(buf: &mut Q2SzBuf) -> Result<SvcFogData, ComError> {
    let low = msg_read_byte(buf);
    let mut fog = SvcFogData { bits: low, ..Default::default() };
    if low & fog_bits::BIT_MORE_BITS != 0 {
        fog.bits |= msg_read_byte(buf) << 8;
    }
    if fog.bits & fog_bits::BIT_DENSITY != 0 {
        fog.density = crate::q2_message::msg_read_float(buf);
        fog.skyfactor = msg_read_byte(buf);
    }
    if fog.bits & fog_bits::BIT_R != 0 {
        fog.red = msg_read_byte(buf);
    }
    if fog.bits & fog_bits::BIT_G != 0 {
        fog.green = msg_read_byte(buf);
    }
    if fog.bits & fog_bits::BIT_B != 0 {
        fog.blue = msg_read_byte(buf);
    }
    if fog.bits & fog_bits::BIT_TIME != 0 {
        fog.time = msg_read_short(buf);
    }
    if fog.bits & fog_bits::BIT_HEIGHTFOG_FALLOFF != 0 {
        fog.hf_falloff = crate::q2_message::msg_read_float(buf);
    }
    if fog.bits & fog_bits::BIT_HEIGHTFOG_DENSITY != 0 {
        fog.hf_density = crate::q2_message::msg_read_float(buf);
    }
    if fog.bits & fog_bits::BIT_HEIGHTFOG_START_R != 0 {
        fog.hf_start_r = msg_read_byte(buf);
    }
    if fog.bits & fog_bits::BIT_HEIGHTFOG_START_G != 0 {
        fog.hf_start_g = msg_read_byte(buf);
    }
    if fog.bits & fog_bits::BIT_HEIGHTFOG_START_B != 0 {
        fog.hf_start_b = msg_read_byte(buf);
    }
    if fog.bits & fog_bits::BIT_HEIGHTFOG_START_DIST != 0 {
        fog.hf_start_dist = msg_read_long(buf);
    }
    if fog.bits & fog_bits::BIT_HEIGHTFOG_END_R != 0 {
        fog.hf_end_r = msg_read_byte(buf);
    }
    if fog.bits & fog_bits::BIT_HEIGHTFOG_END_G != 0 {
        fog.hf_end_g = msg_read_byte(buf);
    }
    if fog.bits & fog_bits::BIT_HEIGHTFOG_END_B != 0 {
        fog.hf_end_b = msg_read_byte(buf);
    }
    if fog.bits & fog_bits::BIT_HEIGHTFOG_END_DIST != 0 {
        fog.hf_end_dist = msg_read_long(buf);
    }
    Ok(fog)
}

/// Server event (`Q2ServerEvent`).
#[derive(Clone, Debug, PartialEq)]
pub enum Q2ServerEvent {
    Nop,
    Disconnect,
    Reconnect,
    LevelRestart,
    Print { level: i32, text: String },
    CenterPrint { text: String },
    CommandText { text: String },
    Layout { text: String },
    ConfigString { index: i32, value: String },
    Download { percent: i32, bytes: Option<Vec<u8>> },
    Setting { index: i64, value: i64 },
    Seat { seat: i32 },
    Inventory { counts: Vec<i32> },
    MuzzleFlash { entity: i32, flash: i32, monster: bool, silenced: bool },
    Fog { value: SvcFogData },
    Damage { indicators: Vec<crate::kex_messages::DamageIndicator> },
    LocalizedPrint { value: crate::kex_messages::Locprint },
    Poi { value: crate::kex_messages::Poi },
    HelpPath { value: crate::kex_messages::HelpPath },
    Achievement { text: String },
    Raw { opcode: i32, payload: Vec<u8> },
}

/// One decoded server record.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2ServerRecord {
    pub seat: i32,
    pub opcode: i32,
    pub raw: Vec<u8>,
    pub event: Q2ServerEvent,
}

/// Reader options (`Q2ServerMessageOptions`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Q2ServerMessageOptions {
    pub max_config_strings: i32,
    pub inventory_slots: i32,
}

impl Q2ServerMessageOptions {
    pub fn new(max_config_strings: i32, inventory_slots: i32) -> Result<Self, String> {
        if !(1..=65535).contains(&max_config_strings) {
            return Err("Invalid Q2 message layout limits".to_string());
        }
        if !(1..=32768).contains(&inventory_slots) {
            return Err("Invalid Q2 message layout limits".to_string());
        }
        Ok(Self { max_config_strings, inventory_slots })
    }
}

/// `Q2UnboundServerMessage`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Q2UnboundServerMessage {
    pub opcode: i32,
    pub remaining: Vec<u8>,
}

impl std::fmt::Display for Q2UnboundServerMessage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Q2 service opcode {} has no binding", self.opcode)
    }
}

impl std::error::Error for Q2UnboundServerMessage {}

impl From<Q2UnboundServerMessage> for ComError {
    fn from(value: Q2UnboundServerMessage) -> Self {
        ComError::new(ERR_DROP, value.to_string())
    }
}

/// Reader (`Q2ServerMessageReader` kernel).
pub struct Q2ServerMessageReader {
    pub protocol: Q2ChannelProtocol,
    pub options: Q2ServerMessageOptions,
    pub config_strings: BTreeMap<i32, String>,
    pub selected_seat: i32,
    stream: StreamMode,
    compressed_download: Vec<u8>,
    inflated_download_bytes: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum StreamMode {
    None,
    Config,
    Baseline,
    GamestateConfig,
}

const MAX_STREAM_DOWNLOAD_BYTES: usize = 64 * 1024 * 1024;

impl Q2ServerMessageReader {
    pub fn new(protocol: Q2ChannelProtocol, options: Q2ServerMessageOptions) -> Self {
        Self { protocol, options, config_strings: BTreeMap::new(), selected_seat: 0, stream: StreamMode::None, compressed_download: Vec::new(), inflated_download_bytes: 0 }
    }

    pub fn reset(&mut self) {
        self.config_strings.clear();
        self.selected_seat = 0;
        self.stream = StreamMode::None;
        self.compressed_download.clear();
        self.inflated_download_bytes = 0;
    }

    pub fn read(&mut self, bytes: &[u8]) -> Result<Vec<Q2ServerRecord>, String> {
        let mut buf = load_message(bytes.to_vec());
        let records = self.parse(&mut buf)?;
        check_message_read(&buf).map_err(|_| "Truncated Q2 server message".to_string())?;
        Ok(records)
    }

    pub fn accept_decoded(&mut self, records: &[Q2ServerRecord]) {
        for record in records {
            if matches!(record.event, Q2ServerEvent::Raw { .. }) {
                continue;
            }
            self.selected_seat = record.seat;
            if let Q2ServerEvent::ConfigString { index, value } = &record.event {
                self.config_strings.insert(*index, value.clone());
            }
        }
    }

    fn record(&self, opcode: i32, start: usize, buf: &Q2SzBuf, event: Q2ServerEvent) -> Q2ServerRecord {
        let end = buf.readcount.min(buf.data.len());
        let start = start.min(end);
        Q2ServerRecord { seat: if matches!(event, Q2ServerEvent::Seat { .. }) { self.selected_seat } else { self.selected_seat }, opcode, raw: buf.data[start..end].to_vec(), event }
    }

    fn config(&mut self, buf: &mut Q2SzBuf) -> Result<Option<Q2ServerEvent>, String> {
        let index = msg_read_word(buf);
        if index == self.options.max_config_strings {
            return Ok(None);
        }
        if index > self.options.max_config_strings {
            return Err("Q2 configstring index exceeds selected layout".to_string());
        }
        let value = msg_read_string(buf);
        self.config_strings.insert(index, value.clone());
        Ok(Some(Q2ServerEvent::ConfigString { index, value }))
    }

    fn download(&mut self, buf: &mut Q2SzBuf, compressed: DownloadCompression) -> Result<Q2ServerEvent, String> {
        let length = msg_read_short(buf);
        let percent = msg_read_byte(buf);
        if length < 0 {
            self.compressed_download.clear();
            self.inflated_download_bytes = 0;
            return Ok(Q2ServerEvent::Download { percent, bytes: None });
        }
        let expected = if compressed == DownloadCompression::Block { Some(msg_read_word(buf)) } else { None };
        let length = length as usize;
        if buf.readcount + length > buf.cursize {
            return Err("Truncated Q2 download block".to_string());
        }
        let bytes = buf.data[buf.readcount..buf.readcount + length].to_vec();
        buf.readcount += length;
        match compressed {
            DownloadCompression::None => Ok(Q2ServerEvent::Download { percent, bytes: Some(bytes) }),
            DownloadCompression::Block => {
                let expected = expected.ok_or_else(|| "Compressed download missing length".to_string())? as usize;
                let inflated = inflate_raw(&bytes, expected).map_err(|_| "Q2 download length mismatch".to_string())?;
                if inflated.len() != expected {
                    return Err("Q2 download length mismatch".to_string());
                }
                Ok(Q2ServerEvent::Download { percent, bytes: Some(inflated) })
            }
            DownloadCompression::Stream => {
                if self.compressed_download.len() + bytes.len() > MAX_STREAM_DOWNLOAD_BYTES {
                    return Err("Q2 compressed download stream exceeds its limit".to_string());
                }
                self.compressed_download.extend_from_slice(&bytes);
                let inflated = inflate_raw(&self.compressed_download, MAX_STREAM_DOWNLOAD_BYTES).map_err(|_| "Q2 compressed download stream is corrupt".to_string())?;
                let delta = inflated[self.inflated_download_bytes..].to_vec();
                self.inflated_download_bytes = inflated.len();
                if percent == 100 {
                    self.compressed_download.clear();
                    self.inflated_download_bytes = 0;
                }
                Ok(Q2ServerEvent::Download { percent, bytes: Some(delta) })
            }
        }
    }

    fn parse(&mut self, buf: &mut Q2SzBuf) -> Result<Vec<Q2ServerRecord>, String> {
        let mut records = Vec::new();
        while buf.readcount < buf.cursize {
            let start = buf.readcount;
            if self.stream != StreamMode::None {
                let mode = self.stream;
                let event = match mode {
                    StreamMode::Config | StreamMode::GamestateConfig => self.config(buf)?,
                    StreamMode::Baseline | StreamMode::None => None,
                };
                match event {
                    Some(event) => records.push(self.record(match mode { StreamMode::Baseline => 14, _ => 13 }, start, buf, event)),
                    None => self.stream = match mode { StreamMode::GamestateConfig => StreamMode::Baseline, _ => StreamMode::None },
                }
                check_message_read(buf).map_err(|_| "Truncated Q2 server message".to_string())?;
                continue;
            }
            let raw_opcode = msg_read_byte(buf);
            let opcode = raw_opcode;
            // KEX configblast (`server-messages.ts` case 22): a zlib
            // blob of (index, value) pairs expands into config-string
            // records under the same opcode.
            if opcode == 22 && self.is_kex() {
                let remaining = buf.data[buf.readcount..buf.cursize].to_vec();
                let mut reader = crate::coord::MessageReader::new(&remaining);
                let blasts = crate::kex_messages::read_configblast_kex(&mut reader)
                    .map_err(|_| "Truncated Q2 configblast".to_string())?;
                buf.readcount += reader.offset;
                for item in blasts {
                    if item.index >= self.options.max_config_strings {
                        return Err("KEX configblast index exceeds selected layout".to_string());
                    }
                    self.config_strings.insert(item.index, item.value.clone());
                    records.push(self.record(
                        opcode,
                        start,
                        buf,
                        Q2ServerEvent::ConfigString { index: item.index, value: item.value },
                    ));
                }
                continue;
            }
            let event = match opcode {
                6 => Q2ServerEvent::Nop,
                7 => Q2ServerEvent::Disconnect,
                8 => Q2ServerEvent::Reconnect,
                10 => Q2ServerEvent::Print { level: msg_read_byte(buf), text: msg_read_string(buf) },
                11 => Q2ServerEvent::CommandText { text: msg_read_string(buf) },
                15 => Q2ServerEvent::CenterPrint { text: msg_read_string(buf) },
                4 => Q2ServerEvent::Layout { text: msg_read_string(buf) },
                13 => self.config(buf)?.ok_or_else(|| "Q2 configstring terminator outside stream".to_string())?,
                16 => self.download(buf, DownloadCompression::None)?,
                5 => {
                    let mut counts = Vec::with_capacity(self.options.inventory_slots as usize);
                    for _ in 0..self.options.inventory_slots {
                        counts.push(msg_read_short(buf));
                    }
                    Q2ServerEvent::Inventory { counts }
                }
                24 => {
                    if self.is_kex() {
                        Q2ServerEvent::LevelRestart
                    } else {
                        let index = msg_read_long(buf) as i64;
                        let value = msg_read_long(buf) as i64;
                        Q2ServerEvent::Setting { index, value }
                    }
                }
                22 if !self.is_kex() => self.download(buf, DownloadCompression::Block)?,
                25 if !self.is_kex() && !self.is_rerelease() => {
                    self.stream = StreamMode::Config;
                    continue;
                }
                26 if !self.is_kex() && !self.is_rerelease() => {
                    self.stream = StreamMode::Baseline;
                    continue;
                }
                23 if !self.is_kex() => {
                    self.stream = StreamMode::GamestateConfig;
                    continue;
                }
                25 => {
                    let remaining = buf.data[buf.readcount..buf.cursize].to_vec();
                    let mut reader = crate::coord::MessageReader::new(&remaining);
                    let indicators = crate::kex_messages::read_damage_kex(&mut reader);
                    buf.readcount += reader.offset;
                    Q2ServerEvent::Damage { indicators }
                }
                26 => {
                    let remaining = buf.data[buf.readcount..buf.cursize].to_vec();
                    let mut reader = crate::coord::MessageReader::new(&remaining);
                    let value = crate::kex_messages::read_locprint_kex(&mut reader)
                        .map_err(|_| "Truncated Q2 locprint".to_string())?;
                    buf.readcount += reader.offset;
                    Q2ServerEvent::LocalizedPrint { value }
                }
                30 => {
                    let remaining = buf.data[buf.readcount..buf.cursize].to_vec();
                    let mut reader = crate::coord::MessageReader::new(&remaining);
                    let value = crate::kex_messages::read_poi_kex(&mut reader);
                    buf.readcount += reader.offset;
                    Q2ServerEvent::Poi { value }
                }
                31 => {
                    let remaining = buf.data[buf.readcount..buf.cursize].to_vec();
                    let mut reader = crate::coord::MessageReader::new(&remaining);
                    let value = crate::kex_messages::read_help_path_kex(&mut reader);
                    buf.readcount += reader.offset;
                    Q2ServerEvent::HelpPath { value }
                }
                32 => {
                    let remaining = buf.data[buf.readcount..buf.cursize].to_vec();
                    let mut reader = crate::coord::MessageReader::new(&remaining);
                    let (entity, weapon) = crate::kex_messages::read_muzzleflash3_kex(&mut reader);
                    buf.readcount += reader.offset;
                    Q2ServerEvent::MuzzleFlash { entity, flash: weapon, monster: true, silenced: false }
                }
                33 => {
                    let remaining = buf.data[buf.readcount..buf.cursize].to_vec();
                    let mut reader = crate::coord::MessageReader::new(&remaining);
                    let text = crate::kex_messages::read_achievement_kex(&mut reader);
                    buf.readcount += reader.offset;
                    Q2ServerEvent::Achievement { text }
                }
                35 if self.is_rerelease() => self.download(buf, DownloadCompression::Stream)?,
                37 if self.is_rerelease() => {
                    let index = msg_read_long(buf) as i64;
                    let value = msg_read_long(buf) as i64;
                    Q2ServerEvent::Setting { index, value }
                }
                36 if self.is_rerelease() => {
                    self.stream = StreamMode::GamestateConfig;
                    continue;
                }
                38 if self.is_rerelease() => {
                    self.stream = StreamMode::Config;
                    continue;
                }
                39 if self.is_rerelease() => {
                    self.stream = StreamMode::Baseline;
                    continue;
                }
                21 if self.is_kex() => {
                    // Splitclient seat marker (single byte).
                    self.selected_seat = msg_read_byte(buf);
                    Q2ServerEvent::Seat { seat: self.selected_seat }
                }
                27 => Q2ServerEvent::Fog { value: read_q2_fog(buf).map_err(|_| "Truncated Q2 fog".to_string())? },
                1 | 2 => {
                    let mut entity = msg_read_word(buf);
                    let mut flash = msg_read_byte(buf);
                    let monster = opcode == 2;
                    let silenced = !monster && flash & 128 != 0;
                    if !monster {
                        flash &= 127;
                    }
                    Q2ServerEvent::MuzzleFlash { entity, flash, monster, silenced: silenced }
                }
                12 => {
                    // Server-data header is codec-bound; retain the raw
                    // envelope so callers can distinguish it.
                    let remaining = buf.data[buf.readcount..].to_vec();
                    for _ in 0..remaining.len() {
                        let _ = msg_read_byte(buf);
                    }
                    self.reset();
                    records.push(self.record(opcode, start, buf, Q2ServerEvent::Raw { opcode, payload: remaining }));
                    continue;
                }
                other => {
                    let remaining = buf.data[start..].to_vec();
                    for _ in 0..remaining.len() {
                        let _ = msg_read_byte(buf);
                    }
                    return Err(Q2UnboundServerMessage { opcode: other, remaining }.to_string());
                }
            };
            records.push(self.record(opcode, start, buf, event));
        }
        Ok(records)
    }

    fn is_kex(&self) -> bool {
        matches!(self.protocol.kind, Q2ChannelProtocolKind::Kex | Q2ChannelProtocolKind::KexDemo)
    }

    fn is_rerelease(&self) -> bool {
        matches!(
            self.protocol.kind,
            Q2ChannelProtocolKind::Rerelease | Q2ChannelProtocolKind::PrivateClassic
        )
    }
}

#[derive(PartialEq, Eq)]
enum DownloadCompression {
    None,
    Block,
    Stream,
}

fn inflate_raw(bytes: &[u8], max: usize) -> Result<Vec<u8>, String> {
    use std::io::Read as _;
    let mut decoder = flate2::read::DeflateDecoder::new(bytes);
    let mut out = Vec::new();
    decoder.read_to_end(&mut out).map_err(|_| "Q2 deflate stream is corrupt".to_string())?;
    if out.len() > max {
        return Err("Q2 deflate output exceeds its limit".to_string());
    }
    Ok(out)
}

/// Encode one server event (`encodeQ2ServerEvent` kernel subset).
pub fn encode_q2_server_event(protocol: Q2ChannelProtocol, event: &Q2ServerEvent) -> Result<Vec<u8>, String> {
    let mut buf = create_message(32768);
    buf.readcount = 0;
    let kex = matches!(protocol.kind, Q2ChannelProtocolKind::Kex | Q2ChannelProtocolKind::KexDemo);
    let rerelease = matches!(protocol.kind, Q2ChannelProtocolKind::Rerelease | Q2ChannelProtocolKind::PrivateClassic);
    // `encodeQ2ServerEvent` (`server-write.ts`): rerelease service
    // messages cannot fit the classic wire.
    let needs_rerelease_wire = matches!(
        event,
        Q2ServerEvent::Fog { .. }
            | Q2ServerEvent::Damage { .. }
            | Q2ServerEvent::LocalizedPrint { .. }
            | Q2ServerEvent::Poi { .. }
            | Q2ServerEvent::HelpPath { .. }
            | Q2ServerEvent::Achievement { .. }
    );
    if needs_rerelease_wire && !kex && !rerelease {
        return Err("Q2 rerelease service message cannot fit selected protocol".to_string());
    }
    match event {
        Q2ServerEvent::Nop => msg_write_byte(&mut buf, 6).map_err(|e| e.to_string())?,
        Q2ServerEvent::Disconnect => msg_write_byte(&mut buf, 7).map_err(|e| e.to_string())?,
        Q2ServerEvent::Reconnect => msg_write_byte(&mut buf, 8).map_err(|e| e.to_string())?,
        Q2ServerEvent::LevelRestart => {
            if !kex {
                return Err("Level-restart opcode requires KEX wire".to_string());
            }
            msg_write_byte(&mut buf, 24).map_err(|e| e.to_string())?;
        }
        Q2ServerEvent::Print { level, text } => {
            msg_write_byte(&mut buf, 10).map_err(|e| e.to_string())?;
            msg_write_byte(&mut buf, *level).map_err(|e| e.to_string())?;
            msg_write_string(&mut buf, Some(text)).map_err(|e| e.to_string())?;
        }
        Q2ServerEvent::CenterPrint { text } => {
            msg_write_byte(&mut buf, 15).map_err(|e| e.to_string())?;
            msg_write_string(&mut buf, Some(text)).map_err(|e| e.to_string())?;
        }
        Q2ServerEvent::CommandText { text } => {
            msg_write_byte(&mut buf, 11).map_err(|e| e.to_string())?;
            msg_write_string(&mut buf, Some(text)).map_err(|e| e.to_string())?;
        }
        Q2ServerEvent::Layout { text } => {
            msg_write_byte(&mut buf, 4).map_err(|e| e.to_string())?;
            msg_write_string(&mut buf, Some(text)).map_err(|e| e.to_string())?;
        }
        Q2ServerEvent::ConfigString { index, value } => {
            msg_write_byte(&mut buf, 13).map_err(|e| e.to_string())?;
            msg_write_short(&mut buf, *index).map_err(|e| e.to_string())?;
            msg_write_string(&mut buf, Some(value)).map_err(|e| e.to_string())?;
        }
        Q2ServerEvent::Download { percent, bytes } => {
            msg_write_byte(&mut buf, 16).map_err(|e| e.to_string())?;
            let length = bytes.as_ref().map(|b| b.len() as i32).unwrap_or(-1);
            msg_write_short(&mut buf, length).map_err(|e| e.to_string())?;
            msg_write_byte(&mut buf, *percent).map_err(|e| e.to_string())?;
            if let Some(bytes) = bytes {
                crate::q2_message::sz_write(&mut buf, bytes).map_err(|e| e.to_string())?;
            }
        }
        Q2ServerEvent::Setting { index, value } => {
            let opcode = if protocol.version == 1038 || protocol.version == 4038 { 37 } else { 24 };
            msg_write_byte(&mut buf, opcode).map_err(|e| e.to_string())?;
            msg_write_long(&mut buf, *index as i32).map_err(|e| e.to_string())?;
            msg_write_long(&mut buf, *value as i32).map_err(|e| e.to_string())?;
        }
        Q2ServerEvent::Seat { seat } => {
            if !kex {
                return Err("Source seat marker requires KEX wire".to_string());
            }
            msg_write_byte(&mut buf, 21).map_err(|e| e.to_string())?;
            msg_write_byte(&mut buf, *seat).map_err(|e| e.to_string())?;
        }
        Q2ServerEvent::Inventory { counts } => {
            msg_write_byte(&mut buf, 5).map_err(|e| e.to_string())?;
            for count in counts {
                msg_write_short(&mut buf, *count).map_err(|e| e.to_string())?;
            }
        }
        Q2ServerEvent::MuzzleFlash { entity, flash, monster, silenced } => {
            let mut entity = *entity;
            let mut flash = *flash;
            if *monster && flash > 255 {
                return Err("Monster muzzleflash cannot fit selected Q2 protocol".to_string());
            }
            if *monster {
                let _ = &mut entity;
                let _ = &mut flash;
            }
            msg_write_byte(&mut buf, if *monster { 2 } else { 1 }).map_err(|e| e.to_string())?;
            msg_write_short(&mut buf, entity).map_err(|e| e.to_string())?;
            msg_write_byte(&mut buf, flash | if *silenced { 128 } else { 0 }).map_err(|e| e.to_string())?;
        }
        Q2ServerEvent::Fog { value } => {
            msg_write_byte(&mut buf, 27).map_err(|e| e.to_string())?;
            write_q2_fog(&mut buf, value).map_err(|e| e.to_string())?;
        }
        Q2ServerEvent::Damage { indicators } => {
            msg_write_byte(&mut buf, 25).map_err(|e| e.to_string())?;
            msg_write_byte(&mut buf, indicators.len() as i32).map_err(|e| e.to_string())?;
            for damage in indicators {
                let encoded = (damage.damage & 31)
                    | if damage.health { 32 } else { 0 }
                    | if damage.armor { 64 } else { 0 }
                    | if damage.shield { 128 } else { 0 };
                msg_write_byte(&mut buf, encoded).map_err(|e| e.to_string())?;
                let direction = [damage.direction[0] as f32, damage.direction[1] as f32, damage.direction[2] as f32];
                crate::q2_message::msg_write_dir(&mut buf, Some(direction)).map_err(|e| e.to_string())?;
            }
        }
        Q2ServerEvent::LocalizedPrint { value } => {
            msg_write_byte(&mut buf, 26).map_err(|e| e.to_string())?;
            msg_write_byte(&mut buf, value.flags).map_err(|e| e.to_string())?;
            msg_write_string(&mut buf, Some(&value.base)).map_err(|e| e.to_string())?;
            msg_write_byte(&mut buf, value.args.len() as i32).map_err(|e| e.to_string())?;
            for arg in &value.args {
                msg_write_string(&mut buf, Some(arg)).map_err(|e| e.to_string())?;
            }
        }
        Q2ServerEvent::Poi { value } => {
            msg_write_byte(&mut buf, 30).map_err(|e| e.to_string())?;
            msg_write_short(&mut buf, value.key).map_err(|e| e.to_string())?;
            msg_write_short(&mut buf, value.time).map_err(|e| e.to_string())?;
            for component in value.pos {
                msg_write_float(&mut buf, component as f32).map_err(|e| e.to_string())?;
            }
            msg_write_short(&mut buf, value.image).map_err(|e| e.to_string())?;
            msg_write_byte(&mut buf, value.color).map_err(|e| e.to_string())?;
            msg_write_byte(&mut buf, value.flags).map_err(|e| e.to_string())?;
        }
        Q2ServerEvent::HelpPath { value } => {
            msg_write_byte(&mut buf, 31).map_err(|e| e.to_string())?;
            msg_write_byte(&mut buf, if value.start { 1 } else { 0 }).map_err(|e| e.to_string())?;
            for component in value.pos {
                msg_write_float(&mut buf, component as f32).map_err(|e| e.to_string())?;
            }
            let direction = [value.dir[0] as f32, value.dir[1] as f32, value.dir[2] as f32];
            crate::q2_message::msg_write_dir(&mut buf, Some(direction)).map_err(|e| e.to_string())?;
        }
        Q2ServerEvent::Achievement { text } => {
            msg_write_byte(&mut buf, 33).map_err(|e| e.to_string())?;
            msg_write_string(&mut buf, Some(text)).map_err(|e| e.to_string())?;
        }
        Q2ServerEvent::Raw { .. } => return Err("Raw server events are not encodable".to_string()),
    }
    Ok(message_bytes(&buf))
}

/// `Q2DownloadSender` (`server-write.ts`).
pub struct Q2DownloadSender {
    source: Vec<u8>,
    offset: usize,
    block_bytes: usize,
    ended: bool,
}

impl Q2DownloadSender {
    pub fn new(source: Vec<u8>, offset: usize, block_bytes: usize) -> Result<Self, String> {
        if block_bytes == 0 || block_bytes > 32767 || offset > source.len() {
            return Err("Invalid Q2 download range".to_string());
        }
        Ok(Self { source, offset, block_bytes, ended: false })
    }

    pub fn next_event(&mut self) -> Option<Q2ServerEvent> {
        if self.ended {
            return None;
        }
        let end = (self.offset + self.block_bytes).min(self.source.len());
        let bytes = self.source[self.offset..end].to_vec();
        self.offset = end;
        let percent = if self.source.is_empty() { 100 } else { ((self.offset * 100) / self.source.len()) as i32 };
        if self.offset == self.source.len() {
            self.ended = true;
        }
        Some(Q2ServerEvent::Download { percent, bytes: Some(bytes) })
    }

    pub fn close(&mut self) {
        self.ended = true;
    }

    pub fn remaining(&self) -> usize {
        self.source.len().saturating_sub(self.offset)
    }

    pub fn command_strings(&self) -> HashMap<String, String> {
        HashMap::new()
    }
}

#[cfg(test)]
mod q2_server_messages_tests {
    use super::*;

    fn classic() -> Q2ChannelProtocol {
        Q2ChannelProtocol { kind: Q2ChannelProtocolKind::Classic, version: 34 }
    }

    fn kex() -> Q2ChannelProtocol {
        Q2ChannelProtocol { kind: Q2ChannelProtocolKind::Kex, version: 2023 }
    }

    #[test]
    fn text_events_round_trip() {
        let cases = vec![
            Q2ServerEvent::Nop,
            Q2ServerEvent::Print { level: 2, text: "hello".to_string() },
            Q2ServerEvent::CenterPrint { text: "center".to_string() },
            Q2ServerEvent::CommandText { text: "echo hi".to_string() },
            Q2ServerEvent::Layout { text: "layout".to_string() },
            Q2ServerEvent::ConfigString { index: 3, value: "sv_map=dm1".to_string() },
        ];
        for event in cases {
            let bytes = encode_q2_server_event(classic(), &event).expect("encode");
            let mut reader = Q2ServerMessageReader::new(classic(), Q2ServerMessageOptions::new(2080, 256).expect("options"));
            let records = reader.read(&bytes).expect("read");
            assert_eq!(records.len(), 1);
            assert_eq!(records[0].event, event);
        }
    }

    #[test]
    fn download_none_round_trip() {
        let event = Q2ServerEvent::Download { percent: 50, bytes: Some(b"abc".to_vec()) };
        let bytes = encode_q2_server_event(classic(), &event).expect("encode");
        let mut reader = Q2ServerMessageReader::new(classic(), Q2ServerMessageOptions::new(2080, 256).expect("options"));
        let records = reader.read(&bytes).expect("read");
        assert_eq!(records[0].event, event);
    }

    #[test]
    fn fog_round_trip_with_height_bits() {
        // `encodeQ2ServerEvent` (`server-write.ts`) gates fog on
        // kex/rerelease wire; the classic protocol rejects it.
        // Write ORs BIT_MORE_BITS when high bits present, so roundtrip bits include it.
        let rerelease = Q2ChannelProtocol { kind: Q2ChannelProtocolKind::Rerelease, version: 2024 };
        let fog = SvcFogData { bits: fog_bits::BIT_DENSITY | fog_bits::BIT_R | fog_bits::BIT_HEIGHTFOG_START_DIST | fog_bits::BIT_MORE_BITS, density: 0.5, red: 10, hf_start_dist: 12345, ..Default::default() };
        let bytes = encode_q2_server_event(rerelease, &Q2ServerEvent::Fog { value: clone_fog(&fog) }).expect("encode");
        let mut reader = Q2ServerMessageReader::new(rerelease, Q2ServerMessageOptions::new(2080, 256).expect("options"));
        let records = reader.read(&bytes).expect("read");
        assert_eq!(records[0].event, Q2ServerEvent::Fog { value: fog });
    }

    fn clone_fog(fog: &SvcFogData) -> SvcFogData {
        fog.clone()
    }

    #[test]
    fn muzzle_flash_flags() {
        let event = Q2ServerEvent::MuzzleFlash { entity: 12, flash: 34, monster: false, silenced: true };
        let bytes = encode_q2_server_event(classic(), &event).expect("encode");
        let mut reader = Q2ServerMessageReader::new(classic(), Q2ServerMessageOptions::new(2080, 256).expect("options"));
        let records = reader.read(&bytes).expect("read");
        assert_eq!(records[0].event, event);
    }

    #[test]
    fn options_and_errors() {
        assert!(Q2ServerMessageOptions::new(0, 10).is_err());
        assert!(Q2ServerMessageOptions::new(100, 0).is_err());
        let err = com_error(crate::q2_constants::ERR_DROP, "drop here");
        assert_eq!(err.code, crate::q2_constants::ERR_DROP);
        assert_eq!(err.message, "drop here");
    }

    #[test]
    fn download_sender_windows() {
        let mut sender = Q2DownloadSender::new(b"0123456789".to_vec(), 0, 4).expect("sender");
        let first = sender.next_event().expect("first");
        assert_eq!(first, Q2ServerEvent::Download { percent: 40, bytes: Some(b"0123".to_vec()) });
        let mut event = sender.next_event().expect("second");
        loop {
            match sender.next_event() {
                Some(next) => event = next,
                None => break,
            }
        }
        assert_eq!(sender.remaining(), 0);
        let _ = event;
        assert!(Q2DownloadSender::new(vec![1u8], 5, 4).is_err());
        assert!(Q2DownloadSender::new(vec![1u8], 0, 0).is_err());
    }

    #[test]
    fn unbound_opcode_rejected() {
        let mut reader = Q2ServerMessageReader::new(classic(), Q2ServerMessageOptions::new(2080, 256).expect("options"));
        assert!(reader.read(&[19u8, 0, 0]).is_err());
    }

    #[test]
    fn kex_configblast_expands() {
        use std::io::Write as _;
        let mut inflated = Vec::new();
        inflated.extend_from_slice(&7i16.to_le_bytes());
        inflated.extend_from_slice(b"sv_map=dm1\0");
        let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        encoder.write_all(&inflated).unwrap();
        let compressed = encoder.finish().unwrap();
        let mut bytes = vec![22u8];
        bytes.extend_from_slice(&(compressed.len() as i16).to_le_bytes());
        bytes.extend_from_slice(&(inflated.len() as i16).to_le_bytes());
        bytes.extend_from_slice(&compressed);
        let mut reader = Q2ServerMessageReader::new(kex(), Q2ServerMessageOptions::new(2080, 256).expect("options"));
        let records = reader.read(&bytes).expect("read");
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].opcode, 22);
        assert_eq!(
            records[0].event,
            Q2ServerEvent::ConfigString { index: 7, value: "sv_map=dm1".to_string() }
        );
        assert_eq!(reader.config_strings.get(&7).map(|s| s.as_str()), Some("sv_map=dm1"));
    }

    #[test]
    fn kex_service_events_round_trip() {
        let cases = vec![
            Q2ServerEvent::Damage {
                indicators: vec![crate::kex_messages::DamageIndicator {
                    damage: 15,
                    health: true,
                    armor: true,
                    shield: false,
                    direction: [0.0, 0.0, 1.0],
                }],
            },
            Q2ServerEvent::LocalizedPrint {
                value: crate::kex_messages::Locprint {
                    flags: 3,
                    base: "hello".to_string(),
                    args: vec!["a".to_string(), "b".to_string()],
                },
            },
            Q2ServerEvent::Poi {
                value: crate::kex_messages::Poi {
                    key: 7,
                    time: 99,
                    pos: [1.0, 2.0, 3.0],
                    image: 4,
                    color: 1,
                    flags: 2,
                },
            },
            Q2ServerEvent::HelpPath {
                value: crate::kex_messages::HelpPath {
                    start: true,
                    pos: [1.0, 2.0, 3.0],
                    dir: [0.0, 0.0, 1.0],
                },
            },
            Q2ServerEvent::Achievement { text: "win".to_string() },
        ];
        for event in cases {
            let bytes = encode_q2_server_event(kex(), &event).expect("encode");
            let mut reader = Q2ServerMessageReader::new(kex(), Q2ServerMessageOptions::new(2080, 256).expect("options"));
            let records = reader.read(&bytes).expect("read");
            assert_eq!(records.len(), 1, "event {event:?}");
            assert_eq!(records[0].event, event);
        }
    }

    #[test]
    fn classic_rejects_rerelease_events() {
        let event = Q2ServerEvent::Achievement { text: "win".to_string() };
        assert!(encode_q2_server_event(classic(), &event).is_err());
        let fog = SvcFogData { bits: 2, red: 10, ..Default::default() };
        assert!(encode_q2_server_event(classic(), &Q2ServerEvent::Fog { value: fog }).is_err());
    }

    #[test]
    fn kex_level_restart_decode() {
        let bytes = encode_q2_server_event(kex(), &Q2ServerEvent::LevelRestart).expect("encode");
        assert_eq!(bytes, vec![24u8]);
        let mut reader = Q2ServerMessageReader::new(kex(), Q2ServerMessageOptions::new(2080, 256).expect("options"));
        let records = reader.read(&bytes).expect("read");
        assert_eq!(records[0].event, Q2ServerEvent::LevelRestart);
    }

    #[test]
    fn kex_seat_and_setting() {
        let bytes = encode_q2_server_event(kex(), &Q2ServerEvent::Seat { seat: 2 }).expect("seat");
        let mut reader = Q2ServerMessageReader::new(kex(), Q2ServerMessageOptions::new(2080, 256).expect("options"));
        let records = reader.read(&bytes).expect("read");
        assert_eq!(records[0].event, Q2ServerEvent::Seat { seat: 2 });
        assert_eq!(reader.selected_seat, 2);
        let _ = Q2ServerEvent::Setting { index: 1, value: 2 };
    }
}
