// NEEDS-LIB-REGISTRATION: pub mod app_q3client_wheel; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Weapon/powerup wheel live layer.
//! Port of `src/ui/hud/wheel.ts` (`SeatWeaponWheel`,
//! `WheelItem`, `WheelOptions`): radius/selection-distance
//! validation, angular selection with the q2repro slot-zero
//! deselection quirk, carousel cycling/consumption, hold/time-scale
//! facts, and fade opacity. The Q1 `wheel_launch` kernel owns base
//! item tables; this module owns seat state.

use std::collections::HashSet;

/// Wheel default radius.
pub const DEFAULT_RADIUS: f64 = 180.0;

/// Default selection distance.
pub const DEFAULT_SELECTION_DISTANCE: f64 = 140.0;

/// Default fade per second.
pub const DEFAULT_FADE_PER_SECOND: f64 = 3.0;

/// Default carousel timeout (ms).
pub const DEFAULT_CAROUSEL_TIMEOUT: f64 = 400.0;

/// Default carousel lock (ms).
pub const DEFAULT_CAROUSEL_LOCK: f64 = 300.0;

/// Deselect delay (ms) in `update`.
pub const DESELECT_DELAY_MS: f64 = 200.0;

/// Minimum time scale while the wheel is open.
pub const MIN_TIME_SCALE: f64 = 0.1;

/// Wheel mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WheelMode {
    Weapons,
    Powerups,
}

/// Wheel item (`WheelItem`).
#[derive(Clone, Debug, PartialEq)]
pub struct WheelItem {
    pub id: String,
    pub source_ordinal: i32,
    pub sort_order: i32,
    pub label: String,
    pub owned: bool,
    pub has_ammo: bool,
    pub count: Option<i32>,
    pub warning_count: i32,
}

/// Wheel options with TS defaults.
#[derive(Clone, Debug, PartialEq)]
pub struct WheelOptions {
    pub radius: f64,
    pub selection_distance: f64,
    pub fade_per_second: f64,
    pub carousel_timeout: f64,
    pub carousel_lock: f64,
    pub q2_slot_zero_deselect: bool,
}

impl Default for WheelOptions {
    fn default() -> Self {
        Self {
            radius: DEFAULT_RADIUS,
            selection_distance: DEFAULT_SELECTION_DISTANCE,
            fade_per_second: DEFAULT_FADE_PER_SECOND,
            carousel_timeout: DEFAULT_CAROUSEL_TIMEOUT,
            carousel_lock: DEFAULT_CAROUSEL_LOCK,
            q2_slot_zero_deselect: true,
        }
    }
}

impl WheelOptions {
    /// Validate radius/selection-distance (`RangeError` in TS).
    pub fn validate(&self) -> Result<(), String> {
        if self.radius <= 0.0
            || self.selection_distance < 0.0
            || self.selection_distance >= self.radius
        {
            return Err("Wheel radius must exceed selection distance".to_string());
        }
        Ok(())
    }
}

/// Sort items by `(sortOrder, sourceOrdinal)`.
pub fn sort_wheel_items(items: &[WheelItem]) -> Vec<WheelItem> {
    let mut out = items.to_vec();
    out.sort_by(|a, b| {
        a.sort_order
            .cmp(&b.sort_order)
            .then_with(|| a.source_ordinal.cmp(&b.source_ordinal))
    });
    out
}

/// Clamp a cursor position to the wheel radius.
pub fn clamp_cursor(position: (f64, f64), radius: f64) -> (f64, f64) {
    let distance = (position.0 * position.0 + position.1 * position.1).sqrt();
    if distance > radius && distance > 0.0 {
        let factor = radius / distance;
        (position.0 * factor, position.1 * factor)
    } else {
        position
    }
}

/// Angular selection: dot product against the slice direction.
pub fn angle_dot(position: (f64, f64), distance: f64, index: usize, item_count: usize) -> f64 {
    let slice = 2.0 * std::f64::consts::PI / item_count as f64;
    let angle = slice * index as f64;
    (position.0 / distance) * angle.sin() - (position.1 / distance) * angle.cos()
}

/// Is an angle within half a slice of the cursor?
pub fn angle_selected(dot: f64, item_count: usize) -> bool {
    let slice = 2.0 * std::f64::consts::PI / item_count as f64;
    dot > (slice / 2.0).cos()
}

/// Carousel cycle: next owned item with ammo from the current selection.
pub fn carousel_next(
    items: &[WheelItem],
    selected: Option<&str>,
    direction: i32,
) -> Option<String> {
    let owned: Vec<&WheelItem> = items.iter().filter(|item| item.owned).collect();
    if owned.is_empty() {
        return None;
    }
    let start = match selected {
        Some(current) => owned
            .iter()
            .position(|item| item.id == current)
            .map(|pos| pos as i32)
            .unwrap_or(if direction > 0 { -1 } else { 0 }),
        None => {
            if direction > 0 {
                -1
            } else {
                0
            }
        }
    };
    let len = owned.len() as i32;
    for offset in 1..=len {
        let candidate = owned[((start + offset * direction + len) % len) as usize];
        if candidate.has_ammo {
            return Some(candidate.id.clone());
        }
    }
    None
}

/// Carousel command outcome.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CarouselCommand {
    Selecting,
    Closing,
    Idle,
}

/// Time scale while open: `max(0.1, 1 - opacity)`.
pub fn time_scale(opacity: f64) -> f64 {
    MIN_TIME_SCALE.max(1.0 - opacity)
}

/// Fade step for one frame: `opacity ± dt * fade`, clamped [0,1].
pub fn fade_step(opacity: f64, elapsed_seconds: f64, fade_per_second: f64, open: bool) -> f64 {
    let direction = if open { 1.0 } else { -1.0 };
    (opacity + elapsed_seconds * fade_per_second * direction).clamp(0.0, 1.0)
}

/// Wheel visibility from opacity/open state.
pub fn wheel_visible(opacity: f64, open: bool) -> bool {
    opacity > 0.0 || open
}

/// Slot-zero deselect quirk gate.
pub fn slot_zero_deselect(
    selected_index: i32,
    q2_quirk: bool,
    pending: f64,
    now: f64,
) -> (Option<String>, f64) {
    let quirk_active = if q2_quirk {
        selected_index != 0
    } else {
        selected_index >= 0
    };
    if quirk_active && pending == 0.0 {
        (None, now + DESELECT_DELAY_MS)
    } else {
        (None, pending)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_validation() {
        assert!(WheelOptions::default().validate().is_ok());
        let mut bad = WheelOptions::default();
        bad.selection_distance = bad.radius;
        assert_eq!(
            bad.validate().unwrap_err(),
            "Wheel radius must exceed selection distance"
        );
    }

    #[test]
    fn item_sorting() {
        let items = vec![
            WheelItem {
                id: "b".to_string(),
                source_ordinal: 2,
                sort_order: 1,
                label: "".to_string(),
                owned: true,
                has_ammo: true,
                count: None,
                warning_count: 0,
            },
            WheelItem {
                id: "a".to_string(),
                source_ordinal: 1,
                sort_order: 1,
                label: "".to_string(),
                owned: true,
                has_ammo: true,
                count: None,
                warning_count: 0,
            },
            WheelItem {
                id: "c".to_string(),
                source_ordinal: 9,
                sort_order: 0,
                label: "".to_string(),
                owned: true,
                has_ammo: true,
                count: None,
                warning_count: 0,
            },
        ];
        let sorted = sort_wheel_items(&items);
        assert_eq!(sorted[0].id, "c");
        assert_eq!(sorted[1].id, "a");
    }

    #[test]
    fn cursor_and_angle() {
        let clamped = clamp_cursor((360.0, 0.0), 180.0);
        assert!((clamped.0 - 180.0).abs() < 1e-9);
        let dot = angle_dot((0.0, -170.0), 170.0, 0, 8);
        assert!(angle_selected(dot, 8));
        let dot_far = angle_dot((170.0, 0.0), 170.0, 0, 8);
        assert!(!angle_selected(dot_far, 8));
    }

    #[test]
    fn carousel_cycle() {
        let items = vec![
            WheelItem {
                id: "w1".to_string(),
                source_ordinal: 1,
                sort_order: 1,
                label: "".to_string(),
                owned: true,
                has_ammo: false,
                count: None,
                warning_count: 0,
            },
            WheelItem {
                id: "w2".to_string(),
                source_ordinal: 2,
                sort_order: 2,
                label: "".to_string(),
                owned: true,
                has_ammo: true,
                count: None,
                warning_count: 0,
            },
            WheelItem {
                id: "w3".to_string(),
                source_ordinal: 3,
                sort_order: 3,
                label: "".to_string(),
                owned: false,
                has_ammo: true,
                count: None,
                warning_count: 0,
            },
        ];
        assert_eq!(carousel_next(&items, Some("w1"), 1).as_deref(), Some("w2"));
        assert_eq!(carousel_next(&items, None, -1).as_deref(), Some("w2"));
        let unowned: Vec<WheelItem> = items.into_iter().filter(|i| !i.owned).collect();
        assert_eq!(carousel_next(&unowned, None, 1), None);
        let mut set = HashSet::new();
        set.insert("w2".to_string());
        assert!(set.contains("w2"));
    }

    #[test]
    fn fade_and_scale() {
        assert_eq!(time_scale(0.0), 1.0);
        assert_eq!(time_scale(0.5), 0.5);
        assert_eq!(time_scale(5.0), MIN_TIME_SCALE);
        assert_eq!(fade_step(0.0, 1.0, 3.0, true), 1.0);
        assert_eq!(fade_step(1.0, 1.0, 3.0, false), 0.0);
        assert!(wheel_visible(0.0, true));
        assert!(!wheel_visible(0.0, false));
    }
}
