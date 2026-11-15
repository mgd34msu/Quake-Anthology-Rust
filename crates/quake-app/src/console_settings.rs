// SPDX-License-Identifier: GPL-2.0-or-later
//! Console text scale.
//! Port of `src/ui/settings/console.ts` (`bindConsoleSettings`):
//! the choice table backing the `con_scale` cvar.

/// `con_scale` choices.
pub const CONSOLE_SCALE_CHOICES: &[(&str, &str)] = &[
    ("0", "Auto"),
    ("1", "1x"),
    ("2", "2x"),
    ("3", "3x"),
    ("4", "4x"),
];

/// Choice label for an id.
pub fn console_scale_label(id: &str) -> Option<&'static str> {
    CONSOLE_SCALE_CHOICES
        .iter()
        .find(|(entry, _)| *entry == id)
        .map(|(_, label)| *label)
}

/// Console scale factor (Auto = 1.0).
pub fn console_scale(id: &str) -> f64 {
    match id {
        "0" | "Auto" => 1.0,
        _ => id.parse::<f64>().unwrap_or(1.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn console_scale_choices() {
        assert_eq!(CONSOLE_SCALE_CHOICES.len(), 5);
        assert_eq!(console_scale_label("4"), Some("4x"));
        assert_eq!(console_scale_label("9"), None);
        assert_eq!(console_scale("0"), 1.0);
        assert_eq!(console_scale("2"), 2.0);
    }
}
