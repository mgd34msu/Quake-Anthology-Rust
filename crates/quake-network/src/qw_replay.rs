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
        let half = QwUserCommand { milliseconds: half_ms, ..command.clone() };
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
    pub fn run(&mut self, bundle: &MoveBundle, dropped: i64, paused: bool, apply: &mut dyn FnMut(&QwUserCommand)) {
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
        self.last = QwUserCommand { buttons: 0, ..bundle.current.clone() };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command(ms: i64) -> QwUserCommand {
        QwUserCommand { milliseconds: ms, angles: (0.0, 0.0, 0.0), buttons: 1, forward_move: 0.0, side_move: 0.0, up_move: 0.0, impulse: 0, weapon: 0 }
    }

    #[test]
    fn split_halves_long_intervals() {
        let mut applied = Vec::new();
        split_quake_world_command(&command(100), &mut |item| applied.push(item.milliseconds));
        assert_eq!(applied, vec![50, 50]);
        let mut applied = Vec::new();
        split_quake_world_command(&command(50), &mut |item| applied.push(item.milliseconds));
        assert_eq!(applied, vec![50]);
        let mut applied = Vec::new();
        split_quake_world_command(&command(120), &mut |item| applied.push(item.milliseconds));
        assert_eq!(applied, vec![30, 30, 30, 30]);
    }

    #[test]
    fn replay_runs_current_and_retains_cutoff() {
        let bundle = MoveBundle { oldest: command(10), previous: command(20), current: command(30) };
        let mut replay = CommandReplay::new();
        let mut applied = Vec::new();
        replay.run(&bundle, 1, false, &mut |item| applied.push(item.milliseconds));
        assert_eq!(applied, vec![20, 30]);
        // retained cutoff carries no fire buttons
        assert_eq!(replay.last().buttons, 0);
        assert_eq!(replay.last().milliseconds, 30);
    }

    #[test]
    fn replay_cutoffs_at_twenty() {
        let bundle = MoveBundle { oldest: command(1), previous: command(2), current: command(3) };
        let mut replay = CommandReplay::new();
        let mut applied = Vec::new();
        replay.run(&bundle, 20, false, &mut |item| applied.push(item.milliseconds));
        assert_eq!(applied, vec![3]); // dropped >= 20 runs only current
        // paused runs nothing but still retains
        let mut applied = Vec::new();
        replay.run(&bundle, 5, true, &mut |item| applied.push(item.milliseconds));
        assert!(applied.is_empty());
        assert_eq!(replay.last().milliseconds, 3);
    }
}
