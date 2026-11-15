// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 command tokenizer (`Cmd_TokenizeString`).
//! Port of `src/core/commands/text.ts` (q3 dialect subset).

pub const MAX_TOKENS_Q3: usize = 1024;

/// Source byte-string check (`sourceCommandText` validation).
pub fn source_command_text(input: &str) -> Result<String, String> {
    let nul = input.find('\0');
    let text = match nul {
        Some(index) => &input[..index],
        None => input,
    };
    if text.chars().any(|character| character > '\u{ff}') {
        return Err("Command text requires source bytes".to_string());
    }
    Ok(text.to_string())
}

fn whitespace(text: &str, index: usize) -> bool {
    let byte = text[index..].chars().next().unwrap_or('\0') as u32;
    byte <= 32 || byte >= 128
}

struct ParsedToken {
    value: String,
    end: usize,
}

/// Q3 `parseToken`: comments, quotes, comment-terminated tokens.
fn parse_token(text: &str, start: usize) -> Option<ParsedToken> {
    let mut offset = start;
    loop {
        while offset < text.len() && whitespace(text, offset) {
            offset += text[offset..]
                .chars()
                .next()
                .map(|c| c.len_utf8())
                .unwrap_or(1);
        }
        if text[offset..].starts_with("//") {
            return None;
        }
        if text[offset..].starts_with("/*") {
            let end = text[offset + 2..]
                .find("*/")
                .map(|index| offset + 2 + index + 2);
            offset = end.unwrap_or(text.len());
            continue;
        }
        break;
    }
    if offset >= text.len() {
        return None;
    }
    let quoted = text[offset..].starts_with('"');
    if quoted {
        offset += 1;
    }
    let token_start = offset;
    if quoted {
        while offset < text.len() && !text[offset..].starts_with('"') {
            offset += 1;
        }
    } else {
        while offset < text.len() && !whitespace(text, offset) {
            if text[offset..].starts_with('"')
                || text[offset..].starts_with("//")
                || text[offset..].starts_with("/*")
            {
                break;
            }
            offset += 1;
        }
    }
    let value = text[token_start..offset].to_string();
    if quoted && text[offset..].starts_with('"') {
        offset += 1;
    }
    Some(ParsedToken { value, end: offset })
}

pub struct CommandTokens {
    pub argv: Vec<String>,
    pub args_text: String,
}

/// Q3 `tokenizeCommand` (1024 tokens, 9216 stored bytes).
pub fn tokenize_command(input: &str) -> Result<CommandTokens, String> {
    let text = source_command_text(input)?;
    let mut argv: Vec<String> = Vec::new();
    let mut offset = 0usize;
    let mut stored_bytes = 0usize;
    while offset < text.len() {
        while offset < text.len() && whitespace(&text, offset) {
            offset += text[offset..]
                .chars()
                .next()
                .map(|c| c.len_utf8())
                .unwrap_or(1);
        }
        let Some(token) = parse_token(&text, offset) else {
            break;
        };
        offset = token.end;
        if argv.len() < MAX_TOKENS_Q3 {
            stored_bytes += token.value.len() + 1;
            if stored_bytes > 9216 {
                return Err("Command tokens overflow source cmd_tokenized".to_string());
            }
            argv.push(token.value);
        }
        if argv.len() == MAX_TOKENS_Q3 {
            break;
        }
    }
    let args_text = argv[1..].join(" ");
    Ok(CommandTokens { argv, args_text })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_and_comments() {
        assert_eq!(
            tokenize_command("connect \"protocol 68\" rest")
                .unwrap()
                .argv,
            vec!["connect", "protocol 68", "rest"]
        );
        assert_eq!(
            tokenize_command("a /* c */ b // tail").unwrap().argv,
            vec!["a", "b"]
        );
        assert_eq!(
            tokenize_command("say \"hi there\" now").unwrap().argv,
            vec!["say", "hi there", "now"]
        );
        assert_eq!(
            tokenize_command("getinfo XYZ").unwrap().argv,
            vec!["getinfo", "XYZ"]
        );
    }
}
