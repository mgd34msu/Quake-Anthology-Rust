// Generated from /tmp/q1hull_out.json by /tmp/gen_q1hull.py.
// TS oracle: /tmp/q1hull_golden.ts (collision/q1/hull.ts createQ1Hulls, collision/q1).

/// One recorded observation (`key`, canonical value).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q1hullObs {
    pub key: &'static str,
    pub value: &'static str,
}

pub struct Q1hullCase {
    pub name: &'static str,
    pub obs: &'static [Q1hullObs],
}

pub const Q1HULL_CASES: &[&Q1hullCase] = &[
    &Q1hullCase {
        name: "hulls",
        obs: &[
            Q1hullObs {
                key: "hulls-count",
                value: "3",
            },
            Q1hullObs {
                key: "hulls-first",
                value: "0",
            },
            Q1hullObs {
                key: "hulls-bounds",
                value: "[[0,0],[-16,16],[-32,32]]",
            },
        ],
    },
    &Q1hullCase {
        name: "trace",
        obs: &[
            Q1hullObs {
                key: "trace-hit",
                value: "0.498046875,-2,world",
            },
            Q1hullObs {
                key: "trace-box",
                value: "1,-2,world",
            },
        ],
    },
    &Q1hullCase {
        name: "errors",
        obs: &[
            Q1hullObs {
                key: "error-model",
                value: "Unknown Quake model 9",
            },
            Q1hullObs {
                key: "error-headnode",
                value: "Missing Quake hull 0",
            },
        ],
    },
];
