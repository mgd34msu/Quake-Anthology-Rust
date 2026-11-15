// Generated from /tmp/clientinput_out.json by /tmp/gen_clientinput.py.
// TS oracle: /tmp/clientinput_golden.ts (mod-objectives.ts).

/// One recorded observation (`key`, canonical value).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClientInputObs {
    pub key: &'static str,
    pub value: &'static str,
}

pub struct ClientInputCase {
    pub name: &'static str,
    pub obs: &'static [ClientInputObs],
}

pub const CLIENTINPUT_CASES: &[&ClientInputCase] = &[
    &ClientInputCase {
        name: "nested-contexts",
        obs: &[
            ClientInputObs {
                key: "calls",
                value: "enter:1 enter:2 finish:2 late:2 close:2 finish:1 close:1",
            },
            ClientInputObs {
                key: "current",
                value: "0",
            },
            ClientInputObs {
                key: "checkpoint",
                value: "2",
            },
        ],
    },
    &ClientInputCase {
        name: "after-only-failures",
        obs: &[
            ClientInputObs {
                key: "error",
                value: "Component input callback and cleanup failed",
            },
            ClientInputObs {
                key: "opened",
                value: "1",
            },
            ClientInputObs {
                key: "invoked",
                value: "1",
            },
            ClientInputObs {
                key: "closed",
                value: "1",
            },
            ClientInputObs {
                key: "checkpoint",
                value: "1",
            },
        ],
    },
    &ClientInputCase {
        name: "removal-during-open",
        obs: &[
            ClientInputObs {
                key: "closed",
                value: "1",
            },
            ClientInputObs {
                key: "invoked",
                value: "0",
            },
            ClientInputObs {
                key: "checkpoint",
                value: "1",
            },
        ],
    },
    &ClientInputCase {
        name: "nested-retire-open",
        obs: &[
            ClientInputObs {
                key: "closed",
                value: "2,1",
            },
            ClientInputObs {
                key: "current",
                value: "0",
            },
            ClientInputObs {
                key: "checkpoint",
                value: "2",
            },
        ],
    },
    &ClientInputCase {
        name: "nested-retire-after",
        obs: &[
            ClientInputObs {
                key: "closed",
                value: "2,1",
            },
            ClientInputObs {
                key: "current",
                value: "0",
            },
            ClientInputObs {
                key: "checkpoint",
                value: "2",
            },
        ],
    },
    &ClientInputCase {
        name: "output-adapter-missing",
        obs: &[ClientInputObs {
            key: "error",
            value: "Source input output adapter is unavailable",
        }],
    },
    &ClientInputCase {
        name: "before-outputs",
        obs: &[
            ClientInputObs {
                key: "calls",
                value: "enter",
            },
            ClientInputObs {
                key: "impulse",
                value: "42",
            },
            ClientInputObs {
                key: "buttons",
                value: "0",
            },
            ClientInputObs {
                key: "checkpoint",
                value: "1",
            },
        ],
    },
];
