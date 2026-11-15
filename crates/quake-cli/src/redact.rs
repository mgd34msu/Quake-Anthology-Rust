// SPDX-License-Identifier: GPL-2.0-or-later
//! Crash-report redaction helpers.
//! Port of `src/main.ts` (`redactArguments`, `redactOutput`,
//! `describeFailure`, crash-log assembly).

fn is_secret_name(name: &str) -> bool {
    let lower = name.to_lowercase();
    ["password", "secret", "token", "apikey", "api_key"]
        .iter()
        .any(|token| lower.contains(token))
}

/// `redactArguments`.
pub fn redact_arguments(argv: &[String]) -> Vec<String> {
    argv.iter()
        .enumerate()
        .map(|(index, value)| {
            let previous = if index == 0 { "" } else { &argv[index - 1] };
            if is_secret_name(previous) {
                "<redacted>".to_string()
            } else {
                value.clone()
            }
        })
        .collect()
}

/// `redactOutput`: masks the value after a password-like name.
pub fn redact_output(text: &str) -> String {
    text.split('\n')
        .map(|line| redact_line(line))
        .collect::<Vec<_>>()
        .join("\n")
}

fn redact_line(line: &str) -> String {
    let lower = line.to_lowercase();
    let mut start: Option<usize> = None;
    for token in ["password", "secret", "token", "apikey", "api_key"] {
        let mut search = 0;
        while let Some(rel) = lower[search..].find(token) {
            let pos = search + rel;
            let end = pos + token.len();
            let after_ok = lower[end..].chars().next().map_or(true, |ch| !ch.is_alphanumeric() && ch != '_');
            let before_ok = pos == 0 || {
                let before = &lower[..pos];
                ["rcon_", "mvd_", "spectator_", "sv_", "cl_"]
                    .iter()
                    .any(|prefix| {
                        before.ends_with(prefix)
                            && (before.len() == prefix.len()
                                || {
                                    let start = before.len() - prefix.len();
                                    let prev = before[..start].chars().last().unwrap();
                                    !prev.is_alphanumeric() && prev != '_'
                                })
                    })
                    || {
                        let prev = before.chars().last().unwrap();
                        !prev.is_alphanumeric() && prev != '_'
                    }
            };
            if after_ok && before_ok {
                if start.is_none() || pos < start.unwrap() {
                    start = Some(pos);
                }
                break;
            }
            search = pos + 1;
        }
    }
    let Some(name_start) = start else {
        return line.to_string();
    };
    // Skip past the name, an optional quote, whitespace, an optional
    // "is", an optional "=", and whitespace.
    let mut rest = &line[name_start..];
    let name_len = rest
        .find(|c: char| !c.is_alphanumeric() && c != '_')
        .unwrap_or(rest.len());
    rest = &rest[name_len..];
    if let Some(stripped) = rest.strip_prefix('"') {
        rest = stripped;
    }
    rest = rest.trim_start();
    if let Some(stripped) = rest.strip_prefix("is") {
        if stripped.starts_with(|c: char| c.is_whitespace() || c == '=') {
            rest = stripped.trim_start();
        }
    }
    if let Some(stripped) = rest.strip_prefix('=') {
        rest = stripped.trim_start();
    }
    // Value is a quoted string or a bare token.
    let (masked, tail) = if let Some(quoted) = rest.strip_prefix('"') {
        match quoted.find('"') {
            Some(close) => ("<redacted>", &quoted[close + 1..]),
            None => ("<redacted>", ""),
        }
    } else {
        let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        ("<redacted>", &rest[end..])
    };
    let prefix_len = line.len() - rest.len();
    format!("{}{}{}", &line[..prefix_len], masked, tail)
}

/// `describeFailure` (message only; aggregation is host-shaped).
pub fn describe_failure(message: &str) -> String {
    message.to_string()
}

/// Crash-log size cap (`CRASH_LOG_LIMIT_BYTES`).
pub const CRASH_LOG_LIMIT_BYTES: usize = 1024 * 1024;

/// Crash-log tail cap (32768 chars).
pub const CRASH_LOG_TAIL_CHARS: usize = 32768;

/// Tail a captured output buffer (`writeCrashLog` tail step).
pub fn crash_log_tail(tail: &str) -> String {
    let tail = redact_output(tail);
    if tail.chars().count() > CRASH_LOG_TAIL_CHARS {
        tail.chars().rev().take(CRASH_LOG_TAIL_CHARS).collect::<String>().chars().rev().collect()
    } else {
        tail
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_values_after_secret_flags() {
        let argv = vec!["run".to_string(), "--password".to_string(), "hunter2".to_string()];
        let redacted = redact_arguments(&argv);
        assert_eq!(redacted[2], "<redacted>");
        let plain = vec!["run".to_string(), "--name".to_string(), "bob".to_string()];
        assert_eq!(redact_arguments(&plain)[2], "bob");
    }

    #[test]
    fn redacts_output_values() {
        assert_eq!(redact_output("sv_password is hunter2"), "sv_password is <redacted>");
        assert_eq!(redact_output("rcon_password hunter2 extra"), "rcon_password <redacted> extra");
        assert_eq!(redact_output("no secrets here"), "no secrets here");
    }

    #[test]
    fn tail_caps_and_redacts() {
        let long = "x".repeat(CRASH_LOG_TAIL_CHARS + 10);
        assert_eq!(crash_log_tail(&long).chars().count(), CRASH_LOG_TAIL_CHARS);
        assert_eq!(crash_log_tail("token abc"), "token <redacted>");
    }
}