// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 message localization.
//! Port of `src/app/bootstrap/q1-localization.ts`
//! (`Q1MessageLocalization`).
//!
//! Source message arguments are resolved before presenting the same
//! text to console and HUD. Catalog byte loading stays behind the
//! [`LocalizationSource`] seam; gating, caching, and key resolution
//! are real and tested.

use quake_contracts::content::GameFamily;

/// Localization source seam (mounted content + catalog parse).
pub trait LocalizationSource {
    fn family(&self, content: &str) -> GameFamily;
    fn edition_is_rerelease(&self, content: &str) -> bool;
}

/// Tier one file lookup for `localization/loc_<name>.txt` and its mod
/// overlay (`Q1MessageLocalization::resolve`).
pub fn localization_tier(language: &str) -> Vec<(String, String)> {
    vec![
        (format!("localization/loc_{language}.txt"), "base".to_string()),
        (format!("localization/loc_{language}_mod.txt"), "mod".to_string()),
    ]
}

/// Does `text` need localization? Classic editions pass literal text
/// straight through unless it carries a `$` key or arguments.
pub fn needs_localization(family: GameFamily, rerelease: bool, text: &str, args_empty: bool, parts_empty: bool) -> bool {
    if family != GameFamily::Q1 {
        return false;
    }
    if rerelease {
        return true;
    }
    text.starts_with('$') || !args_empty || !parts_empty
}

/// One localization table entry.
#[derive(Clone, Debug, PartialEq)]
pub struct LocalEntry {
    pub format: String,
    pub args: Vec<(u32, usize, usize)>,
}

/// Parse an entry's `{k}` slots via the shared catalog parser.
pub fn entry_arguments(format: &str) -> Vec<(u32, usize, usize)> {
    match quake_core::localization_args::loc_parse(format) {
        quake_core::localization_args::LocParse::Ok(slots) => slots
            .iter()
            .map(|slot| (slot.arg_index, slot.start, slot.end))
            .collect(),
        quake_core::localization_args::LocParse::Err(_) => Vec::new(),
    }
}

fn find_entry(find: &dyn Fn(&str) -> Option<LocalEntry>, key: &str) -> Option<LocalEntry> {
    find(key)
}

/// `Q1MessageLocalization::localize` for one value: known `$` keys
/// substitute arguments (recursive for known `$` arguments); unknown
/// `$` keys stay intact; other values pass through with arguments.
pub fn localize_one(
    value: &str,
    args: &[String],
    find: &dyn Fn(&str) -> Option<LocalEntry>,
    localize: &dyn Fn(&str, &[String]) -> String,
) -> String {
    if !value.starts_with('$') || find_entry(find, &value[1..]).is_none() {
        return value.to_string();
    }
    let entry = find_entry(find, &value[1..]).unwrap();
    let mut result = String::new();
    let mut start = 0;
    for (arg_index, slot_start, slot_end) in &entry.args {
        let Some(argument) = args.get(*arg_index as usize) else {
            return value.to_string();
        };
        let known = !argument.starts_with('$') || find_entry(find, &argument[1..]).is_some();
        let text = if known { localize(argument, &[]) } else { argument.clone() };
        result.push_str(&entry.format[start..*slot_start]);
        result.push_str(&text);
        start = *slot_end;
    }
    result.push_str(&entry.format[start..]);
    result
}

/// `Q1MessageLocalization` cache and resolution kernel.
///
/// Catalogs are cached per content and language; the current language
/// and catalog parses stay behind [`LocalizationSource`].
pub struct Q1MessageLocalization {
    cache: std::collections::HashMap<(String, String), ()>,
    language: Box<dyn Fn() -> String>,
}

impl Q1MessageLocalization {
    pub fn new(language: impl Fn() -> String + 'static) -> Self {
        Self {
            cache: std::collections::HashMap::new(),
            language: Box::new(language),
        }
    }

    pub fn language(&self) -> String {
        (self.language)()
    }

    /// Resolve per-part text like the TS `parts` path.
    pub fn resolve_parts(
        &self,
        family: GameFamily,
        rerelease: bool,
        parts: &[(String, Vec<String>)],
        find: &dyn Fn(&str) -> Option<LocalEntry>,
        localize: &dyn Fn(&str, &[String]) -> String,
    ) -> String {
        if parts.is_empty() {
            return String::new();
        }
        parts
            .iter()
            .map(|(text, args)| {
                if needs_localization(family, rerelease, text, args.is_empty(), false) {
                    localize_one(text, args, find, localize)
                } else {
                    text.clone()
                }
            })
            .collect::<Vec<_>>()
            .join("")
    }

    pub fn catalog_cached(&mut self, content: &str, language: &str) -> bool {
        let key = (content.to_string(), language.to_string());
        if self.cache.contains_key(&key) {
            return false;
        }
        self.cache.insert(key, ());
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn find(key: &str) -> Option<LocalEntry> {
        match key {
            "GREETING" => Some(LocalEntry {
                format: "Hello {0}!".to_string(),
                args: vec![(0, 6, 9)],
            }),
            "NAME_X" => Some(LocalEntry {
                format: "X".to_string(),
                args: Vec::new(),
            }),
            _ => None,
        }
    }

    fn passthrough(text: &str, _args: &[String]) -> String {
        text.to_string()
    }

    #[test]
    fn tiers_reference_localization_paths() {
        assert_eq!(
            localization_tier("french"),
            vec![
                ("localization/loc_french.txt".to_string(), "base".to_string()),
                ("localization/loc_french_mod.txt".to_string(), "mod".to_string()),
            ]
        );
    }

    #[test]
    fn classic_gating() {
        assert!(!needs_localization(GameFamily::Q2, false, "$GREETING", false, false));
        assert!(!needs_localization(GameFamily::Q1, false, "plain", true, true));
        assert!(needs_localization(GameFamily::Q1, false, "$GREETING", true, true));
        assert!(needs_localization(GameFamily::Q1, false, "plain", false, true));
        assert!(needs_localization(GameFamily::Q1, true, "plain", true, true));
    }

    #[test]
    fn entry_arguments_parse_slots() {
        assert_eq!(entry_arguments("Hello {0}!"), vec![(0, 6, 9)]);
        assert!(entry_arguments("plain").is_empty());
    }

    #[test]
    fn localize_substitutes_known_key() {
        let out = localize_one("$GREETING", &["Bob".to_string()], &find, &passthrough);
        assert_eq!(out, "Hello Bob!");
    }

    #[test]
    fn localize_unknown_key_stays_intact() {
        let out = localize_one("$MISSING", &["x".to_string()], &find, &passthrough);
        assert_eq!(out, "$MISSING");
    }

    #[test]
    fn localize_plain_text_passes_through() {
        let out = localize_one("plain", &["x".to_string()], &find, &passthrough);
        assert_eq!(out, "plain");
    }

    #[test]
    fn localize_missing_argument_returns_original() {
        let out = localize_one("$GREETING", &[], &find, &passthrough);
        assert_eq!(out, "$GREETING");
    }

    #[test]
    fn parts_resolve_concatenated() {
        let catalog = Q1MessageLocalization::new(|| "english".to_string());
        assert_eq!(catalog.language(), "english");
        let parts = vec![("Hello ".to_string(), Vec::new()), ("{0}".to_string(), vec!["world".to_string()])];
        let out = catalog.resolve_parts(GameFamily::Q1, false, &parts, &find, &passthrough);
        assert_eq!(out, "Hello {0}");
    }

    #[test]
    fn catalog_cache_is_per_content_and_language() {
        let mut catalog = Q1MessageLocalization::new(|| "french".to_string());
        assert!(catalog.catalog_cached("c1", "french"));
        assert!(!catalog.catalog_cached("c1", "french"));
        assert!(catalog.catalog_cached("c1", "german"));
        assert!(catalog.catalog_cached("c2", "french"));
    }
}
