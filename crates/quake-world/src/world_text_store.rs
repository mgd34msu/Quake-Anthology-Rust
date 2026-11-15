// SPDX-License-Identifier: GPL-2.0-or-later
//! World text store.
//! Port of `src/text/world.ts` (`WorldTextStore`): one server world owns
//! timed text entries; presentation seats read snapshots.
//!
//! The contract `WorldTextInput` carries no content id, so the store
//! keeps the input itself.

use quake_contracts::session::{WorldTextInput, WorldTextOrientation};

#[derive(Clone, Debug)]
enum Lifetime {
    Seconds { expires: f64 },
    Frame { first_frame: Option<u64> },
}

#[derive(Clone, Debug)]
struct TimedText {
    text: WorldTextInput,
    lifetime: Lifetime,
}

/// `WorldTextStore` in `src/text/world.ts`.
#[derive(Clone, Debug, Default)]
pub struct WorldTextStore {
    entries: Vec<TimedText>,
}

impl WorldTextStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn submit(&mut self, text: WorldTextInput, now_seconds: f64, lifetime_seconds: f64) -> Result<(), String> {
        let origin_finite = text.origin.x.is_finite() && text.origin.y.is_finite() && text.origin.z.is_finite();
        let color_finite = text.color.x.is_finite()
            && text.color.y.is_finite()
            && text.color.z.is_finite()
            && text.color.w.is_finite();
        let cull_finite = text.distance_cull_factor.map_or(true, f64::is_finite);
        let orientation_finite = match &text.orientation {
            WorldTextOrientation::Billboard => true,
            WorldTextOrientation::Fixed { angles } => {
                angles.x.is_finite() && angles.y.is_finite() && angles.z.is_finite()
            }
        };
        if !now_seconds.is_finite()
            || !lifetime_seconds.is_finite()
            || !text.cell_size.is_finite()
            || !origin_finite
            || !color_finite
            || !cull_finite
            || !orientation_finite
            || lifetime_seconds < 0.0
            || text.cell_size <= 0.0
        {
            return Err("Invalid world text geometry or lifetime".to_string());
        }
        self.prune(now_seconds);
        let lifetime = if lifetime_seconds == 0.0 {
            Lifetime::Frame { first_frame: None }
        } else {
            Lifetime::Seconds { expires: now_seconds + lifetime_seconds }
        };
        self.entries.push(TimedText { text, lifetime });
        Ok(())
    }

    pub fn snapshot(&mut self, now_seconds: f64, frame: u64) -> Vec<WorldTextInput> {
        self.prune(now_seconds);
        self.entries
            .retain(|entry| match &entry.lifetime {
                Lifetime::Seconds { .. } => true,
                Lifetime::Frame { first_frame } => first_frame.map_or(true, |first| first == frame),
            });
        for entry in &mut self.entries {
            if let Lifetime::Frame { first_frame } = &mut entry.lifetime {
                if first_frame.is_none() {
                    *first_frame = Some(frame);
                }
            }
        }
        self.entries.iter().map(|entry| entry.text.clone()).collect()
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    fn prune(&mut self, now_seconds: f64) {
        self.entries.retain(|entry| match &entry.lifetime {
            Lifetime::Frame { .. } => true,
            Lifetime::Seconds { expires } => *expires > now_seconds,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::math::{Vec3, Vec4};

    fn text(cell_size: f64) -> WorldTextInput {
        WorldTextInput {
            text: "hi".to_string(),
            origin: Vec3 { x: 1.0, y: 2.0, z: 3.0 },
            color: Vec4 { x: 1.0, y: 1.0, z: 1.0, w: 1.0 },
            cell_size,
            distance_cull_factor: None,
            orientation: WorldTextOrientation::Billboard,
            depth_test: true,
            font: "classic".to_string(),
        }
    }

    #[test]
    fn world_text_store() {
        let mut store = WorldTextStore::new();
        assert!(store.submit(text(1.0), 10.0, -1.0).is_err());
        assert!(store.submit(text(0.0), 10.0, 1.0).is_err());
        let mut bad = text(1.0);
        bad.origin.x = f32::INFINITY;
        assert!(store.submit(bad, 10.0, 1.0).is_err());
        store.submit(text(1.0), 10.0, 5.0).unwrap();
        store.submit(text(1.0), 10.0, 0.0).unwrap();
        assert_eq!(store.snapshot(12.0, 7).len(), 2);
        // Frame entry shows only on its stamped frame.
        assert_eq!(store.snapshot(12.0, 9).len(), 1);
        // Seconds entry expires at 15.
        assert_eq!(store.snapshot(15.0, 9).len(), 0);
        store.submit(text(1.0), 20.0, 5.0).unwrap();
        store.clear();
        assert_eq!(store.snapshot(20.0, 9).len(), 0);
    }
}
