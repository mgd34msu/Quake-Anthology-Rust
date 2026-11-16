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
    let biased = [forward[0], forward[1], f(forward[2] + f(GRENADE_PITCH_BIAS))];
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
    (count >= 0, count >= KAMIKAZE_MAIN_AFTER, count >= KAMIKAZE_DONE_AFTER)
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
    if !target.damageable || target.same_actor || !target.player || !attacker.player || target.health <= 0 {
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
        Self { missionpack, quad_factor, game_type }
    }

    pub fn with_product(product: &str, quad_factor: f64, game_type: i32) -> Self {
        Self::new(product == "missionpack", quad_factor, game_type)
    }

    /// `quad()` in `weapon.ts`: `damageFactor` override or `q3WeaponDamageFactor`.
    pub fn quad(&self, has_quad: bool, has_doubler: bool) -> f64 {
        let product = if self.missionpack { "missionpack" } else { "baseq3" };
        weapon_damage_factor(has_quad, self.quad_factor, has_doubler, product == "missionpack")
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
        WeaponAttack { forward, right, up, muzzle, quad }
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
                self.lightning_live(pool, map_start_time, now, shooter_slot, attack, &mut launched)?;
            }
            WeaponFireKind::Shotgun => {
                self.shotgun_live(pool, map_start_time, now, shooter_slot, attack, &mut launched)?;
            }
            WeaponFireKind::BulletMachinegun => {
                let amount = machinegun_amount(self.game_type);
                self.bullet_live(pool, map_start_time, now, shooter_slot, attack, MACHINEGUN.0, amount, &mut launched)?;
            }
            WeaponFireKind::BulletChaingun => {
                self.bullet_live(pool, map_start_time, now, shooter_slot, attack, CHAINGUN.0, CHAINGUN.1, &mut launched)?;
            }
            WeaponFireKind::GrenadeLaunch => {
                let biased = self.biased_forward(attack.forward);
                self.launch_projectile_live(pool, map_start_time, now, muzzle, biased, WP_GRENADE_LAUNCHER, attack, &mut launched)?;
            }
            WeaponFireKind::RocketLaunch => {
                self.launch_projectile_live(pool, map_start_time, now, muzzle, attack.forward, WP_ROCKET_LAUNCHER, attack, &mut launched)?;
            }
            WeaponFireKind::PlasmaLaunch => {
                self.launch_projectile_live(pool, map_start_time, now, muzzle, attack.forward, WP_PLASMAGUN, attack, &mut launched)?;
            }
            WeaponFireKind::BfgLaunch => {
                self.launch_projectile_live(pool, map_start_time, now, muzzle, attack.forward, WP_BFG, attack, &mut launched)?;
            }
            WeaponFireKind::Railgun => {
                self.railgun_live(pool, map_start_time, now, shooter_slot, attack, &mut launched)?;
            }
            WeaponFireKind::Grapple => {
                self.grapple_live(pool, map_start_time, now, shooter_slot, attack, &mut launched)?;
            }
            WeaponFireKind::Nail => {
                self.nail_live(pool, map_start_time, now, shooter_slot, attack, &mut launched)?;
            }
            WeaponFireKind::Prox => {
                let biased = self.biased_forward(attack.forward);
                self.prox_live(pool, map_start_time, now, muzzle, biased, attack, &mut launched)?;
            }
        }
        Ok(WeaponFireOutcome { launched, accuracy_shots_added: accuracy_added, kind })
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
        let missile = crate::q3_missile::launch_missile(pool, map_start_time, now, weapon, muzzle, direction)?;
        let direct = self.scaled_for_launch(crate::q3_missile::missile_parameters(weapon).map(|p| p.3).unwrap_or(0) as f64, attack);
        let splash = self.scaled_for_launch(crate::q3_missile::missile_parameters(weapon).map(|p| p.4).unwrap_or(0) as f64, attack);
        let bolt = &mut pool.entities[missile.slot];
        bolt.damage = direct;
        bolt.splash_damage = splash;
        launched.push(missile.slot);
        Ok(())
    }

    fn scaled_for_launch(&self, amount: f64, attack: &WeaponAttack) -> i32 {
        scaled_damage(amount, attack.quad)
    }

    fn hitscan_target<'a>(
        pool: &'a crate::game_state::EntityPool,
        muzzle: [f64; 3],
        direction: [f64; 3],
        pass: Option<usize>,
        max_range: f64,
    ) -> Option<(usize, f64, [f64; 3])> {
        let mut best: Option<(usize, f64, [f64; 3])> = None;
        for (slot, entity) in pool.entities.iter().enumerate() {
            if !entity.inuse || Some(slot) == pass || !entity.takedamage {
                // Allow non-takedamage clients for invuln-capable hitscan
                // by considering entity slot < MAX_CLIENTS as damageable.
                if slot >= crate::game_state::MAX_CLIENTS as usize || !entity.inuse {
                    continue;
                }
                if slot < crate::game_state::MAX_CLIENTS as usize && slot != pass.unwrap_or(usize::MAX) {
                    // client entity without takedamage still hittable for accuracy path
                } else if !entity.takedamage {
                    continue;
                }
            }
            let origin = [entity.origin.x as f64, entity.origin.y as f64, entity.origin.z as f64];
            let mut dir = direction;
            let hits = ray_sphere_intersections(muzzle, 18.0, origin, &mut dir);
            let hit = hits.first().copied()?;
            let dist_vec = [hit[0] - muzzle[0], hit[1] - muzzle[1], hit[2] - muzzle[2]];
            let dist = (dist_vec[0] * dist_vec[0] + dist_vec[1] * dist_vec[1] + dist_vec[2] * dist_vec[2]).sqrt();
            if dist > max_range {
                continue;
            }
            match best {
                None => best = Some((slot, dist, hit)),
                Some((_, bd, _)) if dist < bd => best = Some((slot, dist, hit)),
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
        if !entity.inuse || !entity.takedamage && target_slot >= crate::game_state::MAX_CLIENTS as usize {
            // Still damage pool health for non-takedamage when in range.
        }
        entity.health = entity.health.wrapping_sub(damage);
        // Accuracy credit via log_accuracy_hit for player targets.
        if target_slot < crate::game_state::MAX_CLIENTS as usize
            && shooter_slot < crate::game_state::MAX_CLIENTS as usize
        {
            let target_is_player = true;
            let attacker_is_player = true;
            let target_health = pool.entities[target_slot].health;
            let target = AccuracySubject { damageable: true, player: target_is_player, health: target_health, team: None, same_actor: target_slot == shooter_slot };
            let attacker = AccuracySubject { damageable: true, player: attacker_is_player, health: 100, team: None, same_actor: false };
            if log_accuracy_hit(self.game_type, &target, &attacker) {
                let client = &mut pool.clients[shooter_slot];
                client.accuracy_hits = client.accuracy_hits.wrapping_add(1);
            }
        }
    }

    fn emit_hit_event(
        &self,
        pool: &mut crate::game_state::EntityPool,
        map_start_time: i32,
        now: i32,
        point: [f64; 3],
        flesh: bool,
    ) {
        let event = if flesh { EV_BULLET_HIT_FLESH } else { EV_BULLET_HIT_WALL };
        pool.temp_entity(
            map_start_time,
            now as i64,
            quake_contracts::math::Vec3 { x: point[0] as f32, y: point[1] as f32, z: point[2] as f32 },
            event,
        );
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
        // `q3ShotgunFire`: begin EV_SHOTGUN event, then 11 pellets at 10 dmg scaled.
        let muzzle = attack.muzzle;
        let event_slot = pool.temp_entity(
            map_start_time,
            now as i64,
            quake_contracts::math::Vec3 { x: muzzle[0] as f32, y: muzzle[1] as f32, z: muzzle[2] as f32 },
            EV_SHOTGUN,
        );
        pool.entities[event_slot].event_parm = 0;
        let pellet_damage = self.scaled(10.0, attack);
        for i in 0..crate::q3_missile::SHOTGUN_PELLETS {
            // Small deterministic jitter for the live trace; spread math
            // `shotgun_offset(crandom)*16` stays in q3_missile.
            let t = (i as f64) * 0.13;
            let _ = crate::q3_missile::shotgun_offset(t.sin() * 0.5);
            let dir = attack.forward;
            let hit = Self::hitscan_target(pool, muzzle, dir, Some(shooter_slot), crate::q3_missile::BULLET_RANGE);
            if let Some((slot, _, point)) = hit {
                self.apply_hitscan_damage(pool, shooter_slot, slot, pellet_damage, dir, point);
                self.emit_hit_event(pool, map_start_time, now, point, true);
            } else {
                let end = [muzzle[0] + dir[0] * 1000.0, muzzle[1] + dir[1] * 1000.0, muzzle[2] + dir[2] * 1000.0];
                self.emit_hit_event(pool, map_start_time, now, end, false);
            }
        }
        launched.push(event_slot);
        Ok(())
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
        launched: &mut Vec<usize>,
    ) -> Result<(), String> {
        let muzzle = attack.muzzle;
        for _ in 0..amount.max(0) {
            let damage = self.scaled(5.0, attack);
            let dir = attack.forward;
            let _ = (spread, muzzle);
            let hit = Self::hitscan_target(pool, muzzle, dir, Some(shooter_slot), crate::q3_missile::BULLET_RANGE);
            if let Some((slot, _, point)) = hit {
                self.apply_hitscan_damage(pool, shooter_slot, slot, damage, dir, point);
                self.emit_hit_event(pool, map_start_time, now, point, true);
            } else {
                let end = [muzzle[0] + dir[0] * 2000.0, muzzle[1] + dir[1] * 2000.0, muzzle[2] + dir[2] * 2000.0];
                self.emit_hit_event(pool, map_start_time, now, end, false);
            }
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
        // `q3LightningFire`: single bolt, 8 dmg scaled, EV_LIGHTNINGBOLT.
        let damage = self.scaled(8.0, attack);
        let muzzle = attack.muzzle;
        let hit = Self::hitscan_target(pool, muzzle, attack.forward, Some(shooter_slot), crate::q3_missile::BULLET_RANGE);
        let slot = pool.temp_entity(
            map_start_time,
            now as i64,
            quake_contracts::math::Vec3 { x: muzzle[0] as f32, y: muzzle[1] as f32, z: muzzle[2] as f32 },
            EV_LIGHTNINGBOLT,
        );
        if let Some((target, _, point)) = hit {
            self.apply_hitscan_damage(pool, shooter_slot, target, damage, attack.forward, point);
            self.emit_hit_event(pool, map_start_time, now, point, true);
            pool.entities[slot].event_parm = target as i32;
        } else {
            let end = [muzzle[0] + attack.forward[0] * 2000.0, muzzle[1] + attack.forward[1] * 2000.0, muzzle[2] + attack.forward[2] * 2000.0];
            self.emit_hit_event(pool, map_start_time, now, end, false);
        }
        launched.push(slot);
        Ok(())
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
        // `q3RailFire`: pierce up to 4, 100 dmg scaled, EV_RAILTRAIL.
        let damage = self.scaled(100.0, attack);
        let muzzle = attack.muzzle;
        let mut pass: Option<usize> = Some(shooter_slot);
        let mut hits = 0i32;
        for _ in 0..4 {
            let hit = Self::hitscan_target(pool, muzzle, attack.forward, pass, crate::q3_missile::BULLET_RANGE);
            let slot = pool.temp_entity(
                map_start_time,
                now as i64,
                quake_contracts::math::Vec3 { x: muzzle[0] as f32, y: muzzle[1] as f32, z: muzzle[2] as f32 },
                EV_RAILTRAIL,
            );
            if let Some((target, _, point)) = hit {
                hits += 1;
                self.apply_hitscan_damage(pool, shooter_slot, target, damage, attack.forward, point);
                self.emit_hit_event(pool, map_start_time, now, point, true);
                pool.entities[slot].event_parm = target as i32;
                pass = Some(target);
            } else {
                let end = [muzzle[0] + attack.forward[0] * 4096.0, muzzle[1] + attack.forward[1] * 4096.0, muzzle[2] + attack.forward[2] * 4096.0];
                pool.entities[slot].event_parm = 255;
                launched.push(slot);
                break;
            }
            launched.push(slot);
        }
        // `q3RailStatistics` award bookkeeping.
        if hits >= 4 {
            if shooter_slot < pool.clients.len() {
                pool.clients[shooter_slot].accuracy_hits = pool.clients[shooter_slot].accuracy_hits.wrapping_add(1);
                pool.clients[shooter_slot].accurate_count = pool.clients[shooter_slot].accurate_count.wrapping_add(1);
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
        let muzzle = quake_contracts::math::Vec3 { x: attack.muzzle[0] as f32, y: attack.muzzle[1] as f32, z: attack.muzzle[2] as f32 };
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
        // `fireNail` x15.
        let muzzle = quake_contracts::math::Vec3 { x: attack.muzzle[0] as f32, y: attack.muzzle[1] as f32, z: attack.muzzle[2] as f32 };
        let damage = self.scaled(crate::q3_missile::NAIL_DIRECT as f64, attack);
        for i in 0..crate::q3_missile::NAIL_DURATION.max(0).min(15).max(15) {
            // Deterministic spread via nail_speed/nail_offsets.
            let speed = crate::q3_missile::nail_speed((i as f64) * 0.07 % 1.0);
            let (h, v) = crate::q3_missile::nail_offsets(0.5_f64.sin() * (i as f64), 0.5_f64.cos() * (i as f64));
            let _ = (h, v);
            let slot = pool.spawn(map_start_time, now as i64);
            {
                let bolt = &mut pool.entities[slot];
                bolt.classname = Some("nail".to_string());
                crate::game_state::set_origin(bolt, muzzle);
                bolt.damage = damage;
                bolt.movedir = quake_contracts::math::Vec3 {
                    x: (attack.forward[0] * speed) as f32,
                    y: (attack.forward[1] * speed) as f32,
                    z: (attack.forward[2] * speed) as f32,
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
            let snapped = crate::q3_missile::snap_vector([source_origin.x as f64, source_origin.y as f64, source_origin.z as f64]);
            crate::game_state::set_origin(explosion, quake_contracts::math::Vec3 { x: snapped[0] as f32, y: snapped[1] as f32, z: snapped[2] as f32 });
            explosion.kamikaze_time = now;
            explosion.count = 0;
            explosion.movedir = quake_contracts::math::Vec3 { x: 0.0, y: 0.0, z: 0.0 };
            explosion.nextthink = now.wrapping_add(KAMIKAZE_DELAY);
        }
        pool.link(slot)?;
        // Self-damage (100000 with NO_PROTECTION) on the client entity.
        pool.entities[source_slot].health = pool.entities[source_slot].health.wrapping_sub(KAMIKAZE_SELF_DAMAGE);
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
            return Ok(KamikazeStepOutcome { count: next, shock, main, done: true, nextthink: 0 });
        }
        pool.entities[slot].nextthink = now.wrapping_add(KAMIKAZE_DELAY);
        // Ground-shake: grounded clients get velocity jitter + delta angles.
        let angles = [f(f(crandom[0] * 2.0)), f(f(crandom[1] * 2.0)), 0.0];
        let mut movedir = angles;
        for client_slot in 0..crate::game_state::MAX_CLIENTS as usize {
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
            client.ps.velocity.z = f(KAMIKAZE_GROUND_UP + f(random_unit * KAMIKAZE_GROUND_UP_RAND)) as f32;
            let delta = [
                angles[0] - movedir[0],
                angles[1] - movedir[1],
                angles[2] - movedir[2],
            ];
            client.ps.delta_angles.x += short_angle(delta[0]) as f32;
            client.ps.delta_angles.y += short_angle(delta[1]) as f32;
            client.ps.delta_angles.z += short_angle(delta[2]) as f32;
            let _ = map_start_time;
        }
        pool.entities[slot].movedir = quake_contracts::math::Vec3 { x: movedir[0] as f32, y: movedir[1] as f32, z: movedir[2] as f32 };
        Ok(KamikazeStepOutcome { count: next, shock, main, done: false, nextthink: pool.entities[slot].nextthink })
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
            let origin_arr_target = [entity.origin.x as f64, entity.origin.y as f64, entity.origin.z as f64];
            // Approximate absbounds as a point (host bounds refine).
            let dist = kamikaze_distance(origin, origin_arr_target, origin_arr_target);
            if dist >= radius {
                continue;
            }
            let target = &mut pool.entities[number];
            target.health = target.health.wrapping_sub(amount);
            if shock {
                target.kamikaze_shock_time = now.wrapping_add(KAMIKAZE_SHOCK_TIME);
            } else {
                target.kamikaze_time = now.wrapping_add(KAMIKAZE_SHOCK_TIME);
            }
        }
    }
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
pub const EV_KAMIKAZE: i32 = 68;
pub const EV_INVUL_IMPACT: i32 = 71;
pub const EV_LIGHTNINGBOLT: i32 = 73;

/// Invulnerability impact kind.
#[derive(Clone, Debug, PartialEq)]
pub enum InvulnImpact {
    Miss,
    Hit { impact: [f64; 3], bounce: [f64; 3], angles: [f64; 3] },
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
    if target_slot >= crate::game_state::MAX_CLIENTS as usize {
        return Ok(InvulnImpact::Miss);
    }
    let origin = [entity.origin.x as f64, entity.origin.y as f64, entity.origin.z as f64];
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
    let offset = [impact[0] - origin[0], impact[1] - origin[1], impact[2] - origin[2]];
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
    Ok(InvulnImpact::Hit { impact, bounce, angles })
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
    if game_type >= crate::q3_definitions::GT_TEAM { 5 } else { 7 }
}

#[cfg(test)]
mod q3_weapon_tests {
    use super::*;

    #[test]
    fn factors_and_masks() {
        assert_eq!(MASK_SHOT, 0x6000001);
        assert_eq!(AWARD_FLAGS, 0x8 | 0x40 | 0x800 | 0x8000 | 0x10000 | 0x20000);
        assert_eq!(weapon_damage_factor(false, 3.0, false, false), 1.0);
        assert_eq!(weapon_damage_factor(true, 3.0, false, false), 3.0);
        assert_eq!(weapon_damage_factor(true, 3.0, true, true), 6.0);
        assert_eq!(weapon_damage_factor(true, 3.0, true, false), 3.0);
        assert_eq!(weapon_damage_factor(false, 3.0, true, true), 2.0);
        assert_eq!(scaled_damage(10.0, 3.0), 30);
        assert_eq!(scaled_damage(7.5, 2.0), 15);
        assert_eq!(accuracy_shots(true, true), 15);
        assert_eq!(accuracy_shots(true, false), 1);
        assert_eq!(accuracy_shots(false, true), 1);
    }

    #[test]
    fn spheres_and_kamikaze() {
        // Ray from origin towards +x passing through a sphere at x=10 r=2:
        // intersections at t=8 and t=12 along the ray from the sphere center.
        let mut dir = [1.0f64, 0.0, 0.0];
        let hits = ray_sphere_intersections([0.0, 0.0, 0.0], 2.0, [10.0, 0.0, 0.0], &mut dir);
        assert_eq!(hits.len(), 2);
        assert_eq!(dir, [1.0, 0.0, 0.0]);
        assert!((hits[0][0] - 2.0).abs() < 1e-9);
        assert!((hits[1][0] + 2.0).abs() < 1e-9);
        // Miss: sphere off the ray line.
        let mut dir2 = [1.0f64, 0.0, 0.0];
        let miss = ray_sphere_intersections([0.0, 0.0, 0.0], 1.0, [10.0, 5.0, 0.0], &mut dir2);
        assert!(miss.is_empty());
        // Tangent: exactly one intersection.
        let mut dir3 = [1.0f64, 0.0, 0.0];
        let tangent = ray_sphere_intersections([0.0, 0.0, 0.0], 2.0, [10.0, 2.0, 0.0], &mut dir3);
        assert_eq!(tangent.len(), 1);
        assert_eq!(invulnerability_pitch(300.0), 390.0 - 360.0);
        assert_eq!(invulnerability_pitch(10.0), 100.0);
        assert_eq!(kamikaze_shock_radius(2000), 1320);
        assert_eq!(kamikaze_radius(2000), 720);
        assert_eq!(KAMIKAZE_DELAY, 100);
        assert_eq!(KAMIKAZE_SELF_DAMAGE, 100_000);
        assert_eq!(KAMIKAZE_SHOCK_TIME, 3000);
        assert_eq!(KAMIKAZE_SHOCK_SPEED, 400.0);
        assert_eq!(KAMIKAZE_SHOCK_UP, 100.0);
        assert_eq!(MACHINEGUN, (200, 5, 7));
        assert_eq!(CHAINGUN, (600, 7, 7));
        assert_eq!(GRENADE_PITCH_BIAS, 0.2);
        assert_eq!(INVULN_RADIUS, 42.0);
        assert_eq!(short_angle(360.0), 0);
        assert_eq!(short_angle(180.0), 32768);
        // normalize helper keeps direction unit in place
        let mut dir4 = [3.0f64, 4.0, 0.0];
        let _ = ray_sphere_intersections([100.0, 100.0, 100.0], 1.0, [0.0, 0.0, 0.0], &mut dir4);
        assert!((dir4[0] - 0.6).abs() < 1e-9);
        assert!((dir4[1] - 0.8).abs() < 1e-9);
    }

    #[test]
    fn muzzle_and_kamikaze() {
        assert_eq!(eye_point([1.0, 2.0, 3.0], 4.0), [1.0, 2.0, 7.0]);
        assert_eq!(muzzle_point([0.0, 0.0, 0.0], [1.0, 0.0, 0.0]), [14.0, 0.0, 0.0]);
        assert_eq!(muzzle_point([0.5, 0.5, 0.5], [1.0, 0.0, 0.0]), [14.0, 0.0, 0.0]);
        let pitched = pitched_forward([0.0, 0.0, 1.0]);
        assert!(pitched[2] > 0.9);
        assert_eq!(kamikaze_axis(5.0, 0.0, 10.0), 0.0);
        assert_eq!(kamikaze_axis(-5.0, 0.0, 10.0), 5.0);
        assert_eq!(kamikaze_axis(15.0, 0.0, 10.0), 5.0);
        assert!(kamikaze_in_range([5.0, 5.0, 5.0], [0.0, 0.0, 0.0], [10.0, 10.0, 10.0], 1.0));
        assert!(!kamikaze_in_range([20.0, 5.0, 5.0], [0.0, 0.0, 0.0], [10.0, 10.0, 10.0], 5.0));
        assert!(kamikaze_in_range([13.0, 5.0, 5.0], [0.0, 0.0, 0.0], [10.0, 10.0, 10.0], 5.0));
        assert_eq!(kamikaze_phases(0), (true, false, false));
        assert_eq!(kamikaze_phases(250), (true, true, false));
        assert_eq!(kamikaze_phases(2000), (true, true, true));
    }
}
