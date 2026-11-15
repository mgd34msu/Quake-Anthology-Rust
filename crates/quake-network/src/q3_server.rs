// SPDX-License-Identifier: GPL-2.0-or-later
// NEEDS-LIB-REGISTRATION: pub mod q3_server; in crates/quake-network/src/lib.rs
//! Q3 server connection host.
//! Port of `src/network/q3/server.ts` (`Q3ServerConnection`,
//! `q3RateMilliseconds`) and `src/network/q3/download.ts`
//! (`Q3ServerDownload`).
//!
//! The channel, reliable rings and message codecs live in their own
//! modules; this file owns the server-side phase machine
//! (`connected`/`primed`/`active`/`zombie`), movement filtering,
//! rate timing and the download block window. Host callbacks (server
//! id, checksum feed, pure flag, command/think/enter-world/drop)
//! stay trait seams so the connection never touches the simulation.

use crate::q3_message::{MessageWriter, WireUserCommand};
use crate::q3_netchan::{ChannelResult, ChannelRole, Netchannel};
use crate::q3_pure::{check_q3_download_name, q3_stock_package, verify_q3_pure_command, Q3PureResult, Q3PureServer};
use crate::q3_reliable::{ReliableCommand, ServerReliableCommands};

/// `Q3ServerRate`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Q3ServerRate {
    pub rate: i32,
    pub max_rate: i32,
    pub snapshot_msec: i32,
    pub local: bool,
    pub force_lan: bool,
    pub lan: bool,
}

/// `q3RateMilliseconds` (`sv_client.c` snapshot pacing).
pub fn q3_rate_milliseconds(message_size: i32, rate: i32, max_rate: i32) -> i32 {
    let message_size = message_size.min(1500);
    let mut rate = rate;
    if max_rate != 0 {
        rate = rate.min(max_rate.max(1000));
    }
    if rate == 0 {
        return 1000;
    }
    (message_size.wrapping_add(48).wrapping_mul(1000)) / rate
}

/// Server host bindings.
pub trait Q3ServerBindings {
    fn server_id(&self) -> i32;
    fn restarted_server_id(&self) -> i32;
    fn checksum_feed(&self) -> i32;
    fn pure(&self) -> bool;
    fn debug_build(&self) -> bool;
    fn time(&self) -> i32;
    fn client_running(&self) -> bool;
    fn flood_protect(&self) -> bool;
    fn download_name(&self) -> String;
    fn command(&self, command: &ReliableCommand, client_ok: bool) -> Result<bool, String>;
    fn enter_world(&self, command: &WireUserCommand) -> Result<(), String>;
    fn think(&self, command: &WireUserCommand) -> Result<(), String>;
    fn resend_gamestate(&self) -> Result<(), String>;
    fn drop(&self, reason: &str) -> Result<(), String>;
    fn print(&self, text: &str);
}

/// Connection phase.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q3Phase {
    Connected,
    Primed,
    Active,
    Zombie,
}

/// `Q3ServerConnection` state kernel (host calls out).
pub struct Q3ServerConnection {
    pub channel: Netchannel,
    pub reliable: ServerReliableCommands,
    pub phase: Q3Phase,
    pub last_client_command: i32,
    pub last_client_command_string: String,
    pub message_acknowledge: i32,
    pub delta_message: i32,
    pub gamestate_message_number: i32,
    pub last_user_command: WireUserCommand,
    pub pure_authentic: bool,
    pub got_pure_command: bool,
    pub next_snapshot_time: i32,
    pub rate_delayed: bool,
    pub reliable_sent: i32,
    pub next_reliable_time: i32,
    challenge: i32,
    last_resend: Option<i32>,
    queued: Vec<Vec<u8>>,
}

impl Q3ServerConnection {
    pub fn new(challenge: i32, qport: u16) -> Result<Self, String> {
        Ok(Self {
            channel: Netchannel::new(ChannelRole::Server, qport)?,
            reliable: ServerReliableCommands::new(),
            phase: Q3Phase::Connected,
            last_client_command: 0,
            last_client_command_string: String::new(),
            message_acknowledge: 0,
            delta_message: -1,
            gamestate_message_number: -1,
            last_user_command: WireUserCommand::zero(),
            pure_authentic: false,
            got_pure_command: false,
            next_snapshot_time: 0,
            rate_delayed: false,
            reliable_sent: 0,
            next_reliable_time: 0,
            challenge,
            last_resend: None,
            queued: Vec::new(),
        })
    }

    pub fn challenge(&self) -> i32 {
        self.challenge
    }

    pub fn is_zombie(&self) -> bool {
        self.phase == Q3Phase::Zombie
    }

    /// `receiveDatagram` channel leg (packet accepted vs rejected).
    pub fn receive_datagram(&mut self, packet: &[u8]) -> ChannelResult {
        let result = self.channel.receive(packet, None);
        if matches!(result, ChannelResult::Accepted { .. }) && self.phase == Q3Phase::Zombie {
            return ChannelResult::Rejected { reason: crate::q3_netchan::Rejection::Sequence };
        }
        if matches!(result, ChannelResult::Accepted { .. }) {
            // The datagram is owned by the channel; the client-message
            // reader runs at the host boundary (q3_client_message).
            return result;
        }
        result
    }

    /// `executeMessage` header/sequence gate.
    pub fn check_header(&mut self, bindings: &dyn Q3ServerBindings, server_id: i32, message_acknowledge: i32, reliable_acknowledge: i32) -> Result<(), String> {
        let _ = bindings;
        self.message_acknowledge = message_acknowledge;
        if message_acknowledge < 0 {
            if bindings.debug_build() {
                bindings.drop("DEBUG: illegible client message")?;
            }
            return Ok(());
        }
        self.reliable.acknowledge_through(reliable_acknowledge).map_err(|_| "illegible client message".to_string())?;
        if self.reliable.acknowledge() < self.reliable.sequence().wrapping_sub(64) {
            if bindings.debug_build() {
                bindings.drop("DEBUG: illegible client message")?;
            }
            let sequence = self.reliable.sequence();
            let _ = self.reliable.acknowledge_through(sequence);
            return Ok(());
        }
        if server_id != bindings.server_id() && bindings.download_name().is_empty() && !self.last_client_command_string.contains("nextdl") {
            if server_id >= bindings.restarted_server_id() && server_id < bindings.server_id() {
                return Ok(());
            }
            let now = bindings.time();
            let resend_due = self.last_resend.is_none() || now.wrapping_sub(self.last_resend.unwrap()) >= 1000;
            if message_acknowledge > self.gamestate_message_number && resend_due {
                self.last_resend = Some(now);
                bindings.resend_gamestate()?;
            }
            return Ok(());
        }
        Ok(())
    }

    /// Accept one reliable command sequence; returns false when the
    /// host retired the world or the connection dropped.
    pub fn accept_command(&mut self, bindings: &dyn Q3ServerBindings, command: &ReliableCommand) -> Result<bool, String> {
        if self.last_client_command >= command.sequence {
            return Ok(true);
        }
        if command.sequence > self.last_client_command.wrapping_add(1) {
            bindings.drop("Lost reliable commands")?;
            return Ok(false);
        }
        let client_ok = bindings.client_running() || self.phase != Q3Phase::Active || !bindings.flood_protect() || bindings.time() >= self.next_reliable_time;
        self.next_reliable_time = bindings.time().wrapping_add(1000);
        if !bindings.command(command, client_ok)? {
            return Ok(false);
        }
        self.last_client_command = command.sequence;
        self.last_client_command_string = command.text.chars().take(1023).collect();
        Ok(self.phase != Q3Phase::Zombie)
    }

    /// `userMove` movement filter.
    pub fn user_move(&mut self, bindings: &dyn Q3ServerBindings, commands: &[WireUserCommand], delta_message: i32) -> Result<(), String> {
        self.delta_message = delta_message;
        if bindings.pure() && !self.pure_authentic && !self.got_pure_command {
            if self.phase == Q3Phase::Active {
                bindings.resend_gamestate()?;
            }
            return Ok(());
        }
        if self.phase == Q3Phase::Primed {
            if let Some(first) = commands.first() {
                self.last_user_command = first.clone();
            }
            self.phase = Q3Phase::Active;
            bindings.enter_world(&self.last_user_command.clone())?;
        }
        if bindings.pure() && !self.pure_authentic {
            bindings.drop("Cannot validate pure client!")?;
            return Ok(());
        }
        if self.phase != Q3Phase::Active {
            self.delta_message = -1;
            return Ok(());
        }
        let latest = commands.last().cloned().ok_or_else(|| "Missing decoded user command".to_string())?;
        for command in commands {
            if command.server_time > latest.server_time || command.server_time <= self.last_user_command.server_time {
                continue;
            }
            self.last_user_command = command.clone();
            bindings.think(command)?;
        }
        Ok(())
    }

    /// `transmit`: finish a server message, queueing behind unsent
    /// fragments. Returns the encoded plaintext.
    pub fn transmit(&mut self, bindings: &dyn Q3ServerBindings, writer: &mut MessageWriter, rate: &Q3ServerRate) -> Vec<u8> {
        let now = bindings.time();
        crate::q3_server_message::SERVER_OPCODE_EOF as i32;
        let _ = writer.write_byte(crate::q3_server_message::SERVER_OPCODE_EOF);
        let plaintext = writer.to_bytes();
        let interval;
        if rate.local || (rate.force_lan && rate.lan) {
            self.next_snapshot_time = now.wrapping_sub(1);
        } else {
            let mut interval_value = q3_rate_milliseconds(writer.byte_length() as i32, rate.rate, rate.max_rate);
            if interval_value < rate.snapshot_msec {
                interval_value = rate.snapshot_msec;
                self.rate_delayed = false;
            } else {
                self.rate_delayed = true;
            }
            self.next_snapshot_time = now.wrapping_add(interval_value);
            if self.phase != Q3Phase::Active && bindings.download_name().is_empty() && self.next_snapshot_time < now.wrapping_add(1000) {
                self.next_snapshot_time = now.wrapping_add(1000);
            }
            interval = interval_value;
            let _ = interval;
        }
        plaintext
    }

    pub fn queued_count(&self) -> usize {
        self.queued.len()
    }

    /// `verifyPure` wrapper.
    pub fn verify_pure(&mut self, bindings: &dyn Q3ServerBindings, server: &Q3PureServer, argv: &[String], send_rejected: impl FnOnce(&mut Self, &dyn Q3ServerBindings)) -> Result<Q3PureResult, String> {
        let result = verify_q3_pure_command(server, argv);
        if matches!(result, Q3PureResult::Ignored(_)) {
            return Ok(result);
        }
        self.got_pure_command = true;
        self.pure_authentic = matches!(result, Q3PureResult::Authentic);
        if matches!(result, Q3PureResult::Rejected) {
            self.next_snapshot_time = -1;
            self.phase = Q3Phase::Active;
            send_rejected(self, bindings);
            bindings.drop("Unpure client detected. Invalid .PK3 files referenced!")?;
        }
        Ok(result)
    }
}

/// Download server bindings.
pub trait Q3ServerDownloadBindings {
    fn open(&self, name: &str) -> Result<Option<DownloadReadFile>, String>;
    fn enabled(&self) -> bool;
    fn pure(&self) -> bool;
    fn drop(&self, reason: &str) -> Result<(), String>;
    fn print(&self, text: &str);
}

/// In-memory download file.
pub struct DownloadReadFile {
    pub size: i64,
    pub data: Vec<u8>,
    offset: usize,
}

impl DownloadReadFile {
    pub fn new(data: Vec<u8>) -> Self {
        Self { size: data.len() as i64, data, offset: 0 }
    }

    pub fn read(&mut self, buffer: &mut [u8]) -> Result<usize, String> {
        let remaining = self.data.len().saturating_sub(self.offset);
        let taken = buffer.len().min(remaining);
        buffer[..taken].copy_from_slice(&self.data[self.offset..self.offset + taken]);
        self.offset += taken;
        Ok(taken)
    }
}

/// `Q3ServerDownload` (`download.ts` server half).
pub struct Q3ServerDownload {
    name: String,
    file: Option<DownloadReadFile>,
    blocks: Vec<[u8; 2048]>,
    block_sizes: [i32; 8],
    size: i32,
    count: i32,
    current_block: i32,
    client_block: i32,
    xmit_block: i32,
    eof: bool,
    send_time: i32,
}

impl Q3ServerDownload {
    pub fn new() -> Self {
        Self { name: String::new(), file: None, blocks: vec![[0u8; 2048]; 8], block_sizes: [0; 8], size: 0, count: 0, current_block: 0, client_block: 0, xmit_block: 0, eof: false, send_time: 0 }
    }

    pub fn begin(&mut self, name: &str) {
        self.close();
        let nul = name.find('\0');
        let limit = nul.unwrap_or(name.len()).min(63);
        self.name = name[..limit].to_string();
    }

    pub fn close(&mut self) {
        self.file = None;
        self.name.clear();
    }

    pub fn acknowledge(&mut self, bindings: &dyn Q3ServerDownloadBindings, block: i32, time: i32) -> Result<(), String> {
        if block != self.client_block {
            return bindings.drop("broken download");
        }
        if self.block_sizes[(self.client_block as usize) % 8] == 0 {
            self.close();
            return Ok(());
        }
        self.send_time = time;
        self.client_block = self.client_block.wrapping_add(1);
        Ok(())
    }

    fn open_file(&mut self, bindings: &dyn Q3ServerDownloadBindings, writer: &mut MessageWriter) -> Result<bool, String> {
        let stock = q3_stock_package(&self.name);
        let enabled = bindings.enabled();
        if enabled && stock.is_none() {
            check_q3_download_name(&self.name)?;
            if let Some(file) = bindings.open(&self.name)? {
                let size = file.size;
                if size > 0 && size <= 0x7fff_ffff {
                    self.size = size as i32;
                    self.file = Some(file);
                    self.current_block = 0;
                    self.client_block = 0;
                    self.xmit_block = 0;
                    self.count = 0;
                    self.eof = false;
                    return Ok(true);
                }
            }
        }
        let error = match stock {
            Some("missionpack") => format!("Cannot autodownload Team Arena file \"{}\"\nThe Team Arena mission pack can be found in your local game store.", self.name),
            Some(_) => format!("Cannot autodownload id pk3 file \"{}\"", self.name),
            None if !enabled => {
                let hint = if bindings.pure() {
                    "You will need to get this file elsewhere before you can connect to this pure server.\n".to_string()
                } else {
                    "The server you are connecting to is not a pure server, set autodownload to No in your settings and you might be able to join the game anyway.\n".to_string()
                };
                format!("Could not download \"{}\" because autodownloading is disabled on the server.\n\n{hint}", self.name)
            }
            _ => format!("File \"{}\" not found on server for autodownloading.\n", self.name),
        };
        let _ = writer.write_byte(crate::q3_server_message::SERVER_OPCODE_DOWNLOAD);
        let _ = writer.write_short(0);
        let _ = writer.write_long(-1);
        let _ = writer.write_string(Some(&error.chars().take(1023).collect::<String>()));
        self.close();
        Ok(false)
    }

    pub fn write(&mut self, bindings: &dyn Q3ServerDownloadBindings, writer: &mut MessageWriter, time: i32, rate: i32, max_rate: i32, snapshot_msec: i32) -> Result<(), String> {
        if self.name.is_empty() {
            return Ok(());
        }
        if self.file.is_none() && !self.open_file(bindings, writer)? {
            return Ok(());
        }
        let mut next_block = self.current_block;
        {
            let file = self.file.as_mut().ok_or_else(|| "Opened Q3 download has no file".to_string())?;
            while next_block.wrapping_sub(self.client_block) < 8 && self.size != self.count {
                let index = (next_block as usize) % 8;
                let buffer = &mut self.blocks[index];
                let bytes = file.read(buffer).map_err(|_| "Source download file changed or returned an invalid read".to_string())?;
                if bytes == 0 || bytes > buffer.len() || self.count + bytes as i32 > self.size {
                    self.close();
                    return Err("Source download file changed or returned an invalid read".to_string());
                }
                self.block_sizes[index] = bytes as i32;
                self.count = self.count.wrapping_add(bytes as i32);
                next_block = next_block.wrapping_add(1);
            }
        }
        self.current_block = next_block;
        if self.count == self.size && !self.eof && self.current_block.wrapping_sub(self.client_block) < 8 {
            self.block_sizes[(self.current_block as usize) % 8] = 0;
            self.current_block = self.current_block.wrapping_add(1);
            self.eof = true;
        }
        let mut effective_rate = rate;
        if max_rate != 0 {
            effective_rate = effective_rate.min(max_rate.max(1000));
        }
        let mut blocks = if effective_rate == 0 { 1 } else { ((effective_rate.wrapping_mul(snapshot_msec) / 1000).wrapping_add(2048)) / 2048 };
        if blocks < 0 {
            blocks = 1;
        }
        while blocks > 0 {
            blocks -= 1;
            if self.client_block == self.current_block {
                return Ok(());
            }
            if self.xmit_block == self.current_block {
                if time.wrapping_sub(self.send_time) > 1000 {
                    self.xmit_block = self.client_block;
                } else {
                    return Ok(());
                }
            }
            let index = (self.xmit_block as usize) % 8;
            let size = self.block_sizes[index];
            let buffer = self.blocks[index];
            let _ = writer.write_byte(crate::q3_server_message::SERVER_OPCODE_DOWNLOAD);
            let _ = writer.write_short(self.xmit_block);
            if self.xmit_block == 0 {
                let _ = writer.write_long(self.size);
            }
            let _ = writer.write_short(size);
            if size != 0 {
                let _ = writer.write_data(&buffer[..size as usize]);
            }
            self.xmit_block = self.xmit_block.wrapping_add(1);
            self.send_time = time;
        }
        Ok(())
    }
}

#[cfg(test)]
mod q3_server_tests {
    use super::*;

    struct TestBindings {
        server_id: i32,
        restarted: i32,
        time: i32,
        pure: bool,
        drop_reasons: std::sync::Mutex<Vec<String>>,
    }

    impl Q3ServerBindings for TestBindings {
        fn server_id(&self) -> i32 {
            self.server_id
        }
        fn restarted_server_id(&self) -> i32 {
            self.restarted
        }
        fn checksum_feed(&self) -> i32 {
            0
        }
        fn pure(&self) -> bool {
            self.pure
        }
        fn debug_build(&self) -> bool {
            false
        }
        fn time(&self) -> i32 {
            self.time
        }
        fn client_running(&self) -> bool {
            true
        }
        fn flood_protect(&self) -> bool {
            false
        }
        fn download_name(&self) -> String {
            String::new()
        }
        fn command(&self, _command: &ReliableCommand, _client_ok: bool) -> Result<bool, String> {
            Ok(true)
        }
        fn enter_world(&self, _command: &WireUserCommand) -> Result<(), String> {
            Ok(())
        }
        fn think(&self, _command: &WireUserCommand) -> Result<(), String> {
            Ok(())
        }
        fn resend_gamestate(&self) -> Result<(), String> {
            Ok(())
        }
        fn drop(&self, reason: &str) -> Result<(), String> {
            self.drop_reasons.lock().expect("lock").push(reason.to_string());
            Ok(())
        }
        fn print(&self, _text: &str) {}
    }

    struct DownloadBindings;

    impl Q3ServerDownloadBindings for DownloadBindings {
        fn open(&self, _name: &str) -> Result<Option<DownloadReadFile>, String> {
            Ok(Some(DownloadReadFile::new(vec![1u8; 100])))
        }
        fn enabled(&self) -> bool {
            true
        }
        fn pure(&self) -> bool {
            false
        }
        fn drop(&self, _reason: &str) -> Result<(), String> {
            Ok(())
        }
        fn print(&self, _text: &str) {}
    }

    #[test]
    fn rate_milliseconds_clamps() {
        assert_eq!(q3_rate_milliseconds(100, 1000, 0), 148);
        assert_eq!(q3_rate_milliseconds(6500, 3000, 0), 516);
        assert_eq!(q3_rate_milliseconds(100, 3000, 2000), 74);
    }

    #[test]
    fn header_gate_and_command_sequence() {
        let bindings = TestBindings { server_id: 7, restarted: 5, time: 1000, pure: false, drop_reasons: std::sync::Mutex::new(Vec::new()) };
        let mut connection = Q3ServerConnection::new(10, 8080).expect("connection");
        connection.check_header(&bindings, 7, 3, 0).expect("header");
        assert_eq!(connection.message_acknowledge, 3);
        let command = ReliableCommand { sequence: 1, text: "download baseq3/pak0.pk3".to_string() };
        assert!(connection.accept_command(&bindings, &command).expect("accept"));
        assert_eq!(connection.last_client_command, 1);
        assert!(connection.accept_command(&bindings, &command).expect("duplicate"));
        let sequence = ReliableCommand { sequence: 5, text: "gap".to_string() };
        assert!(!connection.accept_command(&bindings, &sequence).expect("gap"));
        assert_eq!(bindings.drop_reasons.lock().expect("lock").as_slice(), ["Lost reliable commands"]);
    }

    #[test]
    fn user_move_primed_and_active() {
        let bindings = TestBindings { server_id: 7, restarted: 5, time: 2000, pure: false, drop_reasons: std::sync::Mutex::new(Vec::new()) };
        let mut connection = Q3ServerConnection::new(10, 8080).expect("connection");
        connection.phase = Q3Phase::Primed;
        let mut first = WireUserCommand::zero();
        first.server_time = 100;
        let mut second = WireUserCommand::zero();
        second.server_time = 200;
        connection.user_move(&bindings, &[first.clone(), second], 9).expect("move");
        assert_eq!(connection.phase, Q3Phase::Active);
        assert_eq!(connection.delta_message, 9);
        assert_eq!(connection.last_user_command.server_time, 200);
        connection.user_move(&bindings, &[first], 10).expect("stale");
        assert_eq!(connection.last_user_command.server_time, 200);
    }

    #[test]
    fn download_acknowledge_and_window() {
        let bindings = DownloadBindings;
        let mut download = Q3ServerDownload::new();
        download.begin("baseq3/pak0.pk3");
        // Stock packages fail closed with an error block instead of opening.
        let mut writer = MessageWriter::new(8192);
        download.write(&bindings, &mut writer, 0, 25000, 0, 20).expect("write");
        assert!(writer.byte_length() > 0);
        let mut missing = Q3ServerDownload::new();
        missing.begin("baseq3/unlisted.pk3");
        let mut writer2 = MessageWriter::new(8192);
        missing.write(&bindings, &mut writer2, 0, 25000, 0, 20).expect("missing write");
        assert!(writer2.byte_length() > 0);
        assert!(download.acknowledge(&bindings, 99, 0).is_ok());
    }

    #[test]
    fn pure_verify_marks_connection() {
        let bindings = TestBindings { server_id: 7, restarted: 5, time: 3000, pure: true, drop_reasons: std::sync::Mutex::new(Vec::new()) };
        let mut connection = Q3ServerConnection::new(10, 8080).expect("connection");
        let server = Q3PureServer { enabled: false, checksum_feed: 0, checksum_feed_server_id: 0, cgame_checksum: None, ui_checksum: None, loaded_pure_checksums: Vec::new() };
        let argv = vec!["cp".to_string()];
        let result = connection.verify_pure(&bindings, &server, &argv, |_, _| {}).expect("verify");
        assert_eq!(result, Q3PureResult::Ignored("disabled"));
        assert!(!connection.got_pure_command);
    }
}
