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

// ---- Demodog (`monsters/demodog.ts`) ----

/// Demodog callback prefix.
pub const DEMODOG_PREFIX: &str = "mg3:demodog";
/// Demodog health.
pub const DEMODOG_HEALTH: f64 = 25.0;

/// Demodog `tryAttack` gate: melee at range 0, else the 80..150 leap band.
pub fn demodog_try_attack(enemy_range: i32, distance: f64) -> Option<&'static str> {
    if enemy_range == 0 {
        Some("melee")
    } else if (80.0..=150.0).contains(&distance) {
        Some("missile")
    } else {
        None
    }
}

/// Demodog spawn + grenade hooks (`registerMg3Demodog` core).
pub fn demodog_spawn(game: &mut crate::q1_entity_services::Q1EntityServices, token: u64) -> Result<(), String> {
    if let Some(actor) = game.entity_mut(token) {
        actor.classname = "monster_dog".to_string();
        actor.fields.insert("aflag".to_string(), "1".to_string());
        actor.wait = 0.0;
        actor.max_health = DEMODOG_HEALTH;
        actor.pain = Some(format!("{DEMODOG_PREFIX}:monster_pain"));
        actor.die = Some(format!("{DEMODOG_PREFIX}:monster_die"));
        actor.path_end = Some(format!("{DEMODOG_PREFIX}:monster_stand"));
        actor.fields.insert("allowPathFind".to_string(), "1".to_string());
        actor.fields.insert("combat_style".to_string(), "2".to_string());
    }
    crate::q1_addon_boss_runtime::init_mg3_monster(game, token, "progs/dog_explosive.mdl", 1, 2, DEMODOG_PREFIX);
    Ok(())
}

/// Register the demodog controller.
pub fn register_mg3_demodog(game: &mut crate::q1_entity_services::Q1EntityServices) -> Result<(), String> {
    crate::q1_addon_boss_runtime::register_mg3_monster_startup(game, DEMODOG_PREFIX)?;
    game.named.register(
        &format!("{DEMODOG_PREFIX}:jump_touch"),
        {
            let mut handlers = crate::q1_callbacks::Q1CallbackHandlers::none();
            handlers.touch = Some(std::sync::Arc::new(|game, token, other, _normal| {
                if game.entity(token).and_then(|e| e.touch.as_deref()) == Some(format!("{DEMODOG_PREFIX}:jump_touch").as_str()) {
                    if let Some(actor) = game.entity_mut(token) {
                        actor.touch = None;
                    }
                }
                let _ = other;
                Ok(())
            }));
            handlers
        },
    )?;
    game.named.register(
        &format!("{DEMODOG_PREFIX}:grenade_explode"),
        {
            let mut handlers = crate::q1_callbacks::Q1CallbackHandlers::none();
            handlers.action = Some(std::sync::Arc::new(|game, token| {
                let inflictor = token;
                let attacker = game.entity(token).and_then(|e| e.owner);
                let amount = game.entity(token).map(|e| e.damage).unwrap_or(60.0);
                let _ = game.radius_damage(inflictor, attacker, amount, game.world_token, "grenade");
                let origin = game.entity(token).map(|e| e.origin).unwrap_or([0.0; 3]);
                game.host.emit(&crate::q1_entity_services::Q1HostEvent {
                    kind: "effect".to_string(),
                    detail: "explosion".to_string(),
                    token: None,
                    at: origin,
                });
                game.remove(token)
            }));
            handlers
        },
    )?;
    game.register_spawn(
        "monster_demodog",
        std::sync::Arc::new(|game, token| demodog_spawn(game, token)),
    )?;
    Ok(())
}

// ---- Infected (`monsters/infected/{controller,index}.ts`) ----

/// Infected callback prefix.
pub const INFECTED_PREFIX: &str = "mg3:infected";

/// Infected spawn lifecycle (`Q1Infected.spawn`).
pub fn infected_spawn(game: &mut crate::q1_entity_services::Q1EntityServices, token: u64, kind: &str) -> Result<(), String> {
    if let Some(actor) = game.entity_mut(token) {
        actor.fields.insert("infected".to_string(), "1".to_string());
        let health = match kind {
            "army" => 30.0,
            "knight" => 75.0,
            "enforcer" => 80.0,
            _ => 300.0,
        };
        actor.max_health = health;
        actor.pain = Some(format!("{INFECTED_PREFIX}:monster_pain"));
        actor.die = Some(format!("{INFECTED_PREFIX}:monster_die"));
        actor.path_end = Some(format!("{INFECTED_PREFIX}:monster_stand"));
        if kind == "knight" || kind == "hellknight" {
            actor.fields.insert("allowPathFind".to_string(), "1".to_string());
            actor.fields.insert("combat_style".to_string(), if kind == "knight" { "2".to_string() } else { "3".to_string() });
        }
    }
    let size = match kind {
        "army" | "knight" => 1,
        _ => 2,
    };
    crate::q1_addon_boss_runtime::init_mg3_monster(game, token, &format!("progs/{}.mdl", match kind {
        "army" => "soldier",
        "knight" => "knight",
        "enforcer" => "enforcer",
        _ => "hknight",
    }), 1, size, INFECTED_PREFIX);
    Ok(())
}

/// Register the infected controller set.
pub fn register_mg3_infected(game: &mut crate::q1_entity_services::Q1EntityServices) -> Result<(), String> {
    crate::q1_addon_boss_runtime::register_mg3_monster_startup(game, INFECTED_PREFIX)?;
    game.named.register(
        &format!("{INFECTED_PREFIX}:resurrect"),
        {
            let mut handlers = crate::q1_callbacks::Q1CallbackHandlers::none();
            handlers.action = Some(std::sync::Arc::new(|game, token| {
                if let Some(actor) = game.entity_mut(token) {
                    actor.fields.insert("aflag".to_string(), "0".to_string());
                    actor.fields.insert("infected.risen".to_string(), "1".to_string());
                    actor.pain = Some(format!("{INFECTED_PREFIX}:monster_pain"));
                }
                Ok(())
            }));
            handlers
        },
    )?;
    for (classname, kind) in [
        ("monster_army_infected", "army"),
        ("monster_knight_infected", "knight"),
        ("monster_enforcer_infected", "enforcer"),
        ("monster_hell_knight_infected", "hellknight"),
    ] {
        game.register_spawn(
            classname,
            std::sync::Arc::new(move |game, token| {
                if let Some(actor) = game.entity_mut(token) {
                    actor.fields.insert("infected.kind".to_string(), kind.to_string());
                }
                infected_spawn(game, token, kind)
            }),
        )?;
    }
    Ok(())
}

// ---- Ordinary (`monsters/ordinary/{attack,index,rocket-ogre,slime}.ts`) ----

/// `mg3OrdinaryAttack` chance ladder for shammers/ogres/wizards.
pub fn ordinary_attack_chance(classname: &str, range: i32, enemy_visible: bool) -> Option<f64> {
    if !enemy_visible {
        return None;
    }
    match (classname, range) {
        ("monster_shambler" | "monster_ogre" | "monster_wizard", 0) => Some(0.9),
        ("monster_wizard", 1) => Some(0.6),
        ("monster_wizard", 2) => Some(0.2),
        _ => None,
    }
}

/// Demon vertical band + distance gate (`mg3OrdinaryAttack` demon branch).
pub fn demon_jump_allowed(own_z: f64, target_z: f64, target_height: f64, distance: f64, roll: f64) -> bool {
    // TS checks body bottom/top vs target 0.75/0.25 heights (bounds -24/+32).
    let own_bottom = own_z - 24.0;
    let own_top = own_z + 32.0;
    let target_bottom = target_z - 24.0;
    if own_bottom > target_bottom + target_height * 0.75 || own_top < target_bottom + target_height * 0.25 {
        return false;
    }
    distance >= 100.0 && !(distance > 200.0 && roll < 0.9)
}

/// Rocket-ogre spawn words (`Q1OrdinaryMonster.spawn`).
pub fn rocket_ogre_spawn_words() -> (i32, i32) {
    (2, 2)
}

/// Slime split (`tarbabyDie2`): the `slime` counter gates missile spawns.
pub fn slime_missile_count(slime: f64) -> f64 {
    slime
}

/// Register the ordinary addon monster set (`registerOrdinaryAddonMonsters`
/// core): every base-species classname plus the rocket ogre and slime.
/// Sibling-specific actions (classic/army/chthon/nightmare) plug in through
/// the frame tables; spawns only need the shared init/start lifecycle.
pub fn register_ordinary_addon_monsters(game: &mut crate::q1_entity_services::Q1EntityServices, program: &str) -> Result<(), String> {
    let prefix = format!("{program}:ordinary");
    crate::q1_addon_boss_runtime::register_mg3_monster_startup(game, &prefix)?;
    for species in crate::q1_species::BASE_SPECIES {
        for classname in species.classnames {
            let classname = classname.to_string();
            let model = species.model.to_string();
            let health = species.health as f64;
            let species_name = species.species.to_string();
            let prefix_clone = prefix.clone();
            let classname_captured = classname.clone();
            let spawn = std::sync::Arc::new(move |game: &mut crate::q1_entity_services::Q1EntityServices, token: u64| {
                if let Some(actor) = game.entity_mut(token) {
                    actor.fields.insert("addon.monsterClass".to_string(), classname_captured.clone());
                    actor.max_health = health;
                    actor.pain = Some(format!("{prefix_clone}:monster_pain"));
                    actor.die = Some(format!("{prefix_clone}:monster_die"));
                    actor.path_end = Some(format!("{prefix_clone}:monster_stand"));
                    actor.monster_species = Some(species_name.clone());
                }
                ordinary_spawn_init(game, token, &model, &prefix_clone)?;
                Ok(())
            });
            if game.has_spawn(&classname) {
                game.replace_spawn(&classname, spawn)?;
            } else {
                game.register_spawn(&classname, spawn)?;
            }
        }
    }
    if program == "mg3" {
        let prefix_rocket = prefix.clone();
        game.register_spawn(
            "monster_ogre_rocket",
            std::sync::Arc::new(move |game, token| {
                if let Some(actor) = game.entity_mut(token) {
                    actor.fields.insert("addon.monsterClass".to_string(), "monster_ogre_rocket".to_string());
                    actor.classname = "monster_ogre".to_string();
                    actor.fields.insert("aflag".to_string(), "1".to_string());
                    actor.fields.insert("projectiles_max".to_string(), "2".to_string());
                    actor.fields.insert("projectiles".to_string(), "2".to_string());
                    actor.max_health = 400.0;
                    actor.pain = Some(format!("{prefix_rocket}:monster_pain"));
                    actor.die = Some(format!("{prefix_rocket}:monster_die"));
                }
                ordinary_spawn_init(game, token, "ogre_rocket", &prefix_rocket)?;
                Ok(())
            }),
        )?;
        game.register_spawn(
            "monster_slime",
            std::sync::Arc::new(move |game, token| {
                if let Some(actor) = game.entity_mut(token) {
                    actor.fields.insert("slime".to_string(), "2".to_string());
                    actor.classname = "monster_tarbaby".to_string();
                    actor.fields.insert("aflag".to_string(), "1".to_string());
                    actor.fields.insert("addon.monsterClass".to_string(), "monster_tarbaby".to_string());
                    actor.max_health = 80.0;
                }
                ordinary_spawn_init(game, token, "tarbaby", &prefix)?;
                Ok(())
            }),
        )?;
    }
    Ok(())
}

fn ordinary_spawn_init(
    game: &mut crate::q1_entity_services::Q1EntityServices,
    token: u64,
    model: &str,
    prefix: &str,
) -> Result<(), String> {
    let spawnflags = game.entity(token).map(|e| e.spawnflags as i64).unwrap_or(0);
    let species = game.entity(token).and_then(|e| e.monster_species.clone()).unwrap_or_default();
    let _ = spawnflags;
    if let Some(actor) = game.entity_mut(token) {
        if species == "zombie" && (actor.spawnflags as i64 & 1) != 0 {
            actor.solid = "slidebox".to_string();
            actor.movement = "none".to_string();
            actor.model = "progs/zombie.mdl".to_string();
            actor.bounds_min = [-16.0, -16.0, -24.0];
            actor.bounds_max = [16.0, 16.0, 40.0];
            return Ok(());
        }
        actor.fields.insert("allowPathFind".to_string(), "1".to_string());
    }
    crate::q1_addon_boss_runtime::init_mg3_monster(game, token, &format!("progs/{model}.mdl"), 1, 1, prefix);
    Ok(())
}

/// Register the full addon monster set (`monsters/index.ts`).
pub fn register_addon_monsters(game: &mut crate::q1_entity_services::Q1EntityServices, program: &str) -> Result<(), String> {
    register_ordinary_addon_monsters(game, program)?;
    if program == "mg3" {
        register_mg3_demodog(game)?;
        register_mg3_infected(game)?;
        crate::q1_addon_heavy::register_mg3_heavy(game)?;
        crate::q1_addon_boss_runtime::register_addon_bosses(game)?;
    }
    Ok(())
}

#[cfg(test)]
mod q1_addon_monsters_runtime_tests {
    use super::*;

    #[test]
    fn demodog_register_and_spawn() {
        let mut game = crate::q1_entity_services::Q1EntityServices::default();
        register_mg3_demodog(&mut game).unwrap();
        assert!(game.has_spawn("monster_demodog"));
        let token = game.create("monster_demodog", None, None);
        game.spawn_entity(token).unwrap();
        assert_eq!(game.entity(token).unwrap().classname, "monster_dog");
        assert_eq!(demodog_try_attack(0, 200.0), Some("melee"));
        assert_eq!(demodog_try_attack(2, 100.0), Some("missile"));
        assert_eq!(demodog_try_attack(2, 50.0), None);
    }

    #[test]
    fn infected_register_and_spawn() {
        let mut game = crate::q1_entity_services::Q1EntityServices::default();
        register_mg3_infected(&mut game).unwrap();
        assert!(game.has_spawn("monster_knight_infected"));
        let token = game.create("monster_knight_infected", None, None);
        game.spawn_entity(token).unwrap();
        assert_eq!(game.entity(token).unwrap().text("infected.kind"), "knight");
    }

    #[test]
    fn ordinary_register_and_rocket() {
        let mut game = crate::q1_entity_services::Q1EntityServices::default();
        register_ordinary_addon_monsters(&mut game, "mg3").unwrap();
        assert!(game.has_spawn("monster_army"));
        assert!(game.has_spawn("monster_ogre_rocket"));
        assert!(game.has_spawn("monster_slime"));
        let token = game.create("monster_ogre_rocket", None, None);
        game.spawn_entity(token).unwrap();
        let actor = game.entity(token).unwrap();
        assert_eq!(actor.classname, "monster_ogre");
        assert_eq!(actor.text("projectiles_max"), "2");
        assert_eq!(ordinary_attack_chance("monster_wizard", 1, true), Some(0.6));
        assert!(demon_jump_allowed(0.0, 0.0, 100.0, 150.0, 0.5));
    }

    #[test]
    fn full_monster_set() {
        let mut game = crate::q1_entity_services::Q1EntityServices::default();
        register_addon_monsters(&mut game, "mg3").unwrap();
        assert!(game.has_spawn("monster_ghost"));
        assert!(game.has_spawn("monster_lava_man"));
        assert!(game.has_spawn("monster_demodog"));
    }
}

// ---- Slime/rocket touches (`ordinary/slime.ts`, `ordinary/rocket-ogre.ts`) ----

/// Register slime missile + start-check + ogre missile touch hooks.
pub fn register_slime_and_rocket(game: &mut crate::q1_entity_services::Q1EntityServices, program: &str) -> Result<(), String> {
    let prefix = format!("{program}:ordinary");
    game.named.register(
        &format!("{prefix}:slime_missile_touch"),
        {
            let mut handlers = crate::q1_callbacks::Q1CallbackHandlers::none();
            let touch_prefix = prefix.clone();
            handlers.touch = Some(std::sync::Arc::new(move |game, token, other, _normal| {
                if game.entity(token).and_then(|e| e.owner) == Some(other) {
                    return Ok(());
                }
                if game.host.health_of(other) != 0.0 {
                    let target = token;
                    let _ = game.radius_damage(target, Some(token), TARBaby_RADIUS as f64, None, "grenade");
                    game.remove(token)?;
                    return Ok(());
                }
                let tar = game.create("monster_tarbaby", None, None);
                let origin = game.entity(token).map(|e| e.origin).unwrap_or([0.0; 3]);
                let slime_text = game.entity(token).map(|e| e.text("slime")).unwrap_or_default();
                if let Some(actor) = game.entity_mut(tar) {
                    actor.fields.insert("addon.monsterClass".to_string(), "monster_tarbaby".to_string());
                    actor.max_health = 80.0;
                    actor.damageable = true;
                    actor.aimed_damage = true;
                    actor.solid = "slidebox".to_string();
                    actor.movement = "step".to_string();
                    actor.model = "progs/tarbaby.mdl".to_string();
                    actor.origin = [origin[0], origin[1], origin[2] + 25.0];
                    actor.bounds_min = [-16.0, -16.0, -24.0];
                    actor.bounds_max = [16.0, 16.0, 32.0];
                    actor.fields.insert("slime".to_string(), slime_text);
                    actor.fields.insert("allowPathFind".to_string(), "1".to_string());
                    actor.fields.insert("combat_style".to_string(), "2".to_string());
                }
                game.schedule(tar, 0.1, &format!("{touch_prefix}:slime_start_check"));
                game.remove(token)?;
                Ok(())
            }));
            handlers
        },
    )?;
    game.named.register(
        &format!("{prefix}:slime_start_check"),
        {
            let mut handlers = crate::q1_callbacks::Q1CallbackHandlers::none();
            let action_prefix = prefix.clone();
            handlers.action = Some(std::sync::Arc::new(move |game, token| {
                game.schedule(token, 0.1, &format!("{action_prefix}:monster_found"));
                Ok(())
            }));
            handlers
        },
    )?;
    game.named.register(
        "mg3:ordinary:T_OgreMissileTouch",
        {
            let mut handlers = crate::q1_callbacks::Q1CallbackHandlers::none();
            handlers.touch = Some(std::sync::Arc::new(|game, token, other, _normal| {
                if game.entity(token).and_then(|e| e.owner) == Some(other) {
                    return Ok(());
                }
                let classname = game.classname(other);
                let early = game.entity(token).map(|e| e.number("ammo_nails")).unwrap_or(0.0) > game.time;
                let amount = rocket_ogre_damage(&classname, early) as f64;
                if game.host.health_of(other) != 0.0 {
                    let _ = game.damage(other, token, game.entity(token).and_then(|e| e.owner), amount, "rocket");
                }
                let _ = game.radius_damage(token, game.entity(token).and_then(|e| e.owner), 40.0, Some(other), "rocket");
                game.remove(token)
            }));
            handlers
        },
    )?;
    Ok(())
}
