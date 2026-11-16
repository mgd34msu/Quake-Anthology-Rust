// SPDX-License-Identifier: GPL-2.0-or-later
//! Rogue soldier fire tables.
//! Port of `src/content/q2/missionpacks/monsters/rogue-soldier.ts`
//! (`createRogueSoldierDefinitions`): flash tables and spread.

/// Blaster flash frames.
pub const BLASTER_FLASHES: &[i32] = &[39, 40, 83, 86, 89, 92, 95, 98];

/// Shotgun flash frames.
pub const SHOTGUN_FLASHES: &[i32] = &[41, 42, 84, 87, 90, 93, 96, 99];

/// Machinegun flash frames.
pub const MACHINEGUN_FLASHES: &[i32] = &[43, 44, 85, 88, 91, 94, 97, 100];

/// Flash table by skin tier.
pub fn flash_table(skin: f64) -> &'static [i32] {
    if skin < 2.0 {
        BLASTER_FLASHES
    } else if skin < 4.0 {
        SHOTGUN_FLASHES
    } else {
        MACHINEGUN_FLASHES
    }
}

/// Blast spread (below skill 2, above).
pub fn blast_spread(skill: i32) -> f64 {
    if skill < 2 {
        1000.0
    } else {
        500.0
    }
}

/// `soldier_move_blind` when spawnflags bit 8 is set.
pub fn standing_move(spawn_flags: i32) -> &'static str {
    if (spawn_flags & 8) != 0 {
        "soldier_move_blind"
    } else {
        "soldier_move_stand"
    }
}

// ---------------------------------------------------------------------------
// Full `rogue-soldier.ts` fire/duck/refire behavior (pure kernels).
//
// HOST REMAINDER (documented, not faked): muzzle projection, aim traces,
// `weapons.fireBlaster/fireShotgun/fireBullet`, `monsterFlash`, sounds
// and corpse tracing stay host-bound. Every decision below (flash
// selection, aim gate, weapon parameters, duck/refire/attack moves,
// blind-fire chances, pain and corpse gates) is real TS logic over
// explicit inputs.
// ---------------------------------------------------------------------------

/// Live vector (`Vec3`).
pub type Vec3 = [f64; 3];

/// `recordAt(table, index)` with `index = |input|`: the fire inputs
/// used by the callbacks are 0, 1, 2, 3, 5, 6 and -7; all land inside
/// the 8-entry tables. `None` when the index is outside the table.
pub fn soldier_flash(skin: f64, input: i32) -> Option<i32> {
    let index = input.unsigned_abs() as usize;
    flash_table(skin).get(index).copied()
}

/// Soldier weapon kind selected by skin tier in `fire`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SoldierWeapon {
    Blaster,
    Shotgun,
    Machinegun,
}

/// Weapon by skin (`skin <= 1` blaster, `skin <= 3` shotgun, else
/// machinegun -- note the `<=` thresholds, unlike `flash_table`).
pub fn soldier_weapon(skin: f64) -> SoldierWeapon {
    if skin <= 1.0 {
        SoldierWeapon::Blaster
    } else if skin <= 3.0 {
        SoldierWeapon::Shotgun
    } else {
        SoldierWeapon::Machinegun
    }
}

/// Whether the aimed branch runs (`index !== 5 && index !== 6`).
pub fn soldier_needs_aim(input: i32) -> bool {
    let index = input.unsigned_abs();
    index != 5 && index != 6
}

/// Back-fire gate for `input < 0`: the aim direction must satisfy
/// `dot(normalize(direction), forward) >= 0.9`.
pub fn soldier_aim_gate(input: i32, dot: f64) -> bool {
    input >= 0 || dot >= 0.9
}

/// Soldier aim spread (`skill < 2 ? 1000 : 500`).
pub fn soldier_spread(skill: i32) -> f64 {
    blast_spread(skill)
}

/// Aim weight on the forward axis (`8192`).
pub const SOLDIER_AIM_WEIGHT: f64 = 8192.0;

/// Weapon parameters for one `fire` call. Unused slots are zero;
/// the host passes only the fields its weapon takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FireParams {
    pub damage: i32,
    pub pellets: i32,
    pub spread: i32,
    pub spread_y: i32,
    pub count: i32,
    pub speed: i32,
    pub effects: i32,
}

/// Blaster fire parameters (`fireBlaster(5, 600, 8)`).
pub const SOLDIER_BLASTER: FireParams = FireParams {
    damage: 5,
    pellets: 0,
    spread: 0,
    spread_y: 0,
    count: 0,
    speed: 600,
    effects: 8,
};
/// Shotgun fire parameters (`fireShotgun(2, 1, 1000, 500, 12, 0)`).
pub const SOLDIER_SHOTGUN: FireParams = FireParams {
    damage: 2,
    pellets: 1,
    spread: 1000,
    spread_y: 500,
    count: 12,
    speed: 0,
    effects: 0,
};
/// Machinegun fire parameters (`fireBullet(2, 4, 300, 500, 0)`).
pub const SOLDIER_MACHINEGUN: FireParams = FireParams {
    damage: 2,
    pellets: 4,
    spread: 300,
    spread_y: 500,
    count: 0,
    speed: 0,
    effects: 0,
};

/// Machinegun burst window: `wait = now + (3 + (floor(rand * 0x8000) % 8)) * 0.1`.
pub fn soldier_machinegun_wait(now: f64, random: f64) -> f64 {
    now + (3.0 + ((random * 0x8000 as f64).floor() as i64 % 8) as f64) * 0.1
}

/// Machinegun hold update (`holdFrame = now < wait`), only when the
/// burst was (re)armed (i.e. `!holdFrame` on entry).
pub fn soldier_machinegun_hold(now: f64, hold_frame: bool, wait: f64) -> bool {
    if hold_frame {
        hold_frame
    } else {
        now < wait
    }
}

/// Soldier duck outcome: move + frame + `duckWait` stamp.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SoldierDuckOutcome {
    pub simple: bool,
    pub move_name: &'static str,
    pub next_frame: i32,
    pub duck_wait: f64,
}

/// `duck(context, eta)`: simple (`skill 0` or `random > skill * 0.3`)
/// ducks; otherwise the attack3 duck. Frames are `duck01` / `attak301`.
pub fn soldier_duck(now: f64, eta: f64, skill: i32, random: f64) -> SoldierDuckOutcome {
    let simple = skill == 0 || random > skill as f64 * 0.3;
    let next_frame = if simple { 45 } else { 30 };
    SoldierDuckOutcome {
        simple,
        move_name: if simple { "soldier_move_duck" } else { "soldier_move_attack3" },
        next_frame,
        duck_wait: now + eta + if skill == 0 || !simple { 1.0 } else { 0.1 * (3.0 - skill as f64) },
    }
}

/// Sidestep move (`skin <= 3` attack6, else start_run).
pub fn soldier_sidestep_move(skin: f64) -> &'static str {
    if skin <= 3.0 { "soldier_move_attack6" } else { "soldier_move_start_run" }
}

/// `refire(context, first, blaster)`: next frame after the manual-
/// steering clear (`attak102/204` when close/skill3, else
/// `attak110/216` when blaster, else no change -- `None`).
pub fn soldier_refire_frame(first: bool, blaster: bool, close: bool) -> Option<i32> {
    if close {
        Some(if first { 1 } else { 15 })
    } else if blaster {
        Some(if first { 9 } else { 27 })
    } else {
        None
    }
}

/// Refire close/skill3 test (`skill 3` coin or `distance < 80`).
pub fn soldier_refire_close(skill: i32, random: f64, distance: f64) -> bool {
    (skill == 3 && random < 0.5) || distance < 80.0
}

/// `attack`: non-blind move choice after the blocked/sidestep gate.
pub fn soldier_attack_move(skin: f64, random: f64) -> &'static str {
    if skin < 4.0 {
        if random < 0.5 { "soldier_move_attack1" } else { "soldier_move_attack2" }
    } else {
        "soldier_move_attack4"
    }
}

/// Blind-fire chance by accumulated delay (`< 1` -> 1, `< 7.5` -> 0.4,
/// else 0.1).
pub fn soldier_blind_chance(delay: f64) -> f64 {
    if delay < 1.0 {
        1.0
    } else if delay < 7.5 {
        0.4
    } else {
        0.1
    }
}

/// Blind-fire accept test (`roll <= chance` and target non-zero).
pub fn soldier_blind_accept(delay: f64, random: f64, target_zero: bool) -> bool {
    !target_zero && random <= soldier_blind_chance(delay)
}

/// `soldier_dead2` corpse bounds (trace solid -> default corpse).
pub const SOLDIER_CORPSE_BOUNDS: ([f64; 3], [f64; 3]) = ([-32.0, -32.0, -24.0], [32.0, 32.0, -8.0]);
/// `soldier_dead2`: solid traces keep the default corpse (`true` =
/// plain `finishCorpse`, `false` = `finishCorpse` with bounds).
pub fn soldier_corpse_solid(start_solid: bool, all_solid: bool) -> bool {
    start_solid || all_solid
}

/// `attack` sidestep gate: `!blocked && !standGround && dist >= 80 &&
/// random < skill * 0.25 && skin <= 3` -> `attack6`.
pub fn soldier_attack_sidestep(blocked: bool, stand_ground: bool, distance: f64, skill: i32, random: f64, skin: f64) -> bool {
    !blocked && !stand_ground && distance >= 80.0 && random < skill as f64 * 0.25 && skin <= 3.0
}

/// Sidestep no-op guard: already on the sidestep move is a no-op.
pub fn soldier_sidestep_noop(current_move: &str, skin: f64) -> bool {
    current_move == soldier_sidestep_move(skin)
}

/// `pain`: skin ORs 1 below half health.
pub fn soldier_pain_skin(skin: i32, health: f64, max_health: f64) -> i32 {
    if health < max_health / 2.0 { skin | 1 } else { skin }
}

/// `pain` move when not airborne and not skill 3: thirds by random.
pub fn soldier_pain_move(random: f64) -> &'static str {
    if random < 0.33 {
        "soldier_move_pain1"
    } else if random < 0.66 {
        "soldier_move_pain2"
    } else {
        "soldier_move_pain3"
    }
}

/// `pain` airborne gate (`velocity.z > 100` -> `pain4`).
pub fn soldier_pain_airborne(velocity_z: f64) -> bool {
    velocity_z > 100.0
}

/// `soldier_attack3_refire`: `attak303` when `now + 0.4 < duckWait`.
pub fn soldier_attack3_refire(now: f64, duck_wait: f64) -> Option<i32> {
    if now + 0.4 < duck_wait { Some(32) } else { None }
}

/// `soldier_attack6_refire`: `runs03` when the enemy is alive-hurt,
/// far, and (skill 3 or a `skill * 0.25` coin).
pub fn soldier_attack6_refire(enemy_health: f64, distance: f64, skill: i32, random: f64) -> Option<i32> {
    if enemy_health > 0.0 && distance >= 80.0 && (skill == 3 || random < 0.25 * skill as f64) {
        Some(111)
    } else {
        None
    }
}

/// `sight` sidestep (`skill > 0`, far, `random > 0.75`, `skin <= 3`).
pub fn soldier_sight_sidestep(skill: i32, distance: f64, random: f64, skin: f64) -> bool {
    skill > 0 && distance >= 80.0 && random > 0.75 && skin <= 3.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn soldier_fire() {
        assert_eq!(BLASTER_FLASHES.len(), 8);
        assert_eq!(flash_table(1.0), BLASTER_FLASHES);
        assert_eq!(flash_table(3.0), SHOTGUN_FLASHES);
        assert_eq!(flash_table(5.0), MACHINEGUN_FLASHES);
        assert_eq!(blast_spread(1), 1000.0);
        assert_eq!(blast_spread(2), 500.0);
        assert_eq!(standing_move(8), "soldier_move_blind");
        assert_eq!(standing_move(0), "soldier_move_stand");
    }
}
