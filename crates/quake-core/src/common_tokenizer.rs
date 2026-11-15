// SPDX-License-Identifier: GPL-2.0-or-later
//! Common text tokenizer.
//! Pure core of `Tokenizer` from `src/core/common-parse.ts`: whitespace
//! and comment skipping, quoted strings, and line/column tracking.
//! The entity parser layer stays with its own caller.

/// Token.
#[derive(Clone, Debug, PartialEq)]
pub struct Token {
    pub value: String,
    pub line: u32,
    pub column: u32,
    pub quoted: bool,
}

fn is_whitespace(character: char) -> bool {
    matches!(character, ' ' | '\t' | '\n' | '\r' | '\u{b}' | '\u{c}')
}

/// Text tokenizer.
pub struct Tokenizer {
    source: String,
    source_name: String,
    offset: usize,
    line: u32,
    column: u32,
}

impl Tokenizer {
    /// New tokenizer.
    pub fn new(source: &str, name: &str) -> Self {
        Tokenizer { source: source.to_string(), source_name: name.to_string(), offset: 0, line: 1, column: 1 }
    }

    /// Source name.
    pub fn name(&self) -> &str {
        &self.source_name
    }

    /// Current line (1-based).
    pub fn line(&self) -> u32 {
        self.line
    }

    /// Current column (1-based).
    pub fn column(&self) -> u32 {
        self.column
    }

    fn advance(&mut self) {
        let character = self.source[self.offset..].chars().next().unwrap();
        // CR and CRLF fold to a single newline
        if character == '\r' {
            self.offset += 1;
            if self.source[self.offset..].starts_with('\n') {
                self.offset += 1;
            }
            self.line += 1;
            self.column = 1;
            return;
        }
        self.offset += character.len_utf8();
        if character == '\n' {
            self.line += 1;
            self.column = 1;
        } else {
            self.column += 1;
        }
    }

    fn error(&self, message: &str) -> String {
        format!("{}:{}:{}: {}", self.source_name, self.line, self.column, message)
    }

    /// Next token, or `None` at end of input.
    pub fn next(&mut self, allow_line_breaks: bool) -> Result<Option<Token>, String> {
        let mut crossed_line = false;
        while self.offset < self.source.len() {
            let character = self.source[self.offset..].chars().next().unwrap();
            if !is_whitespace(character) {
                break;
            }
            if character == '\n' || character == '\r' {
                crossed_line = true;
            }
            self.advance();
        }
        // line comment
        while self.source[self.offset..].starts_with("//") {
            self.advance();
            self.advance();
            while self.offset < self.source.len() {
                let character = self.source[self.offset..].chars().next().unwrap();
                if character == '\n' || character == '\r' {
                    break;
                }
                self.advance();
            }
            while self.offset < self.source.len() {
                let character = self.source[self.offset..].chars().next().unwrap();
                if !is_whitespace(character) {
                    break;
                }
                if character == '\n' || character == '\r' {
                    crossed_line = true;
                }
                self.advance();
            }
        }
        // block comment
        if self.source[self.offset..].starts_with("/*") {
            self.advance();
            self.advance();
            let mut closed = false;
            while self.offset < self.source.len() {
                if self.source[self.offset..].starts_with("*/") {
                    self.advance();
                    self.advance();
                    closed = true;
                    break;
                }
                let character = self.source[self.offset..].chars().next().unwrap();
                if character == '\n' || character == '\r' {
                    crossed_line = true;
                }
                self.advance();
            }
            if !closed {
                return Err(self.error("unterminated comment"));
            }
            return self.next(allow_line_breaks);
        }
        if self.offset >= self.source.len() {
            return Ok(None);
        }
        if !allow_line_breaks && crossed_line {
            return Ok(None);
        }
        let line = self.line;
        let column = self.column;
        let character = self.source[self.offset..].chars().next().unwrap();
        let quoted = character == '"';
        let mut value = String::new();
        if quoted {
            self.advance();
            while self.offset < self.source.len() {
                let inner = self.source[self.offset..].chars().next().unwrap();
                if inner == '"' {
                    break;
                }
                value.push(inner);
                self.advance();
            }
            if self.source[self.offset..].starts_with('"') {
                self.advance();
            }
        } else {
            while self.offset < self.source.len() {
                let inner = self.source[self.offset..].chars().next().unwrap();
                if is_whitespace(inner) {
                    break;
                }
                value.push(inner);
                self.advance();
            }
        }
        if value.len() >= 1024 {
            return Err(self.error("token is limited to 1023 characters"));
        }
        Ok(Some(Token { value, line, column, quoted }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tokens(source: &str) -> Vec<String> {
        let mut tokenizer = Tokenizer::new(source, "test");
        let mut values = Vec::new();
        while let Some(token) = tokenizer.next(true).unwrap() {
            values.push(token.value);
        }
        values
    }

    #[test]
    fn whitespace_and_comments_skip() {
        assert_eq!(tokens("  a  b c "), vec!["a", "b", "c"]);
        assert_eq!(tokens("a // skipped\n b"), vec!["a", "b"]);
        assert_eq!(tokens("a /* skipped */ b"), vec!["a", "b"]);
        assert_eq!(tokens(""), Vec::<String>::new());
    }

    #[test]
    fn quoted_strings_keep_spaces() {
        assert_eq!(tokens("\"hello world\" next"), vec!["hello world", "next"]);
        assert_eq!(tokens("\"\""), vec!["".to_string()]);
        // unterminated quotes end the token at EOF rather than erroring
        let mut tokenizer = Tokenizer::new("\"unterminated", "test");
        assert_eq!(tokenizer.next(true).unwrap().unwrap().value, "unterminated");
    }

    #[test]
    fn line_break_gate() {
        let mut tokenizer = Tokenizer::new("a\nb", "test");
        assert_eq!(tokenizer.next(true).unwrap().unwrap().value, "a");
        // a's line break is crossed before b when allowLineBreaks is false
        let mut tokenizer = Tokenizer::new("a b\nc", "test");
        assert_eq!(tokenizer.next(false).unwrap().unwrap().value, "a");
        assert_eq!(tokenizer.next(false).unwrap().unwrap().value, "b");
        assert!(tokenizer.next(false).unwrap().is_none());
    }

    #[test]
    fn line_and_column_track() {
        let mut tokenizer = Tokenizer::new("a\n  b", "test");
        let first = tokenizer.next(true).unwrap().unwrap();
        assert_eq!((first.line, first.column), (1, 1));
        let second = tokenizer.next(true).unwrap().unwrap();
        assert_eq!((second.line, second.column), (2, 3));
        assert_eq!(tokenizer.name(), "test");
    }
}
