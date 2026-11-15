// SPDX-License-Identifier: GPL-2.0-or-later
//! QC movement host.
//! Port of `createQcMovementBindings` field subset from
//! `src/compat/qc/movement-host.ts`.

/// Ground classification.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ground {
    None,
    World,
    Actor,
}

/// Classify ground from flags and reference.
pub fn classify_ground(flags: i32, ground_reference: i32) -> Ground {
    if flags & 512 == 0 {
        Ground::None
    } else if ground_reference == 0 {
        Ground::World
    } else {
        Ground::Actor
    }
}

/// Source slot for a live actor (provider-matched).
pub fn source_slot(is_live: bool, slot: Option<u32>, provider_matches: bool) -> Option<u32> {
    if is_live && provider_matches {
        slot
    } else {
        None
    }
}

/// Movement field presence gate.
pub fn field_valid(defined: bool, name: &str) -> Result<(), String> {
    if defined {
        Ok(())
    } else {
        Err(format!("missing entity field {name}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ground_and_slots() {
        assert_eq!(classify_ground(0, 5), Ground::None);
        assert_eq!(classify_ground(512, 0), Ground::World);
        assert_eq!(classify_ground(512, 7), Ground::Actor);
        assert_eq!(source_slot(true, Some(3), true), Some(3));
        assert_eq!(source_slot(false, Some(3), true), None);
        assert_eq!(source_slot(true, Some(3), false), None);
        assert!(field_valid(false, "flags").is_err());
        assert!(field_valid(true, "flags").is_ok());
    }
}
