// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 arenas kernels. Pure core of
//! `src/content/q3/team-arena/arenas.ts` (g_arenas.c): podium offsets and
//! timers, postgame message shapes, and victory-pad terms.

pub const CONTENTS_SOLID: i32 = 1;
pub const CONTENTS_PLAYERCLIP: i32 = 0x10000;
pub const CONTENTS_BODY: i32 = 0x200_0000;
pub const RANK_TIED_FLAG: i32 = 0x4000;
pub const ANIM_TOGGLEBIT: i32 = 128;
pub const TIMER_GESTURE: i32 = 34 * 66 + 50;
pub const PODIUM_MODEL: &str = "models/mapobjects/podium/podium4.md3";
pub const OFFSET_FIRST: [f64; 3] = [0.0, 0.0, 74.0];
pub const OFFSET_SECOND: [f64; 3] = [-10.0, 60.0, 54.0];
pub const OFFSET_THIRD: [f64; 3] = [-19.0, -60.0, 45.0];
pub const PODIUM_THINK: i32 = 100;
pub const CELEBRATE_DELAY: i32 = 2000;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Podium placement rank: tie bit cleared.
pub fn podium_place(rank: i32) -> i32 {
    rank & !RANK_TIED_FLAG
}

/// Celebrate torso animation: toggle bit flipped, gesture forced.
pub fn celebrate_anim(torso_anim: i32, gesture: i32) -> i32 {
    ((torso_anim & ANIM_TOGGLEBIT) ^ ANIM_TOGGLEBIT) | gesture
}

/// Stop-celebrate torso animation by weapon (gauntlet uses STAND2).
pub fn stop_anim(gauntlet: bool) -> i32 {
    if gauntlet {
        12
    } else {
        11
    }
}

/// Postgame spectator message tail (missionpack carries more zeros).
pub fn postgame_spectator(missionpack: bool, num_non_spectators: i32, player: i32) -> String {
    if missionpack {
        format!(
            "postgame {} {} 0 0 0 0 0 0 0 0 0 0 0",
            num_non_spectators, player
        )
    } else {
        format!("postgame {} {} 0 0 0 0 0 0", num_non_spectators, player)
    }
}

#[cfg(test)]
mod q3_arenas_tests {
    use super::*;

    #[test]
    fn podium() {
        assert_eq!(CONTENTS_SOLID, 1);
        assert_eq!(CONTENTS_PLAYERCLIP, 0x10000);
        assert_eq!(CONTENTS_BODY, 0x2000000);
        assert_eq!(RANK_TIED_FLAG, 0x4000);
        assert_eq!(ANIM_TOGGLEBIT, 128);
        assert_eq!(TIMER_GESTURE, 2294);
        assert_eq!(PODIUM_MODEL, "models/mapobjects/podium/podium4.md3");
        assert_eq!(OFFSET_FIRST, [0.0, 0.0, 74.0]);
        assert_eq!(OFFSET_SECOND, [-10.0, 60.0, 54.0]);
        assert_eq!(OFFSET_THIRD, [-19.0, -60.0, 45.0]);
        assert_eq!(podium_place(0x4002), 2);
        assert_eq!(podium_place(0), 0);
        assert_eq!(celebrate_anim(11, 0), 128);
        assert_eq!(celebrate_anim(128, 0), 0);
        assert_eq!(stop_anim(true), 12);
        assert_eq!(stop_anim(false), 11);
        assert_eq!(PODIUM_THINK, 100);
        assert_eq!(CELEBRATE_DELAY, 2000);
    }

    #[test]
    fn postgame() {
        assert_eq!(postgame_spectator(false, 2, 0), "postgame 2 0 0 0 0 0 0 0");
        assert_eq!(
            postgame_spectator(true, 2, 0),
            "postgame 2 0 0 0 0 0 0 0 0 0 0 0 0"
        );
    }
}
