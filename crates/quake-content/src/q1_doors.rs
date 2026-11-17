// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 doors, buttons, platforms. Port of the pure core of
//! `src/content/q1/foundation/movers.ts` (doors.qc/button.qc/plats.qc).
//! Live door decisions are pure kernels here; host sound/move wiring stays out.

/// Crusher spawnflag bits.
pub const DOOR_CRUSHER: i32 = 64;
pub const DOOR_NONSOLID: i32 = 4096;

/// Door sound by sounds index and motion.
pub fn door_sound(sounds: i32, moving: bool) -> &'static str {
    match sounds {
        1 => {
            if moving {
                "doors/doormv1.wav"
            } else {
                "doors/drclos4.wav"
            }
        }
        2 => {
            if moving {
                "doors/hydro1.wav"
            } else {
                "doors/hydro2.wav"
            }
        }
        3 => {
            if moving {
                "doors/stndr1.wav"
            } else {
                "doors/stndr2.wav"
            }
        }
        4 => {
            if moving {
                "doors/ddoor1.wav"
            } else {
                "doors/ddoor2.wav"
            }
        }
        _ => "misc/null.wav",
    }
}

/// Door sound pair table.
pub const DOOR_SOUND_PAIRS: [(&str, &str); 5] = [
    ("misc/null.wav", "misc/null.wav"),
    ("doors/drclos4.wav", "doors/doormv1.wav"),
    ("doors/hydro1.wav", "doors/hydro2.wav"),
    ("doors/stndr1.wav", "doors/stndr2.wav"),
    ("doors/ddoor1.wav", "doors/ddoor2.wav"),
];

/// Entity world type: authored field wins (1-3 -> 0-2), else the world type.
pub fn entity_world_type(has_authored: bool, authored: f64, world_type: f64) -> f64 {
    if has_authored && authored > 0.0 && authored <= 3.0 {
        authored - 1.0
    } else {
        world_type
    }
}

/// Key sound pair by world type.
pub fn key_sounds(world_type: i32) -> Option<(&'static str, &'static str)> {
    Some(match world_type {
        0 => ("doors/medtry.wav", "doors/meduse.wav"),
        1 => ("doors/runetry.wav", "doors/runeuse.wav"),
        2 => ("doors/basetry.wav", "doors/baseuse.wav"),
        _ => return None,
    })
}

/// Door spawn defaults: speed 100, wait 3, damage 2; spawnflags 24 forces -1.
pub fn door_defaults(spawnflags: i32, speed: f64, wait: f64, damage: f64) -> (f64, f64, f64) {
    let speed = if speed != 0.0 { speed } else { 100.0 };
    let wait = if spawnflags & 24 != 0 {
        -1.0
    } else if wait != 0.0 {
        wait
    } else {
        3.0
    };
    let damage = if damage != 0.0 { damage } else { 2.0 };
    (speed, wait, damage)
}

/// Door travel distance by edition: rerelease absolute-direction dot,
/// classic signed dot (abs).
pub fn door_distance(movedir: [f64; 3], size: [f64; 3], lip: f64, rerelease: bool) -> f64 {
    let dot = |v: [f64; 3]| v[0] * size[0] + v[1] * size[1] + v[2] * size[2];
    let distance = if rerelease {
        dot([movedir[0].abs(), movedir[1].abs(), movedir[2].abs()])
    } else {
        dot(movedir).abs()
    };
    let lip = if lip != 0.0 { lip } else { 8.0 };
    distance - lip
}

/// Door solids: sourceDoorKeys + flag 4096 -> none, else bsp.
pub fn door_solid(source_door_keys: bool, spawnflags: i32) -> &'static str {
    if source_door_keys && spawnflags & DOOR_NONSOLID != 0 {
        "none"
    } else {
        "bsp"
    }
}

/// Door spawnflag bits beyond the crusher/nonsolid pair above:
/// start-open (1), gold-key lock (8), silver-key lock (16), toggle (32).
pub const DOOR_START_OPEN: i32 = 1;
pub const DOOR_GOLD_KEY: i32 = 8;
pub const DOOR_SILVER_KEY: i32 = 16;
pub const DOOR_TOGGLE: i32 = 32;

/// Touch debounce seconds: door_touch re-arms after 2, door trigger after 1.
pub const DOOR_TOUCH_DEBOUNCE: f64 = 2.0;
pub const DOOR_TRIGGER_DEBOUNCE: f64 = 1.0;

/// Closing speed (doorDown): MG1/MG3 `speed2` wins when source door
/// keys are on and it is set, else the opening `speed`.
pub fn door_closing_speed(source_door_keys: bool, speed2: f64, speed: f64) -> f64 {
    if source_door_keys && speed2 != 0.0 {
        speed2
    } else {
        speed
    }
}

/// Auto-close gate shared by doorUp (from "top") and door_hit_top:
/// a non-negative wait on a non-toggle door schedules door_go_down
/// at ltime + wait.
pub fn door_schedules_close(wait: f64, spawnflags: i32) -> bool {
    wait >= 0.0 && spawnflags & DOOR_TOGGLE == 0
}

/// What doorUp does for the current state word ("bottom"/"down"/"up"/"top").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DoorUpAction {
    /// Already opening, or open with no auto-close to re-arm.
    Ignore,
    /// Open ("top"): push the scheduled close out to ltime + wait.
    RescheduleClose,
    /// Start opening toward pos2 (also fires use-targets).
    GoUp,
}

/// doorUp decision: "up" ignores, "top" only re-arms the close,
/// anything else opens.
pub fn door_up_action(state: &str, wait: f64, spawnflags: i32) -> DoorUpAction {
    match state {
        "up" => DoorUpAction::Ignore,
        "top" => {
            if door_schedules_close(wait, spawnflags) {
                DoorUpAction::RescheduleClose
            } else {
                DoorUpAction::Ignore
            }
        }
        _ => DoorUpAction::GoUp,
    }
}

/// doorUse toggle decision, taken on the group master: a toggle door
/// (flag 32) that is opening or open closes instead of opening.
pub fn door_use_goes_down(spawnflags: i32, state: &str) -> bool {
    spawnflags & DOOR_TOGGLE != 0 && (state == "up" || state == "top")
}

/// Authored `movedir` travel (authoredMoveDirection): only with
/// source door keys, an authored field, and a non-zero vector.
pub fn authored_move_direction(
    source_door_keys: bool,
    has_movedir: bool,
    movedir: [f64; 3],
) -> Option<[f64; 3]> {
    if source_door_keys && has_movedir && movedir != [0.0, 0.0, 0.0] {
        Some(movedir)
    } else {
        None
    }
}

/// Open position (pos2): an authored movedir is the whole travel,
/// else closed + movedir * travel where travel is `door_distance`
/// (distance minus lip). Buttons share this with lip 4.
pub fn door_target(
    origin: [f64; 3],
    movedir: [f64; 3],
    travel: f64,
    authored: Option<[f64; 3]>,
) -> [f64; 3] {
    let offset = authored.unwrap_or([
        movedir[0] * travel,
        movedir[1] * travel,
        movedir[2] * travel,
    ]);
    [
        origin[0] + offset[0],
        origin[1] + offset[1],
        origin[2] + offset[2],
    ]
}

/// Start-open doors (flag 1) swap pos1/pos2 and spawn at the new
/// pos1; returns (pos1, pos2) after the swap decision.
pub fn door_open_positions(
    pos1: [f64; 3],
    pos2: [f64; 3],
    spawnflags: i32,
) -> ([f64; 3], [f64; 3]) {
    if spawnflags & DOOR_START_OPEN != 0 {
        (pos2, pos1)
    } else {
        (pos1, pos2)
    }
}

/// Key a door or button is locked with (lockKey).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LockKey {
    Gold,
    Silver,
}

/// Lock key by spawnflags: gold (8) is checked before silver (16).
/// door_use checks the group master, door_touch the touched door.
pub fn lock_key(spawnflags: i32) -> Option<LockKey> {
    if spawnflags & DOOR_GOLD_KEY != 0 {
        Some(LockKey::Gold)
    } else if spawnflags & DOOR_SILVER_KEY != 0 {
        Some(LockKey::Silver)
    } else {
        None
    }
}

/// Inventory item id of a lock key.
pub fn lock_key_id(key: LockKey) -> &'static str {
    match key {
        LockKey::Gold => "q1:key/gold",
        LockKey::Silver => "q1:key/silver",
    }
}

/// Locked "try" sound by resolved world type (keyMessage). Unlike
/// the spawn precache list in `key_sounds`, any world type other
/// than rune (1) or base (2) falls back to medieval.
pub fn key_try_sound(world_type: i32) -> &'static str {
    match world_type {
        2 => "doors/basetry.wav",
        1 => "doors/runetry.wav",
        _ => "doors/medtry.wav",
    }
}

/// Key "use" sound by resolved world type (keyUseSound, played on
/// the item channel). Same medieval fallback as `key_try_sound`.
pub fn key_use_sound(world_type: i32) -> &'static str {
    match world_type {
        2 => "doors/baseuse.wav",
        1 => "doors/runeuse.wav",
        _ => "doors/meduse.wav",
    }
}

/// "You need the ... key" message id (keyMessage):
/// `$qc_need_{gold|silver}_{keycard|runekey|key}` by resolved
/// world type (resolve with `entity_world_type` first).
pub fn key_need_message(key: LockKey, world_type: i32) -> String {
    let color = match key {
        LockKey::Gold => "gold",
        LockKey::Silver => "silver",
    };
    let noun = match world_type {
        2 => "keycard",
        1 => "runekey",
        _ => "key",
    };
    format!("$qc_need_{color}_{noun}")
}

/// Next door in the link ring (door_touch unlock clears touch on
/// the touched door and this one only). `index` is the touched
/// door's ring position; an empty ring yields 0 and has no next.
pub fn door_touch_next_index(index: usize, ring_len: usize) -> usize {
    (index + 1) % ring_len.max(1)
}

/// What door_blocked does after dealing crush damage (damage is
/// dealt in every case).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DoorBlockedAction {
    /// Source crusher (flag 64 with source door keys): keep crushing.
    StayCrushing,
    /// Was closing ("down"): reverse by opening.
    ReverseUp,
    /// Was not closing: reverse by closing.
    ReverseDown,
    /// Negative wait: no reversal.
    NoReverse,
}

/// door_blocked decision: crusher doors never reverse, otherwise a
/// non-negative wait reverses away from the current motion.
pub fn door_blocked_action(
    source_door_keys: bool,
    spawnflags: i32,
    wait: f64,
    state: &str,
) -> DoorBlockedAction {
    if source_door_keys && spawnflags & DOOR_CRUSHER != 0 {
        return DoorBlockedAction::StayCrushing;
    }
    if wait < 0.0 {
        return DoorBlockedAction::NoReverse;
    }
    if state == "down" {
        DoorBlockedAction::ReverseUp
    } else {
        DoorBlockedAction::ReverseDown
    }
}

#[cfg(test)]
mod door_tests {
    use super::*;

    #[test]
    fn sound_cases() {
        assert_eq!(door_sound(1, true), "doors/doormv1.wav");
        assert_eq!(door_sound(1, false), "doors/drclos4.wav");
        assert_eq!(door_sound(4, false), "doors/ddoor2.wav");
        assert_eq!(door_sound(0, true), "misc/null.wav");
        assert_eq!(door_sound(9, true), "misc/null.wav");
        assert_eq!(
            DOOR_SOUND_PAIRS[2],
            ("doors/hydro1.wav", "doors/hydro2.wav")
        );
    }

    #[test]
    fn default_cases() {
        assert_eq!(entity_world_type(true, 2.0, 0.0), 1.0);
        assert_eq!(entity_world_type(false, 0.0, 1.0), 1.0);
        assert_eq!(entity_world_type(true, 5.0, 1.0), 1.0);
        assert_eq!(
            key_sounds(1),
            Some(("doors/runetry.wav", "doors/runeuse.wav"))
        );
        assert_eq!(key_sounds(3), None);
        assert_eq!(door_defaults(0, 0.0, 0.0, 0.0), (100.0, 3.0, 2.0));
        assert_eq!(door_defaults(24, 200.0, 1.0, 5.0), (200.0, -1.0, 5.0));
        assert!(
            (door_distance([1.0, 0.0, 0.0], [100.0, 50.0, 20.0], 0.0, true) - 92.0).abs() < 1e-9
        );
        assert!(
            (door_distance([-1.0, 0.0, 0.0], [100.0, 50.0, 20.0], 0.0, false) - 92.0).abs() < 1e-9
        );
        assert_eq!(door_solid(true, DOOR_NONSOLID), "none");
        assert_eq!(door_solid(false, DOOR_NONSOLID), "bsp");
    }
}
