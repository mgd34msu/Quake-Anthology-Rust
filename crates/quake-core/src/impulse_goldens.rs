// Generated from /tmp/impulse_out.json by /tmp/gen_impulse.py.
// TS oracle: /tmp/impulse_golden.ts (input/impulse.ts).

/// One recorded observation (`key`, canonical value).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ImpulseObs {
    pub key: &'static str,
    pub value: &'static str,
}

pub struct ImpulseCase {
    pub name: &'static str,
    pub obs: &'static [ImpulseObs],
}

pub const IMPULSE_CASES: &[&ImpulseCase] = &[
    &ImpulseCase {
        name: "impulse-q1",
        obs: &[
            ImpulseObs {
                key: "zero",
                value: "0",
            },
            ImpulseObs {
                key: "decimal",
                value: "42",
            },
            ImpulseObs {
                key: "negative",
                value: "253",
            },
            ImpulseObs {
                key: "hex-lower",
                value: "31",
            },
            ImpulseObs {
                key: "hex-upper",
                value: "31",
            },
            ImpulseObs {
                key: "hex-zero",
                value: "0",
            },
            ImpulseObs {
                key: "hex-sign-mix",
                value: "240",
            },
            ImpulseObs {
                key: "char",
                value: "97",
            },
            ImpulseObs {
                key: "char-lone",
                value: "0",
            },
            ImpulseObs {
                key: "char-digit",
                value: "57",
            },
            ImpulseObs {
                key: "decimal-tail",
                value: "12",
            },
            ImpulseObs {
                key: "decimal-wrap",
                value: "231",
            },
            ImpulseObs {
                key: "hex-wrap",
                value: "255",
            },
            ImpulseObs {
                key: "plus",
                value: "0",
            },
            ImpulseObs {
                key: "spaces",
                value: "0",
            },
            ImpulseObs {
                key: "empty",
                value: "0",
            },
            ImpulseObs {
                key: "decimal-huge",
                value: "0",
            },
            ImpulseObs {
                key: "zero-qw",
                value: "0",
            },
            ImpulseObs {
                key: "decimal-qw",
                value: "42",
            },
            ImpulseObs {
                key: "negative-qw",
                value: "253",
            },
            ImpulseObs {
                key: "hex-lower-qw",
                value: "31",
            },
            ImpulseObs {
                key: "hex-upper-qw",
                value: "31",
            },
            ImpulseObs {
                key: "hex-zero-qw",
                value: "0",
            },
            ImpulseObs {
                key: "hex-sign-mix-qw",
                value: "240",
            },
            ImpulseObs {
                key: "char-qw",
                value: "97",
            },
            ImpulseObs {
                key: "char-lone-qw",
                value: "0",
            },
            ImpulseObs {
                key: "char-digit-qw",
                value: "57",
            },
            ImpulseObs {
                key: "decimal-tail-qw",
                value: "12",
            },
            ImpulseObs {
                key: "decimal-wrap-qw",
                value: "231",
            },
            ImpulseObs {
                key: "hex-wrap-qw",
                value: "255",
            },
            ImpulseObs {
                key: "plus-qw",
                value: "0",
            },
            ImpulseObs {
                key: "spaces-qw",
                value: "0",
            },
            ImpulseObs {
                key: "empty-qw",
                value: "0",
            },
            ImpulseObs {
                key: "decimal-huge-qw",
                value: "0",
            },
        ],
    },
    &ImpulseCase {
        name: "impulse-q2",
        obs: &[
            ImpulseObs {
                key: "zero",
                value: "0",
            },
            ImpulseObs {
                key: "decimal",
                value: "42",
            },
            ImpulseObs {
                key: "negative",
                value: "253",
            },
            ImpulseObs {
                key: "hex-lower",
                value: "0",
            },
            ImpulseObs {
                key: "hex-upper",
                value: "0",
            },
            ImpulseObs {
                key: "hex-zero",
                value: "0",
            },
            ImpulseObs {
                key: "hex-sign-mix",
                value: "0",
            },
            ImpulseObs {
                key: "char",
                value: "0",
            },
            ImpulseObs {
                key: "char-lone",
                value: "0",
            },
            ImpulseObs {
                key: "char-digit",
                value: "0",
            },
            ImpulseObs {
                key: "decimal-tail",
                value: "12",
            },
            ImpulseObs {
                key: "decimal-wrap",
                value: "231",
            },
            ImpulseObs {
                key: "hex-wrap",
                value: "0",
            },
            ImpulseObs {
                key: "plus",
                value: "5",
            },
            ImpulseObs {
                key: "spaces",
                value: "7",
            },
            ImpulseObs {
                key: "empty",
                value: "0",
            },
            ImpulseObs {
                key: "decimal-huge",
                value: "0",
            },
        ],
    },
    &ImpulseCase {
        name: "impulse-q3",
        obs: &[
            ImpulseObs {
                key: "zero",
                value: "0",
            },
            ImpulseObs {
                key: "decimal",
                value: "42",
            },
            ImpulseObs {
                key: "negative",
                value: "-3",
            },
            ImpulseObs {
                key: "hex-lower",
                value: "31",
            },
            ImpulseObs {
                key: "hex-upper",
                value: "31",
            },
            ImpulseObs {
                key: "hex-zero",
                value: "0",
            },
            ImpulseObs {
                key: "hex-sign-mix",
                value: "NaN",
            },
            ImpulseObs {
                key: "char",
                value: "NaN",
            },
            ImpulseObs {
                key: "char-lone",
                value: "NaN",
            },
            ImpulseObs {
                key: "char-digit",
                value: "NaN",
            },
            ImpulseObs {
                key: "decimal-tail",
                value: "NaN",
            },
            ImpulseObs {
                key: "decimal-wrap",
                value: "999",
            },
            ImpulseObs {
                key: "hex-wrap",
                value: "511",
            },
            ImpulseObs {
                key: "plus",
                value: "5",
            },
            ImpulseObs {
                key: "spaces",
                value: "7",
            },
            ImpulseObs {
                key: "empty",
                value: "0",
            },
            ImpulseObs {
                key: "decimal-huge",
                value: "1.2345678901234568e+29",
            },
        ],
    },
    &ImpulseCase {
        name: "impulse-jsnum",
        obs: &[
            ImpulseObs {
                key: "trimmed",
                value: "-350",
            },
            ImpulseObs {
                key: "dot",
                value: "0.5",
            },
            ImpulseObs {
                key: "trail-dot",
                value: "5",
            },
            ImpulseObs {
                key: "binary",
                value: "5",
            },
            ImpulseObs {
                key: "octal",
                value: "15",
            },
            ImpulseObs {
                key: "legacy-octal",
                value: "10",
            },
            ImpulseObs {
                key: "binary-upper-x",
                value: "5",
            },
            ImpulseObs {
                key: "hex-signed",
                value: "NaN",
            },
            ImpulseObs {
                key: "hex-plus",
                value: "NaN",
            },
            ImpulseObs {
                key: "hex-upper",
                value: "31",
            },
            ImpulseObs {
                key: "hex-empty",
                value: "NaN",
            },
            ImpulseObs {
                key: "infinity",
                value: "Infinity",
            },
            ImpulseObs {
                key: "neg-infinity",
                value: "-Infinity",
            },
            ImpulseObs {
                key: "nan-token",
                value: "NaN",
            },
            ImpulseObs {
                key: "underscore",
                value: "NaN",
            },
            ImpulseObs {
                key: "exponent",
                value: "1000",
            },
            ImpulseObs {
                key: "bad-exponent",
                value: "NaN",
            },
            ImpulseObs {
                key: "sign-only",
                value: "NaN",
            },
            ImpulseObs {
                key: "dot-exponent",
                value: "NaN",
            },
            ImpulseObs {
                key: "empty",
                value: "0",
            },
            ImpulseObs {
                key: "spaces",
                value: "0",
            },
            ImpulseObs {
                key: "junk",
                value: "NaN",
            },
            ImpulseObs {
                key: "hex-junk",
                value: "NaN",
            },
        ],
    },
    &ImpulseCase {
        name: "impulse-jsnum-q2r",
        obs: &[
            ImpulseObs {
                key: "trimmed",
                value: "-350",
            },
            ImpulseObs {
                key: "dot",
                value: "0.5",
            },
            ImpulseObs {
                key: "trail-dot",
                value: "5",
            },
            ImpulseObs {
                key: "binary",
                value: "5",
            },
            ImpulseObs {
                key: "octal",
                value: "15",
            },
            ImpulseObs {
                key: "legacy-octal",
                value: "10",
            },
            ImpulseObs {
                key: "binary-upper-x",
                value: "5",
            },
            ImpulseObs {
                key: "hex-signed",
                value: "NaN",
            },
            ImpulseObs {
                key: "hex-plus",
                value: "NaN",
            },
            ImpulseObs {
                key: "hex-upper",
                value: "31",
            },
            ImpulseObs {
                key: "hex-empty",
                value: "NaN",
            },
            ImpulseObs {
                key: "infinity",
                value: "Infinity",
            },
            ImpulseObs {
                key: "neg-infinity",
                value: "-Infinity",
            },
            ImpulseObs {
                key: "nan-token",
                value: "NaN",
            },
            ImpulseObs {
                key: "underscore",
                value: "NaN",
            },
            ImpulseObs {
                key: "exponent",
                value: "1000",
            },
            ImpulseObs {
                key: "bad-exponent",
                value: "NaN",
            },
            ImpulseObs {
                key: "sign-only",
                value: "NaN",
            },
            ImpulseObs {
                key: "dot-exponent",
                value: "NaN",
            },
            ImpulseObs {
                key: "empty",
                value: "0",
            },
            ImpulseObs {
                key: "spaces",
                value: "0",
            },
            ImpulseObs {
                key: "junk",
                value: "NaN",
            },
            ImpulseObs {
                key: "hex-junk",
                value: "NaN",
            },
        ],
    },
];
