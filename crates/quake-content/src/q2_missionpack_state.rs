// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 missionpack + rerelease checkpoint state. Port of
//! `src/content/q2/missionpacks/players.ts` (Rogue lava coop spawns),
//! `src/content/q2/missionpacks/entities/types.ts`
//! (`Q2MissionPackEntityHooks`), `src/content/q2/missionpacks/monsters/state.ts`
//! (`RogueMonsterState`, `Q2MissionPackMonsterState` and its
//! checkpoint) and `src/content/q2/rerelease/checkpoint.ts`
//! (`Q2RereleasePlayersCheckpoint`, `Q2RereleaseModuleCheckpoint`).
//!
//! Spawn selection, actor-reference save/restore and the checkpoint
//! shapes are exact pure ports. Live entity/body/combat tables
//! stay host-owned behind the `RogueSpawnHost` / actor-resolver
//! seams; the hook traits are host-shaped exactly as in TS.

use crate::q2_checkpoint::{checkpoint_error, save_actor, SavedActor};
use std::collections::{HashMap, HashSet};

/// Live actor id: `(slot, generation)` (`ActorId`).
pub type ActorId = (i32, i32);
/// Live vector (`Vec3`).
pub type Vec3 = [f64; 3];

// ---------------------------------------------------------------------------
// Vector helpers (`fields.ts`: `add`, `subtract`, `scale`, `length` f64)
// ---------------------------------------------------------------------------

/// `add`.
pub fn vec_add(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
/// `subtract`.
pub fn vec_subtract(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
/// `scale`.
pub fn vec_scale(a: Vec3, s: f64) -> Vec3 {
    [a[0] * s, a[1] * s, a[2] * s]
}
/// `length` (`hypot3`).
pub fn vec_length(a: Vec3) -> f64 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}

// ---------------------------------------------------------------------------
// Rogue lava coop spawns (`missionpacks/players.ts`)
// ---------------------------------------------------------------------------

/// Q2 edition (`Q2GameOptions["edition"]`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edition {
    Classic,
    Rerelease,
}

/// Game mode (`Q2GameOptions["mode"]`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameMode {
    Singleplayer,
    Coop,
    Deathmatch,
}

/// Lava spawn classname.
pub const LAVA_CLASSNAME: &str = "info_player_coop_lava";
/// Lava door classname.
pub const LAVA_DOOR_CLASSNAME: &str = "func_door";
/// Lava door spawnflag bit (`spawnflags & 2`).
pub const LAVA_DOOR_FLAG: i32 = 2;
/// Lava contents mask (`pointContents & 56`).
pub const LAVA_CONTENTS_MASK: i32 = 56;
/// Initial `lavaTop`.
pub const LAVA_INIT_TOP: f64 = -99999.0;
/// Initial `lowest`.
pub const LAVA_INIT_LOWEST: f64 = 999999.0;
/// Initial `distance`.
pub const LAVA_INIT_FAR: f64 = 9999999.0;
/// Spawn-point scan cap (`count > 64` breaks).
pub const LAVA_MAX_POINTS: i32 = 64;
/// Apex raise (`lavaTop += 64`).
pub const LAVA_RAISE: f64 = 64.0;
/// Minimum player distance (`distance > 32`).
pub const LAVA_MIN_DISTANCE: f64 = 32.0;
/// Spawn lift (`z + 9`).
pub const LAVA_LIFT: f64 = 9.0;
/// Lava maps (`rmine2`, `rmine2p`).
pub const LAVA_MAPS: &[&str] = &["rmine2", "rmine2p"];

/// `func_door` lava candidate (`Q2Entity` + `BodyState` subset).
#[derive(Clone, Debug, PartialEq)]
pub struct LavaDoor {
    pub classname: String,
    pub spawnflags: i32,
    pub origin: Vec3,
    pub bounds_min: Vec3,
    pub bounds_max: Vec3,
}

/// `info_player_coop_lava` point (`Q2Entity` + `BodyState` subset).
#[derive(Clone, Debug, PartialEq)]
pub struct LavaPoint {
    pub classname: String,
    pub origin: Vec3,
    pub angles: Vec3,
}

/// Live player body for distance checks (`BodyState` + health).
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerBody {
    pub origin: Vec3,
    /// `combat?.health ?? 0`.
    pub health: Option<f64>,
}

/// `spawn`: admits `info_player_coop_lava` only in classic; removes
/// it outside coop. `should_remove` mirrors `game.remove(entity)`.
pub fn rogue_spawn_admits(
    edition: Edition,
    classname: &str,
    mode: GameMode,
    should_remove: &mut bool,
) -> bool {
    if edition != Edition::Classic || classname != LAVA_CLASSNAME {
        return false;
    }
    if mode != GameMode::Coop {
        *should_remove = true;
    }
    true
}

/// `selectSpawn`: highest lava apex + 64, then the lowest
/// `info_player_coop_lava` point above it farther than 32 from
/// every living player.
pub fn rogue_select_spawn(
    edition: Edition,
    mode: GameMode,
    map_name: &str,
    lavas: &[LavaDoor],
    points: &[LavaPoint],
    players: &[PlayerBody],
    point_contents: &impl Fn(Vec3) -> i32,
) -> Option<(Vec3, Vec3, usize)> {
    if edition != Edition::Classic || mode != GameMode::Coop {
        return None;
    }
    let map_lower = map_name.to_lowercase();
    if !LAVA_MAPS.contains(&map_lower.as_str()) {
        return None;
    }
    let mut lava_top = LAVA_INIT_TOP;
    let mut highest: Option<usize> = None;
    for (index, lava) in lavas.iter().enumerate() {
        if lava.classname != LAVA_DOOR_CLASSNAME || (lava.spawnflags & LAVA_DOOR_FLAG) == 0 {
            continue;
        }
        let center = vec_add(
            lava.origin,
            vec_scale(vec_add(lava.bounds_min, lava.bounds_max), 0.5),
        );
        if (point_contents(center) & LAVA_CONTENTS_MASK) != 0
            && lava.origin[2] + lava.bounds_max[2] > lava_top
        {
            lava_top = lava.origin[2] + lava.bounds_max[2];
            highest = Some(index);
        }
    }
    let _ = highest;
    if highest.is_none() {
        return None;
    }
    lava_top += LAVA_RAISE;
    let mut count = 0i32;
    let mut lowest = LAVA_INIT_LOWEST;
    let mut selected: Option<usize> = None;
    for (index, point) in points.iter().enumerate() {
        if point.classname != LAVA_CLASSNAME {
            continue;
        }
        count += 1;
        if count > LAVA_MAX_POINTS {
            break;
        }
        if point.origin[2] < lava_top {
            continue;
        }
        let mut distance = LAVA_INIT_FAR;
        for player in players {
            let health = player.health.unwrap_or(0.0);
            if health > 0.0 {
                distance = distance.min(vec_length(vec_subtract(point.origin, player.origin)));
            }
        }
        if distance > LAVA_MIN_DISTANCE && point.origin[2] < lowest {
            selected = Some(index);
            lowest = point.origin[2];
        }
    }
    let chosen = selected?;
    let point = &points[chosen];
    Some((
        [
            point.origin[0],
            point.origin[1],
            point.origin[2] + LAVA_LIFT,
        ],
        point.angles,
        chosen,
    ))
}

/// Host seam for [`rogue_select_spawn`] (`Q2GameServices` subset).
pub trait RogueSpawnHost {
    fn lavas(&self) -> Vec<LavaDoor>;
    fn points(&self) -> Vec<LavaPoint>;
    fn player_bodies(&self) -> Vec<PlayerBody>;
    fn point_contents(&self, point: Vec3) -> i32;
}

// ---------------------------------------------------------------------------
// Missionpack entity hooks (`missionpacks/entities/types.ts`)
// ---------------------------------------------------------------------------

/// Minimal `Q2Entity` view for missionpack entity hooks.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2Entity {
    pub actor: ActorId,
    pub classname: String,
}

/// Minimal `Q2GameServices` view. Full services stay host-owned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Q2GameServices {
    pub edition: Edition,
}

/// Steam / force-wall event (`Q2MissionPackEntityEvent`).
#[derive(Clone, Debug, PartialEq)]
pub enum MissionPackEntityEvent {
    Steam {
        id: i32,
        origin: Vec3,
        direction: Vec3,
        count: i32,
        color: i32,
        speed: i32,
        milliseconds: i32,
    },
    ForceWall {
        start: Vec3,
        end: Vec3,
        color: i32,
    },
}

impl MissionPackEntityEvent {
    /// Source `kind` string.
    pub fn kind(&self) -> &'static str {
        match self {
            MissionPackEntityEvent::Steam { .. } => "steam",
            MissionPackEntityEvent::ForceWall { .. } => "force-wall",
        }
    }
}

/// Mover seam (`Q2MoverModule` subset: `linear.moveTo`).
pub trait MissionPackMovers {
    fn linear_move_to(
        &self,
        entity: &Q2Entity,
        game: &Q2GameServices,
        dest: Vec3,
        next: &str,
    ) -> bool;
}

/// Ballistics seam (full `Q2Ballistics`; fire kernels stay in
/// `q2_ballistics`).
pub trait MissionPackBallistics {
    fn fire_blaster(
        &self,
        self_actor: ActorId,
        game: &Q2GameServices,
        start: Vec3,
        direction: Vec3,
        damage: f64,
        speed: f64,
        effects: i32,
        hyper: bool,
        means_of_death: i32,
    ) -> Q2Entity;
    fn fire_rocket(
        &self,
        self_actor: ActorId,
        game: &Q2GameServices,
        start: Vec3,
        direction: Vec3,
        damage: f64,
        speed: f64,
        radius: f64,
        radius_damage: f64,
    ) -> Q2Entity;
}

/// Projectile seam (`Pick<Q2MissionPackProjectiles, "spawnBadArea">`).
pub trait MissionPackProjectiles {
    fn spawn_bad_area(
        &self,
        game: &Q2GameServices,
        min: Vec3,
        max: Vec3,
        lifespan: f64,
        owner: Option<ActorId>,
    ) -> Q2Entity;
}

/// Missionpack entity hook seam (`Q2MissionPackEntityHooks`).
pub trait MissionPackEntityHooks {
    type Movers: MissionPackMovers;
    type Weapons: MissionPackBallistics;
    type Projectiles: MissionPackProjectiles;

    fn movers(&self) -> &Self::Movers;
    fn weapons(&self) -> &Self::Weapons;
    fn projectiles(&self) -> &Self::Projectiles;
    fn teleport_player(&mut self, actor: ActorId, origin: Vec3, angles: Vec3);
    fn target_anger(&mut self, monster: &Q2Entity, target: &Q2Entity, game: &Q2GameServices);
    fn emit(&self, event: &MissionPackEntityEvent);
}

/// Missionpack entity classnames (`Q2MissionPackEntities` assembly
/// is split across `q2_missionpack_entities` mover tables).
pub const MISSIONPACK_ENTITY_CLASSNAMES: &[&str] = &[
    "info_teleport_destination",
    "trigger_teleport",
    "trigger_disguise",
    "target_steam",
    "target_anger",
    "target_killplayers",
    "target_blacklight",
    "target_orb",
    "misc_nuke_core",
    "func_plat2",
    "func_door_secret2",
    "func_force_wall",
];

// ---------------------------------------------------------------------------
// Rogue monster state (`missionpacks/monsters/state.ts`)
// ---------------------------------------------------------------------------

/// Rogue monster per-actor state (`RogueMonsterState`).
#[derive(Clone, Debug, PartialEq)]
pub struct RogueMonsterState {
    pub blocked: bool,
    pub turret_orientation: f64,
    pub healer: Option<ActorId>,
    pub bad_medic1: Option<ActorId>,
    pub bad_medic2: Option<ActorId>,
    pub medic_tries: i32,
    pub chosen_reinforcements: Vec<i32>,
    pub react_to_damage_time: f64,
    pub summon_strength: f64,
    pub last_player_enemy: Option<ActorId>,
    pub bad_area: Option<ActorId>,
    pub good_guy: bool,
    pub widow_quad_until: f64,
    pub widow_double_until: f64,
    pub widow_invulnerable_until: f64,
}

impl Default for RogueMonsterState {
    fn default() -> Self {
        RogueMonsterState {
            blocked: false,
            turret_orientation: 0.0,
            healer: None,
            bad_medic1: None,
            bad_medic2: None,
            medic_tries: 0,
            chosen_reinforcements: Vec::new(),
            react_to_damage_time: 0.0,
            summon_strength: 0.0,
            last_player_enemy: None,
            bad_area: None,
            good_guy: false,
            widow_quad_until: 0.0,
            widow_double_until: 0.0,
            widow_invulnerable_until: 0.0,
        }
    }
}

/// Saved rogue monster state (`RogueMonsterState` with actor
/// references replaced by `SavedActorId`).
#[derive(Clone, Debug, PartialEq)]
pub struct SavedRogueMonsterState {
    pub blocked: bool,
    pub turret_orientation: f64,
    pub healer: Option<SavedActor>,
    pub bad_medic1: Option<SavedActor>,
    pub bad_medic2: Option<SavedActor>,
    pub medic_tries: i32,
    pub chosen_reinforcements: Vec<i32>,
    pub react_to_damage_time: f64,
    pub summon_strength: f64,
    pub last_player_enemy: Option<SavedActor>,
    pub bad_area: Option<SavedActor>,
    pub good_guy: bool,
    pub widow_quad_until: f64,
    pub widow_double_until: f64,
    pub widow_invulnerable_until: f64,
}

/// Flyer next move (`"none" | "run"`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FlyerNextMove {
    #[default]
    None,
    Run,
}

impl FlyerNextMove {
    /// Source string form.
    pub fn as_str(&self) -> &'static str {
        match self {
            FlyerNextMove::None => "none",
            FlyerNextMove::Run => "run",
        }
    }
}

/// Widow damage multiplier (`1 | 2 | 4`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WidowDamageMultiplier {
    #[default]
    One,
    Two,
    Four,
}

impl WidowDamageMultiplier {
    /// Numeric form.
    pub fn as_i32(&self) -> i32 {
        match self {
            WidowDamageMultiplier::One => 1,
            WidowDamageMultiplier::Two => 2,
            WidowDamageMultiplier::Four => 4,
        }
    }
    /// Parse a checkpoint value; anything else is invalid.
    pub fn parse(value: i32) -> Option<WidowDamageMultiplier> {
        match value {
            1 => Some(WidowDamageMultiplier::One),
            2 => Some(WidowDamageMultiplier::Two),
            4 => Some(WidowDamageMultiplier::Four),
            _ => None,
        }
    }
}

/// Saved hint node (`Q2RogueHintsCheckpoint.nodes`).
#[derive(Clone, Debug, PartialEq)]
pub struct RogueHintNode {
    pub actor: SavedActor,
    pub chain: i32,
    pub next: Option<SavedActor>,
}

/// Saved hint monster (`Q2RogueHintsCheckpoint.monsters`).
#[derive(Clone, Debug, PartialEq)]
pub struct RogueHintMonster {
    pub actor: SavedActor,
    pub goal: Option<SavedActor>,
    pub last_time: f64,
}

/// Rogue hints checkpoint (`Q2RogueHintsCheckpoint` in `hints.ts`;
/// included here because `Q2MissionPackMonstersCheckpoint.hints`
/// references it. `state.ts` always captures `null`).
#[derive(Clone, Debug, PartialEq)]
pub struct RogueHintsCheckpoint {
    pub present: bool,
    pub starts: Vec<SavedActor>,
    pub nodes: Vec<RogueHintNode>,
    pub monsters: Vec<RogueHintMonster>,
}

/// Saved monster row (`actors` element).
#[derive(Clone, Debug, PartialEq)]
pub struct SavedMonsterRow {
    pub actor: SavedActor,
    pub state: SavedRogueMonsterState,
}

/// Missionpack monsters checkpoint (`Q2MissionPackMonstersCheckpoint`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2MissionPackMonstersCheckpoint {
    pub flyer_next_move: FlyerNextMove,
    pub hints: Option<RogueHintsCheckpoint>,
    pub widow_shots_fired: i32,
    pub widow_damage_multiplier: WidowDamageMultiplier,
    pub actors: Vec<SavedMonsterRow>,
}

/// Checkpoint version (`version: 1`).
pub const MISSIONPACK_MONSTERS_CHECKPOINT_VERSION: i32 = 1;

impl RogueMonsterState {
    /// `saveQ2Actor` + snapshot of a live state.
    pub fn save(&self) -> SavedRogueMonsterState {
        SavedRogueMonsterState {
            blocked: self.blocked,
            turret_orientation: self.turret_orientation,
            healer: save_actor(self.healer),
            bad_medic1: save_actor(self.bad_medic1),
            bad_medic2: save_actor(self.bad_medic2),
            medic_tries: self.medic_tries,
            chosen_reinforcements: self.chosen_reinforcements.clone(),
            react_to_damage_time: self.react_to_damage_time,
            summon_strength: self.summon_strength,
            last_player_enemy: save_actor(self.last_player_enemy),
            bad_area: save_actor(self.bad_area),
            good_guy: self.good_guy,
            widow_quad_until: self.widow_quad_until,
            widow_double_until: self.widow_double_until,
            widow_invulnerable_until: self.widow_invulnerable_until,
        }
    }
    /// Resolve a saved state; a missing reference is an error.
    pub fn restore(
        saved: &SavedRogueMonsterState,
        resolve: &impl Fn(&SavedActor) -> Option<ActorId>,
    ) -> Result<RogueMonsterState, String> {
        let resolve_opt = |saved: &Option<SavedActor>| -> Result<Option<ActorId>, String> {
            match saved {
                None => Ok(None),
                Some(saved_actor) => Ok(Some(
                    resolve(saved_actor).ok_or_else(|| checkpoint_error(saved_actor))?,
                )),
            }
        };
        Ok(RogueMonsterState {
            blocked: saved.blocked,
            turret_orientation: saved.turret_orientation,
            healer: resolve_opt(&saved.healer)?,
            bad_medic1: resolve_opt(&saved.bad_medic1)?,
            bad_medic2: resolve_opt(&saved.bad_medic2)?,
            medic_tries: saved.medic_tries,
            chosen_reinforcements: saved.chosen_reinforcements.clone(),
            react_to_damage_time: saved.react_to_damage_time,
            summon_strength: saved.summon_strength,
            last_player_enemy: resolve_opt(&saved.last_player_enemy)?,
            bad_area: resolve_opt(&saved.bad_area)?,
            good_guy: saved.good_guy,
            widow_quad_until: saved.widow_quad_until,
            widow_double_until: saved.widow_double_until,
            widow_invulnerable_until: saved.widow_invulnerable_until,
        })
    }
}

/// Per-actor rogue monster state (`Q2MissionPackMonsterState`).
#[derive(Debug, Default)]
pub struct Q2MissionPackMonsterState {
    actors: HashMap<ActorId, RogueMonsterState>,
    bound_registries: HashSet<u64>,
    pub flyer_next_move: FlyerNextMove,
    pub widow_shots_fired: i32,
    pub widow_damage_multiplier: WidowDamageMultiplier,
}

impl Q2MissionPackMonsterState {
    /// Empty state (`flyerNextMove "none"`, shots 0, multiplier 1).
    pub fn new() -> Self {
        Self::default()
    }

    /// `bind`: registers the release callback once per actor
    /// registry (TS `WeakSet` + `onRelease`). `registry` is the
    /// host's registry identity; returns `true` when newly bound.
    /// The host wires releases to [`drop_actor`].
    pub fn bind(&mut self, registry: u64) -> bool {
        if self.bound_registries.contains(&registry) {
            return false;
        }
        self.bound_registries.insert(registry);
        true
    }

    /// Release callback: drops an actor's rogue state.
    pub fn drop_actor(&mut self, actor: ActorId) {
        self.actors.remove(&actor);
    }

    /// `get`: creates the default state on first access.
    pub fn get_or_create(&mut self, actor: ActorId) -> &mut RogueMonsterState {
        self.actors
            .entry(actor)
            .or_insert_with(RogueMonsterState::default)
    }

    /// Read-only lookup (no creation).
    pub fn get(&self, actor: ActorId) -> Option<&RogueMonsterState> {
        self.actors.get(&actor)
    }

    /// Actor count.
    pub fn len(&self) -> usize {
        self.actors.len()
    }

    /// Whether no actors are tracked.
    pub fn is_empty(&self) -> bool {
        self.actors.is_empty()
    }

    /// `capture`: snapshots live actors only; `hints` is `null`
    /// (owned by `Q2RogueHints`).
    pub fn capture(&self, is_live: &impl Fn(ActorId) -> bool) -> Q2MissionPackMonstersCheckpoint {
        let mut actors = Vec::new();
        for (actor, state) in &self.actors {
            if !is_live(*actor) {
                continue;
            }
            actors.push(SavedMonsterRow {
                actor: SavedActor {
                    slot: actor.0,
                    generation: actor.1,
                },
                state: state.save(),
            });
        }
        Q2MissionPackMonstersCheckpoint {
            flyer_next_move: self.flyer_next_move,
            hints: None,
            widow_shots_fired: self.widow_shots_fired,
            widow_damage_multiplier: self.widow_damage_multiplier,
            actors,
        }
    }

    /// `restore`: clears, then re-admits each saved actor through
    /// `restoreQ2Actor` (`resolve` fails the whole restore).
    pub fn restore(
        &mut self,
        checkpoint: &Q2MissionPackMonstersCheckpoint,
        resolve: &impl Fn(&SavedActor) -> Option<ActorId>,
    ) -> Result<(), String> {
        self.actors.clear();
        self.flyer_next_move = checkpoint.flyer_next_move;
        self.widow_shots_fired = checkpoint.widow_shots_fired;
        self.widow_damage_multiplier = checkpoint.widow_damage_multiplier;
        for row in &checkpoint.actors {
            let actor = resolve(&row.actor).ok_or_else(|| checkpoint_error(&row.actor))?;
            let state = RogueMonsterState::restore(&row.state, resolve)?;
            self.actors.insert(actor, state);
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Rerelease checkpoint (`rerelease/checkpoint.ts` + `types.ts`/`campaign.ts`/
// `goals.ts`/`q64/index.ts` shapes it references)
// ---------------------------------------------------------------------------

/// Checkpoint version (`version: 1` literals).
pub const RERELEASE_CHECKPOINT_VERSION: i32 = 1;

/// Surface fog (`Q2Fog`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2Fog {
    pub density: f64,
    pub color: Vec3,
    pub sky_factor: f64,
}

/// Height fog (`Q2HeightFog`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2HeightFog {
    pub start_color: Vec3,
    pub start_distance: f64,
    pub end_color: Vec3,
    pub end_distance: f64,
    pub falloff: f64,
    pub density: f64,
}

/// Fog state (`Q2FogState`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2FogState {
    pub fog: Q2Fog,
    pub height_fog: Q2HeightFog,
}

impl Default for Q2FogState {
    /// `createQ2Fog` (all zeros).
    fn default() -> Self {
        Q2FogState {
            fog: Q2Fog {
                density: 0.0,
                color: [0.0, 0.0, 0.0],
                sky_factor: 0.0,
            },
            height_fog: Q2HeightFog {
                start_color: [0.0, 0.0, 0.0],
                start_distance: 0.0,
                end_color: [0.0, 0.0, 0.0],
                end_distance: 0.0,
                falloff: 0.0,
                density: 0.0,
            },
        }
    }
}

/// Rerelease options (`Q2RereleaseOptions`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2RereleaseOptions {
    pub coop_squad_respawn: bool,
    pub coop_instanced_items: bool,
    pub coop_lives: bool,
    pub coop_num_lives: i32,
    pub deathmatch_force_respawn: bool,
    pub deathmatch_no_fall_damage: bool,
    pub deathmatch_spawn_farthest: bool,
    pub deathmatch_force_respawn_time: f64,
    pub deathmatch_allow_exit: bool,
    pub coop_player_collision: bool,
    pub auto_save_minimum_time: f64,
}

impl Default for Q2RereleaseOptions {
    /// `createQ2RereleaseOptions` defaults.
    fn default() -> Self {
        Q2RereleaseOptions {
            coop_squad_respawn: true,
            coop_instanced_items: true,
            coop_lives: false,
            coop_num_lives: 2,
            deathmatch_force_respawn: false,
            deathmatch_no_fall_damage: false,
            deathmatch_spawn_farthest: true,
            deathmatch_force_respawn_time: 0.0,
            deathmatch_allow_exit: false,
            coop_player_collision: false,
            auto_save_minimum_time: 60.0,
        }
    }
}

/// Coop respawn state (`Q2CoopRespawnState`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CoopRespawnState {
    #[default]
    None,
    InCombat,
    BadArea,
    Blocked,
    Waiting,
    NoLives,
}

impl CoopRespawnState {
    /// Source string form.
    pub fn as_str(&self) -> &'static str {
        match self {
            CoopRespawnState::None => "none",
            CoopRespawnState::InCombat => "in-combat",
            CoopRespawnState::BadArea => "bad-area",
            CoopRespawnState::Blocked => "blocked",
            CoopRespawnState::Waiting => "waiting",
            CoopRespawnState::NoLives => "no-lives",
        }
    }
    /// Parse a source string; unknown defaults to `None`.
    pub fn parse(value: &str) -> CoopRespawnState {
        match value {
            "in-combat" => CoopRespawnState::InCombat,
            "bad-area" => CoopRespawnState::BadArea,
            "blocked" => CoopRespawnState::Blocked,
            "waiting" => CoopRespawnState::Waiting,
            "no-lives" => CoopRespawnState::NoLives,
            _ => CoopRespawnState::None,
        }
    }
}

/// Pending landmark (`Omit<Q2LandmarkCarry, "player">`).
#[derive(Clone, Debug, PartialEq)]
pub struct PendingLandmark {
    pub name: String,
    pub relative_origin: Vec3,
    pub relative_velocity: Vec3,
    pub relative_view_angles: Vec3,
}

/// Rerelease player state snapshot (`Q2RereleasePlayerState`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2RereleasePlayerState {
    pub spawned: bool,
    pub game_help1_changed: i32,
    pub game_help2_changed: i32,
    pub help_changed: i32,
    pub help_time: f64,
    pub invisibility_until: f64,
    pub invisibility_fade_until: f64,
    pub slime_debounce: f64,
    pub animation_time: f64,
    pub flash_time: f64,
    pub flashes: i32,
    pub last_damage_until: f64,
    pub last_firing_until: f64,
    pub lives: i32,
    pub coop_respawn_state: CoopRespawnState,
    pub flashlight: bool,
    pub fog: Q2FogState,
    pub wanted_fog: Q2FogState,
    pub fog_transition: f64,
    pub bob_skip: bool,
    pub auto_switch: i32,
    pub auto_shield: i32,
    pub dogtag: String,
    pub impact_delta: f64,
    pub on_ladder: bool,
    pub grapple_released_until: f64,
    pub grapple_attached: bool,
    pub slow_view_angles: Vec3,
    pub quake_time: f64,
    pub wind_sound_time: f64,
    pub awaiting_respawn: bool,
    pub respawn_timeout: f64,
    pub pending_landmark: Option<PendingLandmark>,
    pub help_location: Vec3,
    pub help_image: String,
    pub help_points: Vec<Vec3>,
    pub help_index: i32,
    pub help_draw_time: f64,
    pub help_marker_until: f64,
    pub seat: i32,
    pub social_id: String,
}

impl Default for Q2RereleasePlayerState {
    fn default() -> Self {
        Q2RereleasePlayerState {
            spawned: false,
            game_help1_changed: 0,
            game_help2_changed: 0,
            help_changed: 0,
            help_time: 0.0,
            invisibility_until: 0.0,
            invisibility_fade_until: 0.0,
            slime_debounce: 0.0,
            animation_time: 0.0,
            flash_time: 0.0,
            flashes: 0,
            last_damage_until: 0.0,
            last_firing_until: 0.0,
            lives: 0,
            coop_respawn_state: CoopRespawnState::None,
            flashlight: false,
            fog: Q2FogState::default(),
            wanted_fog: Q2FogState::default(),
            fog_transition: 0.0,
            bob_skip: false,
            auto_switch: 0,
            auto_shield: -1,
            dogtag: String::new(),
            impact_delta: 0.0,
            on_ladder: false,
            grapple_released_until: 0.0,
            grapple_attached: false,
            slow_view_angles: [0.0, 0.0, 0.0],
            quake_time: 0.0,
            wind_sound_time: 0.0,
            awaiting_respawn: false,
            respawn_timeout: 0.0,
            pending_landmark: None,
            help_location: [0.0, 0.0, 0.0],
            help_image: "friend".to_string(),
            help_points: Vec::new(),
            help_index: 0,
            help_draw_time: 0.0,
            help_marker_until: 0.0,
            seat: 0,
            social_id: String::new(),
        }
    }
}

/// Campaign level entry (`Q2RereleaseLevelEntry`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2RereleaseLevelEntry {
    pub map: String,
    pub name: String,
    pub visit_order: i32,
    pub total_secrets: i32,
    pub found_secrets: i32,
    pub total_monsters: i32,
    pub killed_monsters: i32,
    pub time: f64,
}

/// Campaign mission (`Q2RereleaseCampaignState["mission"]`).
#[derive(Clone, Debug, PartialEq)]
pub struct RereleaseMission {
    pub primary: String,
    pub secondary: String,
    pub primary_changes: i32,
    pub secondary_changes: i32,
}

impl Default for RereleaseMission {
    fn default() -> Self {
        RereleaseMission {
            primary: String::new(),
            secondary: String::new(),
            primary_changes: 0,
            secondary_changes: 0,
        }
    }
}

/// Q64 eye state (`EyeState`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q64EyeState {
    pub neutral_angles: Vec3,
    pub eye_position: Vec3,
    pub vision_cone: f64,
}

/// Q64 camera state (`CameraState`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q64CameraState {
    pub remaining: f64,
    pub distance: f64,
    pub speed: f64,
    pub angles: Vec3,
}

/// Q64 dummy state (`DummyState`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q64DummyState {
    pub fade_remaining: f64,
    pub fade_duration: f64,
    pub fading: bool,
}

/// Q64 checkpoint (`Q2RereleaseQ64Checkpoint`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2RereleaseQ64Checkpoint {
    pub eyes: Vec<(SavedActor, Q64EyeState)>,
    pub cameras: Vec<(SavedActor, Q64CameraState)>,
    pub dummies: Vec<(SavedActor, Q64DummyState)>,
}

/// Goals checkpoint (`Q2RereleaseGoalsCheckpoint`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2RereleaseGoalsCheckpoint {
    pub goals: Option<String>,
    pub goal_number: i32,
}

/// Saved player row (`players` element).
#[derive(Clone, Debug, PartialEq)]
pub struct SavedPlayerRow {
    pub actor: SavedActor,
    pub state: Q2RereleasePlayerState,
}

/// Saved squad spawn (`squadSpawns` element).
#[derive(Clone, Debug, PartialEq)]
pub struct SavedSquadSpawn {
    pub actor: SavedActor,
    pub origin: Vec3,
    pub angles: Vec3,
}

/// Rerelease players checkpoint (`Q2RereleasePlayersCheckpoint`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2RereleasePlayersCheckpoint {
    pub options: Q2RereleaseOptions,
    pub coop_restart_time: f64,
    pub deadly_kill_box: bool,
    pub intermission_flags: i32,
    pub intermission_fade_until: Option<f64>,
    pub intermission_camera: Option<(Vec3, Vec3)>,
    pub intermission_camera_set: bool,
    pub players: Vec<SavedPlayerRow>,
    pub squad_spawns: Vec<SavedSquadSpawn>,
}

/// Intermission camera (`intermissionCamera` with saved actor? no).
/// The TS field is `{ origin, angles } | null`; the Rust field
/// above carries origin/angles directly. This alias keeps the
/// checkpoint shape explicit for the module checkpoint.

/// Sky (`sky`).
#[derive(Clone, Debug, PartialEq)]
pub struct RereleaseSky {
    pub name: String,
    pub rotation: f64,
    pub auto_rotate: bool,
    pub axis: Vec3,
}

/// POI (`poi`).
#[derive(Clone, Debug, PartialEq)]
pub struct RereleasePoi {
    pub actor: SavedActor,
    pub origin: Vec3,
    pub image: String,
    pub dynamic: Option<SavedActor>,
}

/// Health bar row (`healthBars` element).
#[derive(Clone, Debug, PartialEq)]
pub struct HealthBar {
    pub controller: SavedActor,
    pub target: SavedActor,
    pub dead_until: Option<f64>,
}

/// Health target row (`healthTargets` element).
#[derive(Clone, Debug, PartialEq)]
pub struct HealthTarget {
    pub controller: SavedActor,
    pub target: SavedActor,
}

/// Picked-up row (`pickedUpBy` element).
#[derive(Clone, Debug, PartialEq)]
pub struct PickedUpBy {
    pub actor: SavedActor,
    pub slots: Vec<i32>,
}

/// Trigger sound row (`triggerSoundTimes` element).
#[derive(Clone, Debug, PartialEq)]
pub struct TriggerSoundTime {
    pub actor: SavedActor,
    pub time: f64,
}

/// Light row (`lights` element).
#[derive(Clone, Debug, PartialEq)]
pub struct LightRow {
    pub actor: SavedActor,
    pub active: bool,
}

/// Campaign snapshot (`campaign`).
#[derive(Clone, Debug, PartialEq)]
pub struct RereleaseCampaignSnapshot {
    pub cross_unit_flags: i32,
    pub visited_maps: Vec<String>,
    pub levels: Vec<Q2RereleaseLevelEntry>,
    pub mission: RereleaseMission,
}

/// Rerelease module checkpoint (`Q2RereleaseModuleCheckpoint`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2RereleaseModuleCheckpoint {
    pub world_fog: Q2FogState,
    pub story: String,
    pub sky: RereleaseSky,
    pub poi: Option<RereleasePoi>,
    pub poi_stage: i32,
    pub last_auto_save: f64,
    pub campaign: RereleaseCampaignSnapshot,
    pub health_bars: Vec<Option<HealthBar>>,
    pub health_targets: Vec<HealthTarget>,
    pub picked_up_by: Vec<PickedUpBy>,
    pub trigger_sound_times: Vec<TriggerSoundTime>,
    pub q64: Q2RereleaseQ64Checkpoint,
    pub lights: Vec<LightRow>,
    pub goals: Q2RereleaseGoalsCheckpoint,
}

#[cfg(test)]
mod missionpack_state_tests {
    use super::*;

    #[test]
    fn lava_spawn_gate() {
        let mut remove = false;
        assert!(rogue_spawn_admits(
            Edition::Classic,
            "info_player_coop_lava",
            GameMode::Coop,
            &mut remove
        ));
        assert!(!remove);
        assert!(rogue_spawn_admits(
            Edition::Classic,
            "info_player_coop_lava",
            GameMode::Deathmatch,
            &mut remove
        ));
        assert!(remove);
        remove = false;
        assert!(!rogue_spawn_admits(
            Edition::Rerelease,
            "info_player_coop_lava",
            GameMode::Coop,
            &mut remove
        ));
        assert!(!rogue_spawn_admits(
            Edition::Classic,
            "info_player_deathmatch",
            GameMode::Coop,
            &mut remove
        ));
    }

    #[test]
    fn lava_select_highest() {
        let lavas = vec![
            LavaDoor {
                classname: "func_door".to_string(),
                spawnflags: 2,
                origin: [0.0, 0.0, 0.0],
                bounds_min: [-16.0, -16.0, -16.0],
                bounds_max: [16.0, 16.0, 16.0],
            },
            LavaDoor {
                classname: "func_door".to_string(),
                spawnflags: 2,
                origin: [100.0, 0.0, 100.0],
                bounds_min: [-16.0, -16.0, -16.0],
                bounds_max: [16.0, 16.0, 16.0],
            },
            LavaDoor {
                classname: "func_door".to_string(),
                spawnflags: 0,
                origin: [200.0, 0.0, 200.0],
                bounds_min: [-16.0, -16.0, -16.0],
                bounds_max: [16.0, 16.0, 16.0],
            },
        ];
        let points = vec![
            LavaPoint {
                classname: "info_player_coop_lava".to_string(),
                origin: [0.0, 0.0, 200.0],
                angles: [0.0, 90.0, 0.0],
            },
            LavaPoint {
                classname: "info_player_coop_lava".to_string(),
                origin: [10.0, 0.0, 190.0],
                angles: [0.0, 0.0, 0.0],
            },
        ];
        let players: Vec<PlayerBody> = Vec::new();
        let got = rogue_select_spawn(
            Edition::Classic,
            GameMode::Coop,
            "RMine2",
            &lavas,
            &points,
            &players,
            &|_| 56,
        )
        .unwrap();
        // Highest apex is 100+16=116 (+64=180); both points above, lowest wins (190).
        assert_eq!(got.2, 1);
        assert_eq!(got.0, [10.0, 0.0, 199.0]);
        assert_eq!(got.1, [0.0, 0.0, 0.0]);
        // Wrong map / edition / mode.
        assert!(rogue_select_spawn(
            Edition::Rerelease,
            GameMode::Coop,
            "rmine2",
            &lavas,
            &points,
            &players,
            &|_| 56
        )
        .is_none());
        assert!(rogue_select_spawn(
            Edition::Classic,
            GameMode::Coop,
            "q2ctf1",
            &lavas,
            &points,
            &players,
            &|_| 56
        )
        .is_none());
        // No lava contents -> none.
        assert!(rogue_select_spawn(
            Edition::Classic,
            GameMode::Coop,
            "rmine2",
            &lavas,
            &points,
            &players,
            &|_| 0
        )
        .is_none());
    }

    #[test]
    fn lava_select_distance() {
        let lavas = vec![LavaDoor {
            classname: "func_door".to_string(),
            spawnflags: 2,
            origin: [0.0, 0.0, 0.0],
            bounds_min: [-16.0, -16.0, -16.0],
            bounds_max: [16.0, 16.0, 16.0],
        }];
        let points = vec![
            LavaPoint {
                classname: "info_player_coop_lava".to_string(),
                origin: [0.0, 0.0, 100.0],
                angles: [0.0, 0.0, 0.0],
            },
            LavaPoint {
                classname: "info_player_coop_lava".to_string(),
                origin: [200.0, 0.0, 90.0],
                angles: [0.0, 0.0, 0.0],
            },
        ];
        // Player at [5,0,100] is 5 from first point (too close), far from second.
        let players = vec![PlayerBody {
            origin: [5.0, 0.0, 100.0],
            health: Some(100.0),
        }];
        let got = rogue_select_spawn(
            Edition::Classic,
            GameMode::Coop,
            "rmine2p",
            &lavas,
            &points,
            &players,
            &|_| 56,
        )
        .unwrap();
        assert_eq!(got.2, 1);
        // Dead player does not block.
        let players = vec![PlayerBody {
            origin: [5.0, 0.0, 100.0],
            health: Some(0.0),
        }];
        let got = rogue_select_spawn(
            Edition::Classic,
            GameMode::Coop,
            "rmine2p",
            &lavas,
            &points,
            &players,
            &|_| 56,
        )
        .unwrap();
        assert_eq!(got.2, 1);
    }

    #[test]
    fn monster_state_roundtrip() {
        let mut state = Q2MissionPackMonsterState::new();
        assert!(state.bind(1));
        assert!(!state.bind(1));
        assert!(state.bind(2));
        {
            let s = state.get_or_create((7, 3));
            s.blocked = true;
            s.turret_orientation = 90.0;
            s.healer = Some((8, 1));
            s.medic_tries = 2;
            s.chosen_reinforcements = vec![1, 2, 3];
        }
        state.flyer_next_move = FlyerNextMove::Run;
        state.widow_shots_fired = 5;
        state.widow_damage_multiplier = WidowDamageMultiplier::Two;
        let checkpoint = state.capture(&|actor| actor == (7, 3));
        assert_eq!(checkpoint.actors.len(), 1);
        assert_eq!(checkpoint.flyer_next_move, FlyerNextMove::Run);
        assert!(checkpoint.hints.is_none());
        let mut restored = Q2MissionPackMonsterState::new();
        restored
            .restore(&checkpoint, &|s: &SavedActor| Some((s.slot, s.generation)))
            .unwrap();
        let row = restored.get((7, 3)).unwrap();
        assert!(row.blocked);
        assert_eq!(row.healer, Some((8, 1)));
        assert_eq!(row.chosen_reinforcements, vec![1, 2, 3]);
        assert_eq!(restored.widow_shots_fired, 5);
        assert_eq!(restored.widow_damage_multiplier.as_i32(), 2);
        // Missing actor fails.
        let mut bad = Q2MissionPackMonsterState::new();
        assert!(bad.restore(&checkpoint, &|_| None).is_err());
        // Drop on release.
        restored.drop_actor((7, 3));
        assert!(restored.is_empty());
        assert_eq!(
            WidowDamageMultiplier::parse(4),
            Some(WidowDamageMultiplier::Four)
        );
        assert_eq!(WidowDamageMultiplier::parse(3), None);
    }

    #[test]
    fn rerelease_defaults() {
        let opts = Q2RereleaseOptions::default();
        assert!(opts.coop_squad_respawn);
        assert!(!opts.coop_lives);
        assert_eq!(opts.coop_num_lives, 2);
        assert_eq!(opts.auto_save_minimum_time, 60.0);
        let fog = Q2FogState::default();
        assert_eq!(fog.fog.density, 0.0);
        let player = Q2RereleasePlayerState::default();
        assert_eq!(player.auto_shield, -1);
        assert_eq!(player.help_image, "friend");
        assert_eq!(
            CoopRespawnState::parse("in-combat"),
            CoopRespawnState::InCombat
        );
        assert_eq!(CoopRespawnState::parse("nope"), CoopRespawnState::None);
        assert_eq!(MISSIONPACK_MONSTERS_CHECKPOINT_VERSION, 1);
        assert_eq!(RERELEASE_CHECKPOINT_VERSION, 1);
    }
}
