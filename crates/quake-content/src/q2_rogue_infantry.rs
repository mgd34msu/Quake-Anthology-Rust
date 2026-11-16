// SPDX-License-Identifier: GPL-2.0-or-later
//! Rogue infantry tables.
//! Port of `src/content/q2/missionpacks/monsters/rogue-infantry.ts`
//! (`createRogueInfantryDefinition`): duck/sidestep rules and
//! machinegun flash.

/// Machinegun flash frame.
pub const MACHINEGUN_FLASH: i64 = 26;

/// Duck wait by skill.
pub fn duck_wait(skill: i32) -> f64 {
    if skill == 0 {
        1.0
    } else {
        0.1 * (3.0 - skill as f64)
    }
}

/// Jumping moves.
pub const JUMP_MOVES: &[&str] = &["infantry_move_jump", "infantry_move_jump2"];

/// Shooting moves (skill 0 ducks instead).
pub const SHOOTING_MOVES: &[&str] = &["infantry_move_attack1", "infantry_move_attack2"];

/// Whether a move is a jumping move.
pub fn is_jumping(move_: &str) -> bool {
    JUMP_MOVES.contains(&move_)
}

/// Whether a move is a shooting move.
pub fn is_shooting(move_: &str) -> bool {
    SHOOTING_MOVES.contains(&move_)
}

/// Blocked shot chance by skill.
pub fn blocked_shot_chance(skill: i32) -> f64 {
    0.25 + 0.05 * skill as f64
}

// ---------------------------------------------------------------------------
// Full `rogue-infantry.ts` fire/duck/jump behavior (pure kernels).
//
// HOST REMAINDER (documented, not faked): aim shot, muzzle projection,
// `fireBullet`, `monsterFlash`, sounds and the base `InfantryMachineGun`
// / `infantryAttack` callbacks stay host-bound. Every decision below
// (machinegun frame gate, duck/sidestep gates, fire-prep window,
// jump velocities, pain/blocked moves) is real TS logic.
// ---------------------------------------------------------------------------

/// Live vector (`Vec3`).
pub type Vec3 = [f64; 3];

/// Machinegun frame gate (`attak104`).
pub const INFANTRY_MACHINEGUN_FRAME: i64 = 187;
/// Machinegun fire parameters (`fireBullet(3, 4, 300, 500, 0)`).
pub const INFANTRY_MACHINEGUN: (i32, i32, i32, i32, i32) = (3, 4, 300, 500, 0);
/// Duck frame (`duck01`).
pub const INFANTRY_DUCK_FRAME: i64 = 120;
/// Jump/drop for `blockedCheckJump(192, 40)`.
pub const INFANTRY_JUMP_DROP: f64 = 192.0;
pub const INFANTRY_JUMP_HEIGHT: f64 = 40.0;
/// Pain window (`painTime + 3`).
pub const INFANTRY_PAIN_WINDOW: f64 = 3.0;

/// `machineGun`: the rogue burst only on `attak104`; otherwise the
/// base callback runs (`true` = rogue branch).
pub fn infantry_machinegun_rogue(frame: i64) -> bool {
    frame == INFANTRY_MACHINEGUN_FRAME
}

/// `infantry_fire_prep`: `pauseTime = now + ((floor(rand * 0x8000) & 15) + 4) * 0.1`.
pub fn infantry_fire_prep(now: f64, random: f64) -> f64 {
    now + ((((random * 0x8000 as f64).floor() as i64) & 15) + 4) as f64 * 0.1
}

/// `infantry_fire`: `holdFrame = now < pauseTime` after the burst.
pub fn infantry_fire_hold(now: f64, pause_time: f64) -> bool {
    now < pause_time
}

/// Duck outcome for the dodge callbacks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InfantryDuck {
    pub move_name: &'static str,
    pub next_frame: i64,
}

/// `duck`: jumping is a no-op; shooting above skill 0 unducks;
/// otherwise duck with `duckWait = now + eta + (skill 0 ? 1 : 0.1*(3-skill))`.
pub fn infantry_duck(now: f64, eta: f64, skill: i32, move_name: &str) -> Option<(InfantryDuck, f64)> {
    if is_jumping(move_name) {
        return None;
    }
    if is_shooting(move_name) && skill != 0 {
        return None;
    }
    let wait = now + eta + duck_wait(skill);
    Some((
        InfantryDuck {
            move_name: "infantry_move_duck",
            next_frame: INFANTRY_DUCK_FRAME,
        },
        wait,
    ))
}

/// `sidestep`: jumping/shooting no-ops; already running is a no-op.
pub fn infantry_sidestep(skill: i32, move_name: &str) -> Option<&'static str> {
    if is_jumping(move_name) {
        return None;
    }
    if is_shooting(move_name) && skill != 0 {
        return None;
    }
    if move_name == "infantry_move_run" {
        None
    } else {
        Some("infantry_move_run")
    }
}

/// Whether a duck/sidestep was skipped because the monster is shooting
/// above skill 0 (TS unducks / undodges in that branch).
pub fn infantry_shooting_skip(skill: i32, move_name: &str) -> bool {
    is_shooting(move_name) && skill != 0
}

/// `jumpNow`: forward + up velocity addends (low vs high jump).
pub fn infantry_jump_velocity(high: bool) -> (f64, f64) {
    if high {
        (150.0, 400.0)
    } else {
        (100.0, 300.0)
    }
}

/// Jump target: the higher enemy gets `jump2`.
pub fn infantry_jump_move(enemy_z: f64, own_z: f64) -> &'static str {
    if enemy_z > own_z { "infantry_move_jump2" } else { "infantry_move_jump" }
}

/// `pain`: `pain1`/`pain2` by the `0x8000` bit.
pub fn infantry_pain_move(bit_set: bool) -> &'static str {
    if bit_set { "infantry_move_pain2" } else { "infantry_move_pain1" }
}

/// `pain` sound for the same bit.
pub fn infantry_pain_sound(bit_set: bool) -> &'static str {
    if bit_set { "infantry/infpain2.wav" } else { "infantry/infpain1.wav" }
}

/// `infantry_jump_wait_land`: step one frame when grounded or the jump
/// has finished.
pub fn infantry_jump_wait_frame(frame: i64, grounded: bool, jump_finished: bool) -> i64 {
    frame + if grounded || jump_finished { 1 } else { 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rogue_infantry() {
        assert_eq!(MACHINEGUN_FLASH, 26);
        assert!(is_jumping("infantry_move_jump"));
        assert!(!is_jumping("infantry_move_run"));
        assert!(is_shooting("infantry_move_attack1"));
        assert!(!is_shooting("infantry_move_fidget"));
        assert_eq!(duck_wait(0), 1.0);
        assert_eq!(blocked_shot_chance(2), 0.35);
    }
}
