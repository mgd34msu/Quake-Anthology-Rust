// SPDX-License-Identifier: GPL-2.0-or-later
//! Application asset ownership.
//! Port of `src/app/bootstrap/assets.ts` (`ApplicationAssets`,
//! `paletteFor`, `shaderPaths`, `createWorldAssets`).
//!
//! Presentation caches are distinct from authoritative map and game
//! state. Byte loading, decoding, and renderer upload stay behind the
//! [`AssetHost`] seam; the cache, ordering, and refresh state machines
//! are real and tested.

use std::collections::{HashMap, HashSet};

use quake_contracts::content::GameFamily;

/// `paletteFor` path for a family (`None` for Q3, which has no palette).
pub fn palette_path(family: GameFamily) -> Option<&'static str> {
    match family {
        GameFamily::Q1 => Some("gfx/palette.lmp"),
        GameFamily::Q2 => Some("pics/colormap.pcx"),
        GameFamily::Q3 => None,
    }
}

/// Error when a family's palette asset is absent.
pub fn palette_missing(family: GameFamily) -> String {
    match palette_path(family) {
        Some(path) => format!("Selected {} content has no {path}", family.as_str()),
        None => format!("Selected {} content has no palette", family.as_str()),
    }
}

/// One shader-path candidate from one mount.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShaderSource {
    /// Archive entries sorted by ordinal (file position in the zip).
    Archive(Vec<(u32, String)>),
    /// Names of loose `scripts/*.shader` files, already sorted.
    Directory(Vec<String>),
}

/// `shaderPaths` order: highest-priority mount first, zip order within
/// an archive, sorted names in a directory; first name wins, deduped
/// case-insensitively.
pub fn order_shader_paths(sources: &[ShaderSource]) -> Vec<String> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut paths: Vec<String> = Vec::new();
    for source in sources {
        let candidates: Vec<String> = match source {
            ShaderSource::Archive(entries) => {
                let mut sorted = entries.clone();
                sorted.sort_by_key(|(ordinal, _)| *ordinal);
                sorted
                    .into_iter()
                    .filter(|(_, path)| is_shader_script(path))
                    .map(|(_, path)| path.clone())
                    .collect()
            }
            ShaderSource::Directory(names) => names
                .iter()
                .filter(|name| name.to_lowercase().ends_with(".shader"))
                .map(|name| format!("scripts/{name}"))
                .collect(),
        };
        for path in candidates {
            if seen.insert(path.to_lowercase()) {
                paths.push(path);
            }
        }
    }
    paths
}

/// `scripts/<name>.shader` (case-insensitive).
pub fn is_shader_script(path: &str) -> bool {
    let lower = path.to_lowercase();
    if !lower.ends_with(".shader") {
        return false;
    }
    match lower.strip_prefix("scripts/") {
        Some(rest) => !rest.is_empty() && !rest.contains('/'),
        None => false,
    }
}

/// Directory file names in `shaderPaths` sort order (case-insensitive).
pub fn sort_shader_names(names: &[String]) -> Vec<String> {
    let mut sorted = names.to_vec();
    sorted.sort_by(|left, right| left.to_lowercase().cmp(&right.to_lowercase()));
    sorted
}

/// `materialMovie` path resolution: truncate at NUL, default
/// `video/<name>` when the argument has no separator.
pub fn material_movie_path(argument: &str) -> String {
    let name = match argument.find('\0') {
        Some(end) => &argument[..end],
        None => argument,
    };
    if name.contains('/') || name.contains('\\') {
        name.to_string()
    } else {
        format!("video/{name}")
    }
}

/// Material movies accept only roq/cin/ogv bytes.
pub fn is_material_movie(path: &str) -> bool {
    let lower = path.to_lowercase();
    ["roq", "cin", "ogv"].iter().any(|extension| {
        lower
            .rsplit('.')
            .next()
            .map(|found| found == *extension)
            .unwrap_or(false)
    })
}

/// `q2LightModulate`: Quake II worlds are lit at double intensity.
pub fn light_modulate(family: GameFamily) -> f64 {
    if family == GameFamily::Q2 {
        2.0
    } else {
        1.0
    }
}

/// Model addressing: inline (`*N`) brush models vs file models.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModelAddress {
    Inline { index: usize },
    File { path: String },
}

/// `model(content, path)`: `*` selects an inline model; `.bsp` files
/// are brush scenes.
pub fn model_address(path: &str) -> ModelAddress {
    if let Some(rest) = path.strip_prefix('*') {
        if let Ok(index) = rest.parse::<usize>() {
            return ModelAddress::Inline { index };
        }
    }
    ModelAddress::File {
        path: path.to_string(),
    }
}

/// Is a file model a `.bsp` brush scene.
pub fn is_brush_model(path: &str) -> bool {
    path.to_lowercase().ends_with(".bsp")
}

/// Host seam for byte loading and renderer-side material registration.
pub trait AssetHost {
    fn provider_family(&self, content: &str) -> Option<GameFamily>;
    fn load_shaders(&mut self, content: &str, paths: &[String]) -> Result<(), String>;
    fn dialect_family(&self, content: &str) -> GameFamily {
        self.provider_family(content).unwrap_or(GameFamily::Q1)
    }
}

/// `ApplicationAssets` cache and refresh state machine.
///
/// The host trait seam stands in for `LoadedApplicationContent`,
/// `SceneTextureLoader`, `SceneShaderRegistry`, and the world scenes;
/// all cache/error/refresh semantics live here.
#[derive(Clone, Debug, Default)]
pub struct ApplicationAssets {
    providers: HashMap<String, GameFamily>,
    closed: bool,
    refresh_pending: bool,
    warned: HashSet<String>,
    world_loaded: bool,
}

impl ApplicationAssets {
    pub fn new() -> Self {
        Self::default()
    }

    /// Reports a missing optional resource once per key.
    pub fn warn_once(&mut self, key: &str) -> bool {
        self.warned.insert(key.to_string())
    }

    pub fn provider(&mut self, content: &str, host: &mut impl AssetHost) -> Result<GameFamily, String> {
        if self.closed {
            return Err("Application assets are closed".to_string());
        }
        if let Some(family) = self.providers.get(content) {
            return Ok(*family);
        }
        let family = host.provider_family(content).ok_or_else(|| format!("Unknown content: {content}"))?;
        self.providers.insert(content.to_string(), family);
        Ok(family)
    }

    pub fn load_world(&mut self) -> bool {
        if self.world_loaded {
            return false;
        }
        self.world_loaded = true;
        true
    }

    /// `prepareImageRefresh`: only one pending refresh at a time.
    pub fn begin_refresh(&mut self) -> Result<(), String> {
        if self.closed {
            return Err("Application assets are closed".to_string());
        }
        if self.refresh_pending {
            return Err("Previous image refresh has not finished rebinding".to_string());
        }
        self.refresh_pending = true;
        Ok(())
    }

    pub fn finish_refresh(&mut self) {
        self.refresh_pending = false;
    }

    pub fn close(&mut self) {
        if self.closed {
            return;
        }
        self.closed = true;
        self.finish_refresh();
        self.providers.clear();
    }

    pub fn is_closed(&self) -> bool {
        self.closed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Host;

    impl AssetHost for Host {
        fn provider_family(&self, content: &str) -> Option<GameFamily> {
            match content {
                "q1:classic" => Some(GameFamily::Q1),
                "q2:classic" => Some(GameFamily::Q2),
                "q3:classic" => Some(GameFamily::Q3),
                _ => None,
            }
        }
        fn load_shaders(&mut self, _content: &str, _paths: &[String]) -> Result<(), String> {
            Ok(())
        }
    }

    #[test]
    fn palette_paths_by_family() {
        assert_eq!(palette_path(GameFamily::Q1), Some("gfx/palette.lmp"));
        assert_eq!(palette_path(GameFamily::Q2), Some("pics/colormap.pcx"));
        assert_eq!(palette_path(GameFamily::Q3), None);
        assert!(palette_missing(GameFamily::Q1).contains("gfx/palette.lmp"));
    }

    #[test]
    fn shader_order_keeps_mount_priority_and_dedups() {
        let sources = vec![
            ShaderSource::Archive(vec![(2, "scripts/b.shader".to_string()), (1, "SCRIPTS/A.SHADER".to_string())]),
            ShaderSource::Directory(vec!["c.shader".to_string(), "A.shader".to_string()]),
        ];
        assert_eq!(
            order_shader_paths(&sources),
            vec!["SCRIPTS/A.SHADER", "scripts/b.shader", "scripts/c.shader"]
        );
    }

    #[test]
    fn shader_script_test() {
        assert!(is_shader_script("scripts/prog.shader"));
        assert!(is_shader_script("SCRIPTS/PROG.SHADER"));
        assert!(!is_shader_script("scripts/sub/prog.shader"));
        assert!(!is_shader_script("other/prog.shader"));
        assert!(!is_shader_script("scripts/prog.cfg"));
    }

    #[test]
    fn shader_names_sort_case_insensitively() {
        let names = vec!["b.shader".to_string(), "A.shader".to_string()];
        assert_eq!(sort_shader_names(&names), vec!["A.shader", "b.shader"]);
    }

    #[test]
    fn material_movie_paths() {
        assert_eq!(material_movie_path("intro"), "video/intro");
        assert_eq!(material_movie_path("video/intro"), "video/intro");
        assert_eq!(material_movie_path("dir\\intro"), "dir\\intro");
        assert_eq!(material_movie_path("intro\0junk"), "video/intro");
        assert!(is_material_movie("video/intro.roq"));
        assert!(is_material_movie("video/intro.CIN"));
        assert!(is_material_movie("video/intro.ogv"));
        assert!(!is_material_movie("video/intro.mp4"));
    }

    #[test]
    fn light_modulate_by_family() {
        assert_eq!(light_modulate(GameFamily::Q2), 2.0);
        assert_eq!(light_modulate(GameFamily::Q1), 1.0);
        assert_eq!(light_modulate(GameFamily::Q3), 1.0);
    }

    #[test]
    fn model_addressing() {
        assert_eq!(model_address("*3"), ModelAddress::Inline { index: 3 });
        assert_eq!(model_address("*x"), ModelAddress::File { path: "*x".to_string() });
        assert_eq!(
            model_address("models/monster/tris.md2"),
            ModelAddress::File { path: "models/monster/tris.md2".to_string() }
        );
        assert!(is_brush_model("maps/dm1.bsp"));
        assert!(!is_brush_model("models/monster/tris.md2"));
    }

    #[test]
    fn providers_cache_and_close() {
        let mut assets = ApplicationAssets::new();
        let mut host = Host;
        assert_eq!(assets.provider("q1:classic", &mut host).unwrap(), GameFamily::Q1);
        assert_eq!(assets.provider("q1:classic", &mut host).unwrap(), GameFamily::Q1);
        assert!(assets.provider("missing", &mut host).is_err());
        assets.close();
        assert!(assets.is_closed());
        assert_eq!(
            assets.provider("q1:classic", &mut host),
            Err("Application assets are closed".to_string())
        );
        assets.close();
    }

    #[test]
    fn refresh_state_machine() {
        let mut assets = ApplicationAssets::new();
        assert!(assets.begin_refresh().is_ok());
        assert_eq!(
            assets.begin_refresh(),
            Err("Previous image refresh has not finished rebinding".to_string())
        );
        assets.finish_refresh();
        assert!(assets.begin_refresh().is_ok());
        assets.finish_refresh();
        assets.close();
        assert_eq!(
            assets.begin_refresh(),
            Err("Application assets are closed".to_string())
        );
    }

    #[test]
    fn warn_once_reports_each_key_once() {
        let mut assets = ApplicationAssets::new();
        assert!(assets.warn_once("missing-shader"));
        assert!(!assets.warn_once("missing-shader"));
        assert!(assets.warn_once("missing-sound"));
    }

    #[test]
    fn world_loads_once() {
        let mut assets = ApplicationAssets::new();
        assert!(assets.load_world());
        assert!(!assets.load_world());
    }
}
