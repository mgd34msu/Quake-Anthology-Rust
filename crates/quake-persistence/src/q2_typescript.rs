// SPDX-License-Identifier: GPL-2.0-or-later
//! Quake II TypeScript donor save codec.
//! Port of `src/persistence/q2-typescript.ts`. The donor's classic
//! TypeScript game uses this JSON format, distinct from retail native
//! structs.

use crate::save_value::SaveFormatError;
use crate::source_json::{
    parse_source_json, source_number, source_object, write_source_json, SaveNumber, SourceValue,
};

/// Q2 TypeScript game save: root object plus client objects.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2TypeScriptGameSave {
    pub root: SourceValue,
    pub clients: Vec<SourceValue>,
}

/// Q2 TypeScript level save: root, level, and edict slots.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2TypeScriptLevelSave {
    pub root: SourceValue,
    pub level: SourceValue,
    pub edicts: Vec<(i64, SourceValue)>,
}

fn err(path: &str, message: &str) -> SaveFormatError {
    SaveFormatError {
        path: path.to_string(),
        message: message.to_string(),
    }
}

fn get<'a>(fields: &'a [(String, SourceValue)], key: &str) -> Option<&'a SourceValue> {
    fields.iter().find(|(name, _)| name == key).map(|(_, v)| v)
}

/// Decode a TypeScript donor game save.
pub fn decode_q2_typescript_game(text: &str) -> Result<Q2TypeScriptGameSave, SaveFormatError> {
    let parsed = parse_source_json(text)?;
    let root = source_object(Some(&parsed), "q2-typescript")?;
    let stamp = matches!(get(root, "stamp"), Some(SourceValue::Text(stamp)) if stamp == "quake-2-ts:g_save:v1");
    if !stamp {
        return Err(err("stamp", "unsupported TypeScript donor save version"));
    }
    let clients = match get(root, "clients") {
        Some(SourceValue::Array(clients)) => clients,
        _ => return Err(err("clients", "expected source client array")),
    };
    let mut decoded = Vec::new();
    for (index, client) in clients.iter().enumerate() {
        source_object(Some(client), &format!("clients[{index}]"))?;
        decoded.push(client.clone());
    }
    Ok(Q2TypeScriptGameSave {
        root: parsed,
        clients: decoded,
    })
}

/// Encode a TypeScript donor game save.
pub fn encode_q2_typescript_game(save: &Q2TypeScriptGameSave) -> String {
    let root = source_object(Some(&save.root), "q2-typescript").expect("root is an object");
    let mut fields: Vec<(String, SourceValue)> = root
        .iter()
        .filter(|(name, _)| name != "clients")
        .cloned()
        .collect();
    fields.push((
        "clients".to_string(),
        SourceValue::Array(save.clients.clone()),
    ));
    write_source_json(&SourceValue::Object(fields))
}

/// Decode a TypeScript donor level save.
pub fn decode_q2_typescript_level(text: &str) -> Result<Q2TypeScriptLevelSave, SaveFormatError> {
    let parsed = parse_source_json(text)?;
    let root = source_object(Some(&parsed), "q2-typescript")?;
    let level = source_object(get(root, "level"), "level")?
        .to_vec();
    let edicts = match get(root, "edicts") {
        Some(SourceValue::Array(edicts)) => edicts,
        _ => return Err(err("edicts", "expected source entity array")),
    };
    let mut decoded = Vec::new();
    for (offset, value) in edicts.iter().enumerate() {
        let record = source_object(Some(value), &format!("edicts[{offset}]"))?;
        if get(record, "index").is_none() {
            return Err(err("edicts.index", "missing source entity slot"));
        }
        let index = source_number(
            get(record, "index"),
            &format!("edicts[{offset}].index"),
            0.0,
        )?;
        if !index.is_finite() || index.fract() != 0.0 || index < 0.0 || index > 9_007_199_254_740_991.0 {
            return Err(err("edicts.index", "invalid source entity slot"));
        }
        let data = source_object(get(record, "data"), &format!("edicts[{offset}].data"))?.to_vec();
        decoded.push((index as i64, SourceValue::Object(data)));
    }
    Ok(Q2TypeScriptLevelSave {
        root: parsed,
        level: SourceValue::Object(level),
        edicts: decoded,
    })
}

/// Encode a TypeScript donor level save.
pub fn encode_q2_typescript_level(save: &Q2TypeScriptLevelSave) -> String {
    let root = source_object(Some(&save.root), "q2-typescript").expect("root is an object");
    let mut fields: Vec<(String, SourceValue)> = root
        .iter()
        .filter(|(name, _)| name != "level" && name != "edicts")
        .cloned()
        .collect();
    fields.push(("level".to_string(), save.level.clone()));
    fields.push((
        "edicts".to_string(),
        SourceValue::Array(
            save.edicts
                .iter()
                .map(|(index, data)| {
                    SourceValue::Object(vec![
                        ("index".to_string(), SourceValue::Number(SaveNumber { text: index.to_string() })),
                        ("data".to_string(), data.clone()),
                    ])
                })
                .collect(),
        ),
    ));
    write_source_json(&SourceValue::Object(fields))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn game_round_trips() {
        let text = r#"{"stamp":"quake-2-ts:g_save:v1","clients":[{"name":"player"}],"skill":1}"#;
        let save = decode_q2_typescript_game(text).unwrap();
        assert_eq!(save.clients.len(), 1);
        let encoded = encode_q2_typescript_game(&save);
        let again = decode_q2_typescript_game(&encoded).unwrap();
        assert_eq!(again.clients, save.clients);
        assert_eq!(encode_q2_typescript_game(&again), encoded);
        let bad = r#"{"stamp":"other","clients":[]}"#;
        assert_eq!(
            decode_q2_typescript_game(bad).unwrap_err().path,
            "stamp"
        );
        let missing = r#"{"stamp":"quake-2-ts:g_save:v1"}"#;
        assert_eq!(
            decode_q2_typescript_game(missing).unwrap_err().path,
            "clients"
        );
    }

    #[test]
    fn level_round_trips() {
        let text = r#"{"level":{"name":"base1"},"edicts":[{"index":7,"data":{"origin":[0,0,0]}}]}"#;
        let save = decode_q2_typescript_level(text).unwrap();
        assert_eq!(save.edicts.len(), 1);
        assert_eq!(save.edicts[0].0, 7);
        let encoded = encode_q2_typescript_level(&save);
        let again = decode_q2_typescript_level(&encoded).unwrap();
        assert_eq!(again.edicts[0].0, 7);
        assert_eq!(encode_q2_typescript_level(&again), encoded);
        let bad = r#"{"level":{},"edicts":[{"index":-1,"data":{}}]}"#;
        assert_eq!(
            decode_q2_typescript_level(bad).unwrap_err().path,
            "edicts.index"
        );
        let bad2 = r#"{"level":{},"edicts":[{"data":{}}]}"#;
        assert_eq!(
            decode_q2_typescript_level(bad2).unwrap_err().path,
            "edicts.index"
        );
    }
}
