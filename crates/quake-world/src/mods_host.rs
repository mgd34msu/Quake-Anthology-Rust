// SPDX-License-Identifier: GPL-2.0-or-later
//! Session mod host services.
//! NEEDS-LIB-REGISTRATION: crates/quake-world/src/lib.rs += pub mod mods_host;
//!
//! Port of the host half of `src/world/session/mods.ts`
//! (`ModHostServices`, `ModInitialization`, and the
//! `services.engine.scene` surface). `session_mods.rs` owns
//! the registration owner (`SessionMods`, `ModRuntime`,
//! `PreparedMod`, `ModInitialization`); this module owns the
//! world-side services those traits are initialized against:
//! the actor registry, body table, combat registry, inventory
//! table, seed, and source clock, plus a scene-queries
//! forwarder for `ModHostServices.engine.scene`.
//!
//! Adapters call [`ModHostInitialization::to_mod_initialization`]
//! to obtain the `ModInitialization` the `PreparedMod` trait
//! expects; the engine scene is served through
//! [`ModSceneHost`].

use crate::authority::PolicyRegistry;
use crate::body::BodyTable;
use crate::clocks::SourceClock;
use crate::gameplay::SharedInventoryTable;
use crate::registry::SessionActorRegistry;
use crate::resources::ResourceScope;
use crate::session_mods::ModInitialization;
use quake_contracts::identity::ProviderId;
use quake_contracts::scene_trace::{
    LeafQueryResult, PointContentsQuery, PointContentsResult, SceneQueries, TraceQuery, TraceResult,
};
use quake_contracts::time::SourceTime;

/// `ModHostServices` in `mods.ts`: the shared registrations a
/// mod initializes against. Borrowed services stay owned by
/// the world; the seed and clock time are values. The bundle is
/// `Copy` so the session owner can hand it to each prepared mod.
#[derive(Clone, Copy)]
pub struct ModHostServices<'a> {
    /// `ModHostServices.seed`.
    pub seed: u64,
    /// `ModHostServices.actors`.
    pub actors: &'a SessionActorRegistry,
    /// `ModHostServices.bodies`.
    pub bodies: &'a BodyTable,
    /// `ModHostServices.combat`.
    pub combat: &'a PolicyRegistry,
    /// `ModHostServices.inventory`.
    pub inventory: &'a SharedInventoryTable,
    /// Clock backing `ModHostServices.time()`.
    pub clock: &'a SourceClock,
}

impl<'a> ModHostServices<'a> {
    pub fn new(
        seed: u64,
        actors: &'a SessionActorRegistry,
        bodies: &'a BodyTable,
        combat: &'a PolicyRegistry,
        inventory: &'a SharedInventoryTable,
        clock: &'a SourceClock,
    ) -> Self {
        ModHostServices {
            seed,
            actors,
            bodies,
            combat,
            inventory,
            clock,
        }
    }

    /// `ModHostServices.seed`.
    pub fn seed(&self) -> u64 {
        self.seed
    }

    /// `ModHostServices.time()`.
    pub fn time(&self) -> SourceTime {
        self.clock.frame().time
    }

    /// Validate the host clock before adapter use.
    pub fn validate(&self) -> Result<(), String> {
        crate::clocks::validate_time(&self.time());
        Ok(())
    }
}

/// `ModInitialization` + host services (`ModHostServices`
/// wiring for `PreparedMod::initialize`).
pub struct ModHostInitialization<'a> {
    /// `ModInitialization.restoring`.
    pub restoring: bool,
    /// `ModInitialization.instance`.
    pub instance: ProviderId,
    /// `ModInitialization.resources` scope.
    pub scope: &'a mut ResourceScope,
    /// Host services for the adapter.
    pub services: &'a ModHostServices<'a>,
}

impl<'a> ModHostInitialization<'a> {
    pub fn new(
        restoring: bool,
        instance: ProviderId,
        scope: &'a mut ResourceScope,
        services: &'a ModHostServices<'a>,
    ) -> Self {
        ModHostInitialization {
            restoring,
            instance,
            scope,
            services,
        }
    }

    /// Bridge to the `PreparedMod` initialization struct.
    pub fn to_mod_initialization(&mut self) -> ModInitialization<'_> {
        ModInitialization {
            restoring: self.restoring,
            instance: self.instance.clone(),
            scope: &mut *self.scope,
            services: Some(*self.services),
        }
    }
}

/// `ModHostServices.engine.scene`: forwards scene queries to
/// the world scene implementation (TS `SharedSceneQueries`).
pub struct ModSceneHost<'a> {
    inner: &'a dyn SceneQueries,
}

impl<'a> ModSceneHost<'a> {
    pub fn new(inner: &'a dyn SceneQueries) -> Self {
        ModSceneHost { inner }
    }

    /// The wrapped scene implementation.
    pub fn inner(&self) -> &dyn SceneQueries {
        self.inner
    }
}

impl SceneQueries for ModSceneHost<'_> {
    fn trace(&self, query: &TraceQuery) -> TraceResult {
        self.inner.trace(query)
    }

    fn point_contents(&self, query: &PointContentsQuery) -> PointContentsResult {
        self.inner.point_contents(query)
    }

    fn box_leaves(&self, bounds: &quake_contracts::math::Bounds, limit: usize) -> LeafQueryResult {
        self.inner.box_leaves(bounds, limit)
    }

    fn areas_connected(&self, first: i32, second: i32) -> bool {
        self.inner.areas_connected(first, second)
    }

    fn cluster_visible(&self, from: i32, to: i32, phs: bool) -> bool {
        self.inner.cluster_visible(from, to, phs)
    }
}
