// Generated from /tmp/inputvals_out.json by /tmp/gen_inputvals.py.
// TS oracle: /tmp/inputvals_golden.ts (mod-client-input-values.ts).

/// One recorded observation (`key`, canonical value).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InputValsObs {
    pub key: &'static str,
    pub value: &'static str,
}

pub struct InputValsCase {
    pub name: &'static str,
    pub obs: &'static [InputValsObs],
}

pub const INPUTVALS_CASES: &[&InputValsCase] = &[
    &InputValsCase { name: "q1-basics", obs: &[InputValsObs { key: "values", value: "self=actor:5:2;time=12.5;elapsed=0.25;view-angles={x:45,y:90.5,z:180};attack=1;jump=1;impulse=9;forward-move=0.5;side-move=-0.25;up-move=0.1" }] },
    &InputValsCase { name: "q1-millis", obs: &[InputValsObs { key: "values", value: "self=actor:5:2;time=12.5;elapsed=0.25;view-angles={x:45,y:90.5,z:180};attack=0;jump=0;impulse=9;forward-move=0.5;side-move=-0.25;up-move=0.1" }] },
    &InputValsCase { name: "qw-side", obs: &[InputValsObs { key: "values", value: "self=actor:5:2;time=1;elapsed=0.5;view-angles={x:45,y:90.5,z:180};attack=0;jump=1;impulse=4;forward-move=1;side-move=0.5;up-move=0" }] },
    &InputValsCase { name: "q3-side-accepted", obs: &[InputValsObs { key: "values", value: "self=actor:5:2;time=1;elapsed=0.5;view-angles={x:45,y:90.5,z:180};attack=1;jump=1;impulse=42;forward-move=1;side-move=0.5;up-move=0.5039370078740157" }] },
    &InputValsCase { name: "q2rr-upmove", obs: &[InputValsObs { key: "values", value: "self=actor:5:2;time=1;elapsed=0.5;view-angles={x:45,y:90.5,z:180};attack=0;jump=1;impulse=0;forward-move=0.5;side-move=0.25;up-move=1" }] },
    &InputValsCase { name: "q2rr-jump", obs: &[InputValsObs { key: "values", value: "self=actor:5:2;time=1;elapsed=0.5;view-angles={x:45,y:90.5,z:180};attack=0;jump=1;impulse=0;forward-move=0.5;side-move=0.25;up-move=1" }] },
    &InputValsCase { name: "controls-precedence", obs: &[InputValsObs { key: "values", value: "self=actor:5:2;time=1;elapsed=0.5;view-angles={x:45,y:90.5,z:180};attack=0;jump=0;impulse=77;forward-move=0;side-move=0;up-move=0" }] },
    &InputValsCase { name: "arsenal-precedence", obs: &[InputValsObs { key: "values", value: "self=actor:5:2;time=1;elapsed=0.5;view-angles={x:45,y:90.5,z:180};attack=0;jump=0;impulse=66;forward-move=0;side-move=0;up-move=0" }] },
    &InputValsCase { name: "accepted-default-zero", obs: &[InputValsObs { key: "values", value: "self=actor:5:2;time=1;elapsed=0.5;view-angles={x:45,y:90.5,z:180};attack=0;jump=0;impulse=0;forward-move=0;side-move=0;up-move=0" }] },
    &InputValsCase { name: "q2-jump-upmove", obs: &[InputValsObs { key: "values", value: "self=actor:5:2;time=1;elapsed=0.5;view-angles={x:45,y:90.5,z:180};attack=0;jump=1;impulse=9;forward-move=0;side-move=0;up-move=0.075" }] },
];
