// SPDX-License-Identifier: GPL-2.0-or-later
//! Team arena score file codec.
//! Port of `src/app/bootstrap/team-arena-scores.ts`
//! (`parseTeamArenaPostgame`, `calculateTeamArenaScore`, `teamArenaScorePath`,
//! `encodeTeamArenaScore`, `decodeTeamArenaScore`, `TeamArenaScoreFiles`,
//! `TeamArenaScoreInput`, `TeamArenaScoreResult`).
//!
//! Native little-endian header plus the sixteen int32 fields of
//! postGameInfo_t.

use crate::scores::{TeamArenaPostgameStats, TeamArenaScore};

/// Score record size in bytes (header + 16 fields).
pub const TEAM_ARENA_SCORE_BYTES: usize = 68;

/// Little-endian header value.
pub const TEAM_ARENA_SCORE_HEADER: i32 = 64;

/// `TeamArenaScoreInput`: postgame stats plus match timing/skill context.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TeamArenaScoreInput {
    pub stats: TeamArenaPostgameStats,
    pub match_start_time: i32,
    pub skill: f64,
    pub time_to_beat: i32,
}

/// `TeamArenaScoreResult`: the calculated score alongside the previous best.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TeamArenaScoreResult {
    pub score: TeamArenaScore,
    pub previous: TeamArenaScore,
    pub new_high_score: bool,
    pub new_best_time: bool,
    pub won: bool,
}

/// `TeamArenaScoreFiles`: file read/write surface for persisting scores.
pub trait TeamArenaScoreFiles {
    fn read_file(&self, path: &str) -> Option<Vec<u8>>;
    fn write_file(&self, path: &str, bytes: &[u8]);
}

/// `parseTeamArenaPostgame` (delegates to `scores`; argv[2..13], 1023-char cap).
pub fn parse_team_arena_postgame(args: &[&str]) -> TeamArenaPostgameStats {
    crate::scores::parse_team_arena_postgame(args)
}

/// `calculateTeamArenaScore` (delegates to `scores`; typed input/result).
pub fn calculate_team_arena_score(
    input: &TeamArenaScoreInput,
    previous: &TeamArenaScore,
) -> TeamArenaScoreResult {
    let (score, won, new_high_score, new_best_time) = crate::scores::calculate_team_arena_score(
        &input.stats,
        input.match_start_time,
        input.skill,
        input.time_to_beat,
        previous,
    );
    TeamArenaScoreResult {
        score,
        previous: *previous,
        new_high_score,
        new_best_time,
        won,
    }
}

/// `teamArenaScorePath`: `games/<map>_<gameType>.game`, capped at 63 chars.
pub fn team_arena_score_path(map: &str, game_type: i32) -> String {
    let map = map
        .split('\0')
        .next()
        .unwrap_or("")
        .chars()
        .take(63)
        .collect::<String>();
    let path = format!("games/{map}_{}.game", game_type);
    path.chars().take(63).collect()
}

/// `encodeTeamArenaScore`: LE header plus the sixteen int32 fields.
pub fn encode_team_arena_score(info: &TeamArenaScore) -> Vec<u8> {
    let mut bytes = vec![0u8; TEAM_ARENA_SCORE_BYTES];
    bytes[0..4].copy_from_slice(&TEAM_ARENA_SCORE_HEADER.to_le_bytes());
    let fields = [
        info.score,
        info.stats.red_score,
        info.stats.blue_score,
        info.stats.perfects,
        info.stats.accuracy,
        info.stats.impressives,
        info.stats.excellents,
        info.stats.defends,
        info.stats.assists,
        info.stats.gauntlets,
        info.stats.captures,
        info.time,
        info.time_bonus,
        info.shutout_bonus,
        info.skill_bonus,
        info.stats.base_score,
    ];
    for (index, value) in fields.iter().enumerate() {
        bytes[4 + index * 4..4 + index * 4 + 4].copy_from_slice(&value.to_le_bytes());
    }
    bytes
}

/// `decodeTeamArenaScore`: zero-init padded read; a bad header zeroes all.
pub fn decode_team_arena_score(bytes: Option<&[u8]>) -> TeamArenaScore {
    let mut padded = vec![0u8; TEAM_ARENA_SCORE_BYTES];
    if let Some(bytes) = bytes {
        let take = bytes.len().min(TEAM_ARENA_SCORE_BYTES);
        padded[..take].copy_from_slice(&bytes[..take]);
    }
    let header = i32::from_le_bytes([padded[0], padded[1], padded[2], padded[3]]);
    if header != TEAM_ARENA_SCORE_HEADER {
        padded = vec![0u8; TEAM_ARENA_SCORE_BYTES];
    }
    let field = |index: usize| -> i32 {
        let offset = 4 + index * 4;
        i32::from_le_bytes([
            padded[offset],
            padded[offset + 1],
            padded[offset + 2],
            padded[offset + 3],
        ])
    };
    let mut score = TeamArenaScore {
        score: field(0),
        time: field(11),
        time_bonus: field(12),
        shutout_bonus: field(13),
        skill_bonus: field(14),
        ..Default::default()
    };
    score.stats.red_score = field(1);
    score.stats.blue_score = field(2);
    score.stats.perfects = field(3);
    score.stats.accuracy = field(4);
    score.stats.impressives = field(5);
    score.stats.excellents = field(6);
    score.stats.defends = field(7);
    score.stats.assists = field(8);
    score.stats.gauntlets = field(9);
    score.stats.captures = field(10);
    score.stats.base_score = field(15);
    score
}

/// Whether the score is a new high score, which triggers the write.
pub fn is_new_high_score(score: &TeamArenaScore, previous: &TeamArenaScore, won: bool) -> bool {
    won && score.score > previous.score
}
