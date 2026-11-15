// Generated from /tmp/compstate_out.json by /tmp/gen_compstate.py.
// TS oracle: /tmp/compstate_golden.ts (common-parse.ts CommonParseState).

/// One recorded observation (`key`, canonical value).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CompStateObs {
    pub key: &'static str,
    pub value: &'static str,
}

pub struct CompStateCase {
    pub name: &'static str,
    pub obs: &'static [CompStateObs],
}

pub const COMPSTATE_CASES: &[&CompStateCase] = &[
    &CompStateCase { name: "parse-basic", obs: &[CompStateObs { key: "trace", value: "\"one\"@line=0|off=3|\"two\"@line=1|off=7|\"three\"@line=2|off=13|\"\"@line=2|off=null" }] },
    &CompStateCase { name: "parse-quoted", obs: &[CompStateObs { key: "trace", value: "\"(\"@line=0|off=1|\"a b\"@line=0|off=7|\"x\"@line=0|off=9|\")\"@line=0|off=11" }] },
    &CompStateCase { name: "parse-comments", obs: &[CompStateObs { key: "trace", value: "\"a\"@line=0|off=1|\"b\"@line=1|off=7|\"c\"@line=1|off=17|\"\"@line=1|off=null" }] },
    &CompStateCase { name: "parse-nobreak", obs: &[CompStateObs { key: "trace", value: "\"a\"@line=1|off=1|\"\"@line=2|off=2|\"b\"@line=2|off=3" }] },
    &CompStateCase { name: "parse-nul", obs: &[CompStateObs { key: "trace", value: "\"a\"@line=0|off=1|\"\"@line=0|off=null" }] },
    &CompStateCase { name: "parse-long", obs: &[CompStateObs { key: "trace", value: "\"\"@line=0|off=1024" }] },
    &CompStateCase { name: "parse-max", obs: &[CompStateObs { key: "trace", value: "\"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\"@line=0|off=1023" }] },
    &CompStateCase { name: "parse-quote-cap", obs: &[CompStateObs { key: "error", value: "RangeError:COM_Parse quoted token terminator exceeds 1024-byte storage" }] },
    &CompStateCase { name: "match-fail", obs: &[CompStateObs { key: "error", value: "CommonError|drop:MatchToken: b != a" }] },
    &CompStateCase { name: "braced", obs: &[CompStateObs { key: "trace", value: "13|d" }] },
    &CompStateCase { name: "matrix", obs: &[CompStateObs { key: "trace", value: "1,2.5,0,0|0,2.5,0,0|17" }] },
    &CompStateCase { name: "matrix-2d", obs: &[CompStateObs { key: "trace", value: "1,2,3,4,0,0" }] },
    &CompStateCase { name: "matrix-bounds", obs: &[CompStateObs { key: "error", value: "RangeError:Parse1DMatrix write exceeds its destination" }] },
    &CompStateCase { name: "diagnostics", obs: &[CompStateObs { key: "printed", value: "ERROR: world, line 0: bad thing\nWARNING: world, line 0: careful\n" }] },
    &CompStateCase { name: "begin-overflow", obs: &[CompStateObs { key: "error", value: "CommonError|fatal:Com_sprintf: overflowed bigbuffer" }] },
    &CompStateCase { name: "begin-warning", obs: &[CompStateObs { key: "printed", value: "Com_sprintf: overflow of 2000 in 1024\n" }, CompStateObs { key: "name-len", value: "1023" }] },
    &CompStateCase { name: "overwrite", obs: &[CompStateObs { key: "trace", value: "hi|RangeError:COM_Parse token write exceeds its source buffer|RangeError:COM_Parse token write requires source bytes" }] },
    &CompStateCase { name: "skip-rest", obs: &[CompStateObs { key: "trace", value: "4|1|c" }, CompStateObs { key: "error", value: "RangeError:SkipRestOfLine requires a live source cursor" }] },
];
