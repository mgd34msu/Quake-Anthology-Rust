// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 water transition.
//! Pure core of `src/movement/q1/water-transition.ts` (`q1WaterTransition`).

/// Result of a water-surface transition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WaterTransition {
    pub water_type: i32,
    pub water_level: i32,
    pub splash: bool,
}

/// Port of `q1WaterTransition`: initializes from the standstill type,
/// enters liquid at depth 1, leaves into an empty contents bucket.
pub fn q1_water_transition(previous_type: i32, contents: i32) -> WaterTransition {
    if previous_type == 0 {
        return WaterTransition { water_type: contents, water_level: 1, splash: false };
    }
    if contents <= -3 {
        return WaterTransition { water_type: contents, water_level: 1, splash: previous_type == -1 };
    }
    WaterTransition { water_type: -1, water_level: contents, splash: previous_type != -1 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initialization() {
        assert_eq!(
            q1_water_transition(0, -3),
            WaterTransition { water_type: -3, water_level: 1, splash: false }
        );
        assert_eq!(
            q1_water_transition(0, -1),
            WaterTransition { water_type: -1, water_level: 1, splash: false }
        );
    }

    #[test]
    fn entering_liquid() {
        assert_eq!(
            q1_water_transition(-1, -3),
            WaterTransition { water_type: -3, water_level: 1, splash: true }
        );
        assert_eq!(
            q1_water_transition(-3, -4),
            WaterTransition { water_type: -4, water_level: 1, splash: false }
        );
    }

    #[test]
    fn leaving_liquid() {
        assert_eq!(
            q1_water_transition(-3, -1),
            WaterTransition { water_type: -1, water_level: -1, splash: true }
        );
        assert_eq!(
            q1_water_transition(-1, -1),
            WaterTransition { water_type: -1, water_level: -1, splash: false }
        );
    }
}
