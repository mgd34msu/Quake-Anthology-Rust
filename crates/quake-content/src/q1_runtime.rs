// SPDX-License-Identifier: GPL-2.0-or-later
//! NEEDS-LIB-REGISTRATION: add `pub mod q1_runtime;` to lib.rs (orchestrator step).
//! Q1 foundation runtime: `Q1Foundation` map spawning (`runtime.ts`):
//! skill/deathmatch inhibition, `info_null` compiler-only skips,
//! inline-model bounds expansion, monster admission hooks, the spawn
//! report, and door linking through the mover-domain seam.

use std::sync::Arc;

use crate::q1_entity_services::Q1EntityServices;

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

/// Monster admission hook supplied by authored-family compositions.
pub type Q1MonsterAdmission =
    Arc<dyn Fn(&mut Q1EntityServices, u64, &quake_formats::Q1Entity) -> Result<(), String>>;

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
    pub monster_admission: Option<Q1MonsterAdmission>,
}

impl Q1Foundation {
    pub fn new(game: Q1EntityServices) -> Q1Foundation {
        Q1Foundation {
            game,
            monster_admission: None,
        }
    }

    fn spawn_entities_inner(
        &mut self,
        entities: &[quake_formats::Q1Entity],
        model_bounds: &[([f64; 3], [f64; 3])],
        map_name: &str,
    ) -> Result<Q1SpawnReport, String> {
        if !self.game.entities.is_empty() {
            return Err("Q1 map entities already spawned".to_string());
        }
        self.game.map_name = map_name.to_string();
        self.game.next_dynamic_slot = self.game.max_clients + entities.len() as u32;
        self.game.precaches.begin_world(
            &format!("maps/{map_name}.bsp"),
            model_bounds.len().saturating_sub(1),
        );
        let mut report = Q1SpawnReport::default();
        for (ordinal, source) in entities.iter().enumerate() {
            let classname = quake_formats::q1_entity_value(source, "classname")
                .unwrap_or_default()
                .to_string();
            let flags = source
                .properties
                .iter()
                .rfind(|p| p.key == "spawnflags")
                .map(|p| p.value.parse::<f64>().unwrap_or(0.0))
                .unwrap_or(0.0);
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
            linker(&mut self.game);
        }
        self.game.precaches.freeze();
        Ok(report)
    }

    /// Spawn a parsed entity list against authored model bounds.
    pub fn spawn_entities(
        &mut self,
        entities: &[quake_formats::Q1Entity],
        model_bounds: &[([f64; 3], [f64; 3])],
        map_name: &str,
    ) -> Result<Q1SpawnReport, String> {
        self.spawn_entities_inner(entities, model_bounds, map_name)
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
        self.spawn_entities_inner(entities, model_bounds, &map_name)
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
