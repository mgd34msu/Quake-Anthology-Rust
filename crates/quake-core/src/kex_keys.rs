// SPDX-License-Identifier: GPL-2.0-or-later
//! Nightdive KEX key/command translation.
//! Pure core of the key tables in `src/settings/native-config.ts`:
//! pairs (written back), read-only aliases, and `*in_` commands.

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

/// First 32 joy mappings (joy_0..=joy_31 to joy1..=joy32).
pub fn joy_key(ours: &str) -> Option<&'static str> {
    // Statics for synthesized names live in a small table.
    const JOY: [&str; 32] = [
        "joy_0", "joy_1", "joy_2", "joy_3", "joy_4", "joy_5", "joy_6", "joy_7", "joy_8", "joy_9",
        "joy_10", "joy_11", "joy_12", "joy_13", "joy_14", "joy_15", "joy_16", "joy_17", "joy_18",
        "joy_19", "joy_20", "joy_21", "joy_22", "joy_23", "joy_24", "joy_25", "joy_26", "joy_27",
        "joy_28", "joy_29", "joy_30", "joy_31",
    ];
    let num = ours.strip_prefix("joy")?.parse::<usize>().ok()?;
    if (1..=32).contains(&num) {
        Some(JOY[num - 1])
    } else {
        None
    }
}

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

/// Read a KEX key name to ours (pairs + aliases + joy).
pub fn kex_key_to_ours(kex: &str) -> Option<String> {
    if let Some((_, ours)) = KEX_KEY_PAIRS.iter().find(|(k, _)| *k == kex) {
        return Some((*ours).to_string());
    }
    if let Some((_, ours)) = KEX_KEY_ALIASES.iter().find(|(k, _)| *k == kex) {
        return Some((*ours).to_string());
    }
    if let Some(stripped) = kex.strip_prefix("joy_") {
        if let Ok(num) = stripped.parse::<usize>() {
            if num < 32 {
                return Some(format!("joy{}", num + 1));
            }
        }
    }
    None
}

/// Write our key name to KEX (first pair name wins).
pub fn kex_key_from_ours(ours: &str) -> Option<String> {
    if let Some((kex, _)) = KEX_KEY_PAIRS.iter().find(|(_, o)| *o == ours) {
        return Some((*kex).to_string());
    }
    joy_key(ours).map(|s| s.to_string())
}

/// Read a KEX command to ours.
pub fn kex_command_to_ours(kex: &str) -> Option<String> {
    KEX_COMMANDS
        .iter()
        .find(|(k, _)| *k == kex)
        .map(|(_, o)| (*o).to_string())
}

/// Write our command to KEX.
pub fn kex_command_from_ours(ours: &str) -> Option<String> {
    KEX_COMMANDS
        .iter()
        .find(|(_, o)| *o == ours)
        .map(|(k, _)| (*k).to_string())
}

/// Screenshot naming per family: (directory, prefix, digits).
pub fn screenshot_naming(family: &str) -> (&'static str, &'static str, u32) {
    match family {
        "q1" => ("", "quake", 2),
        "q2" => ("scrnshot", "quake", 2),
        _ => ("screenshots", "shot", 4),
    }
}
