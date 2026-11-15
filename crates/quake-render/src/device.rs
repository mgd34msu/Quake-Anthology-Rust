// SPDX-License-Identifier: GPL-2.0-or-later
//! Renderer device surface.
//! Port of `src/render/device.ts` (subset).

use quake_contracts::math::Mat4;

#[derive(Debug, Clone, Default)]
pub struct RenderStats {
    pub frames: u64,
    pub visible_faces: u64,
    pub dropped_faces: u64,
}

/// Preferred `gl`, CPU fallback renders the same semantic scene
/// through a software path and reports whether it is doing so.
pub enum RenderDevice {
    Gl { dimensions: (u32, u32) },
    Cpu { dimensions: (u32, u32) },
    Null,
}

impl RenderDevice {
    pub fn dimensions(&self) -> (u32, u32) {
        match self {
            RenderDevice::Gl { dimensions } | RenderDevice::Cpu { dimensions } => *dimensions,
            RenderDevice::Null => (0, 0),
        }
    }

    pub fn is_cpu(&self) -> bool {
        matches!(self, RenderDevice::Cpu { .. })
    }

    pub fn identity_view() -> Mat4 {
        quake_core::math::identity_mat4()
    }
}

/// Headless device that discards draw calls (tests and dedicated).
pub struct NullDevice {
    stats: RenderStats,
}

impl NullDevice {
    pub fn new() -> Self {
        Self {
            stats: RenderStats::default(),
        }
    }

    pub fn stats(&self) -> &RenderStats {
        &self.stats
    }

    pub fn draw_visible_count(&mut self, count: u64) {
        self.stats.frames += 1;
        self.stats.visible_faces += count;
    }
}

impl Default for NullDevice {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn null_device_counts() {
        let mut device = NullDevice::new();
        device.draw_visible_count(10);
        assert_eq!(device.stats().frames, 1);
        assert_eq!(device.stats().visible_faces, 10);
    }

    #[test]
    fn identity_view() {
        let matrix = RenderDevice::identity_view();
        assert_eq!(matrix[0], 1.0);
        assert_eq!(matrix[5], 1.0);
    }
}
