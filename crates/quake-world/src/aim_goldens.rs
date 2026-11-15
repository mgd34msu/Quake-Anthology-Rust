// Generated from /tmp/qcaim_out.json by /tmp/gen_qcaim.py.
// TS oracle: /tmp/qcaim_golden.ts (aimQ1, scene-free).

/// One f32-exact 3-vector (components as IEEE754 bits).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AimVec {
    pub x: u32,
    pub y: u32,
    pub z: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AimBody {
    pub origin: AimVec,
    pub min: AimVec,
    pub max: AimVec,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AimActor {
    pub body: Option<AimBody>,
    pub eligible: bool,
}

pub struct AimCase {
    pub name: &'static str,
    pub origin: AimVec,
    pub forward: AimVec,
    pub threshold: u64,
    pub actors: &'static [AimActor],
    pub trace: &'static [Option<usize>],
    pub expected: AimVec,
    pub trace_calls: &'static [(AimVec, AimVec)],
}

pub const AIM_CASES: &[&AimCase] = &[
    &AimCase {
        name: "straight-hit",
        origin: AimVec {
            x: 0x00000000,
            y: 0x00000000,
            z: 0x00000000,
        },
        forward: AimVec {
            x: 0x3f800000,
            y: 0x00000000,
            z: 0x00000000,
        },
        threshold: 0x3feccccccccccccd,
        actors: &[AimActor {
            body: Some(AimBody {
                origin: AimVec {
                    x: 0x42480000,
                    y: 0x00000000,
                    z: 0x00000000,
                },
                min: AimVec {
                    x: 0x00000000,
                    y: 0x00000000,
                    z: 0x00000000,
                },
                max: AimVec {
                    x: 0x00000000,
                    y: 0x00000000,
                    z: 0x00000000,
                },
            }),
            eligible: true,
        }],
        trace: &[Some(0)],
        expected: AimVec {
            x: 0x3f800000,
            y: 0x00000000,
            z: 0x00000000,
        },
        trace_calls: &[(
            AimVec {
                x: 0x00000000,
                y: 0x00000000,
                z: 0x41a00000,
            },
            AimVec {
                x: 0x45000000,
                y: 0x00000000,
                z: 0x41a00000,
            },
        )],
    },
    &AimCase {
        name: "empty-targets",
        origin: AimVec {
            x: 0x00000000,
            y: 0x00000000,
            z: 0x00000000,
        },
        forward: AimVec {
            x: 0x3f800000,
            y: 0x00000000,
            z: 0x00000000,
        },
        threshold: 0x3feccccccccccccd,
        actors: &[],
        trace: &[None],
        expected: AimVec {
            x: 0x3f800000,
            y: 0x00000000,
            z: 0x00000000,
        },
        trace_calls: &[(
            AimVec {
                x: 0x00000000,
                y: 0x00000000,
                z: 0x41a00000,
            },
            AimVec {
                x: 0x45000000,
                y: 0x00000000,
                z: 0x41a00000,
            },
        )],
    },
    &AimCase {
        name: "all-ineligible",
        origin: AimVec {
            x: 0x00000000,
            y: 0x00000000,
            z: 0x00000000,
        },
        forward: AimVec {
            x: 0x3f800000,
            y: 0x00000000,
            z: 0x00000000,
        },
        threshold: 0x3feccccccccccccd,
        actors: &[AimActor {
            body: Some(AimBody {
                origin: AimVec {
                    x: 0x42480000,
                    y: 0x00000000,
                    z: 0x00000000,
                },
                min: AimVec {
                    x: 0x00000000,
                    y: 0x00000000,
                    z: 0x00000000,
                },
                max: AimVec {
                    x: 0x00000000,
                    y: 0x00000000,
                    z: 0x00000000,
                },
            }),
            eligible: false,
        }],
        trace: &[None],
        expected: AimVec {
            x: 0x3f800000,
            y: 0x00000000,
            z: 0x00000000,
        },
        trace_calls: &[(
            AimVec {
                x: 0x00000000,
                y: 0x00000000,
                z: 0x41a00000,
            },
            AimVec {
                x: 0x45000000,
                y: 0x00000000,
                z: 0x41a00000,
            },
        )],
    },
    &AimCase {
        name: "body-none",
        origin: AimVec {
            x: 0x00000000,
            y: 0x00000000,
            z: 0x00000000,
        },
        forward: AimVec {
            x: 0x3f800000,
            y: 0x00000000,
            z: 0x00000000,
        },
        threshold: 0x3feccccccccccccd,
        actors: &[AimActor {
            body: None,
            eligible: true,
        }],
        trace: &[None],
        expected: AimVec {
            x: 0x3f800000,
            y: 0x00000000,
            z: 0x00000000,
        },
        trace_calls: &[(
            AimVec {
                x: 0x00000000,
                y: 0x00000000,
                z: 0x41a00000,
            },
            AimVec {
                x: 0x45000000,
                y: 0x00000000,
                z: 0x41a00000,
            },
        )],
    },
    &AimCase {
        name: "dot-below-threshold",
        origin: AimVec {
            x: 0x00000000,
            y: 0x00000000,
            z: 0x00000000,
        },
        forward: AimVec {
            x: 0x3f800000,
            y: 0x00000000,
            z: 0x00000000,
        },
        threshold: 0x3fee666666666666,
        actors: &[AimActor {
            body: Some(AimBody {
                origin: AimVec {
                    x: 0x42480000,
                    y: 0x00000000,
                    z: 0x00000000,
                },
                min: AimVec {
                    x: 0x00000000,
                    y: 0x00000000,
                    z: 0x00000000,
                },
                max: AimVec {
                    x: 0x00000000,
                    y: 0x00000000,
                    z: 0x00000000,
                },
            }),
            eligible: true,
        }],
        trace: &[None],
        expected: AimVec {
            x: 0x3f800000,
            y: 0x00000000,
            z: 0x00000000,
        },
        trace_calls: &[(
            AimVec {
                x: 0x00000000,
                y: 0x00000000,
                z: 0x41a00000,
            },
            AimVec {
                x: 0x45000000,
                y: 0x00000000,
                z: 0x41a00000,
            },
        )],
    },
    &AimCase {
        name: "dot-equals-threshold",
        origin: AimVec {
            x: 0x00000000,
            y: 0x00000000,
            z: 0x00000000,
        },
        forward: AimVec {
            x: 0x3f800000,
            y: 0x00000000,
            z: 0x00000000,
        },
        threshold: 0x3ff0000000000000,
        actors: &[AimActor {
            body: Some(AimBody {
                origin: AimVec {
                    x: 0x42480000,
                    y: 0x00000000,
                    z: 0x41a00000,
                },
                min: AimVec {
                    x: 0x00000000,
                    y: 0x00000000,
                    z: 0x00000000,
                },
                max: AimVec {
                    x: 0x00000000,
                    y: 0x00000000,
                    z: 0x00000000,
                },
            }),
            eligible: true,
        }],
        trace: &[None, Some(0)],
        expected: AimVec {
            x: 0x3f6db0a6,
            y: 0x00000000,
            z: 0x3ebe26eb,
        },
        trace_calls: &[
            (
                AimVec {
                    x: 0x00000000,
                    y: 0x00000000,
                    z: 0x41a00000,
                },
                AimVec {
                    x: 0x45000000,
                    y: 0x00000000,
                    z: 0x41a00000,
                },
            ),
            (
                AimVec {
                    x: 0x00000000,
                    y: 0x00000000,
                    z: 0x41a00000,
                },
                AimVec {
                    x: 0x42480000,
                    y: 0x00000000,
                    z: 0x41a00000,
                },
            ),
        ],
    },
    &AimCase {
        name: "tie-keeps-later",
        origin: AimVec {
            x: 0x00000000,
            y: 0x00000000,
            z: 0x00000000,
        },
        forward: AimVec {
            x: 0x3f800000,
            y: 0x00000000,
            z: 0x00000000,
        },
        threshold: 0x3ff0000000000000,
        actors: &[
            AimActor {
                body: Some(AimBody {
                    origin: AimVec {
                        x: 0x42480000,
                        y: 0x00000000,
                        z: 0x41a00000,
                    },
                    min: AimVec {
                        x: 0x00000000,
                        y: 0x00000000,
                        z: 0x00000000,
                    },
                    max: AimVec {
                        x: 0x00000000,
                        y: 0x00000000,
                        z: 0x00000000,
                    },
                }),
                eligible: true,
            },
            AimActor {
                body: Some(AimBody {
                    origin: AimVec {
                        x: 0x42c80000,
                        y: 0x00000000,
                        z: 0x41a00000,
                    },
                    min: AimVec {
                        x: 0x00000000,
                        y: 0x00000000,
                        z: 0x00000000,
                    },
                    max: AimVec {
                        x: 0x00000000,
                        y: 0x00000000,
                        z: 0x00000000,
                    },
                }),
                eligible: true,
            },
        ],
        trace: &[None, Some(0), Some(1)],
        expected: AimVec {
            x: 0x3f7b0756,
            y: 0x00000000,
            z: 0x3e48d2ab,
        },
        trace_calls: &[
            (
                AimVec {
                    x: 0x00000000,
                    y: 0x00000000,
                    z: 0x41a00000,
                },
                AimVec {
                    x: 0x45000000,
                    y: 0x00000000,
                    z: 0x41a00000,
                },
            ),
            (
                AimVec {
                    x: 0x00000000,
                    y: 0x00000000,
                    z: 0x41a00000,
                },
                AimVec {
                    x: 0x42480000,
                    y: 0x00000000,
                    z: 0x41a00000,
                },
            ),
            (
                AimVec {
                    x: 0x00000000,
                    y: 0x00000000,
                    z: 0x41a00000,
                },
                AimVec {
                    x: 0x42c80000,
                    y: 0x00000000,
                    z: 0x41a00000,
                },
            ),
        ],
    },
    &AimCase {
        name: "trace-wrong-actor",
        origin: AimVec {
            x: 0x00000000,
            y: 0x00000000,
            z: 0x00000000,
        },
        forward: AimVec {
            x: 0x3f800000,
            y: 0x00000000,
            z: 0x00000000,
        },
        threshold: 0x3feccccccccccccd,
        actors: &[
            AimActor {
                body: Some(AimBody {
                    origin: AimVec {
                        x: 0x42480000,
                        y: 0x00000000,
                        z: 0x00000000,
                    },
                    min: AimVec {
                        x: 0x00000000,
                        y: 0x00000000,
                        z: 0x00000000,
                    },
                    max: AimVec {
                        x: 0x00000000,
                        y: 0x00000000,
                        z: 0x00000000,
                    },
                }),
                eligible: true,
            },
            AimActor {
                body: Some(AimBody {
                    origin: AimVec {
                        x: 0x42700000,
                        y: 0x00000000,
                        z: 0x00000000,
                    },
                    min: AimVec {
                        x: 0x00000000,
                        y: 0x00000000,
                        z: 0x00000000,
                    },
                    max: AimVec {
                        x: 0x00000000,
                        y: 0x00000000,
                        z: 0x00000000,
                    },
                }),
                eligible: true,
            },
        ],
        trace: &[None, Some(1)],
        expected: AimVec {
            x: 0x3f800000,
            y: 0x00000000,
            z: 0x00000000,
        },
        trace_calls: &[
            (
                AimVec {
                    x: 0x00000000,
                    y: 0x00000000,
                    z: 0x41a00000,
                },
                AimVec {
                    x: 0x45000000,
                    y: 0x00000000,
                    z: 0x41a00000,
                },
            ),
            (
                AimVec {
                    x: 0x00000000,
                    y: 0x00000000,
                    z: 0x41a00000,
                },
                AimVec {
                    x: 0x42480000,
                    y: 0x00000000,
                    z: 0x00000000,
                },
            ),
            (
                AimVec {
                    x: 0x00000000,
                    y: 0x00000000,
                    z: 0x41a00000,
                },
                AimVec {
                    x: 0x42700000,
                    y: 0x00000000,
                    z: 0x00000000,
                },
            ),
        ],
    },
    &AimCase {
        name: "height-correction",
        origin: AimVec {
            x: 0x00000000,
            y: 0x00000000,
            z: 0x00000000,
        },
        forward: AimVec {
            x: 0x3f800000,
            y: 0x00000000,
            z: 0x00000000,
        },
        threshold: 0x3fe0000000000000,
        actors: &[AimActor {
            body: Some(AimBody {
                origin: AimVec {
                    x: 0x42480000,
                    y: 0x00000000,
                    z: 0xc1f00000,
                },
                min: AimVec {
                    x: 0x00000000,
                    y: 0x00000000,
                    z: 0x00000000,
                },
                max: AimVec {
                    x: 0x00000000,
                    y: 0x00000000,
                    z: 0x00000000,
                },
            }),
            eligible: true,
        }],
        trace: &[None, Some(0)],
        expected: AimVec {
            x: 0x3f5b84a8,
            y: 0x00000000,
            z: 0xbf03b5fe,
        },
        trace_calls: &[
            (
                AimVec {
                    x: 0x00000000,
                    y: 0x00000000,
                    z: 0x41a00000,
                },
                AimVec {
                    x: 0x45000000,
                    y: 0x00000000,
                    z: 0x41a00000,
                },
            ),
            (
                AimVec {
                    x: 0x00000000,
                    y: 0x00000000,
                    z: 0x41a00000,
                },
                AimVec {
                    x: 0x42480000,
                    y: 0x00000000,
                    z: 0xc1f00000,
                },
            ),
        ],
    },
    &AimCase {
        name: "trace-args",
        origin: AimVec {
            x: 0x00000000,
            y: 0x00000000,
            z: 0x00000000,
        },
        forward: AimVec {
            x: 0x3f800000,
            y: 0x00000000,
            z: 0x00000000,
        },
        threshold: 0x3feccccccccccccd,
        actors: &[AimActor {
            body: Some(AimBody {
                origin: AimVec {
                    x: 0x42480000,
                    y: 0x00000000,
                    z: 0x00000000,
                },
                min: AimVec {
                    x: 0x00000000,
                    y: 0x00000000,
                    z: 0x00000000,
                },
                max: AimVec {
                    x: 0x00000000,
                    y: 0x00000000,
                    z: 0x00000000,
                },
            }),
            eligible: true,
        }],
        trace: &[None, Some(0)],
        expected: AimVec {
            x: 0x3f800000,
            y: 0x00000000,
            z: 0x00000000,
        },
        trace_calls: &[
            (
                AimVec {
                    x: 0x00000000,
                    y: 0x00000000,
                    z: 0x41a00000,
                },
                AimVec {
                    x: 0x45000000,
                    y: 0x00000000,
                    z: 0x41a00000,
                },
            ),
            (
                AimVec {
                    x: 0x00000000,
                    y: 0x00000000,
                    z: 0x41a00000,
                },
                AimVec {
                    x: 0x42480000,
                    y: 0x00000000,
                    z: 0x00000000,
                },
            ),
        ],
    },
    &AimCase {
        name: "zero-length",
        origin: AimVec {
            x: 0x00000000,
            y: 0x00000000,
            z: 0x00000000,
        },
        forward: AimVec {
            x: 0x3f800000,
            y: 0x00000000,
            z: 0x00000000,
        },
        threshold: 0xbff0000000000000,
        actors: &[AimActor {
            body: Some(AimBody {
                origin: AimVec {
                    x: 0x00000000,
                    y: 0x00000000,
                    z: 0x00000000,
                },
                min: AimVec {
                    x: 0x00000000,
                    y: 0x00000000,
                    z: 0x41a00000,
                },
                max: AimVec {
                    x: 0x00000000,
                    y: 0x00000000,
                    z: 0x41a00000,
                },
            }),
            eligible: true,
        }],
        trace: &[None, Some(0)],
        expected: AimVec {
            x: 0x00000000,
            y: 0x00000000,
            z: 0x00000000,
        },
        trace_calls: &[
            (
                AimVec {
                    x: 0x00000000,
                    y: 0x00000000,
                    z: 0x41a00000,
                },
                AimVec {
                    x: 0x45000000,
                    y: 0x00000000,
                    z: 0x41a00000,
                },
            ),
            (
                AimVec {
                    x: 0x00000000,
                    y: 0x00000000,
                    z: 0x41a00000,
                },
                AimVec {
                    x: 0x00000000,
                    y: 0x00000000,
                    z: 0x41a00000,
                },
            ),
        ],
    },
];
