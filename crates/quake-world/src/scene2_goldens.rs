// @generated from /tmp/scene2_golden.ts via Bun; do not edit by hand.
// Oracle expectations for dispatcher derived-path integration.

/// One recorded observation (`key`, canonical value).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scene2Obs {
    pub key: &'static str,
    pub value: &'static str,
}

pub struct Scene2Case {
    pub name: &'static str,
    pub obs: &'static [Scene2Obs],
}

pub const SCENE2_CASES: &[&Scene2Case] = &[&Scene2Case {
    name: "scene2",
    obs: &[
        Scene2Obs {
            key: "disp-capsule-hit",
            value: "fraction=0.435546875,allSolid=false,startSolid=false,hit=world,contents=-2",
        },
        Scene2Obs {
            key: "disp-capsule-miss",
            value: "fraction=1,allSolid=false,startSolid=false,hit=none,contents=-1",
        },
        Scene2Obs {
            key: "disp-box-derived-hit",
            value: "fraction=0.435546875,allSolid=false,startSolid=false,hit=world,contents=-2",
        },
        Scene2Obs {
            key: "disp-box-native-hit",
            value: "fraction=0.560546875,allSolid=false,startSolid=false,hit=world,contents=-2",
        },
    ],
}];
