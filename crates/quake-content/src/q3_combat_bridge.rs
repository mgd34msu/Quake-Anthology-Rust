// SPDX-License-Identifier: GPL-2.0-or-later
//! NEEDS-LIB-REGISTRATION: add `pub mod q3_combat_bridge;` to lib.rs (orchestrator step).
//! Q3 combat bridge: pure core of
//! `src/content/q3/base/combat-bridge.ts` (`Q3CombatBridge`).
//!
//! The TS class is a host wiring layer: it adapts the Q3 entity pool,
//! records, world spatials, and the shared `GameplayAuthority` into a
//! `CombatContext` and registers a `CombatPolicy`. The pure decisions
//! in that wiring are the combat-context derivation (which cause is a
//! Q3 means-of-death, when proximity-mine protection or invulnerability
//! applies, whether a guard powerup suppresses damage scaling) and the
//! save-state sequence guard. This module ports those decisions; the
//! live authority/records/world wiring sits behind
//! [`CombatBridgeHost`] (see unresolved notes in the task report).

use crate::q3_combat::{MOD_JUICED, MOD_PROXIMITY_MINE};

/// `MOD_FALLING` in `src/content/q3/base/game/combat.ts` (means of death 19).
pub const MOD_FALLING: i32 = 19;

/// `GameType.GT_TEAM` (`src/content/q3/base/shared/definitions.ts`).
pub const GT_TEAM: i32 = 3;

/// `GameFlags.GODMODE` (0x10) in `src/content/q3/base/game/state.ts`.
pub const FLAG_GODMODE: i32 = 0x10;

/// `GameFlags.NO_KNOCKBACK` (0x800) in `src/content/q3/base/game/state.ts`.
pub const FLAG_NO_KNOCKBACK: i32 = 0x800;

/// Q3 product (`CombatBridgeServices` `product`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q3Product {
    Baseq3,
    Missionpack,
}

impl Q3Product {
    /// `product` string in the TS companion literal.
    pub fn as_str(self) -> &'static str {
        match self {
            Q3Product::Baseq3 => "baseq3",
            Q3Product::Missionpack => "missionpack",
        }
    }

    pub fn from_str(value: &str) -> Option<Self> {
        match value {
            "baseq3" => Some(Q3Product::Baseq3),
            "missionpack" => Some(Q3Product::Missionpack),
            _ => None,
        }
    }
}

/// Means-of-death lookup for a damage request cause. `false` (a
/// non-Q3 cause) yields -1, matching the TS fallback
/// (`request.attack.cause.kind === "q3" ? ... : -1` in the
/// `CombatPolicy.context` closure).
pub fn q3_method(cause_is_q3: bool, means_of_death: i32) -> i32 {
    if cause_is_q3 {
        means_of_death
    } else {
        -1
    }
}

/// `method === 19` (`falling`) in the context derivation.
pub fn is_falling(method: i32) -> bool {
    method == MOD_FALLING
}

/// `method === 27` (`juiced`) in the context derivation.
pub fn is_juiced(method: i32) -> bool {
    method == MOD_JUICED
}

/// Proximity-mine protection (`proximityProtected` in the context):
/// missionpack only, proximity method (25), and either the target
/// owns the inflictor or the target shares a team with the parent.
pub fn proximity_protected(
    product: Q3Product,
    method: i32,
    target_is_owner: bool,
    parent_same_team: bool,
) -> bool {
    product == Q3Product::Missionpack
        && method == MOD_PROXIMITY_MINE
        && (target_is_owner || parent_same_team)
}

/// Shared team test (`sameTeam`): both sides have clients, the game
/// type is a team mode, and the session teams match. Delegates to
/// the kernel in [`crate::q3_combat`].
pub fn same_team(
    has_a_client: bool,
    has_b_client: bool,
    game_type: i32,
    team_a: i32,
    team_b: i32,
) -> bool {
    crate::q3_combat::same_team(game_type, has_a_client, has_b_client, team_a, team_b)
}

/// Godmode augmentation (`sourceState`): a native entity with the
/// GODMODE flag makes the combat state invulnerable.
pub fn godmode_augments(invulnerable: bool, entity_flags: i32) -> bool {
    invulnerable || (entity_flags & FLAG_GODMODE) != 0
}

/// Team label (`sourceState`): a client in a team game type is
/// represented as `q3-team:<sessionTeam>`; otherwise the existing
/// state team is kept (returns `None`).
pub fn team_label(client_present: bool, game_type: i32, session_team: i32) -> Option<String> {
    if client_present && game_type >= GT_TEAM {
        Some(format!("q3-team:{session_team}"))
    } else {
        None
    }
}

/// Raw host reads consumed by the combat-context derivation
/// (`policy()` `context` closure). Everything here is a primitive
/// the host must supply; the derivation below is pure.
#[derive(Clone, Debug, PartialEq)]
pub struct CombatContextInputs {
    pub target_is_player: bool,
    pub attacker_is_player: bool,
    pub attacker_max_health: i32,
    pub attacker_guard: bool,
    pub intermission_queued: i32,
    pub target_noclip: bool,
    pub invulnerability_time: i32,
    pub time: i32,
    /// NO_KNOCKBACK flag bit on the native target entity.
    pub target_no_knockback_flag: bool,
    /// Whether a native target record exists at all.
    pub target_present: bool,
    pub knockback_scale: f64,
    pub friendly_fire: bool,
    pub battlesuit: bool,
    /// Means-of-death for Q3 causes, -1 otherwise (see [`q3_method`]).
    pub method: i32,
    /// Proximity-mine target is the inflictor owner (see
    /// [`proximity_protected`]).
    pub proximity_owner_match: bool,
    /// Proximity-mine target shares a team with the parent.
    pub proximity_parent_same_team: bool,
    pub product: Q3Product,
}

/// Derived combat context (`CombatPolicy.context` return value).
#[derive(Clone, Debug, PartialEq)]
pub struct CombatContext {
    pub player: bool,
    pub attacker_player: bool,
    pub attacker_max_health: i32,
    pub attacker_guard: bool,
    pub intermission: bool,
    pub noclip: bool,
    pub missionpack_invulnerability: bool,
    pub no_knockback: bool,
    pub knockback_scale: f64,
    pub friendly_fire: bool,
    pub battlesuit: bool,
    pub falling: bool,
    pub juiced: bool,
    pub proximity_protected: bool,
    pub product: Q3Product,
}

/// Pure core of the `CombatPolicy.context` closure: derive the full
/// context from raw host reads.
pub fn derive_combat_context(inputs: &CombatContextInputs) -> CombatContext {
    CombatContext {
        player: inputs.target_is_player,
        attacker_player: inputs.attacker_is_player,
        attacker_max_health: inputs.attacker_max_health,
        attacker_guard: inputs.attacker_guard,
        intermission: inputs.intermission_queued != 0,
        noclip: inputs.target_noclip,
        missionpack_invulnerability: inputs.product == Q3Product::Missionpack
            && inputs.target_is_player
            && inputs.invulnerability_time > inputs.time,
        no_knockback: inputs.target_present && inputs.target_no_knockback_flag,
        knockback_scale: inputs.knockback_scale,
        friendly_fire: inputs.friendly_fire,
        battlesuit: inputs.battlesuit,
        falling: is_falling(inputs.method),
        juiced: is_juiced(inputs.method),
        proximity_protected: proximity_protected(
            inputs.product,
            inputs.method,
            inputs.proximity_owner_match,
            inputs.proximity_parent_same_team,
        ),
        product: inputs.product,
    }
}

/// Saved bridge sequence (`captureSaveState` return value).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SaveState {
    pub sequence: i64,
}

/// The bridge sequence / call-depth guard (`Q3CombatBridge` save
/// state + `dispatch` stack). The attack sequence increments
/// monotonically; save/restore are rejected while a damage call is
/// in flight, exactly as the TS guards.
#[derive(Clone, Debug, Default)]
pub struct CombatBridge {
    sequence: i64,
    call_depth: usize,
}

impl CombatBridge {
    pub fn new() -> Self {
        Self::default()
    }

    /// Next attack provenance sequence (`this.sequence++` in the
    /// `attack` closure).
    pub fn attack_sequence(&mut self) -> i64 {
        let sequence = self.sequence;
        self.sequence += 1;
        sequence
    }

    pub fn sequence(&self) -> i64 {
        self.sequence
    }

    pub fn call_depth(&self) -> usize {
        self.call_depth
    }

    /// `dispatch`: push a damage call onto the stack.
    pub fn enter_call(&mut self) {
        self.call_depth += 1;
    }

    /// Pop a damage call (the `finally` half of `dispatch`).
    pub fn leave_call(&mut self) {
        self.call_depth = self.call_depth.saturating_sub(1);
    }

    pub fn in_call(&self) -> bool {
        self.call_depth != 0
    }

    /// `captureSaveState`: `{ sequence }`, rejected during a call.
    pub fn capture_save_state(&self) -> Result<SaveState, String> {
        if self.in_call() {
            return Err("Cannot save Q3 during a combat call".to_string());
        }
        Ok(SaveState {
            sequence: self.sequence,
        })
    }

    /// `restoreSaveState`: reads the persisted `sequence` integer,
    /// rejected during a call.
    pub fn restore_save_state(&mut self, state: SaveState) -> Result<(), String> {
        if self.in_call() {
            return Err("Cannot restore Q3 during a combat call".to_string());
        }
        self.sequence = state.sequence;
        Ok(())
    }
}

/// Host seam for the scalar bridge services
/// (`CombatBridgeServices`): the live Q3 host owns the entity pool,
/// records, world, and the shared authority; this trait carries only
/// the scalar reads the pure layer needs. Armor/feedback/callback
/// hooks (`armorContext`, `q3DamageFeedback`, hurt-carrier and
/// accuracy callbacks) close over world-layer types and are wired by
/// the composition owner, not by this module.
pub trait CombatBridgeHost {
    fn product(&self) -> Q3Product;
    fn time(&self) -> i32;
    fn intermission_queued(&self) -> i32;
    fn game_type(&self) -> i32;
    fn friendly_fire(&self) -> bool;
    fn knockback(&self) -> f64;
}

/// Live host seam (`Q3CombatBridgeHost` in `combat-bridge.ts`):
/// the scalar `CombatBridgeHost` plus the provider ids and the
/// Q3 game callbacks the bridge dispatches to. The world-layer
/// services (`authority`, `entities`, `records`, `world`,
/// `armorContext`, `sourceDamageModifier`, `debugDamage`) close
/// over `quake-world` types and stay host remainder: the bridge
/// returns plans (`CombatPolicyPlan`, `BridgeAttackProvenance`,
/// `BeforeReactionRoute`) and never fakes them. Entity slots are
/// `EntityPool` indices; `ActorId`-keyed record queries
/// (`nativeByActor`, `damageInflictor`, `isLive`, `isPlayer`)
/// are supplied as slot projections by the composition owner.
pub trait Q3CombatBridgeHost: CombatBridgeHost {
    fn weapon_provider(&self) -> String {
        String::new()
    }
    fn damage_powerup_owner(&self) -> Option<String> {
        None
    }
    fn combat_provider(&self) -> String {
        String::new()
    }
    fn inventory_provider(&self) -> String {
        String::new()
    }
    fn movement_provider(&self) -> String {
        String::new()
    }
    /// Missionpack only (`projectileParent`): parent of a
    /// projectile actor (`missiles.ownerOf`). Baseq3 never calls
    /// this; the bridge gates on `product()`.
    fn projectile_parent(&self, _actor_slot: usize) -> Option<usize> {
        None
    }
    /// Missionpack only (`checkObeliskAttack`).
    fn check_obelisk_attack(&mut self, _target_slot: usize, _attacker_slot: usize) -> bool {
        false
    }
    /// Missionpack only (`invulnerabilityEffect`).
    fn invulnerability_effect(
        &mut self,
        _target_slot: usize,
        _direction: [f64; 3],
        _point: [f64; 3],
    ) {
    }
    /// `checkHurtCarrier`: hurt-carrier routing in
    /// `q3CommittedDamageFeedback` (host world mutation).
    fn check_hurt_carrier(&mut self, _target_slot: usize, _attacker_slot: usize) {}
    /// `logAccuracyHit`: accuracy bookkeeping returning whether
    /// the target is accuracy-eligible (radius damage path).
    fn log_accuracy_hit(&mut self, _target_slot: usize, _attacker_slot: usize) -> bool {
        false
    }
}

// ---------------------------------------------------------------------------
// Live layer: Q3CombatBridge struct over GameplayAuthority.
// Ports `src/content/q3/base/combat-bridge.ts` (`Q3CombatBridge`) live wiring:
// `context` / `policy()` / `beforeReaction` / `attack` provenance /
// `dispatch` call stack. The `GameplayAuthority` itself lives in
// `quake-world`; `quake-content` cannot depend on it, so the authority
// surface is represented by the scalar `CombatBridgeHost` above plus the
// `CombatBridge` sequence guard. This struct is the host wiring layer the
// TS `Q3CombatBridge` provides (shared authority + policy derivation).
// ---------------------------------------------------------------------------

/// Attack provenance (`attack` closure return).
#[derive(Clone, Debug, PartialEq)]
pub struct CombatAttack {
    pub sequence: i64,
    pub time: i32,
    pub means_of_death: i32,
    pub damage_flags: i32,
}

/// One in-flight damage call on the dispatch stack.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CombatCall {
    pub target_slot: usize,
    pub attacker_slot: usize,
}

/// Live bridge orchestrating the shared authority policy.
#[derive(Debug, Default)]
pub struct Q3CombatBridge {
    inner: CombatBridge,
    stack: Vec<CombatCall>,
}

impl Q3CombatBridge {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn sequence(&self) -> i64 {
        self.inner.sequence()
    }

    pub fn call_depth(&self) -> usize {
        self.inner.call_depth()
    }

    /// `attack` closure: next provenance sequence.
    pub fn attack(
        &mut self,
        host: &impl CombatBridgeHost,
        means_of_death: i32,
        damage_flags: i32,
    ) -> CombatAttack {
        CombatAttack {
            sequence: self.inner.attack_sequence(),
            time: host.time(),
            means_of_death,
            damage_flags,
        }
    }

    /// `dispatch` closure: push, run, pop (finally in TS).
    pub fn dispatch<R>(&mut self, call: CombatCall, operation: impl FnOnce(&mut Self) -> R) -> R {
        self.stack.push(call);
        self.inner.enter_call();
        let result = operation(self);
        self.inner.leave_call();
        self.stack.pop();
        result
    }

    pub fn current_call(&self) -> Option<&CombatCall> {
        self.stack.last()
    }

    /// `captureSaveState` / `restoreSaveState` (guarded by the call stack).
    pub fn capture_save_state(&self) -> Result<SaveState, String> {
        self.inner.capture_save_state()
    }

    pub fn restore_save_state(&mut self, state: SaveState) -> Result<(), String> {
        self.inner.restore_save_state(state)
    }

    /// `policy()` context derivation: build the combat context from raw
    /// host scalars plus the damage request cause.
    pub fn policy_context(
        &self,
        host: &impl CombatBridgeHost,
        inputs: &mut CombatContextInputs,
    ) -> CombatContext {
        inputs.time = host.time();
        inputs.intermission_queued = host.intermission_queued();
        inputs.knockback_scale = host.knockback();
        inputs.friendly_fire = host.friendly_fire();
        inputs.product = host.product();
        derive_combat_context(inputs)
    }

    /// `beforeReaction` routing: Q3 calls vs foreign feedback is a host
    /// decision; this helper reports which path the current call takes.
    pub fn reacts_to_q3_call(&self, decision_target_slot: usize, cause_is_q3: bool) -> bool {
        cause_is_q3
            && self
                .current_call()
                .is_some_and(|call| call.target_slot == decision_target_slot)
    }
}

// ---------------------------------------------------------------------------
// Live layer (host-loop dispatch): attack provenance, policy plan,
// before-reaction routing and missionpack dispatch over
// `Q3CombatBridgeHost`. Ports the `Q3CombatBridge` wiring layer in
// `src/content/q3/base/combat-bridge.ts` (`attack` / `dispatch` /
// `beforeReaction` / `policy` / `sameTeam` / missionpack closures)
// following the sibling live pattern (trait host seam + returned plan
// structs, e.g. `q3_weapons.rs` `RegisteredWeaponEffects`).
// ---------------------------------------------------------------------------

/// Full attack provenance (`AttackProvenance` in
/// `contracts/gameplay.ts` as built by the `attack` closure).
/// World-layer actor/provenance types stay slot-indexed: the
/// host resolves `DamageParticipant`/`UseParticipant` actor
/// identity and the `ItemId` weapon at the composition boundary.
#[derive(Clone, Debug, PartialEq)]
pub struct BridgeAttackProvenance {
    pub sequence: i64,
    /// `time` field (milliseconds, host clock at call time).
    pub time: i32,
    pub inflictor_slot: Option<usize>,
    pub attacker_slot: Option<usize>,
    pub originating_projectile: Option<usize>,
    pub weapon_item: Option<String>,
    pub weapon_provider: String,
    pub combat_provider: String,
    pub inventory_provider: String,
    pub movement_provider: String,
    pub damage_powerup_owner: String,
    pub cause_is_q3: bool,
    pub means_of_death: i32,
    pub damage_flags: i32,
}

/// Full damage call (`Q3DamageCall` in `game/combat.ts`).
/// `source_slot`/`owner_slot` are the `DamageParticipant`/
/// `UseParticipant` projections resolved by the host.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3DamageCall {
    pub target_slot: usize,
    pub source_slot: usize,
    pub owner_slot: usize,
    pub direction: Option<[f64; 3]>,
    pub point: Option<[f64; 3]>,
    pub amount: f64,
    pub flags: i32,
    pub method_of_death: i32,
}

/// Combat policy registration plan (`policy()` in
/// `combat-bridge.ts`): the host registers `id` with the shared
/// `GameplayAuthority` (`register_policy`) and wires armor via
/// `armorContext` (host remainder). The bridge supplies the
/// pure context derivation (`derive_combat_context`) and the
/// source-state augmentation below.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CombatPolicyPlan {
    pub id: String,
    pub product: Q3Product,
}

/// `beforeReaction` routing (`Q3CombatBridge.beforeReaction`):
/// `Q3Call` dispatches to `q3DamageFeedback`, `Foreign` to
/// `q3ForeignDamageFeedback`, `Empty` is a no-op. The feedback
/// bodies themselves stay host remainder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BeforeReactionRoute {
    Q3Call,
    Foreign,
    Empty,
}

/// Source-state augmentation (`sourceState` in `policy()`):
/// GODMODE invulnerability plus the `q3-team:<sessionTeam>`
/// label for clients in team gametypes.
#[derive(Clone, Debug, PartialEq)]
pub struct SourceCombatAugmentation {
    pub invulnerable: bool,
    pub team: Option<String>,
}

impl Q3CombatBridge {
    /// `attack` closure (full provenance): sequence, host clock,
    /// provider ids, weapon fallback and Q3 cause. Weapon
    /// fallback mirrors the TS `?? q3WeaponItem(...) ?? null`
    /// chain: the explicit item wins, else the inflictor weapon
    /// (non-zero) else the attacker weapon, resolved through
    /// `q3_arsenal::weapon_item`.
    #[allow(clippy::too_many_arguments)]
    pub fn attack_provenance(
        &mut self,
        host: &impl Q3CombatBridgeHost,
        inflictor_slot: Option<usize>,
        attacker_slot: Option<usize>,
        weapon_item: Option<String>,
        means_of_death: i32,
        damage_flags: i32,
        originating_projectile: Option<usize>,
        inflictor_weapon: i32,
        attacker_weapon: i32,
    ) -> BridgeAttackProvenance {
        let weapon_item = weapon_item.or_else(|| {
            let code = if inflictor_weapon != 0 {
                inflictor_weapon
            } else {
                attacker_weapon
            };
            crate::q3_arsenal::weapon_item(code).map(|(item, _)| item.to_string())
        });
        let weapon_provider = host.weapon_provider();
        let damage_powerup_owner = host
            .damage_powerup_owner()
            .unwrap_or_else(|| weapon_provider.clone());
        BridgeAttackProvenance {
            sequence: self.inner.attack_sequence(),
            time: host.time(),
            inflictor_slot,
            attacker_slot,
            originating_projectile,
            weapon_item,
            weapon_provider,
            combat_provider: host.combat_provider(),
            inventory_provider: host.inventory_provider(),
            movement_provider: host.movement_provider(),
            damage_powerup_owner,
            cause_is_q3: true,
            means_of_death,
            damage_flags,
        }
    }

    /// `policy()` registration plan: the id the host registers
    /// once under the combat provider.
    pub fn policy_plan(&self, host: &impl Q3CombatBridgeHost) -> CombatPolicyPlan {
        CombatPolicyPlan {
            id: host.combat_provider(),
            product: host.product(),
        }
    }

    /// `sourceState` augmentation for one side (target or
    /// attacker): GODMODE makes the state invulnerable; a client
    /// in a team gametype is labeled `q3-team:<sessionTeam>`.
    pub fn augment_combat_state(
        &self,
        host: &impl Q3CombatBridgeHost,
        invulnerable: bool,
        entity_flags: Option<i32>,
        has_client: bool,
        session_team: i32,
    ) -> SourceCombatAugmentation {
        let flags = entity_flags.unwrap_or(0);
        SourceCombatAugmentation {
            invulnerable: godmode_augments(invulnerable, flags),
            team: team_label(has_client, host.game_type(), session_team),
        }
    }

    /// `beforeReaction` route for one decision: Q3 call wins,
    /// else a native target takes foreign feedback, else empty.
    pub fn before_reaction_route(
        &self,
        decision_target_slot: usize,
        cause_is_q3: bool,
        decision_target_has_native: bool,
    ) -> BeforeReactionRoute {
        if self.reacts_to_q3_call(decision_target_slot, cause_is_q3) {
            BeforeReactionRoute::Q3Call
        } else if decision_target_has_native {
            BeforeReactionRoute::Foreign
        } else {
            BeforeReactionRoute::Empty
        }
    }

    /// `dispatch` for a full `Q3DamageCall` (the `dispatch`
    /// closure in `combat-bridge.ts`): registers the call so
    /// `beforeReaction` can route to `q3DamageFeedback`, runs
    /// the operation, then pops in the `finally` half.
    pub fn dispatch_damage_call<R>(
        &mut self,
        call: Q3DamageCall,
        operation: impl FnOnce(&mut Self) -> R,
    ) -> R {
        self.dispatch(
            CombatCall {
                target_slot: call.target_slot,
                attacker_slot: call.owner_slot,
            },
            operation,
        )
    }

    /// Missionpack `actors.parent` (`projectileParent`): baseq3
    /// always returns `None`; missionpack delegates to the host.
    pub fn projectile_parent(
        &self,
        host: &impl Q3CombatBridgeHost,
        actor_slot: usize,
    ) -> Option<usize> {
        if host.product() == Q3Product::Baseq3 {
            None
        } else {
            host.projectile_parent(actor_slot)
        }
    }

    /// Missionpack `checkObeliskAttack` closure: an admitted
    /// map player with no native record is an error; a missing
    /// attacker yields `false`; otherwise the host decides.
    pub fn check_obelisk_attack_gate(
        &self,
        host: &mut impl Q3CombatBridgeHost,
        target_slot: usize,
        attacker_slot: usize,
        attacker_native_slot: Option<usize>,
        attacker_is_player: bool,
    ) -> Result<bool, String> {
        if attacker_native_slot.is_none() && attacker_is_player {
            return Err("Admitted Q3 map player has no native client behavior record".to_string());
        }
        if attacker_native_slot.is_none() {
            return Ok(false);
        }
        Ok(host.check_obelisk_attack(target_slot, attacker_slot))
    }

    /// Missionpack `invulnerabilityEffect`: delegates to the
    /// host only on missionpack. Returns `true` when delegated.
    pub fn invulnerability_effect(
        &self,
        host: &mut impl Q3CombatBridgeHost,
        target_slot: usize,
        direction: [f64; 3],
        point: [f64; 3],
    ) -> bool {
        if host.product() != Q3Product::Missionpack {
            return false;
        }
        host.invulnerability_effect(target_slot, direction, point);
        true
    }

    /// `checkHurtCarrier` context forwarder (`Q3CombatBridge`
    /// `context` field in `combat-bridge.ts`): unconditional
    /// delegation to the host (no product gate in TS).
    /// Consumed by `q3CommittedDamageFeedback` in `game/combat.ts`.
    pub fn check_hurt_carrier(
        &self,
        host: &mut impl Q3CombatBridgeHost,
        target_slot: usize,
        attacker_slot: usize,
    ) {
        host.check_hurt_carrier(target_slot, attacker_slot);
    }

    /// `logAccuracyHit` context forwarder (`Q3CombatBridge`
    /// `context` field in `combat-bridge.ts`): unconditional
    /// delegation; returns the host accuracy eligibility.
    /// Consumed by `radiusDamage` in `game/combat.ts`.
    pub fn log_accuracy_hit(
        &self,
        host: &mut impl Q3CombatBridgeHost,
        target_slot: usize,
        attacker_slot: usize,
    ) -> bool {
        host.log_accuracy_hit(target_slot, attacker_slot)
    }

    /// `sameTeam` over live gametype reads.
    pub fn same_team_gate(
        &self,
        host: &impl Q3CombatBridgeHost,
        has_a_client: bool,
        has_b_client: bool,
        team_a: i32,
        team_b: i32,
    ) -> bool {
        same_team(has_a_client, has_b_client, host.game_type(), team_a, team_b)
    }
}
