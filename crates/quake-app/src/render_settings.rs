// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 renderer and shader profile readers.
//! Pure core of `src/app/bootstrap/render-settings.ts`: rail and
//! LOD cvar fallbacks, and the shader profile flag derivation.

/// Rail settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RailSettings {
    pub core_width: f64,
    pub ring_width: f64,
    pub segment_length: f64,
}

/// Default rail settings.
pub const DEFAULT_RAIL_SETTINGS: RailSettings = RailSettings { core_width: 6.0, ring_width: 16.0, segment_length: 32.0 };

/// Q3 renderer settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q3RendererSettings {
    pub rail: RailSettings,
    pub curve_error: f64,
}

/// Finish shader profile.
#[derive(Clone, Debug, PartialEq)]
pub struct FinishShaderProfile {
    pub detail_textures: bool,
    pub vertex_light: bool,
    pub ui_fullscreen: bool,
    pub hardware: &'static str,
    pub iterator_ignore_fast_path: bool,
    pub iterator_multitexture: bool,
    pub iterator_texture_env_add: bool,
    pub iterator_driver: &'static str,
}

/// Default shader profile.
pub const DEFAULT_SHADER_PROFILE: FinishShaderProfile = FinishShaderProfile {
    detail_textures: true,
    vertex_light: false,
    ui_fullscreen: false,
    hardware: "generic",
    iterator_ignore_fast_path: false,
    iterator_multitexture: true,
    iterator_texture_env_add: true,
    iterator_driver: "generic",
};

fn read_number(values: &[(&str, f64)], name: &str, fallback: f64) -> f64 {
    match values.iter().find(|(entry, _)| *entry == name) {
        Some((_, value)) if value.is_finite() => *value,
        _ => fallback,
    }
}

/// `q3RendererSettings`.
pub fn q3_renderer_settings(values: &[(&str, f64)]) -> Q3RendererSettings {
    Q3RendererSettings {
        rail: RailSettings {
            core_width: read_number(values, "r_railCoreWidth", DEFAULT_RAIL_SETTINGS.core_width),
            ring_width: read_number(values, "r_railWidth", DEFAULT_RAIL_SETTINGS.ring_width),
            segment_length: read_number(values, "r_railSegmentLength", DEFAULT_RAIL_SETTINGS.segment_length),
        },
        curve_error: read_number(values, "r_lodCurveError", 250.0),
    }
}

/// `shaderProfileFromCvars`.
pub fn shader_profile_from_cvars(values: &[(&str, f64)]) -> FinishShaderProfile {
    let flag = |name: &str, fallback: bool| match values.iter().find(|(entry, _)| *entry == name) {
        Some((_, value)) => *value != 0.0,
        None => fallback,
    };
    FinishShaderProfile {
        vertex_light: flag("r_vertexLight", DEFAULT_SHADER_PROFILE.vertex_light),
        detail_textures: flag("r_detailTextures", DEFAULT_SHADER_PROFILE.detail_textures),
        ..DEFAULT_SHADER_PROFILE
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_apply_when_unregistered() {
        let settings = q3_renderer_settings(&[]);
        assert_eq!(settings.rail, DEFAULT_RAIL_SETTINGS);
        assert_eq!(settings.curve_error, 250.0);
        let profile = shader_profile_from_cvars(&[]);
        assert_eq!(profile, DEFAULT_SHADER_PROFILE);
    }

    #[test]
    fn nonfinite_falls_back() {
        let settings = q3_renderer_settings(&[("r_railCoreWidth", f64::NAN)]);
        assert_eq!(settings.rail.core_width, 6.0);
        let settings = q3_renderer_settings(&[("r_railCoreWidth", 8.0)]);
        assert_eq!(settings.rail.core_width, 8.0);
    }

    #[test]
    fn shader_flags_derive_from_cvars() {
        let profile = shader_profile_from_cvars(&[("r_vertexLight", 1.0), ("r_detailTextures", 0.0)]);
        assert!(profile.vertex_light);
        assert!(!profile.detail_textures);
        assert!(!profile.ui_fullscreen);
        assert_eq!(profile.hardware, "generic");
    }
}
