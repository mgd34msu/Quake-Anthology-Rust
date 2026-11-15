// SPDX-License-Identifier: GPL-2.0-or-later
//! Bot asset file store.
//! Port of `src/bots/behavior/assets.ts` (`BotAssetFiles`,
//! `loadBotAssetFiles` candidate planning).
//!
//! Navigation graphs are read through mounted resources by the navigation
//! loader, never through these files.

use std::collections::{HashMap, HashSet};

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
pub fn plan_asset_candidates(ordered_paths: &[String], extra_paths: &[String]) -> Vec<AssetCandidate> {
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
    pub fn legacy_provenance(&self, unread_bytes: &HashMap<String, Vec<u8>>) -> Result<String, String> {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn candidate_rules() {
        assert!(is_bot_asset_candidate("bots/talent.bot"));
        assert!(is_bot_asset_candidate("botfiles/x.txt"));
        assert!(is_bot_asset_candidate("scripts/foo.txt"));
        assert!(is_bot_asset_candidate("scripts/foo.arena"));
        assert!(!is_bot_asset_candidate("scripts/foo.dat"));
        assert!(!is_bot_asset_candidate("maps/q3dm1.bsp"));
    }

    #[test]
    fn navigation_paths_are_unread() {
        assert!(is_navigation_path("bots/navigation/nav.aas"));
        let candidates = plan_asset_candidates(
            &["bots/navigation/nav.aas".to_string(), "bots/talent.bot".to_string()],
            &[],
        );
        assert_eq!(candidates.len(), 2);
        assert!(matches!(candidates[0], AssetCandidate::Unread { .. }));
        assert!(matches!(candidates[1], AssetCandidate::Loaded { .. }));
    }

    #[test]
    fn duplicates_and_directories_dropped() {
        let candidates = plan_asset_candidates(
            &["bots/A.bot".to_string(), "bots/a.bot".to_string(), "bots/".to_string()],
            &[],
        );
        assert_eq!(candidates.len(), 1);
    }

    #[test]
    fn store_round_trips() {
        let mut store = BotAssetFiles::new();
        store.add("bots/talent.bot", b"data", None);
        store.add_unread("bots/navigation/x.aas");
        assert_eq!(store.read("bots/talent.bot"), Some(b"data".to_vec()));
        assert_eq!(store.read("BOTS/TALENT.BOT"), Some(b"data".to_vec()));
        assert_eq!(store.read("bots/navigation/x.aas"), None);
        assert_eq!(store.list("bots", ".bot"), vec!["talent.bot"]);
    }

    #[test]
    fn provenance_is_stable_and_hex() {
        let mut store = BotAssetFiles::new();
        store.add("bots/a.bot", b"one", None);
        let first = store.provenance().unwrap();
        let second = store.provenance().unwrap();
        assert_eq!(first, second);
        assert_eq!(first.len(), 64);
        store.add("bots/b.bot", b"two", None);
        assert_ne!(store.provenance().unwrap(), first);
    }
}
