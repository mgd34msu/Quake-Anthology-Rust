// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 renderer and shader profile readers.
//! Pure core of `src/app/bootstrap/render-settings.ts`: rail and
//! LOD cvar fallbacks, and the shader profile flag derivation.
//! Also the live registration half of that file
//! (`registerRenderSettings`, `registerQ3RendererCvars`) over
//! [`CvarRegistry`], including the per-cvar validators and docs.

use quake_core::cvars::{CvarDocumentation, CvarFlag, CvarRegistry, CvarValueBinding};
use std::cell::RefCell;
use std::rc::Rc;

/// Rail settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RailSettings {
    pub core_width: f64,
    pub ring_width: f64,
    pub segment_length: f64,
}

/// Default rail settings.
pub const DEFAULT_RAIL_SETTINGS: RailSettings = RailSettings {
    core_width: 6.0,
    ring_width: 16.0,
    segment_length: 32.0,
};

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

/// `r_shadows` validator (TS inline `validate` in `registerRenderSettings`).
struct FiniteShadowsBinding;

impl CvarValueBinding for FiniteShadowsBinding {
    fn validate(&self, value: &str) -> Option<String> {
        if !value.trim().is_empty()
            && value
                .trim()
                .parse::<f64>()
                .is_ok_and(|number| number.is_finite())
        {
            None
        } else {
            Some("Shadows require a finite number".to_string())
        }
    }

    fn changed(&mut self, _value: &str) {}
}

/// `finiteNumber` validator factory (TS `finiteNumber`): a non-negative,
/// finite number, with the cvar name in the error message.
struct NonNegativeNumberBinding {
    label: &'static str,
}

impl CvarValueBinding for NonNegativeNumberBinding {
    fn validate(&self, value: &str) -> Option<String> {
        if !value.trim().is_empty()
            && value
                .trim()
                .parse::<f64>()
                .is_ok_and(|number| number.is_finite() && number >= 0.0)
        {
            None
        } else {
            Some(format!("{} requires a non-negative number", self.label))
        }
    }

    fn changed(&mut self, _value: &str) {}
}

/// `flag` validator (TS `flag`): only `"0"` or `"1"`.
struct FlagBinding;

impl CvarValueBinding for FlagBinding {
    fn validate(&self, value: &str) -> Option<String> {
        if value == "0" || value == "1" {
            None
        } else {
            Some("Use 0 or 1".to_string())
        }
    }

    fn changed(&mut self, _value: &str) {}
}

fn register_render_number(
    cvars: &mut CvarRegistry,
    name: &str,
    value: &str,
    summary: &str,
    binding: Rc<RefCell<dyn CvarValueBinding>>,
) -> Result<(), String> {
    cvars.register(name, value, CvarFlag::Archive.as_u32());
    let _ = cvars.bind_value(name, binding)?;
    cvars.document(
        name,
        CvarDocumentation {
            summary: summary.to_string(),
            usage: format!("{name} <value>"),
            examples: vec![format!("{name} {value}")],
            allowed_values: None,
        },
    )?;
    Ok(())
}

/// `registerQ3RendererCvars`: `tr_init.c` renderer cvars that the shared
/// material and scene code consume; shader ones apply to the next shader
/// load, like `CVAR_LATCH`.
pub fn register_q3_renderer_cvars(cvars: &mut CvarRegistry) -> Result<(), String> {
    register_render_number(
        cvars,
        "r_vertexLight",
        "0",
        "Collapse multitexture shaders to vertex lighting. Applies to shaders loaded after a map or vid_restart.",
        Rc::new(RefCell::new(FlagBinding)),
    )?;
    register_render_number(
        cvars,
        "r_detailTextures",
        "1",
        "Draw detail texture stages. Applies to shaders loaded after a map or vid_restart.",
        Rc::new(RefCell::new(FlagBinding)),
    )?;
    register_render_number(
        cvars,
        "r_railWidth",
        "16",
        "Width of railgun ring segments.",
        Rc::new(RefCell::new(NonNegativeNumberBinding {
            label: "r_railWidth",
        })),
    )?;
    register_render_number(
        cvars,
        "r_railCoreWidth",
        "6",
        "Width of the railgun core beam.",
        Rc::new(RefCell::new(NonNegativeNumberBinding {
            label: "r_railCoreWidth",
        })),
    )?;
    register_render_number(
        cvars,
        "r_railSegmentLength",
        "32",
        "Distance between railgun rings.",
        Rc::new(RefCell::new(NonNegativeNumberBinding {
            label: "r_railSegmentLength",
        })),
    )?;
    register_render_number(
        cvars,
        "r_lodCurveError",
        "250",
        "Distance factor at which patch meshes drop tessellation levels.",
        Rc::new(RefCell::new(NonNegativeNumberBinding {
            label: "r_lodCurveError",
        })),
    )?;
    Ok(())
}

/// `registerRenderSettings`: the shared source alias-shadow cvar (both
/// rendering backends consume the same geometry), then the Q3 renderer
/// cvars.
pub fn register_render_settings(cvars: &mut CvarRegistry) -> Result<(), String> {
    cvars.register("r_shadows", "0", CvarFlag::Archive.as_u32());
    let _ = cvars.bind_value("r_shadows", Rc::new(RefCell::new(FiniteShadowsBinding)))?;
    cvars.document(
        "r_shadows",
        CvarDocumentation {
            summary: "Quake model shadows projected onto the sampled floor. Zero disables; nonzero enables.".to_string(),
            usage: "r_shadows [0|1]".to_string(),
            examples: vec!["r_shadows 1".to_string(), "r_shadows 0".to_string()],
            allowed_values: None,
        },
    )?;
    register_q3_renderer_cvars(cvars)
}

/// Live-registry number read (`q3RendererSettings` in TS): missing or
/// null registry yields the fallback; a non-finite value also falls back.
fn registry_number(cvars: Option<&CvarRegistry>, name: &str, fallback: f64) -> f64 {
    match cvars {
        Some(registry) if registry.find(name).is_some() => {
            let value = f64::from(registry.variable_value(name));
            if value.is_finite() {
                value
            } else {
                fallback
            }
        }
        _ => fallback,
    }
}

/// `q3RendererSettings` over a live [`CvarRegistry`] (TS form).
pub fn q3_renderer_settings_from_registry(cvars: Option<&CvarRegistry>) -> Q3RendererSettings {
    Q3RendererSettings {
        rail: RailSettings {
            core_width: registry_number(cvars, "r_railCoreWidth", DEFAULT_RAIL_SETTINGS.core_width),
            ring_width: registry_number(cvars, "r_railWidth", DEFAULT_RAIL_SETTINGS.ring_width),
            segment_length: registry_number(
                cvars,
                "r_railSegmentLength",
                DEFAULT_RAIL_SETTINGS.segment_length,
            ),
        },
        curve_error: registry_number(cvars, "r_lodCurveError", 250.0),
    }
}

/// `shaderProfileFromCvars` over a live [`CvarRegistry`] (TS form).
pub fn shader_profile_from_registry(cvars: Option<&CvarRegistry>) -> FinishShaderProfile {
    let flag = |name: &str, fallback: bool| match cvars {
        Some(registry) if registry.find(name).is_some() => registry.variable_value(name) != 0.0,
        _ => fallback,
    };
    FinishShaderProfile {
        vertex_light: flag("r_vertexLight", DEFAULT_SHADER_PROFILE.vertex_light),
        detail_textures: flag("r_detailTextures", DEFAULT_SHADER_PROFILE.detail_textures),
        ..DEFAULT_SHADER_PROFILE
    }
}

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
            segment_length: read_number(
                values,
                "r_railSegmentLength",
                DEFAULT_RAIL_SETTINGS.segment_length,
            ),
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
