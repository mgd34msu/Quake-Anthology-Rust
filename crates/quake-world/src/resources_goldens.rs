// Generated from /tmp/resources_out.json by /tmp/gen_resources.py.
// TS oracle: /tmp/resources_golden.ts (world/session/resources.ts).

/// One recorded observation (`key`, canonical value).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ResourcesObs {
    pub key: &'static str,
    pub value: &'static str,
}

pub struct ResourcesCase {
    pub name: &'static str,
    pub obs: &'static [ResourcesObs],
}

pub const RESOURCES_CASES: &[&ResourcesCase] = &[
    &ResourcesCase {
        name: "reverse-order",
        obs: &[ResourcesObs {
            key: "value",
            value: "c,b,a",
        }],
    },
    &ResourcesCase {
        name: "double-close",
        obs: &[ResourcesObs {
            key: "value",
            value: "a:true",
        }],
    },
    &ResourcesCase {
        name: "assert-open-after-close",
        obs: &[ResourcesObs {
            key: "error",
            value: "World resources is closed",
        }],
    },
    &ResourcesCase {
        name: "is-closed",
        obs: &[ResourcesObs {
            key: "value",
            value: "false:true",
        }],
    },
    &ResourcesCase {
        name: "own",
        obs: &[ResourcesObs {
            key: "value",
            value: "owned",
        }],
    },
    &ResourcesCase {
        name: "errors-aggregate",
        obs: &[ResourcesObs {
            key: "error",
            value: "Failed to close mod-scope",
        }],
    },
    &ResourcesCase {
        name: "error-count",
        obs: &[ResourcesObs {
            key: "value",
            value: "count=2",
        }],
    },
];
