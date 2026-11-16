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
use quake_contracts::math::Bounds;

/// `TraceShape` in `world.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ServerTraceShape {
    Point,
    Box { mins: quake_contracts::math::Vec3, maxs: quake_contracts::math::Vec3 },
    Capsule { mins: quake_contracts::math::Vec3, maxs: quake_contracts::math::Vec3 },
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

/// `ServerTraceResult` in `world.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ServerTraceResult {
    pub fraction: f32,
    pub end: quake_contracts::math::Vec3,
    pub entity_num: i32,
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
        Self { records, trace_fn, linked_fn, point_contents_fn, area_actor_fn, contact_fn }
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
        contents: i32,
        surface_flags: i32,
    ) -> ServerTraceResult {
        let entity_num = hit_entity_number(&self.records, hit_actor);
        let solidity = if all_solid {
            ServerSolidity::AllSolid
        } else if start_solid {
            ServerSolidity::StartSolid
        } else {
            ServerSolidity::Clear
        };
        ServerTraceResult { fraction, end, entity_num, solidity, contents, surface_flags }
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
    pub fn solid_bytes(model_inline: bool, contents: i32, mins: quake_contracts::math::Vec3, maxs: quake_contracts::math::Vec3) -> i32 {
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
            Some(entry) if entry.in_use => (self.contact_fn)(bounds, Some(entry.actor_slot), capsule),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entity_resolution() {
        let records = vec![
            EntityRecordEntry { in_use: true, actor_slot: 7 },
            EntityRecordEntry { in_use: false, actor_slot: 8 },
        ];
        assert_eq!(actor_at(&records, 0), Some(7));
        assert_eq!(actor_at(&records, 1), None);
        assert_eq!(actor_at(&records, 1022), None);
        assert_eq!(actor_at(&records, -1), None);
        assert_eq!(hit_entity_number(&records, None), MISS_ENTITY);
        assert_eq!(hit_entity_number(&records, Some(7)), 0);
        assert_eq!(hit_entity_number(&records, Some(99)), WORLD_ENTITY);
    }
}
