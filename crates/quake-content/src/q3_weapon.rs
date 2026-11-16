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
