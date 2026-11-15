// Generated from /tmp/clientoutputs_out.json by /tmp/gen_clientoutputs.py.
// TS oracle: /tmp/clientoutputs_golden.ts (mod-client-outputs.ts).

/// One recorded observation (`key`, canonical value).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClientOutputsObs {
    pub key: &'static str,
    pub value: &'static str,
}

pub struct ClientOutputsCase {
    pub name: &'static str,
    pub obs: &'static [ClientOutputsObs],
}

pub const CLIENTOUTPUTS_CASES: &[&ClientOutputsCase] = &[
    &ClientOutputsCase {
        name: "read-body-shape",
        obs: &[ClientOutputsObs {
            key: "value",
            value: "body-shape=-16,-16,-16|16,16,16",
        }],
    },
    &ClientOutputsCase {
        name: "read-view-offset-field",
        obs: &[ClientOutputsObs {
            key: "value",
            value: "view-offset=1,2,3",
        }],
    },
    &ClientOutputsCase {
        name: "read-view-offset-height",
        obs: &[ClientOutputsObs {
            key: "value",
            value: "view-offset=0,0,56.5",
        }],
    },
    &ClientOutputsCase {
        name: "read-movement-mode",
        obs: &[ClientOutputsObs {
            key: "value",
            value: "movement-mode=noclip",
        }],
    },
    &ClientOutputsCase {
        name: "read-movement-mode-undeclared",
        obs: &[ClientOutputsObs {
            key: "error",
            value: "Undeclared source movement mode 2",
        }],
    },
    &ClientOutputsCase {
        name: "read-stance",
        obs: &[ClientOutputsObs {
            key: "value",
            value: "stance=true",
        }],
    },
    &ClientOutputsCase {
        name: "read-masked-nonintegral",
        obs: &[ClientOutputsObs {
            key: "error",
            value: "Client output requires a finite source value, integral when masked",
        }],
    },
    &ClientOutputsCase {
        name: "validate-dup-channel",
        obs: &[ClientOutputsObs {
            key: "error",
            value: "Duplicate source client output channel",
        }],
    },
    &ClientOutputsCase {
        name: "validate-mask-bad",
        obs: &[ClientOutputsObs {
            key: "error",
            value: "Invalid source client output mask",
        }],
    },
    &ClientOutputsCase {
        name: "validate-values-escape",
        obs: &[ClientOutputsObs {
            key: "error",
            value: "Source output values escape their declared mask",
        }],
    },
    &ClientOutputsCase {
        name: "validate-ambiguous",
        obs: &[ClientOutputsObs {
            key: "error",
            value: "Ambiguous source client output values",
        }],
    },
    &ClientOutputsCase {
        name: "claim-publish-read",
        obs: &[ClientOutputsObs {
            key: "value",
            value: "view=1,2,3 mode=- stance=-",
        }],
    },
    &ClientOutputsCase {
        name: "claim-conflict",
        obs: &[ClientOutputsObs {
            key: "error",
            value:
                "Client view-offset is already owned by test:mod; other:mod cannot also claim it",
        }],
    },
    &ClientOutputsCase {
        name: "claim-dup-channel",
        obs: &[ClientOutputsObs {
            key: "error",
            value: "Duplicate component client output channel",
        }],
    },
    &ClientOutputsCase {
        name: "publish-backwards",
        obs: &[ClientOutputsObs {
            key: "error",
            value: "Client body output has backwards bounds",
        }],
    },
    &ClientOutputsCase {
        name: "publish-nan",
        obs: &[ClientOutputsObs {
            key: "error",
            value: "Client output vector must be finite",
        }],
    },
    &ClientOutputsCase {
        name: "publish-dead-actor",
        obs: &[ClientOutputsObs {
            key: "error",
            value: "Component client output requires the current client actor",
        }],
    },
    &ClientOutputsCase {
        name: "publish-wrong-len",
        obs: &[ClientOutputsObs {
            key: "error",
            value: "Client output publication differs from its declared channels",
        }],
    },
    &ClientOutputsCase {
        name: "publish-undeclared",
        obs: &[ClientOutputsObs {
            key: "error",
            value: "Undeclared component client output",
        }],
    },
    &ClientOutputsCase {
        name: "source-publish",
        obs: &[ClientOutputsObs {
            key: "value",
            value: "true:true:view=9,8,7 mode=- stance=true",
        }],
    },
];
