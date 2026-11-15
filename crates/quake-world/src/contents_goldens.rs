// Generated from /tmp/contents_out.json by /tmp/gen_contents.py.
// TS oracle: /tmp/contents_golden.ts (world/collision/contents.ts).

/// One recorded observation (`key`, canonical value).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ContentsObs {
    pub key: &'static str,
    pub value: &'static str,
}

pub struct ContentsCase {
    pub name: &'static str,
    pub obs: &'static [ContentsObs],
}

pub const CONTENTS_CASES: &[&ContentsCase] = &[
    &ContentsCase {
        name: "mask",
        obs: &[
            ContentsObs {
                key: "mask-same",
                value: "1",
            },
            ContentsObs {
                key: "mask-cross",
                value: "1",
            },
        ],
    },
    &ContentsCase {
        name: "actor",
        obs: &[
            ContentsObs {
                key: "actor-alive-q2",
                value: "2000000",
            },
            ContentsObs {
                key: "actor-dead-q2",
                value: "4000000",
            },
            ContentsObs {
                key: "actor-dead-q1",
                value: "-1",
            },
            ContentsObs {
                key: "actor-model-q2",
                value: "1",
            },
        ],
    },
    &ContentsCase {
        name: "flags",
        obs: &[
            ContentsObs {
                key: "flags-same",
                value: "134",
            },
            ContentsObs {
                key: "flags-q1-out",
                value: "0",
            },
            ContentsObs {
                key: "flags-q2-q3",
                value: "96",
            },
            ContentsObs {
                key: "flags-q3-q2",
                value: "86",
            },
        ],
    },
];
