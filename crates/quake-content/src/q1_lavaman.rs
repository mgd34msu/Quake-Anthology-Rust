// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 lavaman monster.
//! Port of `src/content/q1/missionpacks/monsters/lavaman.ts`
//! (`lavamanDefinition`): spec constants.

/// `lavamanDefinition` spec constants.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LavamanSpec {
    pub species: &'static str,
    pub classnames: &'static [&'static str],
    pub model: &'static str,
    pub health: i32,
    pub melee: bool,
    pub movement: &'static str,
}

pub const LAVAMAN_SPEC: LavamanSpec = LavamanSpec {
    species: "lava-man",
    classnames: &["monster_lava_man"],
    model: "lavaman",
    health: 1500,
    melee: true,
    movement: "walk",
};

/// Lavaman bounds.
pub const LAVAMAN_BOUNDS: ([f64; 3], [f64; 3]) = ([-32.0, -32.0, -24.0], [32.0, 32.0, 64.0]);

/// Fireball time scale: clamp(distance/380, 1, 1.75).
pub fn lavaman_fire_scale(distance: f64) -> f64 {
    (distance / 380.0).clamp(1.0, 1.75)
}

/// Fire offsets (forward, right, up) by side.
pub fn lavaman_offset(side: i32) -> (f64, f64, f64) {
    if side == 1 { (40.0, 65.0, 130.0) } else { (40.0, -75.0, 125.0) }
}

/// Attack cooldown: 1 + r.
pub fn lavaman_cooldown(r: f64) -> f64 {
    1.0 + r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lavaman_definition() {
        assert_eq!(LAVAMAN_SPEC.species, "lava-man");
        assert_eq!(LAVAMAN_SPEC.health, 1500);
        assert_eq!(LAVAMAN_SPEC.classnames, ["monster_lava_man"]);
        assert_eq!(LAVAMAN_BOUNDS.1[2], 64.0);
        assert_eq!(lavaman_fire_scale(760.0), 1.75);
        assert_eq!(lavaman_offset(1), (40.0, 65.0, 130.0));
        assert_eq!(lavaman_cooldown(0.5), 1.5);
    }
}
