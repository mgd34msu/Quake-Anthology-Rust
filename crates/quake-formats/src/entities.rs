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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_and_comment_only_parse_to_nothing() {
        assert!(parse_q1_entities("").unwrap().is_empty());
        assert!(parse_q1_entities(" \t\r\n").unwrap().is_empty());
        assert!(parse_q1_entities("// leading comment\n").unwrap().is_empty());
        assert!(parse_q1_entities("// comment at eof without newline").unwrap().is_empty());
        assert!(parse_q1_entities("  // c\n  \n").unwrap().is_empty());
    }

    #[test]
    fn parses_quoted_and_bare_properties_in_order() {
        let entities = parse_q1_entities("{\n \"classname\" \"worldspawn\" \"origin\" \"0 0 0\"\n}").unwrap();
        assert_eq!(entities.len(), 1);
        assert_eq!(entities[0].properties.len(), 2);
        assert_eq!(
            entities[0].properties[0],
            Q1Property { key: "classname".to_string(), value: "worldspawn".to_string() }
        );
        assert_eq!(q1_entity_value(&entities[0], "origin"), Some("0 0 0"));
        assert_eq!(q1_entity_value(&entities[0], "missing"), None);
        let bare = parse_q1_entities("{ classname worldspawn }").unwrap();
        assert_eq!(bare[0].properties.len(), 1);
        assert_eq!(q1_entity_value(&bare[0], "classname"), Some("worldspawn"));
    }

    #[test]
    fn parses_adjacent_braces_and_multiple_entities() {
        let entities = parse_q1_entities("{\"a\"\"b\"}{\"c\"\"d\"}").unwrap();
        assert_eq!(entities.len(), 2);
        assert_eq!(q1_entity_value(&entities[0], "a"), Some("b"));
        assert_eq!(q1_entity_value(&entities[1], "c"), Some("d"));
        let spaced = parse_q1_entities("{ \"a\" \"b\" } { \"c\" \"d\" }").unwrap();
        assert_eq!(spaced.len(), 2);
        assert!(parse_q1_entities("{}").unwrap()[0].properties.is_empty());
    }

    #[test]
    fn quoted_value_may_contain_braces_and_comments() {
        let entities = parse_q1_entities("{ \"msg\" \"} not a close { still inside\" }").unwrap();
        assert_eq!(
            q1_entity_value(&entities[0], "msg"),
            Some("} not a close { still inside")
        );
        let with_comments = parse_q1_entities("{ \"a\" // comment\n \"b\" } // trailing").unwrap();
        assert_eq!(q1_entity_value(&with_comments[0], "a"), Some("b"));
    }

    #[test]
    fn nul_terminates_parsing() {
        let text = "{\"a\"\"b\"}\0{\"c\"\"d\"}";
        let entities = parse_q1_entities(text).unwrap();
        assert_eq!(entities.len(), 1);
        assert_eq!(q1_entity_value(&entities[0], "a"), Some("b"));
    }

    #[test]
    fn duplicate_keys_keep_all_properties_and_last_wins() {
        let entities = parse_q1_entities("{ \"k\" \"first\" \"k\" \"second\" }").unwrap();
        assert_eq!(entities[0].properties.len(), 2);
        assert_eq!(q1_entity_value(&entities[0], "k"), Some("second"));
    }

    #[test]
    fn unterminated_quote_errors() {
        assert_eq!(
            parse_q1_entities("{\"a").unwrap_err(),
            "Entity text:2: unterminated quote"
        );
        let nul_in_quote = "{ \"a\" \"b\0c\" }";
        assert_eq!(
            parse_q1_entities(nul_in_quote).unwrap_err(),
            "Entity text:7: unterminated quote"
        );
    }

    #[test]
    fn structural_errors() {
        assert_eq!(parse_q1_entities("}").unwrap_err(), "Entity text:1: expected opening brace");
        assert_eq!(parse_q1_entities("hello").unwrap_err(), "Entity text:5: expected opening brace");
        assert_eq!(
            parse_q1_entities("{ \"a\" \"b\"").unwrap_err(),
            "Entity text:9: expected key or closing brace"
        );
        assert_eq!(
            parse_q1_entities("{ \"a\" }").unwrap_err(),
            "Entity text:7: expected value for a"
        );
        assert_eq!(
            parse_q1_entities("{ \"a\"").unwrap_err(),
            "Entity text:5: expected value for a"
        );
    }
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
