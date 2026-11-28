// SPDX-License-Identifier: GPL-2.0-or-later
//! Quake COM_Parse entity syntax. Port of `src/formats/q1-map/entities.ts`.

#[derive(Clone, Debug, PartialEq)]
pub struct Q1Property {
    pub key: String,
    pub value: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Q1Entity {
    pub properties: Vec<Q1Property>,
}

enum Token {
    Open,
    Close,
    Text(String),
    /// A quote started but never terminated; `position` in the error is the
    /// scan offset where TS stops (just past the unterminated content).
    Unterminated {
        start: usize,
    },
}

struct Scanner<'a> {
    text: &'a [u8],
    position: usize,
}

impl<'a> Scanner<'a> {
    fn token(&mut self) -> Option<Token> {
        while self.position < self.text.len() {
            let character = self.text[self.position];
            if character == 0 {
                return None;
            }
            if character <= b' ' {
                self.position += 1;
                continue;
            }
            if self.text[self.position..].starts_with(b"//") {
                let end = find_byte(&self.text[self.position + 2..], b'\n');
                self.position = end.map_or(self.text.len(), |end| self.position + 2 + end + 1);
                continue;
            }
            break;
        }
        if self.position >= self.text.len() {
            return None;
        }
        let first = self.text[self.position];
        self.position += 1;
        match first {
            b'{' => Some(Token::Open),
            b'}' => Some(Token::Close),
            b'"' => {
                let start = self.position;
                while self.position < self.text.len()
                    && self.text[self.position] != b'"'
                    && self.text[self.position] != 0
                {
                    self.position += 1;
                }
                if self.position >= self.text.len() || self.text[self.position] == 0 {
                    return Some(Token::Unterminated { start });
                }
                let value = String::from_utf8_lossy(&self.text[start..self.position]).into_owned();
                self.position += 1;
                Some(Token::Text(value))
            }
            _ => {
                let start = self.position - 1;
                while self.position < self.text.len()
                    && self.text[self.position] > b' '
                    && self.text[self.position] != b'{'
                    && self.text[self.position] != b'}'
                {
                    self.position += 1;
                }
                Some(Token::Text(
                    String::from_utf8_lossy(&self.text[start..self.position]).into_owned(),
                ))
            }
        }
    }
}

fn find_byte(bytes: &[u8], needle: u8) -> Option<usize> {
    bytes.iter().position(|&byte| byte == needle)
}

/// Parse Quake entity text into entities, matching the tokenizer order and
/// error positions of `parseQ1Entities`. Entity text is lossy UTF-8 like
/// the JS string slice.
pub fn parse_q1_entities(text: &str) -> Result<Vec<Q1Entity>, String> {
    let bytes = text.as_bytes();
    let mut scanner = Scanner {
        text: bytes,
        position: 0,
    };
    let mut entities = Vec::new();
    'outer: loop {
        match scanner.token() {
            None => break 'outer,
            Some(Token::Open) => {}
            Some(Token::Unterminated { start }) => {
                return Err(format!("Entity text:{start}: unterminated quote"))
            }
            Some(_) => {
                return Err(format!(
                    "Entity text:{}: expected opening brace",
                    scanner.position
                ))
            }
        }
        let mut properties = Vec::new();
        loop {
            match scanner.token() {
                Some(Token::Close) => break,
                Some(Token::Unterminated { start }) => {
                    return Err(format!("Entity text:{start}: unterminated quote"))
                }
                Some(Token::Text(key)) => match scanner.token() {
                    Some(Token::Text(value)) => properties.push(Q1Property { key, value }),
                    Some(Token::Unterminated { start }) => {
                        return Err(format!("Entity text:{start}: unterminated quote"))
                    }
                    _ => {
                        return Err(format!(
                            "Entity text:{}: expected value for {}",
                            scanner.position, key
                        ))
                    }
                },
                _ => {
                    return Err(format!(
                        "Entity text:{}: expected key or closing brace",
                        scanner.position
                    ))
                }
            }
        }
        entities.push(Q1Entity { properties });
    }
    Ok(entities)
}

/// `q1EntityValue` in `q1-map/entities.ts`: last matching property wins.
pub fn q1_entity_value<'a>(entity: &'a Q1Entity, key: &str) -> Option<&'a str> {
    let mut value: Option<&str> = None;
    for property in &entity.properties {
        if property.key == key {
            value = Some(&property.value);
        }
    }
    value
}
