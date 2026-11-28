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
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GeometryArrays {
    pub positions: Vec<f32>,
    pub colors: Vec<f32>,
    pub coordinates: Vec<f32>,
    pub coordinates2: Vec<f32>,
    pub world_positions: Vec<f32>,
    pub normals: Vec<f32>,
    pub indices: Vec<u32>,
}

impl GeometryArrays {
    pub fn new() -> Self {
        Self::default()
    }
}

fn range_error(message: &str) -> String {
    format!("RangeError: {message}")
}

/// `worst = Math.max(worst, Math.abs(value))` in `render/gl/buffers.ts`:
/// unlike `f64::max` (which returns the non-NaN operand), `Math.max`
/// propagates NaN, so NaN poisons the running maximum and the final
/// finite-float32 gate rejects it.
fn worst_max(worst: f64, value: f32) -> f64 {
    let magnitude = (value as f64).abs();
    if worst.is_nan() || magnitude.is_nan() {
        f64::NAN
    } else {
        worst.max(magnitude)
    }
}

fn vertex_count_of(batch: &DrawBatch) -> usize {
    match &batch.texturing {
        BatchTexturing::Single { vertices } => vertices.len(),
        BatchTexturing::Pair { vertices, .. } => vertices.len(),
    }
}

fn pack_vertex_into(vertex: &RenderVertex, arrays: &mut GeometryArrays, worst: &mut f64) {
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
        *worst = worst_max(*worst, value);
    }
}

/// Pack `batch` directly into reusable `arrays` scratch buffers, avoiding
/// per-draw `Vec` allocations once capacity reaches steady state.
pub fn pack_geometry_into(batch: &DrawBatch, arrays: &mut GeometryArrays) -> Result<(), String> {
    let vertex_count = vertex_count_of(batch);
    let indices = &batch.indices;
    let size = match &*batch.primitive {
        BatchPrimitive::Lines { .. } => 2,
        BatchPrimitive::Triangles => 3,
    };
    if !indices.len().is_multiple_of(size) || indices.len() > 0x7fff_ffff {
        return Err(range_error("OpenGL primitive index count is invalid"));
    }
    if vertex_count > 0x1fff_ffff {
        return Err(range_error("OpenGL vertex allocation is too large"));
    }
    if let BatchPrimitive::Lines { line_width } = &*batch.primitive {
        // `Number.isFinite(Math.fround(lineWidth))` in `render/gl/buffers.ts`.
        let valid =
            matches!(line_width, Some(width) if (*width as f32).is_finite() && *width > 0.0);
        if !valid {
            return Err(range_error("OpenGL line width must be positive and finite"));
        }
    }
    for index in indices {
        if (*index as usize) >= vertex_count || *index > 0x7fff_ffff {
            return Err(range_error("OpenGL vertex index is outside its allocation"));
        }
    }
    let lighting = &batch.lighting;
    match lighting {
        BatchLighting::Vertex | BatchLighting::VertexOverbright { .. } => {}
        BatchLighting::Q2World {
            world_positions, ..
        }
        | BatchLighting::Q2ModelShadow {
            world_positions, ..
        } => {
            if world_positions.len() != vertex_count {
                return Err(range_error(
                    "Q2 world positions must match the draw's vertex count",
                ));
            }
        }
    }
    if let BatchLighting::Q2World { normals, .. } = lighting {
        if normals.len() != vertex_count {
            return Err(range_error("Q2 normals must match the draw's vertex count"));
        }
    }
    let world_count = match lighting {
        BatchLighting::Vertex | BatchLighting::VertexOverbright { .. } => 0,
        _ => vertex_count * 3,
    };
    let normal_count = match lighting {
        BatchLighting::Q2World { .. } => vertex_count * 3,
        _ => 0,
    };

    arrays.positions.clear();
    arrays.positions.reserve(vertex_count * 4);
    arrays.colors.clear();
    arrays.colors.reserve(vertex_count * 4);
    arrays.coordinates.clear();
    arrays.coordinates.reserve(vertex_count * 2);
    arrays.coordinates2.clear();
    arrays.coordinates2.resize(vertex_count * 2, 0.0);
    arrays.world_positions.clear();
    arrays.world_positions.reserve(world_count);
    arrays.normals.clear();
    arrays.normals.reserve(normal_count);
    arrays.indices.clear();
    arrays.indices.extend_from_slice(indices);

    let mut worst = 0.0f64;
    match &batch.texturing {
        BatchTexturing::Single { vertices } => {
            for vertex in vertices {
                pack_vertex_into(vertex, arrays, &mut worst);
            }
        }
        BatchTexturing::Pair { vertices, .. } => {
            for (index, vertex) in vertices.iter().enumerate() {
                pack_vertex_into(&vertex.base, arrays, &mut worst);
                arrays.coordinates2[index * 2] = vertex.tex_coord2.x;
                arrays.coordinates2[index * 2 + 1] = vertex.tex_coord2.y;
                worst = worst_max(worst, vertex.tex_coord2.x);
                worst = worst_max(worst, vertex.tex_coord2.y);
            }
        }
    }
    match lighting {
        BatchLighting::Vertex | BatchLighting::VertexOverbright { .. } => {}
        BatchLighting::Q2World {
            world_positions,
            normals,
            ..
        } => {
            for position in world_positions {
                arrays
                    .world_positions
                    .extend_from_slice(&[position.x, position.y, position.z]);
                worst = worst_max(worst, position.x);
                worst = worst_max(worst, position.y);
                worst = worst_max(worst, position.z);
            }
            for normal in normals {
                arrays
                    .normals
                    .extend_from_slice(&[normal.x, normal.y, normal.z]);
                worst = worst_max(worst, normal.x);
                worst = worst_max(worst, normal.y);
                worst = worst_max(worst, normal.z);
            }
        }
        BatchLighting::Q2ModelShadow {
            world_positions, ..
        } => {
            for position in world_positions {
                arrays
                    .world_positions
                    .extend_from_slice(&[position.x, position.y, position.z]);
                worst = worst_max(worst, position.x);
                worst = worst_max(worst, position.y);
                worst = worst_max(worst, position.z);
            }
        }
    }
    // TS: !(worst < 3.4028235677973366e38) — the f32 overflow midpoint.
    if worst.is_nan() || worst >= 3.402_823_567_797_336_6e38 {
        return Err(range_error(
            "OpenGL attributes must be finite float32 values",
        ));
    }
    Ok(())
}

/// `packGeometry` in `render/gl/buffers.ts`.
pub fn pack_geometry(batch: &DrawBatch) -> Result<GeometryArrays, String> {
    let mut arrays = GeometryArrays::new();
    pack_geometry_into(batch, &mut arrays)?;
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
/// and reusable scratch `GeometryArrays` reused across draws without
/// per-draw `Vec` allocations.
pub struct GeometryBuffer {
    layouts: Vec<GeometryLayout>,
    next_layout: usize,
    scratch: GeometryArrays,
}

impl GeometryBuffer {
    pub fn new() -> Self {
        Self {
            layouts: Vec::new(),
            next_layout: 0,
            scratch: GeometryArrays::new(),
        }
    }

    /// Retained layouts, oldest first.
    pub fn layouts(&self) -> &[GeometryLayout] {
        &self.layouts
    }

    fn record_layout(&mut self, layout: GeometryLayout) {
        if self.layouts.contains(&layout) {
            return;
        }
        if self.layouts.len() < 8 {
            self.layouts.push(layout);
        } else {
            self.layouts[self.next_layout] = layout;
            self.next_layout = (self.next_layout + 1) % 8;
        }
    }

    /// Pack `batch` into the pool's retained scratch arrays, reusing
    /// existing `Vec` allocations across draw calls.
    pub fn pack_scratch(&mut self, batch: &DrawBatch) -> Result<&GeometryArrays, String> {
        pack_geometry_into(batch, &mut self.scratch)?;
        let layout = layout_of(&self.scratch);
        self.record_layout(layout);
        Ok(&self.scratch)
    }

    /// `GeometryBuffer.pack` in `render/gl/buffers.ts` (layout reuse +
    /// [`pack_geometry`]; returns an owned copy for prepared-draw callers).
    pub fn pack(&mut self, batch: &DrawBatch) -> Result<GeometryArrays, String> {
        let arrays = pack_geometry(batch)?;
        let layout = layout_of(&arrays);
        self.record_layout(layout);
        Ok(arrays)
    }
}

impl Default for GeometryBuffer {
    fn default() -> Self {
        Self::new()
    }
}
