// NEEDS-LIB-REGISTRATION: pub mod app_startup_uicommon; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Common UI module index live layer.
//! Port of `src/ui/common/index.ts`: the barrel re-export list
//! (controller, draw, layout, skin, assets, localization, controls)
//! as a live registry. Rendering/controller behavior stays with the
//! `ui_*` kernels; this module owns module-name facts so ports can
//! resolve `ui/common/*` imports without the barrel.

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
