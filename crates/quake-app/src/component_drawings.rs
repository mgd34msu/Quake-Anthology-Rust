// SPDX-License-Identifier: GPL-2.0-or-later
//! Component drawings.
//! Port of `src/app/bootstrap/component-drawings.ts`
//! (`ComponentDrawings`): owner-keyed debug drawing stores.

/// Owner drawing state.
#[derive(Clone, Debug, Default)]
pub struct DrawingOwner {
    pub provider: String,
    pub generation: i64,
    pub sequence: i64,
    pub retired: bool,
}

/// `ComponentDrawings` owner tracking.
#[derive(Clone, Debug, Default)]
pub struct ComponentDrawings {
    owners: Vec<DrawingOwner>,
}

impl ComponentDrawings {
    pub fn new() -> Self {
        Self::default()
    }

    /// `receive`: newer generations replace the owner state;
    /// older generations are skipped.
    pub fn admit(&mut self, provider: &str, generation: i64, sequence: i64) -> bool {
        if let Some(state) = self
            .owners
            .iter_mut()
            .find(|entry| entry.provider == provider)
        {
            if state.generation > generation {
                return false;
            }
            if state.generation < generation {
                state.generation = generation;
                state.sequence = -1;
                state.retired = false;
            }
            if sequence <= state.sequence {
                return false;
            }
            state.sequence = sequence;
            return true;
        }
        self.owners.push(DrawingOwner {
            provider: provider.to_string(),
            generation,
            sequence,
            retired: false,
        });
        true
    }

    pub fn retire(&mut self, provider: &str) {
        if let Some(state) = self.owners.iter_mut().find(|entry| entry.provider == provider) {
            state.retired = true;
        }
    }

    pub fn active_count(&self) -> usize {
        self.owners.iter().filter(|entry| !entry.retired).count()
    }

    pub fn clear(&mut self) {
        self.owners.clear();
    }

    /// `drawGraphs` gate: settings debug/time/net must be off.
    pub fn graphs_enabled(debuggraph: i32, timegraph: i32, netgraph: i32) -> bool {
        debuggraph != 0 || timegraph != 0 || netgraph != 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn component_drawings() {
        let mut drawings = ComponentDrawings::new();
        assert!(drawings.admit("q2", 1, 5));
        assert!(!drawings.admit("q2", 1, 4));
        assert!(!drawings.admit("q2", 0, 9));
        drawings.retire("q2");
        assert_eq!(drawings.active_count(), 0);
        assert!(ComponentDrawings::graphs_enabled(1, 0, 0));
        assert!(!ComponentDrawings::graphs_enabled(0, 0, 0));
    }
}
