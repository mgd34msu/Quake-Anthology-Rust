// SPDX-License-Identifier: GPL-2.0-or-later
//! QW player skins.
//! Port of the name/cache model in
//! `src/app/bootstrap/network/qw-skins.ts` (`QwPlayerSkins`):
//! `skinName` sanitization and selection keys. PCX decode stays
//! host-bound.

/// `skinName`: reject travel, require a conservative alphabet,
/// drop the extension, cap at 15 chars.
pub fn skin_name(value: &str) -> String {
    if value.contains("..")
        || value.starts_with('.')
        || !value
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || "_+.-".contains(ch))
    {
        return "base".to_string();
    }
    let stem = match value.rfind('.') {
        Some(index) => &value[..index],
        None => value,
    };
    let name: String = stem.chars().take(15).collect();
    if name.is_empty() {
        "base".to_string()
    } else {
        name
    }
}

/// `QwPlayerSkins` name selection.
pub fn skin_selection(allskins: &str, userinfo_skin: &str, baseskin: &str) -> String {
    if !allskins.is_empty() {
        skin_name(allskins)
    } else if !userinfo_skin.is_empty() {
        skin_name(userinfo_skin)
    } else {
        skin_name(baseskin)
    }
}

/// Selection cache key: `selected\0base`.
pub fn cache_key(selected: &str, base: &str) -> String {
    format!("{selected}\0{base}")
}

/// `QwSkinOptions` in `src/app/bootstrap/network/qw-skins.ts`: host seam.
/// `read` returns the file bytes, or `None` when the path is absent.
pub trait QwSkinOptions {
    fn read(&self, path: &str) -> Option<Vec<u8>>;
    fn noskins(&self) -> i32;
    fn baseskin(&self) -> String;
    fn allskins(&self) -> String;
}

/// `QwPlayerSkins` in `src/app/bootstrap/network/qw-skins.ts`:
/// `Skin_Find`/`Skin_Cache` selection; the remote owner clears after
/// downloads or content changes. The async `Promise` cache ports to a
/// synchronous result cache: the host read is a plain call, so the first
/// `select` computes and caches the skin.
pub struct QwPlayerSkins<O: QwSkinOptions> {
    options: O,
    cache: std::collections::HashMap<String, Option<quake_contracts::scene::IndexedModelSkin>>,
}

impl<O: QwSkinOptions> QwPlayerSkins<O> {
    pub fn new(options: O) -> Self {
        Self {
            options,
            cache: std::collections::HashMap::new(),
        }
    }

    pub fn options(&self) -> &O {
        &self.options
    }

    /// `QwPlayerSkins.name`.
    pub fn name(&self, userinfo_skin: &str) -> String {
        skin_selection(
            &self.options.allskins(),
            userinfo_skin,
            &self.options.baseskin(),
        )
    }

    /// `QwPlayerSkins.select`.
    pub fn select(
        &mut self,
        userinfo_skin: &str,
    ) -> Option<quake_contracts::scene::IndexedModelSkin> {
        if self.options.noskins() == 1 {
            return None;
        }
        let base = skin_name(&self.options.baseskin());
        let selected = self.name(userinfo_skin);
        let key = cache_key(&selected, &base);
        if let Some(cached) = self.cache.get(&key) {
            return cached.clone();
        }
        if self.cache.len() == SKIN_CACHE_SIZE {
            self.clear();
        }
        let loaded = self.load(&selected, &base);
        self.cache.insert(key, loaded.clone());
        loaded
    }

    /// `QwPlayerSkins.clear`.
    pub fn clear(&mut self) {
        self.cache.clear();
    }

    /// `QwPlayerSkins.load`: `skins/{selected}.pcx` with fallback to
    /// `skins/{base}.pcx`, bounds-checked, padded to 320x200 and cropped
    /// to 296x194.
    fn load(&self, selected: &str, base: &str) -> Option<quake_contracts::scene::IndexedModelSkin> {
        let mut path = format!("skins/{selected}.pcx");
        let mut bytes = self.options.read(&path);
        if bytes.is_none() && selected != base {
            path = format!("skins/{base}.pcx");
            bytes = self.options.read(&path);
        }
        let bytes = bytes?;
        if bytes.len() < 128 {
            return None;
        }
        let width_header = u16::from_le_bytes([bytes[8], bytes[9]]) as usize;
        let height_header = u16::from_le_bytes([bytes[10], bytes[11]]) as usize;
        if width_header >= SKIN_PAD_WIDTH || height_header >= SKIN_PAD_HEIGHT {
            return None;
        }
        let decoded = quake_formats::indexed::decode_pcx(&bytes, &path).ok()?;
        if decoded.width > SKIN_PAD_WIDTH || decoded.height > SKIN_PAD_HEIGHT {
            return None;
        }
        let mut padded = vec![0u8; SKIN_PAD_WIDTH * SKIN_PAD_HEIGHT];
        for row in 0..decoded.height {
            let source = &decoded.indices[row * decoded.width..(row + 1) * decoded.width];
            padded[row * SKIN_PAD_WIDTH..row * SKIN_PAD_WIDTH + decoded.width]
                .copy_from_slice(source);
        }
        let mut pixels = vec![0u8; SKIN_CROP_WIDTH * SKIN_CROP_HEIGHT];
        for row in 0..SKIN_CROP_HEIGHT {
            let source = &padded[row * SKIN_PAD_WIDTH..row * SKIN_PAD_WIDTH + SKIN_CROP_WIDTH];
            pixels[row * SKIN_CROP_WIDTH..(row + 1) * SKIN_CROP_WIDTH].copy_from_slice(source);
        }
        Some(quake_contracts::scene::IndexedModelSkin {
            name: format!(
                "qw-skin:{}:crop:0,0,{SKIN_CROP_WIDTH},{SKIN_CROP_HEIGHT}:stride{SKIN_PAD_WIDTH}",
                quake_foundation::sha256_hex(&bytes)
            ),
            width: SKIN_CROP_WIDTH as i32,
            height: SKIN_CROP_HEIGHT as i32,
            pixels,
        })
    }
}

/// Skin cache bound.
pub const SKIN_CACHE_SIZE: usize = 128;

/// Skin pixels: 296x194 crop of the 320x200 pad.
pub const SKIN_PAD_WIDTH: usize = 320;
pub const SKIN_PAD_HEIGHT: usize = 200;
pub const SKIN_CROP_WIDTH: usize = 296;
pub const SKIN_CROP_HEIGHT: usize = 194;
