// SPDX-License-Identifier: GPL-2.0-or-later
//! Simulation misc shells (bots, monsters, prediction, console).
//! Port of `bot-prediction.ts`, `monster-navigation.ts`,
//! `prediction.ts`, and console `q2-commands.ts`/`q3-commands.ts`
//! (dispatch subsets). All fail closed until hosts are wired.

use crate::simulation_runtime::{SourceRuntime, SourceRuntimeKind};

/// Prediction family.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PredictionFamily {
    Q1,
    Q2,
    Q3,
    QuakeWorld,
}

/// `predict_movement_command` family routing.
pub fn prediction_family(runtime: &SourceRuntime) -> Result<PredictionFamily, String> {
    match runtime.kind {
        SourceRuntimeKind::Q1 | SourceRuntimeKind::Quakec => Ok(PredictionFamily::Q1),
        SourceRuntimeKind::Q2 | SourceRuntimeKind::Q2NativeClassic | SourceRuntimeKind::Q2NativeRerelease => {
            Ok(PredictionFamily::Q2)
        }
        SourceRuntimeKind::Q3 | SourceRuntimeKind::Q3Qvm => Ok(PredictionFamily::Q3),
        SourceRuntimeKind::Loading => Err("Simulation is loading".to_string()),
    }
}

/// Bot objective step; fails closed until the director host is wired.
pub fn bot_objective_step() -> Result<(), String> {
    Err("Bot director is not wired".to_string())
}

/// Monster navigation plan; fails closed until the nav graph is wired.
pub fn monster_nav_plan() -> Result<(), String> {
    Err("Monster navigation is not wired".to_string())
}

/// Console command dispatch for Q2/Q3 families.
pub fn console_dispatch(family: &str, command: &str) -> Result<(), String> {
    if !["q2", "q3"].contains(&family) {
        return Err(format!("Unknown console family: {family}"));
    }
    if command.is_empty() {
        return Err("Console command is required".to_string());
    }
    Err(format!("Console command is not wired: {command}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn runtime(kind: SourceRuntimeKind) -> SourceRuntime {
        SourceRuntime {
            kind,
            product: "x".to_string(),
            edition: "classic".to_string(),
        }
    }

    #[test]
    fn families_and_gates() {
        assert_eq!(
            prediction_family(&runtime(SourceRuntimeKind::Q3)),
            Ok(PredictionFamily::Q3)
        );
        assert!(prediction_family(&runtime(SourceRuntimeKind::Loading)).is_err());
        assert!(bot_objective_step().is_err());
        assert!(monster_nav_plan().is_err());
        assert!(console_dispatch("q2", "impulse 1").is_err());
        assert!(console_dispatch("qx", "impulse 1").is_err());
    }
}
