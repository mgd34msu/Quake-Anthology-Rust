// SPDX-License-Identifier: GPL-2.0-or-later
//! Physical inputs retain SDL button IDs in events and saved seat settings.
//! Port of `src/input/mouse-buttons.ts`.

/// The swap is its own inverse.
pub fn quake_mouse_button(physical_button: i64) -> i64 {
    match physical_button {
        2 => 3,
        3 => 2,
        other => other,
    }
}

pub fn physical_mouse_button(quake_button: i64) -> i64 {
    quake_mouse_button(quake_button)
}
