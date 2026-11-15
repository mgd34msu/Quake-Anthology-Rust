// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 arena client kernels. Pure core of
//! `src/content/q3/team-arena/client-admission.ts` (userinfo/name parsing)
//! and `client-effects.ts` (speed/ammo-regen rules).

/// Clean client name: strip controls/;/backslash/quote, truncate to 40.
pub fn clean_client_name(input: &str) -> String {
    input.chars()
        .filter(|c| !c.is_control() && *c != ';' && *c != '\\' && *c != '"')
        .take(40)
        .collect()
}
/// Userinfo value lookup: `key\value\key\value` pairs, first
/// ASCII case-insensitive key match wins.
pub fn info_value(info: &str, wanted: &str) -> String {
    let wanted = wanted.to_lowercase();
    let body = info.strip_prefix('\\').unwrap_or(info);
    let mut segments = body.split('\\');
    loop {
        let key = match segments.next() {
            Some(key) => key,
            None => return String::new(),
        };
        let value = segments.next().unwrap_or("");
        if key.to_lowercase() == wanted {
            return value.to_string();
        }
    }
}
/// Client speed multiplier: scout 1.5 else haste 1.3 else 1.
pub fn speed_multiplier(scout: bool, haste: bool) -> f64 {
    if scout {
        1.5
    } else if haste {
        1.3
    } else {
        1.0
    }
}
/// Ammo regeneration rules: (weapon, max, increment, time ms).
pub const AMMO_REGEN: [(&str, i32, i32, i32); 11] = [
    ("WP_MACHINEGUN", 50, 4, 1000),
    ("WP_SHOTGUN", 10, 1, 1500),
    ("WP_GRENADE_LAUNCHER", 10, 1, 2000),
    ("WP_ROCKET_LAUNCHER", 10, 1, 1750),
    ("WP_LIGHTNING", 50, 5, 1500),
    ("WP_RAILGUN", 10, 1, 1750),
    ("WP_PLASMAGUN", 50, 5, 1500),
    ("WP_BFG", 10, 1, 4000),
    ("WP_NAILGUN", 10, 1, 1250),
    ("WP_PROX_LAUNCHER", 5, 1, 2000),
    ("WP_CHAINGUN", 100, 5, 1000),
];
/// Ammo regen rule lookup.
pub fn ammo_regen(weapon: &str) -> Option<(&'static str, i32, i32, i32)> {
    AMMO_REGEN.iter().find(|entry| entry.0 == weapon).copied()
}
/// Step regeneration: (elapsed, added).
pub fn step_regen(rule_time: i32, max: i32, increment: i32, count: i32, msec: i32, elapsed: i32) -> (i32, Option<i32>) {
    let mut elapsed = elapsed.wrapping_add(msec);
    if count >= max {
        elapsed = 0;
    }
    if elapsed < rule_time {
        return (elapsed, None);
    }
    while elapsed >= rule_time {
        elapsed -= rule_time;
    }
    (elapsed, Some((count + increment).min(max)))
}

#[cfg(test)]
mod q3arena_client_tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(clean_client_name("Alice"), "Alice");
        assert_eq!(clean_client_name("a;b\"\\\x01c"), "abc");
        assert_eq!(clean_client_name(&"x".repeat(50)).len(), 40);
        assert_eq!(clean_client_name(""), "");
    }

    #[test]
    fn info() {
        assert_eq!(info_value("name\\Alice\\team\\2\\", "name"), "Alice");
        assert_eq!(info_value("name\\Alice\\team\\2\\", "TEAM"), "2");
        assert_eq!(info_value("score\\10\\", "missing"), "");
        assert_eq!(info_value("xxx\\Az\\", "xxx"), "Az");
        assert_eq!(info_value("name\\A\\X\\", "xxx"), "");
    }

    #[test]
    fn speeds() {
        assert_eq!(speed_multiplier(true, true), 1.5);
        assert_eq!(speed_multiplier(false, true), 1.3);
        assert_eq!(speed_multiplier(false, false), 1.0);
    }

    #[test]
    fn regen() {
        assert_eq!(AMMO_REGEN.len(), 11);
        assert_eq!(ammo_regen("WP_SHOTGUN"), Some(("WP_SHOTGUN", 10, 1, 1500)));
        assert_eq!(ammo_regen("WP_BFG"), Some(("WP_BFG", 10, 1, 4000)));
        assert_eq!(ammo_regen("WP_LG"), None);
        let (elapsed, added) = step_regen(1000, 50, 4, 10, 1000, 0);
        assert_eq!(elapsed, 0);
        assert_eq!(added, Some(14));
    }
}
