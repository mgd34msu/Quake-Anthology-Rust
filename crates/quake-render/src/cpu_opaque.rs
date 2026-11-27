// SPDX-License-Identifier: GPL-2.0-or-later
//! CPU opaque render state.
//! Port of `CPU_OPAQUE_STATE`/`CPU_OFFSET_DEPTH_BITS` from
//! `src/render/cpu/rasterizer.ts`.

/// CPU offset depth bits.
pub const CPU_OFFSET_DEPTH_BITS: u32 = 24;

/// Depth offset for CPU rasterizer.
pub fn cpu_depth_offset(depth: u32) -> u32 {
    depth >> CPU_OFFSET_DEPTH_BITS
}

/// Opaque state gate: depth must fit.
pub fn opaque_state_valid(depth: u32) -> bool {
    cpu_depth_offset(depth) == 0
}
