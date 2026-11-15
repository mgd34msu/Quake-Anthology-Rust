// Generated from /tmp/seat_out.json by /tmp/gen_seat.py.
// TS oracle: /tmp/seat_golden.ts (input/seat.ts).

/// One recorded observation (`key`, canonical value).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SeatObs {
    pub key: &'static str,
    pub value: &'static str,
}

pub struct SeatCase {
    pub name: &'static str,
    pub obs: &'static [SeatObs],
}

pub const SEAT_CASES: &[&SeatCase] = &[
    &SeatCase {
        name: "bind-key-sample",
        obs: &[
            SeatObs {
                key: "press",
                value: "true",
            },
            SeatObs {
                key: "sample",
                value: "any=1;buttons=forward:1,true,true",
            },
            SeatObs {
                key: "release",
                value: "true",
            },
            SeatObs {
                key: "held",
                value: "false",
            },
        ],
    },
    &SeatCase {
        name: "mouse-motion-wheel",
        obs: &[
            SeatObs {
                key: "mouse",
                value: "3,4",
            },
            SeatObs {
                key: "any",
                value: "0",
            },
        ],
    },
    &SeatCase {
        name: "impulse",
        obs: &[
            SeatObs {
                key: "impulse",
                value: "7",
            },
            SeatObs {
                key: "after",
                value: "0",
            },
            SeatObs {
                key: "range",
                value: "RangeError",
            },
        ],
    },
    &SeatCase {
        name: "wrong-seat",
        obs: &[SeatObs {
            key: "context",
            value: "Input command context must belong to its local seat",
        }],
    },
    &SeatCase {
        name: "timestamp-error",
        obs: &[SeatObs {
            key: "error",
            value: "RangeError",
        }],
    },
    &SeatCase {
        name: "profile-held",
        obs: &[SeatObs {
            key: "error",
            value: "Input profile requires released keys",
        }],
    },
];
