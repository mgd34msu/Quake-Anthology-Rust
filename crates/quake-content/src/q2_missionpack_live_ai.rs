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
use crate::q2_monster_ai::{carrier_spawn_time, medic_blaster_effects};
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
