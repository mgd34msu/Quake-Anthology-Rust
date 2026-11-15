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
