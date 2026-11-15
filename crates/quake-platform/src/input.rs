// SPDX-License-Identifier: GPL-2.0-or-later
//! SDL input mapping subset.
//! Port of `src/platform/sdl.ts` (keys).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u16)]
pub enum KeyCode {
    Escape = 27,
    Enter = 13,
    Space = 32,
    Left = 1000,
    Up = 1001,
    Right = 1002,
    Down = 1003,
}

pub fn key_for_scancode(scancode: u8) -> Option<KeyCode> {
    match scancode {
        41 => Some(KeyCode::Escape),
        40 => Some(KeyCode::Enter),
        44 => Some(KeyCode::Space),
        80 => Some(KeyCode::Left),
        82 => Some(KeyCode::Up),
        79 => Some(KeyCode::Right),
        81 => Some(KeyCode::Down),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_scancodes() {
        assert_eq!(key_for_scancode(41), Some(KeyCode::Escape));
        assert_eq!(key_for_scancode(44), Some(KeyCode::Space));
        assert_eq!(key_for_scancode(99), None);
    }
}
