// SPDX-License-Identifier: GPL-2.0-or-later
//! App render kernels. Pure core of
//! `src/app/bootstrap/render-settings.ts`, `weapon-view.ts`.

/// Renderer cvars: (name, default, kind).
pub const RENDERER_CVARS: [(&str, &str, &str); 7] = [
    ("r_shadows", "0", "finite"),
    ("r_vertexLight", "0", "flag"),
    ("r_detailTextures", "1", "flag"),
    ("r_railWidth", "16", "number"),
    ("r_railCoreWidth", "6", "number"),
    ("r_railSegmentLength", "32", "number"),
    ("r_lodCurveError", "250", "number"),
];
/// Finite-number validation: non-empty and finite.
pub fn valid_finite(text: &str) -> bool {
    !text.trim().is_empty()
        && text
            .trim()
            .parse::<f64>()
            .map(|value| value.is_finite())
            .unwrap_or(false)
}
/// Non-negative number validation.
pub fn valid_non_negative(text: &str) -> bool {
    valid_finite(text)
        && text
            .trim()
            .parse::<f64>()
            .map(|value| value >= 0.0)
            .unwrap_or(false)
}
/// Flag validation: "0" or "1".
pub fn valid_flag(text: &str) -> bool {
    text == "0" || text == "1"
}
/// Renderer settings fallback read: missing/non-finite -> fallback.
pub fn read_setting(value: Option<f64>, fallback: f64) -> f64 {
    match value {
        Some(number) if number.is_finite() => number,
        _ => fallback,
    }
}
/// Q1 view-weapon origin z lift: +2.
pub const Q1_VIEW_Z_LIFT: f64 = 2.0;
/// Weapon view origin z for q1-family weapons.
pub fn weapon_view_z(origin_z: f64, family: &str, has_weapon: bool) -> f64 {
    if has_weapon && family == "q1" {
        origin_z + Q1_VIEW_Z_LIFT
    } else {
        origin_z
    }
}
/// HUD offset: (area_height_bottom - bottom) / area_height.
pub fn hud_offset(viewport_height: f64, bottom: f64) -> f64 {
    (viewport_height - bottom) / viewport_height
}
