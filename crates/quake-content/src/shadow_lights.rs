// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 shadow light kernels.
//! Port of the pure field rules of
//! `src/content/q2/foundation/shadow-lights.ts`
//! (`dynamic_light_use`, `spawnQ2ShadowLight`, `emitQ2ShadowLight`).
//! Entity/host wiring stays with the simulation.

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
