// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 entity pool kernels. Pure core of
//! `src/content/q3/base/game/entities.ts` (g_utils.c + event timing):
//! slot initialization, spawn cooldowns, and pool count bounds.

pub const MAX_CLIENTS: usize = 64;
pub const MAX_GENTITIES: usize = 1024;
pub const ENTITYNUM_WORLD: usize = 1022;
pub const ENTITYNUM_NONE: i32 = 1023;
pub const ET_EVENTS: i32 = 13;
pub const SPAWN_COOLDOWN: i32 = 2000;
pub const REUSE_WINDOW: i32 = 1000;
pub const INIT_CLASSNAME: &str = "noclass";
pub const FREED_CLASSNAME: &str = "freed";
pub const TEMP_CLASSNAME: &str = "tempEntity";
pub const GRAPPLE_DEATH_BASE: i32 = 23;
pub const GRAPPLE_DEATH_MISSIONPACK: i32 = 28;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Grapple death MOD by product.
pub fn grapple_death(missionpack: bool) -> i32 {
    if missionpack {
        GRAPPLE_DEATH_MISSIONPACK
    } else {
        GRAPPLE_DEATH_BASE
    }
}

/// Pool count bounds: numEntities in [64, 1022], maxClients in [1, 64].
pub fn valid_pool_counts(num_entities: i32, max_clients: i32) -> bool {
    (64..=1022).contains(&num_entities) && (1..=64).contains(&max_clients)
}

/// Spawn slot search: skip used slots and fresh frees inside the window.
pub fn spawn_skips(inuse: bool, freetime: i32, map_start: i32, now: i32) -> bool {
    if inuse {
        return true;
    }
    freetime > map_start.wrapping_add(SPAWN_COOLDOWN) && now.wrapping_sub(freetime) < REUSE_WINDOW
}

/// Temp entity type from an event id.
pub fn temp_etype(event: i32) -> i32 {
    ET_EVENTS + event
}

/// Event lifetime status names.
pub fn event_status(active: bool, waiting: bool, freed: bool) -> u8 {
    if freed {
        3
    } else if waiting {
        2
    } else if active {
        1
    } else {
        0
    }
}

#[cfg(test)]
mod q3_entities_pool_tests {
    use super::*;

    #[test]
    fn constants() {
        assert_eq!(MAX_CLIENTS, 64);
        assert_eq!(MAX_GENTITIES, 1024);
        assert_eq!(ENTITYNUM_WORLD, 1022);
        assert_eq!(ENTITYNUM_NONE, 1023);
        assert_eq!(ET_EVENTS, 13);
        assert_eq!(INIT_CLASSNAME, "noclass");
        assert_eq!(FREED_CLASSNAME, "freed");
        assert_eq!(TEMP_CLASSNAME, "tempEntity");
        assert_eq!(grapple_death(false), 23);
        assert_eq!(grapple_death(true), 28);
    }

    #[test]
    fn pools() {
        assert!(valid_pool_counts(64, 1));
        assert!(valid_pool_counts(1022, 64));
        assert!(!valid_pool_counts(63, 1));
        assert!(!valid_pool_counts(1023, 64));
        assert!(!valid_pool_counts(64, 0));
        assert!(spawn_skips(true, 0, 0, 0));
        assert!(spawn_skips(false, 5000, 0, 5500));
        assert!(!spawn_skips(false, 5000, 0, 7000));
        assert!(!spawn_skips(false, 1500, 0, 1600));
        assert_eq!(temp_etype(3), 16);
        assert_eq!(event_status(false, false, false), 0);
        assert_eq!(event_status(true, false, false), 1);
        assert_eq!(event_status(false, true, false), 2);
        assert_eq!(event_status(true, true, true), 3);
    }
}
