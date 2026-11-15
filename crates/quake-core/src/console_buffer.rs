// SPDX-License-Identifier: GPL-2.0-or-later
//! Console buffer.
//! Pure core of `src/console/buffer.ts`: word wrapping, carriage-return
//! overwrite, colors and notify times.

use quake_contracts::common::CommandDialect;

/// Console cell with character, color, and alternate flag.
#[derive(Clone, Debug, PartialEq)]
pub struct ConsoleCell {
    pub character: char,
    pub color: i64,
    pub alternate: bool,
}

/// Console row with sequence id, cells, and notify time.
#[derive(Clone, Debug, PartialEq)]
pub struct ConsoleRow {
    pub sequence: i64,
    pub cells: Vec<ConsoleCell>,
    pub time_milliseconds: Option<i64>,
}

#[derive(Clone, Debug)]
struct MutableRow {
    sequence: i64,
    wrapped: bool,
    cells: Vec<ConsoleCell>,
    time_milliseconds: Option<i64>,
}

/// Quake console word-wrapping buffer.
pub struct ConsoleBuffer {
    dialect: CommandDialect,
    width: usize,
    character_capacity: usize,
    rows: Vec<MutableRow>,
    x: usize,
    write_row: usize,
    next_sequence: i64,
    backscroll: usize,
}

impl ConsoleBuffer {
    /// New buffer with the given dialect, width, and cell capacity.
    pub fn new(dialect: CommandDialect, width: usize, character_capacity: usize) -> Result<Self, String> {
        if !(1..=character_capacity).contains(&width) || width > character_capacity {
            return Err("Invalid console width".to_string());
        }
        Ok(ConsoleBuffer {
            dialect,
            width,
            character_capacity,
            rows: vec![MutableRow { sequence: 0, wrapped: false, cells: Vec::new(), time_milliseconds: None }],
            x: 0,
            write_row: 0,
            next_sequence: 1,
            backscroll: 0,
        })
    }

    /// Current dialect.
    pub fn dialect(&self) -> &CommandDialect {
        &self.dialect
    }

    /// Sets the dialect.
    pub fn set_dialect(&mut self, dialect: CommandDialect) {
        self.dialect = dialect;
    }

    /// Width in cells.
    pub fn width(&self) -> usize {
        self.width
    }

    /// Prints text, wrapping words and following console color rules.
    pub fn print(&mut self, text: &str, time_milliseconds: i64) {
        let mut text = text.to_string();
        let skip_notify = text.starts_with("[skipnotify]");
        let time = if skip_notify { None } else { Some(time_milliseconds) };
        if skip_notify {
            text = text[12..].to_string();
        }
        let mut alternate = false;
        let mut color = 7i64;
        if self.dialect != CommandDialect::Q3 && (text.starts_with('\u{1}') || text.starts_with('\u{2}')) {
            alternate = true;
            text = text[1..].to_string();
        }
        let characters: Vec<char> = text.chars().collect();
        let mut index = 0usize;
        while index < characters.len() {
            let character = characters[index];
            let next = characters.get(index + 1).copied();
            let color_code = (self.dialect == CommandDialect::Q3 || self.dialect == CommandDialect::Q2Rerelease)
                && character == '^'
                && next.is_some_and(|next| next != '^' && ('0'..='9').contains(&next));
            if color_code {
                color = (next.unwrap() as i64 - '0' as i64) & 7;
                index += 2;
                continue;
            }
            if character == '\n' {
                self.linefeed(time, false);
                index += 1;
                continue;
            }
            if character == '\r' {
                self.x = 0;
                index += 1;
                continue;
            }
            if character > ' ' {
                let mut length = 0usize;
                while length < self.width && characters.get(index + length).is_some_and(|c| *c > ' ') {
                    length += 1;
                }
                if length < self.width && self.x + length >= self.width {
                    self.linefeed(time, true);
                }
            }
            let row = &mut self.rows[self.write_row];
            if row.cells.len() <= self.x {
                row.cells.resize_with(self.x + 1, || ConsoleCell { character: '\0', color: 0, alternate: false });
            }
            row.cells[self.x] = ConsoleCell { character, color, alternate };
            self.x += 1;
            if time.is_some() || self.rows[self.write_row].time_milliseconds.is_none() {
                self.rows[self.write_row].time_milliseconds = time;
            }
            if self.x >= self.width {
                self.linefeed(time, true);
            }
            index += 1;
        }
    }

    /// Resizes the grid, rewrapping paragraphs around the cursor and anchor.
    pub fn resize(&mut self, width: usize) -> Result<(), String> {
        if width == 0 || width > self.character_capacity {
            return Err("Invalid console width".to_string());
        }
        if width == self.width {
            return Ok(());
        }
        let previous = std::mem::take(&mut self.rows);
        let anchor = previous.len() - 1 - self.backscroll;
        let following = self.backscroll == 0;
        let mut rebuilt: Vec<MutableRow> = Vec::new();
        let mut paragraph: Vec<ConsoleCell> = Vec::new();
        let mut cursor_offset: Option<usize> = None;
        let mut anchor_offset: Option<usize> = None;
        let mut new_anchor = 0usize;
        let mut new_cursor = 0usize;
        let mut new_write_row = 0usize;
        for (index, row) in previous.into_iter().enumerate() {
            if index == anchor {
                anchor_offset = Some(paragraph.len());
            }
            if index == self.write_row {
                cursor_offset = Some(paragraph.len() + self.x);
            }
            paragraph.extend(row.cells);
            if !row.wrapped {
                let start = rebuilt.len();
                let mut offset = 0usize;
                loop {
                    rebuilt.push(MutableRow {
                        sequence: self.next_sequence,
                        wrapped: offset + width < paragraph.len(),
                        cells: paragraph[offset..(offset + width).min(paragraph.len())].to_vec(),
                        time_milliseconds: None,
                    });
                    self.next_sequence += 1;
                    if offset == 0 || offset >= paragraph.len() {
                        break;
                    }
                    offset += width;
                    if offset >= paragraph.len() {
                        break;
                    }
                }
                if let Some(anchor_offset) = anchor_offset {
                    new_anchor = start + ((rebuilt.len() - start - 1).min(anchor_offset / width));
                }
                if let Some(cursor_offset) = cursor_offset {
                    new_cursor = cursor_offset % width;
                    new_write_row = start + cursor_offset / width;
                    if new_write_row == rebuilt.len() {
                        if let Some(tail) = rebuilt.last_mut() {
                            tail.wrapped = true;
                        }
                        rebuilt.push(MutableRow { sequence: self.next_sequence, wrapped: false, cells: Vec::new(), time_milliseconds: None });
                        self.next_sequence += 1;
                    }
                }
                paragraph.clear();
                anchor_offset = None;
                cursor_offset = None;
            }
        }
        if !paragraph.is_empty() {
            rebuilt.push(MutableRow { sequence: self.next_sequence, wrapped: false, cells: paragraph, time_milliseconds: None });
            self.next_sequence += 1;
        }
        self.rows = rebuilt;
        self.width = width;
        self.x = new_cursor;
        self.write_row = new_write_row;
        self.backscroll = if following { 0 } else { self.rows.len() - 1 - new_anchor };
        self.trim();
        Ok(())
    }

    /// Clears all rows.
    pub fn clear(&mut self) {
        self.rows = vec![MutableRow { sequence: self.next_sequence, wrapped: false, cells: Vec::new(), time_milliseconds: None }];
        self.next_sequence += 1;
        self.x = 0;
        self.write_row = 0;
        self.backscroll = 0;
    }

    /// Clears notify times.
    pub fn clear_notify(&mut self) {
        for row in &mut self.rows {
            row.time_milliseconds = None;
        }
    }

    /// Scrolls by whole lines.
    pub fn scroll(&mut self, lines: f64) {
        let next = self.backscroll as i64 + lines.trunc() as i64;
        self.backscroll = next.clamp(0, self.rows.len() as i64 - 1) as usize;
    }

    /// Scrolls to the bottom.
    pub fn bottom(&mut self) {
        self.backscroll = 0;
    }

    /// Scrolls to the top.
    pub fn top(&mut self) {
        self.backscroll = self.rows.len() - 1;
    }

    /// Visible rows, oldest first.
    pub fn visible(&self, count: usize) -> Vec<ConsoleRow> {
        let end = self.rows.len() - self.backscroll;
        self.rows[end.saturating_sub(count)..end]
            .iter()
            .map(|row| ConsoleRow { sequence: row.sequence, cells: row.cells.clone(), time_milliseconds: row.time_milliseconds })
            .collect()
    }

    /// Recent rows with live notify times.
    pub fn notifications(&self, now: i64, duration: i64, count: usize) -> Vec<ConsoleRow> {
        let start = self.rows.len().saturating_sub(count);
        self.rows[start..]
            .iter()
            .filter(|row| row.time_milliseconds.is_some_and(|time| now - time <= duration))
            .map(|row| ConsoleRow { sequence: row.sequence, cells: row.cells.clone(), time_milliseconds: row.time_milliseconds })
            .collect()
    }

    /// Full text dump, one row per line.
    pub fn dump(&self) -> String {
        let mut out = String::new();
        for row in &self.rows {
            let text: String = row.cells.iter().map(|cell| cell.character).collect();
            out.push_str(text.trim_end());
            out.push('\n');
        }
        out
    }

    fn linefeed(&mut self, time: Option<i64>, wrapped: bool) {
        if let Some(row) = self.rows.get_mut(self.write_row) {
            row.wrapped = wrapped;
            row.time_milliseconds = time;
        }
        self.write_row += 1;
        if self.write_row == self.rows.len() {
            if self.backscroll != 0 {
                self.backscroll += 1;
            }
            self.rows.push(MutableRow { sequence: self.next_sequence, wrapped: false, cells: Vec::new(), time_milliseconds: time });
            self.next_sequence += 1;
        }
        self.x = 0;
        self.trim();
    }

    fn trim(&mut self) {
        let maximum = ((self.character_capacity / self.width).max(1).max(1)) as usize;
        let maximum = maximum.max(1);
        if self.rows.len() > maximum {
            let removed = self.rows.len() - maximum;
            self.rows.drain(..removed);
            self.write_row = self.write_row.saturating_sub(removed);
        }
        self.backscroll = self.backscroll.min(self.rows.len() - 1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn buffer() -> ConsoleBuffer {
        ConsoleBuffer::new(CommandDialect::Q1Netquake, 8, 32768).unwrap()
    }

    #[test]
    fn prints_and_wraps() {
        let mut buf = buffer();
        buf.print("hello world\nnext", 100);
        assert_eq!(buf.dump(), "hello\nworld\nnext\n");
        assert_eq!(buf.visible(10).len(), 3);
    }

    #[test]
    fn carriage_return_overwrites() {
        let mut buf = buffer();
        buf.print("abc\rX", 0);
        assert_eq!(buf.dump(), "Xbc\n");
    }

    #[test]
    fn q3_color_codes() {
        let mut buf = ConsoleBuffer::new(CommandDialect::Q3, 8, 32768).unwrap();
        buf.print("hi^4!", 100);
        let rows = buf.visible(1);
        assert_eq!(rows[0].cells.len(), 3);
        assert_eq!(rows[0].cells[0].color, 7);
        assert_eq!(rows[0].cells[2].color, 4);
    }

    #[test]
    fn alternate_prefix_non_q3() {
        let mut buf = buffer();
        buf.print("\u{2}hi", 0);
        assert!(buf.visible(1)[0].cells.iter().all(|cell| cell.alternate));
    }

    #[test]
    fn invalid_width_fails() {
        assert!(ConsoleBuffer::new(CommandDialect::Q3, 0, 32768).is_err());
        assert!(ConsoleBuffer::new(CommandDialect::Q3, 40000, 32768).is_err());
    }

    #[test]
    fn resize_rewraps() {
        let mut buf = buffer();
        buf.print("hello world", 0);
        buf.resize(4).unwrap();
        assert_eq!(buf.width(), 4);
    }
}
