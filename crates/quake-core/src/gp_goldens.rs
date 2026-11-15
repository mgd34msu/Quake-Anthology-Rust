// Generated from /tmp/gp_out.json by /tmp/gen_gp.py.
// TS oracle: /tmp/gp_golden.ts (input/gamepad.ts).

/// One recorded observation (`key`, canonical value).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GpObs {
    pub key: &'static str,
    pub value: &'static str,
}

pub struct GpCase {
    pub name: &'static str,
    pub obs: &'static [GpObs],
}

pub const GP_CASES: &[&GpCase] = &[
    &GpCase {
        name: "curves",
        obs: &[
            GpObs {
                key: "radial-center",
                value: "0,0",
            },
            GpObs {
                key: "radial-inside",
                value: "0,0",
            },
            GpObs {
                key: "radial-edge",
                value: "0,0",
            },
            GpObs {
                key: "radial-half",
                value: "0.16299525481270016,0",
            },
            GpObs {
                key: "radial-full",
                value: "1,0",
            },
            GpObs {
                key: "radial-diag",
                value: "0.30895187032462,0.30895187032462",
            },
            GpObs {
                key: "radial-neg",
                value: "-0.16299525481270016,0",
            },
            GpObs {
                key: "axial-center",
                value: "0,0",
            },
            GpObs {
                key: "axial-half",
                value: "0.15518824609733703,-0.15518824609733703",
            },
            GpObs {
                key: "axial-full",
                value: "1,1",
            },
            GpObs {
                key: "axial-over",
                value: "1,0",
            },
        ],
    },
    &GpCase {
        name: "axis-names",
        obs: &[
            GpObs {
                key: "0",
                value: "left-x",
            },
            GpObs {
                key: "1",
                value: "left-y",
            },
            GpObs {
                key: "2",
                value: "right-x",
            },
            GpObs {
                key: "3",
                value: "right-y",
            },
            GpObs {
                key: "4",
                value: "left-trigger",
            },
            GpObs {
                key: "5",
                value: "right-trigger",
            },
            GpObs {
                key: "6",
                value: "null",
            },
            GpObs {
                key: "neg",
                value: "null",
            },
            GpObs {
                key: "norm-x-max",
                value: "1",
            },
            GpObs {
                key: "norm-x-over",
                value: "1",
            },
            GpObs {
                key: "norm-trig",
                value: "0",
            },
            GpObs {
                key: "norm-trig-half",
                value: "0.499984740745262",
            },
        ],
    },
    &GpCase {
        name: "validate",
        obs: &[
            GpObs {
                key: "default",
                value: "ok",
            },
            GpObs {
                key: "deadzone-neg",
                value: "RangeError",
            },
            GpObs {
                key: "deadzone-one",
                value: "RangeError",
            },
            GpObs {
                key: "exponent-zero",
                value: "RangeError",
            },
            GpObs {
                key: "outer-sum",
                value: "RangeError",
            },
            GpObs {
                key: "sensitivity-nan",
                value: "RangeError",
            },
            GpObs {
                key: "trigger-high",
                value: "RangeError",
            },
            GpObs {
                key: "trigger-neg",
                value: "RangeError",
            },
        ],
    },
    &GpCase {
        name: "sticks",
        obs: &[
            GpObs {
                key: "move-raw",
                value: "1,0.5",
            },
            GpObs {
                key: "move-curved",
                value: "0.8944271909999159,0.4472135954999579",
            },
            GpObs {
                key: "look-raw",
                value: "0.25,-0.75",
            },
            GpObs {
                key: "look-curved",
                value: "0.18491081222914152,-0.5547324366874246",
            },
            GpObs {
                key: "sample-move",
                value: "0.8944271909999159,-0.4472135954999579",
            },
            GpObs {
                key: "sample-look",
                value: "0.7100575189599034,-1.153843468309843",
            },
        ],
    },
    &GpCase {
        name: "swap",
        obs: &[
            GpObs {
                key: "move-raw",
                value: "0.5,0",
            },
            GpObs {
                key: "look-raw",
                value: "1,0",
            },
        ],
    },
    &GpCase {
        name: "gyro",
        obs: &[
            GpObs {
                key: "calibration",
                value: "idle",
            },
            GpObs {
                key: "sample-look",
                value: "-0.18334649444186346,-0.09167324722093173",
            },
        ],
    },
    &GpCase {
        name: "gyro-cal-progress",
        obs: &[GpObs {
            key: "progress",
            value: "calibrating:63",
        }],
    },
    &GpCase {
        name: "gyro-cal-done",
        obs: &[GpObs {
            key: "state",
            value: "calibrating:64",
        }],
    },
    &GpCase {
        name: "gyro-cal-motion",
        obs: &[GpObs {
            key: "state",
            value: "calibrating:1",
        }],
    },
    &GpCase {
        name: "gyro-errors",
        obs: &[
            GpObs {
                key: "nan-sample",
                value: "RangeError",
            },
            GpObs {
                key: "neg-time",
                value: "RangeError",
            },
            GpObs {
                key: "ok",
                value: "ok",
            },
        ],
    },
];
