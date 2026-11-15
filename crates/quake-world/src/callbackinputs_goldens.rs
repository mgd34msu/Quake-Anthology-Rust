// Generated from /tmp/callbackinputs_out.json by /tmp/gen_callbackinputs.py.
// TS oracle: /tmp/callbackinputs_golden.ts (mod-callback-inputs.ts).

/// One recorded observation (`key`, canonical value).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CallbackInputsObs {
    pub key: &'static str,
    pub value: &'static str,
}

pub struct CallbackInputsCase {
    pub name: &'static str,
    pub stage: &'static str,
    pub operation: &'static str,
    pub obs: &'static [CallbackInputsObs],
}

pub const CALLBACKINPUTS_CASES: &[&CallbackInputsCase] = &[
    &CallbackInputsCase {
        name: "damage",
        stage: "modify",
        operation: "damage",
        obs: &[CallbackInputsObs {
            key: "inputs",
            value: "self,time,attacker,inflictor,amount,knockback,direction,point,normal",
        }],
    },
    &CallbackInputsCase {
        name: "damage-observe",
        stage: "observe",
        operation: "damage",
        obs: &[CallbackInputsObs {
            key: "inputs",
            value: "self,time,result,attacker,inflictor,amount,knockback,direction,point,normal",
        }],
    },
    &CallbackInputsCase {
        name: "inventory-give",
        stage: "modify",
        operation: "inventory.give",
        obs: &[CallbackInputsObs {
            key: "inputs",
            value: "self,time,item,amount",
        }],
    },
    &CallbackInputsCase {
        name: "inventory-consume",
        stage: "observe",
        operation: "inventory.consume",
        obs: &[CallbackInputsObs {
            key: "inputs",
            value: "self,time,result,item,amount",
        }],
    },
    &CallbackInputsCase {
        name: "actor-use",
        stage: "modify",
        operation: "actor.use",
        obs: &[CallbackInputsObs {
            key: "inputs",
            value: "self,time,other,activator",
        }],
    },
    &CallbackInputsCase {
        name: "actor-touch",
        stage: "modify",
        operation: "actor.touch",
        obs: &[CallbackInputsObs {
            key: "inputs",
            value: "self,time,other",
        }],
    },
    &CallbackInputsCase {
        name: "actor-think",
        stage: "modify",
        operation: "actor.think",
        obs: &[CallbackInputsObs {
            key: "inputs",
            value: "self,time,elapsed",
        }],
    },
    &CallbackInputsCase {
        name: "actor-pain",
        stage: "modify",
        operation: "actor.pain",
        obs: &[CallbackInputsObs {
            key: "inputs",
            value: "self,time,attacker,amount,knockback",
        }],
    },
    &CallbackInputsCase {
        name: "unknown-operation",
        stage: "modify",
        operation: "actor.jump",
        obs: &[CallbackInputsObs {
            key: "inputs",
            value: "self,time,attacker,inflictor,amount,knockback,point",
        }],
    },
    &CallbackInputsCase {
        name: "unknown-stage",
        stage: "weird",
        operation: "actor.use",
        obs: &[CallbackInputsObs {
            key: "inputs",
            value: "self,time,other,activator",
        }],
    },
    &CallbackInputsCase {
        name: "unknown-both",
        stage: "",
        operation: "",
        obs: &[CallbackInputsObs {
            key: "inputs",
            value: "self,time,attacker,inflictor,amount,knockback,point",
        }],
    },
    &CallbackInputsCase {
        name: "observe-default",
        stage: "observe",
        operation: "actor.jump",
        obs: &[CallbackInputsObs {
            key: "inputs",
            value: "self,time,result,attacker,inflictor,amount,knockback,point",
        }],
    },
];
