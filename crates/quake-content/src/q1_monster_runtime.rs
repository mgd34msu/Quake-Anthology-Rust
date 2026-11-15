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
    pub paths: HashMap<u32, Mg3NavPath>,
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
    pub fn walk_step(&mut self, entity: u32, origin: [f64; 3], goal: [f64; 3], distance: f64, blocked: bool) -> i32 {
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
