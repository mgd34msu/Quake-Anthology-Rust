// SPDX-License-Identifier: GPL-2.0-or-later
// NEEDS-LIB-REGISTRATION: pub mod q1_host; in crates/quake-network/src/lib.rs
//! Q1 client/server session hosts.
//! Port of `src/network/q1/session.ts` (`QuakeWorldSignonServer`
//! download engine: `download`/`nextdl` with 768-byte blocks and
//! percent), `src/network/q1/commands.ts`
//! (`writeQuakeWorldUpload`), and the host wrappers over
//! `src/network/q1/channels.ts` (`NetQuakeChannel`,
//! `QuakeWorldChannel`) fed by the `q1_signon` /
//! `qw_signon_server` kernels. Connectionless negotiation
//! (`handshake.ts`) and decoders stay in their own modules.

use crate::coord::SizeBuf;
use crate::nq_channel::{
    ChannelReceive, ChannelSide, NetQuakeChannel, QuakeWorldChannel, QuakeWorldDelivery,
};
use crate::q1_signon::{NetQuakeSignon, QuakeWorldPrecacheClient, SeatIdentity};
use crate::qw_signon_server::{QwSignonServer, SignonHost, SignonOutcome};
use crate::services_downloads::validate_download_path;

/// QuakeWorld download block size (`writeQuakeWorldDownload` bound).
pub const QW_DOWNLOAD_BLOCK_BYTES: usize = 768;

/// `DownloadSource` (`services/downloads.ts`): caller opens the
/// contained file; the session only advances the window.
pub trait QwDownloadSource {
    fn byte_length(&self) -> usize;
    fn read(&mut self, offset: usize, max_bytes: usize) -> Result<Vec<u8>, String>;
    fn close(&mut self);
}

/// One download wire chunk.
#[derive(Clone, Debug, PartialEq)]
pub enum QwDownloadChunk {
    Missing,
    Data { bytes: Vec<u8>, percent: u8 },
}

/// `QuakeWorldSignonServer` download window: previous source is
/// closed on every `begin`, EOF closes the source, and a read
/// error closes it again before propagating (source ordering).
pub struct QwDownloadSession {
    source: Option<Box<dyn QwDownloadSource + Send>>,
    offset: usize,
}

impl QwDownloadSession {
    pub fn new() -> Self {
        Self {
            source: None,
            offset: 0,
        }
    }

    /// `download` arm: install the prepared source (closing the
    /// previous one first) and reset the window.
    pub fn begin(&mut self, source: Option<Box<dyn QwDownloadSource + Send>>) {
        let mut previous = self.source.take();
        if let Some(old) = previous.as_mut() {
            old.close();
        }
        drop(previous);
        self.source = source;
        self.offset = 0;
    }

    pub fn is_active(&self) -> bool {
        self.source.is_some()
    }

    pub fn offset(&self) -> usize {
        self.offset
    }

    /// `nextDownload`: 768-byte blocks with a truncated percent;
    /// the source closes exactly when the offset reaches EOF.
    pub fn next_chunk(&mut self) -> Result<QwDownloadChunk, String> {
        if self.source.is_none() {
            return Ok(QwDownloadChunk::Missing);
        }
        let length = self
            .source
            .as_ref()
            .map(|source| source.byte_length())
            .unwrap_or(0);
        let result = {
            let source = self.source.as_mut().expect("download source present");
            source.read(self.offset, QW_DOWNLOAD_BLOCK_BYTES)
        };
        let block = match result {
            Ok(block) => block,
            Err(error) => {
                self.close();
                return Err(error);
            }
        };
        self.offset += block.len();
        let percent = ((self.offset * 100) / length.max(1)) as u8;
        if self.offset == length {
            self.close();
        }
        Ok(QwDownloadChunk::Data {
            bytes: block,
            percent,
        })
    }

    pub fn close(&mut self) {
        if let Some(mut source) = self.source.take() {
            source.close();
        }
    }
}

impl Default for QwDownloadSession {
    fn default() -> Self {
        Self::new()
    }
}

/// `writeQuakeWorldDownload`: svc 41 + short length + percent byte.
pub fn write_quakeworld_download(chunk: &QwDownloadChunk) -> Vec<u8> {
    let mut buf = SizeBuf::new(800);
    buf.write_byte(41);
    match chunk {
        QwDownloadChunk::Missing => {
            buf.write_short(-1);
            buf.write_byte(0);
        }
        QwDownloadChunk::Data { bytes, percent } => {
            buf.write_short(bytes.len() as i16);
            buf.write_byte(*percent);
            for byte in bytes {
                buf.write_byte(*byte);
            }
        }
    }
    buf.data[..buf.offset].to_vec()
}

/// `writeQuakeWorldUpload` (`commands.ts`): clc 7 + short + percent.
pub fn write_quakeworld_upload(bytes: &[u8], percent: u8) -> Result<Vec<u8>, String> {
    if bytes.len() > QW_DOWNLOAD_BLOCK_BYTES {
        return Err("QuakeWorld upload block too large".to_string());
    }
    let mut buf = SizeBuf::new(800);
    buf.write_byte(7);
    buf.write_short(bytes.len() as i16);
    buf.write_byte(percent);
    for byte in bytes {
        buf.write_byte(*byte);
    }
    Ok(buf.data[..buf.offset].to_vec())
}

/// `QuakeWorldSignonServer` host: delegates signon/precache
/// dispatch to the `qw_signon_server` kernel and owns the
/// download window the kernel leaves host-side.
pub struct QwSignonServerHost {
    inner: QwSignonServer,
    download: QwDownloadSession,
}

impl QwSignonServerHost {
    pub fn new() -> Self {
        Self {
            inner: QwSignonServer::new(),
            download: QwDownloadSession::new(),
        }
    }

    pub fn phase(&self) -> crate::qw_signon_server::SignonPhase {
        self.inner.phase()
    }

    /// `command`: `download`/`nextdl` run against the download
    /// window (with `validate_download_path` mirroring the TS
    /// `downloadPath` throw); every other op delegates.
    pub fn command(
        &mut self,
        text: &str,
        prepared_download: Option<Box<dyn QwDownloadSource + Send>>,
        host: &SignonHost,
    ) -> Result<(SignonOutcome, Vec<Vec<u8>>), String> {
        let args: Vec<&str> = text.split_whitespace().collect();
        let op = args.first().copied().unwrap_or("");
        match op {
            "download" => {
                let path = args.get(1).copied().unwrap_or("");
                let valid = validate_download_path(path).is_ok();
                let source = if valid { prepared_download } else { None };
                self.download.begin(source);
                // A prepared source the caller already closed (or
                // a rejected path) still answers with `missing`.
                let chunk = if self.download.is_active() {
                    self.download.next_chunk()?
                } else {
                    QwDownloadChunk::Missing
                };
                Ok((
                    SignonOutcome::Handled,
                    vec![write_quakeworld_download(&chunk)],
                ))
            }
            "nextdl" => {
                if !self.download.is_active() {
                    return Ok((SignonOutcome::Handled, Vec::new()));
                }
                let chunk = self.download.next_chunk()?;
                Ok((
                    SignonOutcome::Handled,
                    vec![write_quakeworld_download(&chunk)],
                ))
            }
            _ => Ok(self.inner.command(text, host)),
        }
    }

    pub fn close_download(&mut self) {
        self.download.close();
    }
}

impl Default for QwSignonServerHost {
    fn default() -> Self {
        Self::new()
    }
}

/// `NetQuakeChannel` host wrapper: reliable queueing, fragment
/// pacing and datagram receive with ACK replies, over an
/// in-memory owner queue (loopback tests exchange datagrams by
/// value, no sockets).
pub struct NetQuakeHost {
    channel: NetQuakeChannel,
}

impl NetQuakeHost {
    pub fn new(max_message_bytes: usize, fragment_bytes: usize) -> Self {
        Self {
            channel: NetQuakeChannel::new(max_message_bytes, fragment_bytes),
        }
    }

    pub fn can_send_reliable(&self) -> bool {
        self.channel.can_send_reliable()
    }

    pub fn queue_reliable(&mut self, payload: &[u8]) {
        self.channel.queue_reliable(payload);
    }

    pub fn next(&mut self, now_ms: u64) -> Result<Option<Vec<u8>>, String> {
        self.channel.next(now_ms)
    }

    pub fn unreliable(&mut self, payload: &[u8]) -> Result<Vec<u8>, String> {
        self.channel.unreliable(payload)
    }

    pub fn receive(
        &mut self,
        bytes: &[u8],
        now_ms: u64,
        self_retry_ms: u64,
    ) -> Result<ChannelReceive, String> {
        self.channel.receive(bytes, now_ms, self_retry_ms)
    }
}

/// `QuakeWorldChannel` host wrapper: owns the packet-rate
/// timestamp pair the channel kernel takes as mutable state.
pub struct QuakeWorldHost {
    channel: QuakeWorldChannel,
    last_received: f64,
    frame_latency: f64,
    frame_rate: f64,
    bytes_per_second: i32,
}

impl QuakeWorldHost {
    pub fn new(
        side: ChannelSide,
        qport: u16,
        max_message_bytes: usize,
        bytes_per_second: i32,
    ) -> Result<Self, String> {
        Ok(Self {
            channel: QuakeWorldChannel::new(side, qport, max_message_bytes, bytes_per_second)?,
            last_received: 0.0,
            frame_latency: 0.0,
            frame_rate: 0.0,
            bytes_per_second,
        })
    }

    pub fn incoming_sequence(&self) -> i64 {
        self.channel.incoming_sequence()
    }

    pub fn outgoing_sequence(&self) -> i64 {
        self.channel.outgoing_sequence()
    }

    pub fn has_reliable(&self) -> bool {
        self.channel.has_reliable()
    }

    pub fn queue_reliable(&mut self, bytes: &[u8], capacity: usize) {
        self.channel.queue_reliable(bytes, capacity);
    }

    pub fn can_packet(&mut self, now_ms: f64) -> bool {
        self.channel.can_packet(now_ms)
    }

    pub fn transmit(
        &mut self,
        unreliable: &[u8],
        now_ms: f64,
        server_paused: bool,
        payload_capacity: usize,
    ) -> Vec<u8> {
        self.channel.transmit(
            unreliable,
            now_ms,
            server_paused,
            self.bytes_per_second,
            payload_capacity,
        )
    }

    pub fn receive(&mut self, bytes: &[u8], now_ms: f64) -> Option<QuakeWorldDelivery> {
        self.channel.receive(
            bytes,
            now_ms,
            &mut self.last_received,
            &mut self.frame_latency,
            &mut self.frame_rate,
        )
    }

    pub fn last_received(&self) -> f64 {
        self.last_received
    }

    pub fn frame_latency(&self) -> f64 {
        self.frame_latency
    }

    pub fn frame_rate(&self) -> f64 {
        self.frame_rate
    }
}

/// QW client signon host: composes the `q1_signon` kernels
/// (`NetQuakeSignon` stages, `QuakeWorldPrecacheClient`
/// sound/model lists) with the upload chunk encoder.
pub struct QwClientHost {
    signon: NetQuakeSignon,
    precache: QuakeWorldPrecacheClient,
}

impl QwClientHost {
    pub fn new(seat: SeatIdentity) -> Self {
        Self {
            signon: NetQuakeSignon::new(seat),
            precache: QuakeWorldPrecacheClient::new(),
        }
    }

    /// `NetQuakeSignon.receive`: stage 1/2/3 client commands.
    pub fn signon_receive(&mut self, stage: i32) -> Result<Vec<u8>, String> {
        self.signon.receive(stage)
    }

    pub fn first_entity(&mut self) {
        self.signon.first_entity();
    }

    pub fn active(&self) -> bool {
        self.signon.active()
    }

    /// `QuakeWorldPrecacheClient.receive` server-data arm.
    pub fn on_server_data(&mut self, server_count: i32) -> Vec<String> {
        self.precache.receive_server_data(server_count)
    }

    /// `QuakeWorldPrecacheClient.receive` list arm.
    pub fn on_list(
        &mut self,
        is_sound: bool,
        first: usize,
        names: &[String],
        next: usize,
    ) -> Result<Vec<String>, String> {
        self.precache.receive_list(is_sound, first, names, next)
    }

    pub fn sounds_ready(&self) -> String {
        self.precache.sounds_ready()
    }

    pub fn models_ready(&self, checksum: u32) -> String {
        self.precache.models_ready(checksum)
    }

    pub fn skins_ready(&self) -> String {
        self.precache.skins_ready()
    }

    /// `writeQuakeWorldUpload` chunk for the current packet.
    pub fn upload_chunk(&self, bytes: &[u8], percent: u8) -> Result<Vec<u8>, String> {
        write_quakeworld_upload(bytes, percent)
    }
}
