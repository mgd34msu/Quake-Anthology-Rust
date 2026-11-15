// SPDX-License-Identifier: GPL-2.0-or-later
//! Localization substitution.
//! Port of `localizeSource`/`localize` in `src/text/localization.ts`:
//! `$key` lookup plus `{k}` argument substitution, reusing `Loc_Parse`,
//! `strlcpy`, and `unescapeBraces`. The entry lookup (`find`) is
//! caller-supplied; log warnings are dropped (no `LibLog` in Rust).
//!
//! Argument `start`/`end` are byte offsets (the TS uses UTF-16 indices;
//! identical for ASCII, and byte-correct for UTF-8 here).

use crate::localization_args::{loc_parse, LocParse};
use crate::localization_helpers::{has_arguments, strlcpy, unescape_braces};

pub const MAX_LOC_FORMAT: i64 = 1024;
pub const MAX_STRING_CHARS: i64 = 1024;

fn strnlcpy(src: &str, count: i64, size: i64) -> String {
    if size <= 0 {
        return String::new();
    }
    let ret = count.min(src.len() as i64);
    strlcpy(&src[..ret.max(0) as usize], size)
}

fn strlcat(dst: &str, src: &str, size: i64) -> String {
    format!("{dst}{}", strlcpy(src, size - dst.len() as i64))
}

fn strnlcat(dst: &str, src: &str, count: i64, size: i64) -> String {
    format!("{dst}{}", strnlcpy(src, count, size - dst.len() as i64))
}

/// `localizeSource` with a caller-supplied `find` (key -> format string).
pub fn localize_source(
    base: &str,
    allow_in_place: bool,
    args: Option<&[String]>,
    num_args: usize,
    output_length: i64,
    find: &dyn Fn(&str) -> Option<String>,
) -> String {
    let mut working_base = base.to_string();
    let mut found: Option<String> = None;
    if !allow_in_place {
        if !working_base.starts_with('$') {
            return strlcpy(&working_base, output_length);
        }
        working_base = working_base[1..].to_string();
        found = find(&working_base);
    } else if let Some(stripped) = working_base.strip_prefix('$') {
        working_base = stripped.to_string();
        found = find(&working_base);
    } else if has_arguments(&working_base) {
        let in_place = strlcpy(&working_base, MAX_LOC_FORMAT);
        match loc_parse(&in_place) {
            LocParse::Ok(arguments) => {
                found = Some(in_place);
                // Carry parsed args alongside the format via a side channel
                // is not possible in a String; re-parse at substitution.
                let _ = arguments;
            }
            LocParse::Err(_) => return strlcpy(&working_base, output_length),
        }
    } else {
        return strlcpy(&working_base, output_length);
    }
    let format = match found {
        Some(format) => format,
        None => return strlcpy(&working_base, output_length),
    };
    let arguments = match loc_parse(&format) {
        LocParse::Ok(arguments) => arguments,
        LocParse::Err(_) => return strlcpy(&working_base, output_length),
    };
    if arguments.is_empty() {
        return strlcpy(&unescape_braces(&format), output_length);
    }
    for arg in &arguments {
        if (arg.arg_index as usize) >= num_args {
            return strlcpy(&working_base, output_length);
        }
    }
    for i in 0..num_args {
        let valid = args.and_then(|list| list.get(i)).is_some();
        if !valid {
            return strlcpy(&working_base, output_length);
        }
    }
    let arg_list: &[String] = args.unwrap_or(&[]);
    let mut arg = arguments[0];
    let mut output = strnlcpy(&unescape_braces(&format[..arg.start]), arg.start as i64, output_length);
    for i in 0..arguments.len() - 1 {
        let localized_arg = localize_source(
            arg_list.get(arg.arg_index as usize).map(String::as_str).unwrap_or(""),
            false,
            None,
            0,
            MAX_STRING_CHARS,
            find,
        );
        output = strlcat(&output, &localized_arg, output_length);
        let next_arg = arguments[i + 1];
        let between = &format[arg.end..next_arg.start];
        output = strnlcat(&output, &unescape_braces(between), (next_arg.start - arg.end) as i64, output_length);
        arg = next_arg;
    }
    let last_arg = localize_source(
        arg_list.get(arg.arg_index as usize).map(String::as_str).unwrap_or(""),
        false,
        None,
        0,
        MAX_STRING_CHARS,
        find,
    );
    output = strlcat(&output, &last_arg, output_length);
    strlcat(&output, &unescape_braces(&format[arg.end..]), output_length)
}

/// `localize` convenience: in-place, at most 1024 output bytes.
pub fn localize(base: &str, args: &[String], find: &dyn Fn(&str) -> Option<String>) -> String {
    localize_source(base, true, Some(args), args.len(), 1024, find)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn find(key: &str) -> Option<String> {
        match key {
            "greeting" => Some("Hi {0}".to_string()),
            "nested" => Some("Say {0}".to_string()),
            "inner" => Some("inner {0}".to_string()),
            _ => None,
        }
    }

    #[test]
    fn plain_and_key() {
        assert_eq!(localize("plain text", &[], &find), "plain text");
        assert_eq!(localize("$greeting", &["Bob".to_string()], &find), "Hi Bob");
        assert_eq!(localize("$missing", &[], &find), "missing");
        assert_eq!(localize("$greeting", &[], &find), "greeting");
        assert_eq!(localize("Hi {0}", &["Bob".to_string()], &find), "Hi Bob");
    }

    #[test]
    fn nested() {
        // Nested args localize with no arguments of their own, so a key
        // whose format needs arguments falls back to the bare key.
        let args = vec!["$inner".to_string()];
        assert_eq!(localize("$nested", &args, &find), "Say inner");
    }
}
