// SPDX-License-Identifier: GPL-2.0-or-later
//! Engine key codes.
//! Port of `src/core/key-codes.ts` (`ui/keycodes.h` values, shared by engine
//! input, cgame and menus). Unrelated to the SDL `KeyCode` in
//! `quake-platform`'s `input.rs`.

#[path = "keycodes_goldens.rs"]
mod keycodes_goldens;

/// Engine key codes. Values above 127 are engine defines; ASCII values
/// double as printable key names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u16)]
pub enum KeyCode {
    Tab = 9,
    Enter = 13,
    Escape = 27,
    Space = 32,
    Backspace = 127,
    Command = 128,
    CapsLock = 129,
    Power = 130,
    Pause = 131,
    Up = 132,
    Down = 133,
    Left = 134,
    Right = 135,
    Alt = 136,
    Control = 137,
    Shift = 138,
    Insert = 139,
    Delete = 140,
    PageDown = 141,
    PageUp = 142,
    Home = 143,
    End = 144,
    F1 = 145,
    F2 = 146,
    F3 = 147,
    F4 = 148,
    F5 = 149,
    F6 = 150,
    F7 = 151,
    F8 = 152,
    F9 = 153,
    F10 = 154,
    F11 = 155,
    F12 = 156,
    F13 = 157,
    F14 = 158,
    F15 = 159,
    KeypadHome = 160,
    KeypadUp = 161,
    KeypadPageUp = 162,
    KeypadLeft = 163,
    Keypad5 = 164,
    KeypadRight = 165,
    KeypadEnd = 166,
    KeypadDown = 167,
    KeypadPageDown = 168,
    KeypadEnter = 169,
    KeypadInsert = 170,
    KeypadDelete = 171,
    KeypadSlash = 172,
    KeypadMinus = 173,
    KeypadPlus = 174,
    KeypadNumLock = 175,
    KeypadStar = 176,
    KeypadEquals = 177,
    Mouse1 = 178,
    Mouse2 = 179,
    Mouse3 = 180,
    Mouse4 = 181,
    Mouse5 = 182,
    MouseWheelDown = 183,
    MouseWheelUp = 184,
    Joy1 = 185,
    Joy2 = 186,
    Joy3 = 187,
    Joy4 = 188,
    Joy5 = 189,
    Joy6 = 190,
    Joy7 = 191,
    Joy8 = 192,
    Joy9 = 193,
    Joy10 = 194,
    Joy11 = 195,
    Joy12 = 196,
    Joy13 = 197,
    Joy14 = 198,
    Joy15 = 199,
    Joy16 = 200,
    Joy17 = 201,
    Joy18 = 202,
    Joy19 = 203,
    Joy20 = 204,
    Joy21 = 205,
    Joy22 = 206,
    Joy23 = 207,
    Joy24 = 208,
    Joy25 = 209,
    Joy26 = 210,
    Joy27 = 211,
    Joy28 = 212,
    Joy29 = 213,
    Joy30 = 214,
    Joy31 = 215,
    Joy32 = 216,
    Aux1 = 217,
    Aux2 = 218,
    Aux3 = 219,
    Aux4 = 220,
    Aux5 = 221,
    Aux6 = 222,
    Aux7 = 223,
    Aux8 = 224,
    Aux9 = 225,
    Aux10 = 226,
    Aux11 = 227,
    Aux12 = 228,
    Aux13 = 229,
    Aux14 = 230,
    Aux15 = 231,
    Aux16 = 232,
}

impl KeyCode {
    /// Every named code in `ui/keycodes.h` order.
    pub const ALL: &'static [KeyCode] = &[
        KeyCode::Tab,
        KeyCode::Enter,
        KeyCode::Escape,
        KeyCode::Space,
        KeyCode::Backspace,
        KeyCode::Command,
        KeyCode::CapsLock,
        KeyCode::Power,
        KeyCode::Pause,
        KeyCode::Up,
        KeyCode::Down,
        KeyCode::Left,
        KeyCode::Right,
        KeyCode::Alt,
        KeyCode::Control,
        KeyCode::Shift,
        KeyCode::Insert,
        KeyCode::Delete,
        KeyCode::PageDown,
        KeyCode::PageUp,
        KeyCode::Home,
        KeyCode::End,
        KeyCode::F1,
        KeyCode::F2,
        KeyCode::F3,
        KeyCode::F4,
        KeyCode::F5,
        KeyCode::F6,
        KeyCode::F7,
        KeyCode::F8,
        KeyCode::F9,
        KeyCode::F10,
        KeyCode::F11,
        KeyCode::F12,
        KeyCode::F13,
        KeyCode::F14,
        KeyCode::F15,
        KeyCode::KeypadHome,
        KeyCode::KeypadUp,
        KeyCode::KeypadPageUp,
        KeyCode::KeypadLeft,
        KeyCode::Keypad5,
        KeyCode::KeypadRight,
        KeyCode::KeypadEnd,
        KeyCode::KeypadDown,
        KeyCode::KeypadPageDown,
        KeyCode::KeypadEnter,
        KeyCode::KeypadInsert,
        KeyCode::KeypadDelete,
        KeyCode::KeypadSlash,
        KeyCode::KeypadMinus,
        KeyCode::KeypadPlus,
        KeyCode::KeypadNumLock,
        KeyCode::KeypadStar,
        KeyCode::KeypadEquals,
        KeyCode::Mouse1,
        KeyCode::Mouse2,
        KeyCode::Mouse3,
        KeyCode::Mouse4,
        KeyCode::Mouse5,
        KeyCode::MouseWheelDown,
        KeyCode::MouseWheelUp,
        KeyCode::Joy1,
        KeyCode::Joy2,
        KeyCode::Joy3,
        KeyCode::Joy4,
        KeyCode::Joy5,
        KeyCode::Joy6,
        KeyCode::Joy7,
        KeyCode::Joy8,
        KeyCode::Joy9,
        KeyCode::Joy10,
        KeyCode::Joy11,
        KeyCode::Joy12,
        KeyCode::Joy13,
        KeyCode::Joy14,
        KeyCode::Joy15,
        KeyCode::Joy16,
        KeyCode::Joy17,
        KeyCode::Joy18,
        KeyCode::Joy19,
        KeyCode::Joy20,
        KeyCode::Joy21,
        KeyCode::Joy22,
        KeyCode::Joy23,
        KeyCode::Joy24,
        KeyCode::Joy25,
        KeyCode::Joy26,
        KeyCode::Joy27,
        KeyCode::Joy28,
        KeyCode::Joy29,
        KeyCode::Joy30,
        KeyCode::Joy31,
        KeyCode::Joy32,
        KeyCode::Aux1,
        KeyCode::Aux2,
        KeyCode::Aux3,
        KeyCode::Aux4,
        KeyCode::Aux5,
        KeyCode::Aux6,
        KeyCode::Aux7,
        KeyCode::Aux8,
        KeyCode::Aux9,
        KeyCode::Aux10,
        KeyCode::Aux11,
        KeyCode::Aux12,
        KeyCode::Aux13,
        KeyCode::Aux14,
        KeyCode::Aux15,
        KeyCode::Aux16,
    ];

    pub fn code(self) -> u16 {
        self as u16
    }

    pub fn from_code(code: u16) -> Option<KeyCode> {
        KeyCode::ALL.iter().copied().find(|key| key.code() == code)
    }
}

/// `KEY_CHAR_FLAG` in `src/core/key-codes.ts`.
pub const KEY_CHAR_FLAG: u16 = 1024;

/// `KeyCatcher` in `src/core/key-codes.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u16)]
pub enum KeyCatcher {
    Console = 1,
    Ui = 2,
    Message = 4,
    Cgame = 8,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run_case(case: &keycodes_goldens::KeyCodesCase) -> Vec<(String, String)> {
        let mut obs: Vec<(String, String)> = Vec::new();
        match case.name {
            "key-codes" => {
                let entries = KeyCode::ALL
                    .iter()
                    .map(|key| format!("{:?}={}", key, key.code()))
                    .collect::<Vec<_>>()
                    .join(";");
                obs.push(("entries".to_string(), entries));
            }
            _ => {}
        }
        obs
    }

    #[test]
    fn catcher_flag() {
        assert_eq!(KEY_CHAR_FLAG, 1024);
        assert_eq!(KeyCatcher::Console as u16, 1);
        assert_eq!(KeyCatcher::Ui as u16, 2);
        assert_eq!(KeyCatcher::Message as u16, 4);
        assert_eq!(KeyCatcher::Cgame as u16, 8);
    }

    #[test]
    fn keycodes_goldens() {
        for &case in keycodes_goldens::KEYCODES_CASES {
            let expected: Vec<(String, String)> = case
                .obs
                .iter()
                .map(|obs| (obs.key.to_string(), obs.value.to_string()))
                .collect();
            assert_eq!(run_case(case), expected, "keycodes case {}", case.name);
        }
    }
}
