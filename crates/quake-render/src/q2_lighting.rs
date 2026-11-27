// SPDX-License-Identifier: GPL-2.0-or-later
//! Dynamic light contributions (`materials/q2-lighting.ts`): q2repro's
//! calc_dynamic_lights through the reference port.

use crate::lighting::{Q2Cone, Q2FragmentLight};
use crate::vmath::Vec3f64;

/// `DynamicLightSample` in `materials/q2-lighting.ts`: the
/// `Q2FragmentLight` without `shadow` (TS `Omit<Q2FragmentLight, "shadow">`).
#[derive(Clone, Debug, PartialEq)]
pub struct DynamicLightSample {
    pub origin: Vec3f64,
    pub radius: f64,
    /// A negative red channel retains Q2's fullbright sentinel.
    pub color: Vec3f64,
    pub scale: f64,
    pub cone: Option<Q2Cone>,
}

impl From<&Q2FragmentLight> for DynamicLightSample {
    fn from(light: &Q2FragmentLight) -> Self {
        DynamicLightSample {
            origin: light.origin,
            radius: light.radius,
            color: light.color,
            scale: light.scale,
            cone: light.cone.clone(),
        }
    }
}

impl From<Q2FragmentLight> for DynamicLightSample {
    fn from(light: Q2FragmentLight) -> Self {
        DynamicLightSample {
            origin: light.origin,
            radius: light.radius,
            color: light.color,
            scale: light.scale,
            cone: light.cone,
        }
    }
}

/// `pointLightFalloff` in `materials/q2-lighting.ts`.
pub fn point_light_falloff(distance: f64, radius: f64) -> f64 {
    let effective_radius = radius + 64.0;
    ((effective_radius - distance - 64.0).max(0.0)) / effective_radius
}

/// `spotConeAttenuation` in `materials/q2-lighting.ts`.
pub fn spot_cone_attenuation(direction: Vec3f64, cone_direction: Vec3f64, cone_cos: f64) -> f64 {
    // Genuine -0/NaN quirks of the reference: `-(direction · coneDirection)`.
    let magnitude = -(direction.x * cone_direction.x
        + direction.y * cone_direction.y
        + direction.z * cone_direction.z);
    if cone_cos >= 1.0 {
        0.0
    } else {
        (1.0 - (1.0 - magnitude) * (1.0 / (1.0 - cone_cos))).max(0.0)
    }
}

/// `calcDynamicLightContribution` in `materials/q2-lighting.ts`.
pub fn calc_dynamic_light_contribution(
    light: &Q2FragmentLight,
    position: Vec3f64,
    normal: Vec3f64,
) -> Vec3f64 {
    let mut out = Vec3f64 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };
    calc_dynamic_light_contribution_into(&mut out, light, position, normal);
    out
}

/// `calcDynamicLightContributionInto` in `materials/q2-lighting.ts`.
/// Allocation-free form for per-fragment loops; identical arithmetic.
pub fn calc_dynamic_light_contribution_into(
    out: &mut Vec3f64,
    light: &Q2FragmentLight,
    position: Vec3f64,
    normal: Vec3f64,
) {
    // TS takes only the shadow-free `DynamicLightSample`; `Q2FragmentLight`
    // is that sample plus `shadow`, so everything below reads the sample.
    let light = DynamicLightSample::from(light);
    let light_x = if light.cone.is_some() {
        light.origin.x
    } else {
        light.origin.x + normal.x * 16.0
    };
    let light_y = if light.cone.is_some() {
        light.origin.y
    } else {
        light.origin.y + normal.y * 16.0
    };
    let light_z = if light.cone.is_some() {
        light.origin.z
    } else {
        light.origin.z + normal.z * 16.0
    };
    let delta_x = light_x - position.x;
    let delta_y = light_y - position.y;
    let delta_z = light_z - position.z;
    // Exact zero skips: falloff is zero beyond the radius, and the Lambert
    // term is zero when the unnormalized dot is negative beyond any rounding
    // the normalized dot could add.
    if light.scale.is_finite() {
        let radius = light.radius;
        if radius >= 0.0
            && delta_x * delta_x + delta_y * delta_y + delta_z * delta_z
                > radius * radius * (1.0 + 2f64.powf(-40.0))
        {
            out.x = 0.0;
            out.y = 0.0;
            out.z = 0.0;
            return;
        }
        if light.color.x >= 0.0 {
            let term_x = delta_x * normal.x;
            let term_y = delta_y * normal.y;
            let term_z = delta_z * normal.z;
            let dot = term_x + term_y + term_z;
            if dot < -(term_x.abs() + term_y.abs() + term_z.abs()) * 2f64.powf(-40.0) {
                out.x = 0.0;
                out.y = 0.0;
                out.z = 0.0;
                return;
            }
        }
    }
    let distance = (delta_x * delta_x + delta_y * delta_y + delta_z * delta_z).sqrt();
    let falloff = point_light_falloff(distance, light.radius);
    let inverse_distance = 1.0 / distance.max(1.0);
    let direction_x = delta_x * inverse_distance;
    let direction_y = delta_y * inverse_distance;
    let direction_z = delta_z * inverse_distance;
    // Point lights shift 16 units along the normal; negative red bypasses Lambert.
    let lambert = if light.color.x < 0.0 {
        1.0
    } else {
        (direction_x * normal.x + direction_y * normal.y + direction_z * normal.z).max(0.0)
    };
    let mut scale = falloff * lambert * light.scale;
    if let Some(cone) = &light.cone {
        scale *= spot_cone_attenuation(
            Vec3f64 {
                x: direction_x,
                y: direction_y,
                z: direction_z,
            },
            cone.direction,
            cone.cos_half_angle,
        );
    }
    out.x = light.color.x * scale;
    out.y = light.color.y * scale;
    out.z = light.color.z * scale;
}
