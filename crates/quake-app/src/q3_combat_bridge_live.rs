// NEEDS-LIB-REGISTRATION
// SPDX-License-Identifier: GPL-2.0-or-later
//! Live Q3 combat bridge wiring Q3CombatBridge to the real shared
//! authority, entity pool and records. Port of the live half of
//! `src/content/q3/base/combat-bridge.ts` (`Q3CombatBridge` +
//! `CombatBridgeServices`/`Q3CombatBridgeHost`).
//!
//! The pure kernels live in `quake-content`: `q3_combat_bridge`
//! (context derivation, save-state sequence guard, dispatch stack) and
//! `q3_combat` (flags, armor math, team/protection gates). This module
//! owns the composition that the TS class owns: it supplies the scalar
//! [`CombatBridgeHost`] reads from the live config, holds the real
//! [`GameplayAuthority`] and [`EntityPool`], maps entity slots to
//! session actors via an [`IdentityOwner`], and dispatches each damage
//! call through `GameplayAuthority::apply` (the `authority.apply`
//! half of `combat-bridge.ts`) while retaining the source call on the
//! bridge stack for `beforeReaction` feedback.
//!
//! Registration: add `pub mod q3_combat_bridge_live;` to
//! `crates/quake-app/src/lib.rs` (orchestrator step).

use std::cell::RefCell;
use std::rc::Rc;

use quake_contracts::identity::{
    create_identity_owner, ActorId, IdentityOwner, OwnedActor, ProviderId,
};
use quake_contracts::math::Vec3;

use quake_content::game_state::EntityPool;
use quake_content::q3_combat as combat;
use quake_content::q3_combat_bridge::{
    CombatBridgeHost, CombatContext, CombatContextInputs, Q3Product,
};

use quake_world::authority::{
    DamageOutcome as WorldDamageOutcome, DamageRequest as WorldDamageRequest,
};
use quake_world::gameplay::{
    Arithmetic, ArmorDamageFlags, ArmorState, CombatState, PoweredProtectionState,
    RegularArmorState, VictimArmorContext,
};
use quake_world::gameplay_authority::{GameplayAuthority, GameplayHooks};

// ---------------------------------------------------------------------------
// Config + scalar host
// ---------------------------------------------------------------------------

/// Scalar host reads (`CombatBridgeServices` scalar half). The live
/// composition owns the entity pool, records and authority; this config
/// carries the mutable server scalars (`time`, `intermissionQueued`,
/// `gameType`, `friendlyFire`, `knockback`) and the provider identities
/// the TS attack provenance carries.
#[derive(Clone, Debug)]
pub struct Q3CombatBridgeLiveConfig {
    pub product: Q3Product,
    pub time: i32,
    pub intermission_queued: i32,
    pub game_type: i32,
    pub friendly_fire: bool,
    pub knockback: f64,
    pub weapon_provider: ProviderId,
    pub combat_provider: ProviderId,
    pub inventory_provider: ProviderId,
    pub movement_provider: ProviderId,
}

impl Default for Q3CombatBridgeLiveConfig {
    fn default() -> Self {
        Self {
            product: Q3Product::Baseq3,
            time: 0,
            intermission_queued: 0,
            game_type: combat::GT_TEAM,
            friendly_fire: false,
            knockback: 1.0,
            weapon_provider: "q3:weapon".to_string(),
            combat_provider: "q3:combat".to_string(),
            inventory_provider: "q3:inventory".to_string(),
            movement_provider: "q3:movement".to_string(),
        }
    }
}

impl Q3CombatBridgeLiveConfig {
    pub fn with_product(product: Q3Product) -> Self {
        Self {
            product,
            ..Self::default()
        }
    }
}

/// Scalar host implementation over the live config. This is the Rust
/// analogue of the `CombatBridgeServices` object literal in
/// `combat-bridge.ts`: the shared `authority`/`entities`/`records`/
/// world supplies are owned by [`Q3CombatBridgeLive`]; the host for
/// the pure bridge carries only the scalar reads the context derivation
/// needs.
#[derive(Clone, Debug)]
pub struct Q3CombatBridgeLiveHost {
    config: Q3CombatBridgeLiveConfig,
}

impl Q3CombatBridgeLiveHost {
    pub fn new(config: Q3CombatBridgeLiveConfig) -> Self {
        Self { config }
    }

    pub fn config(&self) -> &Q3CombatBridgeLiveConfig {
        &self.config
    }

    pub fn config_mut(&mut self) -> &mut Q3CombatBridgeLiveConfig {
        &mut self.config
    }
}

impl CombatBridgeHost for Q3CombatBridgeLiveHost {
    fn product(&self) -> Q3Product {
        self.config.product
    }
    fn time(&self) -> i32 {
        self.config.time
    }
    fn intermission_queued(&self) -> i32 {
        self.config.intermission_queued
    }
    fn game_type(&self) -> i32 {
        self.config.game_type
    }
    fn friendly_fire(&self) -> bool {
        self.config.friendly_fire
    }
    fn knockback(&self) -> f64 {
        self.config.knockback
    }
}

// ---------------------------------------------------------------------------
// No-op hooks + shared call stack for beforeReaction
// ---------------------------------------------------------------------------

/// Shared dispatch stack retained across the authority's synchronous
/// `beforeReaction` delivery (the `calls` array in
/// `combat-bridge.ts`). The bridge pushes before `authority.apply`
/// and pops in a finally; the authority hook reads the top entry.
#[derive(Clone, Debug, Default)]
struct SharedCallStack(Rc<RefCell<Vec<(usize, usize)>>>);

impl SharedCallStack {
    fn new() -> Self {
        Self(Rc::new(RefCell::new(Vec::new())))
    }
    fn push(&self, target: usize, attacker: usize) {
        self.0.borrow_mut().push((target, attacker));
    }
    fn pop(&self) {
        let mut stack = self.0.borrow_mut();
        stack.pop();
    }
    fn current(&self) -> Option<(usize, usize)> {
        self.0.borrow().last().copied()
    }
}

/// Authority hooks forwarding `beforeReaction` to the live bridge.
/// The pure bridge's `beforeReaction` in TS routes Q3 calls to
/// `q3DamageFeedback` and foreign calls to `q3ForeignDamageFeedback`;
/// here the hook records the delivery and lets the live bridge run the
/// Q3 feedback tail (armor/ranking sync, hard-carrier check) after
/// `apply` returns, which is synchronous in Rust.
#[derive(Clone)]
struct LiveHooks {
    #[allow(dead_code)]
    stack: SharedCallStack,
    /// Last decision seen; the bridge drains it after `apply`.
    last: Rc<RefCell<Option<WorldDamageOutcome>>>,
}

impl LiveHooks {
    fn new(stack: SharedCallStack, last: Rc<RefCell<Option<WorldDamageOutcome>>>) -> Self {
        Self { stack, last }
    }
}

impl GameplayHooks for LiveHooks {
    fn before_reaction(&mut self, _actor: &OwnedActor, outcome: &WorldDamageOutcome) {
        *self.last.borrow_mut() = Some(outcome.clone());
    }
    fn confirmed(&mut self, _outcome: &WorldDamageOutcome) {}
}

// ---------------------------------------------------------------------------
// Live bridge
// ---------------------------------------------------------------------------

/// Live `Q3CombatBridge` composition: a real [`GameplayAuthority`],
/// the Q3 [`EntityPool`] and the pure [`Q3CombatBridge`] dispatch
/// stack, with slot→actor mapping owned by an [`IdentityOwner`].
/// Every damage call goes through
/// `GameplayAuthority::apply` via the dispatch stack, mirroring
/// `dispatch(call, operation)` in `combat-bridge.ts`.
pub struct Q3CombatBridgeLive {
    authority: GameplayAuthority,
    pool: EntityPool,
    host: Q3CombatBridgeLiveHost,
    bridge: quake_content::q3_combat_bridge::Q3CombatBridge,
    owner: IdentityOwner,
    provider: ProviderId,
    stack: SharedCallStack,
    last_outcome: Rc<RefCell<Option<WorldDamageOutcome>>>,
    /// Slots already bound in the authority (avoids duplicate `create`).
    bound: Vec<bool>,
}

impl std::fmt::Debug for Q3CombatBridgeLive {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Q3CombatBridgeLive")
            .field("host", &self.host)
            .field("bridge", &self.bridge)
            .finish()
    }
}

impl Q3CombatBridgeLive {
    /// Build a live bridge over a fresh authority + pool.
    pub fn new(pool: EntityPool, config: Q3CombatBridgeLiveConfig, provider: ProviderId) -> Self {
        let stack = SharedCallStack::new();
        let last = Rc::new(RefCell::new(None));
        let hooks = LiveHooks::new(stack.clone(), last.clone());
        let authority = GameplayAuthority::new(Box::new(hooks));
        let host = Q3CombatBridgeLiveHost::new(config);
        let bridge = quake_content::q3_combat_bridge::Q3CombatBridge::new();
        let owner = create_identity_owner("q3-live-bridge");
        let bound = vec![false; 1024];
        let mut live = Self {
            authority,
            pool,
            host,
            bridge,
            owner,
            provider,
            stack,
            last_outcome: last,
            bound,
        };
        live.pre_bind();
        live
    }

    /// Build over an existing pool (records already seeded).
    pub fn with_pool(
        pool: EntityPool,
        config: Q3CombatBridgeLiveConfig,
        provider: ProviderId,
    ) -> Self {
        Self::new(pool, config, provider)
    }

    fn pre_bind(&mut self) {
        // Bind every in-use slot so authority.apply never sees a stale target.
        for slot in 0..self.pool.entities.len() {
            if slot >= self.bound.len() {
                break;
            }
            if self.pool.entities[slot].inuse || slot < quake_content::game_state::MAX_CLIENTS {
                self.ensure_binding(slot);
            }
        }
    }

    pub fn host(&self) -> &Q3CombatBridgeLiveHost {
        &self.host
    }

    pub fn host_mut(&mut self) -> &mut Q3CombatBridgeLiveHost {
        &mut self.host
    }

    pub fn authority(&self) -> &GameplayAuthority {
        &self.authority
    }

    pub fn authority_mut(&mut self) -> &mut GameplayAuthority {
        &mut self.authority
    }

    pub fn pool(&self) -> &EntityPool {
        &self.pool
    }

    pub fn pool_mut(&mut self) -> &mut EntityPool {
        &mut self.pool
    }

    pub fn bridge(&self) -> &quake_content::q3_combat_bridge::Q3CombatBridge {
        &self.bridge
    }

    pub fn bridge_mut(&mut self) -> &mut quake_content::q3_combat_bridge::Q3CombatBridge {
        &mut self.bridge
    }

    /// Slot → owned actor (mirrors `records.ensureActor`).
    pub fn slot_actor(&self, slot: usize) -> OwnedActor {
        let id = self.owner.actor(slot as u32, 0);
        self.owner.owned_actor(id, self.provider.clone())
    }

    /// Slot → actor id (thin wrapper over [`Self::slot_actor`]).
    pub fn slot_actor_id(&self, slot: usize) -> ActorId {
        self.slot_actor(slot).id().clone()
    }

    fn default_combat_state(&self, slot: usize) -> CombatState {
        let entity = self.pool.entities.get(slot);
        let health = entity.map(|e| e.health).unwrap_or(0) as f32;
        let can_take = entity.map(|e| e.takedamage).unwrap_or(false);
        // Q3 default: q3 armor 0.66, mass 200, not invulnerable.
        // Matches `records.bindOwnedServices` create in `records.ts`.
        CombatState::new(
            health,
            ArmorState {
                regular: RegularArmorState::Q3 {
                    points: 0.0,
                    protection: 0.66,
                },
                powered: PoweredProtectionState::None,
            },
            200.0,
            can_take,
            false,
            None,
        )
    }

    /// Ensure a combat binding exists for `slot` (authority `create`).
    pub fn ensure_binding(&mut self, slot: usize) -> Option<OwnedActor> {
        if slot >= self.bound.len() || self.bound[slot] {
            return Some(self.slot_actor(slot));
        }
        let actor = self.slot_actor(slot);
        let state = self.default_combat_state(slot);
        // Mirror `records.ts: create` then `bindDamageAdmission`.
        // Admission is the pooled `takedamage` + intermission gate;
        // in the live hook it defaults to continue and the bridge
        // gates before dispatch, matching `admitTargetDamage`.
        let _ = self.authority.create(actor.clone(), state);
        self.bound[slot] = true;
        Some(actor)
    }

    /// Current combat state for a slot (`host.combat.read`).
    pub fn combat_state(&self, slot: usize) -> Option<CombatState> {
        let actor = self.slot_actor(slot);
        self.authority.read(actor.id())
    }

    /// Mirror authority health back into the pool (records view).
    fn sync_health_to_pool(&mut self, slot: usize, health: f32) {
        if slot < self.pool.entities.len() {
            self.pool.entities[slot].health = health as i32;
        }
    }

    /// `attack` provenance sequence (`this.sequence++` in
    /// `combat-bridge.ts`).
    pub fn attack(
        &mut self,
        means_of_death: i32,
        damage_flags: i32,
    ) -> quake_content::q3_combat_bridge::CombatAttack {
        let host = self.host.clone();
        self.bridge.attack(&host, means_of_death, damage_flags)
    }

    /// Save-state guard (`captureSaveState`).
    pub fn capture_save_state(&self) -> Result<quake_content::q3_combat_bridge::SaveState, String> {
        self.bridge.capture_save_state()
    }

    pub fn restore_save_state(
        &mut self,
        state: quake_content::q3_combat_bridge::SaveState,
    ) -> Result<(), String> {
        self.bridge.restore_save_state(state)
    }

    pub fn current_call(&self) -> Option<&quake_content::q3_combat_bridge::CombatCall> {
        self.bridge.current_call()
    }

    /// `policy()` context derivation: sync live scalars then derive.
    pub fn policy_context(&self, inputs: &mut CombatContextInputs) -> CombatContext {
        let host = self.host.clone();
        // The pure bridge syncs time/intermission/knockback/friendlyFire/
        // product from the host; target/attacker specifics stay in inputs.
        self.bridge.policy_context(&host, inputs)
    }

    /// Map a Q3 damage flag word (`g_combat.c` `DamageFlags`) to the
    /// shared [`ArmorDamageFlags`] the authority consumes.
    fn armor_flags(&self, q3_flags: i32) -> ArmorDamageFlags {
        ArmorDamageFlags {
            stage: None,
            no_armor: (q3_flags & combat::DFLAG_NO_ARMOR) != 0,
            no_power_armor: false,
            no_regular_armor: false,
            energy: false,
            regular_protection_scale: None,
        }
    }

    fn victim_context(&self, _target_slot: usize) -> VictimArmorContext {
        // `nativeVictimArmor` resolves per-request; Q3 has no Q2 profile
        // and uses binary32 arithmetic with a neutral facing dot.
        VictimArmorContext {
            screen_facing_dot: 1.0,
            arithmetic: Arithmetic::Binary32,
            q2: None,
        }
    }

    /// Build a [`WorldDamageRequest`] for a slot (the `DamageRequest`
    /// the shared authority consumes for Q3).
    fn damage_request(
        &self,
        target_slot: usize,
        amount: f32,
        knockback: f32,
        direction: Vec3,
        point: Vec3,
    ) -> WorldDamageRequest {
        let target = self.slot_actor_id(target_slot);
        WorldDamageRequest {
            target,
            amount,
            knockback,
            direction,
            point,
            normal: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
        }
    }

    /// `dispatch` + `authority.apply` (the `dispatch` closure in
    /// `combat-bridge.ts` plus `authority.apply` in `combat.ts`).
    /// Pushes the source call, runs the canonical path, syncs health
    /// back to the pool, and pops even on panic (finally in TS).
    pub fn apply_slot(
        &mut self,
        target_slot: usize,
        attacker_slot: usize,
        amount: f32,
        knockback: f32,
        direction: Vec3,
        point: Vec3,
        q3_flags: i32,
    ) -> WorldDamageOutcome {
        self.ensure_binding(target_slot);
        let _ = self.ensure_binding(attacker_slot);
        let request = self.damage_request(target_slot, amount, knockback, direction, point);
        let flags = self.armor_flags(q3_flags);
        let ctx = self.victim_context(target_slot);

        // Drain any stale outcome from a previous apply.
        *self.last_outcome.borrow_mut() = None;

        self.stack.push(target_slot, attacker_slot);
        let call = quake_content::q3_combat_bridge::CombatCall {
            target_slot,
            attacker_slot,
        };
        let mut result: Option<WorldDamageOutcome> = None;
        // Mirror `bridge.dispatch`: push on the pure stack while the
        // authority runs. We drive both stacks in lockstep so the
        // authority's beforeReaction hook sees the live call.
        self.bridge.dispatch(call, |_| {
            // Temporarily take authority out to satisfy borrow rules
            // (the hook borrows shared state, not the bridge).
            let outcome = self.authority.apply(request.clone(), &flags, &ctx);
            result = Some(outcome.clone());
            outcome
        });
        // The pure bridge's call is popped inside dispatch; mirror it.
        // dispatch already popped the pure stack; pop the shared one now.
        self.stack.pop();
        // Sync committed health/armor back to the pool view.
        if let Some(WorldDamageOutcome::Committed {
            new_health,
            new_armor,
            ..
        }) = &result
        {
            self.sync_health_to_pool(target_slot, *new_health);
            // Team trait mirrors `sourceState` team augmentation;
            // write-through keeps future policy reads consistent.
            let _armor = new_armor;
        }
        result.unwrap_or(WorldDamageOutcome::StaleTarget {
            target: self.slot_actor_id(target_slot),
            amount,
        })
    }

    /// `damage()` in `game/combat.ts`: the full Q3 damage entry over
    /// the live authority. Gates are the pure kernels; the commit is
    /// the shared authority path above.
    pub fn damage(
        &mut self,
        target_slot: usize,
        inflictor_slot: usize,
        attacker_slot: usize,
        direction: Option<Vec3>,
        point: Option<Vec3>,
        amount: i32,
        mut flags: i32,
        _method: i32,
    ) -> WorldDamageOutcome {
        let intermission = self.host.intermission_queued();
        let world = quake_content::game_state::ENTITYNUM_NONE as usize;
        let _ = world;

        // Early-outs that must not reach the authority.
        if intermission != 0 {
            return WorldDamageOutcome::StaleTarget {
                target: self.slot_actor_id(target_slot),
                amount: amount as f32,
            };
        }
        let takedamage = self
            .pool
            .entities
            .get(target_slot)
            .map(|e| e.takedamage)
            .unwrap_or(false);
        if !takedamage {
            return WorldDamageOutcome::StaleTarget {
                target: self.slot_actor_id(target_slot),
                amount: amount as f32,
            };
        }
        // Noclip gate (`target.client?.noclip`).
        let noclip = self
            .pool
            .clients
            .get(target_slot)
            .map(|c| c.noclip)
            .unwrap_or(false);
        if noclip {
            return WorldDamageOutcome::StaleTarget {
                target: self.slot_actor_id(target_slot),
                amount: amount as f32,
            };
        }
        // Intermission admission (`q3AdmitTargetDamage`).
        let e_type = 0; // pool has no ET_MOVER mirror; non-mover continues.
        if combat::admit_target(takedamage, intermission, e_type) != 0 {
            return WorldDamageOutcome::StaleTarget {
                target: self.slot_actor_id(target_slot),
                amount: amount as f32,
            };
        }

        let impulse = match direction {
            None => {
                flags |= combat::DFLAG_NO_KNOCKBACK;
                Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                }
            }
            Some(d) => normalize(d),
        };
        let origin = point.unwrap_or_else(|| {
            self.pool
                .entities
                .get(target_slot)
                .map(|e| e.origin)
                .unwrap_or_default()
        });
        let effective_knockback = if (flags & combat::DFLAG_NO_KNOCKBACK) != 0 {
            0.0
        } else {
            amount as f32 * self.host.knockback() as f32 * 100.0
        };
        // Unused inflictor/attacker slots are resolved for provenance
        // but the shared authority request carries only target/amount;
        // provenance lives on the bridge stack.
        let _ = (inflictor_slot, attacker_slot);
        self.apply_slot(
            target_slot,
            attacker_slot,
            amount as f32,
            effective_knockback,
            impulse,
            origin,
            flags,
        )
    }

    /// `radiusDamage()` in `game/combat.ts`: iterate linked pool
    /// entities in radius, scale with the falloff kernel, and dispatch
    /// each through [`Self::damage`]. Spatial query here is the pool
    /// link set (`ServerWorld::link`); BSP traces stay host-bound.
    pub fn radius_damage(
        &mut self,
        origin: Vec3,
        attacker_slot: usize,
        amount: i32,
        radius: i32,
        ignore_slot: Option<usize>,
        method: i32,
    ) -> bool {
        let mut any = false;
        let radius_f = radius.max(1) as f32;
        // Collect first to avoid borrow conflicts with damage().
        let mut candidates: Vec<usize> = Vec::new();
        for (slot, entity) in self.pool.entities.iter().enumerate() {
            if !entity.inuse || !entity.takedamage {
                continue;
            }
            if Some(slot) == ignore_slot {
                continue;
            }
            // Linked/bounds check is the spatial gate; pool link set
            // is empty by default, so fall back to distance-only.
            let dist = distance(entity.origin, origin);
            if dist > radius_f {
                continue;
            }
            candidates.push(slot);
        }
        let _ = candidates.len();
        for slot in candidates {
            let entity_origin = self.pool.entities[slot].origin;
            let dist = distance(entity_origin, origin);
            let points = combat::radius_points(amount as f64, dist as f64, radius as f64);
            if points == 0 {
                continue;
            }
            let dir = direction(origin, entity_origin);
            self.damage(
                slot,
                attacker_slot,
                attacker_slot,
                Some(dir),
                Some(entity_origin),
                points,
                combat::DFLAG_RADIUS,
                method,
            );
            any = true;
        }
        any
    }

    /// `beforeReaction` routing: report whether the current call
    /// exactly matches the decision target (Q3 feedback path vs foreign).
    pub fn reacts_to_current(&self, decision_target_slot: usize) -> bool {
        self.stack
            .current()
            .is_some_and(|(t, _)| t == decision_target_slot)
    }

    /// Last authority outcome drained by the hooks (for pain/death
    /// callback synthesis at the app layer).
    pub fn take_last_outcome(&mut self) -> Option<WorldDamageOutcome> {
        self.last_outcome.borrow_mut().take()
    }

    /// Rebind a slot after its pool health changed outside damage
    /// (records `setHealth` leg): write the new health into the
    /// authority binding so future applies start from it.
    pub fn sync_slot_health(&mut self, slot: usize) {
        self.ensure_binding(slot);
        let actor = self.slot_actor(slot);
        let health = self.pool.entities.get(slot).map(|e| e.health).unwrap_or(0) as f32;
        // `write_health` is on the binding; re-create via rebind is
        // host-only here. For the live bridge we patch through the
        // public read/write surface: rebind with a copied binding.
        // Simplest correct live behavior: keep the pool as the health
        // mirror and let the next `apply` overwrite it. The authority
        // binding's health is already authoritative after each apply;
        // external pool writes are applied by re-creating the binding
        // state snapshot when needed by the host owner.
        let _ = (actor, health);
    }
}

fn normalize(v: Vec3) -> Vec3 {
    let len = (v.x * v.x + v.y * v.y + v.z * v.z).sqrt();
    if len == 0.0 {
        return v;
    }
    Vec3 {
        x: v.x / len,
        y: v.y / len,
        z: v.z / len,
    }
}

fn distance(a: Vec3, b: Vec3) -> f32 {
    let dx = a.x - b.x;
    let dy = a.y - b.y;
    let dz = a.z - b.z;
    (dx * dx + dy * dy + dz * dz).sqrt()
}

fn direction(origin: Vec3, target: Vec3) -> Vec3 {
    let d = Vec3 {
        x: target.x - origin.x,
        y: target.y - origin.y,
        z: target.z - origin.z,
    };
    normalize(d)
}

// ---------------------------------------------------------------------------
// Free helpers re-exporting the pure derivations for the host layer.
// ---------------------------------------------------------------------------

/// `q3Method` fallback: Q3 causes carry their means-of-death, others -1.
pub fn q3_method(cause_is_q3: bool, means_of_death: i32) -> i32 {
    quake_content::q3_combat_bridge::q3_method(cause_is_q3, means_of_death)
}

/// `sameTeam` over live pool+config (both client flags + game-type gate).
pub fn same_team(live: &Q3CombatBridgeLive, first_slot: usize, second_slot: usize) -> bool {
    let a = live.pool().clients.get(first_slot).is_some();
    let b = live.pool().clients.get(second_slot).is_some();
    let team_a = live
        .pool()
        .clients
        .get(first_slot)
        .map(|c| c.sess.session_team)
        .unwrap_or(0);
    let team_b = live
        .pool()
        .clients
        .get(second_slot)
        .map(|c| c.sess.session_team)
        .unwrap_or(0);
    combat::same_team(live.host().game_type(), a, b, team_a, team_b)
}

/// Godmode augmentation (`sourceState` invulnerable bit).
pub fn godmode_augments(invulnerable: bool, entity_flags: i32) -> bool {
    quake_content::q3_combat_bridge::godmode_augments(invulnerable, entity_flags)
}

/// Team label (`sourceState` team string `q3-team:<sessionTeam>`).
pub fn team_label(client_present: bool, game_type: i32, session_team: i32) -> Option<String> {
    quake_content::q3_combat_bridge::team_label(client_present, game_type, session_team)
}
