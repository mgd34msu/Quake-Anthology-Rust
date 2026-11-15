// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 base monster kernels. Port of the pure core of
//! `src/content/q1/base/monsters.ts`, `creatures.ts`, and the MG3 fish gate
//! in `play`.

/// Classic frame shift: V1.01 knight.qc lists attackb1 twice and oldone.qc
/// lists shake12 twice, so classic progs number the later frames one higher.
pub fn classic_frame_shift(name: &str) -> i32 {
    if let Some(suffix) = name.strip_prefix("knight_atk") {
        if let Ok(number) = suffix.parse::<i32>() {
            if (2..=10).contains(&number) {
                return 1;
            }
        }
        return 0;
    }
    if let Some(suffix) = name.strip_prefix("old_thrash") {
        if let Ok(number) = suffix.parse::<i32>() {
            if (13..=20).contains(&number) {
                return 1;
            }
        }
        return 0;
    }
    0
}

/// Hell knight melee cycle: 1 -> slice1, 2 -> smash1, 3 -> watk1 (reset).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HellKnightMelee {
    pub cycle: i32,
}

impl HellKnightMelee {
    #[allow(clippy::should_implement_trait)]
    pub fn next(&mut self) -> &'static str {
        self.cycle += 1;
        match self.cycle {
            1 => "hknight_slice1",
            2 => "hknight_smash1",
            _ => {
                self.cycle = 0;
                "hknight_watk1"
            }
        }
    }
}

/// MG3 fish idle gate: within waitmin the sound is skipped; after it a 0.25
/// chance plays with a 5-10s quiet period afterwards.
pub fn fish_idle_plays(now: f64, wait_min: f64, random: f64) -> Option<f64> {
    if wait_min > now {
        return None;
    }
    if random < 0.25 {
        Some(now + 5.0 + random * 5.0)
    } else {
        None
    }
}

#[cfg(test)]
mod monster_tests {
    use super::*;

    #[test]
    fn shift_cases() {
        assert_eq!(classic_frame_shift("knight_atk1"), 0);
        assert_eq!(classic_frame_shift("knight_atk2"), 1);
        assert_eq!(classic_frame_shift("knight_atk10"), 1);
        assert_eq!(classic_frame_shift("knight_atk11"), 0);
        assert_eq!(classic_frame_shift("old_thrash12"), 0);
        assert_eq!(classic_frame_shift("old_thrash13"), 1);
        assert_eq!(classic_frame_shift("old_thrash20"), 1);
        assert_eq!(classic_frame_shift("old_thrash21"), 0);
        assert_eq!(classic_frame_shift("ogre_stand1"), 0);
        assert_eq!(classic_frame_shift("knight_atkX"), 0);
    }

    #[test]
    fn melee_cases() {
        let mut melee = HellKnightMelee::default();
        assert_eq!(melee.next(), "hknight_slice1");
        assert_eq!(melee.next(), "hknight_smash1");
        assert_eq!(melee.next(), "hknight_watk1");
        assert_eq!(melee.cycle, 0);
        assert_eq!(melee.next(), "hknight_slice1");
        assert_eq!(fish_idle_plays(10.0, 20.0, 0.1), None);
        let next = fish_idle_plays(10.0, 5.0, 0.1).unwrap();
        assert!((next - 15.5).abs() < 1e-9);
        assert_eq!(fish_idle_plays(10.0, 5.0, 0.5), None);
    }
}
