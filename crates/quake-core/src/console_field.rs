// SPDX-License-Identifier: GPL-2.0-or-later
//! Console field editing.
//! Pure core of `src/console/field.ts`: Unicode edit field with completion
//! cycling, one-shot command completion, and history.

use quake_foundation::BoundedQueue;

/// Completion state of a field cycle.
#[derive(Clone, Debug)]
struct Completion {
    text: String,
    cursor: usize,
    marker: String,
    tail: String,
    matches: Vec<String>,
    index: i64,
    selected: String,
}

/// Native console edit field.
pub struct ConsoleField {
    characters: Vec<char>,
    completion: Option<Completion>,
    pub maximum_length: usize,
    pub width_in_chars: usize,
    pub cursor: usize,
    pub scroll: usize,
    pub overstrike: bool,
}

impl ConsoleField {
    /// New field with the given maximum length and viewport width.
    pub fn new(maximum_length: usize, width_in_chars: usize) -> Self {
        ConsoleField {
            characters: Vec::new(),
            completion: None,
            maximum_length,
            width_in_chars,
            cursor: 0,
            scroll: 0,
            overstrike: false,
        }
    }

    /// Field text.
    pub fn text(&self) -> String {
        self.characters.iter().collect()
    }

    /// Selected completion, when it still matches text and cursor.
    pub fn selected_completion(&self) -> Option<String> {
        let completion = self.completion.as_ref()?;
        if completion.text != self.text() || completion.cursor != self.cursor {
            return None;
        }
        Some(completion.selected.clone())
    }

    /// Completes the token at the cursor, cycling on repeat calls.
    pub fn complete(&mut self, names: &[&str], reverse: bool) {
        let current_text = self.text();
        let fresh = self.completion.as_ref().is_none_or(|cycle| cycle.text != current_text || cycle.cursor != self.cursor);
        if fresh {
            self.completion = None;
            let (marker, token, tail) = split_marker(&self.text());
            let token_start = marker.chars().count();
            let token_end = token_start + token.chars().count();
            if self.cursor < token_start || self.cursor > token_end {
                return;
            }
            let prefix: String = token.chars().take(self.cursor - token_start).collect();
            let matches = completion_matches(&prefix, names);
            if matches.is_empty() {
                return;
            }
            self.completion = Some(Completion {
                text: String::new(),
                cursor: 0,
                marker: "/".to_string(),
                tail,
                matches,
                index: if reverse { 0 } else { -1 },
                selected: String::new(),
            });
            let cursor_now = self.cursor;
            let text_now = current_text;
            if let Some(cycle) = &mut self.completion {
                cycle.text = text_now;
                cycle.cursor = cursor_now;
            }
        }
        let Some(mut cycle) = self.completion.clone() else { return };
        let len = cycle.matches.len() as i64;
        cycle.index = (cycle.index + if reverse { -1 } else { 1 } + len) % len;
        let selected = cycle.matches[cycle.index as usize].clone();
        let text = format!("{}{}{}", cycle.marker, selected, cycle.tail);
        if text.chars().count() > self.maximum_length {
            return;
        }
        self.set_text(&text);
        self.cursor = cycle.marker.chars().count() + selected.chars().count();
        self.keep_visible();
        cycle.text = self.text();
        cycle.cursor = self.cursor;
        cycle.selected = selected;
        self.completion = Some(cycle);
    }

    /// Replaces the field text, stripping controls.
    pub fn set_text(&mut self, text: &str) {
        self.completion = None;
        self.characters = text.chars().filter(|c| (*c as u32) >= 32 && *c != '\u{7f}').take(self.maximum_length).collect();
        self.cursor = self.characters.len();
        self.keep_visible();
    }

    /// Clears the field.
    pub fn clear(&mut self) {
        self.completion = None;
        self.characters.clear();
        self.cursor = 0;
        self.scroll = 0;
    }

    /// Inserts text at the cursor.
    pub fn insert(&mut self, text: &str) {
        self.completion = None;
        for character in text.chars() {
            if character < ' ' || character == '\u{7f}' {
                continue;
            }
            if self.overstrike && self.cursor < self.characters.len() {
                self.characters[self.cursor] = character;
                self.cursor += 1;
            } else if self.characters.len() < self.maximum_length {
                self.characters.insert(self.cursor, character);
                self.cursor += 1;
            }
        }
        self.keep_visible();
    }

    /// Handles a key press; returns true when handled.
    pub fn key<F: FnMut() -> Option<String>>(&mut self, code: i32, control: bool, shift: bool, mut clipboard: F) -> bool {
        if code != 138 && code != 137 {
            self.completion = None;
        }
        if (code == 118 && control) || ((code == 139 || code == 170) && shift) {
            if let Some(text) = clipboard() {
                let first = text.split(['\r', '\n', '\0']).next().unwrap_or("");
                self.insert(first);
            }
            return true;
        }
        if control {
            match code {
                97 => self.cursor = 0,
                101 => self.cursor = self.characters.len(),
                99 | 117 => self.clear(),
                107 => self.characters.truncate(self.cursor),
                119 => {
                    let start = self.word(-1);
                    self.characters.drain(start..self.cursor);
                    self.cursor = start;
                }
                _ => return self.navigation(code, true),
            }
            self.keep_visible();
            return true;
        }
        self.navigation(code, false)
    }

    fn word(&self, direction: i64) -> usize {
        let mut cursor = self.cursor as i64;
        let at = |position: i64| -> char {
            self.characters.get(position as usize).copied().unwrap_or('\0')
        };
        while cursor + direction >= 0
            && cursor + direction <= self.characters.len() as i64
            && at(cursor + (if direction == -1 { -1 } else { 0 })).is_whitespace()
            && at(cursor + (if direction == -1 { -1 } else { 0 })) != '\0'
        {
            cursor += direction;
        }
        while cursor + direction >= 0
            && cursor + direction <= self.characters.len() as i64
            && at(cursor + (if direction == -1 { -1 } else { 0 })) != '\0'
            && !at(cursor + (if direction == -1 { -1 } else { 0 })).is_whitespace()
        {
            cursor += direction;
        }
        cursor as usize
    }

    fn navigation(&mut self, code: i32, control: bool) -> bool {
        match code {
            127 => {
                if self.cursor > 0 {
                    self.cursor -= 1;
                    self.characters.remove(self.cursor);
                }
            }
            140 => {
                if self.cursor < self.characters.len() {
                    self.characters.remove(self.cursor);
                }
            }
            134 => self.cursor = if control { self.word(-1) } else { self.cursor.saturating_sub(1) },
            135 => self.cursor = if control { self.word(1) } else { (self.cursor + 1).min(self.characters.len()) },
            143 => self.cursor = 0,
            144 => self.cursor = self.characters.len(),
            139 => self.overstrike = !self.overstrike,
            _ => return false,
        }
        self.keep_visible();
        true
    }

    fn keep_visible(&mut self) {
        self.scroll = self.scroll.min(self.cursor);
        if self.cursor >= self.scroll + self.width_in_chars {
            self.scroll = self.cursor + 1 - self.width_in_chars.max(1);
        }
    }
}

fn split_marker(text: &str) -> (String, String, String) {
    let mut chars = text.chars();
    let first = chars.next();
    let marker = match first {
        Some('\\' | '/') => first.unwrap().to_string(),
        _ => String::new(),
    };
    let rest: String = if marker.is_empty() { text.to_string() } else { chars.collect() };
    let split = rest.find(|c: char| c.is_whitespace()).unwrap_or(rest.len());
    let (token, tail) = rest.split_at(split);
    (marker, token.to_string(), tail.to_string())
}

fn fold_ascii(text: &str) -> String {
    text.chars().map(|c| if c.is_ascii_uppercase() { c.to_ascii_lowercase() } else { c }).collect()
}

fn completion_matches(prefix: &str, names: &[&str]) -> Vec<String> {
    let folded_prefix = fold_ascii(prefix);
    let mut seen: Vec<(String, String)> = Vec::new();
    for name in names {
        let folded = fold_ascii(name);
        if folded.starts_with(&folded_prefix) && !seen.iter().any(|(key, _)| *key == folded) {
            seen.push((folded, name.to_string()));
        }
    }
    seen.sort_by(|left, right| left.0.cmp(&right.0));
    seen.into_iter().map(|(_, name)| name).collect()
}

/// One-shot command completion: marker plus longest common prefix.
pub fn complete_command(text: &str, names: &[&str]) -> (String, Vec<String>) {
    let (marker, prefix, tail) = split_marker(text);
    if prefix.is_empty() {
        return (text.to_string(), Vec::new());
    }
    let folded_prefix = fold_ascii(&prefix);
    let mut matches: Vec<String> = Vec::new();
    for name in names {
        if !matches.iter().any(|entry| entry == name) && fold_ascii(name).starts_with(&folded_prefix) {
            matches.push(name.to_string());
        }
    }
    let Some(mut common) = matches.first().cloned() else {
        return (text.to_string(), matches);
    };
    for name in &matches {
        let mut length = 0usize;
        let common_chars: Vec<char> = common.chars().collect();
        let name_chars: Vec<char> = name.chars().collect();
        while length < common_chars.len()
            && length < name_chars.len()
            && fold_ascii(&common_chars[length].to_string()) == fold_ascii(&name_chars[length].to_string())
        {
            length += 1;
        }
        common = common_chars[..length].iter().collect();
    }
    let suffix = if tail.is_empty() && matches.len() == 1 { " ".to_string() } else { tail };
    (format!("{marker}{common}{suffix}"), matches)
}

/// Command history with previous/next navigation.
pub struct ConsoleHistory {
    entries: BoundedQueue<String>,
    position: usize,
    draft: String,
}

impl ConsoleHistory {
    /// New history with the given capacity.
    pub fn new(capacity: usize) -> Self {
        ConsoleHistory { entries: BoundedQueue::new(capacity), position: 0, draft: String::new() }
    }

    /// History lines, oldest first.
    pub fn lines(&self) -> Vec<String> {
        self.entries.to_vec()
    }

    /// Replaces history, dropping empty lines.
    pub fn replace(&mut self, lines: &[&str]) {
        self.entries.clear();
        for line in lines {
            if !line.is_empty() {
                self.entries.push(line.to_string());
            }
        }
        self.position = self.entries.len();
    }

    /// Adds a line.
    pub fn add(&mut self, line: &str) {
        if line.is_empty() {
            return;
        }
        self.entries.push(line.to_string());
        self.position = self.entries.len();
        self.draft.clear();
    }

    /// Returns the previous entry.
    pub fn previous(&mut self, current: &str) -> String {
        if self.position == self.entries.len() {
            self.draft = current.to_string();
        }
        self.position = self.position.saturating_sub(1);
        self.entries.at(self.position).cloned().unwrap_or_else(|| current.to_string())
    }

    /// Returns the next entry or the draft.
    pub fn next(&mut self) -> String {
        self.position = (self.position + 1).min(self.entries.len());
        self.entries.at(self.position).cloned().unwrap_or_else(|| self.draft.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn field_editing() {
        let mut field = ConsoleField::new(1023, 78);
        field.insert("hello");
        assert_eq!(field.text(), "hello");
        assert!(field.key(127, false, false, || None));
        assert_eq!(field.text(), "hell");
        field.set_text("with spaces");
        assert_eq!(field.cursor, 11);
        assert!(field.key(97, true, false, || None));
        assert_eq!(field.cursor, 0);
    }

    #[test]
    fn completion_cycles() {
        let mut field = ConsoleField::new(1023, 78);
        field.set_text("cl");
        field.complete(&["clear", "cl_play", "cmd"], false);
        // Matches sort by folded name, so cl_play precedes clear.
        assert_eq!(field.text(), "/cl_play");
        assert_eq!(field.cursor, 8);
    }

    #[test]
    fn one_shot_completion() {
        let (text, matches) = complete_command("cl", &["clear", "cl_play", "cmd"]);
        assert_eq!(text, "cl");
        assert_eq!(matches, vec!["clear".to_string(), "cl_play".to_string()]);
        let (text, matches) = complete_command("cle", &["clear", "cl_play"]);
        assert_eq!(text, "clear ");
        assert_eq!(matches, vec!["clear".to_string()]);
    }

    #[test]
    fn history_navigation() {
        let mut history = ConsoleHistory::new(32);
        history.add("one");
        history.add("two");
        assert_eq!(history.previous("draft"), "two");
        assert_eq!(history.previous("draft"), "one");
        assert_eq!(history.next(), "two");
        assert_eq!(history.next(), "draft");
    }
}
