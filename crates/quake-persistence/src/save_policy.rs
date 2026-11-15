// SPDX-License-Identifier: GPL-2.0-or-later
//! Save admission policy.
//! Pure decisions from `src/persistence/save-policy.ts`
//! (`saveUnavailable`, `saveCommandPath`, `assertLoadPathAllowed`
//! gate, `containedSaveName`): filesystem commits stay host-side.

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
    let parts: Vec<String> = name.components().map(|component| component.as_os_str().to_string_lossy().to_string()).collect();
    if parts.iter().any(|part| part.trim_end_matches(".sav").eq_ignore_ascii_case("current")) {
        return Err("The current slot is reserved for transition state".to_string());
    }
    let name = name.to_string_lossy().to_string();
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
}
