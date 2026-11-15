// @generated from /tmp/sceneq2_golden.ts via Bun; do not edit by hand.
// Oracle expectations for Q2 scene dispatch (SharedSceneQueries over Q2).

/// One recorded observation (`key`, canonical value).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SceneQ2Obs {
    pub key: &'static str,
    pub value: &'static str,
}

pub struct SceneQ2Case {
    pub name: &'static str,
    pub obs: &'static [SceneQ2Obs],
}

pub const SCENEQ2_CASES: &[&SceneQ2Case] = &[
    &SceneQ2Case { name: "sceneq2", obs: &[
        SceneQ2Obs { key: "disp-q2-trace-hit", value: "fraction=0.373046875,allSolid=false,startSolid=false,contents=1,surface=set,secondary=null" },
        SceneQ2Obs { key: "disp-q2-trace-miss", value: "fraction=1,allSolid=false,startSolid=false,contents=0,surface=set,secondary=null" },
        SceneQ2Obs { key: "disp-q2-pc", value: "1,1" },
        SceneQ2Obs { key: "disp-q2-point-leaf", value: "0" },
        SceneQ2Obs { key: "disp-q2-leaf-cluster", value: "0" },
        SceneQ2Obs { key: "disp-q2-leaf-area", value: "1" },
        SceneQ2Obs { key: "disp-q2-box-leaves", value: "0,1|top=0|ov=false" },
        SceneQ2Obs { key: "disp-q2-areas", value: "true" },
        SceneQ2Obs { key: "disp-q2-cv", value: "true" },
        SceneQ2Obs { key: "disp-q2-bits", value: "2" },
    ] },
];
