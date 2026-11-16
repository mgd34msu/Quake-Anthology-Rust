// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 rerelease missionpack move overlay. Port of
//! `src/content/q2/rerelease/monsters/tables/missionpack.ts`
//! (`rereleaseMissionPackCallbacks`, `rereleaseMissionPackReplacements`,
//! `rereleaseMissionPackMoves`). The 1998 Xatrix/Rogue tables in
//! [`crate::q2_missionpack_frames`] carry the same distances and
//! animation frames, but the rerelease DLL adds footsteps and drops or
//! moves several callbacks; this module applies exactly that delta.
//!
//! Rust move tables are `&'static`, so the overlay returns owned move
//! copies ([`OwnedMove`]) rather than mutating the classic tables; the
//! classic tables in [`crate::q2_missionpack_frames`] are read-only
//! inputs here.

use crate::q2_missionpack_frames::{missionpack_move, MISSIONPACK_MOVES};
use crate::q2_rerelease_frames::{Action, Ai, Q2Move};

/// One owned overlay frame. Mirrors
/// `src/content/q2/foundation/monsters/types.ts` `MonsterFrame`;
/// `actions` preserves the classic actions unless a callback spec
/// replaces them for that frame.
#[derive(Clone, Debug, PartialEq)]
pub struct OwnedFrame {
    pub ai: Ai,
    pub distance: f64,
    pub actions: Vec<Action>,
    pub lerp: i32,
}

/// One owned overlay move (`MonsterMove` with owned frames).
#[derive(Clone, Debug, PartialEq)]
pub struct OwnedMove {
    pub name: &'static str,
    pub first: i32,
    pub last: i32,
    pub end: Option<&'static str>,
    pub sidestep: f64,
    pub frames: Vec<OwnedFrame>,
}

/// Per-frame callback spec for one move: 0-based frame index -> callback.
/// `end` overrides the move's end function when `Some`; `None` keeps it.
/// The TS `end` field is optional and only `carrier_move_spawn` sets it.
struct CallbackSpec {
    move_name: &'static str,
    callbacks: &'static [(usize, &'static str)],
    end: Option<&'static str>,
}

/// Callback specs by classname (`rereleaseMissionPackCallbacks`).
/// `monster_footstep` is the shared `step` alias in TS.
fn callback_specs(classname: &str) -> Option<&'static [CallbackSpec]> {
    const STEP: &str = "monster_footstep";
    const GEKK: &[CallbackSpec] = &[CallbackSpec {
        move_name: "gekk_move_death1",
        callbacks: &[(5, "gekk_shrink")],
        end: None,
    }];
    const FIXBOT: &[CallbackSpec] = &[CallbackSpec {
        move_name: "fixbot_move_stand2",
        callbacks: &[(18, "change_to_roam")],
        end: None,
    }];
    const STALKER: &[CallbackSpec] = &[
        CallbackSpec {
            move_name: "stalker_move_run",
            callbacks: &[(0, STEP), (2, STEP)],
            end: None,
        },
        CallbackSpec {
            move_name: "stalker_move_walk",
            callbacks: &[(0, STEP), (4, STEP)],
            end: None,
        },
        CallbackSpec {
            move_name: "stalker_move_false_death_end",
            callbacks: &[(3, STEP)],
            end: None,
        },
        CallbackSpec {
            move_name: "stalker_move_swing_l",
            callbacks: &[(3, STEP), (4, "stalker_swing_attack"), (7, STEP)],
            end: None,
        },
        CallbackSpec {
            move_name: "stalker_move_swing_r",
            callbacks: &[(1, STEP), (2, "stalker_swing_attack"), (4, STEP)],
            end: None,
        },
        CallbackSpec {
            move_name: "stalker_move_jump_straightup",
            callbacks: &[
                (0, "stalker_jump_straightup"),
                (1, "stalker_jump_wait_land"),
                (2, STEP),
            ],
            end: None,
        },
        CallbackSpec {
            move_name: "stalker_move_jump_up",
            callbacks: &[
                (4, "stalker_jump_up"),
                (5, "stalker_jump_wait_land"),
                (6, STEP),
            ],
            end: None,
        },
        CallbackSpec {
            move_name: "stalker_move_jump_down",
            callbacks: &[
                (4, "stalker_jump_down"),
                (5, "stalker_jump_wait_land"),
                (6, STEP),
            ],
            end: None,
        },
        CallbackSpec {
            move_name: "stalker_move_death",
            callbacks: &[(8, STEP)],
            end: None,
        },
    ];
    const DAEDALUS: &[CallbackSpec] = &[CallbackSpec {
        move_name: "hover_move_death1",
        callbacks: &[
            (1, "hover_dying"),
            (3, "hover_dying"),
            (5, "hover_dying"),
            (6, "hover_dying"),
            (8, "hover_dying"),
            (9, "hover_dying"),
        ],
        end: None,
    }];
    const CARRIER: &[CallbackSpec] = &[
        CallbackSpec {
            move_name: "carrier_move_death",
            callbacks: &[(0, "BossExplode")],
            end: None,
        },
        CallbackSpec {
            move_name: "carrier_move_spawn",
            callbacks: &[
                (6, "carrier_prep_spawn"),
                (7, "carrier_start_spawn"),
                (8, "carrier_ready_spawn"),
                (11, "carrier_spawn_check"),
            ],
            end: Some("carrier_run"),
        },
    ];
    const WIDOW2: &[CallbackSpec] = &[
        CallbackSpec {
            move_name: "widow2_move_walk",
            callbacks: &[(0, "widow2_step"), (5, "widow2_step")],
            end: None,
        },
        CallbackSpec {
            move_name: "widow2_move_run",
            callbacks: &[(0, "widow2_step"), (5, "widow2_step")],
            end: None,
        },
        CallbackSpec {
            move_name: "widow2_move_attack_pre_beam",
            callbacks: &[(1, "widow2_step"), (3, "widow2_attack_beam")],
            end: None,
        },
    ];
    match classname {
        "monster_gekk" => Some(GEKK),
        "monster_fixbot" => Some(FIXBOT),
        "monster_stalker" => Some(STALKER),
        "monster_daedalus" => Some(DAEDALUS),
        "monster_carrier" => Some(CARRIER),
        "monster_widow2" => Some(WIDOW2),
        _ => None,
    }
}

/// Swim distances shared by the gekk replacement moves
/// (`gekk_move_swim_start`'s frames 291-322 distances, with no per-frame
/// callbacks). Both replacements use these distances; they differ only
/// in the frame AI (`run` vs `ai_stand2`).
pub const GEKK_SWIM_DISTANCES: &[f64] = &[
    14.0, 14.0, 14.0, 14.0, 16.0, 16.0, 16.0, 18.0, 18.0, 18.0, 20.0, 20.0, 22.0, 22.0, 24.0, 24.0,
    26.0, 26.0, 24.0, 24.0, 22.0, 22.0, 22.0, 22.0, 22.0, 22.0, 22.0, 22.0, 18.0, 18.0, 18.0, 18.0,
];

fn swim_frames(ai: Ai) -> Vec<OwnedFrame> {
    GEKK_SWIM_DISTANCES
        .iter()
        .map(|distance| OwnedFrame {
            ai,
            distance: *distance,
            actions: Vec::new(),
            lerp: -1,
        })
        .collect()
}

/// Replacement moves by classname (`rereleaseMissionPackReplacements`).
/// Only `monster_gekk` differs in frame range (classic 242-245, DLL
/// 291-322), so both moves are replaced whole.
fn replacement_moves(classname: &str) -> Option<Vec<OwnedMove>> {
    match classname {
        "monster_gekk" => Some(vec![
            OwnedMove {
                name: "gekk_move_swim_loop",
                first: 291,
                last: 322,
                end: Some("gekk_swim_loop"),
                sidestep: 0.0,
                frames: swim_frames(Ai::Kind("run")),
            },
            OwnedMove {
                name: "gekk_move_standunderwater",
                first: 291,
                last: 322,
                end: None,
                sidestep: 0.0,
                frames: swim_frames(Ai::Source("ai_stand2")),
            },
        ]),
        _ => None,
    }
}

fn own_move(m: &Q2Move) -> OwnedMove {
    OwnedMove {
        name: m.name,
        first: m.first,
        last: m.last,
        end: m.end,
        sidestep: m.sidestep,
        frames: m
            .frames
            .iter()
            .map(|f| OwnedFrame {
                ai: f.ai,
                distance: f.distance,
                actions: f.actions.to_vec(),
                lerp: f.lerp,
            })
            .collect(),
    }
}

/// Classic move table stem for an overlay classname
/// (`tests/content/q2/rerelease-missionpack-moves.test.ts` `species`).
pub fn overlay_table(classname: &str) -> Option<&'static str> {
    match classname {
        "monster_gekk" => Some("xatrix-gekk"),
        "monster_fixbot" => Some("xatrix-fixbot"),
        "monster_stalker" => Some("rogue-stalker"),
        "monster_daedalus" => Some("rogue-hover"),
        "monster_carrier" => Some("rogue-carrier"),
        "monster_widow2" => Some("rogue-widow2"),
        _ => None,
    }
}

/// Whether a classname has any rerelease overlay spec or replacement.
pub fn has_overlay(classname: &str) -> bool {
    callback_specs(classname).is_some() || replacement_moves(classname).is_some()
}

/// Apply the rerelease DLL overlay to a classic move list
/// (`rereleaseMissionPackMoves`). Replacement moves win by name; a
/// callback spec replaces every frame's actions wholesale (empty or a
/// single callback) and the end function when the spec sets one.
/// Classnames without specs or replacements return owned copies of the
/// classic moves unchanged.
pub fn rerelease_missionpack_moves(classname: &str, moves: &[Q2Move]) -> Vec<OwnedMove> {
    let specs = callback_specs(classname);
    let replacements = replacement_moves(classname);
    if specs.is_none() && replacements.is_none() {
        return moves.iter().map(own_move).collect();
    }
    moves
        .iter()
        .map(|m| {
            if let Some(replacement) = replacements
                .as_ref()
                .and_then(|list| list.iter().find(|r| r.name == m.name))
            {
                return replacement.clone();
            }
            let Some(spec) = specs.and_then(|list| list.iter().find(|s| s.move_name == m.name))
            else {
                return own_move(m);
            };
            let mut owned = own_move(m);
            if spec.end.is_some() {
                owned.end = spec.end;
            }
            for (index, callback) in spec.callbacks {
                if let Some(frame) = owned.frames.get_mut(*index) {
                    frame.actions = vec![Action::Name(callback)];
                }
            }
            // Frames without a callback keep no actions (TS semantics).
            for (index, frame) in owned.frames.iter_mut().enumerate() {
                if !spec.callbacks.iter().any(|(i, _)| *i == index) {
                    frame.actions.clear();
                }
            }
            owned
        })
        .collect()
}

/// Overlay moves for a classname read from the classic missionpack
/// tables ([`MISSIONPACK_MOVES`]); `None` when the classname has no
/// overlay or no classic table.
pub fn overlay_moves_for(classname: &str) -> Option<Vec<OwnedMove>> {
    if !has_overlay(classname) {
        return None;
    }
    let stem = overlay_table(classname)?;
    let table = MISSIONPACK_MOVES
        .iter()
        .find(|(s, _)| *s == stem)
        .map(|(_, moves)| *moves)?;
    Some(rerelease_missionpack_moves(classname, table))
}

/// Classic move lookup helper for the overlaid classnames' tables.
pub fn classic_move(classname: &str, move_name: &str) -> Option<&'static Q2Move> {
    overlay_table(classname).and_then(|stem| missionpack_move(stem, move_name))
}

/// Single transformed move for a classname: the classic row from the
/// overlay's table with the DLL callback substitution (or the whole-move
/// replacement) applied. `None` when the classname has no classic table
/// row or the move has no row. For classnames without overlay specs this
/// returns the classic row's owned copy, mirroring
/// `rereleaseMissionPackMoves` returning the input list unchanged.
pub fn rerelease_move_for(classname: &str, move_name: &str) -> Option<OwnedMove> {
    let stem = overlay_table(classname)?;
    let classic = missionpack_move(stem, move_name)?;
    let mut applied = rerelease_missionpack_moves(classname, std::slice::from_ref(classic));
    applied.pop()
}

#[cfg(test)]
mod overlay_moves_tests {
    use super::*;
    use crate::q2_missionpack_frames::{missionpack_move, ROGUE_STALKER_MOVES, XATRIX_GEKK_MOVES};

    fn action_names(frame: &OwnedFrame) -> Vec<&'static str> {
        frame
            .actions
            .iter()
            .filter_map(|a| match a {
                Action::Name(name) => Some(*name),
                Action::NextFrame(_) => None,
            })
            .collect()
    }

    #[test]
    fn stalker_footnotes_replace_classic_actions() {
        let moves = rerelease_missionpack_moves("monster_stalker", ROGUE_STALKER_MOVES);
        let run = moves.iter().find(|m| m.name == "stalker_move_run").unwrap();
        assert_eq!(run.first, 49);
        assert_eq!(run.last, 52);
        assert_eq!(action_names(&run.frames[0]), vec!["monster_footstep"]);
        assert!(run.frames[1].actions.is_empty());
        assert_eq!(action_names(&run.frames[2]), vec!["monster_footstep"]);
        assert!(run.frames[3].actions.is_empty());
        // Untouched moves keep their classic actions.
        let idle = moves
            .iter()
            .find(|m| m.name == "stalker_move_idle")
            .unwrap();
        assert_eq!(action_names(&idle.frames[6]), vec!["stalker_idle_noise"]);
        let swing_l = moves
            .iter()
            .find(|m| m.name == "stalker_move_swing_l")
            .unwrap();
        assert_eq!(action_names(&swing_l.frames[3]), vec!["monster_footstep"]);
        assert_eq!(
            action_names(&swing_l.frames[4]),
            vec!["stalker_swing_attack"]
        );
        assert_eq!(action_names(&swing_l.frames[7]), vec!["monster_footstep"]);
        let swing_r = moves
            .iter()
            .find(|m| m.name == "stalker_move_swing_r")
            .unwrap();
        assert_eq!(action_names(&swing_r.frames[1]), vec!["monster_footstep"]);
        assert_eq!(
            action_names(&swing_r.frames[2]),
            vec!["stalker_swing_attack"]
        );
        let jump = moves
            .iter()
            .find(|m| m.name == "stalker_move_jump_straightup")
            .unwrap();
        assert_eq!(
            action_names(&jump.frames[0]),
            vec!["stalker_jump_straightup"]
        );
        assert_eq!(
            action_names(&jump.frames[1]),
            vec!["stalker_jump_wait_land"]
        );
        assert_eq!(action_names(&jump.frames[2]), vec!["monster_footstep"]);
        let death = moves
            .iter()
            .find(|m| m.name == "stalker_move_death")
            .unwrap();
        assert_eq!(action_names(&death.frames[8]), vec!["monster_footstep"]);
        assert_eq!(death.end, Some("stalker_dead"));
    }

    #[test]
    fn gekk_replacements_use_swim_range_without_callbacks() {
        let moves = rerelease_missionpack_moves("monster_gekk", XATRIX_GEKK_MOVES);
        let loop_move = moves
            .iter()
            .find(|m| m.name == "gekk_move_swim_loop")
            .unwrap();
        assert_eq!(loop_move.first, 291);
        assert_eq!(loop_move.last, 322);
        assert_eq!(loop_move.end, Some("gekk_swim_loop"));
        assert_eq!(loop_move.frames.len(), 32);
        assert!(loop_move.frames.iter().all(|f| f.ai == Ai::Kind("run")));
        assert!(loop_move.frames.iter().all(|f| f.actions.is_empty()));
        assert_eq!(loop_move.frames[0].distance, 14.0);
        assert_eq!(loop_move.frames[17].distance, 26.0);
        assert_eq!(loop_move.frames[31].distance, 18.0);
        let underwater = moves
            .iter()
            .find(|m| m.name == "gekk_move_standunderwater")
            .unwrap();
        assert_eq!(underwater.first, 291);
        assert_eq!(underwater.last, 322);
        assert_eq!(underwater.end, None);
        assert!(underwater
            .frames
            .iter()
            .all(|f| f.ai == Ai::Source("ai_stand2")));
        assert!(underwater.frames.iter().all(|f| f.actions.is_empty()));
        // Callback overlay: gekk_shrink on death1 frame 5 only.
        let death1 = moves.iter().find(|m| m.name == "gekk_move_death1").unwrap();
        assert_eq!(action_names(&death1.frames[5]), vec!["gekk_shrink"]);
        assert!(death1.frames[0].actions.is_empty());
        assert_eq!(death1.frames[5].distance, -7.393);
        // Classic table is untouched (read-only input).
        let classic = missionpack_move("xatrix-gekk", "gekk_move_swim_loop").unwrap();
        assert_eq!(classic.first, 242);
        assert_eq!(classic.frames.len(), 4);
    }

    #[test]
    fn carrier_end_and_widow2_and_negative_cases() {
        let carrier = overlay_moves_for("monster_carrier").unwrap();
        let death = carrier
            .iter()
            .find(|m| m.name == "carrier_move_death")
            .unwrap();
        assert_eq!(action_names(&death.frames[0]), vec!["BossExplode"]);
        let spawn = carrier
            .iter()
            .find(|m| m.name == "carrier_move_spawn")
            .unwrap();
        assert_eq!(spawn.end, Some("carrier_run"));
        assert_eq!(action_names(&spawn.frames[6]), vec!["carrier_prep_spawn"]);
        assert_eq!(action_names(&spawn.frames[7]), vec!["carrier_start_spawn"]);
        assert_eq!(action_names(&spawn.frames[8]), vec!["carrier_ready_spawn"]);
        assert_eq!(action_names(&spawn.frames[11]), vec!["carrier_spawn_check"]);
        let widow2 = overlay_moves_for("monster_widow2").unwrap();
        let walk = widow2
            .iter()
            .find(|m| m.name == "widow2_move_walk")
            .unwrap();
        assert_eq!(action_names(&walk.frames[0]), vec!["widow2_step"]);
        assert_eq!(action_names(&walk.frames[5]), vec!["widow2_step"]);
        // Classnames without overlay return owned classic copies / None.
        assert!(!has_overlay("monster_widow"));
        assert!(overlay_moves_for("monster_widow").is_none());
        assert!(overlay_moves_for("monster_nope").is_none());
        let plain = rerelease_missionpack_moves("monster_nope", ROGUE_STALKER_MOVES);
        assert_eq!(plain.len(), ROGUE_STALKER_MOVES.len());
        assert_eq!(plain[0].name, ROGUE_STALKER_MOVES[0].name);
    }
}
