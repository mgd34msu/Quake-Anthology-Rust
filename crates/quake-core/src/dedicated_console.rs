// SPDX-License-Identifier: GPL-2.0-or-later
//! Dedicated stdin console.
//! Pure core of `src/console/dedicated.ts`: UTF-8 line splitting with
//! partial lines and drop counting. Stream plumbing stays with the host.

use quake_foundation::EventRing;

/// Unterminated-line ceiling.
pub const MAXIMUM_PENDING: usize = 65536;
/// Line ring capacity.
pub const LINE_RING_CAPACITY: usize = 16384;

/// Dedicated console line queue.
pub struct DedicatedConsole {
    undecided: Vec<u8>,
    pending: String,
    dropped: u64,
    lines: EventRing<String>,
    ended: bool,
    closed: bool,
    error: Option<String>,
}

impl DedicatedConsole {
    /// New console with empty line ring.
    pub fn new() -> Self {
        DedicatedConsole {
            undecided: Vec::new(),
            pending: String::new(),
            dropped: 0,
            lines: EventRing::new(LINE_RING_CAPACITY),
            ended: false,
            closed: false,
            error: None,
        }
    }

    /// Records a stream error.
    pub fn set_error(&mut self, error: String) {
        self.error = Some(error);
    }

    /// Feeds bytes; incomplete UTF-8 trails wait for the next chunk.
    pub fn on_data(&mut self, data: &[u8]) {
        self.undecided.extend_from_slice(data);
        self.decode(false);
        self.split();
    }

    /// Feeds a text line already decoded.
    pub fn on_text(&mut self, text: &str) {
        self.pending.push_str(text);
        self.split();
    }

    /// Ends input, flushing a trailing partial line.
    pub fn on_end(&mut self) {
        self.decode(true);
        self.split();
        if !self.pending.is_empty() {
            let line = std::mem::take(&mut self.pending);
            self.enqueue(line);
        }
        self.ended = true;
    }

    /// True when input ended with no live lines.
    pub fn eof(&self) -> bool {
        self.ended && self.lines.live() == 0
    }

    /// Drains queued lines, reporting any drops first.
    pub fn drain(&mut self) -> Result<Vec<String>, String> {
        if self.closed {
            return Err("Dedicated console is closed".to_string());
        }
        if let Some(error) = self.error.take() {
            return Err(error);
        }
        let mut lines = Vec::new();
        if self.dropped != 0 {
            lines.push(format!("echo \"Dedicated console dropped {} input line(s)\"\n", self.dropped));
            self.dropped = 0;
        }
        lines.extend(self.lines.drain_all());
        Ok(lines)
    }

    /// Closes input listeners.
    pub fn close(&mut self) {
        self.closed = true;
    }

    fn decode(&mut self, flush: bool) {
        let buffer = std::mem::take(&mut self.undecided);
        let mut text = String::new();
        let mut index = 0usize;
        while index < buffer.len() {
            match std::str::from_utf8(&buffer[index..]) {
                Ok(rest) => {
                    text.push_str(rest);
                    index = buffer.len();
                }
                Err(error) => {
                    let valid = error.valid_up_to();
                    text.push_str(unsafe { std::str::from_utf8_unchecked(&buffer[index..index + valid]) });
                    index += valid;
                    if !flush && error.error_len().is_none() {
                        self.undecided = buffer[index..].to_vec();
                        break;
                    }
                    text.push('\u{FFFD}');
                    index += error.error_len().unwrap_or(1);
                }
            }
        }
        if index >= buffer.len() {
            self.undecided.clear();
        }
        self.pending.push_str(&text);
    }

    fn enqueue(&mut self, line: String) {
        if self.lines.append(line) == 0 {
            self.dropped += 1;
        }
    }

    fn split(&mut self) {
        while let Some(index) = self.pending.find('\n') {
            let line = self.pending[..index]
                .strip_suffix('\r')
                .unwrap_or(&self.pending[..index])
                .to_string();
            self.pending.drain(..=index);
            self.enqueue(line);
        }
        if self.pending.len() > MAXIMUM_PENDING {
            self.pending.clear();
            self.dropped += 1;
        }
    }
}

impl Default for DedicatedConsole {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_lines_and_strips_cr() {
        let mut console = DedicatedConsole::new();
        console.on_text("hello\r\nworld\nnext");
        let lines = console.drain().unwrap();
        assert_eq!(lines, vec!["hello".to_string(), "world".to_string()]);
        assert!(!console.eof());
        console.on_text("\n");
        assert_eq!(console.drain().unwrap(), vec!["next".to_string()]);
    }

    #[test]
    fn end_flushes_partial() {
        let mut console = DedicatedConsole::new();
        console.on_text("tail");
        console.on_end();
        assert_eq!(console.drain().unwrap(), vec!["tail".to_string()]);
        assert!(console.eof());
    }

    #[test]
    fn utf8_survives_chunks() {
        let mut console = DedicatedConsole::new();
        console.on_data(&[0xC3]);
        console.on_data(&[0xA9, b'\n']);
        assert_eq!(console.drain().unwrap(), vec!["\u{e9}".to_string()]);
    }

    #[test]
    fn closed_and_error_refuse() {
        let mut console = DedicatedConsole::new();
        console.close();
        assert_eq!(console.drain(), Err("Dedicated console is closed".to_string()));
        let mut console = DedicatedConsole::new();
        console.set_error("boom".to_string());
        assert_eq!(console.drain(), Err("boom".to_string()));
    }
}
