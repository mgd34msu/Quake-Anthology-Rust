// SPDX-License-Identifier: GPL-2.0-or-later
//! Rogue infantry tables.
//! Port of `src/content/q2/missionpacks/monsters/rogue-infantry.ts`
//! (`createRogueInfantryDefinition`): duck/sidestep rules and
//! machinegun flash.

/// Machinegun flash frame.
pub const MACHINEGUN_FLASH: i64 = 26;

/// Duck wait by skill.
pub fn duck_wait(skill: i32) -> f64 {
    if skill == 0 {
        1.0
    } else {
        0.1 * (3.0 - skill as f64)
    }
}

/// Jumping moves.
pub const JUMP_MOVES: &[&str] = &["infantry_move_jump", "infantry_move_jump2"];

/// Shooting moves (skill 0 ducks instead).
pub const SHOOTING_MOVES: &[&str] = &["infantry_move_attack1", "infantry_move_attack2"];

/// Whether a move is a jumping move.
pub fn is_jumping(move_: &str) -> bool {
    JUMP_MOVES.contains(&move_)
}

/// Whether a move is a shooting move.
pub fn is_shooting(move_: &str) -> bool {
    SHOOTING_MOVES.contains(&move_)
}

/// Blocked shot chance by skill.
pub fn blocked_shot_chance(skill: i32) -> f64 {
    0.25 + 0.05 * skill as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rogue_infantry() {
        assert_eq!(MACHINEGUN_FLASH, 26);
        assert!(is_jumping("infantry_move_jump"));
        assert!(!is_jumping("infantry_move_run"));
        assert!(is_shooting("infantry_move_attack1"));
        assert!(!is_shooting("infantry_move_fidget"));
        assert_eq!(duck_wait(0), 1.0);
        assert_eq!(blocked_shot_chance(2), 0.35);
    }
}
