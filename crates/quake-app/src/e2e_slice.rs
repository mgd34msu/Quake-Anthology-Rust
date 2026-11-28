// SPDX-License-Identifier: GPL-2.0-or-later
//! End-to-end playable slice shell.
//! Composes simulation + presentation + scene frame per family.

use crate::simulation_presentation::{assemble_player_ui, assemble_presentation};
use crate::simulation_runtime::{
    create_simulation, SimulationOptions, SourceRuntime, SourceRuntimeKind,
};

use quake_contracts::math::Vec3;

/// One-family slice result.
#[derive(Clone, Debug, PartialEq)]
pub struct SliceResult {
    pub family: String,
    pub map: String,
    pub frames: u64,
}

/// Run one family slice: build, tick one frame, assemble rows.
pub fn run_slice(family: &str, map: &str, product: &str) -> Result<SliceResult, String> {
    let (kind, edition) = match family {
        "q1" => (SourceRuntimeKind::Q1, "classic"),
        "q2" => (SourceRuntimeKind::Q2, "classic"),
        "q3" => (SourceRuntimeKind::Q3, "classic"),
        _ => return Err(format!("Unknown slice family: {family}")),
    };
    if map.is_empty() {
        return Err("Slice map is required".to_string());
    }
    let options = SimulationOptions {
        recipe: product.to_string(),
        map: map.to_string(),
        mode: "singleplayer".to_string(),
        skill: 1,
        seed: 1,
        max_clients: 1,
        dedicated: false,
    };
    let runtime = SourceRuntime {
        kind,
        product: product.to_string(),
        edition: edition.to_string(),
    };
    let mut sim = create_simulation(options, runtime)?;
    sim.add_client("local".to_string())?;
    let frames = sim.tick(1)?;
    let _ui = assemble_player_ui(&sim, "shotgun");
    let _row = assemble_presentation(
        family,
        "models/players/sarge.md3",
        0,
        Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
    );
    Ok(SliceResult {
        family: family.to_string(),
        map: map.to_string(),
        frames,
    })
}
