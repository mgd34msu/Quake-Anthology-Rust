// SPDX-License-Identifier: GPL-2.0-or-later
//! Retained token_t storage from Quake III Arena
//! `botlib/l_script.h`/`l_script.c`. Port of
//! `content/legacy-script/token-memory.ts`.
//!
//! The typed text extent preserves escaped NUL payloads without
//! duplicating bytes. Snapshots retain identities, not views.

use quake_core::numeric::float64_bits;
use quake_persistence::save_value::SaveReader;

pub const SOURCE_TOKEN_BYTES: usize = 1068;
const STRING_BYTES: usize = 1024;
const TYPE: usize = 1024;
const SUBTYPE: usize = 1028;
const INTEGER: usize = 1032;
const FLOAT: usize = 1036;
const WHITESPACE: usize = 1048;
const END_WHITESPACE: usize = 1052;
const LINE: usize = 1056;
const LINES_CROSSED: usize = 1060;
const NEXT: usize = 1064;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceTokenContext {
    pub path: String,
    pub column: i32,
    pub leading_whitespace: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ScriptToken {
    Primitive {
        text: String,
        kind: u8,
    },
    String {
        value: String,
        length: usize,
        text: String,
        kind: u8,
    },
    Literal {
        value: String,
        length: usize,
        text: String,
        kind: u8,
    },
    Number {
        flags: i32,
        integer_value: u32,
        float_value: f64,
        text: String,
        kind: u8,
    },
    Name {
        value: String,
        length: usize,
        text: String,
        kind: u8,
    },
    Punctuation {
        value: String,
        punctuation: i32,
        text: String,
        kind: u8,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct ScriptTokenRecord {
    pub token: ScriptToken,
    pub subtype: i32,
    pub integer_value: u32,
    pub float_value: f64,
    pub location_line: i32,
    pub lines_crossed: i32,
    pub location_path: String,
    pub location_column: i32,
}

fn token_type(token: &ScriptToken) -> i32 {
    match token {
        ScriptToken::Primitive { .. } => 0,
        ScriptToken::String { .. } => 1,
        ScriptToken::Literal { .. } => 2,
        ScriptToken::Number { .. } => 3,
        ScriptToken::Name { .. } => 4,
        ScriptToken::Punctuation { .. } => 5,
    }
}

fn token_subtype(token: &ScriptToken) -> i32 {
    match token {
        ScriptToken::Primitive { .. } => 0,
        ScriptToken::String { length, .. } => *length as i32,
        ScriptToken::Literal { length, .. } => *length as i32,
        ScriptToken::Name { length, .. } => *length as i32,
        ScriptToken::Number { flags, .. } => *flags,
        ScriptToken::Punctuation { punctuation, .. } => *punctuation,
    }
}

/** The supported numeric profile is binary64. Its value is
 * represented exactly in the Linux i386 ten-byte x87 value; the
 * two ABI padding bytes are untouched. */
fn write_float(bytes: &mut [u8], value: f64, offset: usize) {
    let bits = float64_bits(value);
    let sign = (bits >> 63 & 1) << 15;
    let exponent = ((bits >> 52) & 0x7ff) as u64;
    let fraction = bits & 0xfffffffffffff;
    let (significand, extended_exponent): (u64, u64) = if exponent == 0 && fraction == 0 {
        (0, 0)
    } else if exponent == 0 {
        let highest_bit = 63 - fraction.leading_zeros() as u64;
        (fraction << (63 - highest_bit), highest_bit as u64 + 15309)
    } else {
        (
            (fraction | 0x10000000000000) << 11,
            if exponent == 0x7ff {
                0x7fff
            } else {
                exponent + 15360
            },
        )
    };
    bytes[offset..offset + 8].copy_from_slice(&significand.to_le_bytes());
    let word = (sign | extended_exponent) as u16;
    bytes[offset + 8..offset + 10].copy_from_slice(&word.to_le_bytes());
}

fn read_float(bytes: &[u8]) -> f64 {
    let significand = u64::from_le_bytes(bytes[FLOAT..FLOAT + 8].try_into().unwrap());
    let word = u16::from_le_bytes(bytes[FLOAT + 8..FLOAT + 10].try_into().unwrap());
    let exponent = word & 0x7fff;
    let negative = word & 0x8000 != 0;
    if exponent == 0 && significand == 0 {
        return if negative { -0.0 } else { 0.0 };
    }
    if exponent == 0x7fff && significand == 0x8000000000000000 {
        return if negative {
            f64::NEG_INFINITY
        } else {
            f64::INFINITY
        };
    }
    if exponent == 0x7fff && significand > 0x8000000000000000 {
        return f64::NAN;
    }
    let power = exponent as i64 - 16383;
    let fraction = significand as f64 / 9223372036854775808.0f64;
    let magnitude = if power < -1022 {
        fraction * 2f64.powi(power as i32 + 1022) * 2f64.powi(-1022)
    } else {
        fraction * 2f64.powi(power as i32)
    };
    let value = if negative { -magnitude } else { magnitude };
    let mut check = [0u8; 10];
    write_float(&mut check, value, 0);
    if u64::from_le_bytes(check[..8].try_into().unwrap()) != significand
        || u16::from_le_bytes(check[8..10].try_into().unwrap()) != word
    {
        panic!("token_t long double exceeds the supported binary64 numeric profile");
    }
    value
}

pub struct SourceTokenMemory {
    bytes: Vec<u8>,
    pub text_extent: Option<usize>,
    snapshot: Option<TokenSnapshot>,
    snapshots: Vec<TokenSnapshot>,
}

#[derive(Clone)]
pub struct TokenSnapshot {
    pub storage: Vec<u8>,
    pub text_extent: Option<usize>,
    pub record: ScriptTokenRecord,
    pub context: SourceTokenContext,
}

impl SourceTokenMemory {
    pub fn new(bytes: Vec<u8>) -> SourceTokenMemory {
        assert_eq!(bytes.len(), SOURCE_TOKEN_BYTES);
        SourceTokenMemory {
            bytes,
            text_extent: None,
            snapshot: None,
            snapshots: Vec::new(),
        }
    }

    pub fn new_zero() -> SourceTokenMemory {
        SourceTokenMemory::new(vec![0; SOURCE_TOKEN_BYTES])
    }

    pub fn capture_save_state(&self) -> (Vec<u8>, Option<usize>) {
        (self.bytes.clone(), self.text_extent)
    }

    pub fn restore_save_state(
        &mut self,
        reader: SaveReader,
        verify_bytes: bool,
        expected: Option<&[u8]>,
    ) -> Result<(), String> {
        fn err<T>(
            result: Result<T, quake_persistence::save_value::SaveFormatError>,
        ) -> Result<T, String> {
            result.map_err(|error| error.to_string())
        }
        let bytes = err(reader.field("bytes")).and_then(|field| err(field.bytes()))?;
        let text_extent = err(reader.field("textExtent")).and_then(|field| {
            field
                .nullable(|cell| cell.integer(0))
                .map_err(|e| e.to_string())
        })?;
        if bytes.len() != SOURCE_TOKEN_BYTES
            || text_extent.map(|extent| extent > 1024).unwrap_or(false)
        {
            return Err(format!("script.token: invalid token extent"));
        }
        if verify_bytes {
            let expected = expected.expect("token bytes disagree with restored allocation");
            if bytes.as_slice() != expected {
                return Err(
                    "script.token: token bytes disagree with restored allocation".to_string(),
                );
            }
        } else {
            self.bytes = bytes;
        }
        self.text_extent = text_extent.map(|extent| extent as usize);
        self.snapshot = None;
        self.snapshots.clear();
        Ok(())
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub fn bytes_mut(&mut self) -> &mut [u8] {
        &mut self.bytes
    }

    fn view_u32(&self, offset: usize) -> u32 {
        u32::from_le_bytes(self.bytes[offset..offset + 4].try_into().unwrap())
    }

    fn view_i32(&self, offset: usize) -> i32 {
        i32::from_le_bytes(self.bytes[offset..offset + 4].try_into().unwrap())
    }

    fn set_u32(&mut self, offset: usize, value: u32) {
        self.bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    fn set_i32(&mut self, offset: usize, value: i32) {
        self.bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    pub fn clear(&mut self) {
        self.bytes.fill(0);
        self.text_extent = None;
        self.snapshot = None;
        self.snapshots.clear();
    }

    pub fn copy_from(&mut self, other: &SourceTokenMemory) {
        self.bytes = other.bytes.clone();
        self.text_extent = other.text_extent;
        self.snapshot = other.snapshot.clone();
        self.snapshots = other.snapshots.clone();
    }

    pub fn type_id(&self) -> i32 {
        self.view_i32(TYPE)
    }
    pub fn set_type(&mut self, value: i32) {
        self.set_i32(TYPE, value);
    }
    pub fn subtype(&self) -> i32 {
        self.view_i32(SUBTYPE)
    }
    pub fn set_subtype(&mut self, value: i32) {
        self.set_i32(SUBTYPE, value);
    }
    pub fn integer_value(&self) -> u32 {
        self.view_u32(INTEGER)
    }
    pub fn set_integer_value(&mut self, value: u32) {
        self.set_u32(INTEGER, value);
    }
    pub fn float_value(&self) -> f64 {
        read_float(&self.bytes)
    }
    pub fn set_float_value(&mut self, value: f64) {
        write_float(&mut self.bytes, value, FLOAT);
    }
    pub fn whitespace_start(&self) -> u32 {
        self.view_u32(WHITESPACE)
    }
    pub fn set_whitespace_start(&mut self, value: u32) {
        self.set_u32(WHITESPACE, value);
    }
    pub fn whitespace_end(&self) -> u32 {
        self.view_u32(END_WHITESPACE)
    }
    pub fn set_whitespace_end(&mut self, value: u32) {
        self.set_u32(END_WHITESPACE, value);
    }
    pub fn line(&self) -> i32 {
        self.view_i32(LINE)
    }
    pub fn set_line(&mut self, value: i32) {
        self.set_i32(LINE, value);
    }
    pub fn lines_crossed(&self) -> i32 {
        self.view_i32(LINES_CROSSED)
    }
    pub fn set_lines_crossed(&mut self, value: i32) {
        self.set_i32(LINES_CROSSED, value);
    }
    pub fn whitespace_before(&self) -> bool {
        self.whitespace_end() - self.whitespace_start() > 0
    }
    pub fn clear_whitespace(&mut self) {
        self.set_whitespace_start(0);
        self.set_whitespace_end(0);
        self.set_lines_crossed(0);
    }
    pub fn next(&self) -> u32 {
        self.view_u32(NEXT)
    }
    pub fn set_next(&mut self, value: u32) {
        self.set_u32(NEXT, value);
    }

    pub fn string(&self) -> String {
        let mut text = String::new();
        for index in 0..STRING_BYTES {
            let byte = self.bytes[index];
            if byte == 0 {
                return text;
            }
            // A name of 1024 characters fails the read with its
            // last byte unwritten; the string ends at the field
            // limit, as it does for a long literal.
            if index == STRING_BYTES - 1 {
                return text;
            }
            text.push(byte as char);
        }
        text
    }

    pub fn write_string(&mut self, text: &str) {
        assert!(
            text.len() < STRING_BYTES,
            "token_t string exceeds its 1024-byte field"
        );
        for (index, character) in text.chars().enumerate() {
            self.set_string_byte(index, character as u32);
        }
        self.set_string_byte(text.len(), 0);
        self.text_extent = if text.contains('\0') {
            Some(text.len())
        } else {
            None
        };
    }

    pub fn set_string_byte(&mut self, index: usize, value: u32) {
        assert!(
            index < STRING_BYTES,
            "token_t string byte is outside its field"
        );
        assert!(value <= 255, "token_t string requires source bytes");
        self.bytes[index] = value as u8;
    }

    /** Whole-record copies retain padding, pointer words and
     * bytes after NUL. */
    pub fn write_record(&mut self, record: &ScriptTokenRecord) {
        let found = self
            .snapshots
            .iter()
            .find(|snapshot| snapshot.record.token == record.token)
            .cloned();
        if let Some(found) = found {
            self.bytes = found.storage.clone();
            self.text_extent = found.text_extent;
            self.snapshot = Some(found);
        } else {
            self.clear();
        }
        self.write_string(&record.token_text());
        self.set_type(token_type(&record.token));
        self.set_subtype(record.subtype);
        self.set_integer_value(record.integer_value);
        self.set_float_value(record.float_value);
        self.set_line(record.location_line);
        self.set_lines_crossed(record.lines_crossed);
    }

    pub fn write_token(&mut self, token: &ScriptToken) {
        let (subtype, integer_value, float_value) = match token {
            ScriptToken::Number {
                flags,
                integer_value,
                float_value,
                ..
            } => (*flags, *integer_value, *float_value),
            _ => (token_subtype(token), 0, 0.0),
        };
        self.write_record(&ScriptTokenRecord {
            token: token.clone(),
            subtype,
            integer_value,
            float_value,
            location_line: self.line(),
            lines_crossed: self.lines_crossed(),
            location_path: String::new(),
            location_column: 1,
        });
    }

    pub fn read_record(
        &mut self,
        context: SourceTokenContext,
        text_extent: Option<usize>,
    ) -> ScriptTokenRecord {
        if let Some(text_extent) = text_extent {
            assert!(
                text_extent < STRING_BYTES,
                "typed token text extent exceeds its source string field"
            );
            if self.string().len() < text_extent {
                self.text_extent = Some(text_extent);
            } else {
                self.text_extent = None;
            }
        }
        if let Some(previous) = &self.snapshot {
            if previous.context == context
                && previous.storage == self.bytes
                && previous.text_extent == self.text_extent
            {
                return previous.record.clone();
            }
        }
        let mut text = self.string();
        if let Some(needed) = self.text_extent {
            if needed > text.len() {
                assert!(
                    needed < STRING_BYTES,
                    "typed token text extent exceeds its source string field"
                );
                text = String::new();
                for index in 0..needed {
                    text.push(self.bytes[index] as char);
                }
            }
        }
        let subtype = self.subtype();
        let integer_value = self.integer_value();
        let float_value = self.float_value();
        let token = match self.type_id() {
            0 => ScriptToken::Primitive {
                text: text.clone(),
                kind: 0,
            },
            1 => {
                let len = text.len();
                ScriptToken::String {
                    value: text.chars().skip(1).take(len.saturating_sub(2)).collect(),
                    length: len,
                    text: text.clone(),
                    kind: 1,
                }
            }
            2 => {
                let len = text.len();
                ScriptToken::Literal {
                    value: text.chars().skip(1).take(len.saturating_sub(2)).collect(),
                    length: len,
                    text: text.clone(),
                    kind: 2,
                }
            }
            3 => ScriptToken::Number {
                flags: subtype,
                integer_value,
                float_value,
                text: text.clone(),
                kind: 3,
            },
            4 => {
                let len = text.len();
                ScriptToken::Name {
                    value: text.clone(),
                    length: len,
                    text: text.clone(),
                    kind: 4,
                }
            }
            5 => ScriptToken::Punctuation {
                value: text.clone(),
                punctuation: subtype,
                text: text.clone(),
                kind: 5,
            },
            _ => panic!("token_t has no completed typed token"),
        };
        let record = ScriptTokenRecord {
            token,
            subtype,
            integer_value,
            float_value,
            location_line: self.line(),
            lines_crossed: self.lines_crossed(),
            location_path: context.path.clone(),
            location_column: context.column,
        };
        let snapshot = TokenSnapshot {
            storage: self.bytes.clone(),
            text_extent: self.text_extent,
            record: record.clone(),
            context: context.clone(),
        };
        self.snapshot = Some(snapshot.clone());
        self.snapshots
            .retain(|entry| entry.record.token != record.token);
        self.snapshots.push(snapshot);
        record
    }
}

impl ScriptTokenRecord {
    pub fn token_text(&self) -> String {
        match &self.token {
            ScriptToken::Primitive { text, .. } => text.clone(),
            ScriptToken::String { text, .. } => text.clone(),
            ScriptToken::Literal { text, .. } => text.clone(),
            ScriptToken::Number { text, .. } => text.clone(),
            ScriptToken::Name { text, .. } => text.clone(),
            ScriptToken::Punctuation { text, .. } => text.clone(),
        }
    }
}

#[cfg(test)]
mod tests;
