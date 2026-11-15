// SPDX-License-Identifier: GPL-2.0-or-later
//! World debug lines.
//! Port of `src/debug/world.ts` (`WorldDebugLineStore`): timed
//! debug segments with server-millisecond expiry.

/// Debug segment.
#[derive(Clone, Debug, PartialEq)]
pub struct DebugLine {
    pub start: [f64; 3],
    pub end: [f64; 3],
    pub color: [f64; 4],
}

/// Timed segment.
#[derive(Clone, Debug, PartialEq)]
struct TimedLine {
    line: DebugLine,
    expires: Option<u32>,
    first_frame: Option<u32>,
}

/// `WorldDebugLineStore` in `src/debug/world.ts`.
/// Server milliseconds own expiry; all seats share one
/// presentation-frame snapshot.
#[derive(Clone, Debug)]
pub struct WorldDebugLineStore {
    entries: Vec<TimedLine>,
    capacity: usize,
}

impl WorldDebugLineStore {
    pub fn new(capacity: usize) -> Result<Self, String> {
        if capacity == 0 {
            return Err("Invalid debug line capacity".to_string());
        }
        Ok(Self { entries: Vec::new(), capacity })
    }

    pub fn submit(
        &mut self,
        lines: &[DebugLine],
        now_milliseconds: f64,
        lifetime_milliseconds: i64,
    ) -> Result<(), String> {
        if !now_milliseconds.is_finite()
            || !(0..=0xffff_ffffi64).contains(&lifetime_milliseconds)
        {
            return Err("Invalid debug line lifetime".to_string());
        }
        for line in lines {
            let values = [
                line.start[0],
                line.start[1],
                line.start[2],
                line.end[0],
                line.end[1],
                line.end[2],
                line.color[0],
                line.color[1],
                line.color[2],
                line.color[3],
            ];
            if !values.iter().all(|value| value.is_finite()) {
                return Err("Invalid debug line geometry".to_string());
            }
        }
        let now = now_milliseconds.trunc() as u32;
        let deadline = if lifetime_milliseconds == 0 {
            0
        } else {
            now.wrapping_add(lifetime_milliseconds as u32)
        };
        self.entries
            .retain(|entry| entry.expires.map_or(true, |expires| expires > now));
        for line in lines {
            self.entries.push(TimedLine {
                line: line.clone(),
                expires: if deadline == 0 { None } else { Some(deadline) },
                first_frame: None,
            });
        }
        if self.entries.len() > self.capacity {
            let excess = self.entries.len() - self.capacity;
            self.entries.drain(..excess);
        }
        Ok(())
    }

    /// Snapshot at a server time and presentation frame.
    pub fn snapshot(&mut self, now_milliseconds: f64, frame: u32) -> Result<Vec<DebugLine>, String> {
        if !now_milliseconds.is_finite() {
            return Err("Invalid debug line clock".to_string());
        }
        let now = now_milliseconds.trunc() as u32;
        self.entries.retain(|entry| match entry.expires {
            None => entry.first_frame.map_or(true, |first| first == frame),
            Some(expires) => expires > now,
        });
        for entry in &mut self.entries {
            if entry.expires.is_none() && entry.first_frame.is_none() {
                entry.first_frame = Some(frame);
            }
        }
        Ok(self.entries.iter().map(|entry| entry.line.clone()).collect())
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

impl Default for WorldDebugLineStore {
    fn default() -> Self {
        Self::new(9216).unwrap()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(x: f64) -> DebugLine {
        DebugLine {
            start: [x, 0.0, 0.0],
            end: [x, 1.0, 1.0],
            color: [1.0, 0.0, 0.0, 1.0],
        }
    }

    #[test]
    fn debug_lines() {
        let mut store = WorldDebugLineStore::new(2).unwrap();
        store.submit(&[line(1.0), line(2.0), line(3.0)], 100.0, 0).unwrap();
        assert_eq!(store.len(), 2);
        let snapshot = store.snapshot(100.0, 1).unwrap();
        assert_eq!(snapshot.len(), 2);
        assert_eq!(snapshot[0].start, [2.0, 0.0, 0.0]);
        // Untimed lines survive exactly one frame.
        assert_eq!(store.snapshot(100.0, 2).unwrap().len(), 0);
        store.submit(&[line(1.0)], 100.0, 50).unwrap();
        assert_eq!(store.snapshot(120.0, 2).unwrap().len(), 1);
        assert!(store.snapshot(160.0, 3).unwrap().is_empty());
        assert!(store.submit(&[line(1.0)], 100.0, -1).is_err());
        assert!(store.snapshot(f64::NAN, 0).is_err());
        store.clear();
        assert!(store.is_empty());
    }
}
