// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 base monster kernels. Pure core of
//! `src/content/q1/base/monsters.ts`, `provider.ts`.

/// Classic frame shift: knight_atk2-10 / old_thrash13-20 -> +1.
pub fn classic_frame_shift(name: &str) -> i32 {
    if let Some(digits) = name.strip_prefix("knight_atk") {
        digits
            .parse::<i32>()
            .map(|index| if (2..=10).contains(&index) { 1 } else { 0 })
            .unwrap_or(0)
    } else if let Some(digits) = name.strip_prefix("old_thrash") {
        digits
            .parse::<i32>()
            .map(|index| if (13..=20).contains(&index) { 1 } else { 0 })
            .unwrap_or(0)
    } else {
        0
    }
}
/// Frame step delay: 0.1s.
pub const FRAME_STEP_DELAY: f64 = 0.1;
/// Demon jump-touch hold: 0.5s.
pub const JUMP_HOLD: f64 = 0.5;
/// Boss shock frame by health after damage.
pub fn boss_shock_frame(health: i32) -> &'static str {
    if health >= 2 {
        "boss_shocka1"
    } else if health == 1 {
        "boss_shockb1"
    } else {
        "boss_shockc1"
    }
}
/// Victory frame.
pub const VICTORY_FRAME: i32 = 1;
/// Monster pain gate: probability chance vs. damage.
pub fn pain_gate(rand: f64, damage: f64) -> bool {
    rand * 200.0 > damage
}

#[cfg(test)]
mod q1_base_monsters_tests {
    use super::*;

    #[test]
    fn shifts() {
        assert_eq!(classic_frame_shift("knight_atk1"), 0);
        assert_eq!(classic_frame_shift("knight_atk2"), 1);
        assert_eq!(classic_frame_shift("knight_atk10"), 1);
        assert_eq!(classic_frame_shift("knight_atk11"), 0);
        assert_eq!(classic_frame_shift("old_thrash12"), 0);
        assert_eq!(classic_frame_shift("old_thrash13"), 1);
        assert_eq!(classic_frame_shift("old_thrash20"), 1);
        assert_eq!(classic_frame_shift("old_thrash21"), 0);
        assert_eq!(classic_frame_shift("army_die1"), 0);
        assert_eq!(classic_frame_shift("knight_atkx"), 0);
    }

    #[test]
    fn boses() {
        assert_eq!(FRAME_STEP_DELAY, 0.1);
        assert_eq!(JUMP_HOLD, 0.5);
        assert_eq!(boss_shock_frame(5), "boss_shocka1");
        assert_eq!(boss_shock_frame(1), "boss_shockb1");
        assert_eq!(boss_shock_frame(0), "boss_shockc1");
        assert_eq!(VICTORY_FRAME, 1);
        assert!(pain_gate(0.9, 100.0));
        assert!(!pain_gate(0.4, 100.0));
    }
}
