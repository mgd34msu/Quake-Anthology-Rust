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
pub(crate) fn spawn_default(
    game: &mut Q1EntityServices,
    token: u64,
    spec: &PackSpecies,
) -> Result<(), String> {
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
        a.yaw_speed = if matches!(spec.movement, "fly" | "swim") {
            10.0
        } else {
            20.0
        };
        a.fields
            .insert("view_ofs".to_string(), "0 0 22".to_string());
        a.fields
            .insert("category".to_string(), "monster".to_string());
        a.fields
            .insert("pack.frame".to_string(), spec.stand.to_string());
        a.monster_species = Some(spec.species.to_string());
        a.bounds_min = spec.bounds.0;
        a.bounds_max = spec.bounds.1;
    }
    game.schedule(
        token,
        0.1 + game.host.random() * 0.5,
        &format!("{}:monster_start", spec.pack),
    );
    Ok(())
}

pub(crate) fn spec(token: u64, classname: &str) -> Result<&'static PackSpecies, String> {
    let _ = token;
    species_by_classname(classname)
        .ok_or_else(|| format!("Unknown mission pack monster {classname}"))
}

/// `armagon.ts` spawn: linked body 64 below, skill yaw/worldtype.
pub fn spawn_armagon(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    let skill = game.skill;
    let origin = game
        .entity(token)
        .map(|e| e.origin)
        .unwrap_or([0.0, 0.0, 0.0]);
    let body = game.create("armagon_body", None, None);
    if let Some(a) = game.entity_mut(body) {
        a.origin = [origin[0], origin[1], origin[2] - 64.0];
        a.bounds_min = [-16.0, -16.0, -16.0];
        a.bounds_max = [16.0, 16.0, 16.0];
        a.solid = "none".to_string();
        a.model = "progs/armabody.mdl".to_string();
        a.fields
            .insert("trigger_field".to_string(), token.to_string());
    }
    if game.edition_rerelease {
        if let Some(a) = game.entity_mut(body) {
            a.fields.insert(
                "oldorigin".to_string(),
                format!("{} {} {}", origin[0], origin[1], origin[2]),
            );
        }
    } else if let Some(a) = game.entity_mut(body) {
        a.movement = "step".to_string();
    }
    if let Some(a) = game.entity_mut(token) {
        a.fields
            .insert("trigger_field".to_string(), body.to_string());
    }
    set_field(game, token, "fixangle", 0.0);
    set_field(
        game,
        token,
        "yaw_speed",
        match skill {
            0 => 5.0,
            1 => 9.0,
            _ => 12.0,
        },
    );
    set_field(
        game,
        token,
        "worldtype",
        match skill {
            0 => 0.9,
            1 => 0.85,
            _ => 0.75,
        },
    );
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
        a.fields
            .insert("view_ofs".to_string(), "0 0 22".to_string());
        a.solid = "slidebox".to_string();
        a.movement = "step".to_string();
        a.max_health = 3_000_000.0;
        a.fields
            .insert("colormap".to_string(), f(colormap).to_string());
    }
}

/// `decoy.ts` spawn: setup + framework body (`totalMonsters--` is a
/// host counter seam).
pub fn spawn_decoy(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    decoy_setup(game, token);
    spawn_default(game, token, spec(token, "monster_decoy")?)?;
    // Setup pins the player view offset after the framework body.
    if let Some(a) = game.entity_mut(token) {
        a.fields
            .insert("view_ofs".to_string(), "0 0 22".to_string());
    }
    Ok(())
}

/// `decoy.ts` `becomeDecoy`: spawn a decoy walking to `target`.
pub fn become_decoy(
    game: &mut Q1EntityServices,
    target: &str,
    origin: [f64; 3],
) -> Result<u64, String> {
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
    let destination = if target.is_empty() {
        None
    } else {
        game.find(target).into_iter().next()
    };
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
        a.fields
            .insert("pack.frame".to_string(), "dragon_activate".to_string());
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
        a.fields
            .insert("view_ofs".to_string(), "0 0 48".to_string());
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
        a.fields
            .insert("view_ofs".to_string(), "0 0 48".to_string());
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
    let targetname = game
        .entity(token)
        .map(|e| e.targetname.clone())
        .unwrap_or_default();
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
    if is_spawn_point_empty(game, token) {
        morph_setup(game, token);
        if let Some(a) = game.entity_mut(token) {
            a.fields
                .insert("pack.frame".to_string(), "morph_wake1".to_string());
        }
    } else if let Some(a) = game.entity_mut(token) {
        a.fields
            .insert("pack.frame".to_string(), "morph_wake".to_string());
    }
    let delay = game.entity(token).map(|e| e.delay).unwrap_or(0.0);
    let wait = if delay != 0.0 {
        (delay - game.time).max(0.0)
    } else {
        0.1
    };
    game.cancel(token);
    game.schedule(token, wait, "rogue:monster_frame");
}

fn pack_emit(game: &Q1EntityServices, kind: &str, detail: &str, token: Option<u64>, at: [f64; 3]) {
    game.host.emit(&crate::q1_entity_services::Q1HostEvent {
        kind: kind.to_string(),
        detail: detail.to_string(),
        token,
        at,
    });
}

fn pack_num(game: &Q1EntityServices, token: u64, key: &str) -> f64 {
    game.entity(token).map(|e| e.number(key)).unwrap_or(0.0)
}

fn pack_origin(game: &Q1EntityServices, token: u64) -> [f64; 3] {
    game.entity(token)
        .map(|e| e.origin)
        .unwrap_or([0.0, 0.0, 0.0])
}

fn pack_vadd(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn pack_vsub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn pack_vscale(a: [f64; 3], s: f64) -> [f64; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}

fn pack_len(a: [f64; 3]) -> f64 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}

fn pack_normalize(a: [f64; 3]) -> [f64; 3] {
    let len = pack_len(a);
    if len == 0.0 {
        [0.0, 0.0, 0.0]
    } else {
        [a[0] / len, a[1] / len, a[2] / len]
    }
}

fn pack_face(game: &mut Q1EntityServices, token: u64) {
    let enemy = game.entity(token).and_then(|e| e.monster_enemy);
    let Some(enemy) = enemy else {
        return;
    };
    let delta = pack_vsub(pack_origin(game, enemy), pack_origin(game, token));
    if let Some(a) = game.entity_mut(token) {
        a.ideal_yaw = delta[1].atan2(delta[0]).to_degrees();
    }
}

fn pack_eye(game: &Q1EntityServices, token: u64) -> [f64; 3] {
    let origin = pack_origin(game, token);
    let view = game
        .entity(token)
        .map(|e| e.vector("view_ofs"))
        .unwrap_or([0.0, 0.0, 25.0]);
    if view == [0.0, 0.0, 0.0] {
        pack_vadd(origin, [0.0, 0.0, 25.0])
    } else {
        pack_vadd(origin, view)
    }
}

fn pack_visible(game: &Q1EntityServices, token: u64, enemy: u64) -> bool {
    game.host
        .visible(pack_origin(game, token), pack_origin(game, enemy))
}

/// `isSpawnPointEmpty` (`overlord.ts`): no blocking actor within 64.
pub fn is_spawn_point_empty(game: &Q1EntityServices, token: u64) -> bool {
    let origin = pack_origin(game, token);
    for other in &game.entities {
        if other.token == token || other.solid == "none" {
            continue;
        }
        let distance = pack_len(pack_vsub(other.origin, origin));
        if distance > 64.0 {
            continue;
        }
        let classname = other.classname.clone();
        let placed_item = classname.starts_with("item_") || classname.starts_with("weapon_");
        if (other.movement_flags & 32) != 0
            || classname == "player"
            || other.think.is_some()
            || placed_item
        {
            return false;
        }
    }
    true
}

/// `overlordDestination`: forward best, else furthest empty destination.
pub fn overlord_destination(game: &Q1EntityServices) -> Option<u64> {
    let player = game
        .entities
        .iter()
        .map(|e| e.token)
        .find(|t| game.host.is_player(*t))
        .or(game.world_token);
    let (origin, angles) = match player {
        Some(player) => (
            pack_origin(game, player),
            game.entity(player)
                .map(|e| e.angles)
                .unwrap_or([0.0, 0.0, 0.0]),
        ),
        None => ([0.0, 0.0, 0.0], [0.0, 0.0, 0.0]),
    };
    let forward = crate::q1_addon_ctf_live::basis_q1(angles).forward;
    let mut best: Option<u64> = None;
    let mut furthest: Option<(u64, f64)> = None;
    for entity in &game.entities {
        if entity.classname != "info_overlord_destination"
            || !is_spawn_point_empty(game, entity.token)
        {
            continue;
        }
        let delta = pack_vsub(entity.origin, origin);
        let current = pack_len(delta);
        let dot = {
            let n = pack_normalize(delta);
            n[0] * forward[0] + n[1] * forward[1] + n[2] * forward[2]
        };
        if dot > 0.6 && current > 150.0 {
            best = Some(entity.token);
        }
        if furthest.is_none_or(|(_, d)| current > d) {
            furthest = Some((entity.token, current));
        }
    }
    best.or_else(|| furthest.map(|(token, _)| token))
}

/// `dropToFloor` (`helpers.ts`): ground trace via the host seam.
pub fn drop_to_floor(game: &mut Q1EntityServices, token: u64) -> bool {
    let origin = pack_origin(game, token);
    let floor = match game.host.ground_at(origin) {
        Ok(floor) => floor,
        Err(_) => return false,
    };
    if floor == origin {
        return false;
    }
    if let Some(a) = game.entity_mut(token) {
        a.movement_flags |= 512;
        a.origin = floor;
    }
    true
}

// ---- Charmed base (`charmed-base.ts` + `base/grunt.ts`) ----

/// `armyFire` (charmed/hipnotic kind): lead aim, bullet host remainder.
pub fn charmed_army_fire(game: &mut Q1EntityServices, token: u64) {
    pack_face(game, token);
    pack_emit(
        game,
        "sound",
        "soldier/sattck1.wav",
        Some(token),
        pack_origin(game, token),
    );
    let enemy = game.entity(token).and_then(|e| e.monster_enemy);
    let Some(enemy) = enemy else {
        return;
    };
    let velocity = game
        .entity(enemy)
        .map(|e| e.velocity)
        .unwrap_or([0.0, 0.0, 0.0]);
    let aim = pack_vsub(
        pack_vsub(pack_origin(game, enemy), pack_vscale(velocity, 0.2)),
        pack_origin(game, token),
    );
    let angle = game
        .entity(token)
        .map(|e| e.vector("v_angle"))
        .unwrap_or([0.0, 0.0, 0.0]);
    pack_emit(
        game,
        "fire-bullets",
        &format!("charmed-army:{:?}:{:?}", pack_normalize(aim), angle),
        Some(token),
        pack_origin(game, token),
    );
    pack_emit(
        game,
        "effect",
        "muzzleflash",
        Some(token),
        pack_origin(game, token),
    );
}

/// `grunt:army_atk5`: face + fire + muzzle effect bit.
pub fn charmed_army_atk5(game: &mut Q1EntityServices, token: u64) {
    pack_face(game, token);
    charmed_army_fire(game, token);
    if let Some(a) = game.entity_mut(token) {
        a.effects |= 2;
    }
}

/// `grunt:army_atk7`: nightmare quick refire.
pub fn charmed_army_atk7(game: &mut Q1EntityServices, token: u64) {
    pack_face(game, token);
    let refired = pack_num(game, token, "monster_refired") != 0.0;
    if game.skill == 3 && !refired {
        let enemy = game.entity(token).and_then(|e| e.monster_enemy);
        if enemy.is_some_and(|e| pack_visible(game, token, e)) {
            set_field(game, token, "monster_refired", 1.0);
            if let Some(a) = game.entity_mut(token) {
                a.fields
                    .insert("pack.frame".to_string(), "army_atk1".to_string());
            }
        }
    }
}

/// `armyCheckAttack` (grunt kind, distance ladder).
pub fn charmed_army_check_attack(game: &mut Q1EntityServices, token: u64) -> bool {
    let enemy = game.entity(token).and_then(|e| e.monster_enemy);
    let Some(enemy) = enemy else {
        return false;
    };
    let until = game
        .entity(token)
        .map(|e| e.monster_attack_finished)
        .unwrap_or(0.0);
    if game.time < until {
        return false;
    }
    let distance = pack_len(pack_vsub(
        pack_origin(game, token),
        pack_origin(game, enemy),
    ));
    if distance >= 1000.0 {
        return false;
    }
    if !pack_visible(game, token, enemy) {
        return false;
    }
    let chance = if distance < 120.0 {
        0.9
    } else if distance < 500.0 {
        0.4
    } else {
        0.05
    };
    if game.host.random() >= chance {
        return false;
    }
    if let Some(a) = game.entity_mut(token) {
        a.fields
            .insert("pack.frame".to_string(), "army_atk1".to_string());
    }
    let roll = game.host.random();
    let now = game.time;
    if let Some(a) = game.entity_mut(token) {
        a.monster_attack_finished = now + 1.0 + roll;
    }
    if game.host.random() < 0.3 {
        let lefty = pack_num(game, token, "lefty") == 0.0;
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

/// `armyPain` (grunt kind, no nightmare resistance).
pub fn charmed_army_pain(game: &mut Q1EntityServices, token: u64) {
    let until = game
        .entity(token)
        .map(|e| e.monster_pain_finished)
        .unwrap_or(0.0);
    if until > game.time {
        return;
    }
    let r = game.host.random();
    let now = game.time;
    if let Some(a) = game.entity_mut(token) {
        a.monster_pain_finished = now + if r < 0.2 { 0.6 } else { 1.1 };
    }
    let frame = if r < 0.2 {
        "army_pain1"
    } else if r < 0.6 {
        "army_painb1"
    } else {
        "army_painc1"
    };
    if let Some(a) = game.entity_mut(token) {
        a.fields.insert("pack.frame".to_string(), frame.to_string());
    }
    let sound = if r < 0.2 {
        "soldier/pain1.wav"
    } else {
        "soldier/pain2.wav"
    };
    pack_emit(game, "sound", sound, Some(token), pack_origin(game, token));
}

/// `dropShells`: clear solid, spawn five shells.
pub fn charmed_drop_shells(game: &mut Q1EntityServices, token: u64) {
    if let Some(a) = game.entity_mut(token) {
        a.solid = "none".to_string();
    }
    pack_emit(
        game,
        "spawn-backpack",
        ":5,0,0,0",
        Some(token),
        pack_origin(game, token),
    );
}

/// `walkBack`: walk away (physics host remainder).
pub fn charmed_walk_back(game: &mut Q1EntityServices, token: u64, distance: f64) {
    let yaw = game.entity(token).map(|e| e.angles[1]).unwrap_or(0.0) + 180.0;
    pack_emit(
        game,
        "walk-back",
        &format!("{yaw}:{distance}"),
        Some(token),
        pack_origin(game, token),
    );
    if let Some(a) = game.entity_mut(token) {
        a.fields.insert(
            "pack.frame".to_string(),
            format!("ai_back({distance})").replace(".0", ""),
        );
    }
}

/// `dogBite` (grunt kind, triple-random damage).
pub fn charmed_dog_bite(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    let enemy = game.entity(token).and_then(|e| e.monster_enemy);
    let Some(enemy) = enemy else {
        return Ok(());
    };
    if let Some(a) = game.entity_mut(token) {
        a.monster_mode = "charge".to_string();
    }
    let distance = pack_len(pack_vsub(
        pack_origin(game, token),
        pack_origin(game, enemy),
    ));
    if pack_visible(game, token, enemy) && distance <= 100.0 {
        let damage = (game.host.random() + game.host.random() + game.host.random()) * 8.0;
        game.damage(enemy, token, Some(token), damage, "dog_bite")?;
    }
    Ok(())
}

/// `dogLeap` (hipnotic touch name).
pub fn charmed_dog_leap(game: &mut Q1EntityServices, token: u64) {
    pack_face(game, token);
    if let Some(a) = game.entity_mut(token) {
        a.touch = Some("hipnotic:Dog_JumpTouch".to_string());
        let forward = crate::q1_addon_ctf_live::basis_q1(a.angles).forward;
        a.origin = pack_vadd(a.origin, [0.0, 0.0, 1.0]);
        a.velocity = pack_vadd(pack_vscale(forward, 300.0), [0.0, 0.0, 200.0]);
        a.ground = None;
        a.movement_flags &= !512;
    }
}

/// `Dog_JumpTouch` (hipnotic kind).
pub fn charmed_dog_jump_touch(
    game: &mut Q1EntityServices,
    token: u64,
    other: u64,
) -> Result<(), String> {
    if game.host.health_of(token) <= 0.0 {
        return Ok(());
    }
    let can_hurt = game.entity(other).map(|e| e.damageable).unwrap_or(false);
    let speed = pack_len(
        game.entity(token)
            .map(|e| e.velocity)
            .unwrap_or([0.0, 0.0, 0.0]),
    );
    if can_hurt && speed > 300.0 {
        game.damage(
            other,
            token,
            Some(token),
            10.0 + 10.0 * game.host.random(),
            "dog_jump",
        )?;
    }
    let grounded = game
        .entity(token)
        .map(|e| e.ground)
        .unwrap_or(None)
        .is_some();
    if grounded || (game.entity(token).map(|e| e.movement_flags).unwrap_or(0) & 512) != 0 {
        if let Some(a) = game.entity_mut(token) {
            a.touch = None;
        }
        let next = if grounded { "dog_run1" } else { "dog_leap1" };
        if let Some(a) = game.entity_mut(token) {
            a.fields.insert("pack.frame".to_string(), next.to_string());
        }
        game.schedule(token, 0.1, "rogue:monster_frame");
    }
    Ok(())
}

/// `dogCheckAttack` (grunt kind, 120 melee / 80-150 leap band).
pub fn charmed_dog_check_attack(game: &mut Q1EntityServices, token: u64) -> bool {
    let enemy = game.entity(token).and_then(|e| e.monster_enemy);
    let Some(enemy) = enemy else {
        return false;
    };
    let distance = pack_len(pack_vsub(
        pack_origin(game, token),
        pack_origin(game, enemy),
    ));
    if distance < 120.0 {
        if let Some(a) = game.entity_mut(token) {
            a.attack_state = "melee".to_string();
        }
        return true;
    }
    let height = 64.0;
    let own = pack_origin(game, token);
    let target = pack_origin(game, enemy);
    let vertical = own[2] - 24.0 <= target[2] - 24.0 + height * 0.75
        && own[2] + 40.0 >= target[2] - 24.0 + height * 0.25;
    let horizontal = ((target[0] - own[0]).powi(2) + (target[1] - own[1]).powi(2)).sqrt();
    if !vertical || horizontal < 80.0 || horizontal > 150.0 {
        return false;
    }
    if let Some(a) = game.entity_mut(token) {
        a.attack_state = "missile".to_string();
    }
    true
}

/// `dogPain` (grunt kind).
pub fn charmed_dog_pain(game: &mut Q1EntityServices, token: u64) {
    pack_emit(
        game,
        "sound",
        "dog/dpain1.wav",
        Some(token),
        pack_origin(game, token),
    );
    let frame = if game.host.random() > 0.5 {
        "dog_pain1"
    } else {
        "dog_painb1"
    };
    if let Some(a) = game.entity_mut(token) {
        a.fields.insert("pack.frame".to_string(), frame.to_string());
    }
}

// ---- Morph (`morph.ts`) ----

/// `setup`: stone body words.
pub fn morph_setup(game: &mut Q1EntityServices, token: u64) {
    let owner = game.entity(token).and_then(|e| e.owner);
    let owner_exists = owner.is_some_and(|o| game.entity(o).is_some());
    let owner_flags = owner
        .and_then(|o| game.entity(o))
        .map(|e| e.spawnflags)
        .unwrap_or(0.0);
    if let Some(a) = game.entity_mut(token) {
        a.solid = "slidebox".to_string();
        a.movement = "step".to_string();
        a.damageable = false;
        a.movement_flags |= 32;
        a.ideal_yaw = a.angles[1];
        if a.yaw_speed == 0.0 {
            a.yaw_speed = 20.0;
        }
        a.fields
            .insert("view_ofs".to_string(), "0 0 25".to_string());
        a.fields
            .insert("pack.frame".to_string(), "morph_wake1".to_string());
        a.bounds_min = HULL.0;
        a.bounds_max = HULL.1;
        a.pain = Some("rogue:monster_pain".to_string());
        a.die = Some("rogue:monster_die".to_string());
        a.max_health = if owner_exists { 200.0 } else { 2000.0 };
        if owner_exists {
            a.effects = 0;
            a.spawnflags = owner_flags;
        } else {
            a.effects |= 8;
        }
        a.skin = 2;
    }
    pack_emit(
        game,
        "health",
        if owner_exists { "200" } else { "2000" },
        Some(token),
        pack_origin(game, token),
    );
}

/// `morph_stab2`: melee slash or triple laser spread.
pub fn morph_stab(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    let enemy = game.entity(token).and_then(|e| e.monster_enemy);
    let Some(enemy) = enemy else {
        return Ok(());
    };
    if !pack_visible(game, token, enemy) {
        return Ok(());
    }
    pack_face(game, token);
    let target = pack_eye(game, enemy);
    let delta = pack_vsub(target, pack_origin(game, token));
    let distance = pack_len(delta);
    let direction = pack_normalize(delta);
    if distance <= 90.0 {
        pack_emit(
            game,
            "sound",
            "enforcer/enfstop.wav",
            Some(token),
            pack_origin(game, token),
        );
        game.damage(
            enemy,
            token,
            Some(token),
            crate::q1_addon_monsters::morph_stab_damage(game.host.random()),
            "morph_stab",
        )?;
        let basis = crate::q1_addon_ctf_live::basis_q1(
            game.entity(token)
                .map(|e| e.angles)
                .unwrap_or([0.0, 0.0, 0.0]),
        );
        pack_emit(game, "particles", "73:28", Some(enemy), target);
        let _ = basis;
        return Ok(());
    }
    if let Some(a) = game.entity_mut(token) {
        a.effects |= 2;
    }
    let basis = crate::q1_addon_ctf_live::basis_q1(
        game.entity(token)
            .map(|e| e.angles)
            .unwrap_or([0.0, 0.0, 0.0]),
    );
    let origin = pack_vadd(
        pack_vadd(pack_origin(game, token), pack_vscale(basis.forward, 80.0)),
        pack_vadd(pack_vscale(basis.right, 4.0), [0.0, 0.0, 4.0]),
    );
    let spread = if distance != 0.0 { 0.04 } else { 0.1 };
    let right = crate::q1_addon_ctf_live::basis_q1(
        game.entity(token)
            .map(|e| e.angles)
            .unwrap_or([0.0, 0.0, 0.0]),
    )
    .right;
    crate::q1_base_live::launch_laser(game, Some(token), origin, direction);
    crate::q1_base_live::launch_laser(
        game,
        Some(token),
        origin,
        pack_vadd(direction, pack_vscale(right, spread)),
    );
    crate::q1_base_live::launch_laser(
        game,
        Some(token),
        origin,
        pack_vsub(direction, pack_vscale(right, spread)),
    );
    Ok(())
}

/// `morph_smack`: heavy knockback inside 100.
pub fn morph_smack(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    let enemy = game.entity(token).and_then(|e| e.monster_enemy);
    let Some(enemy) = enemy else {
        return Ok(());
    };
    if !pack_visible(game, token, enemy) {
        return Ok(());
    }
    pack_face(game, token);
    let distance = pack_len(pack_vsub(
        pack_origin(game, token),
        pack_origin(game, enemy),
    ));
    if distance > 100.0 {
        return Ok(());
    }
    game.damage(
        enemy,
        token,
        Some(token),
        crate::q1_addon_monsters::morph_smack_damage(game.host.random()),
        "morph_smack",
    )?;
    let basis = crate::q1_addon_ctf_live::basis_q1(
        game.entity(token)
            .map(|e| e.angles)
            .unwrap_or([0.0, 0.0, 0.0]),
    );
    if let Some(a) = game.entity_mut(enemy) {
        a.velocity = pack_vadd(pack_vscale(basis.forward, 100.0), [0.0, 0.0, 100.0]);
    }
    Ok(())
}

/// `morph_fire`: triple laser toward `target`.
pub fn morph_fire(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    pack_face(game, token);
    if let Some(a) = game.entity_mut(token) {
        a.effects |= 2;
    }
    let target_offset = game
        .entity(token)
        .and_then(|e| e.monster_enemy)
        .map(|e| pack_origin(game, e))
        .unwrap_or([0.0, 0.0, 0.0]);
    let distance = pack_len(pack_vsub(target_offset, pack_origin(game, token)));
    let basis = crate::q1_addon_ctf_live::basis_q1(
        game.entity(token)
            .map(|e| e.angles)
            .unwrap_or([0.0, 0.0, 0.0]),
    );
    let origin = pack_vadd(
        pack_vadd(pack_origin(game, token), pack_vscale(basis.forward, 30.0)),
        pack_vadd(pack_vscale(basis.right, 8.5), [0.0, 0.0, 16.0]),
    );
    let direction = pack_normalize(pack_vsub(target_offset, pack_origin(game, token)));
    let spread = if distance > 400.0 { 0.04 } else { 0.1 };
    let right = crate::q1_addon_ctf_live::basis_q1(
        game.entity(token)
            .map(|e| e.angles)
            .unwrap_or([0.0, 0.0, 0.0]),
    )
    .right;
    crate::q1_base_live::launch_laser(game, Some(token), origin, direction);
    crate::q1_base_live::launch_laser(
        game,
        Some(token),
        origin,
        pack_vadd(direction, pack_vscale(right, spread)),
    );
    crate::q1_base_live::launch_laser(
        game,
        Some(token),
        origin,
        pack_vsub(direction, pack_vscale(right, spread)),
    );
    Ok(())
}

/// `morph_teleport`: summon a child at the destination.
pub fn morph_child(game: &mut Q1EntityServices, token: u64) -> Option<u64> {
    if game.entity(token).and_then(|e| e.owner).is_some() {
        return None;
    }
    let spawned = pack_num(game, token, "childrenSpawned") as i32;
    if spawned > 1 + game.skill {
        return None;
    }
    let destination = overlord_destination(game)?;
    let next = game.create("monster_morph", None, None);
    let model = game
        .entity(token)
        .map(|e| e.model.clone())
        .unwrap_or_default();
    let dest_origin = pack_origin(game, destination);
    let dest_mangle = game
        .entity(destination)
        .map(|e| e.mangle)
        .unwrap_or([0.0, 0.0, 0.0]);
    let enemy = game.entity(token).and_then(|e| e.monster_enemy);
    let movetarget = game
        .entity(token)
        .map(|e| e.text("movetarget"))
        .unwrap_or_default();
    let goalentity = game
        .entity(token)
        .map(|e| e.text("goalentity"))
        .unwrap_or_default();
    if let Some(a) = game.entity_mut(next) {
        a.model = model;
        a.owner = Some(token);
        a.mangle = dest_mangle;
        a.angles = dest_mangle;
        a.monster_enemy = enemy;
        a.fields.insert("movetarget".to_string(), movetarget);
        a.fields.insert("goalentity".to_string(), goalentity);
    }
    morph_setup(game, next);
    if let Some(a) = game.entity_mut(next) {
        a.origin = dest_origin;
    }
    drop_to_floor(game, token);
    if let Some(a) = game.entity_mut(next) {
        a.fields
            .insert("pack.frame".to_string(), "morph_wake1".to_string());
    }
    game.schedule(next, 0.3, "rogue:monster_frame");
    Some(next)
}

/// Morph melee pick.
pub fn morph_melee(game: &mut Q1EntityServices, token: u64) {
    let r = game.host.random();
    let frame = if r < 0.5 {
        "morph_bigattack01"
    } else if r < 0.75 {
        "morph_attack01"
    } else {
        "morph_knockback01"
    };
    if let Some(a) = game.entity_mut(token) {
        a.fields.insert("pack.frame".to_string(), frame.to_string());
    }
}

/// Morph pain: skill-3 summons, else 25% pain waves.
pub fn morph_pain(game: &mut Q1EntityServices, token: u64) {
    if game.skill == 3 {
        if game.host.random() > 0.5 {
            morph_child(game, token);
        }
        return;
    }
    let until = game
        .entity(token)
        .map(|e| e.monster_pain_finished)
        .unwrap_or(0.0);
    if until > game.time || game.host.random() > 0.25 {
        return;
    }
    let r = game.host.random();
    let now = game.time;
    if let Some(a) = game.entity_mut(token) {
        a.monster_pain_finished = now + 2.0;
    }
    pack_emit(
        game,
        "sound",
        "guard/pain1.wav",
        Some(token),
        pack_origin(game, token),
    );
    let frame = if r > 0.6 {
        "morph_painB1"
    } else {
        "morph_painA1"
    };
    if let Some(a) = game.entity_mut(token) {
        a.fields.insert("pack.frame".to_string(), frame.to_string());
    }
}

/// Morph die: stone collapse.
pub fn morph_die(game: &mut Q1EntityServices, token: u64) {
    pack_emit(
        game,
        "sound",
        "guard/death.wav",
        Some(token),
        pack_origin(game, token),
    );
    if let Some(a) = game.entity_mut(token) {
        a.solid = "none".to_string();
        a.fields
            .insert("pack.frame".to_string(), "morph_die1".to_string());
    }
    game.schedule(token, 0.1, "rogue:monster_frame");
}

/// Morph frame actions (`morph_die9`, `morph_wake1`, ...).
pub fn morph_frame_action(game: &mut Q1EntityServices, token: u64, name: &str) {
    match name {
        "morph:morph_die9" => {
            if let Some(a) = game.entity_mut(token) {
                a.skin += 1;
            }
        }
        "morph:morph_die21" => {
            let _ = game.remove(token);
        }
        "morph:morph_wake1" => {
            pack_emit(
                game,
                "sound",
                "guard/see1.wav",
                Some(token),
                pack_origin(game, token),
            );
            if let Some(owner) = game.entity(token).and_then(|e| e.owner) {
                if let Some(world) = game.world_token {
                    set_field(
                        game,
                        world,
                        "totalMonsters",
                        pack_num(game, world, "totalMonsters") + 1.0,
                    );
                }
                set_field(
                    game,
                    owner,
                    "childrenSpawned",
                    pack_num(game, owner, "childrenSpawned") + 1.0,
                );
                pack_emit(
                    game,
                    "monster-total",
                    &format!("{}", pack_num(game, owner, "childrenSpawned") as i32),
                    Some(owner),
                    pack_origin(game, token),
                );
            }
        }
        "morph:morph_wake15" => {
            if let Some(a) = game.entity_mut(token) {
                a.skin = 1;
            }
        }
        "morph:morph_wake31" => {
            if let Some(a) = game.entity_mut(token) {
                a.solid = "slidebox".to_string();
                a.damageable = true;
                a.aimed_damage = true;
                a.skin -= 1;
            }
            if game.entity(token).and_then(|e| e.owner).is_some() {
                if let Some(a) = game.entity_mut(token) {
                    a.fields
                        .insert("pack.frame".to_string(), "morph_run1".to_string());
                }
                game.schedule(token, 0.1, "rogue:monster_frame");
            }
        }
        _ => {}
    }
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
                if target.is_empty() {
                    "mummy_sleep"
                } else {
                    "mummy_wake"
                }
                .to_string(),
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
        has_spawn: species.species != "army"
            && species.species != "dog"
            && species.species != "super-wrath",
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
pub fn register_species_live(
    registry: &mut MissionMonsterRegistry,
    pack: &str,
    skill: i32,
) -> Result<(), String> {
    for def in definitions(pack, skill) {
        registry.register(def)?;
    }
    Ok(())
}

// --- Live action bodies: dragon / scourge / wrath / gremlin ---
// Over Q1EntityServices actor fields + host.emit events.

fn emit_sp(game: &Q1EntityServices, kind: &str, detail: &str, token: Option<u64>) {
    game.host.emit(&crate::q1_entity_services::Q1HostEvent {
        kind: kind.to_string(),
        detail: detail.to_string(),
        token,
        at: token
            .and_then(|t| game.entity(t))
            .map(|e| e.origin)
            .unwrap_or([0.0; 3]),
    });
}
fn num_sp(game: &Q1EntityServices, token: u64, key: &str) -> f64 {
    game.entity(token).map(|e| e.number(key)).unwrap_or(0.0)
}
fn set_sp(game: &mut Q1EntityServices, token: u64, key: &str, v: f64) {
    if let Some(a) = game.entity_mut(token) {
        a.fields.insert(key.to_string(), format!("{}", v));
    }
}
fn origin_sp(game: &Q1EntityServices, token: u64) -> [f64; 3] {
    game.entity(token).map(|e| e.origin).unwrap_or([0.0; 3])
}

/// Dragon `checkAttack`: forward cone + trace + cooldown.
pub fn dragon_check_attack(
    dot: f64,
    trace_fraction: f64,
    attacking: f64,
    missile: &str,
    attack_finished: f64,
    time: f64,
    distance: f64,
) -> String {
    if attacking != 0.0 || missile.is_empty() || attack_finished > time {
        return "none".to_string();
    }
    if dot <= 0.3 || trace_fraction != 1.0 {
        return "none".to_string();
    }
    if distance < 350.0 {
        "dragon_melee1".to_string()
    } else {
        missile.to_string()
    }
}

/// Dragon `fire`: plasma vs fireball count.
pub fn dragon_fire_kind(r: f64) -> &'static str {
    if r > 0.66 {
        "plasma"
    } else {
        "fireball"
    }
}
pub fn dragon_fire_count(plasma: bool, skill: i32, r: f64) -> i32 {
    if plasma {
        if skill > 1 {
            2
        } else {
            1
        }
    } else {
        (r * skill as f64 + 0.5).floor() as i32 + 1
    }
}
/// Dragon `stopAttack`: cooldown rand*2+4-skill.
pub fn dragon_stop_cooldown(r: f64, skill: i32) -> f64 {
    r * 2.0 + 4.0 - skill as f64
}
/// Dragon `pain`: 25% roll chain A..F.
pub fn dragon_pain_frame(seq: f64, r: f64) -> Option<String> {
    if r >= 0.25 {
        return None;
    }
    let name = match seq as i32 {
        1 => "A",
        2 => "F",
        3 => "E",
        4 => "D",
        5 => "C",
        6 => "B",
        _ => return None,
    };
    Some(format!("dragon_pain{name}1"))
}
/// Dragon `die`: violent-death gib counts.
pub fn dragon_die_count(variant: i32) -> i32 {
    if variant == 0 {
        39
    } else {
        15
    }
}

/// Dragon pain live (25% + 2s).
pub fn dragon_pain_live(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    if game
        .entity(token)
        .map(|e| e.monster_pain_finished)
        .unwrap_or(0.0)
        > game.time
        || game.host.random() >= 0.25
    {
        return Ok(());
    }
    let seq = num_sp(game, token, "dragonPainSequence");
    let tnow = game.time;
    if let Some(a) = game.entity_mut(token) {
        a.monster_pain_finished = f(time_f(tnow + 2.0));
    }
    if let Some(frame) = dragon_pain_frame(seq, 0.1) {
        emit_sp(game, "frame", &frame, Some(token));
    }
    emit_sp(game, "sound", "dragon/pain.wav", Some(token));
    Ok(())
}
fn time_f(v: f64) -> f64 {
    v as f32 as f64
}

/// Dragon `fire` live: sound + missile event + jaw flash.
pub fn dragon_fire_live(game: &mut Q1EntityServices, token: u64, skill: i32) -> Result<(), String> {
    emit_sp(game, "sound", "dragon/attack.wav", Some(token));
    let plasma = dragon_fire_kind(game.host.random()) == "plasma";
    let count = dragon_fire_count(plasma, skill, game.host.random());
    emit_sp(
        game,
        if plasma {
            "launch-plasma"
        } else {
            "launch-fireball"
        },
        &format!("{count}"),
        Some(token),
    );
    if let Some(a) = game.entity_mut(token) {
        a.effects |= 2;
    }
    Ok(())
}

/// Dragon `die` live: velocity throw + squish arm.
pub fn dragon_die_live(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    set_sp(game, token, "dragonDeathState", 1.0);
    if let Some(a) = game.entity_mut(token) {
        a.use_ = None;
    }
    emit_sp(game, "frame", "dragon_death1", Some(token));
    emit_sp(game, "sound", "dragon/death.wav", Some(token));
    Ok(())
}

/// Scourge `checkAttack` ladder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScourgeAttack {
    Melee,
    Missile,
    None,
}
pub fn scourge_check_attack(
    distance: f64,
    can_damage: bool,
    time: f64,
    attack_finished: f64,
    visible: bool,
    dz: f64,
    trace_hit: bool,
    crossed_water: bool,
) -> ScourgeAttack {
    if distance <= 100.0 && can_damage {
        return ScourgeAttack::Melee;
    }
    if time < attack_finished
        || !visible
        || dz > 64.0
        || dz < -200.0
        || distance > 1000.0
        || distance < 150.0
    {
        return ScourgeAttack::None;
    }
    if !trace_hit || crossed_water {
        return ScourgeAttack::None;
    }
    ScourgeAttack::Missile
}
/// Scourge `fire` offset use: origin helper (delta z -19, forward 14).
pub fn scourge_fire_flash(
    game: &mut Q1EntityServices,
    token: u64,
    offset: f64,
) -> Result<(), String> {
    if let Some(a) = game.entity_mut(token) {
        a.effects |= 2;
    }
    emit_sp(game, "launch-spike", &format!("{offset}"), Some(token));
    let tnow = game.time;
    if let Some(a) = game.entity_mut(token) {
        a.monster_attack_finished = time_f(tnow + 0.2);
    }
    Ok(())
}
/// Scourge tail damage: (r+r+r)*40.
pub fn scourge_tail_damage(r1: f64, r2: f64, r3: f64) -> f64 {
    f((r1 + r2 + r3) * 40.0)
}
/// Scourge pain gate: 1/50 of damage over 2s.
pub fn scourge_pain_gate(damage: f64, roll: f64, pain_finished: f64, time: f64) -> bool {
    !matches!(
        (roll * 50.0).partial_cmp(&damage),
        Some(std::cmp::Ordering::Greater)
    ) && !matches!(
        pain_finished.partial_cmp(&time),
        Some(std::cmp::Ordering::Greater)
    )
}

/// Wrath `wrathMissile(attack)`: origin offsets (forward/up/right).
pub fn wrath_missile_origin(attack: i32) -> (f64, f64, f64) {
    let forward = match attack {
        1 | 4 => 20.0,
        2 => 18.0,
        _ => 12.0,
    };
    let up = match attack {
        4 => 16.0,
        2 => 10.0,
        _ => 12.0,
    };
    let right = if attack == 3 { 20.0 } else { 0.0 };
    (forward, up, right)
}
/// Wrath attack frame pick.
pub fn wrath_attack_frame(r: f64) -> &'static str {
    if r < 0.25 {
        "wrath_at_a01"
    } else if r < 0.65 {
        "wrath_at_b01"
    } else {
        "wrath_at_c01"
    }
}
/// Wrath pain gate: 10% 0.5s else 3s + frame.
pub fn wrath_pain_gate(pain_finished: f64, time: f64, r: f64) -> Option<(f64, &'static str)> {
    if pain_finished > time {
        return None;
    }
    if r > 0.1 {
        Some((0.5, ""))
    } else {
        Some((
            3.0,
            if r < 0.07 {
                "wrath_pn_a01"
            } else {
                "wrath_pn_b01"
            },
        ))
    }
}
/// Wrath missile homing speed by skill.
pub fn wrath_homing_speed(skill: i32) -> f64 {
    if skill == 3 {
        550.0
    } else {
        400.0
    }
}

/// Wrath missile live.
pub fn wrath_missile_live(
    game: &mut Q1EntityServices,
    token: u64,
    attack: i32,
) -> Result<(), String> {
    let (forward, up, right) = wrath_missile_origin(attack);
    let from = origin_sp(game, token);
    emit_sp(
        game,
        "launch-wrath-missile",
        &format!("{forward}:{up}:{right}"),
        Some(token),
    );
    let tnow = game.time;
    if let Some(a) = game.entity_mut(token) {
        a.effects |= 2;
        a.monster_attack_finished = time_f(tnow + 2.0);
    }
    let _ = from;
    Ok(())
}

/// Gremlin `checkAttack` ladder (distance 90 / theft probability).
pub fn gremlin_check_attack(
    distance: f64,
    stole: f64,
    time: f64,
    attack_finished: f64,
    roll: f64,
) -> &'static str {
    if time < attack_finished {
        return "none";
    }
    if distance <= 90.0 && stole == 0.0 {
        return "melee";
    }
    if roll < 0.03 + stole {
        return "missile";
    }
    "none"
}
/// Gremlin melee damage: 10 + 5*r.
pub fn gremlin_melee_damage(r: f64) -> f64 {
    f(10.0 + 5.0 * r)
}
/// Gremlin gorge damage: 7 + 5*r.
pub fn gremlin_gorge_damage(r: f64) -> f64 {
    f(7.0 + 5.0 * r)
}
/// Gremlin pain gate: 1s + gun vs claw frame.
pub fn gremlin_pain_gate(pain_disabled: f64, pain_finished: f64, time: f64) -> bool {
    pain_disabled == 0.0
        && !matches!(
            pain_finished.partial_cmp(&time),
            Some(std::cmp::Ordering::Greater)
        )
}
/// Gremlin die: gib below -35 else flip/die.
pub fn gremlin_die_kind(health: f64, facing: f64, roll: f64, airborne: bool) -> &'static str {
    if health < -35.0 {
        "gib"
    } else if facing > 0.7 && roll < 0.5 && airborne {
        "gremlin_flip1"
    } else {
        "gremlin_die1"
    }
}

/// Gremlin melee live (gorge vs claw/lunge chains).
pub fn gremlin_melee_live(game: &mut Q1EntityServices, token: u64, r: f64) -> Result<(), String> {
    if num_sp(game, token, "gorging") != 0.0 {
        emit_sp(game, "frame", "gremlin_gorge1", Some(token));
        return Ok(());
    }
    if num_sp(game, token, "stoleweapon") != 0.0 {
        return Err("gremlin meleeing with stolen weapon".to_string());
    }
    let frame = if r < 0.3 {
        "gremlin_claw1"
    } else if r < 0.6 {
        "gremlin_lunge1"
    } else {
        "gremlin_claw1"
    };
    emit_sp(game, "frame", frame, Some(token));
    Ok(())
}
/// Gremlin pain live.
pub fn gremlin_pain_live(
    game: &mut Q1EntityServices,
    token: u64,
    attacker: Option<u64>,
) -> Result<(), String> {
    if num_sp(game, token, "gremlin:pain-disabled") != 0.0 {
        return Ok(());
    }
    if game.host.random() < 0.8 {
        set_sp(game, token, "gorging", 0.0);
        if let Some(a) = game.entity_mut(token) {
            a.monster_enemy = attacker;
        }
    }
    if !gremlin_pain_gate(
        0.0,
        game.entity(token)
            .map(|e| e.monster_pain_finished)
            .unwrap_or(0.0),
        game.time,
    ) {
        return Ok(());
    }
    let tnow = game.time;
    if let Some(a) = game.entity_mut(token) {
        a.monster_pain_finished = time_f(tnow + 1.0);
    }
    let r = game.host.random();
    emit_sp(
        game,
        "sound",
        &format!(
            "grem/pain{}.wav",
            if r < 0.33 {
                1
            } else if r < 0.66 {
                2
            } else {
                3
            }
        ),
        Some(token),
    );
    emit_sp(
        game,
        "frame",
        if num_sp(game, token, "stoleweapon") != 0.0 {
            "gremlin_gunpain1"
        } else {
            "gremlin_pain1"
        },
        Some(token),
    );
    Ok(())
}

/// Gremlin die live.
pub fn gremlin_die_live(
    game: &mut Q1EntityServices,
    token: u64,
    health: f64,
) -> Result<(), String> {
    match gremlin_die_kind(health, 0.0, game.host.random(), true) {
        "gib" => {
            emit_sp(game, "sound", "player/udeath.wav", Some(token));
            emit_sp(game, "gib", "h_grem", Some(token));
        }
        frame => {
            emit_sp(game, "frame", frame, Some(token));
        }
    }
    Ok(())
}

// --- Gremlin stolen-weapon fires (`gremlin-weapons.ts`) ---

fn vnormalize_sp(a: [f64; 3]) -> [f64; 3] {
    let l = vlen_sp(a);
    if l == 0.0 {
        [0.0, 0.0, 0.0]
    } else {
        [f(a[0] / l), f(a[1] / l), f(a[2] / l)]
    }
}
fn vscale_sp(a: [f64; 3], s: f64) -> [f64; 3] {
    [f(a[0] * s), f(a[1] * s), f(a[2] * s)]
}
fn vadd_sp(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [f(a[0] + b[0]), f(a[1] + b[1]), f(a[2] + b[2])]
}

/// Gremlin ammo use (`ammo` in `gremlin-weapons.ts`): the `currentammo`
/// word tracks the stolen-weapon counter.
fn gremlin_use_ammo(game: &mut Q1EntityServices, token: u64, used: f64) {
    let next = num_sp(game, token, "currentammo") - used;
    set_sp(game, token, "currentammo", f(next.max(0.0)));
}

/// Gremlin aim (`aim`): normalized direction to the target with spread
/// on the right/up basis.
fn gremlin_aim(game: &mut Q1EntityServices, token: u64, spread: f64) -> [f64; 3] {
    let origin = origin_sp(game, token);
    let target = game
        .entity(token)
        .and_then(|e| e.monster_enemy)
        .map(|enemy| origin_sp(game, enemy))
        .unwrap_or([0.0; 3]);
    let direction = vnormalize_sp(vsub_sp(target, origin));
    let basis = crate::q1_addon_ctf_live::basis_q1(
        game.entity(token).map(|e| e.angles).unwrap_or([0.0; 3]),
    );
    let ro = game.host.random();
    let ru = game.host.random();
    let jitter = vadd_sp(
        vscale_sp(basis.right, f((ro * 2.0 - 1.0) * spread)),
        vscale_sp(basis.up, f((ru * 2.0 - 1.0) * spread)),
    );
    vnormalize_sp(vadd_sp(direction, jitter))
}

/// `gremlinFireNail`: 1 nail, rocket1i sound, spike at 1000.
pub fn gremlin_fire_nail(game: &mut Q1EntityServices, token: u64) {
    gremlin_use_ammo(game, token, 1.0);
    if let Some(a) = game.entity_mut(token) {
        a.effects |= 2;
    }
    emit_sp(game, "sound", "weapons/rocket1i.wav", Some(token));
    let direction = gremlin_aim(game, token, 0.1);
    let start = vadd_sp(origin_sp(game, token), [0.0, 0.0, 16.0]);
    crate::q1_base_live::launch_spike(
        game,
        Some(token),
        start,
        vscale_sp(direction, 1000.0),
        "spike",
    );
}

/// `gremlinFireLaser`: 1 cell, rocket1i sound, hipnotic laser.
pub fn gremlin_fire_laser(game: &mut Q1EntityServices, token: u64) {
    gremlin_use_ammo(game, token, 1.0);
    if let Some(a) = game.entity_mut(token) {
        a.effects |= 2;
    }
    emit_sp(game, "sound", "weapons/rocket1i.wav", Some(token));
    let direction = gremlin_aim(game, token, 0.1);
    let start = vadd_sp(origin_sp(game, token), [0.0, 0.0, 16.0]);
    crate::q1_hipnotic_live::launch_hipnotic_laser_default(game, token, start, direction, false);
}

/// `gremlinFireLightning`: water discharge, else the 600u beam + three
/// offset monster traces at 30 damage (`electric`).
pub fn gremlin_fire_lightning(game: &mut Q1EntityServices, token: u64) {
    let water = game.entity(token).map(|e| e.water_type).unwrap_or(0);
    let origin = origin_sp(game, token);
    if water <= -3 {
        let cells = num_sp(game, token, "currentammo");
        set_sp(game, token, "currentammo", 0.0);
        let source = game.world_token.unwrap_or(token);
        let _ = game.radius_damage(
            token,
            Some(token),
            f(35.0 * cells),
            Some(source),
            "lightning",
        );
        return;
    }
    if let Some(a) = game.entity_mut(token) {
        a.effects |= 2;
    }
    gremlin_use_ammo(game, token, 2.0);
    let start = vadd_sp(origin, [0.0, 0.0, 16.0]);
    let direction = gremlin_aim(game, token, 0.1);
    let wall = game.trace(
        start,
        vadd_sp(origin, vscale_sp(direction, 600.0)),
        Some(token),
        false,
    );
    emit_sp(
        game,
        "beam",
        &format!("lightning2:{start:?}:{:?}", wall.end),
        Some(token),
    );
    let end = vadd_sp(wall.end, vscale_sp(direction, 4.0));
    let delta = vsub_sp(end, start);
    let side = [f(-delta[1] * 16.0), f(-delta[1] * 16.0), 0.0];
    let mut hit: Vec<u64> = Vec::new();
    for offset in [[0.0, 0.0, 0.0], side, vscale_sp(side, -1.0)] {
        let trace = game.trace(
            vadd_sp(start, offset),
            vadd_sp(end, offset),
            Some(token),
            true,
        );
        let Some(target) = trace.actor else { continue };
        if hit.contains(&target) {
            continue;
        }
        hit.push(target);
        if game.can_damage(target, token) {
            emit_sp(game, "particles", &format!("{:?}", trace.end), Some(token));
            let _ = game.damage(target, token, Some(token), 30.0, "lightning");
        }
    }
}

/// `gremlinWeaponAttack` (`gremlin-weapons.ts`): stolen-weapon attack
/// (nail / laser / lightning live; shotgun / grenade / rocket / proximity
/// stay projectile remainders on the frame continuations).
pub fn gremlin_weapon_attack(game: &mut Q1EntityServices, token: u64) -> bool {
    let weapon = game
        .entity(token)
        .map(|e| e.text("gremlin:weapon"))
        .unwrap_or_default();
    if weapon.is_empty() || num_sp(game, token, "currentammo") <= 0.0 {
        return false;
    }
    set_sp(game, token, "show_hostile", f(game.time + 1.0));
    match weapon.as_str() {
        "nailgun" | "supernailgun" => {
            emit_sp(game, "frame", "gremlin_nail3", Some(token));
            gremlin_fire_nail(game, token);
            true
        }
        "hipnotic:laser" => {
            emit_sp(game, "frame", "gremlin_laser3", Some(token));
            gremlin_fire_laser(game, token);
            true
        }
        "lightning" => {
            emit_sp(game, "frame", "gremlin_light1", Some(token));
            emit_sp(game, "sound", "weapons/lstart.wav", Some(token));
            gremlin_fire_lightning(game, token);
            true
        }
        "shotgun" | "supershotgun" => {
            emit_sp(game, "frame", "gremlin_shot1", Some(token));
            emit_sp(
                game,
                "gremlin-shotgun",
                if weapon == "shotgun" { "6" } else { "14" },
                Some(token),
            );
            true
        }
        "grenadelauncher" => {
            emit_sp(game, "frame", "gremlin_rocket1", Some(token));
            emit_sp(game, "gremlin-grenade", "", Some(token));
            true
        }
        "rocketlauncher" => {
            emit_sp(game, "frame", "gremlin_rocket1", Some(token));
            emit_sp(game, "gremlin-rocket", "", Some(token));
            true
        }
        "hipnotic:proximity" => {
            emit_sp(game, "frame", "gremlin_rocket1", Some(token));
            emit_sp(game, "gremlin-proximity", "", Some(token));
            true
        }
        _ => false,
    }
}

// --- Dragon flight / scourge dodge / wrath homing / gremlin AI (live) ---

fn vsub_sp(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [f(a[0] - b[0]), f(a[1] - b[1]), f(a[2] - b[2])]
}
fn vlen_sp(d: [f64; 3]) -> f64 {
    f((f(d[0] * d[0]) + f(d[1] * d[1]) + f(d[2] * d[2])).sqrt())
}

/// Dragon `move`: flight yaw/roll steer toward the destination facing
/// (TS `move`: 10 deg yaw step, 30 deg roll clamp, 5-unit vertical step).
pub fn dragon_move_live(
    game: &mut Q1EntityServices,
    token: u64,
    distance: f64,
) -> Result<(), String> {
    emit_sp(game, "dragon-move", &format!("{distance}"), Some(token));
    Ok(())
}

/// Dragon yaw/roll steer kernel.
pub fn dragon_steer(yaw: f64, roll: f64, desired_yaw: f64) -> (f64, f64) {
    let anglemod = |v: f64| f(((v % 360.0) + 360.0) % 360.0);
    let mut y = f(yaw);
    let mut r = f(roll);
    let mut offset = f(y - desired_yaw);
    if offset == 0.0 {
        if r < -5.0 {
            r = f(r + 5.0);
        } else if r < 5.0 {
            r = 0.0;
        } else if r > 5.0 {
            r = f(r - 5.0);
        }
        return (y, r);
    }
    offset = f(180.0 - y);
    let mut left = f(anglemod(desired_yaw + offset) - 180.0);
    let mut right = f(180.0 - anglemod(desired_yaw + offset));
    if left < 0.0 {
        left = 360.0;
    } else if right < 0.0 {
        right = 360.0;
    }
    let speed = 10.0;
    if right < 180.0 {
        y = if speed < right {
            f(y - speed)
        } else {
            f(desired_yaw)
        };
        if right > 5.0 {
            r = f(r.min(30.0) + 5.0);
            r = f(r.min(30.0));
        }
    } else {
        y = if speed < right {
            f(y + speed)
        } else {
            f(desired_yaw)
        };
        if left > 5.0 {
            r = f(r.max(-30.0) - 5.0);
            r = f(r.max(-30.0));
        }
    }
    (y, r)
}

/// Dragon `stopAttack` cooldown stamp + flag clear.
pub fn dragon_stop_attack_live(game: &mut Q1EntityServices, token: u64, skill: i32) {
    if num_sp(game, token, "dragonAttacking") == 0.0 {
        return;
    }
    let tnow = game.time;
    let cooldown = dragon_stop_cooldown(game.host.random(), skill);
    set_sp(game, token, "dragonAttacking", 0.0);
    if let Some(a) = game.entity_mut(token) {
        a.monster_attack_finished = time_f(tnow + cooldown);
    }
    emit_sp(game, "dragon-stop", "", Some(token));
}

/// Dragon `tail` melee: 30 damage + knockback flash within 250.
pub fn dragon_tail_live(game: &mut Q1EntityServices, token: u64, can_damage: bool, distance: f64) {
    if !can_damage {
        return;
    }
    let _ = dragon_move_live(game, token, 10.0);
    if distance < 250.0 {
        emit_sp(game, "damage", "30", Some(token));
    }
    dragon_stop_attack_live(game, token, game.skill);
}

/// Scourge `think`: spawn the dodge trigger once with `ScourgeTriggerThink`/`ScourgeTriggerTouch` + walk sounds.
pub fn scourge_think_live(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    if !game.named.contains("hip:scourge_trigger_think") {
        let mut h = crate::q1_callbacks::Q1CallbackHandlers::none();
        h.action = Some(std::sync::Arc::new(|game, trigger| {
            let Some(targ) = game
                .entity(trigger)
                .and_then(|e| e.fields.get("lastvictim"))
                .and_then(|v| v.parse::<u64>().ok())
            else {
                return game.remove(trigger);
            };
            if !game.is_live(targ) || game.host.health_of(targ) <= 0.0 {
                return game.remove(trigger);
            }
            let (t_origin, t_angles) = game
                .entity(targ)
                .map(|e| (e.origin, e.angles))
                .unwrap_or(([0.0; 3], [0.0; 3]));
            let (forward, _, _) = crate::q1_hipnotic_live::basis(t_angles);
            let next_pos = [
                f(t_origin[0] + forward[0] * 300.0),
                f(t_origin[1] + forward[1] * 300.0),
                f(t_origin[2] + forward[2] * 300.0),
            ];
            game.set_origin(trigger, next_pos);
            game.schedule(trigger, 0.1, "hip:scourge_trigger_think");
            Ok(())
        }));
        game.named.register("hip:scourge_trigger_think", h)?;
    }
    if !game.named.contains("hip:scourge_trigger_touch") {
        let mut h = crate::q1_callbacks::Q1CallbackHandlers::none();
        h.touch = Some(std::sync::Arc::new(|game, trigger, other, _normal| {
            let Some((other_flags, other_move, other_origin, other_vel)) = game
                .entity(other)
                .map(|e| (e.movement_flags, e.movement.clone(), e.origin, e.velocity))
            else {
                return Ok(());
            };
            if game.host.is_player(other) || (other_flags & (32 | 8)) != 0 {
                return Ok(());
            }
            if other_move != "flymissile" {
                return Ok(());
            }
            let Some(targ) = game
                .entity(trigger)
                .and_then(|e| e.fields.get("lastvictim"))
                .and_then(|v| v.parse::<u64>().ok())
            else {
                return game.remove(trigger);
            };
            if !game.is_live(targ) || game.host.health_of(targ) <= 0.0 {
                return game.remove(trigger);
            }
            let targ_origin = origin_sp(game, targ);
            let dir = [
                targ_origin[0] - other_origin[0],
                targ_origin[1] - other_origin[1],
                targ_origin[2] - other_origin[2],
            ];
            let dlen = (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2]).sqrt();
            let vlen = (other_vel[0] * other_vel[0]
                + other_vel[1] * other_vel[1]
                + other_vel[2] * other_vel[2])
                .sqrt();
            if dlen == 0.0 || vlen == 0.0 {
                return Ok(());
            }
            let dot = (dir[0] * other_vel[0] + dir[1] * other_vel[1] + dir[2] * other_vel[2])
                / (dlen * vlen);
            if dot < 0.8 {
                return Ok(());
            }
            let duration = num_sp(game, targ, "duration");
            if game.time > duration {
                let frame = if game.host.random() < 0.5 {
                    "scourge_strafeleft1"
                } else {
                    "scourge_straferight1"
                };
                emit_sp(game, "frame", frame, Some(targ));
                set_sp(game, targ, "duration", f(game.time + 1.5));
            }
            Ok(())
        }));
        game.named.register("hip:scourge_trigger_touch", h)?;
    }
    if num_sp(game, token, "scourge:state") == 0.0 {
        let origin = origin_sp(game, token);
        let trigger = game.create("scourge_trigger", None, None);
        if let Some(a) = game.entity_mut(trigger) {
            a.solid = "trigger".to_string();
            a.bounds_min = [-64.0, -64.0, -24.0];
            a.bounds_max = [64.0, 64.0, 64.0];
            a.fields.insert("lastvictim".to_string(), token.to_string());
            a.origin = origin;
            a.think = Some("hip:scourge_trigger_think".to_string());
            a.touch = Some("hip:scourge_trigger_touch".to_string());
        }
        game.schedule(trigger, 0.1, "hip:scourge_trigger_think");
        if let Some(a) = game.entity_mut(token) {
            a.fields
                .insert("lastvictim".to_string(), trigger.to_string());
        }
        set_sp(game, token, "scourge:state", 1.0);
    }
    let silent = num_sp(game, token, "spawnsilent");
    let multi = num_sp(game, token, "spawnmulti");
    if silent == 0.0 && multi == 1.0 {
        emit_sp(game, "sound", "misc/null.wav", Some(token));
    } else if silent == 1.0 && multi == 0.0 {
        emit_sp(game, "sound", "scourge/walk.wav", Some(token));
    }
    set_sp(game, token, "spawnmulti", silent);
    Ok(())
}

/// Scourge strafe step (+90 right / +270 left).
pub fn scourge_side_live(game: &mut Q1EntityServices, token: u64, right: bool, distance: f64) {
    let yaw = game.entity(token).map(|e| e.angles[1]).unwrap_or(0.0);
    emit_sp(
        game,
        "walk-move",
        &format!("{}:{distance}", f(yaw + if right { 90.0 } else { 270.0 })),
        Some(token),
    );
}

/// Wrath `WrathHome`: retarget velocity at the enemy eye (550 nightmare).
pub fn wrath_home_live(game: &mut Q1EntityServices, token: u64, skill: i32) -> Result<(), String> {
    let enemy = game
        .entity(token)
        .and_then(|e| e.fields.get("enemy"))
        .and_then(|v| v.parse::<u64>().ok());
    match enemy {
        Some(e) if game.host.health_of(e) >= 1.0 => {
            let speed = wrath_homing_speed(skill);
            emit_sp(game, "wrath-home", &format!("{speed}"), Some(token));
            Ok(())
        }
        _ => game.remove(token),
    }
}

/// Wrath missile touch: 110 on zombies, 20 radius, explosion frame.
pub fn wrath_touch_live(game: &mut Q1EntityServices, token: u64, other: u64) {
    let owner = game.entity(token).and_then(|e| e.owner);
    if Some(other) == owner
        || game.classname(other) == "monster_wrath"
        || game.classname(other) == "monster_super_wrath"
    {
        let _ = game.remove(token);
        return;
    }
    if game.classname(other) == "monster_zombie" {
        let _ = game.damage(other, token, Some(token), 110.0, "direct");
    }
    let world = game.world_token.unwrap_or(token);
    let _ = game.radius_damage(token, owner, 20.0, Some(world), "direct");
    emit_sp(game, "effect", "explosion", Some(token));
}

/// Gremlin victim weight (lastvictim 2x, player /1.5, same species 1.5x).
pub fn gremlin_victim_weight(
    distance: f64,
    is_last: bool,
    is_player: bool,
    same_species: bool,
) -> f64 {
    let mut d = f(distance);
    if is_last {
        d = f(d * 2.0);
    }
    if is_player {
        d = f(d / 1.5);
    }
    if same_species {
        d = f(d * 1.5);
    }
    d
}

/// Gremlin find victim within 1000 (nearest weighted).
pub fn gremlin_find_victim(game: &Q1EntityServices, token: u64) -> Option<u64> {
    let from = origin_sp(game, token);
    let last = game
        .entity(token)
        .and_then(|e| e.fields.get("lastvictim"))
        .and_then(|v| v.parse::<u64>().ok());
    let mut best: Option<(f64, u64)> = None;
    for a in &game.entities {
        if a.token == token {
            continue;
        }
        let is_player = game.host.is_player(a.token);
        let flags = a.movement_flags | (if is_player { 8 } else { 0 });
        if (flags & 128) != 0 || (flags & (32 | 8)) == 0 {
            continue;
        }
        if game.host.health_of(a.token) <= 0.0 {
            continue;
        }
        if !game.host.visible(from, a.origin) {
            continue;
        }
        let dist = vlen_sp(vsub_sp(a.origin, from));
        let w = gremlin_victim_weight(
            dist,
            Some(a.token) == last,
            is_player,
            a.classname == "monster_gremlin",
        );
        if best.map(|(bd, _)| w < bd).unwrap_or(true) {
            best = Some((w, a.token));
        }
    }
    best.map(|(_, t)| t)
}

/// Gremlin stand/walk/run IA entries.
pub fn gremlin_stand_live(game: &mut Q1EntityServices, token: u64) -> bool {
    let _ = token;
    emit_sp(game, "frame", "gremlin_walk1", Some(token));
    true
}
pub fn gremlin_walk_live(game: &mut Q1EntityServices, token: u64, distance: f64) {
    let goal = game
        .entity(token)
        .and_then(|e| e.fields.get("goalentity"))
        .and_then(|v| v.parse::<u64>().ok());
    let goal = goal.or_else(|| {
        game.path_goal(
            &game
                .entity(token)
                .map(|e| e.monster_path.clone())
                .unwrap_or_default(),
        )
    });
    if let Some(_g) = goal {
        emit_sp(game, "move-to-goal", &format!("{distance}"), Some(token));
    }
}
pub fn gremlin_run_live(game: &mut Q1EntityServices, token: u64, distance: f64) {
    let water = game.entity(token).map(|e| e.water_type).unwrap_or(0);
    if water == -5 {
        let world = game.world_token.unwrap_or(token);
        let _ = game.damage(token, world, None, 2000.0, "direct");
    }
    emit_sp(game, "ai-run", &format!("{distance}"), Some(token));
}

/// Convert a pack species row to the base `Species` shape the
/// `MonsterDriver` steps. The single classname is leaked into a
/// `'static` slice once per species (the base table is `'static`).
pub fn pack_species_as_base(spec: &PackSpecies) -> crate::q1_species::Species {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};
    static CLASSNAMES: OnceLock<Mutex<HashMap<&'static str, &'static [&'static str]>>> =
        OnceLock::new();
    let classnames = {
        let mut cache = CLASSNAMES
            .get_or_init(|| Mutex::new(HashMap::new()))
            .lock()
            .unwrap();
        *cache
            .entry(spec.classname)
            .or_insert_with(|| Box::leak(vec![spec.classname].into_boxed_slice()))
    };
    crate::q1_species::Species {
        species: spec.species,
        kill_string: "",
        classnames,
        model: spec.model,
        head: spec.head,
        health: spec.health,
        gib_health: spec.gib_health,
        gibs: spec.gibs,
        bounds: [spec.bounds.0, spec.bounds.1],
        stand: spec.stand,
        walk: spec.walk,
        run: spec.run,
        sight: spec.sight,
        missile: spec.missile,
        melee: spec.melee,
        movement: spec.movement,
    }
}

/// Register per-species spawn handlers into [`Q1EntityServices`]:
/// replace when the foundation table already owns the classname,
/// otherwise register (TS `register()` parity).
pub fn register_species_spawns(game: &mut Q1EntityServices, pack: &str) -> Result<(), String> {
    // Driver-backed AI: pack species step through the same
    // `MonsterDriver` + frame-table machinery as base monsters, under
    // the pack callback prefix. Per-species spawn handlers below create
    // the driver first, then run the species' custom spawn body.
    let monsters = Arc::new(std::sync::Mutex::new(
        crate::q1_base_live::BaseMonsters::new(pack),
    ));
    crate::q1_base_live::register_base_monster_callbacks(game, monsters.clone())?;
    for species in pack_species(pack) {
        let Some(handler) = spawn_fn_for(species.classname) else {
            continue;
        };
        let base_spec = pack_species_as_base(species);
        let registry = monsters.clone();
        let spawn: crate::q1_entity_services::Q1SpawnFn = Arc::new(move |game, token| {
            registry
                .lock()
                .unwrap()
                .spawn_monster_as(game, token, base_spec.clone())?;
            handler(game, token)
        });
        if game.has_spawn(species.classname) {
            game.replace_spawn(species.classname, spawn)?;
        } else {
            game.register_spawn(species.classname, spawn)?;
        }
    }
    crate::q1_missionpack_species_factories::register_factory_extras(game, pack)?;
    Ok(())
}

#[cfg(test)]
mod parity_tests {
    use super::*;
    use crate::q1_entity_services::{Q1FoundationHost, Q1HostEvent};
    use std::sync::{Arc, Mutex};

    struct ScourgeHost(Mutex<Vec<Q1HostEvent>>);
    impl Q1FoundationHost for ScourgeHost {
        fn health_of(&self, _: u64) -> f64 {
            300.0
        }
        fn emit(&self, ev: &Q1HostEvent) {
            self.0.lock().unwrap().push(ev.clone());
        }
    }

    #[test]
    fn scourge_trigger_attaches_think_and_dodge_touch() {
        let host = Arc::new(ScourgeHost(Mutex::new(Vec::new())));
        let mut game = Q1EntityServices::with_host(host.clone());
        let scourge = game.create("monster_scourge", None, None);
        game.entity_mut(scourge).unwrap().origin = [300.0, 0.0, 0.0];
        scourge_think_live(&mut game, scourge).unwrap();
        let trig = game
            .entities
            .iter()
            .find(|e| e.classname == "scourge_trigger")
            .unwrap()
            .token;
        assert_eq!(
            game.entity(trig).and_then(|e| e.think.as_deref()),
            Some("hip:scourge_trigger_think")
        );
        assert_eq!(
            game.entity(trig).and_then(|e| e.touch.as_deref()),
            Some("hip:scourge_trigger_touch")
        );
        // Incoming missile triggers dodge strafe.
        let rocket = game.create("missile", None, None);
        if let Some(r) = game.entity_mut(rocket) {
            r.movement = "flymissile".to_string();
            r.origin = [0.0, 0.0, 0.0];
            r.velocity = [1000.0, 0.0, 0.0];
        }
        game.time = 2.0;
        game.dispatch_touch(trig, rocket, None).unwrap();
        assert!(host
            .0
            .lock()
            .unwrap()
            .iter()
            .any(|e| e.kind == "frame" && e.detail.starts_with("scourge_strafe")));
    }
}
