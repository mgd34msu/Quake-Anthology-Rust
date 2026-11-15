// NEEDS-LIB-REGISTRATION: pub mod app_q3client_assets; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 client assets live layer.
//! Port of `src/app/bootstrap/q3-client/assets.ts`:
//! `registerQ3ModelRequest` / `registerQ3ShaderRequest` path
//! normalization with `DEFAULT_MODEL`/null fallbacks, the
//! `ApplicationQ3Assets` name table (`has`/`list`/`readSync`),
//! synchronous-asset extensions, and `contentFor` routing
//! (player/weapon content overrides). Mount opens stay host-bound.

use std::collections::{HashMap, HashSet};

/// Default model returned for unnormalizable model paths.
pub const DEFAULT_MODEL_PATH: &str = "default";

/// Synchronous-asset extensions retained at create time.
pub const SYNC_EXTENSIONS: [&str; 7] = [".menu", ".hud", ".txt", ".cfg", ".voice", ".vc", ".h"];

/// Sound prefix for retained sync sounds.
pub const SYNC_SOUND_PREFIX: &str = "sound/";

/// Player model prefix routed to character content.
pub const PLAYER_MODEL_PREFIX: &str = "models/players/";

/// Weapon model prefixes routed to weapon content.
pub const WEAPON_MODEL_PREFIXES: [&str; 3] =
    ["models/weapons2/", "models/weaphits/", "models/ammo/"];

/// Path validity failure kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PathError {
    Invalid,
}

/// Normalize a Q3 model/shader path. Dynamic `*` paths pass through.
pub fn normalize_q3_path(path: &str) -> Result<String, PathError> {
    if path.starts_with('*') {
        return Ok(path.to_string());
    }
    if path.is_empty() || path.contains("..") || path.starts_with('/') || path.contains('\\') {
        return Err(PathError::Invalid);
    }
    if path
        .chars()
        .any(|c| (c as u32) < 0x20 || (c as u32) == 0x7f)
    {
        return Err(PathError::Invalid);
    }
    Ok(path.to_string())
}

/// `registerQ3ModelRequest`: invalid paths fall back to the default model.
pub fn register_q3_model_request(path: &str) -> String {
    match normalize_q3_path(path) {
        Ok(normalized) => normalized,
        Err(_) => DEFAULT_MODEL_PATH.to_string(),
    }
}

/// `registerQ3ShaderRequest`: invalid paths yield no shader.
pub fn register_q3_shader_request(path: &str) -> Option<String> {
    normalize_q3_path(path).ok()
}

/// Is a retained path synchronous (menu/hud/txt/cfg/voice/vc/h or sound media)?
pub fn is_sync_asset_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    if SYNC_EXTENSIONS.iter().any(|ext| lower.ends_with(ext)) {
        return true;
    }
    lower.starts_with(SYNC_SOUND_PREFIX) && (lower.ends_with(".wav") || lower.ends_with(".ogg"))
}

/// Name table (`has`/`list` over lowercased names).
#[derive(Clone, Debug, Default)]
pub struct Q3AssetNames {
    names: HashSet<String>,
}

impl Q3AssetNames {
    pub fn new() -> Self {
        Self {
            names: HashSet::new(),
        }
    }

    pub fn insert(&mut self, path: &str) {
        self.names.insert(path.to_ascii_lowercase());
    }

    pub fn has(&self, path: &str) -> bool {
        self.names.contains(&path.to_ascii_lowercase())
    }

    pub fn list(&self, prefix: &str) -> Vec<String> {
        let lower_prefix = prefix.to_ascii_lowercase();
        let mut out: Vec<String> = self
            .names
            .iter()
            .filter(|name| name.starts_with(&lower_prefix))
            .cloned()
            .collect();
        out.sort();
        out
    }

    pub fn len(&self) -> usize {
        self.names.len()
    }
}

/// Redirect class (`contentFor` in TS).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q3ContentRoute {
    Selected,
    Character,
    Weapon,
}

/// Route a path to its owning content.
pub fn q3_content_route(
    path: &str,
    scope_source: bool,
    character_is_q3: bool,
    has_q3_weapon: bool,
) -> Q3ContentRoute {
    if scope_source {
        return Q3ContentRoute::Selected;
    }
    if path.starts_with(PLAYER_MODEL_PREFIX) && character_is_q3 {
        return Q3ContentRoute::Character;
    }
    if WEAPON_MODEL_PREFIXES
        .iter()
        .any(|prefix| path.starts_with(prefix))
        && has_q3_weapon
    {
        return Q3ContentRoute::Weapon;
    }
    Q3ContentRoute::Selected
}

/// Sound-name normalization for the sound bank lookup.
pub fn q3_sound_name(name: &str) -> String {
    let stripped = name.strip_prefix('#').unwrap_or(name);
    let prefixed = if stripped.starts_with("sound/") {
        stripped.to_string()
    } else {
        format!("sound/{stripped}")
    };
    prefixed.to_ascii_lowercase()
}

/// Retained sync bytes map (`readSync` owner).
pub type RetainedAssets = HashMap<String, Vec<u8>>;

/// Read retained bytes for a path (fail-closed when unretained).
pub fn read_sync(retained: &RetainedAssets, path: &str) -> Result<Vec<u8>, String> {
    let key = path.to_ascii_lowercase();
    retained
        .get(&key)
        .cloned()
        .ok_or_else(|| format!("Q3 source requested an unretained synchronous asset: {path}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_request_fallbacks() {
        assert_eq!(
            register_q3_model_request("models/players/visor.md3"),
            "models/players/visor.md3"
        );
        assert_eq!(register_q3_model_request("*dynamic"), "*dynamic");
        assert_eq!(register_q3_model_request(""), DEFAULT_MODEL_PATH);
        assert_eq!(register_q3_model_request("../escape"), DEFAULT_MODEL_PATH);
        assert_eq!(register_q3_model_request("/abs/path"), DEFAULT_MODEL_PATH);
    }

    #[test]
    fn shader_request_fallbacks() {
        assert_eq!(
            register_q3_shader_request("gfx/foo.tga"),
            Some("gfx/foo.tga".to_string())
        );
        assert_eq!(register_q3_shader_request(""), None);
    }

    #[test]
    fn sync_extension_gate() {
        assert!(is_sync_asset_path("menu.cfg"));
        assert!(is_sync_asset_path("sound/weapons/rocket.wav"));
        assert!(is_sync_asset_path("sound/x.ogg"));
        assert!(!is_sync_asset_path("models/players/visor.md3"));
        // TS filters by extension /\.(menu|hud|txt|cfg|voice|vc|h)$/i so sound/x.txt is sync via .txt
        assert!(is_sync_asset_path("sound/x.txt"));
    }

    #[test]
    fn names_has_and_list() {
        let mut names = Q3AssetNames::new();
        names.insert("Sound/WeapShot.wav");
        names.insert("menu.cfg");
        assert!(names.has("sound/weapshot.wav"));
        assert!(!names.has("other"));
        assert_eq!(names.list("sound/").len(), 1);
        assert_eq!(names.list("").len(), 2);
    }

    #[test]
    fn content_route_matrix() {
        assert_eq!(
            q3_content_route("models/players/a.md3", true, true, true),
            Q3ContentRoute::Selected
        );
        assert_eq!(
            q3_content_route("models/players/a.md3", false, true, true),
            Q3ContentRoute::Character
        );
        assert_eq!(
            q3_content_route("models/weapons2/a.md3", false, false, true),
            Q3ContentRoute::Weapon
        );
        assert_eq!(
            q3_content_route("models/weapons2/a.md3", false, false, false),
            Q3ContentRoute::Selected
        );
        assert_eq!(
            q3_content_route("gfx/x.tga", false, true, true),
            Q3ContentRoute::Selected
        );
        assert_eq!(
            q3_sound_name("#weapons/rocket.wav"),
            "sound/weapons/rocket.wav"
        );
        assert_eq!(q3_sound_name("sound/x.wav"), "sound/x.wav");
        assert_eq!(q3_sound_name("x.wav"), "sound/x.wav");
    }
}
