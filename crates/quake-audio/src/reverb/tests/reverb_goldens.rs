// @generated from /tmp/reverb_golden.ts via Bun; do not edit by hand.
// Oracle expectations for the stereo reverb + underwater filter.
#![allow(dead_code)]

/// One recorded observation (`key`, canonical value).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReverbObs {
    pub key: &'static str,
    pub value: &'static str,
}

pub struct ReverbCase {
    pub name: &'static str,
    pub obs: &'static [ReverbObs],
}

pub const REVERB_CASES: &[&ReverbCase] = &[&ReverbCase {
    name: "reverb",
    obs: &[
        ReverbObs { key: "stereo-8000", value: "[1,-1,0.5,-0.5,0.25,-0.25,0,0]" },
        ReverbObs { key: "stereo-rate-8000", value: "8000" },
        ReverbObs { key: "stereo-tail-8000", value: "[-0.0009056595559864662,0.0010952383084501856,0.0000895913820650756,-0.000019814961416207307]=0.0400854437010815" },
        ReverbObs { key: "stereo-reset-8000", value: "[1,1,1,1]" },
        ReverbObs { key: "stereo-44100", value: "[1,-1,0.5,-0.5,0.25,-0.25,0,0]" },
        ReverbObs { key: "stereo-rate-44100", value: "44100" },
        ReverbObs { key: "stereo-tail-44100", value: "[0,-0.00118125,-0.00017272608956664465,0.00029424710976647947]=0.03618213527635862" },
        ReverbObs { key: "stereo-reset-44100", value: "[1,1,1,1]" },
        ReverbObs { key: "stereo-192000", value: "[1,-1,0.5,-0.5,0.25,-0.25,0,0]" },
        ReverbObs { key: "stereo-rate-192000", value: "192000" },
        ReverbObs { key: "stereo-tail-192000", value: "[0,0,0,0]=-0.01197787500000001" },
        ReverbObs { key: "stereo-reset-192000", value: "[1,1,1,1]" },
        ReverbObs { key: "stereo-hot", value: "[0.9,-0.9,0.1,0.2,-0.3,0.4]" },
        ReverbObs { key: "stereo-bad-rate", value: "ERR:RangeError: Invalid reverb sample rate" },
        ReverbObs { key: "stereo-bad-rate-high", value: "ERR:RangeError: Invalid reverb sample rate" },
        ReverbObs { key: "stereo-odd", value: "ERR:RangeError: Reverb requires stereo frames" },
        ReverbObs { key: "under-default", value: "[0.1255137944835154,0.0627568972417577,0.08100151770739447,0.10325765609545494,0.06015994321946308,0.11764840339474704]" },
        ReverbObs { key: "under-0.5", value: "[0.39057869393717115,0.2949679484946886,0.03652726305103485,0.27324301260314454]" },
        ReverbObs { key: "under-reset", value: "[1,0.5]" },
        ReverbObs { key: "under-8000", value: "[0.7222441933179605,-0.7222441933179605,1.0943153970164765,-1.0943153970164765]" },
    ] },
];
