// Generated from /tmp/modapp_out.json by /tmp/gen_modapp.py.
// TS oracle: /tmp/modapp_golden.ts (mod-client-applications.ts).

/// One recorded observation (`key`, canonical value).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModAppObs {
    pub key: &'static str,
    pub value: &'static str,
}

pub struct ModAppCase {
    pub name: &'static str,
    pub obs: &'static [ModAppObs],
}

pub const MODAPP_CASES: &[&ModAppCase] = &[
    &ModAppCase { name: "inactive", obs: &[ModAppObs { key: "value", value: "null" }] },
    &ModAppCase { name: "dead", obs: &[ModAppObs { key: "value", value: "null" }] },
    &ModAppCase { name: "begin-finish", obs: &[ModAppObs { key: "value", value: "before:1:q1-netquake:va=0,0,0 imp=9 btn=0;begin:1:null;after:1:completed:q1-netquake:va=0,0,0 imp=9 btn=0" }] },
    &ModAppCase { name: "parent", obs: &[ModAppObs { key: "value", value: "outer:1:parent=null;inner:2:parent=1" }] },
    &ModAppCase { name: "parent-unknown", obs: &[ModAppObs { key: "error", value: "Input application parent is no longer active" }] },
    &ModAppCase { name: "output-view-angles", obs: &[ModAppObs { key: "value", value: "q1-netquake:va=45,90.5,180 imp=9 btn=0" }] },
    &ModAppCase { name: "output-nan-angles", obs: &[ModAppObs { key: "error", value: "Source input aim must be finite" }] },
    &ModAppCase { name: "output-scalar", obs: &[ModAppObs { key: "value", value: "q1-netquake:va=0,0,0 imp=42 btn=1" }] },
    &ModAppCase { name: "checkpoint-restore", obs: &[ModAppObs { key: "value", value: "0:{\"error\":\"Cannot save during client input application\"}:1:0" }] },
    &ModAppCase { name: "release", obs: &[ModAppObs { key: "value", value: "1:completed" }] },
    &ModAppCase { name: "outcome-live-check", obs: &[ModAppObs { key: "value", value: "actor-removed" }] },
];
