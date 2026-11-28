// SPDX-License-Identifier: GPL-2.0-or-later
//! win32/win_input.c MidiInProc, MIDI_NoteOn and MIDI_NoteOff: byte framing
//! that replaces WinMM's complete short-message callbacks.
//! Port of `src/input/source-midi.ts`.

use crate::key_codes::KeyCode;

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
