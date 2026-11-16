// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 mine kernels. Pure core of
//! `src/content/q2/missionpacks/projectiles/mines.ts`: prox/tesla
//! lifetimes, damage, radii, and think gating.

/// Prox base damage.
pub const PROX_BASE_DAMAGE: i32 = 90;
/// Prox blast radius.
pub const PROX_RADIUS: i32 = 192;
/// Prox open scan radius.
pub const PROX_SCAN_RADIUS: i32 = 202;
/// Prox open frame target.
pub const PROX_OPEN_FRAME: i32 = 9;
/// Prox seek frame cycle.
pub const PROX_SEEK_FRAME: i32 = 13;
/// Prox field bounds half-extent.
pub const PROX_FIELD_BOUNDS: f64 = 96.0;
/// Prox health.
pub const PROX_HEALTH: i32 = 20;
/// Prox warn delay.
pub const PROX_WARN_DELAY: f64 = 0.5;
/// Tesla base damage.
pub const TESLA_BASE_DAMAGE: i32 = 3;
/// Tesla lifetime.
pub const TESLA_LIFETIME: f64 = 30.0;
/// Tesla open schedule delay.
pub const TESLA_OPEN_DELAY: f64 = 3.0;
/// Tesla trigger bounds.
pub const TESLA_BOUNDS: f64 = 128.0;
/// Tesla open frames.
pub const TESLA_OPEN_FRAMES: i32 = 14;
/// Tesla radius damage.
pub const TESLA_RADIUS: i32 = 200;
/// Tesla blow damage multiplier.
pub const TESLA_BLOW_MULTIPLIER: i32 = 50;
/// Tesla active knockback.
pub const TESLA_KNOCKBACK: i32 = 8;

/// Mine lifetime by multiplier: 2->30, 4->15, 8->10, else 45.
pub fn mine_life(multiplier: i32) -> i32 {
    match multiplier {
        2 => 30,
        4 => 15,
        8 => 10,
        _ => 45,
    }
}

/// Strong-mine lifetime.
pub const STRONG_MINE_LIFE: i32 = 45;

/// Prox damage: 90 * multiplier.
pub fn prox_damage(multiplier: i32) -> i32 {
    PROX_BASE_DAMAGE * multiplier
}

/// Tesla damage: 3 * multiplier.
pub fn tesla_damage(multiplier: i32) -> i32 {
    TESLA_BASE_DAMAGE * multiplier
}

/// Vegas blow damage: damage * 50.
pub fn tesla_blow_damage(damage: i32) -> i32 {
    damage * TESLA_BLOW_MULTIPLIER
}

/// Tesla health by mode: deathmatch 20, rerelease 50, else 30.
pub fn tesla_health(deathmatch: bool, rerelease: bool) -> i32 {
    if deathmatch {
        20
    } else if rerelease {
        50
    } else {
        30
    }
}

/// Prox seek frame cycle: ++frame, wrap past 13 to 9.
pub fn prox_seek_frame(frame: i32) -> i32 {
    let next = frame + 1;
    if next > PROX_SEEK_FRAME {
        9
    } else {
        next
    }
}

/// Tesla open frame cycle: ++frame, cap at 14.
pub fn tesla_open_frame(frame: i32) -> i32 {
    let next = frame + 1;
    if next > TESLA_OPEN_FRAMES {
        TESLA_OPEN_FRAMES
    } else {
        next
    }
}

/// Tesla skin by frame: 10->1, 12->2, 14->3.
pub fn tesla_skin(frame: i32) -> i32 {
    match frame {
        10 => 1,
        12 => 2,
        14 => 3,
        _ => 0,
    }
}

/// Tesla lifetime deadline.
pub fn tesla_deadline(now: f64) -> f64 {
    now + TESLA_LIFETIME
}

/// Prox wait deadline after opening.
pub fn prox_wait_deadline(now: f64, strong: bool, multiplier: i32) -> f64 {
    now + if strong {
        STRONG_MINE_LIFE as f64
    } else {
        mine_life(multiplier) as f64
    }
}

/// Tesla active knockback: monsters with no flags get 0, else 8.
pub fn tesla_knockback(is_monster: bool, flags: i32) -> i32 {
    if is_monster && (flags & 3) == 0 {
        0
    } else {
        TESLA_KNOCKBACK
    }
}

// ---------------------------------------------------------------------------
// Live lifecycle (`mines.ts`): prox + tesla think/touch/die dispatch.
// Decision kernels only; the host performs create/schedule/damage.
// ---------------------------------------------------------------------------

/// Prox callbacks: think flight/open/seek/explode, touch land/field, die.
pub const PROX_THINK: &[&str] = &["Prox_Think", "prox_open", "prox_seek", "Prox_Explode"];
/// Tesla callbacks: think open/activate/active, touch lava, die.
pub const TESLA_THINK: &[&str] = &["tesla_think", "tesla_activate", "tesla_think_active"];
pub const PROX_TOUCH: &[&str] = &["prox_land", "Prox_Field_Touch"];
pub const TESLA_TOUCH: &[&str] = &["tesla_lava"];
pub const PROX_DIE: &[&str] = &["prox_die"];
pub const TESLA_DIE: &[&str] = &["tesla_die"];

/// Prox wait deadline after opening (strong 45s, else table by multiplier).
pub fn prox_open_wait(multiplier: i32, strong: bool) -> f64 {
    if strong {
        STRONG_MINE_LIFE as f64
    } else {
        mine_life(multiplier) as f64
    }
}

/// Prox open: frame 9 reached -> scan and wait `safe` seconds.
pub fn prox_open_ready(frame: i32) -> bool {
    frame >= PROX_OPEN_FRAME
}

/// Tesla open schedule: 3s delay, frames 0..14, skin at 10/12/14.
pub const TESLA_OPEN_WAIT: f64 = 3.0;
/// Tesla active lifetime.
pub const TESLA_ACTIVE_LIFE: f64 = 30.0;

/// Tesla open advances to activate past frame 14.
pub fn tesla_open_done(frame: i32) -> bool {
    frame > TESLA_OPEN_FRAMES
}

/// Tesla die with lava/blow: damage * 50, radius 200; sound when > 150.
pub fn tesla_blow(damage: i32) -> (i32, i32, bool) {
    let blown = damage * TESLA_BLOW_MULTIPLIER;
    (blown, TESLA_RADIUS, blown > 150)
}

/// Prox explode sound gate: damage > 90.
pub fn prox_explode_sound(damage: f64) -> bool {
    damage > 90.0
}

/// Prox target eligibility: monster/player/damageable, alive, can take damage.
pub fn prox_target(is_monster: bool, is_player: bool, damageable: bool, health: f64, sight_clear: bool) -> bool {
    (is_monster || is_player || damageable) && health > 0.0 && sight_clear
}

/// Grenade effect origin: origin - velocity * 0.02.
pub fn grenade_effect_origin(origin: [f64; 3], velocity: [f64; 3]) -> [f64; 3] {
    [
        origin[0] - velocity[0] * 0.02,
        origin[1] - velocity[1] * 0.02,
        origin[2] - velocity[2] * 0.02,
    ]
}

#[cfg(test)]
mod q2_mines_tests {
    use super::*;

    #[test]
    fn lifetimes() {
        assert_eq!(mine_life(1), 45);
        assert_eq!(mine_life(2), 30);
        assert_eq!(mine_life(4), 15);
        assert_eq!(mine_life(8), 10);
        assert_eq!(prox_damage(2), 180);
        assert_eq!(tesla_damage(4), 12);
        assert_eq!(tesla_blow_damage(12), 600);
        assert_eq!(tesla_health(true, false), 20);
        assert_eq!(tesla_health(false, true), 50);
        assert_eq!(tesla_health(false, false), 30);
        assert_eq!(PROX_RADIUS, 192);
        assert_eq!(PROX_SCAN_RADIUS, 202);
    }

    #[test]
    fn frames() {
        assert_eq!(prox_seek_frame(13), 9);
        assert_eq!(prox_seek_frame(0), 1);
        assert_eq!(tesla_open_frame(14), 14);
        assert_eq!(tesla_skin(10), 1);
        assert_eq!(tesla_skin(12), 2);
        assert_eq!(tesla_skin(14), 3);
        assert_eq!(tesla_skin(5), 0);
        assert_eq!(tesla_deadline(100.0), 130.0);
        assert_eq!(prox_wait_deadline(0.0, false, 4), 15.0);
        assert_eq!(prox_wait_deadline(0.0, true, 1), 45.0);
        assert_eq!(tesla_knockback(true, 0), 0);
        assert_eq!(tesla_knockback(true, 1), 8);
        assert_eq!(tesla_knockback(false, 0), 8);
        assert_eq!(
            grenade_effect_origin([10.0, 10.0, 10.0], [100.0, 0.0, 0.0]),
            [8.0, 10.0, 10.0]
        );
    }
}
