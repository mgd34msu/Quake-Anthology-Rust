// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 missionpack monster frame tables. Generated from
//! `src/content/q1/missionpacks/monsters/tables/*.ts`
//! (generate-q1-monster-frames); do not edit by hand.

use crate::q1_monster_frames::{MonsterFrameLine, MonsterOp};

/// Frames for `dragon.ts` (85 frames).
pub const DRAGON_FRAMES: &[(&str, MonsterFrameLine)] = &[
    (
        "dragon_stand1",
        MonsterFrameLine {
            frame: 1,
            next: "dragon_walk1",
            operations: &[],
        },
    ),
    (
        "dragon_atk_a1",
        MonsterFrameLine {
            frame: 43,
            next: "dragon_atk_a2",
            operations: &[MonsterOp::Action("dragon_move(17)")],
        },
    ),
    (
        "dragon_atk_a2",
        MonsterFrameLine {
            frame: 44,
            next: "dragon_atk_a3",
            operations: &[
                MonsterOp::Action("dragon_move(17)"),
                MonsterOp::Action("dragon_fireball"),
            ],
        },
    ),
    (
        "dragon_atk_a3",
        MonsterFrameLine {
            frame: 45,
            next: "dragon_walk5",
            operations: &[
                MonsterOp::Action("dragon_move(17)"),
                MonsterOp::Action("dragon_stop_attack"),
            ],
        },
    ),
    (
        "dragon_atk_b1",
        MonsterFrameLine {
            frame: 46,
            next: "dragon_atk_b2",
            operations: &[MonsterOp::Action("dragon_move(17)")],
        },
    ),
    (
        "dragon_atk_b2",
        MonsterFrameLine {
            frame: 47,
            next: "dragon_atk_b3",
            operations: &[
                MonsterOp::Action("dragon_move(17)"),
                MonsterOp::Action("dragon_fireball"),
            ],
        },
    ),
    (
        "dragon_atk_b3",
        MonsterFrameLine {
            frame: 48,
            next: "dragon_walk7",
            operations: &[
                MonsterOp::Action("dragon_move(17)"),
                MonsterOp::Action("dragon_stop_attack"),
            ],
        },
    ),
    (
        "dragon_atk_c1",
        MonsterFrameLine {
            frame: 49,
            next: "dragon_atk_c2",
            operations: &[MonsterOp::Action("dragon_move(17)")],
        },
    ),
    (
        "dragon_atk_c2",
        MonsterFrameLine {
            frame: 50,
            next: "dragon_atk_c3",
            operations: &[
                MonsterOp::Action("dragon_move(17)"),
                MonsterOp::Action("dragon_fireball"),
            ],
        },
    ),
    (
        "dragon_atk_c3",
        MonsterFrameLine {
            frame: 51,
            next: "dragon_walk9",
            operations: &[
                MonsterOp::Action("dragon_move(17)"),
                MonsterOp::Action("dragon_stop_attack"),
            ],
        },
    ),
    (
        "dragon_atk_d1",
        MonsterFrameLine {
            frame: 52,
            next: "dragon_atk_d2",
            operations: &[MonsterOp::Action("dragon_move(17)")],
        },
    ),
    (
        "dragon_atk_d2",
        MonsterFrameLine {
            frame: 53,
            next: "dragon_atk_d3",
            operations: &[
                MonsterOp::Action("dragon_move(17)"),
                MonsterOp::Action("dragon_fireball"),
            ],
        },
    ),
    (
        "dragon_atk_d3",
        MonsterFrameLine {
            frame: 54,
            next: "dragon_walk11",
            operations: &[
                MonsterOp::Action("dragon_move(17)"),
                MonsterOp::Action("dragon_stop_attack"),
            ],
        },
    ),
    (
        "dragon_atk_e1",
        MonsterFrameLine {
            frame: 55,
            next: "dragon_atk_e2",
            operations: &[MonsterOp::Action("dragon_move(17)")],
        },
    ),
    (
        "dragon_atk_e2",
        MonsterFrameLine {
            frame: 56,
            next: "dragon_atk_e3",
            operations: &[
                MonsterOp::Action("dragon_move(17)"),
                MonsterOp::Action("dragon_fireball"),
            ],
        },
    ),
    (
        "dragon_atk_e3",
        MonsterFrameLine {
            frame: 57,
            next: "dragon_walk13",
            operations: &[
                MonsterOp::Action("dragon_move(17)"),
                MonsterOp::Action("dragon_stop_attack"),
            ],
        },
    ),
    (
        "dragon_atk_f1",
        MonsterFrameLine {
            frame: 58,
            next: "dragon_atk_f2",
            operations: &[MonsterOp::Action("dragon_move(17)")],
        },
    ),
    (
        "dragon_atk_f2",
        MonsterFrameLine {
            frame: 59,
            next: "dragon_atk_f3",
            operations: &[
                MonsterOp::Action("dragon_move(17)"),
                MonsterOp::Action("dragon_fireball"),
            ],
        },
    ),
    (
        "dragon_atk_f3",
        MonsterFrameLine {
            frame: 60,
            next: "dragon_atk_f4",
            operations: &[MonsterOp::Action("dragon_move(17)")],
        },
    ),
    (
        "dragon_atk_f4",
        MonsterFrameLine {
            frame: 60,
            next: "dragon_walk3",
            operations: &[
                MonsterOp::Action("dragon_move(17)"),
                MonsterOp::Action("dragon_stop_attack"),
            ],
        },
    ),
    (
        "dragon_walk1",
        MonsterFrameLine {
            frame: 1,
            next: "dragon_walk2",
            operations: &[MonsterOp::Action("dragon:dragon_walk1")],
        },
    ),
    (
        "dragon_walk2",
        MonsterFrameLine {
            frame: 2,
            next: "dragon_walk3",
            operations: &[MonsterOp::Action("dragon:dragon_walk2")],
        },
    ),
    (
        "dragon_walk3",
        MonsterFrameLine {
            frame: 3,
            next: "dragon_walk4",
            operations: &[MonsterOp::Action("dragon:dragon_walk3")],
        },
    ),
    (
        "dragon_walk4",
        MonsterFrameLine {
            frame: 4,
            next: "dragon_walk5",
            operations: &[MonsterOp::Action("dragon:dragon_walk2")],
        },
    ),
    (
        "dragon_walk5",
        MonsterFrameLine {
            frame: 5,
            next: "dragon_walk6",
            operations: &[MonsterOp::Action("dragon:dragon_walk5")],
        },
    ),
    (
        "dragon_walk6",
        MonsterFrameLine {
            frame: 6,
            next: "dragon_walk7",
            operations: &[MonsterOp::Action("dragon:dragon_walk2")],
        },
    ),
    (
        "dragon_walk7",
        MonsterFrameLine {
            frame: 7,
            next: "dragon_walk8",
            operations: &[MonsterOp::Action("dragon:dragon_walk7")],
        },
    ),
    (
        "dragon_walk8",
        MonsterFrameLine {
            frame: 8,
            next: "dragon_walk9",
            operations: &[MonsterOp::Action("dragon:dragon_walk2")],
        },
    ),
    (
        "dragon_walk9",
        MonsterFrameLine {
            frame: 9,
            next: "dragon_walk10",
            operations: &[MonsterOp::Action("dragon:dragon_walk9")],
        },
    ),
    (
        "dragon_walk10",
        MonsterFrameLine {
            frame: 10,
            next: "dragon_walk11",
            operations: &[MonsterOp::Action("dragon:dragon_walk2")],
        },
    ),
    (
        "dragon_walk11",
        MonsterFrameLine {
            frame: 11,
            next: "dragon_walk12",
            operations: &[MonsterOp::Action("dragon:dragon_walk11")],
        },
    ),
    (
        "dragon_walk12",
        MonsterFrameLine {
            frame: 12,
            next: "dragon_walk13",
            operations: &[MonsterOp::Action("dragon:dragon_walk2")],
        },
    ),
    (
        "dragon_walk13",
        MonsterFrameLine {
            frame: 13,
            next: "dragon_walk1",
            operations: &[MonsterOp::Action("dragon:dragon_walk13")],
        },
    ),
    (
        "dragon_melee1",
        MonsterFrameLine {
            frame: 20,
            next: "dragon_melee2",
            operations: &[MonsterOp::Action("dragon_move(12)")],
        },
    ),
    (
        "dragon_melee2",
        MonsterFrameLine {
            frame: 21,
            next: "dragon_melee3",
            operations: &[MonsterOp::Action("dragon_move(12)")],
        },
    ),
    (
        "dragon_melee3",
        MonsterFrameLine {
            frame: 22,
            next: "dragon_melee4",
            operations: &[MonsterOp::Action("dragon_move(12)")],
        },
    ),
    (
        "dragon_melee4",
        MonsterFrameLine {
            frame: 23,
            next: "dragon_melee5",
            operations: &[MonsterOp::Action("dragon_move(12)")],
        },
    ),
    (
        "dragon_melee5",
        MonsterFrameLine {
            frame: 24,
            next: "dragon_melee6",
            operations: &[MonsterOp::Action("dragon_move(12)")],
        },
    ),
    (
        "dragon_melee6",
        MonsterFrameLine {
            frame: 25,
            next: "dragon_melee7",
            operations: &[MonsterOp::Action("dragon_move(12)")],
        },
    ),
    (
        "dragon_melee7",
        MonsterFrameLine {
            frame: 26,
            next: "dragon_melee8",
            operations: &[MonsterOp::Action("dragon_move(12)")],
        },
    ),
    (
        "dragon_melee8",
        MonsterFrameLine {
            frame: 27,
            next: "dragon_melee9",
            operations: &[MonsterOp::Action("dragon_move(12)")],
        },
    ),
    (
        "dragon_melee9",
        MonsterFrameLine {
            frame: 28,
            next: "dragon_melee10",
            operations: &[MonsterOp::Action("dragon_move(12)")],
        },
    ),
    (
        "dragon_melee10",
        MonsterFrameLine {
            frame: 29,
            next: "dragon_melee11",
            operations: &[MonsterOp::Action("dragon_tail")],
        },
    ),
    (
        "dragon_melee11",
        MonsterFrameLine {
            frame: 30,
            next: "dragon_melee12",
            operations: &[MonsterOp::Action("dragon_move(10)")],
        },
    ),
    (
        "dragon_melee12",
        MonsterFrameLine {
            frame: 31,
            next: "dragon_melee13",
            operations: &[MonsterOp::Action("dragon_move(10)")],
        },
    ),
    (
        "dragon_melee13",
        MonsterFrameLine {
            frame: 32,
            next: "dragon_walk1",
            operations: &[MonsterOp::Action("dragon_move(10)")],
        },
    ),
    (
        "dragon_painA1",
        MonsterFrameLine {
            frame: 62,
            next: "dragon_painA2",
            operations: &[MonsterOp::Action("dragon_move(12)")],
        },
    ),
    (
        "dragon_painA2",
        MonsterFrameLine {
            frame: 63,
            next: "dragon_painA3",
            operations: &[MonsterOp::Action("dragon_move(12)")],
        },
    ),
    (
        "dragon_painA3",
        MonsterFrameLine {
            frame: 64,
            next: "dragon_walk5",
            operations: &[MonsterOp::Action("dragon_move(12)")],
        },
    ),
    (
        "dragon_painB1",
        MonsterFrameLine {
            frame: 65,
            next: "dragon_painB2",
            operations: &[MonsterOp::Action("dragon_move(12)")],
        },
    ),
    (
        "dragon_painB2",
        MonsterFrameLine {
            frame: 66,
            next: "dragon_painB3",
            operations: &[MonsterOp::Action("dragon_move(12)")],
        },
    ),
    (
        "dragon_painB3",
        MonsterFrameLine {
            frame: 67,
            next: "dragon_walk7",
            operations: &[MonsterOp::Action("dragon_move(12)")],
        },
    ),
    (
        "dragon_painC1",
        MonsterFrameLine {
            frame: 68,
            next: "dragon_painC2",
            operations: &[MonsterOp::Action("dragon_move(12)")],
        },
    ),
    (
        "dragon_painC2",
        MonsterFrameLine {
            frame: 69,
            next: "dragon_painC3",
            operations: &[MonsterOp::Action("dragon_move(12)")],
        },
    ),
    (
        "dragon_painC3",
        MonsterFrameLine {
            frame: 70,
            next: "dragon_walk9",
            operations: &[MonsterOp::Action("dragon_move(12)")],
        },
    ),
    (
        "dragon_painD1",
        MonsterFrameLine {
            frame: 71,
            next: "dragon_painD2",
            operations: &[MonsterOp::Action("dragon_move(12)")],
        },
    ),
    (
        "dragon_painD2",
        MonsterFrameLine {
            frame: 72,
            next: "dragon_painD3",
            operations: &[MonsterOp::Action("dragon_move(12)")],
        },
    ),
    (
        "dragon_painD3",
        MonsterFrameLine {
            frame: 73,
            next: "dragon_walk11",
            operations: &[MonsterOp::Action("dragon_move(12)")],
        },
    ),
    (
        "dragon_painE1",
        MonsterFrameLine {
            frame: 74,
            next: "dragon_painE2",
            operations: &[MonsterOp::Action("dragon_move(12)")],
        },
    ),
    (
        "dragon_painE2",
        MonsterFrameLine {
            frame: 75,
            next: "dragon_painE3",
            operations: &[MonsterOp::Action("dragon_move(12)")],
        },
    ),
    (
        "dragon_painE3",
        MonsterFrameLine {
            frame: 76,
            next: "dragon_walk13",
            operations: &[MonsterOp::Action("dragon_move(12)")],
        },
    ),
    (
        "dragon_painF1",
        MonsterFrameLine {
            frame: 77,
            next: "dragon_painF2",
            operations: &[MonsterOp::Action("dragon_move(12)")],
        },
    ),
    (
        "dragon_painF2",
        MonsterFrameLine {
            frame: 78,
            next: "dragon_painF3",
            operations: &[MonsterOp::Action("dragon_move(12)")],
        },
    ),
    (
        "dragon_painF3",
        MonsterFrameLine {
            frame: 79,
            next: "dragon_walk2",
            operations: &[MonsterOp::Action("dragon_move(12)")],
        },
    ),
    (
        "dragon_death1",
        MonsterFrameLine {
            frame: 80,
            next: "dragon_death2",
            operations: &[MonsterOp::Action("dragon:dragon_death1")],
        },
    ),
    (
        "dragon_death2",
        MonsterFrameLine {
            frame: 81,
            next: "dragon_death3",
            operations: &[MonsterOp::Action("dragon_explode")],
        },
    ),
    (
        "dragon_death3",
        MonsterFrameLine {
            frame: 82,
            next: "dragon_death4",
            operations: &[MonsterOp::Action("dragon_explode")],
        },
    ),
    (
        "dragon_death4",
        MonsterFrameLine {
            frame: 83,
            next: "dragon_death5",
            operations: &[MonsterOp::Action("dragon_explode")],
        },
    ),
    (
        "dragon_death5",
        MonsterFrameLine {
            frame: 84,
            next: "dragon_death6",
            operations: &[MonsterOp::Action("dragon_explode")],
        },
    ),
    (
        "dragon_death6",
        MonsterFrameLine {
            frame: 85,
            next: "dragon_death7",
            operations: &[MonsterOp::Action("dragon_explode")],
        },
    ),
    (
        "dragon_death7",
        MonsterFrameLine {
            frame: 86,
            next: "dragon_death8",
            operations: &[MonsterOp::Action("dragon_explode")],
        },
    ),
    (
        "dragon_death8",
        MonsterFrameLine {
            frame: 87,
            next: "dragon_death9",
            operations: &[MonsterOp::Action("dragon_explode")],
        },
    ),
    (
        "dragon_death9",
        MonsterFrameLine {
            frame: 88,
            next: "dragon_death10",
            operations: &[MonsterOp::Action("dragon_explode")],
        },
    ),
    (
        "dragon_death10",
        MonsterFrameLine {
            frame: 89,
            next: "dragon_death11",
            operations: &[MonsterOp::Action("dragon_explode")],
        },
    ),
    (
        "dragon_death11",
        MonsterFrameLine {
            frame: 90,
            next: "dragon_death12",
            operations: &[MonsterOp::Action("dragon_explode")],
        },
    ),
    (
        "dragon_death12",
        MonsterFrameLine {
            frame: 91,
            next: "dragon_death13",
            operations: &[MonsterOp::Action("dragon_explode")],
        },
    ),
    (
        "dragon_death13",
        MonsterFrameLine {
            frame: 92,
            next: "dragon_death14",
            operations: &[MonsterOp::Action("dragon_explode")],
        },
    ),
    (
        "dragon_death14",
        MonsterFrameLine {
            frame: 93,
            next: "dragon_death15",
            operations: &[MonsterOp::Action("dragon_explode")],
        },
    ),
    (
        "dragon_death15",
        MonsterFrameLine {
            frame: 94,
            next: "dragon_death16",
            operations: &[MonsterOp::Action("dragon_explode")],
        },
    ),
    (
        "dragon_death16",
        MonsterFrameLine {
            frame: 95,
            next: "dragon_death17",
            operations: &[MonsterOp::Action("dragon_explode")],
        },
    ),
    (
        "dragon_death17",
        MonsterFrameLine {
            frame: 96,
            next: "dragon_death18",
            operations: &[MonsterOp::Action("dragon_explode")],
        },
    ),
    (
        "dragon_death18",
        MonsterFrameLine {
            frame: 97,
            next: "dragon_death19",
            operations: &[MonsterOp::Action("dragon_explode")],
        },
    ),
    (
        "dragon_death19",
        MonsterFrameLine {
            frame: 98,
            next: "dragon_death20",
            operations: &[MonsterOp::Action("dragon_explode")],
        },
    ),
    (
        "dragon_death20",
        MonsterFrameLine {
            frame: 99,
            next: "dragon_death21",
            operations: &[MonsterOp::Action("dragon_explode")],
        },
    ),
    (
        "dragon_death21",
        MonsterFrameLine {
            frame: 100,
            next: "dragon_death21",
            operations: &[MonsterOp::Action("dragon:dragon_death21")],
        },
    ),
];

/// Frames for `eel.ts` (53 frames).
pub const EEL_FRAMES: &[(&str, MonsterFrameLine)] = &[
    (
        "eel_stand1",
        MonsterFrameLine {
            frame: 0,
            next: "eel_stand2",
            operations: &[
                MonsterOp::Ai {
                    mode: "stand",
                    distance: 0,
                },
                MonsterOp::Action("eel_pitch_change"),
            ],
        },
    ),
    (
        "eel_stand2",
        MonsterFrameLine {
            frame: 1,
            next: "eel_stand3",
            operations: &[
                MonsterOp::Ai {
                    mode: "stand",
                    distance: 0,
                },
                MonsterOp::Action("eel_pitch_change"),
            ],
        },
    ),
    (
        "eel_stand3",
        MonsterFrameLine {
            frame: 2,
            next: "eel_stand4",
            operations: &[
                MonsterOp::Ai {
                    mode: "stand",
                    distance: 0,
                },
                MonsterOp::Action("eel_pitch_change"),
            ],
        },
    ),
    (
        "eel_stand4",
        MonsterFrameLine {
            frame: 3,
            next: "eel_stand5",
            operations: &[
                MonsterOp::Ai {
                    mode: "stand",
                    distance: 0,
                },
                MonsterOp::Action("eel_pitch_change"),
            ],
        },
    ),
    (
        "eel_stand5",
        MonsterFrameLine {
            frame: 4,
            next: "eel_stand6",
            operations: &[
                MonsterOp::Ai {
                    mode: "stand",
                    distance: 0,
                },
                MonsterOp::Action("eel_pitch_change"),
            ],
        },
    ),
    (
        "eel_stand6",
        MonsterFrameLine {
            frame: 5,
            next: "eel_stand1",
            operations: &[
                MonsterOp::Ai {
                    mode: "stand",
                    distance: 0,
                },
                MonsterOp::Action("eel_pitch_change"),
            ],
        },
    ),
    (
        "eel_walk1",
        MonsterFrameLine {
            frame: 0,
            next: "eel_walk2",
            operations: &[
                MonsterOp::Ai {
                    mode: "walk",
                    distance: 6,
                },
                MonsterOp::Sound {
                    path: "eel/eactive1.wav",
                    channel: "voice",
                    attenuation: 2,
                    comparison: "less",
                    chance: 0.2,
                },
                MonsterOp::Action("eel_pitch_change"),
            ],
        },
    ),
    (
        "eel_walk2",
        MonsterFrameLine {
            frame: 1,
            next: "eel_walk3",
            operations: &[
                MonsterOp::Ai {
                    mode: "walk",
                    distance: 6,
                },
                MonsterOp::Action("eel_pitch_change"),
            ],
        },
    ),
    (
        "eel_walk3",
        MonsterFrameLine {
            frame: 2,
            next: "eel_walk4",
            operations: &[
                MonsterOp::Ai {
                    mode: "walk",
                    distance: 6,
                },
                MonsterOp::Action("eel_pitch_change"),
            ],
        },
    ),
    (
        "eel_walk4",
        MonsterFrameLine {
            frame: 3,
            next: "eel_walk5",
            operations: &[
                MonsterOp::Ai {
                    mode: "walk",
                    distance: 6,
                },
                MonsterOp::Action("eel_pitch_change"),
            ],
        },
    ),
    (
        "eel_walk5",
        MonsterFrameLine {
            frame: 4,
            next: "eel_walk6",
            operations: &[
                MonsterOp::Ai {
                    mode: "walk",
                    distance: 6,
                },
                MonsterOp::Action("eel_pitch_change"),
            ],
        },
    ),
    (
        "eel_walk6",
        MonsterFrameLine {
            frame: 5,
            next: "eel_walk1",
            operations: &[
                MonsterOp::Ai {
                    mode: "walk",
                    distance: 6,
                },
                MonsterOp::Action("eel_pitch_change"),
            ],
        },
    ),
    (
        "eel_run1",
        MonsterFrameLine {
            frame: 0,
            next: "eel_run2",
            operations: &[
                MonsterOp::Ai {
                    mode: "run",
                    distance: 10,
                },
                MonsterOp::Sound {
                    path: "eel/eactive1.wav",
                    channel: "voice",
                    attenuation: 2,
                    comparison: "less",
                    chance: 0.4,
                },
                MonsterOp::Action("eel_pitch_change"),
            ],
        },
    ),
    (
        "eel_run2",
        MonsterFrameLine {
            frame: 1,
            next: "eel_run3",
            operations: &[
                MonsterOp::Ai {
                    mode: "run",
                    distance: 10,
                },
                MonsterOp::Action("eel_pitch_change"),
            ],
        },
    ),
    (
        "eel_run3",
        MonsterFrameLine {
            frame: 2,
            next: "eel_run4",
            operations: &[
                MonsterOp::Ai {
                    mode: "run",
                    distance: 10,
                },
                MonsterOp::Action("eel_pitch_change"),
            ],
        },
    ),
    (
        "eel_run4",
        MonsterFrameLine {
            frame: 3,
            next: "eel_run5",
            operations: &[
                MonsterOp::Ai {
                    mode: "run",
                    distance: 10,
                },
                MonsterOp::Action("eel_pitch_change"),
            ],
        },
    ),
    (
        "eel_run5",
        MonsterFrameLine {
            frame: 4,
            next: "eel_run6",
            operations: &[
                MonsterOp::Ai {
                    mode: "run",
                    distance: 10,
                },
                MonsterOp::Action("eel_pitch_change"),
            ],
        },
    ),
    (
        "eel_run6",
        MonsterFrameLine {
            frame: 5,
            next: "eel_run1",
            operations: &[
                MonsterOp::Ai {
                    mode: "run",
                    distance: 10,
                },
                MonsterOp::Action("eel_pitch_change"),
            ],
        },
    ),
    (
        "eel_attack1",
        MonsterFrameLine {
            frame: 0,
            next: "eel_attack2",
            operations: &[
                MonsterOp::Ai {
                    mode: "charge",
                    distance: 8,
                },
                MonsterOp::Action("eel_pitch_change"),
            ],
        },
    ),
    (
        "eel_attack2",
        MonsterFrameLine {
            frame: 1,
            next: "eel_attack3",
            operations: &[
                MonsterOp::Ai {
                    mode: "charge",
                    distance: 8,
                },
                MonsterOp::Action("eel_pitch_change"),
            ],
        },
    ),
    (
        "eel_attack3",
        MonsterFrameLine {
            frame: 2,
            next: "eel_attack4",
            operations: &[
                MonsterOp::Ai {
                    mode: "charge",
                    distance: 8,
                },
                MonsterOp::Action("eel_pitch_change"),
            ],
        },
    ),
    (
        "eel_attack4",
        MonsterFrameLine {
            frame: 3,
            next: "eel_attack5",
            operations: &[
                MonsterOp::Ai {
                    mode: "charge",
                    distance: 8,
                },
                MonsterOp::Action("eel_pitch_change"),
            ],
        },
    ),
    (
        "eel_attack5",
        MonsterFrameLine {
            frame: 4,
            next: "eel_attack6",
            operations: &[
                MonsterOp::Ai {
                    mode: "charge",
                    distance: 8,
                },
                MonsterOp::Action("eel_pitch_change"),
            ],
        },
    ),
    (
        "eel_attack6",
        MonsterFrameLine {
            frame: 5,
            next: "eel_attack7",
            operations: &[
                MonsterOp::Ai {
                    mode: "charge",
                    distance: 8,
                },
                MonsterOp::Action("eel_pitch_change"),
            ],
        },
    ),
    (
        "eel_attack7",
        MonsterFrameLine {
            frame: 0,
            next: "eel_attack8",
            operations: &[
                MonsterOp::Ai {
                    mode: "charge",
                    distance: 8,
                },
                MonsterOp::Action("eel_pitch_change"),
            ],
        },
    ),
    (
        "eel_attack8",
        MonsterFrameLine {
            frame: 1,
            next: "eel_attack9",
            operations: &[MonsterOp::Action("eel:eel_attack8")],
        },
    ),
    (
        "eel_attack9",
        MonsterFrameLine {
            frame: 2,
            next: "eel_attack10",
            operations: &[MonsterOp::Action("eel:eel_attack9")],
        },
    ),
    (
        "eel_attack10",
        MonsterFrameLine {
            frame: 3,
            next: "eel_attack11",
            operations: &[MonsterOp::Action("eel:eel_attack10")],
        },
    ),
    (
        "eel_attack11",
        MonsterFrameLine {
            frame: 4,
            next: "eel_attack12",
            operations: &[MonsterOp::Action("eel:eel_attack11")],
        },
    ),
    (
        "eel_attack12",
        MonsterFrameLine {
            frame: 5,
            next: "eel_run1",
            operations: &[MonsterOp::Action("eel:eel_attack12")],
        },
    ),
    (
        "eel_death1",
        MonsterFrameLine {
            frame: 6,
            next: "eel_death2",
            operations: &[MonsterOp::Action("eel:eel_death1")],
        },
    ),
    (
        "eel_death2",
        MonsterFrameLine {
            frame: 7,
            next: "eel_death3",
            operations: &[],
        },
    ),
    (
        "eel_death3",
        MonsterFrameLine {
            frame: 8,
            next: "eel_death4",
            operations: &[],
        },
    ),
    (
        "eel_death4",
        MonsterFrameLine {
            frame: 9,
            next: "eel_death5",
            operations: &[],
        },
    ),
    (
        "eel_death5",
        MonsterFrameLine {
            frame: 8,
            next: "eel_death6",
            operations: &[],
        },
    ),
    (
        "eel_death6",
        MonsterFrameLine {
            frame: 7,
            next: "eel_death7",
            operations: &[],
        },
    ),
    (
        "eel_death7",
        MonsterFrameLine {
            frame: 6,
            next: "eel_death8",
            operations: &[],
        },
    ),
    (
        "eel_death8",
        MonsterFrameLine {
            frame: 7,
            next: "eel_death9",
            operations: &[],
        },
    ),
    (
        "eel_death9",
        MonsterFrameLine {
            frame: 8,
            next: "eel_death10",
            operations: &[],
        },
    ),
    (
        "eel_death10",
        MonsterFrameLine {
            frame: 9,
            next: "eel_death11",
            operations: &[],
        },
    ),
    (
        "eel_death11",
        MonsterFrameLine {
            frame: 10,
            next: "eel_death12",
            operations: &[MonsterOp::Action("eel:eel_death11")],
        },
    ),
    (
        "eel_death12",
        MonsterFrameLine {
            frame: 11,
            next: "eel_death13",
            operations: &[],
        },
    ),
    (
        "eel_death13",
        MonsterFrameLine {
            frame: 12,
            next: "eel_death14",
            operations: &[],
        },
    ),
    (
        "eel_death14",
        MonsterFrameLine {
            frame: 13,
            next: "eel_death15",
            operations: &[],
        },
    ),
    (
        "eel_death15",
        MonsterFrameLine {
            frame: 14,
            next: "eel_death16",
            operations: &[MonsterOp::Action("droptofloor")],
        },
    ),
    (
        "eel_death16",
        MonsterFrameLine {
            frame: 15,
            next: "eel_death16",
            operations: &[MonsterOp::Solid],
        },
    ),
    (
        "eel_pain1",
        MonsterFrameLine {
            frame: 6,
            next: "eel_pain2",
            operations: &[MonsterOp::Action("eel:eel_pain1")],
        },
    ),
    (
        "eel_pain2",
        MonsterFrameLine {
            frame: 7,
            next: "eel_pain3",
            operations: &[],
        },
    ),
    (
        "eel_pain3",
        MonsterFrameLine {
            frame: 8,
            next: "eel_pain4",
            operations: &[],
        },
    ),
    (
        "eel_pain4",
        MonsterFrameLine {
            frame: 9,
            next: "eel_pain5",
            operations: &[],
        },
    ),
    (
        "eel_pain5",
        MonsterFrameLine {
            frame: 8,
            next: "eel_pain6",
            operations: &[],
        },
    ),
    (
        "eel_pain6",
        MonsterFrameLine {
            frame: 7,
            next: "eel_pain7",
            operations: &[],
        },
    ),
    (
        "eel_pain7",
        MonsterFrameLine {
            frame: 6,
            next: "eel_run1",
            operations: &[],
        },
    ),
];

/// Frames for `grunt.ts` (103 frames).
pub const GRUNT_FRAMES: &[(&str, MonsterFrameLine)] = &[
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
                MonsterOp::Ai {
                    mode: "walk",
                    distance: 1,
                },
                MonsterOp::Sound {
                    path: "soldier/idle.wav",
                    channel: "voice",
                    attenuation: 2,
                    comparison: "less",
                    chance: 0.2,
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
                MonsterOp::Ai {
                    mode: "run",
                    distance: 11,
                },
                MonsterOp::Sound {
                    path: "soldier/idle.wav",
                    channel: "voice",
                    attenuation: 2,
                    comparison: "less",
                    chance: 0.2,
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
            operations: &[MonsterOp::Action("grunt:army_atk5")],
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
            operations: &[MonsterOp::Action("grunt:army_atk7")],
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
            operations: &[MonsterOp::Action("grunt:army_die3")],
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
            operations: &[MonsterOp::Action("ai_back(5)")],
        },
    ),
    (
        "army_cdie3",
        MonsterFrameLine {
            frame: 20,
            next: "army_cdie4",
            operations: &[MonsterOp::Action("grunt:army_cdie3")],
        },
    ),
    (
        "army_cdie4",
        MonsterFrameLine {
            frame: 21,
            next: "army_cdie5",
            operations: &[MonsterOp::Action("ai_back(13)")],
        },
    ),
    (
        "army_cdie5",
        MonsterFrameLine {
            frame: 22,
            next: "army_cdie6",
            operations: &[MonsterOp::Action("ai_back(3)")],
        },
    ),
    (
        "army_cdie6",
        MonsterFrameLine {
            frame: 23,
            next: "army_cdie7",
            operations: &[MonsterOp::Action("ai_back(4)")],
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

/// Frames for `hiparma.ts` (148 frames).
pub const HIPARMA_FRAMES: &[(&str, MonsterFrameLine)] = &[
    (
        "armagon_stand1",
        MonsterFrameLine {
            frame: 64,
            next: "armagon_stand2",
            operations: &[MonsterOp::Action("hiparma:armagon_stand1")],
        },
    ),
    (
        "armagon_stand2",
        MonsterFrameLine {
            frame: 65,
            next: "armagon_stand3",
            operations: &[MonsterOp::Action("hiparma:armagon_stand2")],
        },
    ),
    (
        "armagon_stand3",
        MonsterFrameLine {
            frame: 66,
            next: "armagon_stand4",
            operations: &[MonsterOp::Action("hiparma:armagon_stand2")],
        },
    ),
    (
        "armagon_stand4",
        MonsterFrameLine {
            frame: 67,
            next: "armagon_stand5",
            operations: &[MonsterOp::Action("hiparma:armagon_stand2")],
        },
    ),
    (
        "armagon_stand5",
        MonsterFrameLine {
            frame: 68,
            next: "armagon_stand6",
            operations: &[MonsterOp::Action("hiparma:armagon_stand2")],
        },
    ),
    (
        "armagon_stand6",
        MonsterFrameLine {
            frame: 69,
            next: "armagon_stand7",
            operations: &[MonsterOp::Action("hiparma:armagon_stand2")],
        },
    ),
    (
        "armagon_stand7",
        MonsterFrameLine {
            frame: 70,
            next: "armagon_stand8",
            operations: &[MonsterOp::Action("hiparma:armagon_stand2")],
        },
    ),
    (
        "armagon_stand8",
        MonsterFrameLine {
            frame: 71,
            next: "armagon_stand9",
            operations: &[MonsterOp::Action("hiparma:armagon_stand2")],
        },
    ),
    (
        "armagon_stand9",
        MonsterFrameLine {
            frame: 72,
            next: "armagon_stand10",
            operations: &[MonsterOp::Action("hiparma:armagon_stand2")],
        },
    ),
    (
        "armagon_stand10",
        MonsterFrameLine {
            frame: 73,
            next: "armagon_stand11",
            operations: &[MonsterOp::Action("hiparma:armagon_stand1")],
        },
    ),
    (
        "armagon_stand11",
        MonsterFrameLine {
            frame: 74,
            next: "armagon_stand12",
            operations: &[MonsterOp::Action("hiparma:armagon_stand2")],
        },
    ),
    (
        "armagon_stand12",
        MonsterFrameLine {
            frame: 75,
            next: "armagon_stand13",
            operations: &[MonsterOp::Action("hiparma:armagon_stand2")],
        },
    ),
    (
        "armagon_stand13",
        MonsterFrameLine {
            frame: 76,
            next: "armagon_stand14",
            operations: &[MonsterOp::Action("hiparma:armagon_stand2")],
        },
    ),
    (
        "armagon_stand14",
        MonsterFrameLine {
            frame: 77,
            next: "armagon_stand15",
            operations: &[MonsterOp::Action("hiparma:armagon_stand2")],
        },
    ),
    (
        "armagon_stand15",
        MonsterFrameLine {
            frame: 78,
            next: "armagon_stand16",
            operations: &[MonsterOp::Action("hiparma:armagon_stand2")],
        },
    ),
    (
        "armagon_stand16",
        MonsterFrameLine {
            frame: 79,
            next: "armagon_stand17",
            operations: &[MonsterOp::Action("hiparma:armagon_stand2")],
        },
    ),
    (
        "armagon_stand17",
        MonsterFrameLine {
            frame: 80,
            next: "armagon_stand18",
            operations: &[MonsterOp::Action("hiparma:armagon_stand2")],
        },
    ),
    (
        "armagon_stand18",
        MonsterFrameLine {
            frame: 81,
            next: "armagon_stand19",
            operations: &[MonsterOp::Action("hiparma:armagon_stand2")],
        },
    ),
    (
        "armagon_stand19",
        MonsterFrameLine {
            frame: 82,
            next: "armagon_stand20",
            operations: &[MonsterOp::Action("hiparma:armagon_stand2")],
        },
    ),
    (
        "armagon_stand20",
        MonsterFrameLine {
            frame: 83,
            next: "armagon_stand1",
            operations: &[MonsterOp::Action("hiparma:armagon_stand1")],
        },
    ),
    (
        "armagon_walk1",
        MonsterFrameLine {
            frame: 0,
            next: "armagon_walk2",
            operations: &[
                MonsterOp::Action("movetogoal(14)"),
                MonsterOp::Action("armagon_walkthink"),
            ],
        },
    ),
    (
        "armagon_walk2",
        MonsterFrameLine {
            frame: 1,
            next: "armagon_walk3",
            operations: &[
                MonsterOp::Action("movetogoal(14)"),
                MonsterOp::Action("armagon_walkthink"),
            ],
        },
    ),
    (
        "armagon_walk3",
        MonsterFrameLine {
            frame: 2,
            next: "armagon_walk4",
            operations: &[MonsterOp::Action("hiparma:armagon_walk3")],
        },
    ),
    (
        "armagon_walk4",
        MonsterFrameLine {
            frame: 3,
            next: "armagon_walk5",
            operations: &[
                MonsterOp::Action("movetogoal(14)"),
                MonsterOp::Action("armagon_walkthink"),
            ],
        },
    ),
    (
        "armagon_walk5",
        MonsterFrameLine {
            frame: 4,
            next: "armagon_walk6",
            operations: &[MonsterOp::Action("hiparma:armagon_walk5")],
        },
    ),
    (
        "armagon_walk6",
        MonsterFrameLine {
            frame: 5,
            next: "armagon_walk7",
            operations: &[
                MonsterOp::Action("movetogoal(14)"),
                MonsterOp::Action("armagon_walkthink"),
            ],
        },
    ),
    (
        "armagon_walk7",
        MonsterFrameLine {
            frame: 6,
            next: "armagon_walk8",
            operations: &[
                MonsterOp::Action("movetogoal(14)"),
                MonsterOp::Action("armagon_walkthink"),
            ],
        },
    ),
    (
        "armagon_walk8",
        MonsterFrameLine {
            frame: 7,
            next: "armagon_walk9",
            operations: &[
                MonsterOp::Action("movetogoal(14)"),
                MonsterOp::Action("armagon_walkthink"),
            ],
        },
    ),
    (
        "armagon_walk9",
        MonsterFrameLine {
            frame: 8,
            next: "armagon_walk10",
            operations: &[MonsterOp::Action("hiparma:armagon_walk3")],
        },
    ),
    (
        "armagon_walk10",
        MonsterFrameLine {
            frame: 9,
            next: "armagon_walk11",
            operations: &[
                MonsterOp::Action("movetogoal(14)"),
                MonsterOp::Action("armagon_walkthink"),
            ],
        },
    ),
    (
        "armagon_walk11",
        MonsterFrameLine {
            frame: 10,
            next: "armagon_walk12",
            operations: &[MonsterOp::Action("hiparma:armagon_walk5")],
        },
    ),
    (
        "armagon_walk12",
        MonsterFrameLine {
            frame: 11,
            next: "armagon_walk1",
            operations: &[
                MonsterOp::Action("movetogoal(14)"),
                MonsterOp::Action("armagon_walkthink"),
            ],
        },
    ),
    (
        "armagon_run1",
        MonsterFrameLine {
            frame: 0,
            next: "armagon_run2",
            operations: &[MonsterOp::Action("hiparma:armagon_run1")],
        },
    ),
    (
        "armagon_run2",
        MonsterFrameLine {
            frame: 1,
            next: "armagon_run3",
            operations: &[MonsterOp::Action("hiparma:armagon_run1")],
        },
    ),
    (
        "armagon_run3",
        MonsterFrameLine {
            frame: 2,
            next: "armagon_run4",
            operations: &[MonsterOp::Action("hiparma:armagon_run3")],
        },
    ),
    (
        "armagon_run4",
        MonsterFrameLine {
            frame: 3,
            next: "armagon_run5",
            operations: &[MonsterOp::Action("hiparma:armagon_run1")],
        },
    ),
    (
        "armagon_run5",
        MonsterFrameLine {
            frame: 4,
            next: "armagon_run6",
            operations: &[MonsterOp::Action("hiparma:armagon_run5")],
        },
    ),
    (
        "armagon_run6",
        MonsterFrameLine {
            frame: 5,
            next: "armagon_run7",
            operations: &[MonsterOp::Action("hiparma:armagon_run1")],
        },
    ),
    (
        "armagon_run7",
        MonsterFrameLine {
            frame: 6,
            next: "armagon_run8",
            operations: &[MonsterOp::Action("hiparma:armagon_run1")],
        },
    ),
    (
        "armagon_run8",
        MonsterFrameLine {
            frame: 7,
            next: "armagon_run9",
            operations: &[MonsterOp::Action("hiparma:armagon_run1")],
        },
    ),
    (
        "armagon_run9",
        MonsterFrameLine {
            frame: 8,
            next: "armagon_run10",
            operations: &[MonsterOp::Action("hiparma:armagon_run3")],
        },
    ),
    (
        "armagon_run10",
        MonsterFrameLine {
            frame: 9,
            next: "armagon_run11",
            operations: &[MonsterOp::Action("hiparma:armagon_run1")],
        },
    ),
    (
        "armagon_run11",
        MonsterFrameLine {
            frame: 10,
            next: "armagon_run12",
            operations: &[MonsterOp::Action("hiparma:armagon_run5")],
        },
    ),
    (
        "armagon_run12",
        MonsterFrameLine {
            frame: 11,
            next: "armagon_run1",
            operations: &[MonsterOp::Action("hiparma:armagon_run12")],
        },
    ),
    (
        "armagon_watk1",
        MonsterFrameLine {
            frame: 12,
            next: "armagon_watk2",
            operations: &[MonsterOp::Action("hiparma:armagon_watk1")],
        },
    ),
    (
        "armagon_watk2",
        MonsterFrameLine {
            frame: 13,
            next: "armagon_watk3",
            operations: &[MonsterOp::Action("hiparma:armagon_watk2")],
        },
    ),
    (
        "armagon_watk3",
        MonsterFrameLine {
            frame: 14,
            next: "armagon_watk4",
            operations: &[MonsterOp::Action("hiparma:armagon_watk1")],
        },
    ),
    (
        "armagon_watk4",
        MonsterFrameLine {
            frame: 15,
            next: "armagon_watk5",
            operations: &[MonsterOp::Action("hiparma:armagon_watk4")],
        },
    ),
    (
        "armagon_watk5",
        MonsterFrameLine {
            frame: 16,
            next: "armagon_watk6",
            operations: &[MonsterOp::Action("hiparma:armagon_watk1")],
        },
    ),
    (
        "armagon_watk6",
        MonsterFrameLine {
            frame: 17,
            next: "armagon_watk7",
            operations: &[MonsterOp::Action("hiparma:armagon_watk6")],
        },
    ),
    (
        "armagon_watk7",
        MonsterFrameLine {
            frame: 18,
            next: "armagon_watk8",
            operations: &[MonsterOp::Action("hiparma:armagon_watk1")],
        },
    ),
    (
        "armagon_watk8",
        MonsterFrameLine {
            frame: 19,
            next: "armagon_watk9",
            operations: &[MonsterOp::Action("hiparma:armagon_watk2")],
        },
    ),
    (
        "armagon_watk9",
        MonsterFrameLine {
            frame: 20,
            next: "armagon_watk10",
            operations: &[MonsterOp::Action("hiparma:armagon_watk1")],
        },
    ),
    (
        "armagon_watk10",
        MonsterFrameLine {
            frame: 21,
            next: "armagon_watk11",
            operations: &[MonsterOp::Action("hiparma:armagon_watk4")],
        },
    ),
    (
        "armagon_watk11",
        MonsterFrameLine {
            frame: 22,
            next: "armagon_watk13",
            operations: &[MonsterOp::Action("hiparma:armagon_watk11")],
        },
    ),
    (
        "armagon_watk13",
        MonsterFrameLine {
            frame: 23,
            next: "armagon_run1",
            operations: &[MonsterOp::Action("hiparma:armagon_watk13")],
        },
    ),
    (
        "armagon_wlaseratk1",
        MonsterFrameLine {
            frame: 12,
            next: "armagon_wlaseratk2",
            operations: &[MonsterOp::Action("hiparma:armagon_watk1")],
        },
    ),
    (
        "armagon_wlaseratk2",
        MonsterFrameLine {
            frame: 13,
            next: "armagon_wlaseratk3",
            operations: &[MonsterOp::Action("hiparma:armagon_watk2")],
        },
    ),
    (
        "armagon_wlaseratk3",
        MonsterFrameLine {
            frame: 14,
            next: "armagon_wlaseratk4",
            operations: &[MonsterOp::Action("hiparma:armagon_watk1")],
        },
    ),
    (
        "armagon_wlaseratk4",
        MonsterFrameLine {
            frame: 15,
            next: "armagon_wlaseratk5",
            operations: &[MonsterOp::Action("hiparma:armagon_watk4")],
        },
    ),
    (
        "armagon_wlaseratk5",
        MonsterFrameLine {
            frame: 16,
            next: "armagon_wlaseratk6",
            operations: &[MonsterOp::Action("hiparma:armagon_watk1")],
        },
    ),
    (
        "armagon_wlaseratk6",
        MonsterFrameLine {
            frame: 17,
            next: "armagon_wlaseratk7",
            operations: &[MonsterOp::Action("hiparma:armagon_wlaseratk6")],
        },
    ),
    (
        "armagon_wlaseratk7",
        MonsterFrameLine {
            frame: 18,
            next: "armagon_wlaseratk8",
            operations: &[MonsterOp::Action("hiparma:armagon_watk1")],
        },
    ),
    (
        "armagon_wlaseratk8",
        MonsterFrameLine {
            frame: 19,
            next: "armagon_wlaseratk9",
            operations: &[MonsterOp::Action("hiparma:armagon_watk2")],
        },
    ),
    (
        "armagon_wlaseratk9",
        MonsterFrameLine {
            frame: 20,
            next: "armagon_wlaseratk10",
            operations: &[MonsterOp::Action("hiparma:armagon_watk1")],
        },
    ),
    (
        "armagon_wlaseratk10",
        MonsterFrameLine {
            frame: 21,
            next: "armagon_wlaseratk11",
            operations: &[MonsterOp::Action("hiparma:armagon_watk4")],
        },
    ),
    (
        "armagon_wlaseratk11",
        MonsterFrameLine {
            frame: 22,
            next: "armagon_wlaseratk13",
            operations: &[MonsterOp::Action("hiparma:armagon_wlaseratk11")],
        },
    ),
    (
        "armagon_wlaseratk13",
        MonsterFrameLine {
            frame: 23,
            next: "armagon_run1",
            operations: &[MonsterOp::Action("hiparma:armagon_watk13")],
        },
    ),
    (
        "armagon_overleft1",
        MonsterFrameLine {
            frame: 25,
            next: "armagon_overleft2",
            operations: &[MonsterOp::Action("hiparma:armagon_overleft1")],
        },
    ),
    (
        "armagon_overleft2",
        MonsterFrameLine {
            frame: 26,
            next: "armagon_overleft3",
            operations: &[MonsterOp::Action("armagon_overleft_think")],
        },
    ),
    (
        "armagon_overleft3",
        MonsterFrameLine {
            frame: 27,
            next: "armagon_overleft4",
            operations: &[MonsterOp::Action("hiparma:armagon_overleft3")],
        },
    ),
    (
        "armagon_overleft4",
        MonsterFrameLine {
            frame: 28,
            next: "armagon_overleft5",
            operations: &[MonsterOp::Action("armagon_overleft_think")],
        },
    ),
    (
        "armagon_overleft5",
        MonsterFrameLine {
            frame: 29,
            next: "armagon_overleft6",
            operations: &[MonsterOp::Action("hiparma:armagon_overleft5")],
        },
    ),
    (
        "armagon_overleft6",
        MonsterFrameLine {
            frame: 30,
            next: "armagon_overleft7",
            operations: &[MonsterOp::Action("armagon_overleft_think")],
        },
    ),
    (
        "armagon_overleft7",
        MonsterFrameLine {
            frame: 31,
            next: "armagon_overleft8",
            operations: &[MonsterOp::Action("armagon_overleft_think")],
        },
    ),
    (
        "armagon_overleft8",
        MonsterFrameLine {
            frame: 32,
            next: "armagon_overleft9",
            operations: &[MonsterOp::Action("hiparma:armagon_overleft3")],
        },
    ),
    (
        "armagon_overleft9",
        MonsterFrameLine {
            frame: 33,
            next: "armagon_overleft10",
            operations: &[MonsterOp::Action("armagon_overleft_think")],
        },
    ),
    (
        "armagon_overleft10",
        MonsterFrameLine {
            frame: 34,
            next: "armagon_overleft11",
            operations: &[MonsterOp::Action("hiparma:armagon_overleft5")],
        },
    ),
    (
        "armagon_overleft11",
        MonsterFrameLine {
            frame: 35,
            next: "armagon_overleft12",
            operations: &[MonsterOp::Action("hiparma:armagon_overleft11")],
        },
    ),
    (
        "armagon_overleft12",
        MonsterFrameLine {
            frame: 36,
            next: "armagon_overleft13",
            operations: &[MonsterOp::Action("hiparma:armagon_overleft12")],
        },
    ),
    (
        "armagon_overleft13",
        MonsterFrameLine {
            frame: 37,
            next: "armagon_overleft14",
            operations: &[MonsterOp::Action("armagon_overleft_think")],
        },
    ),
    (
        "armagon_overleft14",
        MonsterFrameLine {
            frame: 38,
            next: "armagon_overleft15",
            operations: &[MonsterOp::Action("armagon_overleft_think")],
        },
    ),
    (
        "armagon_overleft15",
        MonsterFrameLine {
            frame: 39,
            next: "armagon_run1",
            operations: &[
                MonsterOp::Action("armagon_overleft_think"),
                MonsterOp::Action("SUB_AttackFinished(1)"),
            ],
        },
    ),
    (
        "armagon_overright1",
        MonsterFrameLine {
            frame: 40,
            next: "armagon_overright2",
            operations: &[MonsterOp::Action("hiparma:armagon_overright1")],
        },
    ),
    (
        "armagon_overright2",
        MonsterFrameLine {
            frame: 41,
            next: "armagon_overright3",
            operations: &[MonsterOp::Action("armagon_overright_think")],
        },
    ),
    (
        "armagon_overright3",
        MonsterFrameLine {
            frame: 42,
            next: "armagon_overright4",
            operations: &[MonsterOp::Action("hiparma:armagon_overright3")],
        },
    ),
    (
        "armagon_overright4",
        MonsterFrameLine {
            frame: 43,
            next: "armagon_overright5",
            operations: &[MonsterOp::Action("armagon_overright_think")],
        },
    ),
    (
        "armagon_overright5",
        MonsterFrameLine {
            frame: 44,
            next: "armagon_overright6",
            operations: &[MonsterOp::Action("hiparma:armagon_overright5")],
        },
    ),
    (
        "armagon_overright6",
        MonsterFrameLine {
            frame: 45,
            next: "armagon_overright7",
            operations: &[MonsterOp::Action("hiparma:armagon_overright6")],
        },
    ),
    (
        "armagon_overright7",
        MonsterFrameLine {
            frame: 46,
            next: "armagon_overright8",
            operations: &[MonsterOp::Action("armagon_overright_think")],
        },
    ),
    (
        "armagon_overright8",
        MonsterFrameLine {
            frame: 47,
            next: "armagon_overright9",
            operations: &[MonsterOp::Action("hiparma:armagon_overright3")],
        },
    ),
    (
        "armagon_overright9",
        MonsterFrameLine {
            frame: 48,
            next: "armagon_overright10",
            operations: &[MonsterOp::Action("armagon_overright_think")],
        },
    ),
    (
        "armagon_overright10",
        MonsterFrameLine {
            frame: 49,
            next: "armagon_overright11",
            operations: &[MonsterOp::Action("hiparma:armagon_overright10")],
        },
    ),
    (
        "armagon_overright11",
        MonsterFrameLine {
            frame: 50,
            next: "armagon_overright12",
            operations: &[MonsterOp::Action("armagon_overright_think")],
        },
    ),
    (
        "armagon_overright12",
        MonsterFrameLine {
            frame: 51,
            next: "armagon_run1",
            operations: &[
                MonsterOp::Action("armagon_overright_think"),
                MonsterOp::Action("SUB_AttackFinished(1)"),
            ],
        },
    ),
    (
        "armagon_plant1",
        MonsterFrameLine {
            frame: 64,
            next: "armagon_plant1",
            operations: &[
                MonsterOp::Action("armagon_stand_attack"),
                MonsterOp::Action("armagon_think"),
            ],
        },
    ),
    (
        "armagon_stop1",
        MonsterFrameLine {
            frame: 84,
            next: "armagon_stop2",
            operations: &[MonsterOp::Action("armagon_think")],
        },
    ),
    (
        "armagon_stop2",
        MonsterFrameLine {
            frame: 85,
            next: "armagon_plant1",
            operations: &[MonsterOp::Action("hiparma:armagon_stop2")],
        },
    ),
    (
        "armagon_satk1",
        MonsterFrameLine {
            frame: 52,
            next: "armagon_satk2",
            operations: &[MonsterOp::Action("armagon_think")],
        },
    ),
    (
        "armagon_satk2",
        MonsterFrameLine {
            frame: 53,
            next: "armagon_satk3",
            operations: &[MonsterOp::Action("armagon_think")],
        },
    ),
    (
        "armagon_satk3",
        MonsterFrameLine {
            frame: 54,
            next: "armagon_satk4",
            operations: &[MonsterOp::Action("armagon_think")],
        },
    ),
    (
        "armagon_satk4",
        MonsterFrameLine {
            frame: 55,
            next: "armagon_satk5",
            operations: &[MonsterOp::Action("armagon_think")],
        },
    ),
    (
        "armagon_satk5",
        MonsterFrameLine {
            frame: 56,
            next: "armagon_satk6",
            operations: &[MonsterOp::Action("armagon_think")],
        },
    ),
    (
        "armagon_satk6",
        MonsterFrameLine {
            frame: 57,
            next: "armagon_satk7",
            operations: &[MonsterOp::Action("hiparma:armagon_stop2")],
        },
    ),
    (
        "armagon_satk7",
        MonsterFrameLine {
            frame: 58,
            next: "armagon_satk8",
            operations: &[MonsterOp::Action("armagon_think")],
        },
    ),
    (
        "armagon_satk8",
        MonsterFrameLine {
            frame: 59,
            next: "armagon_satk9",
            operations: &[MonsterOp::Action("armagon_think")],
        },
    ),
    (
        "armagon_satk9",
        MonsterFrameLine {
            frame: 60,
            next: "armagon_satk10",
            operations: &[MonsterOp::Action("hiparma:armagon_satk9")],
        },
    ),
    (
        "armagon_satk10",
        MonsterFrameLine {
            frame: 61,
            next: "armagon_satk11",
            operations: &[MonsterOp::Action("armagon_think")],
        },
    ),
    (
        "armagon_satk11",
        MonsterFrameLine {
            frame: 60,
            next: "armagon_satk12",
            operations: &[MonsterOp::Action("hiparma:armagon_satk9")],
        },
    ),
    (
        "armagon_satk12",
        MonsterFrameLine {
            frame: 61,
            next: "armagon_satk13",
            operations: &[MonsterOp::Action("armagon_think")],
        },
    ),
    (
        "armagon_satk13",
        MonsterFrameLine {
            frame: 60,
            next: "armagon_satk14",
            operations: &[MonsterOp::Action("hiparma:armagon_satk9")],
        },
    ),
    (
        "armagon_satk14",
        MonsterFrameLine {
            frame: 61,
            next: "armagon_satk15",
            operations: &[MonsterOp::Action("armagon_think")],
        },
    ),
    (
        "armagon_satk15",
        MonsterFrameLine {
            frame: 62,
            next: "armagon_satk16",
            operations: &[MonsterOp::Action("armagon_think")],
        },
    ),
    (
        "armagon_satk16",
        MonsterFrameLine {
            frame: 63,
            next: "armagon_plant1",
            operations: &[
                MonsterOp::Action("armagon_think"),
                MonsterOp::Action("SUB_AttackFinished(0.3)"),
            ],
        },
    ),
    (
        "armagon_slaser1",
        MonsterFrameLine {
            frame: 52,
            next: "armagon_slaser2",
            operations: &[MonsterOp::Action("armagon_think")],
        },
    ),
    (
        "armagon_slaser2",
        MonsterFrameLine {
            frame: 53,
            next: "armagon_slaser3",
            operations: &[MonsterOp::Action("armagon_think")],
        },
    ),
    (
        "armagon_slaser3",
        MonsterFrameLine {
            frame: 54,
            next: "armagon_slaser4",
            operations: &[MonsterOp::Action("armagon_think")],
        },
    ),
    (
        "armagon_slaser4",
        MonsterFrameLine {
            frame: 55,
            next: "armagon_slaser5",
            operations: &[MonsterOp::Action("armagon_think")],
        },
    ),
    (
        "armagon_slaser5",
        MonsterFrameLine {
            frame: 56,
            next: "armagon_slaser6",
            operations: &[MonsterOp::Action("armagon_think")],
        },
    ),
    (
        "armagon_slaser6",
        MonsterFrameLine {
            frame: 57,
            next: "armagon_slaser7",
            operations: &[MonsterOp::Action("hiparma:armagon_stop2")],
        },
    ),
    (
        "armagon_slaser7",
        MonsterFrameLine {
            frame: 58,
            next: "armagon_slaser8",
            operations: &[MonsterOp::Action("armagon_think")],
        },
    ),
    (
        "armagon_slaser8",
        MonsterFrameLine {
            frame: 59,
            next: "armagon_slaser9",
            operations: &[MonsterOp::Action("armagon_think")],
        },
    ),
    (
        "armagon_slaser9",
        MonsterFrameLine {
            frame: 60,
            next: "armagon_slaser10",
            operations: &[
                MonsterOp::Action("armagon_think"),
                MonsterOp::Action("armagon_launch_laser(40)"),
                MonsterOp::Action("armagon_launch_laser(-40)"),
            ],
        },
    ),
    (
        "armagon_slaser10",
        MonsterFrameLine {
            frame: 61,
            next: "armagon_slaser11",
            operations: &[MonsterOp::Action("armagon_think")],
        },
    ),
    (
        "armagon_slaser11",
        MonsterFrameLine {
            frame: 60,
            next: "armagon_slaser12",
            operations: &[
                MonsterOp::Action("armagon_think"),
                MonsterOp::Action("armagon_launch_laser(40)"),
                MonsterOp::Action("armagon_launch_laser(-40)"),
            ],
        },
    ),
    (
        "armagon_slaser12",
        MonsterFrameLine {
            frame: 61,
            next: "armagon_slaser13",
            operations: &[MonsterOp::Action("armagon_think")],
        },
    ),
    (
        "armagon_slaser13",
        MonsterFrameLine {
            frame: 60,
            next: "armagon_slaser14",
            operations: &[
                MonsterOp::Action("armagon_think"),
                MonsterOp::Action("armagon_launch_laser(40)"),
                MonsterOp::Action("armagon_launch_laser(-40)"),
            ],
        },
    ),
    (
        "armagon_slaser14",
        MonsterFrameLine {
            frame: 61,
            next: "armagon_slaser15",
            operations: &[MonsterOp::Action("armagon_think")],
        },
    ),
    (
        "armagon_slaser15",
        MonsterFrameLine {
            frame: 60,
            next: "armagon_slaser16",
            operations: &[
                MonsterOp::Action("armagon_think"),
                MonsterOp::Action("armagon_launch_laser(40)"),
                MonsterOp::Action("armagon_launch_laser(-40)"),
            ],
        },
    ),
    (
        "armagon_slaser16",
        MonsterFrameLine {
            frame: 61,
            next: "armagon_slaser17",
            operations: &[MonsterOp::Action("armagon_think")],
        },
    ),
    (
        "armagon_slaser17",
        MonsterFrameLine {
            frame: 60,
            next: "armagon_slaser18",
            operations: &[
                MonsterOp::Action("armagon_think"),
                MonsterOp::Action("armagon_launch_laser(40)"),
                MonsterOp::Action("armagon_launch_laser(-40)"),
            ],
        },
    ),
    (
        "armagon_slaser18",
        MonsterFrameLine {
            frame: 61,
            next: "armagon_slaser19",
            operations: &[MonsterOp::Action("armagon_think")],
        },
    ),
    (
        "armagon_slaser19",
        MonsterFrameLine {
            frame: 62,
            next: "armagon_slaser20",
            operations: &[MonsterOp::Action("armagon_think")],
        },
    ),
    (
        "armagon_slaser20",
        MonsterFrameLine {
            frame: 63,
            next: "armagon_plant1",
            operations: &[
                MonsterOp::Action("armagon_think"),
                MonsterOp::Action("SUB_AttackFinished(0.3)"),
            ],
        },
    ),
    (
        "armagon_die1",
        MonsterFrameLine {
            frame: 84,
            next: "armagon_die2",
            operations: &[MonsterOp::Action("hiparma:armagon_stand2")],
        },
    ),
    (
        "armagon_die2",
        MonsterFrameLine {
            frame: 85,
            next: "armagon_die3",
            operations: &[MonsterOp::Action("hiparma:armagon_stand2")],
        },
    ),
    (
        "armagon_die3",
        MonsterFrameLine {
            frame: 86,
            next: "armagon_die4",
            operations: &[MonsterOp::Action("hiparma:armagon_stand2")],
        },
    ),
    (
        "armagon_die4",
        MonsterFrameLine {
            frame: 87,
            next: "armagon_die5",
            operations: &[MonsterOp::Action("hiparma:armagon_die4")],
        },
    ),
    (
        "armagon_die5",
        MonsterFrameLine {
            frame: 88,
            next: "armagon_die6",
            operations: &[MonsterOp::Action("hiparma:armagon_stand2")],
        },
    ),
    (
        "armagon_die6",
        MonsterFrameLine {
            frame: 89,
            next: "armagon_die7",
            operations: &[MonsterOp::Action("hiparma:armagon_stand2")],
        },
    ),
    (
        "armagon_die7",
        MonsterFrameLine {
            frame: 90,
            next: "armagon_die8",
            operations: &[MonsterOp::Action("hiparma:armagon_stand2")],
        },
    ),
    (
        "armagon_die8",
        MonsterFrameLine {
            frame: 91,
            next: "armagon_die9",
            operations: &[MonsterOp::Action("hiparma:armagon_die8")],
        },
    ),
    (
        "armagon_die9",
        MonsterFrameLine {
            frame: 92,
            next: "armagon_die10",
            operations: &[MonsterOp::Action("hiparma:armagon_stand2")],
        },
    ),
    (
        "armagon_die10",
        MonsterFrameLine {
            frame: 93,
            next: "armagon_die11",
            operations: &[MonsterOp::Action("hiparma:armagon_stand2")],
        },
    ),
    (
        "armagon_die11",
        MonsterFrameLine {
            frame: 94,
            next: "armagon_die12",
            operations: &[MonsterOp::Action("hiparma:armagon_stand2")],
        },
    ),
    (
        "armagon_die12",
        MonsterFrameLine {
            frame: 95,
            next: "armagon_die13",
            operations: &[MonsterOp::Action("hiparma:armagon_stand2")],
        },
    ),
    (
        "armagon_die13",
        MonsterFrameLine {
            frame: 96,
            next: "armagon_die14",
            operations: &[MonsterOp::Action("hiparma:armagon_stand2")],
        },
    ),
    (
        "armagon_die14",
        MonsterFrameLine {
            frame: 97,
            next: "armagon_die14",
            operations: &[MonsterOp::Action("hiparma:armagon_die14")],
        },
    ),
];

/// Frames for `hipdecoy.ts` (2 frames).
pub const HIPDECOY_FRAMES: &[(&str, MonsterFrameLine)] = &[
    (
        "decoy_stand1",
        MonsterFrameLine {
            frame: 17,
            next: "decoy_stand1",
            operations: &[MonsterOp::Action("hipdecoy:decoy_stand1")],
        },
    ),
    (
        "decoy_walk1",
        MonsterFrameLine {
            frame: 6,
            next: "decoy_walk1",
            operations: &[MonsterOp::Action("hipdecoy:decoy_walk1")],
        },
    ),
];

/// Frames for `hipgrem.ts` (188 frames).
pub const HIPGREM_FRAMES: &[(&str, MonsterFrameLine)] = &[
    (
        "gremlin_stand1",
        MonsterFrameLine {
            frame: 0,
            next: "gremlin_stand2",
            operations: &[MonsterOp::Action("hipgrem:gremlin_stand1")],
        },
    ),
    (
        "gremlin_stand2",
        MonsterFrameLine {
            frame: 1,
            next: "gremlin_stand3",
            operations: &[MonsterOp::Action("hipgrem:gremlin_stand1")],
        },
    ),
    (
        "gremlin_stand3",
        MonsterFrameLine {
            frame: 2,
            next: "gremlin_stand4",
            operations: &[MonsterOp::Action("hipgrem:gremlin_stand1")],
        },
    ),
    (
        "gremlin_stand4",
        MonsterFrameLine {
            frame: 3,
            next: "gremlin_stand5",
            operations: &[MonsterOp::Action("hipgrem:gremlin_stand1")],
        },
    ),
    (
        "gremlin_stand5",
        MonsterFrameLine {
            frame: 4,
            next: "gremlin_stand6",
            operations: &[MonsterOp::Action("hipgrem:gremlin_stand1")],
        },
    ),
    (
        "gremlin_stand6",
        MonsterFrameLine {
            frame: 5,
            next: "gremlin_stand7",
            operations: &[MonsterOp::Action("hipgrem:gremlin_stand1")],
        },
    ),
    (
        "gremlin_stand7",
        MonsterFrameLine {
            frame: 6,
            next: "gremlin_stand8",
            operations: &[MonsterOp::Action("hipgrem:gremlin_stand1")],
        },
    ),
    (
        "gremlin_stand8",
        MonsterFrameLine {
            frame: 7,
            next: "gremlin_stand9",
            operations: &[MonsterOp::Action("hipgrem:gremlin_stand1")],
        },
    ),
    (
        "gremlin_stand9",
        MonsterFrameLine {
            frame: 8,
            next: "gremlin_stand10",
            operations: &[MonsterOp::Action("hipgrem:gremlin_stand1")],
        },
    ),
    (
        "gremlin_stand10",
        MonsterFrameLine {
            frame: 9,
            next: "gremlin_stand11",
            operations: &[MonsterOp::Action("hipgrem:gremlin_stand1")],
        },
    ),
    (
        "gremlin_stand11",
        MonsterFrameLine {
            frame: 10,
            next: "gremlin_stand12",
            operations: &[MonsterOp::Action("hipgrem:gremlin_stand1")],
        },
    ),
    (
        "gremlin_stand12",
        MonsterFrameLine {
            frame: 11,
            next: "gremlin_stand13",
            operations: &[MonsterOp::Action("hipgrem:gremlin_stand1")],
        },
    ),
    (
        "gremlin_stand13",
        MonsterFrameLine {
            frame: 12,
            next: "gremlin_stand14",
            operations: &[MonsterOp::Action("hipgrem:gremlin_stand1")],
        },
    ),
    (
        "gremlin_stand14",
        MonsterFrameLine {
            frame: 13,
            next: "gremlin_stand15",
            operations: &[MonsterOp::Action("hipgrem:gremlin_stand1")],
        },
    ),
    (
        "gremlin_stand15",
        MonsterFrameLine {
            frame: 14,
            next: "gremlin_stand16",
            operations: &[MonsterOp::Action("hipgrem:gremlin_stand1")],
        },
    ),
    (
        "gremlin_stand16",
        MonsterFrameLine {
            frame: 15,
            next: "gremlin_stand17",
            operations: &[MonsterOp::Action("hipgrem:gremlin_stand1")],
        },
    ),
    (
        "gremlin_stand17",
        MonsterFrameLine {
            frame: 16,
            next: "gremlin_stand1",
            operations: &[MonsterOp::Action("hipgrem:gremlin_stand1")],
        },
    ),
    (
        "gremlin_walk1",
        MonsterFrameLine {
            frame: 17,
            next: "gremlin_walk2",
            operations: &[
                MonsterOp::Sound {
                    path: "grem/idle.wav",
                    channel: "voice",
                    attenuation: 2,
                    comparison: "less",
                    chance: 0.1,
                },
                MonsterOp::Action("gremlin_walk(8)"),
            ],
        },
    ),
    (
        "gremlin_walk2",
        MonsterFrameLine {
            frame: 18,
            next: "gremlin_walk3",
            operations: &[MonsterOp::Action("gremlin_walk(8)")],
        },
    ),
    (
        "gremlin_walk3",
        MonsterFrameLine {
            frame: 19,
            next: "gremlin_walk4",
            operations: &[MonsterOp::Action("gremlin_walk(8)")],
        },
    ),
    (
        "gremlin_walk4",
        MonsterFrameLine {
            frame: 20,
            next: "gremlin_walk5",
            operations: &[MonsterOp::Action("gremlin_walk(8)")],
        },
    ),
    (
        "gremlin_walk5",
        MonsterFrameLine {
            frame: 21,
            next: "gremlin_walk6",
            operations: &[MonsterOp::Action("gremlin_walk(8)")],
        },
    ),
    (
        "gremlin_walk6",
        MonsterFrameLine {
            frame: 22,
            next: "gremlin_walk7",
            operations: &[MonsterOp::Action("gremlin_walk(8)")],
        },
    ),
    (
        "gremlin_walk7",
        MonsterFrameLine {
            frame: 23,
            next: "gremlin_walk8",
            operations: &[MonsterOp::Action("gremlin_walk(8)")],
        },
    ),
    (
        "gremlin_walk8",
        MonsterFrameLine {
            frame: 24,
            next: "gremlin_walk9",
            operations: &[MonsterOp::Action("gremlin_walk(8)")],
        },
    ),
    (
        "gremlin_walk9",
        MonsterFrameLine {
            frame: 25,
            next: "gremlin_walk10",
            operations: &[MonsterOp::Action("gremlin_walk(8)")],
        },
    ),
    (
        "gremlin_walk10",
        MonsterFrameLine {
            frame: 26,
            next: "gremlin_walk11",
            operations: &[MonsterOp::Action("gremlin_walk(8)")],
        },
    ),
    (
        "gremlin_walk11",
        MonsterFrameLine {
            frame: 27,
            next: "gremlin_walk12",
            operations: &[MonsterOp::Action("gremlin_walk(8)")],
        },
    ),
    (
        "gremlin_walk12",
        MonsterFrameLine {
            frame: 28,
            next: "gremlin_walk1",
            operations: &[MonsterOp::Action("gremlin_walk(8)")],
        },
    ),
    (
        "gremlin_run1",
        MonsterFrameLine {
            frame: 29,
            next: "gremlin_run2",
            operations: &[
                MonsterOp::Sound {
                    path: "grem/idle.wav",
                    channel: "voice",
                    attenuation: 2,
                    comparison: "less",
                    chance: 0.1,
                },
                MonsterOp::Action("gremlin_run(0)"),
            ],
        },
    ),
    (
        "gremlin_run2",
        MonsterFrameLine {
            frame: 30,
            next: "gremlin_run3",
            operations: &[MonsterOp::Action("gremlin_run(8)")],
        },
    ),
    (
        "gremlin_run3",
        MonsterFrameLine {
            frame: 31,
            next: "gremlin_run4",
            operations: &[MonsterOp::Action("gremlin_run(12)")],
        },
    ),
    (
        "gremlin_run4",
        MonsterFrameLine {
            frame: 32,
            next: "gremlin_run5",
            operations: &[MonsterOp::Action("gremlin_run(16)")],
        },
    ),
    (
        "gremlin_run5",
        MonsterFrameLine {
            frame: 33,
            next: "gremlin_run6",
            operations: &[MonsterOp::Action("gremlin_run(16)")],
        },
    ),
    (
        "gremlin_run6",
        MonsterFrameLine {
            frame: 34,
            next: "gremlin_run7",
            operations: &[MonsterOp::Action("gremlin_run(12)")],
        },
    ),
    (
        "gremlin_run7",
        MonsterFrameLine {
            frame: 35,
            next: "gremlin_run8",
            operations: &[MonsterOp::Action("gremlin_run(8)")],
        },
    ),
    (
        "gremlin_run8",
        MonsterFrameLine {
            frame: 36,
            next: "gremlin_run9",
            operations: &[MonsterOp::Action("gremlin_run(0)")],
        },
    ),
    (
        "gremlin_run9",
        MonsterFrameLine {
            frame: 37,
            next: "gremlin_run10",
            operations: &[MonsterOp::Action("gremlin_run(8)")],
        },
    ),
    (
        "gremlin_run10",
        MonsterFrameLine {
            frame: 38,
            next: "gremlin_run11",
            operations: &[MonsterOp::Action("gremlin_run(12)")],
        },
    ),
    (
        "gremlin_run11",
        MonsterFrameLine {
            frame: 39,
            next: "gremlin_run12",
            operations: &[MonsterOp::Action("gremlin_run(16)")],
        },
    ),
    (
        "gremlin_run12",
        MonsterFrameLine {
            frame: 40,
            next: "gremlin_run1",
            operations: &[MonsterOp::Action("gremlin_run(16)")],
        },
    ),
    (
        "gremlin_run13",
        MonsterFrameLine {
            frame: 41,
            next: "gremlin_run14",
            operations: &[MonsterOp::Action("gremlin_run(12)")],
        },
    ),
    (
        "gremlin_run14",
        MonsterFrameLine {
            frame: 42,
            next: "gremlin_run15",
            operations: &[MonsterOp::Action("gremlin_run(8)")],
        },
    ),
    (
        "gremlin_run15",
        MonsterFrameLine {
            frame: 43,
            next: "gremlin_run1",
            operations: &[MonsterOp::Action("gremlin_run(0)")],
        },
    ),
    (
        "gremlin_jump1",
        MonsterFrameLine {
            frame: 44,
            next: "gremlin_jump2",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "gremlin_jump2",
        MonsterFrameLine {
            frame: 45,
            next: "gremlin_jump3",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "gremlin_jump3",
        MonsterFrameLine {
            frame: 46,
            next: "gremlin_jump4",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "gremlin_jump4",
        MonsterFrameLine {
            frame: 47,
            next: "gremlin_jump5",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "gremlin_jump5",
        MonsterFrameLine {
            frame: 48,
            next: "gremlin_jump6",
            operations: &[MonsterOp::Action("hipgrem:gremlin_jump5")],
        },
    ),
    (
        "gremlin_jump6",
        MonsterFrameLine {
            frame: 49,
            next: "gremlin_jump7",
            operations: &[],
        },
    ),
    (
        "gremlin_jump7",
        MonsterFrameLine {
            frame: 50,
            next: "gremlin_jump8",
            operations: &[],
        },
    ),
    (
        "gremlin_jump8",
        MonsterFrameLine {
            frame: 51,
            next: "gremlin_jump9",
            operations: &[],
        },
    ),
    (
        "gremlin_jump9",
        MonsterFrameLine {
            frame: 52,
            next: "gremlin_jump10",
            operations: &[],
        },
    ),
    (
        "gremlin_jump10",
        MonsterFrameLine {
            frame: 53,
            next: "gremlin_jump11",
            operations: &[],
        },
    ),
    (
        "gremlin_jump11",
        MonsterFrameLine {
            frame: 54,
            next: "gremlin_jump1",
            operations: &[MonsterOp::Action("hipgrem:gremlin_jump11")],
        },
    ),
    (
        "gremlin_jump12",
        MonsterFrameLine {
            frame: 55,
            next: "gremlin_jump13",
            operations: &[],
        },
    ),
    (
        "gremlin_jump13",
        MonsterFrameLine {
            frame: 56,
            next: "gremlin_jump14",
            operations: &[],
        },
    ),
    (
        "gremlin_jump14",
        MonsterFrameLine {
            frame: 57,
            next: "gremlin_jump15",
            operations: &[],
        },
    ),
    (
        "gremlin_jump15",
        MonsterFrameLine {
            frame: 58,
            next: "gremlin_jump16",
            operations: &[],
        },
    ),
    (
        "gremlin_jump16",
        MonsterFrameLine {
            frame: 59,
            next: "gremlin_run1",
            operations: &[],
        },
    ),
    (
        "gremlin_shot1",
        MonsterFrameLine {
            frame: 135,
            next: "gremlin_shot2",
            operations: &[MonsterOp::Action("hipgrem:gremlin_shot1")],
        },
    ),
    (
        "gremlin_shot2",
        MonsterFrameLine {
            frame: 136,
            next: "gremlin_shot3",
            operations: &[],
        },
    ),
    (
        "gremlin_shot3",
        MonsterFrameLine {
            frame: 137,
            next: "gremlin_shot4",
            operations: &[],
        },
    ),
    (
        "gremlin_shot4",
        MonsterFrameLine {
            frame: 138,
            next: "gremlin_shot5",
            operations: &[],
        },
    ),
    (
        "gremlin_shot5",
        MonsterFrameLine {
            frame: 139,
            next: "gremlin_shot6",
            operations: &[],
        },
    ),
    (
        "gremlin_shot6",
        MonsterFrameLine {
            frame: 140,
            next: "gremlin_run1",
            operations: &[],
        },
    ),
    (
        "gremlin_nail1",
        MonsterFrameLine {
            frame: 135,
            next: "gremlin_nail2",
            operations: &[MonsterOp::Action("hipgrem:gremlin_nail1")],
        },
    ),
    (
        "gremlin_nail2",
        MonsterFrameLine {
            frame: 135,
            next: "gremlin_nail3",
            operations: &[MonsterOp::Action("hipgrem:gremlin_nail1")],
        },
    ),
    (
        "gremlin_nail3",
        MonsterFrameLine {
            frame: 135,
            next: "gremlin_nail4",
            operations: &[MonsterOp::Action("hipgrem:gremlin_nail1")],
        },
    ),
    (
        "gremlin_nail4",
        MonsterFrameLine {
            frame: 135,
            next: "gremlin_nail5",
            operations: &[MonsterOp::Action("hipgrem:gremlin_nail1")],
        },
    ),
    (
        "gremlin_nail5",
        MonsterFrameLine {
            frame: 135,
            next: "gremlin_nail6",
            operations: &[MonsterOp::Action("hipgrem:gremlin_nail1")],
        },
    ),
    (
        "gremlin_nail6",
        MonsterFrameLine {
            frame: 135,
            next: "gremlin_nail7",
            operations: &[MonsterOp::Action("hipgrem:gremlin_nail1")],
        },
    ),
    (
        "gremlin_nail7",
        MonsterFrameLine {
            frame: 135,
            next: "gremlin_run1",
            operations: &[],
        },
    ),
    (
        "gremlin_laser1",
        MonsterFrameLine {
            frame: 135,
            next: "gremlin_laser2",
            operations: &[MonsterOp::Action("hipgrem:gremlin_laser1")],
        },
    ),
    (
        "gremlin_laser2",
        MonsterFrameLine {
            frame: 135,
            next: "gremlin_laser3",
            operations: &[MonsterOp::Action("hipgrem:gremlin_laser1")],
        },
    ),
    (
        "gremlin_laser3",
        MonsterFrameLine {
            frame: 135,
            next: "gremlin_laser4",
            operations: &[MonsterOp::Action("hipgrem:gremlin_laser1")],
        },
    ),
    (
        "gremlin_laser4",
        MonsterFrameLine {
            frame: 135,
            next: "gremlin_laser5",
            operations: &[MonsterOp::Action("hipgrem:gremlin_laser1")],
        },
    ),
    (
        "gremlin_laser5",
        MonsterFrameLine {
            frame: 135,
            next: "gremlin_laser6",
            operations: &[MonsterOp::Action("hipgrem:gremlin_laser1")],
        },
    ),
    (
        "gremlin_laser6",
        MonsterFrameLine {
            frame: 135,
            next: "gremlin_laser7",
            operations: &[MonsterOp::Action("hipgrem:gremlin_laser1")],
        },
    ),
    (
        "gremlin_laser7",
        MonsterFrameLine {
            frame: 135,
            next: "gremlin_run1",
            operations: &[],
        },
    ),
    (
        "gremlin_light1",
        MonsterFrameLine {
            frame: 135,
            next: "gremlin_light2",
            operations: &[MonsterOp::Action("Gremlin_FireLightningGun")],
        },
    ),
    (
        "gremlin_light2",
        MonsterFrameLine {
            frame: 135,
            next: "gremlin_light3",
            operations: &[MonsterOp::Action("Gremlin_FireLightningGun")],
        },
    ),
    (
        "gremlin_light3",
        MonsterFrameLine {
            frame: 135,
            next: "gremlin_light4",
            operations: &[MonsterOp::Action("Gremlin_FireLightningGun")],
        },
    ),
    (
        "gremlin_light4",
        MonsterFrameLine {
            frame: 135,
            next: "gremlin_light5",
            operations: &[MonsterOp::Action("Gremlin_FireLightningGun")],
        },
    ),
    (
        "gremlin_light5",
        MonsterFrameLine {
            frame: 135,
            next: "gremlin_run1",
            operations: &[],
        },
    ),
    (
        "gremlin_rocket1",
        MonsterFrameLine {
            frame: 135,
            next: "gremlin_rocket2",
            operations: &[MonsterOp::Action("hipgrem:gremlin_shot1")],
        },
    ),
    (
        "gremlin_rocket2",
        MonsterFrameLine {
            frame: 136,
            next: "gremlin_rocket3",
            operations: &[],
        },
    ),
    (
        "gremlin_rocket3",
        MonsterFrameLine {
            frame: 137,
            next: "gremlin_rocket4",
            operations: &[],
        },
    ),
    (
        "gremlin_rocket4",
        MonsterFrameLine {
            frame: 138,
            next: "gremlin_rocket5",
            operations: &[],
        },
    ),
    (
        "gremlin_rocket5",
        MonsterFrameLine {
            frame: 139,
            next: "gremlin_rocket6",
            operations: &[],
        },
    ),
    (
        "gremlin_rocket6",
        MonsterFrameLine {
            frame: 140,
            next: "gremlin_run1",
            operations: &[],
        },
    ),
    (
        "gremlin_lunge1",
        MonsterFrameLine {
            frame: 124,
            next: "gremlin_lunge2",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 0,
            }],
        },
    ),
    (
        "gremlin_lunge2",
        MonsterFrameLine {
            frame: 125,
            next: "gremlin_lunge3",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 0,
            }],
        },
    ),
    (
        "gremlin_lunge3",
        MonsterFrameLine {
            frame: 126,
            next: "gremlin_lunge4",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 0,
            }],
        },
    ),
    (
        "gremlin_lunge4",
        MonsterFrameLine {
            frame: 127,
            next: "gremlin_lunge5",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 0,
            }],
        },
    ),
    (
        "gremlin_lunge5",
        MonsterFrameLine {
            frame: 128,
            next: "gremlin_lunge6",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 0,
            }],
        },
    ),
    (
        "gremlin_lunge6",
        MonsterFrameLine {
            frame: 129,
            next: "gremlin_lunge7",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 0,
            }],
        },
    ),
    (
        "gremlin_lunge7",
        MonsterFrameLine {
            frame: 130,
            next: "gremlin_lunge8",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 15,
            }],
        },
    ),
    (
        "gremlin_lunge8",
        MonsterFrameLine {
            frame: 131,
            next: "gremlin_lunge9",
            operations: &[
                MonsterOp::Ai {
                    mode: "charge",
                    distance: 0,
                },
                MonsterOp::Action("Gremlin_Melee(0)"),
            ],
        },
    ),
    (
        "gremlin_lunge9",
        MonsterFrameLine {
            frame: 132,
            next: "gremlin_lunge10",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 0,
            }],
        },
    ),
    (
        "gremlin_lunge10",
        MonsterFrameLine {
            frame: 133,
            next: "gremlin_lunge11",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 0,
            }],
        },
    ),
    (
        "gremlin_lunge11",
        MonsterFrameLine {
            frame: 134,
            next: "gremlin_run1",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 0,
            }],
        },
    ),
    (
        "gremlin_claw1",
        MonsterFrameLine {
            frame: 60,
            next: "gremlin_claw2",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 0,
            }],
        },
    ),
    (
        "gremlin_claw2",
        MonsterFrameLine {
            frame: 61,
            next: "gremlin_claw3",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 0,
            }],
        },
    ),
    (
        "gremlin_claw3",
        MonsterFrameLine {
            frame: 62,
            next: "gremlin_claw4",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 0,
            }],
        },
    ),
    (
        "gremlin_claw4",
        MonsterFrameLine {
            frame: 63,
            next: "gremlin_claw5",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 0,
            }],
        },
    ),
    (
        "gremlin_claw5",
        MonsterFrameLine {
            frame: 64,
            next: "gremlin_claw6",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 0,
            }],
        },
    ),
    (
        "gremlin_claw6",
        MonsterFrameLine {
            frame: 65,
            next: "gremlin_claw7",
            operations: &[
                MonsterOp::Ai {
                    mode: "charge",
                    distance: 0,
                },
                MonsterOp::Action("Gremlin_Melee(200)"),
            ],
        },
    ),
    (
        "gremlin_claw7",
        MonsterFrameLine {
            frame: 66,
            next: "gremlin_claw8",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 15,
            }],
        },
    ),
    (
        "gremlin_claw8",
        MonsterFrameLine {
            frame: 67,
            next: "gremlin_claw9",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 0,
            }],
        },
    ),
    (
        "gremlin_claw9",
        MonsterFrameLine {
            frame: 68,
            next: "gremlin_claw10",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 0,
            }],
        },
    ),
    (
        "gremlin_claw10",
        MonsterFrameLine {
            frame: 69,
            next: "gremlin_claw11",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 0,
            }],
        },
    ),
    (
        "gremlin_claw11",
        MonsterFrameLine {
            frame: 70,
            next: "gremlin_run1",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 0,
            }],
        },
    ),
    (
        "gremlin_gorge1",
        MonsterFrameLine {
            frame: 71,
            next: "gremlin_gorge2",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 1,
            }],
        },
    ),
    (
        "gremlin_gorge2",
        MonsterFrameLine {
            frame: 72,
            next: "gremlin_gorge3",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 1,
            }],
        },
    ),
    (
        "gremlin_gorge3",
        MonsterFrameLine {
            frame: 73,
            next: "gremlin_gorge4",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 2,
            }],
        },
    ),
    (
        "gremlin_gorge4",
        MonsterFrameLine {
            frame: 74,
            next: "gremlin_gorge5",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 0,
            }],
        },
    ),
    (
        "gremlin_gorge5",
        MonsterFrameLine {
            frame: 75,
            next: "gremlin_gorge6",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 0,
            }],
        },
    ),
    (
        "gremlin_gorge6",
        MonsterFrameLine {
            frame: 76,
            next: "gremlin_gorge7",
            operations: &[
                MonsterOp::Ai {
                    mode: "charge",
                    distance: 0,
                },
                MonsterOp::Action("Gremlin_Gorge(200)"),
            ],
        },
    ),
    (
        "gremlin_gorge7",
        MonsterFrameLine {
            frame: 77,
            next: "gremlin_gorge8",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 0,
            }],
        },
    ),
    (
        "gremlin_gorge8",
        MonsterFrameLine {
            frame: 78,
            next: "gremlin_gorge9",
            operations: &[
                MonsterOp::Ai {
                    mode: "charge",
                    distance: 0,
                },
                MonsterOp::Action("Gremlin_Gorge(-200)"),
            ],
        },
    ),
    (
        "gremlin_gorge9",
        MonsterFrameLine {
            frame: 79,
            next: "gremlin_gorge10",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 0,
            }],
        },
    ),
    (
        "gremlin_gorge10",
        MonsterFrameLine {
            frame: 80,
            next: "gremlin_gorge11",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 0,
            }],
        },
    ),
    (
        "gremlin_gorge11",
        MonsterFrameLine {
            frame: 81,
            next: "gremlin_gorge12",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 0,
            }],
        },
    ),
    (
        "gremlin_gorge12",
        MonsterFrameLine {
            frame: 82,
            next: "gremlin_gorge13",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 0,
            }],
        },
    ),
    (
        "gremlin_gorge13",
        MonsterFrameLine {
            frame: 83,
            next: "gremlin_gorge1",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 0,
            }],
        },
    ),
    (
        "gremlin_look1",
        MonsterFrameLine {
            frame: 90,
            next: "gremlin_look2",
            operations: &[MonsterOp::Action("hipgrem:gremlin_look1")],
        },
    ),
    (
        "gremlin_look2",
        MonsterFrameLine {
            frame: 91,
            next: "gremlin_look3",
            operations: &[MonsterOp::Action("hipgrem:gremlin_look1")],
        },
    ),
    (
        "gremlin_look3",
        MonsterFrameLine {
            frame: 92,
            next: "gremlin_look4",
            operations: &[MonsterOp::Action("hipgrem:gremlin_look1")],
        },
    ),
    (
        "gremlin_look4",
        MonsterFrameLine {
            frame: 93,
            next: "gremlin_look5",
            operations: &[MonsterOp::Action("hipgrem:gremlin_look1")],
        },
    ),
    (
        "gremlin_look5",
        MonsterFrameLine {
            frame: 94,
            next: "gremlin_look6",
            operations: &[MonsterOp::Action("hipgrem:gremlin_look1")],
        },
    ),
    (
        "gremlin_look6",
        MonsterFrameLine {
            frame: 95,
            next: "gremlin_look7",
            operations: &[MonsterOp::Action("hipgrem:gremlin_look1")],
        },
    ),
    (
        "gremlin_look7",
        MonsterFrameLine {
            frame: 96,
            next: "gremlin_look8",
            operations: &[MonsterOp::Action("hipgrem:gremlin_look1")],
        },
    ),
    (
        "gremlin_look8",
        MonsterFrameLine {
            frame: 97,
            next: "gremlin_look9",
            operations: &[MonsterOp::Action("hipgrem:gremlin_look1")],
        },
    ),
    (
        "gremlin_look9",
        MonsterFrameLine {
            frame: 98,
            next: "gremlin_run1",
            operations: &[MonsterOp::Action("hipgrem:gremlin_look9")],
        },
    ),
    (
        "gremlin_glook1",
        MonsterFrameLine {
            frame: 141,
            next: "gremlin_glook2",
            operations: &[],
        },
    ),
    (
        "gremlin_glook2",
        MonsterFrameLine {
            frame: 142,
            next: "gremlin_glook3",
            operations: &[],
        },
    ),
    (
        "gremlin_glook3",
        MonsterFrameLine {
            frame: 143,
            next: "gremlin_glook4",
            operations: &[],
        },
    ),
    (
        "gremlin_glook4",
        MonsterFrameLine {
            frame: 144,
            next: "gremlin_glook5",
            operations: &[],
        },
    ),
    (
        "gremlin_glook5",
        MonsterFrameLine {
            frame: 145,
            next: "gremlin_glook6",
            operations: &[],
        },
    ),
    (
        "gremlin_glook6",
        MonsterFrameLine {
            frame: 146,
            next: "gremlin_glook7",
            operations: &[],
        },
    ),
    (
        "gremlin_glook7",
        MonsterFrameLine {
            frame: 147,
            next: "gremlin_glook8",
            operations: &[],
        },
    ),
    (
        "gremlin_glook8",
        MonsterFrameLine {
            frame: 148,
            next: "gremlin_glook9",
            operations: &[],
        },
    ),
    (
        "gremlin_glook9",
        MonsterFrameLine {
            frame: 149,
            next: "gremlin_glook10",
            operations: &[],
        },
    ),
    (
        "gremlin_glook10",
        MonsterFrameLine {
            frame: 150,
            next: "gremlin_glook11",
            operations: &[],
        },
    ),
    (
        "gremlin_glook11",
        MonsterFrameLine {
            frame: 151,
            next: "gremlin_glook12",
            operations: &[],
        },
    ),
    (
        "gremlin_glook12",
        MonsterFrameLine {
            frame: 152,
            next: "gremlin_glook13",
            operations: &[],
        },
    ),
    (
        "gremlin_glook13",
        MonsterFrameLine {
            frame: 153,
            next: "gremlin_glook14",
            operations: &[],
        },
    ),
    (
        "gremlin_glook14",
        MonsterFrameLine {
            frame: 154,
            next: "gremlin_glook15",
            operations: &[],
        },
    ),
    (
        "gremlin_glook15",
        MonsterFrameLine {
            frame: 155,
            next: "gremlin_glook16",
            operations: &[],
        },
    ),
    (
        "gremlin_glook16",
        MonsterFrameLine {
            frame: 156,
            next: "gremlin_glook17",
            operations: &[],
        },
    ),
    (
        "gremlin_glook17",
        MonsterFrameLine {
            frame: 157,
            next: "gremlin_glook18",
            operations: &[],
        },
    ),
    (
        "gremlin_glook18",
        MonsterFrameLine {
            frame: 158,
            next: "gremlin_glook19",
            operations: &[],
        },
    ),
    (
        "gremlin_glook19",
        MonsterFrameLine {
            frame: 159,
            next: "gremlin_glook20",
            operations: &[],
        },
    ),
    (
        "gremlin_glook20",
        MonsterFrameLine {
            frame: 160,
            next: "gremlin_glook20",
            operations: &[MonsterOp::Action("hipgrem:gremlin_glook20")],
        },
    ),
    (
        "gremlin_pain1",
        MonsterFrameLine {
            frame: 100,
            next: "gremlin_pain2",
            operations: &[MonsterOp::Action("ai_back(4)")],
        },
    ),
    (
        "gremlin_pain2",
        MonsterFrameLine {
            frame: 101,
            next: "gremlin_pain3",
            operations: &[MonsterOp::Action("ai_back(4)")],
        },
    ),
    (
        "gremlin_pain3",
        MonsterFrameLine {
            frame: 102,
            next: "gremlin_pain4",
            operations: &[MonsterOp::Action("ai_back(2)")],
        },
    ),
    (
        "gremlin_pain4",
        MonsterFrameLine {
            frame: 103,
            next: "gremlin_run1",
            operations: &[],
        },
    ),
    (
        "gremlin_gunpain1",
        MonsterFrameLine {
            frame: 161,
            next: "gremlin_gunpain2",
            operations: &[MonsterOp::Action("ai_back(4)")],
        },
    ),
    (
        "gremlin_gunpain2",
        MonsterFrameLine {
            frame: 162,
            next: "gremlin_gunpain3",
            operations: &[MonsterOp::Action("ai_back(2)")],
        },
    ),
    (
        "gremlin_gunpain3",
        MonsterFrameLine {
            frame: 163,
            next: "gremlin_run1",
            operations: &[],
        },
    ),
    (
        "gremlin_spawn1",
        MonsterFrameLine {
            frame: 84,
            next: "gremlin_spawn2",
            operations: &[MonsterOp::Action("hipgrem:gremlin_spawn1")],
        },
    ),
    (
        "gremlin_spawn2",
        MonsterFrameLine {
            frame: 85,
            next: "gremlin_spawn3",
            operations: &[MonsterOp::Action("hipgrem:gremlin_spawn2")],
        },
    ),
    (
        "gremlin_spawn3",
        MonsterFrameLine {
            frame: 86,
            next: "gremlin_spawn4",
            operations: &[MonsterOp::Action("hipgrem:gremlin_spawn2")],
        },
    ),
    (
        "gremlin_spawn4",
        MonsterFrameLine {
            frame: 87,
            next: "gremlin_spawn5",
            operations: &[MonsterOp::Action("hipgrem:gremlin_spawn2")],
        },
    ),
    (
        "gremlin_spawn5",
        MonsterFrameLine {
            frame: 88,
            next: "gremlin_spawn6",
            operations: &[MonsterOp::Action("hipgrem:gremlin_spawn2")],
        },
    ),
    (
        "gremlin_spawn6",
        MonsterFrameLine {
            frame: 89,
            next: "gremlin_run1",
            operations: &[MonsterOp::Action("hipgrem:gremlin_spawn6")],
        },
    ),
    (
        "gremlin_die1",
        MonsterFrameLine {
            frame: 104,
            next: "gremlin_die2",
            operations: &[MonsterOp::Sound {
                path: "grem/death.wav",
                channel: "voice",
                attenuation: 1,
                comparison: "less",
                chance: -1.0,
            }],
        },
    ),
    (
        "gremlin_die2",
        MonsterFrameLine {
            frame: 105,
            next: "gremlin_die3",
            operations: &[MonsterOp::Ai {
                mode: "forward",
                distance: 2,
            }],
        },
    ),
    (
        "gremlin_die3",
        MonsterFrameLine {
            frame: 106,
            next: "gremlin_die4",
            operations: &[MonsterOp::Ai {
                mode: "forward",
                distance: 1,
            }],
        },
    ),
    (
        "gremlin_die4",
        MonsterFrameLine {
            frame: 107,
            next: "gremlin_die5",
            operations: &[MonsterOp::Ai {
                mode: "forward",
                distance: 2,
            }],
        },
    ),
    (
        "gremlin_die5",
        MonsterFrameLine {
            frame: 108,
            next: "gremlin_die6",
            operations: &[MonsterOp::Ai {
                mode: "forward",
                distance: 1,
            }],
        },
    ),
    (
        "gremlin_die6",
        MonsterFrameLine {
            frame: 109,
            next: "gremlin_die7",
            operations: &[MonsterOp::Solid],
        },
    ),
    (
        "gremlin_die7",
        MonsterFrameLine {
            frame: 110,
            next: "gremlin_die8",
            operations: &[MonsterOp::Ai {
                mode: "forward",
                distance: 2,
            }],
        },
    ),
    (
        "gremlin_die8",
        MonsterFrameLine {
            frame: 111,
            next: "gremlin_die9",
            operations: &[MonsterOp::Ai {
                mode: "forward",
                distance: 1,
            }],
        },
    ),
    (
        "gremlin_die9",
        MonsterFrameLine {
            frame: 112,
            next: "gremlin_die10",
            operations: &[MonsterOp::Ai {
                mode: "forward",
                distance: 2,
            }],
        },
    ),
    (
        "gremlin_die10",
        MonsterFrameLine {
            frame: 113,
            next: "gremlin_die11",
            operations: &[MonsterOp::Ai {
                mode: "forward",
                distance: 1,
            }],
        },
    ),
    (
        "gremlin_die11",
        MonsterFrameLine {
            frame: 114,
            next: "gremlin_die12",
            operations: &[MonsterOp::Ai {
                mode: "forward",
                distance: 2,
            }],
        },
    ),
    (
        "gremlin_die12",
        MonsterFrameLine {
            frame: 115,
            next: "gremlin_die12",
            operations: &[],
        },
    ),
    (
        "gremlin_flip1",
        MonsterFrameLine {
            frame: 116,
            next: "gremlin_flip2",
            operations: &[MonsterOp::Action("hipgrem:gremlin_flip1")],
        },
    ),
    (
        "gremlin_flip2",
        MonsterFrameLine {
            frame: 117,
            next: "gremlin_flip3",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "gremlin_flip3",
        MonsterFrameLine {
            frame: 118,
            next: "gremlin_flip4",
            operations: &[],
        },
    ),
    (
        "gremlin_flip4",
        MonsterFrameLine {
            frame: 119,
            next: "gremlin_flip5",
            operations: &[],
        },
    ),
    (
        "gremlin_flip5",
        MonsterFrameLine {
            frame: 120,
            next: "gremlin_flip6",
            operations: &[],
        },
    ),
    (
        "gremlin_flip6",
        MonsterFrameLine {
            frame: 121,
            next: "gremlin_flip7",
            operations: &[MonsterOp::Action("hipgrem:gremlin_flip6")],
        },
    ),
    (
        "gremlin_flip7",
        MonsterFrameLine {
            frame: 122,
            next: "gremlin_gib",
            operations: &[MonsterOp::Action("hipgrem:gremlin_jump11")],
        },
    ),
    (
        "gremlin_flip8",
        MonsterFrameLine {
            frame: 123,
            next: "gremlin_flip8",
            operations: &[MonsterOp::Solid],
        },
    ),
];

/// Frames for `hipscrge.ts` (71 frames).
pub const HIPSCRGE_FRAMES: &[(&str, MonsterFrameLine)] = &[
    (
        "scourge_stand1",
        MonsterFrameLine {
            frame: 0,
            next: "scourge_stand2",
            operations: &[MonsterOp::Action("hipscrge:scourge_stand1")],
        },
    ),
    (
        "scourge_stand2",
        MonsterFrameLine {
            frame: 1,
            next: "scourge_stand3",
            operations: &[MonsterOp::Action("hipscrge:scourge_stand1")],
        },
    ),
    (
        "scourge_stand3",
        MonsterFrameLine {
            frame: 2,
            next: "scourge_stand4",
            operations: &[MonsterOp::Action("hipscrge:scourge_stand1")],
        },
    ),
    (
        "scourge_stand4",
        MonsterFrameLine {
            frame: 3,
            next: "scourge_stand5",
            operations: &[MonsterOp::Action("hipscrge:scourge_stand1")],
        },
    ),
    (
        "scourge_stand5",
        MonsterFrameLine {
            frame: 4,
            next: "scourge_stand6",
            operations: &[MonsterOp::Action("hipscrge:scourge_stand1")],
        },
    ),
    (
        "scourge_stand6",
        MonsterFrameLine {
            frame: 5,
            next: "scourge_stand7",
            operations: &[MonsterOp::Action("hipscrge:scourge_stand1")],
        },
    ),
    (
        "scourge_stand7",
        MonsterFrameLine {
            frame: 6,
            next: "scourge_stand8",
            operations: &[MonsterOp::Action("hipscrge:scourge_stand1")],
        },
    ),
    (
        "scourge_stand8",
        MonsterFrameLine {
            frame: 7,
            next: "scourge_stand9",
            operations: &[MonsterOp::Action("hipscrge:scourge_stand1")],
        },
    ),
    (
        "scourge_stand9",
        MonsterFrameLine {
            frame: 8,
            next: "scourge_stand10",
            operations: &[MonsterOp::Action("hipscrge:scourge_stand1")],
        },
    ),
    (
        "scourge_stand10",
        MonsterFrameLine {
            frame: 9,
            next: "scourge_stand11",
            operations: &[MonsterOp::Action("hipscrge:scourge_stand1")],
        },
    ),
    (
        "scourge_stand11",
        MonsterFrameLine {
            frame: 10,
            next: "scourge_stand12",
            operations: &[MonsterOp::Action("hipscrge:scourge_stand1")],
        },
    ),
    (
        "scourge_stand12",
        MonsterFrameLine {
            frame: 11,
            next: "scourge_stand1",
            operations: &[MonsterOp::Action("hipscrge:scourge_stand1")],
        },
    ),
    (
        "scourge_walk1",
        MonsterFrameLine {
            frame: 12,
            next: "scourge_walk2",
            operations: &[MonsterOp::Action("hipscrge:scourge_walk1")],
        },
    ),
    (
        "scourge_walk2",
        MonsterFrameLine {
            frame: 13,
            next: "scourge_walk3",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 8,
            }],
        },
    ),
    (
        "scourge_walk3",
        MonsterFrameLine {
            frame: 14,
            next: "scourge_walk4",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 8,
            }],
        },
    ),
    (
        "scourge_walk4",
        MonsterFrameLine {
            frame: 15,
            next: "scourge_walk5",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 8,
            }],
        },
    ),
    (
        "scourge_walk5",
        MonsterFrameLine {
            frame: 16,
            next: "scourge_walk6",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 8,
            }],
        },
    ),
    (
        "scourge_walk6",
        MonsterFrameLine {
            frame: 17,
            next: "scourge_walk1",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 8,
            }],
        },
    ),
    (
        "scourge_run1",
        MonsterFrameLine {
            frame: 12,
            next: "scourge_run2",
            operations: &[MonsterOp::Action("hipscrge:scourge_run1")],
        },
    ),
    (
        "scourge_run2",
        MonsterFrameLine {
            frame: 13,
            next: "scourge_run3",
            operations: &[
                MonsterOp::Ai {
                    mode: "run",
                    distance: 14,
                },
                MonsterOp::Action("scourge_think"),
            ],
        },
    ),
    (
        "scourge_run3",
        MonsterFrameLine {
            frame: 14,
            next: "scourge_run4",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 14,
            }],
        },
    ),
    (
        "scourge_run4",
        MonsterFrameLine {
            frame: 15,
            next: "scourge_run5",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 14,
            }],
        },
    ),
    (
        "scourge_run5",
        MonsterFrameLine {
            frame: 16,
            next: "scourge_run6",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 14,
            }],
        },
    ),
    (
        "scourge_run6",
        MonsterFrameLine {
            frame: 17,
            next: "scourge_run1",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 14,
            }],
        },
    ),
    (
        "scourge_strafeleft1",
        MonsterFrameLine {
            frame: 12,
            next: "scourge_strafeleft2",
            operations: &[MonsterOp::Action("hipscrge:scourge_strafeleft1")],
        },
    ),
    (
        "scourge_strafeleft2",
        MonsterFrameLine {
            frame: 13,
            next: "scourge_strafeleft3",
            operations: &[MonsterOp::Action("ai_left(20)")],
        },
    ),
    (
        "scourge_strafeleft3",
        MonsterFrameLine {
            frame: 14,
            next: "scourge_strafeleft4",
            operations: &[MonsterOp::Action("ai_left(20)")],
        },
    ),
    (
        "scourge_strafeleft4",
        MonsterFrameLine {
            frame: 15,
            next: "scourge_strafeleft5",
            operations: &[MonsterOp::Action("ai_left(14)")],
        },
    ),
    (
        "scourge_strafeleft5",
        MonsterFrameLine {
            frame: 16,
            next: "scourge_strafeleft6",
            operations: &[MonsterOp::Action("ai_left(14)")],
        },
    ),
    (
        "scourge_strafeleft6",
        MonsterFrameLine {
            frame: 17,
            next: "scourge_run1",
            operations: &[MonsterOp::Action("ai_left(14)")],
        },
    ),
    (
        "scourge_straferight1",
        MonsterFrameLine {
            frame: 12,
            next: "scourge_straferight2",
            operations: &[MonsterOp::Action("hipscrge:scourge_straferight1")],
        },
    ),
    (
        "scourge_straferight2",
        MonsterFrameLine {
            frame: 13,
            next: "scourge_straferight3",
            operations: &[MonsterOp::Action("ai_right(20)")],
        },
    ),
    (
        "scourge_straferight3",
        MonsterFrameLine {
            frame: 14,
            next: "scourge_straferight4",
            operations: &[MonsterOp::Action("ai_right(20)")],
        },
    ),
    (
        "scourge_straferight4",
        MonsterFrameLine {
            frame: 15,
            next: "scourge_straferight5",
            operations: &[MonsterOp::Action("ai_right(14)")],
        },
    ),
    (
        "scourge_straferight5",
        MonsterFrameLine {
            frame: 16,
            next: "scourge_straferight6",
            operations: &[MonsterOp::Action("ai_right(14)")],
        },
    ),
    (
        "scourge_straferight6",
        MonsterFrameLine {
            frame: 17,
            next: "scourge_run1",
            operations: &[MonsterOp::Action("ai_right(14)")],
        },
    ),
    (
        "scourge_turn1",
        MonsterFrameLine {
            frame: 12,
            next: "scourge_turn2",
            operations: &[MonsterOp::Action("hipscrge:scourge_turn1")],
        },
    ),
    (
        "scourge_turn2",
        MonsterFrameLine {
            frame: 13,
            next: "scourge_turn3",
            operations: &[MonsterOp::Action("ai_turn_in_place")],
        },
    ),
    (
        "scourge_turn3",
        MonsterFrameLine {
            frame: 14,
            next: "scourge_turn4",
            operations: &[MonsterOp::Action("ai_turn_in_place")],
        },
    ),
    (
        "scourge_turn4",
        MonsterFrameLine {
            frame: 15,
            next: "scourge_turn5",
            operations: &[MonsterOp::Action("ai_turn_in_place")],
        },
    ),
    (
        "scourge_turn5",
        MonsterFrameLine {
            frame: 16,
            next: "scourge_turn6",
            operations: &[MonsterOp::Action("ai_turn_in_place")],
        },
    ),
    (
        "scourge_turn6",
        MonsterFrameLine {
            frame: 17,
            next: "scourge_turn1",
            operations: &[MonsterOp::Action("ai_turn_in_place")],
        },
    ),
    (
        "scourge_atk1",
        MonsterFrameLine {
            frame: 18,
            next: "scourge_atk2",
            operations: &[MonsterOp::Action("hipscrge:scourge_atk1")],
        },
    ),
    (
        "scourge_atk2",
        MonsterFrameLine {
            frame: 19,
            next: "scourge_atk3",
            operations: &[MonsterOp::Action("hipscrge:scourge_atk2")],
        },
    ),
    (
        "scourge_atk3",
        MonsterFrameLine {
            frame: 18,
            next: "scourge_atk4",
            operations: &[MonsterOp::Action("hipscrge:scourge_atk3")],
        },
    ),
    (
        "scourge_atk4",
        MonsterFrameLine {
            frame: 19,
            next: "scourge_atk5",
            operations: &[MonsterOp::Action("hipscrge:scourge_atk4")],
        },
    ),
    (
        "scourge_atk5",
        MonsterFrameLine {
            frame: 18,
            next: "scourge_atk6",
            operations: &[MonsterOp::Action("hipscrge:scourge_atk5")],
        },
    ),
    (
        "scourge_atk6",
        MonsterFrameLine {
            frame: 19,
            next: "scourge_atk7",
            operations: &[MonsterOp::Action("hipscrge:scourge_atk2")],
        },
    ),
    (
        "scourge_atk7",
        MonsterFrameLine {
            frame: 18,
            next: "scourge_atk8",
            operations: &[MonsterOp::Action("hipscrge:scourge_atk3")],
        },
    ),
    (
        "scourge_atk8",
        MonsterFrameLine {
            frame: 19,
            next: "scourge_run1",
            operations: &[MonsterOp::Action("hipscrge:scourge_atk8")],
        },
    ),
    (
        "scourge_melee1",
        MonsterFrameLine {
            frame: 20,
            next: "scourge_melee2",
            operations: &[MonsterOp::Action("hipscrge:scourge_melee1")],
        },
    ),
    (
        "scourge_melee2",
        MonsterFrameLine {
            frame: 21,
            next: "scourge_melee3",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 3,
            }],
        },
    ),
    (
        "scourge_melee3",
        MonsterFrameLine {
            frame: 22,
            next: "scourge_melee4",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 2,
            }],
        },
    ),
    (
        "scourge_melee4",
        MonsterFrameLine {
            frame: 23,
            next: "scourge_melee5",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 2,
            }],
        },
    ),
    (
        "scourge_melee5",
        MonsterFrameLine {
            frame: 24,
            next: "scourge_melee6",
            operations: &[
                MonsterOp::Ai {
                    mode: "charge",
                    distance: 3,
                },
                MonsterOp::Sound {
                    path: "scourge/tailswng.wav",
                    channel: "weapon",
                    attenuation: 1,
                    comparison: "less",
                    chance: -1.0,
                },
            ],
        },
    ),
    (
        "scourge_melee6",
        MonsterFrameLine {
            frame: 25,
            next: "scourge_melee7",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 1,
            }],
        },
    ),
    (
        "scourge_melee7",
        MonsterFrameLine {
            frame: 26,
            next: "scourge_melee8",
            operations: &[MonsterOp::Action("Attack_With_Tail")],
        },
    ),
    (
        "scourge_melee8",
        MonsterFrameLine {
            frame: 27,
            next: "scourge_melee9",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "scourge_melee9",
        MonsterFrameLine {
            frame: 28,
            next: "scourge_melee10",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "scourge_melee10",
        MonsterFrameLine {
            frame: 29,
            next: "scourge_melee11",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "scourge_melee11",
        MonsterFrameLine {
            frame: 30,
            next: "scourge_run1",
            operations: &[MonsterOp::Action("hipscrge:scourge_melee11")],
        },
    ),
    (
        "scourge_pain1",
        MonsterFrameLine {
            frame: 31,
            next: "scourge_pain2",
            operations: &[MonsterOp::Action("hipscrge:scourge_pain1")],
        },
    ),
    (
        "scourge_pain2",
        MonsterFrameLine {
            frame: 32,
            next: "scourge_pain3",
            operations: &[],
        },
    ),
    (
        "scourge_pain3",
        MonsterFrameLine {
            frame: 33,
            next: "scourge_pain4",
            operations: &[],
        },
    ),
    (
        "scourge_pain4",
        MonsterFrameLine {
            frame: 34,
            next: "scourge_pain5",
            operations: &[],
        },
    ),
    (
        "scourge_pain5",
        MonsterFrameLine {
            frame: 35,
            next: "scourge_run1",
            operations: &[],
        },
    ),
    (
        "scourge_die1",
        MonsterFrameLine {
            frame: 36,
            next: "scourge_die2",
            operations: &[MonsterOp::Action("hipscrge:scourge_pain1")],
        },
    ),
    (
        "scourge_die2",
        MonsterFrameLine {
            frame: 37,
            next: "scourge_die3",
            operations: &[],
        },
    ),
    (
        "scourge_die3",
        MonsterFrameLine {
            frame: 38,
            next: "scourge_die4",
            operations: &[MonsterOp::Solid],
        },
    ),
    (
        "scourge_die4",
        MonsterFrameLine {
            frame: 39,
            next: "scourge_die5",
            operations: &[],
        },
    ),
    (
        "scourge_die5",
        MonsterFrameLine {
            frame: 40,
            next: "scourge_die5",
            operations: &[],
        },
    ),
];

/// Frames for `invis_sw.ts` (40 frames).
pub const INVIS_SW_FRAMES: &[(&str, MonsterFrameLine)] = &[
    (
        "sword_stand1",
        MonsterFrameLine {
            frame: 0,
            next: "sword_stand1",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "sword_run1",
        MonsterFrameLine {
            frame: 1,
            next: "sword_run2",
            operations: &[MonsterOp::Action("invis_sw:sword_run1")],
        },
    ),
    (
        "sword_run2",
        MonsterFrameLine {
            frame: 2,
            next: "sword_run3",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 14,
            }],
        },
    ),
    (
        "sword_run3",
        MonsterFrameLine {
            frame: 3,
            next: "sword_run4",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 14,
            }],
        },
    ),
    (
        "sword_run4",
        MonsterFrameLine {
            frame: 4,
            next: "sword_run5",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 14,
            }],
        },
    ),
    (
        "sword_run5",
        MonsterFrameLine {
            frame: 5,
            next: "sword_run6",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 14,
            }],
        },
    ),
    (
        "sword_run6",
        MonsterFrameLine {
            frame: 6,
            next: "sword_run7",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 14,
            }],
        },
    ),
    (
        "sword_run7",
        MonsterFrameLine {
            frame: 7,
            next: "sword_run8",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 14,
            }],
        },
    ),
    (
        "sword_run8",
        MonsterFrameLine {
            frame: 8,
            next: "sword_run1",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 14,
            }],
        },
    ),
    (
        "sword_atk1",
        MonsterFrameLine {
            frame: 9,
            next: "sword_atk2",
            operations: &[MonsterOp::Action("invis_sw:sword_atk1")],
        },
    ),
    (
        "sword_atk2",
        MonsterFrameLine {
            frame: 10,
            next: "sword_atk3",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 14,
            }],
        },
    ),
    (
        "sword_atk3",
        MonsterFrameLine {
            frame: 11,
            next: "sword_atk4",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 14,
            }],
        },
    ),
    (
        "sword_atk4",
        MonsterFrameLine {
            frame: 12,
            next: "sword_atk5",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 14,
            }],
        },
    ),
    (
        "sword_atk5",
        MonsterFrameLine {
            frame: 13,
            next: "sword_atk6",
            operations: &[MonsterOp::Ai {
                mode: "melee",
                distance: 0,
            }],
        },
    ),
    (
        "sword_atk6",
        MonsterFrameLine {
            frame: 14,
            next: "sword_atk7",
            operations: &[MonsterOp::Ai {
                mode: "melee",
                distance: 0,
            }],
        },
    ),
    (
        "sword_atk7",
        MonsterFrameLine {
            frame: 15,
            next: "sword_atk8",
            operations: &[MonsterOp::Ai {
                mode: "melee",
                distance: 0,
            }],
        },
    ),
    (
        "sword_atk8",
        MonsterFrameLine {
            frame: 16,
            next: "sword_atk9",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 14,
            }],
        },
    ),
    (
        "sword_atk9",
        MonsterFrameLine {
            frame: 17,
            next: "sword_atk10",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 14,
            }],
        },
    ),
    (
        "sword_atk10",
        MonsterFrameLine {
            frame: 18,
            next: "sword_run1",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 14,
            }],
        },
    ),
    (
        "sword_die1",
        MonsterFrameLine {
            frame: 19,
            next: "sword_die2",
            operations: &[],
        },
    ),
    (
        "sword_die2",
        MonsterFrameLine {
            frame: 20,
            next: "sword_die3",
            operations: &[],
        },
    ),
    (
        "sword_die3",
        MonsterFrameLine {
            frame: 21,
            next: "sword_die4",
            operations: &[MonsterOp::Solid],
        },
    ),
    (
        "sword_die4",
        MonsterFrameLine {
            frame: 22,
            next: "sword_die5",
            operations: &[],
        },
    ),
    (
        "sword_die5",
        MonsterFrameLine {
            frame: 23,
            next: "sword_die6",
            operations: &[],
        },
    ),
    (
        "sword_die6",
        MonsterFrameLine {
            frame: 24,
            next: "sword_die7",
            operations: &[],
        },
    ),
    (
        "sword_die7",
        MonsterFrameLine {
            frame: 25,
            next: "sword_die8",
            operations: &[MonsterOp::Action("invis_sw:sword_die7")],
        },
    ),
    (
        "sword_die8",
        MonsterFrameLine {
            frame: 26,
            next: "sword_die9",
            operations: &[],
        },
    ),
    (
        "sword_die9",
        MonsterFrameLine {
            frame: 27,
            next: "sword_die10",
            operations: &[],
        },
    ),
    (
        "sword_die10",
        MonsterFrameLine {
            frame: 28,
            next: "sword_die10",
            operations: &[],
        },
    ),
    (
        "sword_dieb1",
        MonsterFrameLine {
            frame: 29,
            next: "sword_dieb2",
            operations: &[],
        },
    ),
    (
        "sword_dieb2",
        MonsterFrameLine {
            frame: 30,
            next: "sword_dieb3",
            operations: &[],
        },
    ),
    (
        "sword_dieb3",
        MonsterFrameLine {
            frame: 31,
            next: "sword_dieb4",
            operations: &[MonsterOp::Solid],
        },
    ),
    (
        "sword_dieb4",
        MonsterFrameLine {
            frame: 32,
            next: "sword_dieb5",
            operations: &[],
        },
    ),
    (
        "sword_dieb5",
        MonsterFrameLine {
            frame: 33,
            next: "sword_dieb6",
            operations: &[],
        },
    ),
    (
        "sword_dieb6",
        MonsterFrameLine {
            frame: 34,
            next: "sword_dieb7",
            operations: &[],
        },
    ),
    (
        "sword_dieb7",
        MonsterFrameLine {
            frame: 35,
            next: "sword_dieb8",
            operations: &[MonsterOp::Action("invis_sw:sword_die7")],
        },
    ),
    (
        "sword_dieb8",
        MonsterFrameLine {
            frame: 36,
            next: "sword_dieb9",
            operations: &[],
        },
    ),
    (
        "sword_dieb9",
        MonsterFrameLine {
            frame: 37,
            next: "sword_dieb10",
            operations: &[],
        },
    ),
    (
        "sword_dieb10",
        MonsterFrameLine {
            frame: 38,
            next: "sword_dieb11",
            operations: &[],
        },
    ),
    (
        "sword_dieb11",
        MonsterFrameLine {
            frame: 39,
            next: "sword_dieb11",
            operations: &[],
        },
    ),
];

/// Frames for `lavaman.ts` (131 frames).
pub const LAVAMAN_FRAMES: &[(&str, MonsterFrameLine)] = &[
    (
        "lavaman_rise1",
        MonsterFrameLine {
            frame: 0,
            next: "lavaman_rise2",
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
        "lavaman_rise2",
        MonsterFrameLine {
            frame: 1,
            next: "lavaman_rise3",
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
        "lavaman_rise3",
        MonsterFrameLine {
            frame: 2,
            next: "lavaman_rise4",
            operations: &[],
        },
    ),
    (
        "lavaman_rise4",
        MonsterFrameLine {
            frame: 3,
            next: "lavaman_rise5",
            operations: &[],
        },
    ),
    (
        "lavaman_rise5",
        MonsterFrameLine {
            frame: 4,
            next: "lavaman_rise6",
            operations: &[],
        },
    ),
    (
        "lavaman_rise6",
        MonsterFrameLine {
            frame: 5,
            next: "lavaman_rise7",
            operations: &[],
        },
    ),
    (
        "lavaman_rise7",
        MonsterFrameLine {
            frame: 6,
            next: "lavaman_rise8",
            operations: &[],
        },
    ),
    (
        "lavaman_rise8",
        MonsterFrameLine {
            frame: 7,
            next: "lavaman_rise9",
            operations: &[],
        },
    ),
    (
        "lavaman_rise9",
        MonsterFrameLine {
            frame: 8,
            next: "lavaman_rise10",
            operations: &[],
        },
    ),
    (
        "lavaman_rise10",
        MonsterFrameLine {
            frame: 9,
            next: "lavaman_rise11",
            operations: &[],
        },
    ),
    (
        "lavaman_rise11",
        MonsterFrameLine {
            frame: 10,
            next: "lavaman_rise12",
            operations: &[],
        },
    ),
    (
        "lavaman_rise12",
        MonsterFrameLine {
            frame: 11,
            next: "lavaman_rise13",
            operations: &[],
        },
    ),
    (
        "lavaman_rise13",
        MonsterFrameLine {
            frame: 12,
            next: "lavaman_rise14",
            operations: &[],
        },
    ),
    (
        "lavaman_rise14",
        MonsterFrameLine {
            frame: 13,
            next: "lavaman_rise15",
            operations: &[],
        },
    ),
    (
        "lavaman_rise15",
        MonsterFrameLine {
            frame: 14,
            next: "lavaman_rise16",
            operations: &[],
        },
    ),
    (
        "lavaman_rise16",
        MonsterFrameLine {
            frame: 15,
            next: "lavaman_rise17",
            operations: &[],
        },
    ),
    (
        "lavaman_rise17",
        MonsterFrameLine {
            frame: 16,
            next: "lavaman_fire1",
            operations: &[],
        },
    ),
    (
        "lavaman_idle1",
        MonsterFrameLine {
            frame: 17,
            next: "lavaman_idle2",
            operations: &[MonsterOp::Sound {
                path: "boss1/sight1.wav",
                channel: "voice",
                attenuation: 1,
                comparison: "less",
                chance: 0.2,
            }],
        },
    ),
    (
        "lavaman_idle2",
        MonsterFrameLine {
            frame: 18,
            next: "lavaman_idle3",
            operations: &[MonsterOp::Action("lavaman_stand")],
        },
    ),
    (
        "lavaman_idle3",
        MonsterFrameLine {
            frame: 19,
            next: "lavaman_idle4",
            operations: &[MonsterOp::Action("lavaman_stand")],
        },
    ),
    (
        "lavaman_idle4",
        MonsterFrameLine {
            frame: 20,
            next: "lavaman_idle5",
            operations: &[MonsterOp::Action("lavaman_stand")],
        },
    ),
    (
        "lavaman_idle5",
        MonsterFrameLine {
            frame: 21,
            next: "lavaman_idle6",
            operations: &[MonsterOp::Action("lavaman_stand")],
        },
    ),
    (
        "lavaman_idle6",
        MonsterFrameLine {
            frame: 20,
            next: "lavaman_idle7",
            operations: &[MonsterOp::Action("lavaman_stand")],
        },
    ),
    (
        "lavaman_idle7",
        MonsterFrameLine {
            frame: 19,
            next: "lavaman_idle8",
            operations: &[MonsterOp::Action("lavaman_stand")],
        },
    ),
    (
        "lavaman_idle8",
        MonsterFrameLine {
            frame: 18,
            next: "lavaman_idle9",
            operations: &[MonsterOp::Action("lavaman_stand")],
        },
    ),
    (
        "lavaman_idle9",
        MonsterFrameLine {
            frame: 17,
            next: "lavaman_idle1",
            operations: &[MonsterOp::Action("lavaman_stand")],
        },
    ),
    (
        "lavaman_walk1",
        MonsterFrameLine {
            frame: 17,
            next: "lavaman_walk2",
            operations: &[MonsterOp::Action("lavaman_walk")],
        },
    ),
    (
        "lavaman_walk2",
        MonsterFrameLine {
            frame: 18,
            next: "lavaman_walk3",
            operations: &[MonsterOp::Action("lavaman_walk")],
        },
    ),
    (
        "lavaman_walk3",
        MonsterFrameLine {
            frame: 19,
            next: "lavaman_walk4",
            operations: &[MonsterOp::Action("lavaman_walk")],
        },
    ),
    (
        "lavaman_walk4",
        MonsterFrameLine {
            frame: 20,
            next: "lavaman_walk5",
            operations: &[MonsterOp::Action("lavaman_walk")],
        },
    ),
    (
        "lavaman_walk5",
        MonsterFrameLine {
            frame: 21,
            next: "lavaman_walk6",
            operations: &[MonsterOp::Action("lavaman_walk")],
        },
    ),
    (
        "lavaman_walk6",
        MonsterFrameLine {
            frame: 22,
            next: "lavaman_walk7",
            operations: &[MonsterOp::Action("lavaman_walk")],
        },
    ),
    (
        "lavaman_walk7",
        MonsterFrameLine {
            frame: 23,
            next: "lavaman_walk8",
            operations: &[MonsterOp::Action("lavaman_walk")],
        },
    ),
    (
        "lavaman_walk8",
        MonsterFrameLine {
            frame: 24,
            next: "lavaman_walk9",
            operations: &[MonsterOp::Action("lavaman_walk")],
        },
    ),
    (
        "lavaman_walk9",
        MonsterFrameLine {
            frame: 25,
            next: "lavaman_walk10",
            operations: &[MonsterOp::Action("lavaman_walk")],
        },
    ),
    (
        "lavaman_walk10",
        MonsterFrameLine {
            frame: 26,
            next: "lavaman_walk11",
            operations: &[MonsterOp::Action("lavaman_walk")],
        },
    ),
    (
        "lavaman_walk11",
        MonsterFrameLine {
            frame: 27,
            next: "lavaman_walk12",
            operations: &[MonsterOp::Action("lavaman_walk")],
        },
    ),
    (
        "lavaman_walk12",
        MonsterFrameLine {
            frame: 28,
            next: "lavaman_walk13",
            operations: &[MonsterOp::Action("lavaman_walk")],
        },
    ),
    (
        "lavaman_walk13",
        MonsterFrameLine {
            frame: 29,
            next: "lavaman_walk14",
            operations: &[MonsterOp::Action("lavaman_walk")],
        },
    ),
    (
        "lavaman_walk14",
        MonsterFrameLine {
            frame: 30,
            next: "lavaman_walk15",
            operations: &[MonsterOp::Action("lavaman_walk")],
        },
    ),
    (
        "lavaman_walk15",
        MonsterFrameLine {
            frame: 31,
            next: "lavaman_walk16",
            operations: &[MonsterOp::Action("lavaman_walk")],
        },
    ),
    (
        "lavaman_walk16",
        MonsterFrameLine {
            frame: 32,
            next: "lavaman_walk17",
            operations: &[MonsterOp::Action("lavaman_walk")],
        },
    ),
    (
        "lavaman_walk17",
        MonsterFrameLine {
            frame: 33,
            next: "lavaman_walk18",
            operations: &[MonsterOp::Action("lavaman_walk")],
        },
    ),
    (
        "lavaman_walk18",
        MonsterFrameLine {
            frame: 34,
            next: "lavaman_walk19",
            operations: &[MonsterOp::Action("lavaman_walk")],
        },
    ),
    (
        "lavaman_walk19",
        MonsterFrameLine {
            frame: 35,
            next: "lavaman_walk20",
            operations: &[MonsterOp::Action("lavaman_walk")],
        },
    ),
    (
        "lavaman_walk20",
        MonsterFrameLine {
            frame: 36,
            next: "lavaman_walk21",
            operations: &[MonsterOp::Action("lavaman_walk")],
        },
    ),
    (
        "lavaman_walk21",
        MonsterFrameLine {
            frame: 37,
            next: "lavaman_walk22",
            operations: &[MonsterOp::Action("lavaman_walk")],
        },
    ),
    (
        "lavaman_walk22",
        MonsterFrameLine {
            frame: 38,
            next: "lavaman_walk23",
            operations: &[MonsterOp::Action("lavaman_walk")],
        },
    ),
    (
        "lavaman_walk23",
        MonsterFrameLine {
            frame: 39,
            next: "lavaman_walk24",
            operations: &[MonsterOp::Action("lavaman_walk")],
        },
    ),
    (
        "lavaman_walk24",
        MonsterFrameLine {
            frame: 40,
            next: "lavaman_walk25",
            operations: &[MonsterOp::Action("lavaman_walk")],
        },
    ),
    (
        "lavaman_walk25",
        MonsterFrameLine {
            frame: 41,
            next: "lavaman_walk26",
            operations: &[MonsterOp::Action("lavaman_walk")],
        },
    ),
    (
        "lavaman_walk26",
        MonsterFrameLine {
            frame: 42,
            next: "lavaman_walk27",
            operations: &[MonsterOp::Action("lavaman_walk")],
        },
    ),
    (
        "lavaman_walk27",
        MonsterFrameLine {
            frame: 43,
            next: "lavaman_walk28",
            operations: &[MonsterOp::Action("lavaman_walk")],
        },
    ),
    (
        "lavaman_walk28",
        MonsterFrameLine {
            frame: 44,
            next: "lavaman_walk29",
            operations: &[MonsterOp::Action("lavaman_walk")],
        },
    ),
    (
        "lavaman_walk29",
        MonsterFrameLine {
            frame: 45,
            next: "lavaman_walk30",
            operations: &[MonsterOp::Action("lavaman_walk")],
        },
    ),
    (
        "lavaman_walk30",
        MonsterFrameLine {
            frame: 46,
            next: "lavaman_walk31",
            operations: &[MonsterOp::Action("lavaman_walk")],
        },
    ),
    (
        "lavaman_walk31",
        MonsterFrameLine {
            frame: 47,
            next: "lavaman_walk1",
            operations: &[],
        },
    ),
    (
        "lavaman_run1",
        MonsterFrameLine {
            frame: 17,
            next: "lavaman_run2",
            operations: &[MonsterOp::Action("lavaman_run")],
        },
    ),
    (
        "lavaman_run2",
        MonsterFrameLine {
            frame: 18,
            next: "lavaman_run3",
            operations: &[MonsterOp::Action("lavaman_run")],
        },
    ),
    (
        "lavaman_run3",
        MonsterFrameLine {
            frame: 19,
            next: "lavaman_run4",
            operations: &[MonsterOp::Action("lavaman_run")],
        },
    ),
    (
        "lavaman_run4",
        MonsterFrameLine {
            frame: 20,
            next: "lavaman_run5",
            operations: &[MonsterOp::Action("lavaman_run")],
        },
    ),
    (
        "lavaman_run5",
        MonsterFrameLine {
            frame: 21,
            next: "lavaman_run6",
            operations: &[MonsterOp::Action("lavaman_run")],
        },
    ),
    (
        "lavaman_run6",
        MonsterFrameLine {
            frame: 22,
            next: "lavaman_run7",
            operations: &[MonsterOp::Action("lavaman_run")],
        },
    ),
    (
        "lavaman_run7",
        MonsterFrameLine {
            frame: 23,
            next: "lavaman_run8",
            operations: &[MonsterOp::Action("lavaman_run")],
        },
    ),
    (
        "lavaman_run8",
        MonsterFrameLine {
            frame: 24,
            next: "lavaman_run9",
            operations: &[MonsterOp::Action("lavaman_run")],
        },
    ),
    (
        "lavaman_run9",
        MonsterFrameLine {
            frame: 25,
            next: "lavaman_run10",
            operations: &[MonsterOp::Action("lavaman_run")],
        },
    ),
    (
        "lavaman_run10",
        MonsterFrameLine {
            frame: 26,
            next: "lavaman_run11",
            operations: &[MonsterOp::Action("lavaman_run")],
        },
    ),
    (
        "lavaman_run11",
        MonsterFrameLine {
            frame: 27,
            next: "lavaman_run12",
            operations: &[MonsterOp::Action("lavaman_run")],
        },
    ),
    (
        "lavaman_run12",
        MonsterFrameLine {
            frame: 28,
            next: "lavaman_run13",
            operations: &[MonsterOp::Action("lavaman_run")],
        },
    ),
    (
        "lavaman_run13",
        MonsterFrameLine {
            frame: 29,
            next: "lavaman_run14",
            operations: &[MonsterOp::Action("lavaman_run")],
        },
    ),
    (
        "lavaman_run14",
        MonsterFrameLine {
            frame: 30,
            next: "lavaman_run15",
            operations: &[MonsterOp::Action("lavaman_run")],
        },
    ),
    (
        "lavaman_run15",
        MonsterFrameLine {
            frame: 31,
            next: "lavaman_run16",
            operations: &[MonsterOp::Action("lavaman_run")],
        },
    ),
    (
        "lavaman_run16",
        MonsterFrameLine {
            frame: 32,
            next: "lavaman_run17",
            operations: &[MonsterOp::Action("lavaman_run")],
        },
    ),
    (
        "lavaman_run17",
        MonsterFrameLine {
            frame: 33,
            next: "lavaman_run18",
            operations: &[MonsterOp::Action("lavaman_run")],
        },
    ),
    (
        "lavaman_run18",
        MonsterFrameLine {
            frame: 34,
            next: "lavaman_run19",
            operations: &[MonsterOp::Action("lavaman_run")],
        },
    ),
    (
        "lavaman_run19",
        MonsterFrameLine {
            frame: 35,
            next: "lavaman_run20",
            operations: &[MonsterOp::Action("lavaman_run")],
        },
    ),
    (
        "lavaman_run20",
        MonsterFrameLine {
            frame: 36,
            next: "lavaman_run21",
            operations: &[MonsterOp::Action("lavaman_run")],
        },
    ),
    (
        "lavaman_run21",
        MonsterFrameLine {
            frame: 37,
            next: "lavaman_run22",
            operations: &[MonsterOp::Action("lavaman_run")],
        },
    ),
    (
        "lavaman_run22",
        MonsterFrameLine {
            frame: 38,
            next: "lavaman_run23",
            operations: &[MonsterOp::Action("lavaman_run")],
        },
    ),
    (
        "lavaman_run23",
        MonsterFrameLine {
            frame: 39,
            next: "lavaman_run24",
            operations: &[MonsterOp::Action("lavaman_run")],
        },
    ),
    (
        "lavaman_run24",
        MonsterFrameLine {
            frame: 40,
            next: "lavaman_run25",
            operations: &[MonsterOp::Action("lavaman_run")],
        },
    ),
    (
        "lavaman_run25",
        MonsterFrameLine {
            frame: 41,
            next: "lavaman_run26",
            operations: &[MonsterOp::Action("lavaman_run")],
        },
    ),
    (
        "lavaman_run26",
        MonsterFrameLine {
            frame: 42,
            next: "lavaman_run27",
            operations: &[MonsterOp::Action("lavaman_run")],
        },
    ),
    (
        "lavaman_run27",
        MonsterFrameLine {
            frame: 43,
            next: "lavaman_run28",
            operations: &[MonsterOp::Action("lavaman_run")],
        },
    ),
    (
        "lavaman_run28",
        MonsterFrameLine {
            frame: 44,
            next: "lavaman_run29",
            operations: &[MonsterOp::Action("lavaman_run")],
        },
    ),
    (
        "lavaman_run29",
        MonsterFrameLine {
            frame: 45,
            next: "lavaman_run30",
            operations: &[MonsterOp::Action("lavaman_run")],
        },
    ),
    (
        "lavaman_run30",
        MonsterFrameLine {
            frame: 46,
            next: "lavaman_run31",
            operations: &[MonsterOp::Action("lavaman_run")],
        },
    ),
    (
        "lavaman_run31",
        MonsterFrameLine {
            frame: 47,
            next: "lavaman_run1",
            operations: &[],
        },
    ),
    (
        "lavaman_fire1",
        MonsterFrameLine {
            frame: 57,
            next: "lavaman_fire2",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "lavaman_fire2",
        MonsterFrameLine {
            frame: 58,
            next: "lavaman_fire3",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 1,
            }],
        },
    ),
    (
        "lavaman_fire3",
        MonsterFrameLine {
            frame: 59,
            next: "lavaman_fire4",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "lavaman_fire4",
        MonsterFrameLine {
            frame: 60,
            next: "lavaman_fire5",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "lavaman_fire5",
        MonsterFrameLine {
            frame: 61,
            next: "lavaman_fire6",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 1,
            }],
        },
    ),
    (
        "lavaman_fire6",
        MonsterFrameLine {
            frame: 62,
            next: "lavaman_fire7",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "lavaman_fire7",
        MonsterFrameLine {
            frame: 63,
            next: "lavaman_fire8",
            operations: &[MonsterOp::Action("lavaman_missile(1)")],
        },
    ),
    (
        "lavaman_fire8",
        MonsterFrameLine {
            frame: 64,
            next: "lavaman_fire9",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "lavaman_fire9",
        MonsterFrameLine {
            frame: 65,
            next: "lavaman_fire10",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "lavaman_fire10",
        MonsterFrameLine {
            frame: 66,
            next: "lavaman_fire11",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 1,
            }],
        },
    ),
    (
        "lavaman_fire11",
        MonsterFrameLine {
            frame: 67,
            next: "lavaman_fire12",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "lavaman_fire12",
        MonsterFrameLine {
            frame: 68,
            next: "lavaman_fire13",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 1,
            }],
        },
    ),
    (
        "lavaman_fire13",
        MonsterFrameLine {
            frame: 69,
            next: "lavaman_fire14",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "lavaman_fire14",
        MonsterFrameLine {
            frame: 70,
            next: "lavaman_fire15",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "lavaman_fire15",
        MonsterFrameLine {
            frame: 71,
            next: "lavaman_fire16",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 1,
            }],
        },
    ),
    (
        "lavaman_fire16",
        MonsterFrameLine {
            frame: 72,
            next: "lavaman_fire17",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 1,
            }],
        },
    ),
    (
        "lavaman_fire17",
        MonsterFrameLine {
            frame: 73,
            next: "lavaman_fire18",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "lavaman_fire18",
        MonsterFrameLine {
            frame: 74,
            next: "lavaman_fire19",
            operations: &[MonsterOp::Action("lavaman_missile(2)")],
        },
    ),
    (
        "lavaman_fire19",
        MonsterFrameLine {
            frame: 75,
            next: "lavaman_fire20",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "lavaman_fire20",
        MonsterFrameLine {
            frame: 76,
            next: "lavaman_fire21",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "lavaman_fire21",
        MonsterFrameLine {
            frame: 77,
            next: "lavaman_fire22",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "lavaman_fire22",
        MonsterFrameLine {
            frame: 78,
            next: "lavaman_fire23",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 1,
            }],
        },
    ),
    (
        "lavaman_fire23",
        MonsterFrameLine {
            frame: 79,
            next: "lavaman_run1",
            operations: &[],
        },
    ),
    (
        "lavaman_shocka1",
        MonsterFrameLine {
            frame: 80,
            next: "lavaman_shocka2",
            operations: &[],
        },
    ),
    (
        "lavaman_shocka2",
        MonsterFrameLine {
            frame: 81,
            next: "lavaman_shocka3",
            operations: &[],
        },
    ),
    (
        "lavaman_shocka3",
        MonsterFrameLine {
            frame: 82,
            next: "lavaman_shocka4",
            operations: &[],
        },
    ),
    (
        "lavaman_shocka4",
        MonsterFrameLine {
            frame: 83,
            next: "lavaman_shocka5",
            operations: &[],
        },
    ),
    (
        "lavaman_shocka5",
        MonsterFrameLine {
            frame: 84,
            next: "lavaman_shocka6",
            operations: &[],
        },
    ),
    (
        "lavaman_shocka6",
        MonsterFrameLine {
            frame: 85,
            next: "lavaman_shocka7",
            operations: &[],
        },
    ),
    (
        "lavaman_shocka7",
        MonsterFrameLine {
            frame: 86,
            next: "lavaman_shocka8",
            operations: &[],
        },
    ),
    (
        "lavaman_shocka8",
        MonsterFrameLine {
            frame: 87,
            next: "lavaman_shocka9",
            operations: &[],
        },
    ),
    (
        "lavaman_shocka9",
        MonsterFrameLine {
            frame: 88,
            next: "lavaman_shocka10",
            operations: &[],
        },
    ),
    (
        "lavaman_shocka10",
        MonsterFrameLine {
            frame: 89,
            next: "lavaman_run1",
            operations: &[],
        },
    ),
    (
        "lavaman_death1",
        MonsterFrameLine {
            frame: 48,
            next: "lavaman_death2",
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
        "lavaman_death2",
        MonsterFrameLine {
            frame: 49,
            next: "lavaman_death3",
            operations: &[],
        },
    ),
    (
        "lavaman_death3",
        MonsterFrameLine {
            frame: 50,
            next: "lavaman_death4",
            operations: &[],
        },
    ),
    (
        "lavaman_death4",
        MonsterFrameLine {
            frame: 51,
            next: "lavaman_death5",
            operations: &[],
        },
    ),
    (
        "lavaman_death5",
        MonsterFrameLine {
            frame: 52,
            next: "lavaman_death6",
            operations: &[],
        },
    ),
    (
        "lavaman_death6",
        MonsterFrameLine {
            frame: 53,
            next: "lavaman_death7",
            operations: &[],
        },
    ),
    (
        "lavaman_death7",
        MonsterFrameLine {
            frame: 54,
            next: "lavaman_death8",
            operations: &[],
        },
    ),
    (
        "lavaman_death8",
        MonsterFrameLine {
            frame: 55,
            next: "lavaman_death9",
            operations: &[],
        },
    ),
    (
        "lavaman_death9",
        MonsterFrameLine {
            frame: 56,
            next: "lavaman_death10",
            operations: &[MonsterOp::Action("lavaman:lavaman_death9")],
        },
    ),
    (
        "lavaman_death10",
        MonsterFrameLine {
            frame: 56,
            next: "lavaman_death10",
            operations: &[MonsterOp::Action("lavaman:lavaman_death10")],
        },
    ),
];

/// Frames for `morph.ts` (143 frames).
pub const MORPH_FRAMES: &[(&str, MonsterFrameLine)] = &[
    (
        "morph_stand1",
        MonsterFrameLine {
            frame: 0,
            next: "morph_stand1",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "morph_walk1",
        MonsterFrameLine {
            frame: 43,
            next: "morph_walk2",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 3,
            }],
        },
    ),
    (
        "morph_walk2",
        MonsterFrameLine {
            frame: 44,
            next: "morph_walk3",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 2,
            }],
        },
    ),
    (
        "morph_walk3",
        MonsterFrameLine {
            frame: 45,
            next: "morph_walk4",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 4,
            }],
        },
    ),
    (
        "morph_walk4",
        MonsterFrameLine {
            frame: 46,
            next: "morph_walk5",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 5,
            }],
        },
    ),
    (
        "morph_walk5",
        MonsterFrameLine {
            frame: 47,
            next: "morph_walk6",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 5,
            }],
        },
    ),
    (
        "morph_walk6",
        MonsterFrameLine {
            frame: 48,
            next: "morph_walk7",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 4,
            }],
        },
    ),
    (
        "morph_walk7",
        MonsterFrameLine {
            frame: 49,
            next: "morph_walk8",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 2,
            }],
        },
    ),
    (
        "morph_walk8",
        MonsterFrameLine {
            frame: 50,
            next: "morph_walk9",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 3,
            }],
        },
    ),
    (
        "morph_walk9",
        MonsterFrameLine {
            frame: 51,
            next: "morph_walk10",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 4,
            }],
        },
    ),
    (
        "morph_walk10",
        MonsterFrameLine {
            frame: 52,
            next: "morph_walk11",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 5,
            }],
        },
    ),
    (
        "morph_walk11",
        MonsterFrameLine {
            frame: 53,
            next: "morph_walk12",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 5,
            }],
        },
    ),
    (
        "morph_walk12",
        MonsterFrameLine {
            frame: 54,
            next: "morph_walk13",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 4,
            }],
        },
    ),
    (
        "morph_walk13",
        MonsterFrameLine {
            frame: 55,
            next: "morph_walk1",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 3,
            }],
        },
    ),
    (
        "morph_run1",
        MonsterFrameLine {
            frame: 32,
            next: "morph_run2",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 7,
            }],
        },
    ),
    (
        "morph_run2",
        MonsterFrameLine {
            frame: 33,
            next: "morph_run3",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 11,
            }],
        },
    ),
    (
        "morph_run3",
        MonsterFrameLine {
            frame: 34,
            next: "morph_run4",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 16,
            }],
        },
    ),
    (
        "morph_run4",
        MonsterFrameLine {
            frame: 35,
            next: "morph_run5",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 16,
            }],
        },
    ),
    (
        "morph_run5",
        MonsterFrameLine {
            frame: 36,
            next: "morph_run6",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 11,
            }],
        },
    ),
    (
        "morph_run6",
        MonsterFrameLine {
            frame: 37,
            next: "morph_run7",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 7,
            }],
        },
    ),
    (
        "morph_run7",
        MonsterFrameLine {
            frame: 38,
            next: "morph_run8",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 11,
            }],
        },
    ),
    (
        "morph_run8",
        MonsterFrameLine {
            frame: 39,
            next: "morph_run9",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 15,
            }],
        },
    ),
    (
        "morph_run9",
        MonsterFrameLine {
            frame: 40,
            next: "morph_run10",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 19,
            }],
        },
    ),
    (
        "morph_run10",
        MonsterFrameLine {
            frame: 41,
            next: "morph_run11",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 15,
            }],
        },
    ),
    (
        "morph_run11",
        MonsterFrameLine {
            frame: 42,
            next: "morph_run1",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 11,
            }],
        },
    ),
    (
        "morph_attack01",
        MonsterFrameLine {
            frame: 65,
            next: "morph_attack02",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "morph_attack02",
        MonsterFrameLine {
            frame: 66,
            next: "morph_attack03",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "morph_attack03",
        MonsterFrameLine {
            frame: 67,
            next: "morph_attack04",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "morph_attack04",
        MonsterFrameLine {
            frame: 68,
            next: "morph_attack05",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "morph_attack05",
        MonsterFrameLine {
            frame: 69,
            next: "morph_attack06",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "morph_attack06",
        MonsterFrameLine {
            frame: 70,
            next: "morph_attack07",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "morph_attack07",
        MonsterFrameLine {
            frame: 71,
            next: "morph_attack08",
            operations: &[MonsterOp::Action("morph_stab2")],
        },
    ),
    (
        "morph_attack08",
        MonsterFrameLine {
            frame: 72,
            next: "morph_attack09",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "morph_attack09",
        MonsterFrameLine {
            frame: 73,
            next: "morph_attack10",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "morph_attack10",
        MonsterFrameLine {
            frame: 74,
            next: "morph_attack11",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "morph_attack11",
        MonsterFrameLine {
            frame: 75,
            next: "morph_attack12",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "morph_attack12",
        MonsterFrameLine {
            frame: 65,
            next: "morph_run1",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "morph_bigattack01",
        MonsterFrameLine {
            frame: 76,
            next: "morph_bigattack02",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "morph_bigattack02",
        MonsterFrameLine {
            frame: 77,
            next: "morph_bigattack03",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "morph_bigattack03",
        MonsterFrameLine {
            frame: 78,
            next: "morph_bigattack04",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "morph_bigattack04",
        MonsterFrameLine {
            frame: 79,
            next: "morph_bigattack05",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "morph_bigattack05",
        MonsterFrameLine {
            frame: 80,
            next: "morph_bigattack06",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "morph_bigattack06",
        MonsterFrameLine {
            frame: 81,
            next: "morph_bigattack07",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "morph_bigattack07",
        MonsterFrameLine {
            frame: 82,
            next: "morph_bigattack08",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "morph_bigattack08",
        MonsterFrameLine {
            frame: 83,
            next: "morph_bigattack09",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "morph_bigattack09",
        MonsterFrameLine {
            frame: 84,
            next: "morph_bigattack10",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "morph_bigattack10",
        MonsterFrameLine {
            frame: 85,
            next: "morph_bigattack11",
            operations: &[MonsterOp::Action("morph_stab2")],
        },
    ),
    (
        "morph_bigattack11",
        MonsterFrameLine {
            frame: 86,
            next: "morph_bigattack12",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "morph_bigattack12",
        MonsterFrameLine {
            frame: 87,
            next: "morph_bigattack13",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "morph_bigattack13",
        MonsterFrameLine {
            frame: 88,
            next: "morph_bigattack14",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "morph_bigattack14",
        MonsterFrameLine {
            frame: 89,
            next: "morph_bigattack15",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "morph_bigattack15",
        MonsterFrameLine {
            frame: 90,
            next: "morph_bigattack16",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "morph_bigattack16",
        MonsterFrameLine {
            frame: 91,
            next: "morph_bigattack17",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "morph_bigattack17",
        MonsterFrameLine {
            frame: 76,
            next: "morph_run1",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "morph_knockback01",
        MonsterFrameLine {
            frame: 92,
            next: "morph_knockback02",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "morph_knockback02",
        MonsterFrameLine {
            frame: 93,
            next: "morph_knockback03",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "morph_knockback03",
        MonsterFrameLine {
            frame: 94,
            next: "morph_knockback04",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "morph_knockback04",
        MonsterFrameLine {
            frame: 95,
            next: "morph_knockback05",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "morph_knockback05",
        MonsterFrameLine {
            frame: 96,
            next: "morph_knockback06",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "morph_knockback06",
        MonsterFrameLine {
            frame: 97,
            next: "morph_knockback07",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "morph_knockback07",
        MonsterFrameLine {
            frame: 98,
            next: "morph_knockback08",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "morph_knockback08",
        MonsterFrameLine {
            frame: 99,
            next: "morph_knockback09",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "morph_knockback09",
        MonsterFrameLine {
            frame: 100,
            next: "morph_knockback10",
            operations: &[MonsterOp::Action("morph_smack")],
        },
    ),
    (
        "morph_knockback10",
        MonsterFrameLine {
            frame: 101,
            next: "morph_knockback11",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "morph_knockback11",
        MonsterFrameLine {
            frame: 102,
            next: "morph_knockback12",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "morph_knockback12",
        MonsterFrameLine {
            frame: 103,
            next: "morph_run1",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "morph_fire1",
        MonsterFrameLine {
            frame: 56,
            next: "morph_fire2",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "morph_fire2",
        MonsterFrameLine {
            frame: 57,
            next: "morph_fire3",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "morph_fire3",
        MonsterFrameLine {
            frame: 58,
            next: "morph_fire4",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "morph_fire4",
        MonsterFrameLine {
            frame: 59,
            next: "morph_fire5",
            operations: &[MonsterOp::Action("morph_fire")],
        },
    ),
    (
        "morph_fire5",
        MonsterFrameLine {
            frame: 60,
            next: "morph_fire6",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "morph_fire6",
        MonsterFrameLine {
            frame: 61,
            next: "morph_fire7",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "morph_fire7",
        MonsterFrameLine {
            frame: 62,
            next: "morph_fire8",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "morph_fire8",
        MonsterFrameLine {
            frame: 63,
            next: "morph_fire9",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "morph_fire9",
        MonsterFrameLine {
            frame: 64,
            next: "morph_run1",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "morph_painA1",
        MonsterFrameLine {
            frame: 104,
            next: "morph_painA2",
            operations: &[],
        },
    ),
    (
        "morph_painA2",
        MonsterFrameLine {
            frame: 105,
            next: "morph_painA3",
            operations: &[],
        },
    ),
    (
        "morph_painA3",
        MonsterFrameLine {
            frame: 106,
            next: "morph_painA4",
            operations: &[],
        },
    ),
    (
        "morph_painA4",
        MonsterFrameLine {
            frame: 107,
            next: "morph_painA5",
            operations: &[],
        },
    ),
    (
        "morph_painA5",
        MonsterFrameLine {
            frame: 108,
            next: "morph_painA6",
            operations: &[],
        },
    ),
    (
        "morph_painA6",
        MonsterFrameLine {
            frame: 109,
            next: "morph_painA7",
            operations: &[],
        },
    ),
    (
        "morph_painA7",
        MonsterFrameLine {
            frame: 110,
            next: "morph_painA8",
            operations: &[],
        },
    ),
    (
        "morph_painA8",
        MonsterFrameLine {
            frame: 111,
            next: "morph_painA9",
            operations: &[],
        },
    ),
    (
        "morph_painA9",
        MonsterFrameLine {
            frame: 112,
            next: "morph_painA10",
            operations: &[],
        },
    ),
    (
        "morph_painA10",
        MonsterFrameLine {
            frame: 113,
            next: "morph_run1",
            operations: &[MonsterOp::Action("morph_teleport")],
        },
    ),
    (
        "morph_painB1",
        MonsterFrameLine {
            frame: 114,
            next: "morph_painB2",
            operations: &[],
        },
    ),
    (
        "morph_painB2",
        MonsterFrameLine {
            frame: 115,
            next: "morph_painB3",
            operations: &[],
        },
    ),
    (
        "morph_painB3",
        MonsterFrameLine {
            frame: 116,
            next: "morph_painB4",
            operations: &[],
        },
    ),
    (
        "morph_painB4",
        MonsterFrameLine {
            frame: 117,
            next: "morph_painB5",
            operations: &[],
        },
    ),
    (
        "morph_painB5",
        MonsterFrameLine {
            frame: 118,
            next: "morph_painB6",
            operations: &[],
        },
    ),
    (
        "morph_painB6",
        MonsterFrameLine {
            frame: 119,
            next: "morph_painB7",
            operations: &[],
        },
    ),
    (
        "morph_painB7",
        MonsterFrameLine {
            frame: 120,
            next: "morph_run1",
            operations: &[MonsterOp::Action("morph_teleport")],
        },
    ),
    (
        "morph_die1",
        MonsterFrameLine {
            frame: 121,
            next: "morph_die2",
            operations: &[],
        },
    ),
    (
        "morph_die2",
        MonsterFrameLine {
            frame: 122,
            next: "morph_die3",
            operations: &[],
        },
    ),
    (
        "morph_die3",
        MonsterFrameLine {
            frame: 123,
            next: "morph_die4",
            operations: &[],
        },
    ),
    (
        "morph_die4",
        MonsterFrameLine {
            frame: 124,
            next: "morph_die5",
            operations: &[],
        },
    ),
    (
        "morph_die5",
        MonsterFrameLine {
            frame: 125,
            next: "morph_die6",
            operations: &[],
        },
    ),
    (
        "morph_die6",
        MonsterFrameLine {
            frame: 126,
            next: "morph_die7",
            operations: &[],
        },
    ),
    (
        "morph_die7",
        MonsterFrameLine {
            frame: 127,
            next: "morph_die8",
            operations: &[],
        },
    ),
    (
        "morph_die8",
        MonsterFrameLine {
            frame: 128,
            next: "morph_die9",
            operations: &[],
        },
    ),
    (
        "morph_die9",
        MonsterFrameLine {
            frame: 129,
            next: "morph_die10",
            operations: &[MonsterOp::Action("morph:morph_die9")],
        },
    ),
    (
        "morph_die10",
        MonsterFrameLine {
            frame: 130,
            next: "morph_die11",
            operations: &[],
        },
    ),
    (
        "morph_die11",
        MonsterFrameLine {
            frame: 131,
            next: "morph_die12",
            operations: &[],
        },
    ),
    (
        "morph_die12",
        MonsterFrameLine {
            frame: 132,
            next: "morph_die13",
            operations: &[],
        },
    ),
    (
        "morph_die13",
        MonsterFrameLine {
            frame: 133,
            next: "morph_die14",
            operations: &[],
        },
    ),
    (
        "morph_die14",
        MonsterFrameLine {
            frame: 134,
            next: "morph_die15",
            operations: &[],
        },
    ),
    (
        "morph_die15",
        MonsterFrameLine {
            frame: 135,
            next: "morph_die16",
            operations: &[],
        },
    ),
    (
        "morph_die16",
        MonsterFrameLine {
            frame: 136,
            next: "morph_die17",
            operations: &[],
        },
    ),
    (
        "morph_die17",
        MonsterFrameLine {
            frame: 137,
            next: "morph_die18",
            operations: &[],
        },
    ),
    (
        "morph_die18",
        MonsterFrameLine {
            frame: 138,
            next: "morph_die19",
            operations: &[],
        },
    ),
    (
        "morph_die19",
        MonsterFrameLine {
            frame: 139,
            next: "morph_die20",
            operations: &[],
        },
    ),
    (
        "morph_die20",
        MonsterFrameLine {
            frame: 140,
            next: "morph_die21",
            operations: &[],
        },
    ),
    (
        "morph_die21",
        MonsterFrameLine {
            frame: 141,
            next: "morph_die21",
            operations: &[MonsterOp::Action("morph:morph_die21")],
        },
    ),
    (
        "morph_wake1",
        MonsterFrameLine {
            frame: 1,
            next: "morph_wake2",
            operations: &[MonsterOp::Action("morph:morph_wake1")],
        },
    ),
    (
        "morph_wake2",
        MonsterFrameLine {
            frame: 2,
            next: "morph_wake3",
            operations: &[],
        },
    ),
    (
        "morph_wake3",
        MonsterFrameLine {
            frame: 3,
            next: "morph_wake4",
            operations: &[],
        },
    ),
    (
        "morph_wake4",
        MonsterFrameLine {
            frame: 4,
            next: "morph_wake5",
            operations: &[],
        },
    ),
    (
        "morph_wake5",
        MonsterFrameLine {
            frame: 5,
            next: "morph_wake6",
            operations: &[],
        },
    ),
    (
        "morph_wake6",
        MonsterFrameLine {
            frame: 6,
            next: "morph_wake7",
            operations: &[],
        },
    ),
    (
        "morph_wake7",
        MonsterFrameLine {
            frame: 7,
            next: "morph_wake8",
            operations: &[],
        },
    ),
    (
        "morph_wake8",
        MonsterFrameLine {
            frame: 8,
            next: "morph_wake9",
            operations: &[],
        },
    ),
    (
        "morph_wake9",
        MonsterFrameLine {
            frame: 9,
            next: "morph_wake10",
            operations: &[],
        },
    ),
    (
        "morph_wake10",
        MonsterFrameLine {
            frame: 10,
            next: "morph_wake11",
            operations: &[],
        },
    ),
    (
        "morph_wake11",
        MonsterFrameLine {
            frame: 11,
            next: "morph_wake12",
            operations: &[],
        },
    ),
    (
        "morph_wake12",
        MonsterFrameLine {
            frame: 12,
            next: "morph_wake13",
            operations: &[],
        },
    ),
    (
        "morph_wake13",
        MonsterFrameLine {
            frame: 13,
            next: "morph_wake14",
            operations: &[],
        },
    ),
    (
        "morph_wake14",
        MonsterFrameLine {
            frame: 14,
            next: "morph_wake15",
            operations: &[],
        },
    ),
    (
        "morph_wake15",
        MonsterFrameLine {
            frame: 15,
            next: "morph_wake16",
            operations: &[MonsterOp::Action("morph:morph_wake15")],
        },
    ),
    (
        "morph_wake16",
        MonsterFrameLine {
            frame: 16,
            next: "morph_wake17",
            operations: &[],
        },
    ),
    (
        "morph_wake17",
        MonsterFrameLine {
            frame: 17,
            next: "morph_wake18",
            operations: &[],
        },
    ),
    (
        "morph_wake18",
        MonsterFrameLine {
            frame: 18,
            next: "morph_wake20",
            operations: &[],
        },
    ),
    (
        "morph_wake20",
        MonsterFrameLine {
            frame: 20,
            next: "morph_wake21",
            operations: &[],
        },
    ),
    (
        "morph_wake21",
        MonsterFrameLine {
            frame: 21,
            next: "morph_wake22",
            operations: &[],
        },
    ),
    (
        "morph_wake22",
        MonsterFrameLine {
            frame: 22,
            next: "morph_wake23",
            operations: &[],
        },
    ),
    (
        "morph_wake23",
        MonsterFrameLine {
            frame: 23,
            next: "morph_wake24",
            operations: &[],
        },
    ),
    (
        "morph_wake24",
        MonsterFrameLine {
            frame: 24,
            next: "morph_wake25",
            operations: &[],
        },
    ),
    (
        "morph_wake25",
        MonsterFrameLine {
            frame: 25,
            next: "morph_wake26",
            operations: &[],
        },
    ),
    (
        "morph_wake26",
        MonsterFrameLine {
            frame: 26,
            next: "morph_wake27",
            operations: &[],
        },
    ),
    (
        "morph_wake27",
        MonsterFrameLine {
            frame: 27,
            next: "morph_wake28",
            operations: &[],
        },
    ),
    (
        "morph_wake28",
        MonsterFrameLine {
            frame: 28,
            next: "morph_wake29",
            operations: &[],
        },
    ),
    (
        "morph_wake29",
        MonsterFrameLine {
            frame: 29,
            next: "morph_wake30",
            operations: &[],
        },
    ),
    (
        "morph_wake30",
        MonsterFrameLine {
            frame: 30,
            next: "morph_wake31",
            operations: &[],
        },
    ),
    (
        "morph_wake31",
        MonsterFrameLine {
            frame: 31,
            next: "morph_stand1",
            operations: &[MonsterOp::Action("morph:morph_wake31")],
        },
    ),
];

/// Frames for `mummy.ts` (193 frames).
pub const MUMMY_FRAMES: &[(&str, MonsterFrameLine)] = &[
    (
        "mummy_stand1",
        MonsterFrameLine {
            frame: 0,
            next: "mummy_stand2",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "mummy_stand2",
        MonsterFrameLine {
            frame: 1,
            next: "mummy_stand3",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "mummy_stand3",
        MonsterFrameLine {
            frame: 2,
            next: "mummy_stand4",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "mummy_stand4",
        MonsterFrameLine {
            frame: 3,
            next: "mummy_stand5",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "mummy_stand5",
        MonsterFrameLine {
            frame: 4,
            next: "mummy_stand6",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "mummy_stand6",
        MonsterFrameLine {
            frame: 5,
            next: "mummy_stand7",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "mummy_stand7",
        MonsterFrameLine {
            frame: 6,
            next: "mummy_stand8",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "mummy_stand8",
        MonsterFrameLine {
            frame: 7,
            next: "mummy_stand9",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "mummy_stand9",
        MonsterFrameLine {
            frame: 8,
            next: "mummy_stand10",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "mummy_stand10",
        MonsterFrameLine {
            frame: 9,
            next: "mummy_stand11",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "mummy_stand11",
        MonsterFrameLine {
            frame: 10,
            next: "mummy_stand12",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "mummy_stand12",
        MonsterFrameLine {
            frame: 11,
            next: "mummy_stand13",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "mummy_stand13",
        MonsterFrameLine {
            frame: 12,
            next: "mummy_stand14",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "mummy_stand14",
        MonsterFrameLine {
            frame: 13,
            next: "mummy_stand15",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "mummy_stand15",
        MonsterFrameLine {
            frame: 14,
            next: "mummy_stand1",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "mummy_walk1",
        MonsterFrameLine {
            frame: 15,
            next: "mummy_walk2",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 0,
            }],
        },
    ),
    (
        "mummy_walk2",
        MonsterFrameLine {
            frame: 16,
            next: "mummy_walk3",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 3,
            }],
        },
    ),
    (
        "mummy_walk3",
        MonsterFrameLine {
            frame: 17,
            next: "mummy_walk4",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 5,
            }],
        },
    ),
    (
        "mummy_walk4",
        MonsterFrameLine {
            frame: 18,
            next: "mummy_walk5",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 4,
            }],
        },
    ),
    (
        "mummy_walk5",
        MonsterFrameLine {
            frame: 19,
            next: "mummy_walk6",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 2,
            }],
        },
    ),
    (
        "mummy_walk6",
        MonsterFrameLine {
            frame: 20,
            next: "mummy_walk7",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 0,
            }],
        },
    ),
    (
        "mummy_walk7",
        MonsterFrameLine {
            frame: 21,
            next: "mummy_walk8",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 0,
            }],
        },
    ),
    (
        "mummy_walk8",
        MonsterFrameLine {
            frame: 22,
            next: "mummy_walk9",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 0,
            }],
        },
    ),
    (
        "mummy_walk9",
        MonsterFrameLine {
            frame: 23,
            next: "mummy_walk10",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 0,
            }],
        },
    ),
    (
        "mummy_walk10",
        MonsterFrameLine {
            frame: 24,
            next: "mummy_walk11",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 0,
            }],
        },
    ),
    (
        "mummy_walk11",
        MonsterFrameLine {
            frame: 25,
            next: "mummy_walk12",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 3,
            }],
        },
    ),
    (
        "mummy_walk12",
        MonsterFrameLine {
            frame: 26,
            next: "mummy_walk13",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 4,
            }],
        },
    ),
    (
        "mummy_walk13",
        MonsterFrameLine {
            frame: 27,
            next: "mummy_walk14",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 2,
            }],
        },
    ),
    (
        "mummy_walk14",
        MonsterFrameLine {
            frame: 28,
            next: "mummy_walk15",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 0,
            }],
        },
    ),
    (
        "mummy_walk15",
        MonsterFrameLine {
            frame: 29,
            next: "mummy_walk16",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 0,
            }],
        },
    ),
    (
        "mummy_walk16",
        MonsterFrameLine {
            frame: 30,
            next: "mummy_walk17",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 0,
            }],
        },
    ),
    (
        "mummy_walk17",
        MonsterFrameLine {
            frame: 31,
            next: "mummy_walk18",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 0,
            }],
        },
    ),
    (
        "mummy_walk18",
        MonsterFrameLine {
            frame: 32,
            next: "mummy_walk19",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 0,
            }],
        },
    ),
    (
        "mummy_walk19",
        MonsterFrameLine {
            frame: 33,
            next: "mummy_walk1",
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
        "mummy_run1",
        MonsterFrameLine {
            frame: 34,
            next: "mummy_run2",
            operations: &[MonsterOp::Action("mummy:mummy_run1")],
        },
    ),
    (
        "mummy_run2",
        MonsterFrameLine {
            frame: 35,
            next: "mummy_run3",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 2,
            }],
        },
    ),
    (
        "mummy_run3",
        MonsterFrameLine {
            frame: 36,
            next: "mummy_run4",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 0,
            }],
        },
    ),
    (
        "mummy_run4",
        MonsterFrameLine {
            frame: 37,
            next: "mummy_run5",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 2,
            }],
        },
    ),
    (
        "mummy_run5",
        MonsterFrameLine {
            frame: 38,
            next: "mummy_run6",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 4,
            }],
        },
    ),
    (
        "mummy_run6",
        MonsterFrameLine {
            frame: 39,
            next: "mummy_run7",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 6,
            }],
        },
    ),
    (
        "mummy_run7",
        MonsterFrameLine {
            frame: 40,
            next: "mummy_run8",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 8,
            }],
        },
    ),
    (
        "mummy_run8",
        MonsterFrameLine {
            frame: 41,
            next: "mummy_run9",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 8,
            }],
        },
    ),
    (
        "mummy_run9",
        MonsterFrameLine {
            frame: 42,
            next: "mummy_run10",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 4,
            }],
        },
    ),
    (
        "mummy_run10",
        MonsterFrameLine {
            frame: 43,
            next: "mummy_run11",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 0,
            }],
        },
    ),
    (
        "mummy_run11",
        MonsterFrameLine {
            frame: 44,
            next: "mummy_run12",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 0,
            }],
        },
    ),
    (
        "mummy_run12",
        MonsterFrameLine {
            frame: 45,
            next: "mummy_run13",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 0,
            }],
        },
    ),
    (
        "mummy_run13",
        MonsterFrameLine {
            frame: 46,
            next: "mummy_run14",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 4,
            }],
        },
    ),
    (
        "mummy_run14",
        MonsterFrameLine {
            frame: 47,
            next: "mummy_run15",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 8,
            }],
        },
    ),
    (
        "mummy_run15",
        MonsterFrameLine {
            frame: 48,
            next: "mummy_run16",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 12,
            }],
        },
    ),
    (
        "mummy_run16",
        MonsterFrameLine {
            frame: 49,
            next: "mummy_run17",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 14,
            }],
        },
    ),
    (
        "mummy_run17",
        MonsterFrameLine {
            frame: 50,
            next: "mummy_run18",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 6,
            }],
        },
    ),
    (
        "mummy_run18",
        MonsterFrameLine {
            frame: 51,
            next: "mummy_run1",
            operations: &[
                MonsterOp::Ai {
                    mode: "run",
                    distance: 16,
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
        "mummy_atta1",
        MonsterFrameLine {
            frame: 52,
            next: "mummy_atta2",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "mummy_atta2",
        MonsterFrameLine {
            frame: 53,
            next: "mummy_atta3",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "mummy_atta3",
        MonsterFrameLine {
            frame: 54,
            next: "mummy_atta4",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "mummy_atta4",
        MonsterFrameLine {
            frame: 55,
            next: "mummy_atta5",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "mummy_atta5",
        MonsterFrameLine {
            frame: 56,
            next: "mummy_atta6",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "mummy_atta6",
        MonsterFrameLine {
            frame: 57,
            next: "mummy_atta7",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "mummy_atta7",
        MonsterFrameLine {
            frame: 58,
            next: "mummy_atta8",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "mummy_atta8",
        MonsterFrameLine {
            frame: 59,
            next: "mummy_atta9",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "mummy_atta9",
        MonsterFrameLine {
            frame: 60,
            next: "mummy_atta10",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "mummy_atta10",
        MonsterFrameLine {
            frame: 61,
            next: "mummy_atta11",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "mummy_atta11",
        MonsterFrameLine {
            frame: 62,
            next: "mummy_atta12",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "mummy_atta12",
        MonsterFrameLine {
            frame: 63,
            next: "mummy_atta13",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "mummy_atta13",
        MonsterFrameLine {
            frame: 64,
            next: "mummy_run1",
            operations: &[MonsterOp::Action("mummy:mummy_atta13")],
        },
    ),
    (
        "mummy_attb1",
        MonsterFrameLine {
            frame: 65,
            next: "mummy_attb2",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "mummy_attb2",
        MonsterFrameLine {
            frame: 66,
            next: "mummy_attb3",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "mummy_attb3",
        MonsterFrameLine {
            frame: 67,
            next: "mummy_attb4",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "mummy_attb4",
        MonsterFrameLine {
            frame: 68,
            next: "mummy_attb5",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "mummy_attb5",
        MonsterFrameLine {
            frame: 69,
            next: "mummy_attb6",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "mummy_attb6",
        MonsterFrameLine {
            frame: 70,
            next: "mummy_attb7",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "mummy_attb7",
        MonsterFrameLine {
            frame: 71,
            next: "mummy_attb8",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "mummy_attb8",
        MonsterFrameLine {
            frame: 72,
            next: "mummy_attb9",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "mummy_attb9",
        MonsterFrameLine {
            frame: 73,
            next: "mummy_attb10",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "mummy_attb10",
        MonsterFrameLine {
            frame: 74,
            next: "mummy_attb11",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "mummy_attb11",
        MonsterFrameLine {
            frame: 75,
            next: "mummy_attb12",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "mummy_attb12",
        MonsterFrameLine {
            frame: 76,
            next: "mummy_attb13",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "mummy_attb13",
        MonsterFrameLine {
            frame: 77,
            next: "mummy_attb14",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "mummy_attb14",
        MonsterFrameLine {
            frame: 77,
            next: "mummy_run1",
            operations: &[MonsterOp::Action("mummy:mummy_attb14")],
        },
    ),
    (
        "mummy_attc1",
        MonsterFrameLine {
            frame: 79,
            next: "mummy_attc2",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "mummy_attc2",
        MonsterFrameLine {
            frame: 80,
            next: "mummy_attc3",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "mummy_attc3",
        MonsterFrameLine {
            frame: 81,
            next: "mummy_attc4",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "mummy_attc4",
        MonsterFrameLine {
            frame: 82,
            next: "mummy_attc5",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "mummy_attc5",
        MonsterFrameLine {
            frame: 83,
            next: "mummy_attc6",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "mummy_attc6",
        MonsterFrameLine {
            frame: 84,
            next: "mummy_attc7",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "mummy_attc7",
        MonsterFrameLine {
            frame: 85,
            next: "mummy_attc8",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "mummy_attc8",
        MonsterFrameLine {
            frame: 86,
            next: "mummy_attc9",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "mummy_attc9",
        MonsterFrameLine {
            frame: 87,
            next: "mummy_attc10",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "mummy_attc10",
        MonsterFrameLine {
            frame: 88,
            next: "mummy_attc11",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "mummy_attc11",
        MonsterFrameLine {
            frame: 89,
            next: "mummy_attc12",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "mummy_attc12",
        MonsterFrameLine {
            frame: 90,
            next: "mummy_run1",
            operations: &[MonsterOp::Action("mummy:mummy_attc12")],
        },
    ),
    (
        "mummy_paina1",
        MonsterFrameLine {
            frame: 91,
            next: "mummy_paina2",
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
        "mummy_paina2",
        MonsterFrameLine {
            frame: 92,
            next: "mummy_paina3",
            operations: &[MonsterOp::Ai {
                mode: "painforward",
                distance: 3,
            }],
        },
    ),
    (
        "mummy_paina3",
        MonsterFrameLine {
            frame: 93,
            next: "mummy_paina4",
            operations: &[MonsterOp::Ai {
                mode: "painforward",
                distance: 1,
            }],
        },
    ),
    (
        "mummy_paina4",
        MonsterFrameLine {
            frame: 94,
            next: "mummy_paina5",
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 1,
            }],
        },
    ),
    (
        "mummy_paina5",
        MonsterFrameLine {
            frame: 95,
            next: "mummy_paina6",
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 3,
            }],
        },
    ),
    (
        "mummy_paina6",
        MonsterFrameLine {
            frame: 96,
            next: "mummy_paina7",
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 1,
            }],
        },
    ),
    (
        "mummy_paina7",
        MonsterFrameLine {
            frame: 97,
            next: "mummy_paina8",
            operations: &[],
        },
    ),
    (
        "mummy_paina8",
        MonsterFrameLine {
            frame: 98,
            next: "mummy_paina9",
            operations: &[],
        },
    ),
    (
        "mummy_paina9",
        MonsterFrameLine {
            frame: 99,
            next: "mummy_paina10",
            operations: &[],
        },
    ),
    (
        "mummy_paina10",
        MonsterFrameLine {
            frame: 100,
            next: "mummy_paina11",
            operations: &[],
        },
    ),
    (
        "mummy_paina11",
        MonsterFrameLine {
            frame: 101,
            next: "mummy_paina12",
            operations: &[],
        },
    ),
    (
        "mummy_paina12",
        MonsterFrameLine {
            frame: 102,
            next: "mummy_run1",
            operations: &[],
        },
    ),
    (
        "mummy_painb1",
        MonsterFrameLine {
            frame: 103,
            next: "mummy_painb2",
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
        "mummy_painb2",
        MonsterFrameLine {
            frame: 104,
            next: "mummy_painb3",
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 2,
            }],
        },
    ),
    (
        "mummy_painb3",
        MonsterFrameLine {
            frame: 105,
            next: "mummy_painb4",
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 8,
            }],
        },
    ),
    (
        "mummy_painb4",
        MonsterFrameLine {
            frame: 106,
            next: "mummy_painb5",
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 6,
            }],
        },
    ),
    (
        "mummy_painb5",
        MonsterFrameLine {
            frame: 107,
            next: "mummy_painb6",
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 2,
            }],
        },
    ),
    (
        "mummy_painb6",
        MonsterFrameLine {
            frame: 108,
            next: "mummy_painb7",
            operations: &[],
        },
    ),
    (
        "mummy_painb7",
        MonsterFrameLine {
            frame: 109,
            next: "mummy_painb8",
            operations: &[],
        },
    ),
    (
        "mummy_painb8",
        MonsterFrameLine {
            frame: 110,
            next: "mummy_painb9",
            operations: &[],
        },
    ),
    (
        "mummy_painb9",
        MonsterFrameLine {
            frame: 111,
            next: "mummy_painb10",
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
        "mummy_painb10",
        MonsterFrameLine {
            frame: 112,
            next: "mummy_painb11",
            operations: &[],
        },
    ),
    (
        "mummy_painb11",
        MonsterFrameLine {
            frame: 113,
            next: "mummy_painb12",
            operations: &[],
        },
    ),
    (
        "mummy_painb12",
        MonsterFrameLine {
            frame: 114,
            next: "mummy_painb13",
            operations: &[],
        },
    ),
    (
        "mummy_painb13",
        MonsterFrameLine {
            frame: 115,
            next: "mummy_painb14",
            operations: &[],
        },
    ),
    (
        "mummy_painb14",
        MonsterFrameLine {
            frame: 116,
            next: "mummy_painb15",
            operations: &[],
        },
    ),
    (
        "mummy_painb15",
        MonsterFrameLine {
            frame: 117,
            next: "mummy_painb16",
            operations: &[],
        },
    ),
    (
        "mummy_painb16",
        MonsterFrameLine {
            frame: 118,
            next: "mummy_painb17",
            operations: &[],
        },
    ),
    (
        "mummy_painb17",
        MonsterFrameLine {
            frame: 119,
            next: "mummy_painb18",
            operations: &[],
        },
    ),
    (
        "mummy_painb18",
        MonsterFrameLine {
            frame: 120,
            next: "mummy_painb19",
            operations: &[],
        },
    ),
    (
        "mummy_painb19",
        MonsterFrameLine {
            frame: 121,
            next: "mummy_painb20",
            operations: &[],
        },
    ),
    (
        "mummy_painb20",
        MonsterFrameLine {
            frame: 122,
            next: "mummy_painb21",
            operations: &[],
        },
    ),
    (
        "mummy_painb21",
        MonsterFrameLine {
            frame: 123,
            next: "mummy_painb22",
            operations: &[],
        },
    ),
    (
        "mummy_painb22",
        MonsterFrameLine {
            frame: 124,
            next: "mummy_painb23",
            operations: &[],
        },
    ),
    (
        "mummy_painb23",
        MonsterFrameLine {
            frame: 125,
            next: "mummy_painb24",
            operations: &[],
        },
    ),
    (
        "mummy_painb24",
        MonsterFrameLine {
            frame: 126,
            next: "mummy_painb25",
            operations: &[],
        },
    ),
    (
        "mummy_painb25",
        MonsterFrameLine {
            frame: 127,
            next: "mummy_painb26",
            operations: &[MonsterOp::Ai {
                mode: "painforward",
                distance: 1,
            }],
        },
    ),
    (
        "mummy_painb26",
        MonsterFrameLine {
            frame: 128,
            next: "mummy_painb27",
            operations: &[],
        },
    ),
    (
        "mummy_painb27",
        MonsterFrameLine {
            frame: 129,
            next: "mummy_painb28",
            operations: &[],
        },
    ),
    (
        "mummy_painb28",
        MonsterFrameLine {
            frame: 130,
            next: "mummy_run1",
            operations: &[],
        },
    ),
    (
        "mummy_painc1",
        MonsterFrameLine {
            frame: 131,
            next: "mummy_painc2",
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
        "mummy_painc2",
        MonsterFrameLine {
            frame: 132,
            next: "mummy_painc3",
            operations: &[],
        },
    ),
    (
        "mummy_painc3",
        MonsterFrameLine {
            frame: 133,
            next: "mummy_painc4",
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 3,
            }],
        },
    ),
    (
        "mummy_painc4",
        MonsterFrameLine {
            frame: 134,
            next: "mummy_painc5",
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 1,
            }],
        },
    ),
    (
        "mummy_painc5",
        MonsterFrameLine {
            frame: 135,
            next: "mummy_painc6",
            operations: &[],
        },
    ),
    (
        "mummy_painc6",
        MonsterFrameLine {
            frame: 136,
            next: "mummy_painc7",
            operations: &[],
        },
    ),
    (
        "mummy_painc7",
        MonsterFrameLine {
            frame: 137,
            next: "mummy_painc8",
            operations: &[],
        },
    ),
    (
        "mummy_painc8",
        MonsterFrameLine {
            frame: 138,
            next: "mummy_painc9",
            operations: &[],
        },
    ),
    (
        "mummy_painc9",
        MonsterFrameLine {
            frame: 139,
            next: "mummy_painc10",
            operations: &[],
        },
    ),
    (
        "mummy_painc10",
        MonsterFrameLine {
            frame: 140,
            next: "mummy_painc11",
            operations: &[],
        },
    ),
    (
        "mummy_painc11",
        MonsterFrameLine {
            frame: 141,
            next: "mummy_painc12",
            operations: &[MonsterOp::Ai {
                mode: "painforward",
                distance: 1,
            }],
        },
    ),
    (
        "mummy_painc12",
        MonsterFrameLine {
            frame: 142,
            next: "mummy_painc13",
            operations: &[MonsterOp::Ai {
                mode: "painforward",
                distance: 1,
            }],
        },
    ),
    (
        "mummy_painc13",
        MonsterFrameLine {
            frame: 143,
            next: "mummy_painc14",
            operations: &[],
        },
    ),
    (
        "mummy_painc14",
        MonsterFrameLine {
            frame: 144,
            next: "mummy_painc15",
            operations: &[],
        },
    ),
    (
        "mummy_painc15",
        MonsterFrameLine {
            frame: 145,
            next: "mummy_painc16",
            operations: &[],
        },
    ),
    (
        "mummy_painc16",
        MonsterFrameLine {
            frame: 146,
            next: "mummy_painc17",
            operations: &[],
        },
    ),
    (
        "mummy_painc17",
        MonsterFrameLine {
            frame: 147,
            next: "mummy_painc18",
            operations: &[],
        },
    ),
    (
        "mummy_painc18",
        MonsterFrameLine {
            frame: 148,
            next: "mummy_run1",
            operations: &[],
        },
    ),
    (
        "mummy_paind1",
        MonsterFrameLine {
            frame: 149,
            next: "mummy_paind2",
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
        "mummy_paind2",
        MonsterFrameLine {
            frame: 150,
            next: "mummy_paind3",
            operations: &[],
        },
    ),
    (
        "mummy_paind3",
        MonsterFrameLine {
            frame: 151,
            next: "mummy_paind4",
            operations: &[],
        },
    ),
    (
        "mummy_paind4",
        MonsterFrameLine {
            frame: 152,
            next: "mummy_paind5",
            operations: &[],
        },
    ),
    (
        "mummy_paind5",
        MonsterFrameLine {
            frame: 153,
            next: "mummy_paind6",
            operations: &[],
        },
    ),
    (
        "mummy_paind6",
        MonsterFrameLine {
            frame: 154,
            next: "mummy_paind7",
            operations: &[],
        },
    ),
    (
        "mummy_paind7",
        MonsterFrameLine {
            frame: 155,
            next: "mummy_paind8",
            operations: &[],
        },
    ),
    (
        "mummy_paind8",
        MonsterFrameLine {
            frame: 156,
            next: "mummy_paind9",
            operations: &[],
        },
    ),
    (
        "mummy_paind9",
        MonsterFrameLine {
            frame: 157,
            next: "mummy_paind10",
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 1,
            }],
        },
    ),
    (
        "mummy_paind10",
        MonsterFrameLine {
            frame: 158,
            next: "mummy_paind11",
            operations: &[],
        },
    ),
    (
        "mummy_paind11",
        MonsterFrameLine {
            frame: 159,
            next: "mummy_paind12",
            operations: &[],
        },
    ),
    (
        "mummy_paind12",
        MonsterFrameLine {
            frame: 160,
            next: "mummy_paind13",
            operations: &[],
        },
    ),
    (
        "mummy_paind13",
        MonsterFrameLine {
            frame: 161,
            next: "mummy_run1",
            operations: &[],
        },
    ),
    (
        "mummy_paine1",
        MonsterFrameLine {
            frame: 162,
            next: "mummy_paine2",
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
        "mummy_paine2",
        MonsterFrameLine {
            frame: 163,
            next: "mummy_paine3",
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 8,
            }],
        },
    ),
    (
        "mummy_paine3",
        MonsterFrameLine {
            frame: 164,
            next: "mummy_paine4",
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 5,
            }],
        },
    ),
    (
        "mummy_paine4",
        MonsterFrameLine {
            frame: 165,
            next: "mummy_paine5",
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 3,
            }],
        },
    ),
    (
        "mummy_paine5",
        MonsterFrameLine {
            frame: 166,
            next: "mummy_paine6",
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 1,
            }],
        },
    ),
    (
        "mummy_paine6",
        MonsterFrameLine {
            frame: 167,
            next: "mummy_paine7",
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 2,
            }],
        },
    ),
    (
        "mummy_paine7",
        MonsterFrameLine {
            frame: 168,
            next: "mummy_paine8",
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 1,
            }],
        },
    ),
    (
        "mummy_paine8",
        MonsterFrameLine {
            frame: 169,
            next: "mummy_paine9",
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 1,
            }],
        },
    ),
    (
        "mummy_paine9",
        MonsterFrameLine {
            frame: 170,
            next: "mummy_paine10",
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 2,
            }],
        },
    ),
    (
        "mummy_paine10",
        MonsterFrameLine {
            frame: 171,
            next: "mummy_paine11",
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
        "mummy_paine11",
        MonsterFrameLine {
            frame: 172,
            next: "mummy_paine12",
            operations: &[MonsterOp::Action("mummy:mummy_paine11")],
        },
    ),
    (
        "mummy_paine12",
        MonsterFrameLine {
            frame: 173,
            next: "mummy_paine13",
            operations: &[MonsterOp::Action("mummy:mummy_paine12")],
        },
    ),
    (
        "mummy_paine13",
        MonsterFrameLine {
            frame: 174,
            next: "mummy_paine14",
            operations: &[],
        },
    ),
    (
        "mummy_paine14",
        MonsterFrameLine {
            frame: 175,
            next: "mummy_paine15",
            operations: &[],
        },
    ),
    (
        "mummy_paine15",
        MonsterFrameLine {
            frame: 176,
            next: "mummy_paine16",
            operations: &[],
        },
    ),
    (
        "mummy_paine16",
        MonsterFrameLine {
            frame: 177,
            next: "mummy_paine17",
            operations: &[],
        },
    ),
    (
        "mummy_paine17",
        MonsterFrameLine {
            frame: 178,
            next: "mummy_paine18",
            operations: &[],
        },
    ),
    (
        "mummy_paine18",
        MonsterFrameLine {
            frame: 179,
            next: "mummy_paine19",
            operations: &[],
        },
    ),
    (
        "mummy_paine19",
        MonsterFrameLine {
            frame: 180,
            next: "mummy_paine20",
            operations: &[],
        },
    ),
    (
        "mummy_paine20",
        MonsterFrameLine {
            frame: 181,
            next: "mummy_paine21",
            operations: &[],
        },
    ),
    (
        "mummy_paine21",
        MonsterFrameLine {
            frame: 182,
            next: "mummy_paine22",
            operations: &[],
        },
    ),
    (
        "mummy_paine22",
        MonsterFrameLine {
            frame: 183,
            next: "mummy_paine23",
            operations: &[],
        },
    ),
    (
        "mummy_paine23",
        MonsterFrameLine {
            frame: 184,
            next: "mummy_paine24",
            operations: &[],
        },
    ),
    (
        "mummy_paine24",
        MonsterFrameLine {
            frame: 185,
            next: "mummy_paine25",
            operations: &[],
        },
    ),
    (
        "mummy_paine25",
        MonsterFrameLine {
            frame: 186,
            next: "mummy_paine26",
            operations: &[MonsterOp::Ai {
                mode: "painforward",
                distance: 5,
            }],
        },
    ),
    (
        "mummy_paine26",
        MonsterFrameLine {
            frame: 187,
            next: "mummy_paine27",
            operations: &[MonsterOp::Ai {
                mode: "painforward",
                distance: 3,
            }],
        },
    ),
    (
        "mummy_paine27",
        MonsterFrameLine {
            frame: 188,
            next: "mummy_paine28",
            operations: &[MonsterOp::Ai {
                mode: "painforward",
                distance: 1,
            }],
        },
    ),
    (
        "mummy_paine28",
        MonsterFrameLine {
            frame: 189,
            next: "mummy_paine29",
            operations: &[MonsterOp::Ai {
                mode: "pain",
                distance: 1,
            }],
        },
    ),
    (
        "mummy_paine29",
        MonsterFrameLine {
            frame: 190,
            next: "mummy_paine30",
            operations: &[],
        },
    ),
    (
        "mummy_paine30",
        MonsterFrameLine {
            frame: 191,
            next: "mummy_run1",
            operations: &[],
        },
    ),
    (
        "mummy_sleep",
        MonsterFrameLine {
            frame: 172,
            next: "mummy_sleep",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
];

/// Frames for `rottweiler.ts` (86 frames).
pub const ROTTWEILER_FRAMES: &[(&str, MonsterFrameLine)] = &[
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
                MonsterOp::Ai {
                    mode: "walk",
                    distance: 8,
                },
                MonsterOp::Sound {
                    path: "dog/idle.wav",
                    channel: "voice",
                    attenuation: 2,
                    comparison: "less",
                    chance: 0.2,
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
                MonsterOp::Ai {
                    mode: "run",
                    distance: 16,
                },
                MonsterOp::Sound {
                    path: "dog/idle.wav",
                    channel: "voice",
                    attenuation: 2,
                    comparison: "less",
                    chance: 0.2,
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
            operations: &[MonsterOp::Action("rottweiler:dog_leap2")],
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

/// Frames for `s_wrath.ts` (114 frames).
pub const S_WRATH_FRAMES: &[(&str, MonsterFrameLine)] = &[
    (
        "overlord_stand1",
        MonsterFrameLine {
            frame: 1,
            next: "overlord_stand1",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "overlord_walk01",
        MonsterFrameLine {
            frame: 1,
            next: "overlord_walk02",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 8,
            }],
        },
    ),
    (
        "overlord_walk02",
        MonsterFrameLine {
            frame: 2,
            next: "overlord_walk03",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 8,
            }],
        },
    ),
    (
        "overlord_walk03",
        MonsterFrameLine {
            frame: 3,
            next: "overlord_walk04",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 8,
            }],
        },
    ),
    (
        "overlord_walk04",
        MonsterFrameLine {
            frame: 4,
            next: "overlord_walk05",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 8,
            }],
        },
    ),
    (
        "overlord_walk05",
        MonsterFrameLine {
            frame: 5,
            next: "overlord_walk06",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 8,
            }],
        },
    ),
    (
        "overlord_walk06",
        MonsterFrameLine {
            frame: 6,
            next: "overlord_walk07",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 8,
            }],
        },
    ),
    (
        "overlord_walk07",
        MonsterFrameLine {
            frame: 7,
            next: "overlord_walk08",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 8,
            }],
        },
    ),
    (
        "overlord_walk08",
        MonsterFrameLine {
            frame: 8,
            next: "overlord_walk09",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 8,
            }],
        },
    ),
    (
        "overlord_walk09",
        MonsterFrameLine {
            frame: 9,
            next: "overlord_walk10",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 8,
            }],
        },
    ),
    (
        "overlord_walk10",
        MonsterFrameLine {
            frame: 10,
            next: "overlord_walk11",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 8,
            }],
        },
    ),
    (
        "overlord_walk11",
        MonsterFrameLine {
            frame: 11,
            next: "overlord_walk12",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 8,
            }],
        },
    ),
    (
        "overlord_walk12",
        MonsterFrameLine {
            frame: 12,
            next: "overlord_walk13",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 8,
            }],
        },
    ),
    (
        "overlord_walk13",
        MonsterFrameLine {
            frame: 13,
            next: "overlord_walk14",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 8,
            }],
        },
    ),
    (
        "overlord_walk14",
        MonsterFrameLine {
            frame: 14,
            next: "overlord_walk15",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 8,
            }],
        },
    ),
    (
        "overlord_walk15",
        MonsterFrameLine {
            frame: 15,
            next: "overlord_walk01",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 8,
            }],
        },
    ),
    (
        "overlord_run01",
        MonsterFrameLine {
            frame: 1,
            next: "overlord_run02",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 12,
            }],
        },
    ),
    (
        "overlord_run02",
        MonsterFrameLine {
            frame: 2,
            next: "overlord_run03",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 12,
            }],
        },
    ),
    (
        "overlord_run03",
        MonsterFrameLine {
            frame: 3,
            next: "overlord_run04",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 12,
            }],
        },
    ),
    (
        "overlord_run04",
        MonsterFrameLine {
            frame: 4,
            next: "overlord_run05",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 12,
            }],
        },
    ),
    (
        "overlord_run05",
        MonsterFrameLine {
            frame: 5,
            next: "overlord_run06",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 12,
            }],
        },
    ),
    (
        "overlord_run06",
        MonsterFrameLine {
            frame: 6,
            next: "overlord_run07",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 12,
            }],
        },
    ),
    (
        "overlord_run07",
        MonsterFrameLine {
            frame: 7,
            next: "overlord_run08",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 12,
            }],
        },
    ),
    (
        "overlord_run08",
        MonsterFrameLine {
            frame: 8,
            next: "overlord_run09",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 12,
            }],
        },
    ),
    (
        "overlord_run09",
        MonsterFrameLine {
            frame: 9,
            next: "overlord_run10",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 12,
            }],
        },
    ),
    (
        "overlord_run10",
        MonsterFrameLine {
            frame: 10,
            next: "overlord_run11",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 12,
            }],
        },
    ),
    (
        "overlord_run11",
        MonsterFrameLine {
            frame: 11,
            next: "overlord_run12",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 12,
            }],
        },
    ),
    (
        "overlord_run12",
        MonsterFrameLine {
            frame: 12,
            next: "overlord_run13",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 12,
            }],
        },
    ),
    (
        "overlord_run13",
        MonsterFrameLine {
            frame: 13,
            next: "overlord_run14",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 12,
            }],
        },
    ),
    (
        "overlord_run14",
        MonsterFrameLine {
            frame: 14,
            next: "overlord_run15",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 12,
            }],
        },
    ),
    (
        "overlord_run15",
        MonsterFrameLine {
            frame: 15,
            next: "overlord_run01",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 12,
            }],
        },
    ),
    (
        "overlord_at_a01",
        MonsterFrameLine {
            frame: 16,
            next: "overlord_at_a02",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "overlord_at_a02",
        MonsterFrameLine {
            frame: 17,
            next: "overlord_at_a03",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "overlord_at_a03",
        MonsterFrameLine {
            frame: 18,
            next: "overlord_at_a04",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "overlord_at_a04",
        MonsterFrameLine {
            frame: 19,
            next: "overlord_at_a05",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "overlord_at_a05",
        MonsterFrameLine {
            frame: 20,
            next: "overlord_at_a06",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "overlord_at_a06",
        MonsterFrameLine {
            frame: 21,
            next: "overlord_at_a07",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "overlord_at_a07",
        MonsterFrameLine {
            frame: 22,
            next: "overlord_at_a08",
            operations: &[MonsterOp::Action("overlord_smash")],
        },
    ),
    (
        "overlord_at_a08",
        MonsterFrameLine {
            frame: 23,
            next: "overlord_at_a09",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "overlord_at_a09",
        MonsterFrameLine {
            frame: 24,
            next: "overlord_at_a10",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "overlord_at_a10",
        MonsterFrameLine {
            frame: 25,
            next: "overlord_run01",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "overlord_at_b01",
        MonsterFrameLine {
            frame: 26,
            next: "overlord_at_b02",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "overlord_at_b02",
        MonsterFrameLine {
            frame: 27,
            next: "overlord_at_b03",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "overlord_at_b03",
        MonsterFrameLine {
            frame: 28,
            next: "overlord_at_b04",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "overlord_at_b04",
        MonsterFrameLine {
            frame: 29,
            next: "overlord_at_b05",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "overlord_at_b05",
        MonsterFrameLine {
            frame: 30,
            next: "overlord_at_b06",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "overlord_at_b06",
        MonsterFrameLine {
            frame: 31,
            next: "overlord_at_b07",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "overlord_at_b07",
        MonsterFrameLine {
            frame: 32,
            next: "overlord_at_b08",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "overlord_at_b08",
        MonsterFrameLine {
            frame: 33,
            next: "overlord_at_b09",
            operations: &[MonsterOp::Action("overlord_smash")],
        },
    ),
    (
        "overlord_at_b09",
        MonsterFrameLine {
            frame: 34,
            next: "overlord_at_b10",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "overlord_at_b10",
        MonsterFrameLine {
            frame: 35,
            next: "overlord_at_b11",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "overlord_at_b11",
        MonsterFrameLine {
            frame: 36,
            next: "overlord_at_b12",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "overlord_at_b12",
        MonsterFrameLine {
            frame: 37,
            next: "overlord_at_b13",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "overlord_at_b13",
        MonsterFrameLine {
            frame: 38,
            next: "overlord_at_b14",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "overlord_at_b14",
        MonsterFrameLine {
            frame: 39,
            next: "overlord_run01",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "overlord_at_c01",
        MonsterFrameLine {
            frame: 40,
            next: "overlord_at_c02",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "overlord_at_c02",
        MonsterFrameLine {
            frame: 41,
            next: "overlord_at_c03",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "overlord_at_c03",
        MonsterFrameLine {
            frame: 42,
            next: "overlord_at_c04",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "overlord_at_c04",
        MonsterFrameLine {
            frame: 43,
            next: "overlord_at_c05",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "overlord_at_c05",
        MonsterFrameLine {
            frame: 44,
            next: "overlord_at_c06",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "overlord_at_c06",
        MonsterFrameLine {
            frame: 45,
            next: "overlord_at_c07",
            operations: &[MonsterOp::Action("overlord_smash")],
        },
    ),
    (
        "overlord_at_c07",
        MonsterFrameLine {
            frame: 46,
            next: "overlord_at_c08",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "overlord_at_c08",
        MonsterFrameLine {
            frame: 47,
            next: "overlord_at_c09",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "overlord_at_c09",
        MonsterFrameLine {
            frame: 48,
            next: "overlord_at_c10",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "overlord_at_c10",
        MonsterFrameLine {
            frame: 49,
            next: "overlord_at_c11",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "overlord_at_c11",
        MonsterFrameLine {
            frame: 50,
            next: "overlord_at_c12",
            operations: &[MonsterOp::Action("overlord_smash")],
        },
    ),
    (
        "overlord_at_c12",
        MonsterFrameLine {
            frame: 51,
            next: "overlord_at_c13",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "overlord_at_c13",
        MonsterFrameLine {
            frame: 52,
            next: "overlord_at_c14",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "overlord_at_c14",
        MonsterFrameLine {
            frame: 53,
            next: "overlord_run01",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "overlord_msl_a01",
        MonsterFrameLine {
            frame: 54,
            next: "overlord_msl_a02",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "overlord_msl_a02",
        MonsterFrameLine {
            frame: 55,
            next: "overlord_msl_a03",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "overlord_msl_a03",
        MonsterFrameLine {
            frame: 56,
            next: "overlord_msl_a04",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "overlord_msl_a04",
        MonsterFrameLine {
            frame: 57,
            next: "overlord_msl_a05",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "overlord_msl_a05",
        MonsterFrameLine {
            frame: 58,
            next: "overlord_msl_a06",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "overlord_msl_a06",
        MonsterFrameLine {
            frame: 59,
            next: "overlord_msl_a07",
            operations: &[MonsterOp::Action("WrathMissile(4)")],
        },
    ),
    (
        "overlord_msl_a07",
        MonsterFrameLine {
            frame: 60,
            next: "overlord_msl_a08",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "overlord_msl_a08",
        MonsterFrameLine {
            frame: 61,
            next: "overlord_msl_a09",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "overlord_msl_a09",
        MonsterFrameLine {
            frame: 62,
            next: "overlord_msl_a10",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "overlord_msl_a10",
        MonsterFrameLine {
            frame: 63,
            next: "overlord_msl_a11",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "overlord_msl_a11",
        MonsterFrameLine {
            frame: 64,
            next: "overlord_msl_a12",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "overlord_msl_a12",
        MonsterFrameLine {
            frame: 65,
            next: "overlord_run01",
            operations: &[MonsterOp::Action("overlord_teleport")],
        },
    ),
    (
        "overlord_pn_a01",
        MonsterFrameLine {
            frame: 66,
            next: "overlord_pn_a02",
            operations: &[],
        },
    ),
    (
        "overlord_pn_a02",
        MonsterFrameLine {
            frame: 67,
            next: "overlord_pn_a03",
            operations: &[],
        },
    ),
    (
        "overlord_pn_a03",
        MonsterFrameLine {
            frame: 68,
            next: "overlord_pn_a04",
            operations: &[MonsterOp::Action("overlord_teleport")],
        },
    ),
    (
        "overlord_pn_a04",
        MonsterFrameLine {
            frame: 69,
            next: "overlord_pn_a05",
            operations: &[],
        },
    ),
    (
        "overlord_pn_a05",
        MonsterFrameLine {
            frame: 70,
            next: "overlord_pn_a06",
            operations: &[],
        },
    ),
    (
        "overlord_pn_a06",
        MonsterFrameLine {
            frame: 71,
            next: "overlord_pn_a07",
            operations: &[],
        },
    ),
    (
        "overlord_pn_a07",
        MonsterFrameLine {
            frame: 72,
            next: "overlord_run01",
            operations: &[],
        },
    ),
    (
        "overlord_pn_b01",
        MonsterFrameLine {
            frame: 80,
            next: "overlord_pn_b02",
            operations: &[],
        },
    ),
    (
        "overlord_pn_b02",
        MonsterFrameLine {
            frame: 81,
            next: "overlord_pn_b03",
            operations: &[],
        },
    ),
    (
        "overlord_pn_b03",
        MonsterFrameLine {
            frame: 82,
            next: "overlord_pn_b04",
            operations: &[MonsterOp::Action("overlord_teleport")],
        },
    ),
    (
        "overlord_pn_b04",
        MonsterFrameLine {
            frame: 83,
            next: "overlord_pn_b05",
            operations: &[],
        },
    ),
    (
        "overlord_pn_b05",
        MonsterFrameLine {
            frame: 84,
            next: "overlord_pn_b06",
            operations: &[],
        },
    ),
    (
        "overlord_pn_b06",
        MonsterFrameLine {
            frame: 85,
            next: "overlord_pn_b07",
            operations: &[],
        },
    ),
    (
        "overlord_pn_b07",
        MonsterFrameLine {
            frame: 86,
            next: "overlord_run01",
            operations: &[],
        },
    ),
    (
        "overlord_die01",
        MonsterFrameLine {
            frame: 91,
            next: "overlord_die02",
            operations: &[MonsterOp::Action("s_wrath:overlord_die01")],
        },
    ),
    (
        "overlord_die02",
        MonsterFrameLine {
            frame: 92,
            next: "overlord_die03",
            operations: &[MonsterOp::Action("s_wrath:overlord_die02")],
        },
    ),
    (
        "overlord_die03",
        MonsterFrameLine {
            frame: 93,
            next: "overlord_die04",
            operations: &[MonsterOp::Action("s_wrath:overlord_die01")],
        },
    ),
    (
        "overlord_die04",
        MonsterFrameLine {
            frame: 94,
            next: "overlord_die05",
            operations: &[MonsterOp::Action("s_wrath:overlord_die01")],
        },
    ),
    (
        "overlord_die05",
        MonsterFrameLine {
            frame: 95,
            next: "overlord_die06",
            operations: &[MonsterOp::Action("s_wrath:overlord_die01")],
        },
    ),
    (
        "overlord_die06",
        MonsterFrameLine {
            frame: 96,
            next: "overlord_die07",
            operations: &[MonsterOp::Action("s_wrath:overlord_die01")],
        },
    ),
    (
        "overlord_die07",
        MonsterFrameLine {
            frame: 97,
            next: "overlord_die08",
            operations: &[MonsterOp::Action("s_wrath:overlord_die01")],
        },
    ),
    (
        "overlord_die08",
        MonsterFrameLine {
            frame: 98,
            next: "overlord_die09",
            operations: &[MonsterOp::Action("s_wrath:overlord_die01")],
        },
    ),
    (
        "overlord_die09",
        MonsterFrameLine {
            frame: 99,
            next: "overlord_die10",
            operations: &[MonsterOp::Action("s_wrath:overlord_die01")],
        },
    ),
    (
        "overlord_die10",
        MonsterFrameLine {
            frame: 99,
            next: "overlord_die11",
            operations: &[MonsterOp::Action("s_wrath:overlord_die01")],
        },
    ),
    (
        "overlord_die11",
        MonsterFrameLine {
            frame: 100,
            next: "overlord_die12",
            operations: &[MonsterOp::Action("s_wrath:overlord_die01")],
        },
    ),
    (
        "overlord_die12",
        MonsterFrameLine {
            frame: 101,
            next: "overlord_die13",
            operations: &[MonsterOp::Action("s_wrath:overlord_die01")],
        },
    ),
    (
        "overlord_die13",
        MonsterFrameLine {
            frame: 102,
            next: "overlord_die14",
            operations: &[MonsterOp::Action("s_wrath:overlord_die01")],
        },
    ),
    (
        "overlord_die14",
        MonsterFrameLine {
            frame: 103,
            next: "overlord_die15",
            operations: &[MonsterOp::Action("s_wrath:overlord_die01")],
        },
    ),
    (
        "overlord_die15",
        MonsterFrameLine {
            frame: 104,
            next: "overlord_die16",
            operations: &[MonsterOp::Action("s_wrath:overlord_die01")],
        },
    ),
    (
        "overlord_die16",
        MonsterFrameLine {
            frame: 105,
            next: "overlord_die17",
            operations: &[MonsterOp::Action("s_wrath:overlord_die01")],
        },
    ),
    (
        "overlord_die17",
        MonsterFrameLine {
            frame: 106,
            next: "overlord_die18",
            operations: &[MonsterOp::Action("s_wrath:overlord_die17")],
        },
    ),
    (
        "overlord_die18",
        MonsterFrameLine {
            frame: 107,
            next: "overlord_die19",
            operations: &[MonsterOp::Action("s_wrath:overlord_die18")],
        },
    ),
    (
        "overlord_die19",
        MonsterFrameLine {
            frame: 107,
            next: "overlord_die19",
            operations: &[MonsterOp::Action("s_wrath:overlord_die19")],
        },
    ),
];

/// Frames for `wrath.ts` (93 frames).
pub const WRATH_FRAMES: &[(&str, MonsterFrameLine)] = &[
    (
        "wrath_stand1",
        MonsterFrameLine {
            frame: 1,
            next: "wrath_stand1",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "wrath_walk01",
        MonsterFrameLine {
            frame: 1,
            next: "wrath_walk02",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 8,
            }],
        },
    ),
    (
        "wrath_walk02",
        MonsterFrameLine {
            frame: 2,
            next: "wrath_walk03",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 8,
            }],
        },
    ),
    (
        "wrath_walk03",
        MonsterFrameLine {
            frame: 3,
            next: "wrath_walk04",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 8,
            }],
        },
    ),
    (
        "wrath_walk04",
        MonsterFrameLine {
            frame: 4,
            next: "wrath_walk05",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 8,
            }],
        },
    ),
    (
        "wrath_walk05",
        MonsterFrameLine {
            frame: 5,
            next: "wrath_walk06",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 8,
            }],
        },
    ),
    (
        "wrath_walk06",
        MonsterFrameLine {
            frame: 6,
            next: "wrath_walk07",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 8,
            }],
        },
    ),
    (
        "wrath_walk07",
        MonsterFrameLine {
            frame: 7,
            next: "wrath_walk08",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 8,
            }],
        },
    ),
    (
        "wrath_walk08",
        MonsterFrameLine {
            frame: 8,
            next: "wrath_walk09",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 8,
            }],
        },
    ),
    (
        "wrath_walk09",
        MonsterFrameLine {
            frame: 9,
            next: "wrath_walk10",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 8,
            }],
        },
    ),
    (
        "wrath_walk10",
        MonsterFrameLine {
            frame: 10,
            next: "wrath_walk11",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 8,
            }],
        },
    ),
    (
        "wrath_walk11",
        MonsterFrameLine {
            frame: 11,
            next: "wrath_walk12",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 8,
            }],
        },
    ),
    (
        "wrath_walk12",
        MonsterFrameLine {
            frame: 12,
            next: "wrath_walk01",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 8,
            }],
        },
    ),
    (
        "wrath_run01",
        MonsterFrameLine {
            frame: 1,
            next: "wrath_run02",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 12,
            }],
        },
    ),
    (
        "wrath_run02",
        MonsterFrameLine {
            frame: 2,
            next: "wrath_run03",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 12,
            }],
        },
    ),
    (
        "wrath_run03",
        MonsterFrameLine {
            frame: 3,
            next: "wrath_run04",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 12,
            }],
        },
    ),
    (
        "wrath_run04",
        MonsterFrameLine {
            frame: 4,
            next: "wrath_run05",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 12,
            }],
        },
    ),
    (
        "wrath_run05",
        MonsterFrameLine {
            frame: 5,
            next: "wrath_run06",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 12,
            }],
        },
    ),
    (
        "wrath_run06",
        MonsterFrameLine {
            frame: 6,
            next: "wrath_run07",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 12,
            }],
        },
    ),
    (
        "wrath_run07",
        MonsterFrameLine {
            frame: 7,
            next: "wrath_run08",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 12,
            }],
        },
    ),
    (
        "wrath_run08",
        MonsterFrameLine {
            frame: 8,
            next: "wrath_run09",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 12,
            }],
        },
    ),
    (
        "wrath_run09",
        MonsterFrameLine {
            frame: 9,
            next: "wrath_run10",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 12,
            }],
        },
    ),
    (
        "wrath_run10",
        MonsterFrameLine {
            frame: 10,
            next: "wrath_run11",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 12,
            }],
        },
    ),
    (
        "wrath_run11",
        MonsterFrameLine {
            frame: 11,
            next: "wrath_run12",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 12,
            }],
        },
    ),
    (
        "wrath_run12",
        MonsterFrameLine {
            frame: 12,
            next: "wrath_run01",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 12,
            }],
        },
    ),
    (
        "wrath_at_a01",
        MonsterFrameLine {
            frame: 13,
            next: "wrath_at_a02",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "wrath_at_a02",
        MonsterFrameLine {
            frame: 14,
            next: "wrath_at_a03",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "wrath_at_a03",
        MonsterFrameLine {
            frame: 15,
            next: "wrath_at_a04",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "wrath_at_a04",
        MonsterFrameLine {
            frame: 16,
            next: "wrath_at_a05",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "wrath_at_a05",
        MonsterFrameLine {
            frame: 17,
            next: "wrath_at_a06",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "wrath_at_a06",
        MonsterFrameLine {
            frame: 18,
            next: "wrath_at_a07",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "wrath_at_a07",
        MonsterFrameLine {
            frame: 19,
            next: "wrath_at_a08",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "wrath_at_a08",
        MonsterFrameLine {
            frame: 20,
            next: "wrath_at_a09",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "wrath_at_a09",
        MonsterFrameLine {
            frame: 21,
            next: "wrath_at_a10",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "wrath_at_a10",
        MonsterFrameLine {
            frame: 22,
            next: "wrath_at_a11",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "wrath_at_a11",
        MonsterFrameLine {
            frame: 23,
            next: "wrath_at_a12",
            operations: &[MonsterOp::Action("WrathMissile(1)")],
        },
    ),
    (
        "wrath_at_a12",
        MonsterFrameLine {
            frame: 24,
            next: "wrath_at_a13",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "wrath_at_a13",
        MonsterFrameLine {
            frame: 25,
            next: "wrath_at_a14",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "wrath_at_a14",
        MonsterFrameLine {
            frame: 26,
            next: "wrath_run01",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "wrath_at_b01",
        MonsterFrameLine {
            frame: 27,
            next: "wrath_at_b02",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "wrath_at_b02",
        MonsterFrameLine {
            frame: 28,
            next: "wrath_at_b03",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "wrath_at_b03",
        MonsterFrameLine {
            frame: 29,
            next: "wrath_at_b04",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "wrath_at_b04",
        MonsterFrameLine {
            frame: 30,
            next: "wrath_at_b05",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "wrath_at_b05",
        MonsterFrameLine {
            frame: 31,
            next: "wrath_at_b06",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "wrath_at_b06",
        MonsterFrameLine {
            frame: 32,
            next: "wrath_at_b07",
            operations: &[MonsterOp::Action("WrathMissile(2)")],
        },
    ),
    (
        "wrath_at_b07",
        MonsterFrameLine {
            frame: 33,
            next: "wrath_at_b08",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "wrath_at_b08",
        MonsterFrameLine {
            frame: 34,
            next: "wrath_at_b09",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "wrath_at_b09",
        MonsterFrameLine {
            frame: 35,
            next: "wrath_at_b10",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "wrath_at_b10",
        MonsterFrameLine {
            frame: 36,
            next: "wrath_at_b11",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "wrath_at_b11",
        MonsterFrameLine {
            frame: 37,
            next: "wrath_at_b12",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "wrath_at_b12",
        MonsterFrameLine {
            frame: 38,
            next: "wrath_at_b13",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "wrath_at_b13",
        MonsterFrameLine {
            frame: 39,
            next: "wrath_run01",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "wrath_at_c01",
        MonsterFrameLine {
            frame: 40,
            next: "wrath_at_c02",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "wrath_at_c02",
        MonsterFrameLine {
            frame: 41,
            next: "wrath_at_c03",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "wrath_at_c03",
        MonsterFrameLine {
            frame: 42,
            next: "wrath_at_c04",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "wrath_at_c04",
        MonsterFrameLine {
            frame: 43,
            next: "wrath_at_c05",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "wrath_at_c05",
        MonsterFrameLine {
            frame: 44,
            next: "wrath_at_c06",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "wrath_at_c06",
        MonsterFrameLine {
            frame: 45,
            next: "wrath_at_c07",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "wrath_at_c07",
        MonsterFrameLine {
            frame: 46,
            next: "wrath_at_c08",
            operations: &[MonsterOp::Action("WrathMissile(3)")],
        },
    ),
    (
        "wrath_at_c08",
        MonsterFrameLine {
            frame: 47,
            next: "wrath_at_c09",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "wrath_at_c09",
        MonsterFrameLine {
            frame: 48,
            next: "wrath_at_c10",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "wrath_at_c10",
        MonsterFrameLine {
            frame: 49,
            next: "wrath_at_c11",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "wrath_at_c11",
        MonsterFrameLine {
            frame: 50,
            next: "wrath_at_c12",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "wrath_at_c12",
        MonsterFrameLine {
            frame: 51,
            next: "wrath_at_c13",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "wrath_at_c13",
        MonsterFrameLine {
            frame: 52,
            next: "wrath_at_c14",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "wrath_at_c14",
        MonsterFrameLine {
            frame: 53,
            next: "wrath_at_c15",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "wrath_at_c15",
        MonsterFrameLine {
            frame: 54,
            next: "wrath_run01",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 12,
            }],
        },
    ),
    (
        "wrath_pn_a01",
        MonsterFrameLine {
            frame: 55,
            next: "wrath_pn_a02",
            operations: &[],
        },
    ),
    (
        "wrath_pn_a02",
        MonsterFrameLine {
            frame: 56,
            next: "wrath_pn_a03",
            operations: &[],
        },
    ),
    (
        "wrath_pn_a03",
        MonsterFrameLine {
            frame: 57,
            next: "wrath_pn_a04",
            operations: &[],
        },
    ),
    (
        "wrath_pn_a04",
        MonsterFrameLine {
            frame: 58,
            next: "wrath_pn_a05",
            operations: &[],
        },
    ),
    (
        "wrath_pn_a05",
        MonsterFrameLine {
            frame: 59,
            next: "wrath_pn_a06",
            operations: &[],
        },
    ),
    (
        "wrath_pn_a06",
        MonsterFrameLine {
            frame: 60,
            next: "wrath_run01",
            operations: &[],
        },
    ),
    (
        "wrath_pn_b01",
        MonsterFrameLine {
            frame: 61,
            next: "wrath_pn_b02",
            operations: &[],
        },
    ),
    (
        "wrath_pn_b02",
        MonsterFrameLine {
            frame: 62,
            next: "wrath_pn_b03",
            operations: &[],
        },
    ),
    (
        "wrath_pn_b03",
        MonsterFrameLine {
            frame: 63,
            next: "wrath_pn_b04",
            operations: &[],
        },
    ),
    (
        "wrath_pn_b04",
        MonsterFrameLine {
            frame: 64,
            next: "wrath_pn_b05",
            operations: &[],
        },
    ),
    (
        "wrath_pn_b05",
        MonsterFrameLine {
            frame: 65,
            next: "wrath_pn_b06",
            operations: &[],
        },
    ),
    (
        "wrath_pn_b06",
        MonsterFrameLine {
            frame: 66,
            next: "wrath_pn_b07",
            operations: &[],
        },
    ),
    (
        "wrath_pn_b07",
        MonsterFrameLine {
            frame: 67,
            next: "wrath_pn_b08",
            operations: &[],
        },
    ),
    (
        "wrath_pn_b08",
        MonsterFrameLine {
            frame: 68,
            next: "wrath_pn_b09",
            operations: &[],
        },
    ),
    (
        "wrath_pn_b09",
        MonsterFrameLine {
            frame: 69,
            next: "wrath_pn_b10",
            operations: &[],
        },
    ),
    (
        "wrath_pn_b10",
        MonsterFrameLine {
            frame: 70,
            next: "wrath_pn_b11",
            operations: &[],
        },
    ),
    (
        "wrath_pn_b11",
        MonsterFrameLine {
            frame: 71,
            next: "wrath_run01",
            operations: &[],
        },
    ),
    (
        "wrath_die02",
        MonsterFrameLine {
            frame: 73,
            next: "wrath_die03",
            operations: &[MonsterOp::Sound {
                path: "wrath/wdthc.wav",
                channel: "voice",
                attenuation: 1,
                comparison: "less",
                chance: -1.0,
            }],
        },
    ),
    (
        "wrath_die03",
        MonsterFrameLine {
            frame: 74,
            next: "wrath_die04",
            operations: &[],
        },
    ),
    (
        "wrath_die04",
        MonsterFrameLine {
            frame: 75,
            next: "wrath_die05",
            operations: &[],
        },
    ),
    (
        "wrath_die05",
        MonsterFrameLine {
            frame: 76,
            next: "wrath_die07",
            operations: &[],
        },
    ),
    (
        "wrath_die07",
        MonsterFrameLine {
            frame: 78,
            next: "wrath_die09",
            operations: &[],
        },
    ),
    (
        "wrath_die09",
        MonsterFrameLine {
            frame: 80,
            next: "wrath_die11",
            operations: &[],
        },
    ),
    (
        "wrath_die11",
        MonsterFrameLine {
            frame: 82,
            next: "wrath_die13",
            operations: &[],
        },
    ),
    (
        "wrath_die13",
        MonsterFrameLine {
            frame: 84,
            next: "wrath_die15",
            operations: &[],
        },
    ),
    (
        "wrath_die15",
        MonsterFrameLine {
            frame: 86,
            next: "wrath_die15",
            operations: &[MonsterOp::Action("wrath:wrath_die15")],
        },
    ),
];

/// All missionpack frame tables by stem (file name without `.ts`).
pub const MISSIONPACK_FRAME_TABLES: &[(&str, &[(&str, MonsterFrameLine)])] = &[
    ("dragon", DRAGON_FRAMES),
    ("eel", EEL_FRAMES),
    ("grunt", GRUNT_FRAMES),
    ("hiparma", HIPARMA_FRAMES),
    ("hipdecoy", HIPDECOY_FRAMES),
    ("hipgrem", HIPGREM_FRAMES),
    ("hipscrge", HIPSCRGE_FRAMES),
    ("invis_sw", INVIS_SW_FRAMES),
    ("lavaman", LAVAMAN_FRAMES),
    ("morph", MORPH_FRAMES),
    ("mummy", MUMMY_FRAMES),
    ("rottweiler", ROTTWEILER_FRAMES),
    ("s_wrath", S_WRATH_FRAMES),
    ("wrath", WRATH_FRAMES),
];

/// Total missionpack frames across all tables.
pub const MISSIONPACK_FRAME_COUNT: usize = 1450;

/// Looks up a frame in one table by stem.
pub fn missionpack_frame(table: &str, name: &str) -> Option<&'static MonsterFrameLine> {
    MISSIONPACK_FRAME_TABLES
        .iter()
        .find(|(stem, _)| *stem == table)
        .and_then(|(_, frames)| {
            frames
                .iter()
                .find(|(n, _)| *n == name)
                .map(|(_, line)| line)
        })
}

#[cfg(test)]
mod missionpack_frames_tests {
    use super::*;

    #[test]
    fn tables_present() {
        assert_eq!(MISSIONPACK_FRAME_TABLES.len(), 14);
        assert_eq!(MISSIONPACK_FRAME_COUNT, 1450);
    }

    #[test]
    fn lookups() {
        let stand = missionpack_frame("grunt", "army_stand1").unwrap();
        assert_eq!(stand.frame, 0);
        assert_eq!(stand.next, "army_stand2");
        assert_eq!(
            stand.operations,
            [MonsterOp::Ai {
                mode: "stand",
                distance: 0
            }]
        );
        let walk = missionpack_frame("grunt", "army_walk1").unwrap();
        assert_eq!(walk.frame, 90);
        assert_eq!(walk.operations.len(), 2);
        let decoy = missionpack_frame("hipdecoy", "decoy_stand1").unwrap();
        assert_eq!(decoy.frame, 17);
        assert!(missionpack_frame("grunt", "nope").is_none());
        assert!(missionpack_frame("nope", "army_stand1").is_none());
    }

    #[test]
    fn names_unique_within_each_table() {
        for (_, frames) in MISSIONPACK_FRAME_TABLES {
            let mut names: Vec<&str> = frames.iter().map(|(name, _)| *name).collect();
            names.sort_unstable();
            names.dedup();
            assert_eq!(names.len(), frames.len());
            for (_, line) in *frames {
                assert!(line.frame >= 0 || line.frame < 0);
                assert!(!line.next.is_empty());
            }
        }
    }

    #[test]
    fn op_kind_totals() {
        // Oracle counts from the TS sources (grep kind counts):
        // ai 556, sound 26, action 575, solid 7.
        let mut ai = 0;
        let mut sound = 0;
        let mut action = 0;
        let mut solid = 0;
        for (_, frames) in MISSIONPACK_FRAME_TABLES {
            for (_, line) in *frames {
                for op in line.operations {
                    match op {
                        MonsterOp::Ai { .. } => ai += 1,
                        MonsterOp::Sound { .. } => sound += 1,
                        MonsterOp::Action(_) => action += 1,
                        MonsterOp::Solid => solid += 1,
                        _ => {}
                    }
                }
            }
        }
        assert_eq!(ai, 556);
        assert_eq!(sound, 26);
        assert_eq!(action, 575);
        assert_eq!(solid, 7);
    }
}
