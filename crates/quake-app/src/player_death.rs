// SPDX-License-Identifier: GPL-2.0-or-later
//! Player death menu.
//! Port of `src/app/bootstrap/player-death.ts`
//! (`SeatPlayerDeath`): the death menu model and dismissal
//! inputs.

/// Menu id.
pub const PLAYER_DEATH_MENU: &str = "menu:application:death";

/// `SeatPlayerDeath` state.
#[derive(Clone, Debug, Default)]
pub struct SeatPlayerDeath {
    pub active: bool,
    pub busy: bool,
    pub message: String,
}

impl SeatPlayerDeath {
    pub fn new() -> Self {
        Self::default()
    }

    /// `observe`: open on death, close on revive.
    pub fn observe(&mut self, health: f64, menu_open: bool) -> DeathAction {
        if health > 0.0 {
            if self.active {
                self.active = false;
                return DeathAction::CloseAll;
            }
            return DeathAction::None;
        }
        if !self.active {
            self.active = true;
            return DeathAction::OpenMenu;
        }
        if !menu_open {
            return DeathAction::OpenMenu;
        }
        DeathAction::None
    }

    pub fn controls_visible(&self, saves_unavailable: bool) -> (bool, bool) {
        (!saves_unavailable, !self.busy)
    }
}

/// Death observation action.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeathAction {
    None,
    OpenMenu,
    CloseAll,
}

/// Dismissal input kinds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DismissInput {
    Key { escape: bool },
    ControllerButton { button: i32 },
    MouseButton { button: i32 },
}

/// Menu dismissal.
pub fn dismisses(active: bool, menu_open: bool, input: &DismissInput) -> bool {
    if !active || !menu_open {
        return false;
    }
    match input {
        DismissInput::Key { escape } => *escape,
        DismissInput::ControllerButton { button } => matches!(button, 1 | 6),
        DismissInput::MouseButton { button } => *button == 3,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn death_menu() {
        let mut death = SeatPlayerDeath::new();
        assert_eq!(death.observe(100.0, false), DeathAction::None);
        assert_eq!(death.observe(0.0, false), DeathAction::OpenMenu);
        assert!(death.active);
        assert_eq!(death.observe(-5.0, true), DeathAction::None);
        assert_eq!(death.observe(50.0, true), DeathAction::CloseAll);
        assert!(!death.active);
        assert_eq!(death.controls_visible(false), (true, true));
        assert!(dismisses(true, true, &DismissInput::Key { escape: true }));
        assert!(dismisses(true, true, &DismissInput::ControllerButton { button: 6 }));
        assert!(dismisses(true, true, &DismissInput::MouseButton { button: 3 }));
        assert!(!dismisses(true, false, &DismissInput::Key { escape: true }));
        assert_eq!(PLAYER_DEATH_MENU, "menu:application:death");
    }
}
