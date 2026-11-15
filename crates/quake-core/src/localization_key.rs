// SPDX-License-Identifier: GPL-2.0-or-later
//! Localization key carrier.
//! Pure core of `src/text/localization-key.ts`: RS "QLK" versioned keys
//! with US-separated arguments inside print strings.

/// Carrier version.
pub const LOCALIZATION_KEY_VERSION: u8 = 1;
/// Record separator.
pub const RS: char = '\u{1e}';
/// Unit separator.
pub const US: char = '\u{1f}';
/// Carrier tag.
pub const TAG: &str = "\u{1e}QLK";

/// Decoded localization key and arguments.
#[derive(Clone, Debug, PartialEq)]
pub struct LocalizationKeyText {
    pub key: String,
    pub args: Vec<String>,
}

fn clean(value: &str) -> String {
    if value.contains(RS) || value.contains(US) {
        value.replace(RS, " ").replace(US, " ")
    } else {
        value.to_string()
    }
}

/// Encodes a key and arguments into a carrier string.
pub fn encode_localization_key(key: &str, args: &[&str]) -> String {
    let mut text = format!("{TAG}{LOCALIZATION_KEY_VERSION}{US}{}", clean(key));
    for argument in args {
        text.push(US);
        text.push_str(&clean(argument));
    }
    text
}

/// Whether text starts with the carrier tag.
pub fn is_localization_key_text(text: &str) -> bool {
    text.starts_with(TAG)
}

/// Decodes a carrier string, or None for ordinary text and new versions.
pub fn decode_localization_key(text: &str) -> Option<LocalizationKeyText> {
    let rest = text.strip_prefix(TAG)?;
    let fields: Vec<&str> = rest.split(US).collect();
    if fields[0] != LOCALIZATION_KEY_VERSION.to_string() {
        return None;
    }
    let key = fields.get(1)?;
    Some(LocalizationKeyText { key: key.to_string(), args: fields[2..].iter().map(|item| item.to_string()).collect() })
}

/// Flattens a carrier to plain text for non-localizing sinks.
pub fn plain_localization_text(text: &str) -> String {
    let Some(rest) = text.strip_prefix(TAG) else {
        return text.to_string();
    };
    rest.split(US).skip(1).collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let encoded = encode_localization_key("victim", &["attacker", "sp\x1eer"]);
        assert!(is_localization_key_text(&encoded));
        assert_eq!(
            decode_localization_key(&encoded).unwrap(),
            LocalizationKeyText { key: "victim".to_string(), args: vec!["attacker".to_string(), "sp er".to_string()] }
        );
    }

    #[test]
    fn rejects_foreign() {
        assert_eq!(decode_localization_key("plain"), None);
        let future = format!("{TAG}2{US}key");
        assert_eq!(decode_localization_key(&future), None);
        let bare = format!("{TAG}1");
        assert_eq!(decode_localization_key(&bare), None);
    }

    #[test]
    fn plain_flattens() {
        let encoded = encode_localization_key("key", &["one", "two"]);
        assert_eq!(plain_localization_text(&encoded), "key one two");
        assert_eq!(plain_localization_text("plain"), "plain");
    }
}
