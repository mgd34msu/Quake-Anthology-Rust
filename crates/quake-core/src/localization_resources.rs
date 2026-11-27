// SPDX-License-Identifier: GPL-2.0-or-later
//! Localization resource load order.
//! Pure core of `src/text/localization-resources.ts`: English fills
//! missing entries; the selected language and its mod overlay take
//! precedence. Load order is sequential and deterministic (base then
//! mod per language) because readers record provenance hashes in
//! insertion order. File reads stay host-side.

/// Deterministic load paths for a language: English base+mod first,
/// then the selected language base+mod (English deduplicated).
pub fn localization_load_paths(language: &str) -> Vec<String> {
    let languages = if language == "english" {
        vec!["english"]
    } else {
        vec!["english", language]
    };
    let mut paths = Vec::new();
    for name in languages {
        paths.push(format!("localization/loc_{name}.txt"));
        paths.push(format!("localization/loc_{name}_mod.txt"));
    }
    paths
}

// --- Resource reload driver: `loadLocalizationResources` in
// `src/text/localization-resources.ts` ---

use crate::localization_table::{LocReloadOptions, LocTable};

/// Loads the resource files for `language` in deterministic order
/// (English base+mod first, then the selected language base+mod),
/// merging each present file. Missing files are skipped, as the TS
/// reader may record provenance only for reads that happen.
pub fn load_localization_resources(
    table: &mut LocTable,
    language: &str,
    read: &dyn Fn(&str) -> Option<String>,
) -> usize {
    let mut merged = 0usize;
    for path in localization_load_paths(language) {
        if let Some(text) = read(&path) {
            let report = table.merge(Some(&text), &LocReloadOptions::default());
            merged += report.num_locs;
        }
    }
    merged
}

/// Server-authored tables share the grammar and overlays without a
/// fabricated player seat (`loadServerLocalizationResources` in
/// `src/text/localization-resources.ts`): the base file reloads, then
/// the mod overlay merges.
pub fn load_server_localization_resources(
    table: &mut LocTable,
    base: Option<&str>,
    mods: &[&str],
    options: &LocReloadOptions,
) -> usize {
    table.reload(base, options);
    for modu in mods {
        table.merge(Some(modu), options);
    }
    table.size()
}
