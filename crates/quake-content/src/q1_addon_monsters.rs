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

fn addon_emit(game: &crate::q1_entity_services::Q1EntityServices, kind: &str, detail: &str, token: Option<u64>, at: [f64; 3]) {
    game.host.emit(&crate::q1_entity_services::Q1HostEvent {
        kind: kind.to_string(),
        detail: detail.to_string(),
        token,
        at,
    });
}

fn addon_num(game: &crate::q1_entity_services::Q1EntityServices, token: u64, key: &str) -> f64 {
    game.entity(token).map(|e| e.number(key)).unwrap_or(0.0)
}

fn addon_text(game: &crate::q1_entity_services::Q1EntityServices, token: u64, key: &str) -> String {
    game.entity(token).map(|e| e.text(key)).unwrap_or_default()
}

fn addon_set_text(game: &mut crate::q1_entity_services::Q1EntityServices, token: u64, key: &str, value: &str) {
    if let Some(actor) = game.entity_mut(token) {
        actor.fields.insert(key.to_string(), value.to_string());
    }
}

fn addon_set_num(game: &mut crate::q1_entity_services::Q1EntityServices, token: u64, key: &str, value: f64) {
    if let Some(actor) = game.entity_mut(token) {
        actor.fields.insert(key.to_string(), format!("{}", f(value)));
    }
}

fn addon_origin(game: &crate::q1_entity_services::Q1EntityServices, token: u64) -> [f64; 3] {
    game.entity(token).map(|e| e.origin).unwrap_or([0.0, 0.0, 0.0])
}

fn addon_vsub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn addon_vadd(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn addon_vscale(a: [f64; 3], s: f64) -> [f64; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}

fn addon_len(a: [f64; 3]) -> f64 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}

fn addon_normalize(a: [f64; 3]) -> [f64; 3] {
    let len = addon_len(a);
    if len == 0.0 {
        [0.0, 0.0, 0.0]
    } else {
        [a[0] / len, a[1] / len, a[2] / len]
    }
}

fn addon_face(game: &mut crate::q1_entity_services::Q1EntityServices, token: u64) {
    let enemy = game.entity(token).and_then(|e| e.monster_enemy);
    let Some(enemy) = enemy else {
        return;
    };
    let delta = addon_vsub(addon_origin(game, enemy), addon_origin(game, token));
    if let Some(actor) = game.entity_mut(token) {
        actor.ideal_yaw = delta[1].atan2(delta[0]).to_degrees();
    }
}

fn addon_retaliate(game: &mut crate::q1_entity_services::Q1EntityServices, token: u64, attacker: Option<u64>) {
    if attacker.is_none() {
        return;
    }
    if game.entity(token).and_then(|e| e.monster_enemy).is_none() {
        if let Some(actor) = game.entity_mut(token) {
            actor.monster_enemy = attacker;
        }
    }
}

fn addon_bloody(game: &crate::q1_entity_services::Q1EntityServices) -> bool {
    game.world_token
        .and_then(|w| game.entity(w))
        .map(|e| (e.number("campaign_flags") as i32 & crate::q1_addon_commands::BLOODY_ACTIVE) != 0)
        .unwrap_or(false)
}

fn addon_world_num(game: &crate::q1_entity_services::Q1EntityServices, key: &str) -> f64 {
    game.world_token.and_then(|w| game.entity(w)).map(|e| e.number(key)).unwrap_or(0.0)
}

// ---- Infected controller (`monsters/infected/controller.ts`) ----

/// `infected_test_rise`: walk-close rise with a 5s retry when blocked.
/// `walk_blocked` stands in for the `walkMove` seam: 1 blocks the rise.
pub fn infected_rise(game: &mut crate::q1_entity_services::Q1EntityServices, token: u64) -> bool {
    if let Some(actor) = game.entity_mut(token) {
        actor.solid = "slidebox".to_string();
    }
    if addon_num(game, token, "walk_blocked") != 0.0 {
        if let Some(actor) = game.entity_mut(token) {
            actor.solid = "none".to_string();
        }
        addon_set_text(game, token, "monster.nextFrame", "infected_test_rise");
        game.schedule(token, 5.0, &format!("{INFECTED_PREFIX}:test_rise"));
        return false;
    }
    addon_emit(game, "sound", "infected/death1_rev.wav", Some(token), addon_origin(game, token));
    true
}

/// `infected_rise_pain`: 1.5s pain window after rising.
pub fn infected_rise_pain(game: &mut crate::q1_entity_services::Q1EntityServices, token: u64) {
    let now = game.time;
    if let Some(actor) = game.entity_mut(token) {
        actor.monster_pain_finished = now + 1.5;
    }
}

/// `resurrect`: clear aflag, mark risen, re-arm pain, stand.
pub fn infected_resurrect(game: &mut crate::q1_entity_services::Q1EntityServices, token: u64) {
    if let Some(actor) = game.entity_mut(token) {
        actor.fields.insert("aflag".to_string(), "0".to_string());
        actor.fields.insert("infected.risen".to_string(), "1".to_string());
        actor.pain = Some(format!("{INFECTED_PREFIX}:monster_pain"));
        actor.monster_mode = "stand".to_string();
    }
    game.schedule(token, 0.0, &format!("{INFECTED_PREFIX}:monster_stand"));
}

/// `use`: corpse wake on invisibility, stealth ignores, else ambush.
/// Invisible/notarget read the `invisible`/`notarget` words on the
/// activator (the `monsterTarget` seam).
pub fn infected_use(game: &mut crate::q1_entity_services::Q1EntityServices, token: u64, activator: Option<u64>) {
    let invisible = activator.is_some_and(|a| addon_num(game, a, "invisible") != 0.0);
    let notarget = activator.is_some_and(|a| addon_num(game, a, "notarget") != 0.0);
    let enemy = game.entity(token).and_then(|e| e.monster_enemy);
    let stand = game.entity(token).and_then(|e| e.monster_species.clone()).unwrap_or_default();
    if enemy.is_none() && game.host.health_of(token) > 0.0 && invisible && stand == "hellknight" {
        addon_set_text(game, token, "monster.nextFrame", "run");
        if let Some(actor) = game.entity_mut(token) {
            actor.monster_mode = "run".to_string();
        }
        return;
    }
    if invisible || notarget {
        return;
    }
    let next = crate::q1_addon_boss_runtime::mg3_monster_activator(game, activator);
    if let Some(next) = next {
        if let Some(actor) = game.entity_mut(token) {
            actor.monster_enemy = Some(next);
        }
    }
}

/// `pain`: corpse retaliation, enforcer rifle pain, army pain chain.
pub fn infected_pain(
    game: &mut crate::q1_entity_services::Q1EntityServices,
    token: u64,
    attacker: Option<u64>,
    damage: f64,
) {
    let kind = addon_text(game, token, "infected.kind");
    let risen = addon_num(game, token, "infected.risen") != 0.0;
    let stand = game.entity(token).and_then(|e| e.monster_species.clone()).unwrap_or_default();
    if stand == "hellknight" && !risen {
        addon_retaliate(game, token, attacker);
        return;
    }
    if kind == "enforcer" {
        addon_retaliate(game, token, attacker);
        let pain_until = game.entity(token).map(|e| e.monster_pain_finished).unwrap_or(0.0);
        if pain_until > game.time || (game.skill > 2 && game.host.random() * 200.0 > damage) {
            return;
        }
        let r = game.host.random();
        let sound = if r < 0.5 { "enforcer/pain1.wav" } else { "enforcer/pain2.wav" };
        addon_emit(game, "sound", sound, Some(token), addon_origin(game, token));
        let now = game.time;
        if let Some(actor) = game.entity_mut(token) {
            actor.monster_pain_finished = now + if r < 0.7 { 1.0 } else { 2.0 };
        }
        let frame = if r < 0.2 { "enf_paina1" } else if r < 0.4 { "enf_painb1" } else if r < 0.7 { "enf_painc1" } else { "enf_paind1" };
        addon_set_text(game, token, "monster.nextFrame", frame);
        return;
    }
    if kind == "army" {
        army_pain(game, token, attacker, damage, true);
        return;
    }
    addon_retaliate(game, token, attacker);
    let pain_until = game.entity(token).map(|e| e.monster_pain_finished).unwrap_or(0.0);
    if pain_until > game.time {
        return;
    }
    let now = game.time;
    if let Some(actor) = game.entity_mut(token) {
        actor.monster_pain_finished = now + 1.0;
    }
    addon_set_text(game, token, "monster.nextFrame", "army_pain1");
}

/// `retarget`: a transformed demon steals the rival's enemy to a player.
pub fn infected_retarget(game: &mut crate::q1_entity_services::Q1EntityServices, token: u64) {
    let enemy = game.entity(token).and_then(|e| e.monster_enemy);
    let Some(enemy) = enemy else {
        return;
    };
    let classname = game.classname(token);
    if game.classname(enemy) != classname {
        return;
    }
    let player = game.entities.iter().map(|e| e.token).find(|t| game.host.is_player(*t) && game.host.health_of(*t) > 0.0);
    let Some(player) = player else {
        return;
    };
    if let Some(rival) = game.entity(enemy) {
        if rival.monster_enemy == Some(token) {
            if let Some(actor) = game.entity_mut(enemy) {
                actor.monster_enemy = Some(player);
            }
        }
    }
    if let Some(actor) = game.entity_mut(token) {
        actor.monster_enemy = Some(player);
    }
}

/// Zombie melee pick (0.3 / 0.3 / 0.4).
pub fn infected_zombie_melee(game: &mut crate::q1_entity_services::Q1EntityServices, token: u64) {
    let r = game.host.random();
    let frame = if r < 0.3 { "zombie_atta1" } else if r < 0.6 { "zombie_attb1" } else { "zombie_attc1" };
    addon_set_text(game, token, "monster.nextFrame", frame);
}

/// `die` transform leg: clamp, mark, re-spec to zombie/demon, walk-gate.
pub fn infected_transform(game: &mut crate::q1_entity_services::Q1EntityServices, token: u64, attacker: Option<u64>) {
    let kind = addon_text(game, token, "infected.kind");
    let health = game.host.health_of(token);
    if health < -99.0 {
        addon_emit(game, "health", "-99", Some(token), addon_origin(game, token));
    }
    if let Some(actor) = game.entity_mut(token) {
        actor.monster_enemy = attacker;
        actor.damageable = false;
        actor.touch = None;
    }
    if addon_num(game, token, "infected.transformed") != 0.0 {
        addon_emit(game, "sound", "zombie/z_gib.wav", Some(token), addon_origin(game, token));
        crate::q1_base_live::throw_gib(game, addon_origin(game, token), "h_zombie", health);
        for model in ["gib1", "gib2", "gib3"] {
            crate::q1_base_live::throw_gib(game, addon_origin(game, token), model, health);
        }
        return;
    }
    addon_emit(game, "sound", "player/udeath.wav", Some(token), addon_origin(game, token));
    if kind == "army" {
        crate::q1_base_live::throw_gib(game, addon_origin(game, token), "h_guard", health);
    }
    for model in ["gib1", "gib2", "gib3"] {
        crate::q1_base_live::throw_gib(game, addon_origin(game, token), model, health);
    }
    if let Some(actor) = game.entity_mut(token) {
        actor.fields.insert("infected.transformed".to_string(), "1".to_string());
    }
    let (species, health, classname) = match kind.as_str() {
        "army" | "knight" => ("zombie", 20.0, "monster_zombie"),
        _ => ("demon", 300.0, "monster_demon1"),
    };
    let model = match species {
        "zombie" => "progs/zombie.mdl",
        _ => "progs/demon.mdl",
    };
    if let Some(actor) = game.entity_mut(token) {
        actor.model = model.to_string();
        actor.classname = classname.to_string();
        actor.fields.insert("noise".to_string(), if species == "zombie" { "zombie/z_idle.wav".to_string() } else { "demon/sight2.wav".to_string() });
        actor.max_health = health;
        actor.pain = Some(format!("{INFECTED_PREFIX}:monster_pain"));
        actor.aimed_damage = true;
        actor.damageable = true;
    }
    addon_emit(game, "health", &format!("{health}"), Some(token), addon_origin(game, token));
    if species == "zombie" {
        if let Some(actor) = game.entity_mut(token) {
            actor.spawnflags = 128.0;
        }
    } else {
        addon_set_text(game, token, "combat_style", "2");
        let now = game.time;
        if let Some(actor) = game.entity_mut(token) {
            actor.monster_pain_finished = now + 1.0;
            actor.monster_attack_finished = 0.0;
        }
    }
    infected_retarget(game, token);
    if addon_num(game, token, "walk_blocked") != 0.0 {
        if let Some(world) = game.world_token {
            addon_set_num(game, world, "killedMonsters", addon_num(game, world, "killedMonsters") + 1.0);
        }
        actor_gib_final(game, token, species);
        return;
    }
    let frame = if species == "zombie" { "zombie_paina1" } else { "demon1_pain1" };
    addon_set_text(game, token, "monster.nextFrame", frame);
}

fn actor_gib_final(game: &mut crate::q1_entity_services::Q1EntityServices, token: u64, species: &str) {
    addon_emit(game, "health", "-100", Some(token), addon_origin(game, token));
    if species == "zombie" {
        crate::q1_base_live::throw_gib(game, addon_origin(game, token), "h_zombie", -100.0);
        for model in ["gib1", "gib2", "gib3"] {
            crate::q1_base_live::throw_gib(game, addon_origin(game, token), model, -100.0);
        }
    } else {
        for model in ["gib1", "gib2", "gib3"] {
            crate::q1_base_live::throw_gib(game, addon_origin(game, token), model, -100.0);
        }
        crate::q1_base_live::throw_gib(game, addon_origin(game, token), "h_demon", -100.0);
    }
}

// ---- Army / dog (`ordinary/army.ts`, `classic.ts`) ----

/// `army_fire`: face, rifle sound, bullet host remainder, muzzle effect.
pub fn army_fire(game: &mut crate::q1_entity_services::Q1EntityServices, token: u64) {
    addon_face(game, token);
    addon_emit(game, "sound", "soldier/sattck1.wav", Some(token), addon_origin(game, token));
    addon_emit(game, "fire-bullets", "army:4:0.1", Some(token), addon_origin(game, token));
    if let Some(actor) = game.entity_mut(token) {
        actor.effects |= 2;
    }
}

/// `army_refire`: nightmare quick second shot.
pub fn army_refire(game: &mut crate::q1_entity_services::Q1EntityServices, token: u64) {
    let refired = addon_num(game, token, "monster_refired") != 0.0;
    if game.skill == 3 && !refired {
        let enemy = game.entity(token).and_then(|e| e.monster_enemy);
        let visible = enemy.is_some_and(|e| game.host.visible(addon_origin(game, token), addon_origin(game, e)));
        if visible {
            addon_set_num(game, token, "monster_refired", 1.0);
            addon_set_text(game, token, "monster.nextFrame", "army_atk1");
        }
    }
}

/// `armyAttack`: trace + range + cooldown + roll gate.
pub fn army_attack(game: &mut crate::q1_entity_services::Q1EntityServices, token: u64) -> bool {
    let enemy = game.entity(token).and_then(|e| e.monster_enemy);
    let Some(enemy) = enemy else {
        return false;
    };
    let range = addon_world_num(game, "enemy_range") as i32;
    let start = addon_vadd(addon_origin(game, token), [0.0, 0.0, 25.0]);
    let end = addon_vadd(addon_origin(game, enemy), [0.0, 0.0, 25.0]);
    if !game.host.visible(start, end) {
        return false;
    }
    if addon_num(game, token, "enemy_visible") == 0.0 && range == 0 {
        // `enemy_visible` lives on the world in TS; fall back to visible.
    }
    if range == 3 || game.time < game.entity(token).map(|e| e.monster_attack_finished).unwrap_or(0.0) {
        return false;
    }
    let chance = match range {
        0 => 0.9,
        1 => 0.4,
        2 => 0.05,
        _ => 0.0,
    };
    if game.host.random() >= chance {
        return false;
    }
    addon_set_text(game, token, "monster.nextFrame", "army_atk1");
    let now = game.time;
    let roll = game.host.random();
    if let Some(actor) = game.entity_mut(token) {
        actor.monster_attack_finished = now + 1.0 + roll;
    }
    if game.host.random() < 0.3 {
        let lefty = addon_num(game, token, "lefty") == 0.0;
        addon_set_text(game, token, "lefty", if lefty { "1" } else { "0" });
    }
    true
}

/// `armyPain`: retaliate + nightmare resistance + 0.6/1.1 window.
pub fn army_pain(
    game: &mut crate::q1_entity_services::Q1EntityServices,
    token: u64,
    attacker: Option<u64>,
    damage: f64,
    nightmare_resistance: bool,
) {
    addon_retaliate(game, token, attacker);
    let pain_until = game.entity(token).map(|e| e.monster_pain_finished).unwrap_or(0.0);
    if pain_until > game.time {
        return;
    }
    if nightmare_resistance && game.skill > 2 && game.host.random() * 100.0 > damage {
        return;
    }
    let r = game.host.random();
    let now = game.time;
    if let Some(actor) = game.entity_mut(token) {
        actor.monster_pain_finished = now + if r < 0.2 { 0.6 } else { 1.1 };
    }
    let frame = if r < 0.2 { "army_pain1" } else if r < 0.6 { "army_painb1" } else { "army_painc1" };
    addon_set_text(game, token, "monster.nextFrame", frame);
    let sound = if r < 0.2 { "soldier/pain1.wav" } else { "soldier/pain2.wav" };
    addon_emit(game, "sound", sound, Some(token), addon_origin(game, token));
}

/// `dog_bite`: charge + 8 damage inside 100.
pub fn dog_bite(game: &mut crate::q1_entity_services::Q1EntityServices, token: u64) -> Result<(), String> {
    let enemy = game.entity(token).and_then(|e| e.monster_enemy);
    let Some(enemy) = enemy else {
        return Ok(());
    };
    let distance = addon_len(addon_vsub(addon_origin(game, token), addon_origin(game, enemy)));
    if distance <= 100.0 {
        game.damage(enemy, token, Some(token), 8.0, "bite")?;
    }
    addon_set_text(game, token, "monster.nextFrame", "dog_bite");
    Ok(())
}

/// `dogDefense` leap: touch + forward/up impulse.
pub fn dog_jump(game: &mut crate::q1_entity_services::Q1EntityServices, token: u64) {
    if let Some(actor) = game.entity_mut(token) {
        actor.touch = Some("mg3:ordinary:dog_jump_touch".to_string());
        actor.movement_flags &= !512;
        let forward = crate::q1_addon_ctf_live::basis_q1(actor.angles).forward;
        actor.origin = addon_vadd(actor.origin, [0.0, 0.0, 1.0]);
        actor.velocity = addon_vadd(addon_vscale(forward, 300.0), [0.0, 0.0, 200.0]);
        actor.ground = None;
    }
}

/// `dogJumpTouch`: fast airborne bite, grounded reset.
pub fn dog_jump_touch(game: &mut crate::q1_entity_services::Q1EntityServices, token: u64, other: u64) -> Result<(), String> {
    if game.host.health_of(token) <= 0.0 {
        return Ok(());
    }
    let can_hurt = game.entity(other).map(|e| e.damageable).unwrap_or(false);
    let speed = addon_len(game.entity(token).map(|e| e.velocity).unwrap_or([0.0, 0.0, 0.0]));
    let until = game.entity(token).map(|e| e.monster_attack_finished).unwrap_or(0.0);
    if can_hurt && until < game.time && speed > 300.0 {
        game.damage(other, token, Some(token), 10.0 + 10.0 * game.host.random(), "dog_jump")?;
        let now = game.time;
        if let Some(actor) = game.entity_mut(token) {
            actor.monster_attack_finished = now + 0.5;
        }
    }
    if let Some(actor) = game.entity_mut(token) {
        actor.touch = None;
    }
    let next = if (game.entity(token).map(|e| e.movement_flags).unwrap_or(0) & 512) != 0 { "dog_leap1" } else { "dog_run1" };
    addon_set_text(game, token, "monster.nextFrame", next);
    game.schedule(token, 0.1, &format!("{INFECTED_PREFIX}:dog_delay"));
    Ok(())
}

/// `dogPain` / `dogAttack` / `dogCheckAttack` band.
pub fn dog_pain(game: &mut crate::q1_entity_services::Q1EntityServices, token: u64, attacker: Option<u64>) {
    addon_retaliate(game, token, attacker);
    addon_emit(game, "sound", "dog/dpain1.wav", Some(token), addon_origin(game, token));
    let frame = if game.host.random() > 0.5 { "dog_pain1" } else { "dog_painb1" };
    addon_set_text(game, token, "monster.nextFrame", frame);
}

pub fn dog_attack(game: &mut crate::q1_entity_services::Q1EntityServices, token: u64, range: i32) -> bool {
    let enemy = game.entity(token).and_then(|e| e.monster_enemy);
    let Some(enemy) = enemy else {
        return false;
    };
    if range == 0 {
        addon_set_text(game, token, "attackState", "melee");
        return true;
    }
    let own = addon_origin(game, token);
    let target = addon_origin(game, enemy);
    let height = 56.0;
    if own[2] - 24.0 > target[2] - 24.0 + height * 0.75 || own[2] + 64.0 < target[2] - 24.0 + height * 0.25 {
        return false;
    }
    let distance = ((target[0] - own[0]).powi(2) + (target[1] - own[1]).powi(2)).sqrt();
    if distance < 80.0 || distance > 150.0 {
        return false;
    }
    addon_set_text(game, token, "attackState", "missile");
    true
}

/// `mg3OrdinaryAttack`: army/dog/demon/shambler/ogre/wizard policies.
pub fn mg3_ordinary_attack(game: &mut crate::q1_entity_services::Q1EntityServices, token: u64) -> bool {
    let enemy = game.entity(token).and_then(|e| e.monster_enemy);
    if addon_world_num(game, "enemy_visible") == 0.0 || enemy.is_none() {
        return false;
    }
    let enemy = enemy.expect("enemy checked");
    let range = addon_world_num(game, "enemy_range") as i32;
    let classname = game.classname(token);
    if classname == "monster_army" {
        return army_attack(game, token);
    }
    if classname == "monster_dog" {
        return dog_attack(game, token, range);
    }
    if classname == "monster_demon1" {
        if range == 0 {
            addon_set_text(game, token, "attackState", "melee");
            return true;
        }
        let own = addon_origin(game, token);
        let target = addon_origin(game, enemy);
        let height = 56.0;
        if own[2] - 24.0 > target[2] - 24.0 + height * 0.75 || own[2] + 32.0 < target[2] - 24.0 + height * 0.25 {
            return false;
        }
        let distance = ((target[0] - own[0]).powi(2) + (target[1] - own[1]).powi(2)).sqrt();
        if distance < 100.0 || (distance > 200.0 && game.host.random() < 0.9) {
            return false;
        }
        addon_set_text(game, token, "attackState", "missile");
        addon_emit(game, "sound", "demon/djump.wav", Some(token), addon_origin(game, token));
        return true;
    }
    let shambler = classname == "monster_shambler";
    let ogre = classname == "monster_ogre";
    let wizard = classname == "monster_wizard";
    if !shambler && !ogre && !wizard {
        return false;
    }
    let can_damage = game.host.visible(addon_origin(game, token), addon_origin(game, enemy));
    if !wizard && range == 0 && can_damage {
        addon_set_text(game, token, "attackState", "melee");
        return true;
    }
    if game.time < game.entity(token).map(|e| e.monster_attack_finished).unwrap_or(0.0) {
        return false;
    }
    let straight = |game: &mut crate::q1_entity_services::Q1EntityServices, token: u64| {
        addon_set_text(game, token, "attackState", "straight");
        addon_set_text(game, token, "monster.nextFrame", "wiz_run1");
    };
    if wizard && range == 3 {
        straight(game, token);
        return false;
    }
    let start = addon_vadd(addon_origin(game, token), [0.0, 0.0, 25.0]);
    let end = addon_vadd(addon_origin(game, enemy), [0.0, 0.0, 25.0]);
    if shambler && addon_len(addon_vsub(start, end)) > 600.0 {
        return false;
    }
    if !game.host.visible(start, end) {
        if wizard {
            straight(game, token);
        }
        return false;
    }
    if !wizard {
        if range == 3 {
            return false;
        }
        addon_set_text(game, token, "attackState", "missile");
        let now = game.time;
        let bonus = if shambler { 2.0 } else { 1.0 };
        let roll = game.host.random();
        if let Some(actor) = game.entity_mut(token) {
            actor.monster_attack_finished = now + bonus + 2.0 * roll;
        }
        return true;
    }
    let chance = match range {
        0 => 0.9,
        1 => 0.6,
        2 => 0.2,
        _ => 0.0,
    };
    if game.host.random() < chance {
        addon_set_text(game, token, "attackState", "missile");
        return true;
    }
    if range == 2 {
        straight(game, token);
    } else {
        addon_set_text(game, token, "attackState", "straight");
        addon_set_text(game, token, "monster.nextFrame", "wiz_side1");
    }
    false
}

// ---- Nightmare (`ordinary/nightmare.ts`) ----

/// `nightmare_attack_check`: skill 3 only, Bloody shortens the cap.
pub fn nightmare_attack_check(game: &mut crate::q1_entity_services::Q1EntityServices, token: u64) -> bool {
    if game.skill <= 2 {
        return false;
    }
    let cap = nightmare_cap(game.host.random(), addon_bloody(game));
    if let Some(actor) = game.entity_mut(token) {
        actor.count += 1.0;
    }
    game.entity(token).map(|e| e.count).unwrap_or(0.0) > cap as f64
}

/// `afterMelee`: lightning interrupts the shambler run.
pub fn nightmare_after_melee(game: &mut crate::q1_entity_services::Q1EntityServices, token: u64, frame: &str) {
    if nightmare_attack_check(game, token) {
        addon_set_text(game, token, "monster.nextFrame", "sham_magic1");
        return;
    }
    if frame != "sham_smash12" {
        addon_set_text(game, token, "monster.nextFrame", frame);
    }
}

/// `sham_magic6`: reset the nightmare counter on skill 3.
pub fn nightmare_magic6(game: &mut crate::q1_entity_services::Q1EntityServices, token: u64) {
    if game.skill > 2 {
        if let Some(actor) = game.entity_mut(token) {
            actor.count = 0.0;
        }
    }
    addon_set_text(game, token, "monster.nextFrame", "sham_magic6");
}

/// `ogre_nail1`: arm the Bloody double-shot.
pub fn nightmare_ogre_nail1(game: &mut crate::q1_entity_services::Q1EntityServices, token: u64) {
    if addon_num(game, token, "aflag") == 0.0 {
        let double = addon_bloody(game) && game.host.random() > 0.3;
        addon_set_text(game, token, "projectiles_max", if double { "2" } else { "0" });
    }
    let max = addon_num(game, token, "projectiles_max") as i32;
    addon_set_text(game, token, "projectiles", &max.to_string());
}

/// `ogre_nail4`: fire one frame, chain while nails remain.
pub fn nightmare_ogre_nail4(game: &mut crate::q1_entity_services::Q1EntityServices, token: u64) {
    let remaining = addon_num(game, token, "projectiles") as i32 - 1;
    addon_set_text(game, token, "projectiles", &remaining.to_string());
    if addon_num(game, token, "projectiles_max") != 0.0 && remaining > 0 {
        addon_set_text(game, token, "monster.nextFrame", "ogre_nail2");
    }
}

/// `ogre_nail5`: reset the nail counter.
pub fn nightmare_ogre_nail5(game: &mut crate::q1_entity_services::Q1EntityServices, token: u64) {
    let max = addon_num(game, token, "projectiles_max") as i32;
    addon_set_text(game, token, "projectiles", &max.to_string());
}

/// `shal_attack9`: launch the shalrath missile.
pub fn shal_launch(game: &mut crate::q1_entity_services::Q1EntityServices, token: u64) -> Option<u64> {
    let enemy = game.entity(token).and_then(|e| e.monster_enemy)?;
    let aim = addon_vadd(addon_origin(game, enemy), [0.0, 0.0, 10.0]);
    let dir = addon_normalize(addon_vsub(aim, addon_origin(game, token)));
    if let Some(actor) = game.entity_mut(token) {
        actor.effects |= 2;
    }
    addon_emit(game, "sound", "shalrath/attack2.wav", Some(token), addon_origin(game, token));
    let missile = crate::q1_base_live::create_missile(game, Some(token), "shal_missile", "v_spike", addon_vadd(addon_origin(game, token), [0.0, 0.0, 10.0]), addon_vscale(dir, 400.0), 0.0);
    if let Some(actor) = game.entity_mut(missile) {
        actor.angular_velocity = [300.0, 300.0, 300.0];
        let enemy_id = enemy;
        actor.fields.insert("enemy".to_string(), enemy_id.to_string());
    }
    let flytime = (addon_len(addon_vsub(addon_origin(game, enemy), addon_origin(game, token))) * 0.002).max(0.1);
    if addon_bloody(game) {
        addon_set_num(game, missile, "ltime", game.time + flytime);
        game.schedule(missile, 0.1, "mg3:ordinary:shal_home");
    } else {
        game.schedule(missile, flytime, "mg3:ordinary:shal_home");
    }
    if let Some(actor) = game.entity_mut(missile) {
        actor.touch = Some("base:vore_touch".to_string());
    }
    Some(missile)
}

/// `shal_home`: 10Hz homing with sibling-missile avoidance.
pub fn shal_home(game: &mut crate::q1_entity_services::Q1EntityServices, missile: u64) {
    let enemy = addon_num(game, missile, "enemy") as u64;
    if enemy == 0 || game.host.health_of(enemy) < 1.0 {
        let _ = game.remove(missile);
        return;
    }
    if addon_bloody(game) && game.time < addon_num(game, missile, "ltime") {
        game.schedule(missile, 0.1, "mg3:ordinary:shal_home");
        return;
    }
    let here = addon_origin(game, missile);
    let mut dir = addon_normalize(addon_vsub(addon_vadd(addon_origin(game, enemy), [0.0, 0.0, 10.0]), here));
    let speed = if game.skill == 3 { 285.0 } else { 250.0 };
    let mut nearest: Option<u64> = None;
    let mut nearest_distance = 32.0;
    let others: Vec<u64> = game
        .entities
        .iter()
        .filter(|e| e.classname == "shal_missile" && e.token != missile)
        .map(|e| e.token)
        .collect();
    for other in others {
        let distance = addon_len(addon_vsub(addon_origin(game, other), here));
        if distance < nearest_distance {
            nearest_distance = distance;
            nearest = Some(other);
        }
    }
    if let Some(near) = nearest {
        let ratio = nearest_distance / 32.0;
        let push = 0.25 - ratio * ratio * 0.25;
        dir = addon_vadd(
            addon_vscale(dir, 1.0 - push),
            addon_vscale(addon_normalize(addon_vsub(here, addon_origin(game, near))), push),
        );
    }
    if let Some(actor) = game.entity_mut(missile) {
        actor.velocity = addon_vscale(dir, speed);
    }
    game.schedule(missile, 0.1, "mg3:ordinary:shal_home");
}

/// `registerMg3Nightmare`: the shal homing handler.
pub fn register_mg3_nightmare(game: &mut crate::q1_entity_services::Q1EntityServices) -> Result<(), String> {
    if game.named.contains("mg3:ordinary:shal_home") {
        return Ok(());
    }
    let mut h = crate::q1_callbacks::Q1CallbackHandlers::none();
    h.action = Some(std::sync::Arc::new(|game, token| {
        shal_home(game, token);
        Ok(())
    }));
    game.named.register("mg3:ordinary:shal_home", h)
}

// ---- Rocket ogre (`ordinary/rocket-ogre.ts`) ----

/// `rocketOgreFrame`: nail counters + idle mutters.
pub fn rocket_ogre_frame(game: &mut crate::q1_entity_services::Q1EntityServices, token: u64, name: &str) {
    if name == "ogre_nail1" || name == "ogre_nail5" {
        let max = addon_num(game, token, "projectiles_max") as i32;
        addon_set_text(game, token, "projectiles", &max.to_string());
    }
    if name == "ogre_nail4" {
        rocket_fire(game, token);
        let remaining = addon_num(game, token, "projectiles") as i32 - 1;
        addon_set_text(game, token, "projectiles", &remaining.to_string());
        if addon_num(game, token, "projectiles_max") != 0.0 && remaining > 0 {
            addon_set_text(game, token, "monster.nextFrame", "ogre_nail2");
        }
    }
    if (name == "ogre_stand5" || name == "ogre_walk3" || name == "ogre_run1") && game.host.random() < 0.2 {
        let index = (if name == "ogre_walk3" { 3 } else { 1 }) + if game.host.random() < 0.5 { 0 } else { 1 };
        addon_emit(game, "sound", &format!("armagon/idle{index}.wav"), Some(token), addon_origin(game, token));
    }
}

fn rocket_fire(game: &mut crate::q1_entity_services::Q1EntityServices, token: u64) {
    let enemy = game.entity(token).and_then(|e| e.monster_enemy);
    let Some(enemy) = enemy else {
        return;
    };
    let basis = crate::q1_addon_ctf_live::basis_q1(game.entity(token).map(|e| e.angles).unwrap_or([0.0, 0.0, 0.0]));
    let offset = (addon_num(game, token, "projectiles_max") - addon_num(game, token, "projectiles"))
        * if game.host.random() > 0.5 { -64.0 } else { 64.0 };
    let enemy_velocity = game.entity(enemy).map(|e| e.velocity).unwrap_or([0.0, 0.0, 0.0]);
    let lead = addon_vscale([enemy_velocity[0], enemy_velocity[1], 0.0], addon_len(addon_vsub(addon_origin(game, enemy), addon_origin(game, token))) / 1200.0);
    let aim = addon_vsub(
        addon_vadd(addon_vadd(addon_origin(game, enemy), [0.0, 0.0, -8.0]), lead),
        addon_vadd(addon_origin(game, token), [0.0, 0.0, 16.0]),
    );
    let aim = addon_vadd(aim, addon_vscale(basis.right, offset));
    if let Some(actor) = game.entity_mut(token) {
        actor.effects |= 2;
    }
    addon_emit(game, "sound", "weapons/sgun1.wav", Some(token), addon_origin(game, token));
    let missile = crate::q1_base_live::create_missile(
        game,
        Some(token),
        "ogre_missile",
        "missile",
        addon_vadd(addon_vadd(addon_origin(game, token), addon_vscale(basis.forward, 8.0)), [0.0, 0.0, 16.0]),
        addon_vscale(addon_normalize(aim), 600.0),
        0.0,
    );
    addon_set_num(game, missile, "ammo_nails", game.time + 0.2);
    if let Some(actor) = game.entity_mut(missile) {
        actor.touch = Some("mg3:ordinary:T_OgreMissileTouch".to_string());
    }
}

/// `T_OgreMissileTouch`: young missiles stab, mature ones explode.
pub fn ogre_missile_touch(game: &mut crate::q1_entity_services::Q1EntityServices, missile: u64, other: u64) -> Result<(), String> {
    if game.entity(missile).and_then(|e| e.owner) == Some(other) {
        return Ok(());
    }
    let origin = addon_origin(game, missile);
    if addon_num(game, missile, "ammo_nails") > game.time {
        addon_emit(game, "effect", "blood", Some(other), origin);
        game.damage(other, missile, game.entity(missile).and_then(|e| e.owner), 20.0, "ogre_missile")?;
        addon_emit(game, "effect", "knight-spike", Some(missile), origin);
        return game.remove(missile);
    }
    if game.host.health_of(other) != 0.0 {
        let classname = game.classname(other);
        let amount = rocket_ogre_damage(&classname, false) as f64;
        game.damage(other, missile, game.entity(missile).and_then(|e| e.owner), amount, "ogre_missile")?;
    }
    game.radius_damage(missile, game.entity(missile).and_then(|e| e.owner), 40.0, Some(other), "ogre_missile")?;
    let back = addon_vsub(origin, addon_vscale(addon_normalize(game.entity(missile).map(|e| e.velocity).unwrap_or([0.0, 0.0, 0.0])), 8.0));
    game.set_origin(missile, back);
    addon_emit(game, "effect", "explosion", Some(missile), back);
    if let Some(actor) = game.entity_mut(missile) {
        actor.touch = None;
        actor.solid = "none".to_string();
        actor.movement = "none".to_string();
        actor.model = "progs/s_explod.spr".to_string();
        actor.frame = 0;
        actor.velocity = [0.0, 0.0, 0.0];
    }
    game.schedule(missile, 0.1, "base:explosion_frame");
    Ok(())
}

/// `registerRocketOgre`: the missile touch handler.
pub fn register_rocket_ogre(game: &mut crate::q1_entity_services::Q1EntityServices) -> Result<(), String> {
    if game.named.contains("mg3:ordinary:T_OgreMissileTouch") {
        return Ok(());
    }
    let mut h = crate::q1_callbacks::Q1CallbackHandlers::none();
    h.touch = Some(std::sync::Arc::new(|game, token, other, _n| ogre_missile_touch(game, token, other)));
    game.named.register("mg3:ordinary:T_OgreMissileTouch", h)
}

/// Register the infected controller set.
pub fn register_mg3_infected(game: &mut crate::q1_entity_services::Q1EntityServices) -> Result<(), String> {
    crate::q1_addon_boss_runtime::register_mg3_monster_startup(game, INFECTED_PREFIX)?;
    game.named.register(
        &format!("{INFECTED_PREFIX}:resurrect"),
        {
            let mut handlers = crate::q1_callbacks::Q1CallbackHandlers::none();
            handlers.action = Some(std::sync::Arc::new(|game, token| {
                infected_resurrect(game, token);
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
                // `registerSlime` spawn precaches (`ordinary/slime.ts`).
                game.precaches.model("progs/v_spike.mdl");
                game.precaches.sound("shalrath/attack2.wav");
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
        register_mg3_nightmare(game)?;
        register_slime_and_rocket(game, program)?;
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

    #[test]
    fn infected_and_ordinary_live() {
        use crate::q1_entity_services::Q1FoundationHost;
        use std::sync::Arc;
        struct Host {
            health: std::collections::HashMap<u64, f64>,
            players: std::collections::HashSet<u64>,
        }
        impl Q1FoundationHost for Host {
            fn random(&self) -> f64 {
                0.5
            }
            fn visible(&self, _from: [f64; 3], _to: [f64; 3]) -> bool {
                true
            }
            fn is_player(&self, token: u64) -> bool {
                self.players.contains(&token)
            }
            fn health_of(&self, token: u64) -> f64 {
                self.health.get(&token).copied().unwrap_or(100.0)
            }
            fn damage(&self, _t: u64, _i: u64, _a: Option<u64>, _m: f64, _d: &str) -> Result<(), String> {
                Ok(())
            }
        }
        let mut game = crate::q1_entity_services::Q1EntityServices::default();
        let world = game.create("worldspawn", None, None);
        game.world_token = Some(world);
        if let Some(actor) = game.entity_mut(world) {
            actor.fields.insert("enemy_visible".to_string(), "1".to_string());
            actor.fields.insert("enemy_range".to_string(), "0".to_string());
        }
        let player_token = game.create("player", None, None);
        game.host = Arc::new(Host { health: std::collections::HashMap::new(), players: [player_token].into_iter().collect() });
        let infected = game.create("monster_army_infected", None, None);
        infected_spawn(&mut game, infected, "army").unwrap();
        // Rise succeeds without the block word.
        assert!(infected_rise(&mut game, infected));
        assert_eq!(game.entity(infected).unwrap().solid, "slidebox");
        // Blocked rise resets to none.
        if let Some(actor) = game.entity_mut(infected) {
            actor.fields.insert("walk_blocked".to_string(), "1".to_string());
        }
        assert!(!infected_rise(&mut game, infected));
        assert_eq!(game.entity(infected).unwrap().solid, "none");
        if let Some(actor) = game.entity_mut(infected) {
            actor.fields.remove("walk_blocked");
        }
        infected_rise_pain(&mut game, infected);
        infected_resurrect(&mut game, infected);
        assert_eq!(game.entity(infected).unwrap().monster_mode, "stand");
        // Pain retaliates; army path sets a pain frame.
        let attacker = game.create("player", None, None);
        infected_pain(&mut game, infected, Some(attacker), 50.0);
        // Retarget steals a rival demon's enemy to a player.
        let demon = game.create("monster_demon1", None, None);
        if let Some(actor) = game.entity_mut(demon) {
            actor.monster_enemy = Some(infected);
        }
        if let Some(actor) = game.entity_mut(infected) {
            actor.fields.insert("infected.kind".to_string(), "enforcer".to_string());
            actor.classname = "monster_demon1".to_string();
            actor.monster_enemy = Some(demon);
        }
        infected_retarget(&mut game, infected);
        assert_eq!(game.entity(infected).unwrap().monster_enemy, Some(player_token));
        // Army/fire/dog/nightmare/rocket legs.
        let army = game.create("monster_army", None, None);
        if let Some(actor) = game.entity_mut(army) {
            actor.monster_enemy = Some(player_token);
        }
        army_fire(&mut game, army);
        assert_eq!(game.entity(army).unwrap().effects, 2);
        army_refire(&mut game, army);
        assert!(army_attack(&mut game, army));
        army_pain(&mut game, army, Some(player_token), 50.0, true);
        dog_bite(&mut game, army).unwrap();
        dog_jump(&mut game, army);
        dog_pain(&mut game, army, Some(player_token));
        assert!(dog_attack(&mut game, army, 0));
        game.skill = 3;
        let sham = game.create("monster_shambler", None, None);
        if let Some(actor) = game.entity_mut(sham) {
            actor.monster_enemy = Some(player_token);
            actor.count = 10.0;
        }
        assert!(nightmare_attack_check(&mut game, sham));
        nightmare_ogre_nail1(&mut game, sham);
        nightmare_ogre_nail4(&mut game, sham);
        nightmare_ogre_nail5(&mut game, sham);
        nightmare_after_melee(&mut game, sham, "sham_swingl9");
        nightmare_magic6(&mut game, sham);
        let shal = game.create("monster_shalrath", None, None);
        if let Some(actor) = game.entity_mut(shal) {
            actor.monster_enemy = Some(player_token);
            actor.origin = [0.0, 0.0, 0.0];
        }
        if let Some(actor) = game.entity_mut(player_token) {
            actor.origin = [100.0, 0.0, 0.0];
        }
        let missile = shal_launch(&mut game, shal).expect("shal missile");
        shal_home(&mut game, missile);
        register_mg3_nightmare(&mut game).unwrap();
        assert!(game.named.contains("mg3:ordinary:shal_home"));
        let ogre = game.create("monster_ogre", None, None);
        if let Some(actor) = game.entity_mut(ogre) {
            actor.monster_enemy = Some(player_token);
            actor.fields.insert("projectiles_max".to_string(), "2".to_string());
            actor.fields.insert("projectiles".to_string(), "2".to_string());
        }
        rocket_ogre_frame(&mut game, ogre, "ogre_nail4");
        register_rocket_ogre(&mut game).unwrap();
        assert!(game.named.contains("mg3:ordinary:T_OgreMissileTouch"));
    }
}

// ---- Slime (`ordinary/slime.ts`) ----

/// `explode`: tbaby_explode without the final BecomeExplosion — the tar
/// sprite is a visual at origin - normalize(velocity)*8, then removal.
pub fn slime_explode(game: &mut crate::q1_entity_services::Q1EntityServices, token: u64) -> Result<(), String> {
    let origin = addon_origin(game, token);
    let velocity = game.entity(token).map(|e| e.velocity).unwrap_or([0.0, 0.0, 0.0]);
    addon_emit(game, "sound", "blob/death1.wav", Some(token), origin);
    let at = addon_vsub(origin, addon_vscale(addon_normalize(velocity), 8.0));
    addon_emit(game, "effect", "tar-explosion", Some(token), at);
    game.remove(token)
}

/// `slimeMissile`: blank-classname bounce spike flung at yaw+offset; the
/// vertical speed is forced to 200 after the forward scale. The TS
/// `references` enemy rides the `enemy` field (the shal-missile seam).
pub fn slime_missile(
    game: &mut crate::q1_entity_services::Q1EntityServices,
    token: u64,
    origin: [f64; 3],
    offset: f64,
    program: &str,
) -> u64 {
    let angles = game.entity(token).map(|e| e.angles).unwrap_or([0.0, 0.0, 0.0]);
    let enemy = game.entity(token).and_then(|e| e.monster_enemy);
    let slime = addon_num(game, token, "slime");
    let missile = game.create("slime_missile", None, None);
    let forward = crate::q1_addon_ctf_live::basis_q1([angles[0], angles[1] + offset, angles[2]]).forward;
    let mut velocity = addon_vscale(forward, SLIME_MISSILE_SPEED);
    velocity[2] = SLIME_MISSILE_SPEED;
    if let Some(actor) = game.entity_mut(missile) {
        actor.classname = String::new();
        actor.owner = Some(token);
        if let Some(enemy) = enemy {
            actor.fields.insert("enemy".to_string(), enemy.to_string());
        }
        actor.fields.insert("slime".to_string(), format!("{}", f(slime)));
        actor.solid = "bbox".to_string();
        actor.movement = "bounce".to_string();
        actor.model = "progs/v_spike.mdl".to_string();
        actor.origin = addon_vadd(origin, [0.0, 0.0, 16.0]);
        actor.velocity = velocity;
        actor.bounds_min = [0.0, 0.0, 0.0];
        actor.bounds_max = [0.0, 0.0, 0.0];
        actor.angular_velocity = [300.0, 300.0, 300.0];
        actor.touch = Some(format!("{program}:ordinary:slime_missile_touch"));
    }
    game.schedule(missile, 5.0, "SUB_Remove");
    game.link(missile);
    missile
}

/// `tarbabyDie2` (the MG3 `tbaby_die2` action): the base tar explosion,
/// then the monster_slime split while the `slime` counter lasts. The
/// counter drops before the missiles read it, so children inherit slime-1.
pub fn tarbaby_die2(game: &mut crate::q1_entity_services::Q1EntityServices, token: u64, program: &str) -> Result<(), String> {
    game.radius_damage(token, Some(token), TARBaby_RADIUS, None, "")?;
    let origin = addon_origin(game, token);
    let velocity = game.entity(token).map(|e| e.velocity).unwrap_or([0.0, 0.0, 0.0]);
    addon_emit(game, "sound", "blob/death1.wav", Some(token), origin);
    let origin = addon_vsub(origin, addon_vscale(addon_normalize(velocity), 8.0));
    addon_emit(game, "effect", "tar-explosion", Some(token), origin);
    if addon_num(game, token, "slime") != 0.0 {
        addon_set_num(game, token, "slime", addon_num(game, token, "slime") - 1.0);
        // One `crandom` roll per offset, in TS call order.
        let mut offset = 180.0 + 2.0 * (game.host.random() - 0.5) * 20.0;
        if game.host.random() > 0.7 {
            offset = 120.0 + 2.0 * (game.host.random() - 0.5) * 20.0;
            slime_missile(game, token, origin, offset * -1.0, program);
        }
        let center = 2.0 * (game.host.random() - 0.5) * 20.0;
        slime_missile(game, token, origin, center, program);
        slime_missile(game, token, origin, offset, program);
    }
    game.remove(token)
}

// ---- Slime/rocket touches (`ordinary/slime.ts`, `ordinary/rocket-ogre.ts`) ----

/// `slime_missile_touch`: a living other takes the radius burst; anything
/// else hatches the carried tarbaby, paused until its start check. Health
/// and the `q1:monsters` team trait ride host seams (`health` emit, the
/// `team` field); damage arming waits for the start check, as in TS.
pub fn slime_missile_touch(
    game: &mut crate::q1_entity_services::Q1EntityServices,
    missile: u64,
    other: u64,
    program: &str,
) -> Result<(), String> {
    if game.entity(missile).and_then(|e| e.owner) == Some(other) {
        return Ok(());
    }
    if game.host.health_of(other) != 0.0 {
        game.radius_damage(missile, Some(missile), TARBaby_RADIUS, None, "")?;
        return slime_explode(game, missile);
    }
    let prefix = format!("{program}:ordinary");
    let origin = addon_origin(game, missile);
    let slime = addon_num(game, missile, "slime");
    let enemy = addon_num(game, missile, "enemy") as u64;
    let tar = game.create("monster_tarbaby", None, None);
    let yaw = 2.0 * (game.host.random() - 0.5) * 180.0;
    let at = addon_vadd(origin, [0.0, 0.0, 25.0]);
    if let Some(actor) = game.entity_mut(tar) {
        actor.fields.insert("addon.monsterClass".to_string(), "monster_tarbaby".to_string());
        actor.origin = at;
        actor.angles = [0.0, yaw, 0.0];
        actor.fields.insert("slime".to_string(), format!("{}", f(slime)));
        actor.monster_enemy = if enemy == 0 { None } else { Some(enemy) };
        actor.ideal_yaw = yaw;
        if actor.yaw_speed == 0.0 {
            actor.yaw_speed = 20.0;
        }
        actor.fields.insert("view_ofs".to_string(), "0 0 25".to_string());
        actor.fields.insert("team".to_string(), "q1:monsters".to_string());
        actor.movement_flags |= 32;
        actor.pain = Some(format!("{prefix}:monster_pain"));
        actor.die = Some(format!("{prefix}:monster_die"));
        actor.path_end = Some(format!("{prefix}:monster_stand"));
        actor.fields.insert("allowPathFind".to_string(), "1".to_string());
        actor.fields.insert("combat_style".to_string(), "2".to_string());
        actor.fields.insert("lefty".to_string(), "1".to_string());
        actor.fields.insert("state".to_string(), "1".to_string());
        actor.solid = "slidebox".to_string();
        actor.movement = "step".to_string();
        actor.model = "progs/tarbaby.mdl".to_string();
        actor.fields.insert("mdl".to_string(), "progs/tarbaby.mdl".to_string());
        actor.bounds_min = [-16.0, -16.0, -24.0];
        actor.bounds_max = [16.0, 16.0, 32.0];
        actor.monster_pause_until = 99999999.0;
    }
    addon_emit(game, "health", "80", Some(tar), at);
    game.schedule(tar, 0.1, &format!("{prefix}:slime_start_check"));
    game.remove(missile)
}

/// `slime_start_check`: a tarbaby that cannot walk in place bursts where
/// it hatched (`walk_blocked` is the walkMove seam, as in the infected
/// rise); a placed one arms damage, joins the monster count, and wakes.
pub fn slime_start_check(game: &mut crate::q1_entity_services::Q1EntityServices, token: u64, program: &str) -> Result<(), String> {
    if addon_num(game, token, "walk_blocked") != 0.0 {
        return slime_explode(game, token);
    }
    if let Some(actor) = game.entity_mut(token) {
        actor.aimed_damage = true;
        actor.damageable = true;
    }
    if let Some(world) = game.world_token {
        addon_set_num(game, world, "totalMonsters", addon_num(game, world, "totalMonsters") + 1.0);
    }
    game.schedule(token, 0.1, &format!("{program}:ordinary:monster_found"));
    Ok(())
}

/// Register slime missile + start-check + ogre missile touch hooks.
pub fn register_slime_and_rocket(game: &mut crate::q1_entity_services::Q1EntityServices, program: &str) -> Result<(), String> {
    let prefix = format!("{program}:ordinary");
    game.named.register(
        &format!("{prefix}:slime_missile_touch"),
        {
            let mut handlers = crate::q1_callbacks::Q1CallbackHandlers::none();
            let touch_program = program.to_string();
            handlers.touch = Some(std::sync::Arc::new(move |game, token, other, _normal| {
                slime_missile_touch(game, token, other, &touch_program)
            }));
            handlers
        },
    )?;
    game.named.register(
        &format!("{prefix}:slime_start_check"),
        {
            let mut handlers = crate::q1_callbacks::Q1CallbackHandlers::none();
            let action_program = program.to_string();
            handlers.action = Some(std::sync::Arc::new(move |game, token| {
                slime_start_check(game, token, &action_program)
            }));
            handlers
        },
    )?;
    game.named.register(
        "mg3:ordinary:T_OgreMissileTouch",
        {
            let mut handlers = crate::q1_callbacks::Q1CallbackHandlers::none();
            handlers.touch = Some(std::sync::Arc::new(|game, token, other, _normal| ogre_missile_touch(game, token, other)));
            handlers
        },
    )?;
    if !game.named.contains("mg3:ordinary:shal_home") {
        let mut handlers = crate::q1_callbacks::Q1CallbackHandlers::none();
        handlers.action = Some(std::sync::Arc::new(|game, token| {
            shal_home(game, token);
            Ok(())
        }));
        game.named.register("mg3:ordinary:shal_home", handlers)?;
    }
    Ok(())
}
