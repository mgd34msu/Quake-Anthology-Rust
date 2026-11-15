// SPDX-License-Identifier: GPL-2.0-or-later
//! App view/render settings kernels. Pure core of
//! `app/bootstrap/view-settings.ts`, `render-settings.ts`, and
//! `shared-setting-cvars.ts`. Cvar storage stays host-bound.

/// Default field of view (90).
pub const DEFAULT_FOV: f64 = 90.0;
/// FOV limits (60..160, step 5).
pub const FOV_MIN: f64 = 60.0;
pub const FOV_MAX: f64 = 160.0;
pub const FOV_STEP: f64 = 5.0;
/// FOV validation error for out-of-range values.
pub fn validate_fov(value: f64) -> Option<String> {
    if !value.is_finite() || value < FOV_MIN || value > FOV_MAX {
        Some(format!(
            "Field of view must be between {FOV_MIN:.0} and {FOV_MAX:.0} degrees"
        ))
    } else {
        None
    }
}
/// Stored FOV is explicit only when it differs from 90.
pub fn fov_explicit(stored: Option<f64>) -> bool {
    matches!(stored, Some(value) if value != DEFAULT_FOV)
}
/// r_shadows default (0 = disabled).
pub const DEFAULT_SHADOWS: f64 = 0.0;
/// r_shadows validation: finite number, empty rejects.
pub fn validate_shadows(value: &str) -> Option<&'static str> {
    let trimmed = value.trim();
    if trimmed.is_empty()
        || !trimmed
            .parse::<f64>()
            .map(|v| v.is_finite())
            .unwrap_or(false)
    {
        Some("Shadows require a finite number")
    } else {
        None
    }
}
/// Shadows enabled when nonzero.
pub fn shadows_enabled(value: f64) -> bool {
    value != 0.0
}

/// Demo filename pattern (`native-migration.ts`): `.dem|.qwd|.dm2|`
/// `.mvd|` and `dm_<digits>` (case-insensitive).
pub fn is_demo_filename(name: &str) -> bool {
    let lower = name.to_lowercase();
    for extension in [".dem", ".qwd", ".dm2", ".mvd"] {
        if lower.ends_with(extension) {
            return true;
        }
    }
    if let Some((_, suffix)) = lower.rsplit_once("dm_") {
        return !suffix.is_empty() && suffix.chars().all(|c| c.is_ascii_digit());
    }
    false
}

#[cfg(test)]
mod settings_tests {
    use super::*;

    #[test]
    fn fov() {
        assert_eq!(DEFAULT_FOV, 90.0);
        assert_eq!(validate_fov(90.0), None);
        assert_eq!(validate_fov(60.0), None);
        assert_eq!(validate_fov(160.0), None);
        assert!(validate_fov(59.0).is_some());
        assert!(validate_fov(161.0).is_some());
        assert!(validate_fov(f64::NAN).is_some());
        assert!(fov_explicit(Some(120.0)));
        assert!(!fov_explicit(Some(90.0)));
        assert!(!fov_explicit(None));
        assert_eq!(FOV_STEP, 5.0);
    }

    #[test]
    #[test]
    fn demos() {
        assert!(is_demo_filename("match.dem"));
        assert!(is_demo_filename("match.QWD"));
        assert!(is_demo_filename("match.dm2"));
        assert!(is_demo_filename("match.mvd"));
        assert!(is_demo_filename("matchdm_12"));
        assert!(!is_demo_filename("matchdm_x"));
        assert!(!is_demo_filename("match.sav"));
    }

    #[test]
    fn shadows() {
        assert_eq!(DEFAULT_SHADOWS, 0.0);
        assert_eq!(validate_shadows("1"), None);
        assert_eq!(validate_shadows("0"), None);
        assert!(validate_shadows("").is_some());
        assert!(validate_shadows("abc").is_some());
        assert!(shadows_enabled(1.0));
        assert!(!shadows_enabled(0.0));
    }
}
