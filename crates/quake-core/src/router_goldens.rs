// Generated from /tmp/router_out.json by /tmp/gen_router.py.
// TS oracle: /tmp/router_golden.ts (input/router.ts).

/// One recorded observation (`key`, canonical value).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RouterObs {
    pub key: &'static str,
    pub value: &'static str,
}

pub struct RouterCase {
    pub name: &'static str,
    pub obs: &'static [RouterObs],
}

pub const ROUTER_CASES: &[&RouterCase] = &[
    &RouterCase {
        name: "construct",
        obs: &[
            RouterObs {
                key: "keyboard",
                value: "ok",
            },
            RouterObs {
                key: "inputs",
                value: "2",
            },
        ],
    },
    &RouterCase {
        name: "duplicate-seat",
        obs: &[RouterObs {
            key: "error",
            value: "Duplicate input seat",
        }],
    },
    &RouterCase {
        name: "source-joystick",
        obs: &[
            RouterObs {
                key: "keyboard",
                value: "null",
            },
            RouterObs {
                key: "pad",
                value: "5",
            },
            RouterObs {
                key: "after",
                value: "null",
            },
        ],
    },
    &RouterCase {
        name: "source-joystick-bad-seat",
        obs: &[RouterObs {
            key: "error",
            value: "Source joystick seat is not active",
        }],
    },
    &RouterCase {
        name: "retain",
        obs: &[
            RouterObs {
                key: "error",
                value: "",
            },
            RouterObs {
                key: "inputs",
                value: "1",
            },
        ],
    },
    &RouterCase {
        name: "retain-duplicate",
        obs: &[RouterObs {
            key: "error",
            value: "Retained input seats must be distinct current owners",
        }],
    },
    &RouterCase {
        name: "controller-selection",
        obs: &[RouterObs {
            key: "selection",
            value: "none",
        }],
    },
    &RouterCase {
        name: "controller-selection-missing",
        obs: &[RouterObs {
            key: "error",
            value: "Unknown input seat",
        }],
    },
    &RouterCase {
        name: "publish",
        obs: &[
            RouterObs {
                key: "inputs",
                value: "2",
            },
            RouterObs {
                key: "keyboard",
                value: "ok",
            },
        ],
    },
    &RouterCase {
        name: "gyro-no-platform",
        obs: &[
            RouterObs {
                key: "gyro",
                value: "disconnected:Seat has no assigned controller",
            },
            RouterObs {
                key: "calibration",
                value: "disconnected:Seat has no assigned controller",
            },
        ],
    },
    &RouterCase {
        name: "gyro-missing-seat",
        obs: &[RouterObs {
            key: "error",
            value: "Gyro route refers to an unregistered seat",
        }],
    },
];
