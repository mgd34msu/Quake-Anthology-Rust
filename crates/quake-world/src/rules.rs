// SPDX-License-Identifier: GPL-2.0-or-later
//! Damage check rules.
//! Port of `src/world/gameplay/authority.ts` check-rules subset.

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DamageCheck {
    Allowed,
    GodMode,
    Observer,
    FriendlyFire,
}

/// Decides whether damage proceeds before armor/health.
/// `god`/`observer` always block; same-team blocks friendly fire.
pub fn check_damage(
    can_take_damage: bool,
    invulnerable: bool,
    god_mode: bool,
    is_observer: bool,
    same_team: bool,
    friendly_fire: bool,
) -> DamageCheck {
    if god_mode {
        return DamageCheck::GodMode;
    }
    if is_observer {
        return DamageCheck::Observer;
    }
    if !can_take_damage || invulnerable {
        return DamageCheck::Observer;
    }
    if same_team && !friendly_fire {
        return DamageCheck::FriendlyFire;
    }
    DamageCheck::Allowed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn god_blocks() {
        assert_eq!(
            check_damage(true, false, true, false, false, false),
            DamageCheck::GodMode
        );
    }

    #[test]
    fn friendly_fire_blocks_by_default() {
        assert_eq!(
            check_damage(true, false, false, false, true, false),
            DamageCheck::FriendlyFire
        );
        assert_eq!(
            check_damage(true, false, false, false, true, true),
            DamageCheck::Allowed
        );
    }
}
