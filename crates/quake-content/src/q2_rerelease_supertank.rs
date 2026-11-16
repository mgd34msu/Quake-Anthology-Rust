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

use crate::q2_monster_director::{Q2MonsterDirector, Q2MonsterHost};
use crate::q2_rerelease_frames::SUPERTANK_FRAME_MAP;

/// Supertank named callbacks (`supertankDefinition.callbacks` + boss).
pub const SUPERTANK_THINK: &[&str] = &[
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
        if grenade && (range >= SUPERTANK_GRENADE_RANGE || delta_z > SUPERTANK_GRENADE_HEIGHT || random2 < 0.2) {
            return Some("supertank_move_attack4");
        }
        return Some("supertank_move_attack1");
    }
    if rocket {
        return Some(if grenade && (delta_z > SUPERTANK_GRENADE_HEIGHT || random < 0.2) {
            "supertank_move_attack4"
        } else {
            "supertank_move_attack2"
        });
    }
    if grenade {
        return Some("supertank_move_attack4");
    }
    None
}
/// Supertank `reattack1`: timestamp or coin keeps the chain firing.
pub fn supertank_reattack(
    visible: bool,
    timestamp: f64,
    now: f64,
    random: f64,
) -> &'static str {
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
        (
            "monster_gladiator",
            "gladiator_run",
            GLADIATOR_INITIAL_MOVE,
        ),
        ("monster_gladb", "gladiator_run", GLADIATOR_INITIAL_MOVE),
    ]
}

/// Whether a classname is in this file's live set.
pub fn is_live(classname: &str) -> bool {
    live_registrations().iter().any(|(c, _, _)| *c == classname)
}

fn live_state(
    director: &Q2MonsterDirector,
    actor: u32,
) -> Option<(String, String, i32, i32)> {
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
    let (frame, health, max_health, pain_time, now) = {
        let m = director.get(actor)?;
        (
            m.frame,
            host.health(actor),
            m.max_health,
            m.pain_time,
            host.now(),
        )
    };
    let half = health < max_health / 2.0;
    host.set_skin(actor, if half { 1 } else { 0 });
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
    let mv = supertank_pain(damage);
    director.set_move(actor, mv);
    Some(mv)
}

/// Executable supertank `die`: gib or death move. Spawnflag bit 16
/// selects the gib path (`supertank_dead` restores damageability).
pub fn execute_supertank_die(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let (health, gib_health, spawnflags, dead) = {
        let m = director.get(actor)?;
        (
            host.health(actor),
            m.gib_health,
            m.spawnflags,
            m.dead,
        )
    };
    let should_gib = health <= gib_health;
    if (spawnflags & (1 << 16)) != 0 && should_gib {
        if let Some(m) = director.get_mut(actor) {
            m.dead = true;
            m.gibbed = true;
        }
        return None;
    }
    if dead {
        return None;
    }
    host.emit_sound(actor, SUPERTANK_DEATH_SOUND);
    let mv = supertank_die_move(should_gib, false)?;
    director.set_move(actor, mv);
    if let Some(m) = director.get_mut(actor) {
        m.dead = true;
    }
    host.set_can_damage(actor, false);
    Some(mv)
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
    let mv = gladiator_pain(vz > 100.0);
    director.set_move(actor, mv);
    Some(mv)
}

/// Executable gladiator `die`: gib or death move.
pub fn execute_gladiator_die(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let (health, gib_health, dead) = {
        let m = director.get(actor)?;
        (host.health(actor), m.gib_health, m.dead)
    };
    let should_gib = health <= gib_health;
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
    let should_gib = health <= gib_health;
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

#[cfg(test)]
mod supertank_tests {
    use super::*;

    #[test]
    fn supertank() {
        assert_eq!(SUPERTANK_HEALTH, 1500.0);
        assert_eq!(SUPERTANK_GIB, -500.0);
        assert_eq!(SUPERTANK_MASS, 800.0);
        assert_eq!(SUPERTANK_SCALE, 1.0);
        assert_eq!(SUPERTANK_MODEL, "models/monsters/boss1/tris.md2");
        assert_eq!(SUPERTANK_CLASSNAME, "monster_supertank");
        assert_eq!(SUPERTANK_INITIAL_MOVE, "supertank_move_stand");
        assert_eq!(SUPERTANK_ARMOR, 400.0);
        assert_eq!(SUPERTANK_CHAIN_RANGE, 540.0);
        assert_eq!(SUPERTANK_GRENADE_RANGE, 350.0);
        assert_eq!(SUPERTANK_GRENADE_HEIGHT, 120.0);
        assert_eq!(supertank_pain(5.0), "supertank_move_pain1");
        assert_eq!(supertank_pain(20.0), "supertank_move_pain2");
        assert_eq!(supertank_pain(100.0), "supertank_move_pain3");
        assert_eq!(GLADIATOR_HEALTH, 400.0);
        assert_eq!(GLADIATOR_GIB, -175.0);
        assert_eq!(GLADIATOR_MASS, 400.0);
        assert_eq!(GLADIATOR_MODEL, "models/monsters/gladiatr/tris.md2");
        assert_eq!(GLADB_HEALTH, 250.0);
        assert_eq!(GLADB_MASS, 350.0);
        assert_eq!(GLADB_CLASSNAME, "monster_gladb");
        assert_eq!(GLADB_ARMOR_CELLS, 250.0);
        assert_eq!(GLADB_ARMOR_TYPE, 2.0);
    }

    #[test]
    fn arachnid() {
        assert_eq!(ARACHNID_HEALTH, 1000.0);
        assert_eq!(ARACHNID_GIB, -200.0);
        assert_eq!(ARACHNID_MASS, 450.0);
        assert_eq!(ARACHNID_SCALE, 1.0);
        assert_eq!(ARACHNID_MODEL, "models/monsters/arachnid/tris.md2");
        assert_eq!(ARACHNID_CLASSNAME, "monster_arachnid");
        assert_eq!(ARACHNID_INITIAL_MOVE, "arachnid_move_stand");
        assert_eq!(ARACHNID_MELEE, 80.0);
        assert_eq!(ARACHNID_UP_ATTACK, 150.0);
        assert_eq!(ARACHNID_RAIL_DAMAGE, 35.0);
        assert_eq!(ARACHNID_RAIL_RANGE, 100.0);
        assert_eq!(ARACHNID_MELEE_HIT, (15.0, 50.0));
    }
}
