// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 rerelease campaign + goals kernels. Pure core of
//! `src/content/q2/rerelease/campaign.ts` and `goals.ts`.

/// Max tracked levels per unit.
pub const MAX_LEVELS: usize = 8;
/// Hub-map reset marker.
pub const HUB_RESET: i32 = 0;
/// Help text cap.
pub const HELP_TEXT_CAP: usize = 511;
/// Help icon blink: visible in the first 500ms of each second.
pub const HELP_ICON_WINDOW: f64 = 500.0;
/// Help flag route: slot 1 primary, slot 2 secondary.
pub const HELP_SLOT_PRIMARY: i32 = 1;
pub const HELP_SLOT_SECONDARY: i32 = 2;
/// Unvisited level order keys.
pub const ORDER_UNNAMED: i32 = 10;
pub const ORDER_NAMED: i32 = 9;

/// Campaign level entry: (map, name, visit_order).
pub struct LevelEntry {
    pub map: String,
    pub name: String,
    pub visit_order: i32,
}

/// Max level capacity check.
pub fn level_capacity(size: usize) -> bool {
    size >= MAX_LEVELS
}

/// Report ordering: visited first, then named, then unnamed.
pub fn report_order(visit_order: i32, named: bool) -> i32 {
    if visit_order != 0 {
        visit_order
    } else if named {
        ORDER_NAMED
    } else {
        ORDER_UNNAMED
    }
}

/// Next visit order (1-based after the current maximum).
pub fn next_visit_order(maximum: i32) -> i32 {
    maximum.max(0) + 1
}

/// Coop lives after a level enter: +1 up to the cap.
pub fn coop_lives(lives: i32, cap: i32) -> i32 {
    (lives + 1).min(cap + 1)
}

/// Destination map from a target_changelevel `map` value: after `+`,
/// cut at `$`.
pub fn destination_map(value: &str) -> Option<String> {
    let plus = value.find('+')?;
    let after = &value[plus + 1..];
    if after.contains(".cin") || after.contains(".pcx") || after.contains('*') {
        return None;
    }
    let map = after.split('$').next().unwrap_or("");
    if map.is_empty() {
        None
    } else {
        Some(map.to_string())
    }
}

/// Help message truncation to 511 chars.
pub fn help_text(message: &str) -> String {
    message.chars().take(HELP_TEXT_CAP).collect()
}

/// Help slot from spawnflags: bit 1 -> primary.
pub fn help_slot(spawnflags: i32) -> i32 {
    if (spawnflags & 1) != 0 {
        HELP_SLOT_PRIMARY
    } else {
        HELP_SLOT_SECONDARY
    }
}

/// Help icon visibility: blink window in the current second.
pub fn help_icon_visible(now: f64) -> bool {
    ((now * 1000.0).trunc() as i64 % 1000) < 500
}

/// Help chime: pc_up while helpChanged is 1..=3.
pub fn help_chime(help_changed: i32) -> bool {
    (1..=3).contains(&help_changed)
}

/// Mission status icon: helpChanged 1..=2 blinking.
pub fn status_icon_visible(help_changed: i32, now: f64) -> bool {
    (1..=2).contains(&help_changed) && help_icon_visible(now)
}

#[cfg(test)]
mod q2_rerelease_campaign_tests {
    use super::*;

    #[test]
    fn campaign() {
        assert_eq!(MAX_LEVELS, 8);
        assert!(level_capacity(8));
        assert!(!level_capacity(7));
        assert_eq!(report_order(3, false), 3);
        assert_eq!(report_order(0, true), 9);
        assert_eq!(report_order(0, false), 10);
        assert_eq!(next_visit_order(0), 1);
        assert_eq!(next_visit_order(5), 6);
        assert_eq!(coop_lives(2, 3), 3);
        assert_eq!(coop_lives(5, 3), 4);
        assert_eq!(destination_map("hub+base1$abc"), Some("base1".to_string()));
        assert_eq!(destination_map("hub+intro.cin"), None);
        assert_eq!(destination_map("hub+*self"), None);
        assert_eq!(destination_map("hub"), None);
        assert_eq!(destination_map("hub+"), None);
    }

    #[test]
    fn goals() {
        assert_eq!(HELP_TEXT_CAP, 511);
        assert_eq!(help_text(&"x".repeat(600)).chars().count(), 511);
        assert_eq!(help_slot(1), 1);
        assert_eq!(help_slot(0), 2);
        assert!(help_icon_visible(10.25));
        assert!(!help_icon_visible(10.75));
        assert!(help_chime(1));
        assert!(help_chime(3));
        assert!(!help_chime(4));
        assert!(!help_chime(0));
        assert!(status_icon_visible(1, 10.25));
        assert!(!status_icon_visible(3, 10.25));
        assert!(!status_icon_visible(1, 10.75));
    }
}
