// Generated from /tmp/media_out.json by /tmp/gen_media.py.
// TS oracle: /tmp/media_golden.ts (collision/media.ts).

/// One recorded observation (`key`, canonical value).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MediaObs {
    pub key: &'static str,
    pub value: &'static str,
}

pub struct MediaCase {
    pub name: &'static str,
    pub obs: &'static [MediaObs],
}

pub const MEDIA_CASES: &[&MediaCase] = &[
    &MediaCase {
        name: "no-brushes",
        obs: &[MediaObs {
            key: "media",
            value: "true:false",
        }],
    },
    &MediaCase {
        name: "solid-only",
        obs: &[MediaObs {
            key: "media",
            value: "true:false",
        }],
    },
    &MediaCase {
        name: "liquid-only",
        obs: &[MediaObs {
            key: "media",
            value: "true:true",
        }],
    },
    &MediaCase {
        name: "empty-contents",
        obs: &[MediaObs {
            key: "media",
            value: "true:false",
        }],
    },
    &MediaCase {
        name: "all-negative",
        obs: &[MediaObs {
            key: "media",
            value: "false:true",
        }],
    },
    &MediaCase {
        name: "all-positive",
        obs: &[MediaObs {
            key: "media",
            value: "true:false",
        }],
    },
    &MediaCase {
        name: "solid-and-liquid",
        obs: &[MediaObs {
            key: "media",
            value: "true:true",
        }],
    },
    &MediaCase {
        name: "two-planes-box",
        obs: &[MediaObs {
            key: "media",
            value: "true:true",
        }],
    },
    &MediaCase {
        name: "fraction-half",
        obs: &[MediaObs {
            key: "media",
            value: "false:true",
        }],
    },
    &MediaCase {
        name: "no-planes",
        obs: &[MediaObs {
            key: "media",
            value: "true:false",
        }],
    },
    &MediaCase {
        name: "q3-family",
        obs: &[MediaObs {
            key: "media",
            value: "true:false",
        }],
    },
];
