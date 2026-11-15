// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 checkpoint kernels. Pure core of
//! `src/content/q1/foundation/checkpoint.ts`.

/// Checkpoint format.
pub const CHECKPOINT_FORMAT: &str = "q1-foundation";
/// Legacy animation modes.
pub const LEGACY_MODES: [&str; 7] = ["stand", "walk", "run", "attack", "leap", "pain", "death"];
/// Callback fields.
pub const CALLBACK_FIELDS: [&str; 7] =
    ["think", "use", "touch", "pain", "die", "blocked", "pathEnd"];

/// Version valid: 5 or 6.
pub fn version_valid(version: i32) -> bool {
    version == 5 || version == 6
}
/// Legacy mode valid.
pub fn mode_valid(mode: &str) -> bool {
    LEGACY_MODES.contains(&mode)
}
/// Callback field valid.
pub fn field_valid(field: &str) -> bool {
    CALLBACK_FIELDS.contains(&field)
}
/// Format valid.
pub fn format_valid(format: &str) -> bool {
    format == CHECKPOINT_FORMAT
}
/// Frame seconds boundary: version 6 saves the animation in the controller.
pub fn animation_in_controller(version: i32) -> bool {
    version == 6
}

#[cfg(test)]
mod q1_checkpoint_tests {
    use super::*;

    #[test]
    fn versions() {
        assert_eq!(CHECKPOINT_FORMAT, "q1-foundation");
        assert!(version_valid(5));
        assert!(version_valid(6));
        assert!(!version_valid(4));
        assert!(!version_valid(7));
        assert_eq!(LEGACY_MODES.len(), 7);
        assert!(mode_valid("attack"));
        assert!(!mode_valid("jump"));
        assert_eq!(CALLBACK_FIELDS.len(), 7);
        assert!(field_valid("pathEnd"));
        assert!(!field_valid("pathend"));
        assert!(format_valid("q1-foundation"));
        assert!(!format_valid("q2-foundation"));
        assert!(animation_in_controller(6));
        assert!(!animation_in_controller(5));
    }
}
