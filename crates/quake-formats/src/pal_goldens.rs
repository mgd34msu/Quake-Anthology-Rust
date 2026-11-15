// Generated from /tmp/pal_out.json by /tmp/gen_pal.py.
// TS oracle: /tmp/pal_golden.ts (formats/images/palette.ts, render/output-gamma.ts).

/// One recorded observation (`key`, canonical value).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PalObs {
    pub key: &'static str,
    pub value: &'static str,
}

pub struct PalCase {
    pub name: &'static str,
    pub obs: &'static [PalObs],
}

pub const PAL_CASES: &[&PalCase] = &[
    &PalCase {
        name: "palette",
        obs: &[
            PalObs {
                key: "length",
                value: "768",
            },
            PalObs {
                key: "first",
                value: "28",
            },
            PalObs {
                key: "short-error",
                value: "RangeError",
            },
            PalObs {
                key: "long-error",
                value: "RangeError",
            },
        ],
    },
    &PalCase {
        name: "colormap",
        obs: &[
            PalObs {
                key: "levels",
                value: "16384",
            },
            PalObs {
                key: "fb",
                value: "246,255",
            },
            PalObs {
                key: "fb-zero",
                value: "256,255",
            },
            PalObs {
                key: "byte",
                value: "44",
            },
            PalObs {
                key: "short-error",
                value: "RangeError",
            },
        ],
    },
    &PalCase {
        name: "indexed",
        obs: &[
            PalObs {
                key: "ok",
                value: "indexed8",
            },
            PalObs {
                key: "bad-pixels",
                value: "RangeError",
            },
            PalObs {
                key: "bad-translation",
                value: "RangeError",
            },
            PalObs {
                key: "bad-palette",
                value: "RangeError",
            },
        ],
    },
    &PalCase {
        name: "player-translation",
        obs: &[
            PalObs {
                key: "t0b0",
                value: "0,15,0,15,0",
            },
            PalObs {
                key: "t10b4",
                value: "175,160,64,79",
            },
            PalObs {
                key: "range-error",
                value: "RangeError",
            },
            PalObs {
                key: "fraction-error",
                value: "RangeError",
            },
        ],
    },
    &PalCase {
        name: "expand",
        obs: &[
            PalObs {
                key: "combined",
                value: "0,7,14,255,21,28,35,255,235,242,249,0,128,135,142,255",
            },
            PalObs {
                key: "ordinary",
                value: "0,7,14,255,21,28,35,255,235,242,249,0,128,135,142,255",
            },
            PalObs {
                key: "missing-mip",
                value: "RangeError",
            },
        ],
    },
    &PalCase {
        name: "expand-fb",
        obs: &[
            PalObs {
                key: "fullbright-layer",
                value: "0,7,14,0,21,28,35,0,235,242,249,255,128,135,142,0",
            },
            PalObs {
                key: "ordinary-layer",
                value: "0,7,14,255,21,28,35,255,235,242,249,0,128,135,142,255",
            },
        ],
    },
    &PalCase {
        name: "gamma",
        obs: &[
            PalObs {
                key: "q1-gl-1",
                value: "256:1,2,128,255",
            },
            PalObs {
                key: "q1-gl-half",
                value: "256:16,23,181,255",
            },
            PalObs {
                key: "q2-identity",
                value: "256:0,1,128,255",
            },
            PalObs {
                key: "q2-1p4",
                value: "256:0,0,97,255",
            },
            PalObs {
                key: "q2-only",
                value: "256:0,0,97,255",
            },
            PalObs {
                key: "q3-1",
                value: "256:0,1,128,255",
            },
            PalObs {
                key: "q3-1p4-ob1",
                value: "256:0,10,255,255",
            },
            PalObs {
                key: "q3-0p5-ob2",
                value: "256:0,0,255,255",
            },
            PalObs {
                key: "bad-gamma",
                value: "RangeError",
            },
            PalObs {
                key: "bad-ob",
                value: "RangeError",
            },
        ],
    },
    &PalCase {
        name: "apply-gamma",
        obs: &[
            PalObs {
                key: "corrected",
                value: "5,13,23,255,255,122,46,255",
            },
            PalObs {
                key: "identity",
                value: "10,20,30,255,200,100,50,255",
            },
            PalObs {
                key: "bad-size",
                value: "RangeError",
            },
        ],
    },
    &PalCase {
        name: "output-gamma",
        obs: &[
            PalObs {
                key: "one",
                value: "null",
            },
            PalObs {
                key: "two",
                value: "256:0,16,181,255",
            },
            PalObs {
                key: "low",
                value: "RangeError",
            },
            PalObs {
                key: "high",
                value: "RangeError",
            },
            PalObs {
                key: "nan",
                value: "RangeError",
            },
        ],
    },
];
