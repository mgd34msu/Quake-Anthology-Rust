// Generated from /tmp/solid_out.json by /tmp/gen_solid.py.
// TS oracle: /tmp/solid_golden.ts (network/q2/solid.ts).

/// One recorded observation (`key`, canonical value).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SolidObs {
    pub key: &'static str,
    pub value: &'static str,
}

pub struct SolidCase {
    pub name: &'static str,
    pub obs: &'static [SolidObs],
}

pub const SOLID_CASES: &[&SolidCase] = &[
    &SolidCase {
        name: "encoding",
        obs: &[
            SolidObs {
                key: "classic-v34",
                value: "short",
            },
            SolidObs {
                key: "r1q2-1903",
                value: "short",
            },
            SolidObs {
                key: "r1q2-1904",
                value: "short",
            },
            SolidObs {
                key: "r1q2-1905",
                value: "r1q2",
            },
            SolidObs {
                key: "q2pro",
                value: "r1q2",
            },
            SolidObs {
                key: "q2pro-ext",
                value: "q2pro-v2",
            },
            SolidObs {
                key: "rerelease",
                value: "q2pro-v2",
            },
            SolidObs {
                key: "kex",
                value: "q2pro-v2",
            },
            SolidObs {
                key: "kex-demo",
                value: "q2pro-v2",
            },
            SolidObs {
                key: "private-classic",
                value: "q2pro-v2",
            },
        ],
    },
    &SolidCase {
        name: "pack-short",
        obs: &[
            SolidObs {
                key: "player",
                value: "10338",
            },
            SolidObs {
                key: "unit",
                value: "5153",
            },
            SolidObs {
                key: "big",
                value: "12556",
            },
            SolidObs {
                key: "flat",
                value: "4129",
            },
            SolidObs {
                key: "negative",
                value: "2280",
            },
        ],
    },
    &SolidCase {
        name: "pack-r1q2",
        obs: &[
            SolidObs {
                key: "player",
                value: "2150635536",
            },
            SolidObs {
                key: "unit",
                value: "2148009992",
            },
            SolidObs {
                key: "big",
                value: "2151694436",
            },
            SolidObs {
                key: "flat",
                value: "2147483649",
            },
            SolidObs {
                key: "negative",
                value: "2146908230",
            },
        ],
    },
    &SolidCase {
        name: "pack-q2pro-v2",
        obs: &[
            SolidObs {
                key: "player",
                value: "1343754256",
            },
            SolidObs {
                key: "unit",
                value: "671614984",
            },
            SolidObs {
                key: "big",
                value: "1614832740",
            },
            SolidObs {
                key: "flat",
                value: "536871169",
            },
            SolidObs {
                key: "negative",
                value: "389549126",
            },
        ],
    },
    &SolidCase {
        name: "roundtrip-short",
        obs: &[
            SolidObs {
                key: "player",
                value: "-16,-16,-24;16,16,48",
            },
            SolidObs {
                key: "unit",
                value: "-8,-8,-8;8,8,8",
            },
            SolidObs {
                key: "big",
                value: "-96,-96,-64;96,96,64",
            },
            SolidObs {
                key: "flat",
                value: "-8,-8,-8;8,8,0",
            },
            SolidObs {
                key: "negative",
                value: "-64,-64,-56;64,64,-16",
            },
        ],
    },
    &SolidCase {
        name: "roundtrip-r1q2",
        obs: &[
            SolidObs {
                key: "player",
                value: "-16,-16,-24;16,16,48",
            },
            SolidObs {
                key: "unit",
                value: "-8,-8,-8;8,8,8",
            },
            SolidObs {
                key: "big",
                value: "-100,-100,-64;100,100,64",
            },
            SolidObs {
                key: "flat",
                value: "-1,-1,0;1,1,0",
            },
            SolidObs {
                key: "negative",
                value: "-70,-70,-56;70,70,-9",
            },
        ],
    },
    &SolidCase {
        name: "roundtrip-q2pro-v2",
        obs: &[
            SolidObs {
                key: "player",
                value: "-16,-16,-24;16,16,48",
            },
            SolidObs {
                key: "unit",
                value: "-8,-8,-8;8,8,8",
            },
            SolidObs {
                key: "big",
                value: "-100,-100,-64;100,100,64",
            },
            SolidObs {
                key: "flat",
                value: "-1,-1,0;1,1,0",
            },
            SolidObs {
                key: "negative",
                value: "-70,-12,-56;70,12,-9",
            },
        ],
    },
    &SolidCase {
        name: "unpack",
        obs: &[
            SolidObs {
                key: "zero-short",
                value: "0,0,0;0,0,-32",
            },
            SolidObs {
                key: "zero-r1q2",
                value: "0,0,0;0,0,-32768",
            },
            SolidObs {
                key: "zero-q2pro",
                value: "0,0,0;0,0,-32",
            },
            SolidObs {
                key: "max-short",
                value: "-248,-248,-248;248,248,472",
            },
            SolidObs {
                key: "max-r1q2",
                value: "-255,-255,-255;255,255,32767",
            },
            SolidObs {
                key: "some-q2pro",
                value: "-120,-86,-52;120,86,-14",
            },
        ],
    },
];
