// Generated from /tmp/q2r_out.json by /tmp/gen_q2r.py.
// TS oracle: /tmp/q2r_golden.ts (core/random/q2-rerelease.ts).

/// One recorded observation (`key`, canonical value).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q2rObs {
    pub key: &'static str,
    pub value: &'static str,
}

pub struct Q2rCase {
    pub name: &'static str,
    pub obs: &'static [Q2rObs],
}

pub const Q2R_CASES: &[&Q2rCase] = &[
    &Q2rCase { name: "default", obs: &[Q2rObs { key: "default-words", value: "3499211612,581869302,3890346734,3586334585,545404204,4161255391,3922919429,949333985" }, Q2rObs { key: "default-float", value: "0.6323592662811279" }, Q2rObs { key: "default-float10", value: "3.0816702842712402" }, Q2rObs { key: "default-float-range", value: "-4.024596214294434" }, Q2rObs { key: "default-int", value: "2350294565" }, Q2rObs { key: "default-int100", value: "27" }, Q2rObs { key: "default-int-range", value: "-32" }, Q2rObs { key: "default-int64", value: "937630385" }, Q2rObs { key: "default-state", value: "16/16/a9efa657" }] },
    &Q2rCase { name: "seed", obs: &[Q2rObs { key: "seed-words", value: "2288500408,4254805660,2294099250,56498137,2188513626,3108979485,3064734188,580305671" }, Q2rObs { key: "seed-restore", value: "roundtrip" }, Q2rObs { key: "seed-draws", value: "12" }] },
    &Q2rCase { name: "twist", obs: &[Q2rObs { key: "twist-625th", value: "4178893912" }, Q2rObs { key: "twist-float", value: "14.221720695495605" }, Q2rObs { key: "twist-int", value: "648" }, Q2rObs { key: "twist-int64wide", value: "2966148846913625534" }, Q2rObs { key: "twist-ms", value: "40844057" }, Q2rObs { key: "twist-state", value: "6/630/f6e8d17a" }] },
    &Q2rCase { name: "edge", obs: &[Q2rObs { key: "edge-single", value: "7" }, Q2rObs { key: "edge-int64-eq", value: "99" }, Q2rObs { key: "edge-int32-min", value: "-2147483648" }, Q2rObs { key: "edge-ms-eq", value: "500" }, Q2rObs { key: "edge-float-eq", value: "3" }] },
    &Q2rCase { name: "errors", obs: &[Q2rObs { key: "error-bad-seed", value: "MT19937 seed must be uint32" }, Q2rObs { key: "error-bad-float-range", value: "Invalid rerelease float range" }, Q2rObs { key: "error-bad-int-range", value: "Empty rerelease int32 range" }, Q2rObs { key: "error-bad-int64-range", value: "Invalid rerelease int64 range" }, Q2rObs { key: "error-bad-ms", value: "Invalid rerelease int64 range" }, Q2rObs { key: "error-restore-words", value: "Invalid rerelease MT19937 checkpoint" }] },
];
