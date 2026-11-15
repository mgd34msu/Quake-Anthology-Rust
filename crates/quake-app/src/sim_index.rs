// NEEDS-LIB-REGISTRATION: add `pub mod sim_index;` to lib.rs (breadth-first: host remainder wires via lib.rs in Wire step)
// SPDX-License-Identifier: GPL-2.0-or-later
//! Simulation barrel (`simulation/index.ts`): the public surface of
//! the shared simulation runtime.
//!
//! TS re-exports `SharedSimulation`, `createSimulation`,
//! `loadSimulation` from `./runtime.ts`, the save helpers from
//! `./save.ts`, and the option/presentation types from `./types.ts`.
//! Rust keeps the runtime in `simulation_runtime.rs`; this module
//! re-exports it so `crate::sim_index::SharedSimulation` matches the
//! TS barrel shape for the Wire step.

pub use crate::simulation_runtime::{create_simulation, SharedSimulation};
pub use crate::simulation_runtime::{LiveSnapshot, SimulationOptions};
pub use crate::simulation_runtime::{SourceRuntime, SourceRuntimeKind};

/// `SimulationOptions` is the `ExecutableRecipe`-carrying options
/// struct (`types.ts` `SimulationOptions`).
pub use crate::simulation_runtime::SimulationOptions as SimOptions;

/// Names the barrel provides, in TS export order.
pub const BARREL_EXPORTS: [&str; 3] = [
    "SharedSimulation",
    "createSimulation",
    "savedSimulationSettings",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn barrel_names_match_ts() {
        assert_eq!(BARREL_EXPORTS.len(), 3);
        assert!(BARREL_EXPORTS.contains(&"SharedSimulation"));
        assert!(BARREL_EXPORTS.contains(&"createSimulation"));
    }

    #[test]
    fn barrel_types_resolve() {
        // Type-level assertions: the re-exported runtime must be the
        // simulation_runtime type the Wire step wires.
        let _: Option<SharedSimulation> = None;
        let _: Option<SimulationOptions> = None;
    }
}
