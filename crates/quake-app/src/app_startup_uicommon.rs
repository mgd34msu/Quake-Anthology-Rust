// NEEDS-LIB-REGISTRATION: pub mod app_startup_uicommon; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Common UI module index live layer.
//! Port of `src/ui/common/index.ts`: the barrel re-export list
//! (controller, draw, layout, skin, assets, localization, controls)
//! as a live registry. Rendering/controller behavior stays with the
//! `ui_*` kernels; this module owns module-name facts so ports can
//! resolve `ui/common/*` imports without the barrel.
//!
//! Also ports the `src/ui/common/menu-theme.ts` draw-command
//! envelopes (`menuBackdrop`, `menuPanel`) that `menu_theme.rs`
//! left host-side: both are pure over the draw context's
//! viewport/safe-area and are live in the startup menu
//! (`src/app/bootstrap/startup-menu.ts`) and the seat pause draw
//! (`src/app/bootstrap/ui.ts`).

use quake_contracts::math::{Vec2, Vec4};
use quake_contracts::ui::{Rect, UiDrawCommand, UiDrawContext};

use crate::menu_theme::{MAIN_MENU_BACKGROUND_SIZE, menu_backdrop_crop, menu_panel_rect_for};
use crate::ui_assets::MAIN_BACKGROUND_ID;
use crate::ui_layout::{Rect as LayoutRect, fit_ui, transform_ui_draw_command};

/// Common UI modules in barrel order.
pub const COMMON_UI_MODULES: [&str; 7] = [
    "controller",
    "draw",
    "layout",
    "skin",
    "assets",
    "localization",
    "controls",
];

/// Is a module part of the common barrel?
pub fn is_common_module(name: &str) -> bool {
    COMMON_UI_MODULES.contains(&name)
}

/// Barrel names (`ui/common/index.ts` re-exports).
pub fn common_module_names() -> Vec<String> {
    COMMON_UI_MODULES
        .iter()
        .map(|name| format!("ui/common/{name}.ts"))
        .collect()
}

/// Resolve a `ui/common` import specifier to its module.
pub fn resolve_common_import(specifier: &str) -> Option<String> {
    let stripped = specifier.strip_prefix("ui/common/").unwrap_or(specifier);
    let stripped = stripped.strip_suffix(".ts").unwrap_or(stripped);
    let stripped = stripped.strip_suffix(".js").unwrap_or(stripped);
    if is_common_module(stripped) {
        Some(stripped.to_string())
    } else {
        None
    }
}

/// Module count for diagnostics.
pub fn common_module_count() -> usize {
    COMMON_UI_MODULES.len()
}

/// `menuBackdrop` in `src/ui/common/menu-theme.ts`: the main-menu
/// background image covering the seat viewport, cover-cropped so
/// the viewport aspect fills without distortion.
pub fn menu_backdrop(context: &UiDrawContext) -> UiDrawCommand {
    let viewport = &context.binding.viewport;
    let (art_w, art_h) = MAIN_MENU_BACKGROUND_SIZE;
    let (crop_x, crop_y) = menu_backdrop_crop(viewport.width, viewport.height, art_w, art_h);
    UiDrawCommand::Image {
        resource: MAIN_BACKGROUND_ID.to_string(),
        rect: viewport.clone(),
        tex_coords: [
            Vec2 { x: crop_x as f32, y: crop_y as f32 },
            Vec2 { x: (1.0 - crop_x) as f32, y: (1.0 - crop_y) as f32 },
        ],
        color: Vec4 { x: 1.0, y: 1.0, z: 1.0, w: 1.0 },
    }
}

/// `menuPanel` in `src/ui/common/menu-theme.ts`: the one menu box
/// in 640x480 UI space (narrow on the main menu), fitted into the
/// seat safe area at `menu_scale` (TS defaults: `narrow = false`,
/// `menuScale = 1`). An empty safe area yields a zero-size
/// transparent fill at the area origin; a non-positive or
/// non-finite scale surfaces the `fitUi` range error.
pub fn menu_panel(context: &UiDrawContext, narrow: bool, menu_scale: f64) -> Result<UiDrawCommand, String> {
    let area = &context.binding.safe_area;
    if area.width <= 0.0 || area.height <= 0.0 {
        return Ok(UiDrawCommand::Fill {
            rect: Rect { x: area.x, y: area.y, width: 0.0, height: 0.0 },
            color: Vec4 { x: 0.0, y: 0.0, z: 0.0, w: 0.0 },
        });
    }
    let panel = menu_panel_rect_for(narrow);
    let transform = fit_ui(
        LayoutRect { x: area.x, y: area.y, width: area.width, height: area.height },
        menu_scale,
    )?;
    Ok(transform_ui_draw_command(
        &UiDrawCommand::Fill {
            rect: Rect { x: panel.x, y: panel.y, width: panel.width, height: panel.height },
            color: Vec4 {
                x: 0.025,
                y: 0.035,
                z: 0.045,
                w: if narrow { 0.86 } else { 0.96 },
            },
        },
        transform,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn barrel_order_and_membership() {
        assert_eq!(common_module_count(), 7);
        assert_eq!(COMMON_UI_MODULES[0], "controller");
        assert_eq!(COMMON_UI_MODULES[6], "controls");
        assert!(is_common_module("skin"));
        assert!(!is_common_module("legacy/menu"));
    }

    #[test]
    fn import_resolution() {
        assert_eq!(
            resolve_common_import("ui/common/controller.ts").as_deref(),
            Some("controller")
        );
        assert_eq!(
            resolve_common_import("ui/common/skin"),
            Some("skin".to_string())
        );
        assert_eq!(resolve_common_import("ui/common/legacy/menu.ts"), None);
        assert_eq!(common_module_names().len(), 7);
    }
}
