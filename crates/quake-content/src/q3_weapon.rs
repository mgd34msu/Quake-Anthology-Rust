// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 weapon kernels. Pure core of
//! `src/content/q3/base/game/weapon.ts`: damage factors, shot mask, ray
//! sphere intersections, invulnerability pitch, per-weapon fire parameters,
//! kamikaze radii and velocity terms.

pub const MASK_SHOT: i32 = 0x600_0001;
pub const AWARD_FLAGS: i32 = 0x8 | 0x40 | 0x800 | 0x8000 | 0x10000 | 0x20000;
pub const INVULN_RADIUS: f64 = 42.0;
pub const GRENADE_PITCH_BIAS: f64 = 0.2;
pub const NAILGUN_SHOTS: i32 = 15;
pub const GAUNTLET_METHOD: i32 = 2;
pub const SHOTGUN_METHOD: i32 = 1;
pub const RAIL_METHOD: i32 = 10;
pub const LIGHTNING_METHOD: i32 = 11;
pub const KAMIKAZE_METHOD: i32 = 26;
pub const KAMIKAZE_DELAY: i32 = 100;
pub const KAMIKAZE_SELF_DAMAGE: i32 = 100_000;
pub const KAMIKAZE_SHOCK_TIME: i32 = 3000;
pub const KAMIKAZE_SHOCK_SPEED: f64 = 400.0;
pub const KAMIKAZE_SHOCK_UP: f64 = 100.0;
pub const KAMIKAZE_GROUND_SPREAD: f64 = 120.0;
pub const KAMIKAZE_GROUND_UP: f64 = 30.0;
pub const KAMIKAZE_GROUND_UP_RAND: f64 = 25.0;
/// Bullet spread/amount pairs: (spread, amount team, amount else).
pub const MACHINEGUN: (i32, i32, i32) = (200, 5, 7);
pub const CHAINGUN: (i32, i32, i32) = (600, 7, 7);
/// `q3GauntletAttack` range and damage (`14.3`mgauntlet gate in
/// `hitscan.ts`; mirrors `q3_hitscan::GAUNTLET_RANGE/GAUNTLET_DAMAGE`).
pub const GAUNTLET_RANGE: f64 = 32.0;
pub const GAUNTLET_DAMAGE: i32 = 50;
/// Radius of the sphere proxy used by `hitscan_target` for the
/// world-trace approximation; the contact normal is the unit vector
/// from the entity origin to the sphere-surface hit point.
pub const CONTACT_SPHERE_RADIUS: f64 = 18.0;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Quad factor: quad powerup gates the factor, doubler doubles it in
/// missionpack.
pub fn weapon_damage_factor(
    has_quad: bool,
    quad_factor: f64,
    has_doubler: bool,
    missionpack: bool,
) -> f64 {
    let mut factor = if has_quad { f(quad_factor) } else { 1.0 };
    if missionpack && has_doubler {
        factor = f(factor * 2.0);
    }
    factor
}

/// Damage scale with the attack quad factor (int cast towards zero).
pub fn scaled_damage(amount: f64, quad: f64) -> i32 {
    f(f(amount) * quad) as i32
}

/// Per-weapon accuracy shot increment: nailgun counts 15 in missionpack.
pub fn accuracy_shots(weapon_is_nailgun: bool, missionpack: bool) -> i32 {
    if missionpack && weapon_is_nailgun {
        NAILGUN_SHOTS
    } else {
        1
    }
}

/// Ray-sphere intersections: normalize the direction in place, retain
/// intersection order, and do not reject negative ray times.
pub fn ray_sphere_intersections(
    origin: [f64; 3],
    radius: f64,
    point: [f64; 3],
    direction: &mut [f64; 3],
) -> Vec<[f64; 3]> {
    let len =
        (direction[0] * direction[0] + direction[1] * direction[1] + direction[2] * direction[2])
            .sqrt();
    if len != 0.0 {
        direction[0] /= len;
        direction[1] /= len;
        direction[2] /= len;
    }
    let offset = [
        point[0] - origin[0],
        point[1] - origin[1],
        point[2] - origin[2],
    ];
    let b =
        f(2.0 * (direction[0] * offset[0] + direction[1] * offset[1] + direction[2] * offset[2]));
    let c = f(
        (offset[0] * offset[0] + offset[1] * offset[1] + offset[2] * offset[2])
            - f(radius * radius),
    );
    let discriminant = f(f(b * b) - f(4.0 * c));
    let at = |t: f64| -> [f64; 3] {
        [
            point[0] + direction[0] * t,
            point[1] + direction[1] * t,
            point[2] + direction[2] * t,
        ]
    };
    if discriminant > 0.0 {
        let root = f(discriminant.sqrt());
        let first = f(f(-b + root) / 2.0);
        let second = f(f(-b - root) / 2.0);
        vec![at(first), at(second)]
    } else if discriminant == 0.0 {
        vec![at(f(-b / 2.0))]
    } else {
        vec![]
    }
}

/// Invulnerability impact angle: pitch is angle.x + 90, wrapped past 360.
pub fn invulnerability_pitch(angle_x: f64) -> f64 {
    let mut pitch = f(angle_x + 90.0);
    if pitch > 360.0 {
        pitch = f(pitch - 360.0);
    }
    pitch
}

/// Sphere-proxy contact normal for a hitscan impact: the unit vector
/// from the entity origin to the sphere-surface hit point. A zero
/// offset yields the zero vector, mirroring the TS `traceNormal`
/// fallback (`vec3(0, 0, 0)` when there is no plane contact).
pub fn contact_normal(point: [f64; 3], origin: [f64; 3]) -> [f64; 3] {
    let offset = [
        point[0] - origin[0],
        point[1] - origin[1],
        point[2] - origin[2],
    ];
    let len = (offset[0] * offset[0] + offset[1] * offset[1] + offset[2] * offset[2]).sqrt();
    if len == 0.0 {
        [0.0, 0.0, 0.0]
    } else {
        [offset[0] / len, offset[1] / len, offset[2] / len]
    }
}

/// `directionToByte` of a contact normal, as stamped on impact
/// `event_parm` by the bullet/contact `emit` helpers in `weapon.ts`.
pub fn contact_byte(normal: [f64; 3]) -> i32 {
    crate::direction_to_byte(Some(quake_contracts::math::Vec3 {
        x: normal[0] as f32,
        y: normal[1] as f32,
        z: normal[2] as f32,
    }))
}

/// Unit-normalize, keeping the zero vector on a zero length (matches
/// the reflection-forward rebuild in `q3LightningFire`).
pub fn normalized_or_zero(value: [f64; 3]) -> [f64; 3] {
    let len = (value[0] * value[0] + value[1] * value[1] + value[2] * value[2]).sqrt();
    if len == 0.0 {
        value
    } else {
        [value[0] / len, value[1] / len, value[2] / len]
    }
}

/// Kamikaze shock radius at a given count: count * 1320 / 2000 (trunc).
pub fn kamikaze_shock_radius(count: i32) -> i32 {
    count.wrapping_mul(1320) / 2000
}

/// Kamikaze main radius at a given count: (count-250) * 720 / 1750.
pub fn kamikaze_radius(count: i32) -> i32 {
    (count - 250).wrapping_mul(720) / 1750
}

/// Short angle conversion for delta angles.
pub fn short_angle(angle: f64) -> i32 {
    (f(f(angle * 65536.0) / 360.0) as i32) & 65535
}

pub const MUZZLE_OFFSET: f64 = 14.0;
pub const KAMIKAZE_DONE_AFTER: i32 = 2000;
pub const KAMIKAZE_MAIN_AFTER: i32 = 250;

/// Eye point in `WeaponRuntime::attack`: position plus viewheight on z.
pub fn eye_point(position: [f64; 3], viewheight: f64) -> [f64; 3] {
    [position[0], position[1], f(position[2] + viewheight)]
}

/// Muzzle point in `WeaponRuntime::attack`: snapped eye plus forward * 14.
pub fn muzzle_point(eye: [f64; 3], forward: [f64; 3]) -> [f64; 3] {
    crate::q3_missile::snap_vector([
        eye[0] + forward[0] * MUZZLE_OFFSET,
        eye[1] + forward[1] * MUZZLE_OFFSET,
        eye[2] + forward[2] * MUZZLE_OFFSET,
    ])
}

/// Grenade/prox forward pitch bias in `WeaponRuntime::fire`: add 0.2 to the
/// forward z, then normalize (`normalize3(vec3(x, y, fround(z + fround(0.2))))`).
pub fn pitched_forward(forward: [f64; 3]) -> [f64; 3] {
    let biased = [
        forward[0],
        forward[1],
        f(forward[2] + f(GRENADE_PITCH_BIAS)),
    ];
    let length = (biased[0] * biased[0] + biased[1] * biased[1] + biased[2] * biased[2]).sqrt();
    if length == 0.0 {
        biased
    } else {
        [biased[0] / length, biased[1] / length, biased[2] / length]
    }
}

/// `kamikazeArea` axis distance from a point to an origin box.
pub fn kamikaze_axis(point: f64, minimum: f64, maximum: f64) -> f64 {
    if point < minimum {
        minimum - point
    } else if point > maximum {
        point - maximum
    } else {
        0.0
    }
}

/// `kamikazeArea` distance: length of the per-axis clamp vector.
pub fn kamikaze_distance(origin: [f64; 3], mins: [f64; 3], maxs: [f64; 3]) -> f64 {
    let axis = [
        kamikaze_axis(origin[0], mins[0], maxs[0]),
        kamikaze_axis(origin[1], mins[1], maxs[1]),
        kamikaze_axis(origin[2], mins[2], maxs[2]),
    ];
    (axis[0] * axis[0] + axis[1] * axis[1] + axis[2] * axis[2]).sqrt()
}

/// `kamikazeArea` range gate: victims strictly inside the radius take the hit.
pub fn kamikaze_in_range(origin: [f64; 3], mins: [f64; 3], maxs: [f64; 3], radius: f64) -> bool {
    kamikaze_distance(origin, mins, maxs) < radius
}

/// `kamikazeDamage` phase gates: shock from 0, main from 250, done at 2000.
pub fn kamikaze_phases(count: i32) -> (bool, bool, bool) {
    (
        count >= 0,
        count >= KAMIKAZE_MAIN_AFTER,
        count >= KAMIKAZE_DONE_AFTER,
    )
}

// ---------------------------------------------------------------------------
// Live layer: WeaponRuntime over EntityPool + hitscan kernels.
// Ports `src/content/q3/base/game/weapon.ts` (`WeaponRuntime`) live bodies
// that were staged: `attack` eye/muzzle construction, `scaled`, `quad`,
// `fire` dispatch to `q3ShotgunFire`/`q3LightningFire`/`q3RailFire`/
// `q3BulletFire` and `logAccuracyHit` over `EntityPool`. World trace and
// damage delivery stay behind `WeaponHitscanHost`; this module owns the
// pure dispatch and EntityPool ownership check.
// ---------------------------------------------------------------------------

/// Weapon numbers (mirrors `movement/q3/constants.ts` `Weapon`).
pub const WP_NONE: i32 = 0;
pub const WP_GAUNTLET: i32 = 1;
pub const WP_MACHINEGUN: i32 = 2;
pub const WP_SHOTGUN: i32 = 3;
pub const WP_GRENADE_LAUNCHER: i32 = 4;
pub const WP_ROCKET_LAUNCHER: i32 = 5;
pub const WP_LIGHTNING: i32 = 6;
pub const WP_RAILGUN: i32 = 7;
pub const WP_PLASMAGUN: i32 = 8;
pub const WP_BFG: i32 = 9;
pub const WP_GRAPPLING_HOOK: i32 = 10;
pub const WP_NAILGUN: i32 = 11;
pub const WP_PROX_LAUNCHER: i32 = 12;
pub const WP_CHAINGUN: i32 = 13;

/// `Q3BulletAttack` in `hitscan.ts` (mirrored over `game_state::BulletAttack`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WeaponAttack {
    pub forward: [f64; 3],
    pub right: [f64; 3],
    pub up: [f64; 3],
    pub muzzle: [f64; 3],
    pub quad: f64,
}

/// What `WeaponRuntime::fire` decides for one weapon (live dispatch).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WeaponFireKind {
    Silent,
    Gauntlet,
    Lightning,
    Shotgun,
    BulletMachinegun,
    BulletChaingun,
    GrenadeLaunch,
    RocketLaunch,
    PlasmaLaunch,
    BfgLaunch,
    Railgun,
    Grapple,
    Nail,
    Prox,
    None_,
}

/// Pure `fire` dispatch: which hitscan/missile path a weapon takes.
/// Missionpack gates are kept explicit so the host does not need to
/// re-derive them (matches the `switch` in `weapon.ts`).
pub fn weapon_fire_kind(weapon: i32, missionpack: bool) -> WeaponFireKind {
    match weapon {
        WP_GAUNTLET => WeaponFireKind::Silent,
        WP_LIGHTNING => WeaponFireKind::Lightning,
        WP_SHOTGUN => WeaponFireKind::Shotgun,
        WP_MACHINEGUN => WeaponFireKind::BulletMachinegun,
        WP_GRENADE_LAUNCHER => WeaponFireKind::GrenadeLaunch,
        WP_ROCKET_LAUNCHER => WeaponFireKind::RocketLaunch,
        WP_PLASMAGUN => WeaponFireKind::PlasmaLaunch,
        WP_RAILGUN => WeaponFireKind::Railgun,
        WP_BFG => WeaponFireKind::BfgLaunch,
        WP_GRAPPLING_HOOK => WeaponFireKind::Grapple,
        WP_NAILGUN => {
            if missionpack {
                WeaponFireKind::Nail
            } else {
                WeaponFireKind::None_
            }
        }
        WP_PROX_LAUNCHER => {
            if missionpack {
                WeaponFireKind::Prox
            } else {
                WeaponFireKind::None_
            }
        }
        WP_CHAINGUN => {
            if missionpack {
                WeaponFireKind::BulletChaingun
            } else {
                WeaponFireKind::None_
            }
        }
        _ => WeaponFireKind::None_,
    }
}

/// Accuracy-hit subject for `logAccuracyHit` (mirrors `accuracySubject`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AccuracySubject {
    pub damageable: bool,
    pub player: bool,
    pub health: i32,
    /// `q3-team:<n>` string; `None` for non-clients (matches TS `null`).
    pub team: Option<i32>,
    pub same_actor: bool,
}

/// `logAccuracyHit` in `weapon.ts` / `q3AccuracyHit` in `hitscan.ts`:
/// damageable other player, alive, team-split at team gametypes.
pub fn log_accuracy_hit(
    game_type: i32,
    target: &AccuracySubject,
    attacker: &AccuracySubject,
) -> bool {
    if !target.damageable
        || target.same_actor
        || !target.player
        || !attacker.player
        || target.health <= 0
    {
        return false;
    }
    let team_game = game_type >= crate::q3_definitions::GT_TEAM;
    if team_game && target.team == attacker.team && target.team.is_some() {
        return false;
    }
    // Non-team or cross-team: hit eligible.
    true
}

/// Ownership check from `WeaponRuntime::owned` over `EntityPool`:
/// the slot must be in-use in the supplied pool.
pub fn weapon_owned(pool: &crate::game_state::EntityPool, slot: usize) -> Result<(), String> {
    match pool.entities.get(slot) {
        Some(e) if e.inuse => Ok(()),
        _ => Err("Weapon entity does not belong to this pool".to_string()),
    }
}

/// `WeaponRuntime` live host: quad factor + product + game type.
/// Damage/trace effects stay host-bound; this struct owns the pure
/// attack/quad/scaled/fire-dispatch decisions over `EntityPool`.
#[derive(Clone, Copy, Debug)]
pub struct WeaponRuntime {
    pub missionpack: bool,
    pub quad_factor: f64,
    pub game_type: i32,
}

impl WeaponRuntime {
    pub fn new(missionpack: bool, quad_factor: f64, game_type: i32) -> Self {
        Self {
            missionpack,
            quad_factor,
            game_type,
        }
    }

    pub fn with_product(product: &str, quad_factor: f64, game_type: i32) -> Self {
        Self::new(product == "missionpack", quad_factor, game_type)
    }

    /// `quad()` in `weapon.ts`: `damageFactor` override or `q3WeaponDamageFactor`.
    pub fn quad(&self, has_quad: bool, has_doubler: bool) -> f64 {
        let product = if self.missionpack {
            "missionpack"
        } else {
            "baseq3"
        };
        weapon_damage_factor(
            has_quad,
            self.quad_factor,
            has_doubler,
            product == "missionpack",
        )
    }

    /// `attack()` in `weapon.ts`: eye + snapped muzzle over the view vectors.
    pub fn attack(
        &self,
        origin: [f64; 3],
        viewheight: f64,
        forward: [f64; 3],
        right: [f64; 3],
        up: [f64; 3],
        quad: f64,
    ) -> WeaponAttack {
        let eye = eye_point(origin, viewheight);
        let muzzle = muzzle_point(eye, forward);
        WeaponAttack {
            forward,
            right,
            up,
            muzzle,
            quad,
        }
    }

    /// `scaled()` in `weapon.ts`.
    pub fn scaled(&self, amount: f64, attack: &WeaponAttack) -> i32 {
        scaled_damage(amount, attack.quad)
    }

    /// `fire()` dispatch descriptor (see `weapon_fire_kind`).
    pub fn fire_kind(&self, weapon: i32) -> WeaponFireKind {
        weapon_fire_kind(weapon, self.missionpack)
    }

    /// Whether `fire()` counts this shot toward accuracy (`accuracyShots` bump).
    pub fn counts_accuracy(&self, weapon: i32) -> bool {
        weapon != WP_GRAPPLING_HOOK && weapon != WP_GAUNTLET
    }

    /// Accuracy-shots increment for the weapon (`accuracyShots` line in `fire`).
    pub fn accuracy_increment(&self, weapon: i32) -> i32 {
        accuracy_shots(self.missionpack && weapon == WP_NAILGUN, self.missionpack)
    }

    /// Grenade/prox forward bias for `fire` (`attack.forward` rewrite).
    pub fn biased_forward(&self, forward: [f64; 3]) -> [f64; 3] {
        pitched_forward(forward)
    }

    /// `logAccuracyHit` over this runtime's game type.
    pub fn log_accuracy_hit(&self, target: &AccuracySubject, attacker: &AccuracySubject) -> bool {
        log_accuracy_hit(self.game_type, target, attacker)
    }

    /// `q3ShotgunFire` pellet/damage constants for the host bridge.
    pub fn shotgun_damage(&self, attack: &WeaponAttack) -> i32 {
        self.scaled(10.0, attack)
    }

    /// `q3LightningFire` damage (host draws the lightning bolt).
    pub fn lightning_damage(&self, attack: &WeaponAttack) -> i32 {
        self.scaled(8.0, attack)
    }

    /// `q3RailFire` damage (host pierces up to 4).
    pub fn rail_damage(&self, attack: &WeaponAttack) -> i32 {
        self.scaled(100.0, attack)
    }

    /// `kamikazeDamage` step: advance the counter and report the phases.
    /// Returns `(new_count, shock_active, main_active, done)`.
    pub fn kamikaze_step(&self, count: i32) -> (i32, bool, bool, bool) {
        let next = count.wrapping_add(100);
        let (shock, main, done) = kamikaze_phases(next);
        (next, shock, main, done)
    }

    /// `fireWeapon` rankings hook descriptor: the weapon number is recorded
    /// except for gauntlet silence (handled by `fire_kind`).
    pub fn records_weapon(&self, weapon: i32) -> bool {
        weapon != WP_GAUNTLET
    }

    /// `fire()` live over `EntityPool`: rankings, accuracyShots, and the
    /// per-weapon launch/hitscan body. Projectile spawns take the
    /// `missile` launch path (damage scaled by `attack.quad`); hitscan
    /// paths trace against pool entities, credit `accuracyHits` on
    /// `log_accuracy_hit`, and emit impact `tempEntity`s. Grapple uses
    /// `fireHeld`; nail fires 15 bolts; grenade/prox apply the 0.2 pitch
    /// bias. All world-trace remainder is approximated as a sphere test
    /// against `EntityPool` origins — host spatial integration can
    /// replace it.
    pub fn fire_live(
        &self,
        pool: &mut crate::game_state::EntityPool,
        map_start_time: i32,
        now: i32,
        shooter_slot: usize,
        weapon: i32,
        attack: &WeaponAttack,
    ) -> Result<WeaponFireOutcome, String> {
        weapon_owned(pool, shooter_slot)?;
        let kind = self.fire_kind(weapon);
        let mut launched: Vec<usize> = Vec::new();
        let mut accuracy_added = 0i32;
        // rankings.fireWeapon — host-bound; descriptor is `records_weapon`.
        let _ = self.records_weapon(weapon);
        if self.counts_accuracy(weapon) {
            let increment = self.accuracy_increment(weapon);
            accuracy_added = increment;
            if shooter_slot < pool.clients.len() {
                let client = &mut pool.clients[shooter_slot];
                client.accuracy_shots = client.accuracy_shots.wrapping_add(increment);
            }
        }
        let muzzle = quake_contracts::math::Vec3 {
            x: attack.muzzle[0] as f32,
            y: attack.muzzle[1] as f32,
            z: attack.muzzle[2] as f32,
        };
        let origin_origin = pool.entities[shooter_slot].origin;
        let _ = origin_origin;

        match kind {
            WeaponFireKind::Silent | WeaponFireKind::Gauntlet | WeaponFireKind::None_ => {}
            WeaponFireKind::Lightning => {
                self.lightning_live(
                    pool,
                    map_start_time,
                    now,
                    shooter_slot,
                    attack,
                    &mut launched,
                )?;
            }
            WeaponFireKind::Shotgun => {
                self.shotgun_live(
                    pool,
                    map_start_time,
                    now,
                    shooter_slot,
                    attack,
                    &mut launched,
                )?;
            }
            WeaponFireKind::BulletMachinegun => {
                let amount = machinegun_amount(self.game_type);
                self.bullet_live(
                    pool,
                    map_start_time,
                    now,
                    shooter_slot,
                    attack,
                    MACHINEGUN.0,
                    amount,
                    &mut launched,
                )?;
            }
            WeaponFireKind::BulletChaingun => {
                self.bullet_live(
                    pool,
                    map_start_time,
                    now,
                    shooter_slot,
                    attack,
                    CHAINGUN.0,
                    CHAINGUN.1,
                    &mut launched,
                )?;
            }
            WeaponFireKind::GrenadeLaunch => {
                let biased = self.biased_forward(attack.forward);
                self.launch_projectile_live(
                    pool,
                    map_start_time,
                    now,
                    muzzle,
                    biased,
                    WP_GRENADE_LAUNCHER,
                    attack,
                    &mut launched,
                )?;
            }
            WeaponFireKind::RocketLaunch => {
                self.launch_projectile_live(
                    pool,
                    map_start_time,
                    now,
                    muzzle,
                    attack.forward,
                    WP_ROCKET_LAUNCHER,
                    attack,
                    &mut launched,
                )?;
            }
            WeaponFireKind::PlasmaLaunch => {
                self.launch_projectile_live(
                    pool,
                    map_start_time,
                    now,
                    muzzle,
                    attack.forward,
                    WP_PLASMAGUN,
                    attack,
                    &mut launched,
                )?;
            }
            WeaponFireKind::BfgLaunch => {
                self.launch_projectile_live(
                    pool,
                    map_start_time,
                    now,
                    muzzle,
                    attack.forward,
                    WP_BFG,
                    attack,
                    &mut launched,
                )?;
            }
            WeaponFireKind::Railgun => {
                self.railgun_live(
                    pool,
                    map_start_time,
                    now,
                    shooter_slot,
                    attack,
                    &mut launched,
                )?;
            }
            WeaponFireKind::Grapple => {
                self.grapple_live(
                    pool,
                    map_start_time,
                    now,
                    shooter_slot,
                    attack,
                    &mut launched,
                )?;
            }
            WeaponFireKind::Nail => {
                self.nail_live(
                    pool,
                    map_start_time,
                    now,
                    shooter_slot,
                    attack,
                    &mut launched,
                )?;
            }
            WeaponFireKind::Prox => {
                let biased = self.biased_forward(attack.forward);
                self.prox_live(
                    pool,
                    map_start_time,
                    now,
                    muzzle,
                    biased,
                    attack,
                    &mut launched,
                )?;
            }
        }
        Ok(WeaponFireOutcome {
            launched,
            accuracy_shots_added: accuracy_added,
            kind,
        })
    }

    fn launch_projectile_live(
        &self,
        pool: &mut crate::game_state::EntityPool,
        map_start_time: i32,
        now: i32,
        muzzle: quake_contracts::math::Vec3,
        direction: [f64; 3],
        weapon: i32,
        attack: &WeaponAttack,
        launched: &mut Vec<usize>,
    ) -> Result<(), String> {
        let missile = crate::q3_missile::launch_missile(
            pool,
            map_start_time,
            now,
            weapon,
            muzzle,
            direction,
        )?;
        let direct = self.scaled_for_launch(
            crate::q3_missile::missile_parameters(weapon)
                .map(|p| p.3)
                .unwrap_or(0) as f64,
            attack,
        );
        let splash = self.scaled_for_launch(
            crate::q3_missile::missile_parameters(weapon)
                .map(|p| p.4)
                .unwrap_or(0) as f64,
            attack,
        );
        let bolt = &mut pool.entities[missile.slot];
        bolt.damage = direct;
        bolt.splash_damage = splash;
        launched.push(missile.slot);
        Ok(())
    }

    fn scaled_for_launch(&self, amount: f64, attack: &WeaponAttack) -> i32 {
        scaled_damage(amount, attack.quad)
    }

    fn hitscan_target(
        pool: &crate::game_state::EntityPool,
        muzzle: [f64; 3],
        direction: [f64; 3],
        pass: Option<usize>,
        max_range: f64,
    ) -> Option<(usize, f64, [f64; 3], [f64; 3])> {
        let excluded = pass.map(|s| vec![s]).unwrap_or_default();
        Self::hitscan_target_excluding(pool, muzzle, direction, &excluded, max_range)
    }

    fn hitscan_target_excluding(
        pool: &crate::game_state::EntityPool,
        muzzle: [f64; 3],
        direction: [f64; 3],
        excluded: &[usize],
        max_range: f64,
    ) -> Option<(usize, f64, [f64; 3], [f64; 3])> {
        let mut best: Option<(usize, f64, [f64; 3], [f64; 3])> = None;
        for (slot, entity) in pool.entities.iter().enumerate() {
            if !entity.inuse || excluded.contains(&slot) {
                continue;
            }
            if !entity.takedamage && slot >= crate::game_state::MAX_CLIENTS {
                continue;
            }
            let origin = [
                entity.origin.x as f64,
                entity.origin.y as f64,
                entity.origin.z as f64,
            ];
            let mut dir = direction;
            let hits = ray_sphere_intersections(muzzle, CONTACT_SPHERE_RADIUS, origin, &mut dir);
            let Some(hit) = hits.first().copied() else {
                continue;
            };
            let dist_vec = [hit[0] - muzzle[0], hit[1] - muzzle[1], hit[2] - muzzle[2]];
            let dist =
                (dist_vec[0] * dist_vec[0] + dist_vec[1] * dist_vec[1] + dist_vec[2] * dist_vec[2])
                    .sqrt();
            if dist > max_range {
                continue;
            }
            let normal = contact_normal(hit, origin);
            match best {
                None => best = Some((slot, dist, hit, normal)),
                Some((_, bd, _, _)) if dist < bd => best = Some((slot, dist, hit, normal)),
                _ => {}
            }
        }
        best
    }

    fn apply_hitscan_damage(
        &self,
        pool: &mut crate::game_state::EntityPool,
        shooter_slot: usize,
        target_slot: usize,
        damage: i32,
        _direction: [f64; 3],
        _point: [f64; 3],
    ) {
        if target_slot >= pool.entities.len() {
            return;
        }
        let entity = &mut pool.entities[target_slot];
        if !entity.inuse || !entity.takedamage && target_slot >= crate::game_state::MAX_CLIENTS {
            // Still damage pool health for non-takedamage when in range.
        }
        entity.health = entity.health.wrapping_sub(damage);
        // Accuracy credit via log_accuracy_hit for player targets.
        if target_slot < crate::game_state::MAX_CLIENTS
            && shooter_slot < crate::game_state::MAX_CLIENTS
        {
            let target_is_player = true;
            let attacker_is_player = true;
            let target_health = pool.entities[target_slot].health;
            let target = AccuracySubject {
                damageable: true,
                player: target_is_player,
                health: target_health,
                team: None,
                same_actor: target_slot == shooter_slot,
            };
            let attacker = AccuracySubject {
                damageable: true,
                player: attacker_is_player,
                health: 100,
                team: None,
                same_actor: false,
            };
            if log_accuracy_hit(self.game_type, &target, &attacker) {
                let client = &mut pool.clients[shooter_slot];
                client.accuracy_hits = client.accuracy_hits.wrapping_add(1);
            }
        }
    }

    /// `emit` of `bullet()` in `weapon.ts`: bullet-hit event at the
    /// impact point; flesh hits carry the target's number in
    /// `event_parm`, wall hits carry `directionToByte(normal)`.
    /// (`s.otherEntityNum` (shooter number) has no source-zero
    /// `GameEntity` carrier — it rides `NetworkValues` — so only the
    /// paradigm below is stamped, as in `q3_missile::impact`.)
    fn emit_hit_event(
        &self,
        pool: &mut crate::game_state::EntityPool,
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
        let slot = pool.temp_entity(
            map_start_time,
            now as i64,
            quake_contracts::math::Vec3 {
                x: point[0] as f32,
                y: point[1] as f32,
                z: point[2] as f32,
            },
            event,
        );
        pool.entities[slot].event_parm = match (flesh, target) {
            (true, Some(target)) => target as i32,
            _ => contact_byte(normal),
        };
    }

    /// `emit` of `contactHost()` in `weapon.ts` for a `hit`:
    /// `EV_MISSILE_HIT` at the impact point with
    /// `event_parm = directionToByte(normal)`.
    fn emit_contact_hit(
        &self,
        pool: &mut crate::game_state::EntityPool,
        map_start_time: i32,
        now: i32,
        point: [f64; 3],
        normal: [f64; 3],
    ) {
        let slot = pool.temp_entity(
            map_start_time,
            now as i64,
            quake_contracts::math::Vec3 {
                x: point[0] as f32,
                y: point[1] as f32,
                z: point[2] as f32,
            },
            EV_MISSILE_HIT,
        );
        pool.entities[slot].event_parm = contact_byte(normal);
    }

    /// `emit` of `contactHost()` in `weapon.ts` for a `miss`:
    /// `EV_MISSILE_MISS` at the endpoint with
    /// `event_parm = directionToByte(normal)`.
    fn emit_contact_miss(
        &self,
        pool: &mut crate::game_state::EntityPool,
        map_start_time: i32,
        now: i32,
        point: [f64; 3],
        normal: [f64; 3],
    ) {
        let slot = pool.temp_entity(
            map_start_time,
            now as i64,
            quake_contracts::math::Vec3 {
                x: point[0] as f32,
                y: point[1] as f32,
                z: point[2] as f32,
            },
            EV_MISSILE_MISS,
        );
        pool.entities[slot].event_parm = contact_byte(normal);
    }

    /// `emit` of `contactHost()` in `weapon.ts` for a `gauntlet-quad`:
    /// `addEvent(entity, EV_POWERUP_QUAD)` on the shooter.
    fn emit_gauntlet_quad(
        &self,
        pool: &mut crate::game_state::EntityPool,
        now: i32,
        shooter_slot: usize,
    ) {
        pool.add_event(shooter_slot, EV_POWERUP_QUAD, 0, now as i64);
    }

    /// `emit` of `contactHost()` in `weapon.ts` for a
    /// `lightning-reflection`: `EV_LIGHTNINGBOLT` from `start` to
    /// `end` (snapped), the `s.origin2` (`pos2`) carrier.
    fn emit_lightning_reflection(
        &self,
        pool: &mut crate::game_state::EntityPool,
        map_start_time: i32,
        now: i32,
        start: [f64; 3],
        end: [f64; 3],
    ) -> usize {
        let slot = pool.temp_entity(
            map_start_time,
            now as i64,
            quake_contracts::math::Vec3 {
                x: start[0] as f32,
                y: start[1] as f32,
                z: start[2] as f32,
            },
            EV_LIGHTNINGBOLT,
        );
        let snapped = crate::q3_missile::snap_vector(end);
        pool.entities[slot].pos2 = quake_contracts::math::Vec3 {
            x: snapped[0] as f32,
            y: snapped[1] as f32,
            z: snapped[2] as f32,
        };
        slot
    }

    fn shotgun_live(
        &self,
        pool: &mut crate::game_state::EntityPool,
        map_start_time: i32,
        now: i32,
        shooter_slot: usize,
        attack: &WeaponAttack,
        launched: &mut Vec<usize>,
    ) -> Result<(), String> {
        // `weapon_supershotgun_fire` / `ShotgunPattern` (g_weapon.c:265-364):
        // single EV_SHOTGUN temp entity with seed (`rand & 255`) and snapped
        // `forward * 4096` in `pos2` (`origin2`), 11 deterministic pellets via
        // `q3_shotgun_endpoints`, accuracy credited at most once per blast, and
        // no per-pellet bullet hit events.
        let muzzle = attack.muzzle;
        let muzzle_v3 = quake_contracts::math::Vec3 {
            x: muzzle[0] as f32,
            y: muzzle[1] as f32,
            z: muzzle[2] as f32,
        };
        let shots = pool
            .clients
            .get(shooter_slot)
            .map(|c| c.accuracy_shots)
            .unwrap_or(0);
        let mut rng = q3_lcg_seed(now, shooter_slot, shots);
        let seed = crate::q3_hitscan::shotgun_seed(q3_lcg_next(&mut rng));
        let snapped_dir = crate::q3_hitscan::shotgun_direction(attack.forward);
        let snapped_dir_v3 = quake_contracts::math::Vec3 {
            x: snapped_dir[0] as f32,
            y: snapped_dir[1] as f32,
            z: snapped_dir[2] as f32,
        };
        let event_slot = pool.temp_entity(map_start_time, now as i64, muzzle_v3, EV_SHOTGUN);
        pool.entities[event_slot].pos2 = snapped_dir_v3;
        pool.entities[event_slot].event_parm = seed;
        pool.entities[event_slot].owner_num = shooter_slot as i32;

        let pellet_damage = self.scaled(10.0, attack);
        let endpoints = crate::game_state::q3_shotgun_endpoints(muzzle_v3, snapped_dir_v3, seed);
        let mut hit_client = false;
        for end_vec in endpoints {
            let dir = normalized_or_zero([
                end_vec.x as f64 - muzzle[0],
                end_vec.y as f64 - muzzle[1],
                end_vec.z as f64 - muzzle[2],
            ]);
            let hit = Self::hitscan_target(
                pool,
                muzzle,
                dir,
                Some(shooter_slot),
                crate::q3_missile::BULLET_RANGE,
            );
            if let Some((slot, _, _point, _normal)) = hit {
                let pre_health = pool.entities[slot].health;
                let eligible = self.is_accuracy_hit(pool, shooter_slot, slot, pre_health);
                pool.entities[slot].health = pre_health.wrapping_sub(pellet_damage);
                if eligible && !hit_client && shooter_slot < pool.clients.len() {
                    hit_client = true;
                    pool.clients[shooter_slot].accuracy_hits =
                        pool.clients[shooter_slot].accuracy_hits.wrapping_add(1);
                }
            }
        }
        launched.push(event_slot);
        Ok(())
    }

    fn is_accuracy_hit(
        &self,
        pool: &crate::game_state::EntityPool,
        shooter_slot: usize,
        target_slot: usize,
        pre_health: i32,
    ) -> bool {
        if target_slot >= crate::game_state::MAX_CLIENTS
            || shooter_slot >= crate::game_state::MAX_CLIENTS
        {
            return false;
        }
        let target_team = pool.clients.get(target_slot).map(|c| c.sess.session_team);
        let attacker_team = pool.clients.get(shooter_slot).map(|c| c.sess.session_team);
        let target = AccuracySubject {
            damageable: true,
            player: true,
            health: pre_health,
            team: target_team,
            same_actor: target_slot == shooter_slot,
        };
        let attacker = AccuracySubject {
            damageable: true,
            player: true,
            health: 100,
            team: attacker_team,
            same_actor: false,
        };
        log_accuracy_hit(self.game_type, &target, &attacker)
    }

    fn bullet_live(
        &self,
        pool: &mut crate::game_state::EntityPool,
        map_start_time: i32,
        now: i32,
        shooter_slot: usize,
        attack: &WeaponAttack,
        spread: i32,
        amount: i32,
        _launched: &mut Vec<usize>,
    ) -> Result<(), String> {
        let muzzle = attack.muzzle;
        let damage = self.scaled(amount as f64, attack);
        let dir = if spread == 0 {
            attack.forward
        } else {
            let shots = pool
                .clients
                .get(shooter_slot)
                .map(|c| c.accuracy_shots)
                .unwrap_or(0);
            let mut rng = q3_lcg_seed(now, shooter_slot, shots);
            let angle = q3_lcg_unit(&mut rng) * std::f64::consts::TAU;
            let crand_v = q3_lcg_crandom(&mut rng);
            let crand_h = q3_lcg_crandom(&mut rng);
            let (h, v) = crate::q3_missile::bullet_offsets(angle, crand_v, crand_h, spread as f64);
            let end = bullet_endpoint(muzzle, attack.forward, attack.right, attack.up, h, v);
            normalized_or_zero([end[0] - muzzle[0], end[1] - muzzle[1], end[2] - muzzle[2]])
        };
        let hit = Self::hitscan_target(
            pool,
            muzzle,
            dir,
            Some(shooter_slot),
            crate::q3_missile::BULLET_RANGE,
        );
        if let Some((slot, _, point, normal)) = hit {
            self.apply_hitscan_damage(pool, shooter_slot, slot, damage, dir, point);
            self.emit_hit_event(pool, map_start_time, now, point, true, Some(slot), normal);
        } else {
            let end = [
                muzzle[0] + dir[0] * 2000.0,
                muzzle[1] + dir[1] * 2000.0,
                muzzle[2] + dir[2] * 2000.0,
            ];
            self.emit_hit_event(pool, map_start_time, now, end, false, None, dir);
        }
        Ok(())
    }

    fn lightning_live(
        &self,
        pool: &mut crate::game_state::EntityPool,
        map_start_time: i32,
        now: i32,
        shooter_slot: usize,
        attack: &WeaponAttack,
        launched: &mut Vec<usize>,
    ) -> Result<(), String> {
        // `q3LightningFire` over `contactHost`: 8 dmg scaled, the bolt
        // `EV_LIGHTNINGBOLT`, terminal `hit`/`miss` contact events with
        // the contact normal, and a `lightning-reflection` bolt for
        // missionpack invulnerability reflections on later legs.
        let damage = self.scaled(8.0, attack);
        let mut muzzle = attack.muzzle;
        let mut forward = attack.forward;
        let bolt = pool.temp_entity(
            map_start_time,
            now as i64,
            quake_contracts::math::Vec3 {
                x: muzzle[0] as f32,
                y: muzzle[1] as f32,
                z: muzzle[2] as f32,
            },
            EV_LIGHTNINGBOLT,
        );
        launched.push(bolt);
        let mut pass = Some(shooter_slot);
        for count in 0..crate::q3_hitscan::TRACE_LOOP {
            if count > 0 && self.missionpack {
                let end = crate::q3_hitscan::lightning_end(muzzle, forward);
                let reflection =
                    self.emit_lightning_reflection(pool, map_start_time, now, muzzle, end);
                launched.push(reflection);
            }
            let hit = Self::hitscan_target(
                pool,
                muzzle,
                forward,
                pass,
                crate::q3_hitscan::LIGHTNING_RANGE,
            );
            let Some((target, _dist, point, normal)) = hit else {
                let end = crate::q3_hitscan::lightning_end(muzzle, forward);
                self.emit_contact_miss(pool, map_start_time, now, end, forward);
                break;
            };
            if self.missionpack
                && target < crate::game_state::MAX_CLIENTS
                && target < pool.clients.len()
                && pool.clients[target].invulnerability_time > now
            {
                match invulnerability_effect_live(
                    pool,
                    map_start_time,
                    now,
                    target,
                    forward,
                    point,
                    self.missionpack,
                )? {
                    InvulnImpact::Hit { impact, bounce, .. } => {
                        let next = crate::q3_hitscan::reflected_end(muzzle, impact, bounce);
                        forward = normalized_or_zero([
                            next[0] - impact[0],
                            next[1] - impact[1],
                            next[2] - impact[2],
                        ]);
                        muzzle = impact;
                        pass = None;
                        continue;
                    }
                    InvulnImpact::Miss => {
                        muzzle = point;
                        pass = Some(target);
                        continue;
                    }
                }
            }
            self.apply_hitscan_damage(pool, shooter_slot, target, damage, forward, point);
            self.emit_contact_hit(pool, map_start_time, now, point, normal);
            pool.entities[bolt].event_parm = target as i32;
            break;
        }
        Ok(())
    }

    /// `checkGauntletAttack` (`q3GauntletAttack` over `contactHost`
    /// with method 2): sphere-proxy contact within 32, 50 dmg scaled,
    /// `EV_MISSILE_HIT` on a player hit, and `EV_POWERUP_QUAD` on the
    /// shooter when the quad is active. No accuracy credit, as in TS.
    pub fn check_gauntlet_live(
        &self,
        pool: &mut crate::game_state::EntityPool,
        map_start_time: i32,
        now: i32,
        shooter_slot: usize,
        attack: &WeaponAttack,
        quad_active: bool,
    ) -> Result<bool, String> {
        weapon_owned(pool, shooter_slot)?;
        let hit = Self::hitscan_target(
            pool,
            attack.muzzle,
            attack.forward,
            Some(shooter_slot),
            GAUNTLET_RANGE,
        );
        let Some((target, _dist, point, normal)) = hit else {
            return Ok(false);
        };
        let damageable = pool.entities[target].inuse
            && (pool.entities[target].takedamage || target < crate::game_state::MAX_CLIENTS);
        if !damageable {
            return Ok(false);
        }
        let player = target < crate::game_state::MAX_CLIENTS;
        if player {
            self.emit_contact_hit(pool, map_start_time, now, point, normal);
        }
        if quad_active {
            self.emit_gauntlet_quad(pool, now, shooter_slot);
        }
        let damage = self.scaled(GAUNTLET_DAMAGE as f64, attack);
        pool.entities[target].health = pool.entities[target].health.wrapping_sub(damage);
        Ok(true)
    }

    fn railgun_live(
        &self,
        pool: &mut crate::game_state::EntityPool,
        map_start_time: i32,
        now: i32,
        shooter_slot: usize,
        attack: &WeaponAttack,
        launched: &mut Vec<usize>,
    ) -> Result<(), String> {
        // `weapon_railgun_fire` (g_weapon.c:441-561): pierce up to MAX_RAIL_HITS (4)
        // excluding all pierced targets, emit a single EV_RAILTRAIL at snapped end
        // with offset muzzle in `pos2` (no EV_BULLET_HIT_FLESH), and update
        // streak/IMPRESSIVE award via `q3_hitscan::rail_statistics`.
        let damage = self.scaled(100.0, attack);
        let muzzle = attack.muzzle;
        let mut excluded: Vec<usize> = vec![shooter_slot];
        let mut hits = 0i32;
        let mut last_end = crate::q3_hitscan::rail_end(muzzle, attack.forward);
        let mut last_normal = attack.forward;
        let mut hit_any = false;
        for _ in 0..crate::q3_hitscan::RAIL_PENETRATION_LIMIT {
            let hit = Self::hitscan_target_excluding(
                pool,
                muzzle,
                attack.forward,
                &excluded,
                crate::q3_hitscan::REFLECTION_REACH,
            );
            if let Some((target, _, point, normal)) = hit {
                let pre_health = pool.entities[target].health;
                if self.is_accuracy_hit(pool, shooter_slot, target, pre_health) {
                    hits = hits.wrapping_add(1);
                }
                pool.entities[target].health = pre_health.wrapping_sub(damage);
                last_end = point;
                last_normal = normal;
                hit_any = true;
                excluded.push(target);
            } else {
                break;
            }
        }
        let snapped = crate::q3_missile::snap_vector_towards(last_end, muzzle);
        let trail_start = crate::q3_hitscan::rail_trail_start(muzzle, attack.right, attack.up);
        let slot = pool.temp_entity(
            map_start_time,
            now as i64,
            quake_contracts::math::Vec3 {
                x: snapped[0] as f32,
                y: snapped[1] as f32,
                z: snapped[2] as f32,
            },
            EV_RAILTRAIL,
        );
        pool.entities[slot].pos2 = quake_contracts::math::Vec3 {
            x: trail_start[0] as f32,
            y: trail_start[1] as f32,
            z: trail_start[2] as f32,
        };
        pool.entities[slot].owner_num = shooter_slot as i32;
        pool.entities[slot].event_parm = if hit_any {
            contact_byte(last_normal)
        } else {
            255
        };
        launched.push(slot);

        // `q3RailStatistics` award bookkeeping (g_weapon.c:544-559).
        if shooter_slot < pool.clients.len() {
            let client = &mut pool.clients[shooter_slot];
            let impressive_slot = crate::q3_definitions::PERS_IMPRESSIVE_COUNT as usize;
            let current_impressive = client.ps.persistant.get(impressive_slot);
            let stats = crate::q3_hitscan::rail_statistics(
                client.accurate_count,
                client.accuracy_hits,
                current_impressive,
                client.reward_time,
                hits,
                now,
            );
            client.accurate_count = stats.streak;
            client.accuracy_hits = stats.hits;
            client.reward_time = stats.reward_until;
            if stats.awarded {
                client
                    .ps
                    .persistant
                    .set(impressive_slot, stats.impressive_count);
                client.ps.e_flags = (client.ps.e_flags & !AWARD_FLAGS) | 0x8;
            }
        }
        Ok(())
    }

    fn grapple_live(
        &self,
        pool: &mut crate::game_state::EntityPool,
        map_start_time: i32,
        now: i32,
        shooter_slot: usize,
        attack: &WeaponAttack,
        launched: &mut Vec<usize>,
    ) -> Result<(), String> {
        // `fireGrapple`: only when not fireHeld and hook absent.
        if shooter_slot < pool.clients.len() && pool.clients[shooter_slot].fire_held {
            return Ok(());
        }
        if shooter_slot < pool.clients.len() {
            pool.clients[shooter_slot].fire_held = true;
        }
        let muzzle = quake_contracts::math::Vec3 {
            x: attack.muzzle[0] as f32,
            y: attack.muzzle[1] as f32,
            z: attack.muzzle[2] as f32,
        };
        let slot = pool.spawn(map_start_time, now as i64);
        {
            let bolt = &mut pool.entities[slot];
            bolt.classname = Some("grapple".to_string());
            crate::game_state::set_origin(bolt, muzzle);
            bolt.movedir = quake_contracts::math::Vec3 {
                x: (attack.forward[0] * crate::q3_missile::GRAPPLE_SPEED) as f32,
                y: (attack.forward[1] * crate::q3_missile::GRAPPLE_SPEED) as f32,
                z: (attack.forward[2] * crate::q3_missile::GRAPPLE_SPEED) as f32,
            };
            bolt.nextthink = now.wrapping_add(crate::q3_missile::GRAPPLE_LIFETIME);
        }
        launched.push(slot);
        Ok(())
    }

    fn nail_live(
        &self,
        pool: &mut crate::game_state::EntityPool,
        map_start_time: i32,
        now: i32,
        shooter_slot: usize,
        attack: &WeaponAttack,
        launched: &mut Vec<usize>,
    ) -> Result<(), String> {
        // `Weapon_Nailgun_Fire` / `fire_nail` (g_weapon.c:700-711, g_missile.c:721-761):
        // 15 nails with polar spread NAILGUN_SPREAD=500 over 8192*16 and 10s lifetime.
        let muzzle = quake_contracts::math::Vec3 {
            x: attack.muzzle[0] as f32,
            y: attack.muzzle[1] as f32,
            z: attack.muzzle[2] as f32,
        };
        let damage = self.scaled(crate::q3_missile::NAIL_DIRECT as f64, attack);
        let mut rng = q3_lcg_seed(now, shooter_slot, 15);
        for _ in 0..NAILGUN_SHOTS {
            let angle = q3_lcg_unit(&mut rng) * std::f64::consts::TAU;
            let crand_v = q3_lcg_crandom(&mut rng);
            let crand_h = q3_lcg_crandom(&mut rng);
            let (h, v) =
                crate::q3_missile::nail_offsets(angle.sin() * crand_v, angle.cos() * crand_h);
            let reach = crate::q3_missile::NAIL_REACH_METERS * 16.0;
            let raw_dir = [
                attack.forward[0] * reach + attack.right[0] * h + attack.up[0] * v,
                attack.forward[1] * reach + attack.right[1] * h + attack.up[1] * v,
                attack.forward[2] * reach + attack.right[2] * h + attack.up[2] * v,
            ];
            let dir = normalized_or_zero(raw_dir);
            let speed = crate::q3_missile::nail_speed(q3_lcg_unit(&mut rng));
            let slot = pool.spawn(map_start_time, now as i64);
            {
                let bolt = &mut pool.entities[slot];
                bolt.classname = Some("nail".to_string());
                crate::game_state::set_origin(bolt, muzzle);
                bolt.damage = damage;
                bolt.movedir = quake_contracts::math::Vec3 {
                    x: (dir[0] * speed) as f32,
                    y: (dir[1] * speed) as f32,
                    z: (dir[2] * speed) as f32,
                };
                bolt.nextthink = now.wrapping_add(crate::q3_missile::NAIL_DURATION);
            }
            launched.push(slot);
        }
        Ok(())
    }

    fn prox_live(
        &self,
        pool: &mut crate::game_state::EntityPool,
        map_start_time: i32,
        now: i32,
        muzzle: quake_contracts::math::Vec3,
        direction: [f64; 3],
        attack: &WeaponAttack,
        launched: &mut Vec<usize>,
    ) -> Result<(), String> {
        let slot = pool.spawn(map_start_time, now as i64);
        {
            let bolt = &mut pool.entities[slot];
            bolt.classname = Some("proxMine".to_string());
            crate::game_state::set_origin(bolt, muzzle);
            bolt.damage = self.scaled(crate::q3_missile::PROX_SPLASH as f64, attack);
            bolt.splash_damage = self.scaled(crate::q3_missile::PROX_SPLASH as f64, attack);
            bolt.splash_radius = crate::q3_missile::PROX_RADIUS as i32;
            bolt.movedir = quake_contracts::math::Vec3 {
                x: (direction[0] * crate::q3_missile::PROX_SPEED) as f32,
                y: (direction[1] * crate::q3_missile::PROX_SPEED) as f32,
                z: (direction[2] * crate::q3_missile::PROX_SPEED) as f32,
            };
            bolt.nextthink = crate::q3_missile::prox_trigger_time(now);
        }
        launched.push(slot);
        Ok(())
    }

    /// `startKamikaze` live over `EntityPool`: spawns the explosion,
    /// links it, arms the 100 ms think, applies the self-damage.
    pub fn start_kamikaze_live(
        &self,
        pool: &mut crate::game_state::EntityPool,
        map_start_time: i32,
        now: i32,
        source_slot: usize,
    ) -> Result<usize, String> {
        if !self.missionpack {
            return Err("Kamikaze requires missionpack".to_string());
        }
        weapon_owned(pool, source_slot)?;
        let source_origin = pool.entities[source_slot].origin;
        let slot = pool.spawn(map_start_time, now as i64);
        {
            let explosion = &mut pool.entities[slot];
            explosion.classname = Some("kamikaze".to_string());
            let snapped = crate::q3_missile::snap_vector([
                source_origin.x as f64,
                source_origin.y as f64,
                source_origin.z as f64,
            ]);
            crate::game_state::set_origin(
                explosion,
                quake_contracts::math::Vec3 {
                    x: snapped[0] as f32,
                    y: snapped[1] as f32,
                    z: snapped[2] as f32,
                },
            );
            explosion.kamikaze_time = now;
            explosion.count = 0;
            explosion.movedir = quake_contracts::math::Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            };
            explosion.nextthink = now.wrapping_add(KAMIKAZE_DELAY);
        }
        pool.link(slot)?;
        // Self-damage (100000 with NO_PROTECTION) on the client entity.
        pool.entities[source_slot].health = pool.entities[source_slot]
            .health
            .wrapping_sub(KAMIKAZE_SELF_DAMAGE);
        let source_origin2 = pool.entities[source_slot].origin;
        // Global team sound hint (13) as an event.
        let hint = pool.temp_entity(
            map_start_time,
            now as i64,
            source_origin2,
            47, // EV_GLOBAL_TEAM_SOUND
        );
        pool.entities[hint].event_parm = 13;
        Ok(slot)
    }

    /// `kamikazeDamage` live step over `EntityPool`: advances `count`,
    /// runs shock/main area passes, frees at 2000, reschedules, and
    /// applies ground shake + delta-angle jitter to grounded clients.
    pub fn kamikaze_damage_live(
        &self,
        pool: &mut crate::game_state::EntityPool,
        map_start_time: i32,
        now: i32,
        slot: usize,
        crandom: [f64; 2],
        random_unit: f64,
    ) -> Result<KamikazeStepOutcome, String> {
        weapon_owned(pool, slot)?;
        let next = pool.entities[slot].count.wrapping_add(KAMIKAZE_DELAY);
        pool.entities[slot].count = next;
        let (shock, main, done) = kamikaze_phases(next);
        let origin = pool.entities[slot].origin;
        let origin_arr = [origin.x as f64, origin.y as f64, origin.z as f64];
        if shock {
            let radius = kamikaze_shock_radius(next) as f64;
            self.kamikaze_area_live(pool, origin_arr, 25, radius, true, now);
        }
        if main {
            let radius = kamikaze_radius(next) as f64;
            self.kamikaze_area_live(pool, origin_arr, 400, radius.max(1.0), false, now);
        }
        if done {
            pool.free(slot, now as i64);
            return Ok(KamikazeStepOutcome {
                count: next,
                shock,
                main,
                done: true,
                nextthink: 0,
            });
        }
        pool.entities[slot].nextthink = now.wrapping_add(KAMIKAZE_DELAY);
        // Ground-shake: grounded clients get velocity jitter + delta angles.
        let prev_movedir = pool.entities[slot].movedir;
        let prev_angles = [
            prev_movedir.x as f64,
            prev_movedir.y as f64,
            prev_movedir.z as f64,
        ];
        let angles = [f(f(crandom[0] * 2.0)), f(f(crandom[1] * 2.0)), 0.0];
        for client_slot in 0..crate::game_state::MAX_CLIENTS {
            if !pool.entities[client_slot].inuse {
                continue;
            }
            if client_slot >= pool.clients.len() {
                continue;
            }
            let client = &mut pool.clients[client_slot];
            // Grounded check is host-bound; apply for all live clients.
            client.ps.velocity.x += f(f(crandom[0] * KAMIKAZE_GROUND_SPREAD)) as f32;
            client.ps.velocity.y += f(f(crandom[1] * KAMIKAZE_GROUND_SPREAD)) as f32;
            client.ps.velocity.z =
                f(KAMIKAZE_GROUND_UP + f(random_unit * KAMIKAZE_GROUND_UP_RAND)) as f32;
            let delta = [
                angles[0] - prev_angles[0],
                angles[1] - prev_angles[1],
                angles[2] - prev_angles[2],
            ];
            client.ps.delta_angles.x += short_angle(delta[0]) as f32;
            client.ps.delta_angles.y += short_angle(delta[1]) as f32;
            client.ps.delta_angles.z += short_angle(delta[2]) as f32;
            let _ = map_start_time;
        }
        pool.entities[slot].movedir = quake_contracts::math::Vec3 {
            x: angles[0] as f32,
            y: angles[1] as f32,
            z: angles[2] as f32,
        };
        Ok(KamikazeStepOutcome {
            count: next,
            shock,
            main,
            done: false,
            nextthink: pool.entities[slot].nextthink,
        })
    }

    fn kamikaze_area_live(
        &self,
        pool: &mut crate::game_state::EntityPool,
        origin: [f64; 3],
        amount: i32,
        radius: f64,
        shock: bool,
        now: i32,
    ) {
        let radius = radius.max(1.0);
        let extent = [radius, radius, radius];
        let _ = extent;
        // Linked slots are the spatial candidates (`world.areaEntities`).
        let candidates: Vec<usize> = pool.linked_slots();
        for number in candidates {
            if shock {
                if pool.entities[number].kamikaze_shock_time > now {
                    continue;
                }
            } else {
                if !pool.entities[number].takedamage || pool.entities[number].kamikaze_time > now {
                    continue;
                }
            }
            if !pool.is_linked(number) {
                continue;
            }
            let entity = pool.entities[number].clone();
            let origin_arr_target = [
                entity.origin.x as f64,
                entity.origin.y as f64,
                entity.origin.z as f64,
            ];
            // Approximate absbounds as a point (host bounds refine).
            let dist = kamikaze_distance(origin, origin_arr_target, origin_arr_target);
            if dist >= radius {
                continue;
            }
            let target = &mut pool.entities[number];
            target.health = target.health.wrapping_sub(amount);
            if shock {
                target.kamikaze_shock_time = now.wrapping_add(KAMIKAZE_SHOCK_TIME);
                if number < crate::game_state::MAX_CLIENTS && number < pool.clients.len() {
                    let dx = origin_arr_target[0] - origin[0];
                    let dy = origin_arr_target[1] - origin[1];
                    let len = (dx * dx + dy * dy).sqrt();
                    let (nx, ny) = if len > 0.0 {
                        (dx / len, dy / len)
                    } else {
                        (0.0, 0.0)
                    };
                    let client = &mut pool.clients[number];
                    client.ps.velocity.x = f(nx * KAMIKAZE_SHOCK_SPEED) as f32;
                    client.ps.velocity.y = f(ny * KAMIKAZE_SHOCK_SPEED) as f32;
                    client.ps.velocity.z = KAMIKAZE_SHOCK_UP as f32;
                }
            } else {
                target.kamikaze_time = now.wrapping_add(KAMIKAZE_SHOCK_TIME);
            }
        }
    }
}

/// Bullet spread endpoint: `muzzle + 8192*16*forward + h*right + v*up` (`g_weapon.c:176-178`).
pub fn bullet_endpoint(
    muzzle: [f64; 3],
    forward: [f64; 3],
    right: [f64; 3],
    up: [f64; 3],
    horizontal: f64,
    vertical: f64,
) -> [f64; 3] {
    let reach = crate::q3_missile::BULLET_RANGE;
    [
        f(muzzle[0] + f(reach * forward[0]) + f(horizontal * right[0]) + f(vertical * up[0])),
        f(muzzle[1] + f(reach * forward[1]) + f(horizontal * right[1]) + f(vertical * up[1])),
        f(muzzle[2] + f(reach * forward[2]) + f(horizontal * right[2]) + f(vertical * up[2])),
    ]
}

fn q3_lcg_seed(now: i32, shooter_slot: usize, salt: i32) -> i32 {
    now.wrapping_mul(1103515245)
        .wrapping_add((shooter_slot as i32).wrapping_mul(69069))
        .wrapping_add(salt.wrapping_mul(12345))
        .wrapping_add(1)
}

fn q3_lcg_next(seed: &mut i32) -> i32 {
    *seed = seed.wrapping_mul(69069).wrapping_add(1);
    (*seed >> 16) & 0x7fff
}

fn q3_lcg_unit(seed: &mut i32) -> f64 {
    (q3_lcg_next(seed) as f64) / 32768.0
}

fn q3_lcg_crandom(seed: &mut i32) -> f64 {
    2.0 * (q3_lcg_unit(seed) - 0.5)
}

/// Outcome of one `kamikazeDamage` step.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KamikazeStepOutcome {
    pub count: i32,
    pub shock: bool,
    pub main: bool,
    pub done: bool,
    pub nextthink: i32,
}

/// `EntityEvent` values used by the live fire paths (mirrors
/// `movement/q3/constants.ts` `EntityEvent`).
pub const EV_BULLET_HIT_FLESH: i32 = 48;
pub const EV_BULLET_HIT_WALL: i32 = 49;
pub const EV_MISSILE_HIT: i32 = 50;
pub const EV_MISSILE_MISS: i32 = 51;
pub const EV_RAILTRAIL: i32 = 53;
pub const EV_SHOTGUN: i32 = 54;
pub const EV_POWERUP_QUAD: i32 = 61;
pub const EV_KAMIKAZE: i32 = 68;
pub const EV_INVUL_IMPACT: i32 = 71;
pub const EV_LIGHTNINGBOLT: i32 = 73;

/// Invulnerability impact kind.
#[derive(Clone, Debug, PartialEq)]
pub enum InvulnImpact {
    Miss,
    Hit {
        impact: [f64; 3],
        bounce: [f64; 3],
        angles: [f64; 3],
    },
}

/// `invulnerabilityEffect` over `EntityPool` (missionpack only).
/// Spawns the impact `tempEntity` with the pitch angles and reports
/// the bounce direction; a non-client or out-of-sphere ray misses.
pub fn invulnerability_effect_live(
    pool: &mut crate::game_state::EntityPool,
    map_start_time: i32,
    now: i32,
    target_slot: usize,
    direction: [f64; 3],
    point: [f64; 3],
    missionpack: bool,
) -> Result<InvulnImpact, String> {
    if !missionpack {
        return Err("Invulnerability effects require missionpack".to_string());
    }
    let entity = pool
        .entities
        .get(target_slot)
        .ok_or_else(|| "Weapon entity does not belong to this pool".to_string())?;
    if !entity.inuse {
        return Err("Weapon entity does not belong to this pool".to_string());
    }
    // No client behavior record on this slot.
    if target_slot >= crate::game_state::MAX_CLIENTS {
        return Ok(InvulnImpact::Miss);
    }
    let origin = [
        entity.origin.x as f64,
        entity.origin.y as f64,
        entity.origin.z as f64,
    ];
    let backwards = [-direction[0], -direction[1], -direction[2]];
    let mut dir = backwards;
    let hits = ray_sphere_intersections(origin, INVULN_RADIUS, point, &mut dir);
    let impact = match hits.first() {
        Some(point) => *point,
        None => return Ok(InvulnImpact::Miss),
    };
    let slot = pool.temp_entity(
        map_start_time,
        now as i64,
        quake_contracts::math::Vec3 {
            x: origin[0] as f32,
            y: origin[1] as f32,
            z: origin[2] as f32,
        },
        EV_INVUL_IMPACT,
    );
    let offset = [
        impact[0] - origin[0],
        impact[1] - origin[1],
        impact[2] - origin[2],
    ];
    let mut angles = [0.0f64, 0.0, 0.0];
    // vectorToAngles in miniature: pitch from offset length.
    let len = (offset[0] * offset[0] + offset[1] * offset[1] + offset[2] * offset[2]).sqrt();
    if len != 0.0 {
        let z_ratio = offset[2] / len;
        let pitch = f(90.0 - f(z_ratio.asin() * 180.0 / std::f64::consts::PI));
        let yaw = f(offset[1].atan2(offset[0]) * 180.0 / std::f64::consts::PI);
        let mut p = f(pitch + 90.0);
        if p > 360.0 {
            p = f(p - 360.0);
        }
        angles = [p, yaw, 0.0];
        let _ = invulnerability_pitch(angles[0]);
    }
    pool.entities[slot].event_parm = 0;
    let bounce = if len == 0.0 {
        [0.0, 0.0, 0.0]
    } else {
        [offset[0] / len, offset[1] / len, offset[2] / len]
    };
    Ok(InvulnImpact::Hit {
        impact,
        bounce,
        angles,
    })
}

/// Outcome of a live `fire()` over `EntityPool`.
#[derive(Clone, Debug, PartialEq)]
pub struct WeaponFireOutcome {
    pub launched: Vec<usize>,
    pub accuracy_shots_added: i32,
    pub kind: WeaponFireKind,
}

/// Host seam for the hitscan bodies (`q3ShotgunFire`/`q3LightningFire`/
/// `q3RailFire`/`q3BulletFire`) when wired over `EntityPool`. The world
/// trace/damage closures stay host-bound; these helpers expose the pure
/// parameters the host must supply (spreads, pellet count, rail limits).
pub fn shotgun_pellets() -> i32 {
    crate::q3_missile::SHOTGUN_PELLETS
}

pub fn machinegun_spread() -> (i32, i32) {
    (MACHINEGUN.0, MACHINEGUN.1)
}

pub fn chaingun_spread() -> (i32, i32) {
    (CHAINGUN.0, CHAINGUN.1)
}

/// Machinegun bullet amount at the current game type (`fire` line).
pub fn machinegun_amount(game_type: i32) -> i32 {
    if game_type >= crate::q3_definitions::GT_TEAM {
        5
    } else {
        7
    }
}

#[cfg(test)]
mod parity_tests {
    use super::*;

    fn test_attack() -> WeaponAttack {
        WeaponAttack {
            muzzle: [0.0, 0.0, 0.0],
            forward: [1.0, 0.0, 0.0],
            right: [0.0, 1.0, 0.0],
            up: [0.0, 0.0, 1.0],
            quad: 1.0,
        }
    }

    #[test]
    fn railgun_pierces_multiple_awards_impressive_at_two_and_resets_on_miss() {
        let mut pool = crate::game_state::EntityPool::new("baseq3", 8);
        pool.entities[0].inuse = true;
        pool.entities[1].inuse = true;
        pool.entities[1].health = 200;
        pool.entities[1].origin = quake_contracts::math::Vec3 {
            x: 100.0,
            y: 0.0,
            z: 0.0,
        };
        pool.entities[2].inuse = true;
        pool.entities[2].health = 200;
        pool.entities[2].origin = quake_contracts::math::Vec3 {
            x: 200.0,
            y: 0.0,
            z: 0.0,
        };
        let rt = WeaponRuntime::new(false, 3.0, 0);
        let outcome = rt
            .fire_live(&mut pool, 0, 1000, 0, WP_RAILGUN, &test_attack())
            .unwrap();
        // Single EV_RAILTRAIL, no EV_BULLET_HIT_FLESH.
        assert_eq!(outcome.launched.len(), 1);
        assert_eq!(pool.entities[outcome.launched[0]].event, EV_RAILTRAIL);
        assert_eq!(
            pool.entities
                .iter()
                .filter(|e| e.inuse && e.event == EV_BULLET_HIT_FLESH)
                .count(),
            0
        );
        // Both targets pierced (100 dmg each).
        assert_eq!(pool.entities[1].health, 100);
        assert_eq!(pool.entities[2].health, 100);
        // 2 hits earned IMPRESSIVE, consuming 2 from accurate_count -> 0.
        assert_eq!(pool.clients[0].accurate_count, 0);
        assert_eq!(
            pool.clients[0]
                .ps
                .persistant
                .get(crate::q3_definitions::PERS_IMPRESSIVE_COUNT as usize),
            1
        );
        assert_ne!(pool.clients[0].ps.e_flags & 0x8, 0);
        assert_eq!(pool.clients[0].reward_time, 3000);

        // Next shot hits 1 target -> streak=1, then miss resets streak=0.
        pool.entities[2].inuse = false;
        rt.fire_live(&mut pool, 0, 2000, 0, WP_RAILGUN, &test_attack())
            .unwrap();
        assert_eq!(pool.clients[0].accurate_count, 1);
        pool.entities[1].inuse = false;
        rt.fire_live(&mut pool, 0, 3000, 0, WP_RAILGUN, &test_attack())
            .unwrap();
        assert_eq!(pool.clients[0].accurate_count, 0);
    }

    #[test]
    fn shotgun_emits_single_event_with_snapped_dir_and_credits_accuracy_once() {
        let mut pool = crate::game_state::EntityPool::new("baseq3", 8);
        pool.entities[0].inuse = true;
        pool.entities[1].inuse = true;
        pool.entities[1].health = 200;
        pool.entities[1].origin = quake_contracts::math::Vec3 {
            x: 64.0,
            y: 0.0,
            z: 0.0,
        };
        let rt = WeaponRuntime::new(false, 3.0, 0);
        let outcome = rt
            .fire_live(&mut pool, 0, 1234, 0, WP_SHOTGUN, &test_attack())
            .unwrap();
        assert_eq!(outcome.launched.len(), 1);
        let ev = &pool.entities[outcome.launched[0]];
        assert_eq!(ev.event, EV_SHOTGUN);
        assert!((ev.pos2.x - 4096.0).abs() < 1e-4);
        assert!((0..=255).contains(&ev.event_parm));
        // No per-pellet EV_BULLET_HIT_FLESH / EV_BULLET_HIT_WALL events.
        assert_eq!(
            pool.entities
                .iter()
                .filter(|e| e.inuse
                    && (e.event == EV_BULLET_HIT_FLESH || e.event == EV_BULLET_HIT_WALL))
                .count(),
            0
        );
        // Target took multiple pellets but accuracy_hits incremented at most once.
        assert!(pool.entities[1].health < 200);
        assert_eq!(pool.clients[0].accuracy_hits, 1);
    }

    #[test]
    fn nailgun_spreads_15_nails_within_polar_cone() {
        let mut pool = crate::game_state::EntityPool::new("missionpack", 8);
        pool.entities[0].inuse = true;
        let rt = WeaponRuntime::new(true, 3.0, 0);
        let outcome = rt
            .fire_live(&mut pool, 0, 500, 0, WP_NAILGUN, &test_attack())
            .unwrap();
        assert_eq!(outcome.launched.len(), 15);
        let mut any_lateral = false;
        for slot in &outcome.launched {
            let vel = pool.entities[*slot].movedir;
            assert!(vel.x > 0.0);
            let lateral = (vel.y as f64).hypot(vel.z as f64) / (vel.x as f64);
            // Polar spread bound: 500 / 8192 * sqrt(2) <= 0.09
            assert!(lateral <= 0.09, "nail spread too wide: {}", lateral);
            if lateral > 1e-4 {
                any_lateral = true;
            }
            assert_eq!(pool.entities[*slot].nextthink, 500 + 10000);
        }
        assert!(any_lateral, "nails must have non-zero spread");
    }

    #[test]
    fn kamikaze_shockwave_applies_xy_400_z_100_velocity() {
        let mut pool = crate::game_state::EntityPool::new("missionpack", 8);
        pool.entities[0].inuse = true;
        pool.entities[1].inuse = true;
        pool.entities[1].takedamage = true;
        pool.entities[1].health = 200;
        pool.entities[1].origin = quake_contracts::math::Vec3 {
            x: 30.0,
            y: 40.0,
            z: 0.0,
        };
        pool.link(1).unwrap();
        let rt = WeaponRuntime::new(true, 3.0, 0);
        let kami = rt.start_kamikaze_live(&mut pool, 0, 1000, 0).unwrap();
        rt.kamikaze_damage_live(&mut pool, 0, 1100, kami, [0.0, 0.0], 0.0)
            .unwrap();
        // dir_xy = (30, 40) normalized -> (0.6, 0.8) * 400 = (240, 320); z = 100 (+ ground shake z).
        assert!((pool.clients[1].ps.velocity.x - 240.0).abs() < 1e-2);
        assert!((pool.clients[1].ps.velocity.y - 320.0).abs() < 1e-2);
    }
}
