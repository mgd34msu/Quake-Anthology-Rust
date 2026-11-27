// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 depth-snapshot and ordered global/height/sky fog passes.
//! Port of `src/render/gl/fog.ts` (`Q2FogPass.draw` planner +
//! `Q2FogPass` state save/restore, depth copy and fullscreen quads
//! through [`GlDevice`]).

use crate::gl::GlDevice;
use crate::gl_fog_shader::{
    build_fog_fragment_shader_source, build_fog_vertex_shader_source, fog_uniforms_for, FogPassKind,
};
use crate::gl_programs::compile_program;
use crate::submissions::{SceneCamera, SceneQ2Fog};
use quake_contracts::math::Vec3;
use std::collections::HashMap;

fn range_error(message: &str) -> String {
    format!("RangeError: {message}")
}

/// Per-pass uniform values (`Q2FogPass.draw` in `render/gl/fog.ts`).
#[derive(Debug, Clone, PartialEq)]
pub struct FogPassUniforms {
    pub kind: FogPassKind,
    pub far_depth: f64,
    /// `u_proj` (a, b, 0, 0) for the global/height passes.
    pub proj: Option<(f64, f64)>,
    /// `u_fog_color` (u_fog_color.w is density/64 or skyFactor).
    pub fog_color: Option<(f64, f64, f64, f64)>,
    pub vieworg: Option<Vec3>,
    pub forward: Option<Vec3>,
    pub right: Option<Vec3>,
    pub up: Option<Vec3>,
    pub tan: Option<(f64, f64)>,
    pub hf_start: Option<(f64, f64, f64, f64)>,
    pub hf_end: Option<(f64, f64, f64, f64)>,
    pub hf_density: Option<f64>,
    pub hf_falloff: Option<f64>,
}

/// Fog-plan gate: global, height and sky passes in order, each with its
/// skip rule applied.
pub fn fog_passes(
    camera: &SceneCamera,
    fog: &SceneQ2Fog,
    far_depth: f64,
    sky_drawn: bool,
    target: (u32, u32),
) -> Result<Vec<FogPassUniforms>, String> {
    if fog.density <= 0.0
        && (fog.height_density <= 0.0 || fog.falloff <= 0.0)
        && (fog.sky_factor <= 0.0 || !sky_drawn)
    {
        return Ok(vec![]);
    }
    let rect = &camera.viewport;
    let (tw, th) = (target.0 as f64, target.1 as f64);
    let integer = |v: f64| v.is_finite() && v == v.trunc();
    if !(integer(rect.x) && integer(rect.y) && integer(rect.width) && integer(rect.height))
        || rect.x < 0.0
        || rect.y < 0.0
        || rect.width < 1.0
        || rect.height < 1.0
        || rect.x + rect.width > tw
        || rect.y + rect.height > th
    {
        return Err(range_error(
            "OpenGL fog viewport is outside its render target",
        ));
    }
    let p = |index: usize| camera.projection[index] as f64;
    if p(1) != 0.0
        || p(2) != 0.0
        || p(3) != 0.0
        || p(4) != 0.0
        || p(6) != 0.0
        || p(7) != 0.0
        || p(8) != 0.0
        || p(9) != 0.0
        || p(12) != 0.0
        || p(13) != 0.0
        || p(0) == 0.0
        || p(5) == 0.0
        || p(11) != -1.0
        || p(15) != 0.0
    {
        return Err(range_error(
            "Q2 fog requires the source symmetric perspective projection",
        ));
    }
    let (a, b) = (-p(10), -p(14));
    let (tan_x, tan_y) = (1.0 / p(0), 1.0 / p(5));
    let mut passes = Vec::new();
    if fog.density > 0.0 {
        passes.push(FogPassUniforms {
            kind: FogPassKind::Global,
            far_depth,
            proj: Some((a, b)),
            fog_color: Some((
                fog.color.x as f64,
                fog.color.y as f64,
                fog.color.z as f64,
                fog.density / 64.0,
            )),
            vieworg: None,
            forward: None,
            right: None,
            up: None,
            tan: None,
            hf_start: None,
            hf_end: None,
            hf_density: None,
            hf_falloff: None,
        });
    }
    if fog.height_density > 0.0 && fog.falloff > 0.0 {
        let axis = &camera.axis;
        passes.push(FogPassUniforms {
            kind: FogPassKind::Height,
            far_depth,
            proj: Some((a, b)),
            fog_color: None,
            vieworg: Some(camera.origin),
            forward: Some(axis.forward),
            right: Some(Vec3 {
                x: -axis.left.x,
                y: -axis.left.y,
                z: -axis.left.z,
            }),
            up: Some(axis.up),
            tan: Some((tan_x, tan_y)),
            hf_start: Some((
                fog.height_start_color.x as f64,
                fog.height_start_color.y as f64,
                fog.height_start_color.z as f64,
                fog.height_start_distance,
            )),
            hf_end: Some((
                fog.height_end_color.x as f64,
                fog.height_end_color.y as f64,
                fog.height_end_color.z as f64,
                fog.height_end_distance,
            )),
            hf_density: Some(fog.height_density),
            hf_falloff: Some(fog.falloff),
        });
    }
    if fog.sky_factor > 0.0 && sky_drawn {
        passes.push(FogPassUniforms {
            kind: FogPassKind::Sky,
            far_depth,
            proj: None,
            fog_color: Some((
                fog.color.x as f64,
                fog.color.y as f64,
                fog.color.z as f64,
                fog.sky_factor,
            )),
            vieworg: None,
            forward: None,
            right: None,
            up: None,
            tan: None,
            hf_start: None,
            hf_end: None,
            hf_density: None,
            hf_falloff: None,
        });
    }
    Ok(passes)
}

/// `Q2FogPass` in `render/gl/fog.ts`: depth-snapshot fog program set.
pub struct Q2FogPass {
    texture: u32,
    programs: HashMap<FogPassKind, (u32, HashMap<String, i32>)>,
}

impl Q2FogPass {
    /// `new Q2FogPass(context, gl)` in TS.
    pub fn new(device: &mut dyn GlDevice) -> Result<Self, String> {
        let names = device.gen_textures(1);
        let texture = names[0];
        if texture == 0 {
            return Err("OpenGL could not allocate the fog depth texture".to_string());
        }
        Ok(Q2FogPass {
            texture,
            programs: HashMap::new(),
        })
    }

    fn program(
        &mut self,
        device: &mut dyn GlDevice,
        kind: FogPassKind,
    ) -> Result<(u32, HashMap<String, i32>), String> {
        if let Some(cached) = self.programs.get(&kind) {
            return Ok(cached.clone());
        }
        let name = compile_program(
            device,
            &build_fog_vertex_shader_source(kind),
            &build_fog_fragment_shader_source(kind),
        )?;
        let mut uniforms = HashMap::new();
        for key in fog_uniforms_for(kind) {
            let location = device.get_uniform_location(name, key);
            if location < 0 {
                device.delete_program(name);
                return Err(format!("OpenGL fog uniform is missing: {key}"));
            }
            uniforms.insert(key.to_string(), location);
        }
        self.programs.insert(kind, (name, uniforms.clone()));
        Ok((name, uniforms))
    }

    /// `Q2FogPass.draw` in `render/gl/fog.ts`: snapshot the depth
    /// buffer, then blend the global/height/sky passes in order.
    pub fn draw(
        &mut self,
        device: &mut dyn GlDevice,
        camera: &SceneCamera,
        fog: &SceneQ2Fog,
        far_depth: f64,
        sky_drawn: bool,
        target: (u32, u32),
    ) -> Result<(), String> {
        let passes = fog_passes(camera, fog, far_depth, sky_drawn, target)?;
        if passes.is_empty() {
            return Ok(());
        }
        let rect = &camera.viewport;
        let bottom = target.1 as f64 - rect.y - rect.height;
        let old_program = device.get_integer(0x8b8d, 1)[0] as u32;
        let old_active_texture = device.get_integer(0x84e0, 1)[0] as u32;
        let old_viewport = device.get_integer(0xba2, 4);
        let old_scissor = device.get_integer(0xc10, 4);
        let old_depth_mask = device.get_integer(0xb72, 1)[0];
        let old_blend_source = device.get_integer(0xbe1, 1)[0] as u32;
        let old_blend_destination = device.get_integer(0xbe0, 1)[0] as u32;
        let old_color = device.get_float(0xb00, 4);
        let mut enables: Vec<(u32, bool)> = Vec::new();
        for name in [0xb71, 0xb44, 0xbc0, 0xb90, 0x3000, 0xc11, 0xbe2] {
            enables.push((name, device.is_enabled(name)));
        }
        device.active_texture(0);
        let old_texture = device.get_integer(0x8069, 1)[0] as u32;
        device.bind_texture(self.texture);
        device.tex_parameteri(0x2801, 0x2600);
        device.tex_parameteri(0x2800, 0x2600);
        device.tex_parameteri(0x2802, 0x812f);
        device.tex_parameteri(0x2803, 0x812f);
        device.copy_tex_image2d(
            self.texture,
            0,
            0x81a6,
            rect.x as i32,
            bottom as i32,
            rect.width as i32,
            rect.height as i32,
        );
        device.viewport(
            rect.x as i32,
            bottom as i32,
            rect.width as i32,
            rect.height as i32,
        );
        device.scissor(
            rect.x as i32,
            bottom as i32,
            rect.width as i32,
            rect.height as i32,
        );
        for name in [0xb71, 0xb44, 0xbc0, 0xb90, 0x3000] {
            device.disable(name);
        }
        device.enable(0xc11);
        device.enable(0xbe2);
        device.blend_func(0x302, 0x303);
        device.depth_mask(false);
        device.color4f(1.0, 1.0, 1.0, 1.0);
        for pass in passes {
            let (name, uniforms) = self.program(device, pass.kind)?;
            let uniform = |name: &str| -> Result<i32, String> {
                uniforms
                    .get(name)
                    .copied()
                    .ok_or_else(|| format!("OpenGL fog uniform was not linked: {name}"))
            };
            device.use_program(name);
            device.uniform1i(uniform("u_depth")?, 0);
            device.uniform1f(uniform("u_far_depth")?, pass.far_depth as f32);
            if let Some((a, b)) = pass.proj {
                device.uniform4f(uniform("u_proj")?, a as f32, b as f32, 0.0, 0.0);
            }
            if let Some(color) = pass.fog_color {
                device.uniform4f(
                    uniform("u_fog_color")?,
                    color.0 as f32,
                    color.1 as f32,
                    color.2 as f32,
                    color.3 as f32,
                );
            } else {
                device.uniform3f(
                    uniform("u_vieworg")?,
                    pass.vieworg.unwrap().x,
                    pass.vieworg.unwrap().y,
                    pass.vieworg.unwrap().z,
                );
                device.uniform3f(
                    uniform("u_forward")?,
                    pass.forward.unwrap().x,
                    pass.forward.unwrap().y,
                    pass.forward.unwrap().z,
                );
                device.uniform3f(
                    uniform("u_right")?,
                    pass.right.unwrap().x,
                    pass.right.unwrap().y,
                    pass.right.unwrap().z,
                );
                device.uniform3f(
                    uniform("u_up")?,
                    pass.up.unwrap().x,
                    pass.up.unwrap().y,
                    pass.up.unwrap().z,
                );
                device.uniform4f(
                    uniform("u_tan")?,
                    pass.tan.unwrap().0 as f32,
                    pass.tan.unwrap().1 as f32,
                    0.0,
                    0.0,
                );
                let start = pass.hf_start.unwrap();
                device.uniform4f(
                    uniform("u_hf_start")?,
                    start.0 as f32,
                    start.1 as f32,
                    start.2 as f32,
                    start.3 as f32,
                );
                let end = pass.hf_end.unwrap();
                device.uniform4f(
                    uniform("u_hf_end")?,
                    end.0 as f32,
                    end.1 as f32,
                    end.2 as f32,
                    end.3 as f32,
                );
                device.uniform1f(uniform("u_hf_density")?, pass.hf_density.unwrap() as f32);
                device.uniform1f(uniform("u_hf_falloff")?, pass.hf_falloff.unwrap() as f32);
            }
            device.begin(7);
            device.texcoord2f(0.0, 0.0);
            device.vertex2f(-1.0, -1.0);
            device.texcoord2f(1.0, 0.0);
            device.vertex2f(1.0, -1.0);
            device.texcoord2f(1.0, 1.0);
            device.vertex2f(1.0, 1.0);
            device.texcoord2f(0.0, 1.0);
            device.vertex2f(-1.0, 1.0);
            device.end();
        }
        let error = device.get_error();
        device.use_program(old_program);
        device.bind_texture(old_texture);
        device.active_texture(old_active_texture.wrapping_sub(0x84c0));
        device.depth_mask(old_depth_mask != 0);
        device.blend_func(old_blend_source, old_blend_destination);
        device.viewport(
            old_viewport[0],
            old_viewport[1],
            old_viewport[2],
            old_viewport[3],
        );
        device.scissor(
            old_scissor[0],
            old_scissor[1],
            old_scissor[2],
            old_scissor[3],
        );
        device.color4f(
            old_color[0] as f32,
            old_color[1] as f32,
            old_color[2] as f32,
            old_color[3] as f32,
        );
        for (name, enabled) in enables {
            if enabled {
                device.enable(name);
            } else {
                device.disable(name);
            }
        }
        if error != 0 {
            return Err(format!("OpenGL Q2 fog pass failed: {error:#x}"));
        }
        Ok(())
    }

    /// `Q2FogPass.close` in `render/gl/fog.ts`.
    pub fn close(&mut self, device: &mut dyn GlDevice) {
        let programs: Vec<u32> = self.programs.values().map(|(name, _)| *name).collect();
        if !programs.is_empty() {
            for name in programs {
                device.delete_program(name);
            }
        }
        self.programs.clear();
        device.delete_textures(&[self.texture]);
    }
}
