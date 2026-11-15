// @generated from /tmp/mixer_golden.ts via Bun; do not edit by hand.
// Oracle expectations for the audio mixer.
#![allow(dead_code)]

/// One recorded observation (`key`, canonical value).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MixerObs {
    pub key: &'static str,
    pub value: &'static str,
}

pub struct MixerCase {
    pub name: &'static str,
    pub obs: &'static [MixerObs],
}

pub const MIXER_CASES: &[&MixerCase] = &[&MixerCase {
    name: "mixer",
    obs: &[
        MixerObs {
            key: "spatialize-near-127",
            value: "[127,0]",
        },
        MixerObs {
            key: "spatialize-near-255",
            value: "[255,0]",
        },
        MixerObs {
            key: "spatialize-near-90",
            value: "[90,0]",
        },
        MixerObs {
            key: "spatialize-left-127",
            value: "[68,56]",
        },
        MixerObs {
            key: "spatialize-left-255",
            value: "[137,112]",
        },
        MixerObs {
            key: "spatialize-left-90",
            value: "[48,39]",
        },
        MixerObs {
            key: "spatialize-far-127",
            value: "[0,0]",
        },
        MixerObs {
            key: "spatialize-far-255",
            value: "[0,0]",
        },
        MixerObs {
            key: "spatialize-far-90",
            value: "[0,0]",
        },
        MixerObs {
            key: "spatialize-mono-127",
            value: "[127,127]",
        },
        MixerObs {
            key: "spatialize-mono-255",
            value: "[255,255]",
        },
        MixerObs {
            key: "spatialize-mono-90",
            value: "[90,90]",
        },
        MixerObs {
            key: "spatialize-self-127",
            value: "[63,63]",
        },
        MixerObs {
            key: "spatialize-self-255",
            value: "[127,127]",
        },
        MixerObs {
            key: "spatialize-self-90",
            value: "[45,45]",
        },
        MixerObs {
            key: "paint",
            value: "[-256,256,-1,0,32767,-32768]",
        },
        MixerObs {
            key: "start-local",
            value: "true",
        },
        MixerObs {
            key: "mix-basic",
            value: "[395,395,-396,-396,790,790,-791,-791,197,197,-198,-198,0,0,0,0]",
        },
        MixerObs {
            key: "events",
            value: "[]",
        },
        MixerObs {
            key: "volumes",
            value: "8",
        },
        MixerObs {
            key: "mix-ended",
            value: "[0,0,0,0,0,0,0,0]",
        },
        MixerObs {
            key: "volumes-after",
            value: "0",
        },
        MixerObs {
            key: "start-world",
            value: "true",
        },
        MixerObs {
            key: "mix-world",
            value: "[790,790,790,790]",
        },
        MixerObs {
            key: "world-volumes",
            value: "1",
        },
        MixerObs {
            key: "mix-raw",
            value: "[1000,1000,-1000,-1000,1000,1000,-1000,-1000]",
        },
        MixerObs {
            key: "mix-raw-resample",
            value: "[250,250,250,250,-250,-250,-250,-250]",
        },
        MixerObs {
            key: "mix-loop",
            value: "[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0]",
        },
        MixerObs {
            key: "loop-active",
            value: "true",
        },
        MixerObs {
            key: "loop-stopped",
            value: "false",
        },
        MixerObs {
            key: "start-q2",
            value: "true",
        },
        MixerObs {
            key: "mix-q2",
            value: "[32767,32767,-32768,-32768]",
        },
        MixerObs {
            key: "start-q1",
            value: "true",
        },
        MixerObs {
            key: "mix-q1",
            value: "[32767,32767,-32768,-32768]",
        },
        MixerObs {
            key: "err-rate",
            value: "ERR:RangeError: PCM sample rate must be a positive safe integer",
        },
        MixerObs {
            key: "err-stereo",
            value: "ERR:RangeError: sound effects must be mono, matching Quake S_LoadSound",
        },
        MixerObs {
            key: "err-empty",
            value: "ERR:RangeError: PCM frame count must be a positive safe integer",
        },
        MixerObs {
            key: "err-mismatch",
            value: "ERR:RangeError: PCM has 2 samples, expected 5",
        },
        MixerObs {
            key: "err-volume",
            value: "ok",
        },
        MixerObs {
            key: "bad-entity",
            value: "ERR:RangeError: entity must be an integer from 0 through 1024",
        },
        MixerObs {
            key: "bad-gain",
            value: "ERR:RangeError: music volume must be a finite nonnegative number",
        },
    ],
}];
