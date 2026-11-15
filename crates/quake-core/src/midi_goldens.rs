// Generated from /tmp/midi_out.json by /tmp/gen_midi.py.
// TS oracle: /tmp/midi_golden.ts (input/midi.ts).

/// One recorded observation (`key`, canonical value).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MidiObs {
    pub key: &'static str,
    pub value: &'static str,
}

pub struct MidiCase {
    pub name: &'static str,
    pub obs: &'static [MidiObs],
}

pub const MIDI_CASES: &[&MidiCase] = &[
    &MidiCase { name: "disabled", obs: &[MidiObs { key: "connected", value: "false" }, MidiObs { key: "events", value: "" }, MidiObs { key: "opened", value: "" }] },
    &MidiCase { name: "enabled", obs: &[MidiObs { key: "connected", value: "true" }, MidiObs { key: "events", value: "217,1,42;217,0,42" }, MidiObs { key: "opened", value: "/dev/snd/midiC0D1" }] },
    &MidiCase { name: "bad-device", obs: &[MidiObs { key: "connected", value: "false" }, MidiObs { key: "printed", value: "\"WARNING: could not open MIDI device 7: device index is outside 1 available devices\\n\"" }] },
    &MidiCase { name: "channel-switch", obs: &[MidiObs { key: "events", value: "217,1,1;217,0,2" }] },
    &MidiCase { name: "release", obs: &[MidiObs { key: "events", value: "217,1,1;219,1,1;217,0,9;219,0,9" }] },
    &MidiCase { name: "info", obs: &[MidiObs { key: "printed", value: "\"\\nMIDI control:       enabled\\nport:               1\\nchannel:            1\\ncurrent device:     1\\nnumber of devices:  2\\n...device  0:       ALSA midiC0D1\\n...system path:     /dev/snd/midiC0D1\\n...manufacturer/product IDs: unavailable through Linux raw MIDI\\n\\n***device  1:       ALSA midiC0D2\\n...system path:     /dev/snd/midiC0D2\\n...manufacturer/product IDs: unavailable through Linux raw MIDI\\n\\n\"" }] },
    &MidiCase { name: "close", obs: &[MidiObs { key: "errors", value: "Source MIDI input is closed|Source MIDI input is closed|Source MIDI input is closed" }] },
];
