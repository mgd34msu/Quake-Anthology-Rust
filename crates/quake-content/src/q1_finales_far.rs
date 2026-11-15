// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 finale/hazard kernels. Pure core of
//! `src/content/q1/missionpacks/world/finale-text.ts`,
//! `rogue-hazards.ts`, `rogue-time.ts`.

/// Finale keys.
pub const FINALE_KEYS: [&str; 9] = [
    "$qc_finale_r1",
    "$qc_finale_hip1",
    "$qc_finale_hip2",
    "$qc_finale_hipend",
    "$qc_finale_hip1m4",
    "$qc_finale_hip2m5",
    "$qc_finale_hipend2",
    "$qc_finale_coop",
    "$qc_finale_rogue_end",
];
/// Earthquake intensity fraction: weapon * 0.5.
pub const QUAKE_INTENSITY_FRACTION: f64 = 0.5;
/// Time stop shake delay: 0.7.
pub const TIME_STOP_DELAY: f64 = 0.7;
/// Rogue rune reduce damage: 1000.
pub const RUNE_REDUCE_DAMAGE: i32 = 1000;

/// Finale key valid.
pub fn finale_valid(key: &str) -> bool {
    FINALE_KEYS.contains(&key)
}
/// Finale text: rerelease passes the key through (localized elsewhere);
/// classic map bodies stay host-localized and are not ported here.
pub fn finale_text(_rerelease: bool, key: &str) -> String {
    key.to_string()
}
/// Earthquake offset: rand*2*intensity - intensity.
pub fn quake_offset(rand: f64, intensity: f64) -> f64 {
    rand * intensity * 2.0 - intensity
}
/// Quake intensity from weapon field.
pub fn quake_intensity(weapon: f64) -> f64 {
    weapon * QUAKE_INTENSITY_FRACTION
}

#[cfg(test)]
mod q1_finales_tests {
    use super::*;

    #[test]
    fn keys() {
        assert_eq!(FINALE_KEYS.len(), 9);
        assert!(finale_valid("$qc_finale_hip1"));
        assert!(!finale_valid("$qc_finale_hip3"));
        assert_eq!(finale_text(false, "$qc_finale_coop"), "$qc_finale_coop");
        assert_eq!(finale_text(true, "$qc_finale_coop"), "$qc_finale_coop");
    }

    #[test]
    fn quakes() {
        assert_eq!(QUAKE_INTENSITY_FRACTION, 0.5);
        assert_eq!(TIME_STOP_DELAY, 0.7);
        assert_eq!(RUNE_REDUCE_DAMAGE, 1000);
        assert_eq!(quake_offset(0.5, 100.0), 0.0);
        assert_eq!(quake_offset(0.0, 100.0), -100.0);
        assert_eq!(quake_offset(1.0, 100.0), 100.0);
        assert_eq!(quake_intensity(200.0), 100.0);
    }
}
