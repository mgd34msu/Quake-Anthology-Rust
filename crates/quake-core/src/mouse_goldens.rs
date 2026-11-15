// Generated from /tmp/mouse_out.json by /tmp/gen_mouse.py.
// TS oracle: /tmp/mouse_golden.ts (input/mouse.ts, input/sdl-keys.ts).

/// One recorded observation (`key`, canonical value).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MouseObs {
    pub key: &'static str,
    pub value: &'static str,
}

pub struct MouseCase {
    pub name: &'static str,
    pub obs: &'static [MouseObs],
}

pub const MOUSE_CASES: &[&MouseCase] = &[
    &MouseCase {
        name: "mouse-basic",
        obs: &[
            MouseObs {
                key: "plain",
                value: "-0.6599999999999999,0",
            },
            MouseObs {
                key: "strafe",
                value: "24,0",
            },
            MouseObs {
                key: "plain2",
                value: "-0.6599999999999999,0.32999999999999996",
            },
        ],
    },
    &MouseCase {
        name: "mouse-filter",
        obs: &[
            MouseObs {
                key: "first",
                value: "-0.32999999999999996",
            },
            MouseObs {
                key: "second",
                value: "-1.3199999999999998",
            },
        ],
    },
    &MouseCase {
        name: "mouse-accel",
        obs: &[
            MouseObs {
                key: "moving",
                value: "-15.934182878977587",
            },
            MouseObs {
                key: "straferoute",
                value: "-15.934182878977587,579.4248319628214",
            },
            MouseObs {
                key: "f32",
                value: "-15.934182167053223",
            },
            MouseObs {
                key: "zoom",
                value: "0",
            },
        ],
    },
    &MouseCase {
        name: "mouse-store",
        obs: &[
            MouseObs {
                key: "yaw-before",
                value: "-1.3199999999999998",
            },
            MouseObs {
                key: "yaw-after",
                value: "-1.3199999999999998",
            },
        ],
    },
    &MouseCase {
        name: "mouse-errors",
        obs: &[
            MouseObs {
                key: "zero-frame",
                value: "RangeError",
            },
            MouseObs {
                key: "negative-frame",
                value: "RangeError",
            },
            MouseObs {
                key: "nan-frame",
                value: "RangeError",
            },
            MouseObs {
                key: "inf-frame",
                value: "RangeError",
            },
        ],
    },
    &MouseCase {
        name: "sdl-keys",
        obs: &[
            MouseObs {
                key: "special-57",
                value: "0",
            },
            MouseObs {
                key: "special-pause",
                value: "131",
            },
            MouseObs {
                key: "special-up",
                value: "132",
            },
            MouseObs {
                key: "special-numpad",
                value: "161",
            },
            MouseObs {
                key: "special-none",
                value: "0",
            },
            MouseObs {
                key: "f1",
                value: "145",
            },
            MouseObs {
                key: "f12",
                value: "156",
            },
            MouseObs {
                key: "kp-begin-nomods",
                value: "164",
            },
            MouseObs {
                key: "kp-begin-ctrl",
                value: "53",
            },
            MouseObs {
                key: "kp-begin-shift",
                value: "53",
            },
            MouseObs {
                key: "kp-begin-ctrl-shift",
                value: "29",
            },
            MouseObs {
                key: "backspace",
                value: "127",
            },
            MouseObs {
                key: "delete",
                value: "140",
            },
            MouseObs {
                key: "bang",
                value: "49",
            },
            MouseObs {
                key: "at",
                value: "50",
            },
            MouseObs {
                key: "hash",
                value: "51",
            },
            MouseObs {
                key: "dollar",
                value: "52",
            },
            MouseObs {
                key: "percent",
                value: "53",
            },
            MouseObs {
                key: "caret",
                value: "54",
            },
            MouseObs {
                key: "ampersand",
                value: "55",
            },
            MouseObs {
                key: "star",
                value: "56",
            },
            MouseObs {
                key: "paren",
                value: "57",
            },
            MouseObs {
                key: "rparen",
                value: "48",
            },
            MouseObs {
                key: "tilde",
                value: "126",
            },
            MouseObs {
                key: "tab",
                value: "9",
            },
            MouseObs {
                key: "tab-shift",
                value: "0",
            },
            MouseObs {
                key: "enter",
                value: "13",
            },
            MouseObs {
                key: "escape",
                value: "27",
            },
            MouseObs {
                key: "space",
                value: "32",
            },
            MouseObs {
                key: "lower-a",
                value: "97",
            },
            MouseObs {
                key: "upper-a",
                value: "97",
            },
            MouseObs {
                key: "upper-a-ctrl",
                value: "97",
            },
            MouseObs {
                key: "a-ctrl",
                value: "97",
            },
            MouseObs {
                key: "num-2-ctrl",
                value: "0",
            },
            MouseObs {
                key: "num-3-ctrl",
                value: "27",
            },
            MouseObs {
                key: "num-7-ctrl",
                value: "31",
            },
            MouseObs {
                key: "num-8-ctrl",
                value: "127",
            },
            MouseObs {
                key: "slash-ctrl",
                value: "31",
            },
            MouseObs {
                key: "del-ctrl",
                value: "140",
            },
            MouseObs {
                key: "space-ctrl",
                value: "32",
            },
            MouseObs {
                key: "at-ctrl",
                value: "50",
            },
            MouseObs {
                key: "zero",
                value: "0",
            },
            MouseObs {
                key: "big",
                value: "0",
            },
            MouseObs {
                key: "negative",
                value: "0",
            },
        ],
    },
    &MouseCase {
        name: "sdl-times",
        obs: &[
            MouseObs {
                key: "subframe-recent",
                value: "4985",
            },
            MouseObs {
                key: "subframe-old",
                value: "5000",
            },
            MouseObs {
                key: "no-subframe",
                value: "5000",
            },
            MouseObs {
                key: "subframe-negative-age",
                value: "5000",
            },
            MouseObs {
                key: "subframe-boundary",
                value: "4970",
            },
            MouseObs {
                key: "subframe-edge",
                value: "5000",
            },
        ],
    },
];
