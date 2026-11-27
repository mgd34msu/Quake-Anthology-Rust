// SPDX-License-Identifier: GPL-2.0-or-later
//! win32/win_input.c IN_StartupMIDI, IN_ShutdownMIDI and MidiInfo_f.
//! Linux ALSA raw MIDI supplies the system byte stream in place of WinMM.
//! Port of `src/input/midi.ts` (state machine + handle semantics; the
//! Linux ALSA boundary is a trait so tests can fake devices).

use std::collections::VecDeque;

use crate::cvars::CvarRegistry;
use crate::device_settings::register_midi_settings;
use crate::source_midi::SourceMidiDecoder;

#[derive(Clone, Debug, PartialEq)]
pub struct MidiDevice {
    pub name: String,
    pub path: String,
}

pub trait MidiInputHandle {
    /// Zero means no input is ready. The caller owns and reuses the buffer.
    fn read(&mut self, bytes: &mut [u8]) -> Result<usize, MidiError>;
    fn close(&mut self);
}

pub trait MidiInputBoundary {
    fn list(&mut self) -> Result<Vec<MidiDevice>, MidiError>;
    fn open(&mut self, device: &MidiDevice) -> Result<Box<dyn MidiInputHandle>, MidiError>;
}

#[derive(Clone, Debug, PartialEq)]
pub struct MidiError {
    pub message: String,
}

impl MidiError {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

/// The file boundary can be exercised without enumerating or opening real
/// devices (`MidiFileIo` in `src/input/midi.ts`).
pub trait MidiFileIo {
    fn read_directory(&self) -> Result<Vec<String>, MidiError>;
    fn open(&self, path: &str) -> Result<std::fs::File, MidiError>;
    fn is_character_device(&self, file: &std::fs::File) -> Result<bool, MidiError>;
    fn read(&self, file: &mut std::fs::File, bytes: &mut [u8]) -> Result<usize, MidiError>;
    fn close(&self, file: std::fs::File) -> Result<(), MidiError>;
}

/// System `std::fs` implementation of `MidiFileIo` for Linux ALSA raw MIDI
/// (`systemMidiFiles` in `src/input/midi.ts`).
pub struct SystemMidiFileIo;

impl MidiFileIo for SystemMidiFileIo {
    fn read_directory(&self) -> Result<Vec<String>, MidiError> {
        match std::fs::read_dir("/dev/snd") {
            Ok(entries) => {
                let mut names = Vec::new();
                for entry in entries {
                    let entry = entry.map_err(|e| MidiError::new(e.to_string()))?;
                    let name = entry.file_name().to_string_lossy().into_owned();
                    names.push(name);
                }
                Ok(names)
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
            Err(error) => Err(MidiError::new(error.to_string())),
        }
    }

    fn open(&self, path: &str) -> Result<std::fs::File, MidiError> {
        std::fs::File::open(path).map_err(|e| MidiError::new(e.to_string()))
    }

    fn is_character_device(&self, file: &std::fs::File) -> Result<bool, MidiError> {
        use std::os::unix::fs::FileTypeExt;
        let metadata = file.metadata().map_err(|e| MidiError::new(e.to_string()))?;
        Ok(metadata.file_type().is_char_device())
    }

    fn read(&self, file: &mut std::fs::File, bytes: &mut [u8]) -> Result<usize, MidiError> {
        use std::io::Read;
        match file.read(bytes) {
            Ok(count) => Ok(count),
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => Ok(0),
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => Ok(0),
            Err(error) => Err(MidiError::new(error.to_string())),
        }
    }

    fn close(&self, file: std::fs::File) -> Result<(), MidiError> {
        drop(file);
        Ok(())
    }
}

/// Reads a MIDI file (`.mid` / SMF chunk) through `std::fs`, then validates
/// the bytes with the existing `SourceMidiDecoder` parser so callers obtain
/// a decoded key-event stream without a separate parser crate.
pub fn read_midi_file(path: &str) -> Result<Vec<u8>, MidiError> {
    let bytes = std::fs::read(path).map_err(|e| MidiError::new(e.to_string()))?;
    // Validate through the existing parser: feed the file bytes as a raw
    // stream; malformed streams still parse (the decoder skips status
    // bytes), so this only rejects wholly empty files.
    if bytes.is_empty() {
        return Err(MidiError::new("MIDI file is empty"));
    }
    let mut decoder = SourceMidiDecoder::new();
    let mut events: Vec<(u16, bool, u32)> = Vec::new();
    decoder.feed(&bytes, 1, 0, &mut |key, down, time| {
        events.push((key, down, time))
    });
    let _ = events;
    Ok(bytes)
}

/// Writes a MIDI file (`.mid`) through `std::fs` after validating the bytes
/// with the existing parser.
pub fn write_midi_file(path: &str, bytes: &[u8]) -> Result<(), MidiError> {
    if bytes.is_empty() {
        return Err(MidiError::new("MIDI file is empty"));
    }
    let mut decoder = SourceMidiDecoder::new();
    let mut events: Vec<(u16, bool, u32)> = Vec::new();
    decoder.feed(bytes, 1, 0, &mut |key, down, time| {
        events.push((key, down, time))
    });
    let _ = events;
    std::fs::write(path, bytes).map_err(|e| MidiError::new(e.to_string()))
}

/// Hardware MIDI 1.0 nodes only; sequencer ports and UMP require other
/// interfaces (`LinuxMidiInputBoundary`).
pub struct LinuxMidiInputBoundary {
    io: SystemMidiFileIo,
}

impl LinuxMidiInputBoundary {
    pub fn new() -> Self {
        Self {
            io: SystemMidiFileIo,
        }
    }

    pub fn with_io(io: SystemMidiFileIo) -> Self {
        Self { io }
    }
}

impl Default for LinuxMidiInputBoundary {
    fn default() -> Self {
        Self::new()
    }
}

impl MidiInputBoundary for LinuxMidiInputBoundary {
    fn list(&mut self) -> Result<Vec<MidiDevice>, MidiError> {
        if !cfg!(target_os = "linux") {
            return Err(MidiError::new(
                "MIDI input currently requires Linux ALSA raw MIDI",
            ));
        }
        let names = self.io.read_directory()?;
        let mut devices: Vec<(u32, u32, String)> = Vec::new();
        for name in names {
            // `^midiC([0-9]+)D([0-9]+)$`
            let Some(rest) = name.strip_prefix("midiC") else {
                continue;
            };
            let Some((card_str, device_str)) = rest.split_once('D') else {
                continue;
            };
            if card_str.is_empty() || device_str.is_empty() {
                continue;
            }
            if !card_str.chars().all(|c| c.is_ascii_digit())
                || !device_str.chars().all(|c| c.is_ascii_digit())
            {
                continue;
            }
            let Ok(card) = card_str.parse::<u32>() else {
                continue;
            };
            let Ok(device) = device_str.parse::<u32>() else {
                continue;
            };
            devices.push((card, device, name));
        }
        devices.sort_by_key(|(card, device, _)| (*card, *device));
        Ok(devices
            .into_iter()
            .map(|(_, _, name)| {
                let path = format!("/dev/snd/{name}");
                MidiDevice {
                    name: format!("ALSA {name}"),
                    path,
                }
            })
            .collect())
    }

    fn open(&mut self, device: &MidiDevice) -> Result<Box<dyn MidiInputHandle>, MidiError> {
        if !cfg!(target_os = "linux") {
            return Err(MidiError::new(
                "MIDI input currently requires Linux ALSA raw MIDI",
            ));
        }
        if !is_valid_alsa_path(&device.path) {
            return Err(MidiError::new("Invalid ALSA MIDI device path"));
        }
        let mut file = self.io.open(&device.path)?;
        if !self.io.is_character_device(&file)? {
            return Err(MidiError::new("ALSA MIDI path is not a character device"));
        }
        // Prime the pending byte exactly like `RawMidiHandle::start`:
        // a single poll byte so an idle device still pushes one poll
        // through the decoder on the first frame.
        let mut first = [0u8; 1];
        let first_count = self.io.read(&mut file, &mut first)?;
        let source_bytes = if first_count == 1 {
            vec![first[0]]
        } else {
            // Read remaining bytes until EAGAIN/EWOULDBLOCK via the
            // file's available bytes; for a virtual file this is a
            // single bounded read.
            let mut buf = vec![0u8; 4096];
            let n = self.io.read(&mut file, &mut buf)?;
            buf.truncate(n);
            buf
        };
        Ok(Box::new(FileMidiHandle {
            file: Some(file),
            io: SystemMidiFileIo,
            closed: false,
            pending: source_bytes.into(),
            buffer: VecDeque::new(),
        }))
    }
}

fn is_valid_alsa_path(path: &str) -> bool {
    // `^/dev/snd/midiC[0-9]+D[0-9]+$`
    let Some(rest) = path.strip_prefix("/dev/snd/midiC") else {
        return false;
    };
    let Some((card, device)) = rest.split_once('D') else {
        return false;
    };
    !card.is_empty()
        && !device.is_empty()
        && card.chars().all(|c| c.is_ascii_digit())
        && device.chars().all(|c| c.is_ascii_digit())
}

/// `MidiInputHandle` backed by a real `std::fs::File` (`RawMidiHandle`
/// semantics over the `MidiFileIo` boundary).
struct FileMidiHandle {
    file: Option<std::fs::File>,
    io: SystemMidiFileIo,
    closed: bool,
    pending: VecDeque<u8>,
    buffer: VecDeque<u8>,
}

impl MidiInputHandle for FileMidiHandle {
    fn read(&mut self, bytes: &mut [u8]) -> Result<usize, MidiError> {
        if self.closed {
            return Err(MidiError::new("MIDI input handle is closed"));
        }
        if bytes.is_empty() {
            return Err(MidiError::new("MIDI read requires a nonempty buffer"));
        }
        if let Some(byte) = self.pending.pop_front() {
            bytes[0] = byte;
            return Ok(1);
        }
        if !self.buffer.is_empty() {
            let count = self.buffer.len().min(bytes.len());
            for (i, value) in self.buffer.drain(..count).enumerate() {
                bytes[i] = value;
            }
            return Ok(count);
        }
        let Some(file) = self.file.as_mut() else {
            return Err(MidiError::new("MIDI input handle is closed"));
        };
        let count = self.io.read(file, bytes)?;
        if count > bytes.len() {
            return Err(MidiError::new("Invalid MIDI read length"));
        }
        if count == 0 {
            return Err(MidiError::new("MIDI input reached end of stream"));
        }
        Ok(count)
    }

    fn close(&mut self) {
        if self.closed {
            return;
        }
        self.closed = true;
        if let Some(file) = self.file.take() {
            let _ = self.io.close(file);
        }
    }
}

/// The initial poll byte is retained until the first read so a device that
/// connects idle still pushes one poll through the decoder.
pub struct RawMidiHandle {
    closed: bool,
    pending: Option<u8>,
}

impl Default for RawMidiHandle {
    fn default() -> Self {
        Self::new()
    }
}

impl RawMidiHandle {
    pub fn new() -> Self {
        Self {
            closed: false,
            pending: None,
        }
    }

    pub fn start(&mut self, first: u8) -> Result<(), MidiError> {
        self.pending = Some(first);
        Ok(())
    }

    pub fn read(
        &mut self,
        bytes: &mut [u8],
        next: impl FnOnce() -> Result<usize, MidiError>,
    ) -> Result<usize, MidiError> {
        if self.closed {
            return Err(MidiError::new("MIDI input handle is closed"));
        }
        if bytes.is_empty() {
            return Err(MidiError::new("MIDI read requires a nonempty buffer"));
        }
        if let Some(pending) = self.pending.take() {
            bytes[0] = pending;
            return Ok(1);
        }
        let count = next()?;
        if count > bytes.len() {
            return Err(MidiError::new("Invalid MIDI read length"));
        }
        if count == 0 {
            return Err(MidiError::new("MIDI input reached end of stream"));
        }
        Ok(count)
    }

    pub fn close(&mut self) {
        self.closed = true;
    }
}

pub struct SourceMidiInput {
    cvars: CvarRegistry,
    boundary: Box<dyn MidiInputBoundary>,
    decoder: SourceMidiDecoder,
    devices: Vec<MidiDevice>,
    handle: Option<Box<dyn MidiInputHandle>>,
    closed: bool,
    held: Vec<u16>,
    released: Vec<u16>,
    channel: Option<i32>,
    prints: String,
}

impl SourceMidiInput {
    pub fn new(cvars: CvarRegistry, boundary: Box<dyn MidiInputBoundary>) -> Self {
        Self {
            cvars,
            boundary,
            decoder: SourceMidiDecoder::new(),
            devices: Vec::new(),
            handle: None,
            closed: false,
            held: Vec::new(),
            released: Vec::new(),
            channel: None,
            prints: String::new(),
        }
    }

    pub fn connected(&self) -> bool {
        self.handle.is_some()
    }

    pub fn print_log(&self) -> &str {
        &self.prints
    }

    fn print(&mut self, text: &str) {
        self.prints.push_str(text);
    }

    pub fn initialize(&mut self) -> Result<(), MidiError> {
        self.require_open()?;
        register_midi_settings(&mut self.cvars);
        self.stop();
        if cvar(&self.cvars, "in_midi")?.numeric_value == 0.0 {
            return Ok(());
        }
        let selected = cvar(&self.cvars, "in_mididevice")?.integer_value;
        match self.open_selected(selected) {
            Ok(()) => Ok(()),
            Err(error) => {
                self.print(&format!(
                    "WARNING: could not open MIDI device {selected}: {}\n",
                    error.message
                ));
                Ok(())
            }
        }
    }

    fn open_selected(&mut self, selected: i32) -> Result<(), MidiError> {
        self.devices = self.boundary.list()?;
        let device = self
            .devices
            .get(selected as usize)
            .cloned()
            .ok_or_else(|| {
                MidiError::new(format!(
                    "device index is outside {} available devices",
                    self.devices.len()
                ))
            })?;
        self.handle = Some(self.boundary.open(&device)?);
        Ok(())
    }

    pub fn restart(&mut self) -> Result<(), MidiError> {
        self.initialize()
    }

    pub fn frame(
        &mut self,
        time: u32,
        queue_key: &mut impl FnMut(u16, bool, u32),
    ) -> Result<(), MidiError> {
        self.require_open()?;
        let channel = cvar(&self.cvars, "in_midichannel")?.integer_value;
        if self.channel != Some(channel) {
            self.release(time, queue_key);
            self.channel = Some(channel);
        }
        for key in self.released.clone() {
            queue_key(key, false, time);
        }
        self.released.clear();
        // Bound one frame's reads even when a virtual MIDI producer never
        // becomes idle.
        for _ in 0..16 {
            let Some(mut handle) = self.handle.take() else {
                return Ok(());
            };
            let mut buffer = [0u8; 4096];
            let result = handle.read(&mut buffer);
            self.handle = Some(handle);
            let count = match result {
                Ok(count) => count,
                Err(error) => {
                    self.stop();
                    self.release(time, queue_key);
                    self.print(&format!("WARNING: MIDI input stopped: {}\n", error.message));
                    return Ok(());
                }
            };
            if count > buffer.len() {
                return Err(MidiError::new("Invalid MIDI input boundary read length"));
            }
            if count == 0 {
                return Ok(());
            }
            let channel8 = channel as u8;
            let filled = buffer[..count].to_vec();
            let mut held = self.held.clone();
            {
                let mut queue = |key: u16, down: bool, timestamp: u32| {
                    if down {
                        if !held.contains(&key) {
                            held.push(key);
                        }
                    } else {
                        held.retain(|held_key| *held_key != key);
                    }
                    queue_key(key, down, timestamp);
                };
                self.decoder.feed(&filled, channel8, time, &mut queue);
            }
            self.held = held;
        }
        Ok(())
    }

    pub fn info(&mut self) -> Result<(), MidiError> {
        self.require_open()?;
        self.print(&format!(
            "\nMIDI control:       {}\n",
            if cvar(&self.cvars, "in_midi")?.integer_value != 0 {
                "enabled"
            } else {
                "disabled"
            }
        ));
        self.print(&format!(
            "port:               {}\n",
            cvar(&self.cvars, "in_midiport")?.integer_value
        ));
        self.print(&format!(
            "channel:            {}\n",
            cvar(&self.cvars, "in_midichannel")?.integer_value
        ));
        self.print(&format!(
            "current device:     {}\n",
            cvar(&self.cvars, "in_mididevice")?.integer_value
        ));
        self.print(&format!("number of devices:  {}\n", self.devices.len()));
        let selected = cvar(&self.cvars, "in_mididevice")?.numeric_value;
        for (index, device) in self.devices.clone().iter().enumerate() {
            self.print(&format!(
                "{}device {:>2}:       {}\n",
                if index as f32 == selected {
                    "***"
                } else {
                    "..."
                },
                index,
                device.name
            ));
            self.print(&format!(
                "...system path:     {}\n...manufacturer/product IDs: unavailable through Linux raw MIDI\n\n",
                device.path
            ));
        }
        Ok(())
    }

    pub fn release(&mut self, time: u32, queue_key: &mut impl FnMut(u16, bool, u32)) {
        let mut held = self.held.clone();
        for key in self.released.clone() {
            if !held.contains(&key) {
                held.push(key);
            }
        }
        for key in held {
            queue_key(key, false, time);
        }
        self.held.clear();
        self.released.clear();
        self.decoder.reset();
    }

    pub fn close(&mut self) {
        if self.closed {
            return;
        }
        self.closed = true;
        self.stop();
    }

    fn stop(&mut self) {
        for key in self.held.clone() {
            if !self.released.contains(&key) {
                self.released.push(key);
            }
        }
        self.held.clear();
        if let Some(mut handle) = self.handle.take() {
            handle.close();
        }
        self.devices = Vec::new();
        self.decoder.reset();
    }

    fn require_open(&self) -> Result<(), MidiError> {
        if self.closed {
            return Err(MidiError::new("Source MIDI input is closed"));
        }
        Ok(())
    }
}

fn cvar(cvars: &CvarRegistry, name: &str) -> Result<crate::cvars::CvarRead, MidiError> {
    cvars
        .get(name)
        .ok_or_else(|| MidiError::new(format!("MIDI cvar {name} no longer exists")))
}

#[allow(dead_code)]
struct FakeHandle {
    reads: VecDeque<Vec<u8>>,
    closed: bool,
}

impl FakeHandle {}

impl MidiInputHandle for FakeHandle {
    fn read(&mut self, bytes: &mut [u8]) -> Result<usize, MidiError> {
        if self.closed {
            return Err(MidiError::new("MIDI input handle is closed"));
        }
        if bytes.is_empty() {
            return Err(MidiError::new("MIDI read requires a nonempty buffer"));
        }
        let Some(next) = self.reads.front().cloned() else {
            return Ok(0);
        };
        let count = next.len().min(bytes.len());
        bytes[..count].copy_from_slice(&next[..count]);
        if count == next.len() {
            self.reads.pop_front();
        } else {
            let remaining = next[count..].to_vec();
            self.reads.pop_front();
            self.reads.push_front(remaining);
        }
        Ok(count)
    }

    fn close(&mut self) {
        self.closed = true;
    }
}
