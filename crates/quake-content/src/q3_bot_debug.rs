// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 bot debug polygons.
//! Port of `src/content/q3/base/bot-debug.ts`: the debug
//! polygon host interface.

/// Bot debug polygon surface.
pub trait BotDebugPolygons {
    fn create(&self, color: u32, count: i32, points: &[[f64; 3]]) -> i32;
}
