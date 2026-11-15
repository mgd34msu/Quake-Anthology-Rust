// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 bot debug polygons.
//! Port of `src/content/q3/base/bot-debug.ts`: the debug
//! polygon host interface.

/// Bot debug polygon surface.
pub trait BotDebugPolygons {
    fn create(&self, color: u32, count: i32, points: &[[f64; 3]]) -> i32;
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Store;
    impl BotDebugPolygons for Store {
        fn create(&self, _color: u32, count: i32, _points: &[[f64; 3]]) -> i32 {
            count
        }
    }

    #[test]
    fn debug_polygons() {
        let store = Store;
        assert_eq!(store.create(0, 3, &[[0.0; 3]]), 3);
    }
}
