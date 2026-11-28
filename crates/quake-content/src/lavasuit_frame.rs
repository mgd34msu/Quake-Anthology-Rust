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
