// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 rerelease world kernels. Pure core of
//! `src/content/q2/rerelease/world-text.ts`, `killbox.ts`, `fog.ts`,
//! `debug-shapes.ts`, and `checkpoint.ts`.

/// World-text glyph cap.
pub const WORLD_TEXT_GLYPHS: usize = 127;
/// World-text cell size multiplier.
pub const CELL_MULTIPLIER: f64 = 8.0;
/// World-text distance cull factor.
pub const DISTANCE_CULL_FACTOR: f64 = 0.004;
/// Kill-box damage.
pub const KILLBOX_DAMAGE: i32 = 100000;
/// Kill-box means: spawning 57, exact 21.
pub const KILLBOX_MEANS_SPAWN: i32 = 57;
pub const KILLBOX_MEANS: i32 = 21;
/// Kill-box damage flags.
pub const KILLBOX_FLAGS: i32 = 32;
/// Coop collision clipmask clear.
pub const CLIP_COOP_CLEAR: i32 = 0x40000000;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// World-text truncation and byte masking (charCode & 255).
pub fn world_text_bytes(text: &str) -> Vec<u8> {
    text.chars()
        .take(WORLD_TEXT_GLYPHS)
        .map(|c| (c as u32 & 0xff) as u8)
        .collect()
}

/// World-text cell size: size * 8.
pub fn cell_size(size: f64) -> f64 {
    size * CELL_MULTIPLIER
}

/// Billboard orientation when no angles are given.
pub fn billboard(angles: Option<[f64; 3]>) -> String {
    match angles {
        None => "billboard".to_string(),
        Some(_) => "fixed".to_string(),
    }
}

/// Debug lifetime: float seconds to unsigned milliseconds (wrapping).
pub fn debug_lifetime(seconds: f64) -> u32 {
    let millis = f(f(seconds) * 1000.0).trunc() as i64;
    millis as u32
}

/// Kill-box means by spawn state.
pub fn killbox_means(spawning: bool) -> i32 {
    if spawning {
        KILLBOX_MEANS_SPAWN
    } else {
        KILLBOX_MEANS
    }
}

/// Fog interpolation scalar.
pub fn fog_scalar(first: f64, last: f64, fraction: f64) -> f64 {
    first + (last - first) * fraction
}

/// Fog vector interpolation.
pub fn fog_vector(first: [f64; 3], last: [f64; 3], fraction: f64) -> [f64; 3] {
    [
        fog_scalar(first[0], last[0], fraction),
        fog_scalar(first[1], last[1], fraction),
        fog_scalar(first[2], last[2], fraction),
    ]
}

/// Fog field suffix for off states.
pub fn fog_suffix(off: bool) -> &'static str {
    if off {
        "_off"
    } else {
        ""
    }
}

#[cfg(test)]
mod q2_rerelease_world_tests {
    use super::*;

    #[test]
    fn world_text_and_debug() {
        let long = "a".repeat(200);
        assert_eq!(world_text_bytes(&long).len(), 127);
        assert_eq!(world_text_bytes("hi"), vec![b'h', b'i']);
        assert_eq!(world_text_bytes("é"), vec![0xe9]);
        assert_eq!(cell_size(2.0), 16.0);
        assert_eq!(DISTANCE_CULL_FACTOR, 0.004);
        assert_eq!(billboard(None), "billboard");
        assert_eq!(billboard(Some([0.0, 0.0, 0.0])), "fixed");
        assert_eq!(debug_lifetime(1.5), 1500);
        assert_eq!(debug_lifetime(0.0), 0);
        assert_eq!(debug_lifetime(-0.001), 4_294_967_295);
        assert_eq!(killbox_means(true), 57);
        assert_eq!(killbox_means(false), 21);
        assert_eq!(KILLBOX_DAMAGE, 100000);
        assert_eq!(KILLBOX_FLAGS, 32);
    }

    #[test]
    fn fog() {
        assert_eq!(fog_scalar(10.0, 20.0, 0.25), 12.5);
        assert_eq!(
            fog_vector([0.0, 0.0, 0.0], [10.0, 20.0, 30.0], 0.5),
            [5.0, 10.0, 15.0]
        );
        assert_eq!(fog_suffix(true), "_off");
        assert_eq!(fog_suffix(false), "");
    }
}
