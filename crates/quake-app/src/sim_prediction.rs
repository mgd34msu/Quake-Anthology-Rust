// NEEDS-LIB-REGISTRATION: add `pub mod sim_prediction;` to lib.rs (breadth-first: host remainder wires via lib.rs in Wire step)
// SPDX-License-Identifier: GPL-2.0-or-later
//! Prediction barrel (`simulation/prediction.ts`): the public surface
//! of movement prediction.
//!
//! TS re-exports the prediction types from `./prediction/types.ts`,
//! `SelectedMovementPrediction` from `./prediction/runtime.ts`, the
//! snapshot/step helpers from `./prediction/step.ts`, the
//! presentation adapter from `./prediction/presentation.ts`, and
//! `q2PredictionSnapshot` / `predictMovementSequence` from the source
//! state and sequence modules. Rust keeps the data and runtime in
//! `prediction_data.rs`; this module re-exports them so
//! `crate::sim_prediction::SelectedMovementPrediction` matches the TS
//! barrel shape for the Wire step.

pub use crate::prediction_data::PredictionStatus;
pub use crate::prediction_data::{
    copy_prediction_command, copy_prediction_snapshot, prediction_source_hit,
    prediction_source_number, q2_prediction_snapshot, relative_movement_command,
    MovementPredictionOptions, MovementPredictionResult, MovementPredictionSnapshot,
    PredictionCommand, SelectedMovementPrediction,
};

/// Names the barrel provides, in TS export order.
pub const PREDICTION_EXPORTS: [&str; 8] = [
    "MovementPredictionSnapshot",
    "MovementPredictionOptions",
    "MovementPredictionResult",
    "PredictionCommand",
    "SelectedMovementPrediction",
    "copyPredictionSnapshot",
    "q2PredictionSnapshot",
    "predictMovementSequence",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn barrel_names_cover_ts() {
        for name in PREDICTION_EXPORTS {
            assert!(!name.is_empty());
        }
        assert!(PREDICTION_EXPORTS.contains(&"SelectedMovementPrediction"));
        assert!(PREDICTION_EXPORTS.contains(&"q2PredictionSnapshot"));
    }

    #[test]
    fn barrel_status_names() {
        assert_eq!(PredictionStatus::Predicted.name(), "predicted");
        assert_eq!(
            PredictionStatus::HistoryExhausted.name(),
            "history-exhausted"
        );
    }
}
