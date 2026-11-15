// SPDX-License-Identifier: GPL-2.0-or-later
//! Rogue heal effects.
//! Port of `src/content/q2/missionpacks/monsters/combat.ts`
//! (`rogueHealEffects`): Tesla/resurrection render flags.

/// Effects bit for resurrecting entities.
pub const EFFECT_RESURRECTING: i32 = 256;

/// Render flag bits for resurrecting entities.
pub const RENDER_FLAGS_RESURRECT: i32 = 1024 | 2048 | 4096;

/// Tesla class names by edition.
pub fn tesla_class(rerelease: bool) -> &'static str {
    if rerelease { "tesla_mine" } else { "tesla" }
}

/// `rogueHealEffects`: set/clear resurrection bits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EntityEffects {
    pub effects: i32,
    pub render_flags: i32,
}

pub fn rogue_heal_effects(entity: &mut EntityEffects, resurrecting: bool) {
    entity.effects &= !EFFECT_RESURRECTING;
    entity.render_flags &= !RENDER_FLAGS_RESURRECT;
    if resurrecting {
        entity.effects |= EFFECT_RESURRECTING;
        entity.render_flags |= 1024;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heal_effects() {
        assert_eq!(tesla_class(true), "tesla_mine");
        assert_eq!(tesla_class(false), "tesla");
        let mut entity = EntityEffects { effects: 0, render_flags: 0 };
        rogue_heal_effects(&mut entity, true);
        assert_eq!(entity.effects, 256);
        assert_eq!(entity.render_flags, 1024);
        rogue_heal_effects(&mut entity, false);
        assert_eq!(entity.effects, 0);
        assert_eq!(entity.render_flags, 0);
    }
}
