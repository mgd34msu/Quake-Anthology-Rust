// SPDX-License-Identifier: GPL-2.0-or-later
//! Legacy donor token parsers and COM text compression.
//! Port of `src/core/common-parse.ts`: the `parseQ1Token`/`parseQ2Token`
//! donor parsers (Q1 `common.c` and Q2 `q_shared.c`),
//! `CommonParseCursor`/`compressCommonText` (`COM_Compress`), the
//! line/column `Tokenizer` with `parseEntities`, and `CommonParseState`.
//! Checkpoint capture/restore (`ParserSaveState`) is driven from the
//! persistence layer via `SaveReader`.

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
        for (index, expected) in (self.offset..).zip(prefix.chars()) {
            if self.source.get(index) != Some(&expected) {
                return false;
            }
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
