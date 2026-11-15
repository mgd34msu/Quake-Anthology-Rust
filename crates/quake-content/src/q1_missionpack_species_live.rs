// SPDX-License-Identifier: GPL-2.0-or-later
//! Missionpack monster species spawns. Live port of the `spawn` bodies
//! and `spec` tables in
//! `src/content/q1/missionpacks/monsters/{armagon,charm,charmed-base,
//! decoy,dragon,eel,gremlin,lavaman,morph,mummy,overlord,scourge,sword,
//! wrath}.ts`, plus the `PackMonsterDefinition` factory table consumed
//! by [`MissionMonsterRegistry`].
//!
//! Every spawn body opens with the framework body ([`spawn_default`]):
//! TS species without a custom `spawn` run only that, and TS `spawn`
//! bodies that skip `spawnDefault` are backed by the base-monster
//! constructor in TS, which this in-crate body replaces. Source seams
//! with no in-crate home are named remainders: combat `setHealth`
//! (only `max_health` is set), per-actor inventories (gremlin shells),
//! `totalMonsters` counters and drop-to-floor traces.

use std::sync::Arc;

use crate::q1_entity_services::Q1EntityServices;
use crate::q1_monster_runtime::{MissionMonsterRegistry, PackMonsterDefinition};

fn f(x: f64) -> f64 {
    x as f32 as f64
}

/// Pack species spec (`MonsterSpecies` slice).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PackSpecies {
    pub pack: &'static str,
    pub species: &'static str,
    pub classname: &'static str,
    pub model: &'static str,
    pub head: Option<&'static str>,
    pub health: i32,
    pub gib_health: f64,
    pub gibs: &'static [&'static str],
    pub bounds: ([f64; 3], [f64; 3]),
    pub stand: &'static str,
    pub walk: &'static str,
    pub run: &'static str,
    pub sight: &'static str,
    pub missile: Option<&'static str>,
    pub melee: bool,
    pub movement: &'static str,
}

const HULL: ([f64; 3], [f64; 3]) = ([-16.0, -16.0, -24.0], [16.0, 16.0, 32.0]);
const HUMAN: ([f64; 3], [f64; 3]) = ([-16.0, -16.0, -24.0], [16.0, 16.0, 40.0]);
const LARGE: ([f64; 3], [f64; 3]) = ([-32.0, -32.0, -24.0], [32.0, 32.0, 64.0]);
const ARMAGON_BOUNDS: ([f64; 3], [f64; 3]) = ([-48.0, -48.0, -24.0], [48.0, 48.0, 84.0]);
const DOG_BOUNDS: ([f64; 3], [f64; 3]) = ([-32.0, -32.0, -24.0], [32.0, 32.0, 40.0]);
const NEG_INF: f64 = f64::NEG_INFINITY;

/// Every missionpack species with a factory, per
/// `monsters/index.ts` `registerMissionPackMonsters`.
pub const ALL_SPECIES: &[PackSpecies] = &[
    PackSpecies {
        pack: "hipnotic",
        species: "armagon",
        classname: "monster_armagon",
        model: "armalegs",
        head: None,
        health: 3500,
        gib_health: NEG_INF,
        gibs: &[],
        bounds: ARMAGON_BOUNDS,
        stand: "armagon_stand1",
        walk: "armagon_walk1",
        run: "armagon_run1",
        sight: "",
        missile: Some("armagon_missile_attack"),
        melee: true,
        movement: "walk",
    },
    PackSpecies {
        pack: "hipnotic",
        species: "army",
        classname: "monster_army",
        model: "soldier",
        head: Some("h_guard"),
        health: 30,
        gib_health: -35.0,
        gibs: &["gib1", "gib2", "gib3"],
        bounds: HUMAN,
        stand: "army_stand1",
        walk: "army_walk1",
        run: "army_run1",
        sight: "soldier/sight1.wav",
        missile: Some("army_atk1"),
        melee: false,
        movement: "walk",
    },
    PackSpecies {
        pack: "hipnotic",
        species: "dog",
        classname: "monster_dog",
        model: "dog",
        head: Some("h_dog"),
        health: 25,
        gib_health: -35.0,
        gibs: &["gib3", "gib3", "gib3"],
        bounds: DOG_BOUNDS,
        stand: "dog_stand1",
        walk: "dog_walk1",
        run: "dog_run1",
        sight: "dog/dsight.wav",
        missile: Some("dog_leap1"),
        melee: true,
        movement: "walk",
    },
    PackSpecies {
        pack: "hipnotic",
        species: "decoy",
        classname: "monster_decoy",
        model: "player",
        head: None,
        health: 3_000_000,
        gib_health: NEG_INF,
        gibs: &[],
        bounds: HULL,
        stand: "decoy_stand1",
        walk: "decoy_walk1",
        run: "decoy_walk1",
        sight: "",
        missile: Some("decoy_stand1"),
        melee: false,
        movement: "walk",
    },
    PackSpecies {
        pack: "hipnotic",
        species: "gremlin",
        classname: "monster_gremlin",
        model: "grem",
        head: Some("h_grem"),
        health: 100,
        gib_health: -35.0,
        gibs: &["gib1", "gib1", "gib1"],
        bounds: HULL,
        stand: "gremlin_stand1",
        walk: "gremlin_walk1",
        run: "gremlin_run1",
        sight: "grem/sight1.wav",
        missile: Some("Gremlin_MissileAttack"),
        melee: true,
        movement: "walk",
    },
    PackSpecies {
        pack: "hipnotic",
        species: "scourge",
        classname: "monster_scourge",
        model: "scor",
        head: Some("h_scourg"),
        health: 300,
        gib_health: -35.0,
        gibs: &["gib1", "gib2", "gib3"],
        bounds: LARGE,
        stand: "scourge_stand1",
        walk: "scourge_walk1",
        run: "scourge_run1",
        sight: "scourge/sight.wav",
        missile: Some("scourge_atk1"),
        melee: true,
        movement: "walk",
    },
    PackSpecies {
        pack: "rogue",
        species: "eel",
        classname: "monster_eel",
        model: "eel2",
        head: Some("eelgib"),
        health: 60,
        gib_health: -12.0,
        gibs: &["gib1", "gib1", "gib1"],
        bounds: HULL,
        stand: "eel_stand1",
        walk: "eel_walk1",
        run: "eel_run1",
        sight: "eel/eelc5.wav",
        missile: None,
        melee: true,
        movement: "swim",
    },
    PackSpecies {
        pack: "rogue",
        species: "sword",
        classname: "monster_sword",
        model: "sword",
        head: None,
        health: 150,
        gib_health: NEG_INF,
        gibs: &[],
        bounds: HUMAN,
        stand: "sword_stand1",
        walk: "sword_stand1",
        run: "sword_run1",
        sight: "knight/ksight.wav",
        missile: None,
        melee: true,
        movement: "walk",
    },
    PackSpecies {
        pack: "rogue",
        species: "wrath",
        classname: "monster_wrath",
        model: "wrath",
        head: None,
        health: 400,
        gib_health: NEG_INF,
        gibs: &["wrthgib1", "wrthgib2", "wrthgib3"],
        bounds: HULL,
        stand: "wrath_stand1",
        walk: "wrath_walk01",
        run: "wrath_run01",
        sight: "wrath/wsee.wav",
        missile: Some("wrath_attack"),
        melee: false,
        movement: "fly",
    },
    PackSpecies {
        pack: "rogue",
        species: "mummy",
        classname: "monster_mummy",
        model: "mummy",
        head: Some("h_zombie"),
        health: 500,
        gib_health: 0.0,
        gibs: &["gib1", "gib2", "gib3"],
        bounds: HULL,
        stand: "mummy_stand1",
        walk: "mummy_walk1",
        run: "mummy_run1",
        sight: "zombie/z_idle.wav",
        missile: Some("mummy_missile"),
        melee: false,
        movement: "walk",
    },
    PackSpecies {
        pack: "rogue",
        species: "lava-man",
        classname: "monster_lava_man",
        model: "lavaman",
        head: None,
        health: 1500,
        gib_health: NEG_INF,
        gibs: &[],
        bounds: LARGE,
        stand: "lavaman_idle1",
        walk: "lavaman_walk1",
        run: "lavaman_walk1",
        sight: "",
        missile: Some("lavaman_fire1"),
        melee: true,
        movement: "walk",
    },
    PackSpecies {
        pack: "rogue",
        species: "super-wrath",
        classname: "monster_super_wrath",
        model: "s_wrath",
        head: None,
        health: 1000,
        gib_health: NEG_INF,
        gibs: &[],
        bounds: HULL,
        stand: "overlord_stand1",
        walk: "overlord_walk01",
        run: "overlord_run01",
        sight: "",
        missile: Some("overlord_missile"),
        melee: true,
        movement: "fly",
    },
    PackSpecies {
        pack: "rogue",
        species: "morph",
        classname: "monster_morph",
        model: "morph_az",
        head: None,
        health: 2000,
        gib_health: NEG_INF,
        gibs: &[],
        bounds: HULL,
        stand: "morph_stand1",
        walk: "morph_walk1",
        run: "morph_run1",
        sight: "",
        missile: Some("morph_fire1"),
        melee: true,
        movement: "walk",
    },
    PackSpecies {
        pack: "rogue",
        species: "dragon",
        classname: "monster_dragon",
        model: "dragon",
        head: None,
        health: 4000,
        gib_health: NEG_INF,
        gibs: &[],
        bounds: LARGE,
        stand: "dragon_walk1",
        walk: "dragon_walk1",
        run: "dragon_walk1",
        sight: "dragon/see.wav",
        missile: None,
        melee: false,
        movement: "fly",
    },
];

/// Species of one pack (`registerMissionPackMonsters` selection).
pub fn pack_species(pack: &str) -> Vec<&'static PackSpecies> {
    ALL_SPECIES.iter().filter(|s| s.pack == pack).collect()
}

pub(crate) fn species_by_classname(classname: &str) -> Option<&'static PackSpecies> {
    ALL_SPECIES.iter().find(|s| s.classname == classname)
}

/// Armagon skill-scaled spawn health.
pub fn armagon_health(skill: i32) -> i32 {
    match skill {
        0 => 2000,
        1 => 2500,
        _ => 3500,
    }
}

/// Dragon spawn health.
pub fn dragon_health(skill: i32) -> f64 {
    3000.0 + 1000.0 * skill as f64
}

/// Lavaman awake body health.
pub fn lavaman_awake_health(skill: i32) -> f64 {
    1250.0 + 250.0 * skill as f64
}

// --- Spawn bodies / framework body ---

pub(crate) fn set_field(game: &mut Q1EntityServices, token: u64, key: &str, value: f64) {
    if let Some(a) = game.entity_mut(token) {
        a.fields.insert(key.to_string(), f(value).to_string());
    }
}

/// Framework spawn body for a pack species (TS `spawnDefault` parity):
/// model, health, solid, movement, bounds and start scheduling.
pub(crate) fn spawn_default(game: &mut Q1EntityServices, token: u64, spec: &PackSpecies) -> Result<(), String> {
    if let Some(a) = game.entity_mut(token) {
        a.model = format!("progs/{}.mdl", spec.model);
        a.max_health = spec.health as f64;
        a.solid = "slidebox".to_string();
        a.movement = match spec.movement {
            "walk" => "step".to_string(),
            _ => "fly".to_string(),
        };
        a.aimed_damage = true;
        a.damageable = true;
        a.movement_flags |= 32;
        match spec.movement {
            "fly" => a.movement_flags |= 1,
            "swim" => a.movement_flags |= 2,
            _ => {}
        }
        a.yaw_speed = if matches!(spec.movement, "fly" | "swim") { 10.0 } else { 20.0 };
        a.fields.insert("view_ofs".to_string(), "0 0 25".to_string());
        a.fields.insert("category".to_string(), "monster".to_string());
        a.fields.insert("pack.frame".to_string(), spec.stand.to_string());
        a.monster_species = Some(spec.species.to_string());
        a.bounds_min = spec.bounds.0;
        a.bounds_max = spec.bounds.1;
    }
    game.schedule(token, 0.1 + game.host.random() * 0.5, &format!("{}:monster_start", spec.pack));
    Ok(())
}

pub(crate) fn spec(token: u64, classname: &str) -> Result<&'static PackSpecies, String> {
    let _ = token;
    species_by_classname(classname).ok_or_else(|| format!("Unknown mission pack monster {classname}"))
}

/// `armagon.ts` spawn: linked body 64 below, skill yaw/worldtype.
pub fn spawn_armagon(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    let skill = game.skill;
    let origin = game.entity(token).map(|e| e.origin).unwrap_or([0.0, 0.0, 0.0]);
    let body = game.create("armagon_body", None, None);
    if let Some(a) = game.entity_mut(body) {
        a.origin = [origin[0], origin[1], origin[2] - 64.0];
        a.bounds_min = [-16.0, -16.0, -16.0];
        a.bounds_max = [16.0, 16.0, 16.0];
        a.solid = "none".to_string();
        a.model = "progs/armabody.mdl".to_string();
        a.fields.insert("trigger_field".to_string(), token.to_string());
    }
    if game.edition_rerelease {
        if let Some(a) = game.entity_mut(body) {
            a.fields.insert("oldorigin".to_string(), format!("{} {} {}", origin[0], origin[1], origin[2]));
        }
    } else if let Some(a) = game.entity_mut(body) {
        a.movement = "step".to_string();
    }
    if let Some(a) = game.entity_mut(token) {
        a.fields.insert("trigger_field".to_string(), body.to_string());
    }
    set_field(game, token, "fixangle", 0.0);
    set_field(game, token, "yaw_speed", match skill {
        0 => 5.0,
        1 => 9.0,
        _ => 12.0,
    });
    set_field(game, token, "worldtype", match skill {
        0 => 0.9,
        1 => 0.85,
        _ => 0.75,
    });
    set_field(game, token, "state", 0.0);
    set_field(game, token, "super_time", 0.0);
    set_field(game, token, "endtime", 0.0);
    let mut spec = *spec(token, "monster_armagon")?;
    spec.health = armagon_health(skill);
    spawn_default(game, token, &spec)
}

/// `charmed-base.ts` army spawn: framework body only.
pub fn spawn_army(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    spawn_default(game, token, spec(token, "monster_army")?)
}

/// `charmed-base.ts` dog spawn: framework body only.
pub fn spawn_dog(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    spawn_default(game, token, spec(token, "monster_dog")?)
}

fn decoy_setup(game: &mut Q1EntityServices, token: u64) {
    // First player colormap (host player seam).
    let colormap = game
        .entities
        .iter()
        .map(|e| e.token)
        .find(|t| game.host.is_player(*t))
        .and_then(|t| game.entity(t))
        .map(|p| p.number("colormap"))
        .unwrap_or(0.0);
    if let Some(a) = game.entity_mut(token) {
        a.model = "progs/player.mdl".to_string();
        a.bounds_min = HULL.0;
        a.bounds_max = HULL.1;
        a.fields.insert("view_ofs".to_string(), "0 0 22".to_string());
        a.solid = "slidebox".to_string();
        a.movement = "step".to_string();
        a.max_health = 3_000_000.0;
        a.fields.insert("colormap".to_string(), f(colormap).to_string());
    }
}

/// `decoy.ts` spawn: setup + framework body (`totalMonsters--` is a
/// host counter seam).
pub fn spawn_decoy(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    decoy_setup(game, token);
    spawn_default(game, token, spec(token, "monster_decoy")?)?;
    // Setup pins the player view offset after the framework body.
    if let Some(a) = game.entity_mut(token) {
        a.fields.insert("view_ofs".to_string(), "0 0 22".to_string());
    }
    Ok(())
}

/// `decoy.ts` `becomeDecoy`: spawn a decoy walking to `target`.
pub fn become_decoy(game: &mut Q1EntityServices, target: &str, origin: [f64; 3]) -> Result<u64, String> {
    let token = game.create("monster_decoy", None, None);
    decoy_setup(game, token);
    if let Some(a) = game.entity_mut(token) {
        a.origin = origin;
        a.target = target.to_string();
        a.damageable = true;
        a.aimed_damage = true;
        a.ideal_yaw = a.angles[1];
        if a.yaw_speed == 0.0 {
            a.yaw_speed = 20.0;
        }
        a.use_ = Some("hipnotic:monster_use".to_string());
        a.movement_flags |= 32;
        a.fields.insert("pack.path".to_string(), target.to_string());
    }
    let destination = if target.is_empty() { None } else { game.find(target).into_iter().next() };
    if let Some(dest) = destination {
        if let Some(a) = game.entity_mut(token) {
            a.fields.insert("goalentity".to_string(), dest.to_string());
            a.fields.insert("movetarget".to_string(), dest.to_string());
        }
    }
    spawn_default(game, token, spec(token, "monster_decoy")?)?;
    Ok(token)
}

/// `dragon.ts` spawn: room counters plus the activate frame.
pub fn spawn_dragon(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    set_field(game, token, "dragonInRoom", 1.0);
    set_field(game, token, "dragonInTransit", 0.0);
    set_field(game, token, "dragonAttacking", 0.0);
    set_field(game, token, "playerInRoom", 1.0);
    set_field(game, token, "playerInTransit", 0.0);
    set_field(game, token, "dragonPainSequence", 1.0);
    spawn_default(game, token, spec(token, "monster_dragon")?)?;
    let skill = game.skill;
    if let Some(a) = game.entity_mut(token) {
        a.solid = "slidebox".to_string();
        a.movement = "step".to_string();
        let yaw = a.number("yaw_speed");
        a.yaw_speed = if yaw != 0.0 { yaw } else { 10.0 };
        a.max_health = dragon_health(skill);
        a.pain = Some("rogue:monster_pain".to_string());
        a.die = Some("rogue:monster_die".to_string());
        a.fields.insert("pack.frame".to_string(), "dragon_activate".to_string());
    }
    // TS defers the first frame to time 0.1; drop the start think.
    game.cancel(token);
    game.schedule(token, (0.1 - game.time).max(0.0), "rogue:monster_frame");
    Ok(())
}

/// `eel.ts` spawn: randomized think delay plus weapon word.
pub fn spawn_eel(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    let now = game.time;
    let roll = game.host.random();
    if let Some(a) = game.entity_mut(token) {
        a.delay = f(now + roll * 6.0);
    }
    set_field(game, token, "weapon", 0.0);
    spawn_default(game, token, spec(token, "monster_eel")?)
}

/// `gremlin.ts` spawn: yaw word + 101 max health. `authoredGremlins++`
/// lives on the `MissionMonsterRegistry` (see `register_gremlin_spawn`);
/// the stolen-weapon state and the four ammo pools ride actor fields
/// (the host inventory seam has no in-crate home).
pub fn spawn_gremlin(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    if let Some(a) = game.entity_mut(token) {
        a.fields.insert("yaw_speed".to_string(), "40".to_string());
        a.fields.insert("stoleweapon".to_string(), "0".to_string());
        a.fields.insert("gorging".to_string(), "0".to_string());
        a.fields.insert("currentammo".to_string(), "0".to_string());
        a.fields.insert("gremlin:weapon".to_string(), String::new());
        a.fields.insert("ammo_shells".to_string(), "0".to_string());
        a.fields.insert("ammo_nails".to_string(), "0".to_string());
        a.fields.insert("ammo_rockets".to_string(), "0".to_string());
        a.fields.insert("ammo_cells".to_string(), "0".to_string());
    }
    spawn_default(game, token, spec(token, "monster_gremlin")?)?;
    if let Some(a) = game.entity_mut(token) {
        a.max_health = 101.0;
    }
    Ok(())
}

/// `lavaman.ts` `awake`: full body setup (`use` path and spawn path).
pub fn lavaman_awake(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    let skill = game.skill;
    if let Some(a) = game.entity_mut(token) {
        a.solid = "slidebox".to_string();
        a.movement = "step".to_string();
        a.damageable = true;
        a.aimed_damage = true;
        a.movement_flags |= 32;
        a.ideal_yaw = a.angles[1];
        let yaw = a.number("yaw_speed");
        a.yaw_speed = if yaw != 0.0 { yaw } else { 20.0 };
        a.model = "progs/lavaman.mdl".to_string();
        a.fields.insert("view_ofs".to_string(), "0 0 48".to_string());
        a.max_health = lavaman_awake_health(skill);
        a.bounds_min = LARGE.0;
        a.bounds_max = LARGE.1;
    }
    Ok(())
}

/// `lavaman.ts` spawn: asleep (spawnflag 2) or awake immediately.
pub fn spawn_lavaman(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    let flags = game.entity(token).map(|e| e.spawnflags as i64).unwrap_or(0);
    if (flags & 2) != 0 {
        if let Some(a) = game.entity_mut(token) {
            a.use_ = Some("rogue:monster_use".to_string());
        }
        return Ok(());
    }
    lavaman_awake(game, token)?;
    spawn_default(game, token, spec(token, "monster_lava_man")?)?;
    let skill = game.skill;
    if let Some(a) = game.entity_mut(token) {
        a.max_health = lavaman_awake_health(skill);
        a.fields.insert("view_ofs".to_string(), "0 0 48".to_string());
    }
    Ok(())
}

/// `morph.ts` spawn: skin selection by spawnflag, wake or sleep.
pub fn spawn_morph(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    let flags = game.entity(token).map(|e| e.spawnflags as i64).unwrap_or(0);
    let skin = if (flags & 2) != 0 {
        "progs/morph_az.mdl"
    } else if (flags & 4) != 0 {
        "progs/morph_eg.mdl"
    } else if (flags & 8) != 0 {
        "progs/morph_gr.mdl"
    } else {
        return Err("monster_morph: no skin selection!".to_string());
    };
    spawn_default(game, token, spec(token, "monster_morph")?)?;
    let targetname = game.entity(token).map(|e| e.targetname.clone()).unwrap_or_default();
    if !targetname.is_empty() {
        if let Some(a) = game.entity_mut(token) {
            a.use_ = Some("rogue:monster_use".to_string());
        }
        return Ok(());
    }
    morph_wake(game, token);
    if let Some(a) = game.entity_mut(token) {
        a.model = skin.to_string();
    }
    Ok(())
}

/// Morph `wake` (`use` + spawn): wake frame plus think delay.
pub fn morph_wake(game: &mut Q1EntityServices, token: u64) {
    let delay = game.entity(token).map(|e| e.delay).unwrap_or(0.0);
    if let Some(a) = game.entity_mut(token) {
        a.fields.insert("pack.frame".to_string(), "morph_wake".to_string());
    }
    let wait = if delay != 0.0 { (delay - game.time).max(0.0) } else { 0.1 };
    game.cancel(token);
    game.schedule(token, wait, "rogue:monster_frame");
}

/// `mummy.ts` spawn: ambush health, asleep squash.
pub fn spawn_mummy(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    spawn_default(game, token, spec(token, "monster_mummy")?)?;
    let flags = game.entity(token).map(|e| e.spawnflags as i64).unwrap_or(0);
    if (flags & 4) != 0 {
        if let Some(a) = game.entity_mut(token) {
            a.max_health = 1000.0;
        }
    }
    if (flags & 2) != 0 {
        set_field(game, token, "mummy:asleep", 1.0);
        if let Some(a) = game.entity_mut(token) {
            a.bounds_min = HULL.0;
            a.bounds_max = [16.0, 16.0, -16.0];
            a.solid = "none".to_string();
            let target = a.target.clone();
            a.fields.insert(
                "pack.frame".to_string(),
                if target.is_empty() { "mummy_sleep" } else { "mummy_wake" }.to_string(),
            );
        }
    }
    Ok(())
}

/// `overlord.ts` spawn: framework body only (teleport destination is a
/// host-side registration seam).
pub fn spawn_overlord(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    spawn_default(game, token, spec(token, "monster_super_wrath")?)
}

/// `scourge.ts` spawn: dodge state plus yaw word.
pub fn spawn_scourge(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    if let Some(a) = game.entity_mut(token) {
        a.fields.insert("yaw_speed".to_string(), "60".to_string());
        a.attack_state = "dodging".to_string();
    }
    set_field(game, token, "scourge:state", 0.0);
    spawn_default(game, token, spec(token, "monster_scourge")?)
}

/// `sword.ts` spawn: default wake delay of 10s.
pub fn spawn_sword(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    if let Some(a) = game.entity_mut(token) {
        if a.delay == 0.0 {
            a.delay = 10.0;
        }
    }
    spawn_default(game, token, spec(token, "monster_sword")?)
}

/// `wrath.ts` spawn: yaw word.
pub fn spawn_wrath(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    if let Some(a) = game.entity_mut(token) {
        a.fields.insert("yaw_speed".to_string(), "35".to_string());
    }
    spawn_default(game, token, spec(token, "monster_wrath")?)
}

// --- Factory table + registration ---

pub type SpeciesSpawnFn = fn(&mut Q1EntityServices, u64) -> Result<(), String>;

/// Spawn function for a classname (species dispatch).
pub fn spawn_fn_for(classname: &str) -> Option<SpeciesSpawnFn> {
    Some(match classname {
        "monster_armagon" => spawn_armagon,
        "monster_army" => spawn_army,
        "monster_dog" => spawn_dog,
        "monster_decoy" => spawn_decoy,
        "monster_gremlin" => spawn_gremlin,
        "monster_scourge" => spawn_scourge,
        "monster_eel" => spawn_eel,
        "monster_sword" => spawn_sword,
        "monster_wrath" => spawn_wrath,
        "monster_mummy" => spawn_mummy,
        "monster_lava_man" => spawn_lavaman,
        "monster_super_wrath" => spawn_overlord,
        "monster_morph" => spawn_morph,
        "monster_dragon" => spawn_dragon,
        _ => return None,
    })
}

/// `PackMonsterDefinition` factory row for one species. Frame tables
/// are `q1_missionpack_frames` rows (left empty here; the registry
/// resolves frames by name at dispatch).
pub fn definition(pack: &str, species: &PackSpecies, skill: i32) -> PackMonsterDefinition {
    let health = match species.species {
        "armagon" => armagon_health(skill),
        "dragon" => dragon_health(skill) as i32,
        _ => species.health,
    };
    PackMonsterDefinition {
        spec_classnames: vec![species.classname.to_string()],
        species: species.species.to_string(),
        stand: species.stand.to_string(),
        walk: species.walk.to_string(),
        run: species.run.to_string(),
        health,
        frame_table: crate::q1_monster_runtime::pack_frame_stem(pack, species.species).to_string(),
        frames: Vec::new(),
        actions: std::collections::HashMap::new(),
        base_behavior: false,
        has_spawn: species.species != "army" && species.species != "dog" && species.species != "super-wrath",
        has_start: species.species == "mummy",
        has_pain: true,
        has_die: true,
        has_melee: species.melee,
        has_check_attack: matches!(
            species.species,
            "armagon" | "army" | "dog" | "gremlin" | "scourge" | "lava-man"
        ),
        has_ai: false,
    }
}

/// Factory table for a pack (`registerMissionPackMonsters` order:
/// scourge, gremlin, armagon, decoy, army, dog / eel, sword, wrath,
/// mummy, lavaman, overlord, morph, dragon).
pub fn definitions(pack: &str, skill: i32) -> Vec<PackMonsterDefinition> {
    pack_species(pack)
        .into_iter()
        .map(|s| definition(pack, s, skill))
        .collect()
}

/// Register definitions into a [`MissionMonsterRegistry`]. Fails on
/// duplicate classnames (the registry keeps its duplicate guard);
/// `MissionPackRuntime::new` pre-registers the species table, so this
/// is for a fresh registry or as a `defs` source for the orchestrator.
pub fn register_species_live(registry: &mut MissionMonsterRegistry, pack: &str, skill: i32) -> Result<(), String> {
    for def in definitions(pack, skill) {
        registry.register(def)?;
    }
    Ok(())
}

/// Register per-species spawn handlers into [`Q1EntityServices`]:
/// replace when the foundation table already owns the classname,
/// otherwise register (TS `register()` parity).
pub fn register_species_spawns(game: &mut Q1EntityServices, pack: &str) -> Result<(), String> {
    for species in pack_species(pack) {
        let Some(handler) = spawn_fn_for(species.classname) else {
            continue;
        };
        let spawn: crate::q1_entity_services::Q1SpawnFn = Arc::new(handler);
        if game.has_spawn(species.classname) {
            game.replace_spawn(species.classname, spawn)?;
        } else {
            game.register_spawn(species.classname, spawn)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game() -> Q1EntityServices {
        Q1EntityServices::default()
    }

    #[test]
    fn species_table_covers_index() {
        assert_eq!(ALL_SPECIES.len(), 14);
        assert_eq!(pack_species("hipnotic").len(), 6);
        assert_eq!(pack_species("rogue").len(), 8);
        // Every TS definition row from monsters/index.ts is present.
        for classname in [
            "monster_armagon",
            "monster_army",
            "monster_dog",
            "monster_decoy",
            "monster_gremlin",
            "monster_scourge",
            "monster_eel",
            "monster_sword",
            "monster_wrath",
            "monster_mummy",
            "monster_lava_man",
            "monster_super_wrath",
            "monster_morph",
            "monster_dragon",
        ] {
            assert!(species_by_classname(classname).is_some(), "{classname}");
            assert!(spawn_fn_for(classname).is_some(), "{classname}");
        }
    }

    #[test]
    fn spawn_defaults_apply_spec() {
        let mut game = game();
        let token = game.create("monster_eel", None, None);
        spawn_eel(&mut game, token).unwrap();
        let a = game.entity(token).expect("eel");
        assert_eq!(a.model, "progs/eel2.mdl");
        assert_eq!(a.max_health, 60.0);
        assert_eq!(a.solid, "slidebox");
        assert_eq!(a.bounds_max, [16.0, 16.0, 32.0]);
        assert_eq!(a.monster_species.as_deref(), Some("eel"));
        assert_ne!(a.movement_flags & 32, 0);
        // Eel delay is randomized 0..6 into the future.
        assert!(a.delay >= 0.0);
        // Start pending.
        assert!(game.pending_thinks() > 0);
    }

    #[test]
    fn armagon_body_and_skill() {
        let mut game = game();
        game.skill = 2;
        let token = game.create("monster_armagon", None, None);
        if let Some(a) = game.entity_mut(token) {
            a.origin = [0.0, 0.0, 100.0];
        }
        spawn_armagon(&mut game, token).unwrap();
        let body = game
            .entities
            .iter()
            .find(|e| e.classname == "armagon_body")
            .expect("body spawned");
        assert_eq!(body.origin[2], 36.0);
        assert_eq!(body.model, "progs/armabody.mdl");
        let a = game.entity(token).expect("armagon");
        assert_eq!(a.max_health, 3500.0);
        assert_eq!(a.number("yaw_speed"), 12.0);
        assert_eq!(a.number("worldtype"), 0.75);
    }

    #[test]
    fn species_overrides() {
        let mut game = game();
        // Gremlin 101 health + yaw word.
        let grem = game.create("monster_gremlin", None, None);
        spawn_gremlin(&mut game, grem).unwrap();
        assert_eq!(game.entity(grem).expect("grem").max_health, 101.0);
        // Scourge dodging.
        let scourge = game.create("monster_scourge", None, None);
        spawn_scourge(&mut game, scourge).unwrap();
        assert_eq!(game.entity(scourge).expect("sc").attack_state, "dodging");
        // Sword default delay.
        let sword = game.create("monster_sword", None, None);
        spawn_sword(&mut game, sword).unwrap();
        assert_eq!(game.entity(sword).expect("sw").delay, 10.0);
        // Wrath yaw word.
        let wrath = game.create("monster_wrath", None, None);
        spawn_wrath(&mut game, wrath).unwrap();
        assert_eq!(game.entity(wrath).expect("wr").text("yaw_speed"), "35");
        // Morph without skin flags errs.
        let morph = game.create("monster_morph", None, None);
        assert!(spawn_morph(&mut game, morph).is_err());
        // Morph asleep with targetname -> use callback.
        let morph2 = game.create("monster_morph", None, None);
        if let Some(a) = game.entity_mut(morph2) {
            a.spawnflags = 2.0;
            a.targetname = "sleep".to_string();
        }
        spawn_morph(&mut game, morph2).unwrap();
        assert_eq!(
            game.entity(morph2).expect("mo2").use_.as_deref(),
            Some("rogue:monster_use")
        );
        // Mummy asleep squash.
        let mummy = game.create("monster_mummy", None, None);
        if let Some(a) = game.entity_mut(mummy) {
            a.spawnflags = 2.0;
        }
        spawn_mummy(&mut game, mummy).unwrap();
        let m = game.entity(mummy).expect("mummy");
        assert_eq!(m.solid, "none");
        assert_eq!(m.bounds_max[2], -16.0);
        assert_eq!(m.number("mummy:asleep"), 1.0);
        // Lavaman asleep keeps `use`.
        let lava = game.create("monster_lava_man", None, None);
        if let Some(a) = game.entity_mut(lava) {
            a.spawnflags = 2.0;
        }
        spawn_lavaman(&mut game, lava).unwrap();
        assert_eq!(
            game.entity(lava).expect("lava").use_.as_deref(),
            Some("rogue:monster_use")
        );
        // Dragon room counters + activate frame.
        let dragon = game.create("monster_dragon", None, None);
        spawn_dragon(&mut game, dragon).unwrap();
        assert!(game.is_live(dragon));
    }

    #[test]
    fn registry_and_service_registration() {
        let mut registry = MissionMonsterRegistry::new("rogue");
        register_species_live(&mut registry, "rogue", 1).unwrap();
        assert!(registry.require("monster_dragon").is_ok());
        assert!(registry.require("monster_eel").is_ok());
        // Duplicate guard fires for a second registration.
        assert!(register_species_live(&mut registry, "rogue", 1).is_err());
        let mut game = game();
        register_species_spawns(&mut game, "hipnotic").unwrap();
        assert!(game.has_spawn("monster_scourge"));
        assert!(game.has_spawn("monster_armagon"));
        assert!(game.has_spawn("monster_army"));
        assert!(game.has_spawn("monster_dog"));
        assert!(game.has_spawn("monster_decoy"));
        // Spawn dispatch through the service table.
        let token = game.create("monster_army", None, None);
        game.spawn_entity(token).unwrap();
        assert_eq!(game.entity(token).expect("army").max_health, 30.0);
    }

    #[test]
    fn decoy_setup_and_become() {
        let mut game = game();
        let target = game.create("info_null", None, None);
        if let Some(a) = game.entity_mut(target) {
            a.targetname = "decoyt".to_string();
        }
        let decoy = become_decoy(&mut game, "decoyt", [1.0, 2.0, 3.0]).unwrap();
        let d = game.entity(decoy).expect("decoy");
        assert_eq!(d.model, "progs/player.mdl");
        assert_eq!(d.max_health, 3_000_000.0);
        assert_eq!(d.text("view_ofs"), "0 0 22");
        assert_eq!(d.target, "decoyt");
        assert_eq!(d.use_.as_deref(), Some("hipnotic:monster_use"));
    }
}
