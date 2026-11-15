// SPDX-License-Identifier: GPL-2.0-or-later
//! Menu artwork registry.
//! Port of `src/app/bootstrap/menu-art.ts`:
//! the embedded menu artwork set with one-shot cache slots.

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
}
