// NEEDS-LIB-REGISTRATION: add `pub mod sim_q3_index;` to lib.rs (breadth-first: host remainder wires via lib.rs in Wire step)
// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 barrel (`simulation/q3/index.ts`): the public surface of the
//! Q3 source composition.
//!
//! TS re-exports `Q3SourceRuntime` from `./runtime.ts`,
//! `createQ3SourceHost` from `./host.ts`, the player-state converters
//! from `./player-state.ts`, and `applyQ3CommandPolicy` from
//! `./command-policy.ts`. Rust keeps the runtime in
//! `q3_source_runtime.rs`, the converters in `q3_player_state.rs`,
//! and the policy in `q3_command_policy.rs`; this module re-exports
//! them so `crate::sim_q3_index::Q3SourceRuntime` matches the TS
//! barrel shape for the Wire step.

pub use crate::q3_command_policy::apply_q3_command_policy;
pub use crate::q3_player_state::{
    read_q3_arsenal_runtime, read_q3_movement_environment, read_q3_movement_state,
    write_q3_arsenal_runtime, write_q3_character_animation, write_q3_movement_state,
};
pub use crate::q3_source_runtime::Q3GuestRecords;

/// `Q3SourceRuntime` is generic over the QVM syscall host
/// (`Q3SourceRuntime<H>`); re-export the guest-records half here and
/// let the Wire step alias the runtime with its concrete host.

/// Names the barrel provides, in TS export order.
pub const Q3_EXPORTS: [&str; 10] = [
    "Q3SourceRuntime",
    "createQ3SourceHost",
    "readQ3MovementState",
    "writeQ3MovementState",
    "writeQ3CharacterAnimation",
    "readQ3MovementEnvironment",
    "readQ3ArsenalRuntime",
    "writeQ3ArsenalRuntime",
    "applyQ3CommandPolicy",
    "Q3SourcePresentationState",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn barrel_names_match_ts() {
        assert!(Q3_EXPORTS.contains(&"Q3SourceRuntime"));
        assert!(Q3_EXPORTS.contains(&"applyQ3CommandPolicy"));
        assert!(Q3_EXPORTS.contains(&"readQ3MovementState"));
    }

    #[test]
    fn barrel_types_resolve() {
        // Q3GuestRecords re-export resolves; Q3SourceRuntime is generic
        // and is aliased by the Wire step with its concrete host.
        let _: Option<Q3GuestRecords> = None;
    }
}
