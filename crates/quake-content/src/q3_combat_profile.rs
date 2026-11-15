// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 native combat profile.
//! Port of `src/content/q3/equipment/combat-profile.ts`:
//! the damage-call roles, state flags, damage flag bits, and
//! per-digest armor definitions.

/// Damage-call roles (`G_Damage` arg order).
pub const DAMAGE_ROLES: &[(&str, i32)] = &[
    ("target", 0),
    ("inflictor", 1),
    ("attacker", 2),
    ("direction", 3),
    ("point", 4),
    ("amount", 5),
    ("flags", 6),
    ("method", 7),
];

/// State team values.
pub const TEAM_VALUES: &[(i32, &str)] = &[(1, "q3:1"), (2, "q3:2")];

/// State flag bits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StateFlags {
    pub notarget: i32,
    pub invulnerable: i32,
    pub no_knockback: i32,
}

pub const STATE_FLAGS: StateFlags = StateFlags {
    notarget: 32,
    invulnerable: 16,
    no_knockback: 2048,
};

/// Damage flag bits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DamageFlagBits {
    pub radius: i32,
    pub no_armor: i32,
    pub no_knockback: i32,
    pub no_protection: i32,
    pub no_team_protection: i32,
}

pub const DAMAGE_FLAGS: DamageFlagBits = DamageFlagBits {
    radius: 1,
    no_armor: 2,
    no_knockback: 4,
    no_protection: 8,
    no_team_protection: 16,
};

/// Armor definition.
#[derive(Clone, Debug, PartialEq)]
pub struct ArmorDefinition {
    pub check_armor: i32,
    pub points_stat: i32,
    pub protection: f32,
    pub tier_protections: Vec<f32>,
    pub fallback_protection: f32,
}

/// LRCTF armor.
pub fn lrctf_armor() -> ArmorDefinition {
    ArmorDefinition {
        check_armor: 139839,
        points_stat: 3,
        protection: 0.66f32,
        tier_protections: vec![],
        fallback_protection: 0.0,
    }
}

/// Threewave tiered armor.
pub fn threewave_armor() -> ArmorDefinition {
    ArmorDefinition {
        check_armor: 161690,
        points_stat: 6,
        protection: 0.66f32,
        tier_protections: vec![0.3f32, 0.6, 0.8],
        fallback_protection: 0.3f32,
    }
}

/// Reaction field offsets per digest.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReactionFields {
    pub flags: i32,
    pub pain: i32,
    pub die: i32,
}

pub const LRCTF_REACTIONS: ReactionFields = ReactionFields {
    flags: 536,
    pain: 728,
    die: 732,
};

pub const THREEWAVE_REACTIONS: ReactionFields = ReactionFields {
    flags: 536,
    pain: 712,
    die: 716,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn combat_profile() {
        assert_eq!(DAMAGE_ROLES.len(), 8);
        assert_eq!(DAMAGE_ROLES[7], ("method", 7));
        assert_eq!(TEAM_VALUES.len(), 2);
        assert_eq!(STATE_FLAGS.notarget, 32);
        assert_eq!(DAMAGE_FLAGS.no_team_protection, 16);
        let armor = threewave_armor();
        assert_eq!(armor.check_armor, 161690);
        assert_eq!(armor.tier_protections.len(), 3);
        assert_eq!(lrctf_armor().points_stat, 3);
        assert_eq!(THREEWAVE_REACTIONS.pain, 712);
        assert_eq!(LRCTF_REACTIONS.die, 732);
    }
}
