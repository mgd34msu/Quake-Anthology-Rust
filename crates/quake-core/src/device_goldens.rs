// Generated from /tmp/device_out.json by /tmp/gen_device.py.
// TS oracle: /tmp/device_golden.ts (input/device-settings.ts).

/// One recorded observation (`key`, canonical value).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DeviceObs {
    pub key: &'static str,
    pub value: &'static str,
}

pub struct DeviceCase {
    pub name: &'static str,
    pub obs: &'static [DeviceObs],
}

pub const DEVICE_CASES: &[&DeviceCase] = &[
    &DeviceCase { name: "names", obs: &[DeviceObs { key: "names", value: "in_midi,in_midiport,in_midichannel,in_mididevice,in_midiseat,in_mouse,in_dgamouse,in_subframe,in_nograb,in_joystick,in_debugjoystick,joy_threshold,in_joystickProfile,in_joyBallScale,in_joystickSeat" }] },
    &DeviceCase { name: "all-q1-netquake", obs: &[DeviceObs { key: "dump", value: "in_midi=0:1;in_midiport=1:1;in_midichannel=1:1;in_mididevice=0:1;in_midiseat=1:1;in_mouse=1:1;in_dgamouse=1:1;in_subframe=1:1;in_nograb=0:0;in_joystick=0:1;in_debugjoystick=0:0;joy_threshold=0.15:1;in_joystickProfile=linux:1;in_joyBallScale=0.02:1;in_joystickSeat=1:1" }] },
    &DeviceCase { name: "all-q1-quakeworld", obs: &[DeviceObs { key: "dump", value: "in_midi=0:1;in_midiport=1:1;in_midichannel=1:1;in_mididevice=0:1;in_midiseat=1:1;in_mouse=1:1;in_dgamouse=1:1;in_subframe=1:1;in_nograb=0:0;in_joystick=0:1;in_debugjoystick=0:0;joy_threshold=0.15:1;in_joystickProfile=linux:1;in_joyBallScale=0.02:1;in_joystickSeat=1:1" }] },
    &DeviceCase { name: "all-q2-classic", obs: &[DeviceObs { key: "dump", value: "in_midi=0:1;in_midiport=1:1;in_midichannel=1:1;in_mididevice=0:1;in_midiseat=1:1;in_mouse=1:1;in_dgamouse=1:1;in_subframe=1:1;in_nograb=0:0;in_joystick=0:17;in_debugjoystick=0:0;joy_threshold=0.15:1;in_joystickProfile=linux:17;in_joyBallScale=0.02:1;in_joystickSeat=1:1" }] },
    &DeviceCase { name: "all-q2-rerelease", obs: &[DeviceObs { key: "dump", value: "in_midi=0:1;in_midiport=1:1;in_midichannel=1:1;in_mididevice=0:1;in_midiseat=1:1;in_mouse=1:1;in_dgamouse=1:1;in_subframe=1:1;in_nograb=0:0;in_joystick=0:17;in_debugjoystick=0:0;joy_threshold=0.15:1;in_joystickProfile=linux:17;in_joyBallScale=0.02:1;in_joystickSeat=1:1" }] },
    &DeviceCase { name: "all-q3", obs: &[DeviceObs { key: "dump", value: "in_midi=0:1;in_midiport=1:1;in_midichannel=1:1;in_mididevice=0:1;in_midiseat=1:1;in_mouse=1:1;in_dgamouse=1:1;in_subframe=1:1;in_nograb=0:0;in_joystick=0:33;in_debugjoystick=0:256;joy_threshold=0.15:1;in_joystickProfile=linux:33;in_joyBallScale=0.02:1;in_joystickSeat=1:1" }] },
    &DeviceCase { name: "midi-only", obs: &[DeviceObs { key: "dump", value: "in_midi=0:1;in_midiport=1:1;in_midichannel=1:1;in_mididevice=0:1;in_midiseat=1:1;in_mouse=missing;in_dgamouse=missing;in_subframe=missing;in_nograb=missing;in_joystick=missing;in_debugjoystick=missing;joy_threshold=missing;in_joystickProfile=missing;in_joyBallScale=missing;in_joystickSeat=missing" }] },
    &DeviceCase { name: "source-only", obs: &[DeviceObs { key: "dump", value: "in_midi=missing;in_midiport=missing;in_midichannel=missing;in_mididevice=missing;in_midiseat=missing;in_mouse=1:1;in_dgamouse=1:1;in_subframe=1:1;in_nograb=0:0;in_joystick=0:17;in_debugjoystick=0:0;joy_threshold=0.15:1;in_joystickProfile=linux:17;in_joyBallScale=0.02:1;in_joystickSeat=1:1" }] },
    &DeviceCase { name: "existing", obs: &[DeviceObs { key: "dump", value: "in_midi=0:1;in_midiport=1:1;in_midichannel=1:1;in_mididevice=0:1;in_midiseat=1:1;in_mouse=0:0;in_dgamouse=1:1;in_subframe=1:1;in_nograb=0:0;in_joystick=0:33;in_debugjoystick=0:256;joy_threshold=0.15:1;in_joystickProfile=linux:33;in_joyBallScale=0.02:1;in_joystickSeat=1:1" }] },
];
