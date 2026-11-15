// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 local-entity kernels. Pure core of
//! `src/content/q3/presentation/local-entities.ts` (cg_localents.c):
//! pool limits, entity flags, and remaining-life math.

pub const MAX_LOCAL_ENTITIES: usize = 512;
pub const PUFF_DONT_SCALE: i32 = 1;
pub const TUMBLE: i32 = 2;
pub const SOUND1: i32 = 4;
pub const SOUND2: i32 = 8;
pub const ENTITYNUM_WORLD: i32 = 1022;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Remaining life fraction: (endTime - time) * lifeRate.
pub fn remaining(end_time: i32, time: i32, life_rate: f64) -> f64 {
    f(f(end_time.wrapping_sub(time) as f64) * life_rate)
}

/// Expired when the end time passed.
pub fn expired(end_time: i32, time: i32) -> bool {
    time > end_time
}

/// Pool slot backlink: previous index of slot i in an initialized ring.
pub fn ring_next(index: usize, count: usize) -> i32 {
    if index + 1 == count {
        -1
    } else {
        (index + 1) as i32
    }
}

#[cfg(test)]
mod q3_local_entities_tests {
    use super::*;

    #[test]
    fn constants() {
        assert_eq!(MAX_LOCAL_ENTITIES, 512);
        assert_eq!(PUFF_DONT_SCALE, 1);
        assert_eq!(TUMBLE, 2);
        assert_eq!(SOUND1, 4);
        assert_eq!(SOUND2, 8);
        assert_eq!(ENTITYNUM_WORLD, 1022);
    }

    #[test]
    fn life() {
        assert_eq!(remaining(2000, 1000, 0.001), 1.0);
        assert_eq!(remaining(1500, 1000, 0.002), 1.0);
        assert!(!expired(2000, 1000));
        assert!(expired(1000, 1001));
        assert_eq!(ring_next(0, 512), 1);
        assert_eq!(ring_next(511, 512), -1);
        assert_eq!(ring_next(5, 10), 6);
    }
}
