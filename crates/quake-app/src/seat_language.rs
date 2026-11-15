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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(seat_language_name(0), "ui_seat1_language");
        assert_eq!(seat_language_name(3), "ui_seat4_language");
        assert_eq!(SEAT_LANGUAGE_COUNT, 4);
    }

    #[test]
    fn validation() {
        assert_eq!(validate_language("english"), Ok(()));
        assert_eq!(validate_language(""), Err("Expected a lowercase language name"));
        assert!(validate_language("English").is_err());
        assert!(validate_language("en-us").is_err());
        assert!(validate_language("en1").is_err());
    }

    #[test]
    fn reads_with_default() {
        let read = read_seat_language(1, |_| None);
        assert_eq!(read, "english");
        let read = read_seat_language(1, |name| {
            if name == "ui_seat2_language" {
                Some("french".to_string())
            } else {
                None
            }
        });
        assert_eq!(read, "french");
    }

    #[test]
    fn writes_validated() {
        let stored = std::cell::RefCell::new(String::new());
        let written = write_seat_language(0, "german", |name, value| {
            *stored.borrow_mut() = format!("{name}={value}");
        });
        assert_eq!(written, Ok(()));
        assert_eq!(*stored.borrow(), "ui_seat1_language=german");
        assert!(write_seat_language(0, "German", |_, _| {}).is_err());
    }
}
