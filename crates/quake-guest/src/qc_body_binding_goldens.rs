// Generated from /tmp/qcbody_out.json by /tmp/gen_qcbody.py.
// TS oracle: /tmp/qcbody_golden.ts (createQcBodyBinding, scene-free).

/// One recorded observation (`key`, canonical value).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BodyObs {
    pub key: &'static str,
    pub value: &'static str,
}

pub struct BodyCase {
    pub name: &'static str,
    pub obs: &'static [BodyObs],
}

pub const BODY_CASES: &[&BodyCase] = &[
    &BodyCase {
        name: "read-airborne",
        obs: &[
            BodyObs {
                key: "row.absmax",
                value: "{\"x\":0x00000000, \"y\":0x00000000, \"z\":0x00000000}",
            },
            BodyObs {
                key: "row.absmin",
                value: "{\"x\":0x00000000, \"y\":0x00000000, \"z\":0x00000000}",
            },
            BodyObs {
                key: "row.angles",
                value: "{\"x\":0x42b40000, \"y\":0x43340000, \"z\":0x43870000}",
            },
            BodyObs {
                key: "row.flags",
                value: "0x42f70000",
            },
            BodyObs {
                key: "row.groundentity",
                value: "0x45000000",
            },
            BodyObs {
                key: "row.maxs",
                value: "{\"x\":0x41800000, \"y\":0x41800000, \"z\":0x41800000}",
            },
            BodyObs {
                key: "row.mins",
                value: "{\"x\":0xc1800000, \"y\":0xc1800000, \"z\":0xc1800000}",
            },
            BodyObs {
                key: "row.origin",
                value: "{\"x\":0x41480000, \"y\":0xbfc00000, \"z\":0x42300000}",
            },
            BodyObs {
                key: "row.velocity",
                value: "{\"x\":0x42c80000, \"y\":0x43480000, \"z\":0x43960000}",
            },
            BodyObs {
                key: "state.angles",
                value: "{\"x\":0x42b40000, \"y\":0x43340000, \"z\":0x43870000}",
            },
            BodyObs {
                key: "state.ground",
                value: "null",
            },
            BodyObs {
                key: "state.max",
                value: "{\"x\":0x41800000, \"y\":0x41800000, \"z\":0x41800000}",
            },
            BodyObs {
                key: "state.min",
                value: "{\"x\":0xc1800000, \"y\":0xc1800000, \"z\":0xc1800000}",
            },
            BodyObs {
                key: "state.origin",
                value: "{\"x\":0x41480000, \"y\":0xbfc00000, \"z\":0x42300000}",
            },
            BodyObs {
                key: "state.velocity",
                value: "{\"x\":0x42c80000, \"y\":0x43480000, \"z\":0x43960000}",
            },
        ],
    },
    &BodyCase {
        name: "read-grounded",
        obs: &[
            BodyObs {
                key: "row.absmax",
                value: "{\"x\":0x00000000, \"y\":0x00000000, \"z\":0x00000000}",
            },
            BodyObs {
                key: "row.absmin",
                value: "{\"x\":0x00000000, \"y\":0x00000000, \"z\":0x00000000}",
            },
            BodyObs {
                key: "row.angles",
                value: "{\"x\":0x00000000, \"y\":0x00000000, \"z\":0x00000000}",
            },
            BodyObs {
                key: "row.flags",
                value: "0x4410f99a",
            },
            BodyObs {
                key: "row.groundentity",
                value: "0x00000400",
            },
            BodyObs {
                key: "row.maxs",
                value: "{\"x\":0x00000000, \"y\":0x00000000, \"z\":0x00000000}",
            },
            BodyObs {
                key: "row.mins",
                value: "{\"x\":0x00000000, \"y\":0x00000000, \"z\":0x00000000}",
            },
            BodyObs {
                key: "row.origin",
                value: "{\"x\":0x40e00000, \"y\":0x41000000, \"z\":0x41100000}",
            },
            BodyObs {
                key: "row.velocity",
                value: "{\"x\":0x00000000, \"y\":0x00000000, \"z\":0x00000000}",
            },
            BodyObs {
                key: "state.angles",
                value: "{\"x\":0x00000000, \"y\":0x00000000, \"z\":0x00000000}",
            },
            BodyObs {
                key: "state.ground",
                value: "{\"slot\":1, \"generation\":0}",
            },
            BodyObs {
                key: "state.max",
                value: "{\"x\":0x00000000, \"y\":0x00000000, \"z\":0x00000000}",
            },
            BodyObs {
                key: "state.min",
                value: "{\"x\":0x00000000, \"y\":0x00000000, \"z\":0x00000000}",
            },
            BodyObs {
                key: "state.origin",
                value: "{\"x\":0x40e00000, \"y\":0x41000000, \"z\":0x41100000}",
            },
            BodyObs {
                key: "state.velocity",
                value: "{\"x\":0x00000000, \"y\":0x00000000, \"z\":0x00000000}",
            },
        ],
    },
    &BodyCase {
        name: "write-airborne",
        obs: &[
            BodyObs {
                key: "row.absmax",
                value: "{\"x\":0x00000000, \"y\":0x00000000, \"z\":0x00000000}",
            },
            BodyObs {
                key: "row.absmin",
                value: "{\"x\":0x00000000, \"y\":0x00000000, \"z\":0x00000000}",
            },
            BodyObs {
                key: "row.angles",
                value: "{\"x\":0x40800000, \"y\":0x40a00000, \"z\":0x40c00000}",
            },
            BodyObs {
                key: "row.flags",
                value: "0x43858000",
            },
            BodyObs {
                key: "row.groundentity",
                value: "0x45400000",
            },
            BodyObs {
                key: "row.maxs",
                value: "{\"x\":0x3f800000, \"y\":0x40000000, \"z\":0x40400000}",
            },
            BodyObs {
                key: "row.mins",
                value: "{\"x\":0xbf800000, \"y\":0xc0000000, \"z\":0xc0400000}",
            },
            BodyObs {
                key: "row.origin",
                value: "{\"x\":0x3f800000, \"y\":0x40000000, \"z\":0x40400000}",
            },
            BodyObs {
                key: "row.velocity",
                value: "{\"x\":0x40e00000, \"y\":0x41000000, \"z\":0x41100000}",
            },
            BodyObs {
                key: "state.angles",
                value: "{\"x\":0x40800000, \"y\":0x40a00000, \"z\":0x40c00000}",
            },
            BodyObs {
                key: "state.ground",
                value: "null",
            },
            BodyObs {
                key: "state.max",
                value: "{\"x\":0x3f800000, \"y\":0x40000000, \"z\":0x40400000}",
            },
            BodyObs {
                key: "state.min",
                value: "{\"x\":0xbf800000, \"y\":0xc0000000, \"z\":0xc0400000}",
            },
            BodyObs {
                key: "state.origin",
                value: "{\"x\":0x3f800000, \"y\":0x40000000, \"z\":0x40400000}",
            },
            BodyObs {
                key: "state.velocity",
                value: "{\"x\":0x40e00000, \"y\":0x41000000, \"z\":0x41100000}",
            },
        ],
    },
    &BodyCase {
        name: "write-grounded",
        obs: &[
            BodyObs {
                key: "row.absmax",
                value: "{\"x\":0x00000000, \"y\":0x00000000, \"z\":0x00000000}",
            },
            BodyObs {
                key: "row.absmin",
                value: "{\"x\":0x00000000, \"y\":0x00000000, \"z\":0x00000000}",
            },
            BodyObs {
                key: "row.angles",
                value: "{\"x\":0x00000000, \"y\":0x00000000, \"z\":0x00000000}",
            },
            BodyObs {
                key: "row.flags",
                value: "0x441ec000",
            },
            BodyObs {
                key: "row.groundentity",
                value: "0x00000400",
            },
            BodyObs {
                key: "row.maxs",
                value: "{\"x\":0x41800000, \"y\":0x41800000, \"z\":0x41800000}",
            },
            BodyObs {
                key: "row.mins",
                value: "{\"x\":0xc1800000, \"y\":0xc1800000, \"z\":0xc1800000}",
            },
            BodyObs {
                key: "row.origin",
                value: "{\"x\":0x41200000, \"y\":0x41a00000, \"z\":0x41f00000}",
            },
            BodyObs {
                key: "row.velocity",
                value: "{\"x\":0xc0a00000, \"y\":0x00000000, \"z\":0x40a00000}",
            },
            BodyObs {
                key: "state.angles",
                value: "{\"x\":0x00000000, \"y\":0x00000000, \"z\":0x00000000}",
            },
            BodyObs {
                key: "state.ground",
                value: "{\"slot\":1, \"generation\":0}",
            },
            BodyObs {
                key: "state.max",
                value: "{\"x\":0x41800000, \"y\":0x41800000, \"z\":0x41800000}",
            },
            BodyObs {
                key: "state.min",
                value: "{\"x\":0xc1800000, \"y\":0xc1800000, \"z\":0xc1800000}",
            },
            BodyObs {
                key: "state.origin",
                value: "{\"x\":0x41200000, \"y\":0x41a00000, \"z\":0x41f00000}",
            },
            BodyObs {
                key: "state.velocity",
                value: "{\"x\":0xc0a00000, \"y\":0x00000000, \"z\":0x40a00000}",
            },
        ],
    },
    &BodyCase {
        name: "linked",
        obs: &[
            BodyObs {
                key: "row.absmax",
                value: "{\"x\":0x3f800000, \"y\":0x40000000, \"z\":0x40400000}",
            },
            BodyObs {
                key: "row.absmin",
                value: "{\"x\":0xbf800000, \"y\":0xc0000000, \"z\":0xc0400000}",
            },
            BodyObs {
                key: "row.angles",
                value: "{\"x\":0x00000000, \"y\":0x00000000, \"z\":0x00000000}",
            },
            BodyObs {
                key: "row.flags",
                value: "0x00000000",
            },
            BodyObs {
                key: "row.groundentity",
                value: "0x00000000",
            },
            BodyObs {
                key: "row.maxs",
                value: "{\"x\":0x00000000, \"y\":0x00000000, \"z\":0x00000000}",
            },
            BodyObs {
                key: "row.mins",
                value: "{\"x\":0x00000000, \"y\":0x00000000, \"z\":0x00000000}",
            },
            BodyObs {
                key: "row.origin",
                value: "{\"x\":0x00000000, \"y\":0x00000000, \"z\":0x00000000}",
            },
            BodyObs {
                key: "row.velocity",
                value: "{\"x\":0x00000000, \"y\":0x00000000, \"z\":0x00000000}",
            },
        ],
    },
    &BodyCase {
        name: "round-trip",
        obs: &[
            BodyObs {
                key: "row.absmax",
                value: "{\"x\":0x00000000, \"y\":0x00000000, \"z\":0x00000000}",
            },
            BodyObs {
                key: "row.absmin",
                value: "{\"x\":0x00000000, \"y\":0x00000000, \"z\":0x00000000}",
            },
            BodyObs {
                key: "row.angles",
                value: "{\"x\":0x00000000, \"y\":0x00000000, \"z\":0x00000000}",
            },
            BodyObs {
                key: "row.flags",
                value: "0x00000000",
            },
            BodyObs {
                key: "row.groundentity",
                value: "0x00000000",
            },
            BodyObs {
                key: "row.maxs",
                value: "{\"x\":0x00000000, \"y\":0x00000000, \"z\":0x00000000}",
            },
            BodyObs {
                key: "row.mins",
                value: "{\"x\":0x00000000, \"y\":0x00000000, \"z\":0x00000000}",
            },
            BodyObs {
                key: "row.origin",
                value: "{\"x\":0x00000000, \"y\":0x00000000, \"z\":0x00000000}",
            },
            BodyObs {
                key: "row.velocity",
                value: "{\"x\":0x41100000, \"y\":0x41100000, \"z\":0x41100000}",
            },
            BodyObs {
                key: "state.angles",
                value: "{\"x\":0x00000000, \"y\":0x00000000, \"z\":0x00000000}",
            },
            BodyObs {
                key: "state.ground",
                value: "null",
            },
            BodyObs {
                key: "state.max",
                value: "{\"x\":0x00000000, \"y\":0x00000000, \"z\":0x00000000}",
            },
            BodyObs {
                key: "state.min",
                value: "{\"x\":0x00000000, \"y\":0x00000000, \"z\":0x00000000}",
            },
            BodyObs {
                key: "state.origin",
                value: "{\"x\":0x00000000, \"y\":0x00000000, \"z\":0x00000000}",
            },
            BodyObs {
                key: "state.velocity",
                value: "{\"x\":0x41100000, \"y\":0x41100000, \"z\":0x41100000}",
            },
        ],
    },
    &BodyCase {
        name: "missing-origin",
        obs: &[BodyObs {
            key: "error",
            value: "Missing QC body field origin",
        }],
    },
    &BodyCase {
        name: "missing-angles",
        obs: &[BodyObs {
            key: "error",
            value: "Missing QC body field angles",
        }],
    },
    &BodyCase {
        name: "missing-velocity",
        obs: &[BodyObs {
            key: "error",
            value: "Missing QC body field velocity",
        }],
    },
    &BodyCase {
        name: "missing-mins",
        obs: &[BodyObs {
            key: "error",
            value: "Missing QC body field mins",
        }],
    },
    &BodyCase {
        name: "missing-maxs",
        obs: &[BodyObs {
            key: "error",
            value: "Missing QC body field maxs",
        }],
    },
    &BodyCase {
        name: "missing-flags",
        obs: &[BodyObs {
            key: "error",
            value: "Missing QC body field flags",
        }],
    },
    &BodyCase {
        name: "missing-groundentity",
        obs: &[BodyObs {
            key: "error",
            value: "Missing QC body field groundentity",
        }],
    },
    &BodyCase {
        name: "missing-absmin",
        obs: &[BodyObs {
            key: "error",
            value: "Missing QC body field absmin",
        }],
    },
    &BodyCase {
        name: "missing-absmax",
        obs: &[BodyObs {
            key: "error",
            value: "Missing QC body field absmax",
        }],
    },
];
