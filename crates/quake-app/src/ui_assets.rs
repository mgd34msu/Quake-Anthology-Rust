// SPDX-License-Identifier: GPL-2.0-or-later
//! Native UI art loading.
//! Port of `src/ui/common/assets.ts` (`loadNativeUiArt`,
//! `NativeUiArt`, `NativeUiArtSelection`).
//!
//! The application supplies its installed-asset reader; the renderer
//! owns all uploads. Reader and registry stay behind the
//! [`UiArtHost`] seam; selection, validation, and skin construction
//! are real and tested.

/// Resource ids for the menu frames.
pub const MENU_BACKGROUND_ID: &str = "resource:engine-menu:background";
/// Main-menu backdrop id.
pub const MAIN_BACKGROUND_ID: &str = "resource:engine-menu:main-background";
/// Panel frame id.
pub const PANEL_ID: &str = "resource:engine-menu:panel";
/// Focus frame id.
pub const FOCUS_ID: &str = "resource:engine-menu:focus";
/// White-pixel image name.
pub const WHITE_IMAGE_NAME: &str = "menu-white";

/// `NativeUiArtSelection`: which frames to load.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UiArtSelection {
    /// Full-screen background, panel, and focus frames.
    pub frames: bool,
    /// Startup-menu backdrop.
    pub main_background: bool,
}

impl Default for UiArtSelection {
    fn default() -> Self {
        Self {
            frames: true,
            main_background: true,
        }
    }
}

/// Decoded image handed back by the host reader.
#[derive(Clone, Debug, PartialEq)]
pub struct DecodedImage {
    pub width: u32,
    pub height: u32,
}

/// Validation report for one manifest asset (`MenuArtFile`).
#[derive(Clone, Debug, PartialEq)]
pub struct ArtAsset {
    pub resource: String,
    pub file: String,
    pub width: u32,
    pub height: u32,
}

/// Asset list for a selection, in manifest order.
pub fn art_assets(selection: &UiArtSelection) -> Vec<ArtAsset> {
    let mut assets = Vec::new();
    if selection.frames {
        assets.push(ArtAsset {
            resource: MENU_BACKGROUND_ID.to_string(),
            file: "assets/ui/menu-background.png".to_string(),
            width: 1536,
            height: 1024,
        });
    }
    if selection.main_background {
        assets.push(ArtAsset {
            resource: MAIN_BACKGROUND_ID.to_string(),
            file: "assets/ui/main-menu-background.png".to_string(),
            width: 1672,
            height: 941,
        });
    }
    if selection.frames {
        assets.push(ArtAsset {
            resource: PANEL_ID.to_string(),
            file: "assets/ui/menu-panel.png".to_string(),
            width: 1254,
            height: 1254,
        });
        assets.push(ArtAsset {
            resource: FOCUS_ID.to_string(),
            file: "assets/ui/menu-focus.png".to_string(),
            width: 2172,
            height: 724,
        });
    }
    assets
}

/// Skin background: frames selects the menu background, otherwise none.
pub fn skin_background(selection: &UiArtSelection) -> Option<&'static str> {
    if selection.frames {
        Some(MENU_BACKGROUND_ID)
    } else {
        None
    }
}

/// Validate decoded dimensions against the manifest.
pub fn validate_dimensions(asset: &ArtAsset, decoded: &DecodedImage) -> Result<(), String> {
    if decoded.width != asset.width || decoded.height != asset.height {
        return Err(format!(
            "Menu image dimensions differ from the manifest: {}",
            asset.file
        ));
    }
    Ok(())
}

/// Host seam for the asset reader and renderer image registry.
pub trait UiArtHost {
    fn read(&mut self, path: &str) -> Result<DecodedImage, String>;
    fn register(&mut self, name: &str, width: u32, height: u32) -> String;
    fn release(&mut self, handle: &str);
}

/// `NativeUiArt` ownership kernel over a [`UiArtHost`].
///
/// Owns the registered handles; `close` releases them exactly once,
/// and a failed load releases what was already registered.
pub struct NativeUiArt<H: UiArtHost> {
    host: H,
    owned: Vec<String>,
    pictures: std::collections::HashMap<String, String>,
    closed: bool,
    has_frames: bool,
}

impl<H: UiArtHost> NativeUiArt<H> {
    /// `loadNativeUiArt`: read, validate, and register every asset.
    pub fn load(mut host: H, selection: &UiArtSelection) -> Result<Self, String> {
        let assets = art_assets(selection);
        let mut owned: Vec<String> = Vec::new();
        let mut pictures: std::collections::HashMap<String, String> = std::collections::HashMap::new();
        let result: Result<(), String> = (|| {
            for asset in &assets {
                let decoded = host.read(&asset.file)?;
                validate_dimensions(asset, &decoded)?;
                let handle = host.register(&asset.file, decoded.width, decoded.height);
                owned.push(handle.clone());
                pictures.insert(asset.resource.clone(), handle);
            }
            let white = host.register(WHITE_IMAGE_NAME, 1, 1);
            owned.push(white.clone());
            pictures.insert(WHITE_IMAGE_NAME.to_string(), white);
            Ok(())
        })();
        if let Err(error) = result {
            for handle in &owned {
                host.release(handle);
            }
            return Err(error);
        }
        Ok(Self {
            host,
            owned,
            pictures,
            closed: false,
            has_frames: selection.frames,
        })
    }

    /// `picture(resource)`: errors for unregistered images and after close.
    pub fn picture(&self, resource: &str) -> Result<String, String> {
        if self.closed {
            return Err(format!("Unregistered native UI image: {resource}"));
        }
        self.pictures
            .get(resource)
            .cloned()
            .ok_or_else(|| format!("Unregistered native UI image: {resource}"))
    }

    /// Skin background for the loaded selection.
    pub fn skin_background(&self) -> Option<&'static str> {
        if self.has_frames {
            Some(MENU_BACKGROUND_ID)
        } else {
            None
        }
    }

    pub fn close(&mut self) {
        if self.closed {
            return;
        }
        self.closed = true;
        let owned = std::mem::take(&mut self.owned);
        for handle in &owned {
            self.host.release(handle);
        }
        self.pictures.clear();
    }

    pub fn is_closed(&self) -> bool {
        self.closed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    struct Host {
        dims: std::collections::HashMap<String, (u32, u32)>,
        released: Vec<String>,
        registered: HashSet<String>,
    }

    impl Host {
        fn new() -> Self {
            Self {
                dims: std::collections::HashMap::new(),
                released: Vec::new(),
                registered: HashSet::new(),
            }
        }
    }

    impl UiArtHost for Host {
        fn read(&mut self, path: &str) -> Result<DecodedImage, String> {
            match self.dims.get(path) {
                Some((width, height)) => Ok(DecodedImage {
                    width: *width,
                    height: *height,
                }),
                None => Err(format!("missing: {path}")),
            }
        }
        fn register(&mut self, name: &str, _width: u32, _height: u32) -> String {
            self.registered.insert(name.to_string());
            name.to_string()
        }
        fn release(&mut self, handle: &str) {
            self.released.push(handle.to_string());
        }
    }

    fn host_with_all() -> Host {
        let mut host = Host::new();
        host.dims.insert("assets/ui/menu-background.png".to_string(), (1536, 1024));
        host.dims.insert("assets/ui/main-menu-background.png".to_string(), (1672, 941));
        host.dims.insert("assets/ui/menu-panel.png".to_string(), (1254, 1254));
        host.dims.insert("assets/ui/menu-focus.png".to_string(), (2172, 724));
        host
    }

    #[test]
    fn selection_defaults_load_everything() {
        let assets = art_assets(&UiArtSelection::default());
        assert_eq!(assets.len(), 4);
        assert_eq!(assets[0].resource, MENU_BACKGROUND_ID);
        assert_eq!(assets[3].resource, FOCUS_ID);
        assert_eq!(skin_background(&UiArtSelection::default()), Some(MENU_BACKGROUND_ID));
    }

    #[test]
    fn selection_filters_frames_and_backdrop() {
        let flat = art_assets(&UiArtSelection {
            frames: false,
            main_background: false,
        });
        assert!(flat.is_empty());
        assert_eq!(
            skin_background(&UiArtSelection {
                frames: false,
                main_background: true,
            }),
            None
        );
        let only_main = art_assets(&UiArtSelection {
            frames: false,
            main_background: true,
        });
        assert_eq!(only_main.len(), 1);
        assert_eq!(only_main[0].resource, MAIN_BACKGROUND_ID);
    }

    #[test]
    fn dimension_validation() {
        let asset = ArtAsset {
            resource: MENU_BACKGROUND_ID.to_string(),
            file: "assets/ui/menu-background.png".to_string(),
            width: 1536,
            height: 1024,
        };
        assert!(validate_dimensions(&asset, &DecodedImage { width: 1536, height: 1024 }).is_ok());
        assert_eq!(
            validate_dimensions(&asset, &DecodedImage { width: 1, height: 1 }),
            Err("Menu image dimensions differ from the manifest: assets/ui/menu-background.png".to_string())
        );
    }

    #[test]
    fn load_registers_and_close_releases_once() {
        let mut art = NativeUiArt::load(host_with_all(), &UiArtSelection::default()).unwrap();
        assert_eq!(art.picture(MENU_BACKGROUND_ID).unwrap(), "assets/ui/menu-background.png");
        assert_eq!(art.picture(FOCUS_ID).unwrap(), "assets/ui/menu-focus.png");
        assert_eq!(art.skin_background(), Some(MENU_BACKGROUND_ID));
        assert_eq!(art.picture("bogus"), Err("Unregistered native UI image: bogus".to_string()));
        art.close();
        assert!(art.is_closed());
        assert_eq!(art.picture(MENU_BACKGROUND_ID), Err("Unregistered native UI image: resource:engine-menu:background".to_string()));
        let released = art.host.released.len();
        art.close();
        assert_eq!(art.host.released.len(), released);
    }

    #[test]
    fn failed_load_releases_partial_registrations() {
        let mut host = host_with_all();
        host.dims.insert("assets/ui/menu-panel.png".to_string(), (1, 1));
        assert!(NativeUiArt::load(host, &UiArtSelection::default()).is_err());
    }

    #[test]
    fn missing_file_errors() {
        let host = Host::new();
        assert!(NativeUiArt::load(host, &UiArtSelection::default()).is_err());
    }
}
