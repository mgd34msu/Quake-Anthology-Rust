// SPDX-License-Identifier: GPL-2.0-or-later
//! Material geometry (port of `src/materials/geometry.ts`).
//!
//! Other staged modules carry their own `MaterialVertex`/`MaterialGeometry`
//! copies; this module is the canonical home once the material stack
//! lands and they are reconciled.

use crate::vmath::{Vec2f64, Vec3f64, Vec4f64};

/// `MaterialVertex` in `materials/geometry.ts`.
/// `Q3BspVertex` in `contracts/scene.ts`; TS vectors are f64 here.
#[derive(Clone, Debug, PartialEq)]
pub struct MaterialVertex {
    pub position: Vec3f64,
    pub tex_coord: Vec2f64,
    pub lightmap_coord: Vec2f64,
    pub normal: Vec3f64,
    pub color: Vec4f64,
}

/// `MaterialGeometry` in `materials/geometry.ts`.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct MaterialGeometry {
    pub vertices: Vec<MaterialVertex>,
    pub indices: Vec<i64>,
}

/// `MaterialDeformState` in `materials/geometry.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct MaterialDeformState {
    geometry: MaterialGeometry,
    pub refdef_time: f64,
    pub render_text: Vec<String>,
    pub material: Option<String>,
}

impl MaterialDeformState {
    pub fn new(
        geometry: MaterialGeometry,
        refdef_time: f64,
        render_text: Vec<String>,
        material: Option<String>,
    ) -> MaterialDeformState {
        MaterialDeformState {
            geometry,
            refdef_time,
            render_text,
            material,
        }
    }

    /// `snapshotGeometry` in `materials/geometry.ts`.
    pub fn snapshot_geometry(&self) -> MaterialGeometry {
        self.geometry.clone()
    }

    /// `replaceGeometry` in `materials/geometry.ts`.
    pub fn replace_geometry(&mut self, geometry: MaterialGeometry) {
        self.geometry = geometry;
    }

    /// `resetGeometry` in `materials/geometry.ts`.
    pub fn reset_geometry(&mut self) {
        self.geometry = MaterialGeometry::default();
    }

    /// `textQuad` in `materials/geometry.ts`.
    pub fn text_quad(&self) -> Result<[MaterialVertex; 4], String> {
        let mut quad = Vec::new();
        for vertex in &self.geometry.vertices {
            quad.push(vertex.clone());
        }
        if quad.len() < 4 {
            return Err("Text deformation requires a four-vertex source quad".to_string());
        }
        Ok([
            quad[0].clone(),
            quad[1].clone(),
            quad[2].clone(),
            quad[3].clone(),
        ])
    }

    /// `appendGeometry` in `materials/geometry.ts`.
    pub fn append_geometry(&mut self, geometry: MaterialGeometry) {
        let offset = self.geometry.vertices.len() as i64;
        self.geometry.vertices.extend(geometry.vertices);
        self.geometry
            .indices
            .extend(geometry.indices.iter().map(|index| offset + index));
    }
}

#[cfg(test)]
mod tests;
