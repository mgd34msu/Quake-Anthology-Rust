// SPDX-License-Identifier: GPL-2.0-or-later
//! Rogue monster moves.
//! Port of the move tables in
//! `src/content/q2/missionpacks/monsters/tables/rogue-*.ts`
//! (berserk, mutant, parasite) used by rogue jumpers.

use crate::q2_monster_moves::MonsterMove;

/// Rogue berserk moves.
pub const ROGUE_BERSEK_MOVES: &[MonsterMove] = &[
    MonsterMove {
        name: "berserk_move_stand",
        first_frame: 0,
        last_frame: 4,
    },
    MonsterMove {
        name: "berserk_move_stand_fidget",
        first_frame: 5,
        last_frame: 24,
    },
    MonsterMove {
        name: "berserk_move_walk",
        first_frame: 25,
        last_frame: 35,
    },
    MonsterMove {
        name: "berserk_move_run1",
        first_frame: 36,
        last_frame: 41,
    },
    MonsterMove {
        name: "berserk_move_attack_spike",
        first_frame: 76,
        last_frame: 83,
    },
    MonsterMove {
        name: "berserk_move_attack_club",
        first_frame: 84,
        last_frame: 95,
    },
    MonsterMove {
        name: "berserk_move_attack_strike",
        first_frame: 96,
        last_frame: 109,
    },
    MonsterMove {
        name: "berserk_move_pain1",
        first_frame: 199,
        last_frame: 202,
    },
    MonsterMove {
        name: "berserk_move_pain2",
        first_frame: 203,
        last_frame: 222,
    },
    MonsterMove {
        name: "berserk_move_death1",
        first_frame: 223,
        last_frame: 235,
    },
    MonsterMove {
        name: "berserk_move_death2",
        first_frame: 236,
        last_frame: 243,
    },
    MonsterMove {
        name: "berserk_move_jump",
        first_frame: 244,
        last_frame: 252,
    },
    MonsterMove {
        name: "berserk_move_jump2",
        first_frame: 244,
        last_frame: 252,
    },
];

/// Rogue mutant moves.
pub const ROGUE_MUTANT_MOVES: &[MonsterMove] = &[
    MonsterMove {
        name: "mutant_move_stand",
        first_frame: 62,
        last_frame: 112,
    },
    MonsterMove {
        name: "mutant_move_idle",
        first_frame: 113,
        last_frame: 125,
    },
    MonsterMove {
        name: "mutant_move_walk",
        first_frame: 130,
        last_frame: 141,
    },
    MonsterMove {
        name: "mutant_move_start_walk",
        first_frame: 126,
        last_frame: 129,
    },
    MonsterMove {
        name: "mutant_move_run",
        first_frame: 56,
        last_frame: 61,
    },
    MonsterMove {
        name: "mutant_move_attack",
        first_frame: 8,
        last_frame: 14,
    },
    MonsterMove {
        name: "mutant_move_jump",
        first_frame: 0,
        last_frame: 7,
    },
    MonsterMove {
        name: "mutant_move_pain1",
        first_frame: 34,
        last_frame: 38,
    },
    MonsterMove {
        name: "mutant_move_pain2",
        first_frame: 39,
        last_frame: 44,
    },
    MonsterMove {
        name: "mutant_move_pain3",
        first_frame: 45,
        last_frame: 55,
    },
    MonsterMove {
        name: "mutant_move_death1",
        first_frame: 15,
        last_frame: 23,
    },
    MonsterMove {
        name: "mutant_move_death2",
        first_frame: 24,
        last_frame: 33,
    },
    MonsterMove {
        name: "mutant_move_jump_up",
        first_frame: 149,
        last_frame: 153,
    },
    MonsterMove {
        name: "mutant_move_jump_down",
        first_frame: 149,
        last_frame: 153,
    },
];

/// Berserk melee by coin flip.
pub fn berserk_melee_move(random: f64) -> &'static str {
    if random < 0.5 {
        "berserk_move_attack_spike"
    } else {
        "berserk_move_attack_club"
    }
}
