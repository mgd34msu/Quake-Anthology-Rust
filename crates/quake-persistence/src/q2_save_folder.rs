// SPDX-License-Identifier: GPL-2.0-or-later
//! Quake II classic save folder reading and writing.
//! Port of `src/persistence/q2-save-folder.ts` (`readQ2ClassicFolder`,
//! `q2ClassicFolder`, `q2LatchedCvars`, `q2ClassicFolderHeader`,
//! `q2FilesDigest`). The latched-cvar write path reads the cvar
//! registry checkpoint's save-state records directly (the TS
//! `CvarRegistry` round-trip); the `q2LatchedCvars` kernel here is
//! the order/flag filter over those records.

use crate::q2_containers::{
    classic_portal_bytes, classic_portals_from, decode_q2_classic_level_metadata,
    decode_q2_classic_server, encode_q2_classic_level_metadata, encode_q2_classic_server,
    Q2ClassicServerSave, Q2LevelMetadata, SavedCvar,
};
use crate::q2_slot_name::{parse_q2_map_command, q2_level_name, q2_save_comment};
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
    q2_latched_cvars_for_dialect(record, "q2-rerelease")
}

/// `q2LatchedCvars` for the classic dialect (`q2ClassicFolder` passes
/// `"q2-classic"`).
pub fn q2_latched_cvars_classic(record: &[u8]) -> Result<Vec<SavedCvar>, SaveFormatError> {
    q2_latched_cvars_for_dialect(record, "q2-classic")
}

/// `q2LatchedCvars` over a registry checkpoint for one dialect:
/// `restoreSaveState` checks the recorded dialect literally, then
/// `canonicalSnapshots(Q2CvarFlag.Latch)` filters the latched flag.
pub fn q2_latched_cvars_for_dialect(
    record: &[u8],
    dialect: &str,
) -> Result<Vec<SavedCvar>, SaveFormatError> {
    let value = decode_checkpoint_value(record)?;
    if value.get("dialect").and_then(|value| value.as_str()) != Some(dialect) {
        return Err(err(
            "q2.save",
            &format!("save cvars do not record the {dialect} dialect"),
        ));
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

/// `CS_NAME`: the level's display name, which the original puts in the
/// save slot's comment.
pub const CS_NAME: usize = 0;

/// SV_WriteServerFile prints `Cvar too long` and skips a pair that
/// does not fit its 128 byte fields (`fitsClassicCvar`).
pub fn fits_classic_cvar(cvar: &SavedCvar) -> bool {
    cvar.name.chars().count() < 127 && cvar.value.chars().count() < 127
}

/// Save-folder clock (`Date` in `q2ClassicFolderContext`, reduced to
/// the calendar fields `q2SaveComment` prints).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Q2ClassicFolderClock {
    /// Local hour.
    pub hour: u32,
    /// Local minute.
    pub minute: u32,
    /// 1-based month.
    pub month: u32,
    /// Day of month.
    pub day: u32,
}

/// `Q2ClassicFolderContext`: the map command to resume from plus the
/// save time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Q2ClassicFolderContext {
    /// The map command to resume from (current map + spawn point).
    pub map_command: String,
    /// The save time.
    pub clock: Q2ClassicFolderClock,
}

use crate::q2_classic_guest::Q2ClassicOriginalSave as GuestClassicSave;

fn level_files(
    files: &mut Vec<(String, Vec<u8>)>,
    map: &str,
    level: &[u8],
    configstrings: &[(usize, String)],
    portals: &[(usize, bool)],
) -> Result<(), SaveFormatError> {
    let name = q2_level_name(map).map_err(|message| err("q2.save", &message))?;
    files.push((format!("{name}.sav"), level.to_vec()));
    files.push((
        format!("{name}.sv2"),
        encode_q2_classic_level_metadata(&Q2LevelMetadata {
            configstrings: configstrings.to_vec(),
            portal_bytes: classic_portal_bytes(portals)?,
        })?,
    ));
    Ok(())
}

/// SV_WriteServerFile plus the per-level files of `current/`
/// (`q2ClassicFolder`). An autosave taken on entering a level carries
/// no file for that level, because the original has not written one.
pub fn q2_classic_folder(
    save: &GuestClassicSave,
    context: &Q2ClassicFolderContext,
) -> Result<Vec<(String, Vec<u8>)>, SaveFormatError> {
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    let level_name = save
        .server
        .configstrings
        .iter()
        .find(|(index, _)| *index as usize == CS_NAME)
        .map(|(_, value)| value.clone())
        .unwrap_or_default();
    let comment = q2_save_comment(
        &level_name,
        save.autosave,
        context.clock.hour,
        context.clock.minute,
        context.clock.month,
        context.clock.day,
    );
    let latched = q2_latched_cvars_classic(&save.server.cvars)?
        .into_iter()
        .filter(fits_classic_cvar)
        .collect();
    files.push((
        "server.ssv".to_string(),
        encode_q2_classic_server(&Q2ClassicServerSave {
            comment,
            map_command: context.map_command.clone(),
            cvars: latched,
        })?,
    ));
    files.push(("game.ssv".to_string(), save.game.clone()));
    let server_configstrings: Vec<(usize, String)> = save
        .server
        .configstrings
        .iter()
        .map(|(index, value)| (*index as usize, value.clone()))
        .collect();
    let server_portals: Vec<(usize, bool)> = save
        .server
        .portals
        .iter()
        .map(|(portal, open)| (*portal as usize, *open))
        .collect();
    if let Some(level) = &save.level {
        level_files(&mut files, &save.map, level, &server_configstrings, &server_portals)?;
    }
    for visited in &save.visited_levels {
        let configstrings: Vec<(usize, String)> = visited
            .configstrings
            .iter()
            .map(|(index, value)| (*index as usize, value.clone()))
            .collect();
        let portals: Vec<(usize, bool)> = visited
            .portals
            .iter()
            .map(|(portal, open)| (*portal as usize, *open))
            .collect();
        level_files(&mut files, &visited.map, &visited.level, &configstrings, &portals)?;
    }
    Ok(files)
}

/// Identity of a set of original files (`q2FilesDigest`): names
/// compared without case, as the original's file system does. Each
/// file contributes its lowercase name, a NUL, its length as u32 LE,
/// then its bytes.
pub fn q2_files_digest(files: &[(String, Vec<u8>)]) -> [u8; 32] {
    let mut names: Vec<&(String, Vec<u8>)> = files.iter().collect();
    names.sort_by(|left, right| {
        left.0
            .to_lowercase()
            .cmp(&right.0.to_lowercase())
    });
    let mut stream = Vec::new();
    for (name, bytes) in names {
        stream.extend_from_slice(name.to_lowercase().as_bytes());
        stream.push(0);
        stream.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
        stream.extend_from_slice(bytes);
    }
    quake_foundation::sha256(&stream)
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
