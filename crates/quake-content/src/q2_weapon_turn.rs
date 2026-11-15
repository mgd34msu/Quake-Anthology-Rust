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
pub fn begin_q2_weapon_turn(state: &mut Q2WeaponTurnState, allowed: bool, tick: &mut dyn FnMut(bool)) {
    if allowed && !state.weapon_thunk {
        tick(state.latched_buttons & 1 != 0);
    } else {
        state.weapon_thunk = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn latches_only_new_buttons() {
        let mut state = Q2WeaponTurnState::default();
        latch_q2_weapon_buttons(&mut state, 3);
        assert_eq!(state.latched_buttons, 3);
        latch_q2_weapon_buttons(&mut state, 1);
        assert_eq!(state.latched_buttons, 3);
        latch_q2_weapon_buttons(&mut state, 0);
        latch_q2_weapon_buttons(&mut state, 2);
        assert_eq!(state.latched_buttons, 3 | 2);
        assert_eq!(state.buttons, 2);
    }

    #[test]
    fn early_turn_ticks_once_per_thunk() {
        let mut state = Q2WeaponTurnState::default();
        latch_q2_weapon_buttons(&mut state, 1);
        let mut ticks = 0;
        {
            let mut tick = |_: bool| ticks += 1;
            early_q2_weapon_turn(&mut state, &mut tick);
            early_q2_weapon_turn(&mut state, &mut tick);
        }
        assert_eq!(ticks, 1);
        assert!(state.weapon_thunk);
    }

    #[test]
    fn begin_turn_releases_thunk_when_disallowed() {
        let mut state = Q2WeaponTurnState::default();
        latch_q2_weapon_buttons(&mut state, 1);
        let mut closed = Vec::new();
        begin_q2_weapon_turn(&mut state, false, &mut |_: bool| {});
        assert!(!state.weapon_thunk);
        {
            let mut tick = |_: bool| closed.push(1i32);
            begin_q2_weapon_turn(&mut state, true, &mut tick);
        }
        assert_eq!(closed.len(), 1);
    }
}
