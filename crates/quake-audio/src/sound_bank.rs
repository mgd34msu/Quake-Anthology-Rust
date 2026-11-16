// SPDX-License-Identifier: GPL-2.0-or-later
//! Sound bank registrations.
//! Port of `src/audio/bank.ts` (`SoundBank`): registration keys,
//! mono-effect admission, and sexed sound fallbacks.
//!
//! The TS bank opens sounds through `MountedContent` (async) and stores the
//! resolved `ResolvedResourceReference` on each asset. This pure port splits
//! that host step out: callers resolve bytes (or an already-decoded
//! [`PcmSound`] from the Vorbis host seam) against a [`ResourceId`] and hand
//! them to [`SoundBank::register`] / [`SoundBank::register_sexed_sound`],
//! which own the map, the touched set, the decode dispatch, and the
//! registration lifecycle. The `reference` stays host-owned; assets key by
//! `resource` alone.
//!
//! Decode failures and non-mono payloads return `None` (silence), matching
//! the source `S_LoadSound` behaviour of skipping undecodable sounds such
//! as missing files. The `OggS` Vorbis branch of `decodeSoundBytes` stays
//! behind the [`VorbisHost`](crate::vorbis::VorbisHost) seam, so Vorbis
//! bytes miss here until a host decodes them.

use crate::streams::{decode_sound_bytes, open_pcm_bytes, MemoryPcmStream};
use crate::wav::{decode_q3_wav, decode_quake_wav, PcmSound};
use std::collections::{BTreeMap, HashMap, HashSet};

/// `ResourceId` in `contracts/content.ts` (`resource:${string}`).
pub type ResourceId = String;

/// `ContentId` in `contracts/content.ts`.
pub type ContentId = String;

/// `SoundAsset` in `audio/types.ts` (minus the host-owned `reference`).
#[derive(Clone, Debug, PartialEq)]
pub struct SoundAsset {
    /// `resource`: the resolved resource identity (`opened.reference.id`).
    pub resource: ResourceId,
    /// `name`: the normalized source path.
    pub name: String,
    /// `pcm`: the decoded sound.
    pub pcm: PcmSound,
}

/// Sound family (`SoundFamily` in `audio/types.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SoundFamily {
    Q1,
    Q2,
    Q3,
}

impl From<crate::types::SoundFamily> for SoundFamily {
    fn from(family: crate::types::SoundFamily) -> Self {
        match family {
            crate::types::SoundFamily::Q1 => SoundFamily::Q1,
            crate::types::SoundFamily::Q2 => SoundFamily::Q2,
            crate::types::SoundFamily::Q3 => SoundFamily::Q3,
        }
    }
}

impl From<SoundFamily> for crate::types::SoundFamily {
    fn from(family: SoundFamily) -> Self {
        match family {
            SoundFamily::Q1 => crate::types::SoundFamily::Q1,
            SoundFamily::Q2 => crate::types::SoundFamily::Q2,
            SoundFamily::Q3 => crate::types::SoundFamily::Q3,
        }
    }
}

/// `register` path: strip `#`, default the `sound/` prefix.
pub fn sound_path(name: &str) -> String {
    if let Some(stripped) = name.strip_prefix('#') {
        return stripped.to_string();
    }
    if name.starts_with("sound/") {
        name.to_string()
    } else {
        format!("sound/{name}")
    }
}

/// RIFF header first byte (`82` = 'R').
pub fn is_riff(bytes: &[u8]) -> bool {
    bytes.first() == Some(&82)
}

/// `registerSexedSound` selection: the model's first path unit.
pub fn sexed_model(model: &str) -> String {
    model.split('/').next().filter(|unit| !unit.is_empty()).unwrap_or("male").to_string()
}

/// Sexed registration paths.
pub fn sexed_paths(base: &str, model: &str) -> (String, String) {
    let name = base.strip_prefix('*').unwrap_or(base).to_string();
    (
        format!("#players/{}/{}", sexed_model(model), name),
        format!("player/male/{name}"),
    )
}

/// Registrations retain both the selected resource and its decode policy.
/// Port of the `SoundBank` class in `src/audio/bank.ts`.
///
/// `touched` is keyed by `(family, resource)`, which identifies the stored
/// asset exactly like the TS object-identity set: the map holds one asset
/// per key.
#[derive(Debug, Default)]
pub struct SoundBank {
    assets: HashMap<SoundFamily, BTreeMap<ResourceId, SoundAsset>>,
    touched: HashSet<(SoundFamily, ResourceId)>,
}

impl SoundBank {
    /// New empty bank.
    pub fn new() -> Self {
        SoundBank::default()
    }

    /// `beginRegistration`: restart the touched set.
    pub fn begin_registration(&mut self) {
        self.touched.clear();
    }

    fn family_assets(&mut self, family: SoundFamily) -> &mut BTreeMap<ResourceId, SoundAsset> {
        self.assets.entry(family).or_default()
    }

    /// `register` over pre-resolved bytes. The caller plays the
    /// `content.open(path)` step; this method owns the dedup, decode
    /// dispatch, and mono-effect admission. Returns the cached asset on a
    /// repeat registration without re-decoding.
    pub fn register(&mut self, resource: &str, name: &str, bytes: &[u8], family: SoundFamily) -> Option<&SoundAsset> {
        let path = sound_path(name);
        if self.assets.get(&family).is_some_and(|assets| assets.contains_key(resource)) {
            self.touched.insert((family, resource.to_owned()));
            return self.assets.get(&family)?.get(resource);
        }
        let pcm = decode_registration(&path, bytes, family)?;
        if pcm.channels != 1 {
            return None;
        }
        self.family_assets(family).insert(
            resource.to_owned(),
            SoundAsset { resource: resource.to_owned(), name: path, pcm },
        );
        self.touched.insert((family, resource.to_owned()));
        self.assets.get(&family)?.get(resource)
    }

    /// `register` over an already-decoded sound (for example the `PcmSound`
    /// returned by the Vorbis host seam). Only the dedup, mono-effect
    /// admission, and storage steps run.
    pub fn register_decoded(&mut self, resource: &str, name: &str, pcm: PcmSound, family: SoundFamily) -> Option<&SoundAsset> {
        let path = sound_path(name);
        if self.assets.get(&family).is_some_and(|assets| assets.contains_key(resource)) {
            self.touched.insert((family, resource.to_owned()));
            return self.assets.get(&family)?.get(resource);
        }
        if pcm.channels != 1 {
            return None;
        }
        self.family_assets(family).insert(
            resource.to_owned(),
            SoundAsset { resource: resource.to_owned(), name: path, pcm },
        );
        self.touched.insert((family, resource.to_owned()));
        self.assets.get(&family)?.get(resource)
    }

    /// `get` in `src/audio/bank.ts` (callers pass `SoundFamily::Q3` for the
    /// TS default family).
    pub fn get(&self, resource: &str, family: SoundFamily) -> Option<&SoundAsset> {
        self.assets.get(&family)?.get(resource)
    }

    /// Whether `resource` is registered under `family`.
    pub fn contains(&self, resource: &str, family: SoundFamily) -> bool {
        self.assets.get(&family).is_some_and(|assets| assets.contains_key(resource))
    }

    /// Look up a registered asset by its source name (normalized with
    /// [`sound_path`], matching the stored `name`). The TS bank keys by
    /// resource only; the Rust live engine resolves presentation sound
    /// paths through this lookup when no content mount supplied a
    /// resource identity.
    pub fn find_by_name(&self, name: &str, family: SoundFamily) -> Option<&SoundAsset> {
        let path = sound_path(name);
        self.assets.get(&family)?.values().find(|asset| asset.name == path)
    }

    /// Number of registered assets across all families.
    pub fn len(&self) -> usize {
        self.assets.values().map(|assets| assets.len()).sum()
    }

    /// Whether no asset is registered.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// `endRegistration`: sweep any asset not touched since
    /// `begin_registration`.
    pub fn end_registration(&mut self) {
        for (family, assets) in self.assets.iter_mut() {
            let family = *family;
            assets.retain(|resource, _| self.touched.contains(&(family, resource.clone())));
        }
    }

    /// `clear` in `src/audio/bank.ts`: drop every registration and the
    /// touched set.
    pub fn clear(&mut self) {
        self.assets.clear();
        self.touched.clear();
    }

    /// Opens through the host seam and registers. Returns the stored
    /// resource key (an owned copy, so the fallback leg can re-borrow).
    fn register_open(
        &mut self,
        name: &str,
        family: SoundFamily,
        open: &mut dyn FnMut(&str) -> Option<(ResourceId, Vec<u8>)>,
    ) -> Option<ResourceId> {
        let (resource, bytes) = open(&sound_path(name))?;
        self.register(&resource, name, &bytes, family)?;
        Some(resource)
    }

    /// `registerSexedSound` in `src/audio/bank.ts`. `open` plays the
    /// `content.open(path)` step and receives the normalized path.
    pub fn register_sexed_sound(
        &mut self,
        base: &str,
        model: &str,
        open: &mut dyn FnMut(&str) -> Option<(ResourceId, Vec<u8>)>,
    ) -> Option<&SoundAsset> {
        if !base.starts_with('*') {
            let resource = self.register_open(base, SoundFamily::Q2, open)?;
            return self.get(&resource, SoundFamily::Q2);
        }
        let (first, fallback) = sexed_paths(base, model);
        if let Some(resource) = self.register_open(&first, SoundFamily::Q2, open) {
            return self.get(&resource, SoundFamily::Q2);
        }
        let resource = self.register_open(&fallback, SoundFamily::Q2, open)?;
        self.get(&resource, SoundFamily::Q2)
    }
}

/// `register` decode dispatch: a RIFF payload splits Q3/Quake formats by
/// family, anything else goes through the WAV branch of `decodeSoundBytes`.
/// Errors map to silence.
fn decode_registration(path: &str, bytes: &[u8], family: SoundFamily) -> Option<PcmSound> {
    if is_riff(bytes) {
        if family == SoundFamily::Q3 {
            decode_q3_wav(bytes, path).ok().map(|decoded| decoded.pcm)
        } else {
            decode_quake_wav(bytes, path).ok().map(|decoded| decoded.pcm)
        }
    } else {
        decode_sound_bytes(bytes, path).ok()
    }
}

/// `openMusic` in `src/audio/bank.ts` over pre-opened bytes. `bytes: None`
/// is the `opened === null` case; `source`/`actual_content` play the
/// provenance check (`provenance.mount.identity.content`).
pub fn open_music(bytes: Option<&[u8]>, source: Option<&ContentId>, actual_content: &ContentId, path: &str) -> Option<MemoryPcmStream> {
    let bytes = bytes?;
    if source.is_some_and(|expected| expected != actual_content) {
        return None;
    }
    open_pcm_bytes(bytes, path).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sound_bank() {
        assert_eq!(sound_path("#risen"), "risen");
        assert_eq!(sound_path("sound/risen.wav"), "sound/risen.wav");
        assert_eq!(sound_path("risen.wav"), "sound/risen.wav");
        assert!(is_riff(b"RIFF"));
        assert!(!is_riff(b"XXXX"));
        assert_eq!(sexed_model("male/model.md2"), "male");
        let (first, fallback) = sexed_paths("*pl_pain1.wav", "female/model.md2");
        assert_eq!(first, "#players/female/pl_pain1.wav");
        assert_eq!(fallback, "player/male/pl_pain1.wav");
    }
}
