// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 decoy monster.
//! Port of `src/content/q1/missionpacks/monsters/decoy.ts`
//! (`decoyDefinition`): spec constants and walk cycler.

/// `decoyDefinition` spec constants.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DecoySpec {
    pub species: &'static str,
    pub classnames: &'static [&'static str],
    pub model: &'static str,
    pub health: i32,
    pub melee: bool,
    pub movement: &'static str,
    pub missile: &'static str,
}

pub const DECOY_SPEC: DecoySpec = DecoySpec {
    species: "decoy",
    classnames: &["monster_decoy"],
    model: "player",
    health: 3_000_000,
    melee: false,
    movement: "walk",
    missile: "decoy_stand1",
};

/// Decoy view offset.
pub const DECOY_VIEW_OFFSET: [f64; 3] = [0.0, 0.0, 22.0];

/// Walk cycler: frames 12 + walk, wrapping at 5.
pub fn decoy_walk_frame(walkframe: i64) -> i64 {
    let walk = if walkframe >= 5 { 0 } else { walkframe };
    12 + walk
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decoy_definition() {
        assert_eq!(DECOY_SPEC.species, "decoy");
        assert_eq!(DECOY_SPEC.health, 3_000_000);
        assert_eq!(decoy_walk_frame(0), 12);
        assert_eq!(decoy_walk_frame(3), 15);
        assert_eq!(decoy_walk_frame(5), 12);
        assert_eq!(DECOY_VIEW_OFFSET[2], 22.0);
    }
}
