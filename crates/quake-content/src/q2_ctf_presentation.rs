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
