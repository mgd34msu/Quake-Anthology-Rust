// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 client input profiles.
//! Port of `q3InputProfile` from `src/content/q3/input-profile.ts`.
//! The TS file lives in content but keys off the guest grapple
//! digests, so this port sits in guest next to them (a content→guest
//! dependency would cycle through persistence).

use crate::qvm_grapple_profile::{LRCTF_GRAPPLE_DIGEST, THREEWAVE_GRAPPLE_DIGEST};
use quake_contracts::mods::ModuleIdentity;

/// Q3 movement mode values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Q3MovementModes {
    pub normal: i64,
    pub noclip: i64,
    pub freeze: i64,
}

/// QVM callback entries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Q3InputEntries {
    pub client_think: i64,
    pub run_client: i64,
    pub client_spawn: i64,
    pub move_entry: i64,
    pub slice: i64,
}

/// `QvmInputDefinition` (module identity carried through).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Q3InputDefinition {
    pub module: ModuleIdentity,
    pub entity_stride: i64,
    pub client_stride: i64,
    pub client_pointer: i64,
    pub intermission: [i64; 2],
    pub movement_modes: Q3MovementModes,
    pub entries: Q3InputEntries,
}

/// `q3InputProfile`: original qagame bytecode pointers by module digest.
pub fn q3_input_profile(module: &ModuleIdentity) -> Option<Q3InputDefinition> {
    let (entity_stride, client_stride, intermission, entries) = match module.digest.as_str() {
        LRCTF_GRAPPLE_DIGEST => (
            856,
            872,
            [5, 6],
            Q3InputEntries {
                client_think: 114858,
                run_client: 114917,
                client_spawn: 125027,
                move_entry: 22369,
                slice: 21620,
            },
        ),
        THREEWAVE_GRAPPLE_DIGEST => (
            876,
            944,
            [7, 8],
            Q3InputEntries {
                client_think: 120292,
                run_client: 120383,
                client_spawn: 132015,
                move_entry: 35535,
                slice: 34707,
            },
        ),
        _ => return None,
    };
    Some(Q3InputDefinition {
        module: module.clone(),
        entity_stride,
        client_stride,
        client_pointer: 516,
        intermission,
        movement_modes: Q3MovementModes {
            normal: 0,
            noclip: 1,
            freeze: 4,
        },
        entries,
    })
}

#[cfg(test)]
mod q3_input_profile_tests {
    use super::*;

    fn module(digest: &str) -> ModuleIdentity {
        ModuleIdentity {
            id: "game".to_string(),
            artifact_path: "vm/qagame.qvm".to_string(),
            digest: digest.to_string(),
            revision: "1".to_string(),
        }
    }

    #[test]
    fn profiles() {
        let lrctf = q3_input_profile(&module(LRCTF_GRAPPLE_DIGEST)).unwrap();
        assert_eq!((lrctf.entity_stride, lrctf.client_stride, lrctf.client_pointer), (856, 872, 516));
        assert_eq!(lrctf.intermission, [5, 6]);
        assert_eq!(lrctf.entries.move_entry, 22369);
        let threewave = q3_input_profile(&module(THREEWAVE_GRAPPLE_DIGEST)).unwrap();
        assert_eq!((threewave.entity_stride, threewave.client_stride), (876, 944));
        assert_eq!(threewave.intermission, [7, 8]);
        assert_eq!(threewave.entries.slice, 34707);
        assert_eq!(threewave.movement_modes.freeze, 4);
        assert!(q3_input_profile(&module("sha256:00")).is_none());
    }
}
