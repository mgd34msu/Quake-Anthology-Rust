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
    let entry = if let Some(stripped) = key.strip_prefix('$') {
        find(stripped)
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
