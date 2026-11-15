// Generated from /tmp/inputkeys_out.json by /tmp/gen_inputkeys.py.
// TS oracle: /tmp/inputkeys_golden.ts (input/keys.ts).

/// One recorded observation (`key`, canonical value).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InputKeysObs {
    pub key: &'static str,
    pub value: &'static str,
}

pub struct InputKeysCase {
    pub name: &'static str,
    pub obs: &'static [InputKeysObs],
}

pub const INPUTKEYS_CASES: &[&InputKeysCase] = &[
    &InputKeysCase {
        name: "string-to-keynum",
        obs: &[
            InputKeysObs {
                key: "null-input",
                value: "-1",
            },
            InputKeysObs {
                key: "empty",
                value: "-1",
            },
            InputKeysObs {
                key: "char-a",
                value: "97",
            },
            InputKeysObs {
                key: "char-Z",
                value: "90",
            },
            InputKeysObs {
                key: "char-high",
                value: "-23",
            },
            InputKeysObs {
                key: "char-space",
                value: "32",
            },
            InputKeysObs {
                key: "hex-upper",
                value: "16",
            },
            InputKeysObs {
                key: "hex-lower",
                value: "31",
            },
            InputKeysObs {
                key: "hex-z",
                value: "0",
            },
            InputKeysObs {
                key: "hex-short",
                value: "-1",
            },
            InputKeysObs {
                key: "hex-full",
                value: "0",
            },
            InputKeysObs {
                key: "hex-mid",
                value: "16",
            },
            InputKeysObs {
                key: "name-escape",
                value: "27",
            },
            InputKeysObs {
                key: "name-lower",
                value: "27",
            },
            InputKeysObs {
                key: "name-mixed",
                value: "132",
            },
            InputKeysObs {
                key: "name-f12",
                value: "156",
            },
            InputKeysObs {
                key: "name-mouse3",
                value: "180",
            },
            InputKeysObs {
                key: "name-joy32",
                value: "216",
            },
            InputKeysObs {
                key: "name-aux32",
                value: "271",
            },
            InputKeysObs {
                key: "name-aux17",
                value: "256",
            },
            InputKeysObs {
                key: "name-semicolon",
                value: "59",
            },
            InputKeysObs {
                key: "name-pause",
                value: "131",
            },
            InputKeysObs {
                key: "name-enter",
                value: "13",
            },
            InputKeysObs {
                key: "name-ctrl",
                value: "137",
            },
            InputKeysObs {
                key: "name-kp",
                value: "176",
            },
            InputKeysObs {
                key: "name-wheeldown",
                value: "183",
            },
            InputKeysObs {
                key: "name-missing",
                value: "-1",
            },
            InputKeysObs {
                key: "text-nul",
                value: "97",
            },
            InputKeysObs {
                key: "text-high-name",
                value: "-23",
            },
        ],
    },
    &InputKeysCase {
        name: "keynum-to-string",
        obs: &[
            InputKeysObs {
                key: "missing",
                value: "<KEY NOT FOUND>",
            },
            InputKeysObs {
                key: "negative",
                value: "<OUT OF RANGE>",
            },
            InputKeysObs {
                key: "toolarge",
                value: "<OUT OF RANGE>",
            },
            InputKeysObs {
                key: "bang",
                value: "!",
            },
            InputKeysObs {
                key: "dquote",
                value: "0x22",
            },
            InputKeysObs {
                key: "semicolon",
                value: "SEMICOLON",
            },
            InputKeysObs {
                key: "char-A",
                value: "A",
            },
            InputKeysObs {
                key: "char-z",
                value: "z",
            },
            InputKeysObs {
                key: "escape",
                value: "ESCAPE",
            },
            InputKeysObs {
                key: "tab",
                value: "TAB",
            },
            InputKeysObs {
                key: "space",
                value: "SPACE",
            },
            InputKeysObs {
                key: "joy16",
                value: "JOY16",
            },
            InputKeysObs {
                key: "aux17",
                value: "AUX17",
            },
            InputKeysObs {
                key: "aux32",
                value: "AUX32",
            },
            InputKeysObs {
                key: "hex-fallback",
                value: "d",
            },
            InputKeysObs {
                key: "backspace",
                value: "BACKSPACE",
            },
            InputKeysObs {
                key: "pause",
                value: "PAUSE",
            },
            InputKeysObs {
                key: "command",
                value: "COMMAND",
            },
            InputKeysObs {
                key: "f1",
                value: "F1",
            },
        ],
    },
];
