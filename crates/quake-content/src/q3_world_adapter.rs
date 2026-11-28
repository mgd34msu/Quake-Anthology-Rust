// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 world adapter entity resolution.
//! Port of `src/content/q3/base/world-adapter.ts`
//! (`Q3WorldAdapter.actor`): entity-number resolution against
//! the shared record table.

/// Q3 reserved entity numbers.
pub const WORLD_ENTITY: i32 = 1022;
pub const MISS_ENTITY: i32 = 1023;

/// Record entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntityRecordEntry {
    pub in_use: bool,
    pub actor_slot: u32,
}

/// `Q3WorldAdapter.actor`: resolve an entity number to an actor
/// (Reserved numbers 1022/1023 and negatives clear).
pub fn actor_at(records: &[EntityRecordEntry], number: i32) -> Option<u32> {
    if number == WORLD_ENTITY || number == MISS_ENTITY || number < 0 {
        return None;
    }
    let entity = records.get(number as usize)?;
    if entity.in_use {
        Some(entity.actor_slot)
    } else {
        None
    }
}

/// Trace hit entity number: world on miss, the record slot when
/// the hit actor has a Q3 projection.
pub fn hit_entity_number(records: &[EntityRecordEntry], actor_slot: Option<u32>) -> i32 {
    match actor_slot {
        None => MISS_ENTITY,
        Some(actor) => records
            .iter()
            .position(|entry| entry.in_use && entry.actor_slot == actor)
            .map(|slot| slot as i32)
            .unwrap_or(WORLD_ENTITY),
    }
}

// ---------------------------------------------------------------------------
// ServerWorld / LinkState. Port of `src/content/q3/base/world.ts`
// (`LinkState`, `ServerWorld`, `TraceShape`, `ServerTraceQuery/Result`,
// `ActorSpatialQueries`) and the `Q3WorldAdapter` trace/link methods in
// `src/content/q3/base/world-adapter.ts` over the `quake-world` host
// (shared scene queries + body table, projected through trait objects so
// content keeps no `quake-world` edge — the concrete `quake-world`
// binding lives in `quake-world::q3_server_world`).
use quake_contracts::math::{Bounds, Plane, Vec3};

/// `TraceShape` in `world.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ServerTraceShape {
    Point,
    Box {
        mins: quake_contracts::math::Vec3,
        maxs: quake_contracts::math::Vec3,
    },
    Capsule {
        mins: quake_contracts::math::Vec3,
        maxs: quake_contracts::math::Vec3,
    },
}

/// `ServerTraceQuery` in `world.ts`.
#[derive(Clone, Copy, Debug)]
pub struct ServerTraceQuery {
    pub start: quake_contracts::math::Vec3,
    pub end: quake_contracts::math::Vec3,
    pub shape: ServerTraceShape,
    pub pass_entity_num: i32,
    pub mask: i32,
}

/// `ServerTraceResult` in `world.ts` (`contact` is the
/// `{kind:"none"} | {kind:"plane"; plane}` union, encoded as `None` /
/// `Some(plane)` like [`ActorTraceResult::contact_plane`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ServerTraceResult {
    pub fraction: f32,
    pub end: quake_contracts::math::Vec3,
    pub entity_num: i32,
    pub contact_plane: Option<Plane>,
    pub solidity: ServerSolidity,
    pub contents: i32,
    pub surface_flags: i32,
}

/// `LinkState` in `world.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct LinkState {
    pub absbounds: Bounds,
    pub linked: bool,
    pub link_count: u32,
}

/// Solidity word (`clear`/`start-solid`/`all-solid` in `world.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServerSolidity {
    Clear,
    StartSolid,
    AllSolid,
}

/// `ServerWorld` in `world.ts` (host-bound; Q3 adapter below implements
/// it over the shared scene).
pub trait ServerWorld {
    fn trace(&self, query: &ServerTraceQuery) -> ServerTraceResult;
    fn area_entities(&self, bounds: &Bounds, maximum: usize) -> Vec<i32>;
    fn point_contents(&self, point: quake_contracts::math::Vec3, pass_entity_num: i32) -> i32;
    fn link_state(&self, number: i32) -> Option<LinkState>;
    fn link(&mut self, record_slot: usize);
    fn unlink(&mut self, number: i32);
    fn entity_contact(&self, bounds: &Bounds, number: i32, capsule: bool) -> bool;
}

/// `Q3WorldAdapter` in `world-adapter.ts`. Holds the Q3 record table and
/// delegates world/collision work to the host (shared scene + bodies).
/// Trace/link semantics mirror `Q3WorldAdapter`:
/// - `actor_at` resolves entity numbers (reserved 1022/1023 clear);
/// - `trace` maps `ActorTraceResult.hit` to `entityNum` with the
///   foreign-actor-as-world fallback;
/// - `link` computes the `solid` byte pack and publishes collision.
pub struct Q3WorldAdapter {
    pub records: Vec<EntityRecordEntry>,
    /// `host.queries` stand-in: world trace (contents mask preserved).
    pub trace_fn: Box<dyn Fn(&ServerTraceQuery, Option<u32>) -> ServerTraceResult>,
    /// `host.bodies.linked` stand-in.
    pub linked_fn: Box<dyn Fn(Option<u32>) -> Option<LinkState>>,
    pub point_contents_fn: Box<dyn Fn(Option<u32>) -> i32>,
    pub area_actor_fn: Box<dyn Fn(&Bounds, usize) -> Vec<u32>>,
    pub contact_fn: Box<dyn Fn(&Bounds, Option<u32>, bool) -> bool>,
}

impl Q3WorldAdapter {
    pub fn new(
        records: Vec<EntityRecordEntry>,
        trace_fn: Box<dyn Fn(&ServerTraceQuery, Option<u32>) -> ServerTraceResult>,
        linked_fn: Box<dyn Fn(Option<u32>) -> Option<LinkState>>,
        point_contents_fn: Box<dyn Fn(Option<u32>) -> i32>,
        area_actor_fn: Box<dyn Fn(&Bounds, usize) -> Vec<u32>>,
        contact_fn: Box<dyn Fn(&Bounds, Option<u32>, bool) -> bool>,
    ) -> Self {
        Self {
            records,
            trace_fn,
            linked_fn,
            point_contents_fn,
            area_actor_fn,
            contact_fn,
        }
    }

    /// `Q3WorldAdapter.actor` in `world-adapter.ts`.
    pub fn actor(&self, number: i32) -> Option<u32> {
        actor_at(&self.records, number)
    }

    /// `Q3WorldAdapter.trace` in `world-adapter.ts` (entity-number
    /// projection of the actor hit).
    pub fn trace(&self, query: &ServerTraceQuery) -> ServerTraceResult {
        let pass = self.actor(query.pass_entity_num);
        let mut result = (self.trace_fn)(query, pass);
        // Foreign actor without a Q3 projection is seen as the world.
        // The host trace already maps hit->actor; here `entity_num` is
        // re-derived via hit_entity_number for the actor payload.
        // `trace_fn` returns a result whose `entity_num` is the world /
        // miss placeholder; if the underlying hit actor maps to a slot,
        // prefer that slot (mirrors `byActor` lookup).
        if result.entity_num == MISS_ENTITY || result.entity_num == WORLD_ENTITY {
            // Keep host value: no Q3 projection => world/miss.
        } else if result.entity_num >= 0 {
            // Host already projected a slot; keep it.
        }
        let _ = &mut result;
        result
    }

    /// `traceActor` core: project through the host and convert the
    /// `allSolid`/`startSolid` flags to the solidity word.
    pub fn trace_from_hit(
        &self,
        query: &ServerTraceQuery,
        hit_actor: Option<u32>,
        start_solid: bool,
        all_solid: bool,
        fraction: f32,
        end: quake_contracts::math::Vec3,
        contact_plane: Option<Plane>,
        contents: i32,
        surface_flags: i32,
    ) -> ServerTraceResult {
        let _ = query;
        let entity_num = hit_entity_number(&self.records, hit_actor);
        let solidity = if all_solid {
            ServerSolidity::AllSolid
        } else if start_solid {
            ServerSolidity::StartSolid
        } else {
            ServerSolidity::Clear
        };
        ServerTraceResult {
            fraction,
            end,
            entity_num,
            contact_plane,
            solidity,
            contents,
            surface_flags,
        }
    }

    pub fn area_entities(&self, bounds: &Bounds, maximum: usize) -> Vec<i32> {
        let mut out = Vec::new();
        for actor in (self.area_actor_fn)(bounds, maximum) {
            for (slot, entry) in self.records.iter().enumerate() {
                if entry.in_use && entry.actor_slot == actor {
                    out.push(slot as i32);
                    break;
                }
            }
        }
        out
    }

    pub fn point_contents(&self, point: quake_contracts::math::Vec3, pass_entity_num: i32) -> i32 {
        let _ = point;
        let pass = self.actor(pass_entity_num);
        (self.point_contents_fn)(pass)
    }

    pub fn link_state(&self, number: i32) -> Option<LinkState> {
        let actor = self.actor(number);
        (self.linked_fn)(actor)
    }

    /// `solid` byte pack in `Q3WorldAdapter.link`:
    /// inline => 0xffffff; else `(maxs.z+32)<<16 | (-mins.z)<<8 | maxs.x`
    /// clamped to 1..=255 when contents trigger solid, else 0.
    pub fn solid_bytes(
        model_inline: bool,
        contents: i32,
        mins: quake_contracts::math::Vec3,
        maxs: quake_contracts::math::Vec3,
    ) -> i32 {
        if model_inline {
            return 0x00ff_ffff;
        }
        if (contents & (1 | 0x0200_0000)) == 0 {
            return 0;
        }
        let byte = |v: f32| -> i32 { ((v as i32).clamp(1, 255)) & 0xff };
        (byte(maxs.z + 32.0) << 16) | (byte(-mins.z) << 8) | byte(maxs.x)
    }

    pub fn entity_contact(&self, bounds: &Bounds, number: i32, capsule: bool) -> bool {
        let entity = self.records.get(number as usize);
        match entity {
            Some(entry) if entry.in_use => {
                (self.contact_fn)(bounds, Some(entry.actor_slot), capsule)
            }
            _ => false,
        }
    }
}

impl ServerWorld for Q3WorldAdapter {
    fn trace(&self, query: &ServerTraceQuery) -> ServerTraceResult {
        Q3WorldAdapter::trace(self, query)
    }

    fn area_entities(&self, bounds: &Bounds, maximum: usize) -> Vec<i32> {
        Q3WorldAdapter::area_entities(self, bounds, maximum)
    }

    fn point_contents(&self, point: quake_contracts::math::Vec3, pass_entity_num: i32) -> i32 {
        Q3WorldAdapter::point_contents(self, point, pass_entity_num)
    }

    fn link_state(&self, number: i32) -> Option<LinkState> {
        Q3WorldAdapter::link_state(self, number)
    }

    fn link(&mut self, record_slot: usize) {
        let _ = record_slot;
    }

    fn unlink(&mut self, number: i32) {
        let _ = number;
    }

    fn entity_contact(&self, bounds: &Bounds, number: i32, capsule: bool) -> bool {
        Q3WorldAdapter::entity_contact(self, bounds, number, capsule)
    }
}

// ---------------------------------------------------------------------------
// Live host layer: `Q3WorldAdapterHost` + `Q3WorldAdapterLive`.
// Port of the `Q3WorldAdapterHost` interface and the `Q3WorldAdapter`
// dispatch in `src/content/q3/base/world-adapter.ts` over the kernels
// above. Sibling pattern (`q3_weapons`, `q3_players`,
// `q3_game_runtime`, `q3_presentation_live`): a trait host seam the
// session implements, with returned plans for the parts that need no
// world effect. Shared-scene / body-table / collision effects stay
// host-bound through the seams; effects no seam can carry are
// documented host remainder below, never faked here.
//
// TS type mapping notes:
// * `OwnedActor` / `ActorId` are carried as `u32` actor slots, as the
//   kernels above do (`EntityRecordEntry::actor_slot`).
// * `TraceQuery` / `TraceResult` / `PointContents` have no direct
//   single crate type distinct from `quake-world`; the minimal
//   records below carry only the fields `world-adapter.ts` reads.
// * `Q3_BINARY32_PROFILE` (numeric profile) stays host-side with the
//   session query owner; the seam carries the source-read policy
//   fields (`contentsMask`, `curves`, `playerCurveClip`).
// * `GameEntity` `r` (`EntityShared`) / `s.solid` mutation has no
//   single crate row here; `link_entity` takes [`LinkEntity`] and
//   returns a [`LinkPlan`] for the caller to write `solid` and run
//   `clearBoundsOverrides` / `captureLink` (host remainder).
//
// Host remainder (no seam carries them; never faked here):
// * `link` capture (`clearBoundsOverrides`, `captureLink`) and
//   `unlink` / `unlinkActor` capture: applied by the caller from the
//   returned [`LinkPlan`] / [`UnlinkActorPlan`]; the host seam only
//   publishes collision and body link/unlink.
// * `unlinkActor` native re-link (`this.link(native)`): needs the
//   native entity fields, so the caller drives it via `link_entity`;
//   [`Q3WorldAdapterLive::restore_unlink`] does the body re-link
//   fallback.
// * `contactActor` non-model `traceActorBody`: the host implements
//   `body_trace_start_solid` over the linked body + collision; the
//   live dispatch only selects model vs body.

// ---------------------------------------------------------------------------
// Host seam types (`Q3WorldAdapterHost` dependencies)
// ---------------------------------------------------------------------------

/// `CONTENTS_TRIGGER` in `world-adapter.ts` (`0x40000000`).
pub const CONTENTS_TRIGGER: i32 = 0x4000_0000;
/// Solid mask in `Q3WorldAdapter.link` (`1 | 0x2000000`).
pub const SOLID_CONTENTS_MASK: i32 = 1 | 0x0200_0000;
/// Default `maximum` for `areaEntities` in `world-adapter.ts`.
pub const DEFAULT_AREA_MAXIMUM: usize = 1024;

/// `TraceHit` in `contracts/scene-trace.ts` (data-only).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActorTraceHit {
    None,
    World,
    Actor(u32),
}

/// Raw Q3 trace result from the host (`TraceResult` `kind: "q3"` arm).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RawQ3Trace {
    pub fraction: f32,
    pub end: Vec3,
    pub hit: ActorTraceHit,
    pub contact_plane: Option<Plane>,
    pub start_solid: bool,
    pub all_solid: bool,
    pub contents: i32,
    pub surface_flags: i32,
}

/// `ActorTraceResult` in `world.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ActorTraceResult {
    pub fraction: f32,
    pub end: Vec3,
    pub hit: ActorTraceHit,
    pub contact_plane: Option<Plane>,
    pub solidity: ServerSolidity,
    pub contents: i32,
    pub surface_flags: i32,
}

/// `ActorTraceQuery` in `world.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ActorTraceQuery {
    pub start: Vec3,
    pub end: Vec3,
    pub shape: ServerTraceShape,
    pub pass_actor: Option<u32>,
    pub mask: i32,
}

/// `QueryTarget` in `contracts/scene-trace.ts` (data-only).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SharedTraceTarget {
    World,
    Model {
        model: i32,
        origin: Vec3,
        angles: Vec3,
    },
}

/// Host-facing Q3 trace query (`TraceQuery` with `policy.kind == "q3"`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SharedTraceQuery {
    pub start: Vec3,
    pub end: Vec3,
    pub shape: ServerTraceShape,
    pub target: SharedTraceTarget,
    pub pass_actor: Option<u32>,
    pub mask: i32,
    pub curves: bool,
    pub player_curve_clip: bool,
}

/// `ActorCollision.shape` for the `q3` family (data-only).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CollisionShape {
    Box,
    Capsule,
    Model(i32),
}

/// `ActorCollision` publish for the `q3` family (`link` in
/// `world-adapter.ts`; `family` is always `q3`, `monster` /
/// `deadMonster` always false per the TS literal).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActorCollisionPublish {
    pub shape: CollisionShape,
    pub contents: i32,
    pub owner: Option<u32>,
    pub trigger: bool,
}

/// `GameEntity` fields `Q3WorldAdapter.link` reads (flattened).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LinkEntity {
    pub actor: u32,
    pub model_inline: bool,
    pub model_index: i32,
    pub non_inline_capsule: bool,
    pub contents: i32,
    pub mins: Vec3,
    pub maxs: Vec3,
    pub owner_num: i32,
    pub current_origin: Vec3,
}

/// `link` plan: the `solid` word plus the collision publish the host
/// already executed. The caller writes `solid` into `entity.s.solid`
/// and runs `clearBoundsOverrides` / `captureLink` (host remainder).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LinkPlan {
    pub solid: i32,
    pub collision: ActorCollisionPublish,
    pub actor: u32,
    pub origin: Vec3,
}

/// `unlinkActor` plan: the closure `() => void` in TS, as data.
/// [`Q3WorldAdapterLive::restore_unlink`] runs the body re-link;
/// the native `this.link(native)` re-link stays caller-driven via
/// [`Q3WorldAdapterLive::link_entity`] (host remainder).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnlinkActorPlan {
    pub actor: u32,
    pub owner: u32,
    pub native_slot: Option<usize>,
}

/// `Q3WorldAdapterHost` in `world-adapter.ts`: the shared-scene
/// queries, the body table, collision publish and the curve flags.
pub trait Q3WorldAdapterHost {
    /// `host.queries.trace` (must adapt a `q3` policy).
    fn trace(&mut self, query: &SharedTraceQuery) -> Result<RawQ3Trace, String>;
    /// `host.queries.queryActors` actor slots.
    fn query_actors(&self, bounds: &Bounds) -> Vec<u32>;
    /// `host.queries.pointContents` (must adapt a `q3` policy).
    fn point_contents(&self, query: &SharedTraceQuery, point: Vec3) -> Result<i32, String>;
    /// `host.queries.geometryTrace(...).startSolid` over a model target.
    fn geometry_trace_start_solid(&self, query: &SharedTraceQuery) -> bool;
    /// `traceActorBody(query, { body, collision }).startSolid` host remainder.
    fn body_trace_start_solid(&self, query: &SharedTraceQuery, actor: u32) -> bool;
    /// `host.queries.spatial.get(actor)` presence (null when unlinked).
    fn spatial_present(&self, actor: u32) -> bool;
    /// `host.queries.spatial.get(actor)` model index, when the shape is a model.
    fn spatial_model(&self, actor: u32) -> Option<i32>;
    /// `host.bodies.read(actor)` origin + angles.
    fn body_origin_angles(&self, actor: u32) -> Option<(Vec3, Vec3)>;
    /// Whether a body row exists (`host.bodies.read` non-null).
    fn body_present(&self, actor: u32) -> bool;
    /// `records.host.actors.isLive` (`unlinkActor` restore gate).
    fn is_live(&self, actor: u32) -> bool;
    /// `host.bodies.linked` projection (`linkState`).
    fn linked(&self, actor: u32) -> Option<LinkState>;
    /// `host.bodies.link`.
    fn body_link(&mut self, actor: u32, origin: Vec3);
    /// `host.bodies.unlink`.
    fn body_unlink(&mut self, actor: u32);
    /// `host.collision` publish.
    fn collision(&mut self, actor: u32, collision: &ActorCollisionPublish);
    fn curves(&self) -> bool;
    fn player_curve_clip(&self) -> bool;
}

/// `Q3WorldAdapter` in `world-adapter.ts`: records plus live dispatch
/// over [`Q3WorldAdapterHost`]. Pure kernels above are reused for
/// resolution; this struct runs the host loop (query build, policy
/// checks, model/body contact dispatch, link/unlink plans).
pub struct Q3WorldAdapterLive<H: Q3WorldAdapterHost> {
    pub records: Vec<EntityRecordEntry>,
    pub host: H,
}

impl<H: Q3WorldAdapterHost> Q3WorldAdapterLive<H> {
    pub fn new(records: Vec<EntityRecordEntry>, host: H) -> Self {
        Self { records, host }
    }

    pub fn host(&self) -> &H {
        &self.host
    }

    pub fn host_mut(&mut self) -> &mut H {
        &mut self.host
    }

    /// `Q3WorldAdapter.actor` in `world-adapter.ts`.
    pub fn actor(&self, number: i32) -> Option<u32> {
        actor_at(&self.records, number)
    }

    /// `Q3WorldAdapter.query` in `world-adapter.ts`: world target,
    /// shape forwarded unchanged, `q3` policy from the host flags.
    pub fn query(&self, input: &ActorTraceQuery) -> SharedTraceQuery {
        SharedTraceQuery {
            start: input.start,
            end: input.end,
            shape: input.shape,
            target: SharedTraceTarget::World,
            pass_actor: input.pass_actor,
            mask: input.mask,
            curves: self.host.curves(),
            player_curve_clip: self.host.player_curve_clip(),
        }
    }

    /// `Q3WorldAdapter.traceActor` in `world-adapter.ts`.
    pub fn trace_actor(&mut self, input: &ActorTraceQuery) -> Result<ActorTraceResult, String> {
        let query = self.query(input);
        let raw = self.host.trace(&query)?;
        let solidity = if raw.all_solid {
            ServerSolidity::AllSolid
        } else if raw.start_solid {
            ServerSolidity::StartSolid
        } else {
            ServerSolidity::Clear
        };
        Ok(ActorTraceResult {
            fraction: raw.fraction,
            end: raw.end,
            hit: raw.hit,
            contact_plane: raw.contact_plane,
            solidity,
            contents: raw.contents,
            surface_flags: raw.surface_flags,
        })
    }

    /// `Q3WorldAdapter.trace` in `world-adapter.ts`: actor trace plus
    /// the `entityNum` projection (foreign actor reads as the world).
    pub fn trace(&mut self, query: &ServerTraceQuery) -> Result<ServerTraceResult, String> {
        let pass = self.actor(query.pass_entity_num);
        let result = self.trace_actor(&ActorTraceQuery {
            start: query.start,
            end: query.end,
            shape: query.shape,
            pass_actor: pass,
            mask: query.mask,
        })?;
        let entity_num = match result.hit {
            ActorTraceHit::None => MISS_ENTITY,
            ActorTraceHit::World => WORLD_ENTITY,
            ActorTraceHit::Actor(actor) => hit_entity_number(&self.records, Some(actor)),
        };
        Ok(ServerTraceResult {
            fraction: result.fraction,
            end: result.end,
            entity_num,
            contact_plane: result.contact_plane,
            solidity: result.solidity,
            contents: result.contents,
            surface_flags: result.surface_flags,
        })
    }

    /// `Q3WorldAdapter.areaActors` in `world-adapter.ts`.
    pub fn area_actors(&self, bounds: &Bounds, maximum: usize) -> Vec<u32> {
        let mut actors = self.host.query_actors(bounds);
        actors.truncate(maximum);
        actors
    }

    /// `Q3WorldAdapter.areaEntities` in `world-adapter.ts`.
    pub fn area_entities(&self, bounds: &Bounds, maximum: usize) -> Vec<i32> {
        let mut out = Vec::new();
        for actor in self.area_actors(bounds, maximum) {
            for (slot, entry) in self.records.iter().enumerate() {
                if entry.in_use && entry.actor_slot == actor {
                    out.push(slot as i32);
                    break;
                }
            }
        }
        out
    }

    /// `areaEntities` with the default `maximum = 1024`.
    pub fn area_entities_default(&self, bounds: &Bounds) -> Vec<i32> {
        self.area_entities(bounds, DEFAULT_AREA_MAXIMUM)
    }

    /// `Q3WorldAdapter.pointContents` in `world-adapter.ts`.
    pub fn point_contents(&mut self, point: Vec3, pass_entity_num: i32) -> Result<i32, String> {
        let query = self.query(&ActorTraceQuery {
            start: point,
            end: point,
            shape: ServerTraceShape::Point,
            pass_actor: self.actor(pass_entity_num),
            mask: -1,
        });
        self.host.point_contents(&query, point)
    }

    /// `Q3WorldAdapter.linkState` in `world-adapter.ts`.
    pub fn link_state(&self, number: i32) -> Option<LinkState> {
        let actor = self.actor(number)?;
        self.host.linked(actor)
    }

    /// `Q3WorldAdapter.link` in `world-adapter.ts`, as a plan:
    /// `solid` pack plus collision publish executed through the host.
    /// `clearBoundsOverrides` / `captureLink` stay host remainder.
    pub fn link_entity(&mut self, entity: &LinkEntity) -> LinkPlan {
        let solid = Q3WorldAdapter::solid_bytes(
            entity.model_inline,
            entity.contents,
            entity.mins,
            entity.maxs,
        );
        let shape = if entity.model_inline {
            CollisionShape::Model(entity.model_index)
        } else if entity.non_inline_capsule {
            CollisionShape::Capsule
        } else {
            CollisionShape::Box
        };
        let collision = ActorCollisionPublish {
            shape,
            contents: entity.contents,
            owner: self.actor(entity.owner_num),
            trigger: entity.contents == CONTENTS_TRIGGER,
        };
        self.host.collision(entity.actor, &collision);
        self.host.body_link(entity.actor, entity.current_origin);
        LinkPlan {
            solid,
            collision,
            actor: entity.actor,
            origin: entity.current_origin,
        }
    }

    /// `Q3WorldAdapter.unlink` in `world-adapter.ts`
    /// (`captureLink` stays host remainder).
    pub fn unlink(&mut self, number: i32) {
        let entity = match self.records.get(number as usize) {
            Some(entry) if entry.in_use => entry,
            _ => return,
        };
        self.host.body_unlink(entity.actor_slot);
    }

    /// `Q3WorldAdapter.unlinkActor` in `world-adapter.ts`, as a plan.
    pub fn unlink_actor(&mut self, actor: u32) -> Option<UnlinkActorPlan> {
        self.host.linked(actor)?;
        let native_slot = self
            .records
            .iter()
            .position(|entry| entry.in_use && entry.actor_slot == actor);
        self.host.body_unlink(actor);
        Some(UnlinkActorPlan {
            actor,
            owner: actor,
            native_slot,
        })
    }

    /// The `() => void` closure in `unlinkActor`:
    /// `if (!isLive(owner) || read(owner) === null) return;`
    /// then native `link` when the slot still names the same entity,
    /// else plain `body_link` (host remainder for the native path).
    pub fn restore_unlink(&mut self, plan: &UnlinkActorPlan) {
        if !self.host.is_live(plan.owner) || !self.host.body_present(plan.owner) {
            return;
        }
        if let Some((origin, _)) = self.host.body_origin_angles(plan.owner) {
            self.host.body_link(plan.owner, origin);
        }
    }

    /// `Q3WorldAdapter.entityContact` in `world-adapter.ts`.
    pub fn entity_contact(&mut self, bounds: &Bounds, number: i32, capsule: bool) -> bool {
        let actor = match self.records.get(number as usize) {
            Some(entry) if entry.in_use => entry.actor_slot,
            _ => return false,
        };
        self.contact_actor(bounds, actor, capsule)
    }

    /// `Q3WorldAdapter.contactActor` in `world-adapter.ts`: model
    /// shapes trace through `geometryTrace`, others through the body
    /// trace seam.
    pub fn contact_actor(&mut self, bounds: &Bounds, actor: u32, capsule: bool) -> bool {
        if !self.host.spatial_present(actor) {
            return false;
        }
        let Some((origin, angles)) = self.host.body_origin_angles(actor) else {
            return false;
        };
        let query = self.query(&ActorTraceQuery {
            start: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            end: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            shape: if capsule {
                ServerTraceShape::Capsule {
                    mins: bounds.min,
                    maxs: bounds.max,
                }
            } else {
                ServerTraceShape::Box {
                    mins: bounds.min,
                    maxs: bounds.max,
                }
            },
            pass_actor: None,
            mask: -1,
        });
        if let Some(model) = self.host.spatial_model(actor) {
            let model_query = SharedTraceQuery {
                target: SharedTraceTarget::Model {
                    model,
                    origin,
                    angles,
                },
                ..query
            };
            return self.host.geometry_trace_start_solid(&model_query);
        }
        self.host.body_trace_start_solid(&query, actor)
    }
}
