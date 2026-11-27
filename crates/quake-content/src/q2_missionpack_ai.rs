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
//! `content/q2/missionpacks/monsters/rogue-jumpers.ts`,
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
    GREEN_GATE, PLASMA_EFFECTS, PROX_DAMAGE, PROX_RADIUS, TRAP_DAMAGE,
};
use crate::q2_missionpack_rogue::rogue_dodge_chance;
use crate::q2_missionpack_spawn::{widow_gib_lifetime, widow_gib_size};
use crate::q2_missionpack_species::species;
use crate::q2_missionpack_support::{
    fixbot_pain, medic_blocked, turret_lead, FIXBOT_BOUNDS, FIXBOT_WELD, MP_MEDIC_COMMANDER_MASS,
    TURRET_LEAD_RANGE, TURRET_TRACE_SLACK,
};
use crate::q2_monster_ai::{
    boss2_pain_move, carrier_spawn_time, chick_pain_move, jorg_pain_move, makron_pain_move,
    rogue_blocked_chance, rogue_floater_slide_chance, supertank_pain_move,
};
use crate::q2_widow::STALKER_BOUNDS;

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
/// `0.25 * (skill + 1)`, eta clamped to 0.1..5). TS `rogue-common.ts`
/// refuses when `random > chance`, so equality dodges.
pub fn rogue_brain_dodge(skill: i32, random: f64) -> bool {
    random <= rogue_dodge_chance(skill)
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
        ROGUE_BOSS2_ATTACK_DIST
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
    if (80.0..500.0).contains(&distance) {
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
pub const XATRIX_INFANTRY_PAUSE_MAX: i32 = 20;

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
/// TS `medic.ts` `initialize`: skill 0 -> 3, skill 1 -> 4, else 6.
pub fn medic_slots(skill: i32) -> i32 {
    if skill == 0 {
        3
    } else if skill == 1 {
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
pub fn live_projectile_registrations(
) -> Vec<(&'static str, &'static str, &'static str, &'static str)> {
    vec![
        ("ionripper", "ionSparks", "ionTouch", "tracker_explosion"),
        (
            "plasma",
            "freeProjectile",
            "plasmaTouch",
            "tracker_explosion",
        ),
        (
            "flechette",
            "freeProjectile",
            "flechetteTouch",
            "tracker_explosion",
        ),
        (
            "blaster2",
            "freeProjectile",
            "greenTouch",
            "tracker_explosion",
        ),
        ("tracker", "trackerFly", "trackerTouch", "tracker_explosion"),
        ("prox", "prox_open", "prox_land", "prox_die"),
        ("tesla", "tesla_think", "tesla_lava", "tesla_die"),
        ("nuke", "Nuke_Think", "nuke_bounce", "nuke_die"),
        ("food_cube_trap", "rerelease/Trap_Think", "", "trap_die"),
        ("htrap", "Trap_Think", "", "trap_die"),
        (
            "sphere",
            "sphere_think_explode",
            "hunter_touch",
            "sphere_explode",
        ),
        (
            "doppleganger",
            "doppleganger_timeout",
            "",
            "doppleganger_die",
        ),
        (
            "dm_dball_ball",
            "DBall_BallRespawn",
            "DBall_BallTouch",
            "DBall_BallDie",
        ),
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

// ---------------------------------------------------------------------------
// Rogue jumpers live layer (`rogue-jumpers.ts`,
// `createRogueJumpingMonsters`). The jumpers spread the base
// berserk/mutant/parasite definitions and swap in the rogue frame tables;
// the species rows already carry the base stats
// (`q2_missionpack_species`), and the frame tables already carry the
// `rogue-berserk` / `rogue-mutant` / `rogue-parasite` moves. Below is the
// missing live layer: named callbacks, jump-impulse and blocked/pain/melee
// dispatch kernels, definition rows for director/foundation registration,
// and think dispatch.
// HOST REMAINDER (documented, not faked): `game.move` velocity writes for
// `jumpImpulse`, the `blockedCheckJump` / `blockedCheckPlatform` traces,
// `rogueBlockedCheckShot` plus its `context.attack()` orchestration,
// `rogueParasiteDrainTrace`, the `rogueMonsterDodge` state machine,
// `finishDodge`, `damagedSkin`, sound emission, and the
// `monsterJumpFinished` timestamp gate all stay host-bound. Kernels below
// return the exact move / impulse / gate the host applies; no kernel
// invents a trace result or a velocity write.
// ---------------------------------------------------------------------------

/// Rogue jumper classnames in TS `createRogueJumpingMonsters` order.
pub const ROGUE_JUMPER_CLASSNAMES: &[&str] =
    &["monster_berserk", "monster_mutant", "monster_parasite"];
/// Rogue jumper kinds in TS definition order.
pub const ROGUE_JUMPER_KINDS: &[&str] = &["berserk", "mutant", "parasite"];

/// Whether a classname is a rogue jumper (classname gate, unlike
/// [`is_rogue_variant`] which is kind-based).
pub fn is_live_rogue_jumper(classname: &str) -> bool {
    ROGUE_JUMPER_CLASSNAMES.contains(&classname)
}

/// Rogue jumper kind for a classname (`None` for non-jumpers).
pub fn rogue_jumper_kind(classname: &str) -> Option<&'static str> {
    match classname {
        "monster_berserk" => Some("berserk"),
        "monster_mutant" => Some("mutant"),
        "monster_parasite" => Some("parasite"),
        _ => None,
    }
}

/// Missionpack frame-table stem for a rogue jumper (table lookup for
/// `attack_dispatch`-style validation against `missionpack_move`).
pub fn rogue_jumper_table_stem(classname: &str) -> Option<&'static str> {
    match classname {
        "monster_berserk" => Some("rogue-berserk"),
        "monster_mutant" => Some("rogue-mutant"),
        "monster_parasite" => Some("rogue-parasite"),
        _ => None,
    }
}

/// Rogue jumper think callbacks: base think names plus the jump callbacks
/// the rogue tables reference (`berserk_jump_now`, `mutant_jump_up`, ...).
/// The host registers these against its scheduler alongside the base
/// `q2_base_monster_live` think tables.
pub const ROGUE_BERSERK_THINK: &[&str] = &[
    "berserk_run",
    "berserk_fidget",
    "berserk_attack_spike",
    "berserk_attack_club",
    "berserk_strike",
    "berserk_dead",
    "monster_done_dodge",
    "berserk_jump_now",
    "berserk_jump2_now",
    "berserk_jump_wait_land",
];
/// Rogue mutant think callbacks (base mutant think plus jump callbacks).
pub const ROGUE_MUTANT_THINK: &[&str] = &[
    "mutant_run",
    "mutant_idle_loop",
    "mutant_step",
    "mutant_hit_left",
    "mutant_hit_right",
    "mutant_check_refire",
    "mutant_jump_takeoff",
    "mutant_check_landing",
    "mutant_dead",
    "mutant_jump_up",
    "mutant_jump_down",
    "mutant_jump_wait_land",
];
/// Rogue parasite think callbacks (base parasite think plus jump callbacks).
pub const ROGUE_PARASITE_THINK: &[&str] = &[
    "parasite_run",
    "parasite_start_run",
    "parasite_dead",
    "parasite_refidget",
    "parasite_drain_attack",
    "parasite_jump_up",
    "parasite_jump_down",
    "parasite_jump_wait_land",
];

/// Blocked-jump trace arguments (`blockedCheckJump` height/extra):
/// berserk is `(256, 40)`, mutant and parasite are `(256, 68)`.
pub const ROGUE_BERSERK_JUMP_HEIGHT: f64 = 256.0;
pub const ROGUE_BERSERK_JUMP_EXTRA: f64 = 40.0;
pub const ROGUE_MUTANT_JUMP_HEIGHT: f64 = 256.0;
pub const ROGUE_MUTANT_JUMP_EXTRA: f64 = 68.0;
pub const ROGUE_PARASITE_JUMP_HEIGHT: f64 = 256.0;
pub const ROGUE_PARASITE_JUMP_EXTRA: f64 = 68.0;

/// Rogue jump impulse: host adds `forward * fwd + up * up_speed` to the
/// body velocity; `timed` stamps `entity.timestamp = now` (`jumpImpulse`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RogueJumpImpulse {
    pub forward: f64,
    pub up: f64,
    pub timed: bool,
}
/// Berserk `berserk_jump_now` (100, 300, timed) / `berserk_jump2_now`
/// (150, 400, timed): `high` selects jump2.
pub fn rogue_berserk_jump_impulse(high: bool) -> RogueJumpImpulse {
    if high {
        RogueJumpImpulse {
            forward: 150.0,
            up: 400.0,
            timed: true,
        }
    } else {
        RogueJumpImpulse {
            forward: 100.0,
            up: 300.0,
            timed: true,
        }
    }
}
/// Mutant `mutant_jump_up` (200, 450, untimed) / `mutant_jump_down`
/// (100, 300, untimed): `up` selects the up variant.
pub fn rogue_mutant_jump_impulse(up: bool) -> RogueJumpImpulse {
    if up {
        RogueJumpImpulse {
            forward: 200.0,
            up: 450.0,
            timed: false,
        }
    } else {
        RogueJumpImpulse {
            forward: 100.0,
            up: 300.0,
            timed: false,
        }
    }
}
/// Parasite `parasite_jump_up` (200, 450, timed) / `parasite_jump_down`
/// (100, 300, timed): `up` selects the up variant.
pub fn rogue_parasite_jump_impulse(up: bool) -> RogueJumpImpulse {
    if up {
        RogueJumpImpulse {
            forward: 200.0,
            up: 450.0,
            timed: true,
        }
    } else {
        RogueJumpImpulse {
            forward: 100.0,
            up: 300.0,
            timed: true,
        }
    }
}
/// Rogue jumper impulse dispatch by kind (`kind` is
/// [`rogue_jumper_kind`]; `high` selects the jump2/up variant).
/// Returns `None` for non-jumper kinds.
pub fn rogue_jumper_impulse(kind: &str, high: bool) -> Option<RogueJumpImpulse> {
    match kind {
        "berserk" => Some(rogue_berserk_jump_impulse(high)),
        "mutant" => Some(rogue_mutant_jump_impulse(high)),
        "parasite" => Some(rogue_parasite_jump_impulse(high)),
        _ => None,
    }
}

/// Berserk `melee`/`attack` coin
/// (`(random * 0x8000) & 1`): spike on 0, club on 1.
pub fn rogue_berserk_melee(random: f64) -> &'static str {
    if ((random * 32768.0) as i32 & 1) == 0 {
        "berserk_move_attack_spike"
    } else {
        "berserk_move_attack_club"
    }
}
/// Berserk `pain` move (`pain1` on `damage < 20` or `random < 0.5`, else
/// `pain2`): `None` on skill 3 and when the pain timer blocks (the host
/// passes the timer gate; the 3s window and sound stay host-bound).
pub fn rogue_berserk_pain(damage: f64, random: f64, skill: i32) -> Option<&'static str> {
    if skill == 3 {
        return None;
    }
    Some(if damage < 20.0 || random < 0.5 {
        "berserk_move_pain1"
    } else {
        "berserk_move_pain2"
    })
}
/// Berserk pain sound (always `berserk/berpain2.wav`, host-emitted).
pub const ROGUE_BERSERK_PAIN_SOUND: &str = "berserk/berpain2.wav";
/// Berserk `berserkSidestep`: `None` while jumping/running (jump, jump2,
/// run1), otherwise `berserk_move_run1`.
pub fn rogue_berserk_sidestep(current_move: &str) -> Option<&'static str> {
    match current_move {
        "berserk_move_jump" | "berserk_move_jump2" | "berserk_move_run1" => None,
        _ => Some("berserk_move_run1"),
    }
}
/// Blocked-jump move by kind: the host passes whether
/// `blockedCheckJump != "none"`; `enemy_higher` picks up/jump2-near vs
/// down/jump-near (`jump` helper). `None` for non-jumper kinds.
pub fn rogue_jumper_blocked_move(kind: &str, enemy_higher: bool) -> Option<&'static str> {
    match kind {
        "berserk" => Some(if enemy_higher {
            "berserk_move_jump2"
        } else {
            "berserk_move_jump"
        }),
        "mutant" => Some(if enemy_higher {
            "mutant_move_jump_up"
        } else {
            "mutant_move_jump_down"
        }),
        "parasite" => Some(if enemy_higher {
            "parasite_move_jump_up"
        } else {
            "parasite_move_jump_down"
        }),
        _ => None,
    }
}
/// Whether the blocked jump finishes the dodge first: only the berserk
/// `jump(..., true)` passes `finishDodge`.
pub fn rogue_jumper_blocked_dodge(kind: &str) -> bool {
    kind == "berserk"
}
/// Parasite `blocked` gate: shot-blocked first (host runs the blocked-shot
/// trace + `attack()` orchestration), then the blocked jump; the host
/// falls through to `blockedCheckPlatform` when both are false.
pub fn rogue_parasite_blocked_jump(shot_blocked: bool, jump_available: bool) -> bool {
    !shot_blocked && jump_available
}
/// Parasite `checkAttack` gate: the default gate must pass and the drain
/// trace must be non-null to return true (the miss branch sets
/// `source.blocked` around `context.attack()`).
pub fn rogue_parasite_check_attack(default_ok: bool, trace_ok: bool) -> bool {
    default_ok && trace_ok
}
/// Parasite `checkAttack` miss branch: `attack()` fires unless the trace
/// hit the enemy actor (`trace.hit.actor == enemy`).
pub fn rogue_parasite_check_attack_fires(hit_is_enemy: bool) -> bool {
    !hit_is_enemy
}
/// Jump-wait next-frame delta (`jumpWait`): `+1` when grounded or (timed
/// and `monsterJumpFinished`), else `0`.
pub fn rogue_jumper_wait_delta(grounded: bool, timed: bool, jump_finished: bool) -> i32 {
    if grounded || (timed && jump_finished) {
        1
    } else {
        0
    }
}

/// Base foundation row for a missionpack variant (spread of the base
/// definition): the classic base roster first, then the built-ins, so
/// infantry resolves. The caller stamps `expansion` (rogue/xatrix).
fn base_foundation_definition(
    classname: &str,
) -> Option<crate::q2_foundation::Q2MonsterDefinition> {
    let classic = crate::q2_foundation::q2_classic_base_monster_definitions();
    if let Some(def) = classic.iter().find(|d| d.classname == classname) {
        return Some(*def);
    }
    let builtin = crate::q2_foundation::q2_builtin_monster_definitions(false);
    builtin.iter().find(|d| d.classname == classname).copied()
}

/// Rogue jumper definition row (`createRogueJumpingMonsters` spread of
/// the base berserk/mutant/parasite definitions): base stats with
/// `expansion = "rogue"`. The rogue frame tables
/// (`rogue-berserk` / `rogue-mutant` / `rogue-parasite`) are looked up via
/// [`rogue_jumper_table_stem`]; `spawn_dispatch` stays the species hook.
pub fn rogue_jumper_definition(
    classname: &str,
) -> Option<crate::q2_foundation::Q2MonsterDefinition> {
    if !is_live_rogue_jumper(classname) {
        return None;
    }
    let mut def = base_foundation_definition(classname)?;
    def.expansion = Some("rogue");
    Some(def)
}

/// All three `createRogueJumpingMonsters` rows in TS order.
pub fn rogue_jumper_definitions() -> Vec<crate::q2_foundation::Q2MonsterDefinition> {
    ROGUE_JUMPER_CLASSNAMES
        .iter()
        .filter_map(|c| rogue_jumper_definition(c))
        .collect()
}

/// Executable registration rows: `(classname, kind, initial_move)`
/// (mirror of `live_registrations` in the sibling live layers).
pub fn live_rogue_jumper_registrations() -> Vec<(&'static str, &'static str, &'static str)> {
    rogue_jumper_definitions()
        .into_iter()
        .map(|d| (d.classname, d.kind, d.initial_move))
        .collect()
}

/// Think callbacks for a rogue jumper classname (empty for non-jumpers).
pub fn rogue_jumper_think_callbacks(classname: &str) -> Vec<&'static str> {
    match classname {
        "monster_berserk" => ROGUE_BERSERK_THINK.to_vec(),
        "monster_mutant" => ROGUE_MUTANT_THINK.to_vec(),
        "monster_parasite" => ROGUE_PARASITE_THINK.to_vec(),
        _ => Vec::new(),
    }
}

/// Touch callbacks for rogue jumpers: none (the mutant jump-landing
/// `touch` is inherited from the base definition).
pub fn rogue_jumper_touch_callbacks(classname: &str) -> Vec<&'static str> {
    let _ = classname;
    Vec::new()
}

/// Register the rogue jumpers into a director (duplicate-safe:
/// already-registered classnames are skipped, mirroring
/// `register_base_monsters`). Returns the registered classnames.
pub fn register_rogue_jumpers(
    director: &mut crate::q2_monster_director::Q2MonsterDirector,
) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    for def in rogue_jumper_definitions() {
        let _ = director.register(def);
        out.push(def.classname.to_string());
    }
    Ok(out)
}
/// Register the rogue jumper classnames into a `Q2Foundation` (mirror of
/// `register_missionpack_ai`). Returns the ordered rows registered.
pub fn register_rogue_jumpers_foundation<H: crate::q2_runtime::Q2Host>(
    foundation: &mut crate::q2_runtime::Q2Foundation<H>,
) -> Vec<(&'static str, &'static str, &'static str)> {
    let rows = live_rogue_jumper_registrations();
    for (classname, _, _) in &rows {
        foundation.register_classname(classname);
    }
    rows
}

// ---------------------------------------------------------------------------
// Rogue base variants live layer (`rogue-variants.ts`,
// `createRogueBaseVariants` override subset: brain/floater/gladiator/
// boss2/supertank/jorg/makron). The rogue soldiers and rogue infantry
// entries in that factory are covered by `q2_rogue_soldier` /
// `q2_rogue_infantry` and are not redefined here. Brain/floater swap in
// the `rogue-brain` / `rogue-float` tables; boss2 remaps distances;
// gladiator only overrides `blocked`; supertank/jorg/makron set
// `ignoreShots` at spawn (see [`rogue_ignore_shots`]).
// HOST REMAINDER: `rogueDuckDown/Hold/Up`, `rogueMonsterDodge`,
// `rogueBlockedCheckShot`, `shot`/`projectFlash`/`muzzleOffset` aim,
// `fireRocket`/`fireBullet`/`fireBlaster` projectile creation,
// `monsterFlash`, `bossCheckAttack`, and the `withBossExplosionCallbacks`
// / `withMakronSpawnCallbacks` think merges stay host-bound. Kernels
// return the exact move / flash / speed / effect the host fires.
// ---------------------------------------------------------------------------

/// Rogue base-variant classnames in TS `createRogueBaseVariants` order.
pub const ROGUE_VARIANT_CLASSNAMES: &[&str] = &[
    "monster_brain",
    "monster_floater",
    "monster_gladiator",
    "monster_boss2",
    "monster_supertank",
    "monster_jorg",
    "monster_makron",
];
/// Whether a classname is a rogue base-variant override (classname gate,
/// unlike [`is_rogue_variant`] which is kind-based).
pub fn is_live_rogue_variant(classname: &str) -> bool {
    ROGUE_VARIANT_CLASSNAMES.contains(&classname)
}
/// Rogue variant classname for a kind (`ROGUE_VARIANT_KINDS`).
pub fn rogue_variant_classname(kind: &str) -> Option<&'static str> {
    match kind {
        "brain" => Some("monster_brain"),
        "floater" => Some("monster_floater"),
        "gladiator" => Some("monster_gladiator"),
        "boss2" => Some("monster_boss2"),
        "supertank" => Some("monster_supertank"),
        "jorg" => Some("monster_jorg"),
        "makron" => Some("monster_makron"),
        _ => None,
    }
}
/// Rogue variant kind for a classname (`None` for non-variants).
pub fn rogue_variant_kind(classname: &str) -> Option<&'static str> {
    match classname {
        "monster_brain" => Some("brain"),
        "monster_floater" => Some("floater"),
        "monster_gladiator" => Some("gladiator"),
        "monster_boss2" => Some("boss2"),
        "monster_supertank" => Some("supertank"),
        "monster_jorg" => Some("jorg"),
        "monster_makron" => Some("makron"),
        _ => None,
    }
}
/// Missionpack frame-table stem for a rogue variant: only brain/floater
/// swap tables (`rogue-brain` / `rogue-float`); the rest keep their base
/// tables, with boss2 reusing `BOSS2_MOVES` under the remapped distances.
pub fn rogue_variant_table_stem(classname: &str) -> Option<&'static str> {
    match classname {
        "monster_brain" => Some("rogue-brain"),
        "monster_floater" => Some("rogue-float"),
        _ => None,
    }
}

/// Rogue brain think callbacks (base brain think plus the rogue duck
/// callbacks `monster_duck_down/hold/up`).
pub const ROGUE_BRAIN_THINK: &[&str] = &[
    "brain_run",
    "brain_duck_down",
    "brain_duck_hold",
    "brain_duck_up",
    "brain_hit_right",
    "brain_hit_left",
    "brain_chest_open",
    "brain_tentacle_attack",
    "brain_chest_closed",
    "brain_dead",
    "monster_duck_down",
    "monster_duck_hold",
    "monster_duck_up",
];
/// Rogue floater think callbacks (base floater think; the fire callback
/// is overridden, the move table drops `floater_move_activate`).
pub const ROGUE_FLOATER_THINK: &[&str] = &[
    "floater_run",
    "floater_dead",
    "floater_fire_blaster",
    "floater_wham",
    "floater_zap",
];
/// Rogue gladiator think callbacks (base gladiator think; only `blocked`
/// is overridden).
pub const ROGUE_GLADIATOR_THINK: &[&str] = &[
    "gladiator_run",
    "gladiator_dead",
    "GaldiatorMelee",
    "GladiatorGun",
];
/// Rogue boss2 think callbacks (base boss2 think plus the rogue rocket /
/// bullet callbacks and the boss-explosion think).
pub const ROGUE_BOSS2_THINK: &[&str] = &[
    "boss2_run",
    "boss2_dead",
    "boss2_reattack_mg",
    "Boss2MachineGun",
    "Boss2Rocket",
    "Boss2PredictiveRocket",
    "boss2_firebullet_right",
    "boss2_firebullet_left",
    "q2:BossExplode",
];
/// Rogue supertank think callbacks (base supertank think, overridden
/// rocket/machine-gun impls, plus the boss-explosion think).
pub const ROGUE_SUPERTANK_THINK: &[&str] = &[
    "supertank_run",
    "supertank_dead",
    "supertank_reattack1",
    "supertankRocket",
    "supertankMachineGun",
    "q2:BossExplode",
];
/// Rogue jorg think callbacks (base jorg think plus the boss-explosion
/// think; `initialize` stamps `ignoreShots`).
pub const ROGUE_JORG_THINK: &[&str] = &[
    "jorg_run",
    "jorg_dead",
    "jorg_reattack1",
    "jorgBFG",
    "jorg_firebullet",
    "q2:BossExplode",
];
/// Rogue makron think callbacks (base makron think plus the makron
/// spawn/torso thinks and the boss-explosion think; `initialize` stamps
/// `ignoreShots`).
pub const ROGUE_MAKRON_THINK: &[&str] = &[
    "makron_run",
    "makron_dead",
    "makron_taunt",
    "makronBFG",
    "MakronSaveloc",
    "MakronRailgun",
    "MakronHyperblaster",
    "q2:base/MakronSpawn",
    "q2:base/makron_torso_think",
    "q2:BossExplode",
];

/// Think callbacks for a rogue base-variant classname (empty for
/// non-variants).
pub fn rogue_variant_think_callbacks(classname: &str) -> Vec<&'static str> {
    match classname {
        "monster_brain" => ROGUE_BRAIN_THINK.to_vec(),
        "monster_floater" => ROGUE_FLOATER_THINK.to_vec(),
        "monster_gladiator" => ROGUE_GLADIATOR_THINK.to_vec(),
        "monster_boss2" => ROGUE_BOSS2_THINK.to_vec(),
        "monster_supertank" => ROGUE_SUPERTANK_THINK.to_vec(),
        "monster_jorg" => ROGUE_JORG_THINK.to_vec(),
        "monster_makron" => ROGUE_MAKRON_THINK.to_vec(),
        _ => Vec::new(),
    }
}
/// Touch callbacks for rogue base variants: none.
pub fn rogue_variant_touch_callbacks(classname: &str) -> Vec<&'static str> {
    let _ = classname;
    Vec::new()
}

/// Rogue brain duck frame (`brainFrame.duck01`, `rogue-brain` table).
pub const ROGUE_BRAIN_DUCK_FRAME: i32 = 146;
/// Rogue brain duck move (`brainDuck`).
pub const ROGUE_BRAIN_DUCK_MOVE: &str = "brain_move_duck";
/// Rogue brain `pain` sound by random (`brnpain1` on `< 0.33` or
/// `>= 0.66`, else `brnpain2`).
pub fn rogue_brain_pain_sound(random: f64) -> &'static str {
    if random < 0.33 || random >= 0.66 {
        "brain/brnpain1.wav"
    } else {
        "brain/brnpain2.wav"
    }
}
/// Rogue brain `pain` move by random (`pain1`/`pain2`/`pain3` on the
/// `< 0.33` / `< 0.66` bands): `None` on skill 3 (the 3s window and
/// `damagedSkin` stay host-bound).
pub fn rogue_brain_pain(random: f64, skill: i32) -> Option<&'static str> {
    if skill == 3 {
        return None;
    }
    Some(if random < 0.33 {
        "brain_move_pain1"
    } else if random < 0.66 {
        "brain_move_pain2"
    } else {
        "brain_move_pain3"
    })
}
/// Rogue floater excluded table move (`floatMoves` filter).
pub const ROGUE_FLOATER_EXCLUDED_MOVE: &str = "floater_move_activate";
/// Whether a floater move is the excluded `activate` move.
pub fn rogue_floater_is_excluded_move(move_name: &str) -> bool {
    move_name == ROGUE_FLOATER_EXCLUDED_MOVE
}
/// Floater `floater_fire_blaster` flash (82) and damage/speed
/// (`fireBlaster(..., 1, 1000, effect)`); `effect` is 64 on frames
/// `attak104` (34) / `attak107` (37), else 0 (`rogue-float` table).
pub const ROGUE_FLOATER_FLASH: i32 = 82;
pub const ROGUE_FLOATER_DAMAGE: f64 = 1.0;
pub const ROGUE_FLOATER_SPEED: f64 = 1000.0;
pub const ROGUE_FLOATER_ATTAK104: i32 = 34;
pub const ROGUE_FLOATER_ATTAK107: i32 = 37;
pub fn rogue_floater_fire_effect(frame: i32) -> i32 {
    if frame == ROGUE_FLOATER_ATTAK104 || frame == ROGUE_FLOATER_ATTAK107 {
        64
    } else {
        0
    }
}
/// Rogue boss2 rocket speed (predictive 750, plain 500) and rocket
/// damage/radius (`fireRocket(..., 50, speed, 70, 50)`).
pub const ROGUE_BOSS2_ROCKET_DAMAGE: f64 = 50.0;
pub const ROGUE_BOSS2_ROCKET_RADIUS: f64 = 70.0;
pub const ROGUE_BOSS2_ROCKET_RADIUS_DAMAGE: f64 = 50.0;
pub const ROGUE_BOSS2_ROCKET_SPEED: f64 = 500.0;
pub const ROGUE_BOSS2_ROCKET_PREDICTIVE_SPEED: f64 = 750.0;
pub fn rogue_boss2_rocket_speed(predictive: bool) -> f64 {
    if predictive {
        ROGUE_BOSS2_ROCKET_PREDICTIVE_SPEED
    } else {
        ROGUE_BOSS2_ROCKET_SPEED
    }
}
/// Rogue boss2 rocket flash for an index (`78 + index`, 0..4).
pub fn rogue_boss2_rocket_flash(index: usize) -> i32 {
    ROGUE_BOSS2_FLASH0 + index as i32
}
/// Rogue boss2 `Boss2Rocket` predictive gate: fires predictively only
/// when the enemy is a player and the 0.9 coin lands.
pub fn rogue_boss2_predictive(enemy_is_player: bool, random: f64) -> bool {
    enemy_is_player && random < 0.9
}
/// Rogue boss2 bullet flashes (right 133 / left 73) and
/// `fireBullet(..., 6, spread, 900, 500, kick)` shape.
pub const ROGUE_BOSS2_BULLET_FLASH_RIGHT: i32 = 133;
pub const ROGUE_BOSS2_BULLET_FLASH_LEFT: i32 = 73;
pub const ROGUE_BOSS2_BULLET_SPEED: f64 = 900.0;
pub const ROGUE_BOSS2_BULLET_RANGE: f64 = 500.0;
pub fn rogue_boss2_bullet_flash(right: bool) -> i32 {
    if right {
        ROGUE_BOSS2_BULLET_FLASH_RIGHT
    } else {
        ROGUE_BOSS2_BULLET_FLASH_LEFT
    }
}
/// Rogue boss2 `checkAttack` flags (`bossCheckAttack(true, true)`).
pub fn rogue_boss2_check_attack_flags() -> (bool, bool) {
    (true, true)
}
/// Rogue boss2 table distances: walk/run 10, attack_pre_mg/mg/post_mg 2,
/// attack_rocket 2 with frame 12 at -5 (`rogueBoss2Distances`).
pub const ROGUE_BOSS2_ATTACK_DIST: f64 = 2.0;
pub fn rogue_boss2_move_distance(move_name: &str, frame_index: usize) -> Option<f64> {
    match move_name {
        "boss2_move_walk" | "boss2_move_run" => Some(ROGUE_BOSS2_DIST),
        "boss2_move_attack_pre_mg" | "boss2_move_attack_mg" | "boss2_move_attack_post_mg" => {
            Some(ROGUE_BOSS2_ATTACK_DIST)
        }
        "boss2_move_attack_rocket" => Some(if frame_index == 12 {
            -5.0
        } else {
            ROGUE_BOSS2_ATTACK_DIST
        }),
        _ => None,
    }
}
/// Rogue supertank machine-gun flash (`64 + frame - attak1_1`, where
/// `attak1_1` is 0 in the base supertank table) and
/// `fireBullet(..., 6, spread, 300, 500, kick)` shape.
pub const ROGUE_SUPERTANK_BULLET_DAMAGE: f64 = 6.0;
pub const ROGUE_SUPERTANK_BULLET_SPEED: f64 = 300.0;
pub const ROGUE_SUPERTANK_BULLET_RANGE: f64 = 500.0;
pub fn rogue_supertank_machinegun_flash(frame: i32) -> i32 {
    64 + frame
}
/// Rogue supertank rocket `fireRocket(..., 50, 500, 70, 50)` shape.
pub const ROGUE_SUPERTANK_ROCKET_SPEED: f64 = 500.0;

/// Fire-spec kernel for a rogue/xatrix `fire*` callback (host creates the
/// projectile through its weapons seam; `flash` is the `monsterFlash`
/// id the callback passes).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VariantFireSpec {
    pub kind: &'static str,
    pub damage: f64,
    pub speed: f64,
    pub effects: i32,
    pub radius: f64,
    pub radius_damage: f64,
    pub kick: f64,
    pub flash: i32,
}
/// Rogue floater `floater_fire_blaster` spec by frame.
pub fn rogue_floater_fire_spec(frame: i32) -> VariantFireSpec {
    VariantFireSpec {
        kind: "blaster",
        damage: ROGUE_FLOATER_DAMAGE,
        speed: ROGUE_FLOATER_SPEED,
        effects: rogue_floater_fire_effect(frame),
        radius: 0.0,
        radius_damage: 0.0,
        kick: 0.0,
        flash: ROGUE_FLOATER_FLASH,
    }
}
/// Rogue boss2 rocket spec for an index and predictive flag.
pub fn rogue_boss2_rocket_spec(index: usize, predictive: bool) -> VariantFireSpec {
    VariantFireSpec {
        kind: "rocket",
        damage: ROGUE_BOSS2_ROCKET_DAMAGE,
        speed: rogue_boss2_rocket_speed(predictive),
        effects: 0,
        radius: ROGUE_BOSS2_ROCKET_RADIUS,
        radius_damage: ROGUE_BOSS2_ROCKET_RADIUS_DAMAGE,
        kick: 0.0,
        flash: rogue_boss2_rocket_flash(index),
    }
}
/// Rogue boss2 `boss2_firebullet_*` / `Boss2MachineGun` bullet spec.
pub fn rogue_boss2_bullet_spec(right: bool) -> VariantFireSpec {
    VariantFireSpec {
        kind: "bullet",
        damage: ROGUE_BOSS2_BULLET_DAMAGE as f64,
        speed: ROGUE_BOSS2_BULLET_SPEED,
        effects: 0,
        radius: 0.0,
        radius_damage: 0.0,
        kick: 0.0,
        flash: rogue_boss2_bullet_flash(right),
    }
}
/// Rogue supertank `supertankRocket` spec by frame.
pub fn rogue_supertank_rocket_spec(frame: i32) -> VariantFireSpec {
    VariantFireSpec {
        kind: "rocket",
        damage: ROGUE_BOSS2_ROCKET_DAMAGE,
        speed: ROGUE_SUPERTANK_ROCKET_SPEED,
        effects: 0,
        radius: ROGUE_BOSS2_ROCKET_RADIUS,
        radius_damage: ROGUE_BOSS2_ROCKET_RADIUS_DAMAGE,
        kick: 0.0,
        flash: rogue_supertank_rocket_flash(frame),
    }
}
/// Rogue supertank `supertankMachineGun` spec by frame.
pub fn rogue_supertank_machinegun_spec(frame: i32) -> VariantFireSpec {
    VariantFireSpec {
        kind: "bullet",
        damage: ROGUE_SUPERTANK_BULLET_DAMAGE,
        speed: ROGUE_SUPERTANK_BULLET_SPEED,
        effects: 0,
        radius: 0.0,
        radius_damage: 0.0,
        kick: 0.0,
        flash: rogue_supertank_machinegun_flash(frame),
    }
}

/// Rogue base-variant definition row (spread of the base
/// brain/floater/gladiator/boss2/supertank/jorg/makron definition):
/// base stats with `expansion = "rogue"`. Accepts a kind (see
/// [`rogue_variant_classname`]).
pub fn rogue_variant_definition_by_kind(
    kind: &str,
) -> Option<crate::q2_foundation::Q2MonsterDefinition> {
    let classname = rogue_variant_classname(kind)?;
    let mut def = base_foundation_definition(classname)?;
    def.expansion = Some("rogue");
    Some(def)
}
/// Rogue base-variant definitions in TS order (brain, floater,
/// gladiator, boss2, supertank, jorg, makron).
pub fn rogue_variant_definitions() -> Vec<crate::q2_foundation::Q2MonsterDefinition> {
    ROGUE_VARIANT_KINDS
        .iter()
        .filter_map(|k| rogue_variant_definition_by_kind(k))
        .collect()
}
/// Executable registration rows: `(classname, kind, initial_move)`
/// (mirror of `live_registrations` in the sibling live layers).
pub fn live_rogue_variant_registrations() -> Vec<(&'static str, &'static str, &'static str)> {
    rogue_variant_definitions()
        .into_iter()
        .map(|d| (d.classname, d.kind, d.initial_move))
        .collect()
}
/// Register the rogue base variants into a director (duplicate-safe).
pub fn register_rogue_variants(
    director: &mut crate::q2_monster_director::Q2MonsterDirector,
) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    for def in rogue_variant_definitions() {
        let _ = director.register(def);
        out.push(def.classname.to_string());
    }
    Ok(out)
}
/// Register the rogue base-variant classnames into a `Q2Foundation`.
pub fn register_rogue_variants_foundation<H: crate::q2_runtime::Q2Host>(
    foundation: &mut crate::q2_runtime::Q2Foundation<H>,
) -> Vec<(&'static str, &'static str, &'static str)> {
    let rows = live_rogue_variant_registrations();
    for (classname, _, _) in &rows {
        foundation.register_classname(classname);
    }
    rows
}

// ---------------------------------------------------------------------------
// Xatrix base variants live layer (`xatrix-variants.ts`,
// `createXatrixBaseVariants`: brain eye tables, xatrix infantry, and the
// power-armor supertank). Brain swaps in the `xatrix-brain` table and
// adds the tongue/laser callbacks merged over the dabeam thinks;
// infantry is a full definition with its own fire/pause callbacks;
// supertank keeps the base table and grants `shield`/400 power armor at
// spawn under spawnflags bit 8 (see [`xatrix_supertank_armor`]).
// HOST REMAINDER: `tongueAllowed` geometry (beyond the range/pitch gate),
// the tongue trace / beam emit / `game.damage` / velocity kick,
// `monsterDabeam` beam spawns, `monsterPowerArmor` /
// `restoreMonsterPowerArmor` inventory writes, `fireBullet` projectile
// creation, `monsterFlash`, and the infantry duck/sidestep state machine
// stay host-bound. Kernels return the exact offset / flash / gate.
// ---------------------------------------------------------------------------

/// Xatrix brain right-eye laser offsets (TS `xatrixBrainRightEye`, 11
/// entries, indexed `frame - walk101`).
pub const XATRIX_BRAIN_RIGHT_EYE: [[f64; 3]; 11] = [
    [0.7467, 0.23837, 34.16769],
    [-1.07639, 0.23837, 33.386372],
    [-1.3355, 5.3343, 32.17717],
    [-0.17536, 8.84637, 30.635479],
    [-2.75759, 7.80461, 30.15086],
    [-5.57509, 5.15284, 30.05616],
    [-7.01755, 3.26247, 30.552521],
    [-7.91574, 0.6388, 33.176189],
    [-3.91539, 8.28573, 33.976349],
    [-0.91354, 10.93303, 34.141811],
    [-0.3699, 8.9239, 34.189079],
];
/// Xatrix brain left-eye laser offsets (TS `xatrixBrainLeftEye`, 11
/// entries, indexed `frame - walk101`).
pub const XATRIX_BRAIN_LEFT_EYE: [[f64; 3]; 11] = [
    [-3.36471, 0.32775, 33.938381],
    [-5.14045, 0.49348, 32.659851],
    [-5.34198, 5.64698, 31.277901],
    [-4.13448, 9.27744, 29.925621],
    [-6.59834, 6.81509, 29.32262],
    [-8.61084, 2.52965, 29.251591],
    [-9.23136, 0.09328, 29.747959],
    [-11.00411, 1.93693, 32.39526],
    [-7.87831, 7.64819, 33.148151],
    [-4.94737, 11.43005, 33.31361],
    [-4.33282, 9.44457, 33.52634],
];
/// Xatrix brain `walk101` frame base in the `xatrix-brain` table.
pub const XATRIX_BRAIN_WALK101: i32 = 0;
/// Xatrix brain laser eye index from an entity frame
/// (`frame - walk101`, `None` outside `0..11`).
pub fn xatrix_brain_eye_index(frame: i32) -> Option<usize> {
    let index = frame - XATRIX_BRAIN_WALK101;
    if (0..XATRIX_BRAIN_EYE_FRAMES as i32).contains(&index) {
        Some(index as usize)
    } else {
        None
    }
}
/// Xatrix brain laser offset for an eye (`left` selects the left table)
/// and frame (`frame - walk101`).
pub fn xatrix_brain_eye_offset(left: bool, frame: i32) -> Option<[f64; 3]> {
    let index = xatrix_brain_eye_index(frame)?;
    Some(if left {
        XATRIX_BRAIN_LEFT_EYE[index]
    } else {
        XATRIX_BRAIN_RIGHT_EYE[index]
    })
}
/// Xatrix brain `brain_laserbeam` flyby sound gate (`rand > 0.8` plays
/// `misc/lasfly.wav`).
pub fn xatrix_brain_laser_sound(random: f64) -> bool {
    random > XATRIX_BRAIN_LASER_SOUND_GATE
}
/// Xatrix brain dabeam spawn shape (`monsterDabeam(..., 1, false)`).
pub const XATRIX_BRAIN_DABEAM_DAMAGE: f64 = 1.0;
pub const XATRIX_BRAIN_DABEAM_MEDIC: bool = false;
/// Xatrix brain `brain_laserbeam_reattack` gate (`rand < 0.5`, visible,
/// enemy alive): the host resets the frame to `walk101`.
pub fn xatrix_brain_reattack(random: f64, visible: bool, enemy_alive: bool) -> bool {
    random < XATRIX_BRAIN_REATTACK_GATE && visible && enemy_alive
}
/// Xatrix brain tongue trace mask (`0x6000003`) and victim velocity kick
/// (`forward * -1200`).
pub const XATRIX_TONGUE_MASK: i32 = 0x6000003;
pub const XATRIX_TONGUE_KICK: f64 = -1200.0;
/// Xatrix brain `pain` sound by random (same bands as the rogue brain).
pub fn xatrix_brain_pain_sound(random: f64) -> &'static str {
    rogue_brain_pain_sound(random)
}
/// Xatrix brain `pain` move by random (no skill gate, unlike the rogue
/// brain; the 3s window and `damagedSkin` stay host-bound).
pub fn xatrix_brain_pain(random: f64) -> &'static str {
    rogue_brain_pain(random, 0).unwrap_or("brain_move_pain1")
}
/// Xatrix brain `pain` window (`painTime = now + 3`).
pub const XATRIX_BRAIN_PAIN_WINDOW: f64 = 3.0;
/// Whether `pain` may fire (`now >= painTime`; `damagedSkin` stays host-bound).
pub fn xatrix_brain_pain_ready(now: f64, pain_time: f64) -> bool {
    now >= pain_time
}
/// Xatrix brain `painTime` stamp.
pub fn xatrix_brain_pain_stamp(now: f64) -> f64 {
    now + XATRIX_BRAIN_PAIN_WINDOW
}
/// Xatrix brain tongue sound / beam effect (`brain/brnatck3.wav`, parasite).
pub const XATRIX_TONGUE_SOUND: &str = "brain/brnatck3.wav";
pub const XATRIX_TONGUE_EFFECT: &str = "parasite";
/// Xatrix brain tongue victim lift (`origin.z + 1`).
pub const XATRIX_TONGUE_LIFT: f64 = 1.0;
/// Xatrix brain tongue `damage` tail args (`36, 8`).
pub const XATRIX_TONGUE_MEANS: i32 = 36;
pub const XATRIX_TONGUE_TAIL: i32 = 8;
/// Xatrix brain tongue top/bottom probe margins (`max.z - 8`, `min.z + 8`).
pub const XATRIX_TONGUE_TOP_MARGIN: f64 = 8.0;
pub const XATRIX_TONGUE_BOTTOM_MARGIN: f64 = 8.0;
/// Xatrix brain `tongueAllowed` pitch wrap (`pitch < -180` adds 360).
pub fn xatrix_tongue_normalize_pitch(pitch: f64) -> f64 {
    if pitch < -180.0 {
        pitch + 360.0
    } else {
        pitch
    }
}
/// `tongueAllowed` with the pitch wrap applied to a raw pitch.
pub fn xatrix_tongue_allowed_normalized(length: f64, raw_pitch: f64) -> bool {
    xatrix_tongue_allowed(length, xatrix_tongue_normalize_pitch(raw_pitch))
}
/// Xatrix brain `brain_tounge_attack` gate: any of the center / top /
/// bottom probes passes (`tongueAllowed` on each).
pub fn xatrix_tongue_any(
    center_len: f64,
    center_pitch: f64,
    top_len: f64,
    top_pitch: f64,
    bottom_len: f64,
    bottom_pitch: f64,
) -> bool {
    xatrix_tongue_allowed(center_len, center_pitch)
        || xatrix_tongue_allowed(top_len, top_pitch)
        || xatrix_tongue_allowed(bottom_len, bottom_pitch)
}
/// Xatrix brain laser flyby sound path and gates (`misc/lasfly.wav` on
/// `rand > 0.8`; reattack on `rand < 0.5`).
pub const XATRIX_BRAIN_LASER_SOUND: &str = "misc/lasfly.wav";
pub const XATRIX_BRAIN_LASER_SOUND_GATE: f64 = 0.8;
pub const XATRIX_BRAIN_REATTACK_GATE: f64 = 0.5;
/// Xatrix brain `brain_laserbeam` eye pair for a frame
/// (`(right, left)`, `frame - walk101`).
pub fn xatrix_brain_laser_eye_pair(frame: i32) -> Option<([f64; 3], [f64; 3])> {
    let index = xatrix_brain_eye_index(frame)?;
    Some((XATRIX_BRAIN_RIGHT_EYE[index], XATRIX_BRAIN_LEFT_EYE[index]))
}
/// Dabeam source think names (`monsterDabeamCallbacks`).
pub const XATRIX_DABEAM_THINK: &[&str] = &["dabeam_hit", "dabeam_free"];
/// Xatrix brain think callbacks (base brain think plus tongue/laser
/// callbacks and the dabeam thinks).
pub const XATRIX_BRAIN_THINK: &[&str] = &[
    "brain_run",
    "brain_duck_down",
    "brain_duck_hold",
    "brain_duck_up",
    "brain_hit_right",
    "brain_hit_left",
    "brain_chest_open",
    "brain_tentacle_attack",
    "brain_chest_closed",
    "brain_dead",
    "brain_tounge_attack",
    "brain_laserbeam",
    "brain_laserbeam_reattack",
    "dabeam_hit",
    "dabeam_free",
];
/// Xatrix infantry think callbacks (the TS `infantryCallbacks` set with
/// the `InfantryMachineGun` fire routing to the xatrix fire kernel).
pub const XATRIX_INFANTRY_THINK: &[&str] = &[
    "infantry_run",
    "infantry_dead",
    "InfantryMachineGun",
    "infantry_set_firetime",
    "infantry_cock_gun",
    "infantry_fire",
];
/// Xatrix supertank think callbacks (base supertank think plus the
/// boss-explosion think; `restore` rebinds the power armor).
pub const XATRIX_SUPERTANK_THINK: &[&str] = &[
    "supertank_run",
    "supertank_dead",
    "supertank_reattack1",
    "supertankRocket",
    "supertankMachineGun",
    "q2:BossExplode",
];
/// Xatrix infantry special-fire frame (`infantryFrame.attak103`,
/// `xatrix-infantry` table; other frames delegate to
/// `InfantryMachineGun`).
pub const XATRIX_INFANTRY_ATTAK103: i32 = 186;
/// Whether an xatrix infantry frame uses the lead-aim special fire.
pub fn xatrix_infantry_is_special_frame(frame: i32) -> bool {
    frame == XATRIX_INFANTRY_ATTAK103
}
/// Xatrix infantry `fireBullet(..., 3, spread, 300, 500, kick)` shape
/// and flash (26).
pub const XATRIX_INFANTRY_FLASH: i32 = 26;
pub const XATRIX_INFANTRY_DAMAGE: f64 = 3.0;
pub const XATRIX_INFANTRY_SPEED: f64 = 300.0;
pub const XATRIX_INFANTRY_RANGE: f64 = 500.0;
/// Xatrix infantry special-fire spec (flash 26).
pub fn xatrix_infantry_fire_spec() -> VariantFireSpec {
    VariantFireSpec {
        kind: "bullet",
        damage: XATRIX_INFANTRY_DAMAGE,
        speed: XATRIX_INFANTRY_SPEED,
        effects: 0,
        radius: 0.0,
        radius_damage: 0.0,
        kick: 0.0,
        flash: XATRIX_INFANTRY_FLASH,
    }
}
/// Xatrix infantry idle sound (`infantry/infidle1.wav`, host-emitted).
pub const XATRIX_INFANTRY_IDLE_SOUND: &str = "infantry/infidle1.wav";
/// Xatrix infantry idle / dodge moves (`infantry_move_fidget` /
/// `infantry_move_duck`).
pub const XATRIX_INFANTRY_IDLE_MOVE: &str = "infantry_move_fidget";
pub const XATRIX_INFANTRY_DUCK_MOVE: &str = "infantry_move_duck";
/// Xatrix infantry idle move.
pub fn xatrix_infantry_idle_move() -> &'static str {
    XATRIX_INFANTRY_IDLE_MOVE
}
/// Xatrix infantry dodge move for a random draw (`None` off the gate).
pub fn xatrix_infantry_dodge_move(random: f64) -> Option<&'static str> {
    if xatrix_infantry_dodge(random) {
        Some(XATRIX_INFANTRY_DUCK_MOVE)
    } else {
        None
    }
}
/// Xatrix infantry special-fire muzzle id and `fireBullet(..., 3, 4, 300,
/// 500, 0)` spread/kick (`muzzleOffset(edition, 26)`).
pub const XATRIX_INFANTRY_MUZZLE: i32 = 26;
pub const XATRIX_INFANTRY_SPREAD: f64 = 4.0;
pub const XATRIX_INFANTRY_KICK: f64 = 0.0;
/// Xatrix infantry special-fire lead factor and view-height fallback
/// (`enemy.velocity * -0.2`, `viewHeight ?? 22`).
pub const XATRIX_INFANTRY_LEAD: f64 = -0.2;
pub const XATRIX_INFANTRY_VIEW_HEIGHT: f64 = 22.0;
/// Xatrix infantry `infantry_set_firetime` scale
/// (`(floor(rand * 16) + 5) * 0.1`).
pub const XATRIX_INFANTRY_PAUSE_SCALE: f64 = 0.1;
/// Xatrix infantry `pauseTime` stamp (`now + pause * 0.1`).
pub fn xatrix_infantry_pause_time(now: f64, random: f64) -> f64 {
    now + (xatrix_infantry_pause(random) as f64) * XATRIX_INFANTRY_PAUSE_SCALE
}
/// Xatrix infantry fire route: `"xatrix"` on the special frame, else the
/// base `InfantryMachineGun` delegation.
pub fn xatrix_infantry_fire_route(frame: i32) -> &'static str {
    if xatrix_infantry_is_special_frame(frame) {
        "xatrix"
    } else {
        "base"
    }
}
/// Xatrix infantry special-fire aim point
/// (`enemy.origin + velocity * LEAD + (0, 0, view_height)`; the host
/// subtracts the muzzle start and normalizes).
pub fn xatrix_infantry_aim_point(
    enemy_origin: [f64; 3],
    enemy_velocity: [f64; 3],
    view_height: f64,
) -> [f64; 3] {
    [
        enemy_origin[0] + enemy_velocity[0] * XATRIX_INFANTRY_LEAD,
        enemy_origin[1] + enemy_velocity[1] * XATRIX_INFANTRY_LEAD,
        enemy_origin[2] + enemy_velocity[2] * XATRIX_INFANTRY_LEAD + view_height,
    ]
}
/// Xatrix supertank power-armor grant (`monsterPowerArmor(shield, 400)`).
pub const XATRIX_SUPERTANK_ARMOR_KIND: &str = "shield";
pub const XATRIX_SUPERTANK_ARMOR_CELLS: i32 = 400;
/// Xatrix supertank `stand` move (`move("supertank_move_stand")`).
pub const XATRIX_SUPERTANK_STAND_MOVE: &str = "supertank_move_stand";
/// Xatrix supertank `initialize` armor grant for a spawnflags value
/// (`None` when bit 8 is clear).
pub fn xatrix_supertank_initialize(spawnflags: i32) -> Option<(&'static str, i32)> {
    if xatrix_supertank_armor(spawnflags) {
        Some((XATRIX_SUPERTANK_ARMOR_KIND, XATRIX_SUPERTANK_ARMOR_CELLS))
    } else {
        None
    }
}
/// Xatrix supertank `restore` gate (rebinds the shield power armor when
/// bit 8 is set).
pub fn xatrix_supertank_restore(spawnflags: i32) -> bool {
    xatrix_supertank_armor(spawnflags)
}

/// Xatrix base-variant classnames in TS `createXatrixBaseVariants` order.
pub const XATRIX_VARIANT_CLASSNAMES: &[&str] =
    &["monster_brain", "monster_infantry", "monster_supertank"];
/// Whether a classname is a xatrix base-variant override (classname
/// gate, unlike [`is_xatrix_variant`] which is kind-based).
pub fn is_live_xatrix_variant(classname: &str) -> bool {
    XATRIX_VARIANT_CLASSNAMES.contains(&classname)
}
/// Xatrix variant classname for a kind (`XATRIX_VARIANT_KINDS`).
pub fn xatrix_variant_classname(kind: &str) -> Option<&'static str> {
    match kind {
        "brain" => Some("monster_brain"),
        "infantry" => Some("monster_infantry"),
        "supertank" => Some("monster_supertank"),
        _ => None,
    }
}
/// Xatrix variant kind for a classname (`None` for non-variants).
pub fn xatrix_variant_kind(classname: &str) -> Option<&'static str> {
    match classname {
        "monster_brain" => Some("brain"),
        "monster_infantry" => Some("infantry"),
        "monster_supertank" => Some("supertank"),
        _ => None,
    }
}
/// Missionpack frame-table stem for a xatrix variant: brain/infantry swap
/// tables (`xatrix-brain` / `xatrix-infantry`); supertank keeps its base
/// table.
pub fn xatrix_variant_table_stem(classname: &str) -> Option<&'static str> {
    match classname {
        "monster_brain" => Some("xatrix-brain"),
        "monster_infantry" => Some("xatrix-infantry"),
        _ => None,
    }
}
/// Xatrix brain definition row (spread of the base brain definition with
/// `hasRangedAttack = true` and `expansion = "xatrix"`).
pub fn xatrix_brain_definition() -> crate::q2_foundation::Q2MonsterDefinition {
    let mut def = base_foundation_definition("monster_brain").unwrap_or(
        crate::q2_foundation::Q2MonsterDefinition {
            classname: "monster_brain",
            kind: "brain",
            model: "models/monsters/brain/tris.md2",
            health: 300.0,
            gib_health: -150.0,
            mass: 400.0,
            bounds_min: crate::q2_foundation::NORMAL_BOUNDS_MIN,
            bounds_max: crate::q2_foundation::NORMAL_BOUNDS_MAX,
            scale: 1.0,
            initial_move: "brain_move_stand",
            has_melee: true,
            has_ranged: false,
            blind_fire: false,
            skin: 0,
            count: 0,
            expansion: None,
        },
    );
    def.has_ranged = true;
    def.expansion = Some("xatrix");
    def
}
/// Xatrix infantry definition row (the TS `xatrixInfantryDefinition`:
/// 100/-40/200, `infantry_move_stand`, built-in infantry stats with
/// `expansion = "xatrix"`).
pub fn xatrix_infantry_definition() -> crate::q2_foundation::Q2MonsterDefinition {
    let mut def = base_foundation_definition("monster_infantry").unwrap_or(
        crate::q2_foundation::Q2MonsterDefinition {
            classname: "monster_infantry",
            kind: "infantry",
            model: "models/monsters/infantry/tris.md2",
            health: 100.0,
            gib_health: -40.0,
            mass: 200.0,
            bounds_min: crate::q2_foundation::NORMAL_BOUNDS_MIN,
            bounds_max: crate::q2_foundation::NORMAL_BOUNDS_MAX,
            scale: 1.0,
            initial_move: "infantry_move_stand",
            has_melee: false,
            has_ranged: true,
            blind_fire: false,
            skin: 0,
            count: 0,
            expansion: None,
        },
    );
    def.expansion = Some("xatrix");
    def
}
/// Xatrix supertank definition row (spread of the base supertank
/// definition with `expansion = "xatrix"`; `stand` is
/// `move("supertank_move_stand")` and `initialize`/`restore` grant and
/// rebind the shield power armor under [`xatrix_supertank_armor`]).
pub fn xatrix_supertank_definition() -> crate::q2_foundation::Q2MonsterDefinition {
    let mut def = base_foundation_definition("monster_supertank").unwrap_or(
        crate::q2_foundation::Q2MonsterDefinition {
            classname: "monster_supertank",
            kind: "supertank",
            model: "models/monsters/boss1/tris.md2",
            health: 1500.0,
            gib_health: -500.0,
            mass: 800.0,
            bounds_min: crate::q2_foundation::TANK_BOUNDS_MIN,
            bounds_max: crate::q2_foundation::TANK_BOUNDS_MAX,
            scale: 1.0,
            initial_move: "supertank_move_stand",
            has_melee: true,
            has_ranged: true,
            blind_fire: false,
            skin: 0,
            count: 0,
            expansion: None,
        },
    );
    def.expansion = Some("xatrix");
    def
}
/// Xatrix base-variant definition row by kind.
pub fn xatrix_variant_definition_by_kind(
    kind: &str,
) -> Option<crate::q2_foundation::Q2MonsterDefinition> {
    let classname = xatrix_variant_classname(kind)?;
    let _ = classname;
    match kind {
        "brain" => Some(xatrix_brain_definition()),
        "infantry" => Some(xatrix_infantry_definition()),
        "supertank" => Some(xatrix_supertank_definition()),
        _ => None,
    }
}
/// Xatrix base-variant definitions in TS order (brain, infantry,
/// supertank).
pub fn xatrix_variant_definitions() -> Vec<crate::q2_foundation::Q2MonsterDefinition> {
    XATRIX_VARIANT_KINDS
        .iter()
        .filter_map(|k| xatrix_variant_definition_by_kind(k))
        .collect()
}
/// Executable registration rows: `(classname, kind, initial_move)`.
pub fn live_xatrix_variant_registrations() -> Vec<(&'static str, &'static str, &'static str)> {
    xatrix_variant_definitions()
        .into_iter()
        .map(|d| (d.classname, d.kind, d.initial_move))
        .collect()
}
/// Think callbacks for a xatrix base-variant classname (empty for
/// non-variants).
pub fn xatrix_variant_think_callbacks(classname: &str) -> Vec<&'static str> {
    match classname {
        "monster_brain" => XATRIX_BRAIN_THINK.to_vec(),
        "monster_infantry" => XATRIX_INFANTRY_THINK.to_vec(),
        "monster_supertank" => XATRIX_SUPERTANK_THINK.to_vec(),
        _ => Vec::new(),
    }
}
/// Touch callbacks for xatrix base variants: none.
pub fn xatrix_variant_touch_callbacks(classname: &str) -> Vec<&'static str> {
    let _ = classname;
    Vec::new()
}
/// Register the xatrix base variants into a director (duplicate-safe).
pub fn register_xatrix_variants(
    director: &mut crate::q2_monster_director::Q2MonsterDirector,
) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    for def in xatrix_variant_definitions() {
        let _ = director.register(def);
        out.push(def.classname.to_string());
    }
    Ok(out)
}
/// Register the xatrix base-variant classnames into a `Q2Foundation`.
pub fn register_xatrix_variants_foundation<H: crate::q2_runtime::Q2Host>(
    foundation: &mut crate::q2_runtime::Q2Foundation<H>,
) -> Vec<(&'static str, &'static str, &'static str)> {
    let rows = live_xatrix_variant_registrations();
    for (classname, _, _) in &rows {
        foundation.register_classname(classname);
    }
    rows
}
/// Spawn dispatch for the live variant/jumper classnames: the species
/// row for a classname, verifying the missionpack frame table has the
/// initial move (`None` means the host must fall back). Stricter sibling
/// of [`attack_dispatch`], which covers the carrier/fixbot/turret/medic
/// kernels; this covers the jumper and variant classnames.
pub fn live_variant_attack_dispatch(classname: &str) -> Option<&'static str> {
    let stem = rogue_jumper_table_stem(classname)
        .or_else(|| rogue_variant_table_stem(classname))
        .or_else(|| xatrix_variant_table_stem(classname))?;
    let row = species(classname)?;
    let initial = row.initial_move;
    if initial.is_empty() {
        return None;
    }
    if missionpack_move(stem, initial).is_some() {
        Some(initial)
    } else {
        None
    }
}
/// Think dispatch for the live variant/jumper classnames (the jumper /
/// variant think tables above; empty for non-variants).
pub fn live_variant_think_dispatch(classname: &str) -> Vec<&'static str> {
    if is_live_rogue_jumper(classname) {
        rogue_jumper_think_callbacks(classname)
    } else if is_live_rogue_variant(classname) {
        rogue_variant_think_callbacks(classname)
    } else if is_live_xatrix_variant(classname) {
        xatrix_variant_think_callbacks(classname)
    } else {
        Vec::new()
    }
}

/// Floater sliding-attack `lefty` flip gate (`random <= 0.5` flips
/// `state.lefty` in the sliding branch of `attack`).
pub fn rogue_floater_lefty_flip(random: f64) -> bool {
    random <= 0.5
}
/// Xatrix infantry `infantry_fire` hold-frame gate (`now < pauseTime`
/// after the fire callback).
pub fn xatrix_infantry_hold(now: f64, pause_time: f64) -> bool {
    now < pause_time
}
/// Xatrix brain `attack` entry gate (`random >= 0.8` returns without
/// moving; the distance band is [`xatrix_brain_attack`]).
pub fn xatrix_brain_attack_allowed(random: f64) -> bool {
    random < 0.8
}
