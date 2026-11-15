// Generated from /tmp/spatial_out.json by /tmp/gen_spatial.py.
// TS oracle: /tmp/spatial_golden.ts (SpatialIndex, world/spatial/index.ts).

/// One recorded observation (`key`, canonical value).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpatialObs {
    pub key: &'static str,
    pub value: &'static str,
}

pub struct SpatialCase {
    pub name: &'static str,
    pub obs: &'static [SpatialObs],
}

pub const SPATIAL_CASES: &[&SpatialCase] = &[
    &SpatialCase {
        name: "bounds-intersect",
        obs: &[
            SpatialObs {
                key: "disjoint",
                value: "false",
            },
            SpatialObs {
                key: "nan",
                value: "false",
            },
            SpatialObs {
                key: "negative",
                value: "false",
            },
            SpatialObs {
                key: "overlap",
                value: "true",
            },
            SpatialObs {
                key: "touch",
                value: "true",
            },
        ],
    },
    &SpatialCase {
        name: "link-query-order",
        obs: &[
            SpatialObs {
                key: "both",
                value: "5:0,9:0,1:0,3:0,7:0,2:0",
            },
            SpatialObs {
                key: "none",
                value: "",
            },
            SpatialObs {
                key: "reduced",
                value: "1:0,3:0,7:0",
            },
            SpatialObs {
                key: "solid",
                value: "5:0,9:0,1:0,3:0",
            },
            SpatialObs {
                key: "trigger",
                value: "7:0,2:0",
            },
        ],
    },
    &SpatialCase {
        name: "link-relink",
        obs: &[
            SpatialObs {
                key: "getNew",
                value: "found",
            },
            SpatialObs {
                key: "getOld",
                value: "null",
            },
            SpatialObs {
                key: "nearNew",
                value: "4:1",
            },
            SpatialObs {
                key: "nearOld",
                value: "",
            },
        ],
    },
    &SpatialCase {
        name: "unlink",
        obs: &[
            SpatialObs {
                key: "after",
                value: "30:0,10:0",
            },
            SpatialObs {
                key: "getKept",
                value: "found",
            },
            SpatialObs {
                key: "getRemoved",
                value: "null",
            },
        ],
    },
    &SpatialCase {
        name: "cross-session",
        obs: &[SpatialObs {
            key: "error",
            value: "Actor belongs to another scene session",
        }],
    },
    &SpatialCase {
        name: "visit-stop",
        obs: &[SpatialObs {
            key: "seen",
            value: "1,2",
        }],
    },
    &SpatialCase {
        name: "visit-stop-sector",
        obs: &[SpatialObs {
            key: "seen",
            value: "1,9",
        }],
    },
    &SpatialCase {
        name: "clear-relink",
        obs: &[
            SpatialObs {
                key: "afterClear",
                value: "",
            },
            SpatialObs {
                key: "afterRelink",
                value: "5:0",
            },
        ],
    },
    &SpatialCase {
        name: "get",
        obs: &[
            SpatialObs {
                key: "hit",
                value: "6:2:solid",
            },
            SpatialObs {
                key: "missingSlot",
                value: "null",
            },
            SpatialObs {
                key: "wrongGeneration",
                value: "null",
            },
        ],
    },
];
