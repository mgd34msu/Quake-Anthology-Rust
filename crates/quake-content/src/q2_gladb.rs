// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 gladb monster. Port of
//! `src/content/q2/missionpacks/monsters/gladb.ts`
//! (`createGladbDefinition`: `attack` / `pain` / `die` / `callbacks`).
//!
//! HOST REMAINDER (documented, not faked): trace/world reads,
//! `game.sound` channel/attenuation, `weapons.firePlasma` / `fireHit`
//! projectile creation, gib spawning, corpse bounds/motion/cancel and
//! the power-armor inventory stay host-bound. Pure kernels below never
//! invent an eye position, a distance, or a move; the live layer at the
//! end of the file draws host randomness/reads, consults them, then
//! applies the result through the director/host seam.

/// Gladb constants.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GladbSpec {
    pub classname: &'static str,
    pub model: &'static str,
    pub health: i32,
    pub gib_health: i32,
    pub mass: i32,
    pub power_cells: i32,
}

pub const GLADB_SPEC: GladbSpec = GladbSpec {
    classname: "monster_gladb",
    model: "models/monsters/gladb/tris.md2",
    health: 800,
    gib_health: -175,
    mass: 350,
    power_cells: 400,
};

/// Gladb bounds.
pub const GLADB_BOUNDS: ([f64; 3], [f64; 3]) = ([-32.0, -32.0, -24.0], [32.0, 32.0, 64.0]);

/// Plasma fire params: 100 rounds, 725 speed, 60/60 damage.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlasmaFire {
    pub rounds: i32,
    pub speed: f64,
    pub damage: i32,
    pub kick: i32,
}

pub const PLASMA_FIRE: PlasmaFire = PlasmaFire {
    rounds: 100,
    speed: 725.0,
    damage: 60,
    kick: 60,
};

/// Blind-fire range cutoff.
pub const BLIND_FIRE_DISTANCE: f64 = 112.0;

/// Live vector (`Vec3`).
pub type Vec3 = [f64; 3];

/// `createGladbDefinition` callbacks (TS `callbacks` table).
pub const GLADB_RUN: &str = "gladb_run";
pub const GLADB_DEAD: &str = "gladb_dead";
pub const GLADB_CLEAVER_SWING: &str = "gladb_cleaver_swing";
pub const GLADB_MELEE: &str = "GladbMelee";
pub const GLADB_GUN: &str = "gladbGun";
pub const GLADB_GUN_CHECK: &str = "gladbGun_check";
pub const GLADB_CALLBACKS: &[&str] = &[
    GLADB_RUN,
    GLADB_DEAD,
    GLADB_CLEAVER_SWING,
    GLADB_MELEE,
    GLADB_GUN,
    GLADB_GUN_CHECK,
];

/// `run`: stand-ground chooses the stand move, else run.
pub fn gladb_run(stand_ground: bool) -> &'static str {
    if stand_ground {
        "gladb_move_stand"
    } else {
        "gladb_move_run"
    }
}

/// `attack` gate: needs an enemy eye and range strictly beyond 112.
pub fn gladb_attack_gate(has_eye: bool, distance: f64) -> bool {
    has_eye && distance > BLIND_FIRE_DISTANCE
}

/// `attack` plays the plasma sound and enters the gun move.
pub const GLADB_ATTACK_SOUND: &str = "weapons/plasshot.wav";
pub const GLADB_ATTACK_MOVE: &str = "gladb_move_attack_gun";
/// `attack` melee move.
pub const GLADB_MELEE_MOVE: &str = "gladb_move_attack_melee";
/// `gladbGun` muzzle offset (`muzzleOffset(edition, 61)`).
pub const GLADB_MUZZLE_FLASH: i32 = 61;
/// `fire` plasma params mirror [`PLASMA_FIRE`].
pub fn gladb_plasma() -> PlasmaFire {
    PLASMA_FIRE
}

/// `die` sound and death move (`beginDeath(..., "gladiator/glddeth2.wav",
/// "gladb_move_death")`).
pub const GLADB_DEATH_SOUND: &str = "gladiator/glddeth2.wav";
pub const GLADB_DEATH_MOVE: &str = "gladb_move_death";
/// `die` gib check (`standardGib` with bones 2 / meats 4).
pub const GLADB_BONES: i32 = 2;
pub const GLADB_MEATS: i32 = 4;

/// `die` gib gate: health at/below gib health gibs instead of dying.
pub fn gladb_gib_due(health: i32, gib_health: i32) -> bool {
    health <= gib_health
}

/// `pain` debounce (`painTime = now + 3`).
pub const GLADB_PAIN_DEBOUNCE: f64 = 3.0;
/// `pain` airborne gate (`velocity.z > 100`).
pub const GLADB_AIRBORNE_Z: f64 = 100.0;
/// `pain` moves (ground / air) and their end callback (`gladb_run`).
pub const GLADB_PAIN_MOVE: &str = "gladb_move_pain";
pub const GLADB_PAIN_AIR_MOVE: &str = "gladb_move_pain_air";
/// `pain` sounds (`random < 0.5` picks the first).
pub const GLADB_PAIN_SOUND_A: &str = "gladiator/pain.wav";
pub const GLADB_PAIN_SOUND_B: &str = "gladiator/gldpain2.wav";

/// `pain` outcome: optional new `painTime`, optional move, optional sound.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GladbPain {
    pub pain_time: Option<f64>,
    pub move_name: Option<&'static str>,
    pub sound: Option<&'static str>,
}

/// Port of `pain`. `airborne` is `velocity.z > 100`; `now < pain_time`
/// only re-targets an in-flight pain move to the air variant.
/// `random` (0..1) picks the pain sound when a new pain starts.
pub fn gladb_pain(
    airborne: bool,
    now: f64,
    pain_time: f64,
    current_move: &str,
    random: f64,
) -> GladbPain {
    if now < pain_time {
        let move_name = if airborne && current_move == GLADB_PAIN_MOVE {
            Some(GLADB_PAIN_AIR_MOVE)
        } else {
            None
        };
        return GladbPain {
            pain_time: None,
            move_name,
            sound: None,
        };
    }
    GladbPain {
        pain_time: Some(now + GLADB_PAIN_DEBOUNCE),
        move_name: Some(if airborne {
            GLADB_PAIN_AIR_MOVE
        } else {
            GLADB_PAIN_MOVE
        }),
        sound: Some(if random < 0.5 {
            GLADB_PAIN_SOUND_A
        } else {
            GLADB_PAIN_SOUND_B
        }),
    }
}

/// `damagedSkin`: skin 1 below half health (host keeps current skin else).
pub fn gladb_damaged_skin(health: f64, max_health: f64) -> Option<i32> {
    if health < max_health / 2.0 {
        Some(1)
    } else {
        None
    }
}

/// `GladbMelee` origin (`{ x: 80, y: bounds.min.x, z: -4 }`).
pub fn gladb_melee_origin(bounds_min_x: f64) -> Vec3 {
    [80.0, bounds_min_x, -4.0]
}

/// `GladbMelee` damage (`20 + floor(random * 5)`) and speed (300).
pub fn gladb_melee_damage(random: f64) -> i32 {
    20 + (random * 5.0).floor() as i32
}
pub const GLADB_MELEE_SPEED: f64 = 300.0;
/// `GladbMelee` sounds (hit vs miss).
pub const GLADB_MELEE_HIT_SOUND: &str = "gladiator/melee2.wav";
pub const GLADB_MELEE_MISS_SOUND: &str = "gladiator/melee3.wav";
pub fn gladb_melee_sound(hit: bool) -> &'static str {
    if hit {
        GLADB_MELEE_HIT_SOUND
    } else {
        GLADB_MELEE_MISS_SOUND
    }
}

/// `gladb_cleaver_swing` sound (`sound("gladiator/melee1.wav", 1)`).
pub const GLADB_CLEAVER_SOUND: &str = "gladiator/melee1.wav";
/// `gladbGun_check` re-fires only on nightmare (`skill === 3`).
pub fn gladb_gun_check(skill: i32) -> bool {
    skill == 3
}

/// Definition sounds (`sight` / `idle` / `search`).
pub const GLADB_SIGHT_SOUND: &str = "gladiator/sight.wav";
pub const GLADB_IDLE_SOUND: &str = "gladiator/gldidle1.wav";
pub const GLADB_SEARCH_SOUND: &str = "gladiator/gldsrch1.wav";
/// `initialize` power armor (`"shield"`, 400 cells).
pub const GLADB_POWER_KIND: &str = "shield";

/// Live-layer identity (`createGladbDefinition` row).
/// The definition row itself lives in
/// `crate::q2_species_live::gladb_definition` (read-only here).
pub const GLADB_KIND: &str = "gladb";
pub const GLADB_INITIAL_MOVE: &str = "gladb_move_stand";
pub const GLADB_STAND_MOVE: &str = "gladb_move_stand";
pub const GLADB_WALK_MOVE: &str = "gladb_move_walk";
pub const GLADB_RUN_MOVE: &str = "gladb_move_run";
/// `finishCorpse` corpse bounds (TS default).
pub const GLADB_CORPSE_BOUNDS: ([f64; 3], [f64; 3]) = ([-16.0, -16.0, -24.0], [16.0, 16.0, -8.0]);

use crate::q2_foundation_muzzle::muzzle_offset;
use crate::q2_monster_director::{project_flash, Q2MonsterDirector, Q2MonsterHost};

/// Live registration rows for this file: (classname, think seed, initial move).
pub fn live_registrations() -> Vec<(&'static str, &'static str, &'static str)> {
    vec![(GLADB_SPEC.classname, GLADB_RUN, GLADB_INITIAL_MOVE)]
}

/// Whether a classname is in this file's live set.
pub fn is_live(classname: &str) -> bool {
    live_registrations().iter().any(|(c, _, _)| *c == classname)
}

/// `initialize` power armor grant (`monsterPowerArmor("shield", 400)`).
pub fn gladb_power_armor() -> (&'static str, i32) {
    (GLADB_POWER_KIND, GLADB_SPEC.power_cells)
}

/// `gladbGun` plasma shot (`weapons.firePlasma(..., 100, 725, 60, 60)`).
/// Projectile creation stays host-bound; the host fires this plan
/// through `Q2MissionPackMonsterWeapons::fire_plasma`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GladbPlasmaShot {
    pub start: Vec3,
    pub direction: Vec3,
    pub damage: f64,
    pub speed: f64,
    pub radius: f64,
    pub radius_damage: f64,
}

/// `GladbMelee` hit shot (`context.weapons.fireHit(aim, damage, 300)`).
/// The hit test and damage stay host-bound; the host emits
/// [`gladb_melee_sound`] for the result.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GladbMeleeShot {
    pub aim: Vec3,
    pub damage: f64,
    pub kick: f64,
}

/// `enemyEye`: enemy origin plus view height (player) else 22.0.
fn gladb_enemy_eye(host: &dyn Q2MonsterHost, enemy: u32) -> [f64; 3] {
    let o = host.origin(enemy);
    [
        o[0],
        o[1],
        o[2] + if host.is_player(enemy) {
            host.view_height(enemy)
        } else {
            22.0
        },
    ]
}

/// One axis gap for the rerelease `targetDistance` law.
fn gladb_axis(a: f64, amin: f64, amax: f64, b: f64, bmin: f64, bmax: f64) -> f64 {
    (b + bmin - a - amax).max(0.0).max(a + amin - b - bmax)
}

/// `targetDistance`: classic origin distance, rerelease axis gap.
fn gladb_target_distance(host: &dyn Q2MonsterHost, actor: u32, enemy: u32) -> f64 {
    let self_origin = host.origin(actor);
    let enemy_origin = host.origin(enemy);
    if !host.edition_rerelease() {
        let dx = enemy_origin[0] - self_origin[0];
        let dy = enemy_origin[1] - self_origin[1];
        let dz = enemy_origin[2] - self_origin[2];
        return (dx * dx + dy * dy + dz * dz).sqrt();
    }
    let (smin, smax) = host.bounds(actor);
    let (emin, emax) = host.bounds(enemy);
    let x = gladb_axis(
        self_origin[0],
        smin[0],
        smax[0],
        enemy_origin[0],
        emin[0],
        emax[0],
    );
    let y = gladb_axis(
        self_origin[1],
        smin[1],
        smax[1],
        enemy_origin[1],
        emin[1],
        emax[1],
    );
    let z = gladb_axis(
        self_origin[2],
        smin[2],
        smax[2],
        enemy_origin[2],
        emin[2],
        emax[2],
    );
    (x * x + y * y + z * z).sqrt()
}

/// TS `normalize`: zero-preserving.
fn gladb_normalize(v: [f64; 3]) -> [f64; 3] {
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if len == 0.0 {
        [0.0, 0.0, 0.0]
    } else {
        [v[0] / len, v[1] / len, v[2] / len]
    }
}

/// `projectFlash(muzzleOffset(edition, 61))` start.
fn gladb_flash_start(host: &dyn Q2MonsterHost, actor: u32) -> [f64; 3] {
    let origin = host.origin(actor);
    match muzzle_offset(host.edition_rerelease(), GLADB_MUZZLE_FLASH as usize) {
        Some(m) => project_flash(origin, host.body_yaw(actor), [m.0, m.1, m.2]),
        None => origin,
    }
}

/// Executable `run` (`gladb_run`, also the definition `run`).
pub fn execute_gladb_run(
    director: &mut Q2MonsterDirector,
    actor: u32,
    _host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let stand = director.get(actor)?.stand_ground;
    let mv = gladb_run(stand);
    director.set_move(actor, mv);
    Some(mv)
}

/// Executable `attack`: eye + range gate, sound, blind target, gun move.
pub fn execute_gladb_attack(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let enemy = director.get(actor)?.enemy?;
    let eye = gladb_enemy_eye(&*host, enemy);
    let distance = gladb_target_distance(&*host, actor, enemy);
    if !gladb_attack_gate(true, distance) {
        return None;
    }
    host.emit_sound(actor, GLADB_ATTACK_SOUND);
    if let Some(m) = director.get_mut(actor) {
        m.blind_target = eye;
    }
    director.set_move(actor, GLADB_ATTACK_MOVE);
    Some(GLADB_ATTACK_MOVE)
}

/// Executable `pain`: skin stamp, airborne window, sound, move, timer.
pub fn execute_gladb_pain(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let (health, max_health, pain_time, now, move_name, vz) = {
        let m = director.get(actor)?;
        (
            host.health(actor),
            m.max_health,
            m.pain_time,
            host.now(),
            m.current_move.name.clone(),
            host.velocity(actor)[2],
        )
    };
    if let Some(skin) = gladb_damaged_skin(health, max_health) {
        host.set_skin(actor, skin);
    }
    let airborne = vz > GLADB_AIRBORNE_Z;
    if now < pain_time {
        let outcome = gladb_pain(airborne, now, pain_time, &move_name, 0.0);
        if let Some(mv) = outcome.move_name {
            director.set_move(actor, mv);
            return Some(mv);
        }
        return None;
    }
    let outcome = gladb_pain(airborne, now, pain_time, &move_name, host.random());
    if let Some(t) = outcome.pain_time {
        if let Some(m) = director.get_mut(actor) {
            m.pain_time = t;
        }
    }
    if let Some(sound) = outcome.sound {
        host.emit_sound(actor, sound);
    }
    if let Some(mv) = outcome.move_name {
        director.set_move(actor, mv);
        Some(mv)
    } else {
        None
    }
}

/// Executable `die` (`beginDeath` with `glddeth2` + death move).
/// Gib spawning stays host-bound; the row is stamped dead/gibbed.
pub fn execute_gladb_die(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let (health, gib_health, dead) = {
        let m = director.get(actor)?;
        (host.health(actor), m.gib_health, m.dead)
    };
    if gladb_gib_due(health as i32, gib_health as i32) {
        host.emit_sound(actor, "misc/udeath.wav");
        if let Some(m) = director.get_mut(actor) {
            m.dead = true;
            m.gibbed = true;
        }
        return None;
    }
    if dead {
        return None;
    }
    host.emit_sound(actor, GLADB_DEATH_SOUND);
    if let Some(m) = director.get_mut(actor) {
        m.dead = true;
    }
    director.set_move(actor, GLADB_DEATH_MOVE);
    host.set_can_damage(actor, true);
    Some(GLADB_DEATH_MOVE)
}

/// Executable `gladb_cleaver_swing` (`sound("gladiator/melee1.wav", 1)`).
pub fn execute_gladb_cleaver_swing(
    _director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) {
    host.emit_sound(actor, GLADB_CLEAVER_SOUND);
}

/// Executable `GladbMelee`: `fireHit` plan (aim/damage/kick).
pub fn execute_gladb_melee(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<GladbMeleeShot> {
    director.get(actor)?.enemy?;
    let (bmin, _) = host.bounds(actor);
    let aim = gladb_melee_origin(bmin[0]);
    let damage = gladb_melee_damage(host.random());
    Some(GladbMeleeShot {
        aim,
        damage: damage as f64,
        kick: GLADB_MELEE_SPEED,
    })
}

/// Executable `gladbGun`: `firePlasma` plan from the blind target.
pub fn execute_gladb_gun(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<GladbPlasmaShot> {
    let blind = director.get(actor)?.blind_target;
    let start = gladb_flash_start(&*host, actor);
    let direction = gladb_normalize([
        blind[0] - start[0],
        blind[1] - start[1],
        blind[2] - start[2],
    ]);
    Some(GladbPlasmaShot {
        start,
        direction,
        damage: PLASMA_FIRE.rounds as f64,
        speed: PLASMA_FIRE.speed,
        radius: PLASMA_FIRE.damage as f64,
        radius_damage: PLASMA_FIRE.kick as f64,
    })
}

/// Executable `gladbGun_check`: re-fire only on nightmare (`skill == 3`).
pub fn execute_gladb_gun_check(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<GladbPlasmaShot> {
    if !gladb_gun_check(host.skill()) {
        return None;
    }
    execute_gladb_gun(director, actor, host)
}

/// Executable `gladb_dead` (`finishCorpse`): stamps corpse bounds.
/// Motion, server-flag and cancel stay host-bound.
/// Returns false when the actor is not live.
pub fn execute_gladb_dead(
    director: &mut Q2MonsterDirector,
    actor: u32,
    _host: &mut dyn Q2MonsterHost,
) -> bool {
    let Some(m) = director.get_mut(actor) else {
        return false;
    };
    m.bounds_min = GLADB_CORPSE_BOUNDS.0;
    m.bounds_max = GLADB_CORPSE_BOUNDS.1;
    m.dead = true;
    true
}
