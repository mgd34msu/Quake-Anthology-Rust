// SPDX-License-Identifier: GPL-2.0-or-later
//! Full delta codecs.
//! Port of Q1 delta reader + Q2 frame deltas (field bits).

use crate::delta::{decode_q1_entity, encode_q1_entity, Q1EntityDelta};

#[derive(Debug, Clone, PartialEq)]
pub struct DeltaHit {
    pub entity: Q1EntityDelta,
    pub changed: bool,
}

/// Decodes one Q1 entity update, reporting whether it changed from `previous`.
pub fn decode_delta_entity(
    bytes: &[u8],
    previous: Option<&Q1EntityDelta>,
) -> Result<DeltaHit, String> {
    let entity = decode_q1_entity(bytes)?;
    let changed = match previous {
        None => true,
        Some(old) => {
            old.number != entity.number || old.bits != entity.bits || old.origin != entity.origin
        }
    };
    Ok(DeltaHit { entity, changed })
}

/// Encodes the next entity when changed, otherwise an empty acknowledgment.
pub fn encode_delta_entity(
    previous: Option<&Q1EntityDelta>,
    next: &Q1EntityDelta,
) -> Option<Vec<u8>> {
    let hit = decode_delta_entity(&encode_q1_entity(next), previous).ok()?;
    if hit.changed {
        Some(encode_q1_entity(next))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_change() {
        let previous = Q1EntityDelta {
            number: 1,
            bits: 0,
            origin: [0.0, 0.0, 0.0],
        };
        let next = Q1EntityDelta {
            number: 1,
            bits: 1,
            origin: [1.0, 0.0, 0.0],
        };
        let encoded = encode_q1_entity(&next);
        let hit = decode_delta_entity(&encoded, Some(&previous)).unwrap();
        assert!(hit.changed);
        assert!(encode_delta_entity(Some(&next), &next).is_none());
    }
}
