// SPDX-License-Identifier: GPL-2.0-or-later
//! Native config line parsers.
//! Pure core of the line grammar in `src/settings/native-config.ts`:
//! `cvarLine`, `bindLine`, `writtenKey`, `defaultKeyword`, `kexKey`,
//! and `lines` splitting.

use crate::kex_keys::kex_key_from_ours;

/// A parsed cvar line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CvarLine {
    pub keyword: String,
    pub name: String,
    pub value: String,
}

/// `cvarLine`: optional `set/seta/setu/sets` keyword plus a quoted value.
/// Bare `bind/unbind/unbindall/exec/alias/echo` names are not cvars.
pub fn cvar_line(line: &str) -> Option<CvarLine> {
    let line = line.trim();
    // Split: optional keyword, name, quoted value.
    let (keyword, rest) = if let Some(stripped) = strip_keyword(line) {
        (stripped.0.to_string(), stripped.1)
    } else {
        (String::new(), line)
    };
    let rest = rest.trim_start();
    // Name is up to whitespace; value is quoted.
    let name_end = rest.find(|c: char| c.is_whitespace()).unwrap_or(rest.len());
    let (name, after) = rest.split_at(name_end);
    let after = after.trim_start();
    if name.is_empty() || name.contains('"') || name.contains(';') {
        return None;
    }
    if keyword.is_empty() {
        let lower = name.to_lowercase();
        if ["bind", "unbind", "unbindall", "exec", "alias", "echo"].contains(&lower.as_str()) {
            return None;
        }
    }
    let value = after.strip_prefix('"')?.strip_suffix('"')?;
    Some(CvarLine {
        keyword,
        name: name.to_string(),
        value: value.to_string(),
    })
}

fn strip_keyword(line: &str) -> Option<(&str, &str)> {
    let lower = line.to_lowercase();
    for keyword in ["seta", "setu", "sets", "set"] {
        if lower.starts_with(keyword) {
            let after = &line[keyword.len()..];
            if after.starts_with(|c: char| c.is_whitespace()) {
                return Some((&line[..keyword.len()], after));
            }
        }
    }
    None
}

fn unquote(token: &str) -> Option<String> {
    if token.starts_with('"') && token.ends_with('"') && token.len() >= 2 {
        Some(token[1..token.len() - 1].to_string())
    } else if !token.is_empty() && !token.contains('"') {
        Some(token.to_string())
    } else {
        None
    }
}

/// `bindLine`: quoted or bare key and command.
pub fn bind_line(line: &str) -> Option<(String, String)> {
    let line = line.trim();
    let rest = line.strip_prefix("bind").or_else(|| line.strip_prefix("BIND"))
        .or_else(|| {
            // case-insensitive "bind"
            let lower = line.to_lowercase();
            line.get(4..).filter(|_| lower.starts_with("bind")).map(|r| r)
        })?;
    if !rest.starts_with(|c: char| c.is_whitespace()) {
        return None;
    }
    let rest = rest.trim_start();
    let (key, after) = split_token(rest)?;
    let (command, after) = split_token(after.trim_start())?;
    if !after.trim().is_empty() {
        return None;
    }
    Some((key, command))
}

fn split_token(input: &str) -> Option<(String, &str)> {
    if let Some(stripped) = input.strip_prefix('"') {
        let end = stripped.find('"')?;
        Some((stripped[..end].to_string(), &stripped[end + 1..]))
    } else {
        let end = input.find(|c: char| c.is_whitespace()).unwrap_or(input.len());
        if end == 0 {
            return None;
        }
        Some((input[..end].to_string(), &input[end..]))
    }
}

/// `lines`: split on CRLF/CR/LF, dropping a trailing empty line.
pub fn config_lines(text: &str) -> Vec<String> {
    let parts: Vec<&str> = text.split_inclusive('\n').collect();
    let mut out = Vec::new();
    for (index, part) in parts.iter().enumerate() {
        let line = part.trim_end_matches(['\n', '\r']);
        if index == parts.len() - 1 && line.is_empty() && !text.is_empty() {
            continue;
        }
        out.push(line.to_string());
    }
    if text.is_empty() {
        return out;
    }
    out
}

/// `writtenKey`: quake-family always quotes; others bare when safe.
pub fn written_key(format: &str, key: &str) -> String {
    if format == "quake" || format == "kex-quake" {
        return format!("\"{key}\"");
    }
    let bare = key != ";"
        && !key.is_empty()
        && key.chars().all(|c| {
            c.is_ascii_alphanumeric()
                || matches!(c, '_' | '+' | ',' | '.' | '/' | '-' | '=' | '[' | ']' | '`' | '\'' | '\\')
        });
    if bare {
        key.to_string()
    } else {
        format!("\"{key}\"")
    }
}

/// `defaultKeyword`: the keyword for lines the layers add.
pub fn default_keyword(format: &str) -> &'static str {
    match format {
        "quake" => "",
        "quake2" => "set ",
        _ => "seta ",
    }
}

/// `kexKey`: our key to KEX (lowercased pair lookup).
pub fn kex_key(key: &str) -> String {
    let lower = key.to_lowercase();
    kex_key_from_ours(&lower).unwrap_or(lower)
}

#[cfg(test)]
mod native_config_lines_tests {
    use super::*;

    #[test]
    fn cvar_lines() {
        assert_eq!(
            cvar_line("seta volume \"0.7\""),
            Some(CvarLine { keyword: "seta".to_string(), name: "volume".to_string(), value: "0.7".to_string() })
        );
        assert_eq!(
            cvar_line("volume \"0.7\""),
            Some(CvarLine { keyword: String::new(), name: "volume".to_string(), value: "0.7".to_string() })
        );
        assert_eq!(cvar_line("bind TAB \"inven\""), None);
        assert_eq!(cvar_line("unbindall"), None);
        assert_eq!(cvar_line("not a line"), None);
    }

    #[test]
    fn bind_lines() {
        assert_eq!(bind_line("bind TAB \"inven\""), Some(("TAB".to_string(), "inven".to_string())));
        assert_eq!(
            bind_line("bind \"7\" \"impulse 3\""),
            Some(("7".to_string(), "impulse 3".to_string()))
        );
        assert_eq!(bind_line("seta volume \"0.7\""), None);
    }

    #[test]
    fn writing() {
        assert_eq!(written_key("quake", "TAB"), "\"TAB\"");
        assert_eq!(written_key("quake3", "TAB"), "TAB");
        assert_eq!(written_key("quake3", ";"), "\";\"");
        assert_eq!(default_keyword("quake"), "");
        assert_eq!(default_keyword("quake2"), "set ");
        assert_eq!(default_keyword("quake3"), "seta ");
        assert_eq!(config_lines("a\r\nb\nc"), vec!["a".to_string(), "b".to_string(), "c".to_string()]);
        assert_eq!(kex_key("MOUSE1"), "mouse_left");
        let _ = unquote;
    }
}
