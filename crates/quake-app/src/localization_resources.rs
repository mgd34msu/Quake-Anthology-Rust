// SPDX-License-Identifier: GPL-2.0-or-later
//! Localization resource load plans.
//! Port of `src/text/localization-resources.ts`
//! (`loadResources`/`loadLocalizationResources`/`loadServerLocalizationResources`).

/// Ordered file paths for a language: the base table, then its mod overlay.
///
/// English loads only itself; every other language loads English first,
/// then its own table. Order is deterministic by construction.
pub fn localization_load_plan(language: &str) -> Vec<String> {
    let languages: &[&str] = if language == "english" {
        &["english"]
    } else {
        &["english", language]
    };
    let mut paths = Vec::new();
    for name in languages {
        paths.push(format!("localization/loc_{name}.txt"));
        paths.push(format!("localization/loc_{name}_mod.txt"));
    }
    paths
}
