// SPDX-License-Identifier: GPL-2.0-or-later
//! Gladb constants.
//! Port of `src/content/q2/missionpacks/monsters/gladb.ts`
//! (`createGladbDefinition`): spec constants and plasma params.

/// Gladb constants.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GladbSpec {
    pub classname: &'static str,
    pub model: &'static str,
    pub health: i32,
    pub gib_health: i32,
    pub mass: i32,
    pub power_cells: i32,
}

pub const GLADB_SPEC: GladbSpec = GladbSpec {
    classname: "monster_gladb",
    model: "models/monsters/gladb/tris.md2",
    health: 800,
    gib_health: -175,
    mass: 350,
    power_cells: 400,
};

/// Gladb bounds.
pub const GLADB_BOUNDS: ([f64; 3], [f64; 3]) = ([-32.0, -32.0, -24.0], [32.0, 32.0, 64.0]);

/// Plasma fire params: 100 rounds, 725 speed, 60/60 damage.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlasmaFire {
    pub rounds: i32,
    pub speed: f64,
    pub damage: i32,
    pub kick: i32,
}

pub const PLASMA_FIRE: PlasmaFire = PlasmaFire { rounds: 100, speed: 725.0, damage: 60, kick: 60 };

/// Blind-fire range cutoff.
pub const BLIND_FIRE_DISTANCE: f64 = 112.0;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gladb_constants() {
        assert_eq!(GLADB_SPEC.classname, "monster_gladb");
        assert_eq!(GLADB_SPEC.health, 800);
        assert_eq!(GLADB_SPEC.power_cells, 400);
        assert_eq!(PLASMA_FIRE.speed, 725.0);
        assert_eq!(BLIND_FIRE_DISTANCE, 112.0);
    }
}
