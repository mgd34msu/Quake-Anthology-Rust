// SPDX-License-Identifier: GPL-2.0-or-later
//! Client-array packing for the OpenGL path.
//! Port of `src/render/gl/buffers.ts` (`packGeometry` free function).
//!
//! `GeometryBuffer` (pooled native ArrayBuffer layouts + WeakMap array
//! promotions) is staged out: native pointer lifetime has no safe-Rust
//! counterpart here, and `packGeometry` already allocates fresh arrays
//! per call. The finite-float32 gate bound is the f32 overflow midpoint.

use crate::submissions::{BatchLighting, BatchPrimitive, BatchTexturing, DrawBatch, RenderVertex};

/// `GeometryArrays` in `render/gl/buffers.ts`.
#[derive(Debug, Clone, PartialEq)]
pub struct GeometryArrays {
    pub positions: Vec<f32>,
    pub colors: Vec<f32>,
    pub coordinates: Vec<f32>,
    pub coordinates2: Vec<f32>,
    pub world_positions: Vec<f32>,
    pub normals: Vec<f32>,
    pub indices: Vec<u32>,
}

fn range_error(message: &str) -> String {
    format!("RangeError: {message}")
}

fn batch_vertices(batch: &DrawBatch) -> Vec<RenderVertex> {
    match &batch.texturing {
        BatchTexturing::Single { vertices } => vertices.clone(),
        BatchTexturing::Pair { vertices, .. } => {
            vertices.iter().map(|vertex| vertex.base).collect()
        }
    }
}

/// `packGeometry` in `render/gl/buffers.ts`.
pub fn pack_geometry(batch: &DrawBatch) -> Result<GeometryArrays, String> {
    let vertices = batch_vertices(batch);
    let indices = &batch.indices;
    let size = match &*batch.primitive {
        BatchPrimitive::Lines { .. } => 2,
        BatchPrimitive::Triangles => 3,
    };
    if indices.len() % size != 0 || indices.len() > 0x7fff_ffff {
        return Err(range_error("OpenGL primitive index count is invalid"));
    }
    if vertices.len() > 0x1fff_ffff {
        return Err(range_error("OpenGL vertex allocation is too large"));
    }
    if let BatchPrimitive::Lines { line_width } = &*batch.primitive {
        let valid = matches!(line_width, Some(width) if width.is_finite() && *width > 0.0);
        if !valid {
            return Err(range_error("OpenGL line width must be positive and finite"));
        }
    }
    for index in indices {
        if (*index as usize) >= vertices.len() || *index > 0x7fff_ffff {
            return Err(range_error("OpenGL vertex index is outside its allocation"));
        }
    }
    let lighting = &batch.lighting;
    match lighting {
        BatchLighting::Vertex => {}
        BatchLighting::Q2World {
            world_positions, ..
        }
        | BatchLighting::Q2ModelShadow {
            world_positions, ..
        } => {
            if world_positions.len() != vertices.len() {
                return Err(range_error(
                    "Q2 world positions must match the draw's vertex count",
                ));
            }
        }
    }
    if let BatchLighting::Q2World { normals, .. } = lighting {
        if normals.len() != vertices.len() {
            return Err(range_error("Q2 normals must match the draw's vertex count"));
        }
    }
    let world_count = match lighting {
        BatchLighting::Vertex => 0,
        _ => vertices.len() * 3,
    };
    let normal_count = match lighting {
        BatchLighting::Q2World { .. } => vertices.len() * 3,
        _ => 0,
    };
    let mut arrays = GeometryArrays {
        positions: Vec::with_capacity(vertices.len() * 4),
        colors: Vec::with_capacity(vertices.len() * 4),
        coordinates: Vec::with_capacity(vertices.len() * 2),
        coordinates2: vec![0.0; vertices.len() * 2],
        world_positions: vec![0.0; world_count],
        normals: vec![0.0; normal_count],
        indices: indices.clone(),
    };
    let mut worst = 0.0f64;
    for vertex in &vertices {
        arrays.positions.extend_from_slice(&[
            vertex.position.x,
            vertex.position.y,
            vertex.position.z,
            vertex.position.w,
        ]);
        arrays.colors.extend_from_slice(&[
            vertex.color.x,
            vertex.color.y,
            vertex.color.z,
            vertex.color.w,
        ]);
        arrays
            .coordinates
            .extend_from_slice(&[vertex.tex_coord.x, vertex.tex_coord.y]);
        for value in [
            vertex.position.x,
            vertex.position.y,
            vertex.position.z,
            vertex.position.w,
            vertex.color.x,
            vertex.color.y,
            vertex.color.z,
            vertex.color.w,
            vertex.tex_coord.x,
            vertex.tex_coord.y,
        ] {
            worst = worst.max((value as f64).abs());
        }
    }
    if let BatchTexturing::Pair { vertices: pair, .. } = &batch.texturing {
        for (index, vertex) in pair.iter().enumerate() {
            arrays.coordinates2[index * 2] = vertex.tex_coord2.x;
            arrays.coordinates2[index * 2 + 1] = vertex.tex_coord2.y;
            worst = worst
                .max((vertex.tex_coord2.x as f64).abs())
                .max((vertex.tex_coord2.y as f64).abs());
        }
    }
    match lighting {
        BatchLighting::Vertex => {}
        BatchLighting::Q2World {
            world_positions,
            normals,
            ..
        } => {
            for (index, position) in world_positions.iter().enumerate() {
                arrays.world_positions[index * 3] = position.x;
                arrays.world_positions[index * 3 + 1] = position.y;
                arrays.world_positions[index * 3 + 2] = position.z;
                worst = worst
                    .max((position.x as f64).abs())
                    .max((position.y as f64).abs())
                    .max((position.z as f64).abs());
            }
            for (index, normal) in normals.iter().enumerate() {
                arrays.normals[index * 3] = normal.x;
                arrays.normals[index * 3 + 1] = normal.y;
                arrays.normals[index * 3 + 2] = normal.z;
                worst = worst
                    .max((normal.x as f64).abs())
                    .max((normal.y as f64).abs())
                    .max((normal.z as f64).abs());
            }
        }
        BatchLighting::Q2ModelShadow {
            world_positions, ..
        } => {
            for (index, position) in world_positions.iter().enumerate() {
                arrays.world_positions[index * 3] = position.x;
                arrays.world_positions[index * 3 + 1] = position.y;
                arrays.world_positions[index * 3 + 2] = position.z;
                worst = worst
                    .max((position.x as f64).abs())
                    .max((position.y as f64).abs())
                    .max((position.z as f64).abs());
            }
        }
    }
    // TS: !(worst < 3.4028235677973366e38) — the f32 overflow midpoint.
    if !(worst < 3.402_823_567_797_336_6e38) {
        return Err(range_error(
            "OpenGL attributes must be finite float32 values",
        ));
    }
    Ok(arrays)
}

/// Layout identity retained by `GeometryBuffer` (`render/gl/buffers.ts`:
/// the pooled layouts are `vertices*4` positions/colors, `world` floats
/// for world positions, `normals` floats for normals, and the index
/// count).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GeometryLayout {
    pub positions: usize,
    pub world: usize,
    pub normals: usize,
    pub indices: usize,
}

fn layout_of(arrays: &GeometryArrays) -> GeometryLayout {
    GeometryLayout {
        positions: arrays.positions.len(),
        world: arrays.world_positions.len(),
        normals: arrays.normals.len(),
        indices: arrays.indices.len(),
    }
}

/// `GeometryBuffer` in `render/gl/buffers.ts`: pooled array layouts
/// reused across prepared draws. The TS scratch `ArrayBuffer` is
/// replaced by retained layouts (a shape ring of eight, like the host
/// allocator); packed contents are identical either way since
/// `pack_geometry` validates and fills before any draw reads them.
/// The WeakMap promotion cache for repeated static batches is an
/// optimization with identical contents and is not retained (see
/// `GlRenderer`).
pub struct GeometryBuffer {
    layouts: Vec<GeometryLayout>,
    next_layout: usize,
}

impl GeometryBuffer {
    pub fn new() -> Self {
        Self {
            layouts: Vec::new(),
            next_layout: 0,
        }
    }

    /// Retained layouts, oldest first.
    pub fn layouts(&self) -> &[GeometryLayout] {
        &self.layouts
    }

    /// `GeometryBuffer.pack` in `render/gl/buffers.ts` (layout reuse +
    /// [`pack_geometry`]; arrays are filled fresh each call).
    pub fn pack(&mut self, batch: &DrawBatch) -> Result<GeometryArrays, String> {
        let arrays = pack_geometry(batch)?;
        let layout = layout_of(&arrays);
        if self.layouts.contains(&layout) {
            return Ok(arrays);
        }
        if self.layouts.len() < 8 {
            self.layouts.push(layout);
        } else {
            self.layouts[self.next_layout] = layout;
            self.next_layout = (self.next_layout + 1) % 8;
        }
        Ok(arrays)
    }
}

impl Default for GeometryBuffer {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests;
