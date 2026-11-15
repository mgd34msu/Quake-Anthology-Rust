// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 world adapter entity resolution.
//! Port of `src/content/q3/base/world-adapter.ts`
//! (`Q3WorldAdapter.actor`): entity-number resolution against
//! the shared record table.

/// Q3 reserved entity numbers.
pub const WORLD_ENTITY: i32 = 1022;
pub const MISS_ENTITY: i32 = 1023;

/// Record entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntityRecordEntry {
    pub in_use: bool,
    pub actor_slot: u32,
}

/// `Q3WorldAdapter.actor`: resolve an entity number to an actor
/// (Reserved numbers 1022/1023 and negatives clear).
pub fn actor_at(records: &[EntityRecordEntry], number: i32) -> Option<u32> {
    if number == WORLD_ENTITY || number == MISS_ENTITY || number < 0 {
        return None;
    }
    let entity = records.get(number as usize)?;
    if entity.in_use {
        Some(entity.actor_slot)
    } else {
        None
    }
}

/// Trace hit entity number: world on miss, the record slot when
/// the hit actor has a Q3 projection.
pub fn hit_entity_number(records: &[EntityRecordEntry], actor_slot: Option<u32>) -> i32 {
    match actor_slot {
        None => MISS_ENTITY,
        Some(actor) => records
            .iter()
            .position(|entry| entry.in_use && entry.actor_slot == actor)
            .map(|slot| slot as i32)
            .unwrap_or(WORLD_ENTITY),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entity_resolution() {
        let records = vec![
            EntityRecordEntry { in_use: true, actor_slot: 7 },
            EntityRecordEntry { in_use: false, actor_slot: 8 },
        ];
        assert_eq!(actor_at(&records, 0), Some(7));
        assert_eq!(actor_at(&records, 1), None);
        assert_eq!(actor_at(&records, 1022), None);
        assert_eq!(actor_at(&records, -1), None);
        assert_eq!(hit_entity_number(&records, None), MISS_ENTITY);
        assert_eq!(hit_entity_number(&records, Some(7)), 0);
        assert_eq!(hit_entity_number(&records, Some(99)), WORLD_ENTITY);
    }
}
