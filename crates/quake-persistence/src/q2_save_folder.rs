// SPDX-License-Identifier: GPL-2.0-or-later
//! Quake II classic save folder reading.
//! Port of the read half of `src/persistence/q2-save-folder.ts`
//! (`readQ2ClassicFolder`, `q2ClassicFolderHeader`). The latched-cvar
//! write path (`q2LatchedCvars`, `q2ClassicFolder`) needs the full cvar
//! registry save-state and lands later.

use crate::q2_containers::{
    classic_portals_from, decode_q2_classic_level_metadata, decode_q2_classic_server, Q2LevelMetadata, SavedCvar,
};
use crate::q2_slot_name::{parse_q2_map_command, q2_level_name};
use crate::save_value::{decode_checkpoint_value, SaveFormatError};

/// One visited level: map, level bytes, configstrings and portals.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2ClassicVisitedLevel {
    pub version: i64,
    pub map: String,
    pub level: Vec<u8>,
    pub configstrings: Vec<(usize, String)>,
    pub portals: Vec<(usize, bool)>,
}

/// A loaded classic save folder, bound to the map its `server.ssv` resumes.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2ClassicFolderImport {
    pub map: String,
    pub spawn_point: String,
    pub autosave: bool,
    pub latched: Vec<SavedCvar>,
    pub server_configstrings: Vec<(usize, String)>,
    pub server_portals: Vec<(usize, bool)>,
    pub game: Vec<u8>,
    pub level: Option<Vec<u8>>,
    pub visited_levels: Vec<Q2ClassicVisitedLevel>,
}

/// The folder's header for a list: the slot comment and the map it resumes.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2ClassicFolderHeader {
    pub comment: String,
    pub map: String,
    pub spawn_point: String,
    pub autosave: bool,
}

fn err(path: &str, message: &str) -> SaveFormatError {
    SaveFormatError {
        path: path.to_string(),
        message: message.to_string(),
    }
}

/// `q2LatchedCvars`: SV_WriteServerFile's latched variables from a
/// cvar registry checkpoint, newest registration first.
pub fn q2_latched_cvars(record: &[u8]) -> Result<Vec<SavedCvar>, SaveFormatError> {
    let value = decode_checkpoint_value(record)?;
    if value.get("dialect").and_then(|dialect| dialect.as_str()) != Some("q2-rerelease") {
        return Err(err("q2.save", "save cvars do not record the q2-rerelease dialect"));
    }
    let variables = value
        .get("variables")
        .and_then(|value| value.as_array())
        .ok_or_else(|| err("q2.save", "save cvars have no variables array"))?;
    let mut by_name = Vec::new();
    for variable in variables.iter().filter(|variable| !variable.is_null()) {
        let name = variable
            .get("name")
            .and_then(|name| name.as_str())
            .ok_or_else(|| err("q2.save", "saved cvar has no name"))?;
        let value = variable
            .get("value")
            .and_then(|value| value.as_str())
            .ok_or_else(|| err("q2.save", "saved cvar has no value"))?;
        let flags = variable
            .get("flags")
            .and_then(|flags| flags.as_i64())
            .ok_or_else(|| err("q2.save", "saved cvar has no flags"))?;
        by_name.push((name.to_string(), value.to_string(), flags));
    }
    let order = value
        .get("order")
        .and_then(|order| order.as_array())
        .ok_or_else(|| err("q2.save", "saved cvars have no order array"))?;
    let mut latched = Vec::new();
    for name in order.iter().rev().filter_map(|name| name.as_str()) {
        let Some((name, value, flags)) = by_name.iter().find(|(candidate, _, _)| candidate == name) else {
            return Err(err("q2.save", "saved cvar order names an unknown variable"));
        };
        if (flags & 16) != 0 {
            latched.push(SavedCvar { name: name.clone(), value: value.clone() });
        }
    }
    Ok(latched)
}

fn file_key(files: &[(String, Vec<u8>)], wanted: &str) -> Option<String> {
    files
        .iter()
        .find(|(name, _)| name.to_lowercase() == wanted.to_lowercase())
        .map(|(name, _)| name.clone())
}

fn file_bytes(files: &[(String, Vec<u8>)], key: Option<&str>) -> Option<Vec<u8>> {
    let name = key?;
    files
        .iter()
        .find(|(candidate, _)| candidate.as_str() == name)
        .map(|(_, bytes)| bytes.clone())
}

/// Everything a loaded folder holds, bound to the map its `server.ssv`
/// resumes. The level of that map is absent for an autosave taken on
/// entering it; every other `.sav` is a visited level whose `.sv2` must
/// accompany it.
pub fn read_q2_classic_folder(files: &[(String, Vec<u8>)]) -> Result<Q2ClassicFolderImport, SaveFormatError> {
    let server_name = file_key(files, "server.ssv");
    let game_name = file_key(files, "game.ssv");
    let server_bytes = file_bytes(files, server_name.as_deref())
        .ok_or_else(|| err("q2.save", "save folder has no server.ssv"))?;
    let game = file_bytes(files, game_name.as_deref())
        .ok_or_else(|| err("q2.save", "save folder has no game.ssv"))?;
    if game.is_empty() {
        return Err(err("q2.save", "save folder has no game.ssv"));
    }
    let server = decode_q2_classic_server(&server_bytes)?;
    let resume = parse_q2_map_command(&server.map_command)
        .map_err(|message| err("q2.save", &message))?;
    let mut levels: Vec<(String, String, Vec<u8>, Q2LevelMetadata)> = Vec::new();
    for (name, bytes) in files {
        if !name.to_lowercase().ends_with(".sav") {
            continue;
        }
        let stem = name[..name.len() - 4].to_string();
        let metadata_name = file_key(files, &format!("{stem}.sv2"));
        let metadata_bytes = file_bytes(files, metadata_name.as_deref())
            .ok_or_else(|| err("q2.save", &format!("{name} has no {stem}.sv2")))?;
        if bytes.is_empty() {
            return Err(err("q2.save", &format!("{name} is empty")));
        }
        let level_name = q2_level_name(&format!("maps/{stem}.bsp"))
            .map_err(|message| err("q2.save", &message))?;
        levels.push((
            level_name.to_lowercase(),
            stem,
            bytes.clone(),
            decode_q2_classic_level_metadata(&metadata_bytes)?,
        ));
    }
    let resume_name = resume
        .map
        .strip_prefix("maps/")
        .unwrap_or(&resume.map);
    let resume_name = resume_name
        .strip_suffix(".bsp")
        .unwrap_or(resume_name)
        .to_string();
    let resume_key = resume_name.to_lowercase();
    let current = levels
        .iter()
        .position(|(key, _, _, _)| key == &resume_key)
        .map(|index| levels.remove(index));
    levels.sort_by(|left, right| left.0.cmp(&right.0));
    let visited_levels: Vec<Q2ClassicVisitedLevel> = levels
        .into_iter()
        .map(|(_, name, level_bytes, metadata)| Q2ClassicVisitedLevel {
            version: 1,
            map: format!("maps/{name}.bsp"),
            level: level_bytes,
            configstrings: metadata.configstrings.clone(),
            portals: classic_portals_from(&metadata.portal_bytes).unwrap_or_default(),
        })
        .collect();
    let (server_configstrings, server_portals, level) = match current {
        Some((_, _, level_bytes, metadata)) => (
            metadata.configstrings,
            classic_portals_from(&metadata.portal_bytes).unwrap_or_default(),
            Some(level_bytes),
        ),
        None => (Vec::new(), Vec::new(), None),
    };
    Ok(Q2ClassicFolderImport {
        map: resume.map,
        spawn_point: resume.spawn_point,
        // The original records the autosave as a flag inside game.ssv; the
        // comment is how its menu tells the two apart.
        autosave: server.comment.starts_with("ENTERING "),
        latched: server.cvars,
        server_configstrings,
        server_portals,
        game,
        level,
        visited_levels,
    })
}

/// The folder's header for a list: the slot comment and the map it resumes.
pub fn q2_classic_folder_header(server_bytes: &[u8]) -> Result<Q2ClassicFolderHeader, SaveFormatError> {
    let server = decode_q2_classic_server(server_bytes)?;
    let resume = parse_q2_map_command(&server.map_command)
        .map_err(|message| err("q2.save", &message))?;
    Ok(Q2ClassicFolderHeader {
        comment: server.comment.clone(),
        map: resume.map,
        spawn_point: resume.spawn_point,
        autosave: server.comment.starts_with("ENTERING "),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_and_empty_folder() {
        assert!(read_q2_classic_folder(&[]).is_err());
        let header_error = q2_classic_folder_header(b"short");
        assert!(header_error.is_err());
    }
}
