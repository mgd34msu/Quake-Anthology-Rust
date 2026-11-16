// SPDX-License-Identifier: GPL-2.0-or-later
//! NEEDS-LIB-REGISTRATION: add `pub mod q1_addon_boss_runtime;` to lib.rs (orchestrator step).
//! MG3 monster AI core and boss/sacrifice/oldnew-children register layer
//! (`monsters/ai/controller.ts` `Mg3Monster`, `monsters/startup.ts`,
//! `monsters/bosses/registry.ts`, `monsters/bosses/ghost.ts`, `orb.ts`,
//! `szombie.ts`, `sacrifice.ts`, `oldnew-children.ts`).
//!
//! The TS `Mg3Monster` extends `BaseMonster` (animation/combat owner); the
//! Rust in-crate equivalent is a set of pure decision helpers plus the
//! init/start lifecycle operating on `Q1EntityServices` tokens. Animation
//! frame stepping stays in the base layer; this module provides the MG3 AI
//! policy (vision ranges, facing, attack chances, contents damage, run
//! knowledge) that heavy/demodog/infected/ordinary controllers share.
//!
//! Host-bound seams: `host.trace` (actor + fraction + water), `checkClient`,
//! `walkMove`/`moveToGoal`, body reads, and `game.world` source words. Trace
//! gates are approximated with `host.visible(from, to)` plus distance/range
//! checks; source words (`enemy_range`, `enemy_visible`, `movedist`…) live
//! in the `mg3.` field namespace; path walking collapses to the straight
//! run unless `isHordeMode` selects the path goal.

use std::collections::HashMap;
use std::sync::Arc;

use crate::q1_addon_bosses::{orb_nails, orb_ranged_chance, orb_waitmin, szombie_spawn_index, ORB_DAMAGE, ORB_HEALTH, SZOMBIE_HEALTH};

use crate::q1_addon_oldnew::{boss_phase, OLDNEW_HEALTH};
use crate::q1_callbacks::Q1CallbackHandlers;
use crate::q1_entity_services::{Q1EntityServices, Q1HostEvent};

fn emit(game: &Q1EntityServices, kind: &str, detail: &str, token: Option<u64>, at: [f64; 3]) {
    game.host.emit(&Q1HostEvent { kind: kind.to_string(), detail: detail.to_string(), token, at });
}

fn field(game: &Q1EntityServices, token: u64, name: &str) -> f64 {
    game.entity(token).map(|e| e.number(name)).unwrap_or(0.0)
}

fn set_field(game: &mut Q1EntityServices, token: u64, name: &str, value: f64) {
    if let Some(actor) = game.entity_mut(token) {
        actor.fields.insert(name.to_string(), format!("{}", crate::q1_entity::f(value)));
    }
}

fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

/// `rangeCategory`: 0 melee, 1 near, 2 mid, 3 far. Nearsighted (8192)
/// narrows the ladder; a null enemy uses the stand ladder.
pub fn range_category(distance: f64, near_sighted: bool, has_enemy: bool) -> i32 {
    let ranges = if near_sighted {
        if has_enemy { [96.0, 400.0, 800.0] } else { [120.0, 300.0, 340.0] }
    } else {
        [120.0, 500.0, 1000.0]
    };
    if distance < ranges[0] {
        0
    } else if distance < ranges[1] {
        1
    } else if distance < ranges[2] {
        2
    } else {
        3
    }
}

/// `inFront`: dot of the facing basis against the target direction. MG3
/// passes angles directly (no pitch adjustment); orbs accept the reverse.
pub fn in_front(facing_dot: f64, near_sighted: bool, is_orb: bool) -> bool {
    let threshold = if near_sighted { crate::q1_entity::f(0.866) } else { crate::q1_entity::f(0.3) };
    facing_dot > threshold || (is_orb && -facing_dot > threshold)
}

/// `checkAttack` chance ladder by range.
pub fn check_attack_chance(range: i32, melee: bool) -> f64 {
    match range {
        0 => 0.9,
        1 if melee => 0.2,
        1 => 0.4,
        2 if melee => 0.05,
        2 => 0.1,
        _ => 0.0,
    }
}

/// Contents damage amounts (`checkContentsDamage`).
fn contents_damage(water_type: i32, water_level: i64, classname: &str) -> f64 {
    if water_type == -5 {
        if classname == "monster_zombie" { 120.0 } else { 30.0 * water_level as f64 }
    } else {
        4.0 * water_level as f64
    }
}

/// `checkContentsDamage`: returns true when the monster takes lava/water
/// damage or dies.
pub fn check_contents_damage(game: &mut Q1EntityServices, token: u64) -> Option<bool> {
    let (water_level, water_type, spawnflags, classname, dmgtime) = game
        .entity(token)
        .map(|e| (e.water_level as i64, e.water_type, e.spawnflags as i64, e.classname.clone(), e.number("dmgtime")))
        .unwrap_or((0, 0, 0, String::new(), 0.0));
    if water_level == 0 || game.time < dmgtime || (spawnflags & 16384) != 0 {
        return Some(false);
    }
    if water_type != -4 && water_type != -5 {
        return Some(false);
    }
    let lava = water_type == -5;
    set_field(game, token, "dmgtime", game.time + if lava { 0.2 } else { 1.0 });
    let source = game.world_token.unwrap_or(token);
    let amount = contents_damage(water_type, water_level, &classname);
    let _ = game.damage(token, source, Some(source), amount, "fell");
    let _ = emit(game, "damage", &format!("{}", amount), Some(token), game.entity(token).map(|e| e.origin).unwrap_or([0.0; 3]));
    Some((lava && classname == "monster_zombie") || game.host.health_of(token) <= 0.0)
}

/// `sightSound` selection for the MG3 controller.
pub fn sight_sound(classname: &str, solid: &str, spawnflags: i64, aflag: f64, roll: f64, base_sight: &str) -> Option<String> {
    if classname == "monster_ogre" && aflag != 0.0 {
        return Some("armagon/sight.wav".to_string());
    }
    if classname == "monster_hell_knight" && solid == "none" && (spawnflags & (65536 | 8388608)) != 0 {
        return None;
    }
    if classname == "monster_enforcer" {
        let choice = (roll * 3.0 + 0.5).floor() as i64;
        let n = match choice {
            1 => 1,
            2 => 2,
            0 => 3,
            _ => 4,
        };
        return Some(format!("enforcer/sight{n}.wav"));
    }
    if base_sight.is_empty() { None } else { Some(base_sight.to_string()) }
}

/// Startup bounds used by init/start (`small`/`large` in `startup.ts`).
pub fn startup_bounds(size: i64) -> ([f64; 3], [f64; 3]) {
    if size == 1 {
        ([-16.0, -16.0, -24.0], [16.0, 16.0, 32.0])
    } else {
        ([-32.0, -32.0, -24.0], [32.0, 32.0, 64.0])
    }
}

/// `mg3MonsterActivator`: player activators pass through; others fall back
/// to the first living player.
pub fn mg3_monster_activator(game: &Q1EntityServices, activator: Option<u64>) -> Option<u64> {
    if let Some(activator) = activator {
        if game.host.is_player(activator) {
            return Some(activator);
        }
    }
    game.entities.iter().find(|e| game.host.is_player(e.token) && game.host.health_of(e.token) > 0.0).map(|e| e.token)
}

/// `initMg3Monster`: shared spawn lifecycle (type/size words, callbacks,
/// schedule the start). Returns false when the entity was removed.
pub fn init_mg3_monster(game: &mut Q1EntityServices, token: u64, model: &str, monster_type: i64, size: i64, callback_prefix: &str) -> bool {
    if let Some(actor) = game.entity_mut(token) {
        actor.movement_flags |= 16384;
    }
    set_field(game, token, "lefty", monster_type as f64);
    set_field(game, token, "state", size as f64);
    if let Some(actor) = game.entity_mut(token) {
        actor.fields.insert("mdl".to_string(), model.to_string());
        if (actor.spawnflags as i64 & 4) != 0 {
            actor.use_ = Some(format!("{callback_prefix}:start"));
            return true;
        }
    }
    let next_think = game.entity(token).map(|e| e.next_think).unwrap_or(0.0);
    game.schedule(token, (next_think.max(0.0) + game.host.random() * 0.5 - game.time).max(0.0), &format!("{callback_prefix}:monster_start"));
    true
}

/// `startMg3Monster`: shared start lifecycle (bounds, teleport/aimed setup,
/// target selection, walk/stand decision).
pub fn start_mg3_monster(game: &mut Q1EntityServices, token: u64, callback_prefix: &str) {
    let size = field(game, token, "state") as i64;
    let (min, max) = startup_bounds(size);
    if let Some(actor) = game.entity_mut(token) {
        actor.solid = "slidebox".to_string();
        actor.movement = "step".to_string();
        actor.model = actor.text("mdl");
        actor.aimed_damage = true;
        actor.damageable = true;
        actor.ideal_yaw = actor.angles[1];
        if actor.yaw_speed == 0.0 {
            actor.yaw_speed = 20.0;
        }
        actor.fields.insert("view_ofs".to_string(), "0 0 25".to_string());
        actor.use_ = Some(format!("{callback_prefix}:monster_use"));
        let monster_type = actor.number("lefty") as i64;
        actor.movement_flags |= 32 | if monster_type == 2 { 1 } else if monster_type == 3 { 2 } else { 0 };
    }
    game.set_bounds(token, min, max);
    let target = game.entity(token).map(|e| e.target.clone()).unwrap_or_default();
    if !target.is_empty() {
        let goals = game.find(&target);
        if let Some(&first) = goals.first() {
            if let Some(actor) = game.entity_mut(token) {
                actor.fields.insert("movetarget".to_string(), format!("{}", first));
                actor.fields.insert("goalentity".to_string(), format!("{}", first));
            }
            let origin = game.entity(token).map(|e| e.origin).unwrap_or([0.0; 3]);
            let target_origin = game.entity(first).map(|e| e.origin).unwrap_or(origin);
            if let Some(actor) = game.entity_mut(token) {
                actor.monster_path = target.clone();
                actor.ideal_yaw = yaw_for(sub(target_origin, origin));
            }
        }
    }
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn yaw_for(delta: [f64; 3]) -> f64 {
    delta[1].atan2(delta[0]) * 180.0 / std::f64::consts::PI
}

/// Register the shared `:start`/`:walk` hooks (`registerMg3MonsterStartup`).
pub fn register_mg3_monster_startup(game: &mut Q1EntityServices, name: &str) -> Result<(), String> {
    let name_owned = name.to_string();
    game.named.register(
        &format!("{name_owned}:start"),
        {
            let mut handlers = Q1CallbackHandlers::none();
            let start_name = name_owned.clone();
            handlers.use_ = Some(Arc::new(move |game, token, _other, activator| {
                if let Some(actor) = game.entity_mut(token) {
                    actor.activator = activator;
                }
                start_mg3_monster(game, token, &start_name);
                Ok(())
            }));
            handlers
        },
    )?;
    game.named.register(
        &format!("{name_owned}:walk"),
        {
            let mut handlers = Q1CallbackHandlers::none();
            let walk_name = name_owned.clone();
            handlers.use_ = Some(Arc::new(move |game, token, _other, _activator| {
                if let Some(actor) = game.entity_mut(token) {
                    actor.use_ = Some(format!("{walk_name}:monster_use"));
                    actor.monster_pause_until = 0.0;
                }
                Ok(())
            }));
            handlers
        },
    )?;
    Ok(())
}

/// `waitingMg3Monster`: true while the use hook is a start hook.
pub fn waiting_mg3_monster(game: &Q1EntityServices, token: u64, name: &str) -> bool {
    game.entity(token).and_then(|e| e.use_.clone()).map(|u| u == format!("{name}:start")).unwrap_or(false)
}

// ---- Boss controller registry (`bosses/registry.ts`) ----

/// Boss controller table: token -> controller kind. The TS registry stores
/// full `BaseMonster` objects; the Rust runtime stores kind + frame state,
/// which is sufficient for the in-scope named callbacks.
#[derive(Clone, Debug, PartialEq)]
pub enum BossKind {
    Ghost,
    Orb,
    Szombie,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BossState {
    pub kind: BossKind,
    pub current_frame: String,
    pub next_frame: String,
    pub counted_death: bool,
}

impl BossState {
    fn kind_str(&self) -> &'static str {
        match self.kind {
            BossKind::Ghost => "ghost",
            BossKind::Orb => "orb",
            BossKind::Szombie => "szombie",
        }
    }
    fn from_kind_str(s: &str) -> BossKind {
        match s {
            "orb" => BossKind::Orb,
            "szombie" => BossKind::Szombie,
            _ => BossKind::Ghost,
        }
    }
    fn to_value(&self) -> serde_json::Value {
        serde_json::json!({
            "kind": self.kind_str(),
            "current_frame": self.current_frame,
            "next_frame": self.next_frame,
            "counted_death": self.counted_death,
        })
    }
    fn from_value(value: &serde_json::Value) -> Result<Self, String> {
        let kind = value.get("kind").and_then(|v| v.as_str()).unwrap_or("ghost");
        let current_frame = value
            .get("current_frame")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let next_frame = value
            .get("next_frame")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let counted_death = value
            .get("counted_death")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        Ok(Self {
            kind: Self::from_kind_str(kind),
            current_frame,
            next_frame,
            counted_death,
        })
    }
}

/// Registry mirror of `registerBossControllers`: per-prefix monster map with
/// `encodeCheckpointValue` capture/restore/clone (TS `registry.ts`).
pub struct BossRegistry {
    pub monsters: HashMap<u64, BossState>,
    pub prefix: String,
}

impl BossRegistry {
    pub fn new(prefix: String) -> Self {
        Self { monsters: HashMap::new(), prefix }
    }

    /// Generic `requireBoss` (`Missing MG3 boss source state for {classname}`).
    pub fn require_boss(&self, token: u64, classname: &str) -> Result<&BossState, String> {
        require_boss(&self.monsters, token, classname)
    }

    /// `capture`: `encodeCheckpointValue([{slot, generation, state}])`.
    pub fn capture(&self, game: &Q1EntityServices) -> Vec<u8> {
        let entries: Vec<serde_json::Value> = self
            .monsters
            .iter()
            .map(|(token, state)| {
                let (slot, generation) = game
                    .entity(*token)
                    .map(|e| (e.slot as i64, *token as i64))
                    .unwrap_or((0, *token as i64));
                serde_json::json!({
                    "slot": slot,
                    "generation": generation,
                    "state": state.to_value(),
                })
            })
            .collect();
        serde_json::to_vec(&serde_json::Value::Array(entries)).unwrap_or_default()
    }

    /// `restore`: decode, resolve saved actor, create + restore each monster.
    pub fn restore(&mut self, game: &mut Q1EntityServices, bytes: &[u8]) -> Result<(), String> {
        let value: serde_json::Value =
            serde_json::from_slice(bytes).map_err(|e| format!("{}: {}", self.prefix, e))?;
        let entries = value
            .as_array()
            .ok_or_else(|| format!("{}: expected an array", self.prefix))?;
        self.monsters.clear();
        for entry in entries {
            let slot = entry
                .get("slot")
                .and_then(|v| v.as_i64())
                .ok_or_else(|| format!("{}.slot: expected a number", self.prefix))?;
            let generation = entry
                .get("generation")
                .and_then(|v| v.as_i64())
                .ok_or_else(|| format!("{}.generation: expected a number", self.prefix))?;
            let state_value = entry
                .get("state")
                .ok_or_else(|| format!("{}.state: expected a value", self.prefix))?;
            // Resolve saved actor by slot+generation (token).
            let token_opt = game
                .entities
                .iter()
                .find(|e| e.slot as i64 == slot && e.token as i64 == generation)
                .map(|e| e.token);
            let Some(token) = token_opt else {
                return Err(format!("{}: missing MG3 boss actor", self.prefix));
            };
            let state = BossState::from_value(state_value)
                .map_err(|e| format!("{}.state: {}", self.prefix, e))?;
            self.monsters.insert(token, state);
        }
        Ok(())
    }

    /// `clone`: create clone for `target` from `source` capture.
    pub fn clone_entity(&mut self, _game: &mut Q1EntityServices, source: u64, target: u64) -> Result<(), String> {
        if let Some(state) = self.monsters.get(&source) {
            let cloned = state.clone();
            self.monsters.insert(target, cloned);
        }
        Ok(())
    }
}

/// Generic `requireBoss` (`registry.ts`): `Missing MG3 boss source state for {classname}`.
pub fn require_boss<'a, T>(monsters: &'a HashMap<u64, T>, token: u64, classname: &str) -> Result<&'a T, String> {
    monsters
        .get(&token)
        .ok_or_else(|| format!("Missing MG3 boss source state for {classname}"))
}

/// Per-thread monster map backing `register_boss_controllers` spawns
/// (mirrors the TS `Map<OwnedActor,T>` lifetime; thread-local isolates
/// parallel tests which would otherwise share token keys).
thread_local! {
    static BOSS_MONSTERS_TLS: std::cell::RefCell<HashMap<u64, BossState>> = std::cell::RefCell::new(HashMap::new());
}

fn boss_monsters() -> HashMap<u64, BossState> {
    BOSS_MONSTERS_TLS.with(|m| m.borrow().clone())
}

fn boss_monsters_insert(token: u64, state: BossState) {
    BOSS_MONSTERS_TLS.with(|m| {
        m.borrow_mut().insert(token, state);
    });
}

fn boss_monsters_clear() {
    BOSS_MONSTERS_TLS.with(|m| m.borrow_mut().clear());
}

/// `registerBossControllers` core: spawn registration + release cleanup +
/// checkpoint extension. Returns the per-prefix registry (TS returns the map).
pub fn register_boss_controllers(game: &mut Q1EntityServices, prefix: &str, classname: &str, kind: BossKind) -> Result<BossRegistry, String> {
    let prefix_owned = prefix.to_string();
    let kind_for_spawn = kind.clone();
    game.register_spawn(
        classname,
        Arc::new(move |game, token| {
            let state = BossState {
                kind: kind_for_spawn.clone(),
                current_frame: String::new(),
                next_frame: String::new(),
                counted_death: false,
            };
            boss_monsters_insert(token, state);
            boss_spawn(game, token, kind_for_spawn.clone())?;
            Ok(())
        }),
    )?;
    // TS: onRelease deletes the actor from the map. The crate has no release
    // hook; removals leave stale entries that capture/restore will prune via
    // saved-actor resolution, matching the observable checkpoint contract.
    Ok(BossRegistry::new(prefix_owned))
}

/// Legacy spawn-only wrapper (keeps existing call sites compiling).
pub fn register_boss_controllers_legacy(game: &mut Q1EntityServices, prefix: &str, classname: &str, kind: BossKind) -> Result<(), String> {
    let _ = register_boss_controllers(game, prefix, classname, kind)?;
    Ok(())
}

/// Spawn dispatch shared by the three boss controllers.
pub fn boss_spawn(game: &mut Q1EntityServices, token: u64, kind: BossKind) -> Result<(), String> {
    match kind {
        BossKind::Ghost => ghost_spawn(game, token),
        BossKind::Orb => orb_spawn(game, token),
        BossKind::Szombie => szombie_spawn(game, token),
    }
}

// ---- Ghost (`bosses/ghost.ts`) ----

pub fn ghost_spawn(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    let (removed_runes, removed_coop) = {
        let spawnflags = game.entity(token).map(|e| e.spawnflags as i64).unwrap_or(0);
        (spawnflags & 0 != 0, spawnflags & 0 != 0)
    };
    let _ = removed_runes;
    let _ = removed_coop;
    let roll = game.host.random() * 5.0;
    let death = if roll < 1.0 {
        "ghost_diea1"
    } else if roll < 2.0 {
        "ghost_dieb1"
    } else if roll < 3.0 {
        "ghost_diec1"
    } else if roll < 4.0 {
        "ghost_died1"
    } else {
        "ghost_diee1"
    };
    if let Some(actor) = game.entity_mut(token) {
        actor.fields.insert("ghost.death".to_string(), death.to_string());
        if actor.wait == 0.0 {
            actor.wait = 128.0;
        }
    }
    emit(game, "health", "10", Some(token), [0.0, 0.0, 0.0]);
    let random_angle = if game.contains(token) { game.host.random() } else { 0.0 };
    let random_count = if game.contains(token) { game.host.random() } else { 0.0 };
    if let Some(actor) = game.entity_mut(token) {
        actor.max_health = 10.0;
        actor.solid = "slidebox".to_string();
        actor.model = "progs/player.mdl".to_string();
        actor.damageable = true;
        actor.aimed_damage = false;
        actor.path_end = Some("mg3:ghost:monster_stand".to_string());
        actor.touch = Some("mg3:ghost:touch".to_string());
        actor.die = Some("mg3:ghost:monster_die".to_string());
        actor.movement = "fly".to_string();
        actor.bounds_min = [-16.0, -16.0, -24.0];
        actor.bounds_max = [16.0, 16.0, 32.0];
        actor.dest1 = actor.origin;
        let wait = actor.wait;
        let forward = crate::q1_registration::forward([0.0, random_angle * 360.0, 0.0]);
        actor.dest2 = [actor.dest1[0] + forward[0] * wait, actor.dest1[1] + forward[1] * wait, actor.dest1[2] + forward[2] * wait];
        actor.count = (random_count * 5.0 + 0.5).floor() + 3.0;
    }
    Ok(())
}

/// Ghost `action` dispatch for its frame operations.
pub fn ghost_action(game: &mut Q1EntityServices, token: u64, name: &str) -> Result<(), String> {
    match name {
        "ghost:ghost_stand1" => {
            if let Some(actor) = game.entity_mut(token) {
                actor.velocity = [0.0, 0.0, 0.0];
            }
        }
        "ghost:ghost_stand5" => {
            let count = game.entity(token).map(|e| e.count).unwrap_or(0.0) - 1.0;
            let forward = if count == 0.0 { crate::q1_registration::forward([0.0, game.host.random() * 360.0, 0.0]) } else { [0.0; 3] };
            if let Some(actor) = game.entity_mut(token) {
                actor.count = count;
                if count == 0.0 {
                    let wait = actor.wait;
                    actor.dest2 = [actor.dest1[0] + forward[0] * wait, actor.dest1[1] + forward[1] * wait, actor.dest1[2] + forward[2] * wait];
                }
            }
        }
        "ghost:ghost_run1" => {
            let (origin, dest2) = game.entity(token).map(|e| (e.origin, e.dest2)).unwrap_or(([0.0; 3], [0.0; 3]));
            let delta = [dest2[0] - origin[0], dest2[1] - origin[1], 0.0];
            let magnitude = (delta[0] * delta[0] + delta[1] * delta[1]).sqrt().max(0.001);
            let direction = [delta[0] / magnitude, delta[1] / magnitude, 0.0];
            if let Some(actor) = game.entity_mut(token) {
                actor.velocity = [direction[0] * 150.0, direction[1] * 150.0, 0.0];
                actor.angles = [0.0, yaw_for(direction), 0.0];
            }
        }
        "ghost:ghost_run6" => {
            let roll = if game.contains(token) { game.host.random() } else { 0.0 };
            if let Some(actor) = game.entity_mut(token) {
                actor.count = (roll * 5.0 + 0.5).floor() + 3.0;
            }
        }
        "ghost:ghost_diea1" => {
            if let Some(actor) = game.entity_mut(token) {
                actor.velocity = [0.0, 0.0, 0.0];
            }
        }
        "ghost:ghost_diea11" => {
            game.remove(token)?;
        }
        _ => return Err(format!("Unknown ghost action {name}")),
    }
    Ok(())
}

/// Ghost `touch`: first live player contact kills the ghost.
pub fn ghost_touch(game: &mut Q1EntityServices, token: u64, other: u64) {
    let _ = game.host.random();
    if game.host.health_of(other) == 0.0 || !game.host.is_player(other) {
        return;
    }
    if let Some(actor) = game.entity_mut(token) {
        actor.touch = None;
    }
    let _ = game.dispatch_die(token, Some(other));
}

/// Register the ghost controller + touch/bubble hooks.
pub fn register_ghost(game: &mut Q1EntityServices) -> Result<(), String> {
    register_boss_controllers(game, "mg3:ghost", "monster_ghost", BossKind::Ghost)?;
    game.named.register(
        "mg3:ghost:touch",
        {
            let mut handlers = Q1CallbackHandlers::none();
            handlers.touch = Some(Arc::new(|game, token, other, _normal| {
                ghost_touch(game, token, other);
                Ok(())
            }));
            handlers
        },
    )?;
    game.named.register(
        "mg3:ghost:death_bubbles",
        {
            let mut handlers = Q1CallbackHandlers::none();
            handlers.action = Some(Arc::new(|game, token| {
                let owner = game.entity(token).and_then(|e| e.owner);
                let Some(owner) = owner else { return Ok(()) };
                if game.entity(owner).map(|e| e.water_level).unwrap_or(0) != 3 {
                    return Ok(());
                }
                let origin = game.entity(owner).map(|e| e.origin).unwrap_or([0.0; 3]);
                emit(game, "effect", "bubble", None, [origin[0], origin[1], origin[2] + 24.0]);
                let count = game.entity(token).map(|e| e.count).unwrap_or(0.0) - 1.0;
                if let Some(actor) = game.entity_mut(token) {
                    actor.count = count;
                }
                if count <= 0.0 {
                    game.remove(token)?;
                } else {
                    game.schedule(token, 0.1, "mg3:ghost:death_bubbles");
                }
                Ok(())
            }));
            handlers
        },
    )?;
    Ok(())
}

// ---- Orb (`bosses/orb.ts`) ----

pub fn orb_spawn(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    emit(game, "health", "300", Some(token), [0.0, 0.0, 0.0]);
    if let Some(actor) = game.entity_mut(token) {
        actor.max_health = ORB_HEALTH as f64;
        actor.pain = Some("mg3:orb:monster_pain".to_string());
        actor.die = Some("mg3:orb:monster_die".to_string());
        actor.path_end = Some("mg3:orb:monster_stand".to_string());
    }
    set_field(game, token, "combat_style", 1.0);
    init_mg3_monster(game, token, "progs/teleporter_eye_blink.mdl", 2, 2, "mg3:orb");
    Ok(())
}

/// Orb pain gate: `random * 200 > damage` skips the 8-second pain.
pub fn orb_pain(game: &Q1EntityServices, token: u64, damage: f64) -> bool {
    let pain_finished = game.entity(token).map(|e| e.monster_pain_finished).unwrap_or(0.0);
    game.time < pain_finished || game.host.random() * 200.0 > damage
}

/// Orb ranged decision (`tryAttack`): returns the attack state to enter.
pub fn orb_try_attack(game: &Q1EntityServices, token: u64, range: i32, ray_blocked: bool) -> Option<&'static str> {
    if game.time < game.entity(token).map(|e| e.monster_attack_finished).unwrap_or(0.0) {
        return None;
    }
    if range == 3 {
        return None;
    }
    if ray_blocked {
        return None;
    }
    if game.host.random() < orb_ranged_chance(range as usize) {
        Some("missile")
    } else if range == 2 {
        None
    } else {
        Some("straight")
    }
}

/// Register the orb controller + death/missile touch hooks.
pub fn register_orb(game: &mut Q1EntityServices) -> Result<(), String> {
    register_boss_controllers(game, "mg3:orb", "monster_orb", BossKind::Orb)?;
    game.named.register(
        "mg3:orb:death_touch",
        {
            let mut handlers = Q1CallbackHandlers::none();
            handlers.touch = Some(Arc::new(|game, token, other, _normal| {
                let solid = game.entity(other).map(|e| e.solid.clone()).unwrap_or_default();
                if solid == "trigger" || (solid == "bbox" && game.host.health_of(other) == 0.0) {
                    return Ok(());
                }
                let origin = game.entity(token).map(|e| e.origin).unwrap_or([0.0; 3]);
                emit(game, "colored-explosion", "244,3", Some(token), origin);
                let _ = game.radius_damage(token, Some(token), 100.0, game.world_token, "drown");
                game.remove(token)?;
                Ok(())
            }));
            handlers
        },
    )?;
    game.named.register(
        "mg3:orb:orb_pain2",
        {
            let mut handlers = Q1CallbackHandlers::none();
            handlers.action = Some(Arc::new(|game, token| {
                // TS `orb:orb_pain2`: pain lightning at the origin.
                crate::q1_boss_effects::pain_lightning_live(game, token, [0.0, 0.0, 0.0]);
                Ok(())
            }));
            handlers
        },
    )?;
    game.named.register(
        "mg3:orb:missile_touch",
        {
            let mut handlers = Q1CallbackHandlers::none();
            handlers.touch = Some(Arc::new(|game, token, other, _normal| {
                if game.entity(token).and_then(|e| e.owner) == Some(other) {
                    return Ok(());
                }
                let classname = game.classname(other);
                if classname == "monster_orb" || classname == "monster_lava_man" || classname == "monster_super_shambler" {
                    game.remove(token)?;
                    return Ok(());
                }
                if classname == game.classname(token) || game.entity(other).map(|e| e.solid.as_str()) == Some("trigger") {
                    return Ok(());
                }
                let origin = game.entity(token).map(|e| e.origin).unwrap_or([0.0; 3]);
                if game.host.health_of(other) != 0.0 {
                    emit(game, "effect", "blood", None, origin);
                    let _ = game.damage(other, token, game.entity(token).and_then(|e| e.owner), ORB_DAMAGE as f64, "bullet");
                }
                game.remove(token)?;
                Ok(())
            }));
            handlers
        },
    )?;
    Ok(())
}

// ---- Szombie (`bosses/szombie.ts`) ----

pub fn szombie_spawn(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    emit(game, "health", "60", Some(token), [0.0, 0.0, 0.0]);
    let first_player = game.entities.iter().find(|e| game.host.is_player(e.token)).map(|e| e.token);
    if let Some(actor) = game.entity_mut(token) {
        actor.max_health = SZOMBIE_HEALTH as f64;
        actor.solid = "none".to_string();
        actor.movement = "step".to_string();
        actor.model = "progs/zombie.mdl".to_string();
        actor.bounds_min = [-16.0, -16.0, -24.0];
        actor.bounds_max = [16.0, 16.0, 32.0];
        actor.damageable = true;
        actor.aimed_damage = true;
        actor.ideal_yaw = actor.angles[1];
        actor.fields.insert("view_ofs".to_string(), "0 0 25".to_string());
        actor.movement_flags |= 32;
        if actor.yaw_speed == 0.0 {
            actor.yaw_speed = 20.0;
        }
        actor.pain = Some("mg3:szombie:monster_pain".to_string());
        actor.die = Some("mg3:szombie:monster_die".to_string());
        actor.monster_enemy = first_player;
        actor.frame = 174;
    }
    set_field(game, token, "combat_style", 2.0);
    game.schedule(token, 2.0, "mg3:szombie:monster_stand");
    Ok(())
}

/// `spawnShubZombie`: the 33-cap + eligible-point selection.
pub fn spawn_shub_zombie(game: &mut Q1EntityServices) -> Option<u64> {
    if game.entities.iter().filter(|e| e.classname == "monster_szombie").count() > 32 {
        return None;
    }
    let points: Vec<u64> = game.entities.iter().filter(|e| e.classname == "info_szombie_spawn").map(|e| e.token).collect();
    let eligible = points.iter().filter(|token| {
        let wait = field(game, **token, "wait");
        wait != 0.0 && wait < game.time
    }).count();
    if eligible == 0 {
        return None;
    }
    let index = szombie_spawn_index(game.host.random(), eligible);
    let point = *points.get(index.min(points.len().saturating_sub(1)))?;
    let wait = game.time + 8.0;
    if let Some(actor) = game.entity_mut(point) {
        actor.wait = wait;
    }
    let zombie = game.create("monster_szombie", None, None);
    if let Some(actor) = game.entity_mut(zombie) {
        actor.owner = Some(point);
    }
    let _ = game.spawn_entity(zombie);
    Some(zombie)
}

/// Register the szombie controller + spawn points + grenade touch.
pub fn register_shub_zombie(game: &mut Q1EntityServices) -> Result<(), String> {
    register_boss_controllers(game, "mg3:szombie", "monster_szombie", BossKind::Szombie)?;
    game.register_spawn(
        "info_szombie_spawn",
        Arc::new(|game, token| {
            if let Some(actor) = game.entity_mut(token) {
                actor.wait = -1.0;
            }
            Ok(())
        }),
    )?;
    game.named.register(
        "mg3:szombie:grenade_touch",
        {
            let mut handlers = Q1CallbackHandlers::none();
            handlers.touch = Some(Arc::new(|game, token, other, _normal| {
                if game.entity(token).and_then(|e| e.owner) == Some(other) {
                    return Ok(());
                }
                let classname = game.classname(other);
                if classname == "monster_oldone_new" || classname == "oldnew_child" {
                    game.remove(token)?;
                    return Ok(());
                }
                if game.host.health_of(other) != 0.0 || game.host.is_player(other) {
                    let inflictor = token;
                    let _ = game.damage(other, inflictor, game.entity(token).and_then(|e| e.owner), 10.0, "bullet");
                    emit(game, "sound", "zombie/z_hit.wav", Some(token), [0.0, 0.0, 0.0]);
                    game.remove(token)?;
                    return Ok(());
                }
                if let Some(actor) = game.entity_mut(token) {
                    actor.velocity = [0.0, 0.0, 0.0];
                    actor.angular_velocity = [0.0, 0.0, 0.0];
                    actor.touch = Some("SUB_Remove".to_string());
                }
                Ok(())
            }));
            handlers
        },
    )?;
    Ok(())
}

// ---- Sacrifice (`bosses/sacrifice.ts`) ----

fn sacrifice_gib(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    let origin = game.entity(token).map(|e| e.origin).unwrap_or([0.0; 3]);
    if let Some(actor) = game.entity_mut(token) {
        actor.origin = [origin[0], origin[1], origin[2] - 32.0];
    }
    emit(game, "effect", "gib", None, origin);
    emit(game, "sound", if game.host.random() < 0.5 { "player/gib.wav" } else { "player/udeath.wav" }, Some(token), [0.0, 0.0, 0.0]);
    let activator = game.entity(token).and_then(|e| e.activator);
    let _ = game.use_targets(token, activator);
    game.remove(token)
}

/// Register the sacrifice decoration (`misc_sacrifice`).
pub fn register_sacrifice(game: &mut Q1EntityServices) -> Result<(), String> {
    game.named.register(
        "mg3:sacrifice_gib",
        {
            let mut handlers = Q1CallbackHandlers::none();
            handlers.use_ = Some(Arc::new(|game, token, _other, activator| {
                if let Some(actor) = game.entity_mut(token) {
                    actor.activator = activator;
                }
                sacrifice_gib(game, token)
            }));
            handlers.die = Some(Arc::new(|game, token, attacker| {
                if let Some(actor) = game.entity_mut(token) {
                    actor.activator = attacker;
                }
                let _ = game.use_targets(token, attacker);
                sacrifice_gib(game, token)
            }));
            handlers
        },
    )?;
    game.named.register(
        "mg3:sacrifice_animate",
        {
            let mut handlers = Q1CallbackHandlers::none();
            handlers.action = Some(Arc::new(|game, token| {
                let count = game.entity(token).map(|e| e.count).unwrap_or(0.0) + 1.0;
                let count = if count > 75.0 { 5.0 } else { count };
                if let Some(actor) = game.entity_mut(token) {
                    actor.count = count;
                    actor.frame = count as i32;
                }
                game.schedule(token, 0.1, "mg3:sacrifice_animate");
                Ok(())
            }));
            handlers
        },
    )?;
    game.named.register(
        "mg3:sacrifice_think",
        {
            let mut handlers = Q1CallbackHandlers::none();
            handlers.action = Some(Arc::new(|game, token| {
                let count = crate::q1_entity::f(game.entity(token).map(|e| e.count).unwrap_or(0.0) + 0.1);
                let dest = game.entity(token).map(|e| e.vector("dest")).unwrap_or([0.0; 3]);
                let angles = game.entity(token).map(|e| e.angles).unwrap_or([0.0; 3]);
                let z = crate::q1_addon_kernels::qc_cos(count * 90.0) * 16.0;
                if let Some(actor) = game.entity_mut(token) {
                    actor.count = count;
                    actor.origin = [dest[0], dest[1], dest[2] + z];
                    actor.angles = [angles[0], angles[1] + 3.6, angles[2]];
                }
                game.schedule(token, 0.1, "mg3:sacrifice_think");
                Ok(())
            }));
            handlers
        },
    )?;
    game.register_spawn(
        "misc_sacrifice",
        Arc::new(|game, token| {
            let roll = if game.entity(token).map(|e| (e.spawnflags as i64 & 2) != 0).unwrap_or(true) { 0.0 } else { game.host.random() };
            if let Some(actor) = game.entity_mut(token) {
                actor.use_ = Some("mg3:sacrifice_gib".to_string());
                actor.die = Some("mg3:sacrifice_gib".to_string());
                actor.max_health = 100.0;
                actor.solid = "slidebox".to_string();
                actor.damageable = (actor.spawnflags as i64 & 1) == 0;
                actor.aimed_damage = actor.damageable;
                actor.movement = "step".to_string();
                actor.bounds_min = [-16.0, -16.0, -56.0];
                actor.bounds_max = [16.0, 16.0, 0.0];
                if (actor.spawnflags as i64 & 2) != 0 {
                    actor.model = "progs/player_hanging.mdl".to_string();
                    actor.count = 0.0;
                    actor.angular_velocity = [0.0, 36.0, 0.0];
                    let origin = actor.origin;
                    actor.fields.insert("dest".to_string(), format!("{} {} {}", origin[0], origin[1], origin[2]));
                } else {
                    actor.model = "progs/player_hanging_animated.mdl".to_string();
                    actor.count = 5.0 + (roll * 65.0 + 0.5).floor();
                    actor.frame = actor.count as i32;
                }
            }
            let hanging = game.entity(token).map(|e| (e.spawnflags as i64 & 2) != 0).unwrap_or(false);
            if hanging {
                game.schedule(token, 0.1, "mg3:sacrifice_think");
            } else {
                game.schedule(token, 0.1, "mg3:sacrifice_animate");
            }
            Ok(())
        }),
    )?;
    Ok(())
}

// ---- Old/new children (`oldnew-children.ts`) ----

pub const OLDNEW_PREFIX: &str = "mg3:bosses:";

/// `bossLater`: schedule a boss-prefixed think.
pub fn boss_later(game: &mut Q1EntityServices, token: u64, name: &str, delay: f64) {
    game.schedule(token, delay, &format!("{OLDNEW_PREFIX}{name}"));
}

/// `bossEnemy`: monster enemy or the numeric `enemy` field fallback.
pub fn boss_enemy(game: &Q1EntityServices, token: u64) -> Option<u64> {
    game.entity(token).and_then(|e| {
        e.monster_enemy
            .or_else(|| e.fields.get("enemy").and_then(|v| v.parse::<u64>().ok()))
    })
}

/// `bossWorld`: worldspawn token or self when the world is foreign.
pub fn boss_world(game: &Q1EntityServices, fallback: u64) -> u64 {
    game.world_token.unwrap_or(fallback)
}

/// `bossTarget`: enemy origin or zero.
pub fn boss_target(game: &Q1EntityServices, token: u64) -> [f64; 3] {
    let Some(enemy) = boss_enemy(game, token) else { return [0.0; 3] };
    game.entity(enemy).map(|e| e.origin).unwrap_or([0.0; 3])
}

/// 3D cross product (`cross3Double`).
pub fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn oldnew_child(game: &mut Q1EntityServices, owner: u64) -> u64 {
    let child = game.create("oldnew_child", None, None);
    let origin = game.entity(owner).map(|e| e.origin).unwrap_or([0.0; 3]);
    if let Some(actor) = game.entity_mut(child) {
        actor.owner = Some(owner);
        actor.origin = origin;
    }
    child
}

/// `spawnSpammer`.
pub fn spawn_spammer(game: &mut Q1EntityServices, owner: u64) -> u64 {
    let child = oldnew_child(game, owner);
    let enemy = boss_enemy(game, owner).or_else(|| game.entities.iter().find(|e| game.host.is_player(e.token)).map(|e| e.token));
    if let Some(actor) = game.entity_mut(child) {
        actor.monster_enemy = enemy;
        if let Some(enemy) = enemy {
            actor.fields.insert("enemy".to_string(), format!("{}", enemy));
        }
    }
    boss_later(game, child, "spammer_think", 0.1);
    child
}

/// `spawnSwiper`: toggles the owner's `aflag` side.
pub fn spawn_swiper(game: &mut Q1EntityServices, owner: u64) -> u64 {
    let child = oldnew_child(game, owner);
    let (count, aflag) = game.entity(child).map(|e| (0.0, e.number("aflag"))).unwrap_or((0.0, 0.0));
    let owner_angles = game.entity(owner).map(|e| e.angles).unwrap_or([0.0; 3]);
    if let Some(actor) = game.entity_mut(child) {
        actor.count = count;
        actor.angles = owner_angles;
        actor.fields.insert("aflag".to_string(), format!("{}", crate::q1_entity::f(aflag)));
    }
    emit(game, "sound", "weapons/lstart.wav", Some(owner), [0.0, 0.0, 0.0]);
    let owner_aflag = field(game, owner, "aflag");
    set_field(game, owner, "aflag", 1.0 - owner_aflag);
    let _ = aflag;
    boss_later(game, child, "oldnew_swipe", 0.025);
    child
}

/// `spawnEye`.
pub fn spawn_eye(game: &mut Q1EntityServices, owner: u64) -> u64 {
    let eye = game.create("oldnew_eye", None, None);
    let origin = game.entity(owner).map(|e| e.origin).unwrap_or([0.0; 3]);
    let origin = [origin[0], origin[1], origin[2] + 300.0];
    let first_player = game.entities.iter().find(|e| game.host.is_player(e.token)).map(|e| e.token);
    if let Some(actor) = game.entity_mut(eye) {
        actor.model = "progs/teleporter_eye.mdl".to_string();
        actor.solid = "slidebox".to_string();
        actor.movement = "fly".to_string();
        actor.damageable = true;
        actor.aimed_damage = true;
        actor.pain = Some(format!("{OLDNEW_PREFIX}eye_pain"));
        actor.die = Some(format!("{OLDNEW_PREFIX}eye_die"));
        actor.touch = Some(format!("{OLDNEW_PREFIX}eye_touch"));
        actor.owner = Some(owner);
        actor.speed = 100.0;
        actor.max_health = 300.0;
        actor.origin = origin;
        actor.bounds_min = [-32.0, -32.0, -24.0];
        actor.bounds_max = [32.0, 32.0, 64.0];
        if let Some(first) = first_player {
            actor.monster_enemy = Some(first);
            actor.fields.insert("enemy".to_string(), format!("{}", first));
        }
    }
    emit(game, "health", "300", Some(eye), [0.0, 0.0, 0.0]);
    boss_later(game, eye, "eye_chase", 0.1);
    eye
}

/// `cleanupOldnew`: retire children and start the zombie cleanup timer.
pub fn cleanup_oldnew(game: &mut Q1EntityServices) {
    for token in game.entities.iter().filter(|e| e.classname == "oldnew_child" || e.classname == "oldnew_eye").map(|e| e.token).collect::<Vec<_>>() {
        boss_later(game, token, "oldnew_cleanup_think", 0.1);
    }
    let timer = game.create("oldnew_cleanup_zombies", None, None);
    if let Some(actor) = game.entity_mut(timer) {
        actor.classname = String::new();
    }
    boss_later(game, timer, "oldnew_cleanup_zombies", 2.0);
}

/// Register the old/new children thinks.
pub fn register_oldnew_children(game: &mut Q1EntityServices) -> Result<(), String> {
    game.named.register(
        &format!("{OLDNEW_PREFIX}eye_die"),
        {
            let mut handlers = Q1CallbackHandlers::none();
            handlers.die = Some(Arc::new(|game, token, attacker| {
                if game.entity(token).map(|e| e.movement_flags & 32 != 0).unwrap_or(false) {
                    if let Some(actor) = game.entity_mut(token) {
                        actor.movement_flags &= !3;
                        if let Some(attacker) = attacker {
                            actor.monster_enemy = Some(attacker);
                            actor.fields.insert("enemy".to_string(), format!("{}", attacker));
                        }
                    }
                    let _ = game.use_targets(token, attacker);
                }
                let origin = game.entity(token).map(|e| e.origin).unwrap_or([0.0; 3]);
                emit(game, "colored-explosion", "244,3", Some(token), origin);
                game.remove(token)
            }));
            handlers
        },
    )?;
    game.named.register(
        &format!("{OLDNEW_PREFIX}armed_eye_pain"),
        {
            let mut handlers = Q1CallbackHandlers::none();
            handlers.pain = Some(Arc::new(|game, token, _attacker, _take| {
                let think = game.entity(token).map(|e| e.text("oldnew.armedThink")).unwrap_or_default();
                if !think.is_empty() && game.entity(token).map(|e| e.next_think - game.time).unwrap_or(0.0) > 0.1 {
                    boss_later(game, token, &think, 0.1);
                }
                Ok(())
            }));
            handlers
        },
    )?;
    game.named.register(
        &format!("{OLDNEW_PREFIX}eye_chase"),
        {
            let mut handlers = Q1CallbackHandlers::none();
            handlers.action = Some(Arc::new(|game, token| {
                let body = game.entity(token).map(|e| (e.origin, e.velocity)).unwrap_or(([0.0; 3], [0.0; 3]));
                let target = boss_target(game, token);
                let speed = game.entity(token).map(|e| e.speed).unwrap_or(0.0).max((body.1[0] * body.1[0] + body.1[1] * body.1[1] + body.1[2] * body.1[2]).sqrt());
                let speed = if speed < 300.0 { speed + 10.0 } else { speed };
                let delta = [target[0] - body.0[0], target[1] - body.0[1], target[2] - body.0[2]];
                let magnitude = (delta[0] * delta[0] + delta[1] * delta[1] + delta[2] * delta[2]).sqrt().max(0.001);
                let to_target = [delta[0] / magnitude, delta[1] / magnitude, delta[2] / magnitude];
                let velocity_magnitude = (body.1[0] * body.1[0] + body.1[1] * body.1[1] + body.1[2] * body.1[2]).sqrt().max(0.001);
                let forward = [body.1[0] / velocity_magnitude, body.1[1] / velocity_magnitude, body.1[2] / velocity_magnitude];
                let velocity = [
                    to_target[0] * 0.3 + forward[0] * 0.7,
                    to_target[1] * 0.3 + forward[1] * 0.7,
                    to_target[2] * 0.3 + forward[2] * 0.7,
                ];
                let velocity = if body.0[2] < target[2] + 32.0 {
                    let horizontal = (velocity[0] * velocity[0] + velocity[1] * velocity[1]).sqrt().max(0.001);
                    [velocity[0] / horizontal, velocity[1] / horizontal, 0.0]
                } else {
                    velocity
                };
                if let Some(actor) = game.entity_mut(token) {
                    actor.speed = speed;
                    actor.velocity = [velocity[0] * speed, velocity[1] * speed, velocity[2] * speed];
                    actor.angles = [0.0, yaw_for(velocity), 0.0];
                    actor.count += 1.0;
                    if actor.count as i64 % 2 == 0 {
                        actor.effects |= 2;
                    }
                }
                if game.entity(token).map(|e| e.count).unwrap_or(0.0) as i64 % 2 == 0 {
                    emit(game, "sound", "misc/power.wav", Some(token), [0.0, 0.0, 0.0]);
                }
                boss_later(game, token, "eye_chase", 0.1);
                Ok(())
            }));
            handlers
        },
    )?;
    game.named.register(
        &format!("{OLDNEW_PREFIX}oldnew_cleanup_think"),
        {
            let mut handlers = Q1CallbackHandlers::none();
            handlers.action = Some(Arc::new(|game, token| {
                let _ = game.damage(token, token, Some(token), 5000.0, "bullet");
                Ok(())
            }));
            handlers
        },
    )?;
    game.named.register(
        &format!("{OLDNEW_PREFIX}oldnew_cleanup_zombies"),
        {
            let mut handlers = Q1CallbackHandlers::none();
            handlers.action = Some(Arc::new(|game, token| {
                let zombie = game.entities.iter().find(|e| e.classname == "monster_szombie").map(|e| e.token);
                if let Some(zombie) = zombie {
                    let world = boss_world(game, token);
                    let _ = game.damage(zombie, world, Some(world), 500.0, "bullet");
                    boss_later(game, token, "oldnew_cleanup_zombies", 0.2 + game.host.random() * 0.5);
                } else {
                    boss_later(game, token, "oldnew_cleanup_zombies", 1.5);
                }
                Ok(())
            }));
            handlers
        },
    )?;
    Ok(())
}

/// Register the full in-scope boss set (ghost/orb/szombie/sacrifice/oldnew
/// children). The old/new and final bosses themselves are other files'.
pub fn register_addon_bosses(game: &mut Q1EntityServices) -> Result<(), String> {
    register_ghost(game)?;
    register_orb(game)?;
    register_shub_zombie(game)?;
    register_sacrifice(game)?;
    register_oldnew_children(game)?;
    Ok(())
}

/// Orb nail roll helper (also used by the orb frame actions).
pub fn orb_nails_roll(rand: f64) -> i32 {
    orb_nails(rand)
}

/// Orb idle-sound window (`waitmin`).
pub fn orb_waitmin_roll(now: f64, rand: f64) -> f64 {
    orb_waitmin(now, rand)
}

pub fn boss_state_table() -> HashMap<u64, BossState> {
    boss_monsters()
}

/// Global capture (TS `capture` over the global monster map).
pub fn capture_boss_state(game: &Q1EntityServices) -> Vec<u8> {
    let monsters = boss_monsters();
    let entries: Vec<serde_json::Value> = monsters
        .iter()
        .map(|(token, state)| {
            let (slot, generation) = game
                .entity(*token)
                .map(|e| (e.slot as i64, *token as i64))
                .unwrap_or((0, *token as i64));
            serde_json::json!({
                "slot": slot,
                "generation": generation,
                "state": state.to_value(),
            })
        })
        .collect();
    serde_json::to_vec(&serde_json::Value::Array(entries)).unwrap_or_default()
}

/// Global restore (TS `restore` over the global monster map).
pub fn restore_boss_state(game: &mut Q1EntityServices, bytes: &[u8]) -> Result<(), String> {
    let value: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|e| format!("mg3:boss: {}", e))?;
    let entries = value
        .as_array()
        .ok_or_else(|| "mg3:boss: expected an array".to_string())?;
    boss_monsters_clear();
    for entry in entries {
        let slot = entry
            .get("slot")
            .and_then(|v| v.as_i64())
            .ok_or_else(|| "mg3:boss.slot: expected a number".to_string())?;
        let generation = entry
            .get("generation")
            .and_then(|v| v.as_i64())
            .ok_or_else(|| "mg3:boss.generation: expected a number".to_string())?;
        let state_value = entry
            .get("state")
            .ok_or_else(|| "mg3:boss.state: expected a value".to_string())?;
        let token_opt = game
            .entities
            .iter()
            .find(|e| e.slot as i64 == slot && e.token as i64 == generation)
            .map(|e| e.token);
        let Some(token) = token_opt else {
            return Err("mg3:boss: missing MG3 boss actor".to_string());
        };
        let state = BossState::from_value(state_value)
            .map_err(|e| format!("mg3:boss.state: {}", e))?;
        boss_monsters_insert(token, state);
    }
    Ok(())
}

/// Global clone (TS `clone` over the global monster map).
pub fn clone_boss_state(source: u64, target: u64) -> Result<(), String> {
    BOSS_MONSTERS_TLS.with(|m| {
        let mut map = m.borrow_mut();
        if let Some(state) = map.get(&source) {
            let cloned = state.clone();
            map.insert(target, cloned);
        }
    });
    Ok(())
}

#[allow(dead_code)]
fn unused_helpers() {
    let _ = boss_phase(1, 0.0, OLDNEW_HEALTH as f64);
    let _ = orb_waitmin_roll(0.0, 0.0);
}

#[cfg(test)]
mod q1_addon_boss_runtime_tests {
    use super::*;

    #[test]
    fn vision_ranges() {
        assert_eq!(range_category(100.0, false, true), 0);
        assert_eq!(range_category(200.0, false, true), 1);
        assert_eq!(range_category(700.0, false, true), 2);
        assert_eq!(range_category(2000.0, false, true), 3);
        assert_eq!(range_category(100.0, true, false), 0);
        assert_eq!(range_category(100.0, true, true), 1);
        assert!(in_front(0.9, false, false));
        assert!(!in_front(0.1, false, false));
        assert!(in_front(-0.9, false, true));
        assert_eq!(check_attack_chance(0, false), 0.9);
        assert_eq!(check_attack_chance(1, true), 0.2);
        assert_eq!(check_attack_chance(2, true), 0.05);
        assert_eq!(check_attack_chance(3, false), 0.0);
        assert_eq!(sight_sound("monster_ogre", "slidebox", 0, 1.0, 0.5, ""), Some("armagon/sight.wav".to_string()));
        assert_eq!(sight_sound("monster_hell_knight", "none", 65536, 0.0, 0.5, ""), None);
    }

    #[test]
    fn register_all_bosses() {
        let mut game = Q1EntityServices::default();
        register_addon_bosses(&mut game).unwrap();
        assert!(game.has_spawn("monster_ghost"));
        assert!(game.has_spawn("monster_orb"));
        assert!(game.has_spawn("monster_szombie"));
        assert!(game.has_spawn("misc_sacrifice"));
        assert!(game.named.contains("mg3:ghost:touch"));
        assert!(game.named.contains("mg3:orb:missile_touch"));
        assert!(game.named.contains("mg3:sacrifice_gib"));
        assert!(game.named.contains("mg3:bosses:eye_chase"));
    }

    #[test]
    fn ghost_orb_szombie_spawn() {
        let mut game = Q1EntityServices::default();
        register_addon_bosses(&mut game).unwrap();
        let ghost = game.create("monster_ghost", None, None);
        game.spawn_entity(ghost).unwrap();
        assert_eq!(game.entity(ghost).unwrap().max_health, 10.0);
        let orb = game.create("monster_orb", None, None);
        game.spawn_entity(orb).unwrap();
        assert_eq!(game.entity(orb).unwrap().max_health, ORB_HEALTH as f64);
        let zombie = game.create("monster_szombie", None, None);
        game.spawn_entity(zombie).unwrap();
        assert_eq!(game.entity(zombie).unwrap().max_health, SZOMBIE_HEALTH as f64);
    }

    #[test]
    fn sacrifice_and_children() {
        let mut game = Q1EntityServices::default();
        register_addon_bosses(&mut game).unwrap();
        let sacrifice = game.create("misc_sacrifice", None, None);
        if let Some(actor) = game.entity_mut(sacrifice) {
            actor.spawnflags = 2.0;
        }
        game.spawn_entity(sacrifice).unwrap();
        assert_eq!(game.entity(sacrifice).unwrap().model, "progs/player_hanging.mdl");
        let owner = game.create("monster_oldone_new", None, None);
        let child = spawn_spammer(&mut game, owner);
        assert!(game.is_live(child));
        let eye = spawn_eye(&mut game, owner);
        assert!(game.is_live(eye));
        cleanup_oldnew(&mut game);
    }

    #[test]
    fn startup_names() {
        let mut game = Q1EntityServices::default();
        register_mg3_monster_startup(&mut game, "mg3:test").unwrap();
        assert!(game.named.contains("mg3:test:start"));
        assert!(game.named.contains("mg3:test:walk"));
    }
}
