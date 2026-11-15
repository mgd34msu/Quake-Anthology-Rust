// SPDX-License-Identifier: GPL-2.0-or-later
//! Rerelease Quake II save pak assembly.
//! Port of `src/app/bootstrap/simulation/native-q2-rerelease-pak.ts`
//! (`q2RereleasePakEntries`, `q2RereleasePak`, `readQ2RereleasePak`).

use std::collections::HashSet;

use quake_persistence::kex_q2_save::{pack_kex_q2_save_archive, parse_kex_q2_save_archive, KexQ2SaveArchive};
use quake_persistence::q2_containers::{
    decode_q2_rerelease_level_metadata, encode_q2_rerelease_level_metadata, encode_q2_rerelease_server,
    rerelease_portal_bytes, rerelease_portals_from, Q2LevelMetadata, Q2RereleaseServerSave,
};
use quake_persistence::q2_rerelease_native_save::{
    read_rerelease_source_save, Q2RereleaseLevelState, Q2RereleaseNativeImport, Q2RereleaseNativeSave,
    Q2RereleaseVisitedLevel, RereleaseSourceSave,
};
use quake_persistence::q2_save_folder::q2_latched_cvars;
use quake_persistence::q2_slot_name::{parse_q2_map_command, q2_level_name, q2_map_command};
use quake_persistence::save_value::{bytes_json, SaveFormatError, SaveReader};
use serde_json::{json, Value};

fn error(path: &str, message: &str) -> SaveFormatError {
    SaveFormatError {
        path: path.to_string(),
        message: message.to_string(),
    }
}

/// `q2RereleasePakEntries`.
pub fn q2_rerelease_pak_entries(
    save: &Q2RereleaseNativeSave,
    spawn_point: &str,
    now_seconds: i64,
    portal_count: &dyn Fn(&str) -> Result<usize, SaveFormatError>,
) -> Result<Vec<(String, Vec<u8>)>, SaveFormatError> {
    let level_name = q2_level_name(&save.map).map_err(|message| error("q2-kex", &message))?;
    let cvars = q2_latched_cvars(&save.server_cvars)?;
    let comment = save
        .server
        .configstrings
        .iter()
        .find(|(index, _)| *index == 0)
        .map(|(_, value)| value.clone())
        .unwrap_or_else(|| level_name.clone());
    let server = encode_q2_rerelease_server(&Q2RereleaseServerSave {
        timestamp: now_seconds as u64,
        kind: if save.autosave { 1 } else { 0 },
        comment,
        map_command: q2_map_command(&save.map, spawn_point).map_err(|message| error("q2-kex", &message))?,
        cvars,
    })?;
    let mut entries = vec![
        ("game.ssv".to_string(), save.game.native.clone()),
        ("server.ssv".to_string(), server),
    ];
    if let Some(level) = &save.level {
        let name = q2_level_name(&save.map).map_err(|message| error("q2-kex", &message))?;
        entries.push((format!("{name}.sav"), level.native.clone()));
        entries.push((format!("{name}.sv2"), encode_q2_rerelease_level_metadata(&metadata(&save.server, portal_count, &save.map)?)?));
    }
    for visited in &save.visited_levels {
        let name = q2_level_name(&visited.map).map_err(|message| error("q2-kex", &message))?;
        entries.push((format!("{name}.sav"), visited.level.native.clone()));
        entries.push((format!("{name}.sv2"), encode_q2_rerelease_level_metadata(&metadata(&visited.state, portal_count, &visited.map)?)?));
    }
    Ok(entries)
}

fn metadata(
    state: &Q2RereleaseLevelState,
    portal_count: &dyn Fn(&str) -> Result<usize, SaveFormatError>,
    map: &str,
) -> Result<Q2LevelMetadata, SaveFormatError> {
    let portals: Vec<(usize, bool)> = state
        .portals
        .iter()
        .map(|(portal, open)| (*portal as usize, *open))
        .collect();
    Ok(Q2LevelMetadata {
        configstrings: state
            .configstrings
            .iter()
            .map(|(index, value)| (*index as usize, value.clone()))
            .collect(),
        portal_bytes: rerelease_portal_bytes(&portals, portal_count(map)?)?,
    })
}

/// `q2RereleasePak`.
pub fn q2_rerelease_pak(
    save: &Q2RereleaseNativeSave,
    spawn_point: &str,
    now_seconds: i64,
    portal_count: &dyn Fn(&str) -> Result<usize, SaveFormatError>,
) -> Result<Vec<u8>, SaveFormatError> {
    pack_kex_q2_save_archive(&q2_rerelease_pak_entries(save, spawn_point, now_seconds, portal_count)?)
}

fn source(bytes: &[u8]) -> Result<RereleaseSourceSave, SaveFormatError> {
    let value = json!({
        "native": bytes_json(bytes),
        "deferredDamage": serde_json::Value::Array(Vec::new()),
        "projections": serde_json::Value::Array(Vec::new()),
    });
    read_rerelease_source_save(&SaveReader::with_path(&value, "q2-kex.json"))
}

fn pair<'a>(
    archive: &'a KexQ2SaveArchive,
    name: &str,
) -> Result<(Vec<u8>, Q2LevelMetadata), SaveFormatError> {
    let stem = format!("{}.sav", name.to_lowercase());
    let metadata_name = format!("{}.sv2", name.to_lowercase());
    let level = archive
        .entries
        .iter()
        .find(|(entry, _)| entry == &stem)
        .map(|(_, bytes)| bytes.clone())
        .ok_or_else(|| error("q2-kex", &format!("level {name} needs both its .sav and .sv2 entries")))?;
    let metadata = archive
        .entries
        .iter()
        .find(|(entry, _)| entry == &metadata_name)
        .map(|(_, bytes)| bytes)
        .ok_or_else(|| error("q2-kex", &format!("level {name} needs both its .sav and .sv2 entries")))?;
    Ok((level, decode_q2_rerelease_level_metadata(metadata)?))
}

fn level_state(metadata: &Q2LevelMetadata) -> Q2RereleaseLevelState {
    Q2RereleaseLevelState {
        configstrings: metadata
            .configstrings
            .iter()
            .map(|(index, value)| (*index as i64, value.clone()))
            .collect(),
        portals: rerelease_portals_from(&metadata.portal_bytes)
            .into_iter()
            .map(|(portal, open)| (portal as i64, open))
            .collect(),
    }
}

/// `readQ2RereleasePak`.
pub fn read_q2_rerelease_pak(compressed: &[u8]) -> Result<Q2RereleaseNativeImport, SaveFormatError> {
    let archive = parse_kex_q2_save_archive(compressed)?;
    let game_bytes = archive
        .entries
        .iter()
        .find(|(name, _)| name == "game.ssv")
        .map(|(_, bytes)| bytes.clone())
        .ok_or_else(|| error("q2-kex", "save archive has no game.ssv"))?;
    let resume = parse_q2_map_command(&archive.server.map_command).map_err(|message| error("q2-kex", &message))?;
    let resume_name = resume
        .map
        .strip_prefix("maps/")
        .unwrap_or(&resume.map);
    let resume_name = resume_name.strip_suffix(".bsp").unwrap_or(resume_name);
    let mut stems = HashSet::new();
    for name in &archive.files {
        if name == "game.ssv" || name == "server.ssv" || name.starts_with('.') {
            continue;
        }
        let extension = if name.ends_with(".sav") {
            Some(".sav")
        } else if name.ends_with(".sv2") {
            Some(".sv2")
        } else {
            None
        };
        let Some(extension) = extension else {
            return Err(error("q2-kex", &format!("save archive holds an unknown entry {name}")));
        };
        let stem = &name[..name.len() - extension.len()];
        if stem.is_empty() {
            return Err(error("q2-kex", &format!("save archive holds an unknown entry {name}")));
        }
        stems.insert(stem.to_string());
    }
    let mut stems: Vec<String> = stems.into_iter().collect();
    stems.sort();
    let mut visited_levels = Vec::new();
    let mut current = None;
    for stem in stems {
        let (level, metadata) = pair(&archive, &stem)?;
        if stem == resume_name.to_lowercase() {
            current = Some((level, metadata));
        } else {
            visited_levels.push(Q2RereleaseVisitedLevel {
                version: 1,
                map: format!("maps/{stem}.bsp"),
                level: source(&level)?,
                state: level_state(&metadata),
            });
        }
    }
    let level = match current.clone() {
        Some((level_bytes, _)) => Some(source(&level_bytes)?),
        None => None,
    };
    let (configstrings, portals) = match current {
        Some((_, metadata)) => {
            let state = level_state(&metadata);
            (state.configstrings, state.portals)
        }
        None => (Vec::new(), Vec::new()),
    };
    Ok(Q2RereleaseNativeImport {
        map: resume.map,
        spawn_point: resume.spawn_point,
        autosave: archive.server.kind == 1,
        latched_cvars: archive
            .server
            .cvars
            .iter()
            .map(|cvar| (cvar.name.clone(), cvar.value.clone()))
            .collect(),
        server: Q2RereleaseLevelState { configstrings, portals },
        game: source(&game_bytes)?,
        level,
        visited_levels,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_persistence::q2_containers::SavedCvar;
    use quake_persistence::q2_rerelease_native_save::{Q2RereleaseLevelState, RereleaseSourceSave};
    use quake_persistence::save_value::encode_checkpoint_value;
    use serde_json::json;

    fn source_save() -> RereleaseSourceSave {
        RereleaseSourceSave {
            native: b"{\"a\":1}".to_vec(),
            deferred_damage: Vec::new(),
            projections: Vec::new(),
        }
    }

    fn cvars_record() -> Vec<u8> {
        encode_checkpoint_value(&json!({
            "dialect": "q2-rerelease",
            "variables": [
                {"name":"skill","value":"2","resetValue":"2","flags":16,"modified":true,"modificationCount":1,"numericValue":2.0,"integerValue":2},
                {"name":"host","value":"x","resetValue":"x","flags":1,"modified":false,"modificationCount":0,"numericValue":0.0,"integerValue":0}
            ],
            "order": ["host", "skill"]
        }))
        .unwrap()
    }

    fn save() -> Q2RereleaseNativeSave {
        Q2RereleaseNativeSave {
            module: quake_persistence::execution::ModuleIdentity {
                id: "game".to_string(),
                artifact_path: String::new(),
                digest: String::new(),
                revision: String::new(),
            },
            map: "maps/base1.bsp".to_string(),
            autosave: true,
            server_cvars: cvars_record(),
            server: Q2RereleaseLevelState {
                configstrings: vec![(0, "Base 1".to_string())],
                portals: vec![(0, true)],
            },
            game: source_save(),
            level: Some(source_save()),
            visited_levels: Vec::new(),
        }
    }

    #[test]
    fn pak_round_trip() {
        let portal_count = |_: &str| Ok(1);
        let pak = q2_rerelease_pak(&save(), "home", 123, &portal_count).unwrap();
        let import = read_q2_rerelease_pak(&pak).unwrap();
        assert_eq!(import.map, "maps/base1.bsp");
        assert_eq!(import.spawn_point, "home");
        assert_eq!(import.autosave, true);
        assert_eq!(import.latched_cvars, vec![("skill".to_string(), "2".to_string())]);
        assert_eq!(import.level, Some(source_save()));
        assert_eq!(import.visited_levels.len(), 0);
    }

    #[test]
    fn pack_entries_are_deterministic() {
        let portal_count = |_: &str| Ok(1);
        let entries = q2_rerelease_pak_entries(&save(), "home", 123, &portal_count).unwrap();
        let names: Vec<&str> = entries.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(names, ["game.ssv", "server.ssv", "base1.sav", "base1.sv2"]);
        let _ = SavedCvar { name: "x".to_string(), value: "y".to_string() };
    }
}
