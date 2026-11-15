// Generated from /tmp/resname_out.json by /tmp/gen_resname.py.
// TS oracle: /tmp/resname_golden.ts (resource-name-index.ts).

/// One recorded observation (`key`, canonical value).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ResNameObs {
    pub key: &'static str,
    pub value: &'static str,
}

pub struct ResNameCase {
    pub name: &'static str,
    pub capacity: u32,
    pub reserved: &'static [u32],
    pub ops: &'static str,
    pub obs: &'static [ResNameObs],
}

pub const RESNAME_CASES: &[&ResNameCase] = &[
    &ResNameCase {
        name: "lookup-basic",
        capacity: 7,
        reserved: &[2],
        ops: "s:1:model/a;s:3:model/c;f:model/a;f:model/c;f:;f:missing",
        obs: &[ResNameObs { key: "find:model/a", value: "1" }, ResNameObs { key: "find:model/c", value: "3" }, ResNameObs { key: "find:", value: "0" }, ResNameObs { key: "find:missing", value: "4" }],
    },
    &ResNameCase {
        name: "first-hole",
        capacity: 8,
        reserved: &[],
        ops: "s:1:a;s:4:b;s:5:c;f:a;f:missing;s:2:x;f:missing;f:b",
        obs: &[ResNameObs { key: "find:a", value: "1" }, ResNameObs { key: "find:missing", value: "2" }, ResNameObs { key: "find:missing", value: "3" }, ResNameObs { key: "find:b", value: "3" }],
    },
    &ResNameCase {
        name: "duplicates-earliest",
        capacity: 7,
        reserved: &[],
        ops: "s:1:dup;s:4:dup;s:6:dup;f:dup;s:1:gone;f:dup;s:4:;f:dup;f:missing",
        obs: &[ResNameObs { key: "find:dup", value: "1" }, ResNameObs { key: "find:dup", value: "2" }, ResNameObs { key: "find:dup", value: "2" }, ResNameObs { key: "find:missing", value: "2" }],
    },
    &ResNameCase {
        name: "reserved-skip",
        capacity: 5,
        reserved: &[1, 3],
        ops: "f:x;s:2:a;f:x;s:4:b;f:x",
        obs: &[ResNameObs { key: "find:x", value: "2" }, ResNameObs { key: "find:x", value: "4" }, ResNameObs { key: "find:x", value: "null" }],
    },
    &ResNameCase {
        name: "clear-reset",
        capacity: 7,
        reserved: &[2],
        ops: "s:1:model/a;s:3:model/c;x;f:model/a;f:missing;s:1:full;s:3:full;s:4:full;s:5:full;s:6:full;f:full;f:missing",
        obs: &[ResNameObs { key: "find:model/a", value: "1" }, ResNameObs { key: "find:missing", value: "1" }, ResNameObs { key: "find:full", value: "1" }, ResNameObs { key: "find:missing", value: "null" }],
    },
    &ResNameCase {
        name: "full-null",
        capacity: 4,
        reserved: &[],
        ops: "s:1:a;s:2:b;s:3:c;f:missing;f:a",
        obs: &[ResNameObs { key: "find:missing", value: "null" }, ResNameObs { key: "find:a", value: "1" }],
    },
    &ResNameCase {
        name: "out-of-range-set",
        capacity: 7,
        reserved: &[2],
        ops: "s:0:x;s:7:x;s:2:x;f:x;f:",
        obs: &[ResNameObs { key: "find:x", value: "1" }, ResNameObs { key: "find:", value: "0" }],
    },
    &ResNameCase {
        name: "same-value-set",
        capacity: 6,
        reserved: &[],
        ops: "s:1:a;s:1:a;f:a;f:missing;s:2:;f:missing",
        obs: &[ResNameObs { key: "find:a", value: "1" }, ResNameObs { key: "find:missing", value: "2" }, ResNameObs { key: "find:missing", value: "2" }],
    },
    &ResNameCase {
        name: "invalid-capacity",
        capacity: 0,
        reserved: &[],
        ops: "f:x",
        obs: &[ResNameObs { key: "error", value: "Invalid resource capacity" }],
    },
    &ResNameCase {
        name: "capacity-one",
        capacity: 1,
        reserved: &[],
        ops: "f:x;f:;s:1:a;f:a",
        obs: &[ResNameObs { key: "find:x", value: "null" }, ResNameObs { key: "find:", value: "0" }, ResNameObs { key: "find:a", value: "null" }],
    },
    &ResNameCase {
        name: "fuzz-100",
        capacity: 7,
        reserved: &[2],
        ops: "lcg:17:100",
        obs: &[ResNameObs { key: "steps", value: "0,1,1,1,1|0,1,1,1,1|0,1,1,1,1|0,1,1,1,1|0,1,1,1,1|0,1,1,1,1|0,4,3,1,4|0,4,3,1,4|0,1,3,4,4|0,1,3,5,null|0,1,3,3,3|0,1,3,3,3|0,1,3,3,3|0,1,3,3,3|0,1,3,3,3|0,1,3,3,3|0,1,3,3,3|0,1,3,3,3|0,3,1,3,3|0,3,1,3,3|0,4,1,3,6|0,4,1,3,6|0,3,1,3,3|0,3,1,3,3|0,3,1,3,3|0,3,1,3,3|0,3,1,3,3|0,3,1,3,3|0,3,1,3,3|0,3,1,3,3|0,3,1,3,3|0,3,1,3,3|0,3,1,3,3|0,3,1,3,3|0,4,1,4,4|0,4,1,4,4|0,4,1,3,4|0,4,1,3,4|0,4,1,3,4|0,5,1,3,null|0,1,1,1,1|0,1,1,1,1|0,1,1,1,1|0,1,1,1,1|0,1,1,1,1|0,1,1,1,1|0,1,1,1,1|0,1,1,1,1|0,1,1,1,1|0,1,1,1,1|0,3,1,3,3|0,3,1,3,3|0,1,1,1,1|0,1,1,1,1|0,1,1,1,1|0,1,1,1,1|0,1,1,1,1|0,1,1,1,1|0,1,1,1,1|0,1,1,1,1|0,1,1,1,1|0,1,1,1,1|0,1,1,1,1|0,1,1,1,1|0,1,1,1,1|0,1,1,1,1|0,1,1,1,1|0,1,1,1,1|0,1,1,1,1|0,1,1,1,1|0,1,1,1,1|0,1,1,1,1|0,1,1,1,1|0,1,1,1,1|0,1,1,1,1|0,1,1,1,1|0,4,1,5,6|0,4,1,5,null|0,4,1,3,null|0,4,1,3,null|0,4,1,3,null|0,null,1,3,null|0,3,1,4,null|0,3,1,4,null|0,1,1,1,1|0,1,1,1,1|0,1,1,1,1|0,1,1,1,1|0,1,1,1,1|0,1,1,1,1|0,1,1,1,1|0,1,1,1,1|0,1,1,1,1|0,1,1,1,1|0,1,1,1,1|0,1,1,1,1|0,5,1,3,null|0,5,1,3,null|0,1,4,3,null|0,1,null,3,null" }],
    },
];
