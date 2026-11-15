// Generated from /tmp/hap_out.json by /tmp/gen_hap.py.
// TS oracle: /tmp/hap_golden.ts (input/haptics.ts).

/// One recorded observation (`key`, canonical value).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HapObs {
    pub key: &'static str,
    pub value: &'static str,
}

pub struct HapCase {
    pub name: &'static str,
    pub obs: &'static [HapObs],
}

pub const HAP_CASES: &[&HapCase] = &[
    &HapCase { name: "parse", obs: &[HapObs { key: "plain12", value: "rate=44100;samples=[10,20,30,40;50,60,70,80];loop=0,2,0" }, HapObs { key: "plain4", value: "rate=22050;samples=[1,2,3,4];loop=none" }, HapObs { key: "loop16", value: "rate=8000;samples=[1,2,3,4;5,6,7,8;9,10,11,12];loop=1,3,5" }] },
    &HapCase { name: "parse-errors", obs: &[HapObs { key: "bad-size", value: "Unsupported BNVIB metadata size 8" }, HapObs { key: "bad-format", value: "Unsupported BNVIB format" }, HapObs { key: "zero-rate", value: "BNVIB sample rate must be positive" }, HapObs { key: "odd-data", value: "BNVIB sample rate must be positive" }, HapObs { key: "loop-reversed", value: "BNVIB loop exceeds sample data" }, HapObs { key: "loop-overflow", value: "BNVIB loop exceeds sample data" }, HapObs { key: "truncated", value: "BNVIB:6: range of 2 bytes exceeds 6-byte input" }] },
    &HapCase { name: "freq", obs: &[HapObs { key: "byte0", value: "10" }, HapObs { key: "byte32", value: "20" }, HapObs { key: "byte255", value: "2505.1444789445122" }, HapObs { key: "byte16", value: "14.142135623730951" }] },
    &HapCase { name: "paths", obs: &[HapObs { key: "wav", value: "tactile/hits/boom.bnvib" }, HapObs { key: "hash-wav", value: "tactile/hits/boom.bnvib" }, HapObs { key: "ogg", value: "null" }, HapObs { key: "short", value: "tactile/a.bnvib" }, HapObs { key: "plain", value: "null" }, HapObs { key: "empty", value: "null" }] },
    &HapCase { name: "scheduler-plain", obs: &[HapObs { key: "results", value: "ok,unchanged,ok,unchanged,ok,unchanged,ok,unchanged,unchanged,false" }, HapObs { key: "events", value: "1,0,50;0.5019607843137255,0.25098039215686274,50;0,1,50;0,0,0" }] },
    &HapCase { name: "scheduler-loop", obs: &[HapObs { key: "results", value: "ok,ok,unchanged,ok,ok" }, HapObs { key: "events", value: "1,1,50;0,0,50;0,0,50;1,1,50" }] },
    &HapCase { name: "scheduler-strength", obs: &[HapObs { key: "results", value: "ok,ok,unchanged,0.5,Vibration strength must be between 0 and 1,Vibration strength must be between 0 and 1,Vibration strength must be between 0 and 1,ok" }, HapObs { key: "events", value: "0.7843137254901961,0.39215686274509803,50;0.39215686274509803,0.19607843137254902,50;0,0,0" }] },
];
