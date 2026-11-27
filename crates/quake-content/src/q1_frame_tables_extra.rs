// SPDX-License-Identifier: GPL-2.0-or-later
// NEEDS-LIB-REGISTRATION: add `pub mod q1_frame_tables_extra;` to lib.rs (orchestrator step).
//! Extra Q1 addon frame tables and heavy definition specs. Port of
//! `src/content/q1/addons/monsters/ordinary/{chthon,classic,nightmare,rocket-ogre}.ts`,
//! `src/content/q1/addons/monsters/{demodog-frames,infected/frames,ordinary/army}.ts`,
//! `src/content/q1/addons/monsters/heavy/{lava-man,rune-knight,super-shambler}.ts` and
//! `src/content/q1/missionpacks/monsters/charmed-base.ts` (hipnotic army/dog).
//! Generated from TS exactly; do not edit by hand.

use crate::q1_monster_frames::{MonsterFrameLine, MonsterOp};
use crate::q1_species::Species;

// ---- Shared bounds ----
pub const BOUNDS_HUMAN40: [[f64; 3]; 2] = [[-16.0, -16.0, -24.0], [16.0, 16.0, 40.0]];
pub const BOUNDS_HUMAN32: [[f64; 3]; 2] = [[-16.0, -16.0, -24.0], [16.0, 16.0, 32.0]];
pub const BOUNDS_LARGE64: [[f64; 3]; 2] = [[-32.0, -32.0, -24.0], [32.0, 32.0, 64.0]];
pub const BOUNDS_LARGE40: [[f64; 3]; 2] = [[-32.0, -32.0, -24.0], [32.0, 32.0, 40.0]];

// ---- Chthon (`ordinary/chthon.ts`) ----
// shockz copies shocka frames with a rewired next chain; shocka10/shockb10
// carry the boss_freeze action. Base frames from MONSTER_FRAMES.

/// Chthon shock frames (TS `chthonFrames`).
pub const CHTHON_FRAMES: &[(&str, MonsterFrameLine)] = &[
    (
        "boss_shockz1",
        MonsterFrameLine {
            frame: 80,
            next: "boss_shockz2",
            operations: &[],
        },
    ),
    (
        "boss_shockz2",
        MonsterFrameLine {
            frame: 81,
            next: "boss_shockz3",
            operations: &[],
        },
    ),
    (
        "boss_shockz3",
        MonsterFrameLine {
            frame: 82,
            next: "boss_shockz4",
            operations: &[],
        },
    ),
    (
        "boss_shockz4",
        MonsterFrameLine {
            frame: 83,
            next: "boss_shockz5",
            operations: &[],
        },
    ),
    (
        "boss_shockz5",
        MonsterFrameLine {
            frame: 84,
            next: "boss_shockz6",
            operations: &[],
        },
    ),
    (
        "boss_shockz6",
        MonsterFrameLine {
            frame: 85,
            next: "boss_shockz7",
            operations: &[],
        },
    ),
    (
        "boss_shockz7",
        MonsterFrameLine {
            frame: 86,
            next: "boss_shockz8",
            operations: &[],
        },
    ),
    (
        "boss_shockz8",
        MonsterFrameLine {
            frame: 87,
            next: "boss_shockz9",
            operations: &[],
        },
    ),
    (
        "boss_shockz9",
        MonsterFrameLine {
            frame: 88,
            next: "boss_shockz10",
            operations: &[],
        },
    ),
    (
        "boss_shockz10",
        MonsterFrameLine {
            frame: 89,
            next: "boss_missile1",
            operations: &[],
        },
    ),
    (
        "boss_shocka10",
        MonsterFrameLine {
            frame: 89,
            next: "boss_missile1",
            operations: &[MonsterOp::Action("boss_freeze")],
        },
    ),
    (
        "boss_shockb10",
        MonsterFrameLine {
            frame: 93,
            next: "boss_missile1",
            operations: &[MonsterOp::Action("boss_freeze")],
        },
    ),
];

/// Chthon action names (TS `chthonActions`).
pub const CHTHON_ACTIONS: &[&str] = &["boss_freeze"];

/// BOSS_KILLABLE spawnflag.
pub const BOSS_KILLABLE: i32 = 2;

/// Chthon frame lookup.
pub fn chthon_frame(name: &str) -> Option<&'static MonsterFrameLine> {
    CHTHON_FRAMES
        .iter()
        .find(|(entry, _)| entry == &name)
        .map(|(_, line)| line)
}

// ---- Classic dog species (`ordinary/classic.ts` dogSpecies) ----

/// Dog species used by the ordinary controller (classic/dopa MG1/MG3).
pub const DOG_SPECIES: Species = Species {
    species: "dog",
    kill_string: "$qc_ks_rottweiler",
    classnames: &["monster_dog"],
    model: "dog",
    head: Some("h_dog"),
    health: 25,
    gib_health: -35.0,
    gibs: &["gib3", "gib3", "gib3"],
    bounds: BOUNDS_LARGE64,
    stand: "dog_stand1",
    walk: "dog_walk1",
    run: "dog_run1",
    sight: "dog/dsight.wav",
    missile: Some("dog_leap1"),
    melee: true,
    movement: "walk",
};

/// Army species used by the ordinary controller (`ordinary/army.ts`).
pub const ARMY_SPECIES: Species = Species {
    species: "army",
    kill_string: "$qc_ks_grunt",
    classnames: &["monster_army"],
    model: "soldier",
    head: Some("h_guard"),
    health: 30,
    gib_health: -35.0,
    gibs: &["gib1", "gib2", "gib3"],
    bounds: BOUNDS_HUMAN32,
    stand: "army_stand1",
    walk: "army_walk1",
    run: "army_run1",
    sight: "soldier/sight1.wav",
    missile: Some("army_atk1"),
    melee: false,
    movement: "walk",
};

// ---- Dog frames (`monsters/demodog-frames.ts` dogFrameTable) ----
// The id1 dog and the MG3 explosive dog share one layout; only the
// name prefix differs. `dogFrames` uses prefix `dog`, demodog uses
// `demodog`. Distances and ops are generated exactly as TS.

/// Dog frames, prefix `dog` (TS `dogFrames`).
pub const DOG_FRAMES: &[(&str, MonsterFrameLine)] = &[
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
                MonsterOp::Action("dog_bite"),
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
                MonsterOp::Action("dog_jump"),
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
];

/// Demodog frames, prefix `demodog` (TS `demodogFrames`).
pub const DEMODOG_FRAMES: &[(&str, MonsterFrameLine)] = &[
    (
        "demodog_stand1",
        MonsterFrameLine {
            frame: 69,
            next: "demodog_stand2",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "demodog_stand2",
        MonsterFrameLine {
            frame: 70,
            next: "demodog_stand3",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "demodog_stand3",
        MonsterFrameLine {
            frame: 71,
            next: "demodog_stand4",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "demodog_stand4",
        MonsterFrameLine {
            frame: 72,
            next: "demodog_stand5",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "demodog_stand5",
        MonsterFrameLine {
            frame: 73,
            next: "demodog_stand6",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "demodog_stand6",
        MonsterFrameLine {
            frame: 74,
            next: "demodog_stand7",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "demodog_stand7",
        MonsterFrameLine {
            frame: 75,
            next: "demodog_stand8",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "demodog_stand8",
        MonsterFrameLine {
            frame: 76,
            next: "demodog_stand9",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "demodog_stand9",
        MonsterFrameLine {
            frame: 77,
            next: "demodog_stand1",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "demodog_walk1",
        MonsterFrameLine {
            frame: 78,
            next: "demodog_walk2",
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
        "demodog_walk2",
        MonsterFrameLine {
            frame: 79,
            next: "demodog_walk3",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 8,
            }],
        },
    ),
    (
        "demodog_walk3",
        MonsterFrameLine {
            frame: 80,
            next: "demodog_walk4",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 8,
            }],
        },
    ),
    (
        "demodog_walk4",
        MonsterFrameLine {
            frame: 81,
            next: "demodog_walk5",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 8,
            }],
        },
    ),
    (
        "demodog_walk5",
        MonsterFrameLine {
            frame: 82,
            next: "demodog_walk6",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 8,
            }],
        },
    ),
    (
        "demodog_walk6",
        MonsterFrameLine {
            frame: 83,
            next: "demodog_walk7",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 8,
            }],
        },
    ),
    (
        "demodog_walk7",
        MonsterFrameLine {
            frame: 84,
            next: "demodog_walk8",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 8,
            }],
        },
    ),
    (
        "demodog_walk8",
        MonsterFrameLine {
            frame: 85,
            next: "demodog_walk1",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 8,
            }],
        },
    ),
    (
        "demodog_run1",
        MonsterFrameLine {
            frame: 48,
            next: "demodog_run2",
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
        "demodog_run2",
        MonsterFrameLine {
            frame: 49,
            next: "demodog_run3",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 32,
            }],
        },
    ),
    (
        "demodog_run3",
        MonsterFrameLine {
            frame: 50,
            next: "demodog_run4",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 32,
            }],
        },
    ),
    (
        "demodog_run4",
        MonsterFrameLine {
            frame: 51,
            next: "demodog_run5",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 20,
            }],
        },
    ),
    (
        "demodog_run5",
        MonsterFrameLine {
            frame: 52,
            next: "demodog_run6",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 64,
            }],
        },
    ),
    (
        "demodog_run6",
        MonsterFrameLine {
            frame: 53,
            next: "demodog_run7",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 32,
            }],
        },
    ),
    (
        "demodog_run7",
        MonsterFrameLine {
            frame: 54,
            next: "demodog_run8",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 16,
            }],
        },
    ),
    (
        "demodog_run8",
        MonsterFrameLine {
            frame: 55,
            next: "demodog_run9",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 32,
            }],
        },
    ),
    (
        "demodog_run9",
        MonsterFrameLine {
            frame: 56,
            next: "demodog_run10",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 32,
            }],
        },
    ),
    (
        "demodog_run10",
        MonsterFrameLine {
            frame: 57,
            next: "demodog_run11",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 20,
            }],
        },
    ),
    (
        "demodog_run11",
        MonsterFrameLine {
            frame: 58,
            next: "demodog_run12",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 64,
            }],
        },
    ),
    (
        "demodog_run12",
        MonsterFrameLine {
            frame: 59,
            next: "demodog_run1",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 32,
            }],
        },
    ),
    (
        "demodog_atta1",
        MonsterFrameLine {
            frame: 0,
            next: "demodog_atta2",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 10,
            }],
        },
    ),
    (
        "demodog_atta2",
        MonsterFrameLine {
            frame: 1,
            next: "demodog_atta3",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 10,
            }],
        },
    ),
    (
        "demodog_atta3",
        MonsterFrameLine {
            frame: 2,
            next: "demodog_atta4",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 10,
            }],
        },
    ),
    (
        "demodog_atta4",
        MonsterFrameLine {
            frame: 3,
            next: "demodog_atta5",
            operations: &[
                MonsterOp::Sound {
                    path: "dog/dattack1.wav",
                    channel: "voice",
                    attenuation: 1,
                    comparison: "less",
                    chance: -1.0,
                },
                MonsterOp::Action("demodog_bite"),
            ],
        },
    ),
    (
        "demodog_atta5",
        MonsterFrameLine {
            frame: 4,
            next: "demodog_atta6",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 10,
            }],
        },
    ),
    (
        "demodog_atta6",
        MonsterFrameLine {
            frame: 5,
            next: "demodog_atta7",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 10,
            }],
        },
    ),
    (
        "demodog_atta7",
        MonsterFrameLine {
            frame: 6,
            next: "demodog_atta8",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 10,
            }],
        },
    ),
    (
        "demodog_atta8",
        MonsterFrameLine {
            frame: 7,
            next: "demodog_run1",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 10,
            }],
        },
    ),
    (
        "demodog_leap1",
        MonsterFrameLine {
            frame: 60,
            next: "demodog_leap2",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "demodog_leap2",
        MonsterFrameLine {
            frame: 61,
            next: "demodog_leap3",
            operations: &[
                MonsterOp::Ai {
                    mode: "face",
                    distance: 0,
                },
                MonsterOp::Action("demodog_jump"),
            ],
        },
    ),
    (
        "demodog_leap3",
        MonsterFrameLine {
            frame: 62,
            next: "demodog_leap4",
            operations: &[],
        },
    ),
    (
        "demodog_leap4",
        MonsterFrameLine {
            frame: 63,
            next: "demodog_leap5",
            operations: &[],
        },
    ),
    (
        "demodog_leap5",
        MonsterFrameLine {
            frame: 64,
            next: "demodog_leap6",
            operations: &[],
        },
    ),
    (
        "demodog_leap6",
        MonsterFrameLine {
            frame: 65,
            next: "demodog_leap7",
            operations: &[],
        },
    ),
    (
        "demodog_leap7",
        MonsterFrameLine {
            frame: 66,
            next: "demodog_leap8",
            operations: &[],
        },
    ),
    (
        "demodog_leap8",
        MonsterFrameLine {
            frame: 67,
            next: "demodog_leap9",
            operations: &[],
        },
    ),
    (
        "demodog_leap9",
        MonsterFrameLine {
            frame: 68,
            next: "demodog_leap9",
            operations: &[],
        },
    ),
    (
        "demodog_pain1",
        MonsterFrameLine {
            frame: 26,
            next: "demodog_pain2",
            operations: &[],
        },
    ),
    (
        "demodog_pain2",
        MonsterFrameLine {
            frame: 27,
            next: "demodog_pain3",
            operations: &[],
        },
    ),
    (
        "demodog_pain3",
        MonsterFrameLine {
            frame: 28,
            next: "demodog_pain4",
            operations: &[],
        },
    ),
    (
        "demodog_pain4",
        MonsterFrameLine {
            frame: 29,
            next: "demodog_pain5",
            operations: &[],
        },
    ),
    (
        "demodog_pain5",
        MonsterFrameLine {
            frame: 30,
            next: "demodog_pain6",
            operations: &[],
        },
    ),
    (
        "demodog_pain6",
        MonsterFrameLine {
            frame: 31,
            next: "demodog_run1",
            operations: &[],
        },
    ),
    (
        "demodog_painb1",
        MonsterFrameLine {
            frame: 32,
            next: "demodog_painb2",
            operations: &[],
        },
    ),
    (
        "demodog_painb2",
        MonsterFrameLine {
            frame: 33,
            next: "demodog_painb3",
            operations: &[],
        },
    ),
    (
        "demodog_painb3",
        MonsterFrameLine {
            frame: 34,
            next: "demodog_painb4",
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 4,
            }],
        },
    ),
    (
        "demodog_painb4",
        MonsterFrameLine {
            frame: 35,
            next: "demodog_painb5",
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 12,
            }],
        },
    ),
    (
        "demodog_painb5",
        MonsterFrameLine {
            frame: 36,
            next: "demodog_painb6",
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 12,
            }],
        },
    ),
    (
        "demodog_painb6",
        MonsterFrameLine {
            frame: 37,
            next: "demodog_painb7",
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 2,
            }],
        },
    ),
    (
        "demodog_painb7",
        MonsterFrameLine {
            frame: 38,
            next: "demodog_painb8",
            operations: &[],
        },
    ),
    (
        "demodog_painb8",
        MonsterFrameLine {
            frame: 39,
            next: "demodog_painb9",
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 4,
            }],
        },
    ),
    (
        "demodog_painb9",
        MonsterFrameLine {
            frame: 40,
            next: "demodog_painb10",
            operations: &[],
        },
    ),
    (
        "demodog_painb10",
        MonsterFrameLine {
            frame: 41,
            next: "demodog_painb11",
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 10,
            }],
        },
    ),
    (
        "demodog_painb11",
        MonsterFrameLine {
            frame: 42,
            next: "demodog_painb12",
            operations: &[],
        },
    ),
    (
        "demodog_painb12",
        MonsterFrameLine {
            frame: 43,
            next: "demodog_painb13",
            operations: &[],
        },
    ),
    (
        "demodog_painb13",
        MonsterFrameLine {
            frame: 44,
            next: "demodog_painb14",
            operations: &[],
        },
    ),
    (
        "demodog_painb14",
        MonsterFrameLine {
            frame: 45,
            next: "demodog_painb15",
            operations: &[],
        },
    ),
    (
        "demodog_painb15",
        MonsterFrameLine {
            frame: 46,
            next: "demodog_painb16",
            operations: &[],
        },
    ),
    (
        "demodog_painb16",
        MonsterFrameLine {
            frame: 47,
            next: "demodog_run1",
            operations: &[],
        },
    ),
    (
        "demodog_die1",
        MonsterFrameLine {
            frame: 8,
            next: "demodog_die2",
            operations: &[],
        },
    ),
    (
        "demodog_die2",
        MonsterFrameLine {
            frame: 9,
            next: "demodog_die3",
            operations: &[],
        },
    ),
    (
        "demodog_die3",
        MonsterFrameLine {
            frame: 10,
            next: "demodog_die4",
            operations: &[],
        },
    ),
    (
        "demodog_die4",
        MonsterFrameLine {
            frame: 11,
            next: "demodog_die5",
            operations: &[],
        },
    ),
    (
        "demodog_die5",
        MonsterFrameLine {
            frame: 12,
            next: "demodog_die6",
            operations: &[],
        },
    ),
    (
        "demodog_die6",
        MonsterFrameLine {
            frame: 13,
            next: "demodog_die7",
            operations: &[],
        },
    ),
    (
        "demodog_die7",
        MonsterFrameLine {
            frame: 14,
            next: "demodog_die8",
            operations: &[],
        },
    ),
    (
        "demodog_die8",
        MonsterFrameLine {
            frame: 15,
            next: "demodog_die9",
            operations: &[],
        },
    ),
    (
        "demodog_die9",
        MonsterFrameLine {
            frame: 16,
            next: "demodog_die9",
            operations: &[],
        },
    ),
    (
        "demodog_dieb1",
        MonsterFrameLine {
            frame: 17,
            next: "demodog_dieb2",
            operations: &[],
        },
    ),
    (
        "demodog_dieb2",
        MonsterFrameLine {
            frame: 18,
            next: "demodog_dieb3",
            operations: &[],
        },
    ),
    (
        "demodog_dieb3",
        MonsterFrameLine {
            frame: 19,
            next: "demodog_dieb4",
            operations: &[],
        },
    ),
    (
        "demodog_dieb4",
        MonsterFrameLine {
            frame: 20,
            next: "demodog_dieb5",
            operations: &[],
        },
    ),
    (
        "demodog_dieb5",
        MonsterFrameLine {
            frame: 21,
            next: "demodog_dieb6",
            operations: &[],
        },
    ),
    (
        "demodog_dieb6",
        MonsterFrameLine {
            frame: 22,
            next: "demodog_dieb7",
            operations: &[],
        },
    ),
    (
        "demodog_dieb7",
        MonsterFrameLine {
            frame: 23,
            next: "demodog_dieb8",
            operations: &[],
        },
    ),
    (
        "demodog_dieb8",
        MonsterFrameLine {
            frame: 24,
            next: "demodog_dieb9",
            operations: &[],
        },
    ),
    (
        "demodog_dieb9",
        MonsterFrameLine {
            frame: 25,
            next: "demodog_dieb9",
            operations: &[],
        },
    ),
];

/// Dog frame lookup.
pub fn dog_frame(name: &str) -> Option<&'static MonsterFrameLine> {
    DOG_FRAMES
        .iter()
        .find(|(entry, _)| entry == &name)
        .map(|(_, line)| line)
}
/// Demodog frame lookup.
pub fn demodog_frame(name: &str) -> Option<&'static MonsterFrameLine> {
    DEMODOG_FRAMES
        .iter()
        .find(|(entry, _)| entry == &name)
        .map(|(_, line)| line)
}

/// Classic action names (TS `classicActions` + `armyActions`).
pub const CLASSIC_ACTION_NAMES: &[&str] = &[
    "army_die3",
    "dog_bite",
    "dog_jump",
    "army_fire",
    "army_refire",
];

// ---- Army death frames (`ordinary/classic.ts` armyDeathFrames) ----
// MG1 drops shells at frame 3; MG3 commented every backpack out.

/// Army death frames MG1 (with backpack drop at army_die3 / army_cdie3).
pub const ARMY_DEATH_MG1: &[(&str, MonsterFrameLine)] = &[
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
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 5,
            }],
        },
    ),
    (
        "army_cdie3",
        MonsterFrameLine {
            frame: 20,
            next: "army_cdie4",
            operations: &[
                MonsterOp::Solid,
                MonsterOp::Action("army_die3"),
                MonsterOp::Ai {
                    mode: "pain",
                    distance: 4,
                },
            ],
        },
    ),
    (
        "army_cdie4",
        MonsterFrameLine {
            frame: 21,
            next: "army_cdie5",
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 13,
            }],
        },
    ),
    (
        "army_cdie5",
        MonsterFrameLine {
            frame: 22,
            next: "army_cdie6",
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 3,
            }],
        },
    ),
    (
        "army_cdie6",
        MonsterFrameLine {
            frame: 23,
            next: "army_cdie7",
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 4,
            }],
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
];

// ---- Nightmare (`ordinary/nightmare.ts`) ----
// Frames whose MG3 body runs a statement the id1 frame does not have:
// sham_smash12, ogre_nail1, ogre_nail5 gain one action op.

/// MG3 nightmare override frames.
pub const NIGHTMARE_FRAMES: &[(&str, MonsterFrameLine)] = &[
    (
        "sham_smash12",
        MonsterFrameLine {
            frame: 46,
            next: "sham_run1",
            operations: &[
                MonsterOp::Ai {
                    mode: "charge",
                    distance: 4,
                },
                MonsterOp::Action("sham_smash12"),
            ],
        },
    ),
    (
        "ogre_nail1",
        MonsterFrameLine {
            frame: 61,
            next: "ogre_nail2",
            operations: &[
                MonsterOp::Ai {
                    mode: "face",
                    distance: 0,
                },
                MonsterOp::Action("ogre_nail1"),
            ],
        },
    ),
    (
        "ogre_nail5",
        MonsterFrameLine {
            frame: 64,
            next: "ogre_nail6",
            operations: &[
                MonsterOp::Ai {
                    mode: "face",
                    distance: 0,
                },
                MonsterOp::Action("ogre_nail5"),
            ],
        },
    ),
];

/// Nightmare action names (TS `mg3NightmareActions` keys).
pub const NIGHTMARE_ACTIONS: &[&str] = &[
    "sham_smash12",
    "sham_swingl9",
    "sham_swingr9",
    "sham_magic6",
    "ogre_nail1",
    "ogre_nail4",
    "ogre_nail5",
    "shal_attack9",
];

/// Nightmare frame lookup.
pub fn nightmare_frame(name: &str) -> Option<&'static MonsterFrameLine> {
    NIGHTMARE_FRAMES
        .iter()
        .find(|(entry, _)| entry == &name)
        .map(|(_, line)| line)
}

// ---- Rocket ogre (`ordinary/rocket-ogre.ts`) ----
// Eight ogre frames with sound/action stripped; `rocketOgreFrame`
// re-applies rocket logic at dispatch.

/// Rocket ogre frames (sound/action filtered).
pub const ROCKET_OGRE_FRAMES: &[(&str, MonsterFrameLine)] = &[
    (
        "ogre_stand5",
        MonsterFrameLine {
            frame: 4,
            next: "ogre_stand6",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "ogre_walk3",
        MonsterFrameLine {
            frame: 11,
            next: "ogre_walk4",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 2,
            }],
        },
    ),
    (
        "ogre_run1",
        MonsterFrameLine {
            frame: 25,
            next: "ogre_run2",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 9,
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
        "ogre_nail4",
        MonsterFrameLine {
            frame: 63,
            next: "ogre_nail5",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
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
        "ogre_die3",
        MonsterFrameLine {
            frame: 114,
            next: "ogre_die4",
            operations: &[MonsterOp::Solid],
        },
    ),
    (
        "ogre_bdie3",
        MonsterFrameLine {
            frame: 128,
            next: "ogre_bdie4",
            operations: &[MonsterOp::Solid],
        },
    ),
];

/// Rocket ogre frame names (TS `rocketOgreFrames` keys).
pub const ROCKET_OGRE_NAMES: &[&str] = &[
    "ogre_stand5",
    "ogre_walk3",
    "ogre_run1",
    "ogre_nail1",
    "ogre_nail4",
    "ogre_nail5",
    "ogre_die3",
    "ogre_bdie3",
];

/// Rocket ogre lookup.
pub fn rocket_ogre_frame(name: &str) -> Option<&'static MonsterFrameLine> {
    ROCKET_OGRE_FRAMES
        .iter()
        .find(|(entry, _)| entry == &name)
        .map(|(_, line)| line)
}

// ---- Infected / army frames (`infected/frames.ts`) ----
// Generated with the same `sequence` helper as TS: every AI mode is
// materialized as a MonsterOp::Ai, every addition as its op.
// `army_*` subset is the shared grunt table; `hknight_corpse*` is the
// risen variant.

/// Infected frames (TS `infectedFrames`, 113 rows).
pub const INFECTED_FRAMES: &[(&str, MonsterFrameLine)] = &[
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
                MonsterOp::Action("army_fire"),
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
                MonsterOp::Action("army_refire"),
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
        "hknight_corpse1",
        MonsterFrameLine {
            frame: 53,
            next: "hknight_corpse1_2",
            operations: &[MonsterOp::Solid],
        },
    ),
    (
        "hknight_corpse1_2",
        MonsterFrameLine {
            frame: 53,
            next: "hknight_corpse1_2",
            operations: &[MonsterOp::Action("infected_corpse_hold")],
        },
    ),
    (
        "hknight_corpse1_rise0",
        MonsterFrameLine {
            frame: 53,
            next: "hknight_corpse1_rise1",
            operations: &[MonsterOp::Action("infected_test_rise")],
        },
    ),
    (
        "hknight_corpse2",
        MonsterFrameLine {
            frame: 62,
            next: "hknight_corpse2_2",
            operations: &[MonsterOp::Solid],
        },
    ),
    (
        "hknight_corpse2_2",
        MonsterFrameLine {
            frame: 62,
            next: "hknight_corpse2_2",
            operations: &[MonsterOp::Action("infected_corpse_hold")],
        },
    ),
    (
        "hknight_corpse2_rise0",
        MonsterFrameLine {
            frame: 62,
            next: "hknight_corpse2_rise1",
            operations: &[MonsterOp::Action("infected_test_rise")],
        },
    ),
    (
        "hknight_corpse1_rise1",
        MonsterFrameLine {
            frame: 53,
            next: "hknight_corpse1_rise2",
            operations: &[],
        },
    ),
    (
        "hknight_corpse1_rise2",
        MonsterFrameLine {
            frame: 52,
            next: "hknight_corpse1_rise3",
            operations: &[MonsterOp::Action("infected_rise_pain")],
        },
    ),
    (
        "hknight_corpse1_rise3",
        MonsterFrameLine {
            frame: 51,
            next: "hknight_corpse1_rise4",
            operations: &[],
        },
    ),
    (
        "hknight_corpse1_rise4",
        MonsterFrameLine {
            frame: 50,
            next: "hknight_corpse1_rise5",
            operations: &[MonsterOp::Ai {
                mode: "forward",
                distance: -11,
            }],
        },
    ),
    (
        "hknight_corpse1_rise5",
        MonsterFrameLine {
            frame: 49,
            next: "hknight_corpse1_rise6",
            operations: &[MonsterOp::Ai {
                mode: "forward",
                distance: -10,
            }],
        },
    ),
    (
        "hknight_corpse1_rise6",
        MonsterFrameLine {
            frame: 48,
            next: "hknight_corpse1_rise7",
            operations: &[],
        },
    ),
    (
        "hknight_corpse1_rise7",
        MonsterFrameLine {
            frame: 47,
            next: "hknight_corpse1_rise8",
            operations: &[],
        },
    ),
    (
        "hknight_corpse1_rise8",
        MonsterFrameLine {
            frame: 46,
            next: "hknight_corpse1_rise9",
            operations: &[],
        },
    ),
    (
        "hknight_corpse1_rise9",
        MonsterFrameLine {
            frame: 45,
            next: "hknight_corpse1_rise10",
            operations: &[],
        },
    ),
    (
        "hknight_corpse1_rise10",
        MonsterFrameLine {
            frame: 44,
            next: "hknight_corpse1_rise11",
            operations: &[MonsterOp::Ai {
                mode: "forward",
                distance: -7,
            }],
        },
    ),
    (
        "hknight_corpse1_rise11",
        MonsterFrameLine {
            frame: 43,
            next: "hknight_corpse1_rise12",
            operations: &[MonsterOp::Ai {
                mode: "forward",
                distance: -8,
            }],
        },
    ),
    (
        "hknight_corpse1_rise12",
        MonsterFrameLine {
            frame: 42,
            next: "hknight_corpse1_rise13",
            operations: &[],
        },
    ),
    (
        "hknight_corpse1_rise13",
        MonsterFrameLine {
            frame: 0,
            next: "hknight_corpse1_rise14",
            operations: &[],
        },
    ),
    (
        "hknight_corpse1_rise14",
        MonsterFrameLine {
            frame: 1,
            next: "hknight_run1",
            operations: &[
                MonsterOp::Ai {
                    mode: "forward",
                    distance: -10,
                },
                MonsterOp::Action("infected_resurrect"),
            ],
        },
    ),
    (
        "hknight_corpse2_rise1",
        MonsterFrameLine {
            frame: 62,
            next: "hknight_corpse2_rise2",
            operations: &[],
        },
    ),
    (
        "hknight_corpse2_rise2",
        MonsterFrameLine {
            frame: 61,
            next: "hknight_corpse2_rise3",
            operations: &[MonsterOp::Action("infected_rise_pain")],
        },
    ),
    (
        "hknight_corpse2_rise3",
        MonsterFrameLine {
            frame: 60,
            next: "hknight_corpse2_rise4",
            operations: &[],
        },
    ),
    (
        "hknight_corpse2_rise4",
        MonsterFrameLine {
            frame: 59,
            next: "hknight_corpse2_rise5",
            operations: &[],
        },
    ),
    (
        "hknight_corpse2_rise5",
        MonsterFrameLine {
            frame: 58,
            next: "hknight_corpse2_rise6",
            operations: &[],
        },
    ),
    (
        "hknight_corpse2_rise6",
        MonsterFrameLine {
            frame: 57,
            next: "hknight_corpse2_rise7",
            operations: &[],
        },
    ),
    (
        "hknight_corpse2_rise7",
        MonsterFrameLine {
            frame: 56,
            next: "hknight_corpse2_rise8",
            operations: &[],
        },
    ),
    (
        "hknight_corpse2_rise8",
        MonsterFrameLine {
            frame: 55,
            next: "hknight_corpse2_rise9",
            operations: &[],
        },
    ),
    (
        "hknight_corpse2_rise9",
        MonsterFrameLine {
            frame: 55,
            next: "hknight_corpse2_rise10",
            operations: &[],
        },
    ),
    (
        "hknight_corpse2_rise10",
        MonsterFrameLine {
            frame: 0,
            next: "hknight_corpse2_rise11",
            operations: &[],
        },
    ),
    (
        "hknight_corpse2_rise11",
        MonsterFrameLine {
            frame: 1,
            next: "hknight_run1",
            operations: &[MonsterOp::Action("infected_resurrect")],
        },
    ),
];

/// Infected action names (TS `actions` in infected controller).
pub const INFECTED_ACTIONS: &[&str] = &[
    "army_fire",
    "army_refire",
    "infected_corpse_hold",
    "infected_test_rise",
    "infected_rise_pain",
    "infected_resurrect",
];

/// Army alive frames subset (TS `armyAlive` filter: `army_*` from `infectedFrames`).
pub const ARMY_FRAMES: &[(&str, MonsterFrameLine)] = &[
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
                MonsterOp::Action("army_fire"),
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
                MonsterOp::Action("army_refire"),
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
];

/// Army action names (`armyActions` + horde/no-backpack wrappers).
pub const ARMY_ACTIONS: &[&str] = &[
    "army_fire",
    "army_refire",
    "army_die3",
    "enf_die3",
    "enf_fdie3",
    "ogre_die3",
    "ogre_bdie3",
];

/// Infected frame lookup.
pub fn infected_frame(name: &str) -> Option<&'static MonsterFrameLine> {
    INFECTED_FRAMES
        .iter()
        .find(|(entry, _)| entry == &name)
        .map(|(_, line)| line)
}
/// Army frame lookup.
pub fn army_frame(name: &str) -> Option<&'static MonsterFrameLine> {
    ARMY_FRAMES
        .iter()
        .find(|(entry, _)| entry == &name)
        .map(|(_, line)| line)
}

// ---- Heavy definition specs ----
// `HeavyDefinition` in `heavy/runtime.ts`: spec + frame table + actions.
// Frame tables live in `q1_addon_frames` (LAVAMAN/RKNIGHT/SUPERSHAMBLER);
// here are the spec rows plus hipnotic army/dog (missionpack).

/// Lava man (`heavy/lava-man.ts` `lavaManDefinition` spec).
pub const LAVAMAN_SPECIES: Species = Species {
    species: "lava-man",
    kill_string: "",
    classnames: &["monster_lava_man"],
    model: "lavaman",
    head: None,
    health: 1500,
    gib_health: f64::NEG_INFINITY,
    gibs: &[],
    bounds: BOUNDS_LARGE64,
    stand: "lavaman_idle1",
    walk: "lavaman_walk1",
    run: "lavaman_walk1",
    sight: "",
    missile: Some("lavaman_fire1"),
    melee: true,
    movement: "walk",
};

/// Rune knight (`heavy/rune-knight.ts`).
pub const RUNE_KNIGHT_SPECIES: Species = Species {
    species: "hellknight",
    kill_string: "",
    classnames: &["monster_ranged_knight"],
    model: "rknight",
    head: Some("h_hellkn"),
    health: 250,
    gib_health: -40.0,
    gibs: &["gib1", "gib2", "gib3"],
    bounds: BOUNDS_HUMAN32,
    stand: "rknight_stand1",
    walk: "rknight_walk1",
    run: "rknight_run",
    sight: "",
    missile: Some("rknight_magic"),
    melee: false,
    movement: "walk",
};

/// Super shambler (`heavy/super-shambler.ts`).
pub const SUPER_SHAMBLER_SPECIES: Species = Species {
    species: "shambler",
    kill_string: "",
    classnames: &["monster_super_shambler"],
    model: "shambler_blood",
    head: Some("h_shams"),
    health: 2000,
    gib_health: -60.0,
    gibs: &["gib1", "gib2", "gib3"],
    bounds: BOUNDS_LARGE64,
    stand: "supsham_stand1",
    walk: "supsham_walk1",
    run: "supsham_run1",
    sight: "",
    missile: Some("supsham_melee"),
    melee: true,
    movement: "walk",
};

/// Hipnotic army (`missionpacks/monsters/charmed-base.ts` `hipnoticArmyDefinition`).
pub const HIPNOTIC_ARMY_SPECIES: Species = Species {
    species: "army",
    kill_string: "$qc_ks_grunt",
    classnames: &["monster_army"],
    model: "soldier",
    head: Some("h_guard"),
    health: 30,
    gib_health: -35.0,
    gibs: &["gib1", "gib2", "gib3"],
    bounds: BOUNDS_HUMAN40,
    stand: "army_stand1",
    walk: "army_walk1",
    run: "army_run1",
    sight: "soldier/sight1.wav",
    missile: Some("army_atk1"),
    melee: false,
    movement: "walk",
};

/// Hipnotic dog (`charmed-base.ts` `hipnoticDogDefinition`).
pub const HIPNOTIC_DOG_SPECIES: Species = Species {
    species: "dog",
    kill_string: "$qc_ks_rottweiler",
    classnames: &["monster_dog"],
    model: "dog",
    head: Some("h_dog"),
    health: 25,
    gib_health: -35.0,
    gibs: &["gib3", "gib3", "gib3"],
    bounds: BOUNDS_LARGE40,
    stand: "dog_stand1",
    walk: "dog_walk1",
    run: "dog_run1",
    sight: "dog/dsight.wav",
    missile: Some("dog_leap1"),
    melee: true,
    movement: "walk",
};

/// All heavy/hipnotic definition rows in TS registration order.
pub const HEAVY_DEFINITIONS: &[Species] = &[
    SUPER_SHAMBLER_SPECIES,
    RUNE_KNIGHT_SPECIES,
    LAVAMAN_SPECIES,
    HIPNOTIC_ARMY_SPECIES,
    HIPNOTIC_DOG_SPECIES,
];

/// MG3 heavy classname lookup (`monster_super_shambler`, `monster_ranged_knight`, `monster_lava_man`).
pub fn heavy_species_by_classname(classname: &str) -> Option<&'static Species> {
    HEAVY_DEFINITIONS
        .iter()
        .find(|spec| spec.classnames.contains(&classname))
}

/// Heavy action names per TS `HeavyDefinition.actions`.
pub const LAVAMAN_ACTIONS: &[&str] = &[
    "lavaman_stand",
    "lavaman_walk",
    "lavaman_run",
    "lavaman_missile(1)",
    "lavaman_missile(2)",
    "mg3_lavaman:lavaman_death9",
    "mg3_lavaman:lavaman_death10",
];
pub const RUNE_KNIGHT_ACTIONS: &[&str] = &[
    "rk_idle_sound",
    "rknight_pain_sound",
    "rknight_magic",
    "rknight_run",
    "rknight_melee",
    "mg3_rknight:rknight_magicb6",
    "mg3_rknight:rknight_magicb12",
    "mg3_rknight:rknight_magica8",
    "mg3_rknight:rknight_magicb7",
    "mg3_rknight:rknight_magicc6",
];
pub const SUPER_SHAMBLER_ACTIONS: &[&str] = &[
    "supsham_removechild",
    "SupCastLightning",
    "supsham_melee",
    "supsham_missile",
    "cleanup_orbs",
    "mg3_super_shambler:supsham_smash10",
    "mg3_super_shambler:supsham_smash12",
    "mg3_super_shambler:supsham_swingl7",
    "mg3_super_shambler:supsham_swingr7",
    "mg3_super_shambler:supsham_swingl9",
    "mg3_super_shambler:supsham_swingr9",
    "mg3_super_shambler:supsham_magic1",
    "mg3_super_shambler:supsham_magic3",
    "mg3_super_shambler:supsham_magic_b3",
    "mg3_super_shambler:supsham_magic4",
    "mg3_super_shambler:supsham_magic5",
    "mg3_super_shambler:supsham_magic4b",
];
pub const HIPNOTIC_ARMY_ACTIONS: &[&str] = &[
    "army_fire",
    "grunt:army_atk5",
    "grunt:army_atk7",
    "grunt:army_die3",
    "grunt:army_cdie3",
    "ai_back(3)",
    "ai_back(4)",
    "ai_back(5)",
    "ai_back(13)",
];
pub const HIPNOTIC_DOG_ACTIONS: &[&str] = &["dog_bite", "rottweiler:dog_leap2"];

/// Total frame rows across the extra tables (for audit).
pub fn extra_frame_count() -> usize {
    CHTHON_FRAMES.len()
        + DOG_FRAMES.len()
        + ARMY_DEATH_MG1.len()
        + NIGHTMARE_FRAMES.len()
        + ROCKET_OGRE_FRAMES.len()
        + INFECTED_FRAMES.len()
}

pub const ARMY_DEATH_MG3: &[(&str, MonsterFrameLine)] = &[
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
            operations: &[MonsterOp::Solid],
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
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 5,
            }],
        },
    ),
    (
        "army_cdie3",
        MonsterFrameLine {
            frame: 20,
            next: "army_cdie4",
            operations: &[MonsterOp::Solid],
        },
    ),
    (
        "army_cdie4",
        MonsterFrameLine {
            frame: 21,
            next: "army_cdie5",
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 13,
            }],
        },
    ),
    (
        "army_cdie5",
        MonsterFrameLine {
            frame: 22,
            next: "army_cdie6",
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 3,
            }],
        },
    ),
    (
        "army_cdie6",
        MonsterFrameLine {
            frame: 23,
            next: "army_cdie7",
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 4,
            }],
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
];
