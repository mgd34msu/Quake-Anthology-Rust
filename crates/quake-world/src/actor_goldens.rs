// Generated from /tmp/actor_out.json by /tmp/gen_actor.py.
// TS oracle: /tmp/actor_golden.ts (world/collision/body.ts box branches).

/// One recorded observation (`key`, canonical value).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ActorObs {
    pub key: &'static str,
    pub value: &'static str,
}

pub struct ActorCase {
    pub name: &'static str,
    pub obs: &'static [ActorObs],
}

pub const ACTOR_CASES: &[&ActorCase] = &[
    &ActorCase { name: "q1", obs: &[ActorObs { key: "q1-box-hit", value: "fraction=0.373046875,allSolid=false,startSolid=false,hit=actor,inOpen=true,inWater=false,contact=plane,end=-2.03125,0,0" }, ActorObs { key: "q1-box-miss", value: "fraction=1,allSolid=false,startSolid=false,hit=none,inOpen=true,inWater=false,contact=none,end=8,10,0" }, ActorObs { key: "q1-box-inside", value: "fraction=1,allSolid=false,startSolid=true,hit=actor,inOpen=true,inWater=false,contact=none,end=8,0,0" }] },
    &ActorCase { name: "q2", obs: &[ActorObs { key: "q2-box-hit", value: "fraction=0.373046875,allSolid=false,startSolid=false,hit=actor,contents=33554432,surface=set,secondary=null" }, ActorObs { key: "q2-box-miss", value: "fraction=1,allSolid=false,startSolid=false,hit=none,contents=0,surface=set,secondary=null" }] },
];
