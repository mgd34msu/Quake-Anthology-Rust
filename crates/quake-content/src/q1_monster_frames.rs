// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 monster frame table. Generated from
//! `src/content/q1/base/frames.ts` (generate-q1-monster-frames);
//! do not edit by hand. Regenerate to update.

/// One generated frame operation, grouped by kind.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MonsterOp {
    Ai {
        mode: &'static str,
        distance: i32,
    },
    Sound {
        path: &'static str,
        channel: &'static str,
        attenuation: i32,
        comparison: &'static str,
        chance: f64,
    },
    Solid,
    Lightstyle(&'static str),
    Action(&'static str),
}

/// One generated monster frame.
#[derive(Debug, PartialEq)]
pub struct MonsterFrameLine {
    pub frame: i32,
    pub next: &'static str,
    pub operations: &'static [MonsterOp],
}

pub const MONSTER_FRAMES: &[(&str, MonsterFrameLine)] = &[
    (
        "ogre_stand1",
        MonsterFrameLine {
            frame: 0,
            next: "ogre_stand2",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "ogre_stand2",
        MonsterFrameLine {
            frame: 1,
            next: "ogre_stand3",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "ogre_stand3",
        MonsterFrameLine {
            frame: 2,
            next: "ogre_stand4",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "ogre_stand4",
        MonsterFrameLine {
            frame: 3,
            next: "ogre_stand5",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "ogre_stand5",
        MonsterFrameLine {
            frame: 4,
            next: "ogre_stand6",
            operations: &[
                MonsterOp::Sound {
                    path: "ogre/ogidle.wav",
                    channel: "voice",
                    attenuation: 2,
                    comparison: "less",
                    chance: 0.2,
                },
                MonsterOp::Ai {
                    mode: "stand",
                    distance: 0,
                },
            ],
        },
    ),
    (
        "ogre_stand6",
        MonsterFrameLine {
            frame: 5,
            next: "ogre_stand7",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "ogre_stand7",
        MonsterFrameLine {
            frame: 6,
            next: "ogre_stand8",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "ogre_stand8",
        MonsterFrameLine {
            frame: 7,
            next: "ogre_stand9",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "ogre_stand9",
        MonsterFrameLine {
            frame: 8,
            next: "ogre_stand1",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "ogre_walk1",
        MonsterFrameLine {
            frame: 9,
            next: "ogre_walk2",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 3,
            }],
        },
    ),
    (
        "ogre_walk2",
        MonsterFrameLine {
            frame: 10,
            next: "ogre_walk3",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 2,
            }],
        },
    ),
    (
        "ogre_walk3",
        MonsterFrameLine {
            frame: 11,
            next: "ogre_walk4",
            operations: &[
                MonsterOp::Ai {
                    mode: "walk",
                    distance: 2,
                },
                MonsterOp::Sound {
                    path: "ogre/ogidle.wav",
                    channel: "voice",
                    attenuation: 2,
                    comparison: "less",
                    chance: 0.2,
                },
            ],
        },
    ),
    (
        "ogre_walk4",
        MonsterFrameLine {
            frame: 12,
            next: "ogre_walk5",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 2,
            }],
        },
    ),
    (
        "ogre_walk5",
        MonsterFrameLine {
            frame: 13,
            next: "ogre_walk6",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 2,
            }],
        },
    ),
    (
        "ogre_walk6",
        MonsterFrameLine {
            frame: 14,
            next: "ogre_walk7",
            operations: &[
                MonsterOp::Ai {
                    mode: "walk",
                    distance: 5,
                },
                MonsterOp::Sound {
                    path: "ogre/ogdrag.wav",
                    channel: "voice",
                    attenuation: 2,
                    comparison: "less",
                    chance: 0.1,
                },
            ],
        },
    ),
    (
        "ogre_walk7",
        MonsterFrameLine {
            frame: 15,
            next: "ogre_walk8",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 3,
            }],
        },
    ),
    (
        "ogre_walk8",
        MonsterFrameLine {
            frame: 16,
            next: "ogre_walk9",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 2,
            }],
        },
    ),
    (
        "ogre_walk9",
        MonsterFrameLine {
            frame: 17,
            next: "ogre_walk10",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 3,
            }],
        },
    ),
    (
        "ogre_walk10",
        MonsterFrameLine {
            frame: 18,
            next: "ogre_walk11",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 1,
            }],
        },
    ),
    (
        "ogre_walk11",
        MonsterFrameLine {
            frame: 19,
            next: "ogre_walk12",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 2,
            }],
        },
    ),
    (
        "ogre_walk12",
        MonsterFrameLine {
            frame: 20,
            next: "ogre_walk13",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 3,
            }],
        },
    ),
    (
        "ogre_walk13",
        MonsterFrameLine {
            frame: 21,
            next: "ogre_walk14",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 3,
            }],
        },
    ),
    (
        "ogre_walk14",
        MonsterFrameLine {
            frame: 22,
            next: "ogre_walk15",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 3,
            }],
        },
    ),
    (
        "ogre_walk15",
        MonsterFrameLine {
            frame: 23,
            next: "ogre_walk16",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 3,
            }],
        },
    ),
    (
        "ogre_walk16",
        MonsterFrameLine {
            frame: 24,
            next: "ogre_walk1",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 4,
            }],
        },
    ),
    (
        "ogre_run1",
        MonsterFrameLine {
            frame: 25,
            next: "ogre_run2",
            operations: &[
                MonsterOp::Ai {
                    mode: "run",
                    distance: 9,
                },
                MonsterOp::Sound {
                    path: "ogre/ogidle2.wav",
                    channel: "voice",
                    attenuation: 2,
                    comparison: "less",
                    chance: 0.2,
                },
            ],
        },
    ),
    (
        "ogre_run2",
        MonsterFrameLine {
            frame: 26,
            next: "ogre_run3",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 12,
            }],
        },
    ),
    (
        "ogre_run3",
        MonsterFrameLine {
            frame: 27,
            next: "ogre_run4",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 8,
            }],
        },
    ),
    (
        "ogre_run4",
        MonsterFrameLine {
            frame: 28,
            next: "ogre_run5",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 22,
            }],
        },
    ),
    (
        "ogre_run5",
        MonsterFrameLine {
            frame: 29,
            next: "ogre_run6",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 16,
            }],
        },
    ),
    (
        "ogre_run6",
        MonsterFrameLine {
            frame: 30,
            next: "ogre_run7",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 4,
            }],
        },
    ),
    (
        "ogre_run7",
        MonsterFrameLine {
            frame: 31,
            next: "ogre_run8",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 13,
            }],
        },
    ),
    (
        "ogre_run8",
        MonsterFrameLine {
            frame: 32,
            next: "ogre_run1",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 24,
            }],
        },
    ),
    (
        "ogre_swing1",
        MonsterFrameLine {
            frame: 33,
            next: "ogre_swing2",
            operations: &[
                MonsterOp::Ai {
                    mode: "charge",
                    distance: 11,
                },
                MonsterOp::Sound {
                    path: "ogre/ogsawatk.wav",
                    channel: "weapon",
                    attenuation: 1,
                    comparison: "less",
                    chance: -1.0,
                },
            ],
        },
    ),
    (
        "ogre_swing2",
        MonsterFrameLine {
            frame: 34,
            next: "ogre_swing3",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 1,
            }],
        },
    ),
    (
        "ogre_swing3",
        MonsterFrameLine {
            frame: 35,
            next: "ogre_swing4",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 4,
            }],
        },
    ),
    (
        "ogre_swing4",
        MonsterFrameLine {
            frame: 36,
            next: "ogre_swing5",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 13,
            }],
        },
    ),
    (
        "ogre_swing5",
        MonsterFrameLine {
            frame: 37,
            next: "ogre_swing6",
            operations: &[
                MonsterOp::Ai {
                    mode: "charge",
                    distance: 9,
                },
                MonsterOp::Action("ogre_swing5"),
            ],
        },
    ),
    (
        "ogre_swing6",
        MonsterFrameLine {
            frame: 38,
            next: "ogre_swing7",
            operations: &[MonsterOp::Action("ogre_swing6")],
        },
    ),
    (
        "ogre_swing7",
        MonsterFrameLine {
            frame: 39,
            next: "ogre_swing8",
            operations: &[MonsterOp::Action("ogre_swing7")],
        },
    ),
    (
        "ogre_swing8",
        MonsterFrameLine {
            frame: 40,
            next: "ogre_swing9",
            operations: &[MonsterOp::Action("ogre_swing8")],
        },
    ),
    (
        "ogre_swing9",
        MonsterFrameLine {
            frame: 41,
            next: "ogre_swing10",
            operations: &[MonsterOp::Action("ogre_swing9")],
        },
    ),
    (
        "ogre_swing10",
        MonsterFrameLine {
            frame: 42,
            next: "ogre_swing11",
            operations: &[MonsterOp::Action("ogre_swing10")],
        },
    ),
    (
        "ogre_swing11",
        MonsterFrameLine {
            frame: 43,
            next: "ogre_swing12",
            operations: &[MonsterOp::Action("ogre_swing11")],
        },
    ),
    (
        "ogre_swing12",
        MonsterFrameLine {
            frame: 44,
            next: "ogre_swing13",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 3,
            }],
        },
    ),
    (
        "ogre_swing13",
        MonsterFrameLine {
            frame: 45,
            next: "ogre_swing14",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 8,
            }],
        },
    ),
    (
        "ogre_swing14",
        MonsterFrameLine {
            frame: 46,
            next: "ogre_run1",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 9,
            }],
        },
    ),
    (
        "ogre_smash1",
        MonsterFrameLine {
            frame: 47,
            next: "ogre_smash2",
            operations: &[
                MonsterOp::Ai {
                    mode: "charge",
                    distance: 6,
                },
                MonsterOp::Sound {
                    path: "ogre/ogsawatk.wav",
                    channel: "weapon",
                    attenuation: 1,
                    comparison: "less",
                    chance: -1.0,
                },
            ],
        },
    ),
    (
        "ogre_smash2",
        MonsterFrameLine {
            frame: 48,
            next: "ogre_smash3",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 0,
            }],
        },
    ),
    (
        "ogre_smash3",
        MonsterFrameLine {
            frame: 49,
            next: "ogre_smash4",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 0,
            }],
        },
    ),
    (
        "ogre_smash4",
        MonsterFrameLine {
            frame: 50,
            next: "ogre_smash5",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 1,
            }],
        },
    ),
    (
        "ogre_smash5",
        MonsterFrameLine {
            frame: 51,
            next: "ogre_smash6",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 4,
            }],
        },
    ),
    (
        "ogre_smash6",
        MonsterFrameLine {
            frame: 52,
            next: "ogre_smash7",
            operations: &[
                MonsterOp::Ai {
                    mode: "charge",
                    distance: 4,
                },
                MonsterOp::Action("ogre_smash6"),
            ],
        },
    ),
    (
        "ogre_smash7",
        MonsterFrameLine {
            frame: 53,
            next: "ogre_smash8",
            operations: &[
                MonsterOp::Ai {
                    mode: "charge",
                    distance: 4,
                },
                MonsterOp::Action("ogre_smash7"),
            ],
        },
    ),
    (
        "ogre_smash8",
        MonsterFrameLine {
            frame: 54,
            next: "ogre_smash9",
            operations: &[
                MonsterOp::Ai {
                    mode: "charge",
                    distance: 10,
                },
                MonsterOp::Action("ogre_smash8"),
            ],
        },
    ),
    (
        "ogre_smash9",
        MonsterFrameLine {
            frame: 55,
            next: "ogre_smash10",
            operations: &[
                MonsterOp::Ai {
                    mode: "charge",
                    distance: 13,
                },
                MonsterOp::Action("ogre_smash9"),
            ],
        },
    ),
    (
        "ogre_smash10",
        MonsterFrameLine {
            frame: 56,
            next: "ogre_smash11",
            operations: &[MonsterOp::Action("ogre_smash10")],
        },
    ),
    (
        "ogre_smash11",
        MonsterFrameLine {
            frame: 57,
            next: "ogre_smash12",
            operations: &[
                MonsterOp::Ai {
                    mode: "charge",
                    distance: 2,
                },
                MonsterOp::Action("ogre_smash11"),
            ],
        },
    ),
    (
        "ogre_smash12",
        MonsterFrameLine {
            frame: 58,
            next: "ogre_smash13",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 0,
            }],
        },
    ),
    (
        "ogre_smash13",
        MonsterFrameLine {
            frame: 59,
            next: "ogre_smash14",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 4,
            }],
        },
    ),
    (
        "ogre_smash14",
        MonsterFrameLine {
            frame: 60,
            next: "ogre_run1",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "ogre_nail1",
        MonsterFrameLine {
            frame: 61,
            next: "ogre_nail2",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "ogre_nail2",
        MonsterFrameLine {
            frame: 62,
            next: "ogre_nail3",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "ogre_nail3",
        MonsterFrameLine {
            frame: 62,
            next: "ogre_nail4",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "ogre_nail4",
        MonsterFrameLine {
            frame: 63,
            next: "ogre_nail5",
            operations: &[
                MonsterOp::Ai {
                    mode: "face",
                    distance: 0,
                },
                MonsterOp::Action("ogre_nail4"),
            ],
        },
    ),
    (
        "ogre_nail5",
        MonsterFrameLine {
            frame: 64,
            next: "ogre_nail6",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "ogre_nail6",
        MonsterFrameLine {
            frame: 65,
            next: "ogre_nail7",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "ogre_nail7",
        MonsterFrameLine {
            frame: 66,
            next: "ogre_run1",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "ogre_pain1",
        MonsterFrameLine {
            frame: 67,
            next: "ogre_pain2",
            operations: &[],
        },
    ),
    (
        "ogre_pain2",
        MonsterFrameLine {
            frame: 68,
            next: "ogre_pain3",
            operations: &[],
        },
    ),
    (
        "ogre_pain3",
        MonsterFrameLine {
            frame: 69,
            next: "ogre_pain4",
            operations: &[],
        },
    ),
    (
        "ogre_pain4",
        MonsterFrameLine {
            frame: 70,
            next: "ogre_pain5",
            operations: &[],
        },
    ),
    (
        "ogre_pain5",
        MonsterFrameLine {
            frame: 71,
            next: "ogre_run1",
            operations: &[],
        },
    ),
    (
        "ogre_painb1",
        MonsterFrameLine {
            frame: 72,
            next: "ogre_painb2",
            operations: &[],
        },
    ),
    (
        "ogre_painb2",
        MonsterFrameLine {
            frame: 73,
            next: "ogre_painb3",
            operations: &[],
        },
    ),
    (
        "ogre_painb3",
        MonsterFrameLine {
            frame: 74,
            next: "ogre_run1",
            operations: &[],
        },
    ),
    (
        "ogre_painc1",
        MonsterFrameLine {
            frame: 75,
            next: "ogre_painc2",
            operations: &[],
        },
    ),
    (
        "ogre_painc2",
        MonsterFrameLine {
            frame: 76,
            next: "ogre_painc3",
            operations: &[],
        },
    ),
    (
        "ogre_painc3",
        MonsterFrameLine {
            frame: 77,
            next: "ogre_painc4",
            operations: &[],
        },
    ),
    (
        "ogre_painc4",
        MonsterFrameLine {
            frame: 78,
            next: "ogre_painc5",
            operations: &[],
        },
    ),
    (
        "ogre_painc5",
        MonsterFrameLine {
            frame: 79,
            next: "ogre_painc6",
            operations: &[],
        },
    ),
    (
        "ogre_painc6",
        MonsterFrameLine {
            frame: 80,
            next: "ogre_run1",
            operations: &[],
        },
    ),
    (
        "ogre_paind1",
        MonsterFrameLine {
            frame: 81,
            next: "ogre_paind2",
            operations: &[],
        },
    ),
    (
        "ogre_paind2",
        MonsterFrameLine {
            frame: 82,
            next: "ogre_paind3",
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 10,
            }],
        },
    ),
    (
        "ogre_paind3",
        MonsterFrameLine {
            frame: 83,
            next: "ogre_paind4",
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 9,
            }],
        },
    ),
    (
        "ogre_paind4",
        MonsterFrameLine {
            frame: 84,
            next: "ogre_paind5",
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 4,
            }],
        },
    ),
    (
        "ogre_paind5",
        MonsterFrameLine {
            frame: 85,
            next: "ogre_paind6",
            operations: &[],
        },
    ),
    (
        "ogre_paind6",
        MonsterFrameLine {
            frame: 86,
            next: "ogre_paind7",
            operations: &[],
        },
    ),
    (
        "ogre_paind7",
        MonsterFrameLine {
            frame: 87,
            next: "ogre_paind8",
            operations: &[],
        },
    ),
    (
        "ogre_paind8",
        MonsterFrameLine {
            frame: 88,
            next: "ogre_paind9",
            operations: &[],
        },
    ),
    (
        "ogre_paind9",
        MonsterFrameLine {
            frame: 89,
            next: "ogre_paind10",
            operations: &[],
        },
    ),
    (
        "ogre_paind10",
        MonsterFrameLine {
            frame: 90,
            next: "ogre_paind11",
            operations: &[],
        },
    ),
    (
        "ogre_paind11",
        MonsterFrameLine {
            frame: 91,
            next: "ogre_paind12",
            operations: &[],
        },
    ),
    (
        "ogre_paind12",
        MonsterFrameLine {
            frame: 92,
            next: "ogre_paind13",
            operations: &[],
        },
    ),
    (
        "ogre_paind13",
        MonsterFrameLine {
            frame: 93,
            next: "ogre_paind14",
            operations: &[],
        },
    ),
    (
        "ogre_paind14",
        MonsterFrameLine {
            frame: 94,
            next: "ogre_paind15",
            operations: &[],
        },
    ),
    (
        "ogre_paind15",
        MonsterFrameLine {
            frame: 95,
            next: "ogre_paind16",
            operations: &[],
        },
    ),
    (
        "ogre_paind16",
        MonsterFrameLine {
            frame: 96,
            next: "ogre_run1",
            operations: &[],
        },
    ),
    (
        "ogre_paine1",
        MonsterFrameLine {
            frame: 97,
            next: "ogre_paine2",
            operations: &[],
        },
    ),
    (
        "ogre_paine2",
        MonsterFrameLine {
            frame: 98,
            next: "ogre_paine3",
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 10,
            }],
        },
    ),
    (
        "ogre_paine3",
        MonsterFrameLine {
            frame: 99,
            next: "ogre_paine4",
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 9,
            }],
        },
    ),
    (
        "ogre_paine4",
        MonsterFrameLine {
            frame: 100,
            next: "ogre_paine5",
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 4,
            }],
        },
    ),
    (
        "ogre_paine5",
        MonsterFrameLine {
            frame: 101,
            next: "ogre_paine6",
            operations: &[],
        },
    ),
    (
        "ogre_paine6",
        MonsterFrameLine {
            frame: 102,
            next: "ogre_paine7",
            operations: &[],
        },
    ),
    (
        "ogre_paine7",
        MonsterFrameLine {
            frame: 103,
            next: "ogre_paine8",
            operations: &[],
        },
    ),
    (
        "ogre_paine8",
        MonsterFrameLine {
            frame: 104,
            next: "ogre_paine9",
            operations: &[],
        },
    ),
    (
        "ogre_paine9",
        MonsterFrameLine {
            frame: 105,
            next: "ogre_paine10",
            operations: &[],
        },
    ),
    (
        "ogre_paine10",
        MonsterFrameLine {
            frame: 106,
            next: "ogre_paine11",
            operations: &[],
        },
    ),
    (
        "ogre_paine11",
        MonsterFrameLine {
            frame: 107,
            next: "ogre_paine12",
            operations: &[],
        },
    ),
    (
        "ogre_paine12",
        MonsterFrameLine {
            frame: 108,
            next: "ogre_paine13",
            operations: &[],
        },
    ),
    (
        "ogre_paine13",
        MonsterFrameLine {
            frame: 109,
            next: "ogre_paine14",
            operations: &[],
        },
    ),
    (
        "ogre_paine14",
        MonsterFrameLine {
            frame: 110,
            next: "ogre_paine15",
            operations: &[],
        },
    ),
    (
        "ogre_paine15",
        MonsterFrameLine {
            frame: 111,
            next: "ogre_run1",
            operations: &[],
        },
    ),
    (
        "ogre_die1",
        MonsterFrameLine {
            frame: 112,
            next: "ogre_die2",
            operations: &[],
        },
    ),
    (
        "ogre_die2",
        MonsterFrameLine {
            frame: 113,
            next: "ogre_die3",
            operations: &[],
        },
    ),
    (
        "ogre_die3",
        MonsterFrameLine {
            frame: 114,
            next: "ogre_die4",
            operations: &[MonsterOp::Solid, MonsterOp::Action("ogre_die3")],
        },
    ),
    (
        "ogre_die4",
        MonsterFrameLine {
            frame: 115,
            next: "ogre_die5",
            operations: &[],
        },
    ),
    (
        "ogre_die5",
        MonsterFrameLine {
            frame: 116,
            next: "ogre_die6",
            operations: &[],
        },
    ),
    (
        "ogre_die6",
        MonsterFrameLine {
            frame: 117,
            next: "ogre_die7",
            operations: &[],
        },
    ),
    (
        "ogre_die7",
        MonsterFrameLine {
            frame: 118,
            next: "ogre_die8",
            operations: &[],
        },
    ),
    (
        "ogre_die8",
        MonsterFrameLine {
            frame: 119,
            next: "ogre_die9",
            operations: &[],
        },
    ),
    (
        "ogre_die9",
        MonsterFrameLine {
            frame: 120,
            next: "ogre_die10",
            operations: &[],
        },
    ),
    (
        "ogre_die10",
        MonsterFrameLine {
            frame: 121,
            next: "ogre_die11",
            operations: &[],
        },
    ),
    (
        "ogre_die11",
        MonsterFrameLine {
            frame: 122,
            next: "ogre_die12",
            operations: &[],
        },
    ),
    (
        "ogre_die12",
        MonsterFrameLine {
            frame: 123,
            next: "ogre_die13",
            operations: &[],
        },
    ),
    (
        "ogre_die13",
        MonsterFrameLine {
            frame: 124,
            next: "ogre_die14",
            operations: &[],
        },
    ),
    (
        "ogre_die14",
        MonsterFrameLine {
            frame: 125,
            next: "ogre_die14",
            operations: &[],
        },
    ),
    (
        "ogre_bdie1",
        MonsterFrameLine {
            frame: 126,
            next: "ogre_bdie2",
            operations: &[],
        },
    ),
    (
        "ogre_bdie2",
        MonsterFrameLine {
            frame: 127,
            next: "ogre_bdie3",
            operations: &[MonsterOp::Ai {
                mode: "forward",
                distance: 5,
            }],
        },
    ),
    (
        "ogre_bdie3",
        MonsterFrameLine {
            frame: 128,
            next: "ogre_bdie4",
            operations: &[MonsterOp::Solid, MonsterOp::Action("ogre_bdie3")],
        },
    ),
    (
        "ogre_bdie4",
        MonsterFrameLine {
            frame: 129,
            next: "ogre_bdie5",
            operations: &[MonsterOp::Ai {
                mode: "forward",
                distance: 1,
            }],
        },
    ),
    (
        "ogre_bdie5",
        MonsterFrameLine {
            frame: 130,
            next: "ogre_bdie6",
            operations: &[MonsterOp::Ai {
                mode: "forward",
                distance: 3,
            }],
        },
    ),
    (
        "ogre_bdie6",
        MonsterFrameLine {
            frame: 131,
            next: "ogre_bdie7",
            operations: &[MonsterOp::Ai {
                mode: "forward",
                distance: 7,
            }],
        },
    ),
    (
        "ogre_bdie7",
        MonsterFrameLine {
            frame: 132,
            next: "ogre_bdie8",
            operations: &[MonsterOp::Ai {
                mode: "forward",
                distance: 25,
            }],
        },
    ),
    (
        "ogre_bdie8",
        MonsterFrameLine {
            frame: 133,
            next: "ogre_bdie9",
            operations: &[],
        },
    ),
    (
        "ogre_bdie9",
        MonsterFrameLine {
            frame: 134,
            next: "ogre_bdie10",
            operations: &[],
        },
    ),
    (
        "ogre_bdie10",
        MonsterFrameLine {
            frame: 135,
            next: "ogre_bdie10",
            operations: &[],
        },
    ),
    (
        "demon1_stand1",
        MonsterFrameLine {
            frame: 0,
            next: "demon1_stand2",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "demon1_stand2",
        MonsterFrameLine {
            frame: 1,
            next: "demon1_stand3",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "demon1_stand3",
        MonsterFrameLine {
            frame: 2,
            next: "demon1_stand4",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "demon1_stand4",
        MonsterFrameLine {
            frame: 3,
            next: "demon1_stand5",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "demon1_stand5",
        MonsterFrameLine {
            frame: 4,
            next: "demon1_stand6",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "demon1_stand6",
        MonsterFrameLine {
            frame: 5,
            next: "demon1_stand7",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "demon1_stand7",
        MonsterFrameLine {
            frame: 6,
            next: "demon1_stand8",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "demon1_stand8",
        MonsterFrameLine {
            frame: 7,
            next: "demon1_stand9",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "demon1_stand9",
        MonsterFrameLine {
            frame: 8,
            next: "demon1_stand10",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "demon1_stand10",
        MonsterFrameLine {
            frame: 9,
            next: "demon1_stand11",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "demon1_stand11",
        MonsterFrameLine {
            frame: 10,
            next: "demon1_stand12",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "demon1_stand12",
        MonsterFrameLine {
            frame: 11,
            next: "demon1_stand13",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "demon1_stand13",
        MonsterFrameLine {
            frame: 12,
            next: "demon1_stand1",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "demon1_walk1",
        MonsterFrameLine {
            frame: 13,
            next: "demon1_walk2",
            operations: &[
                MonsterOp::Sound {
                    path: "demon/idle1.wav",
                    channel: "voice",
                    attenuation: 2,
                    comparison: "less",
                    chance: 0.2,
                },
                MonsterOp::Ai {
                    mode: "walk",
                    distance: 8,
                },
            ],
        },
    ),
    (
        "demon1_walk2",
        MonsterFrameLine {
            frame: 14,
            next: "demon1_walk3",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 6,
            }],
        },
    ),
    (
        "demon1_walk3",
        MonsterFrameLine {
            frame: 15,
            next: "demon1_walk4",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 6,
            }],
        },
    ),
    (
        "demon1_walk4",
        MonsterFrameLine {
            frame: 16,
            next: "demon1_walk5",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 7,
            }],
        },
    ),
    (
        "demon1_walk5",
        MonsterFrameLine {
            frame: 17,
            next: "demon1_walk6",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 4,
            }],
        },
    ),
    (
        "demon1_walk6",
        MonsterFrameLine {
            frame: 18,
            next: "demon1_walk7",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 6,
            }],
        },
    ),
    (
        "demon1_walk7",
        MonsterFrameLine {
            frame: 19,
            next: "demon1_walk8",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 10,
            }],
        },
    ),
    (
        "demon1_walk8",
        MonsterFrameLine {
            frame: 20,
            next: "demon1_walk1",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 10,
            }],
        },
    ),
    (
        "demon1_run1",
        MonsterFrameLine {
            frame: 21,
            next: "demon1_run2",
            operations: &[
                MonsterOp::Sound {
                    path: "demon/idle1.wav",
                    channel: "voice",
                    attenuation: 2,
                    comparison: "less",
                    chance: 0.2,
                },
                MonsterOp::Ai {
                    mode: "run",
                    distance: 20,
                },
            ],
        },
    ),
    (
        "demon1_run2",
        MonsterFrameLine {
            frame: 22,
            next: "demon1_run3",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 15,
            }],
        },
    ),
    (
        "demon1_run3",
        MonsterFrameLine {
            frame: 23,
            next: "demon1_run4",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 36,
            }],
        },
    ),
    (
        "demon1_run4",
        MonsterFrameLine {
            frame: 24,
            next: "demon1_run5",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 20,
            }],
        },
    ),
    (
        "demon1_run5",
        MonsterFrameLine {
            frame: 25,
            next: "demon1_run6",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 15,
            }],
        },
    ),
    (
        "demon1_run6",
        MonsterFrameLine {
            frame: 26,
            next: "demon1_run1",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 36,
            }],
        },
    ),
    (
        "demon1_jump1",
        MonsterFrameLine {
            frame: 27,
            next: "demon1_jump2",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "demon1_jump2",
        MonsterFrameLine {
            frame: 28,
            next: "demon1_jump3",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "demon1_jump3",
        MonsterFrameLine {
            frame: 29,
            next: "demon1_jump4",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "demon1_jump4",
        MonsterFrameLine {
            frame: 30,
            next: "demon1_jump5",
            operations: &[
                MonsterOp::Ai {
                    mode: "face",
                    distance: 0,
                },
                MonsterOp::Action("demon1_jump4"),
            ],
        },
    ),
    (
        "demon1_jump5",
        MonsterFrameLine {
            frame: 31,
            next: "demon1_jump6",
            operations: &[],
        },
    ),
    (
        "demon1_jump6",
        MonsterFrameLine {
            frame: 32,
            next: "demon1_jump7",
            operations: &[],
        },
    ),
    (
        "demon1_jump7",
        MonsterFrameLine {
            frame: 33,
            next: "demon1_jump8",
            operations: &[],
        },
    ),
    (
        "demon1_jump8",
        MonsterFrameLine {
            frame: 34,
            next: "demon1_jump9",
            operations: &[],
        },
    ),
    (
        "demon1_jump9",
        MonsterFrameLine {
            frame: 35,
            next: "demon1_jump10",
            operations: &[],
        },
    ),
    (
        "demon1_jump10",
        MonsterFrameLine {
            frame: 36,
            next: "demon1_jump1",
            operations: &[MonsterOp::Action("demon1_jump10")],
        },
    ),
    (
        "demon1_jump11",
        MonsterFrameLine {
            frame: 37,
            next: "demon1_jump12",
            operations: &[],
        },
    ),
    (
        "demon1_jump12",
        MonsterFrameLine {
            frame: 38,
            next: "demon1_run1",
            operations: &[],
        },
    ),
    (
        "demon1_atta1",
        MonsterFrameLine {
            frame: 54,
            next: "demon1_atta2",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 4,
            }],
        },
    ),
    (
        "demon1_atta2",
        MonsterFrameLine {
            frame: 55,
            next: "demon1_atta3",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 0,
            }],
        },
    ),
    (
        "demon1_atta3",
        MonsterFrameLine {
            frame: 56,
            next: "demon1_atta4",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 0,
            }],
        },
    ),
    (
        "demon1_atta4",
        MonsterFrameLine {
            frame: 57,
            next: "demon1_atta5",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 1,
            }],
        },
    ),
    (
        "demon1_atta5",
        MonsterFrameLine {
            frame: 58,
            next: "demon1_atta6",
            operations: &[
                MonsterOp::Ai {
                    mode: "charge",
                    distance: 2,
                },
                MonsterOp::Action("demon1_atta5"),
            ],
        },
    ),
    (
        "demon1_atta6",
        MonsterFrameLine {
            frame: 59,
            next: "demon1_atta7",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 1,
            }],
        },
    ),
    (
        "demon1_atta7",
        MonsterFrameLine {
            frame: 60,
            next: "demon1_atta8",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 6,
            }],
        },
    ),
    (
        "demon1_atta8",
        MonsterFrameLine {
            frame: 61,
            next: "demon1_atta9",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 8,
            }],
        },
    ),
    (
        "demon1_atta9",
        MonsterFrameLine {
            frame: 62,
            next: "demon1_atta10",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 4,
            }],
        },
    ),
    (
        "demon1_atta10",
        MonsterFrameLine {
            frame: 63,
            next: "demon1_atta11",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 2,
            }],
        },
    ),
    (
        "demon1_atta11",
        MonsterFrameLine {
            frame: 64,
            next: "demon1_atta12",
            operations: &[MonsterOp::Action("demon1_atta11")],
        },
    ),
    (
        "demon1_atta12",
        MonsterFrameLine {
            frame: 65,
            next: "demon1_atta13",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 5,
            }],
        },
    ),
    (
        "demon1_atta13",
        MonsterFrameLine {
            frame: 66,
            next: "demon1_atta14",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 8,
            }],
        },
    ),
    (
        "demon1_atta14",
        MonsterFrameLine {
            frame: 67,
            next: "demon1_atta15",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 4,
            }],
        },
    ),
    (
        "demon1_atta15",
        MonsterFrameLine {
            frame: 68,
            next: "demon1_run1",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 4,
            }],
        },
    ),
    (
        "demon1_pain1",
        MonsterFrameLine {
            frame: 39,
            next: "demon1_pain2",
            operations: &[],
        },
    ),
    (
        "demon1_pain2",
        MonsterFrameLine {
            frame: 40,
            next: "demon1_pain3",
            operations: &[],
        },
    ),
    (
        "demon1_pain3",
        MonsterFrameLine {
            frame: 41,
            next: "demon1_pain4",
            operations: &[],
        },
    ),
    (
        "demon1_pain4",
        MonsterFrameLine {
            frame: 42,
            next: "demon1_pain5",
            operations: &[],
        },
    ),
    (
        "demon1_pain5",
        MonsterFrameLine {
            frame: 43,
            next: "demon1_pain6",
            operations: &[],
        },
    ),
    (
        "demon1_pain6",
        MonsterFrameLine {
            frame: 44,
            next: "demon1_run1",
            operations: &[],
        },
    ),
    (
        "demon1_die1",
        MonsterFrameLine {
            frame: 45,
            next: "demon1_die2",
            operations: &[MonsterOp::Sound {
                path: "demon/ddeath.wav",
                channel: "voice",
                attenuation: 1,
                comparison: "less",
                chance: -1.0,
            }],
        },
    ),
    (
        "demon1_die2",
        MonsterFrameLine {
            frame: 46,
            next: "demon1_die3",
            operations: &[],
        },
    ),
    (
        "demon1_die3",
        MonsterFrameLine {
            frame: 47,
            next: "demon1_die4",
            operations: &[],
        },
    ),
    (
        "demon1_die4",
        MonsterFrameLine {
            frame: 48,
            next: "demon1_die5",
            operations: &[],
        },
    ),
    (
        "demon1_die5",
        MonsterFrameLine {
            frame: 49,
            next: "demon1_die6",
            operations: &[],
        },
    ),
    (
        "demon1_die6",
        MonsterFrameLine {
            frame: 50,
            next: "demon1_die7",
            operations: &[MonsterOp::Solid],
        },
    ),
    (
        "demon1_die7",
        MonsterFrameLine {
            frame: 51,
            next: "demon1_die8",
            operations: &[],
        },
    ),
    (
        "demon1_die8",
        MonsterFrameLine {
            frame: 52,
            next: "demon1_die9",
            operations: &[],
        },
    ),
    (
        "demon1_die9",
        MonsterFrameLine {
            frame: 53,
            next: "demon1_die9",
            operations: &[],
        },
    ),
    (
        "sham_stand1",
        MonsterFrameLine {
            frame: 0,
            next: "sham_stand2",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "sham_stand2",
        MonsterFrameLine {
            frame: 1,
            next: "sham_stand3",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "sham_stand3",
        MonsterFrameLine {
            frame: 2,
            next: "sham_stand4",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "sham_stand4",
        MonsterFrameLine {
            frame: 3,
            next: "sham_stand5",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "sham_stand5",
        MonsterFrameLine {
            frame: 4,
            next: "sham_stand6",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "sham_stand6",
        MonsterFrameLine {
            frame: 5,
            next: "sham_stand7",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "sham_stand7",
        MonsterFrameLine {
            frame: 6,
            next: "sham_stand8",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "sham_stand8",
        MonsterFrameLine {
            frame: 7,
            next: "sham_stand9",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "sham_stand9",
        MonsterFrameLine {
            frame: 8,
            next: "sham_stand10",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "sham_stand10",
        MonsterFrameLine {
            frame: 9,
            next: "sham_stand11",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "sham_stand11",
        MonsterFrameLine {
            frame: 10,
            next: "sham_stand12",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "sham_stand12",
        MonsterFrameLine {
            frame: 11,
            next: "sham_stand13",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "sham_stand13",
        MonsterFrameLine {
            frame: 12,
            next: "sham_stand14",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "sham_stand14",
        MonsterFrameLine {
            frame: 13,
            next: "sham_stand15",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "sham_stand15",
        MonsterFrameLine {
            frame: 14,
            next: "sham_stand16",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "sham_stand16",
        MonsterFrameLine {
            frame: 15,
            next: "sham_stand17",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "sham_stand17",
        MonsterFrameLine {
            frame: 16,
            next: "sham_stand1",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "sham_walk1",
        MonsterFrameLine {
            frame: 17,
            next: "sham_walk2",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 10,
            }],
        },
    ),
    (
        "sham_walk2",
        MonsterFrameLine {
            frame: 18,
            next: "sham_walk3",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 9,
            }],
        },
    ),
    (
        "sham_walk3",
        MonsterFrameLine {
            frame: 19,
            next: "sham_walk4",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 9,
            }],
        },
    ),
    (
        "sham_walk4",
        MonsterFrameLine {
            frame: 20,
            next: "sham_walk5",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 5,
            }],
        },
    ),
    (
        "sham_walk5",
        MonsterFrameLine {
            frame: 21,
            next: "sham_walk6",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 6,
            }],
        },
    ),
    (
        "sham_walk6",
        MonsterFrameLine {
            frame: 22,
            next: "sham_walk7",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 12,
            }],
        },
    ),
    (
        "sham_walk7",
        MonsterFrameLine {
            frame: 23,
            next: "sham_walk8",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 8,
            }],
        },
    ),
    (
        "sham_walk8",
        MonsterFrameLine {
            frame: 24,
            next: "sham_walk9",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 3,
            }],
        },
    ),
    (
        "sham_walk9",
        MonsterFrameLine {
            frame: 25,
            next: "sham_walk10",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 13,
            }],
        },
    ),
    (
        "sham_walk10",
        MonsterFrameLine {
            frame: 26,
            next: "sham_walk11",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 9,
            }],
        },
    ),
    (
        "sham_walk11",
        MonsterFrameLine {
            frame: 27,
            next: "sham_walk12",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 7,
            }],
        },
    ),
    (
        "sham_walk12",
        MonsterFrameLine {
            frame: 28,
            next: "sham_walk1",
            operations: &[
                MonsterOp::Ai {
                    mode: "walk",
                    distance: 7,
                },
                MonsterOp::Sound {
                    path: "shambler/sidle.wav",
                    channel: "voice",
                    attenuation: 2,
                    comparison: "greater",
                    chance: 0.8,
                },
            ],
        },
    ),
    (
        "sham_run1",
        MonsterFrameLine {
            frame: 29,
            next: "sham_run2",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 20,
            }],
        },
    ),
    (
        "sham_run2",
        MonsterFrameLine {
            frame: 30,
            next: "sham_run3",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 24,
            }],
        },
    ),
    (
        "sham_run3",
        MonsterFrameLine {
            frame: 31,
            next: "sham_run4",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 20,
            }],
        },
    ),
    (
        "sham_run4",
        MonsterFrameLine {
            frame: 32,
            next: "sham_run5",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 20,
            }],
        },
    ),
    (
        "sham_run5",
        MonsterFrameLine {
            frame: 33,
            next: "sham_run6",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 24,
            }],
        },
    ),
    (
        "sham_run6",
        MonsterFrameLine {
            frame: 34,
            next: "sham_run1",
            operations: &[
                MonsterOp::Ai {
                    mode: "run",
                    distance: 20,
                },
                MonsterOp::Sound {
                    path: "shambler/sidle.wav",
                    channel: "voice",
                    attenuation: 2,
                    comparison: "greater",
                    chance: 0.8,
                },
            ],
        },
    ),
    (
        "sham_smash1",
        MonsterFrameLine {
            frame: 35,
            next: "sham_smash2",
            operations: &[
                MonsterOp::Sound {
                    path: "shambler/melee1.wav",
                    channel: "voice",
                    attenuation: 1,
                    comparison: "less",
                    chance: -1.0,
                },
                MonsterOp::Ai {
                    mode: "charge",
                    distance: 2,
                },
            ],
        },
    ),
    (
        "sham_smash2",
        MonsterFrameLine {
            frame: 36,
            next: "sham_smash3",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 6,
            }],
        },
    ),
    (
        "sham_smash3",
        MonsterFrameLine {
            frame: 37,
            next: "sham_smash4",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 6,
            }],
        },
    ),
    (
        "sham_smash4",
        MonsterFrameLine {
            frame: 38,
            next: "sham_smash5",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 5,
            }],
        },
    ),
    (
        "sham_smash5",
        MonsterFrameLine {
            frame: 39,
            next: "sham_smash6",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 4,
            }],
        },
    ),
    (
        "sham_smash6",
        MonsterFrameLine {
            frame: 40,
            next: "sham_smash7",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 1,
            }],
        },
    ),
    (
        "sham_smash7",
        MonsterFrameLine {
            frame: 41,
            next: "sham_smash8",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 0,
            }],
        },
    ),
    (
        "sham_smash8",
        MonsterFrameLine {
            frame: 42,
            next: "sham_smash9",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 0,
            }],
        },
    ),
    (
        "sham_smash9",
        MonsterFrameLine {
            frame: 43,
            next: "sham_smash10",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 0,
            }],
        },
    ),
    (
        "sham_smash10",
        MonsterFrameLine {
            frame: 44,
            next: "sham_smash11",
            operations: &[MonsterOp::Action("sham_smash10")],
        },
    ),
    (
        "sham_smash11",
        MonsterFrameLine {
            frame: 45,
            next: "sham_smash12",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 5,
            }],
        },
    ),
    (
        "sham_smash12",
        MonsterFrameLine {
            frame: 46,
            next: "sham_run1",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 4,
            }],
        },
    ),
    (
        "sham_swingl1",
        MonsterFrameLine {
            frame: 56,
            next: "sham_swingl2",
            operations: &[
                MonsterOp::Sound {
                    path: "shambler/melee2.wav",
                    channel: "voice",
                    attenuation: 1,
                    comparison: "less",
                    chance: -1.0,
                },
                MonsterOp::Ai {
                    mode: "charge",
                    distance: 5,
                },
            ],
        },
    ),
    (
        "sham_swingl2",
        MonsterFrameLine {
            frame: 57,
            next: "sham_swingl3",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 3,
            }],
        },
    ),
    (
        "sham_swingl3",
        MonsterFrameLine {
            frame: 58,
            next: "sham_swingl4",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 7,
            }],
        },
    ),
    (
        "sham_swingl4",
        MonsterFrameLine {
            frame: 59,
            next: "sham_swingl5",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 3,
            }],
        },
    ),
    (
        "sham_swingl5",
        MonsterFrameLine {
            frame: 60,
            next: "sham_swingl6",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 7,
            }],
        },
    ),
    (
        "sham_swingl6",
        MonsterFrameLine {
            frame: 61,
            next: "sham_swingl7",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 9,
            }],
        },
    ),
    (
        "sham_swingl7",
        MonsterFrameLine {
            frame: 62,
            next: "sham_swingl8",
            operations: &[
                MonsterOp::Ai {
                    mode: "charge",
                    distance: 5,
                },
                MonsterOp::Action("sham_swingl7"),
            ],
        },
    ),
    (
        "sham_swingl8",
        MonsterFrameLine {
            frame: 63,
            next: "sham_swingl9",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 4,
            }],
        },
    ),
    (
        "sham_swingl9",
        MonsterFrameLine {
            frame: 64,
            next: "sham_run1",
            operations: &[
                MonsterOp::Ai {
                    mode: "charge",
                    distance: 8,
                },
                MonsterOp::Action("sham_swingl9"),
            ],
        },
    ),
    (
        "sham_swingr1",
        MonsterFrameLine {
            frame: 47,
            next: "sham_swingr2",
            operations: &[
                MonsterOp::Sound {
                    path: "shambler/melee1.wav",
                    channel: "voice",
                    attenuation: 1,
                    comparison: "less",
                    chance: -1.0,
                },
                MonsterOp::Ai {
                    mode: "charge",
                    distance: 1,
                },
            ],
        },
    ),
    (
        "sham_swingr2",
        MonsterFrameLine {
            frame: 48,
            next: "sham_swingr3",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 8,
            }],
        },
    ),
    (
        "sham_swingr3",
        MonsterFrameLine {
            frame: 49,
            next: "sham_swingr4",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 14,
            }],
        },
    ),
    (
        "sham_swingr4",
        MonsterFrameLine {
            frame: 50,
            next: "sham_swingr5",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 7,
            }],
        },
    ),
    (
        "sham_swingr5",
        MonsterFrameLine {
            frame: 51,
            next: "sham_swingr6",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 3,
            }],
        },
    ),
    (
        "sham_swingr6",
        MonsterFrameLine {
            frame: 52,
            next: "sham_swingr7",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 6,
            }],
        },
    ),
    (
        "sham_swingr7",
        MonsterFrameLine {
            frame: 53,
            next: "sham_swingr8",
            operations: &[
                MonsterOp::Ai {
                    mode: "charge",
                    distance: 6,
                },
                MonsterOp::Action("sham_swingr7"),
            ],
        },
    ),
    (
        "sham_swingr8",
        MonsterFrameLine {
            frame: 54,
            next: "sham_swingr9",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 3,
            }],
        },
    ),
    (
        "sham_swingr9",
        MonsterFrameLine {
            frame: 55,
            next: "sham_run1",
            operations: &[
                MonsterOp::Ai {
                    mode: "charge",
                    distance: 1,
                },
                MonsterOp::Ai {
                    mode: "charge",
                    distance: 10,
                },
                MonsterOp::Action("sham_swingr9"),
            ],
        },
    ),
    (
        "sham_magic1",
        MonsterFrameLine {
            frame: 65,
            next: "sham_magic2",
            operations: &[
                MonsterOp::Ai {
                    mode: "face",
                    distance: 0,
                },
                MonsterOp::Sound {
                    path: "shambler/sattck1.wav",
                    channel: "weapon",
                    attenuation: 1,
                    comparison: "less",
                    chance: -1.0,
                },
            ],
        },
    ),
    (
        "sham_magic2",
        MonsterFrameLine {
            frame: 66,
            next: "sham_magic3",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "sham_magic3",
        MonsterFrameLine {
            frame: 67,
            next: "sham_magic4",
            operations: &[
                MonsterOp::Ai {
                    mode: "face",
                    distance: 0,
                },
                MonsterOp::Action("sham_magic3"),
            ],
        },
    ),
    (
        "sham_magic4",
        MonsterFrameLine {
            frame: 68,
            next: "sham_magic5",
            operations: &[MonsterOp::Action("sham_magic4")],
        },
    ),
    (
        "sham_magic5",
        MonsterFrameLine {
            frame: 69,
            next: "sham_magic6",
            operations: &[MonsterOp::Action("sham_magic5")],
        },
    ),
    (
        "sham_magic6",
        MonsterFrameLine {
            frame: 70,
            next: "sham_magic9",
            operations: &[MonsterOp::Action("sham_magic6")],
        },
    ),
    (
        "sham_magic9",
        MonsterFrameLine {
            frame: 73,
            next: "sham_magic10",
            operations: &[MonsterOp::Action("sham_magic9")],
        },
    ),
    (
        "sham_magic10",
        MonsterFrameLine {
            frame: 74,
            next: "sham_magic11",
            operations: &[MonsterOp::Action("sham_magic10")],
        },
    ),
    (
        "sham_magic11",
        MonsterFrameLine {
            frame: 75,
            next: "sham_magic12",
            operations: &[],
        },
    ),
    (
        "sham_magic12",
        MonsterFrameLine {
            frame: 76,
            next: "sham_run1",
            operations: &[],
        },
    ),
    (
        "sham_pain1",
        MonsterFrameLine {
            frame: 77,
            next: "sham_pain2",
            operations: &[],
        },
    ),
    (
        "sham_pain2",
        MonsterFrameLine {
            frame: 78,
            next: "sham_pain3",
            operations: &[],
        },
    ),
    (
        "sham_pain3",
        MonsterFrameLine {
            frame: 79,
            next: "sham_pain4",
            operations: &[],
        },
    ),
    (
        "sham_pain4",
        MonsterFrameLine {
            frame: 80,
            next: "sham_pain5",
            operations: &[],
        },
    ),
    (
        "sham_pain5",
        MonsterFrameLine {
            frame: 81,
            next: "sham_pain6",
            operations: &[],
        },
    ),
    (
        "sham_pain6",
        MonsterFrameLine {
            frame: 82,
            next: "sham_run1",
            operations: &[],
        },
    ),
    (
        "sham_death1",
        MonsterFrameLine {
            frame: 83,
            next: "sham_death2",
            operations: &[],
        },
    ),
    (
        "sham_death2",
        MonsterFrameLine {
            frame: 84,
            next: "sham_death3",
            operations: &[],
        },
    ),
    (
        "sham_death3",
        MonsterFrameLine {
            frame: 85,
            next: "sham_death4",
            operations: &[MonsterOp::Solid],
        },
    ),
    (
        "sham_death4",
        MonsterFrameLine {
            frame: 86,
            next: "sham_death5",
            operations: &[],
        },
    ),
    (
        "sham_death5",
        MonsterFrameLine {
            frame: 87,
            next: "sham_death6",
            operations: &[],
        },
    ),
    (
        "sham_death6",
        MonsterFrameLine {
            frame: 88,
            next: "sham_death7",
            operations: &[],
        },
    ),
    (
        "sham_death7",
        MonsterFrameLine {
            frame: 89,
            next: "sham_death8",
            operations: &[],
        },
    ),
    (
        "sham_death8",
        MonsterFrameLine {
            frame: 90,
            next: "sham_death9",
            operations: &[],
        },
    ),
    (
        "sham_death9",
        MonsterFrameLine {
            frame: 91,
            next: "sham_death10",
            operations: &[],
        },
    ),
    (
        "sham_death10",
        MonsterFrameLine {
            frame: 92,
            next: "sham_death11",
            operations: &[],
        },
    ),
    (
        "sham_death11",
        MonsterFrameLine {
            frame: 93,
            next: "sham_death11",
            operations: &[],
        },
    ),
    (
        "knight_stand1",
        MonsterFrameLine {
            frame: 0,
            next: "knight_stand2",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "knight_stand2",
        MonsterFrameLine {
            frame: 1,
            next: "knight_stand3",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "knight_stand3",
        MonsterFrameLine {
            frame: 2,
            next: "knight_stand4",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "knight_stand4",
        MonsterFrameLine {
            frame: 3,
            next: "knight_stand5",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "knight_stand5",
        MonsterFrameLine {
            frame: 4,
            next: "knight_stand6",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "knight_stand6",
        MonsterFrameLine {
            frame: 5,
            next: "knight_stand7",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "knight_stand7",
        MonsterFrameLine {
            frame: 6,
            next: "knight_stand8",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "knight_stand8",
        MonsterFrameLine {
            frame: 7,
            next: "knight_stand9",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "knight_stand9",
        MonsterFrameLine {
            frame: 8,
            next: "knight_stand1",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "knight_walk1",
        MonsterFrameLine {
            frame: 53,
            next: "knight_walk2",
            operations: &[
                MonsterOp::Sound {
                    path: "knight/idle.wav",
                    channel: "voice",
                    attenuation: 2,
                    comparison: "less",
                    chance: 0.2,
                },
                MonsterOp::Ai {
                    mode: "walk",
                    distance: 3,
                },
            ],
        },
    ),
    (
        "knight_walk2",
        MonsterFrameLine {
            frame: 54,
            next: "knight_walk3",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 2,
            }],
        },
    ),
    (
        "knight_walk3",
        MonsterFrameLine {
            frame: 55,
            next: "knight_walk4",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 3,
            }],
        },
    ),
    (
        "knight_walk4",
        MonsterFrameLine {
            frame: 56,
            next: "knight_walk5",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 4,
            }],
        },
    ),
    (
        "knight_walk5",
        MonsterFrameLine {
            frame: 57,
            next: "knight_walk6",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 3,
            }],
        },
    ),
    (
        "knight_walk6",
        MonsterFrameLine {
            frame: 58,
            next: "knight_walk7",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 3,
            }],
        },
    ),
    (
        "knight_walk7",
        MonsterFrameLine {
            frame: 59,
            next: "knight_walk8",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 3,
            }],
        },
    ),
    (
        "knight_walk8",
        MonsterFrameLine {
            frame: 60,
            next: "knight_walk9",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 4,
            }],
        },
    ),
    (
        "knight_walk9",
        MonsterFrameLine {
            frame: 61,
            next: "knight_walk10",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 3,
            }],
        },
    ),
    (
        "knight_walk10",
        MonsterFrameLine {
            frame: 62,
            next: "knight_walk11",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 3,
            }],
        },
    ),
    (
        "knight_walk11",
        MonsterFrameLine {
            frame: 63,
            next: "knight_walk12",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 2,
            }],
        },
    ),
    (
        "knight_walk12",
        MonsterFrameLine {
            frame: 64,
            next: "knight_walk13",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 3,
            }],
        },
    ),
    (
        "knight_walk13",
        MonsterFrameLine {
            frame: 65,
            next: "knight_walk14",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 4,
            }],
        },
    ),
    (
        "knight_walk14",
        MonsterFrameLine {
            frame: 66,
            next: "knight_walk1",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 3,
            }],
        },
    ),
    (
        "knight_run1",
        MonsterFrameLine {
            frame: 9,
            next: "knight_run2",
            operations: &[
                MonsterOp::Sound {
                    path: "knight/idle.wav",
                    channel: "voice",
                    attenuation: 2,
                    comparison: "less",
                    chance: 0.2,
                },
                MonsterOp::Ai {
                    mode: "run",
                    distance: 16,
                },
            ],
        },
    ),
    (
        "knight_run2",
        MonsterFrameLine {
            frame: 10,
            next: "knight_run3",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 20,
            }],
        },
    ),
    (
        "knight_run3",
        MonsterFrameLine {
            frame: 11,
            next: "knight_run4",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 13,
            }],
        },
    ),
    (
        "knight_run4",
        MonsterFrameLine {
            frame: 12,
            next: "knight_run5",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 7,
            }],
        },
    ),
    (
        "knight_run5",
        MonsterFrameLine {
            frame: 13,
            next: "knight_run6",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 16,
            }],
        },
    ),
    (
        "knight_run6",
        MonsterFrameLine {
            frame: 14,
            next: "knight_run7",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 20,
            }],
        },
    ),
    (
        "knight_run7",
        MonsterFrameLine {
            frame: 15,
            next: "knight_run8",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 14,
            }],
        },
    ),
    (
        "knight_run8",
        MonsterFrameLine {
            frame: 16,
            next: "knight_run1",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 6,
            }],
        },
    ),
    (
        "knight_runatk1",
        MonsterFrameLine {
            frame: 17,
            next: "knight_runatk2",
            operations: &[MonsterOp::Action("knight_runatk1")],
        },
    ),
    (
        "knight_runatk2",
        MonsterFrameLine {
            frame: 18,
            next: "knight_runatk3",
            operations: &[MonsterOp::Ai {
                mode: "charge_side",
                distance: 0,
            }],
        },
    ),
    (
        "knight_runatk3",
        MonsterFrameLine {
            frame: 19,
            next: "knight_runatk4",
            operations: &[MonsterOp::Ai {
                mode: "charge_side",
                distance: 0,
            }],
        },
    ),
    (
        "knight_runatk4",
        MonsterFrameLine {
            frame: 20,
            next: "knight_runatk5",
            operations: &[MonsterOp::Ai {
                mode: "charge_side",
                distance: 0,
            }],
        },
    ),
    (
        "knight_runatk5",
        MonsterFrameLine {
            frame: 21,
            next: "knight_runatk6",
            operations: &[MonsterOp::Ai {
                mode: "melee_side",
                distance: 0,
            }],
        },
    ),
    (
        "knight_runatk6",
        MonsterFrameLine {
            frame: 22,
            next: "knight_runatk7",
            operations: &[MonsterOp::Ai {
                mode: "melee_side",
                distance: 0,
            }],
        },
    ),
    (
        "knight_runatk7",
        MonsterFrameLine {
            frame: 23,
            next: "knight_runatk8",
            operations: &[MonsterOp::Ai {
                mode: "melee_side",
                distance: 0,
            }],
        },
    ),
    (
        "knight_runatk8",
        MonsterFrameLine {
            frame: 24,
            next: "knight_runatk9",
            operations: &[MonsterOp::Ai {
                mode: "melee_side",
                distance: 0,
            }],
        },
    ),
    (
        "knight_runatk9",
        MonsterFrameLine {
            frame: 25,
            next: "knight_runatk10",
            operations: &[MonsterOp::Ai {
                mode: "melee_side",
                distance: 0,
            }],
        },
    ),
    (
        "knight_runatk10",
        MonsterFrameLine {
            frame: 26,
            next: "knight_runatk11",
            operations: &[MonsterOp::Ai {
                mode: "charge_side",
                distance: 0,
            }],
        },
    ),
    (
        "knight_runatk11",
        MonsterFrameLine {
            frame: 27,
            next: "knight_run1",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 10,
            }],
        },
    ),
    (
        "knight_atk1",
        MonsterFrameLine {
            frame: 42,
            next: "knight_atk2",
            operations: &[
                MonsterOp::Sound {
                    path: "knight/sword1.wav",
                    channel: "weapon",
                    attenuation: 1,
                    comparison: "less",
                    chance: -1.0,
                },
                MonsterOp::Ai {
                    mode: "charge",
                    distance: 0,
                },
            ],
        },
    ),
    (
        "knight_atk2",
        MonsterFrameLine {
            frame: 43,
            next: "knight_atk3",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 7,
            }],
        },
    ),
    (
        "knight_atk3",
        MonsterFrameLine {
            frame: 44,
            next: "knight_atk4",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 4,
            }],
        },
    ),
    (
        "knight_atk4",
        MonsterFrameLine {
            frame: 45,
            next: "knight_atk5",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 0,
            }],
        },
    ),
    (
        "knight_atk5",
        MonsterFrameLine {
            frame: 46,
            next: "knight_atk6",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 3,
            }],
        },
    ),
    (
        "knight_atk6",
        MonsterFrameLine {
            frame: 47,
            next: "knight_atk7",
            operations: &[
                MonsterOp::Ai {
                    mode: "charge",
                    distance: 4,
                },
                MonsterOp::Ai {
                    mode: "melee",
                    distance: 0,
                },
            ],
        },
    ),
    (
        "knight_atk7",
        MonsterFrameLine {
            frame: 48,
            next: "knight_atk8",
            operations: &[
                MonsterOp::Ai {
                    mode: "charge",
                    distance: 1,
                },
                MonsterOp::Ai {
                    mode: "melee",
                    distance: 0,
                },
            ],
        },
    ),
    (
        "knight_atk8",
        MonsterFrameLine {
            frame: 49,
            next: "knight_atk9",
            operations: &[
                MonsterOp::Ai {
                    mode: "charge",
                    distance: 3,
                },
                MonsterOp::Ai {
                    mode: "melee",
                    distance: 0,
                },
            ],
        },
    ),
    (
        "knight_atk9",
        MonsterFrameLine {
            frame: 50,
            next: "knight_atk10",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 1,
            }],
        },
    ),
    (
        "knight_atk10",
        MonsterFrameLine {
            frame: 51,
            next: "knight_run1",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 5,
            }],
        },
    ),
    (
        "knight_pain1",
        MonsterFrameLine {
            frame: 28,
            next: "knight_pain2",
            operations: &[],
        },
    ),
    (
        "knight_pain2",
        MonsterFrameLine {
            frame: 29,
            next: "knight_pain3",
            operations: &[],
        },
    ),
    (
        "knight_pain3",
        MonsterFrameLine {
            frame: 30,
            next: "knight_run1",
            operations: &[],
        },
    ),
    (
        "knight_painb1",
        MonsterFrameLine {
            frame: 31,
            next: "knight_painb2",
            operations: &[MonsterOp::Ai {
                mode: "painforward",
                distance: 0,
            }],
        },
    ),
    (
        "knight_painb2",
        MonsterFrameLine {
            frame: 32,
            next: "knight_painb3",
            operations: &[MonsterOp::Ai {
                mode: "painforward",
                distance: 3,
            }],
        },
    ),
    (
        "knight_painb3",
        MonsterFrameLine {
            frame: 33,
            next: "knight_painb4",
            operations: &[],
        },
    ),
    (
        "knight_painb4",
        MonsterFrameLine {
            frame: 34,
            next: "knight_painb5",
            operations: &[],
        },
    ),
    (
        "knight_painb5",
        MonsterFrameLine {
            frame: 35,
            next: "knight_painb6",
            operations: &[MonsterOp::Ai {
                mode: "painforward",
                distance: 2,
            }],
        },
    ),
    (
        "knight_painb6",
        MonsterFrameLine {
            frame: 36,
            next: "knight_painb7",
            operations: &[MonsterOp::Ai {
                mode: "painforward",
                distance: 4,
            }],
        },
    ),
    (
        "knight_painb7",
        MonsterFrameLine {
            frame: 37,
            next: "knight_painb8",
            operations: &[MonsterOp::Ai {
                mode: "painforward",
                distance: 2,
            }],
        },
    ),
    (
        "knight_painb8",
        MonsterFrameLine {
            frame: 38,
            next: "knight_painb9",
            operations: &[MonsterOp::Ai {
                mode: "painforward",
                distance: 5,
            }],
        },
    ),
    (
        "knight_painb9",
        MonsterFrameLine {
            frame: 39,
            next: "knight_painb10",
            operations: &[MonsterOp::Ai {
                mode: "painforward",
                distance: 5,
            }],
        },
    ),
    (
        "knight_painb10",
        MonsterFrameLine {
            frame: 40,
            next: "knight_painb11",
            operations: &[MonsterOp::Ai {
                mode: "painforward",
                distance: 0,
            }],
        },
    ),
    (
        "knight_painb11",
        MonsterFrameLine {
            frame: 41,
            next: "knight_run1",
            operations: &[],
        },
    ),
    (
        "knight_bow1",
        MonsterFrameLine {
            frame: 67,
            next: "knight_bow2",
            operations: &[MonsterOp::Ai {
                mode: "turn",
                distance: 0,
            }],
        },
    ),
    (
        "knight_bow2",
        MonsterFrameLine {
            frame: 68,
            next: "knight_bow3",
            operations: &[MonsterOp::Ai {
                mode: "turn",
                distance: 0,
            }],
        },
    ),
    (
        "knight_bow3",
        MonsterFrameLine {
            frame: 69,
            next: "knight_bow4",
            operations: &[MonsterOp::Ai {
                mode: "turn",
                distance: 0,
            }],
        },
    ),
    (
        "knight_bow4",
        MonsterFrameLine {
            frame: 70,
            next: "knight_bow5",
            operations: &[MonsterOp::Ai {
                mode: "turn",
                distance: 0,
            }],
        },
    ),
    (
        "knight_bow5",
        MonsterFrameLine {
            frame: 71,
            next: "knight_bow5",
            operations: &[MonsterOp::Ai {
                mode: "turn",
                distance: 0,
            }],
        },
    ),
    (
        "knight_bow6",
        MonsterFrameLine {
            frame: 70,
            next: "knight_bow7",
            operations: &[MonsterOp::Ai {
                mode: "turn",
                distance: 0,
            }],
        },
    ),
    (
        "knight_bow7",
        MonsterFrameLine {
            frame: 69,
            next: "knight_bow8",
            operations: &[MonsterOp::Ai {
                mode: "turn",
                distance: 0,
            }],
        },
    ),
    (
        "knight_bow8",
        MonsterFrameLine {
            frame: 68,
            next: "knight_bow9",
            operations: &[MonsterOp::Ai {
                mode: "turn",
                distance: 0,
            }],
        },
    ),
    (
        "knight_bow9",
        MonsterFrameLine {
            frame: 67,
            next: "knight_bow10",
            operations: &[MonsterOp::Ai {
                mode: "turn",
                distance: 0,
            }],
        },
    ),
    (
        "knight_bow10",
        MonsterFrameLine {
            frame: 53,
            next: "knight_walk1",
            operations: &[MonsterOp::Ai {
                mode: "turn",
                distance: 0,
            }],
        },
    ),
    (
        "knight_die1",
        MonsterFrameLine {
            frame: 76,
            next: "knight_die2",
            operations: &[],
        },
    ),
    (
        "knight_die2",
        MonsterFrameLine {
            frame: 77,
            next: "knight_die3",
            operations: &[],
        },
    ),
    (
        "knight_die3",
        MonsterFrameLine {
            frame: 78,
            next: "knight_die4",
            operations: &[MonsterOp::Solid],
        },
    ),
    (
        "knight_die4",
        MonsterFrameLine {
            frame: 79,
            next: "knight_die5",
            operations: &[],
        },
    ),
    (
        "knight_die5",
        MonsterFrameLine {
            frame: 80,
            next: "knight_die6",
            operations: &[],
        },
    ),
    (
        "knight_die6",
        MonsterFrameLine {
            frame: 81,
            next: "knight_die7",
            operations: &[],
        },
    ),
    (
        "knight_die7",
        MonsterFrameLine {
            frame: 82,
            next: "knight_die8",
            operations: &[],
        },
    ),
    (
        "knight_die8",
        MonsterFrameLine {
            frame: 83,
            next: "knight_die9",
            operations: &[],
        },
    ),
    (
        "knight_die9",
        MonsterFrameLine {
            frame: 84,
            next: "knight_die10",
            operations: &[],
        },
    ),
    (
        "knight_die10",
        MonsterFrameLine {
            frame: 85,
            next: "knight_die10",
            operations: &[],
        },
    ),
    (
        "knight_dieb1",
        MonsterFrameLine {
            frame: 86,
            next: "knight_dieb2",
            operations: &[],
        },
    ),
    (
        "knight_dieb2",
        MonsterFrameLine {
            frame: 87,
            next: "knight_dieb3",
            operations: &[],
        },
    ),
    (
        "knight_dieb3",
        MonsterFrameLine {
            frame: 88,
            next: "knight_dieb4",
            operations: &[MonsterOp::Solid],
        },
    ),
    (
        "knight_dieb4",
        MonsterFrameLine {
            frame: 89,
            next: "knight_dieb5",
            operations: &[],
        },
    ),
    (
        "knight_dieb5",
        MonsterFrameLine {
            frame: 90,
            next: "knight_dieb6",
            operations: &[],
        },
    ),
    (
        "knight_dieb6",
        MonsterFrameLine {
            frame: 91,
            next: "knight_dieb7",
            operations: &[],
        },
    ),
    (
        "knight_dieb7",
        MonsterFrameLine {
            frame: 92,
            next: "knight_dieb8",
            operations: &[],
        },
    ),
    (
        "knight_dieb8",
        MonsterFrameLine {
            frame: 93,
            next: "knight_dieb9",
            operations: &[],
        },
    ),
    (
        "knight_dieb9",
        MonsterFrameLine {
            frame: 94,
            next: "knight_dieb10",
            operations: &[],
        },
    ),
    (
        "knight_dieb10",
        MonsterFrameLine {
            frame: 95,
            next: "knight_dieb11",
            operations: &[],
        },
    ),
    (
        "knight_dieb11",
        MonsterFrameLine {
            frame: 96,
            next: "knight_dieb11",
            operations: &[],
        },
    ),
    (
        "army_stand1",
        MonsterFrameLine {
            frame: 0,
            next: "army_stand2",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "army_stand2",
        MonsterFrameLine {
            frame: 1,
            next: "army_stand3",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "army_stand3",
        MonsterFrameLine {
            frame: 2,
            next: "army_stand4",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "army_stand4",
        MonsterFrameLine {
            frame: 3,
            next: "army_stand5",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "army_stand5",
        MonsterFrameLine {
            frame: 4,
            next: "army_stand6",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "army_stand6",
        MonsterFrameLine {
            frame: 5,
            next: "army_stand7",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "army_stand7",
        MonsterFrameLine {
            frame: 6,
            next: "army_stand8",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "army_stand8",
        MonsterFrameLine {
            frame: 7,
            next: "army_stand1",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "army_walk1",
        MonsterFrameLine {
            frame: 90,
            next: "army_walk2",
            operations: &[
                MonsterOp::Sound {
                    path: "soldier/idle.wav",
                    channel: "voice",
                    attenuation: 2,
                    comparison: "less",
                    chance: 0.2,
                },
                MonsterOp::Ai {
                    mode: "walk",
                    distance: 1,
                },
            ],
        },
    ),
    (
        "army_walk2",
        MonsterFrameLine {
            frame: 91,
            next: "army_walk3",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 1,
            }],
        },
    ),
    (
        "army_walk3",
        MonsterFrameLine {
            frame: 92,
            next: "army_walk4",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 1,
            }],
        },
    ),
    (
        "army_walk4",
        MonsterFrameLine {
            frame: 93,
            next: "army_walk5",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 1,
            }],
        },
    ),
    (
        "army_walk5",
        MonsterFrameLine {
            frame: 94,
            next: "army_walk6",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 2,
            }],
        },
    ),
    (
        "army_walk6",
        MonsterFrameLine {
            frame: 95,
            next: "army_walk7",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 3,
            }],
        },
    ),
    (
        "army_walk7",
        MonsterFrameLine {
            frame: 96,
            next: "army_walk8",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 4,
            }],
        },
    ),
    (
        "army_walk8",
        MonsterFrameLine {
            frame: 97,
            next: "army_walk9",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 4,
            }],
        },
    ),
    (
        "army_walk9",
        MonsterFrameLine {
            frame: 98,
            next: "army_walk10",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 2,
            }],
        },
    ),
    (
        "army_walk10",
        MonsterFrameLine {
            frame: 99,
            next: "army_walk11",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 2,
            }],
        },
    ),
    (
        "army_walk11",
        MonsterFrameLine {
            frame: 100,
            next: "army_walk12",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 2,
            }],
        },
    ),
    (
        "army_walk12",
        MonsterFrameLine {
            frame: 101,
            next: "army_walk13",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 1,
            }],
        },
    ),
    (
        "army_walk13",
        MonsterFrameLine {
            frame: 102,
            next: "army_walk14",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 0,
            }],
        },
    ),
    (
        "army_walk14",
        MonsterFrameLine {
            frame: 103,
            next: "army_walk15",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 1,
            }],
        },
    ),
    (
        "army_walk15",
        MonsterFrameLine {
            frame: 104,
            next: "army_walk16",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 1,
            }],
        },
    ),
    (
        "army_walk16",
        MonsterFrameLine {
            frame: 105,
            next: "army_walk17",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 1,
            }],
        },
    ),
    (
        "army_walk17",
        MonsterFrameLine {
            frame: 106,
            next: "army_walk18",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 3,
            }],
        },
    ),
    (
        "army_walk18",
        MonsterFrameLine {
            frame: 107,
            next: "army_walk19",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 3,
            }],
        },
    ),
    (
        "army_walk19",
        MonsterFrameLine {
            frame: 108,
            next: "army_walk20",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 3,
            }],
        },
    ),
    (
        "army_walk20",
        MonsterFrameLine {
            frame: 109,
            next: "army_walk21",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 3,
            }],
        },
    ),
    (
        "army_walk21",
        MonsterFrameLine {
            frame: 110,
            next: "army_walk22",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 2,
            }],
        },
    ),
    (
        "army_walk22",
        MonsterFrameLine {
            frame: 111,
            next: "army_walk23",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 1,
            }],
        },
    ),
    (
        "army_walk23",
        MonsterFrameLine {
            frame: 112,
            next: "army_walk24",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 1,
            }],
        },
    ),
    (
        "army_walk24",
        MonsterFrameLine {
            frame: 113,
            next: "army_walk1",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 1,
            }],
        },
    ),
    (
        "army_run1",
        MonsterFrameLine {
            frame: 73,
            next: "army_run2",
            operations: &[
                MonsterOp::Sound {
                    path: "soldier/idle.wav",
                    channel: "voice",
                    attenuation: 2,
                    comparison: "less",
                    chance: 0.2,
                },
                MonsterOp::Ai {
                    mode: "run",
                    distance: 11,
                },
            ],
        },
    ),
    (
        "army_run2",
        MonsterFrameLine {
            frame: 74,
            next: "army_run3",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 15,
            }],
        },
    ),
    (
        "army_run3",
        MonsterFrameLine {
            frame: 75,
            next: "army_run4",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 10,
            }],
        },
    ),
    (
        "army_run4",
        MonsterFrameLine {
            frame: 76,
            next: "army_run5",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 10,
            }],
        },
    ),
    (
        "army_run5",
        MonsterFrameLine {
            frame: 77,
            next: "army_run6",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 8,
            }],
        },
    ),
    (
        "army_run6",
        MonsterFrameLine {
            frame: 78,
            next: "army_run7",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 15,
            }],
        },
    ),
    (
        "army_run7",
        MonsterFrameLine {
            frame: 79,
            next: "army_run8",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 10,
            }],
        },
    ),
    (
        "army_run8",
        MonsterFrameLine {
            frame: 80,
            next: "army_run1",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 8,
            }],
        },
    ),
    (
        "army_atk1",
        MonsterFrameLine {
            frame: 81,
            next: "army_atk2",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "army_atk2",
        MonsterFrameLine {
            frame: 82,
            next: "army_atk3",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "army_atk3",
        MonsterFrameLine {
            frame: 83,
            next: "army_atk4",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "army_atk4",
        MonsterFrameLine {
            frame: 84,
            next: "army_atk5",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "army_atk5",
        MonsterFrameLine {
            frame: 85,
            next: "army_atk6",
            operations: &[
                MonsterOp::Ai {
                    mode: "face",
                    distance: 0,
                },
                MonsterOp::Action("army_atk5"),
            ],
        },
    ),
    (
        "army_atk6",
        MonsterFrameLine {
            frame: 86,
            next: "army_atk7",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "army_atk7",
        MonsterFrameLine {
            frame: 87,
            next: "army_atk8",
            operations: &[
                MonsterOp::Ai {
                    mode: "face",
                    distance: 0,
                },
                MonsterOp::Action("army_atk7"),
            ],
        },
    ),
    (
        "army_atk8",
        MonsterFrameLine {
            frame: 88,
            next: "army_atk9",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "army_atk9",
        MonsterFrameLine {
            frame: 89,
            next: "army_run1",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "army_pain1",
        MonsterFrameLine {
            frame: 40,
            next: "army_pain2",
            operations: &[],
        },
    ),
    (
        "army_pain2",
        MonsterFrameLine {
            frame: 41,
            next: "army_pain3",
            operations: &[],
        },
    ),
    (
        "army_pain3",
        MonsterFrameLine {
            frame: 42,
            next: "army_pain4",
            operations: &[],
        },
    ),
    (
        "army_pain4",
        MonsterFrameLine {
            frame: 43,
            next: "army_pain5",
            operations: &[],
        },
    ),
    (
        "army_pain5",
        MonsterFrameLine {
            frame: 44,
            next: "army_pain6",
            operations: &[],
        },
    ),
    (
        "army_pain6",
        MonsterFrameLine {
            frame: 45,
            next: "army_run1",
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 1,
            }],
        },
    ),
    (
        "army_painb1",
        MonsterFrameLine {
            frame: 46,
            next: "army_painb2",
            operations: &[],
        },
    ),
    (
        "army_painb2",
        MonsterFrameLine {
            frame: 47,
            next: "army_painb3",
            operations: &[MonsterOp::Ai {
                mode: "painforward",
                distance: 13,
            }],
        },
    ),
    (
        "army_painb3",
        MonsterFrameLine {
            frame: 48,
            next: "army_painb4",
            operations: &[MonsterOp::Ai {
                mode: "painforward",
                distance: 9,
            }],
        },
    ),
    (
        "army_painb4",
        MonsterFrameLine {
            frame: 49,
            next: "army_painb5",
            operations: &[],
        },
    ),
    (
        "army_painb5",
        MonsterFrameLine {
            frame: 50,
            next: "army_painb6",
            operations: &[],
        },
    ),
    (
        "army_painb6",
        MonsterFrameLine {
            frame: 51,
            next: "army_painb7",
            operations: &[],
        },
    ),
    (
        "army_painb7",
        MonsterFrameLine {
            frame: 52,
            next: "army_painb8",
            operations: &[],
        },
    ),
    (
        "army_painb8",
        MonsterFrameLine {
            frame: 53,
            next: "army_painb9",
            operations: &[],
        },
    ),
    (
        "army_painb9",
        MonsterFrameLine {
            frame: 54,
            next: "army_painb10",
            operations: &[],
        },
    ),
    (
        "army_painb10",
        MonsterFrameLine {
            frame: 55,
            next: "army_painb11",
            operations: &[],
        },
    ),
    (
        "army_painb11",
        MonsterFrameLine {
            frame: 56,
            next: "army_painb12",
            operations: &[],
        },
    ),
    (
        "army_painb12",
        MonsterFrameLine {
            frame: 57,
            next: "army_painb13",
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 2,
            }],
        },
    ),
    (
        "army_painb13",
        MonsterFrameLine {
            frame: 58,
            next: "army_painb14",
            operations: &[],
        },
    ),
    (
        "army_painb14",
        MonsterFrameLine {
            frame: 59,
            next: "army_run1",
            operations: &[],
        },
    ),
    (
        "army_painc1",
        MonsterFrameLine {
            frame: 60,
            next: "army_painc2",
            operations: &[],
        },
    ),
    (
        "army_painc2",
        MonsterFrameLine {
            frame: 61,
            next: "army_painc3",
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 1,
            }],
        },
    ),
    (
        "army_painc3",
        MonsterFrameLine {
            frame: 62,
            next: "army_painc4",
            operations: &[],
        },
    ),
    (
        "army_painc4",
        MonsterFrameLine {
            frame: 63,
            next: "army_painc5",
            operations: &[],
        },
    ),
    (
        "army_painc5",
        MonsterFrameLine {
            frame: 64,
            next: "army_painc6",
            operations: &[MonsterOp::Ai {
                mode: "painforward",
                distance: 1,
            }],
        },
    ),
    (
        "army_painc6",
        MonsterFrameLine {
            frame: 65,
            next: "army_painc7",
            operations: &[MonsterOp::Ai {
                mode: "painforward",
                distance: 1,
            }],
        },
    ),
    (
        "army_painc7",
        MonsterFrameLine {
            frame: 66,
            next: "army_painc8",
            operations: &[],
        },
    ),
    (
        "army_painc8",
        MonsterFrameLine {
            frame: 67,
            next: "army_painc9",
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 1,
            }],
        },
    ),
    (
        "army_painc9",
        MonsterFrameLine {
            frame: 68,
            next: "army_painc10",
            operations: &[MonsterOp::Ai {
                mode: "painforward",
                distance: 4,
            }],
        },
    ),
    (
        "army_painc10",
        MonsterFrameLine {
            frame: 69,
            next: "army_painc11",
            operations: &[MonsterOp::Ai {
                mode: "painforward",
                distance: 3,
            }],
        },
    ),
    (
        "army_painc11",
        MonsterFrameLine {
            frame: 70,
            next: "army_painc12",
            operations: &[MonsterOp::Ai {
                mode: "painforward",
                distance: 6,
            }],
        },
    ),
    (
        "army_painc12",
        MonsterFrameLine {
            frame: 71,
            next: "army_painc13",
            operations: &[MonsterOp::Ai {
                mode: "painforward",
                distance: 8,
            }],
        },
    ),
    (
        "army_painc13",
        MonsterFrameLine {
            frame: 72,
            next: "army_run1",
            operations: &[],
        },
    ),
    (
        "army_die1",
        MonsterFrameLine {
            frame: 8,
            next: "army_die2",
            operations: &[],
        },
    ),
    (
        "army_die2",
        MonsterFrameLine {
            frame: 9,
            next: "army_die3",
            operations: &[],
        },
    ),
    (
        "army_die3",
        MonsterFrameLine {
            frame: 10,
            next: "army_die4",
            operations: &[MonsterOp::Solid, MonsterOp::Action("army_die3")],
        },
    ),
    (
        "army_die4",
        MonsterFrameLine {
            frame: 11,
            next: "army_die5",
            operations: &[],
        },
    ),
    (
        "army_die5",
        MonsterFrameLine {
            frame: 12,
            next: "army_die6",
            operations: &[],
        },
    ),
    (
        "army_die6",
        MonsterFrameLine {
            frame: 13,
            next: "army_die7",
            operations: &[],
        },
    ),
    (
        "army_die7",
        MonsterFrameLine {
            frame: 14,
            next: "army_die8",
            operations: &[],
        },
    ),
    (
        "army_die8",
        MonsterFrameLine {
            frame: 15,
            next: "army_die9",
            operations: &[],
        },
    ),
    (
        "army_die9",
        MonsterFrameLine {
            frame: 16,
            next: "army_die10",
            operations: &[],
        },
    ),
    (
        "army_die10",
        MonsterFrameLine {
            frame: 17,
            next: "army_die10",
            operations: &[],
        },
    ),
    (
        "army_cdie1",
        MonsterFrameLine {
            frame: 18,
            next: "army_cdie2",
            operations: &[],
        },
    ),
    (
        "army_cdie2",
        MonsterFrameLine {
            frame: 19,
            next: "army_cdie3",
            operations: &[MonsterOp::Action("army_cdie2")],
        },
    ),
    (
        "army_cdie3",
        MonsterFrameLine {
            frame: 20,
            next: "army_cdie4",
            operations: &[MonsterOp::Solid, MonsterOp::Action("army_cdie3")],
        },
    ),
    (
        "army_cdie4",
        MonsterFrameLine {
            frame: 21,
            next: "army_cdie5",
            operations: &[MonsterOp::Action("army_cdie4")],
        },
    ),
    (
        "army_cdie5",
        MonsterFrameLine {
            frame: 22,
            next: "army_cdie6",
            operations: &[MonsterOp::Action("army_cdie5")],
        },
    ),
    (
        "army_cdie6",
        MonsterFrameLine {
            frame: 23,
            next: "army_cdie7",
            operations: &[MonsterOp::Action("army_cdie6")],
        },
    ),
    (
        "army_cdie7",
        MonsterFrameLine {
            frame: 24,
            next: "army_cdie8",
            operations: &[],
        },
    ),
    (
        "army_cdie8",
        MonsterFrameLine {
            frame: 25,
            next: "army_cdie9",
            operations: &[],
        },
    ),
    (
        "army_cdie9",
        MonsterFrameLine {
            frame: 26,
            next: "army_cdie10",
            operations: &[],
        },
    ),
    (
        "army_cdie10",
        MonsterFrameLine {
            frame: 27,
            next: "army_cdie11",
            operations: &[],
        },
    ),
    (
        "army_cdie11",
        MonsterFrameLine {
            frame: 28,
            next: "army_cdie11",
            operations: &[],
        },
    ),
    (
        "wiz_stand1",
        MonsterFrameLine {
            frame: 0,
            next: "wiz_stand2",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "wiz_stand2",
        MonsterFrameLine {
            frame: 1,
            next: "wiz_stand3",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "wiz_stand3",
        MonsterFrameLine {
            frame: 2,
            next: "wiz_stand4",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "wiz_stand4",
        MonsterFrameLine {
            frame: 3,
            next: "wiz_stand5",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "wiz_stand5",
        MonsterFrameLine {
            frame: 4,
            next: "wiz_stand6",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "wiz_stand6",
        MonsterFrameLine {
            frame: 5,
            next: "wiz_stand7",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "wiz_stand7",
        MonsterFrameLine {
            frame: 6,
            next: "wiz_stand8",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "wiz_stand8",
        MonsterFrameLine {
            frame: 7,
            next: "wiz_stand1",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "wiz_walk1",
        MonsterFrameLine {
            frame: 0,
            next: "wiz_walk2",
            operations: &[
                MonsterOp::Ai {
                    mode: "walk",
                    distance: 8,
                },
                MonsterOp::Action("wiz_walk1"),
            ],
        },
    ),
    (
        "wiz_walk2",
        MonsterFrameLine {
            frame: 1,
            next: "wiz_walk3",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 8,
            }],
        },
    ),
    (
        "wiz_walk3",
        MonsterFrameLine {
            frame: 2,
            next: "wiz_walk4",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 8,
            }],
        },
    ),
    (
        "wiz_walk4",
        MonsterFrameLine {
            frame: 3,
            next: "wiz_walk5",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 8,
            }],
        },
    ),
    (
        "wiz_walk5",
        MonsterFrameLine {
            frame: 4,
            next: "wiz_walk6",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 8,
            }],
        },
    ),
    (
        "wiz_walk6",
        MonsterFrameLine {
            frame: 5,
            next: "wiz_walk7",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 8,
            }],
        },
    ),
    (
        "wiz_walk7",
        MonsterFrameLine {
            frame: 6,
            next: "wiz_walk8",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 8,
            }],
        },
    ),
    (
        "wiz_walk8",
        MonsterFrameLine {
            frame: 7,
            next: "wiz_walk1",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 8,
            }],
        },
    ),
    (
        "wiz_side1",
        MonsterFrameLine {
            frame: 0,
            next: "wiz_side2",
            operations: &[
                MonsterOp::Ai {
                    mode: "run",
                    distance: 8,
                },
                MonsterOp::Action("wiz_side1"),
            ],
        },
    ),
    (
        "wiz_side2",
        MonsterFrameLine {
            frame: 1,
            next: "wiz_side3",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 8,
            }],
        },
    ),
    (
        "wiz_side3",
        MonsterFrameLine {
            frame: 2,
            next: "wiz_side4",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 8,
            }],
        },
    ),
    (
        "wiz_side4",
        MonsterFrameLine {
            frame: 3,
            next: "wiz_side5",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 8,
            }],
        },
    ),
    (
        "wiz_side5",
        MonsterFrameLine {
            frame: 4,
            next: "wiz_side6",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 8,
            }],
        },
    ),
    (
        "wiz_side6",
        MonsterFrameLine {
            frame: 5,
            next: "wiz_side7",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 8,
            }],
        },
    ),
    (
        "wiz_side7",
        MonsterFrameLine {
            frame: 6,
            next: "wiz_side8",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 8,
            }],
        },
    ),
    (
        "wiz_side8",
        MonsterFrameLine {
            frame: 7,
            next: "wiz_side1",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 8,
            }],
        },
    ),
    (
        "wiz_run1",
        MonsterFrameLine {
            frame: 15,
            next: "wiz_run2",
            operations: &[
                MonsterOp::Ai {
                    mode: "run",
                    distance: 16,
                },
                MonsterOp::Action("wiz_run1"),
            ],
        },
    ),
    (
        "wiz_run2",
        MonsterFrameLine {
            frame: 16,
            next: "wiz_run3",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 16,
            }],
        },
    ),
    (
        "wiz_run3",
        MonsterFrameLine {
            frame: 17,
            next: "wiz_run4",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 16,
            }],
        },
    ),
    (
        "wiz_run4",
        MonsterFrameLine {
            frame: 18,
            next: "wiz_run5",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 16,
            }],
        },
    ),
    (
        "wiz_run5",
        MonsterFrameLine {
            frame: 19,
            next: "wiz_run6",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 16,
            }],
        },
    ),
    (
        "wiz_run6",
        MonsterFrameLine {
            frame: 20,
            next: "wiz_run7",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 16,
            }],
        },
    ),
    (
        "wiz_run7",
        MonsterFrameLine {
            frame: 21,
            next: "wiz_run8",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 16,
            }],
        },
    ),
    (
        "wiz_run8",
        MonsterFrameLine {
            frame: 22,
            next: "wiz_run9",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 16,
            }],
        },
    ),
    (
        "wiz_run9",
        MonsterFrameLine {
            frame: 23,
            next: "wiz_run10",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 16,
            }],
        },
    ),
    (
        "wiz_run10",
        MonsterFrameLine {
            frame: 24,
            next: "wiz_run11",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 16,
            }],
        },
    ),
    (
        "wiz_run11",
        MonsterFrameLine {
            frame: 25,
            next: "wiz_run12",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 16,
            }],
        },
    ),
    (
        "wiz_run12",
        MonsterFrameLine {
            frame: 26,
            next: "wiz_run13",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 16,
            }],
        },
    ),
    (
        "wiz_run13",
        MonsterFrameLine {
            frame: 27,
            next: "wiz_run14",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 16,
            }],
        },
    ),
    (
        "wiz_run14",
        MonsterFrameLine {
            frame: 28,
            next: "wiz_run1",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 16,
            }],
        },
    ),
    (
        "wiz_fast1",
        MonsterFrameLine {
            frame: 29,
            next: "wiz_fast2",
            operations: &[
                MonsterOp::Ai {
                    mode: "face",
                    distance: 0,
                },
                MonsterOp::Action("wiz_fast1"),
            ],
        },
    ),
    (
        "wiz_fast2",
        MonsterFrameLine {
            frame: 30,
            next: "wiz_fast3",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "wiz_fast3",
        MonsterFrameLine {
            frame: 31,
            next: "wiz_fast4",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "wiz_fast4",
        MonsterFrameLine {
            frame: 32,
            next: "wiz_fast5",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "wiz_fast5",
        MonsterFrameLine {
            frame: 33,
            next: "wiz_fast6",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "wiz_fast6",
        MonsterFrameLine {
            frame: 34,
            next: "wiz_fast7",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "wiz_fast7",
        MonsterFrameLine {
            frame: 33,
            next: "wiz_fast8",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "wiz_fast8",
        MonsterFrameLine {
            frame: 32,
            next: "wiz_fast9",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "wiz_fast9",
        MonsterFrameLine {
            frame: 31,
            next: "wiz_fast10",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "wiz_fast10",
        MonsterFrameLine {
            frame: 30,
            next: "wiz_run1",
            operations: &[
                MonsterOp::Ai {
                    mode: "face",
                    distance: 0,
                },
                MonsterOp::Action("wiz_fast10"),
            ],
        },
    ),
    (
        "wiz_pain1",
        MonsterFrameLine {
            frame: 42,
            next: "wiz_pain2",
            operations: &[],
        },
    ),
    (
        "wiz_pain2",
        MonsterFrameLine {
            frame: 43,
            next: "wiz_pain3",
            operations: &[],
        },
    ),
    (
        "wiz_pain3",
        MonsterFrameLine {
            frame: 44,
            next: "wiz_pain4",
            operations: &[],
        },
    ),
    (
        "wiz_pain4",
        MonsterFrameLine {
            frame: 45,
            next: "wiz_run1",
            operations: &[],
        },
    ),
    (
        "wiz_death1",
        MonsterFrameLine {
            frame: 46,
            next: "wiz_death2",
            operations: &[MonsterOp::Action("wiz_death1")],
        },
    ),
    (
        "wiz_death2",
        MonsterFrameLine {
            frame: 47,
            next: "wiz_death3",
            operations: &[],
        },
    ),
    (
        "wiz_death3",
        MonsterFrameLine {
            frame: 48,
            next: "wiz_death4",
            operations: &[MonsterOp::Solid],
        },
    ),
    (
        "wiz_death4",
        MonsterFrameLine {
            frame: 49,
            next: "wiz_death5",
            operations: &[],
        },
    ),
    (
        "wiz_death5",
        MonsterFrameLine {
            frame: 50,
            next: "wiz_death6",
            operations: &[],
        },
    ),
    (
        "wiz_death6",
        MonsterFrameLine {
            frame: 51,
            next: "wiz_death7",
            operations: &[],
        },
    ),
    (
        "wiz_death7",
        MonsterFrameLine {
            frame: 52,
            next: "wiz_death8",
            operations: &[],
        },
    ),
    (
        "wiz_death8",
        MonsterFrameLine {
            frame: 53,
            next: "wiz_death8",
            operations: &[],
        },
    ),
    (
        "dog_stand1",
        MonsterFrameLine {
            frame: 69,
            next: "dog_stand2",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "dog_stand2",
        MonsterFrameLine {
            frame: 70,
            next: "dog_stand3",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "dog_stand3",
        MonsterFrameLine {
            frame: 71,
            next: "dog_stand4",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "dog_stand4",
        MonsterFrameLine {
            frame: 72,
            next: "dog_stand5",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "dog_stand5",
        MonsterFrameLine {
            frame: 73,
            next: "dog_stand6",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "dog_stand6",
        MonsterFrameLine {
            frame: 74,
            next: "dog_stand7",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "dog_stand7",
        MonsterFrameLine {
            frame: 75,
            next: "dog_stand8",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "dog_stand8",
        MonsterFrameLine {
            frame: 76,
            next: "dog_stand9",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "dog_stand9",
        MonsterFrameLine {
            frame: 77,
            next: "dog_stand1",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "dog_walk1",
        MonsterFrameLine {
            frame: 78,
            next: "dog_walk2",
            operations: &[
                MonsterOp::Sound {
                    path: "dog/idle.wav",
                    channel: "voice",
                    attenuation: 2,
                    comparison: "less",
                    chance: 0.2,
                },
                MonsterOp::Ai {
                    mode: "walk",
                    distance: 8,
                },
            ],
        },
    ),
    (
        "dog_walk2",
        MonsterFrameLine {
            frame: 79,
            next: "dog_walk3",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 8,
            }],
        },
    ),
    (
        "dog_walk3",
        MonsterFrameLine {
            frame: 80,
            next: "dog_walk4",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 8,
            }],
        },
    ),
    (
        "dog_walk4",
        MonsterFrameLine {
            frame: 81,
            next: "dog_walk5",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 8,
            }],
        },
    ),
    (
        "dog_walk5",
        MonsterFrameLine {
            frame: 82,
            next: "dog_walk6",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 8,
            }],
        },
    ),
    (
        "dog_walk6",
        MonsterFrameLine {
            frame: 83,
            next: "dog_walk7",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 8,
            }],
        },
    ),
    (
        "dog_walk7",
        MonsterFrameLine {
            frame: 84,
            next: "dog_walk8",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 8,
            }],
        },
    ),
    (
        "dog_walk8",
        MonsterFrameLine {
            frame: 85,
            next: "dog_walk1",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 8,
            }],
        },
    ),
    (
        "dog_run1",
        MonsterFrameLine {
            frame: 48,
            next: "dog_run2",
            operations: &[
                MonsterOp::Sound {
                    path: "dog/idle.wav",
                    channel: "voice",
                    attenuation: 2,
                    comparison: "less",
                    chance: 0.2,
                },
                MonsterOp::Ai {
                    mode: "run",
                    distance: 16,
                },
            ],
        },
    ),
    (
        "dog_run2",
        MonsterFrameLine {
            frame: 49,
            next: "dog_run3",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 32,
            }],
        },
    ),
    (
        "dog_run3",
        MonsterFrameLine {
            frame: 50,
            next: "dog_run4",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 32,
            }],
        },
    ),
    (
        "dog_run4",
        MonsterFrameLine {
            frame: 51,
            next: "dog_run5",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 20,
            }],
        },
    ),
    (
        "dog_run5",
        MonsterFrameLine {
            frame: 52,
            next: "dog_run6",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 64,
            }],
        },
    ),
    (
        "dog_run6",
        MonsterFrameLine {
            frame: 53,
            next: "dog_run7",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 32,
            }],
        },
    ),
    (
        "dog_run7",
        MonsterFrameLine {
            frame: 54,
            next: "dog_run8",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 16,
            }],
        },
    ),
    (
        "dog_run8",
        MonsterFrameLine {
            frame: 55,
            next: "dog_run9",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 32,
            }],
        },
    ),
    (
        "dog_run9",
        MonsterFrameLine {
            frame: 56,
            next: "dog_run10",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 32,
            }],
        },
    ),
    (
        "dog_run10",
        MonsterFrameLine {
            frame: 57,
            next: "dog_run11",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 20,
            }],
        },
    ),
    (
        "dog_run11",
        MonsterFrameLine {
            frame: 58,
            next: "dog_run12",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 64,
            }],
        },
    ),
    (
        "dog_run12",
        MonsterFrameLine {
            frame: 59,
            next: "dog_run1",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 32,
            }],
        },
    ),
    (
        "dog_atta1",
        MonsterFrameLine {
            frame: 0,
            next: "dog_atta2",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 10,
            }],
        },
    ),
    (
        "dog_atta2",
        MonsterFrameLine {
            frame: 1,
            next: "dog_atta3",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 10,
            }],
        },
    ),
    (
        "dog_atta3",
        MonsterFrameLine {
            frame: 2,
            next: "dog_atta4",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 10,
            }],
        },
    ),
    (
        "dog_atta4",
        MonsterFrameLine {
            frame: 3,
            next: "dog_atta5",
            operations: &[
                MonsterOp::Sound {
                    path: "dog/dattack1.wav",
                    channel: "voice",
                    attenuation: 1,
                    comparison: "less",
                    chance: -1.0,
                },
                MonsterOp::Action("dog_atta4"),
            ],
        },
    ),
    (
        "dog_atta5",
        MonsterFrameLine {
            frame: 4,
            next: "dog_atta6",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 10,
            }],
        },
    ),
    (
        "dog_atta6",
        MonsterFrameLine {
            frame: 5,
            next: "dog_atta7",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 10,
            }],
        },
    ),
    (
        "dog_atta7",
        MonsterFrameLine {
            frame: 6,
            next: "dog_atta8",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 10,
            }],
        },
    ),
    (
        "dog_atta8",
        MonsterFrameLine {
            frame: 7,
            next: "dog_run1",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 10,
            }],
        },
    ),
    (
        "dog_leap1",
        MonsterFrameLine {
            frame: 60,
            next: "dog_leap2",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "dog_leap2",
        MonsterFrameLine {
            frame: 61,
            next: "dog_leap3",
            operations: &[
                MonsterOp::Ai {
                    mode: "face",
                    distance: 0,
                },
                MonsterOp::Action("dog_leap2"),
            ],
        },
    ),
    (
        "dog_leap3",
        MonsterFrameLine {
            frame: 62,
            next: "dog_leap4",
            operations: &[],
        },
    ),
    (
        "dog_leap4",
        MonsterFrameLine {
            frame: 63,
            next: "dog_leap5",
            operations: &[],
        },
    ),
    (
        "dog_leap5",
        MonsterFrameLine {
            frame: 64,
            next: "dog_leap6",
            operations: &[],
        },
    ),
    (
        "dog_leap6",
        MonsterFrameLine {
            frame: 65,
            next: "dog_leap7",
            operations: &[],
        },
    ),
    (
        "dog_leap7",
        MonsterFrameLine {
            frame: 66,
            next: "dog_leap8",
            operations: &[],
        },
    ),
    (
        "dog_leap8",
        MonsterFrameLine {
            frame: 67,
            next: "dog_leap9",
            operations: &[],
        },
    ),
    (
        "dog_leap9",
        MonsterFrameLine {
            frame: 68,
            next: "dog_leap9",
            operations: &[],
        },
    ),
    (
        "dog_pain1",
        MonsterFrameLine {
            frame: 26,
            next: "dog_pain2",
            operations: &[],
        },
    ),
    (
        "dog_pain2",
        MonsterFrameLine {
            frame: 27,
            next: "dog_pain3",
            operations: &[],
        },
    ),
    (
        "dog_pain3",
        MonsterFrameLine {
            frame: 28,
            next: "dog_pain4",
            operations: &[],
        },
    ),
    (
        "dog_pain4",
        MonsterFrameLine {
            frame: 29,
            next: "dog_pain5",
            operations: &[],
        },
    ),
    (
        "dog_pain5",
        MonsterFrameLine {
            frame: 30,
            next: "dog_pain6",
            operations: &[],
        },
    ),
    (
        "dog_pain6",
        MonsterFrameLine {
            frame: 31,
            next: "dog_run1",
            operations: &[],
        },
    ),
    (
        "dog_painb1",
        MonsterFrameLine {
            frame: 32,
            next: "dog_painb2",
            operations: &[],
        },
    ),
    (
        "dog_painb2",
        MonsterFrameLine {
            frame: 33,
            next: "dog_painb3",
            operations: &[],
        },
    ),
    (
        "dog_painb3",
        MonsterFrameLine {
            frame: 34,
            next: "dog_painb4",
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 4,
            }],
        },
    ),
    (
        "dog_painb4",
        MonsterFrameLine {
            frame: 35,
            next: "dog_painb5",
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 12,
            }],
        },
    ),
    (
        "dog_painb5",
        MonsterFrameLine {
            frame: 36,
            next: "dog_painb6",
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 12,
            }],
        },
    ),
    (
        "dog_painb6",
        MonsterFrameLine {
            frame: 37,
            next: "dog_painb7",
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 2,
            }],
        },
    ),
    (
        "dog_painb7",
        MonsterFrameLine {
            frame: 38,
            next: "dog_painb8",
            operations: &[],
        },
    ),
    (
        "dog_painb8",
        MonsterFrameLine {
            frame: 39,
            next: "dog_painb9",
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 4,
            }],
        },
    ),
    (
        "dog_painb9",
        MonsterFrameLine {
            frame: 40,
            next: "dog_painb10",
            operations: &[],
        },
    ),
    (
        "dog_painb10",
        MonsterFrameLine {
            frame: 41,
            next: "dog_painb11",
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 10,
            }],
        },
    ),
    (
        "dog_painb11",
        MonsterFrameLine {
            frame: 42,
            next: "dog_painb12",
            operations: &[],
        },
    ),
    (
        "dog_painb12",
        MonsterFrameLine {
            frame: 43,
            next: "dog_painb13",
            operations: &[],
        },
    ),
    (
        "dog_painb13",
        MonsterFrameLine {
            frame: 44,
            next: "dog_painb14",
            operations: &[],
        },
    ),
    (
        "dog_painb14",
        MonsterFrameLine {
            frame: 45,
            next: "dog_painb15",
            operations: &[],
        },
    ),
    (
        "dog_painb15",
        MonsterFrameLine {
            frame: 46,
            next: "dog_painb16",
            operations: &[],
        },
    ),
    (
        "dog_painb16",
        MonsterFrameLine {
            frame: 47,
            next: "dog_run1",
            operations: &[],
        },
    ),
    (
        "dog_die1",
        MonsterFrameLine {
            frame: 8,
            next: "dog_die2",
            operations: &[],
        },
    ),
    (
        "dog_die2",
        MonsterFrameLine {
            frame: 9,
            next: "dog_die3",
            operations: &[],
        },
    ),
    (
        "dog_die3",
        MonsterFrameLine {
            frame: 10,
            next: "dog_die4",
            operations: &[],
        },
    ),
    (
        "dog_die4",
        MonsterFrameLine {
            frame: 11,
            next: "dog_die5",
            operations: &[],
        },
    ),
    (
        "dog_die5",
        MonsterFrameLine {
            frame: 12,
            next: "dog_die6",
            operations: &[],
        },
    ),
    (
        "dog_die6",
        MonsterFrameLine {
            frame: 13,
            next: "dog_die7",
            operations: &[],
        },
    ),
    (
        "dog_die7",
        MonsterFrameLine {
            frame: 14,
            next: "dog_die8",
            operations: &[],
        },
    ),
    (
        "dog_die8",
        MonsterFrameLine {
            frame: 15,
            next: "dog_die9",
            operations: &[],
        },
    ),
    (
        "dog_die9",
        MonsterFrameLine {
            frame: 16,
            next: "dog_die9",
            operations: &[],
        },
    ),
    (
        "dog_dieb1",
        MonsterFrameLine {
            frame: 17,
            next: "dog_dieb2",
            operations: &[],
        },
    ),
    (
        "dog_dieb2",
        MonsterFrameLine {
            frame: 18,
            next: "dog_dieb3",
            operations: &[],
        },
    ),
    (
        "dog_dieb3",
        MonsterFrameLine {
            frame: 19,
            next: "dog_dieb4",
            operations: &[],
        },
    ),
    (
        "dog_dieb4",
        MonsterFrameLine {
            frame: 20,
            next: "dog_dieb5",
            operations: &[],
        },
    ),
    (
        "dog_dieb5",
        MonsterFrameLine {
            frame: 21,
            next: "dog_dieb6",
            operations: &[],
        },
    ),
    (
        "dog_dieb6",
        MonsterFrameLine {
            frame: 22,
            next: "dog_dieb7",
            operations: &[],
        },
    ),
    (
        "dog_dieb7",
        MonsterFrameLine {
            frame: 23,
            next: "dog_dieb8",
            operations: &[],
        },
    ),
    (
        "dog_dieb8",
        MonsterFrameLine {
            frame: 24,
            next: "dog_dieb9",
            operations: &[],
        },
    ),
    (
        "dog_dieb9",
        MonsterFrameLine {
            frame: 25,
            next: "dog_dieb9",
            operations: &[],
        },
    ),
    (
        "zombie_stand1",
        MonsterFrameLine {
            frame: 0,
            next: "zombie_stand2",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "zombie_stand2",
        MonsterFrameLine {
            frame: 1,
            next: "zombie_stand3",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "zombie_stand3",
        MonsterFrameLine {
            frame: 2,
            next: "zombie_stand4",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "zombie_stand4",
        MonsterFrameLine {
            frame: 3,
            next: "zombie_stand5",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "zombie_stand5",
        MonsterFrameLine {
            frame: 4,
            next: "zombie_stand6",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "zombie_stand6",
        MonsterFrameLine {
            frame: 5,
            next: "zombie_stand7",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "zombie_stand7",
        MonsterFrameLine {
            frame: 6,
            next: "zombie_stand8",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "zombie_stand8",
        MonsterFrameLine {
            frame: 7,
            next: "zombie_stand9",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "zombie_stand9",
        MonsterFrameLine {
            frame: 8,
            next: "zombie_stand10",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "zombie_stand10",
        MonsterFrameLine {
            frame: 9,
            next: "zombie_stand11",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "zombie_stand11",
        MonsterFrameLine {
            frame: 10,
            next: "zombie_stand12",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "zombie_stand12",
        MonsterFrameLine {
            frame: 11,
            next: "zombie_stand13",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "zombie_stand13",
        MonsterFrameLine {
            frame: 12,
            next: "zombie_stand14",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "zombie_stand14",
        MonsterFrameLine {
            frame: 13,
            next: "zombie_stand15",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "zombie_stand15",
        MonsterFrameLine {
            frame: 14,
            next: "zombie_stand1",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "zombie_cruc1",
        MonsterFrameLine {
            frame: 192,
            next: "zombie_cruc2",
            operations: &[MonsterOp::Sound {
                path: "zombie/idle_w2.wav",
                channel: "voice",
                attenuation: 3,
                comparison: "less",
                chance: 0.1,
            }],
        },
    ),
    (
        "zombie_cruc2",
        MonsterFrameLine {
            frame: 193,
            next: "zombie_cruc3",
            operations: &[MonsterOp::Action("zombie_cruc2")],
        },
    ),
    (
        "zombie_cruc3",
        MonsterFrameLine {
            frame: 194,
            next: "zombie_cruc4",
            operations: &[MonsterOp::Action("zombie_cruc3")],
        },
    ),
    (
        "zombie_cruc4",
        MonsterFrameLine {
            frame: 195,
            next: "zombie_cruc5",
            operations: &[MonsterOp::Action("zombie_cruc4")],
        },
    ),
    (
        "zombie_cruc5",
        MonsterFrameLine {
            frame: 196,
            next: "zombie_cruc6",
            operations: &[MonsterOp::Action("zombie_cruc5")],
        },
    ),
    (
        "zombie_cruc6",
        MonsterFrameLine {
            frame: 197,
            next: "zombie_cruc1",
            operations: &[MonsterOp::Action("zombie_cruc6")],
        },
    ),
    (
        "zombie_walk1",
        MonsterFrameLine {
            frame: 15,
            next: "zombie_walk2",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 0,
            }],
        },
    ),
    (
        "zombie_walk2",
        MonsterFrameLine {
            frame: 16,
            next: "zombie_walk3",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 2,
            }],
        },
    ),
    (
        "zombie_walk3",
        MonsterFrameLine {
            frame: 17,
            next: "zombie_walk4",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 3,
            }],
        },
    ),
    (
        "zombie_walk4",
        MonsterFrameLine {
            frame: 18,
            next: "zombie_walk5",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 2,
            }],
        },
    ),
    (
        "zombie_walk5",
        MonsterFrameLine {
            frame: 19,
            next: "zombie_walk6",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 1,
            }],
        },
    ),
    (
        "zombie_walk6",
        MonsterFrameLine {
            frame: 20,
            next: "zombie_walk7",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 0,
            }],
        },
    ),
    (
        "zombie_walk7",
        MonsterFrameLine {
            frame: 21,
            next: "zombie_walk8",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 0,
            }],
        },
    ),
    (
        "zombie_walk8",
        MonsterFrameLine {
            frame: 22,
            next: "zombie_walk9",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 0,
            }],
        },
    ),
    (
        "zombie_walk9",
        MonsterFrameLine {
            frame: 23,
            next: "zombie_walk10",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 0,
            }],
        },
    ),
    (
        "zombie_walk10",
        MonsterFrameLine {
            frame: 24,
            next: "zombie_walk11",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 0,
            }],
        },
    ),
    (
        "zombie_walk11",
        MonsterFrameLine {
            frame: 25,
            next: "zombie_walk12",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 2,
            }],
        },
    ),
    (
        "zombie_walk12",
        MonsterFrameLine {
            frame: 26,
            next: "zombie_walk13",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 2,
            }],
        },
    ),
    (
        "zombie_walk13",
        MonsterFrameLine {
            frame: 27,
            next: "zombie_walk14",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 1,
            }],
        },
    ),
    (
        "zombie_walk14",
        MonsterFrameLine {
            frame: 28,
            next: "zombie_walk15",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 0,
            }],
        },
    ),
    (
        "zombie_walk15",
        MonsterFrameLine {
            frame: 29,
            next: "zombie_walk16",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 0,
            }],
        },
    ),
    (
        "zombie_walk16",
        MonsterFrameLine {
            frame: 30,
            next: "zombie_walk17",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 0,
            }],
        },
    ),
    (
        "zombie_walk17",
        MonsterFrameLine {
            frame: 31,
            next: "zombie_walk18",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 0,
            }],
        },
    ),
    (
        "zombie_walk18",
        MonsterFrameLine {
            frame: 32,
            next: "zombie_walk19",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 0,
            }],
        },
    ),
    (
        "zombie_walk19",
        MonsterFrameLine {
            frame: 33,
            next: "zombie_walk1",
            operations: &[
                MonsterOp::Ai {
                    mode: "walk",
                    distance: 0,
                },
                MonsterOp::Sound {
                    path: "zombie/z_idle.wav",
                    channel: "voice",
                    attenuation: 2,
                    comparison: "less",
                    chance: 0.2,
                },
            ],
        },
    ),
    (
        "zombie_run1",
        MonsterFrameLine {
            frame: 34,
            next: "zombie_run2",
            operations: &[
                MonsterOp::Ai {
                    mode: "run",
                    distance: 1,
                },
                MonsterOp::Action("zombie_run1"),
            ],
        },
    ),
    (
        "zombie_run2",
        MonsterFrameLine {
            frame: 35,
            next: "zombie_run3",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 1,
            }],
        },
    ),
    (
        "zombie_run3",
        MonsterFrameLine {
            frame: 36,
            next: "zombie_run4",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 0,
            }],
        },
    ),
    (
        "zombie_run4",
        MonsterFrameLine {
            frame: 37,
            next: "zombie_run5",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 1,
            }],
        },
    ),
    (
        "zombie_run5",
        MonsterFrameLine {
            frame: 38,
            next: "zombie_run6",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 2,
            }],
        },
    ),
    (
        "zombie_run6",
        MonsterFrameLine {
            frame: 39,
            next: "zombie_run7",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 3,
            }],
        },
    ),
    (
        "zombie_run7",
        MonsterFrameLine {
            frame: 40,
            next: "zombie_run8",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 4,
            }],
        },
    ),
    (
        "zombie_run8",
        MonsterFrameLine {
            frame: 41,
            next: "zombie_run9",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 4,
            }],
        },
    ),
    (
        "zombie_run9",
        MonsterFrameLine {
            frame: 42,
            next: "zombie_run10",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 2,
            }],
        },
    ),
    (
        "zombie_run10",
        MonsterFrameLine {
            frame: 43,
            next: "zombie_run11",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 0,
            }],
        },
    ),
    (
        "zombie_run11",
        MonsterFrameLine {
            frame: 44,
            next: "zombie_run12",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 0,
            }],
        },
    ),
    (
        "zombie_run12",
        MonsterFrameLine {
            frame: 45,
            next: "zombie_run13",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 0,
            }],
        },
    ),
    (
        "zombie_run13",
        MonsterFrameLine {
            frame: 46,
            next: "zombie_run14",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 2,
            }],
        },
    ),
    (
        "zombie_run14",
        MonsterFrameLine {
            frame: 47,
            next: "zombie_run15",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 4,
            }],
        },
    ),
    (
        "zombie_run15",
        MonsterFrameLine {
            frame: 48,
            next: "zombie_run16",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 6,
            }],
        },
    ),
    (
        "zombie_run16",
        MonsterFrameLine {
            frame: 49,
            next: "zombie_run17",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 7,
            }],
        },
    ),
    (
        "zombie_run17",
        MonsterFrameLine {
            frame: 50,
            next: "zombie_run18",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 3,
            }],
        },
    ),
    (
        "zombie_run18",
        MonsterFrameLine {
            frame: 51,
            next: "zombie_run1",
            operations: &[
                MonsterOp::Ai {
                    mode: "run",
                    distance: 8,
                },
                MonsterOp::Sound {
                    path: "zombie/z_idle.wav",
                    channel: "voice",
                    attenuation: 2,
                    comparison: "less",
                    chance: 0.2,
                },
                MonsterOp::Sound {
                    path: "zombie/z_idle1.wav",
                    channel: "voice",
                    attenuation: 2,
                    comparison: "greater",
                    chance: 0.8,
                },
            ],
        },
    ),
    (
        "zombie_atta1",
        MonsterFrameLine {
            frame: 52,
            next: "zombie_atta2",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "zombie_atta2",
        MonsterFrameLine {
            frame: 53,
            next: "zombie_atta3",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "zombie_atta3",
        MonsterFrameLine {
            frame: 54,
            next: "zombie_atta4",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "zombie_atta4",
        MonsterFrameLine {
            frame: 55,
            next: "zombie_atta5",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "zombie_atta5",
        MonsterFrameLine {
            frame: 56,
            next: "zombie_atta6",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "zombie_atta6",
        MonsterFrameLine {
            frame: 57,
            next: "zombie_atta7",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "zombie_atta7",
        MonsterFrameLine {
            frame: 58,
            next: "zombie_atta8",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "zombie_atta8",
        MonsterFrameLine {
            frame: 59,
            next: "zombie_atta9",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "zombie_atta9",
        MonsterFrameLine {
            frame: 60,
            next: "zombie_atta10",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "zombie_atta10",
        MonsterFrameLine {
            frame: 61,
            next: "zombie_atta11",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "zombie_atta11",
        MonsterFrameLine {
            frame: 62,
            next: "zombie_atta12",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "zombie_atta12",
        MonsterFrameLine {
            frame: 63,
            next: "zombie_atta13",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "zombie_atta13",
        MonsterFrameLine {
            frame: 64,
            next: "zombie_run1",
            operations: &[
                MonsterOp::Ai {
                    mode: "face",
                    distance: 0,
                },
                MonsterOp::Action("zombie_atta13"),
            ],
        },
    ),
    (
        "zombie_attb1",
        MonsterFrameLine {
            frame: 65,
            next: "zombie_attb2",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "zombie_attb2",
        MonsterFrameLine {
            frame: 66,
            next: "zombie_attb3",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "zombie_attb3",
        MonsterFrameLine {
            frame: 67,
            next: "zombie_attb4",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "zombie_attb4",
        MonsterFrameLine {
            frame: 68,
            next: "zombie_attb5",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "zombie_attb5",
        MonsterFrameLine {
            frame: 69,
            next: "zombie_attb6",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "zombie_attb6",
        MonsterFrameLine {
            frame: 70,
            next: "zombie_attb7",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "zombie_attb7",
        MonsterFrameLine {
            frame: 71,
            next: "zombie_attb8",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "zombie_attb8",
        MonsterFrameLine {
            frame: 72,
            next: "zombie_attb9",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "zombie_attb9",
        MonsterFrameLine {
            frame: 73,
            next: "zombie_attb10",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "zombie_attb10",
        MonsterFrameLine {
            frame: 74,
            next: "zombie_attb11",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "zombie_attb11",
        MonsterFrameLine {
            frame: 75,
            next: "zombie_attb12",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "zombie_attb12",
        MonsterFrameLine {
            frame: 76,
            next: "zombie_attb13",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "zombie_attb13",
        MonsterFrameLine {
            frame: 77,
            next: "zombie_attb14",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "zombie_attb14",
        MonsterFrameLine {
            frame: 77,
            next: "zombie_run1",
            operations: &[
                MonsterOp::Ai {
                    mode: "face",
                    distance: 0,
                },
                MonsterOp::Action("zombie_attb14"),
            ],
        },
    ),
    (
        "zombie_attc1",
        MonsterFrameLine {
            frame: 79,
            next: "zombie_attc2",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "zombie_attc2",
        MonsterFrameLine {
            frame: 80,
            next: "zombie_attc3",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "zombie_attc3",
        MonsterFrameLine {
            frame: 81,
            next: "zombie_attc4",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "zombie_attc4",
        MonsterFrameLine {
            frame: 82,
            next: "zombie_attc5",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "zombie_attc5",
        MonsterFrameLine {
            frame: 83,
            next: "zombie_attc6",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "zombie_attc6",
        MonsterFrameLine {
            frame: 84,
            next: "zombie_attc7",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "zombie_attc7",
        MonsterFrameLine {
            frame: 85,
            next: "zombie_attc8",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "zombie_attc8",
        MonsterFrameLine {
            frame: 86,
            next: "zombie_attc9",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "zombie_attc9",
        MonsterFrameLine {
            frame: 87,
            next: "zombie_attc10",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "zombie_attc10",
        MonsterFrameLine {
            frame: 88,
            next: "zombie_attc11",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "zombie_attc11",
        MonsterFrameLine {
            frame: 89,
            next: "zombie_attc12",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "zombie_attc12",
        MonsterFrameLine {
            frame: 90,
            next: "zombie_run1",
            operations: &[
                MonsterOp::Ai {
                    mode: "face",
                    distance: 0,
                },
                MonsterOp::Action("zombie_attc12"),
            ],
        },
    ),
    (
        "zombie_paina1",
        MonsterFrameLine {
            frame: 91,
            next: "zombie_paina2",
            operations: &[MonsterOp::Sound {
                path: "zombie/z_pain.wav",
                channel: "voice",
                attenuation: 1,
                comparison: "less",
                chance: -1.0,
            }],
        },
    ),
    (
        "zombie_paina2",
        MonsterFrameLine {
            frame: 92,
            next: "zombie_paina3",
            operations: &[MonsterOp::Ai {
                mode: "painforward",
                distance: 3,
            }],
        },
    ),
    (
        "zombie_paina3",
        MonsterFrameLine {
            frame: 93,
            next: "zombie_paina4",
            operations: &[MonsterOp::Ai {
                mode: "painforward",
                distance: 1,
            }],
        },
    ),
    (
        "zombie_paina4",
        MonsterFrameLine {
            frame: 94,
            next: "zombie_paina5",
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 1,
            }],
        },
    ),
    (
        "zombie_paina5",
        MonsterFrameLine {
            frame: 95,
            next: "zombie_paina6",
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 3,
            }],
        },
    ),
    (
        "zombie_paina6",
        MonsterFrameLine {
            frame: 96,
            next: "zombie_paina7",
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 1,
            }],
        },
    ),
    (
        "zombie_paina7",
        MonsterFrameLine {
            frame: 97,
            next: "zombie_paina8",
            operations: &[],
        },
    ),
    (
        "zombie_paina8",
        MonsterFrameLine {
            frame: 98,
            next: "zombie_paina9",
            operations: &[],
        },
    ),
    (
        "zombie_paina9",
        MonsterFrameLine {
            frame: 99,
            next: "zombie_paina10",
            operations: &[],
        },
    ),
    (
        "zombie_paina10",
        MonsterFrameLine {
            frame: 100,
            next: "zombie_paina11",
            operations: &[],
        },
    ),
    (
        "zombie_paina11",
        MonsterFrameLine {
            frame: 101,
            next: "zombie_paina12",
            operations: &[],
        },
    ),
    (
        "zombie_paina12",
        MonsterFrameLine {
            frame: 102,
            next: "zombie_run1",
            operations: &[],
        },
    ),
    (
        "zombie_painb1",
        MonsterFrameLine {
            frame: 103,
            next: "zombie_painb2",
            operations: &[MonsterOp::Sound {
                path: "zombie/z_pain1.wav",
                channel: "voice",
                attenuation: 1,
                comparison: "less",
                chance: -1.0,
            }],
        },
    ),
    (
        "zombie_painb2",
        MonsterFrameLine {
            frame: 104,
            next: "zombie_painb3",
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 2,
            }],
        },
    ),
    (
        "zombie_painb3",
        MonsterFrameLine {
            frame: 105,
            next: "zombie_painb4",
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 8,
            }],
        },
    ),
    (
        "zombie_painb4",
        MonsterFrameLine {
            frame: 106,
            next: "zombie_painb5",
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 6,
            }],
        },
    ),
    (
        "zombie_painb5",
        MonsterFrameLine {
            frame: 107,
            next: "zombie_painb6",
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 2,
            }],
        },
    ),
    (
        "zombie_painb6",
        MonsterFrameLine {
            frame: 108,
            next: "zombie_painb7",
            operations: &[],
        },
    ),
    (
        "zombie_painb7",
        MonsterFrameLine {
            frame: 109,
            next: "zombie_painb8",
            operations: &[],
        },
    ),
    (
        "zombie_painb8",
        MonsterFrameLine {
            frame: 110,
            next: "zombie_painb9",
            operations: &[],
        },
    ),
    (
        "zombie_painb9",
        MonsterFrameLine {
            frame: 111,
            next: "zombie_painb10",
            operations: &[MonsterOp::Sound {
                path: "zombie/z_fall.wav",
                channel: "body",
                attenuation: 1,
                comparison: "less",
                chance: -1.0,
            }],
        },
    ),
    (
        "zombie_painb10",
        MonsterFrameLine {
            frame: 112,
            next: "zombie_painb11",
            operations: &[],
        },
    ),
    (
        "zombie_painb11",
        MonsterFrameLine {
            frame: 113,
            next: "zombie_painb12",
            operations: &[],
        },
    ),
    (
        "zombie_painb12",
        MonsterFrameLine {
            frame: 114,
            next: "zombie_painb13",
            operations: &[],
        },
    ),
    (
        "zombie_painb13",
        MonsterFrameLine {
            frame: 115,
            next: "zombie_painb14",
            operations: &[],
        },
    ),
    (
        "zombie_painb14",
        MonsterFrameLine {
            frame: 116,
            next: "zombie_painb15",
            operations: &[],
        },
    ),
    (
        "zombie_painb15",
        MonsterFrameLine {
            frame: 117,
            next: "zombie_painb16",
            operations: &[],
        },
    ),
    (
        "zombie_painb16",
        MonsterFrameLine {
            frame: 118,
            next: "zombie_painb17",
            operations: &[],
        },
    ),
    (
        "zombie_painb17",
        MonsterFrameLine {
            frame: 119,
            next: "zombie_painb18",
            operations: &[],
        },
    ),
    (
        "zombie_painb18",
        MonsterFrameLine {
            frame: 120,
            next: "zombie_painb19",
            operations: &[],
        },
    ),
    (
        "zombie_painb19",
        MonsterFrameLine {
            frame: 121,
            next: "zombie_painb20",
            operations: &[],
        },
    ),
    (
        "zombie_painb20",
        MonsterFrameLine {
            frame: 122,
            next: "zombie_painb21",
            operations: &[],
        },
    ),
    (
        "zombie_painb21",
        MonsterFrameLine {
            frame: 123,
            next: "zombie_painb22",
            operations: &[],
        },
    ),
    (
        "zombie_painb22",
        MonsterFrameLine {
            frame: 124,
            next: "zombie_painb23",
            operations: &[],
        },
    ),
    (
        "zombie_painb23",
        MonsterFrameLine {
            frame: 125,
            next: "zombie_painb24",
            operations: &[],
        },
    ),
    (
        "zombie_painb24",
        MonsterFrameLine {
            frame: 126,
            next: "zombie_painb25",
            operations: &[],
        },
    ),
    (
        "zombie_painb25",
        MonsterFrameLine {
            frame: 127,
            next: "zombie_painb26",
            operations: &[MonsterOp::Ai {
                mode: "painforward",
                distance: 1,
            }],
        },
    ),
    (
        "zombie_painb26",
        MonsterFrameLine {
            frame: 128,
            next: "zombie_painb27",
            operations: &[],
        },
    ),
    (
        "zombie_painb27",
        MonsterFrameLine {
            frame: 129,
            next: "zombie_painb28",
            operations: &[],
        },
    ),
    (
        "zombie_painb28",
        MonsterFrameLine {
            frame: 130,
            next: "zombie_run1",
            operations: &[],
        },
    ),
    (
        "zombie_painc1",
        MonsterFrameLine {
            frame: 131,
            next: "zombie_painc2",
            operations: &[MonsterOp::Sound {
                path: "zombie/z_pain1.wav",
                channel: "voice",
                attenuation: 1,
                comparison: "less",
                chance: -1.0,
            }],
        },
    ),
    (
        "zombie_painc2",
        MonsterFrameLine {
            frame: 132,
            next: "zombie_painc3",
            operations: &[],
        },
    ),
    (
        "zombie_painc3",
        MonsterFrameLine {
            frame: 133,
            next: "zombie_painc4",
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 3,
            }],
        },
    ),
    (
        "zombie_painc4",
        MonsterFrameLine {
            frame: 134,
            next: "zombie_painc5",
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 1,
            }],
        },
    ),
    (
        "zombie_painc5",
        MonsterFrameLine {
            frame: 135,
            next: "zombie_painc6",
            operations: &[],
        },
    ),
    (
        "zombie_painc6",
        MonsterFrameLine {
            frame: 136,
            next: "zombie_painc7",
            operations: &[],
        },
    ),
    (
        "zombie_painc7",
        MonsterFrameLine {
            frame: 137,
            next: "zombie_painc8",
            operations: &[],
        },
    ),
    (
        "zombie_painc8",
        MonsterFrameLine {
            frame: 138,
            next: "zombie_painc9",
            operations: &[],
        },
    ),
    (
        "zombie_painc9",
        MonsterFrameLine {
            frame: 139,
            next: "zombie_painc10",
            operations: &[],
        },
    ),
    (
        "zombie_painc10",
        MonsterFrameLine {
            frame: 140,
            next: "zombie_painc11",
            operations: &[],
        },
    ),
    (
        "zombie_painc11",
        MonsterFrameLine {
            frame: 141,
            next: "zombie_painc12",
            operations: &[MonsterOp::Ai {
                mode: "painforward",
                distance: 1,
            }],
        },
    ),
    (
        "zombie_painc12",
        MonsterFrameLine {
            frame: 142,
            next: "zombie_painc13",
            operations: &[MonsterOp::Ai {
                mode: "painforward",
                distance: 1,
            }],
        },
    ),
    (
        "zombie_painc13",
        MonsterFrameLine {
            frame: 143,
            next: "zombie_painc14",
            operations: &[],
        },
    ),
    (
        "zombie_painc14",
        MonsterFrameLine {
            frame: 144,
            next: "zombie_painc15",
            operations: &[],
        },
    ),
    (
        "zombie_painc15",
        MonsterFrameLine {
            frame: 145,
            next: "zombie_painc16",
            operations: &[],
        },
    ),
    (
        "zombie_painc16",
        MonsterFrameLine {
            frame: 146,
            next: "zombie_painc17",
            operations: &[],
        },
    ),
    (
        "zombie_painc17",
        MonsterFrameLine {
            frame: 147,
            next: "zombie_painc18",
            operations: &[],
        },
    ),
    (
        "zombie_painc18",
        MonsterFrameLine {
            frame: 148,
            next: "zombie_run1",
            operations: &[],
        },
    ),
    (
        "zombie_paind1",
        MonsterFrameLine {
            frame: 149,
            next: "zombie_paind2",
            operations: &[MonsterOp::Sound {
                path: "zombie/z_pain.wav",
                channel: "voice",
                attenuation: 1,
                comparison: "less",
                chance: -1.0,
            }],
        },
    ),
    (
        "zombie_paind2",
        MonsterFrameLine {
            frame: 150,
            next: "zombie_paind3",
            operations: &[],
        },
    ),
    (
        "zombie_paind3",
        MonsterFrameLine {
            frame: 151,
            next: "zombie_paind4",
            operations: &[],
        },
    ),
    (
        "zombie_paind4",
        MonsterFrameLine {
            frame: 152,
            next: "zombie_paind5",
            operations: &[],
        },
    ),
    (
        "zombie_paind5",
        MonsterFrameLine {
            frame: 153,
            next: "zombie_paind6",
            operations: &[],
        },
    ),
    (
        "zombie_paind6",
        MonsterFrameLine {
            frame: 154,
            next: "zombie_paind7",
            operations: &[],
        },
    ),
    (
        "zombie_paind7",
        MonsterFrameLine {
            frame: 155,
            next: "zombie_paind8",
            operations: &[],
        },
    ),
    (
        "zombie_paind8",
        MonsterFrameLine {
            frame: 156,
            next: "zombie_paind9",
            operations: &[],
        },
    ),
    (
        "zombie_paind9",
        MonsterFrameLine {
            frame: 157,
            next: "zombie_paind10",
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 1,
            }],
        },
    ),
    (
        "zombie_paind10",
        MonsterFrameLine {
            frame: 158,
            next: "zombie_paind11",
            operations: &[],
        },
    ),
    (
        "zombie_paind11",
        MonsterFrameLine {
            frame: 159,
            next: "zombie_paind12",
            operations: &[],
        },
    ),
    (
        "zombie_paind12",
        MonsterFrameLine {
            frame: 160,
            next: "zombie_paind13",
            operations: &[],
        },
    ),
    (
        "zombie_paind13",
        MonsterFrameLine {
            frame: 161,
            next: "zombie_run1",
            operations: &[],
        },
    ),
    (
        "zombie_paine1",
        MonsterFrameLine {
            frame: 162,
            next: "zombie_paine2",
            operations: &[
                MonsterOp::Sound {
                    path: "zombie/z_pain.wav",
                    channel: "voice",
                    attenuation: 1,
                    comparison: "less",
                    chance: -1.0,
                },
                MonsterOp::Action("zombie_paine1"),
            ],
        },
    ),
    (
        "zombie_paine2",
        MonsterFrameLine {
            frame: 163,
            next: "zombie_paine3",
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 8,
            }],
        },
    ),
    (
        "zombie_paine3",
        MonsterFrameLine {
            frame: 164,
            next: "zombie_paine4",
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 5,
            }],
        },
    ),
    (
        "zombie_paine4",
        MonsterFrameLine {
            frame: 165,
            next: "zombie_paine5",
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 3,
            }],
        },
    ),
    (
        "zombie_paine5",
        MonsterFrameLine {
            frame: 166,
            next: "zombie_paine6",
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 1,
            }],
        },
    ),
    (
        "zombie_paine6",
        MonsterFrameLine {
            frame: 167,
            next: "zombie_paine7",
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 2,
            }],
        },
    ),
    (
        "zombie_paine7",
        MonsterFrameLine {
            frame: 168,
            next: "zombie_paine8",
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 1,
            }],
        },
    ),
    (
        "zombie_paine8",
        MonsterFrameLine {
            frame: 169,
            next: "zombie_paine9",
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 1,
            }],
        },
    ),
    (
        "zombie_paine9",
        MonsterFrameLine {
            frame: 170,
            next: "zombie_paine10",
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 2,
            }],
        },
    ),
    (
        "zombie_paine10",
        MonsterFrameLine {
            frame: 171,
            next: "zombie_paine11",
            operations: &[
                MonsterOp::Sound {
                    path: "zombie/z_fall.wav",
                    channel: "body",
                    attenuation: 1,
                    comparison: "less",
                    chance: -1.0,
                },
                MonsterOp::Solid,
            ],
        },
    ),
    (
        "zombie_paine11",
        MonsterFrameLine {
            frame: 172,
            next: "zombie_paine12",
            operations: &[MonsterOp::Action("zombie_paine11")],
        },
    ),
    (
        "zombie_paine12",
        MonsterFrameLine {
            frame: 173,
            next: "zombie_paine13",
            operations: &[MonsterOp::Action("zombie_paine12")],
        },
    ),
    (
        "zombie_paine13",
        MonsterFrameLine {
            frame: 174,
            next: "zombie_paine14",
            operations: &[],
        },
    ),
    (
        "zombie_paine14",
        MonsterFrameLine {
            frame: 175,
            next: "zombie_paine15",
            operations: &[],
        },
    ),
    (
        "zombie_paine15",
        MonsterFrameLine {
            frame: 176,
            next: "zombie_paine16",
            operations: &[],
        },
    ),
    (
        "zombie_paine16",
        MonsterFrameLine {
            frame: 177,
            next: "zombie_paine17",
            operations: &[],
        },
    ),
    (
        "zombie_paine17",
        MonsterFrameLine {
            frame: 178,
            next: "zombie_paine18",
            operations: &[],
        },
    ),
    (
        "zombie_paine18",
        MonsterFrameLine {
            frame: 179,
            next: "zombie_paine19",
            operations: &[],
        },
    ),
    (
        "zombie_paine19",
        MonsterFrameLine {
            frame: 180,
            next: "zombie_paine20",
            operations: &[],
        },
    ),
    (
        "zombie_paine20",
        MonsterFrameLine {
            frame: 181,
            next: "zombie_paine21",
            operations: &[],
        },
    ),
    (
        "zombie_paine21",
        MonsterFrameLine {
            frame: 182,
            next: "zombie_paine22",
            operations: &[],
        },
    ),
    (
        "zombie_paine22",
        MonsterFrameLine {
            frame: 183,
            next: "zombie_paine23",
            operations: &[],
        },
    ),
    (
        "zombie_paine23",
        MonsterFrameLine {
            frame: 184,
            next: "zombie_paine24",
            operations: &[],
        },
    ),
    (
        "zombie_paine24",
        MonsterFrameLine {
            frame: 185,
            next: "zombie_paine25",
            operations: &[],
        },
    ),
    (
        "zombie_paine25",
        MonsterFrameLine {
            frame: 186,
            next: "zombie_paine26",
            operations: &[MonsterOp::Ai {
                mode: "painforward",
                distance: 5,
            }],
        },
    ),
    (
        "zombie_paine26",
        MonsterFrameLine {
            frame: 187,
            next: "zombie_paine27",
            operations: &[MonsterOp::Ai {
                mode: "painforward",
                distance: 3,
            }],
        },
    ),
    (
        "zombie_paine27",
        MonsterFrameLine {
            frame: 188,
            next: "zombie_paine28",
            operations: &[MonsterOp::Ai {
                mode: "painforward",
                distance: 1,
            }],
        },
    ),
    (
        "zombie_paine28",
        MonsterFrameLine {
            frame: 189,
            next: "zombie_paine29",
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 1,
            }],
        },
    ),
    (
        "zombie_paine29",
        MonsterFrameLine {
            frame: 190,
            next: "zombie_paine30",
            operations: &[],
        },
    ),
    (
        "zombie_paine30",
        MonsterFrameLine {
            frame: 191,
            next: "zombie_run1",
            operations: &[],
        },
    ),
    (
        "boss_rise1",
        MonsterFrameLine {
            frame: 0,
            next: "boss_rise2",
            operations: &[MonsterOp::Sound {
                path: "boss1/out1.wav",
                channel: "weapon",
                attenuation: 1,
                comparison: "less",
                chance: -1.0,
            }],
        },
    ),
    (
        "boss_rise2",
        MonsterFrameLine {
            frame: 1,
            next: "boss_rise3",
            operations: &[MonsterOp::Sound {
                path: "boss1/sight1.wav",
                channel: "voice",
                attenuation: 1,
                comparison: "less",
                chance: -1.0,
            }],
        },
    ),
    (
        "boss_rise3",
        MonsterFrameLine {
            frame: 2,
            next: "boss_rise4",
            operations: &[],
        },
    ),
    (
        "boss_rise4",
        MonsterFrameLine {
            frame: 3,
            next: "boss_rise5",
            operations: &[],
        },
    ),
    (
        "boss_rise5",
        MonsterFrameLine {
            frame: 4,
            next: "boss_rise6",
            operations: &[],
        },
    ),
    (
        "boss_rise6",
        MonsterFrameLine {
            frame: 5,
            next: "boss_rise7",
            operations: &[],
        },
    ),
    (
        "boss_rise7",
        MonsterFrameLine {
            frame: 6,
            next: "boss_rise8",
            operations: &[],
        },
    ),
    (
        "boss_rise8",
        MonsterFrameLine {
            frame: 7,
            next: "boss_rise9",
            operations: &[],
        },
    ),
    (
        "boss_rise9",
        MonsterFrameLine {
            frame: 8,
            next: "boss_rise10",
            operations: &[],
        },
    ),
    (
        "boss_rise10",
        MonsterFrameLine {
            frame: 9,
            next: "boss_rise11",
            operations: &[],
        },
    ),
    (
        "boss_rise11",
        MonsterFrameLine {
            frame: 10,
            next: "boss_rise12",
            operations: &[],
        },
    ),
    (
        "boss_rise12",
        MonsterFrameLine {
            frame: 11,
            next: "boss_rise13",
            operations: &[],
        },
    ),
    (
        "boss_rise13",
        MonsterFrameLine {
            frame: 12,
            next: "boss_rise14",
            operations: &[],
        },
    ),
    (
        "boss_rise14",
        MonsterFrameLine {
            frame: 13,
            next: "boss_rise15",
            operations: &[],
        },
    ),
    (
        "boss_rise15",
        MonsterFrameLine {
            frame: 14,
            next: "boss_rise16",
            operations: &[],
        },
    ),
    (
        "boss_rise16",
        MonsterFrameLine {
            frame: 15,
            next: "boss_rise17",
            operations: &[],
        },
    ),
    (
        "boss_rise17",
        MonsterFrameLine {
            frame: 16,
            next: "boss_missile1",
            operations: &[],
        },
    ),
    (
        "boss_idle1",
        MonsterFrameLine {
            frame: 17,
            next: "boss_idle2",
            operations: &[MonsterOp::Action("boss_idle1")],
        },
    ),
    (
        "boss_idle2",
        MonsterFrameLine {
            frame: 18,
            next: "boss_idle3",
            operations: &[MonsterOp::Action("boss_idle2")],
        },
    ),
    (
        "boss_idle3",
        MonsterFrameLine {
            frame: 19,
            next: "boss_idle4",
            operations: &[MonsterOp::Action("boss_idle3")],
        },
    ),
    (
        "boss_idle4",
        MonsterFrameLine {
            frame: 20,
            next: "boss_idle5",
            operations: &[MonsterOp::Action("boss_idle4")],
        },
    ),
    (
        "boss_idle5",
        MonsterFrameLine {
            frame: 21,
            next: "boss_idle6",
            operations: &[MonsterOp::Action("boss_idle5")],
        },
    ),
    (
        "boss_idle6",
        MonsterFrameLine {
            frame: 22,
            next: "boss_idle7",
            operations: &[MonsterOp::Action("boss_idle6")],
        },
    ),
    (
        "boss_idle7",
        MonsterFrameLine {
            frame: 23,
            next: "boss_idle8",
            operations: &[MonsterOp::Action("boss_idle7")],
        },
    ),
    (
        "boss_idle8",
        MonsterFrameLine {
            frame: 24,
            next: "boss_idle9",
            operations: &[MonsterOp::Action("boss_idle8")],
        },
    ),
    (
        "boss_idle9",
        MonsterFrameLine {
            frame: 25,
            next: "boss_idle10",
            operations: &[MonsterOp::Action("boss_idle9")],
        },
    ),
    (
        "boss_idle10",
        MonsterFrameLine {
            frame: 26,
            next: "boss_idle11",
            operations: &[MonsterOp::Action("boss_idle10")],
        },
    ),
    (
        "boss_idle11",
        MonsterFrameLine {
            frame: 27,
            next: "boss_idle12",
            operations: &[MonsterOp::Action("boss_idle11")],
        },
    ),
    (
        "boss_idle12",
        MonsterFrameLine {
            frame: 28,
            next: "boss_idle13",
            operations: &[MonsterOp::Action("boss_idle12")],
        },
    ),
    (
        "boss_idle13",
        MonsterFrameLine {
            frame: 29,
            next: "boss_idle14",
            operations: &[MonsterOp::Action("boss_idle13")],
        },
    ),
    (
        "boss_idle14",
        MonsterFrameLine {
            frame: 30,
            next: "boss_idle15",
            operations: &[MonsterOp::Action("boss_idle14")],
        },
    ),
    (
        "boss_idle15",
        MonsterFrameLine {
            frame: 31,
            next: "boss_idle16",
            operations: &[MonsterOp::Action("boss_idle15")],
        },
    ),
    (
        "boss_idle16",
        MonsterFrameLine {
            frame: 32,
            next: "boss_idle17",
            operations: &[MonsterOp::Action("boss_idle16")],
        },
    ),
    (
        "boss_idle17",
        MonsterFrameLine {
            frame: 33,
            next: "boss_idle18",
            operations: &[MonsterOp::Action("boss_idle17")],
        },
    ),
    (
        "boss_idle18",
        MonsterFrameLine {
            frame: 34,
            next: "boss_idle19",
            operations: &[MonsterOp::Action("boss_idle18")],
        },
    ),
    (
        "boss_idle19",
        MonsterFrameLine {
            frame: 35,
            next: "boss_idle20",
            operations: &[MonsterOp::Action("boss_idle19")],
        },
    ),
    (
        "boss_idle20",
        MonsterFrameLine {
            frame: 36,
            next: "boss_idle21",
            operations: &[MonsterOp::Action("boss_idle20")],
        },
    ),
    (
        "boss_idle21",
        MonsterFrameLine {
            frame: 37,
            next: "boss_idle22",
            operations: &[MonsterOp::Action("boss_idle21")],
        },
    ),
    (
        "boss_idle22",
        MonsterFrameLine {
            frame: 38,
            next: "boss_idle23",
            operations: &[MonsterOp::Action("boss_idle22")],
        },
    ),
    (
        "boss_idle23",
        MonsterFrameLine {
            frame: 39,
            next: "boss_idle24",
            operations: &[MonsterOp::Action("boss_idle23")],
        },
    ),
    (
        "boss_idle24",
        MonsterFrameLine {
            frame: 40,
            next: "boss_idle25",
            operations: &[MonsterOp::Action("boss_idle24")],
        },
    ),
    (
        "boss_idle25",
        MonsterFrameLine {
            frame: 41,
            next: "boss_idle26",
            operations: &[MonsterOp::Action("boss_idle25")],
        },
    ),
    (
        "boss_idle26",
        MonsterFrameLine {
            frame: 42,
            next: "boss_idle27",
            operations: &[MonsterOp::Action("boss_idle26")],
        },
    ),
    (
        "boss_idle27",
        MonsterFrameLine {
            frame: 43,
            next: "boss_idle28",
            operations: &[MonsterOp::Action("boss_idle27")],
        },
    ),
    (
        "boss_idle28",
        MonsterFrameLine {
            frame: 44,
            next: "boss_idle29",
            operations: &[MonsterOp::Action("boss_idle28")],
        },
    ),
    (
        "boss_idle29",
        MonsterFrameLine {
            frame: 45,
            next: "boss_idle30",
            operations: &[MonsterOp::Action("boss_idle29")],
        },
    ),
    (
        "boss_idle30",
        MonsterFrameLine {
            frame: 46,
            next: "boss_idle31",
            operations: &[MonsterOp::Action("boss_idle30")],
        },
    ),
    (
        "boss_idle31",
        MonsterFrameLine {
            frame: 47,
            next: "boss_idle1",
            operations: &[MonsterOp::Action("boss_idle31")],
        },
    ),
    (
        "boss_missile1",
        MonsterFrameLine {
            frame: 57,
            next: "boss_missile2",
            operations: &[MonsterOp::Action("boss_missile1")],
        },
    ),
    (
        "boss_missile2",
        MonsterFrameLine {
            frame: 58,
            next: "boss_missile3",
            operations: &[MonsterOp::Action("boss_missile2")],
        },
    ),
    (
        "boss_missile3",
        MonsterFrameLine {
            frame: 59,
            next: "boss_missile4",
            operations: &[MonsterOp::Action("boss_missile3")],
        },
    ),
    (
        "boss_missile4",
        MonsterFrameLine {
            frame: 60,
            next: "boss_missile5",
            operations: &[MonsterOp::Action("boss_missile4")],
        },
    ),
    (
        "boss_missile5",
        MonsterFrameLine {
            frame: 61,
            next: "boss_missile6",
            operations: &[MonsterOp::Action("boss_missile5")],
        },
    ),
    (
        "boss_missile6",
        MonsterFrameLine {
            frame: 62,
            next: "boss_missile7",
            operations: &[MonsterOp::Action("boss_missile6")],
        },
    ),
    (
        "boss_missile7",
        MonsterFrameLine {
            frame: 63,
            next: "boss_missile8",
            operations: &[MonsterOp::Action("boss_missile7")],
        },
    ),
    (
        "boss_missile8",
        MonsterFrameLine {
            frame: 64,
            next: "boss_missile9",
            operations: &[MonsterOp::Action("boss_missile8")],
        },
    ),
    (
        "boss_missile9",
        MonsterFrameLine {
            frame: 65,
            next: "boss_missile10",
            operations: &[MonsterOp::Action("boss_missile9")],
        },
    ),
    (
        "boss_missile10",
        MonsterFrameLine {
            frame: 66,
            next: "boss_missile11",
            operations: &[MonsterOp::Action("boss_missile10")],
        },
    ),
    (
        "boss_missile11",
        MonsterFrameLine {
            frame: 67,
            next: "boss_missile12",
            operations: &[MonsterOp::Action("boss_missile11")],
        },
    ),
    (
        "boss_missile12",
        MonsterFrameLine {
            frame: 68,
            next: "boss_missile13",
            operations: &[MonsterOp::Action("boss_missile12")],
        },
    ),
    (
        "boss_missile13",
        MonsterFrameLine {
            frame: 69,
            next: "boss_missile14",
            operations: &[MonsterOp::Action("boss_missile13")],
        },
    ),
    (
        "boss_missile14",
        MonsterFrameLine {
            frame: 70,
            next: "boss_missile15",
            operations: &[MonsterOp::Action("boss_missile14")],
        },
    ),
    (
        "boss_missile15",
        MonsterFrameLine {
            frame: 71,
            next: "boss_missile16",
            operations: &[MonsterOp::Action("boss_missile15")],
        },
    ),
    (
        "boss_missile16",
        MonsterFrameLine {
            frame: 72,
            next: "boss_missile17",
            operations: &[MonsterOp::Action("boss_missile16")],
        },
    ),
    (
        "boss_missile17",
        MonsterFrameLine {
            frame: 73,
            next: "boss_missile18",
            operations: &[MonsterOp::Action("boss_missile17")],
        },
    ),
    (
        "boss_missile18",
        MonsterFrameLine {
            frame: 74,
            next: "boss_missile19",
            operations: &[MonsterOp::Action("boss_missile18")],
        },
    ),
    (
        "boss_missile19",
        MonsterFrameLine {
            frame: 75,
            next: "boss_missile20",
            operations: &[MonsterOp::Action("boss_missile19")],
        },
    ),
    (
        "boss_missile20",
        MonsterFrameLine {
            frame: 76,
            next: "boss_missile21",
            operations: &[MonsterOp::Action("boss_missile20")],
        },
    ),
    (
        "boss_missile21",
        MonsterFrameLine {
            frame: 77,
            next: "boss_missile22",
            operations: &[MonsterOp::Action("boss_missile21")],
        },
    ),
    (
        "boss_missile22",
        MonsterFrameLine {
            frame: 78,
            next: "boss_missile23",
            operations: &[MonsterOp::Action("boss_missile22")],
        },
    ),
    (
        "boss_missile23",
        MonsterFrameLine {
            frame: 79,
            next: "boss_missile1",
            operations: &[MonsterOp::Action("boss_missile23")],
        },
    ),
    (
        "boss_shocka1",
        MonsterFrameLine {
            frame: 80,
            next: "boss_shocka2",
            operations: &[],
        },
    ),
    (
        "boss_shocka2",
        MonsterFrameLine {
            frame: 81,
            next: "boss_shocka3",
            operations: &[],
        },
    ),
    (
        "boss_shocka3",
        MonsterFrameLine {
            frame: 82,
            next: "boss_shocka4",
            operations: &[],
        },
    ),
    (
        "boss_shocka4",
        MonsterFrameLine {
            frame: 83,
            next: "boss_shocka5",
            operations: &[],
        },
    ),
    (
        "boss_shocka5",
        MonsterFrameLine {
            frame: 84,
            next: "boss_shocka6",
            operations: &[],
        },
    ),
    (
        "boss_shocka6",
        MonsterFrameLine {
            frame: 85,
            next: "boss_shocka7",
            operations: &[],
        },
    ),
    (
        "boss_shocka7",
        MonsterFrameLine {
            frame: 86,
            next: "boss_shocka8",
            operations: &[],
        },
    ),
    (
        "boss_shocka8",
        MonsterFrameLine {
            frame: 87,
            next: "boss_shocka9",
            operations: &[],
        },
    ),
    (
        "boss_shocka9",
        MonsterFrameLine {
            frame: 88,
            next: "boss_shocka10",
            operations: &[],
        },
    ),
    (
        "boss_shocka10",
        MonsterFrameLine {
            frame: 89,
            next: "boss_missile1",
            operations: &[],
        },
    ),
    (
        "boss_shockb1",
        MonsterFrameLine {
            frame: 90,
            next: "boss_shockb2",
            operations: &[],
        },
    ),
    (
        "boss_shockb2",
        MonsterFrameLine {
            frame: 91,
            next: "boss_shockb3",
            operations: &[],
        },
    ),
    (
        "boss_shockb3",
        MonsterFrameLine {
            frame: 92,
            next: "boss_shockb4",
            operations: &[],
        },
    ),
    (
        "boss_shockb4",
        MonsterFrameLine {
            frame: 93,
            next: "boss_shockb5",
            operations: &[],
        },
    ),
    (
        "boss_shockb5",
        MonsterFrameLine {
            frame: 94,
            next: "boss_shockb6",
            operations: &[],
        },
    ),
    (
        "boss_shockb6",
        MonsterFrameLine {
            frame: 95,
            next: "boss_shockb7",
            operations: &[],
        },
    ),
    (
        "boss_shockb7",
        MonsterFrameLine {
            frame: 90,
            next: "boss_shockb8",
            operations: &[],
        },
    ),
    (
        "boss_shockb8",
        MonsterFrameLine {
            frame: 91,
            next: "boss_shockb9",
            operations: &[],
        },
    ),
    (
        "boss_shockb9",
        MonsterFrameLine {
            frame: 92,
            next: "boss_shockb10",
            operations: &[],
        },
    ),
    (
        "boss_shockb10",
        MonsterFrameLine {
            frame: 93,
            next: "boss_missile1",
            operations: &[],
        },
    ),
    (
        "boss_shockc1",
        MonsterFrameLine {
            frame: 96,
            next: "boss_shockc2",
            operations: &[],
        },
    ),
    (
        "boss_shockc2",
        MonsterFrameLine {
            frame: 97,
            next: "boss_shockc3",
            operations: &[],
        },
    ),
    (
        "boss_shockc3",
        MonsterFrameLine {
            frame: 98,
            next: "boss_shockc4",
            operations: &[],
        },
    ),
    (
        "boss_shockc4",
        MonsterFrameLine {
            frame: 99,
            next: "boss_shockc5",
            operations: &[],
        },
    ),
    (
        "boss_shockc5",
        MonsterFrameLine {
            frame: 100,
            next: "boss_shockc6",
            operations: &[],
        },
    ),
    (
        "boss_shockc6",
        MonsterFrameLine {
            frame: 101,
            next: "boss_shockc7",
            operations: &[],
        },
    ),
    (
        "boss_shockc7",
        MonsterFrameLine {
            frame: 102,
            next: "boss_shockc8",
            operations: &[],
        },
    ),
    (
        "boss_shockc8",
        MonsterFrameLine {
            frame: 103,
            next: "boss_shockc9",
            operations: &[],
        },
    ),
    (
        "boss_shockc9",
        MonsterFrameLine {
            frame: 104,
            next: "boss_shockc10",
            operations: &[],
        },
    ),
    (
        "boss_shockc10",
        MonsterFrameLine {
            frame: 105,
            next: "boss_death1",
            operations: &[],
        },
    ),
    (
        "boss_death1",
        MonsterFrameLine {
            frame: 48,
            next: "boss_death2",
            operations: &[MonsterOp::Sound {
                path: "boss1/death.wav",
                channel: "voice",
                attenuation: 1,
                comparison: "less",
                chance: -1.0,
            }],
        },
    ),
    (
        "boss_death2",
        MonsterFrameLine {
            frame: 49,
            next: "boss_death3",
            operations: &[],
        },
    ),
    (
        "boss_death3",
        MonsterFrameLine {
            frame: 50,
            next: "boss_death4",
            operations: &[],
        },
    ),
    (
        "boss_death4",
        MonsterFrameLine {
            frame: 51,
            next: "boss_death5",
            operations: &[],
        },
    ),
    (
        "boss_death5",
        MonsterFrameLine {
            frame: 52,
            next: "boss_death6",
            operations: &[],
        },
    ),
    (
        "boss_death6",
        MonsterFrameLine {
            frame: 53,
            next: "boss_death7",
            operations: &[],
        },
    ),
    (
        "boss_death7",
        MonsterFrameLine {
            frame: 54,
            next: "boss_death8",
            operations: &[],
        },
    ),
    (
        "boss_death8",
        MonsterFrameLine {
            frame: 55,
            next: "boss_death9",
            operations: &[],
        },
    ),
    (
        "boss_death9",
        MonsterFrameLine {
            frame: 56,
            next: "boss_death10",
            operations: &[
                MonsterOp::Sound {
                    path: "boss1/out1.wav",
                    channel: "body",
                    attenuation: 1,
                    comparison: "less",
                    chance: -1.0,
                },
                MonsterOp::Action("boss_death9"),
            ],
        },
    ),
    (
        "boss_death10",
        MonsterFrameLine {
            frame: 56,
            next: "boss_death10",
            operations: &[MonsterOp::Action("boss_death10")],
        },
    ),
    (
        "tbaby_stand1",
        MonsterFrameLine {
            frame: 0,
            next: "tbaby_stand1",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "tbaby_hang1",
        MonsterFrameLine {
            frame: 0,
            next: "tbaby_hang1",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "tbaby_walk1",
        MonsterFrameLine {
            frame: 0,
            next: "tbaby_walk2",
            operations: &[MonsterOp::Ai {
                mode: "turn",
                distance: 0,
            }],
        },
    ),
    (
        "tbaby_walk2",
        MonsterFrameLine {
            frame: 1,
            next: "tbaby_walk3",
            operations: &[MonsterOp::Ai {
                mode: "turn",
                distance: 0,
            }],
        },
    ),
    (
        "tbaby_walk3",
        MonsterFrameLine {
            frame: 2,
            next: "tbaby_walk4",
            operations: &[MonsterOp::Ai {
                mode: "turn",
                distance: 0,
            }],
        },
    ),
    (
        "tbaby_walk4",
        MonsterFrameLine {
            frame: 3,
            next: "tbaby_walk5",
            operations: &[MonsterOp::Ai {
                mode: "turn",
                distance: 0,
            }],
        },
    ),
    (
        "tbaby_walk5",
        MonsterFrameLine {
            frame: 4,
            next: "tbaby_walk6",
            operations: &[MonsterOp::Ai {
                mode: "turn",
                distance: 0,
            }],
        },
    ),
    (
        "tbaby_walk6",
        MonsterFrameLine {
            frame: 5,
            next: "tbaby_walk7",
            operations: &[MonsterOp::Ai {
                mode: "turn",
                distance: 0,
            }],
        },
    ),
    (
        "tbaby_walk7",
        MonsterFrameLine {
            frame: 6,
            next: "tbaby_walk8",
            operations: &[MonsterOp::Ai {
                mode: "turn",
                distance: 0,
            }],
        },
    ),
    (
        "tbaby_walk8",
        MonsterFrameLine {
            frame: 7,
            next: "tbaby_walk9",
            operations: &[MonsterOp::Ai {
                mode: "turn",
                distance: 0,
            }],
        },
    ),
    (
        "tbaby_walk9",
        MonsterFrameLine {
            frame: 8,
            next: "tbaby_walk10",
            operations: &[MonsterOp::Ai {
                mode: "turn",
                distance: 0,
            }],
        },
    ),
    (
        "tbaby_walk10",
        MonsterFrameLine {
            frame: 9,
            next: "tbaby_walk11",
            operations: &[MonsterOp::Ai {
                mode: "turn",
                distance: 0,
            }],
        },
    ),
    (
        "tbaby_walk11",
        MonsterFrameLine {
            frame: 10,
            next: "tbaby_walk12",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 2,
            }],
        },
    ),
    (
        "tbaby_walk12",
        MonsterFrameLine {
            frame: 11,
            next: "tbaby_walk13",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 2,
            }],
        },
    ),
    (
        "tbaby_walk13",
        MonsterFrameLine {
            frame: 12,
            next: "tbaby_walk14",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 2,
            }],
        },
    ),
    (
        "tbaby_walk14",
        MonsterFrameLine {
            frame: 13,
            next: "tbaby_walk15",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 2,
            }],
        },
    ),
    (
        "tbaby_walk15",
        MonsterFrameLine {
            frame: 14,
            next: "tbaby_walk16",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 2,
            }],
        },
    ),
    (
        "tbaby_walk16",
        MonsterFrameLine {
            frame: 15,
            next: "tbaby_walk17",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 2,
            }],
        },
    ),
    (
        "tbaby_walk17",
        MonsterFrameLine {
            frame: 16,
            next: "tbaby_walk18",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 2,
            }],
        },
    ),
    (
        "tbaby_walk18",
        MonsterFrameLine {
            frame: 17,
            next: "tbaby_walk19",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 2,
            }],
        },
    ),
    (
        "tbaby_walk19",
        MonsterFrameLine {
            frame: 18,
            next: "tbaby_walk20",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 2,
            }],
        },
    ),
    (
        "tbaby_walk20",
        MonsterFrameLine {
            frame: 19,
            next: "tbaby_walk21",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 2,
            }],
        },
    ),
    (
        "tbaby_walk21",
        MonsterFrameLine {
            frame: 20,
            next: "tbaby_walk22",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 2,
            }],
        },
    ),
    (
        "tbaby_walk22",
        MonsterFrameLine {
            frame: 21,
            next: "tbaby_walk23",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 2,
            }],
        },
    ),
    (
        "tbaby_walk23",
        MonsterFrameLine {
            frame: 22,
            next: "tbaby_walk24",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 2,
            }],
        },
    ),
    (
        "tbaby_walk24",
        MonsterFrameLine {
            frame: 23,
            next: "tbaby_walk25",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 2,
            }],
        },
    ),
    (
        "tbaby_walk25",
        MonsterFrameLine {
            frame: 24,
            next: "tbaby_walk1",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 2,
            }],
        },
    ),
    (
        "tbaby_run1",
        MonsterFrameLine {
            frame: 25,
            next: "tbaby_run2",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "tbaby_run2",
        MonsterFrameLine {
            frame: 26,
            next: "tbaby_run3",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "tbaby_run3",
        MonsterFrameLine {
            frame: 27,
            next: "tbaby_run4",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "tbaby_run4",
        MonsterFrameLine {
            frame: 28,
            next: "tbaby_run5",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "tbaby_run5",
        MonsterFrameLine {
            frame: 29,
            next: "tbaby_run6",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "tbaby_run6",
        MonsterFrameLine {
            frame: 30,
            next: "tbaby_run7",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "tbaby_run7",
        MonsterFrameLine {
            frame: 31,
            next: "tbaby_run8",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "tbaby_run8",
        MonsterFrameLine {
            frame: 32,
            next: "tbaby_run9",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "tbaby_run9",
        MonsterFrameLine {
            frame: 33,
            next: "tbaby_run10",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "tbaby_run10",
        MonsterFrameLine {
            frame: 34,
            next: "tbaby_run11",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "tbaby_run11",
        MonsterFrameLine {
            frame: 35,
            next: "tbaby_run12",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 2,
            }],
        },
    ),
    (
        "tbaby_run12",
        MonsterFrameLine {
            frame: 36,
            next: "tbaby_run13",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 2,
            }],
        },
    ),
    (
        "tbaby_run13",
        MonsterFrameLine {
            frame: 37,
            next: "tbaby_run14",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 2,
            }],
        },
    ),
    (
        "tbaby_run14",
        MonsterFrameLine {
            frame: 38,
            next: "tbaby_run15",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 2,
            }],
        },
    ),
    (
        "tbaby_run15",
        MonsterFrameLine {
            frame: 39,
            next: "tbaby_run16",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 2,
            }],
        },
    ),
    (
        "tbaby_run16",
        MonsterFrameLine {
            frame: 40,
            next: "tbaby_run17",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 2,
            }],
        },
    ),
    (
        "tbaby_run17",
        MonsterFrameLine {
            frame: 41,
            next: "tbaby_run18",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 2,
            }],
        },
    ),
    (
        "tbaby_run18",
        MonsterFrameLine {
            frame: 42,
            next: "tbaby_run19",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 2,
            }],
        },
    ),
    (
        "tbaby_run19",
        MonsterFrameLine {
            frame: 43,
            next: "tbaby_run20",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 2,
            }],
        },
    ),
    (
        "tbaby_run20",
        MonsterFrameLine {
            frame: 44,
            next: "tbaby_run21",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 2,
            }],
        },
    ),
    (
        "tbaby_run21",
        MonsterFrameLine {
            frame: 45,
            next: "tbaby_run22",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 2,
            }],
        },
    ),
    (
        "tbaby_run22",
        MonsterFrameLine {
            frame: 46,
            next: "tbaby_run23",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 2,
            }],
        },
    ),
    (
        "tbaby_run23",
        MonsterFrameLine {
            frame: 47,
            next: "tbaby_run24",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 2,
            }],
        },
    ),
    (
        "tbaby_run24",
        MonsterFrameLine {
            frame: 48,
            next: "tbaby_run25",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 2,
            }],
        },
    ),
    (
        "tbaby_run25",
        MonsterFrameLine {
            frame: 49,
            next: "tbaby_run1",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 2,
            }],
        },
    ),
    (
        "tbaby_fly1",
        MonsterFrameLine {
            frame: 56,
            next: "tbaby_fly2",
            operations: &[],
        },
    ),
    (
        "tbaby_fly2",
        MonsterFrameLine {
            frame: 57,
            next: "tbaby_fly3",
            operations: &[],
        },
    ),
    (
        "tbaby_fly3",
        MonsterFrameLine {
            frame: 58,
            next: "tbaby_fly4",
            operations: &[],
        },
    ),
    (
        "tbaby_fly4",
        MonsterFrameLine {
            frame: 59,
            next: "tbaby_fly1",
            operations: &[MonsterOp::Action("tbaby_fly4")],
        },
    ),
    (
        "tbaby_jump1",
        MonsterFrameLine {
            frame: 50,
            next: "tbaby_jump2",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "tbaby_jump2",
        MonsterFrameLine {
            frame: 51,
            next: "tbaby_jump3",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "tbaby_jump3",
        MonsterFrameLine {
            frame: 52,
            next: "tbaby_jump4",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "tbaby_jump4",
        MonsterFrameLine {
            frame: 53,
            next: "tbaby_jump5",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "tbaby_jump5",
        MonsterFrameLine {
            frame: 54,
            next: "tbaby_jump6",
            operations: &[MonsterOp::Action("tbaby_jump5")],
        },
    ),
    (
        "tbaby_jump6",
        MonsterFrameLine {
            frame: 55,
            next: "tbaby_fly1",
            operations: &[],
        },
    ),
    (
        "tbaby_die1",
        MonsterFrameLine {
            frame: 60,
            next: "tbaby_die2",
            operations: &[MonsterOp::Action("tbaby_die1")],
        },
    ),
    (
        "tbaby_die2",
        MonsterFrameLine {
            frame: 60,
            next: "tbaby_run1",
            operations: &[MonsterOp::Action("tbaby_die2")],
        },
    ),
    (
        "hknight_stand1",
        MonsterFrameLine {
            frame: 0,
            next: "hknight_stand2",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "hknight_stand2",
        MonsterFrameLine {
            frame: 1,
            next: "hknight_stand3",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "hknight_stand3",
        MonsterFrameLine {
            frame: 2,
            next: "hknight_stand4",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "hknight_stand4",
        MonsterFrameLine {
            frame: 3,
            next: "hknight_stand5",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "hknight_stand5",
        MonsterFrameLine {
            frame: 4,
            next: "hknight_stand6",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "hknight_stand6",
        MonsterFrameLine {
            frame: 5,
            next: "hknight_stand7",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "hknight_stand7",
        MonsterFrameLine {
            frame: 6,
            next: "hknight_stand8",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "hknight_stand8",
        MonsterFrameLine {
            frame: 7,
            next: "hknight_stand9",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "hknight_stand9",
        MonsterFrameLine {
            frame: 8,
            next: "hknight_stand1",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "hknight_walk1",
        MonsterFrameLine {
            frame: 9,
            next: "hknight_walk2",
            operations: &[MonsterOp::Action("hknight_walk1")],
        },
    ),
    (
        "hknight_walk2",
        MonsterFrameLine {
            frame: 10,
            next: "hknight_walk3",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 5,
            }],
        },
    ),
    (
        "hknight_walk3",
        MonsterFrameLine {
            frame: 11,
            next: "hknight_walk4",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 5,
            }],
        },
    ),
    (
        "hknight_walk4",
        MonsterFrameLine {
            frame: 12,
            next: "hknight_walk5",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 4,
            }],
        },
    ),
    (
        "hknight_walk5",
        MonsterFrameLine {
            frame: 13,
            next: "hknight_walk6",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 4,
            }],
        },
    ),
    (
        "hknight_walk6",
        MonsterFrameLine {
            frame: 14,
            next: "hknight_walk7",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 2,
            }],
        },
    ),
    (
        "hknight_walk7",
        MonsterFrameLine {
            frame: 15,
            next: "hknight_walk8",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 2,
            }],
        },
    ),
    (
        "hknight_walk8",
        MonsterFrameLine {
            frame: 16,
            next: "hknight_walk9",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 3,
            }],
        },
    ),
    (
        "hknight_walk9",
        MonsterFrameLine {
            frame: 17,
            next: "hknight_walk10",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 3,
            }],
        },
    ),
    (
        "hknight_walk10",
        MonsterFrameLine {
            frame: 18,
            next: "hknight_walk11",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 4,
            }],
        },
    ),
    (
        "hknight_walk11",
        MonsterFrameLine {
            frame: 19,
            next: "hknight_walk12",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 3,
            }],
        },
    ),
    (
        "hknight_walk12",
        MonsterFrameLine {
            frame: 20,
            next: "hknight_walk13",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 4,
            }],
        },
    ),
    (
        "hknight_walk13",
        MonsterFrameLine {
            frame: 21,
            next: "hknight_walk14",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 6,
            }],
        },
    ),
    (
        "hknight_walk14",
        MonsterFrameLine {
            frame: 22,
            next: "hknight_walk15",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 2,
            }],
        },
    ),
    (
        "hknight_walk15",
        MonsterFrameLine {
            frame: 23,
            next: "hknight_walk16",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 2,
            }],
        },
    ),
    (
        "hknight_walk16",
        MonsterFrameLine {
            frame: 24,
            next: "hknight_walk17",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 4,
            }],
        },
    ),
    (
        "hknight_walk17",
        MonsterFrameLine {
            frame: 25,
            next: "hknight_walk18",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 3,
            }],
        },
    ),
    (
        "hknight_walk18",
        MonsterFrameLine {
            frame: 26,
            next: "hknight_walk19",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 3,
            }],
        },
    ),
    (
        "hknight_walk19",
        MonsterFrameLine {
            frame: 27,
            next: "hknight_walk20",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 3,
            }],
        },
    ),
    (
        "hknight_walk20",
        MonsterFrameLine {
            frame: 28,
            next: "hknight_walk1",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 2,
            }],
        },
    ),
    (
        "hknight_run1",
        MonsterFrameLine {
            frame: 29,
            next: "hknight_run2",
            operations: &[MonsterOp::Action("hknight_run1")],
        },
    ),
    (
        "hknight_run2",
        MonsterFrameLine {
            frame: 30,
            next: "hknight_run3",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 25,
            }],
        },
    ),
    (
        "hknight_run3",
        MonsterFrameLine {
            frame: 31,
            next: "hknight_run4",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 18,
            }],
        },
    ),
    (
        "hknight_run4",
        MonsterFrameLine {
            frame: 32,
            next: "hknight_run5",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 16,
            }],
        },
    ),
    (
        "hknight_run5",
        MonsterFrameLine {
            frame: 33,
            next: "hknight_run6",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 14,
            }],
        },
    ),
    (
        "hknight_run6",
        MonsterFrameLine {
            frame: 34,
            next: "hknight_run7",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 25,
            }],
        },
    ),
    (
        "hknight_run7",
        MonsterFrameLine {
            frame: 35,
            next: "hknight_run8",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 21,
            }],
        },
    ),
    (
        "hknight_run8",
        MonsterFrameLine {
            frame: 36,
            next: "hknight_run1",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 13,
            }],
        },
    ),
    (
        "hknight_pain1",
        MonsterFrameLine {
            frame: 37,
            next: "hknight_pain2",
            operations: &[MonsterOp::Sound {
                path: "hknight/pain1.wav",
                channel: "voice",
                attenuation: 1,
                comparison: "less",
                chance: -1.0,
            }],
        },
    ),
    (
        "hknight_pain2",
        MonsterFrameLine {
            frame: 38,
            next: "hknight_pain3",
            operations: &[],
        },
    ),
    (
        "hknight_pain3",
        MonsterFrameLine {
            frame: 39,
            next: "hknight_pain4",
            operations: &[],
        },
    ),
    (
        "hknight_pain4",
        MonsterFrameLine {
            frame: 40,
            next: "hknight_pain5",
            operations: &[],
        },
    ),
    (
        "hknight_pain5",
        MonsterFrameLine {
            frame: 41,
            next: "hknight_run1",
            operations: &[],
        },
    ),
    (
        "hknight_die1",
        MonsterFrameLine {
            frame: 42,
            next: "hknight_die2",
            operations: &[MonsterOp::Ai {
                mode: "forward",
                distance: 10,
            }],
        },
    ),
    (
        "hknight_die2",
        MonsterFrameLine {
            frame: 43,
            next: "hknight_die3",
            operations: &[MonsterOp::Ai {
                mode: "forward",
                distance: 8,
            }],
        },
    ),
    (
        "hknight_die3",
        MonsterFrameLine {
            frame: 44,
            next: "hknight_die4",
            operations: &[
                MonsterOp::Solid,
                MonsterOp::Ai {
                    mode: "forward",
                    distance: 7,
                },
            ],
        },
    ),
    (
        "hknight_die4",
        MonsterFrameLine {
            frame: 45,
            next: "hknight_die5",
            operations: &[],
        },
    ),
    (
        "hknight_die5",
        MonsterFrameLine {
            frame: 46,
            next: "hknight_die6",
            operations: &[],
        },
    ),
    (
        "hknight_die6",
        MonsterFrameLine {
            frame: 47,
            next: "hknight_die7",
            operations: &[],
        },
    ),
    (
        "hknight_die7",
        MonsterFrameLine {
            frame: 48,
            next: "hknight_die8",
            operations: &[],
        },
    ),
    (
        "hknight_die8",
        MonsterFrameLine {
            frame: 49,
            next: "hknight_die9",
            operations: &[MonsterOp::Ai {
                mode: "forward",
                distance: 10,
            }],
        },
    ),
    (
        "hknight_die9",
        MonsterFrameLine {
            frame: 50,
            next: "hknight_die10",
            operations: &[MonsterOp::Ai {
                mode: "forward",
                distance: 11,
            }],
        },
    ),
    (
        "hknight_die10",
        MonsterFrameLine {
            frame: 51,
            next: "hknight_die11",
            operations: &[],
        },
    ),
    (
        "hknight_die11",
        MonsterFrameLine {
            frame: 52,
            next: "hknight_die12",
            operations: &[],
        },
    ),
    (
        "hknight_die12",
        MonsterFrameLine {
            frame: 53,
            next: "hknight_die12",
            operations: &[],
        },
    ),
    (
        "hknight_dieb1",
        MonsterFrameLine {
            frame: 54,
            next: "hknight_dieb2",
            operations: &[],
        },
    ),
    (
        "hknight_dieb2",
        MonsterFrameLine {
            frame: 55,
            next: "hknight_dieb3",
            operations: &[],
        },
    ),
    (
        "hknight_dieb3",
        MonsterFrameLine {
            frame: 56,
            next: "hknight_dieb4",
            operations: &[MonsterOp::Solid],
        },
    ),
    (
        "hknight_dieb4",
        MonsterFrameLine {
            frame: 57,
            next: "hknight_dieb5",
            operations: &[],
        },
    ),
    (
        "hknight_dieb5",
        MonsterFrameLine {
            frame: 58,
            next: "hknight_dieb6",
            operations: &[],
        },
    ),
    (
        "hknight_dieb6",
        MonsterFrameLine {
            frame: 59,
            next: "hknight_dieb7",
            operations: &[],
        },
    ),
    (
        "hknight_dieb7",
        MonsterFrameLine {
            frame: 60,
            next: "hknight_dieb8",
            operations: &[],
        },
    ),
    (
        "hknight_dieb8",
        MonsterFrameLine {
            frame: 61,
            next: "hknight_dieb9",
            operations: &[],
        },
    ),
    (
        "hknight_dieb9",
        MonsterFrameLine {
            frame: 62,
            next: "hknight_dieb9",
            operations: &[],
        },
    ),
    (
        "hknight_magica1",
        MonsterFrameLine {
            frame: 79,
            next: "hknight_magica2",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "hknight_magica2",
        MonsterFrameLine {
            frame: 80,
            next: "hknight_magica3",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "hknight_magica3",
        MonsterFrameLine {
            frame: 81,
            next: "hknight_magica4",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "hknight_magica4",
        MonsterFrameLine {
            frame: 82,
            next: "hknight_magica5",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "hknight_magica5",
        MonsterFrameLine {
            frame: 83,
            next: "hknight_magica6",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "hknight_magica6",
        MonsterFrameLine {
            frame: 84,
            next: "hknight_magica7",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "hknight_magica7",
        MonsterFrameLine {
            frame: 85,
            next: "hknight_magica8",
            operations: &[MonsterOp::Action("hknight_magica7")],
        },
    ),
    (
        "hknight_magica8",
        MonsterFrameLine {
            frame: 86,
            next: "hknight_magica9",
            operations: &[MonsterOp::Action("hknight_magica8")],
        },
    ),
    (
        "hknight_magica9",
        MonsterFrameLine {
            frame: 87,
            next: "hknight_magica10",
            operations: &[MonsterOp::Action("hknight_magica9")],
        },
    ),
    (
        "hknight_magica10",
        MonsterFrameLine {
            frame: 88,
            next: "hknight_magica11",
            operations: &[MonsterOp::Action("hknight_magica10")],
        },
    ),
    (
        "hknight_magica11",
        MonsterFrameLine {
            frame: 89,
            next: "hknight_magica12",
            operations: &[MonsterOp::Action("hknight_magica11")],
        },
    ),
    (
        "hknight_magica12",
        MonsterFrameLine {
            frame: 90,
            next: "hknight_magica13",
            operations: &[MonsterOp::Action("hknight_magica12")],
        },
    ),
    (
        "hknight_magica13",
        MonsterFrameLine {
            frame: 91,
            next: "hknight_magica14",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "hknight_magica14",
        MonsterFrameLine {
            frame: 92,
            next: "hknight_run1",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "hknight_magicb1",
        MonsterFrameLine {
            frame: 93,
            next: "hknight_magicb2",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "hknight_magicb2",
        MonsterFrameLine {
            frame: 94,
            next: "hknight_magicb3",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "hknight_magicb3",
        MonsterFrameLine {
            frame: 95,
            next: "hknight_magicb4",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "hknight_magicb4",
        MonsterFrameLine {
            frame: 96,
            next: "hknight_magicb5",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "hknight_magicb5",
        MonsterFrameLine {
            frame: 97,
            next: "hknight_magicb6",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "hknight_magicb6",
        MonsterFrameLine {
            frame: 98,
            next: "hknight_magicb7",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "hknight_magicb7",
        MonsterFrameLine {
            frame: 99,
            next: "hknight_magicb8",
            operations: &[MonsterOp::Action("hknight_magicb7")],
        },
    ),
    (
        "hknight_magicb8",
        MonsterFrameLine {
            frame: 100,
            next: "hknight_magicb9",
            operations: &[MonsterOp::Action("hknight_magicb8")],
        },
    ),
    (
        "hknight_magicb9",
        MonsterFrameLine {
            frame: 101,
            next: "hknight_magicb10",
            operations: &[MonsterOp::Action("hknight_magicb9")],
        },
    ),
    (
        "hknight_magicb10",
        MonsterFrameLine {
            frame: 102,
            next: "hknight_magicb11",
            operations: &[MonsterOp::Action("hknight_magicb10")],
        },
    ),
    (
        "hknight_magicb11",
        MonsterFrameLine {
            frame: 103,
            next: "hknight_magicb12",
            operations: &[MonsterOp::Action("hknight_magicb11")],
        },
    ),
    (
        "hknight_magicb12",
        MonsterFrameLine {
            frame: 104,
            next: "hknight_magicb13",
            operations: &[MonsterOp::Action("hknight_magicb12")],
        },
    ),
    (
        "hknight_magicb13",
        MonsterFrameLine {
            frame: 105,
            next: "hknight_run1",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "hknight_magicc1",
        MonsterFrameLine {
            frame: 155,
            next: "hknight_magicc2",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "hknight_magicc2",
        MonsterFrameLine {
            frame: 156,
            next: "hknight_magicc3",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "hknight_magicc3",
        MonsterFrameLine {
            frame: 157,
            next: "hknight_magicc4",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "hknight_magicc4",
        MonsterFrameLine {
            frame: 158,
            next: "hknight_magicc5",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "hknight_magicc5",
        MonsterFrameLine {
            frame: 159,
            next: "hknight_magicc6",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "hknight_magicc6",
        MonsterFrameLine {
            frame: 160,
            next: "hknight_magicc7",
            operations: &[MonsterOp::Action("hknight_magicc6")],
        },
    ),
    (
        "hknight_magicc7",
        MonsterFrameLine {
            frame: 161,
            next: "hknight_magicc8",
            operations: &[MonsterOp::Action("hknight_magicc7")],
        },
    ),
    (
        "hknight_magicc8",
        MonsterFrameLine {
            frame: 162,
            next: "hknight_magicc9",
            operations: &[MonsterOp::Action("hknight_magicc8")],
        },
    ),
    (
        "hknight_magicc9",
        MonsterFrameLine {
            frame: 163,
            next: "hknight_magicc10",
            operations: &[MonsterOp::Action("hknight_magicc9")],
        },
    ),
    (
        "hknight_magicc10",
        MonsterFrameLine {
            frame: 164,
            next: "hknight_magicc11",
            operations: &[MonsterOp::Action("hknight_magicc10")],
        },
    ),
    (
        "hknight_magicc11",
        MonsterFrameLine {
            frame: 165,
            next: "hknight_run1",
            operations: &[MonsterOp::Action("hknight_magicc11")],
        },
    ),
    (
        "hknight_char_a1",
        MonsterFrameLine {
            frame: 63,
            next: "hknight_char_a2",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 20,
            }],
        },
    ),
    (
        "hknight_char_a2",
        MonsterFrameLine {
            frame: 64,
            next: "hknight_char_a3",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 25,
            }],
        },
    ),
    (
        "hknight_char_a3",
        MonsterFrameLine {
            frame: 65,
            next: "hknight_char_a4",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 18,
            }],
        },
    ),
    (
        "hknight_char_a4",
        MonsterFrameLine {
            frame: 66,
            next: "hknight_char_a5",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 16,
            }],
        },
    ),
    (
        "hknight_char_a5",
        MonsterFrameLine {
            frame: 67,
            next: "hknight_char_a6",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 14,
            }],
        },
    ),
    (
        "hknight_char_a6",
        MonsterFrameLine {
            frame: 68,
            next: "hknight_char_a7",
            operations: &[
                MonsterOp::Ai {
                    mode: "charge",
                    distance: 20,
                },
                MonsterOp::Ai {
                    mode: "melee",
                    distance: 0,
                },
            ],
        },
    ),
    (
        "hknight_char_a7",
        MonsterFrameLine {
            frame: 69,
            next: "hknight_char_a8",
            operations: &[
                MonsterOp::Ai {
                    mode: "charge",
                    distance: 21,
                },
                MonsterOp::Ai {
                    mode: "melee",
                    distance: 0,
                },
            ],
        },
    ),
    (
        "hknight_char_a8",
        MonsterFrameLine {
            frame: 70,
            next: "hknight_char_a9",
            operations: &[
                MonsterOp::Ai {
                    mode: "charge",
                    distance: 13,
                },
                MonsterOp::Ai {
                    mode: "melee",
                    distance: 0,
                },
            ],
        },
    ),
    (
        "hknight_char_a9",
        MonsterFrameLine {
            frame: 71,
            next: "hknight_char_a10",
            operations: &[
                MonsterOp::Ai {
                    mode: "charge",
                    distance: 20,
                },
                MonsterOp::Ai {
                    mode: "melee",
                    distance: 0,
                },
            ],
        },
    ),
    (
        "hknight_char_a10",
        MonsterFrameLine {
            frame: 72,
            next: "hknight_char_a11",
            operations: &[
                MonsterOp::Ai {
                    mode: "charge",
                    distance: 20,
                },
                MonsterOp::Ai {
                    mode: "melee",
                    distance: 0,
                },
            ],
        },
    ),
    (
        "hknight_char_a11",
        MonsterFrameLine {
            frame: 73,
            next: "hknight_char_a12",
            operations: &[
                MonsterOp::Ai {
                    mode: "charge",
                    distance: 18,
                },
                MonsterOp::Ai {
                    mode: "melee",
                    distance: 0,
                },
            ],
        },
    ),
    (
        "hknight_char_a12",
        MonsterFrameLine {
            frame: 74,
            next: "hknight_char_a13",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 16,
            }],
        },
    ),
    (
        "hknight_char_a13",
        MonsterFrameLine {
            frame: 75,
            next: "hknight_char_a14",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 14,
            }],
        },
    ),
    (
        "hknight_char_a14",
        MonsterFrameLine {
            frame: 76,
            next: "hknight_char_a15",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 25,
            }],
        },
    ),
    (
        "hknight_char_a15",
        MonsterFrameLine {
            frame: 77,
            next: "hknight_char_a16",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 21,
            }],
        },
    ),
    (
        "hknight_char_a16",
        MonsterFrameLine {
            frame: 78,
            next: "hknight_run1",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 13,
            }],
        },
    ),
    (
        "hknight_char_b1",
        MonsterFrameLine {
            frame: 106,
            next: "hknight_char_b2",
            operations: &[MonsterOp::Action("hknight_char_b1")],
        },
    ),
    (
        "hknight_char_b2",
        MonsterFrameLine {
            frame: 107,
            next: "hknight_char_b3",
            operations: &[
                MonsterOp::Ai {
                    mode: "charge",
                    distance: 17,
                },
                MonsterOp::Ai {
                    mode: "melee",
                    distance: 0,
                },
            ],
        },
    ),
    (
        "hknight_char_b3",
        MonsterFrameLine {
            frame: 108,
            next: "hknight_char_b4",
            operations: &[
                MonsterOp::Ai {
                    mode: "charge",
                    distance: 12,
                },
                MonsterOp::Ai {
                    mode: "melee",
                    distance: 0,
                },
            ],
        },
    ),
    (
        "hknight_char_b4",
        MonsterFrameLine {
            frame: 109,
            next: "hknight_char_b5",
            operations: &[
                MonsterOp::Ai {
                    mode: "charge",
                    distance: 22,
                },
                MonsterOp::Ai {
                    mode: "melee",
                    distance: 0,
                },
            ],
        },
    ),
    (
        "hknight_char_b5",
        MonsterFrameLine {
            frame: 110,
            next: "hknight_char_b6",
            operations: &[
                MonsterOp::Ai {
                    mode: "charge",
                    distance: 18,
                },
                MonsterOp::Ai {
                    mode: "melee",
                    distance: 0,
                },
            ],
        },
    ),
    (
        "hknight_char_b6",
        MonsterFrameLine {
            frame: 111,
            next: "hknight_char_b1",
            operations: &[
                MonsterOp::Ai {
                    mode: "charge",
                    distance: 8,
                },
                MonsterOp::Ai {
                    mode: "melee",
                    distance: 0,
                },
            ],
        },
    ),
    (
        "hknight_slice1",
        MonsterFrameLine {
            frame: 112,
            next: "hknight_slice2",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 9,
            }],
        },
    ),
    (
        "hknight_slice2",
        MonsterFrameLine {
            frame: 113,
            next: "hknight_slice3",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 6,
            }],
        },
    ),
    (
        "hknight_slice3",
        MonsterFrameLine {
            frame: 114,
            next: "hknight_slice4",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 13,
            }],
        },
    ),
    (
        "hknight_slice4",
        MonsterFrameLine {
            frame: 115,
            next: "hknight_slice5",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 4,
            }],
        },
    ),
    (
        "hknight_slice5",
        MonsterFrameLine {
            frame: 116,
            next: "hknight_slice6",
            operations: &[
                MonsterOp::Ai {
                    mode: "charge",
                    distance: 7,
                },
                MonsterOp::Ai {
                    mode: "melee",
                    distance: 0,
                },
            ],
        },
    ),
    (
        "hknight_slice6",
        MonsterFrameLine {
            frame: 117,
            next: "hknight_slice7",
            operations: &[
                MonsterOp::Ai {
                    mode: "charge",
                    distance: 15,
                },
                MonsterOp::Ai {
                    mode: "melee",
                    distance: 0,
                },
            ],
        },
    ),
    (
        "hknight_slice7",
        MonsterFrameLine {
            frame: 118,
            next: "hknight_slice8",
            operations: &[
                MonsterOp::Ai {
                    mode: "charge",
                    distance: 8,
                },
                MonsterOp::Ai {
                    mode: "melee",
                    distance: 0,
                },
            ],
        },
    ),
    (
        "hknight_slice8",
        MonsterFrameLine {
            frame: 119,
            next: "hknight_slice9",
            operations: &[
                MonsterOp::Ai {
                    mode: "charge",
                    distance: 2,
                },
                MonsterOp::Ai {
                    mode: "melee",
                    distance: 0,
                },
            ],
        },
    ),
    (
        "hknight_slice9",
        MonsterFrameLine {
            frame: 120,
            next: "hknight_slice10",
            operations: &[MonsterOp::Ai {
                mode: "melee",
                distance: 0,
            }],
        },
    ),
    (
        "hknight_slice10",
        MonsterFrameLine {
            frame: 121,
            next: "hknight_run1",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 3,
            }],
        },
    ),
    (
        "hknight_smash1",
        MonsterFrameLine {
            frame: 122,
            next: "hknight_smash2",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 1,
            }],
        },
    ),
    (
        "hknight_smash2",
        MonsterFrameLine {
            frame: 123,
            next: "hknight_smash3",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 13,
            }],
        },
    ),
    (
        "hknight_smash3",
        MonsterFrameLine {
            frame: 124,
            next: "hknight_smash4",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 9,
            }],
        },
    ),
    (
        "hknight_smash4",
        MonsterFrameLine {
            frame: 125,
            next: "hknight_smash5",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 11,
            }],
        },
    ),
    (
        "hknight_smash5",
        MonsterFrameLine {
            frame: 126,
            next: "hknight_smash6",
            operations: &[
                MonsterOp::Ai {
                    mode: "charge",
                    distance: 10,
                },
                MonsterOp::Ai {
                    mode: "melee",
                    distance: 0,
                },
            ],
        },
    ),
    (
        "hknight_smash6",
        MonsterFrameLine {
            frame: 127,
            next: "hknight_smash7",
            operations: &[
                MonsterOp::Ai {
                    mode: "charge",
                    distance: 7,
                },
                MonsterOp::Ai {
                    mode: "melee",
                    distance: 0,
                },
            ],
        },
    ),
    (
        "hknight_smash7",
        MonsterFrameLine {
            frame: 128,
            next: "hknight_smash8",
            operations: &[
                MonsterOp::Ai {
                    mode: "charge",
                    distance: 12,
                },
                MonsterOp::Ai {
                    mode: "melee",
                    distance: 0,
                },
            ],
        },
    ),
    (
        "hknight_smash8",
        MonsterFrameLine {
            frame: 129,
            next: "hknight_smash9",
            operations: &[
                MonsterOp::Ai {
                    mode: "charge",
                    distance: 2,
                },
                MonsterOp::Ai {
                    mode: "melee",
                    distance: 0,
                },
            ],
        },
    ),
    (
        "hknight_smash9",
        MonsterFrameLine {
            frame: 130,
            next: "hknight_smash10",
            operations: &[
                MonsterOp::Ai {
                    mode: "charge",
                    distance: 3,
                },
                MonsterOp::Ai {
                    mode: "melee",
                    distance: 0,
                },
            ],
        },
    ),
    (
        "hknight_smash10",
        MonsterFrameLine {
            frame: 131,
            next: "hknight_smash11",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 0,
            }],
        },
    ),
    (
        "hknight_smash11",
        MonsterFrameLine {
            frame: 132,
            next: "hknight_run1",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 0,
            }],
        },
    ),
    (
        "hknight_watk1",
        MonsterFrameLine {
            frame: 133,
            next: "hknight_watk2",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 2,
            }],
        },
    ),
    (
        "hknight_watk2",
        MonsterFrameLine {
            frame: 134,
            next: "hknight_watk3",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 0,
            }],
        },
    ),
    (
        "hknight_watk3",
        MonsterFrameLine {
            frame: 135,
            next: "hknight_watk4",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 0,
            }],
        },
    ),
    (
        "hknight_watk4",
        MonsterFrameLine {
            frame: 136,
            next: "hknight_watk5",
            operations: &[MonsterOp::Ai {
                mode: "melee",
                distance: 0,
            }],
        },
    ),
    (
        "hknight_watk5",
        MonsterFrameLine {
            frame: 137,
            next: "hknight_watk6",
            operations: &[MonsterOp::Ai {
                mode: "melee",
                distance: 0,
            }],
        },
    ),
    (
        "hknight_watk6",
        MonsterFrameLine {
            frame: 138,
            next: "hknight_watk7",
            operations: &[MonsterOp::Ai {
                mode: "melee",
                distance: 0,
            }],
        },
    ),
    (
        "hknight_watk7",
        MonsterFrameLine {
            frame: 139,
            next: "hknight_watk8",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 1,
            }],
        },
    ),
    (
        "hknight_watk8",
        MonsterFrameLine {
            frame: 140,
            next: "hknight_watk9",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 4,
            }],
        },
    ),
    (
        "hknight_watk9",
        MonsterFrameLine {
            frame: 141,
            next: "hknight_watk10",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 5,
            }],
        },
    ),
    (
        "hknight_watk10",
        MonsterFrameLine {
            frame: 142,
            next: "hknight_watk11",
            operations: &[
                MonsterOp::Ai {
                    mode: "charge",
                    distance: 3,
                },
                MonsterOp::Ai {
                    mode: "melee",
                    distance: 0,
                },
            ],
        },
    ),
    (
        "hknight_watk11",
        MonsterFrameLine {
            frame: 143,
            next: "hknight_watk12",
            operations: &[
                MonsterOp::Ai {
                    mode: "charge",
                    distance: 2,
                },
                MonsterOp::Ai {
                    mode: "melee",
                    distance: 0,
                },
            ],
        },
    ),
    (
        "hknight_watk12",
        MonsterFrameLine {
            frame: 144,
            next: "hknight_watk13",
            operations: &[
                MonsterOp::Ai {
                    mode: "charge",
                    distance: 2,
                },
                MonsterOp::Ai {
                    mode: "melee",
                    distance: 0,
                },
            ],
        },
    ),
    (
        "hknight_watk13",
        MonsterFrameLine {
            frame: 145,
            next: "hknight_watk14",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 0,
            }],
        },
    ),
    (
        "hknight_watk14",
        MonsterFrameLine {
            frame: 146,
            next: "hknight_watk15",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 0,
            }],
        },
    ),
    (
        "hknight_watk15",
        MonsterFrameLine {
            frame: 147,
            next: "hknight_watk16",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 0,
            }],
        },
    ),
    (
        "hknight_watk16",
        MonsterFrameLine {
            frame: 148,
            next: "hknight_watk17",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 1,
            }],
        },
    ),
    (
        "hknight_watk17",
        MonsterFrameLine {
            frame: 149,
            next: "hknight_watk18",
            operations: &[
                MonsterOp::Ai {
                    mode: "charge",
                    distance: 1,
                },
                MonsterOp::Ai {
                    mode: "melee",
                    distance: 0,
                },
            ],
        },
    ),
    (
        "hknight_watk18",
        MonsterFrameLine {
            frame: 150,
            next: "hknight_watk19",
            operations: &[
                MonsterOp::Ai {
                    mode: "charge",
                    distance: 3,
                },
                MonsterOp::Ai {
                    mode: "melee",
                    distance: 0,
                },
            ],
        },
    ),
    (
        "hknight_watk19",
        MonsterFrameLine {
            frame: 151,
            next: "hknight_watk20",
            operations: &[
                MonsterOp::Ai {
                    mode: "charge",
                    distance: 4,
                },
                MonsterOp::Ai {
                    mode: "melee",
                    distance: 0,
                },
            ],
        },
    ),
    (
        "hknight_watk20",
        MonsterFrameLine {
            frame: 152,
            next: "hknight_watk21",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 6,
            }],
        },
    ),
    (
        "hknight_watk21",
        MonsterFrameLine {
            frame: 153,
            next: "hknight_watk22",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 7,
            }],
        },
    ),
    (
        "hknight_watk22",
        MonsterFrameLine {
            frame: 154,
            next: "hknight_run1",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 3,
            }],
        },
    ),
    (
        "f_stand1",
        MonsterFrameLine {
            frame: 39,
            next: "f_stand2",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "f_stand2",
        MonsterFrameLine {
            frame: 40,
            next: "f_stand3",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "f_stand3",
        MonsterFrameLine {
            frame: 41,
            next: "f_stand4",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "f_stand4",
        MonsterFrameLine {
            frame: 42,
            next: "f_stand5",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "f_stand5",
        MonsterFrameLine {
            frame: 43,
            next: "f_stand6",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "f_stand6",
        MonsterFrameLine {
            frame: 44,
            next: "f_stand7",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "f_stand7",
        MonsterFrameLine {
            frame: 45,
            next: "f_stand8",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "f_stand8",
        MonsterFrameLine {
            frame: 46,
            next: "f_stand9",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "f_stand9",
        MonsterFrameLine {
            frame: 47,
            next: "f_stand10",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "f_stand10",
        MonsterFrameLine {
            frame: 48,
            next: "f_stand11",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "f_stand11",
        MonsterFrameLine {
            frame: 49,
            next: "f_stand12",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "f_stand12",
        MonsterFrameLine {
            frame: 50,
            next: "f_stand13",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "f_stand13",
        MonsterFrameLine {
            frame: 51,
            next: "f_stand14",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "f_stand14",
        MonsterFrameLine {
            frame: 52,
            next: "f_stand15",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "f_stand15",
        MonsterFrameLine {
            frame: 53,
            next: "f_stand16",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "f_stand16",
        MonsterFrameLine {
            frame: 54,
            next: "f_stand17",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "f_stand17",
        MonsterFrameLine {
            frame: 55,
            next: "f_stand18",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "f_stand18",
        MonsterFrameLine {
            frame: 56,
            next: "f_stand1",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "f_walk1",
        MonsterFrameLine {
            frame: 39,
            next: "f_walk2",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 8,
            }],
        },
    ),
    (
        "f_walk2",
        MonsterFrameLine {
            frame: 40,
            next: "f_walk3",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 8,
            }],
        },
    ),
    (
        "f_walk3",
        MonsterFrameLine {
            frame: 41,
            next: "f_walk4",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 8,
            }],
        },
    ),
    (
        "f_walk4",
        MonsterFrameLine {
            frame: 42,
            next: "f_walk5",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 8,
            }],
        },
    ),
    (
        "f_walk5",
        MonsterFrameLine {
            frame: 43,
            next: "f_walk6",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 8,
            }],
        },
    ),
    (
        "f_walk6",
        MonsterFrameLine {
            frame: 44,
            next: "f_walk7",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 8,
            }],
        },
    ),
    (
        "f_walk7",
        MonsterFrameLine {
            frame: 45,
            next: "f_walk8",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 8,
            }],
        },
    ),
    (
        "f_walk8",
        MonsterFrameLine {
            frame: 46,
            next: "f_walk9",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 8,
            }],
        },
    ),
    (
        "f_walk9",
        MonsterFrameLine {
            frame: 47,
            next: "f_walk10",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 8,
            }],
        },
    ),
    (
        "f_walk10",
        MonsterFrameLine {
            frame: 48,
            next: "f_walk11",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 8,
            }],
        },
    ),
    (
        "f_walk11",
        MonsterFrameLine {
            frame: 49,
            next: "f_walk12",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 8,
            }],
        },
    ),
    (
        "f_walk12",
        MonsterFrameLine {
            frame: 50,
            next: "f_walk13",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 8,
            }],
        },
    ),
    (
        "f_walk13",
        MonsterFrameLine {
            frame: 51,
            next: "f_walk14",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 8,
            }],
        },
    ),
    (
        "f_walk14",
        MonsterFrameLine {
            frame: 52,
            next: "f_walk15",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 8,
            }],
        },
    ),
    (
        "f_walk15",
        MonsterFrameLine {
            frame: 53,
            next: "f_walk16",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 8,
            }],
        },
    ),
    (
        "f_walk16",
        MonsterFrameLine {
            frame: 54,
            next: "f_walk17",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 8,
            }],
        },
    ),
    (
        "f_walk17",
        MonsterFrameLine {
            frame: 55,
            next: "f_walk18",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 8,
            }],
        },
    ),
    (
        "f_walk18",
        MonsterFrameLine {
            frame: 56,
            next: "f_walk1",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 8,
            }],
        },
    ),
    (
        "f_run1",
        MonsterFrameLine {
            frame: 39,
            next: "f_run2",
            operations: &[
                MonsterOp::Ai {
                    mode: "run",
                    distance: 12,
                },
                MonsterOp::Sound {
                    path: "fish/idle.wav",
                    channel: "voice",
                    attenuation: 1,
                    comparison: "less",
                    chance: 0.5,
                },
            ],
        },
    ),
    (
        "f_run2",
        MonsterFrameLine {
            frame: 41,
            next: "f_run3",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 12,
            }],
        },
    ),
    (
        "f_run3",
        MonsterFrameLine {
            frame: 43,
            next: "f_run4",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 12,
            }],
        },
    ),
    (
        "f_run4",
        MonsterFrameLine {
            frame: 45,
            next: "f_run5",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 12,
            }],
        },
    ),
    (
        "f_run5",
        MonsterFrameLine {
            frame: 47,
            next: "f_run6",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 12,
            }],
        },
    ),
    (
        "f_run6",
        MonsterFrameLine {
            frame: 49,
            next: "f_run7",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 12,
            }],
        },
    ),
    (
        "f_run7",
        MonsterFrameLine {
            frame: 51,
            next: "f_run8",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 12,
            }],
        },
    ),
    (
        "f_run8",
        MonsterFrameLine {
            frame: 53,
            next: "f_run9",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 12,
            }],
        },
    ),
    (
        "f_run9",
        MonsterFrameLine {
            frame: 55,
            next: "f_run1",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 12,
            }],
        },
    ),
    (
        "f_attack1",
        MonsterFrameLine {
            frame: 0,
            next: "f_attack2",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 10,
            }],
        },
    ),
    (
        "f_attack2",
        MonsterFrameLine {
            frame: 1,
            next: "f_attack3",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 10,
            }],
        },
    ),
    (
        "f_attack3",
        MonsterFrameLine {
            frame: 2,
            next: "f_attack4",
            operations: &[MonsterOp::Action("f_attack3")],
        },
    ),
    (
        "f_attack4",
        MonsterFrameLine {
            frame: 3,
            next: "f_attack5",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 10,
            }],
        },
    ),
    (
        "f_attack5",
        MonsterFrameLine {
            frame: 4,
            next: "f_attack6",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 10,
            }],
        },
    ),
    (
        "f_attack6",
        MonsterFrameLine {
            frame: 5,
            next: "f_attack7",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 10,
            }],
        },
    ),
    (
        "f_attack7",
        MonsterFrameLine {
            frame: 6,
            next: "f_attack8",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 10,
            }],
        },
    ),
    (
        "f_attack8",
        MonsterFrameLine {
            frame: 7,
            next: "f_attack9",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 10,
            }],
        },
    ),
    (
        "f_attack9",
        MonsterFrameLine {
            frame: 8,
            next: "f_attack10",
            operations: &[MonsterOp::Action("f_attack9")],
        },
    ),
    (
        "f_attack10",
        MonsterFrameLine {
            frame: 9,
            next: "f_attack11",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 10,
            }],
        },
    ),
    (
        "f_attack11",
        MonsterFrameLine {
            frame: 10,
            next: "f_attack12",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 10,
            }],
        },
    ),
    (
        "f_attack12",
        MonsterFrameLine {
            frame: 11,
            next: "f_attack13",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 10,
            }],
        },
    ),
    (
        "f_attack13",
        MonsterFrameLine {
            frame: 12,
            next: "f_attack14",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 10,
            }],
        },
    ),
    (
        "f_attack14",
        MonsterFrameLine {
            frame: 13,
            next: "f_attack15",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 10,
            }],
        },
    ),
    (
        "f_attack15",
        MonsterFrameLine {
            frame: 14,
            next: "f_attack16",
            operations: &[MonsterOp::Action("f_attack15")],
        },
    ),
    (
        "f_attack16",
        MonsterFrameLine {
            frame: 15,
            next: "f_attack17",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 10,
            }],
        },
    ),
    (
        "f_attack17",
        MonsterFrameLine {
            frame: 16,
            next: "f_attack18",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 10,
            }],
        },
    ),
    (
        "f_attack18",
        MonsterFrameLine {
            frame: 17,
            next: "f_run1",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 10,
            }],
        },
    ),
    (
        "f_death1",
        MonsterFrameLine {
            frame: 18,
            next: "f_death2",
            operations: &[MonsterOp::Sound {
                path: "fish/death.wav",
                channel: "voice",
                attenuation: 1,
                comparison: "less",
                chance: -1.0,
            }],
        },
    ),
    (
        "f_death2",
        MonsterFrameLine {
            frame: 19,
            next: "f_death3",
            operations: &[MonsterOp::Solid],
        },
    ),
    (
        "f_death3",
        MonsterFrameLine {
            frame: 20,
            next: "f_death4",
            operations: &[],
        },
    ),
    (
        "f_death4",
        MonsterFrameLine {
            frame: 21,
            next: "f_death5",
            operations: &[],
        },
    ),
    (
        "f_death5",
        MonsterFrameLine {
            frame: 22,
            next: "f_death6",
            operations: &[],
        },
    ),
    (
        "f_death6",
        MonsterFrameLine {
            frame: 23,
            next: "f_death7",
            operations: &[],
        },
    ),
    (
        "f_death7",
        MonsterFrameLine {
            frame: 24,
            next: "f_death8",
            operations: &[],
        },
    ),
    (
        "f_death8",
        MonsterFrameLine {
            frame: 25,
            next: "f_death9",
            operations: &[],
        },
    ),
    (
        "f_death9",
        MonsterFrameLine {
            frame: 26,
            next: "f_death10",
            operations: &[],
        },
    ),
    (
        "f_death10",
        MonsterFrameLine {
            frame: 27,
            next: "f_death11",
            operations: &[],
        },
    ),
    (
        "f_death11",
        MonsterFrameLine {
            frame: 28,
            next: "f_death12",
            operations: &[],
        },
    ),
    (
        "f_death12",
        MonsterFrameLine {
            frame: 29,
            next: "f_death13",
            operations: &[],
        },
    ),
    (
        "f_death13",
        MonsterFrameLine {
            frame: 30,
            next: "f_death14",
            operations: &[],
        },
    ),
    (
        "f_death14",
        MonsterFrameLine {
            frame: 31,
            next: "f_death15",
            operations: &[],
        },
    ),
    (
        "f_death15",
        MonsterFrameLine {
            frame: 32,
            next: "f_death16",
            operations: &[],
        },
    ),
    (
        "f_death16",
        MonsterFrameLine {
            frame: 33,
            next: "f_death17",
            operations: &[],
        },
    ),
    (
        "f_death17",
        MonsterFrameLine {
            frame: 34,
            next: "f_death18",
            operations: &[],
        },
    ),
    (
        "f_death18",
        MonsterFrameLine {
            frame: 35,
            next: "f_death19",
            operations: &[],
        },
    ),
    (
        "f_death19",
        MonsterFrameLine {
            frame: 36,
            next: "f_death20",
            operations: &[],
        },
    ),
    (
        "f_death20",
        MonsterFrameLine {
            frame: 37,
            next: "f_death21",
            operations: &[],
        },
    ),
    (
        "f_death21",
        MonsterFrameLine {
            frame: 38,
            next: "f_death21",
            operations: &[],
        },
    ),
    (
        "f_pain1",
        MonsterFrameLine {
            frame: 57,
            next: "f_pain2",
            operations: &[],
        },
    ),
    (
        "f_pain2",
        MonsterFrameLine {
            frame: 58,
            next: "f_pain3",
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 6,
            }],
        },
    ),
    (
        "f_pain3",
        MonsterFrameLine {
            frame: 59,
            next: "f_pain4",
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 6,
            }],
        },
    ),
    (
        "f_pain4",
        MonsterFrameLine {
            frame: 60,
            next: "f_pain5",
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 6,
            }],
        },
    ),
    (
        "f_pain5",
        MonsterFrameLine {
            frame: 61,
            next: "f_pain6",
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 6,
            }],
        },
    ),
    (
        "f_pain6",
        MonsterFrameLine {
            frame: 62,
            next: "f_pain7",
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 6,
            }],
        },
    ),
    (
        "f_pain7",
        MonsterFrameLine {
            frame: 63,
            next: "f_pain8",
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 6,
            }],
        },
    ),
    (
        "f_pain8",
        MonsterFrameLine {
            frame: 64,
            next: "f_pain9",
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 6,
            }],
        },
    ),
    (
        "f_pain9",
        MonsterFrameLine {
            frame: 65,
            next: "f_run1",
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 6,
            }],
        },
    ),
    (
        "shal_stand",
        MonsterFrameLine {
            frame: 23,
            next: "shal_stand",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "shal_walk1",
        MonsterFrameLine {
            frame: 24,
            next: "shal_walk2",
            operations: &[
                MonsterOp::Sound {
                    path: "shalrath/idle.wav",
                    channel: "voice",
                    attenuation: 2,
                    comparison: "less",
                    chance: 0.2,
                },
                MonsterOp::Ai {
                    mode: "walk",
                    distance: 6,
                },
            ],
        },
    ),
    (
        "shal_walk2",
        MonsterFrameLine {
            frame: 25,
            next: "shal_walk3",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 4,
            }],
        },
    ),
    (
        "shal_walk3",
        MonsterFrameLine {
            frame: 26,
            next: "shal_walk4",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 0,
            }],
        },
    ),
    (
        "shal_walk4",
        MonsterFrameLine {
            frame: 27,
            next: "shal_walk5",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 0,
            }],
        },
    ),
    (
        "shal_walk5",
        MonsterFrameLine {
            frame: 28,
            next: "shal_walk6",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 0,
            }],
        },
    ),
    (
        "shal_walk6",
        MonsterFrameLine {
            frame: 29,
            next: "shal_walk7",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 0,
            }],
        },
    ),
    (
        "shal_walk7",
        MonsterFrameLine {
            frame: 30,
            next: "shal_walk8",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 5,
            }],
        },
    ),
    (
        "shal_walk8",
        MonsterFrameLine {
            frame: 31,
            next: "shal_walk9",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 6,
            }],
        },
    ),
    (
        "shal_walk9",
        MonsterFrameLine {
            frame: 32,
            next: "shal_walk10",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 5,
            }],
        },
    ),
    (
        "shal_walk10",
        MonsterFrameLine {
            frame: 33,
            next: "shal_walk11",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 0,
            }],
        },
    ),
    (
        "shal_walk11",
        MonsterFrameLine {
            frame: 34,
            next: "shal_walk12",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 4,
            }],
        },
    ),
    (
        "shal_walk12",
        MonsterFrameLine {
            frame: 23,
            next: "shal_walk1",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 5,
            }],
        },
    ),
    (
        "shal_run1",
        MonsterFrameLine {
            frame: 24,
            next: "shal_run2",
            operations: &[
                MonsterOp::Sound {
                    path: "shalrath/idle.wav",
                    channel: "voice",
                    attenuation: 2,
                    comparison: "less",
                    chance: 0.2,
                },
                MonsterOp::Ai {
                    mode: "run",
                    distance: 6,
                },
            ],
        },
    ),
    (
        "shal_run2",
        MonsterFrameLine {
            frame: 25,
            next: "shal_run3",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 4,
            }],
        },
    ),
    (
        "shal_run3",
        MonsterFrameLine {
            frame: 26,
            next: "shal_run4",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 0,
            }],
        },
    ),
    (
        "shal_run4",
        MonsterFrameLine {
            frame: 27,
            next: "shal_run5",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 0,
            }],
        },
    ),
    (
        "shal_run5",
        MonsterFrameLine {
            frame: 28,
            next: "shal_run6",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 0,
            }],
        },
    ),
    (
        "shal_run6",
        MonsterFrameLine {
            frame: 29,
            next: "shal_run7",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 0,
            }],
        },
    ),
    (
        "shal_run7",
        MonsterFrameLine {
            frame: 30,
            next: "shal_run8",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 5,
            }],
        },
    ),
    (
        "shal_run8",
        MonsterFrameLine {
            frame: 31,
            next: "shal_run9",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 6,
            }],
        },
    ),
    (
        "shal_run9",
        MonsterFrameLine {
            frame: 32,
            next: "shal_run10",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 5,
            }],
        },
    ),
    (
        "shal_run10",
        MonsterFrameLine {
            frame: 33,
            next: "shal_run11",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 0,
            }],
        },
    ),
    (
        "shal_run11",
        MonsterFrameLine {
            frame: 34,
            next: "shal_run12",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 4,
            }],
        },
    ),
    (
        "shal_run12",
        MonsterFrameLine {
            frame: 23,
            next: "shal_run1",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 5,
            }],
        },
    ),
    (
        "shal_attack1",
        MonsterFrameLine {
            frame: 0,
            next: "shal_attack2",
            operations: &[
                MonsterOp::Sound {
                    path: "shalrath/attack.wav",
                    channel: "voice",
                    attenuation: 1,
                    comparison: "less",
                    chance: -1.0,
                },
                MonsterOp::Ai {
                    mode: "face",
                    distance: 0,
                },
            ],
        },
    ),
    (
        "shal_attack2",
        MonsterFrameLine {
            frame: 1,
            next: "shal_attack3",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "shal_attack3",
        MonsterFrameLine {
            frame: 2,
            next: "shal_attack4",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "shal_attack4",
        MonsterFrameLine {
            frame: 3,
            next: "shal_attack5",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "shal_attack5",
        MonsterFrameLine {
            frame: 4,
            next: "shal_attack6",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "shal_attack6",
        MonsterFrameLine {
            frame: 5,
            next: "shal_attack7",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "shal_attack7",
        MonsterFrameLine {
            frame: 6,
            next: "shal_attack8",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "shal_attack8",
        MonsterFrameLine {
            frame: 7,
            next: "shal_attack9",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "shal_attack9",
        MonsterFrameLine {
            frame: 8,
            next: "shal_attack10",
            operations: &[MonsterOp::Action("shal_attack9")],
        },
    ),
    (
        "shal_attack10",
        MonsterFrameLine {
            frame: 9,
            next: "shal_attack11",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "shal_attack11",
        MonsterFrameLine {
            frame: 10,
            next: "shal_run1",
            operations: &[],
        },
    ),
    (
        "shal_pain1",
        MonsterFrameLine {
            frame: 11,
            next: "shal_pain2",
            operations: &[],
        },
    ),
    (
        "shal_pain2",
        MonsterFrameLine {
            frame: 12,
            next: "shal_pain3",
            operations: &[],
        },
    ),
    (
        "shal_pain3",
        MonsterFrameLine {
            frame: 13,
            next: "shal_pain4",
            operations: &[],
        },
    ),
    (
        "shal_pain4",
        MonsterFrameLine {
            frame: 14,
            next: "shal_pain5",
            operations: &[],
        },
    ),
    (
        "shal_pain5",
        MonsterFrameLine {
            frame: 15,
            next: "shal_run1",
            operations: &[],
        },
    ),
    (
        "shal_death1",
        MonsterFrameLine {
            frame: 16,
            next: "shal_death2",
            operations: &[],
        },
    ),
    (
        "shal_death2",
        MonsterFrameLine {
            frame: 17,
            next: "shal_death3",
            operations: &[],
        },
    ),
    (
        "shal_death3",
        MonsterFrameLine {
            frame: 18,
            next: "shal_death4",
            operations: &[],
        },
    ),
    (
        "shal_death4",
        MonsterFrameLine {
            frame: 19,
            next: "shal_death5",
            operations: &[],
        },
    ),
    (
        "shal_death5",
        MonsterFrameLine {
            frame: 20,
            next: "shal_death6",
            operations: &[],
        },
    ),
    (
        "shal_death6",
        MonsterFrameLine {
            frame: 21,
            next: "shal_death7",
            operations: &[],
        },
    ),
    (
        "shal_death7",
        MonsterFrameLine {
            frame: 22,
            next: "shal_death7",
            operations: &[],
        },
    ),
    (
        "enf_stand1",
        MonsterFrameLine {
            frame: 0,
            next: "enf_stand2",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "enf_stand2",
        MonsterFrameLine {
            frame: 1,
            next: "enf_stand3",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "enf_stand3",
        MonsterFrameLine {
            frame: 2,
            next: "enf_stand4",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "enf_stand4",
        MonsterFrameLine {
            frame: 3,
            next: "enf_stand5",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "enf_stand5",
        MonsterFrameLine {
            frame: 4,
            next: "enf_stand6",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "enf_stand6",
        MonsterFrameLine {
            frame: 5,
            next: "enf_stand7",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "enf_stand7",
        MonsterFrameLine {
            frame: 6,
            next: "enf_stand1",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "enf_walk1",
        MonsterFrameLine {
            frame: 7,
            next: "enf_walk2",
            operations: &[
                MonsterOp::Sound {
                    path: "enforcer/idle1.wav",
                    channel: "voice",
                    attenuation: 2,
                    comparison: "less",
                    chance: 0.2,
                },
                MonsterOp::Ai {
                    mode: "walk",
                    distance: 2,
                },
            ],
        },
    ),
    (
        "enf_walk2",
        MonsterFrameLine {
            frame: 8,
            next: "enf_walk3",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 4,
            }],
        },
    ),
    (
        "enf_walk3",
        MonsterFrameLine {
            frame: 9,
            next: "enf_walk4",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 4,
            }],
        },
    ),
    (
        "enf_walk4",
        MonsterFrameLine {
            frame: 10,
            next: "enf_walk5",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 3,
            }],
        },
    ),
    (
        "enf_walk5",
        MonsterFrameLine {
            frame: 11,
            next: "enf_walk6",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 1,
            }],
        },
    ),
    (
        "enf_walk6",
        MonsterFrameLine {
            frame: 12,
            next: "enf_walk7",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 2,
            }],
        },
    ),
    (
        "enf_walk7",
        MonsterFrameLine {
            frame: 13,
            next: "enf_walk8",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 2,
            }],
        },
    ),
    (
        "enf_walk8",
        MonsterFrameLine {
            frame: 14,
            next: "enf_walk9",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 1,
            }],
        },
    ),
    (
        "enf_walk9",
        MonsterFrameLine {
            frame: 15,
            next: "enf_walk10",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 2,
            }],
        },
    ),
    (
        "enf_walk10",
        MonsterFrameLine {
            frame: 16,
            next: "enf_walk11",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 4,
            }],
        },
    ),
    (
        "enf_walk11",
        MonsterFrameLine {
            frame: 17,
            next: "enf_walk12",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 4,
            }],
        },
    ),
    (
        "enf_walk12",
        MonsterFrameLine {
            frame: 18,
            next: "enf_walk13",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 1,
            }],
        },
    ),
    (
        "enf_walk13",
        MonsterFrameLine {
            frame: 19,
            next: "enf_walk14",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 2,
            }],
        },
    ),
    (
        "enf_walk14",
        MonsterFrameLine {
            frame: 20,
            next: "enf_walk15",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 3,
            }],
        },
    ),
    (
        "enf_walk15",
        MonsterFrameLine {
            frame: 21,
            next: "enf_walk16",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 4,
            }],
        },
    ),
    (
        "enf_walk16",
        MonsterFrameLine {
            frame: 22,
            next: "enf_walk1",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 2,
            }],
        },
    ),
    (
        "enf_run1",
        MonsterFrameLine {
            frame: 23,
            next: "enf_run2",
            operations: &[
                MonsterOp::Sound {
                    path: "enforcer/idle1.wav",
                    channel: "voice",
                    attenuation: 2,
                    comparison: "less",
                    chance: 0.2,
                },
                MonsterOp::Ai {
                    mode: "run",
                    distance: 18,
                },
            ],
        },
    ),
    (
        "enf_run2",
        MonsterFrameLine {
            frame: 24,
            next: "enf_run3",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 14,
            }],
        },
    ),
    (
        "enf_run3",
        MonsterFrameLine {
            frame: 25,
            next: "enf_run4",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 7,
            }],
        },
    ),
    (
        "enf_run4",
        MonsterFrameLine {
            frame: 26,
            next: "enf_run5",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 12,
            }],
        },
    ),
    (
        "enf_run5",
        MonsterFrameLine {
            frame: 27,
            next: "enf_run6",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 14,
            }],
        },
    ),
    (
        "enf_run6",
        MonsterFrameLine {
            frame: 28,
            next: "enf_run7",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 14,
            }],
        },
    ),
    (
        "enf_run7",
        MonsterFrameLine {
            frame: 29,
            next: "enf_run8",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 7,
            }],
        },
    ),
    (
        "enf_run8",
        MonsterFrameLine {
            frame: 30,
            next: "enf_run1",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 11,
            }],
        },
    ),
    (
        "enf_atk1",
        MonsterFrameLine {
            frame: 31,
            next: "enf_atk2",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "enf_atk2",
        MonsterFrameLine {
            frame: 32,
            next: "enf_atk3",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "enf_atk3",
        MonsterFrameLine {
            frame: 33,
            next: "enf_atk4",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "enf_atk4",
        MonsterFrameLine {
            frame: 34,
            next: "enf_atk5",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "enf_atk5",
        MonsterFrameLine {
            frame: 35,
            next: "enf_atk6",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "enf_atk6",
        MonsterFrameLine {
            frame: 36,
            next: "enf_atk7",
            operations: &[MonsterOp::Action("enf_atk6")],
        },
    ),
    (
        "enf_atk7",
        MonsterFrameLine {
            frame: 37,
            next: "enf_atk8",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "enf_atk8",
        MonsterFrameLine {
            frame: 38,
            next: "enf_atk9",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "enf_atk9",
        MonsterFrameLine {
            frame: 35,
            next: "enf_atk10",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "enf_atk10",
        MonsterFrameLine {
            frame: 36,
            next: "enf_atk11",
            operations: &[MonsterOp::Action("enf_atk10")],
        },
    ),
    (
        "enf_atk11",
        MonsterFrameLine {
            frame: 37,
            next: "enf_atk12",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "enf_atk12",
        MonsterFrameLine {
            frame: 38,
            next: "enf_atk13",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "enf_atk13",
        MonsterFrameLine {
            frame: 39,
            next: "enf_atk14",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "enf_atk14",
        MonsterFrameLine {
            frame: 40,
            next: "enf_run1",
            operations: &[
                MonsterOp::Ai {
                    mode: "face",
                    distance: 0,
                },
                MonsterOp::Action("enf_atk14"),
            ],
        },
    ),
    (
        "enf_paina1",
        MonsterFrameLine {
            frame: 66,
            next: "enf_paina2",
            operations: &[],
        },
    ),
    (
        "enf_paina2",
        MonsterFrameLine {
            frame: 67,
            next: "enf_paina3",
            operations: &[],
        },
    ),
    (
        "enf_paina3",
        MonsterFrameLine {
            frame: 68,
            next: "enf_paina4",
            operations: &[],
        },
    ),
    (
        "enf_paina4",
        MonsterFrameLine {
            frame: 69,
            next: "enf_run1",
            operations: &[],
        },
    ),
    (
        "enf_painb1",
        MonsterFrameLine {
            frame: 70,
            next: "enf_painb2",
            operations: &[],
        },
    ),
    (
        "enf_painb2",
        MonsterFrameLine {
            frame: 71,
            next: "enf_painb3",
            operations: &[],
        },
    ),
    (
        "enf_painb3",
        MonsterFrameLine {
            frame: 72,
            next: "enf_painb4",
            operations: &[],
        },
    ),
    (
        "enf_painb4",
        MonsterFrameLine {
            frame: 73,
            next: "enf_painb5",
            operations: &[],
        },
    ),
    (
        "enf_painb5",
        MonsterFrameLine {
            frame: 74,
            next: "enf_run1",
            operations: &[],
        },
    ),
    (
        "enf_painc1",
        MonsterFrameLine {
            frame: 75,
            next: "enf_painc2",
            operations: &[],
        },
    ),
    (
        "enf_painc2",
        MonsterFrameLine {
            frame: 76,
            next: "enf_painc3",
            operations: &[],
        },
    ),
    (
        "enf_painc3",
        MonsterFrameLine {
            frame: 77,
            next: "enf_painc4",
            operations: &[],
        },
    ),
    (
        "enf_painc4",
        MonsterFrameLine {
            frame: 78,
            next: "enf_painc5",
            operations: &[],
        },
    ),
    (
        "enf_painc5",
        MonsterFrameLine {
            frame: 79,
            next: "enf_painc6",
            operations: &[],
        },
    ),
    (
        "enf_painc6",
        MonsterFrameLine {
            frame: 80,
            next: "enf_painc7",
            operations: &[],
        },
    ),
    (
        "enf_painc7",
        MonsterFrameLine {
            frame: 81,
            next: "enf_painc8",
            operations: &[],
        },
    ),
    (
        "enf_painc8",
        MonsterFrameLine {
            frame: 82,
            next: "enf_run1",
            operations: &[],
        },
    ),
    (
        "enf_paind1",
        MonsterFrameLine {
            frame: 83,
            next: "enf_paind2",
            operations: &[],
        },
    ),
    (
        "enf_paind2",
        MonsterFrameLine {
            frame: 84,
            next: "enf_paind3",
            operations: &[],
        },
    ),
    (
        "enf_paind3",
        MonsterFrameLine {
            frame: 85,
            next: "enf_paind4",
            operations: &[],
        },
    ),
    (
        "enf_paind4",
        MonsterFrameLine {
            frame: 86,
            next: "enf_paind5",
            operations: &[MonsterOp::Ai {
                mode: "painforward",
                distance: 2,
            }],
        },
    ),
    (
        "enf_paind5",
        MonsterFrameLine {
            frame: 87,
            next: "enf_paind6",
            operations: &[MonsterOp::Ai {
                mode: "painforward",
                distance: 1,
            }],
        },
    ),
    (
        "enf_paind6",
        MonsterFrameLine {
            frame: 88,
            next: "enf_paind7",
            operations: &[],
        },
    ),
    (
        "enf_paind7",
        MonsterFrameLine {
            frame: 89,
            next: "enf_paind8",
            operations: &[],
        },
    ),
    (
        "enf_paind8",
        MonsterFrameLine {
            frame: 90,
            next: "enf_paind9",
            operations: &[],
        },
    ),
    (
        "enf_paind9",
        MonsterFrameLine {
            frame: 91,
            next: "enf_paind10",
            operations: &[],
        },
    ),
    (
        "enf_paind10",
        MonsterFrameLine {
            frame: 92,
            next: "enf_paind11",
            operations: &[],
        },
    ),
    (
        "enf_paind11",
        MonsterFrameLine {
            frame: 93,
            next: "enf_paind12",
            operations: &[MonsterOp::Ai {
                mode: "painforward",
                distance: 1,
            }],
        },
    ),
    (
        "enf_paind12",
        MonsterFrameLine {
            frame: 94,
            next: "enf_paind13",
            operations: &[MonsterOp::Ai {
                mode: "painforward",
                distance: 1,
            }],
        },
    ),
    (
        "enf_paind13",
        MonsterFrameLine {
            frame: 95,
            next: "enf_paind14",
            operations: &[MonsterOp::Ai {
                mode: "painforward",
                distance: 1,
            }],
        },
    ),
    (
        "enf_paind14",
        MonsterFrameLine {
            frame: 96,
            next: "enf_paind15",
            operations: &[],
        },
    ),
    (
        "enf_paind15",
        MonsterFrameLine {
            frame: 97,
            next: "enf_paind16",
            operations: &[],
        },
    ),
    (
        "enf_paind16",
        MonsterFrameLine {
            frame: 98,
            next: "enf_paind17",
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 1,
            }],
        },
    ),
    (
        "enf_paind17",
        MonsterFrameLine {
            frame: 99,
            next: "enf_paind18",
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 1,
            }],
        },
    ),
    (
        "enf_paind18",
        MonsterFrameLine {
            frame: 100,
            next: "enf_paind19",
            operations: &[],
        },
    ),
    (
        "enf_paind19",
        MonsterFrameLine {
            frame: 101,
            next: "enf_run1",
            operations: &[],
        },
    ),
    (
        "enf_die1",
        MonsterFrameLine {
            frame: 41,
            next: "enf_die2",
            operations: &[],
        },
    ),
    (
        "enf_die2",
        MonsterFrameLine {
            frame: 42,
            next: "enf_die3",
            operations: &[],
        },
    ),
    (
        "enf_die3",
        MonsterFrameLine {
            frame: 43,
            next: "enf_die4",
            operations: &[MonsterOp::Solid, MonsterOp::Action("enf_die3")],
        },
    ),
    (
        "enf_die4",
        MonsterFrameLine {
            frame: 44,
            next: "enf_die5",
            operations: &[MonsterOp::Ai {
                mode: "forward",
                distance: 14,
            }],
        },
    ),
    (
        "enf_die5",
        MonsterFrameLine {
            frame: 45,
            next: "enf_die6",
            operations: &[MonsterOp::Ai {
                mode: "forward",
                distance: 2,
            }],
        },
    ),
    (
        "enf_die6",
        MonsterFrameLine {
            frame: 46,
            next: "enf_die7",
            operations: &[],
        },
    ),
    (
        "enf_die7",
        MonsterFrameLine {
            frame: 47,
            next: "enf_die8",
            operations: &[],
        },
    ),
    (
        "enf_die8",
        MonsterFrameLine {
            frame: 48,
            next: "enf_die9",
            operations: &[],
        },
    ),
    (
        "enf_die9",
        MonsterFrameLine {
            frame: 49,
            next: "enf_die10",
            operations: &[MonsterOp::Ai {
                mode: "forward",
                distance: 3,
            }],
        },
    ),
    (
        "enf_die10",
        MonsterFrameLine {
            frame: 50,
            next: "enf_die11",
            operations: &[MonsterOp::Ai {
                mode: "forward",
                distance: 5,
            }],
        },
    ),
    (
        "enf_die11",
        MonsterFrameLine {
            frame: 51,
            next: "enf_die12",
            operations: &[MonsterOp::Ai {
                mode: "forward",
                distance: 5,
            }],
        },
    ),
    (
        "enf_die12",
        MonsterFrameLine {
            frame: 52,
            next: "enf_die13",
            operations: &[MonsterOp::Ai {
                mode: "forward",
                distance: 5,
            }],
        },
    ),
    (
        "enf_die13",
        MonsterFrameLine {
            frame: 53,
            next: "enf_die14",
            operations: &[],
        },
    ),
    (
        "enf_die14",
        MonsterFrameLine {
            frame: 54,
            next: "enf_die14",
            operations: &[],
        },
    ),
    (
        "enf_fdie1",
        MonsterFrameLine {
            frame: 55,
            next: "enf_fdie2",
            operations: &[],
        },
    ),
    (
        "enf_fdie2",
        MonsterFrameLine {
            frame: 56,
            next: "enf_fdie3",
            operations: &[],
        },
    ),
    (
        "enf_fdie3",
        MonsterFrameLine {
            frame: 57,
            next: "enf_fdie4",
            operations: &[MonsterOp::Solid, MonsterOp::Action("enf_fdie3")],
        },
    ),
    (
        "enf_fdie4",
        MonsterFrameLine {
            frame: 58,
            next: "enf_fdie5",
            operations: &[],
        },
    ),
    (
        "enf_fdie5",
        MonsterFrameLine {
            frame: 59,
            next: "enf_fdie6",
            operations: &[],
        },
    ),
    (
        "enf_fdie6",
        MonsterFrameLine {
            frame: 60,
            next: "enf_fdie7",
            operations: &[],
        },
    ),
    (
        "enf_fdie7",
        MonsterFrameLine {
            frame: 61,
            next: "enf_fdie8",
            operations: &[],
        },
    ),
    (
        "enf_fdie8",
        MonsterFrameLine {
            frame: 62,
            next: "enf_fdie9",
            operations: &[],
        },
    ),
    (
        "enf_fdie9",
        MonsterFrameLine {
            frame: 63,
            next: "enf_fdie10",
            operations: &[],
        },
    ),
    (
        "enf_fdie10",
        MonsterFrameLine {
            frame: 64,
            next: "enf_fdie11",
            operations: &[],
        },
    ),
    (
        "enf_fdie11",
        MonsterFrameLine {
            frame: 65,
            next: "enf_fdie11",
            operations: &[],
        },
    ),
    (
        "old_idle1",
        MonsterFrameLine {
            frame: 0,
            next: "old_idle2",
            operations: &[],
        },
    ),
    (
        "old_idle2",
        MonsterFrameLine {
            frame: 1,
            next: "old_idle3",
            operations: &[],
        },
    ),
    (
        "old_idle3",
        MonsterFrameLine {
            frame: 2,
            next: "old_idle4",
            operations: &[],
        },
    ),
    (
        "old_idle4",
        MonsterFrameLine {
            frame: 3,
            next: "old_idle5",
            operations: &[],
        },
    ),
    (
        "old_idle5",
        MonsterFrameLine {
            frame: 4,
            next: "old_idle6",
            operations: &[],
        },
    ),
    (
        "old_idle6",
        MonsterFrameLine {
            frame: 5,
            next: "old_idle7",
            operations: &[],
        },
    ),
    (
        "old_idle7",
        MonsterFrameLine {
            frame: 6,
            next: "old_idle8",
            operations: &[],
        },
    ),
    (
        "old_idle8",
        MonsterFrameLine {
            frame: 7,
            next: "old_idle9",
            operations: &[],
        },
    ),
    (
        "old_idle9",
        MonsterFrameLine {
            frame: 8,
            next: "old_idle10",
            operations: &[],
        },
    ),
    (
        "old_idle10",
        MonsterFrameLine {
            frame: 9,
            next: "old_idle11",
            operations: &[],
        },
    ),
    (
        "old_idle11",
        MonsterFrameLine {
            frame: 10,
            next: "old_idle12",
            operations: &[],
        },
    ),
    (
        "old_idle12",
        MonsterFrameLine {
            frame: 11,
            next: "old_idle13",
            operations: &[],
        },
    ),
    (
        "old_idle13",
        MonsterFrameLine {
            frame: 12,
            next: "old_idle14",
            operations: &[],
        },
    ),
    (
        "old_idle14",
        MonsterFrameLine {
            frame: 13,
            next: "old_idle15",
            operations: &[],
        },
    ),
    (
        "old_idle15",
        MonsterFrameLine {
            frame: 14,
            next: "old_idle16",
            operations: &[],
        },
    ),
    (
        "old_idle16",
        MonsterFrameLine {
            frame: 15,
            next: "old_idle17",
            operations: &[],
        },
    ),
    (
        "old_idle17",
        MonsterFrameLine {
            frame: 16,
            next: "old_idle18",
            operations: &[],
        },
    ),
    (
        "old_idle18",
        MonsterFrameLine {
            frame: 17,
            next: "old_idle19",
            operations: &[],
        },
    ),
    (
        "old_idle19",
        MonsterFrameLine {
            frame: 18,
            next: "old_idle20",
            operations: &[],
        },
    ),
    (
        "old_idle20",
        MonsterFrameLine {
            frame: 19,
            next: "old_idle21",
            operations: &[],
        },
    ),
    (
        "old_idle21",
        MonsterFrameLine {
            frame: 20,
            next: "old_idle22",
            operations: &[],
        },
    ),
    (
        "old_idle22",
        MonsterFrameLine {
            frame: 21,
            next: "old_idle23",
            operations: &[],
        },
    ),
    (
        "old_idle23",
        MonsterFrameLine {
            frame: 22,
            next: "old_idle24",
            operations: &[],
        },
    ),
    (
        "old_idle24",
        MonsterFrameLine {
            frame: 23,
            next: "old_idle25",
            operations: &[],
        },
    ),
    (
        "old_idle25",
        MonsterFrameLine {
            frame: 24,
            next: "old_idle26",
            operations: &[],
        },
    ),
    (
        "old_idle26",
        MonsterFrameLine {
            frame: 25,
            next: "old_idle27",
            operations: &[],
        },
    ),
    (
        "old_idle27",
        MonsterFrameLine {
            frame: 26,
            next: "old_idle28",
            operations: &[],
        },
    ),
    (
        "old_idle28",
        MonsterFrameLine {
            frame: 27,
            next: "old_idle29",
            operations: &[],
        },
    ),
    (
        "old_idle29",
        MonsterFrameLine {
            frame: 28,
            next: "old_idle30",
            operations: &[],
        },
    ),
    (
        "old_idle30",
        MonsterFrameLine {
            frame: 29,
            next: "old_idle31",
            operations: &[],
        },
    ),
    (
        "old_idle31",
        MonsterFrameLine {
            frame: 30,
            next: "old_idle32",
            operations: &[],
        },
    ),
    (
        "old_idle32",
        MonsterFrameLine {
            frame: 31,
            next: "old_idle33",
            operations: &[],
        },
    ),
    (
        "old_idle33",
        MonsterFrameLine {
            frame: 32,
            next: "old_idle34",
            operations: &[],
        },
    ),
    (
        "old_idle34",
        MonsterFrameLine {
            frame: 33,
            next: "old_idle35",
            operations: &[],
        },
    ),
    (
        "old_idle35",
        MonsterFrameLine {
            frame: 34,
            next: "old_idle36",
            operations: &[],
        },
    ),
    (
        "old_idle36",
        MonsterFrameLine {
            frame: 35,
            next: "old_idle37",
            operations: &[],
        },
    ),
    (
        "old_idle37",
        MonsterFrameLine {
            frame: 36,
            next: "old_idle38",
            operations: &[],
        },
    ),
    (
        "old_idle38",
        MonsterFrameLine {
            frame: 37,
            next: "old_idle39",
            operations: &[],
        },
    ),
    (
        "old_idle39",
        MonsterFrameLine {
            frame: 38,
            next: "old_idle40",
            operations: &[],
        },
    ),
    (
        "old_idle40",
        MonsterFrameLine {
            frame: 39,
            next: "old_idle41",
            operations: &[],
        },
    ),
    (
        "old_idle41",
        MonsterFrameLine {
            frame: 40,
            next: "old_idle42",
            operations: &[],
        },
    ),
    (
        "old_idle42",
        MonsterFrameLine {
            frame: 41,
            next: "old_idle43",
            operations: &[],
        },
    ),
    (
        "old_idle43",
        MonsterFrameLine {
            frame: 42,
            next: "old_idle44",
            operations: &[],
        },
    ),
    (
        "old_idle44",
        MonsterFrameLine {
            frame: 43,
            next: "old_idle45",
            operations: &[],
        },
    ),
    (
        "old_idle45",
        MonsterFrameLine {
            frame: 44,
            next: "old_idle46",
            operations: &[],
        },
    ),
    (
        "old_idle46",
        MonsterFrameLine {
            frame: 45,
            next: "old_idle1",
            operations: &[],
        },
    ),
    (
        "old_thrash1",
        MonsterFrameLine {
            frame: 46,
            next: "old_thrash2",
            operations: &[MonsterOp::Lightstyle("m")],
        },
    ),
    (
        "old_thrash2",
        MonsterFrameLine {
            frame: 47,
            next: "old_thrash3",
            operations: &[MonsterOp::Lightstyle("k")],
        },
    ),
    (
        "old_thrash3",
        MonsterFrameLine {
            frame: 48,
            next: "old_thrash4",
            operations: &[MonsterOp::Lightstyle("k")],
        },
    ),
    (
        "old_thrash4",
        MonsterFrameLine {
            frame: 49,
            next: "old_thrash5",
            operations: &[MonsterOp::Lightstyle("i")],
        },
    ),
    (
        "old_thrash5",
        MonsterFrameLine {
            frame: 50,
            next: "old_thrash6",
            operations: &[MonsterOp::Lightstyle("g")],
        },
    ),
    (
        "old_thrash6",
        MonsterFrameLine {
            frame: 51,
            next: "old_thrash7",
            operations: &[MonsterOp::Lightstyle("e")],
        },
    ),
    (
        "old_thrash7",
        MonsterFrameLine {
            frame: 52,
            next: "old_thrash8",
            operations: &[MonsterOp::Lightstyle("c")],
        },
    ),
    (
        "old_thrash8",
        MonsterFrameLine {
            frame: 53,
            next: "old_thrash9",
            operations: &[MonsterOp::Lightstyle("a")],
        },
    ),
    (
        "old_thrash9",
        MonsterFrameLine {
            frame: 54,
            next: "old_thrash10",
            operations: &[MonsterOp::Lightstyle("c")],
        },
    ),
    (
        "old_thrash10",
        MonsterFrameLine {
            frame: 55,
            next: "old_thrash11",
            operations: &[MonsterOp::Lightstyle("e")],
        },
    ),
    (
        "old_thrash11",
        MonsterFrameLine {
            frame: 56,
            next: "old_thrash12",
            operations: &[MonsterOp::Lightstyle("g")],
        },
    ),
    (
        "old_thrash12",
        MonsterFrameLine {
            frame: 57,
            next: "old_thrash13",
            operations: &[MonsterOp::Lightstyle("i")],
        },
    ),
    (
        "old_thrash13",
        MonsterFrameLine {
            frame: 58,
            next: "old_thrash14",
            operations: &[MonsterOp::Lightstyle("k")],
        },
    ),
    (
        "old_thrash14",
        MonsterFrameLine {
            frame: 59,
            next: "old_thrash15",
            operations: &[MonsterOp::Lightstyle("m")],
        },
    ),
    (
        "old_thrash15",
        MonsterFrameLine {
            frame: 60,
            next: "old_thrash16",
            operations: &[
                MonsterOp::Lightstyle("m"),
                MonsterOp::Action("old_thrash15"),
            ],
        },
    ),
    (
        "old_thrash16",
        MonsterFrameLine {
            frame: 61,
            next: "old_thrash17",
            operations: &[MonsterOp::Lightstyle("g")],
        },
    ),
    (
        "old_thrash17",
        MonsterFrameLine {
            frame: 62,
            next: "old_thrash18",
            operations: &[MonsterOp::Lightstyle("c")],
        },
    ),
    (
        "old_thrash18",
        MonsterFrameLine {
            frame: 63,
            next: "old_thrash19",
            operations: &[MonsterOp::Lightstyle("b")],
        },
    ),
    (
        "old_thrash19",
        MonsterFrameLine {
            frame: 64,
            next: "old_thrash20",
            operations: &[MonsterOp::Lightstyle("a")],
        },
    ),
    (
        "old_thrash20",
        MonsterFrameLine {
            frame: 65,
            next: "old_thrash20",
            operations: &[MonsterOp::Action("old_thrash20")],
        },
    ),
];

/// Frame lookup by name.
pub fn monster_frame(name: &str) -> Option<&'static MonsterFrameLine> {
    MONSTER_FRAMES
        .iter()
        .find(|(entry, _)| entry == &name)
        .map(|(_, line)| line)
}

#[cfg(test)]
mod frames_tests {
    use super::*;

    #[test]
    fn table_cases() {
        assert_eq!(MONSTER_FRAMES.len(), 1496);
        let ogre = monster_frame("ogre_stand1").unwrap();
        assert_eq!((ogre.frame, ogre.next), (0, "ogre_stand2"));
        assert_eq!(
            ogre.operations,
            [MonsterOp::Ai {
                mode: "stand",
                distance: 0
            }]
        );
        let run = monster_frame("ogre_run1").unwrap();
        assert_eq!(run.operations.len(), 2);
        let swing = monster_frame("ogre_swing1").unwrap();
        assert!(
            matches!(&swing.operations[1], MonsterOp::Sound { path, chance, .. } if *path == "ogre/ogsawatk.wav" && *chance == -1.0)
        );
        assert_eq!(monster_frame("nope"), None);
        // every next pointer resolves within the table
        let names: std::collections::HashSet<&str> =
            MONSTER_FRAMES.iter().map(|(n, _)| *n).collect();
        for (name, line) in MONSTER_FRAMES {
            assert!(names.contains(line.next));
        }
        // unique names
        assert_eq!(names.len(), MONSTER_FRAMES.len());
    }
}
