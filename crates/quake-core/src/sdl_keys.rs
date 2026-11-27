// SPDX-License-Identifier: GPL-2.0-or-later
//! Ported from unix/linux_glimp.c XLateKey, plus Sys_XTimeToSysTime's subframe
//! correction.
//! Port of `src/input/sdl-keys.ts`.

use crate::key_codes::KeyCode;

fn special_key(code: i64) -> Option<u16> {
    let key: u16 = match code {
        57 | 70 | 71 => 0,
        72 => KeyCode::Pause as u16,
        73 => KeyCode::Insert as u16,
        74 => KeyCode::Home as u16,
        75 => KeyCode::PageUp as u16,
        77 => KeyCode::End as u16,
        78 => KeyCode::PageDown as u16,
        79 => KeyCode::Right as u16,
        80 => KeyCode::Left as u16,
        81 => KeyCode::Down as u16,
        82 => KeyCode::Up as u16,
        84 => KeyCode::KeypadSlash as u16,
        85 => 42,
        86 => KeyCode::KeypadMinus as u16,
        87 => KeyCode::KeypadPlus as u16,
        88 => KeyCode::KeypadEnter as u16,
        89 => KeyCode::KeypadEnd as u16,
        90 => KeyCode::KeypadDown as u16,
        91 => KeyCode::KeypadPageDown as u16,
        92 => KeyCode::KeypadLeft as u16,
        93 => KeyCode::Keypad5 as u16,
        94 => KeyCode::KeypadRight as u16,
        95 => KeyCode::KeypadHome as u16,
        96 => KeyCode::KeypadUp as u16,
        97 => KeyCode::KeypadPageUp as u16,
        98 => KeyCode::KeypadInsert as u16,
        99 => KeyCode::KeypadDelete as u16,
        103 => 61,
        116 => KeyCode::Control as u16,
        205 => KeyCode::Space as u16,
        224 => KeyCode::Control as u16,
        225 => KeyCode::Shift as u16,
        226 => KeyCode::Alt as u16,
        227 => KeyCode::Alt as u16,
        228 => KeyCode::Control as u16,
        229 => KeyCode::Shift as u16,
        230 => KeyCode::Alt as u16,
        231 => KeyCode::Alt as u16,
        _ => return None,
    };
    Some(key)
}

/// XLookupString's ASCII control conversion, before XLateKey's fallback
/// normalization.
fn control_byte(byte: i64) -> i64 {
    if (64..127).contains(&byte) || byte == 32 {
        return byte & 31;
    }
    if byte == 50 {
        return 0;
    }
    if (51..=55).contains(&byte) {
        return byte - 24;
    }
    if byte == 56 {
        return 127;
    }
    if byte == 47 {
        return 31;
    }
    byte
}

/// XLateKey's keysym aliases and fallback byte normalization.
pub fn sdl_game_key(keycode: i64, modifiers: i64) -> u16 {
    if (keycode & 0x40000000) != 0 {
        let code = keycode & !0x40000000i64;
        if (58..=69).contains(&code) {
            return KeyCode::F1 as u16 + (code as u16 - 58);
        }
        // XLateKey lists KP_Begin, but KP_5 takes the fallback byte path.
        if code == 93 && (modifiers & 0x1000) != 0 {
            return if (modifiers & 0xc0) != 0 { 29 } else { 53 };
        }
        return special_key(code).unwrap_or(0);
    }
    match keycode {
        8 => KeyCode::Backspace as u16,
        127 => KeyCode::Delete as u16,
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
            if (modifiers & 3) != 0 {
                0
            } else {
                KeyCode::Tab as u16
            }
        }
        13 => KeyCode::Enter as u16,
        27 => KeyCode::Escape as u16,
        32 => KeyCode::Space as u16,
        _ => {
            let byte = if (modifiers & 0xc0) != 0 {
                control_byte(keycode)
            } else {
                keycode
            };
            if (65..=90).contains(&byte) {
                return (byte + 32) as u16;
            }
            if (1..=26).contains(&byte) {
                return (byte + 96) as u16;
            }
            if byte > 0 && byte <= 255 {
                return byte as u16;
            }
            0
        }
    }
}

/// Sys_XTimeToSysTime's 30 ms correction, using SDL's real age and the
/// shared clock. `| 0` truncates the age and the result to i32.
pub fn sdl_event_time(timestamp: i64, ticks: i64, now: i64, subframe: bool) -> i64 {
    let age = (ticks - timestamp) as i32 as i64;
    if subframe && (0..=30).contains(&age) {
        (now - age) as i32 as i64
    } else {
        now
    }
}
