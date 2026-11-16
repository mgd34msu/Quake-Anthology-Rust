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

// --- Digest dispatch: `q3NativeCombatProfile` in `combat-profile.ts` ---
// Dispatches `q3GrappleProfile` (grapple layout) + armor/reactions by digest.

/// `QvmPrimaryCombatProfile` live view (damage call + state + armor + reactions).
#[derive(Clone, Debug, PartialEq)]
pub struct CombatProfile {
    pub damage_roles: Vec<(&'static str, i32)>,
    pub team_values: Vec<(i32, &'static str)>,
    pub state_flags: StateFlags,
    pub damage_flags: DamageFlagBits,
    pub armor: ArmorDefinition,
    pub reactions: ReactionFields,
    /// `damageCall.extras` (always empty in TS).
    pub damage_extras: Vec<()>,
    /// pain/die call arities (from `reactions` in TS).
    pub pain_arguments: i32,
    pub die_arguments: i32,
}

pub fn q3_native_combat_profile(digest: &str) -> Option<CombatProfile> {
    // Source gates on `q3GrappleProfile(artifact)` first; we mirror the digest gate.
    // In Rust the grapple layout is `threewave_grapple_profile` but LRCTF also admits via `q3GrappleProfile`.
    // Both LRCTF and Threewave digests are valid for combat.
    let is_lrctf = digest == crate::q3_lrctf_grapple_profile::LRCTF_GRAPPLE_DIGEST;
    let is_threewave = digest == crate::q3_grapple_profile::THREEWAVE_GRAPPLE_DIGEST;
    if !is_lrctf && !is_threewave {
        return None;
    }
    let (armor, reactions) = if is_lrctf {
        (lrctf_armor(), LRCTF_REACTIONS)
    } else {
        (threewave_armor(), THREEWAVE_REACTIONS)
    };
    Some(CombatProfile {
        damage_roles: DAMAGE_ROLES.to_vec(),
        team_values: TEAM_VALUES.to_vec(),
        state_flags: STATE_FLAGS,
        damage_flags: DAMAGE_FLAGS,
        armor,
        reactions,
        damage_extras: vec![],
        pain_arguments: 3,
        die_arguments: 5,
    })
}

/// Validate the combat profile call layout (role positions cover each arg once).
pub fn validate_combat_profile(profile: &CombatProfile, weapons: usize) -> Result<(), String> {
    // Mirrors `validateQvmCombatPositions` gate: roles 0..7 in order.
    let positions: Vec<i64> = profile.damage_roles.iter().map(|(_, i)| *i as i64).collect();
    // Word count is derived from max position + 1, max 40 (OP_ARG).
    crate::qvm_combat::validate_qvm_combat_positions(&positions, positions.len() as i64)?;
    if profile.damage_extras.len() != 0 {
        return Err("combat profile extras must be empty".to_string());
    }
    let _ = weapons;
    Ok(())
}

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

    #[test]
    fn digest_dispatch_and_validation() {
        let lrctf = q3_native_combat_profile(crate::q3_lrctf_grapple_profile::LRCTF_GRAPPLE_DIGEST).unwrap();
        assert_eq!(lrctf.reactions.pain, 728);
        assert_eq!(lrctf.armor.check_armor, 139839);
        assert!(validate_combat_profile(&lrctf, 11).is_ok());
        let three = q3_native_combat_profile(crate::q3_grapple_profile::THREEWAVE_GRAPPLE_DIGEST).unwrap();
        assert_eq!(three.armor.points_stat, 6);
        assert_eq!(three.reactions.die, 716);
        assert!(validate_combat_profile(&three, 14).is_ok());
        assert!(q3_native_combat_profile("sha256:bad").is_none());
        // extras guard
        let mut bad = three.clone();
        bad.damage_extras.push(());
        assert!(validate_combat_profile(&bad, 11).is_err());
    }
}
