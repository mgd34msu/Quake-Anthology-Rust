// SPDX-License-Identifier: GPL-2.0-or-later
//! Rogue gunner tables.
//! Port of `src/content/q2/missionpacks/monsters/rogue-gunner.ts`
//! (`createRogueGunnerDefinition`): flash/move tables from
//! `tables/rogue-gunner.ts` and grenade targeting rules.

/// Rogue gunner grenade flash frame.
pub const GRENADE_FLASH: i64 = 53;

/// Grenade burst decisions by frame.
pub fn gunner_grenade_burst(frame: i64) -> i32 {
    match frame {
        0 => 0,
        1 => 1,
        2 => 2,
        _ => 3,
    }
}

/// Grenade check minimum distance.
pub const GRENADE_MIN_DISTANCE: f64 = 100.0;

/// Blocked shot chance by skill.
pub fn blocked_shot_chance(skill: i32) -> f64 {
    0.25 + 0.05 * skill as f64
}

/// Head height when aiming high.
pub fn head_height(view_height: f64) -> f64 {
    view_height.max(22.0)
}

// ---------------------------------------------------------------------------
// Full `rogue-gunner.ts` fire/duck/jump behavior (pure kernels).
//
// HOST REMAINDER (documented, not faked): grenade/aim traces, muzzle
// projection, `fireGrenade/fireBullet`, `monsterFlash`, the `duckDown`
// grenade coin and the actual jump velocity application stay
// host-bound. Every decision below (grenade index/flash/aim/cover,
// duck/sidestep gates, jump velocities, attack/pain/blocked moves) is
// real TS logic over explicit inputs.
// ---------------------------------------------------------------------------

/// Live vector (`Vec3`).
pub type Vec3 = [f64; 3];

/// Frame that `grenade()` reads for its burst index.
pub const GUNNER_GRENADE_FRAMES: [i64; 3] = [112, 115, 118]; // attak105/108/111
/// Grenade aim lift range (`distance > 512`, `|z| < 64`).
pub const GUNNER_AIM_RANGE: f64 = 512.0;
pub const GUNNER_AIM_BAND: f64 = 64.0;
/// Grenade aim pitch band (`-0.5..0.4` on the normalized aim z).
pub const GUNNER_PITCH_MIN: f64 = -0.5;
pub const GUNNER_PITCH_MAX: f64 = 0.4;
/// Grenade fire parameters (`fireGrenade(50, 600, 2.5, 90, ...)`).
pub const GUNNER_GRENADE_DAMAGE: f64 = 50.0;
pub const GUNNER_GRENADE_SPEED: f64 = 600.0;
pub const GUNNER_GRENADE_RADIUS: f64 = 2.5;
pub const GUNNER_GRENADE_RADIUS_DAMAGE: f64 = 90.0;
/// Chaingun fire parameters (`fireBullet(3, 4, 300, 500, 0)`).
pub const GUNNER_CHAIN: (i32, i32, i32, i32, i32) = (3, 4, 300, 500, 0);
/// Chain flash base (`45 + frame - attak216`).
pub const GUNNER_CHAIN_FLASH_BASE: i32 = 45;
/// Chain frame base (`attak216`).
pub const GUNNER_CHAIN_FRAME_BASE: i64 = 144;
/// Jump/drop for `blockedCheckJump(192, 40)`.
pub const GUNNER_JUMP_DROP: f64 = 192.0;
pub const GUNNER_JUMP_HEIGHT: f64 = 40.0;

/// `grenade()` burst index from the current frame.
pub fn gunner_grenade_index(frame: i64) -> i32 {
    if frame == GUNNER_GRENADE_FRAMES[0] {
        0
    } else if frame == GUNNER_GRENADE_FRAMES[1] {
        1
    } else if frame == GUNNER_GRENADE_FRAMES[2] {
        2
    } else {
        3
    }
}

/// Grenade flash for a burst index (`53 + index`).
pub fn gunner_grenade_flash(index: i32) -> i32 {
    (GRENADE_FLASH as i32) + index
}

/// `grenadeCheck` height gate: manual steering compares
/// `origin.z + viewHeight < blindTarget.z`; aimed compares
/// `origin.z + bounds.max.z <= enemy.origin.z + enemy.bounds.min.z`.
pub fn gunner_grenade_height_gate(
    manual: bool,
    own_top: f64,
    view_top: f64,
    target: f64,
    enemy_min: f64,
) -> bool {
    if manual {
        view_top >= target
    } else {
        own_top > enemy_min
    }
}

/// `grenadeCheck` distance gate (`length(...) < 100` fails).
pub fn gunner_grenade_distance_ok(distance: f64) -> bool {
    distance >= GRENADE_MIN_DISTANCE
}

/// `grenadeCheck` trace accept (`fraction == 1` or hit the enemy).
pub fn gunner_grenade_trace_ok(fraction: f64, hits_enemy: bool) -> bool {
    fraction == 1.0 || hits_enemy
}

/// `grenade()` aim lift: `distance > 512` and `|z| < 64` adds
/// `distance - 512` to the aim z.
pub fn gunner_grenade_aim_lift(distance: f64, aim_z: f64) -> f64 {
    if distance > GUNNER_AIM_RANGE && aim_z.abs() < GUNNER_AIM_BAND {
        aim_z + distance - GUNNER_AIM_RANGE
    } else {
        aim_z
    }
}

/// `grenade()` pitch clamp on the normalized aim z.
pub fn gunner_grenade_pitch(normalized_z: f64) -> f64 {
    normalized_z.clamp(GUNNER_PITCH_MIN, GUNNER_PITCH_MAX)
}

/// Right-coefficient for a burst index (`0.02 + index * 0.03`).
pub fn gunner_grenade_right_coeff(index: i32) -> f64 {
    0.02 + index as f64 * 0.03
}

/// `GunnerFire` flash (`45 + frame - attak216`).
pub fn gunner_chain_flash(frame: i64) -> i32 {
    GUNNER_CHAIN_FLASH_BASE + (frame - GUNNER_CHAIN_FRAME_BASE) as i32
}

/// `duckDown` grenade coin (`skill >= 2 && random > 0.5`).
pub fn gunner_duck_grenade(skill: i32, random: f64) -> bool {
    skill >= 2 && random > 0.5
}

/// `jumping`: current move is a gunner jump.
pub fn gunner_is_jumping(move_name: &str) -> bool {
    move_name == "gunner_move_jump" || move_name == "gunner_move_jump2"
}

/// `shooting`: chain/fire-chain/grenade-attack moves.
pub fn gunner_is_shooting(move_name: &str) -> bool {
    matches!(
        move_name,
        "gunner_move_attack_chain" | "gunner_move_fire_chain" | "gunner_move_attack_grenade"
    )
}

/// Duck outcome for the dodge callbacks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GunnerDuck {
    pub move_name: &'static str,
    pub next_frame: i64,
}

/// `duck`: jumping is a no-op; shooting above skill 0 unducks;
/// otherwise duck with `duckWait = now + eta + (skill 0 ? 1 : 0.1*(3-skill))`.
pub fn gunner_duck(now: f64, eta: f64, skill: i32, move_name: &str) -> Option<(GunnerDuck, f64)> {
    if gunner_is_jumping(move_name) {
        return None;
    }
    if gunner_is_shooting(move_name) && skill != 0 {
        return None;
    }
    let wait = now + eta + if skill == 0 { 1.0 } else { 0.1 * (3.0 - skill as f64) };
    Some((
        GunnerDuck {
            move_name: "gunner_move_duck",
            next_frame: 201,
        },
        wait,
    ))
}

/// `sidestep`: jumping/shooting no-ops; already running is a no-op.
pub fn gunner_sidestep(skill: i32, move_name: &str) -> Option<&'static str> {
    if gunner_is_jumping(move_name) {
        return None;
    }
    if gunner_is_shooting(move_name) && skill != 0 {
        return None;
    }
    if move_name == "gunner_move_run" {
        None
    } else {
        Some("gunner_move_run")
    }
}

/// `jumpNow`: forward + up velocity addends (low vs high jump).
pub fn gunner_jump_velocity(up: bool) -> (f64, f64) {
    if up {
        (150.0, 400.0)
    } else {
        (100.0, 300.0)
    }
}

/// Jump target: the higher enemy gets `jump2`.
pub fn gunner_jump_move(enemy_z: f64, own_z: f64) -> &'static str {
    if enemy_z > own_z { "gunner_move_jump2" } else { "gunner_move_jump" }
}

/// Blind-fire chance by accumulated delay (`< 1` -> 1, `< 7.5` -> 0.4,
/// else 0.1).
pub fn gunner_blind_chance(delay: f64) -> f64 {
    if delay < 1.0 {
        1.0
    } else if delay < 7.5 {
        0.4
    } else {
        0.1
    }
}

/// `attack` non-blind move: close or bad-area -> chain; else a
/// `random <= 0.5` grenade coin gated by `grenadeCheck`.
pub fn gunner_attack_move(close_or_bad_area: bool, random: f64, grenade_ok: bool) -> &'static str {
    if close_or_bad_area {
        "gunner_move_attack_chain"
    } else if (random <= 0.5) && grenade_ok {
        "gunner_move_attack_grenade"
    } else {
        "gunner_move_attack_chain"
    }
}

/// `pain`: `<= 10` pain3, `<= 25` pain2, else pain1.
pub fn gunner_pain_move(damage: f64) -> &'static str {
    if damage <= 10.0 {
        "gunner_move_pain3"
    } else if damage <= 25.0 {
        "gunner_move_pain2"
    } else {
        "gunner_move_pain1"
    }
}

/// `gunner_jump_wait_land`: step one frame when grounded or the jump
/// has finished.
pub fn gunner_jump_wait_frame(frame: i64, grounded: bool, jump_finished: bool) -> i64 {
    frame + if grounded || jump_finished { 1 } else { 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rogue_gunner() {
        assert_eq!(GRENADE_FLASH, 53);
        assert_eq!(gunner_grenade_burst(0), 0);
        assert_eq!(gunner_grenade_burst(2), 2);
        assert_eq!(GRENADE_MIN_DISTANCE, 100.0);
        assert_eq!(blocked_shot_chance(2), 0.35);
        assert_eq!(head_height(10.0), 22.0);
        assert_eq!(head_height(30.0), 30.0);
    }
}
