// SPDX-License-Identifier: GPL-2.0-or-later

use super::*;
use crate::vmath::{Vec2f64, Vec3f64, Vec4f64};

fn vertex(position: f64) -> MaterialVertex {
    MaterialVertex {
        position: Vec3f64 {
            x: position,
            y: 0.0,
            z: 0.0,
        },
        tex_coord: Vec2f64 { x: 0.0, y: 0.0 },
        lightmap_coord: Vec2f64 { x: 0.0, y: 0.0 },
        normal: Vec3f64 {
            x: 0.0,
            y: 0.0,
            z: 1.0,
        },
        color: Vec4f64 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
            w: 0.0,
        },
    }
}

#[test]
fn deform_state_snapshot_replace_reset() {
    let geometry = MaterialGeometry {
        vertices: vec![vertex(1.0), vertex(2.0)],
        indices: vec![0, 1, 0],
    };
    let mut state = MaterialDeformState::new(
        geometry.clone(),
        12.5,
        vec!["hi".to_string()],
        Some("m".to_string()),
    );
    assert_eq!(state.snapshot_geometry(), geometry);
    state.replace_geometry(MaterialGeometry::default());
    assert_eq!(state.snapshot_geometry(), MaterialGeometry::default());
    state.replace_geometry(geometry);
    state.reset_geometry();
    assert_eq!(state.snapshot_geometry(), MaterialGeometry::default());
}

#[test]
fn text_quad_requires_four_vertices() {
    let few = MaterialDeformState::new(
        MaterialGeometry {
            vertices: vec![vertex(1.0)],
            indices: vec![],
        },
        0.0,
        vec![],
        None,
    );
    assert_eq!(
        few.text_quad().err().expect("err"),
        "Text deformation requires a four-vertex source quad"
    );
    let four = MaterialDeformState::new(
        MaterialGeometry {
            vertices: vec![vertex(1.0), vertex(2.0), vertex(3.0), vertex(4.0)],
            indices: vec![],
        },
        0.0,
        vec![],
        None,
    );
    let quad = four.text_quad().expect("quad");
    assert_eq!(quad[2].position.x, 3.0);
}

#[test]
fn append_geometry_rebases_indices() {
    let mut state = MaterialDeformState::new(
        MaterialGeometry {
            vertices: vec![vertex(1.0)],
            indices: vec![0],
        },
        0.0,
        vec![],
        None,
    );
    state.append_geometry(MaterialGeometry {
        vertices: vec![vertex(2.0), vertex(3.0)],
        indices: vec![0, 1, 1],
    });
    assert_eq!(state.snapshot_geometry().vertices.len(), 3);
    assert_eq!(state.snapshot_geometry().indices, vec![0, 1, 2, 2]);
}
