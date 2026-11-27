// SPDX-License-Identifier: GPL-2.0-or-later
//! Quake I source save codec (version 5, KEX version 6 header).
//! Port of `src/persistence/q1.ts` (`decodeQ1Save`, `encodeQ1Save`,
//! `Q1SaveData`) and `decodeSavedGame` in `src/persistence/saved-game.ts`.

use crate::container;
use crate::save_image::{parse_save_image, SaveImage};
use crate::save_value::{decode_checkpoint_value, SaveFormatError};
use crate::source_bytes::{byte_text, text_bytes};

/// One QuakeC key/value pair.
#[derive(Clone, Debug, PartialEq)]
pub struct QcTextPair {
    pub key: String,
    pub value: String,
}

/// Save header format: version 5, or KEX version 6 with game directories.
#[derive(Clone, Debug, PartialEq)]
pub enum Q1SaveFormat {
    V5,
    V6 { game_directories: String },
}

/// Decoded Quake I source save.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1SaveData {
    pub format: Q1SaveFormat,
    pub comment: String,
    pub spawn_parameters: Vec<f64>,
    pub skill: i64,
    pub map: String,
    pub time: f64,
    pub light_styles: Vec<String>,
    pub globals: Vec<QcTextPair>,
    /// Array order is the original edict number; an empty record is a free slot.
    pub entities: Vec<Vec<QcTextPair>>,
    pub extension_text: String,
}

/// A save in either format, chosen by signature.
#[derive(Clone, Debug, PartialEq)]
pub enum SavedGame {
    Shared { image: SaveImage },
    Q1Source { data: Q1SaveData },
}

struct QuakeSaveScanner {
    chars: Vec<char>,
    offset: usize,
}

impl QuakeSaveScanner {
    fn new(text: &str) -> Self {
        Self {
            chars: text.chars().collect(),
            offset: 0,
        }
    }

    fn at_end(&self) -> bool {
        self.offset >= self.chars.len()
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.offset).copied()
    }

    fn skip(&mut self) {
        loop {
            while self.offset < self.chars.len() && (self.chars[self.offset] as u32) <= 32 {
                self.offset += 1;
            }
            if self.peek() == Some('/') && self.chars.get(self.offset + 1) == Some(&'/') {
                let end = self.chars[self.offset..].iter().position(|c| *c == '\n');
                self.offset = match end {
                    Some(position) => self.offset + position + 1,
                    None => self.chars.len(),
                };
            } else {
                return;
            }
        }
    }

    fn token(&mut self) -> Result<String, SaveFormatError> {
        self.skip();
        if self.at_end() {
            return Err(SaveFormatError {
                path: format!("q1:{}", self.offset),
                message: "truncated save".to_string(),
            });
        }
        let first = self.chars[self.offset];
        self.offset += 1;
        if first == '{' || first == '}' {
            return Ok(first.to_string());
        }
        if first == '"' {
            let end = self.chars[self.offset..]
                .iter()
                .position(|c| *c == '"')
                .ok_or_else(|| SaveFormatError {
                    path: format!("q1:{}", self.offset),
                    message: "unterminated quoted field".to_string(),
                })?;
            let token: String = self.chars[self.offset..self.offset + end].iter().collect();
            self.offset += end + 1;
            return Ok(token);
        }
        let start = self.offset - 1;
        while self.offset < self.chars.len()
            && (self.chars[self.offset] as u32) > 32
            && self.chars[self.offset] != '{'
            && self.chars[self.offset] != '}'
        {
            self.offset += 1;
        }
        Ok(self.chars[start..self.offset].iter().collect())
    }

    fn number(&mut self) -> Result<f64, SaveFormatError> {
        let text = self.token()?;
        js_number(&text).ok_or_else(|| SaveFormatError {
            path: format!("q1:{}", self.offset),
            message: format!("invalid numeric field {text}"),
        })
    }

    fn record(&mut self) -> Result<Vec<QcTextPair>, SaveFormatError> {
        if self.token()? != "{" {
            return Err(SaveFormatError {
                path: format!("q1:{}", self.offset),
                message: "expected opening brace".to_string(),
            });
        }
        let mut pairs = Vec::new();
        loop {
            let key = self.token()?;
            if key == "}" {
                return Ok(pairs);
            }
            let value = self.token()?;
            if value == "}" {
                return Err(SaveFormatError {
                    path: format!("q1:{}", self.offset),
                    message: "field has no value".to_string(),
                });
            }
            pairs.push(QcTextPair { key, value });
        }
    }
}

/// `Number(text)` semantics for ASCII save fields: empty is zero, hex is
/// read, everything else goes through decimal parsing. Non-finite
/// values (including `Infinity`) are rejected by the caller contract.
fn js_number(text: &str) -> Option<f64> {
    if text.is_empty() {
        return Some(0.0);
    }
    if text.contains("Infinity") || text.contains("infinity") {
        return None;
    }
    if let Some(hex) = text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
        if hex.is_empty() {
            return None;
        }
        return i64::from_str_radix(hex, 16).ok().map(|v| v as f64);
    }
    text.parse::<f64>().ok().filter(|v| v.is_finite())
}

fn err(path: &str, message: &str) -> SaveFormatError {
    SaveFormatError {
        path: path.to_string(),
        message: message.to_string(),
    }
}

/// Decode a Quake I source save.
pub fn decode_q1_save(bytes: &[u8]) -> Result<Q1SaveData, SaveFormatError> {
    let text = byte_text(bytes);
    let mut scanner = QuakeSaveScanner::new(&text);
    let version = scanner.number()?;
    let format = if version == 5.0 {
        Q1SaveFormat::V5
    } else if version == 6.0 {
        Q1SaveFormat::V6 {
            game_directories: scanner.token()?,
        }
    } else {
        return Err(err("q1", &format!("unsupported save version {version}")));
    };
    let comment = scanner.token()?;
    let spawn_parameters: Vec<f64> = (0..16)
        .map(|_| scanner.number())
        .collect::<Result<_, _>>()?;
    let skill_raw = scanner.number()?;
    let skill = (skill_raw + 0.1).trunc() as i64;
    let map = scanner.token()?;
    let time = scanner.number()?;
    let light_styles: Vec<String> = (0..64).map(|_| scanner.token()).collect::<Result<_, _>>()?;
    let globals = scanner.record()?;
    let mut entities = Vec::new();
    loop {
        while scanner.offset < scanner.chars.len() && (scanner.chars[scanner.offset] as u32) <= 32 {
            scanner.offset += 1;
        }
        let extension_start = scanner.offset;
        scanner.skip();
        if scanner.peek() != Some('{') {
            scanner.offset = extension_start;
            break;
        }
        entities.push(scanner.record()?);
    }
    let extension_text: String = scanner.chars[scanner.offset..].iter().collect();
    Ok(Q1SaveData {
        format,
        comment,
        spawn_parameters,
        skill,
        map,
        time,
        light_styles,
        globals,
        entities,
        extension_text,
    })
}

fn header_token(value: &str) -> Result<String, SaveFormatError> {
    if value.is_empty()
        || value
            .chars()
            .any(|c| c.is_whitespace() || c == '\0' || c == '"')
    {
        return Err(err("q1", "invalid save header token"));
    }
    Ok(value.to_string())
}

fn header_decimal(value: f64) -> Result<String, SaveFormatError> {
    if !value.is_finite() {
        return Err(err("q1", "non-finite header number"));
    }
    Ok(format!("{value:.6}"))
}

/// Encode a Quake I source save.
pub fn encode_q1_save(save: &Q1SaveData) -> Result<Vec<u8>, SaveFormatError> {
    if save.spawn_parameters.len() != 16 || save.light_styles.len() != 64 {
        return Err(err(
            "q1",
            "save requires 16 spawn parameters and 64 light styles",
        ));
    }
    let mut lines: Vec<String> = Vec::new();
    match &save.format {
        Q1SaveFormat::V5 => lines.push("5".to_string()),
        Q1SaveFormat::V6 { game_directories } => {
            lines.push("6".to_string());
            lines.push(header_token(game_directories)?);
        }
    }
    lines.push(header_token(&save.comment)?);
    for value in &save.spawn_parameters {
        lines.push(header_decimal(*value)?);
    }
    lines.push(format!("{}", save.skill));
    lines.push(header_token(&save.map)?);
    lines.push(header_decimal(save.time)?);
    for style in &save.light_styles {
        lines.push(header_token(if style.is_empty() { "m" } else { style })?);
    }
    let record = |lines: &mut Vec<String>, pairs: &[QcTextPair]| -> Result<(), SaveFormatError> {
        lines.push("{".to_string());
        for pair in pairs {
            if pair.key.contains(['"', '\0']) || pair.value.contains(['"', '\0']) {
                return Err(err(
                    "q1",
                    "source QuakeC save strings cannot contain quotes or NUL",
                ));
            }
            lines.push(format!("\"{}\" \"{}\"", pair.key, pair.value));
        }
        lines.push("}".to_string());
        Ok(())
    };
    record(&mut lines, &save.globals)?;
    for entity in &save.entities {
        record(&mut lines, entity)?;
    }
    let mut text = lines.join("\n");
    text.push('\n');
    text.push_str(&save.extension_text);
    text_bytes(&text).map_err(|_| err("q1", "save text is not byte-valued"))
}

/// Inspect the signature before choosing a codec; malformed shared saves
/// never fall back to source parsing.
pub fn decode_saved_game(bytes: &[u8]) -> Result<SavedGame, SaveFormatError> {
    if bytes.len() >= 2 && bytes[0] == 81 && bytes[1] == 84 {
        let container = container::decode(bytes).map_err(|message| err("save", &message))?;
        let value = decode_checkpoint_value(&container.payload)?;
        let image = parse_save_image(&value)?;
        return Ok(SavedGame::Shared { image });
    }
    let data = decode_q1_save(bytes)?;
    let valid_map = !data.map.is_empty()
        && data
            .map
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '/' | '-'))
        && data
            .map
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..");
    if !valid_map {
        return Err(err("q1.map", "invalid source map name"));
    }
    if data.time < 0.0
        || data.skill < 0
        || data.skill > 3
        || data.entities.len() < 2
        || data.entities[0].is_empty()
    {
        return Err(err("q1", "save has no valid singleplayer world"));
    }
    Ok(SavedGame::Q1Source { data })
}
