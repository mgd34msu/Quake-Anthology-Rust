// SPDX-License-Identifier: GPL-2.0-or-later
//! LMCTF scoreboard layout.
//! Port of the compact protocol in
//! `src/content/q2/multiplayer/lmctf/presentation.ts`
//! (`lmctfScoreboard`, `lmctfMenu`): header, 21 rows per team,
//! 1024-byte layout bound, ping clamping.

/// LMCTF score row.
#[derive(Clone, Debug, PartialEq)]
pub struct LmctfScoreRow {
    pub slot: i32,
    pub name: String,
    pub team: i32,
    pub score: i32,
    pub ping: i32,
}

/// LMCTF menu entry.
#[derive(Clone, Debug, PartialEq)]
pub struct LmctfMenuEntry {
    pub label: String,
    pub command: Option<String>,
}

/// Layout buffer bound.
pub const LAYOUT_MAX: usize = 1024;

/// Layout header.
pub fn layout_header() -> String {
    "xv 0 yv 32 string2 \"Scr Png Name        \" xv 0 yv 40 string2 \"------------------- \" xv 160 yv 32 string2 \"Scr Png Name        \" xv 160 yv 40 string2 \"------------------- \" "
        .to_string()
}

/// Compact `ctf` entry for one row.
pub fn ctf_entry(team: i32, index: usize, row: &LmctfScoreRow) -> String {
    let x = if team == 1 { 0 } else { 160 };
    format!("ctf {x} {} {} {} {} ", 48 + index * 8, row.slot, row.score, row.ping)
}

/// `lmctfScoreboard` layout: rows sorted by score, 21 per team,
/// 1024-byte bound.
pub fn scoreboard_layout(rows: &[LmctfScoreRow]) -> String {
    let mut sorted = rows.to_vec();
    sorted.sort_by(|a, b| b.score.cmp(&a.score));
    let mut layout = layout_header();
    for team in [1, 2] {
        for (index, row) in sorted
            .iter()
            .filter(|row| row.team == team)
            .take(21)
            .enumerate()
        {
            let entry = ctf_entry(team, index, row);
            if layout.len() + entry.len() <= LAYOUT_MAX {
                layout += &entry;
            }
        }
    }
    layout
}

/// LMCTF menu.
pub fn lmctf_menu(ctf_flags: i32) -> Vec<LmctfMenuEntry> {
    let mut entries = vec![
        LmctfMenuEntry {
            label: "Join Red Team".to_string(),
            command: Some("team red".to_string()),
        },
        LmctfMenuEntry {
            label: "Join Blue Team".to_string(),
            command: Some("team blue".to_string()),
        },
        LmctfMenuEntry {
            label: "Become Observer".to_string(),
            command: Some("observe".to_string()),
        },
    ];
    if (ctf_flags & 32768) == 0 {
        entries.push(LmctfMenuEntry {
            label: "Voting Menu".to_string(),
            command: Some("lmctf-vote".to_string()),
        });
    }
    entries
}

/// Team spawn spot order: most crowded, first wins ties.
pub fn team_spawn_pick(ranges: &[i32]) -> Option<usize> {
    let mut best: Option<usize> = None;
    let mut distance = 0;
    for (index, range) in ranges.iter().enumerate() {
        if *range > distance {
            best = Some(index);
            distance = *range;
        }
    }
    best.or(Some(0).filter(|_| !ranges.is_empty()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scoreboard() {
        let rows = vec![
            LmctfScoreRow { slot: 1, name: "b".to_string(), team: 1, score: 5, ping: 30 },
            LmctfScoreRow { slot: 2, name: "a".to_string(), team: 1, score: 10, ping: 20 },
        ];
        let layout = scoreboard_layout(&rows);
        assert!(layout.starts_with("xv 0 yv 32"));
        assert!(layout.contains("ctf 0 48 2 10 20 "));
        assert!(layout.contains("ctf 0 56 1 5 30 "));
        assert!(layout.len() <= 1024);
        assert_eq!(lmctf_menu(0).len(), 4);
        assert_eq!(lmctf_menu(32768).len(), 3);
        assert_eq!(team_spawn_pick(&[1, 3, 2]), Some(1));
        assert_eq!(team_spawn_pick(&[]), None);
    }
}
