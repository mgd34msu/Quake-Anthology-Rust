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
pub const MASK_SHOT: i32 = 0x600_0001;
pub const DEFAULT_BULLET_SPREAD: f64 = 200.0;
pub const CHAINGUN_SPREAD: f64 = 600.0;

/// Q3 world/entity trace result (`trace_t` in `q_shared.h`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q3TraceResult {
    pub fraction: f64,
    pub end: [f64; 3],
    pub normal: [f64; 3],
    pub surface_flags: i32,
    pub contents: i32,
    pub entity_num: Option<usize>,
}

/// Host trace + RNG seam for Q3 hitscan weapons (`Bullet_Fire`, `CheckGauntletAttack`,
/// `Weapon_LightningFire`, `ShotgunPattern`, `weapon_railgun_fire`).
/// Allows BSP world occlusion, `SURF_NOIMPACT`, entity AABB traces, and deterministic
/// `crandom()` polar bullet spread.
pub trait Q3TraceHost {
    fn trace(
        &self,
        start: [f64; 3],
        end: [f64; 3],
        mins: [f64; 3],
        maxs: [f64; 3],
        excluded: &[usize],
        mask: i32,
    ) -> Q3TraceResult;

    /// Uniform random in `[0.0, 1.0)` matching Q3 `random()`.
    fn random(&mut self) -> f64;
}

/// Q3 `crandom()` in `[-1.0, 1.0)` derived from `Q3TraceHost::random`.
pub fn q3_crandom(host: &mut dyn Q3TraceHost) -> f64 {
    2.0 * (host.random() - 0.5)
}

/// Q3 `Bullet_Fire` polar spread endpoint (`g_weapon.c:285-296`):
/// `r = random() * M_PI * 2.0f; u = sin(r) * crandom() * spread * 16; r = cos(r) * crandom() * spread * 16;`
/// `end = muzzle + 8192 * 16 * forward + r * right + u * up`.
pub fn q3_bullet_endpoint(
    muzzle: [f64; 3],
    forward: [f64; 3],
    right: [f64; 3],
    up: [f64; 3],
    spread: f64,
    host: &mut dyn Q3TraceHost,
) -> [f64; 3] {
    if spread == 0.0 {
        return [
            muzzle[0] + forward[0] * BULLET_RANGE,
            muzzle[1] + forward[1] * BULLET_RANGE,
            muzzle[2] + forward[2] * BULLET_RANGE,
        ];
    }
    let angle = host.random() * std::f64::consts::TAU;
    let crand_u = q3_crandom(host);
    let crand_r = q3_crandom(host);
    let (h, v) = crate::q3_missile::bullet_offsets(angle, crand_u, crand_r, spread);
    crate::q3_weapon::bullet_endpoint(muzzle, forward, right, up, h, v)
}

/// Ray-AABB slab intersection returning `(t_enter, normal)` for `t in [0.0, 1.0]`.
fn ray_aabb_hit(
    start: [f64; 3],
    delta: [f64; 3],
    bmin: [f64; 3],
    bmax: [f64; 3],
) -> Option<(f64, [f64; 3])> {
    let mut tmin = 0.0_f64;
    let mut tmax = 1.0_f64;
    let mut hit_normal = [0.0, 0.0, 1.0];
    for axis in 0..3 {
        let d = delta[axis];
        if d.abs() < 1e-12 {
            if start[axis] < bmin[axis] || start[axis] > bmax[axis] {
                return None;
            }
        } else {
            let inv = 1.0 / d;
            let mut t1 = (bmin[axis] - start[axis]) * inv;
            let mut t2 = (bmax[axis] - start[axis]) * inv;
            let mut n = [0.0; 3];
            n[axis] = if d > 0.0 { -1.0 } else { 1.0 };
            if t1 > t2 {
                std::mem::swap(&mut t1, &mut t2);
            }
            if t1 > tmin {
                tmin = t1;
                hit_normal = n;
            }
            if t2 < tmax {
                tmax = t2;
            }
            if tmin > tmax {
                return None;
            }
        }
    }
    Some((tmin, hit_normal))
}

/// Default `Q3TraceHost` backed by an `EntityPool` snapshot using Q3 player AABBs
/// (`[-15,-15,-24]..[15,15,32]`) plus deterministic LCG RNG for Q3 polar spread.
pub struct EntityPoolTraceHost {
    boxes: Vec<(usize, [f64; 3], [f64; 3])>,
    rng: u64,
}

impl EntityPoolTraceHost {
    pub fn from_pool(pool: &EntityPool, seed: u64) -> Self {
        let mut boxes = Vec::new();
        for (slot, entity) in pool.entities.iter().enumerate() {
            if !entity.inuse || (!entity.takedamage && (slot >= MAX_CLIENTS || entity.health <= 0))
            {
                continue;
            }
            let mins = [-15.0, -15.0, -24.0];
            let maxs = [15.0, 15.0, 32.0];
            let bmin = [
                entity.origin.x as f64 + mins[0],
                entity.origin.y as f64 + mins[1],
                entity.origin.z as f64 + mins[2],
            ];
            let bmax = [
                entity.origin.x as f64 + maxs[0],
                entity.origin.y as f64 + maxs[1],
                entity.origin.z as f64 + maxs[2],
            ];
            boxes.push((slot, bmin, bmax));
        }
        Self {
            boxes,
            rng: seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407),
        }
    }
}

impl Q3TraceHost for EntityPoolTraceHost {
    fn trace(
        &self,
        start: [f64; 3],
        end: [f64; 3],
        mins: [f64; 3],
        maxs: [f64; 3],
        excluded: &[usize],
        _mask: i32,
    ) -> Q3TraceResult {
        let delta = [end[0] - start[0], end[1] - start[1], end[2] - start[2]];
        let mut best_t = 1.0_f64;
        let mut best_normal = normalize_or_zero([-delta[0], -delta[1], -delta[2]]);
        let mut best_slot: Option<usize> = None;
        for &(slot, bmin, bmax) in &self.boxes {
            if excluded.contains(&slot) {
                continue;
            }
            // Minkowski sum for swept trace box.
            let exp_min = [bmin[0] - maxs[0], bmin[1] - maxs[1], bmin[2] - maxs[2]];
            let exp_max = [bmax[0] - mins[0], bmax[1] - mins[1], bmax[2] - mins[2]];
            if let Some((t, normal)) = ray_aabb_hit(start, delta, exp_min, exp_max) {
                if t < best_t {
                    best_t = t;
                    best_normal = normal;
                    best_slot = Some(slot);
                }
            }
        }
        Q3TraceResult {
            fraction: best_t,
            end: [
                start[0] + delta[0] * best_t,
                start[1] + delta[1] * best_t,
                start[2] + delta[2] * best_t,
            ],
            normal: best_normal,
            surface_flags: 0,
            contents: 0,
            entity_num: best_slot,
        }
    }

    fn random(&mut self) -> f64 {
        self.rng = self
            .rng
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((self.rng >> 33) as f64) / ((1u64 << 31) as f64)
    }
}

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
    contact_byte, invulnerability_effect_live, weapon_owned, InvulnImpact, WeaponAttack,
    EV_BULLET_HIT_FLESH, EV_BULLET_HIT_WALL, EV_LIGHTNINGBOLT, EV_MISSILE_HIT, EV_MISSILE_MISS,
    EV_POWERUP_QUAD, EV_RAILTRAIL, EV_SHOTGUN,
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

    /// `q3BulletFire` over `EntityPool` using a `Q3TraceHost` for world/bbox trace and RNG spread.
    #[allow(clippy::too_many_arguments)]
    pub fn bullet_fire_with_host(
        &self,
        pool: &mut EntityPool,
        host: &mut dyn Q3TraceHost,
        map_start_time: i32,
        now: i32,
        shooter_slot: usize,
        attack: &mut WeaponAttack,
        spread: f64,
        amount: f64,
    ) -> Result<BulletFireOutcome, String> {
        q3_bullet_fire_with_host(
            self,
            pool,
            host,
            map_start_time,
            now,
            shooter_slot,
            attack,
            spread,
            amount,
        )
    }

    /// `q3BulletFire` over `EntityPool` (uses `EntityPoolTraceHost` AABB trace + polar spread).
    #[allow(clippy::too_many_arguments)]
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
        let mut host = EntityPoolTraceHost::from_pool(pool, (now as u64) ^ (shooter_slot as u64));
        self.bullet_fire_with_host(
            pool,
            &mut host,
            map_start_time,
            now,
            shooter_slot,
            attack,
            spread,
            amount,
        )
    }

    /// `q3GauntletAttack` over `EntityPool` using a `Q3TraceHost`.
    #[allow(clippy::too_many_arguments)]
    pub fn gauntlet_attack_with_host(
        &self,
        pool: &mut EntityPool,
        host: &dyn Q3TraceHost,
        map_start_time: i32,
        now: i32,
        shooter_slot: usize,
        attack: &WeaponAttack,
        quad_active: bool,
    ) -> Result<bool, String> {
        q3_gauntlet_attack_with_host(
            self,
            pool,
            host,
            map_start_time,
            now,
            shooter_slot,
            attack,
            quad_active,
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
        let host = EntityPoolTraceHost::from_pool(pool, (now as u64) ^ (shooter_slot as u64));
        self.gauntlet_attack_with_host(
            pool,
            &host,
            map_start_time,
            now,
            shooter_slot,
            attack,
            quad_active,
        )
    }

    /// `q3LightningFire` over `EntityPool` using a `Q3TraceHost`.
    pub fn lightning_fire_with_host(
        &self,
        pool: &mut EntityPool,
        host: &dyn Q3TraceHost,
        map_start_time: i32,
        now: i32,
        shooter_slot: usize,
        attack: &mut WeaponAttack,
    ) -> Result<LightningFireOutcome, String> {
        q3_lightning_fire_with_host(self, pool, host, map_start_time, now, shooter_slot, attack)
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
        let host = EntityPoolTraceHost::from_pool(pool, (now as u64) ^ (shooter_slot as u64));
        self.lightning_fire_with_host(pool, &host, map_start_time, now, shooter_slot, attack)
    }

    /// `q3ShotgunFire` over `EntityPool` using a `Q3TraceHost`.
    #[allow(clippy::too_many_arguments)]
    pub fn shotgun_fire_with_host(
        &self,
        pool: &mut EntityPool,
        host: &dyn Q3TraceHost,
        map_start_time: i32,
        now: i32,
        shooter_slot: usize,
        attack: &WeaponAttack,
        rand: i32,
    ) -> Result<ShotgunFireOutcome, String> {
        q3_shotgun_fire_with_host(
            self,
            pool,
            host,
            map_start_time,
            now,
            shooter_slot,
            attack,
            rand,
        )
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
        let host = EntityPoolTraceHost::from_pool(pool, (now as u64) ^ (shooter_slot as u64));
        self.shotgun_fire_with_host(pool, &host, map_start_time, now, shooter_slot, attack, rand)
    }

    /// `q3RailFire` over `EntityPool` using a `Q3TraceHost`.
    pub fn rail_fire_with_host(
        &self,
        pool: &mut EntityPool,
        host: &dyn Q3TraceHost,
        map_start_time: i32,
        now: i32,
        shooter_slot: usize,
        attack: &mut WeaponAttack,
    ) -> Result<RailFireOutcome, String> {
        q3_rail_fire_with_host(self, pool, host, map_start_time, now, shooter_slot, attack)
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
        let host = EntityPoolTraceHost::from_pool(pool, (now as u64) ^ (shooter_slot as u64));
        self.rail_fire_with_host(pool, &host, map_start_time, now, shooter_slot, attack)
    }

    /// Dispatch with a live `Q3TraceHost`.
    #[allow(clippy::too_many_arguments)]
    pub fn dispatch_with_host(
        &self,
        pool: &mut EntityPool,
        host: &mut dyn Q3TraceHost,
        map_start_time: i32,
        now: i32,
        shooter_slot: usize,
        attack: &mut WeaponAttack,
        kind: HitscanKind,
    ) -> Result<HitscanOutcome, String> {
        match kind {
            HitscanKind::Bullet { spread, amount } => {
                Ok(HitscanOutcome::Bullet(self.bullet_fire_with_host(
                    pool,
                    host,
                    map_start_time,
                    now,
                    shooter_slot,
                    attack,
                    spread,
                    amount,
                )?))
            }
            HitscanKind::Gauntlet { quad_active } => Ok(HitscanOutcome::Gauntlet {
                hit: self.gauntlet_attack_with_host(
                    pool,
                    host,
                    map_start_time,
                    now,
                    shooter_slot,
                    attack,
                    quad_active,
                )?,
            }),
            HitscanKind::Lightning => {
                Ok(HitscanOutcome::Lightning(self.lightning_fire_with_host(
                    pool,
                    host,
                    map_start_time,
                    now,
                    shooter_slot,
                    attack,
                )?))
            }
            HitscanKind::Shotgun { rand } => {
                Ok(HitscanOutcome::Shotgun(self.shotgun_fire_with_host(
                    pool,
                    host,
                    map_start_time,
                    now,
                    shooter_slot,
                    attack,
                    rand,
                )?))
            }
            HitscanKind::Rail => Ok(HitscanOutcome::Rail(self.rail_fire_with_host(
                pool,
                host,
                map_start_time,
                now,
                shooter_slot,
                attack,
            )?)),
        }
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
        let mut host = EntityPoolTraceHost::from_pool(pool, (now as u64) ^ (shooter_slot as u64));
        self.dispatch_with_host(
            pool,
            &mut host,
            map_start_time,
            now,
            shooter_slot,
            attack,
            kind,
        )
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

/// `q3BulletFire` with a live `Q3TraceHost` (BSP world occlusion, `SURF_NOIMPACT`,
/// entity AABBs, and Q3 `crandom()` polar spread).
#[allow(clippy::too_many_arguments)]
pub fn q3_bullet_fire_with_host(
    runtime: &HitscanRuntime,
    pool: &mut EntityPool,
    host: &mut dyn Q3TraceHost,
    map_start_time: i32,
    now: i32,
    shooter_slot: usize,
    attack: &mut WeaponAttack,
    spread: f64,
    amount: f64,
) -> Result<BulletFireOutcome, String> {
    weapon_owned(pool, shooter_slot)?;
    let mut excluded: Vec<usize> = vec![shooter_slot];
    let mut end = q3_bullet_endpoint(
        attack.muzzle,
        attack.forward,
        attack.right,
        attack.up,
        spread,
        host,
    );
    for _ in 0..TRACE_LOOP {
        let tr = host.trace(attack.muzzle, end, [0.0; 3], [0.0; 3], &excluded, MASK_SHOT);
        if no_impact(tr.surface_flags) {
            return Ok(BulletFireOutcome {
                hit_slot: None,
                accuracy_hit: false,
                impact_end: tr.end,
                damage: 0,
            });
        }
        let Some(slot) = tr.entity_num.filter(|&s| s < pool.entities.len()) else {
            if tr.fraction < 1.0 {
                emit_impact(pool, map_start_time, now, tr.end, false, None, tr.normal);
            }
            return Ok(BulletFireOutcome {
                hit_slot: None,
                accuracy_hit: false,
                impact_end: tr.end,
                damage: 0,
            });
        };
        let point = tr.end;
        let normal = tr.normal;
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

/// `q3BulletFire` over `EntityPool`.
#[allow(clippy::too_many_arguments)]
pub fn q3_bullet_fire_live(
    runtime: &HitscanRuntime,
    pool: &mut EntityPool,
    map_start_time: i32,
    now: i32,
    shooter_slot: usize,
    attack: &mut WeaponAttack,
    spread: f64,
    amount: f64,
) -> Result<BulletFireOutcome, String> {
    let mut host = EntityPoolTraceHost::from_pool(pool, (now as u64) ^ (shooter_slot as u64));
    q3_bullet_fire_with_host(
        runtime,
        pool,
        &mut host,
        map_start_time,
        now,
        shooter_slot,
        attack,
        spread,
        amount,
    )
}

/// `q3GauntletAttack` with a live `Q3TraceHost`.
#[allow(clippy::too_many_arguments)]
pub fn q3_gauntlet_attack_with_host(
    runtime: &HitscanRuntime,
    pool: &mut EntityPool,
    host: &dyn Q3TraceHost,
    map_start_time: i32,
    now: i32,
    shooter_slot: usize,
    attack: &WeaponAttack,
    quad_active: bool,
) -> Result<bool, String> {
    weapon_owned(pool, shooter_slot)?;
    let end = gauntlet_end(attack.muzzle, attack.forward);
    let tr = host.trace(
        attack.muzzle,
        end,
        [0.0; 3],
        [0.0; 3],
        &[shooter_slot],
        MASK_SHOT,
    );
    let Some(slot) = tr.entity_num.filter(|&s| s < pool.entities.len()) else {
        return Ok(false);
    };
    if !damageable_candidate(&pool.entities[slot], slot) {
        return Ok(false);
    }
    let _ = runtime;
    if slot < MAX_CLIENTS {
        emit_contact_hit(pool, map_start_time, now, tr.end, tr.normal);
    }
    if quad_active {
        pool.add_event(shooter_slot, EV_POWERUP_QUAD, 0, now as i64);
    }
    let damage = bullet_damage(GAUNTLET_DAMAGE as f64, attack.quad);
    pool.entities[slot].health = pool.entities[slot].health.wrapping_sub(damage);
    Ok(true)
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
    let host = EntityPoolTraceHost::from_pool(pool, (now as u64) ^ (shooter_slot as u64));
    q3_gauntlet_attack_with_host(
        runtime,
        pool,
        &host,
        map_start_time,
        now,
        shooter_slot,
        attack,
        quad_active,
    )
}

/// `q3LightningFire` with a live `Q3TraceHost`.
pub fn q3_lightning_fire_with_host(
    runtime: &HitscanRuntime,
    pool: &mut EntityPool,
    host: &dyn Q3TraceHost,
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
        let tr = host.trace(attack.muzzle, end, [0.0; 3], [0.0; 3], &excluded, MASK_SHOT);
        if runtime.missionpack && count != 0 {
            let bolt = pool.temp_entity(
                map_start_time,
                now as i64,
                v3(attack.muzzle),
                EV_LIGHTNINGBOLT,
            );
            let snapped = snap_vector(tr.end);
            pool.entities[bolt].pos2 = v3(snapped);
        }
        if no_impact(tr.surface_flags) {
            return Ok(LightningFireOutcome {
                hit_slot: None,
                accuracy_hit: false,
                end: tr.end,
                reflections,
                damage: 0,
            });
        }
        let Some(slot) = tr.entity_num.filter(|&s| s < pool.entities.len()) else {
            if tr.fraction < 1.0 {
                emit_contact_miss(pool, map_start_time, now, tr.end, tr.normal);
            }
            return Ok(LightningFireOutcome {
                hit_slot: None,
                accuracy_hit: false,
                end: tr.end,
                reflections,
                damage: 0,
            });
        };
        let point = tr.end;
        let normal = tr.normal;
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

/// `q3LightningFire` over `EntityPool`.
pub fn q3_lightning_fire_live(
    runtime: &HitscanRuntime,
    pool: &mut EntityPool,
    map_start_time: i32,
    now: i32,
    shooter_slot: usize,
    attack: &mut WeaponAttack,
) -> Result<LightningFireOutcome, String> {
    let host = EntityPoolTraceHost::from_pool(pool, (now as u64) ^ (shooter_slot as u64));
    q3_lightning_fire_with_host(
        runtime,
        pool,
        &host,
        map_start_time,
        now,
        shooter_slot,
        attack,
    )
}

/// `q3ShotgunFire` with a live `Q3TraceHost`.
#[allow(clippy::too_many_arguments)]
pub fn q3_shotgun_fire_with_host(
    runtime: &HitscanRuntime,
    pool: &mut EntityPool,
    host: &dyn Q3TraceHost,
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
    pool.entities[begin].pos2 = v3(direction);
    pool.entities[begin].owner_num = shooter_slot as i32;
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
            let tr = host.trace(start, end, [0.0; 3], [0.0; 3], &excluded, MASK_SHOT);
            if no_impact(tr.surface_flags) {
                break;
            }
            let Some(slot) = tr.entity_num.filter(|&s| s < pool.entities.len()) else {
                break;
            };
            let point = tr.end;
            let pre_health = pool.entities[slot].health;
            let target_damageable = damageable_candidate(&pool.entities[slot], slot);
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
    let host = EntityPoolTraceHost::from_pool(pool, (now as u64) ^ (shooter_slot as u64));
    q3_shotgun_fire_with_host(
        runtime,
        pool,
        &host,
        map_start_time,
        now,
        shooter_slot,
        attack,
        rand,
    )
}

/// `q3RailFire` with a live `Q3TraceHost` (world wall stops penetration; entities pierce up to 4).
pub fn q3_rail_fire_with_host(
    runtime: &HitscanRuntime,
    pool: &mut EntityPool,
    host: &dyn Q3TraceHost,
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
    let mut hit_surface = false;
    loop {
        if !shooter_alive(pool, shooter_slot) {
            break;
        }
        let tr = host.trace(attack.muzzle, end, [0.0; 3], [0.0; 3], &excluded, MASK_SHOT);
        let Some(slot) = tr.entity_num.filter(|&s| s < pool.entities.len()) else {
            last_end = Some(tr.end);
            last_normal = tr.normal;
            hit_surface = tr.fraction < 1.0 && !no_impact(tr.surface_flags);
            break;
        };
        let point = tr.end;
        let normal = tr.normal;
        let pre_health = pool.entities[slot].health;
        let target_damageable = damageable_candidate(&pool.entities[slot], slot);
        last_end = Some(point);
        last_normal = normal;
        hit_surface = !no_impact(tr.surface_flags);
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
                    InvulnImpact::Miss => {}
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
        let parm = if hit_surface {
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

/// `q3RailFire` over `EntityPool`: pierces up to 4 actor hits at 100 dmg
/// scaled, counts accuracy-eligible pierces, and emits `EV_RAILTRAIL`
/// trails on invulnerability reflections and at the final endpoint.
pub fn q3_rail_fire_live(
    runtime: &HitscanRuntime,
    pool: &mut EntityPool,
    map_start_time: i32,
    now: i32,
    shooter_slot: usize,
    attack: &mut WeaponAttack,
) -> Result<RailFireOutcome, String> {
    let host = EntityPoolTraceHost::from_pool(pool, (now as u64) ^ (shooter_slot as u64));
    q3_rail_fire_with_host(
        runtime,
        pool,
        &host,
        map_start_time,
        now,
        shooter_slot,
        attack,
    )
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
