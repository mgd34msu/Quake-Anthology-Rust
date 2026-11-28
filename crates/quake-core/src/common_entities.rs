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
            return Err(format!(
                "{}:{}:{}: expected \"{{",
                tokenizer.name(),
                opening.line,
                opening.column
            ));
        }
        let mut entity: HashMap<String, String> = HashMap::new();
        loop {
            let key = match tokenizer.next(true)? {
                Some(token) => token,
                None => {
                    return Err(format!(
                        "{}:{}:{}: expected key or \"}}\"",
                        tokenizer.name(),
                        tokenizer.line(),
                        tokenizer.column()
                    ))
                }
            };
            if key.value == "}" {
                break;
            }
            let value = match tokenizer.next(false)? {
                Some(token) => token,
                None => {
                    return Err(format!(
                        "{}:{}:{}: missing value for entity key \"{}\"",
                        tokenizer.name(),
                        tokenizer.line(),
                        tokenizer.column(),
                        key.value
                    ))
                }
            };
            if value.value == "}" {
                return Err(format!(
                    "{}:{}:{}: missing value for entity key \"{}\"",
                    tokenizer.name(),
                    value.line,
                    value.column,
                    key.value
                ));
            }
            entity.insert(key.value, value.value);
        }
        entities.push(entity);
    }
}
