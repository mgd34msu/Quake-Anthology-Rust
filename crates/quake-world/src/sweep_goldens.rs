// Generated from /tmp/sweep_out.json by /tmp/gen_sweep.py.
// TS oracle: /tmp/sweep_golden.ts (world/geometry/q1-solid/sweep.ts).

/// One recorded observation (`key`, canonical value).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SweepObs {
    pub key: &'static str,
    pub value: &'static str,
}

pub struct SweepCase {
    pub name: &'static str,
    pub obs: &'static [SweepObs],
}

pub const SWEEP_CASES: &[&SweepCase] = &[
    &SweepCase {
        name: "support",
        obs: &[
            SweepObs {
                key: "support-box",
                value: "1",
            },
            SweepObs {
                key: "support-capsule",
                value: "2",
            },
            SweepObs {
                key: "support-capsule-z",
                value: "6",
            },
        ],
    },
    &SweepCase {
        name: "sweep",
        obs: &[
            SweepObs {
                key: "sweep-box-enter",
                value: "0.5,Infinity,0.4999999375",
            },
            SweepObs {
                key: "sweep-box-wide",
                value: "0.375,Infinity,0.3749999375",
            },
            SweepObs {
                key: "sweep-box-miss",
                value: "null",
            },
            SweepObs {
                key: "sweep-box-exit",
                value: "-Infinity,0.6,-Infinity",
            },
            SweepObs {
                key: "sweep-capsule",
                value: "0.3125,1,0.3124999375",
            },
            SweepObs {
                key: "sweep-capsule-miss",
                value: "null",
            },
        ],
    },
];
