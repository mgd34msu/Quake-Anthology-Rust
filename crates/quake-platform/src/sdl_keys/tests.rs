// SPDX-License-Identifier: GPL-2.0-or-later
//! Oracle test for the SDL key mapping port.

use super::*;
#[path = "tests/sdlkeys_goldens.rs"]
mod sdlkeys_goldens;

#[test]
fn sdl_keys_match_oracle() {
    let f = 0x4000_0000i32;
    let mut got: Vec<(String, String)> = Vec::new();
    let s = |v: i32| v.to_string();
    for code in [
        57, 70, 71, 72, 73, 74, 75, 77, 78, 79, 80, 81, 82, 84, 85, 86, 87, 88, 89, 90, 91, 92, 93,
        94, 95, 96, 97, 98, 99, 103, 116, 205, 224, 225, 226, 227, 228, 229, 230, 231,
    ] {
        got.push((format!("special-{code}"), s(sdl_game_key(f | code, 0))));
    }
    got.push(("special-unknown".to_string(), s(sdl_game_key(f | 1, 0))));
    got.push(("special-unknown2".to_string(), s(sdl_game_key(f | 200, 0))));
    for c in 58..=69 {
        got.push((format!("f-{c}"), s(sdl_game_key(f | c, 0))));
    }
    got.push(("f-57".to_string(), s(sdl_game_key(f | 57, 0))));
    got.push(("f-70".to_string(), s(sdl_game_key(f | 70, 0))));
    got.push(("kp5-nomod".to_string(), s(sdl_game_key(f | 93, 0))));
    got.push(("kp5-numlock".to_string(), s(sdl_game_key(f | 93, 0x1000))));
    got.push((
        "kp5-numlock-ctrl".to_string(),
        s(sdl_game_key(f | 93, 0x1000 | 0x40)),
    ));
    got.push(("kp5-ctrl-only".to_string(), s(sdl_game_key(f | 93, 0x40))));
    for k in [
        8, 127, 33, 64, 35, 36, 37, 94, 38, 42, 40, 41, 178, 13, 27, 32,
    ] {
        got.push((format!("plain-{k}"), s(sdl_game_key(k, 0))));
    }
    got.push(("tab-plain".to_string(), s(sdl_game_key(9, 0))));
    got.push(("tab-shift".to_string(), s(sdl_game_key(9, 1))));
    got.push(("tab-ctrl".to_string(), s(sdl_game_key(9, 2))));
    got.push(("tab-all".to_string(), s(sdl_game_key(9, 3))));
    got.push(("def-A".to_string(), s(sdl_game_key(65, 0))));
    got.push(("def-Z".to_string(), s(sdl_game_key(90, 0))));
    got.push(("def-a".to_string(), s(sdl_game_key(97, 0))));
    got.push(("def-z".to_string(), s(sdl_game_key(122, 0))));
    got.push(("def-0".to_string(), s(sdl_game_key(48, 0))));
    got.push(("def-255".to_string(), s(sdl_game_key(255, 0))));
    got.push(("def-256".to_string(), s(sdl_game_key(256, 0))));
    got.push(("def-1".to_string(), s(sdl_game_key(1, 0))));
    got.push(("def-neg".to_string(), s(sdl_game_key(-5, 0))));
    got.push(("def-1e9".to_string(), s(sdl_game_key(1_000_000_000, 0))));
    got.push(("ctrl-A".to_string(), s(sdl_game_key(65, 0x40))));
    got.push(("ctrl-@-space".to_string(), s(sdl_game_key(64, 0x40))));
    got.push(("ctrl-space".to_string(), s(sdl_game_key(32, 0x40))));
    got.push(("ctrl-2".to_string(), s(sdl_game_key(50, 0x40))));
    got.push(("ctrl-3".to_string(), s(sdl_game_key(51, 0x40))));
    got.push(("ctrl-7".to_string(), s(sdl_game_key(55, 0x40))));
    got.push(("ctrl-8".to_string(), s(sdl_game_key(56, 0x40))));
    got.push(("ctrl-/".to_string(), s(sdl_game_key(47, 0x40))));
    got.push(("ctrl-a".to_string(), s(sdl_game_key(97, 0x40))));
    got.push(("ctrl-127".to_string(), s(sdl_game_key(127, 0x40))));
    got.push(("ctrl-128".to_string(), s(sdl_game_key(128, 0x40))));
    got.push(("shift-A".to_string(), s(sdl_game_key(65, 0x80))));
    got.push((
        "time-basic".to_string(),
        s(sdl_event_time(1000, 1015, 5000, true)),
    ));
    got.push((
        "time-edge30".to_string(),
        s(sdl_event_time(1000, 1030, 5000, true)),
    ));
    got.push((
        "time-edge31".to_string(),
        s(sdl_event_time(1000, 1031, 5000, true)),
    ));
    got.push((
        "time-negative".to_string(),
        s(sdl_event_time(1000, 999, 5000, true)),
    ));
    got.push((
        "time-nosub".to_string(),
        s(sdl_event_time(1000, 1015, 5000, false)),
    ));
    got.push((
        "time-big".to_string(),
        s(sdl_event_time(0, 2_000_000_000, 5000, true)),
    ));
    got.push((
        "time-wrap".to_string(),
        s(sdl_event_time(2_000_000_000, 1000, 5000, true)),
    ));

    let want: Vec<(String, String)> = sdlkeys_goldens::OBS
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    assert_eq!(got, want);
}
