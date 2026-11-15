// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 character presentation kernels. Pure core of
//! `src/content/q3/foundation/presentation.ts`.

/// Powerup bits (PW_*).
pub const PW_HASTE: i32 = 1;
pub const PW_INVIS: i32 = 3;
pub const PW_QUAD: i32 = 4;
pub const PW_REGEN: i32 = 5;
/// Render flag base.
pub const RENDER_FLAGS_BASE: i32 = 0x80;
/// Personal model flag.
pub const RENDER_PERSONAL: i32 = 2;
/// Shadow plane flag.
pub const RENDER_SHADOW_PLANE: i32 = 0x40;
/// Haste speed scale.
pub const HASTE_SPEED: f64 = 1.5;
/// Legs idle animation.
pub const LEGS_IDLE: i32 = 22;
/// Legs turn animation.
pub const LEGS_TURN: i32 = 23;
/// Animation toggle bit.
pub const ANIMATION_TOGGLE_BIT: i32 = 128;

/// Speed scale from powerups: haste gives 1.5.
pub fn speed_scale(powerups: i32) -> f64 {
    if (powerups >> PW_HASTE) & 1 == 1 {
        HASTE_SPEED
    } else {
        1.0
    }
}

/// Legs animation: yawing idle becomes turn.
pub fn legs_animation(yawing: bool, legs: i32) -> i32 {
    if yawing && (legs & !ANIMATION_TOGGLE_BIT) == LEGS_IDLE {
        LEGS_TURN
    } else {
        legs
    }
}

/// Render flags: 0x80 | personal 2 | shadow-plane 0x40.
pub fn render_flags(personal_model: bool, shadow_plane: bool) -> i32 {
    let mut flags = RENDER_FLAGS_BASE;
    if personal_model {
        flags |= RENDER_PERSONAL;
    }
    if shadow_plane {
        flags |= RENDER_SHADOW_PLANE;
    }
    flags
}

/// Invisibility pass replaces all passes.
pub fn invisibility_solo(powerups: i32) -> bool {
    (powerups >> PW_INVIS) & 1 == 1
}

/// Regen blink phase: true when (time/100) % 10 == 1.
pub fn regen_blink(time_ms: i64) -> bool {
    (time_ms / 100) % 10 == 1
}

/// Quad pass shader: blueflag for red team, quad otherwise.
pub fn quad_shader(red_team: bool) -> &'static str {
    if red_team {
        "powerups/blueflag"
    } else {
        "powerups/quad"
    }
}

#[cfg(test)]
mod q3_presentation_tests {
    use super::*;

    #[test]
    fn flags_and_passes() {
        assert_eq!(speed_scale(1 << PW_HASTE), 1.5);
        assert_eq!(speed_scale(0), 1.0);
        assert_eq!(legs_animation(true, LEGS_IDLE), LEGS_TURN);
        assert_eq!(
            legs_animation(true, LEGS_IDLE + ANIMATION_TOGGLE_BIT),
            LEGS_TURN
        );
        assert_eq!(legs_animation(false, LEGS_IDLE), LEGS_IDLE);
        assert_eq!(legs_animation(true, LEGS_TURN), LEGS_TURN);
        assert_eq!(render_flags(false, false), 0x80);
        assert_eq!(render_flags(true, false), 0x82);
        assert_eq!(render_flags(false, true), 0xC0);
        assert_eq!(render_flags(true, true), 0xC2);
        assert!(invisibility_solo(1 << PW_INVIS));
        assert!(!invisibility_solo(0));
        assert!(regen_blink(100));
        assert!(!regen_blink(200));
        assert!(!regen_blink(1000));
        assert_eq!(quad_shader(true), "powerups/blueflag");
        assert_eq!(quad_shader(false), "powerups/quad");
    }
}
