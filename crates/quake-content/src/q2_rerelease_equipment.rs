// SPDX-License-Identifier: GPL-2.0-or-later
//! Rerelease equipment movement.
//! Port of `src/compat/q2/rerelease/equipment-movement.ts`
//! (`prepareRereleaseEquipmentMovement`,
//! `withRereleaseEquipmentMovement` pre-checks): flag bits and
//! speed validation.

/// `PMF_PREDICTION_SUPPRESSED` bit.
pub const PMF_SUPPRESSED: u16 = 64;

/// Gravity scale application: truncate the scaled gravity.
pub fn scaled_gravity(gravity: i16, scale: f64) -> i16 {
    (gravity as f64 * scale).trunc() as i16
}

/// `prepareRereleaseEquipmentMovement` flag update.
pub fn prediction_flags(flags: u16, suppressed: bool) -> u16 {
    if suppressed {
        flags | PMF_SUPPRESSED
    } else {
        flags & !PMF_SUPPRESSED
    }
}

/// Speed multiplier validation for equipment movement.
pub fn check_speed_multiplier(multiplier: f64) -> Result<f64, String> {
    if !multiplier.is_finite() || multiplier <= 0.0 {
        return Err("Equipment movement speed must be finite and positive".to_string());
    }
    Ok(multiplier)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equipment_movement() {
        assert_eq!(PMF_SUPPRESSED, 64);
        assert_eq!(scaled_gravity(800, 0.5), 400);
        assert_eq!(prediction_flags(0, true), 64);
        assert_eq!(prediction_flags(64, false), 0);
        assert_eq!(check_speed_multiplier(2.0).unwrap(), 2.0);
        assert!(check_speed_multiplier(0.0).is_err());
        assert!(check_speed_multiplier(-1.0).is_err());
        assert!(check_speed_multiplier(f64::NAN).is_err());
    }
}
