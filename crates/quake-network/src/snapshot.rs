// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 snapshot entity subset.
//! Port of `src/network/q3/server-message.ts` snapshot validation.

use crate::opcodes::Q3_ENTITY_SENTINEL;

pub const MAX_SNAPSHOT_ENTITIES: usize = Q3_ENTITY_SENTINEL;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnapshotEntity {
    pub number: u32,
    pub delta_bits: u32,
}

/// Snapshot entities must have sorted unique numbers below 1023.
pub fn validate_snapshot_entities(entities: &[SnapshotEntity]) -> Result<(), String> {
    if entities.len() > MAX_SNAPSHOT_ENTITIES {
        return Err(format!("Too many snapshot entities"));
    }
    let mut previous: i64 = -1;
    for entity in entities {
        if (entity.number as i64) <= previous || entity.number as usize >= MAX_SNAPSHOT_ENTITIES {
            return Err("Snapshot entities must have sorted unique numbers below 1023".to_string());
        }
        previous = entity.number as i64;
    }
    Ok(())
}

pub fn encode_snapshot_entities(entities: &[SnapshotEntity]) -> Result<Vec<u8>, String> {
    validate_snapshot_entities(entities)?;
    let mut bytes = Vec::new();
    for entity in entities {
        bytes.extend_from_slice(&entity.number.to_le_bytes());
        bytes.extend_from_slice(&entity.delta_bits.to_le_bytes());
    }
    Ok(bytes)
}

pub fn decode_snapshot_entities(bytes: &[u8]) -> Result<Vec<SnapshotEntity>, String> {
    if bytes.len() % 8 != 0 {
        return Err("Snapshot entity stream truncated".to_string());
    }
    let mut entities = Vec::new();
    for chunk in bytes.chunks_exact(8) {
        entities.push(SnapshotEntity {
            number: u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]),
            delta_bits: u32::from_le_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]),
        });
    }
    validate_snapshot_entities(&entities)?;
    Ok(entities)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entity(number: u32) -> SnapshotEntity {
        SnapshotEntity {
            number,
            delta_bits: 0,
        }
    }

    #[test]
    fn accepts_sorted_unique() {
        assert!(validate_snapshot_entities(&[entity(1), entity(2), entity(1022)]).is_ok());
        assert!(validate_snapshot_entities(&[entity(2), entity(1)]).is_err());
        assert!(validate_snapshot_entities(&[entity(1023)]).is_err());
    }

    #[test]
    fn round_trips() {
        let entities = vec![entity(5), entity(10)];
        let encoded = encode_snapshot_entities(&entities).unwrap();
        assert_eq!(decode_snapshot_entities(&encoded).unwrap(), entities);
    }
}
