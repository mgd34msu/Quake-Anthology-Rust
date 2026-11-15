// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 player animation kernels. Pure core of
//! `src/content/q1/base/player.ts` (deaths table, model defaults).

/// Death animations: (first, count).
pub const DEATH_ANIMATIONS: [(i32, i32); 6] =
    [(50, 11), (61, 9), (70, 15), (85, 9), (94, 9), (94, 9)];
/// Default model frame.
pub const PLAYER_MODEL_FRAME: i32 = 12;
/// Default player model.
pub const PLAYER_MODEL: &str = "progs/player.mdl";
/// Axe pain frames: first 29 count 6; normal first 35 count 6.
pub const PAIN_AXE_FIRST: i32 = 29;
pub const PAIN_NORMAL_FIRST: i32 = 35;
/// Pain count.
pub const PAIN_COUNT: i32 = 6;

/// Death animation by variant index.
pub fn death_animation(variant: usize) -> Option<(i32, i32)> {
    DEATH_ANIMATIONS.get(variant).copied()
}
/// Pain first frame.
pub fn pain_first(axe: bool) -> i32 {
    if axe {
        PAIN_AXE_FIRST
    } else {
        PAIN_NORMAL_FIRST
    }
}
/// Model frame default.
pub fn default_frame() -> i32 {
    PLAYER_MODEL_FRAME
}

#[cfg(test)]
mod q1_player_anims_tests {
    use super::*;

    #[test]
    fn deaths() {
        assert_eq!(DEATH_ANIMATIONS.len(), 6);
        assert_eq!(death_animation(0), Some((50, 11)));
        assert_eq!(death_animation(2), Some((70, 15)));
        assert_eq!(death_animation(6), None);
        assert_eq!(PLAYER_MODEL_FRAME, 12);
        assert_eq!(PLAYER_MODEL, "progs/player.mdl");
        assert_eq!(pain_first(true), 29);
        assert_eq!(pain_first(false), 35);
        assert_eq!(PAIN_COUNT, 6);
        assert_eq!(default_frame(), 12);
    }
}
