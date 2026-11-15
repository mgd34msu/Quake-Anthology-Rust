// SPDX-License-Identifier: GPL-2.0-or-later
//! Classic Windows guest save checkpoint.
//! Port of `encodeQ2ClassicOriginalSave`/`decodeQ2ClassicOriginalSave`
//! from `src/persistence/q2-classic-guest.ts` (the checkpoint half; the
//! `ClassicOriginalSaveFiles` Windows overlay needs the guest runtime).

use crate::execution::{read_module, ModuleIdentity};
use crate::save_value::{decode_checkpoint_value, encode_checkpoint_value, SaveFormatError, SaveReader};

/// The module + map a classic save belongs to.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2ClassicOriginalIdentity {
    pub module: ModuleIdentity,
    pub map: String,
}

/// One level's configstrings and portals.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2ClassicLevelState {
    pub configstrings: Vec<(i64, String)>,
    pub portals: Vec<(i64, bool)>,
}

/// The original server state: level state plus the encoded cvar registry.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2ClassicOriginalServerState {
    pub configstrings: Vec<(i64, String)>,
    pub portals: Vec<(i64, bool)>,
    pub cvars: Vec<u8>,
}

/// One visited level.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2ClassicVisitedLevel {
    pub configstrings: Vec<(i64, String)>,
    pub portals: Vec<(i64, bool)>,
    pub map: String,
    pub level: Vec<u8>,
}

/// Files written by the selected DLL's API 3 callbacks, not a suspended
/// Windows process.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2ClassicOriginalSave {
    pub module: ModuleIdentity,
    pub map: String,
    pub autosave: bool,
    pub server: Q2ClassicOriginalServerState,
    pub game: Vec<u8>,
    /// The current map's `MAP.sav`, or `None` when the map was entered
    /// but never written.
    pub level: Option<Vec<u8>>,
    pub visited_levels: Vec<Q2ClassicVisitedLevel>,
}

/// A provider checkpoint record wrapping the save.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2ClassicOriginalRecord {
    pub provider: String,
    pub schema: String,
    pub version: i64,
    pub bytes: Vec<u8>,
}

/// The native-original schema of the selected module.
pub const NATIVE_SCHEMA: &str = "q2:classic-native-original";
/// Format version written today.
pub const NATIVE_VERSION: i64 = 2;

fn err(path: &str, message: &str) -> SaveFormatError {
    SaveFormatError {
        path: path.to_string(),
        message: message.to_string(),
    }
}

fn validate_level_state(state: &Q2ClassicLevelState) -> Result<(), SaveFormatError> {
    let mut seen = std::collections::HashSet::new();
    for (index, _) in &state.configstrings {
        if !seen.insert(*index) || *index < 0 || *index >= 2080 {
            return Err(err("q2.classic-native-original", "Invalid classic native level metadata"));
        }
    }
    let mut seen = std::collections::HashSet::new();
    for (portal, _) in &state.portals {
        if !seen.insert(*portal) || *portal < 0 || *portal >= 1024 {
            return Err(err("q2.classic-native-original", "Invalid classic native level metadata"));
        }
    }
    Ok(())
}

fn validate(save: &Q2ClassicOriginalSave, expected: &Q2ClassicOriginalIdentity) -> Result<(), SaveFormatError> {
    if save.module != expected.module || save.map != expected.map {
        return Err(err(
            "q2.classic-native-original",
            "Classic native save differs from the selected module, ABI or map",
        ));
    }
    validate_level_state(&Q2ClassicLevelState {
        configstrings: save.server.configstrings.clone(),
        portals: save.server.portals.clone(),
    })?;
    if save.server.cvars.is_empty() {
        return Err(err("q2.classic-native-original", "Invalid classic native server state"));
    }
    let mut visited = std::collections::HashSet::new();
    for level in &save.visited_levels {
        let bad_map = !level.map.starts_with("maps/")
            || !level.map.ends_with(".bsp")
            || level.map.chars().any(|c| c <= '\u{1f}' || c == '\u{7f}' || c == '\\' || c == ':')
            || level.map.len() <= 9
            || level
                .map
                .split('/')
                .any(|part| part.is_empty() || part == "." || part == "..")
            || level.map == save.map
            || visited.contains(&level.map)
            || level.level.is_empty();
        if bad_map {
            return Err(err("q2.classic-native-original", "Invalid classic native visited level"));
        }
        validate_level_state(&Q2ClassicLevelState {
            configstrings: level.configstrings.clone(),
            portals: level.portals.clone(),
        })?;
        visited.insert(level.map.clone());
    }
    decode_checkpoint_value(&save.server.cvars)?;
    if save.game.is_empty() || save.level.as_ref().is_some_and(|level| level.is_empty()) {
        return Err(err(
            "q2.classic-native-original",
            "Classic native save requires its original game file",
        ));
    }
    Ok(())
}

/// Encode a classic native save.
pub fn encode_q2_classic_original_save(
    save: &Q2ClassicOriginalSave,
) -> Result<Q2ClassicOriginalRecord, SaveFormatError> {
    validate(
        save,
        &Q2ClassicOriginalIdentity {
            module: save.module.clone(),
            map: save.map.clone(),
        },
    )?;
    Ok(Q2ClassicOriginalRecord {
        provider: save.module.id.clone(),
        schema: NATIVE_SCHEMA.to_string(),
        version: NATIVE_VERSION,
        bytes: encode_checkpoint_value(&save_value(save))?,
    })
}

/// Decode a classic native save.
pub fn decode_q2_classic_original_save(
    record: &Q2ClassicOriginalRecord,
    expected: &Q2ClassicOriginalIdentity,
) -> Result<Q2ClassicOriginalSave, SaveFormatError> {
    if record.schema != NATIVE_SCHEMA
        || (record.version != 1 && record.version != 2)
        || record.provider != expected.module.id
    {
        return Err(err("q2.classic-native-original", "Unsupported classic native source save provider"));
    }
    let value = decode_checkpoint_value(&record.bytes)?;
    let reader = SaveReader::with_path(&value, "q2.classic-native-original");
    {
        let api = reader.field("api")?;
        api.field("kind")?.literal_string("q2-classic-game")?;
        api.field("version")?.literal_i64(3)?;
    }
    reader.field("abi")?.literal_string("windows-i386")?;
    let server_reader = reader.field("server")?;
    let server = Q2ClassicOriginalServerState {
        configstrings: read_level_entries(&server_reader)?,
        portals: Vec::new(),
        cvars: server_reader.field("cvars")?.bytes()?,
    };
    let server = Q2ClassicOriginalServerState {
        configstrings: server.configstrings,
        portals: read_portal_entries(&server_reader)?,
        cvars: server.cvars,
    };
    let visits = reader.field("visitedLevels")?;
    let visited_levels = if visits.raw().is_none() {
        Vec::new()
    } else {
        visits.list(|entry| {
            entry.field("version")?.literal_i64(1)?;
            Ok(Q2ClassicVisitedLevel {
                configstrings: read_level_entries(&entry)?,
                portals: read_portal_entries(&entry)?,
                map: entry.field("map")?.string()?,
                level: entry.field("level")?.bytes()?,
            })
        })?
    };
    let level = if record.version == 1 {
        Some(reader.field("level")?.bytes()?)
    } else {
        reader.field("level")?.nullable(|v| v.bytes())?
    };
    let save = Q2ClassicOriginalSave {
        module: read_module(&reader.field("module")?)?,
        map: reader.field("map")?.string()?,
        autosave: reader.field("autosave")?.boolean()?,
        server,
        game: reader.field("game")?.bytes()?,
        level,
        visited_levels,
    };
    validate(&save, expected)?;
    Ok(save)
}

fn read_level_entries(reader: &SaveReader<'_>) -> Result<Vec<(i64, String)>, SaveFormatError> {
    reader.field("configstrings")?.list(|entry| {
        Ok((
            entry.field("index")?.integer(0)?,
            entry.field("value")?.string()?,
        ))
    })
}

fn read_portal_entries(reader: &SaveReader<'_>) -> Result<Vec<(i64, bool)>, SaveFormatError> {
    reader.field("portals")?.list(|entry| {
        Ok((
            entry.field("portal")?.integer(0)?,
            entry.field("open")?.boolean()?,
        ))
    })
}

fn save_value(save: &Q2ClassicOriginalSave) -> serde_json::Value {
    use serde_json::json;
    fn level(state: &Q2ClassicLevelState) -> serde_json::Value {
        json!({
            "configstrings": state.configstrings.iter().map(|(index, value)| json!({
                "index": index, "value": value,
            })).collect::<Vec<_>>(),
            "portals": state.portals.iter().map(|(portal, open)| json!({
                "portal": portal, "open": open,
            })).collect::<Vec<_>>(),
        })
    }
    fn module(module: &ModuleIdentity) -> serde_json::Value {
        json!({
            "id": module.id,
            "artifactPath": module.artifact_path,
            "digest": module.digest,
            "revision": module.revision,
        })
    }
    json!({
        "module": module(&save.module),
        "map": save.map,
        "api": {"kind": "q2-classic-game", "version": 3},
        "abi": "windows-i386",
        "autosave": save.autosave,
        "server": {
            "configstrings": save.server.configstrings.iter().map(|(index, value)| json!({
                "index": index, "value": value,
            })).collect::<Vec<_>>(),
            "portals": save.server.portals.iter().map(|(portal, open)| json!({
                "portal": portal, "open": open,
            })).collect::<Vec<_>>(),
            "cvars": crate::save_value::bytes_json(&save.server.cvars),
        },
        "game": crate::save_value::bytes_json(&save.game),
        "level": match &save.level {
            Some(level) => crate::save_value::bytes_json(level),
            None => serde_json::Value::Null,
        },
        "visitedLevels": save.visited_levels.iter().map(|entry| json!({
            "version": 1,
            "configstrings": entry.configstrings.iter().map(|(index, value)| json!({
                "index": index, "value": value,
            })).collect::<Vec<_>>(),
            "portals": entry.portals.iter().map(|(portal, open)| json!({
                "portal": portal, "open": open,
            })).collect::<Vec<_>>(),
            "map": entry.map,
            "level": crate::save_value::bytes_json(&entry.level),
        })).collect::<Vec<_>>(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn identity() -> Q2ClassicOriginalIdentity {
        Q2ClassicOriginalIdentity {
            module: ModuleIdentity {
                id: "q2:classic".to_string(),
                artifact_path: "game.dll".to_string(),
                digest: format!("sha256:{}", "a".repeat(64)),
                revision: "3".to_string(),
            },
            map: "maps/base1.bsp".to_string(),
        }
    }

    fn sample() -> Q2ClassicOriginalSave {
        let identity = identity();
        let cvars = encode_checkpoint_value(&serde_json::json!({"variables": []})).unwrap();
        Q2ClassicOriginalSave {
            module: identity.module.clone(),
            map: identity.map.clone(),
            autosave: false,
            server: Q2ClassicOriginalServerState {
                configstrings: vec![(0, "base1".to_string())],
                portals: vec![(1, true)],
                cvars,
            },
            game: vec![1, 2, 3],
            level: Some(vec![4, 5]),
            visited_levels: vec![Q2ClassicVisitedLevel {
                configstrings: vec![],
                portals: vec![],
                map: "maps/base2.bsp".to_string(),
                level: vec![6],
            }],
        }
    }

    #[test]
    fn round_trip() {
        let save = sample();
        let record = encode_q2_classic_original_save(&save).unwrap();
        assert_eq!(record.provider, "q2:classic");
        assert_eq!(record.version, 2);
        let decoded = decode_q2_classic_original_save(&record, &identity()).unwrap();
        assert_eq!(decoded, save);
    }

    #[test]
    fn invalid_saves_rejected() {
        let mut bad = sample();
        bad.server.cvars = vec![];
        assert!(encode_q2_classic_original_save(&bad).is_err());
        let mut bad = sample();
        bad.visited_levels[0].map = "maps/base1.bsp".to_string();
        assert!(encode_q2_classic_original_save(&bad).is_err());
        let mut bad = sample();
        bad.server.portals.push((1024, true));
        assert!(encode_q2_classic_original_save(&bad).is_err());
    }
}
