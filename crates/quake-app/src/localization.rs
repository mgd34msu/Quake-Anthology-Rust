// SPDX-License-Identifier: GPL-2.0-or-later
//! Menu localization.
//! Port of `src/ui/common/localization.ts` (`createMenuLocalizer`).

use std::collections::HashMap;

/// Menu catalogs: language -> literal -> translation.
pub type MenuCatalogs = HashMap<String, HashMap<String, String>>;

/// Create a menu localizer over lazy catalog/language accessors.
///
/// Unknown languages and strings missing from a catalog fall back to the
/// source literal. English always passes through.
pub fn create_menu_localizer(
    catalogs: impl Fn() -> MenuCatalogs,
    language: impl Fn() -> String,
) -> impl Fn(&str) -> String {
    move |text: &str| {
        let lang = language();
        if lang == "english" {
            return text.to_string();
        }
        catalogs()
            .get(&lang)
            .and_then(|catalog| catalog.get(text))
            .cloned()
            .unwrap_or_else(|| text.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn catalogs() -> MenuCatalogs {
        let mut french = HashMap::new();
        french.insert("Quit".to_string(), "Quitter".to_string());
        let mut all = HashMap::new();
        all.insert("french".to_string(), french);
        all
    }

    #[test]
    fn english_passes_through() {
        let localize = create_menu_localizer(catalogs, || "english".to_string());
        assert_eq!(localize("Quit"), "Quit");
    }

    #[test]
    fn translates_known_strings() {
        let localize = create_menu_localizer(catalogs, || "french".to_string());
        assert_eq!(localize("Quit"), "Quitter");
    }

    #[test]
    fn falls_back_for_unknown_strings() {
        let localize = create_menu_localizer(catalogs, || "french".to_string());
        assert_eq!(localize("Play"), "Play");
    }

    #[test]
    fn falls_back_for_unknown_languages() {
        let localize = create_menu_localizer(catalogs, || "klingon".to_string());
        assert_eq!(localize("Quit"), "Quit");
    }
}
