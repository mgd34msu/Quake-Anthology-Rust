// @generated from /tmp/actor2_golden.ts via Bun; do not edit by hand.
// Oracle expectations for actor capsule/model traces (body.ts third branch).

/// One recorded observation (`key`, canonical value).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Actor2Obs {
    pub key: &'static str,
    pub value: &'static str,
}

pub struct Actor2Case {
    pub name: &'static str,
    pub obs: &'static [Actor2Obs],
}

pub const ACTOR2_CASES: &[&Actor2Case] = &[
    &Actor2Case { name: "actor2", obs: &[
        Actor2Obs { key: "q1-capsule-box-hit", value: "fraction=0.3046875,allSolid=false,startSolid=false,hit=actor,inOpen=true,inWater=false,contact=plane,end=-3.125,0,0" } ,
        Actor2Obs { key: "q1-capsule-box-miss", value: "fraction=1,allSolid=false,startSolid=false,hit=none,inOpen=true,inWater=false,contact=none,end=8,10,0" } ,
        Actor2Obs { key: "q1-capsule-box-stationary", value: "fraction=0,allSolid=true,startSolid=true,hit=actor,inOpen=false,inWater=false,contact=none,end=0,0,0" } ,
        Actor2Obs { key: "q1-point-capsule-hit", value: "fraction=0.3671875,allSolid=false,startSolid=false,hit=actor,inOpen=true,inWater=false,contact=plane,end=-2.125,0,0" } ,
        Actor2Obs { key: "q1-box-capsule-hit", value: "fraction=0.3046875,allSolid=false,startSolid=false,hit=actor,inOpen=true,inWater=false,contact=plane,end=-3.125,0,0" } ,
        Actor2Obs { key: "q1-capsule-capsule-hit", value: "fraction=0.25000107288360596,allSolid=false,startSolid=false,hit=actor,inOpen=true,inWater=false,contact=plane,end=-3.9999828338623047,0,0" } ,
        Actor2Obs { key: "q1-capsule-capsule-stationary", value: "fraction=0,allSolid=true,startSolid=true,hit=actor,inOpen=false,inWater=false,contact=none,end=0,0,0" } ,
        Actor2Obs { key: "q1-point-capsule-stationary", value: "fraction=0,allSolid=true,startSolid=true,hit=actor,inOpen=false,inWater=false,contact=none,end=0,0,0" } ,
        Actor2Obs { key: "q3-capsule-box-hit", value: "fraction=0.3046875,allSolid=false,startSolid=false,hit=actor,contents=33554432,surfaceFlags=0" } ,
        Actor2Obs { key: "q3-capsule-capsule-hit", value: "fraction=0.25000107288360596,allSolid=false,startSolid=false,hit=actor,contents=33554432,surfaceFlags=0" } ,
    ] },
];
