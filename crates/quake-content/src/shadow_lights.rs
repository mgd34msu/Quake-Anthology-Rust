// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 shadow light kernels and execution.
//! Port of `src/content/q2/foundation/shadow-lights.ts`
//! (`dynamic_light_use`, `spawnQ2ShadowLight`, `emitQ2ShadowLight`,
//! `emitQ2ShadowLights`). Entity/host wiring stays with the simulation:
//! execution returns the flag/body/link/use writes and the `dynamic-light`
//! payload for the host to apply and emit. The field-driven execution is
//! shared with `q2_foundation_lights` so the two ports cannot diverge.

/// Visible unless the server flag's low bit is set.
pub fn shadow_light_visible(server_flags: i32) -> bool {
    server_flags & 1 == 0
}

/// Toggle flag state after a dynamic light use.
pub fn toggled_visible(server_flags: i32) -> bool {
    (server_flags ^ 1) & 1 == 0
}

/// Unpack the packed skin color; zero is white.
pub fn unpack_skin_color(packed: u64) -> (f64, f64, f64) {
    if packed == 0 {
        (1.0, 1.0, 1.0)
    } else {
        (
            ((packed >> 24) & 255) as f64 / 255.0,
            ((packed >> 16) & 255) as f64 / 255.0,
            ((packed >> 8) & 255) as f64 / 255.0,
        )
    }
}

/// Cone half-angle cosine in radians for a cone angle in degrees.
pub fn cone_cos_half_angle(cone_degrees: f64) -> f64 {
    (cone_degrees * std::f64::consts::PI / 180.0).cos()
}

/// Spawn-time render flag for shadow lights with a positive radius.
pub const SHADOW_LIGHT_RENDER_FLAG: i32 = 1 << 14;

/// Field defaults: intensity 1, lightstyle -1, cone angle 45.
pub const DEFAULT_INTENSITY: f64 = 1.0;
pub const DEFAULT_LIGHTSTYLE: i64 = -1;
pub const DEFAULT_CONE_DEGREES: f64 = 45.0;

// ---------------------------------------------------------------------------
// Shadow-light execution (`foundation/shadow-lights.ts`). Shared with
// `q2_foundation_lights`: one implementation of spawn/use/emit.
// ---------------------------------------------------------------------------

pub use crate::q2_foundation_lights::{
    DynamicLightUseExec, Q2ShadowLightState, ShadowCone, ShadowLightEntity, ShadowLightSpawnExec,
};

/// `spawnQ2ShadowLight`: `shadowlightradius > 0` stamps render flags,
/// zeroes bounds, and links; `targetname` installs the use; spawnflag 1
/// toggles visibility.
pub fn spawn_q2_shadow_light(entity: &ShadowLightEntity) -> ShadowLightSpawnExec {
    crate::q2_foundation_lights::spawn_q2_shadow_light(entity)
}

/// `dynamic_light_use`: toggles flag 1, recomputes visibility, re-emits.
pub fn dynamic_light_use(
    entity: &ShadowLightEntity,
    entities: &[ShadowLightEntity],
) -> DynamicLightUseExec {
    crate::q2_foundation_lights::dynamic_light_use(entity, entities)
}

/// `emitQ2ShadowLight`: build the `dynamic-light` payload, resolving the
/// cone target and `shadowlightstyletarget` style entity by targetname.
pub fn emit_q2_shadow_light(
    entity: &ShadowLightEntity,
    entities: &[ShadowLightEntity],
) -> Q2ShadowLightState {
    crate::q2_foundation_lights::emit_q2_shadow_light(entity, entities)
}

/// `emitQ2ShadowLights`: emit every `dynamic_light` entity, in order.
pub fn emit_q2_shadow_lights(entities: &[ShadowLightEntity]) -> Vec<Q2ShadowLightState> {
    crate::q2_foundation_lights::emit_q2_shadow_lights(entities)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visibility_toggles() {
        assert!(shadow_light_visible(0));
        assert!(!shadow_light_visible(1));
        assert!(shadow_light_visible(2));
        assert!(toggled_visible(0) == false);
        assert!(shadow_light_visible(1 ^ 1));
    }

    #[test]
    fn skin_colors() {
        assert_eq!(unpack_skin_color(0), (1.0, 1.0, 1.0));
        let (r, g, b) = unpack_skin_color(0xff8000 << 8);
        assert_eq!(r, 1.0);
        assert!((g - 128.0 / 255.0).abs() < 1e-12);
        assert_eq!(b, 0.0);
    }

    #[test]
    fn cone_cosine() {
        assert!((cone_cos_half_angle(0.0) - 1.0).abs() < 1e-12);
        assert!((cone_cos_half_angle(90.0)).abs() < 1e-12);
        assert!((cone_cos_half_angle(60.0) - 0.5).abs() < 1e-12);
    }

    #[test]
    fn field_defaults() {
        assert_eq!(DEFAULT_INTENSITY, 1.0);
        assert_eq!(DEFAULT_LIGHTSTYLE, -1);
        assert_eq!(DEFAULT_CONE_DEGREES, 45.0);
        assert_eq!(SHADOW_LIGHT_RENDER_FLAG, 16384);
    }
}
