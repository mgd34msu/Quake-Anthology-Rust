// SPDX-License-Identifier: GPL-2.0-or-later
//! SDL game key mapping (XLateKey port from `src/input/sdl-keys.ts`).
//! All values are the `ui/keycodes.h` numeric key codes; keycodes carry the
//! SDL_SOMETHING flag bit `0x40000000` for special keys.

pub mod key_code {
    pub const TAB: i32 = 9;
    pub const ENTER: i32 = 13;
    pub const ESCAPE: i32 = 27;
    pub const SPACE: i32 = 32;
    pub const BACKSPACE: i32 = 127;
    pub const PAUSE: i32 = 131;
    pub const UP: i32 = 132;
    pub const DOWN: i32 = 133;
    pub const LEFT: i32 = 134;
    pub const RIGHT: i32 = 135;
    pub const ALT: i32 = 136;
    pub const CONTROL: i32 = 137;
    pub const SHIFT: i32 = 138;
    pub const INSERT: i32 = 139;
    pub const DELETE: i32 = 140;
    pub const PAGE_DOWN: i32 = 141;
    pub const PAGE_UP: i32 = 142;
    pub const HOME: i32 = 143;
    pub const END: i32 = 144;
    pub const F1: i32 = 145;
    pub const KEYPAD_HOME: i32 = 160;
    pub const KEYPAD_UP: i32 = 161;
    pub const KEYPAD_PAGE_UP: i32 = 162;
    pub const KEYPAD_LEFT: i32 = 163;
    pub const KEYPAD_5: i32 = 164;
    pub const KEYPAD_RIGHT: i32 = 165;
    pub const KEYPAD_END: i32 = 166;
    pub const KEYPAD_DOWN: i32 = 167;
    pub const KEYPAD_PAGE_DOWN: i32 = 168;
    pub const KEYPAD_ENTER: i32 = 169;
    pub const KEYPAD_INSERT: i32 = 170;
    pub const KEYPAD_DELETE: i32 = 171;
    pub const KEYPAD_SLASH: i32 = 172;
    pub const KEYPAD_MINUS: i32 = 173;
    pub const KEYPAD_PLUS: i32 = 174;
}

fn special_key(code: i32) -> Option<i32> {
    Some(match code {
        57 | 70 | 71 => 0,
        72 => key_code::PAUSE,
        73 => key_code::INSERT,
        74 => key_code::HOME,
        75 => key_code::PAGE_UP,
        77 => key_code::END,
        78 => key_code::PAGE_DOWN,
        79 => key_code::RIGHT,
        80 => key_code::LEFT,
        81 => key_code::DOWN,
        82 => key_code::UP,
        84 => key_code::KEYPAD_SLASH,
        85 => 42,
        86 => key_code::KEYPAD_MINUS,
        87 => key_code::KEYPAD_PLUS,
        88 => key_code::KEYPAD_ENTER,
        89 => key_code::KEYPAD_END,
        90 => key_code::KEYPAD_DOWN,
        91 => key_code::KEYPAD_PAGE_DOWN,
        92 => key_code::KEYPAD_LEFT,
        93 => key_code::KEYPAD_5,
        94 => key_code::KEYPAD_RIGHT,
        95 => key_code::KEYPAD_HOME,
        96 => key_code::KEYPAD_UP,
        97 => key_code::KEYPAD_PAGE_UP,
        98 => key_code::KEYPAD_INSERT,
        99 => key_code::KEYPAD_DELETE,
        103 => 61,
        116 => key_code::CONTROL,
        205 => key_code::SPACE,
        224 | 228 => key_code::CONTROL,
        225 | 229 => key_code::SHIFT,
        226 | 227 | 230 | 231 => key_code::ALT,
        _ => return None,
    })
}

/// XLookupString's ASCII control conversion, before XLateKey's fallback normalization.
fn control_byte(byte: i32) -> i32 {
    if (64..127).contains(&byte) || byte == 32 {
        byte & 31
    } else if byte == 50 {
        0
    } else if (51..=55).contains(&byte) {
        byte - 24
    } else if byte == 56 {
        127
    } else if byte == 47 {
        31
    } else {
        byte
    }
}

/// XLateKey's keysym aliases and fallback byte normalization.
pub fn sdl_game_key(keycode: i32, modifiers: i32) -> i32 {
    if keycode & 0x4000_0000 != 0 {
        let code = keycode & !0x4000_0000;
        if (58..=69).contains(&code) {
            return key_code::F1 + code - 58;
        }
        // XLateKey lists KP_Begin, but KP_5 takes the fallback byte path.
        if code == 93 && modifiers & 0x1000 != 0 {
            return if modifiers & 0xc0 != 0 { 29 } else { 53 };
        }
        return special_key(code).unwrap_or(0);
    }
    match keycode {
        8 => key_code::BACKSPACE,
        127 => key_code::DELETE,
        33 => 49,
        64 => 50,
        35 => 51,
        36 => 52,
        37 => 53,
        94 => 54,
        38 => 55,
        42 => 56,
        40 => 57,
        41 => 48,
        178 => 126,
        // XLookupString returns no byte for ISO_Left_Tab, which XLateKey omits.
        9 => {
            if modifiers & 3 != 0 {
                0
            } else {
                key_code::TAB
            }
        }
        13 => key_code::ENTER,
        27 => key_code::ESCAPE,
        32 => key_code::SPACE,
        _ => {
            let byte = if modifiers & 0xc0 != 0 {
                control_byte(keycode)
            } else {
                keycode
            };
            if (65..=90).contains(&byte) {
                byte + 32
            } else if (1..=26).contains(&byte) {
                byte + 96
            } else if (1..=255).contains(&byte) {
                byte
            } else {
                0
            }
        }
    }
}

/// Sys_XTimeToSysTime's 30 ms correction, using SDL's real age and the shared clock.
pub fn sdl_event_time(timestamp: i32, ticks: i32, now: i32, subframe: bool) -> i32 {
    let age = ticks.wrapping_sub(timestamp);
    if subframe && (0..=30).contains(&age) {
        now.wrapping_sub(age)
    } else {
        now
    }
}

#[cfg(test)]
mod tests;
