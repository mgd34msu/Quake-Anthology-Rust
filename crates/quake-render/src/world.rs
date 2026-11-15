// SPDX-License-Identifier: GPL-2.0-or-later
//! World view surface helpers (`render/scene/world.ts`).
//! Copyright (C) 1996-2005 Id Software, Inc. GPL-2.0-or-later.
//!
//! Small contract helpers the world port lands on first: the default
//! light styles tables, the index accessor, and the Q3 lightmap packing.
//! The full `WorldScene` visibility/surface emission is staged — the
//! world contracts (DecodedWorld) live in q12_common and the world data
//! decoders land next.

use crate::materials::lighting::{Q2LightStyle, SurfaceDynamicLight};

/// `worldAt` in `render/scene/world.ts`.
pub fn world_at<T>(items: &[T], index: usize) -> Result<&T, String> {
    items
        .get(index)
        .ok_or_else(|| format!("Scene world index {index} outside {}", items.len()))
}

/// `q1DefaultStyles` in `render/scene/world.ts`.
pub fn q1_default_styles() -> Vec<f64> {
    vec![256.0; 256]
}

/// `q2DefaultStyles` in `render/scene/world.ts`.
pub fn q2_default_styles() -> Vec<Q2LightStyle> {
    (0..256)
        .map(|_| Q2LightStyle {
            rgb: crate::vmath::Vec3f64 {
                x: 1.0,
                y: 1.0,
                z: 1.0,
            },
            white: 3.0,
        })
        .collect()
}

/// `q3Lightmap` in `render/scene/world.ts`: 128x128 RGB with a bit shift,
/// then a max-capping normalize to 0..=255.
pub fn q3_lightmap(bytes: &[u8], shift: i64) -> Result<Vec<u8>, String> {
    if bytes.len() != 128 * 128 * 3 {
        return Err("Q3 lightmap must contain 128x128 RGB samples".to_string());
    }
    let mut pixels = vec![0u8; 128 * 128 * 4];
    for pixel in 0..128 * 128 {
        let mut r = (i64::from(bytes[pixel * 3]) << shift) as f64;
        let mut g = (i64::from(bytes[pixel * 3 + 1]) << shift) as f64;
        let mut b = (i64::from(bytes[pixel * 3 + 2]) << shift) as f64;
        let maximum = r.max(g).max(b);
        if maximum > 255.0 {
            r = (r * 255.0 / maximum).trunc();
            g = (g * 255.0 / maximum).trunc();
            b = (b * 255.0 / maximum).trunc();
        }
        let out = pixel * 4;
        pixels[out] = r as u8;
        pixels[out + 1] = g as u8;
        pixels[out + 2] = b as u8;
        pixels[out + 3] = 255;
    }
    Ok(pixels)
}

/// `WorldSurfaceAdmission` in `render/scene/world.ts`: the shared context
/// between the world-operation and view passes of one accepted view.
pub struct WorldSurfaceAdmission {
    pub view_is_source_order: bool,
    pub world_operations: Vec<()>,
    pub submitted_surfaces: Vec<usize>,
    pub world_visibility_empty_count: usize,
}

/// `createWorldSurfaceAdmission` in `render/scene/world.ts`.
pub fn create_world_surface_admission() -> WorldSurfaceAdmission {
    WorldSurfaceAdmission {
        view_is_source_order: true,
        world_operations: Vec::new(),
        submitted_surfaces: Vec::new(),
        world_visibility_empty_count: 0,
    }
}

/// `WorldScene.fragmentLights` in `render/scene/world.ts`: one modulate
/// application across all lights, with the shadow-only filter
/// (cones and projected lights).
pub fn fragment_lights(
    lights: &[crate::shadows::Q2FragmentLight],
    modulate: f64,
    shadow_only: bool,
) -> Vec<crate::shadows::Q2FragmentLight> {
    lights
        .iter()
        .filter(|light| {
            !shadow_only
                || light.cone.is_some()
                || !matches!(light.shadow, crate::shadows::Q2ShadowKind::None)
        })
        .map(|light| crate::shadows::Q2FragmentLight {
            origin: light.origin,
            radius: light.radius,
            scale: light.scale * modulate,
            cone: light.cone,
            shadow: light.shadow,
        })
        .collect()
}

#[cfg(test)]
mod tests;
