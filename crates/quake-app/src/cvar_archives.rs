// SPDX-License-Identifier: GPL-2.0-or-later
//! Cvar archive data filtering.
//! Port of the pure half of `src/app/bootstrap/cvar-archives.ts`
//! (`archiveDataText`, `archivePath`): saved settings are data,
//! only variable and binding lines survive, one command per
//! line, so a damaged or injected file cannot run anything else.

/// `cvars/<owner...>.json` archive path.
pub fn cvar_archive_path(owner: &[&str]) -> String {
    let joined = owner
        .iter()
        .map(|part| percent_encode(part))
        .collect::<Vec<_>>()
        .join("/");
    format!("cvars/{joined}.json")
}

fn percent_encode(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_' || byte == b'.' {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02x}"));
        }
    }
    out
}

/// Commands an archive may carry.
const ARCHIVE_COMMANDS: &[&str] = &[
    "seta", "set", "sets", "setu", "bind", "unbind", "unbindall",
];

/// Saved settings are data: only variable and binding lines
/// survive, one command per line.
pub fn archive_data_text<F>(text: &str, is_command: F) -> String
where
    F: Fn(&str) -> bool,
{
    let mut kept: Vec<&str> = Vec::new();
    for line in text.split(|c| c == '\n' || c == '\r') {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("//") {
            continue;
        }
        let mut quoted = false;
        let mut chained = false;
        for character in trimmed.chars() {
            if character == '"' {
                quoted = !quoted;
            } else if character == ';' && !quoted {
                chained = true;
            }
        }
        let first = trimmed.split_whitespace().next().unwrap_or("");
        // Quake I writes a bare `name "value"` line.
        let bare_variable = is_bare_variable_line(trimmed) && !is_command(first);
        if quoted || chained || (!ARCHIVE_COMMANDS.contains(&first.to_lowercase().as_str()) && !bare_variable) {
            continue;
        }
        kept.push(trimmed);
    }
    if kept.is_empty() {
        String::new()
    } else {
        format!("{}\n", kept.join("\n"))
    }
}

/// `^\S[^";]+ +\"[^\"]*\"$` bare variable shape.
fn is_bare_variable_line(trimmed: &str) -> bool {
    let mut spaces = 0;
    let mut in_value = false;
    let mut chars = trimmed.chars();
    while let Some(c) = chars.next() {
        if in_value {
            if c == '"' {
                return chars.next().is_none();
            }
            continue;
        }
        if c.is_whitespace() {
            spaces += 1;
            if spaces == 1 {
                if chars.next() == Some('"') {
                    in_value = true;
                } else {
                    return false;
                }
            }
        } else if c == '"' || c == ';' {
            return false;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_variable_and_binding_lines() {
        let text = "seta foo \"bar\"\nbind x +move\n// comment\nseta a;b\n";
        let out = archive_data_text(text, |name| name == "bind");
        assert!(out.contains("seta"));
        assert!(out.contains("bind"));
        assert!(!out.contains("a;b"));
    }

    #[test]
    fn drops_non_command_lines() {
        let out = archive_data_text("quit\nexec evil.cfg\n", |_| false);
        assert_eq!(out, "");
    }

    #[test]
    fn builds_archive_path() {
        assert_eq!(cvar_archive_path(&["source", "q3"]), "cvars/source/q3.json");
    }
}
