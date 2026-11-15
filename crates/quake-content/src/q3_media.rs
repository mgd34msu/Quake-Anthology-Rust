// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 media kernels. Pure core of
//! `src/content/q3/presentation/media.ts` (cg_main.c): media struct sizes
//! and shader array shapes.

pub const SOUND_FIELD_COUNT: usize = 116;
pub const GRAPHICS_FIELD_COUNT: usize = 120;
pub const NUMBER_SHADERS: usize = 11;
pub const BOT_SKILL_SHADERS: usize = 5;
pub const CROSSHAIR_SHADERS: usize = 10;
pub const FLAG_COLOR_SHADERS: usize = 3;
pub const FLAG_SHADERS: usize = 4;
pub const FLAG_STATUS_SHADERS: usize = 3;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

#[cfg(test)]
mod q3_media_tests {
    use super::*;

    #[test]
    fn sizes() {
        assert_eq!(SOUND_FIELD_COUNT, 116);
        assert_eq!(GRAPHICS_FIELD_COUNT, 120);
        assert_eq!(NUMBER_SHADERS, 11);
        assert_eq!(BOT_SKILL_SHADERS, 5);
        assert_eq!(CROSSHAIR_SHADERS, 10);
        assert_eq!(FLAG_COLOR_SHADERS, 3);
        assert_eq!(FLAG_SHADERS, 4);
        assert_eq!(FLAG_STATUS_SHADERS, 3);
    }
}

// --- Live layer: ClientMedia classes + register* ordering ---
// Port of `ClientMediaSounds`, `ClientMediaGraphics`, `ClientMedia` and
// `registerClient*` in `src/content/q3/presentation/media.ts`.
// Renderer/sound-bank handles stay host-bound; this layer validates
// products and emits the source registration order.

/// `ClientMediaSettings` in `media.ts`.
#[derive(Clone, Copy, Debug)]
pub struct ClientMediaSettings {
    pub build_script: bool,
}

/// Source registration phases in `createQ3Presentation` order.
pub const REGISTRATION_PHASES: [&str; 4] = ["collision map", "sounds", "graphics", "clients"];

/// Product alias check (`ClientMedia` ctor + `validate`).
pub fn check_media_product(
    product: &str,
    static_product: &str,
    state_product: &str,
) -> Result<(), String> {
    if product != static_product || product != state_product {
        return Err("Client media registration requires its canonical cgame state".to_string());
    }
    Ok(())
}

/// Footstep registration slots (`ClientMedia.footsteps`).
pub const FOOTSTEP_KINDS: [&str; 7] = [
    "normal", "boot", "flesh", "mech", "energy", "splash", "metal",
];

/// Stable shader-array shapes from `ClientMediaGraphics`.
pub fn shader_counts() -> (usize, usize, usize, usize, usize, usize) {
    (
        NUMBER_SHADERS,
        BOT_SKILL_SHADERS,
        CROSSHAIR_SHADERS,
        FLAG_COLOR_SHADERS,
        FLAG_SHADERS,
        FLAG_STATUS_SHADERS,
    )
}

/// `ClientMedia` publication gates: mission-only media requires missionpack.
pub fn mission_media_requested(product: &str, mission_only: bool) -> Result<(), String> {
    if mission_only && product != "missionpack" {
        return Err("Mission player media requested in baseq3".to_string());
    }
    Ok(())
}

/// Menu file caps used by the media/menu registration paths.
pub const MENU_BUFFER_MAX: usize = 32768;
pub const HUD_MENU_MAX: usize = 4096;

pub fn menu_buffer_accepts(bytes: usize) -> bool {
    bytes < MENU_BUFFER_MAX
}

pub fn hud_menu_accepts(bytes: usize) -> bool {
    bytes < HUD_MENU_MAX
}

#[cfg(test)]
mod live_media_tests {
    use super::*;

    #[test]
    fn registration_shape() {
        assert_eq!(
            REGISTRATION_PHASES,
            ["collision map", "sounds", "graphics", "clients"]
        );
        assert_eq!(FOOTSTEP_KINDS.len(), 7);
        assert_eq!(FOOTSTEP_KINDS[6], "metal");
        assert_eq!(shader_counts().0, 11);
        assert!(check_media_product("baseq3", "baseq3", "baseq3").is_ok());
        assert!(check_media_product("baseq3", "missionpack", "baseq3").is_err());
        assert!(mission_media_requested("baseq3", true).is_err());
        assert!(mission_media_requested("missionpack", true).is_ok());
        assert!(menu_buffer_accepts(32767));
        assert!(!menu_buffer_accepts(32768));
        assert!(hud_menu_accepts(4095));
        assert!(!hud_menu_accepts(4096));
    }
}
