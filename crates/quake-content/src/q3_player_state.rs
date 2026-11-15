// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 player-state kernels. Pure core of
//! `src/content/q3/base/shared/player-state.ts`: event name table (bg_misc.c
//! eventnames, EV_OBELISKPAIN omitted), slot sizes, event ring, and the
//! predictable-event debug line format.

pub const ENTITYNUM_WORLD: i32 = 1022;
pub const ENTITYNUM_NONE: i32 = 1023;
pub const STAT_SLOTS: usize = 16;
pub const PERSISTANT_SLOTS: usize = 16;
pub const POWERUP_SLOTS: usize = 16;
pub const AMMO_SLOTS: usize = 16;
pub const EVENT_SLOTS: usize = 2;
pub const DEBUG_EVENTS_MAX: usize = 255;

/// bg_misc.c eventnames table (EV_OBELISKPAIN entry omitted in source).
pub const EVENT_NAMES: &[&str] = &[
    "EV_NONE",
    "EV_FOOTSTEP",
    "EV_FOOTSTEP_METAL",
    "EV_FOOTSPLASH",
    "EV_FOOTWADE",
    "EV_SWIM",
    "EV_STEP_4",
    "EV_STEP_8",
    "EV_STEP_12",
    "EV_STEP_16",
    "EV_FALL_SHORT",
    "EV_FALL_MEDIUM",
    "EV_FALL_FAR",
    "EV_JUMP_PAD",
    "EV_JUMP",
    "EV_WATER_TOUCH",
    "EV_WATER_LEAVE",
    "EV_WATER_UNDER",
    "EV_WATER_CLEAR",
    "EV_ITEM_PICKUP",
    "EV_GLOBAL_ITEM_PICKUP",
    "EV_NOAMMO",
    "EV_CHANGE_WEAPON",
    "EV_FIRE_WEAPON",
    "EV_USE_ITEM0",
    "EV_USE_ITEM1",
    "EV_USE_ITEM2",
    "EV_USE_ITEM3",
    "EV_USE_ITEM4",
    "EV_USE_ITEM5",
    "EV_USE_ITEM6",
    "EV_USE_ITEM7",
    "EV_USE_ITEM8",
    "EV_USE_ITEM9",
    "EV_USE_ITEM10",
    "EV_USE_ITEM11",
    "EV_USE_ITEM12",
    "EV_USE_ITEM13",
    "EV_USE_ITEM14",
    "EV_USE_ITEM15",
    "EV_ITEM_RESPAWN",
    "EV_ITEM_POP",
    "EV_PLAYER_TELEPORT_IN",
    "EV_PLAYER_TELEPORT_OUT",
    "EV_GRENADE_BOUNCE",
    "EV_GENERAL_SOUND",
    "EV_GLOBAL_SOUND",
    "EV_GLOBAL_TEAM_SOUND",
    "EV_BULLET_HIT_FLESH",
    "EV_BULLET_HIT_WALL",
    "EV_MISSILE_HIT",
    "EV_MISSILE_MISS",
    "EV_MISSILE_MISS_METAL",
    "EV_RAILTRAIL",
    "EV_SHOTGUN",
    "EV_BULLET",
    "EV_PAIN",
    "EV_DEATH1",
    "EV_DEATH2",
    "EV_DEATH3",
    "EV_OBITUARY",
    "EV_POWERUP_QUAD",
    "EV_POWERUP_BATTLESUIT",
    "EV_POWERUP_REGEN",
    "EV_GIB_PLAYER",
    "EV_SCOREPLUM",
    "EV_PROXIMITY_MINE_STICK",
    "EV_PROXIMITY_MINE_TRIGGER",
    "EV_KAMIKAZE",
    "EV_OBELISKEXPLODE",
    "EV_INVUL_IMPACT",
    "EV_JUICED",
    "EV_LIGHTNINGBOLT",
    "EV_DEBUG_LINE",
    "EV_STOPLOOPINGSOUND",
    "EV_TAUNT",
];

/// Event-name lookup; out-of-range events have no entry.
pub fn event_name(event: i32) -> Option<&'static str> {
    EVENT_NAMES.get(event as usize).copied()
}

/// Event ring slot for a sequence number.
pub fn event_slot(sequence: i32) -> usize {
    (sequence & 1) as usize
}

/// Q3 source entity number for a ground hit.
pub fn source_number(kind: &str, native_slot: Option<i32>) -> i32 {
    match kind {
        "world" => ENTITYNUM_WORLD,
        "none" => ENTITYNUM_NONE,
        _ => native_slot.unwrap_or(ENTITYNUM_NONE),
    }
}

/// Predictable-event debug line (game/cgame label, 5-wide sequence,
/// 20-wide event name).
pub fn event_debug_line(
    in_cgame: bool,
    framecount: i32,
    sequence: i32,
    event: i32,
    parameter: i32,
) -> Option<String> {
    let name = event_name(event)?;
    let label = if in_cgame { "Cgame" } else { " game" };
    Some(format!(
        "{} event svt {:>5} -> {:>5}: num = {:>20} parm {}\n",
        label, framecount, sequence, name, parameter
    ))
}

#[cfg(test)]
mod q3_player_state_tests {
    use super::*;

    #[test]
    fn source_numbers() {
        assert_eq!(source_number("world", None), ENTITYNUM_WORLD);
        assert_eq!(source_number("none", Some(5)), ENTITYNUM_NONE);
        assert_eq!(source_number("actor", Some(7)), 7);
        assert_eq!(source_number("actor", None), ENTITYNUM_NONE);
    }

    #[test]
    fn event_table() {
        assert_eq!(EVENT_NAMES.len(), 76);
        assert_eq!(event_name(0), Some("EV_NONE"));
        assert_eq!(event_name(23), Some("EV_FIRE_WEAPON"));
        assert_eq!(event_name(45), Some("EV_GENERAL_SOUND"));
        assert_eq!(event_name(75), Some("EV_TAUNT"));
        assert_eq!(event_name(76), None);
        assert_eq!(event_name(-1), None);
        assert_eq!(ENTITYNUM_WORLD, 1022);
        assert_eq!(ENTITYNUM_NONE, 1023);
        assert_eq!(STAT_SLOTS, 16);
        assert_eq!(PERSISTANT_SLOTS, 16);
        assert_eq!(POWERUP_SLOTS, 16);
        assert_eq!(AMMO_SLOTS, 16);
        assert_eq!(EVENT_SLOTS, 2);
        assert_eq!(DEBUG_EVENTS_MAX, 255);
    }

    #[test]
    fn ring_and_debug() {
        assert_eq!(event_slot(0), 0);
        assert_eq!(event_slot(1), 1);
        assert_eq!(event_slot(2), 0);
        assert_eq!(event_slot(7), 1);
        assert_eq!(
            event_debug_line(false, 12, 34, 23, 7),
            Some(" game event svt    12 ->    34: num =       EV_FIRE_WEAPON parm 7\n".to_string())
        );
        assert_eq!(
            event_debug_line(true, 1, 2, 0, 0),
            Some("Cgame event svt     1 ->     2: num =              EV_NONE parm 0\n".to_string())
        );
        assert_eq!(event_debug_line(false, 1, 2, 999, 0), None);
    }
}
