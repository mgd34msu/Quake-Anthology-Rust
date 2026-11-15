// SPDX-License-Identifier: GPL-2.0-or-later
//! Legacy donor token parsers and COM text compression.
//! Port of `src/core/common-parse.ts`: the `parseQ1Token`/`parseQ2Token`
//! donor parsers (Q1 `common.c` and Q2 `q_shared.c`),
//! `CommonParseCursor`/`compressCommonText` (`COM_Compress`), the
//! line/column `Tokenizer` with `parseEntities`, and `CommonParseState`.
//! Checkpoint capture/restore (`ParserSaveState`) is driven from the
//! persistence layer via `SaveReader`.

#[path = "legparse_goldens.rs"]
mod legparse_goldens;

/// Shared parse cursor; `index` counts characters from the string start.
pub struct LegacyParseState {
    pub data: String,
    pub index: usize,
}

impl LegacyParseState {
    pub fn new(data: &str) -> Self {
        Self {
            data: data.to_string(),
            index: 0,
        }
    }
}

/// Vanilla 3.21 `MAX_TOKEN_CHARS`; every re-release caller keeps it.
pub const Q2_TOKEN_MAX: usize = 128;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Q1Dialect {
    Netquake,
    Quakeworld,
}

fn byte_at(data: &[u8], index: usize) -> u8 {
    *data.get(index).unwrap_or(&0)
}

fn signed_byte_at(data: &[u8], index: usize) -> i32 {
    let byte = byte_at(data, index) as i32;
    if byte >= 128 {
        byte - 256
    } else {
        byte
    }
}

const SINGLE_CHAR_TOKENS: [u8; 6] = [123, 125, 41, 40, 39, 58]; // { } ) ( ' :

fn bytes_to_string(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| *byte as char).collect()
}

fn masked_bytes(data: &str) -> Vec<u8> {
    data.chars().map(|c| (c as u32 & 0xff) as u8).collect()
}

/// Q1 donor `COM_Parse`; NetQuake separates punctuation while QuakeWorld
/// does not. `None` signals end of file (including at an embedded NUL).
pub fn parse_q1_token(ps: &mut LegacyParseState, dialect: Q1Dialect) -> Option<String> {
    let data = masked_bytes(&ps.data);
    let mut i = ps.index;
    loop {
        let mut c = signed_byte_at(&data, i);
        while c <= 32 {
            if c == 0 {
                ps.index = i;
                return None;
            }
            i += 1;
            c = signed_byte_at(&data, i);
        }
        if byte_at(&data, i) == 47 && byte_at(&data, i + 1) == 47 {
            while byte_at(&data, i) != 0 && byte_at(&data, i) != 10 {
                i += 1;
            }
            continue;
        }
        break;
    }
    let c0 = byte_at(&data, i);
    if c0 == 34 {
        i += 1;
        let mut token = Vec::new();
        loop {
            let c = byte_at(&data, i);
            i += 1;
            if c == 34 || c == 0 {
                ps.index = i;
                return Some(bytes_to_string(&token));
            }
            token.push(c);
        }
    }
    if dialect == Q1Dialect::Netquake && SINGLE_CHAR_TOKENS.contains(&c0) {
        ps.index = i + 1;
        return Some(bytes_to_string(&[c0]));
    }
    let mut token = Vec::new();
    let mut c = c0;
    loop {
        token.push(c);
        i += 1;
        c = byte_at(&data, i);
        if dialect == Q1Dialect::Netquake && SINGLE_CHAR_TOKENS.contains(&c) {
            break;
        }
        if signed_byte_at(&data, i) <= 32 {
            break;
        }
    }
    ps.index = i;
    Some(bytes_to_string(&token))
}

/// Q2 donor `COM_Parse`. End of file returns an empty string, indistinguish-
/// able from an empty token.
pub fn parse_q2_token(ps: &mut LegacyParseState) -> String {
    parse_q2_token_with(ps, Q2_TOKEN_MAX)
}

/// Q2 donor `COM_Parse` with a caller-provided token capacity.
pub fn parse_q2_token_with(ps: &mut LegacyParseState, max_token_chars: usize) -> String {
    let data: Vec<u32> = ps.data.chars().map(|c| c as u32).collect();
    let char_at = |index: usize| -> u32 { *data.get(index).unwrap_or(&0) };
    let mut idx = ps.index;
    let mut len = 0usize;
    let mut token: Vec<u32> = Vec::new();
    loop {
        let mut c = char_at(idx);
        while c <= 32 {
            if c == 0 {
                ps.index = idx;
                return String::new();
            }
            idx += 1;
            c = char_at(idx);
        }
        if c == 47 && char_at(idx + 1) == 47 {
            while char_at(idx) != 0 && char_at(idx) != 10 {
                idx += 1;
            }
            continue;
        }
        break;
    }
    let mut c = char_at(idx);
    if c == 34 {
        idx += 1;
        loop {
            c = char_at(idx);
            idx += 1;
            if c == 34 || c == 0 {
                ps.index = idx;
                return code_points_to_string(&token);
            }
            if len < max_token_chars {
                token.push(c);
                len += 1;
            }
        }
    }
    loop {
        if len < max_token_chars {
            token.push(c);
            len += 1;
        }
        idx += 1;
        c = char_at(idx);
        if c <= 32 {
            break;
        }
    }
    if len == max_token_chars {
        token.clear();
    }
    ps.index = idx;
    code_points_to_string(&token)
}

fn code_points_to_string(codes: &[u32]) -> String {
    codes
        .iter()
        .filter_map(|code| char::from_u32(*code))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn render_token(token: Option<String>, index: usize) -> String {
        match token {
            None => format!("null@{index}"),
            Some(text) => format!("{}@{index}", quote(&text)),
        }
    }

    fn render_string(text: &str, index: usize) -> String {
        format!("{}@{index}", quote(text))
    }

    fn quote(text: &str) -> String {
        let escaped = text
            .replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('\n', "\\n")
            .replace('\r', "\\r")
            .replace('\t', "\\t");
        format!("\"{escaped}\"")
    }

    fn run_q1(data: &str, dialect: Q1Dialect, calls: usize) -> String {
        let mut ps = LegacyParseState::new(data);
        let mut steps = Vec::new();
        for _ in 0..calls {
            let token = parse_q1_token(&mut ps, dialect);
            steps.push(render_token(token, ps.index));
        }
        steps.join("|")
    }

    fn run_q2(data: &str, calls: usize) -> String {
        let mut ps = LegacyParseState::new(data);
        let mut steps = Vec::new();
        for _ in 0..calls {
            let token = parse_q2_token(&mut ps);
            steps.push(render_string(&token, ps.index));
        }
        steps.join("|")
    }

    fn run_case(case: &legparse_goldens::LegParseCase) -> Vec<(String, String)> {
        let mut obs: Vec<(String, String)> = Vec::new();
        match case.name {
            "q1-words" => obs.push((
                "steps".to_string(),
                run_q1("foo bar", Q1Dialect::Netquake, 3),
            )),
            "q1-punct-nq" => obs.push((
                "steps".to_string(),
                run_q1("{a} (x):y 'z'", Q1Dialect::Netquake, 9),
            )),
            "q1-punct-qw" => obs.push((
                "steps".to_string(),
                run_q1("{a} (x):y 'z'", Q1Dialect::Quakeworld, 2),
            )),
            "q1-quoted" => obs.push((
                "steps".to_string(),
                run_q1("\"hello world\" rest", Q1Dialect::Netquake, 3),
            )),
            "q1-unterminated-quote" => {
                obs.push(("steps".to_string(), run_q1("\"abc", Q1Dialect::Netquake, 2)))
            }
            "q1-comments" => obs.push((
                "steps".to_string(),
                run_q1("a // skipped\nb /* kept */ c", Q1Dialect::Netquake, 8),
            )),
            "q1-empty" => obs.push((
                "steps".to_string(),
                run_q1("  \n\t ", Q1Dialect::Netquake, 1),
            )),
            "q1-nul" => obs.push(("steps".to_string(), run_q1("a\0b", Q1Dialect::Netquake, 2))),
            "q1-high-bytes" => {
                obs.push(("steps".to_string(), run_q1("éx é", Q1Dialect::Netquake, 3)))
            }
            "q1-quoted-empty" => obs.push((
                "steps".to_string(),
                run_q1("\"\" x", Q1Dialect::Netquake, 2),
            )),
            "q2-words" => obs.push(("steps".to_string(), run_q2("foo bar", 3))),
            "q2-punct" => obs.push(("steps".to_string(), run_q2("{a} 'z'", 4))),
            "q2-quoted" => obs.push(("steps".to_string(), run_q2("\"hello world\" rest", 3))),
            "q2-unterminated-quote" => obs.push(("steps".to_string(), run_q2("\"abc", 2))),
            "q2-comments" => obs.push((
                "steps".to_string(),
                run_q2("a // skipped\nb /* kept */ c", 8),
            )),
            "q2-empty" => obs.push(("steps".to_string(), run_q2("  \n\t ", 1))),
            "q2-quote-only" => obs.push(("steps".to_string(), run_q2("\"\" x", 2))),
            "q2-truncate-127" => {
                let mut ps = LegacyParseState::new(&"a".repeat(127));
                obs.push((
                    "len".to_string(),
                    render_string(&parse_q2_token(&mut ps), ps.index),
                ));
            }
            "q2-truncate-128" => {
                let mut ps = LegacyParseState::new(&"a".repeat(128));
                obs.push((
                    "len".to_string(),
                    render_string(&parse_q2_token(&mut ps), ps.index),
                ));
            }
            "q2-truncate-200" => {
                let mut ps = LegacyParseState::new(&"a".repeat(200));
                obs.push((
                    "len".to_string(),
                    render_string(&parse_q2_token(&mut ps), ps.index),
                ));
            }
            "q2-truncate-custom" => {
                let mut ps = LegacyParseState::new("123456789012");
                obs.push((
                    "len".to_string(),
                    render_string(&parse_q2_token_with(&mut ps, 8), ps.index),
                ));
            }
            "q2-quote-truncate" => {
                let mut ps = LegacyParseState::new(&format!("\"{}\"", "a".repeat(200)));
                obs.push((
                    "len".to_string(),
                    render_string(&parse_q2_token(&mut ps), ps.index),
                ));
            }
            "q2-max-const" => obs.push(("value".to_string(), Q2_TOKEN_MAX.to_string())),
            _ => {}
        }
        obs
    }

    #[test]
    fn legparse_goldens() {
        for &case in legparse_goldens::LEGPARSE_CASES {
            let expected: Vec<(String, String)> = case
                .obs
                .iter()
                .map(|obs| (obs.key.to_string(), obs.value.to_string()))
                .collect();
            assert_eq!(run_case(case), expected, "legparse case {}", case.name);
        }
    }
}

#[path = "compress_goldens.rs"]
mod compress_goldens;

/// Source-tail convention for [`CommonParseCursor::signed_byte`].
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CursorEnd {
    Terminated,
    Uninitialized,
}

/// A Latin-1 cursor over COM parser text.
pub struct CommonParseCursor {
    source: String,
    codes: Vec<u8>,
    terminator: usize,
    end: CursorEnd,
    current_offset: Option<usize>,
}

impl CommonParseCursor {
    /// Panics with an indexed message mirroring the TS `RangeError` when a
    /// character is not a byte value.
    pub fn new(source: &str) -> Self {
        Self::with_end(source, CursorEnd::Terminated)
    }

    pub fn with_end(source: &str, end: CursorEnd) -> Self {
        let mut codes = Vec::with_capacity(source.chars().count());
        for (index, character) in source.chars().enumerate() {
            let code = character as u32;
            if code > 255 {
                panic!("COM_Parse source is not a Latin-1 byte string at {index}");
            }
            codes.push(code as u8);
        }
        let terminator = source
            .chars()
            .position(|c| c == '\0')
            .unwrap_or_else(|| source.chars().count());
        Self {
            source: source.to_string(),
            codes,
            terminator,
            end,
            current_offset: Some(0),
        }
    }

    pub fn source(&self) -> &str {
        &self.source
    }

    pub fn terminator(&self) -> usize {
        self.terminator
    }

    pub fn offset(&self) -> Option<usize> {
        self.current_offset
    }

    /// Panics mirroring the TS `RangeError` when the offset is outside the
    /// C byte string.
    pub fn set_offset(&mut self, offset: Option<usize>) {
        if let Some(offset) = offset {
            if offset > self.terminator {
                panic!("COM_Parse cursor is outside its C byte string");
            }
        }
        self.current_offset = offset;
    }

    pub fn signed_byte(&self, offset: usize) -> i32 {
        if offset == self.codes.len() {
            if self.end == CursorEnd::Uninitialized {
                panic!("COM_Parse reached an uninitialized short-read tail");
            }
            return 0;
        }
        self.codes[offset] as i8 as i32
    }

    /// The character at char index `offset`, mirroring `String.charAt`.
    pub fn char_at_index(&self, offset: usize) -> char {
        self.codes[offset] as char
    }
}

/// `COM_Compress`: preserves quoted bytes and coalesces pending whitespace
/// before the next token.
pub fn compress_common_text(source: &str) -> String {
    compress_common_text_with_end(source, CursorEnd::Terminated)
}

pub fn compress_common_text_with_end(source: &str, end: CursorEnd) -> String {
    let cursor = CommonParseCursor::with_end(source, end);
    let mut offset = 0usize;
    let mut output = String::new();
    let mut newline = false;
    let mut whitespace = false;
    let mut byte = cursor.signed_byte(offset);
    while byte != 0 {
        if byte == 47 && cursor.signed_byte(offset + 1) == 47 {
            while {
                byte = cursor.signed_byte(offset);
                byte != 0 && byte != 10
            } {
                offset += 1;
            }
        } else if byte == 47 && cursor.signed_byte(offset + 1) == 42 {
            while cursor.signed_byte(offset) != 0
                && (cursor.signed_byte(offset) != 42 || cursor.signed_byte(offset + 1) != 47)
            {
                offset += 1;
            }
            if cursor.signed_byte(offset) != 0 {
                offset += 2;
            }
        } else if byte == 10 || byte == 13 {
            newline = true;
            offset += 1;
        } else if byte == 32 || byte == 9 {
            whitespace = true;
            offset += 1;
        } else {
            if newline {
                output.push('\n');
                newline = false;
                whitespace = false;
            }
            if whitespace {
                output.push(' ');
                whitespace = false;
            }
            output.push(cursor.char_at_index(offset));
            offset += 1;
            if byte == 34 {
                while {
                    byte = cursor.signed_byte(offset);
                    byte != 0 && byte != 34
                } {
                    output.push(cursor.char_at_index(offset));
                    offset += 1;
                }
                if byte == 34 {
                    output.push(cursor.char_at_index(offset));
                    offset += 1;
                }
            }
        }
        byte = cursor.signed_byte(offset);
    }
    output
}

#[cfg(test)]
mod compress_tests {
    use super::*;
    use std::panic::AssertUnwindSafe;

    fn panic_text<F: FnOnce()>(f: F) -> String {
        match std::panic::catch_unwind(AssertUnwindSafe(f)) {
            Ok(_) => "none".to_string(),
            Err(payload) => {
                if let Some(text) = payload.downcast_ref::<&str>() {
                    (*text).to_string()
                } else if let Some(text) = payload.downcast_ref::<String>() {
                    text.clone()
                } else {
                    "panic".to_string()
                }
            }
        }
    }

    fn run_case(case: &compress_goldens::CompressCase) -> Vec<(String, String)> {
        let mut obs: Vec<(String, String)> = Vec::new();
        match case.name {
            "compress-ws" => obs.push(("out".to_string(), compress_common_text("  a   b\t\tc  "))),
            "compress-newlines" => {
                obs.push(("out".to_string(), compress_common_text("\n\na\n\n\nb\n")))
            }
            "compress-line-comment" => {
                obs.push(("out".to_string(), compress_common_text("a // comment\nb")))
            }
            "compress-block-comment" => {
                obs.push(("out".to_string(), compress_common_text("a /* block */ b")))
            }
            "compress-block-unterminated" => {
                obs.push(("out".to_string(), compress_common_text("a /* never")))
            }
            "compress-quoted" => {
                obs.push(("out".to_string(), compress_common_text("a \" b  c \" d")))
            }
            "compress-quote-unterminated" => {
                obs.push(("out".to_string(), compress_common_text("a \"bc")))
            }
            "compress-empty" => obs.push(("out".to_string(), compress_common_text(""))),
            "compress-nul" => obs.push(("out".to_string(), compress_common_text("a\0b"))),
            "compress-crlf" => obs.push(("out".to_string(), compress_common_text("a\r\nb"))),
            "compress-tab-only" => obs.push(("out".to_string(), compress_common_text("\t  "))),
            "compress-quote-blank" => obs.push(("out".to_string(), compress_common_text("\"\""))),
            "compress-comment-newline" => {
                obs.push(("out".to_string(), compress_common_text("a/*x*/\n\nb")))
            }
            "cursor-ctor-error" => {
                obs.push((
                    "error".to_string(),
                    panic_text(|| {
                        CommonParseCursor::new("abĀcd");
                    }),
                ));
            }
            "cursor-offset" => {
                let mut cursor = CommonParseCursor::new("a\0bcd");
                obs.push((
                    "terminator-error".to_string(),
                    panic_text(|| {
                        cursor.set_offset(Some(3));
                    }),
                ));
                cursor.set_offset(Some(1));
                obs.push((
                    "offset-after-set".to_string(),
                    cursor
                        .offset()
                        .map(|o| o.to_string())
                        .unwrap_or_else(|| "null".to_string()),
                ));
                cursor.set_offset(None);
                obs.push((
                    "null-offset".to_string(),
                    cursor
                        .offset()
                        .map(|o| o.to_string())
                        .unwrap_or_else(|| "null".to_string()),
                ));
            }
            "uninitialized-tail" => {
                obs.push((
                    "error".to_string(),
                    panic_text(|| {
                        compress_common_text_with_end("a", CursorEnd::Uninitialized);
                    }),
                ));
                obs.push((
                    "nul-safe".to_string(),
                    compress_common_text_with_end("a\0", CursorEnd::Uninitialized),
                ));
                obs.push((
                    "comment-tail".to_string(),
                    panic_text(|| {
                        compress_common_text_with_end("a//x", CursorEnd::Uninitialized);
                    }),
                ));
            }
            "terminated-tail" => obs.push(("out".to_string(), compress_common_text("a//x"))),
            _ => {}
        }
        obs
    }

    #[test]
    fn compress_goldens() {
        for &case in compress_goldens::COMPRESS_CASES {
            let expected: Vec<(String, String)> = case
                .obs
                .iter()
                .map(|obs| (obs.key.to_string(), obs.value.to_string()))
                .collect();
            assert_eq!(run_case(case), expected, "compress case {}", case.name);
        }
    }
}

pub const INFO_STRING_MAX: usize = 1024;
pub const BIG_INFO_STRING_MAX: usize = 8192;
pub const TOKEN_MAX: usize = 1024;
pub const COMMAND_TOKEN_MAX: usize = 1024;

/// One tokenizer token with its source position.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    pub value: String,
    pub line: usize,
    pub column: usize,
    pub quoted: bool,
}

/// `TextParseError` source position and detail.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextParseError {
    pub source_name: String,
    pub line: usize,
    pub column: usize,
    detail: String,
}

impl TextParseError {
    pub fn new(source_name: &str, line: usize, column: usize, detail: &str) -> Self {
        Self {
            source_name: source_name.to_string(),
            line,
            column,
            detail: detail.to_string(),
        }
    }

    pub fn message(&self) -> String {
        format!(
            "{}:{}:{}: {}",
            self.source_name, self.line, self.column, self.detail
        )
    }
}

impl std::fmt::Display for TextParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message())
    }
}

impl std::error::Error for TextParseError {}

fn is_whitespace(character: char) -> bool {
    (character as u32) <= 32
}

/// Line/column tracking tokenizer with quoted tokens and C comments.
pub struct Tokenizer {
    source: Vec<char>,
    source_name: String,
    offset: usize,
    current_line: usize,
    current_column: usize,
}

impl Tokenizer {
    pub fn new(source: &str) -> Self {
        Self::named(source, "<text>")
    }

    pub fn named(source: &str, name: &str) -> Self {
        Self {
            source: source.chars().collect(),
            source_name: name.to_string(),
            offset: 0,
            current_line: 1,
            current_column: 1,
        }
    }

    pub fn name(&self) -> &str {
        &self.source_name
    }

    pub fn line(&self) -> usize {
        self.current_line
    }

    pub fn column(&self) -> usize {
        self.current_column
    }

    fn current(&self) -> Option<char> {
        self.source.get(self.offset).copied()
    }

    fn starts_with(&self, prefix: &str) -> bool {
        let mut chars = prefix.chars();
        let mut index = self.offset;
        while let Some(expected) = chars.next() {
            if self.source.get(index) != Some(&expected) {
                return false;
            }
            index += 1;
        }
        true
    }

    fn advance(&mut self) {
        let Some(character) = self.current() else {
            return;
        };
        if character == '\r' {
            self.offset += 1;
            if self.current() == Some('\n') {
                self.offset += 1;
            }
            self.current_line += 1;
            self.current_column = 1;
            return;
        }
        self.offset += 1;
        if character == '\n' {
            self.current_line += 1;
            self.current_column = 1;
        } else {
            self.current_column += 1;
        }
    }

    pub fn next_token(&mut self, allow_line_breaks: bool) -> Result<Option<Token>, TextParseError> {
        let mut crossed_line = false;
        loop {
            while let Some(character) = self.current() {
                if !is_whitespace(character) {
                    break;
                }
                if character == '\n' || character == '\r' {
                    crossed_line = true;
                }
                self.advance();
            }
            if self.starts_with("//") {
                self.advance();
                self.advance();
                while let Some(character) = self.current() {
                    if character == '\n' || character == '\r' {
                        break;
                    }
                    self.advance();
                }
                continue;
            }
            if self.starts_with("/*") {
                self.advance();
                self.advance();
                while self.offset < self.source.len() && !self.starts_with("*/") {
                    let character = self.current().expect("in bounds");
                    if character == '\n' || character == '\r' {
                        crossed_line = true;
                    }
                    self.advance();
                }
                if self.starts_with("*/") {
                    self.advance();
                    self.advance();
                }
                continue;
            }
            break;
        }
        if !allow_line_breaks && crossed_line {
            return Ok(None);
        }
        if self.offset >= self.source.len() {
            return Ok(None);
        }
        let line = self.current_line;
        let column = self.current_column;
        let quoted = self.current() == Some('"');
        let mut value = String::new();
        if quoted {
            self.advance();
            while let Some(character) = self.current() {
                if character == '"' {
                    break;
                }
                value.push(character);
                self.advance();
            }
            if self.current() == Some('"') {
                self.advance();
            }
        } else {
            while let Some(character) = self.current() {
                if is_whitespace(character) {
                    break;
                }
                value.push(character);
                self.advance();
            }
        }
        if value.len() >= TOKEN_MAX {
            return Err(TextParseError::new(
                &self.source_name,
                line,
                column,
                &format!("token is limited to {} characters", TOKEN_MAX - 1),
            ));
        }
        Ok(Some(Token {
            value,
            line,
            column,
            quoted,
        }))
    }
}

fn parse_error(tokenizer: &Tokenizer, message: &str, token: Option<&Token>) -> TextParseError {
    match token {
        Some(token) => TextParseError::new(tokenizer.name(), token.line, token.column, message),
        None => TextParseError::new(
            tokenizer.name(),
            tokenizer.line(),
            tokenizer.column(),
            message,
        ),
    }
}

/// Parses `{ key value }` entity maps; key duplicates overwrite in place,
/// mirroring the TS `Map` insertion order.
pub fn parse_entities(text: &str) -> Result<Vec<Vec<(String, String)>>, TextParseError> {
    parse_entities_named(text, "<entities>")
}

pub fn parse_entities_named(
    text: &str,
    name: &str,
) -> Result<Vec<Vec<(String, String)>>, TextParseError> {
    let mut tokenizer = Tokenizer::named(text, name);
    let mut entities: Vec<Vec<(String, String)>> = Vec::new();
    loop {
        let opening = tokenizer.next_token(true)?;
        let Some(opening) = opening else {
            return Ok(entities);
        };
        if opening.value != "{" {
            return Err(parse_error(&tokenizer, "expected \"{\"", Some(&opening)));
        }
        let mut entity: Vec<(String, String)> = Vec::new();
        loop {
            let key = tokenizer.next_token(true)?;
            let Some(key) = key else {
                return Err(parse_error(&tokenizer, "expected key or \"}\"", None));
            };
            if key.value == "}" {
                entities.push(entity);
                break;
            }
            let value = tokenizer.next_token(false)?;
            let Some(value) = value else {
                return Err(parse_error(
                    &tokenizer,
                    &format!("missing value for entity key \"{}\"", key.value),
                    None,
                ));
            };
            if value.value == "}" {
                return Err(parse_error(
                    &tokenizer,
                    &format!("missing value for entity key \"{}\"", key.value),
                    Some(&value),
                ));
            }
            match entity
                .iter_mut()
                .find(|(existing, _)| *existing == key.value)
            {
                Some((_, existing)) => *existing = value.value,
                None => entity.push((key.value, value.value)),
            }
        }
    }
}

#[path = "tok_goldens.rs"]
mod tok_goldens;

#[cfg(test)]
mod tok_tests {
    use super::*;

    fn token_str(token: Option<Token>) -> String {
        match token {
            None => "eof".to_string(),
            Some(token) => format!(
                "{}{}@{}:{}",
                if token.quoted { "~" } else { "" },
                token.value,
                token.line,
                token.column
            ),
        }
    }

    fn trace(source: &str, allow_line_breaks: Option<bool>) -> String {
        let mut tokenizer = Tokenizer::new(source);
        let mut steps = Vec::new();
        for _ in 0..8 {
            match tokenizer.next_token(allow_line_breaks.unwrap_or(true)) {
                Ok(token) => {
                    let rendered = token_str(token);
                    let done = rendered == "eof";
                    steps.push(rendered);
                    if done {
                        break;
                    }
                }
                Err(error) => {
                    steps.push(format!("ERR:{}", error.message()));
                    break;
                }
            }
        }
        steps.join("|")
    }

    fn render_entities(entities: &[Vec<(String, String)>]) -> String {
        entities
            .iter()
            .map(|entity| {
                entity
                    .iter()
                    .map(|(key, value)| format!("{key}={value}"))
                    .collect::<Vec<_>>()
                    .join(";")
            })
            .collect::<Vec<_>>()
            .join("&")
    }

    fn entities_result(text: &str, name: Option<&str>) -> String {
        let parsed = match name {
            Some(name) => parse_entities_named(text, name),
            None => parse_entities(text),
        };
        match parsed {
            Ok(entities) => render_entities(&entities),
            Err(error) => error.message(),
        }
    }

    fn run_case(case: &tok_goldens::TokCase) -> Vec<(String, String)> {
        let mut obs: Vec<(String, String)> = Vec::new();
        match case.name {
            "tok-basic" => obs.push(("trace".to_string(), trace("a b c", None))),
            "tok-lines" => obs.push(("trace".to_string(), trace("ab\ncd\n\nef", None))),
            "tok-crlf" => obs.push(("trace".to_string(), trace("a\r\nb\rc\r\nd", None))),
            "tok-quoted" => obs.push(("trace".to_string(), trace("a \"b c\" d", None))),
            "tok-quoted-unterminated" => obs.push(("trace".to_string(), trace("\"abc", None))),
            "tok-comments" => obs.push(("trace".to_string(), trace("a // x\nb /* y\nz */ c", None))),
            "tok-no-line-breaks" => obs.push(("trace".to_string(), trace("a\nb", Some(false)))),
            "tok-no-line-breaks-ok" => obs.push(("trace".to_string(), trace("a b", Some(false)))),
            "tok-eof" => {
                obs.push(("empty".to_string(), trace("", None)));
                obs.push(("ws-only".to_string(), trace(" \t\r\n /* c */", None)));
                obs.push(("tab-cols".to_string(), trace("\ta\tb", None)));
            }
            "tok-long" => obs.push(("trace".to_string(), trace(&"x".repeat(1024), None))),
            "tok-max" => obs.push(("trace".to_string(), trace(&"x".repeat(1023), None))),
            "tok-consts" => {
                obs.push(("info".to_string(), INFO_STRING_MAX.to_string()));
                obs.push(("big-info".to_string(), BIG_INFO_STRING_MAX.to_string()));
                obs.push(("token-max".to_string(), TOKEN_MAX.to_string()));
            }
            "entities-simple" => obs.push((
                "out".to_string(),
                entities_result("{ \"classname\" \"npc\" \"targetname\" \"bob\" } { \"classname\" \"soldier\" }", None),
            )),
            "entities-empty" => obs.push(("out".to_string(), entities_result("{ }", None))),
            "entities-no-braces" => obs.push(("error".to_string(), entities_result("x { }", None))),
            "entities-eof-mid" => obs.push(("error".to_string(), entities_result("{ \"a\"", None))),
            "entities-missing-value" => obs.push(("error".to_string(), entities_result("{ \"a\" }", None))),
            "entities-missing-eof" => obs.push(("error".to_string(), entities_result("{ \"a\"", None))),
            "entities-duplicate" => obs.push(("out".to_string(), entities_result("{ \"a\" \"1\" \"a\" \"2\" }", None))),
            "entities-named" => obs.push(("error".to_string(), entities_result("x", Some("file.entities")))),
            "entities-multiline" => obs.push(("error".to_string(), entities_result("{\n\"a\"\n}", None))),
            "entities-quoted-braces" => obs.push(("out".to_string(), entities_result("{ \"a\" \"{b}\" }", None))),
            _ => {}
        }
        obs
    }

    #[test]
    fn tok_goldens() {
        for &case in tok_goldens::TOK_CASES {
            let expected: Vec<(String, String)> = case
                .obs
                .iter()
                .map(|obs| (obs.key.to_string(), obs.value.to_string()))
                .collect();
            assert_eq!(run_case(case), expected, "tok case {}", case.name);
        }
    }
}

use crate::numeric::native_atof;

/// Severity kinds of `Com_Error`. Port of `src/core/common-error.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommonErrorCode {
    ServerDisconnect,
    Drop,
    Disconnect,
    NeedCd,
    Fatal,
}

impl CommonErrorCode {
    pub fn name(self) -> &'static str {
        match self {
            CommonErrorCode::ServerDisconnect => "server-disconnect",
            CommonErrorCode::Drop => "drop",
            CommonErrorCode::Disconnect => "disconnect",
            CommonErrorCode::NeedCd => "need-cd",
            CommonErrorCode::Fatal => "fatal",
        }
    }
}

/// Port of `src/core/common-error.ts`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommonError {
    pub code: CommonErrorCode,
    pub message: String,
}

impl CommonError {
    pub fn new(code: CommonErrorCode, message: &str) -> Self {
        Self {
            code,
            message: message.to_string(),
        }
    }
}

impl std::fmt::Display for CommonError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for CommonError {}

const MAX_TOKEN_CHARS: usize = 1024;

/// Typed snapshot of [`CommonParseState`]; checkpoint encoding lives in
/// the persistence layer invoked through `SaveReader`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParserSaveState {
    pub token: String,
    pub line: i64,
    pub name: String,
}

/// COM parser session: debug state, token source, and matrix reading.
pub struct CommonParseState {
    current_token: String,
    current_line: i64,
    current_name: String,
}

impl Default for CommonParseState {
    fn default() -> Self {
        Self::new()
    }
}

impl CommonParseState {
    pub fn new() -> Self {
        Self {
            current_token: String::new(),
            current_line: 0,
            current_name: String::new(),
        }
    }

    /// `COM_BeginParseSession` does not clear the shared token.
    pub fn begin_session(&mut self, name: &str, print: &mut dyn FnMut(&str)) {
        self.current_line = 0;
        let cursor = CommonParseCursor::new(name);
        let text = match cursor.source().find('\0') {
            Some(nul) => &cursor.source()[..nul],
            None => cursor.source(),
        };
        if text.len() >= 32000 {
            panic_common_error_fatal_bigbuffer();
        }
        if text.len() >= MAX_TOKEN_CHARS {
            print(&format!(
                "Com_sprintf: overflow of {} in {}\n",
                text.len(),
                MAX_TOKEN_CHARS
            ));
        }
        self.current_name = text.chars().take(MAX_TOKEN_CHARS - 1).collect();
    }

    pub fn parse_error(&self, message: &str, print: &mut dyn FnMut(&str)) {
        self.diagnostic("ERROR", message, print);
    }

    pub fn parse_warning(&self, message: &str, print: &mut dyn FnMut(&str)) {
        self.diagnostic("WARNING", message, print);
    }

    fn diagnostic(&self, kind: &str, message: &str, print: &mut dyn FnMut(&str)) {
        let truncated = match message.find('\0') {
            Some(nul) => &message[..nul],
            None => message,
        };
        print(&format!(
            "{}: {}, line {}: {}\n",
            kind, self.current_name, self.current_line, truncated
        ));
    }

    pub fn match_token(&mut self, cursor: &mut CommonParseCursor, expected: &str) {
        let token = self.parse(cursor, true);
        let truncated = match expected.find('\0') {
            Some(nul) => &expected[..nul],
            None => expected,
        };
        if token != truncated {
            panic_common_error_drop(&token, truncated);
        }
    }

    pub fn skip_braced_section(&mut self, cursor: &mut CommonParseCursor) {
        let mut depth = 0i32;
        loop {
            let token = self.parse(cursor, true);
            if token == "{" {
                depth += 1;
            } else if token == "}" {
                depth -= 1;
            }
            if depth == 0 || cursor.offset().is_none() {
                break;
            }
        }
    }

    pub fn parse_1d_matrix(
        &mut self,
        cursor: &mut CommonParseCursor,
        x: usize,
        matrix: &mut [f32],
        offset: usize,
    ) {
        self.match_token(cursor, "(");
        for index in 0..x {
            let token = self.parse(cursor, true);
            let target = offset + index;
            let Some(cell) = matrix.get_mut(target) else {
                panic!("Parse1DMatrix write exceeds its destination");
            };
            *cell = native_atof(&token) as f32;
        }
        self.match_token(cursor, ")");
    }

    pub fn parse_2d_matrix(
        &mut self,
        cursor: &mut CommonParseCursor,
        y: usize,
        x: usize,
        matrix: &mut [f32],
        offset: usize,
    ) {
        self.match_token(cursor, "(");
        for index in 0..y {
            self.parse_1d_matrix(cursor, x, matrix, offset + index * x);
        }
        self.match_token(cursor, ")");
    }

    pub fn parse_3d_matrix(
        &mut self,
        cursor: &mut CommonParseCursor,
        z: usize,
        y: usize,
        x: usize,
        matrix: &mut [f32],
        offset: usize,
    ) {
        self.match_token(cursor, "(");
        for index in 0..z {
            self.parse_2d_matrix(cursor, y, x, matrix, offset + index * x * y);
        }
        self.match_token(cursor, ")");
    }

    pub fn token(&self) -> &str {
        &self.current_token
    }

    pub fn current_name(&self) -> &str {
        &self.current_name
    }

    pub fn capture_save_state(&self) -> ParserSaveState {
        ParserSaveState {
            token: self.current_token.clone(),
            line: self.current_line,
            name: self.current_name.clone(),
        }
    }

    pub fn restore_save_state(&mut self, saved: ParserSaveState) {
        self.current_token = saved.token;
        self.current_line = saved.line;
        self.current_name = saved.name;
    }

    /// Callers can write through `COM_Parse`'s shared char pointer without
    /// advancing parsing.
    pub fn overwrite_token(&mut self, text: &str) {
        let value = match text.find('\0') {
            Some(nul) => &text[..nul],
            None => text,
        };
        if value.chars().count() >= MAX_TOKEN_CHARS {
            panic!("COM_Parse token write exceeds its source buffer");
        }
        for character in value.chars() {
            if (character as u32) > 255 {
                panic!("COM_Parse token write requires source bytes");
            }
        }
        self.current_token = value.to_string();
    }

    pub fn line(&self) -> i64 {
        self.current_line
    }

    /// `SkipRestOfLine` leaves the token untouched and consumes raw bytes
    /// through LF.
    pub fn skip_rest_of_line(&mut self, cursor: &mut CommonParseCursor) {
        let Some(mut data) = cursor.offset() else {
            panic!("SkipRestOfLine requires a live source cursor");
        };
        loop {
            let byte = cursor.signed_byte(data);
            data += 1;
            if byte == 0 {
                // C advances past NUL; retain the parser's managed exhaustion
                // convention.
                cursor.set_offset(None);
                return;
            }
            if byte == 10 {
                self.current_line = (self.current_line.wrapping_add(1) as i32) as i64;
                cursor.set_offset(Some(data));
                return;
            }
        }
    }

    pub fn parse(&mut self, cursor: &mut CommonParseCursor, allow_line_breaks: bool) -> String {
        self.current_token = String::new();
        let Some(mut data) = cursor.offset() else {
            return self.current_token.clone();
        };
        let mut has_new_lines = false;
        let mut c: i32;
        loop {
            // SkipWhitespace counts LF, including the lookahead LF left by a word.
            loop {
                c = cursor.signed_byte(data);
                if c > 32 {
                    break;
                }
                if c == 0 {
                    cursor.set_offset(None);
                    return self.current_token.clone();
                }
                if c == 10 {
                    self.current_line = (self.current_line.wrapping_add(1) as i32) as i64;
                    has_new_lines = true;
                }
                data += 1;
            }
            if has_new_lines && !allow_line_breaks {
                cursor.set_offset(Some(data));
                return self.current_token.clone();
            }
            if c == 47 && cursor.signed_byte(data + 1) == 47 {
                data += 2;
                loop {
                    c = cursor.signed_byte(data);
                    if c == 0 || c == 10 {
                        break;
                    }
                    data += 1;
                }
            } else if c == 47 && cursor.signed_byte(data + 1) == 42 {
                data += 2;
                while cursor.signed_byte(data) != 0
                    && (cursor.signed_byte(data) != 42 || cursor.signed_byte(data + 1) != 47)
                {
                    data += 1;
                }
                if cursor.signed_byte(data) != 0 {
                    data += 2;
                }
            } else {
                break;
            }
        }
        if c == 34 {
            data += 1;
            loop {
                c = cursor.signed_byte(data);
                data += 1;
                if c == 34 || c == 0 {
                    // C writes its terminator out of bounds at length 1024.
                    // Reject at that write, preserving the prefix and
                    // uncommitted caller cursor.
                    if self.current_token.len() == MAX_TOKEN_CHARS {
                        panic!("COM_Parse quoted token terminator exceeds 1024-byte storage");
                    }
                    // C advances past NUL on an unterminated quote. Retain
                    // its partial token, but represent exhaustion without
                    // exposing that unsafe read.
                    if c == 0 {
                        cursor.set_offset(None);
                    } else {
                        cursor.set_offset(Some(data));
                    }
                    return self.current_token.clone();
                }
                if self.current_token.len() < MAX_TOKEN_CHARS {
                    self.current_token.push(cursor.char_at_index(data - 1));
                }
            }
        }
        loop {
            if self.current_token.len() < MAX_TOKEN_CHARS {
                self.current_token.push(cursor.char_at_index(data));
            }
            data += 1;
            c = cursor.signed_byte(data);
            if c == 10 {
                self.current_line = (self.current_line.wrapping_add(1) as i32) as i64;
            }
            if c <= 32 {
                break;
            }
        }
        if self.current_token.len() == MAX_TOKEN_CHARS {
            self.current_token = String::new();
        }
        cursor.set_offset(Some(data));
        self.current_token.clone()
    }
}

fn panic_common_error_drop(token: &str, expected: &str) -> ! {
    std::panic::panic_any(CommonError::new(
        CommonErrorCode::Drop,
        &format!("MatchToken: {token} != {expected}"),
    ))
}

fn panic_common_error_fatal_bigbuffer() -> ! {
    std::panic::panic_any(CommonError::new(
        CommonErrorCode::Fatal,
        "Com_sprintf: overflowed bigbuffer",
    ))
}

#[path = "compstate_goldens.rs"]
mod compstate_goldens;

#[cfg(test)]
mod compstate_tests {
    use super::*;

    fn quote(text: &str) -> String {
        let escaped = text
            .replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('\n', "\\n")
            .replace('\r', "\\r")
            .replace('\t', "\\t");
        format!("\"{escaped}\"")
    }

    fn panic_render<F: FnOnce()>(f: F) -> String {
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
            Ok(_) => "none".to_string(),
            Err(payload) => {
                if let Some(error) = payload.downcast_ref::<CommonError>() {
                    format!("CommonError|{}:{}", error.code.name(), error.message)
                } else if let Some(text) = payload.downcast_ref::<&str>() {
                    format!("RangeError:{text}")
                } else if let Some(text) = payload.downcast_ref::<String>() {
                    format!("RangeError:{text}")
                } else {
                    "panic".to_string()
                }
            }
        }
    }

    fn state_with_cursor(source: &str) -> (CommonParseState, CommonParseCursor) {
        let mut state = CommonParseState::new();
        state.begin_session("world", &mut |_| {});
        let cursor = CommonParseCursor::new(source);
        (state, cursor)
    }

    fn offset_str(cursor: &CommonParseCursor) -> String {
        cursor
            .offset()
            .map(|offset| offset.to_string())
            .unwrap_or_else(|| "null".to_string())
    }

    fn trace_parse(source: &str, calls: usize, allow_line_breaks: bool) -> String {
        let (mut state, mut cursor) = state_with_cursor(source);
        let mut steps = Vec::new();
        for _ in 0..calls {
            let token = state.parse(&mut cursor, allow_line_breaks);
            steps.push(format!(
                "{}@line={}|off={}",
                quote(&token),
                state.line(),
                offset_str(&cursor)
            ));
        }
        steps.join("|")
    }

    fn run_case(case: &compstate_goldens::CompStateCase) -> Vec<(String, String)> {
        let mut obs: Vec<(String, String)> = Vec::new();
        match case.name {
            "parse-basic" => {
                obs.push(("trace".to_string(), trace_parse("one two\nthree", 4, true)))
            }
            "parse-quoted" => {
                obs.push(("trace".to_string(), trace_parse("( \"a b\" x )", 4, true)))
            }
            "parse-comments" => obs.push((
                "trace".to_string(),
                trace_parse("a //x\nb /* y */ c", 4, true),
            )),
            "parse-nobreak" => obs.push(("trace".to_string(), trace_parse("a\nb", 3, false))),
            "parse-nul" => obs.push(("trace".to_string(), trace_parse("a\0b", 2, true))),
            "parse-long" => {
                obs.push(("trace".to_string(), trace_parse(&"a".repeat(1024), 1, true)))
            }
            "parse-max" => obs.push(("trace".to_string(), trace_parse(&"a".repeat(1023), 1, true))),
            "parse-quote-cap" => {
                obs.push((
                    "error".to_string(),
                    panic_render(|| {
                        trace_parse(&format!("\"{}\"", "a".repeat(1024)), 1, true);
                    }),
                ));
            }
            "match-fail" => {
                obs.push((
                    "error".to_string(),
                    panic_render(|| {
                        let (mut state, mut cursor) = state_with_cursor("b");
                        state.match_token(&mut cursor, "a");
                    }),
                ));
            }
            "braced" => {
                let (mut state, mut cursor) = state_with_cursor("{ a { b } c } d");
                state.skip_braced_section(&mut cursor);
                let at = offset_str(&cursor);
                let next = state.parse(&mut cursor, true);
                obs.push(("trace".to_string(), format!("{at}|{next}")));
            }
            "matrix" => {
                let (mut state, mut cursor) = state_with_cursor("( 1 2.5 x ) ( 0 )");
                let mut matrix = [0f32; 4];
                state.parse_1d_matrix(&mut cursor, 3, &mut matrix, 0);
                let one = matrix
                    .iter()
                    .map(|v| {
                        let s = format!("{v}");
                        s
                    })
                    .collect::<Vec<_>>()
                    .join(",");
                state.parse_1d_matrix(&mut cursor, 1, &mut matrix, 0);
                let two = matrix
                    .iter()
                    .map(|v| format!("{v}"))
                    .collect::<Vec<_>>()
                    .join(",");
                obs.push((
                    "trace".to_string(),
                    format!("{one}|{two}|{}", offset_str(&cursor)),
                ));
            }
            "matrix-2d" => {
                let (mut state, mut cursor) = state_with_cursor("( ( 1 2 ) ( 3 4 ) )");
                let mut matrix = [0f32; 6];
                state.parse_2d_matrix(&mut cursor, 2, 2, &mut matrix, 0);
                obs.push((
                    "trace".to_string(),
                    matrix
                        .iter()
                        .map(|v| format!("{v}"))
                        .collect::<Vec<_>>()
                        .join(","),
                ));
            }
            "matrix-bounds" => {
                obs.push((
                    "error".to_string(),
                    panic_render(|| {
                        let (mut state, mut cursor) = state_with_cursor("( 1 2 3 )");
                        let mut matrix = [0f32; 2];
                        state.parse_1d_matrix(&mut cursor, 3, &mut matrix, 0);
                    }),
                ));
            }
            "diagnostics" => {
                let mut printed = String::new();
                let (mut state, mut cursor) = state_with_cursor("a b");
                state.parse(&mut cursor, true);
                state.parse_error("bad thing", &mut |text| printed.push_str(text));
                state.parse_warning("careful", &mut |text| printed.push_str(text));
                obs.push(("printed".to_string(), printed));
            }
            "begin-overflow" => {
                obs.push((
                    "error".to_string(),
                    panic_render(|| {
                        let mut state = CommonParseState::new();
                        state.begin_session(&"x".repeat(32000), &mut |_| {});
                    }),
                ));
            }
            "begin-warning" => {
                let mut printed = String::new();
                let mut state = CommonParseState::new();
                let name = "y".repeat(2000);
                state.begin_session(&name, &mut |text| printed.push_str(text));
                let name_len = state.current_name.chars().count();
                obs.push(("printed".to_string(), printed));
                obs.push(("name-len".to_string(), name_len.to_string()));
            }
            "overwrite" => {
                let mut state = CommonParseState::new();
                state.overwrite_token("hi");
                let a = state.token().to_string();
                let b = panic_render(|| state.overwrite_token(&"z".repeat(1024)));
                let c = panic_render(|| state.overwrite_token("abĀ"));
                obs.push(("trace".to_string(), format!("{a}|{b}|{c}")));
            }
            "skip-rest" => {
                let (mut state, mut cursor) = state_with_cursor("a b\nc");
                state.parse(&mut cursor, true);
                state.skip_rest_of_line(&mut cursor);
                let rendered = format!(
                    "{}|{}|{}",
                    offset_str(&cursor),
                    state.line(),
                    state.parse(&mut cursor, true)
                );
                obs.push(("trace".to_string(), rendered));
                obs.push((
                    "error".to_string(),
                    panic_render(|| {
                        let (mut state, mut cursor) = state_with_cursor("a");
                        cursor.set_offset(None);
                        state.skip_rest_of_line(&mut cursor);
                    }),
                ));
            }
            _ => {}
        }
        obs
    }

    #[test]
    fn compstate_goldens() {
        for &case in compstate_goldens::COMPSTATE_CASES {
            let expected: Vec<(String, String)> = case
                .obs
                .iter()
                .map(|obs| (obs.key.to_string(), obs.value.to_string()))
                .collect();
            assert_eq!(run_case(case), expected, "compstate case {}", case.name);
        }
    }
}
