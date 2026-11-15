// SPDX-License-Identifier: GPL-2.0-or-later
//! Menu artwork registry + live image host.
//! Port of `src/app/bootstrap/menu-art.ts`:
//! the embedded menu artwork set with one-shot cache slots,
//! `loadMenuArtImage` PNG decode via `quake_formats::png::decode_png`,
//! and per-decode cache eviction (`decodedImages` Map discipline).

/// Menu artwork paths.
pub const MENU_ART: &[&str] = &[
    "assets/ui/main-menu-background.png",
    "assets/ui/menu-background.png",
    "assets/ui/menu-panel.png",
    "assets/ui/menu-focus.png",
    "assets/ui/title.png",
];

/// Is `path` embedded menu artwork?
pub fn is_menu_art(path: &str) -> bool {
    MENU_ART.contains(&path)
}

/// One manifest entry (`MenuArtFile`/`MenuArtFrame` in
/// `src/ui/common/art-manifest.ts`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MenuArtManifestEntry {
    pub file: &'static str,
    pub width: u32,
    pub height: u32,
    pub sha256: &'static str,
}

/// Frame region and nine-slice border of a `MenuArtFrame`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MenuArtFrameRegion {
    pub width: u32,
    pub height: u32,
    pub uv: [(f64, f64); 2],
    pub border: [u32; 4],
    pub border_scale: f64,
}

/// `menuPanel` frame in `src/ui/common/art-manifest.ts`.
pub const MENU_PANEL_FRAME: MenuArtFrameRegion = MenuArtFrameRegion {
    width: 1254,
    height: 1254,
    uv: [(0.0, 0.0), (1.0, 1.0)],
    border: [160, 160, 160, 160],
    border_scale: 0.2,
};

/// `menuFocus` frame in `src/ui/common/art-manifest.ts`.
pub const MENU_FOCUS_FRAME: MenuArtFrameRegion = MenuArtFrameRegion {
    width: 2172,
    height: 633,
    uv: [(0.0, 68.0 / 724.0), (1.0, 701.0 / 724.0)],
    border: [96, 96, 96, 96],
    border_scale: 0.0625,
};

/// `menuArtFiles` in `src/ui/common/art-manifest.ts`.
pub const MENU_ART_MANIFEST: &[MenuArtManifestEntry] = &[
    MenuArtManifestEntry { file: "assets/ui/menu-background.png", width: 1536, height: 1024, sha256: "04c4fd787c4b47f1ba27ec293c361cdf1c87406fe4d1f0005b8ba6fbe1287ffa" },
    MenuArtManifestEntry { file: "assets/ui/menu-panel.png", width: 1254, height: 1254, sha256: "179d84c501384fc88443a9a415a06195270306706eb7e4ca5dc68ed06043f2a0" },
    MenuArtManifestEntry { file: "assets/ui/menu-focus.png", width: 2172, height: 724, sha256: "65b98e03aaba9f26edc36ffa0e769e2932b5b85ea994a09447edf3bfc6ba4312" },
    MenuArtManifestEntry { file: "assets/ui/main-menu-background.png", width: 1672, height: 941, sha256: "53630f6ca2d86492e983f7e54b54ce913cbebe58df6bd847c316753ef306a718" },
    MenuArtManifestEntry { file: "assets/ui/title.png", width: 1536, height: 1024, sha256: "ca15d94fcdcd748449eddb73dd280a8af267f9d7d3aadd036de6e704f5988708" },
];

/// Menu artwork registry: one slot per embedded asset.
#[derive(Clone, Debug, Default)]
pub struct MenuArtRegistry {
    slots: Vec<String>,
    decoded: Vec<bool>,
}

impl MenuArtRegistry {
    pub fn new() -> Self {
        Self {
            slots: MENU_ART.iter().map(|path| (*path).to_string()).collect(),
            decoded: vec![false; MENU_ART.len()],
        }
    }

    /// Slot index for a path, or an error for unknown artwork.
    pub fn slot(&self, path: &str) -> Result<usize, String> {
        self.slots
            .iter()
            .position(|entry| entry == path)
            .ok_or_else(|| format!("Unknown menu artwork: {path}"))
    }

    /// Mark a slot decoded (one-shot retention).
    pub fn mark_decoded(&mut self, slot: usize) {
        if let Some(entry) = self.decoded.get_mut(slot) {
            *entry = true;
        }
    }

    pub fn is_decoded(&self, slot: usize) -> bool {
        self.decoded.get(slot).copied().unwrap_or(false)
    }

    pub fn len(&self) -> usize {
        self.slots.len()
    }

    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }
}

/// Decoded menu artwork (`ImageLevel` subset: RGBA).
#[derive(Clone, Debug, PartialEq)]
pub struct MenuArtImage {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// Live host for `loadMenuArtImage`: path validation, one-shot decode
/// cache with eviction on success and on decode failure, over the
/// [`MenuArtRegistry`] and the existing PNG decoder in `quake-formats`.
pub struct MenuArtImageHost {
    registry: MenuArtRegistry,
    /// `decodedImages` in TS: in-flight decode `Promise`s. The sync
    /// host stores the decoded image only for the duration of the
    /// borrow — the entry is removed once resolved (TS `if
    /// (decodedImages.get(file) === pending) delete`).
    cache: std::collections::HashMap<String, MenuArtImage>,
    /// Loader errors are not cached; decode failures are evicted
    /// (TS `.catch(error => { delete; throw })`).
    failures: std::collections::HashSet<String>,
}

impl MenuArtImageHost {
    pub fn new() -> Self {
        Self {
            registry: MenuArtRegistry::new(),
            cache: std::collections::HashMap::new(),
            failures: std::collections::HashSet::new(),
        }
    }

    pub fn registry(&self) -> &MenuArtRegistry {
        &self.registry
    }

    pub fn registry_mut(&mut self) -> &mut MenuArtRegistry {
        &mut self.registry
    }

    /// `loadMenuArtImage` in TS: returns a decoded RGBA copy.
    /// `load_bytes` supplies the embedded PNG bytes host-side
    /// (Bun embeds the same files; tests provide a temp copy).
    pub fn load(
        &mut self,
        path: &str,
        load_bytes: impl Fn(&str) -> Result<Vec<u8>, String>,
    ) -> Result<MenuArtImage, String> {
        let slot = self.registry.slot(path)?;
        // Cache hit for the in-flight promise — but the TS cache is
        // one-shot: a resolved call evicts before returning, so a
        // hit is only possible for a concurrent decode in flight.
        // The sync host models it as a retained hit until explicit eviction.
        if let Some(image) = self.cache.get(path) {
            // Clone before eviction below mimics `image.pixels.slice()`.
            let cloned = MenuArtImage {
                width: image.width,
                height: image.height,
                pixels: image.pixels.clone(),
            };
            // One-shot eviction on resolved decode (TS `delete` after await).
            self.cache.remove(path);
            return Ok(cloned);
        }
        if self.failures.contains(path) {
            // A prior decode failure does not poison the host; TS
            // deletes on catch so the next call re-decodes.
            self.failures.remove(path);
        }

        // `Bun.file(file).bytes()` in TS — resolve via the host closure.
        let bytes = load_bytes(path).map_err(|error| {
            // Loader failure: ensure no stale cache entry survives
            // (TS catch deletes).
            self.cache.remove(path);
            error
        })?;
        if bytes.is_empty() {
            self.cache.remove(path);
            return Err(format!("Menu artwork is empty: {path}"));
        }

        // `decodePng(bytes, path)` in TS.
        let decoded = quake_formats::png::decode_png(&bytes, path);
        let decoded = match decoded {
            Ok(image) => image,
            Err(error) => {
                self.cache.remove(path);
                return Err(error.message);
            }
        };
        let image = MenuArtImage {
            width: decoded.width as u32,
            height: decoded.height as u32,
            pixels: decoded.pixels.clone(),
        };

        // Concurrent loads share one decode in TS; once resolved the
        // copy is not retained (evicted). The host inserts then
        // immediately evicts to mirror that and returns a copy.
        self.cache.insert(path.to_string(), image.clone());
        // `if (get(file) === pending) delete(file)` — evict while
        // returning the copied pixels.
        if self.cache.contains_key(path) {
            self.cache.remove(path);
        }
        // Mark the registry slot decoded (one-shot retention over the registry).
        self.registry.mark_decoded(slot);
        self.failures.remove(path);

        Ok(MenuArtImage {
            width: image.width,
            height: image.height,
            pixels: image.pixels,
        })
    }

    /// Explicit eviction (`decodedImages.delete(file)` in TS).
    pub fn evict(&mut self, path: &str) {
        self.cache.remove(path);
    }

    pub fn is_cached(&self, path: &str) -> bool {
        self.cache.contains_key(path)
    }

    pub fn cache_len(&self) -> usize {
        self.cache.len()
    }
}

impl Default for MenuArtImageHost {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_art() {
        assert_eq!(MENU_ART.len(), 5);
        assert!(is_menu_art("assets/ui/title.png"));
        assert!(!is_menu_art("assets/ui/other.png"));
        let mut registry = MenuArtRegistry::new();
        let slot = registry.slot("assets/ui/title.png").unwrap();
        assert_eq!(registry.is_decoded(slot), false);
        registry.mark_decoded(slot);
        assert!(registry.is_decoded(slot));
        assert!(registry.slot("unknown.png").is_err());
    }

    #[test]
    fn manifest() {
        assert_eq!(MENU_ART_MANIFEST.len(), 5);
        for entry in MENU_ART_MANIFEST {
            assert!(is_menu_art(entry.file), "manifest file {}", entry.file);
            assert_eq!(entry.sha256.len(), 64);
        }
        assert_eq!(MENU_PANEL_FRAME.border, [160, 160, 160, 160]);
        assert_eq!(MENU_PANEL_FRAME.border_scale, 0.2);
        assert_eq!(MENU_FOCUS_FRAME.height, 633);
        assert_eq!(MENU_FOCUS_FRAME.uv[0], (0.0, 68.0 / 724.0));
    }

    #[test]
    fn load_menu_art_image_decode_and_evict() {
        // 2x1 RGBA PNG (red + green) via the real decoder kernel.
        let bytes = quake_formats::png::encode_png(2, 1, &[255, 0, 0, 255, 0, 255, 0, 255]).unwrap();
        let mut host = MenuArtImageHost::new();
        let mut image = host
            .load("assets/ui/title.png", |path| {
                assert_eq!(path, "assets/ui/title.png");
                Ok(bytes.clone())
            })
            .unwrap();
        assert_eq!(image.width, 2);
        assert_eq!(image.height, 1);
        assert_eq!(image.pixels, vec![255, 0, 0, 255, 0, 255, 0, 255]);
        // One-shot eviction: cache does not retain the resolved copy.
        assert_eq!(host.cache_len(), 0);
        assert!(!host.is_cached("assets/ui/title.png"));
        // Registry slot is marked decoded.
        let slot = host.registry().slot("assets/ui/title.png").unwrap();
        assert!(host.registry().is_decoded(slot));
        // Copy is isolated (TS `pixels: slice()`).
        let bytes2 = quake_formats::png::encode_png(1, 1, &[1, 2, 3, 4]).unwrap();
        let image2 = host
            .load("assets/ui/title.png", |_| Ok(bytes2.clone()))
            .unwrap();
        image.pixels[0] = 99;
        assert_ne!(image.pixels[0], image2.pixels[0]);
        // Unknown path is rejected exactly like TS.
        assert_eq!(
            host.load("assets/ui/other.png", |_| Ok(vec![])).unwrap_err(),
            "Unknown menu artwork: assets/ui/other.png"
        );
    }

    #[test]
    fn load_menu_art_image_decode_failure_evicts() {
        // Invalid PNG bytes: the real decoder must fail and evict.
        let mut host = MenuArtImageHost::new();
        let err = host
            .load("assets/ui/title.png", |_| Ok(b"not a png".to_vec()))
            .unwrap_err();
        assert!(!err.is_empty());
        assert_eq!(host.cache_len(), 0);
        // Next call re-decodes (TS catch deletes).
        let bytes = quake_formats::png::encode_png(1, 1, &[9, 8, 7, 6]).unwrap();
        let image = host.load("assets/ui/title.png", |_| Ok(bytes.clone())).unwrap();
        assert_eq!(image.width, 1);
        // Loader failure also evicts.
        let mut host2 = MenuArtImageHost::new();
        let err = host2
            .load("assets/ui/title.png", |_| Err("missing file".to_string()))
            .unwrap_err();
        assert_eq!(err, "missing file");
        assert_eq!(host2.cache_len(), 0);
    }

    #[test]
    fn load_menu_art_image_all_slots() {
        for path in MENU_ART {
            let bytes = quake_formats::png::encode_png(1, 1, &[0, 0, 0, 255]).unwrap();
            let mut host = MenuArtImageHost::new();
            let image = host.load(path, |_| Ok(bytes.clone())).unwrap();
            assert_eq!(image.width, 1, "slot {path}");
            assert!(host.registry().is_decoded(host.registry().slot(path).unwrap()));
        }
    }
}
