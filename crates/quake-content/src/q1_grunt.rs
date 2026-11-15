// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 grunt and dog kernels. Port of the pure core of
//! `src/content/q1/base/grunt.ts` (grunt.qc / rottweiler.qc / fight.qc).

/// Grunt shotgun burst: 4 pellets, 0.1 spread.
pub const ARMY_FIRE_PELLETS: i32 = 4;
pub const ARMY_FIRE_SPREAD: f64 = 0.1;
/// Enemy lead factor for the aim.
pub const ARMY_LEAD: f64 = 0.2;
/// Grunt backpack: 5 shells.
pub const GRUNT_SHELLS: f64 = 5.0;
/// Dog leap: forward 300, up 200, origin +1.
pub const DOG_LEAP_FORWARD: f64 = 300.0;
pub const DOG_LEAP_UP: f64 = 200.0;
/// Dog bite: charge 10, within 100, damage 8x the sum of three randoms.
pub const DOG_BITE_RANGE: f64 = 100.0;
pub const DOG_BITE_DAMAGE: f64 = 8.0;

/// Dog bite damage from three randoms.
pub fn dog_bite_damage(r1: f64, r2: f64, r3: f64) -> f64 {
    (r1 + r2 + r3) * 8.0
}

/// Dog bite gate: damageable enemy within 100.
pub fn dog_bite_allowed(distance: f64, can_damage: bool) -> bool {
    can_damage && distance <= 100.0
}

/// Legacy grunt sequence starts: (mode, firstFrame, prefix).
pub fn legacy_start(species: &str, mode: &str, first_frame: i32) -> Option<&'static str> {
    match species {
        "army" => legacy_starts_army(mode, first_frame),
        "dog" => legacy_starts_dog(mode, first_frame),
        _ => None,
    }
}

fn legacy_starts_army(mode: &str, first_frame: i32) -> Option<&'static str> {
    const TABLE: [(&str, i32, &str); 9] = [
        ("stand", 0, "army_stand"),
        ("walk", 90, "army_walk"),
        ("run", 73, "army_run"),
        ("attack", 81, "army_atk"),
        ("pain", 40, "army_pain"),
        ("pain", 46, "army_painb"),
        ("pain", 60, "army_painc"),
        ("death", 8, "army_die"),
        ("death", 18, "army_cdie"),
    ];
    TABLE
        .iter()
        .find(|(name, first, _)| *name == mode && *first == first_frame)
        .map(|(_, _, prefix)| *prefix)
}

fn legacy_starts_dog(mode: &str, first_frame: i32) -> Option<&'static str> {
    const TABLE: [(&str, i32, &str); 9] = [
        ("stand", 69, "dog_stand"),
        ("walk", 78, "dog_walk"),
        ("run", 48, "dog_run"),
        ("attack", 0, "dog_atta"),
        ("leap", 60, "dog_leap"),
        ("pain", 26, "dog_pain"),
        ("pain", 32, "dog_painb"),
        ("death", 8, "dog_die"),
        ("death", 17, "dog_dieb"),
    ];
    TABLE
        .iter()
        .find(|(name, first, _)| *name == mode && *first == first_frame)
        .map(|(_, _, prefix)| *prefix)
}

/// The frame a version 5 legacy cursor corresponds to.
pub fn legacy_grunt_frame(
    species: &str,
    mode: &str,
    first_frame: i32,
    frame_index: i32,
) -> Option<String> {
    legacy_start(species, mode, first_frame).map(|prefix| format!("{}{}", prefix, frame_index + 1))
}

/// Nightmare refire: army_atk7 re-enters atk1 once at skill 3 while visible.
pub fn army_refire(skill: i32, refired: bool, visible: bool) -> bool {
    skill == 3 && !refired && visible
}

/// Hipnotic weapon cycle order.
pub const HIPNOTIC_CYCLE: [&str; 11] = [
    "axe",
    "shotgun",
    "supershotgun",
    "nailgun",
    "supernailgun",
    "grenadelauncher",
    "hipnotic:proximity",
    "rocketlauncher",
    "lightning",
    "hipnotic:laser",
    "hipnotic:mjolnir",
];
/// Rogue weapon cycle order.
pub const ROGUE_CYCLE: [&str; 14] = [
    "axe",
    "rogue:grapple",
    "shotgun",
    "supershotgun",
    "nailgun",
    "rogue:lava-nailgun",
    "supernailgun",
    "rogue:lava-supernailgun",
    "grenadelauncher",
    "rogue:multi-grenade",
    "rocketlauncher",
    "rogue:multi-rocket",
    "lightning",
    "rogue:plasma",
];
/// Missionpack cycle order by pack.
pub fn missionpack_cycle(pack: &str) -> &'static [&'static str] {
    if pack == "hipnotic" { &HIPNOTIC_CYCLE } else { &ROGUE_CYCLE }
}

/// MG3 army attack chance by enemy_range: 0/1/2/else.
pub fn mg3_army_chance(enemy_range: i32) -> f64 {
    match enemy_range {
        0 => 0.9,
        1 => 0.4,
        2 => 0.05,
        _ => 0.0,
    }
}

/// Zombie escape waits (16).
pub const ESCAPE_WAITS: [f64; 16] = [
    0.2, 0.2, 0.2, 0.2, 0.15, 0.15, 0.15, 0.15, 0.15, 0.15, 0.1, 0.1, 0.1, 0.15, 0.15, 0.1,
];
/// Statue gib models.
pub const STATUE_GIBS: [&str; 3] = ["statgib1", "statgib2", "statgib3"];
/// Tarbaby tiers: (skin, health).
pub const TARB_TIERS: [(i32, i32); 3] = [(0, 80), (1, 60), (2, 100)];
/// Tarbaby mitosis roll gate.
pub const MITOSIS_CHANCE: f64 = 0.35;
/// Eel out-of-water damage.
pub const EEL_DRY_DAMAGE: f64 = 6.0;
/// Eel pitch step per tick, wraps at ±10.
pub const EEL_PITCH_STEP: f64 = 1.5;
pub const EEL_PITCH_WRAP: i32 = 10;
/// Eel spawn delay: random*6.
pub const EEL_SPAWN_DELAY: f64 = 6.0;
/// Eel gib threshold.
pub const EEL_GIB_HEALTH: f64 = -12.0;
/// Eel zap radius and base points.
pub const EEL_ZAP_RADIUS: f64 = 85.0;

/// Eel weapon field wrap: >10 becomes -10 then increments.
pub fn eel_pitch_weapon(weapon: i32) -> i32 {
    let w = if weapon > 10 { -10 } else { weapon };
    w + 1
}

/// Eel attack skin sequence 0..5 across attack8..12.
pub fn eel_attack_skin(step: i32) -> Option<i32> {
    if (0..5).contains(&step) { Some(step) } else { None }
}

/// Mummy grenade speed and z, offset y base -24.
pub const MUMMY_GRENADE_SPEED: f64 = 600.0;
pub const MUMMY_GRENADE_Z: f64 = 200.0;
/// Mummy attack pick thresholds.
pub fn mummy_attack_pick(r: f64) -> &'static str {
    if r < 0.3 {
        "mummy_atta1"
    } else if r < 0.6 {
        "mummy_attb1"
    } else {
        "mummy_attc1"
    }
}
/// Mummy spawn health by ambush flag.
pub fn mummy_spawn_health(ambush: bool) -> f64 {
    if ambush { 1000.0 } else { 500.0 }
}
/// Overlord smash damage: 20 + r*10.
pub fn overlord_smash_damage(r: f64) -> f64 {
    20.0 + r * 10.0
}
/// Overlord destination: ahead dot>0.6 and dist>150, radius 64.
pub const OVERLORD_DOT: f64 = 0.6;
pub const OVERLORD_MIN_DIST: f64 = 150.0;
pub const OVERLORD_RADIUS: f64 = 64.0;
/// Scourge tail damage: (r1+r2+r3)*40 (triple random, existing tails vary).
pub fn scourge_tail_damage(r1: f64, r2: f64, r3: f64) -> f64 {
    (r1 + r2 + r3) * 40.0
}
/// Scourge spike speed 1000.
pub const SCOURGE_SPIKE_SPEED: f64 = 1000.0;
/// Lavaman fireball: time scale clamped [1, 1.75], speed 600, z 200.
pub fn lavaman_fire_scale(distance: f64) -> f64 {
    (distance / 380.0).clamp(1.0, 1.75)
}
/// Lavaman side offsets: (forward 40, right ±, up 130/125).
pub fn lavaman_offset(side: i32) -> (f64, f64, f64) {
    if side == 1 { (40.0, 65.0, 130.0) } else { (40.0, -75.0, 125.0) }
}
/// Lavaman attack cooldown: 1 + r.
pub fn lavaman_cooldown(r: f64) -> f64 {
    1.0 + r
}
/// Morph health 2000 (child 200), stab 20+r*10, smack 10+r*10, spread.
pub fn morph_stab_damage(r: f64) -> f64 {
    20.0 + r * 10.0
}
pub fn morph_smack_damage(r: f64) -> f64 {
    10.0 + r * 10.0
}
/// Morph fire spread.
pub fn morph_spread(distance: f64) -> f64 {
    if distance > 400.0 { 0.04 } else { 0.1 }
}
/// Dragon fireball speed: 900 + r*300.
pub fn dragon_fireball_speed(r: f64) -> f64 {
    900.0 + r * 300.0
}
/// Dragon attack cooldown: 4 - skill + r*2.
pub fn dragon_cooldown(skill: i32, r: f64) -> f64 {
    4.0 - skill as f64 + r * 2.0
}
/// Wrath missile: speed 400, homing 550 on skill 3, radius 20, zombie 110.
pub const WRATH_MISSILE_SPEED: f64 = 400.0;
pub const WRATH_RADIUS_DAMAGE: f64 = 20.0;
pub const WRATH_ZOMBIE_DAMAGE: f64 = 110.0;
/// Wrath attack pick by roll.
pub fn wrath_attack_pick(r: f64) -> &'static str {
    if r < 0.25 {
        "wrath_at_a01"
    } else if r < 0.65 {
        "wrath_at_b01"
    } else {
        "wrath_at_c01"
    }
}
/// Wrath death self-damage.
pub const WRATH_DEATH_DAMAGE: f64 = 80.0;
/// Overlord melee pick.
/// Spawn-point blocker (`isSpawnPointEmpty`): actors with solid
/// movement flags, players, thinking entities, or placed items
/// block the point.
pub fn spawn_point_blocked(
    movement_flags: i32,
    is_player: bool,
    has_think: bool,
    placed_item: bool,
) -> bool {
    movement_flags & 32 != 0 || is_player || has_think || placed_item
}

/// Overlord destination classification: a usable point in front of
/// the player (forward dot over 0.6) beyond 150 is preferred.
pub fn overlord_in_cone(dot: f64, distance: f64) -> bool {
    dot > 0.6 && distance > 150.0
}

pub fn overlord_melee_pick(r: f64) -> &'static str {
    if r < 0.33 {
        "overlord_at_a01"
    } else if r < 0.66 {
        "overlord_at_b01"
    } else {
        "overlord_at_c01"
    }
}
/// Scourge: health 300, gib -35, missile cooldown 2+r*2, walk 8, run 18.
pub const SCOURGE_HEALTH: i32 = 300;
/// Scourge missile cooldown.
pub fn scourge_cooldown(r: f64) -> f64 {
    2.0 + 2.0 * r
}
/// Scourge trigger dot gate.
pub const SCOURGE_TRIGGER_DOT: f64 = 0.8;
/// Lavaman awake health: 1250 + 250*skill.
pub fn lavaman_awake_health(skill: i32) -> f64 {
    1250.0 + 250.0 * skill as f64
}
/// Eel gib gate: health below -12.
pub fn eel_gib_due(health: f64) -> bool {
    health < EEL_GIB_HEALTH
}
/// Dragon fire: plasma if r>0.66, count by skill.
pub fn dragon_fire_count(plasma: bool, skill: i32, rand: f64) -> i32 {
    if plasma {
        if skill > 1 { 2 } else { 1 }
    } else {
        (rand * skill as f64 + 0.5).floor() as i32 + 1
    }
}
/// Dragon tail: damage 30 within 250.
pub const DRAGON_TAIL_DAMAGE: f64 = 30.0;
pub const DRAGON_TAIL_RANGE: f64 = 250.0;
/// Morph melee pick.
pub fn morph_melee_pick(r: f64) -> &'static str {
    if r < 0.5 {
        "morph_bigattack01"
    } else if r < 0.75 {
        "morph_attack01"
    } else {
        "morph_knockback01"
    }
}
/// Wrath missile offsets (forward, up, right).
pub fn wrath_missile_offset(attack: i32) -> (f64, f64, f64) {
    match attack {
        1 | 4 => (20.0, 16.0, 0.0),
        2 => (18.0, 10.0, 0.0),
        3 => (12.0, 12.0, 20.0),
        _ => (12.0, 12.0, 0.0),
    }
}
/// Gremlin melee damage.
pub fn gremlin_melee_damage(r: f64) -> f64 {
    10.0 + 5.0 * r
}
/// Gremlin split: cap 2x authored, child offset 80, radius 35.
pub const GREMLIN_SPLIT_CAP: f64 = 2.0;
/// Armagon splatter count.
pub fn armagon_splatter_count(r1: f64, r2: f64) -> f64 {
    (r1 * r2 * 70.0).round()
}
/// Dragon: health 1000, ice speed 800 z200, check delta bounds.
pub const DRAGON_HEALTH: f64 = 1000.0;
/// Charmed: goal offset 300, scan 1500, pick <1000, stop <150, band 120-200.
pub const CHARMED_GOAL_OFFSET: f64 = 300.0;
pub const CHARMED_SCAN: f64 = 1500.0;
/// Charmed hunt state by distance to owner.
pub fn charmed_hunt_state(distance: f64) -> i32 {
    if distance > 200.0 {
        1
    } else if distance < 120.0 {
        3
    } else {
        0
    }
}
/// Hipnotic target dot gate.
pub const HIPNOTIC_DOT: f64 = 0.3;
/// Decoy: health 3000000, walk move 12, footstep bands.
pub const DECOY_HEALTH: f64 = 3000000.0;
pub const DECOY_MOVE: i32 = 12;
/// Decoy footstep pick by roll.
pub fn decoy_footstep(r: f64) -> i32 {
    if r < 0.14 {
        1
    } else if r < 0.29 {
        2
    } else if r < 0.43 {
        3
    } else if r < 0.58 {
        4
    } else if r < 0.72 {
        5
    } else if r < 0.86 {
        6
    } else {
        7
    }
}
/// Path follow: wetsuit 2s.
pub const WETSUIT_SECONDS: f64 = 2.0;
/// Armagon turn step 9, dead band 90/10/5.
pub const ARMAGON_TURN_STEP: f64 = 9.0;
/// Gremlin victim search: base 1000, lastvictim x2, player /1.5, same-class x1.5.
pub const GREMLIN_VICTIM_RANGE: f64 = 1000.0;
/// Gremlin gorge radius and vertical gate.
pub const GREMLIN_GORGE_RANGE: f64 = 700.0;
pub const GREMLIN_GORGE_Z: f64 = 80.0;
/// Armagon: repulse 1500, self-damage 60, close <200, run >450, race 0.5.
pub const ARMAGON_REPULSE: f64 = 1500.0;
pub const ARMAGON_SELF_DAMAGE: f64 = 60.0;
/// Gremlin steal ammo caps.
pub fn gremlin_steal_ammo(weapon: &str, available: i32) -> i32 {
    let cap = match weapon {
        "supershotgun" => 20,
        "grenadelauncher" | "rocketlauncher" | "hipnotic:proximity" => 5,
        _ => 40,
    };
    available.min(cap)
}
/// Helper missile life.
pub const HELPER_MISSILE_SECONDS: f64 = 5.0;
/// Drop-to-floor trace depth and fall flag.
pub const DROP_TRACE_DEPTH: f64 = 256.0;
pub const FALL_FLAG: i32 = 512;
/// Gib sound default.
pub const GIB_SOUND: &str = "player/udeath.wav";
/// Missionpack registration sets.
pub fn missionpack_monsters(pack: &str) -> &'static [&'static str] {
    if pack == "hipnotic" {
        &["scourge", "gremlin", "armagon", "decoy", "army", "dog"]
    } else {
        &["eel", "sword", "wrath", "mummy", "lavaman", "overlord", "morph", "dragon"]
    }
}
/// Sword: health 150, run 14, spawn delay 10, death blink <0.5.
pub const SWORD_HEALTH: f64 = 150.0;
pub fn sword_die_pick(r: f64) -> &'static str {
    if r < 0.5 { "sword_die1" } else { "sword_dieb1" }
}

/// Spawn flags.
pub const SPAWN_LYING: i32 = 2;
pub const SPAWN_AMBUSH: i32 = 4;
pub const SPAWN_SNEAKY: i32 = 8;
/// Lying bounds (min/max).
pub const LYING_BOUNDS: ([f64; 3], [f64; 3]) = ([-16.0, -16.0, -24.0], [16.0, 16.0, -16.0]);

/// Eye offset z: player 22, deathmonster 10, else 25 (no view_ofs field).
pub fn eye_offset_z(player: bool, deathmonster: bool) -> f64 {
    if player { 22.0 } else if deathmonster { 10.0 } else { 25.0 }
}

/// Eel zap points: 45 - max(0, 0.5*distance); self halves.
pub fn eel_zap_points(distance: f64, self_target: bool) -> f64 {
    let mut points = 45.0 - (0.5 * distance).max(0.0);
    if self_target {
        points *= 0.5;
    }
    points
}
/// Human bounds (min/max).
pub const HUMAN_BOUNDS: ([f64; 3], [f64; 3]) = ([-16.0, -16.0, -24.0], [16.0, 16.0, 40.0]);
/// Hull bounds (min/max).
pub const HULL_BOUNDS: ([f64; 3], [f64; 3]) = ([-16.0, -16.0, -24.0], [16.0, 16.0, 32.0]);

/// Mummy grenade damage: 15 + random*15.
pub fn mummy_grenade_damage(rand: f64) -> f64 {
    15.0 + rand * 15.0
}

/// Vore home speed: classic skill 3 -> 350, else 250.
pub fn vore_home_speed(classic: bool, skill: i32) -> f64 {
    if classic && skill == 3 { 350.0 } else { 250.0 }
}
/// Lightning beam damage.
pub const LIGHTNING_DAMAGE: i32 = 10;

/// Dog pain animation by roll: >0.5 pain1, else painb.
pub fn dog_pain_anim(rand: f64) -> &'static str {
    if rand > 0.5 { "dog_pain1" } else { "dog_painb1" }
}

/// Army pain animation by roll: <0.2 pain1, <0.6 painb, else painc.
pub fn army_pain_anim(rand: f64) -> &'static str {
    if rand < 0.2 {
        "army_pain1"
    } else if rand < 0.6 {
        "army_painb1"
    } else {
        "army_painc1"
    }
}
/// `armyCheckAttack` chance by distance.
pub fn army_check_chance(distance: f64) -> f64 {
    if distance < 120.0 { 0.9 } else if distance < 500.0 { 0.4 } else { 0.05 }
}
/// `dogCheckAttack` leap window.
pub fn dog_leap_window(horizontal: f64) -> bool {
    horizontal >= 80.0 && horizontal <= 150.0
}

/// Check-attack range gate: under 1000 and cooled down.
pub fn army_check_range(distance: f64, now: f64, attack_finished: f64) -> bool {
    now >= attack_finished && distance < 1000.0
}

/// `walkBack` yaw: the monster faces away (yaw + 180).
pub fn walk_back_yaw(yaw: f64) -> f64 {
    yaw + 180.0
}

/// `armyFire` aim: enemy origin led by its velocity over 0.2s, relative to
/// the monster origin, normalized (a zero vector stays zero).
pub fn army_aim(
    enemy_origin: [f64; 3],
    enemy_velocity: [f64; 3],
    monster_origin: [f64; 3],
) -> [f64; 3] {
    let dx = (enemy_origin[0] - enemy_velocity[0] * ARMY_LEAD) - monster_origin[0];
    let dy = (enemy_origin[1] - enemy_velocity[1] * ARMY_LEAD) - monster_origin[1];
    let dz = (enemy_origin[2] - enemy_velocity[2] * ARMY_LEAD) - monster_origin[2];
    let magnitude = (dx * dx + dy * dy + dz * dz).sqrt();
    if magnitude == 0.0 {
        [0.0, 0.0, 0.0]
    } else {
        [dx / magnitude, dy / magnitude, dz / magnitude]
    }
}

/// `dogLeap` velocity: forward * 300 plus 200 up.
pub fn dog_leap_velocity(forward: [f64; 3]) -> [f64; 3] {
    [
        forward[0] * DOG_LEAP_FORWARD,
        forward[1] * DOG_LEAP_FORWARD,
        forward[2] * DOG_LEAP_FORWARD + DOG_LEAP_UP,
    ]
}

/// `dogLeap` origin lift: 1 unit up.
pub fn dog_leap_origin(origin: [f64; 3]) -> [f64; 3] {
    [origin[0], origin[1], origin[2] + 1.0]
}

/// `dogCheckAttack` vertical overlap (TS formula with height*0.75 / *0.25).
pub fn dog_check_vertical(
    body_origin_z: f64,
    body_min_z: f64,
    body_max_z: f64,
    target_origin_z: f64,
    target_min_z: f64,
    target_max_z: f64,
) -> bool {
    let height = target_max_z - target_min_z;
    body_origin_z + body_min_z <= target_origin_z + target_min_z + height * 0.75
        && body_origin_z + body_max_z >= target_origin_z + target_min_z + height * 0.25
}

/// `dogCheckAttack`: under 120 is a bite, otherwise a leap needs vertical
/// overlap and horizontal distance in [80, 150].
pub fn dog_check_attack(
    range_distance: f64,
    vertical: bool,
    horizontal: f64,
) -> Option<&'static str> {
    if range_distance < 120.0 {
        Some("melee")
    } else if vertical && horizontal >= 80.0 && horizontal <= 150.0 {
        Some("missile")
    } else {
        None
    }
}

/// `armyCheckAttack`: fires only when cooled down, under 1000 units, and
/// the roll beats the distance chance (roll >= chance holds fire).
pub fn army_check_attack(distance: f64, time: f64, attack_finished: f64, roll: f64) -> bool {
    if time < attack_finished || distance >= 1000.0 {
        return false;
    }
    roll < army_check_chance(distance)
}

/// `armyCheckAttack` strafe-side flip after committing: roll < 0.3.
pub fn army_lefty_flip(roll: f64) -> bool {
    roll < 0.3
}

/// `armyPain` pause: r < 0.2 gives 0.6, otherwise 1.1.
pub fn army_pain_duration(rand: f64) -> f64 {
    if rand < 0.2 {
        0.6
    } else {
        1.1
    }
}

/// `armyPain` sound: r < 0.2 is pain1, otherwise pain2.
pub fn army_pain_sound(rand: f64) -> &'static str {
    if rand < 0.2 {
        "soldier/pain1.wav"
    } else {
        "soldier/pain2.wav"
    }
}

/// `dogJumpTouch` damage: 10 + 10 * rand.
pub fn dog_jump_touch_damage(rand: f64) -> f64 {
    10.0 + 10.0 * rand
}

/// `dogJumpTouch` speed gate: strictly above 300.
pub fn dog_jump_touch_speed(speed: f64) -> bool {
    speed > 300.0
}

/// `dogJumpTouch` gated cooldown after a hit: time + 0.5.
pub fn dog_jump_touch_cooldown(time: f64) -> f64 {
    time + 0.5
}

/// `dogJumpTouch` landing: ledge edge keeps running, ground leaps again.
pub fn dog_jump_touch_landing(check_bottom: bool, grounded: bool) -> Option<&'static str> {
    if check_bottom {
        Some("dog_run1")
    } else if grounded {
        Some("dog_leap1")
    } else {
        None
    }
}

/// `gruntAction` walk-back distances for the cdie frames.
pub fn grunt_frame_walk(name: &str) -> Option<f64> {
    match name {
        "army_cdie2" => Some(5.0),
        "army_cdie3" => Some(4.0),
        "army_cdie4" => Some(13.0),
        "army_cdie5" => Some(3.0),
        "army_cdie6" => Some(4.0),
        _ => None,
    }
}

/// `gruntAction` frames that drop the grunt shells.
pub fn grunt_frame_drops(name: &str) -> bool {
    matches!(name, "army_die3" | "army_cdie3")
}

#[cfg(test)]
mod grunt_tests {
    use super::*;

    #[test]
    fn constants_cases() {
        assert_eq!((ARMY_FIRE_PELLETS, ARMY_FIRE_SPREAD), (4, 0.1));
        assert_eq!(GRUNT_SHELLS, 5.0);
        assert_eq!((DOG_LEAP_FORWARD, DOG_LEAP_UP), (300.0, 200.0));
        assert_eq!(dog_bite_damage(0.5, 0.5, 0.5), 12.0);
        assert!(dog_bite_allowed(100.0, true));
        assert!(!dog_bite_allowed(101.0, true));
        assert!(!dog_bite_allowed(50.0, false));
    }

    #[test]
    fn legacy_cases() {
        assert_eq!(
            legacy_grunt_frame("army", "run", 73, 0),
            Some("army_run1".to_string())
        );
        assert_eq!(
            legacy_grunt_frame("army", "run", 73, 7),
            Some("army_run8".to_string())
        );
        assert_eq!(
            legacy_grunt_frame("army", "death", 18, 2),
            Some("army_cdie3".to_string())
        );
        assert_eq!(
            legacy_grunt_frame("dog", "death", 17, 0),
            Some("dog_dieb1".to_string())
        );
        assert_eq!(
            legacy_grunt_frame("dog", "attack", 0, 3),
            Some("dog_atta4".to_string())
        );
        assert_eq!(
            legacy_grunt_frame("dog", "leap", 60, 0),
            Some("dog_leap1".to_string())
        );
        assert_eq!(legacy_grunt_frame("army", "nope", 0, 0), None);
        assert_eq!(legacy_grunt_frame("frog", "run", 24, 0), None);
        assert!(army_refire(3, false, true));
        assert!(!army_refire(2, false, true));
        assert!(!army_refire(3, true, true));
        assert!(army_check_range(500.0, 10.0, 5.0));
        assert!(!army_check_range(1000.0, 10.0, 5.0));
        assert!(!army_check_range(100.0, 10.0, 11.0));
        assert_eq!(army_check_chance(100.0), 0.9);
        assert_eq!(army_pain_anim(0.1), "army_pain1");
        assert_eq!(dog_pain_anim(0.9), "dog_pain1");
        assert_eq!(vore_home_speed(true, 3), 350.0);
        assert_eq!(vore_home_speed(true, 2), 250.0);
        assert_eq!(mummy_grenade_damage(0.5), 22.5);
        assert_eq!(eel_zap_points(0.0, false), 45.0);
        assert_eq!(HUMAN_BOUNDS.1, [16.0, 16.0, 40.0]);
        assert_eq!(eye_offset_z(true, false), 22.0);
        assert_eq!(eye_offset_z(false, true), 10.0);
        assert_eq!(SPAWN_LYING, 2);
        assert_eq!(LYING_BOUNDS.1, [16.0, 16.0, -16.0]);
        assert_eq!(ESCAPE_WAITS.len(), 16);
        assert_eq!(ESCAPE_WAITS[0], 0.2);
        assert_eq!(TARB_TIERS[2], (2, 100));
        assert_eq!(MITOSIS_CHANCE, 0.35);
        assert_eq!(eel_pitch_weapon(10), 11);
        assert_eq!(eel_pitch_weapon(11), -9);
        assert_eq!(eel_attack_skin(4), Some(4));
        assert_eq!(mummy_attack_pick(0.5), "mummy_attb1");
        assert_eq!(mummy_spawn_health(true), 1000.0);
        assert_eq!(overlord_smash_damage(0.5), 25.0);
        assert!(spawn_point_blocked(32, false, false, false));
        assert!(spawn_point_blocked(0, true, false, false));
        assert!(spawn_point_blocked(0, false, true, false));
        assert!(spawn_point_blocked(0, false, false, true));
        assert!(!spawn_point_blocked(0, false, false, false));
        assert!(overlord_in_cone(0.61, 151.0));
        assert!(!overlord_in_cone(0.6, 151.0));
        assert!(!overlord_in_cone(0.61, 150.0));
        assert_eq!(scourge_tail_damage(0.5, 0.5, 0.5), 60.0);
        assert_eq!(OVERLORD_DOT, 0.6);
        assert_eq!(lavaman_fire_scale(760.0), 1.75);
        assert_eq!(lavaman_fire_scale(100.0), 1.0);
        assert_eq!(sword_die_pick(0.7), "sword_dieb1");
        assert_eq!(dragon_fireball_speed(0.5), 1050.0);
        assert_eq!(morph_spread(500.0), 0.04);
        assert_eq!(wrath_missile_offset(3), (12.0, 12.0, 20.0));
        assert_eq!(wrath_attack_pick(0.5), "wrath_at_b01");
        assert_eq!(gremlin_melee_damage(0.5), 12.5);
        assert_eq!(armagon_splatter_count(0.5, 0.5), 18.0);
        assert_eq!(charmed_hunt_state(250.0), 1);
        assert_eq!(charmed_hunt_state(100.0), 3);
        assert_eq!(charmed_hunt_state(150.0), 0);
        assert_eq!(decoy_footstep(0.95), 7);
        assert_eq!(decoy_footstep(0.05), 1);
        assert!(dog_leap_window(100.0));
        assert_eq!(mg3_army_chance(0), 0.9);
        assert_eq!(mg3_army_chance(3), 0.0);
        assert_eq!(HIPNOTIC_CYCLE.len(), 11);
        assert_eq!(missionpack_cycle("rogue").len(), 14);
    }

    #[test]
    fn walk_back_and_aim() {
        assert_eq!(walk_back_yaw(135.0), 315.0);
        assert_eq!(army_aim([100.0, 0.0, 0.0], [50.0, 0.0, 0.0], [0.0, 0.0, 0.0]), [1.0, 0.0, 0.0]);
        assert_eq!(army_aim([0.0, 0.0, 10.0], [0.0, 0.0, 0.0], [0.0, 0.0, 0.0]), [0.0, 0.0, 1.0]);
        assert_eq!(army_aim([7.0, 7.0, 7.0], [0.0, 0.0, 0.0], [7.0, 7.0, 7.0]), [0.0, 0.0, 0.0]);
        assert_eq!(dog_leap_velocity([0.0, 0.0, 1.0]), [0.0, 0.0, 500.0]);
        assert_eq!(dog_leap_origin([0.0, 0.0, 9.0]), [0.0, 0.0, 10.0]);
    }

    #[test]
    fn check_attack_boundaries() {
        assert_eq!(dog_check_attack(119.99, false, 999.0), Some("melee"));
        assert_eq!(dog_check_attack(150.0, true, 80.0), Some("missile"));
        assert_eq!(dog_check_attack(150.0, true, 79.99), None);
        assert!(dog_check_vertical(0.0, 0.0, 56.0, 0.0, 0.0, 56.0));
        assert!(!dog_check_vertical(1000.0, 0.0, 56.0, 0.0, 0.0, 56.0));
        assert!(army_check_attack(119.0, 20.0, 20.0, 0.89));
        assert!(army_check_attack(120.0, 20.0, 19.0, 0.39));
        assert!(!army_check_attack(120.0, 20.0, 19.0, 0.4));
        assert!(army_check_attack(500.0, 20.0, 19.0, 0.04));
        assert!(!army_check_attack(500.0, 20.0, 19.0, 0.05));
        assert!(!army_check_attack(1000.0, 20.0, 19.0, 0.0));
        assert!(!army_check_attack(100.0, 18.0, 19.0, 0.0));
        assert!(army_lefty_flip(0.0));
        assert!(!army_lefty_flip(0.3));
    }

    #[test]
    fn pain_and_jump_touch() {
        assert_eq!(army_pain_duration(0.0), 0.6);
        assert_eq!(army_pain_duration(0.2), 1.1);
        assert_eq!(army_pain_sound(0.0), "soldier/pain1.wav");
        assert_eq!(army_pain_sound(0.99), "soldier/pain2.wav");
        assert_eq!(dog_jump_touch_damage(0.5), 15.0);
        assert!(!dog_jump_touch_speed(299.0));
        assert_eq!(dog_jump_touch_cooldown(3.0), 3.5);
        assert_eq!(dog_jump_touch_landing(true, true), Some("dog_run1"));
        assert_eq!(dog_jump_touch_landing(false, true), Some("dog_leap1"));
        assert_eq!(dog_jump_touch_landing(false, false), None);
        assert_eq!(grunt_frame_walk("army_cdie2"), Some(5.0));
        assert_eq!(grunt_frame_walk("army_cdie5"), Some(3.0));
        assert_eq!(grunt_frame_walk("dog_atta4"), None);
        assert!(grunt_frame_drops("army_cdie3"));
        assert!(!grunt_frame_drops("army_cdie4"));
    }
}
