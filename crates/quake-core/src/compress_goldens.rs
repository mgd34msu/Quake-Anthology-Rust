// Generated from /tmp/compress_out.json by /tmp/gen_compress.py.
// TS oracle: /tmp/compress_golden.ts (common-parse.ts cursor/compress).

/// One recorded observation (`key`, canonical value).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CompressObs {
    pub key: &'static str,
    pub value: &'static str,
}

pub struct CompressCase {
    pub name: &'static str,
    pub obs: &'static [CompressObs],
}

pub const COMPRESS_CASES: &[&CompressCase] = &[
    &CompressCase {
        name: "compress-ws",
        obs: &[CompressObs {
            key: "out",
            value: " a b c",
        }],
    },
    &CompressCase {
        name: "compress-newlines",
        obs: &[CompressObs {
            key: "out",
            value: "\na\nb",
        }],
    },
    &CompressCase {
        name: "compress-line-comment",
        obs: &[CompressObs {
            key: "out",
            value: "a\nb",
        }],
    },
    &CompressCase {
        name: "compress-block-comment",
        obs: &[CompressObs {
            key: "out",
            value: "a b",
        }],
    },
    &CompressCase {
        name: "compress-block-unterminated",
        obs: &[CompressObs {
            key: "out",
            value: "a",
        }],
    },
    &CompressCase {
        name: "compress-quoted",
        obs: &[CompressObs {
            key: "out",
            value: "a \" b  c \" d",
        }],
    },
    &CompressCase {
        name: "compress-quote-unterminated",
        obs: &[CompressObs {
            key: "out",
            value: "a \"bc",
        }],
    },
    &CompressCase {
        name: "compress-empty",
        obs: &[CompressObs {
            key: "out",
            value: "",
        }],
    },
    &CompressCase {
        name: "compress-nul",
        obs: &[CompressObs {
            key: "out",
            value: "a",
        }],
    },
    &CompressCase {
        name: "compress-crlf",
        obs: &[CompressObs {
            key: "out",
            value: "a\nb",
        }],
    },
    &CompressCase {
        name: "compress-tab-only",
        obs: &[CompressObs {
            key: "out",
            value: "",
        }],
    },
    &CompressCase {
        name: "compress-quote-blank",
        obs: &[CompressObs {
            key: "out",
            value: "\"\"",
        }],
    },
    &CompressCase {
        name: "compress-comment-newline",
        obs: &[CompressObs {
            key: "out",
            value: "a\nb",
        }],
    },
    &CompressCase {
        name: "cursor-ctor-error",
        obs: &[CompressObs {
            key: "error",
            value: "COM_Parse source is not a Latin-1 byte string at 2",
        }],
    },
    &CompressCase {
        name: "cursor-offset",
        obs: &[
            CompressObs {
                key: "terminator-error",
                value: "COM_Parse cursor is outside its C byte string",
            },
            CompressObs {
                key: "offset-after-set",
                value: "1",
            },
            CompressObs {
                key: "null-offset",
                value: "null",
            },
        ],
    },
    &CompressCase {
        name: "uninitialized-tail",
        obs: &[
            CompressObs {
                key: "error",
                value: "COM_Parse reached an uninitialized short-read tail",
            },
            CompressObs {
                key: "nul-safe",
                value: "a",
            },
            CompressObs {
                key: "comment-tail",
                value: "COM_Parse reached an uninitialized short-read tail",
            },
        ],
    },
    &CompressCase {
        name: "terminated-tail",
        obs: &[CompressObs {
            key: "out",
            value: "a",
        }],
    },
];
