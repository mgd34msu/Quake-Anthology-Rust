// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 hitscan kernels. Pure core of
//! `src/content/q3/base/game/hitscan.ts` (Bullet_Fire et al): trace loop
//! bounds, gauntlet/lightning ranges and damages, reflection reach.

pub const TRACE_LOOP: i32 = 10;
pub const GAUNTLET_RANGE: f64 = 32.0;
pub const GAUNTLET_DAMAGE: i32 = 50;
pub const LIGHTNING_RANGE: f64 = 768.0;
pub const LIGHTNING_DAMAGE: i32 = 8;
pub const REFLECTION_REACH: f64 = 8192.0;
pub const SURF_NOIMPACT: i32 = 0x10;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Accuracy hit gate: damageable other player, alive, team-split.
pub fn accuracy_hit(
    team_game: bool,
    damageable: bool,
    same_actor: bool,
    player: bool,
    other_player: bool,
    health: i32,
    same_team: bool,
) -> bool {
    damageable && !same_actor && player && other_player && health > 0 && (!team_game || !same_team)
}

/// No-impact surface gate.
pub fn no_impact(surface_flags: i32) -> bool {
    (surface_flags & SURF_NOIMPACT) != 0
}

/// Bullet damage: amount * quad, int-truncated.
pub fn bullet_damage(amount: f64, quad: f64) -> i32 {
    f(f(amount) * quad) as i32
}

/// Lightning endpoint: muzzle + forward * 768.
pub fn lightning_end(muzzle: [f64; 3], forward: [f64; 3]) -> [f64; 3] {
    [
        muzzle[0] + forward[0] * LIGHTNING_RANGE,
        muzzle[1] + forward[1] * LIGHTNING_RANGE,
        muzzle[2] + forward[2] * LIGHTNING_RANGE,
    ]
}

/// Gauntlet endpoint: muzzle + forward * 32.
pub fn gauntlet_end(muzzle: [f64; 3], forward: [f64; 3]) -> [f64; 3] {
    [
        muzzle[0] + forward[0] * GAUNTLET_RANGE,
        muzzle[1] + forward[1] * GAUNTLET_RANGE,
        muzzle[2] + forward[2] * GAUNTLET_RANGE,
    ]
}

pub const SHOTGUN_DAMAGE: i32 = 10;
pub const RAIL_DAMAGE: i32 = 100;
pub const RAIL_PENETRATION_LIMIT: i32 = 4;
pub const SHOTGUN_SEED_MASK: i32 = 255;
pub const AWARD_TIME: i32 = 2000;

/// Shotgun event seed: `rand & 255` (`q3ShotgunFire`).
pub fn shotgun_seed(rand: i32) -> i32 {
    rand & SHOTGUN_SEED_MASK
}

/// Railgun loop gate: penetrate while `penetrated < 4`.
pub fn rail_penetration_ok(penetrated: i32) -> bool {
    penetrated < RAIL_PENETRATION_LIMIT
}

/// `q3RailStatistics` result: streak bookkeeping after one rail shot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RailStatistics {
    pub streak: i32,
    pub hits: i32,
    pub impressive_count: i32,
    pub reward_until: i32,
    pub awarded: bool,
}

/// Rail streak: two accuracy hits in a row earn an impressive, consuming
/// both from the streak. Zero hits reset the streak without touching the
/// saved counters (`q3RailStatistics`).
pub fn rail_statistics(streak: i32, hits: i32, impressive_count: i32, reward_until: i32, hits_this_shot: i32, time: i32) -> RailStatistics {
    if hits_this_shot == 0 {
        return RailStatistics {
            streak: 0,
            hits,
            impressive_count,
            reward_until,
            awarded: false,
        };
    }
    let streak = streak.wrapping_add(hits_this_shot);
    let awarded = streak >= 2;
    RailStatistics {
        streak: if awarded { streak - 2 } else { streak },
        hits: hits.wrapping_add(1),
        impressive_count: if awarded { impressive_count.wrapping_add(1) } else { impressive_count },
        reward_until: if awarded { time.wrapping_add(AWARD_TIME) } else { reward_until },
        awarded,
    }
}

/// Reflection endpoint: point + normalized reflection * 8192.
pub fn reflected_end(start: [f64; 3], point: [f64; 3], direction: [f64; 3]) -> [f64; 3] {
    let incoming = [
        point[0] - start[0],
        point[1] - start[1],
        point[2] - start[2],
    ];
    let dot = incoming[0] * direction[0] + incoming[1] * direction[1] + incoming[2] * direction[2];
    let refl = [
        incoming[0] + direction[0] * (-2.0 * dot),
        incoming[1] + direction[1] * (-2.0 * dot),
        incoming[2] + direction[2] * (-2.0 * dot),
    ];
    let length = (refl[0] * refl[0] + refl[1] * refl[1] + refl[2] * refl[2]).sqrt();
    let normalized = if length == 0.0 {
        refl
    } else {
        [refl[0] / length, refl[1] / length, refl[2] / length]
    };
    [
        point[0] + normalized[0] * REFLECTION_REACH,
        point[1] + normalized[1] * REFLECTION_REACH,
        point[2] + normalized[2] * REFLECTION_REACH,
    ]
}

// ---------------------------------------------------------------------------
// Live layer: Bullet_Fire / Gauntlet / Lightning dispatch over `EntityPool`.
// Ports `src/content/q3/base/game/hitscan.ts` (`q3BulletFire`,
// `q3GauntletAttack`, `q3LightningFire`) live bodies. World trace is
// approximated as a nearest-entity sphere test against `EntityPool`
// origins (mirrors `q3_weapon::WeaponRuntime::fire_live`); the
// `SURF_NOIMPACT` gate passes trivially on the sphere proxy and bullet
// spread jitter (`q3BulletEndpoint` random terms) is ignored in favor of
// the forward ray, as in `q3_weapon`. Missionpack invulnerability
// reflection reuses `q3_weapon::invulnerability_effect_live`.
// ---------------------------------------------------------------------------

use crate::game_state::{EntityPool, MAX_CLIENTS};
use crate::q3_definitions::GT_TEAM;
use crate::q3_missile::BULLET_RANGE;
use crate::q3_weapon::{
    EV_BULLET_HIT_FLESH, EV_BULLET_HIT_WALL, EV_LIGHTNINGBOLT, InvulnImpact, WeaponAttack,
    invulnerability_effect_live, ray_sphere_intersections, weapon_owned,
};

fn v3(p: [f64; 3]) -> quake_contracts::math::Vec3 {
    quake_contracts::math::Vec3 {
        x: p[0] as f32,
        y: p[1] as f32,
        z: p[2] as f32,
    }
}

/// Candidate damage gate: in-use, and either `takedamage` or a client
/// slot (client slots are damageable before `takedamage` is staged).
fn damageable_candidate(entity: &crate::game_state::GameEntity, slot: usize) -> bool {
    entity.inuse && (entity.takedamage || slot < MAX_CLIENTS)
}

/// Nearest-entity sphere proxy for `host.trace` over `EntityPool`.
/// Range is measured muzzle-to-origin (center distance): sphere-surface
/// points sit a fixed radius from the center, so hit-point distance
/// would collapse every aligned target to ~18 and break the gauntlet
/// (32) and lightning (768) range gates.
fn hitscan_target(
    pool: &EntityPool,
    muzzle: [f64; 3],
    direction: [f64; 3],
    pass: Option<usize>,
    max_range: f64,
) -> Option<(usize, f64, [f64; 3])> {
    let mut best: Option<(usize, f64, [f64; 3])> = None;
    for (slot, entity) in pool.entities.iter().enumerate() {
        if Some(slot) == pass || !damageable_candidate(entity, slot) {
            continue;
        }
        let origin = [entity.origin.x as f64, entity.origin.y as f64, entity.origin.z as f64];
        let mut dir = direction;
        let hits = ray_sphere_intersections(muzzle, 18.0, origin, &mut dir);
        let Some(first) = hits.first() else {
            continue;
        };
        let hit = *first;
        let dx = origin[0] - muzzle[0];
        let dy = origin[1] - muzzle[1];
        let dz = origin[2] - muzzle[2];
        let dist = (dx * dx + dy * dy + dz * dz).sqrt();
        if dist > max_range {
            continue;
        }
        match best {
            None => best = Some((slot, dist, hit)),
            Some((_, best_dist, _)) if dist < best_dist => best = Some((slot, dist, hit)),
            _ => {}
        }
    }
    best
}

fn emit_impact(
    pool: &mut EntityPool,
    map_start_time: i32,
    now: i32,
    point: [f64; 3],
    flesh: bool,
) {
    let event = if flesh {
        EV_BULLET_HIT_FLESH
    } else {
        EV_BULLET_HIT_WALL
    };
    pool.temp_entity(map_start_time, now as i64, v3(point), event);
}

fn normalize_or_zero(v: [f64; 3]) -> [f64; 3] {
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if len == 0.0 {
        v
    } else {
        [v[0] / len, v[1] / len, v[2] / len]
    }
}

/// Accuracy credit via `accuracy_hit` (team-split at team gametypes).
fn credit_accuracy(
    pool: &mut EntityPool,
    game_type: i32,
    shooter_slot: usize,
    target_slot: usize,
    target_health: i32,
    target_damageable: bool,
) -> bool {
    if shooter_slot >= MAX_CLIENTS || target_slot >= MAX_CLIENTS {
        return false;
    }
    let team_game = game_type >= GT_TEAM;
    let target_team = pool.clients[target_slot].sess.session_team;
    let attacker_team = pool.clients[shooter_slot].sess.session_team;
    let hit = accuracy_hit(
        team_game,
        target_damageable,
        target_slot == shooter_slot,
        true,
        true,
        target_health,
        target_team == attacker_team,
    );
    if hit && shooter_slot < pool.clients.len() {
        pool.clients[shooter_slot].accuracy_hits =
            pool.clients[shooter_slot].accuracy_hits.wrapping_add(1);
    }
    hit
}

/// Missionpack invulnerability gate: client slot with a live
/// `invulnerability_time` fires the impact sphere test.
fn invulnerable_active(pool: &EntityPool, target_slot: usize, now: i32) -> bool {
    target_slot < MAX_CLIENTS
        && target_slot < pool.clients.len()
        && pool.clients[target_slot].invulnerability_time > now
}

/// Outcome of `q3BulletFire` over `EntityPool`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BulletFireOutcome {
    pub hit_slot: Option<usize>,
    pub accuracy_hit: bool,
    pub impact_end: [f64; 3],
    pub damage: i32,
}

/// Outcome of `q3LightningFire` over `EntityPool`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LightningFireOutcome {
    pub hit_slot: Option<usize>,
    pub accuracy_hit: bool,
    pub end: [f64; 3],
    pub reflections: i32,
    pub damage: i32,
}

/// `HitscanRuntime`: product + game type for the hitscan dispatch.
#[derive(Clone, Copy, Debug)]
pub struct HitscanRuntime {
    pub missionpack: bool,
    pub game_type: i32,
}

impl HitscanRuntime {
    pub fn new(missionpack: bool, game_type: i32) -> Self {
        Self { missionpack, game_type }
    }

    pub fn with_product(product: &str, game_type: i32) -> Self {
        Self::new(product == "missionpack", game_type)
    }

    /// `q3BulletFire` over `EntityPool`.
    pub fn bullet_fire(
        &self,
        pool: &mut EntityPool,
        map_start_time: i32,
        now: i32,
        shooter_slot: usize,
        attack: &mut WeaponAttack,
        spread: f64,
        amount: f64,
    ) -> Result<BulletFireOutcome, String> {
        q3_bullet_fire_live(self, pool, map_start_time, now, shooter_slot, attack, spread, amount)
    }

    /// `q3GauntletAttack` over `EntityPool` (no accuracy credit, as in TS).
    pub fn gauntlet_attack(
        &self,
        pool: &mut EntityPool,
        map_start_time: i32,
        now: i32,
        shooter_slot: usize,
        attack: &WeaponAttack,
        quad_active: bool,
    ) -> Result<bool, String> {
        q3_gauntlet_attack_live(self, pool, map_start_time, now, shooter_slot, attack, quad_active)
    }

    /// `q3LightningFire` over `EntityPool`.
    pub fn lightning_fire(
        &self,
        pool: &mut EntityPool,
        map_start_time: i32,
        now: i32,
        shooter_slot: usize,
        attack: &mut WeaponAttack,
    ) -> Result<LightningFireOutcome, String> {
        q3_lightning_fire_live(self, pool, map_start_time, now, shooter_slot, attack)
    }

    /// Dispatch: which hitscan body a weapon takes.
    pub fn dispatch(
        &self,
        pool: &mut EntityPool,
        map_start_time: i32,
        now: i32,
        shooter_slot: usize,
        attack: &mut WeaponAttack,
        kind: HitscanKind,
    ) -> Result<HitscanOutcome, String> {
        match kind {
            HitscanKind::Bullet { spread, amount } => Ok(HitscanOutcome::Bullet(self.bullet_fire(
                pool, map_start_time, now, shooter_slot, attack, spread, amount,
            )?)),
            HitscanKind::Gauntlet { quad_active } => Ok(HitscanOutcome::Gauntlet {
                hit: self.gauntlet_attack(pool, map_start_time, now, shooter_slot, attack, quad_active)?,
            }),
            HitscanKind::Lightning => Ok(HitscanOutcome::Lightning(self.lightning_fire(
                pool, map_start_time, now, shooter_slot, attack,
            )?)),
        }
    }
}

/// Dispatch selector for the hitscan trio.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HitscanKind {
    Bullet { spread: f64, amount: f64 },
    Gauntlet { quad_active: bool },
    Lightning,
}

/// Dispatch outcome over `EntityPool`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HitscanOutcome {
    Bullet(BulletFireOutcome),
    Gauntlet { hit: bool },
    Lightning(LightningFireOutcome),
}

/// `q3BulletFire` over `EntityPool`.
pub fn q3_bullet_fire_live(
    runtime: &HitscanRuntime,
    pool: &mut EntityPool,
    map_start_time: i32,
    now: i32,
    shooter_slot: usize,
    attack: &mut WeaponAttack,
    _spread: f64,
    amount: f64,
) -> Result<BulletFireOutcome, String> {
    weapon_owned(pool, shooter_slot)?;
    let mut pass: Option<usize> = Some(shooter_slot);
    let mut end = [
        attack.muzzle[0] + attack.forward[0] * BULLET_RANGE,
        attack.muzzle[1] + attack.forward[1] * BULLET_RANGE,
        attack.muzzle[2] + attack.forward[2] * BULLET_RANGE,
    ];
    for _ in 0..TRACE_LOOP {
        let Some((slot, _dist, point)) =
            hitscan_target(pool, attack.muzzle, attack.forward, pass, BULLET_RANGE)
        else {
            emit_impact(pool, map_start_time, now, end, false);
            return Ok(BulletFireOutcome { hit_slot: None, accuracy_hit: false, impact_end: end, damage: 0 });
        };
        let flesh = slot < MAX_CLIENTS;
        let pre_health = pool.entities[slot].health;
        let target_damageable = damageable_candidate(&pool.entities[slot], slot);
        emit_impact(pool, map_start_time, now, point, flesh);
        if runtime.missionpack && invulnerable_active(pool, slot, now) {
            match invulnerability_effect_live(
                pool,
                map_start_time,
                now,
                slot,
                attack.forward,
                point,
                runtime.missionpack,
            )? {
                InvulnImpact::Hit { impact, bounce, .. } => {
                    end = reflected_end(attack.muzzle, impact, bounce);
                    attack.muzzle = impact;
                    pass = None;
                    continue;
                }
                InvulnImpact::Miss => {
                    attack.muzzle = point;
                    pass = Some(slot);
                    continue;
                }
            }
        }
        if !target_damageable {
            return Ok(BulletFireOutcome { hit_slot: None, accuracy_hit: false, impact_end: point, damage: 0 });
        }
        let damage = bullet_damage(amount, attack.quad);
        pool.entities[slot].health = pre_health.wrapping_sub(damage);
        let accuracy = credit_accuracy(
            pool,
            runtime.game_type,
            shooter_slot,
            slot,
            pre_health,
            target_damageable,
        );
        return Ok(BulletFireOutcome { hit_slot: Some(slot), accuracy_hit: accuracy, impact_end: point, damage });
    }
    Ok(BulletFireOutcome { hit_slot: None, accuracy_hit: false, impact_end: end, damage: 0 })
}

/// `q3GauntletAttack` over `EntityPool`.
pub fn q3_gauntlet_attack_live(
    runtime: &HitscanRuntime,
    pool: &mut EntityPool,
    map_start_time: i32,
    now: i32,
    shooter_slot: usize,
    attack: &WeaponAttack,
    quad_active: bool,
) -> Result<bool, String> {
    weapon_owned(pool, shooter_slot)?;
    let Some((slot, _dist, point)) =
        hitscan_target(pool, attack.muzzle, attack.forward, Some(shooter_slot), GAUNTLET_RANGE)
    else {
        return Ok(false);
    };
    if !damageable_candidate(&pool.entities[slot], slot) {
        return Ok(false);
    }
    let _ = runtime;
    let _ = quad_active;
    emit_impact(pool, map_start_time, now, point, slot < MAX_CLIENTS);
    let damage = bullet_damage(GAUNTLET_DAMAGE as f64, attack.quad);
    pool.entities[slot].health = pool.entities[slot].health.wrapping_sub(damage);
    Ok(true)
}

/// `q3LightningFire` over `EntityPool`.
pub fn q3_lightning_fire_live(
    runtime: &HitscanRuntime,
    pool: &mut EntityPool,
    map_start_time: i32,
    now: i32,
    shooter_slot: usize,
    attack: &mut WeaponAttack,
) -> Result<LightningFireOutcome, String> {
    weapon_owned(pool, shooter_slot)?;
    let mut pass: Option<usize> = Some(shooter_slot);
    let mut reflections: i32 = 0;
    for _ in 0..TRACE_LOOP {
        let end = lightning_end(attack.muzzle, attack.forward);
        let Some((slot, _dist, point)) =
            hitscan_target(pool, attack.muzzle, attack.forward, pass, LIGHTNING_RANGE)
        else {
            return Ok(LightningFireOutcome {
                hit_slot: None,
                accuracy_hit: false,
                end,
                reflections,
                damage: 0,
            });
        };
        let pre_health = pool.entities[slot].health;
        let target_damageable = damageable_candidate(&pool.entities[slot], slot);
        if runtime.missionpack && invulnerable_active(pool, slot, now) {
            match invulnerability_effect_live(
                pool,
                map_start_time,
                now,
                slot,
                attack.forward,
                point,
                runtime.missionpack,
            )? {
                InvulnImpact::Hit { impact, bounce, .. } => {
                    let next = reflected_end(attack.muzzle, impact, bounce);
                    attack.forward = normalize_or_zero([
                        next[0] - impact[0],
                        next[1] - impact[1],
                        next[2] - impact[2],
                    ]);
                    attack.muzzle = impact;
                    pass = None;
                    reflections = reflections.wrapping_add(1);
                    continue;
                }
                InvulnImpact::Miss => {
                    attack.muzzle = point;
                    pass = Some(slot);
                    continue;
                }
            }
        }
        if !target_damageable {
            emit_impact(pool, map_start_time, now, point, false);
            return Ok(LightningFireOutcome {
                hit_slot: None,
                accuracy_hit: false,
                end: point,
                reflections,
                damage: 0,
            });
        }
        let damage = bullet_damage(LIGHTNING_DAMAGE as f64, attack.quad);
        let bolt = pool.temp_entity(map_start_time, now as i64, v3(attack.muzzle), EV_LIGHTNINGBOLT);
        pool.entities[bolt].event_parm = slot as i32;
        pool.entities[slot].health = pre_health.wrapping_sub(damage);
        let accuracy = if slot < MAX_CLIENTS {
            credit_accuracy(pool, runtime.game_type, shooter_slot, slot, pre_health, true)
        } else {
            false
        };
        if slot < MAX_CLIENTS {
            emit_impact(pool, map_start_time, now, point, true);
        }
        return Ok(LightningFireOutcome {
            hit_slot: Some(slot),
            accuracy_hit: accuracy,
            end: point,
            reflections,
            damage,
        });
    }
    let end = lightning_end(attack.muzzle, attack.forward);
    Ok(LightningFireOutcome {
        hit_slot: None,
        accuracy_hit: false,
        end,
        reflections,
        damage: 0,
    })
}

#[cfg(test)]
mod q3_hitscan_tests {
    use super::*;

    #[test]
    fn constants() {
        assert_eq!(TRACE_LOOP, 10);
        assert_eq!(GAUNTLET_RANGE, 32.0);
        assert_eq!(GAUNTLET_DAMAGE, 50);
        assert_eq!(LIGHTNING_RANGE, 768.0);
        assert_eq!(LIGHTNING_DAMAGE, 8);
        assert_eq!(REFLECTION_REACH, 8192.0);
        assert_eq!(SURF_NOIMPACT, 0x10);
    }

    #[test]
    fn fire() {
        assert!(accuracy_hit(false, true, false, true, true, 10, false));
        assert!(!accuracy_hit(false, false, false, true, true, 10, false));
        assert!(!accuracy_hit(false, true, true, true, true, 10, false));
        assert!(!accuracy_hit(true, true, false, true, true, 10, true));
        assert!(!accuracy_hit(true, true, false, true, true, 0, false));
        assert!(!no_impact(0));
        assert!(no_impact(0x10));
        assert_eq!(bullet_damage(10.0, 3.0), 30);
        assert_eq!(
            lightning_end([0.0, 0.0, 0.0], [1.0, 0.0, 0.0]),
            [768.0, 0.0, 0.0]
        );
        assert_eq!(
            gauntlet_end([0.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
            [0.0, 32.0, 0.0]
        );
        let end = reflected_end([0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [1.0, 0.0, 0.0]);
        assert!((end[0] - (10.0 - 8192.0)).abs() < 1e-6);
        assert!(end[1].abs() < 1e-9);
        assert!(end[2].abs() < 1e-9);
    }

    #[test]
    fn shotgun_and_rail() {
        assert_eq!(SHOTGUN_DAMAGE, 10);
        assert_eq!(RAIL_DAMAGE, 100);
        assert_eq!(shotgun_seed(511), 255);
        assert_eq!(shotgun_seed(256), 0);
        assert_eq!(shotgun_seed(1234), 1234 & 255);
        assert!(rail_penetration_ok(3));
        assert!(!rail_penetration_ok(4));
        let zero = rail_statistics(5, 9, 2, 8000, 0, 9000);
        assert_eq!(zero.streak, 0);
        assert_eq!(zero.hits, 9);
        assert_eq!(zero.impressive_count, 2);
        assert_eq!(zero.reward_until, 8000);
        assert!(!zero.awarded);
        let first = rail_statistics(0, 0, 0, 0, 1, 1000);
        assert_eq!(first.streak, 1);
        assert_eq!(first.hits, 1);
        assert!(!first.awarded);
        let second = rail_statistics(first.streak, first.hits, first.impressive_count, first.reward_until, 1, 1000);
        assert!(second.awarded);
        assert_eq!(second.streak, 0);
        assert_eq!(second.hits, 2);
        assert_eq!(second.impressive_count, 1);
        assert_eq!(second.reward_until, 3000);
        let double = rail_statistics(1, 4, 1, 3000, 2, 5000);
        assert!(double.awarded);
        assert_eq!(double.streak, 1);
        assert_eq!(double.reward_until, 7000);
    }
}
