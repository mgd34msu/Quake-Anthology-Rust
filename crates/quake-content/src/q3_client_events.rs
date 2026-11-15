// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 client-events kernels. Pure core of
//! `src/content/q3/team-arena/client-events.ts`: the two-slot
//! predictable-event ring, fall damage, and holdable dispatch.

/// Event ring slots.
pub const EVENT_RING_SLOTS: usize = 2;
/// Fall damage: medium/far.
pub const FALL_DAMAGE_MEDIUM: i32 = 5;
pub const FALL_DAMAGE_FAR: i32 = 10;
/// Pain debounce after fall damage.
pub const FALL_PAIN_DEBOUNCE: i32 = 200;
/// Means of death for falls.
pub const MOD_FALLING: i32 = 19;
/// dmflags bit disabling fall damage.
pub const DMFLAG_NO_FALLING: i32 = 8;
/// Holdable heal amount.
pub const HOLDABLE_HEAL: i32 = 25;
/// Invulnerability duration.
pub const INVULNERABILITY_TIME: i32 = 10000;
/// Team numbers.
pub const TEAM_RED: i32 = 1;
pub const TEAM_BLUE: i32 = 2;
/// Harvester gametype.
pub const GT_HARVESTER: i32 = 7;

/// Oldest event sequence: sequence - 2, clamped to the incoming value.
pub fn oldest_event(sequence: i32, old: i32) -> i32 {
    let oldest = sequence - EVENT_RING_SLOTS as i32;
    if old < oldest {
        oldest
    } else {
        old
    }
}

/// Ring slot for an event sequence index.
pub fn event_slot(sequence: i32) -> usize {
    (sequence & 1) as usize
}

/// Fall damage for far vs medium.
pub fn fall_damage(far: bool) -> i32 {
    if far {
        FALL_DAMAGE_FAR
    } else {
        FALL_DAMAGE_MEDIUM
    }
}

/// Pain debounce time after a fall.
pub fn fall_pain_debounce(time: i32) -> i32 {
    time + FALL_PAIN_DEBOUNCE
}

/// Fall damage applies unless the no-falling dmflag is set and the
/// entity is a player.
pub fn fall_applies(is_player: bool, dmflags: i32) -> bool {
    is_player && (dmflags & DMFLAG_NO_FALLING) == 0
}

/// Holdable health after medkit (+25, int32-truncated).
pub fn holdable_health(max_health: i32) -> i32 {
    max_health + HOLDABLE_HEAL
}

/// Invulnerability deadline.
pub fn invulnerability_deadline(time: i32) -> i32 {
    time + INVULNERABILITY_TIME
}

/// Flag priority on teleport: red, blue, neutral, none.
pub fn teleport_flag(red: bool, blue: bool, neutral: bool) -> i32 {
    if red {
        7 // PW_REDFLAG
    } else if blue {
        8 // PW_BLUEFLAG
    } else if neutral {
        9 // PW_NEUTRALFLAG
    } else {
        0 // PW_NONE
    }
}

/// Dropped flag count from the remaining powerup time.
pub fn flag_drop_count(powerup_time: i32, time: i32) -> i32 {
    let remaining = (powerup_time - time) / 1000;
    remaining.max(1)
}

/// Harvester cube spawnflags: opposite team of the carrier.
pub fn cube_spawnflags(session_team: i32) -> i32 {
    if session_team == TEAM_RED {
        TEAM_BLUE
    } else {
        TEAM_RED
    }
}

#[cfg(test)]
mod q3_client_events_tests {
    use super::*;

    #[test]
    fn ring_and_fall() {
        assert_eq!(oldest_event(10, 0), 8);
        assert_eq!(oldest_event(10, 9), 9);
        assert_eq!(event_slot(5), 1);
        assert_eq!(event_slot(4), 0);
        assert_eq!(fall_damage(true), 10);
        assert_eq!(fall_damage(false), 5);
        assert_eq!(MOD_FALLING, 19);
        assert_eq!(fall_pain_debounce(1000), 1200);
        assert!(fall_applies(true, 0));
        assert!(!fall_applies(true, DMFLAG_NO_FALLING));
        assert!(!fall_applies(false, 0));
    }

    #[test]
    fn holdables_and_drops() {
        assert_eq!(holdable_health(100), 125);
        assert_eq!(invulnerability_deadline(5000), 15000);
        assert_eq!(teleport_flag(true, true, false), 7);
        assert_eq!(teleport_flag(false, true, true), 8);
        assert_eq!(teleport_flag(false, false, true), 9);
        assert_eq!(teleport_flag(false, false, false), 0);
        assert_eq!(flag_drop_count(8000, 1000), 7);
        assert_eq!(flag_drop_count(1500, 1000), 1);
        assert_eq!(cube_spawnflags(TEAM_RED), TEAM_BLUE);
        assert_eq!(cube_spawnflags(TEAM_BLUE), TEAM_RED);
        assert_eq!(GT_HARVESTER, 7);
    }
}
