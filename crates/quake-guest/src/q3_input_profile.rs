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
