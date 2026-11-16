// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 infantry kernels. Pure core of
//! `src/content/q2/foundation/monsters/infantry.ts`.

fn f(value: f64) -> f64 {
    f32::from_le_bytes((value as f32).to_le_bytes()) as f64
}

/// Jump: high 150/400 else 100/300.
pub fn jump_forward(high: bool) -> f64 {
    if high {
        150.0
    } else {
        100.0
    }
}
/// Jump up.
pub fn jump_up(high: bool) -> f64 {
    if high {
        400.0
    } else {
        300.0
    }
}
/// Sidestep fire wait: 0.3 + rand*0.3.
pub fn sidestep_wait(rand: f64) -> f64 {
    f(0.3 + rand * 0.3)
}
/// Hold window for attack frame ranges.
pub fn in_attack_window(frame: i32) -> bool {
    (101..=115).contains(&frame) || (301..=315).contains(&frame) || (401..=424).contains(&frame)
}
/// Attack straddle frame.
pub const ATTAK416: i32 = 416;
pub const ATTAK420: i32 = 420;
/// Duck frames: attak103, attak315.
pub const DUCK_FRAMES: [i32; 2] = [103, 315];

// ---------------------------------------------------------------------------
// Handler factory (`monsters/index.ts` `builtIn` infantry + `infantry.ts`).
// Pure callback descriptors; host execute (setMove, sounds, traces,
// gibs, dodge) stays host-bound. Kernels delegate to
// `q2_live_callbacks` / `q2_monster_ai` where those modules own them.
// ---------------------------------------------------------------------------

/// Infantry stand move (`infantryStand`).
pub const INFANTRY_STAND_MOVE: &str = "infantry_move_stand";
/// Infantry walk move (`infantryWalk`).
pub const INFANTRY_WALK_MOVE: &str = "infantry_move_walk";
/// Infantry run move (`infantryRun` when not standing ground).
pub const INFANTRY_RUN_MOVE: &str = "infantry_move_run";
/// Infantry idle/fidget move (`idle` rerelease helper).
pub const INFANTRY_IDLE_MOVE: &str = "infantry_move_fidget";
/// Infantry idle sound (`idle`).
pub const INFANTRY_IDLE_SOUND: &str = "infantry/infidle1.wav";
/// Infantry sight sound (`infantrySight`).
pub const INFANTRY_SIGHT_SOUND: &str = "infantry/infsght1.wav";
/// Infantry search sound (`infantrySight` search variant).
pub const INFANTRY_SEARCH_SOUND: &str = "infantry/infsrch1.wav";
/// Infantry attack moves.
pub const INFANTRY_ATTACK1_MOVE: &str = "infantry_move_attack1";
pub const INFANTRY_ATTACK2_MOVE: &str = "infantry_move_attack2";
pub const INFANTRY_ATTACK3_MOVE: &str = "infantry_move_attack3";
pub const INFANTRY_ATTACK4_MOVE: &str = "infantry_move_attack4";
pub const INFANTRY_ATTACK5_MOVE: &str = "infantry_move_attack5";
/// Infantry pain moves.
pub const INFANTRY_PAIN1_MOVE: &str = "infantry_move_pain1";
pub const INFANTRY_PAIN2_MOVE: &str = "infantry_move_pain2";
/// Infantry pain sounds.
pub const INFANTRY_PAIN1_SOUND: &str = "infantry/infpain1.wav";
pub const INFANTRY_PAIN2_SOUND: &str = "infantry/infpain2.wav";
/// Infantry death moves.
pub const INFANTRY_DEATH_MOVES: [&str; 3] =
    ["infantry_move_death1", "infantry_move_death2", "infantry_move_death3"];
/// Infantry duck move.
pub const INFANTRY_DUCK_MOVE: &str = "infantry_move_duck";
/// Infantry jump moves.
pub const INFANTRY_JUMP_MOVE: &str = "infantry_move_jump";
pub const INFANTRY_JUMP2_MOVE: &str = "infantry_move_jump2";
/// Rerelease infantry attack frames (`rerelease_infantryFrames`).
pub const INFANTRY_RERELEASE_ATTAK101: i32 = 184;
pub const INFANTRY_RERELEASE_ATTAK103: i32 = 186;
pub const INFANTRY_RERELEASE_ATTAK111: i32 = 194;
pub const INFANTRY_RERELEASE_ATTAK114: i32 = 197;
pub const INFANTRY_RERELEASE_ATTAK115: i32 = 198;
pub const INFANTRY_RERELEASE_ATTAK301: i32 = 217;
pub const INFANTRY_RERELEASE_ATTAK311: i32 = 227;
pub const INFANTRY_RERELEASE_ATTAK315: i32 = 231;
pub const INFANTRY_RERELEASE_RUN201: i32 = 232;
pub const INFANTRY_RERELEASE_RUN208: i32 = 239;
pub const INFANTRY_RERELEASE_ATTAK401: i32 = 240;
pub const INFANTRY_RERELEASE_ATTAK405: i32 = 244;
pub const INFANTRY_RERELEASE_ATTAK416: i32 = 255;
pub const INFANTRY_RERELEASE_ATTAK420: i32 = 259;
pub const INFANTRY_RERELEASE_ATTAK424: i32 = 263;
pub const INFANTRY_RERELEASE_DEATH211: i32 = 155;
/// Classic infantry attack frame (`classic_infantryFrames.attak111`).
pub const INFANTRY_CLASSIC_ATTAK111: i32 = 194;
/// Infantry melee/set-firetime thresholds.
pub const INFANTRY_ATTACK_MELEE_RANGE: f64 = 20.0;
pub const INFANTRY_ATTACK_CLASSIC_RANGE: f64 = 80.0;
pub const INFANTRY_SET_FIRETIME_RANGE: f64 = 330.0;

/// `infantryCallbacks` table (`infantry.ts`): callback name -> handler name.
/// Identity mapping; host dispatches by source name.
pub const INFANTRY_CALLBACKS: &[(&str, &str)] = &[
    ("infantry_stand", "infantry_stand"),
    ("infantry_run", "infantry_run"),
    ("InfantryMachineGun", "InfantryMachineGun"),
    ("infantry_fire", "infantry_fire"),
    ("infantry_dead", "infantry_dead"),
    ("infantry_cock_gun", "infantry_cock_gun"),
    ("infantry_set_firetime", "infantry_set_firetime"),
    ("infantry_swing", "infantry_swing"),
    ("infantry_smack", "infantry_smack"),
    ("infantry_duck_down", "infantry_duck_down"),
    ("infantry_duck_hold", "infantry_duck_hold"),
    ("infantry_duck_up", "infantry_duck_up"),
    ("infantry_shrink", "infantry_shrink"),
    ("infantry_attack4_refire", "infantry_attack4_refire"),
    ("infantry_jump_now", "infantry_jump_now"),
    ("infantry_jump2_now", "infantry_jump2_now"),
    ("infantry_jump_wait_land", "infantry_jump_wait_land"),
];

/// Infantry definition handler descriptors (`builtIn` infantry entry).
/// Stand/walk/run/attack/pain/die/sight/search handlers as move/sound names;
/// host binds closures over plan helpers below.
#[derive(Clone, Debug, PartialEq)]
pub struct InfantryHandler {
    pub classname: &'static str,
    pub kind: &'static str,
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
    pub idle: &'static str,
    pub callbacks: &'static [(&'static str, &'static str)],
}

/// `builtIn` infantry definition (`index.ts`): stand/walk/run/attack/sight/
/// pain/die/duck/sidestep/idle + `infantryCallbacks` registry.
pub fn create_infantry_handler() -> InfantryHandler {
    InfantryHandler {
        classname: "monster_infantry",
        kind: "infantry",
        stand: "infantry_stand",
        walk: "infantry_walk",
        run: "infantry_run",
        attack: "infantry_attack",
        sight: "infantry_sight",
        search: "infantry_search",
        pain: "infantry_pain",
        die: "infantry_die",
        duck: "infantry_duck",
        sidestep: "infantry_sidestep",
        idle: "infantry_idle",
        callbacks: INFANTRY_CALLBACKS,
    }
}

/// One `infantryAttack` tick plan (`infantry.ts`). `move_name`/`next_frame`
/// are `None` when the closure leaves the move untouched.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InfantryAttackPlan {
    pub move_name: Option<&'static str>,
    pub next_frame: Option<i32>,
    pub finish_dodge: bool,
}

/// `infantryStand` move.
pub fn infantry_stand_move() -> &'static str {
    INFANTRY_STAND_MOVE
}

/// `infantryWalk` move.
pub fn infantry_walk_move() -> &'static str {
    INFANTRY_WALK_MOVE
}

/// `infantryRun` move: standing ground stays, else run.
pub fn infantry_run_move(stand_ground: bool) -> &'static str {
    if stand_ground {
        INFANTRY_STAND_MOVE
    } else {
        INFANTRY_RUN_MOVE
    }
}

/// `infantryAttack` classic move (distance gate 80).
pub fn infantry_attack_move_classic(distance: f64) -> &'static str {
    crate::q2_live_callbacks::infantry_attack_move(distance, 0.0)
}

/// `infantryAttack` plan: classic always picks by distance; rerelease
/// finishes dodge, melee within 20 once melee time has passed, else a
/// clear shot picks attack1 (cocked) or attack5/attack3 (0.1 gate).
pub fn infantry_attack_plan(
    rerelease: bool,
    distance: f64,
    melee_time: f64,
    now: f64,
    cocked: bool,
    clear_shot: bool,
    rand: f64,
) -> InfantryAttackPlan {
    if !rerelease {
        return InfantryAttackPlan {
            move_name: Some(infantry_attack_move_classic(distance)),
            next_frame: None,
            finish_dodge: false,
        };
    }
    if distance <= INFANTRY_ATTACK_MELEE_RANGE && melee_time <= now {
        return InfantryAttackPlan {
            move_name: Some(INFANTRY_ATTACK2_MOVE),
            next_frame: None,
            finish_dodge: true,
        };
    }
    if !clear_shot {
        return InfantryAttackPlan {
            move_name: None,
            next_frame: None,
            finish_dodge: true,
        };
    }
    if cocked {
        InfantryAttackPlan {
            move_name: Some(INFANTRY_ATTACK1_MOVE),
            next_frame: None,
            finish_dodge: true,
        }
    } else if rand <= 0.1 {
        InfantryAttackPlan {
            move_name: Some(INFANTRY_ATTACK5_MOVE),
            next_frame: None,
            finish_dodge: true,
        }
    } else {
        InfantryAttackPlan {
            move_name: Some(INFANTRY_ATTACK3_MOVE),
            next_frame: Some(INFANTRY_RERELEASE_ATTAK405),
            finish_dodge: true,
        }
    }
}

/// `infantryPain` move (`floor(rand*2)`).
pub fn infantry_pain_move(rand: f64) -> &'static str {
    crate::q2_live_callbacks::infantry_pain_move(rand)
}

/// `infantryPain` sound for the same draw.
pub fn infantry_pain_sound(rand: f64) -> &'static str {
    if infantry_pain_move(rand) == INFANTRY_PAIN1_MOVE {
        INFANTRY_PAIN1_SOUND
    } else {
        INFANTRY_PAIN2_SOUND
    }
}

/// One `infantryPain` tick plan. Host stamps skin/painTime, plays sound,
/// dodges, and sets the move.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InfantryPainPlan {
    pub move_name: Option<&'static str>,
    pub sound: Option<&'static str>,
    pub dodge: bool,
    pub update_pain_time: bool,
    pub skin: Option<i32>,
    pub finish_dodge: bool,
}

/// `infantryPain` full decision over (health, max_health, jumping,
/// steelman gates). `now`/`pain_time` are host clocks; `cause_is_chainfist`
/// is `cause.kind == "q2" && means == 41`.
pub fn infantry_pain_plan(
    rerelease: bool,
    health: f64,
    max_health: f64,
    jumping: bool,
    now: f64,
    pain_time: f64,
    skill: i32,
    ducked: bool,
    combat_point: bool,
    cause_is_chainfist: bool,
    has_attacker: bool,
    rand: f64,
) -> InfantryPainPlan {
    let skin = if health < max_health / 2.0 {
        Some(1)
    } else if rerelease {
        Some(0)
    } else {
        None
    };
    if rerelease && jumping {
        return InfantryPainPlan {
            move_name: None,
            sound: None,
            dodge: false,
            update_pain_time: false,
            skin,
            finish_dodge: false,
        };
    }
    let do_dodge = rand < 0.33 && has_attacker;
    if now < pain_time {
        return InfantryPainPlan {
            move_name: None,
            sound: None,
            dodge: if rerelease { do_dodge } else { false },
            update_pain_time: false,
            skin,
            finish_dodge: rerelease,
        };
    }
    if !rerelease && skill == 3 {
        return InfantryPainPlan {
            move_name: None,
            sound: None,
            dodge: false,
            update_pain_time: true,
            skin,
            finish_dodge: false,
        };
    }
    let move_name = infantry_pain_move(rand);
    let sound = infantry_pain_sound(rand);
    if rerelease && (ducked || combat_point || (skill == 3 && !cause_is_chainfist)) {
        return InfantryPainPlan {
            move_name: None,
            sound: Some(sound),
            dodge: do_dodge || true,
            update_pain_time: true,
            skin,
            finish_dodge: true,
        };
    }
    InfantryPainPlan {
        move_name: Some(move_name),
        sound: Some(sound),
        dodge: false,
        update_pain_time: true,
        skin,
        finish_dodge: rerelease,
    }
}

/// `infantryDie` move (`floor(rand*3)`).
pub fn infantry_die_move(rand: f64) -> &'static str {
    crate::q2_live_callbacks::infantry_die_move(rand)
}

/// `infantryDie` gib health by edition (classic -40, rerelease -65).
pub fn infantry_gib_health(rerelease: bool) -> f64 {
    crate::q2_soldier_variants::infantry_gib(rerelease)
}

/// `infantrySight` sound: classic always sight; rerelease 0.5 sight/search.
pub fn infantry_sight_sound(rerelease: bool, rand: f64) -> &'static str {
    crate::q2_live_callbacks::infantry_sight_sound(rerelease, rand)
}

/// `infantrySearch` sound: the search variant of `infantrySight`.
pub fn infantry_search_sound(rerelease: bool, rand: f64) -> &'static str {
    infantry_sight_sound(rerelease, rand)
}

/// `infantry_cock_gun` pause offset (classic `(floor(rand*16)+10)*0.1`).
pub fn infantry_cock_pause(rand: f64) -> f64 {
    ((rand * 16.0).floor() as i32 + 10) as f64 * 0.1
}

/// `infantry_cock_gun` plan: classic sets a pause, rerelease sets cocked.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InfantryCockPlan {
    pub pause_offset: Option<f64>,
    pub cocked: bool,
}

pub fn infantry_cock_plan(rerelease: bool, rand: f64) -> InfantryCockPlan {
    if rerelease {
        InfantryCockPlan {
            pause_offset: None,
            cocked: true,
        }
    } else {
        InfantryCockPlan {
            pause_offset: Some(infantry_cock_pause(rand)),
            cocked: false,
        }
    }
}

/// `infantry_set_firetime` deadline offset (`0.7 + rand*1.3`).
pub fn infantry_firetime_offset(rand: f64) -> f64 {
    0.7 + rand * 1.3
}

/// `infantry_set_firetime` attack4 route: far enemy + can run.
pub fn infantry_set_firetime_attack4(
    stand_ground: bool,
    has_enemy: bool,
    distance: f64,
    can_run: bool,
) -> bool {
    !stand_ground && has_enemy && distance >= INFANTRY_SET_FIRETIME_RANGE && can_run
}

/// `infantry_smack` hit damage (`5 + floor(rand*5)`).
pub fn infantry_smack_damage(rand: f64) -> i32 {
    5 + (rand * 5.0).floor() as i32
}

/// `infantry_smack` rerelease miss melee delay (1.5s).
pub const INFANTRY_SMACK_MELEE_DELAY: f64 = 1.5;

/// `infantry_duck_down` pause (1s).
pub const INFANTRY_DUCK_PAUSE: f64 = 1.0;

/// `InfantryMachineGun` flash id (muzzle `INFANTRY_MACHINEGUN_22` = 260).
pub fn infantry_machinegun_flash(
    normal: bool,
    running: bool,
    attak416: bool,
    frame: i32,
    death211: i32,
) -> i32 {
    crate::q2_live_callbacks::infantry_machinegun_flash(normal, running, attak416, frame, death211)
}

/// `infantry_machinegun_normal`: whether the machinegun aims normally.
/// Running frames and attak416 take the direct flash; else 26; death aim
/// takes the death table.
pub fn infantry_machinegun_normal(rerelease: bool, frame: i32, run201: i32, run208: i32) -> bool {
    if rerelease {
        frame == INFANTRY_RERELEASE_ATTAK103
            || frame == INFANTRY_RERELEASE_ATTAK311
            || frame == INFANTRY_RERELEASE_ATTAK416
            || (frame >= run201 && frame <= run208)
    } else {
        frame == INFANTRY_CLASSIC_ATTAK111
    }
}

/// `infantry_attack4_refire` tick plan.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InfantryAttack4Plan {
    pub move_name: Option<&'static str>,
    pub next_frame: Option<i32>,
    pub finish_dodge: bool,
    pub attack_straight: bool,
}

pub fn infantry_attack4_refire_plan(
    now: f64,
    fire_wait: f64,
    stand_ground: bool,
    has_enemy: bool,
    distance: f64,
    can_run: bool,
) -> InfantryAttack4Plan {
    if now >= fire_wait {
        InfantryAttack4Plan {
            move_name: Some(INFANTRY_ATTACK1_MOVE),
            next_frame: Some(INFANTRY_RERELEASE_ATTAK114),
            finish_dodge: true,
            attack_straight: false,
        }
    } else if stand_ground || (has_enemy && (distance < INFANTRY_SET_FIRETIME_RANGE || !can_run)) {
        InfantryAttack4Plan {
            move_name: Some(INFANTRY_ATTACK1_MOVE),
            next_frame: Some(INFANTRY_RERELEASE_ATTAK103),
            finish_dodge: true,
            attack_straight: true,
        }
    } else {
        InfantryAttack4Plan {
            move_name: None,
            next_frame: Some(INFANTRY_RERELEASE_RUN201),
            finish_dodge: false,
            attack_straight: false,
        }
    }
}

/// `infantry_jump_wait_land` next frame: grounded or jump time passed.
pub fn infantry_jump_wait_land_next_frame(grounded: bool, now: f64, jump_time: f64, frame: i32) -> i32 {
    if grounded || jump_time < now {
        frame + 1
    } else {
        frame
    }
}

/// Jump velocity addends (reuse jump helpers).
pub fn infantry_jump_velocity(high: bool) -> (f64, f64) {
    (jump_forward(high), jump_up(high))
}

/// Jump target: higher enemy gets jump2.
pub fn infantry_jump_move(enemy_z: f64, own_z: f64) -> &'static str {
    if enemy_z > own_z {
        INFANTRY_JUMP2_MOVE
    } else {
        INFANTRY_JUMP_MOVE
    }
}

/// `infantry_shrink` server flags stamp (`| 2`).
pub fn infantry_shrink_flags(server_flags: i32) -> i32 {
    server_flags | 2
}

/// `infantryDuck` gate (jump/attak103/attak315/attack2 refuse).
pub fn infantry_duck_allowed(jumping: bool, frame: i32, move_name: &str) -> bool {
    crate::q2_monster_ai::infantry_duck_gate(jumping, frame, move_name)
}

/// `infantrySidestep` attack4 schedule gate.
pub fn infantry_sidestep_attack4(
    frame: i32,
    move_name: &str,
    next_move: Option<&str>,
    cocked: bool,
) -> bool {
    crate::q2_monster_ai::infantry_sidestep_attack4(frame, move_name, next_move, cocked)
}

/// `infantrySidestep` outer gate (only jumping refuses).
pub fn infantry_sidestep_gate(jumping: bool) -> bool {
    crate::q2_monster_ai::infantry_sidestep_gate(jumping, 0, "")
}

#[cfg(test)]
mod q2_infantry_tests {
    use super::*;

    #[test]
    fn jumps() {
        assert_eq!(jump_forward(true), 150.0);
        assert_eq!(jump_forward(false), 100.0);
        assert_eq!(jump_up(true), 400.0);
        assert_eq!(jump_up(false), 300.0);
        assert_eq!(sidestep_wait(0.0), f(0.3));
        assert!((sidestep_wait(1.0) - 0.6).abs() < 1e-6);
    }

    #[test]
    fn windows() {
        assert!(in_attack_window(101));
        assert!(in_attack_window(115));
        assert!(!in_attack_window(116));
        assert!(in_attack_window(315));
        assert!(in_attack_window(424));
        assert!(!in_attack_window(100));
        assert_eq!(ATTAK416, 416);
        assert_eq!(ATTAK420, 420);
        assert_eq!(DUCK_FRAMES, [103, 315]);
    }
}
