// Generated from /tmp/omni_out.json by /tmp/gen_omni.py.
// TS oracle: /tmp/omni_golden.ts (omnitimer.ts).

/// One recorded observation (`key`, canonical value).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OmniObs {
    pub key: &'static str,
    pub value: &'static str,
}

pub struct OmniCase {
    pub name: &'static str,
    pub obs: &'static [OmniObs],
}

pub const OMNI_CASES: &[&OmniCase] = &[
    &OmniCase { name: "nested-stamps-reset", obs: &[OmniObs { key: "report", value: "render|1|3|3|3;frame|1|7|4|7" }, OmniObs { key: "thrown", value: "failure" }, OmniObs { key: "after-error", value: "render|1|3|3|3;frame|1|7|4|7;error|1|2|2|2" }, OmniObs { key: "stamps", value: "second@9;third@9" }, OmniObs { key: "after-reset", value: "" }, OmniObs { key: "pop-error", value: "Unbalanced timer pop" }] },
    &OmniCase { name: "disabled-noop", obs: &[OmniObs { key: "report", value: "" }, OmniObs { key: "stamps", value: "" }, OmniObs { key: "enabled", value: "false" }] },
    &OmniCase { name: "scope-guards", obs: &[OmniObs { key: "guard", value: "Cannot change timer mode inside an active scope;;Cannot reset timers inside an active scope" }] },
    &OmniCase { name: "backwards-and-epoch", obs: &[OmniObs { key: "report", value: "backwards|2|5|5|5" }, OmniObs { key: "format-esc", value: "name\\tcalls\\ttotal_ms\\tself_ms\\tmax_ms\\nbackwards\\t2\\t5.000\\t5.000\\t5.000\\n" }, OmniObs { key: "stamps", value: "s3@5" }] },
    &OmniCase { name: "invalid-capacity", obs: &[OmniObs { key: "error", value: "Invalid timer stamp capacity" }] },
];
