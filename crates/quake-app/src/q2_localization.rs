// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 localized text.
//! Port of `src/app/bootstrap/q2-localization.ts` (`q2LocalizedText`).
//!
//! Unknown mod keys stay intact; entries substitute positional arguments,
//! and an argument that is itself a known key is localized first.

use quake_core::localization_args::{loc_parse, LocArg, LocParse};

/// A localization table entry.
#[derive(Clone, Debug, PartialEq)]
pub struct LocalEntry {
    pub format: String,
    pub arguments: Vec<LocArg>,
}

/// Parse format slots for an entry, mirroring the catalog's parser.
pub fn entry_arguments(format: &str) -> Vec<LocArg> {
    match loc_parse(format) {
        LocParse::Ok(slots) => slots,
        LocParse::Err(_) => Vec::new(),
    }
}

/// Look up an entry by key (the key without the leading `$`).
pub fn make_entry(format: &str) -> LocalEntry {
    LocalEntry {
        format: format.to_string(),
        arguments: entry_arguments(format),
    }
}

/// `q2LocalizedText`, with the catalog modeled as a lookup function.
pub fn q2_localized_text(
    text: &str,
    args: &[String],
    find: &dyn Fn(&str) -> Option<LocalEntry>,
    localize: &dyn Fn(&str, &[String]) -> String,
) -> String {
    let (key, suffix) = if text.starts_with('$') {
        let key = text.trim_end_matches(['\r', '\n']);
        (&text[..key.len()], &text[key.len()..])
    } else {
        (text, "")
    };
    let entry = if key.starts_with('$') {
        find(&key[1..])
    } else {
        None
    };
    if key.starts_with('$') && entry.is_none() {
        return text.to_string();
    }
    let Some(entry) = entry else {
        if args.is_empty() {
            return text.to_string();
        }
        return localize(text, args);
    };
    let mut result = String::new();
    let mut start = 0;
    for slot in &entry.arguments {
        let Some(argument) = args.get(slot.arg_index as usize) else {
            return text.to_string();
        };
        let recursive = argument.starts_with('$') && find(&argument[1..]).is_some();
        let value = if recursive {
            localize(argument, &[])
        } else {
            argument.clone()
        };
        result.push_str(&entry.format[start..slot.start]);
        result.push_str(&value);
        start = slot.end;
    }
    result.push_str(&entry.format[start..]);
    result.push_str(suffix);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table() -> impl Fn(&str) -> Option<LocalEntry> {
        |key| match key {
            "GREETING" => Some(make_entry("Hello {0}!")),
            "NAME_X" => Some(make_entry("X")),
            _ => None,
        }
    }

    fn passthrough(text: &str, _args: &[String]) -> String {
        text.to_string()
    }

    #[test]
    fn substitutes_argument() {
        let find = table();
        let out = q2_localized_text("$GREETING", &["Bob".to_string()], &find, &passthrough);
        assert_eq!(out, "Hello Bob!");
    }

    #[test]
    fn unknown_key_stays_intact() {
        let find = table();
        assert_eq!(q2_localized_text("$MISSING", &["x".to_string()], &find, &passthrough), "$MISSING");
    }

    #[test]
    fn missing_argument_returns_original() {
        let find = table();
        assert_eq!(q2_localized_text("$GREETING", &[], &find, &passthrough), "$GREETING");
    }

    #[test]
    fn plain_text_passes_through() {
        let find = table();
        assert_eq!(q2_localized_text("plain", &[], &find, &passthrough), "plain");
    }

    #[test]
    fn trailing_newlines_preserved() {
        let find = table();
        assert_eq!(
            q2_localized_text("$GREETING\r\n", &["Bob".to_string()], &find, &passthrough),
            "Hello Bob!\r\n"
        );
    }
}
