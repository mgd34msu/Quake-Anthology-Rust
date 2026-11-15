// Generated from /tmp/msettings_out.json by /tmp/gen_msettings.py.
// TS oracle: /tmp/msettings_golden.ts (input/mouse-settings.ts).

/// One recorded observation (`key`, canonical value).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MsettingsObs {
    pub key: &'static str,
    pub value: &'static str,
}

pub struct MsettingsCase {
    pub name: &'static str,
    pub obs: &'static [MsettingsObs],
}

pub const MSETTINGS_CASES: &[&MsettingsCase] = &[
    &MsettingsCase { name: "defaults-q1-netquake", obs: &[MsettingsObs { key: "dump", value: "v_centerspeed=500:0;v_centermove=0.15:0;sensitivity=3:1;cl_mouseAccel=0:1;m_filter=0:1;m_yaw=0.022:1;m_pitch=0.022:1;m_side=0.8:1;m_forward=1:1;lookspring=0:1;lookstrafe=0:1;freelook=1:1" }, MsettingsObs { key: "tuning", value: "sens=3;accel=0;filter=0;yaw=0.02199999988079071;pitch=0.02199999988079071;invert=0;side=0.800000011920929;forward=1;free=1;spring=0;strafe=0" }] },
    &MsettingsCase { name: "defaults-q3", obs: &[MsettingsObs { key: "dump", value: "v_centerspeed=500:0;v_centermove=0.15:0;sensitivity=3:1;cl_mouseAccel=0:1;m_filter=0:1;m_yaw=0.022:1;m_pitch=0.022:1;m_side=0.8:1;m_forward=1:1;lookspring=0:1;lookstrafe=0:1;freelook=1:1" }, MsettingsObs { key: "tuning", value: "sens=3;accel=0;filter=0;yaw=0.02199999988079071;pitch=0.02199999988079071;invert=0;side=0.800000011920929;forward=1;free=1;spring=0;strafe=0" }] },
    &MsettingsCase { name: "write-then-read", obs: &[MsettingsObs { key: "dump", value: "v_centerspeed=500:0;v_centermove=0.15:0;sensitivity=4.5:1;cl_mouseAccel=0.25:1;m_filter=1:1;m_yaw=-0:1;m_pitch=-0:1;m_side=0.8:1;m_forward=1:1;lookspring=1:1;lookstrafe=1:1;freelook=0:1" }, MsettingsObs { key: "tuning", value: "sens=4.5;accel=0.25;filter=1;yaw=-0;pitch=0;invert=1;side=0.800000011920929;forward=1;free=0;spring=1;strafe=1" }] },
    &MsettingsCase { name: "filter-int-and-neg-pitch", obs: &[MsettingsObs { key: "tuning", value: "sens=3;accel=0;filter=1;yaw=0.02199999988079071;pitch=0.05000000074505806;invert=1;side=0.800000011920929;forward=1;free=1;spring=0;strafe=0" }] },
    &MsettingsCase { name: "filter-float", obs: &[MsettingsObs { key: "tuning", value: "sens=3;accel=0;filter=1;yaw=0.02199999988079071;pitch=0.02199999988079071;invert=0;side=0.800000011920929;forward=1;free=1;spring=0;strafe=0" }] },
    &MsettingsCase { name: "existing", obs: &[MsettingsObs { key: "dump", value: "v_centerspeed=500:0;v_centermove=0.15:0;sensitivity=9:0;cl_mouseAccel=0:1;m_filter=0:1;m_yaw=0.022:1;m_pitch=0.022:1;m_side=0.8:1;m_forward=1:1;lookspring=0:1;lookstrafe=0:1;freelook=1:1" }, MsettingsObs { key: "tuning", value: "sens=9;accel=0;filter=0;yaw=0.02199999988079071;pitch=0.02199999988079071;invert=0;side=0.800000011920929;forward=1;free=1;spring=0;strafe=0" }] },
];
