// @generated from /tmp/q2_golden.ts via Bun; do not edit by hand.
// Oracle expectations for Q2 brush collision (world/collision/q2.ts).

/// One recorded observation (`key`, canonical value).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q2Obs {
    pub key: &'static str,
    pub value: &'static str,
}

pub struct Q2Case {
    pub name: &'static str,
    pub obs: &'static [Q2Obs],
}

pub const Q2_CASES: &[&Q2Case] = &[
    &Q2Case { name: "q2", obs: &[
        Q2Obs { key: "q2-box-hit", value: "fraction=0.373046875,allSolid=false,startSolid=false,contents=1,surface=set,secondary=null" },
        Q2Obs { key: "q2-box-miss", value: "fraction=1,allSolid=false,startSolid=false,contents=0,surface=set,secondary=null" },
        Q2Obs { key: "q2-shape-hit", value: "fraction=0.310546875,allSolid=false,startSolid=false,contents=1,surface=set,secondary=null" },
        Q2Obs { key: "q2-stationary", value: "fraction=0,allSolid=true,startSolid=true,contents=1,surface=set,secondary=null" },
        Q2Obs { key: "q2-pc-stored", value: "1,1" },
        Q2Obs { key: "q2-pc-merged", value: "0,0" },
        Q2Obs { key: "q2-leaf-cluster", value: "0" },
        Q2Obs { key: "q2-leaf-area", value: "1" },
        Q2Obs { key: "q2-model-bounds", value: "-16,16" },
        Q2Obs { key: "q2-areas-same", value: "true" },
        Q2Obs { key: "q2-areas-cross", value: "false" },
        Q2Obs { key: "q2-area-bits", value: "2" },
        Q2Obs { key: "q2-cv-0-0", value: "false" },
        Q2Obs { key: "q2-cv-0-1", value: "true" },
        Q2Obs { key: "q2-cv-negative", value: "false" },
        Q2Obs { key: "q2-media", value: "true,false" },
    ] },
];
