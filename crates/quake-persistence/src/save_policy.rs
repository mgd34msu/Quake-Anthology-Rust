// SPDX-License-Identifier: GPL-2.0-or-later
//! Save admission policy.
//! Decisions and contained writes from `src/persistence/save-policy.ts`
//! (`saveUnavailable`, `saveCommandPath`, `assertLoadPathAllowed`
//! gate, `containedSaveName`, `writeContainedSave`,
//! `writeContainedNativeFile`, `commitContained`) over `std::fs`.
//! The TS dirfd anchoring (`core/files/contained.ts`) is the named
//! remainder: `std` has no directory descriptors, so the commit below
//! is path-based (temp + fsync + rename + parent fsync).

/// Save eligibility state (`SaveEligibility`).
#[derive(Clone, Debug, PartialEq)]
pub struct SaveEligibility {
    pub family: String,
    pub authority: String,
    pub mode: String,
    pub match_save: bool,
    pub active: bool,
    pub intermission: bool,
    pub player_health: Vec<f64>,
}

/// `saveUnavailable`: refusal message, or `None` when saving is allowed.
pub fn save_unavailable(state: &SaveEligibility, purpose: &str) -> Option<String> {
    if !state.active {
        return Some("No active world to save.".to_string());
    }
    if purpose == "transition" {
        return if state.authority == "remote" {
            Some("Only the authoritative world can retain transition state.".to_string())
        } else {
            None
        };
    }
    if state.authority != "offline" {
        return Some("Save/load unavailable while hosting a network game.".to_string());
    }
    if state.family != "q3" && state.mode == "deathmatch" && !state.match_save {
        return Some("Cannot save a deathmatch game.".to_string());
    }
    if state.family != "q3" && state.intermission && !state.match_save {
        return Some("Cannot save during intermission.".to_string());
    }
    if state.player_health.is_empty() && !state.match_save {
        return Some("No active player to save.".to_string());
    }
    if state.family != "q3" && !state.match_save && state.player_health.iter().any(|health| !health.is_finite() || *health <= 0.0) {
        return Some("Cannot save with a dead player.".to_string());
    }
    None
}

/// `saveCommandPath`: append `.sav` when the name has no extension.
pub fn save_command_path(directory: &str, name: &str) -> Result<String, String> {
    if name.is_empty() {
        return Err("Enter a save name or file path".to_string());
    }
    let full = if std::path::Path::new(name).extension().is_none() {
        format!("{name}.sav")
    } else {
        name.to_string()
    };
    Ok(format!("{directory}/{full}"))
}

/// `containedSaveName`: stay in the directory, avoid the reserved slot.
pub fn contained_save_name(directory: &str, path: &str, extension: &str) -> Result<String, String> {
    let root = std::path::Path::new(directory);
    let target = std::path::Path::new(path);
    let resolved = if target.is_absolute() {
        target.to_path_buf()
    } else {
        root.join(target)
    };
    let name = resolved
        .strip_prefix(root)
        .map_err(|_| format!("Save path is outside the save directory: {directory}"))?;
    let name = name.to_string_lossy().to_string();
    // TS: `containedFileParts(name)` first, then the `current` slot check.
    let parts = contained_file_parts(&name)?;
    if parts.iter().any(|part| is_current_slot(part)) {
        return Err("The current slot is reserved for transition state".to_string());
    }
    if !name.to_lowercase().ends_with(extension) {
        return Err(format!("Save path must end in {extension}"));
    }
    Ok(name)
}

/// `assertLoadPathAllowed`: a `load` outside the save directory is only
/// accepted from the local console (or an explicit override).
pub fn assert_load_path_allowed(
    directory: &str,
    path: &str,
    source_origin: Option<&str>,
    has_producer: bool,
    allow_any_path: bool,
    trusted_directories: &[&str],
) -> Result<(), String> {
    if allow_any_path {
        return Ok(());
    }
    let inside = |root: &str| -> bool {
        let name = lexical_relative(&quake_content::catalog_index::resolve_path(root), &quake_content::catalog_index::resolve_path(path));
        !name.starts_with('/') && name != ".." && !name.starts_with("../")
    };
    if inside(directory) || trusted_directories.iter().any(|root| inside(root)) {
        return Ok(());
    }
    let trusted = match source_origin {
        None => true,
        Some(_) => !has_producer && load_source_allowed(source_origin),
    };
    if trusted {
        return Ok(());
    }
    Err(format!(
        "load of a path outside the save directory is only accepted from the local console; start with --allow-load-paths to allow it from scripts, game modules and remote clients: {}",
        quake_content::catalog_index::resolve_path(path)
    ))
}

/// Node `path.relative(from, to)` over resolved absolute paths.
fn lexical_relative(from: &str, to: &str) -> String {
    let from_parts: Vec<&str> = from.split('/').filter(|part| !part.is_empty()).collect();
    let to_parts: Vec<&str> = to.split('/').filter(|part| !part.is_empty()).collect();
    let mut common = 0;
    while common < from_parts.len() && common < to_parts.len() && from_parts[common] == to_parts[common] {
        common += 1;
    }
    let mut parts: Vec<&str> = Vec::new();
    parts.extend(std::iter::repeat_n("..", from_parts.len() - common));
    parts.extend(&to_parts[common..]);
    parts.join("/")
}

/// `assertLoadPathAllowed` console gate: whether a source may load.
pub fn load_source_allowed(source_origin: Option<&str>) -> bool {
    match source_origin {
        None => true,
        Some("local-console" | "server-console" | "local-seat") => true,
        Some(_) => false,
    }
}

// ---------------------------------------------------------------------------
// Validated purpose wrappers (`SavePurpose` in `save-policy.ts`).

/// `SavePurpose` in `src/persistence/save-policy.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SavePurpose {
    Manual,
    Autosave,
    Transition,
}

impl SavePurpose {
    pub fn name(self) -> &'static str {
        match self {
            Self::Manual => "manual",
            Self::Autosave => "autosave",
            Self::Transition => "transition",
        }
    }

    pub fn from_name(name: &str) -> Result<Self, String> {
        match name {
            "manual" => Ok(Self::Manual),
            "autosave" => Ok(Self::Autosave),
            "transition" => Ok(Self::Transition),
            other => Err(format!("Unknown save purpose: {other}")),
        }
    }

    pub fn is_transition(self) -> bool {
        self == Self::Transition
    }
}

/// Whether `purpose` is a known save purpose.
pub fn valid_save_purpose(purpose: &str) -> bool {
    matches!(purpose, "manual" | "autosave" | "transition")
}

/// `saveUnavailable` over the typed purpose (`SavePurpose` leg).
pub fn save_unavailable_typed(state: &SaveEligibility, purpose: SavePurpose) -> Option<String> {
    save_unavailable(state, purpose.name())
}

// ---------------------------------------------------------------------------
// Contained writes (`writeContainedSave`, `writeContainedNativeFile`,
// `commitContained` in `save-policy.ts` over `core/files/contained.ts`).

/// Named remainder: dirfd-anchored commits. `openContainedParent`
/// holds a Linux directory descriptor so a directory replacement
/// cannot redirect a save; `std::fs` has no equivalent, so the
/// commit below `create_dir_all`+renames by path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ContainedFdRemainder;

impl std::fmt::Display for ContainedFdRemainder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "dirfd-anchored containment is unavailable in this build; commits are path-based")
    }
}

impl std::error::Error for ContainedFdRemainder {}

/// `containedFileParts` (`core/files/contained.ts`): a relative name
/// that stays inside its storage directory.
pub fn contained_file_parts(name: &str) -> Result<Vec<String>, String> {
    let parts: Vec<String> = name.split('/').map(str::to_string).collect();
    if name.is_empty()
        || name.contains('\\')
        || name.contains('\0')
        || name.contains(':')
        || parts.iter().any(|part| part.is_empty() || part == "." || part == "..")
    {
        return Err("File path must be relative and stay inside its storage directory".to_string());
    }
    Ok(parts)
}

fn resolve_under(directory: &str, path: &str) -> Result<std::path::PathBuf, String> {
    let root = std::path::Path::new(directory);
    let target = std::path::Path::new(path);
    // Empty/relative targets resolve against the directory, mirroring
    // `resolve(directory, path)` in TS.
    let resolved = if target.is_absolute() { target.to_path_buf() } else { root.join(target) };
    if root.is_absolute() {
        resolved.strip_prefix(root).map(|_| resolved.clone()).map_err(|_| {
            format!("Save path is outside the save directory: {directory}")
        })?;
        Ok(resolved)
    } else {
        // Relative roots: compare the joined text; the containment
        // helpers below validate the resulting parts either way.
        Ok(resolved)
    }
}

fn relative_name(directory: &str, path: &str) -> Result<String, String> {
    let resolved = resolve_under(directory, path)?;
    let root = std::path::Path::new(directory);
    if root.is_absolute() {
        let name = resolved.strip_prefix(root).map_err(|_| {
            format!("Save path is outside the save directory: {directory}")
        })?;
        return Ok(name.to_string_lossy().into_owned());
    }
    // Relative-root fallback: the requested path itself, validated by
    // `contained_file_parts` at the call site. Absolute paths that
    // escaped were already rejected above only for absolute roots;
    // reject absolute targets here outright.
    if std::path::Path::new(path).is_absolute() && !path.starts_with(directory) {
        return Err(format!("Save path is outside the save directory: {directory}"));
    }
    let stripped = path.strip_prefix(directory).unwrap_or(path);
    let name = stripped.trim_start_matches('/').to_string();
    if name.is_empty() || name == ".." || name.starts_with("../") {
        return Err(format!("Save path is outside the save directory: {directory}"));
    }
    Ok(name)
}

fn is_current_slot(part: &str) -> bool {
    let stripped = part.strip_suffix(".sav").or_else(|| part.strip_suffix(".SAV")).unwrap_or(part);
    let stripped = if stripped.len() >= 4 && stripped[stripped.len() - 4..].eq_ignore_ascii_case(".sav") {
        &stripped[..stripped.len() - 4]
    } else {
        stripped
    };
    stripped.eq_ignore_ascii_case("current")
}

/// Unique temp suffix without a UUID crate (pid + time + counter).
fn tmp_nonce() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| (d.as_nanos() as u64) ^ (COUNTER.fetch_add(1, Ordering::Relaxed) << 32) ^ (std::process::id() as u64))
        .unwrap_or(COUNTER.fetch_add(1, Ordering::Relaxed));
    format!("{nonce:08x}")
}

/// `commitContained`: mkdir parents, write + fsync a temp in the
/// parent directory, rename over the leaf, fsync the parent.
pub fn commit_contained(directory: &str, name: &str, bytes: &[u8]) -> std::io::Result<()> {
    contained_file_parts(name).map_err(|message| std::io::Error::new(std::io::ErrorKind::InvalidInput, message))?;
    let directory_path = std::path::Path::new(directory);
    let parent = directory_path.join(std::path::Path::new(name).parent().unwrap_or(std::path::Path::new("")));
    let leaf = std::path::Path::new(name).file_name().unwrap_or_default().to_string_lossy().into_owned();
    std::fs::create_dir_all(&parent)?;
    let temporary = parent.join(format!(".{leaf}.{}.tmp", tmp_nonce()));
    let write = std::fs::write(&temporary, bytes);
    if let Err(error) = write {
        let _ = std::fs::remove_file(&temporary);
        return Err(error);
    }
    if let Ok(file) = std::fs::File::open(&temporary) {
        let _ = file.sync_all();
    }
    std::fs::rename(&temporary, parent.join(&leaf))?;
    let _ = std::fs::File::open(directory_path).and_then(|dir| dir.sync_all());
    Ok(())
}

/// `writeContainedSave`: `.sav` saves contained in the directory.
pub fn write_contained_save(directory: &str, path: &str, bytes: &[u8], extension: &str) -> std::io::Result<()> {
    let name = match contained_save_name(directory, path, extension) {
        Ok(name) => name,
        Err(message) => return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, message)),
    };
    commit_contained(directory, &name, bytes)
}

/// `writeContainedNativeFile`: native save-folder files (`server.ssv`,
/// `MAP.sv2`, `current/`): contained like any save, but with no fixed
/// extension and the `current` folder allowed.
pub fn write_contained_native_file(directory: &str, path: &str, bytes: &[u8]) -> std::io::Result<()> {
    let name = match relative_name(directory, path) {
        Ok(name) => name,
        Err(message) => return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, message)),
    };
    if name.is_empty() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!("Save path is outside the save directory: {directory}"),
        ));
    }
    if let Err(message) = contained_file_parts(&name) {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, message));
    }
    commit_contained(directory, &name, bytes)
}

#[cfg(test)]
mod save_policy_tests {
    use super::*;

    fn state() -> SaveEligibility {
        SaveEligibility {
            family: "q2".to_string(),
            authority: "offline".to_string(),
            mode: "coop".to_string(),
            match_save: false,
            active: true,
            intermission: false,
            player_health: vec![100.0],
        }
    }

    #[test]
    fn unavailable() {
        assert_eq!(save_unavailable(&state(), "manual"), None);
        let mut inactive = state();
        inactive.active = false;
        assert_eq!(save_unavailable(&inactive, "manual"), Some("No active world to save.".to_string()));
        let mut remote = state();
        remote.authority = "remote".to_string();
        assert_eq!(save_unavailable(&remote, "transition"), Some("Only the authoritative world can retain transition state.".to_string()));
        assert_eq!(save_unavailable(&remote, "manual"), Some("Save/load unavailable while hosting a network game.".to_string()));
        let mut dead = state();
        dead.player_health = vec![0.0];
        assert_eq!(save_unavailable(&dead, "manual"), Some("Cannot save with a dead player.".to_string()));
        let mut q3 = state();
        q3.family = "q3".to_string();
        q3.mode = "deathmatch".to_string();
        assert_eq!(save_unavailable(&q3, "manual"), None);
    }

    #[test]
    fn names() {
        assert_eq!(save_command_path("saves", "quick"), Ok("saves/quick.sav".to_string()));
        assert_eq!(save_command_path("saves", "quick.sav"), Ok("saves/quick.sav".to_string()));
        assert!(save_command_path("saves", "").is_err());
        assert_eq!(contained_save_name("saves", "quick.sav", ".sav"), Ok("quick.sav".to_string()));
        assert!(contained_save_name("saves", "current.sav", ".sav").is_err());
        assert!(contained_save_name("saves", "quick.txt", ".sav").is_err());
        assert!(load_source_allowed(Some("local-console")));
        assert!(!load_source_allowed(Some("remote-client")));
        assert!(load_source_allowed(None));
    }

    #[test]
    fn load_paths() {
        assert_eq!(lexical_relative("/a/b", "/a/b/c"), "c");
        assert_eq!(lexical_relative("/a/b", "/a/b"), "");
        assert_eq!(lexical_relative("/a/b", "/a/c"), "../c");
        assert_eq!(lexical_relative("/a/b/c", "/a"), "../..");
        // Override wins immediately.
        assert!(assert_load_path_allowed("/saves", "/elsewhere/x.sav", Some("remote-client"), false, true, &[]).is_ok());
        // Inside the directory is always fine.
        assert!(assert_load_path_allowed("/saves", "/saves/x.sav", Some("remote-client"), false, false, &[]).is_ok());
        // A trusted directory outside the save directory counts as inside.
        assert!(assert_load_path_allowed("/saves", "/shared/x.sav", Some("remote-client"), false, false, &["/shared"]).is_ok());
        // Outside with a remote source is refused.
        let refused = assert_load_path_allowed("/saves", "/elsewhere/x.sav", Some("remote-client"), false, false, &[]);
        assert!(refused.is_err());
        assert!(refused.unwrap_err().contains("--allow-load-paths"));
        // Outside from the local console without a producer is fine.
        assert!(assert_load_path_allowed("/saves", "/elsewhere/x.sav", Some("local-console"), false, false, &[]).is_ok());
        // A producer makes even a local origin untrusted.
        assert!(assert_load_path_allowed("/saves", "/elsewhere/x.sav", Some("local-console"), true, false, &[]).is_err());
        // No source at all is trusted.
        assert!(assert_load_path_allowed("/saves", "/elsewhere/x.sav", None, false, false, &[]).is_ok());
    }

    #[test]
    fn purposes_validated() {
        assert_eq!(SavePurpose::from_name("manual").unwrap(), SavePurpose::Manual);
        assert_eq!(SavePurpose::from_name("autosave").unwrap(), SavePurpose::Autosave);
        assert_eq!(SavePurpose::from_name("transition").unwrap(), SavePurpose::Transition);
        assert!(SavePurpose::from_name("bogus").is_err());
        assert!(valid_save_purpose("manual"));
        assert!(!valid_save_purpose("bogus"));
        assert!(SavePurpose::Transition.is_transition());
        assert!(!SavePurpose::Manual.is_transition());
        assert_eq!(save_unavailable_typed(&state(), SavePurpose::Manual), None);
        let mut remote = state();
        remote.authority = "remote".to_string();
        assert_eq!(
            save_unavailable_typed(&remote, SavePurpose::Transition),
            Some("Only the authoritative world can retain transition state.".to_string())
        );
    }

    #[test]
    fn contained_file_rules() {
        assert_eq!(contained_file_parts("sub/quick.sav").unwrap(), vec!["sub".to_string(), "quick.sav".to_string()]);
        assert!(contained_file_parts("").is_err());
        assert!(contained_file_parts("a\\b.sav").is_err());
        assert!(contained_file_parts("a:b.sav").is_err());
        assert!(contained_file_parts("../escape.sav").is_err());
        assert!(contained_file_parts("a//b.sav").is_err());
        assert!(contained_file_parts("a/./b.sav").is_err());
        assert!(contained_save_name("saves", "CURRENT.sav", ".sav").is_err());
        assert!(contained_save_name("saves", "current", ".sav").is_err());
        assert!(contained_save_name("saves", "sub/current.sav", ".sav").is_err());
        assert_eq!(contained_save_name("saves", "sub/quick.sav", ".sav").unwrap(), "sub/quick.sav");
    }

    #[test]
    fn contained_writes_commit() {
        let root = std::env::temp_dir().join(format!("quake-save-policy-{}-{}", std::process::id(), tmp_nonce()));
        let dir = root.to_string_lossy().into_owned();
        write_contained_save(&dir, "quick.sav", b"save-bytes", ".sav").unwrap();
        assert_eq!(std::fs::read(root.join("quick.sav")).unwrap(), b"save-bytes");
        write_contained_save(&dir, "sub/nested.sav", b"nested", ".sav").unwrap();
        assert_eq!(std::fs::read(root.join("sub/nested.sav")).unwrap(), b"nested");
        // Reserved slot and escapes never reach the filesystem.
        assert!(write_contained_save(&dir, "current.sav", b"x", ".sav").is_err());
        assert!(write_contained_native_file(&dir, "/etc/passwd", b"x").is_err());
        // Native files carry their own names and may use `current/`.
        write_contained_native_file(&dir, "server.ssv", b"ssv").unwrap();
        assert_eq!(std::fs::read(root.join("server.ssv")).unwrap(), b"ssv");
        write_contained_native_file(&dir, "current/state.ssv2", b"state").unwrap();
        assert_eq!(std::fs::read(root.join("current/state.ssv2")).unwrap(), b"state");
        // Overwrite replaces through the temp+rename commit.
        write_contained_save(&dir, "quick.sav", b"v2", ".sav").unwrap();
        assert_eq!(std::fs::read(root.join("quick.sav")).unwrap(), b"v2");
        std::fs::remove_dir_all(&root).ok();
    }
}
