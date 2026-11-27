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
pub fn monster_target_eligible(
    health: f64,
    observation: Option<&MonsterTargetObservation>,
) -> bool {
    health > 0.0 && observation.is_some()
}
