// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 foundation infantry/soldier kernels. Pure core of
//! `src/content/q2/foundation/monsters/infantry.ts` and `soldier.ts`.
//! AI wiring, trace, and weapons stay host-bound.

/// Infantry death-aim yaw offsets (12 entries, used as `flash - 27`).
pub const DEATH_AIM: &[(f64, f64)] = &[
    (0.0, 5.0),
    (10.0, 15.0),
    (20.0, 25.0),
    (25.0, 35.0),
    (30.0, 40.0),
    (30.0, 45.0),
    (25.0, 50.0),
    (20.0, 40.0),
    (15.0, 35.0),
    (40.0, 35.0),
    (70.0, 35.0),
    (90.0, 35.0),
];
/// Infantry death flash base (27).
pub const DEATH_FLASH_BASE: i32 = 27;
/// Infantry machinegun fireBullet args (3/4/300/500/0).
pub const MG_DAMAGE: f64 = 3.0;
pub const MG_SPREAD: f64 = 4.0;
pub const MG_SPEED: f64 = 300.0;
pub const MG_RANGE: f64 = 500.0;
/// Infantry blind trace mask (0x46004003).
pub const BLIND_MASK: i32 = 0x46004003;
/// Infantry lead time (0.2s); classic reverse lead (-0.2s).
pub const LEAD_TIME: f64 = 0.2;
/// Infantry trace floor gate (0.9).
pub const TRACE_FLOOR: f64 = 0.9;
/// Infantry pain: dodge 0.33, window 3s, MOD 41 chainfist exception.
pub const PAIN_DODGE: f64 = 0.33;
pub const PAIN_WINDOW: f64 = 3.0;
pub const CHAINFIST_MOD: i32 = 41;

/// Soldier blind chance tiers: <1 sure, <7.5 0.4, else 0.1.
pub fn soldier_blind(delay: f64) -> f64 {
    if delay < 1.0 {
        1.0
    } else if delay < 7.5 {
        0.4
    } else {
        0.1
    }
}
/// Soldier blind delay step: 4.1 + 3r.
pub fn soldier_blind_step(random: f64) -> f64 {
    4.1 + 3.0 * random
}
/// Soldier blind cooldown: 1.5 + random.
pub fn soldier_blind_cooldown(random: f64) -> f64 {
    1.5 + random
}
/// Soldier long-range attack6: 0.25 chance beyond 220 units.
pub const SOLDIER_LONG_RANGE: f64 = 220.0;
pub const SOLDIER_LONG_CHANCE: f64 = 0.25;
/// Soldier sight attack6: beyond 440 at 0.75 chance.
pub const SOLDIER_SIGHT_RANGE: f64 = 440.0;
pub const SOLDIER_SIGHT_CHANCE: f64 = 0.75;
/// Soldier shotgun close range (286, forces attack2 path).
pub const SOLDIER_SHOTGUN_RANGE: f64 = 286.0;

// ---------------------------------------------------------------------------
// Soldier handler factory (`monsters/index.ts` `builtIn` soldier family +
// `soldier.ts`). Pure callback descriptors; host execute stays host-bound.
// Delegates to `q2_live_callbacks` / `q2_monster_ai` / `q2_soldier_variants`.
// ---------------------------------------------------------------------------

/// Soldier stand moves.
pub const SOLDIER_STAND1_MOVE: &str = "soldier_move_stand1";
pub const SOLDIER_STAND2_MOVE: &str = "soldier_move_stand2";
pub const SOLDIER_STAND3_MOVE: &str = "soldier_move_stand3";
pub const SOLDIER_BLIND_MOVE: &str = "soldier_move_blind";
/// Soldier walk/run moves.
pub const SOLDIER_WALK1_MOVE: &str = "soldier_move_walk1";
pub const SOLDIER_WALK2_MOVE: &str = "soldier_move_walk2";
pub const SOLDIER_RUN_MOVE: &str = "soldier_move_run";
pub const SOLDIER_START_RUN_MOVE: &str = "soldier_move_start_run";
/// Soldier attack moves.
pub const SOLDIER_ATTACK1_MOVE: &str = "soldier_move_attack1";
pub const SOLDIER_ATTACK2_MOVE: &str = "soldier_move_attack2";
pub const SOLDIER_ATTACK3_MOVE: &str = "soldier_move_attack3";
pub const SOLDIER_ATTACK4_MOVE: &str = "soldier_move_attack4";
pub const SOLDIER_ATTACK5_MOVE: &str = "soldier_move_attack5";
pub const SOLDIER_ATTACK6_MOVE: &str = "soldier_move_attack6";
/// Soldier misc moves.
pub const SOLDIER_DUCK_MOVE: &str = "soldier_move_duck";
pub const SOLDIER_TRIP_MOVE: &str = "soldier_move_trip";
/// Soldier pain moves.
pub const SOLDIER_PAIN_MOVES: [&str; 4] = [
    "soldier_move_pain1",
    "soldier_move_pain2",
    "soldier_move_pain3",
    "soldier_move_pain4",
];
/// Soldier death moves (random table order).
pub const SOLDIER_DEATH_MOVES: [&str; 5] = [
    "soldier_move_death1",
    "soldier_move_death2",
    "soldier_move_death4",
    "soldier_move_death5",
    "soldier_move_death6",
];
/// Soldier sight/search sounds.
pub const SOLDIER_SIGHT_SOUND: &str = "soldier/solsght1.wav";
pub const SOLDIER_SEARCH_SOUND: &str = "soldier/solsrch1.wav";
/// Soldier flash tables (`blasterFlash`, `shotgunFlash`,
/// `machinegunFlash` in `soldier.ts`; 9th entry is the muzzle id).
pub const SOLDIER_BLASTER_FLASH: [i32; 9] = [39, 40, 83, 86, 89, 92, 95, 98, 251];
pub const SOLDIER_SHOTGUN_FLASH: [i32; 9] = [41, 42, 84, 87, 90, 93, 96, 99, 252];
pub const SOLDIER_MACHINEGUN_FLASH: [i32; 9] = [43, 44, 85, 88, 91, 94, 97, 100, 253];
/// Soldier refire frames (classic + rerelease share these).
pub const SOLDIER_ATTAK102: i32 = 1;
pub const SOLDIER_ATTAK103: i32 = 2;
pub const SOLDIER_ATTAK106: i32 = 5;
pub const SOLDIER_ATTAK110: i32 = 9;
pub const SOLDIER_ATTAK204: i32 = 15;
pub const SOLDIER_ATTAK205: i32 = 16;
pub const SOLDIER_ATTAK210: i32 = 21;
pub const SOLDIER_ATTAK216: i32 = 27;
pub const SOLDIER_ATTAK303: i32 = 32;
pub const SOLDIER_RUNS03: i32 = 111;
pub const SOLDIER_RUNS09: i32 = 117;
pub const SOLDIER_RUNT08: i32 = 134;
pub const SOLDIER_WALK101: i32 = 215;
pub const SOLDIER_STAND322: i32 = 197;
pub const SOLDIER_DEATH126: i32 = 297;
pub const SOLDIER_DEATH413: i32 = 400;
/// Soldier fire weapon args.
pub const SOLDIER_BLASTER: (f64, f64, f64) = (5.0, 600.0, 8.0);
pub const SOLDIER_SHOTGUN_DAMAGE: f64 = 2.0;
pub const SOLDIER_SHOTGUN_PELLETS: i32 = 1;
pub const SOLDIER_MACHINEGUN: (f64, f64, f64, f64, i32) = (2.0, 4.0, 300.0, 500.0, 0);
/// Soldier death gates.
pub const SOLDIER_AIR_KILL_BAND: f64 = 4.0;
pub const SOLDIER_AIR_VELOCITY_GATE: f64 = 65.0;
pub const SOLDIER_DEATH_SPEED_GATE: f64 = 150.0;

/// `soldierCallbacks` table (`soldier.ts`). The shared
/// `soldier_display` helpers keep the source names; infantry-shared
/// `monster_check_prone` / `soldier_dead` use the host registry.
pub const SOLDIER_CALLBACKS: &[(&str, &str)] = &[
    ("soldier_stand", "soldier_stand"),
    ("soldier_run", "soldier_run"),
    ("soldier_idle", "soldier_idle"),
    ("soldier_cock", "soldier_cock"),
    ("soldier_walk1_random", "soldier_walk1_random"),
    ("soldier_fire1", "soldier_fire1"),
    ("soldier_fire2", "soldier_fire2"),
    ("soldier_fire3", "soldier_fire3"),
    ("soldier_fire4", "soldier_fire4"),
    ("soldier_fire5", "soldier_fire5"),
    ("soldier_fire6", "soldier_fire6"),
    ("soldier_fire7", "soldier_fire7"),
    ("soldier_fire8", "soldier_fire8"),
    ("soldier_attack1_refire1", "soldier_attack1_refire1"),
    ("soldier_attack1_refire2", "soldier_attack1_refire2"),
    ("soldier_attack1_shotgun_check", "soldier_attack1_shotgun_check"),
    ("soldier_attack2_refire1", "soldier_attack2_refire1"),
    ("soldier_attack2_refire2", "soldier_attack2_refire2"),
    ("soldier_attack2_shotgun_check", "soldier_attack2_shotgun_check"),
    ("soldier_attack3_refire", "soldier_attack3_refire"),
    ("soldier_attack6_refire", "soldier_attack6_refire"),
    ("soldier_attack6_refire1", "soldier_attack6_refire1"),
    ("soldier_attack6_refire2", "soldier_attack6_refire2"),
    ("soldier_attack6_shotgun_check", "soldier_attack6_shotgun_check"),
    ("soldier_duck_down", "soldier_duck_down"),
    ("soldier_duck_hold", "soldier_duck_hold"),
    ("soldier_duck_up", "soldier_duck_up"),
    ("soldier_start_charge", "soldier_start_charge"),
    ("soldier_blind", "soldier_blind"),
    ("soldier_blind_check", "soldier_blind_check"),
    ("soldier_stand_up", "soldier_stand_up"),
    ("monster_check_prone", "monster_check_prone"),
    ("soldier_dead", "soldier_dead"),
    ("soldier_death_shrink", "soldier_death_shrink"),
    ("soldierh_hyper_laser_sound_start", "soldierh_hyper_laser_sound_start"),
    ("soldierh_hyper_laser_sound_end", "soldierh_hyper_laser_sound_end"),
    ("soldierh_hyperripper1", "soldierh_hyperripper1"),
    ("soldierh_hyperripper2", "soldierh_hyperripper2"),
    ("soldierh_hyperripper3", "soldierh_hyperripper3"),
    ("soldierh_hyperripper5", "soldierh_hyperripper5"),
    ("soldierh_hyperripper8", "soldierh_hyperripper8"),
    ("soldierh_hyper_refire1", "soldierh_hyper_refire1"),
    ("soldierh_hyper_refire2", "soldierh_hyper_refire2"),
];

/// Soldier definition handler descriptors (`builtIn` soldier entry).
#[derive(Clone, Debug, PartialEq)]
pub struct SoldierHandler {
    pub classname: &'static str,
    pub kind: &'static str,
    pub weapon: &'static str,
    pub skin: i32,
    pub count: i32,
    pub health: f64,
    pub stand: &'static str,
    pub walk: &'static str,
    pub run: &'static str,
    pub attack: &'static str,
    pub sight: &'static str,
    pub search: &'static str,
    pub pain: &'static str,
    pub die: &'static str,
    pub duck: &'static str,
    pub sidestep: &'static str,
    pub blind_fire: bool,
    pub callbacks: &'static [(&'static str, &'static str)],
}

/// `builtIn` soldier definition for one variant classname.
/// Returns `None` for unknown classnames (host registers nothing).
pub fn create_soldier_handler(classname: &str) -> Option<SoldierHandler> {
    let variant = crate::q2_soldier_variants::soldier_variant(classname)?;
    Some(SoldierHandler {
        classname: variant.classname,
        kind: "soldier",
        weapon: variant.weapon,
        skin: variant.skin,
        count: variant.count,
        health: variant.health,
        stand: "soldier_stand",
        walk: "soldier_walk",
        run: "soldier_run",
        attack: "soldier_attack",
        sight: "soldier_sight",
        search: "soldier_search",
        pain: "soldier_pain",
        die: "soldier_die",
        duck: "soldier_duck",
        sidestep: "soldier_sidestep",
        blind_fire: variant.weapon != "machinegun",
        callbacks: SOLDIER_CALLBACKS,
    })
}

/// `soldierStand` move.
pub fn soldier_stand_move(
    rerelease: bool,
    current_move: &str,
    rand: f64,
    spawnflags: i32,
) -> &'static str {
    crate::q2_live_callbacks::soldier_stand_move(rerelease, current_move, rand, spawnflags)
}

/// `soldierWalk` move.
pub fn soldier_walk_move(rand: f64) -> &'static str {
    if rand < 0.5 {
        SOLDIER_WALK1_MOVE
    } else {
        SOLDIER_WALK2_MOVE
    }
}

/// `soldierRun` move: standing ground stays, else walk/start-run go to run.
pub fn soldier_run_move(rerelease: bool, stand_ground: bool, current_move: &str) -> &'static str {
    if stand_ground {
        return SOLDIER_STAND1_MOVE;
    }
    match current_move {
        "soldier_move_walk1" | "soldier_move_walk2" | "soldier_move_start_run" => SOLDIER_RUN_MOVE,
        "soldier_move_run" if rerelease => SOLDIER_RUN_MOVE,
        _ => SOLDIER_START_RUN_MOVE,
    }
}

/// `soldierAttack` classic move.
pub fn soldier_attack_move_classic(weapon: &str, rand: f64) -> &'static str {
    if weapon == "machinegun" {
        SOLDIER_ATTACK4_MOVE
    } else if rand < 0.5 {
        SOLDIER_ATTACK1_MOVE
    } else {
        SOLDIER_ATTACK2_MOVE
    }
}

/// One `soldierAttack` tick plan (rerelease).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SoldierAttackPlan {
    pub move_name: Option<&'static str>,
    pub manual_steering: bool,
    /// Offset added to `attackFinished` when the blind branch fires.
    pub attack_finished_offset: Option<f64>,
    /// `blindFireDelay` step after a blind tick.
    pub blind_step: Option<f64>,
}

/// `soldierAttack` rerelease plan: blind branch, long-range attack6, then
/// per-weapon clear-shot attack1/2/4.
pub fn soldier_attack_plan(
    attack_state_blind: bool,
    blind_delay: f64,
    blind_target_zero: bool,
    stand_ground: bool,
    weapon: &str,
    distance: f64,
    clear_shot1: bool,
    clear_shot2: bool,
    rand: f64,
    rand_step: f64,
    rand_cooldown: f64,
) -> SoldierAttackPlan {
    if attack_state_blind {
        // `blindFireDelay` considers the pre-step value, then steps.
        let chance = soldier_blind(blind_delay);
        let step = soldier_blind_step(rand_step);
        if blind_target_zero || rand > chance {
            return SoldierAttackPlan {
                move_name: None,
                manual_steering: false,
                attack_finished_offset: None,
                blind_step: Some(step),
            };
        }
        return SoldierAttackPlan {
            move_name: Some(SOLDIER_ATTACK1_MOVE),
            manual_steering: true,
            attack_finished_offset: Some(soldier_blind_cooldown(rand_cooldown)),
            blind_step: Some(step),
        };
    }
    if !stand_ground && rand < SOLDIER_LONG_CHANCE && weapon != "machinegun" && distance >= SOLDIER_LONG_RANGE {
        return SoldierAttackPlan {
            move_name: Some(SOLDIER_ATTACK6_MOVE),
            manual_steering: false,
            attack_finished_offset: None,
            blind_step: None,
        };
    }
    if weapon != "machinegun" {
        let first = !(weapon == "shotgun" && distance <= SOLDIER_SHOTGUN_RANGE) && clear_shot1;
        let second = clear_shot2;
        if first && (!second || rand < 0.5) {
            return SoldierAttackPlan {
                move_name: Some(SOLDIER_ATTACK1_MOVE),
                manual_steering: false,
                attack_finished_offset: None,
                blind_step: None,
            };
        }
        if second {
            return SoldierAttackPlan {
                move_name: Some(SOLDIER_ATTACK2_MOVE),
                manual_steering: false,
                attack_finished_offset: None,
                blind_step: None,
            };
        }
        SoldierAttackPlan {
            move_name: None,
            manual_steering: false,
            attack_finished_offset: None,
            blind_step: None,
        }
    } else if clear_shot1 {
        SoldierAttackPlan {
            move_name: Some(SOLDIER_ATTACK4_MOVE),
            manual_steering: false,
            attack_finished_offset: None,
            blind_step: None,
        }
    } else {
        SoldierAttackPlan {
            move_name: None,
            manual_steering: false,
            attack_finished_offset: None,
            blind_step: None,
        }
    }
}

/// `soldierSight` sound.
pub fn soldier_sight_sound(rand: f64) -> &'static str {
    crate::q2_live_callbacks::soldier_sight_sound(rand)
}

/// `soldierSearch` sound: the search variant of `soldierSight`.
pub fn soldier_search_sound(rand: f64) -> &'static str {
    soldier_sight_sound(rand)
}

/// `soldierSight` follow-up attack move. `visible` gates the rerelease path.
pub fn soldier_sight_attack_move(
    rerelease: bool,
    skill: i32,
    distance: f64,
    rand: f64,
    visible: bool,
    weapon: &str,
    clear_shot: bool,
) -> Option<&'static str> {
    if !rerelease {
        if skill > 0 && distance >= 500.0 && rand > 0.5 {
            return Some(SOLDIER_ATTACK6_MOVE);
        }
        return None;
    }
    if visible && distance >= SOLDIER_SIGHT_RANGE && rand > SOLDIER_SIGHT_CHANCE {
        if weapon != "machinegun" {
            return Some(SOLDIER_ATTACK6_MOVE);
        }
        if clear_shot {
            return Some(SOLDIER_ATTACK4_MOVE);
        }
    }
    None
}

/// `soldierPain` move.
pub fn soldier_pain_move(rand: f64) -> &'static str {
    crate::q2_live_callbacks::soldier_pain_move(rand)
}

/// `soldierDie` plan: air kill, rerelease trip/attack5 shrink, else random.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SoldierDiePlan {
    pub move_name: &'static str,
    pub shrink: bool,
    pub next_frame: Option<i32>,
}

pub fn soldier_die_plan(
    rerelease: bool,
    current_move: &str,
    origin_z: f64,
    view_height: f64,
    reaction_z: f64,
    velocity_z: f64,
    velocity_len: f64,
    rand: f64,
) -> SoldierDiePlan {
    if (origin_z + view_height - reaction_z).abs() <= SOLDIER_AIR_KILL_BAND
        && (!rerelease || velocity_z < SOLDIER_AIR_VELOCITY_GATE)
    {
        return SoldierDiePlan {
            move_name: "soldier_move_death3",
            shrink: false,
            next_frame: None,
        };
    }
    if rerelease && (current_move == SOLDIER_TRIP_MOVE || current_move == SOLDIER_ATTACK5_MOVE) {
        return SoldierDiePlan {
            move_name: "soldier_move_death4",
            shrink: true,
            next_frame: Some(SOLDIER_DEATH413),
        };
    }
    let n = (rand * if rerelease && velocity_z <= SOLDIER_AIR_VELOCITY_GATE && velocity_len <= SOLDIER_DEATH_SPEED_GATE {
        4.0
    } else {
        5.0
    })
    .floor() as usize;
    SoldierDiePlan {
        move_name: SOLDIER_DEATH_MOVES[n.min(4)],
        shrink: false,
        next_frame: None,
    }
}

/// `refire` gate (delegates to the live kernel).
pub fn soldier_refire(
    classic: bool,
    skill: i32,
    rand: f64,
    force: bool,
    visible: bool,
    melee: bool,
) -> bool {
    crate::q2_live_callbacks::soldier_refire(classic, skill, rand, force, visible, melee)
}

/// `soldierDuck` move.
pub fn soldier_duck_move(current_move: &str, needs_cock: bool, rand: f64) -> &'static str {
    crate::q2_monster_ai::soldier_duck_move(current_move, needs_cock, rand)
}

/// `soldierSidestep` gate.
pub fn soldier_sidestep_allowed(move_name: &str) -> bool {
    crate::q2_monster_ai::soldier_sidestep_gate(move_name)
}

/// `soldierSidestep` move (non-machinegun attack6, machinegun start-run).
pub fn soldier_sidestep_move(weapon: &str, current_move: &str) -> Option<&'static str> {
    if !soldier_sidestep_allowed(current_move) {
        return None;
    }
    if weapon != "machinegun" {
        if current_move != SOLDIER_ATTACK6_MOVE {
            Some(SOLDIER_ATTACK6_MOVE)
        } else {
            None
        }
    } else if current_move != SOLDIER_START_RUN_MOVE && current_move != SOLDIER_RUN_MOVE {
        Some(SOLDIER_START_RUN_MOVE)
    } else {
        None
    }
}

/// Flash id for one weapon table slot.
pub fn soldier_flash(weapon: &str, index: usize) -> i32 {
    let table = match weapon {
        "blaster" => &SOLDIER_BLASTER_FLASH,
        "shotgun" => &SOLDIER_SHOTGUN_FLASH,
        _ => &SOLDIER_MACHINEGUN_FLASH,
    };
    table[index.min(8)]
}

/// `soldier_fire6` needs-cock death frame (rerelease).
pub const SOLDIER_FIRE6_DEATH_FRAME: i32 = SOLDIER_DEATH126;
/// `soldier_walk1_random` target frame.
pub const SOLDIER_WALK1_FRAME: i32 = SOLDIER_WALK101;
/// `soldier_stand_up` frame.
pub const SOLDIER_STAND_UP_FRAME: i32 = SOLDIER_RUNT08;

/// `soldierh_hyperripper` skin gate (`skin >= 6`).
pub fn soldier_hyper_available(skin: i32, weapon: &str) -> bool {
    skin >= 6 && weapon != "machinegun"
}

#[cfg(test)]
mod infantry_tests {
    use super::*;

    #[test]
    fn infantry() {
        assert_eq!(DEATH_AIM.len(), 12);
        assert_eq!(DEATH_AIM[0], (0.0, 5.0));
        assert_eq!(DEATH_AIM[11], (90.0, 35.0));
        assert_eq!(DEATH_FLASH_BASE, 27);
        assert_eq!(MG_DAMAGE, 3.0);
        assert_eq!(MG_SPREAD, 4.0);
        assert_eq!(MG_SPEED, 300.0);
        assert_eq!(MG_RANGE, 500.0);
        assert_eq!(BLIND_MASK, 0x46004003);
        assert_eq!(LEAD_TIME, 0.2);
        assert_eq!(TRACE_FLOOR, 0.9);
        assert_eq!(PAIN_DODGE, 0.33);
        assert_eq!(PAIN_WINDOW, 3.0);
        assert_eq!(CHAINFIST_MOD, 41);
    }

    #[test]
    fn soldier() {
        assert_eq!(soldier_blind(0.5), 1.0);
        assert_eq!(soldier_blind(5.0), 0.4);
        assert_eq!(soldier_blind(10.0), 0.1);
        assert_eq!(soldier_blind_step(0.5), 5.6);
        assert_eq!(soldier_blind_cooldown(0.5), 2.0);
        assert_eq!(SOLDIER_LONG_RANGE, 220.0);
        assert_eq!(SOLDIER_LONG_CHANCE, 0.25);
        assert_eq!(SOLDIER_SIGHT_RANGE, 440.0);
        assert_eq!(SOLDIER_SIGHT_CHANCE, 0.75);
        assert_eq!(SOLDIER_SHOTGUN_RANGE, 286.0);
    }
}
