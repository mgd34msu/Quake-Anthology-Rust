// SPDX-License-Identifier: GPL-2.0-or-later
//! Quake entity block parsing.
//! Pure core of `parseEntities` from `src/core/common-parse.ts`:
//! brace-delimited entity maps of key/value pairs, over the ported
//! common tokenizer.

use crate::common_tokenizer::Tokenizer;
use std::collections::HashMap;

/// `parseEntities`.
pub fn parse_entities(text: &str, name: &str) -> Result<Vec<HashMap<String, String>>, String> {
    let mut tokenizer = Tokenizer::new(text, name);
    let mut entities = Vec::new();
    loop {
        let opening = match tokenizer.next(true)? {
            Some(token) => token,
            None => return Ok(entities),
        };
        if opening.value != "{" {
            return Err(format!("{}:{}:{}: expected \"{{", tokenizer.name(), opening.line, opening.column));
        }
        let mut entity: HashMap<String, String> = HashMap::new();
        loop {
            let key = match tokenizer.next(true)? {
                Some(token) => token,
                None => return Err(format!("{}:{}:{}: expected key or \"}}\"", tokenizer.name(), tokenizer.line(), tokenizer.column())),
            };
            if key.value == "}" {
                break;
            }
            let value = match tokenizer.next(false)? {
                Some(token) => token,
                None => return Err(format!("{}:{}:{}: missing value for entity key \"{}\"", tokenizer.name(), tokenizer.line(), tokenizer.column(), key.value)),
            };
            if value.value == "}" {
                return Err(format!("{}:{}:{}: missing value for entity key \"{}\"", tokenizer.name(), value.line, value.column, key.value));
            }
            entity.insert(key.value, value.value);
        }
        entities.push(entity);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(map: &HashMap<String, String>) -> Vec<&str> {
        let mut keys: Vec<&str> = map.keys().map(String::as_str).collect();
        keys.sort();
        keys
    }

    #[test]
    fn single_entity_parses() {
        let entities = parse_entities("{ \"classname\" \"point\" \"origin\" \"0 0 0\" }", "<entities>").unwrap();
        assert_eq!(entities.len(), 1);
        assert_eq!(entities[0]["classname"], "point");
        assert_eq!(entities[0]["origin"], "0 0 0");
    }

    #[test]
    fn multiple_entities_and_comments() {
        let text = "{ a \"1\" } // done\n{ b \"2\" }";
        let entities = parse_entities(text, "<entities>").unwrap();
        assert_eq!(entities.len(), 2);
        assert_eq!(entities[1]["b"], "2");
    }

    #[test]
    fn malformed_inputs_error() {
        assert!(parse_entities("not-brace", "<entities>").is_err());
        assert!(parse_entities("{ key }", "<entities>").is_err());
        assert!(parse_entities("{ key \"value\"", "<entities>").is_err());
    }

    #[test]
    fn quoted_values_with_braces() {
        let entities = parse_entities("{ msg \"} not a close\" }", "<entities>").unwrap();
        assert_eq!(entities[0]["msg"], "} not a close");
    }
}
