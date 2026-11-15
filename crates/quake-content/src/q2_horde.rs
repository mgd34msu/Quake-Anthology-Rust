// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 horde mode.
//! Port of the wave model in
//! `src/content/q2/multiplayer/horde.ts`: wave pools, 15 waves,
//! point classnames, and the monster solid mask. Spawning stays
//! host-bound.

/// Wave pools by tier (base Q2 monster classnames).
pub const WAVE_POOLS: &[&[&str]] = &[
    &["monster_soldier", "monster_soldier", "monster_gunner"],
    &[
        "monster_soldier",
        "monster_infantry",
        "monster_gunner",
        "monster_berserk",
    ],
    &[
        "monster_gunner",
        "monster_infantry",
        "monster_berserk",
        "monster_parasite",
        "monster_flyer",
    ],
    &[
        "monster_infantry",
        "monster_berserk",
        "monster_gladiator",
        "monster_hover",
        "monster_mutant",
    ],
    &[
        "monster_gladiator",
        "monster_tank",
        "monster_medic",
        "monster_brain",
        "monster_mutant",
    ],
];

/// Total waves.
pub const TOTAL_WAVES: usize = 15;

/// `info_monster_start*` point classnames.
pub const POINT_CLASSNAMES: &[&str] = &[
    "info_monster_start",
    "info_monster_start_flying",
    "info_monster_start_ranged",
    "info_monster_start_boss",
];

/// Monster solid contents mask.
pub const MASK_MONSTERSOLID: i32 = 0x2020003;

/// Wave roster: tier cycles every 5 waves.
pub fn wave_pool(wave: usize) -> &'static [&'static str] {
    let tier = (wave - 1) % WAVE_POOLS.len();
    WAVE_POOLS[tier]
}

/// `Q2Horde` wave state.
#[derive(Clone, Debug, Default)]
pub struct Q2Horde {
    pub wave: usize,
    pub spawned_this_wave: usize,
    pub intermission_ticks: usize,
}

impl Q2Horde {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn next_wave(&mut self) {
        if self.wave < TOTAL_WAVES {
            self.wave += 1;
            self.spawned_this_wave = 0;
        }
    }

    pub fn quota(&self) -> usize {
        if self.wave == 0 {
            return 0;
        }
        wave_pool(self.wave).len()
    }

    pub fn finished(&self) -> bool {
        self.wave >= TOTAL_WAVES && self.spawned_this_wave >= self.quota()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn horde_model() {
        assert_eq!(WAVE_POOLS.len(), 5);
        assert_eq!(TOTAL_WAVES, 15);
        assert_eq!(MASK_MONSTERSOLID, 0x2020003);
        assert_eq!(wave_pool(1), ["monster_soldier", "monster_soldier", "monster_gunner"]);
        assert_eq!(wave_pool(6), ["monster_soldier", "monster_soldier", "monster_gunner"]);
        assert!(POINT_CLASSNAMES.contains(&"info_monster_start"));
        let mut horde = Q2Horde::new();
        assert_eq!(horde.quota(), 0);
        horde.next_wave();
        assert_eq!(horde.wave, 1);
        assert_eq!(horde.quota(), 3);
        horde.wave = 15;
        horde.wave = 15;
        horde.spawned_this_wave = 5;
        assert!(horde.finished());
    }
}
