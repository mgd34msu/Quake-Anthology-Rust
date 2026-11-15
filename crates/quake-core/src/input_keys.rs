// SPDX-License-Identifier: GPL-2.0-or-later
//! Engine key names.
//! Port of `src/input/keys.ts` (Quake III `cl_keys.c`).

use crate::command_text::source_command_text;
use crate::key_codes::KeyCode;

#[path = "inputkeys_goldens.rs"]
mod inputkeys_goldens;

/// Key name to engine key number, in `cl_keys.c` order (single-char names
/// and hex are handled before this table by [`string_to_keynum`]).
pub static KEY_NAMES: &[(&str, u16)] = &[
    ("TAB", KeyCode::Tab as u16),
    ("ENTER", KeyCode::Enter as u16),
    ("ESCAPE", KeyCode::Escape as u16),
    ("SPACE", KeyCode::Space as u16),
    ("BACKSPACE", KeyCode::Backspace as u16),
    ("UPARROW", KeyCode::Up as u16),
    ("DOWNARROW", KeyCode::Down as u16),
    ("LEFTARROW", KeyCode::Left as u16),
    ("RIGHTARROW", KeyCode::Right as u16),
    ("ALT", KeyCode::Alt as u16),
    ("CTRL", KeyCode::Control as u16),
    ("SHIFT", KeyCode::Shift as u16),
    ("COMMAND", KeyCode::Command as u16),
    ("CAPSLOCK", KeyCode::CapsLock as u16),
    ("F1", KeyCode::F1 as u16),
    ("F2", KeyCode::F2 as u16),
    ("F3", KeyCode::F3 as u16),
    ("F4", KeyCode::F4 as u16),
    ("F5", KeyCode::F5 as u16),
    ("F6", KeyCode::F6 as u16),
    ("F7", KeyCode::F7 as u16),
    ("F8", KeyCode::F8 as u16),
    ("F9", KeyCode::F9 as u16),
    ("F10", KeyCode::F10 as u16),
    ("F11", KeyCode::F11 as u16),
    ("F12", KeyCode::F12 as u16),
    ("INS", KeyCode::Insert as u16),
    ("DEL", KeyCode::Delete as u16),
    ("PGDN", KeyCode::PageDown as u16),
    ("PGUP", KeyCode::PageUp as u16),
    ("HOME", KeyCode::Home as u16),
    ("END", KeyCode::End as u16),
    ("MOUSE1", KeyCode::Mouse1 as u16),
    ("MOUSE2", KeyCode::Mouse2 as u16),
    ("MOUSE3", KeyCode::Mouse3 as u16),
    ("MOUSE4", KeyCode::Mouse4 as u16),
    ("MOUSE5", KeyCode::Mouse5 as u16),
    ("MWHEELUP", KeyCode::MouseWheelUp as u16),
    ("MWHEELDOWN", KeyCode::MouseWheelDown as u16),
    ("JOY1", KeyCode::Joy1 as u16),
    ("JOY2", KeyCode::Joy2 as u16),
    ("JOY3", KeyCode::Joy3 as u16),
    ("JOY4", KeyCode::Joy4 as u16),
    ("JOY5", KeyCode::Joy5 as u16),
    ("JOY6", KeyCode::Joy6 as u16),
    ("JOY7", KeyCode::Joy7 as u16),
    ("JOY8", KeyCode::Joy8 as u16),
    ("JOY9", KeyCode::Joy9 as u16),
    ("JOY10", KeyCode::Joy10 as u16),
    ("JOY11", KeyCode::Joy11 as u16),
    ("JOY12", KeyCode::Joy12 as u16),
    ("JOY13", KeyCode::Joy13 as u16),
    ("JOY14", KeyCode::Joy14 as u16),
    ("JOY15", KeyCode::Joy15 as u16),
    ("JOY16", KeyCode::Joy16 as u16),
    ("JOY17", KeyCode::Joy17 as u16),
    ("JOY18", KeyCode::Joy18 as u16),
    ("JOY19", KeyCode::Joy19 as u16),
    ("JOY20", KeyCode::Joy20 as u16),
    ("JOY21", KeyCode::Joy21 as u16),
    ("JOY22", KeyCode::Joy22 as u16),
    ("JOY23", KeyCode::Joy23 as u16),
    ("JOY24", KeyCode::Joy24 as u16),
    ("JOY25", KeyCode::Joy25 as u16),
    ("JOY26", KeyCode::Joy26 as u16),
    ("JOY27", KeyCode::Joy27 as u16),
    ("JOY28", KeyCode::Joy28 as u16),
    ("JOY29", KeyCode::Joy29 as u16),
    ("JOY30", KeyCode::Joy30 as u16),
    ("JOY31", KeyCode::Joy31 as u16),
    ("JOY32", KeyCode::Joy32 as u16),
    ("AUX1", KeyCode::Aux1 as u16),
    ("AUX2", KeyCode::Aux2 as u16),
    ("AUX3", KeyCode::Aux3 as u16),
    ("AUX4", KeyCode::Aux4 as u16),
    ("AUX5", KeyCode::Aux5 as u16),
    ("AUX6", KeyCode::Aux6 as u16),
    ("AUX7", KeyCode::Aux7 as u16),
    ("AUX8", KeyCode::Aux8 as u16),
    ("AUX9", KeyCode::Aux9 as u16),
    ("AUX10", KeyCode::Aux10 as u16),
    ("AUX11", KeyCode::Aux11 as u16),
    ("AUX12", KeyCode::Aux12 as u16),
    ("AUX13", KeyCode::Aux13 as u16),
    ("AUX14", KeyCode::Aux14 as u16),
    ("AUX15", KeyCode::Aux15 as u16),
    ("AUX16", KeyCode::Aux16 as u16),
    ("AUX17", 256),
    ("AUX18", 257),
    ("AUX19", 258),
    ("AUX20", 259),
    ("AUX21", 260),
    ("AUX22", 261),
    ("AUX23", 262),
    ("AUX24", 263),
    ("AUX25", 264),
    ("AUX26", 265),
    ("AUX27", 266),
    ("AUX28", 267),
    ("AUX29", 268),
    ("AUX30", 269),
    ("AUX31", 270),
    ("AUX32", 271),
    ("KP_HOME", KeyCode::KeypadHome as u16),
    ("KP_UPARROW", KeyCode::KeypadUp as u16),
    ("KP_PGUP", KeyCode::KeypadPageUp as u16),
    ("KP_LEFTARROW", KeyCode::KeypadLeft as u16),
    ("KP_5", KeyCode::Keypad5 as u16),
    ("KP_RIGHTARROW", KeyCode::KeypadRight as u16),
    ("KP_END", KeyCode::KeypadEnd as u16),
    ("KP_DOWNARROW", KeyCode::KeypadDown as u16),
    ("KP_PGDN", KeyCode::KeypadPageDown as u16),
    ("KP_ENTER", KeyCode::KeypadEnter as u16),
    ("KP_INS", KeyCode::KeypadInsert as u16),
    ("KP_DEL", KeyCode::KeypadDelete as u16),
    ("KP_SLASH", KeyCode::KeypadSlash as u16),
    ("KP_MINUS", KeyCode::KeypadMinus as u16),
    ("KP_PLUS", KeyCode::KeypadPlus as u16),
    ("KP_NUMLOCK", KeyCode::KeypadNumLock as u16),
    ("KP_STAR", KeyCode::KeypadStar as u16),
    ("KP_EQUALS", KeyCode::KeypadEquals as u16),
    ("PAUSE", KeyCode::Pause as u16),
    ("SEMICOLON", 59),
];

/// `cl_keys.c` `StringToKeynum`.
pub fn string_to_keynum(value: Option<&str>) -> i32 {
    let Some(value) = value else {
        return -1;
    };
    let text = source_command_text(value);
    if text.is_empty() {
        return -1;
    }
    let mut chars = text.chars();
    let first = chars.next().expect("nonempty");
    if chars.next().is_none() && (first as u32) <= 0xffff {
        let byte = first as u32 as i32;
        return if byte < 128 { byte } else { byte - 256 };
    }
    if text.starts_with("0x") && text.chars().count() == 4 {
        let codes: Vec<u32> = text.chars().map(|c| c as u32).collect();
        let nibble = |code: u32| -> i32 {
            if (48..=57).contains(&code) {
                (code - 48) as i32
            } else if (97..=102).contains(&code) {
                (code - 87) as i32
            } else {
                0
            }
        };
        return nibble(codes[2]) * 16 + nibble(codes[3]);
    }
    for (name, number) in KEY_NAMES {
        if lower(&text) == lower(name) {
            return *number as i32;
        }
    }
    -1
}

/// `cl_keys.c` `KeynumToString`.
pub fn keynum_to_string(key: i32) -> String {
    if key == -1 {
        return "<KEY NOT FOUND>".to_string();
    }
    if key < 0 || key > 271 {
        return "<OUT OF RANGE>".to_string();
    }
    if key > 32 && key < 127 && key != 34 && key != 59 {
        return char::from_u32(key as u32)
            .expect("printable ASCII")
            .to_string();
    }
    for (name, number) in KEY_NAMES {
        if key == *number as i32 {
            return name.to_string();
        }
    }
    format!("0x{key:02x}")
}

fn lower(text: &str) -> String {
    text.chars()
        .map(|c| {
            if ('A'..='Z').contains(&c) {
                ((c as u32) + 32) as u8 as char
            } else {
                c
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run_case(case: &inputkeys_goldens::InputKeysCase) -> Vec<(String, String)> {
        let mut obs: Vec<(String, String)> = Vec::new();
        match case.name {
            "string-to-keynum" => {
                obs.push(("null-input".to_string(), string_to_keynum(None).to_string()));
                for (key, value) in [
                    ("empty", ""),
                    ("char-a", "a"),
                    ("char-Z", "Z"),
                    ("char-high", "é"),
                    ("char-space", " "),
                    ("hex-upper", "0x1F"),
                    ("hex-lower", "0x1f"),
                    ("hex-z", "0xgG"),
                    ("hex-short", "0x"),
                    ("hex-full", "0xFF"),
                    ("hex-mid", "0x10"),
                    ("name-escape", "ESCAPE"),
                    ("name-lower", "escape"),
                    ("name-mixed", "UpArrow"),
                    ("name-f12", "f12"),
                    ("name-mouse3", "mouse3"),
                    ("name-joy32", "joy32"),
                    ("name-aux32", "aux32"),
                    ("name-aux17", "aux17"),
                    ("name-semicolon", "semicolon"),
                    ("name-pause", "PAUSE"),
                    ("name-enter", "ENTER"),
                    ("name-ctrl", "ctrl"),
                    ("name-kp", "KP_STAR"),
                    ("name-wheeldown", "mWheelDown"),
                    ("name-missing", "NOSUCHKEY"),
                    ("text-nul", "a\0b"),
                    ("text-high-name", "é"),
                ] {
                    obs.push((key.to_string(), string_to_keynum(Some(value)).to_string()));
                }
            }
            "keynum-to-string" => {
                for (key, value) in [
                    ("missing", -1),
                    ("negative", -5),
                    ("toolarge", 300),
                    ("bang", 33),
                    ("dquote", 34),
                    ("semicolon", 59),
                    ("char-A", 65),
                    ("char-z", 122),
                    ("escape", 27),
                    ("tab", 9),
                    ("space", 32),
                    ("joy16", 200),
                    ("aux17", 256),
                    ("aux32", 271),
                    ("hex-fallback", 100),
                    ("backspace", 127),
                    ("pause", 131),
                    ("command", 128),
                    ("f1", 145),
                ] {
                    obs.push((key.to_string(), keynum_to_string(value)));
                }
            }
            _ => {}
        }
        obs
    }

    #[test]
    fn inputkeys_goldens() {
        for &case in inputkeys_goldens::INPUTKEYS_CASES {
            let expected: Vec<(String, String)> = case
                .obs
                .iter()
                .map(|obs| (obs.key.to_string(), obs.value.to_string()))
                .collect();
            assert_eq!(run_case(case), expected, "inputkeys case {}", case.name);
        }
    }
}
