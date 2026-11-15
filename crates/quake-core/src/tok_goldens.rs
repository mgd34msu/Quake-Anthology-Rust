// Generated from /tmp/tok_out.json by /tmp/gen_tok.py.
// TS oracle: /tmp/tok_golden.ts (common-parse.ts tokenizer/entities).

/// One recorded observation (`key`, canonical value).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TokObs {
    pub key: &'static str,
    pub value: &'static str,
}

pub struct TokCase {
    pub name: &'static str,
    pub obs: &'static [TokObs],
}

pub const TOK_CASES: &[&TokCase] = &[
    &TokCase { name: "tok-basic", obs: &[TokObs { key: "trace", value: "a@1:1|b@1:3|c@1:5|eof" }] },
    &TokCase { name: "tok-lines", obs: &[TokObs { key: "trace", value: "ab@1:1|cd@2:1|ef@4:1|eof" }] },
    &TokCase { name: "tok-crlf", obs: &[TokObs { key: "trace", value: "a@1:1|b@2:1|c@3:1|d@4:1|eof" }] },
    &TokCase { name: "tok-quoted", obs: &[TokObs { key: "trace", value: "a@1:1|~b c@1:3|d@1:9|eof" }] },
    &TokCase { name: "tok-quoted-unterminated", obs: &[TokObs { key: "trace", value: "~abc@1:1|eof" }] },
    &TokCase { name: "tok-comments", obs: &[TokObs { key: "trace", value: "a@1:1|b@2:1|c@3:6|eof" }] },
    &TokCase { name: "tok-no-line-breaks", obs: &[TokObs { key: "trace", value: "a@1:1|eof" }] },
    &TokCase { name: "tok-no-line-breaks-ok", obs: &[TokObs { key: "trace", value: "a@1:1|b@1:3|eof" }] },
    &TokCase { name: "tok-eof", obs: &[TokObs { key: "empty", value: "eof" }, TokObs { key: "ws-only", value: "eof" }, TokObs { key: "tab-cols", value: "a@1:2|b@1:4|eof" }] },
    &TokCase { name: "tok-long", obs: &[TokObs { key: "trace", value: "ERR:<text>:1:1: token is limited to 1023 characters" }] },
    &TokCase { name: "tok-max", obs: &[TokObs { key: "trace", value: "xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx@1:1|eof" }] },
    &TokCase { name: "tok-consts", obs: &[TokObs { key: "info", value: "1024" }, TokObs { key: "big-info", value: "8192" }, TokObs { key: "token-max", value: "1024" }] },
    &TokCase { name: "entities-simple", obs: &[TokObs { key: "out", value: "classname=npc;targetname=bob&classname=soldier" }] },
    &TokCase { name: "entities-empty", obs: &[TokObs { key: "out", value: "" }] },
    &TokCase { name: "entities-no-braces", obs: &[TokObs { key: "error", value: "<entities>:1:1: expected \"{\"" }] },
    &TokCase { name: "entities-eof-mid", obs: &[TokObs { key: "error", value: "<entities>:1:6: missing value for entity key \"a\"" }] },
    &TokCase { name: "entities-missing-value", obs: &[TokObs { key: "error", value: "<entities>:1:7: missing value for entity key \"a\"" }] },
    &TokCase { name: "entities-missing-eof", obs: &[TokObs { key: "error", value: "<entities>:1:6: missing value for entity key \"a\"" }] },
    &TokCase { name: "entities-duplicate", obs: &[TokObs { key: "out", value: "a=2" }] },
    &TokCase { name: "entities-named", obs: &[TokObs { key: "error", value: "file.entities:1:1: expected \"{\"" }] },
    &TokCase { name: "entities-multiline", obs: &[TokObs { key: "error", value: "<entities>:3:1: missing value for entity key \"a\"" }] },
    &TokCase { name: "entities-quoted-braces", obs: &[TokObs { key: "out", value: "a={b}" }] },
];
