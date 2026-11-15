// SPDX-License-Identifier: GPL-2.0-or-later
//! KEX Quake II save archives (`saveN.pak.gz`).
//! Port of `src/persistence/kex-q2-save.ts` (`decodeKexQ2ServerSave`,
//! `parseKexQ2SaveArchive`, `packKexQ2SaveArchive`). Retry note: the
//! file-based `readKexQ2SaveInfo`/`readKexQ2SaveArchive` are plain byte
//! reads; the pure parse/pack functions are ported below.

use std::io::{Read, Write};

use crate::q2_containers::{decode_q2_rerelease_server, encode_q2_rerelease_server, Q2RereleaseServerSave};
use crate::save_value::SaveFormatError;
use crate::source_bytes::{read_fixed, text_bytes};

use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use flate2::Compression;

/// Save info from a KEX `server.ssv`.
#[derive(Clone, Debug, PartialEq)]
pub struct KexQ2SaveInfo {
    pub comment: String,
    pub map_command: String,
    /// Unix seconds from the save header.
    pub timestamp: u64,
    /// 0 manual, 1 autosave.
    pub kind: u8,
    pub game_directory: Option<String>,
    /// Server cvars recorded with the save, excluding the terminating empty name.
    pub cvars: Vec<(String, String)>,
}

/// A parsed KEX save archive.
#[derive(Clone, Debug, PartialEq)]
pub struct KexQ2SaveArchive {
    pub info: KexQ2SaveInfo,
    pub server: Q2RereleaseServerSave,
    /// Lowercase entry names in archive order.
    pub files: Vec<String>,
    /// Every entry by lowercase name.
    pub entries: Vec<(String, Vec<u8>)>,
    /// Parsed `game.ssv` JSON root, bound without interpretation.
    pub game: Option<serde_json::Value>,
}

/// Retail saves are a few MB; the bound stops a gzip bomb dropped into a
/// scanned save directory.
pub const MAX_KEX_SAVE_BYTES: usize = 256 * 1024 * 1024;
const PAK_NAME_BYTES: usize = 56;
const PAK_ENTRY_BYTES: usize = 64;

fn err(path: &str, message: &str) -> SaveFormatError {
    SaveFormatError {
        path: path.to_string(),
        message: message.to_string(),
    }
}

fn server_info(server: &Q2RereleaseServerSave) -> KexQ2SaveInfo {
    let cvars: Vec<(String, String)> = server
        .cvars
        .iter()
        .map(|cvar| (cvar.name.clone(), cvar.value.clone()))
        .collect();
    let game_directory = cvars
        .iter()
        .find(|(name, _)| name == "gamename")
        .map(|(_, value)| value.clone());
    KexQ2SaveInfo {
        comment: server.comment.clone(),
        map_command: server.map_command.clone(),
        timestamp: server.timestamp,
        kind: server.kind,
        game_directory,
        cvars,
    }
}

/// Decode a KEX Quake II `server.ssv` (`EVAS` header, kind byte,
/// length-prefixed comment, timestamp, map command, latched cvar pairs
/// terminated by an empty name).
pub fn decode_kex_q2_server_save(bytes: &[u8]) -> Result<KexQ2SaveInfo, SaveFormatError> {
    let server = decode_q2_rerelease_server(bytes)?;
    Ok(server_info(&server))
}

/// Parse a whole retail KEX Quake II save archive (server metadata, JSON
/// game state and the per-level files).
pub fn parse_kex_q2_save_archive(compressed: &[u8]) -> Result<KexQ2SaveArchive, SaveFormatError> {
    let mut pak = Vec::new();
    let mut decoder = GzDecoder::new(compressed);
    decoder
        .take(MAX_KEX_SAVE_BYTES as u64 + 1)
        .read_to_end(&mut pak)
        .map_err(|error| err("q2-kex", &format!("cannot decompress save archive: {error}")))?;
    if pak.len() > MAX_KEX_SAVE_BYTES {
        return Err(err("q2-kex", "save archive exceeds the size bound"));
    }
    if pak.len() < 4 || &pak[..4] != b"PACK" {
        return Err(err("q2-kex", "save archive is not a PAK"));
    }
    if pak.len() < 12 {
        return Err(err("q2-kex", "save archive directory is out of bounds"));
    }
    let directory_offset = u32::from_le_bytes([pak[4], pak[5], pak[6], pak[7]]) as usize;
    let directory_length = u32::from_le_bytes([pak[8], pak[9], pak[10], pak[11]]) as usize;
    if directory_length % PAK_ENTRY_BYTES != 0 || directory_offset + directory_length > pak.len() {
        return Err(err("q2-kex", "save archive directory is out of bounds"));
    }
    let mut files = Vec::new();
    let mut entries: Vec<(String, Vec<u8>)> = Vec::new();
    for index in 0..directory_length / PAK_ENTRY_BYTES {
        let base = directory_offset + index * PAK_ENTRY_BYTES;
        let name = read_fixed(&pak[base..base + PAK_NAME_BYTES], PAK_NAME_BYTES).to_lowercase();
        let offset = u32::from_le_bytes([pak[base + 56], pak[base + 57], pak[base + 58], pak[base + 59]]) as usize;
        let length = u32::from_le_bytes([pak[base + 60], pak[base + 61], pak[base + 62], pak[base + 63]]) as usize;
        if offset + length > pak.len() {
            return Err(err("q2-kex", &format!("save entry {name} is out of bounds")));
        }
        if entries.iter().any(|(existing, _)| existing == &name) {
            return Err(err("q2-kex", &format!("save archive repeats {name}")));
        }
        files.push(name.clone());
        entries.push((name, pak[offset..offset + length].to_vec()));
    }
    let server_bytes = entries
        .iter()
        .find(|(name, _)| name == "server.ssv")
        .map(|(_, bytes)| bytes)
        .ok_or_else(|| err("q2-kex", "save archive has no server.ssv"))?;
    let game = match entries.iter().find(|(name, _)| name == "game.ssv") {
        Some((_, game_bytes)) => {
            let text = crate::source_bytes::byte_text(game_bytes);
            let parsed: serde_json::Value = serde_json::from_str(&text)
                .map_err(|_| err("q2-kex", "game.ssv is not JSON"))?;
            Some(parsed)
        }
        None => None,
    };
    let server = decode_q2_rerelease_server(server_bytes)?;
    let info = server_info(&server);
    Ok(KexQ2SaveArchive {
        info,
        server,
        files,
        entries,
        game,
    })
}

/// The archive layout the engine writes: `PACK`, the directory offset and
/// length, the directory first and the file data after it in directory
/// order, gzip compressed. Re-packing the entries of a retail save
/// reproduces its pak.
pub fn pack_kex_q2_save_archive(entries: &[(String, Vec<u8>)]) -> Result<Vec<u8>, SaveFormatError> {
    let mut names: Vec<String> = Vec::new();
    for (name, _) in entries {
        if name.is_empty() || name.len() >= PAK_NAME_BYTES || name.contains(['\\', '/']) {
            return Err(err("q2-kex", &format!("invalid save entry name {name}")));
        }
        if names.contains(&name.to_lowercase()) {
            return Err(err("q2-kex", &format!("save archive repeats {name}")));
        }
        names.push(name.to_lowercase());
    }
    let directory_length = entries.len() * PAK_ENTRY_BYTES;
    let data_start = 12 + directory_length;
    let mut pak = Vec::new();
    pak.extend_from_slice(b"PACK");
    pak.extend_from_slice(&12u32.to_le_bytes());
    pak.extend_from_slice(&(directory_length as u32).to_le_bytes());
    let mut offset = data_start;
    for (name, bytes) in entries {
        let mut field = vec![0u8; PAK_NAME_BYTES];
        let name_bytes =
            text_bytes(name).map_err(|_| err("q2-kex", &format!("invalid save entry name {name}")))?;
        field[..name_bytes.len()].copy_from_slice(&name_bytes);
        pak.extend_from_slice(&field);
        pak.extend_from_slice(&(offset as u32).to_le_bytes());
        pak.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
        offset += bytes.len();
    }
    for (_, bytes) in entries {
        pak.extend_from_slice(bytes);
    }
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder
        .write_all(&pak)
        .map_err(|error| err("q2-kex", &format!("cannot compress save archive: {error}")))?;
    encoder
        .finish()
        .map_err(|error| err("q2-kex", &format!("cannot compress save archive: {error}")))
}

// Keep the server encoder referenced so the archive/pack pair stays
// symmetric for callers that rebuild saves.
#[allow(dead_code)]
fn server_bytes(server: &Q2RereleaseServerSave) -> Result<Vec<u8>, SaveFormatError> {
    encode_q2_rerelease_server(server)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server_save() -> Q2RereleaseServerSave {
        Q2RereleaseServerSave {
            comment: "evening".to_string(),
            map_command: "base1".to_string(),
            cvars: vec![
                crate::q2_containers::SavedCvar {
                    name: "skill".to_string(),
                    value: "2".to_string(),
                },
                crate::q2_containers::SavedCvar {
                    name: "gamename".to_string(),
                    value: "baseq2".to_string(),
                },
            ],
            timestamp: 1_700_000_000,
            kind: 1,
        }
    }

    #[test]
    fn archive_round_trip() {
        let server = server_save();
        let server_bytes = encode_q2_rerelease_server(&server).unwrap();
        let info = decode_kex_q2_server_save(&server_bytes).unwrap();
        assert_eq!(info.game_directory.as_deref(), Some("baseq2"));
        assert_eq!(info.kind, 1);
        let entries = vec![
            ("server.ssv".to_string(), server_bytes),
            ("game.ssv".to_string(), b"{\"time\": 5}".to_vec()),
            ("base1.sv2".to_string(), vec![1, 2, 3]),
        ];
        let packed = pack_kex_q2_save_archive(&entries).unwrap();
        let parsed = parse_kex_q2_save_archive(&packed).unwrap();
        assert_eq!(parsed.files, vec!["server.ssv", "game.ssv", "base1.sv2"]);
        assert_eq!(parsed.info.map_command, "base1");
        assert_eq!(parsed.game, Some(serde_json::json!({"time": 5})));
        assert_eq!(parsed.entries[2].1, vec![1, 2, 3]);
        // Re-packing parsed entries reproduces the pak payload.
        let repacked = pack_kex_q2_save_archive(&parsed.entries).unwrap();
        let reparsed = parse_kex_q2_save_archive(&repacked).unwrap();
        assert_eq!(reparsed.entries, parsed.entries);
    }

    #[test]
    fn rejects_bad_archives() {
        assert!(parse_kex_q2_save_archive(b"not gzipped").is_err());
        let entries = vec![
            ("a//b".to_string(), vec![1]),
            ("server.ssv".to_string(), vec![1]),
        ];
        assert!(pack_kex_q2_save_archive(&entries).is_err());
        let dup = vec![
            ("server.ssv".to_string(), vec![1]),
            ("SERVER.SSV".to_string(), vec![2]),
        ];
        assert!(pack_kex_q2_save_archive(&dup).is_err());
    }
}
