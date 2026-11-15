// Generated from /tmp/joy_out.json by /tmp/gen_joy.py.
// TS oracle: /tmp/joy_golden.ts (input/source-joystick.ts).

/// One recorded observation (`key`, canonical value).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct JoyObs {
    pub key: &'static str,
    pub value: &'static str,
}

pub struct JoyCase {
    pub name: &'static str,
    pub obs: &'static [JoyObs],
}

pub const JOY_CASES: &[&JoyCase] = &[
    &JoyCase {
        name: "axes",
        obs: &[
            JoyObs {
                key: "zero",
                value: "0",
            },
            JoyObs {
                key: "max",
                value: "2",
            },
            JoyObs {
                key: "min",
                value: "1",
            },
            JoyObs {
                key: "below-threshold",
                value: "0",
            },
            JoyObs {
                key: "above-threshold",
                value: "2",
            },
            JoyObs {
                key: "mixed",
                value: "6",
            },
            JoyObs {
                key: "last-index",
                value: "-2147483648",
            },
        ],
    },
    &JoyCase {
        name: "button-repeat",
        obs: &[JoyObs {
            key: "events",
            value: "185,1,0;185,1,0;185,0,0;185,0,0;440,1,0",
        }],
    },
    &JoyCase {
        name: "button-transitions",
        obs: &[JoyObs {
            key: "events",
            value: "185,1,0;185,0,0",
        }],
    },
    &JoyCase {
        name: "button-errors",
        obs: &[
            JoyObs {
                key: "neg",
                value: "RangeError",
            },
            JoyObs {
                key: "big",
                value: "RangeError",
            },
            JoyObs {
                key: "fraction",
                value: "RangeError",
            },
            JoyObs {
                key: "nan",
                value: "RangeError",
            },
        ],
    },
    &JoyCase {
        name: "frame-threshold",
        obs: &[JoyObs {
            key: "events",
            value: "135,1,0;132,1,0;135,0,0;132,0,0",
        }],
    },
    &JoyCase {
        name: "windows-frame",
        obs: &[
            JoyObs {
                key: "events",
                value: "135,1,0;208,1,0",
            },
            JoyObs {
                key: "mouse",
                value: "200,-200,0",
            },
        ],
    },
    &JoyCase {
        name: "remove-device",
        obs: &[JoyObs {
            key: "events",
            value: "188,1,0;190,1,0;135,1,0;188,0,0;190,0,0;135,0,0",
        }],
    },
    &JoyCase {
        name: "release",
        obs: &[JoyObs {
            key: "events",
            value: "192,1,0;201,1,0;192,0,999;201,0,999",
        }],
    },
    &JoyCase {
        name: "debug",
        obs: &[
            JoyObs {
                key: "empty",
                value: "\"       0 65535  0.00  0.00  0.00  0.00      0      0\\n\"",
            },
            JoyObs {
                key: "button",
                value: "\"      20 65535  0.00  0.00  0.00  0.00      0      0\\n\"",
            },
            JoyObs {
                key: "button31",
                value: "\"80000000 65535  0.00  0.00  0.00  0.00      0      0\\n\"",
            },
            JoyObs {
                key: "button-up",
                value: "\"       0 65535  0.00  0.00  0.00  0.00      0      0\\n\"",
            },
            JoyObs {
                key: "axis",
                value: "\"       0 65535  0.50  0.00  0.00  0.00      0      0\\n\"",
            },
            JoyObs {
                key: "axis-neg",
                value: "\"       0 65535  0.00 -0.50  0.00  0.00      0      0\\n\"",
            },
            JoyObs {
                key: "axis-high",
                value: "\"       0 65535  0.00  0.00  0.00  0.00 -12345      0\\n\"",
            },
            JoyObs {
                key: "hat-up",
                value: "\"       0     0  0.00  0.00  0.00  0.00      0      0\\n\"",
            },
            JoyObs {
                key: "hat-right",
                value: "\"       0  9000  0.00  0.00  0.00  0.00      0      0\\n\"",
            },
            JoyObs {
                key: "hat9",
                value: "\"       0 31500  0.00  0.00  0.00  0.00      0      0\\n\"",
            },
            JoyObs {
                key: "hat-other",
                value: "\"       0 65535  0.00  0.00  0.00  0.00      0      0\\n\"",
            },
            JoyObs {
                key: "removed",
                value: "\"       0 65535  0.00  0.00  0.00  0.00      0      0\\n\"",
            },
        ],
    },
];
