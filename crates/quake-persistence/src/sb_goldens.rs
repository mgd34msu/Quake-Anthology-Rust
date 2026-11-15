// Generated from /tmp/sb_out.json by /tmp/gen_sb.py.
// TS oracle: /tmp/sb_golden.ts (persistence/source-bytes.ts, persistence/provider-ownership.ts).

/// One recorded observation (`key`, canonical value).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SbObs {
    pub key: &'static str,
    pub value: &'static str,
}

pub struct SbCase {
    pub name: &'static str,
    pub obs: &'static [SbObs],
}

pub const SB_CASES: &[&SbCase] = &[
    &SbCase {
        name: "byte-text",
        obs: &[
            SbObs {
                key: "roundtrip",
                value: "Hello, QUAKE! 123",
            },
            SbObs {
                key: "empty",
                value: "",
            },
            SbObs {
                key: "empty-bytes",
                value: "65,66,0,255",
            },
            SbObs {
                key: "wide-error",
                value: "ok",
            },
            SbObs {
                key: "charcode-255",
                value: "255",
            },
        ],
    },
    &SbCase {
        name: "cstring",
        obs: &[
            SbObs {
                key: "read",
                value: "hi",
            },
            SbObs {
                key: "read-empty",
                value: "",
            },
            SbObs {
                key: "write",
                value: "104,105,0",
            },
            SbObs {
                key: "write-nul",
                value: "SaveFormatError",
            },
        ],
    },
    &SbCase {
        name: "fixed",
        obs: &[
            SbObs {
                key: "read",
                value: "AB",
            },
            SbObs {
                key: "read-no-nul",
                value: "ABCD",
            },
            SbObs {
                key: "write",
                value: "97,98,99,0,0,0,0,0",
            },
            SbObs {
                key: "write-too-long",
                value: "SaveFormatError",
            },
            SbObs {
                key: "write-nul",
                value: "SaveFormatError",
            },
        ],
    },
    &SbCase {
        name: "contracts",
        obs: &[
            SbObs {
                key: "world:source-slots",
                value: "world:actors|1",
            },
            SbObs {
                key: "world:source-items",
                value: "world:gameplay|1",
            },
            SbObs {
                key: "world:primary-protection",
                value: "world:gameplay|1",
            },
            SbObs {
                key: "session:campaign-unit",
                value: "session:campaign-unit|1",
            },
            SbObs {
                key: "app:component-clients",
                value: "app:component-clients|1",
            },
            SbObs {
                key: "q2:classic-native-original",
                value: "source:host|2",
            },
            SbObs {
                key: "q2:rerelease-native-original",
                value: "source:host|2",
            },
            SbObs {
                key: "world:simulation",
                value: "source:host|11",
            },
            SbObs {
                key: "world:other",
                value: "source:host|1",
            },
            SbObs {
                key: "session:unknown",
                value: "error:Unsupported session checkpoint session:unknown",
            },
        ],
    },
    &SbCase {
        name: "versions",
        obs: &[
            SbObs {
                key: "native-v1",
                value: "true",
            },
            SbObs {
                key: "native-v2",
                value: "true",
            },
            SbObs {
                key: "native-v3",
                value: "false",
            },
            SbObs {
                key: "other-v1",
                value: "true",
            },
            SbObs {
                key: "other-v2",
                value: "false",
            },
            SbObs {
                key: "current",
                value: "2",
            },
            SbObs {
                key: "campaign",
                value: "session:campaign-unit|session:campaign-unit|1",
            },
        ],
    },
    &SbCase {
        name: "validate-owner",
        obs: &[
            SbObs {
                key: "ok",
                value: "ok",
            },
            SbObs {
                key: "wrong-provider",
                value: "Saved provider world:source-slots has a different owner",
            },
            SbObs {
                key: "wrong-version",
                value: "Unsupported saved provider version world:source-slots",
            },
            SbObs {
                key: "native-v1-ok",
                value: "ok",
            },
        ],
    },
];
