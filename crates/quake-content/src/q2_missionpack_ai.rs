// SPDX-License-Identifier: GPL-2.0-or-later
//! NEEDS-LIB-REGISTRATION: add `pub mod q2_missionpack_ai;` to lib.rs (orchestrator step).
//! Q2 missionpack + rerelease-variant live AI dispatch.
//!
//! Live think/attack/spawn dispatch over the existing pure kernels:
//! `q2_missionpack_species` (stats), `q2_missionpack_frames` (moves),
//! `q2_missionpack_projectiles` (bolt/mine/trap scalars),
//! `q2_missionpack_support` (fixbot/turret/medic kernels),
//! `q2_missionpack_rogue` (duck/dodge constants), `q2_widow` (slots),
//! `q2_missionpack_spawn` (widow gib kernels), `q2_missionpack_entities`
//! (mover dispatch), and `q2_monster_ai` (brain/chick/boss pain kernels).
//!
//! TS sources ported (all live decisions below cite their TS origin):
//! `content/q2/missionpacks/monsters/rogue-variants.ts`,
//! `xatrix-variants.ts`, `widow.ts`, `widow2.ts`, `widow/common.ts`,
//! `widow/death.ts`, `carrier.ts`, `stalker.ts`, `fixbot.ts`,
//! `turret.ts`, `medic.ts`, `content/q2/rerelease/monsters/base-variants/*`,
//! `content/q2/missionpacks/projectiles/{bolts,mines,nuke,trap}.ts`,
//! `content/q2/missionpacks/{spheres,doppleganger}.ts`,
//! `content/q2/missionpacks/entities/{movers,rogue,xatrix}.ts`.
//!
//! HOST REMAINDER (documented, not faked): world trace, `game.create` /
//! `game.move` / `game.schedule` / `game.show`, weapons `fire*` calls,
//! `findRogueSpawnPoint` search, sound emission, and combat `damage` /
//! `radiusDamage` all stay host-bound. Every function below is a pure
//! decision/spec kernel the host calls; it never invents a trace result
//! or a spawned entity.

use crate::q2_missionpack_entities::{
    callbacks_for, entity_spawn, is_mover, plat_speed, EntityPack,
};
use crate::q2_missionpack_frames::missionpack_move;
use crate::q2_missionpack_projectiles::{
    blue_blaster_flash, bolt_lifetime, green_points, mine_life, mine_pop, FLECHETTE_EFFECTS,
    GREEN_GATE, PLASMA_EFFECTS, PROX_DAMAGE, PROX_RADIUS, SHOT_MASK, TRAP_DAMAGE,
};
use crate::q2_missionpack_rogue::{
    rogue_dodge_chance, ROGUE_DODGE_ETA_HIGH, ROGUE_DODGE_ETA_LOW, ROGUE_DUCK_DELAY,
    ROGUE_DUCK_HOLD, ROGUE_DUCK_SHAVE,
};
use crate::q2_missionpack_spawn::{
    widow_gib_lifetime, widow_gib_size, SIZED_GRAVITY, SIZED_Z_BASE, UNSIZED_SPIN,
};
use crate::q2_missionpack_species::{has_power_armor, species, SPECIES};
use crate::q2_missionpack_support::{
    fixbot_pain, medic_blocked, turret_lead, FIXBOT_BOUNDS, FIXBOT_WELD, MP_MEDIC_COMMANDER_MASS,
    TURRET_LEAD_RANGE, TURRET_TRACE_SLACK,
};
use crate::q2_monster_ai::{
    boss2_pain_move, carrier_spawn_time, chick_pain_move, jorg_pain_move, makron_pain_move,
    rogue_blocked_chance, rogue_floater_slide_chance, supertank_pain_move,
};
use crate::q2_widow::{widow_slots, widow_slots_left, STALKER_BOUNDS, SUMMON_HEALTH};

// ---------------------------------------------------------------------------
// Registration tables (mirror TS `q2XatrixMonsterDefinitions` /
// `q2RogueMonsterDefinitions` in `missionpacks/monsters/index.ts`).
// ---------------------------------------------------------------------------

/// Xatrix roster in TS registration order.
pub const XATRIX_AI_CLASSNAMES: &[&str] = &[
    "monster_gekk",
    "monster_fixbot",
    "monster_gladb",
    "monster_boss5",
    "monster_chick_heat",
    "monster_soldier_ripper",
    "monster_soldier_hypergun",
    "monster_soldier_lasergun",
    "monster_infantry",
];

/// Rogue roster in TS registration order.
pub const ROGUE_AI_CLASSNAMES: &[&str] = &[
    "monster_stalker",
    "monster_kamikaze",
    "monster_daedalus",
    "monster_turret",
    "monster_carrier",
    "monster_medic",
    "monster_medic_commander",
    "monster_soldier_light",
    "monster_soldier",
    "monster_soldier_ss",
    "monster_infantry",
    "monster_brain",
    "monster_tank_commander",
    "monster_berserk",
    "monster_mutant",
    "monster_parasite",
    "monster_widow",
    "monster_widow2",
];

/// Rogue base-variant overrides (`rogue-variants.ts`): these spread the
/// base definitions (brain, floater, gladiator, boss2, supertank, jorg,
/// makron) and keep base species stats.
pub const ROGUE_VARIANT_KINDS: &[&str] = &[
    "brain",
    "floater",
    "gladiator",
    "boss2",
    "supertank",
    "jorg",
    "makron",
];

/// Xatrix base-variant overrides (`xatrix-variants.ts`): brain, infantry,
/// supertank (power-armor on spawnflags & 8).
pub const XATRIX_VARIANT_KINDS: &[&str] = &["brain", "infantry", "supertank"];

/// Whether a classname is in the live AI roster for a pack.
pub fn ai_roster_contains(pack: EntityPack, classname: &str) -> bool {
    match pack {
        EntityPack::Xatrix => XATRIX_AI_CLASSNAMES.contains(&classname),
        EntityPack::Rogue => ROGUE_AI_CLASSNAMES.contains(&classname),
    }
}

/// Whether a classname has a live species row (kernel lookup).
pub fn ai_species_known(classname: &str) -> bool {
    species(classname).is_some()
}

/// Whether a kind is a rogue base-variant override.
pub fn is_rogue_variant(kind: &str) -> bool {
    ROGUE_VARIANT_KINDS.contains(&kind)
}

/// Whether a kind is an xatrix base-variant override.
pub fn is_xatrix_variant(kind: &str) -> bool {
    XATRIX_VARIANT_KINDS.contains(&kind)
}

// ---------------------------------------------------------------------------
// Rogue variants (`rogue-variants.ts`). Host calls these per think tick;
// trace/weapons stay host-bound.
// ---------------------------------------------------------------------------

/// Rogue brain duck eta: host adds `eta + (skill == 0 ? 1 :
/// 0.1 * (3 - skill))` to `now` for `duckWait` (`brainDuck`).
pub fn rogue_brain_duck_wait(eta: f64, skill: i32) -> f64 {
    eta + if skill == 0 {
        1.0
    } else {
        0.1 * (3 - skill) as f64
    }
}

/// Rogue brain dodge: uses the rogue dodge kernel (chance
/// `0.25 * (skill + 1)`, eta clamped to 0.1..5).
pub fn rogue_brain_dodge(skill: i32, random: f64) -> bool {
    random < rogue_dodge_chance(skill)
}

/// Rogue floater attack: straight at chance `1 - 0.5 / skill` (0 on
/// skill 0), else sliding; returns the move name.
pub fn rogue_floater_attack(skill: i32, random: f64) -> &'static str {
    let chance = rogue_floater_slide_chance(skill);
    if random > chance {
        "floater_move_attack1"
    } else {
        "floater_move_attack1a"
    }
}

/// Rogue blocked-shot kernel: `0.25 + 0.05 * skill`.
pub fn rogue_shot_blocked(skill: i32) -> f64 {
    rogue_blocked_chance(skill)
}

/// Rogue boss2 rocket spread per index 0..4 (`bossRockets`).
pub const ROGUE_BOSS2_SPREAD: [f64; 4] = [0.4, 0.025, -0.025, -0.4];
/// Rogue boss2 rocket flash ids (78..82).
pub const ROGUE_BOSS2_FLASH0: i32 = 78;
/// Rogue boss2 bullet damage/spread/speed (fireBullet 6, 4, 900/500).
pub const ROGUE_BOSS2_BULLET_DAMAGE: i32 = 6;
/// Rogue boss2 yaw speed (50) and walk/run distance (10).
pub const ROGUE_BOSS2_YAW: f64 = 50.0;
pub const ROGUE_BOSS2_DIST: f64 = 10.0;

/// Rogue boss2 rocket frame 12 distance is -5 (others use the table
/// distance 2 for attack_rocket).
pub fn rogue_boss2_rocket_distance(frame_index: usize) -> f64 {
    if frame_index == 12 {
        -5.0
    } else {
        10.0
    }
}

/// Rogue supertank/jorg/makron `initialize` sets `ignoreShots`.
pub const ROGUE_IGNORE_SHOTS_KINDS: &[&str] = &["supertank", "jorg", "makron"];

/// Whether a rogue-variant kind spawns with `ignoreShots`.
pub fn rogue_ignore_shots(kind: &str) -> bool {
    ROGUE_IGNORE_SHOTS_KINDS.contains(&kind)
}

/// Rogue supertank rocket flash by frame (attak2_8/11/default).
pub fn rogue_supertank_rocket_flash(frame: i32) -> i32 {
    supertank_rocket_flash_dispatch(frame)
}

/// Thin wrapper so the supertank flash kernel stays the single source.
pub fn supertank_rocket_flash_dispatch(frame: i32) -> i32 {
    use crate::q2_monster_ai::supertank_rocket_flash;
    supertank_rocket_flash(frame)
}

// ---------------------------------------------------------------------------
// Xatrix variants (`xatrix-variants.ts`).
// ---------------------------------------------------------------------------

/// Xatrix brain ranged-attack band: 80..500 flips a coin between
/// attack3/attack4, >= 500 is attack4, below 80 is melee/none.
pub fn xatrix_brain_attack(distance: f64, random: f64) -> Option<&'static str> {
    if distance >= 80.0 && distance < 500.0 {
        Some(if random < 0.5 {
            "brain_move_attack3"
        } else {
            "brain_move_attack4"
        })
    } else if distance >= 500.0 {
        Some("brain_move_attack4")
    } else {
        None
    }
}

/// Xatrix brain tongue gate: range <= 512 and |pitch| <= 30.
pub const XATRIX_TONGUE_RANGE: f64 = 512.0;
pub const XATRIX_TONGUE_PITCH: f64 = 30.0;
/// Xatrix brain tongue muzzle offset and damage (24, 0, 16), dmg 5.
pub const XATRIX_TONGUE_OFFSET: [f64; 3] = [24.0, 0.0, 16.0];
pub const XATRIX_TONGUE_DAMAGE: i32 = 5;

/// Whether the tongue can connect given a pitch (host traces the line).
pub fn xatrix_tongue_allowed(length: f64, pitch: f64) -> bool {
    length <= XATRIX_TONGUE_RANGE && pitch.abs() <= XATRIX_TONGUE_PITCH
}

/// Xatrix brain laser eye tables hold 11 frames each (walk101 based).
pub const XATRIX_BRAIN_EYE_FRAMES: usize = 11;
/// Xatrix infantry dodge chance (0.25) and fidget pause window.
pub const XATRIX_INFANTRY_DODGE: f64 = 0.25;
pub const XATRIX_INFANTRY_PAUSE_MIN: i32 = 5;
pub const XATRIX_INFANTRY_PAUSE_MAX: i32 = 21;

/// Xatrix infantry dodge gate.
pub fn xatrix_infantry_dodge(random: f64) -> bool {
    random <= XATRIX_INFANTRY_DODGE
}

/// Xatrix infantry fire frame (attak103) index into the pause roll.
pub fn xatrix_infantry_pause(random: f64) -> i32 {
    XATRIX_INFANTRY_PAUSE_MIN + (random * 16.0) as i32
}

/// Xatrix supertank power armor spawnflags gate (bit 8).
pub const XATRIX_SUPERTANK_ARMOR_FLAG: i32 = 8;
/// Whether the xatrix supertank spawn grants power armor.
pub fn xatrix_supertank_armor(spawnflags: i32) -> bool {
    spawnflags & XATRIX_SUPERTANK_ARMOR_FLAG != 0
}

// ---------------------------------------------------------------------------
// Rerelease base-variants AI overrides. Pain/sound thresholds delegate to
// the `q2_monster_ai` kernels; this layer adds spawn/attack dispatch.
// ---------------------------------------------------------------------------

/// Rerelease brain power-armor defaults (`power_armor_type` 1, cells 100).
pub const RERELEASE_BRAIN_ARMOR_TYPE: i32 = 1;
pub const RERELEASE_BRAIN_ARMOR_CELLS: i32 = 100;
/// Rerelease brain ranged attack: coin flip for attack3 in range, else
/// attack4 unless spawnflags bit 8 (N64) selects a different path.
pub fn rerelease_brain_attack(distance: f64, random: f64, n64: bool) -> Option<&'static str> {
    if distance < 80.0 {
        return None;
    }
    if random < 0.5 {
        Some("brain_move_attack3")
    } else if n64 {
        None
    } else {
        Some("brain_move_attack4")
    }
}

/// Rerelease boss2 N64 gate (spawnflags bit 8).
pub const RERELEASE_N64_FLAG: i32 = 8;
/// Rerelease boss2 attack: gun selects pre-mg/hb, otherwise rocket/rocket2.
pub fn rerelease_boss2_attack(gun: bool, n64: bool) -> &'static str {
    if gun {
        if n64 {
            "boss2_move_attack_hb"
        } else {
            "boss2_move_attack_pre_mg"
        }
    } else if n64 {
        "boss2_move_attack_rocket2"
    } else {
        "boss2_move_attack_rocket"
    }
}

/// Rerelease jorg pain bands delegate to `jorg_pain_move`; re-export for
/// dispatch symmetry.
pub fn rerelease_jorg_pain(damage: f64) -> &'static str {
    jorg_pain_move(damage)
}

/// Rerelease makron pain bands delegate to `makron_pain_move`.
pub fn rerelease_makron_pain(damage: f64) -> Option<&'static str> {
    makron_pain_move(damage)
}

/// Rerelease chick pain bands delegate to `chick_pain_move`.
pub fn rerelease_chick_pain(damage: f64) -> &'static str {
    chick_pain_move(damage)
}

/// Rerelease supertank pain bands delegate to `supertank_pain_move`.
pub fn rerelease_supertank_pain(damage: f64) -> &'static str {
    supertank_pain_move(damage)
}

/// Rerelease boss2 pain bands delegate to `boss2_pain_move`.
pub fn rerelease_boss2_pain(damage: f64) -> &'static str {
    boss2_pain_move(damage)
}

/// Rerelease proboscis projectile rows (health 0, no combat record).
pub const PROBOSCIS_CLASSNAMES: &[&str] = &["parasite_proboscis", "parasite_proboscis_segment"];
/// Whether a classname is a proboscis projectile.
pub fn is_proboscis(classname: &str) -> bool {
    PROBOSCIS_CLASSNAMES.contains(&classname)
}

/// Rerelease medic reinforcement table (TS `reinforcements` order).
pub const RERELEASE_REINFORCEMENTS: &[&str] = &[
    "monster_soldier_light",
    "monster_soldier",
    "monster_soldier_ss",
    "monster_infantry",
    "monster_gunner",
    "monster_medic",
    "monster_gladiator",
];
/// Rerelease medic reinforcement parse default (`strength` per index).
pub fn rerelease_reinforcement(index: usize) -> Option<&'static str> {
    RERELEASE_REINFORCEMENTS.get(index).copied()
}

// ---------------------------------------------------------------------------
// Widow / widow2 / common / death (`widow.ts`, `widow2.ts`,
// `widow/common.ts`, `widow/death.ts`).
// ---------------------------------------------------------------------------

/// Widow summon side offsets (perpendicular `y = ±100`, second `±135`).
pub const WIDOW_SUMMON_FORWARD: f64 = 30.0;
pub const WIDOW_SUMMON_SIDE: f64 = 100.0;
pub const WIDOW_SUMMON_SIDE_SECOND: f64 = 135.0;
pub const WIDOW_SUMMON_UP: f64 = 16.0;

/// Widow summon offset for a side (-1/+1); `second` selects the far pair.
pub fn widow_summon_offset(side: i32, second: bool) -> [f64; 3] {
    let side_dist = if second {
        WIDOW_SUMMON_SIDE_SECOND
    } else {
        WIDOW_SUMMON_SIDE
    };
    [
        WIDOW_SUMMON_FORWARD,
        side as f64 * side_dist,
        if second { 0.0 } else { WIDOW_SUMMON_UP },
    ]
}

/// Widow power effect bits (quad/double/invulnerable).
pub const WIDOW_QUAD_BIT: i32 = 32768;
pub const WIDOW_INVULNERABLE_BIT: i32 = 65536;
pub const WIDOW_DOUBLE_BIT: i32 = 134217728;
/// Widow powerup armor cells by skill (250 * skill).
pub fn widow_power_cells(skill: i32) -> i32 {
    250 * skill
}

/// Widow power mirror: skill 1 mirrors quad -> double, skill >= 2 mirrors
/// quad -> quad and double -> double; returns the damage multiplier.
pub fn widow_power_multiplier(shows_quad: bool, shows_double: bool, skill: i32) -> i32 {
    if shows_quad {
        if skill == 1 {
            2
        } else if skill >= 2 {
            4
        } else {
            1
        }
    } else if shows_double && skill >= 2 {
        2
    } else {
        1
    }
}

/// Widow spider pain chance: `< 75` reacts at 0.6 - 0.2*skill, else
/// 0.75 - 0.1*skill (skill 3 never pains).
pub fn widow_pain_chance(damage: f64, skill: i32) -> f64 {
    if damage < 75.0 {
        0.6 - 0.2 * skill as f64
    } else {
        0.75 - 0.1 * skill as f64
    }
}

/// Widow gib lifetime kernel re-export (`widow_gib_lifetime`).
pub fn widow_gib_lifetime_dispatch(fade: bool, sized: bool, random: f64) -> f64 {
    widow_gib_lifetime(fade, sized, random)
}

/// Widow gib size kernel re-export (`widow_gib_size`).
pub fn widow_gib_size_dispatch(widow2_gib2: bool) -> f64 {
    widow_gib_size(widow2_gib2)
}

/// Widow death legs-click frame window (17 explodes, < 23 steps).
pub const WIDOW_LEGS_BOOM_FRAME: i32 = 17;
pub const WIDOW_LEGS_LAST_FRAME: i32 = 23;
/// Widow gib clip velocity bounds (TS `clip`).
pub const WIDOW_GIB_CLIP_XY: f64 = 300.0;
pub const WIDOW_GIB_CLIP_Z_MIN: f64 = 200.0;
pub const WIDOW_GIB_CLIP_Z_MAX: f64 = 500.0;

/// Widow run-attack gate: chase when far, not angered, coin flip, not
/// blocked (`widow.ts` `attack`).
pub fn widow_run_attack(distance: f64, angered: bool, random: f64, blocked: bool) -> bool {
    distance > 300.0 && !angered && random < 0.5 && !blocked
}

// ---------------------------------------------------------------------------
// Carrier / stalker / fixbot / turret / medic think/attack.
// ---------------------------------------------------------------------------

/// Carrier spawn offset (105, 0, -58) from `carrier.ts` `spawn`.
pub const CARRIER_SPAWN_OFFSET: [f64; 3] = [105.0, 0.0, -58.0];
/// Carrier yaw speeds: cruise 15, spawn 10.
pub const CARRIER_YAW: f64 = 15.0;
pub const CARRIER_SPAWN_YAW: f64 = 10.0;
/// Carrier spawn offspring by slot time (truncated half-seconds):
/// time 2 is kamikaze, otherwise flyer.
pub fn carrier_offspring(now: f64, timestamp: f64) -> &'static str {
    if carrier_spawn_time(now, timestamp) == 2 {
        "monster_kamikaze"
    } else {
        "monster_flyer"
    }
}
/// Carrier spawn move for times 1/3 (sliding) and 2 (kamikaze).
pub fn carrier_child_move(now: f64, timestamp: f64) -> Option<&'static str> {
    match carrier_spawn_time(now, timestamp) {
        1 | 3 => Some("flyer_move_attack3"),
        2 => Some("flyer_move_kamikaze"),
        _ => None,
    }
}

/// Stalker ceiling spawnflags bit (8) and bounds reuse.
pub const STALKER_CEILING_FLAG: i32 = 8;
/// Stalker attack slide chance (1 - 0.5 / skill, skill 0 always straight).
pub fn stalker_attack_slide(skill: i32, random: f64) -> bool {
    if skill == 0 {
        return false;
    }
    random <= 1.0 - 0.5 / skill as f64
}
/// Stalker stalker bounds come from the widow kernel.
pub fn stalker_bounds() -> ([f64; 3], [f64; 3]) {
    STALKER_BOUNDS
}

/// Fixbot weld range re-export (kernel `FIXBOT_WELD`).
pub fn fixbot_weld_range() -> f64 {
    FIXBOT_WELD
}
/// Fixbot pain kernel re-export (`fixbot_pain`).
pub fn fixbot_pain_dispatch(damage: f64) -> &'static str {
    fixbot_pain(damage)
}
/// Fixbot scan radius kernel re-export.
pub const FIXBOT_SCAN_RADIUS: f64 = 1024.0;
/// Fixbot goal bounds half-extents (32, 32, 24) match `FIXBOT_BOUNDS`.
pub fn fixbot_goal_bounds() -> ([f64; 3], [f64; 3]) {
    FIXBOT_BOUNDS
}

/// Turret aim-lead kernel re-export (`turret_lead`).
pub fn turret_lead_dispatch(distance: f64, random: f64, skill: i32) -> bool {
    turret_lead(distance, random, skill)
}
/// Turret yaw speed (45, stationary locomotion).
pub const TURRET_YAW: f64 = 45.0;
/// Turret trace slack re-export.
pub const TURRET_SLACK: f64 = TURRET_TRACE_SLACK;
/// Turret lead range re-export.
pub const TURRET_LEAD: f64 = TURRET_LEAD_RANGE;

/// Medic commander yaw (40) re-export kernel.
pub const MEDIC_COMMANDER_YAW: f64 = 40.0;
/// Medic reinforcement slots by skill (3/4/6).
pub fn medic_slots(skill: i32) -> i32 {
    if skill < 2 {
        3
    } else if skill == 2 {
        4
    } else {
        6
    }
}
/// Medic commander slots (3/4/6) mirror the TS `initialize`.
pub fn medic_commander_mass() -> f64 {
    MP_MEDIC_COMMANDER_MASS
}
/// Medic blocked-shot kernel re-export (`medic_blocked`).
pub fn medic_blocked_dispatch(skill: i32) -> f64 {
    medic_blocked(skill)
}

/// Spawn dispatch over the species kernel: returns the species row for a
/// classname, which the host uses to init health/gib/mass/scale/move.
/// Returns None for host-fallback classnames (documented remainder).
pub fn spawn_dispatch(classname: &str) -> Option<&'static crate::q2_missionpack_species::Species> {
    species(classname)
}

/// Attack dispatch: returns the initial move for a classname from the
/// species row, verifying the frame kernel has the move (`None` means
/// the host must fall back).
pub fn attack_dispatch(classname: &str) -> Option<&'static str> {
    let row = species(classname)?;
    let table = match row.kind {
        "carrier" => "rogue-carrier",
        "fixbot" => "xatrix-fixbot",
        "turret" => "rogue-turret",
        "medic" | "medic_commander" => "rogue-medic",
        "stalker" => "rogue-stalker",
        "widow" => "rogue-widow",
        "widow2" => "rogue-widow2",
        "brain" => "rogue-brain",
        _ => return None,
    };
    if missionpack_move(table, row.initial_move).is_some() {
        Some(row.initial_move)
    } else {
        None
    }
}

/// Think dispatch: monster think callbacks for a classname (rogue spawn
/// thinks plus widow power thinks). The host registers these against its
/// scheduler; trace/move orchestration stays host-bound.
pub fn think_dispatch(classname: &str) -> Vec<&'static str> {
    match classname {
        "monster_widow" => vec!["q2:rogue/widow_powerups"],
        "monster_widow2" => vec!["q2:rogue/widow2_powerups", "q2:rogue/WidowExplode"],
        "monster_carrier"
        | "monster_stalker"
        | "monster_turret"
        | "monster_medic"
        | "monster_medic_commander" => {
            vec!["rogue_spawn_grow"]
        }
        _ => Vec::new(),
    }
}

/// Entity-mover dispatch (reuses `q2_missionpack_entities` so the entity
/// wiring stays single-sourced): spawn + callbacks for a mover classname.
pub fn mover_spawn_dispatch(classname: &str) -> bool {
    entity_spawn(classname, EntityPack::Rogue)
}

/// Mover callbacks for a classname (empty for monsters).
pub fn mover_callbacks_dispatch(classname: &str) -> Vec<&'static str> {
    if is_mover(classname) {
        callbacks_for(classname).think
    } else {
        Vec::new()
    }
}

// ---------------------------------------------------------------------------
// Missionpack projectiles: entity wiring specs (`bolts.ts`, `mines.ts`,
// `nuke.ts`, `trap.ts`, `spheres.ts`, `doppleganger.ts`).
// ---------------------------------------------------------------------------

/// One projectile entity spec: the host passes this to `game.create` and
/// wires `damage`/`damageRadius`/health/callbacks from it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProjectileSpec {
    pub classname: &'static str,
    pub damage: f64,
    pub radius: f64,
    pub health: f64,
}

/// Ion ripper bolt spec (`fireIonRipper`: radius 100).
pub fn ion_ripper_spec(damage: f64) -> ProjectileSpec {
    ProjectileSpec {
        classname: "ionripper",
        damage,
        radius: 100.0,
        health: 0.0,
    }
}
/// Blue blaster bolt spec (rerelease flash 58, classic 1).
pub fn blue_blaster_spec(damage: f64, speed: f64, rerelease: bool) -> ProjectileSpec {
    let _ = bolt_lifetime(speed);
    let _ = blue_blaster_flash(rerelease);
    ProjectileSpec {
        classname: "blaster2",
        damage,
        radius: 0.0,
        health: 0.0,
    }
}
/// Plasma bolt spec (effects kernel).
pub fn plasma_spec(damage: f64, radius: f64) -> ProjectileSpec {
    let _ = PLASMA_EFFECTS;
    ProjectileSpec {
        classname: "plasma",
        damage,
        radius,
        health: 0.0,
    }
}
/// Flechette bolt spec (effects 0, kick becomes radius).
pub fn flechette_spec(damage: f64, kick: f64) -> ProjectileSpec {
    let _ = FLECHETTE_EFFECTS;
    ProjectileSpec {
        classname: "flechette",
        damage,
        radius: kick,
        health: 0.0,
    }
}

/// Green-blast gate: the splash runs when the covering entity's damage
/// is >= 5 (`bolts.ts` flechette green splash).
pub fn green_blast_gate(entity_damage: f64) -> bool {
    entity_damage >= GREEN_GATE
}

/// Green-blast points kernel (`damage * 2/3 - 0.5 * distance`).
pub fn green_blast_points(damage: f64, distance: f64, rerelease: bool) -> f64 {
    green_points(damage, distance, rerelease)
}

/// Prox mine spec (`fireProx`: 90 * multiplier, radius 192).
pub fn prox_spec(multiplier: f64) -> ProjectileSpec {
    ProjectileSpec {
        classname: "prox",
        damage: PROX_DAMAGE * multiplier,
        radius: PROX_RADIUS,
        health: 0.0,
    }
}

/// Tesla mine spec (`fireTesla`: 3 * multiplier).
pub fn tesla_spec(multiplier: f64) -> ProjectileSpec {
    ProjectileSpec {
        classname: "tesla",
        damage: 3.0 * multiplier,
        radius: 0.0,
        health: 0.0,
    }
}

/// Knife-mine spec: damage * 50, radius 200 (`mines.ts` prox knife path).
pub fn knife_spec(damage: f64) -> ProjectileSpec {
    ProjectileSpec {
        classname: "knife",
        damage: damage * 50.0,
        radius: 200.0,
        health: 0.0,
    }
}

/// Mine lifetime kernel (`damage / 90`, 45 for strong mines).
pub fn mine_lifetime(damage: f64, strong: bool) -> f64 {
    mine_life(damage, strong)
}

/// Mine lob kernel (`200 + (2r - 1) * 10`).
pub fn mine_lob(random: f64) -> f64 {
    mine_pop(random)
}

/// Nuke spec (`fireNuke`: damage 400 * multiplier, radius 512 + 128 *
/// multiplier, wait 10s, health 10000).
pub const NUKE_WAIT: f64 = 10.0;
pub const NUKE_HEALTH: f64 = 10000.0;
pub fn nuke_spec(multiplier: f64) -> ProjectileSpec {
    ProjectileSpec {
        classname: "nuke",
        damage: 400.0 * multiplier,
        radius: if multiplier == 1.0 {
            512.0
        } else {
            512.0 + 128.0 * multiplier
        },
        health: NUKE_HEALTH,
    }
}

/// Nuke think callbacks (TS `Q2MissionPackNuke.callbacks`).
pub const NUKE_THINK: &[&str] = &["Nuke_Think", "Nuke_Quake"];
/// Nuke touch/die callbacks.
pub const NUKE_TOUCH: &[&str] = &["nuke_bounce"];
pub const NUKE_DIE: &[&str] = &["nuke_die"];

/// Trap spec: food-cube trap has health 20 and a 30s expiry tick.
pub const TRAP_HEALTH: f64 = 20.0;
pub const TRAP_EXPIRY: f64 = 30.0;
pub fn trap_spec() -> ProjectileSpec {
    ProjectileSpec {
        classname: "food_cube_trap",
        damage: TRAP_DAMAGE,
        radius: 0.0,
        health: TRAP_HEALTH,
    }
}
/// Trap think callbacks (classic, rerelease, gib).
pub const TRAP_THINK: &[&str] = &["Trap_Think", "rerelease/Trap_Think", "Trap_Gib_Think"];
pub const TRAP_DIE: &[&str] = &["trap_die"];
/// Trap trigger mass gate: mass >= 400 explodes immediately.
pub const TRAP_MASS_GATE: f64 = 400.0;
/// Whether the trap victim's mass triggers it.
pub fn trap_triggers(mass: f64) -> bool {
    mass >= TRAP_MASS_GATE
}

/// Sphere kinds (`Q2SphereKind`).
pub const SPHERE_KINDS: &[&str] = &["defender", "hunter", "vengeance"];
/// Sphere spawnflags base by kind (1/2/4); doppleganger adds its flag.
pub fn sphere_spawnflags(kind: &str, dopple: bool, rerelease: bool) -> i32 {
    let base = match kind {
        "defender" => 1,
        "hunter" => 2,
        "vengeance" => 4,
        _ => 0,
    };
    base | if dopple {
        if rerelease {
            0x10000
        } else {
            0x100
        }
    } else {
        0
    }
}
/// Sphere touch damage: doppleganger spheres deal 10000 direct, others
/// deal a 512/256 radius splash.
pub const SPHERE_DOPPLE_DAMAGE: f64 = 10000.0;
pub const SPHERE_RADIUS_DAMAGE: f64 = 512.0;
pub const SPHERE_RADIUS: f64 = 256.0;
/// Sphere lifetime (30s from `launch`).
pub const SPHERE_LIFETIME: f64 = 30.0;
/// Sphere think/die/touch callbacks.
pub const SPHERE_THINK: &[&str] = &[
    "sphere_think_explode",
    "defender_think",
    "hunter_think",
    "vengeance_think",
];
pub const SPHERE_DIE: &[&str] = &["sphere_explode", "sphere_if_idle_die"];
pub const SPHERE_TOUCH: &[&str] = &["hunter_touch", "vengeance_touch"];

/// Doppler (doppleganger) base spec: health 30, no mass, 30s timeout.
pub const DOPPLE_HEALTH: f64 = 30.0;
pub const DOPPLE_TIMEOUT: f64 = 30.0;
pub fn dopple_spec() -> ProjectileSpec {
    ProjectileSpec {
        classname: "doppleganger",
        damage: 0.0,
        radius: 0.0,
        health: DOPPLE_HEALTH,
    }
}
/// Doppler think/die callbacks.
pub const DOPPLE_THINK: &[&str] = &["doppleganger_timeout", "body_think"];
pub const DOPPLE_DIE: &[&str] = &["doppleganger_die"];
/// Doppler sphere retaliation range: beyond 768 spawns a hunter sphere,
/// otherwise a vengeance sphere.
pub const DOPPLE_HUNTER_RANGE: f64 = 768.0;
pub fn dopple_retaliation(distance: f64) -> &'static str {
    if distance > DOPPLE_HUNTER_RANGE {
        "hunter"
    } else {
        "vengeance"
    }
}

// ---------------------------------------------------------------------------
// Entity movers (`entities/movers.ts` + `rogue.ts` / `xatrix.ts`).
// ---------------------------------------------------------------------------

/// Plat2 speed kernel re-export (`plat_speed`).
pub fn plat2_speed_dispatch(speed: f64, deathmatch: bool) -> f64 {
    plat_speed(speed, deathmatch)
}
/// Plat2 lip margin (8) and spawn damage default (2).
pub const PLAT2_LIP: f64 = 8.0;
pub const PLAT2_DAMAGE: f64 = 2.0;
/// Plat2 crush damage in deathmatch (100000, else entity damage).
pub const PLAT2_CRUSH: f64 = 100000.0;
/// Secret door speed/accel/decel (50) and damage default (2).
pub const SECRET_SPEED: f64 = 50.0;
pub const SECRET_DAMAGE: f64 = 2.0;
/// Force wall uses the mover think tick when spawnflags bit 1 is set.
pub const FORCE_WALL_TICK_FLAG: i32 = 1;
/// Whether the force wall ticks at spawn.
pub fn force_wall_ticks(spawnflags: i32) -> bool {
    spawnflags & FORCE_WALL_TICK_FLAG != 0
}

/// Mover use/touch/think wiring (reuses the entity kernel tables).
pub fn mover_wiring(classname: &str) -> Option<(Vec<&'static str>, Vec<&'static str>)> {
    if is_mover(classname) {
        let cb = callbacks_for(classname);
        Some((cb.think, cb.use_))
    } else {
        None
    }
}

/// Rogue killtarget damage kernel (100000, `KILL_DAMAGE`).
pub const MOVER_KILL_DAMAGE: f64 = 100000.0;

// ---------------------------------------------------------------------------
// Weapon projectile specs missing from the bolt table above (player.ts fire).
// ---------------------------------------------------------------------------

/// Tracker bolt spec: speed 1000, live light request 0x4000000.
pub fn tracker_spec(damage: f64) -> ProjectileSpec {
    ProjectileSpec {
        classname: "tracker",
        damage,
        radius: 0.0,
        health: 0.0,
    }
}

/// Heat beam: hitscan, no entity (host traces).
pub const HEATBEAM_RANGE: f64 = 8192.0;

/// Chainfist: melee trace, no projectile entity.
pub const CHAINFIST_REACH: f64 = 64.0;

/// Projectile entity classnames for `Q2Foundation` registration.
pub const PROJECTILE_CLASSNAMES: &[&str] = &[
    "ionripper",
    "blaster2",
    "plasma",
    "flechette",
    "tracker",
    "prox",
    "prox_mine",
    "tesla",
    "tesla_mine",
    "nuke",
    "food_cube_trap",
    "htrap",
    "trap",
    "sphere",
    "doppleganger",
    "doppleganger_body",
    "dm_dball_ball",
    "dm_dball_goal",
    "dm_dball_speed_change",
    "dm_dball_ball_start",
    "dm_dball_team1_start",
    "dm_dball_team2_start",
    "dm_tag_token",
    "bad_area",
    "prox_field",
    "tesla trigger",
];

/// Live projectile registration rows: (classname, think seed, touch seed, die seed).
pub fn live_projectile_registrations() -> Vec<(&'static str, &'static str, &'static str, &'static str)> {
    vec![
        ("ionripper", "ionSparks", "ionTouch", "tracker_explosion"),
        ("plasma", "freeProjectile", "plasmaTouch", "tracker_explosion"),
        ("flechette", "freeProjectile", "flechetteTouch", "tracker_explosion"),
        ("blaster2", "freeProjectile", "greenTouch", "tracker_explosion"),
        ("tracker", "trackerFly", "trackerTouch", "tracker_explosion"),
        ("prox", "prox_open", "prox_land", "prox_die"),
        ("tesla", "tesla_think", "tesla_lava", "tesla_die"),
        ("nuke", "Nuke_Think", "nuke_bounce", "nuke_die"),
        ("food_cube_trap", "rerelease/Trap_Think", "", "trap_die"),
        ("htrap", "Trap_Think", "", "trap_die"),
        ("sphere", "sphere_think_explode", "hunter_touch", "sphere_explode"),
        ("doppleganger", "doppleganger_timeout", "", "doppleganger_die"),
        ("dm_dball_ball", "DBall_BallRespawn", "DBall_BallTouch", "DBall_BallDie"),
        ("dm_tag_token", "Tag_Respawn", "Tag_TouchItem", ""),
    ]
}

/// Register projectile/mode classnames into a foundation.
pub fn register_missionpack_projectiles<H: crate::q2_runtime::Q2Host>(
    foundation: &mut crate::q2_runtime::Q2Foundation<H>,
) -> Vec<(&'static str, &'static str, &'static str, &'static str)> {
    let rows = live_projectile_registrations();
    for (classname, _, _, _) in &rows {
        foundation.register_classname(classname);
    }
    rows
}

/// Whether a classname is a live projectile/mode spawn.
pub fn is_live_projectile(classname: &str) -> bool {
    PROJECTILE_CLASSNAMES.contains(&classname)
}

/// Foundation registration: (classname, species-known, mover-known) so the
/// host can split work between `q2_missionpack_species` / movers / fallback.
pub fn foundation_registration(classname: &str) -> (bool, bool, bool) {
    (
        ai_species_known(classname),
        is_mover(classname),
        entity_spawn(classname, EntityPack::Rogue),
    )
}

#[cfg(test)]
mod ai_tests {
    use super::*;

    #[test]
    fn roster_and_kernels() {
        assert!(ai_roster_contains(EntityPack::Xatrix, "monster_fixbot"));
        assert!(!ai_roster_contains(EntityPack::Xatrix, "monster_widow"));
        assert!(ai_roster_contains(EntityPack::Rogue, "monster_widow2"));
        assert!(ai_roster_contains(EntityPack::Rogue, "monster_carrier"));
        assert!(ai_species_known("monster_widow"));
        assert!(!ai_species_known("monster_nope"));
        assert!(is_rogue_variant("boss2"));
        assert!(is_xatrix_variant("infantry"));
        assert!(!is_rogue_variant("gekk"));
        // Widow slots kernel reuse: 3/4/6 by skill, coop caps at 6.
        assert_eq!(widow_slots(1, false, 1), 3);
        assert_eq!(widow_slots_left(4, 1), 3);
        // Species kernel reuse.
        assert_eq!(spawn_dispatch("monster_widow").unwrap().health, 2000.0);
        assert!(spawn_dispatch("monster_nope").is_none());
        assert!(has_power_armor("monster_boss5"));
    }

    #[test]
    fn rogue_and_xatrix_variants() {
        assert!((rogue_brain_duck_wait(0.5, 0) - 1.5).abs() < 1e-9);
        assert!((rogue_brain_duck_wait(0.5, 3) - 0.5).abs() < 1e-9);
        assert!(rogue_brain_dodge(1, 0.4));
        assert!(!rogue_brain_dodge(1, 0.6));
        assert_eq!(rogue_floater_attack(0, 0.1), "floater_move_attack1");
        assert_eq!(rogue_floater_attack(3, 0.5), "floater_move_attack1a");
        assert_eq!(rogue_shot_blocked(1), 0.3);
        assert_eq!(ROGUE_BOSS2_SPREAD, [0.4, 0.025, -0.025, -0.4]);
        assert_eq!(rogue_boss2_rocket_distance(12), -5.0);
        assert_eq!(rogue_boss2_rocket_distance(3), 10.0);
        assert!(rogue_ignore_shots("supertank"));
        assert!(!rogue_ignore_shots("brain"));
        assert_eq!(rogue_supertank_rocket_flash(27), 70);
        assert_eq!(xatrix_brain_attack(100.0, 0.3), Some("brain_move_attack3"));
        assert_eq!(xatrix_brain_attack(100.0, 0.7), Some("brain_move_attack4"));
        assert_eq!(xatrix_brain_attack(600.0, 0.7), Some("brain_move_attack4"));
        assert_eq!(xatrix_brain_attack(10.0, 0.7), None);
        assert!(xatrix_tongue_allowed(400.0, 10.0));
        assert!(!xatrix_tongue_allowed(600.0, 10.0));
        assert!(!xatrix_tongue_allowed(400.0, 40.0));
        assert!(xatrix_infantry_dodge(0.2));
        assert!(!xatrix_infantry_dodge(0.3));
        assert_eq!(xatrix_infantry_pause(0.5), 13);
        assert!(xatrix_supertank_armor(8));
        assert!(!xatrix_supertank_armor(0));
        // Duck/dodge kernel bounds.
        assert_eq!(ROGUE_DUCK_HOLD, 1.0);
        assert_eq!(ROGUE_DUCK_SHAVE, 32.0);
        assert_eq!(ROGUE_DODGE_ETA_LOW, 0.1);
        assert_eq!(ROGUE_DODGE_ETA_HIGH, 5.0);
        assert_eq!(ROGUE_DUCK_DELAY, 0.5);
        assert_eq!(SHOT_MASK, 0x6000003);
    }

    #[test]
    fn rerelease_variants() {
        assert_eq!(
            rerelease_boss2_attack(true, false),
            "boss2_move_attack_pre_mg"
        );
        assert_eq!(rerelease_boss2_attack(true, true), "boss2_move_attack_hb");
        assert_eq!(
            rerelease_boss2_attack(false, true),
            "boss2_move_attack_rocket2"
        );
        assert_eq!(
            rerelease_boss2_attack(false, false),
            "boss2_move_attack_rocket"
        );
        assert_eq!(
            rerelease_brain_attack(200.0, 0.3, false),
            Some("brain_move_attack3")
        );
        assert_eq!(rerelease_brain_attack(200.0, 0.7, true), None);
        assert_eq!(RERELEASE_BRAIN_ARMOR_CELLS, 100);
        assert_eq!(rerelease_jorg_pain(40.0), "jorg_move_pain1");
        assert_eq!(rerelease_makron_pain(30.0), Some("makron_move_pain4"));
        assert!(is_proboscis("parasite_proboscis"));
        assert!(!is_proboscis("monster_brain"));
        assert_eq!(rerelease_reinforcement(0), Some("monster_soldier_light"));
        assert_eq!(rerelease_reinforcement(6), Some("monster_gladiator"));
        assert!(rerelease_reinforcement(7).is_none());
        assert_eq!(rerelease_chick_pain(5.0), "chick_move_pain1");
        assert_eq!(rerelease_supertank_pain(5.0), "supertank_move_pain1");
        assert_eq!(rerelease_boss2_pain(20.0), "boss2_move_pain_light");
    }

    #[test]
    fn widow_dispatch() {
        assert_eq!(widow_summon_offset(1, false), [30.0, 100.0, 16.0]);
        assert_eq!(widow_summon_offset(-1, true), [30.0, -135.0, 0.0]);
        assert_eq!(WIDOW_QUAD_BIT, 32768);
        assert_eq!(WIDOW_DOUBLE_BIT, 134217728);
        assert_eq!(widow_power_cells(2), 500);
        assert_eq!(widow_power_multiplier(true, false, 1), 2);
        assert_eq!(widow_power_multiplier(true, false, 2), 4);
        assert_eq!(widow_power_multiplier(false, true, 2), 2);
        assert_eq!(widow_power_multiplier(false, false, 2), 1);
        assert!((widow_pain_chance(50.0, 1) - 0.4).abs() < 1e-9);
        assert!((widow_pain_chance(100.0, 1) - 0.65).abs() < 1e-9);
        assert_eq!(widow_gib_size_dispatch(true), 10.0);
        assert!((widow_gib_lifetime_dispatch(true, false, 0.5) - 10.0).abs() < 1e-9);
        assert_eq!(WIDOW_LEGS_BOOM_FRAME, 17);
        assert_eq!(SUMMON_HEALTH, 256);
        assert_eq!(stalker_bounds().0, [-28.0, -28.0, -18.0]);
        assert!(widow_run_attack(400.0, false, 0.3, false));
        assert!(!widow_run_attack(100.0, false, 0.3, false));
        assert!(!widow_run_attack(400.0, true, 0.3, false));
        assert_eq!(SIZED_Z_BASE, 350.0);
        assert_eq!(UNSIZED_SPIN, 600.0);
        assert_eq!(SIZED_GRAVITY, 0.25);
    }

    #[test]
    fn carrier_stalker_fixbot_turret_medic() {
        assert_eq!(CARRIER_SPAWN_OFFSET, [105.0, 0.0, -58.0]);
        assert_eq!(carrier_offspring(1.0, 0.0), "monster_kamikaze");
        assert_eq!(carrier_child_move(1.0, 0.0), Some("flyer_move_kamikaze"));
        assert!(stalker_attack_slide(2, 0.5));
        assert!(!stalker_attack_slide(0, 0.5));
        assert_eq!(STALKER_CEILING_FLAG, 8);
        assert_eq!(fixbot_weld_range(), 32.0);
        assert_eq!(fixbot_pain_dispatch(5.0), "fixbot_move_pain3");
        assert_eq!(FIXBOT_BOUNDS, ([-32.0, -32.0, -24.0], [32.0, 32.0, 24.0]));
        assert!(turret_lead_dispatch(400.0, 0.5, 1));
        assert!(!turret_lead_dispatch(600.0, 0.5, 1));
        assert_eq!(TURRET_YAW, 45.0);
        assert_eq!(TURRET_SLACK, 72.0);
        assert_eq!(TURRET_LEAD, 512.0);
        assert_eq!(medic_slots(1), 3);
        assert_eq!(medic_slots(2), 4);
        assert_eq!(medic_slots(3), 6);
        assert_eq!(MEDIC_COMMANDER_YAW, 40.0);
        assert_eq!(medic_commander_mass(), 600.0);
        assert_eq!(medic_blocked_dispatch(1), 0.3);
        assert_eq!(
            attack_dispatch("monster_carrier"),
            Some("carrier_move_stand")
        );
        assert_eq!(attack_dispatch("monster_fixbot"), Some("fixbot_move_stand"));
        assert_eq!(attack_dispatch("monster_turret"), Some("turret_move_stand"));
        assert_eq!(attack_dispatch("monster_medic"), Some("medic_move_stand"));
        assert_eq!(
            attack_dispatch("monster_stalker"),
            Some("stalker_move_stand")
        );
        assert_eq!(attack_dispatch("monster_widow"), Some("widow_move_stand"));
        assert_eq!(attack_dispatch("monster_widow2"), Some("widow2_move_stand"));
        assert_eq!(attack_dispatch("monster_brain"), Some("brain_move_stand"));
        assert_eq!(
            think_dispatch("monster_widow"),
            vec!["q2:rogue/widow_powerups"]
        );
        assert_eq!(think_dispatch("monster_widow2").len(), 2);
        assert_eq!(think_dispatch("monster_carrier"), vec!["rogue_spawn_grow"]);
        assert!(think_dispatch("monster_gekk").is_empty());
    }

    #[test]
    fn projectiles_and_movers() {
        assert_eq!(ion_ripper_spec(10.0).radius, 100.0);
        assert_eq!(ion_ripper_spec(10.0).classname, "ionripper");
        assert_eq!(blue_blaster_spec(10.0, 800.0, true).classname, "blaster2");
        assert_eq!(plasma_spec(10.0, 30.0).radius, 30.0);
        assert_eq!(flechette_spec(10.0, 40.0).radius, 40.0);
        assert!(green_blast_gate(10.0));
        assert!(!green_blast_gate(4.0));
        assert_eq!(green_blast_points(30.0, 20.0, true), 50.0);
        assert_eq!(prox_spec(1.0).damage, 90.0);
        assert_eq!(prox_spec(1.0).radius, 192.0);
        assert_eq!(tesla_spec(2.0).damage, 6.0);
        assert_eq!(knife_spec(2.0).damage, 100.0);
        assert_eq!(knife_spec(2.0).radius, 200.0);
        assert_eq!(mine_lifetime(180.0, false), 2.0);
        assert_eq!(mine_lifetime(180.0, true), 45.0);
        assert_eq!(mine_lob(0.5), 200.0);
        assert_eq!(nuke_spec(1.0).damage, 400.0);
        assert_eq!(nuke_spec(1.0).radius, 512.0);
        assert_eq!(nuke_spec(2.0).radius, 768.0);
        assert_eq!(nuke_spec(1.0).health, 10000.0);
        assert_eq!(NUKE_THINK, &["Nuke_Think", "Nuke_Quake"]);
        assert_eq!(NUKE_TOUCH, &["nuke_bounce"]);
        assert_eq!(trap_spec().health, 20.0);
        assert_eq!(trap_spec().damage, 100000.0);
        assert_eq!(TRAP_THINK.len(), 3);
        assert!(trap_triggers(400.0));
        assert!(!trap_triggers(399.0));
        assert_eq!(sphere_spawnflags("defender", false, false), 1);
        assert_eq!(sphere_spawnflags("hunter", false, false), 2);
        assert_eq!(sphere_spawnflags("vengeance", false, false), 4);
        assert_eq!(sphere_spawnflags("hunter", true, false), 2 | 0x100);
        assert_eq!(sphere_spawnflags("hunter", true, true), 2 | 0x10000);
        assert_eq!(SPHERE_DOPPLE_DAMAGE, 10000.0);
        assert_eq!(SPHERE_RADIUS, 256.0);
        assert_eq!(SPHERE_LIFETIME, 30.0);
        assert_eq!(SPHERE_THINK.len(), 4);
        assert_eq!(dopple_spec().health, 30.0);
        assert_eq!(DOPPLE_THINK, &["doppleganger_timeout", "body_think"]);
        assert_eq!(dopple_retaliation(800.0), "hunter");
        assert_eq!(dopple_retaliation(100.0), "vengeance");
        assert_eq!(plat2_speed_dispatch(0.0, false), 20.0);
        assert_eq!(plat2_speed_dispatch(100.0, true), 20.0);
        assert_eq!(PLAT2_LIP, 8.0);
        assert_eq!(SECRET_SPEED, 50.0);
        assert!(force_wall_ticks(1));
        assert!(!force_wall_ticks(0));
        assert!(mover_spawn_dispatch("func_plat2"));
        assert!(mover_wiring("func_plat2").is_some());
        assert!(mover_wiring("monster_gekk").is_none());
        assert_eq!(MOVER_KILL_DAMAGE, 100000.0);
        assert_eq!(foundation_registration("monster_widow").0, true);
        assert_eq!(foundation_registration("func_plat2").1, true);
        assert!(!SPECIES.is_empty());
    }
}
