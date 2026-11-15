// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 callback kernels. Pure core of
//! `src/content/q1/foundation/callbacks.ts`.

/// Callback families: action, use, touch, pain, die, blocked, trajectory.
pub const CALLBACK_FAMILIES: [&str; 7] = [
    "action",
    "use",
    "touch",
    "pain",
    "die",
    "blocked",
    "trajectory",
];

/// Callback name marker.
pub const NAME_MARKER: &str = "q1CallbackName";

/// Named callback lookup error.
pub fn callback_error(name: &str) -> String {
    format!("Unknown Q1 saved callback: {name}")
}
/// Unnamed callback error.
pub fn unnamed_error() -> String {
    "Q1 save encountered an unnamed source callback".to_string()
}
/// Duplicate callback error.
pub fn duplicate_error(name: &str) -> String {
    format!("Duplicate Q1 callback: {name}")
}
/// Missing handler for family.
pub fn handler_error(family: &str, name: &str) -> String {
    format!("Q1 callback is not {family}: {name}")
}
/// Family valid.
pub fn family_valid(family: &str) -> bool {
    CALLBACK_FAMILIES.contains(&family)
}
/// Duplicate registration detected.
pub fn duplicate_registered(existing: &[&str], name: &str) -> bool {
    existing.contains(&name)
}

#[cfg(test)]
mod q1_callbacks_tests {
    use super::*;

    #[test]
    fn families() {
        assert_eq!(CALLBACK_FAMILIES.len(), 7);
        assert!(family_valid("touch"));
        assert!(family_valid("trajectory"));
        assert!(!family_valid("think"));
        assert_eq!(NAME_MARKER, "q1CallbackName");
    }

    #[test]
    fn errors() {
        assert_eq!(callback_error("x"), "Unknown Q1 saved callback: x");
        assert_eq!(
            unnamed_error(),
            "Q1 save encountered an unnamed source callback"
        );
        assert_eq!(duplicate_error("y"), "Duplicate Q1 callback: y");
        assert_eq!(handler_error("use", "y"), "Q1 callback is not use: y");
        assert!(duplicate_registered(&["a", "b"], "a"));
        assert!(!duplicate_registered(&["a"], "b"));
    }
}
