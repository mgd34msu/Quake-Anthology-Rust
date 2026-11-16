// SPDX-License-Identifier: GPL-2.0-or-later
//! NEEDS-LIB-REGISTRATION: add `pub mod q1_runtime;` to lib.rs (orchestrator step).
//! Q1 foundation runtime: `Q1Foundation` map spawning (`runtime.ts`):
//! skill/deathmatch inhibition, `info_null` compiler-only skips,
//! inline-model bounds expansion, monster admission hooks, the spawn
//! report, and door linking through the mover-domain seam.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use crate::q1_entity_services::{
    Q1EntityServices, Q1FoundationHost, Q1HostEvent, Q1Trace,
};

/// Map spawn report (`Q1SpawnReport`).
#[derive(Clone, Debug, Default)]
pub struct Q1SpawnReport {
    pub spawned: Vec<u64>,
    pub inhibited: Vec<Q1SkippedEntity>,
    pub compiler_only: Vec<Q1SkippedEntity>,
    pub foreign: Vec<Q1SkippedEntity>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Q1SkippedEntity {
    pub ordinal: usize,
    pub classname: String,
    pub reason: String,
}

/// Monster admission hook (`runtime.ts` `monsterAdmission` A/B):
/// `resolve` maps an authored classname+fields to the definition a
/// primary host would substitute (the definition classname);
/// `spawn` admits the replacement body over an already-created
/// actor. Hosts that own monster authorities implement both; the
/// in-crate `Q1Foundation` uses the foundation spawn table when
/// this is `None`.
pub trait Q1MonsterAdmission {
    fn resolve(&self, classname: &str, source: &quake_formats::Q1Entity) -> Option<String>;
    fn spawn(
        &self,
        game: &mut Q1EntityServices,
        token: u64,
        source: &quake_formats::Q1Entity,
        definition: &str,
    ) -> Result<(), String>;
}

/// Keep-set filter (`runtime.ts` `spawnEntities(..., keep)`):
/// worldspawn (ordinal 0) always spawns; other ordinals spawn only
/// when `keep` is `None` or contains the ordinal.
pub fn keep_spawn(keep: Option<&HashSet<usize>>, ordinal: usize) -> bool {
    match keep {
        None => true,
        Some(set) => ordinal == 0 || set.contains(&ordinal),
    }
}

/// Injected world trace (`host.trace` over installed geometry):
/// segment `from` -> `to` as a [`Q1Trace`]. The default (empty
/// world) reports no obstruction, which is the true answer while
/// no map geometry is installed; compositions and tests inject
/// their own table via [`MockQ1Host::with_trace`].
pub type Q1TraceFn = Arc<dyn Fn([f64; 3], [f64; 3]) -> Q1Trace + Send + Sync>;

/// Skill/deathmatch inhibition (`inhibit` in `runtime.ts`).
pub fn inhibit(classname: &str, flags: f64, deathmatch: i32, skill: i32) -> Option<String> {
    let flags = flags as i32;
    if deathmatch != 0 && ((flags & 2048) != 0 || classname.starts_with("monster_")) {
        return Some("deathmatch".to_string());
    }
    if deathmatch == 0 {
        let bit = match skill {
            0 => 256,
            1 => 512,
            _ => 1024,
        };
        if (flags & bit) != 0 {
            return Some(format!("skill-{skill}"));
        }
    }
    None
}

/// Map name from a BSP path (`source.replace(/^.*[/\\]/u, "").replace(/\.bsp$/u, "")`).
pub fn map_name_from(source: &str) -> String {
    let base = source.rsplit(['/', '\\']).next().unwrap_or(source);
    base.strip_suffix(".bsp").unwrap_or(base).to_string()
}

/// Inline-model bounds expanded by one (`Mod_LoadBrushModel`).
pub fn expand_bounds(bounds: ([f64; 3], [f64; 3])) -> ([f64; 3], [f64; 3]) {
    let (min, max) = bounds;
    (
        [
            crate::q1_entity::f(min[0] - 1.0),
            crate::q1_entity::f(min[1] - 1.0),
            crate::q1_entity::f(min[2] - 1.0),
        ],
        [
            crate::q1_entity::f(max[0] + 1.0),
            crate::q1_entity::f(max[1] + 1.0),
            crate::q1_entity::f(max[2] + 1.0),
        ],
    )
}

pub struct Q1Foundation {
    pub game: Q1EntityServices,
    pub monster_admission: Option<Box<dyn Q1MonsterAdmission>>,
}

impl Q1Foundation {
    pub fn new(mut game: Q1EntityServices) -> Q1Foundation {
        // Door-link leg (`runtime.ts` `linkDoors(this)`): the live
        // layer's `link_doors` is installed unless the composition
        // already set a linker.
        if game.door_linker.is_none() {
            game.door_linker = Some(Arc::new(|services| crate::q1_live::link_doors(services)));
        }
        Q1Foundation {
            game,
            monster_admission: None,
        }
    }

    pub fn set_monster_admission(&mut self, admission: Option<Box<dyn Q1MonsterAdmission>>) {
        self.monster_admission = admission;
    }

    pub fn monster_admission(&self) -> Option<&dyn Q1MonsterAdmission> {
        self.monster_admission.as_deref()
    }

    /// Two-pass `spawnEntities` implementation matching `runtime.ts`
    /// (`Q1Foundation::spawnEntities`): a first pass resolves
    /// admission replacements (skipping keep-filtered / inhibited
    /// rows), a second pass spawns with keep-filtering,
    /// inhibit-gating, `info_null` compiler-only skips, inline-model
    /// bounds, admission replacement, and door linking.
    fn spawn_inner(
        &mut self,
        entities: &[quake_formats::Q1Entity],
        model_bounds: &[([f64; 3], [f64; 3])],
        map_name: &str,
        keep: Option<&HashSet<usize>>,
        admission: Option<&dyn Q1MonsterAdmission>,
    ) -> Result<Q1SpawnReport, String> {
        if !self.game.entities.is_empty() {
            return Err("Q1 map entities already spawned".to_string());
        }
        let mut replacements: HashMap<usize, String> = HashMap::new();
        if let Some(admission) = admission {
            for (ordinal, source) in entities.iter().enumerate() {
                let classname = quake_formats::q1_entity_value(source, "classname")
                    .unwrap_or_default()
                    .to_string();
                if !keep_spawn(keep, ordinal) {
                    continue;
                }
                let flags = spawnflags_of(source);
                if inhibit(&classname, flags, self.game.deathmatch, self.game.skill).is_some() {
                    continue;
                }
                if let Some(definition) = admission.resolve(&classname, source) {
                    replacements.insert(ordinal, definition);
                }
            }
        }
        self.game.map_name = map_name.to_string();
        self.game.next_dynamic_slot = self.game.max_clients + entities.len() as u32;
        self.game.precaches.begin_world(
            &format!("maps/{map_name}.bsp"),
            model_bounds.len().saturating_sub(1),
        );
        let mut report = Q1SpawnReport::default();
        for (ordinal, source) in entities.iter().enumerate() {
            if !keep_spawn(keep, ordinal) {
                continue;
            }
            let classname = quake_formats::q1_entity_value(source, "classname")
                .unwrap_or_default()
                .to_string();
            let flags = spawnflags_of(source);
            if let Some(reason) = inhibit(&classname, flags, self.game.deathmatch, self.game.skill) {
                report.inhibited.push(Q1SkippedEntity {
                    ordinal,
                    classname,
                    reason,
                });
                continue;
            }
            // `info_null` is removed by misc.qc after the compiler uses
            // its lighting target: compiler-only, never spawned.
            if classname == "info_null" {
                report.compiler_only.push(Q1SkippedEntity {
                    ordinal,
                    classname,
                    reason: String::new(),
                });
                continue;
            }
            // Admission replacement: the actor is created under the
            // definition classname (authored slot), then the hook
            // admits the definition body instead of the foundation
            // spawn table.
            if let Some(definition) = replacements.get(&ordinal) {
                let definition = definition.clone();
                let token = self.game.create(&definition, Some(source), Some(ordinal));
                if let Some(admission) = admission {
                    admission.spawn(&mut self.game, token, source, &definition)?;
                }
                report.spawned.push(token);
                continue;
            }
            let token = self.game.create(&classname, Some(source), Some(ordinal));
            // Inline brush models take the authored BSP bounds (+-1).
            let model = self.game.entity(token).map(|e| e.model.clone()).unwrap_or_default();
            if model.starts_with('*') {
                let index: usize = model[1..].parse().unwrap_or(usize::MAX);
                match model_bounds.get(index) {
                    Some(bounds) => {
                        let (min, max) = expand_bounds(*bounds);
                        self.game.set_bounds(token, min, max);
                    }
                    None => return Err(format!("Missing inline model {model}")),
                }
            }
            match self.game.spawn_entity(token) {
                Ok(()) => report.spawned.push(token),
                Err(error) => {
                    if self.game.foreign_world
                        && error.starts_with("Q1 official spawn not yet implemented")
                    {
                        report.foreign.push(Q1SkippedEntity {
                            ordinal,
                            classname: classname.clone(),
                            reason: String::new(),
                        });
                        self.game.remove(token)?;
                    } else {
                        return Err(error);
                    }
                }
            }
        }
        if let Some(linker) = self.game.door_linker.clone() {
            linker(&mut self.game)?;
        }
        self.game.precaches.freeze();
        Ok(report)
    }

    /// Runs `spawn` with the installed admission moved out of the
    /// foundation (the hook borrows `self` while the loop mutates
    /// `self.game`); the hook is restored afterwards.
    fn spawn_with_installed(
        &mut self,
        entities: &[quake_formats::Q1Entity],
        model_bounds: &[([f64; 3], [f64; 3])],
        map_name: &str,
        keep: Option<&HashSet<usize>>,
    ) -> Result<Q1SpawnReport, String> {
        let taken = self.monster_admission.take();
        let admission = taken.as_deref().map(|a| a as &dyn Q1MonsterAdmission);
        let result = self.spawn_inner(entities, model_bounds, map_name, keep, admission);
        self.monster_admission = taken;
        result
    }

    /// Spawn a parsed entity list against authored model bounds,
    /// with the installed monster admission (if any).
    pub fn spawn_entities(
        &mut self,
        entities: &[quake_formats::Q1Entity],
        model_bounds: &[([f64; 3], [f64; 3])],
        map_name: &str,
    ) -> Result<Q1SpawnReport, String> {
        self.spawn_with_installed(entities, model_bounds, map_name, None)
    }

    /// `spawnEntities` with an explicit keep-set (`runtime.ts`
    /// `spawnEntities(..., keep)`): worldspawn (ordinal 0) always
    /// spawns; other ordinals spawn only when kept.
    pub fn spawn_entities_with_keep(
        &mut self,
        entities: &[quake_formats::Q1Entity],
        model_bounds: &[([f64; 3], [f64; 3])],
        map_name: &str,
        keep: Option<&HashSet<usize>>,
    ) -> Result<Q1SpawnReport, String> {
        self.spawn_with_installed(entities, model_bounds, map_name, keep)
    }

    /// `spawnEntities` with a caller-supplied admission hook
    /// overriding the installed one for this call.
    pub fn spawn_entities_with_admission(
        &mut self,
        entities: &[quake_formats::Q1Entity],
        model_bounds: &[([f64; 3], [f64; 3])],
        map_name: &str,
        keep: Option<&HashSet<usize>>,
        admission: Option<&dyn Q1MonsterAdmission>,
    ) -> Result<Q1SpawnReport, String> {
        self.spawn_inner(entities, model_bounds, map_name, keep, admission)
    }

    /// Spawn a full map: entities plus inline bounds, BSP name derived
    /// from `source`.
    pub fn spawn_map(
        &mut self,
        entities: &[quake_formats::Q1Entity],
        model_bounds: &[([f64; 3], [f64; 3])],
        source: &str,
    ) -> Result<Q1SpawnReport, String> {
        let map_name = map_name_from(source);
        self.spawn_with_installed(entities, &model_bounds, &map_name, None)
    }

    /// `spawnMap` with an explicit keep-set.
    pub fn spawn_map_with_keep(
        &mut self,
        entities: &[quake_formats::Q1Entity],
        model_bounds: &[([f64; 3], [f64; 3])],
        source: &str,
        keep: Option<&HashSet<usize>>,
    ) -> Result<Q1SpawnReport, String> {
        let map_name = map_name_from(source);
        self.spawn_with_installed(entities, &model_bounds, &map_name, keep)
    }

    /// `spawnMap` with a caller-supplied admission hook overriding
    /// the installed one for this call.
    pub fn spawn_map_with_admission(
        &mut self,
        entities: &[quake_formats::Q1Entity],
        model_bounds: &[([f64; 3], [f64; 3])],
        source: &str,
        keep: Option<&HashSet<usize>>,
        admission: Option<&dyn Q1MonsterAdmission>,
    ) -> Result<Q1SpawnReport, String> {
        let map_name = map_name_from(source);
        self.spawn_inner(entities, &model_bounds, &map_name, keep, admission)
    }
}

fn spawnflags_of(source: &quake_formats::Q1Entity) -> f64 {
    source
        .properties
        .iter()
        .rfind(|p| p.key == "spawnflags")
        .map(|p| p.value.parse::<f64>().unwrap_or(0.0))
        .unwrap_or(0.0)
}

/// Deterministic in-memory world host for in-crate tests and
/// compositions: the testable implementation of
/// [`Q1FoundationHost`]. It owns the world state the trait reads —
/// seeded `random`, emitted `events`, admitted `players`, live
/// `health` / `classname` tables — and records the sinks
/// (`move_body`, `damage`, `clear_powerups`) instead of delegating
/// to an engine. Trace-backed queries (`visible`, `ground_at`) run
/// through injected closures defaulting to [`Q1Trace`] over the
/// empty world; install geometry by injecting a trace table with
/// [`MockQ1Host::with_trace`] / [`MockQ1Host::with_ground`].
pub struct MockQ1Host {
    rng: Mutex<u64>,
    events: Mutex<Vec<Q1HostEvent>>,
    players: Mutex<Vec<u64>>,
    health: Mutex<HashMap<u64, f64>>,
    classnames: Mutex<HashMap<u64, String>>,
    trace: Option<Q1TraceFn>,
    ground: Option<Arc<dyn Fn([f64; 3]) -> [f64; 3] + Send + Sync>>,
    moved: Mutex<Vec<(u64, [f64; 3])>>,
    damage_log: Mutex<Vec<(u64, u64, Option<u64>, f64, String)>>,
    cleared: Mutex<Vec<u64>>,
}

impl MockQ1Host {
    /// New host with the given xorshift64* seed (0 is normalized to
    /// a nonzero constant so the sequence never stalls at zero).
    pub fn new(seed: u64) -> MockQ1Host {
        MockQ1Host {
            rng: Mutex::new(if seed == 0 { 0x9E37_79B9_7F4A_7C15 } else { seed }),
            events: Mutex::new(Vec::new()),
            players: Mutex::new(Vec::new()),
            health: Mutex::new(HashMap::new()),
            classnames: Mutex::new(HashMap::new()),
            trace: None,
            ground: None,
            moved: Mutex::new(Vec::new()),
            damage_log: Mutex::new(Vec::new()),
            cleared: Mutex::new(Vec::new()),
        }
    }

    /// Inject the world trace table (`visible` reads through it;
    /// the default is the empty-world [`Q1Trace`]).
    pub fn with_trace(mut self, trace: Q1TraceFn) -> MockQ1Host {
        self.trace = Some(trace);
        self
    }

    /// Inject the drop-to-ground lookup (`ground_at` reads through
    /// it; without one, drops fail closed like the null host).
    pub fn with_ground(
        mut self,
        ground: Arc<dyn Fn([f64; 3]) -> [f64; 3] + Send + Sync>,
    ) -> MockQ1Host {
        self.ground = Some(ground);
        self
    }

    pub fn admit_player(&self, token: u64) {
        let mut players = self.players.lock().unwrap();
        if !players.contains(&token) {
            players.push(token);
        }
    }

    pub fn set_health(&self, token: u64, health: f64) {
        self.health.lock().unwrap().insert(token, health);
    }

    pub fn set_classname(&self, token: u64, classname: &str) {
        self.classnames
            .lock()
            .unwrap()
            .insert(token, classname.to_string());
    }

    pub fn events(&self) -> Vec<Q1HostEvent> {
        self.events.lock().unwrap().clone()
    }

    pub fn moved_bodies(&self) -> Vec<(u64, [f64; 3])> {
        self.moved.lock().unwrap().clone()
    }

    pub fn damage_log(&self) -> Vec<(u64, u64, Option<u64>, f64, String)> {
        self.damage_log.lock().unwrap().clone()
    }

    pub fn cleared_powerups(&self) -> Vec<u64> {
        self.cleared.lock().unwrap().clone()
    }

    fn trace_for(&self, from: [f64; 3], to: [f64; 3]) -> Q1Trace {
        match &self.trace {
            Some(trace) => trace(from, to),
            None => Q1Trace {
                fraction: 1.0,
                end: to,
                normal: [0.0, 0.0, 0.0],
                actor: None,
                start_solid: false,
            },
        }
    }
}

impl Default for MockQ1Host {
    fn default() -> MockQ1Host {
        MockQ1Host::new(0x9E37_79B9_7F4A_7C15)
    }
}

impl Q1FoundationHost for MockQ1Host {
    fn random(&self) -> f64 {
        let mut state = self.rng.lock().unwrap();
        let mut x = *state;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        *state = x;
        let raw = x.wrapping_mul(2685821657736338717);
        ((raw >> 11) as f64) / ((1u64 << 53) as f64)
    }

    fn emit(&self, event: &Q1HostEvent) {
        self.events.lock().unwrap().push(event.clone());
    }

    fn ground_at(&self, from: [f64; 3]) -> Result<[f64; 3], String> {
        match &self.ground {
            Some(ground) => Ok(ground(from)),
            None => Err("Q1 barrel drop requires a world host".to_string()),
        }
    }

    fn visible(&self, from: [f64; 3], to: [f64; 3]) -> bool {
        self.trace_for(from, to).fraction == 1.0
    }

    fn move_body(&self, token: u64, origin: [f64; 3]) -> Result<(), String> {
        self.moved.lock().unwrap().push((token, origin));
        Ok(())
    }

    fn is_player(&self, token: u64) -> bool {
        self.players.lock().unwrap().contains(&token)
    }

    fn classname_of(&self, token: u64) -> String {
        self.classnames
            .lock()
            .unwrap()
            .get(&token)
            .cloned()
            .unwrap_or_default()
    }

    fn health_of(&self, token: u64) -> f64 {
        self.health.lock().unwrap().get(&token).copied().unwrap_or(0.0)
    }

    fn damage(
        &self,
        target: u64,
        inflictor: u64,
        attacker: Option<u64>,
        amount: f64,
        death_type: &str,
    ) -> Result<(), String> {
        self.damage_log
            .lock()
            .unwrap()
            .push((target, inflictor, attacker, amount, death_type.to_string()));
        let mut health = self.health.lock().unwrap();
        let entry = health.entry(target).or_insert(0.0);
        *entry -= amount;
        Ok(())
    }

    fn clear_powerups(&self, token: u64) -> Result<(), String> {
        self.cleared.lock().unwrap().push(token);
        Ok(())
    }
}

#[cfg(test)]
mod q1_runtime_tests {
    use super::*;
    use crate::q1_registration::register_foundation_callbacks;
    use quake_formats::parse_q1_entities;

    #[test]
    fn inhibit_rules_match_source() {
        assert_eq!(inhibit("monster_army", 0.0, 1, 0).as_deref(), Some("deathmatch"));
        assert_eq!(inhibit("func_wall", 2048.0, 1, 0).as_deref(), Some("deathmatch"));
        assert_eq!(inhibit("func_wall", 2048.0, 0, 0), None);
        assert_eq!(inhibit("func_wall", 256.0, 0, 0).as_deref(), Some("skill-0"));
        assert_eq!(inhibit("func_wall", 512.0, 0, 1).as_deref(), Some("skill-1"));
        assert_eq!(inhibit("func_wall", 1024.0, 0, 2).as_deref(), Some("skill-2"));
        assert_eq!(inhibit("func_wall", 256.0, 0, 1), None);
        assert_eq!(inhibit("func_wall", 0.0, 0, 3), None);
        assert_eq!(map_name_from("id1/maps/e2m2.bsp"), "e2m2");
        assert_eq!(map_name_from("e2m2.bsp"), "e2m2");
        assert_eq!(map_name_from("maps/e2m2"), "e2m2");
        assert_eq!(
            expand_bounds(([-1.0, -2.0, -3.0], [4.0, 5.0, 6.0])),
            ([-2.0, -3.0, -4.0], [5.0, 6.0, 7.0])
        );
    }

    #[test]
    fn spawn_map_end_to_end() {
        let mut game = Q1EntityServices::default();
        register_foundation_callbacks(&mut game).unwrap();
        let mut foundation = Q1Foundation::new(game);
        let raw = concat!(
            "{\"classname\" \"worldspawn\"}",
            "{\"classname\" \"trigger_multiple\" \"targetname\" \"a\" \"target\" \"b\" \"spawnflags\" \"256\"}",
            "{\"classname\" \"trigger_multiple\" \"target\" \"a\"}",
            "{\"classname\" \"func_timer\" \"wait\" \"1\"}",
            "{\"classname\" \"info_null\"}"
        );
        let parsed = parse_q1_entities(raw).unwrap();
        let report = foundation.spawn_map(&parsed, &[], "id1/maps/start.bsp").unwrap();
        assert_eq!(report.spawned.len(), 3);
        assert_eq!(report.inhibited.len(), 1);
        assert_eq!(report.inhibited[0].ordinal, 1);
        assert_eq!(report.inhibited[0].reason, "skill-0");
        assert_eq!(report.compiler_only.len(), 1);
        assert_eq!(report.compiler_only[0].ordinal, 4);
        assert_eq!(foundation.game.map_name, "start");
        assert_eq!(foundation.game.presentations().len(), 3);
        // Timer think fires through the scheduler and re-arms.
        foundation.game.step_time(1.0).unwrap();
        assert_eq!(foundation.game.pending_thinks(), 1);
        // Second spawn is refused.
        assert_eq!(
            foundation.spawn_entities(&parsed, &[], "start").unwrap_err(),
            "Q1 map entities already spawned"
        );
    }

    #[test]
    fn foreign_world_reports_unknown() {
        let mut game = Q1EntityServices::default();
        game.foreign_world = true;
        register_foundation_callbacks(&mut game).unwrap();
        let mut foundation = Q1Foundation::new(game);
        let raw = concat!(
            "{\"classname\" \"worldspawn\"}",
            "{\"classname\" \"monster_army\"}",
            "{\"classname\" \"trigger_multiple\"}"
        );
        let parsed = parse_q1_entities(raw).unwrap();
        let report = foundation.spawn_map(&parsed, &[], "id1/maps/x.bsp").unwrap();
        assert_eq!(report.spawned.len(), 2);
        assert_eq!(report.foreign.len(), 1);
        assert_eq!(report.foreign[0].classname, "monster_army");
    }
}
