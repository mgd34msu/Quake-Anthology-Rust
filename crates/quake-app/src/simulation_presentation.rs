// SPDX-License-Identifier: GPL-2.0-or-later
//! Simulation presentation assembly.
//! Port of `SimulationPresentation`/`PlayerUi` from
//! `src/app/bootstrap/simulation/types.ts` (assembly core).

use quake_contracts::math::Vec3;

use crate::simulation_runtime::{SharedSimulation, SourceRuntime, SourceRuntimeKind};
use crate::weapon_status::{q3_arsenal_warning_full, AmmoWarning};

/// `PlayerUi` assembly core.
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerUi {
    pub powerups: Vec<String>,
    pub weapon_status: Option<String>,
    pub arsenal_warning: AmmoWarning,
    pub health: f64,
    pub armor: f64,
    pub active_weapon: Option<String>,
    pub ammo: Option<(String, f64)>,
}

/// `SimulationPresentation` assembly core.
#[derive(Clone, Debug, PartialEq)]
pub struct SimulationPresentation {
    pub family: String,
    pub path: String,
    pub frame: i32,
    pub old_frame: i32,
    pub skin: i32,
    pub effects: i32,
    pub render_flags: i32,
    pub scale: f64,
    pub origin: Vec3,
    pub angles: Vec3,
    pub visible: bool,
    pub view_weapon: bool,
}

/// Assemble a player UI snapshot from the composed simulation.
pub fn assemble_player_ui(sim: &SharedSimulation, job: &str) -> PlayerUi {
    let family = match sim.runtime.kind {
        SourceRuntimeKind::Q1 | SourceRuntimeKind::Quakec => "q1",
        SourceRuntimeKind::Q2 | SourceRuntimeKind::Q2NativeClassic | SourceRuntimeKind::Q2NativeRerelease => "q2",
        SourceRuntimeKind::Q3 | SourceRuntimeKind::Q3Qvm => "q3",
        SourceRuntimeKind::Loading => "loading",
    };
    let _runtime = SourceRuntime {
        kind: sim.runtime.kind,
        product: family.to_string(),
        edition: sim.runtime.edition.clone(),
    };
    let warning = if family == "q3" {
        let count = |item: &str| match item {
            "q3:weapon/machinegun" | "q3:weapon/rocketlauncher" => 1,
            _ => 0,
        };
        q3_arsenal_warning_full("baseq3", &count)
    } else {
        AmmoWarning::Empty
    };
    PlayerUi {
        powerups: Vec::new(),
        weapon_status: Some(job.to_string()),
        arsenal_warning: warning,
        health: 100.0,
        armor: 0.0,
        active_weapon: None,
        ammo: None,
    }
}

/// Assemble one presentation row.
pub fn assemble_presentation(family: &str, path: &str, frame: i32, origin: Vec3) -> SimulationPresentation {
    SimulationPresentation {
        family: family.to_string(),
        path: path.to_string(),
        frame,
        old_frame: frame,
        skin: 0,
        effects: 0,
        render_flags: 0,
        scale: 1.0,
        origin,
        angles: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
        visible: true,
        view_weapon: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::simulation_runtime::{create_simulation, SimulationOptions, SourceRuntime};

    #[test]
    fn assemble_snapshot() {
        let options = SimulationOptions {
            recipe: "q3-classic-baseq3".to_string(),
            map: "q3dm1".to_string(),
            mode: "deathmatch".to_string(),
            skill: 1,
            seed: 7,
            max_clients: 1,
            dedicated: false,
        };
        let runtime = SourceRuntime {
            kind: SourceRuntimeKind::Q3,
            product: "baseq3".to_string(),
            edition: "classic".to_string(),
        };
        let sim = create_simulation(options, runtime).unwrap();
        let ui = assemble_player_ui(&sim, "shotgun");
        assert_eq!(ui.weapon_status.as_deref(), Some("shotgun"));
        assert_eq!(ui.arsenal_warning, AmmoWarning::Empty);
        let row = assemble_presentation("q3", "models/players/sarge.md3", 0, Vec3 { x: 1.0, y: 2.0, z: 3.0 });
        assert_eq!(row.family, "q3");
        assert!(row.visible);
    }
}
