// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeC mod protection kernels + region validation.
//! Port of `src/compat/qc/mod-protection.ts` (`qcProtectionRegions`,
//! `QcModProtection`): private-storage checks, selection/mask
//! representability, count representability, armor item/kind
//! validation, masked selection writes, damage-flag lowering, and
//! store-observe deltas. Combat reservations stay host-side.

use quake_contracts::mod_callbacks::{
    ModArmorFlags, ModQcAbsorb, ModQcProtection, ModQcProtectionFlags,
};

/// Whether a count is representable in a QuakeC float word
/// (`validCount`: finite, nonnegative, binary32-exact).
pub fn valid_count(count: f64) -> bool {
    count >= 0.0 && count.is_finite() && (count as f32) as f64 == count
}

/// `validateRegular`: source projection with a declared item.
pub fn validate_regular(points: f64, kind: &str, item: Option<&str>, declared_items: &[Option<String>]) -> Result<(), String> {
    if kind != "source" {
        return Err("QC independent regular armor requires its source projection".to_string());
    }
    if !valid_count(points) {
        return Err("QC protection count is not representable".to_string());
    }
    let declared: Vec<Option<&str>> = declared_items.iter().map(|entry| entry.as_deref()).collect();
    if !declared.contains(&item) {
        return Err("QC regular armor item is undeclared".to_string());
    }
    Ok(())
}

/// `validatePowered`: declared kind with a representable count.
pub fn validate_powered(cells: f64, kind: &str, kind_direct: Option<&str>, declared_kinds: &[&str]) -> Result<(), String> {
    if !valid_count(if kind == "none" { 0.0 } else { cells }) {
        return Err("QC protection count is not representable".to_string());
    }
    let expected = kind_direct.unwrap_or(kind);
    if !declared_kinds.contains(&expected) {
        return Err("QC powered armor kind is undeclared".to_string());
    }
    Ok(())
}

/// `selected`: masked read of the selection field.
pub fn selected_value(field_value: f64, mask: Option<f64>) -> i64 {
    match mask {
        Some(mask) => (field_value.trunc() as i64) & (mask.trunc() as i64),
        None => field_value.trunc() as i64,
    }
}

/// `select`: masked write preserving bits outside `mask`.
pub fn select_write(current: f64, mask: Option<f64>, next: f64) -> f64 {
    match mask {
        Some(mask) => (((current.trunc() as i64) & !(mask.trunc() as i64)) | (next.trunc() as i64)) as f64,
        None => next,
    }
}

/// Damage-flag lowering (`absorb`): noArmor/noPowerArmor/
/// noRegularArmor/energy/radius masks to one integer.
pub fn damage_flags(
    flags: &ModQcProtectionFlags,
    no_armor: bool,
    no_power_armor: bool,
    no_regular_armor: bool,
    energy: bool,
    radius: bool,
) -> i64 {
    let mut value = 0i64;
    if no_armor {
        value |= flags.no_armor.trunc() as i64;
    }
    if no_power_armor {
        value |= flags.no_power_armor.trunc() as i64;
    }
    if no_regular_armor {
        value |= flags.no_regular_armor.trunc() as i64;
    }
    if energy {
        value |= flags.energy.trunc() as i64;
    }
    if radius {
        value |= flags.radius.trunc() as i64;
    }
    value
}

/// Whether a regular protection scale is explicitly sourced
/// (`absorb` guard when scale != 1).
pub fn scale_explicitly_sourced(scale: f64, call_sourced: bool) -> Result<(), String> {
    if scale != 1.0 && !call_sourced {
        return Err("QC regular protection scale requires an explicit source input".to_string());
    }
    Ok(())
}

/// Selection representability (`qcProtectionRegions`): distinct
/// values, all binary32-exact, mask within source precision.
pub fn validate_selection(values: &[f64], mask: Option<f64>, field_is_count: bool) -> Result<(), String> {
    if values.is_empty() {
        return Err("QC protection selection is not representable".to_string());
    }
    let mut seen: Vec<f64> = Vec::new();
    for value in values {
        if !value.is_finite() || (*value as f32) as f64 != *value || seen.contains(value) {
            return Err("QC protection selection is not representable".to_string());
        }
        seen.push(*value);
    }
    if let Some(mask) = mask {
        if !(mask.trunc() == mask) || mask <= 0.0 || mask > 0x7f_ffff as f64 {
            return Err("QC protection selection mask is invalid".to_string());
        }
        for value in values {
            if !(value.trunc() == *value) || ((*value as i64) & (mask as i64)) != (*value as i64) {
                return Err("QC protection selection mask is invalid".to_string());
            }
        }
    }
    if field_is_count {
        return Err("QC protection selection is not representable".to_string());
    }
    Ok(())
}

/// Protection flags precision check (`qcProtectionRegions`).
pub fn validate_protection_flags(flags: &ModQcProtectionFlags) -> Result<(), String> {
    for mask in [flags.no_armor, flags.no_power_armor, flags.no_regular_armor, flags.energy, flags.radius] {
        if !(mask.trunc() == mask) || mask < 0.0 || mask > 0x7f_ffff as f64 {
            return Err("QC protection flags exceed source integer precision".to_string());
        }
    }
    Ok(())
}

/// Storage channel name (`qcProtectionRegions` count field check).
pub fn protection_channel_name(definition: &ModQcProtection) -> &'static str {
    match definition.channel {
        quake_contracts::mod_callbacks::ModQcProtectionChannel::Regular { .. } => "regular",
        quake_contracts::mod_callbacks::ModQcProtectionChannel::Powered { .. } => "powered",
    }
}

/// Region standalone guard (`qcProtectionRegions` region absorb).
pub fn validate_region_absorb(is_region: bool, has_standalone: bool, function_matches: bool) -> Result<(), String> {
    if is_region && (!has_standalone || !function_matches) {
        return Err("QC donor region lacks a qualified standalone frame".to_string());
    }
    Ok(())
}

/// Donor input pinning (`qcProtectionRegions`): the stage's target,
/// damage, and optional flag words must initialize `self`, `amount`,
/// and `damage-flags` from the current stage.
pub fn validate_donor_inputs(target_ok: bool, damage_ok: bool, flags_ok: bool) -> Result<(), String> {
    if !target_ok {
        return Err("QC donor region must initialize self from its current stage".to_string());
    }
    if !damage_ok {
        return Err("QC donor region must initialize amount from its current stage".to_string());
    }
    if !flags_ok {
        return Err("QC donor region must initialize damage-flags from its current stage".to_string());
    }
    Ok(())
}

/// Store-observe delta (`observe`): compares before/after projections
/// and reports which lanes changed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ProjectionDelta {
    pub regular: bool,
    pub powered: bool,
}

/// `observe` delta: regular-then-powered reporting order.
pub fn projection_delta(regular_changed: bool, powered_changed: bool) -> ProjectionDelta {
    ProjectionDelta { regular: regular_changed, powered: powered_changed }
}

/// Absorb kind helper.
pub fn absorb_is_region(absorb: &ModQcAbsorb) -> bool {
    matches!(absorb, ModQcAbsorb::Region { .. })
}

/// Armor stage flags word helper (donor flags leg).
pub fn armor_flags_word(flags: &ModArmorFlags) -> Option<u32> {
    match flags {
        ModArmorFlags::None => None,
        ModArmorFlags::Bits { word, .. } => {
            if word.is_finite() && (*word as f32) as f64 == *word {
                Some(*word as u32)
            } else {
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts() {
        assert!(valid_count(0.0));
        assert!(valid_count(25.0));
        assert!(!valid_count(-1.0));
        assert!(!valid_count(f64::INFINITY));
        assert!(!valid_count(0.1 + 0.2));
    }

    #[test]
    fn regular_validation() {
        let declared = vec![None, Some("q1:item_armor2".to_string())];
        assert!(validate_regular(25.0, "source", Some("q1:item_armor2"), &declared).is_ok());
        assert!(validate_regular(25.0, "source", None, &declared).is_ok());
        assert!(validate_regular(25.0, "none", None, &declared).is_err());
        assert!(validate_regular(-1.0, "source", None, &declared).is_err());
        assert!(validate_regular(25.0, "source", Some("q1:item_armor3"), &declared).is_err());
    }

    #[test]
    fn powered_validation() {
        assert!(validate_powered(0.0, "none", None, &["none"]).is_ok());
        assert!(validate_powered(50.0, "screen", None, &["screen", "shield"]).is_ok());
        assert!(validate_powered(50.0, "screen", None, &["shield"]).is_err());
    }

    #[test]
    fn selection_roundtrip() {
        assert_eq!(selected_value(9.0, Some(8.0)), 8);
        assert_eq!(selected_value(9.0, None), 9);
        assert_eq!(select_write(9.0, Some(8.0), 0.0), 1.0);
        assert_eq!(select_write(9.0, None, 2.0), 2.0);
    }

    #[test]
    fn flag_lowering() {
        let flags = ModQcProtectionFlags {
            no_armor: 1.0,
            no_power_armor: 2.0,
            no_regular_armor: 4.0,
            energy: 8.0,
            radius: 16.0,
        };
        assert_eq!(damage_flags(&flags, true, false, false, false, false), 1);
        assert_eq!(damage_flags(&flags, false, true, true, true, true), 2 | 4 | 8 | 16);
        assert_eq!(damage_flags(&flags, false, false, false, false, false), 0);
    }

    #[test]
    fn scale_guards() {
        assert!(scale_explicitly_sourced(1.0, false).is_ok());
        assert!(scale_explicitly_sourced(0.5, true).is_ok());
        assert!(scale_explicitly_sourced(0.5, false).is_err());
    }

    #[test]
    fn selection_validation() {
        assert!(validate_selection(&[0.0, 8.0], Some(8.0), false).is_ok());
        assert!(validate_selection(&[0.0], None, false).is_ok());
        assert!(validate_selection(&[], None, false).is_err());
        assert!(validate_selection(&[0.0, 0.0], None, false).is_err());
        assert!(validate_selection(&[0.0, f64::INFINITY], None, false).is_err());
        assert!(validate_selection(&[1.0], Some(8.0), false).is_err());
        assert!(validate_selection(&[0.0], Some(0.0), false).is_err());
        assert!(validate_selection(&[0.0], None, true).is_err());
    }

    #[test]
    fn flag_precision() {
        let flags = ModQcProtectionFlags {
            no_armor: 1.0,
            no_power_armor: 2.0,
            no_regular_armor: 4.0,
            energy: 8.0,
            radius: 0x7f_ffff as f64,
        };
        assert!(validate_protection_flags(&flags).is_ok());
        let bad = ModQcProtectionFlags { no_armor: -1.0, ..flags };
        assert!(validate_protection_flags(&bad).is_err());
        let imprecise = ModQcProtectionFlags { no_armor: 1.5, ..flags };
        assert!(validate_protection_flags(&imprecise).is_err());
    }

    #[test]
    fn donor_checks() {
        assert!(validate_donor_inputs(true, true, true).is_ok());
        assert!(validate_donor_inputs(false, true, true).is_err());
        assert!(validate_donor_inputs(true, false, true).is_err());
        assert!(validate_donor_inputs(true, true, false).is_err());
        assert!(validate_region_absorb(true, true, true).is_ok());
        assert!(validate_region_absorb(true, false, true).is_err());
        assert!(validate_region_absorb(false, false, false).is_ok());
        assert_eq!(projection_delta(true, false), ProjectionDelta { regular: true, powered: false });
        assert_eq!(armor_flags_word(&ModArmorFlags::None), None);
    }
}
