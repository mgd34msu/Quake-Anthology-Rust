// SPDX-License-Identifier: GPL-2.0-or-later
//! Localization text helpers.
//! Pure core of `src/text/localization.ts`: `strlcpy`
//! (UTF-8-aware truncation), `Loc_LanguageFromLocale`,
//! `unescapeBraces`, and `Loc_HasArguments`.

/// `strlcpy`: truncate to `size - 1` bytes on a UTF-8 boundary.
pub fn strlcpy(src: &str, size: i64) -> String {
    if size <= 0 {
        return String::new();
    }
    let bytes = src.as_bytes();
    if (bytes.len() as i64) < size {
        return src.to_string();
    }
    let mut end = (size - 1).max(0) as usize;
    while end > 0 && (bytes.get(end).copied().unwrap_or(0) & 0xc0) == 0x80 {
        end -= 1;
    }
    String::from_utf8_lossy(&bytes[..end]).to_string()
}

/// `Loc_LanguageFromLocale`: locale tag to known language.
pub fn language_from_locale(tag: Option<&str>) -> &'static str {
    let tag = match tag {
        Some(tag) => tag,
        None => return "english",
    };
    if tag.is_empty() {
        return "english";
    }
    let stripped = tag.split('.').next().unwrap_or("").split('@').next().unwrap_or("");
    let primary = stripped.split(['-', '_']).next().unwrap_or("").to_lowercase();
    match primary.as_str() {
        "en" => "english",
        "fr" => "french",
        "de" => "german",
        "it" => "italian",
        "ru" => "russian",
        "es" => "spanish",
        _ => "english",
    }
}

/// `unescapeBraces`: `{{` is a literal brace.
pub fn unescape_braces(text: &str) -> String {
    text.replace("{{", "{")
}

/// `Loc_HasArguments`: any unescaped `{` group.
pub fn has_arguments(base: &str) -> bool {
    let bytes = base.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'{' {
            index += 1;
            if index >= bytes.len() {
                return false;
            }
            if bytes[index] != b'{' {
                return true;
            }
        }
        index += 1;
    }
    false
}

#[cfg(test)]
mod localization_helpers_tests {
    use super::*;

    #[test]
    fn truncation() {
        assert_eq!(strlcpy("hello", 10), "hello");
        assert_eq!(strlcpy("hello", 0), "");
        assert_eq!(strlcpy("hello", -1), "");
        assert_eq!(strlcpy("hello world", 6), "hello");
        // UTF-8 boundary: 3-byte '€' starting at byte 2 with size 4.
        assert_eq!(strlcpy("ab€cd", 4), "ab");
    }

    #[test]
    fn languages() {
        assert_eq!(language_from_locale(None), "english");
        assert_eq!(language_from_locale(Some("")), "english");
        assert_eq!(language_from_locale(Some("de_DE.UTF-8")), "german");
        assert_eq!(language_from_locale(Some("fr-FR@euro")), "french");
        assert_eq!(language_from_locale(Some("pt_BR")), "english");
        assert_eq!(language_from_locale(Some("ru_RU")), "russian");
    }

    #[test]
    fn braces() {
        assert_eq!(unescape_braces("{{x}}"), "{x}}");
        assert_eq!(unescape_braces("plain"), "plain");
        assert!(has_arguments("hi {0}"));
        assert!(has_arguments("hi {}"));
        assert!(!has_arguments("hi {{literal}}"));
        assert!(!has_arguments("no braces"));
        assert!(!has_arguments("trailing {"));
    }
}
