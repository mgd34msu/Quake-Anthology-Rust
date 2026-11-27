// SPDX-License-Identifier: GPL-2.0-or-later
//! Brace-block tokenizer. Port of
//! `bots/behavior/rerelease/data/blockparse.ts` (pure).

pub struct BlockField {
    pub key: String,
    pub values: Vec<String>,
    pub line: usize,
}

pub struct Block {
    pub header: Vec<String>,
    pub fields: Vec<BlockField>,
    pub line: usize,
}

pub struct BlockParseError {
    pub message: String,
    pub line: usize,
}

pub struct BlockParseResult {
    pub blocks: Vec<Block>,
    pub errors: Vec<BlockParseError>,
}

fn is_space(c: char) -> bool {
    c == ' ' || c == '\t' || c == '\r'
}

fn strip_comment(line: &str) -> String {
    let chars: Vec<char> = line.chars().collect();
    let mut in_quotes = false;
    for i in 0..chars.len() {
        let c = chars[i];
        if c == '"' {
            in_quotes = !in_quotes;
            continue;
        }
        if !in_quotes && c == '/' && chars.get(i + 1) == Some(&'/') {
            return chars[..i].iter().collect();
        }
    }
    line.to_string()
}

fn tokenize_line(line: &str, line_number: usize, errors: &mut Vec<BlockParseError>) -> Vec<String> {
    let chars: Vec<char> = line.chars().collect();
    let n = chars.len();
    let mut tokens = Vec::new();
    let mut i = 0usize;
    while i < n {
        while i < n && is_space(chars[i]) {
            i += 1;
        }
        if i >= n {
            break;
        }
        if chars[i] == '"' {
            i += 1;
            let mut tok = String::new();
            while i < n && chars[i] != '"' {
                tok.push(chars[i]);
                i += 1;
            }
            if i < n {
                i += 1;
            } else {
                errors.push(BlockParseError {
                    message: "unclosed quoted string".to_string(),
                    line: line_number,
                });
            }
            tokens.push(tok);
        } else if chars[i] == '{' || chars[i] == '}' {
            tokens.push(chars[i].to_string());
            i += 1;
        } else {
            let mut tok = String::new();
            while i < n && !is_space(chars[i]) && chars[i] != '{' && chars[i] != '}' {
                tok.push(chars[i]);
                i += 1;
            }
            tokens.push(tok);
        }
    }
    tokens
}

pub fn parse_blocks(text: &str) -> BlockParseResult {
    let mut errors: Vec<BlockParseError> = Vec::new();
    let mut blocks: Vec<Block> = Vec::new();
    let lines: Vec<&str> = text.split('\n').collect();
    let total_lines = lines.len();
    let mut pending_header: Vec<String> = Vec::new();
    let mut current: Option<Block> = None;
    for (i, &raw) in lines.iter().enumerate() {
        let line_no = i + 1;
        let tokens = tokenize_line(&strip_comment(raw), line_no, &mut errors);
        if tokens.is_empty() {
            continue;
        }
        if current.is_none() {
            let last_is_open = tokens.last() == Some(&"{".to_string());
            let only_one_open = tokens.iter().position(|t| t == "{") == Some(tokens.len() - 1);
            let no_close = !tokens.iter().any(|t| t == "}");
            if last_is_open && only_one_open && no_close {
                let mut header = pending_header.clone();
                header.extend_from_slice(&tokens[..tokens.len() - 1]);
                current = Some(Block {
                    header,
                    fields: Vec::new(),
                    line: line_no,
                });
                pending_header = Vec::new();
            } else if tokens.iter().any(|t| t == "{" || t == "}") {
                let which = if tokens.iter().any(|t| t == "{") {
                    "{"
                } else {
                    "}"
                };
                errors.push(BlockParseError {
                    message: format!("unexpected \"{}\" on header line", which),
                    line: line_no,
                });
            } else {
                pending_header.extend(tokens);
            }
            continue;
        }
        if tokens.len() == 1 && tokens[0] == "}" {
            blocks.push(current.take().unwrap());
            continue;
        }
        let key = tokens[0].clone();
        let values = tokens[1..].to_vec();
        let mut depth: i32 = 0;
        for value in &values {
            if value == "{" {
                depth += 1;
            } else if value == "}" {
                depth -= 1;
            }
            if depth < 0 {
                break;
            }
        }
        if key == "{" || key == "}" || depth != 0 {
            let open_line = current.as_ref().map(|c| c.line).unwrap_or(0);
            errors.push(BlockParseError {
                message: format!(
                    "unbalanced field braces in block opened at line {}",
                    open_line
                ),
                line: line_no,
            });
        }
        current.as_mut().unwrap().fields.push(BlockField {
            key,
            values,
            line: line_no,
        });
    }
    if let Some(cur) = current {
        errors.push(BlockParseError {
            message: "unclosed block".to_string(),
            line: cur.line,
        });
    }
    if !pending_header.is_empty() {
        errors.push(BlockParseError {
            message: "header has no block".to_string(),
            line: total_lines,
        });
    }
    BlockParseResult { blocks, errors }
}

pub fn field_string(values: &[String]) -> Option<String> {
    if values.len() == 1 {
        values.first().cloned()
    } else {
        None
    }
}

pub fn field_number(values: &[String]) -> Option<f64> {
    if values.len() != 1 {
        return None;
    }
    let v = values.first()?;
    if v.is_empty() {
        return None;
    }
    let n = js_number(v)?;
    if n.is_finite() {
        Some(n)
    } else {
        None
    }
}

// The TS original parses with the ECMAScript `Number()` coercion, which trims
// surrounding whitespace, treats an all-whitespace string as 0, and accepts
// 0x/0b/0o integer literals. `f64::from_str` shares none of those, so they
// are handled explicitly to keep this port faithful.
fn js_number(s: &str) -> Option<f64> {
    let t = s.trim();
    if t.is_empty() {
        return Some(0.0);
    }
    let (sign, rest) = match t.strip_prefix('-') {
        Some(r) => (-1.0f64, r),
        None => match t.strip_prefix('+') {
            Some(r) => (1.0f64, r),
            None => (1.0f64, t),
        },
    };
    let prefixed = rest
        .strip_prefix("0x")
        .or_else(|| rest.strip_prefix("0X"))
        .map(|d| (16u32, d))
        .or_else(|| {
            rest.strip_prefix("0b")
                .or_else(|| rest.strip_prefix("0B"))
                .map(|d| (2u32, d))
        })
        .or_else(|| {
            rest.strip_prefix("0o")
                .or_else(|| rest.strip_prefix("0O"))
                .map(|d| (8u32, d))
        });
    if let Some((radix, digits)) = prefixed {
        if digits.is_empty() {
            return None;
        }
        let mut value = 0.0f64;
        for c in digits.chars() {
            let d = c.to_digit(radix)?;
            value = value * radix as f64 + d as f64;
        }
        return Some(sign * value);
    }
    t.parse::<f64>().ok()
}

pub fn field_bool(values: &[String]) -> Option<bool> {
    if values.len() != 1 {
        return None;
    }
    match values.first().map(|s| s.as_str()) {
        Some("true") => Some(true),
        Some("false") => Some(false),
        _ => None,
    }
}

pub fn field_flag_list(values: &[String]) -> Vec<String> {
    values.iter().filter(|v| *v != "|").cloned().collect()
}
