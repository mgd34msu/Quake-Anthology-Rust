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

/// Effects bit for resurrecting entities.
pub const EFFECT_RESURRECTING: i32 = 256;

/// Render flag bits for resurrecting entities.
pub const RENDER_FLAGS_RESURRECT: i32 = 1024 | 2048 | 4096;

/// Tesla class names by edition.
pub fn tesla_class(rerelease: bool) -> &'static str {
    if rerelease { "tesla_mine" } else { "tesla" }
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

use crate::q2_missionpack_state::{ActorId, RogueMonsterState};
pub use crate::q2_missionpack_state::Vec3;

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
#[derive(Clone, Debug, PartialEq)]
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

impl Default for RogueCombatState {
    fn default() -> Self {
        RogueCombatState {
            rogue: RogueMonsterState::default(),
            medic: false,
            target_anger: false,
            old_enemy: None,
            has_ranged_attack: false,
            can_take_damage: false,
            resurrecting: false,
        }
    }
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
pub fn cleanup_heal_target(
    host: &mut dyn RogueCombatHost,
    patient: ActorId,
) {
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
    if host.enemy(monster).is_some_and(|enemy| host.is_player(enemy)) {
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
        let enemy_classname = host.enemy(monster).and_then(|enemy| host.enemy_classname(enemy));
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
        if let Some(old_enemy) = state.old_enemy.take() {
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
        let enemy_classname = host.enemy(monster).and_then(|enemy| host.enemy_classname(enemy));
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
        if let Some(old_enemy) = state.old_enemy.take() {
            host.set_enemy(monster, Some(old_enemy));
            host.set_goal(monster, Some(old_enemy));
            host.found_target(monster);
            return BeforeMove::Handled;
        }
    }
    BeforeMove::Move { displacement }
}

/// `acceptsGroundMove` (`combat.ts`): dead or already-bad-area moves
/// pass; a Tesla-owned area rejects the move and retargets.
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
            enemy_classname.as_deref() != Some(other_tesla) && (!host.is_player(actor) || !host.is_visible(monster))
        }
    };
    if tesla_area && other_enemy {
        if let Some(owner) = area.owner {
            target_tesla(host, state, monster, owner);
        }
        state.rogue.blocked = true;
        return AcceptsGround::RejectTeslaTarget;
    }
    AcceptsGround::Accept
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
                let already_mine = host.enemy_classname(host.enemy(monster).unwrap_or(monster)).as_deref() == Some("tesla_mine");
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
            && is_good_guy(host.context_good_guy(attacker), host.source_good_guy(attacker));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heal_effects() {
        assert_eq!(tesla_class(true), "tesla_mine");
        assert_eq!(tesla_class(false), "tesla");
        let mut entity = EntityEffects { effects: 0, render_flags: 0 };
        rogue_heal_effects(&mut entity, true);
        assert_eq!(entity.effects, 256);
        assert_eq!(entity.render_flags, 1024);
        rogue_heal_effects(&mut entity, false);
        assert_eq!(entity.effects, 0);
        assert_eq!(entity.render_flags, 0);
    }
}
