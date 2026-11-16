// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 missionpack projectiles. Pure core of
//! `src/content/q2/missionpacks/projectiles/common.ts`, `bolts.ts`,
//! `mines.ts`, and `trap.ts`. Entity wiring and trace stay host-bound.

/// Shared shot trace mask.
pub const SHOT_MASK: i32 = 0x6000003;
/// Bolt lifetime: 8000 / speed.
pub fn bolt_lifetime(speed: f64) -> f64 {
    8000.0 / speed
}
// ---------------------------------------------------------------------------
// Live projectile lifecycle (`bolts.ts` + `common.ts`). Decision kernels the
// host calls around `game.create` / `game.schedule` / `game.damage`; each
// function mirrors one TS touch/think arm and never invents a trace result.
// ---------------------------------------------------------------------------

/// Bolt think callbacks by kind.
pub const BOLT_THINK: &[&str] = &["ionSparks", "heatThink", "heatThinkRerelease", "trackerFly", "trackerPain"];
/// Bolt touch callbacks by kind.
pub const BOLT_TOUCH: &[&str] = &["ionTouch", "plasmaTouch", "flechetteTouch", "greenTouch", "trackerTouch"];
/// Bolt die callbacks.
pub const BOLT_DIE: &[&str] = &["tracker_explosion"];

/// Tracker pain damage rate: `trunc(damage * (0.1 rerelease | frameSeconds)) / 0.5`.
pub fn tracker_pain_damage(damage: f64, frame_seconds: f64, rerelease: bool) -> f64 {
    (damage * if rerelease { 0.1 } else { frame_seconds } / 0.5).trunc()
}

/// Tracker touch: live creature pays 0 direct (pain daemon instead), dead pays
/// `damage * 4`, non-creature pays `damage`; knock radius `damage * 3`.
pub fn tracker_touch_damage(damage: f64, is_creature: bool, alive: bool) -> (f64, bool) {
    if alive {
        (0.0, true)
    } else if is_creature {
        (damage * 4.0, false)
    } else {
        (damage, false)
    }
}

/// Tracker latched: fly while enemy lives, else explode.
pub fn tracker_fly_ok(enemy_alive: bool) -> bool {
    enemy_alive
}

/// Heat rocket homing dot gate (0.3): steer when the target is ahead.
pub fn heat_hot(dot_value: f64) -> bool {
    dot_value > HOMING_DOT
}

/// Heat think steering speed (500).
pub const HEAT_SPEED: f64 = 500.0;
/// Heat beam range (8192).
pub const HEAT_BEAM_RANGE: f64 = 8192.0;
/// Heat beam water mask (56).
pub const WATER_MASK: i32 = 56;

/// Heat beam damage in water (halved).
pub fn heatbeam_water(damage: f64) -> f64 {
    (damage / 2.0).trunc()
}

/// Plasma bolt: radius 120, effects `0x1000000 | 0x2000` (kernel alias).
pub const PHALANX_RADIUS: f64 = 120.0;
/// Phalanx second-shot radius damage (30).
pub const PHALANX_SECOND_DAMAGE: f64 = 30.0;

/// Ion ripper bolt: radius 100, render 8, loop `misc/lasfly.wav`.
pub const ION_RADIUS: f64 = 100.0;
/// Blaster2 bolt: radius 128, lifetime 2s.
pub const BLASTER2_RADIUS: f64 = 128.0;

/// Bolt entity fields the host stamps: (classname, model, motion).
pub fn bolt_model(kind: &str) -> Option<&'static str> {
    match kind {
        "ion" => Some("models/objects/boomrang/tris.md2"),
        "plasma" => Some("sprites/s_photon.sp2"),
        "flechette" => Some("models/proj/flechette/tris.md2"),
        "bolt" => Some("models/proj/laser2/tris.md2"),
        "tracker" => Some("models/proj/disintegrator/tris.md2"),
        _ => None,
    }
}

/// Ion ripper damage radius (100) and render flag (8).
pub const RIPPER_RADIUS: f64 = 100.0;
pub const BOLT_RENDER_FLAGS: i32 = 8;
/// Green blast: damage * (2 rerelease, 3 classic) - 0.5 * distance; MOD 5/1.
pub fn green_points(damage: f64, distance: f64, rerelease: bool) -> f64 {
    damage * if rerelease { 2.0 } else { 3.0 } - 0.5 * distance
}
/// Green blast gate: entity damage >= 5.
pub const GREEN_GATE: f64 = 5.0;
/// Green blast MODs and direct MODs.
pub const GREEN_MOD_RERELEASE: i32 = 5;
pub const GREEN_MOD_CLASSIC: i32 = 1;
/// Homing dot gate (0.3).
pub const HOMING_DOT: f64 = 0.3;
/// Plasma effects mask (0x1000000 | 0x2000).
pub const PLASMA_EFFECTS: i32 = 0x1000000 | 0x2000;
/// Flechette effects (0).
pub const FLECHETTE_EFFECTS: i32 = 0;
/// Blue blaster flash: rerelease 58, classic 1.
pub fn blue_blaster_flash(rerelease: bool) -> i32 {
    if rerelease {
        58
    } else {
        1
    }
}

/// Prox mine damage (90 * multiplier) and kill radius 192.
pub const PROX_DAMAGE: f64 = 90.0;
pub const PROX_RADIUS: f64 = 192.0;
/// Prox knife multiplier (+50 damage, radius 200).
pub const KNIFE_MULTIPLIER: f64 = 50.0;
pub const KNIFE_RADIUS: f64 = 200.0;
/// Knife sound gate (damage > 150).
pub const KNIFE_SOUND: f64 = 150.0;
/// Mine lifetime: damage / 90 (45 for strong mines).
pub fn mine_life(damage: f64, strong: bool) -> f64 {
    if strong {
        45.0
    } else {
        damage / 90.0
    }
}
/// Mine lob: 200 + (2r - 1) * 10 vertical pop.
pub fn mine_pop(random: f64) -> f64 {
    200.0 + (random * 2.0 - 1.0) * 10.0
}
/// Mine sound gate (damage > 90).
pub const MINE_SOUND: f64 = 90.0;
/// Trap damage (100000) and spin rate (150 deg/s).
pub const TRAP_DAMAGE: f64 = 100000.0;
pub const TRAP_SPIN: f64 = 150.0;

#[cfg(test)]
mod projectile_tests {
    use super::*;

    #[test]
    fn bolts() {
        assert_eq!(SHOT_MASK, 0x6000003);
        assert_eq!(bolt_lifetime(800.0), 10.0);
        assert_eq!(RIPPER_RADIUS, 100.0);
        assert_eq!(BOLT_RENDER_FLAGS, 8);
        assert_eq!(green_points(30.0, 20.0, true), 50.0);
        assert_eq!(green_points(30.0, 20.0, false), 80.0);
        assert_eq!(GREEN_GATE, 5.0);
        assert_eq!(GREEN_MOD_RERELEASE, 5);
        assert_eq!(GREEN_MOD_CLASSIC, 1);
        assert_eq!(HOMING_DOT, 0.3);
        assert_eq!(PLASMA_EFFECTS, 0x1000000 | 0x2000);
        assert_eq!(FLECHETTE_EFFECTS, 0);
        assert_eq!(blue_blaster_flash(true), 58);
        assert_eq!(blue_blaster_flash(false), 1);
    }

    #[test]
    fn mines() {
        assert_eq!(PROX_DAMAGE, 90.0);
        assert_eq!(PROX_RADIUS, 192.0);
        assert_eq!(KNIFE_MULTIPLIER, 50.0);
        assert_eq!(KNIFE_RADIUS, 200.0);
        assert_eq!(KNIFE_SOUND, 150.0);
        assert_eq!(mine_life(180.0, false), 2.0);
        assert_eq!(mine_life(180.0, true), 45.0);
        assert_eq!(mine_pop(0.5), 200.0);
        assert_eq!(mine_pop(1.0), 210.0);
        assert_eq!(MINE_SOUND, 90.0);
        assert_eq!(TRAP_DAMAGE, 100000.0);
        assert_eq!(TRAP_SPIN, 150.0);
    }
}
