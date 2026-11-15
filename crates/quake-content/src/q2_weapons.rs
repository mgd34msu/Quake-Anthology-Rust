// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 weapon shared kernels. Port of `src/content/q2/foundation/weapons/damage.ts`,
//! `projection.ts`, `turn.ts`, and the constants in `types.ts`.

/// Weapon damage multiplier: quad x4, double x2 (suppressed when quad is
/// active and noStackDouble), source multiplier (default 1).
pub fn q2_weapon_damage_multiplier(
    quad_until: f64,
    double_until: f64,
    no_stack_double: bool,
    source_multiplier: Option<f64>,
    now: f64,
) -> f64 {
    let quad = quad_until > now;
    (if quad { 4.0 } else { 1.0 })
        * if double_until > now && !(quad && no_stack_double) {
            2.0
        } else {
            1.0
        }
        * source_multiplier.unwrap_or(1.0)
}

/// Damage-test mask constants.
pub const SHOT_MASK: i64 = 1 | 2 | 0x2000000 | 0x4000000;
pub const PLAYER_CONTENTS: i64 = 0x40000000;
pub const PROJECTILE_MASK: i64 = SHOT_MASK | PLAYER_CONTENTS | 0x4000;
pub const WATER_MASK: i64 = 8 | 16 | 32;

/// Actor shot mask: classic fixed, rerelease depends on playersCollide.
pub fn q2_actor_shot_mask(rerelease: bool, players_collide: bool) -> i64 {
    if !rerelease {
        SHOT_MASK
    } else if players_collide {
        PROJECTILE_MASK
    } else {
        PROJECTILE_MASK & !PLAYER_CONTENTS
    }
}

/// Rerelease projection trace mask: shot mask without the 0x4000000 bit.
pub fn projection_mask(rerelease: bool, players_collide: bool) -> i64 {
    q2_actor_shot_mask(rerelease, players_collide) & !0x4000000
}

/// `projectileMask`: classic shot mask, rerelease with player contents.
pub fn projectile_mask(rerelease: bool) -> i64 {
    q2_actor_shot_mask(rerelease, true)
}

/// Projection close check: non-q1 copper hit within 128 units aims forward.
pub fn projection_close(is_q1: bool, contents: i64, fraction: f64) -> bool {
    !is_q1 && (contents & (0x2000000 | PLAYER_CONTENTS) != 0) && fraction * 8192.0 < 128.0
}

/// MOD table (means of death).
pub fn mod_value(name: &str) -> Option<i32> {
    Some(match name {
        "blaster" => 1,
        "shotgun" => 2,
        "supershotgun" => 3,
        "machinegun" => 4,
        "chaingun" => 5,
        "grenade" => 6,
        "grenadeSplash" => 7,
        "rocket" => 8,
        "rocketSplash" => 9,
        "hyperblaster" => 10,
        "railgun" => 11,
        "bfgLaser" => 12,
        "bfgBlast" => 13,
        "bfgEffect" => 14,
        "handGrenade" => 15,
        "handGrenadeSplash" => 16,
        "heldGrenade" => 24,
        "hit" => 32,
        _ => return None,
    })
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WeaponTurnState {
    pub buttons: i32,
    pub latched_buttons: i32,
    pub weapon_thunk: bool,
}

/// Latch: latched |= buttons & ~buttons, then store current buttons.
pub fn latch_weapon_buttons(state: &mut WeaponTurnState, buttons: i32) {
    state.latched_buttons |= buttons & !state.buttons;
    state.buttons = buttons;
}

/// Early turn: latched attack bit ticks once per press.
pub fn early_weapon_turn(state: &mut WeaponTurnState) -> Option<bool> {
    if state.latched_buttons & 1 != 0 && !state.weapon_thunk {
        state.weapon_thunk = true;
        Some(true)
    } else {
        None
    }
}

/// Begin turn: allowed runs the tick with the latched bit; otherwise the
/// thunk flag clears.
pub fn begin_weapon_turn(state: &mut WeaponTurnState, allowed: bool) -> Option<bool> {
    if allowed && !state.weapon_thunk {
        Some(state.latched_buttons & 1 != 0)
    } else {
        state.weapon_thunk = false;
        None
    }
}

/// Projection start for one hand: forward/right offsets, side by hand.
#[allow(clippy::too_many_arguments)]
pub fn projection_start(
    origin: [f64; 3],
    forward: [f64; 3],
    right: [f64; 3],
    up: [f64; 3],
    offset: [f64; 3],
    hand: &str,
    view_height: f64,
    classic: bool,
) -> [f64; 3] {
    let side = match hand {
        "left" => -offset[1],
        "center" => 0.0,
        _ => offset[1],
    };
    if classic {
        [
            origin[0] + forward[0] * offset[0] + right[0] * side,
            origin[1] + forward[1] * offset[0] + right[1] * side,
            origin[2] + forward[2] * offset[0] + right[2] * side + view_height + offset[2],
        ]
    } else {
        [
            origin[0] + forward[0] * offset[0] + right[0] * side + up[0] * offset[2],
            origin[1] + forward[1] * offset[0] + right[1] * side + up[1] * offset[2],
            origin[2] + forward[2] * offset[0] + right[2] * side + up[2] * offset[2] + view_height,
        ]
    }
}

#[cfg(test)]
mod weapon_tests {
    use super::*;

    #[test]
    fn multiplier_cases() {
        assert!((q2_weapon_damage_multiplier(0.0, 0.0, false, None, 1.0) - 1.0).abs() < 1e-9);
        assert!((q2_weapon_damage_multiplier(10.0, 0.0, false, None, 1.0) - 4.0).abs() < 1e-9);
        assert!((q2_weapon_damage_multiplier(0.0, 10.0, false, None, 1.0) - 2.0).abs() < 1e-9);
        assert!((q2_weapon_damage_multiplier(10.0, 10.0, true, None, 1.0) - 4.0).abs() < 1e-9);
        assert!((q2_weapon_damage_multiplier(10.0, 10.0, false, None, 1.0) - 8.0).abs() < 1e-9);
        assert!(
            (q2_weapon_damage_multiplier(10.0, 10.0, false, Some(1.5), 1.0) - 12.0).abs() < 1e-9
        );
    }

    #[test]
    fn mask_mod_cases() {
        assert_eq!(SHOT_MASK, 1 | 2 | 0x2000000 | 0x4000000);
        assert_eq!(PROJECTILE_MASK & !PLAYER_CONTENTS, SHOT_MASK | 0x4000);
        assert_eq!(q2_actor_shot_mask(false, true), SHOT_MASK);
        assert_eq!(q2_actor_shot_mask(true, true), PROJECTILE_MASK);
        assert_eq!(
            q2_actor_shot_mask(true, false),
            PROJECTILE_MASK & !PLAYER_CONTENTS
        );
        assert_eq!(projection_mask(true, true), PROJECTILE_MASK & !0x4000000);
        assert_eq!(projectile_mask(false), 0x6000003);
        assert_eq!(projectile_mask(true), 0x46004003);
        assert!(projection_close(false, 0x2000000, 0.01));
        assert!(!projection_close(true, 0x2000000, 0.01));
        assert!(!projection_close(false, 0, 0.01));
        assert!(!projection_close(false, 0x2000000, 0.02));
        assert_eq!(mod_value("railgun"), Some(11));
        assert_eq!(mod_value("hit"), Some(32));
        assert_eq!(mod_value("nope"), None);
        assert_eq!(WATER_MASK, 56);
    }

    #[test]
    fn turn_cases() {
        let mut state = WeaponTurnState::default();
        latch_weapon_buttons(&mut state, 1);
        assert_eq!(state.latched_buttons, 1);
        latch_weapon_buttons(&mut state, 1);
        assert_eq!(state.latched_buttons, 1);
        assert_eq!(early_weapon_turn(&mut state), Some(true));
        assert_eq!(early_weapon_turn(&mut state), None);
        latch_weapon_buttons(&mut state, 0);
        state.weapon_thunk = false;
        assert_eq!(begin_weapon_turn(&mut state, true), Some(true));
        assert_eq!(begin_weapon_turn(&mut state, false), None);
        let start = projection_start(
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, -1.0, 0.0],
            [0.0, 0.0, 1.0],
            [24.0, 8.0, -6.0],
            "right",
            10.0,
            true,
        );
        assert_eq!(start, [24.0, -8.0, 4.0]);
    }
}
