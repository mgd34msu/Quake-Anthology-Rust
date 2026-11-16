// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 CTF presentation kernels. Pure core of
//! `src/content/q2/multiplayer/ctf/presentation.ts`: scoreboard layout,
//! player ID, HUD blinking, location text, team say expansion, join
//! menu, and ghost stats.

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

/// `locations` table (`presentation.ts`): classname to priority.
pub const LOCATIONS: [(&str, i32); 24] = [
    ("item_flag_team1", 1),
    ("item_flag_team2", 1),
    ("item_quad", 2),
    ("item_invulnerability", 2),
    ("weapon_bfg", 3),
    ("weapon_railgun", 4),
    ("weapon_rocketlauncher", 4),
    ("weapon_hyperblaster", 4),
    ("weapon_chaingun", 4),
    ("weapon_grenadelauncher", 4),
    ("weapon_machinegun", 4),
    ("weapon_supershotgun", 4),
    ("weapon_shotgun", 4),
    ("item_power_screen", 5),
    ("item_power_shield", 5),
    ("item_armor_body", 6),
    ("item_armor_combat", 6),
    ("item_armor_jacket", 6),
    ("item_silencer", 7),
    ("item_breather", 7),
    ("item_enviro", 7),
    ("item_adrenaline", 7),
    ("item_bandolier", 8),
    ("item_pack", 8),
];

/// `location` candidate priority (`None` when classname unlisted).
pub fn location_priority(classname: &str) -> Option<i32> {
    LOCATIONS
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

/// Scoreboard team totals (`totals`): summed row scores.
pub fn scoreboard_totals(red: &[ScoreRow], blue: &[ScoreRow]) -> (i32, i32) {
    (
        red.iter().map(|row| row.score).sum(),
        blue.iter().map(|row| row.score).sum(),
    )
}

/// `scoreboard` row fragment at column `x`; enemy flag icon when carried.
pub fn scoreboard_row_text(x: i32, index: usize, row: &ScoreRow, enemy: i32) -> String {
    let y = 42 + index * 8;
    let mut text = format!("ctf {} {} {} {} {} ", x, y, row.slot, row.score, row.ping);
    if row.carried_flag == Some(enemy) {
        text += &format!("xv {} yv {} picn sbfctf{} ", x + 56, y, enemy);
    }
    text
}

/// `scoreboard` spectator header row: below the taller shown column.
pub fn scoreboard_spectator_y(red_shown: usize, blue_shown: usize) -> usize {
    (red_shown.max(blue_shown) + 1) * 8 + 42
}

/// `scoreboard` full layout: header, 16 rows per team under the 1000
/// cap, two-column spectators, and `..and N more` overflow lines.
pub fn scoreboard_layout(red: &[ScoreRow], blue: &[ScoreRow], spectators: &[ScoreRow]) -> String {
    let totals = scoreboard_totals(red, blue);
    let mut layout = scoreboard_header(totals.0, red.len(), totals.1, blue.len());
    let mut red_shown = 0usize;
    let mut blue_shown = 0usize;
    for index in 0..SCOREBOARD_ROWS {
        for (rows, x, enemy) in [(red, 0_i32, 2_i32), (blue, 160, 1)] {
            if let Some(row) = rows.get(index) {
                let text = scoreboard_row_text(x, index, row, enemy);
                if scoreboard_append(&mut layout, &text) {
                    if x == 0 {
                        red_shown += 1;
                    } else {
                        blue_shown += 1;
                    }
                }
            }
        }
    }
    let mut y = scoreboard_spectator_y(red_shown, blue_shown);
    if !spectators.is_empty()
        && scoreboard_append(&mut layout, &format!("xv 0 yv {} string2 \"Spectators\" ", y))
    {
        y += 8;
        for (index, row) in spectators.iter().enumerate() {
            scoreboard_append(
                &mut layout,
                &format!(
                    "ctf {} {} {} {} {} ",
                    (index % 2) * 160,
                    y + (index / 2) * 8,
                    row.slot,
                    row.score,
                    row.ping
                ),
            );
        }
    }
    for (total, shown, x) in [(red.len(), red_shown, 8), (blue.len(), blue_shown, 168)] {
        if total > shown {
            scoreboard_append(
                &mut layout,
                &format!(
                    "xv {} yv {} string \"..and {} more\" ",
                    x,
                    42 + shown * 8,
                    total - shown
                ),
            );
        }
    }
    layout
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

/// `joinMenu` title.
pub const JOIN_MENU_TITLE: &str = "ThreeWave Capture the Flag";

/// `joinMenu` entry: label plus nullable action.
#[derive(Clone, Debug, PartialEq)]
pub struct JoinMenuEntry {
    pub label: String,
    pub action: Option<&'static str>,
}

/// `joinMenu` team counts over player teams (red, blue).
pub fn join_menu_counts(teams: &[i32]) -> (usize, usize) {
    (
        teams.iter().filter(|team| **team == 1).count(),
        teams.iter().filter(|team| **team == 2).count(),
    )
}

/// `joinMenu` entries in menu order.
pub fn join_menu_entries(locked: bool, force_join: &str, competition: i32, phase: &str, red_count: usize, blue_count: usize) -> Vec<JoinMenuEntry> {
    vec![
        JoinMenuEntry {
            label: format!("Join Red Team ({})", red_count),
            action: join_menu_action(locked, force_join, 1),
        },
        JoinMenuEntry {
            label: format!("Join Blue Team ({})", blue_count),
            action: join_menu_action(locked, force_join, 2),
        },
        JoinMenuEntry {
            label: "Chase Camera".to_string(),
            action: Some("chase"),
        },
        JoinMenuEntry {
            label: "Credits".to_string(),
            action: Some("credits"),
        },
        JoinMenuEntry {
            label: "Request match".to_string(),
            action: join_menu_match(competition, phase),
        },
        JoinMenuEntry {
            label: "Close".to_string(),
            action: Some("close"),
        },
    ]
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

/// `slice(0, cap)` truncated on a char boundary.
fn capped(mut text: String, cap: usize) -> String {
    if text.len() > cap {
        let mut end = cap;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
    }
    text
}

/// `stats`: header plus ghost lines capped at 1399. Each ghost is
/// `(name, kills, deaths, captures, base_defense, carrier_defense)`.
pub fn stats_text(ghosts: &[(&str, i32, i32, i32, i32, i32)]) -> String {
    let mut text = STATS_HEADER.to_string();
    for ghost in ghosts {
        text += &stats_ghost_line(ghost.0, ghost.1, ghost.2, ghost.3, ghost.4, ghost.5);
    }
    capped(text, STATS_CAP)
}

/// `sayTeam` quote strip: a leading `"` removes it and a trailing `"`.
pub fn say_team_strip_quotes(words: &str) -> &str {
    if !words.starts_with('"') {
        return words;
    }
    let end = if words.len() > 1 && words.ends_with('"') {
        words.len() - 1
    } else {
        words.len()
    };
    &words[1..end]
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
        _ => code.to_string(),
    }
}

/// `sayTeam` `%h`: `dead` at or below zero, else `N health`.
pub fn say_team_health(health: i32) -> String {
    if health <= 0 {
        "dead".to_string()
    } else {
        format!("{} health", health)
    }
}

/// `sayTeam` `%t`: `the <tech name>`, or `no powerup` when none held.
pub fn say_team_tech(classname: Option<&str>) -> String {
    match classname.and_then(|classname| ctf_tech_name(classname)) {
        Some(name) => format!("the {}", name),
        None => "no powerup".to_string(),
    }
}

/// `sayTeam` `%w`: item display name, weapon id fallback, or `none`.
pub fn say_team_weapon(weapon: Option<&str>, item_name: Option<&str>) -> String {
    match weapon {
        None => "none".to_string(),
        Some(weapon) => item_name.unwrap_or(weapon).to_string(),
    }
}

/// `sayTeam` armor powered segment: needs a powered kind and cells.
pub fn say_team_armor_power(powered_kind: &str, cells: i32) -> String {
    if powered_kind != "none" && cells > 0 {
        format!(
            "Power {} with {} cells",
            if powered_kind == "screen" { "Screen" } else { "Shield" },
            cells
        )
    } else {
        String::new()
    }
}

/// `sayTeam` armor conventional segment (`q2` names its armor item).
pub fn say_team_armor_regular(kind: &str, points: i32, item_name: Option<&str>) -> String {
    if kind == "none" || points <= 0 {
        String::new()
    } else if kind == "q2" {
        format!("{} units of {}", points, item_name.unwrap_or("armor"))
    } else {
        format!("{} armor", points)
    }
}

/// `sayTeam` `%a`: armor segments joined by ` and `, else `no armor`.
pub fn say_team_armor(has_armor: bool, powered_kind: &str, cells: i32, regular_kind: &str, regular_points: i32, regular_name: Option<&str>) -> String {
    if !has_armor {
        return "no armor".to_string();
    }
    let parts: Vec<String> = vec![
        say_team_armor_power(powered_kind, cells),
        say_team_armor_regular(regular_kind, regular_points, regular_name),
    ]
    .into_iter()
    .filter(|part| !part.is_empty())
    .collect();
    if parts.is_empty() {
        "no armor".to_string()
    } else {
        parts.join(" and ")
    }
}

/// `sayTeam` `%n`: seen names as `a, b and c` (`no one` when empty).
pub fn say_team_sight(names: &[&str]) -> String {
    match names.len() {
        0 => "no one".to_string(),
        1 => names[0].to_string(),
        _ => format!(
            "{} and {}",
            names[..names.len() - 1].join(", "),
            names[names.len() - 1]
        ),
    }
}

/// `sayTeam` expansion loop over quote-stripped words: `%x` expands
/// (cached per lowercased code), a trailing or newline-followed `%`
/// stays literal, and output stops growing at the 1023 cap.
pub fn say_team_expand(words: &str, location: &str, armor: &str, health: &str, tech: &str, weapon: &str, sight: &str) -> String {
    let chars: Vec<char> = words.chars().collect();
    let mut expansions = std::collections::HashMap::new();
    let mut text = String::new();
    let mut index = 0;
    while index < chars.len() && text.len() < SAY_TEAM_CAP {
        let character = chars[index];
        let next = chars.get(index + 1).copied();
        if character != '%' || next.is_none() || next == Some('\n') {
            text.push(character);
            index += 1;
            continue;
        }
        let next = next.unwrap();
        let expanded = expansions
            .entry(next.to_ascii_lowercase())
            .or_insert_with(|| {
                say_team_expand_code(next, location, armor, health, tech, weapon, sight)
            })
            .clone();
        text.push_str(&expanded);
        index += 2;
    }
    capped(text, SAY_TEAM_CAP)
}

/// `sayTeam` chat line sent to each same-team recipient.
pub fn say_team_line(name: &str, text: &str) -> String {
    format!("({}): {}\n", name, text)
}

/// `sayTeam` recipient gate: known state on the speaker's team.
pub fn say_team_recipient(recipient_team: Option<i32>, speaker_team: i32) -> bool {
    recipient_team == Some(speaker_team)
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

/// `location` team tag gates: a duplicate classname exists and both
/// flag bases are known (distances are from the picked candidate).
pub fn location_team_tag_gated(duplicate: bool, red_dist: Option<f64>, blue_dist: Option<f64>) -> &'static str {
    match (duplicate, red_dist, blue_dist) {
        (true, Some(red), Some(blue)) => location_team_tag(red, blue),
        _ => "",
    }
}

/// `location` water sample point: origin offset by bounds min z + 1.
pub fn location_water_point(origin: [f64; 3], bounds_min_z: f64) -> [f64; 3] {
    [origin[0], origin[1], origin[2] + bounds_min_z + 1.0]
}

/// `location` water prefix for contents at the sample point.
pub fn location_water_prefix(contents: i32) -> &'static str {
    if location_in_water(contents) {
        "in the water "
    } else {
        ""
    }
}

/// `location` display name: item name, else the classname itself.
pub fn location_item_name<'a>(item_name: Option<&'a str>, classname: &'a str) -> &'a str {
    item_name.unwrap_or(classname)
}

/// `location` final text for the picked candidate (`delta` is the
/// viewer origin minus the candidate origin).
pub fn location_text(contents: i32, delta: [f64; 3], team_tag: &str, item_name: Option<&str>, classname: &str) -> String {
    format!(
        "{}{} the {}{}",
        location_water_prefix(contents),
        location_where(delta),
        team_tag,
        location_item_name(item_name, classname)
    )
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

/// `identify` trace mask (bounds `None`, viewer ignored host-side).
pub const ID_TRACE_MASK: i32 = 3;

/// `identify` trace end: origin plus forward scaled to `ID_DISTANCE`.
pub fn id_trace_end(origin: [f64; 3], forward: [f64; 3]) -> [f64; 3] {
    [
        origin[0] + forward[0] * ID_DISTANCE,
        origin[1] + forward[1] * ID_DISTANCE,
        origin[2] + forward[2] * ID_DISTANCE,
    ]
}

/// `identify` alignment: dot of forward with the hypot-normalized
/// delta to the candidate (zero delta gives 0).
pub fn id_alignment(forward: [f64; 3], delta: [f64; 3]) -> f64 {
    let magnitude = delta[0].hypot(delta[1]).hypot(delta[2]);
    if magnitude == 0.0 {
        return 0.0;
    }
    let scale = 1.0 / magnitude;
    forward[0] * (delta[0] * scale) + forward[1] * (delta[1] * scale) + forward[2] * (delta[2] * scale)
}

/// `identify` winner over eligible `(actor, alignment, visible)`
/// candidates, starting from the `ID_ALIGNMENT` threshold.
pub fn id_pick(candidates: &[(i32, f64, bool)]) -> Option<i32> {
    let mut best = None;
    let mut alignment = ID_ALIGNMENT;
    for candidate in candidates {
        if id_beats(candidate.1, alignment, candidate.2) {
            best = Some(candidate.0);
            alignment = candidate.1;
        }
    }
    best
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

/// `hud` ID target: the identify result only when ID view is on.
pub fn hud_id_target(id_view: bool, identified: Option<i32>) -> Option<i32> {
    if id_view {
        identified
    } else {
        None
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

/// `location` candidate filter: listed and within range, by priority.
pub fn location_candidate_priority(classname: &str, distance: f64) -> Option<i32> {
    if location_in_range(distance) {
        location_priority(classname)
    } else {
        None
    }
}

/// `location` picked candidate index: first of `(visible, priority,
/// distance)` candidates in `location_cmp` order (ties keep input order).
pub fn location_best_index(candidates: &[(bool, i32, f64)]) -> Option<usize> {
    let mut order: Vec<usize> = (0..candidates.len()).collect();
    order.sort_by(|a, b| location_cmp(candidates[*a], candidates[*b]));
    order.first().copied()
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
