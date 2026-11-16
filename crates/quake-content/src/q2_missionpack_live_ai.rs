// SPDX-License-Identifier: GPL-2.0-or-later
//! NEEDS-LIB-REGISTRATION: add `pub mod q2_missionpack_live_ai;` to lib.rs (orchestrator step).
//! Q2 missionpack monster AI think/trace live layer. Port of the think,
//! checkAttack, attack, pain, die and callback state machines in
//! `src/content/q2/missionpacks/monsters/{gekk,medic,carrier,stalker,widow,widow2,turret,fixbot,rogue-variants,xatrix-variants}.ts`
//! over the pure decision kernels in [`crate::q2_missionpack_ai`]
//! (roster/dodge/spawn/projectile/mover dispatch), [`crate::q2_missionpack_gekk`]
//! (swim/range/regen/death), [`crate::q2_missionpack_hounds`]
//! (stalker/carrier/widow chances), [`crate::q2_missionpack_support`]
//! (fixbot/turret/medic kernels), [`crate::q2_monster_ai`] (boss2/jorg/
//! makron/supertank/carrier pain and rocket kernels), [`crate::q2_widow`]
//! (slots) and [`crate::q2_runtime::Q2Foundation`] (registration seam).
//!
//! HOST REMAINDER (documented, not faked): world trace
//! (`game.host.trace`), weapons `fire*` calls, `game.create` projectiles,
//! `game.move`/`game.schedule` mutation, `findRogueSpawnPoint` search and
//! combat `damage`/`radiusDamage` all stay host-bound. Every function below
//! is a pure think/attack decision over the kernels: the host passes the
//! trace outcome as a boolean/`distance` input and then performs the
//! effect. No function invents a trace result or a spawned entity.
//!
//! Registration follows the q1 live pattern: named callbacks plus a
//! [`crate::q2_runtime::Q2Foundation`] seam that registers each classname
//! and seeds its initial think.

use crate::q2_missionpack_ai::{
    xatrix_brain_attack, xatrix_infantry_dodge, xatrix_infantry_pause, xatrix_tongue_allowed,
};
use crate::q2_missionpack_frames::missionpack_move;
use crate::q2_missionpack_gekk::{
    acid_scale, death_move, loot_scale, regen, swim_probe, DODGE_CHANCE, FL_SWIM,
    GEKK_INITIAL_MOVE, GEKK_MODEL, RANGE_MID, RANGE_NEAR, SWIM_EXIT,
};
use crate::q2_missionpack_hounds::{
    stalker_chance, widow_chance, widow_pain_chance, CARRIER_CLOSE, CARRIER_MELEE, CARRIER_MID,
    STALKER_POUNCE, WIDOW2_BEAM_CHANCE, WIDOW2_TONGUE_RANGE, WIDOW_SPAWN_RANGE, WIDOW_SPAWN_SLOTS,
};
use crate::q2_missionpack_rogue::{rogue_dodge_chance, ROGUE_DODGE_ETA_HIGH, ROGUE_DODGE_ETA_LOW};
use crate::q2_missionpack_species::{has_power_armor, species};
use crate::q2_missionpack_support::{
    fixbot_pain, turret_lead, MP_MEDIC_COMMANDER_MASS,
    TURRET_LEAD_RANGE, TURRET_TRACE_SLACK,
};
use crate::q2_foundation_muzzle::muzzle_offset;
use crate::q2_missionpack_state::{ActorId, Edition, MissionPackBallistics, Q2GameServices};
use crate::q2_missionpack_weapons::Q2MissionPackMonsterWeapons;
use crate::q2_monster_ai::{carrier_spawn_time, medic_blaster_effects, stalker_pain_move};
use crate::q2_monster_director::{project_flash, AttackState, Q2MonsterDirector, Q2MonsterHost};
use crate::q2_rerelease_frames::{Action, Q2Move};
use crate::q2_widow::{widow_slots, widow_slots_left, SUMMON_HEALTH};

// Re-export roster so the host does not need to know the ai module layout.
pub use crate::q2_missionpack_ai::{ai_roster_contains, ROGUE_AI_CLASSNAMES, XATRIX_AI_CLASSNAMES};

// ---------------------------------------------------------------------------
// Named callbacks (TS `sourceCallbacks` / `callbacks` names, mirrored so the
// host scheduler can route think/touch/use without guessing).
// ---------------------------------------------------------------------------

/// Gekk named callbacks.
pub const GEKK_THINK: &[&str] = &[
    "gekk_jump_touch",
    "loogie_touch",
    "G_FreeEdict",
    "acid_gib_die",
];
/// Medic named callbacks.
pub const MEDIC_THINK: &[&str] = &[
    "medic_idle",
    "medic_run",
    "medic_dead",
    "monster_done_dodge",
    "monster_duck_down",
    "monster_duck_hold",
    "monster_duck_up",
    "medic_hook_launch",
    "medic_hook_retract",
    "medic_cable_attack",
    "medic_continue",
    "medic_fire_blaster",
    "medic_start_spawn",
    "medic_determine_spawn",
    "medic_spawngrows",
    "medic_finish_spawn",
];
/// Carrier named callbacks.
pub const CARRIER_THINK: &[&str] = &[
    "carrier_run",
    "carrier_dead",
    "BossExplode",
    "CarrierCoopCheck",
    "CarrierMachineGun",
    "CarrierMachineGunHold",
    "CarrierRocket",
    "CarrierGrenade",
    "CarrierSaveLoc",
    "CarrierRail",
    "carrier_attack_mg",
    "carrier_reattack_mg",
    "carrier_attack_gren",
    "carrier_reattack_gren",
    "carrier_prep_spawn",
    "carrier_start_spawn",
    "carrier_ready_spawn",
    "carrier_spawn_check",
];
/// Stalker named callbacks.
pub const STALKER_THINK: &[&str] = &[
    "stalker_stand",
    "stalker_walk",
    "stalker_run",
    "stalker_idle_noise",
    "stalker_false_death",
    "stalker_heal",
    "stalker_shoot_attack",
    "stalker_shoot_attack2",
    "stalker_swing_attack",
    "stalker_jump_straightup",
    "stalker_jump_wait_land",
    "stalker_jump_up",
    "stalker_jump_down",
    "monster_done_dodge",
    "stalker_dead",
];
/// Widow named callbacks.
pub const WIDOW_THINK: &[&str] = &[
    "widow_run",
    "WidowBlaster",
    "widow_step",
    "widow_stepshoot",
    "widow_start_run_5",
    "widow_start_run_10",
    "widow_start_run_12",
    "widow_attack_blaster",
    "widow_reattack_blaster",
    "WidowSaveLoc",
    "WidowRail",
    "widow_start_rail",
    "widow_rail_done",
    "widow_attack_rail",
    "widow_start_spawn",
    "widow_done_spawn",
    "widow_ready_spawn",
    "widow_spawn_check",
    "widow_attack_kick",
    "spawn_out_start",
    "spawn_out_do",
    "widow_dead",
    "q2:rogue/widow_powerups",
];
/// Widow2 named callbacks.
pub const WIDOW2_THINK: &[&str] = &[
    "widow2_run",
    "Widow2Beam",
    "Widow2SaveBeam",
    "widow2_attack_tongue",
    "widow2_tongue_pull",
    "Widow2Explode",
    "q2:rogue/widow2_powerups",
];
/// Turret named callbacks.
pub const TURRET_THINK: &[&str] = &[
    "turret_run",
    "TurretAim",
    "TurretFire",
    "TurretFireBlind",
    "q2:rogue/turret_wake",
];
/// Turret use callbacks.
pub const TURRET_USE: &[&str] = &["q2:rogue/turret_activate", "monster_use"];
/// Fixbot named callbacks.
pub const FIXBOT_THINK: &[&str] = &[
    "fixbot_run",
    "fixbot_dead",
    "fixbot_attack",
    "change_to_roam",
    "roam_goal",
    "fly_vertical2",
    "fly_vertical",
    "use_scanner",
    "weldstate",
    "fixbot_fire_welder",
    "fixbot_fire_blaster",
    "fixbot_fire_laser",
];

// ---------------------------------------------------------------------------
// Gekk think/attack state machine (`gekk.ts`).
// ---------------------------------------------------------------------------

/// NOSWIM spawnflag (rerelease gekks in NOSWIM never swim).
pub const GEKK_NOSWIM: i32 = 32;
/// RAGE spawnflag (pain clears it).
pub const GEKK_RAGE: i32 = 8;

/// Classic wet probe: waterlevel >= 1; rerelease: >= 2 (WATER_WAIST).
pub fn gekk_wet(water_level: f64, rerelease: bool) -> bool {
    water_level >= if rerelease { 2.0 } else { 1.0 }
}

/// Whether the gekk chooses a swimming move: wet and not (rerelease+noswim).
pub fn gekk_swims(wet: bool, spawnflags: i32, rerelease: bool) -> bool {
    wet && !(rerelease && (spawnflags & GEKK_NOSWIM) != 0)
}

/// `run`: swim move when swimming, else stand/run by standGround.
pub fn gekk_run(swims: bool, stand_ground: bool) -> &'static str {
    if swims {
        "gekk_move_swim_start"
    } else if stand_ground {
        "gekk_move_stand"
    } else {
        "gekk_move_run"
    }
}

/// `runStart` (afterSpawn/run entry).
pub fn gekk_run_start(swims: bool) -> &'static str {
    if swims {
        "gekk_move_swim_start"
    } else {
        "gekk_move_run_start"
    }
}

/// `melee`: in water always attack, else coin-flip attack1/attack2.
pub fn gekk_melee(wet: bool, random: f64) -> &'static str {
    if wet {
        "gekk_move_attack"
    } else if random > 0.66 {
        "gekk_move_attack1"
    } else {
        "gekk_move_attack2"
    }
}

/// `checkJump` vertical-band test plus horizontal gate (kernel `checkJump`).
pub fn gekk_check_jump(
    self_min_z: f64,
    self_max_z: f64,
    enemy_min_z: f64,
    enemy_max_z: f64,
    distance: f64,
    random: f64,
) -> bool {
    let size = enemy_max_z - enemy_min_z;
    if self_min_z > enemy_min_z + 0.75 * size || self_max_z < enemy_min_z + 0.25 * size {
        return false;
    }
    !(distance < 100.0 || (distance > 100.0 && random < 0.9))
}

/// Classic `checkAttack`: <80 melee, else checkJump or (close and dry) missile.
pub fn gekk_check_attack(
    distance: f64,
    check_jump: bool,
    close: bool,
    wet: bool,
    alive: bool,
) -> Option<&'static str> {
    if !alive {
        return None;
    }
    if distance < 80.0 {
        return Some("melee");
    }
    if check_jump || (close && !wet) {
        return Some("missile");
    }
    None
}

/// Classic `attack`: swim blocks spit/leap; else spit when (coin and >=80) or 20% roll.
pub fn gekk_classic_attack(
    swimming: bool,
    wet: bool,
    random_a: f64,
    distance: f64,
    random_b: f64,
) -> Option<&'static str> {
    if swimming || wet {
        return None;
    }
    if (random_a > 0.5 && distance >= 80.0) || random_b > 0.8 {
        Some("gekk_move_spit")
    } else {
        Some("gekk_move_leapatk")
    }
}

/// Rerelease `rereleaseAttack`: swim hold vs water exit, then spit/run/leap.
/// Returns (move, hold_seconds).
pub fn gekk_rerelease_attack(
    swimming: bool,
    enemy_wet: bool,
    distance: f64,
    random: f64,
    spawnflags: i32,
    random2: f64,
) -> (Option<&'static str>, Option<f64>) {
    if swimming {
        if enemy_wet && distance <= RANGE_NEAR {
            return (None, None);
        }
        return (Some("gekk_move_leapatk"), None);
    }
    if distance >= RANGE_MID {
        if random > 0.5 {
            return (Some("gekk_move_spit"), None);
        }
        return (Some("gekk_move_run_start"), Some(2.0));
    }
    if random > 0.7 {
        return (Some("gekk_move_spit"), None);
    }
    if (spawnflags & 16) != 0 || random2 > 0.7 {
        return (Some("gekk_move_run_start"), Some(1.4));
    }
    (Some("gekk_move_leapatk"), None)
}

/// Gekk `dodge`: 25% gate; wet slides to attack; skill-0 duck coin-flip;
/// skill<3 duck by threshold; else attack1/attack2.
pub fn gekk_dodge(
    skill: i32,
    random: f64,
    wet: bool,
    random2: f64,
    random3: f64,
) -> Option<&'static str> {
    if random > DODGE_CHANCE {
        return None;
    }
    if wet {
        return Some("gekk_move_attack");
    }
    if skill == 0 {
        return Some(if random2 > 0.5 {
            "gekk_move_lduck"
        } else {
            "gekk_move_rduck"
        });
    }
    if skill < 3 {
        let threshold = if skill == 1 { 0.33 } else { 0.66 };
        if random2 > threshold {
            return Some(if random3 > 0.5 {
                "gekk_move_lduck"
            } else {
                "gekk_move_rduck"
            });
        }
    }
    Some(if random3 > 0.66 {
        "gekk_move_attack1"
    } else {
        "gekk_move_attack2"
    })
}

/// Gekk `pain`: rage clears without moving; low-hp skins; wet pain vs pain1/pain2.
pub fn gekk_pain_move(rera: bool, wet: bool, random: f64) -> &'static str {
    let _ = rera;
    if wet {
        "gekk_move_pain"
    } else if random > 0.5 {
        "gekk_move_pain1"
    } else {
        "gekk_move_pain2"
    }
}

/// Gekk death move: wet wdeath, else death_move kernel.
pub fn gekk_death_move(wet: bool, random: f64) -> &'static str {
    if wet {
        "gekk_move_wdeath"
    } else {
        death_move(random)
    }
}

/// Gekk acid-gib scale by damage (kernel).
pub fn gekk_acid_scale(damage: f64) -> f64 {
    acid_scale(damage)
}

/// Gekk loot velocity scale (kernel).
pub fn gekk_loot_scale(head: bool) -> f64 {
    loot_scale(head)
}

/// Gekk swim bounds half-extent (rerelease casts narrower swim bounds).
pub fn gekk_swim_half(rerelease: bool) -> f64 {
    swim_probe(rerelease)
}

/// Gekk regen tick (kernel).
pub fn gekk_regen(health: f64, max: f64, random: f64) -> f64 {
    regen(health, max, random)
}

// ---------------------------------------------------------------------------
// Medic think/attack (`medic.ts`). Live decisions delegate blocked/duck to
// `q2_missionpack_ai` and the rogue dodge kernel.
// ---------------------------------------------------------------------------

/// Medic reinforcement classnames (TS `reinforcements` order).
pub const MEDIC_REINFORCEMENTS: &[&str] = &[
    "monster_soldier_light",
    "monster_soldier",
    "monster_soldier_ss",
    "monster_infantry",
    "monster_gunner",
    "monster_medic",
    "monster_gladiator",
];

/// Medic commander gate (mass > 400).
pub fn is_medic_commander(mass: f64) -> bool {
    mass > crate::q2_missionpack_support::MP_MEDIC_MASS
}

/// Medic command slots by skill (3/4/6).
pub fn medic_slots(skill: i32) -> i32 {
    if skill < 2 {
        3
    } else if skill == 2 {
        4
    } else {
        6
    }
}

/// Medic reinforcement bounds: index 6 is the gladiator box, else humanoid.
pub fn medic_reinforcement_bounds(index: usize) -> ([f64; 3], [f64; 3]) {
    if index == 6 {
        ([-32.0, -32.0, -24.0], [32.0, 32.0, 64.0])
    } else {
        ([-16.0, -16.0, -24.0], [16.0, 16.0, 32.0])
    }
}

/// Medic `attack`: blocked spawns, medic cable vs blaster/calls.
/// `attack_state` mirrors the TS `state.attackState` (blind/straight/missile).
pub fn medic_attack_move(
    medic: bool,
    commander: bool,
    melee_range: bool,
    slots: i32,
    random: f64,
    blocked: bool,
    attack_state: &str,
) -> &'static str {
    if blocked {
        return "medic_move_callReinforcements";
    }
    if medic {
        if commander && random > 0.8 && slots > 2 {
            "medic_move_callReinforcements"
        } else {
            "medic_move_attackCable"
        }
    } else if attack_state == "blind" || (commander && random > 0.2 && !melee_range && slots > 2) {
        "medic_move_callReinforcements"
    } else {
        "medic_move_attackBlaster"
    }
}

/// Medic blocked-shot kernel (reuse).
pub fn medic_blocked(skill: i32) -> f64 {
    crate::q2_missionpack_support::medic_blocked(skill)
}

/// Medic pain move: commander damage bands (35) with scaling chance.
pub fn medic_pain_move(commander: bool, damage: f64, random: f64) -> &'static str {
    if commander {
        if damage < 35.0 {
            "medic_move_pain1"
        } else if random < (damage * 0.005).min(0.5) {
            "medic_move_pain2"
        } else {
            "medic_move_pain1"
        }
    } else if random < 0.5 {
        "medic_move_pain1"
    } else {
        "medic_move_pain2"
    }
}

/// Medic blaster effects by frame (kernel).
pub fn medic_effects(frame: i32) -> i32 {
    medic_blaster_effects(frame)
}

/// Medic dodge eta window (rogue kernel bounds).
pub fn medic_dodge_eta(eta: f64) -> bool {
    eta >= ROGUE_DODGE_ETA_LOW && eta <= ROGUE_DODGE_ETA_HIGH
}

/// Medic summon strength: skill plus lucky roll bands (TS medic_determine_spawn).
pub fn medic_summon_strength(skill: i32, lucky: f64) -> i32 {
    let strength = skill as f64
        + if lucky < 0.05 {
            -3.0
        } else if lucky < 0.15 {
            -2.0
        } else if lucky < 0.3 {
            -1.0
        } else if lucky > 0.95 {
            3.0
        } else if lucky > 0.85 {
            2.0
        } else if lucky > 0.7 {
            1.0
        } else {
            0.0
        };
    (strength as i32).max(0)
}

/// Medic reinforcement count for a summon strength (strength-1 + parity).
pub fn medic_reinforcement_count(strength: i32) -> i32 {
    if strength == 0 {
        1
    } else {
        strength - 1 + (strength % 2)
    }
}

// ---------------------------------------------------------------------------
// Carrier think/attack (`carrier.ts`).
// ---------------------------------------------------------------------------

/// Carrier spawn offset (105,0,-58).
pub const CARRIER_SPAWN_OFFSET: [f64; 3] = [105.0, 0.0, -58.0];
/// Carrier yaw speeds.
pub const CARRIER_YAW: f64 = 15.0;
pub const CARRIER_SPAWN_YAW: f64 = 10.0;
/// Carrier bounds (-56..56, -44..44).
pub const CARRIER_BOUNDS: ([f64; 3], [f64; 3]) = ([-56.0, -56.0, -44.0], [56.0, 56.0, 44.0]);

/// Carrier max health scaling: 2000 + 1000*(skill-1) + coop bonus.
pub fn carrier_max_health(skill: i32, coop: bool) -> f64 {
    2000.0 + 1000.0 * (skill as f64 - 1.0) + if coop { 500.0 * skill as f64 } else { 0.0 }
}

/// Carrier monster slots by skill (3 / 9 / 6).
pub fn carrier_slots(skill: i32) -> i32 {
    if skill == 0 {
        3
    } else if skill == 3 {
        9
    } else {
        6
    }
}

/// Carrier offspring by slot time (kernel).
pub fn carrier_offspring(now: f64, timestamp: f64) -> &'static str {
    if carrier_spawn_time(now, timestamp) == 2 {
        "monster_kamikaze"
    } else {
        "monster_flyer"
    }
}

/// Carrier child move for times 1/3 and 2.
pub fn carrier_child_move(now: f64, timestamp: f64) -> Option<&'static str> {
    match carrier_spawn_time(now, timestamp) {
        1 | 3 => Some("flyer_move_attack3"),
        2 => Some("flyer_move_kamikaze"),
        _ => None,
    }
}

/// Carrier relation flags: front (>0.3), back (<-0.3), below (z<-0.95).
pub fn carrier_relation(forward: f64, z: f64) -> (bool, bool, bool) {
    (forward > 0.3, forward < -0.3, -z > 0.95)
}

/// Carrier `attack`: badArea, blind, side-vs-front routing incl. spawn slots.
pub fn carrier_attack_move(
    bad_area: bool,
    blind: bool,
    front: bool,
    back: bool,
    below: bool,
    distance: f64,
    slots: i32,
    luck: f64,
    ready: bool,
) -> &'static str {
    if bad_area {
        if back || below {
            return "carrier_move_attack_rocket";
        }
        return if luck < 0.1 || !ready {
            "carrier_move_attack_pre_mg"
        } else {
            "carrier_move_attack_rail"
        };
    }
    if blind {
        return "carrier_move_spawn";
    }
    if !back && !front && !below {
        return if luck < 0.1 || !ready {
            "carrier_move_attack_pre_mg"
        } else {
            "carrier_move_attack_rail"
        };
    }
    if front {
        if distance <= CARRIER_CLOSE {
            return if luck < 0.8 || !ready {
                "carrier_move_attack_pre_mg"
            } else {
                "carrier_move_attack_rail"
            };
        }
        if distance < CARRIER_MID {
            if slots > 2 {
                if luck <= 0.2 {
                    return "carrier_move_attack_pre_mg";
                }
                if luck <= 0.4 {
                    return "carrier_move_attack_pre_gren";
                }
                return if luck <= 0.7 && ready {
                    "carrier_move_attack_rail"
                } else {
                    "carrier_move_spawn"
                };
            }
            if luck <= 0.3 {
                return "carrier_move_attack_pre_mg";
            }
            if luck <= 0.65 {
                return "carrier_move_attack_pre_gren";
            }
            return if ready {
                "carrier_move_attack_rail"
            } else {
                "carrier_move_attack_pre_mg"
            };
        }
        if slots > 2 {
            if luck < 0.3 {
                return "carrier_move_attack_pre_mg";
            }
            if luck < 0.65 && ready {
                return "carrier_move_attack_rail";
            }
            return "carrier_move_spawn";
        }
        return if luck < 0.45 || !ready {
            "carrier_move_attack_pre_mg"
        } else {
            "carrier_move_attack_rail"
        };
    }
    "carrier_move_attack_rocket"
}

/// Carrier `checkAttack` routing.
pub fn carrier_check_attack(
    distance: f64,
    back: bool,
    front: bool,
    below: bool,
    random: f64,
    stand_ground: bool,
    solid_none: bool,
) -> Option<&'static str> {
    if (back || (!front && below)) {
        return Some("attackNow");
    }
    if distance < CARRIER_MELEE {
        return Some("missile");
    }
    let chance = if stand_ground {
        0.4
    } else if distance < 1000.0 {
        0.8
    } else {
        0.5
    };
    if random < chance || solid_none {
        return Some("missile");
    }
    None
}

/// Carrier pain move.
pub fn carrier_pain_move(damage: f64, random: f64, skill: i32) -> Option<&'static str> {
    if skill == 3 {
        return None;
    }
    if damage < 10.0 {
        None
    } else if damage < 30.0 {
        if random < 0.5 {
            Some("carrier_move_pain_light")
        } else {
            None
        }
    } else {
        Some("carrier_move_pain_heavy")
    }
}

// ---------------------------------------------------------------------------
// Stalker think/attack (`stalker.ts`).
// ---------------------------------------------------------------------------

/// Stalker ceiling spawnflag.
pub const STALKER_CEILING: i32 = 8;
/// Stalker bounds (-28..28, -18..18).
pub const STALKER_BOUNDS: ([f64; 3], [f64; 3]) = ([-28.0, -28.0, -18.0], [28.0, 28.0, 18.0]);

/// Stalker `attack`: straight when roll > 1-0.5/skill, else sliding (lefty flip).
pub fn stalker_attack(skill: i32, random: f64, random2: f64, lefty: bool) -> (&'static str, bool) {
    if skill == 0 {
        return ("straight", lefty);
    }
    if random > 1.0 - 0.5 / skill as f64 {
        ("straight", lefty)
    } else {
        let next = if random2 <= 0.5 { !lefty } else { lefty };
        ("sliding", next)
    }
}

/// Stalker `melee` side pick.
pub fn stalker_melee(random: f64) -> &'static str {
    if random < 0.5 {
        "stalker_move_swing_l"
    } else {
        "stalker_move_swing_r"
    }
}

/// Stalker jump impulse pair (up/down blocked jumps).
pub fn stalker_jump_impulse(up: bool) -> (f64, f64) {
    if up {
        (200.0, 450.0)
    } else {
        (100.0, 300.0)
    }
}

/// Stalker shoot blaster lead chance (0.2 + 0.1*skill).
pub fn stalker_lead_chance(skill: i32) -> f64 {
    stalker_chance(0.2, skill)
}

/// Stalker blocked pounce fallback (rerelease 10% when visible).
pub fn stalker_blocked_pounce(visible: bool, random: f64) -> bool {
    visible && random < 0.1
}

/// Stalker pain vs false-death split: low-hp gate posture flag.
pub fn stalker_false_death_gate(health: f64, max: f64, random: f64, skill: i32) -> bool {
    health > 0.0 && health < max / 4.0 && random < 0.2 * skill as f64
}

/// Stalker heal per tick by skill (1/2/3).
pub fn stalker_heal(skill: i32) -> f64 {
    match skill {
        0 | 1 => 1.0,
        2 => 2.0,
        _ => 3.0,
    }
}

// ---------------------------------------------------------------------------
// Widow / widow2 think/attack.
// ---------------------------------------------------------------------------

/// Widow summon constants (mirror ai kernel names for the live layer).
pub const WIDOW_FORWARD: f64 = 30.0;
pub const WIDOW_SIDE: f64 = 100.0;
pub const WIDOW_SIDE_SECOND: f64 = 135.0;
pub const WIDOW_UP: f64 = 16.0;

/// Widow run-attack gate (distance>300, unangered, coin, unblocked).
pub fn widow_run_attack(distance: f64, angered: bool, random: f64, blocked: bool) -> bool {
    distance > 300.0 && !angered && random < 0.5 && !blocked
}

/// Widow attack chance by stand/range (kernel).
pub fn widow_attack_chance(standing: bool, distance: f64) -> f64 {
    widow_chance(standing, distance)
}

/// Widow pain roll kernel.
pub fn widow_pain(damage: f64, skill: i32) -> f64 {
    widow_pain_chance(damage, skill)
}

/// Widow check-attack: spawn-slots lead, solidity lead, melee/missile bands.
pub fn widow_check_attack(
    distance: f64,
    slots_left: i32,
    random: f64,
    trace_blocks: bool,
    is_player: bool,
    solid_none: bool,
    stand_ground: bool,
    now: f64,
    attack_finished: f64,
    skill: i32,
) -> Option<&'static str> {
    if random < 0.8 && slots_left >= WIDOW_SPAWN_SLOTS && distance > WIDOW_SPAWN_RANGE {
        return Some("missile");
    }
    if trace_blocks {
        if is_player && slots_left >= WIDOW_SPAWN_SLOTS {
            return Some("blind");
        }
        if !solid_none {
            return None;
        }
    }
    if distance <= 100.0 {
        if skill == 0 && (random * 4.0).floor() as i32 != 0 {
            return None;
        }
        return Some("melee");
    }
    if now < attack_finished {
        return None;
    }
    let chance = if stand_ground {
        0.4
    } else if distance < 80.0 {
        0.8
    } else if distance < 500.0 {
        0.7
    } else if distance < 1000.0 {
        0.6
    } else {
        0.5
    };
    if random < chance || solid_none {
        Some("missile")
    } else {
        None
    }
}

/// Widow `attack` routing after checkAttack.
pub fn widow_attack_move(
    attack_state: &str,
    blocked: bool,
    slots_left: i32,
    distance: f64,
    angered: bool,
    random: f64,
    luck: f64,
    now: f64,
    timestamp: f64,
    pause_time: f64,
    frame_walk: bool,
    frame_tele: bool,
    bad_area: bool,
) -> &'static str {
    if bad_area {
        return if random < 0.1 || now < timestamp {
            "widow_move_attack_pre_blaster"
        } else {
            "widow_move_attack_pre_rail"
        };
    }
    if (attack_state == "blind" || blocked) && slots_left >= WIDOW_SPAWN_SLOTS {
        return "widow_move_spawn";
    }
    if distance > 300.0 && !angered && random < 0.5 && !blocked {
        return "widow_move_run_attack";
    }
    if frame_walk {
        if slots_left >= WIDOW_SPAWN_SLOTS {
            return "widow_move_spawn";
        }
        if pause_time + 2.0 <= now {
            return "widow_move_attack_pre_blaster";
        }
    }
    if frame_tele && now >= timestamp {
        return "widow_move_attack_pre_rail";
    }
    if frame_walk || frame_tele {
        return "widow_move_attack_pre_blaster";
    }
    let _ = luck;
    if slots_left >= WIDOW_SPAWN_SLOTS {
        if luck <= 0.4 && pause_time + 2.0 <= now {
            return "widow_move_attack_pre_blaster";
        }
        if luck <= 0.7 && now >= timestamp {
            return "widow_move_attack_pre_rail";
        }
        return "widow_move_spawn";
    }
    if now < timestamp {
        return "widow_move_attack_pre_blaster";
    }
    if luck <= 0.5 || now + 2.0 >= pause_time {
        "widow_move_attack_pre_rail"
    } else {
        "widow_move_attack_pre_blaster"
    }
}

/// Widow kick damage (50 + floor(rand*6)).
pub fn widow_kick_damage(random: f64) -> i32 {
    50 + (random * 6.0).floor() as i32
}

/// Widow2 tongue gate at 256/30 degrees.
pub fn widow2_tongue_okay(length: f64, pitch: f64) -> bool {
    length <= 256.0 && pitch.abs() <= 30.0
}

/// Widow2 check-attack tongue lead (distance<300).
pub fn widow2_check_tongue(
    distance: f64,
    tongue_okay: bool,
    timestamp: f64,
    now: f64,
    skill: i32,
    random: f64,
) -> bool {
    if !(timestamp < now && distance < WIDOW2_TONGUE_RANGE && tongue_okay) {
        return false;
    }
    !(skill == 0 && (random * 4.0).floor() as i32 != 0)
}

/// Widow2 beam pre-fire chance (0.75).
pub fn widow2_beam_chance() -> f64 {
    WIDOW2_BEAM_CHANCE
}

// ---------------------------------------------------------------------------
// Turret think/attack (`turret.ts`).
// ---------------------------------------------------------------------------

/// Turret weapon kind by spawnflags.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TurretWeapon {
    Blaster,
    Bullet,
    Rocket,
}

/// Turret weapon selection: bit 8 blaster, else bit 16 bullet, else rocket (bit 32).
pub fn turret_weapon(spawnflags: i32) -> TurretWeapon {
    if (spawnflags & 8) != 0 {
        TurretWeapon::Blaster
    } else if (spawnflags & 16) != 0 {
        TurretWeapon::Bullet
    } else {
        TurretWeapon::Rocket
    }
}

/// Turret rocket speed by skill flag (550 + skill bump or fixed 600/800/1000).
pub fn turret_rocket_speed(skill_flag: bool, skill: i32, random: f64) -> f64 {
    if skill_flag {
        550.0
            + if skill == 2 {
                (200.0 * random).trunc()
            } else if skill == 3 {
                (100.0 + 200.0 * random).trunc()
            } else {
                0.0
            }
    } else if skill == 0 {
        600.0
    } else if skill == 1 {
        800.0
    } else {
        1000.0
    }
}

/// Turret aim-lead kernel (reuse).
pub fn turret_lead_check(distance: f64, random: f64, skill: i32) -> bool {
    turret_lead(distance, random, skill)
}

/// Turret blind-fire chance tiers.
pub fn turret_blind_chance(delay: f64) -> f64 {
    if delay < 1.0 {
        1.0
    } else if delay < 7.5 {
        0.4
    } else {
        0.1
    }
}

/// Turret check-attack base chance by weapon spawnflags.
pub fn turret_check_chance(spawnflags: i32) -> f64 {
    if (spawnflags & 32) != 0 {
        0.1
    } else if (spawnflags & 8) != 0 {
        0.35
    } else {
        0.5
    }
}

/// Turret check-attack cooldown by weapon spawnflags.
pub fn turret_check_cooldown(spawnflags: i32, skill: i32) -> f64 {
    if (spawnflags & 32) != 0 {
        1.8 - 0.2 * skill as f64
    } else if (spawnflags & 8) != 0 {
        1.2 - 0.2 * skill as f64
    } else {
        0.8 - 0.1 * skill as f64
    }
}

/// Turret yaw speed (stationary locomotion).
pub const TURRET_YAW: f64 = 45.0;
/// Turret bounds.
pub const TURRET_BOUNDS: ([f64; 3], [f64; 3]) = ([-12.0, -12.0, -12.0], [12.0, 12.0, 12.0]);
/// Turret lead range / slack (support kernels).
pub const TURRET_LEAD: f64 = TURRET_LEAD_RANGE;
pub const TURRET_SLACK: f64 = TURRET_TRACE_SLACK;

// ---------------------------------------------------------------------------
// Fixbot think/attack (`fixbot.ts`).
// ---------------------------------------------------------------------------

/// Fixbot bounds and locomotion.
pub const FIXBOT_BOUNDS: ([f64; 3], [f64; 3]) = ([-32.0, -32.0, -24.0], [32.0, 32.0, 24.0]);
/// Fixbot scan / weld (support kernels).
pub const FIXBOT_SCAN: f64 = crate::q2_missionpack_support::FIXBOT_SCAN;
pub const FIXBOT_WELD: f64 = crate::q2_missionpack_support::FIXBOT_WELD;
/// Fixbot pain kernel (reuse).
pub fn fixbot_pain_move(damage: f64) -> &'static str {
    fixbot_pain(damage)
}

/// Fixbot `attack`: medic laser when in range and visible, else attack2.
pub fn fixbot_attack(medic: bool, visible: bool, distance: f64) -> &'static str {
    if medic && visible && distance <= 128.0 {
        "fixbot_move_laserattack"
    } else {
        "fixbot_move_attack2"
    }
}

/// Fixbot `walk`: weld start under 32 of object_repair, else walk.
pub fn fixbot_walk_move(goal_is_repair: bool, distance: f64) -> &'static str {
    if goal_is_repair && distance < FIXBOT_WELD {
        "fixbot_move_weld_start"
    } else {
        "fixbot_move_walk"
    }
}

/// Fixbot search radius (1024).
pub fn fixbot_search_radius() -> f64 {
    FIXBOT_SCAN
}

/// Fixbot weld range gate.
pub fn fixbot_in_weld(distance: f64) -> bool {
    distance < FIXBOT_WELD
}

// ---------------------------------------------------------------------------
// Rogue / xatrix variant think-attack dispatch.
// ---------------------------------------------------------------------------

/// Variant kind dispatch: returns the attack move for a variant kind.
pub fn variant_attack(
    kind: &str,
    distance: f64,
    random: f64,
    skill: i32,
    spawnflags: i32,
) -> Option<&'static str> {
    match kind {
        "brain" => {
            if crate::q2_missionpack_ai::is_rogue_variant(kind) {
                // rogue brain dodge uses the rogue kernel directly; attack via xatrix band
                xatrix_brain_attack(distance, random)
            } else {
                xatrix_brain_attack(distance, random)
            }
        }
        "infantry" => {
            if xatrix_infantry_dodge(random) {
                Some("infantry_move_duck")
            } else {
                Some("infantry_move_attack")
            }
        }
        "supertank" => {
            let _ = spawnflags;
            if distance > 540.0 {
                Some("supertank_move_attack2")
            } else if random < 0.3 {
                Some("supertank_move_attack1")
            } else {
                Some("supertank_move_attack4")
            }
        }
        "boss2" => {
            if crate::q2_missionpack_ai::rerelease_boss2_attack(
                distance <= 125.0 || random <= 0.6,
                (spawnflags & 8) != 0,
            )
            .contains("rocket")
            {
                Some(crate::q2_missionpack_ai::rerelease_boss2_attack(
                    distance <= 125.0 || random <= 0.6,
                    (spawnflags & 8) != 0,
                ))
            } else {
                Some("boss2_move_attack_rocket")
            }
        }
        "floater" => {
            let _ = crate::q2_missionpack_ai::rogue_floater_attack(skill, random);
            Some(crate::q2_missionpack_ai::rogue_floater_attack(
                skill, random,
            ))
        }
        _ => {
            let _ = xatrix_infantry_pause(random);
            None
        }
    }
}

/// Rogue blocked-shot chance (kernel).
pub fn rogue_blocked(skill: i32) -> f64 {
    crate::q2_missionpack_ai::rogue_shot_blocked(skill)
}

/// Rogue dodge chance (kernel).
pub fn rogue_dodge(skill: i32) -> f64 {
    rogue_dodge_chance(skill)
}

/// Xatrix tongue allowed (kernel).
pub fn xatrix_tongue(length: f64, pitch: f64) -> bool {
    xatrix_tongue_allowed(length, pitch)
}

/// Xatrix infantry pause roll (kernel).
pub fn xatrix_pause(random: f64) -> i32 {
    xatrix_infantry_pause(random)
}

// ---------------------------------------------------------------------------
// Spawn / attack / think dispatch over the species + frame kernels.
// ---------------------------------------------------------------------------

/// Spawn dispatch: species row for a classname (kernel reuse).
pub fn spawn_dispatch(classname: &str) -> Option<&'static crate::q2_missionpack_species::Species> {
    species(classname)
}

/// Attack dispatch: initial move verified against the frame table.
pub fn attack_dispatch(classname: &str) -> Option<&'static str> {
    crate::q2_missionpack_ai::attack_dispatch(classname)
}

/// Think dispatch: named callbacks for a classname (kernel reuse).
pub fn think_dispatch(classname: &str) -> Vec<&'static str> {
    crate::q2_missionpack_ai::think_dispatch(classname)
}

/// Foundation registration triple (species, mover, spawn).
pub fn foundation_registration(classname: &str) -> (bool, bool, bool) {
    crate::q2_missionpack_ai::foundation_registration(classname)
}

/// Whether the species grants monster power armor.
pub fn has_power(classname: &str) -> bool {
    has_power_armor(classname)
}

/// Frame-table probe (for host validation).
pub fn frame_probe(table: &str, name: &str) -> bool {
    missionpack_move(table, name).is_some()
}

/// Widow slots kernel (reuse for live slot accounting).
pub fn slots(skill: i32, coop: bool, players: i32) -> i32 {
    widow_slots(skill, coop, players)
}

/// Widow slots left (kernel).
pub fn slots_left(a: i32, b: i32) -> i32 {
    widow_slots_left(a, b)
}

// ---------------------------------------------------------------------------
// Q2Foundation registration (q1 register pattern).
// ---------------------------------------------------------------------------

/// Live registration rows: (classname, think seed, initial move).
pub fn live_registrations() -> Vec<(&'static str, &'static str, &'static str)> {
    vec![
        ("monster_gekk", "gekk_jump_touch", GEKK_INITIAL_MOVE),
        ("monster_medic", "medic_run", "medic_move_stand"),
        ("monster_medic_commander", "medic_run", "medic_move_stand"),
        ("monster_carrier", "CarrierCoopCheck", "carrier_move_stand"),
        ("monster_stalker", "stalker_stand", "stalker_move_stand"),
        (
            "monster_widow",
            "q2:rogue/widow_powerups",
            "widow_move_stand",
        ),
        (
            "monster_widow2",
            "q2:rogue/widow2_powerups",
            "widow2_move_stand",
        ),
        ("monster_turret", "TurretAim", "turret_move_stand"),
        ("monster_fixbot", "fixbot_run", "fixbot_move_stand"),
    ]
}

/// Register missionpack AI classnames and seed thinks into a foundation.
/// Returns the ordered (classname, think, move) rows actually registered.
/// Fails closed: unknown classnames never register (host remainder for
/// movers/projectiles). Uses the `Q2Foundation` seam; the generic bound
/// keeps the host free to use the shared `quake-world` adapter later.
pub fn register_missionpack_ai<H: crate::q2_runtime::Q2Host>(
    foundation: &mut crate::q2_runtime::Q2Foundation<H>,
) -> Vec<(&'static str, &'static str, &'static str)> {
    let rows = live_registrations();
    for (classname, _, _) in &rows {
        foundation.register_classname(classname);
    }
    rows
}

/// Missionpack AI classnames in registration order.
pub fn missionpack_ai_classnames() -> Vec<&'static str> {
    live_registrations()
        .into_iter()
        .map(|(c, _, _)| c)
        .collect()
}

/// Whether a classname is in the live AI set.
pub fn is_live_ai(classname: &str) -> bool {
    live_registrations().iter().any(|(c, _, _)| *c == classname)
}

// ---------------------------------------------------------------------------
// Executing AI callbacks over Q2MonsterDirector + weapons traits.
// think/attack/pain/die/sight dispatch for the missionpack species
// (boss5/carrier/fixbot/gekk/medic/stalker/turret/widow/widow2/flyer/hover)
// plus frame-action execution over the missionpack/rerelease/base frame
// tables. The pure dispatchers take live inputs (slots, water, visibility,
// mass, timing) so the host performs the effect instead of running
// kernel-only stubs with zeroed inputs; `execute_action` drives the
// director (`Q2MonsterDirector`) and fires through
// `Q2MissionPackMonsterWeapons` (`weapons.fireBlaster2` / `fireHeatBeam` /
// `fireTracker` / heat rocket) and `MissionPackBallistics` (`fireBlaster` /
// `fireRocket`) where the TS uses those seams. Shots with no trait seam
// (`fireBullet` / `fireGrenade` / `fireRail` / `fireHit` / `fireShotgun`)
// are returned as `ShotPlan` records for the host, never invented.
// ---------------------------------------------------------------------------

/// Executing-AI missionpack species (classnames, incl. roster variants).
pub const EXEC_SPECIES: &[&str] = &[
    "monster_boss5",
    "monster_carrier",
    "monster_fixbot",
    "monster_gekk",
    "monster_hover",
    "monster_daedalus",
    "monster_flyer",
    "monster_kamikaze",
    "monster_medic",
    "monster_medic_commander",
    "monster_stalker",
    "monster_turret",
    "monster_widow",
    "monster_widow2",
];

/// Whether the classnames dispatcher covers the execution layer.
pub fn is_exec_species(classname: &str) -> bool {
    EXEC_SPECIES.contains(&classname)
}

/// Unit mass of a daedalus-class hover (rogue `monsterMass` switch).
pub const DAEDALUS_MASS: f64 = 225.0;
/// Unit mass of a kamikaze flyer.
pub const KAMIKAZE_MASS: f64 = 100.0;

/// Content actor id for the weapons seams (`(actor, 0)`).
pub fn content_actor(actor: u32) -> ActorId {
    (actor as i32, 0)
}

/// `Q2GameServices` for the weapons seams from the edition flag.
pub fn exec_game(host: &dyn Q2MonsterHost) -> Q2GameServices {
    Q2GameServices {
        edition: if host.edition_rerelease() {
            Edition::Rerelease
        } else {
            Edition::Classic
        },
    }
}

/// Frame index from a missionpack frame map (torso/fire-band math).
pub fn missionpack_frame_index(table: &str, name: &str) -> Option<i32> {
    crate::q2_missionpack_frames::MISSIONPACK_FRAME_MAPS
        .iter()
        .find(|(stem, _)| *stem == table)
        .and_then(|(_, map)| map.iter().find(|(n, _)| *n == name))
        .map(|(_, i)| *i)
}

/// Widow torso frame (`widow.ts` `torso`): post-blaster side when the
/// target angle is out of the sweep band, else the fired sweep frame.
pub fn widow_torso_frame(angle: f64) -> i32 {
    if angle >= 105.0 || angle <= -75.0 {
        return 0;
    }
    for index in 0..17 {
        if angle >= 95.0 - index as f64 * 10.0 {
            return index;
        }
    }
    17
}

/// Widow spawn-sweep yaw offsets (`widow.ts` `sweepAngles`, 9 entries).
pub const WIDOW_SWEEP_ANGLES: [f64; 9] = [32.0, 26.0, 20.0, 10.0, 0.0, -6.5, -13.0, -27.0, -41.0];

/// `vectorToAnglesRule(value, "native-ai").y` (yaw 0..360).
pub fn native_ai_yaw_of(value: [f64; 3]) -> f64 {
    if value[0] == 0.0 && value[1] == 0.0 {
        return 0.0;
    }
    let yaw = (value[1].atan2(value[0]) * 180.0) / std::f64::consts::PI;
    if yaw < 0.0 {
        yaw + 360.0
    } else {
        yaw
    }
}

/// `vectorToAnglesRule(value, "native-ai").x` (negated pitch, degrees).
pub fn native_ai_x_of(value: [f64; 3]) -> f64 {
    -((value[2].atan2((value[0] * value[0] + value[1] * value[1]).sqrt()) * 180.0)
        / std::f64::consts::PI)
}

/// Widow `targetAngle` (`widow.ts`): `body.angles.y -
/// vectorToAnglesRule(body.origin - enemy.origin, "native-ai").y`,
/// normalized to 0..360 then minus 180.
pub fn widow_target_angle(body_yaw: f64, body_origin: [f64; 3], enemy_origin: [f64; 3]) -> f64 {
    let mut angle = body_yaw - native_ai_yaw_of(exec_sub(body_origin, enemy_origin));
    if angle < 0.0 {
        angle += 360.0;
    }
    angle - 180.0
}

/// Widow `torso` (`widow.ts`), exact: out-of-band returns the
/// `attack_post_blaster_r/l` move with frame 0 (TS sets `nextFrame = 0`);
/// in-band returns the fired sweep frame `fired03 + index`, and the
/// fall-through returns `fired20`.
pub fn widow_torso(angle: f64, fired03: i32, fired20: i32) -> (Option<&'static str>, i32) {
    if angle >= 105.0 {
        return (Some("widow_move_attack_post_blaster_r"), 0);
    }
    if angle <= -75.0 {
        return (Some("widow_move_attack_post_blaster_l"), 0);
    }
    for index in 0..17 {
        if angle >= 95.0 - index as f64 * 10.0 {
            return (None, fired03 + index);
        }
    }
    (None, fired20)
}

/// Widow blaster error clamp (`widow.ts` `blaster` fired band):
/// `error = aimAngle - enemyAngle`, then yaw `yaw - aimAngle + 15` when
/// `error > 15`, `yaw - aimAngle - 15` when `error < -15`, else the aim
/// yaw. Both angles normalize to 0..360 first.
pub fn widow_error_clamped_yaw(aim_angle: f64, enemy_angle: f64, yaw: f64, aim_yaw: f64) -> f64 {
    let error = aim_angle - enemy_angle;
    if error > 15.0 {
        yaw - aim_angle + 15.0
    } else if error < -15.0 {
        yaw - aim_angle - 15.0
    } else {
        aim_yaw
    }
}

/// `angleVectorsRule({x: pitch, y: yaw, z: 0}, "native").forward`.
pub fn angle_vectors_forward_native(pitch_deg: f64, yaw_deg: f64) -> [f64; 3] {
    let yaw = yaw_deg * std::f64::consts::PI / 180.0;
    let pitch = pitch_deg * std::f64::consts::PI / 180.0;
    let (sy, cy) = (yaw.sin(), yaw.cos());
    let (sp, cp) = (pitch.sin(), pitch.cos());
    [cp * cy, cp * sy, -sp]
}

/// Widow spawn-band sweep direction (`widow.ts` `blaster`
/// `spawn05..spawn13` band): `angleVectorsRule({x: bodyPitch +
/// native-ai.x(enemy - start), y: bodyYaw - sweepAngles[index]},
/// "native").forward`. The missionpack executors pass `body_pitch =
/// 0.0` (monsters report level bodies); a host with real body pitch
/// passes it here. `index` is `frame - spawn05` in 0..=8.
pub fn widow_spawn_sweep_direction(
    body_pitch: f64,
    body_yaw: f64,
    enemy_minus_start: [f64; 3],
    index: usize,
) -> [f64; 3] {
    let sweep = WIDOW_SWEEP_ANGLES[index.min(WIDOW_SWEEP_ANGLES.len() - 1)];
    angle_vectors_forward_native(body_pitch + native_ai_x_of(enemy_minus_start), body_yaw - sweep)
}

/// Widow fired-band blaster direction (`widow.ts` `blaster` fired
/// band): `predictedDirection(start, 1000, eye = true,
/// random * 0.1 - 0.05)` (`rerelease/monsters/common.ts` `predictAim`)
/// followed by the `+-15` error clamp. `flash` is the muzzle flash
/// number (drives `aimAngle = 100 - 10 * (flash - 165)`); `offset` is
/// the already-drawn `random * 0.1 - 0.05`. Returns `None` exactly
/// when TS would return `null` (no enemy body).
pub fn widow_predicted_blaster_dir(
    host: &dyn Q2MonsterHost,
    actor: u32,
    enemy: u32,
    start: [f64; 3],
    flash: usize,
    offset: f64,
    yaw: f64,
) -> Option<[f64; 3]> {
    let rerelease = host.edition_rerelease();
    let view_height = if host.is_player(enemy) {
        host.view_height(enemy)
    } else {
        22.0
    };
    let enemy_origin = host.origin(enemy);
    let enemy_velocity = host.velocity(enemy);
    let mut eye = true;
    let base = |eye: bool| [
        enemy_origin[0],
        enemy_origin[1],
        enemy_origin[2] + if eye { view_height } else { 0.0 },
    ];
    let mut direction = exec_sub(base(eye), start);
    if rerelease {
        // `attackTraceMask` = 1|2|8|16|0x2000000 (+0x40000000 rerelease).
        let mask = 1 | 2 | 8 | 16 | 0x2000000 | 0x40000000;
        let trace = host.trace_visible(start, exec_add(start, direction), actor, mask);
        if trace.hit_actor != Some(enemy) {
            eye = !eye;
            direction = exec_sub(base(eye), start);
        }
    }
    let time = exec_len(direction) / 1000.0;
    let mut target = exec_add(enemy_origin, exec_scale(enemy_velocity, time - offset));
    if rerelease {
        let backward = {
            let a = exec_normalize(direction);
            let b = exec_normalize(exec_sub(target, start));
            a[0] * b[0] + a[1] * b[1] + a[2] * b[2] < 0.0
        };
        // `ignore: null` has no entity form; `0` is the world actor and
        // is never a monster, so it is the lossless `null` equivalent.
        if backward || host.trace_visible(start, target, 0, 3).fraction < 0.9 {
            target = enemy_origin;
        }
    }
    let point = [
        target[0],
        target[1],
        target[2] + if eye { view_height } else { 0.0 },
    ];
    let aim = exec_normalize(exec_sub(point, start));
    let aim_x = native_ai_x_of(aim);
    let aim_y = native_ai_yaw_of(aim);
    let mut aim_angle = 100.0 - 10.0 * (flash as f64 - 165.0);
    if aim_angle <= 0.0 {
        aim_angle += 360.0;
    }
    let mut enemy_angle = yaw - aim_y;
    if enemy_angle <= 0.0 {
        enemy_angle += 360.0;
    }
    let clamped = widow_error_clamped_yaw(aim_angle, enemy_angle, yaw, aim_y);
    Some(angle_vectors_forward_native(aim_x, clamped))
}

/// Widow2 `attack` (`widow2.ts`). Same shape as the widow routing with
/// the beam/disrupt moves and the 600 range band.
pub fn widow2_attack_move(
    bad_area: bool,
    blind: bool,
    blocked: bool,
    slots_left: i32,
    distance: f64,
    luck: f64,
    ready: bool,
) -> &'static str {
    if bad_area {
        return if luck < 0.75 || !ready {
            "widow2_move_attack_pre_beam"
        } else {
            "widow2_move_attack_disrupt"
        };
    }
    if (blind || blocked) && slots_left >= WIDOW_SPAWN_SLOTS {
        return "widow2_move_spawn";
    }
    if distance < 600.0 {
        if slots_left >= WIDOW_SPAWN_SLOTS {
            if luck <= 0.4 {
                return "widow2_move_attack_pre_beam";
            }
            return if luck <= 0.7 && ready {
                "widow2_move_attack_disrupt"
            } else {
                "widow2_move_spawn"
            };
        }
        return if luck <= 0.5 || !ready {
            "widow2_move_attack_pre_beam"
        } else {
            "widow2_move_attack_disrupt"
        };
    }
    if slots_left >= WIDOW_SPAWN_SLOTS {
        if luck < 0.3 {
            return "widow2_move_attack_pre_beam";
        }
        return if luck < 0.65 || !ready {
            "widow2_move_spawn"
        } else {
            "widow2_move_attack_disrupt"
        };
    }
    if luck < 0.45 || !ready {
        "widow2_move_attack_pre_beam"
    } else {
        "widow2_move_attack_disrupt"
    }
}

/// Boss5 `attack` (`boss5.ts`): close or 30% roll picks attack1.
pub fn boss5_attack_move(distance: f64, random: f64) -> &'static str {
    if distance <= 160.0 || random < 0.3 {
        "boss5_move_attack1"
    } else {
        "boss5_move_attack2"
    }
}

/// Flyer/hover `attack` lane (`flyer.ts` / `hover.ts`): straight vs
/// sliding with the lefty coin flip. Returns (move, lane, lefty).
pub fn flyer_hover_attack(
    classname: &str,
    skill: i32,
    random: f64,
    random2: f64,
    lefty: bool,
    is_hover: bool,
    mass: f64,
) -> (&'static str, AttackState, bool) {
    let chance = if skill == 0 {
        0.0
    } else {
        1.0 - 0.5 / skill as f64
    } + if is_hover && mass > 150.0 { 0.1 } else { 0.0 };
    let _ = classname;
    if random > chance {
        (
            if is_hover {
                "hover_move_attack1"
            } else {
                "flyer_move_attack2"
            },
            AttackState::Straight,
            lefty,
        )
    } else {
        let next = if random2 <= 0.5 { !lefty } else { lefty };
        (
            if is_hover {
                "hover_move_attack2"
            } else {
                "flyer_move_attack3"
            },
            AttackState::Sliding,
            next,
        )
    }
}

/// Executed attack choice: the move plus the `attackState` the TS sets.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AttackEffect {
    pub move_name: Option<&'static str>,
    pub lane: Option<AttackState>,
    pub lefty: Option<bool>,
}

impl AttackEffect {
    /// Keep the current move (TS `return undefined` guard).
    pub fn hold() -> Self {
        AttackEffect {
            move_name: None,
            lane: None,
            lefty: None,
        }
    }
}

/// Live `attack` dispatch over the species state. Classic missionpack
/// semantics; the rerelease director routes shared species elsewhere.
#[allow(clippy::too_many_arguments)]
pub fn attack_live_dispatch(
    classname: &str,
    distance: f64,
    random: f64,
    random2: f64,
    skill: i32,
    spawnflags: i32,
    lane_in: AttackState,
    live: &crate::q2_monster_director::AttackChoiceArgs,
    mass: f64,
    visible: bool,
    wet: bool,
    swimming: bool,
    enemy_wet: bool,
    blind_ok: bool,
    blind_delay: f64,
    lefty: bool,
    rerelease: bool,
) -> AttackEffect {
    let lane = |s: AttackState| AttackEffect {
        move_name: None,
        lane: Some(s),
        lefty: None,
    };
    match classname {
        "monster_boss5" => AttackEffect {
            move_name: Some(boss5_attack_move(distance, random)),
            lane: Some(AttackState::Missile),
            lefty: None,
        },
        "monster_carrier" => AttackEffect {
            move_name: Some(carrier_attack_move(
                live.bad_area,
                lane_in == AttackState::Blind,
                live.front,
                live.back,
                live.below,
                distance,
                live.monster_slots,
                random,
                live.ready,
            )),
            lane: Some(AttackState::Missile),
            lefty: None,
        },
        "monster_fixbot" => AttackEffect {
            move_name: Some(fixbot_attack(live.medic, visible, distance)),
            lane: Some(AttackState::Missile),
            lefty: None,
        },
        "monster_gekk" => {
            let mv = if rerelease {
                gekk_rerelease_attack(swimming, enemy_wet, distance, random, spawnflags, random2).0
            } else {
                gekk_classic_attack(swimming, wet, random, distance, random2)
            };
            AttackEffect {
                move_name: mv,
                lane: Some(AttackState::Missile),
                lefty: None,
            }
        }
        "monster_medic" | "monster_medic_commander" => AttackEffect {
            move_name: Some(medic_attack_move(
                live.medic,
                classname == "monster_medic_commander",
                distance < 80.0,
                live.monster_slots,
                random,
                live.blocked,
                match lane_in {
                    AttackState::Blind => "blind",
                    _ => "missile",
                },
            )),
            lane: Some(AttackState::Missile),
            lefty: None,
        },
        "monster_stalker" => {
            let (word, next_lefty) = stalker_attack(skill, random, random2, lefty);
            let _ = word;
            AttackEffect {
                move_name: Some(if distance < 50.0 {
                    stalker_melee(random)
                } else {
                    "stalker_move_shoot"
                }),
                lane: Some(if word == "straight" {
                    AttackState::Straight
                } else {
                    AttackState::Sliding
                }),
                lefty: Some(next_lefty),
            }
        }
        "monster_turret" => {
            let mv = if lane_in == AttackState::Blind {
                let chance = if blind_delay < 1.0 {
                    1.0
                } else if blind_delay < 7.5 {
                    0.4
                } else {
                    0.1
                };
                if !blind_ok || random > chance {
                    return AttackEffect::hold();
                }
                Some("turret_move_fire_blind")
            } else {
                Some("turret_move_fire")
            };
            AttackEffect {
                move_name: mv,
                lane: Some(AttackState::Missile),
                lefty: None,
            }
        }
        "monster_widow" => {
            let (rail, blaster) = widow_frame_bands_local(live.frame);
            AttackEffect {
                move_name: Some(widow_attack_move(
                    match lane_in {
                        AttackState::Blind => "blind",
                        AttackState::Melee => "melee",
                        _ => "missile",
                    },
                    live.blocked,
                    crate::q2_widow::widow_slots_left(live.monster_slots, live.monster_used),
                    distance,
                    live.angered,
                    random,
                    random2,
                    live.now,
                    live.timestamp,
                    live.pause_time,
                    blaster,
                    rail,
                    live.bad_area,
                )),
                lane: Some(AttackState::Missile),
                lefty: None,
            }
        }
        "monster_widow2" => AttackEffect {
            move_name: Some(widow2_attack_move(
                live.bad_area,
                lane_in == AttackState::Blind,
                live.blocked,
                crate::q2_widow::widow_slots_left(live.monster_slots, live.monster_used),
                distance,
                random,
                live.ready,
            )),
            lane: Some(AttackState::Missile),
            lefty: None,
        },
        "monster_flyer" | "monster_kamikaze" => {
            if mass > 50.0 {
                AttackEffect {
                    move_name: Some("flyer_move_kamikaze"),
                    lane: Some(AttackState::Missile),
                    lefty: None,
                }
            } else {
                let (mv, lane, next) =
                    flyer_hover_attack(classname, skill, random, random2, lefty, false, mass);
                AttackEffect {
                    move_name: Some(mv),
                    lane: Some(lane),
                    lefty: Some(next),
                }
            }
        }
        "monster_hover" | "monster_daedalus" => {
            let (mv, lane, next) =
                flyer_hover_attack(classname, skill, random, random2, lefty, true, mass);
            AttackEffect {
                move_name: Some(mv),
                lane: Some(lane),
                lefty: Some(next),
            }
        }
        _ => {
            let _ = lane;
            AttackEffect::hold()
        }
    }
}

/// Widow walk-band helper (director `widow_frame_bands` law, local copy).
pub fn widow_frame_bands_local(frame: i32) -> (bool, bool) {
    let rail = frame == 23 || (11..=13).contains(&frame);
    let blaster = (19..=22).contains(&frame);
    (rail, blaster)
}

/// (Left-handedness and edition are passed as live inputs; no lane
/// inference — see `attack_dispatch`.)

/// Executed sight effect: optional sound plus the widow pause stamp.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SightEffect {
    pub sound: Option<&'static str>,
    pub clear_pause: bool,
}

/// `$sight` / `sight` dispatch (`carrier.ts` etc.): per-species sounds.
/// Boss5/turret/fixbot/widow2 have no sight body (search only -> None).
pub fn sight_dispatch(classname: &str, mass: f64) -> SightEffect {
    let none = SightEffect {
        sound: None,
        clear_pause: false,
    };
    match classname {
        "monster_carrier" => SightEffect {
            sound: Some("carrier/sight.wav"),
            clear_pause: false,
        },
        "monster_stalker" => SightEffect {
            sound: Some("stalker/sight.wav"),
            clear_pause: false,
        },
        "monster_gekk" => SightEffect {
            sound: Some("gek/gk_sght1.wav"),
            clear_pause: false,
        },
        "monster_medic" => SightEffect {
            sound: Some(if mass == 400.0 {
                "medic/medsght1.wav"
            } else {
                "medic_commander/medsght.wav"
            }),
            clear_pause: false,
        },
        "monster_medic_commander" => SightEffect {
            sound: Some("medic_commander/medsght.wav"),
            clear_pause: false,
        },
        "monster_flyer" | "monster_kamikaze" => SightEffect {
            sound: Some("flyer/flysght1.wav"),
            clear_pause: false,
        },
        "monster_hover" => SightEffect {
            sound: Some("hover/hovsght1.wav"),
            clear_pause: false,
        },
        "monster_daedalus" => SightEffect {
            sound: Some("daedalus/daedsght1.wav"),
            clear_pause: false,
        },
        "monster_widow" => SightEffect {
            sound: None,
            clear_pause: true,
        },
        _ => none,
    }
}

/// Idle `search` sound dispatch (boss5/gekk/hover/widow2 bodies).
pub fn search_dispatch(classname: &str, spawnflags: i32, random: f64, mass: f64) -> Option<&'static str> {
    match classname {
        "monster_boss5" => Some(if random < 0.5 {
            "bosstank/btkunqv1.wav"
        } else {
            "bosstank/btkunqv2.wav"
        }),
        "monster_gekk" => Some(if (spawnflags & GEKK_RAGE) != 0 {
            if random < 0.33 {
                "gek/gek_low.wav"
            } else if random < 0.66 {
                "gek/gek_mid.wav"
            } else {
                "gek/gek_high.wav"
            }
        } else {
            "gek/gk_idle1.wav"
        }),
        "monster_hover" => Some(if mass < DAEDALUS_MASS {
            "hover/hovsrch1.wav"
        } else {
            "daedalus/daedsrch1.wav"
        }),
        "monster_daedalus" => Some(if random < 0.5 {
            "daedalus/daedsrch1.wav"
        } else {
            "daedalus/daedsrch2.wav"
        }),
        "monster_widow2" => {
            if random < 0.5 {
                Some("bosshovr/bhvunqv1.wav")
            } else {
                None
            }
        }
        "monster_flyer" | "monster_kamikaze" => Some("flyer/flysrch1.wav"),
        _ => None,
    }
}

/// Widow pain move (`widow.ts`): light/heavy bands by damage and the
/// skill chance. `None` below 15 damage (sound only).
pub fn widow_pain_move(damage: f64, random: f64, skill: i32) -> Option<&'static str> {
    if damage < 15.0 {
        return None;
    }
    let chance = if damage < 75.0 {
        0.6 - 0.2 * skill as f64
    } else {
        0.75 - 0.1 * skill as f64
    };
    if random >= chance {
        return None;
    }
    Some(if damage < 75.0 {
        "widow_move_pain_light"
    } else {
        "widow_move_pain_heavy"
    })
}

/// Widow2 pain move (`widow2.ts`): one pain move, gated at 15+.
pub fn widow2_pain_move(damage: f64, random: f64, skill: i32) -> Option<&'static str> {
    if damage < 15.0 {
        return None;
    }
    let chance = if damage < 75.0 {
        0.6 - 0.2 * skill as f64
    } else {
        0.75 - 0.1 * skill as f64
    };
    if random < chance {
        Some("widow2_move_pain")
    } else {
        None
    }
}

/// Executed pain effect: the move, the sound and the state stamps the
/// TS `pain` body performs. `None` move + `stamp_pain_time == false`
/// means the pain was suppressed entirely.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PainEffect {
    pub move_name: Option<&'static str>,
    pub sound: Option<&'static str>,
    pub stamp_seconds: Option<f64>,
    pub clear_manual: bool,
    pub clear_hold: bool,
    pub skin: Option<i32>,
}

impl PainEffect {
    /// Fully suppressed (`return undefined` pain guard).
    pub fn suppressed() -> Self {
        PainEffect {
            move_name: None,
            sound: None,
            stamp_seconds: None,
            clear_manual: false,
            clear_hold: false,
            skin: None,
        }
    }
}

/// Live `pain` dispatch (`boss5/carrier/.../hover.ts`). Pass the live
/// state: skill, pain clock, spawnflags for the gekk rage clear.
#[allow(clippy::too_many_arguments)]
pub fn pain_dispatch(
    classname: &str,
    damage: f64,
    random: f64,
    skill: i32,
    now: f64,
    pain_time: f64,
    spawnflags: i32,
    wet: bool,
    medic: bool,
    in_attack2: bool,
    mass: f64,
) -> PainEffect {
    let on_cool = now < pain_time;
    match classname {
        "monster_boss5" => {
            if on_cool || (damage <= 25.0 && random < 0.2) || (skill >= 2 && in_attack2) {
                return PainEffect::suppressed();
            }
            let pain_move = if damage <= 10.0 {
                "boss5_move_pain1"
            } else if damage <= 25.0 {
                "boss5_move_pain2"
            } else {
                "boss5_move_pain3"
            };
            PainEffect {
                move_name: Some(pain_move),
                sound: Some(if damage <= 10.0 {
                    "bosstank/btkpain1.wav"
                } else if damage <= 25.0 {
                    "bosstank/btkpain3.wav"
                } else {
                    "bosstank/btkpain2.wav"
                }),
                stamp_seconds: Some(now + 3.0),
                clear_manual: false,
                clear_hold: false,
                skin: Some(1),
            }
        }
        "monster_carrier" => {
            if skill == 3 || on_cool {
                return PainEffect::suppressed();
            }
            if damage < 10.0 {
                PainEffect {
                    move_name: None,
                    sound: Some("carrier/pain_sm.wav"),
                    stamp_seconds: Some(now + 5.0),
                    clear_manual: false,
                    clear_hold: false,
                    skin: Some(1),
                }
            } else if damage < 30.0 {
                let changed = random < 0.5;
                PainEffect {
                    move_name: if changed {
                        Some("carrier_move_pain_light")
                    } else {
                        None
                    },
                    sound: Some("carrier/pain_md.wav"),
                    stamp_seconds: Some(now + 5.0),
                    clear_manual: changed,
                    clear_hold: changed,
                    skin: Some(1),
                }
            } else {
                PainEffect {
                    move_name: Some("carrier_move_pain_heavy"),
                    sound: Some("carrier/pain_lg.wav"),
                    stamp_seconds: Some(now + 5.0),
                    clear_manual: true,
                    clear_hold: true,
                    skin: Some(1),
                }
            }
        }
        "monster_fixbot" => {
            if on_cool {
                return PainEffect::suppressed();
            }
            PainEffect {
                move_name: Some(fixbot_pain_move(damage)),
                sound: Some("flyer/flypain1.wav"),
                stamp_seconds: Some(now + 3.0),
                clear_manual: false,
                clear_hold: false,
                skin: None,
            }
        }
        "monster_gekk" => {
            if (spawnflags & GEKK_RAGE) != 0 {
                return PainEffect {
                    move_name: None,
                    sound: None,
                    stamp_seconds: None,
                    clear_manual: false,
                    clear_hold: false,
                    skin: None,
                };
            }
            if on_cool {
                return PainEffect::suppressed();
            }
            PainEffect {
                move_name: Some(gekk_pain_move(true, wet, random)),
                sound: Some("gek/gk_pain1.wav"),
                stamp_seconds: Some(now + 3.0),
                clear_manual: false,
                clear_hold: false,
                skin: Some(1),
            }
        }
        "monster_medic" | "monster_medic_commander" => {
            let commander = mass > 400.0;
            if on_cool {
                return PainEffect::suppressed();
            }
            if skill == 3 || medic {
                return PainEffect::suppressed();
            }
            if commander {
                if damage < 35.0 {
                    PainEffect {
                        move_name: None,
                        sound: Some("medic_commander/medpain1.wav"),
                        stamp_seconds: Some(now + 3.0),
                        clear_manual: false,
                        clear_hold: false,
                        skin: Some(3),
                    }
                } else {
                    let heavy = random < (damage * 0.005).min(0.5);
                    PainEffect {
                        move_name: Some(if heavy {
                            "medic_move_pain2"
                        } else {
                            "medic_move_pain1"
                        }),
                        sound: Some("medic_commander/medpain2.wav"),
                        stamp_seconds: Some(now + 3.0),
                        clear_manual: true,
                        clear_hold: true,
                        skin: Some(3),
                    }
                }
            } else {
                let first = random < 0.5;
                PainEffect {
                    move_name: Some(if first {
                        "medic_move_pain1"
                    } else {
                        "medic_move_pain2"
                    }),
                    sound: Some(if first {
                        "medic/medpain1.wav"
                    } else {
                        "medic/medpain2.wav"
                    }),
                    stamp_seconds: Some(now + 3.0),
                    clear_manual: false,
                    clear_hold: false,
                    skin: Some(1),
                }
            }
        }
        "monster_stalker" => {
            if skill == 3 || on_cool {
                return PainEffect::suppressed();
            }
            let pain_move = stalker_pain_move(damage, true, random);
            PainEffect {
                move_name: pain_move,
                sound: if damage > 10.0 {
                    Some("stalker/pain.wav")
                } else {
                    None
                },
                stamp_seconds: Some(now + 3.0),
                clear_manual: false,
                clear_hold: false,
                skin: Some(1),
            }
        }
        "monster_turret" => PainEffect::suppressed(),
        "monster_widow" => {
            if skill == 3 || on_cool {
                return PainEffect::suppressed();
            }
            if damage < 15.0 {
                PainEffect {
                    move_name: None,
                    sound: Some("widow/bw1pain1.wav"),
                    stamp_seconds: Some(now + 5.0),
                    clear_manual: false,
                    clear_hold: false,
                    skin: Some(1),
                }
            } else {
                let chance = if damage < 75.0 {
                    0.6 - 0.2 * skill as f64
                } else {
                    0.75 - 0.1 * skill as f64
                };
                let changed = random < chance;
                PainEffect {
                    move_name: if changed {
                        Some(if damage < 75.0 {
                            "widow_move_pain_light"
                        } else {
                            "widow_move_pain_heavy"
                        })
                    } else {
                        None
                    },
                    sound: Some(if damage < 75.0 {
                        "widow/bw1pain2.wav"
                    } else {
                        "widow/bw1pain3.wav"
                    }),
                    stamp_seconds: Some(now + 5.0),
                    clear_manual: changed,
                    clear_hold: false,
                    skin: Some(1),
                }
            }
        }
        "monster_widow2" => {
            if skill == 3 || on_cool {
                return PainEffect::suppressed();
            }
            let sound = if damage < 15.0 {
                "widow/bw2pain1.wav"
            } else if damage < 75.0 {
                "widow/bw2pain2.wav"
            } else {
                "widow/bw2pain3.wav"
            };
            let changed = damage >= 15.0
                && random
                    < (if damage < 75.0 {
                        0.6 - 0.2 * skill as f64
                    } else {
                        0.75 - 0.1 * skill as f64
                    });
            PainEffect {
                move_name: if changed {
                    Some("widow2_move_pain")
                } else {
                    None
                },
                sound: Some(sound),
                stamp_seconds: Some(now + 5.0),
                clear_manual: changed,
                clear_hold: false,
                skin: Some(1),
            }
        }
        "monster_flyer" | "monster_kamikaze" => {
            if mass != 50.0 {
                return PainEffect::suppressed();
            }
            if on_cool {
                return PainEffect::suppressed();
            }
            let n = (random * 3.0).floor() as i32;
            PainEffect {
                // `flyer.ts` base pain: `n === 0 ? pain1 : n === 1 ? pain2 : pain3`.
                move_name: Some(match n {
                    0 => "flyer_move_pain1",
                    1 => "flyer_move_pain2",
                    _ => "flyer_move_pain3",
                }),
                sound: Some(if n == 1 {
                    "flyer/flypain2.wav"
                } else {
                    "flyer/flypain1.wav"
                }),
                stamp_seconds: Some(now + 3.0),
                clear_manual: false,
                clear_hold: false,
                skin: None,
            }
        }
        "monster_hover" | "monster_daedalus" => {
            if skill == 3 || on_cool {
                return PainEffect::suppressed();
            }
            let light = damage <= 25.0;
            let first = random < (if light {
                0.5
            } else {
                0.45 - 0.1 * skill as f64
            });
            let base = if mass < DAEDALUS_MASS {
                "hover/"
            } else {
                "daedalus/daed"
            };
            let sound = if first {
                if base == "hover/" {
                    "hover/hovpain1.wav"
                } else {
                    "daedalus/daedpain1.wav"
                }
            } else if base == "hover/" {
                "hover/hovpain2.wav"
            } else {
                "daedalus/daedpain2.wav"
            };
            PainEffect {
                // `hover.ts` rogue pain: `!light ? pain1 : first ? pain3 : pain2`
                // (heavy damage always takes pain1, whatever `first` drew).
                move_name: Some(if !light {
                    "hover_move_pain1"
                } else if first {
                    "hover_move_pain3"
                } else {
                    "hover_move_pain2"
                }),
                sound: Some(sound),
                stamp_seconds: Some(now + 3.0),
                clear_manual: false,
                clear_hold: false,
                skin: None,
            }
        }
        _ => PainEffect::suppressed(),
    }
}

/// Executed death effect: the death move and death sound. `dead == true`
/// even when the move is `None` (exploding species the host removes).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DieEffect {
    pub move_name: Option<&'static str>,
    pub sound: Option<&'static str>,
    pub dead: bool,
}

/// Live `die` dispatch (`boss5/carrier/.../hover.ts`).
pub fn die_dispatch(
    classname: &str,
    damage: f64,
    random: f64,
    rerelease: bool,
    mass: f64,
) -> DieEffect {
    let _ = damage;
    match classname {
        "monster_boss5" => DieEffect {
            move_name: Some("boss5_move_death"),
            sound: Some("bosstank/btkdeth1.wav"),
            dead: true,
        },
        "monster_carrier" => DieEffect {
            move_name: Some("carrier_move_death"),
            sound: Some("carrier/death.wav"),
            dead: true,
        },
        "monster_fixbot" => DieEffect {
            move_name: None,
            sound: Some("flyer/flydeth1.wav"),
            dead: true,
        },
        "monster_gekk" => DieEffect {
            move_name: Some(gekk_death_move(false, random)),
            sound: Some("gek/gk_deth1.wav"),
            dead: true,
        },
        "monster_medic" => DieEffect {
            move_name: Some("medic_move_death"),
            sound: Some(if mass == 400.0 {
                "medic/meddeth1.wav"
            } else {
                "medic_commander/meddeth.wav"
            }),
            dead: true,
        },
        "monster_medic_commander" => DieEffect {
            move_name: Some("medic_move_death"),
            sound: Some("medic_commander/meddeth.wav"),
            dead: true,
        },
        "monster_stalker" => DieEffect {
            move_name: Some("stalker_move_death"),
            sound: Some("stalker/death.wav"),
            dead: true,
        },
        "monster_turret" => DieEffect {
            move_name: None,
            sound: None,
            dead: true,
        },
        "monster_widow" => DieEffect {
            move_name: Some("widow_move_death"),
            sound: None,
            dead: true,
        },
        "monster_widow2" => DieEffect {
            move_name: Some("widow2_move_death"),
            sound: Some("widow/death.wav"),
            dead: true,
        },
        "monster_flyer" | "monster_kamikaze" => DieEffect {
            move_name: None,
            sound: Some("flyer/flydeth1.wav"),
            dead: true,
        },
        "monster_hover" => DieEffect {
            move_name: Some("hover_move_death1"),
            sound: Some(if random < 0.5 {
                "hover/hovdeth1.wav"
            } else {
                "hover/hovdeth2.wav"
            }),
            dead: true,
        },
        "monster_daedalus" => DieEffect {
            move_name: Some("hover_move_death1"),
            sound: Some(if random < 0.5 {
                "daedalus/daeddeth1.wav"
            } else {
                "daedalus/daeddeth2.wav"
            }),
            dead: true,
        },
        _ => {
            let _ = rerelease;
            DieEffect {
                move_name: None,
                sound: None,
                dead: false,
            }
        }
    }
}

/// Live `run` think dispatch (boss5/flyer/turret frames + swim/stand).
pub fn run_dispatch(
    classname: &str,
    stand_ground: bool,
    mass: f64,
    swims: bool,
    frame: i32,
) -> &'static str {
    match classname {
        "monster_boss5" => {
            if stand_ground {
                "boss5_move_stand"
            } else {
                "boss5_move_run"
            }
        }
        "monster_flyer" | "monster_kamikaze" => {
            if mass > 50.0 {
                "flyer_move_kamikaze"
            } else if stand_ground {
                "flyer_move_stand"
            } else {
                "flyer_move_run"
            }
        }
        "monster_turret" => {
            let run01 = missionpack_frame_index("rogue-turret", "run01").unwrap_or(92);
            if frame < run01 {
                "turret_move_ready_gun"
            } else {
                "turret_move_run"
            }
        }
        "monster_gekk" => gekk_run(swims, stand_ground),
        "monster_medic" | "monster_medic_commander" => {
            if stand_ground {
                "medic_move_stand"
            } else {
                "medic_move_run"
            }
        }
        "monster_carrier" => {
            if stand_ground {
                "carrier_move_stand"
            } else {
                "carrier_move_run"
            }
        }
        "monster_stalker" => {
            if stand_ground {
                "stalker_move_stand"
            } else {
                "stalker_move_run"
            }
        }
        "monster_widow" => {
            if stand_ground {
                "widow_move_stand"
            } else {
                "widow_move_run"
            }
        }
        "monster_widow2" => {
            if stand_ground {
                "widow2_move_stand"
            } else {
                "widow2_move_run"
            }
        }
        "monster_fixbot" => {
            if stand_ground {
                "fixbot_move_stand"
            } else {
                "fixbot_move_run"
            }
        }
        _ => "medic_move_stand",
    }
}

// ---------------------------------------------------------------------------
// Frame-action execution over Q2MonsterDirector + weapons traits.
// ---------------------------------------------------------------------------

/// Optional weapons slot for the director think path (additive, default
/// `None`). The director owns no weapons objects; the host holds them and
/// builds this slot per think. `None` means "no weapons objects here":
/// every trait `fire*` call is skipped and the shot is returned as a
/// `ShotPlan` for the host to fire, while all director state writes
/// (pause stamps, slides, summons) still apply.
///
/// Host integration (TS `index.ts` `think` -> `moveFrame` order):
/// after `director.step(host)` (or the single-actor think), call
/// [`director_think_frame_actions`] with this slot; it dispatches the
/// move end callback at the last frame and then every `Action::Name`
/// of the current frame, mirroring the TS action loop.
pub struct DirectorWeaponsSlot<'a> {
    /// `MissionPackBallistics` (`fireBlaster` / `fireRocket` seam).
    pub ballistics: Option<&'a (dyn MissionPackBallistics + 'a)>,
    /// `Q2MissionPackMonsterWeapons` (blaster2 / heat beam / tracker).
    pub weapons: Option<&'a mut (dyn Q2MissionPackMonsterWeapons + 'a)>,
}

impl<'a> DirectorWeaponsSlot<'a> {
    /// Slot with both weapons objects (`Some`/`Some`).
    pub fn with_weapons(
        ballistics: &'a (dyn MissionPackBallistics + 'a),
        weapons: &'a mut (dyn Q2MissionPackMonsterWeapons + 'a),
    ) -> Self {
        DirectorWeaponsSlot {
            ballistics: Some(ballistics),
            weapons: Some(weapons),
        }
    }

    /// Slot from optional weapons objects (the default shape the think
    /// path uses when the host has no weapons objects in scope).
    pub fn new(
        ballistics: Option<&'a (dyn MissionPackBallistics + 'a)>,
        weapons: Option<&'a mut (dyn Q2MissionPackMonsterWeapons + 'a)>,
    ) -> Self {
        DirectorWeaponsSlot {
            ballistics,
            weapons,
        }
    }

    /// Empty slot (`None`/`None`): pure `ShotPlan` output, no trait fires.
    pub fn none() -> Self {
        DirectorWeaponsSlot {
            ballistics: None,
            weapons: None,
        }
    }

    /// Whether both weapons objects are present.
    pub fn has_weapons(&self) -> bool {
        self.ballistics.is_some() && self.weapons.is_some()
    }
}

impl Default for DirectorWeaponsSlot<'_> {
    fn default() -> Self {
        Self::none()
    }
}

/// Missionpack frame-table stem for an executing classname. Flyer/hover
/// resolve through the base stems (`flyer` / `hover` in `q2_base_frames`)
/// because their run/stand/attack moves execute from the base tables.
pub fn exec_table_for(classname: &str) -> Option<&'static str> {
    match classname {
        "monster_boss5" => Some("xatrix-boss5"),
        "monster_gekk" => Some("xatrix-gekk"),
        "monster_medic" | "monster_medic_commander" => Some("rogue-medic"),
        "monster_carrier" => Some("rogue-carrier"),
        "monster_stalker" => Some("rogue-stalker"),
        "monster_widow" => Some("rogue-widow"),
        "monster_widow2" => Some("rogue-widow2"),
        "monster_turret" => Some("rogue-turret"),
        "monster_fixbot" => Some("xatrix-fixbot"),
        "monster_flyer" | "monster_kamikaze" => Some("flyer"),
        "monster_hover" | "monster_daedalus" => Some("hover"),
        _ => None,
    }
}

/// Resolve a move to its generated frame table (missionpack, else base).
pub fn exec_move(classname: &str, move_name: &str) -> Option<&'static Q2Move> {
    let table = exec_table_for(classname)?;
    if table == "flyer" || table == "hover" {
        crate::q2_base_frames::base_move(table, move_name)
    } else {
        missionpack_move(table, move_name)
    }
}

/// The frame `Action::Name` callbacks for one move frame, in order.
/// `frame` is the absolute frame index (first..=last), clamped.
pub fn frame_actions(classname: &str, move_name: &str, frame: i32) -> Vec<&'static str> {
    let Some(m) = exec_move(classname, move_name) else {
        return Vec::new();
    };
    let idx = (frame - m.first).clamp(0, (m.frames.len() as i32 - 1).max(0)) as usize;
    match m.frames.get(idx) {
        Some(f) => f
            .actions
            .iter()
            .filter_map(|a| match a {
                Action::Name(n) => Some(*n),
                Action::NextFrame(_) => None,
            })
            .collect(),
        None => Vec::new(),
    }
}

/// One shot decided or fired by a frame action. `kind` records the TS
/// fire call: execute_action fires the trait-covered kinds itself
/// (`blaster` / `rocket` / `blaster2` / `heat_beam` / `tracker`) and
/// returns the remainder kinds (`bullet` / `grenade` / `rail` / `hit` /
/// `shotgun` / `loogie` / `tongue` / `cable` / `heal` / `weld` /
/// `revive` / `kamikaze`) for the host, which owns those seams.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShotPlan {
    pub kind: &'static str,
    pub start: [f64; 3],
    pub direction: [f64; 3],
    pub damage: f64,
    pub speed: f64,
    pub effects: i32,
    pub radius: f64,
    pub radius_damage: f64,
    pub kick: f64,
    pub enemy: Option<u32>,
}

impl ShotPlan {
    /// Neutral host-remainder record.
    pub fn plan(kind: &'static str, start: [f64; 3], direction: [f64; 3]) -> Self {
        ShotPlan {
            kind,
            start,
            direction,
            damage: 0.0,
            speed: 0.0,
            effects: 0,
            radius: 0.0,
            radius_damage: 0.0,
            kick: 0.0,
            enemy: None,
        }
    }
}

/// The result of executing one frame action (move, shots, sound,
/// summons, next-frame queue). `note` names host-remainder actions.
#[derive(Clone, Debug, PartialEq)]
pub struct ActionOutcome {
    pub next_move: Option<&'static str>,
    pub shots: Vec<ShotPlan>,
    pub sound: Option<&'static str>,
    pub summoned: Vec<u32>,
    pub next_frame: Option<i32>,
    pub note: Option<&'static str>,
}

impl Default for ActionOutcome {
    fn default() -> Self {
        ActionOutcome {
            next_move: None,
            shots: Vec::new(),
            sound: None,
            summoned: Vec::new(),
            next_frame: None,
            note: None,
        }
    }
}

fn exec_sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn exec_add(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn exec_scale(a: [f64; 3], s: f64) -> [f64; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}

fn exec_len(a: [f64; 3]) -> f64 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}

fn exec_normalize(a: [f64; 3]) -> [f64; 3] {
    let l = exec_len(a);
    if l < 1e-9 {
        [1.0, 0.0, 0.0]
    } else {
        [a[0] / l, a[1] / l, a[2] / l]
    }
}

/// Native yaw basis: forward [c, s], right [s, -c] (`project_flash` law).
fn exec_yaw_vectors(yaw_deg: f64) -> ([f64; 3], [f64; 3]) {
    let rad = yaw_deg.to_radians();
    let (s, c) = (rad.sin(), rad.cos());
    ([c, s, 0.0], [s, -c, 0.0])
}

/// Enemy eye (`enemyEye`): player view height else 22.0 (`turret_aim`).
fn exec_eye(host: &dyn Q2MonsterHost, enemy: u32) -> [f64; 3] {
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

/// Muzzle flash start (`projectFlash` + `muzzleOffset`).
fn exec_start(host: &dyn Q2MonsterHost, actor: u32, flash: usize) -> [f64; 3] {
    let origin = host.origin(actor);
    match muzzle_offset(host.edition_rerelease(), flash) {
        Some(m) => project_flash(origin, host.body_yaw(actor), [m.0, m.1, m.2]),
        None => origin,
    }
}

/// Shot direction with an optional velocity lead (`enemy.velocity*factor`).
fn exec_dir(start: [f64; 3], end: [f64; 3], velocity: [f64; 3], factor: f64) -> [f64; 3] {
    exec_normalize(exec_sub(exec_add(end, exec_scale(velocity, factor)), start))
}

/// LOS gate (`world(trace) || hit enemy` in the TS fire callbacks).
fn exec_visible(host: &dyn Q2MonsterHost, actor: u32, enemy: u32, start: [f64; 3], end: [f64; 3]) -> bool {
    let tr = host.trace_visible(start, end, actor, 1 | 2 | 8 | 16);
    tr.fraction == 1.0 || tr.hit_actor == Some(enemy) || tr.hit_world
}

/// Relation flags for the carrier (`relation`): front/back/below.
fn exec_relation(origin: [f64; 3], yaw_deg: f64, target: [f64; 3]) -> (bool, bool, bool) {
    let (forward, _) = exec_yaw_vectors(yaw_deg);
    let dir = exec_normalize(exec_sub(target, origin));
    let dot = dir[0] * forward[0] + dir[1] * forward[1] + dir[2] * forward[2];
    (dot > 0.3, dot < -0.3, -dir[2] > 0.95)
}

/// In-front gate for the carrier/widow2 reattacks (`inFront`).
fn exec_in_front(origin: [f64; 3], yaw_deg: f64, target: [f64; 3]) -> bool {
    let (forward, _) = exec_yaw_vectors(yaw_deg);
    let dir = exec_sub(target, origin);
    dir[0] * forward[0] + dir[1] * forward[1] + dir[2] * forward[2] > 0.0
}

/// Snapshot of the live state the executor needs (cloned so the director
/// can be borrowed mutably afterwards).
#[derive(Clone, Debug)]
struct ExecState {
    classname: String,
    kind: String,
    frame: i32,
    move_name: String,
    enemy: Option<u32>,
    move_target: Option<u32>,
    mass: f64,
    spawnflags: i32,
    manual: bool,
    monster_slots: i32,
    monster_used: i32,
    timestamp: f64,
    pause_time: f64,
    saved_goal: Option<[f64; 3]>,
    last_sighting: [f64; 3],
    old_enemy: Option<u32>,
    health: f64,
    max_health: f64,
    gib_health: f64,
    skill: i32,
}

fn exec_state(director: &Q2MonsterDirector, actor: u32, host: &dyn Q2MonsterHost) -> Option<ExecState> {
    director.get(actor).map(|m| ExecState {
        classname: m.classname.clone(),
        kind: m.kind.clone(),
        frame: m.frame,
        move_name: m.current_move.name.clone(),
        enemy: m.enemy,
        move_target: m.move_target,
        mass: m.mass,
        spawnflags: m.spawnflags,
        manual: m.manual_steering,
        monster_slots: m.monster_slots,
        monster_used: m.monster_used,
        timestamp: m.timestamp,
        pause_time: m.pause_time,
        saved_goal: m.saved_goal,
        last_sighting: m.last_sighting,
        old_enemy: m.old_enemy,
        health: m.health,
        max_health: m.max_health,
        gib_health: m.gib_health,
        skill: host.skill(),
    })
}

/// The boss5/carrier frame-action executor (`boss5.ts` / `carrier.ts`
/// callbacks). Carrier gun/grenade/rail shots have no ballistics seam
/// and are returned as host plans; the rocket volley fires through
/// `MissionPackBallistics::fire_rocket`.
fn execute_carrier_boss5<'a>(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
    slot: &mut DirectorWeaponsSlot<'a>,
    st: &ExecState,
    action: &str,
) -> ActionOutcome {
    let mut out = ActionOutcome::default();
    match action {
        // `boss5MachineGun`: bullet (no trait seam -> host plan).
        "boss5MachineGun" => {
            if let Some(e) = st.enemy {
                let start = exec_start(host, actor, 64 + (st.frame - missionpack_frame_index("xatrix-boss5", "attak1_1").unwrap_or(0)).max(0) as usize);
                let dir = exec_dir(start, exec_eye(host, e), host.velocity(e), 0.0);
                out.shots.push(ShotPlan {
                    kind: "bullet",
                    start,
                    direction: dir,
                    damage: 6.0,
                    speed: 300.0,
                    effects: 0,
                    radius: 0.0,
                    radius_damage: 0.0,
                    kick: 0.0,
                    enemy: Some(e),
                });
            }
        }
        // `boss5Rocket`: fireRocket (50, 500, 70, 50).
        "boss5Rocket" => {
            if let Some(e) = st.enemy {
                let flash = if st.frame == missionpack_frame_index("xatrix-boss5", "attak2_8").unwrap_or(-1) {
                    70
                } else if st.frame == missionpack_frame_index("xatrix-boss5", "attak2_11").unwrap_or(-1) {
                    71
                } else {
                    72
                };
                let start = exec_start(host, actor, flash as usize);
                let dir = exec_dir(start, exec_eye(host, e), host.velocity(e), 0.0);
                if let Some(ballistics) = slot.ballistics {
                    let _ = ballistics.fire_rocket(
                        content_actor(actor),
                        &exec_game(host),
                        start,
                        dir,
                        50.0,
                        500.0,
                        70.0,
                        50.0,
                    );
                }
                out.shots.push(ShotPlan {
                    kind: "rocket",
                    start,
                    direction: dir,
                    damage: 50.0,
                    speed: 500.0,
                    effects: 0,
                    radius: 70.0,
                    radius_damage: 50.0,
                    kick: 0.0,
                    enemy: Some(e),
                });
            }
        }
        "boss5_reattack1" => {
            let visible = st
                .enemy
                .map(|e| exec_visible(host, actor, e, host.origin(actor), exec_eye(host, e)))
                .unwrap_or(false);
            out.next_move = Some(
                if visible && host.random() < 0.9 {
                    "boss5_move_attack1"
                } else {
                    "boss5_move_end_attack1"
                },
            );
        }
        // `machineGun`: twin bullets (no seam -> host plans).
        "CarrierMachineGun" | "CarrierMachineGunHold" => {
            if let Some(e) = st.enemy {
                let base = if st.manual { 152 } else { 138 };
                for right in [false, true] {
                    let start = exec_start(host, actor, (base + if right { 1 } else { 0 }) as usize);
                    let dir = exec_dir(
                        start,
                        exec_eye(host, e),
                        host.velocity(e),
                        if right { 0.2 } else { -0.2 },
                    );
                    out.shots.push(ShotPlan {
                        kind: "bullet",
                        start,
                        direction: dir,
                        damage: 6.0,
                        speed: 900.0,
                        effects: 0,
                        radius: 0.0,
                        radius_damage: 0.0,
                        kick: 0.0,
                        enemy: Some(e),
                    });
                }
            }
        }
        // `rocket`: four rockets with spread (fires via ballistics).
        "CarrierRocket" => {
            if let Some(e) = st.enemy {
                let predictive = host.is_player(e) && host.random() < 0.5;
                let (_, right) = exec_yaw_vectors(host.body_yaw(actor));
                for index in 0..4 {
                    let spread = [0.4, 0.025, -0.025, -0.4][index];
                    let start = exec_start(host, actor, 191 + index);
                    let aim_end = if predictive {
                        exec_add(exec_eye(host, e), exec_scale(host.velocity(e), 1.0))
                    } else {
                        let mut o = host.origin(e);
                        o[2] -= if index == 0 || index == 3 { 15.0 } else { 0.0 };
                        exec_add(o, exec_scale(right, spread * 100.0))
                    };
                    let dir = if predictive {
                        exec_dir(start, aim_end, [0.0, 0.0, 0.0], 0.0)
                    } else {
                        exec_normalize(exec_add(exec_normalize(exec_sub(aim_end, start)), exec_scale(right, spread)))
                    };
                    let speed = if predictive { 750.0 } else { 500.0 };
                    if let Some(ballistics) = slot.ballistics {
                        let _ = ballistics.fire_rocket(
                            content_actor(actor),
                            &exec_game(host),
                            start,
                            dir,
                            50.0,
                            speed,
                            70.0,
                            50.0,
                        );
                    }
                    out.shots.push(ShotPlan {
                        kind: "rocket",
                        start,
                        direction: dir,
                        damage: 50.0,
                        speed,
                        effects: 0,
                        radius: 70.0,
                        radius_damage: 50.0,
                        kick: 0.0,
                        enemy: Some(e),
                    });
                }
            }
        }
        // `CarrierGrenade`: spread grenade (host plan).
        "CarrierGrenade" => {
            if let Some(e) = st.enemy {
                let direction_sign = if host.random() < 0.5 { -1.0 } else { 1.0 };
                let time = ((host.now() - st.timestamp) / 0.4).trunc() as i32;
                let right_spread = if time == 0 {
                    0.15 * direction_sign
                } else if time == 2 {
                    -0.15 * direction_sign
                } else {
                    0.0
                };
                let up_spread = if time == 0 {
                    0.1 - 0.1 * direction_sign
                } else if time == 2 {
                    0.1 + 0.1 * direction_sign
                } else if time == 1 || time == 3 {
                    0.1
                } else {
                    0.0
                };
                let start = exec_start(host, actor, 140);
                let (_, right) = exec_yaw_vectors(host.body_yaw(actor));
                let mut aim = exec_add(
                    exec_normalize(exec_sub(host.origin(e), start)),
                    exec_add(exec_scale(right, right_spread), exec_scale([0.0, 0.0, 1.0], up_spread)),
                );
                aim[2] = aim[2].clamp(-0.5, 0.15);
                let dir = exec_normalize(aim);
                out.shots.push(ShotPlan {
                    kind: "grenade",
                    start,
                    direction: dir,
                    damage: 50.0,
                    speed: 600.0,
                    effects: 0,
                    radius: 2.5,
                    radius_damage: 90.0,
                    kick: 0.0,
                    enemy: Some(e),
                });
            }
        }
        // `CarrierSaveLoc`: pos1 = eye.
        "CarrierSaveLoc" | "WidowSaveLoc" => {
            if let Some(e) = st.enemy {
                let eye = exec_eye(host, e);
                if let Some(m) = director.get_mut(actor) {
                    m.last_sighting = eye;
                }
            }
        }
        // `CarrierRail`: rail (50, 100) plan + cooldown stamp.
        "CarrierRail" => {
            let saved = st.last_sighting;
            let start = exec_start(host, actor, 147);
            let dir = exec_normalize(exec_sub(saved, start));
            out.shots.push(ShotPlan {
                kind: "rail",
                start,
                direction: dir,
                damage: 50.0,
                speed: 100.0,
                effects: 0,
                radius: 0.0,
                radius_damage: 0.0,
                kick: 0.0,
                enemy: st.enemy,
            });
            if let Some(m) = director.get_mut(actor) {
                m.attack_finished = host.now() + 3.0;
            }
        }
        "carrier_attack_mg" => {
            out.next_move = Some("carrier_move_attack_mg");
        }
        "carrier_reattack_mg" => {
            let front = st
                .enemy
                .map(|e| exec_in_front(host.origin(actor), host.body_yaw(actor), host.origin(e)))
                .unwrap_or(false);
            out.next_move = Some(
                if front && host.random() <= 0.5 {
                    if host.random() < 0.7 || st.monster_slots <= 2 {
                        "carrier_move_attack_mg"
                    } else {
                        "carrier_move_spawn"
                    }
                } else {
                    "carrier_move_attack_post_mg"
                },
            );
        }
        "carrier_attack_gren" => {
            if let Some(m) = director.get_mut(actor) {
                m.timestamp = host.now();
            }
            out.next_move = Some("carrier_move_attack_gren");
        }
        "carrier_reattack_gren" => {
            let front = st
                .enemy
                .map(|e| exec_in_front(host.origin(actor), host.body_yaw(actor), host.origin(e)))
                .unwrap_or(false);
            out.next_move = Some(
                if front && st.timestamp + 1.3 > host.now() {
                    "carrier_move_attack_gren"
                } else {
                    "carrier_move_attack_post_gren"
                },
            );
        }
        // `carrier_prep_spawn`: coop check, manual steering + burst.
        "carrier_prep_spawn" => {
            let mut coop = execute_carrier_boss5(director, actor, host, slot, st, "CarrierCoopCheck");
            out.shots.append(&mut coop.shots);
            if let Some(m) = director.get_mut(actor) {
                m.manual_steering = true;
                m.timestamp = host.now();
                m.yaw_speed = 10.0;
            }
            let mut burst = execute_carrier_boss5(director, actor, host, slot, st, "CarrierMachineGun");
            out.shots.append(&mut burst.shots);
        }
        // `carrier_start_spawn`: yaw swing, then machine gun.
        "carrier_start_spawn" => {
            if let Some(e) = st.enemy {
                let delta = exec_sub(host.origin(e), host.origin(actor));
                let yaw = delta[1].atan2(delta[0]).to_degrees();
                let time = ((host.now() - st.timestamp) / 0.5).trunc() as i32;
                if (0..=2).contains(&time) {
                    let ideal = yaw + (time - 1) as f64 * 30.0;
                    if let Some(m) = director.get_mut(actor) {
                        m.ideal_yaw = ideal;
                    }
                }
            }
            let mut burst = execute_carrier_boss5(director, actor, host, slot, st, "CarrierMachineGun");
            out.shots.append(&mut burst.shots);
        }
        // `carrier_ready_spawn`: coop, burst, hold or grow.
        "carrier_ready_spawn" => {
            let mut coop = execute_carrier_boss5(director, actor, host, slot, st, "CarrierCoopCheck");
            out.shots.append(&mut coop.shots);
            let mut burst = execute_carrier_boss5(director, actor, host, slot, st, "CarrierMachineGun");
            out.shots.append(&mut burst.shots);
            let ideal = director.get(actor).map(|m| m.ideal_yaw).unwrap_or(0.0);
            let body_yaw = host.body_yaw(actor);
            let mut diff = (body_yaw - ideal).abs() % 360.0;
            if diff > 180.0 {
                diff = 360.0 - diff;
            }
            if diff > 0.1 {
                if let Some(m) = director.get_mut(actor) {
                    m.hold_frame = true;
                    m.timestamp += 0.1;
                }
            } else if let Some(m) = director.get_mut(actor) {
                m.hold_frame = false;
            }
            if diff <= 0.1 {
                let start = project_flash(host.origin(actor), body_yaw, CARRIER_SPAWN_OFFSET);
                if let Some(point) = crate::q2_monster_director::find_rogue_spawn_point(
                    host,
                    start,
                    CARRIER_BOUNDS,
                    32.0,
                    host.edition_rerelease(),
                ) {
                    host.spawn_grow(point, 0);
                }
            }
        }
        // `coopCheck`: behind/below player rocket volley.
        "CarrierCoopCheck" => {
            let now = host.now();
            let origin = host.origin(actor);
            let mut targets: Vec<u32> = Vec::new();
            for p in host.players() {
                let (front, back, below) = exec_relation(origin, host.body_yaw(actor), host.origin(p));
                if (back || below) && !front {
                    let tr = host.trace_visible(origin, host.origin(p), actor, 3);
                    if tr.fraction == 1.0 {
                        targets.push(p);
                    }
                }
            }
            let wait = director.get(actor).map(|m| m.fire_wait).unwrap_or(0.0);
            if !targets.is_empty() && wait <= now {
                let idx = ((host.random() * targets.len() as f64) as usize).min(targets.len() - 1);
                let chosen = targets[idx];
                if let Some(m) = director.get_mut(actor) {
                    m.fire_wait = now + 2.0;
                    m.enemy = Some(chosen);
                }
                let mut volley =
                    execute_carrier_boss5(director, actor, host, slot, st, "CarrierRocket");
                out.shots.append(&mut volley.shots);
                if let Some(m) = director.get_mut(actor) {
                    m.enemy = st.enemy;
                }
            }
        }
        // `carrier_spawn_check`: coop, burst, summon, resume.
        "carrier_spawn_check" => {
            let mut coop = execute_carrier_boss5(director, actor, host, slot, st, "CarrierCoopCheck");
            out.shots.append(&mut coop.shots);
            let mut burst = execute_carrier_boss5(director, actor, host, slot, st, "CarrierMachineGun");
            out.shots.append(&mut burst.shots);
            if let Some(child) = director.carrier_summon(actor, host) {
                out.summoned.push(child);
            }
            let now = host.now();
            if now > st.timestamp + 1.1 {
                if let Some(m) = director.get_mut(actor) {
                    m.manual_steering = false;
                    m.yaw_speed = CARRIER_YAW;
                }
            } else {
                let f = missionpack_frame_index("rogue-carrier", "spawn08").unwrap_or(0);
                if let Some(m) = director.get_mut(actor) {
                    m.next_frame = f;
                }
                out.next_frame = Some(f);
            }
        }
        _ => {
            out.note = Some("carrier/boss5 remainder");
        }
    }
    out
}

/// The widow/widow2/turret frame-action executor (`widow.ts` /
/// `widow2.ts` / `turret.ts`). Blaster/beam/tracker/heatmap shots fire
/// through the weapons traits; rail/hit shots are host plans.
fn execute_widow_turret<'a>(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
    slot: &mut DirectorWeaponsSlot<'a>,
    st: &ExecState,
    action: &str,
) -> ActionOutcome {
    let mut out = ActionOutcome::default();
    let frame = st.frame;
    let bang = |table: &str, name: &str, fallback: i32| {
        missionpack_frame_index(table, name).unwrap_or(fallback)
    };
    match action {
        // `WidowBlaster` / `widow_stepshoot` (blaster + step sound).
        // Bands are TS-exact: spawn sweep, fired predicted+clamp, run raw.
        "WidowBlaster" | "widow_stepshoot" => {
            if action == "widow_stepshoot" {
                out.sound = Some("widow/bwstep3.wav");
            }
            if let Some(e) = st.enemy {
                let mult = 1.0;
                let effect = 0;
                let (flash, dir): (usize, [f64; 3]) = {
                    let sp5 = bang("rogue-widow", "spawn05", 86);
                    let sp13 = bang("rogue-widow", "spawn13", 94);
                    let f02a = bang("rogue-widow", "fired02a", 61);
                    let f20 = bang("rogue-widow", "fired20", 79);
                    let run01 = bang("rogue-widow", "run01", 24);
                    let run08 = bang("rogue-widow", "run08", 31);
                    if (sp5..=sp13).contains(&frame) {
                        // Spawn band: `angleVectorsRule({x: body.x +
                        // native-ai.x(enemy - start), y: body.y - sweep[i]})`.
                        // Body pitch is host-side; level monsters use 0.0.
                        let index = (frame - sp5).max(0) as usize;
                        let f = 156 + index;
                        let start = exec_start(host, actor, f);
                        let dir = widow_spawn_sweep_direction(
                            0.0,
                            host.body_yaw(actor),
                            exec_sub(host.origin(e), start),
                            index,
                        );
                        (f, dir)
                    } else if (f02a..=f20).contains(&frame) {
                        // Fired band: `predictedDirection(start, 1000, true,
                        // random * 0.1 - 0.05)` + `+-15` error clamp.
                        let f = if frame == f02a {
                            175
                        } else {
                            usize::try_from(165 + frame - bang("rogue-widow", "fired03", 62)).unwrap_or(165)
                        };
                        let start = exec_start(host, actor, f);
                        let offset = host.random() * 0.1 - 0.05;
                        match widow_predicted_blaster_dir(host, actor, e, start, f, offset, host.body_yaw(actor)) {
                            // TS: `aim === null` fires nothing.
                            None => return out,
                            Some(dir) => (f, dir),
                        }
                    } else if (run01..=run08).contains(&frame) {
                        // Run band: TS passes `eye - start` unnormalized.
                        let f = 183 + (frame - run01).max(0) as usize;
                        let start = exec_start(host, actor, f);
                        (f, exec_sub(exec_eye(host, e), start))
                    } else {
                        let start = exec_start(host, actor, 165);
                        (165, exec_dir(start, exec_eye(host, e), host.velocity(e), 0.05))
                    }
                };
                let start = exec_start(host, actor, flash);
                if let Some(weapons) = slot.weapons.as_deref_mut() {
                    let _ = weapons.fire_blaster2(
                        content_actor(actor),
                        &exec_game(host),
                        start,
                        dir,
                        10.0 * mult,
                        1000.0,
                        effect,
                    );
                }
                out.shots.push(ShotPlan {
                    kind: "blaster2",
                    start,
                    direction: dir,
                    damage: 10.0 * mult,
                    speed: 1000.0,
                    effects: effect,
                    radius: 0.0,
                    radius_damage: 0.0,
                    kick: 0.0,
                    enemy: Some(e),
                });
            }
        }
        "widow_step" => {
            out.sound = Some("widow/bwstep3.wav");
        }
        "widow2_step" => {
            out.sound = Some("widow/bwstep1.wav");
        }
        // `widow_attack_blaster` / gaps: pause roll + torso frame.
        // TS: pause stamp; `setMove(attack_blaster)`; `nextFrame = torso()`.
        // Out-of-band `torso` instead sets the post-blaster side move,
        // clears manual steering and returns 0 (no frame redirect).
        "widow_attack_blaster" => {
            if let Some(m) = director.get_mut(actor) {
                m.pause_time = host.now() + 1.0 + 2.0 * host.random();
            }
            let angle = st
                .enemy
                .map(|e| widow_target_angle(host.body_yaw(actor), host.origin(actor), host.origin(e)))
                .unwrap_or(0.0);
            let (post, next_frame) = widow_torso(
                angle,
                bang("rogue-widow", "fired03", 62),
                bang("rogue-widow", "fired20", 79),
            );
            match post {
                Some(name) => {
                    if let Some(m) = director.get_mut(actor) {
                        m.manual_steering = false;
                        m.next_frame = 0;
                    }
                    out.next_move = Some(name);
                }
                None => {
                    out.next_move = Some("widow_move_attack_blaster");
                    out.next_frame = Some(next_frame);
                    if let Some(m) = director.get_mut(actor) {
                        m.next_frame = next_frame;
                    }
                }
            }
        }
        "widow_reattack_blaster" => {
            let mut fire = execute_widow_turret(director, actor, host, slot, st, "WidowBlaster");
            out.shots.append(&mut fire.shots);
            let move_name = st.move_name.clone();
            let post = move_name == "widow_move_attack_post_blaster_r"
                || move_name == "widow_move_attack_post_blaster_l";
            if !post && st.pause_time < host.now() {
                if let Some(m) = director.get_mut(actor) {
                    m.manual_steering = false;
                }
                out.next_move = Some("widow_move_attack_post_blaster");
            }
        }
        // `widow_attack_rail`: side chosen by the target angle
        // (`targetAngle`: `body.origin - enemy.origin` direction).
        "widow_attack_rail" => {
            let angle = st
                .enemy
                .map(|e| widow_target_angle(host.body_yaw(actor), host.origin(actor), host.origin(e)))
                .unwrap_or(0.0);
            out.next_move = Some(
                if angle < -15.0 {
                    "widow_move_attack_rail_l"
                } else if angle > 15.0 {
                    "widow_move_attack_rail_r"
                } else {
                    "widow_move_attack_rail"
                },
            );
        }
        "widow_start_rail" => {
            if let Some(m) = director.get_mut(actor) {
                m.manual_steering = true;
            }
        }
        "widow_rail_done" => {
            if let Some(m) = director.get_mut(actor) {
                m.manual_steering = false;
            }
        }
        // `WidowRail`: rail (50*mult, 100) host plan + touch cooldown.
        "WidowRail" => {
            let mult = 1.0;
            let flash = if st.move_name == "widow_move_attack_rail_l" {
                154
            } else if st.move_name == "widow_move_attack_rail_r" {
                155
            } else {
                150
            };
            let start = exec_start(host, actor, flash as usize);
            let dir = exec_normalize(exec_sub(st.last_sighting, start));
            out.shots.push(ShotPlan {
                kind: "rail",
                start,
                direction: dir,
                damage: 50.0 * mult,
                speed: 100.0,
                effects: 0,
                radius: 0.0,
                radius_damage: 0.0,
                kick: 0.0,
                enemy: st.enemy,
            });
            if let Some(m) = director.get_mut(actor) {
                m.timestamp = host.now() + 3.0;
            }
        }
        // `widow_attack_kick`: melee hit (host plan).
        "widow_attack_kick" => {
            if let Some(e) = st.enemy {
                let start = exec_start(host, actor, 0);
                let damage = 50.0 + (host.random() * 6.0).floor();
                let grounded = host.is_grounded(e);
                out.shots.push(ShotPlan {
                    kind: "hit",
                    start,
                    direction: [1.0, 0.0, 0.0],
                    damage,
                    speed: 0.0,
                    effects: 0,
                    radius: 0.0,
                    radius_damage: 0.0,
                    kick: if grounded { 500.0 } else { 250.0 },
                    enemy: Some(e),
                });
            }
        }
        "widow_start_spawn" => {
            if let Some(m) = director.get_mut(actor) {
                m.manual_steering = true;
            }
        }
        "widow_done_spawn" => {
            if let Some(m) = director.get_mut(actor) {
                m.manual_steering = false;
            }
        }
        // `widow_ready_spawn` / `widow_spawn_check`: blaster + summon.
        "widow_ready_spawn" | "widow_spawn_check" => {
            let grow = action == "widow_ready_spawn";
            let mut blast = execute_widow_turret(director, actor, host, slot, st, "WidowBlaster");
            out.shots.append(&mut blast.shots);
            let kids = director.widow_summon(actor, host, false, grow);
            out.summoned.extend(kids);
        }
        // `spawn_out_start` / `spawn_out_do`: teleport out (host).
        "spawn_out_start" | "spawn_out_do" => {
            out.sound = Some("misc/bwidowbeamout.wav");
            if action == "spawn_out_do" {
                if let Some(m) = director.get_mut(actor) {
                    m.dead = true;
                }
                out.note = Some("spawn_out: widow legs spawn is host-owned");
            }
        }
        // `Widow2Beam`: heat beam (10, 50) via the weapons trait.
        "Widow2Beam" => {
            if let Some(e) = st.enemy {
                let sp04 = bang("rogue-widow2", "spawn04", 0);
                let sp14 = bang("rogue-widow2", "spawn14", 10);
                let fb05 = bang("rogue-widow2", "fireb05", 0);
                let fb09 = bang("rogue-widow2", "fireb09", 4);
                let (flash, firing) = if (sp04..=sp14).contains(&frame) {
                    (200 + (frame - sp04) as usize, true)
                } else if (fb05..=fb09).contains(&frame) {
                    (195 + (frame - fb05) as usize, true)
                } else {
                    (195, false)
                };
                let _ = firing;
                let start = exec_start(host, actor, flash);
                let eye = exec_eye(host, e);
                let saved = if st.last_sighting == [0.0, 0.0, 0.0] {
                    eye
                } else {
                    st.last_sighting
                };
                let height = eye[2] - host.origin(e)[2];
                let dir = exec_normalize(exec_sub([saved[0], saved[1], saved[2] + height - 10.0], start));
                if let Some(weapons) = slot.weapons.as_deref_mut() {
                    let _ = weapons.fire_heat_beam(
                        content_actor(actor),
                        &exec_game(host),
                        start,
                        dir,
                        [0.0, 0.0, 0.0],
                        10.0,
                        50.0,
                    );
                }
                out.shots.push(ShotPlan {
                    kind: "heat_beam",
                    start,
                    direction: dir,
                    damage: 10.0,
                    speed: 0.0,
                    effects: 0,
                    radius: 0.0,
                    radius_damage: 0.0,
                    kick: 50.0,
                    enemy: Some(e),
                });
            }
        }
        "Widow2SaveBeam" | "Widow2SaveBeamTarget" | "Widow2StartSweep" => {
            if let Some(e) = st.enemy {
                let eye = exec_eye(host, e);
                if let Some(m) = director.get_mut(actor) {
                    m.last_sighting = eye;
                }
            }
        }
        "Widow2SaveDisruptLoc" => {
            if let Some(e) = st.enemy {
                let eye = exec_eye(host, e);
                if let Some(m) = director.get_mut(actor) {
                    m.saved_goal = Some(eye);
                }
            }
        }
        // `WidowDisrupt`: tracker (20, 500 locked / 1200 loose).
        "WidowDisrupt" => {
            if let Some(e) = st.enemy {
                let start = exec_start(host, actor, 148);
                let locked = st
                    .saved_goal
                    .map(|g| exec_len(exec_sub(g, host.origin(e))) < 30.0)
                    .unwrap_or(false);
                let speed = if locked { 500.0 } else { 1200.0 };
                let dir = exec_dir(start, exec_eye(host, e), [0.0, 0.0, 0.0], 0.0);
                if let Some(weapons) = slot.weapons.as_deref_mut() {
                    let _ = weapons.fire_tracker(
                        content_actor(actor),
                        &exec_game(host),
                        start,
                        dir,
                        20.0,
                        speed,
                        if locked { Some(content_actor(e)) } else { None },
                    );
                }
                out.shots.push(ShotPlan {
                    kind: "tracker",
                    start,
                    direction: dir,
                    damage: 20.0,
                    speed,
                    effects: 0,
                    radius: 0.0,
                    radius_damage: 0.0,
                    kick: 0.0,
                    enemy: Some(e),
                });
            }
        }
        "widow2_attack_beam" => {
            out.next_move = Some("widow2_move_attack_beam");
        }
        "widow2_reattack_beam" => {
            let front = st
                .enemy
                .map(|e| exec_in_front(host.origin(actor), host.body_yaw(actor), exec_eye(host, e)))
                .unwrap_or(false);
            if let Some(m) = director.get_mut(actor) {
                m.manual_steering = false;
            }
            if front && host.random() <= 0.5 {
                let slots_left = crate::q2_widow::widow_slots_left(st.monster_slots, st.monster_used);
                out.next_move = Some(
                    if host.random() < 0.7 || slots_left < WIDOW_SPAWN_SLOTS {
                        "widow2_move_attack_beam"
                    } else {
                        "widow2_move_spawn"
                    },
                );
            } else {
                out.next_move = Some("widow2_move_attack_post_beam");
            }
        }
        "widow2_disrupt_reattack" => {
            if host.random() < 0.25 + 0.15 * st.skill as f64 {
                let f = missionpack_frame_index("rogue-widow2", "firea01").unwrap_or(0);
                if let Some(m) = director.get_mut(actor) {
                    m.next_frame = f;
                }
                out.next_frame = Some(f);
            }
        }
        // `Widow2Tongue`: parasite beam damage (host plan).
        "Widow2Tongue" => {
            if let Some(e) = st.enemy {
                let start = exec_start(host, actor, 0);
                let tr = host.trace_visible(start, host.origin(e), actor, 1 | 2 | 0x2000000 | 0x4000000);
                if tr.hit_actor == Some(e) || tr.fraction == 1.0 {
                    out.sound = Some("brain/brnatck3.wav");
                    out.shots.push(ShotPlan {
                        kind: "tongue",
                        start,
                        direction: exec_dir(start, host.origin(e), [0.0, 0.0, 0.0], 0.0),
                        damage: 2.0,
                        speed: 0.0,
                        effects: 0,
                        radius: 0.0,
                        radius_damage: 0.0,
                        kick: 0.0,
                        enemy: Some(e),
                    });
                }
            }
        }
        // `Widow2TonguePull`: drag the enemy toward the widow.
        "Widow2TonguePull" => {
            if let Some(e) = st.enemy {
                let origin = host.origin(actor);
                let enemy_origin = host.origin(e);
                let delta = exec_sub(origin, enemy_origin);
                if exec_len(delta) > 1e-9 {
                    let pull = exec_scale(exec_normalize(delta), 1000.0);
                    host.add_velocity(e, if host.is_player(e) {
                        pull
                    } else {
                        exec_add(host.velocity(e), pull)
                    });
                }
            }
        }
        "Widow2Crunch" => {
            if let Some(e) = st.enemy {
                let start = exec_start(host, actor, 0);
                let damage = 20.0 + (host.random() * 6.0).floor();
                let grounded = host.is_grounded(e);
                out.shots.push(ShotPlan {
                    kind: "hit",
                    start,
                    direction: exec_dir(start, host.origin(e), [0.0, 0.0, 0.0], 0.0),
                    damage,
                    speed: 0.0,
                    effects: 0,
                    radius: 0.0,
                    radius_damage: 0.0,
                    kick: if grounded { 500.0 } else { 250.0 },
                    enemy: Some(e),
                });
            }
        }
        "Widow2Toss" => {
            if let Some(m) = director.get_mut(actor) {
                m.timestamp = host.now() + 3.0;
            }
        }
        "widow2_ready_spawn" | "widow2_spawn_check" => {
            let grow = action == "widow2_ready_spawn";
            let mut beam = execute_widow_turret(director, actor, host, slot, st, "Widow2Beam");
            out.shots.append(&mut beam.shots);
            let kids = director.widow_summon(actor, host, true, grow);
            out.summoned.extend(kids);
        }
        "widow2_start_searching" => {
            host.set_count(actor, 0);
            if let Some(m) = director.get_mut(actor) {
                m.search_time = 0.0;
            }
        }
        // `widow2_keep_searching`: the entity count lives on the host;
        // the live counter rides `search_time` (unused on the search-
        // death path) until the host entity is removed.
        "widow2_keep_searching" => {
            let count = director.get(actor).map(|m| m.search_time).unwrap_or(0.0) as i32;
            if count <= 2 {
                out.next_move = Some("widow2_move_dead");
                out.next_frame = Some(missionpack_frame_index("rogue-widow2", "dthsrh01").unwrap_or(0));
                host.set_count(actor, count + 1);
                if let Some(m) = director.get_mut(actor) {
                    m.search_time = (count + 1) as f64;
                }
            } else {
                out.next_move = Some("widow2_move_really_dead");
            }
        }
        "widow2_finaldeath" => {
            host.set_can_damage(actor, true);
            out.note = Some("finaldeath: bounds/motion are host-owned");
        }
        "WidowExplosion1" | "WidowExplosion2" | "WidowExplosion3" | "WidowExplosion4"
        | "WidowExplosion5" | "WidowExplosion6" | "WidowExplosion7"
        | "WidowExplosionLeg" | "WidowExplode" => {
            if action == "WidowExplode" {
                if let Some(m) = director.get_mut(actor) {
                    m.dead = true;
                }
            }
            out.note = Some("widow explosion debris is host-owned");
        }
        // `TurretAim`: report the clamped pitch/yaw to the host body.
        "TurretAim" => {
            if st.enemy.is_none() {
                let _ = director.find_target(actor, host);
            }
            if let Some((pitch, yaw)) = director.turret_aim(actor, host) {
                let _ = pitch;
                if let Some(m) = director.get_mut(actor) {
                    m.ideal_yaw = yaw;
                }
            }
        }
        // `TurretFire` / `TurretFireBlind`.
        "TurretFire" | "TurretFireBlind" => {
            let blind = action == "TurretFireBlind";
            let ep = director.turret_fire_end(actor, host);
            let end = match ep {
                Some(v) => v,
                None => {
                    if let Some(e) = st.enemy {
                        exec_eye(host, e)
                    } else {
                        host.origin(actor)
                    }
                }
            };
            if let Some(e) = st.enemy {
                let start = host.origin(actor);
                let distance = exec_len(exec_sub(end, start));
                // Rocket close-range gate (`turret.ts` `fire`): blind
                // traces are null, so only direct shots check it.
                let rocket_ok = if blind {
                    true
                } else {
                    let tr = host.trace_visible(start, end, actor, 1 | 2 | 8 | 16);
                    distance * tr.fraction > 72.0
                };
                if !blind && !exec_visible(host, actor, e, start, end) {
                    // LOS lost: hold.
                } else if (st.spawnflags & 8) != 0 {
                    let speed = crate::q2_missionpack_live_ai::turret_rocket_speed(
                        (st.spawnflags & 32) != 0,
                        st.skill,
                        host.random(),
                    );
                    let dir = exec_dir(start, end, [0.0, 0.0, 0.0], 0.0);
                    if let Some(ballistics) = slot.ballistics {
                        let _ = ballistics.fire_blaster(
                            content_actor(actor),
                            &exec_game(host),
                            start,
                            dir,
                            20.0,
                            if blind { 1000.0 } else { speed },
                            8,
                            false,
                            0,
                        );
                    }
                    out.shots.push(ShotPlan {
                        kind: "blaster",
                        start,
                        direction: dir,
                        damage: 20.0,
                        speed: if blind { 1000.0 } else { speed },
                        effects: 8,
                        radius: 0.0,
                        radius_damage: 0.0,
                        kick: 0.0,
                        enemy: Some(e),
                    });
                } else if !blind && (st.spawnflags & 16) != 0 {
                    let dir = exec_dir(start, end, [0.0, 0.0, 0.0], 0.0);
                    out.shots.push(ShotPlan {
                        kind: "bullet",
                        start,
                        direction: dir,
                        damage: 4.0,
                        speed: 300.0,
                        effects: 0,
                        radius: 0.0,
                        radius_damage: 500.0,
                        kick: 0.0,
                        enemy: Some(e),
                    });
                } else if (st.spawnflags & 32) != 0 && rocket_ok {
                    let speed = crate::q2_missionpack_live_ai::turret_rocket_speed(
                        true,
                        st.skill,
                        host.random(),
                    );
                    let dir = exec_dir(start, end, [0.0, 0.0, 0.0], 0.0);
                    if let Some(ballistics) = slot.ballistics {
                        let _ = ballistics.fire_rocket(
                            content_actor(actor),
                            &exec_game(host),
                            start,
                            dir,
                            50.0,
                            speed,
                            70.0,
                            50.0,
                        );
                    }
                    out.shots.push(ShotPlan {
                        kind: "rocket",
                        start,
                        direction: dir,
                        damage: 50.0,
                        speed,
                        effects: 0,
                        radius: 70.0,
                        radius_damage: 50.0,
                        kick: 0.0,
                        enemy: Some(e),
                    });
                }
            }
        }
        _ => {
            out.note = Some("widow/turret remainder");
        }
    }
    out
}

/// The fixbot/medic/gekk/stalker/flyer/hover frame-action executor
/// (`fixbot.ts` / `medic.ts` / `gekk.ts` / `stalker.ts` /
/// `flyer.ts` / `hover.ts`). Blaster shots fire through the ballistics
/// or weapons seams; heal/weld/revive/loogie plans go to the host.
fn execute_support_fly<'a>(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
    slot: &mut DirectorWeaponsSlot<'a>,
    st: &ExecState,
    action: &str,
) -> ActionOutcome {
    let mut out = ActionOutcome::default();
    let frame = st.frame;
    let bang = |table: &str, name: &str, fallback: i32| {
        missionpack_frame_index(table, name).unwrap_or(fallback)
    };
    match action {
        // `fixbot_fire_blaster`: run if unseen; blaster (15, 1000, 8).
        "fixbot_fire_blaster" => {
            let patient = st.enemy.or(st.move_target);
            let visible = patient
                .map(|e| exec_visible(host, actor, e, host.origin(actor), host.origin(e)))
                .unwrap_or(false);
            if !visible {
                out.next_move = Some("fixbot_move_run");
            }
            if let Some(e) = patient {
                let start = exec_start(host, actor, 58);
                let dir = exec_dir(start, exec_eye(host, e), host.velocity(e), 0.0);
                if let Some(weapons) = slot.weapons.as_deref_mut() {
                    let _ = weapons.fire_blaster2(
                        content_actor(actor),
                        &exec_game(host),
                        start,
                        dir,
                        15.0,
                        1000.0,
                        8,
                    );
                }
                out.shots.push(ShotPlan {
                    kind: "blaster2",
                    start,
                    direction: dir,
                    damage: 15.0,
                    speed: 1000.0,
                    effects: 8,
                    radius: 0.0,
                    radius_damage: 0.0,
                    kick: 0.0,
                    enemy: Some(e),
                });
            }
        }
        // `fixbot_fire_laser`: revive the patient or stand.
        "fixbot_fire_laser" => {
            let patient = st.enemy.or(st.move_target);
            if let Some(p) = patient {
                let hp = host.health(p);
                let gib = director
                    .get(p)
                    .map(|m| m.gib_health)
                    .unwrap_or(0.0);
                if hp <= gib {
                    if let Some(m) = director.get_mut(actor) {
                        m.medic = false;
                    }
                    out.next_move = Some("fixbot_move_stand");
                } else {
                    out.sound = Some("misc/lasfly.wav");
                    if director.get(p).is_some() {
                        let class = host.classname(p);
                        let origin = host.origin(p);
                        let flags = host.spawnflags(p);
                        let _ = director.respawn(host, p, &class, origin, flags);
                        if let Some(m) = director.get_mut(actor) {
                            m.medic = false;
                        }
                        out.next_move = Some("fixbot_move_stand");
                    } else {
                        out.shots.push(ShotPlan {
                            kind: "revive",
                            start: host.origin(actor),
                            direction: [1.0, 0.0, 0.0],
                            damage: 0.0,
                            speed: 0.0,
                            effects: 0,
                            radius: 0.0,
                            radius_damage: 0.0,
                            kick: 0.0,
                            enemy: Some(p),
                        });
                    }
                }
            }
        }
        "fixbot_fire_welder" => {
            if st.enemy.is_some() {
                let start = project_flash(host.origin(actor), host.body_yaw(actor), [24.0, -0.8, -10.0]);
                out.shots.push(ShotPlan {
                    kind: "weld",
                    start,
                    direction: [1.0, 0.0, 0.0],
                    damage: 0.0,
                    speed: 0.0,
                    effects: 0,
                    radius: 0.0,
                    radius_damage: 0.0,
                    kick: 0.0,
                    enemy: st.enemy,
                });
                if host.random() > 0.8 {
                    let r = host.random();
                    out.sound = Some(if r < 0.33 {
                        "misc/welder1.wav"
                    } else if r < 0.66 {
                        "misc/welder2.wav"
                    } else {
                        "misc/welder3.wav"
                    });
                }
            }
        }
        // `weldstate`: start -> weld; middle -> heal or end.
        "weldstate" => {
            let s10 = bang("xatrix-fixbot", "weldstart_10", -1);
            let m07 = bang("xatrix-fixbot", "weldmiddle_07", -1);
            if frame == s10 {
                out.next_move = Some("fixbot_move_weld");
            } else if frame == m07 {
                if let Some(g) = st.move_target.or(st.enemy) {
                    let hp = host.health(g);
                    if hp < 0.0 {
                        out.next_move = Some("fixbot_move_weld_end");
                    } else {
                        out.shots.push(ShotPlan {
                            kind: "weld",
                            start: host.origin(g),
                            direction: [0.0, 0.0, 1.0],
                            damage: -10.0,
                            speed: 0.0,
                            effects: 0,
                            radius: 0.0,
                            radius_damage: 0.0,
                            kick: 0.0,
                            enemy: Some(g),
                        });
                    }
                }
            } else {
                out.next_move = Some("fixbot_move_stand");
            }
        }
        "use_scanner" => {
            if st.move_target.is_none() {
                let origin = host.origin(actor);
                let mut best: Option<u32> = None;
                let mut best_hp = 0.0;
                for a in host.nearby(origin, 1024.0) {
                    if host.classname(a) != "object_repair" {
                        continue;
                    }
                    let hp = host.health(a);
                    if hp < 100.0 {
                        continue;
                    }
                    if !exec_visible(host, actor, a, origin, host.origin(a)) {
                        continue;
                    }
                    if hp > best_hp {
                        best_hp = hp;
                        best = Some(a);
                    }
                }
                if let Some(b) = best {
                    if let Some(m) = director.get_mut(actor) {
                        m.move_target = Some(b);
                        m.enemy = Some(b);
                    }
                    let d = exec_len(exec_sub(host.origin(b), origin));
                    if d < 32.0 {
                        out.next_move = Some("fixbot_move_weld_start");
                    }
                }
            }
        }
        // `medic_fire_blaster`: frame effects; commander blaster2.
        "medic_fire_blaster" => {
            if let Some(e) = st.enemy {
                let start = exec_start(host, actor, 60);
                let dir = exec_dir(start, exec_eye(host, e), [0.0, 0.0, 0.0], 0.0);
                let effects = medic_effects(frame);
                let enemy_tesla = {
                    let c = host.classname(e);
                    c == "tesla" || c == "tesla_mine"
                };
                let damage = if enemy_tesla { 3.0 } else { 2.0 };
                let commander = st.mass > 400.0;
                if commander {
                    if let Some(weapons) = slot.weapons.as_deref_mut() {
                        let _ = weapons.fire_blaster2(
                            content_actor(actor),
                            &exec_game(host),
                            start,
                            dir,
                            damage,
                            1000.0,
                            effects,
                        );
                    }
                    out.shots.push(ShotPlan {
                        kind: "blaster2",
                        start,
                        direction: dir,
                        damage,
                        speed: 1000.0,
                        effects,
                        radius: 0.0,
                        radius_damage: 0.0,
                        kick: 0.0,
                        enemy: Some(e),
                    });
                } else {
                    out.shots.push(ShotPlan {
                        kind: "blaster",
                        start,
                        direction: dir,
                        damage,
                        speed: 1000.0,
                        effects,
                        radius: 0.0,
                        radius_damage: 0.0,
                        kick: 0.0,
                        enemy: Some(e),
                    });
                }
            }
        }
        "medic_continue" => {
            let visible = st
                .enemy
                .map(|e| exec_visible(host, actor, e, host.origin(actor), exec_eye(host, e)))
                .unwrap_or(false);
            if visible && host.random() <= 0.95 {
                out.next_move = Some("medic_move_attackHyperBlaster");
            }
        }
        "medic_hook_launch" => {
            out.sound = Some(if st.mass == 400.0 {
                "medic/medatck2.wav"
            } else {
                "medic_commander/medatck2c.wav"
            });
        }
        "medic_hook_retract" => {
            out.sound = Some(if st.mass == 400.0 {
                "medic/medatck5.wav"
            } else {
                "medic_commander/medatck5a.wav"
            });
            if let Some(m) = director.get_mut(actor) {
                m.medic = false;
                if let Some(old) = m.old_enemy {
                    m.enemy = Some(old);
                }
            }
        }
        // `medic_cable_attack`: abort leaves, else a cable plan.
        "medic_cable_attack" => {
            if let Some(e) = st.enemy {
                let start = exec_start(host, actor, 0);
                let tr = host.trace_visible(start, host.origin(e), actor, 3);
                let healed = host.health(e) > 0.0;
                if healed || tr.fraction != 1.0 {
                    out.next_move = Some("medic_move_run");
                } else {
                    out.shots.push(ShotPlan {
                        kind: "cable",
                        start,
                        direction: exec_dir(start, host.origin(e), [0.0, 0.0, 0.0], 0.0),
                        damage: 0.0,
                        speed: 0.0,
                        effects: 0,
                        radius: 0.0,
                        radius_damage: 0.0,
                        kick: 0.0,
                        enemy: Some(e),
                    });
                }
            }
        }
        "medic_start_spawn" => {
            out.sound = Some("medic_commander/monsterspawn1.wav");
            let f = missionpack_frame_index("rogue-medic", "attack48").unwrap_or(0);
            if let Some(m) = director.get_mut(actor) {
                m.next_frame = f;
            }
            out.next_frame = Some(f);
        }
        "medic_determine_spawn" => {
            let lucky = host.random();
            let strength = medic_summon_strength(st.skill, lucky);
            let _ = strength;
            let positions = [
                [80.0, 0.0, 0.0],
                [40.0, 60.0, 0.0],
                [40.0, -60.0, 0.0],
                [0.0, 80.0, 0.0],
                [0.0, -80.0, 0.0],
            ];
            let origin = host.origin(actor);
            let yaw = host.body_yaw(actor);
            let mut success = false;
            for pos in positions {
                let mut point = project_flash(origin, yaw, pos);
                point[2] += 10.0;
                let bounds = medic_reinforcement_bounds(0);
                if crate::q2_monster_director::check_rogue_ground_spawn_point(host, point, bounds, 256.0, -1.0) {
                    success = true;
                    break;
                }
            }
            out.next_frame = Some(if success {
                missionpack_frame_index("rogue-medic", "attack48").unwrap_or(0)
            } else {
                missionpack_frame_index("rogue-medic", "attack53").unwrap_or(0)
            });
            if let Some(m) = director.get_mut(actor) {
                if let Some(f) = out.next_frame {
                    m.next_frame = f;
                }
            }
        }
        // `medic_finish_spawn`: reinforce through the host spawn seam.
        "medic_finish_spawn" => {
            let lucky = host.random();
            let strength = medic_summon_strength(st.skill, lucky);
            let count = medic_reinforcement_count(strength);
            let positions = [
                [80.0, 0.0, 0.0],
                [40.0, 60.0, 0.0],
                [40.0, -60.0, 0.0],
                [0.0, 80.0, 0.0],
                [0.0, -80.0, 0.0],
            ];
            let origin = host.origin(actor);
            let yaw = host.body_yaw(actor);
            let rerelease = host.edition_rerelease();
            for i in 0..count.max(0) {
                let index = (strength - i - (i % 2)).max(0) as usize;
                let pos = positions[(i as usize) % positions.len()];
                let bounds = medic_reinforcement_bounds(index.min(6));
                let mut point = project_flash(origin, yaw, pos);
                point[2] += 10.0;
                let Some(spawn) =
                    crate::q2_monster_director::find_rogue_spawn_point(host, point, bounds, 32.0, rerelease)
                else {
                    continue;
                };
                let classname = MEDIC_REINFORCEMENTS[index.min(MEDIC_REINFORCEMENTS.len() - 1)];
                if let Some(child) = host.summon_monster(actor, classname, spawn, yaw) {
                    let _ = director.spawn_summoned(host, child, classname, spawn, 0);
                    if let Some(m) = director.get_mut(actor) {
                        m.monster_slots -= 1;
                    }
                    out.summoned.push(child);
                }
            }
        }
        // Gekk `search`: sound + regen plan.
        "gekk_search" => {
            out.sound = search_dispatch(&st.classname, st.spawnflags, host.random(), st.mass);
            let hp = (st.health + 10.0 + 10.0 * host.random()).min(st.max_health).trunc();
            out.shots.push(ShotPlan {
                kind: "heal",
                start: host.origin(actor),
                direction: [0.0, 0.0, 1.0],
                damage: hp,
                speed: 0.0,
                effects: 0,
                radius: 0.0,
                radius_damage: 0.0,
                kick: 0.0,
                enemy: None,
            });
        }
        // Gekk bite / hits (host plans; sound by melee reach).
        "gekk_bite" => {
            out.shots.push(ShotPlan {
                kind: "hit",
                start: host.origin(actor),
                direction: [1.0, 0.0, 0.0],
                damage: 5.0,
                speed: 0.0,
                effects: 0,
                radius: 0.0,
                radius_damage: 0.0,
                kick: 0.0,
                enemy: st.enemy,
            });
        }
        "gekk_hit_left" | "gekk_hit_right" => {
            let right = action == "gekk_hit_right";
            let damage = 15.0 + (host.random() * 5.0).floor();
            let bounds = host.bounds(actor);
            let offset = [80.0, if right { bounds.1[1] } else { bounds.0[1] }, 8.0];
            let start = exec_add(host.origin(actor), offset);
            let connected = st
                .enemy
                .map(|e| exec_visible(host, actor, e, start, host.origin(e)))
                .unwrap_or(false);
            out.sound = Some(if connected {
                if right {
                    "gek/gk_atck3.wav"
                } else {
                    "gek/gk_atck2.wav"
                }
            } else {
                "gek/gk_atck1.wav"
            });
            out.shots.push(ShotPlan {
                kind: "hit",
                start,
                direction: [1.0, 0.0, 0.0],
                damage,
                speed: 0.0,
                effects: 0,
                radius: 0.0,
                radius_damage: 0.0,
                kick: 100.0,
                enemy: st.enemy,
            });
        }
        // `loogie`: projectile plan (no trait seam).
        "loogie" => {
            if let Some(e) = st.enemy {
                let eye = exec_eye(host, e);
                let start = exec_add(
                    project_flash(host.origin(actor), host.body_yaw(actor), [-18.0, -0.8, 24.0]),
                    [0.0, 0.0, 2.0],
                );
                out.shots.push(ShotPlan {
                    kind: "loogie",
                    start,
                    direction: exec_normalize(exec_sub(eye, start)),
                    damage: 5.0,
                    speed: 550.0,
                    effects: 0,
                    radius: 0.0,
                    radius_damage: 0.0,
                    kick: 0.0,
                    enemy: Some(e),
                });
            }
        }
        "reloogie" => {
            if host.random() > 0.8 && host.health(actor) < st.max_health {
                out.next_move = Some("gekk_move_idle2");
            } else if let Some(e) = st.enemy {
                let distance = exec_len(exec_sub(host.origin(e), host.origin(actor)));
                if host.health(e) >= 0.0 && host.random() > 0.7 && (80.0..500.0).contains(&distance) {
                    out.next_move = Some("gekk_move_spit");
                }
            }
        }
        "gekk_check_refire" => {
            if let Some(e) = st.enemy {
                let distance = exec_len(exec_sub(host.origin(e), host.origin(actor)));
                if host.random() < st.skill as f64 * 0.1 && distance < 80.0 {
                    let c3 = missionpack_frame_index("xatrix-gekk", "clawatk3_09").unwrap_or(-1);
                    let c5 = missionpack_frame_index("xatrix-gekk", "clawatk5_09").unwrap_or(-1);
                    if frame == c3 {
                        out.next_move = Some("gekk_move_attack2");
                    } else if frame == c5 {
                        out.next_move = Some("gekk_move_attack1");
                    }
                }
            }
        }
        // Gekk jump launch (`launch`): host velocity seam.
        "gekk_jump_up" => {
            let (f, _) = exec_yaw_vectors(host.body_yaw(actor));
            host.add_velocity(actor, exec_add(exec_scale(f, 200.0), [0.0, 0.0, 450.0]));
        }
        "gekk_jump_down" => {
            let (f, _) = exec_yaw_vectors(host.body_yaw(actor));
            host.add_velocity(actor, exec_add(exec_scale(f, 100.0), [0.0, 0.0, 300.0]));
        }
        "gekk_jump_wait_land" => {
            let grounded = host.is_grounded(actor);
            if let Some(m) = director.get_mut(actor) {
                m.next_frame = m.frame + if grounded { 1 } else { 0 };
            }
        }
        // `stalker_heal`: director heal tick.
        "stalker_heal" => {
            let _ = director.stalker_heal(actor, host);
        }
        "stalker_swing_attack" => {
            let a08 = bang("rogue-stalker", "attack08", -1);
            out.sound = Some(if frame < a08 {
                "stalker/melee2.wav"
            } else {
                "stalker/melee1.wav"
            });
        }
        // `stalker_shoot_attack`: blaster2 with the lead gate.
        "stalker_shoot_attack" | "stalker_shoot_attack2" => {
            if let Some(e) = st.enemy {
                let origin = host.origin(actor);
                if host.is_grounded(actor) && host.random() < 0.33 {
                    let distance = exec_len(exec_sub(host.origin(e), origin));
                    if distance > 256.0 || host.random() < 0.5 {
                        // Pounce: velocity ladder along the director angles.
                        let dest = host.origin(e);
                        let delta = exec_sub(dest, origin);
                        let angles = delta[1].atan2(delta[0]).to_degrees();
                        if angles.abs() <= 45.0 && exec_len(delta) <= 450.0 {
                            let mut velocity = 400.1;
                            let mut found = false;
                            while velocity <= 800.0 {
                                let (f, _u) = crate::q2_monster_director::stalker_jump_angles(
                                    origin, dest, velocity,
                                );
                                if !f.is_nan() {
                                    let (forward, _) = exec_yaw_vectors(angles);
                                    host.add_velocity(
                                        actor,
                                        exec_add(exec_scale(forward, velocity * f.cos()), [0.0, 0.0, velocity * f.sin()]),
                                    );
                                    found = true;
                                    break;
                                }
                                velocity += 200.0;
                            }
                            if !found {
                                // No ladder solution: fall through to the shot.
                            }
                        }
                    } else {
                        let _ = director.stalker_jump_straight_up(actor, host);
                    }
                }
                let start = project_flash(origin, host.body_yaw(actor), [24.0, 0.0, 6.0]);
                let lead = host.random() < stalker_lead_chance(st.skill);
                let end = exec_eye(host, e);
                let end = if lead {
                    exec_add(end, exec_scale(host.velocity(e), exec_len(exec_sub(end, start)) / 1000.0))
                } else {
                    end
                };
                if exec_visible(host, actor, e, start, end) {
                    let dir = exec_normalize(exec_sub(end, start));
                    if let Some(weapons) = slot.weapons.as_deref_mut() {
                        let _ = weapons.fire_blaster2(
                            content_actor(actor),
                            &exec_game(host),
                            start,
                            dir,
                            15.0,
                            800.0,
                            8,
                        );
                    }
                    out.shots.push(ShotPlan {
                        kind: "blaster2",
                        start,
                        direction: dir,
                        damage: 15.0,
                        speed: 800.0,
                        effects: 8,
                        radius: 0.0,
                        radius_damage: 0.0,
                        kick: 0.0,
                        enemy: Some(e),
                    });
                }
            }
        }
        "stalker_jump_straightup" => {
            let _ = director.stalker_jump_straight_up(actor, host);
        }
        "stalker_jump_up" => {
            director.stalker_jump_impulse(actor, 200.0, 450.0, host);
        }
        "stalker_jump_down" => {
            director.stalker_jump_impulse(actor, 100.0, 300.0, host);
        }
        "stalker_jump_wait_land" => {
            let grounded = host.is_grounded(actor);
            if let Some(m) = director.get_mut(actor) {
                m.next_frame = m.frame + if grounded { 1 } else { 0 };
            }
        }
        "stalker_idle_noise" => {
            out.sound = Some("stalker/idle.wav");
        }
        // Base flyer blaster fire (`fireBlaster` 1/1000) via ballistics.
        "flyer_fireright" | "flyer_fireleft" => {
            if let Some(e) = st.enemy {
                let start = exec_start(host, actor, 62);
                let dir = exec_dir(start, exec_eye(host, e), host.velocity(e), 0.0);
                out.shots.push(ShotPlan {
                    kind: "blaster",
                    start,
                    direction: dir,
                    damage: 1.0,
                    speed: 1000.0,
                    effects: 0,
                    radius: 0.0,
                    radius_damage: 0.0,
                    kick: 0.0,
                    enemy: Some(e),
                });
            }
        }
        "flyer_slash_left" | "flyer_slash_right" => {
            let right = action == "flyer_slash_right";
            let bounds = host.bounds(actor);
            let offset = [80.0, if right { bounds.1[1] } else { bounds.0[1] }, 0.0];
            let start = exec_add(host.origin(actor), offset);
            out.sound = Some("flyer/flyatck2.wav");
            out.shots.push(ShotPlan {
                kind: "hit",
                start,
                direction: [1.0, 0.0, 0.0],
                damage: 5.0,
                speed: 0.0,
                effects: 0,
                radius: 0.0,
                radius_damage: 0.0,
                kick: 0.0,
                enemy: st.enemy,
            });
        }
        "flyer_kamikaze_check" => {
            if let Some(e) = st.enemy {
                if host.health(e) <= 0.0 {
                    out.note = Some("kamikaze: enemy already dead");
                } else {
                    out.shots.push(ShotPlan {
                        kind: "kamikaze",
                        start: host.origin(actor),
                        direction: [1.0, 0.0, 0.0],
                        damage: 50.0,
                        speed: 0.0,
                        effects: 0,
                        radius: 50.0,
                        radius_damage: 50.0,
                        kick: 0.0,
                        enemy: Some(e),
                    });
                    if let Some(m) = director.get_mut(actor) {
                        m.dead = true;
                    }
                    out.sound = Some("flyer/flydeth1.wav");
                }
            }
        }
        "flyer_setstart" => {
            out.next_move = Some("flyer_move_start");
            if let Some(m) = director.get_mut(actor) {
                let def = crate::q2_monster_director::resolve_move_def(
                    &st.classname,
                    &st.kind,
                    "flyer_move_run",
                    host.edition_rerelease(),
                );
                m.next_move = Some(def);
            }
        }
        "flyer_nextmove" => {
            out.next_move = Some("flyer_move_run");
        }
        // `hover_fire_blaster`: blaster / daedalus blaster2.
        "hover_fire_blaster" => {
            if let Some(e) = st.enemy {
                let start = exec_start(host, actor, 62);
                let dir = exec_dir(start, exec_eye(host, e), host.velocity(e), 0.0);
                let daedalus = st.mass >= 200.0;
                let effect = if frame == missionpack_frame_index("rogue-hover", "attak104").unwrap_or(-1) {
                    64
                } else {
                    0
                };
                if daedalus {
                    if let Some(weapons) = slot.weapons.as_deref_mut() {
                        let _ = weapons.fire_blaster2(
                            content_actor(actor),
                            &exec_game(host),
                            start,
                            dir,
                            1.0,
                            1000.0,
                            8,
                        );
                    }
                    out.shots.push(ShotPlan {
                        kind: "blaster2",
                        start,
                        direction: dir,
                        damage: 1.0,
                        speed: 1000.0,
                        effects: 8,
                        radius: 0.0,
                        radius_damage: 0.0,
                        kick: 0.0,
                        enemy: Some(e),
                    });
                } else {
                    out.shots.push(ShotPlan {
                        kind: "blaster",
                        start,
                        direction: dir,
                        damage: 1.0,
                        speed: 1000.0,
                        effects: effect,
                        radius: 0.0,
                        radius_damage: 0.0,
                        kick: 0.0,
                        enemy: Some(e),
                    });
                }
            }
        }
        "hover_reattack" => {
            let alive = st.enemy.map(|e| host.health(e) > 0.0).unwrap_or(false);
            let visible = st
                .enemy
                .map(|e| exec_visible(host, actor, e, host.origin(actor), exec_eye(host, e)))
                .unwrap_or(false);
            if alive && visible && host.random() <= 0.6 {
                let lane = director.get(actor).map(|m| m.attack_state).unwrap_or(AttackState::Straight);
                out.next_move = match lane {
                    AttackState::Straight => Some("hover_move_attack1"),
                    AttackState::Sliding => Some("hover_move_attack2"),
                    _ => Some("hover_move_end_attack"),
                };
            } else {
                out.next_move = Some("hover_move_end_attack");
            }
        }
        "hover_dying" | "hover_dead" => {
            out.note = Some("hover death is host-owned (deadthink/explode)");
        }
        "monster_done_dodge" => {
            director.finish_dodge(actor);
        }
        "monster_duck_down" => {
            director.monster_duck_down(actor, host);
        }
        "monster_duck_hold" => {
            director.monster_duck_hold(actor, host);
        }
        "monster_duck_up" => {
            director.monster_duck_up(actor, host);
        }
        "TreadSound2" => {
            out.sound = Some("bosstank/btkengn1.wav");
        }
        "BossExplode" | "BossExplode2" => {
            if let Some(m) = director.get_mut(actor) {
                m.dead = true;
            }
            out.note = Some("boss explosion is host-owned");
        }
        _ => {
            out.note = Some("missionpack frame action is host-owned");
        }
    }
    out
}

/// Execute one named frame action over the director + weapons traits.
/// Unknown or host-owned actions return a default outcome with a note;
/// the director is never given an invented move, shot, or spawn.
pub fn execute_action(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
    ballistics: &dyn MissionPackBallistics,
    weapons: &mut dyn Q2MissionPackMonsterWeapons,
    action: &str,
) -> ActionOutcome {
    let mut slot = DirectorWeaponsSlot::with_weapons(ballistics, weapons);
    execute_action_with_slot(director, actor, host, &mut slot, action)
}

/// Execute one named frame action through the optional weapons slot.
/// A `None` leg skips only the trait call; the shot is still recorded
/// as a `ShotPlan` and every director state write still applies.
pub fn execute_action_with_slot<'a>(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
    slot: &mut DirectorWeaponsSlot<'a>,
    action: &str,
) -> ActionOutcome {
    let Some(st) = exec_state(director, actor, host) else {
        return ActionOutcome::default();
    };
    let _ = &st;
    match st.classname.as_str() {
        "monster_boss5" | "monster_carrier" => {
            execute_carrier_boss5(director, actor, host, slot, &st, action)
        }
        "monster_widow" | "monster_widow2" | "monster_turret" => {
            execute_widow_turret(director, actor, host, slot, &st, action)
        }
        _ => execute_support_fly(director, actor, host, slot, &st, action),
    }
}

/// Execute a move's end callback (move-end callback == frame action).
pub fn execute_end(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
    ballistics: &dyn MissionPackBallistics,
    weapons: &mut dyn Q2MissionPackMonsterWeapons,
    end: &str,
) -> ActionOutcome {
    execute_action(director, actor, host, ballistics, weapons, end)
}

/// Execute a move's end callback through the optional weapons slot.
pub fn execute_end_with_slot<'a>(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
    slot: &mut DirectorWeaponsSlot<'a>,
    end: &str,
) -> ActionOutcome {
    execute_action_with_slot(director, actor, host, slot, end)
}

/// Execute every frame action of the monster's current move frame.
/// Outcomes keep the bulk contract: recorded, not applied. Use
/// [`director_think_frame_actions`] for the applying think path.
pub fn execute_current_frame(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
    ballistics: &dyn MissionPackBallistics,
    weapons: &mut dyn Q2MissionPackMonsterWeapons,
) -> Vec<ActionOutcome> {
    let mut slot = DirectorWeaponsSlot::with_weapons(ballistics, weapons);
    execute_current_frame_with_slot(director, actor, host, &mut slot)
}

/// Slot version of [`execute_current_frame`] (no move/frame applying).
pub fn execute_current_frame_with_slot<'a>(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
    slot: &mut DirectorWeaponsSlot<'a>,
) -> Vec<ActionOutcome> {
    let Some(st) = exec_state(director, actor, host) else {
        return Vec::new();
    };
    if !is_exec_species(&st.classname) {
        return Vec::new();
    }
    let actions = frame_actions(&st.classname, &st.move_name, st.frame);
    actions
        .into_iter()
        .map(|a| execute_action_with_slot(director, actor, host, slot, a))
        .collect()
}

/// Apply one action outcome's move/frame to the director (`setMove` +
/// `nextFrame`, TS `dispatch` effects). Idempotent: safe to replay the
/// outcomes returned by the bulk executors.
pub fn apply_outcome_next(director: &mut Q2MonsterDirector, actor: u32, outcome: &ActionOutcome) {
    if let Some(name) = outcome.next_move {
        director.set_move(actor, name);
    }
    if let Some(frame) = outcome.next_frame {
        if let Some(m) = director.get_mut(actor) {
            m.next_frame = frame;
        }
    }
}

/// Director think-path frame execution (TS `index.ts` `think` ->
/// `moveFrame` action loop). Call after the director's think/step for
/// the actor, with the slot holding the weapons objects when the host
/// has them (else `DirectorWeaponsSlot::default()`). Dispatches the
/// move end callback when the cursor sits at the last frame, then
/// every `Action::Name` of the current frame in order, applying each
/// outcome's move/frame immediately (TS dispatch order). Returns the
/// executed outcomes; an unknown/non-exec species yields none.
pub fn director_think_frame_actions<'a>(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
    slot: &mut DirectorWeaponsSlot<'a>,
) -> Vec<ActionOutcome> {
    let mut outcomes = Vec::new();
    let Some(before) = exec_state(director, actor, host) else {
        return outcomes;
    };
    if !is_exec_species(&before.classname) {
        return outcomes;
    }
    // End callback first when the cursor sits at the last frame
    // (`moveFrame`: `frame == lastFrame && end != null` -> dispatch).
    let end_callback = director
        .get(actor)
        .and_then(|m| {
            if m.frame == m.current_move.last_frame {
                m.current_move.end_callback.clone()
            } else {
                None
            }
        });
    if let Some(end) = end_callback {
        let outcome = execute_end_with_slot(director, actor, host, slot, &end);
        apply_outcome_next(director, actor, &outcome);
        outcomes.push(outcome);
    }
    // Then the current frame's actions, applied in dispatch order.
    let Some(st) = exec_state(director, actor, host) else {
        return outcomes;
    };
    let actions = frame_actions(&st.classname, &st.move_name, st.frame);
    for action in actions {
        let outcome = execute_action_with_slot(director, actor, host, slot, action);
        apply_outcome_next(director, actor, &outcome);
        outcomes.push(outcome);
    }
    outcomes
}

// ---------------------------------------------------------------------------
// Rogue pain round-trip (medic / hover / flyer `pain` gates).
// ---------------------------------------------------------------------------

/// Full rogue `pain` gate for medic/hover/flyer (TS `medic.ts` /
/// `hover.ts` / `flyer.ts` + `flyer.ts` base pain), including the
/// pre-cooldown skin stamp (`health < max/2` runs before the
/// `painTime` guard in all three). The move/sound/clock come from
/// [`pain_dispatch`]; this wrapper restores the skin the gate sets
/// before an early return, so compute -> apply round-trips.
pub fn rogue_pain_roundtrip(
    classname: &str,
    damage: f64,
    random: f64,
    skill: i32,
    now: f64,
    pain_time: f64,
    mass: f64,
    medic: bool,
    health: f64,
    max_health: f64,
) -> PainEffect {
    let mut effect = pain_dispatch(
        classname,
        damage,
        random,
        skill,
        now,
        pain_time,
        0,
        false,
        medic,
        false,
        mass,
    );
    if health < max_health / 2.0 && effect.skin.is_none() {
        effect.skin = Some(match classname {
            "monster_medic" | "monster_medic_commander" if mass > 400.0 => 3,
            _ => 1,
        });
    }
    effect
}

/// Apply one [`PainEffect`] to the director + host (TS `pain` body
/// writes): pain clock, manual/hold clears, move, sound and skin,
/// plus the medic `finishDodge` / duck-up prefix (`medic.ts` pain:
/// `finishDodge(context)` then `if (state.ducked) rogueDuckUp`).
/// `rogueDuckUp`'s bounds restore has no host seam and stays
/// host-owned.
pub fn apply_pain_effect(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
    classname: &str,
    effect: &PainEffect,
) {
    if let Some(stamp) = effect.stamp_seconds {
        if let Some(m) = director.get_mut(actor) {
            m.pain_time = stamp;
        }
    }
    if effect.clear_manual {
        if let Some(m) = director.get_mut(actor) {
            m.manual_steering = false;
        }
    }
    if effect.clear_hold {
        if let Some(m) = director.get_mut(actor) {
            m.hold_frame = false;
        }
    }
    if classname == "monster_medic" || classname == "monster_medic_commander" {
        let was_ducked = director.get(actor).map(|m| m.ducked).unwrap_or(false);
        if let Some(m) = director.get_mut(actor) {
            m.dodging = false;
            if m.attack_state == AttackState::Sliding {
                m.attack_state = AttackState::Straight;
            }
        }
        if was_ducked {
            let now = host.now();
            if let Some(m) = director.get_mut(actor) {
                m.ducked = false;
                m.next_duck_time = now + 0.5;
            }
            // `rogueDuckUp`: `canTakeDamage = true` + bounds restore
            // (the bounds half stays host-owned).
            host.set_can_damage(actor, true);
        }
    }
    if let Some(name) = effect.move_name {
        director.set_move(actor, name);
    }
    if let Some(sound) = effect.sound {
        host.emit_sound(actor, sound);
    }
    if let Some(skin) = effect.skin {
        host.set_skin(actor, skin);
    }
}

/// Live rogue pain round-trip: read the actor's director state and
/// the host skill/clock, compute [`rogue_pain_roundtrip`], apply it
/// with [`apply_pain_effect`] and return the effect. Built for the
/// medic/hover/flyer family (the gekk/boss5-only `spawnflags`/`wet`
/// inputs default to off; other species route through
/// [`pain_dispatch`] + [`apply_pain_effect`] directly).
pub fn director_pain_roundtrip(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
    damage: f64,
) -> PainEffect {
    let (classname, mass, pain_time, medic, health, max_health) = match director.get(actor) {
        Some(m) => (m.classname.clone(), m.mass, m.pain_time, m.medic, m.health, m.max_health),
        None => return PainEffect::suppressed(),
    };
    let now = host.now();
    let skill = host.skill();
    let random = host.random();
    let effect = rogue_pain_roundtrip(
        &classname,
        damage,
        random,
        skill,
        now,
        pain_time,
        mass,
        medic,
        health,
        max_health,
    );
    apply_pain_effect(director, actor, host, &classname, &effect);
    effect
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod live_ai_tests {
    use super::*;

    #[test]
    fn gekk_state_machine() {
        assert!(!gekk_wet(1.0, true));
        assert!(gekk_wet(2.0, true));
        assert!(gekk_wet(1.0, false));
        assert!(!gekk_swims(true, GEKK_NOSWIM, true));
        assert!(gekk_swims(true, 0, true));
        assert_eq!(gekk_run(true, true), "gekk_move_swim_start");
        assert_eq!(gekk_run(false, true), "gekk_move_stand");
        assert_eq!(gekk_run(false, false), "gekk_move_run");
        assert_eq!(gekk_melee(true, 0.5), "gekk_move_attack");
        assert_eq!(gekk_melee(false, 0.9), "gekk_move_attack1");
        assert_eq!(gekk_melee(false, 0.2), "gekk_move_attack2");
        assert!(gekk_check_jump(0.0, 10.0, 0.0, 10.0, 150.0, 0.95));
        assert!(!gekk_check_jump(0.0, 10.0, 0.0, 10.0, 50.0, 0.95));
        assert_eq!(
            gekk_check_attack(50.0, false, false, false, true),
            Some("melee")
        );
        assert_eq!(
            gekk_check_attack(200.0, true, false, false, true),
            Some("missile")
        );
        assert_eq!(
            gekk_check_attack(200.0, false, true, false, true),
            Some("missile")
        );
        assert_eq!(gekk_check_attack(200.0, false, false, true, true), None);
        assert_eq!(gekk_check_attack(200.0, false, false, false, false), None);
        assert_eq!(gekk_classic_attack(true, false, 0.9, 200.0, 0.9), None);
        assert_eq!(gekk_classic_attack(false, true, 0.9, 200.0, 0.9), None);
        assert_eq!(
            gekk_classic_attack(false, false, 0.9, 200.0, 0.0),
            Some("gekk_move_spit")
        );
        assert_eq!(
            gekk_classic_attack(false, false, 0.2, 200.0, 0.2),
            Some("gekk_move_leapatk")
        );
        let (mv, hold) = gekk_rerelease_attack(true, true, 200.0, 0.5, 0, 0.5);
        assert_eq!(mv, None);
        let (mv, _) = gekk_rerelease_attack(false, false, 1000.0, 0.9, 0, 0.0);
        assert_eq!(mv, Some("gekk_move_spit"));
        let (mv, hold) = gekk_rerelease_attack(false, false, 1000.0, 0.2, 0, 0.0);
        assert_eq!(mv, Some("gekk_move_run_start"));
        assert_eq!(hold, Some(2.0));
        assert_eq!(gekk_dodge(1, 0.5, true, 0.5, 0.5), None);
        assert_eq!(gekk_dodge(0, 0.1, false, 0.9, 0.5), Some("gekk_move_lduck"));
        assert_eq!(
            gekk_dodge(1, 0.1, false, 0.9, 0.9),
            Some(if true {
                "gekk_move_lduck"
            } else {
                "gekk_move_rduck"
            })
        );
        assert_eq!(gekk_death_move(true, 0.5), "gekk_move_wdeath");
        assert_eq!(gekk_death_move(false, 0.9), "gekk_move_death1");
        assert_eq!(gekk_acid_scale(10.0), 0.7);
        assert_eq!(gekk_loot_scale(true), 0.5);
        assert_eq!(gekk_swim_half(true), 18.0);
        assert_eq!(gekk_swim_half(false), 24.0);
        assert_eq!(gekk_regen(100.0, 125.0, 0.5), 115.0);
        assert_eq!(FL_SWIM, 2);
        assert_eq!(RANGE_NEAR, 440.0);
        assert!((SWIM_EXIT - 0.7).abs() < 1e-9);
    }

    #[test]
    fn medic_carrier_stalker() {
        assert!(is_medic_commander(600.0));
        assert!(!is_medic_commander(400.0));
        assert_eq!(medic_slots(0), 3);
        assert_eq!(medic_slots(3), 6);
        assert_eq!(medic_reinforcement_bounds(6).0, [-32.0, -32.0, -24.0]);
        assert_eq!(medic_reinforcement_bounds(0).0, [-16.0, -16.0, -24.0]);
        assert_eq!(
            medic_attack_move(true, false, false, 3, 0.5, false, "straight"),
            "medic_move_attackCable"
        );
        assert_eq!(
            medic_attack_move(false, true, false, 5, 0.9, false, "straight"),
            "medic_move_callReinforcements"
        );
        assert_eq!(
            medic_attack_move(false, false, false, 3, 0.5, true, "straight"),
            "medic_move_callReinforcements"
        );
        assert_eq!(medic_pain_move(true, 20.0, 0.5), "medic_move_pain1");
        assert_eq!(medic_effects(185), 8);
        assert_eq!(medic_effects(198), 64);
        assert!(medic_dodge_eta(1.0));
        assert!(!medic_dodge_eta(0.05));
        assert_eq!(medic_summon_strength(1, 0.9), 3);
        assert_eq!(medic_reinforcement_count(0), 1);
        assert_eq!(carrier_max_health(1, false), 2000.0);
        assert_eq!(carrier_slots(0), 3);
        assert_eq!(carrier_slots(3), 9);
        assert_eq!(carrier_offspring(1.0, 0.0), "monster_kamikaze");
        assert_eq!(carrier_child_move(1.0, 0.0), Some("flyer_move_kamikaze"));
        assert_eq!(carrier_relation(0.5, 0.0), (true, false, false));
        assert_eq!(
            carrier_attack_move(false, true, false, false, false, 0.0, 3, 0.5, true),
            "carrier_move_spawn"
        );
        assert_eq!(
            carrier_attack_move(false, false, true, false, false, 100.0, 3, 0.9, true),
            "carrier_move_attack_rail"
        );
        assert_eq!(
            carrier_attack_move(false, false, true, false, false, 100.0, 3, 0.1, true),
            "carrier_move_attack_pre_mg"
        );
        assert_eq!(
            carrier_check_attack(50.0, false, false, false, 0.9, true, false),
            Some("missile")
        );
        assert_eq!(
            carrier_pain_move(50.0, 0.5, 1),
            Some("carrier_move_pain_heavy")
        );
        assert_eq!(
            carrier_pain_move(20.0, 0.3, 1),
            Some("carrier_move_pain_light")
        );
        assert_eq!(carrier_pain_move(5.0, 0.5, 1), None);
        assert_eq!(stalker_attack(0, 0.5, 0.5, false), ("straight", false));
        assert_eq!(stalker_attack(2, 0.99, 0.5, false), ("straight", false));
        assert_eq!(stalker_attack(2, 0.5, 0.3, false), ("sliding", true));
        assert_eq!(stalker_melee(0.2), "stalker_move_swing_l");
        assert_eq!(stalker_jump_impulse(true), (200.0, 450.0));
        assert!((stalker_lead_chance(1) - 0.3).abs() < 1e-9);
        assert!(stalker_blocked_pounce(true, 0.05));
        assert!(!stalker_blocked_pounce(true, 0.2));
        assert!(stalker_false_death_gate(20.0, 250.0, 0.1, 2));
        assert_eq!(stalker_heal(2), 2.0);
        assert_eq!(STALKER_POUNCE, 256.0);
    }

    #[test]
    fn widow_turret_fixbot_variants() {
        assert!(widow_run_attack(400.0, false, 0.3, false));
        assert!(!widow_run_attack(100.0, false, 0.3, false));
        assert_eq!(widow_attack_chance(true, 50.0), 0.4);
        assert!((widow_pain(50.0, 1) - 0.4).abs() < 1e-9);
        assert_eq!(
            widow_check_attack(200.0, 2, 0.5, false, false, false, false, 0.0, 0.0, 1),
            Some("missile")
        );
        assert_eq!(
            widow_check_attack(200.0, 2, 0.9, true, true, false, false, 0.0, 0.0, 1),
            Some("blind")
        );
        assert_eq!(
            widow_attack_move(
                "straight", false, 0, 200.0, false, 0.5, 0.5, 10.0, 0.0, 0.0, false, false, false
            ),
            "widow_move_attack_pre_rail"
        );
        assert_eq!(widow_kick_damage(0.5), 53);
        assert!(widow2_tongue_okay(200.0, 10.0));
        assert!(!widow2_tongue_okay(300.0, 10.0));
        assert!(widow2_check_tongue(200.0, true, 0.0, 10.0, 1, 0.5));
        assert_eq!(widow2_beam_chance(), 0.75);
        assert_eq!(turret_weapon(8), TurretWeapon::Blaster);
        assert_eq!(turret_weapon(16), TurretWeapon::Bullet);
        assert_eq!(turret_weapon(32), TurretWeapon::Rocket);
        assert_eq!(turret_rocket_speed(false, 0, 0.5), 600.0);
        assert_eq!(turret_rocket_speed(true, 2, 0.5), 650.0);
        assert!(turret_lead_check(400.0, 0.5, 1));
        assert_eq!(turret_blind_chance(0.5), 1.0);
        assert_eq!(turret_check_chance(32), 0.1);
        assert_eq!(fixbot_pain_move(5.0), "fixbot_move_pain3");
        assert_eq!(fixbot_attack(true, true, 50.0), "fixbot_move_laserattack");
        assert_eq!(fixbot_attack(true, true, 200.0), "fixbot_move_attack2");
        assert_eq!(fixbot_walk_move(true, 10.0), "fixbot_move_weld_start");
        assert!(fixbot_in_weld(10.0));
        assert!(!fixbot_in_weld(40.0));
        assert_eq!(rogue_blocked(1), 0.3);
        assert_eq!(rogue_dodge(1), 0.5);
        assert!(xatrix_tongue(400.0, 10.0));
        assert_eq!(xatrix_pause(0.5), 13);
        assert!(variant_attack("brain", 200.0, 0.3, 1, 0).is_some());
        assert_eq!(slots(1, false, 1), 3);
        assert_eq!(slots_left(4, 1), 3);
        assert_eq!(SUMMON_HEALTH, 256);
    }

    #[test]
    fn dispatch_and_registration() {
        assert_eq!(spawn_dispatch("monster_gekk").unwrap().health, 125.0);
        assert!(spawn_dispatch("monster_nope").is_none());
        assert_eq!(
            attack_dispatch("monster_carrier"),
            Some("carrier_move_stand")
        );
        assert_eq!(attack_dispatch("monster_widow2"), Some("widow2_move_stand"));
        assert!(!think_dispatch("monster_gekk").is_empty() == false);
        assert_eq!(
            think_dispatch("monster_widow"),
            vec!["q2:rogue/widow_powerups"]
        );
        assert!(has_power("monster_boss5"));
        assert!(!has_power("monster_gekk"));
        assert!(frame_probe("xatrix-gekk", "gekk_move_stand"));
        assert!(!frame_probe("xatrix-gekk", "nope"));
        let rows = live_registrations();
        assert_eq!(rows.len(), 9);
        assert!(is_live_ai("monster_gekk"));
        assert!(!is_live_ai("monster_berserk"));
        assert_eq!(missionpack_ai_classnames().len(), 9);
        assert!(ai_roster_contains(
            crate::q2_missionpack_entities::EntityPack::Xatrix,
            "monster_fixbot"
        ));
        assert!(GEKK_THINK.contains(&"gekk_jump_touch"));
        assert!(MEDIC_THINK.contains(&"medic_cable_attack"));
        assert!(CARRIER_THINK.contains(&"CarrierRocket"));
        assert!(STALKER_THINK.contains(&"stalker_shoot_attack"));
        assert!(WIDOW_THINK.contains(&"WidowBlaster"));
        assert!(WIDOW2_THINK.contains(&"Widow2Beam"));
        assert!(TURRET_THINK.contains(&"TurretFire"));
        assert!(FIXBOT_THINK.contains(&"fixbot_fire_laser"));
        assert_eq!(FIXBOT_WELD, 32.0);
        assert_eq!(TURRET_LEAD, 512.0);
        assert_eq!(GEKK_MODEL, "models/monsters/gekk/tris.md2");
    }
}
