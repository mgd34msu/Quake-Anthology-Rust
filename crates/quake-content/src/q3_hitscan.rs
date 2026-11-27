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

/// Shotgun direction: snapped forward * 4096 (`q3ShotgunFire`).
pub fn shotgun_direction(forward: [f64; 3]) -> [f64; 3] {
    snap_vector([
        forward[0] * 4096.0,
        forward[1] * 4096.0,
        forward[2] * 4096.0,
    ])
}

/// Railgun loop gate: penetrate while `penetrated < 4`.
pub fn rail_penetration_ok(penetrated: i32) -> bool {
    penetrated < RAIL_PENETRATION_LIMIT
}

/// Railgun endpoint: muzzle + forward * 8192 (`q3RailFire`).
pub fn rail_end(muzzle: [f64; 3], forward: [f64; 3]) -> [f64; 3] {
    [
        muzzle[0] + forward[0] * REFLECTION_REACH,
        muzzle[1] + forward[1] * REFLECTION_REACH,
        muzzle[2] + forward[2] * REFLECTION_REACH,
    ]
}

/// Rail trail start: muzzle + right*4 + up*(-1) (`q3RailFire` trail).
pub fn rail_trail_start(muzzle: [f64; 3], right: [f64; 3], up: [f64; 3]) -> [f64; 3] {
    [
        muzzle[0] + right[0] * 4.0 + -up[0],
        muzzle[1] + right[1] * 4.0 + -up[1],
        muzzle[2] + right[2] * 4.0 + -up[2],
    ]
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
pub fn rail_statistics(
    streak: i32,
    hits: i32,
    impressive_count: i32,
    reward_until: i32,
    hits_this_shot: i32,
    time: i32,
) -> RailStatistics {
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
        impressive_count: if awarded {
            impressive_count.wrapping_add(1)
        } else {
            impressive_count
        },
        reward_until: if awarded {
            time.wrapping_add(AWARD_TIME)
        } else {
            reward_until
        },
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
// Live layer: Bullet_Fire / Gauntlet / Lightning / Shotgun / Railgun
// dispatch over `EntityPool`.
// Ports `src/content/q3/base/game/hitscan.ts` (`q3BulletFire`,
// `q3GauntletAttack`, `q3LightningFire`, `q3ShotgunFire`, `q3RailFire`)
// live bodies. World trace is approximated as a nearest-entity sphere
// test against `EntityPool` origins (mirrors
// `q3_weapon::WeaponRuntime::fire_live`); the `SURF_NOIMPACT` gate
// passes trivially on the sphere proxy and bullet spread jitter
// (`q3BulletEndpoint` random terms) is ignored in favor of the forward
// ray, as in `q3_weapon`. Missionpack invulnerability reflection reuses
// `q3_weapon::invulnerability_effect_live`. Rail penetration emulates
// `unlink` via trace exclusion per pierced slot (linked state is left
// untouched); world `contents` has no sphere-proxy carrier, so every
// actor hit pierces up to the limit.
// ---------------------------------------------------------------------------

use crate::game_state::{q3_shotgun_endpoints, EntityPool, MAX_CLIENTS};
use crate::q3_definitions::GT_TEAM;
use crate::q3_missile::{snap_vector, snap_vector_towards, BULLET_RANGE};
use crate::q3_weapon::{
    contact_byte, contact_normal, invulnerability_effect_live, ray_sphere_intersections,
    weapon_owned, InvulnImpact, WeaponAttack, EV_BULLET_HIT_FLESH, EV_BULLET_HIT_WALL,
    EV_LIGHTNINGBOLT, EV_MISSILE_HIT, EV_MISSILE_MISS, EV_POWERUP_QUAD, EV_RAILTRAIL, EV_SHOTGUN,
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
    excluded: &[usize],
    max_range: f64,
) -> Option<(usize, f64, [f64; 3], [f64; 3])> {
    let mut best: Option<(usize, f64, [f64; 3], [f64; 3])> = None;
    for (slot, entity) in pool.entities.iter().enumerate() {
        if excluded.contains(&slot) || !damageable_candidate(entity, slot) {
            continue;
        }
        let origin = [
            entity.origin.x as f64,
            entity.origin.y as f64,
            entity.origin.z as f64,
        ];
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
        let normal = contact_normal(hit, origin);
        match best {
            None => best = Some((slot, dist, hit, normal)),
            Some((_, best_dist, _, _)) if dist < best_dist => {
                best = Some((slot, dist, hit, normal))
            }
            _ => {}
        }
    }
    best
}

/// Impact event: bullet-hit event at the impact point; flesh hits carry
/// the target slot in `event_parm`, wall hits carry
/// `directionToByte(normal)` (mirrors `q3_weapon::emit_hit_event`).
fn emit_impact(
    pool: &mut EntityPool,
    map_start_time: i32,
    now: i32,
    point: [f64; 3],
    flesh: bool,
    target: Option<usize>,
    normal: [f64; 3],
) {
    let event = if flesh {
        EV_BULLET_HIT_FLESH
    } else {
        EV_BULLET_HIT_WALL
    };
    let slot = pool.temp_entity(map_start_time, now as i64, v3(point), event);
    pool.entities[slot].event_parm = match (flesh, target) {
        (true, Some(target)) => target as i32,
        _ => contact_byte(normal),
    };
}

/// Contact `hit` event: `EV_MISSILE_HIT` with
/// `directionToByte(normal)` (mirrors `q3_weapon::emit_contact_hit`,
/// the `contactHost` seam for `hit`).
fn emit_contact_hit(
    pool: &mut EntityPool,
    map_start_time: i32,
    now: i32,
    point: [f64; 3],
    normal: [f64; 3],
) {
    let slot = pool.temp_entity(map_start_time, now as i64, v3(point), EV_MISSILE_HIT);
    pool.entities[slot].event_parm = contact_byte(normal);
}

/// Contact `miss` event: `EV_MISSILE_MISS` with
/// `directionToByte(normal)` (mirrors `q3_weapon::emit_contact_miss`,
/// the `contactHost` seam for `miss`).
fn emit_contact_miss(
    pool: &mut EntityPool,
    map_start_time: i32,
    now: i32,
    point: [f64; 3],
    normal: [f64; 3],
) {
    let slot = pool.temp_entity(map_start_time, now as i64, v3(point), EV_MISSILE_MISS);
    pool.entities[slot].event_parm = contact_byte(normal);
}

/// Host `alive()` leg: the shooter slot is still in use.
fn shooter_alive(pool: &EntityPool, slot: usize) -> bool {
    pool.entities.get(slot).is_some_and(|e| e.inuse)
}

/// Rail trail event: `EV_RAILTRAIL` placed at `trace.endpos` (`end`),
/// storing the offset muzzle (`muzzle + 4*right - 1*up`) in `pos2` (`origin2`)
/// and the shooter `client_num` in `owner_num` (g_weapon.c:525-541).
#[allow(clippy::too_many_arguments)]
fn emit_rail_trail(
    pool: &mut EntityPool,
    map_start_time: i32,
    now: i32,
    shooter_client_num: i32,
    muzzle: [f64; 3],
    right: [f64; 3],
    up: [f64; 3],
    end: [f64; 3],
    parm: i32,
) {
    let start = rail_trail_start(muzzle, right, up);
    let slot = pool.temp_entity(map_start_time, now as i64, v3(end), EV_RAILTRAIL);
    pool.entities[slot].pos2 = v3(start);
    pool.entities[slot].owner_num = shooter_client_num;
    pool.entities[slot].event_parm = parm;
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

/// Outcome of `q3ShotgunFire` over `EntityPool`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShotgunFireOutcome {
    pub seed: i32,
    pub pellets_hit: i32,
    pub accuracy_hit: bool,
    pub damage: i32,
}

/// Outcome of `q3RailFire` over `EntityPool`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RailFireOutcome {
    pub hits: i32,
    pub end: [f64; 3],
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
        Self {
            missionpack,
            game_type,
        }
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
        q3_bullet_fire_live(
            self,
            pool,
            map_start_time,
            now,
            shooter_slot,
            attack,
            spread,
            amount,
        )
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
        q3_gauntlet_attack_live(
            self,
            pool,
            map_start_time,
            now,
            shooter_slot,
            attack,
            quad_active,
        )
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

    /// `q3ShotgunFire` over `EntityPool`.
    pub fn shotgun_fire(
        &self,
        pool: &mut EntityPool,
        map_start_time: i32,
        now: i32,
        shooter_slot: usize,
        attack: &WeaponAttack,
        rand: i32,
    ) -> Result<ShotgunFireOutcome, String> {
        q3_shotgun_fire_live(self, pool, map_start_time, now, shooter_slot, attack, rand)
    }

    /// `q3RailFire` over `EntityPool`.
    pub fn rail_fire(
        &self,
        pool: &mut EntityPool,
        map_start_time: i32,
        now: i32,
        shooter_slot: usize,
        attack: &mut WeaponAttack,
    ) -> Result<RailFireOutcome, String> {
        q3_rail_fire_live(self, pool, map_start_time, now, shooter_slot, attack)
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
            HitscanKind::Bullet { spread, amount } => {
                Ok(HitscanOutcome::Bullet(self.bullet_fire(
                    pool,
                    map_start_time,
                    now,
                    shooter_slot,
                    attack,
                    spread,
                    amount,
                )?))
            }
            HitscanKind::Gauntlet { quad_active } => Ok(HitscanOutcome::Gauntlet {
                hit: self.gauntlet_attack(
                    pool,
                    map_start_time,
                    now,
                    shooter_slot,
                    attack,
                    quad_active,
                )?,
            }),
            HitscanKind::Lightning => Ok(HitscanOutcome::Lightning(self.lightning_fire(
                pool,
                map_start_time,
                now,
                shooter_slot,
                attack,
            )?)),
            HitscanKind::Shotgun { rand } => Ok(HitscanOutcome::Shotgun(self.shotgun_fire(
                pool,
                map_start_time,
                now,
                shooter_slot,
                attack,
                rand,
            )?)),
            HitscanKind::Rail => Ok(HitscanOutcome::Rail(self.rail_fire(
                pool,
                map_start_time,
                now,
                shooter_slot,
                attack,
            )?)),
        }
    }
}

/// Dispatch selector for the hitscan quintet.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HitscanKind {
    Bullet { spread: f64, amount: f64 },
    Gauntlet { quad_active: bool },
    Lightning,
    Shotgun { rand: i32 },
    Rail,
}

/// Dispatch outcome over `EntityPool`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HitscanOutcome {
    Bullet(BulletFireOutcome),
    Gauntlet { hit: bool },
    Lightning(LightningFireOutcome),
    Shotgun(ShotgunFireOutcome),
    Rail(RailFireOutcome),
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
    let mut excluded: Vec<usize> = vec![shooter_slot];
    let mut end = [
        attack.muzzle[0] + attack.forward[0] * BULLET_RANGE,
        attack.muzzle[1] + attack.forward[1] * BULLET_RANGE,
        attack.muzzle[2] + attack.forward[2] * BULLET_RANGE,
    ];
    for _ in 0..TRACE_LOOP {
        let Some((slot, _dist, point, normal)) =
            hitscan_target(pool, attack.muzzle, attack.forward, &excluded, BULLET_RANGE)
        else {
            emit_impact(pool, map_start_time, now, end, false, None, attack.forward);
            return Ok(BulletFireOutcome {
                hit_slot: None,
                accuracy_hit: false,
                impact_end: end,
                damage: 0,
            });
        };
        let flesh = slot < MAX_CLIENTS;
        let pre_health = pool.entities[slot].health;
        let target_damageable = damageable_candidate(&pool.entities[slot], slot);
        emit_impact(pool, map_start_time, now, point, flesh, Some(slot), normal);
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
                    excluded.clear();
                    continue;
                }
                InvulnImpact::Miss => {
                    attack.muzzle = point;
                    excluded = vec![slot];
                    continue;
                }
            }
        }
        if !target_damageable {
            return Ok(BulletFireOutcome {
                hit_slot: None,
                accuracy_hit: false,
                impact_end: point,
                damage: 0,
            });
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
        return Ok(BulletFireOutcome {
            hit_slot: Some(slot),
            accuracy_hit: accuracy,
            impact_end: point,
            damage,
        });
    }
    Ok(BulletFireOutcome {
        hit_slot: None,
        accuracy_hit: false,
        impact_end: end,
        damage: 0,
    })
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
    let Some((slot, _dist, point, normal)) = hitscan_target(
        pool,
        attack.muzzle,
        attack.forward,
        &[shooter_slot],
        GAUNTLET_RANGE,
    ) else {
        return Ok(false);
    };
    if !damageable_candidate(&pool.entities[slot], slot) {
        return Ok(false);
    }
    let _ = runtime;
    if slot < MAX_CLIENTS {
        emit_contact_hit(pool, map_start_time, now, point, normal);
    }
    if quad_active {
        pool.add_event(shooter_slot, EV_POWERUP_QUAD, 0, now as i64);
    }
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
    let mut excluded: Vec<usize> = vec![shooter_slot];
    let mut reflections: i32 = 0;
    for count in 0..TRACE_LOOP {
        let end = lightning_end(attack.muzzle, attack.forward);
        let traced = hitscan_target(
            pool,
            attack.muzzle,
            attack.forward,
            &excluded,
            LIGHTNING_RANGE,
        );
        if runtime.missionpack && count != 0 {
            let bolt = pool.temp_entity(
                map_start_time,
                now as i64,
                v3(attack.muzzle),
                EV_LIGHTNINGBOLT,
            );
            let snapped = snap_vector(match traced {
                Some((_, _, point, _)) => point,
                None => end,
            });
            pool.entities[bolt].pos2 = v3(snapped);
        }
        let Some((slot, _dist, point, normal)) = traced else {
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
                    excluded.clear();
                    reflections = reflections.wrapping_add(1);
                    continue;
                }
                InvulnImpact::Miss => {
                    attack.muzzle = point;
                    excluded = vec![slot];
                    continue;
                }
            }
        }
        if !target_damageable {
            emit_contact_miss(pool, map_start_time, now, point, normal);
            return Ok(LightningFireOutcome {
                hit_slot: None,
                accuracy_hit: false,
                end: point,
                reflections,
                damage: 0,
            });
        }
        let damage = bullet_damage(LIGHTNING_DAMAGE as f64, attack.quad);
        let bolt = pool.temp_entity(
            map_start_time,
            now as i64,
            v3(attack.muzzle),
            EV_LIGHTNINGBOLT,
        );
        pool.entities[bolt].event_parm = slot as i32;
        pool.entities[slot].health = pre_health.wrapping_sub(damage);
        let accuracy = if slot < MAX_CLIENTS {
            credit_accuracy(
                pool,
                runtime.game_type,
                shooter_slot,
                slot,
                pre_health,
                true,
            )
        } else {
            false
        };
        if slot < MAX_CLIENTS {
            emit_contact_hit(pool, map_start_time, now, point, normal);
        } else {
            emit_contact_miss(pool, map_start_time, now, point, normal);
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

/// `q3ShotgunFire` over `EntityPool`: 11 pellets traced from the snapped
/// direction, 10 dmg scaled per landing pellet, a single accuracy credit
/// for the first landing pellet, and the `EV_SHOTGUN` begin event carrying
/// the published seed.
pub fn q3_shotgun_fire_live(
    runtime: &HitscanRuntime,
    pool: &mut EntityPool,
    map_start_time: i32,
    now: i32,
    shooter_slot: usize,
    attack: &WeaponAttack,
    rand: i32,
) -> Result<ShotgunFireOutcome, String> {
    weapon_owned(pool, shooter_slot)?;
    let muzzle = attack.muzzle;
    let direction = shotgun_direction(attack.forward);
    let seed = shotgun_seed(rand);
    let begin = pool.temp_entity(map_start_time, now as i64, v3(muzzle), EV_SHOTGUN);
    pool.entities[begin].event_parm = seed;
    let ends = q3_shotgun_endpoints(v3(muzzle), v3(direction), seed);
    let mut pellets_hit: i32 = 0;
    let mut first_landed: Option<(usize, i32)> = None;
    let mut total_damage: i32 = 0;
    for end_vec in ends {
        if !shooter_alive(pool, shooter_slot) {
            break;
        }
        let mut start = muzzle;
        let mut end = [end_vec.x as f64, end_vec.y as f64, end_vec.z as f64];
        let mut excluded: Vec<usize> = vec![shooter_slot];
        let mut landed = false;
        for _ in 0..TRACE_LOOP {
            let dir = [end[0] - start[0], end[1] - start[1], end[2] - start[2]];
            let Some((slot, _dist, point, normal)) =
                hitscan_target(pool, start, dir, &excluded, BULLET_RANGE)
            else {
                break;
            };
            let flesh = slot < MAX_CLIENTS;
            let pre_health = pool.entities[slot].health;
            let target_damageable = damageable_candidate(&pool.entities[slot], slot);
            emit_impact(pool, map_start_time, now, point, flesh, Some(slot), normal);
            if !target_damageable {
                break;
            }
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
                        end = reflected_end(start, impact, bounce);
                        start = impact;
                        excluded.clear();
                        continue;
                    }
                    InvulnImpact::Miss => {
                        start = point;
                        excluded = vec![slot];
                        continue;
                    }
                }
            }
            let damage = bullet_damage(SHOTGUN_DAMAGE as f64, attack.quad);
            pool.entities[slot].health = pre_health.wrapping_sub(damage);
            total_damage = total_damage.wrapping_add(damage);
            if first_landed.is_none() && slot < MAX_CLIENTS && pre_health > 0 {
                first_landed = Some((slot, pre_health));
            }
            landed = true;
            break;
        }
        if landed {
            pellets_hit = pellets_hit.wrapping_add(1);
        }
    }
    let accuracy_hit = match first_landed {
        Some((slot, pre_health)) => credit_accuracy(
            pool,
            runtime.game_type,
            shooter_slot,
            slot,
            pre_health,
            true,
        ),
        None => false,
    };
    Ok(ShotgunFireOutcome {
        seed,
        pellets_hit,
        accuracy_hit,
        damage: total_damage,
    })
}

/// `q3RailFire` over `EntityPool`: pierces up to 4 actor hits at 100 dmg
/// scaled, counts accuracy-eligible pierces, and emits `EV_RAILTRAIL`
/// trails on invulnerability reflections and at the final endpoint.
/// `unlink` is emulated by accumulating pierced slots in the trace
/// exclusion list (linked state is left untouched).
pub fn q3_rail_fire_live(
    runtime: &HitscanRuntime,
    pool: &mut EntityPool,
    map_start_time: i32,
    now: i32,
    shooter_slot: usize,
    attack: &mut WeaponAttack,
) -> Result<RailFireOutcome, String> {
    weapon_owned(pool, shooter_slot)?;
    let mut end = rail_end(attack.muzzle, attack.forward);
    let mut excluded: Vec<usize> = vec![shooter_slot];
    let mut hits: i32 = 0;
    let mut total_damage: i32 = 0;
    let mut penetrated: i32 = 0;
    let mut last_end: Option<[f64; 3]> = None;
    let mut last_normal: [f64; 3] = attack.forward;
    let mut hit_actor = false;
    loop {
        if !shooter_alive(pool, shooter_slot) {
            break;
        }
        let dir = [
            end[0] - attack.muzzle[0],
            end[1] - attack.muzzle[1],
            end[2] - attack.muzzle[2],
        ];
        let range = (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2]).sqrt();
        let Some((slot, _dist, point, normal)) =
            hitscan_target(pool, attack.muzzle, dir, &excluded, range)
        else {
            last_end = Some(end);
            last_normal = attack.forward;
            hit_actor = false;
            break;
        };
        let flesh = slot < MAX_CLIENTS;
        let pre_health = pool.entities[slot].health;
        let target_damageable = damageable_candidate(&pool.entities[slot], slot);
        emit_impact(pool, map_start_time, now, point, flesh, Some(slot), normal);
        last_end = Some(point);
        last_normal = normal;
        hit_actor = true;
        if target_damageable {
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
                        let snapped = snap_vector_towards(point, attack.muzzle);
                        emit_rail_trail(
                            pool,
                            map_start_time,
                            now,
                            shooter_slot as i32,
                            attack.muzzle,
                            attack.right,
                            attack.up,
                            snapped,
                            255,
                        );
                        last_end = Some(snapped);
                        attack.muzzle = impact;
                        excluded.retain(|s| *s != shooter_slot);
                    }
                    InvulnImpact::Miss => {
                        // No muzzle/exclusion update on miss; the hit still
                        // pierces below.
                    }
                }
            } else {
                if slot < MAX_CLIENTS && pre_health > 0 {
                    hits = hits.wrapping_add(1);
                }
                let damage = bullet_damage(RAIL_DAMAGE as f64, attack.quad);
                pool.entities[slot].health = pre_health.wrapping_sub(damage);
                total_damage = total_damage.wrapping_add(damage);
            }
        }
        if !excluded.contains(&slot) {
            excluded.push(slot);
        }
        penetrated = penetrated.wrapping_add(1);
        if !rail_penetration_ok(penetrated) {
            break;
        }
    }
    if let Some(trace_end) = last_end {
        let snapped = snap_vector_towards(trace_end, attack.muzzle);
        let parm = if hit_actor {
            contact_byte(last_normal)
        } else {
            255
        };
        emit_rail_trail(
            pool,
            map_start_time,
            now,
            shooter_slot as i32,
            attack.muzzle,
            attack.right,
            attack.up,
            snapped,
            parm,
        );
        last_end = Some(snapped);
    }
    let final_end = last_end.unwrap_or(end);
    Ok(RailFireOutcome {
        hits,
        end: final_end,
        damage: total_damage,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rail_trail_places_endpos_at_origin_offset_muzzle_at_pos2_and_sets_client_num() {
        let mut pool = EntityPool::new("baseq3", 8);
        pool.entities[2].inuse = true;
        let rt = HitscanRuntime::new(false, 0);
        let mut attack = WeaponAttack {
            muzzle: [10.0, 20.0, 30.0],
            forward: [1.0, 0.0, 0.0],
            right: [0.0, 1.0, 0.0],
            up: [0.0, 0.0, 1.0],
            quad: 1.0,
        };
        let outcome = q3_rail_fire_live(&rt, &mut pool, 0, 1000, 2, &mut attack).unwrap();
        let trail = pool
            .entities
            .iter()
            .find(|e| e.inuse && e.event == EV_RAILTRAIL)
            .expect("EV_RAILTRAIL temp entity");
        assert_eq!(trail.owner_num, 2);
        // origin = trace.endpos (snapped)
        assert!((trail.origin.x as f64 - outcome.end[0]).abs() < 1.5);
        // pos2 (origin2) = muzzle + 4*right - 1*up = (10, 24, 29)
        assert!((trail.pos2.x - 10.0).abs() < 1e-4);
        assert!((trail.pos2.y - 24.0).abs() < 1e-4);
        assert!((trail.pos2.z - 29.0).abs() < 1e-4);
    }
}
