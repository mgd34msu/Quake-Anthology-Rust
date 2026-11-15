// SPDX-License-Identifier: GPL-2.0-or-later
//! Team arena score file codec.
//! Port of `src/app/bootstrap/team-arena-scores.ts`
//! (`encodeTeamArenaScore`, `decodeTeamArenaScore`, `teamArenaScorePath`,
//! `recordTeamArenaScore`).
//!
//! Native little-endian header plus the sixteen int32 fields of
//! postGameInfo_t.

use crate::scores::TeamArenaScore;

/// Score record size in bytes (header + 16 fields).
pub const TEAM_ARENA_SCORE_BYTES: usize = 68;

/// Little-endian header value.
pub const TEAM_ARENA_SCORE_HEADER: i32 = 64;

/// `teamArenaScorePath`: `games/<map>_<gameType>.game`, capped at 63 chars.
pub fn team_arena_score_path(map: &str, game_type: i32) -> String {
    let map = map.split('\0').next().unwrap_or("").chars().take(63).collect::<String>();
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
        i32::from_le_bytes([padded[offset], padded[offset + 1], padded[offset + 2], padded[offset + 3]])
    };
    let mut score = TeamArenaScore::default();
    score.score = field(0);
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
    score.time = field(11);
    score.time_bonus = field(12);
    score.shutout_bonus = field(13);
    score.skill_bonus = field(14);
    score.stats.base_score = field(15);
    score
}

/// Whether the score is a new high score, which triggers the write.
pub fn is_new_high_score(score: &TeamArenaScore, previous: &TeamArenaScore, won: bool) -> bool {
    won && score.score > previous.score
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scores::TeamArenaPostgameStats;

    fn sample() -> TeamArenaScore {
        let mut score = TeamArenaScore::default();
        score.score = 123;
        score.stats = TeamArenaPostgameStats {
            accuracy: 1,
            impressives: 2,
            excellents: 3,
            defends: 4,
            assists: 5,
            gauntlets: 6,
            base_score: 7,
            perfects: 8,
            red_score: 9,
            blue_score: 10,
            end_time: 0,
            captures: 11,
        };
        score.time = 12;
        score.time_bonus = 13;
        score.shutout_bonus = 14;
        score.skill_bonus = 15;
        score
    }

    #[test]
    fn round_trips_all_fields() {
        let score = sample();
        let bytes = encode_team_arena_score(&score);
        assert_eq!(bytes.len(), 68);
        assert_eq!(&bytes[0..4], &64i32.to_le_bytes());
        assert_eq!(decode_team_arena_score(Some(&bytes)), score);
    }

    #[test]
    fn bad_header_zeroes_record() {
        let mut bytes = encode_team_arena_score(&sample());
        bytes[0] = 1;
        assert_eq!(decode_team_arena_score(Some(&bytes)), TeamArenaScore::default());
    }

    #[test]
    fn short_and_missing_reads_zero_fill() {
        assert_eq!(decode_team_arena_score(None), TeamArenaScore::default());
        let mut partial = vec![0u8; 68];
        partial[0..4].copy_from_slice(&64i32.to_le_bytes());
        partial[4..8].copy_from_slice(&77i32.to_le_bytes());
        assert_eq!(decode_team_arena_score(Some(&partial[..8])).score, 77);
    }

    #[test]
    fn path_caps_at_63_chars() {
        assert_eq!(team_arena_score_path("q3dm1", 4), "games/q3dm1_4.game");
        assert_eq!(team_arena_score_path(&"m".repeat(100), 4).chars().count(), 63);
    }

    #[test]
    fn high_score_requires_win_and_beating_previous() {
        let score = sample();
        let mut previous = TeamArenaScore::default();
        previous.score = 100;
        assert!(is_new_high_score(&score, &previous, true));
        assert!(!is_new_high_score(&score, &previous, false));
        previous.score = 200;
        assert!(!is_new_high_score(&score, &previous, true));
    }
}
