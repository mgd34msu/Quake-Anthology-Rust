// @generated from /tmp/brush_golden.ts via Bun; do not edit by hand.
// Oracle expectations for authored-brush derived sweep traces.

/// One recorded observation (`key`, canonical value).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BrushObs {
    pub key: &'static str,
    pub value: &'static str,
}

pub struct BrushCase {
    pub name: &'static str,
    pub obs: &'static [BrushObs],
}

pub const BRUSH_CASES: &[&BrushCase] = &[&BrushCase {
    name: "brush",
    obs: &[
        BrushObs {
            key: "brush-box-hit",
            value: "fraction=0.310546875,allSolid=false,startSolid=false,contents=-2",
        },
        BrushObs {
            key: "brush-box-miss",
            value: "fraction=1,allSolid=false,startSolid=false,contents=-1",
        },
        BrushObs {
            key: "brush-nonblocking",
            value: "fraction=1,allSolid=false,startSolid=false,contents=-1",
        },
        BrushObs {
            key: "brush-clipped",
            value: "fraction=1,allSolid=false,startSolid=true,contents=-2",
        },
        BrushObs {
            key: "brush-capsule-hit",
            value: "fraction=0.248046875,allSolid=false,startSolid=false,contents=-2",
        },
    ],
}];
