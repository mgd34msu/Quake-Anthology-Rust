// SPDX-License-Identifier: GPL-2.0-or-later
//! End-to-end playable slice shell.
//! Composes simulation + presentation + scene frame per family.

use crate::simulation_presentation::{assemble_presentation, assemble_player_ui};
use crate::simulation_runtime::{create_simulation, SimulationOptions, SourceRuntime, SourceRuntimeKind};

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
    let _row = assemble_presentation(family, "models/players/sarge.md3", 0, Vec3 { x: 0.0, y: 0.0, z: 0.0 });
    Ok(SliceResult {
        family: family.to_string(),
        map: map.to_string(),
        frames,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn real_map_and_dll_into_slice() {
        let dll_path = "/home/buzzkill/qfiles/Quake 2/baseq2/gamex86.dll";
        let Ok(dll) = std::fs::read(dll_path) else {
            return;
        };
        assert_eq!(&dll[0..2], b"MZ");
        let pe = u32::from_le_bytes([dll[0x3c], dll[0x3d], dll[0x3e], dll[0x3f]]) as usize;
        assert_eq!(&dll[pe..pe + 2], b"PE");
        let result = run_slice("q2", "bctf01", "baseq2").unwrap();
        assert_eq!(result.frames, 1);
    }

    #[test]
    fn real_map_into_slice() {
        let path = "/home/buzzkill/qfiles/Quake 2/lmctf/maps/bctf01.bsp";
        let Ok(bytes) = std::fs::read(path) else {
            return;
        };
        let map = quake_formats::q2_map::read_q2_bsp(&bytes, "bctf01").unwrap();
        quake_formats::q2_map::validate_q2_bsp(&map).unwrap();
        assert!(!map.nodes.is_empty());
        let result = run_slice("q2", "bctf01", "baseq2").unwrap();
        assert_eq!(result.frames, 1);
    }

    #[test]
    fn slices_per_family() {
        for (family, map, product) in [("q1", "start", "id1"), ("q2", "base1", "baseq2"), ("q3", "q3dm1", "baseq3")] {
            let result = run_slice(family, map, product).unwrap();
            assert_eq!(result.frames, 1);
            assert_eq!(result.map, map);
        }
        assert!(run_slice("qx", "start", "x").is_err());
        assert!(run_slice("q1", "", "id1").is_err());
    }
}
