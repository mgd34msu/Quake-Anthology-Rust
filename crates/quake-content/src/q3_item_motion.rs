// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 item motion kernels. Pure core of
//! `src/content/q3/base/game/item-motion.ts` (g_items.c): launch/drop
//! terms, bounce hit times, and team-drop gates.

pub const ITEM_RADIUS: f64 = 15.0;
pub const CONTENTS_SOLID: i32 = 0x1;
pub const CONTENTS_PLAYERCLIP: i32 = 0x10000;
pub const CONTENTS_TRIGGER: i32 = 0x4000_0000;
pub const EF_BOUNCE_HALF: i32 = 0x20;
pub const DROPPED_ITEM_LIFETIME: i32 = 30_000;
pub const SETTLE_DELTA_Z: f64 = 40.0;
pub const DROP_FORWARD_SPEED: f64 = 150.0;
pub const DROP_LIFT_BASE: f64 = 200.0;
pub const DROP_LIFT_SPREAD: f64 = 50.0;
pub const GT_CTF: i32 = 4;
pub const GT_1FCTF: i32 = 5;
pub const IT_TEAM: i32 = 8;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Bounce hit time: previous + elapsed * fraction (int-truncated chain).
pub fn bounce_hit_time(previous: i32, time: i32, fraction: f64) -> i32 {
    let elapsed = f((time.wrapping_sub(previous)) as f64);
    let hit = f(f(previous as f64) + f(elapsed * f(fraction)));
    hit as i64 as i32
}

/// Settle gate: upward normal with a slow vertical rebound.
pub fn settle_bounce(normal_z: f64, delta_z: f64) -> bool {
    normal_z > 0.0 && delta_z < SETTLE_DELTA_Z
}

/// Special team drop: CTF always, 1FCTF only under missionpack.
pub fn is_special_team_drop(missionpack: bool, game_type: i32, item_type: i32) -> bool {
    if item_type != IT_TEAM {
        return false;
    }
    game_type == GT_CTF || (missionpack && game_type == GT_1FCTF)
}

/// Dropped-item expiry nextthink (wrapping).
pub fn drop_expiry(time: i32) -> i32 {
    time.wrapping_add(DROPPED_ITEM_LIFETIME)
}

/// Drop lift velocity from crandom.
pub fn drop_lift(crandom: f64) -> f64 {
    f(DROP_LIFT_BASE + f(crandom * DROP_LIFT_SPREAD))
}

/// Drop velocity: 150 forward plus lift on z.
pub fn drop_velocity(forward: [f64; 3], lift: f64) -> [f64; 3] {
    [
        forward[0] * DROP_FORWARD_SPEED,
        forward[1] * DROP_FORWARD_SPEED,
        f(forward[2] * DROP_FORWARD_SPEED + lift),
    ]
}

#[cfg(test)]
mod q3_item_motion_tests {
    use super::*;

    #[test]
    fn constants() {
        assert_eq!(ITEM_RADIUS, 15.0);
        assert_eq!(CONTENTS_SOLID, 1);
        assert_eq!(CONTENTS_PLAYERCLIP, 0x10000);
        assert_eq!(CONTENTS_TRIGGER, 0x40000000);
        assert_eq!(EF_BOUNCE_HALF, 0x20);
        assert_eq!(DROPPED_ITEM_LIFETIME, 30000);
    }

    #[test]
    fn motion() {
        assert_eq!(bounce_hit_time(1000, 1100, 1.0), 1100);
        assert_eq!(bounce_hit_time(1000, 1100, 0.5), 1050);
        assert_eq!(bounce_hit_time(1000, 1100, 0.0), 1000);
        assert!(settle_bounce(0.5, 30.0));
        assert!(!settle_bounce(0.5, 40.0));
        assert!(!settle_bounce(0.0, 30.0));
        assert!(is_special_team_drop(false, GT_CTF, IT_TEAM));
        assert!(is_special_team_drop(true, GT_1FCTF, IT_TEAM));
        assert!(!is_special_team_drop(false, GT_1FCTF, IT_TEAM));
        assert!(!is_special_team_drop(false, GT_CTF, 1));
        assert_eq!(drop_expiry(1000), 31000);
        assert_eq!(drop_lift(0.5), 225.0);
        assert_eq!(drop_lift(-1.0), 150.0);
        assert_eq!(drop_velocity([1.0, 0.0, 0.0], 225.0), [150.0, 0.0, 225.0]);
    }
}
