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
    format!(
        "ctf {x} {} {} {} {} ",
        48 + index * 8,
        row.slot,
        row.score,
        row.ping
    )
}

/// `lmctfScoreboard` layout: rows sorted by score, 21 per team,
/// 1024-byte bound.
pub fn scoreboard_layout(rows: &[LmctfScoreRow]) -> String {
    let mut sorted = rows.to_vec();
    sorted.sort_by_key(|a| std::cmp::Reverse(a.score));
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

/// Detailed LMCTF scoreboard player row (`lmctf60/p_hud.c:176-869`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LmctfDetailedRow {
    pub slot: i32,
    pub name: String,
    /// `1` = Red, `2` = Blue, `0` = Observer.
    pub team: i32,
    /// Observer team (`1` = Red obs, `2` = Blue obs, `0` = Regular obs).
    pub observer_team: i32,
    pub score: i32,
    pub ping: i32,
    pub time_minutes: i32,
    pub captures: i32,
    pub is_omvp: bool,
    pub is_dmvp: bool,
    pub squad: Option<String>,
}

/// Team aggregate stats for full LMCTF scoreboard headers (`p_hud.c:176-869`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LmctfScoreboardMeta {
    pub red_score: i32,
    pub blue_score: i32,
    pub red_caps: i32,
    pub blue_caps: i32,
    pub intermission: bool,
    pub omvp_name: Option<String>,
    pub dmvp_name: Option<String>,
    pub railgun_victor: Option<String>,
}

/// Full `DeathmatchScoreboardMessage` (`lmctf60/p_hud.c:176-869`):
/// - Switches between detailed `<= 6` per-team `client` cards (with `tag1`/`tag2`, `C:%i`, OMVP/DMVP icons)
///   and compact `> 6` `ctf` rows.
/// - Renders team headers (`redlion_i`/`bluewolf_i`/`redtag`/`bluetag`), team caps (`C:%3i`),
///   average pings (`AP:%3i`), team scores (`num 4 19`/`20`), Red/Blue/Regular observer columns,
///   intermission MVP/Highscore (`MvpDisp`), and `Railgun_Victor` for Railgun Shootout.
pub fn deathmatch_scoreboard_message(
    rows: &[LmctfDetailedRow],
    meta: &LmctfScoreboardMeta,
) -> String {
    let mut red: Vec<&LmctfDetailedRow> = rows.iter().filter(|r| r.team == 1).collect();
    let mut blue: Vec<&LmctfDetailedRow> = rows.iter().filter(|r| r.team == 2).collect();
    red.sort_by_key(|r| std::cmp::Reverse(r.score));
    blue.sort_by_key(|r| std::cmp::Reverse(r.score));
    let avg_ping = |list: &[&LmctfDetailedRow]| -> i32 {
        if list.is_empty() {
            0
        } else {
            list.iter().map(|r| r.ping.min(999)).sum::<i32>() / list.len() as i32
        }
    };
    let mut layout = String::new();
    // Team headers (`redlion_i`/`bluewolf_i`, `redtag`/`bluetag`, `num 4 19`/`20`, `C:%3i`, `AP:%3i`).
    layout.push_str(&format!(
        "xv 0 yv 0 picn redlion_i xv 32 yv 0 picn redtag xv 100 yv 0 num 4 19 xv 32 yv 24 string2 \"C:{:3} AP:{:3}\" ",
        meta.red_caps,
        avg_ping(&red)
    ));
    layout.push_str(&format!(
        "xv 160 yv 0 picn bluewolf_i xv 192 yv 0 picn bluetag xv 260 yv 0 num 4 20 xv 192 yv 24 string2 \"C:{:3} AP:{:3}\" ",
        meta.blue_caps,
        avg_ping(&blue)
    ));
    let compact = red.len() > 6 || blue.len() > 6;
    if compact {
        layout.push_str(&layout_header());
        for (team, list) in [(1, &red), (2, &blue)] {
            let x = if team == 1 { 0 } else { 160 };
            for (idx, row) in list.iter().take(21).enumerate() {
                let entry = format!(
                    "ctf {} {} {} {} {} ",
                    x,
                    48 + idx * 8,
                    row.slot,
                    row.score,
                    row.ping.min(999)
                );
                if layout.len() + entry.len() <= LAYOUT_MAX {
                    layout.push_str(&entry);
                }
            }
        }
    } else {
        for (team, list) in [(1, &red), (2, &blue)] {
            let x = if team == 1 { 0 } else { 160 };
            let tag = if team == 1 { "tag1" } else { "tag2" };
            for (idx, row) in list.iter().enumerate() {
                let y = 40 + idx * 32;
                let mvp_icon = if row.is_omvp {
                    " picn omvp"
                } else if row.is_dmvp {
                    " picn dmvp"
                } else {
                    ""
                };
                let entry = format!(
                    "xv {} yv {} picn {} client {} {} {} {} {} {} xv {} yv {} string2 \"C:{}\"{} ",
                    x,
                    y,
                    tag,
                    x,
                    y,
                    row.slot,
                    row.score,
                    row.ping.min(999),
                    row.time_minutes,
                    x + 120,
                    y + 24,
                    row.captures,
                    mvp_icon
                );
                if layout.len() + entry.len() <= LAYOUT_MAX {
                    layout.push_str(&entry);
                }
            }
        }
    }
    // Red / Blue / Regular observer columns (`p_hud.c:580-660`).
    let obs_red: Vec<&str> = rows
        .iter()
        .filter(|r| r.team == 0 && r.observer_team == 1)
        .map(|r| r.name.as_str())
        .collect();
    let obs_blue: Vec<&str> = rows
        .iter()
        .filter(|r| r.team == 0 && r.observer_team == 2)
        .map(|r| r.name.as_str())
        .collect();
    let obs_reg: Vec<&str> = rows
        .iter()
        .filter(|r| r.team == 0 && r.observer_team == 0)
        .map(|r| r.name.as_str())
        .collect();
    if !obs_red.is_empty() || !obs_blue.is_empty() || !obs_reg.is_empty() {
        let entry = format!(
            "xv 0 yv 208 string2 \"Obs R:{} B:{} G:{}\" ",
            obs_red.join(","),
            obs_blue.join(","),
            obs_reg.join(",")
        );
        if layout.len() + entry.len() <= LAYOUT_MAX {
            layout.push_str(&entry);
        }
    }
    if meta.intermission {
        if let Some(victor) = meta.railgun_victor.as_deref() {
            let entry = format!("xv 64 yv 220 string2 \"Railgun_Victor: {victor}\" ");
            if layout.len() + entry.len() <= LAYOUT_MAX {
                layout.push_str(&entry);
            }
        }
        if meta.omvp_name.is_some() || meta.dmvp_name.is_some() {
            let entry = format!(
                "xv 0 yv 228 string2 \"MvpDisp OMVP:{} DMVP:{}\" ",
                meta.omvp_name.as_deref().unwrap_or("-"),
                meta.dmvp_name.as_deref().unwrap_or("-")
            );
            if layout.len() + entry.len() <= LAYOUT_MAX {
                layout.push_str(&entry);
            }
        }
    }
    layout
}

/// `CTFSquadboardMessage` (`lmctf60/p_hud.c:920-1126`): displays players grouped by squad.
pub fn squadboard_layout(rows: &[LmctfDetailedRow]) -> String {
    let mut layout =
        "xv 0 yv 24 string2 \"Squads\" xv 0 yv 32 string2 \"-------------------\" ".to_string();
    let mut y = 40;
    for row in rows {
        if let Some(squad) = row.squad.as_deref() {
            let entry = format!(
                "xv 0 yv {} string2 \"[{}] {} ({})\" ",
                y, squad, row.name, row.score
            );
            if layout.len() + entry.len() <= LAYOUT_MAX {
                layout.push_str(&entry);
                y += 8;
            }
        }
    }
    layout
}

/// LMCTF HUD stat indices (`lmctf60/q_shared.h:971-980`).
pub const STAT_TEAM_ICON: usize = 18;
pub const STAT_TEAM_RED_SCORE: usize = 19;
pub const STAT_TEAM_BLUE_SCORE: usize = 20;
pub const STAT_FLAG_STATUS: usize = 21;
pub const STAT_RUNE_ICON: usize = 22;
pub const STAT_COMPASS: usize = 23;
pub const STAT_ID_VIEW: usize = 24;
pub const STAT_TEAM_STATUS: usize = 25;
pub const STAT_MATCH_TIME: usize = 26;

/// All 9 LMCTF HUD stats (`STAT_TEAM_ICON = 18`..`STAT_MATCH_TIME = 26`) plus rune/flag icons.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LmctfHudStats {
    pub team_icon: &'static str,
    pub red_score: i32,
    pub blue_score: i32,
    pub flag_status: i32,
    pub rune_icon: &'static str,
    /// 4-mode compass mode (`0..=3`) / bearing index (`0..=7`).
    pub compass_mode: i32,
    pub compass_bearing: i32,
    pub id_view_slot: i32,
    pub team_status: i32,
    pub match_time_seconds: i32,
    pub selected_flag_icon: Option<&'static str>,
}

/// Rune HUD icon lookup (`"strength"` / `"resist"` / `"haste"` / `"regen"` / `"k_redkey"`).
pub fn lmctf_rune_hud_icon(rune_kind: Option<&str>) -> &'static str {
    match rune_kind {
        Some("strength") | Some("damage") => "strength",
        Some("resist") => "resist",
        Some("haste") => "haste",
        Some("regen") => "regen",
        Some("vampire") => "k_redkey",
        _ => "",
    }
}

/// Build the 9 LMCTF HUD stats (`G_SetStats`, `lmctf60/p_hud.c:1215-1531`).
#[allow(clippy::too_many_arguments)]
pub fn lmctf_hud_stats(
    team: i32,
    red_score: i32,
    blue_score: i32,
    flag_status: i32,
    rune_kind: Option<&str>,
    compass_mode: i32,
    compass_bearing: i32,
    id_view_slot: i32,
    team_status: i32,
    match_time_seconds: i32,
    carried_flag_team: i32,
) -> LmctfHudStats {
    LmctfHudStats {
        team_icon: match team {
            1 => "redlion_i",
            2 => "bluewolf_i",
            _ => "",
        },
        red_score,
        blue_score,
        flag_status,
        rune_icon: lmctf_rune_hud_icon(rune_kind),
        compass_mode: compass_mode.rem_euclid(4),
        compass_bearing: compass_bearing.rem_euclid(8),
        id_view_slot,
        team_status,
        match_time_seconds: match_time_seconds.max(0),
        selected_flag_icon: match carried_flag_team {
            1 => Some("a_redflag"),
            2 => Some("a_blueflag"),
            _ => None,
        },
    }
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
    best.or((!ranges.is_empty()).then_some(0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detailed_scoreboard_squadboard_and_hud_stats() {
        let rows = vec![
            LmctfDetailedRow {
                slot: 0,
                name: "Red1".to_string(),
                team: 1,
                score: 25,
                ping: 40,
                captures: 2,
                is_omvp: true,
                squad: Some("Alpha".to_string()),
                ..Default::default()
            },
            LmctfDetailedRow {
                slot: 1,
                name: "Obs1".to_string(),
                team: 0,
                observer_team: 1,
                ..Default::default()
            },
        ];
        let meta = LmctfScoreboardMeta {
            red_score: 25,
            blue_score: 10,
            red_caps: 2,
            blue_caps: 1,
            intermission: true,
            omvp_name: Some("Red1".to_string()),
            dmvp_name: Some("Blue1".to_string()),
            railgun_victor: Some("Red1".to_string()),
        };
        let board = deathmatch_scoreboard_message(&rows, &meta);
        assert!(board.contains("redlion_i"));
        assert!(board.contains("bluewolf_i"));
        assert!(board.contains("picn tag1"));
        assert!(board.contains("picn omvp"));
        assert!(board.contains("Railgun_Victor: Red1"));
        assert!(board.contains("MvpDisp OMVP:Red1 DMVP:Blue1"));

        let squad = squadboard_layout(&rows);
        assert!(squad.contains("[Alpha] Red1 (25)"));

        let hud = lmctf_hud_stats(2, 25, 10, 3, Some("vampire"), 5, 9, 1, 0, 120, 2);
        assert_eq!(hud.team_icon, "bluewolf_i");
        assert_eq!(hud.rune_icon, "k_redkey");
        assert_eq!(hud.compass_mode, 1);
        assert_eq!(hud.selected_flag_icon, Some("a_blueflag"));
    }
}
