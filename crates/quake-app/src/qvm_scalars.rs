// NEEDS-LIB-REGISTRATION: pub mod qvm_scalars; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM client input scalars.
//!
//! Ports the pure input kernels of
//! `src/app/bootstrap/q3-client/qvm-scalars.ts`: the
//! `actionCommands` map, the `bindingCommand` projection, and the
//! `physical` mouse/key mapping (plus its QVM `CG_KEY_GETKEY`
//! inverse). The `UI_GETCLIENTSTATE` record layout is in
//! `scores.rs`; the syscall dispatch is QVM FFI.

/// `KeyCode.Mouse1` (first mouse key code).
pub const QVM_KEY_MOUSE1: i64 = 178;
/// `KeyCode.Mouse5` (last mouse key code).
pub const QVM_KEY_MOUSE5: i64 = 182;

/// `actionCommands` lookup: returns the QVM command text for an
/// input action, or `None` when the action has no mapping.
pub fn qvm_action_command(action: &str) -> Option<&'static str> {
    match action {
        "attack" => Some("+attack"),
        "jump" => Some("+moveup"),
        "forward" => Some("+forward"),
        "back" => Some("+back"),
        "move-left" => Some("+moveleft"),
        "move-right" => Some("+moveright"),
        "move-up" => Some("+moveup"),
        "move-down" => Some("+movedown"),
        "use" => Some("+use"),
        "crouch" => Some("+movedown"),
        "walk" => Some("+speed"),
        "scores" => Some("+scores"),
        "next-weapon" => Some("weapnext"),
        "previous-weapon" => Some("weapprev"),
        "menu" => Some("togglemenu"),
        _ => None,
    }
}

/// `bindingCommand`: command targets pass through; action targets
/// resolve through `actionCommands` (empty when unmapped).
pub fn qvm_binding_command(
    is_command: bool,
    command_text: &str,
    action: &str,
) -> String {
    if is_command {
        command_text.to_string()
    } else {
        qvm_action_command(action).unwrap_or("").to_string()
    }
}

/// `physicalMouseButton` / `quakeMouseButton`: button 2 and 3 swap.
pub fn qvm_physical_mouse_button(quake_button: i64) -> i64 {
    match quake_button {
        2 => 3,
        3 => 2,
        other => other,
    }
}

/// `physical`: mouse-button physical input (button 1..=5) when the
/// key is in the `Mouse1..=Mouse5` range, else `None` (keyboard).
pub fn qvm_physical_mouse(key: i64) -> Option<i64> {
    if (QVM_KEY_MOUSE1..=QVM_KEY_MOUSE5).contains(&key) {
        Some(qvm_physical_mouse_button(key - QVM_KEY_MOUSE1 + 1))
    } else {
        None
    }
}

/// `CG_KEY_GETKEY` inverse: key code for a mouse physical button.
pub fn qvm_mouse_key_button(physical_button: i64) -> i64 {
    QVM_KEY_MOUSE1 + qvm_physical_mouse_button(physical_button) - 1
}
