// Generated from /tmp/bind_out.json by /tmp/gen_bind.py.
// TS oracle: /tmp/bind_golden.ts (input/binding-store.ts, input/mouse-buttons.ts).

/// One recorded observation (`key`, canonical value).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BindObs {
    pub key: &'static str,
    pub value: &'static str,
}

pub struct BindCase {
    pub name: &'static str,
    pub obs: &'static [BindObs],
}

pub const BIND_CASES: &[&BindCase] = &[
    &BindCase {
        name: "keys",
        obs: &[
            BindObs {
                key: "key",
                value: "key:97",
            },
            BindObs {
                key: "key-zero",
                value: "key:0",
            },
            BindObs {
                key: "mouse-button",
                value: "mouse:2",
            },
            BindObs {
                key: "pad",
                value: "pad:1:button:0",
            },
            BindObs {
                key: "axis",
                value: "pad:2:axis:left-x:positive",
            },
            BindObs {
                key: "axis-negative",
                value: "pad:2:axis:left-x:negative",
            },
            BindObs {
                key: "axis-other",
                value: "pad:2:axis:right-y:positive",
            },
        ],
    },
    &BindCase {
        name: "store-seed",
        obs: &[
            BindObs {
                key: "bindings",
                value: "key:97=action:jump;mouse:2=command:attack;pad:1:button:0=action:use",
            },
            BindObs {
                key: "lookup-key",
                value: "action:jump",
            },
            BindObs {
                key: "lookup-missing",
                value: "null",
            },
            BindObs {
                key: "lookup-mouse",
                value: "command:attack",
            },
        ],
    },
    &BindCase {
        name: "store-rebind",
        obs: &[
            BindObs {
                key: "bindings",
                value: "key:97=command:rebind;mouse:2=command:attack;pad:1:button:0=action:use",
            },
            BindObs {
                key: "lookup-key",
                value: "command:rebind",
            },
        ],
    },
    &BindCase {
        name: "store-unbind",
        obs: &[
            BindObs {
                key: "bindings",
                value: "mouse:2=command:attack;pad:1:button:0=action:use",
            },
            BindObs {
                key: "lookup-key",
                value: "null",
            },
        ],
    },
    &BindCase {
        name: "store-unbind-missing",
        obs: &[BindObs {
            key: "bindings",
            value: "mouse:2=command:attack;pad:1:button:0=action:use",
        }],
    },
    &BindCase {
        name: "store-clear",
        obs: &[
            BindObs {
                key: "bindings",
                value: "",
            },
            BindObs {
                key: "count",
                value: "0",
            },
        ],
    },
    &BindCase {
        name: "store-empty",
        obs: &[
            BindObs {
                key: "bindings",
                value: "",
            },
            BindObs {
                key: "lookup",
                value: "null",
            },
        ],
    },
    &BindCase {
        name: "mouse-buttons",
        obs: &[
            BindObs {
                key: "quake-0",
                value: "0",
            },
            BindObs {
                key: "quake-1",
                value: "1",
            },
            BindObs {
                key: "quake-2",
                value: "3",
            },
            BindObs {
                key: "quake-3",
                value: "2",
            },
            BindObs {
                key: "quake-4",
                value: "4",
            },
            BindObs {
                key: "quake-neg",
                value: "-1",
            },
            BindObs {
                key: "physical-0",
                value: "0",
            },
            BindObs {
                key: "physical-2",
                value: "3",
            },
            BindObs {
                key: "physical-3",
                value: "2",
            },
            BindObs {
                key: "physical-4",
                value: "4",
            },
        ],
    },
];
