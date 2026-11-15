// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 mummy monster.
//! Port of `src/content/q1/missionpacks/monsters/mummy.ts`
//! (`mummyDefinition`): spec constants and grenade physics.

/// `mummyDefinition` spec constants.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MummySpec {
    pub species: &'static str,
    pub classnames: &'static [&'static str],
    pub model: &'static str,
    pub health: i32,
    pub gib_health: i32,
    pub gibs: &'static [&'static str],
    pub melee: bool,
    pub movement: &'static str,
}

pub const MUMMY_SPEC: MummySpec = MummySpec {
    species: "mummy",
    classnames: &["monster_mummy"],
    model: "mummy",
    health: 500,
    gib_health: 0,
    gibs: &["gib1", "gib2", "gib3"],
    melee: false,
    movement: "walk",
};

/// Grenade throw speed.
pub const GRENADE_SPEED: f64 = 600.0;

/// Grenade upward kick.
pub const GRENADE_UP: f64 = 200.0;

/// Grenade fuse seconds.
pub const GRENADE_FUSE: f64 = 2.5;

/// Missile pick by roll.
pub fn mummy_attack_pick(r: f64) -> &'static str {
    if r < 0.3 { "mummy_atta1" } else if r < 0.6 { "mummy_attb1" } else { "mummy_attc1" }
}

/// Spawn health by ambush flag.
pub fn mummy_spawn_health(ambush: bool) -> i32 {
    if ambush { 1000 } else { 500 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mummy_definition() {
        assert_eq!(MUMMY_SPEC.species, "mummy");
        assert_eq!(MUMMY_SPEC.health, 500);
        assert!(!MUMMY_SPEC.melee);
        assert_eq!(GRENADE_SPEED, 600.0);
        assert_eq!(GRENADE_UP, 200.0);
        assert_eq!(GRENADE_FUSE, 2.5);
        assert_eq!(mummy_attack_pick(0.7), "mummy_attc1");
        assert_eq!(mummy_spawn_health(true), 1000);
    }
}
