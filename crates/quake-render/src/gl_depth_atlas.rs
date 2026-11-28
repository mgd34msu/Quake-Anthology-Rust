// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 rerelease gl_shadowmap.ts depth passes, using already projected
//! caster geometry. Port of `src/render/gl/depth-atlas.ts` (validation +
//! `DepthAtlasTarget` render passes through [`GlDevice`]).

use crate::gl::GlDevice;
use crate::gl_programs::{finite_uniforms, StageProgram};
use crate::submissions::{CullMode, DepthAtlasDraw, DepthAtlasPass};

fn range_error(message: &str) -> String {
    format!("RangeError: {message}")
}

/// `DepthAtlasTarget.draw` pass validation in `render/gl/depth-atlas.ts`.
pub fn validate_depth_atlas_pass(
    pass: &DepthAtlasPass,
    width: u32,
    height: u32,
) -> Result<(), String> {
    let viewport = pass.viewport;
    let integer = |v: f64| v.is_finite() && v == v.trunc();
    if !(integer(viewport.x)
        && integer(viewport.y)
        && integer(viewport.width)
        && integer(viewport.height))
        || viewport.x < 0.0
        || viewport.y < 0.0
        || viewport.width <= 0.0
        || viewport.height <= 0.0
        || viewport.x + viewport.width > width as f64
        || viewport.y + viewport.height > height as f64
    {
        return Err(range_error(
            "OpenGL depth atlas viewport is outside its image",
        ));
    }
    if let Some(clear_depth) = pass.clear_depth {
        if !clear_depth.is_finite() || clear_depth < 0.0 || clear_depth > 1.0 {
            return Err(range_error("OpenGL depth atlas clear must be in 0..1"));
        }
    }
    Ok(())
}

/// `DepthAtlasTarget.draw` caster validation in
/// `render/gl/depth-atlas.ts` (previously memoised by draw identity).
pub fn validate_depth_atlas_draw(draw: &DepthAtlasDraw) -> Result<(), String> {
    if !draw.indices.len().is_multiple_of(3) || !draw.positions.len().is_multiple_of(4) {
        return Err(range_error("OpenGL depth atlas triangles are incomplete"));
    }
    finite_uniforms(&draw.positions)
        .map_err(|_| range_error("OpenGL depth atlas vertices must be finite float32"))?;
    let vertex_count = draw.positions.len() / 4;
    for index in &draw.indices {
        if (*index as usize) >= vertex_count || *index > 0x7fff_ffff {
            return Err(range_error("OpenGL depth atlas vertex index is invalid"));
        }
    }
    Ok(())
}

/// Full pass-set validation (pass then draws, per TS order).
pub fn validate_depth_atlas(
    passes: &[DepthAtlasPass],
    width: u32,
    height: u32,
) -> Result<(), String> {
    for pass in passes {
        validate_depth_atlas_pass(pass, width, height)?;
        for draw in &pass.draws {
            validate_depth_atlas_draw(draw)?;
        }
    }
    Ok(())
}

/// Shared position/index capacity (`DepthAtlasTarget.positions` /
/// `.indices` in `render/gl/depth-atlas.ts`: 65536x4 floats, 196608
/// indices).
const VERTEX_CAPACITY: usize = 65536;
const INDEX_CAPACITY: usize = 196608;

/// `^(\d+)\.(\d+)` leading-version parse in `new DepthAtlasTarget`
/// (`render/gl/depth-atlas.ts`): `major`/`minor` of the `GL_VERSION`
/// string, or `(0, 0)` when it does not start with `digits.digits`.
fn version_parts(version: &str) -> (u32, u32) {
    let bytes = version.as_bytes();
    let digits = |start: usize| -> (u32, usize) {
        let mut value: u32 = 0;
        let mut end = start;
        while end < bytes.len() && bytes[end].is_ascii_digit() {
            value = value
                .saturating_mul(10)
                .saturating_add((bytes[end] - b'0') as u32);
            end += 1;
        }
        (value, end)
    };
    let (major, dot) = digits(0);
    if dot == 0 || dot >= bytes.len() || bytes[dot] != b'.' {
        return (0, 0);
    }
    let (minor, end) = digits(dot + 1);
    if end == dot + 1 {
        return (0, 0);
    }
    (major, minor)
}

/// `Object.is` equality for `f64` (`render/gl/depth-atlas.ts` state
/// grouping): NaN equals NaN, but `-0` differs from `0`.
fn same_number(a: f64, b: f64) -> bool {
    ((a == b) && (a.is_sign_positive() == b.is_sign_positive())) || (a.is_nan() && b.is_nan())
}

/// `DepthAtlasTarget` in `render/gl/depth-atlas.ts`: one shadow
/// framebuffer rendering already-projected caster geometry for every
/// atlas pass, grouped by cull/offset state.
pub struct DepthAtlasTarget {
    framebuffer: u32,
    /// OpenGL 3.1+ `glPrimitiveRestartIndex` (`primitiveRestart` in TS,
    /// from the version query).
    primitive_restart: bool,
    texture_coordinates: usize,
}

impl DepthAtlasTarget {
    /// `new DepthAtlasTarget(context, gl, program)` in TS: allocates the
    /// framebuffer and queries the capability bits it uses.
    pub fn new(device: &mut dyn GlDevice) -> Result<Self, String> {
        let version = device.get_string(0x1f02);
        let (major, minor) = version_parts(&version);
        let primitive_restart = major > 3 || (major == 3 && minor >= 1);
        let texture_coordinates = device.get_integer(0x8871, 1)[0] as usize;
        let framebuffers = device.gen_framebuffers(1);
        let framebuffer = framebuffers[0];
        if framebuffer == 0 {
            return Err("OpenGL could not allocate a shadow framebuffer".to_string());
        }
        Ok(DepthAtlasTarget {
            framebuffer,
            primitive_restart,
            texture_coordinates,
        })
    }

    fn same_state(previous: &DepthAtlasDraw, draw: &DepthAtlasDraw) -> bool {
        previous.cull == draw.cull
            && match (previous.polygon_offset, draw.polygon_offset) {
                (None, None) => true,
                (Some((prev_factor, prev_units)), Some((factor, units))) => {
                    same_number(prev_factor, factor) && same_number(prev_units, units)
                }
                _ => false,
            }
    }

    /// `DepthAtlasTarget.draw` in `render/gl/depth-atlas.ts` (batched
    /// caster rasterization with per-state-group flushes).
    pub fn draw(
        &mut self,
        device: &mut dyn GlDevice,
        program: &mut StageProgram,
        texture: u32,
        width: u32,
        height: u32,
        passes: &[DepthAtlasPass],
    ) -> Result<(), String> {
        validate_depth_atlas(passes, width, height)?;
        // State snapshot (the queries the TS finally block restores).
        let old_target = device.get_integer(0x8ca6, 1)[0] as u32;
        let old_read_target = device.get_integer(0x8caa, 1)[0] as u32;
        let old_draw_buffer = device.get_integer(0xc01, 1)[0] as u32;
        let old_read_buffer = device.get_integer(0xc02, 1)[0] as u32;
        let viewport = device.get_integer(0xba2, 4);
        let scissor = device.get_integer(0xc10, 4);
        let color_mask = device.get_integer(0xc23, 4);
        let depth_range = device.get_float(0xb70, 2);
        let depth_clear = device.get_float(0xb73, 1)[0];
        let depth_mask = device.get_integer(0xb72, 1)[0];
        let depth_function = device.get_integer(0xb74, 1)[0] as u32;
        let cull_face = device.get_integer(0xb45, 1)[0] as u32;
        let polygon_mode = device.get_integer(0xb40, 2);
        let offset_factor = device.get_float(0x8038, 1)[0] as f32;
        let offset_units = device.get_float(0x2a00, 1)[0] as f32;
        let old_program = device.get_integer(0x8b8d, 1)[0] as u32;
        let mut enables: Vec<(u32, bool)> = Vec::new();
        for name in [0xb71, 0xb44, 0xbe2, 0xb90, 0xbc0, 0x3000, 0xc11, 0x8037] {
            enables.push((name, device.is_enabled(name)));
        }
        if self.primitive_restart {
            enables.push((0x8f9d, device.is_enabled(0x8f9d)));
        }
        if device.get_integer(0xbb1, 1)[0] >= device.get_integer(0xd3b, 1)[0] {
            return Err("OpenGL client attribute stack is full".to_string());
        }
        device.push_client_attrib(2);
        // The TS `try` block: errors here still run the `finally` restore
        // below before the error propagates.
        let outcome: Result<(), String> = (|| -> Result<(), String> {
            device.bind_buffer(0x8892, 0);
            device.bind_buffer(0x8893, 0);
            for name in [0x8075, 0x8076, 0x8077, 0x8079, 0x8457, 0x845e] {
                device.disable_client_state(name);
            }
            for unit in 0..self.texture_coordinates {
                device.client_active_texture(unit as u32);
                device.disable_client_state(0x8078);
            }
            let mut packed_positions: Vec<f32> = Vec::new();
            let mut packed_indices: Vec<u32> = Vec::new();
            device.enable_client_state(0x8074);
            device.vertex_pointer(4, VERTEX_CAPACITY);
            if self.primitive_restart {
                device.disable(0x8f9d);
            }
            device.bind_framebuffer(0x8d40, self.framebuffer);
            device.framebuffer_texture2d(0x8d40, 0x8d00, 0xde1, texture, 0);
            device.draw_buffer(0);
            device.read_buffer(0);
            let status = device.check_framebuffer_status(0x8d40);
            if status != 0x8cd5 {
                return Err(format!(
                    "OpenGL shadow framebuffer is incomplete: {status:#x}"
                ));
            }
            program.use_depth(device);
            device.enable(0xb71);
            device.depth_mask(true);
            device.depth_func(0x203);
            device.depth_range(0.0, 1.0);
            device.enable(0xc11);
            device.color_mask(false, false, false, false);
            device.polygon_mode(0x408, 0x1b02);
            for name in [0xbe2, 0xb90, 0xbc0, 0x3000] {
                device.disable(name);
            }
            for pass in passes {
                let rect = pass.viewport;
                device.viewport(
                    rect.x as i32,
                    rect.y as i32,
                    rect.width as i32,
                    rect.height as i32,
                );
                device.scissor(
                    rect.x as i32,
                    rect.y as i32,
                    rect.width as i32,
                    rect.height as i32,
                );
                if let Some(clear_depth) = pass.clear_depth {
                    device.clear_depth(clear_depth);
                    device.clear(0x100);
                }
                let mut previous: Option<&DepthAtlasDraw> = None;
                let mut vertex_count: usize = 0;
                let mut index_count: usize = 0;
                let flush = |device: &mut dyn GlDevice,
                             positions: &mut Vec<f32>,
                             indices: &mut Vec<u32>,
                             vertex_count: &mut usize,
                             index_count: &mut usize| {
                    if *index_count != 0 {
                        device.vertex_pointer_data(4, positions);
                        device.draw_elements_data(4, indices);
                    }
                    positions.clear();
                    indices.clear();
                    *vertex_count = 0;
                    *index_count = 0;
                };
                for draw in &pass.draws {
                    let same = previous.is_some_and(|prev| Self::same_state(prev, draw));
                    if !same {
                        flush(
                            device,
                            &mut packed_positions,
                            &mut packed_indices,
                            &mut vertex_count,
                            &mut index_count,
                        );
                        match draw.cull {
                            CullMode::None => device.disable(0xb44),
                            CullMode::Front => {
                                device.enable(0xb44);
                                device.cull_face(0x404);
                            }
                            CullMode::Back => {
                                device.enable(0xb44);
                                device.cull_face(0x405);
                            }
                        }
                        match draw.polygon_offset {
                            None => device.disable(0x8037),
                            Some((factor, units)) => {
                                device.enable(0x8037);
                                device.polygon_offset(factor as f32, units as f32);
                            }
                        }
                        previous = Some(draw);
                    }
                    let draw_vertices = draw.positions.len() / 4;
                    let draw_indices = draw.indices.len();
                    if draw_vertices <= VERTEX_CAPACITY && draw_indices <= INDEX_CAPACITY {
                        if vertex_count + draw_vertices > VERTEX_CAPACITY
                            || index_count + draw_indices > INDEX_CAPACITY
                        {
                            flush(
                                device,
                                &mut packed_positions,
                                &mut packed_indices,
                                &mut vertex_count,
                                &mut index_count,
                            );
                        }
                        let base = vertex_count as u32;
                        packed_positions.extend(draw.positions.iter().map(|&v| v as f32));
                        packed_indices.extend(draw.indices.iter().map(|&idx| base + idx));
                        vertex_count += draw_vertices;
                        index_count += draw_indices;
                    } else {
                        flush(
                            device,
                            &mut packed_positions,
                            &mut packed_indices,
                            &mut vertex_count,
                            &mut index_count,
                        );
                        let mut triangles = 0;
                        while triangles < draw_indices {
                            if vertex_count + 3 > VERTEX_CAPACITY
                                || index_count + 3 > INDEX_CAPACITY
                            {
                                flush(
                                    device,
                                    &mut packed_positions,
                                    &mut packed_indices,
                                    &mut vertex_count,
                                    &mut index_count,
                                );
                            }
                            let base = vertex_count as u32;
                            for k in 0..3 {
                                let v = draw.indices[triangles + k] as usize * 4;
                                packed_positions.push(draw.positions[v] as f32);
                                packed_positions.push(draw.positions[v + 1] as f32);
                                packed_positions.push(draw.positions[v + 2] as f32);
                                packed_positions.push(draw.positions[v + 3] as f32);
                                packed_indices.push(base + k as u32);
                            }
                            vertex_count += 3;
                            index_count += 3;
                            triangles += 3;
                        }
                    }
                }
                flush(
                    device,
                    &mut packed_positions,
                    &mut packed_indices,
                    &mut vertex_count,
                    &mut index_count,
                );
            }
            let error = device.get_error();
            if error != 0 {
                return Err(format!("OpenGL shadow atlas draw failed: {error:#x}"));
            }
            Ok(())
        })();
        // `finally`: restore everything the pass touched, even when the
        // `try` block above failed (framebuffer incomplete, GL error).
        device.pop_client_attrib();
        device.framebuffer_texture2d(0x8d40, 0x8d00, 0xde1, 0, 0);
        device.bind_framebuffer(0x8ca9, old_target);
        device.bind_framebuffer(0x8ca8, old_read_target);
        device.draw_buffer(old_draw_buffer);
        device.read_buffer(old_read_buffer);
        device.viewport(viewport[0], viewport[1], viewport[2], viewport[3]);
        device.scissor(scissor[0], scissor[1], scissor[2], scissor[3]);
        device.color_mask(
            color_mask[0] != 0,
            color_mask[1] != 0,
            color_mask[2] != 0,
            color_mask[3] != 0,
        );
        device.depth_range(depth_range[0], depth_range[1]);
        device.clear_depth(depth_clear);
        device.depth_mask(depth_mask != 0);
        device.depth_func(depth_function);
        device.cull_face(cull_face);
        device.polygon_mode(0x404, polygon_mode[0] as u32);
        device.polygon_mode(0x405, polygon_mode[1] as u32);
        device.polygon_offset(offset_factor, offset_units);
        for (name, enabled) in enables {
            if enabled {
                device.enable(name);
            } else {
                device.disable(name);
            }
        }
        program.restore(device, old_program);
        outcome
    }

    /// `DepthAtlasTarget.close` in `render/gl/depth-atlas.ts`.
    pub fn close(&mut self, device: &mut dyn GlDevice) {
        device.delete_framebuffers(&[self.framebuffer]);
    }
}
