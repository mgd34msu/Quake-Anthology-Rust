// SPDX-License-Identifier: GPL-2.0-or-later
//! win32/win_input.c IN_StartupMIDI, IN_ShutdownMIDI and MidiInfo_f.
//! Linux ALSA raw MIDI supplies the system byte stream in place of WinMM.
//! Port of `src/input/midi.ts` (state machine + handle semantics; the
//! Linux ALSA boundary is a trait so tests can fake devices).

use std::collections::VecDeque;

use crate::cvars::CvarRegistry;
use crate::device_settings::register_midi_settings;
use crate::source_midi::SourceMidiDecoder;

#[path = "midi_goldens.rs"]
mod midi_goldens;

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

/// The initial poll byte is retained until the first read so a device that
/// connects idle still pushes one poll through the decoder.
pub struct RawMidiHandle {
    closed: bool,
    pending: Option<u8>,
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
        let count = match next() {
            Ok(count) => count,
            Err(error) => return Err(error),
        };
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

struct FakeHandle {
    reads: VecDeque<Vec<u8>>,
    closed: bool,
}

impl FakeHandle {
    fn new(reads: Vec<Vec<u8>>) -> Self {
        Self {
            reads: reads.into(),
            closed: false,
        }
    }
}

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

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::common::{CommandContext, CommandDialect, CommandOrigin};
    use quake_contracts::identity::create_identity_owner;

    struct Boundary {
        devices: Vec<MidiDevice>,
        handles: VecDeque<FakeHandle>,
        opened: std::rc::Rc<std::cell::RefCell<Vec<String>>>,
    }

    impl MidiInputBoundary for Boundary {
        fn list(&mut self) -> Result<Vec<MidiDevice>, MidiError> {
            Ok(self.devices.clone())
        }

        fn open(&mut self, device: &MidiDevice) -> Result<Box<dyn MidiInputHandle>, MidiError> {
            self.opened.borrow_mut().push(device.path.clone());
            let handle = self
                .handles
                .pop_front()
                .ok_or_else(|| MidiError::new("no handle"))?;
            Ok(Box::new(handle))
        }
    }

    fn registry() -> CvarRegistry {
        let owner = create_identity_owner("midi-test");
        let ctx = CommandContext {
            session: owner.session().clone(),
            origin: CommandOrigin::LocalConsole,
            producer: None,
        };
        CvarRegistry::new(CommandDialect::Q3, ctx)
    }

    fn devices() -> Vec<MidiDevice> {
        vec![
            MidiDevice {
                name: "ALSA midiC0D1".to_string(),
                path: "/dev/snd/midiC0D1".to_string(),
            },
            MidiDevice {
                name: "ALSA midiC0D2".to_string(),
                path: "/dev/snd/midiC0D2".to_string(),
            },
        ]
    }

    fn run_case(case: &midi_goldens::MidiCase) -> Vec<(String, String)> {
        let mut obs: Vec<(String, String)> = Vec::new();
        match case.name {
            "disabled" => {
                let opened = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
                let boundary = Boundary {
                    devices: devices(),
                    handles: VecDeque::from([FakeHandle::new(vec![vec![0x90, 60, 100]])]),
                    opened: opened.clone(),
                };
                let mut input = SourceMidiInput::new(registry(), Box::new(boundary));
                input.initialize().unwrap();
                let mut events = Vec::new();
                input
                    .frame(5, &mut |key, down, time| events.push((key, down, time)))
                    .unwrap();
                obs.push(("connected".to_string(), input.connected().to_string()));
                obs.push((
                    "events".to_string(),
                    events
                        .iter()
                        .map(|(k, d, t)| format!("{k},{},{t}", if *d { 1 } else { 0 }))
                        .collect::<Vec<_>>()
                        .join(";"),
                ));
                obs.push(("opened".to_string(), opened.borrow().join(",")));
            }
            "enabled" => {
                let mut cvars = registry();
                cvars.register("in_midi", "1", 0);
                let opened = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
                let boundary = Boundary {
                    devices: devices(),
                    handles: VecDeque::from([FakeHandle::new(vec![vec![
                        0x90, 60, 100, 0x80, 60, 0,
                    ]])]),
                    opened: opened.clone(),
                };
                let mut input = SourceMidiInput::new(cvars, Box::new(boundary));
                input.initialize().unwrap();
                let mut events = Vec::new();
                let mut queue = |key: u16, down: bool, time: u32| events.push((key, down, time));
                input.frame(42, &mut queue).unwrap();
                input.frame(43, &mut queue).unwrap();
                obs.push(("connected".to_string(), input.connected().to_string()));
                obs.push((
                    "events".to_string(),
                    events
                        .iter()
                        .map(|(k, d, t)| format!("{k},{},{t}", if *d { 1 } else { 0 }))
                        .collect::<Vec<_>>()
                        .join(";"),
                ));
                obs.push(("opened".to_string(), opened.borrow().join(",")));
            }
            "bad-device" => {
                let mut cvars = registry();
                cvars.register("in_midi", "1", 0);
                cvars.register("in_mididevice", "7", 0);
                let boundary = Boundary {
                    devices: vec![devices()[0].clone()],
                    handles: VecDeque::new(),
                    opened: std::rc::Rc::new(std::cell::RefCell::new(Vec::new())),
                };
                let mut input = SourceMidiInput::new(cvars, Box::new(boundary));
                input.initialize().unwrap();
                obs.push(("connected".to_string(), input.connected().to_string()));
                obs.push((
                    "printed".to_string(),
                    format!(
                        "\"{}\"",
                        input
                            .print_log()
                            .replace('\\', "\\\\")
                            .replace('"', "\\\"")
                            .replace('\n', "\\n")
                    ),
                ));
            }
            "channel-switch" => {
                let mut cvars = registry();
                cvars.register("in_midi", "1", 0);
                let boundary = Boundary {
                    devices: vec![devices()[0].clone()],
                    handles: VecDeque::from([FakeHandle::new(vec![vec![0x90, 60, 100]])]),
                    opened: std::rc::Rc::new(std::cell::RefCell::new(Vec::new())),
                };
                let mut input = SourceMidiInput::new(cvars, Box::new(boundary));
                input.initialize().unwrap();
                let mut events = Vec::new();
                let mut queue = |key: u16, down: bool, time: u32| events.push((key, down, time));
                input.frame(1, &mut queue).unwrap();
                input.cvars.set("in_midichannel", "2");
                input.frame(2, &mut queue).unwrap();
                obs.push((
                    "events".to_string(),
                    events
                        .iter()
                        .map(|(k, d, t)| format!("{k},{},{t}", if *d { 1 } else { 0 }))
                        .collect::<Vec<_>>()
                        .join(";"),
                ));
            }
            "release" => {
                let mut cvars = registry();
                cvars.register("in_midi", "1", 0);
                let boundary = Boundary {
                    devices: vec![devices()[0].clone()],
                    handles: VecDeque::from([FakeHandle::new(vec![vec![
                        0x90, 60, 100, 0x90, 62, 100,
                    ]])]),
                    opened: std::rc::Rc::new(std::cell::RefCell::new(Vec::new())),
                };
                let mut input = SourceMidiInput::new(cvars, Box::new(boundary));
                input.initialize().unwrap();
                let mut events = Vec::new();
                let mut queue = |key: u16, down: bool, time: u32| events.push((key, down, time));
                input.frame(1, &mut queue).unwrap();
                input.release(9, &mut queue);
                obs.push((
                    "events".to_string(),
                    events
                        .iter()
                        .map(|(k, d, t)| format!("{k},{},{t}", if *d { 1 } else { 0 }))
                        .collect::<Vec<_>>()
                        .join(";"),
                ));
            }
            "info" => {
                let mut cvars = registry();
                cvars.register("in_midi", "1", 0);
                cvars.register("in_mididevice", "1", 0);
                let boundary = Boundary {
                    devices: devices(),
                    handles: VecDeque::from([FakeHandle::new(Vec::new())]),
                    opened: std::rc::Rc::new(std::cell::RefCell::new(Vec::new())),
                };
                let mut input = SourceMidiInput::new(cvars, Box::new(boundary));
                input.initialize().unwrap();
                input.info().unwrap();
                obs.push((
                    "printed".to_string(),
                    format!(
                        "\"{}\"",
                        input
                            .print_log()
                            .replace('\\', "\\\\")
                            .replace('"', "\\\"")
                            .replace('\n', "\\n")
                    ),
                ));
            }
            "close" => {
                let boundary = Boundary {
                    devices: Vec::new(),
                    handles: VecDeque::new(),
                    opened: std::rc::Rc::new(std::cell::RefCell::new(Vec::new())),
                };
                let mut input = SourceMidiInput::new(registry(), Box::new(boundary));
                input.initialize().unwrap();
                input.close();
                input.close();
                let errors: [String; 3] = [
                    input
                        .initialize()
                        .map(|_| "ok".to_string())
                        .unwrap_or_else(|e| e.message.clone()),
                    input
                        .frame(0, &mut |_, _, _| {})
                        .map(|_| "ok".to_string())
                        .unwrap_or_else(|e| e.message.clone()),
                    input
                        .info()
                        .map(|_| "ok".to_string())
                        .unwrap_or_else(|e| e.message.clone()),
                ];
                obs.push(("errors".to_string(), errors.join("|")));
            }
            _ => {}
        }
        obs
    }

    #[test]
    fn source_midi_input_goldens() {
        for &case in midi_goldens::MIDI_CASES {
            let expected: Vec<(String, String)> = case
                .obs
                .iter()
                .map(|obs| (obs.key.to_string(), obs.value.to_string()))
                .collect();
            assert_eq!(run_case(case), expected, "midi case {}", case.name);
        }
    }
}
