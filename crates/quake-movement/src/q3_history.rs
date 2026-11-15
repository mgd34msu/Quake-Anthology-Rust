// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 command history.
//! Pure core of `src/movement/q3/prediction.ts` (`Q3CommandHistory`):
//! the zeroed CMD_BACKUP ring behind `CL_GetUserCmd`.

use quake_contracts::protocol::Q3UserCommand;

/// CMD_BACKUP ring size.
pub const CMD_BACKUP: usize = 64;

/// Q3 command ring: 64 zeroed slots behind a wrapping command number.
pub struct Q3CommandHistory {
    commands: [Q3UserCommand; 64],
    number: i64,
}

fn empty_command() -> Q3UserCommand {
    Q3UserCommand {
        server_time_milliseconds: 0.0,
        angle_words: [0, 0, 0],
        buttons: 0.0,
        weapon: 0.0,
        forward_move: 0.0,
        right_move: 0.0,
        up_move: 0.0,
    }
}

impl Q3CommandHistory {
    /// New history with zeroed slots and number 0.
    pub fn new() -> Self {
        Q3CommandHistory {
            commands: std::array::from_fn(|_| empty_command()),
            number: 0,
        }
    }

    /// Current command number.
    pub fn current_number(&self) -> i64 {
        self.number
    }

    /// Appends a copy of the command and returns its number.
    pub fn append(&mut self, command: Q3UserCommand) -> i64 {
        self.number = self.number.wrapping_add(1);
        self.commands[(self.number & 63) as usize] = command;
        self.number
    }

    /// Reads a command by number: error on non-integer/future numbers,
    /// none when evicted from the ring, else a copy.
    pub fn read(&self, number: f64) -> Result<Option<Q3UserCommand>, String> {
        if !number.is_finite() || number.fract() != 0.0 {
            return Err("Invalid user command number".to_string());
        }
        let number = number as i64;
        if number > self.number {
            return Err(format!("CL_GetUserCmd: {number} >= {}", self.number));
        }
        if number <= self.number - 64 {
            return Ok(None);
        }
        Ok(Some(self.commands[(number & 63) as usize].clone()))
    }
}

impl Default for Q3CommandHistory {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command(weapon: f64) -> Q3UserCommand {
        Q3UserCommand { weapon, ..empty_command() }
    }

    #[test]
    fn append_and_read() {
        let mut history = Q3CommandHistory::new();
        assert_eq!(history.current_number(), 0);
        assert_eq!(history.append(command(3.0)), 1);
        assert_eq!(history.append(command(4.0)), 2);
        assert_eq!(history.current_number(), 2);
        assert_eq!(history.read(1.0).unwrap().unwrap().weapon, 3.0);
        assert_eq!(history.read(2.0).unwrap().unwrap().weapon, 4.0);
        assert_eq!(history.read(0.0).unwrap().unwrap().weapon, 0.0);
    }

    #[test]
    fn read_rejects() {
        let mut history = Q3CommandHistory::new();
        history.append(command(1.0));
        assert_eq!(history.read(0.5), Err("Invalid user command number".to_string()));
        assert_eq!(history.read(2.0), Err("CL_GetUserCmd: 2 >= 1".to_string()));
    }

    #[test]
    fn ring_evicts() {
        let mut history = Q3CommandHistory::new();
        for index in 1..=65 {
            history.append(command(index as f64));
        }
        assert_eq!(history.current_number(), 65);
        assert_eq!(history.read(1.0).unwrap(), None);
        assert_eq!(history.read(65.0).unwrap().unwrap().weapon, 65.0);
        assert_eq!(history.read(2.0).unwrap().unwrap().weapon, 2.0);
    }
}
