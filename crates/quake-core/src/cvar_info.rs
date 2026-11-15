// SPDX-License-Identifier: GPL-2.0-or-later
//! Info string values.
//! Port of `src/core/cvars/info.ts` (`setInfoValue`):
//! `Info_SetValueForKey` from QW `common.c`, Q2 `q_shared.c`
//! and Q3 `q_shared.c`. Copyright (C) 1996-2005 Id Software,
//! Inc. GPL-2.0-or-later.

use crate::command_text::{ascii_fold, source_command_text};

/// Dialect the infostring follows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InfoDialect {
    Q3,
    Q1Quakeworld,
    Other,
}

/// Info string target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InfoTarget {
    ServerInfo,
    ClientUserinfo,
    Other,
}

/// Options for one info-string update.
#[derive(Clone, Debug)]
pub struct InfoOptions {
    pub dialect: InfoDialect,
    pub maximum_length: usize,
    pub target: InfoTarget,
    pub server_high_characters: bool,
    pub print: String,
}

/// `setInfoValue`.
pub fn set_info_value(
    input: &str,
    key_input: &str,
    value_input: &str,
    options: &InfoOptions,
) -> Result<String, String> {
    let info = source_command_text(input);
    let key = source_command_text(key_input);
    let value = source_command_text(value_input);
    let q3 = options.dialect == InfoDialect::Q3;
    let qw = options.dialect == InfoDialect::Q1Quakeworld;
    let info_chars: Vec<char> = info.chars().collect();
    if info_chars.len() >= options.maximum_length {
        return Err("Info_SetValueForKey: oversize infostring".to_string());
    }
    if key.contains('\\') || value.contains('\\') {
        return Ok(info);
    }
    if (!qw && key.contains(';')) || (q3 && value.contains(';')) {
        return Ok(info);
    }
    if key.contains('"') || value.contains('"') {
        return Ok(info);
    }
    if qw && key.starts_with('*') {
        return Ok(info);
    }
    if !q3 && (key.len() > 63 || value.len() > 63) {
        return Ok(info);
    }
    let mut result = info_chars.clone();
    let mut cursor = 0;
    while cursor < info_chars.len() {
        let start = cursor;
        if info_chars[cursor] == '\\' {
            cursor += 1;
        }
        let separator = (cursor..info_chars.len())
            .find(|index| info_chars[*index] == '\\')
            .unwrap_or(info_chars.len());
        if separator >= info_chars.len() {
            break;
        }
        let end = (separator + 1..info_chars.len())
            .find(|index| info_chars[*index] == '\\')
            .unwrap_or(info_chars.len());
        if info_chars[cursor..separator] == key.chars().collect::<Vec<_>>() {
            let trimmed: Vec<char> = info_chars[start..end].to_vec();
            result = [info_chars[..start].to_vec(), info_chars[end..].to_vec()].concat();
            let _ = trimmed;
            break;
        }
        cursor = end;
    }
    if value.is_empty() {
        return Ok(result.into_iter().collect());
    }
    let mut pair: Vec<char> = format!("\\{key}\\{value}").chars().collect();
    if q3 && pair.len() >= options.maximum_length {
        pair.truncate(options.maximum_length - 1);
    }
    if pair.len() + result.len() > options.maximum_length {
        return Ok(result.into_iter().collect());
    }
    if !q3 {
        let mut filtered = Vec::new();
        for character in pair {
            let mut byte = character as u32 & 127;
            if qw {
                let strip = if options.target == InfoTarget::ServerInfo {
                    !options.server_high_characters
                } else {
                    ascii_fold(&key) != "name"
                };
                if strip {
                    byte &= 127;
                    if byte < 32 || byte > 127 {
                        continue;
                    }
                    if options.target == InfoTarget::ClientUserinfo
                        && ascii_fold(&key) == "team"
                        && (65..=90).contains(&byte)
                    {
                        byte += 32;
                    }
                }
                if byte > 13 {
                    filtered.push(char::from_u32(byte).unwrap());
                }
            } else if (32..127).contains(&byte) {
                filtered.push(char::from_u32(byte).unwrap());
            }
        }
        pair = filtered;
    }
    if pair.len() + result.len() == options.maximum_length {
        return Err("Info string overflows source terminator".to_string());
    }
    if q3 && options.maximum_length != 8192 {
        pair.extend(result);
        Ok(pair.into_iter().collect())
    } else {
        result.extend(pair);
        Ok(result.into_iter().collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options(dialect: InfoDialect) -> InfoOptions {
        InfoOptions {
            dialect,
            maximum_length: 4096,
            target: InfoTarget::ServerInfo,
            server_high_characters: true,
            print: String::new(),
        }
    }

    #[test]
    fn sets_and_replaces_keys() {
        let options = options(InfoDialect::Other);
        let once = set_info_value("", "name", "fred", &options).unwrap();
        assert!(once.contains("name"));
        assert!(once.contains("fred"));
        let twice = set_info_value(&once, "name", "fred", &options).unwrap();
        assert_eq!(once, twice);
    }

    #[test]
    fn deletes_empty_values() {
        let options = options(InfoDialect::Other);
        let set = set_info_value("", "map", "q64", &options).unwrap();
        let cleared = set_info_value(&set, "map", "", &options).unwrap();
        assert!(!cleared.contains("map"));
    }

    #[test]
    fn rejects_oversize() {
        let options = options(InfoDialect::Other);
        assert!(set_info_value(&"x".repeat(4096), "k", "v", &options).is_err());
    }
}
