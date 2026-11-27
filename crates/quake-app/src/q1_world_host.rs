// NEEDS-LIB-REGISTRATION
// SPDX-License-Identifier: GPL-2.0-or-later
//! Real [`Q1FoundationHost`] over the installed Q1 BSP.
//!
//! Port leg for the TS `Q1FoundationHost` (`content/q1/foundation/types.ts`):
//! `actors`/`bodies` come from a `quake-world` [`BodyTable`], `combat` from
//! the `quake-world` gameplay authority kernel
//! ([`quake_world::authority::apply_damage`]), and `trace`/`contents`
//! from the installed map hull ([`Q1Hull`], the same world-model clip
//! hull `SharedSimulation::install_map_bsp` builds via
//! `q1_hull_from_bsp`). Compared to `MockQ1Host` (in-crate, empty world):
//!
//! * traces are real BSP point/hull sweeps, not injected closures;
//! * bodies are published in `BodyTable` (read / write / link), not only
//!   recorded;
//! * damage commits through the armor + reaction kernel (armor stages,
//!   death/pain reactions, knockback) instead of plain subtraction.
//!
//! Orchestrator wiring (single file, no other edits):
//!
//! ```text
//! let host = Arc::new(Q1WorldHost::new(seed));
//! let install = host.install_map(&bsp_bytes, "id1/maps/e2m2.bsp")?;
//! let mut game = Q1EntityServices::with_host(host.clone().into_host());
//! register_foundation_callbacks(&mut game)?;
//! let mut foundation = Q1Foundation::new(game);
//! foundation.spawn_map(&install.entities, &install.model_bounds, "id1/maps/e2m2.bsp")?;
//! host.sync_from_services(&foundation.game);
//! register_q1_precaches(&mut foundation.game.precaches, "id1/maps/e2m2.bsp", install.model_bounds.len().saturating_sub(1))?;
//! ```
//!
//! Until `install_map` decodes a Q1 BSP the host fails open like the
//! empty world for `visible`/`ground_at` is never assumed: `visible`
//! with no hull answers `true` (no geometry to block), `ground_at`
//! with no hull fails closed with the named world-host error (same as
//! `NullQ1Host`), so a missing hull is never silent success.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use quake_content::q1_entity_services::{Q1FoundationHost, Q1HostEvent};
use quake_contracts::identity::{create_identity_owner, ActorId, IdentityOwner, OwnedActor};
use quake_contracts::math::{vec3, Bounds, Vec3};
use quake_world::authority::{apply_damage, DamageRequest};
use quake_world::collision::{
    hull_point_contents, trace_hull, trace_point, Q1ClipChild, Q1ClipNode, Q1Hull, TraceResult,
};
use quake_world::gameplay::{
    Arithmetic, ArmorState, CombatState, RegularArmorState, VictimArmorContext,
};
use quake_world::{BodyState, BodyTable};

/// Provider label baked into the owned actors minted by this host.
pub const Q1_WORLD_PROVIDER: &str = "q1-world-host";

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

/// World-model player hull from a decoded [`quake_formats::q1_bsp::Q1Map`]:
/// planes + clipnodes + world-model bounds, rooted at the world model's
/// clip headnode (hull 1, falling back to hull 2). Identical construction
/// to `SharedSimulation::install_map_bsp`'s `q1_hull_from_bsp`; `None`
/// when the BSP carries no usable clip hull (BSP2-era lumps).
pub fn q1_hull_from_map(map: &quake_formats::q1_bsp::Q1Map) -> Option<Q1Hull> {
    let world = map.models.first()?;
    let first = if world.headnodes[1] >= 0 {
        world.headnodes[1]
    } else if world.headnodes[2] >= 0 {
        world.headnodes[2]
    } else {
        return None;
    };
    let clipnodes = map
        .clipnodes
        .iter()
        .map(|node| {
            let children: Vec<Q1ClipChild> = node
                .children
                .iter()
                .map(|child| match *child {
                    quake_formats::q1_bsp_records::Q1ClipChild::ClipNode { index } => {
                        Q1ClipChild::ClipNode { index }
                    }
                    quake_formats::q1_bsp_records::Q1ClipChild::Contents { value } => {
                        Q1ClipChild::Contents { value }
                    }
                })
                .collect();
            Q1ClipNode {
                plane: node.plane,
                children: [children[0], children[1]],
            }
        })
        .collect();
    let planes = map
        .planes
        .iter()
        .map(|plane| quake_contracts::math::Plane {
            normal: vec3(
                plane.plane.normal.x,
                plane.plane.normal.y,
                plane.plane.normal.z,
            ),
            distance: plane.plane.distance,
        })
        .collect();
    let clip_bounds = Bounds {
        min: to_vec3([
            world.bounds.min.x as f64,
            world.bounds.min.y as f64,
            world.bounds.min.z as f64,
        ]),
        max: to_vec3([
            world.bounds.max.x as f64,
            world.bounds.max.y as f64,
            world.bounds.max.z as f64,
        ]),
    };
    let last = if map.clipnodes.is_empty() {
        0
    } else {
        map.clipnodes.len() as i32 - 1
    };
    Some(Q1Hull {
        planes,
        clipnodes,
        first_clipnode: first,
        last_clipnode: last,
        clip_bounds,
    })
}

/// Decode a Q1 BSP and build its world-model hull.
pub fn q1_hull_from_bsp_bytes(bsp_bytes: &[u8], source: &str) -> Result<Option<Q1Hull>, String> {
    if bsp_bytes.is_empty() {
        return Err("Map BSP source is empty".to_string());
    }
    let map = quake_formats::q1_bsp::read_q1_bsp(bsp_bytes, source)?;
    Ok(q1_hull_from_map(&map))
}

/// Inline-model bounds (`spawnEntities` `model_bounds`) from a decoded map.
pub fn q1_model_bounds(map: &quake_formats::q1_bsp::Q1Map) -> Vec<([f64; 3], [f64; 3])> {
    map.models
        .iter()
        .map(|model| {
            (
                [
                    model.bounds.min.x as f64,
                    model.bounds.min.y as f64,
                    model.bounds.min.z as f64,
                ],
                [
                    model.bounds.max.x as f64,
                    model.bounds.max.y as f64,
                    model.bounds.max.z as f64,
                ],
            )
        })
        .collect()
}

/// Decoded Q1 map install: everything `Q1Foundation::spawn_map` needs,
/// plus the hull to hand to the host.
#[derive(Clone, Debug)]
pub struct Q1WorldInstall {
    pub entities: Vec<quake_formats::Q1Entity>,
    pub entities_text: String,
    pub model_bounds: Vec<([f64; 3], [f64; 3])>,
    pub map_name: String,
    pub hull: Option<Q1Hull>,
}

/// Decode `bsp_bytes`, build the hull + model bounds, and parse the
/// entity lump. Fails closed on empty / undecodable input (same
/// messages as `install_map_bsp`).
pub fn install_q1_map(bsp_bytes: &[u8], source: &str) -> Result<Q1WorldInstall, String> {
    if bsp_bytes.is_empty() {
        return Err("Map BSP source is empty".to_string());
    }
    let map = quake_formats::q1_bsp::read_q1_bsp(bsp_bytes, source)?;
    let hull = q1_hull_from_map(&map);
    let entities_text = String::from_utf8_lossy(&map.entities).into_owned();
    let entities = quake_formats::parse_q1_entities(&entities_text)?;
    Ok(Q1WorldInstall {
        model_bounds: q1_model_bounds(&map),
        map_name: quake_content::q1_runtime::map_name_from(source),
        hull,
        entities,
        entities_text,
    })
}

/// Precache leg (`Q1PrecacheRegistry` / `precache-world.ts`): declare the
/// world BSP, its inline brush models, and the fixed world sounds/models
/// in world order (sounds then models). Requires a fresh loading
/// registry; fails closed with the registry's own errors.
pub fn register_q1_precaches(
    registry: &mut quake_content::q1_precache::PrecacheRegistry,
    world_path: &str,
    inline_models: usize,
) -> Result<(), String> {
    if inline_models > i64::MAX as usize {
        return Err("Invalid Q1 inline model count".to_string());
    }
    registry.begin_world_checked(world_path, inline_models as i64)?;
    for path in quake_content::q1_precache::WORLD_SOUNDS {
        registry.sound_checked(path)?;
    }
    for path in quake_content::q1_precache::WORLD_MODELS {
        registry.model_checked(path)?;
    }
    Ok(())
}

struct BodySync {
    table: BodyTable,
    ids: HashMap<u64, ActorId>,
    owned: HashMap<u64, OwnedActor>,
    combat: HashMap<u64, CombatState>,
    classnames: HashMap<u64, String>,
}

/// Real Q1 host backed by a BSP hull + `BodyTable` + authority damage.
///
/// Every method takes `&self` (the `Q1FoundationHost` contract), so all
/// state sits behind mutexes. Clone the table pieces out via the
/// [`Q1WorldHost::body`]/[`Q1WorldHost::combat_state`] accessors when
/// the movement provider needs them.
pub struct Q1WorldHost {
    rng: Mutex<u64>,
    hull: Mutex<Option<Q1Hull>>,
    owner: IdentityOwner,
    bodies: Mutex<BodySync>,
    players: Mutex<Vec<u64>>,
    events: Mutex<Vec<Q1HostEvent>>,
    moved: Mutex<Vec<(u64, [f64; 3])>>,
    damage_log: Mutex<Vec<(u64, u64, Option<u64>, f64, String)>>,
    cleared: Mutex<Vec<u64>>,
}

impl Q1WorldHost {
    /// New host with the given xorshift64* seed (0 normalized nonzero,
    /// same stream shape as `MockQ1Host`).
    pub fn new(seed: u64) -> Q1WorldHost {
        Q1WorldHost {
            rng: Mutex::new(if seed == 0 {
                0x9E37_79B9_7F4A_7C15
            } else {
                seed
            }),
            hull: Mutex::new(None),
            owner: create_identity_owner(Q1_WORLD_PROVIDER),
            bodies: Mutex::new(BodySync {
                table: BodyTable::new(),
                ids: HashMap::new(),
                owned: HashMap::new(),
                combat: HashMap::new(),
                classnames: HashMap::new(),
            }),
            players: Mutex::new(Vec::new()),
            events: Mutex::new(Vec::new()),
            moved: Mutex::new(Vec::new()),
            damage_log: Mutex::new(Vec::new()),
            cleared: Mutex::new(Vec::new()),
        }
    }

    /// Wrap in the shared host handle `Q1EntityServices::with_host` takes.
    pub fn into_host(self: Arc<Self>) -> Arc<dyn Q1FoundationHost> {
        self
    }

    /// Decode `bsp_bytes`, install the hull, and return the
    /// [`Q1WorldInstall`] (`spawn_map` inputs + hull). The decoded hull
    /// is stored before the install struct is returned so traces answer
    /// against the authored BSP from the first `spawn_map` onward.
    pub fn install_map(&self, bsp_bytes: &[u8], source: &str) -> Result<Q1WorldInstall, String> {
        let install = install_q1_map(bsp_bytes, source)?;
        *self.hull.lock().unwrap() = install.hull.clone();
        Ok(install)
    }

    /// Install an already-built hull (e.g. from
    /// [`q1_hull_from_map`] when the caller decoded the map itself).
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
    /// the actor's live health, damageability from its flag), and record
    /// its classname. Idempotent; re-registering updates in place.
    #[allow(clippy::too_many_arguments)]
    pub fn register_body(
        &self,
        token: u64,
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
    ) {
        let mut sync = self.bodies.lock().unwrap();
        if !sync.ids.contains_key(&token) {
            let id = self.owner.actor(token as u32, 0);
            let owned = self
                .owner
                .owned_actor(id.clone(), Q1_WORLD_PROVIDER.to_string());
            sync.owned.insert(token, owned);
            sync.ids.insert(token, id);
        }
        let owned = sync.owned.get(&token).unwrap().clone();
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
            token,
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
        sync.classnames.insert(token, classname.to_string());
    }

    /// Register every actor the services module has spawned, in slot
    /// order. Call after `Q1Foundation::spawn_map` (and whenever actors
    /// appear/move authoritatively in bulk).
    pub fn sync_from_services(
        &self,
        services: &quake_content::q1_entity_services::Q1EntityServices,
    ) {
        let mut actors = services.entities.clone();
        actors.sort_by_key(|actor| actor.slot);
        for actor in &actors {
            let (armor_points, armor_absorption) = services.armor(actor.token);
            self.register_body(
                actor.token,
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
            );
        }
    }

    /// Remove one actor from the tables (`actors.onRelease` leg).
    pub fn release(&self, token: u64) {
        let mut sync = self.bodies.lock().unwrap();
        if let Some(id) = sync.ids.remove(&token) {
            sync.table.remove(&id);
        }
        sync.owned.remove(&token);
        sync.combat.remove(&token);
        sync.classnames.remove(&token);
    }

    /// `BodyTable.read` for a foundation token.
    pub fn body(&self, token: u64) -> Option<BodyState> {
        let sync = self.bodies.lock().unwrap();
        sync.ids.get(&token).and_then(|id| sync.table.read(id))
    }

    /// Live origin of a foundation token.
    pub fn body_origin(&self, token: u64) -> Option<[f64; 3]> {
        self.body(token).map(|state| from_vec3(state.origin))
    }

    /// Live combat state for a foundation token.
    pub fn combat_state(&self, token: u64) -> Option<CombatState> {
        self.bodies.lock().unwrap().combat.get(&token).cloned()
    }

    /// Actor id minted for a foundation token.
    pub fn actor_id(&self, token: u64) -> Option<ActorId> {
        self.bodies.lock().unwrap().ids.get(&token).cloned()
    }

    pub fn admit_player(&self, token: u64) {
        let mut players = self.players.lock().unwrap();
        if !players.contains(&token) {
            players.push(token);
        }
    }

    pub fn set_health(&self, token: u64, health: f64) {
        let mut sync = self.bodies.lock().unwrap();
        sync.combat
            .entry(token)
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

    pub fn set_classname(&self, token: u64, classname: &str) {
        self.bodies
            .lock()
            .unwrap()
            .classnames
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
}

impl Q1FoundationHost for Q1WorldHost {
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
        let guard = self.hull.lock().unwrap();
        let Some(hull) = guard.as_ref() else {
            return Err("Q1 barrel drop requires a world host".to_string());
        };
        let hit = trace_point(
            hull,
            to_vec3(from),
            to_vec3([from[0], from[1], from[2] - 4096.0]),
        );
        if hit.fraction < 1.0 && !hit.startsolid {
            Ok(from_vec3(hit.endpos))
        } else {
            Err("Q1 barrel drop found no ground".to_string())
        }
    }

    fn visible(&self, from: [f64; 3], to: [f64; 3]) -> bool {
        let guard = self.hull.lock().unwrap();
        match guard.as_ref() {
            None => true,
            Some(hull) => trace_point(hull, to_vec3(from), to_vec3(to)).fraction == 1.0,
        }
    }

    fn move_body(&self, token: u64, origin: [f64; 3]) -> Result<(), String> {
        let mut sync = self.bodies.lock().unwrap();
        let id = match sync.ids.get(&token) {
            Some(id) => id.clone(),
            None => {
                let id = self.owner.actor(token as u32, 0);
                let owned = self
                    .owner
                    .owned_actor(id.clone(), Q1_WORLD_PROVIDER.to_string());
                sync.owned.insert(token, owned);
                sync.ids.insert(token, id.clone());
                id
            }
        };
        let owned = sync.owned.get(&token).unwrap().clone();
        let mut state = sync.table.read(&id).unwrap_or(BodyState {
            origin: to_vec3([0.0, 0.0, 0.0]),
            angles: vec3(0.0, 0.0, 0.0),
            velocity: vec3(0.0, 0.0, 0.0),
            bounds: bounds_from_parts([-16.0, -16.0, -24.0], [16.0, 16.0, 32.0]),
            ground: None,
        });
        state.origin = to_vec3(origin);
        sync.table.write(&owned, state);
        sync.table.link(&owned, Some(to_vec3(origin)));
        self.moved.lock().unwrap().push((token, origin));
        Ok(())
    }

    fn is_player(&self, token: u64) -> bool {
        self.players.lock().unwrap().contains(&token)
    }

    fn classname_of(&self, token: u64) -> String {
        self.bodies
            .lock()
            .unwrap()
            .classnames
            .get(&token)
            .cloned()
            .unwrap_or_default()
    }

    fn health_of(&self, token: u64) -> f64 {
        self.bodies
            .lock()
            .unwrap()
            .combat
            .get(&token)
            .map(|s| s.health as f64)
            .unwrap_or(0.0)
    }

    fn damage(
        &self,
        target: u64,
        inflictor: u64,
        attacker: Option<u64>,
        amount: f64,
        death_type: &str,
    ) -> Result<(), String> {
        self.damage_log.lock().unwrap().push((
            target,
            inflictor,
            attacker,
            amount,
            death_type.to_string(),
        ));
        let mut sync = self.bodies.lock().unwrap();
        let target_id = match sync.ids.get(&target) {
            Some(id) => id.clone(),
            None => {
                let id = self.owner.actor(target as u32, 0);
                let owned = self
                    .owner
                    .owned_actor(id.clone(), Q1_WORLD_PROVIDER.to_string());
                sync.owned.insert(target, owned);
                sync.ids.insert(target, id.clone());
                id
            }
        };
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
        let mut direction = vec3(0.0, 0.0, 0.0);
        if let Some(id) = sync.ids.get(&inflictor).cloned() {
            if let Some(inflictor_body) = sync.table.read(&id) {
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
                Ok(())
            }
            quake_world::authority::DamageOutcome::StaleTarget { .. } => {
                Err(format!("Q1 stale damage target: {target}"))
            }
        }
    }

    fn clear_powerups(&self, token: u64) -> Result<(), String> {
        self.cleared.lock().unwrap().push(token);
        let mut sync = self.bodies.lock().unwrap();
        if let Some(state) = sync.combat.get_mut(&token) {
            state.armor.powered = quake_world::gameplay::PoweredProtectionState::None;
        }
        Ok(())
    }
}
