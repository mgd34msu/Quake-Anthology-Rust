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
    ChannelDeliveryKind, ChannelReceive, ChannelSide, NetQuakeChannel, QuakeWorldChannel,
    QuakeWorldDelivery,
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

#[cfg(test)]
mod q1_host_tests {
    use super::*;

    struct MemorySource {
        data: Vec<u8>,
        closed: bool,
    }

    impl QwDownloadSource for MemorySource {
        fn byte_length(&self) -> usize {
            self.data.len()
        }

        fn read(&mut self, offset: usize, max_bytes: usize) -> Result<Vec<u8>, String> {
            if self.closed {
                return Err("Download source is closed".to_string());
            }
            if offset > self.data.len() {
                return Err("Invalid download range".to_string());
            }
            let end = (offset + max_bytes).min(self.data.len());
            Ok(self.data[offset..end].to_vec())
        }

        fn close(&mut self) {
            self.closed = true;
        }
    }

    fn host() -> SignonHost {
        SignonHost {
            server_count: 100,
            version: 28,
            donor_wide: false,
            models: vec!["quake.mdl".to_string()],
            sounds: vec!["a.wav".to_string()],
            signon_buffers: vec![b"map".to_vec()],
            accepts_checksum: true,
        }
    }

    #[test]
    fn download_two_blocks_then_missing() {
        let mut session = QwDownloadSession::new();
        let data: Vec<u8> = (0..1000u32).map(|i| (i % 251) as u8).collect();
        session.begin(Some(Box::new(MemorySource {
            data,
            closed: false,
        })));
        assert!(session.is_active());
        let first = session.next_chunk().unwrap();
        assert!(
            matches!(&first, QwDownloadChunk::Data { bytes, percent: 76 } if bytes.len() == 768)
        );
        let second = session.next_chunk().unwrap();
        assert!(
            matches!(&second, QwDownloadChunk::Data { bytes, percent: 100 } if bytes.len() == 232)
        );
        assert!(!session.is_active());
        assert_eq!(session.next_chunk().unwrap(), QwDownloadChunk::Missing);
        let wire = write_quakeworld_download(&first);
        assert_eq!(wire[0], 41);
        assert_eq!(&wire[1..3], &[0, 3]);
        assert_eq!(wire[3], 76);
        let missing = write_quakeworld_download(&QwDownloadChunk::Missing);
        assert_eq!(missing, vec![41, 255, 255, 0]);
    }

    #[test]
    fn download_read_error_closes() {
        struct Failing;
        impl QwDownloadSource for Failing {
            fn byte_length(&self) -> usize {
                10
            }
            fn read(&mut self, _offset: usize, _max_bytes: usize) -> Result<Vec<u8>, String> {
                Err("Unexpected download EOF".to_string())
            }
            fn close(&mut self) {}
        }
        let mut session = QwDownloadSession::new();
        session.begin(Some(Box::new(Failing)));
        assert!(session.next_chunk().is_err());
        assert!(!session.is_active());
    }

    #[test]
    fn signon_host_delegates_and_downloads() {
        let mut server = QwSignonServerHost::new();
        let host = host();
        let (outcome, messages) = server.command("soundlist 100 0", None, &host).unwrap();
        assert_eq!(outcome, SignonOutcome::Handled);
        assert_eq!(messages[0][0], 46);
        let source: Box<dyn QwDownloadSource + Send> = Box::new(MemorySource {
            data: vec![9u8; 100],
            closed: false,
        });
        let (outcome, messages) = server
            .command("download a.txt", Some(source), &host)
            .unwrap();
        assert_eq!(outcome, SignonOutcome::Handled);
        assert_eq!(messages[0][0], 41);
        assert_eq!(messages[0][3], 100);
        // Rejected path still answers with a missing block.
        let (outcome, messages) = server
            .command("download ../etc/passwd", None, &host)
            .unwrap();
        assert_eq!(outcome, SignonOutcome::Handled);
        assert_eq!(messages[0], vec![41, 255, 255, 0]);
        let (outcome, messages) = server.command("nextdl", None, &host).unwrap();
        assert_eq!(outcome, SignonOutcome::Handled);
        assert!(messages.is_empty());
        let (outcome, _) = server.command("jump 0", None, &host).unwrap();
        assert_eq!(outcome, SignonOutcome::GameCommand("jump 0".to_string()));
    }

    #[test]
    fn upload_and_signon_flow() {
        let bytes = write_quakeworld_upload(&[1, 2, 3], 50).unwrap();
        assert_eq!(bytes, vec![7, 3, 0, 50, 1, 2, 3]);
        assert!(write_quakeworld_upload(&vec![0u8; 769], 10).is_err());
        let mut client = QwClientHost::new(SeatIdentity {
            name: "Al".to_string(),
            color: 0x7a,
            spawn_parameters: "0 0 0".to_string(),
            extension_flags: None,
        });
        assert_eq!(
            client.signon_receive(1).unwrap(),
            vec![4, b'p', b'r', b'e', b's', b'p', b'a', b'w', b'n', 0]
        );
        assert_eq!(client.on_server_data(100), vec!["soundlist 100 0"]);
        assert_eq!(
            client.on_list(true, 0, &["a.wav".to_string()], 0).unwrap(),
            Vec::<String>::new()
        );
        assert_eq!(client.sounds_ready(), "modellist 100 0");
        assert_eq!(client.models_ready(7), "prespawn 100 0 7");
        assert_eq!(client.skins_ready(), "begin 100");
    }

    #[test]
    fn netquake_loopback() {
        let mut client = NetQuakeHost::new(8000, 1024);
        let mut server = NetQuakeHost::new(8000, 1024);
        client.queue_reliable(b"hello");
        let packet = client.next(0).unwrap().unwrap();
        let receive = server.receive(&packet, 0, 1000).unwrap();
        let (kind, payload, _, _) = receive.delivery.unwrap();
        assert!(kind == ChannelDeliveryKind::Reliable);
        assert_eq!(payload, b"hello");
        assert_eq!(receive.replies.len(), 1);
        // ACK reply advances the sender's fragment window.
        let ack_echo = server.receive(&receive.replies[0], 0, 1000).unwrap();
        assert!(ack_echo.delivery.is_none());
    }

    #[test]
    fn quakeworld_loopback() {
        let mut client = QuakeWorldHost::new(ChannelSide::Client, 27910, 1450, 2500).unwrap();
        let mut server = QuakeWorldHost::new(ChannelSide::Server, 27910, 1450, 2500).unwrap();
        client.queue_reliable(b"move-payload", 1450);
        let packet = client.transmit(b"", 100.0, false, 1450);
        let delivery = server.receive(&packet, 100.0).unwrap();
        assert_eq!(delivery.payload, b"move-payload");
        assert_eq!(delivery.sequence, 1);
        let reply = server.transmit(b"", 100.0, false, 1450);
        let back = client.receive(&reply, 100.0).unwrap();
        assert_eq!(back.sequence, 1);
        assert!(client.outgoing_sequence() >= 1);
    }
}
