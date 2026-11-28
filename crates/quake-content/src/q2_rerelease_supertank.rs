// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 rerelease supertank/gladiator/arachnid kernels. Pure core of
//! `src/content/q2/rerelease/monsters/supertank.ts`, `gladiator.ts`, and
//! `arachnid.ts` over their base definitions. AI wiring, trace, and weapons
//! stay host-bound.

/// Supertank base species stats.
pub const SUPERTANK_HEALTH: f64 = 1500.0;
pub const SUPERTANK_GIB: f64 = -500.0;
pub const SUPERTANK_MASS: f64 = 800.0;
pub const SUPERTANK_SCALE: f64 = 1.0;
pub const SUPERTANK_MODEL: &str = "models/monsters/boss1/tris.md2";
pub const SUPERTANK_CLASSNAME: &str = "monster_supertank";
pub const SUPERTANK_KIND: &str = "supertank";
pub const SUPERTANK_INITIAL_MOVE: &str = "supertank_move_stand";
/// Supertank power armor default (400 cells, capacity floor 400).
pub const SUPERTANK_ARMOR: f64 = 400.0;
/// Supertank attack ranges: chain 540, grenade 350, height 120.
pub const SUPERTANK_CHAIN_RANGE: f64 = 540.0;
pub const SUPERTANK_GRENADE_RANGE: f64 = 350.0;
pub const SUPERTANK_GRENADE_HEIGHT: f64 = 120.0;
/// Supertank pain: <=10 pain1, <=25 pain2, else pain3.
pub fn supertank_pain(damage: f64) -> &'static str {
    if damage <= 10.0 {
        "supertank_move_pain1"
    } else if damage <= 25.0 {
        "supertank_move_pain2"
    } else {
        "supertank_move_pain3"
    }
}

/// Gladiator base species stats.
pub const GLADIATOR_HEALTH: f64 = 400.0;
pub const GLADIATOR_GIB: f64 = -175.0;
pub const GLADIATOR_MASS: f64 = 400.0;
pub const GLADIATOR_SCALE: f64 = 1.0;
pub const GLADIATOR_MODEL: &str = "models/monsters/gladiatr/tris.md2";
pub const GLADIATOR_CLASSNAME: &str = "monster_gladiator";
pub const GLADIATOR_KIND: &str = "gladiator";
pub const GLADIATOR_INITIAL_MOVE: &str = "gladiator_move_stand";
/// Gladiator boss override (gladb) + power armor (250 cells, shield type 2).
pub const GLADB_HEALTH: f64 = 250.0;
pub const GLADB_MASS: f64 = 350.0;
pub const GLADB_CLASSNAME: &str = "monster_gladb";
pub const GLADB_ARMOR_CELLS: f64 = 250.0;
pub const GLADB_ARMOR_TYPE: f64 = 2.0;
/// Rerelease gladiator bounds (`rerelease/m_gladiator.cpp`: `{-32, -32, -24}..{32, 32, 42}`).
pub const GLADIATOR_RR_BOUNDS_MIN: [f64; 3] = [-32.0, -32.0, -24.0];
pub const GLADIATOR_RR_BOUNDS_MAX: [f64; 3] = [32.0, 32.0, 42.0];

/// Arachnid species stats.
pub const ARACHNID_HEALTH: f64 = 1000.0;
pub const ARACHNID_GIB: f64 = -200.0;
pub const ARACHNID_MASS: f64 = 450.0;
pub const ARACHNID_SCALE: f64 = 1.0;
pub const ARACHNID_MODEL: &str = "models/monsters/arachnid/tris.md2";
pub const ARACHNID_CLASSNAME: &str = "monster_arachnid";
pub const ARACHNID_KIND: &str = "arachnid";
pub const ARACHNID_INITIAL_MOVE: &str = "arachnid_move_stand";
/// Arachnid melee within 80; up-attack when enemy 150+ above.
pub const ARACHNID_MELEE: f64 = 80.0;
pub const ARACHNID_UP_ATTACK: f64 = 150.0;
/// Arachnid rail: damage 35, range 100.
pub const ARACHNID_RAIL_DAMAGE: f64 = 35.0;
pub const ARACHNID_RAIL_RANGE: f64 = 100.0;
/// Arachnid melee hit cooldown (1s).
pub const ARACHNID_MELEE_HIT: (f64, f64) = (15.0, 50.0);

// ---------------------------------------------------------------------------
// Live execution layer: think/attack/pain/die state machines over the
// director host (`Q2MonsterDirector` + `Q2MonsterHost`), mirroring
// `supertank.ts`, `gladiator.ts` and `arachnid.ts`. Pure `dispatch_*`
// kernels are callable without a host; `execute_*` functions draw host
// randomness/reads, consult them, then apply the result through the
// director/host seam. World trace, `fire*` weapon calls, muzzleflash
// projection and gib spawning stay host-bound.
// ---------------------------------------------------------------------------

use crate::q2_base_common::CORPSE_BOUNDS;
use crate::q2_base_monster_defs::{SUPERTANK_BOUNDS_MAX, SUPERTANK_BOUNDS_MIN};
use crate::q2_foundation::Q2MonsterDefinition;
use crate::q2_foundation_muzzle::muzzle_offset;
use crate::q2_monster_director::{project_flash, Q2MonsterDirector, Q2MonsterHost};
use crate::q2_rerelease_frames::SUPERTANK_FRAME_MAP;

/// Supertank named callbacks (base `supertankDefinition.callbacks` +
/// rerelease overrides + boss source think).
pub const SUPERTANK_THINK: &[&str] = &[
    "supertank_run",
    "TreadSound",
    "BossExplode",
    "BossLoop",
    "supertank_dead",
    "supertank_reattack1",
    "supertankMachineGun",
    "supertankRocket",
    "supertankGrenade",
    "BossExplode_think",
];
/// Gladiator named callbacks (rerelease rail/plasma/shrink + base melee).
pub const GLADIATOR_THINK: &[&str] = &[
    "gladiator_run",
    "gladiator_dead",
    "gladiator_cleaver_swing",
    "GaldiatorMelee",
    "GladiatorMelee",
    "GladiatorGun",
    "gladbGun",
    "gladbGun_check",
    "gladiator_shrink",
];
/// Arachnid named callbacks.
pub const ARACHNID_THINK: &[&str] = &[
    "arachnid_run",
    "arachnid_dead",
    "arachnid_footstep",
    "arachnid_melee_charge",
    "arachnid_melee_hit",
    "arachnid_charge_rail",
    "arachnid_rail",
];

/// Look up one named frame in the supertank frame map.
fn supertank_frame(name: &str) -> i32 {
    SUPERTANK_FRAME_MAP
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, v)| *v)
        .unwrap_or(i32::MIN)
}

/// Supertank machinegun flash id (`64 + frame - attak1_1`).
pub fn supertank_machinegun_flash(frame: i32) -> i32 {
    64 + frame - supertank_frame("attak1_1")
}

/// Supertank rocket flash id (70/71/72 by frame attak2_8/attak2_11).
pub fn supertank_rocket_flash(frame: i32) -> i32 {
    if frame == supertank_frame("attak2_8") {
        70
    } else if frame == supertank_frame("attak2_11") {
        71
    } else {
        72
    }
}

/// Supertank grenade flash id (261/262 by frame attak4_1).
pub fn supertank_grenade_flash(frame: i32) -> i32 {
    if frame == supertank_frame("attak4_1") {
        261
    } else {
        262
    }
}

/// Supertank machinegun shot spec `(damage, spread, speed, range)`.
pub const SUPERTANK_MG_SHOT: (f64, f64, f64, f64) = (6.0, 4.0, 900.0, 1500.0);
/// Supertank rocket shot spec `(damage, speed, radius, kick)`.
pub const SUPERTANK_ROCKET_SHOT: (f64, f64, f64, f64) = (50.0, 750.0, 70.0, 50.0);
/// Supertank heat-rocket shot spec (spawnflag 8).
pub const SUPERTANK_HEAT_ROCKET_SHOT: (f64, f64, f64, f64) = (40.0, 500.0, 60.0, 40.0);
/// Supertank grenade shot spec `(damage, speed, fuse, radius)`.
pub const SUPERTANK_GRENADE_SHOT: (f64, f64, f64, f64) = (50.0, 500.0, 2.5, 90.0);
/// Supertank grenade speed ladder (500..1000 step 100).
pub fn supertank_grenade_speeds() -> [f64; 5] {
    [500.0, 600.0, 700.0, 800.0, 900.0]
}
/// Supertank pain sound by damage band.
pub fn supertank_pain_sound(damage: f64) -> &'static str {
    if damage <= 10.0 {
        "bosstank/btkpain1.wav"
    } else if damage <= 25.0 {
        "bosstank/btkpain3.wav"
    } else {
        "bosstank/btkpain2.wav"
    }
}
/// Supertank death sound.
pub const SUPERTANK_DEATH_SOUND: &str = "bosstank/btkdeth1.wav";
/// Supertank chain reattack stamp: `now + 1.5 + random * 1.2`.
pub fn supertank_chain_timestamp(now: f64, random: f64) -> f64 {
    now + 1.5 + random * 1.2
}
/// Supertank pain window (3s).
pub const SUPERTANK_PAIN_WINDOW: f64 = 3.0;
/// Supertank pain gate (chainfist-aware, pre frame-window check).
pub fn supertank_pain_gate(chainfist: bool, damage: f64, random: f64) -> bool {
    if !chainfist && damage <= 25.0 && random < 0.2 {
        return false;
    }
    true
}
/// Supertank pain frame block (rocket band attak2_1..attak2_14).
pub fn supertank_pain_frame_blocked(frame: i32) -> bool {
    frame >= supertank_frame("attak2_1") && frame <= supertank_frame("attak2_14")
}
/// Supertank `BossLoop`: decrements count, then clears the N64 flag.
pub fn supertank_boss_loop(spawnflags: i32, count: i32) -> (i32, i32) {
    if (spawnflags & 16) == 0 {
        return (spawnflags, count);
    }
    if count != 0 {
        (spawnflags, count - 1)
    } else {
        (spawnflags & !16, count)
    }
}
/// Supertank boss5 skin/gate (spawnflag 8 + skin 2).
pub fn supertank_boss5_spawns(spawnflags: i32) -> (i32, i32) {
    (spawnflags | 8, 2)
}
/// Supertank N64 gate (spawnflag 16).
pub fn supertank_n64(spawnflags: i32) -> bool {
    (spawnflags & 16) != 0
}
/// Supertank `die`: gib or already dead yields no move; boss flag keeps death.
pub fn supertank_die_move(should_gib: bool, already_dead: bool) -> Option<&'static str> {
    if should_gib || already_dead {
        None
    } else {
        Some("supertank_move_death")
    }
}
/// Supertank `run`.
pub fn supertank_run(stand_ground: bool) -> &'static str {
    if stand_ground {
        "supertank_move_stand"
    } else {
        "supertank_move_run"
    }
}
/// Supertank attack routing over clear shots.
pub fn supertank_attack(
    range: f64,
    delta_z: f64,
    chain: bool,
    rocket: bool,
    grenade: bool,
    random: f64,
    random2: f64,
) -> Option<&'static str> {
    if chain && (!rocket || range <= SUPERTANK_CHAIN_RANGE || random < 0.3) {
        if grenade
            && (range >= SUPERTANK_GRENADE_RANGE
                || delta_z > SUPERTANK_GRENADE_HEIGHT
                || random2 < 0.2)
        {
            return Some("supertank_move_attack4");
        }
        return Some("supertank_move_attack1");
    }
    if rocket {
        return Some(
            if grenade && (delta_z > SUPERTANK_GRENADE_HEIGHT || random < 0.2) {
                "supertank_move_attack4"
            } else {
                "supertank_move_attack2"
            },
        );
    }
    if grenade {
        return Some("supertank_move_attack4");
    }
    None
}
/// Supertank `reattack1`: timestamp or coin keeps the chain firing.
pub fn supertank_reattack(visible: bool, timestamp: f64, now: f64, random: f64) -> &'static str {
    if visible && (timestamp >= now || random < 0.3) {
        "supertank_move_attack1"
    } else {
        "supertank_move_end_attack1"
    }
}

/// Gladiator rail/plasma specs.
pub const GLADIATOR_RAIL_SHOT: (f64, f64) = (50.0, 100.0);
/// Gladb plasma `(damage, speed, spread, spare)`: late shots are weaker.
pub fn gladb_plasma_params(late: bool) -> (f64, f64, f64, f64) {
    if late {
        (17.0, 725.0, 22.0, 22.0)
    } else {
        (35.0, 725.0, 45.0, 45.0)
    }
}
/// Gladiator plasma `later` gate: frames past `attack3`.
pub fn gladb_plasma_late(frame: i32) -> bool {
    use crate::q2_rerelease_frames::GLADIATOR_FRAME_MAP;
    let attack3 = GLADIATOR_FRAME_MAP
        .iter()
        .find(|(n, _)| *n == "attack3")
        .map(|(_, v)| *v)
        .unwrap_or(i32::MIN);
    frame > attack3
}
/// Gladiator attack shot sound (style 1 is the plasma variant).
pub fn gladiator_attack_sound(is_gladb: bool) -> &'static str {
    if is_gladb {
        "weapons/plasshot.wav"
    } else {
        "gladiator/railgun.wav"
    }
}
/// Gladiator `run` (rerelease inherits base `run`).
pub fn gladiator_run(stand_ground: bool) -> &'static str {
    if stand_ground {
        "gladiator_move_stand"
    } else {
        "gladiator_move_run"
    }
}
/// Gladiator `attack`: gun only when clear shot and outside melee band.
/// `None` defers to the melee path, mirroring the TS early return.
pub fn gladiator_attack(
    distance: f64,
    melee_ready: bool,
    clear_shot: bool,
    is_gladb: bool,
) -> Option<&'static str> {
    if (distance <= 112.0 && melee_ready) || !clear_shot {
        return None;
    }
    Some(if is_gladb {
        "gladb_move_attack_gun"
    } else {
        "gladiator_move_attack_gun"
    })
}
/// Gladiator `pain` move (airborne uses the air variant).
pub fn gladiator_pain(airborne: bool) -> &'static str {
    if airborne {
        "gladiator_move_pain_air"
    } else {
        "gladiator_move_pain"
    }
}
/// Gladiator `die`: gib or already dead yields no move.
pub fn gladiator_die_move(should_gib: bool, already_dead: bool) -> Option<&'static str> {
    if should_gib || already_dead {
        None
    } else {
        Some("gladiator_move_death")
    }
}
/// Gladiator melee cooldown stamp: miss stamps `now + 1.5`, hit stamps nothing.
pub fn gladiator_melee_stamp(hit: bool, now: f64) -> Option<f64> {
    if hit {
        None
    } else {
        Some(now + 1.5)
    }
}
/// Gladiator melee shot spec (offset/damage/kick).
pub const GLADIATOR_MELEE_SHOT: ([f64; 3], f64, f64) = ([80.0, 0.0, -4.0], 20.0, 300.0);
/// Gladiator melee swing sound (hit/miss).
pub fn gladiator_melee_sound(hit: bool) -> &'static str {
    if hit {
        "gladiator/melee2.wav"
    } else {
        "gladiator/melee3.wav"
    }
}

/// Arachnid rail specs: down/up flash ids, damage/speed.
pub const ARACHNID_RAIL_FLASH: [i32; 4] = [228, 229, 230, 231];
/// Arachnid rail flash by frame (`rails8` / `rails_up7` / `rails_up11`).
pub fn arachnid_rail_flash(frame: i32) -> i32 {
    use crate::q2_rerelease_frames::ARACHNID_FRAME_MAP;
    let f = |n: &str| {
        ARACHNID_FRAME_MAP
            .iter()
            .find(|(x, _)| *x == n)
            .map(|(_, v)| *v)
            .unwrap_or(i32::MIN)
    };
    if frame == f("rails8") {
        ARACHNID_RAIL_FLASH[1]
    } else if frame == f("rails_up7") {
        ARACHNID_RAIL_FLASH[2]
    } else if frame == f("rails_up11") {
        ARACHNID_RAIL_FLASH[3]
    } else {
        ARACHNID_RAIL_FLASH[0]
    }
}
/// Arachnid `run`.
pub fn arachnid_run(stand_ground: bool) -> &'static str {
    if stand_ground {
        "arachnid_move_stand"
    } else {
        "arachnid_move_run"
    }
}
/// Arachnid `attack`: melee within 80, else up-attack when enemy 150+ above.
pub fn arachnid_attack(distance: f64, melee_ready: bool, height_delta: f64) -> &'static str {
    if melee_ready && distance < ARACHNID_MELEE {
        "arachnid_melee"
    } else if height_delta > ARACHNID_UP_ATTACK {
        "arachnid_attack_up1"
    } else {
        "arachnid_attack1"
    }
}
/// Arachnid `pain` move (coin flip). `now < painTime` gate stays host-side.
pub fn arachnid_pain(random: f64) -> &'static str {
    if random < 0.5 {
        "arachnid_move_pain1"
    } else {
        "arachnid_move_pain2"
    }
}
/// Arachnid `die`: gib or already dead yields no move.
pub fn arachnid_die_move(should_gib: bool, already_dead: bool) -> Option<&'static str> {
    if should_gib || already_dead {
        None
    } else {
        Some("arachnid_move_death")
    }
}
/// Arachnid melee hit cooldown (1s).
pub fn arachnid_melee_stamp(hit: bool, now: f64) -> Option<f64> {
    if hit {
        None
    } else {
        Some(now + 1.0)
    }
}

/// Live registration rows for this file: (classname, think seed, initial move).
pub fn live_registrations() -> Vec<(&'static str, &'static str, &'static str)> {
    vec![
        (
            "monster_supertank",
            "supertank_reattack1",
            SUPERTANK_INITIAL_MOVE,
        ),
        (
            "monster_boss5",
            "supertank_reattack1",
            SUPERTANK_INITIAL_MOVE,
        ),
        ("monster_arachnid", "arachnid_run", ARACHNID_INITIAL_MOVE),
        ("monster_gladiator", "gladiator_run", GLADIATOR_INITIAL_MOVE),
        ("monster_gladb", "gladiator_run", GLADIATOR_INITIAL_MOVE),
    ]
}

/// Whether a classname is in this file's live set.
pub fn is_live(classname: &str) -> bool {
    live_registrations().iter().any(|(c, _, _)| *c == classname)
}

/// Supertank definition row (TS `createRereleaseSupertankDefinitions`
/// first element, `{ ...supertankDefinition, moves, blocked, ... }` over
/// the base row). Ranged-only, no blind fire; bounds/scale/kind reuse
/// the file constants and [`crate::q2_base_monster_defs::SUPERTANK_BOUNDS_*`].
pub fn supertank_definition() -> Q2MonsterDefinition {
    Q2MonsterDefinition {
        classname: SUPERTANK_CLASSNAME,
        kind: SUPERTANK_KIND,
        model: SUPERTANK_MODEL,
        health: SUPERTANK_HEALTH,
        gib_health: SUPERTANK_GIB,
        mass: SUPERTANK_MASS,
        bounds_min: SUPERTANK_BOUNDS_MIN,
        bounds_max: SUPERTANK_BOUNDS_MAX,
        scale: SUPERTANK_SCALE,
        initial_move: SUPERTANK_INITIAL_MOVE,
        has_melee: false,
        has_ranged: true,
        blind_fire: false,
        skin: 0,
        count: 0,
        expansion: Some("rerelease"),
    }
}

/// Boss5 definition row (TS second element, `{ ...tank, classname:
/// "monster_boss5" }`). Kind stays `"supertank"` (the TS spread only
/// overrides the classname); the `spawnflags |= 8` + `skin = 2` spawn
/// gate runs in [`execute_supertank_boss5_initialize`], not in the row.
pub fn boss5_definition() -> Q2MonsterDefinition {
    let mut def = supertank_definition();
    def.classname = "monster_boss5";
    def
}

/// Both `createRereleaseSupertankDefinitions` rows, in TS order
/// (supertank, boss5).
pub fn supertank_definitions() -> Vec<Q2MonsterDefinition> {
    vec![supertank_definition(), boss5_definition()]
}

/// TS `createRereleaseSupertankDefinitions(weapons, isN64)` assembly.
/// `weapons` (`fire*` calls) stay host-bound; `is_n64` selects the
/// spawn-time initialize path ([`execute_supertank_initialize`]) and
/// does not change the rows, which are identical to
/// [`supertank_definitions`].
pub fn create_rerelease_supertank_definitions(is_n64: bool) -> Vec<Q2MonsterDefinition> {
    let _ = is_n64;
    supertank_definitions()
}

/// Rerelease gladiator definition row (`maxs.z = 42.0` per `rerelease/m_gladiator.cpp`).
pub fn gladiator_definition() -> Q2MonsterDefinition {
    Q2MonsterDefinition {
        classname: GLADIATOR_CLASSNAME,
        kind: GLADIATOR_KIND,
        model: GLADIATOR_MODEL,
        health: GLADIATOR_HEALTH,
        gib_health: GLADIATOR_GIB,
        mass: GLADIATOR_MASS,
        bounds_min: GLADIATOR_RR_BOUNDS_MIN,
        bounds_max: GLADIATOR_RR_BOUNDS_MAX,
        scale: GLADIATOR_SCALE,
        initial_move: GLADIATOR_INITIAL_MOVE,
        has_melee: true,
        has_ranged: true,
        blind_fire: false,
        skin: 0,
        count: 0,
        expansion: Some("rerelease"),
    }
}

/// Rerelease gladb definition row (`monster_gladb`, shares Rerelease gladiator `42.0` top bound).
pub fn gladb_definition() -> Q2MonsterDefinition {
    let mut def = gladiator_definition();
    def.classname = GLADB_CLASSNAME;
    def.health = GLADB_HEALTH;
    def.mass = GLADB_MASS;
    def
}

/// Both Rerelease gladiator definitions (`gladiator`, `gladb`).
pub fn gladiator_definitions() -> Vec<Q2MonsterDefinition> {
    vec![gladiator_definition(), gladb_definition()]
}

/// Think callback names for the host scheduler.
pub fn think_callbacks() -> Vec<&'static str> {
    SUPERTANK_THINK.to_vec()
}

/// Register the supertank definitions into a director (duplicate-safe).
/// Register before the `execute_*` frame callbacks.
pub fn register_supertank(director: &mut Q2MonsterDirector) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    for def in supertank_definitions() {
        let _ = director.register(def);
        out.push(def.classname.to_string());
    }
    Ok(out)
}

fn live_state(director: &Q2MonsterDirector, actor: u32) -> Option<(String, String, i32, i32)> {
    director
        .get(actor)
        .map(|m| (m.classname.clone(), m.kind.clone(), m.spawnflags, m.frame))
}

fn distance_and_delta(
    director: &Q2MonsterDirector,
    actor: u32,
    host: &dyn Q2MonsterHost,
) -> Option<(f64, f64, bool)> {
    let m = director.get(actor)?;
    let enemy = m.enemy?;
    let origin = host.origin(actor);
    let e_origin = host.origin(enemy);
    let dx = e_origin[0] - origin[0];
    let dy = e_origin[1] - origin[1];
    let dz = e_origin[2] - origin[2];
    let distance = (dx * dx + dy * dy + dz * dz).sqrt();
    Some((distance, dz, true))
}

fn trace_clear(
    director: &Q2MonsterDirector,
    actor: u32,
    host: &dyn Q2MonsterHost,
    mask: i32,
) -> bool {
    let m = match director.get(actor) {
        Some(m) => m,
        None => return false,
    };
    let enemy = match m.enemy {
        Some(e) => e,
        None => return false,
    };
    let from = host.origin(actor);
    let to = host.origin(enemy);
    host.trace_visible(from, to, actor, mask).fraction >= 0.5
}

/// Executable supertank/boss5 `run`: stand-ground move.
pub fn execute_supertank_run(
    director: &mut Q2MonsterDirector,
    actor: u32,
    _host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let stand_ground = director.get(actor)?.stand_ground;
    let mv = supertank_run(stand_ground);
    director.set_move(actor, mv);
    Some(mv)
}

/// Executable supertank `attack` over clear-ray routing. Muzzle-offset
/// precision stays host-bound: clear shots are eye-to-eye traces here.
pub fn execute_supertank_attack(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let (_, _, _, _) = live_state(director, actor)?;
    let (range, delta_z, _) = distance_and_delta(director, actor, &*host)?;
    let chain = trace_clear(director, actor, &*host, 0x46004003);
    let rocket = trace_clear(director, actor, &*host, 0x46004003);
    let grenade = trace_clear(director, actor, &*host, 0x46004003);
    let random = host.random();
    let random2 = host.random();
    let mv = supertank_attack(range, delta_z, chain, rocket, grenade, random, random2)?;
    if mv == "supertank_move_attack1" {
        let now = host.now();
        let stamp = supertank_chain_timestamp(now, host.random());
        if let Some(m) = director.get_mut(actor) {
            m.timestamp = stamp;
        }
    }
    director.set_move(actor, mv);
    Some(mv)
}

/// Executable supertank `pain`: skin stamp, gates, sound, move, timer.
pub fn execute_supertank_pain(
    director: &mut Q2MonsterDirector,
    actor: u32,
    damage: f64,
    chainfist: bool,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let (frame, health, max_health, pain_time, now, ducked, combat_point) = {
        let m = director.get(actor)?;
        (
            m.frame,
            host.health(actor),
            m.max_health,
            m.pain_time,
            host.now(),
            m.ducked,
            m.combat_point,
        )
    };
    let half = health < max_health / 2.0;
    let skin = host.skin_of(actor);
    host.set_skin(actor, if half { skin | 1 } else { skin & !1 });
    if now < pain_time {
        return None;
    }
    let random = host.random();
    if !supertank_pain_gate(chainfist, damage, random) {
        return None;
    }
    if !chainfist && supertank_pain_frame_blocked(frame) {
        return None;
    }
    host.emit_sound(actor, supertank_pain_sound(damage));
    if let Some(m) = director.get_mut(actor) {
        m.pain_time = now + SUPERTANK_PAIN_WINDOW;
    }
    if !crate::q2_rerelease_common::reacts_to_pain(ducked, combat_point, host.skill(), chainfist) {
        return None;
    }
    let mv = supertank_pain(damage);
    director.set_move(actor, mv);
    Some(mv)
}

/// Executable supertank `die`. Spawnflag bit 16 (N64) selects the
/// gib-retry path: a gib-health death gibs with no move, an
/// already-dead retry is a no-op, otherwise only the death move plays
/// (`supertank_dead` then restores damageability). Without bit 16 the
/// death sound, dead stamp, immunity and death move always apply.
pub fn execute_supertank_die(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let (health, gib_health, spawnflags, dead) = {
        let m = director.get(actor)?;
        (host.health(actor), m.gib_health, m.spawnflags, m.dead)
    };
    let should_gib = health < gib_health;
    if (spawnflags & 16) != 0 {
        if should_gib {
            if let Some(m) = director.get_mut(actor) {
                m.dead = true;
                m.gibbed = true;
            }
            return None;
        }
        if dead {
            return None;
        }
        director.set_move(actor, "supertank_move_death");
        return Some("supertank_move_death");
    }
    host.emit_sound(actor, SUPERTANK_DEATH_SOUND);
    director.set_move(actor, "supertank_move_death");
    if let Some(m) = director.get_mut(actor) {
        m.dead = true;
    }
    host.set_can_damage(actor, false);
    Some("supertank_move_death")
}

/// Executable supertank `supertank_reattack1` (frame callback).
pub fn execute_supertank_reattack(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> &'static str {
    let (timestamp, now) = {
        match director.get(actor) {
            Some(m) => (m.timestamp, host.now()),
            None => (0.0, host.now()),
        }
    };
    let visible_enemy = trace_clear(director, actor, &*host, 0x46004003);
    let random = host.random();
    let mv = supertank_reattack(visible_enemy, timestamp, now, random);
    director.set_move(actor, mv);
    mv
}

/// Executable supertank `BossLoop` (frame callback).
pub fn execute_supertank_boss_loop(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
    count: i32,
) -> (i32, i32) {
    // `count` is a host-owned entity field; the pure kernel
    // (`supertank_boss_loop`) is authoritative, applied through the
    // director `spawnflags` + host `set_count` seams, and the director
    // stamps `death_19`, mirroring `nextFrame = frame.death_19`.
    let spawnflags = director.get(actor).map(|m| m.spawnflags).unwrap_or(0);
    let out = supertank_boss_loop(spawnflags, count);
    if let Some(m) = director.get_mut(actor) {
        m.spawnflags = out.0;
        m.frame = supertank_frame("death_19");
    }
    host.set_count(actor, out.1);
    out
}

/// Executable base `supertankDefinition` `TreadSound` callback
/// (`sound("bosstank/btkengn1.wav")`, fired by the run/walk frames).
pub fn execute_supertank_tread(
    _director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) {
    host.emit_sound(actor, "bosstank/btkengn1.wav");
}

/// Executable supertank `blocked` (`blockedCheckPlatform`). Trace
/// outcomes stay host-bound (the `blocked_check` seam); the host passes
/// `platform_hit`, the director consumes it as blocked.
pub fn execute_supertank_blocked(
    _director: &mut Q2MonsterDirector,
    _actor: u32,
    _host: &mut dyn Q2MonsterHost,
    platform_hit: bool,
) -> bool {
    platform_hit
}

/// Executable gladiator `run`.
pub fn execute_gladiator_run(
    director: &mut Q2MonsterDirector,
    actor: u32,
    _host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let stand = director.get(actor)?.stand_ground;
    let mv = gladiator_run(stand);
    director.set_move(actor, mv);
    Some(mv)
}

/// Executable gladiator `attack`: gun move or melee fallback.
pub fn execute_gladiator_attack(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let (distance, _, _) = distance_and_delta(director, actor, &*host)?;
    let (melee_time, now) = {
        let m = director.get(actor)?;
        (m.melee_time, host.now())
    };
    let is_gladb = director.get(actor)?.classname == "monster_gladb";
    let clear = trace_clear(director, actor, &*host, 0x46004003);
    let mv = gladiator_attack(distance, melee_time <= now, clear, is_gladb)?;
    // TS `attack` sets `pos1 = enemyEye` before firing the gun move.
    let enemy = director.get(actor)?.enemy?;
    let eye = enemy_eye(&*host, enemy);
    if let Some(m) = director.get_mut(actor) {
        m.blind_target = eye;
    }
    host.emit_sound(actor, gladiator_attack_sound(is_gladb));
    director.set_move(actor, mv);
    Some(mv)
}

/// Executable gladiator `pain`: airborne variant + skin stamp.
pub fn execute_gladiator_pain(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let (health, max_health, pain_time, now, vz) = {
        let m = director.get(actor)?;
        (
            host.health(actor),
            m.max_health,
            m.pain_time,
            host.now(),
            host.velocity(actor)[2],
        )
    };
    host.set_skin(actor, if health < max_health / 2.0 { 1 } else { 0 });
    if now < pain_time {
        if vz > 100.0 && director.get(actor)?.current_move.name == "gladiator_move_pain" {
            director.set_move(actor, "gladiator_move_pain_air");
            return Some("gladiator_move_pain_air");
        }
        return None;
    }
    if let Some(m) = director.get_mut(actor) {
        m.pain_time = now + 3.0;
    }
    let sound = if host.random() < 0.5 {
        "gladiator/pain.wav"
    } else {
        "gladiator/gldpain2.wav"
    };
    host.emit_sound(actor, sound);
    let mv = gladiator_pain(vz > 100.0);
    director.set_move(actor, mv);
    Some(mv)
}

/// Executable gladiator `die`: gib or death move. The weapon-loop stop
/// (`weapons/phaloop.wav` / `weapons/rg_hum.wav`, `loop: "stop"`) has no
/// `Q2MonsterHost` seam and stays host-bound (see [`gladiator_loop_plan`]).
pub fn execute_gladiator_die(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let (health, gib_health, dead) = {
        let m = director.get(actor)?;
        (host.health(actor), m.gib_health, m.dead)
    };
    let should_gib = health < gib_health;
    if dead && !should_gib {
        return None;
    }
    if should_gib {
        host.emit_sound(actor, "misc/udeath.wav");
        if let Some(m) = director.get_mut(actor) {
            m.dead = true;
            m.gibbed = true;
        }
        return None;
    }
    host.emit_sound(actor, "gladiator/glddeth2.wav");
    if host.random() < 0.5 {
        host.emit_sound(actor, "gladiator/death.wav");
    }
    let mv = gladiator_die_move(false, false)?;
    director.set_move(actor, mv);
    if let Some(m) = director.get_mut(actor) {
        m.dead = true;
    }
    host.set_can_damage(actor, true);
    Some(mv)
}

/// Executable arachnid `run`.
pub fn execute_arachnid_run(
    director: &mut Q2MonsterDirector,
    actor: u32,
    _host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let stand = director.get(actor)?.stand_ground;
    let mv = arachnid_run(stand);
    director.set_move(actor, mv);
    Some(mv)
}

/// Executable arachnid `attack`: melee / up-attack / rail.
pub fn execute_arachnid_attack(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let (distance, dz, _) = distance_and_delta(director, actor, &*host)?;
    let (melee_time, now) = {
        let m = director.get(actor)?;
        (m.melee_time, host.now())
    };
    let mv = arachnid_attack(distance, melee_time < now, dz);
    director.set_move(actor, mv);
    Some(mv)
}

/// Executable arachnid `pain` (coin flip after the pain window).
pub fn execute_arachnid_pain(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let (pain_time, now) = {
        let m = director.get(actor)?;
        (m.pain_time, host.now())
    };
    if now < pain_time {
        return None;
    }
    if let Some(m) = director.get_mut(actor) {
        m.pain_time = now + 3.0;
    }
    host.emit_sound(actor, "arachnid/pain.wav");
    let mv = arachnid_pain(host.random());
    director.set_move(actor, mv);
    Some(mv)
}

/// Executable arachnid `die`: gib or death move.
pub fn execute_arachnid_die(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let (health, gib_health, dead) = {
        let m = director.get(actor)?;
        (host.health(actor), m.gib_health, m.dead)
    };
    let should_gib = health < gib_health;
    if dead && !should_gib {
        return None;
    }
    if should_gib {
        host.emit_sound(actor, "misc/udeath.wav");
        if let Some(m) = director.get_mut(actor) {
            m.dead = true;
            m.gibbed = true;
        }
        return None;
    }
    host.emit_sound(actor, "arachnid/death.wav");
    let mv = arachnid_die_move(false, false)?;
    director.set_move(actor, mv);
    if let Some(m) = director.get_mut(actor) {
        m.dead = true;
    }
    host.set_can_damage(actor, true);
    Some(mv)
}

// ---------------------------------------------------------------------------
// Live callbacks: sight sounds, footstep/charge/tread/cleaver sounds,
// rail / melee / plasma / machinegun / rocket / grenade fire plans,
// armor binds and corpse shrinks (`arachnid.ts`, `gladiator.ts`,
// `supertank.ts`
// `sight` / `initialize` / `restore` / `callbacks`). Fire plans are
// returned for the host to fire through its weapon seams; muzzle flashes
// go through `emit_muzzleflash`; loop sounds, inventory/power-armor
// binds and gib spawning have no `Q2MonsterHost` seam and stay as
// documented host remainder behind the plan structs below.
// ---------------------------------------------------------------------------

/// `enemyEye`: enemy origin plus view height (player) else 22.0.
fn enemy_eye(host: &dyn Q2MonsterHost, enemy: u32) -> [f64; 3] {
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

/// TS `normalize`: zero-preserving.
fn normalize(v: [f64; 3]) -> [f64; 3] {
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if len == 0.0 {
        [0.0, 0.0, 0.0]
    } else {
        [v[0] / len, v[1] / len, v[2] / len]
    }
}

/// `projectFlash(muzzleOffset("rerelease", flash))` start (yaw-only;
/// `supertankMachineGun` passes yaw-only angles, matching this).
fn flash_start(host: &dyn Q2MonsterHost, actor: u32, flash: i32) -> [f64; 3] {
    let origin = host.origin(actor);
    match muzzle_offset(host.edition_rerelease(), flash as usize) {
        Some(m) => project_flash(origin, host.body_yaw(actor), [m.0, m.1, m.2]),
        None => origin,
    }
}

/// `AimHost` adapter over `Q2MonsterHost` for the shared
/// `q2_rerelease_common::predict_aim` kernel (`ignore: null` maps to 0,
/// the world actor — the lossless `null` equivalent used by the widow
/// lead).
struct MonsterAimHost<'a> {
    host: &'a dyn Q2MonsterHost,
    actor: u32,
    enemy: u32,
}

impl crate::q2_rerelease_common::AimHost for MonsterAimHost<'_> {
    fn trace(
        &self,
        start: [f64; 3],
        end: [f64; 3],
        ignore: Option<u32>,
        mask: i32,
    ) -> crate::q2_rerelease_common::AimTrace {
        let trace = self
            .host
            .trace_visible(start, end, ignore.unwrap_or(0), mask);
        crate::q2_rerelease_common::AimTrace {
            fraction: trace.fraction,
            hit_actor: trace.hit_actor,
            hit_is_actor: trace.hit_actor.is_some() && !trace.hit_world,
        }
    }
    fn attack_mask(&self) -> i32 {
        // `attackTraceMask` = 1|2|8|16|0x2000000 (+0x40000000 rerelease).
        1 | 2 | 8 | 16 | 0x2000000 | 0x40000000
    }
    fn self_actor(&self) -> Option<u32> {
        Some(self.actor)
    }
    fn enemy_actor(&self) -> Option<u32> {
        Some(self.enemy)
    }
}

/// `predictAim` / `predictedDirection` (`common.ts`) via the shared
/// `q2_rerelease_common` kernel: eye-corrected lead point, eye flip on
/// a missed trace, `length(direction) / speed - offset` lead, body-
/// origin fallback. Returns `(direction, point)`.
fn predict_aim(
    host: &dyn Q2MonsterHost,
    actor: u32,
    enemy: u32,
    start: [f64; 3],
    speed: f64,
    eye: bool,
    offset: f64,
) -> Option<([f64; 3], [f64; 3])> {
    let body = crate::q2_rerelease_common::EnemyBody {
        origin: host.origin(enemy),
        velocity: host.velocity(enemy),
        view_height: if host.is_player(enemy) {
            host.view_height(enemy)
        } else {
            22.0
        },
    };
    let source = MonsterAimHost { host, actor, enemy };
    crate::q2_rerelease_common::predict_aim(
        &source,
        Some(&body),
        Some(actor),
        start,
        speed,
        eye,
        offset,
        host.edition_rerelease(),
    )
    .map(|aim| (aim.direction, aim.point))
}

/// Arachnid `sight` sound.
pub const ARACHNID_SIGHT_SOUND: &str = "arachnid/sight.wav";
/// Gladiator `sight` sound (inherited from the base definition).
pub const GLADIATOR_SIGHT_SOUND: &str = "gladiator/sight.wav";

/// Executable arachnid `sight`.
pub fn execute_arachnid_sight(
    _director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) {
    host.emit_sound(actor, ARACHNID_SIGHT_SOUND);
}

/// Executable gladiator `sight`.
pub fn execute_gladiator_sight(
    _director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) {
    host.emit_sound(actor, GLADIATOR_SIGHT_SOUND);
}

/// Executable arachnid `arachnid_dead` / gladiator `gladiator_dead`
/// (`finishCorpse` / `corpse`): stamps the corpse bounds on the live
/// row. Motion, server-flag write and cancel stay host-bound. Returns
/// false when the actor is not live.
pub fn execute_species_dead(
    director: &mut Q2MonsterDirector,
    actor: u32,
    _host: &mut dyn Q2MonsterHost,
) -> bool {
    let Some(m) = director.get_mut(actor) else {
        return false;
    };
    m.bounds_min = CORPSE_BOUNDS.0;
    m.bounds_max = CORPSE_BOUNDS.1;
    m.dead = true;
    true
}

/// Executable arachnid `arachnid_footstep`.
pub fn execute_arachnid_footstep(
    _director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) {
    host.emit_sound(actor, "insane/insane11.wav");
}

/// Executable arachnid `arachnid_melee_charge`.
pub fn execute_arachnid_melee_charge(
    _director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) {
    host.emit_sound(actor, "gladiator/melee3.wav");
}

/// Executable base `gladiatorDefinition` `gladiator_cleaver_swing`
/// callback (`sound("gladiator/melee1.wav", 1)`, inherited by the
/// rerelease gladiator/gladb definitions).
pub fn execute_gladiator_cleaver_swing(
    _director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) {
    host.emit_sound(actor, "gladiator/melee1.wav");
}

/// Arachnid `arachnid_melee_hit` hit shot (`fireHit` aim/damage/kick).
/// The hit test and damage stay host-bound; `hit` is the host's `fireHit`
/// outcome (a miss stamps `meleeTime = now + 1`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ArachnidMeleeShot {
    pub aim: [f64; 3],
    pub damage: f64,
    pub kick: f64,
}

/// Executable `arachnid_melee_hit` (frame callback).
pub fn execute_arachnid_melee_hit(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
    hit: bool,
) -> ArachnidMeleeShot {
    if let Some(stamp) = arachnid_melee_stamp(hit, host.now()) {
        if let Some(m) = director.get_mut(actor) {
            m.melee_time = stamp;
        }
    }
    ArachnidMeleeShot {
        aim: [80.0, 0.0, 0.0],
        damage: ARACHNID_MELEE_HIT.0,
        kick: ARACHNID_MELEE_HIT.1,
    }
}

/// Executable `arachnid_charge_rail`: `pos1 = enemyEye` + railgun sound.
pub fn execute_arachnid_charge_rail(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) {
    let enemy = match director.get(actor).and_then(|m| m.enemy) {
        Some(e) => e,
        None => return,
    };
    let eye = enemy_eye(&*host, enemy);
    if let Some(m) = director.get_mut(actor) {
        m.blind_target = eye;
    }
    host.emit_sound(actor, "gladiator/railgun.wav");
}

/// Arachnid `arachnid_rail` rail shot (`fireRail` + muzzle flash).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ArachnidRailShot {
    pub start: [f64; 3],
    pub direction: [f64; 3],
    pub damage: f64,
    pub speed: f64,
    pub flash: i32,
}

/// Executable `arachnid_rail` (frame callback).
pub fn execute_arachnid_rail(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
    frame: i32,
) -> Option<ArachnidRailShot> {
    director.get(actor)?;
    let flash = arachnid_rail_flash(frame);
    let start = flash_start(&*host, actor, flash);
    let blind = director
        .get(actor)
        .map(|m| m.blind_target)
        .unwrap_or([0.0, 0.0, 0.0]);
    let direction = normalize([
        blind[0] - start[0],
        blind[1] - start[1],
        blind[2] - start[2],
    ]);
    host.emit_muzzleflash(actor, flash as usize, start, direction);
    Some(ArachnidRailShot {
        start,
        direction,
        damage: ARACHNID_RAIL_DAMAGE,
        speed: ARACHNID_RAIL_RANGE,
        flash,
    })
}

/// Gladiator weapon-loop sound (TS `initialize`/`die` `emit(kind:
/// "sound", loop)`). The loop flag has no `Q2MonsterHost` seam; the host
/// emits this plan directly.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GladiatorLoopPlan {
    pub path: &'static str,
    pub start: bool,
}

/// Weapon-loop plan for the rail/plasma variant (`rg_hum` /
/// `phaloop`).
pub fn gladiator_loop_plan(is_gladb: bool, start: bool) -> GladiatorLoopPlan {
    GladiatorLoopPlan {
        path: if is_gladb {
            "weapons/phaloop.wav"
        } else {
            "weapons/rg_hum.wav"
        },
        start,
    }
}

/// Executable gladiator `initialize`: loop start plan (host-bound).
pub fn execute_gladiator_initialize(is_gladb: bool) -> GladiatorLoopPlan {
    gladiator_loop_plan(is_gladb, true)
}

/// Power-armor bind plan (`bindPowerArmorCells` +
/// `inventory.configure("q2:monster-power")` + `setPoweredProtection`).
/// Inventory and powered-protection writes have no `Q2MonsterHost` seam;
/// the host applies this plan.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PowerArmorPlan {
    pub cells: f64,
    pub capacity: f64,
    pub kind: &'static str,
}

/// Power-armor kind by `power_armor_type` (0 none, 1 screen, else
/// shield).
pub fn power_armor_kind(armor_type: f64) -> &'static str {
    if armor_type == 0.0 {
        "none"
    } else if armor_type == 1.0 {
        "screen"
    } else {
        "shield"
    }
}

/// Power-armor plan (`capacity = max(floor, cells)`).
pub fn power_armor_plan(cells: f64, armor_type: f64, capacity_floor: f64) -> PowerArmorPlan {
    PowerArmorPlan {
        cells,
        capacity: capacity_floor.max(cells),
        kind: power_armor_kind(armor_type),
    }
}

/// Gladb `initialize` spawn plan: `style = 1`, `skin = 2`, plasma loop
/// start and the power-armor bind. `style`, inventory and powered
/// protection have no `Q2MonsterHost` seam and stay host-bound; the
/// host applies `skin` through `set_skin`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GladbSpawnPlan {
    pub style: i32,
    pub skin: i32,
    pub loop_path: &'static str,
    pub armor: PowerArmorPlan,
}

/// Executable gladb `initialize` (host applies the returned plan).
pub fn execute_gladb_initialize(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
    cells: f64,
    armor_type: f64,
) -> GladbSpawnPlan {
    let _ = director;
    host.set_skin(actor, 2);
    GladbSpawnPlan {
        style: 1,
        skin: 2,
        loop_path: gladiator_loop_plan(true, true).path,
        armor: power_armor_plan(cells, armor_type, GLADB_ARMOR_CELLS),
    }
}

/// Executable gladb `restore` (`bindArmor` re-bind plan).
pub fn execute_gladb_restore(cells: f64, armor_type: f64) -> PowerArmorPlan {
    power_armor_plan(cells, armor_type, GLADB_ARMOR_CELLS)
}

/// Gladiator `GaldiatorMelee` hit shot (`{ x: 80, y: bounds.min.x, z:
/// -4 }`, `20 + floor(random * 5)`, 300). The hit test and damage stay
/// host-bound; `hit` is the host's `fireHit` outcome (a miss stamps
/// `meleeTime = now + 1.5`) and drives the melee swing sound.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GladiatorMeleeShot {
    pub aim: [f64; 3],
    pub damage: f64,
    pub kick: f64,
}

/// Executable `GaldiatorMelee` (frame callback).
pub fn execute_gladiator_melee(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
    hit: bool,
) -> Option<GladiatorMeleeShot> {
    director.get(actor)?;
    let (bmin, _) = host.bounds(actor);
    let damage = 20.0 + (host.random() * 5.0).floor();
    if let Some(stamp) = gladiator_melee_stamp(hit, host.now()) {
        if let Some(m) = director.get_mut(actor) {
            m.melee_time = stamp;
        }
    }
    host.emit_sound(actor, gladiator_melee_sound(hit));
    Some(GladiatorMeleeShot {
        aim: [80.0, bmin[0], -4.0],
        damage,
        kick: GLADIATOR_MELEE_SHOT.2,
    })
}

/// Gladiator `GladiatorGun` rail shot (`fireRail` 50/100 + flash 61).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GladiatorRailShot {
    pub start: [f64; 3],
    pub direction: [f64; 3],
    pub damage: f64,
    pub speed: f64,
    pub flash: i32,
}

/// Executable `GladiatorGun` (frame callback).
pub fn execute_gladiator_gun(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<GladiatorRailShot> {
    director.get(actor)?;
    let start = flash_start(&*host, actor, 61);
    let blind = director
        .get(actor)
        .map(|m| m.blind_target)
        .unwrap_or([0.0, 0.0, 0.0]);
    let direction = normalize([
        blind[0] - start[0],
        blind[1] - start[1],
        blind[2] - start[2],
    ]);
    host.emit_muzzleflash(actor, 61, start, direction);
    Some(GladiatorRailShot {
        start,
        direction,
        damage: GLADIATOR_RAIL_SHOT.0,
        speed: GLADIATOR_RAIL_SHOT.1,
        flash: 61,
    })
}

/// Gladb `gladbGun` plasma shot (`firePlasma`; late shots are weaker).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GladbPlasmaShot {
    pub start: [f64; 3],
    pub direction: [f64; 3],
    pub damage: f64,
    pub speed: f64,
    pub spread: f64,
    pub spare: f64,
}

/// Executable `gladbGun` (frame callback): plasma from the flash-61
/// muzzle toward the current `pos1`, then `pos1 = enemyEye` for the
/// next shot (TS fires along the old `pos1`).
pub fn execute_gladb_plasma(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
    frame: i32,
) -> Option<GladbPlasmaShot> {
    let enemy = director.get(actor)?.enemy?;
    let eye = enemy_eye(&*host, enemy);
    let start = flash_start(&*host, actor, 61);
    let blind = director
        .get(actor)
        .map(|m| m.blind_target)
        .unwrap_or([0.0, 0.0, 0.0]);
    let direction = normalize([
        blind[0] - start[0],
        blind[1] - start[1],
        blind[2] - start[2],
    ]);
    let (damage, speed, spread, spare) = gladb_plasma_params(gladb_plasma_late(frame));
    if let Some(m) = director.get_mut(actor) {
        m.blind_target = eye;
    }
    Some(GladbPlasmaShot {
        start,
        direction,
        damage,
        speed,
        spread,
        spare,
    })
}

/// Executable `gladbGun_check`: re-fire only on nightmare (`skill ==
/// 3`).
pub fn execute_gladb_gun_check(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
    frame: i32,
) -> Option<GladbPlasmaShot> {
    if host.skill() != 3 {
        return None;
    }
    execute_gladb_plasma(director, actor, host, frame)
}

/// Gladiator `gladiator_shrink` plan: host applies `serverFlags |= 2`
/// and zeroes the bounds `max.z`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GladiatorShrinkPlan {
    pub server_flags_or: i32,
    pub bounds_max_z: f64,
}

/// Executable `gladiator_shrink` (frame callback).
pub fn execute_gladiator_shrink() -> GladiatorShrinkPlan {
    GladiatorShrinkPlan {
        server_flags_or: 2,
        bounds_max_z: 0.0,
    }
}

/// Supertank `initialize` / boss5 spawn: arms the N64 death-cycle
/// (`spawnflags |= 16`, `count = 10`) and returns the power-armor plan
/// when spawnflag 8 is set. `is_n64` is the TS factory flag (host
/// supplied); inventory writes stay host-bound.
pub fn execute_supertank_initialize(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
    is_n64: bool,
    cells: f64,
    armor_type: f64,
) -> Option<PowerArmorPlan> {
    let spawnflags = director.get(actor)?.spawnflags;
    let mut spawnflags = spawnflags;
    if is_n64 {
        spawnflags |= 16;
        host.set_count(actor, 10);
    }
    if (spawnflags & 8) == 0 {
        if let Some(m) = director.get_mut(actor) {
            m.spawnflags = spawnflags;
        }
        return None;
    }
    if let Some(m) = director.get_mut(actor) {
        m.spawnflags = spawnflags;
    }
    Some(power_armor_plan(cells, armor_type, SUPERTANK_ARMOR))
}

/// Executable supertank `restore` (`bindArmor` re-bind plan when
/// spawnflag 8 is set).
pub fn execute_supertank_restore(
    director: &mut Q2MonsterDirector,
    actor: u32,
    cells: f64,
    armor_type: f64,
) -> Option<PowerArmorPlan> {
    let spawnflags = director.get(actor)?.spawnflags;
    if (spawnflags & 8) == 0 {
        return None;
    }
    Some(power_armor_plan(cells, armor_type, SUPERTANK_ARMOR))
}

/// Executable boss5 `initialize` (`spawnflags |= 8`, `skin = 2`, then
/// the supertank armored initialize).
pub fn execute_supertank_boss5_initialize(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
    is_n64: bool,
    cells: f64,
    armor_type: f64,
) -> Option<PowerArmorPlan> {
    if let Some(m) = director.get_mut(actor) {
        m.spawnflags |= 8;
    }
    host.set_skin(actor, 2);
    execute_supertank_initialize(director, actor, host, is_n64, cells, armor_type)
}

/// Supertank `supertank_dead`: N64 boss cycle restores damageability,
/// else the tank gibs (`gib`). Returns false when the actor is not
/// live.
pub fn execute_supertank_dead(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> bool {
    let spawnflags = match director.get(actor) {
        Some(m) => m.spawnflags,
        None => return false,
    };
    if (spawnflags & 16) == 0 {
        execute_supertank_gib(director, actor, host);
        return true;
    }
    if let Some(m) = director.get_mut(actor) {
        m.dead = false;
    }
    host.set_can_damage(actor, true);
    true
}

/// Supertank `gib` ship-gib model parts (host spawns the gibs).
pub const SUPERTANK_GIB_PARTS: &[&str] = &[
    "models/monsters/boss1/gibs/cgun.md2",
    "models/monsters/boss1/gibs/chest.md2",
    "models/monsters/boss1/gibs/core.md2",
    "models/monsters/boss1/gibs/ltread.md2",
    "models/monsters/boss1/gibs/rgun.md2",
    "models/monsters/boss1/gibs/rtread.md2",
    "models/monsters/boss1/gibs/tube.md2",
    "models/monsters/boss1/gibs/head.md2",
];

/// Executable supertank `gib`: stamps gibbed. The `q2:explosion1-big`
/// effect, engine-sound stop, skin halving and gib spawning stay
/// host-bound (see [`SUPERTANK_GIB_PARTS`]).
pub fn execute_supertank_gib(
    director: &mut Q2MonsterDirector,
    actor: u32,
    _host: &mut dyn Q2MonsterHost,
) {
    if let Some(m) = director.get_mut(actor) {
        m.gibbed = true;
    }
    let _ = actor;
}

/// `BossExplode` spawn plan (`boss.ts`): the host spawns the
/// `boss_exploder` and schedules `BossExplode_think`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BossExplodePlan {
    pub spawn_classname: &'static str,
    pub delay: f64,
}

/// Executable `BossExplode` (frame callback). No-ops on the N64 boss
/// cycle (spawnflag bit 16).
pub fn execute_supertank_boss_explode(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<BossExplodePlan> {
    let spawnflags = director.get(actor)?.spawnflags;
    if (spawnflags & 16) != 0 {
        return None;
    }
    Some(BossExplodePlan {
        spawn_classname: "boss_exploder",
        delay: 0.075 + host.random() * 0.175,
    })
}

/// Supertank `supertankMachineGun` bullet shot (`fireBullet` args
/// 6/4/900/1500/0 + muzzle flash).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SupertankBulletShot {
    pub start: [f64; 3],
    pub direction: [f64; 3],
    pub damage: f64,
    pub spread: f64,
    pub speed: f64,
    pub range: f64,
    pub kick: f64,
    pub flash: i32,
}

/// Executable `supertankMachineGun` (frame callback).
pub fn execute_supertank_machinegun(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
    frame: i32,
) -> Option<SupertankBulletShot> {
    let enemy = director.get(actor)?.enemy?;
    let flash = supertank_machinegun_flash(frame);
    let start = flash_start(&*host, actor, flash);
    let (direction, _) = predict_aim(&*host, actor, enemy, start, 0.0, true, -0.1)?;
    host.emit_muzzleflash(actor, flash as usize, start, direction);
    Some(SupertankBulletShot {
        start,
        direction,
        damage: SUPERTANK_MG_SHOT.0,
        spread: SUPERTANK_MG_SHOT.1,
        speed: SUPERTANK_MG_SHOT.2,
        range: SUPERTANK_MG_SHOT.3,
        kick: 0.0,
        flash,
    })
}

/// Supertank `supertankRocket` rocket shot. `heat` selects
/// `fireHeatRocket` (spawnflag 8) over `fireRocket`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SupertankRocketShot {
    pub start: [f64; 3],
    pub direction: [f64; 3],
    pub damage: f64,
    pub speed: f64,
    pub radius: f64,
    pub kick: f64,
    pub flash: i32,
    pub heat: bool,
}

/// Executable `supertankRocket` (frame callback).
pub fn execute_supertank_rocket(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
    frame: i32,
) -> Option<SupertankRocketShot> {
    let enemy = director.get(actor)?.enemy?;
    let eye = enemy_eye(&*host, enemy);
    let flash = supertank_rocket_flash(frame);
    let start = flash_start(&*host, actor, flash);
    let spawnflags = director.get(actor).map(|m| m.spawnflags).unwrap_or(0);
    let heat = (spawnflags & 8) != 0;
    let direction = if heat {
        normalize([eye[0] - start[0], eye[1] - start[1], eye[2] - start[2]])
    } else {
        predict_aim(&*host, actor, enemy, start, 750.0, false, 0.0)?.0
    };
    let (damage, speed, radius, kick) = if heat {
        SUPERTANK_HEAT_ROCKET_SHOT
    } else {
        SUPERTANK_ROCKET_SHOT
    };
    host.emit_muzzleflash(actor, flash as usize, start, direction);
    Some(SupertankRocketShot {
        start,
        direction,
        damage,
        speed,
        radius,
        kick,
        flash,
        heat,
    })
}

/// Supertank `supertankGrenade` aim plan. `point` is the
/// `predictAim` target; the host sweeps [`supertank_grenade_speeds`]
/// with `calculate_pitch_to_fire(point, start, aim, speed, 2.5,
/// mortar = true)` and fires the first solvable speed (`fireGrenade`
/// 50/speed/2.5/90). The pitch sweep needs trace surface/contents
/// fields with no `Q2MonsterHost` seam and stays host-bound.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SupertankGrenadePlan {
    pub start: [f64; 3],
    pub point: [f64; 3],
    pub aim: [f64; 3],
    pub flash: i32,
}

/// Executable `supertankGrenade` (frame callback).
pub fn execute_supertank_grenade(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
    frame: i32,
) -> Option<SupertankGrenadePlan> {
    let enemy = director.get(actor)?.enemy?;
    let flash = supertank_grenade_flash(frame);
    let start = flash_start(&*host, actor, flash);
    let offset = (host.random() * 2.0 - 1.0) * 0.1;
    let (aim, point) = predict_aim(&*host, actor, enemy, start, 0.0, false, offset)?;
    host.emit_muzzleflash(actor, flash as usize, start, aim);
    Some(SupertankGrenadePlan {
        start,
        point,
        aim,
        flash,
    })
}
