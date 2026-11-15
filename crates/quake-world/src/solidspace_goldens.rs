// Generated from /tmp/solidspace_out.json by /tmp/gen_solidspace.py.
// TS oracle: /tmp/solidspace_golden.ts (world/geometry/q1-solid/index.ts).

/// One recorded observation (`key`, canonical value).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SolidspaceObs {
    pub key: &'static str,
    pub value: &'static str,
}

pub struct SolidspaceCase {
    pub name: &'static str,
    pub obs: &'static [SolidspaceObs],
}

pub const SOLIDSPACE_CASES: &[&SolidspaceCase] = &[
    &SolidspaceCase {
        name: "walk",
        obs: &[
            SolidspaceObs {
                key: "walk-solid-count",
                value: "1",
            },
            SolidspaceObs {
                key: "walk-solid",
                value: "leaf=0,contents=-2,faces=6,verts=24",
            },
            SolidspaceObs {
                key: "walk-empty-count",
                value: "1",
            },
            SolidspaceObs {
                key: "walk-empty",
                value: "leaf=1,contents=-1,faces=6,verts=24",
            },
        ],
    },
    &SolidspaceCase {
        name: "errors",
        obs: &[
            SolidspaceObs {
                key: "error-model",
                value: "Unknown Quake model 9",
            },
            SolidspaceObs {
                key: "error-hull",
                value: "Quake model has no drawing hull",
            },
            SolidspaceObs {
                key: "error-leaf",
                value: "Unknown Quake solid-space leaf",
            },
            SolidspaceObs {
                key: "error-cycle",
                value: "Cycle in Quake solid-space BSP",
            },
        ],
    },
];
