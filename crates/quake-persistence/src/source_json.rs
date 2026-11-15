// SPDX-License-Identifier: GPL-2.0-or-later
//! Lossless source JSON.
//! Pure core of `src/persistence/source-json.ts`: the jsoncpp-style
//! numeric representation (text preserved, including NaN/Infinity),
//! the hand-rolled parser with anchors, and the writer.

use serde_json::Value;

use crate::save_value::SaveFormatError;

/// Number with its source text preserved (`SaveNumber`).
#[derive(Clone, Debug, PartialEq)]
pub struct SaveNumber {
    /// Source text, e.g. `-0.0`, `1e3`, `NaN`.
    pub text: String,
}

impl SaveNumber {
    /// Fails when the text is not a JSON number literal or a
    /// NaN/Infinity marker.
    pub fn new(text: &str) -> Result<Self, SaveFormatError> {
        if valid_number(text) {
            Ok(Self { text: text.to_string() })
        } else {
            Err(SaveFormatError { path: "json".to_string(), message: "invalid source number".to_string() })
        }
    }

    /// Numeric value.
    pub fn number(&self) -> f64 {
        match self.text.as_str() {
            "NaN" => f64::NAN,
            "Infinity" => f64::INFINITY,
            "-Infinity" => f64::NEG_INFINITY,
            _ => self.text.parse::<f64>().unwrap_or(0.0),
        }
    }

    /// From a number or integer text.
    pub fn from_number(text: &str) -> Result<Self, SaveFormatError> {
        Self::new(text)
    }
}

fn valid_number(text: &str) -> bool {
    if text == "NaN" || text == "Infinity" || text == "-Infinity" {
        return true;
    }
    // JSON number: -?(0|[1-9][0-9]*)(\.[0-9]+)?([eE][+-]?[0-9]+)?
    let bytes = text.as_bytes();
    let mut i = 0;
    if i < bytes.len() && bytes[i] == b'-' {
        i += 1;
    }
    if i < bytes.len() && bytes[i] == b'0' {
        i += 1;
    } else {
        let start = i;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        if i == start {
            return false;
        }
    }
    if i < bytes.len() && bytes[i] == b'.' {
        i += 1;
        let start = i;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        if i == start {
            return false;
        }
    }
    if i < bytes.len() && (bytes[i] == b'e' || bytes[i] == b'E') {
        i += 1;
        if i < bytes.len() && (bytes[i] == b'+' || bytes[i] == b'-') {
            i += 1;
        }
        let start = i;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        if i == start {
            return false;
        }
    }
    i == bytes.len()
}

fn is_whitespace(code: u32) -> bool {
    code == 32 || code == 10 || code == 13 || code == 9 || ((code < 14 && code > 8) || code > 127)
}

struct Parser<'a> {
    text: &'a str,
    offset: usize,
}

impl<'a> Parser<'a> {
    fn whitespace(&mut self) {
        while self.offset < self.text.len() {
            let code = self.text[self.offset..].chars().next().unwrap() as u32;
            if is_whitespace(code) {
                self.offset += 1;
            } else {
                break;
            }
        }
    }

    fn string(&mut self) -> Result<String, SaveFormatError> {
        if !self.text[self.offset..].starts_with('"') {
            return Err(SaveFormatError { path: format!("json:{}", self.offset), message: "expected a string".to_string() });
        }
        let start = self.offset;
        self.offset += 1;
        loop {
            if self.offset >= self.text.len() {
                break;
            }
            let code = self.text[self.offset..].chars().next().unwrap() as u32;
            self.offset += 1;
            if code == 92 {
                self.offset += 1;
                continue;
            }
            if code == 34 {
                break;
            }
        }
        let slice = &self.text[start..self.offset.min(self.text.len())];
        serde_json::from_str::<String>(slice).map_err(|_| SaveFormatError { path: "json".to_string(), message: "invalid string".to_string() })
    }

    fn value(&mut self) -> Result<SourceValue, SaveFormatError> {
        self.whitespace();
        let rest = &self.text[self.offset..];
        if rest.is_empty() {
            return Err(SaveFormatError { path: format!("json:{}", self.offset), message: "expected a value".to_string() });
        }
        let character = rest.chars().next().unwrap();
        if character == '"' {
            return Ok(SourceValue::Text(self.string()?));
        }
        if character == '{' || character == '[' {
            self.offset += 1;
            self.whitespace();
            let closing = if character == '{' { '}' } else { ']' };
            let mut object: Vec<(String, SourceValue)> = Vec::new();
            let mut array: Vec<SourceValue> = Vec::new();
            if !self.text[self.offset..].starts_with(closing) {
                loop {
                    if character == '{' {
                        self.whitespace();
                        let key = self.string()?;
                        self.whitespace();
                        if !self.text[self.offset..].starts_with(':') {
                            return Err(SaveFormatError { path: format!("json:{}", self.offset), message: "expected ':'".to_string() });
                        }
                        self.offset += 1;
                        object.push((key, self.value()?));
                    } else {
                        array.push(self.value()?);
                    }
                    self.whitespace();
                    if !self.text[self.offset..].starts_with(',') {
                        break;
                    }
                    self.offset += 1;
                    self.whitespace();
                }
            }
            if !self.text[self.offset..].starts_with(closing) {
                return Err(SaveFormatError { path: format!("json:{}", self.offset), message: format!("expected '{closing}'") });
            }
            self.offset += 1;
            return Ok(if character == '{' {
                SourceValue::Object(object)
            } else {
                SourceValue::Array(array)
            });
        }
        for (literal, parsed) in [("null", None), ("true", Some(true)), ("false", Some(false))] {
            if rest.starts_with(literal) {
                self.offset += literal.len();
                return Ok(match parsed {
                    None => SourceValue::Null,
                    Some(b) => SourceValue::Boolean(b),
                });
            }
        }
        // Number anchored at the current offset.
        let mut end = self.offset;
        while end < self.text.len() && "-+0123456789.eEInfinityNa".contains(self.text[end..end + 1].chars().next().unwrap()) {
            end += 1;
        }
        let text = &self.text[self.offset..end];
        match SaveNumber::new(text.trim_end_matches(|c: char| c == ' ')) {
            Ok(number) => {
                self.offset += number.text.len();
                Ok(SourceValue::Number(number))
            }
            Err(_) => Err(SaveFormatError { path: format!("json:{}", self.offset), message: "expected a value".to_string() }),
        }
    }
}

/// Source JSON value.
#[derive(Clone, Debug, PartialEq)]
pub enum SourceValue {
    Null,
    Boolean(bool),
    Text(String),
    Number(SaveNumber),
    Array(Vec<SourceValue>),
    Object(Vec<(String, SourceValue)>),
}

/// `parseSourceJson`.
pub fn parse_source_json(text: &str) -> Result<SourceValue, SaveFormatError> {
    let mut parser = Parser { text, offset: 0 };
    let root = parser.value()?;
    parser.whitespace();
    if parser.offset != text.len() {
        return Err(SaveFormatError { path: format!("json:{}", parser.offset), message: "trailing save data".to_string() });
    }
    Ok(root)
}

/// `writeSourceJson`.
pub fn write_source_json(value: &SourceValue) -> String {
    match value {
        SourceValue::Null => "null".to_string(),
        SourceValue::Boolean(b) => b.to_string(),
        SourceValue::Text(s) => serde_json::to_string(s).unwrap_or_else(|_| "\"\"".to_string()),
        SourceValue::Number(number) => number.text.clone(),
        SourceValue::Array(items) => format!("[{}]", items.iter().map(write_source_json).collect::<Vec<_>>().join(",")),
        SourceValue::Object(fields) => format!(
            "{{{}}}",
            fields
                .iter()
                .map(|(key, field)| format!("{}:{}", serde_json::to_string(key).unwrap_or_else(|_| "\"\"".to_string()), write_source_json(field)))
                .collect::<Vec<_>>()
                .join(",")
        ),
    }
}

/// `sourceObject`.
pub fn source_object<'a>(value: Option<&'a SourceValue>, path: &str) -> Result<&'a [(String, SourceValue)], SaveFormatError> {
    match value {
        Some(SourceValue::Object(fields)) => Ok(fields),
        _ => Err(SaveFormatError { path: path.to_string(), message: "expected an object".to_string() }),
    }
}

/// `sourceNumber`.
pub fn source_number(value: Option<&SourceValue>, path: &str, fallback: f64) -> Result<f64, SaveFormatError> {
    match value {
        None => Ok(fallback),
        Some(SourceValue::Number(number)) => Ok(number.number()),
        _ => Err(SaveFormatError { path: path.to_string(), message: "expected a numeric literal".to_string() }),
    }
}

/// Lossless bridge to the value model.
pub fn source_to_value(value: &SourceValue) -> Value {
    match value {
        SourceValue::Null => Value::Null,
        SourceValue::Boolean(b) => Value::Bool(*b),
        SourceValue::Text(s) => Value::String(s.clone()),
        SourceValue::Number(number) => {
            if let Ok(integer) = number.text.parse::<i64>() {
                Value::from(integer)
            } else {
                serde_json::Number::from_f64(number.number())
                    .map(Value::Number)
                    .unwrap_or(Value::Null)
            }
        }
        SourceValue::Array(items) => Value::Array(items.iter().map(source_to_value).collect()),
        SourceValue::Object(fields) => Value::Object(fields.iter().map(|(k, v)| (k.clone(), source_to_value(v))).collect()),
    }
}

#[cfg(test)]
mod source_json_tests {
    use super::*;

    #[test]
    fn literals_and_numbers() {
        assert_eq!(SaveNumber::new("NaN").unwrap().number().is_nan(), true);
        assert_eq!(SaveNumber::new("-Infinity").unwrap().number(), f64::NEG_INFINITY);
        assert_eq!(SaveNumber::new("1e3").unwrap().number(), 1000.0);
        assert!(SaveNumber::new("01").is_err());
        assert!(SaveNumber::new("1.").is_err());
        let parsed = parse_source_json("[NaN, -0.0, true]").unwrap();
        assert_eq!(write_source_json(&parsed), "[NaN,-0.0,true]");
        assert!(parse_source_json("[1,").is_err());
        assert!(parse_source_json("[1] x").is_err());
    }

    #[test]
    fn objects() {
        let parsed = parse_source_json(r#"{"a":1,"b":[2,3]}"#).unwrap();
        let fields = source_object(Some(&parsed), "root").unwrap();
        assert_eq!(fields.len(), 2);
        assert_eq!(source_number(Some(&parsed), "root", 0.0).is_err(), true);
        let a = fields.iter().find(|(k, _)| k == "a").map(|(_, v)| v);
        assert_eq!(source_number(a, "root.a", 9.0).unwrap(), 1.0);
        assert_eq!(source_number(None, "root.missing", 7.0).unwrap(), 7.0);
    }
}
