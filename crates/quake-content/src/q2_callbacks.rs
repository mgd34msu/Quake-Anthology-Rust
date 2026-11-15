// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 source callback kernels. Pure core of
//! `src/content/q2/foundation/callbacks.ts`, `runtime.ts`.

/// Callback families.
pub const CALLBACK_FAMILIES: [&str; 6] = ["think", "use", "touch", "pain", "die", "blocked"];
/// Spawn mass for monster replacements.
pub const SPAWN_MASS: i32 = 100;
/// Free entity callback.
pub const FREE_ENTITY: &str = "freeQ2Entity";

/// Family valid.
pub fn family_valid(family: &str) -> bool {
    CALLBACK_FAMILIES.contains(&family)
}
/// Duplicate callback error.
pub fn duplicate_error(name: &str) -> String {
    format!("Duplicate Q2 source callback {name}")
}
/// Unnamed callback error.
pub fn unnamed_error() -> String {
    "Q2 save encountered an unnamed source callback".to_string()
}
/// Resolve failure error.
pub fn resolve_error(name: &str) -> String {
    format!("Q2 restore cannot resolve source callback {name}")
}
/// Duplicate projection error.
pub fn duplicate_projection_error(name: &str) -> String {
    format!("Duplicate Q2 trajectory projection {name}")
}
/// Named-touch requirement.
pub fn trajectory_requires_named() -> String {
    "Trajectory projection requires a named source touch callback".to_string()
}
/// Deathmatch monster skip.
pub fn deathmatch_skip(mode: &str, classname: &str) -> bool {
    mode == "deathmatch" && classname.starts_with("monster_")
}

#[cfg(test)]
mod q2_callbacks_tests {
    use super::*;

    #[test]
    fn families() {
        assert_eq!(CALLBACK_FAMILIES.len(), 6);
        assert!(family_valid("blocked"));
        assert!(!family_valid("trajectory"));
        assert_eq!(SPAWN_MASS, 100);
        assert_eq!(FREE_ENTITY, "freeQ2Entity");
    }

    #[test]
    fn errors() {
        assert_eq!(duplicate_error("x"), "Duplicate Q2 source callback x");
        assert_eq!(
            unnamed_error(),
            "Q2 save encountered an unnamed source callback"
        );
        assert_eq!(
            resolve_error("x"),
            "Q2 restore cannot resolve source callback x"
        );
        assert_eq!(
            duplicate_projection_error("x"),
            "Duplicate Q2 trajectory projection x"
        );
        assert_eq!(
            trajectory_requires_named(),
            "Trajectory projection requires a named source touch callback"
        );
        assert!(deathmatch_skip("deathmatch", "monster_infantry"));
        assert!(!deathmatch_skip("coop", "monster_infantry"));
        assert!(!deathmatch_skip("deathmatch", "item_health"));
    }
}
