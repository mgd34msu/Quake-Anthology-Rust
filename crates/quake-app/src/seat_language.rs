// SPDX-License-Identifier: GPL-2.0-or-later
//! Seat language settings.
//! Port of `src/ui/settings/language.ts` (seat language helpers).
//! Cvar registry wiring stays with the settings owner.

/// Language cvar name for a zero-based seat.
pub fn seat_language_name(seat: usize) -> String {
    format!("ui_seat{}_language", seat + 1)
}

/// Number of language seats registered.
pub const SEAT_LANGUAGE_COUNT: usize = 4;

/// Default language.
pub const DEFAULT_LANGUAGE: &str = "english";

/// Validate a language value: lowercase letters only.
pub fn validate_language(value: &str) -> Result<(), &'static str> {
    if !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_lowercase()) {
        Ok(())
    } else {
        Err("Expected a lowercase language name")
    }
}

/// Read a seat language, defaulting to english when unset.
pub fn read_seat_language(seat: usize, lookup: impl Fn(&str) -> Option<String>) -> String {
    lookup(&seat_language_name(seat)).unwrap_or_else(|| DEFAULT_LANGUAGE.to_string())
}

/// Write a seat language, validating first.
pub fn write_seat_language(
    seat: usize,
    language: &str,
    set: impl Fn(&str, &str),
) -> Result<(), &'static str> {
    validate_language(language)?;
    set(&seat_language_name(seat), language);
    Ok(())
}
