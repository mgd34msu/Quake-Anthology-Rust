// SPDX-License-Identifier: GPL-2.0-or-later
//! CPU raster path + GL stub.
//! Port of `src/render/` CPU backend (WebGL-equivalent semantics).

#[derive(Clone, Debug, PartialEq)]
pub struct Framebuffer {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u32>,
}

impl Framebuffer {
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            pixels: vec![0u32; (width * height) as usize],
        }
    }

    pub fn clear(&mut self, color: u32) {
        for pixel in self.pixels.iter_mut() {
            *pixel = color;
        }
    }

    pub fn set_pixel(&mut self, x: u32, y: u32, color: u32) {
        if x < self.width && y < self.height {
            self.pixels[(y * self.width + x) as usize] = color;
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GlCapability {
    DesktopGl,
    WebGl,
    Unavailable,
}

pub fn gl_capability(has_gl: bool) -> GlCapability {
    if has_gl {
        GlCapability::DesktopGl
    } else {
        GlCapability::Unavailable
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clears_and_sets() {
        let mut framebuffer = Framebuffer::new(10, 10);
        framebuffer.clear(0xFF000000);
        framebuffer.set_pixel(5, 5, 0xFFFF0000);
        assert_eq!(framebuffer.pixels[55], 0xFFFF0000);
        assert_eq!(gl_capability(true), GlCapability::DesktopGl);
    }
}

/// Draws one triangle (filled) with barycentric coverage.
pub fn draw_triangle(
    framebuffer: &mut Framebuffer,
    a: (i32, i32),
    b: (i32, i32),
    c: (i32, i32),
    color: u32,
) {
    let min_x = a.0.min(b.0).min(c.0);
    let max_x = a.0.max(b.0).max(c.0);
    let min_y = a.1.min(b.1).min(c.1);
    let max_y = a.1.max(b.1).max(c.1);
    for y in min_y..=max_y {
        for x in min_x..=max_x {
            // Barycentric test in integer form.
            let area = (b.0 - a.0) * (c.1 - a.1) - (c.0 - a.0) * (b.1 - a.1);
            if area == 0 {
                return;
            }
            let w0 = (b.0 - x) * (c.1 - y) - (c.0 - x) * (b.1 - y);
            let w1 = (c.0 - x) * (a.1 - y) - (a.0 - x) * (c.1 - y);
            let w2 = area - w0 - w1;
            if (w0 >= 0 && w1 >= 0 && w2 >= 0) || (w0 <= 0 && w1 <= 0 && w2 <= 0) {
                framebuffer.set_pixel(x.max(0) as u32, y.max(0) as u32, color);
            }
        }
    }
}

/// `glDrawArrays(GL_TRIANGLES, 0, count)` CPU stub.
/// Validates the vertex count is a whole triangle and returns the count.
pub fn gl_draw_arrays(count: i32) -> Result<u32, String> {
    if count < 0 {
        return Err("negative draw count".to_string());
    }
    if count % 3 != 0 {
        return Err("draw count not a whole triangle".to_string());
    }
    Ok((count / 3) as u32)
}

/// Full-screen triangle vertices in clip space.
pub fn post_triangle_vertices() -> [[f32; 2]; 3] {
    [[-1.0, -1.0], [3.0, -1.0], [-1.0, 3.0]]
}

#[cfg(test)]
mod gl_stub_tests {
    use super::*;

    #[test]
    fn draw_arrays_validates_count() {
        assert_eq!(gl_draw_arrays(3).unwrap(), 1);
        assert!(gl_draw_arrays(4).is_err());
        assert_eq!(post_triangle_vertices()[1], [3.0, -1.0]);
    }
}
