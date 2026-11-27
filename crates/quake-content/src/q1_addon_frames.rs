// SPDX-License-Identifier: GPL-2.0-or-later
//! NEEDS-LIB-REGISTRATION: add `pub mod q1_addon_frames;` to lib.rs (orchestrator step).
//! Q1 addon monster frame tables generated from the TS generated tables
//! (`monsters/bosses/frames/*`, `monsters/heavy/tables/*`); do not edit by hand.
//! Regenerate with `python3 /tmp/gen_frames.py` (TS arrays are the source).

use crate::q1_monster_frames::{MonsterFrameLine, MonsterOp};

/// Generated frames from `src/content/q1/addons/monsters/bosses/frames/ghost.ts`
pub const GHOST_FRAMES: &[(&str, MonsterFrameLine)] = &[
    (
        "ghost_stand1",
        MonsterFrameLine {
            frame: 12,
            next: "ghost_stand2",
            operations: &[MonsterOp::Action("ghost:ghost_stand1")],
        },
    ),
    (
        "ghost_stand2",
        MonsterFrameLine {
            frame: 13,
            next: "ghost_stand3",
            operations: &[],
        },
    ),
    (
        "ghost_stand3",
        MonsterFrameLine {
            frame: 14,
            next: "ghost_stand4",
            operations: &[],
        },
    ),
    (
        "ghost_stand4",
        MonsterFrameLine {
            frame: 15,
            next: "ghost_stand5",
            operations: &[],
        },
    ),
    (
        "ghost_stand5",
        MonsterFrameLine {
            frame: 16,
            next: "ghost_stand1",
            operations: &[MonsterOp::Action("ghost:ghost_stand5")],
        },
    ),
    (
        "ghost_run1",
        MonsterFrameLine {
            frame: 6,
            next: "ghost_run2",
            operations: &[MonsterOp::Action("ghost:ghost_run1")],
        },
    ),
    (
        "ghost_run2",
        MonsterFrameLine {
            frame: 7,
            next: "ghost_run3",
            operations: &[],
        },
    ),
    (
        "ghost_run3",
        MonsterFrameLine {
            frame: 8,
            next: "ghost_run4",
            operations: &[],
        },
    ),
    (
        "ghost_run4",
        MonsterFrameLine {
            frame: 9,
            next: "ghost_run5",
            operations: &[],
        },
    ),
    (
        "ghost_run5",
        MonsterFrameLine {
            frame: 10,
            next: "ghost_run6",
            operations: &[],
        },
    ),
    (
        "ghost_run6",
        MonsterFrameLine {
            frame: 11,
            next: "ghost_stand1",
            operations: &[MonsterOp::Action("ghost:ghost_run6")],
        },
    ),
    (
        "ghost_diea1",
        MonsterFrameLine {
            frame: 50,
            next: "ghost_diea2",
            operations: &[MonsterOp::Action("ghost:ghost_diea1")],
        },
    ),
    (
        "ghost_diea2",
        MonsterFrameLine {
            frame: 51,
            next: "ghost_diea3",
            operations: &[],
        },
    ),
    (
        "ghost_diea3",
        MonsterFrameLine {
            frame: 52,
            next: "ghost_diea4",
            operations: &[],
        },
    ),
    (
        "ghost_diea4",
        MonsterFrameLine {
            frame: 53,
            next: "ghost_diea5",
            operations: &[],
        },
    ),
    (
        "ghost_diea5",
        MonsterFrameLine {
            frame: 54,
            next: "ghost_diea6",
            operations: &[],
        },
    ),
    (
        "ghost_diea6",
        MonsterFrameLine {
            frame: 55,
            next: "ghost_diea7",
            operations: &[],
        },
    ),
    (
        "ghost_diea7",
        MonsterFrameLine {
            frame: 56,
            next: "ghost_diea8",
            operations: &[],
        },
    ),
    (
        "ghost_diea8",
        MonsterFrameLine {
            frame: 57,
            next: "ghost_diea9",
            operations: &[],
        },
    ),
    (
        "ghost_diea9",
        MonsterFrameLine {
            frame: 58,
            next: "ghost_diea10",
            operations: &[],
        },
    ),
    (
        "ghost_diea10",
        MonsterFrameLine {
            frame: 59,
            next: "ghost_diea11",
            operations: &[],
        },
    ),
    (
        "ghost_diea11",
        MonsterFrameLine {
            frame: 60,
            next: "ghost_diea11",
            operations: &[MonsterOp::Action("ghost:ghost_diea11")],
        },
    ),
    (
        "ghost_dieb1",
        MonsterFrameLine {
            frame: 61,
            next: "ghost_dieb2",
            operations: &[MonsterOp::Action("ghost:ghost_diea1")],
        },
    ),
    (
        "ghost_dieb2",
        MonsterFrameLine {
            frame: 62,
            next: "ghost_dieb3",
            operations: &[],
        },
    ),
    (
        "ghost_dieb3",
        MonsterFrameLine {
            frame: 63,
            next: "ghost_dieb4",
            operations: &[],
        },
    ),
    (
        "ghost_dieb4",
        MonsterFrameLine {
            frame: 64,
            next: "ghost_dieb5",
            operations: &[],
        },
    ),
    (
        "ghost_dieb5",
        MonsterFrameLine {
            frame: 65,
            next: "ghost_dieb6",
            operations: &[],
        },
    ),
    (
        "ghost_dieb6",
        MonsterFrameLine {
            frame: 66,
            next: "ghost_dieb7",
            operations: &[],
        },
    ),
    (
        "ghost_dieb7",
        MonsterFrameLine {
            frame: 67,
            next: "ghost_dieb8",
            operations: &[],
        },
    ),
    (
        "ghost_dieb8",
        MonsterFrameLine {
            frame: 68,
            next: "ghost_dieb9",
            operations: &[],
        },
    ),
    (
        "ghost_dieb9",
        MonsterFrameLine {
            frame: 69,
            next: "ghost_dieb9",
            operations: &[MonsterOp::Action("ghost:ghost_diea11")],
        },
    ),
    (
        "ghost_diec1",
        MonsterFrameLine {
            frame: 70,
            next: "ghost_diec2",
            operations: &[MonsterOp::Action("ghost:ghost_diea1")],
        },
    ),
    (
        "ghost_diec2",
        MonsterFrameLine {
            frame: 71,
            next: "ghost_diec3",
            operations: &[],
        },
    ),
    (
        "ghost_diec3",
        MonsterFrameLine {
            frame: 72,
            next: "ghost_diec4",
            operations: &[],
        },
    ),
    (
        "ghost_diec4",
        MonsterFrameLine {
            frame: 73,
            next: "ghost_diec5",
            operations: &[],
        },
    ),
    (
        "ghost_diec5",
        MonsterFrameLine {
            frame: 74,
            next: "ghost_diec6",
            operations: &[],
        },
    ),
    (
        "ghost_diec6",
        MonsterFrameLine {
            frame: 75,
            next: "ghost_diec7",
            operations: &[],
        },
    ),
    (
        "ghost_diec7",
        MonsterFrameLine {
            frame: 76,
            next: "ghost_diec8",
            operations: &[],
        },
    ),
    (
        "ghost_diec8",
        MonsterFrameLine {
            frame: 77,
            next: "ghost_diec9",
            operations: &[],
        },
    ),
    (
        "ghost_diec9",
        MonsterFrameLine {
            frame: 78,
            next: "ghost_diec10",
            operations: &[],
        },
    ),
    (
        "ghost_diec10",
        MonsterFrameLine {
            frame: 79,
            next: "ghost_diec11",
            operations: &[],
        },
    ),
    (
        "ghost_diec11",
        MonsterFrameLine {
            frame: 80,
            next: "ghost_diec12",
            operations: &[],
        },
    ),
    (
        "ghost_diec12",
        MonsterFrameLine {
            frame: 81,
            next: "ghost_diec13",
            operations: &[],
        },
    ),
    (
        "ghost_diec13",
        MonsterFrameLine {
            frame: 82,
            next: "ghost_diec14",
            operations: &[],
        },
    ),
    (
        "ghost_diec14",
        MonsterFrameLine {
            frame: 83,
            next: "ghost_diec15",
            operations: &[],
        },
    ),
    (
        "ghost_diec15",
        MonsterFrameLine {
            frame: 84,
            next: "ghost_diec15",
            operations: &[MonsterOp::Action("ghost:ghost_diea11")],
        },
    ),
    (
        "ghost_died1",
        MonsterFrameLine {
            frame: 85,
            next: "ghost_died2",
            operations: &[MonsterOp::Action("ghost:ghost_diea1")],
        },
    ),
    (
        "ghost_died2",
        MonsterFrameLine {
            frame: 86,
            next: "ghost_died3",
            operations: &[],
        },
    ),
    (
        "ghost_died3",
        MonsterFrameLine {
            frame: 87,
            next: "ghost_died4",
            operations: &[],
        },
    ),
    (
        "ghost_died4",
        MonsterFrameLine {
            frame: 88,
            next: "ghost_died5",
            operations: &[],
        },
    ),
    (
        "ghost_died5",
        MonsterFrameLine {
            frame: 89,
            next: "ghost_died6",
            operations: &[],
        },
    ),
    (
        "ghost_died6",
        MonsterFrameLine {
            frame: 90,
            next: "ghost_died7",
            operations: &[],
        },
    ),
    (
        "ghost_died7",
        MonsterFrameLine {
            frame: 91,
            next: "ghost_died8",
            operations: &[],
        },
    ),
    (
        "ghost_died8",
        MonsterFrameLine {
            frame: 92,
            next: "ghost_died9",
            operations: &[],
        },
    ),
    (
        "ghost_died9",
        MonsterFrameLine {
            frame: 93,
            next: "ghost_died9",
            operations: &[MonsterOp::Action("ghost:ghost_diea11")],
        },
    ),
    (
        "ghost_diee1",
        MonsterFrameLine {
            frame: 94,
            next: "ghost_diee2",
            operations: &[MonsterOp::Action("ghost:ghost_diea1")],
        },
    ),
    (
        "ghost_diee2",
        MonsterFrameLine {
            frame: 95,
            next: "ghost_diee3",
            operations: &[],
        },
    ),
    (
        "ghost_diee3",
        MonsterFrameLine {
            frame: 96,
            next: "ghost_diee4",
            operations: &[],
        },
    ),
    (
        "ghost_diee4",
        MonsterFrameLine {
            frame: 97,
            next: "ghost_diee5",
            operations: &[],
        },
    ),
    (
        "ghost_diee5",
        MonsterFrameLine {
            frame: 98,
            next: "ghost_diee6",
            operations: &[],
        },
    ),
    (
        "ghost_diee6",
        MonsterFrameLine {
            frame: 99,
            next: "ghost_diee7",
            operations: &[],
        },
    ),
    (
        "ghost_diee7",
        MonsterFrameLine {
            frame: 100,
            next: "ghost_diee8",
            operations: &[],
        },
    ),
    (
        "ghost_diee8",
        MonsterFrameLine {
            frame: 101,
            next: "ghost_diee9",
            operations: &[],
        },
    ),
    (
        "ghost_diee9",
        MonsterFrameLine {
            frame: 93,
            next: "ghost_diee9",
            operations: &[MonsterOp::Action("ghost:ghost_diea11")],
        },
    ),
];

/// Lookup a frame by name in `GHOST_FRAMES`.
pub fn ghost_frame(name: &str) -> Option<&'static MonsterFrameLine> {
    GHOST_FRAMES
        .iter()
        .find(|(entry, _)| entry == &name)
        .map(|(_, line)| line)
}

/// Generated frames from `src/content/q1/addons/monsters/bosses/frames/orb.ts`
pub const ORB_FRAMES: &[(&str, MonsterFrameLine)] = &[
    (
        "orb_stand1",
        MonsterFrameLine {
            frame: 0,
            next: "orb_stand1",
            operations: &[MonsterOp::Action("orb:orb_stand1")],
        },
    ),
    (
        "orb_walk1",
        MonsterFrameLine {
            frame: 0,
            next: "orb_walk1",
            operations: &[MonsterOp::Action("orb:orb_walk1")],
        },
    ),
    (
        "orb_side1",
        MonsterFrameLine {
            frame: 0,
            next: "orb_side1",
            operations: &[MonsterOp::Action("orb:orb_side1")],
        },
    ),
    (
        "orb_run1",
        MonsterFrameLine {
            frame: 0,
            next: "orb_run1",
            operations: &[MonsterOp::Action("orb:orb_run1")],
        },
    ),
    (
        "orb_fast1",
        MonsterFrameLine {
            frame: 0,
            next: "orb_fast2",
            operations: &[MonsterOp::Action("orb:orb_fast1")],
        },
    ),
    (
        "orb_fast2",
        MonsterFrameLine {
            frame: 1,
            next: "orb_fast3",
            operations: &[],
        },
    ),
    (
        "orb_fast3",
        MonsterFrameLine {
            frame: 2,
            next: "orb_fast4",
            operations: &[MonsterOp::Action("orb:orb_fast3")],
        },
    ),
    (
        "orb_fast4",
        MonsterFrameLine {
            frame: 0,
            next: "orb_fast5",
            operations: &[MonsterOp::Action("orb:orb_fast4")],
        },
    ),
    (
        "orb_fast5",
        MonsterFrameLine {
            frame: 2,
            next: "orb_run1",
            operations: &[MonsterOp::Action("orb:orb_fast5")],
        },
    ),
    (
        "orb_pain1",
        MonsterFrameLine {
            frame: 2,
            next: "orb_pain2",
            operations: &[MonsterOp::Action("orb:orb_pain1")],
        },
    ),
    (
        "orb_pain2",
        MonsterFrameLine {
            frame: 2,
            next: "orb_pain3",
            operations: &[MonsterOp::Action("orb:orb_pain2")],
        },
    ),
    (
        "orb_pain3",
        MonsterFrameLine {
            frame: 2,
            next: "orb_pain4",
            operations: &[],
        },
    ),
    (
        "orb_pain4",
        MonsterFrameLine {
            frame: 0,
            next: "orb_run1",
            operations: &[],
        },
    ),
    (
        "orb_death1",
        MonsterFrameLine {
            frame: 1,
            next: "orb_death2",
            operations: &[MonsterOp::Action("orb:orb_death1")],
        },
    ),
    (
        "orb_death2",
        MonsterFrameLine {
            frame: 2,
            next: "orb_death3",
            operations: &[],
        },
    ),
    (
        "orb_death3",
        MonsterFrameLine {
            frame: 2,
            next: "orb_death4",
            operations: &[MonsterOp::Action("orb:orb_death3")],
        },
    ),
    (
        "orb_death4",
        MonsterFrameLine {
            frame: 2,
            next: "orb_death4",
            operations: &[MonsterOp::Action("orb:orb_death4")],
        },
    ),
];

/// Lookup a frame by name in `ORB_FRAMES`.
pub fn orb_frame(name: &str) -> Option<&'static MonsterFrameLine> {
    ORB_FRAMES
        .iter()
        .find(|(entry, _)| entry == &name)
        .map(|(_, line)| line)
}

/// Generated frames from `src/content/q1/addons/monsters/bosses/frames/szombie.ts`
pub const SZOMBIE_FRAMES: &[(&str, MonsterFrameLine)] = &[
    (
        "szombie_stand1",
        MonsterFrameLine {
            frame: 0,
            next: "szombie_stand2",
            operations: &[MonsterOp::Action("szombie:szombie_stand1")],
        },
    ),
    (
        "szombie_stand2",
        MonsterFrameLine {
            frame: 1,
            next: "szombie_stand3",
            operations: &[MonsterOp::Action("szombie:szombie_stand1")],
        },
    ),
    (
        "szombie_stand3",
        MonsterFrameLine {
            frame: 2,
            next: "szombie_stand4",
            operations: &[MonsterOp::Action("szombie:szombie_stand1")],
        },
    ),
    (
        "szombie_stand4",
        MonsterFrameLine {
            frame: 3,
            next: "szombie_stand5",
            operations: &[MonsterOp::Action("szombie:szombie_stand1")],
        },
    ),
    (
        "szombie_stand5",
        MonsterFrameLine {
            frame: 4,
            next: "szombie_stand6",
            operations: &[MonsterOp::Action("szombie:szombie_stand1")],
        },
    ),
    (
        "szombie_stand6",
        MonsterFrameLine {
            frame: 5,
            next: "szombie_stand7",
            operations: &[MonsterOp::Action("szombie:szombie_stand1")],
        },
    ),
    (
        "szombie_stand7",
        MonsterFrameLine {
            frame: 6,
            next: "szombie_stand8",
            operations: &[MonsterOp::Action("szombie:szombie_stand1")],
        },
    ),
    (
        "szombie_stand8",
        MonsterFrameLine {
            frame: 7,
            next: "szombie_stand9",
            operations: &[MonsterOp::Action("szombie:szombie_stand1")],
        },
    ),
    (
        "szombie_stand9",
        MonsterFrameLine {
            frame: 8,
            next: "szombie_stand10",
            operations: &[MonsterOp::Action("szombie:szombie_stand1")],
        },
    ),
    (
        "szombie_stand10",
        MonsterFrameLine {
            frame: 9,
            next: "szombie_stand11",
            operations: &[MonsterOp::Action("szombie:szombie_stand1")],
        },
    ),
    (
        "szombie_stand11",
        MonsterFrameLine {
            frame: 10,
            next: "szombie_stand12",
            operations: &[MonsterOp::Action("szombie:szombie_stand1")],
        },
    ),
    (
        "szombie_stand12",
        MonsterFrameLine {
            frame: 11,
            next: "szombie_stand13",
            operations: &[MonsterOp::Action("szombie:szombie_stand1")],
        },
    ),
    (
        "szombie_stand13",
        MonsterFrameLine {
            frame: 12,
            next: "szombie_stand14",
            operations: &[MonsterOp::Action("szombie:szombie_stand1")],
        },
    ),
    (
        "szombie_stand14",
        MonsterFrameLine {
            frame: 13,
            next: "szombie_stand15",
            operations: &[MonsterOp::Action("szombie:szombie_stand1")],
        },
    ),
    (
        "szombie_stand15",
        MonsterFrameLine {
            frame: 14,
            next: "szombie_stand1",
            operations: &[MonsterOp::Action("szombie:szombie_stand1")],
        },
    ),
    (
        "szombie_hang1",
        MonsterFrameLine {
            frame: 162,
            next: "szombie_hang1",
            operations: &[],
        },
    ),
    (
        "szombie_walk1",
        MonsterFrameLine {
            frame: 15,
            next: "szombie_walk2",
            operations: &[MonsterOp::Action("szombie:szombie_walk1")],
        },
    ),
    (
        "szombie_walk2",
        MonsterFrameLine {
            frame: 16,
            next: "szombie_walk3",
            operations: &[MonsterOp::Action("szombie:szombie_walk2")],
        },
    ),
    (
        "szombie_walk3",
        MonsterFrameLine {
            frame: 17,
            next: "szombie_walk4",
            operations: &[MonsterOp::Action("szombie:szombie_walk3")],
        },
    ),
    (
        "szombie_walk4",
        MonsterFrameLine {
            frame: 18,
            next: "szombie_walk5",
            operations: &[MonsterOp::Action("szombie:szombie_walk2")],
        },
    ),
    (
        "szombie_walk5",
        MonsterFrameLine {
            frame: 19,
            next: "szombie_walk6",
            operations: &[MonsterOp::Action("szombie:szombie_walk5")],
        },
    ),
    (
        "szombie_walk6",
        MonsterFrameLine {
            frame: 20,
            next: "szombie_walk7",
            operations: &[MonsterOp::Action("szombie:szombie_walk1")],
        },
    ),
    (
        "szombie_walk7",
        MonsterFrameLine {
            frame: 21,
            next: "szombie_walk8",
            operations: &[MonsterOp::Action("szombie:szombie_walk1")],
        },
    ),
    (
        "szombie_walk8",
        MonsterFrameLine {
            frame: 22,
            next: "szombie_walk9",
            operations: &[MonsterOp::Action("szombie:szombie_walk1")],
        },
    ),
    (
        "szombie_walk9",
        MonsterFrameLine {
            frame: 23,
            next: "szombie_walk10",
            operations: &[MonsterOp::Action("szombie:szombie_walk1")],
        },
    ),
    (
        "szombie_walk10",
        MonsterFrameLine {
            frame: 24,
            next: "szombie_walk11",
            operations: &[MonsterOp::Action("szombie:szombie_walk1")],
        },
    ),
    (
        "szombie_walk11",
        MonsterFrameLine {
            frame: 25,
            next: "szombie_walk12",
            operations: &[MonsterOp::Action("szombie:szombie_walk2")],
        },
    ),
    (
        "szombie_walk12",
        MonsterFrameLine {
            frame: 26,
            next: "szombie_walk13",
            operations: &[MonsterOp::Action("szombie:szombie_walk2")],
        },
    ),
    (
        "szombie_walk13",
        MonsterFrameLine {
            frame: 27,
            next: "szombie_walk14",
            operations: &[MonsterOp::Action("szombie:szombie_walk5")],
        },
    ),
    (
        "szombie_walk14",
        MonsterFrameLine {
            frame: 28,
            next: "szombie_walk15",
            operations: &[MonsterOp::Action("szombie:szombie_walk1")],
        },
    ),
    (
        "szombie_walk15",
        MonsterFrameLine {
            frame: 29,
            next: "szombie_walk16",
            operations: &[MonsterOp::Action("szombie:szombie_walk1")],
        },
    ),
    (
        "szombie_walk16",
        MonsterFrameLine {
            frame: 30,
            next: "szombie_walk17",
            operations: &[MonsterOp::Action("szombie:szombie_walk1")],
        },
    ),
    (
        "szombie_walk17",
        MonsterFrameLine {
            frame: 31,
            next: "szombie_walk18",
            operations: &[MonsterOp::Action("szombie:szombie_walk1")],
        },
    ),
    (
        "szombie_walk18",
        MonsterFrameLine {
            frame: 32,
            next: "szombie_walk19",
            operations: &[MonsterOp::Action("szombie:szombie_walk1")],
        },
    ),
    (
        "szombie_walk19",
        MonsterFrameLine {
            frame: 33,
            next: "szombie_walk1",
            operations: &[MonsterOp::Action("szombie:szombie_walk19")],
        },
    ),
    (
        "szombie_run1",
        MonsterFrameLine {
            frame: 34,
            next: "szombie_run2",
            operations: &[MonsterOp::Action("szombie:szombie_run1")],
        },
    ),
    (
        "szombie_run2",
        MonsterFrameLine {
            frame: 35,
            next: "szombie_run3",
            operations: &[MonsterOp::Action("szombie:szombie_run2")],
        },
    ),
    (
        "szombie_run3",
        MonsterFrameLine {
            frame: 36,
            next: "szombie_run4",
            operations: &[MonsterOp::Action("szombie:szombie_run3")],
        },
    ),
    (
        "szombie_run4",
        MonsterFrameLine {
            frame: 37,
            next: "szombie_run5",
            operations: &[MonsterOp::Action("szombie:szombie_run2")],
        },
    ),
    (
        "szombie_run5",
        MonsterFrameLine {
            frame: 38,
            next: "szombie_run6",
            operations: &[MonsterOp::Action("szombie:szombie_run5")],
        },
    ),
    (
        "szombie_run6",
        MonsterFrameLine {
            frame: 39,
            next: "szombie_run7",
            operations: &[MonsterOp::Action("szombie:szombie_run6")],
        },
    ),
    (
        "szombie_run7",
        MonsterFrameLine {
            frame: 40,
            next: "szombie_run8",
            operations: &[MonsterOp::Action("szombie:szombie_run7")],
        },
    ),
    (
        "szombie_run8",
        MonsterFrameLine {
            frame: 41,
            next: "szombie_run9",
            operations: &[MonsterOp::Action("szombie:szombie_run7")],
        },
    ),
    (
        "szombie_run9",
        MonsterFrameLine {
            frame: 42,
            next: "szombie_run10",
            operations: &[MonsterOp::Action("szombie:szombie_run5")],
        },
    ),
    (
        "szombie_run10",
        MonsterFrameLine {
            frame: 43,
            next: "szombie_run11",
            operations: &[MonsterOp::Action("szombie:szombie_run3")],
        },
    ),
    (
        "szombie_run11",
        MonsterFrameLine {
            frame: 44,
            next: "szombie_run12",
            operations: &[MonsterOp::Action("szombie:szombie_run3")],
        },
    ),
    (
        "szombie_run12",
        MonsterFrameLine {
            frame: 45,
            next: "szombie_run13",
            operations: &[MonsterOp::Action("szombie:szombie_run3")],
        },
    ),
    (
        "szombie_run13",
        MonsterFrameLine {
            frame: 46,
            next: "szombie_run14",
            operations: &[MonsterOp::Action("szombie:szombie_run5")],
        },
    ),
    (
        "szombie_run14",
        MonsterFrameLine {
            frame: 47,
            next: "szombie_run15",
            operations: &[MonsterOp::Action("szombie:szombie_run7")],
        },
    ),
    (
        "szombie_run15",
        MonsterFrameLine {
            frame: 48,
            next: "szombie_run16",
            operations: &[MonsterOp::Action("szombie:szombie_run15")],
        },
    ),
    (
        "szombie_run16",
        MonsterFrameLine {
            frame: 49,
            next: "szombie_run17",
            operations: &[MonsterOp::Action("szombie:szombie_run16")],
        },
    ),
    (
        "szombie_run17",
        MonsterFrameLine {
            frame: 50,
            next: "szombie_run18",
            operations: &[MonsterOp::Action("szombie:szombie_run6")],
        },
    ),
    (
        "szombie_run18",
        MonsterFrameLine {
            frame: 51,
            next: "szombie_run1",
            operations: &[MonsterOp::Action("szombie:szombie_run18")],
        },
    ),
    (
        "szombie_atta1",
        MonsterFrameLine {
            frame: 52,
            next: "szombie_atta2",
            operations: &[MonsterOp::Action("szombie:szombie_atta1")],
        },
    ),
    (
        "szombie_atta2",
        MonsterFrameLine {
            frame: 53,
            next: "szombie_atta3",
            operations: &[MonsterOp::Action("szombie:szombie_atta1")],
        },
    ),
    (
        "szombie_atta3",
        MonsterFrameLine {
            frame: 54,
            next: "szombie_atta4",
            operations: &[MonsterOp::Action("szombie:szombie_atta1")],
        },
    ),
    (
        "szombie_atta4",
        MonsterFrameLine {
            frame: 55,
            next: "szombie_atta5",
            operations: &[MonsterOp::Action("szombie:szombie_atta1")],
        },
    ),
    (
        "szombie_atta5",
        MonsterFrameLine {
            frame: 56,
            next: "szombie_atta6",
            operations: &[MonsterOp::Action("szombie:szombie_atta1")],
        },
    ),
    (
        "szombie_atta6",
        MonsterFrameLine {
            frame: 57,
            next: "szombie_atta7",
            operations: &[MonsterOp::Action("szombie:szombie_atta1")],
        },
    ),
    (
        "szombie_atta7",
        MonsterFrameLine {
            frame: 58,
            next: "szombie_atta8",
            operations: &[MonsterOp::Action("szombie:szombie_atta1")],
        },
    ),
    (
        "szombie_atta8",
        MonsterFrameLine {
            frame: 59,
            next: "szombie_atta9",
            operations: &[MonsterOp::Action("szombie:szombie_atta1")],
        },
    ),
    (
        "szombie_atta9",
        MonsterFrameLine {
            frame: 60,
            next: "szombie_atta10",
            operations: &[MonsterOp::Action("szombie:szombie_atta1")],
        },
    ),
    (
        "szombie_atta10",
        MonsterFrameLine {
            frame: 61,
            next: "szombie_atta11",
            operations: &[MonsterOp::Action("szombie:szombie_atta1")],
        },
    ),
    (
        "szombie_atta11",
        MonsterFrameLine {
            frame: 62,
            next: "szombie_atta12",
            operations: &[MonsterOp::Action("szombie:szombie_atta1")],
        },
    ),
    (
        "szombie_atta12",
        MonsterFrameLine {
            frame: 63,
            next: "szombie_atta13",
            operations: &[MonsterOp::Action("szombie:szombie_atta1")],
        },
    ),
    (
        "szombie_atta13",
        MonsterFrameLine {
            frame: 64,
            next: "szombie_run1",
            operations: &[MonsterOp::Action("szombie:szombie_atta13")],
        },
    ),
    (
        "szombie_attb1",
        MonsterFrameLine {
            frame: 65,
            next: "szombie_attb2",
            operations: &[MonsterOp::Action("szombie:szombie_atta1")],
        },
    ),
    (
        "szombie_attb2",
        MonsterFrameLine {
            frame: 66,
            next: "szombie_attb3",
            operations: &[MonsterOp::Action("szombie:szombie_atta1")],
        },
    ),
    (
        "szombie_attb3",
        MonsterFrameLine {
            frame: 67,
            next: "szombie_attb4",
            operations: &[MonsterOp::Action("szombie:szombie_atta1")],
        },
    ),
    (
        "szombie_attb4",
        MonsterFrameLine {
            frame: 68,
            next: "szombie_attb5",
            operations: &[MonsterOp::Action("szombie:szombie_atta1")],
        },
    ),
    (
        "szombie_attb5",
        MonsterFrameLine {
            frame: 69,
            next: "szombie_attb6",
            operations: &[MonsterOp::Action("szombie:szombie_atta1")],
        },
    ),
    (
        "szombie_attb6",
        MonsterFrameLine {
            frame: 70,
            next: "szombie_attb7",
            operations: &[MonsterOp::Action("szombie:szombie_atta1")],
        },
    ),
    (
        "szombie_attb7",
        MonsterFrameLine {
            frame: 71,
            next: "szombie_attb8",
            operations: &[MonsterOp::Action("szombie:szombie_atta1")],
        },
    ),
    (
        "szombie_attb8",
        MonsterFrameLine {
            frame: 72,
            next: "szombie_attb9",
            operations: &[MonsterOp::Action("szombie:szombie_atta1")],
        },
    ),
    (
        "szombie_attb9",
        MonsterFrameLine {
            frame: 73,
            next: "szombie_attb10",
            operations: &[MonsterOp::Action("szombie:szombie_atta1")],
        },
    ),
    (
        "szombie_attb10",
        MonsterFrameLine {
            frame: 74,
            next: "szombie_attb11",
            operations: &[MonsterOp::Action("szombie:szombie_atta1")],
        },
    ),
    (
        "szombie_attb11",
        MonsterFrameLine {
            frame: 75,
            next: "szombie_attb12",
            operations: &[MonsterOp::Action("szombie:szombie_atta1")],
        },
    ),
    (
        "szombie_attb12",
        MonsterFrameLine {
            frame: 76,
            next: "szombie_attb13",
            operations: &[MonsterOp::Action("szombie:szombie_atta1")],
        },
    ),
    (
        "szombie_attb13",
        MonsterFrameLine {
            frame: 77,
            next: "szombie_attb14",
            operations: &[MonsterOp::Action("szombie:szombie_atta1")],
        },
    ),
    (
        "szombie_attb14",
        MonsterFrameLine {
            frame: 77,
            next: "szombie_run1",
            operations: &[MonsterOp::Action("szombie:szombie_attb14")],
        },
    ),
    (
        "szombie_attc1",
        MonsterFrameLine {
            frame: 79,
            next: "szombie_attc2",
            operations: &[MonsterOp::Action("szombie:szombie_atta1")],
        },
    ),
    (
        "szombie_attc2",
        MonsterFrameLine {
            frame: 80,
            next: "szombie_attc3",
            operations: &[MonsterOp::Action("szombie:szombie_atta1")],
        },
    ),
    (
        "szombie_attc3",
        MonsterFrameLine {
            frame: 81,
            next: "szombie_attc4",
            operations: &[MonsterOp::Action("szombie:szombie_atta1")],
        },
    ),
    (
        "szombie_attc4",
        MonsterFrameLine {
            frame: 82,
            next: "szombie_attc5",
            operations: &[MonsterOp::Action("szombie:szombie_atta1")],
        },
    ),
    (
        "szombie_attc5",
        MonsterFrameLine {
            frame: 83,
            next: "szombie_attc6",
            operations: &[MonsterOp::Action("szombie:szombie_atta1")],
        },
    ),
    (
        "szombie_attc6",
        MonsterFrameLine {
            frame: 84,
            next: "szombie_attc7",
            operations: &[MonsterOp::Action("szombie:szombie_atta1")],
        },
    ),
    (
        "szombie_attc7",
        MonsterFrameLine {
            frame: 85,
            next: "szombie_attc8",
            operations: &[MonsterOp::Action("szombie:szombie_atta1")],
        },
    ),
    (
        "szombie_attc8",
        MonsterFrameLine {
            frame: 86,
            next: "szombie_attc9",
            operations: &[MonsterOp::Action("szombie:szombie_atta1")],
        },
    ),
    (
        "szombie_attc9",
        MonsterFrameLine {
            frame: 87,
            next: "szombie_attc10",
            operations: &[MonsterOp::Action("szombie:szombie_atta1")],
        },
    ),
    (
        "szombie_attc10",
        MonsterFrameLine {
            frame: 88,
            next: "szombie_attc11",
            operations: &[MonsterOp::Action("szombie:szombie_atta1")],
        },
    ),
    (
        "szombie_attc11",
        MonsterFrameLine {
            frame: 89,
            next: "szombie_attc12",
            operations: &[MonsterOp::Action("szombie:szombie_atta1")],
        },
    ),
    (
        "szombie_attc12",
        MonsterFrameLine {
            frame: 90,
            next: "szombie_run1",
            operations: &[MonsterOp::Action("szombie:szombie_attc12")],
        },
    ),
    (
        "szombie_paina1",
        MonsterFrameLine {
            frame: 91,
            next: "szombie_paina2",
            operations: &[MonsterOp::Action("szombie:szombie_paina1")],
        },
    ),
    (
        "szombie_paina2",
        MonsterFrameLine {
            frame: 92,
            next: "szombie_paina3",
            operations: &[MonsterOp::Action("szombie:szombie_paina2")],
        },
    ),
    (
        "szombie_paina3",
        MonsterFrameLine {
            frame: 93,
            next: "szombie_paina4",
            operations: &[MonsterOp::Action("szombie:szombie_paina3")],
        },
    ),
    (
        "szombie_paina4",
        MonsterFrameLine {
            frame: 94,
            next: "szombie_paina5",
            operations: &[MonsterOp::Action("szombie:szombie_paina4")],
        },
    ),
    (
        "szombie_paina5",
        MonsterFrameLine {
            frame: 95,
            next: "szombie_paina6",
            operations: &[MonsterOp::Action("szombie:szombie_paina5")],
        },
    ),
    (
        "szombie_paina6",
        MonsterFrameLine {
            frame: 96,
            next: "szombie_paina7",
            operations: &[MonsterOp::Action("szombie:szombie_paina4")],
        },
    ),
    (
        "szombie_paina7",
        MonsterFrameLine {
            frame: 97,
            next: "szombie_paina8",
            operations: &[],
        },
    ),
    (
        "szombie_paina8",
        MonsterFrameLine {
            frame: 98,
            next: "szombie_paina9",
            operations: &[],
        },
    ),
    (
        "szombie_paina9",
        MonsterFrameLine {
            frame: 99,
            next: "szombie_paina10",
            operations: &[],
        },
    ),
    (
        "szombie_paina10",
        MonsterFrameLine {
            frame: 100,
            next: "szombie_paina11",
            operations: &[],
        },
    ),
    (
        "szombie_paina11",
        MonsterFrameLine {
            frame: 101,
            next: "szombie_paina12",
            operations: &[],
        },
    ),
    (
        "szombie_paina12",
        MonsterFrameLine {
            frame: 102,
            next: "szombie_run1",
            operations: &[],
        },
    ),
    (
        "szombie_painb1",
        MonsterFrameLine {
            frame: 103,
            next: "szombie_painb2",
            operations: &[MonsterOp::Action("szombie:szombie_painb1")],
        },
    ),
    (
        "szombie_painb2",
        MonsterFrameLine {
            frame: 104,
            next: "szombie_painb3",
            operations: &[MonsterOp::Action("szombie:szombie_painb2")],
        },
    ),
    (
        "szombie_painb3",
        MonsterFrameLine {
            frame: 105,
            next: "szombie_painb4",
            operations: &[MonsterOp::Action("szombie:szombie_painb3")],
        },
    ),
    (
        "szombie_painb4",
        MonsterFrameLine {
            frame: 106,
            next: "szombie_painb5",
            operations: &[MonsterOp::Action("szombie:szombie_painb4")],
        },
    ),
    (
        "szombie_painb5",
        MonsterFrameLine {
            frame: 107,
            next: "szombie_painb6",
            operations: &[MonsterOp::Action("szombie:szombie_painb2")],
        },
    ),
    (
        "szombie_painb6",
        MonsterFrameLine {
            frame: 108,
            next: "szombie_painb7",
            operations: &[],
        },
    ),
    (
        "szombie_painb7",
        MonsterFrameLine {
            frame: 109,
            next: "szombie_painb8",
            operations: &[],
        },
    ),
    (
        "szombie_painb8",
        MonsterFrameLine {
            frame: 110,
            next: "szombie_painb9",
            operations: &[],
        },
    ),
    (
        "szombie_painb9",
        MonsterFrameLine {
            frame: 111,
            next: "szombie_painb10",
            operations: &[MonsterOp::Action("szombie:szombie_painb9")],
        },
    ),
    (
        "szombie_painb10",
        MonsterFrameLine {
            frame: 112,
            next: "szombie_painb11",
            operations: &[],
        },
    ),
    (
        "szombie_painb11",
        MonsterFrameLine {
            frame: 113,
            next: "szombie_painb12",
            operations: &[],
        },
    ),
    (
        "szombie_painb12",
        MonsterFrameLine {
            frame: 114,
            next: "szombie_painb13",
            operations: &[],
        },
    ),
    (
        "szombie_painb13",
        MonsterFrameLine {
            frame: 115,
            next: "szombie_painb14",
            operations: &[],
        },
    ),
    (
        "szombie_painb14",
        MonsterFrameLine {
            frame: 116,
            next: "szombie_painb15",
            operations: &[],
        },
    ),
    (
        "szombie_painb15",
        MonsterFrameLine {
            frame: 117,
            next: "szombie_painb16",
            operations: &[],
        },
    ),
    (
        "szombie_painb16",
        MonsterFrameLine {
            frame: 118,
            next: "szombie_painb17",
            operations: &[],
        },
    ),
    (
        "szombie_painb17",
        MonsterFrameLine {
            frame: 119,
            next: "szombie_painb18",
            operations: &[],
        },
    ),
    (
        "szombie_painb18",
        MonsterFrameLine {
            frame: 120,
            next: "szombie_painb19",
            operations: &[],
        },
    ),
    (
        "szombie_painb19",
        MonsterFrameLine {
            frame: 121,
            next: "szombie_painb20",
            operations: &[],
        },
    ),
    (
        "szombie_painb20",
        MonsterFrameLine {
            frame: 122,
            next: "szombie_painb21",
            operations: &[],
        },
    ),
    (
        "szombie_painb21",
        MonsterFrameLine {
            frame: 123,
            next: "szombie_painb22",
            operations: &[],
        },
    ),
    (
        "szombie_painb22",
        MonsterFrameLine {
            frame: 124,
            next: "szombie_painb23",
            operations: &[],
        },
    ),
    (
        "szombie_painb23",
        MonsterFrameLine {
            frame: 125,
            next: "szombie_painb24",
            operations: &[],
        },
    ),
    (
        "szombie_painb24",
        MonsterFrameLine {
            frame: 126,
            next: "szombie_painb25",
            operations: &[],
        },
    ),
    (
        "szombie_painb25",
        MonsterFrameLine {
            frame: 127,
            next: "szombie_painb26",
            operations: &[MonsterOp::Action("szombie:szombie_paina3")],
        },
    ),
    (
        "szombie_painb26",
        MonsterFrameLine {
            frame: 128,
            next: "szombie_painb27",
            operations: &[],
        },
    ),
    (
        "szombie_painb27",
        MonsterFrameLine {
            frame: 129,
            next: "szombie_painb28",
            operations: &[],
        },
    ),
    (
        "szombie_painb28",
        MonsterFrameLine {
            frame: 130,
            next: "szombie_run1",
            operations: &[],
        },
    ),
    (
        "szombie_painc1",
        MonsterFrameLine {
            frame: 131,
            next: "szombie_painc2",
            operations: &[MonsterOp::Action("szombie:szombie_painb1")],
        },
    ),
    (
        "szombie_painc2",
        MonsterFrameLine {
            frame: 132,
            next: "szombie_painc3",
            operations: &[],
        },
    ),
    (
        "szombie_painc3",
        MonsterFrameLine {
            frame: 133,
            next: "szombie_painc4",
            operations: &[MonsterOp::Action("szombie:szombie_paina5")],
        },
    ),
    (
        "szombie_painc4",
        MonsterFrameLine {
            frame: 134,
            next: "szombie_painc5",
            operations: &[MonsterOp::Action("szombie:szombie_paina4")],
        },
    ),
    (
        "szombie_painc5",
        MonsterFrameLine {
            frame: 135,
            next: "szombie_painc6",
            operations: &[],
        },
    ),
    (
        "szombie_painc6",
        MonsterFrameLine {
            frame: 136,
            next: "szombie_painc7",
            operations: &[],
        },
    ),
    (
        "szombie_painc7",
        MonsterFrameLine {
            frame: 137,
            next: "szombie_painc8",
            operations: &[],
        },
    ),
    (
        "szombie_painc8",
        MonsterFrameLine {
            frame: 138,
            next: "szombie_painc9",
            operations: &[],
        },
    ),
    (
        "szombie_painc9",
        MonsterFrameLine {
            frame: 139,
            next: "szombie_painc10",
            operations: &[],
        },
    ),
    (
        "szombie_painc10",
        MonsterFrameLine {
            frame: 140,
            next: "szombie_painc11",
            operations: &[],
        },
    ),
    (
        "szombie_painc11",
        MonsterFrameLine {
            frame: 141,
            next: "szombie_painc12",
            operations: &[MonsterOp::Action("szombie:szombie_paina3")],
        },
    ),
    (
        "szombie_painc12",
        MonsterFrameLine {
            frame: 142,
            next: "szombie_painc13",
            operations: &[MonsterOp::Action("szombie:szombie_paina3")],
        },
    ),
    (
        "szombie_painc13",
        MonsterFrameLine {
            frame: 143,
            next: "szombie_painc14",
            operations: &[],
        },
    ),
    (
        "szombie_painc14",
        MonsterFrameLine {
            frame: 144,
            next: "szombie_painc15",
            operations: &[],
        },
    ),
    (
        "szombie_painc15",
        MonsterFrameLine {
            frame: 145,
            next: "szombie_painc16",
            operations: &[],
        },
    ),
    (
        "szombie_painc16",
        MonsterFrameLine {
            frame: 146,
            next: "szombie_painc17",
            operations: &[],
        },
    ),
    (
        "szombie_painc17",
        MonsterFrameLine {
            frame: 147,
            next: "szombie_painc18",
            operations: &[],
        },
    ),
    (
        "szombie_painc18",
        MonsterFrameLine {
            frame: 148,
            next: "szombie_run1",
            operations: &[],
        },
    ),
    (
        "szombie_paind1",
        MonsterFrameLine {
            frame: 149,
            next: "szombie_paind2",
            operations: &[MonsterOp::Action("szombie:szombie_paina1")],
        },
    ),
    (
        "szombie_paind2",
        MonsterFrameLine {
            frame: 150,
            next: "szombie_paind3",
            operations: &[],
        },
    ),
    (
        "szombie_paind3",
        MonsterFrameLine {
            frame: 151,
            next: "szombie_paind4",
            operations: &[],
        },
    ),
    (
        "szombie_paind4",
        MonsterFrameLine {
            frame: 152,
            next: "szombie_paind5",
            operations: &[],
        },
    ),
    (
        "szombie_paind5",
        MonsterFrameLine {
            frame: 153,
            next: "szombie_paind6",
            operations: &[],
        },
    ),
    (
        "szombie_paind6",
        MonsterFrameLine {
            frame: 154,
            next: "szombie_paind7",
            operations: &[],
        },
    ),
    (
        "szombie_paind7",
        MonsterFrameLine {
            frame: 155,
            next: "szombie_paind8",
            operations: &[],
        },
    ),
    (
        "szombie_paind8",
        MonsterFrameLine {
            frame: 156,
            next: "szombie_paind9",
            operations: &[],
        },
    ),
    (
        "szombie_paind9",
        MonsterFrameLine {
            frame: 157,
            next: "szombie_paind10",
            operations: &[MonsterOp::Action("szombie:szombie_paina4")],
        },
    ),
    (
        "szombie_paind10",
        MonsterFrameLine {
            frame: 158,
            next: "szombie_paind11",
            operations: &[],
        },
    ),
    (
        "szombie_paind11",
        MonsterFrameLine {
            frame: 159,
            next: "szombie_paind12",
            operations: &[],
        },
    ),
    (
        "szombie_paind12",
        MonsterFrameLine {
            frame: 160,
            next: "szombie_paind13",
            operations: &[],
        },
    ),
    (
        "szombie_paind13",
        MonsterFrameLine {
            frame: 161,
            next: "szombie_run1",
            operations: &[],
        },
    ),
    (
        "szombie_paine1",
        MonsterFrameLine {
            frame: 162,
            next: "szombie_paine2",
            operations: &[MonsterOp::Action("szombie:szombie_paine1")],
        },
    ),
    (
        "szombie_paine2",
        MonsterFrameLine {
            frame: 163,
            next: "szombie_paine3",
            operations: &[MonsterOp::Action("szombie:szombie_painb3")],
        },
    ),
    (
        "szombie_paine3",
        MonsterFrameLine {
            frame: 164,
            next: "szombie_paine4",
            operations: &[MonsterOp::Action("szombie:szombie_paine3")],
        },
    ),
    (
        "szombie_paine4",
        MonsterFrameLine {
            frame: 165,
            next: "szombie_paine5",
            operations: &[MonsterOp::Action("szombie:szombie_paina5")],
        },
    ),
    (
        "szombie_paine5",
        MonsterFrameLine {
            frame: 166,
            next: "szombie_paine6",
            operations: &[MonsterOp::Action("szombie:szombie_paina4")],
        },
    ),
    (
        "szombie_paine6",
        MonsterFrameLine {
            frame: 167,
            next: "szombie_paine7",
            operations: &[MonsterOp::Action("szombie:szombie_painb2")],
        },
    ),
    (
        "szombie_paine7",
        MonsterFrameLine {
            frame: 168,
            next: "szombie_paine8",
            operations: &[MonsterOp::Action("szombie:szombie_paina4")],
        },
    ),
    (
        "szombie_paine8",
        MonsterFrameLine {
            frame: 169,
            next: "szombie_paine9",
            operations: &[MonsterOp::Action("szombie:szombie_paina4")],
        },
    ),
    (
        "szombie_paine9",
        MonsterFrameLine {
            frame: 170,
            next: "szombie_paine10",
            operations: &[MonsterOp::Action("szombie:szombie_painb2")],
        },
    ),
    (
        "szombie_paine10",
        MonsterFrameLine {
            frame: 171,
            next: "szombie_paine11",
            operations: &[MonsterOp::Action("szombie:szombie_paine10")],
        },
    ),
    (
        "szombie_paine11",
        MonsterFrameLine {
            frame: 172,
            next: "szombie_paine12",
            operations: &[MonsterOp::Action("szombie:szombie_paine11")],
        },
    ),
    (
        "szombie_paine12",
        MonsterFrameLine {
            frame: 173,
            next: "szombie_paine13",
            operations: &[MonsterOp::Action("szombie:szombie_paine12")],
        },
    ),
    (
        "szombie_paine13",
        MonsterFrameLine {
            frame: 174,
            next: "szombie_paine14",
            operations: &[],
        },
    ),
    (
        "szombie_paine14",
        MonsterFrameLine {
            frame: 175,
            next: "szombie_paine15",
            operations: &[],
        },
    ),
    (
        "szombie_paine15",
        MonsterFrameLine {
            frame: 176,
            next: "szombie_paine16",
            operations: &[],
        },
    ),
    (
        "szombie_paine16",
        MonsterFrameLine {
            frame: 177,
            next: "szombie_paine17",
            operations: &[],
        },
    ),
    (
        "szombie_paine17",
        MonsterFrameLine {
            frame: 178,
            next: "szombie_paine18",
            operations: &[],
        },
    ),
    (
        "szombie_paine18",
        MonsterFrameLine {
            frame: 179,
            next: "szombie_paine19",
            operations: &[],
        },
    ),
    (
        "szombie_paine19",
        MonsterFrameLine {
            frame: 180,
            next: "szombie_paine20",
            operations: &[],
        },
    ),
    (
        "szombie_paine20",
        MonsterFrameLine {
            frame: 181,
            next: "szombie_paine21",
            operations: &[],
        },
    ),
    (
        "szombie_paine21",
        MonsterFrameLine {
            frame: 182,
            next: "szombie_paine22",
            operations: &[],
        },
    ),
    (
        "szombie_paine22",
        MonsterFrameLine {
            frame: 183,
            next: "szombie_paine23",
            operations: &[],
        },
    ),
    (
        "szombie_paine23",
        MonsterFrameLine {
            frame: 184,
            next: "szombie_paine24",
            operations: &[],
        },
    ),
    (
        "szombie_paine24",
        MonsterFrameLine {
            frame: 185,
            next: "szombie_paine25",
            operations: &[],
        },
    ),
    (
        "szombie_paine25",
        MonsterFrameLine {
            frame: 186,
            next: "szombie_paine26",
            operations: &[MonsterOp::Action("szombie:szombie_paine25")],
        },
    ),
    (
        "szombie_paine26",
        MonsterFrameLine {
            frame: 187,
            next: "szombie_paine27",
            operations: &[MonsterOp::Action("szombie:szombie_paina2")],
        },
    ),
    (
        "szombie_paine27",
        MonsterFrameLine {
            frame: 188,
            next: "szombie_paine28",
            operations: &[MonsterOp::Action("szombie:szombie_paina3")],
        },
    ),
    (
        "szombie_paine28",
        MonsterFrameLine {
            frame: 189,
            next: "szombie_paine29",
            operations: &[MonsterOp::Action("szombie:szombie_paina4")],
        },
    ),
    (
        "szombie_paine29",
        MonsterFrameLine {
            frame: 190,
            next: "szombie_paine30",
            operations: &[],
        },
    ),
    (
        "szombie_paine30",
        MonsterFrameLine {
            frame: 191,
            next: "szombie_run1",
            operations: &[],
        },
    ),
];

/// Lookup a frame by name in `SZOMBIE_FRAMES`.
pub fn szombie_frame(name: &str) -> Option<&'static MonsterFrameLine> {
    SZOMBIE_FRAMES
        .iter()
        .find(|(entry, _)| entry == &name)
        .map(|(_, line)| line)
}

/// Generated frames from `src/content/q1/addons/monsters/bosses/frames/final.ts`
pub const FINAL_FRAMES: &[(&str, MonsterFrameLine)] = &[
    (
        "boss_final_rise1",
        MonsterFrameLine {
            frame: 0,
            next: "boss_final_rise2",
            operations: &[MonsterOp::Action("boss_final_rise1")],
        },
    ),
    (
        "boss_final_rise2",
        MonsterFrameLine {
            frame: 1,
            next: "boss_final_rise3",
            operations: &[MonsterOp::Action("boss_final_rise2")],
        },
    ),
    (
        "boss_final_rise3",
        MonsterFrameLine {
            frame: 2,
            next: "boss_final_rise4",
            operations: &[],
        },
    ),
    (
        "boss_final_rise4",
        MonsterFrameLine {
            frame: 3,
            next: "boss_final_rise5",
            operations: &[],
        },
    ),
    (
        "boss_final_rise5",
        MonsterFrameLine {
            frame: 4,
            next: "boss_final_rise6",
            operations: &[],
        },
    ),
    (
        "boss_final_rise6",
        MonsterFrameLine {
            frame: 5,
            next: "boss_final_rise7",
            operations: &[],
        },
    ),
    (
        "boss_final_rise7",
        MonsterFrameLine {
            frame: 6,
            next: "boss_final_rise8",
            operations: &[],
        },
    ),
    (
        "boss_final_rise8",
        MonsterFrameLine {
            frame: 7,
            next: "boss_final_rise9",
            operations: &[],
        },
    ),
    (
        "boss_final_rise9",
        MonsterFrameLine {
            frame: 8,
            next: "boss_final_rise10",
            operations: &[],
        },
    ),
    (
        "boss_final_rise10",
        MonsterFrameLine {
            frame: 9,
            next: "boss_final_rise11",
            operations: &[],
        },
    ),
    (
        "boss_final_rise11",
        MonsterFrameLine {
            frame: 10,
            next: "boss_final_rise12",
            operations: &[],
        },
    ),
    (
        "boss_final_rise12",
        MonsterFrameLine {
            frame: 11,
            next: "boss_final_rise13",
            operations: &[],
        },
    ),
    (
        "boss_final_rise13",
        MonsterFrameLine {
            frame: 12,
            next: "boss_final_rise14",
            operations: &[],
        },
    ),
    (
        "boss_final_rise14",
        MonsterFrameLine {
            frame: 13,
            next: "boss_final_rise15",
            operations: &[],
        },
    ),
    (
        "boss_final_rise15",
        MonsterFrameLine {
            frame: 14,
            next: "boss_final_rise16",
            operations: &[],
        },
    ),
    (
        "boss_final_rise16",
        MonsterFrameLine {
            frame: 15,
            next: "boss_final_rise17",
            operations: &[],
        },
    ),
    (
        "boss_final_rise17",
        MonsterFrameLine {
            frame: 16,
            next: "boss_final_missile1",
            operations: &[],
        },
    ),
    (
        "boss_final_idle1",
        MonsterFrameLine {
            frame: 17,
            next: "boss_final_idle2",
            operations: &[],
        },
    ),
    (
        "boss_final_idle2",
        MonsterFrameLine {
            frame: 18,
            next: "boss_final_idle3",
            operations: &[MonsterOp::Action("boss_final_idle2")],
        },
    ),
    (
        "boss_final_idle3",
        MonsterFrameLine {
            frame: 19,
            next: "boss_final_idle4",
            operations: &[MonsterOp::Action("boss_final_idle3")],
        },
    ),
    (
        "boss_final_idle4",
        MonsterFrameLine {
            frame: 20,
            next: "boss_final_idle5",
            operations: &[MonsterOp::Action("boss_final_idle4")],
        },
    ),
    (
        "boss_final_idle5",
        MonsterFrameLine {
            frame: 21,
            next: "boss_final_idle6",
            operations: &[MonsterOp::Action("boss_final_idle5")],
        },
    ),
    (
        "boss_final_idle6",
        MonsterFrameLine {
            frame: 22,
            next: "boss_final_idle7",
            operations: &[MonsterOp::Action("boss_final_idle6")],
        },
    ),
    (
        "boss_final_idle7",
        MonsterFrameLine {
            frame: 23,
            next: "boss_final_idle8",
            operations: &[MonsterOp::Action("boss_final_idle7")],
        },
    ),
    (
        "boss_final_idle8",
        MonsterFrameLine {
            frame: 24,
            next: "boss_final_idle9",
            operations: &[MonsterOp::Action("boss_final_idle8")],
        },
    ),
    (
        "boss_final_idle9",
        MonsterFrameLine {
            frame: 25,
            next: "boss_final_idle10",
            operations: &[MonsterOp::Action("boss_final_idle9")],
        },
    ),
    (
        "boss_final_idle10",
        MonsterFrameLine {
            frame: 26,
            next: "boss_final_idle11",
            operations: &[MonsterOp::Action("boss_final_idle10")],
        },
    ),
    (
        "boss_final_idle11",
        MonsterFrameLine {
            frame: 27,
            next: "boss_final_idle12",
            operations: &[MonsterOp::Action("boss_final_idle11")],
        },
    ),
    (
        "boss_final_idle12",
        MonsterFrameLine {
            frame: 28,
            next: "boss_final_idle13",
            operations: &[MonsterOp::Action("boss_final_idle12")],
        },
    ),
    (
        "boss_final_idle13",
        MonsterFrameLine {
            frame: 29,
            next: "boss_final_idle14",
            operations: &[MonsterOp::Action("boss_final_idle13")],
        },
    ),
    (
        "boss_final_idle14",
        MonsterFrameLine {
            frame: 30,
            next: "boss_final_idle15",
            operations: &[MonsterOp::Action("boss_final_idle14")],
        },
    ),
    (
        "boss_final_idle15",
        MonsterFrameLine {
            frame: 31,
            next: "boss_final_idle16",
            operations: &[MonsterOp::Action("boss_final_idle15")],
        },
    ),
    (
        "boss_final_idle16",
        MonsterFrameLine {
            frame: 32,
            next: "boss_final_idle17",
            operations: &[MonsterOp::Action("boss_final_idle16")],
        },
    ),
    (
        "boss_final_idle17",
        MonsterFrameLine {
            frame: 33,
            next: "boss_final_idle18",
            operations: &[MonsterOp::Action("boss_final_idle17")],
        },
    ),
    (
        "boss_final_idle18",
        MonsterFrameLine {
            frame: 34,
            next: "boss_final_idle19",
            operations: &[MonsterOp::Action("boss_final_idle18")],
        },
    ),
    (
        "boss_final_idle19",
        MonsterFrameLine {
            frame: 35,
            next: "boss_final_idle20",
            operations: &[MonsterOp::Action("boss_final_idle19")],
        },
    ),
    (
        "boss_final_idle20",
        MonsterFrameLine {
            frame: 36,
            next: "boss_final_idle21",
            operations: &[MonsterOp::Action("boss_final_idle20")],
        },
    ),
    (
        "boss_final_idle21",
        MonsterFrameLine {
            frame: 37,
            next: "boss_final_idle22",
            operations: &[MonsterOp::Action("boss_final_idle21")],
        },
    ),
    (
        "boss_final_idle22",
        MonsterFrameLine {
            frame: 38,
            next: "boss_final_idle23",
            operations: &[MonsterOp::Action("boss_final_idle22")],
        },
    ),
    (
        "boss_final_idle23",
        MonsterFrameLine {
            frame: 39,
            next: "boss_final_idle24",
            operations: &[MonsterOp::Action("boss_final_idle23")],
        },
    ),
    (
        "boss_final_idle24",
        MonsterFrameLine {
            frame: 40,
            next: "boss_final_idle25",
            operations: &[MonsterOp::Action("boss_final_idle24")],
        },
    ),
    (
        "boss_final_idle25",
        MonsterFrameLine {
            frame: 41,
            next: "boss_final_idle26",
            operations: &[MonsterOp::Action("boss_final_idle25")],
        },
    ),
    (
        "boss_final_idle26",
        MonsterFrameLine {
            frame: 42,
            next: "boss_final_idle27",
            operations: &[MonsterOp::Action("boss_final_idle26")],
        },
    ),
    (
        "boss_final_idle27",
        MonsterFrameLine {
            frame: 43,
            next: "boss_final_idle28",
            operations: &[MonsterOp::Action("boss_final_idle27")],
        },
    ),
    (
        "boss_final_idle28",
        MonsterFrameLine {
            frame: 44,
            next: "boss_final_idle29",
            operations: &[MonsterOp::Action("boss_final_idle28")],
        },
    ),
    (
        "boss_final_idle29",
        MonsterFrameLine {
            frame: 45,
            next: "boss_final_idle30",
            operations: &[MonsterOp::Action("boss_final_idle29")],
        },
    ),
    (
        "boss_final_idle30",
        MonsterFrameLine {
            frame: 46,
            next: "boss_final_idle31",
            operations: &[MonsterOp::Action("boss_final_idle30")],
        },
    ),
    (
        "boss_final_idle31",
        MonsterFrameLine {
            frame: 47,
            next: "boss_final_idle1",
            operations: &[MonsterOp::Action("boss_final_idle31")],
        },
    ),
    (
        "boss_final_mg1",
        MonsterFrameLine {
            frame: 57,
            next: "boss_final_mg2",
            operations: &[MonsterOp::Action("boss_final_mg1")],
        },
    ),
    (
        "boss_final_mg2",
        MonsterFrameLine {
            frame: 58,
            next: "boss_final_mg3",
            operations: &[MonsterOp::Action("boss_final_mg2")],
        },
    ),
    (
        "boss_final_mg3",
        MonsterFrameLine {
            frame: 59,
            next: "boss_final_mg4",
            operations: &[MonsterOp::Action("boss_final_mg3")],
        },
    ),
    (
        "boss_final_mg4",
        MonsterFrameLine {
            frame: 60,
            next: "boss_final_mg5",
            operations: &[MonsterOp::Action("boss_final_mg4")],
        },
    ),
    (
        "boss_final_mg5",
        MonsterFrameLine {
            frame: 61,
            next: "boss_final_mg6",
            operations: &[MonsterOp::Action("boss_final_mg5")],
        },
    ),
    (
        "boss_final_mg6",
        MonsterFrameLine {
            frame: 62,
            next: "boss_final_mg7",
            operations: &[MonsterOp::Action("boss_final_mg6")],
        },
    ),
    (
        "boss_final_mg7",
        MonsterFrameLine {
            frame: 63,
            next: "boss_final_mg8",
            operations: &[MonsterOp::Action("boss_final_mg7")],
        },
    ),
    (
        "boss_final_mg8",
        MonsterFrameLine {
            frame: 64,
            next: "boss_final_missile1",
            operations: &[MonsterOp::Action("boss_final_mg8")],
        },
    ),
    (
        "boss_final_missile1",
        MonsterFrameLine {
            frame: 57,
            next: "boss_final_missile2",
            operations: &[MonsterOp::Action("boss_final_missile1")],
        },
    ),
    (
        "boss_final_missile2",
        MonsterFrameLine {
            frame: 58,
            next: "boss_final_missile3",
            operations: &[MonsterOp::Action("boss_final_missile2")],
        },
    ),
    (
        "boss_final_missile3",
        MonsterFrameLine {
            frame: 59,
            next: "boss_final_missile4",
            operations: &[MonsterOp::Action("boss_final_missile3")],
        },
    ),
    (
        "boss_final_missile4",
        MonsterFrameLine {
            frame: 60,
            next: "boss_final_missile5",
            operations: &[MonsterOp::Action("boss_final_missile4")],
        },
    ),
    (
        "boss_final_missile5",
        MonsterFrameLine {
            frame: 61,
            next: "boss_final_missile6",
            operations: &[MonsterOp::Action("boss_final_missile5")],
        },
    ),
    (
        "boss_final_missile6",
        MonsterFrameLine {
            frame: 62,
            next: "boss_final_missile7",
            operations: &[MonsterOp::Action("boss_final_missile6")],
        },
    ),
    (
        "boss_final_missile7",
        MonsterFrameLine {
            frame: 63,
            next: "boss_final_missile8",
            operations: &[MonsterOp::Action("boss_final_missile7")],
        },
    ),
    (
        "boss_final_missile8",
        MonsterFrameLine {
            frame: 64,
            next: "boss_final_missile9",
            operations: &[MonsterOp::Action("boss_final_missile8")],
        },
    ),
    (
        "boss_final_missile9",
        MonsterFrameLine {
            frame: 65,
            next: "boss_final_missile10",
            operations: &[MonsterOp::Action("boss_final_missile9")],
        },
    ),
    (
        "boss_final_missile10",
        MonsterFrameLine {
            frame: 66,
            next: "boss_final_missile11",
            operations: &[MonsterOp::Action("boss_final_missile10")],
        },
    ),
    (
        "boss_final_missile11",
        MonsterFrameLine {
            frame: 67,
            next: "boss_final_missile12",
            operations: &[MonsterOp::Action("boss_final_missile11")],
        },
    ),
    (
        "boss_final_missile12",
        MonsterFrameLine {
            frame: 68,
            next: "boss_final_missile13",
            operations: &[MonsterOp::Action("boss_final_missile12")],
        },
    ),
    (
        "boss_final_missile13",
        MonsterFrameLine {
            frame: 69,
            next: "boss_final_missile14",
            operations: &[MonsterOp::Action("boss_final_missile13")],
        },
    ),
    (
        "boss_final_missile14",
        MonsterFrameLine {
            frame: 70,
            next: "boss_final_missile15",
            operations: &[MonsterOp::Action("boss_final_missile14")],
        },
    ),
    (
        "boss_final_missile15",
        MonsterFrameLine {
            frame: 71,
            next: "boss_final_missile16",
            operations: &[MonsterOp::Action("boss_final_missile15")],
        },
    ),
    (
        "boss_final_missile16",
        MonsterFrameLine {
            frame: 72,
            next: "boss_final_missile17",
            operations: &[MonsterOp::Action("boss_final_missile16")],
        },
    ),
    (
        "boss_final_missile17",
        MonsterFrameLine {
            frame: 73,
            next: "boss_final_missile18",
            operations: &[MonsterOp::Action("boss_final_missile17")],
        },
    ),
    (
        "boss_final_missile18",
        MonsterFrameLine {
            frame: 74,
            next: "boss_final_missile19",
            operations: &[MonsterOp::Action("boss_final_missile18")],
        },
    ),
    (
        "boss_final_missile19",
        MonsterFrameLine {
            frame: 75,
            next: "boss_final_missile20",
            operations: &[MonsterOp::Action("boss_final_missile19")],
        },
    ),
    (
        "boss_final_missile20",
        MonsterFrameLine {
            frame: 76,
            next: "boss_final_missile21",
            operations: &[MonsterOp::Action("boss_final_missile20")],
        },
    ),
    (
        "boss_final_missile21",
        MonsterFrameLine {
            frame: 77,
            next: "boss_final_missile22",
            operations: &[MonsterOp::Action("boss_final_missile21")],
        },
    ),
    (
        "boss_final_missile22",
        MonsterFrameLine {
            frame: 78,
            next: "boss_final_missile23",
            operations: &[MonsterOp::Action("boss_final_missile22")],
        },
    ),
    (
        "boss_final_missile23",
        MonsterFrameLine {
            frame: 79,
            next: "boss_final_decide",
            operations: &[MonsterOp::Action("boss_final_missile23")],
        },
    ),
    (
        "boss_final_shocka1",
        MonsterFrameLine {
            frame: 80,
            next: "boss_final_shocka2",
            operations: &[],
        },
    ),
    (
        "boss_final_shocka2",
        MonsterFrameLine {
            frame: 81,
            next: "boss_final_shocka3",
            operations: &[MonsterOp::Action("boss_final_shocka2")],
        },
    ),
    (
        "boss_final_shocka3",
        MonsterFrameLine {
            frame: 82,
            next: "boss_final_shocka4",
            operations: &[],
        },
    ),
    (
        "boss_final_shocka4",
        MonsterFrameLine {
            frame: 83,
            next: "boss_final_shocka5",
            operations: &[],
        },
    ),
    (
        "boss_final_shocka5",
        MonsterFrameLine {
            frame: 84,
            next: "boss_final_shocka6",
            operations: &[MonsterOp::Action("boss_final_shocka5")],
        },
    ),
    (
        "boss_final_shocka6",
        MonsterFrameLine {
            frame: 85,
            next: "boss_final_shocka7",
            operations: &[],
        },
    ),
    (
        "boss_final_shocka7",
        MonsterFrameLine {
            frame: 86,
            next: "boss_final_shocka8",
            operations: &[],
        },
    ),
    (
        "boss_final_shocka8",
        MonsterFrameLine {
            frame: 87,
            next: "boss_final_shocka9",
            operations: &[MonsterOp::Action("boss_final_shocka8")],
        },
    ),
    (
        "boss_final_shocka9",
        MonsterFrameLine {
            frame: 88,
            next: "boss_final_shocka10",
            operations: &[],
        },
    ),
    (
        "boss_final_shocka10",
        MonsterFrameLine {
            frame: 89,
            next: "boss_final_missile1",
            operations: &[MonsterOp::Action("boss_final_shocka10")],
        },
    ),
    (
        "boss_final_shockb1",
        MonsterFrameLine {
            frame: 90,
            next: "boss_final_shockb2",
            operations: &[],
        },
    ),
    (
        "boss_final_shockb2",
        MonsterFrameLine {
            frame: 91,
            next: "boss_final_shockb3",
            operations: &[MonsterOp::Action("boss_final_shockb2")],
        },
    ),
    (
        "boss_final_shockb3",
        MonsterFrameLine {
            frame: 92,
            next: "boss_final_shockb4",
            operations: &[],
        },
    ),
    (
        "boss_final_shockb4",
        MonsterFrameLine {
            frame: 93,
            next: "boss_final_shockb5",
            operations: &[],
        },
    ),
    (
        "boss_final_shockb5",
        MonsterFrameLine {
            frame: 94,
            next: "boss_final_shockb6",
            operations: &[MonsterOp::Action("boss_final_shockb5")],
        },
    ),
    (
        "boss_final_shockb6",
        MonsterFrameLine {
            frame: 95,
            next: "boss_final_shockb7",
            operations: &[],
        },
    ),
    (
        "boss_final_shockb7",
        MonsterFrameLine {
            frame: 90,
            next: "boss_final_shockb8",
            operations: &[],
        },
    ),
    (
        "boss_final_shockb8",
        MonsterFrameLine {
            frame: 91,
            next: "boss_final_shockb9",
            operations: &[MonsterOp::Action("boss_final_shockb8")],
        },
    ),
    (
        "boss_final_shockb9",
        MonsterFrameLine {
            frame: 92,
            next: "boss_final_shockb10",
            operations: &[],
        },
    ),
    (
        "boss_final_shockb10",
        MonsterFrameLine {
            frame: 93,
            next: "boss_final_missile1",
            operations: &[MonsterOp::Action("boss_final_shockb10")],
        },
    ),
    (
        "boss_final_shockc1",
        MonsterFrameLine {
            frame: 96,
            next: "boss_final_shockc2",
            operations: &[],
        },
    ),
    (
        "boss_final_shockc2",
        MonsterFrameLine {
            frame: 97,
            next: "boss_final_shockc3",
            operations: &[MonsterOp::Action("boss_final_shockc2")],
        },
    ),
    (
        "boss_final_shockc3",
        MonsterFrameLine {
            frame: 98,
            next: "boss_final_shockc4",
            operations: &[],
        },
    ),
    (
        "boss_final_shockc4",
        MonsterFrameLine {
            frame: 99,
            next: "boss_final_shockc5",
            operations: &[],
        },
    ),
    (
        "boss_final_shockc5",
        MonsterFrameLine {
            frame: 100,
            next: "boss_final_shockc6",
            operations: &[MonsterOp::Action("boss_final_shockc5")],
        },
    ),
    (
        "boss_final_shockc6",
        MonsterFrameLine {
            frame: 101,
            next: "boss_final_shockc7",
            operations: &[],
        },
    ),
    (
        "boss_final_shockc7",
        MonsterFrameLine {
            frame: 102,
            next: "boss_final_shockc8",
            operations: &[],
        },
    ),
    (
        "boss_final_shockc8",
        MonsterFrameLine {
            frame: 103,
            next: "boss_final_shockc9",
            operations: &[MonsterOp::Action("boss_final_shockc8")],
        },
    ),
    (
        "boss_final_shockc9",
        MonsterFrameLine {
            frame: 104,
            next: "boss_final_shockc10",
            operations: &[],
        },
    ),
    (
        "boss_final_shockc10",
        MonsterFrameLine {
            frame: 105,
            next: "boss_final_death1",
            operations: &[],
        },
    ),
    (
        "boss_final_death1",
        MonsterFrameLine {
            frame: 48,
            next: "boss_final_death2",
            operations: &[MonsterOp::Action("boss_final_death1")],
        },
    ),
    (
        "boss_final_death2",
        MonsterFrameLine {
            frame: 49,
            next: "boss_final_death3",
            operations: &[],
        },
    ),
    (
        "boss_final_death3",
        MonsterFrameLine {
            frame: 50,
            next: "boss_final_death4",
            operations: &[],
        },
    ),
    (
        "boss_final_death4",
        MonsterFrameLine {
            frame: 51,
            next: "boss_final_death5",
            operations: &[],
        },
    ),
    (
        "boss_final_death5",
        MonsterFrameLine {
            frame: 52,
            next: "boss_final_death6",
            operations: &[],
        },
    ),
    (
        "boss_final_death6",
        MonsterFrameLine {
            frame: 53,
            next: "boss_final_death7",
            operations: &[],
        },
    ),
    (
        "boss_final_death7",
        MonsterFrameLine {
            frame: 54,
            next: "boss_final_death8",
            operations: &[],
        },
    ),
    (
        "boss_final_death8",
        MonsterFrameLine {
            frame: 55,
            next: "boss_final_death9",
            operations: &[],
        },
    ),
    (
        "boss_final_death9",
        MonsterFrameLine {
            frame: 56,
            next: "boss_final_death10",
            operations: &[MonsterOp::Action("boss_final_death9")],
        },
    ),
    (
        "boss_final_death10",
        MonsterFrameLine {
            frame: 56,
            next: "boss_final_death10",
            operations: &[MonsterOp::Action("boss_final_death10")],
        },
    ),
];

/// Lookup a frame by name in `FINAL_FRAMES`.
pub fn final_frame(name: &str) -> Option<&'static MonsterFrameLine> {
    FINAL_FRAMES
        .iter()
        .find(|(entry, _)| entry == &name)
        .map(|(_, line)| line)
}

/// Generated frames from `src/content/q1/addons/monsters/bosses/frames/oldnew.ts`
pub const OLDNEW_FRAMES: &[(&str, MonsterFrameLine)] = &[
    (
        "oldnew_idle1",
        MonsterFrameLine {
            frame: 0,
            next: "oldnew_idle2",
            operations: &[MonsterOp::Action("oldnew:oldnew_idle1")],
        },
    ),
    (
        "oldnew_idle2",
        MonsterFrameLine {
            frame: 1,
            next: "oldnew_idle3",
            operations: &[MonsterOp::Action("oldnew:oldnew_idle1")],
        },
    ),
    (
        "oldnew_idle3",
        MonsterFrameLine {
            frame: 2,
            next: "oldnew_idle4",
            operations: &[MonsterOp::Action("oldnew:oldnew_idle1")],
        },
    ),
    (
        "oldnew_idle4",
        MonsterFrameLine {
            frame: 3,
            next: "oldnew_idle5",
            operations: &[MonsterOp::Action("oldnew:oldnew_idle1")],
        },
    ),
    (
        "oldnew_idle5",
        MonsterFrameLine {
            frame: 4,
            next: "oldnew_idle6",
            operations: &[MonsterOp::Action("oldnew:oldnew_idle1")],
        },
    ),
    (
        "oldnew_idle6",
        MonsterFrameLine {
            frame: 5,
            next: "oldnew_idle7",
            operations: &[MonsterOp::Action("oldnew:oldnew_idle1")],
        },
    ),
    (
        "oldnew_idle7",
        MonsterFrameLine {
            frame: 6,
            next: "oldnew_idle8",
            operations: &[MonsterOp::Action("oldnew:oldnew_idle1")],
        },
    ),
    (
        "oldnew_idle8",
        MonsterFrameLine {
            frame: 7,
            next: "oldnew_idle9",
            operations: &[MonsterOp::Action("oldnew:oldnew_idle1")],
        },
    ),
    (
        "oldnew_idle9",
        MonsterFrameLine {
            frame: 8,
            next: "oldnew_idle10",
            operations: &[MonsterOp::Action("oldnew:oldnew_idle1")],
        },
    ),
    (
        "oldnew_idle10",
        MonsterFrameLine {
            frame: 9,
            next: "oldnew_idle11",
            operations: &[MonsterOp::Action("oldnew:oldnew_idle1")],
        },
    ),
    (
        "oldnew_idle11",
        MonsterFrameLine {
            frame: 10,
            next: "oldnew_idle12",
            operations: &[MonsterOp::Action("oldnew:oldnew_idle1")],
        },
    ),
    (
        "oldnew_idle12",
        MonsterFrameLine {
            frame: 11,
            next: "oldnew_idle13",
            operations: &[MonsterOp::Action("oldnew:oldnew_idle1")],
        },
    ),
    (
        "oldnew_idle13",
        MonsterFrameLine {
            frame: 12,
            next: "oldnew_idle14",
            operations: &[MonsterOp::Action("oldnew:oldnew_idle1")],
        },
    ),
    (
        "oldnew_idle14",
        MonsterFrameLine {
            frame: 13,
            next: "oldnew_idle15",
            operations: &[MonsterOp::Action("oldnew:oldnew_idle1")],
        },
    ),
    (
        "oldnew_idle15",
        MonsterFrameLine {
            frame: 14,
            next: "oldnew_idle16",
            operations: &[MonsterOp::Action("oldnew:oldnew_idle1")],
        },
    ),
    (
        "oldnew_idle16",
        MonsterFrameLine {
            frame: 15,
            next: "oldnew_idle17",
            operations: &[MonsterOp::Action("oldnew:oldnew_idle1")],
        },
    ),
    (
        "oldnew_idle17",
        MonsterFrameLine {
            frame: 16,
            next: "oldnew_idle18",
            operations: &[MonsterOp::Action("oldnew:oldnew_idle1")],
        },
    ),
    (
        "oldnew_idle18",
        MonsterFrameLine {
            frame: 17,
            next: "oldnew_idle19",
            operations: &[MonsterOp::Action("oldnew:oldnew_idle1")],
        },
    ),
    (
        "oldnew_idle19",
        MonsterFrameLine {
            frame: 18,
            next: "oldnew_idle20",
            operations: &[MonsterOp::Action("oldnew:oldnew_idle1")],
        },
    ),
    (
        "oldnew_idle20",
        MonsterFrameLine {
            frame: 19,
            next: "oldnew_idle21",
            operations: &[MonsterOp::Action("oldnew:oldnew_idle1")],
        },
    ),
    (
        "oldnew_idle21",
        MonsterFrameLine {
            frame: 20,
            next: "oldnew_idle22",
            operations: &[MonsterOp::Action("oldnew:oldnew_idle1")],
        },
    ),
    (
        "oldnew_idle22",
        MonsterFrameLine {
            frame: 21,
            next: "oldnew_idle23",
            operations: &[MonsterOp::Action("oldnew:oldnew_idle1")],
        },
    ),
    (
        "oldnew_idle23",
        MonsterFrameLine {
            frame: 22,
            next: "oldnew_idle24",
            operations: &[MonsterOp::Action("oldnew:oldnew_idle1")],
        },
    ),
    (
        "oldnew_idle24",
        MonsterFrameLine {
            frame: 23,
            next: "oldnew_idle25",
            operations: &[MonsterOp::Action("oldnew:oldnew_idle1")],
        },
    ),
    (
        "oldnew_idle25",
        MonsterFrameLine {
            frame: 24,
            next: "oldnew_idle26",
            operations: &[MonsterOp::Action("oldnew:oldnew_idle1")],
        },
    ),
    (
        "oldnew_idle26",
        MonsterFrameLine {
            frame: 25,
            next: "oldnew_idle27",
            operations: &[MonsterOp::Action("oldnew:oldnew_idle1")],
        },
    ),
    (
        "oldnew_idle27",
        MonsterFrameLine {
            frame: 26,
            next: "oldnew_idle28",
            operations: &[MonsterOp::Action("oldnew:oldnew_idle1")],
        },
    ),
    (
        "oldnew_idle28",
        MonsterFrameLine {
            frame: 27,
            next: "oldnew_idle29",
            operations: &[MonsterOp::Action("oldnew:oldnew_idle1")],
        },
    ),
    (
        "oldnew_idle29",
        MonsterFrameLine {
            frame: 28,
            next: "oldnew_idle30",
            operations: &[MonsterOp::Action("oldnew:oldnew_idle1")],
        },
    ),
    (
        "oldnew_idle30",
        MonsterFrameLine {
            frame: 29,
            next: "oldnew_idle31",
            operations: &[MonsterOp::Action("oldnew:oldnew_idle1")],
        },
    ),
    (
        "oldnew_idle31",
        MonsterFrameLine {
            frame: 30,
            next: "oldnew_idle32",
            operations: &[MonsterOp::Action("oldnew:oldnew_idle1")],
        },
    ),
    (
        "oldnew_idle32",
        MonsterFrameLine {
            frame: 31,
            next: "oldnew_idle33",
            operations: &[MonsterOp::Action("oldnew:oldnew_idle1")],
        },
    ),
    (
        "oldnew_idle33",
        MonsterFrameLine {
            frame: 32,
            next: "oldnew_idle34",
            operations: &[MonsterOp::Action("oldnew:oldnew_idle1")],
        },
    ),
    (
        "oldnew_idle34",
        MonsterFrameLine {
            frame: 33,
            next: "oldnew_idle35",
            operations: &[MonsterOp::Action("oldnew:oldnew_idle1")],
        },
    ),
    (
        "oldnew_idle35",
        MonsterFrameLine {
            frame: 34,
            next: "oldnew_idle36",
            operations: &[MonsterOp::Action("oldnew:oldnew_idle1")],
        },
    ),
    (
        "oldnew_idle36",
        MonsterFrameLine {
            frame: 35,
            next: "oldnew_idle37",
            operations: &[MonsterOp::Action("oldnew:oldnew_idle1")],
        },
    ),
    (
        "oldnew_idle37",
        MonsterFrameLine {
            frame: 36,
            next: "oldnew_idle38",
            operations: &[MonsterOp::Action("oldnew:oldnew_idle1")],
        },
    ),
    (
        "oldnew_idle38",
        MonsterFrameLine {
            frame: 37,
            next: "oldnew_idle39",
            operations: &[MonsterOp::Action("oldnew:oldnew_idle1")],
        },
    ),
    (
        "oldnew_idle39",
        MonsterFrameLine {
            frame: 38,
            next: "oldnew_idle40",
            operations: &[MonsterOp::Action("oldnew:oldnew_idle1")],
        },
    ),
    (
        "oldnew_idle40",
        MonsterFrameLine {
            frame: 39,
            next: "oldnew_idle41",
            operations: &[MonsterOp::Action("oldnew:oldnew_idle1")],
        },
    ),
    (
        "oldnew_idle41",
        MonsterFrameLine {
            frame: 40,
            next: "oldnew_idle42",
            operations: &[MonsterOp::Action("oldnew:oldnew_idle1")],
        },
    ),
    (
        "oldnew_idle42",
        MonsterFrameLine {
            frame: 41,
            next: "oldnew_idle43",
            operations: &[MonsterOp::Action("oldnew:oldnew_idle1")],
        },
    ),
    (
        "oldnew_idle43",
        MonsterFrameLine {
            frame: 42,
            next: "oldnew_idle44",
            operations: &[MonsterOp::Action("oldnew:oldnew_idle1")],
        },
    ),
    (
        "oldnew_idle44",
        MonsterFrameLine {
            frame: 43,
            next: "oldnew_idle45",
            operations: &[MonsterOp::Action("oldnew:oldnew_idle1")],
        },
    ),
    (
        "oldnew_idle45",
        MonsterFrameLine {
            frame: 44,
            next: "oldnew_idle46",
            operations: &[MonsterOp::Action("oldnew:oldnew_idle1")],
        },
    ),
    (
        "oldnew_idle46",
        MonsterFrameLine {
            frame: 45,
            next: "oldnew_idle1",
            operations: &[MonsterOp::Action("oldnew:oldnew_idle1")],
        },
    ),
    (
        "oldnew_walk1",
        MonsterFrameLine {
            frame: 0,
            next: "oldnew_walk2",
            operations: &[MonsterOp::Action("oldnew:oldnew_walk1")],
        },
    ),
    (
        "oldnew_walk2",
        MonsterFrameLine {
            frame: 1,
            next: "oldnew_walk3",
            operations: &[MonsterOp::Action("oldnew:oldnew_walk2")],
        },
    ),
    (
        "oldnew_walk3",
        MonsterFrameLine {
            frame: 2,
            next: "oldnew_walk4",
            operations: &[MonsterOp::Action("oldnew:oldnew_walk2")],
        },
    ),
    (
        "oldnew_walk4",
        MonsterFrameLine {
            frame: 3,
            next: "oldnew_walk5",
            operations: &[MonsterOp::Action("oldnew:oldnew_walk2")],
        },
    ),
    (
        "oldnew_walk5",
        MonsterFrameLine {
            frame: 4,
            next: "oldnew_walk6",
            operations: &[MonsterOp::Action("oldnew:oldnew_walk2")],
        },
    ),
    (
        "oldnew_walk6",
        MonsterFrameLine {
            frame: 5,
            next: "oldnew_walk7",
            operations: &[MonsterOp::Action("oldnew:oldnew_walk2")],
        },
    ),
    (
        "oldnew_walk7",
        MonsterFrameLine {
            frame: 6,
            next: "oldnew_walk8",
            operations: &[MonsterOp::Action("oldnew:oldnew_walk2")],
        },
    ),
    (
        "oldnew_walk8",
        MonsterFrameLine {
            frame: 7,
            next: "oldnew_walk9",
            operations: &[MonsterOp::Action("oldnew:oldnew_walk2")],
        },
    ),
    (
        "oldnew_walk9",
        MonsterFrameLine {
            frame: 8,
            next: "oldnew_walk10",
            operations: &[MonsterOp::Action("oldnew:oldnew_walk2")],
        },
    ),
    (
        "oldnew_walk10",
        MonsterFrameLine {
            frame: 9,
            next: "oldnew_walk11",
            operations: &[MonsterOp::Action("oldnew:oldnew_walk2")],
        },
    ),
    (
        "oldnew_walk11",
        MonsterFrameLine {
            frame: 10,
            next: "oldnew_walk12",
            operations: &[MonsterOp::Action("oldnew:oldnew_walk2")],
        },
    ),
    (
        "oldnew_walk12",
        MonsterFrameLine {
            frame: 11,
            next: "oldnew_walk13",
            operations: &[MonsterOp::Action("oldnew:oldnew_walk2")],
        },
    ),
    (
        "oldnew_walk13",
        MonsterFrameLine {
            frame: 12,
            next: "oldnew_walk14",
            operations: &[MonsterOp::Action("oldnew:oldnew_walk2")],
        },
    ),
    (
        "oldnew_walk14",
        MonsterFrameLine {
            frame: 13,
            next: "oldnew_walk15",
            operations: &[MonsterOp::Action("oldnew:oldnew_walk14")],
        },
    ),
    (
        "oldnew_walk15",
        MonsterFrameLine {
            frame: 14,
            next: "oldnew_walk16",
            operations: &[MonsterOp::Action("oldnew:oldnew_walk2")],
        },
    ),
    (
        "oldnew_walk16",
        MonsterFrameLine {
            frame: 15,
            next: "oldnew_walk17",
            operations: &[MonsterOp::Action("oldnew:oldnew_walk2")],
        },
    ),
    (
        "oldnew_walk17",
        MonsterFrameLine {
            frame: 16,
            next: "oldnew_walk18",
            operations: &[MonsterOp::Action("oldnew:oldnew_walk2")],
        },
    ),
    (
        "oldnew_walk18",
        MonsterFrameLine {
            frame: 17,
            next: "oldnew_walk19",
            operations: &[MonsterOp::Action("oldnew:oldnew_walk2")],
        },
    ),
    (
        "oldnew_walk19",
        MonsterFrameLine {
            frame: 18,
            next: "oldnew_walk20",
            operations: &[MonsterOp::Action("oldnew:oldnew_walk2")],
        },
    ),
    (
        "oldnew_walk20",
        MonsterFrameLine {
            frame: 19,
            next: "oldnew_walk21",
            operations: &[MonsterOp::Action("oldnew:oldnew_walk2")],
        },
    ),
    (
        "oldnew_walk21",
        MonsterFrameLine {
            frame: 20,
            next: "oldnew_walk22",
            operations: &[MonsterOp::Action("oldnew:oldnew_walk21")],
        },
    ),
    (
        "oldnew_walk22",
        MonsterFrameLine {
            frame: 21,
            next: "oldnew_walk23",
            operations: &[MonsterOp::Action("oldnew:oldnew_walk22")],
        },
    ),
    (
        "oldnew_walk23",
        MonsterFrameLine {
            frame: 22,
            next: "oldnew_walk24",
            operations: &[MonsterOp::Action("oldnew:oldnew_walk23")],
        },
    ),
    (
        "oldnew_walk24",
        MonsterFrameLine {
            frame: 23,
            next: "oldnew_walk25",
            operations: &[MonsterOp::Action("oldnew:oldnew_walk24")],
        },
    ),
    (
        "oldnew_walk25",
        MonsterFrameLine {
            frame: 24,
            next: "oldnew_walk26",
            operations: &[MonsterOp::Action("oldnew:oldnew_walk25")],
        },
    ),
    (
        "oldnew_walk26",
        MonsterFrameLine {
            frame: 25,
            next: "oldnew_walk27",
            operations: &[MonsterOp::Action("oldnew:oldnew_walk2")],
        },
    ),
    (
        "oldnew_walk27",
        MonsterFrameLine {
            frame: 26,
            next: "oldnew_walk28",
            operations: &[MonsterOp::Action("oldnew:oldnew_walk2")],
        },
    ),
    (
        "oldnew_walk28",
        MonsterFrameLine {
            frame: 27,
            next: "oldnew_walk29",
            operations: &[MonsterOp::Action("oldnew:oldnew_walk2")],
        },
    ),
    (
        "oldnew_walk29",
        MonsterFrameLine {
            frame: 28,
            next: "oldnew_walk30",
            operations: &[MonsterOp::Action("oldnew:oldnew_walk14")],
        },
    ),
    (
        "oldnew_walk30",
        MonsterFrameLine {
            frame: 29,
            next: "oldnew_walk31",
            operations: &[MonsterOp::Action("oldnew:oldnew_walk2")],
        },
    ),
    (
        "oldnew_walk31",
        MonsterFrameLine {
            frame: 30,
            next: "oldnew_walk32",
            operations: &[MonsterOp::Action("oldnew:oldnew_walk2")],
        },
    ),
    (
        "oldnew_walk32",
        MonsterFrameLine {
            frame: 31,
            next: "oldnew_walk33",
            operations: &[MonsterOp::Action("oldnew:oldnew_walk2")],
        },
    ),
    (
        "oldnew_walk33",
        MonsterFrameLine {
            frame: 32,
            next: "oldnew_walk34",
            operations: &[MonsterOp::Action("oldnew:oldnew_walk2")],
        },
    ),
    (
        "oldnew_walk34",
        MonsterFrameLine {
            frame: 33,
            next: "oldnew_walk35",
            operations: &[MonsterOp::Action("oldnew:oldnew_walk2")],
        },
    ),
    (
        "oldnew_walk35",
        MonsterFrameLine {
            frame: 34,
            next: "oldnew_walk36",
            operations: &[MonsterOp::Action("oldnew:oldnew_walk2")],
        },
    ),
    (
        "oldnew_walk36",
        MonsterFrameLine {
            frame: 35,
            next: "oldnew_walk37",
            operations: &[MonsterOp::Action("oldnew:oldnew_walk36")],
        },
    ),
    (
        "oldnew_walk37",
        MonsterFrameLine {
            frame: 36,
            next: "oldnew_walk38",
            operations: &[MonsterOp::Action("oldnew:oldnew_walk37")],
        },
    ),
    (
        "oldnew_walk38",
        MonsterFrameLine {
            frame: 37,
            next: "oldnew_walk39",
            operations: &[MonsterOp::Action("oldnew:oldnew_walk38")],
        },
    ),
    (
        "oldnew_walk39",
        MonsterFrameLine {
            frame: 38,
            next: "oldnew_walk40",
            operations: &[MonsterOp::Action("oldnew:oldnew_walk39")],
        },
    ),
    (
        "oldnew_walk40",
        MonsterFrameLine {
            frame: 39,
            next: "oldnew_walk41",
            operations: &[MonsterOp::Action("oldnew:oldnew_walk40")],
        },
    ),
    (
        "oldnew_walk41",
        MonsterFrameLine {
            frame: 40,
            next: "oldnew_walk42",
            operations: &[MonsterOp::Action("oldnew:oldnew_walk2")],
        },
    ),
    (
        "oldnew_walk42",
        MonsterFrameLine {
            frame: 41,
            next: "oldnew_walk43",
            operations: &[MonsterOp::Action("oldnew:oldnew_walk2")],
        },
    ),
    (
        "oldnew_walk43",
        MonsterFrameLine {
            frame: 42,
            next: "oldnew_walk44",
            operations: &[MonsterOp::Action("oldnew:oldnew_walk2")],
        },
    ),
    (
        "oldnew_walk44",
        MonsterFrameLine {
            frame: 43,
            next: "oldnew_walk45",
            operations: &[MonsterOp::Action("oldnew:oldnew_walk14")],
        },
    ),
    (
        "oldnew_walk45",
        MonsterFrameLine {
            frame: 44,
            next: "oldnew_walk46",
            operations: &[MonsterOp::Action("oldnew:oldnew_walk45")],
        },
    ),
    (
        "oldnew_walk46",
        MonsterFrameLine {
            frame: 45,
            next: "oldnew_walk1",
            operations: &[MonsterOp::Action("oldnew:oldnew_walk2")],
        },
    ),
    (
        "oldnew_thrash1",
        MonsterFrameLine {
            frame: 46,
            next: "oldnew_thrash2",
            operations: &[],
        },
    ),
    (
        "oldnew_thrash2",
        MonsterFrameLine {
            frame: 47,
            next: "oldnew_thrash3",
            operations: &[],
        },
    ),
    (
        "oldnew_thrash3",
        MonsterFrameLine {
            frame: 48,
            next: "oldnew_thrash4",
            operations: &[],
        },
    ),
    (
        "oldnew_thrash4",
        MonsterFrameLine {
            frame: 49,
            next: "oldnew_thrash5",
            operations: &[MonsterOp::Action("oldnew:oldnew_thrash4")],
        },
    ),
    (
        "oldnew_thrash5",
        MonsterFrameLine {
            frame: 50,
            next: "oldnew_thrash6",
            operations: &[],
        },
    ),
    (
        "oldnew_thrash6",
        MonsterFrameLine {
            frame: 51,
            next: "oldnew_thrash7",
            operations: &[],
        },
    ),
    (
        "oldnew_thrash7",
        MonsterFrameLine {
            frame: 52,
            next: "oldnew_thrash8",
            operations: &[MonsterOp::Action("oldnew:oldnew_thrash4")],
        },
    ),
    (
        "oldnew_thrash8",
        MonsterFrameLine {
            frame: 53,
            next: "oldnew_thrash9",
            operations: &[],
        },
    ),
    (
        "oldnew_thrash9",
        MonsterFrameLine {
            frame: 54,
            next: "oldnew_thrash10",
            operations: &[],
        },
    ),
    (
        "oldnew_thrash10",
        MonsterFrameLine {
            frame: 55,
            next: "oldnew_thrash11",
            operations: &[],
        },
    ),
    (
        "oldnew_thrash11",
        MonsterFrameLine {
            frame: 56,
            next: "oldnew_thrash12",
            operations: &[MonsterOp::Action("oldnew:oldnew_thrash4")],
        },
    ),
    (
        "oldnew_thrash12",
        MonsterFrameLine {
            frame: 57,
            next: "oldnew_thrash13",
            operations: &[],
        },
    ),
    (
        "oldnew_thrash13",
        MonsterFrameLine {
            frame: 58,
            next: "oldnew_thrash14",
            operations: &[],
        },
    ),
    (
        "oldnew_thrash14",
        MonsterFrameLine {
            frame: 59,
            next: "oldnew_thrash15",
            operations: &[MonsterOp::Action("oldnew:oldnew_thrash14")],
        },
    ),
    (
        "oldnew_thrash15",
        MonsterFrameLine {
            frame: 60,
            next: "oldnew_walk1",
            operations: &[MonsterOp::Action("oldnew:oldnew_thrash15")],
        },
    ),
    (
        "oldnew_death1",
        MonsterFrameLine {
            frame: 46,
            next: "oldnew_death2",
            operations: &[MonsterOp::Action("oldnew:oldnew_death1")],
        },
    ),
    (
        "oldnew_death2",
        MonsterFrameLine {
            frame: 47,
            next: "oldnew_death3",
            operations: &[],
        },
    ),
    (
        "oldnew_death3",
        MonsterFrameLine {
            frame: 48,
            next: "oldnew_death4",
            operations: &[],
        },
    ),
    (
        "oldnew_death4",
        MonsterFrameLine {
            frame: 49,
            next: "oldnew_death5",
            operations: &[MonsterOp::Action("oldnew:oldnew_thrash4")],
        },
    ),
    (
        "oldnew_death5",
        MonsterFrameLine {
            frame: 50,
            next: "oldnew_death6",
            operations: &[],
        },
    ),
    (
        "oldnew_death6",
        MonsterFrameLine {
            frame: 51,
            next: "oldnew_death7",
            operations: &[],
        },
    ),
    (
        "oldnew_death7",
        MonsterFrameLine {
            frame: 52,
            next: "oldnew_death8",
            operations: &[MonsterOp::Action("oldnew:oldnew_thrash4")],
        },
    ),
    (
        "oldnew_death8",
        MonsterFrameLine {
            frame: 53,
            next: "oldnew_death9",
            operations: &[],
        },
    ),
    (
        "oldnew_death9",
        MonsterFrameLine {
            frame: 54,
            next: "oldnew_death10",
            operations: &[],
        },
    ),
    (
        "oldnew_death10",
        MonsterFrameLine {
            frame: 55,
            next: "oldnew_death11",
            operations: &[MonsterOp::Action("oldnew:oldnew_thrash4")],
        },
    ),
    (
        "oldnew_death11",
        MonsterFrameLine {
            frame: 56,
            next: "oldnew_death12",
            operations: &[],
        },
    ),
    (
        "oldnew_death12",
        MonsterFrameLine {
            frame: 57,
            next: "oldnew_death13",
            operations: &[],
        },
    ),
    (
        "oldnew_death13",
        MonsterFrameLine {
            frame: 58,
            next: "oldnew_death14",
            operations: &[],
        },
    ),
    (
        "oldnew_death14",
        MonsterFrameLine {
            frame: 59,
            next: "oldnew_death15",
            operations: &[],
        },
    ),
    (
        "oldnew_death15",
        MonsterFrameLine {
            frame: 60,
            next: "oldnew_death16",
            operations: &[MonsterOp::Action("oldnew:oldnew_death15")],
        },
    ),
    (
        "oldnew_death16",
        MonsterFrameLine {
            frame: 61,
            next: "oldnew_death17",
            operations: &[MonsterOp::Action("oldnew:oldnew_death16")],
        },
    ),
    (
        "oldnew_death17",
        MonsterFrameLine {
            frame: 62,
            next: "oldnew_death18",
            operations: &[MonsterOp::Action("oldnew:oldnew_death17")],
        },
    ),
    (
        "oldnew_death18",
        MonsterFrameLine {
            frame: 63,
            next: "oldnew_death19",
            operations: &[MonsterOp::Action("oldnew:oldnew_death18")],
        },
    ),
    (
        "oldnew_death19",
        MonsterFrameLine {
            frame: 64,
            next: "oldnew_death20",
            operations: &[MonsterOp::Action("oldnew:oldnew_death19")],
        },
    ),
    (
        "oldnew_death20",
        MonsterFrameLine {
            frame: 65,
            next: "oldnew_death20",
            operations: &[MonsterOp::Action("oldnew:oldnew_death20")],
        },
    ),
];

/// Lookup a frame by name in `OLDNEW_FRAMES`.
pub fn oldnew_frame(name: &str) -> Option<&'static MonsterFrameLine> {
    OLDNEW_FRAMES
        .iter()
        .find(|(entry, _)| entry == &name)
        .map(|(_, line)| line)
}

/// Generated frames from `src/content/q1/addons/monsters/heavy/tables/mg3_lavaman.ts`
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
            operations: &[],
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
            operations: &[],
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
            operations: &[],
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
            operations: &[],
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
            operations: &[],
        },
    ),
    (
        "lavaman_fire16",
        MonsterFrameLine {
            frame: 72,
            next: "lavaman_fire17",
            operations: &[],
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
            operations: &[],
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
            operations: &[MonsterOp::Sound {
                path: "boss1/pain.wav",
                channel: "voice",
                attenuation: 1,
                comparison: "less",
                chance: -1.0,
            }],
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
            operations: &[MonsterOp::Action("mg3_lavaman:lavaman_death9")],
        },
    ),
    (
        "lavaman_death10",
        MonsterFrameLine {
            frame: 56,
            next: "lavaman_death10",
            operations: &[MonsterOp::Action("mg3_lavaman:lavaman_death10")],
        },
    ),
];

/// Lookup a frame by name in `LAVAMAN_FRAMES`.
pub fn lavaman_frame(name: &str) -> Option<&'static MonsterFrameLine> {
    LAVAMAN_FRAMES
        .iter()
        .find(|(entry, _)| entry == &name)
        .map(|(_, line)| line)
}

/// Generated frames from `src/content/q1/addons/monsters/heavy/tables/mg3_rknight.ts`
pub const RKNIGHT_FRAMES: &[(&str, MonsterFrameLine)] = &[
    (
        "rknight_stand1",
        MonsterFrameLine {
            frame: 0,
            next: "rknight_stand2",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "rknight_stand2",
        MonsterFrameLine {
            frame: 1,
            next: "rknight_stand3",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "rknight_stand3",
        MonsterFrameLine {
            frame: 2,
            next: "rknight_stand4",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "rknight_stand4",
        MonsterFrameLine {
            frame: 3,
            next: "rknight_stand5",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "rknight_stand5",
        MonsterFrameLine {
            frame: 4,
            next: "rknight_stand6",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "rknight_stand6",
        MonsterFrameLine {
            frame: 5,
            next: "rknight_stand7",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "rknight_stand7",
        MonsterFrameLine {
            frame: 6,
            next: "rknight_stand8",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "rknight_stand8",
        MonsterFrameLine {
            frame: 7,
            next: "rknight_stand9",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "rknight_stand9",
        MonsterFrameLine {
            frame: 8,
            next: "rknight_stand1",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "rknight_walk1",
        MonsterFrameLine {
            frame: 9,
            next: "rknight_walk2",
            operations: &[
                MonsterOp::Action("rk_idle_sound"),
                MonsterOp::Ai {
                    mode: "walk",
                    distance: 2,
                },
            ],
        },
    ),
    (
        "rknight_walk2",
        MonsterFrameLine {
            frame: 10,
            next: "rknight_walk3",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 5,
            }],
        },
    ),
    (
        "rknight_walk3",
        MonsterFrameLine {
            frame: 11,
            next: "rknight_walk4",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 5,
            }],
        },
    ),
    (
        "rknight_walk4",
        MonsterFrameLine {
            frame: 12,
            next: "rknight_walk5",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 4,
            }],
        },
    ),
    (
        "rknight_walk5",
        MonsterFrameLine {
            frame: 13,
            next: "rknight_walk6",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 4,
            }],
        },
    ),
    (
        "rknight_walk6",
        MonsterFrameLine {
            frame: 14,
            next: "rknight_walk7",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 2,
            }],
        },
    ),
    (
        "rknight_walk7",
        MonsterFrameLine {
            frame: 15,
            next: "rknight_walk8",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 2,
            }],
        },
    ),
    (
        "rknight_walk8",
        MonsterFrameLine {
            frame: 16,
            next: "rknight_walk9",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 3,
            }],
        },
    ),
    (
        "rknight_walk9",
        MonsterFrameLine {
            frame: 17,
            next: "rknight_walk10",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 3,
            }],
        },
    ),
    (
        "rknight_walk10",
        MonsterFrameLine {
            frame: 18,
            next: "rknight_walk11",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 4,
            }],
        },
    ),
    (
        "rknight_walk11",
        MonsterFrameLine {
            frame: 19,
            next: "rknight_walk12",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 3,
            }],
        },
    ),
    (
        "rknight_walk12",
        MonsterFrameLine {
            frame: 20,
            next: "rknight_walk13",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 4,
            }],
        },
    ),
    (
        "rknight_walk13",
        MonsterFrameLine {
            frame: 21,
            next: "rknight_walk14",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 6,
            }],
        },
    ),
    (
        "rknight_walk14",
        MonsterFrameLine {
            frame: 22,
            next: "rknight_walk15",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 2,
            }],
        },
    ),
    (
        "rknight_walk15",
        MonsterFrameLine {
            frame: 23,
            next: "rknight_walk16",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 2,
            }],
        },
    ),
    (
        "rknight_walk16",
        MonsterFrameLine {
            frame: 24,
            next: "rknight_walk17",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 4,
            }],
        },
    ),
    (
        "rknight_walk17",
        MonsterFrameLine {
            frame: 25,
            next: "rknight_walk18",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 3,
            }],
        },
    ),
    (
        "rknight_walk18",
        MonsterFrameLine {
            frame: 26,
            next: "rknight_walk19",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 3,
            }],
        },
    ),
    (
        "rknight_walk19",
        MonsterFrameLine {
            frame: 27,
            next: "rknight_walk20",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 3,
            }],
        },
    ),
    (
        "rknight_walk20",
        MonsterFrameLine {
            frame: 28,
            next: "rknight_walk1",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 2,
            }],
        },
    ),
    (
        "rknight_runb1",
        MonsterFrameLine {
            frame: 9,
            next: "rknight_runb2",
            operations: &[
                MonsterOp::Action("rk_idle_sound"),
                MonsterOp::Ai {
                    mode: "run",
                    distance: 2,
                },
            ],
        },
    ),
    (
        "rknight_runb2",
        MonsterFrameLine {
            frame: 10,
            next: "rknight_runb3",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 5,
            }],
        },
    ),
    (
        "rknight_runb3",
        MonsterFrameLine {
            frame: 11,
            next: "rknight_runb4",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 5,
            }],
        },
    ),
    (
        "rknight_runb4",
        MonsterFrameLine {
            frame: 12,
            next: "rknight_runb5",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 4,
            }],
        },
    ),
    (
        "rknight_runb5",
        MonsterFrameLine {
            frame: 13,
            next: "rknight_runb6",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 4,
            }],
        },
    ),
    (
        "rknight_runb6",
        MonsterFrameLine {
            frame: 14,
            next: "rknight_runb7",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 2,
            }],
        },
    ),
    (
        "rknight_runb7",
        MonsterFrameLine {
            frame: 15,
            next: "rknight_runb8",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 2,
            }],
        },
    ),
    (
        "rknight_runb8",
        MonsterFrameLine {
            frame: 16,
            next: "rknight_runb9",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 3,
            }],
        },
    ),
    (
        "rknight_runb9",
        MonsterFrameLine {
            frame: 17,
            next: "rknight_runb10",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 3,
            }],
        },
    ),
    (
        "rknight_runb10",
        MonsterFrameLine {
            frame: 18,
            next: "rknight_runb11",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 4,
            }],
        },
    ),
    (
        "rknight_runb11",
        MonsterFrameLine {
            frame: 19,
            next: "rknight_runb12",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 3,
            }],
        },
    ),
    (
        "rknight_runb12",
        MonsterFrameLine {
            frame: 20,
            next: "rknight_runb13",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 4,
            }],
        },
    ),
    (
        "rknight_runb13",
        MonsterFrameLine {
            frame: 21,
            next: "rknight_runb14",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 6,
            }],
        },
    ),
    (
        "rknight_runb14",
        MonsterFrameLine {
            frame: 22,
            next: "rknight_runb15",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 2,
            }],
        },
    ),
    (
        "rknight_runb15",
        MonsterFrameLine {
            frame: 23,
            next: "rknight_runb16",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 2,
            }],
        },
    ),
    (
        "rknight_runb16",
        MonsterFrameLine {
            frame: 24,
            next: "rknight_runb17",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 4,
            }],
        },
    ),
    (
        "rknight_runb17",
        MonsterFrameLine {
            frame: 25,
            next: "rknight_runb18",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 3,
            }],
        },
    ),
    (
        "rknight_runb18",
        MonsterFrameLine {
            frame: 26,
            next: "rknight_runb19",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 3,
            }],
        },
    ),
    (
        "rknight_runb19",
        MonsterFrameLine {
            frame: 27,
            next: "rknight_runb20",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 3,
            }],
        },
    ),
    (
        "rknight_runb20",
        MonsterFrameLine {
            frame: 28,
            next: "rknight_runb1",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 2,
            }],
        },
    ),
    (
        "rknight_run1",
        MonsterFrameLine {
            frame: 29,
            next: "rknight_run2",
            operations: &[
                MonsterOp::Action("rk_idle_sound"),
                MonsterOp::Ai {
                    mode: "run",
                    distance: 20,
                },
            ],
        },
    ),
    (
        "rknight_run2",
        MonsterFrameLine {
            frame: 30,
            next: "rknight_run3",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 25,
            }],
        },
    ),
    (
        "rknight_run3",
        MonsterFrameLine {
            frame: 31,
            next: "rknight_run4",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 18,
            }],
        },
    ),
    (
        "rknight_run4",
        MonsterFrameLine {
            frame: 32,
            next: "rknight_run5",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 16,
            }],
        },
    ),
    (
        "rknight_run5",
        MonsterFrameLine {
            frame: 33,
            next: "rknight_run6",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 14,
            }],
        },
    ),
    (
        "rknight_run6",
        MonsterFrameLine {
            frame: 34,
            next: "rknight_run7",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 25,
            }],
        },
    ),
    (
        "rknight_run7",
        MonsterFrameLine {
            frame: 35,
            next: "rknight_run8",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 21,
            }],
        },
    ),
    (
        "rknight_run8",
        MonsterFrameLine {
            frame: 36,
            next: "rknight_run1",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 13,
            }],
        },
    ),
    (
        "rknight_pain1",
        MonsterFrameLine {
            frame: 37,
            next: "rknight_pain2",
            operations: &[MonsterOp::Action("rknight_pain_sound")],
        },
    ),
    (
        "rknight_pain2",
        MonsterFrameLine {
            frame: 38,
            next: "rknight_pain3",
            operations: &[],
        },
    ),
    (
        "rknight_pain3",
        MonsterFrameLine {
            frame: 39,
            next: "rknight_pain4",
            operations: &[],
        },
    ),
    (
        "rknight_pain4",
        MonsterFrameLine {
            frame: 40,
            next: "rknight_pain5",
            operations: &[],
        },
    ),
    (
        "rknight_pain5",
        MonsterFrameLine {
            frame: 41,
            next: "rknight_run",
            operations: &[],
        },
    ),
    (
        "rknight_die1",
        MonsterFrameLine {
            frame: 42,
            next: "rknight_die2",
            operations: &[MonsterOp::Ai {
                mode: "forward",
                distance: 10,
            }],
        },
    ),
    (
        "rknight_die2",
        MonsterFrameLine {
            frame: 43,
            next: "rknight_die3",
            operations: &[MonsterOp::Ai {
                mode: "forward",
                distance: 8,
            }],
        },
    ),
    (
        "rknight_die3",
        MonsterFrameLine {
            frame: 44,
            next: "rknight_die4",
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
        "rknight_die4",
        MonsterFrameLine {
            frame: 45,
            next: "rknight_die5",
            operations: &[],
        },
    ),
    (
        "rknight_die5",
        MonsterFrameLine {
            frame: 46,
            next: "rknight_die6",
            operations: &[],
        },
    ),
    (
        "rknight_die6",
        MonsterFrameLine {
            frame: 47,
            next: "rknight_die7",
            operations: &[],
        },
    ),
    (
        "rknight_die7",
        MonsterFrameLine {
            frame: 48,
            next: "rknight_die8",
            operations: &[],
        },
    ),
    (
        "rknight_die8",
        MonsterFrameLine {
            frame: 49,
            next: "rknight_die9",
            operations: &[MonsterOp::Ai {
                mode: "forward",
                distance: 10,
            }],
        },
    ),
    (
        "rknight_die9",
        MonsterFrameLine {
            frame: 50,
            next: "rknight_die10",
            operations: &[MonsterOp::Ai {
                mode: "forward",
                distance: 11,
            }],
        },
    ),
    (
        "rknight_die10",
        MonsterFrameLine {
            frame: 51,
            next: "rknight_die11",
            operations: &[],
        },
    ),
    (
        "rknight_die11",
        MonsterFrameLine {
            frame: 52,
            next: "rknight_die12",
            operations: &[],
        },
    ),
    (
        "rknight_die12",
        MonsterFrameLine {
            frame: 53,
            next: "rknight_die12",
            operations: &[],
        },
    ),
    (
        "rknight_dieb1",
        MonsterFrameLine {
            frame: 54,
            next: "rknight_dieb2",
            operations: &[],
        },
    ),
    (
        "rknight_dieb2",
        MonsterFrameLine {
            frame: 55,
            next: "rknight_dieb3",
            operations: &[],
        },
    ),
    (
        "rknight_dieb3",
        MonsterFrameLine {
            frame: 56,
            next: "rknight_dieb4",
            operations: &[MonsterOp::Solid],
        },
    ),
    (
        "rknight_dieb4",
        MonsterFrameLine {
            frame: 57,
            next: "rknight_dieb5",
            operations: &[],
        },
    ),
    (
        "rknight_dieb5",
        MonsterFrameLine {
            frame: 58,
            next: "rknight_dieb6",
            operations: &[],
        },
    ),
    (
        "rknight_dieb6",
        MonsterFrameLine {
            frame: 59,
            next: "rknight_dieb7",
            operations: &[],
        },
    ),
    (
        "rknight_dieb7",
        MonsterFrameLine {
            frame: 60,
            next: "rknight_dieb8",
            operations: &[],
        },
    ),
    (
        "rknight_dieb8",
        MonsterFrameLine {
            frame: 61,
            next: "rknight_dieb9",
            operations: &[],
        },
    ),
    (
        "rknight_dieb9",
        MonsterFrameLine {
            frame: 62,
            next: "rknight_dieb9",
            operations: &[],
        },
    ),
    (
        "rknight_magica1",
        MonsterFrameLine {
            frame: 79,
            next: "rknight_magica2",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "rknight_magica2",
        MonsterFrameLine {
            frame: 80,
            next: "rknight_magica3",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "rknight_magica3",
        MonsterFrameLine {
            frame: 81,
            next: "rknight_magica4",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "rknight_magica4",
        MonsterFrameLine {
            frame: 82,
            next: "rknight_magica5",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "rknight_magica5",
        MonsterFrameLine {
            frame: 83,
            next: "rknight_magica6",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "rknight_magica6",
        MonsterFrameLine {
            frame: 84,
            next: "rknight_magica7",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "rknight_magica7",
        MonsterFrameLine {
            frame: 85,
            next: "rknight_magica8",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "rknight_magica8",
        MonsterFrameLine {
            frame: 86,
            next: "rknight_magica9",
            operations: &[MonsterOp::Action("mg3_rknight:rknight_magica8")],
        },
    ),
    (
        "rknight_magica9",
        MonsterFrameLine {
            frame: 87,
            next: "rknight_magica10",
            operations: &[MonsterOp::Action("mg3_rknight:rknight_magica9")],
        },
    ),
    (
        "rknight_magica10",
        MonsterFrameLine {
            frame: 88,
            next: "rknight_magica11",
            operations: &[MonsterOp::Action("mg3_rknight:rknight_magica10")],
        },
    ),
    (
        "rknight_magica11",
        MonsterFrameLine {
            frame: 89,
            next: "rknight_magica12",
            operations: &[MonsterOp::Action("mg3_rknight:rknight_magica11")],
        },
    ),
    (
        "rknight_magica12",
        MonsterFrameLine {
            frame: 90,
            next: "rknight_magica13",
            operations: &[MonsterOp::Action("mg3_rknight:rknight_magica12")],
        },
    ),
    (
        "rknight_magica13",
        MonsterFrameLine {
            frame: 91,
            next: "rknight_magica14",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "rknight_magica14",
        MonsterFrameLine {
            frame: 92,
            next: "rknight_run",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "rknight_magicb1",
        MonsterFrameLine {
            frame: 93,
            next: "rknight_magicb2",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "rknight_magicb2",
        MonsterFrameLine {
            frame: 94,
            next: "rknight_magicb3",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "rknight_magicb3",
        MonsterFrameLine {
            frame: 95,
            next: "rknight_magicb4",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "rknight_magicb4",
        MonsterFrameLine {
            frame: 96,
            next: "rknight_magicb5",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "rknight_magicb5",
        MonsterFrameLine {
            frame: 97,
            next: "rknight_magicb6",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "rknight_magicb6",
        MonsterFrameLine {
            frame: 98,
            next: "rknight_magicb7",
            operations: &[MonsterOp::Action("mg3_rknight:rknight_magicb6")],
        },
    ),
    (
        "rknight_magicb7",
        MonsterFrameLine {
            frame: 99,
            next: "rknight_magicb8",
            operations: &[MonsterOp::Action("mg3_rknight:rknight_magicb7")],
        },
    ),
    (
        "rknight_magicb8",
        MonsterFrameLine {
            frame: 100,
            next: "rknight_magicb9",
            operations: &[MonsterOp::Action("mg3_rknight:rknight_magicb8")],
        },
    ),
    (
        "rknight_magicb9",
        MonsterFrameLine {
            frame: 101,
            next: "rknight_magicb10",
            operations: &[MonsterOp::Action("mg3_rknight:rknight_magicb9")],
        },
    ),
    (
        "rknight_magicb10",
        MonsterFrameLine {
            frame: 102,
            next: "rknight_magicb11",
            operations: &[MonsterOp::Action("mg3_rknight:rknight_magicb10")],
        },
    ),
    (
        "rknight_magicb11",
        MonsterFrameLine {
            frame: 103,
            next: "rknight_magicb12",
            operations: &[MonsterOp::Action("mg3_rknight:rknight_magicb11")],
        },
    ),
    (
        "rknight_magicb12",
        MonsterFrameLine {
            frame: 104,
            next: "rknight_magicb13",
            operations: &[MonsterOp::Action("mg3_rknight:rknight_magicb12")],
        },
    ),
    (
        "rknight_magicb13",
        MonsterFrameLine {
            frame: 105,
            next: "rknight_run",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "rknight_magicc1",
        MonsterFrameLine {
            frame: 155,
            next: "rknight_magicc2",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "rknight_magicc2",
        MonsterFrameLine {
            frame: 156,
            next: "rknight_magicc3",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "rknight_magicc3",
        MonsterFrameLine {
            frame: 157,
            next: "rknight_magicc4",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "rknight_magicc4",
        MonsterFrameLine {
            frame: 158,
            next: "rknight_magicc5",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "rknight_magicc5",
        MonsterFrameLine {
            frame: 159,
            next: "rknight_magicc6",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "rknight_magicc6",
        MonsterFrameLine {
            frame: 160,
            next: "rknight_magicc7",
            operations: &[MonsterOp::Action("mg3_rknight:rknight_magicc6")],
        },
    ),
    (
        "rknight_magicc7",
        MonsterFrameLine {
            frame: 161,
            next: "rknight_magicc8",
            operations: &[MonsterOp::Action("mg3_rknight:rknight_magicc7")],
        },
    ),
    (
        "rknight_magicc8",
        MonsterFrameLine {
            frame: 162,
            next: "rknight_magicc9",
            operations: &[MonsterOp::Action("mg3_rknight:rknight_magicc8")],
        },
    ),
    (
        "rknight_magicc9",
        MonsterFrameLine {
            frame: 163,
            next: "rknight_magicc10",
            operations: &[MonsterOp::Action("mg3_rknight:rknight_magicc9")],
        },
    ),
    (
        "rknight_magicc10",
        MonsterFrameLine {
            frame: 164,
            next: "rknight_magicc11",
            operations: &[MonsterOp::Action("mg3_rknight:rknight_magicc10")],
        },
    ),
    (
        "rknight_magicc11",
        MonsterFrameLine {
            frame: 165,
            next: "rknight_run",
            operations: &[MonsterOp::Action("mg3_rknight:rknight_magicc11")],
        },
    ),
    (
        "rknight_slice1",
        MonsterFrameLine {
            frame: 112,
            next: "rknight_slice2",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 9,
            }],
        },
    ),
    (
        "rknight_slice2",
        MonsterFrameLine {
            frame: 113,
            next: "rknight_slice3",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 6,
            }],
        },
    ),
    (
        "rknight_slice3",
        MonsterFrameLine {
            frame: 114,
            next: "rknight_slice4",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 13,
            }],
        },
    ),
    (
        "rknight_slice4",
        MonsterFrameLine {
            frame: 115,
            next: "rknight_slice5",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 4,
            }],
        },
    ),
    (
        "rknight_slice5",
        MonsterFrameLine {
            frame: 116,
            next: "rknight_slice6",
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
        "rknight_slice6",
        MonsterFrameLine {
            frame: 117,
            next: "rknight_slice7",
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
        "rknight_slice7",
        MonsterFrameLine {
            frame: 118,
            next: "rknight_slice8",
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
        "rknight_slice8",
        MonsterFrameLine {
            frame: 119,
            next: "rknight_slice9",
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
        "rknight_slice9",
        MonsterFrameLine {
            frame: 120,
            next: "rknight_slice10",
            operations: &[MonsterOp::Ai {
                mode: "melee",
                distance: 0,
            }],
        },
    ),
    (
        "rknight_slice10",
        MonsterFrameLine {
            frame: 121,
            next: "rknight_run",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 3,
            }],
        },
    ),
    (
        "rknight_smash1",
        MonsterFrameLine {
            frame: 122,
            next: "rknight_smash2",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 1,
            }],
        },
    ),
    (
        "rknight_smash2",
        MonsterFrameLine {
            frame: 123,
            next: "rknight_smash3",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 13,
            }],
        },
    ),
    (
        "rknight_smash3",
        MonsterFrameLine {
            frame: 124,
            next: "rknight_smash4",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 9,
            }],
        },
    ),
    (
        "rknight_smash4",
        MonsterFrameLine {
            frame: 125,
            next: "rknight_smash5",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 11,
            }],
        },
    ),
    (
        "rknight_smash5",
        MonsterFrameLine {
            frame: 126,
            next: "rknight_smash6",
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
        "rknight_smash6",
        MonsterFrameLine {
            frame: 127,
            next: "rknight_smash7",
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
        "rknight_smash7",
        MonsterFrameLine {
            frame: 128,
            next: "rknight_smash8",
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
        "rknight_smash8",
        MonsterFrameLine {
            frame: 129,
            next: "rknight_smash9",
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
        "rknight_smash9",
        MonsterFrameLine {
            frame: 130,
            next: "rknight_smash10",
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
        "rknight_smash10",
        MonsterFrameLine {
            frame: 131,
            next: "rknight_smash11",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 0,
            }],
        },
    ),
    (
        "rknight_smash11",
        MonsterFrameLine {
            frame: 132,
            next: "rknight_run",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 0,
            }],
        },
    ),
    (
        "rknight_watk1",
        MonsterFrameLine {
            frame: 133,
            next: "rknight_watk2",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 2,
            }],
        },
    ),
    (
        "rknight_watk2",
        MonsterFrameLine {
            frame: 134,
            next: "rknight_watk3",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 0,
            }],
        },
    ),
    (
        "rknight_watk3",
        MonsterFrameLine {
            frame: 135,
            next: "rknight_watk4",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 0,
            }],
        },
    ),
    (
        "rknight_watk4",
        MonsterFrameLine {
            frame: 136,
            next: "rknight_watk5",
            operations: &[MonsterOp::Ai {
                mode: "melee",
                distance: 0,
            }],
        },
    ),
    (
        "rknight_watk5",
        MonsterFrameLine {
            frame: 137,
            next: "rknight_watk6",
            operations: &[MonsterOp::Ai {
                mode: "melee",
                distance: 0,
            }],
        },
    ),
    (
        "rknight_watk6",
        MonsterFrameLine {
            frame: 138,
            next: "rknight_watk7",
            operations: &[MonsterOp::Ai {
                mode: "melee",
                distance: 0,
            }],
        },
    ),
    (
        "rknight_watk7",
        MonsterFrameLine {
            frame: 139,
            next: "rknight_watk8",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 1,
            }],
        },
    ),
    (
        "rknight_watk8",
        MonsterFrameLine {
            frame: 140,
            next: "rknight_watk9",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 4,
            }],
        },
    ),
    (
        "rknight_watk9",
        MonsterFrameLine {
            frame: 141,
            next: "rknight_watk10",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 5,
            }],
        },
    ),
    (
        "rknight_watk10",
        MonsterFrameLine {
            frame: 142,
            next: "rknight_watk11",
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
        "rknight_watk11",
        MonsterFrameLine {
            frame: 143,
            next: "rknight_watk12",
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
        "rknight_watk12",
        MonsterFrameLine {
            frame: 144,
            next: "rknight_watk13",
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
        "rknight_watk13",
        MonsterFrameLine {
            frame: 145,
            next: "rknight_watk14",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 0,
            }],
        },
    ),
    (
        "rknight_watk14",
        MonsterFrameLine {
            frame: 146,
            next: "rknight_watk15",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 0,
            }],
        },
    ),
    (
        "rknight_watk15",
        MonsterFrameLine {
            frame: 147,
            next: "rknight_watk16",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 0,
            }],
        },
    ),
    (
        "rknight_watk16",
        MonsterFrameLine {
            frame: 148,
            next: "rknight_watk17",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 1,
            }],
        },
    ),
    (
        "rknight_watk17",
        MonsterFrameLine {
            frame: 149,
            next: "rknight_watk18",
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
        "rknight_watk18",
        MonsterFrameLine {
            frame: 150,
            next: "rknight_watk19",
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
        "rknight_watk19",
        MonsterFrameLine {
            frame: 151,
            next: "rknight_watk20",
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
        "rknight_watk20",
        MonsterFrameLine {
            frame: 152,
            next: "rknight_watk21",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 6,
            }],
        },
    ),
    (
        "rknight_watk21",
        MonsterFrameLine {
            frame: 153,
            next: "rknight_watk22",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 7,
            }],
        },
    ),
    (
        "rknight_watk22",
        MonsterFrameLine {
            frame: 154,
            next: "rknight_run",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 3,
            }],
        },
    ),
];

/// Lookup a frame by name in `RKNIGHT_FRAMES`.
pub fn rknight_frame(name: &str) -> Option<&'static MonsterFrameLine> {
    RKNIGHT_FRAMES
        .iter()
        .find(|(entry, _)| entry == &name)
        .map(|(_, line)| line)
}

/// Generated frames from `src/content/q1/addons/monsters/heavy/tables/mg3_super_shambler.ts`
pub const SUPERSHAMBLER_FRAMES: &[(&str, MonsterFrameLine)] = &[
    (
        "supsham_stand1",
        MonsterFrameLine {
            frame: 0,
            next: "supsham_stand2",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "supsham_stand2",
        MonsterFrameLine {
            frame: 1,
            next: "supsham_stand3",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "supsham_stand3",
        MonsterFrameLine {
            frame: 2,
            next: "supsham_stand4",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "supsham_stand4",
        MonsterFrameLine {
            frame: 3,
            next: "supsham_stand5",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "supsham_stand5",
        MonsterFrameLine {
            frame: 4,
            next: "supsham_stand6",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "supsham_stand6",
        MonsterFrameLine {
            frame: 5,
            next: "supsham_stand7",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "supsham_stand7",
        MonsterFrameLine {
            frame: 6,
            next: "supsham_stand8",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "supsham_stand8",
        MonsterFrameLine {
            frame: 7,
            next: "supsham_stand9",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "supsham_stand9",
        MonsterFrameLine {
            frame: 8,
            next: "supsham_stand10",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "supsham_stand10",
        MonsterFrameLine {
            frame: 9,
            next: "supsham_stand11",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "supsham_stand11",
        MonsterFrameLine {
            frame: 10,
            next: "supsham_stand12",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "supsham_stand12",
        MonsterFrameLine {
            frame: 11,
            next: "supsham_stand13",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "supsham_stand13",
        MonsterFrameLine {
            frame: 12,
            next: "supsham_stand14",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "supsham_stand14",
        MonsterFrameLine {
            frame: 13,
            next: "supsham_stand15",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "supsham_stand15",
        MonsterFrameLine {
            frame: 14,
            next: "supsham_stand16",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "supsham_stand16",
        MonsterFrameLine {
            frame: 15,
            next: "supsham_stand17",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "supsham_stand17",
        MonsterFrameLine {
            frame: 16,
            next: "supsham_stand1",
            operations: &[MonsterOp::Ai {
                mode: "stand",
                distance: 0,
            }],
        },
    ),
    (
        "supsham_walk1",
        MonsterFrameLine {
            frame: 17,
            next: "supsham_walk2",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 10,
            }],
        },
    ),
    (
        "supsham_walk2",
        MonsterFrameLine {
            frame: 18,
            next: "supsham_walk3",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 9,
            }],
        },
    ),
    (
        "supsham_walk3",
        MonsterFrameLine {
            frame: 19,
            next: "supsham_walk4",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 9,
            }],
        },
    ),
    (
        "supsham_walk4",
        MonsterFrameLine {
            frame: 20,
            next: "supsham_walk5",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 5,
            }],
        },
    ),
    (
        "supsham_walk5",
        MonsterFrameLine {
            frame: 21,
            next: "supsham_walk6",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 6,
            }],
        },
    ),
    (
        "supsham_walk6",
        MonsterFrameLine {
            frame: 22,
            next: "supsham_walk7",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 12,
            }],
        },
    ),
    (
        "supsham_walk7",
        MonsterFrameLine {
            frame: 23,
            next: "supsham_walk8",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 8,
            }],
        },
    ),
    (
        "supsham_walk8",
        MonsterFrameLine {
            frame: 24,
            next: "supsham_walk9",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 3,
            }],
        },
    ),
    (
        "supsham_walk9",
        MonsterFrameLine {
            frame: 25,
            next: "supsham_walk10",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 13,
            }],
        },
    ),
    (
        "supsham_walk10",
        MonsterFrameLine {
            frame: 26,
            next: "supsham_walk11",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 9,
            }],
        },
    ),
    (
        "supsham_walk11",
        MonsterFrameLine {
            frame: 27,
            next: "supsham_walk12",
            operations: &[MonsterOp::Ai {
                mode: "walk",
                distance: 7,
            }],
        },
    ),
    (
        "supsham_walk12",
        MonsterFrameLine {
            frame: 28,
            next: "supsham_walk1",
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
        "supsham_run1",
        MonsterFrameLine {
            frame: 29,
            next: "supsham_run2",
            operations: &[
                MonsterOp::Action("supsham_removechild"),
                MonsterOp::Ai {
                    mode: "run",
                    distance: 20,
                },
            ],
        },
    ),
    (
        "supsham_run2",
        MonsterFrameLine {
            frame: 30,
            next: "supsham_run3",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 24,
            }],
        },
    ),
    (
        "supsham_run3",
        MonsterFrameLine {
            frame: 31,
            next: "supsham_run4",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 20,
            }],
        },
    ),
    (
        "supsham_run4",
        MonsterFrameLine {
            frame: 32,
            next: "supsham_run5",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 20,
            }],
        },
    ),
    (
        "supsham_run5",
        MonsterFrameLine {
            frame: 33,
            next: "supsham_run6",
            operations: &[MonsterOp::Ai {
                mode: "run",
                distance: 24,
            }],
        },
    ),
    (
        "supsham_run6",
        MonsterFrameLine {
            frame: 34,
            next: "supsham_run1",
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
        "supsham_smash1",
        MonsterFrameLine {
            frame: 35,
            next: "supsham_smash2",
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
        "supsham_smash2",
        MonsterFrameLine {
            frame: 36,
            next: "supsham_smash3",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 6,
            }],
        },
    ),
    (
        "supsham_smash3",
        MonsterFrameLine {
            frame: 37,
            next: "supsham_smash4",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 6,
            }],
        },
    ),
    (
        "supsham_smash4",
        MonsterFrameLine {
            frame: 38,
            next: "supsham_smash5",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 5,
            }],
        },
    ),
    (
        "supsham_smash5",
        MonsterFrameLine {
            frame: 39,
            next: "supsham_smash6",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 4,
            }],
        },
    ),
    (
        "supsham_smash6",
        MonsterFrameLine {
            frame: 40,
            next: "supsham_smash7",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 1,
            }],
        },
    ),
    (
        "supsham_smash7",
        MonsterFrameLine {
            frame: 41,
            next: "supsham_smash8",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 0,
            }],
        },
    ),
    (
        "supsham_smash8",
        MonsterFrameLine {
            frame: 42,
            next: "supsham_smash9",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 0,
            }],
        },
    ),
    (
        "supsham_smash9",
        MonsterFrameLine {
            frame: 43,
            next: "supsham_smash10",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 0,
            }],
        },
    ),
    (
        "supsham_smash10",
        MonsterFrameLine {
            frame: 44,
            next: "supsham_smash11",
            operations: &[MonsterOp::Action("mg3_super_shambler:supsham_smash10")],
        },
    ),
    (
        "supsham_smash11",
        MonsterFrameLine {
            frame: 45,
            next: "supsham_smash12",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 5,
            }],
        },
    ),
    (
        "supsham_smash12",
        MonsterFrameLine {
            frame: 46,
            next: "supsham_run1",
            operations: &[MonsterOp::Action("mg3_super_shambler:supsham_smash12")],
        },
    ),
    (
        "supsham_swingl1",
        MonsterFrameLine {
            frame: 56,
            next: "supsham_swingl2",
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
        "supsham_swingl2",
        MonsterFrameLine {
            frame: 57,
            next: "supsham_swingl3",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 3,
            }],
        },
    ),
    (
        "supsham_swingl3",
        MonsterFrameLine {
            frame: 58,
            next: "supsham_swingl4",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 7,
            }],
        },
    ),
    (
        "supsham_swingl4",
        MonsterFrameLine {
            frame: 59,
            next: "supsham_swingl5",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 3,
            }],
        },
    ),
    (
        "supsham_swingl5",
        MonsterFrameLine {
            frame: 60,
            next: "supsham_swingl6",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 7,
            }],
        },
    ),
    (
        "supsham_swingl6",
        MonsterFrameLine {
            frame: 61,
            next: "supsham_swingl7",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 9,
            }],
        },
    ),
    (
        "supsham_swingl7",
        MonsterFrameLine {
            frame: 62,
            next: "supsham_swingl8",
            operations: &[MonsterOp::Action("mg3_super_shambler:supsham_swingl7")],
        },
    ),
    (
        "supsham_swingl8",
        MonsterFrameLine {
            frame: 63,
            next: "supsham_swingl9",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 4,
            }],
        },
    ),
    (
        "supsham_swingl9",
        MonsterFrameLine {
            frame: 64,
            next: "supsham_run1",
            operations: &[MonsterOp::Action("mg3_super_shambler:supsham_swingl9")],
        },
    ),
    (
        "supsham_swingr1",
        MonsterFrameLine {
            frame: 47,
            next: "supsham_swingr2",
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
        "supsham_swingr2",
        MonsterFrameLine {
            frame: 48,
            next: "supsham_swingr3",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 8,
            }],
        },
    ),
    (
        "supsham_swingr3",
        MonsterFrameLine {
            frame: 49,
            next: "supsham_swingr4",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 14,
            }],
        },
    ),
    (
        "supsham_swingr4",
        MonsterFrameLine {
            frame: 50,
            next: "supsham_swingr5",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 7,
            }],
        },
    ),
    (
        "supsham_swingr5",
        MonsterFrameLine {
            frame: 51,
            next: "supsham_swingr6",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 3,
            }],
        },
    ),
    (
        "supsham_swingr6",
        MonsterFrameLine {
            frame: 52,
            next: "supsham_swingr7",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 6,
            }],
        },
    ),
    (
        "supsham_swingr7",
        MonsterFrameLine {
            frame: 53,
            next: "supsham_swingr8",
            operations: &[MonsterOp::Action("mg3_super_shambler:supsham_swingr7")],
        },
    ),
    (
        "supsham_swingr8",
        MonsterFrameLine {
            frame: 54,
            next: "supsham_swingr9",
            operations: &[MonsterOp::Ai {
                mode: "charge",
                distance: 3,
            }],
        },
    ),
    (
        "supsham_swingr9",
        MonsterFrameLine {
            frame: 55,
            next: "supsham_run1",
            operations: &[MonsterOp::Action("mg3_super_shambler:supsham_swingr9")],
        },
    ),
    (
        "supsham_magic1",
        MonsterFrameLine {
            frame: 65,
            next: "supsham_magic2",
            operations: &[MonsterOp::Action("mg3_super_shambler:supsham_magic1")],
        },
    ),
    (
        "supsham_magic2",
        MonsterFrameLine {
            frame: 66,
            next: "supsham_magic3",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "supsham_magic3",
        MonsterFrameLine {
            frame: 67,
            next: "supsham_magic4",
            operations: &[MonsterOp::Action("mg3_super_shambler:supsham_magic3")],
        },
    ),
    (
        "supsham_magic4",
        MonsterFrameLine {
            frame: 68,
            next: "supsham_magic5",
            operations: &[MonsterOp::Action("mg3_super_shambler:supsham_magic4")],
        },
    ),
    (
        "supsham_magic5",
        MonsterFrameLine {
            frame: 69,
            next: "supsham_magic4b",
            operations: &[MonsterOp::Action("mg3_super_shambler:supsham_magic5")],
        },
    ),
    (
        "supsham_magic4b",
        MonsterFrameLine {
            frame: 68,
            next: "supsham_magic5b",
            operations: &[MonsterOp::Action("mg3_super_shambler:supsham_magic4b")],
        },
    ),
    (
        "supsham_magic5b",
        MonsterFrameLine {
            frame: 69,
            next: "supsham_magic4c",
            operations: &[MonsterOp::Action("mg3_super_shambler:supsham_magic5")],
        },
    ),
    (
        "supsham_magic4c",
        MonsterFrameLine {
            frame: 68,
            next: "supsham_magic5c",
            operations: &[MonsterOp::Action("mg3_super_shambler:supsham_magic4")],
        },
    ),
    (
        "supsham_magic5c",
        MonsterFrameLine {
            frame: 69,
            next: "supsham_magic6",
            operations: &[MonsterOp::Action("mg3_super_shambler:supsham_magic5")],
        },
    ),
    (
        "supsham_magic6",
        MonsterFrameLine {
            frame: 70,
            next: "supsham_magic9",
            operations: &[
                MonsterOp::Action("supsham_removechild"),
                MonsterOp::Action("SupCastLightning"),
                MonsterOp::Sound {
                    path: "shambler/sboom.wav",
                    channel: "weapon",
                    attenuation: 1,
                    comparison: "less",
                    chance: -1.0,
                },
            ],
        },
    ),
    (
        "supsham_magic9",
        MonsterFrameLine {
            frame: 73,
            next: "supsham_magic10",
            operations: &[MonsterOp::Action("SupCastLightning")],
        },
    ),
    (
        "supsham_magic10",
        MonsterFrameLine {
            frame: 74,
            next: "supsham_magic11",
            operations: &[MonsterOp::Action("SupCastLightning")],
        },
    ),
    (
        "supsham_magic11",
        MonsterFrameLine {
            frame: 75,
            next: "supsham_magic12",
            operations: &[],
        },
    ),
    (
        "supsham_magic12",
        MonsterFrameLine {
            frame: 76,
            next: "supsham_run1",
            operations: &[],
        },
    ),
    (
        "supsham_magic_b1",
        MonsterFrameLine {
            frame: 65,
            next: "supsham_magic_b2",
            operations: &[MonsterOp::Action("mg3_super_shambler:supsham_magic1")],
        },
    ),
    (
        "supsham_magic_b2",
        MonsterFrameLine {
            frame: 66,
            next: "supsham_magic_b3",
            operations: &[MonsterOp::Ai {
                mode: "face",
                distance: 0,
            }],
        },
    ),
    (
        "supsham_magic_b3",
        MonsterFrameLine {
            frame: 67,
            next: "supsham_magic_b4",
            operations: &[MonsterOp::Action("mg3_super_shambler:supsham_magic_b3")],
        },
    ),
    (
        "supsham_magic_b4",
        MonsterFrameLine {
            frame: 68,
            next: "supsham_magic_b5",
            operations: &[MonsterOp::Action("mg3_super_shambler:supsham_magic4")],
        },
    ),
    (
        "supsham_magic_b5",
        MonsterFrameLine {
            frame: 69,
            next: "supsham_magic_b6",
            operations: &[MonsterOp::Action("mg3_super_shambler:supsham_magic5")],
        },
    ),
    (
        "supsham_magic_b6",
        MonsterFrameLine {
            frame: 70,
            next: "supsham_magic_b9",
            operations: &[
                MonsterOp::Action("supsham_removechild"),
                MonsterOp::Action("SupCastLightning"),
                MonsterOp::Sound {
                    path: "shambler/sboom.wav",
                    channel: "weapon",
                    attenuation: 1,
                    comparison: "less",
                    chance: -1.0,
                },
            ],
        },
    ),
    (
        "supsham_magic_b9",
        MonsterFrameLine {
            frame: 73,
            next: "supsham_magic_b10",
            operations: &[MonsterOp::Action("SupCastLightning")],
        },
    ),
    (
        "supsham_magic_b10",
        MonsterFrameLine {
            frame: 74,
            next: "supsham_magic_b11",
            operations: &[MonsterOp::Action("SupCastLightning")],
        },
    ),
    (
        "supsham_magic_b11",
        MonsterFrameLine {
            frame: 75,
            next: "supsham_magic_b12",
            operations: &[],
        },
    ),
    (
        "supsham_magic_b12",
        MonsterFrameLine {
            frame: 76,
            next: "supsham_run1",
            operations: &[],
        },
    ),
    (
        "supsham_pain1",
        MonsterFrameLine {
            frame: 77,
            next: "supsham_pain2",
            operations: &[],
        },
    ),
    (
        "supsham_pain2",
        MonsterFrameLine {
            frame: 78,
            next: "supsham_pain3",
            operations: &[],
        },
    ),
    (
        "supsham_pain3",
        MonsterFrameLine {
            frame: 79,
            next: "supsham_pain4",
            operations: &[],
        },
    ),
    (
        "supsham_pain4",
        MonsterFrameLine {
            frame: 80,
            next: "supsham_pain5",
            operations: &[],
        },
    ),
    (
        "supsham_pain5",
        MonsterFrameLine {
            frame: 81,
            next: "supsham_pain6",
            operations: &[],
        },
    ),
    (
        "supsham_pain6",
        MonsterFrameLine {
            frame: 82,
            next: "supsham_run1",
            operations: &[],
        },
    ),
    (
        "supsham_death1",
        MonsterFrameLine {
            frame: 83,
            next: "supsham_death2",
            operations: &[],
        },
    ),
    (
        "supsham_death2",
        MonsterFrameLine {
            frame: 84,
            next: "supsham_death3",
            operations: &[],
        },
    ),
    (
        "supsham_death3",
        MonsterFrameLine {
            frame: 85,
            next: "supsham_death4",
            operations: &[MonsterOp::Solid, MonsterOp::Action("cleanup_orbs")],
        },
    ),
    (
        "supsham_death4",
        MonsterFrameLine {
            frame: 86,
            next: "supsham_death5",
            operations: &[],
        },
    ),
    (
        "supsham_death5",
        MonsterFrameLine {
            frame: 87,
            next: "supsham_death6",
            operations: &[],
        },
    ),
    (
        "supsham_death6",
        MonsterFrameLine {
            frame: 88,
            next: "supsham_death7",
            operations: &[],
        },
    ),
    (
        "supsham_death7",
        MonsterFrameLine {
            frame: 89,
            next: "supsham_death8",
            operations: &[],
        },
    ),
    (
        "supsham_death8",
        MonsterFrameLine {
            frame: 90,
            next: "supsham_death9",
            operations: &[],
        },
    ),
    (
        "supsham_death9",
        MonsterFrameLine {
            frame: 91,
            next: "supsham_death10",
            operations: &[],
        },
    ),
    (
        "supsham_death10",
        MonsterFrameLine {
            frame: 92,
            next: "supsham_death11",
            operations: &[],
        },
    ),
    (
        "supsham_death11",
        MonsterFrameLine {
            frame: 93,
            next: "supsham_death11",
            operations: &[],
        },
    ),
];

/// Lookup a frame by name in `SUPERSHAMBLER_FRAMES`.
pub fn supershambler_frame(name: &str) -> Option<&'static MonsterFrameLine> {
    SUPERSHAMBLER_FRAMES
        .iter()
        .find(|(entry, _)| entry == &name)
        .map(|(_, line)| line)
}

/// Find a frame in any addon table (bosses and heavy).
pub fn addon_frame(name: &str) -> Option<&'static MonsterFrameLine> {
    if let Some(line) = ghost_frame(name) {
        return Some(line);
    }
    if let Some(line) = orb_frame(name) {
        return Some(line);
    }
    if let Some(line) = szombie_frame(name) {
        return Some(line);
    }
    if let Some(line) = final_frame(name) {
        return Some(line);
    }
    if let Some(line) = oldnew_frame(name) {
        return Some(line);
    }
    if let Some(line) = lavaman_frame(name) {
        return Some(line);
    }
    if let Some(line) = rknight_frame(name) {
        return Some(line);
    }
    if let Some(line) = supershambler_frame(name) {
        return Some(line);
    }
    None
}

/// Owned frame operation for the sequence-computed tables (`demodog-frames.ts`,
/// `infected/frames.ts`), which TS builds with loops rather than literals.
#[derive(Clone, Debug, PartialEq)]
pub enum OwnedOp {
    Ai {
        mode: String,
        distance: i32,
    },
    Sound {
        path: String,
        channel: String,
        attenuation: i32,
        comparison: String,
        chance: f64,
    },
    Solid,
    Action {
        name: String,
    },
}

/// Owned monster frame for the sequence-computed tables.
#[derive(Clone, Debug, PartialEq)]
pub struct OwnedFrame {
    pub frame: i32,
    pub next: String,
    pub operations: Vec<OwnedOp>,
}

fn sequence_owned(
    frames: &mut Vec<(String, OwnedFrame)>,
    name: &str,
    first: i32,
    distances: &[i32],
    ai: Option<&str>,
    last: &str,
    additions: &[(usize, Vec<OwnedOp>)],
) {
    for (i, distance) in distances.iter().enumerate() {
        let mut operations: Vec<OwnedOp> = Vec::new();
        for (slot, ops) in additions {
            if *slot == i + 1 {
                operations.extend(ops.iter().cloned());
            }
        }
        if let Some(mode) = ai {
            operations.push(OwnedOp::Ai {
                mode: mode.to_string(),
                distance: *distance,
            });
        }
        let next = if i + 1 < distances.len() {
            format!("{}{}{}", name, "", i + 2)
        } else {
            last.to_string()
        };
        frames.push((
            format!("{}{}", name, i + 1),
            OwnedFrame {
                frame: first + i as i32,
                next,
                operations,
            },
        ));
    }
}

fn dog_table(prefix: &str) -> Vec<(String, OwnedFrame)> {
    let mut frames: Vec<(String, OwnedFrame)> = Vec::new();
    let idle = OwnedOp::Sound {
        path: "dog/idle.wav".to_string(),
        channel: "voice".to_string(),
        attenuation: 2,
        comparison: "less".to_string(),
        chance: 0.2,
    };
    let walk_ai = |d: i32| OwnedOp::Ai {
        mode: "walk".to_string(),
        distance: d,
    };
    let run_ai = |d: i32| OwnedOp::Ai {
        mode: "run".to_string(),
        distance: d,
    };
    let charge = |d: i32| OwnedOp::Ai {
        mode: "charge".to_string(),
        distance: d,
    };
    let face = OwnedOp::Ai {
        mode: "face".to_string(),
        distance: 0,
    };
    let bite = OwnedOp::Action {
        name: format!("{prefix}_bite"),
    };
    let jump = OwnedOp::Action {
        name: format!("{prefix}_jump"),
    };
    let dattack = OwnedOp::Sound {
        path: "dog/dattack1.wav".to_string(),
        channel: "voice".to_string(),
        attenuation: 1,
        comparison: "less".to_string(),
        chance: -1.0,
    };
    let seq = |frames: &mut Vec<(String, OwnedFrame)>,
               name: &str,
               first: i32,
               distances: &[i32],
               last: &str,
               adds: &[(usize, Vec<OwnedOp>)]| {
        for (i, distance) in distances.iter().enumerate() {
            let operations: Vec<OwnedOp> = adds
                .iter()
                .filter(|(slot, _)| *slot == i + 1)
                .flat_map(|(_, ops)| ops.iter().cloned())
                .collect();
            if let Some(first_ops) = adds
                .iter()
                .find(|(slot, _ops)| *slot == i + 1)
                .map(|(_, o)| o)
            {
                let _ = first_ops;
            }
            // walk/run/atta carry their ai op inside `adds` (TS puts ai there too).
            let next = if i + 1 < distances.len() {
                format!("{prefix}_{}{}", name, i + 2)
            } else {
                last.to_string()
            };
            frames.push((
                format!("{prefix}_{}{}", name, i + 1),
                OwnedFrame {
                    frame: first + i as i32,
                    next,
                    operations,
                },
            ));
            let _ = distance;
        }
    };
    let _ = (walk_ai, run_ai, charge, face, bite, jump, dattack, idle);
    // stand: 9 idle frames at 69, ai stand 0 (TS puts ai per frame).
    {
        let adds: Vec<(usize, Vec<OwnedOp>)> = (1..=9)
            .map(|i| {
                (
                    i,
                    vec![OwnedOp::Ai {
                        mode: "stand".to_string(),
                        distance: 0,
                    }],
                )
            })
            .collect();
        seq(
            &mut frames,
            "stand",
            69,
            &[0; 9],
            &format!("{prefix}_stand1"),
            &adds,
        );
    }
    // walk: 8 frames at 78, ai walk 8; first also plays idle.
    {
        let adds: Vec<(usize, Vec<OwnedOp>)> = (1..=8)
            .map(|i| {
                let mut ops = Vec::new();
                if i == 1 {
                    ops.push(OwnedOp::Sound {
                        path: "dog/idle.wav".to_string(),
                        channel: "voice".to_string(),
                        attenuation: 2,
                        comparison: "less".to_string(),
                        chance: 0.2,
                    });
                }
                ops.push(OwnedOp::Ai {
                    mode: "walk".to_string(),
                    distance: 8,
                });
                (i, ops)
            })
            .collect();
        seq(
            &mut frames,
            "walk",
            78,
            &[8; 8],
            &format!("{prefix}_walk1"),
            &adds,
        );
    }
    // run: 12 frames at 48 with distances, ai run; first also idle.
    {
        let run = [16, 32, 32, 20, 64, 32, 16, 32, 32, 20, 64, 32];
        let adds: Vec<(usize, Vec<OwnedOp>)> = run
            .iter()
            .enumerate()
            .map(|(i, d)| {
                let mut ops = Vec::new();
                if i == 0 {
                    ops.push(OwnedOp::Sound {
                        path: "dog/idle.wav".to_string(),
                        channel: "voice".to_string(),
                        attenuation: 2,
                        comparison: "less".to_string(),
                        chance: 0.2,
                    });
                }
                ops.push(OwnedOp::Ai {
                    mode: "run".to_string(),
                    distance: *d,
                });
                (i + 1, ops)
            })
            .collect();
        seq(
            &mut frames,
            "run",
            48,
            &run,
            &format!("{prefix}_run1"),
            &adds,
        );
    }
    // atta: 8 frames at 0; index 3 plays attack sound + bite, else ai charge 10.
    {
        let adds: Vec<(usize, Vec<OwnedOp>)> = (1..=8)
            .map(|i| {
                if i == 4 {
                    (
                        i,
                        vec![
                            OwnedOp::Sound {
                                path: "dog/dattack1.wav".to_string(),
                                channel: "voice".to_string(),
                                attenuation: 1,
                                comparison: "less".to_string(),
                                chance: -1.0,
                            },
                            OwnedOp::Action {
                                name: format!("{prefix}_bite"),
                            },
                        ],
                    )
                } else {
                    (
                        i,
                        vec![OwnedOp::Ai {
                            mode: "charge".to_string(),
                            distance: 10,
                        }],
                    )
                }
            })
            .collect();
        seq(
            &mut frames,
            "atta",
            0,
            &[10; 8],
            &format!("{prefix}_run1"),
            &adds,
        );
    }
    // leap: 9 frames at 60; first ai face, second ai face + jump.
    {
        let adds = vec![
            (
                1usize,
                vec![OwnedOp::Ai {
                    mode: "face".to_string(),
                    distance: 0,
                }],
            ),
            (
                2usize,
                vec![
                    OwnedOp::Ai {
                        mode: "face".to_string(),
                        distance: 0,
                    },
                    OwnedOp::Action {
                        name: format!("{prefix}_jump"),
                    },
                ],
            ),
        ];
        seq(
            &mut frames,
            "leap",
            60,
            &[0; 9],
            &format!("{prefix}_leap9"),
            &adds,
        );
    }
    // pain: 6 frames at 26, no operations.
    {
        let adds: Vec<(usize, Vec<OwnedOp>)> = Vec::new();
        seq(
            &mut frames,
            "pain",
            26,
            &[0; 6],
            &format!("{prefix}_run1"),
            &adds,
        );
    }
    // painb: 16 frames at 32; ai pain moves on 3,4,5,6,8,10.
    {
        let adds = vec![
            (
                3usize,
                vec![OwnedOp::Ai {
                    mode: "pain".to_string(),
                    distance: 4,
                }],
            ),
            (
                4usize,
                vec![OwnedOp::Ai {
                    mode: "pain".to_string(),
                    distance: 12,
                }],
            ),
            (
                5usize,
                vec![OwnedOp::Ai {
                    mode: "pain".to_string(),
                    distance: 12,
                }],
            ),
            (
                6usize,
                vec![OwnedOp::Ai {
                    mode: "pain".to_string(),
                    distance: 2,
                }],
            ),
            (
                8usize,
                vec![OwnedOp::Ai {
                    mode: "pain".to_string(),
                    distance: 4,
                }],
            ),
            (
                10usize,
                vec![OwnedOp::Ai {
                    mode: "pain".to_string(),
                    distance: 10,
                }],
            ),
        ];
        seq(
            &mut frames,
            "painb",
            32,
            &[0; 16],
            &format!("{prefix}_run1"),
            &adds,
        );
    }
    {
        let adds: Vec<(usize, Vec<OwnedOp>)> = Vec::new();
        seq(
            &mut frames,
            "die",
            8,
            &[0; 9],
            &format!("{prefix}_die9"),
            &adds,
        );
    }
    {
        let adds: Vec<(usize, Vec<OwnedOp>)> = Vec::new();
        seq(
            &mut frames,
            "dieb",
            17,
            &[0; 9],
            &format!("{prefix}_dieb9"),
            &adds,
        );
    }
    frames
}

/// Demodog frame table (`demodog-frames.ts` `demodogFrames`).
pub fn demodog_frame_table() -> Vec<(String, OwnedFrame)> {
    dog_table("demodog")
}

/// Id1 dog frame table (`demodog-frames.ts` `dogFrames`, same layout).
pub fn dog_frame_table() -> Vec<(String, OwnedFrame)> {
    dog_table("dog")
}

/// Infected frame table (`infected/frames.ts` `infectedFrames`).
pub fn infected_frame_table() -> Vec<(String, OwnedFrame)> {
    let mut frames: Vec<(String, OwnedFrame)> = Vec::new();
    let idle = OwnedOp::Sound {
        path: "soldier/idle.wav".to_string(),
        channel: "voice".to_string(),
        attenuation: 2,
        comparison: "less".to_string(),
        chance: 0.2,
    };
    let move_op = |mode: &str, d: i32| OwnedOp::Ai {
        mode: mode.to_string(),
        distance: d,
    };
    let action = |name: &str| OwnedOp::Action {
        name: name.to_string(),
    };
    // army_stand: 8 frames at 0, ai stand.
    sequence_owned(
        &mut frames,
        "army_stand",
        0,
        &[0; 8],
        Some("stand"),
        "army_stand1",
        &[],
    );
    // army_walk: 24 frames at 90, ai walk; first plays idle.
    {
        let distances = [
            1, 1, 1, 1, 2, 3, 4, 4, 2, 2, 2, 1, 0, 1, 1, 1, 3, 3, 3, 3, 2, 1, 1, 1,
        ];
        sequence_owned(
            &mut frames,
            "army_walk",
            90,
            &distances,
            Some("walk"),
            "army_walk1",
            &[(1, vec![idle.clone()])],
        );
    }
    // army_run: 8 frames at 73, ai run; first plays idle.
    sequence_owned(
        &mut frames,
        "army_run",
        73,
        &[11, 15, 10, 10, 8, 15, 10, 8],
        Some("run"),
        "army_run1",
        &[(1, vec![idle.clone()])],
    );
    // army_atk: 9 frames at 81; each starts with face, fire at 5, refire at 7.
    {
        let adds: Vec<(usize, Vec<OwnedOp>)> = (1..=9)
            .map(|i| {
                let mut ops = vec![move_op("face", 0)];
                if i == 5 {
                    ops.push(action("army_fire"));
                } else if i == 7 {
                    ops.push(action("army_refire"));
                }
                (i, ops)
            })
            .collect();
        sequence_owned(
            &mut frames,
            "army_atk",
            81,
            &[0; 9],
            None,
            "army_run1",
            &adds,
        );
    }
    // army_pain: 6 frames at 40; last ai pain 1.
    sequence_owned(
        &mut frames,
        "army_pain",
        40,
        &[0; 6],
        None,
        "army_run1",
        &[(6, vec![move_op("pain", 1)])],
    );
    // army_painb: 14 frames at 46.
    sequence_owned(
        &mut frames,
        "army_painb",
        46,
        &[0; 14],
        None,
        "army_run1",
        &[
            (2, vec![move_op("painforward", 13)]),
            (3, vec![move_op("painforward", 9)]),
            (12, vec![move_op("pain", 2)]),
        ],
    );
    // army_painc: 13 frames at 60.
    sequence_owned(
        &mut frames,
        "army_painc",
        60,
        &[0; 13],
        None,
        "army_run1",
        &[
            (2, vec![move_op("pain", 1)]),
            (5, vec![move_op("painforward", 1)]),
            (6, vec![move_op("painforward", 1)]),
            (8, vec![move_op("pain", 1)]),
            (9, vec![move_op("painforward", 4)]),
            (10, vec![move_op("painforward", 3)]),
            (11, vec![move_op("painforward", 6)]),
            (12, vec![move_op("painforward", 8)]),
        ],
    );
    // hknight corpses + rises.
    for (corpse, pose) in [(1usize, 53i32), (2usize, 62i32)] {
        let base = format!("hknight_corpse{corpse}");
        frames.push((
            base.clone(),
            OwnedFrame {
                frame: pose,
                next: format!("{base}_2"),
                operations: vec![OwnedOp::Solid],
            },
        ));
        frames.push((
            format!("{base}_2"),
            OwnedFrame {
                frame: pose,
                next: format!("{base}_2"),
                operations: vec![action("infected_corpse_hold")],
            },
        ));
        frames.push((
            format!("{base}_rise0"),
            OwnedFrame {
                frame: pose,
                next: format!("{base}_rise{}", if corpse == 1 { 1 } else { 2 }),
                operations: vec![action("infected_test_rise")],
            },
        ));
    }
    let rises: [(usize, &[i32], &[(usize, i32)]); 2] = [
        (
            1,
            &[53, 52, 51, 50, 49, 48, 47, 46, 45, 44, 43, 42, 0, 1],
            &[(4, -11), (5, -10), (10, -7), (11, -8), (14, -10)],
        ),
        (2, &[62, 61, 60, 59, 58, 57, 56, 55, 55, 0, 1], &[]),
    ];
    for (corpse, poses, distances) in rises {
        for (i, frame) in poses.iter().enumerate() {
            let step = i + 1;
            let mut operations = Vec::new();
            if step == 2 {
                operations.push(action("infected_rise_pain"));
            }
            if let Some((_, d)) = distances.iter().find(|(slot, _)| *slot == step) {
                operations.push(move_op("forward", *d));
            }
            if step == poses.len() {
                operations.push(action("infected_resurrect"));
            }
            let next = if step == poses.len() {
                "hknight_run1".to_string()
            } else {
                format!("hknight_corpse{corpse}_rise{}", step + 1)
            };
            frames.push((
                format!("hknight_corpse{corpse}_rise{step}"),
                OwnedFrame {
                    frame: *frame,
                    next,
                    operations,
                },
            ));
        }
    }
    frames
}
