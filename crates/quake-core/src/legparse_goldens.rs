// Generated from /tmp/legparse_out.json by /tmp/gen_legparse.py.
// TS oracle: /tmp/legparse_golden.ts (common-parse.ts legacy parsers).

/// One recorded observation (`key`, canonical value).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LegParseObs {
    pub key: &'static str,
    pub value: &'static str,
}

pub struct LegParseCase {
    pub name: &'static str,
    pub obs: &'static [LegParseObs],
}

pub const LEGPARSE_CASES: &[&LegParseCase] = &[
    &LegParseCase { name: "q1-words", obs: &[LegParseObs { key: "steps", value: "\"foo\"@3|\"bar\"@7|null@7" }] },
    &LegParseCase { name: "q1-punct-nq", obs: &[LegParseObs { key: "steps", value: "\"{\"@1|\"a\"@2|\"}\"@3|\"(\"@5|\"x\"@6|\")\"@7|\":\"@8|\"y\"@9|\"'\"@11" }] },
    &LegParseCase { name: "q1-punct-qw", obs: &[LegParseObs { key: "steps", value: "\"{a}\"@3|\"(x):y\"@9" }] },
    &LegParseCase { name: "q1-quoted", obs: &[LegParseObs { key: "steps", value: "\"hello world\"@13|\"rest\"@18|null@18" }] },
    &LegParseCase { name: "q1-unterminated-quote", obs: &[LegParseObs { key: "steps", value: "\"abc\"@5|null@5" }] },
    &LegParseCase { name: "q1-comments", obs: &[LegParseObs { key: "steps", value: "\"a\"@1|\"b\"@14|\"/*\"@17|\"kept\"@22|\"*/\"@25|\"c\"@27|null@27|null@27" }] },
    &LegParseCase { name: "q1-empty", obs: &[LegParseObs { key: "steps", value: "null@5" }] },
    &LegParseCase { name: "q1-nul", obs: &[LegParseObs { key: "steps", value: "\"a\"@1|null@1" }] },
    &LegParseCase { name: "q1-high-bytes", obs: &[LegParseObs { key: "steps", value: "\"x\"@2|null@4|null@4" }] },
    &LegParseCase { name: "q1-quoted-empty", obs: &[LegParseObs { key: "steps", value: "\"\"@2|\"x\"@4" }] },
    &LegParseCase { name: "q2-words", obs: &[LegParseObs { key: "steps", value: "\"foo\"@3|\"bar\"@7|\"\"@7" }] },
    &LegParseCase { name: "q2-punct", obs: &[LegParseObs { key: "steps", value: "\"{a}\"@3|\"'z'\"@7|\"\"@7|\"\"@7" }] },
    &LegParseCase { name: "q2-quoted", obs: &[LegParseObs { key: "steps", value: "\"hello world\"@13|\"rest\"@18|\"\"@18" }] },
    &LegParseCase { name: "q2-unterminated-quote", obs: &[LegParseObs { key: "steps", value: "\"abc\"@5|\"\"@5" }] },
    &LegParseCase { name: "q2-comments", obs: &[LegParseObs { key: "steps", value: "\"a\"@1|\"b\"@14|\"/*\"@17|\"kept\"@22|\"*/\"@25|\"c\"@27|\"\"@27|\"\"@27" }] },
    &LegParseCase { name: "q2-empty", obs: &[LegParseObs { key: "steps", value: "\"\"@5" }] },
    &LegParseCase { name: "q2-quote-only", obs: &[LegParseObs { key: "steps", value: "\"\"@2|\"x\"@4" }] },
    &LegParseCase { name: "q2-truncate-127", obs: &[LegParseObs { key: "len", value: "\"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\"@127" }] },
    &LegParseCase { name: "q2-truncate-128", obs: &[LegParseObs { key: "len", value: "\"\"@128" }] },
    &LegParseCase { name: "q2-truncate-200", obs: &[LegParseObs { key: "len", value: "\"\"@200" }] },
    &LegParseCase { name: "q2-truncate-custom", obs: &[LegParseObs { key: "len", value: "\"\"@12" }] },
    &LegParseCase { name: "q2-quote-truncate", obs: &[LegParseObs { key: "len", value: "\"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\"@202" }] },
    &LegParseCase { name: "q2-max-const", obs: &[LegParseObs { key: "value", value: "128" }] },
];
