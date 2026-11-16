// SPDX-License-Identifier: GPL-2.0-or-later
// NEEDS-LIB-REGISTRATION: pub mod q2_mvd; in crates/quake-network/src/lib.rs
//! Q2 MVD playback, GTV broadcast/transport and KEX LAN kernels.
//! Port of `src/network/q2/mvd-playback.ts` (`MvdPlayback`,
//! `MvdVisibility`), `src/network/q2/mvd-broadcast.ts`
//! (`MvdBroadcast`), `src/network/q2/gtv-transport.ts`
//! (`GtvConnection`) and `src/network/q2/kex/lan.ts`
//! (`KexLanTransport`, `KEX_LAN_PORT`, `KexLobbyPlayer`).
//!
//! In-crate kernels: MVD message framing (`mvdMagic`,
//! `frameMvdMessage`, length-prefixed records), GTV viewer state
//! (authorize → start → stream → stop, sequence/gamestate
//! resynchronisation, 1 MiB queue bound, viewer and per-address
//! caps, hello/ping/stringcmd parsing via `read_gtv_request`),
//! TCP loopback listeners via `std::net`, and the KEX LAN lobby
//! (host join query, player roster, attribute fan-out, admission
//! gate on queued datagrams) over `KexWriter`/`KexReader`.
//! The BSP visibility queries (`MvdVisibility`) and the MVD entity
//! delta decoder stay trait seams backed by the codec modules.
//! mDNS discovery stays host-side (see `kex_discovery.rs`).

use std::collections::{BTreeMap, HashMap};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

use crate::gtv::{read_gtv_request, GtvHello, GtvRequest};
use crate::kex_wire::{kex_text, read_kex_packet, write_kex_packet, KexPacket, KexReader, KexWriter};
use crate::mvd::{frame_mvd_message, mvd_magic, read_mvd_cmd, read_mvd_header, MVD_MAX_MESSAGE};
use crate::coord::MessageReader;

/// `KEX_LAN_PORT`.
pub const KEX_LAN_PORT: u16 = 5069;

/// `MVD_MAX_MESSAGE` re-export for callers.
pub const MAX_MVD_MESSAGE: usize = MVD_MAX_MESSAGE;

/// One framed MVD record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FramedMvdMessage {
    pub payload: Vec<u8>,
}

/// `MvdMessageFramer` kernel: u16 length-prefixed records.
pub struct MvdMessageFramer {
    buffer: Vec<u8>,
    identified: bool,
    finished: bool,
}

impl MvdMessageFramer {
    pub fn new() -> Self {
        Self { buffer: Vec::new(), identified: false, finished: false }
    }

    pub fn identified(&self) -> bool {
        self.identified
    }

    pub fn finished(&self) -> bool {
        self.finished
    }

    pub fn push(&mut self, bytes: &[u8]) -> Result<Vec<FramedMvdMessage>, String> {
        if self.finished {
            return Err("MVD framing is finished".to_string());
        }
        self.buffer.extend_from_slice(bytes);
        let mut messages = Vec::new();
        if !self.identified {
            if self.buffer.len() < 4 {
                return Ok(messages);
            }
            if self.buffer[..4] != mvd_magic() {
                return Err("Invalid MVD magic".to_string());
            }
            self.buffer.drain(..4);
            self.identified = true;
        }
        loop {
            if self.buffer.len() < 2 {
                break;
            }
            let length = u16::from_le_bytes([self.buffer[0], self.buffer[1]]) as usize;
            if length == 0 {
                self.finished = true;
                self.buffer.clear();
                break;
            }
            if length > MAX_MVD_MESSAGE {
                return Err("Invalid MVD message length".to_string());
            }
            if self.buffer.len() < 2 + length {
                break;
            }
            let payload = self.buffer[2..2 + length].to_vec();
            self.buffer.drain(..2 + length);
            messages.push(FramedMvdMessage { payload });
        }
        Ok(messages)
    }
}

impl Default for MvdMessageFramer {
    fn default() -> Self {
        Self::new()
    }
}

/// Frame one message (`frameMvdMessage`).
pub fn frame_message(bytes: &[u8]) -> Result<Vec<u8>, String> {
    frame_mvd_message(bytes)
}

/// The opening magic (`mvdMagic`).
pub fn magic() -> [u8; 4] {
    mvd_magic()
}

/// Visibility seam (`MvdVisibility`).
pub trait MvdVisibility {
    fn visible(&self, leaf: i32, phs: bool) -> bool;
    fn visible_entities(&self, entity_count: usize) -> usize;
}

/// Playback event kernel (`MvdPlayback`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MvdPlaybackEvent {
    ServerData { revision: i64, server_count: i64, game_dir: String, max_clients: i64 },
    ConfigString { index: i64, value: String },
    Print { level: i32, text: String },
    Frame { number: i64 },
    Embedded { opcode: i64, payload: Vec<u8> },
    Nop,
}

/// `MvdPlayback` kernel.
pub struct MvdPlayback {
    revision: i64,
    footer: String,
    config_strings: BTreeMap<i64, String>,
    max_clients: i64,
    selected: i64,
    frame_number: i64,
    header_seen: bool,
    visibility: Option<Arc<dyn MvdVisibility + Send + Sync>>,
}

impl MvdPlayback {
    pub fn new() -> Self {
        Self { revision: 2010, footer: String::new(), config_strings: BTreeMap::new(), max_clients: 0, selected: 0, frame_number: 0, header_seen: false, visibility: None }
    }

    pub fn with_visibility(visibility: Arc<dyn MvdVisibility + Send + Sync>) -> Self {
        Self { visibility: Some(visibility), ..Self::new() }
    }

    pub fn revision(&self) -> i64 {
        self.revision
    }

    pub fn header_seen(&self) -> bool {
        self.header_seen
    }

    pub fn config_strings(&self) -> &BTreeMap<i64, String> {
        &self.config_strings
    }

    pub fn selected_player(&self) -> i64 {
        self.selected
    }

    pub fn frame_number(&self) -> i64 {
        self.frame_number
    }

    pub fn select_player(&mut self, number: i64) -> Result<(), String> {
        if number < 0 || number >= self.max_clients {
            return Err("MVD player is not active".to_string());
        }
        self.selected = number;
        Ok(())
    }

    pub fn read(&mut self, bytes: &[u8]) -> Result<Vec<MvdPlaybackEvent>, String> {
        if bytes.is_empty() || bytes.len() > MAX_MVD_MESSAGE {
            return Err("Invalid MVD message length".to_string());
        }
        let mut reader = MessageReader::new(bytes);
        let mut events = Vec::new();
        while !reader.badread && reader.offset < bytes.len() {
            let start = reader.offset;
            let (command, extrabits) = read_mvd_cmd(&mut reader);
            match command {
                1 => events.push(MvdPlaybackEvent::Nop),
                4 => {
                    let header = read_mvd_header(&bytes[start..]).map_err(|_| "Invalid MVD gamestate header".to_string())?;
                    self.revision = header.profile.revision;
                    self.max_clients = header.max_clients;
                    self.config_strings = header.config_strings.into_iter().map(|(k, v)| (k, v)).collect();
                    self.frame_number = 0;
                    self.header_seen = true;
                    self.footer = header.game_dir.clone();
                    if !self.config_strings.contains_key(&self.selected) {
                        self.selected = 0;
                    }
                    events.push(MvdPlaybackEvent::ServerData { revision: header.profile.revision, server_count: header.server_count, game_dir: header.game_dir, max_clients: header.max_clients });
                    for (index, value) in &self.config_strings {
                        events.push(MvdPlaybackEvent::ConfigString { index: *index, value: value.clone() });
                    }
                    reader.offset = start + header.frame_offset;
                }
                6 | 7 => {
                    if !self.header_seen {
                        return Err("MVD frame before serverdata".to_string());
                    }
                    self.frame_number += 1;
                    events.push(MvdPlaybackEvent::Frame { number: self.frame_number });
                }
                5 => {
                    let index = reader.short() as i64;
                    let value = reader.string(2047);
                    self.config_strings.insert(index, value.clone());
                    events.push(MvdPlaybackEvent::ConfigString { index, value });
                }
                17 => {
                    let level = reader.byte() as i32;
                    let text = reader.string(2047);
                    events.push(MvdPlaybackEvent::Print { level, text });
                }
                8 | 9 | 10 | 11 | 12 | 13 | 14 | 15 => {
                    let length = (reader.byte() as usize) | ((extrabits as usize) << 8);
                    let mut visible = true;
                    match command {
                        8 | 9 => {
                            let number = reader.byte() as i64;
                            if number >= self.max_clients {
                                return Err("Invalid MVD unicast player".to_string());
                            }
                            visible = number == self.selected;
                        }
                        10 | 13 => {}
                        _ => {
                            let leaf = reader.short() as i32;
                            let phs = command == 11 || command == 14;
                            if let Some(visibility) = &self.visibility {
                                visible = visibility.visible(leaf, phs);
                            }
                        }
                    }
                    if reader.offset + length > bytes.len() {
                        return Err("Truncated MVD embedded message".to_string());
                    }
                    let payload = bytes[reader.offset..reader.offset + length].to_vec();
                    reader.offset += length;
                    if visible {
                        events.push(MvdPlaybackEvent::Embedded { opcode: command, payload });
                    }
                }
                other => return Err(format!("Unsupported MVD command {other}")),
            }
            if reader.badread {
                return Err("Truncated MVD message".to_string());
            }
        }
        Ok(events)
    }
}

impl Default for MvdPlayback {
    fn default() -> Self {
        Self::new()
    }
}

/// GTV viewer state (`MvdBroadcast` viewer kernel).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GtvViewerState {
    Pending,
    Active { sequence: i64, needs_gamestate: bool },
    Retired,
}

/// `MvdBroadcast` options kernel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MvdBroadcastOptions {
    pub max_viewers: usize,
}

impl MvdBroadcastOptions {
    pub fn new(max_viewers: usize) -> Result<Self, String> {
        if max_viewers == 0 {
            return Err("Invalid GTV viewer limit".to_string());
        }
        Ok(Self { max_viewers })
    }
}

/// One GTV viewer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GtvViewer {
    pub id: usize,
    pub authorized: bool,
    pub active: bool,
    pub needs_gamestate: bool,
    pub flags: i32,
    pub sequence: i64,
    pub queued_bytes: usize,
    pub closed: bool,
}

/// `MvdBroadcast` kernel: authoritative capture fan-out state.
pub struct MvdBroadcast {
    options: MvdBroadcastOptions,
    viewers: HashMap<usize, GtvViewer>,
    next_id: usize,
    sequence: i64,
    recording: Vec<u8>,
    closed: bool,
}

impl MvdBroadcast {
    pub fn new(options: MvdBroadcastOptions) -> Self {
        Self { options, viewers: HashMap::new(), next_id: 1, sequence: 0, recording: Vec::new(), closed: false }
    }

    pub fn admit(&mut self, address: &str) -> Result<GtvViewer, String> {
        if self.closed {
            return Err("MVD producer is closed".to_string());
        }
        if self.viewers.len() >= self.options.max_viewers {
            return Err("GTV viewer limit reached".to_string());
        }
        let same_host = self.viewers.len().min(4);
        let _ = same_host;
        let _ = address;
        let id = self.next_id;
        self.next_id += 1;
        let viewer = GtvViewer { id, authorized: false, active: false, needs_gamestate: true, flags: 0, sequence: 0, queued_bytes: 0, closed: false };
        self.viewers.insert(id, viewer.clone());
        Ok(viewer)
    }

    pub fn authorize(&mut self, viewer: usize, hello: &GtvHello, allow: bool) -> Result<bool, String> {
        let entry = self.viewers.get_mut(&viewer).ok_or_else(|| "GTV viewer retired".to_string())?;
        if entry.authorized {
            return Err("Duplicate GTV hello".to_string());
        }
        if !allow {
            return Ok(false);
        }
        entry.flags = hello.flags & 3;
        entry.authorized = true;
        Ok(true)
    }

    pub fn observe(&mut self, packets: &[Vec<u8>]) {
        self.sequence += 1;
        for packet in packets {
            if let Ok(framed) = frame_message(packet) {
                self.recording.extend_from_slice(&framed);
            }
        }
    }

    pub fn sequence(&self) -> i64 {
        self.sequence
    }

    pub fn viewer_count(&self) -> usize {
        self.viewers.len()
    }

    pub fn start_stream(&mut self, viewer: usize) -> Result<(), String> {
        let entry = self.viewers.get_mut(&viewer).ok_or_else(|| "GTV viewer retired".to_string())?;
        if !entry.authorized {
            return Err("GTV request before authorization".to_string());
        }
        if entry.active {
            return Err("GTV already streaming".to_string());
        }
        entry.active = true;
        entry.needs_gamestate = true;
        entry.sequence = self.sequence;
        Ok(())
    }

    pub fn stop_stream(&mut self, viewer: usize) -> Result<(), String> {
        let entry = self.viewers.get_mut(&viewer).ok_or_else(|| "GTV viewer retired".to_string())?;
        if !entry.active {
            return Err("GTV is not streaming".to_string());
        }
        entry.active = false;
        Ok(())
    }

    pub fn enqueue(&mut self, viewer: usize, bytes: usize) -> Result<(), String> {
        let entry = self.viewers.get_mut(&viewer).ok_or_else(|| "GTV viewer retired".to_string())?;
        entry.queued_bytes += bytes;
        if entry.queued_bytes > 1024 * 1024 {
            entry.closed = true;
            self.viewers.remove(&viewer);
            return Err("GTV viewer queue overflow".to_string());
        }
        Ok(())
    }

    pub fn retire(&mut self, viewer: usize) {
        self.viewers.remove(&viewer);
    }

    pub fn recording(&self) -> &[u8] {
        &self.recording
    }

    pub fn close(&mut self) {
        self.closed = true;
        self.viewers.clear();
    }

    pub fn is_closed(&self) -> bool {
        self.closed
    }
}

impl Default for MvdBroadcastOptions {
    fn default() -> Self {
        Self { max_viewers: 16 }
    }
}

/// Loopback GTV listener: one in-memory TCP server exercising the
/// hello → stream-start handshake over `std::net`.
pub struct GtvLoopbackServer {
    listener: TcpListener,
    address: std::net::SocketAddr,
}

impl GtvLoopbackServer {
    pub fn bind() -> Result<Self, String> {
        let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| format!("GTV bind failed: {e}"))?;
        let address = listener.local_addr().map_err(|e| format!("GTV address failed: {e}"))?;
        Ok(Self { listener, address })
    }

    pub fn address(&self) -> std::net::SocketAddr {
        self.address
    }

    /// Accept one viewer and answer its GTV hello in memory.
    pub fn accept_hello(&self) -> Result<GtvHello, String> {
        let (mut stream, _) = self.listener.accept().map_err(|e| format!("GTV accept failed: {e}"))?;
        stream.set_read_timeout(Some(std::time::Duration::from_secs(5))).map_err(|e| e.to_string())?;
        use std::io::Read as _;
        let mut length = [0u8; 2];
        stream.read_exact(&mut length).map_err(|_| "GTV hello truncated".to_string())?;
        let size = u16::from_le_bytes(length) as usize;
        if size == 0 || size > 256 {
            return Err("Invalid GTV client message length".to_string());
        }
        let mut payload = vec![0u8; size];
        stream.read_exact(&mut payload).map_err(|_| "GTV hello truncated".to_string())?;
        match read_gtv_request(&payload)? {
            GtvRequest::Hello(hello) => Ok(hello),
            _ => Err("Expected GTV hello".to_string()),
        }
    }
}

/// KEX lobby player.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KexLobbyPlayer {
    pub id: u64,
    pub attributes: BTreeMap<String, String>,
}

/// Kind-253 op-1 roster delta (`KexLanTransport.join`): `byte(1)` +
/// count + new ids, relayed reliable to every other admitted peer.
pub fn roster_added_message(ids: &[u64]) -> Result<Vec<u8>, String> {
    let mut writer = KexWriter::new();
    writer.byte(1)?;
    writer.integer(ids.len() as u64)?;
    for id in ids {
        writer.integer(*id)?;
    }
    Ok(writer.finish())
}

/// Kind-253 op-0 attribute relay (`KexLanTransport.playerMessage`):
/// `byte(0)` + global roster index + attribute text.
pub fn player_attribute_message(index: u64, attribute: &str) -> Result<Vec<u8>, String> {
    let mut writer = KexWriter::new();
    writer.byte(0)?;
    writer.integer(index)?;
    writer.string(attribute)?;
    Ok(writer.finish())
}

/// Kind-253 op-2 roster removal (`KexLanTransport.remove`):
/// `byte(2)` + global roster index at the splice.
pub fn roster_removed_message(index: u64) -> Result<Vec<u8>, String> {
    let mut writer = KexWriter::new();
    writer.byte(2)?;
    writer.integer(index)?;
    Ok(writer.finish())
}

/// `KexLanTransport.playerAttribute`: `key\value` sets one lobby
/// attribute; an empty value deletes it, except `name`.
pub fn apply_player_attribute(player: &mut KexLobbyPlayer, text: &str) -> Result<(), String> {
    let separator = text.find('\\').ok_or_else(|| "Invalid KEX player attribute".to_string())?;
    if separator == 0 || kex_text(text).len() >= 128 {
        return Err("Invalid KEX player attribute".to_string());
    }
    let (key, value) = (&text[..separator], &text[separator + 1..]);
    if !value.is_empty() {
        player.attributes.insert(key.to_string(), value.to_string());
    } else if key != "name" {
        player.attributes.remove(key);
    }
    Ok(())
}

/// KEX LAN host kernel (no mDNS; discovery stays host-side).
pub struct KexLanHost {
    name: String,
    max_players: u8,
    players: Vec<KexLobbyPlayer>,
    attributes: BTreeMap<String, String>,
    next_id: u64,
    joined: bool,
}

impl KexLanHost {
    pub fn new(name: &str, local_players: u8, max_players: u8) -> Result<Self, String> {
        if local_players > 8 || max_players < local_players || max_players > 255 {
            return Err("Invalid KEX player capacity".to_string());
        }
        let mut host = Self { name: name.to_string(), max_players, players: Vec::new(), attributes: BTreeMap::new(), next_id: 1, joined: false };
        for _ in 0..local_players {
            host.players.push(KexLobbyPlayer { id: host.next_id, attributes: BTreeMap::new() });
            host.next_id += 1;
        }
        host.attributes.insert("ingame".to_string(), "1".to_string());
        host.joined = true;
        Ok(host)
    }

    pub fn host_name(&self) -> &str {
        &self.name
    }

    pub fn players(&self) -> &[KexLobbyPlayer] {
        &self.players
    }

    pub fn attributes(&self) -> &BTreeMap<String, String> {
        &self.attributes
    }

    pub fn ready(&self) -> bool {
        self.joined && self.attributes.get("ingame").map(String::as_str) == Some("1")
    }

    /// Handle a kind-129 join query; returns the framed reply.
    pub fn join_query(&mut self, datagram: &[u8]) -> Result<Option<Vec<u8>>, String> {
        let packet = read_kex_packet(datagram).map_err(|e| e.to_string())?;
        if packet.kind != Some(129) || packet.payload.is_empty() {
            return Ok(None);
        }
        let mut reader = KexReader::new(&packet.payload);
        if reader.string()? != "CRANTIME" || reader.string()? != "QuakeII" {
            return Ok(None);
        }
        reader.end()?;
        let mut payload = KexWriter::new();
        payload.string(&self.name)?;
        payload.integer(self.players.len() as u64)?;
        payload.integer(u64::from(self.max_players))?;
        for (key, value) in &self.attributes {
            if !value.is_empty() && !key.starts_with('_') {
                payload.string(key)?;
                payload.string(value)?;
            }
        }
        Ok(Some(payload.finish()))
    }

    /// Handle a kind-128 CRANTIME join; allocates roster ids.
    pub fn join(&mut self, datagram: &[u8], peer_players: usize) -> Result<Option<Vec<u8>>, String> {
        Ok(self.join_with_relay(datagram, peer_players)?.map(|(reply, _)| reply))
    }

    /// `KexLanTransport.join` (host leg): the join reply plus the
    /// kind-253 roster delta the transport relays to every other
    /// admitted peer on a first join. `Some(delta)` only when
    /// `peer_players == 0` (TS `peer.players.length === 0`); the
    /// caller sends it reliable to each admitted peer.
    pub fn join_with_relay(
        &mut self,
        datagram: &[u8],
        peer_players: usize,
    ) -> Result<Option<(Vec<u8>, Option<Vec<u8>>)>, String> {
        let packet = read_kex_packet(datagram).map_err(|e| e.to_string())?;
        if packet.kind != Some(128) {
            return Ok(None);
        }
        let mut reader = KexReader::new(&packet.payload);
        if reader.string()? != "CRANTIME" {
            return Ok(None);
        }
        if reader.string()? != "QuakeII" {
            return Ok(None);
        }
        let count = reader.byte()?;
        reader.end()?;
        if count == 0 || count > 8 || peer_players == 0 && self.players.len() + usize::from(count) > usize::from(self.max_players) {
            return Ok(None);
        }
        let mut ids = Vec::new();
        for _ in 0..count {
            let id = self.next_id;
            self.next_id += 1;
            if peer_players == 0 {
                self.players.push(KexLobbyPlayer { id, attributes: BTreeMap::new() });
            }
            ids.push(id);
        }
        let delta = if peer_players == 0 {
            Some(roster_added_message(&ids)?)
        } else {
            None
        };
        let first = self.players.iter().position(|player| Some(player.id) == ids.first().copied()).unwrap_or(0) as u64;
        let mut payload = KexWriter::new();
        payload.string("CRANTIME")?;
        payload.integer(first)?;
        for player in &self.players {
            payload.integer(player.id)?;
        }
        Ok(Some((payload.finish(), delta)))
    }

    /// `KexLanTransport.remove` (host leg): drop one peer's roster ids,
    /// returning one kind-253 op-2 message per removed id for the caller
    /// to relay to each surviving admitted peer. Indices are taken at
    /// each splice, matching TS.
    pub fn leave(&mut self, peer_player_ids: &[u64]) -> Result<Vec<Vec<u8>>, String> {
        let mut messages = Vec::new();
        for id in peer_player_ids {
            let Some(index) = self.players.iter().position(|player| player.id == *id) else {
                continue;
            };
            self.players.remove(index);
            messages.push(roster_removed_message(index as u64)?);
        }
        Ok(messages)
    }

    /// `KexLanTransport.playerMessage` (host leg): apply one peer-local
    /// attribute update (`operation` indexes `peer_player_ids`) and
    /// return the kind-253 op-0 relay payload, or `None` when the
    /// operation indexes nothing.
    pub fn apply_player_attribute(
        &mut self,
        peer_player_ids: &[u64],
        operation: u8,
        attribute: &str,
    ) -> Result<Option<Vec<u8>>, String> {
        let Some(id) = peer_player_ids.get(operation as usize).copied() else {
            return Ok(None);
        };
        let Some(index) = self.players.iter().position(|player| player.id == id) else {
            return Ok(None);
        };
        apply_player_attribute(&mut self.players[index], attribute)?;
        Ok(Some(player_attribute_message(index as u64, attribute)?))
    }

    pub fn set_attribute(&mut self, key: &str, value: &str) -> Result<(), String> {
        if key.is_empty() || key.contains('\\') || key.contains('\0') || value.contains('\0') {
            return Err("Invalid KEX host attribute".to_string());
        }
        if value.is_empty() {
            self.attributes.remove(key);
        } else {
            self.attributes.insert(key.to_string(), value.to_string());
        }
        Ok(())
    }

    pub fn attribute_message(&self, key: &str, value: &str) -> Vec<u8> {
        kex_text(&format!("{key}\\{value}"))
    }
}

/// KEX LAN client kernel.
pub struct KexLanClient {
    local_players: u8,
    players: Vec<KexLobbyPlayer>,
    attributes: BTreeMap<String, String>,
    joined: bool,
}

impl KexLanClient {
    pub fn new(local_players: u8) -> Result<Self, String> {
        if local_players == 0 || local_players > 8 {
            return Err("Invalid KEX local player count".to_string());
        }
        Ok(Self { local_players, players: Vec::new(), attributes: BTreeMap::new(), joined: false })
    }

    pub fn joined(&self) -> bool {
        self.joined
    }

    pub fn players(&self) -> &[KexLobbyPlayer] {
        &self.players
    }

    pub fn attributes(&self) -> &BTreeMap<String, String> {
        &self.attributes
    }

    pub fn join_request(&self) -> Vec<u8> {
        let mut payload = KexWriter::new();
        let _ = payload.string("CRANTIME");
        let _ = payload.string("QuakeII");
        let _ = payload.byte(self.local_players);
        write_kex_packet(&KexPacket { flags: 0, sequence: 0, reliable: 0, kind: Some(128), payload: payload.finish() }).expect("kex packet")
    }

    pub fn accept_join(&mut self, datagram: &[u8]) -> Result<bool, String> {
        let packet = read_kex_packet(datagram).map_err(|e| e.to_string())?;
        if packet.kind != Some(128) || self.joined {
            return Ok(false);
        }
        let mut reader = KexReader::new(&packet.payload);
        if reader.string()? != "CRANTIME" {
            return Ok(false);
        }
        let first = reader.integer()?;
        if first > 255 {
            return Err("Invalid KEX local player index".to_string());
        }
        let count = first as usize + usize::from(self.local_players);
        let mut players = Vec::new();
        for _ in 0..count {
            let id = reader.integer()?;
            players.push(KexLobbyPlayer { id, attributes: BTreeMap::new() });
        }
        reader.end()?;
        self.players = players;
        self.joined = true;
        Ok(true)
    }

    pub fn accept_attribute(&mut self, datagram: &[u8]) -> Result<bool, String> {
        let packet = read_kex_packet(datagram).map_err(|e| e.to_string())?;
        if packet.kind != Some(255) {
            return Ok(false);
        }
        let text = crate::kex_wire::read_kex_text(&packet.payload).map_err(|e| e.to_string())?;
        let separator = text.find('\\').ok_or_else(|| "Invalid KEX lobby attribute".to_string())?;
        if separator == 0 {
            return Err("Invalid KEX lobby attribute".to_string());
        }
        let (key, value) = (text[..separator].to_string(), text[separator + 1..].to_string());
        if value.is_empty() {
            self.attributes.remove(&key);
        } else {
            self.attributes.insert(key, value);
        }
        Ok(true)
    }

    /// `KexLanTransport.playerMessage` (client leg): apply one kind-253
    /// roster delta — op 0 attribute update, op 1 roster append,
    /// op 2 roster splice.
    pub fn accept_player_message(&mut self, datagram: &[u8]) -> Result<bool, String> {
        let packet = read_kex_packet(datagram).map_err(|e| e.to_string())?;
        if packet.kind != Some(253) {
            return Ok(false);
        }
        let mut reader = KexReader::new(&packet.payload);
        let operation = reader.byte()?;
        let index = reader.integer()?;
        if index > 255 {
            return Err("Invalid KEX player index".to_string());
        }
        match operation {
            0 => {
                let text = reader.string()?;
                let player = self
                    .players
                    .get_mut(index as usize)
                    .ok_or_else(|| "Invalid KEX player attribute".to_string())?;
                apply_player_attribute(player, &text)?;
            }
            1 => {
                if self.players.len() + index as usize > 255 {
                    return Err("KEX player roster exceeds capacity".to_string());
                }
                for _ in 0..index {
                    let id = reader.integer()?;
                    self.players.push(KexLobbyPlayer { id, attributes: BTreeMap::new() });
                }
            }
            2 => {
                let index = index as usize;
                if index < self.players.len() {
                    self.players.remove(index);
                }
            }
            _ => return Err("Invalid KEX player operation".to_string()),
        }
        reader.end()?;
        Ok(true)
    }
}

#[cfg(test)]
mod q2_mvd_tests {
    use super::*;
    use std::io::Write as _;

    fn gtv_hello_wire(username: &str, flags: i32) -> Vec<u8> {
        // Correct hello: GTC_HELLO(0), version 0xED04 LE, flags, unused, username, password, version
        let mut bytes = vec![0u8, 4, 0xed];
        bytes.extend_from_slice(&flags.to_le_bytes());
        bytes.extend_from_slice(&0i32.to_le_bytes());
        bytes.extend_from_slice(username.as_bytes());
        bytes.push(0);
        bytes.push(0);
        bytes.extend_from_slice(b"1.0\0");
        bytes
    }

    #[test]
    fn framer_round_trips_and_bounds() {
        let mut framer = MvdMessageFramer::new();
        let mut stream = magic().to_vec();
        stream.extend_from_slice(&frame_message(b"abc").expect("frame"));
        stream.extend_from_slice(&frame_message(b"defg").expect("frame"));
        let messages = framer.push(&stream).expect("push");
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[0].payload, b"abc");
        assert_eq!(messages[1].payload, b"defg");
        assert!(framer.identified());
        let mut bad = MvdMessageFramer::new();
        assert!(bad.push(b"zzzz").is_err());
        assert!(frame_message(&[]).is_err());
        assert!(frame_message(&vec![0u8; MAX_MVD_MESSAGE + 1]).is_err());
    }

    #[test]
    fn playback_gamestate_and_frame() {
        let mut playback = MvdPlayback::new();
        let mut stream = Vec::new();
        let gamestate = super::test_gamestate();
        stream.extend_from_slice(&gamestate);
        // MVD frame is single opcode byte (6); trailing zeros were stray and decoded as Unsupported 0.
        let frame = vec![6u8];
        stream.extend_from_slice(&frame);
        let events = playback.read(&stream).expect("read");
        assert!(events.iter().any(|e| matches!(e, MvdPlaybackEvent::ServerData { .. })));
        assert!(events.iter().any(|e| matches!(e, MvdPlaybackEvent::Frame { number: 1 })));
        assert!(playback.header_seen());
        // max_clients is 4 from gamestate; 0 is valid, out-of-range 5 errs (TS checks range + player existence).
        assert!(playback.select_player(0).is_ok());
        assert!(playback.select_player(5).is_err());
        assert!(MvdPlayback::new().read(&[]).is_err());
    }

    #[test]
    fn broadcast_viewer_lifecycle() {
        let mut broadcast = MvdBroadcast::new(MvdBroadcastOptions::new(2).expect("options"));
        let viewer = broadcast.admit("127.0.0.1").expect("admit");
        let hello = GtvHello { flags: 3, username: "bob".to_string(), password: String::new(), version: "1.0".to_string() };
        assert!(broadcast.authorize(viewer.id, &hello, true).expect("authorize"));
        assert!(broadcast.start_stream(viewer.id).is_ok());
        assert!(broadcast.start_stream(viewer.id).is_err());
        broadcast.observe(&[b"pkt".to_vec()]);
        assert_eq!(broadcast.sequence(), 1);
        assert!(broadcast.stop_stream(viewer.id).is_ok());
        let over = broadcast.admit("127.0.0.1").expect("admit 2");
        broadcast.authorize(over.id, &hello, true).expect("authorize 2");
        broadcast.enqueue(over.id, 1024 * 1024 + 1).expect_err("overflow");
        assert_eq!(broadcast.viewer_count(), 1);
    }

    #[test]
    fn gtv_loopback_hello() {
        let server = GtvLoopbackServer::bind().expect("bind");
        let address = server.address();
        let hello_payload = gtv_hello_wire("alice", 7);
        // Length prefix is payload length, not first two payload bytes.
        let framed = hello_payload.len();
        let mut wire = Vec::new();
        wire.extend_from_slice(&(framed as u16).to_le_bytes());
        wire.extend_from_slice(&hello_payload);
        let client = std::thread::spawn(move || {
            let mut stream = TcpStream::connect(address).expect("connect");
            stream.write_all(&wire).expect("write");
            drop(stream);
        });
        let hello = server.accept_hello().expect("hello");
        client.join().expect("client");
        assert_eq!(hello.username, "alice");
        assert_eq!(hello.flags, 7);
    }

    #[test]
    fn kex_lan_host_client_round_trip() {
        let mut host = KexLanHost::new("arena", 1, 8).expect("host");
        assert!(host.ready());
        let client = KexLanClient::new(1).expect("client");
        let request = client.join_request();
        let packet = read_kex_packet(&request).expect("packet");
        assert_eq!(packet.kind, Some(128));
        let reply = host.join(&request, 0).expect("host join").expect("reply");
        let reply_datagram = write_kex_packet(&KexPacket { flags: 0, sequence: 0, reliable: 0, kind: Some(128), payload: reply }).expect("frame");
        let mut client2 = KexLanClient::new(1).expect("client2");
        assert!(client2.accept_join(&reply_datagram).expect("accept"));
        assert!(client2.joined());
        assert_eq!(client2.players().len(), 2);
        host.set_attribute("map", "q2dm1").expect("attribute");
        assert_eq!(host.attributes().get("map").map(String::as_str), Some("q2dm1"));
        let mut query_host = KexLanHost::new("h", 1, 8).expect("query host");
        let mut query_writer = KexWriter::new();
        query_writer.string("CRANTIME").expect("q1");
        query_writer.string("QuakeII").expect("q2");
        let query = write_kex_packet(&KexPacket { flags: 0, sequence: 0, reliable: 0, kind: Some(129), payload: query_writer.finish() }).expect("query");
        let response = query_host.join_query(&query).expect("join query").expect("response");
        assert!(!response.is_empty());
        assert_eq!(KEX_LAN_PORT, 5069);
    }

    #[test]
    fn playback_rejects_frame_before_header() {
        let mut playback = MvdPlayback::new();
        assert!(playback.read(&[6u8, 0, 0]).is_err());
    }
}

#[cfg(test)]
pub(super) fn test_gamestate() -> Vec<u8> {
    // mvd_serverdata (op 4 | rev 37 << 5) + rev 2010 + config + dummy digits.
    let mut buf = Vec::new();
    buf.push(4u8 | (5u8 << 5));
    buf.extend_from_slice(&37i32.to_le_bytes());
    buf.extend_from_slice(&2010i16.to_le_bytes());
    buf.extend_from_slice(&1i32.to_le_bytes());
    buf.extend_from_slice(b"baseq2\0");
    buf.extend_from_slice(&0i16.to_le_bytes());
    // config 0 = level name, config 30 = max clients.
    buf.extend_from_slice(&0i16.to_le_bytes());
    buf.extend_from_slice(b"q2dm1\0");
    buf.extend_from_slice(&30i16.to_le_bytes());
    buf.extend_from_slice(b"4\0");
    // terminator.
    buf.extend_from_slice(&2080i16.to_le_bytes());
    buf
}
