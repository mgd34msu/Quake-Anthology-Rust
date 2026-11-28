// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 monster action kernels. Pure core of
//! `src/content/q1/base/monster-actions.ts`.

/// Chainsaw charge time.
pub const CHAINSAW_CHARGE: i32 = 10;
/// Chainsaw max distance.
pub const CHAINSAW_RANGE: f64 = 100.0;
/// Melee triple: (damage, x, y).
pub const MELEE_TRIPLE: [usize; 3] = [100, 4, 3];
/// Jump forward velocity.
pub const JUMP_FORWARD: f64 = 600.0;
/// Jump z (non-tar).
pub const JUMP_Z: f64 = 250.0;
/// Jump touch speed gate.
pub const JUMP_TOUCH_GATE: f64 = 400.0;
/// `jump` origin lift: the body origin rides 1 above the ground.
pub const JUMP_LIFT: f64 = 1.0;

/// Jump touch damage: tar 10+10r else 40+10r.
pub fn jump_touch_damage(tar: bool, rand: f64) -> f64 {
    (if tar { 10.0 } else { 40.0 }) + 10.0 * rand
}
/// Tar jump z: 200 + 150*rand.
pub fn tar_jump_z(rand: f64) -> f64 {
    200.0 + rand * 150.0
}
/// Wizard shots: (side, delay).
pub const WIZARD_SHOTS: [(i32, f64); 2] = [(1, 0.8), (-1, 0.3)];
/// Wizard shot offsets.
pub const WIZARD_FORWARD: f64 = 14.0;
pub const WIZARD_UP: f64 = 30.0;
/// Hellknight spike speed: bloody 500 else 300.
pub fn hellknight_speed(bloody: bool) -> f64 {
    if bloody {
        500.0
    } else {
        300.0
    }
}
/// Hellknight yaw offset step.
pub const HELLKNIGHT_OFFSET: f64 = 6.0;

/// Meat spray spawn offset: 16 ahead of the origin.
pub const MEAT_OFFSET: f64 = 16.0;

/// `meat` velocity: side 1 randomizes along the right axis, else a fixed side.
pub fn meat_velocity(right: [f64; 3], side: i32, rand: f64) -> [f64; 3] {
    let scale = if side == 1 {
        (rand * 2.0 - 1.0) * 100.0
    } else {
        side as f64
    };
    [right[0] * scale, right[1] * scale, right[2] * scale]
}

/// `jump` velocity: forward * 600 plus the tar/non-tar z.
pub fn jump_velocity(forward: [f64; 3], tar_z: f64) -> [f64; 3] {
    [
        forward[0] * JUMP_FORWARD,
        forward[1] * JUMP_FORWARD,
        forward[2] * JUMP_FORWARD + tar_z,
    ]
}

/// `monsterJumpTouch` speed gate: strictly above 400.
pub fn jump_touch_speed(speed: f64) -> bool {
    speed > JUMP_TOUCH_GATE
}

/// `jump` launch origin: the body origin lifted by `JUMP_LIFT`.
pub fn jump_origin(origin: [f64; 3]) -> [f64; 3] {
    [origin[0], origin[1], origin[2] + JUMP_LIFT]
}

/// `monsterJumpTouch` attack gate: the addon's jump-attack gate or a started
/// item effect, and never for tarbabies.
pub fn jump_touch_gated(jump_attack_gate: bool, item_started: bool, tar: bool) -> bool {
    (jump_attack_gate || item_started) && !tar
}

/// `monsterJumpTouch` attack cooldown after a gated hit.
pub const JUMP_TOUCH_COOLDOWN: f64 = 0.5;
/// `monsterJumpTouch` landing delay on either branch.
pub const JUMP_LAND_DELAY: f64 = 0.1;

/// `monsterJumpTouch` landing: checkBottom lands back on the jump frames,
/// a plain ground touch on the run frames; the pair is the next frame and a
/// flag restoring `step` movement (tarbabies keep `bounce` on a checkBottom
/// landing but step on a plain ground touch).
pub fn jump_touch_landing(
    check_bottom: bool,
    grounded: bool,
    tar: bool,
) -> Option<(&'static str, bool)> {
    if check_bottom {
        Some((if tar { "tbaby_jump1" } else { "demon1_jump11" }, !tar))
    } else if grounded {
        Some((if tar { "tbaby_run1" } else { "demon1_jump1" }, true))
    } else {
        None
    }
}

/// `monsterJumpTouch` hit decision: damageable, tar class gate, attack gate.
pub fn jump_touch_allowed(
    damageable: bool,
    tar: bool,
    same_class: bool,
    gated: bool,
    attack_finished: f64,
    time: f64,
) -> bool {
    damageable && (!tar || !same_class) && (!gated || attack_finished < time)
}

/// Hellknight magic frame offsets: magica/magicb/magicc 7..12 run -2..3.
pub fn knight_offset(name: &str) -> Option<i32> {
    match name {
        "hknight_magica7" | "hknight_magicb7" | "hknight_magicc6" => Some(-2),
        "hknight_magica8" | "hknight_magicb8" | "hknight_magicc7" => Some(-1),
        "hknight_magica9" | "hknight_magicb9" | "hknight_magicc8" => Some(0),
        "hknight_magica10" | "hknight_magicb10" | "hknight_magicc9" => Some(1),
        "hknight_magica11" | "hknight_magicb11" | "hknight_magicc10" => Some(2),
        "hknight_magica12" | "hknight_magicb12" | "hknight_magicc11" => Some(3),
        _ => None,
    }
}

/// `hellKnightShot` yaw: base yaw plus offset * 6.
pub fn hellknight_yaw(base_yaw: f64, offset: i32) -> f64 {
    base_yaw + offset as f64 * HELLKNIGHT_OFFSET
}

/// `hellKnightShot` pitch from a delta and its horizontal length (degrees).
pub fn hellknight_pitch(delta_z: f64, horizontal_distance: f64) -> f64 {
    delta_z.atan2(horizontal_distance) * 180.0 / std::f64::consts::PI
}

/// `hellKnightShot` full muzzle point: the bounds centre, riding at
/// bounds.min.z + 28 for infected shots.
pub fn hellknight_muzzle(centre: [f64; 3], bounds_min_z: f64, infected: bool) -> [f64; 3] {
    let z = hellknight_muzzle_z(infected, centre[2], bounds_min_z);
    [centre[0], centre[1], z]
}

/// `hellKnightShot` muzzle z: infected shots ride at bounds.min.z + 28.
pub fn hellknight_muzzle_z(infected: bool, centre_z: f64, bounds_min_z: f64) -> f64 {
    if infected {
        bounds_min_z + 28.0
    } else {
        centre_z
    }
}

/// `hellKnightShot` z jitter: -dir.z + (rand - 0.5) * 0.1 before scaling.
pub fn hellknight_z_jitter(dir_z: f64, rand: f64) -> f64 {
    -dir_z + (rand - 0.5) * 0.1
}

/// `hellKnightShot` muzzle origin: monster origin plus muzzle plus forward * 20.
pub fn hellknight_origin(origin: [f64; 3], muzzle: [f64; 3], forward: [f64; 3]) -> [f64; 3] {
    [
        origin[0] + muzzle[0] + forward[0] * 20.0,
        origin[1] + muzzle[1] + forward[1] * 20.0,
        origin[2] + muzzle[2] + forward[2] * 20.0,
    ]
}

/// `wizardFast` timer origin: origin + 30 up + forward * 14 + right * 14*side.
pub fn wizard_fast_origin(
    origin: [f64; 3],
    forward: [f64; 3],
    right: [f64; 3],
    side: i32,
) -> [f64; 3] {
    [
        origin[0] + forward[0] * WIZARD_FORWARD + right[0] * (14.0 * side as f64),
        origin[1] + forward[1] * WIZARD_FORWARD + right[1] * (14.0 * side as f64),
        origin[2] + WIZARD_UP + forward[2] * WIZARD_FORWARD + right[2] * (14.0 * side as f64),
    ]
}

/// `wizardFastFire` shot direction: target minus right*13 minus origin.
pub fn wizard_fast_direction(
    target_origin: [f64; 3],
    right: [f64; 3],
    origin: [f64; 3],
) -> [f64; 3] {
    let dx = target_origin[0] - right[0] * 13.0 - origin[0];
    let dy = target_origin[1] - right[1] * 13.0 - origin[1];
    let dz = target_origin[2] - right[2] * 13.0 - origin[2];
    let magnitude = (dx * dx + dy * dy + dz * dz).sqrt();
    if magnitude == 0.0 {
        [0.0, 0.0, 0.0]
    } else {
        [dx / magnitude, dy / magnitude, dz / magnitude]
    }
}

/// Bloody Nightmare extra-spike count: floor(rand * 2 + 0.5), so 0..2.
pub fn wizard_fast_extra_count(rand: f64) -> i64 {
    (rand * 2.0 + 0.5).floor() as i64
}

/// Bloody Nightmare spread side: 0.05 + rand*0.05, negated on a coin flip.
pub fn wizard_fast_spread_side(rand: f64, flip_rand: f64) -> f64 {
    let side = 0.05 + rand * 0.05;
    if flip_rand > 0.5 {
        -side
    } else {
        side
    }
}

/// Bloody Nightmare spread lift: 0.01 + rand*0.01, negated on a coin flip.
pub fn wizard_fast_lift(rand: f64, flip_rand: f64) -> f64 {
    let lift = 0.01 + rand * 0.01;
    if flip_rand > 0.5 {
        -lift
    } else {
        lift
    }
}

/// Bloody Nightmare extra-spike spread: 90% direction plus side/lift wobble
/// along the target basis right/up, normalized.
pub fn wizard_fast_spread(
    direction: [f64; 3],
    right: [f64; 3],
    up: [f64; 3],
    side: f64,
    lift: f64,
) -> [f64; 3] {
    let x = direction[0] * 0.9 + right[0] * side + up[0] * lift;
    let y = direction[1] * 0.9 + right[1] * side + up[1] * lift;
    let z = direction[2] * 0.9 + right[2] * side + up[2] * lift;
    let magnitude = (x * x + y * y + z * z).sqrt();
    if magnitude == 0.0 {
        [0.0, 0.0, 0.0]
    } else {
        [x / magnitude, y / magnitude, z / magnitude]
    }
}

/// Bloody Nightmare extra-spike speed: 600 - (5*remaining + rand*50).
pub fn wizard_fast_spread_speed(remaining: i64, rand: f64) -> f64 {
    600.0 - (5.0 * remaining as f64 + rand * 50.0)
}

/// `bossFace` retarget test: dead target or a 2% roll re-picks an alive player.
pub fn boss_retarget_due(enemy_missing: bool, enemy_health: f64, rand: f64) -> bool {
    enemy_missing || enemy_health <= 0.0 || rand < 0.02
}

/// Boss lavaball offsets (forward, right, up).
pub const BOSS_MISSILE_OFFSET_A: [f64; 3] = [100.0, 100.0, 200.0];
pub const BOSS_MISSILE_OFFSET_B: [f64; 3] = [100.0, -100.0, 200.0];
/// Boss lavaball speed, lifetime and spin (pitch, yaw, roll).
pub const BOSS_MISSILE_SPEED: f64 = 300.0;
pub const BOSS_MISSILE_LIFETIME: f64 = 6.0;
pub const BOSS_MISSILE_ANGULAR: [f64; 3] = [200.0, 100.0, 300.0];

/// `bossMissile` spawn origin from a frame offset.
pub fn boss_missile_origin(
    origin: [f64; 3],
    forward: [f64; 3],
    right: [f64; 3],
    offset: [f64; 3],
) -> [f64; 3] {
    [
        origin[0] + forward[0] * offset[0] + right[0] * offset[1],
        origin[1] + forward[1] * offset[0] + right[1] * offset[1],
        origin[2] + forward[2] * offset[0] + right[2] * offset[1] + offset[2],
    ]
}

/// `bossMissile` lead destination: above skill 1 the target is led by the
/// enemy velocity (z flattened) over the flight distance / 300.
pub fn boss_missile_destination(
    target: [f64; 3],
    enemy_velocity: [f64; 3],
    distance: f64,
    skill: i64,
) -> [f64; 3] {
    if skill > 1 {
        let scale = distance / BOSS_MISSILE_SPEED;
        [
            target[0] + enemy_velocity[0] * scale,
            target[1] + enemy_velocity[1] * scale,
            target[2],
        ]
    } else {
        target
    }
}

/// `enf_atk6/10` laser muzzle: origin + forward*30 + right*8.5 + 16 up.
pub fn enf_muzzle(origin: [f64; 3], forward: [f64; 3], right: [f64; 3]) -> [f64; 3] {
    [
        origin[0] + forward[0] * 30.0 + right[0] * 8.5,
        origin[1] + forward[1] * 30.0 + right[1] * 8.5,
        origin[2] + forward[2] * 30.0 + right[2] * 8.5 + 16.0,
    ]
}

/// Bloody Nightmare enforcer second bolt kick: +0.05 or -0.05 by ammo_shells.
pub fn enf_alt_side(ammo_shells: f64) -> f64 {
    if ammo_shells != 0.0 {
        0.05
    } else {
        -0.05
    }
}

/// Bloody Nightmare enforcer ammo toggle: 1 - ammo_shells.
pub fn enf_alt_shells(ammo_shells: f64) -> f64 {
    1.0 - ammo_shells
}

/// Enforcer nightmare refire (skill 3, visible, once).
pub fn enf_refire(skill: i64, refired: bool, visible: bool) -> bool {
    skill == 3 && !refired && visible
}

/// `chainsaw` meat spray gate: any nonzero side sprays.
pub fn chainsaw_sprays_meat(side: i32) -> bool {
    side != 0
}

/// `chainsaw` melee gate: a damageable enemy inside 100.
pub fn chainsaw_melee(distance: f64, can_damage: bool) -> bool {
    can_damage && distance <= CHAINSAW_RANGE
}

/// Ogre swing meat side: swing6 +200, swing10 -200, else 0.
pub fn ogre_swing_side(name: &str) -> i32 {
    match name {
        "ogre_swing6" => 200,
        "ogre_swing10" => -200,
        _ => 0,
    }
}

/// Ogre smash meat side: smash10 uses the randomized side, else 0.
pub fn ogre_smash_side(name: &str) -> i32 {
    if name == "ogre_smash10" {
        1
    } else {
        0
    }
}

/// Ogre swing yaw kick: rand * 25.
pub fn ogre_swing_yaw(rand: f64) -> f64 {
    rand * 25.0
}

/// `ogre_smash11` follow-up delay: 0.1 + rand * 0.2.
pub fn ogre_smash_delay(rand: f64) -> f64 {
    0.1 + rand * 0.2
}

/// Knight melee frames charge at 20.
pub const KNIGHT_RUNATK_CHARGE: i32 = 20;
/// `hknight_char_b1` charge at 23.
pub const HKNIGHT_CHAR_B_CHARGE: i32 = 23;

/// `hknight_run1` charge-attack gate: visible, cooled down, |dz| <= 20, dist >= 80.
pub fn hknight_charge_gate(
    visible: bool,
    time: f64,
    attack_finished: f64,
    dz: f64,
    distance: f64,
) -> bool {
    visible && time >= attack_finished && dz.abs() <= 20.0 && distance >= 80.0
}

/// `hknight_char_b1` expiry: run again after attack_finished (strict >).
pub fn hknight_char_expired(time: f64, attack_finished: f64) -> bool {
    time > attack_finished
}

/// `demon1_atta` meat side: atta5 sprays +200, atta11 -200.
pub fn demon_melee_side(name: &str) -> i32 {
    if name == "demon1_atta5" {
        200
    } else {
        -200
    }
}

/// `sham_swing` meat side: swingl7 +250, swingr7 -250.
pub fn sham_swing_side(name: &str) -> i32 {
    if name == "sham_swingl7" {
        250
    } else {
        -250
    }
}

/// `demon1_atta` melee damage: 10 + 5 * rand.
pub fn demon_melee_damage(rand: f64) -> f64 {
    10.0 + 5.0 * rand
}

/// Shambler melee triples: smash (100, 40, 3), swing (100, 20, 3).
pub const SHAM_SMASH: [usize; 3] = [100, 40, 3];
pub const SHAM_SWING: [usize; 3] = [100, 20, 3];

/// `wiz_walk/run/side` idle cadence: a 5-roll picks widle1 above 4.5 or
/// widle2 below 1.5.
pub fn wiz_idle_sounds(roll: f64) -> (bool, bool) {
    (roll > 4.5, roll < 1.5)
}

/// Idle re-arm delay.
pub const WIZ_IDLE_DELAY: f64 = 2.0;

/// `wiz_fast10` slide test: under 500 and visible.
pub fn wiz_slide(distance: f64, visible: bool) -> bool {
    distance < 500.0 && visible
}

/// `wiz_death1` launch velocity: (-200+400r, -200+400r, 100+100r).
pub fn wiz_death_velocity(rand_x: f64, rand_y: f64, rand_z: f64) -> [f64; 3] {
    [
        -200.0 + 400.0 * rand_x,
        -200.0 + 400.0 * rand_y,
        100.0 + 100.0 * rand_z,
    ]
}

/// `tbaby_fly4` hands off to the jump on the 4th count.
pub fn tbaby_fly_should_jump(counter: i64) -> bool {
    counter == 4
}

/// `zombie_cruc` delay: 0.1 + rand * 0.1.
pub fn zombie_cruc_delay(rand: f64) -> f64 {
    0.1 + rand * 0.1
}

/// Zombie grenade offsets by attack frame.
pub fn zombie_grenade_offset(name: &str) -> Option<[f64; 3]> {
    match name {
        "zombie_atta13" => Some([-10.0, -22.0, 30.0]),
        "zombie_attb14" => Some([-10.0, -24.0, 29.0]),
        "zombie_attc12" => Some([-12.0, -19.0, 29.0]),
        _ => None,
    }
}

/// Resurrection heal and wait.
pub const ZOMBIE_PAIN_HEALTH: f64 = 60.0;
pub const ZOMBIE_PAIN_DELAY: f64 = 5.1;

/// Fish bite: within 60, melee (60, 3, 2).
pub const FISH_BITE_RANGE: f64 = 60.0;
pub const FISH_BITE: [usize; 3] = [60, 3, 2];

/// `old_thrash15` re-petals until the 3rd count.
pub fn old_thrash_reenter(counter: i64) -> bool {
    counter != 3
}

/// `bossFace` scan: the first alive player within 4 slots after `current`
/// (a missing current scans from the first player).
pub fn boss_scan(current: Option<usize>, alive: &[bool]) -> Option<usize> {
    let len = alive.len();
    if len == 0 {
        return None;
    }
    let start: i64 = match current {
        Some(index) => index as i64,
        None => -1,
    };
    let steps = 4.min(len) as i64;
    let mut step = 1;
    while step <= steps {
        let index = (start + step).rem_euclid(len as i64) as usize;
        if alive[index] {
            return Some(index);
        }
        step += 1;
    }
    None
}

/// `hknight_walk1/run1` idle hum: rand < 0.2.
pub fn hknight_idle_hum(rand: f64) -> bool {
    rand < 0.2
}

/// Knight sword ring: rand > 0.5 picks sword2.
pub fn sword_pick(rand: f64) -> &'static str {
    if rand > 0.5 {
        "knight/sword2.wav"
    } else {
        "knight/sword1.wav"
    }
}

/// `sham_swingl9/r9` cross hand-off: rand < 0.5.
pub fn sham_cross(rand: f64) -> bool {
    rand < 0.5
}

/// Tarbaby death blast radius.
pub const TARB_DEATH_RADIUS: usize = 120;

/// `sham_magic3` dwell before the lightning cast.
pub const SHAM_MAGIC_DELAY: f64 = 0.3;

/// `demon1_jump10` dwell and shambler light lifetime.
pub const DEMON_JUMP_DELAY: f64 = 3.0;
pub const SHAM_LIGHT_DELAY: f64 = 0.7;
