// SPDX-License-Identifier: GPL-2.0-or-later
//! OpenGL backend stub.
//! Port of `src/platform/gl.ts` (state subset, no FFI yet).

#[derive(Clone, Debug, PartialEq)]
pub struct GlState {
    pub viewport: [i32; 4],
    pub clear_color: [f32; 4],
    pub clear_depth: f64,
    pub enabled: Vec<u32>,
}

impl Default for GlState {
    fn default() -> Self {
        Self {
            viewport: [0, 0, 0, 0],
            clear_color: [0.0, 0.0, 0.0, 0.0],
            clear_depth: 1.0,
            enabled: Vec::new(),
        }
    }
}

pub struct GlStub {
    pub state: GlState,
    pub available: bool,
}

impl GlStub {
    pub fn new(available: bool) -> Self {
        Self {
            state: GlState::default(),
            available,
        }
    }

    pub fn set_viewport(&mut self, x: i32, y: i32, width: i32, height: i32) -> Result<(), String> {
        if !self.available {
            return Err("OpenGL is unavailable".to_string());
        }
        self.state.viewport = [x, y, width, height];
        Ok(())
    }

    pub fn set_clear_color(&mut self, r: f32, g: f32, b: f32, a: f32) -> Result<(), String> {
        if !self.available {
            return Err("OpenGL is unavailable".to_string());
        }
        self.state.clear_color = [r, g, b, a];
        Ok(())
    }

    pub fn draw_clear(&mut self, framebuffer: &mut crate::raster::Framebuffer) -> Result<(), String> {
        if !self.available {
            return Err("OpenGL is unavailable".to_string());
        }
        let color = ((self.state.clear_color[0] as u8 as u32) << 0)
            | ((self.state.clear_color[1] as u8 as u32) << 8)
            | ((self.state.clear_color[2] as u8 as u32) << 16);
        framebuffer.clear(color);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sets_viewport_when_available() {
        let mut gl = GlStub::new(true);
        gl.set_viewport(0, 0, 800, 600).unwrap();
        assert_eq!(gl.state.viewport, [0, 0, 800, 600]);
    }

    #[test]
    fn fails_closed_when_unavailable() {
        let mut gl = GlStub::new(false);
        assert!(gl.set_viewport(0, 0, 800, 600).is_err());
    }
}
