// SPDX-License-Identifier: GPL-2.0-or-later
//! Command parsing from Quake common.c, Quake II q_shared.c/cmd.c
//! and Quake III cmd.c.
//! Port of `src/core/commands/text.ts`.

use quake_contracts::common::CommandDialect;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommandTextMode {
    Source,
    Console,
}

pub fn source_command_text(input: &str) -> String {
    let text = match input.find('\0') {
        Some(i) => &input[..i],
        None => input,
    };
    for (i, c) in text.chars().enumerate() {
        if (c as u32) > 255 {
            panic!("Command text requires source bytes");
        }
        let _ = i;
    }
    text.to_string()
}

/// `sourceFilter` (`Com_Filter`): glob match over source bytes.
/// `*` searches runs, `?` matches one byte, `[...]` classes with `-`
/// ranges. Case folding is ASCII unless `case_sensitive`.
pub fn source_filter(filter_text: &str, name_text: &str, case_sensitive: bool) -> bool {
    fn source_bytes(text: &str) -> Vec<u8> {
        source_command_text(text).chars().map(|c| c as u32 as u8).collect()
    }
    fn byte(text: &[u8], index: usize) -> u8 {
        if index > text.len() {
            panic!("Source filter reads beyond a string terminator");
        }
        if index == text.len() {
            0
        } else {
            text[index]
        }
    }
    fn upper(value: u8) -> i32 {
        if value == 255 {
            -1
        } else if (97..=122).contains(&value) {
            value as i32 - 32
        } else {
            value as i32
        }
    }
    fn signed(value: u8) -> i32 {
        if value > 127 {
            value as i32 - 256
        } else {
            value as i32
        }
    }
    let filter = source_bytes(filter_text);
    let name = source_bytes(name_text);
    let fold = |value: u8| if case_sensitive { signed(value) } else { upper(value) };
    let mut pattern = 0usize;
    let mut cursor = 0usize;
    while byte(&filter, pattern) != 0 {
        if byte(&filter, pattern) == 42 {
            pattern += 1;
            let start = pattern;
            while byte(&filter, pattern) != 0 && byte(&filter, pattern) != 42 && byte(&filter, pattern) != 63 {
                pattern += 1;
            }
            let segment = &filter[start..pattern];
            if segment.len() >= 1024 {
                panic!("Source filter star run exceeds its scratch buffer");
            }
            if !segment.is_empty() {
                let mut found = None;
                if segment.len() <= name.len() {
                    let last_start = name.len() - segment.len();
                    for index in cursor..=last_start {
                        let mut matches = true;
                        for (character, expected) in segment.iter().enumerate() {
                            if fold(byte(&name, index + character)) != fold(*expected) {
                                matches = false;
                                break;
                            }
                        }
                        if matches {
                            found = Some(index);
                            break;
                        }
                    }
                }
                let Some(at) = found else {
                    return false;
                };
                cursor = at + segment.len();
            }
        } else if byte(&filter, pattern) == 63 {
            byte(&name, cursor);
            pattern += 1;
            cursor += 1;
        } else if byte(&filter, pattern) == 91 && byte(&filter, pattern + 1) == 91 {
            pattern += 1;
        } else if byte(&filter, pattern) == 91 {
            pattern += 1;
            let mut found = false;
            while byte(&filter, pattern) != 0 && !found {
                if byte(&filter, pattern) == 93 && byte(&filter, pattern + 1) != 93 {
                    break;
                }
                if byte(&filter, pattern + 1) == 45
                    && byte(&filter, pattern + 2) != 0
                    && (byte(&filter, pattern + 2) != 93 || byte(&filter, pattern + 3) == 93)
                {
                    let current = fold(byte(&name, cursor));
                    if current >= fold(byte(&filter, pattern)) && current <= fold(byte(&filter, pattern + 2)) {
                        found = true;
                    }
                    pattern += 3;
                } else {
                    if fold(byte(&filter, pattern)) == fold(byte(&name, cursor)) {
                        found = true;
                    }
                    pattern += 1;
                }
            }
            if !found {
                return false;
            }
            while byte(&filter, pattern) != 0 {
                if byte(&filter, pattern) == 93 && byte(&filter, pattern + 1) != 93 {
                    break;
                }
                pattern += 1;
            }
            pattern += 1;
            cursor += 1;
        } else {
            if fold(byte(&filter, pattern)) != fold(byte(&name, cursor)) {
                return false;
            }
            pattern += 1;
            cursor += 1;
        }
    }
    true
}

pub fn ascii_fold(text: &str) -> String {
    text.chars()
        .map(|c| {
            if ('A'..='Z').contains(&c) {
                ((c as u8) + 32) as char
            } else {
                c
            }
        })
        .collect()
}

pub fn is_q1(dialect: CommandDialect) -> bool {
    matches!(
        dialect,
        CommandDialect::Q1Netquake | CommandDialect::Q1Quakeworld
    )
}

pub fn is_q2(dialect: CommandDialect) -> bool {
    matches!(
        dialect,
        CommandDialect::Q2Classic | CommandDialect::Q2Rerelease
    )
}

pub fn command_separator_offset(text: &str, dialect: CommandDialect) -> usize {
    let mut quoted = false;
    for (offset, ch) in text.char_indices() {
        if ch == '"' {
            quoted = !quoted;
        }
        if (!quoted && ch == ';') || ch == '\n' || (dialect == CommandDialect::Q3 && ch == '\r') {
            return offset;
        }
    }
    text.len()
}

fn is_whitespace_byte(byte: u8, mode: CommandTextMode) -> bool {
    byte <= 32 || (mode == CommandTextMode::Source && byte >= 128)
}

struct ParsedToken {
    value: String,
    end: usize,
}

fn parse_token(
    text: &str,
    start: usize,
    dialect: CommandDialect,
    mode: CommandTextMode,
) -> Option<ParsedToken> {
    let bytes = text.as_bytes();
    let mut offset = start;
    loop {
        while offset < bytes.len() && is_whitespace_byte(bytes[offset], mode) {
            offset += 1;
        }
        if text[offset..].starts_with("//") {
            if dialect == CommandDialect::Q3 {
                return None;
            }
            while offset < bytes.len() && bytes[offset] != b'\n' {
                offset += 1;
            }
            continue;
        }
        if dialect == CommandDialect::Q3 && text[offset..].starts_with("/*") {
            match text[offset + 2..].find("*/") {
                Some(rel) => offset = offset + 2 + rel + 2,
                None => offset = bytes.len(),
            }
            continue;
        }
        break;
    }
    if offset >= bytes.len() {
        return None;
    }
    let quoted = bytes[offset] == b'"';
    if quoted {
        offset += 1;
    }
    let token_start = offset;
    if quoted {
        while offset < bytes.len() && bytes[offset] != b'"' {
            offset += 1;
        }
    } else if dialect == CommandDialect::Q1Netquake
        && offset < bytes.len()
        && b"{}()':".contains(&bytes[offset])
    {
        offset += 1;
    } else {
        while offset < bytes.len() && !is_whitespace_byte(bytes[offset], mode) {
            if dialect == CommandDialect::Q1Netquake && b"{}()':".contains(&bytes[offset]) {
                break;
            }
            if dialect == CommandDialect::Q3
                && (bytes[offset] == b'"'
                    || text[offset..].starts_with("//")
                    || text[offset..].starts_with("/*"))
            {
                break;
            }
            offset += 1;
        }
    }
    let raw = &text[token_start..offset];
    let value = raw.to_string();
    if is_q2(dialect) && value.len() >= 128 {
        if quoted {
            panic!("Quoted command token overflows source MAX_TOKEN_CHARS");
        }
    } else if is_q1(dialect) && value.len() >= 1024 {
        panic!("Command token overflows source com_token");
    }
    if quoted && offset < bytes.len() && bytes[offset] == b'"' {
        offset += 1;
    }
    Some(ParsedToken { value, end: offset })
}

/// Q2 expands unquoted $cvars repeatedly and rejects unmatched quotes.
pub fn expand_command_macros<F: FnMut(&str) -> String>(
    input: &str,
    mut variable: F,
    print: &mut dyn FnMut(String),
    mode: CommandTextMode,
) -> Option<String> {
    let mut text = source_command_text(input);
    let mut budget_length = text.len();
    if budget_length >= 1024 {
        print("Line exceeded 1024 chars, discarded.\n".to_string());
        return None;
    }
    let mut quoted = false;
    let mut count = 0;
    let mut offset = 0usize;
    while offset < text.len() {
        let ch = text[offset..].chars().next().unwrap();
        if ch == '"' {
            quoted = !quoted;
        }
        if quoted || ch != '$' {
            offset += ch.len_utf8();
            continue;
        }
        let token = match parse_token(&text, offset + 1, CommandDialect::Q2Classic, mode) {
            Some(t) => t,
            None => {
                offset += 1;
                continue;
            }
        };
        let value = variable(&token.value);
        budget_length += value.len();
        if budget_length >= 1024 {
            print("Expanded line exceeded 1024 chars, discarded.\n".to_string());
            return None;
        }
        let mut rebuilt = String::with_capacity(text.len() + value.len());
        rebuilt.push_str(&text[..offset]);
        rebuilt.push_str(&value);
        rebuilt.push_str(&text[token.end..]);
        text = rebuilt;
        // offset-- in TS (stay at '$' start); we keep offset to re-scan safely.
        if count >= 100 {
            print("Macro expansion loop, discarded.\n".to_string());
            return None;
        }
        count += 1;
        if count == 100 {
            print("Macro expansion loop, discarded.\n".to_string());
            return None;
        }
        offset = 0;
        quoted = false;
        // Restart scan like TS (offset-- then continue).
        continue;
        #[allow(unreachable_code)]
        {
            offset += 1;
        }
    }
    if quoted {
        print("Line has unmatched quote, discarded.\n".to_string());
        return None;
    }
    Some(text)
}

#[derive(Debug, Clone)]
pub struct CommandTokens {
    pub argv: Vec<String>,
    pub args_text: String,
}

/// Retain quotes and punctuation when a dispatcher removes its own leading tokens.
pub fn command_text_tail(input: &str, dialect: CommandDialect, count: usize) -> String {
    let text = source_command_text(input);
    let bytes = text.as_bytes();
    let mut offset = 0usize;
    for _ in 0..count {
        while offset < bytes.len() && is_whitespace_byte(bytes[offset], CommandTextMode::Source) {
            offset += 1;
        }
        let token = match parse_token(&text, offset, dialect, CommandTextMode::Source) {
            Some(t) => t,
            None => return String::new(),
        };
        offset = token.end;
    }
    while offset < bytes.len() && is_whitespace_byte(bytes[offset], CommandTextMode::Source) {
        offset += 1;
    }
    text[offset..].to_string()
}

pub fn tokenize_command(
    input: &str,
    dialect: CommandDialect,
    mode: CommandTextMode,
) -> CommandTokens {
    let text = source_command_text(input);
    let bytes = text.as_bytes();
    let maximum_tokens = if dialect == CommandDialect::Q3 {
        1024
    } else {
        80
    };
    let mut argv: Vec<String> = Vec::new();
    let mut offset = 0usize;
    let mut args_text = String::new();
    let mut stored_bytes = 0usize;
    while offset < bytes.len() {
        while offset < bytes.len() && is_whitespace_byte(bytes[offset], mode) {
            if dialect == CommandDialect::Q3 || bytes[offset] != b'\n' {
                offset += 1;
            } else {
                break;
            }
        }
        if dialect != CommandDialect::Q3 && offset < bytes.len() && bytes[offset] == b'\n' {
            break;
        }
        if argv.len() == 1 {
            args_text = if is_q2(dialect) {
                text[offset..]
                    .trim_end_matches(|c: char| (c as u32) <= 32)
                    .to_string()
            } else {
                text[offset..].to_string()
            };
        }
        let token = match parse_token(&text, offset, dialect, mode) {
            Some(t) => t,
            None => break,
        };
        offset = token.end;
        if argv.len() < maximum_tokens {
            stored_bytes += token.value.len() + 1;
            if dialect == CommandDialect::Q3 && stored_bytes > 9216 {
                panic!("Command tokens overflow source cmd_tokenized");
            }
            argv.push(token.value);
        }
        if dialect == CommandDialect::Q3 && argv.len() == maximum_tokens {
            break;
        }
    }
    let final_args_text = if dialect == CommandDialect::Q3 {
        argv.iter().skip(1).cloned().collect::<Vec<_>>().join(" ")
    } else {
        args_text
    };
    CommandTokens {
        argv,
        args_text: final_args_text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokenizes_basic() {
        let t = tokenize_command("quit", CommandDialect::Q1Netquake, CommandTextMode::Source);
        assert_eq!(t.argv, vec!["quit"]);
        let t = tokenize_command(
            "say \"hello world\"",
            CommandDialect::Q3,
            CommandTextMode::Source,
        );
        assert_eq!(t.argv, vec!["say", "hello world"]);
    }

    #[test]
    fn ascii_fold_lowercases() {
        assert_eq!(ascii_fold("ABC"), "abc");
    }

    #[test]
    fn filters_match_source_rules() {
        assert!(source_filter("", "anything", false));
        assert!(source_filter("abc", "abc", true));
        assert!(!source_filter("abc", "AbC", true));
        assert!(source_filter("abc", "AbC", false));
        assert!(source_filter("a*c", "AbC", false));
        assert!(source_filter("*b*", "abcde", false));
        assert!(!source_filter("*xyz", "ab", false));
        assert!(source_filter("a?c", "abc", false));
        assert!(!source_filter("a?c", "ac", false));
        assert!(source_filter("[a-c]at", "bat", false));
        assert!(!source_filter("[a-c]at", "dat", false));
        assert!(source_filter("[a-c]", "B", false));
        assert!(source_filter("[[a]", "a", false));
        assert!(!source_filter("[[a", "[a", false));
    }
}
