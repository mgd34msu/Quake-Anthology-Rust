// Generated from /tmp/inputbtn_out.json by /tmp/gen_inputbtn.py.
// TS oracle: /tmp/inputbtn_golden.ts (input/buttons.ts).

/// One recorded observation (`key`, canonical value).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InputBtnObs {
    pub key: &'static str,
    pub value: &'static str,
}

pub struct InputBtnCase {
    pub name: &'static str,
    pub obs: &'static [InputBtnObs],
}

pub const INPUTBTN_CASES: &[&InputBtnCase] = &[
    &InputBtnCase {
        name: "q1-press-hold",
        obs: &[
            InputBtnObs {
                key: "active",
                value: "true",
            },
            InputBtnObs {
                key: "pressed",
                value: "true",
            },
            InputBtnObs {
                key: "s1",
                value: "0.5",
            },
            InputBtnObs {
                key: "s2",
                value: "1",
            },
        ],
    },
    &InputBtnCase {
        name: "q1-transient",
        obs: &[
            InputBtnObs {
                key: "active",
                value: "false",
            },
            InputBtnObs {
                key: "s1",
                value: "0.25",
            },
            InputBtnObs {
                key: "s2",
                value: "0",
            },
        ],
    },
    &InputBtnCase {
        name: "q1-repress",
        obs: &[InputBtnObs {
            key: "s1",
            value: "0.75",
        }],
    },
    &InputBtnCase {
        name: "q2-unclamped",
        obs: &[
            InputBtnObs {
                key: "s1",
                value: "1",
            },
            InputBtnObs {
                key: "s2",
                value: "0.625",
            },
            InputBtnObs {
                key: "s3",
                value: "0",
            },
        ],
    },
    &InputBtnCase {
        name: "q2-vs-q3-fraction",
        obs: &[InputBtnObs {
            key: "q2",
            value: "0.3333333333333333",
        }],
    },
    &InputBtnCase {
        name: "q3-fround",
        obs: &[InputBtnObs {
            key: "q3",
            value: "0.3333333432674408",
        }],
    },
    &InputBtnCase {
        name: "missing-time",
        obs: &[InputBtnObs {
            key: "s1",
            value: "0.25",
        }],
    },
    &InputBtnCase {
        name: "backwards-clock",
        obs: &[
            InputBtnObs {
                key: "s1",
                value: "0",
            },
            InputBtnObs {
                key: "s2",
                value: "1",
            },
            InputBtnObs {
                key: "s3",
                value: "1",
            },
        ],
    },
    &InputBtnCase {
        name: "negative-delta",
        obs: &[InputBtnObs {
            key: "s1",
            value: "0",
        }],
    },
    &InputBtnCase {
        name: "clear",
        obs: &[
            InputBtnObs {
                key: "active",
                value: "false",
            },
            InputBtnObs {
                key: "pressed",
                value: "false",
            },
            InputBtnObs {
                key: "s1",
                value: "0",
            },
            InputBtnObs {
                key: "s2",
                value: "0",
            },
        ],
    },
    &InputBtnCase {
        name: "double-down",
        obs: &[InputBtnObs {
            key: "s1",
            value: "1",
        }],
    },
    &InputBtnCase {
        name: "multi-source",
        obs: &[
            InputBtnObs {
                key: "after-first",
                value: "0.5",
            },
            InputBtnObs {
                key: "s2",
                value: "0",
            },
        ],
    },
    &InputBtnCase {
        name: "release-all",
        obs: &[
            InputBtnObs {
                key: "active",
                value: "false",
            },
            InputBtnObs {
                key: "s1",
                value: "0.25",
            },
        ],
    },
    &InputBtnCase {
        name: "release-sampled",
        obs: &[InputBtnObs {
            key: "s1",
            value: "1",
        }],
    },
    &InputBtnCase {
        name: "q3-retain",
        obs: &[
            InputBtnObs {
                key: "s1",
                value: "1",
            },
            InputBtnObs {
                key: "s2",
                value: "0.15000000596046448",
            },
        ],
    },
];
