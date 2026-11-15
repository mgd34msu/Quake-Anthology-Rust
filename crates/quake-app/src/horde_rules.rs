// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 horde wave rules.
//! Port of the wave model in
//! `src/app/bootstrap/simulation/foreign-horde-rules.ts`
//! (`HordeRules`): bot wave targets, intermissions, and the
//! admission cadence. Bot transport stays host-bound.

/// `HordeRules` wave state.
#[derive(Clone, Debug, Default)]
pub struct HordeRules {
    pub wave: usize,
    pub pending_wave: usize,
    pub fragged: Vec<(u32, u32)>,
    pub next_wave_at: f64,
    pub admission_at: f64,
    pub admission_players: i32,
}

impl HordeRules {
    pub fn new() -> Self {
        Self {
            wave: 0,
            pending_wave: 1,
            fragged: Vec::new(),
            next_wave_at: 0.0,
            admission_at: f64::NEG_INFINITY,
            admission_players: -1,
        }
    }

    /// Wave bot target: `min(1 + wave, 8, max(1, max_clients - humans))`.
    pub fn wave_target(wave: usize, max_clients: i32, humans: i32) -> i32 {
        (1 + wave as i32).min(8).max(1).min(max_clients - humans).max(1)
    }

    /// Whether bot admission must wait for the player count.
    pub fn admission_wait(&self, player_count: i32, now: f64) -> bool {
        player_count == self.admission_players && now - self.admission_at < 1.0
    }

    /// Record a successful admission request.
    pub fn note_admission(&mut self, player_count: i32, now: f64) {
        self.admission_at = now;
        self.admission_players = player_count;
    }

    /// Wave cleared: retire survivors and schedule the next wave.
    pub fn clear_wave(&mut self, now: f64) {
        self.fragged.clear();
        self.pending_wave = if self.wave >= 15 { 1 } else { self.wave + 1 };
        self.wave = 0;
        self.next_wave_at = now + 5.0;
    }

    /// Intermission elapsed.
    pub fn intermission_elapsed(&self, now: f64) -> bool {
        now >= self.next_wave_at
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn horde_waves() {
        assert_eq!(HordeRules::wave_target(1, 8, 1), 2);
        assert_eq!(HordeRules::wave_target(8, 4, 1), 3);
        assert_eq!(HordeRules::wave_target(1, 2, 2), 1);
        let mut horde = HordeRules::new();
        assert_eq!(horde.pending_wave, 1);
        assert!(horde.admission_wait(-1, 0.0) == false);
        horde.note_admission(-1, 5.0);
        assert!(horde.admission_wait(-1, 5.5));
        assert!(!horde.admission_wait(-1, 6.0));
        horde.wave = 3;
        horde.clear_wave(10.0);
        assert_eq!(horde.wave, 0);
        assert_eq!(horde.pending_wave, 4);
        assert!(horde.intermission_elapsed(15.0));
        assert_eq!(horde.next_wave_at, 15.0);
    }
}
