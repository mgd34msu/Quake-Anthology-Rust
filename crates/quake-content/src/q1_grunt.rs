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
    if pack == "hipnotic" {
        &HIPNOTIC_CYCLE
    } else {
        &ROGUE_CYCLE
    }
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
    if (0..5).contains(&step) {
        Some(step)
    } else {
        None
    }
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
    if ambush {
        1000.0
    } else {
        500.0
    }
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
    if side == 1 {
        (40.0, 65.0, 130.0)
    } else {
        (40.0, -75.0, 125.0)
    }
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
    if distance > 400.0 {
        0.04
    } else {
        0.1
    }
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
        if skill > 1 {
            2
        } else {
            1
        }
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
        &[
            "eel", "sword", "wrath", "mummy", "lavaman", "overlord", "morph", "dragon",
        ]
    }
}
/// Sword: health 150, run 14, spawn delay 10, death blink <0.5.
pub const SWORD_HEALTH: f64 = 150.0;
pub fn sword_die_pick(r: f64) -> &'static str {
    if r < 0.5 {
        "sword_die1"
    } else {
        "sword_dieb1"
    }
}

/// Spawn flags.
pub const SPAWN_LYING: i32 = 2;
pub const SPAWN_AMBUSH: i32 = 4;
pub const SPAWN_SNEAKY: i32 = 8;
/// Lying bounds (min/max).
pub const LYING_BOUNDS: ([f64; 3], [f64; 3]) = ([-16.0, -16.0, -24.0], [16.0, 16.0, -16.0]);

/// Eye offset z: player 22, deathmonster 10, else 25 (no view_ofs field).
pub fn eye_offset_z(player: bool, deathmonster: bool) -> f64 {
    if player {
        22.0
    } else if deathmonster {
        10.0
    } else {
        25.0
    }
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
    if classic && skill == 3 {
        350.0
    } else {
        250.0
    }
}
/// Lightning beam damage.
pub const LIGHTNING_DAMAGE: i32 = 10;

/// Dog pain animation by roll: >0.5 pain1, else painb.
pub fn dog_pain_anim(rand: f64) -> &'static str {
    if rand > 0.5 {
        "dog_pain1"
    } else {
        "dog_painb1"
    }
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
    if distance < 120.0 {
        0.9
    } else if distance < 500.0 {
        0.4
    } else {
        0.05
    }
}
/// `dogCheckAttack` leap window.
pub fn dog_leap_window(horizontal: f64) -> bool {
    (80.0..=150.0).contains(&horizontal)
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
    } else if vertical && (80.0..=150.0).contains(&horizontal) {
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

// --- Live action bodies (base/grunt.ts) ---
use crate::q1_entity_services::{Q1EntityServices, Q1HostEvent};

fn f_g(x: f64) -> f64 {
    (x as f32) as f64
}

fn emit_g(game: &Q1EntityServices, kind: &str, detail: &str, token: Option<u64>) {
    game.host.emit(&Q1HostEvent {
        kind: kind.to_string(),
        detail: detail.to_string(),
        token,
        at: token
            .and_then(|t| game.entity(t))
            .map(|e| e.origin)
            .unwrap_or([0.0; 3]),
    });
}

fn origin_g(game: &Q1EntityServices, token: u64) -> [f64; 3] {
    game.entity(token).map(|e| e.origin).unwrap_or([0.0; 3])
}

fn eye_g(game: &Q1EntityServices, token: u64) -> Option<[f64; 3]> {
    let e = game.entity(token)?;
    let off = if e.fields.contains_key("view_ofs") {
        e.vector("view_ofs")
    } else {
        [0.0, 0.0, 25.0]
    };
    Some([
        f_g(e.origin[0] + off[0]),
        f_g(e.origin[1] + off[1]),
        f_g(e.origin[2] + off[2]),
    ])
}

fn visible_g(game: &Q1EntityServices, token: u64, target: u64) -> bool {
    let (Some(a), Some(b)) = (eye_g(game, token), eye_g(game, target)) else {
        return false;
    };
    game.trace(a, b, Some(token), false).fraction == 1.0
}

fn face_g(game: &mut Q1EntityServices, token: u64) {
    let Some(enemy) = game.entity(token).and_then(|e| e.monster_enemy) else {
        return;
    };
    if !game.contains(enemy) {
        return;
    }
    let d = [
        origin_g(game, enemy)[0] - origin_g(game, token)[0],
        origin_g(game, enemy)[1] - origin_g(game, token)[1],
        origin_g(game, enemy)[2] - origin_g(game, token)[2],
    ];
    if let Some(a) = game.entity_mut(token) {
        a.ideal_yaw = crate::q1_types::yaw_for(d);
    }
}

fn sound_g(game: &Q1EntityServices, token: u64, path: &str) {
    emit_g(game, "sound", path, Some(token));
}

/// `dropShells` (`grunt.ts`): clear solid, relink, drop 5 shells.
pub fn drop_shells_live(game: &mut Q1EntityServices, token: u64) {
    if let Some(a) = game.entity_mut(token) {
        a.solid = "none".to_string();
    }
    game.link(token);
    let _ = crate::q1_base_live::drop_backpack(game, origin_g(game, token), None, 5, 0, 0, 0);
}

/// `walkBack` (`grunt.ts`): step away backwards (host `walkMove`).
/// The physics step stays a host remainder, recorded as `walk-back`.
pub fn walk_back_live(game: &mut Q1EntityServices, token: u64, distance: f64) {
    let yaw = walk_back_yaw(game.entity(token).map(|e| e.angles[1]).unwrap_or(0.0));
    emit_g(game, "walk-back", &format!("{yaw}:{distance}"), Some(token));
}

/// `armyFire` (`grunt.ts`): face, rifle sound, 4-pellet burst at the led
/// enemy origin, then the muzzleflash effect. Ballistics stay a
/// `fire-bullets` host remainder carrying the led direction and the
/// actor `v_angle` (the `MonsterDriver` path computes the same aim via
/// the `army_aim` kernel).
pub fn army_fire_live(game: &mut Q1EntityServices, token: u64) {
    face_g(game, token);
    sound_g(game, token, "soldier/sattck1.wav");
    let Some(enemy) = game.entity(token).and_then(|e| e.monster_enemy) else {
        return;
    };
    if !game.contains(enemy) {
        return;
    }
    let dir = army_aim(
        origin_g(game, enemy),
        game.entity(enemy).map(|e| e.velocity).unwrap_or([0.0; 3]),
        origin_g(game, token),
    );
    let angle = game
        .entity(token)
        .map(|e| e.vector("v_angle"))
        .unwrap_or([0.0; 3]);
    emit_g(
        game,
        "fire-bullets",
        &format!("army:{dir:?}:{angle:?}"),
        Some(token),
    );
    emit_g(game, "effect", "muzzleflash", Some(token));
}

fn play_g(game: &mut Q1EntityServices, token: u64, frame: &str) {
    if let Some(a) = game.entity_mut(token) {
        a.fields.insert("pack.frame".to_string(), frame.to_string());
    }
    emit_g(game, "frame", frame, Some(token));
}

fn num_g(game: &Q1EntityServices, token: u64, key: &str) -> f64 {
    game.entity(token).map(|e| e.number(key)).unwrap_or(0.0)
}

fn range_eye_g(game: &Q1EntityServices, from: u64, to: u64) -> f64 {
    match (eye_g(game, from), eye_g(game, to)) {
        (Some(a), Some(b)) => {
            let dx = b[0] - a[0];
            let dy = b[1] - a[1];
            let dz = b[2] - a[2];
            (dx * dx + dy * dy + dz * dz).sqrt()
        }
        _ => f64::INFINITY,
    }
}

fn range_origin_g(game: &Q1EntityServices, from: u64, to: u64) -> f64 {
    let a = origin_g(game, from);
    let b = origin_g(game, to);
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    let dz = b[2] - a[2];
    (dx * dx + dy * dy + dz * dz).sqrt()
}

fn velocity_len_g(game: &Q1EntityServices, token: u64) -> f64 {
    let v = game.entity(token).map(|e| e.velocity).unwrap_or([0.0; 3]);
    (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
}

fn attack_finished_g(game: &mut Q1EntityServices, token: u64, seconds: f64) {
    let stamp = game.edition_rerelease || game.skill != 3;
    let until = f_g(game.time + seconds);
    if let Some(a) = game.entity_mut(token) {
        a.monster_refired = false;
        if stamp {
            a.monster_attack_finished = until;
        }
    }
}

/// `checkBottom` probe over installed hulls, mirroring the trace
/// shape of `LiveMonsterHost::check_bottom` in `q1_base_live`:
/// the center shaft plus the four corners, with 18 of vertical
/// tolerance between the center hit and each corner hit.
fn check_bottom_g(game: &Q1EntityServices, token: u64) -> bool {
    let Some(entity) = game.entity(token) else {
        return false;
    };
    const STEP: f64 = 18.0;
    let min = [
        f_g(entity.origin[0] + entity.bounds_min[0]),
        f_g(entity.origin[1] + entity.bounds_min[1]),
        f_g(entity.origin[2] + entity.bounds_min[2]),
    ];
    let max = [
        f_g(entity.origin[0] + entity.bounds_max[0]),
        f_g(entity.origin[1] + entity.bounds_max[1]),
        f_g(entity.origin[2] + entity.bounds_max[2]),
    ];
    let middle = [
        f_g((min[0] + max[0]) * 0.5),
        f_g((min[1] + max[1]) * 0.5),
        min[2],
    ];
    let end_z = f_g(min[2] - 2.0 * STEP);
    let middle_trace = game.trace(middle, [middle[0], middle[1], end_z], Some(token), false);
    if middle_trace.fraction == 1.0 {
        return false;
    }
    let middle_height = middle_trace.end[2];
    for &x in &[min[0], max[0]] {
        for &y in &[min[1], max[1]] {
            let corner = game.trace([x, y, min[2]], [x, y, end_z], Some(token), false);
            if corner.fraction == 1.0 || middle_height - corner.end[2] > STEP {
                return false;
            }
        }
    }
    true
}

fn dog_leap_touch_g(game: &Q1EntityServices, token: u64) -> String {
    let prefix = game
        .entity(token)
        .and_then(|e| e.fields.get("source.monsterCallbackPrefix").cloned());
    crate::q1_base_grunt::dog_leap_touch(prefix.as_deref())
}

/// `dogLeap` (`grunt.ts`): face, arm the jump touch, hop one unit
/// up and throw forward 300, rising 200, airborne. The touch is
/// the monster source callback prefix, or `base` without one.
pub fn dog_leap_live(game: &mut Q1EntityServices, token: u64) {
    dog_leap_live_with_touch(game, token, None);
}

/// `dogLeap` with an explicit touch override (the TS `touch`
/// parameter, defaulting to the source jump callback).
pub fn dog_leap_live_with_touch(game: &mut Q1EntityServices, token: u64, touch: Option<&str>) {
    face_g(game, token);
    let touch_name = touch
        .map(|t| t.to_string())
        .unwrap_or_else(|| dog_leap_touch_g(game, token));
    if let Some(a) = game.entity_mut(token) {
        a.touch = Some(touch_name);
        let forward = crate::q1_types::vectors(a.angles).forward;
        a.origin = dog_leap_origin(a.origin);
        a.velocity = dog_leap_velocity(forward);
        a.ground = None;
        a.movement_flags &= !512;
    }
}

/// `dogBite` (`grunt.ts`): charge the enemy, then bite for
/// triple-random damage when it can be hurt inside origin
/// distance 100 (the charge step itself is host movement; mode
/// plus event record the call).
pub fn dog_bite_live(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    let Some(enemy) = game.entity(token).and_then(|e| e.monster_enemy) else {
        return Ok(());
    };
    if let Some(a) = game.entity_mut(token) {
        a.monster_mode = "charge".to_string();
    }
    emit_g(game, "ai-charge", "10", Some(token));
    if !game.contains(enemy) {
        return Ok(());
    }
    let distance = range_origin_g(game, token, enemy);
    if game.can_damage(enemy, token) && distance <= DOG_BITE_RANGE {
        let damage = dog_bite_damage(game.host.random(), game.host.random(), game.host.random());
        game.damage(enemy, token, Some(token), f_g(damage), "dog_bite")?;
    }
    Ok(())
}

/// `armyCheckAttack` (`grunt.ts`): the eye trace must reach the
/// enemy (monsters block), then the distance ladder rolls;
/// committing clears the refire latch through `attackFinished`
/// and may flip the strafe side. The trace contents leg
/// (`inOpen && inWater` needs world contents) stays a host
/// remainder, since `Q1Trace` carries no contents fields.
pub fn army_check_attack_live(game: &mut Q1EntityServices, token: u64) -> bool {
    let Some(enemy) = game.entity(token).and_then(|e| e.monster_enemy) else {
        return false;
    };
    let (Some(start), Some(end)) = (eye_g(game, token), eye_g(game, enemy)) else {
        return false;
    };
    let distance = range_eye_g(game, token, enemy);
    let until = game
        .entity(token)
        .map(|e| e.monster_attack_finished)
        .unwrap_or(0.0);
    if !army_check_range(distance, game.time, until) {
        return false;
    }
    if game.trace(start, end, Some(token), true).actor != Some(enemy) {
        return false;
    }
    if game.host.random() >= army_check_chance(distance) {
        return false;
    }
    play_g(game, token, "army_atk1");
    let roll = game.host.random();
    attack_finished_g(game, token, 1.0 + roll);
    if army_lefty_flip(game.host.random()) {
        let lefty = num_g(game, token, "lefty") == 0.0;
        if let Some(a) = game.entity_mut(token) {
            a.fields.insert(
                "lefty".to_string(),
                if lefty {
                    "1".to_string()
                } else {
                    "0".to_string()
                },
            );
        }
    }
    true
}

/// `dogCheckAttack` (`grunt.ts`): bite inside eye range 120,
/// else leap through the 80-150 horizontal band when the
/// vertical spans overlap.
pub fn dog_check_attack_live(game: &mut Q1EntityServices, token: u64) -> bool {
    let Some(enemy) = game.entity(token).and_then(|e| e.monster_enemy) else {
        return false;
    };
    let range = range_eye_g(game, token, enemy);
    if range < 120.0 {
        if let Some(a) = game.entity_mut(token) {
            a.attack_state = "melee".to_string();
        }
        return true;
    }
    let (Some(own), Some(tgt)) = (game.entity(token), game.entity(enemy)) else {
        return false;
    };
    let vertical = dog_check_vertical(
        own.origin[2],
        own.bounds_min[2],
        own.bounds_max[2],
        tgt.origin[2],
        tgt.bounds_min[2],
        tgt.bounds_max[2],
    );
    let dx = tgt.origin[0] - own.origin[0];
    let dy = tgt.origin[1] - own.origin[1];
    let horizontal = (dx * dx + dy * dy).sqrt();
    match dog_check_attack(range, vertical, horizontal) {
        Some(state) => {
            if let Some(a) = game.entity_mut(token) {
                a.attack_state = state.to_string();
            }
            true
        }
        None => false,
    }
}

/// `armyPain` (`grunt.ts`): one roll drives the pause window,
/// the pain frame and the pain sound together.
pub fn army_pain_live(game: &mut Q1EntityServices, token: u64) {
    let until = game
        .entity(token)
        .map(|e| e.monster_pain_finished)
        .unwrap_or(0.0);
    if until > game.time {
        return;
    }
    let r = game.host.random();
    let next = f_g(game.time + army_pain_duration(r));
    if let Some(a) = game.entity_mut(token) {
        a.monster_pain_finished = next;
    }
    play_g(game, token, army_pain_anim(r));
    sound_g(game, token, army_pain_sound(r));
}

/// `dogPain` (`grunt.ts`): yelp, then either pain sequence at
/// even odds.
pub fn dog_pain_live(game: &mut Q1EntityServices, token: u64) {
    sound_g(game, token, "dog/dpain1.wav");
    play_g(game, token, dog_pain_anim(game.host.random()));
}

/// `dogJumpTouch` (`grunt.ts`): damage anything hittable over
/// speed 300; land running with the ledge probe below, leap
/// again off a grounded edge, otherwise keep flying. The
/// source gate reads the actor's `jump_attack_gate` and
/// `source_item_start` field ledger (unset means ungated, the
/// same default the `MonsterDriver` carries for base monsters).
pub fn dog_jump_touch_live(
    game: &mut Q1EntityServices,
    token: u64,
    other: u64,
) -> Result<(), String> {
    if game.health(token) <= 0.0 {
        return Ok(());
    }
    let gated = crate::q1_base_grunt::dog_jump_touch_gated(
        num_g(game, token, "jump_attack_gate") != 0.0,
        num_g(game, token, "source_item_start") != 0.0,
    );
    let attack_finished = game
        .entity(token)
        .map(|e| e.monster_attack_finished)
        .unwrap_or(0.0);
    let speed = velocity_len_g(game, token);
    if game.can_take_damage(other)
        && (!gated || attack_finished < game.time)
        && dog_jump_touch_speed(speed)
    {
        let damage = dog_jump_touch_damage(game.host.random());
        game.damage(other, token, Some(token), f_g(damage), "dog_jump")?;
        if gated {
            let until = dog_jump_touch_cooldown(game.time);
            if let Some(a) = game.entity_mut(token) {
                a.monster_attack_finished = until;
            }
        }
    }
    let grounded = game
        .entity(token)
        .map(|e| e.ground.is_some())
        .unwrap_or(false);
    if let Some(frame) = dog_jump_touch_landing(check_bottom_g(game, token), grounded) {
        if let Some(a) = game.entity_mut(token) {
            a.touch = None;
        }
        play_g(game, token, frame);
    }
    Ok(())
}

/// `gruntAction` live dispatch for the army/dog frames owned by
/// this slice (`base/grunt.ts`): `army_atk5` fires, `army_atk7`
/// refires once on nightmare while visible,
/// `army_die3`/`army_cdie3` drop the shells,
/// `army_cdie2`..`army_cdie6` walk back, `dog_atta4` bites and
/// `dog_leap2` leaps. Other frames return false here.
pub fn grunt_action_live(game: &mut Q1EntityServices, token: u64, frame: &str) -> bool {
    match frame {
        "army_atk5" => {
            face_g(game, token);
            army_fire_live(game, token);
            true
        }
        "army_atk7" => {
            face_g(game, token);
            let refired = game
                .entity(token)
                .map(|e| e.monster_refired)
                .unwrap_or(false);
            let enemy = game.entity(token).and_then(|e| e.monster_enemy);
            let seen = enemy.is_some_and(|e| game.contains(e) && visible_g(game, token, e));
            if army_refire(game.skill, refired, seen) {
                if let Some(a) = game.entity_mut(token) {
                    a.monster_refired = true;
                    a.fields
                        .insert("pack.frame".to_string(), "army_atk1".to_string());
                }
                emit_g(game, "frame", "army_atk1", Some(token));
            }
            true
        }
        "army_die3" => {
            drop_shells_live(game, token);
            true
        }
        "army_cdie3" => {
            drop_shells_live(game, token);
            walk_back_live(game, token, 4.0);
            true
        }
        "army_cdie2" | "army_cdie4" | "army_cdie5" | "army_cdie6" => {
            if let Some(distance) = grunt_frame_walk(frame) {
                walk_back_live(game, token, distance);
            }
            true
        }
        "dog_atta4" => {
            let _ = dog_bite_live(game, token);
            true
        }
        "dog_leap2" => {
            dog_leap_live(game, token);
            true
        }
        _ => false,
    }
}
