// Generated from /tmp/bd_out.json by /tmp/gen_bd.py.
// TS oracle: /tmp/bd_golden.ts (input/bindings.ts pure parts).

/// One recorded observation (`key`, canonical value).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BdObs {
    pub key: &'static str,
    pub value: &'static str,
}

pub struct BdCase {
    pub name: &'static str,
    pub obs: &'static [BdObs],
}

pub const BD_CASES: &[&BdCase] = &[
    &BdCase { name: "named", obs: &[BdObs { key: "mouse1", value: "mouse:1" }, BdObs { key: "mouse2", value: "mouse:3" }, BdObs { key: "mouse3", value: "mouse:2" }, BdObs { key: "mouse12", value: "mouse:12" }, BdObs { key: "a-button", value: "pad:0:button:0" }, BdObs { key: "left-shoulder", value: "pad:0:button:9" }, BdObs { key: "paddle4", value: "pad:0:button:19" }, BdObs { key: "touchpad", value: "pad:0:button:20" }, BdObs { key: "trigger", value: "pad:0:axis:right-trigger:positive" }, BdObs { key: "trigger-left", value: "pad:0:axis:left-trigger:positive" }, BdObs { key: "w", value: "key:119" }, BdObs { key: "space", value: "key:32" }, BdObs { key: "tab", value: "key:9" }, BdObs { key: "mwheelup", value: "key:184" }, BdObs { key: "mwheeldown", value: "key:183" }, BdObs { key: "dev2-button", value: "pad:2:button:0" }, BdObs { key: "unknown", value: "null" }] },
    &BdCase { name: "names", obs: &[BdObs { key: "key-w", value: "w" }, BdObs { key: "key-space", value: "SPACE" }, BdObs { key: "key-out", value: "<OUT OF RANGE>" }, BdObs { key: "mouse1", value: "MOUSE1" }, BdObs { key: "mouse2", value: "MOUSE3" }, BdObs { key: "mouse3", value: "MOUSE2" }, BdObs { key: "pad-a", value: "Pad 1 A" }, BdObs { key: "pad-unknown", value: "Pad 2 Button 100" }, BdObs { key: "axis-lx-pos", value: "Pad 1 Left stick right" }, BdObs { key: "axis-lx-neg", value: "Pad 1 Left stick left" }, BdObs { key: "axis-ly-neg", value: "Pad 4 Left stick up" }, BdObs { key: "axis-rx", value: "Pad 1 Right stick right" }, BdObs { key: "axis-ry", value: "Pad 1 Right stick up" }, BdObs { key: "axis-lt", value: "Pad 1 Left trigger" }, BdObs { key: "axis-rt-neg", value: "Pad 1 Right trigger released" }] },
    &BdCase { name: "wheel", obs: &[BdObs { key: "plus-wheel", value: "+weaponwheel" }, BdObs { key: "minus-wheel", value: "-weaponwheel" }, BdObs { key: "plus-power", value: "+powerupwheel" }, BdObs { key: "trimmed", value: "+weaponwheel" }, BdObs { key: "plain", value: "weaponwheel" }, BdObs { key: "unknown", value: "+nokey" }, BdObs { key: "empty", value: "" }] },
    &BdCase { name: "source-num", obs: &[BdObs { key: "q3-0", value: "0" }, BdObs { key: "q3-255", value: "255" }, BdObs { key: "q3-256", value: "null" }, BdObs { key: "q3-neg", value: "null" }, BdObs { key: "q1-ascii", value: "97" }, BdObs { key: "q1-up", value: "128" }, BdObs { key: "q2-shift", value: "134" }, BdObs { key: "q1-insert", value: "147" }, BdObs { key: "q1-end", value: "152" }, BdObs { key: "q1-f1", value: "135" }, BdObs { key: "q1-f12", value: "146" }, BdObs { key: "q1-pause", value: "255" }, BdObs { key: "q1-mouse1", value: "200" }, BdObs { key: "q1-mouse3", value: "202" }, BdObs { key: "q1-joy1", value: "203" }, BdObs { key: "q1-joy4", value: "206" }, BdObs { key: "q1-aux1", value: "207" }, BdObs { key: "q1-aux16", value: "222" }, BdObs { key: "q1-256", value: "223" }, BdObs { key: "q1-271", value: "238" }, BdObs { key: "q2-wheelup", value: "240" }, BdObs { key: "q1-wheelup", value: "239" }, BdObs { key: "q2-keypad", value: "160" }, BdObs { key: "q1-keypad", value: "null" }, BdObs { key: "q1-none", value: "null" }] },
    &BdCase { name: "archived", obs: &[BdObs { key: "pairs", value: "w=+forward;MOUSE1=+attack" }, BdObs { key: "pairs-all", value: "w=+forward;MOUSE1=+attack;GAMEPAD_A_BUTTON=+jump;GAMEPAD_LEFT_TRIGGER=+use" }, BdObs { key: "lines", value: "unbindall|bind \"w\" \"+forward\"|bind \"MOUSE1\" \"+attack\"|bind \"GAMEPAD_A_BUTTON\" \"+jump\"|bind \"GAMEPAD_LEFT_TRIGGER\" \"+use\"" }] },
    &BdCase { name: "archived-quotes", obs: &[BdObs { key: "error", value: "Source cfg cannot represent a binding containing quotes or newlines; use the seat settings document" }] },
];
