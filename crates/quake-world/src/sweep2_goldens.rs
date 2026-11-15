// Generated from /tmp/sweep2_out.json by /tmp/gen_sweep2.py.
// TS oracle: /tmp/sweep2_golden.ts (collision/q1 derived cell-sweep path).

/// One recorded observation (`key`, canonical value).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sweep2Obs {
    pub key: &'static str,
    pub value: &'static str,
}

pub struct Sweep2Case {
    pub name: &'static str,
    pub obs: &'static [Sweep2Obs],
}

pub const SWEEP2_CASES: &[&Sweep2Case] = &[&Sweep2Case {
    name: "sweep2",
    obs: &[
        Sweep2Obs {
            key: "sweep-box",
            value: "fraction=0.435546875,allSolid=false,startSolid=false,contents=-2",
        },
        Sweep2Obs {
            key: "sweep-capsule",
            value: "fraction=0.435546875,allSolid=false,startSolid=false,contents=-2",
        },
    ],
}];
