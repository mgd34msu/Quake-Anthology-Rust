// SPDX-License-Identifier: GPL-2.0-or-later
//! Base arena postgame parsing.
//! Port of `src/app/bootstrap/base-arena-postgame.ts`
//! (`parseArenaPostgame`, `arenaPostgamePresentation`).

use quake_core::game_numeric::game_atoi;

/// One podium player.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ArenaPodiumPlayer {
    pub client: i32,
    pub rank: i32,
    pub score: i32,
}

/// Arena postgame result.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ArenaResult {
    pub level: i32,
    pub skill: i32,
    pub rank: i32,
    pub accuracy: i32,
    pub impressive: i32,
    pub excellent: i32,
    pub gauntlet: i32,
    pub frags: i32,
    pub perfect: bool,
}

/// Parsed postgame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArenaPostgame {
    pub result: ArenaResult,
    pub players: Vec<ArenaPodiumPlayer>,
    pub player_client: i32,
}

/// Parse postgame arguments (excluding spPostgame).
///
/// Native game sends zero-based ranks with the RANK_TIED bit64.
pub fn parse_arena_postgame(args: &[&str], level: i32, skill: i32) -> ArenaPostgame {
    fn number(args: &[&str], index: usize) -> i32 {
        let raw = args.get(index).copied().unwrap_or("");
        let text = raw.split('\0').next().unwrap_or("");
        let truncated: String = text.chars().take(1023).collect();
        game_atoi(&truncated)
    }
    let count = number(args, 0).clamp(0, 8);
    let player_client = number(args, 1);
    let mut players = Vec::new();
    let mut rank = 8;
    for n in 0..count {
        let client = number(args, 8 + n as usize * 3);
        let player_rank = (number(args, 9 + n as usize * 3) & !64) + 1;
        players.push(ArenaPodiumPlayer {
            client,
            rank: player_rank,
            score: number(args, 10 + n as usize * 3),
        });
        if client == player_client {
            rank = player_rank;
        }
    }
    ArenaPostgame {
        player_client,
        players,
        result: ArenaResult {
            level,
            skill,
            rank,
            accuracy: number(args, 2),
            impressive: number(args, 3),
            excellent: number(args, 4),
            gauntlet: number(args, 5),
            frags: number(args, 6),
            perfect: number(args, 7) != 0,
        },
    }
}

/// Postgame presentation: podium, music, controls.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArenaPostgamePresentation {
    pub podium: Vec<ArenaPodiumPlayer>,
    pub music_command: &'static str,
    pub winner_announcement_after_milliseconds: i32,
    pub controls: [&'static str; 3],
}

/// Build the presentation for a parsed postgame and progression rank.
pub fn arena_postgame_presentation(
    game: &ArenaPostgame,
    progression_rank: i32,
) -> ArenaPostgamePresentation {
    ArenaPostgamePresentation {
        podium: game.players.iter().take(3).copied().collect(),
        music_command: if progression_rank == 1 {
            "music music/win"
        } else {
            "music music/loss"
        },
        winner_announcement_after_milliseconds: 1000,
        controls: ["retry", "next", "main"],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_result_and_podium() {
        let args = [
            "2", "0", "90", "3", "2", "1", "5", "1", "0", "0", "100", "1", "64", "80", "2", "129",
            "60",
        ];
        let game = parse_arena_postgame(&args, 3, 2);
        assert_eq!(game.player_client, 0);
        // Rank 64|0 clears the tied bit -> 1.
        assert_eq!(game.players[0].rank, 1);
        assert_eq!(game.players[1].rank, 1);
        assert_eq!(game.players[1].score, 80);
        assert_eq!(game.result.rank, 1);
        assert_eq!(game.result.accuracy, 90);
        assert!(game.result.perfect);
    }

    #[test]
    fn defaults_rank_8_without_player_row() {
        let game = parse_arena_postgame(&[], 1, 1);
        assert_eq!(game.result.rank, 8);
        assert!(game.players.is_empty());
        assert!(!game.result.perfect);
    }

    #[test]
    fn clamps_count_to_eight() {
        let mut args = vec!["20", "0"];
        args.extend(["0"; 30]);
        let game = parse_arena_postgame(&args, 1, 1);
        assert_eq!(game.players.len(), 8);
    }

    #[test]
    fn presentation_music_and_podium() {
        let args = ["2", "0", "90", "3", "2", "1", "5", "1", "0", "0", "100"];
        let game = parse_arena_postgame(&args, 3, 2);
        let win = arena_postgame_presentation(&game, 1);
        assert_eq!(win.music_command, "music music/win");
        assert_eq!(win.podium.len(), 2);
        assert_eq!(win.podium[0].client, 0);
        assert_eq!(win.winner_announcement_after_milliseconds, 1000);
        assert_eq!(win.controls, ["retry", "next", "main"]);
        let loss = arena_postgame_presentation(&game, 2);
        assert_eq!(loss.music_command, "music music/loss");
    }
}
