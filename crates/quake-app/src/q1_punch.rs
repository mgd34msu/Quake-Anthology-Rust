// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 player punch.
//! Port of `src/app/bootstrap/simulation/q1-punch.ts`
//! (`Q1PlayerPunch`): one original-style Q1 punch field per
//! player with local fallback storage. Punch decay delegates to
//! the content crate.

use quake_contracts::math::Vec3;

/// `Q1PlayerPunch` in `src/app/bootstrap/simulation/q1-punch.ts`.
#[derive(Clone, Debug, Default)]
pub struct Q1PlayerPunch {
    local: Vec<((u32, u32), Vec3)>,
}

impl Q1PlayerPunch {
    pub fn new() -> Self {
        Self::default()
    }

    fn find(&self, actor: (u32, u32)) -> Option<&Vec3> {
        self.local.iter().find(|(entry, _)| *entry == actor).map(|(_, value)| value)
    }

    /// `read`.
    pub fn read(&self, actor: (u32, u32)) -> Vec3 {
        self.find(actor).copied().unwrap_or_default()
    }

    /// `write`: f32-rounded values.
    pub fn write(&mut self, actor: (u32, u32), value: Vec3) {
        let rounded = Vec3 {
            x: (value.x as f32) as f32,
            y: (value.y as f32) as f32,
            z: (value.z as f32) as f32,
        };
        if let Some(entry) = self.local.iter_mut().find(|(entry, _)| *entry == actor) {
            entry.1 = rounded;
        } else {
            self.local.push((actor, rounded));
        }
    }

    /// `advance`: decay the punch toward zero over elapsed seconds.
    pub fn advance(&mut self, actor: (u32, u32), elapsed: f64) -> Vec3 {
        let current = self.read(actor);
        if current.x == 0.0 && current.y == 0.0 && current.z == 0.0 {
            return current;
        }
        let decayed = quake_content::q1_vectors::drop_q1_punch(
            [current.x as f64, current.y as f64, current.z as f64],
            elapsed,
        );
        let punch = Vec3 {
            x: decayed[0] as f32,
            y: decayed[1] as f32,
            z: decayed[2] as f32,
        };
        self.write(actor, punch);
        punch
    }

    /// Capture size (saved entries).
    pub fn capture_count(&self) -> usize {
        self.local.len()
    }

    pub fn restore(&mut self, entries: &[((u32, u32), Vec3)]) {
        self.local.clear();
        self.local.extend(entries.iter().cloned());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn player_punch() {
        let mut punch = Q1PlayerPunch::new();
        assert_eq!(punch.read((1, 0)), Vec3::default());
        punch.write((1, 0), Vec3 { x: 1.5, y: 0.0, z: 0.0 });
        assert_eq!(punch.read((1, 0)).x, 1.5);
        assert_eq!(punch.capture_count(), 1);
        let decayed = punch.advance((1, 0), 0.5);
        assert!(decayed.x < 1.5 && decayed.x >= 0.0);
        assert_eq!(punch.advance((9, 0), 1.0), Vec3::default());
        punch.restore(&[]);
        assert_eq!(punch.capture_count(), 0);
    }
}
