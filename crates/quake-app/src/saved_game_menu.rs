// SPDX-License-Identifier: GPL-2.0-or-later
//! Saved-game menu model.
//! Port of `src/ui/saves/menu.ts` (`registerSavedGameMenus`):
//! menu ids and busy gating.

/// Save menu id.
pub const SAVE_MENU: &str = "menu:saves:save";

/// Load menu id.
pub const LOAD_MENU: &str = "menu:saves:load";

/// Name menu id.
pub const NAME_MENU: &str = "menu:saves:name";

/// Overwrite menu id.
pub const CONFIRM_MENU: &str = "menu:saves:overwrite";

/// `SavedGameMenuService` unavailable reason.
pub fn unavailable_reason(service_present: bool, saving: bool) -> Option<String> {
    let _ = saving;
    if !service_present {
        Some("Remote games cannot be saved or loaded here.".to_string())
    } else {
        None
    }
}
