// SPDX-License-Identifier: GPL-2.0-or-later
//! Engine-format save sidecars beside original-format saves.
//! Port of `src/persistence/saved-game.ts` (sidecar subset) and the
//! helpers `q2FilesDigest`, `q2SaveComment` and `fitsClassicCvar` from
//! `src/persistence/q2-save-folder.ts`.

use quake_foundation::sha256;
use std::path::Path;

use crate::container;
use crate::q1_save::{decode_saved_game, encode_q1_save, SavedGame};
use crate::save_image::{parse_save_image, SaveImage};
use crate::save_policy::write_contained_save;
use crate::save_value::{decode_checkpoint_value, SaveFormatError};
use crate::write::write_save_image;

/// Signature prefixing every sidecar file.
pub const SIDECAR_SIGNATURE: &[u8] = b"QTSIDE1\n";
/// Extension of sidecar files.
pub const SIDECAR_EXTENSION: &str = ".qtsave";
/// CS_NAME index and the original's 32-byte comment buffer.
pub const CS_NAME: usize = 0;
/// `SV_WriteServerFile`'s comment buffer is 32 bytes, NUL included.
pub const COMMENT_BYTES: usize = 32;

/// Sidecar path for a save path (`.sav`/`.pak.gz` become `.qtsave`),
/// or the path itself when it carries neither suffix.
pub fn sidecar_path(path: &str) -> String {
    let lower = path.to_lowercase();
    if lower.ends_with(".pak.gz") {
        format!("{}.qtsave", &path[..path.len() - ".pak.gz".len()])
    } else if lower.ends_with(".sav") {
        format!("{}.qtsave", &path[..path.len() - ".sav".len()])
    } else {
        path.to_string()
    }
}

/// SHA-256 of `bytes`.
pub fn digest_bytes(bytes: &[u8]) -> [u8; 32] {
    sha256(bytes)
}

/// Identity of a set of original files, so an engine-format sidecar can say
/// which files it was written beside. File names compare without case.
pub fn q2_files_digest(files: &[(String, Vec<u8>)]) -> [u8; 32] {
    let mut ordered: Vec<&(String, Vec<u8>)> = files.iter().collect();
    ordered.sort_by(|left, right| {
        left.0.to_lowercase()
            .cmp(&right.0.to_lowercase())
    });
    let mut buffer = Vec::new();
    for (name, bytes) in ordered {
        buffer.extend_from_slice(name.to_lowercase().as_bytes());
        buffer.push(0);
        buffer.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
        buffer.extend_from_slice(bytes);
    }
    sha256(&buffer)
}

/// `"%2i:%i%i %2i/%2i  "` and the level name; an autosave reads
/// `ENTERING name`. Truncated to the original's 31 usable bytes.
pub fn q2_save_comment(
    level_name: &str,
    autosave: bool,
    hours: u32,
    minutes: u32,
    month: u32,
    day: u32,
) -> String {
    fn two_digit(value: u32) -> String {
        format!("{value:>2}")
    }
    let text = if autosave {
        format!("ENTERING {level_name}")
    } else {
        format!(
            "{}:{}{} {}/{}  {}",
            two_digit(hours),
            minutes / 10,
            minutes % 10,
            two_digit(month),
            two_digit(day),
            level_name
        )
    };
    text.chars().take(COMMENT_BYTES - 1).collect()
}

/// `SV_WriteServerFile` prints `Cvar too long` and skips a pair that does
/// not fit its 128 byte fields.
pub fn fits_classic_cvar(name: &str, value: &str) -> bool {
    name.len() < 127 && value.len() < 127
}

/// Encode a sidecar: signature, the digest of the original content, then
/// the shared-container image.
pub fn encode_save_sidecar(digest: &[u8; 32], image: &SaveImage) -> Vec<u8> {
    let body = write_save_image(image);
    let mut out = Vec::with_capacity(SIDECAR_SIGNATURE.len() + 32 + body.len());
    out.extend_from_slice(SIDECAR_SIGNATURE);
    out.extend_from_slice(digest);
    out.extend_from_slice(&body);
    out
}

/// The image when the sidecar was written beside exactly the original
/// content `digest` names; `None` when it was not, or when the body is
/// unreadable.
pub fn decode_save_sidecar(bytes: &[u8], digest: &[u8; 32]) -> Option<SaveImage> {
    let header = SIDECAR_SIGNATURE.len() + 32;
    if bytes.len() <= header || !bytes.starts_with(SIDECAR_SIGNATURE) {
        return None;
    }
    if &bytes[SIDECAR_SIGNATURE.len()..header] != digest {
        return None;
    }
    let container = container::decode(&bytes[header..]).ok()?;
    let value = decode_checkpoint_value(&container.payload).ok()?;
    parse_save_image(&value).ok()
}

/// Encode a sidecar and write it to `path`, creating parent
/// directories (`writeSavedGame`'s sidecar write over `std::fs`).
pub fn write_save_sidecar_file(
    digest: &[u8; 32],
    image: &SaveImage,
    path: &Path,
) -> Result<(), SaveFormatError> {
    let bytes = encode_save_sidecar(digest, image);
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|error| SaveFormatError {
                path: "save.write".to_string(),
                message: error.to_string(),
            })?;
        }
    }
    std::fs::write(path, bytes).map_err(|error| SaveFormatError {
        path: "save.write".to_string(),
        message: error.to_string(),
    })
}

/// The image in the sidecar file at `path` when it was written
/// beside exactly the original content `digest` names; `None` when
/// the file is absent, mismatched, or unreadable (`readSavedGame`'s
/// sidecar probe).
pub fn read_save_sidecar_file(path: &Path, digest: &[u8; 32]) -> Option<SaveImage> {
    let bytes = std::fs::read(path).ok()?;
    decode_save_sidecar(&bytes, digest)
}

/// `readSavedGame` in `src/persistence/saved-game.ts` over `std::fs`:
/// read the original file at `path`, and when it is not a shared save
/// (`QT` magic) agree the sidecar beside it while the two still match.
/// The sidecar lives at [`sidecar_path`] beside `path`; the shared
/// image rides in the sidecar, otherwise the original bytes are
/// decoded via [`decode_saved_game`].
///
/// Missing or unreadable original bytes are a `SaveFormatError` at
/// `save.read`, matching the container envelope's error path.
pub fn read_saved_game_file(path: &Path) -> Result<SavedGame, SaveFormatError> {
    let bytes = std::fs::read(path).map_err(|error| SaveFormatError {
        path: "save.read".to_string(),
        message: error.to_string(),
    })?;
    let is_shared = bytes.len() >= 2 && bytes[0] == 81 && bytes[1] == 84;
    if !is_shared {
        let sidecar_str = sidecar_path(&path.to_string_lossy());
        let sidecar_path = Path::new(&sidecar_str);
        if sidecar_path.exists() {
            let digest = digest_bytes(&bytes);
            if let Some(image) = read_save_sidecar_file(sidecar_path, &digest) {
                return Ok(SavedGame::Shared { image });
            }
        }
    }
    decode_saved_game(&bytes)
}

/// `writeSavedGame` in `src/persistence/saved-game.ts` over `std::fs`:
/// encode `save` and write it via the contained write at `directory`,
/// and when `sidecar` is provided for a `Q1Source` save write the
/// engine sidecar beside it at [`sidecar_path`] under
/// [`SIDECAR_EXTENSION`].
pub fn write_saved_game_file(
    directory: &str,
    path: &str,
    save: &SavedGame,
    sidecar: Option<&SaveImage>,
) -> std::io::Result<()> {
    let bytes = match save {
        SavedGame::Shared { image } => write_save_image(image),
        SavedGame::Q1Source { data } => encode_q1_save(data).map_err(|error| {
            std::io::Error::new(std::io::ErrorKind::InvalidData, error.message)
        })?,
    };
    write_contained_save(directory, path, &bytes, ".sav")?;
    if let (Some(image), SavedGame::Q1Source { .. }) = (sidecar, save) {
        let digest = digest_bytes(&bytes);
        let sidecar_bytes = encode_save_sidecar(&digest, image);
        let sidecar_target = sidecar_path(path);
        write_contained_save(directory, &sidecar_target, &sidecar_bytes, SIDECAR_EXTENSION)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::save_image::parse_save_image;
    use serde_json::json;

    fn sample_image() -> SaveImage {
        parse_save_image(&json!({
            "schemaVersion": 4,
            "nextEventSequence": 3,
            "actors": [],
            "providers": [],
        }))
        .unwrap()
    }

    #[test]
    fn sidecar_path_replaces_extensions() {
        assert_eq!(sidecar_path("slot1.sav"), "slot1.qtsave");
        assert_eq!(sidecar_path("slot1.SAV"), "slot1.qtsave");
        assert_eq!(sidecar_path("slot1.pak.gz"), "slot1.qtsave");
        assert_eq!(sidecar_path("slot1.PAK.GZ"), "slot1.qtsave");
        assert_eq!(sidecar_path("slot1.qtsave"), "slot1.qtsave");
    }

    #[test]
    fn sidecar_round_trips_and_rejects() {
        let image = sample_image();
        let digest = digest_bytes(b"original files");
        let bytes = encode_save_sidecar(&digest, &image);
        assert!(bytes.starts_with(SIDECAR_SIGNATURE));
        assert_eq!(decode_save_sidecar(&bytes, &digest).is_some(), true);
        assert_eq!(decode_save_sidecar(&bytes, &[0u8; 32]), None);
        assert_eq!(decode_save_sidecar(&bytes[..10], &digest), None);
        assert_eq!(decode_save_sidecar(&[], &digest), None);
    }

    #[test]
    fn sidecar_round_trips_through_tempdir() {
        let root = std::env::temp_dir().join(format!(
            "quake-save-sidecar-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        let path = root.join("saves").join("slot1.qtsave");
        let image = sample_image();
        let digest = digest_bytes(b"original files");
        write_save_sidecar_file(&digest, &image, &path).unwrap();
        let loaded = read_save_sidecar_file(&path, &digest).expect("sidecar loads");
        assert_eq!(loaded.actors, image.actors);
        assert_eq!(loaded.next_event_sequence, 3);
        assert_eq!(read_save_sidecar_file(&path, &[0u8; 32]), None);
        assert_eq!(read_save_sidecar_file(&root.join("absent.qtsave"), &digest), None);
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn files_digest_cases_and_comment() {
        let a = q2_files_digest(&[("Server.ssv".into(), b"a".to_vec()), ("game.ssv".into(), b"b".to_vec())]);
        let b = q2_files_digest(&[("game.ssv".into(), b"b".to_vec()), ("server.ssv".into(), b"a".to_vec())]);
        assert_eq!(a, b);
        let c = q2_files_digest(&[("game.ssv".into(), b"b".to_vec()), ("server.ssv".into(), b"x".to_vec())]);
        assert_ne!(a, c);
        assert_eq!(q2_save_comment("base1", true, 0, 0, 0, 0), "ENTERING base1");
        assert_eq!(q2_save_comment("base1", false, 3, 45, 6, 7), " 3:45  6/ 7  base1");
        let long = q2_save_comment(&"x".repeat(40), true, 0, 0, 0, 0);
        assert_eq!(long.chars().count(), COMMENT_BYTES - 1);
        assert_eq!(digest_bytes(b"abc").len(), 32);
        assert!(fits_classic_cvar("skill", "1"));
        assert!(!fits_classic_cvar(&"n".repeat(127), "1"));
    }
}
