// SPDX-License-Identifier: GPL-2.0-or-later
// NEEDS-LIB-REGISTRATION: pub mod q3_client; in crates/quake-network/src/lib.rs
//! Q3 client connection storage.
//! Port of `src/network/q3/client.ts` (`Q3CommandHistory`,
//! `Q3ClientConnection` state), `src/network/q3/game-state.ts`
//! (`ClientGameStateStorage`), `src/network/q3/download.ts`
//! (`Q3ClientDownload`) and the pure-policy half of
//! `src/network/q3/content.ts` (`Q3MountedPak`, `Q3ContentReferences`).
//!
//! The wire decode itself (`ServerMessageCursor`, `SnapshotHistory`,
//! `ClientReliableCommands`) stays in its own modules; this file
//! owns the client-side rings, configstring bytes, download sink
//! blocks and the pak mount policy. Host bindings (print, gamestate
//! publish, snapshot callback, file publishing) stay trait seams.

use std::collections::{HashMap, HashSet};

use crate::q3_message::WireUserCommand;
use crate::q3_pak_references::{reorder_pure_paks, PakCatalogEntry, PakReferences, PureSearchPath};
use crate::q3_pure::{
    check_q3_download_name, q3_archive_checksums, q3_stock_package, ArchiveEntry,
};
use quake_contracts::content::ArchiveMount;

/// `MAX_CONFIGSTRINGS`.
pub const MAX_CONFIGSTRINGS: usize = 1024;
/// `MAX_GAMESTATE_CHARS`.
pub const MAX_GAMESTATE_CHARS: usize = 16000;

/// `ClientGameStateStorage` (`game-state.ts`): the session's sole
/// configstring owner, including source allocation order.
#[derive(Debug)]
pub struct ClientGameStateStorage {
    offsets: [i32; MAX_CONFIGSTRINGS],
    data: [u8; MAX_GAMESTATE_CHARS],
    count: usize,
}

impl Default for ClientGameStateStorage {
    fn default() -> Self {
        Self {
            offsets: [0; MAX_CONFIGSTRINGS],
            data: [0; MAX_GAMESTATE_CHARS],
            count: 0,
        }
    }
}

impl ClientGameStateStorage {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.offsets = [0; MAX_CONFIGSTRINGS];
        self.data = [0; MAX_GAMESTATE_CHARS];
        self.count = 0;
    }

    pub fn begin_entries(&mut self) {
        self.count = 1;
    }

    pub fn get(&self, index: i32) -> Result<Option<String>, String> {
        if !(0..MAX_CONFIGSTRINGS as i32).contains(&index) {
            return Err(format!("Invalid configstring index {index}"));
        }
        let offset = self.offsets[index as usize];
        if offset == 0 {
            return Ok(None);
        }
        let mut value = String::new();
        let mut cursor = offset as usize;
        loop {
            if cursor >= self.data.len() {
                return Err("Unterminated owned configstring".to_string());
            }
            let byte = self.data[cursor];
            if byte == 0 {
                return Ok(Some(value));
            }
            value.push(byte as char);
            cursor += 1;
        }
    }

    pub fn copy_strings(&self) -> Result<Vec<String>, String> {
        let mut out = Vec::with_capacity(MAX_CONFIGSTRINGS);
        for index in 0..MAX_CONFIGSTRINGS as i32 {
            out.push(self.get(index)?.unwrap_or_default());
        }
        Ok(out)
    }

    /// `append`: initial entries append even when the index or
    /// value already occurred.
    pub fn append(&mut self, index: i32, value: &str) -> Result<(), String> {
        self.validate(index, value)?;
        self.append_bytes(index, value)
    }

    /// `modify`: rebuild publishes each nonempty entry before
    /// advancing to the next index. Returns true when the value
    /// changed.
    pub fn modify(&mut self, index: i32, value: &str) -> Result<bool, String> {
        self.validate(index, value)?;
        if self.get(index)?.as_deref() == Some(value) {
            return Ok(false);
        }
        let previous = self.copy_strings()?;
        self.clear();
        self.begin_entries();
        for (slot, old) in previous.iter().enumerate() {
            let text = if slot as i32 == index {
                value
            } else {
                old.as_str()
            };
            if !text.is_empty() {
                self.append_bytes(slot as i32, text)?;
            }
        }
        Ok(true)
    }

    fn validate(&self, index: i32, value: &str) -> Result<(), String> {
        if !(0..MAX_CONFIGSTRINGS as i32).contains(&index) {
            return Err("configstring > MAX_CONFIGSTRINGS".to_string());
        }
        for ch in value.chars() {
            if ch == '\0' || (ch as u32) > 255 {
                return Err("Configstrings require non-NUL byte characters".to_string());
            }
        }
        Ok(())
    }

    fn append_bytes(&mut self, index: i32, value: &str) -> Result<(), String> {
        if value.len() + 1 + self.count > self.data.len() {
            return Err("MAX_GAMESTATE_CHARS exceeded".to_string());
        }
        self.offsets[index as usize] = self.count as i32;
        for (i, &byte) in value.as_bytes().iter().enumerate() {
            self.data[self.count + i] = byte;
        }
        self.data[self.count + value.len()] = 0;
        self.count += value.len() + 1;
        Ok(())
    }
}

/// `Q3CommandHistory`: the 64-slot wire command ring.
#[derive(Clone, Debug)]
pub struct Q3CommandHistory {
    commands: [WireUserCommand; 64],
    number: i32,
}

impl Default for Q3CommandHistory {
    fn default() -> Self {
        Self::new()
    }
}

impl Q3CommandHistory {
    pub fn new() -> Self {
        Self {
            commands: std::array::from_fn(|_| WireUserCommand::zero()),
            number: 0,
        }
    }

    pub fn current_number(&self) -> i32 {
        self.number
    }

    pub fn append(&mut self, command: WireUserCommand) -> i32 {
        self.number = self.number.wrapping_add(1);
        self.commands[(self.number as usize) & 63] = command;
        self.number
    }

    pub fn read(&self, number: i32) -> Result<Option<WireUserCommand>, String> {
        if number > self.number {
            return Err("CL_GetUserCmd: requested future command".to_string());
        }
        if number <= self.number.wrapping_sub(64) {
            return Ok(None);
        }
        Ok(Some(self.commands[(number as usize) & 63].clone()))
    }

    pub fn restart(&mut self) {
        for slot in &mut self.commands {
            *slot = WireUserCommand::zero();
        }
    }

    pub fn clear(&mut self) {
        self.restart();
        self.number = 0;
    }
}

/// `Q3ServerCommandExecutor` big-configstring assembly.
/// `Q3ServerCommandExecutor` records `bcs0` prefixes and `bcs1`/`bcs2`
/// appends under the `BIG_INFO_STRING` bound; execution itself stays
/// host-side.
#[derive(Debug, Default)]
pub struct BigConfigString {
    value: String,
}

impl BigConfigString {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.value.clear();
    }

    /// Feed one server command. `Some(text)` is a completed command
    /// to execute; `None` means more fragments are pending.
    pub fn feed(&mut self, command: &str, argv: &[String]) -> Result<Option<String>, String> {
        let name = argv.first().map(String::as_str).unwrap_or("");
        match name {
            "bcs0" => {
                let value = format!(
                    "cs {} \"{}\"",
                    argv.get(1).map(String::as_str).unwrap_or(""),
                    argv.get(2).map(String::as_str).unwrap_or("")
                );
                self.value = value.chars().take(8191).collect();
                Ok(None)
            }
            "bcs1" | "bcs2" => {
                let suffix = argv.get(2).map(String::as_str).unwrap_or("");
                let last = name == "bcs2";
                if self.value.len() + suffix.len() + if last { 1 } else { 0 } >= 8192 {
                    return Err("bcs exceeded BIG_INFO_STRING".to_string());
                }
                self.value.push_str(suffix);
                if !last {
                    return Ok(None);
                }
                self.value.push('"');
                Ok(Some(std::mem::take(&mut self.value)))
            }
            _ => Ok(Some(command.to_string())),
        }
    }

    pub fn value(&self) -> &str {
        &self.value
    }
}

/// `parseSystemInfoServerId`: `sv_serverid` extraction from `\key\value`.
pub fn parse_system_info_server_id(info: &str) -> i32 {
    let fields: Vec<&str> = info.split('\\').collect();
    let start = if info.starts_with('\\') { 1 } else { 0 };
    let mut index = start;
    while index + 1 < fields.len() {
        if fields[index].to_lowercase() == "sv_serverid" {
            return quake_core::numeric::native_atoi(fields[index + 1]);
        }
        index += 2;
    }
    0
}

/// `Q3ClientConnection` send readiness.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Q3SendReadiness {
    pub real_time: i32,
    pub active: bool,
    pub primed: bool,
    pub cinematic: bool,
    pub downloading: bool,
    pub local: bool,
    pub lan: bool,
    pub maximum_packets: i32,
}

/// `readyToSend` (network leg; demo legs return false at the host).
pub fn ready_to_send(
    readiness: &Q3SendReadiness,
    last_packet_sent: i32,
    previous_packet_real: i32,
) -> bool {
    if readiness.cinematic {
        return false;
    }
    if readiness.downloading && readiness.real_time.wrapping_sub(last_packet_sent) < 50 {
        return false;
    }
    if !readiness.active
        && !readiness.primed
        && !readiness.downloading
        && readiness.real_time.wrapping_sub(last_packet_sent) < 1000
    {
        return false;
    }
    if readiness.local || readiness.lan {
        return true;
    }
    let maximum = readiness.maximum_packets.clamp(15, 125);
    readiness.real_time.wrapping_sub(previous_packet_real) >= 1000 / maximum
}

/// `ping`: matching a snapshot to the sent-packet ring.
pub fn snapshot_ping(
    server_times: &[(i32, i32)],
    outgoing_sequence: i32,
    snapshot_command_time: i32,
    real_time: i32,
) -> i32 {
    for index in 0..32i32 {
        let sequence = outgoing_sequence.wrapping_sub(1).wrapping_sub(index);
        if let Some((server_time, sent_real)) = server_times.iter().find(|(s, _)| *s == sequence) {
            if snapshot_command_time >= *server_time {
                return real_time.wrapping_sub(*sent_real);
            }
        }
    }
    999
}

/// Client download bindings (`Q3DownloadClientBindings`).
pub trait Q3ClientDownloadBindings {
    fn assert_current(&self) -> Result<(), String>;
    fn open_temporary(&self, path: &str) -> Result<Option<Box<dyn FnMut(&[u8]) + Send>>, String>;
    fn publish_temporary(&self, temporary: &str, destination: &str) -> Result<(), String>;
    fn reliable(&self, text: &str);
    fn send_packet(&self);
    fn progress(&self, name: &str, count: i32, size: i32);
}

/// `Q3ClientDownload` (`download.ts` client half).
pub struct Q3ClientDownload {
    file: Option<Box<dyn FnMut(&[u8]) + Send>>,
    name: String,
    temporary: String,
    block: i32,
    count: i32,
    size: i32,
}

impl Default for Q3ClientDownload {
    fn default() -> Self {
        Self::new()
    }
}

impl Q3ClientDownload {
    pub fn new() -> Self {
        Self {
            file: None,
            name: String::new(),
            temporary: String::new(),
            block: 0,
            count: 0,
            size: 0,
        }
    }

    pub fn begin(
        &mut self,
        remote: &str,
        local: &str,
        bindings: &dyn Q3ClientDownloadBindings,
    ) -> Result<(), String> {
        bindings.assert_current()?;
        check_q3_download_name(remote)?;
        check_q3_download_name(local)?;
        self.close();
        self.name = local.to_string();
        self.temporary = format!("{local}.tmp");
        self.block = 0;
        self.count = 0;
        self.size = 0;
        bindings.progress(remote, 0, 0);
        bindings.reliable(&format!("download {remote}"));
        Ok(())
    }

    pub fn publish_size(&mut self, size: i32, bindings: &dyn Q3ClientDownloadBindings) -> i32 {
        self.size = size;
        bindings.progress(&self.name.clone(), self.count, size);
        self.size
    }

    pub fn receive(
        &mut self,
        block: i32,
        data: &[u8],
        is_error: Option<&str>,
        bindings: &dyn Q3ClientDownloadBindings,
    ) -> Result<(), String> {
        bindings.assert_current()?;
        if let Some(message) = is_error {
            return Err(format!("drop: {message}"));
        }
        if block != self.block {
            return Ok(());
        }
        if self.file.is_none() {
            if self.temporary.is_empty() {
                bindings.reliable("stopdl");
                return Ok(());
            }
            match bindings.open_temporary(&self.temporary.clone())? {
                Some(file) => self.file = Some(file),
                None => {
                    bindings.reliable("stopdl");
                    return Ok(());
                }
            }
            bindings.assert_current()?;
        }
        if !data.is_empty() {
            if let Some(file) = self.file.as_mut() {
                file(data);
            }
            bindings.assert_current()?;
        }
        bindings.reliable(&format!("nextdl {}", self.block));
        self.block = self.block.wrapping_add(1);
        self.count = self.count.wrapping_add(data.len() as i32);
        bindings.progress(&self.name.clone(), self.count, self.size);
        if data.is_empty() {
            self.file = None;
            bindings.assert_current()?;
            bindings.publish_temporary(&self.temporary.clone(), &self.name.clone())?;
            bindings.assert_current()?;
            self.name.clear();
            self.temporary.clear();
            bindings.progress("", self.count, self.size);
            bindings.send_packet();
            bindings.send_packet();
        }
        Ok(())
    }

    pub fn close(&mut self) {
        self.file = None;
        self.name.clear();
        self.temporary.clear();
    }

    pub fn block(&self) -> i32 {
        self.block
    }

    pub fn count(&self) -> i32 {
        self.count
    }
}

/// One mounted pak (`Q3MountedPak`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Q3MountedPak {
    pub mount_id: String,
    pub archive_digest: String,
    pub generation: i64,
    pub pack: PakCatalogEntry,
}

/// `registerQ3Pak` (`content.ts`): build the mounted entry from an
/// archive mount and its central-directory entries. Archive
/// ownership stays with the mount; the native CRC checksums are
/// derived from the non-empty central-directory order.
pub fn register_q3_pak(
    mount: &ArchiveMount,
    entries: &[ArchiveEntry],
    game: &str,
    basename: &str,
    checksum_feed: i32,
) -> Result<Q3MountedPak, String> {
    let (checksum, pure_checksum) = q3_archive_checksums(entries, checksum_feed)?;
    Ok(Q3MountedPak {
        mount_id: mount.identity.id.clone(),
        archive_digest: mount.archive_digest.clone(),
        generation: mount.identity.generation,
        pack: PakCatalogEntry {
            game: game.to_string(),
            basename: basename.to_string(),
            archive_path: mount.archive_path.clone(),
            checksum,
            pure_checksum,
        },
    })
}

/// Loose/packed provenance of an opened resource.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ResourceProvenance {
    Loose,
    Packed {
        mount_id: String,
        archive_digest: String,
        generation: i64,
    },
}

/// `Q3ContentReferences`.
pub struct Q3ContentReferences {
    packs: Vec<Q3MountedPak>,
    by_mount: HashMap<String, Q3MountedPak>,
    references: PakReferences<Box<dyn FnMut() -> f64>>,
}

impl Q3ContentReferences {
    pub fn new(packs: Vec<Q3MountedPak>, checksum_feed: i64) -> Result<Self, String> {
        let mut by_mount = HashMap::new();
        for pack in &packs {
            if by_mount.contains_key(&pack.mount_id) {
                return Err("Duplicate Q3 mounted pak identity".to_string());
            }
            by_mount.insert(pack.mount_id.clone(), pack.clone());
        }
        let catalog: Vec<PakCatalogEntry> = packs.iter().map(|pack| pack.pack.clone()).collect();
        let random: Box<dyn FnMut() -> f64> = Box::new(|| 0.5);
        let references = PakReferences::new(catalog, checksum_feed, random)?;
        Ok(Self {
            packs,
            by_mount,
            references,
        })
    }

    pub fn opened(
        &mut self,
        provenance: &ResourceProvenance,
        requested_path: &str,
    ) -> Result<(), String> {
        match provenance {
            ResourceProvenance::Loose => self.references.record_loose_open(requested_path),
            ResourceProvenance::Packed {
                mount_id,
                archive_digest,
                generation,
            } => {
                let pack = self.by_mount.get(mount_id).ok_or_else(|| {
                    "Opened source resource does not belong to this Q3 pak catalog".to_string()
                })?;
                if pack.archive_digest != *archive_digest || pack.generation != *generation {
                    return Err(
                        "Opened source resource does not belong to this Q3 pak catalog".to_string(),
                    );
                }
                let archive_path = pack.pack.archive_path.clone();
                self.references
                    .record_packed_open(&archive_path, requested_path)
            }
        }
    }

    /// `pureMountPolicy`: map server checksums to installed archives.
    pub fn pure_mount_policy(&self, server_checksums: &[i64]) -> Result<Vec<String>, String> {
        if server_checksums.is_empty() {
            return Ok(Vec::new());
        }
        let paths: Vec<PureSearchPath<Q3MountedPak>> = self
            .packs
            .iter()
            .map(|value| PureSearchPath::Pak {
                checksum: value.pack.checksum,
                value: value.clone(),
            })
            .collect();
        let accepted: HashSet<u32> = server_checksums.iter().map(|value| *value as u32).collect();
        let mut archives = Vec::new();
        for path in reorder_pure_paks(&paths, server_checksums)? {
            if let PureSearchPath::Pak { checksum, value } = path {
                if accepted.contains(&checksum) {
                    archives.push(value.archive_digest.clone());
                }
            }
        }
        if archives.is_empty() {
            return Err("No installed Q3 archives match the server pure list".to_string());
        }
        Ok(archives)
    }

    pub fn referenced_pure_command(&self, server_id: i32) -> String {
        format!(
            "cp {server_id} {}",
            self.references.referenced_pak_pure_checksums()
        )
    }

    pub fn stock_package(name: &str) -> Option<&'static str> {
        q3_stock_package(name)
    }
}
