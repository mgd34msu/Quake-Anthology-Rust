// Generated from /tmp/pitch_out.json by /tmp/gen_pitch.py.
// TS oracle: /tmp/pitch_golden.ts (input/pitch-drift.ts, input/source-midi.ts).

/// One recorded observation (`key`, canonical value).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PitchObs {
    pub key: &'static str,
    pub value: &'static str,
}

pub struct PitchCase {
    pub name: &'static str,
    pub obs: &'static [PitchObs],
}

pub const PITCH_CASES: &[&PitchCase] = &[
    &PitchCase {
        name: "drift-idle",
        obs: &[PitchObs {
            key: "initial",
            value: "100",
        }],
    },
    &PitchCase {
        name: "drift-fall",
        obs: &[
            PitchObs {
                key: "moving-pos",
                value: "50",
            },
            PitchObs {
                key: "moving-pos2",
                value: "50",
            },
            PitchObs {
                key: "moving-pos3",
                value: "50",
            },
            PitchObs {
                key: "moving-pos4",
                value: "50",
            },
            PitchObs {
                key: "moving-pos5",
                value: "50",
            },
            PitchObs {
                key: "moving-pos6",
                value: "50",
            },
            PitchObs {
                key: "moving-pos7",
                value: "50",
            },
            PitchObs {
                key: "moving-pos8",
                value: "50",
            },
            PitchObs {
                key: "moving-pos9",
                value: "50",
            },
            PitchObs {
                key: "moving-pos10",
                value: "50",
            },
        ],
    },
    &PitchCase {
        name: "drift-manual-start-disabled",
        obs: &[
            PitchObs {
                key: "manual",
                value: "50",
            },
            PitchObs {
                key: "start",
                value: "58",
            },
            PitchObs {
                key: "moving",
                value: "58.128",
            },
            PitchObs {
                key: "disabled",
                value: "50",
            },
            PitchObs {
                key: "ungrounded",
                value: "50",
            },
            PitchObs {
                key: "exact",
                value: "100",
            },
            PitchObs {
                key: "down",
                value: "150",
            },
        ],
    },
    &PitchCase {
        name: "drift-threshold-slow",
        obs: &[
            PitchObs {
                key: "slow1",
                value: "50",
            },
            PitchObs {
                key: "slow2",
                value: "50",
            },
            PitchObs {
                key: "slow3",
                value: "50",
            },
            PitchObs {
                key: "fast",
                value: "50",
            },
            PitchObs {
                key: "custom-speed-direct",
                value: "51.6",
            },
            PitchObs {
                key: "custom-speed-moving",
                value: "51.6256",
            },
        ],
    },
    &PitchCase {
        name: "midi-notes",
        obs: &[
            PitchObs {
                key: "note-on",
                value: "217,1,777",
            },
            PitchObs {
                key: "note-off",
                value: "221,0,777",
            },
            PitchObs {
                key: "vel-zero",
                value: "222,0,777;222,1,777",
            },
            PitchObs {
                key: "wrong-channel",
                value: "",
            },
            PitchObs {
                key: "running-status",
                value: "217,1,777;219,1,777",
            },
            PitchObs {
                key: "realtime",
                value: "217,1,777",
            },
            PitchObs {
                key: "program-change",
                value: "217,1,777",
            },
            PitchObs {
                key: "pressure",
                value: "217,1,777",
            },
            PitchObs {
                key: "low-note",
                value: "",
            },
            PitchObs {
                key: "high-note",
                value: "",
            },
            PitchObs {
                key: "edge-99",
                value: "",
            },
            PitchObs {
                key: "edge-100",
                value: "",
            },
            PitchObs {
                key: "status-96-chan",
                value: "217,1,777",
            },
            PitchObs {
                key: "lone-data",
                value: "",
            },
            PitchObs {
                key: "incomplete",
                value: "",
            },
            PitchObs {
                key: "sys-ex-start",
                value: "217,1,777",
            },
        ],
    },
    &PitchCase {
        name: "midi-split-feed",
        obs: &[PitchObs {
            key: "split",
            value: "221,1,2",
        }],
    },
    &PitchCase {
        name: "midi-reset",
        obs: &[PitchObs {
            key: "after-reset",
            value: "217,1,1;220,1,3",
        }],
    },
];
