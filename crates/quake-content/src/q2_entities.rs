// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 spawn entity parsing. Port of `parseQ2Entities`, `inhibitQ2Spawn`, and
//! the field helpers in `src/content/q2/foundation/fields.ts`.

use quake_core::common_parse::{parse_q2_token_with, LegacyParseState};

#[derive(Clone, Debug, PartialEq)]
pub struct Q2SpawnFields {
    pub ordinal: usize,
    pub classname: String,
    pub values: Vec<(String, String)>,
}

impl Q2SpawnFields {
    pub fn get(&self, key: &str) -> Option<&str> {
        self.values
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }
}

/// EOF-or-token split: COM_Parse returns "" for both EOF and an empty quoted
/// token; this wrapper pre-scans so the caller can tell them apart.
enum EntityToken {
    Eof,
    Token(String),
}

fn entity_token(data: &[u8], index: &mut usize, limit: usize) -> EntityToken {
    loop {
        while *index < data.len() && data[*index] > 0 && data[*index] <= 32 {
            *index += 1;
        }
        if *index >= data.len() || data[*index] == 0 {
            return EntityToken::Eof;
        }
        if data[*index] != b'/' || data.get(*index + 1) != Some(&b'/') {
            break;
        }
        while *index < data.len() && data[*index] != 0 && data[*index] != b'\n' {
            *index += 1;
        }
    }
    let mut ps = LegacyParseState {
        data: String::from_utf8_lossy(data).into_owned(),
        index: *index,
    };
    let token = parse_q2_token_with(&mut ps, limit);
    *index = ps.index;
    EntityToken::Token(token)
}

/// ED_NewString: `\n` becomes a newline, any other `\X` keeps the backslash.
fn entity_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Port of `parseQ2Entities`. Token limit is 128 in classic, 512 in rerelease.
pub fn parse_q2_entities(source: &str, rerelease: bool) -> Result<Vec<Q2SpawnFields>, String> {
    let limit = if rerelease { 512 } else { 128 };
    let data = source.as_bytes();
    let mut index = 0usize;
    let mut entities: Vec<Q2SpawnFields> = Vec::new();
    loop {
        let token = entity_token(data, &mut index, limit);
        let EntityToken::Token(token) = token else {
            break;
        };
        if token != "{" {
            return Err(format!(
                "Q2 entity {}: expected opening brace",
                entities.len()
            ));
        }
        let mut values: Vec<(String, String)> = Vec::new();
        loop {
            let key = entity_token(data, &mut index, limit);
            let EntityToken::Token(key) = key else {
                return Err(format!(
                    "Q2 entity {}: EOF without closing brace",
                    entities.len()
                ));
            };
            if key == "}" {
                break;
            }
            let value = entity_token(data, &mut index, limit);
            let EntityToken::Token(value) = value else {
                return Err(format!(
                    "Q2 entity {}: missing value for {}",
                    entities.len(),
                    key
                ));
            };
            if value == "}" {
                return Err(format!(
                    "Q2 entity {}: missing value for {}",
                    entities.len(),
                    key
                ));
            }
            values.push((key.clone(), entity_string(&value)));
        }
        let classname = values
            .iter()
            .find(|(k, _)| k == "classname")
            .map(|(_, v)| v.clone())
            .unwrap_or_default();
        entities.push(Q2SpawnFields {
            ordinal: entities.len(),
            classname,
            values,
        });
    }
    Ok(entities)
}

/// Port of `inhibitQ2Spawn`: whether a spawn field block is inhibited.
pub fn inhibit_q2_spawn(
    fields: &Q2SpawnFields,
    deathmatch: bool,
    rerelease: bool,
    coop: bool,
    skill: i32,
) -> bool {
    if fields.classname == "worldspawn" {
        return false;
    }
    let flags = integer_field(fields, "spawnflags", 0);
    if deathmatch {
        return flags & 2048 != 0;
    }
    if rerelease {
        if coop && flags & 4096 != 0 {
            return true;
        }
        if !coop && flags & 16384 != 0 {
            return true;
        }
    }
    flags
        & (if skill == 0 {
            256
        } else if skill == 1 {
            512
        } else {
            1024
        })
        != 0
}

/// Port of `numberField`.
pub fn number_field(fields: &Q2SpawnFields, key: &str, fallback: f64) -> f64 {
    match fields.get(key) {
        None => fallback,
        Some(value) => quake_core::numeric::native_atof(value),
    }
}

/// Port of `integerField`.
pub fn integer_field(fields: &Q2SpawnFields, key: &str, fallback: i32) -> i32 {
    match fields.get(key) {
        None => fallback,
        Some(value) => quake_core::numeric::native_atoi(value),
    }
}

/// Port of `vectorField`: whitespace-split triples, missing parts are 0.
pub fn vector_field(fields: &Q2SpawnFields, key: &str) -> [f64; 3] {
    let value = fields.get(key).unwrap_or("").trim();
    let mut parts = value.split_whitespace();
    let x = quake_core::numeric::native_atof(parts.next().unwrap_or("0"));
    let y = quake_core::numeric::native_atof(parts.next().unwrap_or("0"));
    let z = quake_core::numeric::native_atof(parts.next().unwrap_or("0"));
    [x, y, z]
}

#[cfg(test)]
mod entities_tests {
    use super::*;

    #[test]
    fn parse_cases() {
        let source =
            "{\nclassname \"worldspawn\"\n}\n{\nclassname \"func_wall\"\norigin \"1 2 3\"\n}\n";
        let entities = parse_q2_entities(source, false).unwrap();
        assert_eq!(entities.len(), 2);
        assert_eq!(entities[0].classname, "worldspawn");
        assert_eq!(entities[1].get("origin"), Some("1 2 3"));
        assert_eq!(entities[0].ordinal, 0);
        // comments skipped
        let entities = parse_q2_entities("// c\n{ \"a\" \"1\" }", false).unwrap();
        assert_eq!(entities.len(), 1);
        // EOF quoted token edge: empty quoted value is a token, not EOF
        let entities = parse_q2_entities("{ \"a\" \"\" }", false).unwrap();
        assert_eq!(entities[0].get("a"), Some(""));
        // backslash-n escape
        let entities = parse_q2_entities("{ \"a\" \"x\\ny\" }", false).unwrap();
        assert_eq!(entities[0].get("a"), Some("x\ny"));
        // errors
        assert!(parse_q2_entities("nope", false).is_err());
        assert!(parse_q2_entities("{ \"a\"", false).is_err());
        assert!(parse_q2_entities("{ \"a\" }", false).is_err());
    }

    #[test]
    fn inhibit_cases() {
        let world = Q2SpawnFields {
            ordinal: 0,
            classname: "worldspawn".into(),
            values: vec![],
        };
        assert!(!inhibit_q2_spawn(&world, true, false, false, 0));
        let f = Q2SpawnFields {
            ordinal: 0,
            classname: "func_wall".into(),
            values: vec![("spawnflags".into(), "2048".into())],
        };
        assert!(inhibit_q2_spawn(&f, true, false, false, 0));
        assert!(!inhibit_q2_spawn(&f, false, false, false, 0));
        let f = Q2SpawnFields {
            ordinal: 0,
            classname: "func_wall".into(),
            values: vec![("spawnflags".into(), "16384".into())],
        };
        assert!(inhibit_q2_spawn(&f, false, true, false, 0));
        assert!(!inhibit_q2_spawn(&f, false, true, true, 0));
        let f = Q2SpawnFields {
            ordinal: 0,
            classname: "func_wall".into(),
            values: vec![("spawnflags".into(), "4096".into())],
        };
        assert!(inhibit_q2_spawn(&f, false, true, true, 0));
        let f = Q2SpawnFields {
            ordinal: 0,
            classname: "func_wall".into(),
            values: vec![("spawnflags".into(), "512".into())],
        };
        assert!(inhibit_q2_spawn(&f, false, false, false, 1));
        assert!(!inhibit_q2_spawn(&f, false, false, false, 0));
    }

    #[test]
    fn field_cases() {
        let f = Q2SpawnFields {
            ordinal: 0,
            classname: "x".into(),
            values: vec![("n".into(), "3.5".into()), ("v".into(), "1 2".into())],
        };
        assert_eq!(number_field(&f, "n", 0.0), 3.5);
        assert_eq!(number_field(&f, "missing", 7.0), 7.0);
        assert_eq!(integer_field(&f, "n", 0), 3);
        assert_eq!(vector_field(&f, "v"), [1.0, 2.0, 0.0]);
        assert_eq!(vector_field(&f, "missing"), [0.0, 0.0, 0.0]);
    }
}
