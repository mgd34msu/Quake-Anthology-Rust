// @generated from /tmp/q3world_golden.ts via Bun; do not edit by hand.
// Oracle expectations for the Q3 world trace engine (world.ts).

/// One recorded observation (`key`, canonical value).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q3WorldObs {
    pub key: &'static str,
    pub value: &'static str,
}

pub struct Q3WorldCase {
    pub name: &'static str,
    pub obs: &'static [Q3WorldObs],
}

pub const Q3WORLD_CASES: &[&Q3WorldCase] = &[&Q3WorldCase {
    name: "q3world",
    obs: &[
        Q3WorldObs { key: "trace-point", value: "{\"fraction\":0.6583333611488342,\"end\":{\"x\":0,\"y\":0,\"z\":0.125},\"normal\":{\"x\":0,\"y\":0,\"z\":1},\"distance\":0,\"allSolid\":false,\"startSolid\":false,\"contents\":1,\"surfaceFlags\":16}" },
        Q3WorldObs { key: "trace-box", value: "{\"fraction\":0.125,\"end\":{\"x\":0,\"y\":0,\"z\":8.125},\"normal\":{\"x\":0,\"y\":0,\"z\":1},\"distance\":0,\"allSolid\":false,\"startSolid\":false,\"contents\":1,\"surfaceFlags\":16}" },
        Q3WorldObs { key: "trace-caps", value: "{\"fraction\":0,\"end\":{\"x\":0,\"y\":0,\"z\":10},\"normal\":{\"x\":0,\"y\":0,\"z\":0},\"distance\":0,\"allSolid\":true,\"startSolid\":true,\"contents\":1,\"surfaceFlags\":0}" },
        Q3WorldObs { key: "trace-stationary", value: "{\"fraction\":0,\"end\":{\"x\":0,\"y\":0,\"z\":-5},\"normal\":{\"x\":0,\"y\":0,\"z\":0},\"distance\":0,\"allSolid\":true,\"startSolid\":true,\"contents\":1,\"surfaceFlags\":0}" },
        Q3WorldObs { key: "trace-miss", value: "{\"fraction\":1,\"end\":{\"x\":40,\"y\":0,\"z\":5},\"normal\":{\"x\":0,\"y\":0,\"z\":0},\"distance\":0,\"allSolid\":false,\"startSolid\":false,\"contents\":0,\"surfaceFlags\":0}" },
        Q3WorldObs { key: "trace-stationary-box", value: "{\"fraction\":0,\"end\":{\"x\":0,\"y\":0,\"z\":-6},\"normal\":{\"x\":0,\"y\":0,\"z\":0},\"distance\":0,\"allSolid\":true,\"startSolid\":true,\"contents\":1,\"surfaceFlags\":0}" },
        Q3WorldObs { key: "trace-startsolid", value: "{\"fraction\":1,\"end\":{\"x\":0,\"y\":0,\"z\":10},\"normal\":{\"x\":0,\"y\":0,\"z\":0},\"distance\":0,\"allSolid\":false,\"startSolid\":true,\"contents\":0,\"surfaceFlags\":0}" },
        Q3WorldObs { key: "contents-in", value: "1" },
        Q3WorldObs { key: "contents-out", value: "0" },
        Q3WorldObs { key: "trace-transformed", value: "{\"fraction\":0.6583333611488342,\"end\":{\"x\":0,\"y\":0,\"z\":0.125},\"normal\":{\"x\":0,\"y\":0,\"z\":1},\"distance\":0,\"allSolid\":false,\"startSolid\":false,\"contents\":1,\"surfaceFlags\":16}" },
        Q3WorldObs { key: "contents-transformed", value: "1" },
        Q3WorldObs { key: "counters", value: "8,5,0,3" },
        Q3WorldObs { key: "trace-patch", value: "{\"fraction\":0.59375,\"end\":{\"x\":20,\"y\":20,\"z\":8.125},\"normal\":{\"x\":0,\"y\":0,\"z\":1},\"distance\":8,\"allSolid\":false,\"startSolid\":false,\"contents\":2,\"surfaceFlags\":32}" },
        Q3WorldObs { key: "trace-patch-skip", value: "{\"fraction\":0.7950000166893005,\"end\":{\"x\":20,\"y\":20,\"z\":0.125},\"normal\":{\"x\":0,\"y\":0,\"z\":1},\"distance\":0,\"allSolid\":false,\"startSolid\":false,\"contents\":1,\"surfaceFlags\":16}" },
        Q3WorldObs { key: "trace-patch-stationary", value: "{\"fraction\":0,\"end\":{\"x\":20,\"y\":20,\"z\":8},\"normal\":{\"x\":0,\"y\":0,\"z\":0},\"distance\":0,\"allSolid\":true,\"startSolid\":true,\"contents\":2,\"surfaceFlags\":0}" },
        Q3WorldObs { key: "counters-patch", value: "3,1,1,0" },
        Q3WorldObs { key: "clip-handle", value: "255" },
        Q3WorldObs { key: "clip-model-count", value: "1" },
        Q3WorldObs { key: "clip-inline", value: "0" },
        Q3WorldObs { key: "clip-box-bounds", value: "{\"min\":{\"x\":-8,\"y\":-8,\"z\":-8},\"max\":{\"x\":8,\"y\":8,\"z\":8}}" },
        Q3WorldObs { key: "clip-box-contents", value: "33554432" },
        Q3WorldObs { key: "clip-box-contents-out", value: "0" },
        Q3WorldObs { key: "clip-box-trace", value: "{\"fraction\":0.296875,\"end\":{\"x\":0,\"y\":0,\"z\":8.125},\"normal\":{\"x\":0,\"y\":0,\"z\":1},\"distance\":8,\"allSolid\":false,\"startSolid\":false,\"contents\":33554432,\"surfaceFlags\":0}" },
        Q3WorldObs { key: "clip-inline-trace", value: "{\"fraction\":0.49687498807907104,\"end\":{\"x\":0,\"y\":0,\"z\":0.125},\"normal\":{\"x\":0,\"y\":0,\"z\":1},\"distance\":0,\"allSolid\":false,\"startSolid\":false,\"contents\":1,\"surfaceFlags\":16}" },
        Q3WorldObs { key: "counters-clip", value: "10,7,0,3" },
        Q3WorldObs { key: "media-open", value: "{\"inOpen\":true,\"inWater\":false}" },
        Q3WorldObs { key: "media-water", value: "{\"inOpen\":true,\"inWater\":true}" },
        Q3WorldObs { key: "media-dive", value: "{\"inOpen\":true,\"inWater\":true}" },
        Q3WorldObs { key: "portal-closed-first", value: "false" },
        Q3WorldObs { key: "portal-connected", value: "true" },
        Q3WorldObs { key: "portal-checkpoint", value: "{\"version\":1,\"floodValid\":2,\"noAreas\":false,\"areas\":[{\"flood\":1,\"floodValid\":2},{\"flood\":2,\"floodValid\":2},{\"flood\":2,\"floodValid\":2}],\"portals\":[0,0,0,0,0,1,0,1,0]}" },
        Q3WorldObs { key: "portal-closed-connected", value: "false" },
        Q3WorldObs { key: "portal-restored-connected", value: "true" },
        Q3WorldObs { key: "settings-noareas-connected", value: "true" },
        Q3WorldObs { key: "settings-noareas-bits", value: "[255]" },
        Q3WorldObs { key: "settings-nocurves", value: "1" },
        Q3WorldObs { key: "dispatch-hit", value: "{\"fraction\":1,\"end\":{\"x\":20,\"y\":20,\"z\":0},\"contents\":0,\"surfaceFlags\":0}" },
        Q3WorldObs { key: "dispatch-hit-pc", value: "{\"kind\":\"q3\",\"fraction\":0.59375,\"end\":{\"x\":20,\"y\":20,\"z\":8.125},\"startSolid\":false,\"allSolid\":false,\"contact\":{\"kind\":\"plane\",\"plane\":{\"normal\":{\"x\":0,\"y\":0,\"z\":1},\"distance\":8}},\"hit\":{\"kind\":\"world\",\"model\":0},\"contents\":2,\"surfaceFlags\":32,\"sourcePlane\":{\"normal\":{\"x\":0,\"y\":0,\"z\":1},\"distance\":8,\"type\":0,\"signbits\":0}}" },
        Q3WorldObs { key: "dispatch-pc", value: "{\"kind\":\"q3\",\"contents\":0}" },
    ] },
];
