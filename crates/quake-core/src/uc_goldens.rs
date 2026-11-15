// Generated from /tmp/uc_out.json by /tmp/gen_uc.py.
// TS oracle: /tmp/uc_golden.ts (input/user-command.ts).

/// One recorded observation (`key`, canonical value).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UcObs {
    pub key: &'static str,
    pub value: &'static str,
}

pub struct UcCase {
    pub name: &'static str,
    pub obs: &'static [UcObs],
}

pub const UC_CASES: &[&UcCase] = &[
    &UcCase { name: "tunings", obs: &[UcObs { key: "q1-netquake", value: "{\"forwardSpeed\":200,\"backSpeed\":200,\"sideSpeed\":350,\"upSpeed\":200,\"yawSpeed\":140,\"pitchSpeed\":150,\"angleSpeedMultiplier\":1.5,\"moveSpeedMultiplier\":2,\"alwaysRun\":false}" }, UcObs { key: "q2-classic", value: "{\"forwardSpeed\":200,\"backSpeed\":200,\"sideSpeed\":200,\"upSpeed\":200,\"yawSpeed\":140,\"pitchSpeed\":150,\"angleSpeedMultiplier\":1.5,\"moveSpeedMultiplier\":2,\"alwaysRun\":true}" }, UcObs { key: "q3", value: "{\"forwardSpeed\":200,\"backSpeed\":200,\"sideSpeed\":200,\"upSpeed\":200,\"yawSpeed\":140,\"pitchSpeed\":150,\"angleSpeedMultiplier\":1.5,\"moveSpeedMultiplier\":2,\"alwaysRun\":true}" }] },
    &UcCase { name: "idle-q1n", obs: &[UcObs { key: "render", value: "kind=q1-netquake;ack=12.5;angles=0,0,0;fwd=0;side=0;up=0;btn=0;imp=0" }] },
    &UcCase { name: "idle-qw", obs: &[UcObs { key: "render", value: "kind=q1-quakeworld;ms=16;angles=10,19.9951171875,5;fwd=0;side=0;up=0;btn=0;imp=0" }] },
    &UcCase { name: "idle-q2", obs: &[UcObs { key: "render", value: "kind=q2-classic;ms=16;light=100;words=12925,0,0;fwd=0;side=0;up=0;btn=0;imp=0" }] },
    &UcCase { name: "idle-q2r", obs: &[UcObs { key: "render", value: "kind=q2-rerelease;ms=16;sf=77;angles=0,0,0;fwd=0;side=0;btn=0" }] },
    &UcCase { name: "idle-q3", obs: &[UcObs { key: "render", value: "kind=q3;st=5000;weapon=3;words=0,0,0;fwd=0;side=0;up=0;btn=0" }] },
    &UcCase { name: "move-run", obs: &[UcObs { key: "render", value: "kind=q2-classic;ms=16;light=90;words=60,65212,0;fwd=400;side=0;up=400;btn=129;imp=7" }] },
    &UcCase { name: "strafe-klook", obs: &[UcObs { key: "render", value: "kind=q1-quakeworld;ms=16;angles=30,0,0;fwd=-24;side=-175;up=0;btn=0;imp=0" }] },
    &UcCase { name: "q3-buttons", obs: &[UcObs { key: "render", value: "kind=q3;st=9000;weapon=1;words=65354,65172,0;fwd=-32;side=63;up=0;btn=39" }] },
    &UcCase { name: "q3-any", obs: &[UcObs { key: "render", value: "kind=q3;st=100;weapon=0;words=0,0,0;fwd=0;side=0;up=0;btn=2048" }] },
    &UcCase { name: "walk-toggle", obs: &[UcObs { key: "running", value: "kind=q2-classic;ms=16;light=0;words=0,0,0;fwd=400;side=0;up=0;btn=0;imp=0" }, UcObs { key: "walking", value: "kind=q2-classic;ms=16;light=0;words=0,0,0;fwd=200;side=0;up=0;btn=0;imp=0" }] },
    &UcCase { name: "q1-clamp", obs: &[UcObs { key: "render", value: "kind=q1-netquake;ack=1;angles=80,0,50;fwd=0;side=0;up=0;btn=0;imp=0" }] },
    &UcCase { name: "mismatch", obs: &[UcObs { key: "error", value: "User-command frame and input dialect differ" }] },
    &UcCase { name: "angles-api", obs: &[UcObs { key: "set-error-nan", value: "RangeError" }, UcObs { key: "before", value: "1,2,3" }, UcObs { key: "after-center", value: "-4,2,3" }, UcObs { key: "after-clear", value: "0,0,0" }] },
];
