// SPDX-License-Identifier: GPL-2.0-or-later
//! Ported from unix/linux_glimp.c XLateKey, plus Sys_XTimeToSysTime's subframe
//! correction.
//! Port of `src/input/sdl-keys.ts`.

use crate::key_codes::KeyCode;

#[path = "mouse_goldens.rs"]
mod mouse_goldens;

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

#[cfg(test)]
mod tests {
    use super::*;

    fn run_case(case: &mouse_goldens::MouseCase) -> Vec<(String, String)> {
        let mut obs: Vec<(String, String)> = Vec::new();
        match case.name {
            "sdl-keys" => {
                let flag = 0x40000000i64;
                let inputs: &[(&str, i64, i64)] = &[
                    ("special-57", flag | 57, 0),
                    ("special-pause", flag | 72, 0),
                    ("special-up", flag | 82, 0),
                    ("special-numpad", flag | 96, 0),
                    ("special-none", flag | 10, 0),
                    ("f1", flag | 58, 0),
                    ("f12", flag | 69, 0),
                    ("kp-begin-nomods", flag | 93, 0),
                    ("kp-begin-ctrl", flag | 93, 0x1000),
                    ("kp-begin-shift", flag | 93, 0x1001),
                    ("kp-begin-ctrl-shift", flag | 93, 0x1000 | 0xc0),
                    ("backspace", 8, 0),
                    ("delete", 127, 0),
                    ("bang", 33, 0),
                    ("at", 64, 0),
                    ("hash", 35, 0),
                    ("dollar", 36, 0),
                    ("percent", 37, 0),
                    ("caret", 94, 0),
                    ("ampersand", 38, 0),
                    ("star", 42, 0),
                    ("paren", 40, 0),
                    ("rparen", 41, 0),
                    ("tilde", 178, 0),
                    ("tab", 9, 0),
                    ("tab-shift", 9, 2),
                    ("enter", 13, 0),
                    ("escape", 27, 0),
                    ("space", 32, 0),
                    ("lower-a", 97, 0),
                    ("upper-a", 65, 0),
                    ("upper-a-ctrl", 65, 0xc0),
                    ("a-ctrl", 97, 0xc0),
                    ("num-2-ctrl", 50, 0xc0),
                    ("num-3-ctrl", 51, 0xc0),
                    ("num-7-ctrl", 55, 0xc0),
                    ("num-8-ctrl", 56, 0xc0),
                    ("slash-ctrl", 47, 0xc0),
                    ("del-ctrl", 127, 0xc0),
                    ("space-ctrl", 32, 0xc0),
                    ("at-ctrl", 64, 0xc0),
                    ("zero", 0, 0),
                    ("big", 300, 0),
                    ("negative", -5, 0),
                ];
                for (key, code, mods) in inputs {
                    obs.push((key.to_string(), sdl_game_key(*code, *mods).to_string()));
                }
            }
            "sdl-times" => {
                let inputs: &[(&str, i64, i64, i64, bool)] = &[
                    ("subframe-recent", 1000, 1015, 5000, true),
                    ("subframe-old", 1000, 2000, 5000, true),
                    ("no-subframe", 1000, 1015, 5000, false),
                    ("subframe-negative-age", 1100, 1000, 5000, true),
                    ("subframe-boundary", 1000, 1030, 5000, true),
                    ("subframe-edge", 1000, 1031, 5000, true),
                ];
                for (key, ts, ticks, now, sub) in inputs {
                    obs.push((
                        key.to_string(),
                        sdl_event_time(*ts, *ticks, *now, *sub).to_string(),
                    ));
                }
            }
            _ => {}
        }
        obs
    }

    #[test]
    fn sdl_keys_goldens() {
        for &case in mouse_goldens::MOUSE_CASES {
            if !case.name.starts_with("sdl-") {
                continue;
            }
            let expected: Vec<(String, String)> = case
                .obs
                .iter()
                .map(|obs| (obs.key.to_string(), obs.value.to_string()))
                .collect();
            assert_eq!(run_case(case), expected, "sdl case {}", case.name);
        }
    }
}
