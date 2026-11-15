// Generated from /tmp/q3policy_out.json by /tmp/gen_q3policy.py.
// TS oracle: /tmp/q3policy_golden.ts (q3-product-policy.ts).

/// One recorded observation (`key`, canonical value).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q3PolicyObs {
    pub key: &'static str,
    pub value: &'static str,
}

pub struct Q3PolicyCase {
    pub name: &'static str,
    pub obs: &'static [Q3PolicyObs],
}

pub const Q3POLICY_CASES: &[&Q3PolicyCase] = &[
    &Q3PolicyCase { name: "policy-00", obs: &[Q3PolicyObs { key: "render", value: "kind=retail;ui=-;mount=none;mount2=demo:demota:437558517;maps=map,devmap,spmap,spdevmap;gameinfo=gameinfo.txt;teaminfo=teaminfo.txt;teams=true;arenas=true" }] },
    &Q3PolicyCase { name: "policy-01", obs: &[Q3PolicyObs { key: "render", value: "kind=prerelease-ta-demo;ui=-;mount=none;mount2=demo:demota:437558517;maps=map,devmap,spmap,spdevmap;gameinfo=demogameinfo.txt;teaminfo=demoteaminfo.txt;teams=false;arenas=false" }] },
    &Q3PolicyCase { name: "policy-10", obs: &[Q3PolicyObs { key: "render", value: "kind=prerelease-demo;ui=retail;mount=demo;mount2=demo:demota:437558517;maps=map;gameinfo=gameinfo.txt;teaminfo=teaminfo.txt;teams=true;arenas=true" }] },
    &Q3PolicyCase { name: "policy-11", obs: &[Q3PolicyObs { key: "render", value: "kind=prerelease-demo;ui=demo;mount=demo;mount2=demo:demota:437558517;maps=map;gameinfo=demogameinfo.txt;teaminfo=demoteaminfo.txt;teams=false;arenas=false" }] },
    &Q3PolicyCase { name: "register-ta", obs: &[Q3PolicyObs { key: "render", value: "kind=prerelease-ta-demo;ui=-;mount=none;mount2=demo:demota:437558517;maps=map,devmap,spmap,spdevmap;gameinfo=demogameinfo.txt;teaminfo=demoteaminfo.txt;teams=false;arenas=false" }] },
    &Q3PolicyCase { name: "register-both", obs: &[Q3PolicyObs { key: "render", value: "kind=prerelease-demo;ui=demo;mount=demo;mount2=demo:demota:437558517;maps=map;gameinfo=demogameinfo.txt;teaminfo=demoteaminfo.txt;teams=false;arenas=false" }] },
    &Q3PolicyCase { name: "register-zero", obs: &[Q3PolicyObs { key: "render", value: "kind=retail;ui=-;mount=none;mount2=demo:demota:437558517;maps=map,devmap,spmap,spdevmap;gameinfo=gameinfo.txt;teaminfo=teaminfo.txt;teams=true;arenas=true" }] },
    &Q3PolicyCase { name: "register-default", obs: &[Q3PolicyObs { key: "render", value: "kind=retail;ui=-;mount=none;mount2=demo:demota:437558517;maps=map,devmap,spmap,spdevmap;gameinfo=gameinfo.txt;teaminfo=teaminfo.txt;teams=true;arenas=true" }] },
];
