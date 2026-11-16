// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 client policy kernels. Pure core of
//! `src/content/q3/team-arena/client-policy.ts` (g_active.c): spectator
//! follow slots, inactivity timers, and intermission ready edges.

pub const MASK_SPECTATOR: i32 = 1 | 0x10000;
pub const VOTE_FLAGS: i32 = 0x4000 | 0x80000;
pub const EF_TALK: i32 = 0x1000;
pub const EF_FIRING: i32 = 0x100;
pub const SPECTATOR_SPEED: i32 = 400;
pub const INACTIVITY_IDLE: i32 = 60000;
pub const INACTIVITY_WARNING: i32 = 10000;
pub const FOLLOW_PREVIOUS: i32 = -1;
pub const FOLLOW_NEXT: i32 = -2;
pub const BUTTON_ATTACK: i32 = 1;
pub const BUTTON_USE_HOLDABLE: i32 = 4;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Resolve a follow slot: -1 takes follow1, -2 takes follow2.
pub fn follow_slot(spectator_client: i32, follow1: i32, follow2: i32) -> i32 {
    if spectator_client == FOLLOW_PREVIOUS {
        follow1
    } else if spectator_client == FOLLOW_NEXT {
        follow2
    } else {
        spectator_client
    }
}

/// Inactivity reset time for a disabled timer (seconds == 0).
pub fn inactivity_disabled(time: i32) -> i32 {
    time.wrapping_add(INACTIVITY_IDLE)
}

/// Inactivity reset time after activity.
pub fn inactivity_active(time: i32, seconds: i32) -> i32 {
    time.wrapping_add(seconds.wrapping_mul(1000))
}

/// Inactivity drop due (strictly past the deadline).
pub fn inactivity_drop_due(time: i32, deadline: i32) -> bool {
    time > deadline
}

/// Inactivity warning window: inside the last 10 seconds.
pub fn inactivity_warning_due(time: i32, deadline: i32) -> bool {
    time > deadline.wrapping_sub(INACTIVITY_WARNING)
}

/// Intermission ready edge: attack or use-holdable newly pressed.
pub fn ready_edge(buttons: i32, old_buttons: i32) -> bool {
    (buttons & (BUTTON_ATTACK | BUTTON_USE_HOLDABLE) & (old_buttons ^ buttons)) != 0
}

/// Whether a command counts as activity for the inactivity timer.
pub fn is_activity(forward: i32, right: i32, up: i32, buttons: i32) -> bool {
    forward != 0 || right != 0 || up != 0 || (buttons & 1) != 0
}

// --- Live layer: ClientPolicyContext ---
// Port of `ClientPolicyContext` in `src/content/q3/team-arena/client-policy.ts`
// (g_active.c): spectator think/follow, inactivity timers, intermission
// ready edges.

/// Spectator state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SpectatorState {
    #[default]
    Following,
    Free,
}

/// Policy client state.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ClientPolicyState {
    pub pm_type: i32,
    pub speed: i32,
    pub buttons: i32,
    pub old_buttons: i32,
    pub spectator_state: SpectatorState,
    pub spectator_client: i32,
    pub follow1: i32,
    pub follow2: i32,
    pub inactivity_time: i32,
    pub inactivity_seconds: i32,
    pub inactivity_warning: bool,
    pub local_client: bool,
    pub eflags: i32,
    pub pm_flags: i32,
    pub ready_to_exit: bool,
}

/// `ClientPolicyContext` seam (extends `ClientMovementHost`).
pub trait ClientPolicyHost {
    fn move_client(&mut self, forward: i32, right: i32, up: i32, buttons: i32, mask: i32, debug_level: i32);
    fn touch_triggers(&mut self);
    fn follow_cycle(&mut self, direction: i32);
    fn client_begin(&mut self, client_num: i32);
    fn drop_client(&mut self, client_num: i32, reason: &str);
    fn send_server_command(&mut self, client_num: i32, text: &str);
    fn time(&self) -> i32;
}

/// `ClientPolicyContext` live dispatcher.
pub struct ClientPolicyContext {
    pub time: i32,
    pub inactivity_seconds: i32,
    pub follow1: i32,
    pub follow2: i32,
}

impl ClientPolicyContext {
    pub fn new(time: i32, inactivity_seconds: i32, follow1: i32, follow2: i32) -> Self {
        Self {
            time,
            inactivity_seconds,
            follow1,
            follow2,
        }
    }

    /// `spectatorThink` — free spectators move; followers keep the body.
    pub fn spectator_think<H: ClientPolicyHost>(
        &mut self,
        host: &mut H,
        state: &mut ClientPolicyState,
        command: &CommandMove,
        client_num: i32,
    ) {
        if state.spectator_state != SpectatorState::Following {
            state.pm_type = 2; // PM_SPECTATOR
            state.speed = SPECTATOR_SPEED;
            host.move_client(
                command.forward,
                command.right,
                command.up,
                command.buttons,
                MASK_SPECTATOR,
                0,
            );
            host.touch_triggers();
            let _ = client_num;
        }
        state.old_buttons = state.buttons;
        state.buttons = command.buttons;
        if (state.buttons & BUTTON_ATTACK) != 0 && (state.old_buttons & BUTTON_ATTACK) == 0 {
            host.follow_cycle(1);
        }
    }

    /// `snapshotViewSource` — FOLLOW flag selects the followed state.
    pub fn view_source(&self, own: &ClientPolicyState, followed: &ClientPolicyState) -> ClientPolicyState {
        const FOLLOW: i32 = 1;
        if (own.pm_flags & FOLLOW) == 0 {
            own.clone()
        } else {
            followed.clone()
        }
    }

    /// `spectatorClientEndFrame` scoreboard flag.
    pub fn scoreboard_flag(&self, state: &mut ClientPolicyState, scoreboard: bool) {
        const SCOREBOARD: i32 = 2;
        if scoreboard {
            state.pm_flags |= SCOREBOARD;
        } else {
            state.pm_flags &= !SCOREBOARD;
        }
    }

    /// Follow target resolution.
    pub fn follow_target(&self, spectator_client: i32) -> i32 {
        follow_slot(spectator_client, self.follow1, self.follow2)
    }

    /// `clientInactivityTimer` step — disabled/active resets first,
    /// then (non-local) drop and one-shot warning.
    pub fn inactivity_step<H: ClientPolicyHost>(
        &mut self,
        host: &mut H,
        state: &mut ClientPolicyState,
        command: &CommandMove,
        client_num: i32,
    ) -> InactivityAction {
        self.time = host.time();
        if self.inactivity_seconds == 0 {
            state.inactivity_time = inactivity_disabled(self.time);
            state.inactivity_warning = false;
            return InactivityAction::Active;
        }
        if is_activity(command.forward, command.right, command.up, command.buttons) {
            state.inactivity_time = inactivity_active(self.time, self.inactivity_seconds);
            state.inactivity_warning = false;
            return InactivityAction::Active;
        }
        if state.local_client {
            return InactivityAction::Idle;
        }
        if inactivity_drop_due(self.time, state.inactivity_time) {
            host.drop_client(client_num, "Dropped due to inactivity");
            return InactivityAction::Dropped;
        }
        if inactivity_warning_due(self.time, state.inactivity_time) && !state.inactivity_warning {
            state.inactivity_warning = true;
            host.send_server_command(client_num, "cp \"Ten seconds until inactivity drop!\n\"");
            return InactivityAction::Warned;
        }
        InactivityAction::Idle
    }

    /// `clientIntermissionThink` — clears talk/firing flags and sets
    /// the ready-to-exit edge on attack/use-holdable.
    pub fn intermission_ready(buttons: i32, old_buttons: i32) -> bool {
        ready_edge(buttons, old_buttons)
    }

    pub fn intermission_think(&mut self, state: &mut ClientPolicyState, buttons: i32) {
        state.eflags &= !(EF_TALK | EF_FIRING);
        state.old_buttons = state.buttons;
        state.buttons = buttons;
        if ready_edge(state.buttons, state.old_buttons) {
            state.ready_to_exit = true;
        }
    }
}

/// Movement command mirror (`UserCommand` movement fields).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CommandMove {
    pub forward: i32,
    pub right: i32,
    pub up: i32,
    pub buttons: i32,
}

/// Inactivity outcome.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InactivityAction {
    Active,
    Idle,
    Warned,
    Dropped,
}

#[cfg(test)]
mod q3_client_policy_tests {
    use super::*;

    #[test]
    fn constants() {
        assert_eq!(MASK_SPECTATOR, 1 | 0x10000);
        assert_eq!(VOTE_FLAGS, 0x4000 | 0x80000);
        assert_eq!(EF_TALK, 0x1000);
        assert_eq!(EF_FIRING, 0x100);
        assert_eq!(SPECTATOR_SPEED, 400);
        assert_eq!(FOLLOW_PREVIOUS, -1);
        assert_eq!(FOLLOW_NEXT, -2);
    }

    #[test]
    fn slots_and_timers() {
        assert_eq!(follow_slot(-1, 7, 9), 7);
        assert_eq!(follow_slot(-2, 7, 9), 9);
        assert_eq!(follow_slot(3, 7, 9), 3);
        assert_eq!(inactivity_disabled(5000), 65000);
        assert_eq!(inactivity_active(1000, 45), 46000);
        assert!(!inactivity_drop_due(1000, 1000));
        assert!(inactivity_drop_due(1001, 1000));
        assert!(inactivity_warning_due(1000, 10000));
        assert!(!inactivity_warning_due(1000, 20000));
        assert!(inactivity_warning_due(10001, 20000));
        assert!(is_activity(1, 0, 0, 0));
        assert!(is_activity(0, 0, 0, 1));
        assert!(!is_activity(0, 0, 0, 0));
    }
}
