// NEEDS-LIB-REGISTRATION: pub mod app_startup_ui; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Application seat UI live layer.
//! Port of `src/app/bootstrap/ui.ts` (`ApplicationSeatUi`):
//! pause-menu ownership, input routing (console/chat bypass, menu
//! capture, wheel fallback), `sample` holster/consume facts,
//! `cycleWeapon` dialect gate, `weaponOcclusion` policy, and
//! presentation-event classification. Simulation/HUD owners stay
//! host-bound; this module owns the dispatch facts.

use std::collections::HashSet;

/// Pause-menu id.
pub const GAME_MENU: &str = "menu:application:game";

/// Player-death menu id (pause held while active).
pub const DEATH_MENU: &str = "menu:application:death";

/// Primary menu key.
pub const KEY_ESCAPE: u32 = 27;

/// Console/chat focus bypasses UI input.
pub fn input_bypassed(focus_kind: &str) -> bool {
    focus_kind == "console" || focus_kind == "chat"
}

/// `pauseMenuOpen`: manual pause, team arena, or death outside its menu.
pub fn pause_menu_open(
    manual_pause: bool,
    team_arena_active: bool,
    death_active: bool,
    death_menu_active: bool,
) -> bool {
    manual_pause || team_arena_active || (death_active && !death_menu_active)
}

/// Menu-open key/button gesture (Escape key or controller button 6).
pub fn menu_gesture_is_down(key_escape_down: bool, controller_button6_down: bool) -> bool {
    key_escape_down || controller_button6_down
}

/// Input routing outcome.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputRoute {
    DeathHandled,
    PromptHandled,
    MenuHandled,
    WheelHandled,
    Unhandled,
}

/// Route one input event.
pub fn route_input(
    death_handles: bool,
    prompt_handles: bool,
    menu_active: bool,
    menu_handles: bool,
    wheel_handles: bool,
    bypassed: bool,
) -> InputRoute {
    if death_handles {
        return InputRoute::DeathHandled;
    }
    if bypassed {
        return InputRoute::Unhandled;
    }
    if prompt_handles {
        return InputRoute::PromptHandled;
    }
    if menu_active {
        return if menu_handles {
            InputRoute::MenuHandled
        } else {
            InputRoute::Unhandled
        };
    }
    if wheel_handles {
        InputRoute::WheelHandled
    } else {
        InputRoute::Unhandled
    }
}

/// Attack holster outcome (`sample` in TS).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SampleHolster {
    pub holster: bool,
    pub consume_attack: bool,
}

/// `sample`: attack is suppressed while the wheel holds or locks.
pub fn sample_holster(
    holster: bool,
    consume_attack: bool,
    attack_active: bool,
    now_ms: f64,
    lock_until: f64,
) -> SampleHolster {
    if !holster && !consume_attack && now_ms >= lock_until {
        return SampleHolster {
            holster: false,
            consume_attack: false,
        };
    }
    if attack_active {
        return SampleHolster {
            holster: true,
            consume_attack,
        };
    }
    SampleHolster {
        holster,
        consume_attack,
    }
}

/// `cycleWeapon` gate: non-guest, Q2 rerelease only.
pub fn cycle_weapon_allowed(guest_ui: bool, dialect_q2_rerelease: bool) -> bool {
    !guest_ui && dialect_q2_rerelease
}

/// `switchWeapon` gate: non-guest, Q1 weapon only.
pub fn switch_weapon_allowed(guest_ui: bool, active_weapon_q1: bool) -> bool {
    !guest_ui && active_weapon_q1
}

/// Weapon occlusion rect count (2 vitals, 3 with weapon status).
pub fn occlusion_rect_count(
    guest_ui: bool,
    game_visible: bool,
    focus_game: bool,
    has_weapon_status: bool,
) -> usize {
    if guest_ui || !game_visible || !focus_game {
        return 0;
    }
    if has_weapon_status {
        3
    } else {
        2
    }
}

/// Presentation event classification (`receive` in TS).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PresentationClass {
    InventoryOpen,
    InventoryClose,
    Q2Userinfo,
    CtfComposition,
    CenterPrint,
    Notify,
    Ignore,
}

/// Classify a presentation event by kind.
pub fn classify_presentation(
    kind: &str,
    visible: Option<bool>,
    chat_level: bool,
    argument: Option<&str>,
) -> PresentationClass {
    match kind {
        "inventory" => {
            if visible == Some(true) {
                PresentationClass::InventoryOpen
            } else if visible == Some(false) {
                PresentationClass::InventoryClose
            } else {
                PresentationClass::Ignore
            }
        }
        "userinfo" => PresentationClass::Q2Userinfo,
        "ctf" | "lmctf" => PresentationClass::CtfComposition,
        "server-command" => match argument {
            Some("cp") => PresentationClass::CenterPrint,
            Some("chat") | Some("tchat") => PresentationClass::Notify,
            _ => PresentationClass::Ignore,
        },
        _ if chat_level => PresentationClass::Notify,
        _ => PresentationClass::Ignore,
    }
}

/// Inventory menu visibility edge.
pub fn inventory_edge(visible: bool, inventory_menu_active: bool) -> Option<PresentationClass> {
    if visible && !inventory_menu_active {
        Some(PresentationClass::InventoryOpen)
    } else if !visible && inventory_menu_active {
        Some(PresentationClass::InventoryClose)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pause_and_bypass() {
        assert!(pause_menu_open(true, false, false, false));
        assert!(pause_menu_open(false, true, false, false));
        assert!(pause_menu_open(false, false, true, false));
        assert!(!pause_menu_open(false, false, true, true));
        assert!(!pause_menu_open(false, false, false, false));
        assert!(input_bypassed("console"));
        assert!(input_bypassed("chat"));
        assert!(!input_bypassed("game"));
        assert!(menu_gesture_is_down(true, false));
        assert!(menu_gesture_is_down(false, true));
        assert!(!menu_gesture_is_down(false, false));
    }

    #[test]
    fn routing_priority() {
        assert_eq!(
            route_input(true, true, true, true, true, false),
            InputRoute::DeathHandled
        );
        assert_eq!(
            route_input(false, false, false, false, false, true),
            InputRoute::Unhandled
        );
        assert_eq!(
            route_input(false, true, false, false, false, false),
            InputRoute::PromptHandled
        );
        assert_eq!(
            route_input(false, false, true, true, true, false),
            InputRoute::MenuHandled
        );
        assert_eq!(
            route_input(false, false, false, false, true, false),
            InputRoute::WheelHandled
        );
        assert_eq!(
            route_input(false, false, false, false, false, false),
            InputRoute::Unhandled
        );
    }

    #[test]
    fn holster_and_gates() {
        let free = sample_holster(false, false, true, 100.0, 0.0);
        assert!(!free.holster);
        let held = sample_holster(true, false, true, 100.0, 0.0);
        assert!(held.holster);
        let locked = sample_holster(false, false, true, 100.0, 200.0);
        assert!(locked.holster);
        assert!(cycle_weapon_allowed(false, true));
        assert!(!cycle_weapon_allowed(true, true));
        assert!(!cycle_weapon_allowed(false, false));
        assert!(switch_weapon_allowed(false, true));
        assert!(!switch_weapon_allowed(true, true));
        assert_eq!(occlusion_rect_count(true, true, true, true), 0);
        assert_eq!(occlusion_rect_count(false, true, true, true), 3);
        assert_eq!(occlusion_rect_count(false, true, true, false), 2);
        assert_eq!(occlusion_rect_count(false, false, true, true), 0);
    }

    #[test]
    fn presentation_classes() {
        assert_eq!(
            classify_presentation("inventory", Some(true), false, None),
            PresentationClass::InventoryOpen
        );
        assert_eq!(
            classify_presentation("inventory", Some(false), false, None),
            PresentationClass::InventoryClose
        );
        assert_eq!(
            classify_presentation("server-command", None, false, Some("cp")),
            PresentationClass::CenterPrint
        );
        assert_eq!(
            classify_presentation("server-command", None, false, Some("chat")),
            PresentationClass::Notify
        );
        assert_eq!(
            classify_presentation("print", None, true, None),
            PresentationClass::Notify
        );
        assert_eq!(
            classify_presentation("print", None, false, None),
            PresentationClass::Ignore
        );
        assert_eq!(
            inventory_edge(true, false),
            Some(PresentationClass::InventoryOpen)
        );
        assert_eq!(
            inventory_edge(false, true),
            Some(PresentationClass::InventoryClose)
        );
        assert_eq!(inventory_edge(true, true), None);
        let mut set = HashSet::new();
        set.insert("game".to_string());
        assert!(set.contains("game"));
    }
}
