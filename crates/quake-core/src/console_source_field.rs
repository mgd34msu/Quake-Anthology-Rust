// SPDX-License-Identifier: GPL-2.0-or-later
//! Native byte edit field.
//! Pure core of `src/console/source-field.ts`: Quake III cl_keys.c fields.

use crate::command_text::source_command_text;

/// Field clipboard/read controls for the host.
pub struct FieldControls<'a> {
    /// Reports whether a key is down.
    pub is_down: &'a dyn Fn(i32) -> bool,
    /// Reads the overstrike flag.
    pub get_overstrike: &'a dyn Fn() -> bool,
    /// Sets the overstrike flag.
    pub set_overstrike: &'a dyn Fn(bool),
    /// Clipboard bytes, or None when unavailable.
    pub clipboard: Option<&'a mut dyn FnMut() -> Option<Vec<u8>>>,
}

/// Native 256-byte edit field.
pub struct EditField {
    pub cursor: usize,
    pub scroll: usize,
    pub width_in_chars: usize,
    buffer: [u8; 256],
    paste_depth: usize,
    paste_work: usize,
}

fn index(value: usize) -> Result<(), String> {
    if value >= 256 {
        return Err("Undefined native field buffer index".to_string());
    }
    Ok(())
}

fn integer(value: i64) -> Result<(), String> {
    if !(i32::MIN as i64..=i32::MAX as i64).contains(&value) {
        return Err("Field input requires int32".to_string());
    }
    Ok(())
}

impl EditField {
    /// New empty field.
    pub fn new() -> Self {
        EditField { cursor: 0, scroll: 0, width_in_chars: 0, buffer: [0; 256], paste_depth: 0, paste_work: 0 }
    }

    /// Field text up to the NUL terminator.
    pub fn text(&self) -> Result<String, String> {
        for byte in self.buffer {
            if byte == 0 {
                let mut text = String::new();
                let mut index = 0;
                while self.buffer[index] != 0 {
                    text.push(char::from(self.buffer[index]));
                    index += 1;
                }
                return Ok(text);
            }
        }
        Err("Undefined native unterminated field buffer".to_string())
    }

    /// Reads a buffer byte.
    pub fn read_byte(&self, offset: usize) -> Result<u8, String> {
        index(offset)?;
        Ok(self.buffer[offset])
    }

    /// Writes a buffer byte.
    pub fn write_byte(&mut self, offset: usize, byte: i64) -> Result<(), String> {
        index(offset)?;
        if !(0..=255).contains(&byte) {
            return Err("Field characters require source bytes".to_string());
        }
        self.buffer[offset] = byte as u8;
        Ok(())
    }

    /// Clears the field.
    pub fn clear(&mut self) {
        self.buffer = [0; 256];
        self.cursor = 0;
        self.scroll = 0;
    }

    /// Sets field text through source command filtering.
    pub fn set_text(&mut self, value: &str) -> Result<(), String> {
        let text = source_command_text(value);
        if text.encode_utf16().count() >= 256 {
            return Err("Field text exceeds 255 bytes".to_string());
        }
        for (index, unit) in text.encode_utf16().enumerate() {
            self.buffer[index] = (unit & 0xff) as u8;
        }
        self.buffer[text.encode_utf16().count()] = 0;
        Ok(())
    }

    /// Copies buffer and cursor from another field.
    pub fn copy_from(&mut self, source: &EditField) {
        self.buffer = source.buffer;
        self.cursor = source.cursor;
        self.scroll = source.scroll;
        self.width_in_chars = source.width_in_chars;
    }

    /// Handles a key press.
    pub fn key_down(&mut self, key: i64, controls: &mut FieldControls) {
        debug_assert!(integer(key).is_ok());
        if (key == 139 || key == 170) && (controls.is_down)(138) {
            self.paste(controls);
            return;
        }
        let length = self.text().map(|text| text.len()).unwrap_or(0);
        if key == 140 {
            if self.cursor < length {
                self.move_bytes(self.cursor, self.cursor + 1, length + 1);
            }
            return;
        }
        if key == 135 {
            if self.cursor < length {
                self.cursor += 1;
            }
            if self.cursor >= self.scroll + self.width_in_chars && self.cursor <= length {
                self.scroll += 1;
            }
            return;
        }
        if key == 134 {
            if self.cursor > 0 {
                self.cursor -= 1;
            }
            if self.cursor < self.scroll {
                self.scroll -= 1;
            }
            return;
        }
        if key == 143 || ((key == 65 || key == 97) && (controls.is_down)(137)) {
            self.cursor = 0;
            return;
        }
        if key == 144 || ((key == 69 || key == 101) && (controls.is_down)(137)) {
            self.cursor = length;
            return;
        }
        if key == 139 {
            (controls.set_overstrike)(!(controls.get_overstrike)());
        }
    }

    /// Handles a character event.
    pub fn char_event(&mut self, character: i64, controls: &mut FieldControls) {
        debug_assert!(integer(character).is_ok());
        if character == 22 {
            self.paste(controls);
            return;
        }
        if character == 3 {
            self.clear();
            return;
        }
        let length = self.text().map(|text| text.len()).unwrap_or(0);
        if character == 8 {
            if self.cursor > 0 {
                self.move_bytes(self.cursor - 1, self.cursor, length + 1);
                self.cursor -= 1;
                if self.cursor < self.scroll {
                    self.scroll -= 1;
                }
            }
            return;
        }
        if character == 1 {
            self.cursor = 0;
            self.scroll = 0;
            return;
        }
        if character == 5 {
            self.cursor = length;
            self.scroll = self.cursor.saturating_sub(self.width_in_chars);
            return;
        }
        if character < 32 {
            return;
        }
        let character = character as u8;
        if (controls.get_overstrike)() {
            if self.cursor == 255 {
                return;
            }
            let _ = index(self.cursor);
            self.buffer[self.cursor] = character;
            self.cursor += 1;
        } else {
            if length == 255 {
                return;
            }
            self.move_bytes(self.cursor + 1, self.cursor, length + 1);
            self.buffer[self.cursor] = character;
            self.cursor += 1;
        }
        if self.cursor >= self.width_in_chars {
            self.scroll += 1;
        }
        if self.cursor == length + 1 {
            let _ = index(self.cursor);
            self.buffer[self.cursor] = 0;
        }
    }

    fn move_bytes(&mut self, destination: usize, start: usize, end: usize) {
        debug_assert!(index(destination).is_ok() && index(start).is_ok());
        debug_assert!(end >= start && end <= 256 && destination + end - start <= 256);
        if destination < start {
            for offset in 0..(end - start) {
                self.buffer[destination + offset] = self.buffer[start + offset];
            }
        } else {
            let mut offset = end - start;
            while offset > 0 {
                offset -= 1;
                self.buffer[destination + offset] = self.buffer[start + offset];
            }
        }
    }

    fn paste(&mut self, controls: &mut FieldControls) {
        let Some(ref mut read) = controls.clipboard else { return };
        if self.paste_depth >= 32 {
            return;
        }
        let Some(bytes) = read() else { return };
        if self.paste_depth == 0 {
            self.paste_work = 0;
        }
        self.paste_depth += 1;
        for byte in bytes {
            if byte == 0 {
                break;
            }
            self.paste_work += 1;
            if self.paste_work > 65536 {
                self.paste_depth -= 1;
                return;
            }
            let character = if byte < 128 { byte as i64 } else { (byte as i64) - 256 };
            self.char_event(character, controls);
        }
        self.paste_depth -= 1;
    }
}

impl Default for EditField {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn controls<'a>() -> FieldControls<'a> {
        FieldControls {
            is_down: &|_| false,
            get_overstrike: &|| false,
            set_overstrike: &|_| {},
            clipboard: None,
        }
    }

    #[test]
    fn types_and_deletes() {
        let mut field = EditField::new();
        field.width_in_chars = 78;
        let mut keys = controls();
        field.char_event(104, &mut keys);
        field.char_event(105, &mut keys);
        assert_eq!(field.text().unwrap(), "hi");
        assert_eq!(field.cursor, 2);
        field.key_down(140, &mut keys);
        assert_eq!(field.text().unwrap(), "hi");
        field.key_down(134, &mut keys);
        field.key_down(140, &mut keys);
        assert_eq!(field.text().unwrap(), "h");
    }

    #[test]
    fn set_text_roundtrip() {
        let mut field = EditField::new();
        field.set_text("hello").unwrap();
        assert_eq!(field.text().unwrap(), "hello");
        field.clear();
        assert_eq!(field.text().unwrap(), "");
        assert_eq!(field.cursor, 0);
    }

    #[test]
    fn control_home_end() {
        let mut field = EditField::new();
        field.set_text("abc").unwrap();
        field.cursor = 3;
        let mut keys = controls();
        field.char_event(1, &mut keys);
        assert_eq!(field.cursor, 0);
        field.char_event(5, &mut keys);
        assert_eq!(field.cursor, 3);
    }
}
