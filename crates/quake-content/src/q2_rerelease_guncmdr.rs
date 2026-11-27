// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 rerelease guncmdr kernels. Pure core of
//! `src/content/q2/rerelease/monsters/guncmdr.ts`. AI wiring, trace, and
//! weapons stay host-bound.

/// Guncmdr species stats.
pub const GUNCMDR_HEALTH: f64 = 325.0;
pub const GUNCMDR_GIB: f64 = -175.0;
pub const GUNCMDR_MASS: f64 = 255.0;
pub const GUNCMDR_SCALE: f64 = 1.15;
pub const GUNCMDR_MODEL: &str = "models/monsters/gunner/tris.md2";
pub const GUNCMDR_CLASSNAME: &str = "monster_guncmdr";
pub const GUNCMDR_KIND: &str = "guncmdr";
pub const GUNCMDR_INITIAL_MOVE: &str = "guncmdr_move_stand";
/// Allptive mass bump (255 * 1.25).
pub const GUNCMDR_BUMP_MASS: f64 = 318.75;
/// Power armor power default (200).
pub const GUNCMDR_ARMOR_POWER: f64 = 200.0;
/// Kick within 80 units.
pub const KICK_RANGE: f64 = 80.0;
/// Chain shot within 100 units or 50% chance.
pub const CHAIN_RANGE: f64 = 100.0;
pub const CHAIN_CHANCE: f64 = 0.5;
/// Blocked jump heights (192 down, 40 up).
pub const JUMP_DOWN: f64 = 192.0;
pub const JUMP_UP: f64 = 40.0;
/// Dodge chance (0.3).
pub const DODGE_CHANCE: f64 = 0.3;
/// Pain: damage < 35 picks from pain3/2/1/7 by floor(random*4); else
/// behind -> pain6, else coin-flip pain4/pain5.
pub fn pain_move(damage: f64, random: f64, behind: bool) -> &'static str {
    if damage < 35.0 {
        let choice = (random * 4.0).floor() as i32;
        if choice == 0 {
            "guncmdr_move_pain3"
        } else if choice == 1 {
            "guncmdr_move_pain2"
        } else if choice == 2 {
            "guncmdr_move_pain1"
        } else {
            "guncmdr_move_pain7"
        }
    } else if behind {
        "guncmdr_move_pain6"
    } else if random < 0.5 {
        "guncmdr_move_pain4"
    } else {
        "guncmdr_move_pain5"
    }
}
/// Pain extra window (+1.5s).
pub const PAIN_EXTRA: f64 = 1.5;
/// Idle fidget chance (0.05).
pub const FIDGET_CHANCE: f64 = 0.05;
/// Grenade aim lead (0.3 * random).
pub const GRENADE_LEAD: f64 = 0.3;

// ---------------------------------------------------------------------------
// Live execution layer: chain/grenade/kick orchestration over the director
// host (`Q2MonsterDirector` + `Q2MonsterHost`), mirroring
// `createGunCommanderDefinition` in `guncmdr.ts`. Pure kernels are callable
// without a host; `execute_*` functions draw host randomness/reads, consult
// them, then apply the result through the director/host seam.
//
// HOST REMAINDER (documented, not faked): world trace, `game.create` /
// `game.move` / `game.schedule` / `game.show`, `projectFlash` /
// `muzzleOffset` projection, `predictedDirection` eye/lead solve,
// `calculatePitchToFire` pitch sweep, `fireFlechette` / `fireGrenade` /
// `fireIonRipper` / `fireHit` spawns, monster-muzzleflash emission,
// `slamRadiusDamage` damage delivery + slam-effect emission, gib spawning
// and power-armor inventory writes stay host-bound. Every function below
// is a pure decision/spec kernel the host calls; it never invents a trace
// result or a spawned entity.
// ---------------------------------------------------------------------------

use crate::q2_foundation::Q2MonsterDefinition;
use crate::q2_gibs::GibOptions;
use crate::q2_live_callbacks::gib_spawn_plan;
use crate::q2_monster_director::{project_flash, AttackState, Q2MonsterDirector, Q2MonsterHost};
use crate::q2_rerelease_berserk::{slam_amount, slam_damage, SlamVictim};
use crate::q2_rerelease_common::{check_gib, reacts_to_pain, LastAttackCause};
use crate::q2_rerelease_frames::GUNCMDR_FRAME_MAP;

/// Guncmdr named callbacks.
pub const GUNCMDR_THINK: &[&str] = &[
    "guncmdr_stand",
    "guncmdr_run",
    "guncmdr_idlesound",
    "guncmdr_opengun",
    "guncmdr_fidget",
    "guncmdr_pain5_to_death1",
    "guncmdr_pain5_to_death2",
    "guncmdr_pain6_to_death6",
    "guncmdr_dead",
    "guncmdr_shrink",
    "guncmdr_fire_chain",
    "guncmdr_refire_chain",
    "GunnerCmdrFire",
    "GunnerCmdrGrenade",
    "guncmdr_grenade_mortar_resume",
    "guncmdr_grenade_back_dodge_resume",
    "guncmdr_kick_finished",
    "guncmdr_kick",
    "guncmdr_jump_now",
    "guncmdr_jump2_now",
    "guncmdr_jump_wait_land",
    "GunnerCmdrCounter",
];

/// Look up one named frame in the guncmdr frame map.
fn guncmdr_frame(name: &str) -> i32 {
    GUNCMDR_FRAME_MAP
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, v)| *v)
        .unwrap_or(i32::MIN)
}

/// Guncmdr `run`.
pub fn guncmdr_run(stand_ground: bool) -> &'static str {
    if stand_ground {
        "guncmdr_move_stand"
    } else {
        "guncmdr_move_run"
    }
}

/// Guncmdr `attack` routing: kick <80, chain within 100/coin, mortar/grenade.
/// `mortar_height` is the absolute height difference
/// `|body.z + bounds.min.z - enemy.z - bounds.max.z|`; `can_mortar` /
/// `can_front` carry the `calculatePitchToFire != null` gates (host does the
/// pitch sweep). Mortar fires when far enough or high enough; the
/// stand-ground fallback chains unconditionally, matching `guncmdr.ts`.
#[allow(clippy::too_many_arguments)]
pub fn guncmdr_attack(
    distance: f64,
    melee_ready: bool,
    clear_chain: bool,
    random: f64,
    clear_mortar: bool,
    mortar_height: f64,
    clear_front: bool,
    stand_ground: bool,
    can_mortar: bool,
    can_front: bool,
) -> Option<&'static str> {
    if distance < KICK_RANGE && melee_ready {
        return Some("guncmdr_move_attack_kick");
    }
    if (distance <= CHAIN_RANGE || random < 0.5) && clear_chain {
        return Some("guncmdr_move_attack_chain");
    }
    if (distance >= GUNCMDR_MORTAR_RANGE || mortar_height > GUNCMDR_MORTAR_HEIGHT)
        && clear_mortar
        && can_mortar
    {
        return Some("guncmdr_move_attack_mortar");
    }
    if clear_front && !stand_ground && can_front {
        return Some("guncmdr_move_attack_grenade_back");
    }
    if stand_ground {
        return Some("guncmdr_move_attack_chain");
    }
    None
}

/// Mortar `attack` range (525).
pub const GUNCMDR_MORTAR_RANGE: f64 = 525.0;
/// Mortar `attack` height gate (64).
pub const GUNCMDR_MORTAR_HEIGHT: f64 = 64.0;
/// Grenade aim distance window (512, z window +/-64).
pub const GUNCMDR_GRENADE_RANGE: f64 = 512.0;
/// Grenade aim z window (64).
pub const GUNCMDR_GRENADE_Z: f64 = 64.0;
/// Grenade pitch clamp bounds (-0.5..0.4).
pub const GUNCMDR_PITCH_MIN: f64 = -0.5;
/// Grenade pitch clamp bounds (0.4).
pub const GUNCMDR_PITCH_MAX: f64 = 0.4;
/// Mortar height bonus gate (16).
pub const GUNCMDR_MORTAR_BONUS: f64 = 16.0;
/// Front grenade pitch drop (0.05).
pub const GUNCMDR_FRONT_DROP: f64 = 0.05;

/// Guncmdr `fireChain`: running chain vs standing chain.
pub fn guncmdr_fire_chain(
    stand_ground: bool,
    enemy_present: bool,
    distance: f64,
    can_advance: bool,
) -> &'static str {
    if !stand_ground && enemy_present && distance > 400.0 && can_advance {
        "guncmdr_move_fire_chain_run"
    } else {
        "guncmdr_move_fire_chain"
    }
}

/// Guncmdr `refire_chain`: alive, visible, coin flip continues into
/// `fireChain`, else ends the chain. Composes the local `guncmdr_fire_chain`
/// kernel for the continue leg (`guncmdr.ts` calls `fireChain(false)`).
pub fn guncmdr_refire_chain(
    alive: bool,
    visible: bool,
    random: f64,
    stand_ground: bool,
    enemy_present: bool,
    distance: f64,
    can_advance: bool,
) -> &'static str {
    if alive && visible && random <= 0.5 {
        guncmdr_fire_chain(stand_ground, enemy_present, distance, can_advance)
    } else {
        "guncmdr_move_endfire_chain"
    }
}

/// Guncmdr sidestep move.
pub fn guncmdr_sidestep(current: &str, lefty: bool) -> Option<&'static str> {
    match current {
        "guncmdr_move_fire_chain" | "guncmdr_move_fire_chain_run" => Some(if lefty {
            "guncmdr_move_fire_chain_dodge_left"
        } else {
            "guncmdr_move_fire_chain_dodge_right"
        }),
        "guncmdr_move_attack_grenade_back" => Some(if lefty {
            "guncmdr_move_attack_grenade_back_dodge_left"
        } else {
            "guncmdr_move_attack_grenade_back_dodge_right"
        }),
        "guncmdr_move_attack_mortar" => Some("guncmdr_move_attack_mortar_dodge"),
        "guncmdr_move_run" => Some("guncmdr_move_run"),
        _ => None,
    }
}

/// Guncmdr `canAdvance` probe distance (forward 8).
pub const GUNCMDR_ADVANCE_DIST: f64 = 8.0;

/// Guncmdr `canAdvance` gate (trace fraction exactly 1).
pub fn guncmdr_can_advance(fraction: f64) -> bool {
    fraction == 1.0
}

/// Guncmdr `behind` dot gate (-0.4).
pub const GUNCMDR_BEHIND_DOT: f64 = -0.4;

/// Guncmdr `behind` gate on the 2D dot.
pub fn guncmdr_behind(dot: f64) -> bool {
    dot < GUNCMDR_BEHIND_DOT
}

/// Guncmdr `behind` 2D dot: normalized delta-z0 dotted with forward.
pub fn guncmdr_behind_dot(delta: [f64; 3], forward: [f64; 3]) -> f64 {
    let len = (delta[0] * delta[0] + delta[1] * delta[1]).sqrt();
    if len == 0.0 {
        return 0.0;
    }
    (delta[0] / len) * forward[0] + (delta[1] / len) * forward[1]
}

// ---------------------------------------------------------------------------
// Fire orchestration kernels (`GunnerCmdrFire` / `GunnerCmdrGrenade` /
// `guncmdr_kick` / `GunnerCmdrCounter`): flash bands, jitter laws, shot specs
// and pitch/distance adjustments. Muzzle projection, aim solves and `fire*`
// spawns stay host-bound; these kernels only decide the spec.
// ---------------------------------------------------------------------------

/// Guncmdr chain flash id (241 in the c_attack401..c_attack505 band, else 240).
pub fn guncmdr_chain_flash(frame: i32) -> i32 {
    let lo = guncmdr_frame("c_attack401");
    let hi = guncmdr_frame("c_attack505");
    if frame >= lo && frame <= hi {
        241
    } else {
        240
    }
}

/// Guncmdr chain jitter (per-axis `(random*2 - 1) * 0.025`).
pub fn guncmdr_chain_jitter(aim: [f64; 3], rx: f64, ry: f64, rz: f64) -> [f64; 3] {
    [
        aim[0] + (rx * 2.0 - 1.0) * 0.025,
        aim[1] + (ry * 2.0 - 1.0) * 0.025,
        aim[2] + (rz * 2.0 - 1.0) * 0.025,
    ]
}

/// Guncmdr chain shot spec (`fireFlechette` args 4/800/2: damage/speed/kick).
pub const GUNCMDR_CHAIN_SHOT: (f64, f64, f64) = (4.0, 800.0, 2.0);

/// One `GunnerCmdrGrenade` frame shot (spread/flash/kind per frame).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GuncmdrGrenadeShot {
    pub frame_name: &'static str,
    pub spread: f64,
    pub flash: i32,
    pub kind: &'static str,
}

/// `GunnerCmdrGrenade` shot table (mortar/front/crouch frame bands).
pub const GUNCMDR_GRENADE_SHOTS: &[GuncmdrGrenadeShot] = &[
    GuncmdrGrenadeShot {
        frame_name: "c_attack205",
        spread: -0.1,
        flash: 242,
        kind: "mortar",
    },
    GuncmdrGrenadeShot {
        frame_name: "c_attack208",
        spread: 0.0,
        flash: 243,
        kind: "mortar",
    },
    GuncmdrGrenadeShot {
        frame_name: "c_attack211",
        spread: 0.1,
        flash: 244,
        kind: "mortar",
    },
    GuncmdrGrenadeShot {
        frame_name: "c_attack304",
        spread: -0.1,
        flash: 245,
        kind: "front",
    },
    GuncmdrGrenadeShot {
        frame_name: "c_attack307",
        spread: 0.0,
        flash: 246,
        kind: "front",
    },
    GuncmdrGrenadeShot {
        frame_name: "c_attack310",
        spread: 0.1,
        flash: 247,
        kind: "front",
    },
    GuncmdrGrenadeShot {
        frame_name: "c_attack911",
        spread: 0.25,
        flash: 248,
        kind: "crouch",
    },
    GuncmdrGrenadeShot {
        frame_name: "c_attack912",
        spread: 0.0,
        flash: 249,
        kind: "crouch",
    },
    GuncmdrGrenadeShot {
        frame_name: "c_attack913",
        spread: -0.25,
        flash: 250,
        kind: "crouch",
    },
];

/// `GunnerCmdrGrenade` shot for a live frame (`None` outside the table).
pub fn guncmdr_grenade_shot(frame: i32) -> Option<GuncmdrGrenadeShot> {
    for shot in GUNCMDR_GRENADE_SHOTS {
        if guncmdr_frame(shot.frame_name) == frame {
            return Some(*shot);
        }
    }
    None
}

/// Grenade speed by kind (mortar 850, front 600, crouch 800).
pub fn guncmdr_grenade_speed(kind: &str) -> f64 {
    match kind {
        "mortar" => 850.0,
        "front" => 600.0,
        _ => 800.0,
    }
}

/// Grenade shot spec (`fireGrenade` args 50/speed/2.5/90: damage, timer, radius).
pub fn guncmdr_grenade_spec(kind: &str) -> (f64, f64, f64, f64) {
    (50.0, guncmdr_grenade_speed(kind), 2.5, 90.0)
}

/// Crouch ion-ripper shot spec (`fireIonRipper` args 15/800/0x100000).
pub const GUNCMDR_ION_SHOT: (f64, f64, i32) = (15.0, 800.0, 0x100000);

/// Crouch ion-ripper sweep offset for shot `i` (`-0.25 + 0.125*(i+1)`).
pub fn guncmdr_grenade_ion_offset(index: usize) -> f64 {
    -0.25 + 0.125 * ((index as f64) + 1.0)
}

/// Grenade aim z adjustment (past 512 within z +/-64, add distance - 512).
pub fn guncmdr_grenade_adjusted_z(distance: f64, delta_z: f64) -> f64 {
    if distance > GUNCMDR_GRENADE_RANGE
        && delta_z < GUNCMDR_GRENADE_Z
        && delta_z > -GUNCMDR_GRENADE_Z
    {
        delta_z + distance - GUNCMDR_GRENADE_RANGE
    } else {
        delta_z
    }
}

/// Grenade pitch (`normalize(delta).z` clamped, mortar bonus, front drop).
/// `height_over` carries `enemy.z + enemy.min.z - body.z - body.max.z > 16`.
pub fn guncmdr_grenade_pitch(kind: &str, normalized_z: f64, height_over: bool) -> f64 {
    let mut pitch = normalized_z.clamp(GUNCMDR_PITCH_MIN, GUNCMDR_PITCH_MAX);
    if kind == "mortar" && height_over {
        pitch += 0.5;
    }
    if kind == "front" {
        pitch -= GUNCMDR_FRONT_DROP;
    }
    pitch
}

/// Grenade velocity bias `right` (`(random*2 - 1) * 10`).
pub fn guncmdr_grenade_right(random: f64) -> f64 {
    (random * 2.0 - 1.0) * 10.0
}

/// Grenade velocity bias `up` (fallback 200-jitter, else `random * 10`).
pub fn guncmdr_grenade_up(predicted_null: bool, r_up: f64, r_jitter: f64) -> f64 {
    if predicted_null {
        200.0 + (r_jitter * 2.0 - 1.0) * 10.0
    } else {
        r_up * 10.0
    }
}

/// Grenade gravity (`game.host.gravity()`, 800).
pub const GUNCMDR_GRENADE_GRAVITY: f64 = 800.0;

/// Kick hit offset (`fireHit` aim).
pub const GUNCMDR_KICK_OFFSET: [f64; 3] = [80.0, 0.0, -32.0];
/// Kick shot spec (`fireHit` args 15/400: damage/kick).
pub const GUNCMDR_KICK_SHOT: (f64, f64) = (15.0, 400.0);
/// Kick player pop-up velocity (z 270).
pub const GUNCMDR_KICK_POP: f64 = 270.0;
/// Kick melee re-arm delay (now + 3).
pub const GUNCMDR_KICK_MELEE_DELAY: f64 = 3.0;

/// Kick pop-up gate (enemy velocity below 270 pops to 270).
pub fn guncmdr_kick_pop(velocity_z: f64) -> bool {
    velocity_z < GUNCMDR_KICK_POP
}

/// Kick melee re-arm stamp (`now + 3`).
pub fn guncmdr_kick_melee_stamp(now: f64) -> f64 {
    now + GUNCMDR_KICK_MELEE_DELAY
}

/// Counter trace offset (`projectFlash` {20, 0, 14}).
pub const GUNCMDR_COUNTER_OFFSET: [f64; 3] = [20.0, 0.0, 14.0];
/// Counter slam spec (`slamRadiusDamage` args 15/250/200: damage/kick/radius).
pub const GUNCMDR_COUNTER_DAMAGE: f64 = 15.0;
/// Counter slam kick (250).
pub const GUNCMDR_COUNTER_KICK: f64 = 250.0;
/// Counter slam radius (200).
pub const GUNCMDR_COUNTER_RADIUS: f64 = 200.0;

/// Counter falloff (`1 - distance / radius` clamped above at 1).
pub fn guncmdr_counter_amount(distance: f64) -> f64 {
    slam_amount(distance, GUNCMDR_COUNTER_RADIUS)
}

/// Counter damage (`max(1, damage * amount^2)` truncated).
pub fn guncmdr_counter_damage(amount: f64) -> f64 {
    slam_damage(GUNCMDR_COUNTER_DAMAGE, amount)
}

/// Counter kick (`kick * amount^2` truncated).
pub fn guncmdr_counter_kick(amount: f64) -> f64 {
    (GUNCMDR_COUNTER_KICK * amount * amount).trunc()
}

/// Guncmdr counter victim plans over the host's nearby set at the trace end.
/// `canDamage` stays host-bound; here victims are filtered by health > 0,
/// mirroring the berserk slam plan with guncmdr counter constants.
pub fn guncmdr_counter_plan(
    origin: [f64; 3],
    victims: &[(u32, f64, [f64; 3])],
    exclude: u32,
) -> Vec<SlamVictim> {
    let mut out = Vec::new();
    for (actor, health, center) in victims {
        if *actor == exclude || *health <= 0.0 {
            continue;
        }
        let dx = center[0] - origin[0];
        let dy = center[1] - origin[1];
        let dz = center[2] - origin[2];
        let dist = (dx * dx + dy * dy + dz * dz).sqrt();
        let amount = guncmdr_counter_amount(dist);
        if amount <= 0.0 {
            continue;
        }
        out.push(SlamVictim {
            actor: *actor,
            amount,
            damage: guncmdr_counter_damage(amount),
            kick: guncmdr_counter_kick(amount),
            direction: if dist == 0.0 {
                [0.0, 0.0, 0.0]
            } else {
                [dx / dist, dy / dist, dz / dist]
            },
            point: origin,
            is_player: false,
        });
    }
    out
}

/// Live registration rows for this file: (classname, think seed, initial move).
pub fn live_registrations() -> Vec<(&'static str, &'static str, &'static str)> {
    vec![("monster_guncmdr", "guncmdr_run", GUNCMDR_INITIAL_MOVE)]
}

/// Whether a classname is in this file's live set.
pub fn is_live(classname: &str) -> bool {
    live_registrations().iter().any(|(c, _, _)| *c == classname)
}

fn distance_to_enemy(
    director: &Q2MonsterDirector,
    actor: u32,
    host: &dyn Q2MonsterHost,
) -> Option<f64> {
    let m = director.get(actor)?;
    let enemy = m.enemy?;
    let o = host.origin(actor);
    let e = host.origin(enemy);
    let dx = e[0] - o[0];
    let dy = e[1] - o[1];
    let dz = e[2] - o[2];
    Some((dx * dx + dy * dy + dz * dz).sqrt())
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

/// Absolute mortar height difference
/// `|body.z + bounds.min.z - enemy.z - bounds.max.z|`.
fn mortar_height(
    director: &Q2MonsterDirector,
    actor: u32,
    host: &dyn Q2MonsterHost,
) -> Option<f64> {
    let m = director.get(actor)?;
    let enemy = m.enemy?;
    let body = host.origin(actor);
    let enemy_o = host.origin(enemy);
    let (bmin, _bmax) = host.bounds(actor);
    let (_emin, emax) = host.bounds(enemy);
    Some((body[2] + bmin[2] - (enemy_o[2] + emax[2])).abs())
}

/// Executable guncmdr `run`.
pub fn execute_guncmdr_run(
    director: &mut Q2MonsterDirector,
    actor: u32,
    _host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    director.finish_dodge(actor);
    let stand = director.get(actor)?.stand_ground;
    let mv = guncmdr_run(stand);
    director.set_move(actor, mv);
    Some(mv)
}

/// Executable guncmdr `attack`: kick/chain/mortar/grenade-back routing. Clear
/// shots are eye-to-eye traces here (muzzle-offset precision stays
/// host-bound); the pitch-solve gates arrive as `can_mortar` / `can_front`
/// from the host's `calculatePitchToFire` sweep. Mortar ducks.
pub fn execute_guncmdr_attack(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
    can_mortar: bool,
    can_front: bool,
) -> Option<&'static str> {
    director.finish_dodge(actor);
    let distance = distance_to_enemy(director, actor, &*host)?;
    let height = mortar_height(director, actor, &*host)?;
    let (melee_ready, stand_ground) = {
        let m = director.get(actor)?;
        (m.melee_time < host.now(), m.stand_ground)
    };
    let clear_chain = trace_clear(director, actor, &*host, 0x46004003);
    let clear_mortar = trace_clear(director, actor, &*host, 0x46004003);
    let clear_front = trace_clear(director, actor, &*host, 0x46004003);
    let random = host.random();
    let mv = guncmdr_attack(
        distance,
        melee_ready,
        clear_chain,
        random,
        clear_mortar,
        height,
        clear_front,
        stand_ground,
        can_mortar,
        can_front,
    )?;
    director.set_move(actor, mv);
    if mv == "guncmdr_move_attack_mortar" {
        director.set_duck(actor, true);
    }
    Some(mv)
}

/// Executable guncmdr `fire_chain` (frame callback). Host supplies the
/// bounds-aware `canAdvance` trace outcome.
pub fn execute_guncmdr_fire_chain(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
    can_advance: bool,
) -> &'static str {
    let (stand_ground, enemy_present, distance) = match director.get(actor) {
        Some(m) => {
            let distance = distance_to_enemy(director, actor, &*host).unwrap_or(0.0);
            (m.stand_ground, m.enemy.is_some(), distance)
        }
        None => (true, false, 0.0),
    };
    let mv = guncmdr_fire_chain(stand_ground, enemy_present, distance, can_advance);
    director.set_move(actor, mv);
    mv
}

/// Executable guncmdr `refire_chain` (frame callback).
pub fn execute_guncmdr_refire_chain(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
    can_advance: bool,
) -> &'static str {
    director.finish_dodge(actor);
    let enemy = director.get(actor).and_then(|m| m.enemy);
    let alive = enemy.map(|e| host.health(e) > 0.0).unwrap_or(false);
    let visible = trace_clear(director, actor, &*host, 0x46004003);
    let (stand_ground, enemy_present, distance) = match director.get(actor) {
        Some(m) => {
            let distance = distance_to_enemy(director, actor, &*host).unwrap_or(0.0);
            (m.stand_ground, m.enemy.is_some(), distance)
        }
        None => (true, false, 0.0),
    };
    let random = host.random();
    if let Some(m) = director.get_mut(actor) {
        m.attack_state = AttackState::Straight;
    }
    let mv = guncmdr_refire_chain(
        alive,
        visible,
        random,
        stand_ground,
        enemy_present,
        distance,
        can_advance,
    );
    director.set_move(actor, mv);
    mv
}

/// Executable guncmdr `sidestep`: move + dodge-count save for the grenade and
/// mortar dodges (`entity.count = entity.frame` before `setMove`).
pub fn execute_guncmdr_sidestep(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let (current, lefty, frame) = {
        let m = director.get(actor)?;
        (m.current_move.name.clone(), m.lefty, m.frame)
    };
    let mv = guncmdr_sidestep(&current, lefty)?;
    if current == "guncmdr_move_attack_grenade_back" || current == "guncmdr_move_attack_mortar" {
        host.set_count(actor, frame);
    }
    director.set_move(actor, mv);
    Some(mv)
}

fn guncmdr_resume(
    director: &mut Q2MonsterDirector,
    actor: u32,
    mv: &'static str,
    count: i32,
) -> &'static str {
    director.set_move(actor, mv);
    if let Some(m) = director.get_mut(actor) {
        m.attack_state = AttackState::Straight;
        m.frame = count;
    }
    mv
}

/// Executable guncmdr `grenade_mortar_resume` (frame callback).
pub fn execute_guncmdr_grenade_mortar_resume(
    director: &mut Q2MonsterDirector,
    actor: u32,
    _host: &mut dyn Q2MonsterHost,
    count: i32,
) -> &'static str {
    guncmdr_resume(director, actor, "guncmdr_move_attack_mortar", count)
}

/// Executable guncmdr `grenade_back_dodge_resume` (frame callback).
pub fn execute_guncmdr_grenade_back_dodge_resume(
    director: &mut Q2MonsterDirector,
    actor: u32,
    _host: &mut dyn Q2MonsterHost,
    count: i32,
) -> &'static str {
    guncmdr_resume(director, actor, "guncmdr_move_attack_grenade_back", count)
}

/// Executable guncmdr `kick_finished` (frame callback): melee re-arm, then
/// attack routing.
pub fn execute_guncmdr_kick_finished(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
    can_mortar: bool,
    can_front: bool,
) -> Option<&'static str> {
    let stamp = guncmdr_kick_melee_stamp(host.now());
    if let Some(m) = director.get_mut(actor) {
        m.melee_time = stamp;
    }
    execute_guncmdr_attack(director, actor, host, can_mortar, can_front)
}

/// Executable guncmdr `kick` (frame callback): `hit` is the host's
/// `fireHit` outcome; a hit on a player below 270 pops to z 270.
/// Returns whether the pop-up was applied.
pub fn execute_guncmdr_kick(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
    hit: bool,
) -> bool {
    if !hit {
        return false;
    }
    let enemy = match director.get(actor).and_then(|m| m.enemy) {
        Some(e) => e,
        None => return false,
    };
    if !host.is_player(enemy) {
        return false;
    }
    let velocity = host.velocity(enemy);
    if !guncmdr_kick_pop(velocity[2]) {
        return false;
    }
    host.add_velocity(enemy, [0.0, 0.0, GUNCMDR_KICK_POP - velocity[2]]);
    true
}

/// Executable guncmdr `counter` (`GunnerCmdrCounter` frame callback): trace to
/// the counter offset and victim plans. Damage delivery and the slam-effect
/// emission stay host-bound.
pub fn execute_guncmdr_counter(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Vec<SlamVictim> {
    let origin = host.origin(actor);
    let yaw = host.body_yaw(actor);
    let start = project_flash(origin, yaw, GUNCMDR_COUNTER_OFFSET);
    let trace_end = host.trace_ground(origin, start, actor, 3).end;
    let near = host.nearby(trace_end, GUNCMDR_COUNTER_RADIUS * 2.0);
    let mut rows = Vec::new();
    for id in &near {
        let h = host.health(*id);
        if host.is_player(*id) && !host.is_grounded(*id) {
            continue;
        }
        rows.push((*id, h, host.origin(*id)));
    }
    let _ = director;
    guncmdr_counter_plan(trace_end, &rows, actor)
}

/// Decided chaingun shot (`GunnerCmdrFire`): flash band plus the fixed
/// `fireFlechette` spec. Muzzle projection (`projectFlash`/`muzzleOffset`),
/// `predictedDirection` lead solve and the `fireFlechette`/`monsterFlash`
/// spawn/emit stay host-bound; the host adds `jitter` to its predicted aim.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GuncmdrChainPlan {
    pub flash: i32,
    pub damage: f64,
    pub speed: f64,
    pub kick: f64,
    pub lead: f64,
    pub jitter: [f64; 3],
}

/// Decided grenade shot (`GunnerCmdrGrenade`): frame flash/spread plus
/// pitch/biases and the fixed `fireGrenade`/`fireIonRipper` spec. Muzzle
/// projection, `calculatePitchToFire`/`predictedDirection` solves and the
/// spawn/emit stay host-bound; `predicted_null` carries the host's
/// pitch-solve outcome for the `up` bias. Crouch (`kind == "crouch"`) fires
/// three ion-rippers at `guncmdr_grenade_ion_offset` sweeps; the host must
/// loop `GUNCMDR_ION_SHOT` there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GuncmdrGrenadePlan {
    pub flash: i32,
    pub kind: &'static str,
    pub spread: f64,
    pub pitch: f64,
    pub right: f64,
    pub up: f64,
    pub damage: f64,
    pub speed: f64,
    pub radius: f64,
    pub radius_damage: f64,
    pub gravity: f64,
    pub effects: i32,
}

/// Executable guncmdr `GunnerCmdrFire` (frame callback). Enemy-less is
/// `None`, matching the TS early return.
pub fn execute_guncmdr_fire(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<GuncmdrChainPlan> {
    let (frame, has_enemy) = {
        let m = director.get(actor)?;
        (m.frame, m.enemy.is_some())
    };
    if !has_enemy {
        return None;
    }
    let flash = guncmdr_chain_flash(frame);
    let lead = host.random() * GRENADE_LEAD;
    let rx = host.random();
    let ry = host.random();
    let rz = host.random();
    let jitter = guncmdr_chain_jitter([0.0, 0.0, 0.0], rx, ry, rz);
    let (damage, speed, kick) = GUNCMDR_CHAIN_SHOT;
    Some(GuncmdrChainPlan {
        flash,
        damage,
        speed,
        kick,
        lead,
        jitter,
    })
}

/// Executable guncmdr `GunnerCmdrGrenade` (frame callback). Eye-to-eye
/// traces proxy the TS muzzle `clearShot`/`visible` checks; the pitch-solve
/// outcome arrives as `predicted_null` from the host's
/// `calculatePitchToFire` sweep. Eye-level `projectFlash` aim, the
/// `predictedDirection` crouch solve and `fireGrenade`/`fireIonRipper` /
/// `monsterFlash` delivery stay host-bound.
pub fn execute_guncmdr_grenade(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
    predicted_null: bool,
) -> Option<GuncmdrGrenadePlan> {
    let (frame, manual, blind, enemy) = {
        let m = director.get(actor)?;
        (m.frame, m.manual_steering, m.blind_target, m.enemy?)
    };
    let shot = guncmdr_grenade_shot(frame)?;
    let visible = trace_clear(director, actor, &*host, 0x46004003);
    let target = if manual && !visible {
        blind
    } else {
        host.origin(enemy)
    };
    if manual && !visible && target == [0.0, 0.0, 0.0] {
        return None;
    }
    if shot.kind == "crouch" {
        let (damage, speed, effects) = GUNCMDR_ION_SHOT;
        return Some(GuncmdrGrenadePlan {
            flash: shot.flash,
            kind: shot.kind,
            spread: shot.spread,
            pitch: 0.0,
            right: 0.0,
            up: 0.0,
            damage,
            speed,
            radius: 0.0,
            radius_damage: 0.0,
            gravity: GUNCMDR_GRENADE_GRAVITY,
            effects,
        });
    }
    let origin = host.origin(actor);
    let dx = target[0] - origin[0];
    let dy = target[1] - origin[1];
    let dz = target[2] - origin[2];
    let distance = (dx * dx + dy * dy + dz * dz).sqrt();
    let adjusted_z = guncmdr_grenade_adjusted_z(distance, dz);
    let adj_len = (dx * dx + dy * dy + adjusted_z * adjusted_z).sqrt();
    let normalized_z = if adj_len == 0.0 {
        0.0
    } else {
        adjusted_z / adj_len
    };
    let enemy_o = host.origin(enemy);
    let (_bmin, bmax) = host.bounds(actor);
    let (emin, _emax) = host.bounds(enemy);
    let height_over = enemy_o[2] + emin[2] - origin[2] - bmax[2] > GUNCMDR_MORTAR_BONUS;
    let pitch = guncmdr_grenade_pitch(shot.kind, normalized_z, height_over);
    let right = guncmdr_grenade_right(host.random());
    let r_up = host.random();
    let up = guncmdr_grenade_up(predicted_null, r_up, r_up);
    let (damage, speed, radius, radius_damage) = guncmdr_grenade_spec(shot.kind);
    Some(GuncmdrGrenadePlan {
        flash: shot.flash,
        kind: shot.kind,
        spread: shot.spread,
        pitch,
        right,
        up,
        damage,
        speed,
        radius,
        radius_damage,
        gravity: GUNCMDR_GRENADE_GRAVITY,
        effects: 0,
    })
}

// ---------------------------------------------------------------------------
// Definition factory, initialize/restore, jump/duck/blocked/pain/die and the
// death/idle callbacks. Kernels are pure; `execute_*` functions draw host
// randomness/reads and apply the decision through the director/host seam.
// Host remainder (documented, not faked): `entity.viewHeight` /
// `inventory.configure` / `bindPowerArmorCells` / `setPoweredProtection`
// writes, the `blockedCheckPlatform`/`blockedCheckJump` traces,
// `projectFlash` muzzle offsets, `hurt`/gib spawns beyond `spawn_gib`
// plans, and the head-gib reposition after `death5`.
// ---------------------------------------------------------------------------

/// Guncmdr definition bounds (`bounds`).
pub const GUNCMDR_BOUNDS_MIN: [f64; 3] = [-16.0, -16.0, -24.0];
/// Guncmdr definition bounds (`max`).
pub const GUNCMDR_BOUNDS_MAX: [f64; 3] = [16.0, 16.0, 36.0];
/// Guncmdr `initialize` entity scale (1.25).
pub const GUNCMDR_ENTITY_SCALE: f64 = 1.25;
/// Guncmdr `initialize` skin (2).
pub const GUNCMDR_SKIN: i32 = 2;
/// Guncmdr `initialize` normal height (45).
pub const GUNCMDR_NORMAL_HEIGHT: f64 = 45.0;
/// Guncmdr `initialize` view height (37, host-applied).
pub const GUNCMDR_VIEW_HEIGHT: f64 = 37.0;
/// Guncmdr `initialize` hull min (scale 1.25 stretched bounds).
pub const GUNCMDR_INIT_BOUNDS_MIN: [f64; 3] = [-20.0, -20.0, -30.0];
/// Guncmdr `initialize` hull max.
pub const GUNCMDR_INIT_BOUNDS_MAX: [f64; 3] = [20.0, 20.0, 45.0];
/// Guncmdr corpse hull (`guncmdr_dead`): min(-16,-16,-24) max(16,16,-8)
/// scaled by the initialize entity scale (1.25).
pub const GUNCMDR_CORPSE_BOUNDS: ([f64; 3], [f64; 3]) =
    ([-20.0, -20.0, -30.0], [20.0, 20.0, -10.0]);
/// Guncmdr `guncmdr_shrink` bounds max z (`-4 * scale`).
pub const GUNCMDR_SHRINK_MAX_Z: f64 = -4.0 * GUNCMDR_ENTITY_SCALE;
/// Guncmdr pain window (3s).
pub const GUNCMDR_PAIN_WINDOW: f64 = 3.0;
/// Guncmdr death sound.
pub const GUNCMDR_DEATH_SOUND: &str = "guncmdr/gcdrdeath1.wav";

/// Guncmdr pain sound (coin flip).
pub fn guncmdr_pain_sound(random: f64) -> &'static str {
    if random < 0.5 {
        "guncmdr/gcdrpain2.wav"
    } else {
        "guncmdr/gcdrpain1.wav"
    }
}

/// Guncmdr definition row (TS `createGunCommanderDefinition` return).
/// Melee (kick) and ranged (chain/grenade); no blind fire. The
/// `initialize` skin/bounds/mass/height stamps apply at spawn through
/// [`execute_guncmdr_initialize`].
pub fn guncmdr_definition() -> Q2MonsterDefinition {
    Q2MonsterDefinition {
        classname: GUNCMDR_CLASSNAME,
        kind: GUNCMDR_KIND,
        model: GUNCMDR_MODEL,
        health: GUNCMDR_HEALTH,
        gib_health: GUNCMDR_GIB,
        mass: GUNCMDR_MASS,
        bounds_min: GUNCMDR_BOUNDS_MIN,
        bounds_max: GUNCMDR_BOUNDS_MAX,
        scale: GUNCMDR_SCALE,
        initial_move: GUNCMDR_INITIAL_MOVE,
        has_melee: true,
        has_ranged: true,
        blind_fire: false,
        skin: 0,
        count: 0,
        expansion: Some("rerelease"),
    }
}

/// Guncmdr definition rows, in TS order (single row).
pub fn guncmdr_definitions() -> Vec<Q2MonsterDefinition> {
    vec![guncmdr_definition()]
}

/// TS `createGunCommanderDefinition(weapons)` assembly. The `weapons`
/// (`fire*` calls) stay host-bound; the row is identical to
/// [`guncmdr_definitions`].
pub fn create_gun_commander_definition() -> Q2MonsterDefinition {
    guncmdr_definition()
}

/// Think callback names for the host scheduler.
pub fn think_callbacks() -> Vec<&'static str> {
    GUNCMDR_THINK.to_vec()
}

/// Register the guncmdr definition into a director (duplicate-safe).
/// Register before the `execute_*` frame callbacks.
pub fn register_guncmdr(director: &mut Q2MonsterDirector) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    for def in guncmdr_definitions() {
        let _ = director.register(def);
        out.push(def.classname.to_string());
    }
    Ok(out)
}

/// Power-armor bind plan (`bindPowerArmorCells` +
/// `inventory.configure("q2:monster-power")` + `setPoweredProtection`).
/// Inventory and powered-protection writes have no `Q2MonsterHost` seam;
/// the host applies this plan.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GuncmdrArmorPlan {
    pub cells: f64,
    pub capacity: f64,
    pub kind: &'static str,
}

/// Power-armor kind by `power_armor_type` (0 none, 1 screen, else shield).
pub fn guncmdr_armor_kind(armor_type: f64) -> &'static str {
    if armor_type == 0.0 {
        "none"
    } else if armor_type == 1.0 {
        "screen"
    } else {
        "shield"
    }
}

/// Power-armor plan (`capacity = max(200, cells)`).
pub fn guncmdr_armor_plan(cells: f64, armor_type: f64) -> GuncmdrArmorPlan {
    GuncmdrArmorPlan {
        cells,
        capacity: GUNCMDR_ARMOR_POWER.max(cells),
        kind: guncmdr_armor_kind(armor_type),
    }
}

/// Executable guncmdr `initialize`: scale hull, normal height, bumped
/// mass and skin 2. `cells` / `armor_type` are the host spawnfields
/// (`power_armor_power` default 200, `power_armor_type` default 2 — no
/// seam). Host remainder: `entity.viewHeight` (37),
/// `inventory.create`/`configure` and the `bindPowerArmorCells` /
/// `setPoweredProtection` writes carry through the returned plan.
pub fn execute_guncmdr_initialize(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
    cells: f64,
    armor_type: f64,
) -> Option<GuncmdrArmorPlan> {
    {
        let m = director.get_mut(actor)?;
        m.scale = GUNCMDR_SCALE * GUNCMDR_ENTITY_SCALE;
        m.bounds_min = GUNCMDR_INIT_BOUNDS_MIN;
        m.bounds_max = GUNCMDR_INIT_BOUNDS_MAX;
        m.normal_height = GUNCMDR_NORMAL_HEIGHT;
        m.mass = GUNCMDR_BUMP_MASS;
    }
    host.set_skin(actor, GUNCMDR_SKIN);
    Some(guncmdr_armor_plan(cells, armor_type))
}

/// Executable guncmdr `restore` (`bindArmor` re-bind plan; the TS
/// `restore` is `bindArmor` and has no spawnflag gate).
pub fn execute_guncmdr_restore(
    _director: &mut Q2MonsterDirector,
    _actor: u32,
    cells: f64,
    armor_type: f64,
) -> GuncmdrArmorPlan {
    guncmdr_armor_plan(cells, armor_type)
}

/// Guncmdr `jump` impulse (forward/up: low 100/300, high 150/400).
pub fn guncmdr_jump(high: bool) -> (f64, f64) {
    if high {
        (150.0, 400.0)
    } else {
        (100.0, 300.0)
    }
}

/// Executable guncmdr `guncmdr_jump_now` / `guncmdr_jump2_now`: velocity
/// delta. Forward is approximated from body yaw (`angleVectorsRule`
/// forward); the host must apply it through `add_velocity` (no fake hull
/// write).
pub fn execute_guncmdr_jump(
    _director: &mut Q2MonsterDirector,
    actor: u32,
    high: bool,
    host: &mut dyn Q2MonsterHost,
) -> [f64; 3] {
    let (fwd, upv) = guncmdr_jump(high);
    let yaw = host.body_yaw(actor).to_radians();
    let delta = [yaw.cos() * fwd, yaw.sin() * fwd, upv];
    host.add_velocity(actor, delta);
    delta
}

/// Guncmdr `jump_wait_land` frame step (advance once grounded or the jump
/// clock finished).
pub fn guncmdr_jump_wait_frame(frame: i32, grounded: bool, jump_finished: bool) -> i32 {
    frame + if grounded || jump_finished { 1 } else { 0 }
}

/// Executable guncmdr `guncmdr_jump_wait_land` (frame callback).
/// `monsterJumpFinished` is the rerelease jump clock (`jump_time < now`);
/// like the gunner sibling, it also clamps a slow forward speed to 150
/// (rerelease) as an `add_velocity` delta over the current velocity.
pub fn execute_guncmdr_jump_wait_land(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) {
    let (frame, jump_time, now) = match director.get(actor) {
        Some(m) => (m.frame, m.jump_time, host.now()),
        None => return,
    };
    if host.edition_rerelease() {
        let vel = host.velocity(actor);
        let yaw = host.body_yaw(actor).to_radians();
        // TS keys on the element-wise product length with the forward
        // vector (pitch stays host-bound; yaw-only here).
        let fwd = [yaw.cos(), yaw.sin()];
        let fwd_len = ((vel[0] * fwd[0]).powi(2) + (vel[1] * fwd[1]).powi(2)).sqrt();
        if fwd_len < 150.0 {
            let desired_z = vel[2];
            host.add_velocity(
                actor,
                [
                    fwd[0] * 150.0 - vel[0],
                    fwd[1] * 150.0 - vel[1],
                    desired_z - vel[2],
                ],
            );
        }
    }
    let finished = jump_time < now;
    let grounded = host.is_grounded(actor);
    if let Some(m) = director.get_mut(actor) {
        m.next_frame = guncmdr_jump_wait_frame(frame, grounded, finished);
    }
}

/// Guncmdr `duck` decision.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GuncmdrDuck {
    /// Jump/jump2 presses the duck request (no state change).
    Refuse,
    /// A dodge variant clears the duck (`setDuck(false)`).
    Undodge,
    /// Any other move ducks into `guncmdr_move_duck_attack`.
    Duck,
}

/// Guncmdr `duck` kernel (current-move gate).
pub fn guncmdr_duck(move_name: &str) -> GuncmdrDuck {
    if matches!(move_name, "guncmdr_move_jump" | "guncmdr_move_jump2") {
        GuncmdrDuck::Refuse
    } else if move_name.contains("_dodge") {
        GuncmdrDuck::Undodge
    } else {
        GuncmdrDuck::Duck
    }
}

/// Executable guncmdr `duck` (species override): jump refuses, dodge
/// variants undodge, anything else ducks to `guncmdr_move_duck_attack`.
pub fn execute_guncmdr_duck(
    director: &mut Q2MonsterDirector,
    actor: u32,
    _host: &mut dyn Q2MonsterHost,
) -> bool {
    let move_name = match director.get(actor) {
        Some(m) => m.current_move.name.clone(),
        None => return false,
    };
    match guncmdr_duck(&move_name) {
        GuncmdrDuck::Refuse => false,
        GuncmdrDuck::Undodge => {
            director.set_duck(actor, false);
            false
        }
        GuncmdrDuck::Duck => {
            director.set_move(actor, "guncmdr_move_duck_attack");
            true
        }
    }
}

/// Guncmdr `blocked` jump move by the `blockedCheckJump` result.
pub fn guncmdr_blocked_move(jump_result: &str) -> Option<&'static str> {
    match jump_result {
        "up" => Some("guncmdr_move_jump2"),
        "down" => Some("guncmdr_move_jump"),
        _ => None,
    }
}

/// Executable guncmdr `blocked`: platform/jump gate. Trace outcomes
/// (`blockedCheckPlatform`/`blockedCheckJump` with drop 192, rise 40,
/// `can_jump = (spawnflags & 8) == 0`) stay host-bound; the host passes
/// `platform_hit` and the jump result, the director applies the move.
pub fn execute_guncmdr_blocked(
    director: &mut Q2MonsterDirector,
    actor: u32,
    platform_hit: bool,
    jump_result: &str,
) -> bool {
    if platform_hit {
        return true;
    }
    if jump_result == "none" {
        return false;
    }
    if jump_result != "turn" {
        let has_enemy = director.get(actor).and_then(|m| m.enemy).is_some();
        if has_enemy {
            director.finish_dodge(actor);
            if let Some(mv) = guncmdr_blocked_move(jump_result) {
                director.set_move(actor, mv);
            }
        }
    }
    true
}

/// Executable guncmdr `pain`: skin stamp, jump/duck window gates, dodge
/// rolls, sound, move, timer. `attacker` is the TS `reaction.attacker`
/// (`None` skips the dodge roll and the behind gate); `chainfist` is the
/// caller-owned `chainfist(context)` cause gate. `finishDodge` runs
/// first and `reactsToPain` gates the move (timer still stamps first).
/// `damage >= 35` adds the [`PAIN_EXTRA`] window.
pub fn execute_guncmdr_pain(
    director: &mut Q2MonsterDirector,
    actor: u32,
    damage: f64,
    attacker: Option<u32>,
    chainfist: bool,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    director.finish_dodge(actor);
    let (health, max_health, move_name, pain_time, now) = {
        let m = director.get(actor)?;
        (
            host.health(actor),
            m.max_health,
            m.current_move.name.clone(),
            m.pain_time,
            host.now(),
        )
    };
    // TS `skin | 1` / `skin & ~1` over the initialize skin (2); the
    // director has no skin getter, so the host remainder owns the base.
    host.set_skin(
        actor,
        if health < max_health / 2.0 {
            GUNCMDR_SKIN | 1
        } else {
            GUNCMDR_SKIN & !1
        },
    );
    if matches!(
        move_name.as_str(),
        "guncmdr_move_jump" | "guncmdr_move_jump2" | "guncmdr_move_duck_attack"
    ) {
        return None;
    }
    if now < pain_time {
        if host.random() < DODGE_CHANCE {
            if let Some(attacker) = attacker {
                director.dodge(
                    actor,
                    attacker,
                    host.frame_seconds(),
                    false,
                    0.0,
                    0.0,
                    false,
                    host,
                );
            }
        }
        return None;
    }
    if let Some(m) = director.get_mut(actor) {
        m.pain_time = now + GUNCMDR_PAIN_WINDOW;
    }
    let pain_roll = host.random();
    host.emit_sound(actor, guncmdr_pain_sound(pain_roll));
    // TS `pain`: sound/painTime apply before the `reactsToPain` gate
    // (`!ducked && !combatPoint && (skill < 3 || chainfist)`).
    let (ducked, combat_point) = {
        let m = director.get(actor)?;
        (m.ducked, m.combat_point)
    };
    if !reacts_to_pain(ducked, combat_point, host.skill(), chainfist) {
        if host.random() < DODGE_CHANCE {
            if let Some(attacker) = attacker {
                director.dodge(
                    actor,
                    attacker,
                    host.frame_seconds(),
                    false,
                    0.0,
                    0.0,
                    false,
                    host,
                );
            }
        }
        return None;
    }
    let behind = match attacker {
        Some(attacker) => {
            let o = host.origin(actor);
            let a = host.origin(attacker);
            let yaw = host.body_yaw(actor);
            let forward = [yaw.to_radians().cos(), yaw.to_radians().sin(), 0.0];
            guncmdr_behind(guncmdr_behind_dot(
                [a[0] - o[0], a[1] - o[1], a[2] - o[2]],
                forward,
            ))
        }
        None => false,
    };
    let mv = pain_move(damage, host.random(), behind);
    if let Some(m) = director.get_mut(actor) {
        m.manual_steering = false;
        if damage >= 35.0 {
            m.pain_time += PAIN_EXTRA;
        }
    }
    if ducked {
        director.set_duck(actor, false);
    }
    director.set_move(actor, mv);
    Some(mv)
}

/// Guncmdr `die` death5 head-shot gate: shot height within 4 of the view
/// top and low vertical velocity.
pub fn guncmdr_death5_headshot(origin_z: f64, view_height: f64, point_z: f64, vel_z: f64) -> bool {
    (origin_z + view_height - point_z).abs() <= 4.0 && vel_z < 65.0
}

/// Guncmdr `die` early-return gate: pain5 before `c_pain508` or pain6
/// before `c_pain607` sets no death move.
pub fn guncmdr_pain_frame_blocked(move_name: &str, frame: i32) -> bool {
    (move_name == "guncmdr_move_pain5" && frame < guncmdr_frame("c_pain508"))
        || (move_name == "guncmdr_move_pain6" && frame < guncmdr_frame("c_pain607"))
}

/// Guncmdr `die` behind-the-inflictor move: death3/death7/pain6 by
/// `floor(random * (pain6 ? 2 : 3))`.
pub fn guncmdr_death_behind_move(move_name: &str, random: f64) -> &'static str {
    let choices = if move_name == "guncmdr_move_pain6" {
        2.0
    } else {
        3.0
    };
    let pick = (random * choices).floor() as i32;
    if pick == 0 {
        "guncmdr_move_death3"
    } else if pick == 1 {
        "guncmdr_move_death7"
    } else {
        "guncmdr_move_pain6"
    }
}

/// Guncmdr `die` front move: death4/pain5 by
/// `floor(random * (pain5 ? 1 : 2))`.
pub fn guncmdr_death_front_move(move_name: &str, random: f64) -> &'static str {
    let choices = if move_name == "guncmdr_move_pain5" {
        1.0
    } else {
        2.0
    };
    if (random * choices).floor() as i32 == 0 {
        "guncmdr_move_death4"
    } else {
        "guncmdr_move_pain5"
    }
}

/// Executable guncmdr `die`: gib or death move. `damage` is the TS
/// `reaction.damage` driving the gib impulse; `point` is the
/// `reaction.point` for the death5 head-shot gate; `inflictor` is the
/// TS `reaction.inflictor` (`None` reads front). `cause` is
/// caller-owned (`entity.lastAttack?.cause` for the `checkGib` means-20
/// clause). Gib models stay host-bound (counts/options only, like
/// gunner); the death5 head reposition (`origin + {0,0,24}`, velocity
/// `dir*100` with z 200) stays host-bound.
pub fn execute_guncmdr_die(
    director: &mut Q2MonsterDirector,
    actor: u32,
    damage: f64,
    point: [f64; 3],
    inflictor: Option<u32>,
    host: &mut dyn Q2MonsterHost,
    cause: Option<LastAttackCause>,
) -> Option<&'static str> {
    let (health, gib_health, dead) = {
        let m = director.get(actor)?;
        (host.health(actor), m.gib_health, m.dead)
    };
    let should_gib = check_gib(health, gib_health, dead, cause);
    if dead && !should_gib {
        return None;
    }
    if should_gib {
        host.emit_sound(actor, "misc/udeath.wav");
        // TS halves the live skin (`trunc(skin / 2)`, truncating division
        // like `Math.trunc`); reads back through the `skin_of` seam.
        host.set_skin(actor, host.skin_of(actor) / 2);
        let origin = host.origin(actor);
        let (bmin, bmax) = host.bounds(actor);
        let vel = host.velocity(actor);
        let rerelease = host.edition_rerelease();
        let def = GibOptions::default();
        let mut plans = Vec::new();
        // 2x bone + 2x sm_meat (plain toss gibs).
        for _ in 0..2 {
            for _ in 0..2 {
                if let Ok(p) = gib_spawn_plan(
                    origin,
                    bmin,
                    bmax,
                    vel,
                    [0.0, 0.0, 0.0],
                    [0.0, 0.0, 0.0],
                    0,
                    0,
                    0,
                    damage,
                    def,
                    rerelease,
                    [host.random() * 2.0 - 1.0, host.random() * 2.0 - 1.0],
                    host.random(),
                    [host.random(), host.random(), host.random()],
                    host.random(),
                ) {
                    plans.push(p);
                }
            }
        }
        // Gear (plain toss gib).
        if let Ok(p) = gib_spawn_plan(
            origin,
            bmin,
            bmax,
            vel,
            [0.0, 0.0, 0.0],
            [0.0, 0.0, 0.0],
            0,
            0,
            0,
            damage,
            def,
            rerelease,
            [host.random() * 2.0 - 1.0, host.random() * 2.0 - 1.0],
            host.random(),
            [host.random(), host.random(), host.random()],
            host.random(),
        ) {
            plans.push(p);
        }
        // Skinned parts: chest/garm/gun/foot (garm/gun upright).
        for part in ["chest", "garm", "gun", "foot"] {
            if let Ok(p) = gib_spawn_plan(
                origin,
                bmin,
                bmax,
                vel,
                [0.0, 0.0, 0.0],
                [0.0, 0.0, 0.0],
                0,
                0,
                0,
                damage,
                GibOptions {
                    skinned: true,
                    upright: part == "garm" || part == "gun",
                    ..def
                },
                rerelease,
                [host.random() * 2.0 - 1.0, host.random() * 2.0 - 1.0],
                host.random(),
                [host.random(), host.random(), host.random()],
                host.random(),
            ) {
                plans.push(p);
            }
        }
        // Head (or a further sm_meat when not dying by death5).
        if let Ok(p) = gib_spawn_plan(
            origin,
            bmin,
            bmax,
            vel,
            [0.0, 0.0, 0.0],
            [0.0, 0.0, 0.0],
            0,
            0,
            0,
            damage,
            GibOptions {
                head: true,
                skinned: true,
                ..def
            },
            rerelease,
            [host.random() * 2.0 - 1.0, host.random() * 2.0 - 1.0],
            host.random(),
            [host.random(), host.random(), host.random()],
            host.random(),
        ) {
            plans.push(p);
        }
        for p in &plans {
            host.spawn_gib(p);
        }
        if let Some(m) = director.get_mut(actor) {
            m.dead = true;
            m.gibbed = true;
        }
        return None;
    }
    host.emit_sound(actor, GUNCMDR_DEATH_SOUND);
    let (move_name, frame) = {
        let m = director.get(actor)?;
        (m.current_move.name.clone(), m.frame)
    };
    if let Some(m) = director.get_mut(actor) {
        m.dead = true;
    }
    host.set_can_damage(actor, true);
    if guncmdr_pain_frame_blocked(&move_name, frame) {
        return None;
    }
    let origin = host.origin(actor);
    let vel = host.velocity(actor);
    if guncmdr_death5_headshot(origin[2], host.view_height(actor), point[2], vel[2]) {
        director.set_move(actor, "guncmdr_move_death5");
        // Head gib (`{ head: true, skinned: true }`); the reposition
        // stays host-bound (see the fn doc).
        let (bmin, bmax) = host.bounds(actor);
        let rerelease = host.edition_rerelease();
        let def = GibOptions {
            head: true,
            skinned: true,
            ..GibOptions::default()
        };
        if let Ok(p) = gib_spawn_plan(
            origin,
            bmin,
            bmax,
            vel,
            [0.0, 0.0, 0.0],
            [0.0, 0.0, 0.0],
            0,
            0,
            0,
            damage,
            def,
            rerelease,
            [host.random() * 2.0 - 1.0, host.random() * 2.0 - 1.0],
            host.random(),
            [host.random(), host.random(), host.random()],
            host.random(),
        ) {
            host.spawn_gib(&p);
        }
        return Some("guncmdr_move_death5");
    }
    let behind = match inflictor {
        Some(inf) => {
            let o = host.origin(actor);
            let a = host.origin(inf);
            let yaw = host.body_yaw(actor);
            let forward = [yaw.to_radians().cos(), yaw.to_radians().sin(), 0.0];
            guncmdr_behind(guncmdr_behind_dot(
                [a[0] - o[0], a[1] - o[1], a[2] - o[2]],
                forward,
            ))
        }
        None => false,
    };
    let mv = if behind {
        guncmdr_death_behind_move(&move_name, host.random())
    } else {
        guncmdr_death_front_move(&move_name, host.random())
    };
    director.set_move(actor, mv);
    Some(mv)
}

/// Guncmdr `guncmdr_fidget` kernel (no enemy, off the ground, 5% roll).
pub fn guncmdr_fidget(stand_ground: bool, has_enemy: bool, random: f64) -> bool {
    !stand_ground && !has_enemy && random <= FIDGET_CHANCE
}

/// Executable guncmdr `guncmdr_fidget` (frame callback).
pub fn execute_guncmdr_fidget(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let (stand, has_enemy) = {
        let m = director.get(actor)?;
        (m.stand_ground, m.enemy.is_some())
    };
    if guncmdr_fidget(stand, has_enemy, host.random()) {
        director.set_move(actor, "guncmdr_move_fidget");
        return Some("guncmdr_move_fidget");
    }
    None
}

/// Guncmdr `guncmdr_pain5_to_death1` gate (health below zero).
pub fn guncmdr_pain5_to_death1(health: f64) -> bool {
    health < 0.0
}

/// Executable guncmdr `guncmdr_pain5_to_death1` (frame callback).
pub fn execute_guncmdr_pain5_to_death1(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    if guncmdr_pain5_to_death1(host.health(actor)) {
        director.set_move(actor, "guncmdr_move_death1");
        return Some("guncmdr_move_death1");
    }
    None
}

/// Guncmdr `guncmdr_pain5_to_death2` gate (health below zero, 50% roll).
pub fn guncmdr_pain5_to_death2(health: f64, random: f64) -> bool {
    health < 0.0 && random < 0.5
}

/// Executable guncmdr `guncmdr_pain5_to_death2` (frame callback).
pub fn execute_guncmdr_pain5_to_death2(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    if guncmdr_pain5_to_death2(host.health(actor), host.random()) {
        director.set_move(actor, "guncmdr_move_death2");
        return Some("guncmdr_move_death2");
    }
    None
}

/// Guncmdr `guncmdr_pain6_to_death6` gate (health below zero).
pub fn guncmdr_pain6_to_death6(health: f64) -> bool {
    health < 0.0
}

/// Executable guncmdr `guncmdr_pain6_to_death6` (frame callback).
pub fn execute_guncmdr_pain6_to_death6(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    if guncmdr_pain6_to_death6(host.health(actor)) {
        director.set_move(actor, "guncmdr_move_death6");
        return Some("guncmdr_move_death6");
    }
    None
}

/// Executable guncmdr `guncmdr_dead` (corpse): stamps the corpse hull.
/// Host remainder: the `corpse` flag, toss motion, cancel and the
/// `monster_dead_think` schedule have no seam.
pub fn execute_guncmdr_dead(
    director: &mut Q2MonsterDirector,
    actor: u32,
    _host: &mut dyn Q2MonsterHost,
) -> ([f64; 3], [f64; 3]) {
    if let Some(m) = director.get_mut(actor) {
        m.bounds_min = GUNCMDR_CORPSE_BOUNDS.0;
        m.bounds_max = GUNCMDR_CORPSE_BOUNDS.1;
        m.dead = true;
    }
    GUNCMDR_CORPSE_BOUNDS
}

/// Executable guncmdr `guncmdr_shrink` bounds max-z (host applies the
/// hull). The `serverFlags |= 2` stamp stays host-bound.
pub fn execute_guncmdr_shrink(
    _director: &mut Q2MonsterDirector,
    _actor: u32,
    _host: &mut dyn Q2MonsterHost,
) -> f64 {
    GUNCMDR_SHRINK_MAX_Z
}
