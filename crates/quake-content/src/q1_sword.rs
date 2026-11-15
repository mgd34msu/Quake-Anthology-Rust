// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 sword monster.
//! Port of `src/content/q1/missionpacks/monsters/sword.ts`
//! (`swordDefinition`) and the frames in
//! `./tables/invis_sw.ts`: spec constants and frame names.

/// `swordDefinition` spec constants.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SwordSpec {
    pub species: &'static str,
    pub classnames: &'static [&'static str],
    pub health: i32,
    pub melee: bool,
    pub movement: &'static str,
}

pub const SWORD_SPEC: SwordSpec = SwordSpec {
    species: "sword",
    classnames: &["monster_sword"],
    health: 150,
    melee: true,
    movement: "walk",
};

pub const SWORD_FRAME_COUNT: usize = 40;
pub const SWORD_RUN_FRAMES: usize = 8;
pub const SWORD_ATK_FRAMES: usize = 10;

/// Spawn delay default.
pub const SWORD_SPAWN_DELAY: f64 = 10.0;

/// Death frame pick by roll.
pub fn sword_die_pick(r: f64) -> &'static str {
    if r < 0.5 { "sword_die1" } else { "sword_dieb1" }
}

#[inline]
pub fn sword_frame_name(frame: usize) -> Option<&'static str> {
    match frame {
        0 => Some("sword_stand1"),
        1 => Some("sword_run1"),
        2..=8 => Some("sword_run"), // placeholders never returned as full names
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sword_definition() {
        assert_eq!(SWORD_SPEC.species, "sword");
        assert_eq!(SWORD_SPEC.health, 150);
        assert!(SWORD_SPEC.melee);
        assert_eq!(SWORD_FRAME_COUNT, 40);
        assert_eq!(sword_frame_name(1), Some("sword_run1"));
        assert_eq!(sword_die_pick(0.7), "sword_dieb1");
        assert_eq!(SWORD_SPAWN_DELAY, 10.0);
    }
}
