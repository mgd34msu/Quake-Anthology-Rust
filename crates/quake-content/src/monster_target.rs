// SPDX-License-Identifier: GPL-2.0-or-later
//! Monster target eligibility.
//! Port of `src/content/monsters/target.ts`
//! (`monsterTargetEligible`).

/// Observation of a prospective target.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MonsterTargetObservation {
    pub view_height: f64,
    pub notarget: bool,
    pub invisible: bool,
    pub light_level: Option<f64>,
    pub hostile_until: Option<f64>,
    /// Rerelease invisibility: `None` when not cloaked, else the alpha a
    /// monster must roll under (0 once the reveal fade has ended).
    pub cloak_alpha: Option<f64>,
}

/// A live, observed actor is an eligible target.
///
/// FL_NOTARGET is read only when acquiring a target (FindTarget), never by
/// a monster already chasing, so notarget/invisible do not filter here.
pub fn monster_target_eligible(health: f64, observation: Option<&MonsterTargetObservation>) -> bool {
    health > 0.0 && observation.is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn living_observed_is_eligible() {
        let observation = MonsterTargetObservation::default();
        assert!(monster_target_eligible(100.0, Some(&observation)));
    }

    #[test]
    fn dead_or_unobserved_is_not() {
        let observation = MonsterTargetObservation::default();
        assert!(!monster_target_eligible(0.0, Some(&observation)));
        assert!(!monster_target_eligible(-10.0, Some(&observation)));
        assert!(!monster_target_eligible(100.0, None));
        assert!(!monster_target_eligible(0.0, None));
    }

    #[test]
    fn flags_do_not_filter_acquisition() {
        let observation = MonsterTargetObservation {
            view_height: 20.0,
            notarget: true,
            invisible: true,
            light_level: Some(100.0),
            hostile_until: None,
            cloak_alpha: Some(0.5),
        };
        // Acquisition eligibility ignores these; visibility gating is the
        // caller's concern.
        assert!(monster_target_eligible(50.0, Some(&observation)));
    }
}
