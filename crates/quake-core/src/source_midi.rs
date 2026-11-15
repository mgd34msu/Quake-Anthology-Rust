// SPDX-License-Identifier: GPL-2.0-or-later
//! win32/win_input.c MidiInProc, MIDI_NoteOn and MIDI_NoteOff: byte framing
//! that replaces WinMM's complete short-message callbacks.
//! Port of `src/input/source-midi.ts`.

use crate::key_codes::KeyCode;

#[path = "pitch_goldens.rs"]
mod pitch_goldens;

#[derive(Clone, Copy, Debug, Default)]
pub struct SourceMidiDecoder {
    status: u8,
    first: Option<u8>,
}

impl SourceMidiDecoder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn reset(&mut self) {
        self.status = 0;
        self.first = None;
    }

    /// Time is the host message time, not the MIDI driver's relative
    /// timestamp.
    pub fn feed(
        &mut self,
        bytes: &[u8],
        channel: u8,
        time: u32,
        queue_key: &mut impl FnMut(u16, bool, u32),
    ) {
        for &byte in bytes {
            // System realtime messages can interrupt either a message or
            // running status.
            if byte >= 0xf8 {
                continue;
            }
            if byte >= 0x80 {
                self.status = if byte < 0xf0 { byte } else { 0 };
                self.first = None;
                continue;
            }
            if self.status == 0 {
                continue;
            }
            let command = self.status & 0xf0;
            // Program change and channel pressure each have one data byte.
            if command == 0xc0 || command == 0xd0 {
                continue;
            }
            if self.first.is_none() {
                self.first = Some(byte);
                continue;
            }
            let note = self.first.take().unwrap();
            if (self.status & 0x0f) + 1 != channel {
                continue;
            }
            if command != 0x80 && command != 0x90 {
                continue;
            }
            let key = note as i32 - 60 + KeyCode::Aux1 as i32;
            if key < KeyCode::Aux1 as i32 || key > 255 {
                continue;
            }
            // The source has no return after velocity-zero NoteOff: retain
            // both events.
            if command == 0x80 || byte == 0 {
                queue_key(key as u16, false, time);
            }
            if command == 0x90 {
                queue_key(key as u16, true, time);
            }
        }
    }
}

fn decode(bytes: &[u8], channel: u8) -> Vec<(u16, bool, u32)> {
    let mut decoder = SourceMidiDecoder::new();
    let mut events = Vec::new();
    decoder.feed(bytes, channel, 777, &mut |key, down, time| {
        events.push((key, down, time))
    });
    events
}

fn fmt_events(events: &[(u16, bool, u32)]) -> String {
    events
        .iter()
        .map(|(key, down, time)| format!("{key},{},{time}", if *down { 1 } else { 0 }))
        .collect::<Vec<_>>()
        .join(";")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run_case(case: &pitch_goldens::PitchCase) -> Vec<(String, String)> {
        let mut obs: Vec<(String, String)> = Vec::new();
        match case.name {
            "midi-notes" => {
                let inputs: &[(&str, &[u8], u8)] = &[
                    ("note-on", &[0x90, 60, 100], 1),
                    ("note-off", &[0x80, 64, 0], 1),
                    ("vel-zero", &[0x90, 65, 0], 1),
                    ("wrong-channel", &[0x90, 60, 100], 2),
                    ("running-status", &[0x90, 60, 100, 62, 100], 1),
                    ("realtime", &[0x90, 0xf8, 60, 100], 1),
                    ("program-change", &[0xc0, 5, 0x90, 60, 100], 1),
                    ("pressure", &[0xd0, 5, 0x90, 60, 100], 1),
                    ("low-note", &[0x90, 0, 100], 1),
                    ("high-note", &[0x90, 127, 100], 1),
                    ("edge-99", &[0x90, 99, 100], 1),
                    ("edge-100", &[0x90, 100, 100], 1),
                    ("status-96-chan", &[0x96, 60, 100], 7),
                    ("lone-data", &[60, 100], 1),
                    ("incomplete", &[0x90, 60], 1),
                    ("sys-ex-start", &[0xf0, 0x90, 60, 100], 1),
                ];
                for (key, bytes, channel) in inputs {
                    obs.push((key.to_string(), fmt_events(&decode(bytes, *channel))));
                }
            }
            "midi-split-feed" => {
                let mut decoder = SourceMidiDecoder::new();
                let mut events = Vec::new();
                decoder.feed(&[0x90], 1, 1, &mut |key, down, time| {
                    events.push((key, down, time))
                });
                decoder.feed(&[64, 100], 1, 2, &mut |key, down, time| {
                    events.push((key, down, time))
                });
                obs.push(("split".to_string(), fmt_events(&events)));
            }
            "midi-reset" => {
                let mut decoder = SourceMidiDecoder::new();
                let mut events = Vec::new();
                decoder.feed(&[0x90, 60, 100], 1, 1, &mut |key, down, time| {
                    events.push((key, down, time))
                });
                decoder.reset();
                decoder.feed(&[62, 100], 1, 2, &mut |key, down, time| {
                    events.push((key, down, time))
                });
                decoder.feed(&[0x90, 63, 100], 1, 3, &mut |key, down, time| {
                    events.push((key, down, time))
                });
                obs.push(("after-reset".to_string(), fmt_events(&events)));
            }
            _ => {}
        }
        obs
    }

    #[test]
    fn source_midi_goldens() {
        for &case in pitch_goldens::PITCH_CASES {
            if !case.name.starts_with("midi-") {
                continue;
            }
            let expected: Vec<(String, String)> = case
                .obs
                .iter()
                .map(|obs| (obs.key.to_string(), obs.value.to_string()))
                .collect();
            assert_eq!(run_case(case), expected, "midi case {}", case.name);
        }
    }
}
