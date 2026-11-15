// SPDX-License-Identifier: GPL-2.0-or-later
//! Source tess primitives: primitive mode selection and triangle-strip
//! emission. Port of `src/render/cpu/source.ts` (Translated from id
//! Software's renderer/tr_shade.c:R_DrawElements/R_DrawStripElements).
//!
//! The `SourceStageData`/`PreparedSourceDraw` declarations are carried
//! for the rasterizer staging; batch-variant constraints (`single` +
//! `triangles` / `pair` + `triangles`) are enforced by the rasterizer
//! that picks the stage kind.

use crate::submissions::{DrawBatch, TextureBinding};
use quake_contracts::math::{Vec2, Vec4};
use std::rc::Rc;

/// `SourcePrimitiveMode` in `render/cpu/source.ts`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourcePrimitiveMode {
    Elements,
    ArrayStrips,
    DiscreteStrips,
    None,
}

/// `sourcePrimitiveMode` in `render/cpu/source.ts`.
pub fn source_primitive_mode(requested: i64, compiled_arrays: bool) -> SourcePrimitiveMode {
    match requested {
        0 => {
            if compiled_arrays {
                SourcePrimitiveMode::Elements
            } else {
                SourcePrimitiveMode::ArrayStrips
            }
        }
        1 => SourcePrimitiveMode::ArrayStrips,
        2 => SourcePrimitiveMode::Elements,
        3 => SourcePrimitiveMode::DiscreteStrips,
        _ => SourcePrimitiveMode::None,
    }
}

/// `SourceStripEmitter` in `render/cpu/source.ts`.
pub trait SourceStripEmitter {
    fn begin(&mut self);
    fn element(&mut self, index: u32);
    fn end(&mut self);
}

/// `emitSourceTriangleStrips` in `render/cpu/source.ts`.
/// `RangeError` kind messages preserved verbatim.
pub fn emit_source_triangle_strips<E: SourceStripEmitter>(
    indices: &[u32],
    emit: &mut E,
) -> Result<(), String> {
    if indices.is_empty() {
        return Ok(());
    }
    if indices.len() % 3 != 0 {
        return Err("Source triangle strips require complete index triples".to_string());
    }
    let mut last = (indices[0], indices[1], indices[2]);
    emit.begin();
    emit.element(last.0);
    emit.element(last.1);
    emit.element(last.2);
    let mut even = false;
    let mut i = 3;
    while i < indices.len() {
        let (a, b, c) = (indices[i], indices[i + 1], indices[i + 2]);
        let continues = if even {
            a == last.0 && b == last.2
        } else {
            a == last.2 && b == last.1
        };
        // TS: index-coord holes are `undefined` and throw; Rust slices
        // cannot express holes, so the length check above covers them.
        if continues {
            emit.element(c);
            even = !even;
        } else {
            emit.end();
            emit.begin();
            emit.element(a);
            emit.element(b);
            emit.element(c);
            even = false;
        }
        last = (a, b, c);
        i += 3;
    }
    emit.end();
    Ok(())
}

/// `SourceStageCell` in `render/cpu/source.ts`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SourceStageCell {
    pub color: Vec4,
    pub tex_coord: Vec2,
    pub tex_coord2: Vec2,
    pub raw_tex_coord: Vec2,
    pub raw_tex_coord2: Vec2,
}

/// Stage kind in `SourceStageData` (`render/cpu/source.ts`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceStageKind {
    GenericSingle,
    VertexLit,
    Dlight,
    Fog,
    GenericPair,
    LightmappedPair,
}

/// `SourceStageData` in `render/cpu/source.ts`. The batch is carried
/// by `Rc` (the TS object reference); `single` kinds pair with
/// `BatchTexturing::Single` and `pair` kinds with `BatchTexturing::Pair`
/// (enforced by the rasterizer staging).
#[derive(Debug, Clone, PartialEq)]
pub struct SourceStageData {
    pub state_bits: u32,
    pub kind: SourceStageKind,
    pub batch: Rc<DrawBatch>,
    pub scratch: Vec<SourceStageCell>,
}

/// `PreparedSourceDraw` in `render/cpu/source.ts` (units are 0 | 1).
pub trait PreparedSourceDraw {
    fn begin(&mut self);
    fn prepare_texture(&mut self, unit: u32);
    fn apply_texture(&mut self, unit: u32, binding: &TextureBinding);
    fn finish_textures(&mut self);
    fn draw(&mut self, primitives: usize);
    fn cleanup(&mut self);
}

#[cfg(test)]
mod tests;
