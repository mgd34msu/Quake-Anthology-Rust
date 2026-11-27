// SPDX-License-Identifier: GPL-2.0-or-later
//! Output-gamma (linear-readback and sRGB composition) via a look-up
//! table. Port of `src/render/gl/output-gamma.ts` (embedded sources,
//! format decisions and `GlOutputGamma` FBO/quad wiring through
//! [`GlDevice`]).

use crate::gl::GlDevice;
use crate::gl_object_opacity::Precision;
use crate::gl_programs::compile_program;
use std::collections::HashMap;

/// `vertex` in `render/gl/output-gamma.ts`.
pub const VERTEX_SHADER: &str = "#version 120
varying vec2 tc;
void main() { tc = gl_MultiTexCoord0.xy; gl_Position = gl_Vertex; }
";

/// `fragment` in `render/gl/output-gamma.ts`, extended with opt-in underwater
/// sinusoidal pixel warp (`underwaterWarp.x > 0.0`, matching Ironwail's
/// safe-area `warpscale_fragment_shader`).
pub const FRAGMENT_SHADER: &str = "#version 120
uniform sampler2D rawColor;
uniform sampler2D gammaTable;
uniform vec4 underwaterWarp;
varying vec2 tc;
float corrected(float value) {
  return texture2D(gammaTable, vec2((floor(clamp(value, 0.0, 1.0) * 255.0 + 0.5) + 0.5) / 256.0, 0.5)).r;
}
void main() {
  vec2 uv = tc;
  if (underwaterWarp.x > 0.0) {
    vec2 amp = underwaterWarp.xy;
    float invAspect = underwaterWarp.z;
    float time = underwaterWarp.w;
    uv = amp + uv * (vec2(1.0) - 2.0 * amp);
    uv += amp * sin(vec2(uv.y * invAspect, uv.x) * 25.1327412 + time);
    uv = clamp(uv, 0.0, 1.0);
  }
  vec4 color = texture2D(rawColor, uv);
  gl_FragColor = vec4(corrected(color.r), corrected(color.g), corrected(color.b), color.a);
}
";

/// Depth internal decision from `GlOutputGamma` construction.
pub fn depth_internal(precision: Precision, floating: bool) -> u32 {
    if precision.stencil_bits > 0 {
        if floating {
            0x8cad
        } else {
            0x88f0
        }
    } else if floating {
        0x8cac
    } else if precision.depth_bits <= 16 {
        0x81a5
    } else if precision.depth_bits <= 24 {
        0x81a6
    } else {
        0x81a7
    }
}

/// Depth format decision from `GlOutputGamma` construction.
pub fn depth_format(precision: Precision) -> u32 {
    if precision.stencil_bits > 0 {
        0x84f9
    } else {
        0x1902
    }
}

/// Depth type decision from `GlOutputGamma` construction.
pub fn depth_type(precision: Precision, floating: bool) -> u32 {
    if precision.stencil_bits > 0 {
        if floating {
            0x8dad
        } else {
            0x84fa
        }
    } else if floating {
        0x1406
    } else {
        0x1405
    }
}

/// Blit mask from `GlOutputGamma` construction.
pub fn blit_mask(precision: Precision) -> u32 {
    0x4000 | 0x100 | if precision.stencil_bits > 0 { 0x400 } else { 0 }
}

/// Color internal decision from `GlOutputGamma.bind`.
pub fn color_internal(precision: Precision) -> u32 {
    crate::gl_object_opacity::color_internal_format(precision)
}

/// Stencil attachment from `GlOutputGamma.bind`.
pub fn stencil_attachment(precision: Precision) -> u32 {
    crate::gl_object_opacity::stencil_attachment(precision)
}

/// `GlOutputGamma` in `render/gl/output-gamma.ts`.
pub struct GlOutputGamma {
    target: u32,
    depth: u32,
    table: u32,
    colors: HashMap<u32, u32>,
    program: u32,
    raw_uniform: i32,
    table_uniform: i32,
    warp_uniform: i32,
    underwater_warp: f32,
    underwater_time: f64,
    precision: Precision,
    depth_internal: u32,
    depth_format_value: u32,
    depth_type_value: u32,
    mask: u32,
    width: u32,
    height: u32,
}

impl GlOutputGamma {
    /// `new GlOutputGamma(context, gl, precision, table)` in TS.
    pub fn new(
        device: &mut dyn GlDevice,
        precision: Precision,
        table: &[u8],
    ) -> Result<Self, String> {
        let floating =
            device.get_framebuffer_attachment_parameteriv(0x8d40, 0x1801, 0x8211) == 0x1406;
        let depth_internal = if precision.stencil_bits > 0 {
            if floating {
                0x8cad
            } else {
                0x88f0
            }
        } else if floating {
            0x8cac
        } else if precision.depth_bits <= 16 {
            0x81a5
        } else if precision.depth_bits <= 24 {
            0x81a6
        } else {
            0x81a7
        };
        let depth_format_value = if precision.stencil_bits > 0 {
            0x84f9
        } else {
            0x1902
        };
        let depth_type_value = if precision.stencil_bits > 0 {
            if floating {
                0x8dad
            } else {
                0x84fa
            }
        } else if floating {
            0x1406
        } else {
            0x1405
        };
        let targets = device.gen_framebuffers(1);
        let depths = device.gen_textures(1);
        let tables = device.gen_textures(1);
        if targets[0] == 0 || depths[0] == 0 || tables[0] == 0 {
            device.delete_framebuffers(&targets);
            device.delete_textures(&depths);
            device.delete_textures(&tables);
            return Err("OpenGL gamma allocation failed".to_string());
        }
        let program = match compile_program(device, VERTEX_SHADER, FRAGMENT_SHADER) {
            Ok(program) => program,
            Err(error) => {
                device.delete_framebuffers(&targets);
                device.delete_textures(&depths);
                device.delete_textures(&tables);
                return Err(error);
            }
        };
        let uniform = |device: &dyn GlDevice, name: &str| -> Result<i32, String> {
            let location = device.get_uniform_location(program, name);
            if location < 0 {
                return Err(format!("OpenGL gamma uniform is missing: {name}"));
            }
            Ok(location)
        };
        let raw_uniform = match uniform(device, "rawColor") {
            Ok(location) => location,
            Err(error) => {
                device.delete_program(program);
                device.delete_framebuffers(&targets);
                device.delete_textures(&depths);
                device.delete_textures(&tables);
                return Err(error);
            }
        };
        let table_uniform = match uniform(device, "gammaTable") {
            Ok(location) => location,
            Err(error) => {
                device.delete_program(program);
                device.delete_framebuffers(&targets);
                device.delete_textures(&depths);
                device.delete_textures(&tables);
                return Err(error);
            }
        };
        let warp_uniform = device.get_uniform_location(program, "underwaterWarp");
        let mask = 0x4000 | 0x100 | if precision.stencil_bits > 0 { 0x400 } else { 0 };
        let gamma = GlOutputGamma {
            target: targets[0],
            depth: depths[0],
            table: tables[0],
            colors: HashMap::new(),
            program,
            raw_uniform,
            table_uniform,
            warp_uniform,
            underwater_warp: 0.0,
            underwater_time: 0.0,
            precision,
            depth_internal,
            depth_format_value,
            depth_type_value,
            mask,
            width: 0,
            height: 0,
        };
        gamma.update(device, table);
        Ok(gamma)
    }

    fn texture(
        &self,
        device: &mut dyn GlDevice,
        name: u32,
        action: impl FnOnce(&mut dyn GlDevice),
    ) {
        let active = device.get_integer(0x84e0, 1)[0] as u32;
        device.active_texture(0);
        let previous = device.get_integer(0x8069, 1)[0] as u32;
        device.bind_texture(name);
        device.tex_parameteri(0x2801, 0x2600);
        device.tex_parameteri(0x2800, 0x2600);
        device.tex_parameteri(0x2802, 0x812f);
        device.tex_parameteri(0x2803, 0x812f);
        action(device);
        device.bind_texture(previous);
        device.active_texture(active.wrapping_sub(0x84c0));
    }

    /// `update` in `render/gl/output-gamma.ts` (re-upload the table).
    pub fn update(&self, device: &mut dyn GlDevice, table: &[u8]) {
        let table_texture = self.table;
        self.texture(device, table_texture, |device| {
            device.set_tight_pixel_store(false);
            device.tex_image2d_data(
                table_texture,
                0,
                0x8040,
                256,
                1,
                0x1909,
                0x1401,
                Some(table),
                None,
            );
        });
    }

    fn blit(&self, device: &mut dyn GlDevice, width: u32, height: u32, mask: u32) {
        let scissor = device.is_enabled(0xc11);
        device.disable(0xc11);
        device.blit_framebuffer(
            0,
            0,
            width as i32,
            height as i32,
            0,
            0,
            width as i32,
            height as i32,
            mask,
            0x2600,
        );
        if scissor {
            device.enable(0xc11);
        }
    }

    /// `bind` in `render/gl/output-gamma.ts` (allocate the target on
    /// resize, copy existing content per draw buffer).
    pub fn bind(
        &mut self,
        device: &mut dyn GlDevice,
        buffer: u32,
        width: u32,
        height: u32,
    ) -> Result<bool, String> {
        let mut changed = false;
        if width != self.width || height != self.height {
            changed = true;
            let old: Vec<u32> = self.colors.values().copied().collect();
            if !old.is_empty() {
                device.delete_textures(&old);
            }
            self.colors.clear();
            self.width = width;
            self.height = height;
            let depth = self.depth;
            let depth_internal = self.depth_internal;
            let depth_format = self.depth_format_value;
            let depth_type = self.depth_type_value;
            self.texture(device, depth, |device| {
                device.tex_image2d(
                    depth,
                    0,
                    depth_internal,
                    width as i32,
                    height as i32,
                    depth_format,
                    depth_type,
                    false,
                );
            });
        }
        let initialize_depth = self.colors.is_empty();
        let color = match self.colors.get(&buffer) {
            Some(color) => *color,
            None => {
                changed = true;
                let names = device.gen_textures(1);
                let color = names[0];
                if color == 0 {
                    return Err("OpenGL gamma color allocation failed".to_string());
                }
                let color_internal = color_internal(self.precision);
                self.texture(device, color, |device| {
                    device.tex_image2d(
                        color,
                        0,
                        color_internal,
                        width as i32,
                        height as i32,
                        0x1908,
                        0x1401,
                        false,
                    );
                });
                device.bind_framebuffer(0x8d40, self.target);
                device.framebuffer_texture2d(0x8d40, 0x8ce0, 0xde1, color, 0);
                device.framebuffer_texture2d(
                    0x8d40,
                    stencil_attachment(self.precision),
                    0xde1,
                    self.depth,
                    0,
                );
                device.draw_buffer(0x8ce0);
                device.read_buffer(0x8ce0);
                let status = device.check_framebuffer_status(0x8d40);
                if status != 0x8cd5 {
                    device.bind_framebuffer(0x8d40, 0);
                    device.delete_textures(&[color]);
                    return Err(format!("OpenGL gamma framebuffer incomplete: {status:#x}"));
                }
                self.colors.insert(buffer, color);
                device.bind_framebuffer(0x8ca8, 0);
                device.read_buffer(buffer);
                let mask = if initialize_depth { self.mask } else { 0x4000 };
                self.blit(device, width, height, mask);
                color
            }
        };
        device.bind_framebuffer(0x8d40, self.target);
        device.framebuffer_texture2d(0x8d40, 0x8ce0, 0xde1, color, 0);
        device.draw_buffer(0x8ce0);
        device.read_buffer(0x8ce0);
        Ok(changed)
    }

    /// `selectDefault` in `render/gl/output-gamma.ts`.
    pub fn select_default(&self, device: &mut dyn GlDevice, buffer: u32) {
        device.bind_framebuffer(0x8d40, 0);
        device.draw_buffer(buffer);
        device.read_buffer(buffer);
    }

    /// Configure optional underwater sinusoidal pixel warp for the next present.
    pub fn set_underwater_warp(&mut self, strength: f32, time_seconds: f64) {
        self.underwater_warp = if strength.is_finite() && strength > 0.0 {
            strength.clamp(0.0, 8.0)
        } else {
            0.0
        };
        self.underwater_time = if time_seconds.is_finite() {
            time_seconds
        } else {
            0.0
        };
    }

    /// `finish` in `render/gl/output-gamma.ts` (gamma-correct every
    /// recorded draw buffer to the window).
    pub fn finish(&mut self, device: &mut dyn GlDevice, buffer: u32) {
        let old_program = device.get_integer(0x8b8d, 1)[0] as u32;
        let active = device.get_integer(0x84e0, 1)[0] as u32;
        let viewport = device.get_integer(0xba2, 4);
        let color_mask = device.get_integer(0xc23, 4);
        let depth_mask = device.get_integer(0xb72, 1)[0];
        let modes = device.get_integer(0xb40, 2);
        let mut enables: Vec<(u32, bool)> = Vec::new();
        for name in [
            0xb71, 0xb44, 0xbc0, 0xb90, 0x3000, 0xc11, 0xbe2, 0xbd0, 0x8037,
        ] {
            enables.push((name, device.is_enabled(name)));
        }
        device.active_texture(0);
        let texture0 = device.get_integer(0x8069, 1)[0] as u32;
        device.active_texture(1);
        let texture1 = device.get_integer(0x8069, 1)[0] as u32;
        device.bind_framebuffer(0x8d40, 0);
        device.viewport(0, 0, self.width as i32, self.height as i32);
        device.depth_mask(false);
        device.color_mask(true, true, true, true);
        device.polygon_mode(0x408, 0x1b02);
        for (name, _) in &enables {
            device.disable(*name);
        }
        device.use_program(self.program);
        device.uniform1i(self.raw_uniform, 0);
        device.uniform1i(self.table_uniform, 1);
        let warp_active = self.underwater_warp > 0.0 && self.width > 0 && self.height > 0;
        if self.warp_uniform >= 0 {
            if warp_active {
                let aspect = (self.width as f32) / (self.height as f32);
                let warp_x = (self.underwater_warp / 256.0).min(0.2);
                let warp_y = (warp_x * aspect).min(0.2);
                device.uniform4f(
                    self.warp_uniform,
                    warp_x,
                    warp_y,
                    1.0 / aspect,
                    self.underwater_time as f32,
                );
            } else {
                device.uniform4f(self.warp_uniform, 0.0, 0.0, 1.0, 0.0);
            }
        }
        device.bind_texture(self.table);
        device.active_texture(0);
        let filter = if warp_active { 0x2601 } else { 0x2600 };
        let colors: Vec<(u32, u32)> = self.colors.iter().map(|(a, b)| (*a, *b)).collect();
        for (draw_buffer, color) in colors {
            device.draw_buffer(draw_buffer);
            device.bind_texture(color);
            if warp_active {
                device.tex_parameteri(0x2801, filter);
                device.tex_parameteri(0x2800, filter);
            }
            device.begin(7);
            device.texcoord2f(0.0, 0.0);
            device.vertex4f(-1.0, -1.0, 0.0, 1.0);
            device.texcoord2f(1.0, 0.0);
            device.vertex4f(1.0, -1.0, 0.0, 1.0);
            device.texcoord2f(1.0, 1.0);
            device.vertex4f(1.0, 1.0, 0.0, 1.0);
            device.texcoord2f(0.0, 1.0);
            device.vertex4f(-1.0, 1.0, 0.0, 1.0);
            device.end();
            if warp_active {
                device.tex_parameteri(0x2801, 0x2600);
                device.tex_parameteri(0x2800, 0x2600);
            }
        }
        device.bind_texture(texture0);
        device.active_texture(1);
        device.bind_texture(texture1);
        device.active_texture(active.wrapping_sub(0x84c0));
        device.use_program(old_program);
        device.depth_mask(depth_mask != 0);
        device.color_mask(
            color_mask[0] != 0,
            color_mask[1] != 0,
            color_mask[2] != 0,
            color_mask[3] != 0,
        );
        device.polygon_mode(0x404, modes[0] as u32);
        device.polygon_mode(0x405, modes[1] as u32);
        device.viewport(viewport[0], viewport[1], viewport[2], viewport[3]);
        for (name, enabled) in enables {
            if enabled {
                device.enable(name);
            } else {
                device.disable(name);
            }
        }
        device.draw_buffer(buffer);
        device.read_buffer(buffer);
    }

    /// `restore` in `render/gl/output-gamma.ts` (copy linear buffers
    /// back to the window targets).
    pub fn restore(&self, device: &mut dyn GlDevice, buffer: u32) {
        let colors: Vec<(u32, u32)> = self.colors.iter().map(|(a, b)| (*a, *b)).collect();
        for (draw_buffer, color) in colors {
            device.bind_framebuffer(0x8ca8, self.target);
            device.framebuffer_texture2d(0x8ca8, 0x8ce0, 0xde1, color, 0);
            device.read_buffer(0x8ce0);
            device.bind_framebuffer(0x8ca9, 0);
            device.draw_buffer(draw_buffer);
            self.blit(device, self.width, self.height, self.mask);
        }
        device.bind_framebuffer(0x8d40, 0);
        device.draw_buffer(buffer);
        device.read_buffer(buffer);
    }

    /// `close` in `render/gl/output-gamma.ts`.
    pub fn close(&mut self, device: &mut dyn GlDevice) {
        device.bind_framebuffer(0x8d40, 0);
        let colors: Vec<u32> = self.colors.values().copied().collect();
        if !colors.is_empty() {
            device.delete_textures(&colors);
        }
        self.colors.clear();
        device.delete_textures(&[self.depth]);
        device.delete_textures(&[self.table]);
        device.delete_framebuffers(&[self.target]);
        device.delete_program(self.program);
    }
}
