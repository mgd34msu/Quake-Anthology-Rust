// Generated from /tmp/adapt_out.json by /tmp/gen_adapt.py.
// TS oracle: /tmp/adapt_golden.ts (world/collision/contents.ts adapt fns).

/// One recorded observation (`key`, canonical value).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AdaptObs {
    pub key: &'static str,
    pub value: &'static str,
}

pub struct AdaptCase {
    pub name: &'static str,
    pub obs: &'static [AdaptObs],
}

pub const ADAPT_CASES: &[&AdaptCase] = &[
    &AdaptCase { name: "adapt", obs: &[AdaptObs { key: "adapt-q1-solid-q2", value: "fraction=0.5,allSolid=false,startSolid=false,kind=q2,contents=1,surface=|0,secondary=null" }, AdaptObs { key: "adapt-q1-sky-q2", value: "fraction=1,allSolid=false,startSolid=false,kind=q2,contents=1,surface=sky|4,secondary=null" }, AdaptObs { key: "adapt-q2-ladder-q1", value: "fraction=0.5,allSolid=false,startSolid=false,kind=q1,inOpen=true,inWater=false,surfaceFlags=8,contents=undef,plane=0,0,1;10" }, AdaptObs { key: "adapt-q2-surface-q3", value: "fraction=0.5,allSolid=false,startSolid=false,kind=q3,contents=1,surfaceFlags=130" }, AdaptObs { key: "adapt-q3-hit-q1", value: "fraction=0.25,allSolid=false,startSolid=false,kind=q1,inOpen=true,inWater=true,surfaceFlags=8,contents=undef,plane=0,0,1;10" }, AdaptObs { key: "adapt-q3-hit-q2", value: "fraction=0.25,allSolid=false,startSolid=false,kind=q2,contents=536870944,surface=|0,secondary=null" }, AdaptObs { key: "adapt-identity", value: "identity" }, AdaptObs { key: "adapt-pc-q2-q1", value: "kind=q1,contents=-4" }, AdaptObs { key: "adapt-pc-q1-q2", value: "kind=q2,stored=16,merged=16" }, AdaptObs { key: "adapt-pc-identity", value: "identity" }] },
];
