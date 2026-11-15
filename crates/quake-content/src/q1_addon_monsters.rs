// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 addon monster kernels. Pure core of
//! `src/content/q1/addons/monsters/ordinary/classic.ts`,
//! `ordinary/nightmare.ts`.

fn f(value: f64) -> f64 {
    f32::from_le_bytes((value as f32).to_le_bytes()) as f64
}

/// Morph stab damage: random*10 + 20.
pub fn morph_stab_damage(rand: f64) -> f64 {
    rand * 10.0 + 20.0
}
/// Morph smack damage: random*10 + 10.
pub fn morph_smack_damage(rand: f64) -> f64 {
    rand * 10.0 + 10.0
}

/// Overlord smash damage: 20 + 10*rand.
pub fn overlord_smash_damage(rand: f64) -> f64 {
    20.0 + 10.0 * rand
}

/// Dragon fireball speed: random*300 + 900.
pub fn dragon_fireball_speed(rand: f64) -> f64 {
    rand * 300.0 + 900.0
}

/// Wrath missile forward/up by attack: 1/4 -> 20/16, 2 -> 18/10, else 12/12.
pub fn wrath_offset(attack: i32) -> (f64, f64) {
    if attack == 1 || attack == 4 {
        (20.0, 16.0)
    } else if attack == 2 {
        (18.0, 10.0)
    } else {
        (12.0, 12.0)
    }
}
/// Scourge tail damage: (r+r+r)*40.
pub fn scourge_tail_damage(r1: f64, r2: f64, r3: f64) -> f64 {
    (r1 + r2 + r3) * 40.0
}

/// Gremlin steal ammo cap: supershotgun 20, gl/rl/prox 5, else 40.
pub fn gremlin_steal_cap(weapon: &str) -> i32 {
    if weapon == "supershotgun" {
        20
    } else if weapon == "grenadelauncher" || weapon == "rocketlauncher" || weapon == "hipnotic:proximity" {
        5
    } else {
        40
    }
}

/// Gremlin victim range weighting: last x2, player /1.5, same x1.5.
pub fn gremlin_victim_range(base: f64, last: bool, player: bool, same: bool) -> f64 {
    let mut range = base;
    if last {
        range *= 2.0;
    }
    if player {
        range /= 1.5;
    }
    if same {
        range *= 1.5;
    }
    range
}

/// Gremlin shotgun pellets: double 14, single 6.
pub fn gremlin_shotgun_pellets(double: bool) -> i32 {
    if double { 14 } else { 6 }
}

/// Hipnotic weapon rank: lightning 1..mjolnir 9, default 10.
pub fn hipnotic_weapon_rank(weapon: &str) -> usize {
    match weapon {
        "lightning" => 1,
        "rocketlauncher" => 2,
        "hipnotic:laser" => 3,
        "supernailgun" => 4,
        "hipnotic:proximity" => 5,
        "grenadelauncher" => 6,
        "supershotgun" => 7,
        "nailgun" => 8,
        "hipnotic:mjolnir" => 9,
        _ => 10,
    }
}

/// Gremlin melee damage: 10 + 5*rand.
pub fn gremlin_melee_damage(rand: f64) -> f64 {
    10.0 + 5.0 * rand
}

/// Gremlin gorge candidate gate: z-gap, range.
pub const GREMLIN_GORGE_Z: f64 = 80.0;
pub const GREMLIN_GORGE_RANGE: f64 = 700.0;
/// Gremlin gorge pursuit: melee <45, approach <130.
pub fn gremlin_gorge_action(range: f64) -> &'static str {
    if range < 45.0 {
        "melee"
    } else if range < 130.0 {
        "approach"
    } else {
        "chase"
    }
}
/// Gremlin run damage in water.
pub const GREMLIN_WATER_DAMAGE: f64 = 2000.0;
/// Gremlin projectile speed.
pub const GREMLIN_SHOT_SPEED: f64 = 1000.0;
/// Gremlin lightning discharge cells factor.
pub const GREMLIN_DISCHARGE_CELLS: f64 = 35.0;
/// Gremlin steal lastvictim roll gate ( >0.65 keeps victim).
pub const GREMLIN_STEAL_ROLL: f64 = 0.65;
/// Gremlin run frame bump with a stolen weapon.
pub const GREMLIN_RUN_BUMP: i32 = 164 - 29;
/// Gremlin gorge gate: vertical gap and probability range.
pub fn gremlin_gorge_gate(z_gap: f64, gorging: bool, distance: f64, rand: f64) -> bool {
    z_gap < GREMLIN_GORGE_Z && !gorging && distance < GREMLIN_GORGE_RANGE * rand
}
/// Gremlin victim search extent.
pub const GREMLIN_VICTIM_RANGE: f64 = 1000.0;
/// Gremlin victim candidate gate.
pub fn gremlin_victim_gate(flags: i32, visible: bool, health: i32, self_id: bool) -> bool {
    flags & 128 == 0 && flags & 40 != 0 && visible && health > 0 && !self_id
}

/// Dog species constants.
pub const DOG_HEALTH: usize = 25;
pub const DOG_GIB_HEALTH: i32 = -35;
pub const DOG_BOUNDS: [f64; 6] = [-32.0, -32.0, -24.0, 32.0, 32.0, 64.0];
pub const DOG_SIGHT_SOUND: &str = "dog/dsight.wav";
pub const DOG_STAND: &str = "dog_stand1";
pub const DOG_WALK: &str = "dog_walk1";
pub const DOG_RUN: &str = "dog_run1";
/// Army die frame: 7+i for i in 1..=10.
pub fn army_die_frame(index: usize) -> usize {
    7 + index
}
/// Army cdie frame: 17+i for i in 1..=11.
pub fn army_cdie_frame(index: usize) -> usize {
    17 + index
}
/// Army die terminal frame.
pub fn army_die_next(index: usize) -> usize {
    if index == 10 {
        10
    } else {
        index + 1
    }
}
/// Nightmare attack cap: 3 + floor(rand*2+0.5) - bloody.
pub fn nightmare_cap(rand: f64, bloody: bool) -> i32 {
    3 + (rand * 2.0 + 0.5).floor() as i32 - if bloody { 1 } else { 0 }
}
/// Nightmare check active: skill > 2.
pub fn nightmare_active(skill: i32) -> bool {
    skill > 2
}
/// Shal missile speed.
pub const SHAL_SPEED: f64 = 400.0;
/// Shal fly time: max(0.1, dist*0.002).
pub fn shal_flytime(distance: f64) -> f64 {
    f(distance * 0.002).max(0.1)
}
/// Homing speed: skill 3 -> 285 else 250.
pub fn shal_homing_speed(skill: i32) -> f64 {
    if skill == 3 {
        285.0
    } else {
        250.0
    }
}
/// Homing reach.
pub const SHAL_REACH: f64 = 32.0;
/// Ogre nail max projectiles: bloody && rand > 0.3 -> 2 else 0.
pub fn ogre_nail_max(bloody: bool, rand: f64) -> i32 {
    if bloody && rand > 0.3 {
        2
    } else {
        0
    }
}
/// Sacrifice animate count: 5 + floor(rand*65 + 0.5).
pub fn sacrifice_count(rand: f64) -> i32 {
    5 + (rand * 65.0 + 0.5).floor() as i32
}
/// Sacrifice animate wrap: count > 75 -> 5.
pub fn sacrifice_wrap(count: i32) -> i32 {
    if count > 75 { 5 } else { count }
}

/// Ghost death animation by roll: <1 a, <2 b, <3 c, <4 d, else e.
pub fn ghost_death(rand: f64) -> &'static str {
    let choice = rand * 5.0;
    if choice < 1.0 {
        "ghost_diea1"
    } else if choice < 2.0 {
        "ghost_dieb1"
    } else if choice < 3.0 {
        "ghost_diec1"
    } else if choice < 4.0 {
        "ghost_died1"
    } else {
        "ghost_diee1"
    }
}

/// Monster start jitter: random * 0.5.
pub fn start_jitter(rand: f64) -> f64 {
    rand * 0.5
}

/// Wizard attack chance by enemy_range: 0/1/2/else.
pub fn wizard_chance(enemy_range: i32) -> f64 {
    match enemy_range {
        0 => 0.9,
        1 => 0.6,
        2 => 0.2,
        _ => 0.0,
    }
}

/// Rocket ogre touch damage by classname (early 20, normal 20/60/40).
pub fn rocket_ogre_damage(classname: &str, early: bool) -> i32 {
    if early {
        20
    } else if classname == "monster_shambler" {
        20
    } else if classname == "monster_zombie" {
        60
    } else {
        40
    }
}

/// Tarbaby die radius.
pub const TARBaby_RADIUS: f64 = 120.0;
/// Slime split count.
pub const SLIME_SPLIT: i32 = 2;
/// Slime missile forward/z speed.
pub const SLIME_MISSILE_SPEED: f64 = 200.0;

/// BOSS_KILLABLE spawn flag.
pub const BOSS_KILLABLE: i32 = 2;
/// Killable Chthon health.
pub const CHTHON_HEALTH: i32 = 4000;
/// Chthon shock animation by health fraction thresholds (first, 1/3, 2/3).
pub fn chthon_shock(health: f64, max_health: f64, prior: f64) -> Option<&'static str> {
    if prior == max_health && health < max_health {
        Some("boss_shockz1")
    } else if health < max_health / 3.0 && prior > max_health / 3.0 {
        Some("boss_shockb1")
    } else if health < (max_health * 2.0) / 3.0 && prior > (max_health * 2.0) / 3.0 {
        Some("boss_shocka1")
    } else {
        None
    }
}

/// Army backpack shells.
pub const ARMY_BACKPACK_SHELLS: usize = 5;
/// Heavy spike damage.
pub const HEAVY_SPIKE_DAMAGE: i32 = 9;
/// Heavy lightning particle count: damage*4.
pub fn heavy_lightning_count(damage: i32) -> i32 {
    damage * 4
}

#[cfg(test)]
mod q1_addon_monsters_tests {
    use super::*;

    #[test]
    fn dog_species() {
        assert_eq!(DOG_HEALTH, 25);
        assert_eq!(DOG_GIB_HEALTH, -35);
        assert_eq!(DOG_BOUNDS, [-32.0, -32.0, -24.0, 32.0, 32.0, 64.0]);
        assert_eq!(DOG_SIGHT_SOUND, "dog/dsight.wav");
        assert_eq!(DOG_STAND, "dog_stand1");
        assert_eq!(DOG_WALK, "dog_walk1");
        assert_eq!(DOG_RUN, "dog_run1");
        assert_eq!(ARMY_BACKPACK_SHELLS, 5);
        assert_eq!(gremlin_melee_damage(0.5), 12.5);
        assert_eq!(gremlin_gorge_action(40.0), "melee");
        assert_eq!(GREMLIN_WATER_DAMAGE, 2000.0);
        assert_eq!(gremlin_steal_cap("supershotgun"), 20);
        assert_eq!(gremlin_steal_cap("rocketlauncher"), 5);
        assert_eq!(gremlin_victim_range(300.0, true, false, false), 600.0);
        assert_eq!(gremlin_victim_range(300.0, false, true, false), 200.0);
        assert_eq!(gremlin_shotgun_pellets(true), 14);
        assert_eq!(hipnotic_weapon_rank("hipnotic:proximity"), 5);
        assert_eq!(hipnotic_weapon_rank("axe"), 10);
        assert_eq!(wrath_offset(1), (20.0, 16.0));
        assert_eq!(scourge_tail_damage(0.5, 0.5, 0.5), 60.0);
        assert_eq!(dragon_fireball_speed(0.0), 900.0);
        assert_eq!(overlord_smash_damage(0.0), 20.0);
        assert_eq!(morph_stab_damage(0.5), 25.0);
        assert_eq!(morph_smack_damage(0.5), 15.0);
        assert_eq!(HEAVY_SPIKE_DAMAGE, 9);
        assert_eq!(heavy_lightning_count(5), 20);
        assert_eq!(chthon_shock(3000.0, 4000.0, 4000.0), Some("boss_shockz1"));
        assert_eq!(chthon_shock(1300.0, 4000.0, 1400.0), Some("boss_shockb1"));
        assert_eq!(TARBaby_RADIUS, 120.0);
        assert_eq!(SLIME_SPLIT, 2);
        assert_eq!(rocket_ogre_damage("monster_zombie", false), 60);
        assert_eq!(rocket_ogre_damage("monster_shambler", true), 20);
        assert_eq!(wizard_chance(0), 0.9);
        assert_eq!(wizard_chance(3), 0.0);
        assert_eq!(start_jitter(0.5), 0.25);
        assert_eq!(sacrifice_count(0.0), 5);
        assert_eq!(ghost_death(0.0), "ghost_diea1");
        assert_eq!(ghost_death(0.9), "ghost_diee1");
        assert_eq!(sacrifice_wrap(76), 5);
    }

    #[test]
    fn army_frames() {
        assert_eq!(army_die_frame(1), 8);
        assert_eq!(army_die_frame(10), 17);
        assert_eq!(army_cdie_frame(1), 18);
        assert_eq!(army_cdie_frame(11), 28);
        assert_eq!(army_die_next(9), 10);
        assert_eq!(army_die_next(10), 10);
    }

    #[test]
    fn nightmare() {
        assert_eq!(nightmare_cap(0.0, false), 3);
        assert_eq!(nightmare_cap(0.6, false), 4);
        assert_eq!(nightmare_cap(0.6, true), 3);
        assert!(nightmare_active(3));
        assert!(!nightmare_active(2));
        assert_eq!(SHAL_SPEED, 400.0);
        assert!((shal_flytime(100.0) - 0.2).abs() < 1e-6);
        assert_eq!(shal_flytime(10.0), 0.1);
        assert_eq!(shal_homing_speed(3), 285.0);
        assert_eq!(shal_homing_speed(2), 250.0);
        assert_eq!(SHAL_REACH, 32.0);
        assert_eq!(ogre_nail_max(true, 0.5), 2);
        assert_eq!(ogre_nail_max(true, 0.2), 0);
        assert_eq!(ogre_nail_max(false, 0.9), 0);
    }
}
