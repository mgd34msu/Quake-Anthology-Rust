// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 foundation bits: angular motion, actor checkpoints, effect resources.
//! Port of `src/content/q2/foundation/angular-motion.ts`, `checkpoint.ts`,
//! `effect-resources.ts` (host think-callback wiring stays in the host).

use crate::q2_base_items::{base_item_classnames, item_spawn};
use crate::q2_player::SPAWN_CLASSNAMES;

/// Q2 gravity (`host.ts` `gravity()`).
pub const Q2_GRAVITY: f64 = 800.0;
/// Classic think cadence (`host.ts` `frameSeconds()`).
pub const Q2_FRAME_SECONDS: f64 = 0.1;

/// Saved actor id: (slot, generation).
pub type SavedActor = (i32, i32);

/// Save an actor id (None stays None).
pub fn save_actor(actor: Option<SavedActor>) -> Option<SavedActor> {
    actor
}

/// Resolve a saved actor against a live generation table: 0 gen = unknown.
/// The host owns the table; this is the pure lookup shape.
pub fn restore_actor(table: &[(SavedActor, i32)], saved: SavedActor) -> Option<&SavedActor> {
    table
        .iter()
        .find(|(id, gen)| *id == saved && *gen == saved.1)
        .map(|(id, _)| id)
}

/// Angular move begin: ramped speed, travel time, angular velocity, and the
/// schedule delay (full-speed: floor ticks; ramp: one frame).
/// Returns None when the move finishes immediately (time < frame).
pub fn angular_begin(
    delta: [f64; 3],
    speed: f64,
    entity_speed: f64,
    accel: f64,
    frame: f64,
) -> Option<(f64, [f64; 3], f64)> {
    let speed = if speed < entity_speed {
        entity_speed.min(speed + accel)
    } else {
        speed
    };
    let length = (delta[0] * delta[0] + delta[1] * delta[1] + delta[2] * delta[2]).sqrt();
    let time = length / speed;
    if time < frame {
        return None;
    }
    let omega = [delta[0] / time, delta[1] / time, delta[2] / time];
    let delay = if speed >= entity_speed {
        (time / frame).floor() * frame
    } else {
        frame
    };
    Some((time, omega, delay))
}

/// Rerelease angular moves start at speed 0 when accel differs from speed.
pub fn angular_start_speed(rerelease: bool, entity_speed: f64, accel: f64) -> f64 {
    if rerelease && accel != entity_speed {
        0.0
    } else {
        entity_speed
    }
}

/// Final angular velocity: delta / frame seconds.
pub fn angular_final_velocity(delta: [f64; 3], frame: f64) -> [f64; 3] {
    [delta[0] / frame, delta[1] / frame, delta[2] / frame]
}

// ---------------------------------------------------------------------------
// Angular motion checkpoint (`foundation/angular-motion.ts`
// `Q2AngularMotionCheckpoint`).
// ---------------------------------------------------------------------------

use crate::q2_checkpoint::SavedActor as CheckpointSavedActor;

/// One saved angular move (`Q2AngularMotionCheckpoint` entry).
#[derive(Clone, Debug, PartialEq)]
pub struct AngularMotionCheckpoint {
    pub actor: CheckpointSavedActor,
    pub destination: [f64; 3],
    pub speed: f64,
    pub done: String,
}

/// Checkpoint array (`Q2AngularMotionCheckpoint`).
pub type Q2AngularMotionCheckpoint = Vec<AngularMotionCheckpoint>;

/// Capture angular motion: deep clone over `game.entities.values()`.
pub fn capture_angular_motion(moves: &[AngularMotionCheckpoint]) -> Q2AngularMotionCheckpoint {
    moves.to_vec()
}

/// Restore guard: every saved actor + end function must resolve.
/// Mirrors `Q2 angular move checkpoint has no actor or end function`.
pub fn restore_angular_motion(
    checkpoint: &Q2AngularMotionCheckpoint,
    resolve_actor: &impl Fn(&CheckpointSavedActor) -> bool,
    resolve_done: &impl Fn(&str) -> bool,
) -> Result<(), String> {
    for entry in checkpoint {
        if !resolve_actor(&entry.actor) || !resolve_done(&entry.done) {
            return Err("Q2 angular move checkpoint has no actor or end function".to_string());
        }
    }
    Ok(())
}

/// Q2 transient effect models (CL_RegisterTEntModels).
pub const Q2_TRANSIENT_MODELS: [(&str, &str); 8] = [
    ("cable", "models/ctf/segment/tris.md2"),
    ("parasite", "models/monsters/parasite/segment/tris.md2"),
    ("explosion", "models/objects/explode/tris.md2"),
    ("flash", "models/objects/flash/tris.md2"),
    ("rocketExplosion", "models/objects/r_explode/tris.md2"),
    ("smoke", "models/objects/smoke/tris.md2"),
    ("lightning", "models/proj/lightning/tris.md2"),
    ("bfgExplosion", "sprites/s_bfg2.sp2"),
];

/// Q2 transient effect sounds (CL_RegisterTEntSounds).
pub const Q2_TRANSIENT_SOUNDS: &[&str] = &[
    "world/ric1.wav",
    "world/ric2.wav",
    "world/ric3.wav",
    "weapons/lashit.wav",
    "world/spark5.wav",
    "world/spark6.wav",
    "world/spark7.wav",
    "weapons/railgf1a.wav",
    "weapons/rocklx1a.wav",
    "weapons/grenlx1a.wav",
    "weapons/xpld_wat.wav",
    "player/land1.wav",
    "player/fall2.wav",
    "player/fall1.wav",
];

/// Rogue (mission pack) transient sounds.
pub const Q2_ROGUE_TRANSIENT_SOUNDS: &[&str] = &["weapons/tesla.wav", "weapons/disrupthit.wav"];

/// Model for a transient name, None for unknown.
pub fn transient_model(name: &str) -> Option<&'static str> {
    Q2_TRANSIENT_MODELS
        .iter()
        .find(|(key, _)| *key == name)
        .map(|(_, value)| *value)
}

#[cfg(test)]
mod foundation_tests {
    use super::*;

    fn near(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn actor_cases() {
        assert_eq!(save_actor(None), None);
        assert_eq!(save_actor(Some((3, 1))), Some((3, 1)));
        let table = [((1, 2), 2), ((3, 1), 1)];
        assert_eq!(restore_actor(&table, (3, 1)), Some(&(3, 1)));
        assert_eq!(restore_actor(&table, (3, 2)), None);
        assert_eq!(restore_actor(&table, (9, 1)), None);
    }

    #[test]
    fn angular_cases() {
        // full speed: time 100/100=1s, delay floor(1/0.1)*0.1 = 1.0
        let (time, omega, delay) =
            angular_begin([100.0, 0.0, 0.0], 100.0, 100.0, 10.0, 0.1).unwrap();
        assert!(near(time, 1.0) && near(omega[0], 100.0) && near(delay, 1.0));
        // ramping: speed 10 -> 20, time 5s, one-frame delay
        let (time, _, delay) = angular_begin([100.0, 0.0, 0.0], 10.0, 100.0, 10.0, 0.1).unwrap();
        assert!(near(time, 5.0) && near(delay, 0.1));
        // tiny move: done immediately
        assert_eq!(
            angular_begin([0.001, 0.0, 0.0], 100.0, 100.0, 10.0, 0.1),
            None
        );
        assert!(near(angular_start_speed(true, 100.0, 10.0), 0.0));
        assert!(near(angular_start_speed(false, 100.0, 10.0), 100.0));
        assert!(near(angular_start_speed(true, 100.0, 100.0), 100.0));
        let v = angular_final_velocity([10.0, -20.0, 30.0], 0.1);
        assert!(near(v[0], 100.0) && near(v[1], -200.0) && near(v[2], 300.0));
    }

    #[test]
    fn resource_cases() {
        assert_eq!(
            transient_model("smoke"),
            Some("models/objects/smoke/tris.md2")
        );
        assert_eq!(transient_model("bfgExplosion"), Some("sprites/s_bfg2.sp2"));
        assert_eq!(transient_model("nope"), None);
        assert_eq!(Q2_TRANSIENT_SOUNDS.len(), 14);
        assert_eq!(Q2_ROGUE_TRANSIENT_SOUNDS.len(), 2);
    }

    #[test]
    fn angular_checkpoint_round_trip() {
        use crate::q2_checkpoint::SavedActor;
        let entry = AngularMotionCheckpoint {
            actor: SavedActor { slot: 1, generation: 0 },
            destination: [90.0, 0.0, 0.0],
            speed: 100.0,
            done: "q2:angular/AngleMove_Done".to_string(),
        };
        let cp = capture_angular_motion(&[entry.clone()]);
        assert_eq!(cp.len(), 1);
        assert!(restore_angular_motion(&cp, &|_| true, &|_| true).is_ok());
        assert!(restore_angular_motion(&cp, &|_| false, &|_| true).is_err());
        assert!(restore_angular_motion(&cp, &|_| true, &|_| false).is_err());
    }
}

// ---------------------------------------------------------------------------
// Q2 monster definition assembly. Port of the assembly surface of
// `src/content/q2/foundation/monsters/index.ts` (`Q2MonsterDefinition`,
// `builtIn`, `q2SoldierVariants`) and
// `src/content/q2/base/monsters/index.ts`
// (`q2ClassicBaseMonsterDefinitions`). The per-frame AI wiring
// (`MonsterContext`, `setMove`, weapon dispatch) stays host-bound; the
// definition rows below are the exact source values the live runtime
// registers.

/// Monster move definition row (`Q2MonsterDefinition`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q2MonsterDefinition {
    pub classname: &'static str,
    pub kind: &'static str,
    pub model: &'static str,
    pub health: f64,
    pub gib_health: f64,
    pub mass: f64,
    pub bounds_min: [f64; 3],
    pub bounds_max: [f64; 3],
    pub scale: f64,
    pub initial_move: &'static str,
    pub has_melee: bool,
    pub has_ranged: bool,
    pub blind_fire: bool,
    pub skin: i32,
    pub count: i32,
    pub expansion: Option<&'static str>,
}

/// Normal humanoid bounds (`normalBounds`).
pub const NORMAL_BOUNDS_MIN: [f64; 3] = [-16.0, -16.0, -24.0];
/// Normal humanoid bounds (`normalBounds`).
pub const NORMAL_BOUNDS_MAX: [f64; 3] = [16.0, 16.0, 32.0];
/// Tank bounds.
pub const TANK_BOUNDS_MIN: [f64; 3] = [-32.0, -32.0, -16.0];
/// Tank bounds.
pub const TANK_BOUNDS_MAX: [f64; 3] = [32.0, 32.0, 72.0];
/// Boss3 rider bounds (`monster_boss3_stand` / Jorg / Makron).
pub const BOSS3_BOUNDS_MIN: [f64; 3] = [-32.0, -32.0, 0.0];
/// Boss3 rider bounds (`monster_boss3_stand` / Jorg / Makron).
pub const BOSS3_BOUNDS_MAX: [f64; 3] = [32.0, 32.0, 90.0];

/// `MonsterCallback` union (`monsters/actions.ts`) as a Rust enum:
/// named source callbacks retained for animation identity and save
/// state. Variants are declared in source-union order, so `as usize`
/// is the action index (see [`monster_action_index`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub enum MonsterCallback {
    InfantryMachineGun,
    InfantryAttack4Refire,
    InfantryCockGun,
    InfantryDead,
    InfantryDuckDown,
    InfantryDuckHold,
    InfantryDuckUp,
    InfantryFire,
    InfantryJump2Now,
    InfantryJumpNow,
    InfantryJumpWaitLand,
    InfantryRun,
    InfantrySetFiretime,
    InfantryShrink,
    InfantrySmack,
    InfantryStand,
    InfantrySwing,
    MonsterCheckProne,
    MonsterDoneDodge,
    MonsterDuckDown,
    MonsterDuckHold,
    MonsterDuckUp,
    MonsterFootstep,
    SoldierAttack1Refire1,
    SoldierAttack1Refire2,
    SoldierAttack1ShotgunCheck,
    SoldierAttack2Refire1,
    SoldierAttack2Refire2,
    SoldierAttack2ShotgunCheck,
    SoldierAttack3Refire,
    SoldierAttack6Refire,
    SoldierAttack6Refire1,
    SoldierAttack6Refire2,
    SoldierAttack6ShotgunCheck,
    SoldierBlind,
    SoldierBlindCheck,
    SoldierCock,
    SoldierDead,
    SoldierDeathShrink,
    SoldierDuckDown,
    SoldierDuckHold,
    SoldierDuckUp,
    SoldierFire1,
    SoldierFire2,
    SoldierFire3,
    SoldierFire4,
    SoldierFire5,
    SoldierFire6,
    SoldierFire7,
    SoldierFire8,
    SoldierIdle,
    SoldierRun,
    SoldierStand,
    SoldierStandUp,
    SoldierStartCharge,
    SoldierWalk1Random,
    SoldierhHyperLaserSoundEnd,
    SoldierhHyperLaserSoundStart,
    SoldierhHyperRefire1,
    SoldierhHyperRefire2,
    SoldierhHyperripper1,
    SoldierhHyperripper2,
    SoldierhHyperripper3,
    SoldierhHyperripper5,
    SoldierhHyperripper8,
}

impl MonsterCallback {
    /// Number of callbacks.
    pub const COUNT: usize = 65;

    /// Source name (`MonsterCallback` union member).
    pub const fn name(self) -> &'static str {
        match self {
            MonsterCallback::InfantryMachineGun => "InfantryMachineGun",
            MonsterCallback::InfantryAttack4Refire => "infantry_attack4_refire",
            MonsterCallback::InfantryCockGun => "infantry_cock_gun",
            MonsterCallback::InfantryDead => "infantry_dead",
            MonsterCallback::InfantryDuckDown => "infantry_duck_down",
            MonsterCallback::InfantryDuckHold => "infantry_duck_hold",
            MonsterCallback::InfantryDuckUp => "infantry_duck_up",
            MonsterCallback::InfantryFire => "infantry_fire",
            MonsterCallback::InfantryJump2Now => "infantry_jump2_now",
            MonsterCallback::InfantryJumpNow => "infantry_jump_now",
            MonsterCallback::InfantryJumpWaitLand => "infantry_jump_wait_land",
            MonsterCallback::InfantryRun => "infantry_run",
            MonsterCallback::InfantrySetFiretime => "infantry_set_firetime",
            MonsterCallback::InfantryShrink => "infantry_shrink",
            MonsterCallback::InfantrySmack => "infantry_smack",
            MonsterCallback::InfantryStand => "infantry_stand",
            MonsterCallback::InfantrySwing => "infantry_swing",
            MonsterCallback::MonsterCheckProne => "monster_check_prone",
            MonsterCallback::MonsterDoneDodge => "monster_done_dodge",
            MonsterCallback::MonsterDuckDown => "monster_duck_down",
            MonsterCallback::MonsterDuckHold => "monster_duck_hold",
            MonsterCallback::MonsterDuckUp => "monster_duck_up",
            MonsterCallback::MonsterFootstep => "monster_footstep",
            MonsterCallback::SoldierAttack1Refire1 => "soldier_attack1_refire1",
            MonsterCallback::SoldierAttack1Refire2 => "soldier_attack1_refire2",
            MonsterCallback::SoldierAttack1ShotgunCheck => "soldier_attack1_shotgun_check",
            MonsterCallback::SoldierAttack2Refire1 => "soldier_attack2_refire1",
            MonsterCallback::SoldierAttack2Refire2 => "soldier_attack2_refire2",
            MonsterCallback::SoldierAttack2ShotgunCheck => "soldier_attack2_shotgun_check",
            MonsterCallback::SoldierAttack3Refire => "soldier_attack3_refire",
            MonsterCallback::SoldierAttack6Refire => "soldier_attack6_refire",
            MonsterCallback::SoldierAttack6Refire1 => "soldier_attack6_refire1",
            MonsterCallback::SoldierAttack6Refire2 => "soldier_attack6_refire2",
            MonsterCallback::SoldierAttack6ShotgunCheck => "soldier_attack6_shotgun_check",
            MonsterCallback::SoldierBlind => "soldier_blind",
            MonsterCallback::SoldierBlindCheck => "soldier_blind_check",
            MonsterCallback::SoldierCock => "soldier_cock",
            MonsterCallback::SoldierDead => "soldier_dead",
            MonsterCallback::SoldierDeathShrink => "soldier_death_shrink",
            MonsterCallback::SoldierDuckDown => "soldier_duck_down",
            MonsterCallback::SoldierDuckHold => "soldier_duck_hold",
            MonsterCallback::SoldierDuckUp => "soldier_duck_up",
            MonsterCallback::SoldierFire1 => "soldier_fire1",
            MonsterCallback::SoldierFire2 => "soldier_fire2",
            MonsterCallback::SoldierFire3 => "soldier_fire3",
            MonsterCallback::SoldierFire4 => "soldier_fire4",
            MonsterCallback::SoldierFire5 => "soldier_fire5",
            MonsterCallback::SoldierFire6 => "soldier_fire6",
            MonsterCallback::SoldierFire7 => "soldier_fire7",
            MonsterCallback::SoldierFire8 => "soldier_fire8",
            MonsterCallback::SoldierIdle => "soldier_idle",
            MonsterCallback::SoldierRun => "soldier_run",
            MonsterCallback::SoldierStand => "soldier_stand",
            MonsterCallback::SoldierStandUp => "soldier_stand_up",
            MonsterCallback::SoldierStartCharge => "soldier_start_charge",
            MonsterCallback::SoldierWalk1Random => "soldier_walk1_random",
            MonsterCallback::SoldierhHyperLaserSoundEnd => "soldierh_hyper_laser_sound_end",
            MonsterCallback::SoldierhHyperLaserSoundStart => "soldierh_hyper_laser_sound_start",
            MonsterCallback::SoldierhHyperRefire1 => "soldierh_hyper_refire1",
            MonsterCallback::SoldierhHyperRefire2 => "soldierh_hyper_refire2",
            MonsterCallback::SoldierhHyperripper1 => "soldierh_hyperripper1",
            MonsterCallback::SoldierhHyperripper2 => "soldierh_hyperripper2",
            MonsterCallback::SoldierhHyperripper3 => "soldierh_hyperripper3",
            MonsterCallback::SoldierhHyperripper5 => "soldierh_hyperripper5",
            MonsterCallback::SoldierhHyperripper8 => "soldierh_hyperripper8",
        }
    }

    /// Parse a source name; None for unknown names.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::all().into_iter().find(|callback| callback.name() == name)
    }

    /// Action index (source-union order).
    pub const fn index(self) -> usize {
        self as usize
    }

    /// Every callback in source-union order.
    pub const fn all() -> [MonsterCallback; 65] {
        [
            MonsterCallback::InfantryMachineGun,
            MonsterCallback::InfantryAttack4Refire,
            MonsterCallback::InfantryCockGun,
            MonsterCallback::InfantryDead,
            MonsterCallback::InfantryDuckDown,
            MonsterCallback::InfantryDuckHold,
            MonsterCallback::InfantryDuckUp,
            MonsterCallback::InfantryFire,
            MonsterCallback::InfantryJump2Now,
            MonsterCallback::InfantryJumpNow,
            MonsterCallback::InfantryJumpWaitLand,
            MonsterCallback::InfantryRun,
            MonsterCallback::InfantrySetFiretime,
            MonsterCallback::InfantryShrink,
            MonsterCallback::InfantrySmack,
            MonsterCallback::InfantryStand,
            MonsterCallback::InfantrySwing,
            MonsterCallback::MonsterCheckProne,
            MonsterCallback::MonsterDoneDodge,
            MonsterCallback::MonsterDuckDown,
            MonsterCallback::MonsterDuckHold,
            MonsterCallback::MonsterDuckUp,
            MonsterCallback::MonsterFootstep,
            MonsterCallback::SoldierAttack1Refire1,
            MonsterCallback::SoldierAttack1Refire2,
            MonsterCallback::SoldierAttack1ShotgunCheck,
            MonsterCallback::SoldierAttack2Refire1,
            MonsterCallback::SoldierAttack2Refire2,
            MonsterCallback::SoldierAttack2ShotgunCheck,
            MonsterCallback::SoldierAttack3Refire,
            MonsterCallback::SoldierAttack6Refire,
            MonsterCallback::SoldierAttack6Refire1,
            MonsterCallback::SoldierAttack6Refire2,
            MonsterCallback::SoldierAttack6ShotgunCheck,
            MonsterCallback::SoldierBlind,
            MonsterCallback::SoldierBlindCheck,
            MonsterCallback::SoldierCock,
            MonsterCallback::SoldierDead,
            MonsterCallback::SoldierDeathShrink,
            MonsterCallback::SoldierDuckDown,
            MonsterCallback::SoldierDuckHold,
            MonsterCallback::SoldierDuckUp,
            MonsterCallback::SoldierFire1,
            MonsterCallback::SoldierFire2,
            MonsterCallback::SoldierFire3,
            MonsterCallback::SoldierFire4,
            MonsterCallback::SoldierFire5,
            MonsterCallback::SoldierFire6,
            MonsterCallback::SoldierFire7,
            MonsterCallback::SoldierFire8,
            MonsterCallback::SoldierIdle,
            MonsterCallback::SoldierRun,
            MonsterCallback::SoldierStand,
            MonsterCallback::SoldierStandUp,
            MonsterCallback::SoldierStartCharge,
            MonsterCallback::SoldierWalk1Random,
            MonsterCallback::SoldierhHyperLaserSoundEnd,
            MonsterCallback::SoldierhHyperLaserSoundStart,
            MonsterCallback::SoldierhHyperRefire1,
            MonsterCallback::SoldierhHyperRefire2,
            MonsterCallback::SoldierhHyperripper1,
            MonsterCallback::SoldierhHyperripper2,
            MonsterCallback::SoldierhHyperripper3,
            MonsterCallback::SoldierhHyperripper5,
            MonsterCallback::SoldierhHyperripper8,
        ]
    }
}

/// String projection of [`MonsterCallback::all`] in source-union order:
/// animation-identity names retained for save state.
pub const Q2_MONSTER_ACTIONS: [&str; 65] = [
    MonsterCallback::InfantryMachineGun.name(),
    MonsterCallback::InfantryAttack4Refire.name(),
    MonsterCallback::InfantryCockGun.name(),
    MonsterCallback::InfantryDead.name(),
    MonsterCallback::InfantryDuckDown.name(),
    MonsterCallback::InfantryDuckHold.name(),
    MonsterCallback::InfantryDuckUp.name(),
    MonsterCallback::InfantryFire.name(),
    MonsterCallback::InfantryJump2Now.name(),
    MonsterCallback::InfantryJumpNow.name(),
    MonsterCallback::InfantryJumpWaitLand.name(),
    MonsterCallback::InfantryRun.name(),
    MonsterCallback::InfantrySetFiretime.name(),
    MonsterCallback::InfantryShrink.name(),
    MonsterCallback::InfantrySmack.name(),
    MonsterCallback::InfantryStand.name(),
    MonsterCallback::InfantrySwing.name(),
    MonsterCallback::MonsterCheckProne.name(),
    MonsterCallback::MonsterDoneDodge.name(),
    MonsterCallback::MonsterDuckDown.name(),
    MonsterCallback::MonsterDuckHold.name(),
    MonsterCallback::MonsterDuckUp.name(),
    MonsterCallback::MonsterFootstep.name(),
    MonsterCallback::SoldierAttack1Refire1.name(),
    MonsterCallback::SoldierAttack1Refire2.name(),
    MonsterCallback::SoldierAttack1ShotgunCheck.name(),
    MonsterCallback::SoldierAttack2Refire1.name(),
    MonsterCallback::SoldierAttack2Refire2.name(),
    MonsterCallback::SoldierAttack2ShotgunCheck.name(),
    MonsterCallback::SoldierAttack3Refire.name(),
    MonsterCallback::SoldierAttack6Refire.name(),
    MonsterCallback::SoldierAttack6Refire1.name(),
    MonsterCallback::SoldierAttack6Refire2.name(),
    MonsterCallback::SoldierAttack6ShotgunCheck.name(),
    MonsterCallback::SoldierBlind.name(),
    MonsterCallback::SoldierBlindCheck.name(),
    MonsterCallback::SoldierCock.name(),
    MonsterCallback::SoldierDead.name(),
    MonsterCallback::SoldierDeathShrink.name(),
    MonsterCallback::SoldierDuckDown.name(),
    MonsterCallback::SoldierDuckHold.name(),
    MonsterCallback::SoldierDuckUp.name(),
    MonsterCallback::SoldierFire1.name(),
    MonsterCallback::SoldierFire2.name(),
    MonsterCallback::SoldierFire3.name(),
    MonsterCallback::SoldierFire4.name(),
    MonsterCallback::SoldierFire5.name(),
    MonsterCallback::SoldierFire6.name(),
    MonsterCallback::SoldierFire7.name(),
    MonsterCallback::SoldierFire8.name(),
    MonsterCallback::SoldierIdle.name(),
    MonsterCallback::SoldierRun.name(),
    MonsterCallback::SoldierStand.name(),
    MonsterCallback::SoldierStandUp.name(),
    MonsterCallback::SoldierStartCharge.name(),
    MonsterCallback::SoldierWalk1Random.name(),
    MonsterCallback::SoldierhHyperLaserSoundEnd.name(),
    MonsterCallback::SoldierhHyperLaserSoundStart.name(),
    MonsterCallback::SoldierhHyperRefire1.name(),
    MonsterCallback::SoldierhHyperRefire2.name(),
    MonsterCallback::SoldierhHyperripper1.name(),
    MonsterCallback::SoldierhHyperripper2.name(),
    MonsterCallback::SoldierhHyperripper3.name(),
    MonsterCallback::SoldierhHyperripper5.name(),
    MonsterCallback::SoldierhHyperripper8.name(),
];

/// Base entity classnames supplied by `q2/base/entities/index.ts`
/// (`q2BaseEntityClassnames`).
pub const Q2_BASE_ENTITY_CLASSNAMES: [&str; 38] = [
    "func_plat",
    "func_door_secret",
    "trigger_elevator",
    "func_conveyor",
    "func_killbox",
    "func_object",
    "trigger_push",
    "trigger_hurt",
    "trigger_gravity",
    "trigger_monsterjump",
    "target_temp_entity",
    "target_spawner",
    "target_blaster",
    "target_crosslevel_trigger",
    "target_crosslevel_target",
    "target_laser",
    "target_lightramp",
    "target_earthquake",
    "target_character",
    "target_string",
    "func_clock",
    "viewthing",
    "misc_blackhole",
    "misc_eastertank",
    "misc_easterchick",
    "misc_easterchick2",
    "monster_commander_body",
    "misc_bigviper",
    "misc_viper_bomb",
    "light_mine1",
    "light_mine2",
    "misc_gib_arm",
    "misc_gib_leg",
    "misc_teleporter",
    "misc_teleporter_dest",
    "turret_base",
    "turret_breach",
    "turret_driver",
];

/// Action index lookup over [`MonsterCallback`]: None for unknown names.
pub fn monster_action_index(name: &str) -> Option<usize> {
    MonsterCallback::from_name(name).map(MonsterCallback::index)
}

/// Classic base monster definitions (`q2ClassicBaseMonsterDefinitions`):
/// the 20 species registered by the base game. Rerelease providers replace
/// changed species; the rows below are the classic values.
pub fn q2_classic_base_monster_definitions() -> Vec<Q2MonsterDefinition> {
    vec![
        Q2MonsterDefinition { classname: "monster_berserk", kind: "berserk", model: "models/monsters/berserk/tris.md2", health: 240.0, gib_health: -60.0, mass: 250.0, bounds_min: NORMAL_BOUNDS_MIN, bounds_max: NORMAL_BOUNDS_MAX, scale: 1.0, initial_move: "berserk_move_stand", has_melee: true, has_ranged: false, blind_fire: false, skin: 0, count: 0, expansion: None },
        Q2MonsterDefinition { classname: "monster_brain", kind: "brain", model: "models/monsters/brain/tris.md2", health: 300.0, gib_health: -150.0, mass: 400.0, bounds_min: NORMAL_BOUNDS_MIN, bounds_max: NORMAL_BOUNDS_MAX, scale: 1.0, initial_move: "brain_move_stand", has_melee: true, has_ranged: false, blind_fire: false, skin: 0, count: 0, expansion: None },
        Q2MonsterDefinition { classname: "monster_chick", kind: "chick", model: "models/monsters/bitch/tris.md2", health: 175.0, gib_health: -70.0, mass: 200.0, bounds_min: NORMAL_BOUNDS_MIN, bounds_max: NORMAL_BOUNDS_MAX, scale: 1.0, initial_move: "chick_move_stand", has_melee: true, has_ranged: true, blind_fire: false, skin: 0, count: 0, expansion: None },
        Q2MonsterDefinition { classname: "monster_flipper", kind: "flipper", model: "models/monsters/flipper/tris.md2", health: 50.0, gib_health: -30.0, mass: 100.0, bounds_min: NORMAL_BOUNDS_MIN, bounds_max: NORMAL_BOUNDS_MAX, scale: 1.0, initial_move: "flipper_move_stand", has_melee: true, has_ranged: false, blind_fire: false, skin: 0, count: 0, expansion: None },
        Q2MonsterDefinition { classname: "monster_floater", kind: "floater", model: "models/monsters/float/tris.md2", health: 200.0, gib_health: -80.0, mass: 300.0, bounds_min: NORMAL_BOUNDS_MIN, bounds_max: NORMAL_BOUNDS_MAX, scale: 1.0, initial_move: "floater_move_stand1", has_melee: true, has_ranged: true, blind_fire: false, skin: 0, count: 0, expansion: None },
        Q2MonsterDefinition { classname: "monster_flyer", kind: "flyer", model: "models/monsters/flyer/tris.md2", health: 50.0, gib_health: 0.0, mass: 50.0, bounds_min: NORMAL_BOUNDS_MIN, bounds_max: NORMAL_BOUNDS_MAX, scale: 1.0, initial_move: "flyer_move_stand", has_melee: true, has_ranged: true, blind_fire: false, skin: 0, count: 0, expansion: None },
        Q2MonsterDefinition { classname: "monster_gladiator", kind: "gladiator", model: "models/monsters/gladiatr/tris.md2", health: 400.0, gib_health: -175.0, mass: 400.0, bounds_min: NORMAL_BOUNDS_MIN, bounds_max: NORMAL_BOUNDS_MAX, scale: 1.0, initial_move: "gladiator_move_stand", has_melee: true, has_ranged: true, blind_fire: true, skin: 0, count: 0, expansion: None },
        Q2MonsterDefinition { classname: "monster_gunner", kind: "gunner", model: "models/monsters/gunner/tris.md2", health: 175.0, gib_health: -70.0, mass: 200.0, bounds_min: NORMAL_BOUNDS_MIN, bounds_max: NORMAL_BOUNDS_MAX, scale: 1.0, initial_move: "gunner_move_stand", has_melee: false, has_ranged: true, blind_fire: false, skin: 0, count: 0, expansion: None },
        Q2MonsterDefinition { classname: "monster_hover", kind: "hover", model: "models/monsters/hover/tris.md2", health: 240.0, gib_health: -100.0, mass: 150.0, bounds_min: NORMAL_BOUNDS_MIN, bounds_max: NORMAL_BOUNDS_MAX, scale: 1.0, initial_move: "hover_move_stand", has_melee: false, has_ranged: true, blind_fire: false, skin: 0, count: 0, expansion: None },
        Q2MonsterDefinition { classname: "monster_medic", kind: "medic", model: "models/monsters/medic/tris.md2", health: 300.0, gib_health: -130.0, mass: 400.0, bounds_min: NORMAL_BOUNDS_MIN, bounds_max: NORMAL_BOUNDS_MAX, scale: 1.0, initial_move: "medic_move_stand", has_melee: false, has_ranged: true, blind_fire: false, skin: 0, count: 0, expansion: None },
        Q2MonsterDefinition { classname: "monster_mutant", kind: "mutant", model: "models/monsters/mutant/tris.md2", health: 300.0, gib_health: -120.0, mass: 300.0, bounds_min: NORMAL_BOUNDS_MIN, bounds_max: NORMAL_BOUNDS_MAX, scale: 1.0, initial_move: "mutant_move_stand", has_melee: true, has_ranged: true, blind_fire: false, skin: 0, count: 0, expansion: None },
        Q2MonsterDefinition { classname: "monster_parasite", kind: "parasite", model: "models/monsters/parasite/tris.md2", health: 175.0, gib_health: -50.0, mass: 250.0, bounds_min: NORMAL_BOUNDS_MIN, bounds_max: NORMAL_BOUNDS_MAX, scale: 1.0, initial_move: "parasite_move_stand", has_melee: true, has_ranged: false, blind_fire: false, skin: 0, count: 0, expansion: None },
        Q2MonsterDefinition { classname: "monster_supertank", kind: "supertank", model: "models/monsters/boss1/tris.md2", health: 1500.0, gib_health: -500.0, mass: 800.0, bounds_min: TANK_BOUNDS_MIN, bounds_max: TANK_BOUNDS_MAX, scale: 1.0, initial_move: "supertank_move_stand", has_melee: true, has_ranged: true, blind_fire: false, skin: 0, count: 0, expansion: None },
        Q2MonsterDefinition { classname: "monster_tank", kind: "tank", model: "models/monsters/tank/tris.md2", health: 750.0, gib_health: -200.0, mass: 500.0, bounds_min: TANK_BOUNDS_MIN, bounds_max: TANK_BOUNDS_MAX, scale: 1.0, initial_move: "tank_move_stand", has_melee: true, has_ranged: true, blind_fire: false, skin: 0, count: 0, expansion: None },
        Q2MonsterDefinition { classname: "monster_tank_commander", kind: "tank", model: "models/monsters/tank/tris.md2", health: 1000.0, gib_health: -225.0, mass: 500.0, bounds_min: TANK_BOUNDS_MIN, bounds_max: TANK_BOUNDS_MAX, scale: 1.0, initial_move: "tank_move_stand", has_melee: true, has_ranged: true, blind_fire: false, skin: 0, count: 0, expansion: None },
        Q2MonsterDefinition { classname: "monster_boss2", kind: "boss2", model: "models/monsters/boss2/tris.md2", health: 2000.0, gib_health: -200.0, mass: 1000.0, bounds_min: TANK_BOUNDS_MIN, bounds_max: TANK_BOUNDS_MAX, scale: 1.0, initial_move: "boss2_move_stand", has_melee: true, has_ranged: true, blind_fire: false, skin: 0, count: 0, expansion: None },
        Q2MonsterDefinition { classname: "monster_jorg", kind: "jorg", model: "models/monsters/boss3/rider/tris.md2", health: 3000.0, gib_health: -2000.0, mass: 1000.0, bounds_min: BOSS3_BOUNDS_MIN, bounds_max: BOSS3_BOUNDS_MAX, scale: 1.0, initial_move: "jorg_move_stand", has_melee: true, has_ranged: true, blind_fire: false, skin: 0, count: 0, expansion: None },
        Q2MonsterDefinition { classname: "monster_makron", kind: "makron", model: "models/monsters/boss3/rider/tris.md2", health: 3000.0, gib_health: -2000.0, mass: 500.0, bounds_min: BOSS3_BOUNDS_MIN, bounds_max: BOSS3_BOUNDS_MAX, scale: 1.0, initial_move: "makron_move_sight", has_melee: true, has_ranged: true, blind_fire: false, skin: 0, count: 0, expansion: None },
        Q2MonsterDefinition { classname: "misc_actor", kind: "actor", model: "players/male/tris.md2", health: 100.0, gib_health: -80.0, mass: 200.0, bounds_min: NORMAL_BOUNDS_MIN, bounds_max: NORMAL_BOUNDS_MAX, scale: 1.0, initial_move: "actor_move_stand", has_melee: false, has_ranged: false, blind_fire: false, skin: 0, count: 0, expansion: None },
        Q2MonsterDefinition { classname: "misc_insane", kind: "insane", model: "models/monsters/insane/tris.md2", health: 100.0, gib_health: -50.0, mass: 300.0, bounds_min: NORMAL_BOUNDS_MIN, bounds_max: NORMAL_BOUNDS_MAX, scale: 1.0, initial_move: "insane_move_stand_normal", has_melee: true, has_ranged: false, blind_fire: false, skin: 0, count: 0, expansion: None },
    ]
}

/// Built-in infantry + soldier definitions (`builtIn`): infantry plus the
/// edition-gated soldier family. `rerelease` selects the Xatrix roster.
pub fn q2_builtin_monster_definitions(rerelease: bool) -> Vec<Q2MonsterDefinition> {
    use crate::q2_soldier_variants::{INFANTRY_HEALTH, INFANTRY_MODEL, SOLDIER_VARIANTS, infantry_gib};
    let edition = if rerelease { "rerelease" } else { "classic" };
    let mut defs = vec![Q2MonsterDefinition {
        classname: "monster_infantry",
        kind: "infantry",
        model: INFANTRY_MODEL,
        health: INFANTRY_HEALTH,
        gib_health: infantry_gib(rerelease),
        mass: 200.0,
        bounds_min: NORMAL_BOUNDS_MIN,
        bounds_max: NORMAL_BOUNDS_MAX,
        scale: 1.0,
        initial_move: "infantry_move_stand",
        has_melee: false,
        has_ranged: true,
        blind_fire: false,
        skin: 0,
        count: 0,
        expansion: None,
    }];
    for variant in SOLDIER_VARIANTS {
        let available = match variant.expansion {
            None => true,
            Some(ex) => ex == edition,
        };
        if !available {
            continue;
        }
        defs.push(Q2MonsterDefinition {
            classname: variant.classname,
            kind: "soldier",
            model: "models/monsters/soldier/tris.md2",
            health: variant.health,
            gib_health: -30.0,
            mass: 100.0,
            bounds_min: NORMAL_BOUNDS_MIN,
            bounds_max: NORMAL_BOUNDS_MAX,
            scale: 1.0,
            initial_move: "soldier_move_stand1",
            has_melee: false,
            has_ranged: true,
            blind_fire: variant.weapon != "machinegun",
            skin: variant.skin,
            count: variant.count,
            expansion: variant.expansion,
        });
    }
    defs
}

/// All monster definitions the foundation registers for an edition:
/// built-ins plus the classic base roster.
pub fn q2_all_monster_definitions(rerelease: bool) -> Vec<Q2MonsterDefinition> {
    let mut all = q2_builtin_monster_definitions(rerelease);
    all.extend(q2_classic_base_monster_definitions());
    all
}

/// Lookup a definition by classname.
pub fn monster_definition<'a>(defs: &'a [Q2MonsterDefinition], classname: &str) -> Option<&'a Q2MonsterDefinition> {
    defs.iter().find(|entry| entry.classname == classname)
}

#[cfg(test)]
mod monster_assembly_tests {
    use super::*;

    #[test]
    fn classic_base_roster() {
        let defs = q2_classic_base_monster_definitions();
        assert_eq!(defs.len(), 20);
        for entry in &defs {
            assert!(entry.health > 0.0, "{}", entry.classname);
            assert!(entry.model.ends_with("tris.md2"), "{}", entry.classname);
            assert!(!entry.initial_move.is_empty());
        }
        let berserk = monster_definition(&defs, "monster_berserk").unwrap();
        assert_eq!(berserk.health, 240.0);
        assert_eq!(berserk.gib_health, -60.0);
        assert_eq!(berserk.initial_move, "berserk_move_stand");
        let tank_commander = monster_definition(&defs, "monster_tank_commander").unwrap();
        assert_eq!(tank_commander.health, 1000.0);
        let insane = monster_definition(&defs, "misc_insane").unwrap();
        assert_eq!(insane.health, 100.0);
        assert!(monster_definition(&defs, "monster_nope").is_none());
    }

    #[test]
    fn builtin_edition_gating() {
        let classic = q2_builtin_monster_definitions(false);
        assert_eq!(classic.len(), 4);
        assert!(monster_definition(&classic, "monster_infantry").is_some());
        assert!(monster_definition(&classic, "monster_soldier").is_some());
        assert!(monster_definition(&classic, "monster_soldier_ripper").is_none());
        let rerelease = q2_builtin_monster_definitions(true);
        assert_eq!(rerelease.len(), 7);
        assert!(monster_definition(&rerelease, "monster_soldier_ripper").is_some());
        assert!(monster_definition(&rerelease, "monster_soldier_lasergun").is_some());
        let all = q2_all_monster_definitions(false);
        assert_eq!(all.len(), 24);
        let all_rerelease = q2_all_monster_definitions(true);
        assert_eq!(all_rerelease.len(), 27);
    }

    #[test]
    fn action_and_entity_tables() {
        assert_eq!(Q2_MONSTER_ACTIONS.len(), 65);
        assert_eq!(monster_action_index("soldier_stand"), Some(52));
        assert_eq!(monster_action_index("infantry_stand"), Some(15));
        assert_eq!(monster_action_index("nope"), None);
        assert!(monster_action_index("InfantryMachineGun").is_some());
        assert_eq!(Q2_BASE_ENTITY_CLASSNAMES.len(), 38);
        assert!(Q2_BASE_ENTITY_CLASSNAMES.contains(&"func_plat"));
        assert!(Q2_BASE_ENTITY_CLASSNAMES.contains(&"turret_driver"));
        assert!(Q2_BASE_ENTITY_CLASSNAMES.contains(&"func_door_secret"));
    }
}

// ---------------------------------------------------------------------------
// Foundation class registration (`Q2Foundation` in
// `src/content/q2/foundation/runtime.ts` composing
// `Q2ItemModule`, `Q2Players`, `Q2Monsters`, `Q2BaseEntityModule` and
// the equipment adapters). Every other home kernel is reuse-only here:
// items from `q2_base_items`, spawns from `q2_player`, monsters from
// the definition rows above, entities from the classname table above.
// Unknown classnames fail closed; host modules own the wiring.

// ---------------------------------------------------------------------------

/// Spawn module owning a classname (`Q2Foundation` composition order).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q2ClassModule {
    Items,
    Players,
    Monsters,
    Entities,
    Equipment,
    Unsupported,
}

/// Equipment-adapter classnames (grapple slots): registered outside
/// the item catalog, in `src/content/q2/equipment/grapple-weapon.ts`.
pub const EQUIPMENT_CLASSNAMES: &[&str] = &["weapon_grapple", "weapon_hook"];

/// Route a classname to its owning live module. Items and entities are
/// exact catalog/table hits; monsters are definition hits in either
/// edition; player spawns are the `selectQ2Spawn` families.
pub fn q2_class_module(classname: &str) -> Q2ClassModule {
    if item_spawn(classname).is_some() {
        return Q2ClassModule::Items;
    }
    if SPAWN_CLASSNAMES.contains(&classname) {
        return Q2ClassModule::Players;
    }
    let classic = q2_all_monster_definitions(false);
    let rerelease = q2_all_monster_definitions(true);
    if monster_definition(&classic, classname).is_some()
        || monster_definition(&rerelease, classname).is_some()
    {
        return Q2ClassModule::Monsters;
    }
    if Q2_BASE_ENTITY_CLASSNAMES.contains(&classname) {
        return Q2ClassModule::Entities;
    }
    if EQUIPMENT_CLASSNAMES.contains(&classname) {
        return Q2ClassModule::Equipment;
    }
    Q2ClassModule::Unsupported
}

/// Every classname the foundation registers for an edition: monster
/// definitions plus items, player spawns, base entities and equipment.
pub fn foundation_classnames(rerelease: bool) -> Vec<String> {
    let mut names: Vec<String> = q2_all_monster_definitions(rerelease)
        .iter()
        .map(|entry| entry.classname.to_string())
        .collect();
    names.extend(base_item_classnames().into_iter().map(str::to_string));
    names.extend(SPAWN_CLASSNAMES.iter().map(|name| name.to_string()));
    names.extend(Q2_BASE_ENTITY_CLASSNAMES.iter().map(|name| name.to_string()));
    names.extend(EQUIPMENT_CLASSNAMES.iter().map(|name| name.to_string()));
    names.sort();
    names.dedup();
    names
}

/// `Q2Foundation` registration guard: duplicates fail closed, and
/// classnames no built-in module owns fail closed (missionpack and
/// foreign composition rows are host modules, registered separately).
pub fn register_class(existing: &[String], classname: &str) -> Result<Q2ClassModule, String> {
    if existing.iter().any(|name| name == classname) {
        return Err(format!("Q2 classname already registered: {}", classname));
    }
    let module = q2_class_module(classname);
    if module == Q2ClassModule::Unsupported {
        return Err(format!(
            "Q2 classname needs a host module: {}",
            classname
        ));
    }
    Ok(module)
}

#[cfg(test)]
mod class_registration_tests {
    use super::*;

    #[test]
    fn module_routing() {
        assert_eq!(q2_class_module("ammo_bullets"), Q2ClassModule::Items);
        assert_eq!(q2_class_module("weapon_bfg"), Q2ClassModule::Items);
        assert_eq!(q2_class_module("info_player_coop"), Q2ClassModule::Players);
        assert_eq!(q2_class_module("monster_berserk"), Q2ClassModule::Monsters);
        // Rerelease-only soldier variants still route to monsters.
        assert_eq!(q2_class_module("monster_soldier_ripper"), Q2ClassModule::Monsters);
        assert_eq!(q2_class_module("func_plat"), Q2ClassModule::Entities);
        assert_eq!(q2_class_module("turret_driver"), Q2ClassModule::Entities);
        assert_eq!(q2_class_module("weapon_grapple"), Q2ClassModule::Equipment);
        assert_eq!(q2_class_module("weapon_hook"), Q2ClassModule::Equipment);
        assert_eq!(q2_class_module("item_nope"), Q2ClassModule::Unsupported);
        assert_eq!(q2_class_module("nope"), Q2ClassModule::Unsupported);
    }

    #[test]
    fn registration() {
        let names = foundation_classnames(false);
        assert!(names.contains(&"monster_berserk".to_string()));
        assert!(names.contains(&"ammo_bullets".to_string()));
        assert!(names.contains(&"info_player_coop".to_string()));
        assert!(names.contains(&"func_plat".to_string()));
        assert!(names.contains(&"weapon_grapple".to_string()));
        assert!(!names.contains(&"monster_soldier_ripper".to_string()));
        let rerelease = foundation_classnames(true);
        assert!(rerelease.contains(&"monster_soldier_ripper".to_string()));
        assert_eq!(rerelease.len(), names.len() + 3);
        assert_eq!(
            register_class(&["ammo_bullets".to_string()], "ammo_bullets"),
            Err("Q2 classname already registered: ammo_bullets".to_string())
        );
        assert_eq!(
            register_class(&[], "nope"),
            Err("Q2 classname needs a host module: nope".to_string())
        );
        assert_eq!(register_class(&[], "func_plat"), Ok(Q2ClassModule::Entities));
    }
}

// ---------------------------------------------------------------------------
// Live angular motion (`Q2AngularMotion` in `foundation/angular-motion.ts`):
// `callbacks` / `moveTo` / `AngleMove_Begin` / `AngleMove_Final` /
// `AngleMove_Done`, executing in-crate against an in-memory world (trait
// seam). Think names derive from the instance callback prefix exactly
// like the TS `callbacks` getter, `moveTo` registers them before
// recording the move, and [`AngularMotionLive::dispatch_think`]
// executes a scheduled think by name. The float kernels above
// (`angular_start_speed`, `angular_final_velocity`) are reused verbatim;
// `begin` inlines `angular_begin`'s math so the ramped speed persists
// on the runtime, exactly like TS `state.speed`.
// ---------------------------------------------------------------------------

use std::collections::HashMap;

/// Default callback prefix (`Q2AngularMotion` constructor default
/// `callbackPrefix = "q2:angular"`).
pub const ANGULAR_CALLBACK_PREFIX: &str = "q2:angular";
/// Think name (`Q2AngularMotion.callbacks`): angular begin.
pub const ANGULAR_THINK_BEGIN: &str = "q2:angular/AngleMove_Begin";
/// Think name (`Q2AngularMotion.callbacks`): angular final leg.
pub const ANGULAR_THINK_FINAL: &str = "q2:angular/AngleMove_Final";
/// Think name (`Q2AngularMotion.callbacks`): angular completion (`done`).
pub const ANGULAR_THINK_DONE: &str = "q2:angular/AngleMove_Done";

/// Live angular move state (one `moves` entry in `angular-motion.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct AngularMoveRuntime {
    pub actor: CheckpointSavedActor,
    pub slot: u32,
    pub destination: [f64; 3],
    pub speed: f64,
    pub done: String,
}

#[derive(Clone, Debug)]
pub struct AngularMotionLive {
    callback_prefix: String,
    moves: HashMap<u32, AngularMoveRuntime>,
}

impl Default for AngularMotionLive {
    fn default() -> Self {
        Self::new()
    }
}

/// In-memory world seam the angular steppers execute against
/// (`Q2GameServices` subset used by `Q2AngularMotion`). Implemented by
/// `Q2Foundation`.
pub trait AngularMotionWorld {
    /// Body angles for the actor slot (TS `game.body(entity).angles`).
    fn am_angles(&self, slot: u32) -> Option<[f64; 3]>;
    /// Write angular velocity and pump motion.
    fn am_set_angular_velocity(&mut self, slot: u32, velocity: [f64; 3]);
    /// Edition selector (rerelease start-speed leg).
    fn am_rerelease(&self) -> bool;
    /// Frame cadence (TS `game.host.frameSeconds()`).
    fn am_frame_seconds(&self) -> f64;
    /// Entity speed `(speed, accel)` (TS `entity.speed/accel`).
    fn am_entity_rates(&self, slot: u32) -> Option<(f64, f64)>;
    /// Team-anchor check for the immediate begin (TS
    /// `game.currentActor?.equals(entity.teamMaster ?? entity.actor.id)`).
    fn am_is_anchor(&self, slot: u32) -> bool;
    /// Schedule the slot's next think.
    fn am_schedule(&mut self, slot: u32, delay: f64, think: &str);
    /// Register this instance's think callbacks (TS
    /// `game.sourceCallbacks.register(this.callbacks)`, the first
    /// statement of `moveTo`). The default keeps hosts that
    /// pre-register the default-prefixed names working unchanged.
    fn am_register_think_callbacks(&mut self, _names: &[String]) -> Result<(), String> {
        Ok(())
    }
    /// Run the `done` callback after `AngleMove_Done`.
    fn am_run_done(&mut self, slot: u32, done: &str) -> Result<(), String>;
}

impl AngularMotionLive {
    /// Empty live table with the default callback prefix
    /// (`constructor(callbackPrefix = "q2:angular")`).
    pub fn new() -> Self {
        Self::with_callback_prefix(ANGULAR_CALLBACK_PREFIX)
    }

    /// Empty live table with a caller callback prefix (TS
    /// `Q2AngularMotion(callbackPrefix)`, e.g. the mover module's
    /// `"q2:foundation/angular"` instance).
    pub fn with_callback_prefix(callback_prefix: &str) -> Self {
        Self {
            callback_prefix: callback_prefix.to_string(),
            moves: HashMap::new(),
        }
    }

    /// This instance's callback prefix.
    pub fn callback_prefix(&self) -> &str {
        &self.callback_prefix
    }

    /// `AngleMove_Begin` think name for this instance's prefix.
    pub fn begin_think_name(&self) -> String {
        format!("{}/AngleMove_Begin", self.callback_prefix)
    }

    /// `AngleMove_Final` think name for this instance's prefix.
    pub fn final_think_name(&self) -> String {
        format!("{}/AngleMove_Final", self.callback_prefix)
    }

    /// `AngleMove_Done` think name for this instance's prefix.
    pub fn done_think_name(&self) -> String {
        format!("{}/AngleMove_Done", self.callback_prefix)
    }

    /// Think names of the `callbacks` getter, in source record order
    /// (`AngleMove_Done`, `AngleMove_Final`, `AngleMove_Begin`).
    pub fn think_names(&self) -> [String; 3] {
        [
            self.done_think_name(),
            self.final_think_name(),
            self.begin_think_name(),
        ]
    }

    /// `callbacks` getter (`Q2CallbackDefinitions` think leg): the
    /// three prefixed think names as `(name, handle)` definitions,
    /// the handle being the source name itself.
    pub fn callbacks(&self) -> Vec<(String, String)> {
        self.think_names()
            .into_iter()
            .map(|name| (name.clone(), name))
            .collect()
    }

    /// Execute one scheduled think by name: this instance's
    /// `AngleMove_Begin` / `AngleMove_Final` / `AngleMove_Done`
    /// steppers run and the result is `Ok(true)`; any other name is
    /// not this instance's callback (`Ok(false)`).
    pub fn dispatch_think(
        &mut self,
        world: &mut dyn AngularMotionWorld,
        slot: u32,
        name: &str,
    ) -> Result<bool, String> {
        if name == self.begin_think_name() {
            self.begin(world, slot)?;
        } else if name == self.final_think_name() {
            self.final_step(world, slot)?;
        } else if name == self.done_think_name() {
            self.done_step(world, slot)?;
        } else {
            return Ok(false);
        }
        Ok(true)
    }

    /// True when an angular move is active for the slot.
    pub fn is_active(&self, slot: u32) -> bool {
        self.moves.contains_key(&slot)
    }

    /// `moveTo`: register this instance's think callbacks, record the
    /// move at the rerelease start speed, zero the angular velocity,
    /// then run `AngleMove_Begin` immediately for the team anchor or
    /// schedule it one frame out.
    pub fn move_to(
        &mut self,
        world: &mut dyn AngularMotionWorld,
        slot: u32,
        generation: i32,
        destination: [f64; 3],
        done: &str,
    ) -> Result<(), String> {
        let names = self.think_names();
        world.am_register_think_callbacks(&names)?;
        let (entity_speed, accel) = world
            .am_entity_rates(slot)
            .ok_or_else(|| "Q2 angular callback has no active move".to_string())?;
        let speed = angular_start_speed(world.am_rerelease(), entity_speed, accel);
        self.moves.insert(
            slot,
            AngularMoveRuntime {
                actor: CheckpointSavedActor {
                    slot: slot as i32,
                    generation,
                },
                slot,
                destination,
                speed,
                done: done.to_string(),
            },
        );
        world.am_set_angular_velocity(slot, [0.0, 0.0, 0.0]);
        if world.am_is_anchor(slot) {
            self.begin(world, slot)
        } else {
            let frame = world.am_frame_seconds();
            world.am_schedule(slot, frame, &self.begin_think_name());
            Ok(())
        }
    }

    /// `AngleMove_Begin`: ramp, then cruise to `AngleMove_Final`.
    pub fn begin(
        &mut self,
        world: &mut dyn AngularMotionWorld,
        slot: u32,
    ) -> Result<(), String> {
        let frame = world.am_frame_seconds();
        let (destination, mut speed) = {
            let state = self.state(slot)?;
            (state.destination, state.speed)
        };
        let (entity_speed, accel) = world
            .am_entity_rates(slot)
            .ok_or_else(|| "Q2 angular callback has no active move".to_string())?;
        if speed < entity_speed {
            speed = entity_speed.min(speed + accel);
            if let Some(runtime) = self.moves.get_mut(&slot) {
                runtime.speed = speed;
            }
        }
        let angles = world
            .am_angles(slot)
            .ok_or_else(|| "Q2 angular callback has no active move".to_string())?;
        let delta = [
            destination[0] - angles[0],
            destination[1] - angles[1],
            destination[2] - angles[2],
        ];
        let length = (delta[0] * delta[0] + delta[1] * delta[1] + delta[2] * delta[2]).sqrt();
        let time = length / speed;
        if time < frame {
            return self.final_step(world, slot);
        }
        let omega = angular_final_velocity(delta, time);
        world.am_set_angular_velocity(slot, omega);
        if speed >= entity_speed {
            let delay = (time / frame).floor() * frame;
            world.am_schedule(slot, delay, &self.final_think_name());
        } else {
            world.am_schedule(slot, frame, &self.begin_think_name());
        }
        Ok(())
    }

    /// `AngleMove_Final`: last leg to `AngleMove_Done`.
    pub fn final_step(
        &mut self,
        world: &mut dyn AngularMotionWorld,
        slot: u32,
    ) -> Result<(), String> {
        let frame = world.am_frame_seconds();
        let destination = self.state(slot)?.destination;
        let angles = world
            .am_angles(slot)
            .ok_or_else(|| "Q2 angular callback has no active move".to_string())?;
        let delta = [
            destination[0] - angles[0],
            destination[1] - angles[1],
            destination[2] - angles[2],
        ];
        if delta[0] == 0.0 && delta[1] == 0.0 && delta[2] == 0.0 {
            return self.done_step(world, slot);
        }
        world.am_set_angular_velocity(slot, angular_final_velocity(delta, frame));
        world.am_schedule(slot, frame, &self.done_think_name());
        Ok(())
    }

    /// `AngleMove_Done`: stop, forget the move, run the `done` callback.
    pub fn done_step(
        &mut self,
        world: &mut dyn AngularMotionWorld,
        slot: u32,
    ) -> Result<(), String> {
        let state = self.moves.remove(&slot).ok_or_else(|| {
            "Q2 angular callback has no active move".to_string()
        })?;
        world.am_set_angular_velocity(slot, [0.0, 0.0, 0.0]);
        world.am_run_done(slot, &state.done)
    }

    /// Capture live moves into the save shape (`Q2AngularMotion::capture`).
    pub fn capture(&self) -> Q2AngularMotionCheckpoint {
        let mut entries: Vec<AngularMotionCheckpoint> = self
            .moves
            .values()
            .map(|state| AngularMotionCheckpoint {
                actor: state.actor,
                destination: state.destination,
                speed: state.speed,
                done: state.done.clone(),
            })
            .collect();
        entries.sort_by_key(|entry| entry.actor.slot);
        entries
    }

    /// Restore save-shaped moves (`Q2AngularMotion::restore`); actor and
    /// `done` resolution is the caller's (Foundation) gate, matching the
    /// pure `restore_angular_motion` contract.
    pub fn restore(&mut self, checkpoint: &Q2AngularMotionCheckpoint) -> Result<(), String> {
        let mut moves = HashMap::new();
        for entry in checkpoint {
            moves.insert(
                entry.actor.slot.max(0) as u32,
                AngularMoveRuntime {
                    actor: entry.actor,
                    slot: entry.actor.slot.max(0) as u32,
                    destination: entry.destination,
                    speed: entry.speed,
                    done: entry.done.clone(),
                },
            );
        }
        self.moves = moves;
        Ok(())
    }

    /// Capture with end-function naming (`Q2AngularMotion::capture`):
    /// each live move's `done` is named through the think registry
    /// (`game.sourceCallbacks.think.name(state.done)`); a move whose
    /// end function has no name fails with
    /// `Q2 angular move checkpoint has no end function`.
    pub fn capture_named(
        &self,
        name_done: &impl Fn(&str) -> Option<String>,
    ) -> Result<Q2AngularMotionCheckpoint, String> {
        let mut entries = Vec::new();
        for state in self.moves.values() {
            let done = name_done(&state.done).ok_or_else(|| {
                "Q2 angular move checkpoint has no end function".to_string()
            })?;
            entries.push(AngularMotionCheckpoint {
                actor: state.actor,
                destination: state.destination,
                speed: state.speed,
                done,
            });
        }
        entries.sort_by_key(|entry| entry.actor.slot);
        Ok(entries)
    }

    /// Restore with actor + end-function resolution
    /// (`Q2AngularMotion::restore`): the live table is cleared
    /// first, then each saved move is re-bound; an entry whose
    /// actor or end function does not resolve fails with
    /// `Q2 angular move checkpoint has no actor or end function`,
    /// leaving earlier entries in place exactly like the TS loop.
    pub fn restore_resolved(
        &mut self,
        checkpoint: &Q2AngularMotionCheckpoint,
        resolve_actor: &impl Fn(&CheckpointSavedActor) -> bool,
        resolve_done: &impl Fn(&str) -> bool,
    ) -> Result<(), String> {
        self.moves.clear();
        for entry in checkpoint {
            if !resolve_actor(&entry.actor) || !resolve_done(&entry.done) {
                return Err(
                    "Q2 angular move checkpoint has no actor or end function".to_string(),
                );
            }
            self.moves.insert(
                entry.actor.slot.max(0) as u32,
                AngularMoveRuntime {
                    actor: entry.actor,
                    slot: entry.actor.slot.max(0) as u32,
                    destination: entry.destination,
                    speed: entry.speed,
                    done: entry.done.clone(),
                },
            );
        }
        Ok(())
    }

    fn state(&self, slot: u32) -> Result<&AngularMoveRuntime, String> {
        self.moves
            .get(&slot)
            .ok_or_else(|| "Q2 angular callback has no active move".to_string())
    }
}

