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
