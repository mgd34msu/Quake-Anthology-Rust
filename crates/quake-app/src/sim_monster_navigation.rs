// NEEDS-LIB-REGISTRATION: add `pub mod sim_monster_navigation;` to lib.rs (Wire step)
// SPDX-License-Identifier: GPL-2.0-or-later
//! Application monster navigation install layer.
//! Port of `src/app/bootstrap/simulation/monster-navigation.ts`
//! (`preloadApplicationMonsterNavigation`, `ApplicationMonsterNavigation`,
//! `install`): MG3 content gate, Q1 source/movement gates, per-actor
//! profile cache keys, prepared-asset graph loading and per-actor route
//! walking with `Mg3PathResult` codes. Real planning reuses the
//! `crate::simulation_misc` `monster_nav_plan`/`monster_nav_plan_over_graph`
//! runtime route over `NavigationRuntime` with detached 8-unit
//! `walkMove` admission (walk/drop/swim only, 2-unit continuity and
//! endpoint tolerance, `seconds = distance / 100`).

use std::collections::HashMap;

use quake_bots::navigation::graph_build::{
    navigation_from_asset, NavAsset, NavMapIdentity, NavigationGraph,
};
use quake_bots::navigation::load::{
    preload_navigation, NavigationResourceStore, PreparedNavigation,
};
use quake_bots::navigation::movement::MovementKind;
use quake_bots::navigation::{MovementFamily, NavigationProfile, TravelMode};
use quake_content::q1_monster_runtime::mg3_path_result;
use quake_contracts::math::{bounds, vec3, Bounds, Vec3};

use crate::bot_objectives::{
    mg3_monster_admitted, mg3_monster_connected, mg3_monster_profile_drop,
    mg3_monster_profile_floor, mg3_monster_profile_step, mg3_requires_q1,
};
use crate::simulation_misc::{
    monster_nav_graph, monster_nav_plan, monster_nav_plan_over_graph, MonsterNavRequest,
    MonsterNavStep, MonsterNavWorld,
};

/// Cache key for one actor (`JSON.stringify([bounds, flags & (1|2)])`).
pub fn monster_nav_cache_key(bounds: Bounds, flags: i32) -> String {
    format!(
        "[{:?},{:?},{:?},{:?},{:?},{:?},{}]",
        bounds.min.x,
        bounds.min.y,
        bounds.min.z,
        bounds.max.x,
        bounds.max.y,
        bounds.max.z,
        flags & 3
    )
}

/// MG3 content gate (`content.split(":")[2] === "mg3"`).
pub fn monster_content_is_mg3(engine_content: &str) -> bool {
    engine_content.split(':').nth(2) == Some("mg3")
}

/// Map identity for `preloadNavigation` (`monster-navigation.ts:26`):
/// name is the requested path, format the decoded world kind and digest
/// the geometry digest.
pub fn monster_nav_map_identity(name: &str, format: &str, digest: &str) -> NavMapIdentity {
    NavMapIdentity {
        name: name.to_string(),
        format: format.to_string(),
        digest: digest.to_string(),
    }
}

/// `NavigationWorld.revision` getter (`monster-navigation.ts:97-99`):
/// simulation time in milliseconds.
pub fn monster_nav_world_revision(time_seconds: f64) -> u32 {
    (time_seconds * 1000.0) as u32
}

/// `forActor` cache key with the removed-actor gate
/// (`monster-navigation.ts:43-44`): `None` bounds means the movement
/// read found no state, so there is no runtime.
pub fn monster_actor_key(bounds: Option<Bounds>, flags: i32) -> Option<String> {
    bounds.map(|value| monster_nav_cache_key(value, flags))
}

/// Early `admit` rejections in TS order (`monster-navigation.ts:71-77`):
/// mode, removed actor, then continuity gap.
pub fn monster_admission_rejection(
    state_present: bool,
    mode: &str,
    gap: f64,
) -> Option<&'static str> {
    if !mg3_monster_admitted(mode) {
        return Some("MG3 path walking cannot execute this traversal");
    }
    if !state_present {
        return Some("Monster was removed");
    }
    if !mg3_monster_connected(gap) {
        return Some("Monster route segments are disconnected");
    }
    None
}

/// Install movement gate: MG3 monsters require Q1 source movement.
pub fn require_q1_movement(movement_kind: &str) -> Result<(), String> {
    if mg3_requires_q1(movement_kind) {
        Ok(())
    } else {
        Err("MG3 monsters require Q1 source movement".to_string())
    }
}

/// Movement kind for the selected provider spelling.
pub fn movement_kind_for(provider_kind: &str) -> Result<MovementKind, String> {
    require_q1_movement(provider_kind)?;
    match provider_kind {
        "q1-quakeworld" => Ok(MovementKind::Q1QuakeWorld),
        _ => Ok(MovementKind::Q1Netquake),
    }
}

/// Per-actor navigation profile (`forActor`): live hull bounds, Q1
/// movement/policy families, walk/drop/swim capabilities, step 18,
/// floor normal 0.7, drop 18, monster mover.
pub fn actor_profile(bounds: Bounds, movement_kind: MovementKind) -> NavigationProfile {
    NavigationProfile {
        shape_bounds: bounds,
        crouched_shape_bounds: None,
        has_crouch: false,
        capabilities: [TravelMode::Walk, TravelMode::Drop, TravelMode::Swim]
            .into_iter()
            .collect(),
        team: None,
        monster: true,
        maximum_step: mg3_monster_profile_step(),
        maximum_drop: mg3_monster_profile_drop(),
        minimum_floor_normal: mg3_monster_profile_floor(),
        movement_family: MovementFamily::Q1,
        policy_family: MovementFamily::Q1,
        movement_kind,
        movement_id: 0,
    }
}

fn vec_distance(a: &Vec3, b: &Vec3) -> f64 {
    let dx = a.x as f64 - b.x as f64;
    let dy = a.y as f64 - b.y as f64;
    let dz = a.z as f64 - b.z as f64;
    (dx * dx + dy * dy + dz * dz).sqrt()
}

fn is_close(a: &Vec3, b: &Vec3) -> bool {
    vec_distance(a, b) <= 1.0
}

/// Canonical monster hull when no live body bounds are supplied.
pub fn canonical_monster_bounds() -> Bounds {
    bounds(vec3(-16.0, -16.0, -24.0), vec3(16.0, 16.0, 0.0))
}

/// One cached route (`Mg3MonsterNavigation` path).
#[derive(Clone, Debug, PartialEq)]
pub struct CachedRoute {
    pub goal: Vec3,
    pub points: Vec<Vec3>,
    pub cursor: usize,
    pub generation: i64,
}

/// `ApplicationMonsterNavigation` (`monster-navigation.ts`): preloaded
/// prepared asset + map identity, per-hull graph cache, per-actor route
/// cache and the `registerMg3MonsterNavigation` duplicate-install guard.
pub struct ApplicationMonsterNavigation {
    map: NavMapIdentity,
    prepared: PreparedNavigation,
    installed: bool,
    graphs: HashMap<String, NavigationGraph>,
    paths: HashMap<u64, CachedRoute>,
    actor_keys: HashMap<u64, String>,
    generation: i64,
}

impl ApplicationMonsterNavigation {
    /// `preloadApplicationMonsterNavigation`: returns `None` for non-MG3
    /// engine content; otherwise preloads the navigation asset.
    pub fn preload(
        store: &dyn NavigationResourceStore,
        map: NavMapIdentity,
        map_bytes: &[u8],
        navigation_content: Option<&str>,
        engine_content: &str,
    ) -> Result<Option<Self>, String> {
        if !monster_content_is_mg3(engine_content) {
            return Ok(None);
        }
        let prepared = preload_navigation(store, &map, map_bytes, navigation_content)?;
        Ok(Some(Self {
            map,
            prepared,
            installed: false,
            graphs: HashMap::new(),
            paths: HashMap::new(),
            actor_keys: HashMap::new(),
            generation: 0,
        }))
    }

    /// Test-free constructor over an explicit prepared value.
    pub fn from_prepared(map: NavMapIdentity, prepared: PreparedNavigation) -> Self {
        Self {
            map,
            prepared,
            installed: false,
            graphs: HashMap::new(),
            paths: HashMap::new(),
            actor_keys: HashMap::new(),
            generation: 0,
        }
    }

    pub fn map(&self) -> &NavMapIdentity {
        &self.map
    }

    pub fn prepared(&self) -> &PreparedNavigation {
        &self.prepared
    }

    pub fn graph_count(&self) -> usize {
        self.graphs.len()
    }

    pub fn cached_graph(&self, key: &str) -> Option<&NavigationGraph> {
        self.graphs.get(key)
    }

    /// `install(simulation, movement)`: no Q1 source means no MG3
    /// monsters and nothing to install; otherwise the selected movement
    /// must be Q1. Duplicate install errors like the content registry.
    pub fn install(&mut self, source_present: bool, movement_kind: &str) -> Result<(), String> {
        if !source_present {
            return Ok(());
        }
        require_q1_movement(movement_kind)?;
        if self.installed {
            return Err("MG3 monster navigation is already registered".to_string());
        }
        self.installed = true;
        Ok(())
    }

    pub fn is_installed(&self) -> bool {
        self.installed
    }

    /// Graph for one hull key, loaded from the prepared asset via
    /// `navigation_from_asset` over an open-space topology world (the
    /// TS `model 0` topology target stand-in). Missing assets fall back
    /// to `None` so callers plan over the standalone synthetic graph.
    pub fn graph_for(&mut self, key: &str, profile: &NavigationProfile) -> Option<NavigationGraph> {
        if let Some(graph) = self.graphs.get(key) {
            return Some(graph.clone());
        }
        let world = MonsterNavWorld::new(vec3(0.0, 0.0, 0.0), profile.shape_bounds);
        let graph = match &self.prepared.asset {
            Some(quake_bots::navigation::load::PreparedAsset::Aas(aas)) => {
                let asset = NavAsset::Aas(aas);
                navigation_from_asset(
                    &asset,
                    profile,
                    &world as &dyn quake_bots::navigation::graph_build::NavWorld,
                )
                .ok()?
            }
            Some(quake_bots::navigation::load::PreparedAsset::Kex(kex)) => {
                let asset = NavAsset::Kex(kex);
                navigation_from_asset(
                    &asset,
                    profile,
                    &world as &dyn quake_bots::navigation::graph_build::NavWorld,
                )
                .ok()?
            }
            None => return None,
        };
        self.graphs.insert(key.to_string(), graph.clone());
        Some(graph)
    }

    /// Plan one route for an actor hull. Prefers the prepared-asset
    /// graph for the hull key; falls back to the standalone
    /// `monster_nav_plan` synthetic planning when no map graph loads.
    pub fn plan_for(
        &mut self,
        bounds: Bounds,
        flags: i32,
        movement_kind: MovementKind,
        from: Vec3,
        to: Vec3,
        mode: &str,
    ) -> Result<Vec<MonsterNavStep>, String> {
        let key = monster_nav_cache_key(bounds, flags);
        let profile = actor_profile(bounds, movement_kind);
        if let Some(graph) = self.graph_for(&key, &profile) {
            let request = MonsterNavRequest {
                from,
                to,
                mode: mode.to_string(),
                maximum_step: mg3_monster_profile_step(),
                maximum_searches: 1,
            };
            return monster_nav_plan_over_graph(&request, graph);
        }
        let request = if mode == "walk" {
            MonsterNavRequest::walk(from, to)
        } else {
            MonsterNavRequest::walk(from, to).with_mode(mode.to_string())
        };
        monster_nav_plan(&request)
    }

    /// `Mg3MonsterNavigation.walk` (`ai/path.ts`): cached route with
    /// goal-distance invalidation; `blocked` reports a failed source
    /// `walkMove` commit. Returns a `Mg3PathResult` code.
    pub fn walk_monster(
        &mut self,
        actor: u64,
        bounds: Bounds,
        flags: i32,
        movement_kind: MovementKind,
        origin: Vec3,
        goal: Vec3,
        distance: f64,
        blocked: bool,
    ) -> i32 {
        if is_close(&goal, &origin) {
            self.paths.remove(&actor);
            self.actor_keys.remove(&actor);
            return mg3_path_result::REACHED_GOAL;
        }
        let current_key = monster_nav_cache_key(bounds, flags);
        let hull_changed = self
            .actor_keys
            .get(&actor)
            .map(|stored| stored != &current_key)
            .unwrap_or(false);
        let needs_plan = match self.paths.get(&actor) {
            None => true,
            Some(path) => {
                vec_distance(&goal, &path.goal) > 1.0
                    || path.cursor >= path.points.len()
                    || hull_changed
                    || !Self::route_still_valid(path, "walk")
            }
        };
        if needs_plan {
            match self.plan_for(bounds, flags, movement_kind, origin, goal, "walk") {
                Ok(steps) => {
                    self.generation += 1;
                    let points: Vec<Vec3> = steps.into_iter().map(|step| step.point).collect();
                    if points.is_empty() {
                        self.paths.remove(&actor);
                        self.actor_keys.remove(&actor);
                        return mg3_path_result::ERROR;
                    }
                    self.paths.insert(
                        actor,
                        CachedRoute {
                            goal,
                            points,
                            cursor: 0,
                            generation: self.generation,
                        },
                    );
                    self.actor_keys.insert(actor, current_key);
                }
                Err(_) => {
                    self.paths.remove(&actor);
                    self.actor_keys.remove(&actor);
                    return mg3_path_result::ERROR;
                }
            }
        }
        let path = self.paths.get_mut(&actor).expect("path just inserted");
        while path.cursor < path.points.len() && is_close(&path.points[path.cursor], &origin) {
            path.cursor += 1;
        }
        if path.cursor >= path.points.len() {
            self.paths.remove(&actor);
            self.actor_keys.remove(&actor);
            return mg3_path_result::REACHED_PATH_END;
        }
        let next = path.points[path.cursor];
        let dx = next.x as f64 - origin.x as f64;
        let dy = next.y as f64 - origin.y as f64;
        let horizontal = (dx * dx + dy * dy).sqrt();
        let step = distance.abs().min(horizontal);
        if step == 0.0 || blocked {
            self.paths.remove(&actor);
            self.actor_keys.remove(&actor);
            return mg3_path_result::MOVE_BLOCKED;
        }
        mg3_path_result::IN_PROGRESS
    }

    /// Drop one actor's cached route (`onRelease`).
    pub fn release(&mut self, actor: u64) {
        self.paths.remove(&actor);
        self.actor_keys.remove(&actor);
    }

    pub fn path_count(&self) -> usize {
        self.paths.len()
    }

    /// Checkpoint capture: sorted (actor, goal, cursor, generation) rows.
    pub fn capture(&self) -> Vec<(u64, Vec3, usize, i64)> {
        let mut rows: Vec<(u64, Vec3, usize, i64)> = self
            .paths
            .iter()
            .map(|(actor, path)| (*actor, path.goal, path.cursor, path.generation))
            .collect();
        rows.sort_by_key(|(actor, _, _, _)| *actor);
        rows
    }

    /// Checkpoint restore with the TS cursor-vs-route check.
    pub fn restore(&mut self, rows: Vec<(u64, Vec3, usize, i64, Vec<Vec3>)>) -> Result<(), String> {
        for (actor, goal, cursor, generation, points) in rows {
            if cursor > points.len() {
                return Err("navigation cursor exceeds route".to_string());
            }
            self.paths.insert(
                actor,
                CachedRoute {
                    goal,
                    points,
                    cursor,
                    generation,
                },
            );
            self.actor_keys.remove(&actor);
        }
        Ok(())
    }

    /// Route-still-valid gate used by `walk`: admitted mode and finite
    /// endpoints (mirrors the `runtime.routeStillValid` leg without a
    /// world revision in the shell).
    pub fn route_still_valid(route: &CachedRoute, mode: &str) -> bool {
        mg3_monster_admitted(mode)
            && route
                .points
                .iter()
                .all(|point| point.x.is_finite() && point.y.is_finite() && point.z.is_finite())
    }
}

/// Synthetic fallback graph for one request (delegates to
/// `monster_nav_graph` over the actor profile).
pub fn fallback_graph(
    bounds: Bounds,
    movement_kind: MovementKind,
    from: Vec3,
    to: Vec3,
    mode: TravelMode,
) -> NavigationGraph {
    monster_nav_graph(from, to, actor_profile(bounds, movement_kind), mode)
}

/// Admission continuity gate (`mg3_monster_connected` over the gap).
pub fn route_connected(gap: f64) -> bool {
    mg3_monster_connected(gap)
}
