// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 gladb monster. Port of
//! `src/content/q2/missionpacks/monsters/gladb.ts`
//! (`createGladbDefinition`: `attack` / `pain` / `die` / `callbacks`).
//!
//! HOST REMAINDER (documented, not faked): `enemyEye` /
//! `targetDistance` / `projectFlash`, `game.sound`,
//! `context.setMove`, `weapons.firePlasma` / `fireHit`, and
//! `beginDeath` gib/world effects stay host-bound. Every function
//! below is a pure decision/spec kernel the host calls; it never
//! invents an eye position, a distance, or a move.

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

pub const PLASMA_FIRE: PlasmaFire = PlasmaFire { rounds: 100, speed: 725.0, damage: 60, kick: 60 };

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gladb_constants() {
        assert_eq!(GLADB_SPEC.classname, "monster_gladb");
        assert_eq!(GLADB_SPEC.health, 800);
        assert_eq!(GLADB_SPEC.power_cells, 400);
        assert_eq!(PLASMA_FIRE.speed, 725.0);
        assert_eq!(BLIND_FIRE_DISTANCE, 112.0);
    }
}
