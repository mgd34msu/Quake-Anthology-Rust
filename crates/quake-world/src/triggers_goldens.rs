// Generated from /tmp/triggers_out.json by /tmp/gen_triggers.py.
// TS oracle: /tmp/triggers_golden.ts (touchQ1Triggers, world/actors/triggers.ts).

/// One recorded observation (`key`, canonical value).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TriggerObs {
    pub key: &'static str,
    pub value: &'static str,
}

pub struct TriggerCase {
    pub name: &'static str,
    pub obs: &'static [TriggerObs],
}

pub const TRIGGER_CASES: &[&TriggerCase] = &[
    &TriggerCase { name: "no-linked", obs: &[TriggerObs { key: "touches", value: "" }] },
    &TriggerCase { name: "dead-at-entry", obs: &[TriggerObs { key: "touches", value: "" }] },
    &TriggerCase { name: "one-trigger", obs: &[TriggerObs { key: "touches", value: "self=1:0 other=0:0 plane=null surface=null" }] },
    &TriggerCase { name: "skip-same", obs: &[TriggerObs { key: "touches", value: "" }] },
    &TriggerCase { name: "skip-nontrigger", obs: &[TriggerObs { key: "touches", value: "" }] },
    &TriggerCase { name: "multi-trigger", obs: &[TriggerObs { key: "touches", value: "self=1:0 other=0:0 plane=null surface=null;self=2:0 other=0:0 plane=null surface=null" }] },
    &TriggerCase { name: "no-overlap", obs: &[TriggerObs { key: "touches", value: "" }] },
    &TriggerCase { name: "skip-dead-candidate", obs: &[TriggerObs { key: "touches", value: "" }] },
];
