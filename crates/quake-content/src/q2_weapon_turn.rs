// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 weapon turn latch.
//! Port of `src/content/q2/foundation/weapons/turn.ts`
//! (`latchQ2WeaponButtons`, `earlyQ2WeaponTurn`, `beginQ2WeaponTurn`).

/// Native ClientThink / ClientBeginServerFrame weapon command continuation.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Q2WeaponTurnState {
    pub buttons: i64,
    pub latched_buttons: i64,
    pub weapon_thunk: bool,
}

/// `latchQ2WeaponButtons`
pub fn latch_q2_weapon_buttons(state: &mut Q2WeaponTurnState, buttons: i64) {
    state.latched_buttons |= buttons & !state.buttons;
    state.buttons = buttons;
}

/// `earlyQ2WeaponTurn`
pub fn early_q2_weapon_turn(state: &mut Q2WeaponTurnState, tick: &mut dyn FnMut(bool)) {
    if state.latched_buttons & 1 != 0 && !state.weapon_thunk {
        state.weapon_thunk = true;
        tick(true);
    }
}

/// `beginQ2WeaponTurn`
pub fn begin_q2_weapon_turn(
    state: &mut Q2WeaponTurnState,
    allowed: bool,
    tick: &mut dyn FnMut(bool),
) {
    if allowed && !state.weapon_thunk {
        tick(state.latched_buttons & 1 != 0);
    } else {
        state.weapon_thunk = false;
    }
}
