// SPDX-License-Identifier: GPL-2.0-or-later
//! Index-barrel equivalents for `src/world/{session,actors,gameplay}/index.ts`.
//! NEEDS-LIB-REGISTRATION: crates/quake-world/src/lib.rs += pub mod session_barrels;
//!
//! Rust is flat-module organized, so each TS barrel is mirrored by one
//! submodule that re-exports the canonical Rust items under the barrel
//! names. Barrel names with no Rust counterpart yet are defined here as
//! faithful ports of their TS shapes (`SourceActorCheckpoint`,
//! `BodyLinkHooks`/`BodyLinkState`, `ActorInvocation`,
//! `InventoryStateBinding`, `VictimArmorPolicy`,
//! `Q1/Q2CombatPolicyOptions`, and the `createQnCombatPolicy`
//! factories as handles delegating to `gameplay::decide_q*`).
//!
//! `world/session/index.ts` (10 names): every name has a Rust
//! counterpart in `session`, `resources`, or `clocks`.

/// Equivalent of `src/world/session/index.ts`.
pub mod session {
    pub use crate::clocks::SourceClock;
    pub use crate::resources::{ResourceScope, SessionResource};
    pub use crate::session::{
        event_targets_seat, EngineSession, SessionClient, SessionConnection, SessionSeat,
        SessionMode, WorldLifetime,
    };
}

/// Equivalent of `src/world/actors/index.ts` (17 names): registry,
/// body table, callback table, and source slots.
pub mod actors {
    use quake_contracts::identity::{ActorId, OwnedActor, ProviderId};
    use quake_contracts::math::Bounds;
    use quake_contracts::session::SavedActorId;

    use crate::body::{BodyState, LinkedBody};
    use crate::actor_callbacks::ActorCallbackKind;

    pub use crate::actor_callbacks::ActorCallbackTable;
    pub use crate::body::{
        copy_bounds, copy_body, copy_vector, translated_body_bounds, BodyStateBinding,
    };
    pub use crate::registry::SessionActorRegistry;
    pub use crate::source_slots::{
        quake_edict_lifetime, SourceActorSlots, SourceActorSlotsOptions, SourceSlotState,
        SourceSlotStorage,
    };

    /// `SharedBodyTable` in `src/world/actors/body.ts`: the Rust
    /// body table is `BodyTable` in `body.rs`.
    pub type SharedBodyTable = crate::body::BodyTable;

    /// `SourceActorCheckpoint` in `src/world/actors/registry.ts`.
    #[derive(Clone, Debug, PartialEq)]
    pub struct SourceActorCheckpoint {
        pub provider: ProviderId,
        pub source_slot: u32,
        pub actor: SavedActorId,
    }

    /// `BodyLinkHooks` in `src/world/actors/body.ts`: the link
    /// callbacks the body table invokes through its host.
    pub trait BodyLinkHooks {
        fn absolute_bounds(&mut self, actor: &OwnedActor, state: &BodyState) -> Bounds;
        fn on_link(&mut self, body: &LinkedBody);
        fn on_unlink(&mut self, actor: &ActorId);
    }

    /// Detached linked-body snapshot of `BodyLinkState.linked`.
    #[derive(Clone, Debug, PartialEq)]
    pub struct LinkedBodySnapshot {
        pub state: BodyState,
        pub absolute_bounds: Bounds,
    }

    /// `BodyLinkState` in `src/world/actors/body.ts`.
    #[derive(Clone, Debug, PartialEq)]
    pub struct BodyLinkState {
        pub link_count: u32,
        pub linked: Option<LinkedBodySnapshot>,
    }

    /// `ActorInvocation` in `src/world/actors/callbacks.ts`: the
    /// current callback frame and its parent frame.
    #[derive(Clone, Debug, PartialEq)]
    pub struct ActorInvocation {
        pub actor: OwnedActor,
        pub kind: ActorCallbackKind,
        pub parent: Option<Box<ActorInvocation>>,
    }
}

/// Equivalent of `src/world/gameplay/index.ts` (27 names): combat
/// authority, inventory, transitions, armor, and combat policies.
pub mod gameplay {
    use quake_contracts::identity::{ActorId, ProviderId};
    use quake_contracts::math::Vec3;

    use crate::damage_modifier::DamageRequest;
    use crate::gameplay::{
        ArmorDamageFlags, ArmorResult, ArmorState, AttackDamageFlags, CombatState,
        InventoryEntry, PolicyDecision, Q1CombatContext, Q2CombatContext, Q3CombatContext,
        VictimArmorContext,
    };

    pub use crate::gameplay::{
        absorb_native_armor, attack_damage_flags, copy_armor, copy_combat, native_victim_armor,
        Q1DamageSourceEffects, Q2DamageSourceEffects, SharedInventoryTable,
    };
    pub use crate::gameplay_authority::{
        CombatStateBinding, CombatTraits, GameplayAuthority, GameplayHooks, PowerArmorCellBinding,
    };
    pub use crate::transitions::SharedTransitionCoordinator;

    /// `InventoryStateBinding` in `src/world/gameplay/inventory.ts`:
    /// the shared inventory table's per-store state binding.
    pub trait InventoryStateBinding {
        fn read(&self) -> Vec<InventoryEntry>;
        fn entry(&self, item: &str) -> Option<InventoryEntry>;
        fn write(&mut self, entry: InventoryEntry);
        fn mutable_capacity(&self, item: &str) -> bool;
    }

    /// `VictimArmorPolicy` in `src/world/gameplay/armor.ts`:
    /// `(request, armor, damage, flags) => ArmorResult`. The
    /// `native_victim_armor` adapter boxes directly into this.
    pub type VictimArmorPolicy =
        Box<dyn Fn(&DamageRequest, ArmorState, f32, &ArmorDamageFlags) -> ArmorResult>;

    /// `PolicyOptions` in `src/world/gameplay/policies.ts` (generic
    /// over the combat context) plus the Q1 source-effect hook.
    /// `armor` is the explicit victim policy permitting Q2 armor
    /// under Q3 combat without replacing its protection stages.
    pub struct Q1CombatPolicyOptions {
        pub id: ProviderId,
        pub context: Box<
            dyn Fn(&DamageRequest, &CombatState, Option<&CombatState>) -> Q1CombatContext,
        >,
        pub armor: VictimArmorPolicy,
        pub source_effects: Option<Box<dyn Q1DamageSourceEffects>>,
    }

    /// `Q2CombatPolicyOptions` in `src/world/gameplay/policies.ts`.
    pub struct Q2CombatPolicyOptions {
        pub id: ProviderId,
        pub context: Box<
            dyn Fn(&DamageRequest, &CombatState, Option<&CombatState>) -> Q2CombatContext,
        >,
        pub armor: VictimArmorPolicy,
        pub source_effects: Option<Box<dyn Q2DamageSourceEffects>>,
    }

    /// Options for `createQ3CombatPolicy` in
    /// `src/world/gameplay/policies.ts` (`PolicyOptions<Q3CombatContext>`;
    /// Q3 has no source-effect hook).
    pub struct Q3CombatPolicyOptions {
        pub id: ProviderId,
        pub context: Box<
            dyn Fn(&DamageRequest, &CombatState, Option<&CombatState>) -> Q3CombatContext,
        >,
        pub armor: VictimArmorPolicy,
    }

    /// `createQ1CombatPolicy` in `src/world/gameplay/policies.ts`:
    /// the returned policy carries its options and delegates the
    /// base decide form to `gameplay::decide_q1`.
    pub struct Q1CombatPolicy {
        options: Q1CombatPolicyOptions,
    }

    impl Q1CombatPolicy {
        pub fn id(&self) -> &str {
            &self.options.id
        }

        pub fn context(
            &self,
            request: &DamageRequest,
            target: &CombatState,
            attacker: Option<&CombatState>,
        ) -> Q1CombatContext {
            (self.options.context)(request, target, attacker)
        }

        /// `createQ1CombatPolicy.prepare` base form.
        pub fn prepare_amount(
            &self,
            request: &DamageRequest,
            target: &CombatState,
            attacker: Option<&CombatState>,
            amount: f32,
            damage_powerup_owner: Option<&str>,
        ) -> f32 {
            crate::gameplay::prepare_q1_amount(
                amount,
                &self.context(request, target, attacker),
                damage_powerup_owner,
            )
        }

        /// `createQ1CombatPolicy.decide` base form.
        pub fn decide(
            &self,
            request: &DamageRequest,
            target: &CombatState,
            attacker: Option<&CombatState>,
            target_id: &ActorId,
            attacker_id: Option<&ActorId>,
            amount: f32,
            flags: &AttackDamageFlags,
            victim: &VictimArmorContext,
            damage_powerup_owner: Option<&str>,
        ) -> PolicyDecision {
            crate::gameplay::decide_q1(
                target,
                attacker,
                target_id,
                attacker_id,
                amount,
                flags,
                &self.context(request, target, attacker),
                victim,
                damage_powerup_owner,
            )
        }
    }

    pub fn create_q1_combat_policy(options: Q1CombatPolicyOptions) -> Q1CombatPolicy {
        Q1CombatPolicy { options }
    }

    /// `createQ2CombatPolicy` in `src/world/gameplay/policies.ts`.
    pub struct Q2CombatPolicy {
        options: Q2CombatPolicyOptions,
    }

    impl Q2CombatPolicy {
        pub fn id(&self) -> &str {
            &self.options.id
        }

        pub fn context(
            &self,
            request: &DamageRequest,
            target: &CombatState,
            attacker: Option<&CombatState>,
        ) -> Q2CombatContext {
            (self.options.context)(request, target, attacker)
        }

        /// `createQ2CombatPolicy.decide` base form.
        pub fn decide(
            &self,
            request: &DamageRequest,
            target: &CombatState,
            attacker: Option<&CombatState>,
            target_id: &ActorId,
            attacker_id: Option<&ActorId>,
            amount: f32,
            knockback: f32,
            direction: Vec3,
            delivery: &str,
            flags: &AttackDamageFlags,
            victim: &VictimArmorContext,
        ) -> PolicyDecision {
            crate::gameplay::decide_q2(
                target,
                attacker,
                target_id,
                attacker_id,
                amount,
                knockback,
                direction,
                delivery,
                flags,
                &self.context(request, target, attacker),
                victim,
            )
        }
    }

    pub fn create_q2_combat_policy(options: Q2CombatPolicyOptions) -> Q2CombatPolicy {
        Q2CombatPolicy { options }
    }

    /// `createQ3CombatPolicy` in `src/world/gameplay/policies.ts`.
    pub struct Q3CombatPolicy {
        options: Q3CombatPolicyOptions,
    }

    impl Q3CombatPolicy {
        pub fn id(&self) -> &str {
            &self.options.id
        }

        pub fn context(
            &self,
            request: &DamageRequest,
            target: &CombatState,
            attacker: Option<&CombatState>,
        ) -> Q3CombatContext {
            (self.options.context)(request, target, attacker)
        }

        /// `createQ3CombatPolicy.decide` base form.
        pub fn decide(
            &self,
            request: &DamageRequest,
            target: &CombatState,
            attacker: Option<&CombatState>,
            target_id: &ActorId,
            attacker_id: Option<&ActorId>,
            amount: f32,
            direction: Vec3,
            delivery: &str,
            flags: &AttackDamageFlags,
            victim: &VictimArmorContext,
        ) -> PolicyDecision {
            crate::gameplay::decide_q3(
                target,
                attacker,
                target_id,
                attacker_id,
                amount,
                direction,
                delivery,
                flags,
                &self.context(request, target, attacker),
                victim,
            )
        }
    }

    pub fn create_q3_combat_policy(options: Q3CombatPolicyOptions) -> Q3CombatPolicy {
        Q3CombatPolicy { options }
    }
}
