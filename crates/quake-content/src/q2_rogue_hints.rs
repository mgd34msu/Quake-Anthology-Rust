// SPDX-License-Identifier: GPL-2.0-or-later
//! Rogue hint pathing.
//! Port of `src/content/q2/missionpacks/monsters/hints.ts`
//! (`monstersHintPathInitData`): hint chain constants and
//! next-node checks.
//!
//! Live layer (`Q2RogueHints`): spawn application plan, touch
//! callback registration, `finalize` chain building (called once
//! after all authored entities exist), the `run` / `checkLost` /
//! `stop` hook legs the director host drives via
//! `run_hint_path` / `check_lost_hint_path` (and
//! `stop_hint_path` for `stop`), and the `touch` advance with
//! its host-scheduled think reschedule. Host effects with no seam
//! (entity writes, `game.move` / `game.solid` / `game.show`,
//! traces, `moveToGoal`, body reads) stay behind the returned
//! plans / closure seams below; this module never fakes them.

/// Hint endpoint marker.
pub const HINT_ENDPOINT: i64 = 1;

/// Maximum hint chains.
pub const MAX_HINT_CHAINS: i64 = 100;

/// Hold-forever timestamp (BigInt max / 1000).
pub fn hold_forever() -> f64 {
    9223372036854775.0
}

/// Hint chain entry.
#[derive(Clone, Debug, PartialEq)]
pub struct HintNode {
    pub chain: i64,
    pub next: Option<(u32, u32)>,
}

/// Touch callback name (`Q2RogueHints::callbacks`:
/// `touch: { hint_path_touch }`).
pub const HINT_PATH_TOUCH: &str = "hint_path_touch";
/// Spawn bounds half-extent (`move` with `±8`).
pub const HINT_SPAWN_HALF_EXTENT: f64 = 8.0;
/// Spawn bounds (`game.move` with bounds `±8`).
pub const HINT_SPAWN_BOUNDS: ([f64; 3], [f64; 3]) = ([-8.0, -8.0, -8.0], [8.0, 8.0, 8.0]);
/// Server-flag bit set on admitted spawns (`serverFlags |= 1`).
pub const HINT_SERVER_FLAGS_OR: i32 = 1;
/// Solid kind on admitted spawns (`game.solid(entity, "trigger")`).
pub const HINT_SOLID: &str = "trigger";

/// `monstersHintPathInitData` chain lookup: the chain at `index`
/// must have an entry and no endpoint shortcut.
pub fn hint_chain(steps: &[HintNode], index: usize) -> Option<i64> {
    steps.get(index).map(|node| node.chain)
}

/// Hint step maximum.
pub fn check_step(step: i64) -> Result<i64, String> {
    if !(0..MAX_HINT_CHAINS).contains(&step) {
        return Err("invalid hint step".to_string());
    }
    Ok(step)
}

// ---------------------------------------------------------------------------
// Hint-path graph (`missionpacks/monsters/hints.ts` `Q2RogueHints`).
//
// Real pathing hooks (`check`/`checkLost`/`go`/`stop`/`run`/`touch`),
// `finalize` chain building, `findStart`/`otherEnd` and checkpointing.
// World traces (`visible`, `visibleFrom`), `moveToGoal`/`foundTarget`/
// `huntTarget`/`stand`/`findTarget` and `game.schedule` stay host-bound:
// the graph returns pause/go/stop/run decisions the host applies.
// ---------------------------------------------------------------------------

use std::collections::{HashMap, HashSet};

/// Live hint actor (`ActorId`).
pub type ActorId = (u32, u32);
/// Live vector (`Vec3`).
pub type Vec3 = [f64; 3];
/// `MASK_OPAQUE` (`1 | 8 | 16`).
pub const MASK_OPAQUE: i32 = 1 | 8 | 16;
/// Monster/target node radius (`512`).
pub const HINT_RADIUS: f64 = 512.0;
/// Destination gate (`< 10000000`).
pub const HINT_DESTINATION_GATE: f64 = 10000000.0;
/// `checkLost` trail window (`trailTime + 5`).
pub const HINT_TRAIL_WINDOW: f64 = 5.0;
/// `checkLost` retry window (`lastTime + 10`).
pub const HINT_RETRY_WINDOW: f64 = 10.0;
/// Stand pause in classic mode (`now + 100000000`).
pub const HINT_CLASSIC_PAUSE: f64 = 100000000.0;

fn hint_subtract(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn hint_length(a: Vec3) -> f64 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}
fn hint_distance(a: Vec3, b: Vec3) -> f64 {
    hint_length(hint_subtract(a, b))
}

/// Minimal `hint_path` entity view (`Q2Entity` + body origin).
#[derive(Clone, Debug, PartialEq)]
pub struct HintEntity {
    pub actor: ActorId,
    pub classname: String,
    pub spawnflags: i64,
    pub target: String,
    pub targetname: String,
    pub origin: Vec3,
}

impl HintEntity {
    /// Diagnostic origin (`${x} ${y} ${z}`).
    pub fn position(&self) -> String {
        format!("{} {} {}", self.origin[0], self.origin[1], self.origin[2])
    }
    pub fn is_endpoint(&self) -> bool {
        (self.spawnflags & HINT_ENDPOINT) != 0
    }
}

/// `spawn` admission (`hints.ts` `spawn`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HintSpawn {
    Skip,
    Remove,
    RemoveWithDiagnostic,
    Admit,
}

/// `spawn`: only `hint_path` is considered; deathmatch removes; an
/// unlinked path (both names empty) is diagnosed and removed; otherwise
/// the path is admitted (bounds ±8, trigger solid, hidden).
pub fn hint_spawn_admits(
    classname: &str,
    deathmatch: bool,
    target: &str,
    targetname: &str,
) -> HintSpawn {
    if classname != "hint_path" {
        return HintSpawn::Skip;
    }
    if deathmatch {
        return HintSpawn::Remove;
    }
    if target.is_empty() && targetname.is_empty() {
        return HintSpawn::RemoveWithDiagnostic;
    }
    HintSpawn::Admit
}

/// Unlinked-spawn diagnostic (`spawn`):
/// `` `unlinked hint_path at ${origin}` `` (the host reports it
/// and removes the entity).
pub fn unlinked_hint_path_diagnostic(entity: &HintEntity) -> String {
    format!("unlinked hint_path at {}", entity.position())
}

/// `spawn` host-application plan for an admitted `hint_path`:
/// insert the `{-1, null}` node, bind the touch callback, set the
/// server bit, hide, move with `±8` bounds, `solid "trigger"`,
/// and show. The host applies the entity writes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HintSpawnPlan {
    pub touch: &'static str,
    pub server_flags_or: i32,
    pub visible: bool,
    pub bounds_min: [f64; 3],
    pub bounds_max: [f64; 3],
    pub solid: &'static str,
    pub show: bool,
}

/// Build the [`HintSpawnPlan`] for the [`HintSpawn::Admit`] leg.
pub fn hint_spawn_plan() -> HintSpawnPlan {
    HintSpawnPlan {
        touch: HINT_PATH_TOUCH,
        server_flags_or: HINT_SERVER_FLAGS_OR,
        visible: false,
        bounds_min: HINT_SPAWN_BOUNDS.0,
        bounds_max: HINT_SPAWN_BOUNDS.1,
        solid: HINT_SOLID,
        show: true,
    }
}

/// Register the live touch callback (`callbacks`:
/// `touch: { hint_path_touch }`) over the live seam. The host
/// routes `hint_path_touch` contacts to [`HintGraph::hint_touch`]
/// with the contacting monster as context.
pub fn register_live(
    registry: &mut crate::q2_live_callbacks::Q2LiveCallbacks,
) -> Result<(), String> {
    registry.register_family(
        crate::q2_callbacks::CallbackFamily::Touch,
        &[(HINT_PATH_TOUCH, HINT_PATH_TOUCH)],
    )
}

/// `finalize` result (`Q2HintPathInitialization`).
#[derive(Clone, Debug, PartialEq)]
pub struct HintInit {
    pub present: bool,
    pub chains: usize,
    pub issues: Vec<String>,
}

/// `Q2RogueHints` pathing graph: starts, node links, pursuer goals.
#[derive(Debug, Default)]
pub struct HintGraph {
    present: bool,
    starts: Vec<ActorId>,
    nodes: HashMap<ActorId, HintNode>,
    pursuers: HashMap<ActorId, HintMonster>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct HintMonster {
    goal: Option<ActorId>,
    last_time: f64,
}

/// `go` spec (`hints.ts` `go`): ideal yaw toward the point, goal /
/// move target, and the monster flags the host applies.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HintGo {
    pub ideal_yaw: f64,
    pub goal: ActorId,
    pub move_target: ActorId,
    pub search_time: f64,
}

/// Full `go` host effects (`hints.ts` `go`): the `HintGo` fields
/// plus the monster flags `go` writes, which the host applies
/// before running the monster think (`context.run()`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HintGoEffects {
    pub ideal_yaw: f64,
    pub goal: ActorId,
    pub move_target: ActorId,
    pub pause_time: f64,
    pub hint_path: bool,
    pub sound_target: Option<ActorId>,
    pub pursuit_last_seen: bool,
    pub pursue_next: bool,
    pub pursue_temporary: bool,
    pub search_time: f64,
}

/// Expand a [`HintGo`] to its [`HintGoEffects`] (`pauseTime = 0`,
/// `hintPath = true`, `soundTarget = null`,
/// `pursuitLastSeen / pursueNext / pursueTemporary = false`).
pub fn hint_go_effects(go: &HintGo) -> HintGoEffects {
    HintGoEffects {
        ideal_yaw: go.ideal_yaw,
        goal: go.goal,
        move_target: go.move_target,
        pause_time: 0.0,
        hint_path: true,
        sound_target: None,
        pursuit_last_seen: false,
        pursue_next: false,
        pursue_temporary: false,
        search_time: go.search_time,
    }
}

/// `stop` decision (`hints.ts` `stop`): found-target, hunt-target, or
/// stand with the classic / hold-forever pause.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HintStop {
    FoundTarget,
    HuntTarget,
    Stand { pause_time: f64 },
}

/// `run` decision (`hints.ts` `run`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HintRun {
    NotHint,
    Moved,
    Stopped(Option<HintStop>),
    FoundTargetCoop,
}

/// `touch` decision (`hints.ts` `touch`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HintTouch {
    Ignore,
    Stop(Option<HintStop>),
    Go { go: HintGo, reschedule: Option<f64> },
}

impl HintGraph {
    /// Empty graph.
    pub fn new() -> Self {
        Self::default()
    }
    pub fn is_present(&self) -> bool {
        self.present
    }
    pub fn starts(&self) -> &[ActorId] {
        &self.starts
    }
    pub fn node(&self, actor: ActorId) -> Option<&HintNode> {
        self.nodes.get(&actor)
    }
    pub fn pursuer_goal(&self, monster: ActorId) -> Option<Option<ActorId>> {
        self.pursuers.get(&monster).map(|state| state.goal)
    }
    pub fn pursuer_last_time(&self, monster: ActorId) -> Option<f64> {
        self.pursuers.get(&monster).map(|state| state.last_time)
    }
    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    fn pursuer(&mut self, monster: ActorId) -> &mut HintMonster {
        self.pursuers.entry(monster).or_insert(HintMonster {
            goal: None,
            last_time: 0.0,
        })
    }

    /// `finalize`: build chains over `hint_path` entities sorted by
    /// actor slot. `targets(name)` resolves entities whose `targetname`
    /// equals `name` (the outgoing `target` link). Reports endpoint,
    /// forked and circular issues exactly as TS does (including the
    /// `starts.length` in the message).
    pub fn finalize(&mut self, entities: &[HintEntity]) -> HintInit {
        self.starts.clear();
        self.nodes.clear();
        let mut hints: Vec<HintEntity> = entities
            .iter()
            .filter(|entity| entity.classname == "hint_path")
            .cloned()
            .collect();
        hints.sort_by_key(|entity| entity.actor.0);
        self.present = !hints.is_empty();
        let mut issues: Vec<String> = Vec::new();
        for hint in &hints {
            self.nodes.insert(
                hint.actor,
                HintNode {
                    chain: -1,
                    next: None,
                },
            );
            if !hint.is_endpoint() || hint.target.is_empty() {
                continue;
            }
            if !hint.targetname.is_empty() {
                let message = format!(
                    "Hint path at {} marked as endpoint with both target ({}) and targetname ({})",
                    hint.position(),
                    hint.target,
                    hint.targetname
                );
                issues.push(message);
            } else if (self.starts.len() as i64) < MAX_HINT_CHAINS {
                self.starts.push(hint.actor);
            }
        }
        let by_actor: HashMap<ActorId, &HintEntity> =
            hints.iter().map(|hint| (hint.actor, hint)).collect();
        let by_targetname = |name: &str| -> Vec<ActorId> {
            let mut matches: Vec<ActorId> = hints
                .iter()
                .filter(|hint| hint.targetname == name)
                .map(|hint| hint.actor)
                .collect();
            matches.sort();
            matches
        };
        for (chain, actor) in self.starts.clone().iter().enumerate() {
            let Some(start) = by_actor.get(actor) else {
                continue;
            };
            let root = HintNode {
                chain: chain as i64,
                next: None,
            };
            self.nodes.insert(*actor, root);
            let mut current = (*start).clone();
            let mut visited: HashSet<ActorId> = HashSet::from([*actor]);
            while !current.target.is_empty() {
                let matches = by_targetname(&current.target);
                if matches.len() > 1 {
                    issues.push(format!(
                        "Forked hint path at {} detected for chain {}, target {}",
                        current.position(),
                        self.starts.len(),
                        current.target
                    ));
                    if let Some(node) = self.nodes.get_mut(actor) {
                        node.next = None;
                    }
                    break;
                }
                let Some(next_actor) = matches.first().copied() else {
                    break;
                };
                let previous = self.nodes.get(&next_actor);
                if visited.contains(&next_actor)
                    || matches!(previous, Some(node) if node.next.is_some())
                {
                    let next = by_actor.get(&next_actor);
                    let position = next.map(|hint| hint.position()).unwrap_or_default();
                    let targetname = next.map(|hint| hint.targetname.clone()).unwrap_or_default();
                    issues.push(format!(
                        "Circular hint path at {} detected for chain {}, targetname {}",
                        position,
                        self.starts.len(),
                        targetname
                    ));
                    if let Some(node) = self.nodes.get_mut(actor) {
                        node.next = None;
                    }
                    break;
                }
                let next = by_actor.get(&next_actor);
                if let Some(node) = self.nodes.get_mut(&current.actor) {
                    node.next = Some(next_actor);
                }
                self.nodes.insert(
                    next_actor,
                    HintNode {
                        chain: chain as i64,
                        next: None,
                    },
                );
                visited.insert(next_actor);
                let Some(next_hint) = next else {
                    break;
                };
                current = (*next_hint).clone();
            }
        }
        HintInit {
            present: self.present,
            chains: self.starts.len(),
            issues,
        }
    }

    /// `chain` actor walk (node links only, cycle-safe).
    pub fn chain_actors(&self, start: ActorId) -> Vec<ActorId> {
        let mut result = Vec::new();
        let mut visited: HashSet<ActorId> = HashSet::new();
        let mut actor = Some(start);
        while let Some(current) = actor {
            if !visited.insert(current) {
                break;
            }
            result.push(current);
            actor = self.nodes.get(&current).and_then(|node| node.next);
        }
        result
    }

    /// `chain` entities: the TS walk also stops at a missing entity.
    pub fn chain_entities(&self, start: ActorId, entities: &[HintEntity]) -> Vec<HintEntity> {
        let by_actor: HashMap<ActorId, &HintEntity> = entities
            .iter()
            .map(|entity| (entity.actor, entity))
            .collect();
        let mut result = Vec::new();
        let mut visited: HashSet<ActorId> = HashSet::new();
        let mut actor = Some(start);
        while let Some(current) = actor {
            if !visited.insert(current) {
                break;
            }
            let Some(entity) = by_actor.get(&current) else {
                break;
            };
            result.push((*entity).clone());
            actor = self.nodes.get(&current).and_then(|node| node.next);
        }
        result
    }

    /// `findStart` (and `otherEnd`, which has this same body): walk the
    /// `target` / `targetname` links from `entity` and return the
    /// endpoint reached, or `None` on a cycle / non-endpoint.
    pub fn find_start(&self, entity: &HintEntity, entities: &[HintEntity]) -> Option<ActorId> {
        let forward = !entity.target.is_empty();
        let by_targetname = |name: &str| -> Vec<HintEntity> {
            let mut matches: Vec<HintEntity> = entities
                .iter()
                .filter(|hint| hint.targetname == name)
                .cloned()
                .collect();
            matches.sort_by_key(|hint| hint.actor.0);
            matches
        };
        let by_target = |name: &str| -> Vec<HintEntity> {
            let mut matches: Vec<HintEntity> = entities
                .iter()
                .filter(|hint| hint.target == name)
                .cloned()
                .collect();
            matches.sort_by_key(|hint| hint.actor.0);
            matches
        };
        let mut current = entity.clone();
        let mut visited: HashSet<ActorId> = HashSet::from([entity.actor]);
        let mut last: Option<HintEntity> = None;
        loop {
            let name = if forward {
                current.target.clone()
            } else {
                current.targetname.clone()
            };
            if name.is_empty() {
                break;
            }
            let next = if forward {
                by_targetname(&name).into_iter().next()
            } else {
                by_target(&name).into_iter().next()
            };
            let Some(next) = next else {
                break;
            };
            if visited.contains(&next.actor) {
                return None;
            }
            visited.insert(next.actor);
            last = Some(current.clone());
            current = next;
        }
        match last {
            Some(last) if last.is_endpoint() => Some(last.actor),
            _ => None,
        }
    }

    /// `otherEnd` (`findStart` body).
    pub fn other_end(&self, entity: &HintEntity, entities: &[HintEntity]) -> Option<ActorId> {
        self.find_start(entity, entities)
    }

    /// `visibleFrom` fraction gate (`MASK_OPAQUE` trace fraction).
    pub fn visible_from_fraction(fraction: f64) -> bool {
        fraction == 1.0
    }

    /// `go` ideal yaw toward `point` from `from`.
    pub fn go_ideal_yaw(from: Vec3, point: Vec3) -> f64 {
        crate::q2_rerelease_common::native_ai_yaw(hint_subtract(point, from))
    }

    fn go(&mut self, _monster: ActorId, point: &HintEntity, from: Vec3, now: f64) -> HintGo {
        let ideal_yaw = Self::go_ideal_yaw(from, point.origin);
        // TS `go` never writes the pursuer `goal` (only `check`
        // sets it to the destination before calling `go` with the
        // chain start; `touch` only advances to the next node).
        HintGo {
            ideal_yaw,
            goal: point.actor,
            move_target: point.actor,
            search_time: now,
        }
    }

    /// `check`: pick the last eligible monster node and the last
    /// destination on its chain (native source order, never the
    /// closest). Streams `visible` / `visibleFrom` as closures so the
    /// host supplies the traces. Returns the `go` spec on success.
    #[allow(clippy::too_many_arguments)]
    pub fn hint_check(
        &mut self,
        entities: &[HintEntity],
        monster: ActorId,
        enemy: Option<ActorId>,
        monster_origin: Vec3,
        enemy_origin: Option<Vec3>,
        stand_ground: bool,
        classname: &str,
        rerelease: bool,
        pathing: bool,
        now: f64,
        visible: &impl Fn(ActorId) -> bool,
        visible_from: &impl Fn(ActorId) -> bool,
    ) -> Option<HintGo> {
        if !self.present
            || enemy.is_none()
            || stand_ground
            || classname == "monster_turret"
            || (rerelease && pathing)
        {
            return None;
        }
        let enemy_origin = enemy_origin?;
        let all: Vec<HintEntity> = self
            .starts
            .clone()
            .iter()
            .flat_map(|start| self.chain_entities(*start, entities))
            .collect();
        let monster_nodes: Vec<HintEntity> = all
            .iter()
            .filter(|node| {
                hint_distance(monster_origin, node.origin) <= HINT_RADIUS && visible(node.actor)
            })
            .cloned()
            .collect();
        // TS `Set(map(node => nodes.get(...)?.chain))` keeps an absent
        // member; `-1` is that member here (`unwrap_or(-1)` on both sides).
        let represented: HashSet<i64> = monster_nodes
            .iter()
            .map(|node| {
                self.nodes
                    .get(&node.actor)
                    .map(|entry| entry.chain)
                    .unwrap_or(-1)
            })
            .collect();
        let target_nodes: Vec<HintEntity> = all
            .iter()
            .filter(|node| {
                represented.contains(
                    &self
                        .nodes
                        .get(&node.actor)
                        .map(|entry| entry.chain)
                        .unwrap_or(-1),
                ) && hint_distance(enemy_origin, node.origin) <= HINT_RADIUS
                    && visible_from(node.actor)
            })
            .cloned()
            .collect();
        if target_nodes.is_empty() {
            return None;
        }
        let target_chains: HashSet<i64> = target_nodes
            .iter()
            .map(|node| {
                self.nodes
                    .get(&node.actor)
                    .map(|entry| entry.chain)
                    .unwrap_or(-1)
            })
            .collect();
        // Native order: the last eligible source wins (TS never updates
        // `closest_range` in either loop).
        let mut start: Option<HintEntity> = None;
        for node in &monster_nodes {
            let chain = self
                .nodes
                .get(&node.actor)
                .map(|entry| entry.chain)
                .unwrap_or(-1);
            if target_chains.contains(&chain) {
                start = Some(node.clone());
            }
        }
        let start = start?;
        let chain = self
            .nodes
            .get(&start.actor)
            .map(|node| node.chain)
            .unwrap_or(-1);
        let mut destination: Option<HintEntity> = None;
        for node in &target_nodes {
            if self
                .nodes
                .get(&node.actor)
                .map(|entry| entry.chain)
                .unwrap_or(-1)
                == chain
                && hint_distance(monster_origin, node.origin) < HINT_DESTINATION_GATE
            {
                destination = Some(node.clone());
            }
        }
        let destination = destination?;
        self.pursuer(monster).goal = Some(destination.actor);
        Some(self.go(monster, &start, monster_origin, now))
    }

    /// `checkLost`: trail/retry windows gate a `check` retry; the
    /// retry stamps `lastTime` before re-checking.
    #[allow(clippy::too_many_arguments)]
    pub fn check_lost(
        &mut self,
        entities: &[HintEntity],
        monster: ActorId,
        trail_time: f64,
        now: f64,
        enemy: Option<ActorId>,
        monster_origin: Vec3,
        enemy_origin: Option<Vec3>,
        stand_ground: bool,
        classname: &str,
        rerelease: bool,
        pathing: bool,
        visible: &impl Fn(ActorId) -> bool,
        visible_from: &impl Fn(ActorId) -> bool,
    ) -> Option<HintGo> {
        // TS `checkLost` calls `source()` first, which creates the
        // pursuer entry even when the gate below fails.
        let last_time = self.pursuer(monster).last_time;
        if trail_time + HINT_TRAIL_WINDOW > now || last_time + HINT_RETRY_WINDOW > now {
            return None;
        }
        self.pursuer(monster).last_time = now;
        self.hint_check(
            entities,
            monster,
            enemy,
            monster_origin,
            enemy_origin,
            stand_ground,
            classname,
            rerelease,
            pathing,
            now,
            visible,
            visible_from,
        )
    }

    /// `stop`: clear the goal, stamp `lastTime`, and branch to
    /// found-target / hunt-target / stand.
    pub fn hint_stop(
        &mut self,
        monster: ActorId,
        enemy: Option<ActorId>,
        enemy_live: bool,
        enemy_health: f64,
        visible: bool,
        now: f64,
        classic: bool,
    ) -> HintStop {
        // TS `stop` calls `source()` first, which creates the entry;
        // the stamp must survive for `checkLost` gating and `capture`.
        let state = self.pursuer(monster);
        state.last_time = now;
        state.goal = None;
        if enemy.is_some() && enemy_live && enemy_health >= 1.0 {
            if visible {
                HintStop::FoundTarget
            } else {
                HintStop::HuntTarget
            }
        } else {
            let pause_time = if classic {
                now + HINT_CLASSIC_PAUSE
            } else {
                hold_forever()
            };
            HintStop::Stand { pause_time }
        }
    }

    /// `run`: host runs `moveToGoal` first; this is the decision tail
    /// (dead enemy / `player_noise` unwrap / visible stop / coop
    /// re-acquire). `stop` paths stamp the graph as TS `stop` does.
    /// `visible_real` is `visible(context, realEnemy)` (the run gate);
    /// `stop_visible` is `visible(context)` for `stop` (the `enemy`
    /// default, which differs under `player_noise`).
    #[allow(clippy::too_many_arguments)]
    pub fn hint_run(
        &mut self,
        monster: ActorId,
        hint_path: bool,
        actor_live: bool,
        enemy: Option<ActorId>,
        enemy_live: bool,
        target_classname: Option<&str>,
        target_owner: Option<ActorId>,
        visible_real: bool,
        stop_visible: bool,
        coop: bool,
        now: f64,
        classic: bool,
        enemy_health: f64,
    ) -> HintRun {
        if !hint_path {
            return HintRun::NotHint;
        }
        if !actor_live {
            return HintRun::Moved;
        }
        if enemy.is_none() || !enemy_live {
            let stop = self.hint_stop(
                monster,
                enemy,
                enemy_live,
                enemy_health,
                stop_visible,
                now,
                classic,
            );
            return HintRun::Stopped(Some(stop));
        }
        let real_enemy = if target_classname == Some("player_noise") {
            target_owner
        } else {
            enemy
        };
        if real_enemy.is_none() {
            let stop = self.hint_stop(
                monster,
                enemy,
                enemy_live,
                enemy_health,
                stop_visible,
                now,
                classic,
            );
            return HintRun::Stopped(Some(stop));
        }
        if visible_real {
            let stop = self.hint_stop(
                monster,
                enemy,
                enemy_live,
                enemy_health,
                stop_visible,
                now,
                classic,
            );
            return HintRun::Stopped(Some(stop));
        }
        if coop {
            return HintRun::FoundTargetCoop;
        }
        HintRun::Moved
    }

    /// `touch`: advance along the chain toward the goal. Returns
    /// `Ignore` off-target, `Stop` at the goal / dead end, or `Go` to
    /// the next node (with the `wait` reschedule when both are set).
    pub fn hint_touch(
        &mut self,
        entities: &[HintEntity],
        monster: ActorId,
        hint: ActorId,
        move_target: Option<ActorId>,
        monster_origin: Vec3,
        now: f64,
        classic: bool,
        enemy: Option<ActorId>,
        enemy_live: bool,
        enemy_health: f64,
        visible: bool,
        wait: f64,
        has_think: bool,
    ) -> HintTouch {
        if move_target != Some(hint) {
            return HintTouch::Ignore;
        }
        // TS `touch` reads `source().goal`, creating the entry.
        let goal = self.pursuer(monster).goal;
        if goal == Some(hint) {
            let stop = self.hint_stop(
                monster,
                enemy,
                enemy_live,
                enemy_health,
                visible,
                now,
                classic,
            );
            return HintTouch::Stop(Some(stop));
        }
        let chain = self.nodes.get(&hint).map(|node| node.chain).unwrap_or(-1);
        let start = if chain >= 0 && (chain as usize) < self.starts.len() {
            self.starts[chain as usize]
        } else {
            // TS: `start` is undefined, the walk finds no `next`,
            // and it still runs `stop` (goal clear + lastTime).
            let stop = self.hint_stop(
                monster,
                enemy,
                enemy_live,
                enemy_health,
                visible,
                now,
                classic,
            );
            return HintTouch::Stop(Some(stop));
        };
        let entries = self.chain_entities(start, entities);
        let by_actor: HashMap<ActorId, &HintEntity> = entities
            .iter()
            .map(|entity| (entity.actor, entity))
            .collect();
        let mut next: Option<HintEntity> = None;
        let mut goal_found = false;
        for entry in &entries {
            let following = self.nodes.get(&entry.actor).and_then(|node| node.next);
            if entry.actor == hint {
                next = following.and_then(|actor| by_actor.get(&actor).map(|hint| (*hint).clone()));
                break;
            }
            if Some(entry.actor) == goal {
                goal_found = true;
            }
            if following == Some(hint) && goal_found {
                next = Some(entry.clone());
                break;
            }
        }
        let Some(next) = next else {
            let stop = self.hint_stop(
                monster,
                enemy,
                enemy_live,
                enemy_health,
                visible,
                now,
                classic,
            );
            return HintTouch::Stop(Some(stop));
        };
        let go = self.go(monster, &next, monster_origin, now);
        HintTouch::Go {
            go,
            reschedule: if wait != 0.0 && has_think {
                Some(wait)
            } else {
                None
            },
        }
    }

    /// `capture` (`Q2RogueHintsCheckpoint`): starts are kept verbatim
    /// (keeps `chain` numbering aligned for `decode`); nodes and
    /// monsters are live-only. Saved actor conversion
    /// (`SavedActorId`) stays host-owned.
    pub fn capture(
        &self,
        is_live: &impl Fn(ActorId) -> bool,
    ) -> (
        bool,
        Vec<ActorId>,
        Vec<(ActorId, i64, Option<ActorId>)>,
        Vec<(ActorId, Option<ActorId>, f64)>,
    ) {
        let nodes: Vec<(ActorId, i64, Option<ActorId>)> = self
            .nodes
            .iter()
            .filter(|(actor, _)| is_live(**actor))
            .map(|(actor, node)| (*actor, node.chain, node.next))
            .collect();
        let monsters: Vec<(ActorId, Option<ActorId>, f64)> = self
            .pursuers
            .iter()
            .filter(|(actor, _)| is_live(**actor))
            .map(|(actor, state)| (*actor, state.goal, state.last_time))
            .collect();
        (self.present, self.starts.clone(), nodes, monsters)
    }

    /// `restore`: replace the graph contents (saved actor references
    /// already resolved by the host).
    pub fn restore(
        &mut self,
        present: bool,
        starts: Vec<ActorId>,
        nodes: Vec<(ActorId, i64, Option<ActorId>)>,
        monsters: Vec<(ActorId, Option<ActorId>, f64)>,
    ) {
        self.present = present;
        self.starts = starts;
        self.nodes.clear();
        self.pursuers.clear();
        for (actor, chain, next) in nodes {
            self.nodes.insert(actor, HintNode { chain, next });
        }
        for (actor, goal, last_time) in monsters {
            self.pursuers.insert(actor, HintMonster { goal, last_time });
        }
    }
}
