// NEEDS-LIB-REGISTRATION: pub mod q3_server_world; in crates/quake-world/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 server world over `quake-world`. Port of
//! `src/content/q3/base/world.ts` (`ServerWorld`, `LinkState`) and the
//! `Q3WorldAdapter` trace/link methods in
//! `src/content/q3/base/world-adapter.ts`.
//!
//! The live binding wires the host closures to `SharedSceneQueries` +
//! `BodyTable` via the session `IdentityOwner`; this module is the
//! pure kernel (record table + geometry/host seams) kept dependency-
//! light so it compiles without a world->content edge.

use quake_contracts::math::{Bounds, Vec3};

/// `TraceShape` in `world.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Q3TraceShape {
    Point,
    Box { mins: Vec3, maxs: Vec3 },
    Capsule { mins: Vec3, maxs: Vec3 },
}

/// `ServerTraceQuery` in `world.ts`.
#[derive(Clone, Copy, Debug)]
pub struct Q3ServerTraceQuery {
    pub start: Vec3,
    pub end: Vec3,
    pub shape: Q3TraceShape,
    pub pass_entity_num: i32,
    pub mask: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q3Solidity {
    Clear,
    StartSolid,
    AllSolid,
}

/// `ServerTraceResult` in `world.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q3ServerTraceResult {
    pub fraction: f32,
    pub end: Vec3,
    pub entity_num: i32,
    pub solidity: Q3Solidity,
    pub contents: i32,
    pub surface_flags: i32,
}

/// `LinkState` in `world.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3LinkState {
    pub absbounds: Bounds,
    pub linked: bool,
    pub link_count: u32,
}

pub const Q3_WORLD_ENTITY: i32 = 1022;
pub const Q3_MISS_ENTITY: i32 = 1023;

/// Record entry (`EntityRecordEntry` mirror, kept local to avoid a
/// world->content dependency: `quake-world` does not depend on
/// `quake-content`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Q3RecordEntry {
    pub in_use: bool,
    pub actor_slot: u32,
}

/// `Q3WorldAdapter.actor` in `world-adapter.ts`.
pub fn actor_at(records: &[Q3RecordEntry], number: i32) -> Option<u32> {
    if number == Q3_WORLD_ENTITY || number == Q3_MISS_ENTITY || number < 0 {
        return None;
    }
    let entity = records.get(number as usize)?;
    if entity.in_use {
        Some(entity.actor_slot)
    } else {
        None
    }
}

/// Trace hit projection (`world-adapter.ts` `trace`).
pub fn hit_entity_number(records: &[Q3RecordEntry], actor_slot: Option<u32>) -> i32 {
    match actor_slot {
        None => Q3_MISS_ENTITY,
        Some(actor) => records
            .iter()
            .position(|entry| entry.in_use && entry.actor_slot == actor)
            .map(|slot| slot as i32)
            .unwrap_or(Q3_WORLD_ENTITY),
    }
}

/// `solid` byte pack in `Q3WorldAdapter.link`.
pub fn solid_bytes(model_inline: bool, contents: i32, mins: Vec3, maxs: Vec3) -> i32 {
    if model_inline {
        return 0x00ff_ffff;
    }
    if (contents & (1 | 0x0200_0000)) == 0 {
        return 0;
    }
    let byte = |v: f32| -> i32 { ((v as i32).clamp(1, 255)) & 0xff };
    (byte(maxs.z + 32.0) << 16) | (byte(-mins.z) << 8) | byte(maxs.x)
}

/// `ServerWorld` over the record table + shared scene host.
///
/// Host closures stand in for `SharedSceneQueries` (trace/contents/
/// area/contact) and `BodyTable::linked` (link state). The session
/// host binds them to the live world; `trace`/`link_state`/
/// `area_entities`/`point_contents` below mirror `Q3WorldAdapter`.
pub struct Q3ServerWorld {
    pub records: Vec<Q3RecordEntry>,
    pub trace_fn: Box<
        dyn Fn(&Q3ServerTraceQuery, Option<u32>) -> (f32, Vec3, Option<u32>, bool, bool, i32, i32),
    >,
    pub point_contents_fn: Box<dyn Fn(Vec3, Option<u32>) -> i32>,
    pub query_actors_fn: Box<dyn Fn(&Bounds, usize) -> Vec<u32>>,
    pub linked_fn: Box<dyn Fn(Option<u32>) -> Option<Q3LinkState>>,
    pub contact_fn: Box<dyn Fn(&Bounds, Option<u32>, bool) -> bool>,
}

impl Q3ServerWorld {
    /// `link_state` in `world-adapter.ts`.
    pub fn link_state(&self, number: i32) -> Option<Q3LinkState> {
        let actor = actor_at(&self.records, number);
        (self.linked_fn)(actor)
    }

    /// `trace` in `world-adapter.ts`.
    pub fn trace(&self, query: &Q3ServerTraceQuery) -> Q3ServerTraceResult {
        let pass = actor_at(&self.records, query.pass_entity_num);
        let (fraction, end, hit_actor, start_solid, all_solid, contents, surface_flags) =
            (self.trace_fn)(query, pass);
        let entity_num = hit_entity_number(&self.records, hit_actor);
        let solidity = if all_solid {
            Q3Solidity::AllSolid
        } else if start_solid {
            Q3Solidity::StartSolid
        } else {
            Q3Solidity::Clear
        };
        Q3ServerTraceResult {
            fraction,
            end,
            entity_num,
            solidity,
            contents,
            surface_flags,
        }
    }

    /// `areaEntities` in `world-adapter.ts`.
    pub fn area_entities(&self, bounds: &Bounds, maximum: usize) -> Vec<i32> {
        let actors = (self.query_actors_fn)(bounds, maximum);
        let mut out = Vec::new();
        for actor in actors {
            for (slot, entry) in self.records.iter().enumerate() {
                if entry.in_use && entry.actor_slot == actor {
                    out.push(slot as i32);
                    break;
                }
            }
        }
        out
    }

    /// `pointContents` in `world-adapter.ts`.
    pub fn point_contents(&self, point: Vec3, pass_entity_num: i32) -> i32 {
        let pass = actor_at(&self.records, pass_entity_num);
        (self.point_contents_fn)(point, pass)
    }

    /// `entityContact` in `world-adapter.ts`.
    pub fn entity_contact(&self, bounds: &Bounds, number: i32, capsule: bool) -> bool {
        let entity = self.records.get(number as usize);
        match entity {
            Some(entry) if entry.in_use => {
                (self.contact_fn)(bounds, Some(entry.actor_slot), capsule)
            }
            _ => false,
        }
    }

    /// `link` solid-pack helper (the `entity.s.solid` computation in
    /// `Q3WorldAdapter.link`); the host performs the body publish.
    pub fn link_solid(
        &self,
        slot: usize,
        model_inline: bool,
        contents: i32,
        mins: Vec3,
        maxs: Vec3,
    ) -> Option<i32> {
        let _ = slot;
        Some(solid_bytes(model_inline, contents, mins, maxs))
    }
}

/// Kernel: `link_state` from an absolute-bounds + count triple (the
/// `host.bodies.linked` projection in `world-adapter.ts`).
pub fn link_state_from_linked(absbounds: Bounds, link_count: u32) -> Q3LinkState {
    Q3LinkState {
        absbounds,
        linked: true,
        link_count,
    }
}
