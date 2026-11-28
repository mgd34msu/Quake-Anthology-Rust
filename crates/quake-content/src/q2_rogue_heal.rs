// SPDX-License-Identifier: GPL-2.0-or-later
//! Rogue heal + combat hooks.
//! Port of `src/content/q2/missionpacks/monsters/combat.ts`
//! (`rogueHealEffects`, `cleanupRogueHealTarget`,
//! `createRogueCombatHooks`, `rogueTargetAnger`): Tesla targeting,
//! bad-area movement, ground acceptance and damage reaction.
//!
//! `foundTarget` / `attack` / `game.show` / `combat.setTraits` stay
//! host-bound behind [`RogueCombatHost`]; every gate below is real TS
//! logic over [`RogueCombatState`] + the host outcome.
//!
//! The live layer [`RogueCombatHooks`] (built by
//! [`create_rogue_combat_hooks`]) adapts the per-actor kernels to
//! [`crate::q2_monster_types::Q2MonsterSourceCombatHooks`]: each trait
//! method delegates to the kernel above, so the dispatch `true`/`false`
//! and `SourceMoveOutcome` shapes match TS exactly. The caller-side
//! registration legs ([`register_rogue_combat_hooks`],
//! [`with_rogue_combat_hooks`], [`install_rogue_pack_combat_rules`])
//! box the hooks and call `Q2MonsterDirector::set_source_combat_rules`
//! with [`crate::q2_monster_types::CombatRules::Rogue`] (TS
//! `setSourceCombatRules`); the director-side storage/dispatch
//! (`source_combat_hooks`, `before_source_move`,
//! `accepts_source_ground_move`, `consume_source_blocked`,
//! `source_combat_before_react`, `source_combat_before_killed`,
//! `source_combat_recover_enemy`, `source_combat_is_good_guy`) lives in
//! [`crate::q2_monster_director`]. A boxed host adapts into the
//! generic slot via the `RogueCombatHost for Box<dyn RogueCombatHost>`
//! impl below.

/// Effects bit for resurrecting entities.
pub const EFFECT_RESURRECTING: i32 = 256;

/// Render flag bits for resurrecting entities.
pub const RENDER_FLAGS_RESURRECT: i32 = 1024 | 2048 | 4096;

/// Tesla class names by edition.
pub fn tesla_class(rerelease: bool) -> &'static str {
    if rerelease {
        "tesla_mine"
    } else {
        "tesla"
    }
}

/// `rogueHealEffects`: set/clear resurrection bits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EntityEffects {
    pub effects: i32,
    pub render_flags: i32,
}

pub fn rogue_heal_effects(entity: &mut EntityEffects, resurrecting: bool) {
    entity.effects &= !EFFECT_RESURRECTING;
    entity.render_flags &= !RENDER_FLAGS_RESURRECT;
    if resurrecting {
        entity.effects |= EFFECT_RESURRECTING;
        entity.render_flags |= 1024;
    }
}

// ---------------------------------------------------------------------------
// Rogue combat hooks (`combat.ts` `createRogueCombatHooks`).
// ---------------------------------------------------------------------------

pub use crate::q2_missionpack_state::Vec3;
use crate::q2_missionpack_state::{ActorId, RogueMonsterState};

/// Anger reaction percent (`health / maxHealth > 0.33`).
pub const ANGER_PCT: f64 = 0.33;
/// Medic reaction percent (`> 0.25`).
pub const MEDIC_PCT: f64 = 0.25;
/// Rerelease react window (`timeMilliseconds(3000, 5000)`).
pub const REACT_MIN_MS: i64 = 3000;
/// Rerelease react window upper bound.
pub const REACT_MAX_MS: i64 = 5000;

/// Combined rogue combat state: the missionpack source state plus the
/// transient monster fields the hooks read/write (`medic`,
/// `targetAnger`, `oldEnemy`, `hasRangedAttack`).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct RogueCombatState {
    pub rogue: RogueMonsterState,
    /// `state.medic` (healing medic).
    pub medic: bool,
    /// `state.targetAnger`.
    pub target_anger: bool,
    /// `state.oldEnemy` (Tesla retarget slot).
    pub old_enemy: Option<ActorId>,
    /// `state.hasRangedAttack`.
    pub has_ranged_attack: bool,
    /// `state.canTakeDamage`.
    pub can_take_damage: bool,
    /// `state.resurrecting`.
    pub resurrecting: bool,
}

/// Bad-area entity returned by the host (`services.badAreaEntity`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RogueBadArea {
    pub actor: ActorId,
    pub owner: Option<ActorId>,
    pub origin: Vec3,
}

/// `targetTesla` outcome (host applies `foundTarget` / `attack`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TeslaDecision {
    AlreadyTarget,
    FoundTarget,
    Attack,
}

/// `beforeMove` outcome (`handled` vs `move` with displacement).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BeforeMove {
    Handled,
    Move { displacement: Vec3 },
}

/// `beforeReact` outcome (`true` = reaction consumed).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BeforeReact {
    TeslaHandled,
    Handled,
    FallThrough,
}

/// `acceptsGroundMove` outcome.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AcceptsGround {
    Accept,
    RejectTeslaTarget,
    /// A bad area at the destination rejects the ground step even when
    /// no Tesla retarget fires (TS returns `false` unconditionally once
    /// `badAreaEntity(actor, origin)` is non-null).
    RejectBadArea,
}

/// `RogueCombatHost` seam (`Q2GameServices` + `Q2Monsters` +
/// `Q2MissionPackMonsterServices` subset used by `combat.ts`).
pub trait RogueCombatHost {
    fn health(&self, actor: ActorId) -> f64;
    fn max_health(&self, actor: ActorId) -> f64;
    fn is_player(&self, actor: ActorId) -> bool;
    fn is_live(&self, actor: ActorId) -> bool;
    fn classname(&self, actor: ActorId) -> String;
    fn enemy(&self, actor: ActorId) -> Option<ActorId>;
    fn set_enemy(&mut self, actor: ActorId, enemy: Option<ActorId>);
    fn goal(&self, actor: ActorId) -> Option<ActorId>;
    fn set_goal(&mut self, actor: ActorId, goal: Option<ActorId>);
    fn now(&self) -> f64;
    fn rerelease_bit(&mut self) -> i32;
    fn rerelease_time_ms(&mut self, min: i64, max: i64) -> i64;
    fn bad_area_entity(&self, actor: ActorId) -> Option<RogueBadArea>;
    fn bad_area_entity_at(&self, actor: ActorId, origin: Vec3) -> Option<RogueBadArea>;
    fn mark_tesla_area(&self, actor: ActorId, tesla: ActorId) -> bool;
    fn body_origin(&self, actor: ActorId) -> Vec3;
    fn body_angles(&self, actor: ActorId) -> Vec3;
    fn is_visible(&self, monster: ActorId) -> bool;
    /// `monsters.context(actor)?.state.goodGuy` override (`None` = no
    /// live context, fall back to the source row).
    fn context_good_guy(&self, actor: ActorId) -> Option<bool>;
    fn found_target(&mut self, actor: ActorId);
    fn attack(&mut self, actor: ActorId);
    fn set_can_take_damage(&mut self, actor: ActorId, can: bool);
    fn clear_healer(&mut self, actor: ActorId);
    fn set_resurrecting(&mut self, actor: ActorId, resurrecting: bool);
    /// Applies `rogueHealEffects` + `game.show` for the patient.
    fn show_heal_effects(&mut self, actor: ActorId, resurrecting: bool);
    /// `game.entity(attacker) !== null` (entity exists for the
    /// good-guy reaction gate).
    fn entity_exists(&self, actor: ActorId) -> bool {
        self.is_live(actor)
    }
    /// `source.get(entity).goodGuy` for the good-guy reaction gate.
    fn source_good_guy(&self, actor: ActorId) -> bool {
        let _ = actor;
        false
    }
    /// Target-anger good-guy write (`monsters.context` or source row).
    fn set_good_guy(&mut self, actor: ActorId, good: bool);
    fn enemy_classname(&self, actor: ActorId) -> Option<String> {
        if self.is_live(actor) {
            Some(self.classname(actor))
        } else {
            None
        }
    }
}

/// `isGoodGuy`: live context wins, else the source row.
pub fn is_good_guy(context_good: Option<bool>, source_good: bool) -> bool {
    context_good.unwrap_or(source_good)
}

/// `consumeBlocked`: read and clear `blocked`.
pub fn consume_blocked(state: &mut RogueMonsterState) -> bool {
    let blocked = state.blocked;
    state.blocked = false;
    blocked
}

/// `recoverEnemy`: dead or empty `lastPlayerEnemy` recovers nothing;
/// a live one is consumed (cleared) and returned.
pub fn recover_enemy(
    state: &mut RogueMonsterState,
    health_of: &impl Fn(ActorId) -> f64,
) -> Option<ActorId> {
    let actor = state.last_player_enemy?;
    if health_of(actor) <= 0.0 {
        return None;
    }
    state.last_player_enemy = None;
    Some(actor)
}

/// Tesla inversion gate (`beforeMove`): the bad-area direction and the
/// move direction have the same sign.
pub fn tesla_invert(bad_dot: f64, move_dot: f64) -> bool {
    (bad_dot < 0.0 && move_dot < 0.0) || (bad_dot > 0.0 && move_dot > 0.0)
}

fn vec_dot(a: Vec3, b: Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn vec_normalize(a: Vec3) -> Vec3 {
    let len = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt();
    if len == 0.0 {
        a
    } else {
        [a[0] / len, a[1] / len, a[2] / len]
    }
}
fn vec_subtract(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

/// `cleanupRogueHealTarget`: clear the patient's healer, restore
/// damageability, and drop resurrection effects. The caller clears the
/// medic flag itself (TS `cleanup`).
pub fn cleanup_heal_target(host: &mut dyn RogueCombatHost, patient: ActorId) {
    host.clear_healer(patient);
    host.set_can_take_damage(patient, true);
    host.set_resurrecting(patient, false);
    host.show_heal_effects(patient, false);
}

/// `cleanup` (medic death / medic reaction): clean the enemy patient
/// (if any) and clear the medic flag.
pub fn cleanup_medic(
    host: &mut dyn RogueCombatHost,
    state: &mut RogueCombatState,
    monster: ActorId,
) {
    if let Some(target) = host.enemy(monster) {
        cleanup_heal_target(host, target);
    }
    state.medic = false;
}

/// `targetTesla`: retarget onto a Tesla. Host applies the
/// `foundTarget` / `attack` call per the decision, exactly as TS does.
pub fn target_tesla(
    host: &mut dyn RogueCombatHost,
    state: &mut RogueCombatState,
    monster: ActorId,
    tesla: ActorId,
) -> TeslaDecision {
    if state.medic {
        cleanup_medic(host, state, monster);
    }
    if host
        .enemy(monster)
        .is_some_and(|enemy| host.is_player(enemy))
    {
        if let Some(enemy) = host.enemy(monster) {
            state.rogue.last_player_enemy = Some(enemy);
        }
    }
    if host.enemy(monster) == Some(tesla) {
        return TeslaDecision::AlreadyTarget;
    }
    state.old_enemy = host.enemy(monster);
    host.set_enemy(monster, Some(tesla));
    if !state.has_ranged_attack {
        host.found_target(monster);
        return TeslaDecision::FoundTarget;
    }
    if host.health(monster) > 0.0 {
        host.attack(monster);
        return TeslaDecision::Attack;
    }
    TeslaDecision::AlreadyTarget
}

/// `beforeMove` (`combat.ts`): dead monsters move through; inside a
/// bad area the Tesla dance inverts moves aligned with the area, and
/// leaving the area restores the pre-Tesla enemy.
pub fn before_move(
    host: &mut dyn RogueCombatHost,
    state: &mut RogueCombatState,
    monster: ActorId,
    displacement: Vec3,
) -> BeforeMove {
    if host.health(monster) <= 0.0 {
        return BeforeMove::Move { displacement };
    }
    let current = host.bad_area_entity(monster);
    if let Some(current) = current {
        state.rogue.bad_area = Some(current.actor);
        let enemy_classname = host
            .enemy(monster)
            .and_then(|enemy| host.enemy_classname(enemy));
        // Classic form (`"tesla"`); the edition-correct Tesla class
        // lives in `before_move_with_edition`.
        if enemy_classname.as_deref() == Some("tesla") {
            let body = host.body_origin(monster);
            let angles = host.body_angles(monster);
            let forward = crate::q2_rerelease_common::native_forward(angles[0], angles[1]);
            let bad_dot = vec_dot(forward, vec_normalize(vec_subtract(current.origin, body)));
            let move_dot = vec_dot(forward, vec_normalize(displacement));
            if tesla_invert(bad_dot, move_dot) {
                return BeforeMove::Move {
                    displacement: [-displacement[0], -displacement[1], -displacement[2]],
                };
            }
        }
    } else if state.rogue.bad_area.is_some() {
        state.rogue.bad_area = None;
        if let Some(old_enemy) = state.old_enemy {
            host.set_enemy(monster, Some(old_enemy));
            host.set_goal(monster, Some(old_enemy));
            host.found_target(monster);
            return BeforeMove::Handled;
        }
    }
    BeforeMove::Move { displacement }
}

/// `beforeMove` with the edition-correct Tesla class
/// (`"tesla_mine"` rerelease, `"tesla"` classic).
pub fn before_move_with_edition(
    host: &mut dyn RogueCombatHost,
    state: &mut RogueCombatState,
    monster: ActorId,
    displacement: Vec3,
    rerelease: bool,
) -> BeforeMove {
    if host.health(monster) <= 0.0 {
        return BeforeMove::Move { displacement };
    }
    let current = host.bad_area_entity(monster);
    if let Some(current) = current {
        state.rogue.bad_area = Some(current.actor);
        let enemy_classname = host
            .enemy(monster)
            .and_then(|enemy| host.enemy_classname(enemy));
        if enemy_classname.as_deref() == Some(tesla_class(rerelease)) {
            let body = host.body_origin(monster);
            let angles = host.body_angles(monster);
            let forward = crate::q2_rerelease_common::native_forward(angles[0], angles[1]);
            let bad_dot = vec_dot(forward, vec_normalize(vec_subtract(current.origin, body)));
            let move_dot = vec_dot(forward, vec_normalize(displacement));
            if tesla_invert(bad_dot, move_dot) {
                return BeforeMove::Move {
                    displacement: [-displacement[0], -displacement[1], -displacement[2]],
                };
            }
        }
    } else if state.rogue.bad_area.is_some() {
        state.rogue.bad_area = None;
        if let Some(old_enemy) = state.old_enemy {
            host.set_enemy(monster, Some(old_enemy));
            host.set_goal(monster, Some(old_enemy));
            host.found_target(monster);
            return BeforeMove::Handled;
        }
    }
    BeforeMove::Move { displacement }
}

/// `acceptsGroundMove` (`combat.ts`): dead or already-bad-area moves
/// pass; any bad area at the destination rejects the move, and a
/// Tesla-owned area additionally retargets and marks `blocked`.
pub fn accepts_ground_move(
    host: &mut dyn RogueCombatHost,
    state: &mut RogueCombatState,
    monster: ActorId,
    origin: Vec3,
    rerelease: bool,
) -> AcceptsGround {
    if host.health(monster) <= 0.0 || state.rogue.bad_area.is_some() {
        return AcceptsGround::Accept;
    }
    let Some(area) = host.bad_area_entity_at(monster, origin) else {
        return AcceptsGround::Accept;
    };
    let owner_classname = area.owner.map(|owner| host.classname(owner));
    let enemy = host.enemy(monster);
    let enemy_classname = enemy.and_then(|enemy| host.enemy_classname(enemy));
    let other_tesla = if rerelease { "tesla_mine" } else { "telsa" };
    let tesla_area = owner_classname.as_deref() == Some(tesla_class(rerelease));
    let other_enemy = match enemy {
        None => true,
        Some(actor) => {
            enemy_classname.as_deref() != Some(other_tesla)
                && (!host.is_player(actor) || !host.is_visible(monster))
        }
    };
    if tesla_area && other_enemy {
        if let Some(owner) = area.owner {
            target_tesla(host, state, monster, owner);
        }
        state.rogue.blocked = true;
        return AcceptsGround::RejectTeslaTarget;
    }
    AcceptsGround::RejectBadArea
}

/// `beforeKilled` (`combat.ts`): a dying medic cleans its patient.
pub fn before_killed(
    host: &mut dyn RogueCombatHost,
    state: &mut RogueCombatState,
    monster: ActorId,
) {
    if state.medic {
        cleanup_medic(host, state, monster);
    }
}

/// `beforeReact` (`combat.ts`): Tesla hits retarget (classic marks,
/// rerelease marks-or-coin), good guys refuse, anger/medic hold the
/// reaction, and the rerelease window stamps `reactToDamageTime`.
#[allow(clippy::too_many_arguments)]
pub fn before_react(
    host: &mut dyn RogueCombatHost,
    state: &mut RogueCombatState,
    monster: ActorId,
    attacker: ActorId,
    inflictor: Option<ActorId>,
    max_health: f64,
    rerelease: bool,
) -> BeforeReact {
    if let Some(inflictor) = inflictor {
        if host.classname(inflictor) == tesla_class(rerelease) {
            let marked = host.mark_tesla_area(monster, inflictor);
            if !rerelease {
                if marked {
                    target_tesla(host, state, monster, inflictor);
                }
            } else {
                let roll = host.rerelease_bit();
                let truthy = (roll & 1) != 0;
                let already_mine = host
                    .enemy(monster)
                    .and_then(|enemy| host.enemy_classname(enemy))
                    .as_deref()
                    == Some("tesla_mine");
                if (marked || truthy) && !already_mine {
                    target_tesla(host, state, monster, inflictor);
                }
            }
            return BeforeReact::TeslaHandled;
        }
    }
    if attacker == monster || Some(attacker) == host.enemy(monster) {
        return BeforeReact::FallThrough;
    }
    let good = is_good_guy(host.context_good_guy(monster), state.rogue.good_guy);
    if good {
        let attacker_good = host.entity_exists(attacker)
            && is_good_guy(
                host.context_good_guy(attacker),
                host.source_good_guy(attacker),
            );
        if host.is_player(attacker) || attacker_good {
            return BeforeReact::FallThrough;
        }
    }
    let percent = if max_health != 0.0 {
        host.health(monster) / max_health
    } else {
        0.0
    };
    if host.enemy(monster).is_some() && state.target_anger {
        if host.enemy(monster).is_some_and(|enemy| host.is_live(enemy)) && percent > ANGER_PCT {
            return BeforeReact::Handled;
        }
        state.target_anger = false;
    }
    if rerelease && state.rogue.react_to_damage_time > host.now() {
        return BeforeReact::Handled;
    }
    if host.enemy(monster).is_some() && state.medic {
        if host.enemy(monster).is_some_and(|enemy| host.is_live(enemy)) && percent > MEDIC_PCT {
            return BeforeReact::Handled;
        }
        cleanup_medic(host, state, monster);
    }
    if rerelease {
        let ms = host.rerelease_time_ms(REACT_MIN_MS, REACT_MAX_MS);
        state.rogue.react_to_damage_time = host.now() + ms as f64 / 1000.0;
    }
    BeforeReact::FallThrough
}

/// `rogueTargetAnger`: the target becomes a good guy, this monster
/// turns on it (`targetAnger = true`) and runs `foundTarget`.
pub fn rogue_target_anger(
    host: &mut dyn RogueCombatHost,
    state: &mut RogueCombatState,
    monster: ActorId,
    target: ActorId,
) {
    if !host.is_live(monster) || !host.is_live(target) {
        return;
    }
    host.set_good_guy(target, true);
    host.set_enemy(monster, Some(target));
    state.target_anger = true;
    host.found_target(monster);
}

/// `rogueTargetAnger` state write: mark the target's source row as a
/// good guy (the live-context row wins for reads via
/// [`is_good_guy`]).
pub fn mark_good_guy(state: &mut RogueMonsterState) {
    state.good_guy = true;
}

// ---------------------------------------------------------------------------
// Live dispatch layer (`Q2MonsterSourceCombatHooks`).
// ---------------------------------------------------------------------------

use crate::q2_missionpack_live_ai::content_actor;
use crate::q2_monster_director::Q2MonsterDirector;
use crate::q2_monster_types::{CombatRules, Q2MonsterSourceCombatHooks, SourceMoveOutcome};
use std::cell::{Ref, RefCell, RefMut};

/// Live `createRogueCombatHooks` dispatch object for one monster.
///
/// The TS factory returns a shared hooks object whose methods take the
/// per-monster `MonsterContext`; the Rust trait binds the context
/// instead (per-monster instance). Every trait method delegates to the
/// kernel above, so the decisions are the TS gates. The trait's
/// `&self` methods (`is_good_guy` / `recover_enemy` /
/// `accepts_ground_move`) mutate state and host, so both live behind
/// interior mutability; `actor` bridges to the content [`ActorId`] via
/// [`content_actor`], the same `u32 -> (slot, 0)` mapping the
/// missionpack live AI uses.
///
/// HOST REMAINDER (documented, not faked): `foundTarget` / `attack`
/// orchestration, `game.show` and `combat.setTraits` stay with the host
/// behind [`RogueCombatHost`]; the `setSourceCombatRules` registration
/// is the [`register_rogue_combat_hooks`] caller leg here. This struct
/// only decides.
pub struct RogueCombatHooks<H: RogueCombatHost> {
    /// Director actor id (`MonsterContext` entity).
    pub actor: u32,
    state: RefCell<RogueCombatState>,
    host: RefCell<H>,
    /// `entity.maxHealth` for the anger/medic percent gates.
    pub max_health: f64,
    /// `entity.lastAttack?.inflictor` for the Tesla gate.
    pub inflictor: Option<ActorId>,
    /// Edition flag (`game.options.edition === "rerelease"`).
    pub rerelease: bool,
}

impl<H: RogueCombatHost> RogueCombatHooks<H> {
    /// Director actor id this object is bound to.
    pub fn actor_id(&self) -> u32 {
        self.actor
    }

    /// Borrow the combat state. Drop the guard before calling a hook
    /// method (a live guard panics on the next borrow).
    pub fn state(&self) -> Ref<'_, RogueCombatState> {
        self.state.borrow()
    }

    /// Mutable combat-state seam (host writes `medic` / `targetAnger`
    /// / `oldEnemy` between hook calls).
    pub fn state_mut(&self) -> RefMut<'_, RogueCombatState> {
        self.state.borrow_mut()
    }

    /// Borrow the host. Drop the guard before calling a hook method.
    pub fn host(&self) -> Ref<'_, H> {
        self.host.borrow()
    }

    /// Mutable host seam.
    pub fn host_mut(&self) -> RefMut<'_, H> {
        self.host.borrow_mut()
    }

    fn monster(&self) -> ActorId {
        content_actor(self.actor)
    }
}

/// `createRogueCombatHooks` factory: bind one monster's state, host,
/// max health, inflictor and edition flag into the dispatch object.
///
/// TS `services` (`badAreaEntity` / `markTeslaArea`) are the
/// [`RogueCombatHost`] seams; the TS `monsters`/`source` context reads
/// are the `context_good_guy` / `state.rogue.good_guy` seams.
pub fn create_rogue_combat_hooks<H: RogueCombatHost>(
    actor: u32,
    state: RogueCombatState,
    host: H,
    max_health: f64,
    inflictor: Option<ActorId>,
    rerelease: bool,
) -> RogueCombatHooks<H> {
    RogueCombatHooks {
        actor,
        state: RefCell::new(state),
        host: RefCell::new(host),
        max_health,
        inflictor,
        rerelease,
    }
}

impl<H: RogueCombatHost> Q2MonsterSourceCombatHooks for RogueCombatHooks<H> {
    fn is_good_guy(&self) -> bool {
        is_good_guy(
            self.host.borrow().context_good_guy(self.monster()),
            self.state.borrow().rogue.good_guy,
        )
    }

    fn before_react(&mut self, attacker: u32) -> bool {
        let monster = self.monster();
        let mut host = self.host.borrow_mut();
        let mut state = self.state.borrow_mut();
        matches!(
            before_react(
                &mut *host,
                &mut state,
                monster,
                content_actor(attacker),
                self.inflictor,
                self.max_health,
                self.rerelease,
            ),
            BeforeReact::TeslaHandled | BeforeReact::Handled
        )
    }

    fn before_killed(&mut self) {
        let monster = self.monster();
        let mut host = self.host.borrow_mut();
        let mut state = self.state.borrow_mut();
        before_killed(&mut *host, &mut state, monster);
    }

    fn recover_enemy(&self) -> Option<u32> {
        let mut state = self.state.borrow_mut();
        // `content_actor` actors are `(slot, 0)`; the slot is the
        // director id, the same mapping as every other `u32` bridge.
        recover_enemy(&mut state.rogue, &|actor| self.host.borrow().health(actor))
            .map(|actor| actor.0 as u32)
    }

    fn before_move(&mut self, displacement: [f64; 3]) -> SourceMoveOutcome {
        let monster = self.monster();
        let mut host = self.host.borrow_mut();
        let mut state = self.state.borrow_mut();
        match before_move_with_edition(
            &mut *host,
            &mut state,
            monster,
            displacement,
            self.rerelease,
        ) {
            BeforeMove::Handled => SourceMoveOutcome::Handled,
            BeforeMove::Move { displacement } => SourceMoveOutcome::Move(displacement),
        }
    }

    fn accepts_ground_move(&self, origin: [f64; 3]) -> bool {
        let monster = self.monster();
        let mut host = self.host.borrow_mut();
        let mut state = self.state.borrow_mut();
        accepts_ground_move(&mut *host, &mut state, monster, origin, self.rerelease)
            == AcceptsGround::Accept
    }

    fn consume_blocked(&mut self) -> bool {
        let mut state = self.state.borrow_mut();
        consume_blocked(&mut state.rogue)
    }
}

// ---------------------------------------------------------------------------
// Registration + host adapter legs (`setSourceCombatRules` caller side).
// ---------------------------------------------------------------------------
//
// DIRECTOR-SIDE LEGS (already present in
// `crate::q2_monster_director::Q2MonsterDirector`; named here so the seam
// stays explicit):
// * storage: `source_combat_rules` + `source_combat_hooks`
//   (`Option<Box<dyn Q2MonsterSourceCombatHooks>>`);
// * setters: `set_source_combat_rules` / `with_source_combat_rules` /
//   `install_source_combat_rules` (+ `*_source_combat` aliases — TS
//   `setSourceCombatRules` forwards to `MonsterPerception`);
// * dispatch: `before_source_move`, `accepts_source_ground_move`,
//   `consume_source_blocked`, `source_combat_is_good_guy`,
//   `source_combat_before_react`, `source_combat_before_killed`,
//   `source_combat_recover_enemy` (TS `sourceCombatHooks?.<hook> ??`
//   null fallbacks).
// * HOST-OWNED REMAINDER (behind [`RogueCombatHost`]): `foundTarget` /
//   `attack` orchestration, `game.show`, `combat.setTraits`,
//   `services.badAreaEntity` / `markTeslaArea`, the shared
//   `rereleaseRandom` integer/window rolls, and the `Monsters` context
//   reads behind `isGoodGuy`.

/// Install rogue source-combat rules + hooks on the director
/// (`monsters.setSourceCombatRules("rogue", createRogueCombatHooks(...))`
/// in `Q2MissionPackMonsters::new`): the director boxes the
/// [`RogueCombatHooks`] as `Box<dyn Q2MonsterSourceCombatHooks>` and
/// dispatches `beforeMove` / `acceptsGroundMove` / `consumeBlocked` /
/// `beforeReact` / `beforeKilled` / `recoverEnemy` / `isGoodGuy`
/// through its `source_combat_hooks` slot.
pub fn register_rogue_combat_hooks<H: RogueCombatHost + 'static>(
    director: &mut Q2MonsterDirector,
    hooks: RogueCombatHooks<H>,
) {
    director.set_source_combat_rules(CombatRules::Rogue, Some(Box::new(hooks)));
}

/// Builder form of [`register_rogue_combat_hooks`].
pub fn with_rogue_combat_hooks<H: RogueCombatHost + 'static>(
    mut director: Q2MonsterDirector,
    hooks: RogueCombatHooks<H>,
) -> Q2MonsterDirector {
    director.set_source_combat_rules(CombatRules::Rogue, Some(Box::new(hooks)));
    director
}

/// Pack-selected install mirroring
/// `pack === "rogue" ? "rogue" : "base"` with
/// `pack === "rogue" ? createRogueCombatHooks(...) : null` from
/// `Q2MissionPackMonsters::new`: the rogue pack registers
/// [`CombatRules::Rogue`] with the hooks (or rogue rules with no hooks
/// when `hooks` is `None`, matching a null-hooks rogue install); any
/// other pack resets to [`CombatRules::Base`] with no hooks.
pub fn install_rogue_pack_combat_rules<H: RogueCombatHost + 'static>(
    director: &mut Q2MonsterDirector,
    is_rogue_pack: bool,
    hooks: Option<RogueCombatHooks<H>>,
) {
    if is_rogue_pack {
        let boxed: Option<Box<dyn Q2MonsterSourceCombatHooks>> =
            hooks.map(|hook| Box::new(hook) as Box<dyn Q2MonsterSourceCombatHooks>);
        director.set_source_combat_rules(CombatRules::Rogue, boxed);
    } else {
        director.set_source_combat_rules(CombatRules::Base, None);
    }
}

/// Adapter: a boxed [`RogueCombatHost`] is itself a [`RogueCombatHost`],
/// so a host stored as `Box<dyn RogueCombatHost>` can fill the `H` slot
/// of [`RogueCombatHooks`] (`RogueCombatHooks<Box<dyn RogueCombatHost>>`)
/// without erasing the typed host. Every seam forwards to the inner
/// host — including the defaulted `entity_exists` / `source_good_guy` /
/// `enemy_classname` gates, which a live host may answer differently
/// than the trait defaults; dropping them would recompute reads the
/// host owns.
impl RogueCombatHost for Box<dyn RogueCombatHost> {
    fn health(&self, actor: ActorId) -> f64 {
        self.as_ref().health(actor)
    }

    fn max_health(&self, actor: ActorId) -> f64 {
        self.as_ref().max_health(actor)
    }

    fn is_player(&self, actor: ActorId) -> bool {
        self.as_ref().is_player(actor)
    }

    fn is_live(&self, actor: ActorId) -> bool {
        self.as_ref().is_live(actor)
    }

    fn classname(&self, actor: ActorId) -> String {
        self.as_ref().classname(actor)
    }

    fn enemy(&self, actor: ActorId) -> Option<ActorId> {
        self.as_ref().enemy(actor)
    }

    fn set_enemy(&mut self, actor: ActorId, enemy: Option<ActorId>) {
        self.as_mut().set_enemy(actor, enemy);
    }

    fn goal(&self, actor: ActorId) -> Option<ActorId> {
        self.as_ref().goal(actor)
    }

    fn set_goal(&mut self, actor: ActorId, goal: Option<ActorId>) {
        self.as_mut().set_goal(actor, goal);
    }

    fn now(&self) -> f64 {
        self.as_ref().now()
    }

    fn rerelease_bit(&mut self) -> i32 {
        self.as_mut().rerelease_bit()
    }

    fn rerelease_time_ms(&mut self, min: i64, max: i64) -> i64 {
        self.as_mut().rerelease_time_ms(min, max)
    }

    fn bad_area_entity(&self, actor: ActorId) -> Option<RogueBadArea> {
        self.as_ref().bad_area_entity(actor)
    }

    fn bad_area_entity_at(&self, actor: ActorId, origin: Vec3) -> Option<RogueBadArea> {
        self.as_ref().bad_area_entity_at(actor, origin)
    }

    fn mark_tesla_area(&self, actor: ActorId, tesla: ActorId) -> bool {
        self.as_ref().mark_tesla_area(actor, tesla)
    }

    fn body_origin(&self, actor: ActorId) -> Vec3 {
        self.as_ref().body_origin(actor)
    }

    fn body_angles(&self, actor: ActorId) -> Vec3 {
        self.as_ref().body_angles(actor)
    }

    fn is_visible(&self, monster: ActorId) -> bool {
        self.as_ref().is_visible(monster)
    }

    fn context_good_guy(&self, actor: ActorId) -> Option<bool> {
        self.as_ref().context_good_guy(actor)
    }

    fn found_target(&mut self, actor: ActorId) {
        self.as_mut().found_target(actor);
    }

    fn attack(&mut self, actor: ActorId) {
        self.as_mut().attack(actor);
    }

    fn set_can_take_damage(&mut self, actor: ActorId, can: bool) {
        self.as_mut().set_can_take_damage(actor, can);
    }

    fn clear_healer(&mut self, actor: ActorId) {
        self.as_mut().clear_healer(actor);
    }

    fn set_resurrecting(&mut self, actor: ActorId, resurrecting: bool) {
        self.as_mut().set_resurrecting(actor, resurrecting);
    }

    fn show_heal_effects(&mut self, actor: ActorId, resurrecting: bool) {
        self.as_mut().show_heal_effects(actor, resurrecting);
    }

    fn entity_exists(&self, actor: ActorId) -> bool {
        self.as_ref().entity_exists(actor)
    }

    fn source_good_guy(&self, actor: ActorId) -> bool {
        self.as_ref().source_good_guy(actor)
    }

    fn set_good_guy(&mut self, actor: ActorId, good: bool) {
        self.as_mut().set_good_guy(actor, good);
    }

    fn enemy_classname(&self, actor: ActorId) -> Option<String> {
        self.as_ref().enemy_classname(actor)
    }
}
