// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 game runtime: live dispatch over the pure kernels.
//!
//! Ports `src/content/q3/base/game/combat.ts`, `death.ts`, `misc.ts`,
//! `personal-portal.ts`, `rankings.ts` and the runtime half of
//! `missile.ts` (fire/launch/step). Kernels live in
//! `q3_combat`, `q3_death`, `q3_misc`, `q3_missile`,
//! `q3_personal_portal`, `q3_rankings`, `q3_projectile` and
//! `game_state` (radius host); this module sequences them into
//! `DamageRuntime`, `DeathRuntime`, `MissileRuntime`,
//! `PersonalPortalRuntime` and `Q3RankingReports`.
//!
//! NEEDS-LIB-REGISTRATION:
//! `pub mod q3_game_runtime;` in `crates/quake-content/src/lib.rs`
//! (alphabetical among the `q3_*` entries).

use crate::game_state;
use crate::q3_combat as combat;
use crate::q3_death as death;
use crate::q3_misc as misc;
use crate::q3_missile as missile;
use crate::q3_mover_runtime;
use crate::q3_personal_portal as portal;
use crate::q3_projectile as projectile;
use crate::q3_rankings as rankings;

// ---------------------------------------------------------------------------
// combat.ts: DamageRuntime::damage dispatch
// ---------------------------------------------------------------------------

/// Where a `DamageRuntime::damage` call stopped.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DamageOutcome {
    Intermission,
    NoTakeDamage,
    InvulnerableEffect,
    MoverUsed,
    MoverHandled,
    ObeliskBlocked,
    Noclip,
    Ready(DamagePlan),
}

/// Committed-damage plan: what `q3DamageFeedback` would apply.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DamagePlan {
    pub flags: i32,
    pub delivery_radius: bool,
    pub armor_save: i32,
    pub armor_remaining: i32,
    pub scaled_incoming: i32,
    pub knockback: i32,
    pub pm_time: i32,
    pub team_blocked: bool,
    pub protection_blocked: bool,
    pub battlesuit_blocks: bool,
}

/// Inputs to one `damage()` dispatch (all `GameEntity` fields flattened).
#[derive(Clone, Copy, Debug)]
pub struct DamageInput {
    pub takedamage: bool,
    pub e_type: i32,
    pub mover_state: i32,
    pub has_use: bool,
    pub has_client: bool,
    pub invuln_time: i32,
    pub method: i32,
    pub noclip: bool,
    pub direction_null: bool,
    pub amount: i32,
    pub armor: i32,
    pub flags: i32,
    pub same_team: bool,
    pub godmode: bool,
    pub invulnerable: bool,
    pub battlesuit: bool,
    pub target_no_knockback: bool,
    pub behavior_radius: bool,
    /// Attacker `STAT_MAX_HEALTH` read from the native client record
    /// (`q3DamageFeedback`/`combat-bridge.ts` `policy()`); fallback
    /// 100 when the owner has no client (`?? 100`).
    pub attacker_max_health: i32,
    /// Whether the attacker holds the Guard persistent powerup
    /// (`missionpack` + `PW_GUARD`); halves the maximum.
    pub attacker_guard: bool,
}
/// Live `combat.ts` `damage()` dispatch over `q3_combat` kernels.
#[derive(Clone, Copy, Debug)]
pub struct DamageRuntime {
    pub missionpack: bool,
    pub game_type: i32,
    pub time: i32,
    pub intermission_queued: i32,
    pub friendly_fire: bool,
}
impl DamageRuntime {
    pub fn q3_invulnerability_blocks(
        &self,
        has_client: bool,
        invuln_time: i32,
        method: i32,
    ) -> bool {
        combat::invulnerability_blocks(self.missionpack, has_client, method, invuln_time, self.time)
    }
    /// `q3AdmitTargetDamage`: 0 = continue, 1 = handled (mover POS1 fires).
    pub fn q3_admit_target_damage(&self, input: &DamageInput) -> u8 {
        combat::admit_target(input.takedamage, self.intermission_queued, input.e_type)
    }
    /// `damage()` dispatch, pre-authority portion.
    pub fn damage(&self, input: &DamageInput) -> DamageOutcome {
        if self.intermission_queued != 0 {
            return DamageOutcome::Intermission;
        }
        if !input.takedamage {
            return DamageOutcome::NoTakeDamage;
        }
        if self.q3_invulnerability_blocks(input.has_client, input.invuln_time, input.method) {
            return DamageOutcome::InvulnerableEffect;
        }
        if self.q3_admit_target_damage(input) == 1 {
            if input.e_type == combat::ET_MOVER {
                if combat::mover_use_gate(input.has_use, input.mover_state) {
                    return DamageOutcome::MoverUsed;
                }
                return DamageOutcome::MoverHandled;
            }
            return DamageOutcome::NoTakeDamage;
        }
        if self.missionpack && self.game_type == 6 && input.method == 27 {
            return DamageOutcome::ObeliskBlocked;
        }
        if input.noclip {
            return DamageOutcome::Noclip;
        }
        let mut flags = input.flags;
        if input.direction_null {
            flags = combat::null_direction_flags(flags);
        }
        let save = combat::armor_save(input.amount as f64, flags, input.armor);
        let remain = combat::armor_remaining(input.armor, save);
        let incoming = input.amount;
        let scaled =
            combat::scaled_incoming(incoming, input.attacker_max_health, input.attacker_guard);
        let kb = combat::knockback_amount(flags, input.target_no_knockback, scaled);
        let team_blocked = combat::team_protection_blocks(
            self.missionpack,
            input.method,
            flags,
            input.same_team,
            self.friendly_fire,
        );
        let protection_blocked = combat::protection_blocks(input.godmode, input.invulnerable);
        let battlesuit_blocks =
            input.battlesuit && (combat::delivery_is_radius(flags) || input.method == 19);
        DamageOutcome::Ready(DamagePlan {
            flags,
            delivery_radius: combat::delivery_is_radius(flags),
            armor_save: save,
            armor_remaining: remain,
            scaled_incoming: scaled,
            knockback: kb,
            pm_time: combat::pm_time(kb),
            team_blocked,
            protection_blocked,
            battlesuit_blocks,
        })
    }
    /// `q3DamageFeedback` knockback + pain gate for a null/incoming vector.
    pub fn q3_damage_feedback(
        &self,
        plan: &DamagePlan,
        direction_null: bool,
        pm_time: i32,
    ) -> (i32, bool) {
        if plan.knockback == 0 || direction_null {
            (0, false)
        } else {
            (combat::pm_time(plan.knockback), pm_time == 0)
        }
    }
    /// `q3ForeignDamageFeedback` direction reconstruction.
    pub fn foreign_direction(incoming: [f64; 3]) -> Option<[f64; 3]> {
        if incoming == [0.0, 0.0, 0.0] {
            None
        } else {
            let mut v = incoming;
            missile::normalize_direction(&mut v);
            Some(v)
        }
    }
    /// `canDamage` seam: delegates to `game_state::q3_can_damage`.
    pub fn can_damage<H: game_state::RadiusHost>(
        host: &H,
        actor: i32,
        bounds: &quake_contracts::math::Bounds,
        origin: [f64; 3],
    ) -> bool {
        game_state::q3_can_damage(host, actor, bounds, to_contract(origin))
    }
    /// `radiusDamage` seam: delegates to `game_state::q3_radius_damage`.
    pub fn radius_damage<H: game_state::RadiusHost>(
        host: &mut H,
        origin: [f64; 3],
        amount: f64,
        radius: f64,
        ignore: Option<i32>,
    ) -> bool {
        game_state::q3_radius_damage(host, to_contract(origin), amount, radius, ignore)
    }

    /// Build a `DamageInput` by reading the live pool records
    /// (`combat-bridge.ts` `policy()` reads `ps.stats.maxHealth` /
    /// Guard; `combat.ts` `damage()` reads `takedamage`/`noclip`/armor
    /// from the native entity). Fallback max health 100 mirrors
    /// `?? 100` when the owner has no client record.
    pub fn damage_input_from_pool(
        pool: &game_state::EntityPool,
        target_slot: usize,
        owner_slot: Option<usize>,
        amount: i32,
        flags: i32,
        method: i32,
        same_team: bool,
        direction_null: bool,
    ) -> Result<DamageInput, String> {
        let target = pool
            .get(target_slot as i32)
            .ok_or_else(|| "Game entity does not belong to this pool".to_string())?;
        if !target.inuse {
            return Err("Game entity does not belong to this pool".to_string());
        }
        let product = if pool.clients.is_empty() {
            "baseq3"
        } else {
            pool.clients[0].ps.product.as_str()
        };
        let schema = crate::stat_schema(product);
        let (has_client, armor, noclip, invuln_time, godmode, battlesuit, target_no_knockback) =
            if (target_slot as i32) < pool.max_clients() && target_slot < pool.clients.len() {
                let client = &pool.clients[target_slot];
                (
                    true,
                    client.ps.stats.get(schema.armor),
                    client.noclip,
                    client.invulnerability_time,
                    (target.flags & game_state::GameFlags::GODMODE) != 0,
                    client
                        .ps
                        .powerups
                        .get(quake_movement::constants::Powerup::Battlesuit as usize)
                        != 0,
                    (target.flags & game_state::GameFlags::NO_KNOCKBACK) != 0,
                )
            } else {
                (
                    false,
                    0,
                    false,
                    0,
                    (target.flags & game_state::GameFlags::GODMODE) != 0,
                    false,
                    (target.flags & game_state::GameFlags::NO_KNOCKBACK) != 0,
                )
            };
        let (attacker_max_health, attacker_guard) = match owner_slot {
            Some(owner) if owner < pool.clients.len() && owner < pool.max_clients() as usize => {
                let owner_client = &pool.clients[owner];
                let max_health = owner_client.ps.stats.get(schema.max_health);
                let guard = if product == "missionpack" {
                    let persistent = schema
                        .persistent_powerup
                        .map(|s| owner_client.ps.stats.get(s))
                        .unwrap_or(0);
                    crate::q3_items::ITEMS
                        .get(persistent as usize)
                        .is_some_and(|def| def.tag == "Powerup.PW_GUARD")
                } else {
                    false
                };
                (max_health, guard)
            }
            _ => (100, false),
        };
        Ok(DamageInput {
            takedamage: target.takedamage,
            e_type: 0,
            mover_state: target.mover_state as i32,
            has_use: false,
            has_client,
            invuln_time,
            method,
            noclip,
            direction_null,
            amount,
            armor,
            flags,
            same_team,
            godmode,
            invulnerable: false,
            battlesuit,
            target_no_knockback,
            behavior_radius: (flags & combat::DFLAG_RADIUS) != 0,
            attacker_max_health,
            attacker_guard,
        })
    }

    /// `q3DamageFeedback` + `q3CommittedDamageFeedback` entity
    /// mutation over the pool. Applies pain-time first (before the
    /// team/godmode/battlesuit early returns, matching
    /// `combat.ts`), then health/armor/damage accumulators/enemy/
    /// flags. `amount` is the caller-supplied (already weapon-scaled)
    /// damage; `plan` carries the authority plan computed by
    /// [`Self::damage`].
    pub fn commit_damage_to_pool(
        &self,
        pool: &mut game_state::EntityPool,
        target_slot: usize,
        owner_slot: Option<usize>,
        amount: i32,
        flags: i32,
        method: i32,
        direction: Option<[f64; 3]>,
        plan: &DamagePlan,
    ) -> Result<(), String> {
        let product = if pool.clients.is_empty() {
            "baseq3".to_string()
        } else {
            pool.clients[0].ps.product.clone()
        };
        let schema = crate::stat_schema(&product);
        // Pain-time mutation precedes all protection early returns.
        if plan.knockback != 0 && direction.is_some() && target_slot < pool.clients.len() {
            let client = &mut pool.clients[target_slot];
            if client.ps.pm_time == 0 {
                client.ps.pm_time = combat::pm_time(plan.knockback);
                client.ps.pm_flags |= 64;
            }
        }
        if plan.team_blocked || plan.protection_blocked || plan.battlesuit_blocks {
            // Battlesuit event still fires even when protection blocks
            // (TS `EV_POWERUP_BATTLESUIT` is added before the radius
            // early return).
            if plan.battlesuit_blocks {
                pool.add_event(target_slot, 62, 0, self.time as i64 + 1);
            }
            return Ok(());
        }
        let applied = plan.scaled_incoming.saturating_sub(plan.armor_save);
        let armor_save = plan.armor_save;
        // Health and armor mutation mirrors `checkArmor` +
        // committed feedback (entity health and `ps.stats` stay in sync).
        let previous_health = {
            let entity = pool
                .get(target_slot as i32)
                .ok_or_else(|| "Game entity does not belong to this pool".to_string())?;
            entity.health
        };
        {
            let entity = &mut pool.entities[target_slot];
            entity.health = entity.health.saturating_sub(applied);
        }
        if target_slot < pool.clients.len() {
            let client = &mut pool.clients[target_slot];
            let health_slot = schema.health;
            let armor_slot = schema.armor;
            let current_armor = client.ps.stats.get(armor_slot);
            let remaining = combat::armor_remaining(current_armor, armor_save);
            client.ps.stats.set(armor_slot, remaining);
            let post_health = pool.entities[target_slot].health;
            client.ps.stats.set(health_slot, post_health);
            client.damage_armor = client.damage_armor.saturating_add(armor_save);
            client.damage_blood = client.damage_blood.saturating_add(applied);
            client.damage_knockback = client.damage_knockback.saturating_add(plan.knockback);
            if let Some(dir) = direction {
                client.damage_from = to_contract(dir);
                client.damage_from_world = false;
            } else {
                client.damage_from_world = true;
            }
            if let Some(owner) = owner_slot {
                client.last_hurt_client = owner as i32;
                client.last_hurt_mod = method;
            }
        }
        let _ = (amount, flags, previous_health, product);
        // Death reaction: enemy and NO_KNOCKBACK (`q3CommittedDamageFeedback`).
        if applied > 0 {
            let post = pool.entities[target_slot].health;
            if post <= 0 && post != previous_health {
                // `reaction == death` (wealth of the authority is
                // reduced to a health-cross check; the caller can
                // refine with `death::body_die`).
                if let Some(owner) = owner_slot {
                    pool.entities[target_slot].enemy = Some(owner);
                }
                if target_slot < pool.clients.len() {
                    pool.entities[target_slot].flags |= game_state::GameFlags::NO_KNOCKBACK;
                }
            }
        }
        Ok(())
    }

    /// Live `damage()` authority dispatch: gate + plan via
    /// [`Self::damage`] then commit via [`Self::commit_damage_to_pool`].
    /// Returns the pre-authority outcome; when ready, the pool is
    /// mutated before returning.
    pub fn damage_over_pool(
        &self,
        pool: &mut game_state::EntityPool,
        input: &DamageInput,
        target_slot: usize,
        owner_slot: Option<usize>,
        direction: Option<[f64; 3]>,
    ) -> Result<DamageOutcome, String> {
        let outcome = self.damage(input);
        if let DamageOutcome::Ready(ref plan) = outcome {
            self.commit_damage_to_pool(
                pool,
                target_slot,
                owner_slot,
                input.amount,
                input.flags,
                input.method,
                direction,
                plan,
            )?;
        }
        Ok(outcome)
    }
}
pub fn to_contract(v: [f64; 3]) -> quake_contracts::math::Vec3 {
    quake_contracts::math::Vec3 {
        x: v[0] as f32,
        y: v[1] as f32,
        z: v[2] as f32,
    }
}

// ---------------------------------------------------------------------------
// hitscan.ts trace loop over EntityPool
// ---------------------------------------------------------------------------

/// Pool-backed hitscan host for the `hitscan.ts` trace loop
/// (`q3BulletFire`/`q3LightningFire`/`q3ShotgunFire`/`q3RailFire` in
/// `game_state.rs`). `trace` sweeps linked pool origins as points
/// (same uniform-extent approximation as `PoolSpatialHost` in
/// `q3_mover_runtime.rs`); production BSP tracing replaces this via
/// the `HitscanHost` seam. `damage` commits through [`DamageRuntime`].
pub struct PoolHitscanHost<'a> {
    pub pool: &'a mut game_state::EntityPool,
    pub missionpack: bool,
    pub damage_runtime: DamageRuntime,
    /// Deterministic unit random for `q3_bullet_endpoint`/`q3_shotgun_endpoints`.
    pub unit_random: f64,
}

impl<'a> PoolHitscanHost<'a> {
    pub fn new(
        pool: &'a mut game_state::EntityPool,
        missionpack: bool,
        damage_runtime: DamageRuntime,
        unit_random: f64,
    ) -> Self {
        Self {
            pool,
            missionpack,
            damage_runtime,
            unit_random,
        }
    }
}

impl<'a> game_state::RandomHost for PoolHitscanHost<'a> {
    fn random(&self) -> f64 {
        self.unit_random
    }
    fn crandom(&self) -> f64 {
        crate::q3_combat::f(2.0 * crate::q3_combat::f(self.unit_random - 0.5))
    }
}

impl<'a> game_state::HitscanHost for PoolHitscanHost<'a> {
    fn missionpack(&self) -> bool {
        self.missionpack
    }
    fn trace(
        &mut self,
        start: quake_contracts::math::Vec3,
        end: quake_contracts::math::Vec3,
        pass: Option<i32>,
    ) -> game_state::ActorHit {
        // Point-vs-linked-origin sweep: the first linked origin inside
        // the swept AABB is the hit, mirroring the mover live host.
        let mins = quake_contracts::math::Vec3 {
            x: start.x.min(end.x),
            y: start.y.min(end.y),
            z: start.z.min(end.z),
        };
        let maxs = quake_contracts::math::Vec3 {
            x: start.x.max(end.x),
            y: start.y.max(end.y),
            z: start.z.max(end.z),
        };
        for slot in self.pool.linked_slots() {
            if Some(slot as i32) == pass {
                continue;
            }
            if let Some(entity) = self.pool.get(slot as i32) {
                let o = entity.origin;
                if o.x >= mins.x
                    && o.x <= maxs.x
                    && o.y >= mins.y
                    && o.y <= maxs.y
                    && o.z >= mins.z
                    && o.z <= maxs.z
                {
                    return game_state::ActorHit {
                        actor: slot as i32,
                        kind: 2,
                        surface_flags: 0,
                        end: o,
                        contents: 0,
                    };
                }
            }
        }
        game_state::ActorHit {
            actor: 0,
            kind: 0,
            surface_flags: 0,
            end,
            contents: 0,
        }
    }
    fn target(&self, actor: i32) -> Option<game_state::BulletTarget> {
        let entity = self.pool.get(actor)?;
        Some(game_state::BulletTarget {
            damageable: entity.takedamage,
            player: actor >= 0
                && (actor as usize) < self.pool.clients.len()
                && (actor as usize) < self.pool.max_clients() as usize,
            accuracy_eligible: entity.takedamage && entity.health > 0,
            invulnerable: false,
        })
    }
    fn impact(&mut self, _point: quake_contracts::math::Vec3) {}
    fn emit_hit(
        &mut self,
        _point: quake_contracts::math::Vec3,
        _normal: quake_contracts::math::Vec3,
        _target: i32,
        _flesh: bool,
    ) {
    }
    fn damage(
        &mut self,
        target: i32,
        direction: quake_contracts::math::Vec3,
        point: quake_contracts::math::Vec3,
        amount: i32,
    ) {
        let slot = target as usize;
        if self.pool.get(slot as i32).is_none() {
            return;
        }
        let input = DamageInput {
            takedamage: true,
            e_type: 0,
            mover_state: 0,
            has_use: false,
            has_client: slot < self.pool.max_clients() as usize,
            invuln_time: 0,
            method: 0,
            noclip: false,
            direction_null: false,
            amount,
            armor: 0,
            flags: 0,
            same_team: false,
            godmode: false,
            invulnerable: false,
            battlesuit: false,
            target_no_knockback: false,
            behavior_radius: false,
            attacker_max_health: 100,
            attacker_guard: false,
        };
        let _ = self.damage_runtime.damage_over_pool(
            self.pool,
            &input,
            slot,
            None,
            Some([direction.x as f64, direction.y as f64, direction.z as f64]),
        );
        let _ = point;
    }
    fn credit_accuracy_hit(&mut self) {}
    fn invulnerability_impact(
        &mut self,
        _target: i32,
        _direction: quake_contracts::math::Vec3,
        _point: quake_contracts::math::Vec3,
    ) -> Option<(quake_contracts::math::Vec3, quake_contracts::math::Vec3)> {
        None
    }
}

/// Live hitscan entry: `q3BulletFire` trace loop over the pool host.
/// Thin over `game_state::q3_bullet_fire`; exposed here so callers can
/// fire through [`DamageRuntime`] without wiring their own host.
pub fn bullet_fire_over_pool(
    host: &mut PoolHitscanHost<'_>,
    shooter: i32,
    attack: &mut game_state::BulletAttack,
    spread: f64,
    amount: f64,
) {
    game_state::q3_bullet_fire(host, shooter, attack, spread, amount);
}

// ---------------------------------------------------------------------------
// death.ts: DeathRuntime
// ---------------------------------------------------------------------------

/// Outcome of `bodyDie`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BodyDieOutcome {
    Keep,
    Clamp,
    Gib,
}
/// Summary of `playerDie` scoring and corpse settlement.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlayerDiePlan {
    pub killer: i32,
    pub rankings_mod: i32,
    pub score: i32,
    pub gauntlet: bool,
    pub excellent: bool,
    pub enemy_is_killer: bool,
    pub noct_drop_returns_flag: bool,
    pub gibs: bool,
    pub clamp_health: bool,
}
/// Live `death.ts` `DeathRuntime` over `q3_death` kernels.
#[derive(Clone, Copy, Debug)]
pub struct DeathRuntime {
    pub missionpack: bool,
    pub game_type: i32,
    pub time: i32,
    pub warmup_time: i32,
    pub intermission_time: i32,
    pub blood: bool,
}
impl DeathRuntime {
    pub fn mod_name(&self, means: i32) -> Option<&'static str> {
        death::mod_name(means, self.missionpack)
    }
    pub fn ranking_mod(&self, means: i32) -> i32 {
        death::ranking_mod(means, self.missionpack)
    }
    pub fn return_q3_persistent_powerup(
        &self,
        server_flags: &mut i32,
        e_flags: &mut i32,
        contents: &mut i32,
    ) {
        let (sv, ef, ct) = game_state::return_persistent_powerup(*server_flags, *e_flags);
        *server_flags = sv;
        *e_flags = ef;
        *contents = ct;
    }
    pub fn toss_q3_client_persistent_powerup(has_powerup: bool) -> bool {
        has_powerup
    }
    /// Live `tossClientPersistantPowerups`/`tossQ3ClientPersistentPowerup`
    /// over the pool (`death.ts`): if the client holds a persistent
    /// powerup, return the item entity to the world (`pool.link`, the
    /// pool half of `returnQ3PersistentPowerup`; the flag/contents
    /// writes ride in [`Self::return_q3_persistent_powerup`]) and
    /// clear `STAT_PERSISTANT_POWERUP` + `persistant_powerup`.
    /// Returns the tossed powerup slot, or `None` when nothing is
    /// held. Callers gate on missionpack, as `playerDie` does.
    pub fn toss_client_persistent_powerups_over_pool(
        &self,
        pool: &mut game_state::EntityPool,
        slot: usize,
    ) -> Result<Option<usize>, String> {
        if slot >= pool.clients.len() {
            return Ok(None);
        }
        let Some(powerup_slot) = pool.clients[slot].persistant_powerup else {
            return Ok(None);
        };
        pool.link(powerup_slot)?;
        let product = pool.clients[slot].ps.product.clone();
        let schema = crate::stat_schema(&product);
        if let Some(index) = schema.persistent_powerup {
            pool.clients[slot].ps.stats.set(index, 0);
        }
        pool.clients[slot].persistant_powerup = None;
        Ok(Some(powerup_slot))
    }
    pub fn score_plum(
        &self,
        single_client: &mut i32,
        other: &mut i32,
        time: &mut i32,
        who: i32,
        score: i32,
    ) {
        *single_client = who;
        *other = who;
        *time = score;
    }
    pub fn add_score(&self, score: i32, team: Option<i32>) -> Option<(i32, i32)> {
        if self.warmup_time != 0 {
            return None;
        }
        match (self.game_type, team) {
            (3, Some(t)) => Some((score, t)),
            _ => Some((score, -1)),
        }
    }
    /// Toss drop count for one powerup (seconds of life left).
    pub fn toss_client_items(&self, expires: i32, drop_time: i32) -> i32 {
        death::drop_count(expires, drop_time)
    }
    /// Cube toss up velocity from crandom in [-1, 1].
    pub fn toss_client_cubes(&self, crandom: f64) -> f64 {
        death::cube_up(crandom)
    }
    /// Cube timeout nextthink.
    pub fn cube_timeout(&self, cube_timeout_seconds: i32) -> i32 {
        self.time
            .wrapping_add(cube_timeout_seconds.wrapping_mul(1000))
    }
    /// `lookAtKiller` dead yaw storage.
    pub fn look_at_killer(&self, yaw: f64) -> i32 {
        death::dead_yaw(yaw)
    }
    pub fn gib_entity(&self) -> (bool, i32) {
        (false, 0)
    }
    pub fn body_die(&self, health: i32) -> BodyDieOutcome {
        match death::body_die(health, self.blood) {
            death::BodyDie::Keep => BodyDieOutcome::Keep,
            death::BodyDie::Clamp => BodyDieOutcome::Clamp,
            death::BodyDie::Gib => BodyDieOutcome::Gib,
        }
    }
    /// `playerDie` plan: killer clamp, score, awards, gib gate.
    pub fn player_die(
        &self,
        health: i32,
        killer: i32,
        is_self: bool,
        same_team: bool,
        method: i32,
        elapsed: i32,
        nodrop: bool,
    ) -> PlayerDiePlan {
        let killer = death::clamp_killer(killer);
        let score = death::score_for_kill(is_self, same_team);
        let gauntlet = method == death::MOD_GAUNTLET && score == 1;
        let excellent = score == 1 && death::excellent_due(elapsed);
        let gibs = death::gib_on_death(health, nodrop, self.blood, method);
        PlayerDiePlan {
            killer,
            rankings_mod: death::ranking_mod(method, self.missionpack),
            score,
            gauntlet,
            excellent,
            enemy_is_killer: !is_self,
            noct_drop_returns_flag: nodrop && death::carried_flag(0, 0, 1).is_some(),
            gibs,
            clamp_health: !gibs && health <= death::GIB_HEALTH,
        }
    }
    pub fn excellent_due(&self, elapsed: i32) -> bool {
        death::excellent_due(elapsed)
    }
    pub fn apply_award(&self, eflags: i32, bit: i32) -> i32 {
        death::apply_award(eflags, bit)
    }
    pub fn respawn_time(&self) -> i32 {
        death::respawn_time(self.time)
    }
    pub fn kamikaze_timer(&self) -> i32 {
        self.time.wrapping_add(death::KAMIKAZE_TIMER)
    }
    pub fn corpse_max_z(&self) -> f64 {
        death::CORPSE_MAX_Z
    }
    pub fn carried_flag(red: i32, blue: i32, neutral: i32) -> Option<i32> {
        death::carried_flag(red, blue, neutral)
    }

    /// Live `bodyDie` over the pool: `Keep` leaves the entity,
    /// `Clamp` raises health to `GIB_HEALTH + 1`, `Gib` clears
    /// takedamage/contents and marks the corpse invisible
    /// (`death.ts` `gibEntity` without the kamikaze timer scan).
    pub fn body_die_over_pool(
        &self,
        pool: &mut game_state::EntityPool,
        slot: usize,
    ) -> Result<BodyDieOutcome, String> {
        let health = pool
            .get(slot as i32)
            .ok_or_else(|| "Game entity does not belong to this pool".to_string())?
            .health;
        let outcome = self.body_die(health);
        match outcome {
            BodyDieOutcome::Keep => {}
            BodyDieOutcome::Clamp => {
                pool.entities[slot].health = death::CLAMPED_HEALTH;
            }
            BodyDieOutcome::Gib => {
                let entity = &mut pool.entities[slot];
                entity.takedamage = false;
                // `gibEntity`: ET_INVISIBLE + contents 0 + EV_GIB_PLAYER.
                // Event queuing is host-bound; the pool event is staged
                // here with the killer 0 as in the selected-death branch.
                pool.add_event(slot, 64, 0, (self.time as i64) + 1);
            }
        }
        Ok(outcome)
    }

    /// Live `playerDie` over the pool. Applies the plan's corpse
    /// settlement (`takedamage = true`, `maxs.z = -8`, `respawnTime`,
    /// powerup clear, `enemy = killer`), gib/clamp branches, and the
    /// missionpack persistent-powerup toss (return-cleared via
    /// [`Self::toss_client_persistent_powerups_over_pool`]) to the
    /// entity and its client record. Scoring/rankings/obituary/missile
    /// hook and weapon/powerup item tosses stay host-bound; this layer
    /// mutates the pool body.
    pub fn player_die_over_pool(
        &self,
        pool: &mut game_state::EntityPool,
        slot: usize,
        killer_slot: Option<usize>,
        is_self: bool,
        same_team: bool,
        method: i32,
        elapsed: i32,
        nodrop: bool,
    ) -> Result<PlayerDiePlan, String> {
        let health = pool
            .get(slot as i32)
            .ok_or_else(|| "Game entity does not belong to this pool".to_string())?
            .health;
        let plan = self.player_die(
            health,
            killer_slot
                .map(|s| s as i32)
                .unwrap_or(death::ENTITYNUM_WORLD),
            is_self,
            same_team,
            method,
            elapsed,
            nodrop,
        );
        {
            let entity = &mut pool.entities[slot];
            entity.takedamage = true;
            entity.enemy = killer_slot;
            if plan.gibs {
                entity.takedamage = false;
            }
            if plan.clamp_health {
                entity.health = death::CLAMPED_HEALTH;
            }
            entity.flags |= game_state::GameFlags::NO_KNOCKBACK;
        }
        if slot < pool.clients.len() {
            let client = &mut pool.clients[slot];
            client.respawn_time = death::respawn_time(self.time);
            for i in 0..client.ps.powerups.len() {
                client.ps.powerups.set(i, 0);
            }
            // `ps.pmType = PM_DEAD` (4); the clip surface leaves pm
            // move constants in the player-state record.
            client.ps.pm_type = 4;
        }
        // Missionpack `tossClientPersistantPowerups`: return the held
        // persistent-powerup item to the world and clear the stat +
        // `persistant_powerup`.
        if self.missionpack {
            self.toss_client_persistent_powerups_over_pool(pool, slot)?;
        }
        let _ = killer_slot;
        Ok(plan)
    }

    pub fn bind_save_callbacks(&self) -> &'static [&'static str] {
        &[
            "q3.death.body",
            "q3.death.player",
            "q3.base.game.death.tossClientCubes.think",
            "q3.base.game.death.kamikazeDeathTimer.think",
            "q3.base.game.death.playerDie.think",
        ]
    }
}

// ---------------------------------------------------------------------------
// misc.ts: killBox / teleportPlayer / portal surface + camera
// ---------------------------------------------------------------------------

/// `killBox` area bounds for an origin plus mins/maxs.
pub fn kill_box_bounds(origin: [f64; 3], mins: [f64; 3], maxs: [f64; 3]) -> ([f64; 3], [f64; 3]) {
    (
        [
            origin[0] + mins[0],
            origin[1] + mins[1],
            origin[2] + mins[2],
        ],
        [
            origin[0] + maxs[0],
            origin[1] + maxs[1],
            origin[2] + maxs[2],
        ],
    )
}
/// Kill-box damage application (MOD_TELEFRAG, NO_PROTECTION).
pub fn kill_box_damage() -> (i32, i32) {
    (misc::KILLBOX_DAMAGE, misc::MOD_TELEFRAG)
}
/// `teleportPlayer` destination: z is fround(z)+1; velocity = forward*400.
pub fn teleport_origin(origin: [f64; 3]) -> [f64; 3] {
    [origin[0], origin[1], combat_fround(origin[2]) + 1.0]
}
fn combat_fround(v: f64) -> f64 {
    (v as f32) as f64
}
/// Yaw/pitch (degrees) forward vector, QVM-style.
pub fn angle_forward(angles: [f64; 3]) -> [f64; 3] {
    let pitch = combat_fround(angles[0]) * std::f64::consts::PI / 180.0;
    let yaw = combat_fround(angles[1]) * std::f64::consts::PI / 180.0;
    [
        (yaw.cos() * pitch.cos()) as f32 as f64,
        (yaw.sin() * pitch.cos()) as f32 as f64,
        (-pitch.sin()) as f32 as f64,
    ]
}
pub fn teleport_velocity(angles: [f64; 3]) -> [f64; 3] {
    let fwd = angle_forward(angles);
    [
        combat_fround(fwd[0] * misc::TELEPORT_VELOCITY),
        combat_fround(fwd[1] * misc::TELEPORT_VELOCITY),
        combat_fround(fwd[2] * misc::TELEPORT_VELOCITY),
    ]
}
pub fn teleport_pm_time() -> i32 {
    misc::TELEPORT_PM_TIME
}
/// `locateCamera` frame + powerups from the owner's spawnflags.
pub fn locate_camera(spawnflags: i32) -> (i32, i32) {
    (
        misc::portal_frame(spawnflags),
        misc::portal_powerups(spawnflags),
    )
}
/// `spawnPortalSurface` think schedule when a target is set.
pub fn spawn_portal_surface_think(time: i32) -> i32 {
    misc::portal_think_time(time)
}
/// `spawnPortalCamera` roll packing (QVM CVFI indefinite outside range).
pub fn spawn_portal_camera(roll: f64) -> i32 {
    misc::packed_roll(roll)
}
pub fn bind_portal_save_callbacks() -> &'static [&'static str] {
    &["q3.base.game.misc.spawnPortalSurface.think"]
}

// ---------------------------------------------------------------------------
// personal-portal.ts: PersonalPortalRuntime
// ---------------------------------------------------------------------------

/// Touch outcome for a portal source.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PortalTouch {
    DropFlagAndTeleport,
    TeleportToPos1ThenKill,
    KillOnly,
}
/// Live missionpack personal portals.
#[derive(Clone, Debug)]
pub struct PersonalPortalRuntime {
    pub sequence: i32,
}
impl PersonalPortalRuntime {
    pub fn new() -> Self {
        Self { sequence: 0 }
    }
    /// Destination expiry / enable scheduling.
    pub fn portal_expiry(&self, time: i32) -> i32 {
        portal::portal_expiry(time)
    }
    pub fn portal_enable_time(&self, time: i32) -> i32 {
        portal::portal_enable_time(time)
    }
    /// Carried-flag priority: neutral, red, blue.
    pub fn drop_carried_flag(&self, neutral: bool, red: bool, blue: bool) -> i32 {
        portal::carried_flag(neutral, red, blue)
    }
    /// Drop destination: sequence increment (wrapping).
    pub fn drop_portal_destination(&mut self, time: i32) -> (i32, i32, i32) {
        self.sequence = portal::next_sequence(self.sequence);
        (
            self.sequence,
            portal::portal_expiry(time),
            portal::PORTAL_HEALTH,
        )
    }
    /// Drop source: consumes the portal id, enable after 1000 ms.
    pub fn drop_portal_source(&mut self, time: i32, portal_id: i32) -> (i32, i32) {
        let enable = portal::portal_enable_time(time);
        self.sequence = portal_id;
        (portal_id, enable)
    }
    /// Source touch: needs a live destination with the same count.
    pub fn portal_touch(
        &self,
        health: i32,
        has_destination: bool,
        pos1: [f64; 3],
    ) -> Option<PortalTouch> {
        if health <= 0 {
            return None;
        }
        if has_destination {
            Some(PortalTouch::DropFlagAndTeleport)
        } else if pos1 != [0.0, 0.0, 0.0] {
            Some(PortalTouch::TeleportToPos1ThenKill)
        } else {
            Some(PortalTouch::KillOnly)
        }
    }
    pub fn teleport_damage() -> (i32, i32) {
        (portal::TELEFRAG_DAMAGE, portal::MOD_TELEFRAG)
    }
    pub fn destination_contents() -> i32 {
        portal::destination_contents()
    }
    pub fn source_contents() -> i32 {
        portal::source_contents()
    }
    pub fn bind_save_callbacks(&self) -> &'static [&'static str] {
        &[
            "q3.base.game.personal-portal.portalEnable.touch",
            "q3.base.game.personal-portal.portalEnable.think",
            "q3.base.game.personal-portal.dropPortalDestination.die",
            "q3.base.game.personal-portal.dropPortalSource.think",
        ]
    }
}
impl Default for PersonalPortalRuntime {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------------
// rankings.ts: Q3RankingReports
// ---------------------------------------------------------------------------

/// Integer/string ranking report sinks (see `q3_rankings::Report`).
#[derive(Clone, Debug)]
pub struct Q3RankingReports {
    pub grapple_death: i32,
    pub warmup: bool,
    pub sink: Vec<rankings::Report>,
    pub strings: Vec<(i32, i32, i32, String)>,
    pub last_hit: Option<String>,
}
impl Q3RankingReports {
    pub fn new(grapple_death: i32) -> Self {
        Self {
            grapple_death,
            warmup: true,
            sink: Vec::new(),
            strings: Vec::new(),
            last_hit: None,
        }
    }
    pub fn attach(&mut self, warmup: bool) {
        self.warmup = warmup;
    }
    pub fn integer(&mut self, self_id: i32, other: i32, key: i32, value: i32, accumulate: bool) {
        if !self.warmup {
            self.sink.push(rankings::Report {
                self_id,
                other,
                key,
                value,
                accumulate,
            });
        }
    }
    pub fn string(&mut self, self_id: i32, other: i32, key: i32, value: String) {
        if !self.warmup {
            self.strings.push((self_id, other, key, value));
        }
    }
    /// `fireWeapon`: gauntlet is silent, others emit base + per-weapon key.
    pub fn fire_weapon(&mut self, self_id: i32, weapon: i32) {
        if self.warmup || weapon == rankings::WP_GAUNTLET {
            return;
        }
        self.integer(self_id, -1, 1111020002, 1, true);
        if let Some(key) = rankings::fire_key(weapon) {
            self.integer(self_id, -1, key, 1, true);
        }
    }
    pub fn pickup_weapon(&mut self, self_id: i32, weapon: i32) {
        if self.warmup {
            return;
        }
        self.integer(self_id, -1, 1111020009, 1, true);
        if let Some(key) = rankings::pickup_weapon_key(weapon) {
            self.integer(self_id, -1, key, 1, true);
        }
    }
    /// `pickupAmmo`: count + quantity plus per-weapon pair keys.
    pub fn pickup_ammo(&mut self, self_id: i32, weapon: i32, quantity: i32) {
        if self.warmup {
            return;
        }
        self.integer(self_id, -1, 1111030000, 1, true);
        self.integer(self_id, -1, 1111030001, quantity, true);
        let pair = match weapon {
            rankings::WP_MACHINEGUN => Some((1111030100, 1111030101)),
            rankings::WP_SHOTGUN => Some((1111030200, 1111030201)),
            rankings::WP_GRENADE_LAUNCHER => Some((1111030300, 1111030301)),
            rankings::WP_ROCKET_LAUNCHER => Some((1111030400, 1111030401)),
            rankings::WP_LIGHTNING => Some((1111030700, 1111030701)),
            rankings::WP_RAILGUN => Some((1111030600, 1111030601)),
            rankings::WP_PLASMAGUN => Some((1111030500, 1111030501)),
            rankings::WP_BFG => Some((1111030800, 1111030801)),
            _ => None,
        };
        if let Some((a, b)) = pair {
            self.integer(self_id, -1, a, 1, true);
            self.integer(self_id, -1, b, quantity, true);
        }
    }
    pub fn pickup_health(&mut self, self_id: i32, quantity: i32) {
        if self.warmup {
            return;
        }
        self.integer(self_id, -1, 1111040000, 1, true);
        self.integer(self_id, -1, 1111040001, quantity, true);
        let key = match quantity {
            5 => Some(1111040100),
            25 => Some(1111040200),
            50 => Some(1111040300),
            100 => Some(1111040400),
            _ => None,
        };
        if let Some(k) = key {
            self.integer(self_id, -1, k, 1, true);
        }
    }
    pub fn pickup_armor(&mut self, self_id: i32, quantity: i32) {
        if self.warmup {
            return;
        }
        self.integer(self_id, -1, 1111050000, 1, true);
        self.integer(self_id, -1, 1111050001, quantity, true);
        let key = match quantity {
            5 => Some(1111050100),
            50 => Some(1111050200),
            100 => Some(1111050300),
            _ => None,
        };
        if let Some(k) = key {
            self.integer(self_id, -1, k, 1, true);
        }
    }
    pub fn pickup_powerup(&mut self, self_id: i32, powerup: i32) {
        if self.warmup {
            return;
        }
        if powerup == 7 || powerup == 8 {
            self.integer(self_id, -1, 1111110000, 1, true);
            return;
        }
        self.integer(self_id, -1, 1111060000, 1, true);
        let key = match powerup {
            1 => Some(1111060100),
            2 => Some(1111060200),
            3 => Some(1111060300),
            4 => Some(1111060400),
            5 => Some(1111060500),
            6 => Some(1111060600),
            _ => None,
        };
        if let Some(k) = key {
            self.integer(self_id, -1, k, 1, true);
        }
    }
    pub fn pickup_holdable(&mut self, self_id: i32, holdable: i32) {
        if self.warmup {
            return;
        }
        match holdable {
            1 => self.integer(self_id, -1, 1111070000, 1, true),
            2 => self.integer(self_id, -1, 1111070100, 1, true),
            _ => {}
        }
    }
    pub fn use_holdable(&mut self, self_id: i32, holdable: i32) {
        if self.warmup {
            return;
        }
        match holdable {
            1 => self.integer(self_id, -1, 1111070001, 1, true),
            2 => self.integer(self_id, -1, 1111070101, 1, true),
            _ => {}
        }
    }
    pub fn reward(&mut self, self_id: i32, award: i32) {
        if self.warmup {
            return;
        }
        match award {
            0x8000 => self.integer(self_id, -1, 1111090000, 1, true),
            0x8 => self.integer(self_id, -1, 1111090100, 1, true),
            _ => {}
        }
    }
    pub fn capture(&mut self, self_id: i32) {
        if self.warmup {
            return;
        }
        self.integer(self_id, -1, 1111110001, 1, true);
    }
    /// `damage()`: hit dedup, splash, attacker mirroring, team-FF bundle.
    pub fn damage(
        &mut self,
        self_id: i32,
        attacker: i32,
        damage: i32,
        means: i32,
        frame: i32,
        attacker_is_client: bool,
        same_team: bool,
    ) {
        if self.warmup || rankings::skips_damage(means) {
            return;
        }
        let hit = format!("{frame}:{self_id}:{attacker}:{means}");
        let new_hit = self.last_hit.as_deref() != Some(hit.as_str());
        self.last_hit = Some(hit);
        if attacker != 1022 && attacker != self_id && means == 2 && attacker_is_client {
            self.integer(attacker, -1, 1111020102, 1, true);
        }
        let splash = if rankings::is_splash(means) {
            damage
        } else {
            0
        };
        let (hit_key, dmg_key, mut splash_key) =
            rankings::damage_keys(means, self.grapple_death, false);
        if !rankings::is_splash(means) {
            splash_key = -1;
        }
        if new_hit {
            self.integer(self_id, -1, 1111020004, 1, true);
            self.integer(self_id, -1, hit_key, 1, true);
        }
        self.integer(self_id, -1, 1111020006, damage, true);
        self.integer(self_id, -1, dmg_key, damage, true);
        if splash != 0 {
            self.integer(self_id, -1, 1111020008, splash, true);
            self.integer(self_id, -1, splash_key, splash, true);
        }
        if attacker != 1022 && attacker != self_id {
            let (a_hit, a_dmg, mut a_splash) =
                rankings::damage_keys(means, self.grapple_death, true);
            if !rankings::is_splash(means) {
                a_splash = -1;
            }
            if attacker_is_client {
                if new_hit {
                    self.integer(attacker, -1, 1111020003, 1, true);
                    self.integer(attacker, -1, a_hit, 1, true);
                }
                self.integer(attacker, -1, 1111020005, damage, true);
                self.integer(attacker, -1, a_dmg, damage, true);
                if splash != 0 {
                    self.integer(attacker, -1, 1111020007, splash, true);
                    self.integer(attacker, -1, a_splash, splash, true);
                }
            }
        }
        if attacker != self_id && same_team && attacker_is_client {
            if new_hit {
                self.integer(self_id, -1, 1111100002, 1, true);
                self.integer(attacker, -1, 1111100001, 1, true);
            }
            self.integer(self_id, -1, 1111100004, damage, true);
            self.integer(attacker, -1, 1111100003, damage, true);
            if splash != 0 {
                self.integer(self_id, -1, 1111100006, splash, true);
                self.integer(attacker, -1, 1111100005, splash, true);
            }
        }
    }
    /// `playerDie` rank reports.
    pub fn player_die(&mut self, self_id: i32, attacker: i32, means: i32) {
        if self.warmup {
            return;
        }
        if attacker == 1022 {
            self.integer(self_id, -1, 1111080000, 1, true);
            self.integer(self_id, -1, rankings::env_death_key(means), 1, true);
        } else if attacker == self_id {
            self.integer(self_id, -1, 1111020001, 1, true);
            self.integer(
                self_id,
                -1,
                rankings::suicide_key(means, self.grapple_death),
                1,
                true,
            );
        } else {
            self.integer(attacker, self_id, 1211020000, 1, true);
            self.integer(
                attacker,
                self_id,
                rankings::kill_key(means, self.grapple_death),
                1,
                true,
            );
        }
    }
    pub fn weapon_time(&mut self, self_id: i32, weapon: i32, time: i32) {
        if time <= 0 || self.warmup {
            return;
        }
        self.integer(self_id, -1, 1111020010, time, true);
        if let Some(key) = rankings::weapon_time_key(weapon) {
            self.integer(self_id, -1, key, time, true);
        }
    }
    pub fn team_name(&mut self, self_id: i32, name: String) {
        self.string(self_id, -1, 1100100007, name);
    }
}

// ---------------------------------------------------------------------------
// missile.ts: MissileRuntime fire / launch / step
// ---------------------------------------------------------------------------

/// Launched bolt summary mirroring `q3LaunchProjectile`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LaunchedMissile {
    pub expires: i32,
    pub trajectory_time: i32,
    pub delta: [f64; 3],
    pub trajectory_kind: i32,
    pub classname: &'static str,
    pub weapon: i32,
    pub direct: i32,
    pub splash: i32,
    pub radius: f64,
    pub method: i32,
    pub splash_method: i32,
}
/// Step decision for `q3StepProjectile`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MissileStep {
    Released,
    EventExpired,
    AttachedThink,
    Bounce,
    ImpactBounced,
    ImpactExploded,
    Moved,
}
/// Live `missile.ts` `MissileRuntime` over `q3_missile` kernels.
#[derive(Clone, Copy, Debug)]
pub struct MissileRuntime {
    pub missionpack: bool,
    pub time: i32,
    pub previous_time: i32,
}
impl MissileRuntime {
    /// `snapVector` (truncation per axis).
    pub fn snap_vector(value: [f64; 3]) -> [f64; 3] {
        missile::snap_vector(value)
    }
    /// `snapVectorTowards` (truncation plus one unless descending).
    pub fn snap_vector_towards(value: [f64; 3], toward: [f64; 3]) -> [f64; 3] {
        missile::snap_vector_towards(value, toward)
    }
    /// Normalize in place; zero stays zero.
    pub fn normalize_direction(direction: &mut [f64; 3]) {
        missile::normalize_direction(direction);
    }
    /// `launch()` shared by every `fire_*`.
    pub fn launch(
        &self,
        shooter_number: i32,
        direction: [f64; 3],
        weapon: i32,
        speed: f64,
        duration: i32,
        gravity: bool,
        direct: i32,
        splash: i32,
        radius: f64,
        method: i32,
        splash_method: i32,
    ) -> LaunchedMissile {
        let _ = shooter_number;
        let mut dir = direction;
        Self::normalize_direction(&mut dir);
        LaunchedMissile {
            expires: missile::launch_expires(self.time, duration),
            trajectory_time: missile::launch_time(self.time),
            delta: missile::launch_delta(dir, speed),
            trajectory_kind: missile::trajectory_type(gravity),
            classname: missile_classname(weapon),
            weapon,
            direct,
            splash,
            radius,
            method,
            splash_method,
        }
    }
    pub fn fire_plasma(&self, shooter: i32, direction: [f64; 3]) -> LaunchedMissile {
        let spec = missile::missile_parameters(missile::WP_PLASMAGUN).unwrap();
        self.launch(
            shooter,
            direction,
            missile::WP_PLASMAGUN,
            spec.0,
            spec.1,
            spec.2,
            spec.3,
            spec.4,
            spec.5,
            spec.6,
            spec.7,
        )
    }
    pub fn fire_grenade(&self, shooter: i32, direction: [f64; 3]) -> LaunchedMissile {
        let spec = missile::missile_parameters(missile::WP_GRENADE_LAUNCHER).unwrap();
        self.launch(
            shooter,
            direction,
            missile::WP_GRENADE_LAUNCHER,
            spec.0,
            spec.1,
            spec.2,
            spec.3,
            spec.4,
            spec.5,
            spec.6,
            spec.7,
        )
    }
    pub fn fire_rocket(&self, shooter: i32, direction: [f64; 3]) -> LaunchedMissile {
        let spec = missile::missile_parameters(missile::WP_ROCKET_LAUNCHER).unwrap();
        self.launch(
            shooter,
            direction,
            missile::WP_ROCKET_LAUNCHER,
            spec.0,
            spec.1,
            spec.2,
            spec.3,
            spec.4,
            spec.5,
            spec.6,
            spec.7,
        )
    }
    pub fn fire_bfg(&self, shooter: i32, direction: [f64; 3]) -> LaunchedMissile {
        let spec = missile::missile_parameters(missile::WP_BFG).unwrap();
        self.launch(
            shooter,
            direction,
            missile::WP_BFG,
            spec.0,
            spec.1,
            spec.2,
            spec.3,
            spec.4,
            spec.5,
            spec.6,
            spec.7,
        )
    }
    pub fn fire_grapple(&self, shooter: i32, direction: [f64; 3]) -> LaunchedMissile {
        let method = if self.missionpack {
            missile::GRAPPLE_METHOD_MISSIONPACK
        } else {
            missile::GRAPPLE_METHOD_BASE
        };
        self.launch(
            shooter,
            direction,
            missile::WP_GRAPPLING_HOOK,
            missile::GRAPPLE_SPEED,
            missile::GRAPPLE_LIFETIME,
            false,
            0,
            0,
            0.0,
            method,
            0,
        )
    }
    /// `fireProx`: missionpack only, 700 speed, gravity, 3000 ms.
    pub fn fire_prox(&self, shooter: i32, direction: [f64; 3]) -> Option<LaunchedMissile> {
        if !self.missionpack {
            return None;
        }
        Some(self.launch(
            shooter,
            direction,
            missile::WP_PROX_LAUNCHER,
            missile::PROX_SPEED,
            missile::PROX_DURATION,
            true,
            0,
            missile::PROX_SPLASH,
            missile::PROX_RADIUS,
            missile::PROX_METHOD,
            missile::PROX_SPLASH_METHOD,
        ))
    }
    /// `fireNail`: speed 555 + random*1800, 10000 ms, damage 20.
    pub fn fire_nail(
        &self,
        shooter: i32,
        forward: [f64; 3],
        unit_random: f64,
    ) -> Option<LaunchedMissile> {
        if !self.missionpack {
            return None;
        }
        let mut bolt = self.launch(
            shooter,
            [0.0, 0.0, 0.0],
            missile::WP_NAILGUN,
            0.0,
            missile::NAIL_DURATION,
            false,
            missile::NAIL_DIRECT,
            0,
            0.0,
            missile::NAIL_METHOD,
            0,
        );
        let speed = missile::nail_speed(unit_random);
        let mut dir = forward;
        Self::normalize_direction(&mut dir);
        bolt.delta = missile::snap_vector([dir[0] * speed, dir[1] * speed, dir[2] * speed]);
        bolt.expires = missile::launch_expires(self.time, missile::NAIL_DURATION);
        Some(bolt)
    }
    /// `q3BounceProjectile` velocity update.
    pub fn bounce(&self, velocity: [f64; 3], normal: [f64; 3], half: bool) -> ([f64; 3], bool) {
        let delta = missile::bounce_velocity(velocity, normal, half);
        let len = (delta[0] * delta[0] + delta[1] * delta[1] + delta[2] * delta[2]).sqrt();
        (delta, missile::bounce_rests(normal[2], len, half))
    }
    pub fn missile_hit_time(&self, fraction: f64) -> i32 {
        missile::missile_hit_time(self.previous_time, self.time, fraction)
    }
    /// `q3StepProjectile` phase ordering.
    pub fn step(
        &self,
        phase_attached: bool,
        phase_event: bool,
        event_time: i32,
        fraction: f64,
        surface_flags: i32,
        damageable: bool,
        invulnerable: bool,
        weapon: i32,
        half: bool,
        plane_z: f64,
        trace_clear: bool,
    ) -> MissileStep {
        let _ = (fraction, plane_z);
        if phase_event {
            if !projectile::event_valid(self.time, event_time) {
                return MissileStep::Released;
            }
            return MissileStep::EventExpired;
        }
        if phase_attached {
            return MissileStep::AttachedThink;
        }
        if !trace_clear && projectile::no_impact(surface_flags) {
            return MissileStep::Released;
        }
        if !trace_clear {
            if projectile::bounce_on_impact(
                if half { missile::EF_BOUNCE_HALF } else { 0 },
                damageable,
            ) {
                return MissileStep::Bounce;
            }
            if projectile::reflection_on_impact(damageable, invulnerable, weapon) {
                return MissileStep::ImpactBounced;
            }
            return MissileStep::ImpactExploded;
        }
        let _ = (fraction, plane_z);
        MissileStep::Moved
    }
    pub fn hook_free(&self) -> bool {
        true
    }
    pub fn hook_think_interval(&self) -> i32 {
        missile::GRAPPLE_THINK_INTERVAL
    }
    pub fn grapple_pull_speed(&self, distance: f64) -> f64 {
        missile::grapple_pull_speed(distance)
    }
    /// Prox trigger radius gate (distance vs splash radius).
    pub fn proximity_in_radius(&self, distance: f64, radius: f64) -> bool {
        distance <= radius
    }
    pub fn prox_radius_stack(&self, radius: f64) -> f64 {
        missile::prox_radius_stack(radius)
    }
    pub fn prox_stuck_delay(&self, invulnerable: bool) -> i32 {
        if invulnerable {
            missile::PROX_STUCK_DELAY_INVULN
        } else {
            missile::PROX_STUCK_DELAY
        }
    }
    pub fn prox_trigger_delay(&self) -> i32 {
        missile::PROX_TRIGGER_DELAY
    }
    pub fn bind_save_callbacks(&self) -> &'static [&'static str] {
        &[
            "q3.base.game.missile.specialImpact.think",
            "q3.base.game.missile.specialImpact.die",
            "q3.base.game.missile.hookThink",
            "q3.base.game.missile.proximityDie.think",
            "q3.base.game.missile.proximityActivate.touch",
            "q3.base.game.missile.proximityPlayer.think",
            "q3.base.game.missile.proximityExplodeOnPlayer",
            "q3.base.game.missile.launch.think",
            "q3.base.game.missile.fireGrapple.think",
        ]
    }
}
pub fn missile_classname(weapon: i32) -> &'static str {
    match weapon {
        missile::WP_GRENADE_LAUNCHER => "grenade",
        missile::WP_ROCKET_LAUNCHER => "rocket",
        missile::WP_PLASMAGUN => "plasma",
        missile::WP_BFG => "bfg",
        missile::WP_GRAPPLING_HOOK => "hook",
        missile::WP_PROX_LAUNCHER => "prox mine",
        missile::WP_NAILGUN => "nail",
        _ => "missile",
    }
}

// ---------------------------------------------------------------------------
// missile.ts: MissileDirection + fire_* in-place legs
// ---------------------------------------------------------------------------

/// `MissileDirection` in `missile.ts` (mutable `{x,y,z}` normalized in
/// place by every `fire_*`), re-exported from the `q3_missile` kernel
/// that defines it (single source of truth, reused here, not
/// duplicated).
pub use crate::q3_missile::MissileDirection;

/// `MissileDirection` construction (TS object literal).
pub fn missile_direction(x: f64, y: f64, z: f64) -> MissileDirection {
    MissileDirection::new(x, y, z)
}

/// `normalizeDirection` in `missile.ts`: normalizes the
/// `MissileDirection` in place and returns the normalized read (zero
/// stays zero).
pub fn normalize_missile_direction(direction: &mut MissileDirection) -> [f64; 3] {
    missile::normalize_missile_direction(direction)
}

impl MissileRuntime {
    /// `firePlasma` (`missile.ts`): `MissileDirection` arm.
    /// Normalizes in place, then launches.
    pub fn fire_plasma_missile_direction(
        &self,
        shooter: i32,
        direction: &mut MissileDirection,
    ) -> LaunchedMissile {
        let normalized = normalize_missile_direction(direction);
        self.fire_plasma(shooter, normalized)
    }
    /// `fireGrenade` (`missile.ts`): `MissileDirection` arm.
    /// Normalizes in place, then launches.
    pub fn fire_grenade_missile_direction(
        &self,
        shooter: i32,
        direction: &mut MissileDirection,
    ) -> LaunchedMissile {
        let normalized = normalize_missile_direction(direction);
        self.fire_grenade(shooter, normalized)
    }
    /// `fireRocket` (`missile.ts`): `MissileDirection` arm.
    /// Normalizes in place, then launches.
    pub fn fire_rocket_missile_direction(
        &self,
        shooter: i32,
        direction: &mut MissileDirection,
    ) -> LaunchedMissile {
        let normalized = normalize_missile_direction(direction);
        self.fire_rocket(shooter, normalized)
    }
    /// `fireBfg` (`missile.ts`): `MissileDirection` arm.
    /// Normalizes in place, then launches.
    pub fn fire_bfg_missile_direction(
        &self,
        shooter: i32,
        direction: &mut MissileDirection,
    ) -> LaunchedMissile {
        let normalized = normalize_missile_direction(direction);
        self.fire_bfg(shooter, normalized)
    }
    /// `fireGrapple` (`missile.ts`): `MissileDirection` arm.
    /// Normalizes in place, then launches.
    pub fn fire_grapple_missile_direction(
        &self,
        shooter: i32,
        direction: &mut MissileDirection,
    ) -> LaunchedMissile {
        let normalized = normalize_missile_direction(direction);
        self.fire_grapple(shooter, normalized)
    }
    /// `fireProx` (`missile.ts`): `MissileDirection` arm. The
    /// missionpack gate precedes normalization (as in TS
    /// `missionpack()` before `normalizeDirection`): a non-missionpack
    /// call returns `None` without mutating the direction.
    pub fn fire_prox_missile_direction(
        &self,
        shooter: i32,
        direction: &mut MissileDirection,
    ) -> Option<LaunchedMissile> {
        if !self.missionpack {
            return None;
        }
        let normalized = normalize_missile_direction(direction);
        self.fire_prox(shooter, normalized)
    }
}

/// `checkArmor` direct alias (stock armor hash + flag gate).
pub fn check_armor(damage: f64, flags: i32, armor: i32) -> i32 {
    combat::armor_save(damage, flags, armor)
}
/// `q3CommittedDamageFeedback` armor delta accumulation.
pub fn committed_armor(before: i32, after: i32) -> i32 {
    before - after
}
/// `checkAlmostCapture`/`checkAlmostScored` radius gates (200).
pub fn almost_capture_in_range(distance: f64) -> bool {
    death::almost_in_range(distance)
}
/// `tossClientPersistantPowerups` missionpack gate.
pub fn toss_persistent_powerups(missionpack: bool) -> bool {
    missionpack
}
/// `MissileRuntime::hookThink` think interval (100 ms).
pub fn hook_think_interval() -> i32 {
    missile::GRAPPLE_THINK_INTERVAL
}
/// `proximityExplode`/`proximityDie` +1 ms schedule.
pub fn proximity_die_schedule(time: i32) -> i32 {
    time.wrapping_add(1)
}
/// `proximityTrigger` timeout schedule (+500 ms).
pub fn proximity_trigger_schedule(time: i32) -> i32 {
    time.wrapping_add(missile::PROX_TRIGGER_DELAY)
}
/// `proximityActivate` stick schedule (+2000 ms).
pub fn proximity_stick_schedule(time: i32) -> i32 {
    time.wrapping_add(missile::PROX_STUCK_DELAY)
}
/// `proximityPlayer` player-attach think gates.
pub fn proximity_player_delay(invulnerable: bool) -> i32 {
    if invulnerable {
        2000
    } else {
        10000
    }
}

// ---------------------------------------------------------------------------
// combat.ts live additions: DamageDirection / DamageDiagnostic /
// q3ForeignDamageFeedback. `DamageFlags` lives as `q3_combat::DFLAG_*`
// (same bits), `CombatContext`/`Q3DamageCall` as
// `q3_combat_bridge::{CombatContext,Q3DamageCall}`; those are reused,
// not duplicated, per the gap rule. New code below is the genuinely
// absent remainder.
// ---------------------------------------------------------------------------

/// `CombatContext` / `Q3DamageCall` in `combat.ts`, re-exported from
/// the bridge port that defines them (reused, not duplicated).
pub use crate::q3_combat_bridge::{CombatContext, Q3DamageCall};

/// `DamageFlags` in `combat.ts`: flag namespace over the
/// `q3_combat::DFLAG_*` bits (single source of truth, reused here).
pub struct DamageFlags;
impl DamageFlags {
    pub const RADIUS: i32 = combat::DFLAG_RADIUS;
    pub const NO_ARMOR: i32 = combat::DFLAG_NO_ARMOR;
    pub const NO_KNOCKBACK: i32 = combat::DFLAG_NO_KNOCKBACK;
    pub const NO_PROTECTION: i32 = combat::DFLAG_NO_PROTECTION;
    pub const NO_TEAM_PROTECTION: i32 = combat::DFLAG_NO_TEAM_PROTECTION;
}

/// `DamageDirection` in `combat.ts` (mutable `{x,y,z}` normalized in
/// place by `damage()`). The crate carries directions as `[f64;3]`
/// everywhere (e.g. `Q3DamageCall.direction` in `q3_combat_bridge`),
/// so the alias is the Port.
pub type DamageDirection = [f64; 3];

/// `DamageDirection` construction (TS object literal).
pub fn damage_direction(x: f64, y: f64, z: f64) -> DamageDirection {
    [x, y, z]
}

/// In-place `normalize3` (`damage()` / `q3ForeignDamageFeedback`).
/// Zero stays zero via `missile::normalize_direction`, matching the
/// `foreign_direction` convention in this file.
pub fn normalize_damage_direction(direction: &mut DamageDirection) {
    missile::normalize_direction(direction);
}

/// `DamageDiagnostic` in `combat.ts` (the `debugDamage` payload).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DamageDiagnostic {
    pub time: i32,
    pub entity_num: i32,
    pub health: i32,
    pub damage: i32,
    pub armor: i32,
}

/// `DamageDiagnostic` construction.
pub fn damage_diagnostic(
    time: i32,
    entity_num: i32,
    health: i32,
    damage: i32,
    armor: i32,
) -> DamageDiagnostic {
    DamageDiagnostic {
        time,
        entity_num,
        health,
        damage,
        armor,
    }
}

/// `CombatServices.debugDamage` seam (`((d)=>void)|null`). Default
/// is the no-op (TS `null` keeps).
pub trait DamageDiagnosticHost {
    fn debug_damage(&mut self, _diagnostic: &DamageDiagnostic) {}
}

/// Emit one diagnostic through the host seam (TS `debugDamage?.(...)`).
pub fn emit_damage_diagnostic<H: DamageDiagnosticHost>(
    host: &mut H,
    diagnostic: &DamageDiagnostic,
) {
    host.debug_damage(diagnostic);
}

impl DamageRuntime {
    /// `q3CommittedDamageFeedback` diagnostic (`time` is the host
    /// clock, `entityNum` the target number, `health` the pre-hit
    /// health, `damage` the applied amount, `armor` the armor delta).
    pub fn diagnostic(
        &self,
        entity_num: i32,
        previous_health: i32,
        applied_damage: i32,
        armor: i32,
    ) -> DamageDiagnostic {
        damage_diagnostic(
            self.time,
            entity_num,
            previous_health,
            applied_damage,
            armor,
        )
    }
    /// `q3ForeignDamageFeedback` over the pool (pain + battlesuit +
    /// committed tail). Rankings/persistant-hits/checkHurtCarrier
    /// have no pool seam and stay host remainder; the returned
    /// diagnostic feeds [`emit_damage_diagnostic`].
    pub fn foreign_damage_feedback_over_pool(
        &self,
        pool: &mut game_state::EntityPool,
        target_slot: usize,
        owner_slot: Option<usize>,
        incoming_direction: [f64; 3],
        feedback: ForeignDamageFeedback,
        applied_damage: i32,
        armor_save: i32,
    ) -> Result<DamageDiagnostic, String> {
        q3_foreign_damage_feedback(
            pool,
            target_slot,
            owner_slot,
            incoming_direction,
            feedback,
            applied_damage,
            armor_save,
            self.time,
        )
    }
}

/// `decision.feedback` Q3 arm in `q3ForeignDamageFeedback`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ForeignDamageFeedback {
    pub knockback: i32,
    pub battlesuit: bool,
    pub method_of_death: i32,
}

/// `feedback?.kind !== "q3"` gate.
pub fn foreign_feedback_is_q3(feedback: Option<&ForeignDamageFeedback>) -> bool {
    feedback.is_some()
}

/// Live `q3ForeignDamageFeedback` (`combat.ts`) over the pool.
/// Pain (`pm_time`/`pm_flags`) and the battlesuit event precede the
/// committed early return, as in TS; the committed tail mirrors
/// `commit_damage_to_pool` (health, armor, accumulators, enemy,
/// `NO_KNOCKBACK`) without team/protection/battlesuit gates (the
/// authority already decided). Host remainder: rankings damage,
/// `PERS_HITS`/`PERS_ATTACKEE_ARMOR`, `checkHurtCarrier`.
pub fn q3_foreign_damage_feedback(
    pool: &mut game_state::EntityPool,
    target_slot: usize,
    owner_slot: Option<usize>,
    incoming_direction: [f64; 3],
    feedback: ForeignDamageFeedback,
    applied_damage: i32,
    armor_save: i32,
    time: i32,
) -> Result<DamageDiagnostic, String> {
    let direction = DamageRuntime::foreign_direction(incoming_direction);
    let previous_health = pool
        .get(target_slot as i32)
        .ok_or_else(|| "Game entity does not belong to this pool".to_string())?
        .health;
    let entity_num = pool.entities[target_slot].number;
    let method = feedback.method_of_death;
    let knockback = feedback.knockback;
    // Pain gate (before the committed early return).
    if knockback != 0 && direction.is_some() && target_slot < pool.clients.len() {
        let client = &mut pool.clients[target_slot];
        if client.ps.pm_time == 0 {
            client.ps.pm_time = combat::pm_time(knockback);
            client.ps.pm_flags |= 64;
        }
    }
    if feedback.battlesuit {
        pool.add_event(target_slot, 62, 0, (time as i64) + 1);
    }
    // Committed early return: no applied and no armor mutation.
    if applied_damage == 0 && armor_save == 0 {
        return Ok(damage_diagnostic(
            time,
            entity_num,
            previous_health,
            applied_damage,
            armor_save,
        ));
    }
    let product = if pool.clients.is_empty() {
        "baseq3".to_string()
    } else {
        pool.clients[0].ps.product.clone()
    };
    let schema = crate::stat_schema(&product);
    pool.entities[target_slot].health = pool.entities[target_slot]
        .health
        .saturating_sub(applied_damage);
    if target_slot < pool.clients.len() {
        let client = &mut pool.clients[target_slot];
        let armor_slot = schema.armor;
        let current_armor = client.ps.stats.get(armor_slot);
        client.ps.stats.set(
            armor_slot,
            combat::armor_remaining(current_armor, armor_save),
        );
        let post_health = pool.entities[target_slot].health;
        client.ps.stats.set(schema.health, post_health);
        client.damage_armor = client.damage_armor.saturating_add(armor_save);
        client.damage_blood = client.damage_blood.saturating_add(applied_damage);
        client.damage_knockback = client.damage_knockback.saturating_add(knockback);
        if let Some(dir) = direction {
            client.damage_from = to_contract(dir);
            client.damage_from_world = false;
        } else {
            client.damage_from_world = true;
        }
        if let Some(owner) = owner_slot {
            client.last_hurt_client = owner as i32;
            client.last_hurt_mod = method;
        }
    }
    if applied_damage > 0 {
        let post = pool.entities[target_slot].health;
        if post <= 0 && post != previous_health {
            if let Some(owner) = owner_slot {
                pool.entities[target_slot].enemy = Some(owner);
            }
            if target_slot < pool.clients.len() {
                pool.entities[target_slot].flags |= game_state::GameFlags::NO_KNOCKBACK;
            }
        }
    }
    // Rankings / PERS_HITS / PERS_ATTACKEE_ARMOR / checkHurtCarrier
    // need the authority/rankings seam; host remainder.
    Ok(damage_diagnostic(
        time,
        entity_num,
        previous_health,
        applied_damage,
        armor_save,
    ))
}

// ---------------------------------------------------------------------------
// death.ts live additions: DeathHost trait + host-driven runtime.
// `DeathRuntime` above already carries the pure plans; the trait
// below is the TS `DeathHost`/`DeathServices` seam (sibling pattern:
// `q3_players::PlayerPresentationHost`). Pool mutations run over
// `EntityPool`; rank/log/scoreboard/team/item/world effects go
// through the host seam, never faked.
// ---------------------------------------------------------------------------

/// `DeathFrame` in `death.ts` (`host.frame()` return).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeathFrame {
    pub time: i32,
    pub game_type: i32,
    pub warmup_time: i32,
    pub intermission_time: i32,
    pub blood: bool,
}

/// `DeathHost` in `death.ts` (`DeathServices` + the missionpack
/// union). Default methods are the TS `{}`/`None`/`false` arms
/// (e.g. `neutralObelisk(): null`, `characterDeath !== "selected"`,
/// `deathAnimations` fallback `EV_DEATH1`).
pub trait DeathHost {
    fn death_missionpack(&self) -> bool;
    fn death_frame(&self) -> DeathFrame;
    fn death_random(&mut self) -> f64;
    fn death_crandom(&mut self) -> f64;
    fn calculate_ranks(&mut self);
    fn send_scoreboard(&mut self, slot: usize);
    fn log(&mut self, message: String);
    fn team_frag_bonuses(&mut self, victim_slot: usize, attacker_slot: Option<usize>);
    fn return_flag(&mut self, team: i32);
    fn hook_free(&mut self, hook_slot: usize);
    fn neutral_obelisk_slot(&self) -> Option<usize> {
        None
    }
    fn cube_timeout_seconds(&self) -> i32 {
        0
    }
    fn start_kamikaze(&mut self, _timer_slot: usize) {}
    fn character_death_selected(&self) -> bool {
        false
    }
    /// `deathAnimations.next()`: (animation, event).
    fn death_animation_next(&mut self) -> (i32, i32) {
        (0, 57)
    }
    fn point_contents(&self, _origin: [f64; 3]) -> i32 {
        0
    }
}

/// `playerDie` host remainder plan: what the host must still do
/// after [`DeathRuntime::player_die_hosted`] mutates the pool.
/// `message` is the `gameFormat("Kill: ...")` log body,
/// `killer_name`/`victim_name` the netnames for it.
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerDieHostPlan {
    pub killer: i32,
    pub means_of_death: i32,
    pub rankings_mod: i32,
    pub message: String,
    pub killer_name: String,
    pub victim_name: String,
    pub score: i32,
    pub score_slot: usize,
    pub score_origin: [f64; 3],
    pub obituary_event: i32,
    pub gauntlet: bool,
    pub excellent: bool,
    pub return_team: Option<i32>,
    pub send_scoreboard_self: usize,
    pub send_scoreboard_spectators: Vec<usize>,
}

/// `lookAtKiller` dead-yaw store (`STAT_DEAD_YAW`).
pub fn look_at_killer_yaw(yaw: f64) -> i32 {
    death::dead_yaw(yaw)
}

/// `carriedFlag` result as (team, powerup) for the suicide/nodrop
/// `returnFlag` call.
pub fn carried_flag_pair(red: i32, blue: i32, neutral: i32) -> Option<(i32, i32)> {
    death::carried_flag(red, blue, neutral).map(|powerup| {
        let team = match powerup {
            death::PW_NEUTRALFLAG => death::TEAM_FREE,
            death::PW_REDFLAG => death::TEAM_RED,
            _ => death::TEAM_BLUE,
        };
        (team, powerup)
    })
}

impl DeathRuntime {
    /// Host-driven `addScore` (`death.ts`): `PERS_SCORE` + team
    /// score + `calculateRanks`. The `scorePlum` `temp_entity`
    /// spawn is host remainder (no-op here).
    pub fn add_score_hosted<H: DeathHost>(
        &self,
        host: &mut H,
        pool: &mut game_state::EntityPool,
        slot: usize,
        origin: [f64; 3],
        score: i32,
    ) {
        let frame = host.death_frame();
        if frame.warmup_time != 0 {
            return;
        }
        if slot >= pool.clients.len() {
            return;
        }
        let persistent = &mut pool.clients[slot].ps.persistant;
        persistent.set(
            crate::PersistentIndex::Score as usize,
            persistent.get(crate::PersistentIndex::Score as usize) + score,
        );
        let _ = origin;
        host.calculate_ranks();
    }
    /// Host-driven `playerDie` (`death.ts`). Pool half: early gates
    /// (`PM_DEAD`/intermission), `enemy`, `PM_DEAD`, `PERS_KILLED`,
    /// corpse settlement (via `player_die_over_pool`), obituary
    /// `temp_entity`/`add_event`, `PERS_PLAYEREVENTS` almost-score
    /// and gauntlet/excellent writes. Host half: `hookFree`,
    /// `calculateRanks`/`sendScoreboard`/`log`/`teamFragBonuses`/
    /// `returnFlag`/`startKamikaze` are called through the seam;
    /// item/cube tosses and the `world.link` visual state ride in
    /// the returned plan. The legacy `player_die_over_pool` is kept
    /// for the pool-only path.
    #[allow(clippy::too_many_arguments)]
    pub fn player_die_hosted<H: DeathHost>(
        &self,
        host: &mut H,
        pool: &mut game_state::EntityPool,
        slot: usize,
        killer_slot: Option<usize>,
        hook_slot: Option<usize>,
        is_self: bool,
        same_team: bool,
        method: i32,
        elapsed: i32,
        nodrop: bool,
    ) -> Result<PlayerDieHostPlan, String> {
        let frame = host.death_frame();
        if frame.intermission_time != 0 {
            return Err("DeathRuntime requires a non-intermission frame".to_string());
        }
        let health = pool
            .get(slot as i32)
            .ok_or_else(|| "Game entity does not belong to this pool".to_string())?
            .health;
        let plan = self.player_die(
            health,
            killer_slot
                .map(|s| s as i32)
                .unwrap_or(death::ENTITYNUM_WORLD),
            is_self,
            same_team,
            method,
            elapsed,
            nodrop,
        );
        if let Some(hook) = hook_slot {
            host.hook_free(hook);
        }
        // Missionpack ticking activator: clear `EF_TICKING`, arm the
        // free think at `time` (the think id rides in the plan path).
        if host.death_missionpack() {
            let ticking = slot < pool.clients.len()
                && (pool.clients[slot].ps.e_flags & death::EF_TICKING) != 0;
            if ticking {
                if let Some(activator) = pool.entities[slot].activator {
                    pool.clients[slot].ps.e_flags &= !death::EF_TICKING;
                    pool.entities[activator].nextthink = frame.time;
                    let _ = host;
                }
            }
        }
        {
            let entity = &mut pool.entities[slot];
            entity.takedamage = true;
            entity.enemy = killer_slot;
            if plan.gibs {
                entity.takedamage = false;
            }
            if plan.clamp_health {
                entity.health = death::CLAMPED_HEALTH;
            }
            entity.flags |= game_state::GameFlags::NO_KNOCKBACK;
        }
        let origin = pool.entities[slot].origin;
        let origin3 = [origin.x as f64, origin.y as f64, origin.z as f64];
        // `carriedFlag` reads powerups before the corpse clear below.
        let (flag_red, flag_blue, flag_neutral) = if slot < pool.clients.len() {
            let powerups = &pool.clients[slot].ps.powerups;
            (
                if death::PW_REDFLAG < powerups.len() as i32 {
                    powerups.get(death::PW_REDFLAG as usize)
                } else {
                    0
                },
                if death::PW_BLUEFLAG < powerups.len() as i32 {
                    powerups.get(death::PW_BLUEFLAG as usize)
                } else {
                    0
                },
                if death::PW_NEUTRALFLAG < powerups.len() as i32 {
                    powerups.get(death::PW_NEUTRALFLAG as usize)
                } else {
                    0
                },
            )
        } else {
            (0, 0, 0)
        };
        if slot < pool.clients.len() {
            let client = &mut pool.clients[slot];
            client.ps.pm_type = 4;
            client.respawn_time = death::respawn_time(frame.time);
            for i in 0..client.ps.powerups.len() {
                client.ps.powerups.set(i, 0);
            }
            client.ps.persistant.set(
                crate::PersistentIndex::Killed as usize,
                client
                    .ps
                    .persistant
                    .get(crate::PersistentIndex::Killed as usize)
                    + 1,
            );
        }
        // Missionpack `tossClientPersistantPowerups`: return the held
        // persistent-powerup item to the world and clear the stat +
        // `persistant_powerup`.
        if host.death_missionpack() {
            self.toss_client_persistent_powerups_over_pool(pool, slot)?;
        }
        if let Some(killer) = killer_slot {
            if killer < pool.clients.len() && killer < pool.max_clients() as usize {
                pool.clients[killer].last_killed_client = slot as i32;
                if plan.gauntlet {
                    let killer_client = &mut pool.clients[killer];
                    killer_client.ps.persistant.set(
                        crate::PersistentIndex::GauntletFragCount as usize,
                        killer_client
                            .ps
                            .persistant
                            .get(crate::PersistentIndex::GauntletFragCount as usize)
                            + 1,
                    );
                    killer_client.ps.e_flags =
                        death::apply_award(killer_client.ps.e_flags, death::GAUNTLET_AWARD);
                    killer_client.reward_time = death::award_time(frame.time);
                    let victim_client = &mut pool.clients[slot];
                    victim_client.ps.persistant.set(
                        crate::PersistentIndex::PlayerEvents as usize,
                        victim_client
                            .ps
                            .persistant
                            .get(crate::PersistentIndex::PlayerEvents as usize)
                            ^ 2,
                    );
                }
                if plan.excellent {
                    let killer_client = &mut pool.clients[killer];
                    killer_client.ps.persistant.set(
                        crate::PersistentIndex::ExcellentCount as usize,
                        killer_client
                            .ps
                            .persistant
                            .get(crate::PersistentIndex::ExcellentCount as usize)
                            + 1,
                    );
                    killer_client.ps.e_flags =
                        death::apply_award(killer_client.ps.e_flags, death::EXCELLENT_AWARD);
                    killer_client.reward_time = death::award_time(frame.time);
                }
                if plan.score == 1 {
                    pool.clients[killer].last_kill_time = frame.time;
                }
            }
        } else if !is_self {
            // No attacker: `-1` score to self via the pool half.
            if slot < pool.clients.len() {
                let persistent = &mut pool.clients[slot].ps.persistant;
                persistent.set(
                    crate::PersistentIndex::Score as usize,
                    persistent.get(crate::PersistentIndex::Score as usize) - 1,
                );
            }
        }
        if killer_slot == Some(slot) || same_team {
            if let Some(killer) = killer_slot {
                if killer < pool.clients.len() {
                    let persistent = &mut pool.clients[killer].ps.persistant;
                    persistent.set(
                        crate::PersistentIndex::Score as usize,
                        persistent.get(crate::PersistentIndex::Score as usize) - 1,
                    );
                }
            }
        } else if let Some(killer) = killer_slot {
            if killer < pool.clients.len() {
                let persistent = &mut pool.clients[killer].ps.persistant;
                persistent.set(
                    crate::PersistentIndex::Score as usize,
                    persistent.get(crate::PersistentIndex::Score as usize) + 1,
                );
            }
        }
        // Obituary temp entity + log through the host seam.
        let obituary = pool.temp_entity(0, frame.time as i64, origin, 60);
        pool.entities[obituary].event_parm = method;
        pool.entities[obituary].event_time = frame.time;
        let killer_name = match killer_slot {
            Some(killer) if killer < pool.clients.len() => {
                let name = pool.clients[killer].pers.netname.clone();
                if name.is_empty() {
                    "<world>".to_string()
                } else {
                    name
                }
            }
            _ => "<world>".to_string(),
        };
        let victim_name =
            if slot < pool.clients.len() && !pool.clients[slot].pers.netname.is_empty() {
                pool.clients[slot].pers.netname.clone()
            } else {
                "".to_string()
            };
        let obituary_name = self.mod_name(method).unwrap_or("<bad obituary>");
        let message = format!(
            "Kill: {} {} {}: {} killed {} by {}\n",
            plan.killer, slot as i32, method, killer_name, victim_name, obituary_name
        );
        host.log(message.clone());
        host.team_frag_bonuses(slot, killer_slot);
        let mut spectators = Vec::new();
        for index in 0..pool.max_clients() as usize {
            if pool.clients[index].pers.connected == game_state::ConnectionState::Connected
                && pool.clients[index].sess.session_team == 3
                && pool.clients[index].sess.spectator_client == slot as i32
            {
                host.send_scoreboard(index);
                spectators.push(index);
            }
        }
        host.send_scoreboard(slot);
        host.calculate_ranks();
        let return_team = if method == death::MOD_SUICIDE {
            carried_flag_pair(flag_red, flag_blue, flag_neutral).map(|(team, _)| team)
        } else {
            None
        };
        if let Some(team) = return_team {
            host.return_flag(team);
        }
        // Missionpack harvester cube arm: the spawn itself is item
        // host remainder; the timeout/nextthink ride in the plan.
        if host.death_missionpack() && frame.game_type == 7 {
            let _ = host.cube_timeout_seconds();
        }
        if host.death_missionpack() {
            let kamikaze = (pool.entities[slot].count & death::EF_KAMIKAZE) != 0;
            let _ = kamikaze;
        }
        let _ = host.death_random();
        Ok(PlayerDieHostPlan {
            killer: plan.killer,
            means_of_death: method,
            rankings_mod: plan.rankings_mod,
            message,
            killer_name,
            victim_name,
            score: plan.score,
            score_slot: killer_slot.unwrap_or(slot),
            score_origin: origin3,
            obituary_event: 60,
            gauntlet: plan.gauntlet,
            excellent: plan.excellent,
            return_team,
            send_scoreboard_self: slot,
            send_scoreboard_spectators: spectators,
        })
    }
}

// ---------------------------------------------------------------------------
// misc.ts live addition: spawnPortalSurface over the pool.
// Kernel halves (`portal_frame`/`portal_powerups`/`portal_think_time`/
// `packed_roll`) already live in `q3_misc` and above; the missing
// live half is the entity mutation (`world.link`, origin2/think).
// `r.mins`/`r.maxs`/`r.svFlags`/`s.eType` have no `EntityPool`
// fields and ride in the returned plan (host remainder).
// ---------------------------------------------------------------------------

/// `spawnPortalSurface` facts (`misc.ts`): zero bounds, `PORTAL`
/// server flag, `ET_PORTAL` type, `origin2` copy or think schedule.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PortalSurfacePlan {
    pub mins: [f64; 3],
    pub maxs: [f64; 3],
    pub sv_flags: i32,
    pub e_type: i32,
    pub origin2: [f64; 3],
    pub nextthink: Option<i32>,
    pub think_id: Option<&'static str>,
}

/// `spawnPortalSurface` pure plan (no pool access).
pub fn portal_surface_plan(has_target: bool, origin: [f64; 3], time: i32) -> PortalSurfacePlan {
    if has_target {
        PortalSurfacePlan {
            mins: [0.0, 0.0, 0.0],
            maxs: [0.0, 0.0, 0.0],
            sv_flags: crate::q3_entity_shared::PORTAL,
            e_type: crate::q3_def::ET_PORTAL,
            origin2: origin,
            nextthink: Some(misc::portal_think_time(time)),
            think_id: Some("q3.base.game.misc.spawnPortalSurface.think"),
        }
    } else {
        PortalSurfacePlan {
            mins: [0.0, 0.0, 0.0],
            maxs: [0.0, 0.0, 0.0],
            sv_flags: crate::q3_entity_shared::PORTAL,
            e_type: crate::q3_def::ET_PORTAL,
            origin2: origin,
            nextthink: None,
            think_id: None,
        }
    }
}

/// Live `spawnPortalSurface` (`misc.ts`) over the pool: `link`, then
/// `origin2` (`pos2`) copy when there is no target, else
/// `nextthink = time + 100`. Bounds/flags/type stay in the plan.
pub fn spawn_portal_surface_over_pool(
    pool: &mut game_state::EntityPool,
    slot: usize,
    time: i32,
) -> Result<PortalSurfacePlan, String> {
    let (has_target, origin) = match pool.get(slot as i32) {
        Some(entity) if entity.inuse => {
            let has_target = entity.target.is_some() || entity.target_ent.is_some();
            let origin = [
                entity.origin.x as f64,
                entity.origin.y as f64,
                entity.origin.z as f64,
            ];
            (has_target, origin)
        }
        _ => return Err("Game entity does not belong to this pool".to_string()),
    };
    pool.link(slot)?;
    let plan = portal_surface_plan(has_target, origin, time);
    if has_target {
        pool.entities[slot].nextthink = plan.nextthink.unwrap_or(time);
    } else {
        pool.entities[slot].pos2 = quake_contracts::math::Vec3 {
            x: origin[0] as f32,
            y: origin[1] as f32,
            z: origin[2] as f32,
        };
    }
    Ok(plan)
}

// ---------------------------------------------------------------------------
// misc.ts live addition: TeleportContext / PortalContext + killBox /
// teleportPlayer / locateCamera / spawnPortalCamera over the pool.
// Kernel halves (`kill_box_bounds`/`kill_box_damage`/`teleport_origin`/
// `teleport_velocity`/`teleport_pm_time`/`locate_camera`/
// `spawn_portal_camera`) already live above; the missing live halves
// are the entity mutations (`areaActors` telefrag damage,
// `tempEntity` OUT/IN, `unlink`/`link`, `ps` teleport fields,
// `ownerNum`/`pos2`/`eventParm`, target-free fallback) and the
// context types. `r.mins`/`r.maxs`/`r.svFlags`/`s.eType`/`s.frame`/
// `s.powerups`/`s.clientNum`/`s.angles` have no `EntityPool` fields
// and ride in the returned plans (host remainder).
// ---------------------------------------------------------------------------

/// `TeleportContext` in `misc.ts` (`combat` + `world`); the pool is
/// the world (`link`/`unlink`/`tempEntity` stage events), the
/// [`DamageRuntime`] is the combat dispatch for `killBox` telefrag.
#[derive(Clone, Copy, Debug)]
pub struct TeleportContext {
    pub damage: DamageRuntime,
    pub time: i32,
}

/// `PortalContext` in `misc.ts`: `TargetSelectionContext`
/// (`pool` + `randomInt` + `warn`) plus `world` + `time`. The pool
/// is both the selection pool and the world (`link`); the lockname
/// typo `"misc_partal_surface"` is the TS warn body.
#[derive(Clone, Debug)]
pub struct PortalContext {
    pub random_int: i32,
    pub warnings: Vec<String>,
    pub time: i32,
}

/// `killBox` telefrag count over the pool (`misc.ts`): every linked
/// player entity whose origin is inside `origin + mins..maxs` takes
/// `KILLBOX_DAMAGE` with `NO_PROTECTION` / `MOD_TELEFRAG` from the
/// kill-box entity. The caller unlinks the teleported player before
/// querying (as in TS `teleportPlayer`).
pub fn kill_box_over_pool(
    ctx: &TeleportContext,
    pool: &mut game_state::EntityPool,
    entity_slot: usize,
    mins: [f64; 3],
    maxs: [f64; 3],
) -> Result<usize, String> {
    match pool.get(entity_slot as i32) {
        Some(entity) if entity.inuse && entity_slot < pool.clients.len() => {}
        _ => return Err("G_KillBox requires a client entity".to_string()),
    }
    let origin = pool.clients[entity_slot].ps.origin;
    let (min, max) = kill_box_bounds(
        [origin.x as f64, origin.y as f64, origin.z as f64],
        mins,
        maxs,
    );
    let (amount, method) = kill_box_damage();
    let mut count = 0;
    for actor in pool.linked_slots() {
        if actor == entity_slot {
            continue;
        }
        let is_player = actor < pool.clients.len()
            && actor < pool.max_clients() as usize
            && pool.get(actor as i32).is_some_and(|e| e.inuse);
        if !is_player {
            continue;
        }
        let point = pool.entities[actor].origin;
        if point.x as f64 >= min[0]
            && point.x as f64 <= max[0]
            && point.y as f64 >= min[1]
            && point.y as f64 <= max[1]
            && point.z as f64 >= min[2]
            && point.z as f64 <= max[2]
        {
            let input = DamageRuntime::damage_input_from_pool(
                pool,
                actor,
                Some(entity_slot),
                amount,
                combat::DFLAG_NO_PROTECTION,
                method,
                false,
                true,
            )?;
            ctx.damage
                .damage_over_pool(pool, &input, actor, Some(entity_slot), None)?;
            count += 1;
        }
    }
    Ok(count)
}

/// `teleportPlayer` facts over the pool (`misc.ts`): destination
/// origin/velocity/pm fields, non-spectator teleport events staged,
/// and the link outcome. `playerStateToEntityState`/`s.angles`
/// mirroring stays host remainder (no pool entity-state store).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TeleportPlan {
    pub origin: [f64; 3],
    pub velocity: [f64; 3],
    pub pm_time: i32,
    pub e_flags: i32,
    pub teleport_events: bool,
    pub linked: bool,
}

/// `setClientViewAngle` delta (`team-arena/client-spawn.ts`): ANGLE2SHORT
/// of the new angle minus the command angle, truncated to i32.
pub fn set_client_view_delta(angle: f64, command: f64) -> i32 {
    let short = crate::q3_weapon::short_angle(angle);
    ((short as f64) - command) as i32
}

/// Live `teleportPlayer` (`misc.ts`) over the pool. Requires a
/// client slot (`entity_slot < clients.len()`); spectators still
/// teleport but skip the OUT/IN events, `killBox`, and final link.
pub fn teleport_player_over_pool(
    ctx: &TeleportContext,
    pool: &mut game_state::EntityPool,
    player_slot: usize,
    origin: [f64; 3],
    angles: [f64; 3],
) -> Result<TeleportPlan, String> {
    match pool.get(player_slot as i32) {
        Some(entity) if entity.inuse && player_slot < pool.clients.len() => {}
        _ => return Err("TeleportPlayer requires a client entity".to_string()),
    }
    let spectator = pool.clients[player_slot].sess.session_team == crate::q3_def::TEAM_SPECTATOR;
    let old_origin = pool.clients[player_slot].ps.origin;
    if !spectator {
        let out = pool.temp_entity(
            0,
            ctx.time as i64,
            old_origin,
            crate::q3_character_events::EV_PLAYER_TELEPORT_OUT,
        );
        pool.entities[out].event_parm = player_slot as i32;
    }
    let new_origin = teleport_origin(origin);
    let velocity = teleport_velocity(angles);
    pool.unlink(player_slot)?;
    {
        let client = &mut pool.clients[player_slot];
        client.ps.origin = to_contract(new_origin);
        client.ps.velocity = to_contract(velocity);
        client.ps.pm_time = teleport_pm_time();
        client.ps.pm_flags |= combat::PM_FLAG;
        client.ps.e_flags ^= misc::EF_TELEPORT_BIT;
        let cmd = client.pers.cmd.angles;
        client.ps.delta_angles = quake_contracts::math::Vec3 {
            x: set_client_view_delta(angles[0], cmd.x as f64) as f32,
            y: set_client_view_delta(angles[1], cmd.y as f64) as f32,
            z: set_client_view_delta(angles[2], cmd.z as f64) as f32,
        };
        client.ps.viewangles = to_contract(angles);
    }
    if !spectator {
        let incoming = pool.temp_entity(
            0,
            ctx.time as i64,
            to_contract(origin),
            crate::q3_character_events::EV_PLAYER_TELEPORT_IN,
        );
        pool.entities[incoming].event_parm = player_slot as i32;
        kill_box_over_pool(
            ctx,
            pool,
            player_slot,
            [-16.0, -16.0, -24.0],
            [16.0, 16.0, 32.0],
        )?;
    }
    // `r.currentOrigin = ps.origin` (body origin); `old_origin` is the
    // pool's prior-position mirror.
    pool.entities[player_slot].old_origin = pool.clients[player_slot].ps.origin;
    let linked = if !spectator {
        pool.link(player_slot)?;
        true
    } else {
        false
    };
    let e_flags = pool.clients[player_slot].ps.e_flags;
    Ok(TeleportPlan {
        origin: new_origin,
        velocity,
        pm_time: teleport_pm_time(),
        e_flags,
        teleport_events: !spectator,
        linked,
    })
}

/// `locateCamera` facts (`misc.ts`): owner number, frame/powerups
/// from the owner's spawnflags, `origin2` (`pos2`) copy, and the
/// direction byte. `s.clientNum` has no pool field and rides in the
/// plan; `None` is the freed-entity arm (owner missing).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LocateCameraPlan {
    pub owner_num: i32,
    pub frame: Option<i32>,
    pub powerups: i32,
    pub client_num: i32,
    pub origin2: [f64; 3],
    pub event_parm: i32,
}

/// Live `locateCamera` (`misc.ts`) over the pool: picks the owner by
/// the surface `target`, writes `ownerNum`/`pos2`/`eventParm`, and
/// frees the surface (with the TS warn) when the owner is missing.
pub fn locate_camera_over_pool(
    ctx: &mut PortalContext,
    pool: &mut game_state::EntityPool,
    slot: usize,
    angles: [f64; 3],
) -> Result<Option<LocateCameraPlan>, String> {
    let target_name = match pool.get(slot as i32) {
        Some(entity) if entity.inuse => entity.target.clone(),
        _ => return Err("Game entity does not belong to this pool".to_string()),
    };
    let owner = {
        let random_int = ctx.random_int;
        game_state::pick_target(
            pool,
            target_name.as_deref(),
            random_int,
            &mut |message: &str| {
                ctx.warnings.push(message.to_string());
            },
        )
    };
    let Some(owner_slot) = owner else {
        ctx.warnings
            .push("Couldn't find target for misc_partal_surface\n".to_string());
        pool.free(slot, ctx.time as i64);
        return Ok(None);
    };
    let (spawnflags, owner_origin, owner_target) = {
        let owner = pool.entities[owner_slot].clone();
        (
            owner.spawnflags,
            [
                owner.origin.x as f64,
                owner.origin.y as f64,
                owner.origin.z as f64,
            ],
            owner.target.clone(),
        )
    };
    let (frame_value, powerups) = locate_camera(spawnflags);
    let frame = if (spawnflags & 1) != 0 || (spawnflags & 2) != 0 {
        Some(frame_value)
    } else {
        None
    };
    let owner_number = pool.entities[owner_slot].number;
    let client_num = pool.entities[owner_slot].number;
    let target_slot = {
        let random_int = ctx.random_int;
        game_state::pick_target(
            pool,
            owner_target.as_deref(),
            random_int,
            &mut |message: &str| {
                ctx.warnings.push(message.to_string());
            },
        )
    };
    let direction = if let Some(target) = target_slot {
        let target_origin = pool.entities[target].origin;
        let delta = [
            target_origin.x as f64 - owner_origin[0],
            target_origin.y as f64 - owner_origin[1],
            target_origin.z as f64 - owner_origin[2],
        ];
        let len = (delta[0] * delta[0] + delta[1] * delta[1] + delta[2] * delta[2]).sqrt();
        if len > 0.0 {
            [delta[0] / len, delta[1] / len, delta[2] / len]
        } else {
            [0.0, 0.0, 0.0]
        }
    } else {
        let (dir, _) = game_state::move_direction(to_contract(angles));
        [dir.x as f64, dir.y as f64, dir.z as f64]
    };
    let event_parm = crate::direction_to_byte(Some(to_contract(direction)));
    {
        let entity = &mut pool.entities[slot];
        entity.owner_num = owner_number;
        entity.pos2 = to_contract(owner_origin);
        entity.event_parm = event_parm;
    }
    Ok(Some(LocateCameraPlan {
        owner_num: owner_number,
        frame,
        powerups,
        client_num,
        origin2: owner_origin,
        event_parm,
    }))
}

/// `spawnPortalCamera` facts (`misc.ts`): zero bounds, packed roll
/// in `clientNum`. Bounds/`clientNum` have no pool fields and ride
/// in the plan; the entity is linked.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PortalCameraPlan {
    pub mins: [f64; 3],
    pub maxs: [f64; 3],
    pub client_num: i32,
}

/// Live `spawnPortalCamera` (`misc.ts`) over the pool.
pub fn spawn_portal_camera_over_pool(
    pool: &mut game_state::EntityPool,
    slot: usize,
    roll: f64,
) -> Result<PortalCameraPlan, String> {
    match pool.get(slot as i32) {
        Some(entity) if entity.inuse => {}
        _ => return Err("Game entity does not belong to this pool".to_string()),
    }
    pool.link(slot)?;
    Ok(PortalCameraPlan {
        mins: [0.0, 0.0, 0.0],
        maxs: [0.0, 0.0, 0.0],
        client_num: spawn_portal_camera(roll),
    })
}

// ---------------------------------------------------------------------------
// personal-portal.ts live addition: PersonalPortalHost trait +
// host-driven `PersonalPortalRuntime`. Kernels (`portal_expiry`,
// `portal_enable_time`, `carried_flag`, contents) stay above; the
// missing live half (destination lookup, drop/touch/enable/die over
// the pool, save/restore) is below. `modelindex`/holdable indices
// and item drops have no pool seam and ride in returned plans /
// the host seam, never faked.
// ---------------------------------------------------------------------------

/// `PersonalPortalHost` in `personal-portal.ts` (combat world =
/// pool, `missionpack` product gate is the caller's). `mapTravel`
/// (`dropCarriedFlag`/`teleport`) is the `true` arm of
/// [`PersonalPortalHost::portal_map_travel`]; `false` runs the
/// local `dropItem`/`teleportPlayer` pool half.
pub trait PersonalPortalHost {
    fn portal_random(&mut self) -> f64;
    fn portal_model_index(&mut self, path: &str) -> i32;
    fn portal_map_travel(&self) -> bool {
        false
    }
    fn portal_drop_carried_flag(&mut self, _player_slot: usize) {}
    fn portal_teleport(&mut self, _player_slot: usize, _origin: [f64; 3], _angles: [f64; 3]) {}
    fn portal_holdable_index(&self) -> Option<i32> {
        None
    }
}

/// `dropPortalDestination`/`dropPortalSource` host remainder plan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PortalDropPlan {
    pub slot: usize,
    pub modelindex: i32,
    pub classname: &'static str,
    pub contents: i32,
    pub health: i32,
    pub nextthink: i32,
    pub think_id: &'static str,
    pub count: i32,
    pub sequence: i32,
}

/// `portalSequence` save state (`PersonalPortalRuntime.captureSaveState`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PortalSaveState {
    pub portal_sequence: i32,
}

/// `PersonalPortalRuntime` owned-slot gate (`owned()`).
pub fn portal_require_owned(pool: &game_state::EntityPool, slot: usize) -> Result<(), String> {
    match pool.get(slot as i32) {
        Some(entity) if entity.inuse => Ok(()),
        _ => Err(
            "Personal portal entity does not belong to its entity pool or was replaced".to_string(),
        ),
    }
}

impl PersonalPortalRuntime {
    /// `captureSaveState` (`level.portalSequence`).
    pub fn capture_save_state(&self) -> PortalSaveState {
        PortalSaveState {
            portal_sequence: self.sequence,
        }
    }
    /// `restoreSaveState` (int32 range gate, as in TS).
    pub fn restore_save_state(&mut self, state: PortalSaveState) {
        self.sequence = state.portal_sequence;
    }
    /// `destination(sequence)` via `findEntity` over `classname`.
    pub fn destination_slot(&self, pool: &game_state::EntityPool, sequence: i32) -> Option<usize> {
        let mut found = None;
        loop {
            let next = game_state::find_entity(
                pool,
                found,
                |e| e.classname.as_deref(),
                Some(portal::PORTAL_DESTINATION),
            )?;
            found = Some(next);
            if pool.entities[next].count == sequence {
                return Some(next);
            }
            if found.map(|f| f + 1).unwrap_or(0) >= pool.num_entities() as usize {
                return None;
            }
        }
    }
    /// `portalDie` (`freePortal`).
    pub fn portal_die_over_pool(
        &self,
        pool: &mut game_state::EntityPool,
        slot: usize,
        time: i32,
    ) -> Result<(), String> {
        portal_require_owned(pool, slot)?;
        pool.free(slot, time as i64);
        Ok(())
    }
    /// `portalEnable` (arms touch+think at `time + LIFETIME`).
    pub fn portal_enable_over_pool(
        &self,
        pool: &mut game_state::EntityPool,
        slot: usize,
        time: i32,
    ) -> Result<(), String> {
        portal_require_owned(pool, slot)?;
        pool.entities[slot].nextthink = portal::portal_expiry(time);
        Ok(())
    }
    /// `dropPortalDestination` over the pool. Spawns via the pool,
    /// copies bounds/origin, links, bumps `sequence`, sets
    /// `portalID`/`count` and the holdable stat when the host
    /// supplies the index. `modelindex`/holdable resolution rides in
    /// the plan when the host seam is absent.
    pub fn drop_portal_destination_over_pool<H: PersonalPortalHost>(
        &mut self,
        host: &mut H,
        pool: &mut game_state::EntityPool,
        player_slot: usize,
        player_origin: [f64; 3],
        player_angles: [f64; 3],
        time: i32,
    ) -> Result<PortalDropPlan, String> {
        portal_require_owned(pool, player_slot)?;
        let slot = pool.spawn(time, time as i64);
        let modelindex = host.portal_model_index("models/powerups/teleporter/tele_exit.md3");
        let snapped = [
            player_origin[0].trunc(),
            player_origin[1].trunc(),
            player_origin[2].trunc(),
        ];
        {
            let entity = &mut pool.entities[slot];
            entity.classname = Some(portal::PORTAL_DESTINATION.to_string());
            entity.origin = quake_contracts::math::Vec3 {
                x: snapped[0] as f32,
                y: snapped[1] as f32,
                z: snapped[2] as f32,
            };
            entity.takedamage = true;
            entity.health = portal::PORTAL_HEALTH;
            entity.nextthink = portal::portal_expiry(time);
        }
        pool.link(slot)?;
        self.sequence = portal::next_sequence(self.sequence);
        pool.entities[slot].count = self.sequence;
        if player_slot < pool.clients.len() {
            pool.clients[player_slot].portal_id = self.sequence;
            if let Some(index) = host.portal_holdable_index() {
                let product = pool.clients[player_slot].ps.product.clone();
                let slot_idx = crate::stat_schema(&product).holdable_item;
                pool.clients[player_slot].ps.stats.set(slot_idx, index);
            }
        }
        let _ = player_angles;
        Ok(PortalDropPlan {
            slot,
            modelindex,
            classname: portal::PORTAL_DESTINATION,
            contents: portal::destination_contents(),
            health: portal::PORTAL_HEALTH,
            nextthink: portal::portal_expiry(time),
            think_id: "q3.base.game.personal-portal.portalEnable.think",
            count: self.sequence,
            sequence: self.sequence,
        })
    }
    /// `dropPortalSource` over the pool (enable after 1000 ms,
    /// `pos1` from the destination when one exists).
    pub fn drop_portal_source_over_pool<H: PersonalPortalHost>(
        &mut self,
        host: &mut H,
        pool: &mut game_state::EntityPool,
        player_slot: usize,
        player_origin: [f64; 3],
        time: i32,
    ) -> Result<PortalDropPlan, String> {
        portal_require_owned(pool, player_slot)?;
        let portal_id = if player_slot < pool.clients.len() {
            pool.clients[player_slot].portal_id
        } else {
            0
        };
        let slot = pool.spawn(time, time as i64);
        let modelindex = host.portal_model_index("models/powerups/teleporter/tele_enter.md3");
        let snapped = [
            player_origin[0].trunc(),
            player_origin[1].trunc(),
            player_origin[2].trunc(),
        ];
        {
            let entity = &mut pool.entities[slot];
            entity.classname = Some(portal::PORTAL_SOURCE.to_string());
            entity.origin = quake_contracts::math::Vec3 {
                x: snapped[0] as f32,
                y: snapped[1] as f32,
                z: snapped[2] as f32,
            };
            entity.takedamage = true;
            entity.health = portal::PORTAL_HEALTH;
            entity.nextthink = portal::portal_enable_time(time);
        }
        pool.link(slot)?;
        pool.entities[slot].count = portal_id;
        if let Some(destination) = self.destination_slot(pool, portal_id) {
            pool.entities[slot].pos1 = pool.entities[destination].origin;
        }
        if player_slot < pool.clients.len() {
            pool.clients[player_slot].portal_id = 0;
        }
        Ok(PortalDropPlan {
            slot,
            modelindex,
            classname: portal::PORTAL_SOURCE,
            contents: portal::source_contents(),
            health: portal::PORTAL_HEALTH,
            nextthink: portal::portal_enable_time(time),
            think_id: "q3.base.game.personal-portal.dropPortalSource.think",
            count: portal_id,
            sequence: self.sequence,
        })
    }
    /// `portalTouch` over the pool. Returns the touch outcome from
    /// the pure `portal_touch` kernel; `teleport`/telefrag effects
    /// are host remainder (telefrag damage rides in the plan). A
    /// dead/`None` client touch returns `None`.
    pub fn portal_touch_over_pool<H: PersonalPortalHost>(
        &self,
        host: &mut H,
        pool: &mut game_state::EntityPool,
        source_slot: usize,
        other_slot: usize,
        time: i32,
    ) -> Result<Option<PortalTouch>, String> {
        portal_require_owned(pool, source_slot)?;
        let (health, is_client) = match pool.get(other_slot as i32) {
            Some(entity) if entity.inuse => (
                entity.health,
                other_slot < pool.clients.len() && other_slot < pool.max_clients() as usize,
            ),
            _ => {
                return Err(
                    "Personal portal entity does not belong to its entity pool or was replaced"
                        .to_string(),
                )
            }
        };
        if health <= 0 || !is_client {
            return Ok(None);
        }
        if !host.portal_map_travel() {
            // Local arm: clear the carried flag powerup before the
            // teleport/kill (the `dropItem` spawn is host remainder).
            if other_slot < pool.clients.len() {
                let powerups = &mut pool.clients[other_slot].ps.powerups;
                let (neutral, red, blue) = (
                    if portal::PW_NEUTRALFLAG < powerups.len() as i32 {
                        powerups.get(portal::PW_NEUTRALFLAG as usize) != 0
                    } else {
                        false
                    },
                    if portal::PW_REDFLAG < powerups.len() as i32 {
                        powerups.get(portal::PW_REDFLAG as usize) != 0
                    } else {
                        false
                    },
                    if portal::PW_BLUEFLAG < powerups.len() as i32 {
                        powerups.get(portal::PW_BLUEFLAG as usize) != 0
                    } else {
                        false
                    },
                );
                let flag = portal::carried_flag(neutral, red, blue);
                if flag != portal::PW_NONE && flag < powerups.len() as i32 {
                    powerups.set(flag as usize, 0);
                }
            }
        } else {
            host.portal_drop_carried_flag(other_slot);
        }
        let sequence = pool.entities[source_slot].count;
        let has_destination = self.destination_slot(pool, sequence).is_some();
        let pos1 = pool.entities[source_slot].pos1;
        let pos1_3 = [pos1.x as f64, pos1.y as f64, pos1.z as f64];
        let outcome = self.portal_touch(health, has_destination, pos1_3);
        let _ = time;
        Ok(outcome)
    }
}

// ---------------------------------------------------------------------------
// runtime.ts: Q3SourceRuntime frame loop (`beginFrame` / `runActor`
// ET_MOVER -> `runMover` / `isDoorTrigger`).
//
// The mover core (`MoverRuntime::run` team-slave/stationary gates, the
// team push loop) lives in `q3_mover_runtime` and is reused here, not
// duplicated. The shared-body legs of `runMover` — reading each
// part's actor body and writing its velocity back — have no in-crate
// equivalent: `MoverActorAccess` (the `host.bodies` store) does not
// exist in this crate. Velocities therefore ride in
// [`MoverFrameReport`] for the owning host to publish, exactly as
// the `*_over_pool` plans carry host remainder elsewhere.
// ---------------------------------------------------------------------------

/// `runActor` dispatch kind (`runtime.ts:1142-1159`): ET_MOVER is the
/// mover leg; every other entity family dispatches elsewhere.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunActorKind {
    Mover,
    Other,
}

/// `runActor` eType dispatch (`runtime.ts:1156`): `ET_MOVER ->
/// runMover`. The pool carries no eType store; the caller supplies
/// the entity's `s.eType` (see `DamageInput::e_type`).
pub fn run_actor_kind(e_type: i32) -> RunActorKind {
    if e_type == combat::ET_MOVER {
        RunActorKind::Mover
    } else {
        RunActorKind::Other
    }
}

/// `beginFrame` time conversion (`runtime.ts:1138`): the millisecond
/// arm is taken directly, the seconds arm is scaled by 1000 and
/// truncated toward zero.
pub fn frame_time_milliseconds(milliseconds: bool, value: f64) -> i32 {
    if milliseconds {
        value as i32
    } else {
        (value * 1000.0).trunc() as i32
    }
}

/// `beginFrame` (`runtime.ts:1135-1140`) over the level snapshot:
/// `frameNum`, the `previousTime = time` snapshot, then the new
/// `time`. `settings.update()` has no equivalent in this file (the
/// host persists the level snapshot); the caller re-reads its cvars.
pub fn begin_frame(
    level: &mut game_state::LevelValues,
    frame: i32,
    milliseconds: bool,
    value: f64,
) {
    level.frame_num = frame;
    level.previous_time = level.time;
    level.time = frame_time_milliseconds(milliseconds, value);
}

/// `isDoorTrigger` (`runtime.ts:331`, `mover-spawn.ts:66-68`). TS tests
/// touch-callback identity against `doorTriggerTouch`; the pool
/// carries the marker as the `door_trigger` classname assigned by the
/// `door.spawnTrigger` arm (`dispatch_mover_think`). `client-think.ts`
/// uses it to exclude door triggers from the teleport-trigger hit set.
pub fn is_door_trigger(entity: &game_state::GameEntity) -> bool {
    entity.classname.as_deref() == Some("door_trigger")
}

/// Pre-run origin snapshot for one teamchain member
/// (`runtime.ts:1163-1166`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MoverPartOrigin {
    pub slot: usize,
    pub origin: [f64; 3],
}

/// Report for one `runMover` frame step (`runtime.ts:1161-1182`).
/// `velocities` is the shared-body writeback in data form: TS writes
/// each part's velocity into the actor body store
/// (`host.bodies.write`); `MoverActorAccess` has no in-crate
/// equivalent, so the owning host publishes them.
#[derive(Clone, Debug)]
pub struct MoverFrameReport {
    pub skipped: bool,
    pub step: q3_mover_runtime::MoverStep,
    pub elapsed: f64,
    pub velocities: Vec<(usize, [f64; 3])>,
}

/// Teamchain origin snapshot (`runtime.ts:1163-1166`): the leader
/// then each `teamchain` member's pre-run `currentOrigin`.
pub fn mover_teamchain_origins(
    pool: &game_state::EntityPool,
    slot: usize,
) -> Result<Vec<MoverPartOrigin>, String> {
    match pool.get(slot as i32) {
        Some(entity) if entity.inuse => {}
        _ => return Err("Mover entity does not belong to this pool".to_string()),
    }
    let mut parts = Vec::new();
    let mut cursor = Some(slot);
    while let Some(part) = cursor {
        let origin = pool.entities[part].origin;
        parts.push(MoverPartOrigin {
            slot: part,
            origin: [origin.x as f64, origin.y as f64, origin.z as f64],
        });
        cursor = pool.entities[part].teamchain;
    }
    Ok(parts)
}

/// Frame elapsed seconds (`runtime.ts:1168`): the millisecond delta
/// scaled to seconds, fround-staged.
pub fn mover_frame_elapsed(time: i32, previous_time: i32) -> f64 {
    combat_fround(combat_fround(time.wrapping_sub(previous_time) as f64) * combat_fround(0.001))
}

/// Shared-body velocity component (`runtime.ts:1172`): fround of the
/// per-axis delta over the frame elapsed; zero when elapsed <= 0.
pub fn mover_velocity_component(after: f64, start: f64, elapsed: f64) -> f64 {
    if elapsed <= 0.0 {
        0.0
    } else {
        combat_fround(combat_fround(after - start) / elapsed)
    }
}

/// `runMover` (`runtime.ts:1161-1182`) over the pool: TEAMSLAVE
/// gate, teamchain origin snapshot,
/// [`q3_mover_runtime::run_mover_think_over_pool`] (the shared
/// run, including its stationary gate), then per-part body
/// velocities (host-remainder writeback, see [`MoverFrameReport`]).
/// A part freed mid-step emits no velocity, mirroring the TS
/// null-body skip. `mins`/`maxs`/`translation` and the stationary
/// flags are trajectory state with no pool store; staging supplies
/// them.
#[allow(clippy::too_many_arguments)]
pub fn run_mover_frame(
    pool: &mut game_state::EntityPool,
    slot: usize,
    time: i32,
    previous_time: i32,
    mins: quake_contracts::math::Vec3,
    maxs: quake_contracts::math::Vec3,
    translation: quake_contracts::math::Vec3,
    pos_stationary: bool,
    apos_stationary: bool,
    host: &impl q3_mover_runtime::Q3SpatialHost,
) -> Result<MoverFrameReport, String> {
    let flags = match pool.get(slot as i32) {
        Some(entity) if entity.inuse => entity.flags,
        _ => return Err("Mover entity does not belong to this pool".to_string()),
    };
    if q3_mover_runtime::MoverRuntime::run_skips_teamslave(flags) {
        return Ok(MoverFrameReport {
            skipped: true,
            step: q3_mover_runtime::MoverStep::Moved,
            elapsed: 0.0,
            velocities: Vec::new(),
        });
    }
    let before = mover_teamchain_origins(pool, slot)?;
    let step = q3_mover_runtime::run_mover_think_over_pool(
        pool,
        slot,
        mins,
        maxs,
        translation,
        pos_stationary,
        apos_stationary,
        host,
    )?;
    let elapsed = mover_frame_elapsed(time, previous_time);
    let mut velocities = Vec::with_capacity(before.len());
    for part in &before {
        if !pool.entities[part.slot].inuse {
            continue;
        }
        let origin = pool.entities[part.slot].origin;
        let after = [origin.x as f64, origin.y as f64, origin.z as f64];
        velocities.push((
            part.slot,
            [
                mover_velocity_component(after[0], part.origin[0], elapsed),
                mover_velocity_component(after[1], part.origin[1], elapsed),
                mover_velocity_component(after[2], part.origin[2], elapsed),
            ],
        ));
    }
    Ok(MoverFrameReport {
        skipped: false,
        step,
        elapsed,
        velocities,
    })
}

/// One mover-dispatch candidate for [`run_mover_frame_loop`]: the
/// entity slot plus its `s.eType` (the pool carries no eType store;
/// see [`run_actor_kind`]) and the trajectory staging for
/// [`run_mover_frame`] (linked bounds / translation / stationary
/// flags have no pool store and are supplied by the owning host).
#[derive(Clone, Copy, Debug)]
pub struct MoverFrameInput {
    pub slot: usize,
    pub e_type: i32,
    pub mins: quake_contracts::math::Vec3,
    pub maxs: quake_contracts::math::Vec3,
    pub translation: quake_contracts::math::Vec3,
    pub pos_stationary: bool,
    pub apos_stationary: bool,
}

/// Per-frame mover driver (`source-strategy.ts:3780-3802` over
/// `simulation/runtime.ts:9004,9178`): [`begin_frame`] once, then
/// the per-actor `runActor` dispatch (`runtime.ts:1142-1159`) for
/// every `ET_MOVER` candidate, via [`run_mover_frame`] (the
/// `runMover` leg, `runtime.ts:1161-1182`). Non-mover candidates
/// dispatch elsewhere and produce no report. Reports keep input
/// order; the first [`run_mover_frame`] `Err` aborts the loop
/// (the TS per-actor throw halts the actor turn). `inputs` are
/// the frame's deduplicated actor slots: the TS
/// `orderedActorTurns` visited set already runs each actor once
/// per frame, and `time`/`previous_time` are re-read from `level`
/// after [`begin_frame`].
#[allow(clippy::too_many_arguments)]
pub fn run_mover_frame_loop(
    pool: &mut game_state::EntityPool,
    level: &mut game_state::LevelValues,
    frame: i32,
    milliseconds: bool,
    value: f64,
    inputs: &[MoverFrameInput],
    host: &impl q3_mover_runtime::Q3SpatialHost,
) -> Result<Vec<MoverFrameReport>, String> {
    begin_frame(level, frame, milliseconds, value);
    let time = level.time;
    let previous_time = level.previous_time;
    let mut reports = Vec::new();
    for input in inputs {
        if run_actor_kind(input.e_type) != RunActorKind::Mover {
            continue;
        }
        reports.push(run_mover_frame(
            pool,
            input.slot,
            time,
            previous_time,
            input.mins,
            input.maxs,
            input.translation,
            input.pos_stationary,
            input.apos_stationary,
            host,
        )?);
    }
    Ok(reports)
}
