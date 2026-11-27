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
