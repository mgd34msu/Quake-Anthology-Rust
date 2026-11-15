// SPDX-License-Identifier: GPL-2.0-or-later
//! Rogue soldier fire tables.
//! Port of `src/content/q2/missionpacks/monsters/rogue-soldier.ts`
//! (`createRogueSoldierDefinitions`): flash tables and spread.

/// Blaster flash frames.
pub const BLASTER_FLASHES: &[i32] = &[39, 40, 83, 86, 89, 92, 95, 98];

/// Shotgun flash frames.
pub const SHOTGUN_FLASHES: &[i32] = &[41, 42, 84, 87, 90, 93, 96, 99];

/// Machinegun flash frames.
pub const MACHINEGUN_FLASHES: &[i32] = &[43, 44, 85, 88, 91, 94, 97, 100];

/// Flash table by skin tier.
pub fn flash_table(skin: f64) -> &'static [i32] {
    if skin < 2.0 {
        BLASTER_FLASHES
    } else if skin < 4.0 {
        SHOTGUN_FLASHES
    } else {
        MACHINEGUN_FLASHES
    }
}

/// Blast spread (below skill 2, above).
pub fn blast_spread(skill: i32) -> f64 {
    if skill < 2 {
        1000.0
    } else {
        500.0
    }
}

/// `soldier_move_blind` when spawnflags bit 8 is set.
pub fn standing_move(spawn_flags: i32) -> &'static str {
    if (spawn_flags & 8) != 0 {
        "soldier_move_blind"
    } else {
        "soldier_move_stand"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn soldier_fire() {
        assert_eq!(BLASTER_FLASHES.len(), 8);
        assert_eq!(flash_table(1.0), BLASTER_FLASHES);
        assert_eq!(flash_table(3.0), SHOTGUN_FLASHES);
        assert_eq!(flash_table(5.0), MACHINEGUN_FLASHES);
        assert_eq!(blast_spread(1), 1000.0);
        assert_eq!(blast_spread(2), 500.0);
        assert_eq!(standing_move(8), "soldier_move_blind");
        assert_eq!(standing_move(0), "soldier_move_stand");
    }
}
