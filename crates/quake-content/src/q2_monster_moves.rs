// SPDX-License-Identifier: GPL-2.0-or-later
//! Classic Q2 monster moves.
//! Port of the move tables in
//! `src/content/q2/foundation/monsters/moves.ts`
//! (`classic_soldierMoves`, `classic_infantryMoves`).

/// Classic soldier move.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MonsterMove {
    pub name: &'static str,
    pub first_frame: i32,
    pub last_frame: i32,
}

/// `classic_soldierMoves` frame ranges.
pub const CLASSIC_SOLDIER_MOVES: &[MonsterMove] = &[
    MonsterMove {
        name: "soldier_move_stand1",
        first_frame: 146,
        last_frame: 175,
    },
    MonsterMove {
        name: "soldier_move_stand3",
        first_frame: 176,
        last_frame: 214,
    },
    MonsterMove {
        name: "soldier_move_walk1",
        first_frame: 215,
        last_frame: 247,
    },
    MonsterMove {
        name: "soldier_move_walk2",
        first_frame: 256,
        last_frame: 265,
    },
    MonsterMove {
        name: "soldier_move_start_run",
        first_frame: 97,
        last_frame: 98,
    },
    MonsterMove {
        name: "soldier_move_run",
        first_frame: 99,
        last_frame: 104,
    },
    MonsterMove {
        name: "soldier_move_pain1",
        first_frame: 50,
        last_frame: 54,
    },
    MonsterMove {
        name: "soldier_move_pain2",
        first_frame: 55,
        last_frame: 61,
    },
    MonsterMove {
        name: "soldier_move_pain3",
        first_frame: 62,
        last_frame: 79,
    },
    MonsterMove {
        name: "soldier_move_pain4",
        first_frame: 80,
        last_frame: 96,
    },
    MonsterMove {
        name: "soldier_move_attack1",
        first_frame: 0,
        last_frame: 11,
    },
    MonsterMove {
        name: "soldier_move_attack2",
        first_frame: 12,
        last_frame: 29,
    },
    MonsterMove {
        name: "soldier_move_attack3",
        first_frame: 30,
        last_frame: 38,
    },
    MonsterMove {
        name: "soldier_move_attack4",
        first_frame: 39,
        last_frame: 44,
    },
    MonsterMove {
        name: "soldier_move_attack6",
        first_frame: 109,
        last_frame: 122,
    },
    MonsterMove {
        name: "soldier_move_duck",
        first_frame: 45,
        last_frame: 49,
    },
    MonsterMove {
        name: "soldier_move_death1",
        first_frame: 272,
        last_frame: 307,
    },
    MonsterMove {
        name: "soldier_move_death2",
        first_frame: 308,
        last_frame: 342,
    },
    MonsterMove {
        name: "soldier_move_death3",
        first_frame: 343,
        last_frame: 387,
    },
    MonsterMove {
        name: "soldier_move_death4",
        first_frame: 388,
        last_frame: 440,
    },
    MonsterMove {
        name: "soldier_move_death5",
        first_frame: 441,
        last_frame: 464,
    },
    MonsterMove {
        name: "soldier_move_death6",
        first_frame: 465,
        last_frame: 474,
    },
];

/// `classic_infantryMoves` frame ranges.
pub const CLASSIC_INFANTRY_MOVES: &[MonsterMove] = &[
    MonsterMove {
        name: "infantry_move_stand",
        first_frame: 50,
        last_frame: 71,
    },
    MonsterMove {
        name: "infantry_move_fidget",
        first_frame: 1,
        last_frame: 49,
    },
    MonsterMove {
        name: "infantry_move_walk",
        first_frame: 74,
        last_frame: 85,
    },
    MonsterMove {
        name: "infantry_move_run",
        first_frame: 92,
        last_frame: 99,
    },
    MonsterMove {
        name: "infantry_move_pain1",
        first_frame: 100,
        last_frame: 109,
    },
    MonsterMove {
        name: "infantry_move_pain2",
        first_frame: 110,
        last_frame: 119,
    },
    MonsterMove {
        name: "infantry_move_death1",
        first_frame: 125,
        last_frame: 144,
    },
    MonsterMove {
        name: "infantry_move_death2",
        first_frame: 145,
        last_frame: 169,
    },
    MonsterMove {
        name: "infantry_move_death3",
        first_frame: 170,
        last_frame: 178,
    },
    MonsterMove {
        name: "infantry_move_duck",
        first_frame: 120,
        last_frame: 124,
    },
    MonsterMove {
        name: "infantry_move_attack1",
        first_frame: 184,
        last_frame: 198,
    },
    MonsterMove {
        name: "infantry_move_attack2",
        first_frame: 199,
        last_frame: 206,
    },
];

/// `rerelease_soldierMoves` frame ranges.
pub const RERELEASE_SOLDIER_MOVES: &[MonsterMove] = &[
    MonsterMove {
        name: "soldier_move_stand1",
        first_frame: 146,
        last_frame: 175,
    },
    MonsterMove {
        name: "soldier_move_stand2",
        first_frame: 527,
        last_frame: 566,
    },
    MonsterMove {
        name: "soldier_move_stand3",
        first_frame: 176,
        last_frame: 214,
    },
    MonsterMove {
        name: "soldier_move_walk1",
        first_frame: 215,
        last_frame: 247,
    },
    MonsterMove {
        name: "soldier_move_walk2",
        first_frame: 256,
        last_frame: 265,
    },
    MonsterMove {
        name: "soldier_move_run",
        first_frame: 99,
        last_frame: 104,
    },
    MonsterMove {
        name: "soldier_move_pain1",
        first_frame: 50,
        last_frame: 54,
    },
    MonsterMove {
        name: "soldier_move_pain2",
        first_frame: 55,
        last_frame: 61,
    },
    MonsterMove {
        name: "soldier_move_pain3",
        first_frame: 62,
        last_frame: 79,
    },
    MonsterMove {
        name: "soldier_move_pain4",
        first_frame: 80,
        last_frame: 96,
    },
    MonsterMove {
        name: "soldier_move_attack1",
        first_frame: 0,
        last_frame: 11,
    },
    MonsterMove {
        name: "soldierh_move_attack1",
        first_frame: 0,
        last_frame: 11,
    },
    MonsterMove {
        name: "soldier_move_attack2",
        first_frame: 12,
        last_frame: 29,
    },
    MonsterMove {
        name: "soldierh_move_attack2",
        first_frame: 12,
        last_frame: 29,
    },
    MonsterMove {
        name: "soldier_move_attack3",
        first_frame: 30,
        last_frame: 38,
    },
    MonsterMove {
        name: "soldier_move_attack4",
        first_frame: 39,
        last_frame: 44,
    },
    MonsterMove {
        name: "soldier_move_attack6",
        first_frame: 109,
        last_frame: 122,
    },
    MonsterMove {
        name: "soldier_move_duck",
        first_frame: 45,
        last_frame: 49,
    },
    MonsterMove {
        name: "soldier_move_attack5",
        first_frame: 567,
        last_frame: 574,
    },
    MonsterMove {
        name: "soldier_move_trip",
        first_frame: 127,
        last_frame: 145,
    },
    MonsterMove {
        name: "soldier_move_death1",
        first_frame: 272,
        last_frame: 307,
    },
    MonsterMove {
        name: "soldier_move_death2",
        first_frame: 308,
        last_frame: 342,
    },
    MonsterMove {
        name: "soldier_move_death3",
        first_frame: 343,
        last_frame: 387,
    },
    MonsterMove {
        name: "soldier_move_death4",
        first_frame: 388,
        last_frame: 440,
    },
    MonsterMove {
        name: "soldier_move_death5",
        first_frame: 441,
        last_frame: 464,
    },
    MonsterMove {
        name: "soldier_move_death6",
        first_frame: 465,
        last_frame: 474,
    },
];

/// `rerelease_infantryMoves` frame ranges.
pub const RERELEASE_INFANTRY_MOVES: &[MonsterMove] = &[
    MonsterMove {
        name: "infantry_move_stand",
        first_frame: 50,
        last_frame: 71,
    },
    MonsterMove {
        name: "infantry_move_fidget",
        first_frame: 1,
        last_frame: 49,
    },
    MonsterMove {
        name: "infantry_move_walk",
        first_frame: 74,
        last_frame: 85,
    },
    MonsterMove {
        name: "infantry_move_run",
        first_frame: 92,
        last_frame: 99,
    },
    MonsterMove {
        name: "infantry_move_pain1",
        first_frame: 100,
        last_frame: 109,
    },
    MonsterMove {
        name: "infantry_move_pain2",
        first_frame: 110,
        last_frame: 119,
    },
    MonsterMove {
        name: "infantry_move_death1",
        first_frame: 125,
        last_frame: 144,
    },
    MonsterMove {
        name: "infantry_move_death2",
        first_frame: 145,
        last_frame: 169,
    },
    MonsterMove {
        name: "infantry_move_death3",
        first_frame: 170,
        last_frame: 178,
    },
    MonsterMove {
        name: "infantry_move_duck",
        first_frame: 120,
        last_frame: 124,
    },
    MonsterMove {
        name: "infantry_move_attack1",
        first_frame: 184,
        last_frame: 198,
    },
    MonsterMove {
        name: "infantry_move_attack3",
        first_frame: 217,
        last_frame: 231,
    },
    MonsterMove {
        name: "infantry_move_attack5",
        first_frame: 240,
        last_frame: 262,
    },
    MonsterMove {
        name: "infantry_move_attack2",
        first_frame: 199,
        last_frame: 206,
    },
    MonsterMove {
        name: "infantry_move_attack4",
        first_frame: 232,
        last_frame: 239,
    },
    MonsterMove {
        name: "infantry_move_jump",
        first_frame: 207,
        last_frame: 216,
    },
    MonsterMove {
        name: "infantry_move_jump2",
        first_frame: 207,
        last_frame: 216,
    },
];

/// Move by name.
pub fn move_by_name(moves: &[MonsterMove], name: &str) -> Option<MonsterMove> {
    moves.iter().find(|entry| entry.name == name).copied()
}

/// Frame count of a move.
pub fn move_frame_count(entry: &MonsterMove) -> i32 {
    entry.last_frame - entry.first_frame + 1
}
