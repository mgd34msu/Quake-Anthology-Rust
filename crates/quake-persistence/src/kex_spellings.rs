// SPDX-License-Identifier: GPL-2.0-or-later
//! KEX key/command spellings.
//! Port of the `KEX_KEY_*` / `KEX_COMMANDS*` tables and the
//! `kexKey` / `writtenKey` helpers in `settings/native-config.ts`.

/// (kex name, our name) pairs; first name wins for the back-map.
pub const KEX_KEY_PAIRS: &[(&str, &str)] = &[
    ("mouse_left", "mouse1"),
    ("mouse_right", "mouse2"),
    ("mouse_middle", "mouse3"),
    ("mouse_misc1", "mouse4"),
    ("mouse_misc2", "mouse5"),
    ("mouse_wheel_up", "mwheelup"),
    ("mouse_wheel_down", "mwheeldown"),
    ("lshift", "shift"),
    ("lctrl", "ctrl"),
    ("lalt", "alt"),
    ("up", "uparrow"),
    ("down", "downarrow"),
    ("left", "leftarrow"),
    ("right", "rightarrow"),
    ("pageup", "pgup"),
    ("pagedown", "pgdn"),
    ("insert", "ins"),
    ("delete", "del"),
    ("caps_lock", "capslock"),
    ("kp_0", "kp_ins"),
    ("kp_1", "kp_end"),
    ("kp_2", "kp_downarrow"),
    ("kp_3", "kp_pgdn"),
    ("kp_4", "kp_leftarrow"),
    ("kp_6", "kp_rightarrow"),
    ("kp_7", "kp_home"),
    ("kp_8", "kp_uparrow"),
    ("kp_9", "kp_pgup"),
    ("kp_period", "kp_del"),
    ("kp_divide", "kp_slash"),
    ("kp_mul", "kp_star"),
];

/// Read-only aliases (read, never written).
pub const KEX_KEY_ALIASES: &[(&str, &str)] = &[
    ("rshift", "shift"),
    ("rctrl", "ctrl"),
    ("ralt", "alt"),
    ("numlock", "kp_numlock"),
    ("grave", "`"),
    ("backquote", "`"),
    ("minus", "-"),
    ("equals", "="),
    ("comma", ","),
    ("period", "."),
    ("slash", "/"),
    ("backslash", "\\"),
    ("quote", "'"),
];

/// (kex command, our command) pairs.
pub const KEX_COMMANDS: &[(&str, &str)] = &[
    ("*in_attack", "+attack"),
    ("*in_back", "+back"),
    ("*in_down", "+movedown"),
    ("*in_forward", "+forward"),
    ("*in_jump", "+jump"),
    ("*in_left", "+left"),
    ("*in_lookdown", "+lookdown"),
    ("*in_lookup", "+lookup"),
    ("*in_right", "+right"),
    ("*in_strafe", "+strafe"),
    ("*in_moveleft", "+moveleft"),
    ("*in_moveright", "+moveright"),
    ("*in_speed", "+speed"),
    ("*in_up", "+moveup"),
    ("*showscores", "+showscores"),
];

pub const KEX_JOY_COUNT: usize = 32;

/// `KEX_KEYS.get` (pairs + aliases, case-insensitive).
pub fn kex_key_lookup(key: &str) -> Option<String> {
    let key = key.to_lowercase();
    if let Some(index) = key.strip_prefix("joy_") {
        if let Ok(index) = index.parse::<usize>() {
            return Some(format!("joy{}", index + 1));
        }
    }
    KEX_KEY_PAIRS
        .iter()
        .chain(KEX_KEY_ALIASES.iter())
        .find(|(kex, _)| *kex == key)
        .map(|(_, ours)| (*ours).to_owned())
}

/// `kexKey` in `settings/native-config.ts` (back map, lowercased).
pub fn kex_key(key: &str) -> String {
    let key = key.to_lowercase();
    if let Some(index) = key.strip_prefix("joy") {
        if let Ok(index) = index.parse::<usize>() {
            if index >= 1 && index <= KEX_JOY_COUNT {
                return format!("joy_{}", index - 1);
            }
        }
    }
    KEX_KEY_PAIRS
        .iter()
        .find(|(_, ours)| *ours == key)
        .map(|(kex, _)| (*kex).to_owned())
        .unwrap_or(key)
}

/// `KEX_COMMANDS.get` (case-insensitive).
pub fn kex_command(command: &str) -> Option<&'static str> {
    let command = command.to_lowercase();
    KEX_COMMANDS
        .iter()
        .find(|(kex, _)| *kex == command)
        .map(|(_, ours)| *ours)
}

/// `KEX_COMMANDS_BACK.get` (case-insensitive).
pub fn kex_command_back(command: &str) -> Option<&'static str> {
    let command = command.to_lowercase();
    KEX_COMMANDS
        .iter()
        .find(|(_, ours)| *ours == command)
        .map(|(kex, _)| *kex)
}

/// `writtenKey` in `settings/native-config.ts`: the original writes
/// key names bare; anything the tokenizer would split stays quoted.
pub fn written_key(format: &str, key: &str) -> String {
    if format == "quake" || format == "kex-quake" {
        return format!("\"{key}\"");
    }
    let bare = key != ";"
        && key.chars().all(|c| c.is_ascii_alphanumeric() || "_+,.-=[]`'\\".contains(c));
    if bare {
        key.to_owned()
    } else {
        format!("\"{key}\"")
    }
}

/// `translateBind` in `settings/native-config.ts` (kex-quake only).
pub fn kex_translate_bind(key: &str, command: &str) -> Option<(String, String)> {
    if command.starts_with('*') {
        let translated = kex_command(command)?;
        Some((kex_key_lookup(key).unwrap_or_else(|| key.to_owned()), translated.to_owned()))
    } else {
        Some((kex_key_lookup(key).unwrap_or_else(|| key.to_owned()), command.to_owned()))
    }
}

/// `writtenBind` in `settings/native-config.ts` (kex-quake arm).
pub fn kex_written_bind(key: &str, command: &str) -> String {
    let star = kex_command_back(command);
    format!("bind {} \"{}\"", kex_key(key), star.unwrap_or(command))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_maps() {
        assert_eq!(kex_key_lookup("mouse_left"), Some("mouse1".to_owned()));
        assert_eq!(kex_key_lookup("rshift"), Some("shift".to_owned()));
        assert_eq!(kex_key("mouse1"), "mouse_left");
        assert_eq!(kex_key_lookup("joy_0"), Some("joy1".to_owned()));
        assert_eq!(kex_key("joy1"), "joy_0");
        assert_eq!(kex_key("f13"), "f13");
    }

    #[test]
    fn joy_keys() {
        assert_eq!(KEX_JOY_COUNT, 32);
        assert_eq!(kex_key("joy32"), "joy_31");
        assert_eq!(kex_key("joy33"), "joy33");
    }

    #[test]
    fn commands() {
        assert_eq!(kex_command("*in_attack"), Some("+attack"));
        assert_eq!(kex_command_back("+jump"), Some("*in_jump"));
        let (key, command) = kex_translate_bind("mouse_left", "*in_attack").unwrap();
        assert_eq!(key, "mouse1");
        assert_eq!(command, "+attack");
        assert_eq!(kex_written_bind("mouse1", "+attack"), "bind mouse_left \"*in_attack\"");
    }

    #[test]
    fn written_keys() {
        assert_eq!(written_key("quake", "TAB"), "\"TAB\"");
        assert_eq!(written_key("quake2", "TAB"), "TAB");
        assert_eq!(written_key("quake2", "a b"), "\"a b\"");
    }
}
