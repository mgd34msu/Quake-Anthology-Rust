// Generated from /tmp/objectives_out.json by /tmp/gen_objectives.py.
// TS oracle: /tmp/objectives_golden.ts (mod-objectives.ts).

/// One recorded observation (`key`, canonical value).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ObjectivesObs {
    pub key: &'static str,
    pub value: &'static str,
}

pub struct ObjectivesCase {
    pub name: &'static str,
    pub obs: &'static [ObjectivesObs],
}

pub const OBJECTIVES_CASES: &[&ObjectivesCase] = &[
    &ObjectivesCase { name: "owned-activate-read", obs: &[ObjectivesObs { key: "match", value: "quest:done:true:0:0:null:false" }, ObjectivesObs { key: "gates", value: "quest:true" }, ObjectivesObs { key: "storage", value: "s:quest-state=1|r:quest-carrier=0:0|i:" }] },
    &ObjectivesCase { name: "owned-change-invoke", obs: &[ObjectivesObs { key: "state", value: "open:false:null:null" }, ObjectivesObs { key: "storage", value: "s:quest-state=0|r:|i:quest-change<self=null,other=0:0,activator=null,amount=1,time=42.5>" }, ObjectivesObs { key: "objectives", value: "quest:open:false:null:null:false" }] },
    &ObjectivesCase { name: "borrowed-refresh", obs: &[ObjectivesObs { key: "result", value: "ok" }, ObjectivesObs { key: "storage", value: "s:loan-state=1|r:loan-carrier=0:0,loan-target=null|i:" }] },
    &ObjectivesCase { name: "borrowed-flush-writable", obs: &[ObjectivesObs { key: "result", value: "ok" }, ObjectivesObs { key: "storage", value: "s:loan-state=1|r:loan-carrier=null,loan-target=null|i:loan-change<self=null,other=null,activator=null,amount=1,time=42.5>" }, ObjectivesObs { key: "objectives", value: "loan:done:true:null:null:true" }] },
    &ObjectivesCase { name: "borrowed-flush-readonly", obs: &[ObjectivesObs { key: "result", value: "error:Original source wrote read-only objective loan" }, ObjectivesObs { key: "storage", value: "s:loan-state=1|r:loan-carrier=null,loan-target=null|i:" }] },
    &ObjectivesCase { name: "borrowed-no-owner", obs: &[ObjectivesObs { key: "result", value: "error:Borrowed objective loan requires its enabled source owner" }] },
    &ObjectivesCase { name: "owned-no-match", obs: &[ObjectivesObs { key: "error", value: "Declared objectives require destination match services" }] },
    &ObjectivesCase { name: "duplicate-id", obs: &[ObjectivesObs { key: "error", value: "Duplicate source objective channel" }] },
    &ObjectivesCase { name: "bad-state-values", obs: &[ObjectivesObs { key: "error", value: "Source objective requires distinct original values and shared stages" }] },
    &ObjectivesCase { name: "undeclared-state", obs: &[ObjectivesObs { key: "result", value: "error:Objective quest has undeclared original state 9" }, ObjectivesObs { key: "objectives", value: "" }] },
    &ObjectivesCase { name: "activate-unavailable", obs: &[ObjectivesObs { key: "result", value: "error:Original objective source is unavailable" }] },
    &ObjectivesCase { name: "borrowed-bad-stage", obs: &[ObjectivesObs { key: "result", value: "error:Objective loan cannot represent source stage done" }] },
    &ObjectivesCase { name: "activate-rollback", obs: &[ObjectivesObs { key: "result", value: "error:Objective quest is owned by test:mod; test:mod cannot claim it" }, ObjectivesObs { key: "objectives", value: "quest:open:false:null:null:false" }] },
    &ObjectivesCase { name: "close-then-noop", obs: &[ObjectivesObs { key: "flush", value: "ok" }, ObjectivesObs { key: "after", value: "ok" }, ObjectivesObs { key: "objectives", value: "" }] },
];
