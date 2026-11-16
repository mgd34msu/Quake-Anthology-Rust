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

#[cfg(test)]
mod localization_resources_tests {
    use super::*;

    #[test]
    fn english_only() {
        assert_eq!(
            localization_load_paths("english"),
            vec![
                "localization/loc_english.txt",
                "localization/loc_english_mod.txt"
            ]
        );
    }

    #[test]
    fn english_then_selected() {
        let paths = localization_load_paths("french");
        assert_eq!(paths.len(), 4);
        assert_eq!(paths[0], "localization/loc_english.txt");
        assert_eq!(paths[1], "localization/loc_english_mod.txt");
        assert_eq!(paths[2], "localization/loc_french.txt");
        assert_eq!(paths[3], "localization/loc_french_mod.txt");
    }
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

#[cfg(test)]
mod resource_reload_tests {
    use super::*;
    use crate::localization_table::LocTable;

    #[test]
    fn language_overrides_english() {
        // English fills missing entries; the selected language and its
        // mod overlay take precedence.
        let mut table = LocTable::new(false);
        let files: std::collections::HashMap<String, String> = [
            (
                "localization/loc_english.txt".to_string(),
                "greeting = \"Hi\"\nbye = \"Bye\"".to_string(),
            ),
            (
                "localization/loc_french.txt".to_string(),
                "greeting = \"Salut\"".to_string(),
            ),
        ]
        .into_iter()
        .collect();
        let merged = load_localization_resources(&mut table, "french", &|path| {
            files.get(path).cloned()
        });
        assert_eq!(merged, 3);
        assert_eq!(table.find("greeting").unwrap().format, "Salut");
        assert_eq!(table.find("bye").unwrap().format, "Bye");
    }

    #[test]
    fn server_reload_then_mod_merge() {
        // `loadServerLocalizationResources` in
        // `src/text/localization-resources.ts`: the base file reloads,
        // then the mod overlay merges over it.
        let mut table = LocTable::new(true);
        let base = "greeting = \"Hi\"\nbye = \"Bye\"";
        let modu = "greeting = \"Yo\"";
        let size = load_server_localization_resources(
            &mut table,
            Some(base),
            &[modu],
            &LocReloadOptions::default(),
        );
        assert_eq!(size, 2);
        assert_eq!(table.find("greeting").unwrap().format, "Yo");
        assert_eq!(table.find("bye").unwrap().format, "Bye");
    }
}
