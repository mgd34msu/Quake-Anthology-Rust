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
    if cause_is_q3 { means_of_death } else { -1 }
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
    product == Q3Product::Missionpack && method == MOD_PROXIMITY_MINE && (target_is_owner || parent_same_team)
}

/// Shared team test (`sameTeam`): both sides have clients, the game
/// type is a team mode, and the session teams match. Delegates to
/// the kernel in [`crate::q3_combat`].
pub fn same_team(has_a_client: bool, has_b_client: bool, game_type: i32, team_a: i32, team_b: i32) -> bool {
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
        Ok(SaveState { sequence: self.sequence })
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
    pub fn attack(&mut self, host: &impl CombatBridgeHost, means_of_death: i32, damage_flags: i32) -> CombatAttack {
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
    pub fn policy_context(&self, host: &impl CombatBridgeHost, inputs: &mut CombatContextInputs) -> CombatContext {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn inputs() -> CombatContextInputs {
        CombatContextInputs {
            target_is_player: true,
            attacker_is_player: true,
            attacker_max_health: 100,
            attacker_guard: false,
            intermission_queued: 0,
            target_noclip: false,
            invulnerability_time: 0,
            time: 1000,
            target_no_knockback_flag: false,
            target_present: true,
            knockback_scale: 1.0,
            friendly_fire: false,
            battlesuit: false,
            method: MOD_PROXIMITY_MINE,
            proximity_owner_match: true,
            proximity_parent_same_team: false,
            product: Q3Product::Missionpack,
        }
    }

    #[test]
    fn context_derivation() {
        let context = derive_combat_context(&inputs());
        assert!(context.player && context.attacker_player);
        assert_eq!(context.attacker_max_health, 100);
        assert!(context.proximity_protected);
        assert!(!context.intermission && !context.falling && !context.juiced);
        assert!(!context.missionpack_invulnerability);
        // baseq3: no proximity protection and no invulnerability.
        let mut base = inputs();
        base.product = Q3Product::Baseq3;
        base.invulnerability_time = 2000;
        let context = derive_combat_context(&base);
        assert!(!context.proximity_protected);
        assert!(!context.missionpack_invulnerability);
        // missionpack + active invulnerability.
        let mut invuln = inputs();
        invuln.invulnerability_time = 2000;
        assert!(derive_combat_context(&invuln).missionpack_invulnerability);
        // falling / juiced / intermission / no-knockback.
        let mut falling = inputs();
        falling.method = MOD_FALLING;
        falling.intermission_queued = 1;
        falling.target_no_knockback_flag = true;
        let context = derive_combat_context(&falling);
        assert!(context.falling && context.intermission && context.no_knockback);
        let mut no_target = inputs();
        no_target.target_no_knockback_flag = true;
        no_target.target_present = false;
        assert!(!derive_combat_context(&no_target).no_knockback);
        let mut juiced = inputs();
        juiced.method = MOD_JUICED;
        assert!(derive_combat_context(&juiced).juiced);
    }

    #[test]
    fn method_and_team_rules() {
        assert_eq!(q3_method(true, 19), 19);
        assert_eq!(q3_method(false, 19), -1);
        assert!(is_falling(19) && !is_falling(25));
        assert!(is_juiced(27) && !is_juiced(25));
        assert!(proximity_protected(Q3Product::Missionpack, 25, false, true));
        assert!(!proximity_protected(Q3Product::Baseq3, 25, true, true));
        assert!(!proximity_protected(Q3Product::Missionpack, 19, true, true));
        assert!(same_team(true, true, GT_TEAM, 1, 1));
        assert!(!same_team(true, true, GT_TEAM, 1, 2));
        assert!(!same_team(true, true, 0, 1, 1));
        assert!(!same_team(false, true, GT_TEAM, 1, 1));
        assert_eq!(team_label(true, GT_TEAM, 2).as_deref(), Some("q3-team:2"));
        assert_eq!(team_label(false, GT_TEAM, 2), None);
        assert_eq!(team_label(true, 0, 2), None);
        assert!(godmode_augments(false, FLAG_GODMODE));
        assert!(godmode_augments(true, 0));
        assert!(!godmode_augments(false, 0));
    }

    #[test]
    fn save_state_guard() {
        let mut bridge = CombatBridge::new();
        assert_eq!(bridge.attack_sequence(), 0);
        assert_eq!(bridge.attack_sequence(), 1);
        let saved = bridge.capture_save_state().unwrap();
        assert_eq!(saved.sequence, 2);
        bridge.enter_call();
        assert!(bridge.capture_save_state().is_err());
        assert!(bridge.restore_save_state(saved).is_err());
        bridge.leave_call();
        bridge.restore_save_state(SaveState { sequence: 7 }).unwrap();
        assert_eq!(bridge.sequence(), 7);
        assert_eq!(bridge.capture_save_state().unwrap().sequence, 7);
        assert_eq!(Q3Product::from_str("missionpack"), Some(Q3Product::Missionpack));
        assert_eq!(Q3Product::from_str("nope"), None);
        assert_eq!(Q3Product::Baseq3.as_str(), "baseq3");
    }
}
