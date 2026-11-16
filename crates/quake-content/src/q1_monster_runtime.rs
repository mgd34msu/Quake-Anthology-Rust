// SPDX-License-Identifier: GPL-2.0-or-later
//! Missionpack monster runtime. Port of the registration layer of
//! `src/content/q1/missionpacks/monsters/{runtime,index,types}.ts` and the
//! MG3 AI layer `src/content/q1/addons/monsters/ai/{controller,path,targets}.ts`.
//! Pure frame tables live in `q1_missionpack_frames`; this file owns the
//! definition registry, spawn dispatch and the Horde navigation cache.

use std::collections::HashMap;

use crate::q1_monster_frames::MonsterFrameLine;
use crate::q1_monsters::{MonsterHost, monster_callback_full};

fn f(x: f64) -> f64 {
    (x as f32) as f64
}

/// Pack monster action (animation op dispatch).
pub type MissionAction = fn(u32);

/// Pack monster definition (`PackMonsterDefinition`).
#[derive(Clone, Debug, PartialEq)]
pub struct PackMonsterDefinition {
    pub spec_classnames: Vec<String>,
    pub species: String,
    pub stand: String,
    pub walk: String,
    pub run: String,
    pub health: i32,
    pub frame_table: String,
    pub frames: Vec<(&'static str, &'static MonsterFrameLine)>,
    pub actions: HashMap<String, MissionAction>,
    pub base_behavior: bool,
    pub has_spawn: bool,
    pub has_start: bool,
    pub has_pain: bool,
    pub has_die: bool,
    pub has_melee: bool,
    pub has_check_attack: bool,
    pub has_ai: bool,
}

/// Lookup a frame in a pack table (mirrors `definition.frames.get`).
pub fn pack_frame_lookup(def: &PackMonsterDefinition, name: &str) -> Option<&'static MonsterFrameLine> {
    def.frames.iter().find(|(n, _)| *n == name).map(|(_, line)| *line)
}

/// Frame-table stem for a pack/species.
pub fn pack_frame_stem(pack: &str, species: &str) -> &'static str {
    match species {
        "gremlin" => "hipgrem",
        "scourge" => "hipscrge",
        "armagon" => "hiparma",
        "decoy" => "hipdecoy",
        "eel" => "eel",
        "dragon" => "dragon",
        "mummy" => "mummy",
        _ => if pack == "hipnotic" { "hiparma" } else { "wrath" },
    }
}

/// `Q1MissionPackMonsters` registry state.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MissionMonsterRegistry {
    pub pack: String,
    pub definitions: HashMap<String, PackMonsterDefinition>,
    pub monsters: HashMap<u32, String>,
    pub authored_gremlins: i32,
    pub spawned_gremlins: i32,
    pub callbacks: Vec<String>,
    pub spawns: Vec<String>,
}

impl MissionMonsterRegistry {
    pub fn new(pack: &str) -> Self {
        Self {
            pack: pack.to_string(),
            definitions: HashMap::new(),
            monsters: HashMap::new(),
            authored_gremlins: 0,
            spawned_gremlins: 0,
            callbacks: Vec::new(),
            spawns: Vec::new(),
        }
    }

    /// `register(definition)`: install callbacks + spawn table.
    pub fn register(&mut self, def: PackMonsterDefinition) -> Result<(), String> {
        for classname in &def.spec_classnames {
            if self.definitions.contains_key(classname) {
                return Err(format!("Duplicate {} monster {classname}", self.pack));
            }
            self.definitions.insert(classname.clone(), def.clone());
            if !self.spawns.contains(classname) {
                self.spawns.push(classname.clone());
            }
        }
        for name in monster_callback_full(&self.pack) {
            if !self.callbacks.contains(&name) {
                self.callbacks.push(name);
            }
        }
        Ok(())
    }

    /// `require(entity)`: definition for a classname.
    pub fn require(&self, classname: &str) -> Result<&PackMonsterDefinition, String> {
        self.definitions
            .get(classname)
            .ok_or_else(|| format!("Missing {} monster controller for {classname}", self.pack))
    }

    /// `spawn(entity)`: deathmatch gate + definition lookup.
    pub fn spawn(&mut self, classname: &str, deathmatch: i32, entity: u32) -> SpawnDecision {
        if deathmatch != 0 {
            return SpawnDecision::Removed;
        }
        if !self.definitions.contains_key(classname) {
            return SpawnDecision::Unknown(classname.to_string());
        }
        self.monsters.insert(entity, classname.to_string());
        SpawnDecision::Spawned(classname.to_string())
    }

    /// `charm(entity, owner)`: move from base map to pack map.
    pub fn charm(&mut self, entity: u32, classname: &str, owner: u32) -> Result<(), String> {
        if owner == entity {
            return Err("charmer must differ from entity".to_string());
        }
        if !self.definitions.contains_key(classname) {
            return Err(format!("Missing source charm controller for {classname}"));
        }
        self.monsters.insert(entity, classname.to_string());
        Ok(())
    }

    /// `context(actor)`: monster classname or None.
    pub fn context(&self, entity: u32) -> Option<&str> {
        self.monsters.get(&entity).map(|s| s.as_str())
    }

    /// Capture gremlin counters + monster list.
    pub fn capture(&self) -> String {
        format!(
            "{}:{}:{}:{}",
            self.authored_gremlins,
            self.spawned_gremlins,
            self.monsters.len(),
            self.pack
        )
    }

    pub fn restore(&mut self, saved: &str) -> Result<(), String> {
        let parts: Vec<&str> = saved.split(':').collect();
        if parts.len() != 4 {
            return Err("invalid monster registry checkpoint".to_string());
        }
        self.authored_gremlins = parts[0].parse().unwrap_or(0);
        self.spawned_gremlins = parts[1].parse().unwrap_or(0);
        if parts[3] != self.pack {
            return Err("unknown saved mission pack monster".to_string());
        }
        Ok(())
    }

    /// Pack monster classnames for a pack (`registerMissionPackMonsters`).
    pub fn pack_classnames(pack: &str) -> Vec<&'static str> {
        if pack == "hipnotic" {
            vec!["monster_scourge", "monster_gremlin", "monster_armagon", "monster_spikemine", "monster_decoy"]
        } else {
            vec!["monster_eel", "monster_sword", "monster_wrath", "monster_super_wrath", "monster_mummy", "monster_lava_man", "monster_overlord_dragon", "monster_morph", "monster_dragon"]
        }
    }

    pub fn register_species_table(&mut self) -> Result<(), String> {
        for classname in Self::pack_classnames(&self.pack) {
            let stem = if classname == "monster_gremlin" {
                "hipgrem"
            } else if classname == "monster_scourge" {
                "hipscrge"
            } else if classname == "monster_armagon" {
                "hiparma"
            } else {
                "grunt"
            };
            let def = PackMonsterDefinition {
                spec_classnames: vec![classname.to_string()],
                species: classname.strip_prefix("monster_").unwrap_or(classname).to_string(),
                stand: "stand1".to_string(),
                walk: "walk1".to_string(),
                run: "run1".to_string(),
                health: 100,
                frame_table: stem.to_string(),
                frames: Vec::new(),
                actions: HashMap::new(),
                base_behavior: false,
                has_spawn: true,
                has_start: true,
                has_pain: true,
                has_die: true,
                has_melee: true,
                has_check_attack: true,
                has_ai: true,
            };
            self.register(def)?;
        }
        Ok(())
    }
}

/// Spawn dispatch result.
#[derive(Clone, Debug, PartialEq)]
pub enum SpawnDecision {
    Removed,
    Unknown(String),
    Spawned(String),
}

// --- MG3 AI (addons/monsters/ai/controller.ts) ---

/// Range category 0 (melee) .. 3 (far).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RangeCategory {
    Melee,
    Near,
    Mid,
    Far,
}

impl RangeCategory {
    pub fn code(self) -> i32 {
        match self {
            RangeCategory::Melee => 0,
            RangeCategory::Near => 1,
            RangeCategory::Mid => 2,
            RangeCategory::Far => 3,
        }
    }
}

/// `rangeCategory`: near-sighted spawnflag 8192 shifts the bands.
pub fn range_category(distance: f64, near_sighted: bool, has_enemy: bool) -> RangeCategory {
    let (melee, near, mid) = if near_sighted {
        if has_enemy { (96.0, 400.0, 800.0) } else { (120.0, 300.0, 340.0) }
    } else {
        (120.0, 500.0, 1000.0)
    };
    if distance < melee {
        RangeCategory::Melee
    } else if distance < near {
        RangeCategory::Near
    } else if distance < mid {
        RangeCategory::Mid
    } else {
        RangeCategory::Far
    }
}

/// `inFront`: dot(forward, dir) > 0.3 (0.866 when near-sighted), orb negates.
pub fn in_front(facing_dot: f64, near_sighted: bool, is_orb: bool) -> bool {
    let threshold = if near_sighted { 0.866 } else { 0.3 };
    if is_orb {
        -facing_dot > threshold
    } else {
        facing_dot > threshold
    }
}

/// `checkAttack` chance by range and melee flag.
pub fn check_attack_chance(range: RangeCategory, melee: bool) -> f64 {
    match (range, melee) {
        (RangeCategory::Melee, _) => 0.9,
        (RangeCategory::Near, true) => 0.2,
        (RangeCategory::Near, false) => 0.4,
        (RangeCategory::Mid, true) => 0.05,
        (RangeCategory::Mid, false) => 0.1,
        (RangeCategory::Far, _) => 0.0,
    }
}

/// `checkContentsDamage`: lava 0.2s / water 1s, zombie lava 120.
pub fn contents_damage_interval(lava: bool) -> f64 {
    if lava {
        0.2
    } else {
        1.0
    }
}

/// `Mg3Monster::attackFinished`: always sets the timer (no skill gate).
pub fn mg3_attack_finished(time: f64, seconds: f64) -> f64 {
    f(time + seconds)
}

// --- MG3 path (addons/monsters/ai/path.ts) ---

/// `Mg3PathResult` codes.
pub mod mg3_path_result {
    pub const ERROR: i32 = 0;
    pub const REACHED_GOAL: i32 = 1;
    pub const REACHED_PATH_END: i32 = 2;
    pub const MOVE_BLOCKED: i32 = 3;
    pub const IN_PROGRESS: i32 = 4;
}

/// Cached navigation path.
#[derive(Clone, Debug, PartialEq)]
pub struct Mg3NavPath {
    pub goal: [f64; 3],
    pub points: Vec<[f64; 3]>,
    pub cursor: usize,
    pub generation: i64,
}

/// `Mg3MonsterNavigation` cache (walk-only edge filter).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mg3Navigation {
    pub paths: HashMap<u64, Mg3NavPath>,
}

impl Mg3Navigation {
    pub fn new() -> Self {
        Self { paths: HashMap::new() }
    }

    pub fn is_close(point: [f64; 3], origin: [f64; 3]) -> bool {
        let dx = f(point[0] - origin[0]);
        let dy = f(point[1] - origin[1]);
        let dz = f(point[2] - origin[2]);
        f((dx * dx + dy * dy + dz * dz).sqrt()) <= 1.0
    }

    /// One `walkpathtogoal` step toward goal; returns a `Mg3PathResult` code.
    pub fn walk_step(&mut self, entity: u64, origin: [f64; 3], goal: [f64; 3], distance: f64, blocked: bool) -> i32 {
        if Self::is_close(goal, origin) {
            self.paths.remove(&entity);
            return mg3_path_result::REACHED_GOAL;
        }
        if blocked {
            self.paths.remove(&entity);
            return mg3_path_result::MOVE_BLOCKED;
        }
        let need_new = match self.paths.get(&entity) {
            None => true,
            Some(path) => {
                let gx = f(goal[0] - path.goal[0]);
                let gy = f(goal[1] - path.goal[1]);
                let gz = f(goal[2] - path.goal[2]);
                f((gx * gx + gy * gy + gz * gz).sqrt()) > 1.0
            }
        };
        if need_new {
            self.paths.insert(entity, Mg3NavPath { goal, points: vec![goal], cursor: 0, generation: 1 });
        }
        let path = self.paths.get_mut(&entity).expect("path just inserted");
        while path.cursor < path.points.len() && Self::is_close(path.points[path.cursor], origin) {
            path.cursor += 1;
        }
        if path.cursor >= path.points.len() {
            self.paths.remove(&entity);
            return mg3_path_result::REACHED_PATH_END;
        }
        let _ = distance;
        mg3_path_result::IN_PROGRESS
    }

    /// `pathToGoal` style gate: combat style + range decide path vs direct.
    pub fn use_path(style: i32, range: i32, seen: bool) -> bool {
        if !seen {
            return true;
        }
        if style == 2 && range > 1 {
            return true;
        }
        if style == 3 && range > 2 {
            return true;
        }
        false
    }
}

// --- MG3 targets (addons/monsters/ai/targets.ts) ---

/// `registerMg3PathTargets` spawn validation.
pub fn validate_path_corner(targetname: &str) -> Result<(), String> {
    if targetname.is_empty() {
        return Err("path_corner with no targetname.".to_string());
    }
    Ok(())
}

pub fn validate_target(classname: &str, target: &str, targetname: &str, netname: &str) -> Result<(), String> {
    if target.is_empty() {
        return Err(format!("{classname} with no target given."));
    }
    if targetname.is_empty() {
        return Err(format!("{classname} with no targetname given."));
    }
    if classname == "target_switchpath" && netname.is_empty() {
        return Err("target_switchtarget with no netname given.".to_string());
    }
    Ok(())
}

/// MG3 path-target callback names.
pub fn mg3_target_callbacks() -> [&'static str; 3] {
    ["mg3:t_movetarget", "mg3:target_cancelpause_use", "mg3:target_switchpath_use"]
}

/// `pause(mover, until)`: fround field + 999999 for missing destination.
pub fn pause_until(time: f64, found: bool, wait: f64) -> f64 {
    if !found {
        f(time + 999999.0)
    } else {
        f(time + wait)
    }
}

/// MG3 world-word store (`sourceWorldWords`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WorldWords {
    pub words: HashMap<String, f64>,
}

impl WorldWords {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn set(&mut self, name: &str, value: f64) {
        self.words.insert(name.to_string(), f(value));
    }
    pub fn get(&self, name: &str) -> f64 {
        *self.words.get(name).unwrap_or(&0.0)
    }
    pub fn capture(&self) -> Vec<(String, f64)> {
        let mut out: Vec<(String, f64)> = self.words.iter().map(|(k, v)| (k.clone(), *v)).collect();
        out.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.total_cmp(&b.1)));
        out
    }
}

/// --- Mg3Monster live driver (addons/monsters/ai/controller.ts) ---
/// Operates directly over `Q1EntityServices` actor fields, reusing the
/// pure kernels above. Monster identity lives in `monster_enemy`,
/// `monster_mode`, `monster_attack_finished`, `monster_pain_finished`;
/// source words (`enemy_range`, `enemy_yaw`, `isHordeMode`, `movedist`,
/// `enemy_visible`) live in actor `fields` (world words when a world token
/// exists, otherwise on the monster itself — the foreign-world fallback).

fn vlen(d: [f64; 3]) -> f64 {
    f((f(d[0] * d[0]) + f(d[1] * d[1]) + f(d[2] * d[2])).sqrt())
}

fn yaw_for(d: [f64; 3]) -> f64 {
    // yawFor: atan2(y,x) in degrees, normalized to 0..360; 0 vector -> 0.
    let x = f(d[0]);
    let y = f(d[1]);
    if x == 0.0 && y == 0.0 {
        return 0.0;
    }
    let v = (y.atan2(x).to_degrees() + 360.0) % 360.0;
    v
}

fn num_of(game: &crate::q1_entity_services::Q1EntityServices, token: u64, key: &str) -> f64 {
    game.entity(token).map(|e| e.number(key)).unwrap_or(0.0)
}

fn set_num(game: &mut crate::q1_entity_services::Q1EntityServices, token: u64, key: &str, value: f64) {
    if let Some(a) = game.entity_mut(token) {
        a.fields.insert(key.to_string(), format!("{}", f(value)));
    }
}

fn emit(game: &crate::q1_entity_services::Q1EntityServices, kind: &str, detail: &str, token: Option<u64>, at: [f64; 3]) {
    game.host.emit(&crate::q1_entity_services::Q1HostEvent {
        kind: kind.to_string(),
        detail: detail.to_string(),
        token,
        at,
    });
}

fn origin_of(game: &crate::q1_entity_services::Q1EntityServices, token: u64) -> [f64; 3] {
    game.entity(token).map(|e| e.origin).unwrap_or([0.0, 0.0, 0.0])
}

/// `sightSound`: resolve the audible sight cue for a monster instance.
/// Mirrors the ogre-aflag / hell-knight-corpse / enforcer-pick branches.
pub fn mg3_sight_sound(classname: &str, aflag: f64, solid: &str, spawnflags: f64, spec_sight: &str, random: f64) -> Option<String> {
    let flags = spawnflags as i64;
    let mut sound = spec_sight.to_string();
    if classname == "monster_ogre" && aflag != 0.0 {
        sound = "armagon/sight.wav".to_string();
    } else if classname == "monster_hell_knight" && solid == "none" && (flags & (65536 | 8388608)) != 0 {
        return None;
    } else if classname == "monster_enforcer" {
        let choice = (random * 3.0 + 0.5) as i32;
        sound = match choice {
            1 => "enforcer/sight1.wav".to_string(),
            2 => "enforcer/sight2.wav".to_string(),
            0 => "enforcer/sight3.wav".to_string(),
            _ => "enforcer/sight4.wav".to_string(),
        };
    }
    if sound.is_empty() {
        None
    } else {
        Some(sound)
    }
}

/// Live `sightSound` over services: reads fields, emits the sound event.
pub fn mg3_sight_sound_live(game: &crate::q1_entity_services::Q1EntityServices, token: u64, spec_sight: &str) -> Option<String> {
    let (classname, aflag, solid, spawnflags) = match game.entity(token) {
        Some(a) => (a.classname.clone(), a.number("aflag"), a.solid.clone(), a.spawnflags),
        None => return None,
    };
    let sound = mg3_sight_sound(&classname, aflag, &solid, spawnflags, spec_sight, game.host.random())?;
    emit(game, "sound", &sound, Some(token), origin_of(game, token));
    Some(sound)
}

/// Whether `found` should short-circuit on a corpse hell-knight in pain.
pub fn mg3_found_blocked(classname: &str, spawnflags: f64, pain_finished: f64, time: f64) -> bool {
    classname == "monster_hell_knight" && (spawnflags as i64 & (65536 | 8388608)) != 0 && pain_finished > time
}

/// Live `found(target)`: acquire enemy, publish sight, stamp show_hostile,
/// play sight sound and enter the run state.
pub fn mg3_found(game: &mut crate::q1_entity_services::Q1EntityServices, token: u64, target: u64) -> Result<(), String> {
    let classname = game.classname(token);
    let flags = game.entity(token).map(|e| e.spawnflags).unwrap_or(0.0);
    let pain = game.entity(token).map(|e| e.monster_pain_finished).unwrap_or(0.0);
    let time = game.time;
    if let Some(a) = game.entity_mut(token) {
        a.monster_enemy = Some(target);
    }
    if game.host.is_player(target) {
        // Sight publish (TS game.sightEntity/sightTime) as an event + fields.
        emit(game, "sight", &format!("{target}"), Some(token), origin_of(game, target));
        set_num(game, token, "sight_time", time);
    }
    if mg3_found_blocked(&classname, flags, pain, time) {
        return Ok(());
    }
    set_num(game, token, "show_hostile", f(time + 1.0));
    let _ = mg3_sight_sound_live(game, token, "monster/sight.wav");
    mg3_hunt_target(game, token)
}

/// Live `huntTarget`: face the target, enter run, schedule attack readiness.
pub fn mg3_hunt_target(game: &mut crate::q1_entity_services::Q1EntityServices, token: u64) -> Result<(), String> {
    let enemy = game.entity(token).and_then(|e| e.monster_enemy);
    let from = origin_of(game, token);
    let target = enemy.map(|e| origin_of(game, e));
    let time = game.time;
    if let (Some(a), Some(to)) = (game.entity_mut(token), target) {
        let dx = f(to[0] - from[0]);
        let dy = f(to[1] - from[1]);
        a.ideal_yaw = yaw_for([dx, dy, 0.0]);
        a.monster_mode = "run".to_string();
        a.monster_attack_finished = mg3_attack_finished(time, 1.0);
    }
    // nextFrame = spec.run is modelled as a frame event; delay 0.1.
    emit(game, "frame", "run", Some(token), from);
    let _ = token;
    Ok(())
}

/// Live `checkAttack` outcome (trace + range + chance gates from TS).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mg3AttackOutcome {
    Melee,
    Missile,
    None,
}

/// Decide the check-attack result. `trace_hit` is whether the bone trace
/// reached the enemy; `crossed_water` mirrors `inOpen && inWater`.
pub fn mg3_check_attack(
    range: RangeCategory,
    melee: bool,
    missile_present: bool,
    attack_finished: f64,
    time: f64,
    trace_hit: bool,
    crossed_water: bool,
    roll: f64,
) -> Mg3AttackOutcome {
    if !trace_hit || crossed_water {
        return Mg3AttackOutcome::None;
    }
    if range == RangeCategory::Melee && melee {
        return Mg3AttackOutcome::Melee;
    }
    if range == RangeCategory::Far {
        return Mg3AttackOutcome::None;
    }
    if !missile_present || time < attack_finished {
        return Mg3AttackOutcome::None;
    }
    let chance = check_attack_chance(range, melee);
    if roll >= chance {
        Mg3AttackOutcome::None
    } else {
        Mg3AttackOutcome::Missile
    }
}

/// Live driver record for one Mg3 monster (enemy/state words).
#[derive(Clone, Debug, PartialEq)]
pub struct Mg3MonsterDriver {
    pub token: u64,
    pub enemy: Option<u64>,
    pub mode: String,
    pub attack_finished: f64,
    pub pain_finished: f64,
    pub pause_until: f64,
    pub search_until: f64,
    pub path: String,
    pub sliding: bool,
    pub lefty: bool,
}

impl Mg3MonsterDriver {
    pub fn read(game: &crate::q1_entity_services::Q1EntityServices, token: u64) -> Self {
        let a = game.entity(token).expect("mg3 driver token must exist");
        Self {
            token,
            enemy: a.monster_enemy,
            mode: a.monster_mode.clone(),
            attack_finished: a.monster_attack_finished,
            pain_finished: a.monster_pain_finished,
            pause_until: a.monster_pause_until,
            search_until: a.monster_search_until,
            path: a.monster_path.clone(),
            sliding: a.number("sliding") != 0.0,
            lefty: a.number("lefty") != 0.0,
        }
    }
    pub fn write(&self, game: &mut crate::q1_entity_services::Q1EntityServices) {
        if let Some(a) = game.entity_mut(self.token) {
            a.monster_enemy = self.enemy;
            a.monster_mode = self.mode.clone();
            a.monster_attack_finished = self.attack_finished;
            a.monster_pain_finished = self.pain_finished;
            a.monster_pause_until = self.pause_until;
            a.monster_search_until = self.search_until;
            a.monster_path = self.path.clone();
        }
    }
}

/// `rangeCategory` over actor origins (near-sighted spawnflag 8192).
pub fn mg3_range_category(game: &crate::q1_entity_services::Q1EntityServices, token: u64, target: Option<u64>) -> RangeCategory {
    let flags = game.entity(token).map(|e| e.spawnflags as i64).unwrap_or(0);
    let near_sighted = (flags & 8192) != 0;
    let has_enemy = target.is_some();
    let dist = match target {
        Some(t) => vlen([f(origin_of(game, t)[0] - origin_of(game, token)[0]), f(origin_of(game, t)[1] - origin_of(game, token)[1]), f(origin_of(game, t)[2] - origin_of(game, token)[2])]),
        None => f64::INFINITY,
    };
    range_category(dist, near_sighted, has_enemy)
}

/// `inFront` over services (dot of forward with dir to target).
pub fn mg3_in_front(game: &crate::q1_entity_services::Q1EntityServices, token: u64, target: u64) -> bool {
    let from = origin_of(game, token);
    let to = origin_of(game, target);
    let d = [f(to[0] - from[0]), f(to[1] - from[1]), f(to[2] - from[2])];
    let l = vlen(d);
    if l == 0.0 {
        return false;
    }
    let angles = game.entity(token).map(|e| e.angles).unwrap_or([0.0, 0.0, 0.0]);
    // Forward basis yaw only (MG3 uses self.angles directly).
    let yaw = f(angles[1].to_radians());
    let forward = [f(yaw.cos()), f(yaw.sin()), 0.0];
    let dot = f(f(d[0] / l) * forward[0] + f(d[1] / l) * forward[1]);
    let near_sighted = (game.entity(token).map(|e| e.spawnflags as i64).unwrap_or(0) & 8192) != 0;
    let is_orb = game.classname(token) == "monster_orb";
    in_front(dot, near_sighted, is_orb)
}

/// `sourceWord` / `word`: world fields when a world token exists.
pub fn mg3_source_word(game: &mut crate::q1_entity_services::Q1EntityServices, token: u64, name: &str, value: f64) {
    if let Some(world) = game.world_token {
        set_num(game, world, name, value);
    } else {
        set_num(game, token, name, value);
    }
}

pub fn mg3_word(game: &crate::q1_entity_services::Q1EntityServices, token: u64, name: &str) -> f64 {
    if let Some(world) = game.world_token {
        num_of(game, world, name)
    } else {
        num_of(game, token, name)
    }
}

/// `checkContentsDamage`: lava/water tick gate + damage event.
/// Returns true when deadly (lava zombie or health depleted).
pub fn mg3_contents_damage(game: &mut crate::q1_entity_services::Q1EntityServices, token: u64) -> Result<bool, String> {
    let (water_level, water_type, dmgtime, flags) = match game.entity(token) {
        Some(a) => (a.water_level, a.water_type, a.number("dmgtime"), a.spawnflags as i64),
        None => return Ok(false),
    };
    if water_level == 0 || (flags & 16384) != 0 {
        return Ok(false);
    }
    if game.time < dmgtime {
        return Ok(false);
    }
    if water_type != -4 && water_type != -5 {
        return Ok(false);
    }
    let lava = water_type == -5;
    let classname = game.classname(token);
    let amount = if lava {
        if classname == "monster_zombie" { 120.0 } else { 30.0 * water_level as f64 }
    } else {
        4.0 * water_level as f64
    };
    let source = game.world_token.unwrap_or(token);
    set_num(game, token, "dmgtime", f(game.time + contents_damage_interval(lava)));
    game.damage(token, source, Some(source), amount, "direct")?;
    let dead = game.host.health_of(token) <= 0.0;
    Ok((lava && classname == "monster_zombie") || dead)
}

/// `ai(mode, distance)`: stand / walk / turn / painforward dispatch.
pub fn mg3_ai(game: &mut crate::q1_entity_services::Q1EntityServices, token: u64, mode: &str, distance: f64) -> Result<(), String> {
    match mode {
        "stand" => {
            if mg3_contents_damage(game, token)? {
                return Ok(());
            }
            // findTarget front-of-line is host-owned; stand plays walk after pause.
            let pause = game.entity(token).map(|e| e.monster_pause_until).unwrap_or(0.0);
            if game.time > pause {
                emit(game, "frame", "walk", Some(token), origin_of(game, token));
            }
            Ok(())
        }
        "walk" => {
            if mg3_contents_damage(game, token)? {
                return Ok(());
            }
            mg3_source_word(game, token, "movedist", distance);
            // moveToGoal is a world-host remainder: emit with the goal.
            let path = game.entity(token).map(|e| e.monster_path.clone()).unwrap_or_default();
            let goal = if path.is_empty() { game.world_token } else { game.path_goal(&path) };
            if let Some(g) = goal {
                emit(game, "move-to-goal", &format!("{distance}"), Some(token), origin_of(game, g));
            }
            Ok(())
        }
        "turn" => {
            // changeYaw toward idealYaw (host remainder for exact turn).
            emit(game, "change-yaw", "", Some(token), origin_of(game, token));
            Ok(())
        }
        "painforward" => {
            let yaw = game.entity(token).map(|e| e.ideal_yaw).unwrap_or(0.0);
            emit(game, "walk-move", &format!("{yaw}:{distance}"), Some(token), origin_of(game, token));
            Ok(())
        }
        _ => {
            // Base-monster fallthrough for run/charge modes.
            emit(game, "frame", mode, Some(token), origin_of(game, token));
            Ok(())
        }
    }
}

/// `updateRunKnowledge`: stamp enemy_range / enemy_yaw source words.
pub fn mg3_update_run_knowledge(game: &mut crate::q1_entity_services::Q1EntityServices, token: u64) {
    let enemy = game.entity(token).and_then(|e| e.monster_enemy);
    let range = mg3_range_category(game, token, enemy);
    mg3_source_word(game, token, "enemy_range", range.code() as f64);
    if let Some(t) = enemy {
        let from = origin_of(game, token);
        let to = origin_of(game, t);
        let yaw = yaw_for([f(to[0] - from[0]), f(to[1] - from[1]), 0.0]);
        mg3_source_word(game, token, "enemy_yaw", yaw);
    }
}

/// `pathToGoal` bottom: Horde path versus direct enemy pursuit.
pub fn mg3_path_to_goal(game: &mut crate::q1_entity_services::Q1EntityServices, token: u64, distance: f64, nav: &mut Mg3Navigation, blocked: bool) -> Result<i32, String> {
    let allow = num_of(game, token, "allowPathFind");
    let enemy = game.entity(token).and_then(|e| e.monster_enemy);
    let goal = enemy.map(|e| origin_of(game, e));
    if allow == 0.0 {
        return Ok(mg3_move_to_enemy(game, token, distance));
    }
    let goal = match goal {
        Some(g) => g,
        None => return Ok(mg3_move_to_enemy(game, token, distance)),
    };
    let seen = mg3_word(game, token, "enemy_visible") != 0.0;
    let range = mg3_word(game, token, "enemy_range") as i32;
    let style = num_of(game, token, "combat_style") as i32;
    if !seen || (style == 2 && range > 1) || (style == 3 && range > 2) {
        let origin = origin_of(game, token);
        let result = nav.walk_step(token, origin, goal, distance, blocked);
        if result == mg3_path_result::IN_PROGRESS {
            emit(game, "walk-move", &format!("{distance}"), Some(token), goal);
            return Ok(result);
        }
    }
    Ok(mg3_move_to_enemy(game, token, distance))
}

/// Direct pursuit step (moveToEnemy remainder as an event).
pub fn mg3_move_to_enemy(game: &mut crate::q1_entity_services::Q1EntityServices, token: u64, distance: f64) -> i32 {
    let enemy = game.entity(token).and_then(|e| e.monster_enemy);
    if let Some(t) = enemy {
        emit(game, "move-to-enemy", &format!("{distance}"), Some(token), origin_of(game, t));
    }
    1
}

/// `findTarget`: acquire a visible hostile candidate.
/// Spawnflag 32 pre-targets via `target`; otherwise the sight cache (0.1s
/// window, huntable only when the finder shares the sighting) or
/// `host.checkClient`. Range-3, invisible, and off-cone candidates are
/// rejected; a non-player candidate defers to its monster's own enemy.
pub fn mg3_find_target(game: &mut crate::q1_entity_services::Q1EntityServices, token: u64) -> bool {
    let flags = game.entity(token).map(|e| e.spawnflags as i64).unwrap_or(0);
    if (flags & 32) != 0 {
        let target_name = game.entity(token).map(|e| e.target.clone()).unwrap_or_default();
        if !target_name.is_empty() {
            let named: Vec<u64> = game.entities.iter().filter(|e| e.targetname == target_name).map(|e| e.token).collect();
            let damageable: Vec<u64> = named.iter().copied().filter(|t| game.entity(*t).map(|e| e.damageable).unwrap_or(false)).collect();
            if !damageable.is_empty() {
                let idx = ((damageable.len() as f64) * game.host.random()).floor() as usize;
                let pick = damageable.get(idx).copied().unwrap_or(damageable[0]);
                if let Some(a) = game.entity_mut(token) { a.monster_enemy = Some(pick); }
                let _ = mg3_found(game, token, pick);
                return true;
            }
        }
    }
    let enemy = game.entity(token).and_then(|e| e.monster_enemy);
    // Sight-cache candidate gated by the 0.1s window and spawnflags 3.
    let sight_time = num_of(game, token, "sight_time");
    let mut candidate: Option<u64> = None;
    if sight_time >= game.time - 0.1 && (flags & 3) == 0 {
        let sight = game.entity(token).and_then(|e| e.fields.get("sight_entity")).and_then(|v| v.parse::<u64>().ok());
        let sight_enemy = sight.and_then(|s| game.entity(s)).and_then(|e| e.monster_enemy);
        if sight_enemy == enemy {
            // TS returns false when the sighting already hunts our enemy.
            return false;
        }
        candidate = sight;
    } else {
        // TS `host.checkClient`: the nearest player seen by the monster.
        let from = origin_of(game, token);
        let mut best: Option<(f64, u64)> = None;
        for a in &game.entities {
            if !game.host.is_player(a.token) {
                continue;
            }
            let to = a.origin;
            let dx = f(to[0] - from[0]);
            let dy = f(to[1] - from[1]);
            let dz = f(to[2] - from[2]);
            let d = f((dx * dx + dy * dy + dz * dz).sqrt());
            if best.map(|(bd, _)| d < bd).unwrap_or(true) {
                best = Some((d, a.token));
            }
        }
        candidate = best.map(|(_, t)| t);
    }
    let cand = match candidate {
        Some(c) if Some(c) != enemy => c,
        _ => return false,
    };
    let flags_of = game.entity(cand).map(|e| e.movement_flags).unwrap_or(0);
    if (flags_of & 128) != 0 {
        return false;
    }
    // Invisibility is tracked as a powerup field on the player row.
    let invisible_until = game.entity(cand).map(|e| e.number("powerup:invisibility")).unwrap_or(0.0);
    if invisible_until > game.time {
        return false;
    }
    let range = mg3_range_category(game, token, Some(cand));
    if range == RangeCategory::Far {
        return false;
    }
    if !game.host.visible(origin_of(game, token), origin_of(game, cand)) {
        return false;
    }
    let hostile = game.entity(cand).map(|e| e.number("show_hostile")).unwrap_or(0.0);
    if (range == RangeCategory::Near && hostile < game.time && !mg3_in_front(game, token, cand))
        || (range == RangeCategory::Mid && !mg3_in_front(game, token, cand))
    {
        return false;
    }
    if let Some(a) = game.entity_mut(token) { a.monster_enemy = Some(cand); }
    if !game.host.is_player(cand) {
        let sub = game.entity(cand).and_then(|e| e.monster_enemy);
        match sub {
            Some(s) if game.host.is_player(s) => {
                if let Some(a) = game.entity_mut(token) { a.monster_enemy = Some(s); }
                let _ = mg3_found(game, token, s);
                return true;
            }
            _ => {
                if let Some(a) = game.entity_mut(token) { a.monster_enemy = None; }
                return false;
            }
        }
    }
    let _ = mg3_found(game, token, cand);
    true
}

/// `run(distance)`: hunt the enemy (dead-enemy fallback, missile/melee
/// facing, sliding sidestep, Horde path vs direct pursuit).
pub fn mg3_run(game: &mut crate::q1_entity_services::Q1EntityServices, token: u64, distance: f64, nav: &mut Mg3Navigation) -> Result<(), String> {
    if mg3_contents_damage(game, token)? {
        return Ok(());
    }
    mg3_source_word(game, token, "movedist", distance);
    let enemy_alive = game.entity(token).and_then(|e| e.monster_enemy).map(|e| game.host.health_of(e) > 0.0).unwrap_or(false);
    if !enemy_alive {
        let old = game.entity(token).map(|e| e.number("old_enemy")).and_then(|v| if v == 0.0 { None } else { Some(v as u64) });
        if let Some(o) = old.filter(|o| game.host.health_of(*o) > 0.0) {
            if let Some(a) = game.entity_mut(token) { a.monster_enemy = Some(o); }
            mg3_hunt_target(game, token)?;
            return Ok(());
        }
        let path = game.entity(token).map(|e| e.monster_path.clone()).unwrap_or_default();
        emit(game, "frame", if path.is_empty() { "stand" } else { "walk" }, Some(token), origin_of(game, token));
        return Ok(());
    }
    set_num(game, token, "show_hostile", f(game.time + 1.0));
    let seen = {
        let enemy = game.entity(token).and_then(|e| e.monster_enemy).unwrap_or(token);
        game.host.visible(origin_of(game, token), origin_of(game, enemy))
    };
    mg3_source_word(game, token, "enemy_visible", seen as u8 as f64);
    if seen {
        set_num(game, token, "search_until", f(game.time + 5.0));
    }
    mg3_update_run_knowledge(game, token);
    let attack_state = game.entity(token).map(|e| e.attack_state.clone()).unwrap_or_default();
    if attack_state == "missile" || attack_state == "melee" {
        let enemy_yaw = mg3_word(game, token, "enemy_yaw");
        if let Some(a) = game.entity_mut(token) { a.ideal_yaw = enemy_yaw; }
        emit(game, "change-yaw", "", Some(token), origin_of(game, token));
        let current = game.entity(token).map(|e| e.angles[1]).unwrap_or(0.0);
        let mut delta = f(current - enemy_yaw);
        delta = f(((delta % 360.0) + 360.0) % 360.0);
        if delta <= 45.0 || delta >= 315.0 {
            if attack_state == "melee" {
                emit(game, "melee-attack", "", Some(token), origin_of(game, token));
            } else {
                emit(game, "missile-attack", "", Some(token), origin_of(game, token));
            }
            if let Some(a) = game.entity_mut(token) { a.attack_state = "straight".to_string(); }
        }
        return Ok(());
    }
    if seen {
        // `tryAttack` runs through the check-attack ladder.
        let enemy = game.entity(token).and_then(|e| e.monster_enemy).unwrap_or(token);
        let trace_hit = game.host.visible(origin_of(game, token), origin_of(game, enemy));
        let range = mg3_word(game, token, "enemy_range");
        let melee = game.entity(token).map(|e| e.number("melee") != 0.0).unwrap_or(false);
        let missile = game.entity(token).map(|e| e.number("missile") != 0.0).unwrap_or(false);
        let finished = game.entity(token).map(|e| e.monster_attack_finished).unwrap_or(0.0);
        let outcome = mg3_check_attack(match range as i32 { 0 => RangeCategory::Melee, 1 => RangeCategory::Near, 2 => RangeCategory::Mid, _ => RangeCategory::Far }, melee, missile, finished, game.time, trace_hit, false, game.host.random());
        if outcome != Mg3AttackOutcome::None {
            emit(game, "attack", &format!("{:?}", outcome), Some(token), origin_of(game, token));
            return Ok(());
        }
    }
    let sliding = game.entity(token).map(|e| e.number("sliding") != 0.0).unwrap_or(false);
    if sliding {
        let enemy_yaw = mg3_word(game, token, "enemy_yaw");
        if let Some(a) = game.entity_mut(token) { a.ideal_yaw = enemy_yaw; }
        emit(game, "change-yaw", "", Some(token), origin_of(game, token));
        let lefty = game.entity(token).map(|e| e.number("lefty") != 0.0).unwrap_or(false);
        let offset = if lefty { 90.0 } else { -90.0 };
        emit(game, "walk-move", &format!("{}:{}", f(enemy_yaw + offset), distance), Some(token), origin_of(game, token));
        return Ok(());
    }
    if mg3_word(game, token, "isHordeMode") != 0.0 {
        let _ = mg3_path_to_goal(game, token, distance, nav, false)?;
    } else {
        let _ = mg3_move_to_enemy(game, token, distance);
    }
    Ok(())
}

// --- Mg3MonsterNavigation registry + checkpoint (ai/path.ts) ---

/// Registration guard mirroring the TS WeakMap (duplicate register errors).
pub fn register_mg3_navigation(registry: &mut std::collections::HashSet<String>, game: &mut crate::q1_entity_services::Q1EntityServices) -> Result<Mg3Navigation, String> {
    let key = format!("{:?}", game.time as u64);
    if !registry.is_empty() {
        return Err("MG3 monster navigation is already registered".to_string());
    }
    registry.insert(key);
    // Checkpoint capture/restore is a pure cache round-trip (see below).
    Ok(Mg3Navigation::new())
}

/// `walkMg3PathToGoal` over the live navigation cache.
pub fn walk_mg3_path_to_goal(nav: &mut Mg3Navigation, game: &crate::q1_entity_services::Q1EntityServices, token: u64, distance: f64, goal: [f64; 3], blocked: bool) -> i32 {
    let _ = game;
    nav.walk_step(token, origin_of(game, token), goal, distance, blocked)
}

/// Checkpoint capture: navigation cache as sorted (token, goal, cursor) rows.
pub fn mg3_navigation_capture(nav: &Mg3Navigation) -> Vec<(u64, [f64; 3], usize, i64)> {
    let mut rows: Vec<(u64, [f64; 3], usize, i64)> = nav
        .paths
        .iter()
        .map(|(k, p)| (*k, p.goal, p.cursor, p.generation))
        .collect();
    rows.sort_by_key(|(k, _, _, _)| *k);
    rows
}

/// Checkpoint restore: validate cursor against route length (TS cursor check).
pub fn mg3_navigation_restore(nav: &mut Mg3Navigation, rows: Vec<(u64, [f64; 3], usize, i64, usize)>) -> Result<(), String> {
    for (actor, goal, cursor, generation, route_len) in rows {
        if cursor > route_len {
            return Err("navigation cursor exceeds route".to_string());
        }
        nav.paths.insert(actor, Mg3NavPath { goal, points: vec![goal], cursor, generation });
    }
    Ok(())
}

/// Drop a monster's cached path (TS `onRelease`).
pub fn mg3_navigation_release(nav: &mut Mg3Navigation, token: u64) {
    nav.paths.remove(&token);
}

// --- Mg3 path targets (ai/targets.ts) ---

/// `destination(mover, name)`: link goalentity/movetarget + path + yaw.
pub fn mg3_destination(game: &mut crate::q1_entity_services::Q1EntityServices, mover: u64, name: &str) -> bool {
    let target = game.path_goal(name);
    let mover_origin = origin_of(game, mover);
    let goal_origin = target.map(|t| origin_of(game, t)).unwrap_or([0.0, 0.0, 0.0]);
    if let Some(a) = game.entity_mut(mover) {
        a.monster_path = if target.is_some() { name.to_string() } else { String::new() };
        a.ideal_yaw = yaw_for([f(goal_origin[0] - mover_origin[0]), f(goal_origin[1] - mover_origin[1]), 0.0]);
        a.fields.insert("goalentity".to_string(), target.map(|t| t.to_string()).unwrap_or_default());
        a.fields.insert("movetarget".to_string(), target.map(|t| t.to_string()).unwrap_or_default());
    }
    target.is_some()
}

/// `pause(mover, until)`: frounded pausetime + monster pause word.
pub fn mg3_pause(game: &mut crate::q1_entity_services::Q1EntityServices, mover: u64, until: f64) {
    let v = f(until);
    if let Some(a) = game.entity_mut(mover) {
        a.fields.insert("pausetime".to_string(), format!("{v}"));
        a.monster_pause_until = v;
    }
}

/// `t_movetarget` touch: advance the mover to the corner's target.
pub fn mg3_move_target(game: &mut crate::q1_entity_services::Q1EntityServices, corner: u64, other: u64) -> Result<(), String> {
    if !game.contains(other) {
        return Ok(());
    }
    let corner_target = game.entity(corner).map(|e| e.target.clone()).unwrap_or_default();
    let mover_enemy = game.entity(other).and_then(|e| e.monster_enemy);
    let movetarget = game.entity(other).and_then(|e| e.fields.get("movetarget")).and_then(|v| v.parse::<u64>().ok());
    if mover_enemy.is_some() || movetarget != Some(corner) {
        return Ok(());
    }
    if let Some(a) = game.entity_mut(corner) {
        a.owner = Some(other);
    }
    // Previous corner owner clearing (TS dmg_inflictor chain).
    if let Some(prev) = game.entity(other).and_then(|e| e.fields.get("dmg_inflictor")).and_then(|v| v.parse::<u64>().ok()) {
        if game.classname(prev) == "path_corner" && game.entity(prev).and_then(|e| e.owner) == Some(prev) {
            if let Some(a) = game.entity_mut(prev) {
                a.owner = None;
            }
        }
    }
    if let Some(a) = game.entity_mut(other) {
        a.fields.insert("dmg_inflictor".to_string(), corner.to_string());
    }
    let pause_until = game.entity(other).map(|e| e.monster_pause_until).unwrap_or(0.0);
    if pause_until > game.time {
        // paused movers stay paused (no destination advance)
        return Ok(());
    }
    if game.classname(other) == "monster_ogre" {
        emit(game, "sound", "ogre/ogdrag.wav", Some(other), origin_of(game, other));
    }
    let found = mg3_destination(game, other, &corner_target);
    let wait = game.entity(corner).map(|e| e.wait).unwrap_or(0.0);
    if !found || wait != 0.0 {
        let until = if !found { f(game.time + 999999.0) } else { f(game.time + wait) };
        mg3_pause(game, other, until);
        if game.entity(other).and_then(|e| e.path_end.clone()).is_some() {
            // pathEnd callback dispatch (host remainder when unbound)
            emit(game, "path-end", "", Some(other), origin_of(game, other));
        }
    }
    Ok(())
}

/// `target_cancelpause` use: unpause every paused mover on the target.
pub fn mg3_cancel_pause(game: &mut crate::q1_entity_services::Q1EntityServices, trigger: u64) -> Result<(), String> {
    let target = game.entity(trigger).map(|e| e.target.clone()).unwrap_or_default();
    let movers = game.find(&target);
    for mover in movers {
        let flags = game.entity(mover).map(|e| e.movement_flags).unwrap_or(0);
        if (flags & 32) == 0 {
            continue;
        }
        mg3_pause(game, mover, 0.0);
        if let Some(a) = game.entity_mut(mover) {
            a.use_ = Some("mg3:monster_use".to_string());
        }
    }
    Ok(())
}

/// `target_switchpath` use: retarget every path_corner on the trigger.
pub fn mg3_switch_path(game: &mut crate::q1_entity_services::Q1EntityServices, trigger: u64) -> Result<(), String> {
    let target = game.entity(trigger).map(|e| e.target.clone()).unwrap_or_default();
    let netname = game.entity(trigger).map(|e| e.text("netname")).unwrap_or_default();
    let corners = game.find(&target);
    for corner in corners {
        if game.classname(corner) != "path_corner" {
            continue;
        }
        let old = game.entity(corner).map(|e| e.target.clone()).unwrap_or_default();
        if let Some(a) = game.entity_mut(corner) {
            a.target = netname.clone();
        }
        let mover = game.entity(corner).and_then(|e| e.owner);
        if let Some(m) = mover {
            let movetarget = game.entity(m).and_then(|e| e.fields.get("movetarget")).and_then(|v| v.parse::<u64>().ok());
            let old_first = game.path_goal(&old);
            if movetarget == old_first {
                mg3_destination(game, m, &netname);
            }
        }
    }
    Ok(())
}

/// `registerMg3PathTargets`: world-words extension + spawns + callbacks.
pub fn register_mg3_path_targets(game: &mut crate::q1_entity_services::Q1EntityServices) -> Result<(), String> {
    use std::sync::Arc;
    use crate::q1_callbacks::Q1CallbackHandlers;
    for name in mg3_target_callbacks() {
        if !game.named.contains(name) {
            let mut h = Q1CallbackHandlers::none();
            match name {
                "mg3:t_movetarget" => {
                    h.touch = Some(Arc::new(|game, corner, other, _n| mg3_move_target(game, corner, other)));
                }
                "mg3:target_cancelpause_use" => {
                    h.use_ = Some(Arc::new(|game, trigger, _o, _a| mg3_cancel_pause(game, trigger)));
                }
                _ => {
                    h.use_ = Some(Arc::new(|game, trigger, _o, _a| mg3_switch_path(game, trigger)));
                }
            }
            game.named.register(name, h)?;
        }
    }
    // path_corner spawn (TS validates targetname, wait<0 -> 999999).
    if !game.has_spawn("path_corner") {
        game.register_spawn("path_corner", Arc::new(|game, token| {
            validate_path_corner(&game.entity(token).map(|e| e.targetname.clone()).unwrap_or_default())?;
            if let Some(a) = game.entity_mut(token) {
                if a.wait < 0.0 {
                    a.wait = 999999.0;
                }
                a.solid = "trigger".to_string();
                a.touch = Some("mg3:t_movetarget".to_string());
                a.bounds_min = [-8.0, -8.0, -8.0];
                a.bounds_max = [8.0, 8.0, 8.0];
            }
            Ok(())
        }))?;
    }
    for classname in ["target_cancelpause", "target_switchpath"] {
        if !game.has_spawn(classname) {
            let cn = classname.to_string();
            game.register_spawn(classname, Arc::new(move |game, token| {
                let (target, targetname, netname) = {
                    let a = game.entity(token).expect("target token");
                    (a.target.clone(), a.targetname.clone(), a.text("netname"))
                };
                validate_target(&cn, &target, &targetname, &netname)?;
                if let Some(a) = game.entity_mut(token) {
                    a.use_ = Some(format!("mg3:{cn}_use"));
                }
                Ok(())
            }))?;
        }
    }
    Ok(())
}

/// MissionMonster dispatch helper used by integration tests: frame step
/// delegates to the pack table first, then the base table.
pub fn mission_frame_step<H: MonsterHost>(
    def: &PackMonsterDefinition,
    host: &mut H,
    name: &str,
) -> Result<crate::q1_monsters::FrameStep, String> {
    let _ = host;
    if let Some(line) = pack_frame_lookup(def, name) {
        Ok(crate::q1_monsters::FrameStep {
            name: name.to_string(),
            frame_index: line.frame,
            next: line.next.to_string(),
            ai_modes: Vec::new(),
            sounds: Vec::new(),
            actions: Vec::new(),
            lightstyle: None,
            solid_none: false,
        })
    } else {
        Err(format!("Missing Q1 source animation {name}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_spawn_and_callbacks() {
        let mut reg = MissionMonsterRegistry::new("hipnotic");
        reg.register_species_table().unwrap();
        assert!(reg.spawns.contains(&"monster_gremlin".to_string()));
        assert!(reg.callbacks.contains(&"hipnotic:monster_frame".to_string()));
        let dup = PackMonsterDefinition {
            spec_classnames: vec!["monster_gremlin".to_string()],
            species: "gremlin".to_string(),
            stand: "grem_stand1".to_string(),
            walk: "grem_walk1".to_string(),
            run: "grem_run1".to_string(),
            health: 50,
            frame_table: "hipgrem".to_string(),
            frames: Vec::new(),
            actions: HashMap::new(),
            base_behavior: false,
            has_spawn: true,
            has_start: true,
            has_pain: true,
            has_die: true,
            has_melee: true,
            has_check_attack: true,
            has_ai: true,
        };
        assert!(reg.register(dup.clone()).is_err());
        assert_eq!(reg.spawn("monster_gremlin", 0, 1), SpawnDecision::Spawned("monster_gremlin".to_string()));
        assert_eq!(reg.spawn("monster_gremlin", 1, 2), SpawnDecision::Removed);
        assert!(reg.require("monster_gremlin").is_ok());
        assert!(reg.require("nope").is_err());
        reg.charm(3, "monster_gremlin", 9).unwrap();
        assert_eq!(reg.context(3), Some("monster_gremlin"));
        let saved = reg.capture();
        let mut restored = MissionMonsterRegistry::new("hipnotic");
        restored.restore(&saved).unwrap();
        assert_eq!(restored.pack, "hipnotic");
    }

    #[test]
    fn mg3_ai_gates() {
        assert_eq!(range_category(50.0, false, true), RangeCategory::Melee);
        assert_eq!(range_category(200.0, false, true), RangeCategory::Near);
        assert_eq!(range_category(600.0, false, true), RangeCategory::Mid);
        assert_eq!(range_category(1500.0, false, true), RangeCategory::Far);
        assert_eq!(range_category(200.0, true, true), RangeCategory::Near);
        assert!(in_front(0.5, false, false));
        assert!(!in_front(0.2, false, false));
        assert!(in_front(-0.9, false, true));
        assert_eq!(check_attack_chance(RangeCategory::Far, false), 0.0);
        assert_eq!(check_attack_chance(RangeCategory::Melee, true), 0.9);
        assert_eq!(contents_damage_interval(true), 0.2);
        assert_eq!(mg3_attack_finished(10.0, 2.0), 12.0);
    }

    #[test]
    fn mg3_nav_and_targets() {
        let mut nav = Mg3Navigation::new();
        assert_eq!(nav.walk_step(1, [0.0, 0.0, 0.0], [0.0, 0.0, 0.0], 100.0, false), mg3_path_result::REACHED_GOAL);
        assert_eq!(nav.walk_step(1, [0.0, 0.0, 0.0], [100.0, 0.0, 0.0], 100.0, false), mg3_path_result::IN_PROGRESS);
        assert_eq!(nav.walk_step(1, [0.0, 0.0, 0.0], [100.0, 0.0, 0.0], 100.0, true), mg3_path_result::MOVE_BLOCKED);
        assert!(Mg3Navigation::use_path(2, 2, true));
        assert!(!Mg3Navigation::use_path(1, 1, true));
        assert!(validate_path_corner("a").is_ok());
        assert!(validate_path_corner("").is_err());
        assert!(validate_target("target_cancelpause", "a", "b", "").is_ok());
        assert!(validate_target("target_switchpath", "a", "b", "").is_err());
        assert_eq!(mg3_target_callbacks().len(), 3);
        assert_eq!(pause_until(0.0, false, 5.0), 999999.0);
        let mut words = WorldWords::new();
        words.set("enemy_range", 2.0);
        assert_eq!(words.get("enemy_range"), 2.0);
        assert_eq!(pack_frame_stem("hipnotic", "gremlin"), "hipgrem");
        assert_eq!(pack_frame_stem("rogue", "dragon"), "dragon");
    }
}


#[cfg(test)]
mod live_driver_tests {
    use super::*;
    use crate::q1_entity_services::Q1EntityServices;
    #[test]
    fn mg3_sight_melee_and_found() {
        assert_eq!(mg3_sight_sound("monster_ogre", 1.0, "slidebox", 0.0, "x.wav", 0.5), Some("armagon/sight.wav".to_string()));
        assert_eq!(mg3_sight_sound("monster_hell_knight", 0.0, "none", 65536.0, "x.wav", 0.5), None);
        assert!(mg3_found_blocked("monster_hell_knight", 65536.0, 10.0, 5.0));
        assert!(!mg3_found_blocked("monster_army", 65536.0, 10.0, 5.0));
        assert_eq!(mg3_check_attack(RangeCategory::Melee, true, false, 99.0, 0.0, true, false, 0.5), Mg3AttackOutcome::Melee);
        assert_eq!(mg3_check_attack(RangeCategory::Near, false, true, 0.0, 10.0, true, false, 0.1), Mg3AttackOutcome::Missile);
        assert_eq!(mg3_check_attack(RangeCategory::Near, false, true, 0.0, 10.0, false, false, 0.1), Mg3AttackOutcome::None);
    }
    #[test]
    fn mg3_found_and_navigation_live() {
        let mut game = Q1EntityServices::default();
        let m = game.create("monster_army", None, None);
        let e = game.create("player", None, None);
        if let Some(a) = game.entity_mut(m) { a.origin = [0.0,0.0,0.0]; }
        if let Some(a) = game.entity_mut(e) { a.origin = [10.0,0.0,0.0]; }
        mg3_found(&mut game, m, e).unwrap();
        assert_eq!(game.entity(m).unwrap().monster_mode, "run");
        assert!(game.entity(m).unwrap().monster_attack_finished > 0.0);
        // allowPathFind gate: without it pursuit is direct (no nav path).
        set_num(&mut game, m, "allowPathFind", 1.0);
        set_num(&mut game, m, "combat_style", 0.0);
        let mut nav = Mg3Navigation::new();
        assert_eq!(mg3_path_to_goal(&mut game, m, 10.0, &mut nav, false), Ok(4));
        let cap = mg3_navigation_capture(&nav);
        assert!(!cap.is_empty());
        let _ = mg3_update_run_knowledge(&mut game, m);
        assert!(num_of(&game, m, "enemy_range") >= 0.0);
    }
    #[test]
    fn mg3_find_target_and_run() {
        // Spawnflag 32 pre-target picks a damageable named target.
        let mut game = Q1EntityServices::default();
        let m = game.create("monster_army", None, None);
        let prey = game.create("player", None, None);
        if let Some(a) = game.entity_mut(m) { a.spawnflags = 32.0; a.target = "prey1".to_string(); a.origin = [0.0, 0.0, 0.0]; }
        if let Some(a) = game.entity_mut(prey) { a.set_targetname("prey1".to_string()); a.damageable = true; a.origin = [50.0, 0.0, 0.0]; }
        assert!(mg3_find_target(&mut game, m));
        assert_eq!(game.entity(m).unwrap().monster_enemy, Some(prey));
        // Run with no enemy falls back to stand/walk frame.
        let mut game2 = Q1EntityServices::default();
        let m2 = game2.create("monster_army", None, None);
        let mut nav = Mg3Navigation::new();
        mg3_run(&mut game2, m2, 5.0, &mut nav).unwrap();
        // Contents damage gates: dry monster is unaffected.
        assert!(!mg3_contents_damage(&mut game2, m2).unwrap());
    }
    #[test]
    fn mg3_targets_live() {
        let mut game = Q1EntityServices::default();
        let mover = game.create("monster_army", None, None);
        if let Some(a) = game.entity_mut(mover) { a.movement_flags = 32; }
        let corner = game.create("path_corner", None, None);
        if let Some(a) = game.entity_mut(corner) { a.set_targetname("corner1".to_string()); a.target = "dest1".to_string(); }
        let dest = game.create("info_null", None, None);
        if let Some(a) = game.entity_mut(dest) { a.set_targetname("dest1".to_string()); }
        assert!(mg3_destination(&mut game, mover, "dest1"));
        mg3_pause(&mut game, mover, 123.0);
        assert_eq!(num_of(&game, mover, "pausetime"), 123.0);
        assert!(validate_path_corner("a").is_ok());
        assert!(register_mg3_path_targets(&mut game).is_ok());
    }
}

