// SPDX-License-Identifier: GPL-2.0-or-later
//! Per-object opacity compositing passes (depth clear, color/stencil
//! stencil capture, stencil redraw, deferred color composite).
//! Port of `src/render/gl/object-opacity.ts` (embedded sources, format
//! decisions and `GlObjectOpacity` FBO/copy/composite wiring through
//! [`GlDevice`]).

use crate::gl::GlDevice;
use crate::gl_programs::compile_program;

/// `vertex` in `render/gl/object-opacity.ts`.
pub const VERTEX_SHADER: &str = "#version 120
varying vec2 tc;
void main() { tc = gl_Vertex.xy * 0.5 + 0.5; gl_Position = gl_Vertex; }
";

/// `fragment` in `render/gl/object-opacity.ts`.
pub const FRAGMENT_SHADER: &str = "#version 120
uniform sampler2D backdrop;
uniform sampler2D result;
uniform float opacity;
varying vec2 tc;
void main() {
  vec4 b = texture2D(backdrop, tc);
  gl_FragColor = b + opacity * (texture2D(result, tc) - b);
}
";

/// `GlObjectOpacity` construction precision in
/// `render/gl/object-opacity.ts`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Precision {
    pub depth_bits: u32,
    pub stencil_bits: u32,
    pub color_bits: u32,
    pub alpha_bits: u32,
}

/// Color internal format decision shared with `gl/output-gamma.ts`.
pub fn color_internal_format(precision: Precision) -> u32 {
    if precision.alpha_bits > 0 {
        0x8058
    } else if precision.color_bits <= 16 {
        0x8d62
    } else {
        0x8051
    }
}

/// Depth internal format decision.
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

/// Depth format decision.
pub fn depth_format(precision: Precision) -> u32 {
    if precision.stencil_bits > 0 {
        0x84f9
    } else {
        0x1902
    }
}

/// Depth type decision.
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

/// Stencil attachment for the render-pass target decision.
pub fn stencil_attachment(precision: Precision) -> u32 {
    if precision.stencil_bits > 0 {
        0x821a
    } else {
        0x8d00
    }
}

/// Blit mask for the backdrop copy decision.
pub fn blit_mask(precision: Precision, index: usize) -> u32 {
    0x4000
        | (if index == 0 {
            0
        } else {
            0x100 | if precision.stencil_bits > 0 { 0x400 } else { 0 }
        })
}

/// `GlObjectOpacity` in `render/gl/object-opacity.ts`.
pub struct GlObjectOpacity {
    targets: [u32; 2],
    colors: [u32; 2],
    depth: u32,
    program: u32,
    backdrop_uniform: i32,
    result_uniform: i32,
    opacity_uniform: i32,
    precision: Precision,
    dimensions: String,
    active: bool,
}

impl GlObjectOpacity {
    /// `new GlObjectOpacity(context, gl, precision)` in TS.
    pub fn new(device: &mut dyn GlDevice, precision: Precision) -> Result<Self, String> {
        let targets = device.gen_framebuffers(2);
        let colors = device.gen_textures(2);
        let depths = device.gen_textures(1);
        if targets.contains(&0) || colors.contains(&0) || depths.contains(&0) {
            return Err("OpenGL opacity allocation failed".to_string());
        }
        let program = compile_program(device, VERTEX_SHADER, FRAGMENT_SHADER)?;
        let uniform = |device: &dyn GlDevice, name: &str| -> Result<i32, String> {
            let location = device.get_uniform_location(program, name);
            if location < 0 {
                return Err(format!("OpenGL opacity uniform missing: {name}"));
            }
            Ok(location)
        };
        let backdrop_uniform = uniform(device, "backdrop")?;
        let result_uniform = uniform(device, "result")?;
        let opacity_uniform = uniform(device, "opacity")?;
        Ok(GlObjectOpacity {
            targets: [targets[0], targets[1]],
            colors: [colors[0], colors[1]],
            depth: depths[0],
            program,
            backdrop_uniform,
            result_uniform,
            opacity_uniform,
            precision,
            dimensions: String::new(),
            active: false,
        })
    }

    /// Whether the opacity pass currently captures child draws.
    pub fn is_active(&self) -> bool {
        self.active
    }

    /// Program id for stream assertions.
    pub fn program_id(&self) -> u32 {
        self.program
    }

    /// `allocate` in `render/gl/object-opacity.ts` (color + depth
    /// storage sized like the default framebuffer).
    pub fn allocate(&mut self, device: &mut dyn GlDevice, width: u32, height: u32) {
        let attachment = if device.get_integer(0x8ca6, 1)[0] == 0 {
            0x1801
        } else {
            0x8d00
        };
        let floating =
            device.get_framebuffer_attachment_parameteriv(0x8ca9, attachment, 0x8211) == 0x1406;
        let dimensions = format!("{width}:{height}:{floating}");
        if dimensions == self.dimensions {
            return;
        }
        let active = device.get_integer(0x84e0, 1)[0];
        device.active_texture(0);
        let previous = device.get_integer(0x8069, 1)[0] as u32;
        let allocate = |device: &mut dyn GlDevice,
                        name: u32,
                        internal: u32,
                        format: u32,
                        data_type: u32,
                        width: u32,
                        height: u32| {
            device.bind_texture(name);
            device.tex_parameteri(0x2801, 0x2600);
            device.tex_parameteri(0x2800, 0x2600);
            device.tex_parameteri(0x2802, 0x812f);
            device.tex_parameteri(0x2803, 0x812f);
            device.tex_image2d(
                name,
                0,
                internal,
                width as i32,
                height as i32,
                format,
                data_type,
                false,
            );
        };
        let color_internal = color_internal_format(self.precision);
        for color in self.colors {
            allocate(device, color, color_internal, 0x1908, 0x1401, width, height);
        }
        allocate(
            device,
            self.depth,
            depth_internal(self.precision, floating),
            depth_format(self.precision),
            depth_type(self.precision, floating),
            width,
            height,
        );
        for index in 0..2 {
            device.bind_framebuffer(0x8d40, self.targets[index]);
            device.framebuffer_texture2d(0x8d40, 0x8ce0, 0xde1, self.colors[index], 0);
            if index == 1 {
                device.framebuffer_texture2d(
                    0x8d40,
                    stencil_attachment(self.precision),
                    0xde1,
                    self.depth,
                    0,
                );
            }
            device.draw_buffer(0x8ce0);
            device.read_buffer(0x8ce0);
            let _ = device.check_framebuffer_status(0x8d40);
        }
        device.bind_texture(previous);
        device.active_texture((active as u32).wrapping_sub(0x84c0));
        self.dimensions = dimensions;
    }

    /// `bind` in `render/gl/object-opacity.ts`: child draws render into
    /// the result target while the pass is active.
    pub fn bind(&mut self, device: &mut dyn GlDevice) -> bool {
        if !self.active {
            return false;
        }
        device.bind_framebuffer(0x8d40, self.targets[1]);
        device.draw_buffer(0x8ce0);
        device.read_buffer(0x8ce0);
        true
    }

    /// Backdrop copies + child-target binding, the first half of
    /// `draw` in `render/gl/object-opacity.ts`. The renderer invokes the
    /// child closure between [`begin_child`](Self::begin_child) and
    /// [`end_child`](Self::end_child) so its own borrow is released.
    pub fn copy_backdrops(
        &mut self,
        device: &mut dyn GlDevice,
        width: u32,
        height: u32,
    ) -> Result<(), String> {
        if self.active {
            return Err("Nested OpenGL object opacity is unsupported".to_string());
        }
        if device.get_integer(0x80a9, 1)[0] != 0 {
            return Err("Object opacity requires a single-sample framebuffer".to_string());
        }
        let destination = device.get_integer(0x8ca6, 1)[0] as u32;
        let draw_buffer = device.get_integer(0xc01, 1)[0] as u32;
        let clipped = device.is_enabled(0xc11);
        self.allocate(device, width, height);
        device.disable(0xc11);
        for index in 0..2 {
            device.bind_framebuffer(0x8ca8, destination);
            device.read_buffer(draw_buffer);
            device.bind_framebuffer(0x8ca9, self.targets[index]);
            device.draw_buffer(0x8ce0);
            device.blit_framebuffer(
                0,
                0,
                width as i32,
                height as i32,
                0,
                0,
                width as i32,
                height as i32,
                blit_mask(self.precision, index),
                0x2600,
            );
        }
        let copy_error = device.get_error();
        if copy_error != 0 {
            return Err(format!(
                "OpenGL opacity backdrop copy failed: {copy_error:#x}"
            ));
        }
        if clipped {
            device.enable(0xc11);
        }
        Ok(())
    }

    /// Mark the pass active and bind the result target.
    pub fn begin_child(&mut self, device: &mut dyn GlDevice) {
        self.active = true;
        self.bind(device);
    }

    /// Mark the pass inactive (child draws finished).
    pub fn end_child(&mut self) {
        self.active = false;
    }

    /// Composite the captured result over the backdrop (`composite` in
    /// `render/gl/object-opacity.ts`).
    pub fn composite(
        &mut self,
        device: &mut dyn GlDevice,
        opacity: f32,
        width: u32,
        height: u32,
        viewport: [i32; 4],
        scissor: [i32; 4],
        clipped: bool,
    ) {
        let old_program = device.get_integer(0x8b8d, 1)[0] as u32;
        let active = device.get_integer(0x84e0, 1)[0];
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
        device.viewport(0, 0, width as i32, height as i32);
        device.depth_mask(false);
        device.color_mask(true, true, true, true);
        device.polygon_mode(0x408, 0x1b02);
        for (name, _) in &enables {
            device.disable(*name);
        }
        let x = (0i64)
            .max(viewport[0] as i64)
            .max(if clipped { scissor[0] as i64 } else { 0 });
        let y = (0i64)
            .max(viewport[1] as i64)
            .max(if clipped { scissor[1] as i64 } else { 0 });
        let right = (width as i64)
            .min(viewport[0] as i64 + viewport[2] as i64)
            .min(if clipped {
                scissor[0] as i64 + scissor[2] as i64
            } else {
                width as i64
            });
        let top = (height as i64)
            .min(viewport[1] as i64 + viewport[3] as i64)
            .min(if clipped {
                scissor[1] as i64 + scissor[3] as i64
            } else {
                height as i64
            });
        device.enable(0xc11);
        device.scissor(
            x as i32,
            y as i32,
            (right - x).max(0) as i32,
            (top - y).max(0) as i32,
        );
        device.use_program(self.program);
        device.uniform1i(self.backdrop_uniform, 0);
        device.uniform1i(self.result_uniform, 1);
        device.uniform1f(self.opacity_uniform, opacity);
        device.bind_texture(self.colors[1]);
        device.active_texture(0);
        device.bind_texture(self.colors[0]);
        device.begin(7);
        device.vertex4f(-1.0, -1.0, 0.0, 1.0);
        device.vertex4f(1.0, -1.0, 0.0, 1.0);
        device.vertex4f(1.0, 1.0, 0.0, 1.0);
        device.vertex4f(-1.0, 1.0, 0.0, 1.0);
        device.end();
        device.bind_texture(texture0);
        device.active_texture(1);
        device.bind_texture(texture1);
        device.active_texture((active as u32).wrapping_sub(0x84c0));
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
        device.scissor(scissor[0], scissor[1], scissor[2], scissor[3]);
        for (name, enabled) in enables {
            if enabled {
                device.enable(name);
            } else {
                device.disable(name);
            }
        }
    }

    /// `destroy` in `render/gl/object-opacity.ts`.
    pub fn destroy(&mut self, device: &mut dyn GlDevice) {
        device.delete_framebuffers(&self.targets);
        device.delete_textures(&self.colors);
        device.delete_textures(&[self.depth]);
        device.delete_program(self.program);
    }
}
