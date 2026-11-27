// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeWorld command splitting and replay.
//! Pure core of `src/network/q1/commands.ts`: `splitQuakeWorldCommand`
//! recursively halves long commands, and `QuakeWorldCommandReplay`
//! retains the source cutoff while suppressing repeated fire.

/// QuakeWorld user command subset.
#[derive(Clone, Debug, PartialEq)]
pub struct QwUserCommand {
    pub milliseconds: i64,
    pub angles: (f64, f64, f64),
    pub buttons: i64,
    pub forward_move: f64,
    pub side_move: f64,
    pub up_move: f64,
    pub impulse: i64,
    pub weapon: i64,
}

/// Move bundle.
#[derive(Clone, Debug, PartialEq)]
pub struct MoveBundle {
    pub oldest: QwUserCommand,
    pub previous: QwUserCommand,
    pub current: QwUserCommand,
}

/// `splitQuakeWorldCommand`: recursively split overlong intervals.
pub fn split_quake_world_command(command: &QwUserCommand, apply: &mut dyn FnMut(&QwUserCommand)) {
    if command.milliseconds > 50 {
        let half_ms = command.milliseconds / 2;
        let half = QwUserCommand {
            milliseconds: half_ms,
            ..command.clone()
        };
        split_quake_world_command(&half, apply);
        split_quake_world_command(&half, apply);
    } else {
        apply(command);
    }
}

/// Command replay state.
#[derive(Clone, Debug, PartialEq)]
pub struct CommandReplay {
    last: QwUserCommand,
}

impl CommandReplay {
    /// New replay state.
    pub fn new() -> Self {
        CommandReplay {
            last: QwUserCommand {
                milliseconds: 0,
                angles: (0.0, 0.0, 0.0),
                buttons: 0,
                forward_move: 0.0,
                side_move: 0.0,
                up_move: 0.0,
                impulse: 0,
                weapon: 0,
            },
        }
    }

    /// Retained cutoff: fire never repeats on lastcmd.
    pub fn last(&self) -> &QwUserCommand {
        &self.last
    }

    /// `run`: replay dropped commands with the source cutoff.
    pub fn run(
        &mut self,
        bundle: &MoveBundle,
        dropped: i64,
        paused: bool,
        apply: &mut dyn FnMut(&QwUserCommand),
    ) {
        if !paused {
            if dropped < 20 {
                for _ in 0..dropped.max(3) {
                    if dropped > 2 {
                        apply(&self.last.clone());
                    }
                }
                if dropped > 1 {
                    apply(&bundle.oldest);
                }
                if dropped > 0 {
                    apply(&bundle.previous);
                }
            }
            apply(&bundle.current);
        }
        self.last = QwUserCommand {
            buttons: 0,
            ..bundle.current.clone()
        };
    }
}
