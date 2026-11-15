// Generated from /tmp/scene_out.json by /tmp/gen_scene.py.
// TS oracle: /tmp/scene_golden.ts (world/collision/index.ts SharedSceneQueries skeleton).

/// One recorded observation (`key`, canonical value).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SceneObs {
    pub key: &'static str,
    pub value: &'static str,
}

pub struct SceneCase {
    pub name: &'static str,
    pub obs: &'static [SceneObs],
}

pub const SCENE_CASES: &[&SceneCase] = &[&SceneCase {
    name: "scene",
    obs: &[
        SceneObs {
            key: "scene-world",
            value: "fraction=0.498046875,allSolid=false,startSolid=false,hit=world,contents=-2",
        },
        SceneObs {
            key: "scene-actor",
            value: "fraction=1,allSolid=false,startSolid=true,hit=actor,contents=undef",
        },
        SceneObs {
            key: "scene-excluded",
            value: "fraction=0.498046875,allSolid=false,startSolid=false,hit=world,contents=-2",
        },
    ],
}];
