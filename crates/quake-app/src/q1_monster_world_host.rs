// NEEDS-LIB-REGISTRATION
// SPDX-License-Identifier: GPL-2.0-or-later
//! Real [`MonsterHost`] over the installed Q1 BSP.
//!
//! Port leg for the TS monster host seam (`content/q1/base/monsters.ts`
//! `game.host.*` / `game.health` / `game.sound` / `game.schedule`):
//! `bodies` come from a `quake-world` [`BodyTable`], `combat` from the
//! `quake-world` gameplay authority kernel
//! ([`quake_world::authority::apply_damage`]), and `visible`/
//! `clear_shot`/`can_damage` from the installed map hull ([`Q1Hull`],
//! the same world-model clip hull `Q1WorldHost::install_map` builds via
//! `q1_hull_from_bsp`). Compared to `LiveMonsterHost` (stubbed health/
//! visible/players) and `MockHost` (recorded closures):
//!
//! * health is the live authority [`CombatState`] health, not `0`;
//! * visible/clear_shot/can_damage are real BSP point traces, not
//!   `false`/`true` literals;
//! * players are admitted slots, not an empty list;
//! * move_to_goal/walk_move are real hull steps over the BSP
//!   (`quake-movement` `q1_monster_decisions` gate + step shape), not
//!   no-ops;
//! * deal_damage/radius_damage commit through the armor kernel,
//!   set_health/set_velocity write the live tables, and spawn/sound
//!   publish bodies + emit [`Q1HostEvent`]s instead of discarding.
//!
//! Orchestrator wiring (single file, no other edits):
//!
//! ```text
//! let host = Arc::new(Q1MonsterWorldHost::new(seed));
//! let install = host.install_map(&bsp_bytes, "id1/maps/e2m2.bsp")?;
//! host.sync_from_services(&services);
//! host.set_time(services.time);
//! let mut driver = MonsterDriver::new(slot, classname, origin, "base")?;
//! driver.play(&mut *host.clone_for_driver(), "ogre_stand1", false)?;
//! ```
//!
//! `Q1MonsterWorldHost` is interior-mutable (`&self` behind mutexes,
//! mirroring [`Q1WorldHost`](crate::q1_world_host::Q1WorldHost)) so it
//! can be shared as `Arc<Q1MonsterWorldHost>` and used through the
//! `&mut self` [`MonsterHost`] dispatch without borrowing the services.
//! Until `install_map` decodes a Q1 BSP the host fails open for
//! `visible`/`clear_shot` (no geometry to block, same as
//! [`Q1WorldHost`](crate::q1_world_host::Q1WorldHost)) and fails closed
//! for movement (no hull, no step — never a synthetic teleport).
//!
//! Actor identity: [`MonsterHost`] addresses actors by `u32` slot
//! (`MonsterDriver.entity`); the host mints one [`ActorId`] per slot
//! (like `Q1WorldHost` mints per `u64` token) and keeps a
//! `slot -> token` map from [`Q1MonsterWorldHost::sync_from_services`]
//! so the movement provider can join BSP hulls with the crate's
//! entity ledger (`slot` <-> `Q1EntityServices` token).

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use quake_content::q1_entity_services::{Q1EntityServices, Q1HostEvent};
use quake_content::q1_monsters::{
    BackpackSpawn, EffectSpawn, LightningBeam, MissileSpawn, MonsterHost, ShamblerLightSpawn,
    WizardShot,
};
use quake_contracts::identity::{create_identity_owner, ActorId, IdentityOwner, OwnedActor};
use quake_contracts::math::{vec3, Bounds, Vec3};
use quake_world::authority::{apply_damage, DamageRequest};
use quake_world::collision::{hull_point_contents, trace_hull, trace_point, Q1Hull, TraceResult};
use quake_world::gameplay::{
    Arithmetic, ArmorState, CombatState, RegularArmorState, VictimArmorContext,
};
use quake_world::{BodyState, BodyTable};

/// Provider label baked into the owned actors minted by this host.
pub const Q1_MONSTER_WORLD_PROVIDER: &str = "q1-monster-world-host";

/// Q1 monster movement flags (mirror
/// `quake-movement/src/q1_monster_decisions.rs` + `constants.rs`).
const Q1_FLAG_FLY: i32 = 1;
const Q1_FLAG_SWIM: i32 = 2;
const Q1_FLAG_ONGROUND: i32 = 512;
const Q1_FLAG_PARTIALGROUND: i32 = 1024;
const Q1_STEP_HEIGHT: f64 = 18.0;
const Q1_CONTENTS_EMPTY: i32 = -1;

fn to_vec3(point: [f64; 3]) -> Vec3 {
    vec3(point[0] as f32, point[1] as f32, point[2] as f32)
}

fn from_vec3(value: Vec3) -> [f64; 3] {
    [value.x as f64, value.y as f64, value.z as f64]
}

fn bounds_from_parts(min: [f64; 3], max: [f64; 3]) -> Bounds {
    Bounds {
        min: to_vec3(min),
        max: to_vec3(max),
    }
}

/// `angleMod` (`q1_monster_decisions`): 65536-quantized angle in [0,360).
fn angle_mod(angle: f64) -> f64 {
    (360.0 / 65536.0) * (((angle * 65536.0 / 360.0) as i32 & 65535) as f64)
}

/// `changeYaw` step toward the ideal yaw, clamped to `yaw_speed`.
fn change_yaw_step(current: f64, ideal: f64, yaw_speed: f64) -> f64 {
    if current == ideal {
        return 0.0;
    }
    let mut movement = ideal - current;
    if ideal > current {
        if movement >= 180.0 {
            movement -= 360.0;
        }
    } else if movement <= -180.0 {
        movement += 360.0;
    }
    if movement > 0.0 {
        movement.min(yaw_speed)
    } else {
        movement.max(-yaw_speed)
    }
}

fn yaw_move(yaw: f64, distance: f64) -> [f64; 3] {
    let radians = yaw * std::f64::consts::PI * 2.0 / 360.0;
    [radians.cos() * distance, radians.sin() * distance, 0.0]
}

/// Yaw that faces `direction` (`yawFor` in TS).
#[allow(dead_code)]
fn yaw_for(direction: [f64; 3]) -> f64 {
    let yaw = direction[1].atan2(direction[0]) * 180.0 / std::f64::consts::PI;
    if yaw < 0.0 {
        yaw + 360.0
    } else {
        yaw
    }
}

fn is_walk_gated(flags: i32) -> bool {
    flags & (Q1_FLAG_ONGROUND | Q1_FLAG_FLY | Q1_FLAG_SWIM) != 0
}

fn is_swim_or_fly(flags: i32) -> bool {
    flags & (Q1_FLAG_SWIM | Q1_FLAG_FLY) != 0
}

/// `chaseAxes`: primary secondary axes from horizontal error.
fn chase_axes(dx: f64, dy: f64) -> (i32, i32) {
    let first = if dx > 10.0 {
        0
    } else if dx < -10.0 {
        180
    } else {
        -1
    };
    let second = if dy < -10.0 {
        270
    } else if dy > 10.0 {
        90
    } else {
        -1
    };
    (first, second)
}

/// `chaseDiagonal`: southwest is 215, not 225.
fn chase_diagonal(first: i32, second: i32) -> i32 {
    if first == 0 {
        if second == 90 {
            45
        } else {
            315
        }
    } else if second == 90 {
        135
    } else {
        215
    }
}

/// `closeEnough`: target box within `distance` of the self box on all axes.
/// Bounds are absolute (origin + half extents already applied).
fn close_enough(self_bounds: Bounds, target_bounds: Bounds, distance: f64) -> bool {
    target_bounds.min.x <= self_bounds.max.x + distance as f32
        && target_bounds.max.x >= self_bounds.min.x - distance as f32
        && target_bounds.min.y <= self_bounds.max.y + distance as f32
        && target_bounds.max.y >= self_bounds.min.y - distance as f32
        && target_bounds.min.z <= self_bounds.max.z + distance as f32
        && target_bounds.max.z >= self_bounds.min.z - distance as f32
}

fn absolute_bounds(state: &BodyState) -> Bounds {
    Bounds {
        min: vec3(
            state.origin.x + state.bounds.min.x,
            state.origin.y + state.bounds.min.y,
            state.origin.z + state.bounds.min.z,
        ),
        max: vec3(
            state.origin.x + state.bounds.max.x,
            state.origin.y + state.bounds.max.y,
            state.origin.z + state.bounds.max.z,
        ),
    }
}

/// Per-actor monster movement state (`Q1MonsterState` kernel view):
/// walk gate flags plus the yaw step. Stored beside the [`BodyTable`]
/// so `walk_move`/`move_to_goal` have the same inputs production
/// `Q1MonsterMovement` reads from its seeded table.
#[derive(Clone, Debug, PartialEq)]
pub struct MonsterMovementState {
    pub flags: i32,
    pub ideal_yaw: f64,
    pub yaw_speed: f64,
    pub movement: String,
}

impl Default for MonsterMovementState {
    fn default() -> Self {
        Self {
            flags: Q1_FLAG_ONGROUND,
            ideal_yaw: 0.0,
            yaw_speed: 20.0,
            movement: "step".to_string(),
        }
    }
}

struct BodySync {
    table: BodyTable,
    ids: HashMap<u32, ActorId>,
    owned: HashMap<u32, OwnedActor>,
    combat: HashMap<u32, CombatState>,
    classnames: HashMap<u32, String>,
    movement: HashMap<u32, MonsterMovementState>,
    slot_to_token: HashMap<u32, u64>,
}

/// Real Q1 monster host backed by a BSP hull + [`BodyTable`] +
/// authority damage.
///
/// Every method takes `&self` (interior mutability, mirroring
/// [`Q1WorldHost`](crate::q1_world_host::Q1WorldHost)) so the trait's
/// `&mut self` dispatch locks the same tables. Clone the table pieces
/// out via the [`Q1MonsterWorldHost::body`]/[`Q1MonsterWorldHost::combat_state`]
/// accessors when the movement provider needs them.
pub struct Q1MonsterWorldHost {
    rng: Mutex<u64>,
    hull: Mutex<Option<Q1Hull>>,
    owner: IdentityOwner,
    bodies: Mutex<BodySync>,
    players: Mutex<Vec<u32>>,
    time: Mutex<f64>,
    events: Mutex<Vec<Q1HostEvent>>,
    moved: Mutex<Vec<(u32, [f64; 3])>>,
    damage_log: Mutex<Vec<(u32, u32, Option<u32>, f64, String)>>,
    schedules: Mutex<Vec<(u32, f64)>>,
    sounds: Mutex<Vec<(u32, String)>>,
    missiles: Mutex<Vec<(u32, MissileSpawn)>>,
    backpacks: Mutex<Vec<(u32, BackpackSpawn)>>,
    wizard_shots: Mutex<Vec<WizardShot>>,
    beams: Mutex<Vec<LightningBeam>>,
    effects: Mutex<Vec<EffectSpawn>>,
    shambler_lights: Mutex<Vec<(u32, ShamblerLightSpawn)>>,
    shambler_light_frames: Mutex<HashMap<u32, i32>>,
    removed: Mutex<Vec<u32>>,
    next_spawn: Mutex<u32>,
    assigned_players: Mutex<HashSet<u32>>,
}

impl Q1MonsterWorldHost {
    /// New host with the given xorshift64* seed (0 normalized nonzero,
    /// same stream shape as [`Q1WorldHost`](crate::q1_world_host::Q1WorldHost)
    /// / `MockQ1Host`).
    pub fn new(seed: u64) -> Q1MonsterWorldHost {
        Q1MonsterWorldHost {
            rng: Mutex::new(if seed == 0 {
                0x9E37_79B9_7F4A_7C15
            } else {
                seed
            }),
            hull: Mutex::new(None),
            owner: create_identity_owner(Q1_MONSTER_WORLD_PROVIDER),
            bodies: Mutex::new(BodySync {
                table: BodyTable::new(),
                ids: HashMap::new(),
                owned: HashMap::new(),
                combat: HashMap::new(),
                classnames: HashMap::new(),
                movement: HashMap::new(),
                slot_to_token: HashMap::new(),
            }),
            players: Mutex::new(Vec::new()),
            time: Mutex::new(0.0),
            events: Mutex::new(Vec::new()),
            moved: Mutex::new(Vec::new()),
            damage_log: Mutex::new(Vec::new()),
            schedules: Mutex::new(Vec::new()),
            sounds: Mutex::new(Vec::new()),
            missiles: Mutex::new(Vec::new()),
            backpacks: Mutex::new(Vec::new()),
            wizard_shots: Mutex::new(Vec::new()),
            beams: Mutex::new(Vec::new()),
            effects: Mutex::new(Vec::new()),
            shambler_lights: Mutex::new(Vec::new()),
            shambler_light_frames: Mutex::new(HashMap::new()),
            removed: Mutex::new(Vec::new()),
            next_spawn: Mutex::new(1),
            assigned_players: Mutex::new(HashSet::new()),
        }
    }

    /// Wrap in the shared monster-host handle (`Arc<Q1MonsterWorldHost>`).
    /// `MonsterDriver` takes `&mut H: MonsterHost`, so callers deref the
    /// `Arc` (`&mut *arc`) or keep a `Mutex` for exclusive frame steps.
    pub fn clone_for_driver(self: &Arc<Self>) -> Arc<Self> {
        self.clone()
    }

    /// Decode `bsp_bytes`, install the hull, and return the
    /// [`Q1WorldInstall`](crate::q1_world_host::Q1WorldInstall)
    /// (`spawn_map` inputs + hull). The decoded hull is stored before
    /// the install struct is returned so traces answer against the
    /// authored BSP from the first `spawn_map` onward. Reuses
    /// [`install_q1_map`](crate::q1_world_host::install_q1_map).
    pub fn install_map(
        &self,
        bsp_bytes: &[u8],
        source: &str,
    ) -> Result<crate::q1_world_host::Q1WorldInstall, String> {
        let install = crate::q1_world_host::install_q1_map(bsp_bytes, source)?;
        *self.hull.lock().unwrap() = install.hull.clone();
        Ok(install)
    }

    /// Install an already-built hull (e.g. from
    /// [`q1_hull_from_map`](crate::q1_world_host::q1_hull_from_map) when
    /// the caller decoded the map itself).
    pub fn set_hull(&self, hull: Option<Q1Hull>) {
        *self.hull.lock().unwrap() = hull;
    }

    /// The installed world hull, if any.
    pub fn hull(&self) -> Option<Q1Hull> {
        self.hull.lock().unwrap().clone()
    }

    /// BSPTree point contents via [`hull_point_contents`].
    /// `None` without a hull (callers fail closed, never synthetic).
    pub fn contents(&self, point: [f64; 3]) -> Option<i32> {
        self.hull
            .lock()
            .unwrap()
            .as_ref()
            .map(|hull| hull_point_contents(hull, to_vec3(point)))
    }

    /// Point trace against the installed hull ([`trace_point`]).
    /// `None` without a hull.
    pub fn trace_point(&self, start: [f64; 3], end: [f64; 3]) -> Option<TraceResult> {
        self.hull
            .lock()
            .unwrap()
            .as_ref()
            .map(|hull| trace_point(hull, to_vec3(start), to_vec3(end)))
    }

    /// Swept hull-box trace ([`trace_hull`]). `None` without a hull.
    pub fn trace_hull(
        &self,
        start: [f64; 3],
        end: [f64; 3],
        bounds: Bounds,
    ) -> Option<TraceResult> {
        self.hull
            .lock()
            .unwrap()
            .as_ref()
            .map(|hull| trace_hull(hull, to_vec3(start), to_vec3(end), &bounds))
    }

    /// Publish one actor body into the [`BodyTable`]: mint its [`ActorId`]
    /// on first use, write the [`BodyState`], link it, install its combat
    /// state (armor from `armor_points`/`armor_absorption`, health from
    /// the actor's live health, damageability from its flag), record its
    /// classname + monster movement state, and map `slot -> token` when
    /// `token` is `Some`. Idempotent; re-registering updates in place.
    #[allow(clippy::too_many_arguments)]
    pub fn register_body(
        &self,
        actor: u32,
        classname: &str,
        origin: [f64; 3],
        angles: [f64; 3],
        velocity: [f64; 3],
        bounds_min: [f64; 3],
        bounds_max: [f64; 3],
        health: f64,
        armor_points: f64,
        armor_absorption: f64,
        damageable: bool,
        movement: &str,
        movement_flags: i32,
        ideal_yaw: f64,
        yaw_speed: f64,
        token: Option<u64>,
    ) {
        let mut sync = self.bodies.lock().unwrap();
        if !sync.ids.contains_key(&actor) {
            let id = self.owner.actor(actor, 0);
            let owned = self
                .owner
                .owned_actor(id.clone(), Q1_MONSTER_WORLD_PROVIDER.to_string());
            sync.owned.insert(actor, owned);
            sync.ids.insert(actor, id);
        }
        let owned = sync.owned.get(&actor).unwrap().clone();
        let state = BodyState {
            origin: to_vec3(origin),
            angles: to_vec3(angles),
            velocity: to_vec3(velocity),
            bounds: bounds_from_parts(bounds_min, bounds_max),
            ground: None,
        };
        sync.table.write(&owned, state);
        sync.table.link(&owned, None);
        let armor = if armor_points > 0.0 || armor_absorption > 0.0 {
            ArmorState {
                regular: RegularArmorState::Q1 {
                    points: armor_points as f32,
                    absorption: armor_absorption as f32,
                    item: "armor".to_string(),
                },
                powered: quake_world::gameplay::PoweredProtectionState::None,
            }
        } else {
            ArmorState::none()
        };
        sync.combat.insert(
            actor,
            CombatState {
                health: health as f32,
                armor,
                mass: 100.0,
                can_take_damage: damageable,
                invulnerable: false,
                team: None,
                no_knockback: false,
            },
        );
        sync.classnames.insert(actor, classname.to_string());
        sync.movement.insert(
            actor,
            MonsterMovementState {
                flags: movement_flags,
                ideal_yaw,
                yaw_speed,
                movement: movement.to_string(),
            },
        );
        if let Some(token) = token {
            sync.slot_to_token.insert(actor, token);
        }
    }

    /// Register every actor the services module has spawned, in slot
    /// order. Call after `Q1Foundation::spawn_map` (and whenever actors
    /// appear/move authoritatively in bulk). Also copies the services
    /// clock into the host time so `MonsterHost::time` matches
    /// `Q1EntityServices.time`.
    pub fn sync_from_services(&self, services: &Q1EntityServices) {
        let mut actors = services.entities.clone();
        actors.sort_by_key(|actor| actor.slot);
        for actor in &actors {
            let (armor_points, armor_absorption) = services.armor(actor.token);
            self.register_body(
                actor.slot,
                &actor.classname,
                actor.origin,
                actor.angles,
                actor.velocity,
                actor.bounds_min,
                actor.bounds_max,
                services.health(actor.token),
                armor_points,
                armor_absorption,
                actor.damageable,
                &actor.movement,
                actor.movement_flags,
                actor.ideal_yaw,
                actor.yaw_speed,
                Some(actor.token),
            );
        }
        *self.time.lock().unwrap() = services.time;
    }

    /// Copy the services clock without re-registering bodies (per-frame
    /// production wiring).
    pub fn sync_time(&self, services: &Q1EntityServices) {
        *self.time.lock().unwrap() = services.time;
    }

    /// Set the host clock (per-frame production wiring).
    pub fn set_time(&self, seconds: f64) {
        *self.time.lock().unwrap() = time_round(seconds);
    }

    /// Advance the host clock by `delta`.
    pub fn advance_time(&self, delta: f64) {
        let mut time = self.time.lock().unwrap();
        *time = time_round(*time + delta);
    }

    /// Remove one actor from the tables (`Q1WorldHost::release` leg).
    pub fn release(&self, actor: u32) {
        let mut sync = self.bodies.lock().unwrap();
        if let Some(id) = sync.ids.remove(&actor) {
            sync.table.remove(&id);
        }
        sync.owned.remove(&actor);
        sync.combat.remove(&actor);
        sync.classnames.remove(&actor);
        sync.movement.remove(&actor);
        sync.slot_to_token.remove(&actor);
        let mut players = self.players.lock().unwrap();
        players.retain(|p| *p != actor);
    }

    /// `BodyTable.read` for a monster slot.
    pub fn body(&self, actor: u32) -> Option<BodyState> {
        let sync = self.bodies.lock().unwrap();
        sync.ids.get(&actor).and_then(|id| sync.table.read(id))
    }

    /// Live origin of a monster slot.
    pub fn body_origin_at(&self, actor: u32) -> Option<[f64; 3]> {
        self.body(actor).map(|state| from_vec3(state.origin))
    }

    /// Live velocity of a monster slot.
    pub fn body_velocity(&self, actor: u32) -> Option<[f64; 3]> {
        self.body(actor).map(|state| from_vec3(state.velocity))
    }

    /// Live combat state for a monster slot.
    pub fn combat_state(&self, actor: u32) -> Option<CombatState> {
        self.bodies.lock().unwrap().combat.get(&actor).cloned()
    }

    /// Actor id minted for a monster slot.
    pub fn actor_id(&self, actor: u32) -> Option<ActorId> {
        self.bodies.lock().unwrap().ids.get(&actor).cloned()
    }

    /// Movement state for a monster slot.
    pub fn movement_state(&self, actor: u32) -> Option<MonsterMovementState> {
        self.bodies.lock().unwrap().movement.get(&actor).cloned()
    }

    /// Services token for a monster slot (filled by
    /// [`Q1MonsterWorldHost::sync_from_services`]).
    pub fn token_of(&self, actor: u32) -> Option<u64> {
        self.bodies
            .lock()
            .unwrap()
            .slot_to_token
            .get(&actor)
            .copied()
    }

    /// Slot for a services token (reverse of [`Q1MonsterWorldHost::token_of`]).
    pub fn slot_of(&self, token: u64) -> Option<u32> {
        self.bodies
            .lock()
            .unwrap()
            .slot_to_token
            .iter()
            .find(|(_, t)| **t == token)
            .map(|(s, _)| *s)
    }

    pub fn admit_player(&self, actor: u32) {
        let mut players = self.players.lock().unwrap();
        if !players.contains(&actor) {
            players.push(actor);
        }
        self.assigned_players.lock().unwrap().insert(actor);
    }

    pub fn set_health_interior(&self, actor: u32, health: f64) {
        let mut sync = self.bodies.lock().unwrap();
        sync.combat
            .entry(actor)
            .or_insert(CombatState {
                health: 0.0,
                armor: ArmorState::none(),
                mass: 100.0,
                can_take_damage: true,
                invulnerable: false,
                team: None,
                no_knockback: false,
            })
            .health = health as f32;
    }

    pub fn set_classname(&self, actor: u32, classname: &str) {
        self.bodies
            .lock()
            .unwrap()
            .classnames
            .insert(actor, classname.to_string());
    }

    pub fn set_movement(
        &self,
        actor: u32,
        movement: &str,
        flags: i32,
        ideal_yaw: f64,
        yaw_speed: f64,
    ) {
        self.bodies.lock().unwrap().movement.insert(
            actor,
            MonsterMovementState {
                flags,
                ideal_yaw,
                yaw_speed,
                movement: movement.to_string(),
            },
        );
    }

    pub fn set_flags(&self, actor: u32, flags: i32) {
        let mut sync = self.bodies.lock().unwrap();
        let entry = sync.movement.entry(actor).or_default();
        entry.flags = flags;
    }

    pub fn set_ideal_yaw(&self, actor: u32, ideal_yaw: f64) {
        let mut sync = self.bodies.lock().unwrap();
        let entry = sync.movement.entry(actor).or_default();
        entry.ideal_yaw = ideal_yaw;
    }

    pub fn events(&self) -> Vec<Q1HostEvent> {
        self.events.lock().unwrap().clone()
    }

    pub fn moved_bodies(&self) -> Vec<(u32, [f64; 3])> {
        self.moved.lock().unwrap().clone()
    }

    pub fn damage_log(&self) -> Vec<(u32, u32, Option<u32>, f64, String)> {
        self.damage_log.lock().unwrap().clone()
    }

    pub fn schedules(&self) -> Vec<(u32, f64)> {
        self.schedules.lock().unwrap().clone()
    }

    pub fn sounds(&self) -> Vec<(u32, String)> {
        self.sounds.lock().unwrap().clone()
    }

    pub fn missiles(&self) -> Vec<(u32, MissileSpawn)> {
        self.missiles.lock().unwrap().clone()
    }

    pub fn backpacks(&self) -> Vec<(u32, BackpackSpawn)> {
        self.backpacks.lock().unwrap().clone()
    }

    pub fn wizard_shots(&self) -> Vec<WizardShot> {
        self.wizard_shots.lock().unwrap().clone()
    }

    pub fn beams(&self) -> Vec<LightningBeam> {
        self.beams.lock().unwrap().clone()
    }

    pub fn effects(&self) -> Vec<EffectSpawn> {
        self.effects.lock().unwrap().clone()
    }

    pub fn shambler_lights(&self) -> Vec<(u32, ShamblerLightSpawn)> {
        self.shambler_lights.lock().unwrap().clone()
    }

    /// Current `shambler_light` frame (`sham_magic4` -> 1,
    /// `sham_magic5` -> 2), `None` until the light is spawned.
    pub fn shambler_light_frame(&self, light: u32) -> Option<i32> {
        self.shambler_light_frames
            .lock()
            .unwrap()
            .get(&light)
            .copied()
    }

    pub fn shambler_light_frames(&self) -> Vec<(u32, i32)> {
        let mut frames: Vec<(u32, i32)> = self
            .shambler_light_frames
            .lock()
            .unwrap()
            .iter()
            .map(|(actor, frame)| (*actor, *frame))
            .collect();
        frames.sort_by_key(|(actor, _)| *actor);
        frames
    }

    pub fn removed(&self) -> Vec<u32> {
        self.removed.lock().unwrap().clone()
    }

    /// Mint a fresh spawn slot (projectile/backpack bodies).
    fn mint_spawn(&self) -> u32 {
        loop {
            let slot = {
                let mut next = self.next_spawn.lock().unwrap();
                let slot = *next;
                *next = next.wrapping_add(1);
                slot
            };
            let slot = if slot == 0 { 1 } else { slot };
            if !self.bodies.lock().unwrap().ids.contains_key(&slot) {
                return slot;
            }
        }
    }

    /// `checkBottom` over the BSP hull (`q1_monster_decisions` shape):
    /// corners plus the center shaft, with `Q1_STEP_HEIGHT` tolerance.
    /// Returns `false` without a hull (fail closed).
    pub fn check_bottom(&self, actor: u32) -> bool {
        let hull = self.hull.lock().unwrap().clone();
        let Some(hull) = hull else {
            return false;
        };
        let Some(state) = self.body(actor) else {
            return false;
        };
        let minimum = [
            state.origin.x + state.bounds.min.x,
            state.origin.y + state.bounds.min.y,
            state.origin.z + state.bounds.min.z,
        ];
        let maximum = [
            state.origin.x + state.bounds.max.x,
            state.origin.y + state.bounds.max.y,
            state.origin.z + state.bounds.max.z,
        ];
        let mut easy = true;
        'corners: for &x in &[minimum[0], maximum[0]] {
            for &y in &[minimum[1], maximum[1]] {
                if hull_point_contents(&hull, vec3(x, y, minimum[2] - 1.0))
                    != quake_world::collision::Q1_CONTENTS_SOLID
                {
                    easy = false;
                    break 'corners;
                }
            }
        }
        if easy {
            return true;
        }
        let middle = [
            (minimum[0] + maximum[0]) * 0.5,
            (minimum[1] + maximum[1]) * 0.5,
            minimum[2],
        ];
        let end_z = minimum[2] - 2.0 * Q1_STEP_HEIGHT as f32;
        let middle_trace = trace_point(
            &hull,
            vec3(middle[0], middle[1], middle[2]),
            vec3(middle[0], middle[1], end_z),
        );
        if middle_trace.fraction == 1.0 {
            return false;
        }
        let middle_height = middle_trace.endpos.z;
        for &x in &[minimum[0], maximum[0]] {
            for &y in &[minimum[1], maximum[1]] {
                let corner = trace_point(&hull, vec3(x, y, minimum[2]), vec3(x, y, end_z));
                if corner.fraction == 1.0 || middle_height - corner.endpos.z > Q1_STEP_HEIGHT as f32
                {
                    return false;
                }
            }
        }
        true
    }

    /// `moveStep` over the BSP hull (`q1_monster_decisions` shape):
    /// swim/fly free-flight plus the step-up/step-down walk branch.
    /// Returns `false` without a hull, without a gated flag, or when
    /// the step would leave the ground without `PARTIALGROUND`.
    fn try_move_step(&self, actor: u32, movement: [f64; 3]) -> bool {
        let hull = self.hull.lock().unwrap().clone();
        let Some(hull) = hull else {
            return false;
        };
        let mut sync = self.bodies.lock().unwrap();
        let Some(id) = sync.ids.get(&actor).cloned() else {
            return false;
        };
        let Some(owned) = sync.owned.get(&actor).cloned() else {
            return false;
        };
        let Some(mut state) = sync.table.read(&id) else {
            return false;
        };
        let flags = sync
            .movement
            .get(&actor)
            .map(|m| m.flags)
            .unwrap_or(Q1_FLAG_ONGROUND);
        let bounds = state.bounds;
        let original = state.origin;
        if is_swim_or_fly(flags) {
            for attempt in 0..2 {
                let mut destination = [
                    state.origin.x + movement[0] as f32,
                    state.origin.y + movement[1] as f32,
                    state.origin.z + movement[2] as f32,
                ];
                // Swim/fly z adjust toward the nearest enemy origin, if any.
                // The driver owns the enemy; the host steers toward the
                // closest live body origin above/below as a stand-in.
                if attempt == 0 {
                    if let Some(enemy) = self.nearest_body_origin(&sync, actor, state.origin) {
                        let dz = state.origin.z as f64 - enemy[2];
                        let offset = if dz > 40.0 {
                            -8.0
                        } else if dz < 30.0 {
                            8.0
                        } else {
                            0.0
                        };
                        destination[2] += offset as f32;
                    }
                }
                let trace = trace_hull(
                    &hull,
                    state.origin,
                    vec3(destination[0], destination[1], destination[2]),
                    &bounds,
                );
                if trace.fraction == 1.0 {
                    if flags & Q1_FLAG_SWIM != 0
                        && hull_point_contents(&hull, trace.endpos) == Q1_CONTENTS_EMPTY
                    {
                        return false;
                    }
                    state.origin = trace.endpos;
                    sync.table.write(&owned, state.clone());
                    sync.table.link(&owned, Some(state.origin));
                    drop(sync);
                    self.moved
                        .lock()
                        .unwrap()
                        .push((actor, from_vec3(state.origin)));
                    return true;
                }
                if self
                    .nearest_body_origin(&sync, actor, state.origin)
                    .is_none()
                {
                    break;
                }
            }
            return false;
        }
        let raised_z = state.origin.z + movement[2] as f32 + Q1_STEP_HEIGHT as f32;
        let start = [
            state.origin.x + movement[0] as f32,
            state.origin.y + movement[1] as f32,
            raised_z,
        ];
        let end = [start[0], start[1], raised_z - 2.0 * Q1_STEP_HEIGHT as f32];
        let mut trace = trace_hull(
            &hull,
            vec3(start[0], start[1], start[2]),
            vec3(end[0], end[1], end[2]),
            &bounds,
        );
        if trace.allsolid {
            return false;
        }
        if trace.startsolid {
            let lowered = [start[0], start[1], start[2] - Q1_STEP_HEIGHT as f32];
            trace = trace_hull(
                &hull,
                vec3(lowered[0], lowered[1], lowered[2]),
                vec3(end[0], end[1], end[2]),
                &bounds,
            );
            if trace.allsolid || trace.startsolid {
                return false;
            }
        }
        if trace.fraction == 1.0 {
            if flags & Q1_FLAG_PARTIALGROUND == 0 {
                return false;
            }
            state.origin = vec3(
                state.origin.x + movement[0] as f32,
                state.origin.y + movement[1] as f32,
                state.origin.z + movement[2] as f32,
            );
            sync.table.write(&owned, state.clone());
            sync.table.link(&owned, Some(state.origin));
            // Partial-ground keeps the move but leaves the ground.
            if let Some(m) = sync.movement.get_mut(&actor) {
                m.flags &= !Q1_FLAG_ONGROUND;
            }
            drop(sync);
            self.moved
                .lock()
                .unwrap()
                .push((actor, from_vec3(state.origin)));
            return true;
        }
        let landed_origin = trace.endpos;
        let mut landed = state.clone();
        landed.origin = landed_origin;
        sync.table.write(&owned, landed.clone());
        if !self.check_bottom_locked(&hull, &landed, &bounds) {
            if flags & Q1_FLAG_PARTIALGROUND != 0 {
                sync.table.link(&owned, Some(landed.origin));
                drop(sync);
                self.moved
                    .lock()
                    .unwrap()
                    .push((actor, from_vec3(landed.origin)));
                return true;
            }
            // Roll back to the original origin.
            let mut restored = state.clone();
            restored.origin = original;
            sync.table.write(&owned, restored);
            return false;
        }
        // Landed on ground: clear partialground, record the step.
        if flags & Q1_FLAG_PARTIALGROUND != 0 {
            if let Some(m) = sync.movement.get_mut(&actor) {
                m.flags &= !Q1_FLAG_PARTIALGROUND;
            }
        }
        if let Some(m) = sync.movement.get_mut(&actor) {
            m.flags |= Q1_FLAG_ONGROUND;
        }
        sync.table.link(&owned, Some(landed.origin));
        drop(sync);
        self.moved
            .lock()
            .unwrap()
            .push((actor, from_vec3(landed.origin)));
        true
    }

    /// `checkBottom` against an already-loaded state (no re-lock of bodies).
    fn check_bottom_locked(&self, hull: &Q1Hull, state: &BodyState, _bounds: &Bounds) -> bool {
        let minimum = [
            state.origin.x + state.bounds.min.x,
            state.origin.y + state.bounds.min.y,
            state.origin.z + state.bounds.min.z,
        ];
        let maximum = [
            state.origin.x + state.bounds.max.x,
            state.origin.y + state.bounds.max.y,
            state.origin.z + state.bounds.max.z,
        ];
        let mut easy = true;
        'corners: for &x in &[minimum[0], maximum[0]] {
            for &y in &[minimum[1], maximum[1]] {
                if hull_point_contents(hull, vec3(x, y, minimum[2] - 1.0))
                    != quake_world::collision::Q1_CONTENTS_SOLID
                {
                    easy = false;
                    break 'corners;
                }
            }
        }
        if easy {
            return true;
        }
        let middle = [
            (minimum[0] + maximum[0]) * 0.5,
            (minimum[1] + maximum[1]) * 0.5,
            minimum[2],
        ];
        let end_z = minimum[2] - 2.0 * Q1_STEP_HEIGHT as f32;
        let middle_trace = trace_point(
            hull,
            vec3(middle[0], middle[1], middle[2]),
            vec3(middle[0], middle[1], end_z),
        );
        if middle_trace.fraction == 1.0 {
            return false;
        }
        let middle_height = middle_trace.endpos.z;
        for &x in &[minimum[0], maximum[0]] {
            for &y in &[minimum[1], maximum[1]] {
                let corner = trace_point(hull, vec3(x, y, minimum[2]), vec3(x, y, end_z));
                if corner.fraction == 1.0 || middle_height - corner.endpos.z > Q1_STEP_HEIGHT as f32
                {
                    return false;
                }
            }
        }
        true
    }

    /// Nearest other live body origin (swim steer stand-in). Caller holds
    /// the bodies lock; this reads the same table without re-locking.
    fn nearest_body_origin(&self, sync: &BodySync, actor: u32, from: Vec3) -> Option<[f64; 3]> {
        let mut best: Option<(f32, [f64; 3])> = None;
        for (other, id) in &sync.ids {
            if *other == actor {
                continue;
            }
            let Some(state) = sync.table.read(id) else {
                continue;
            };
            let dx = state.origin.x - from.x;
            let dy = state.origin.y - from.y;
            let dz = state.origin.z - from.z;
            let dist = dx * dx + dy * dy + dz * dz;
            if best.map(|(d, _)| dist < d).unwrap_or(true) {
                best = Some((dist, from_vec3(state.origin)));
            }
        }
        best.map(|(_, o)| o)
    }

    /// `stepDirection`: face `yaw`, then `moveStep`. Mirrors
    /// `q1_monster_decisions::step_direction` including the 45/315
    /// misalignment revert window.
    fn step_direction(&self, actor: u32, yaw: f64, distance: f64) -> bool {
        {
            let mut sync = self.bodies.lock().unwrap();
            if !sync.ids.contains_key(&actor) {
                return false;
            }
            let entry = sync.movement.entry(actor).or_default();
            entry.ideal_yaw = yaw;
            let ideal = entry.ideal_yaw;
            let yaw_speed = entry.yaw_speed;
            let Some(id) = sync.ids.get(&actor).cloned() else {
                return false;
            };
            let Some(owned) = sync.owned.get(&actor).cloned() else {
                return false;
            };
            let Some(mut state) = sync.table.read(&id) else {
                return false;
            };
            let current = angle_mod(state.angles.y as f64);
            if current != angle_mod(ideal) {
                let step = change_yaw_step(current, angle_mod(ideal), yaw_speed);
                state.angles.y = angle_mod(current + step) as f32;
                sync.table.write(&owned, state);
            }
        }
        let original = self.body(actor).map(|s| s.origin);
        let moved = self.try_move_step(actor, yaw_move(yaw, distance));
        if moved {
            if let (Some(orig), Some(state)) = (original, self.body(actor)) {
                let delta = state.angles.y as f64 - yaw;
                let normalized = angle_mod(delta);
                if normalized > 45.0 && normalized < 315.0 {
                    // Misaligned beyond the step window: revert the origin.
                    let mut sync = self.bodies.lock().unwrap();
                    if let (Some(id), Some(owned)) = (
                        sync.ids.get(&actor).cloned(),
                        sync.owned.get(&actor).cloned(),
                    ) {
                        if let Some(mut reverted) = sync.table.read(&id) {
                            reverted.origin = orig;
                            sync.table.write(&owned, reverted);
                            sync.table.link(&owned, Some(orig));
                        }
                    }
                }
            }
        }
        // `step_direction` always relinks the body.
        {
            let mut sync = self.bodies.lock().unwrap();
            if let (Some(id), Some(owned)) = (
                sync.ids.get(&actor).cloned(),
                sync.owned.get(&actor).cloned(),
            ) {
                // `link` bumps the spatial publication count.
                let origin = sync
                    .table
                    .read(&id)
                    .map(|s| s.origin)
                    .unwrap_or(vec3(0.0, 0.0, 0.0));
                sync.table.link(&owned, Some(origin));
            }
        }
        moved
    }
}

/// QC `time` rounding (`q1_entity::f`): binary32 round-trip.
fn time_round(value: f64) -> f64 {
    (value as f32) as f64
}

impl Q1MonsterWorldHost {
    // Shared-receiver forms of the `MonsterHost` mutating methods:
    // every field is behind a `Mutex`, so `&self` suffices. The
    // `MonsterHost` impls (for this type and for `Arc<Self>`) delegate here.
    pub fn host_random(&self) -> f64 {
        let mut state = self.rng.lock().unwrap();
        let mut x = *state;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        *state = x;
        let raw = x.wrapping_mul(2685821657736338717);
        ((raw >> 11) as f64) / ((1u64 << 53) as f64)
    }

    pub fn host_play_sound(&self, entity: u32, path: &str) {
        let at = self.body_origin_at(entity).unwrap_or([0.0, 0.0, 0.0]);
        self.sounds.lock().unwrap().push((entity, path.to_string()));
        self.events.lock().unwrap().push(Q1HostEvent {
            kind: "sound".to_string(),
            detail: path.to_string(),
            token: Some(entity as u64),
            at,
        });
    }

    pub fn host_schedule_frame(&self, entity: u32, delay: f64) {
        self.schedules.lock().unwrap().push((entity, delay));
    }

    pub fn host_move_to_goal(&self, entity: u32, goal: u32, distance: i32) {
        let Some(state) = self.body(entity) else {
            return;
        };
        let flags = self
            .bodies
            .lock()
            .unwrap()
            .movement
            .get(&entity)
            .map(|m| m.flags)
            .unwrap_or(Q1_FLAG_ONGROUND);
        if !is_walk_gated(flags) {
            return;
        }
        // Range mode: already close enough to the goal box, no step.
        if let Some(target) = self.body(goal) {
            if close_enough(
                absolute_bounds(&state),
                absolute_bounds(&target),
                distance as f64,
            ) {
                return;
            }
        }
        let ideal = self
            .bodies
            .lock()
            .unwrap()
            .movement
            .get(&entity)
            .map(|m| m.ideal_yaw)
            .unwrap_or(0.0);
        // `moveToGoal` shape: try the current ideal first (1-in-4 rolls a
        // chase instead), otherwise fall through to chase directions.
        let roll = self.host_random() * 4.0;
        if roll.fract() > 0.2 {
            // `next_integer() & 3 == 1` roll in TS uses an integer stream;
            // `random() * 4` mirrors the same 1-in-4 chase detour.
            if (roll as i32 & 3) == 1 {
                self.new_chase_direction(entity, goal, distance);
                return;
            }
            if self.step_direction(entity, ideal, distance as f64) {
                return;
            }
        } else if (roll as i32 & 3) == 1 {
            self.new_chase_direction(entity, goal, distance);
            return;
        }
        if !self.step_direction(entity, ideal, distance as f64) {
            self.new_chase_direction(entity, goal, distance);
        }
    }

    pub fn host_walk_move(&self, entity: u32, yaw: f64, distance: i32) -> bool {
        if !self.bodies.lock().unwrap().ids.contains_key(&entity) {
            return false;
        }
        let flags = self
            .bodies
            .lock()
            .unwrap()
            .movement
            .get(&entity)
            .map(|m| m.flags)
            .unwrap_or(Q1_FLAG_ONGROUND);
        if !is_walk_gated(flags) {
            return false;
        }
        self.step_direction(entity, yaw, distance as f64)
    }

    pub fn host_deal_damage(&self, target: u32, attacker: u32, damage: f64) {
        self.apply_damage_internal(target, attacker, None, damage, "monster");
    }

    pub fn host_radius_damage(&self, inflictor: u32, attacker: u32, amount: f64) {
        let source_origin = self.body_origin_at(inflictor).unwrap_or([0.0, 0.0, 0.0]);
        // Reverse slot order mirrors `Q1EntityServices::radius_damage`.
        let mut targets: Vec<(u32, [f64; 3], String)> = {
            let sync = self.bodies.lock().unwrap();
            let mut items: Vec<(u32, [f64; 3], String)> = sync
                .combat
                .keys()
                .filter_map(|slot| {
                    let state = sync.table.read(sync.ids.get(slot)?)?;
                    let damageable = sync
                        .combat
                        .get(slot)
                        .map(|c| c.can_take_damage)
                        .unwrap_or(false);
                    if !damageable {
                        return None;
                    }
                    let classname = sync.classnames.get(slot).cloned().unwrap_or_default();
                    // Center of the body box (foundation `radius_damage` shape).
                    let origin = from_vec3(state.origin);
                    let bounds_min = from_vec3(state.bounds.min);
                    let bounds_max = from_vec3(state.bounds.max);
                    let center = [
                        origin[0] + (bounds_min[0] + bounds_max[0]) * 0.5,
                        origin[1] + (bounds_min[1] + bounds_max[1]) * 0.5,
                        origin[2] + (bounds_min[2] + bounds_max[2]) * 0.5,
                    ];
                    Some((*slot, center, classname))
                })
                .collect();
            items.sort_by_key(|a| std::cmp::Reverse(a.0));
            items
        };
        // Snapshot the inflictor body for falloff.
        let inflictor_origin = source_origin;
        for (slot, center, classname) in targets.drain(..) {
            if !self.bodies.lock().unwrap().ids.contains_key(&slot) {
                continue;
            }
            let distance = ((center[0] - inflictor_origin[0]).powi(2)
                + (center[1] - inflictor_origin[1]).powi(2)
                + (center[2] - inflictor_origin[2]).powi(2))
            .sqrt();
            if distance > amount + 40.0 {
                continue;
            }
            let self_damage = slot == attacker;
            let points = quake_content::q1_entity_services::radius_points(
                amount,
                distance,
                self_damage,
                classname == "monster_shambler",
            );
            if points > 0 && self.visible(inflictor_origin, center) {
                self.apply_damage_internal(
                    slot,
                    inflictor,
                    Some(attacker),
                    points as f64,
                    "radius",
                );
            }
        }
    }

    pub fn host_set_health(&self, actor: u32, health: i32) {
        self.set_health_interior(actor, health as f64);
        let at = self.body_origin_at(actor).unwrap_or([0.0, 0.0, 0.0]);
        self.events.lock().unwrap().push(Q1HostEvent {
            kind: "health".to_string(),
            detail: format!("{health}"),
            token: Some(actor as u64),
            at,
        });
    }

    pub fn host_set_velocity(&self, actor: u32, velocity: [f64; 3]) {
        let mut sync = self.bodies.lock().unwrap();
        if !sync.ids.contains_key(&actor) {
            let id = self.owner.actor(actor, 0);
            let owned = self
                .owner
                .owned_actor(id.clone(), Q1_MONSTER_WORLD_PROVIDER.to_string());
            sync.owned.insert(actor, owned);
            sync.ids.insert(actor, id.clone());
            let state = BodyState {
                origin: vec3(0.0, 0.0, 0.0),
                angles: vec3(0.0, 0.0, 0.0),
                velocity: to_vec3(velocity),
                bounds: bounds_from_parts([-16.0, -16.0, -24.0], [16.0, 16.0, 32.0]),
                ground: None,
            };
            let owned = sync.owned.get(&actor).unwrap().clone();
            sync.table.write(&owned, state);
            sync.table.link(&owned, None);
            return;
        }
        let Some(id) = sync.ids.get(&actor).cloned() else {
            return;
        };
        let Some(owned) = sync.owned.get(&actor).cloned() else {
            return;
        };
        let mut state = sync.table.read(&id).unwrap_or(BodyState {
            origin: vec3(0.0, 0.0, 0.0),
            angles: vec3(0.0, 0.0, 0.0),
            velocity: vec3(0.0, 0.0, 0.0),
            bounds: bounds_from_parts([-16.0, -16.0, -24.0], [16.0, 16.0, 32.0]),
            ground: None,
        });
        state.velocity = to_vec3(velocity);
        sync.table.write(&owned, state);
    }

    pub fn host_set_origin(&self, actor: u32, origin: [f64; 3]) {
        let mut sync = self.bodies.lock().unwrap();
        if !sync.ids.contains_key(&actor) {
            let id = self.owner.actor(actor, 0);
            let owned = self
                .owner
                .owned_actor(id.clone(), Q1_MONSTER_WORLD_PROVIDER.to_string());
            sync.owned.insert(actor, owned);
            sync.ids.insert(actor, id.clone());
            let state = BodyState {
                origin: to_vec3(origin),
                angles: vec3(0.0, 0.0, 0.0),
                velocity: vec3(0.0, 0.0, 0.0),
                bounds: bounds_from_parts([-16.0, -16.0, -24.0], [16.0, 16.0, 32.0]),
                ground: None,
            };
            let owned = sync.owned.get(&actor).unwrap().clone();
            sync.table.write(&owned, state);
            sync.table.link(&owned, None);
            return;
        }
        let Some(id) = sync.ids.get(&actor).cloned() else {
            return;
        };
        let Some(owned) = sync.owned.get(&actor).cloned() else {
            return;
        };
        let mut state = sync.table.read(&id).unwrap_or(BodyState {
            origin: vec3(0.0, 0.0, 0.0),
            angles: vec3(0.0, 0.0, 0.0),
            velocity: vec3(0.0, 0.0, 0.0),
            bounds: bounds_from_parts([-16.0, -16.0, -24.0], [16.0, 16.0, 32.0]),
            ground: None,
        });
        let new_origin = to_vec3(origin);
        state.origin = new_origin;
        sync.table.write(&owned, state);
        sync.table.link(&owned, Some(new_origin));
    }

    pub fn host_remove_entity(&self, actor: u32) {
        self.removed.lock().unwrap().push(actor);
        self.release(actor);
    }

    pub fn host_emit_effect(&self, effect: &EffectSpawn) {
        self.effects.lock().unwrap().push(effect.clone());
        self.events.lock().unwrap().push(Q1HostEvent {
            kind: "effect".to_string(),
            detail: effect.kind.clone(),
            token: effect.owner.map(|o| o as u64),
            at: effect.origin,
        });
    }

    pub fn host_spawn_missile(&self, spawn: &MissileSpawn) {
        let actor = self.mint_spawn();
        self.missiles.lock().unwrap().push((actor, spawn.clone()));
        // Publish the projectile body so BSP/actor traces can hit it.
        self.register_body(
            actor,
            &spawn.classname,
            spawn.origin,
            [0.0, 0.0, 0.0],
            spawn.velocity,
            [-4.0, -4.0, -4.0],
            [4.0, 4.0, 4.0],
            1.0,
            0.0,
            0.0,
            false,
            "none",
            0,
            0.0,
            20.0,
            None,
        );
    }

    pub fn host_spawn_backpack(&self, spawn: &BackpackSpawn) {
        let actor = self.mint_spawn();
        self.backpacks.lock().unwrap().push((actor, spawn.clone()));
        self.register_body(
            actor,
            "item_backpack",
            spawn.origin,
            [0.0, 0.0, 0.0],
            [0.0, 0.0, 0.0],
            [-16.0, -16.0, -8.0],
            [16.0, 16.0, 8.0],
            1.0,
            0.0,
            0.0,
            false,
            "none",
            0,
            0.0,
            20.0,
            None,
        );
    }

    pub fn host_spawn_shambler_light(&self, spawn: &ShamblerLightSpawn) -> Option<u32> {
        let actor = self.mint_spawn();
        self.shambler_lights
            .lock()
            .unwrap()
            .push((actor, spawn.clone()));
        // `sham_magic3` lights start on frame 0; `sham_magic4`/`5` step to
        // 1/2 through `set_shambler_light_frame`.
        self.shambler_light_frames.lock().unwrap().insert(actor, 0);
        // Publish the light body at the shambler origin/angles so BSP/actor
        // traces and `body_origin`/`body_angles` read the live pose; the
        // `progs/s_light.mdl` model and shambler owner ride on the spawn
        // record, and the actor is linked by `register_body`.
        self.register_body(
            actor,
            &spawn.classname,
            spawn.origin,
            spawn.angles,
            [0.0, 0.0, 0.0],
            [-4.0, -4.0, -4.0],
            [4.0, 4.0, 4.0],
            1.0,
            0.0,
            0.0,
            false,
            "none",
            0,
            0.0,
            20.0,
            None,
        );
        // `SUB_Remove` after the 0.7s lifetime (`SHAM_LIGHT_DELAY`).
        self.schedules.lock().unwrap().push((actor, spawn.lifetime));
        Some(actor)
    }

    pub fn host_set_shambler_light_frame(&self, light: u32, frame: i32) {
        self.shambler_light_frames
            .lock()
            .unwrap()
            .insert(light, frame);
    }

    pub fn host_spawn_wizard_shot(&self, shot: &WizardShot) {
        self.wizard_shots.lock().unwrap().push(shot.clone());
    }

    pub fn host_fire_lightning(&self, beam: &LightningBeam) {
        self.beams.lock().unwrap().push(beam.clone());
        self.events.lock().unwrap().push(Q1HostEvent {
            kind: "effect".to_string(),
            detail: "lightning".to_string(),
            token: Some(beam.owner as u64),
            at: beam.start,
        });
    }
}

impl MonsterHost for Q1MonsterWorldHost {
    fn time(&self) -> f64 {
        *self.time.lock().unwrap()
    }

    fn health(&self, actor: u32) -> f64 {
        self.bodies
            .lock()
            .unwrap()
            .combat
            .get(&actor)
            .map(|state| state.health as f64)
            .unwrap_or(0.0)
    }

    fn is_player(&self, actor: u32) -> bool {
        self.players.lock().unwrap().contains(&actor)
    }

    fn random(&mut self) -> f64 {
        self.host_random()
    }

    fn body_origin(&self, actor: u32) -> [f64; 3] {
        self.body(actor)
            .map(|state| from_vec3(state.origin))
            .unwrap_or([0.0, 0.0, 0.0])
    }

    fn velocity(&self, actor: u32) -> [f64; 3] {
        self.body(actor)
            .map(|state| from_vec3(state.velocity))
            .unwrap_or([0.0, 0.0, 0.0])
    }

    fn body_angles(&self, actor: u32) -> [f64; 3] {
        self.body(actor)
            .map(|state| from_vec3(state.angles))
            .unwrap_or([0.0, 0.0, 0.0])
    }

    fn is_grounded(&self, actor: u32) -> bool {
        self.body(actor)
            .map(|state| state.ground.is_some())
            .unwrap_or(false)
    }

    fn check_bottom(&self, actor: u32) -> bool {
        // Delegate to the inherent world-backed `check_bottom` (method
        // resolution prefers the inherent impl over this trait method).
        self.check_bottom(actor)
    }

    fn players(&self) -> Vec<u32> {
        self.players.lock().unwrap().clone()
    }

    fn visible(&self, from_eye: [f64; 3], to_eye: [f64; 3]) -> bool {
        let guard = self.hull.lock().unwrap();
        match guard.as_ref() {
            None => true,
            Some(hull) => trace_point(hull, to_vec3(from_eye), to_vec3(to_eye)).fraction == 1.0,
        }
    }

    fn clear_shot(&self, from_eye: [f64; 3], to_eye: [f64; 3]) -> bool {
        // `clear_shot` shares the BSP point trace with `visible`
        // (army/dog range checks and `try_attack` range gates).
        let guard = self.hull.lock().unwrap();
        match guard.as_ref() {
            None => true,
            Some(hull) => trace_point(hull, to_vec3(from_eye), to_vec3(to_eye)).fraction == 1.0,
        }
    }

    fn can_damage(&self, target: u32, attacker: u32) -> bool {
        let target_origin = self.body(target).map(|s| s.origin);
        let attacker_origin = self.body(attacker).map(|s| s.origin);
        let (Some(target_origin), Some(attacker_origin)) = (target_origin, attacker_origin) else {
            return false;
        };
        let guard = self.hull.lock().unwrap();
        match guard.as_ref() {
            None => true,
            Some(hull) => {
                // Five-point gate collapsed to the origin trace: the BSP
                // point trace is the world-backed equivalent of the
                // foundation's five-offset actor trace. Push-mover
                // centering matches `Q1EntityServices::can_damage`.
                let target_state = self.body(target);
                let push = self
                    .bodies
                    .lock()
                    .unwrap()
                    .movement
                    .get(&target)
                    .map(|m| m.movement == "push")
                    .unwrap_or(false);
                if push {
                    if let Some(state) = target_state {
                        let center = vec3(
                            state.origin.x + (state.bounds.min.x + state.bounds.max.x) * 0.5,
                            state.origin.y + (state.bounds.min.y + state.bounds.max.y) * 0.5,
                            state.origin.z + (state.bounds.min.z + state.bounds.max.z) * 0.5,
                        );
                        return trace_point(hull, attacker_origin, center).fraction == 1.0;
                    }
                }
                trace_point(hull, attacker_origin, target_origin).fraction == 1.0
            }
        }
    }

    fn classname(&self, actor: u32) -> String {
        self.bodies
            .lock()
            .unwrap()
            .classnames
            .get(&actor)
            .cloned()
            .unwrap_or_default()
    }

    fn play_sound(&mut self, entity: u32, path: &str) {
        self.host_play_sound(entity, path)
    }

    fn schedule_frame(&mut self, entity: u32, delay: f64) {
        self.host_schedule_frame(entity, delay)
    }

    fn move_to_goal(&mut self, entity: u32, goal: u32, distance: i32) {
        self.host_move_to_goal(entity, goal, distance)
    }

    fn walk_move(&mut self, entity: u32, yaw: f64, distance: i32) -> bool {
        self.host_walk_move(entity, yaw, distance)
    }

    fn deal_damage(&mut self, target: u32, attacker: u32, damage: f64) {
        self.host_deal_damage(target, attacker, damage)
    }

    fn radius_damage(&mut self, inflictor: u32, attacker: u32, amount: f64) {
        self.host_radius_damage(inflictor, attacker, amount)
    }

    fn set_health(&mut self, actor: u32, health: i32) {
        self.host_set_health(actor, health)
    }

    fn set_velocity(&mut self, actor: u32, velocity: [f64; 3]) {
        self.host_set_velocity(actor, velocity)
    }

    fn set_origin(&mut self, actor: u32, origin: [f64; 3]) {
        self.host_set_origin(actor, origin)
    }

    fn remove_entity(&mut self, actor: u32) {
        self.host_remove_entity(actor)
    }

    fn emit_effect(&mut self, effect: &EffectSpawn) {
        self.host_emit_effect(effect)
    }

    fn spawn_missile(&mut self, spawn: &MissileSpawn) {
        self.host_spawn_missile(spawn)
    }

    fn spawn_backpack(&mut self, spawn: &BackpackSpawn) {
        self.host_spawn_backpack(spawn)
    }

    fn spawn_shambler_light(&mut self, spawn: &ShamblerLightSpawn) -> Option<u32> {
        self.host_spawn_shambler_light(spawn)
    }

    fn set_shambler_light_frame(&mut self, light: u32, frame: i32) {
        self.host_set_shambler_light_frame(light, frame)
    }

    fn spawn_wizard_shot(&mut self, shot: &WizardShot) {
        self.host_spawn_wizard_shot(shot)
    }

    fn fire_lightning(&mut self, beam: &LightningBeam) {
        self.host_fire_lightning(beam)
    }

    fn is_live(&self, actor: u32) -> bool {
        self.bodies.lock().unwrap().ids.contains_key(&actor)
    }
}

/// Driver-facing handle over the shared host: drivers step monsters
/// through `&mut SharedMonsterHost`, which delegates to the host's
/// interior-mutable inherent methods — never fabricating `&mut` to the
/// `Arc` pointee.
pub struct SharedMonsterHost(pub std::sync::Arc<Q1MonsterWorldHost>);

impl MonsterHost for SharedMonsterHost {
    fn time(&self) -> f64 {
        <Q1MonsterWorldHost as MonsterHost>::time(&self.0)
    }

    fn health(&self, actor: u32) -> f64 {
        <Q1MonsterWorldHost as MonsterHost>::health(&self.0, actor)
    }

    fn is_player(&self, actor: u32) -> bool {
        <Q1MonsterWorldHost as MonsterHost>::is_player(&self.0, actor)
    }

    fn random(&mut self) -> f64 {
        self.0.host_random()
    }

    fn body_origin(&self, actor: u32) -> [f64; 3] {
        <Q1MonsterWorldHost as MonsterHost>::body_origin(&self.0, actor)
    }

    fn velocity(&self, actor: u32) -> [f64; 3] {
        <Q1MonsterWorldHost as MonsterHost>::velocity(&self.0, actor)
    }

    fn body_angles(&self, actor: u32) -> [f64; 3] {
        <Q1MonsterWorldHost as MonsterHost>::body_angles(&self.0, actor)
    }

    fn is_grounded(&self, actor: u32) -> bool {
        <Q1MonsterWorldHost as MonsterHost>::is_grounded(&self.0, actor)
    }

    fn check_bottom(&self, actor: u32) -> bool {
        <Q1MonsterWorldHost as MonsterHost>::check_bottom(&self.0, actor)
    }

    fn players(&self) -> Vec<u32> {
        <Q1MonsterWorldHost as MonsterHost>::players(&self.0)
    }

    fn visible(&self, from_eye: [f64; 3], to_eye: [f64; 3]) -> bool {
        <Q1MonsterWorldHost as MonsterHost>::visible(&self.0, from_eye, to_eye)
    }

    fn clear_shot(&self, from_eye: [f64; 3], to_eye: [f64; 3]) -> bool {
        <Q1MonsterWorldHost as MonsterHost>::clear_shot(&self.0, from_eye, to_eye)
    }

    fn can_damage(&self, target: u32, attacker: u32) -> bool {
        <Q1MonsterWorldHost as MonsterHost>::can_damage(&self.0, target, attacker)
    }

    fn classname(&self, actor: u32) -> String {
        <Q1MonsterWorldHost as MonsterHost>::classname(&self.0, actor)
    }

    fn play_sound(&mut self, entity: u32, path: &str) {
        self.0.host_play_sound(entity, path)
    }

    fn schedule_frame(&mut self, entity: u32, delay: f64) {
        self.0.host_schedule_frame(entity, delay)
    }

    fn move_to_goal(&mut self, entity: u32, goal: u32, distance: i32) {
        self.0.host_move_to_goal(entity, goal, distance)
    }

    fn walk_move(&mut self, entity: u32, yaw: f64, distance: i32) -> bool {
        self.0.host_walk_move(entity, yaw, distance)
    }

    fn deal_damage(&mut self, target: u32, attacker: u32, damage: f64) {
        self.0.host_deal_damage(target, attacker, damage)
    }

    fn radius_damage(&mut self, inflictor: u32, attacker: u32, amount: f64) {
        self.0.host_radius_damage(inflictor, attacker, amount)
    }

    fn set_health(&mut self, actor: u32, health: i32) {
        self.0.host_set_health(actor, health)
    }

    fn set_velocity(&mut self, actor: u32, velocity: [f64; 3]) {
        self.0.host_set_velocity(actor, velocity)
    }

    fn set_origin(&mut self, actor: u32, origin: [f64; 3]) {
        self.0.host_set_origin(actor, origin)
    }

    fn remove_entity(&mut self, actor: u32) {
        self.0.host_remove_entity(actor)
    }

    fn emit_effect(&mut self, effect: &EffectSpawn) {
        self.0.host_emit_effect(effect)
    }

    fn spawn_missile(&mut self, spawn: &MissileSpawn) {
        self.0.host_spawn_missile(spawn)
    }

    fn spawn_backpack(&mut self, spawn: &BackpackSpawn) {
        self.0.host_spawn_backpack(spawn)
    }

    fn spawn_shambler_light(&mut self, spawn: &ShamblerLightSpawn) -> Option<u32> {
        self.0.host_spawn_shambler_light(spawn)
    }

    fn set_shambler_light_frame(&mut self, light: u32, frame: i32) {
        self.0.host_set_shambler_light_frame(light, frame)
    }

    fn spawn_wizard_shot(&mut self, shot: &WizardShot) {
        self.0.host_spawn_wizard_shot(shot)
    }

    fn fire_lightning(&mut self, beam: &LightningBeam) {
        self.0.host_fire_lightning(beam)
    }

    fn is_live(&self, actor: u32) -> bool {
        <Q1MonsterWorldHost as MonsterHost>::is_live(&self.0, actor)
    }
}

impl Q1MonsterWorldHost {
    /// Shared authority damage commit (`Q1WorldHost::damage` leg).
    fn apply_damage_internal(
        &self,
        target: u32,
        inflictor: u32,
        attacker: Option<u32>,
        amount: f64,
        death_type: &str,
    ) {
        self.damage_log.lock().unwrap().push((
            target,
            inflictor,
            attacker,
            amount,
            death_type.to_string(),
        ));
        let mut sync = self.bodies.lock().unwrap();
        if !sync.ids.contains_key(&target) {
            let id = self.owner.actor(target, 0);
            let owned = self
                .owner
                .owned_actor(id.clone(), Q1_MONSTER_WORLD_PROVIDER.to_string());
            sync.owned.insert(target, owned);
            sync.ids.insert(target, id);
        }
        let target_id = sync.ids.get(&target).unwrap().clone();
        let state = sync
            .combat
            .entry(target)
            .or_insert(CombatState {
                health: 100.0,
                armor: ArmorState::none(),
                mass: 100.0,
                can_take_damage: true,
                invulnerable: false,
                team: None,
                no_knockback: false,
            })
            .clone();
        // Knockback direction: inflictor -> target (world kernel only
        // needs the unit direction; the kernel scales by mass).
        let mut direction = vec3(0.0, 0.0, 0.0);
        if let Some(inflictor_id) = sync.ids.get(&inflictor).cloned() {
            if let Some(inflictor_body) = sync.table.read(&inflictor_id) {
                if let Some(target_body) = sync.table.read(&target_id) {
                    let dx = target_body.origin.x - inflictor_body.origin.x;
                    let dy = target_body.origin.y - inflictor_body.origin.y;
                    let dz = target_body.origin.z - inflictor_body.origin.z;
                    let len2 = dx * dx + dy * dy + dz * dz;
                    if len2 > 0.0 {
                        let inv = 1.0 / len2.sqrt();
                        direction = vec3(dx * inv, dy * inv, dz * inv);
                    }
                }
            }
        }
        let point = sync
            .table
            .read(&target_id)
            .map(|b| b.origin)
            .unwrap_or(direction);
        let request = DamageRequest {
            target: target_id.clone(),
            amount: amount as f32,
            knockback: amount as f32,
            direction,
            point,
            normal: vec3(0.0, 0.0, 1.0),
        };
        let flags = quake_world::gameplay::ArmorDamageFlags::default();
        let context = VictimArmorContext {
            screen_facing_dot: 1.0,
            arithmetic: Arithmetic::Binary32,
            q2: None,
        };
        match apply_damage(Some(&state), &target_id, &request, &flags, &context) {
            quake_world::authority::DamageOutcome::Committed {
                new_health,
                new_armor,
                ..
            } => {
                let entry = sync.combat.get_mut(&target).unwrap();
                entry.health = new_health;
                entry.armor = new_armor;
            }
            quake_world::authority::DamageOutcome::StaleTarget { .. } => {}
        }
    }

    /// `newChaseDirection` (`q1_monster_decisions` shape): stepwise
    /// chase toward the goal body, then sweep + turnaround fallbacks.
    fn new_chase_direction(&self, actor: u32, goal: u32, distance: i32) {
        let Some(state) = self.body(actor) else {
            return;
        };
        let Some(target) = self.body(goal) else {
            return;
        };
        let old_direction = angle_mod(
            ((self
                .bodies
                .lock()
                .unwrap()
                .movement
                .get(&actor)
                .map(|m| m.ideal_yaw)
                .unwrap_or(0.0)
                / 45.0) as i32) as f64
                * 45.0,
        );
        let turnaround = angle_mod(old_direction - 180.0);
        let dx = target.origin.x as f64 - state.origin.x as f64;
        let dy = target.origin.y as f64 - state.origin.y as f64;
        let (mut first, mut second) = chase_axes(dx, dy);
        let dist = distance as f64;
        let try_step = |host: &Q1MonsterWorldHost, direction: i32| -> bool {
            host.step_direction(actor, direction as f64, dist)
        };
        if first != -1 && second != -1 {
            let diagonal = chase_diagonal(first, second);
            if (diagonal as f64) != turnaround && try_step(self, diagonal) {
                return;
            }
        }
        // Randomized primary/secondary order mirrors the integer stream.
        if self.random_like() < 0.5 || dy.abs() > dx.abs() {
            std::mem::swap(&mut first, &mut second);
        }
        if first != -1 && (first as f64) != turnaround && try_step(self, first) {
            return;
        }
        if second != -1 && (second as f64) != turnaround && try_step(self, second) {
            return;
        }
        if try_step(self, old_direction as i32) {
            return;
        }
        if self.random_like() < 0.5 {
            let mut direction = 0;
            while direction <= 315 {
                if (direction as f64) != turnaround && try_step(self, direction) {
                    return;
                }
                direction += 45;
            }
        } else {
            let mut direction = 315;
            while direction >= 0 {
                if (direction as f64) != turnaround && try_step(self, direction) {
                    return;
                }
                direction -= 45;
            }
        }
        if try_step(self, turnaround as i32) {
            return;
        }
        // All steps failed: restore the old yaw, flag partial-ground when
        // the footing is abandoned (the next step may keep the move).
        let mut sync = self.bodies.lock().unwrap();
        if let Some(entry) = sync.movement.get_mut(&actor) {
            entry.ideal_yaw = old_direction;
        }
        drop(sync);
        if !self.check_bottom(actor) {
            let mut sync = self.bodies.lock().unwrap();
            if let Some(entry) = sync.movement.get_mut(&actor) {
                entry.flags |= Q1_FLAG_PARTIALGROUND;
            }
        }
    }

    /// One `random()` draw without requiring `&mut self` (interior RNG).
    fn random_like(&self) -> f64 {
        let mut state = self.rng.lock().unwrap();
        let mut x = *state;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        *state = x;
        let raw = x.wrapping_mul(2685821657736338717);
        ((raw >> 11) as f64) / ((1u64 << 53) as f64)
    }
}
