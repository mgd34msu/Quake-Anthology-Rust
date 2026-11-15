// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 rate window and command replay.
//! Pure core of `Q2RateWindow` and `Q2CommandReplay` in
//! `src/network/q2/client-messages.ts`.

use crate::kex_usercmd::Usercmd;

/// `Q2RateWindow`: ten-frame byte window.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Q2RateWindow {
    sizes: [u32; 10],
    suppressed: u64,
}

impl Q2RateWindow {
    pub fn new() -> Self {
        Self::default()
    }

    /// `drop`: true when the packet is suppressed.
    pub fn drop(&mut self, server_frame: i64, bytes_per_second: i64, loopback: bool) -> bool {
        if loopback {
            return false;
        }
        let total: i64 = self.sizes.iter().map(|size| *size as i64).sum();
        if total <= bytes_per_second {
            return false;
        }
        self.suppressed += 1;
        self.sizes[server_frame.wrapping_rem_euclid(10) as usize] = 0;
        true
    }

    /// `sent`.
    pub fn sent(&mut self, server_frame: i64, bytes: u32) {
        self.sizes[server_frame.wrapping_rem_euclid(10) as usize] = bytes;
    }

    /// `takeSuppressed`.
    pub fn take_suppressed(&mut self) -> u64 {
        let value = self.suppressed;
        self.suppressed = 0;
        value
    }
}

/// `Q2CommandReplay`: duplicate-command expansion for moves
/// and batch moves.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Q2CommandReplay {
    previous: Usercmd,
    last_frame: i64,
}

impl Q2CommandReplay {
    pub fn new() -> Self {
        Self {
            previous: Usercmd::default(),
            last_frame: -1,
        }
    }

    pub fn last_frame(&self) -> i64 {
        self.last_frame
    }

    /// Move replay: expand up to `dropped` prior frames, then
    /// think the three new commands.
    pub fn replay_move(
        &mut self,
        last_frame: i64,
        commands: [Usercmd; 3],
        dropped: i64,
        mut think: impl FnMut(&Usercmd),
    ) -> Result<(), String> {
        if dropped < 0 {
            return Err("Invalid Q2 drop count".to_string());
        }
        self.last_frame = last_frame;
        if dropped < 20 {
            let mut remaining = dropped;
            while remaining > 2 {
                think(&self.previous);
                remaining -= 1;
            }
            if remaining > 1 {
                think(&commands[0]);
            }
            if remaining > 0 {
                think(&commands[1]);
            }
        }
        think(&commands[2]);
        self.previous = commands[2].clone();
        Ok(())
    }

    /// Batch replay: `frames` holds `num_dups + 1` frames.
    pub fn replay_batch(
        &mut self,
        last_frame: i64,
        frames: &[Vec<Usercmd>],
        num_dups: i64,
        dropped: i64,
        mut think: impl FnMut(&Usercmd),
    ) -> Result<(), String> {
        if dropped < 0 {
            return Err("Invalid Q2 drop count".to_string());
        }
        self.last_frame = last_frame;
        let last = frames.last().and_then(|frame| frame.last());
        let Some(last) = last else {
            return Ok(());
        };
        if dropped < 20 {
            let mut remaining = dropped;
            while remaining > num_dups {
                think(&self.previous);
                remaining -= 1;
            }
            while remaining > 0 {
                let index = (num_dups - remaining) as usize;
                let frame = frames
                    .get(index)
                    .ok_or_else(|| "Missing Q2 batch backup".to_string())?;
                for command in frame {
                    think(command);
                }
                remaining -= 1;
            }
        }
        let newest = frames
            .get(num_dups as usize)
            .ok_or_else(|| "Missing Q2 newest command batch".to_string())?;
        for command in newest {
            think(command);
        }
        self.previous = last.clone();
        Ok(())
    }
}

#[cfg(test)]
mod q2_rate_window_tests {
    use super::*;

    fn tagged(tag: i32) -> Usercmd {
        let mut cmd = Usercmd::default();
        cmd.impulse = tag;
        cmd
    }

    #[test]
    fn window() {
        let mut window = Q2RateWindow::new();
        window.sent(0, 1000);
        window.sent(1, 500);
        assert!(!window.drop(2, 100_000, false));
        window.sent(2, 100_000);
        assert!(window.drop(3, 1000, false));
        assert_eq!(window.take_suppressed(), 1);
        assert!(!window.drop(4, 1000, true));
        assert_eq!(window.take_suppressed(), 0);
    }

    #[test]
    fn replay_move() {
        let mut replay = Q2CommandReplay::new();
        let commands = [tagged(1), tagged(2), tagged(3)];
        let mut thought = Vec::new();
        replay
            .replay_move(100, commands.clone(), 0, |cmd| thought.push(cmd.impulse))
            .unwrap();
        assert_eq!(thought, vec![3]);
        let mut thought = Vec::new();
        replay
            .replay_move(101, commands.clone(), 3, |cmd| thought.push(cmd.impulse))
            .unwrap();
        assert_eq!(thought, vec![3, 1, 2, 3]);
        let mut thought = Vec::new();
        replay
            .replay_move(102, commands.clone(), 25, |cmd| thought.push(cmd.impulse))
            .unwrap();
        assert_eq!(thought, vec![3]);
        assert_eq!(replay.last_frame(), 102);
        assert!(replay.replay_move(103, commands, -1, |_| {}).is_err());
    }

    #[test]
    fn replay_batch() {
        let mut replay = Q2CommandReplay::new();
        let frames = vec![vec![tagged(1)], vec![tagged(2)], vec![tagged(3), tagged(4)]];
        let mut thought = Vec::new();
        replay
            .replay_batch(50, &frames, 2, 1, |cmd| thought.push(cmd.impulse))
            .unwrap();
        assert_eq!(thought, vec![2, 3, 4]);
        let mut thought = Vec::new();
        replay
            .replay_batch(51, &frames, 2, 30, |cmd| thought.push(cmd.impulse))
            .unwrap();
        assert_eq!(thought, vec![3, 4]);
        let empty: Vec<Vec<Usercmd>> = vec![vec![]];
        replay
            .replay_batch(52, &empty, 0, 0, |_| {})
            .unwrap();
    }
}
