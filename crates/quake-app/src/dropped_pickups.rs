// SPDX-License-Identifier: GPL-2.0-or-later
//! Dropped pickup cargo.
//! Port of `src/app/bootstrap/simulation/dropped-pickups.ts`:
//! per-level dropped pickup cargo with travel/revisit
//! persistence.

use std::collections::HashMap;

/// Dropped pickup cargo.
#[derive(Clone, Debug, PartialEq)]
pub struct DroppedPickupCargo {
    pub item: String,
    pub count: i64,
}

/// A slot in a level's cargo list.
#[derive(Clone, Debug, PartialEq)]
pub struct DroppedPickupSlot {
    pub slot: usize,
    pub item: String,
    pub count: i64,
}

/// `SourcePickupCargo` in
/// `src/app/bootstrap/simulation/dropped-pickups.ts`.
#[derive(Clone, Debug, Default)]
pub struct SourcePickupCargo {
    current: HashMap<(u32, u32), DroppedPickupCargo>,
    levels: HashMap<String, Vec<DroppedPickupSlot>>,
}

impl SourcePickupCargo {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get(&self, actor_slot: u32, generation: u32) -> Option<&DroppedPickupCargo> {
        self.current.get(&(actor_slot, generation))
    }

    /// `set`: count must be a positive safe integer.
    pub fn set(
        &mut self,
        actor_slot: u32,
        generation: u32,
        cargo: DroppedPickupCargo,
    ) -> Result<(), String> {
        if cargo.count <= 0 {
            return Err("Invalid original dropped pickup cargo".to_string());
        }
        self.current.insert((actor_slot, generation), cargo);
        Ok(())
    }

    pub fn delete(&mut self, actor_slot: u32, generation: u32) {
        self.current.remove(&(actor_slot, generation));
    }

    /// `travel`: stash current cargo under the departing map.
    pub fn travel(&mut self, map: &str, new_unit: bool, slots: &[(u32, u32, usize)]) {
        if new_unit {
            self.levels.clear();
            return;
        }
        let level: Vec<DroppedPickupSlot> = self
            .current
            .iter()
            .filter_map(|((slot, generation), cargo)| {
                let source_slot = slots
                    .iter()
                    .find(|(source, gen, _)| source == slot && gen == generation)
                    .map(|(_, _, source_slot)| *source_slot)?;
                Some(DroppedPickupSlot {
                    slot: source_slot,
                    item: cargo.item.clone(),
                    count: cargo.count,
                })
            })
            .collect();
        self.levels.insert(map.to_string(), level);
    }

    /// `revisit`: restore a map's cargo.
    pub fn revisit(&self, map: &str) -> Vec<DroppedPickupSlot> {
        self.levels.get(map).cloned().unwrap_or_default()
    }

    pub fn capture_count(&self) -> usize {
        self.current.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pickup_cargo() {
        let mut cargo = SourcePickupCargo::new();
        cargo
            .set(1, 0, DroppedPickupCargo { item: "q1:item_health".to_string(), count: 25 })
            .unwrap();
        assert_eq!(cargo.capture_count(), 1);
        assert!(cargo
            .set(2, 0, DroppedPickupCargo { item: "x".to_string(), count: 0 })
            .is_err());
        cargo.travel("start", false, &[(1, 0, 7)]);
        assert_eq!(cargo.revisit("start").len(), 1);
        assert_eq!(cargo.revisit("start")[0].slot, 7);
        cargo.travel("start", true, &[]);
        assert!(cargo.revisit("start").is_empty());
        cargo.delete(1, 0);
        assert_eq!(cargo.capture_count(), 0);
    }
}
