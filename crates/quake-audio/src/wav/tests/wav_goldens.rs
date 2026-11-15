// @generated from /tmp/wav_golden.ts via Bun; do not edit by hand.
// Oracle expectations for the WAV decoders.
#![allow(dead_code)]

/// One recorded observation (`key`, canonical value).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WavObs {
    pub key: &'static str,
    pub value: &'static str,
}

pub struct WavCase {
    pub name: &'static str,
    pub obs: &'static [WavObs],
}

pub const WAV_CASES: &[&WavCase] = &[&WavCase {
    name: "wav",
    obs: &[
        WavObs { key: "decode-pcm16", value: "{\"rate\":44100,\"channels\":1,\"frames\":3,\"loop\":null,\"bps\":2,\"samples\":[100,-200,300]}" },
        WavObs { key: "decode-pcm16-q3", value: "{\"rate\":44100,\"channels\":1,\"frames\":3,\"loop\":null,\"samples\":[100,-200,300]}" },
        WavObs { key: "decode-pcm16-quake", value: "{\"rate\":44100,\"frames\":3,\"loop\":null}" },
        WavObs { key: "decode-stereo", value: "{\"channels\":2,\"frames\":2,\"samples\":[100,-100,200,-200]}" },
        WavObs { key: "decode-8bit", value: "{\"frames\":4,\"samples\":[0,32512,-32768,256]}" },
        WavObs { key: "decode-24bit", value: "{\"frames\":3,\"samples\":[-129,32640,-1]}" },
        WavObs { key: "decode-cue", value: "ERR:BinaryError: <buffer>:84: WAV loop start 42 is outside 3 frames" },
        WavObs { key: "decode-smpl", value: "{\"loop\":12,\"frames\":30}" },
        WavObs { key: "err-no-riff", value: "ERR:BinaryError: <buffer>:0: expected \"RIFF\", got \"\\u0000\\u0000\\u0000\\u0000\"" },
        WavObs { key: "err-short", value: "ERR:BinaryError: <buffer>:0: truncated RIFF/WAVE header" },
        WavObs { key: "err-encoding", value: "ERR:BinaryError: <buffer>:20: unsupported WAV encoding 6; only PCM is supported" },
        WavObs { key: "err-channels", value: "ERR:BinaryError: <buffer>:22: unsupported WAV channel count 3" },
        WavObs { key: "err-width", value: "ERR:BinaryError: <buffer>:34: unsupported WAV sample width 32 bits" },
        WavObs { key: "err-align", value: "ERR:BinaryError: <buffer>:32: WAV block alignment 4 does not match 2" },
        WavObs { key: "err-rate", value: "ERR:BinaryError: <buffer>:28: WAV byte rate 12345 does not match 88200" },
        WavObs { key: "err-no-fmt", value: "ERR:BinaryError: <buffer>:12: missing WAV fmt chunk" },
        WavObs { key: "err-no-data", value: "ERR:BinaryError: <buffer>:12: missing WAV data chunk" },
        WavObs { key: "decode-q3-no-cue", value: "{\"loop\":null,\"frames\":3}" },
        WavObs { key: "info-rate", value: "44100" },
        WavObs { key: "info-channels", value: "1" },
        WavObs { key: "info-bytes", value: "2" },
        WavObs { key: "info-frames", value: "3" },
        WavObs { key: "info-sample0", value: "100" },
        WavObs { key: "info-sample2", value: "300" },
        WavObs { key: "info-decode", value: "44100:3:100,-200,300" },
        WavObs { key: "info-logs", value: "[]" },
        WavObs { key: "info-missing", value: "ERR:BinaryError: test:4: truncated WAV chunk header" },
        WavObs { key: "info-stereo-decode", value: "BinaryError: test:44: source WAV sound decoding requires mono channels" },
    ] },
];
