// SPDX-License-Identifier: GPL-2.0-or-later
//! Lexical parser translated from Quake III Arena
//! `botlib/l_script.c`. Port of `content/legacy-script/lexer.ts`.
//!
//! Two sources are supported, like the TypeScript class: an
//! in-memory text (diagnostic state retained in the lexer
//! itself) and a `SourceScriptStorage` block (diagnostic state
//! read from and written back to the storage allocation).
//!
//! `fail` in TypeScript throws a recorded `ScriptLanguageError`;
//! here it returns the error value through `Result` so callers
//! observe the same behavior. `expect*` helpers swallow source
//! failures exactly like `readExpectedInto` does.

use std::collections::HashMap;

use quake_persistence::save_value::SaveReader;

use crate::behavior::library::memory::BotMemoryRestore;
use crate::legacy_script::memory::{ScriptMemory, SourceScriptStorage, SOURCE_SCRIPT_BYTES};
use crate::legacy_script::token_memory::{
    ScriptToken, ScriptTokenRecord, SourceTokenContext, SourceTokenMemory,
};

pub const DEFAULT_SCRIPT_TOKEN_LIMIT: usize = 1024;

pub const TOKEN_PRIMITIVE: i32 = 0;
pub const TOKEN_STRING: i32 = 1;
pub const TOKEN_LITERAL: i32 = 2;
pub const TOKEN_NUMBER: i32 = 3;
pub const TOKEN_NAME: i32 = 4;
pub const TOKEN_PUNCTUATION: i32 = 5;

pub fn script_token_type_name(token_type: i32) -> &'static str {
    match token_type {
        TOKEN_STRING => "string",
        TOKEN_LITERAL => "literal",
        TOKEN_NUMBER => "number",
        TOKEN_NAME => "name",
        TOKEN_PUNCTUATION => "punctuation",
        _ => "",
    }
}

pub const NUMBER_DECIMAL: i32 = 0x0008;
pub const NUMBER_HEX: i32 = 0x0100;
pub const NUMBER_OCTAL: i32 = 0x0200;
pub const NUMBER_BINARY: i32 = 0x0400;
pub const NUMBER_FLOAT: i32 = 0x0800;
pub const NUMBER_INTEGER: i32 = 0x1000;
pub const NUMBER_LONG: i32 = 0x2000;
pub const NUMBER_UNSIGNED: i32 = 0x4000;

pub fn script_number_subtype_name(subtype: i32) -> Result<String, String> {
    let mut name: Option<String> = None;
    if subtype & NUMBER_DECIMAL != 0 {
        name = Some("decimal".to_string());
    }
    if subtype & NUMBER_HEX != 0 {
        name = Some("hex".to_string());
    }
    if subtype & NUMBER_OCTAL != 0 {
        name = Some("octal".to_string());
    }
    if subtype & NUMBER_BINARY != 0 {
        name = Some("binary".to_string());
    }
    let mut name = name.ok_or_else(|| {
        "expected numeric subtype diagnostic reads an uninitialized source string".to_string()
    })?;
    if subtype & NUMBER_LONG != 0 {
        name += " long";
    }
    if subtype & NUMBER_UNSIGNED != 0 {
        name += " unsigned";
    }
    if subtype & NUMBER_FLOAT != 0 {
        name += " float";
    }
    if subtype & NUMBER_INTEGER != 0 {
        name += " integer";
    }
    Ok(name)
}

fn strip_quotes(text: &str, quote: char) -> Result<String, String> {
    let zero = text.find('\0');
    let mut value = match zero {
        Some(index) => &text[..index],
        None => text,
    };
    if value.starts_with(quote) {
        value = &value[quote.len_utf8()..];
    }
    if value.is_empty() {
        return Err("StripQuotes reads before the source string allocation".to_string());
    }
    if value.ends_with(quote) {
        value = &value[..value.len() - quote.len_utf8()];
    }
    Ok(value.to_string())
}

pub fn strip_double_quotes(text: &str) -> Result<String, String> {
    strip_quotes(text, '"')
}

pub fn strip_single_quotes(text: &str) -> Result<String, String> {
    strip_quotes(text, '\'')
}

pub const LEXER_NONE: i32 = 0;
pub const LEXER_NO_ERRORS: i32 = 0x0001;
pub const LEXER_NO_WARNINGS: i32 = 0x0002;
pub const LEXER_NO_STRING_CONCATENATION: i32 = 0x0004;
pub const LEXER_NO_STRING_ESCAPES: i32 = 0x0008;
pub const LEXER_PRIMITIVE: i32 = 0x0010;
pub const LEXER_NO_BINARY_NUMBERS: i32 = 0x0020;
pub const LEXER_NO_NUMBER_VALUES: i32 = 0x0040;

/// Punctuation subtype values, port of the `Punctuation` enum in
/// `lexer.ts` (in order, after `ScriptTokenType.Punctuation`).
pub const PUNCT_RIGHT_SHIFT_ASSIGN: i32 = 1;
pub const PUNCT_LEFT_SHIFT_ASSIGN: i32 = 2;
pub const PUNCT_PARAMETERS: i32 = 3;
pub const PUNCT_PREPROCESSOR_MERGE: i32 = 4;
pub const PUNCT_LOGICAL_AND: i32 = 5;
pub const PUNCT_LOGICAL_OR: i32 = 6;
pub const PUNCT_GREATER_OR_EQUAL: i32 = 7;
pub const PUNCT_LESS_OR_EQUAL: i32 = 8;
pub const PUNCT_EQUAL: i32 = 9;
pub const PUNCT_NOT_EQUAL: i32 = 10;
pub const PUNCT_MULTIPLY_ASSIGN: i32 = 11;
pub const PUNCT_DIVIDE_ASSIGN: i32 = 12;
pub const PUNCT_MODULO_ASSIGN: i32 = 13;
pub const PUNCT_ADD_ASSIGN: i32 = 14;
pub const PUNCT_SUBTRACT_ASSIGN: i32 = 15;
pub const PUNCT_INCREMENT: i32 = 16;
pub const PUNCT_DECREMENT: i32 = 17;
pub const PUNCT_BINARY_AND_ASSIGN: i32 = 18;
pub const PUNCT_BINARY_OR_ASSIGN: i32 = 19;
pub const PUNCT_BINARY_XOR_ASSIGN: i32 = 20;
pub const PUNCT_RIGHT_SHIFT: i32 = 21;
pub const PUNCT_LEFT_SHIFT: i32 = 22;
pub const PUNCT_POINTER_REFERENCE: i32 = 23;
pub const PUNCT_SCOPE: i32 = 24;
pub const PUNCT_POINTER_TO_MEMBER: i32 = 25;
pub const PUNCT_MULTIPLY: i32 = 26;
pub const PUNCT_DIVIDE: i32 = 27;
pub const PUNCT_MODULO: i32 = 28;
pub const PUNCT_ADD: i32 = 29;
pub const PUNCT_SUBTRACT: i32 = 30;
pub const PUNCT_ASSIGN: i32 = 31;
pub const PUNCT_BINARY_AND: i32 = 32;
pub const PUNCT_BINARY_OR: i32 = 33;
pub const PUNCT_BINARY_XOR: i32 = 34;
pub const PUNCT_BINARY_NOT: i32 = 35;
pub const PUNCT_LOGICAL_NOT: i32 = 36;
pub const PUNCT_GREATER: i32 = 37;
pub const PUNCT_LESS: i32 = 38;
pub const PUNCT_REFERENCE: i32 = 39;
pub const PUNCT_COMMA: i32 = 40;
pub const PUNCT_SEMICOLON: i32 = 41;
pub const PUNCT_COLON: i32 = 42;
pub const PUNCT_QUESTION: i32 = 43;
pub const PUNCT_PARENTHESIS_OPEN: i32 = 44;
pub const PUNCT_PARENTHESIS_CLOSE: i32 = 45;
pub const PUNCT_BRACE_OPEN: i32 = 46;
pub const PUNCT_BRACE_CLOSE: i32 = 47;
pub const PUNCT_BRACKET_OPEN: i32 = 48;
pub const PUNCT_BRACKET_CLOSE: i32 = 49;
pub const PUNCT_BACKSLASH: i32 = 50;
pub const PUNCT_PREPROCESSOR: i32 = 51;
pub const PUNCT_DOLLAR: i32 = 52;

#[derive(Clone, Debug, PartialEq)]
pub struct ScriptDiagnostic {
    pub severity: String,
    pub message: String,
    pub path: String,
    pub line: i32,
    pub column: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ScriptLanguageError {
    pub diagnostic: ScriptDiagnostic,
    pub diagnostics: Vec<ScriptDiagnostic>,
}

impl std::fmt::Display for ScriptLanguageError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "{}:{}:{}: {}",
            self.diagnostic.path,
            self.diagnostic.line,
            self.diagnostic.column,
            self.diagnostic.message
        )
    }
}

/// Source location, port of `SourceLocation` in `lexer.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct SourceLocation {
    pub path: String,
    pub line: i32,
    pub column: i32,
}

impl SourceLocation {
    pub fn new(path: &str, line: i32, column: i32) -> Self {
        SourceLocation {
            path: path.to_string(),
            line,
            column,
        }
    }
}

pub fn source_location(path: &str, line: i32, column: i32) -> SourceLocation {
    SourceLocation::new(path, line, column)
}

impl ScriptDiagnostic {
    pub fn location(&self) -> SourceLocation {
        SourceLocation {
            path: self.path.clone(),
            line: self.line,
            column: self.column,
        }
    }
}

/// Double-quoted string token view, port of `StringToken` in
/// `lexer.ts` (`TokenBase` plus `"string"` contents).
#[derive(Clone, Debug, PartialEq)]
pub struct StringToken {
    pub text: String,
    pub value: String,
    pub length: usize,
    pub location: SourceLocation,
    pub leading_whitespace: String,
    pub lines_crossed: i32,
}

/// Single-quoted literal token, port of `LiteralToken` in
/// `lexer.ts`. The storage behavior lives in the
/// `ScriptToken::Literal` variant of `token_memory`; this alias
/// names it without duplicating its fields. `TokenBase`'s
/// `location`/`leading_whitespace`/`lines_crossed` are carried by
/// `ScriptTokenRecord` and `SourceTokenContext` instead.
pub type LiteralToken = ScriptToken;

/// Number token, port of `NumberToken` in `lexer.ts`. The storage
/// behavior lives in the `ScriptToken::Number` variant of
/// `token_memory`; this alias names it without duplicating its
/// fields.
pub type NumberToken = ScriptToken;

/// Name token, port of `NameToken` in `lexer.ts`. The storage
/// behavior lives in the `ScriptToken::Name` variant of
/// `token_memory`; this alias names it without duplicating its
/// fields.
pub type NameToken = ScriptToken;

/// Punctuation token, port of `PunctuationToken` in `lexer.ts`.
/// The storage behavior lives in the `ScriptToken::Punctuation`
/// variant of `token_memory`; this alias names it without
/// duplicating its fields.
pub type PunctuationToken = ScriptToken;

/// Primitive token, port of `PrimitiveToken` in `lexer.ts`. The
/// storage behavior lives in the `ScriptToken::Primitive`
/// variant of `token_memory`; this alias names it without
/// duplicating its fields.
pub type PrimitiveToken = ScriptToken;

/// `ScriptLexerOptions` from `lexer.ts`. `flags` defaults to
/// `LexerFlag.None` and `max_token_length` to
/// `DEFAULT_SCRIPT_TOKEN_LIMIT` (validated to be at least 4 by
/// the constructors, like the TypeScript `RangeError`). The
/// `report` callback stays staged out (diagnostics accumulate
/// in `reported`), and `memory` is only consumed by the text
/// constructor below, mirroring the TypeScript allocation for
/// string sources with storage.
pub struct ScriptLexerOptions<'a> {
    pub flags: Option<i32>,
    pub max_token_length: Option<usize>,
    pub memory: Option<&'a mut dyn ScriptMemory>,
}

impl<'a> ScriptLexerOptions<'a> {
    pub fn new() -> Self {
        ScriptLexerOptions {
            flags: None,
            max_token_length: None,
            memory: None,
        }
    }

    pub fn flags_or_default(&self) -> i32 {
        self.flags.unwrap_or(LEXER_NONE)
    }

    pub fn max_token_length_or_default(&self) -> usize {
        self.max_token_length.unwrap_or(DEFAULT_SCRIPT_TOKEN_LIMIT)
    }
}

impl<'a> Default for ScriptLexerOptions<'a> {
    fn default() -> Self {
        ScriptLexerOptions::new()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ScriptPunctuation {
    pub text: String,
    pub punctuation: i32,
}

pub fn default_punctuations() -> Vec<ScriptPunctuation> {
    const SPEC: &[(&str, i32)] = &[
        (">>=", PUNCT_RIGHT_SHIFT_ASSIGN),
        ("<<=", PUNCT_LEFT_SHIFT_ASSIGN),
        ("...", PUNCT_PARAMETERS),
        ("##", PUNCT_PREPROCESSOR_MERGE),
        ("&&", PUNCT_LOGICAL_AND),
        ("||", PUNCT_LOGICAL_OR),
        (">=", PUNCT_GREATER_OR_EQUAL),
        ("<=", PUNCT_LESS_OR_EQUAL),
        ("==", PUNCT_EQUAL),
        ("!=", PUNCT_NOT_EQUAL),
        ("*=", PUNCT_MULTIPLY_ASSIGN),
        ("/=", PUNCT_DIVIDE_ASSIGN),
        ("%=", PUNCT_MODULO_ASSIGN),
        ("+=", PUNCT_ADD_ASSIGN),
        ("-=", PUNCT_SUBTRACT_ASSIGN),
        ("++", PUNCT_INCREMENT),
        ("--", PUNCT_DECREMENT),
        ("&=", PUNCT_BINARY_AND_ASSIGN),
        ("|=", PUNCT_BINARY_OR_ASSIGN),
        ("^=", PUNCT_BINARY_XOR_ASSIGN),
        (">>", PUNCT_RIGHT_SHIFT),
        ("<<", PUNCT_LEFT_SHIFT),
        ("->", PUNCT_POINTER_REFERENCE),
        ("::", PUNCT_SCOPE),
        (".*", PUNCT_POINTER_TO_MEMBER),
        ("*", PUNCT_MULTIPLY),
        ("/", PUNCT_DIVIDE),
        ("%", PUNCT_MODULO),
        ("+", PUNCT_ADD),
        ("-", PUNCT_SUBTRACT),
        ("=", PUNCT_ASSIGN),
        ("&", PUNCT_BINARY_AND),
        ("|", PUNCT_BINARY_OR),
        ("^", PUNCT_BINARY_XOR),
        ("~", PUNCT_BINARY_NOT),
        ("!", PUNCT_LOGICAL_NOT),
        (">", PUNCT_GREATER),
        ("<", PUNCT_LESS),
        (".", PUNCT_REFERENCE),
        (",", PUNCT_COMMA),
        (";", PUNCT_SEMICOLON),
        (":", PUNCT_COLON),
        ("?", PUNCT_QUESTION),
        ("(", PUNCT_PARENTHESIS_OPEN),
        (")", PUNCT_PARENTHESIS_CLOSE),
        ("{", PUNCT_BRACE_OPEN),
        ("}", PUNCT_BRACE_CLOSE),
        ("[", PUNCT_BRACKET_OPEN),
        ("]", PUNCT_BRACKET_CLOSE),
        ("\\", PUNCT_BACKSLASH),
        ("#", PUNCT_PREPROCESSOR),
        ("$", PUNCT_DOLLAR),
    ];
    SPEC.iter()
        .map(|(text, punctuation)| ScriptPunctuation {
            text: text.to_string(),
            punctuation: *punctuation,
        })
        .collect()
}

fn simple_escape(character: u8) -> Option<u8> {
    match character {
        b'\\' => Some(b'\\'),
        b'n' => Some(b'\n'),
        b'r' => Some(b'\r'),
        b't' => Some(b'\t'),
        b'v' => Some(11),
        b'b' => Some(8),
        b'f' => Some(12),
        b'a' => Some(7),
        b'\'' => Some(b'\''),
        b'"' => Some(b'"'),
        b'?' => Some(b'?'),
        _ => None,
    }
}

fn is_digit(character: Option<u8>) -> bool {
    matches!(character, Some(byte) if byte.is_ascii_digit())
}

fn is_name_start(character: Option<u8>) -> bool {
    matches!(character, Some(byte) if byte.is_ascii_alphabetic() || byte == b'_')
}

fn is_name_character(character: Option<u8>) -> bool {
    is_name_start(character) || is_digit(character)
}

fn is_source_number_hex_digit(character: Option<u8>) -> bool {
    matches!(character, Some(byte) if byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte) || byte == b'A')
}

fn is_source_escape_hex_digit(character: Option<u8>) -> bool {
    // Port of the TypeScript predicate, which accepts every ASCII
    // letter (not only `a-f`/`A-F`): digit or `a-z` or `A-Z`.
    matches!(character, Some(byte) if byte.is_ascii_digit() || byte.is_ascii_alphabetic())
}

fn has_flag(flags: i32, flag: i32) -> bool {
    flags & flag != 0
}

pub(crate) fn question<T>(
    result: Result<T, quake_persistence::save_value::SaveFormatError>,
) -> Result<T, String> {
    result.map_err(|e| e.to_string())
}

enum LexerSource<'a> {
    Text(String),
    Storage(SourceScriptStorage<'a>),
}

pub struct ScriptLexer<'a> {
    source: LexerSource<'a>,
    diagnostic_path: String,
    diagnostic_flags: i32,
    max_token_length: usize,
    reported: Vec<ScriptDiagnostic>,
    source_failures: Vec<ScriptLanguageError>,
    diagnostic_offset: u32,
    diagnostic_line: i32,
    diagnostic_last_offset: u32,
    diagnostic_last_line: i32,
    diagnostic_whitespace_start: u32,
    diagnostic_whitespace_end: u32,
    column: i32,
    diagnostic_token_available: bool,
    diagnostic_token: SourceTokenMemory,
    output: SourceTokenMemory,
    token_context: SourceTokenContext,
    punctuations: Vec<ScriptPunctuation>,
    heads: [i32; 256],
    links: Vec<(ScriptPunctuation, i32)>,
    diagnostics_held: Vec<ScriptDiagnostic>,
}

impl<'a> ScriptLexer<'a> {
    pub fn new_text(
        text: &str,
        path: &str,
        flags: i32,
        max_token_length: usize,
    ) -> Result<ScriptLexer<'a>, String> {
        if max_token_length < 4 {
            return Err("maxTokenLength must be an integer of at least 4".to_string());
        }
        let (heads, links) =
            punctuation_table(&default_punctuations()).expect("default punctuation table");
        Ok(ScriptLexer {
            source: LexerSource::Text(text.to_string()),
            diagnostic_path: path.to_string(),
            diagnostic_flags: flags,
            max_token_length,
            reported: Vec::new(),
            source_failures: Vec::new(),
            diagnostic_offset: 0,
            diagnostic_line: 1,
            diagnostic_last_offset: 0,
            diagnostic_last_line: 1,
            diagnostic_whitespace_start: 0,
            diagnostic_whitespace_end: 0,
            column: 1,
            diagnostic_token_available: false,
            diagnostic_token: SourceTokenMemory::new_zero(),
            output: SourceTokenMemory::new_zero(),
            token_context: SourceTokenContext {
                path: path.to_string(),
                column: 1,
                leading_whitespace: String::new(),
            },
            punctuations: default_punctuations(),
            heads,
            links,
            diagnostics_held: Vec::new(),
        })
    }

    pub fn new_storage(
        storage: SourceScriptStorage<'a>,
        path: &str,
        flags: Option<i32>,
        max_token_length: usize,
    ) -> Result<ScriptLexer<'a>, String> {
        if max_token_length < 4 {
            return Err("maxTokenLength must be an integer of at least 4".to_string());
        }
        let mut lexer = ScriptLexer {
            source: LexerSource::Storage(storage),
            diagnostic_path: path.to_string(),
            diagnostic_flags: flags.unwrap_or(0),
            max_token_length,
            reported: Vec::new(),
            source_failures: Vec::new(),
            diagnostic_offset: 0,
            diagnostic_line: 1,
            diagnostic_last_offset: 0,
            diagnostic_last_line: 1,
            diagnostic_whitespace_start: 0,
            diagnostic_whitespace_end: 0,
            column: 1,
            diagnostic_token_available: false,
            diagnostic_token: SourceTokenMemory::new_zero(),
            output: SourceTokenMemory::new_zero(),
            token_context: SourceTokenContext {
                path: path.to_string(),
                column: 1,
                leading_whitespace: String::new(),
            },
            punctuations: default_punctuations(),
            heads: [0; 256],
            links: Vec::new(),
            diagnostics_held: Vec::new(),
        };
        let (heads, links) =
            punctuation_table(&lexer.punctuations).expect("default punctuation table");
        lexer.heads = heads;
        lexer.links = links;
        if let Some(flags) = flags {
            lexer.set_script_flags(flags);
        }
        Ok(lexer)
    }

    /// Options form of the text constructor. Mirrors the
    /// TypeScript constructor: defaults fill `flags` and
    /// `max_token_length`, and a supplied `memory` allocates
    /// storage for the text before lexing (delegating to
    /// `new_storage` for the storage read path).
    pub fn new_text_with_options<'b>(
        text: &str,
        path: &str,
        mut options: ScriptLexerOptions<'b>,
    ) -> Result<ScriptLexer<'b>, String> {
        let max_token_length = options.max_token_length_or_default();
        if let Some(memory) = options.memory.take() {
            let flags = options.flags;
            let mut storage = allocate_script_source(text.len(), path, memory)?;
            storage.copy_text(text)?;
            return ScriptLexer::new_storage(storage, path, flags, max_token_length);
        }
        let flags = options.flags_or_default();
        ScriptLexer::new_text(text, path, flags, max_token_length)
    }

    /// Options form of the storage constructor. Storage sources
    /// are already allocated, so the options `memory` field is
    /// ignored here (as in the TypeScript constructor, where it
    /// only applies to string sources); `flags` and
    /// `max_token_length` resolve through the same defaults.
    pub fn new_storage_with_options(
        storage: SourceScriptStorage<'a>,
        path: &str,
        options: ScriptLexerOptions<'_>,
    ) -> Result<ScriptLexer<'a>, String> {
        let max_token_length = options.max_token_length_or_default();
        ScriptLexer::new_storage(storage, path, options.flags, max_token_length)
    }

    #[allow(dead_code)]
    fn is_storage(&self) -> bool {
        matches!(self.source, LexerSource::Storage(_))
    }

    /// Port of the `sourceStorage` getter: the storage allocation
    /// for storage sources, `None` for in-memory text sources.
    pub fn source_storage(&self) -> Option<&SourceScriptStorage<'a>> {
        match &self.source {
            LexerSource::Text(_) => None,
            LexerSource::Storage(storage) => Some(storage),
        }
    }

    fn path(&self) -> String {
        match &self.source {
            LexerSource::Text(_) => self.diagnostic_path.clone(),
            LexerSource::Storage(storage) => storage.path(),
        }
    }

    pub fn flags(&self) -> i32 {
        match &self.source {
            LexerSource::Text(_) => self.diagnostic_flags,
            LexerSource::Storage(storage) => storage.flags(),
        }
    }

    pub fn set_script_flags(&mut self, flags: i32) {
        match &mut self.source {
            LexerSource::Storage(storage) => storage.set_flags(flags),
            LexerSource::Text(_) => self.diagnostic_flags = flags,
        }
    }

    fn offset(&self) -> u32 {
        match &self.source {
            LexerSource::Text(_) => self.diagnostic_offset,
            LexerSource::Storage(storage) => storage.offset(),
        }
    }

    fn set_offset(&mut self, value: u32) {
        match &mut self.source {
            LexerSource::Text(_) => self.diagnostic_offset = value,
            LexerSource::Storage(storage) => storage.set_offset(value),
        }
    }

    fn line(&self) -> i32 {
        match &self.source {
            LexerSource::Text(_) => self.diagnostic_line,
            LexerSource::Storage(storage) => storage.line(),
        }
    }

    fn set_line(&mut self, value: i32) {
        match &mut self.source {
            LexerSource::Text(_) => self.diagnostic_line = value,
            LexerSource::Storage(storage) => storage.set_line(value),
        }
    }

    fn source_length(&self) -> u32 {
        match &self.source {
            LexerSource::Text(text) => text.len() as u32,
            LexerSource::Storage(storage) => storage.buffer().len() as u32,
        }
    }

    fn token_available(&self) -> bool {
        match &self.source {
            LexerSource::Text(_) => self.diagnostic_token_available,
            LexerSource::Storage(storage) => storage.token_available(),
        }
    }

    #[allow(dead_code)]
    fn top_byte(&self) -> Option<u8> {
        let offset = self.offset() as usize;
        if offset >= self.source_length() as usize {
            return None;
        }
        self.byte_at(offset)
    }

    fn byte_at(&self, offset: usize) -> Option<u8> {
        match &self.source {
            LexerSource::Text(text) => text.as_bytes().get(offset).copied(),
            LexerSource::Storage(storage) => storage.buffer().get(offset).copied(),
        }
    }

    fn peek(&self, ahead: usize) -> Option<u8> {
        self.byte_at(self.offset() as usize + ahead)
    }

    fn advance(&mut self, count: usize) {
        for _ in 0..count {
            if self.offset() >= self.source_length() {
                break;
            }
            let character = self.peek(0);
            self.set_offset(self.offset() + 1);
            if character == Some(b'\n') {
                self.set_line(self.line() + 1);
                self.column = 1;
            } else {
                self.column += 1;
            }
        }
    }

    fn at_end(&self) -> bool {
        self.offset() >= self.source_length() || self.peek(0) == Some(0)
    }

    fn source_starts_with(&self, text: &str) -> bool {
        let offset = self.offset() as usize;
        let bytes: Vec<u8> = match &self.source {
            LexerSource::Text(source) => source.as_bytes().to_vec(),
            LexerSource::Storage(storage) => storage.buffer(),
        };
        if offset + text.len() > bytes.len() {
            return false;
        }
        &bytes[offset..offset + text.len()] == text.as_bytes()
    }

    fn source_slice(&self, start: u32, end: u32) -> Result<String, String> {
        let bytes: Vec<u8> = match &self.source {
            LexerSource::Text(text) => text.as_bytes().to_vec(),
            LexerSource::Storage(storage) => storage.buffer(),
        };
        let mut text = String::new();
        for index in start..end {
            let byte = bytes
                .get(index as usize)
                .ok_or_else(|| "script token text is outside its allocation".to_string())?;
            text.push(*byte as char);
        }
        Ok(text)
    }

    fn current_diagnostic(&self) -> ScriptDiagnostic {
        ScriptDiagnostic {
            severity: "error".to_string(),
            message: String::new(),
            path: self.path(),
            line: self.line(),
            column: self.column,
        }
    }

    /// Port of the `currentLocation` getter.
    pub fn current_location(&self) -> SourceLocation {
        SourceLocation {
            path: self.path(),
            line: self.line(),
            column: self.column,
        }
    }

    pub fn error(&mut self, message: &str) {
        if has_flag(self.flags(), LEXER_NO_ERRORS) {
            return;
        }
        let location = self.current_diagnostic();
        let diagnostic = ScriptDiagnostic {
            message: message.to_string(),
            ..location
        };
        self.reported.push(diagnostic.clone());
        self.diagnostics_held.push(diagnostic);
    }

    fn warn(&mut self, message: &str) {
        if has_flag(self.flags(), LEXER_NO_WARNINGS) {
            return;
        }
        let location = self.current_diagnostic();
        let diagnostic = ScriptDiagnostic {
            severity: "warning".to_string(),
            message: message.to_string(),
            path: location.path,
            line: location.line,
            column: location.column,
        };
        self.reported.push(diagnostic.clone());
        self.diagnostics_held.push(diagnostic);
    }

    fn string_failure(&self, message: &str) -> ScriptLanguageError {
        ScriptLanguageError {
            diagnostic: ScriptDiagnostic {
                severity: "error".to_string(),
                message: message.to_string(),
                path: self.path(),
                line: self.line(),
                column: self.column,
            },
            diagnostics: self.reported.clone(),
        }
    }

    fn fail(&mut self, message: &str) -> ScriptLanguageError {
        let location = self.current_diagnostic();
        let diagnostic = ScriptDiagnostic {
            message: message.to_string(),
            ..location
        };
        if !has_flag(self.flags(), LEXER_NO_ERRORS) {
            self.reported.push(diagnostic.clone());
            self.diagnostics_held.push(diagnostic.clone());
        }
        let failure = ScriptLanguageError {
            diagnostic,
            diagnostics: self.reported.clone(),
        };
        self.source_failures.push(failure.clone());
        failure
    }

    pub fn is_source_failure(&self, error: &ScriptLanguageError) -> bool {
        self.source_failures.contains(error)
    }

    fn ensure_token_length(
        &mut self,
        start: u32,
        label: &str,
        reserved: usize,
    ) -> Result<(), ScriptLanguageError> {
        if self.offset() - start >= (self.max_token_length - reserved) as u32 {
            return Err(self.fail(&format!(
                "{} longer than MAX_TOKEN = {}",
                label, self.max_token_length
            )));
        }
        Ok(())
    }

    fn read_whitespace(&mut self) {
        while !self.at_end() {
            let code = self.peek(0);
            if let Some(byte) = code {
                if byte <= 32 || (128..=255).contains(&byte) {
                    self.advance(1);
                    continue;
                }
            }
            if self.source_starts_with("//") {
                self.advance(2);
                while !self.at_end() && self.peek(0) != Some(b'\n') {
                    self.advance(1);
                }
                continue;
            }
            if self.source_starts_with("/*") {
                self.advance(2);
                while !self.at_end() && !self.source_starts_with("*/") {
                    self.advance(1);
                }
                if self.source_starts_with("*/") {
                    self.advance(2);
                }
                continue;
            }
            return;
        }
    }

    fn read_punctuation(&self) -> Option<usize> {
        let character = self.peek(0)?;
        let head = self.heads[(character as usize) & 0xff];
        if head <= 0 {
            return None;
        }
        let mut pointer = head;
        while pointer != 0 {
            let link = self.links.get((pointer - 1) as usize)?;
            let spec = link.0.clone();
            if self.source_starts_with(&spec.text) {
                return Some((pointer - 1) as usize);
            }
            pointer = link.1;
        }
        None
    }

    /// Advance one char for `read_number` append.
    fn read_number_append(
        &mut self,
        start: u32,
        output: &mut SourceTokenMemory,
    ) -> Result<(), ScriptLanguageError> {
        let character = self.peek(0).ok_or_else(|| ScriptLanguageError {
            diagnostic: ScriptDiagnostic {
                severity: "error".to_string(),
                message: "source number character is missing".to_string(),
                path: self.path(),
                line: self.line(),
                column: self.column,
            },
            diagnostics: self.reported.clone(),
        })?;
        output.set_string_byte((self.offset() - start) as usize, character as u32);
        self.advance(1);
        Ok(())
    }

    fn number_values(&self, text: &str, flags: i32) -> (u32, f64) {
        if has_flag(flags, NUMBER_FLOAT) {
            let mut value = 0.0f64;
            let mut divisor: u32 = 0;
            let mut index = 0usize;
            let bytes = text.as_bytes();
            while index < bytes.len() {
                if bytes[index] == b'.' {
                    if divisor != 0 {
                        return (0, value);
                    }
                    divisor = 10;
                    index += 1;
                }
                let digit = (if index < bytes.len() {
                    bytes[index] as i32
                } else {
                    0
                }) - 48;
                if divisor != 0 {
                    value += digit as f64 / divisor as f64;
                    divisor = divisor.wrapping_mul(10);
                } else {
                    value = value * 10.0 + digit as f64;
                }
                index += 1;
            }
            let truncated = value.trunc();
            let wrapped = if (0.0..4294967296.0).contains(&truncated) {
                truncated as u32
            } else {
                let rest = truncated % 4294967296.0;
                if rest < 0.0 {
                    (rest + 4294967296.0) as u32
                } else {
                    rest as u32
                }
            };
            return (wrapped, value);
        }
        let (radix, mut index) = if has_flag(flags, NUMBER_HEX) {
            (16u32, 2usize)
        } else if has_flag(flags, NUMBER_OCTAL) {
            (8u32, 1usize)
        } else if has_flag(flags, NUMBER_BINARY) {
            (2u32, 2usize)
        } else {
            (10u32, 0usize)
        };
        let mut value: u32 = 0;
        let bytes = text.as_bytes();
        while index < bytes.len() {
            let code = bytes[index] as i32;
            let digit = if (97..=102).contains(&code) {
                code - 87
            } else if (65..=70).contains(&code) {
                code - 55
            } else {
                code - 48
            };
            value = value.wrapping_mul(radix).wrapping_add(digit as u32);
            index += 1;
        }
        (value, value as f64)
    }

    fn finish_escape_value(&mut self, value: u32, token_location: &ScriptDiagnostic) -> u32 {
        if value > 255 {
            self.set_offset(self.offset() - 1);
            self.column -= 1;
            let _ = token_location;
            self.warn("too large value in escape character");
            self.set_offset(self.offset() + 1);
            self.column += 1;
            return 255;
        }
        value
    }

    fn decimal_escape_value(
        &mut self,
        text: &str,
        token_location: &ScriptDiagnostic,
    ) -> Result<u32, ScriptLanguageError> {
        let mut value: u32 = 0;
        for character in text.chars() {
            value = value * 10 + (character as u32 - 48);
            if value > 2147483647 {
                return Err(self.fail("decimal escape exceeds the source signed-int range\n"));
            }
        }
        Ok(self.finish_escape_value(value, token_location))
    }

    fn source_escape_hex_value(
        &mut self,
        text: &str,
        token_location: &ScriptDiagnostic,
    ) -> Result<u32, ScriptLanguageError> {
        let mut value: u32 = 0;
        for character in text.chars() {
            let digit = if character.is_ascii_digit() {
                character as u32 - '0' as u32
            } else if character.is_ascii_uppercase() {
                character as u32 - 'A' as u32 + 10
            } else {
                character as u32 - 'a' as u32 + 10
            };
            value = value * 16 + digit;
            if value > 2147483647 {
                return Err(self.fail("hex escape exceeds the source signed-int range\n"));
            }
        }
        Ok(self.finish_escape_value(value, token_location))
    }

    fn read_escape(&mut self, token_location: &ScriptDiagnostic) -> u8 {
        self.advance(1);
        let character = self.peek(0);
        let Some(character) = character else {
            self.error("unknown escape char");
            return 0;
        };
        if let Some(escaped) = simple_escape(character) {
            self.advance(1);
            return escaped;
        }
        if character == b'x' {
            self.advance(1);
            let start = self.offset();
            while is_source_escape_hex_digit(self.peek(0)) {
                self.advance(1);
            }
            let text = self.source_slice(start, self.offset()).unwrap_or_default();
            let value = self
                .source_escape_hex_value(&text, token_location)
                .unwrap_or(0);
            return value as u8;
        }
        if is_digit(Some(character)) {
            let start = self.offset();
            while is_digit(self.peek(0)) {
                self.advance(1);
            }
            let text = self.source_slice(start, self.offset()).unwrap_or_default();
            let value = self
                .decimal_escape_value(&text, token_location)
                .unwrap_or(0);
            return value as u8;
        }
        self.error("unknown escape char");
        0
    }

    fn read_quoted(
        &mut self,
        quote: u8,
        token_location: &ScriptDiagnostic,
        leading_whitespace: &str,
        lines_crossed: i32,
        output: &mut SourceTokenMemory,
    ) -> Result<ScriptToken, ScriptLanguageError> {
        let mut value = String::new();
        output.set_type(if quote == b'"' { 1 } else { 2 });
        output.set_string_byte(0, quote as u32);
        self.advance(1);
        loop {
            if value.len() + 1 >= self.max_token_length - 2 {
                return Err(self.fail(&format!(
                    "string longer than MAX_TOKEN = {}",
                    self.max_token_length
                )));
            }
            let character = self.peek(0);
            if character.is_none() || character == Some(0) {
                output.set_string_byte(value.len() + 1, 0);
                return Err(self.fail("missing trailing quote"));
            }
            if character == Some(b'\n') {
                output.set_string_byte(value.len() + 1, 0);
                let nul = value.find('\0');
                let shown = match nul {
                    Some(index) => &value[..index],
                    None => &value,
                };
                return Err(self.fail(&format!(
                    "newline inside string {quote}{shown}",
                    quote = quote as char
                )));
            }
            let character = character.unwrap();
            if character == b'\\' && !has_flag(self.flags(), LEXER_NO_STRING_ESCAPES) {
                let escaped = self.read_escape(token_location);
                output.set_string_byte(value.len() + 1, escaped as u32);
                value.push(escaped as char);
                continue;
            }
            if character == quote {
                self.advance(1);
                if has_flag(self.flags(), LEXER_NO_STRING_CONCATENATION) {
                    break;
                }
                let saved_offset = self.offset();
                let saved_line = self.line();
                let saved_column = self.column;
                self.read_whitespace();
                if self.peek(0) == Some(quote) {
                    self.advance(1);
                    continue;
                }
                self.set_offset(saved_offset);
                self.set_line(saved_line);
                self.column = saved_column;
                break;
            }
            output.set_string_byte(value.len() + 1, character as u32);
            value.push(character as char);
            self.advance(1);
        }
        let text = format!("{}{}{}", quote as char, value, quote as char);
        output.set_string_byte(value.len() + 1, quote as u32);
        output.set_string_byte(value.len() + 2, 0);
        output.set_subtype(text.len() as i32);
        if quote == b'"' {
            Ok(ScriptToken::String {
                value: value.clone(),
                length: text.len(),
                text: text.clone(),
                kind: 1,
            })
        } else {
            Ok(ScriptToken::Literal {
                value,
                length: text.len(),
                text,
                kind: 2,
            })
        }
        .inspect(|_token| {
            let _ = (token_location, leading_whitespace, lines_crossed);
        })
    }

    fn read_name(
        &mut self,
        leading_whitespace: &str,
        lines_crossed: i32,
        output: &mut SourceTokenMemory,
    ) -> Result<ScriptToken, ScriptLanguageError> {
        let start = self.offset();
        output.set_type(4);
        while is_name_character(self.peek(0)) {
            let character = self.peek(0).ok_or_else(|| ScriptLanguageError {
                diagnostic: ScriptDiagnostic {
                    severity: "error".to_string(),
                    message: "source name character is missing".to_string(),
                    path: self.path(),
                    line: self.line(),
                    column: self.column,
                },
                diagnostics: self.reported.clone(),
            })?;
            output.set_string_byte((self.offset() - start) as usize, character as u32);
            self.advance(1);
            if self.offset() - start >= self.max_token_length as u32 {
                return Err(self.fail(&format!(
                    "name longer than MAX_TOKEN = {}",
                    self.max_token_length
                )));
            }
        }
        let value = self
            .source_slice(start, self.offset())
            .map_err(|message| self.string_failure(&message))?;
        output.set_string_byte(value.len(), 0);
        output.set_subtype(value.len() as i32);
        let _ = (leading_whitespace, lines_crossed);
        Ok(ScriptToken::Name {
            value: value.clone(),
            length: value.len(),
            text: value,
            kind: 4,
        })
    }

    fn read_number(
        &mut self,
        leading_whitespace: &str,
        lines_crossed: i32,
        output: &mut SourceTokenMemory,
    ) -> Result<ScriptToken, ScriptLanguageError> {
        let start = self.offset();
        let mut flags: i32 = 0;
        output.set_type(3);
        if self.peek(0) == Some(b'0') && (self.peek(1) == Some(b'x') || self.peek(1) == Some(b'X'))
        {
            self.read_number_append(start, output)?;
            self.read_number_append(start, output)?;
            while is_source_number_hex_digit(self.peek(0)) {
                self.read_number_append(start, output)?;
                self.ensure_token_length(start, "hexadecimal number", 0)?;
            }
            flags |= NUMBER_HEX;
            output.set_subtype(flags);
        } else if self.peek(0) == Some(b'0')
            && (self.peek(1) == Some(b'b') || self.peek(1) == Some(b'B'))
            && !has_flag(self.flags(), LEXER_NO_BINARY_NUMBERS)
        {
            self.read_number_append(start, output)?;
            self.read_number_append(start, output)?;
            while self.peek(0) == Some(b'0') || self.peek(0) == Some(b'1') {
                self.read_number_append(start, output)?;
                self.ensure_token_length(start, "binary number", 0)?;
            }
            flags |= NUMBER_BINARY;
            output.set_subtype(flags);
        } else {
            let mut octal = self.peek(0) == Some(b'0');
            let mut dots = 0;
            loop {
                let character = self.peek(0);
                if character == Some(b'.') {
                    dots += 1;
                } else if character == Some(b'8') || character == Some(b'9') {
                    octal = false;
                } else if !is_digit(character) {
                    break;
                }
                self.read_number_append(start, output)?;
                self.ensure_token_length(start, "number", 1)?;
            }
            if octal {
                flags |= NUMBER_OCTAL;
            } else {
                flags |= NUMBER_DECIMAL;
            }
            if dots > 0 {
                flags |= NUMBER_FLOAT;
            }
            output.set_subtype(flags);
        }
        let text_end = self.offset();
        for _ in 0..2 {
            let character = self.peek(0);
            if (character == Some(b'l') || character == Some(b'L')) && !has_flag(flags, NUMBER_LONG)
            {
                flags |= NUMBER_LONG;
                self.advance(1);
                output.set_subtype(flags);
            } else if (character == Some(b'u') || character == Some(b'U'))
                && !has_flag(flags, NUMBER_UNSIGNED)
                && !has_flag(flags, NUMBER_FLOAT)
            {
                flags |= NUMBER_UNSIGNED;
                self.advance(1);
                output.set_subtype(flags);
            }
        }
        if !has_flag(flags, NUMBER_FLOAT) {
            flags |= NUMBER_INTEGER;
        }
        let text = self
            .source_slice(start, text_end)
            .map_err(|message| self.string_failure(&message))?;
        output.set_string_byte(text.len(), 0);
        let (integer_value, float_value) = if has_flag(self.flags(), LEXER_NO_NUMBER_VALUES) {
            (0, 0.0)
        } else {
            self.number_values(&text, flags)
        };
        output.set_integer_value(integer_value);
        output.set_float_value(float_value);
        output.set_subtype(flags);
        let _ = (leading_whitespace, lines_crossed);
        Ok(ScriptToken::Number {
            flags,
            integer_value,
            float_value,
            text,
            kind: 3,
        })
    }

    fn read_literal_into(&mut self, output: &mut SourceTokenMemory) -> bool {
        let take = |lexer: &mut Self| -> u8 {
            if lexer.offset() == lexer.source_length() {
                return 0;
            }
            let character = lexer.peek(0).unwrap_or(0);
            lexer.advance(1);
            character
        };
        let peek_byte = |lexer: &Self| -> u8 {
            if lexer.offset() == lexer.source_length() {
                return 0;
            }
            lexer.peek(0).unwrap_or(0)
        };
        output.set_type(2);
        output.set_string_byte(0, take(self) as u32);
        if peek_byte(self) == 0 {
            self.error("end of file before trailing '");
            return false;
        }
        let token_location = self.current_diagnostic();
        let value = if peek_byte(self) == 92 {
            self.read_escape(&token_location)
        } else {
            take(self)
        };
        output.set_string_byte(1, value as u32);
        if peek_byte(self) != 39 {
            self.warn("too many characters in literal, ignored");
            while peek_byte(self) != 0 && peek_byte(self) != 39 && peek_byte(self) != 10 {
                take(self);
            }
            if peek_byte(self) == 39 {
                take(self);
            }
        }
        output.set_string_byte(2, take(self) as u32);
        output.set_string_byte(3, 0);
        output.set_subtype(if value < 128 {
            value as i32
        } else {
            value as i32 - 256
        });
        true
    }

    fn take_output(&mut self) -> SourceTokenMemory {
        std::mem::replace(&mut self.output, SourceTokenMemory::new_zero())
    }

    fn read_expected_self(&mut self) -> bool {
        let mut output = self.take_output();
        let ok = self.read_expected(&mut output);
        self.output = output;
        ok
    }

    fn read_expected(&mut self, output: &mut SourceTokenMemory) -> bool {
        match self.next_into(output) {
            Ok(Some(_)) => true,
            Ok(None) => false,
            Err(error) => {
                if self.is_source_failure(&error) {
                    false
                } else {
                    std::panic::panic_any(error);
                }
            }
        }
    }

    pub fn next_into(
        &mut self,
        output: &mut SourceTokenMemory,
    ) -> Result<Option<ScriptTokenRecord>, ScriptLanguageError> {
        let _ = &mut self.output;
        if self.token_available() {
            match &mut self.source {
                LexerSource::Storage(storage) => storage.set_token_available(false),
                LexerSource::Text(_) => self.diagnostic_token_available = false,
            }
            let retained = self.retained_snapshot();
            output.copy_from(&retained);
            let context = self.token_context.clone();
            return Ok(Some(output.read_record(context, None)));
        }
        match &mut self.source {
            LexerSource::Storage(storage) => storage.begin_token(),
            LexerSource::Text(_) => {
                self.diagnostic_last_offset = self.offset();
                self.diagnostic_last_line = self.line();
                self.diagnostic_whitespace_start = self.offset();
            }
        }
        output.clear();
        let pointer = SOURCE_SCRIPT_BYTES as u32 + self.offset();
        output.set_whitespace_start(pointer);
        let whitespace_start = self.offset();
        let line_before_whitespace = self.line();
        self.read_whitespace();
        if self.at_end() {
            return Ok(None);
        }
        match &mut self.source {
            LexerSource::Storage(storage) => storage.end_whitespace(),
            LexerSource::Text(_) => self.diagnostic_whitespace_end = self.offset(),
        }
        let end_pointer = SOURCE_SCRIPT_BYTES as u32 + self.offset();
        output.set_whitespace_end(end_pointer);
        output.set_line(self.line());
        output.set_lines_crossed(self.line() - line_before_whitespace);
        let leading_whitespace = self
            .source_slice(whitespace_start, self.offset())
            .unwrap_or_default();
        let lines_crossed = self.line() - line_before_whitespace;
        let token_location = self.current_diagnostic();
        let character = self.peek(0);
        let token = if character == Some(b'"') || character == Some(b'\'') {
            let quote = character.unwrap();
            self.read_quoted(
                quote,
                &token_location,
                &leading_whitespace,
                lines_crossed,
                output,
            )?
        } else if is_digit(character) || (character == Some(b'.') && is_digit(self.peek(1))) {
            self.read_number(&leading_whitespace, lines_crossed, output)?
        } else if has_flag(self.flags(), LEXER_PRIMITIVE) {
            let mut length = 0usize;
            loop {
                let character = self.peek(0);
                if character.is_none()
                    || character.unwrap() >= 128
                    || character.unwrap() <= b' '
                    || character == Some(b';')
                {
                    break;
                }
                let character = character.unwrap();
                if length >= self.max_token_length {
                    return Err(self.fail(&format!(
                        "primitive token longer than MAX_TOKEN = {}",
                        self.max_token_length
                    )));
                }
                output.set_string_byte(length, character as u32);
                length += 1;
                self.advance(1);
            }
            output.set_string_byte(length, 0);
            ScriptToken::Primitive {
                text: output.string(),
                kind: 0,
            }
        } else if is_name_start(character) {
            self.read_name(&leading_whitespace, lines_crossed, output)?
        } else {
            let spec_index = match self.read_punctuation() {
                Some(index) => index,
                None => return Err(self.fail("can't read token")),
            };
            let spec = self.links[spec_index].0.clone();
            output.write_string(&spec.text);
            self.advance(spec.text.len());
            output.set_type(5);
            output.set_subtype(spec.punctuation);
            ScriptToken::Punctuation {
                value: spec.text.clone(),
                punctuation: spec.punctuation,
                text: spec.text,
                kind: 5,
            }
        };
        let context = SourceTokenContext {
            path: self.path(),
            column: token_location.column,
            leading_whitespace: leading_whitespace.clone(),
        };
        let kind_length = match &token {
            ScriptToken::Name { length, .. }
            | ScriptToken::String { length, .. }
            | ScriptToken::Literal { length, .. } => Some(*length),
            _ => None,
        };
        let record = output.read_record(context.clone(), kind_length);
        if matches!(token, ScriptToken::Primitive { .. }) {
            return Ok(Some(record));
        }
        self.retain_token(output);
        self.token_context = context;
        Ok(Some(record))
    }

    fn retained_snapshot(&self) -> SourceTokenMemory {
        match &self.source {
            LexerSource::Text(_) => {
                let mut copy = SourceTokenMemory::new_zero();
                copy.copy_from(&self.diagnostic_token);
                copy
            }
            LexerSource::Storage(storage) => {
                let mut copy = SourceTokenMemory::new_zero();
                copy.copy_from(storage.token());
                copy
            }
        }
    }

    fn retain_token(&mut self, output: &SourceTokenMemory) {
        match &mut self.source {
            LexerSource::Text(_) => {
                self.diagnostic_token.copy_from(output);
            }
            LexerSource::Storage(storage) => {
                storage.token_mut().copy_from(output);
            }
        }
    }

    pub fn unread(&mut self, token: &ScriptToken) {
        self.retain_write(token);
        match &mut self.source {
            LexerSource::Storage(storage) => storage.set_token_available(true),
            LexerSource::Text(_) => self.diagnostic_token_available = true,
        }
    }

    fn retain_write(&mut self, token: &ScriptToken) {
        match &mut self.source {
            LexerSource::Text(_) => self.diagnostic_token.write_token(token),
            LexerSource::Storage(storage) => storage.token_mut().write_token(token),
        }
    }

    pub fn next(&mut self) -> Result<Option<ScriptTokenRecord>, ScriptLanguageError> {
        let mut output = SourceTokenMemory::new_zero();
        self.next_into(&mut output)
    }

    pub fn expect_token_string(&mut self, text: &str) -> bool {
        if !self.read_expected_self() {
            self.error(&format!("couldn't find expected {text}"));
            return false;
        }
        if self.output_string() != text {
            let found = self.output_string();
            self.error(&format!("expected {text}, found {found}"));
            return false;
        }
        true
    }

    fn output_string(&self) -> String {
        self.output.string()
    }

    pub fn expect_any_token(&mut self) -> bool {
        if self.read_expected_self() {
            return true;
        }
        self.error("couldn't read expected token");
        false
    }

    pub fn expect_token_type(
        &mut self,
        token_type: i32,
        subtype: i32,
        output: &mut SourceTokenMemory,
    ) -> bool {
        if !self.read_expected(output) {
            self.error("couldn't read expected token");
            return false;
        }
        if output.type_id() != token_type {
            let name = script_token_type_name(token_type);
            if name.is_empty() {
                std::panic::panic_any(
                    "PS_ExpectTokenType diagnostic reads an uninitialized source string"
                        .to_string(),
                );
            }
            self.error(&format!("expected a {name}, found {}", output.string()));
            return false;
        }
        if token_type == TOKEN_NUMBER && (output.subtype() & subtype) != subtype {
            let found = output.string();
            let subtype_name =
                script_number_subtype_name(subtype).expect("expected numeric subtype");
            self.error(&format!("expected {subtype_name}, found {found}"));
            return false;
        }
        if token_type == TOKEN_PUNCTUATION {
            if subtype < 0 {
                self.error("BUG: wrong punctuation subtype");
                return false;
            }
            if output.subtype() != subtype {
                std::panic::panic_any(
                    "PS_ExpectTokenType passes a punctuation struct to source %s".to_string(),
                );
            }
        }
        true
    }

    pub fn check_token_string(&mut self, text: &str) -> bool {
        if !self.read_expected_self() {
            return false;
        }
        let found = self.output_string();
        if found == text {
            return true;
        }
        self.rewind_checked_token();
        false
    }

    pub fn check_token_type(
        &mut self,
        token_type: i32,
        subtype: i32,
        output: &mut SourceTokenMemory,
    ) -> bool {
        if !self.read_expected_self() {
            return false;
        }
        if self.output.type_id() == token_type && (self.output.subtype() & subtype) == subtype {
            output.copy_from(&self.output);
            return true;
        }
        self.rewind_checked_token();
        false
    }

    fn rewind_checked_token(&mut self) {
        let last = match &self.source {
            LexerSource::Text(_) => self.diagnostic_last_offset,
            LexerSource::Storage(storage) => storage.last_offset(),
        };
        self.set_offset(last);
    }

    pub fn skip_until_string(&mut self, text: &str) -> bool {
        loop {
            if !self.read_expected_self() {
                return false;
            }
            if self.output_string() == text {
                return true;
            }
        }
    }

    pub fn script_skip_to(&mut self, text: &str) -> bool {
        loop {
            self.read_whitespace();
            if self.at_end() {
                return false;
            }
            if self.source_starts_with(text) {
                return true;
            }
            self.advance(1);
        }
    }

    pub fn read_signed_float(&mut self) -> f64 {
        self.expect_any_token();
        let mut sign = 1.0;
        if self.output_string() == "-" {
            sign = -1.0;
            let mut output = self.take_output();
            self.expect_token_type(TOKEN_NUMBER, 0, &mut output);
            self.output = output;
        } else if self.output.type_id() != TOKEN_NUMBER {
            let message = format!("expected float value, found {}\n", self.output_string());
            self.error(&message);
        }
        sign * self.output.float_value()
    }

    pub fn read_signed_int(&mut self) -> i32 {
        self.expect_any_token();
        let mut sign: i32 = 1;
        if self.output_string() == "-" {
            sign = -1;
            let mut output = self.take_output();
            self.expect_token_type(TOKEN_NUMBER, NUMBER_INTEGER, &mut output);
            self.output = output;
        } else if self.output.type_id() != TOKEN_NUMBER || self.output.subtype() == NUMBER_FLOAT {
            let message = format!("expected integer value, found {}\n", self.output_string());
            self.error(&message);
        }
        sign.wrapping_mul(self.output.integer_value() as i32)
    }

    pub fn read_literal(&mut self, output: &mut SourceTokenMemory) -> bool {
        self.read_literal_into(output)
    }

    pub fn reset(&mut self) {
        match &mut self.source {
            LexerSource::Storage(storage) => {
                storage.reset();
            }
            LexerSource::Text(_) => {
                self.diagnostic_offset = 0;
                self.diagnostic_line = 1;
                self.diagnostic_last_offset = 0;
                self.diagnostic_last_line = 1;
                self.diagnostic_whitespace_start = 0;
                self.diagnostic_whitespace_end = 0;
            }
        }
        self.column = 1;
        self.diagnostic_token_available = false;
        self.diagnostic_token.clear();
        self.reported.clear();
        self.diagnostics_held.clear();
    }

    pub fn dispose(&mut self) {
        if let LexerSource::Storage(storage) = &mut self.source {
            storage.dispose();
        }
    }

    pub fn next_whitespace_char(&mut self) -> i32 {
        match &mut self.source {
            LexerSource::Storage(storage) => storage.next_whitespace_char(),
            LexerSource::Text(_) => {
                if self.diagnostic_whitespace_start == self.diagnostic_whitespace_end {
                    return 0;
                }
                let Some(byte) = self.byte_at(self.diagnostic_whitespace_start as usize) else {
                    panic!("script whitespace pointer exceeds its source allocation");
                };
                self.diagnostic_whitespace_start += 1;
                if byte < 128 {
                    byte as i32
                } else {
                    byte as i32 - 256
                }
            }
        }
    }

    pub fn num_lines_crossed(&self) -> i32 {
        match &self.source {
            LexerSource::Storage(storage) => storage.lines_crossed(),
            LexerSource::Text(_) => self.line() - self.diagnostic_last_line,
        }
    }

    pub fn punctuation_from_num(&self, number: i32) -> String {
        self.punctuations
            .iter()
            .find(|spec| spec.punctuation == number)
            .map(|spec| spec.text.clone())
            .unwrap_or_else(|| "unkown punctuation".to_string())
    }

    pub fn set_punctuations(&mut self, punctuations: Option<Vec<ScriptPunctuation>>) {
        let values = punctuations.unwrap_or_else(default_punctuations);
        let (heads, links) = punctuation_table(&values).expect("punctuation table");
        match &mut self.source {
            LexerSource::Storage(storage) => storage.set_default_punctuations(&heads).unwrap(),
            LexerSource::Text(_) => {}
        }
        self.heads = heads;
        self.links = links;
        self.punctuations = values;
    }

    pub fn unread_last(&mut self) {
        match &mut self.source {
            LexerSource::Storage(storage) => storage.set_token_available(true),
            LexerSource::Text(_) => self.diagnostic_token_available = true,
        }
    }

    pub fn is_end(&self) -> bool {
        self.offset() >= self.source_length()
    }

    /// Port of the `endOfScript` getter (`offset` reached the
    /// source length; unlike `at_end`, no NUL check applies).
    pub fn end_of_script(&self) -> bool {
        self.is_end()
    }

    pub fn location(&self) -> (String, i32, i32) {
        (self.path(), self.line(), self.column)
    }

    pub fn diagnostics(&self) -> &[ScriptDiagnostic] {
        &self.reported
    }

    pub fn capture_save_state(
        &self,
        capture: &crate::behavior::library::memory::BotMemoryCapture,
    ) -> Result<serde_json::Value, String> {
        let source = match &self.source {
            LexerSource::Text(text) => serde_json::json!({"kind": "text", "text": text}),
            LexerSource::Storage(storage) => {
                let checkpoint = storage.capture_save_state(capture)?;
                serde_json::json!({
                    "kind": "storage",
                    "state": {
                        "allocation": checkpoint.allocation,
                        "punctuationTable": checkpoint.punctuation_table,
                        "token": token_json(&checkpoint.token_bytes, checkpoint.token_extent),
                    },
                })
            }
        };
        let (token_bytes, token_extent) = self.diagnostic_token.capture_save_state();
        let (output_bytes, output_extent) = self.output.capture_save_state();
        Ok(serde_json::json!({
            "source": source,
            "diagnosticPath": self.diagnostic_path,
            "maxTokenLength": self.max_token_length,
            "diagnosticFlags": self.diagnostic_flags,
            "diagnosticOffset": self.diagnostic_offset,
            "diagnosticLine": self.diagnostic_line,
            "diagnosticLastOffset": self.diagnostic_last_offset,
            "diagnosticLastLine": self.diagnostic_last_line,
            "diagnosticWhitespaceStart": self.diagnostic_whitespace_start,
            "diagnosticWhitespaceEnd": self.diagnostic_whitespace_end,
            "column": self.column,
            "diagnosticTokenAvailable": self.diagnostic_token_available,
            "diagnosticToken": token_json(&token_bytes, token_extent),
            "output": token_json(&output_bytes, output_extent),
            "tokenContext": {
                "path": self.token_context.path,
                "column": self.token_context.column,
                "leadingWhitespace": self.token_context.leading_whitespace,
            },
            "punctuations": self
                .punctuations
                .iter()
                .map(|spec| serde_json::json!({"text": spec.text, "punctuation": spec.punctuation}))
                .collect::<Vec<_>>(),
            "reported": self
                .reported
                .iter()
                .map(|diagnostic| {
                    serde_json::json!({
                        "severity": diagnostic.severity,
                        "message": diagnostic.message,
                        "location": {
                            "path": diagnostic.path,
                            "line": diagnostic.line,
                            "column": diagnostic.column,
                        },
                    })
                })
                .collect::<Vec<_>>(),
        }))
    }

    pub fn restore_save_state(
        value: &serde_json::Value,
        memory: Option<&'static mut dyn ScriptMemory>,
        restore: &BotMemoryRestore,
    ) -> Result<ScriptLexer<'static>, String> {
        let reader = SaveReader::with_path(value, "script.lexer");
        let saved_source = question(reader.field("source"))?;
        let kind = question(saved_source.field("kind"))
            .and_then(|field| question(field.choice(&["text", "storage"])))?;
        let source = if kind == "text" {
            LexerSource::Text(
                question(saved_source.field("text")).and_then(|field| question(field.string()))?,
            )
        } else {
            let Some(memory) = memory else {
                return Err("stored lexer requires memory owner".to_string());
            };
            let state = question(saved_source.field("state"))?;
            let state_value = state
                .raw()
                .cloned()
                .ok_or_else(|| "script.lexer: missing storage state".to_string())?;
            LexerSource::Storage(SourceScriptStorage::restore_save_state(
                &state_value,
                memory,
                restore,
            )?)
        };
        let diagnostic_path =
            question(reader.field("diagnosticPath")).and_then(|field| question(field.string()))?;
        let max_token_length = question(reader.field("maxTokenLength"))
            .and_then(|field| question(field.integer(4)))? as usize;
        let raw = |name: &str| -> Result<serde_json::Value, String> {
            question(reader.field(name)).and_then(|field| {
                field
                    .raw()
                    .cloned()
                    .ok_or_else(|| format!("script.lexer: missing {name}"))
            })
        };
        let diagnostic_token =
            token_from_json(&raw("diagnosticToken")?, "script.lexer.diagnosticToken")?;
        let output = token_from_json(&raw("output")?, "script.lexer.output")?;
        let context = question(reader.field("tokenContext"))?;
        let punctuations = question(reader.field("punctuations")).and_then(|field| {
            field
                .list(|entry| {
                    Ok(ScriptPunctuation {
                        text: entry.field("text")?.string()?,
                        punctuation: entry.field("punctuation")?.integer(i32::MIN as i64)? as i32,
                    })
                })
                .map_err(|e| e.to_string())
        })?;
        let (heads, links) = punctuation_table(&punctuations).map_err(|e| e.to_string())?;
        let reported_raw = question(reader.field("reported"))?;
        let entries = reported_raw
            .raw()
            .cloned()
            .ok_or_else(|| "script.lexer: missing reported".to_string())?;
        let entries = entries
            .as_array()
            .ok_or_else(|| "script.lexer: reported is not a list".to_string())?;
        let mut reported = Vec::new();
        for entry in entries {
            reported.push(read_script_diagnostic(SaveReader::with_path(
                entry,
                "script.lexer.reported",
            ))?);
        }
        Ok(ScriptLexer {
            source,
            diagnostic_path,
            diagnostic_flags: question(reader.field("diagnosticFlags"))
                .and_then(|field| question(field.integer(i32::MIN as i64)))?
                as i32,
            max_token_length,
            reported,
            source_failures: Vec::new(),
            diagnostic_offset: question(reader.field("diagnosticOffset"))
                .and_then(|field| question(field.integer(0)))?
                as u32,
            diagnostic_line: question(reader.field("diagnosticLine"))
                .and_then(|field| question(field.integer(1)))? as i32,
            diagnostic_last_offset: question(reader.field("diagnosticLastOffset"))
                .and_then(|field| question(field.integer(0)))?
                as u32,
            diagnostic_last_line: question(reader.field("diagnosticLastLine"))
                .and_then(|field| question(field.integer(1)))?
                as i32,
            diagnostic_whitespace_start: question(reader.field("diagnosticWhitespaceStart"))
                .and_then(|field| question(field.integer(0)))?
                as u32,
            diagnostic_whitespace_end: question(reader.field("diagnosticWhitespaceEnd"))
                .and_then(|field| question(field.integer(0)))?
                as u32,
            column: question(reader.field("column")).and_then(|field| question(field.integer(1)))?
                as i32,
            diagnostic_token_available: question(reader.field("diagnosticTokenAvailable"))
                .and_then(|field| question(field.boolean()))?,
            diagnostic_token,
            output,
            token_context: SourceTokenContext {
                path: question(context.field("path")).and_then(|field| question(field.string()))?,
                column: question(context.field("column"))
                    .and_then(|field| question(field.integer(1)))? as i32,
                leading_whitespace: question(context.field("leadingWhitespace"))
                    .and_then(|field| question(field.string()))?,
            },
            punctuations,
            heads,
            links,
            diagnostics_held: Vec::new(),
        })
    }
}

fn token_json(bytes: &[u8], extent: Option<usize>) -> serde_json::Value {
    use base64::Engine;
    serde_json::json!({
        "bytes": format!("bytes:{}", base64::engine::general_purpose::STANDARD.encode(bytes)),
        "textExtent": extent,
    })
}

fn token_from_json(value: &serde_json::Value, path: &str) -> Result<SourceTokenMemory, String> {
    let reader = SaveReader::with_path(value, path);
    let mut token = SourceTokenMemory::new_zero();
    token.restore_save_state(reader, false, None)?;
    Ok(token)
}

pub fn punctuation_table(
    punctuations: &[ScriptPunctuation],
) -> Result<([i32; 256], Vec<(ScriptPunctuation, i32)>), String> {
    let mut heads: [i32; 256] = [0; 256];
    let mut links: Vec<(ScriptPunctuation, i32)> =
        punctuations.iter().map(|spec| (spec.clone(), 0)).collect();
    for index in 0..links.len() {
        // `punctuationTable` in TypeScript requires each punctuation's
        // first code unit to fit its signed-char source allocation.
        let Some(first) = links[index].0.text.chars().next() else {
            return Err(
                "punctuation table index exceeds its source signed-char allocation".to_string(),
            );
        };
        if (first as u32) > 127 {
            return Err(
                "punctuation table index exceeds its source signed-char allocation".to_string(),
            );
        }
        let character = first as usize;
        let mut pointer = heads[character];
        let mut previous: Option<usize> = None;
        while pointer != 0 {
            let link = &links[(pointer - 1) as usize];
            if link.0.text.len() < links[index].0.text.len() {
                break;
            }
            previous = Some((pointer - 1) as usize);
            pointer = link.1;
        }
        links[index].1 = pointer;
        if let Some(previous) = previous {
            links[previous].1 = index as i32 + 1;
        } else {
            heads[character] = index as i32 + 1;
        }
    }
    Ok((heads, links))
}

pub fn allocate_script_source<'a>(
    length: usize,
    path: &str,
    memory: &'a mut dyn crate::legacy_script::memory::ScriptMemory,
) -> Result<SourceScriptStorage<'a>, String> {
    let mut storage = crate::legacy_script::memory::storage_allocate(length, path, memory)?;
    let (heads, _) = punctuation_table(&default_punctuations()).expect("default punctuation table");
    storage.set_default_punctuations(&heads)?;
    Ok(storage)
}

pub fn read_script_diagnostic(reader: SaveReader) -> Result<ScriptDiagnostic, String> {
    let location = question(reader.field("location"))?;
    Ok(ScriptDiagnostic {
        severity: question(reader.field("severity"))
            .and_then(|field| question(field.choice(&["warning", "error"])))?,
        message: question(reader.field("message")).and_then(|field| question(field.string()))?,
        path: question(location.field("path")).and_then(|field| question(field.string()))?,
        line: question(location.field("line"))
            .and_then(|field| question(field.integer(i32::MIN as i64)))? as i32,
        column: question(location.field("column"))
            .and_then(|field| question(field.integer(i32::MIN as i64)))? as i32,
    })
}

pub fn strip_script_quotes(text: &str) -> Result<String, String> {
    strip_double_quotes(text)
}

pub fn map_punctuation_heads(heads: &[i32]) -> HashMap<u8, i32> {
    heads
        .iter()
        .enumerate()
        .map(|(index, head)| (index as u8, *head))
        .collect()
}
