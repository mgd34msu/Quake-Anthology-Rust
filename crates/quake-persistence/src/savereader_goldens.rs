// Generated from /tmp/savereader_out.json by /tmp/gen_savereader.py.
// TS oracle: /tmp/savereader_golden.ts (save-value.ts SaveReader).

/// One recorded observation (`key`, canonical value).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SaveReaderObs {
    pub key: &'static str,
    pub value: &'static str,
}

pub struct SaveReaderCase {
    pub name: &'static str,
    pub obs: &'static [SaveReaderObs],
}

pub const SAVEREADER_CASES: &[&SaveReaderCase] = &[
    &SaveReaderCase {
        name: "reader-basic",
        obs: &[
            SaveReaderObs {
                key: "token",
                value: "abc",
            },
            SaveReaderObs {
                key: "line",
                value: "3",
            },
            SaveReaderObs {
                key: "name",
                value: "world",
            },
            SaveReaderObs {
                key: "flag",
                value: "true",
            },
            SaveReaderObs {
                key: "ratio",
                value: "2.5",
            },
            SaveReaderObs {
                key: "ratio-finite",
                value: "2.5",
            },
            SaveReaderObs {
                key: "ratio-integer",
                value: "common.parser.ratio: expected an integer in range",
            },
            SaveReaderObs {
                key: "big",
                value: "77",
            },
        ],
    },
    &SaveReaderCase {
        name: "reader-errors",
        obs: &[
            SaveReaderObs {
                key: "string-type",
                value: "p.a: expected a string",
            },
            SaveReaderObs {
                key: "field-record",
                value: "p.a: expected a record",
            },
            SaveReaderObs {
                key: "field-missing",
                value: "p.z: expected a string",
            },
            SaveReaderObs {
                key: "bool-type",
                value: "p.a: expected a boolean",
            },
            SaveReaderObs {
                key: "number-type",
                value: "p.a: expected a number",
            },
            SaveReaderObs {
                key: "integer-frac",
                value: "p.a: expected an integer in range",
            },
            SaveReaderObs {
                key: "integer-below",
                value: "p.a: expected an integer in range",
            },
            SaveReaderObs {
                key: "integer-safe",
                value: "p.a: expected an integer in range",
            },
        ],
    },
    &SaveReaderCase {
        name: "reader-selectors",
        obs: &[
            SaveReaderObs {
                key: "literal-ok",
                value: "q",
            },
            SaveReaderObs {
                key: "literal-bad",
                value: "p.a: expected z",
            },
            SaveReaderObs {
                key: "literal-num",
                value: "4",
            },
            SaveReaderObs {
                key: "choice-ok",
                value: "q",
            },
            SaveReaderObs {
                key: "choice-bad",
                value: "p.a: expected x or z",
            },
            SaveReaderObs {
                key: "nullable-null",
                value: "null",
            },
            SaveReaderObs {
                key: "nullable-value",
                value: "v",
            },
            SaveReaderObs {
                key: "list",
                value: "x,y",
            },
            SaveReaderObs {
                key: "list-path",
                value: "p.a[0]: expected a string",
            },
            SaveReaderObs {
                key: "list-type",
                value: "p.a: expected an array",
            },
        ],
    },
    &SaveReaderCase {
        name: "reader-extended-types",
        obs: &[
            SaveReaderObs {
                key: "bigint",
                value: "123456789012345678901234567890",
            },
            SaveReaderObs {
                key: "bigint-type",
                value: "p.a: expected a bigint",
            },
            SaveReaderObs {
                key: "bytes",
                value: "1,2,250",
            },
            SaveReaderObs {
                key: "bytes-type",
                value: "p.a: expected raw checkpoint bytes",
            },
        ],
    },
    &SaveReaderCase {
        name: "reader-namespaced",
        obs: &[
            SaveReaderObs {
                key: "ns-ok",
                value: "ns:id",
            },
            SaveReaderObs {
                key: "ns-no-colon",
                value: "p.a: expected a namespaced identity",
            },
            SaveReaderObs {
                key: "ns-leading",
                value: "p.a: expected a namespaced identity",
            },
            SaveReaderObs {
                key: "ns-trailing",
                value: "p.a: expected a namespaced identity",
            },
            SaveReaderObs {
                key: "ns-type",
                value: "p.a: expected a string",
            },
        ],
    },
    &SaveReaderCase {
        name: "parser-state-roundtrip",
        obs: &[
            SaveReaderObs {
                key: "capture",
                value: "saved-token|0|world",
            },
            SaveReaderObs {
                key: "restored",
                value: "saved-token|0|world",
            },
            SaveReaderObs {
                key: "bad-token",
                value: "common.parser.token: expected a string",
            },
            SaveReaderObs {
                key: "bad-line",
                value: "common.parser.line: expected an integer in range",
            },
            SaveReaderObs {
                key: "bad-name",
                value: "common.parser.name: expected a string",
            },
            SaveReaderObs {
                key: "long",
                value: "common.parser: parser string exceeds source storage",
            },
            SaveReaderObs {
                key: "not-record",
                value: "common.parser: expected a record",
            },
        ],
    },
];
