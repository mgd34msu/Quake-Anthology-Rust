// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 CTF presentation kernels. Pure core of
//! `src/content/q2/multiplayer/ctf/presentation.ts`: player ID, HUD
//! blinking, and location prioritization.

/// ID trace distance.
pub const ID_DISTANCE: f64 = 1024.0;
/// ID alignment threshold.
pub const ID_ALIGNMENT: f64 = 0.9;
/// HUD blink sample rate.
pub const BLINK_RATE: f64 = 10.0;
/// HUD blink bit.
pub const BLINK_BIT: i64 = 8;
/// Capture blink window.
pub const CAPTURE_BLINK_WINDOW: f64 = 5.0;
/// Location candidate range.
pub const LOCATION_RANGE: f64 = 1024.0;
/// Ghost code minimum.
pub const GHOST_CODE_MIN: i32 = 10000;

/// `techNames` table (`presentation.ts`): classname to display name.
pub const TECH_NAMES: [(&str, &str); 4] = [
    ("item_tech1", "Disruptor Shield"),
    ("item_tech2", "Power Amplifier"),
    ("item_tech3", "Time Accel"),
    ("item_tech4", "AutoDoc"),
];

/// `ctfTech`: first held tech classname in table order (`None` if none).
pub fn ctf_tech_first(held: [bool; 4]) -> Option<&'static str> {
    held.iter()
        .position(|held| *held)
        .map(|index| TECH_NAMES[index].0)
}

/// `ctfTech` display name for a classname (`None` when unknown).
pub fn ctf_tech_name(classname: &str) -> Option<&'static str> {
    TECH_NAMES
        .iter()
        .find(|entry| entry.0 == classname)
        .map(|entry| entry.1)
}

/// Scoreboard layout cap (`layout.length + text.length >= 1000`).
pub const SCOREBOARD_LAYOUT_CAP: usize = 1000;
/// Scoreboard row count per team (16 iterations).
pub const SCOREBOARD_ROWS: usize = 16;
/// Scoreboard stats print cap.
pub const STATS_CAP: usize = 1399;
/// `sayTeam` output cap.
pub const SAY_TEAM_CAP: usize = 1023;

/// Scoreboard row (`Q2CtfScoreRow`).
#[derive(Clone, Debug, PartialEq)]
pub struct ScoreRow {
    pub slot: i32,
    pub name: String,
    pub score: i32,
    pub ping: i32,
    pub carried_flag: Option<i32>,
}

/// Team rows: players on `team` sorted by score descending, then slot.
/// Each entry is `(team, slot, name, score, ping, carried_flag)`.
pub fn scoreboard_rows(players: &[(i32, i32, String, i32, i32, Option<i32>)], team: i32) -> Vec<ScoreRow> {
    let mut rows: Vec<ScoreRow> = players
        .iter()
        .filter(|entry| entry.0 == team)
        .map(|entry| ScoreRow {
            slot: entry.1,
            name: entry.2.clone(),
            score: entry.3,
            ping: entry.4.min(999),
            carried_flag: entry.5,
        })
        .collect();
    rows.sort_by(|a, b| b.score.cmp(&a.score).then(a.slot.cmp(&b.slot)));
    rows
}

/// Scoreboard header (`totals[0]/red` left, `totals[1]/blue` right).
pub fn scoreboard_header(red_total: i32, red_len: usize, blue_total: i32, blue_len: usize) -> String {
    format!(
        "if 24 xv 8 yv 8 pic 24 endif xv 40 yv 28 string \"{:>4}/{:<3}\" xv 98 yv 12 num 2 18 if 25 xv 168 yv 8 pic 25 endif xv 200 yv 28 string \"{:>4}/{:<3}\" xv 256 yv 12 num 2 20 ",
        red_total, red_len, blue_total, blue_len
    )
}

/// Append one scoreboard fragment when under the layout cap.
pub fn scoreboard_append(layout: &mut String, text: &str) -> bool {
    if layout.len() + text.len() >= SCOREBOARD_LAYOUT_CAP {
        return false;
    }
    layout.push_str(text);
    true
}

/// `joinMenu` lock: match-locked pregame/game phases hide team joins.
pub fn join_menu_locked(match_lock: bool, phase: &str) -> bool {
    match_lock && (phase == "pregame" || phase == "game")
}

/// `joinMenu` action for a side (`None` when locked or force-joined away).
pub fn join_menu_action(locked: bool, force_join: &str, team: i32) -> Option<&'static str> {
    if locked {
        return None;
    }
    if team == 1 && force_join == "blue" {
        return None;
    }
    if team == 2 && force_join == "red" {
        return None;
    }
    Some(if team == 1 { "join-red" } else { "join-blue" })
}

/// `joinMenu` match-request gate (competition set and no phase).
pub fn join_menu_match(competition: i32, phase: &str) -> Option<&'static str> {
    if competition != 0 && phase == "none" {
        Some("match")
    } else {
        None
    }
}

/// `stats`: ghost table header.
pub const STATS_HEADER: &str = "Name             Frags Deaths Caps Base Carrier\n";

/// `stats`: one ghost line (`name` truncated to 16, padded to 16).
pub fn stats_ghost_line(name: &str, kills: i32, deaths: i32, captures: i32, base_defense: i32, carrier_defense: i32) -> String {
    let truncated: String = name.chars().take(16).collect();
    format!(
        "{:<16} {} {} {} {} {}\n",
        truncated, kills, deaths, captures, base_defense, carrier_defense
    )
}

/// `sayTeam` quote strip: leading `"` and/or trailing `"` removed.
pub fn say_team_strip_quotes(words: &str) -> &str {
    let mut s = words;
    if s.starts_with('"') {
        s = &s[1..];
    }
    if s.ends_with('"') {
        s = &s[..s.len() - 1];
    }
    s
}

/// `sayTeam` expansion dispatch for one `%x` code (`l/a/h/t/w/n`, else
/// the character itself).
pub fn say_team_expand_code(code: char, location: &str, armor: &str, health: &str, tech: &str, weapon: &str, sight: &str) -> String {
    match code.to_ascii_lowercase() {
        'l' => location.to_string(),
        'a' => armor.to_string(),
        'h' => health.to_string(),
        't' => tech.to_string(),
        'w' => weapon.to_string(),
        'n' => sight.to_string(),
        other => other.to_string(),
    }
}

/// `location` vertical tag: above / below / near.
pub fn location_where(delta: [f64; 3]) -> &'static str {
    if delta[2].abs() > delta[0].abs() && delta[2].abs() > delta[1].abs() {
        if delta[2] > 0.0 {
            "above"
        } else {
            "below"
        }
    } else {
        "near"
    }
}

/// `location` water check: point contents bit mask 56.
pub fn location_in_water(contents: i32) -> bool {
    (contents & 56) != 0
}

/// `location` team tag: closer flag base wins; tie gives no tag.
pub fn location_team_tag(red_dist: f64, blue_dist: f64) -> &'static str {
    if red_dist < blue_dist {
        "red "
    } else if blue_dist < red_dist {
        "blue "
    } else {
        ""
    }
}

/// ID trace: a player body hit resolves directly.
pub fn id_direct(hit_player: bool) -> Option<bool> {
    if hit_player {
        Some(true)
    } else {
        None
    }
}

/// ID alignment winner: dot above the current best and visible.
pub fn id_beats(dot: f64, best: f64, visible: bool) -> bool {
    visible && dot > best
}

/// HUD blink bit: trunc(now * 10) & 8.
pub fn blink_bit(now: f64) -> i64 {
    (now * BLINK_RATE).trunc() as i64 & BLINK_BIT
}

/// Blink team: capture within 5s and blink set.
pub fn blink_team(last_capture: Option<f64>, now: f64, blink: i64, team: i32) -> Option<i32> {
    match last_capture {
        Some(capture) => {
            if now - capture < CAPTURE_BLINK_WINDOW && blink != 0 {
                Some(team)
            } else {
                None
            }
        }
        None => None,
    }
}

/// Location sort: visible first, then priority (if visible), then distance.
pub fn location_cmp(a: (bool, i32, f64), b: (bool, i32, f64)) -> std::cmp::Ordering {
    b.0.cmp(&a.0)
        .then(if a.0 {
            a.1.cmp(&b.1)
        } else {
            std::cmp::Ordering::Equal
        })
        .then(a.2.total_cmp(&b.2))
}

/// Location within range.
pub fn location_in_range(distance: f64) -> bool {
    distance <= LOCATION_RANGE
}

/// Location fallback.
pub fn location_fallback() -> &'static str {
    "nowhere"
}

#[cfg(test)]
mod q2_ctf_presentation_tests {
    use super::*;

    #[test]
    fn id_and_blink() {
        assert_eq!(ID_DISTANCE, 1024.0);
        assert_eq!(ID_ALIGNMENT, 0.9);
        assert_eq!(id_direct(true), Some(true));
        assert_eq!(id_direct(false), None);
        assert!(id_beats(0.95, 0.9, true));
        assert!(!id_beats(0.85, 0.9, true));
        assert!(!id_beats(0.95, 0.9, false));
        assert_eq!(blink_bit(0.85), 8);
        assert_eq!(blink_bit(0.75), 0);
        assert_eq!(blink_team(Some(10.0), 12.0, 8, 1), Some(1));
        assert_eq!(blink_team(Some(10.0), 16.0, 8, 1), None);
        assert_eq!(blink_team(Some(10.0), 12.0, 0, 2), None);
        assert_eq!(blink_team(None, 12.0, 8, 1), None);
    }

    #[test]
    fn locations() {
        assert!(location_in_range(1024.0));
        assert!(!location_in_range(1025.0));
        assert_eq!(location_fallback(), "nowhere");
        let near_visible = (true, 4, 100.0);
        let far_visible = (true, 1, 900.0);
        assert_eq!(
            location_cmp(near_visible, far_visible),
            std::cmp::Ordering::Greater
        );
        let near_hidden = (false, 1, 50.0);
        assert_eq!(
            location_cmp(near_visible, near_hidden),
            std::cmp::Ordering::Less
        );
        let same_priority = (true, 4, 200.0);
        let other_priority = (true, 4, 100.0);
        assert_eq!(
            location_cmp(same_priority, other_priority),
            std::cmp::Ordering::Greater
        );
        assert_eq!(GHOST_CODE_MIN, 10000);
        assert_eq!(BLINK_BIT, 8);
    }
}
