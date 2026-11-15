// SPDX-License-Identifier: GPL-2.0-or-later
//! MG3 lava suit frame decisions.
//! Port of the pure timing rules of
//! `src/content/q1/addons/items/lavasuit.ts` (`mg3LavaSuitFrame`).

/// Lava suit frame action.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LavaSuitFrame {
    None,
    Warn,
    Effect,
    Reset,
}

/// Decide the per-frame lava suit action.
///
/// A suit expiring within 3 seconds warns once (first time), then only
/// effects, and resets when expired.
pub fn lava_suit_frame(expires: f64, warning: f64, current_time: f64) -> LavaSuitFrame {
    if expires == 0.0 {
        return LavaSuitFrame::None;
    }
    let near_expiry = expires < current_time + 3.0;
    if near_expiry && warning == 1.0 {
        return LavaSuitFrame::Warn;
    }
    if near_expiry && warning < current_time {
        return LavaSuitFrame::Effect;
    }
    if expires <= current_time {
        LavaSuitFrame::Reset
    } else {
        LavaSuitFrame::None
    }
}

/// Reset value written after the suit expires.
pub const RESET_EXPIRES: f64 = 0.0;

/// Pickup duration granted by the touch handler.
pub const PICKUP_DURATION: f64 = 30.0;

/// Respawn delay: 2.5s coop, 60s deathmatch, otherwise the entity wait.
pub fn respawn_delay(coop: bool, deathmatch: i64, wait: f64) -> f64 {
    if coop {
        2.5
    } else if deathmatch != 0 {
        60.0
    } else {
        wait
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_suit_no_action() {
        assert_eq!(lava_suit_frame(0.0, 0.0, 100.0), LavaSuitFrame::None);
    }

    #[test]
    fn warns_once_near_expiry() {
        // Expires at 100, now 98: within 3s, first warning.
        assert_eq!(lava_suit_frame(100.0, 1.0, 98.0), LavaSuitFrame::Warn);
    }

    #[test]
    fn effects_after_warning() {
        // Warned at 98, now 98.5 with warning stamped at 99.
        assert_eq!(lava_suit_frame(100.0, 99.0, 98.5), LavaSuitFrame::None);
        // Later, warning is in the past: effect-only.
        assert_eq!(lava_suit_frame(100.0, 99.0, 99.5), LavaSuitFrame::Effect);
    }

    #[test]
    fn resets_when_expired() {
        // Warning stamp at/after now and already expired: reset.
        assert_eq!(lava_suit_frame(100.0, 100.5, 100.5), LavaSuitFrame::Reset);
    }

    #[test]
    fn pickup_and_respawn() {
        assert_eq!(PICKUP_DURATION, 30.0);
        assert_eq!(respawn_delay(true, 0, 20.0), 2.5);
        assert_eq!(respawn_delay(false, 1, 20.0), 60.0);
        assert_eq!(respawn_delay(false, 0, 20.0), 20.0);
        assert_eq!(RESET_EXPIRES, 0.0);
    }
}
