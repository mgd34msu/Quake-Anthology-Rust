// SPDX-License-Identifier: GPL-2.0-or-later
//! Bot asset file store.
//! Port of `src/bots/behavior/assets.ts` (`BotAssetFiles`,
//! `loadBotAssetFiles` candidate planning, `loadMountedBotAssetFiles`).
//!
//! Navigation graphs are read through mounted resources by the navigation
//! loader, never through these files.

use std::collections::{HashMap, HashSet};
use std::io::ErrorKind;
use std::path::Path;

use crate::behavior::assets::{asset_hash_entry, asset_key};

/// Whether a path is a bot asset candidate.
pub fn is_bot_asset_candidate(path: &str) -> bool {
    let normalized = path.replace('\\', "/");
    let lower = normalized.to_lowercase();
    lower.starts_with("botfiles/")
        || lower.starts_with("bots/")
        || (lower.starts_with("scripts/")
            && (lower.ends_with(".txt") || lower.ends_with(".bot") || lower.ends_with(".arena")))
}

/// Whether a path is a navigation file (never loaded through these files).
pub fn is_navigation_path(path: &str) -> bool {
    let normalized = path.replace('\\', "/");
    normalized.to_lowercase().starts_with("bots/navigation/")
}

/// A candidate planned by `loadBotAssetFiles`.
#[derive(Clone, Debug, PartialEq)]
pub enum AssetCandidate {
    Loaded { path: String },
    Unread { path: String },
}

/// Plan candidates: ordered paths filtered by the candidate rules, then
/// extras appended; duplicates and directories dropped.
pub fn plan_asset_candidates(
    ordered_paths: &[String],
    extra_paths: &[String],
) -> Vec<AssetCandidate> {
    let mut loaded: HashSet<String> = HashSet::new();
    let mut candidates = Vec::new();
    let mut ordered: Vec<&String> = ordered_paths
        .iter()
        .filter(|path| is_bot_asset_candidate(path))
        .collect();
    ordered.extend(extra_paths.iter());
    for path in ordered {
        let normalized = asset_key(path);
        if loaded.contains(&normalized) || normalized.ends_with('/') {
            continue;
        }
        loaded.insert(normalized);
        let candidate = if is_navigation_path(path) {
            AssetCandidate::Unread { path: path.clone() }
        } else {
            AssetCandidate::Loaded { path: path.clone() }
        };
        candidates.push(candidate);
    }
    candidates
}

/// Bot asset file store.
#[derive(Clone, Debug, Default)]
pub struct BotAssetFiles {
    files: HashMap<String, Vec<u8>>,
    unread: HashSet<String>,
    paths: Vec<String>,
    legacy_overrides: HashMap<String, Vec<u8>>,
}

impl BotAssetFiles {
    /// An empty store.
    pub fn new() -> Self {
        Self::default()
    }

    /// Add a loaded file, with an optional legacy-bytes override.
    pub fn add(&mut self, path: &str, bytes: &[u8], legacy_bytes: Option<&[u8]>) {
        let normalized = asset_key(path);
        if !self.files.contains_key(&normalized) && !self.unread.contains(&normalized) {
            self.paths.push(path.replace('\\', "/"));
        }
        self.files.insert(normalized.clone(), bytes.to_vec());
        if let Some(legacy) = legacy_bytes {
            self.legacy_overrides.insert(normalized, legacy.to_vec());
        }
    }

    /// Record a path whose bytes load lazily for legacy digests.
    pub fn add_unread(&mut self, path: &str) {
        let normalized = asset_key(path);
        if self.files.contains_key(&normalized) || self.unread.contains(&normalized) {
            return;
        }
        self.paths.push(path.replace('\\', "/"));
        self.unread.insert(normalized);
    }

    /// Read a file back.
    pub fn read(&self, path: &str) -> Option<Vec<u8>> {
        self.files.get(&asset_key(path)).cloned()
    }

    /// Provenance digest: sha256 over loaded entries in path order.
    pub fn provenance(&self) -> Result<String, String> {
        let mut digest_input: Vec<u8> = Vec::new();
        for path in &self.paths {
            if self.unread.contains(&asset_key(path)) {
                continue;
            }
            let bytes = self
                .files
                .get(&asset_key(path))
                .ok_or("Bot asset provenance lost its mounted payload".to_string())?;
            digest_input.extend_from_slice(&asset_hash_entry(path, bytes));
        }
        Ok(quake_foundation::sha256_hex(&digest_input))
    }

    /// Legacy digest: like provenance but over legacy overrides, and
    /// unread files included when their bytes are available.
    pub fn legacy_provenance(
        &self,
        unread_bytes: &HashMap<String, Vec<u8>>,
    ) -> Result<String, String> {
        let mut digest_input: Vec<u8> = Vec::new();
        for path in &self.paths {
            let normalized = asset_key(path);
            if self.unread.contains(&normalized) {
                // A navigation file that does not exist was never part of
                // the version 1 digest either.
                let Some(bytes) = unread_bytes.get(&normalized) else {
                    continue;
                };
                digest_input.extend_from_slice(&asset_hash_entry(path, bytes));
            } else {
                let bytes = self
                    .legacy_overrides
                    .get(&normalized)
                    .or_else(|| self.files.get(&normalized))
                    .ok_or("Bot asset provenance lost its mounted payload".to_string())?;
                digest_input.extend_from_slice(&asset_hash_entry(path, bytes));
            }
        }
        Ok(quake_foundation::sha256_hex(&digest_input))
    }

    /// List loaded file names directly under a directory.
    pub fn list(&self, directory: &str, extension: &str) -> Vec<String> {
        let prefix = format!("{}/", asset_key(directory).trim_end_matches('/'));
        let suffix = extension.to_lowercase();
        let mut result = Vec::new();
        let mut bytes = 0usize;
        for path in &self.paths {
            let normalized = asset_key(path);
            if self.unread.contains(&normalized)
                || !normalized.starts_with(&prefix)
                || !normalized.ends_with(suffix.as_str())
            {
                continue;
            }
            let name = &path[prefix.len()..];
            if name.contains('/') {
                continue;
            }
            if bytes + name.len() + 1 >= 1024 {
                break;
            }
            result.push(name.to_string());
            bytes += name.len() + 1;
        }
        result
    }
}

// ---------------------------------------------------------------------------
// Loaders: `BotAssetResources`, `loadBotAssetFiles`,
// `loadMountedBotAssetFiles` (`assets.ts`). Sync port with minimal seams
// local to this module (the crate has no `quake-content` dependency, so
// `MountedContent`/`InstalledCatalog` views are carried as small structs
// the host builds from its own mount plan + catalog).
// ---------------------------------------------------------------------------

/// One opened bot resource (`Pick<OpenedResource, "bytes">` in `assets.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct BotOpenedResource {
    pub bytes: Vec<u8>,
}

/// Mounted-resource seam (`BotAssetResources` in `assets.ts`): `open`
/// resolves a resource path to its bytes, or `None` on a miss. Errors
/// propagate, like the TS `await` throw.
pub trait BotAssetResources {
    fn open(&mut self, path: &str) -> Result<Option<BotOpenedResource>, String>;
}

/// A mount kind (`ContentMount` subset used by the bot listing).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BotMountKind {
    Loose { root_path: String },
    Archive { archive_path: String },
}

/// One mount (`ContentMount` subset: identity id + kind).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BotMount {
    pub id: String,
    pub kind: BotMountKind,
}

/// A prefix-specific order (`PrefixMountOrder` in `contracts/content.ts`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BotPrefixOrder {
    pub prefix: String,
    pub mounts: Vec<String>,
}

/// Mount-plan view (`ResolvedMountPlan` subset: mounts + orders).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BotMountPlan {
    pub mounts: Vec<BotMount>,
    pub default_order: Vec<String>,
    pub prefix_orders: Vec<BotPrefixOrder>,
}

/// One archive entry (`CatalogArchive` entry subset: path only;
/// ordinal/byteLength are unused by the bot listing).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BotCatalogArchiveEntry {
    pub path: String,
}

/// An archive index (`CatalogArchive` subset: path + entries).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BotCatalogArchive {
    pub path: String,
    pub entries: Vec<BotCatalogArchiveEntry>,
}

/// A catalog product (`CatalogProduct` subset: archives).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BotCatalogProduct {
    pub archives: Vec<BotCatalogArchive>,
}

/// Installed-catalog view
/// (`Pick<InstalledCatalog, "products" | "rootArchives">`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BotInstalledCatalog {
    pub root_archives: Vec<BotCatalogArchive>,
    pub products: Vec<BotCatalogProduct>,
}

impl BotAssetFiles {
    /// Paths recorded as unread (navigation) in listing order. Callers
    /// open each via resources and pass the bytes to [`BotAssetFiles::legacy_provenance`]
    /// keyed by `asset_key`, mirroring `prepareLegacyProvenance`.
    pub fn unread_paths(&self) -> Vec<String> {
        self.paths
            .iter()
            .filter(|path| self.unread.contains(&asset_key(path)))
            .cloned()
            .collect()
    }
}

/// Recursive loose listing (`loose` closure in `loadMountedBotAssetFiles`):
/// `ENOENT` lists nothing, other failures propagate; each directory's
/// entries are sorted by name before the depth-first walk.
fn collect_loose_paths(root: &str, directory: &str, paths: &mut Vec<String>) -> Result<(), String> {
    let location = Path::new(root).join(directory);
    let entries = match std::fs::read_dir(&location) {
        Ok(entries) => entries,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.to_string()),
    };
    let mut named: Vec<(String, std::fs::FileType)> = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|error| error.to_string())?;
        let file_type = entry.file_type().map_err(|error| error.to_string())?;
        named.push((entry.file_name().to_string_lossy().into_owned(), file_type));
    }
    named.sort_by(|a, b| a.0.cmp(&b.0));
    for (name, file_type) in named {
        let path = format!("{directory}/{name}");
        if file_type.is_dir() {
            collect_loose_paths(root, &path, paths)?;
        } else if file_type.is_file() {
            paths.push(path);
        }
    }
    Ok(())
}

/// Enumerate source mounts in precedence order (`loadMountedBotAssetFiles`
/// listing half): every payload path under `botfiles/`, `bots/`, `scripts/`
/// from loose roots and catalog archives, in that directory order. The
/// result is unfiltered; candidate filtering happens in
/// [`load_bot_asset_files`].
pub fn mounted_bot_paths(
    plan: &BotMountPlan,
    catalog: &BotInstalledCatalog,
) -> Result<Vec<String>, String> {
    let mut archives: HashMap<&str, &BotCatalogArchive> = HashMap::new();
    for archive in &catalog.root_archives {
        archives.insert(archive.path.as_str(), archive);
    }
    for product in &catalog.products {
        for archive in &product.archives {
            archives.insert(archive.path.as_str(), archive);
        }
    }
    let mut paths = Vec::new();
    for directory in ["botfiles", "bots", "scripts"] {
        let needle = format!("{directory}/");
        let order = plan
            .prefix_orders
            .iter()
            .find(|entry| {
                needle
                    .to_ascii_lowercase()
                    .starts_with(&entry.prefix.to_ascii_lowercase())
            })
            .map(|entry| entry.mounts.as_slice())
            .unwrap_or(plan.default_order.as_slice());
        for id in order {
            let mount = plan
                .mounts
                .iter()
                .find(|mount| &mount.id == id)
                .ok_or_else(|| format!("Bot listing references missing mount {id}"))?;
            match &mount.kind {
                BotMountKind::Loose { root_path } => {
                    collect_loose_paths(root_path, directory, &mut paths)?
                }
                BotMountKind::Archive { archive_path } => {
                    let archive = archives.get(archive_path.as_str()).ok_or_else(|| {
                        format!("Bot listing lacks mounted archive index {archive_path}")
                    })?;
                    for entry in &archive.entries {
                        if asset_key(&entry.path).starts_with(&needle) {
                            paths.push(entry.path.clone());
                        }
                    }
                }
            }
        }
    }
    Ok(paths)
}

/// `loadBotAssetFiles` in `assets.ts`: plan candidates, open each loaded
/// file through resources (misses skipped), record navigation files as
/// unread. `orderedPaths` is the pre-sorted source listing.
pub fn load_bot_asset_files<R: BotAssetResources>(
    resources: &mut R,
    ordered_paths: &[String],
    extra_paths: &[String],
) -> Result<BotAssetFiles, String> {
    let mut files = BotAssetFiles::new();
    for candidate in plan_asset_candidates(ordered_paths, extra_paths) {
        match candidate {
            AssetCandidate::Loaded { path } => {
                if let Some(opened) = resources.open(&path)? {
                    files.add(&path, &opened.bytes, None);
                }
            }
            AssetCandidate::Unread { path } => files.add_unread(&path),
        }
    }
    Ok(files)
}

/// `loadMountedBotAssetFiles` in `assets.ts`: enumerate source mounts in
/// precedence order, then resolve every payload through those same mounts.
/// `plan` is the [`BotMountPlan`] view of the mounts behind `resources`
/// (the host builds it from the `MountPlan` it used to open, since the
/// crate carries no `MountedContent` type).
pub fn load_mounted_bot_asset_files<R: BotAssetResources>(
    resources: &mut R,
    plan: &BotMountPlan,
    catalog: &BotInstalledCatalog,
    extra_paths: &[String],
) -> Result<BotAssetFiles, String> {
    let paths = mounted_bot_paths(plan, catalog)?;
    load_bot_asset_files(resources, &paths, extra_paths)
}
