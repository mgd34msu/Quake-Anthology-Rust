// SPDX-License-Identifier: GPL-2.0-or-later
//! Rerelease Quake II save pak assembly.
//! Port of `src/app/bootstrap/simulation/native-q2-rerelease-pak.ts`
//! (`Q2RereleasePakContext`, `q2RereleasePakEntries`, `q2RereleasePak`,
//! `readQ2RereleasePak`).

use std::collections::HashSet;

use quake_persistence::kex_q2_save::{
    pack_kex_q2_save_archive, parse_kex_q2_save_archive, KexQ2SaveArchive,
};
use quake_persistence::q2_containers::{
    decode_q2_rerelease_level_metadata, encode_q2_rerelease_level_metadata,
    encode_q2_rerelease_server, rerelease_portal_bytes, rerelease_portals_from, Q2LevelMetadata,
    Q2RereleaseServerSave,
};
use quake_persistence::q2_rerelease_native_save::{
    read_rerelease_source_save, Q2RereleaseLevelState, Q2RereleaseNativeImport,
    Q2RereleaseNativeSave, Q2RereleaseVisitedLevel, RereleaseSourceSave,
};
use quake_persistence::q2_save_folder::q2_latched_cvars;
use quake_persistence::q2_slot_name::{parse_q2_map_command, q2_level_name, q2_map_command};
use quake_persistence::save_value::{bytes_json, SaveFormatError, SaveReader};
use serde_json::json;

fn error(path: &str, message: &str) -> SaveFormatError {
    SaveFormatError {
        path: path.to_string(),
        message: message.to_string(),
    }
}

/// `Q2RereleasePakContext` in TS: the spawn point to resume from,
/// the save time, and the area portal count seam the engine checks
/// on load. The TS `now: Date` is reduced to Unix seconds
/// (`Math.floor(now.getTime() / 1000)`) as in
/// `Q2NativeSaveRequest` in `app_q2_native_saves_live.rs`, and
/// `portalCount(map)` is synchronous here as in
/// [`crate::native_q2_rerelease_pak`]. The engine's own portal
/// comparison stays a host remainder behind the
/// [`crate::app_q2_native_saves_live::Q2NativeSaveHost`] trait;
/// no host effect is faked here.
pub struct Q2RereleasePakContext<'a> {
    /// `spawnPoint` in TS: the map command's resume spawn point.
    pub spawn_point: &'a str,
    /// `now` in TS, reduced to Unix seconds.
    pub now_seconds: i64,
    /// `portalCount(map)` in TS: the area portal count of a map.
    pub portal_count: &'a dyn Fn(&str) -> Result<usize, SaveFormatError>,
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
        map_command: q2_map_command(&save.map, spawn_point)
            .map_err(|message| error("q2-kex", &message))?,
        cvars,
    })?;
    let mut entries = vec![
        ("game.ssv".to_string(), save.game.native.clone()),
        ("server.ssv".to_string(), server),
    ];
    if let Some(level) = &save.level {
        let name = q2_level_name(&save.map).map_err(|message| error("q2-kex", &message))?;
        entries.push((format!("{name}.sav"), level.native.clone()));
        entries.push((
            format!("{name}.sv2"),
            encode_q2_rerelease_level_metadata(&metadata(&save.server, portal_count, &save.map)?)?,
        ));
    }
    for visited in &save.visited_levels {
        let name = q2_level_name(&visited.map).map_err(|message| error("q2-kex", &message))?;
        entries.push((format!("{name}.sav"), visited.level.native.clone()));
        entries.push((
            format!("{name}.sv2"),
            encode_q2_rerelease_level_metadata(&metadata(
                &visited.state,
                portal_count,
                &visited.map,
            )?)?,
        ));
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
    pack_kex_q2_save_archive(&q2_rerelease_pak_entries(
        save,
        spawn_point,
        now_seconds,
        portal_count,
    )?)
}

fn source(bytes: &[u8]) -> Result<RereleaseSourceSave, SaveFormatError> {
    let value = json!({
        "native": bytes_json(bytes),
        "deferredDamage": serde_json::Value::Array(Vec::new()),
        "projections": serde_json::Value::Array(Vec::new()),
    });
    read_rerelease_source_save(&SaveReader::with_path(&value, "q2-kex.json"))
}

fn pair(
    archive: &KexQ2SaveArchive,
    name: &str,
) -> Result<(Vec<u8>, Q2LevelMetadata), SaveFormatError> {
    let stem = format!("{}.sav", name.to_lowercase());
    let metadata_name = format!("{}.sv2", name.to_lowercase());
    let level = archive
        .entries
        .iter()
        .find(|(entry, _)| entry == &stem)
        .map(|(_, bytes)| bytes.clone())
        .ok_or_else(|| {
            error(
                "q2-kex",
                &format!("level {name} needs both its .sav and .sv2 entries"),
            )
        })?;
    let metadata = archive
        .entries
        .iter()
        .find(|(entry, _)| entry == &metadata_name)
        .map(|(_, bytes)| bytes)
        .ok_or_else(|| {
            error(
                "q2-kex",
                &format!("level {name} needs both its .sav and .sv2 entries"),
            )
        })?;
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
pub fn read_q2_rerelease_pak(
    compressed: &[u8],
) -> Result<Q2RereleaseNativeImport, SaveFormatError> {
    let archive = parse_kex_q2_save_archive(compressed)?;
    let game_bytes = archive
        .entries
        .iter()
        .find(|(name, _)| name == "game.ssv")
        .map(|(_, bytes)| bytes.clone())
        .ok_or_else(|| error("q2-kex", "save archive has no game.ssv"))?;
    let resume = parse_q2_map_command(&archive.server.map_command)
        .map_err(|message| error("q2-kex", &message))?;
    let resume_name = resume.map.strip_prefix("maps/").unwrap_or(&resume.map);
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
            return Err(error(
                "q2-kex",
                &format!("save archive holds an unknown entry {name}"),
            ));
        };
        let stem = &name[..name.len() - extension.len()];
        if stem.is_empty() {
            return Err(error(
                "q2-kex",
                &format!("save archive holds an unknown entry {name}"),
            ));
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
        server: Q2RereleaseLevelState {
            configstrings,
            portals,
        },
        game: source(&game_bytes)?,
        level,
        visited_levels,
    })
}
