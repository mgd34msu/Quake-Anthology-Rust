// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 missionpack misc world kernels. Pure core of `rogue-hazards.ts`,
//! `hipnotic-misc.ts`, and `rogue-plats.ts`, plus the live supplements
//! for the pieces with no register-layer home: the `hipnotic-misc.ts`
//! `earthquakeAfterPhysics` / `hip:teleport_effect` pair and the
//! `rogue-hazards.ts` lightning-trail named handlers
//! (`rogue:ltrail_chain` / `rogue:ltrail_fire` / `rogue:ltrail_use`).

use std::sync::Arc;

use crate::q1_callbacks::Q1CallbackHandlers;
use crate::q1_entity::f;
use crate::q1_entity_services::{Q1EntityServices, Q1HostEvent};
use crate::q1_missionpack_hazards::{LIGHTNING_COLOR, LIGHTNING_COUNT_SCALE, LIGHTNING_SIDE};

/// Quake shove on one axis: `random * intensity * 2 - intensity`.
pub fn quake_shove(random: f64, intensity: f64) -> f64 {
    random * intensity * 2.0 - intensity
}

/// Quake rumble period (1s).
pub const QUICK_RUMBLE: f64 = 1.0;
/// Quake stop delay: flag 1 ? random * wait : wait.
pub fn quake_stop_delay(spawnflags: i32, random: f64, wait: f64) -> f64 {
    if spawnflags & 1 != 0 {
        random * wait
    } else {
        wait
    }
}
/// Saw start delay (0.1s).
pub const SAW_START_DELAY: f64 = 0.1;
/// Lightning trail chain delay vs retry (frags vs 0.05).
pub const TRAIL_RETRY: f64 = 0.05;

/// Exploder damage default (120), floored at 0.
pub fn exploder_damage(damage: f64) -> f64 {
    if damage == 0.0 {
        120.0
    } else {
        damage.max(0.0)
    }
}
/// Exploder speed default (1).
pub fn exploder_speed(speed: f64) -> f64 {
    if speed == 0.0 {
        1.0
    } else {
        speed
    }
}
/// Exploder volume default: multi 0.5, single 1.
pub fn exploder_volume(multi: bool) -> f64 {
    if multi {
        0.5
    } else {
        1.0
    }
}
/// Multi-exploder wait/duration defaults.
pub const MULTI_WAIT: f64 = 0.25;
pub const MULTI_DURATION: f64 = 1.0;
/// Rubble touch damage (10) and re-touch pause (0.1).
pub const HIP_RUBBLE_DAMAGE: f64 = 10.0;
pub const HIP_RUBBLE_PAUSE: f64 = 0.1;
/// Rubble fling speeds: xy 70 * (2r - 1), z 140 + 70r, spin <= 600.
pub const RUBBLE_FLING_XY: f64 = 70.0;
pub const RUBBLE_FLING_BASE_Z: f64 = 140.0;
pub const RUBBLE_SPIN: f64 = 600.0;
/// Rubble removal window: 13 + r * 10.
pub fn rubble_lifetime(random: f64) -> f64 {
    13.0 + random * 10.0
}
/// Rubble model variant pick: floor(1 + 3r) -> 1, 3, 2 models.
pub fn rubble_variant(random: f64) -> i32 {
    let which = (1.0 + 3.0 * random).floor() as i32;
    if which == 1 {
        1
    } else if which == 2 {
        3
    } else {
        2
    }
}
/// Earthquake damage default (0.8).
pub const EARTHQUAKE_DAMAGE: f64 = 0.8;

/// New platform speed default (150) and default sound set (2).
pub const PLAT_SPEED: f64 = 150.0;
pub const PLAT_SOUNDS: i32 = 2;
/// New platform call delays: same level 0.5, else 0.1.
pub fn plat_call_delay(same_level: bool) -> f64 {
    if same_level {
        0.5
    } else {
        0.1
    }
}
/// New platform last-move gate (2s).
pub const PLAT_LAST_MOVE: f64 = 2.0;
/// `explode` sound pick: short below 120, long at/above.
pub fn explosion_sound(damage: f64) -> &'static str {
    if damage < 120.0 {
        "misc/shortexp.wav"
    } else {
        "misc/longexpl.wav"
    }
}

/// Scheduled sound wait/delay defaults.
pub const SOUND_WAIT: f64 = 20.0;
pub const SOUND_DELAY: f64 = 2.0;
/// Earthquake ground jitter z.
pub const QUAKE_JITTER_Z: f64 = 150.0;

/// Particle field step.
pub const PARTICLE_STEP: f64 = 16.0;
/// Particle field count default.
pub const PARTICLE_COUNT: i32 = 2;
/// Particle field color default.
pub const PARTICLE_COLOR: i32 = 192;
/// Toggle wall displacement.
pub const TOGGLE_DISPLACEMENT: f64 = 8000.0;
/// Wallsprite offset along forward.
pub const WALLSPRITE_OFFSET: f64 = 0.2;

/// Wallsprite pitch mapping.
pub fn wallsprite_pitch(x: f64, y: f64, z: f64) -> f64 {
    if x == 0.0 && y == -1.0 && z == 0.0 {
        -90.0
    } else if x == 0.0 && y == -2.0 && z == 0.0 {
        90.0
    } else {
        x
    }
}

/// Rubble throw speed.
pub const RUBBLE_THROW_SPEED: f64 = 300.0;
/// Rubble lifetime.
pub const RUBBLE_THROW_LIFETIME: f64 = 30.0;
/// Rubble generator delay default.
pub const RUBBLE_GEN_DELAY: f64 = 5.0;
/// Explosion trigger health default.
pub const EXPLOSION_TRIGGER_HEALTH: i32 = 20;
/// Explosion trigger remove delay.
pub const EXPLOSION_TRIGGER_REMOVE: f64 = 0.1;

/// Earthquake defaults.
pub const QUAKE_DELAY: f64 = 20.0;
pub const QUAKE_WAIT: f64 = 60.0;
pub const QUAKE_WEAPON: f64 = 40.0;
/// Earthquake field intensity: (weapon || 40) * 0.5.
pub fn quake_field_intensity(weapon: f64) -> f64 {
    (if weapon == 0.0 { 40.0 } else { weapon }) * 0.5
}
/// Buzzsaw defaults.
pub const SAW_SPEED: f64 = 10.0;
pub const SAW_AMMO: i32 = 10;
/// Lightning trail defaults.
pub const LTRAIL_AMMO: i32 = 25;
pub const LTRAIL_WEAPON: f64 = 0.3;
pub const LTRAIL_FRAGS: f64 = 0.3;

/// New platform fallback height: bounds height - 8.
pub fn plat_height(height: f64, bounds_height: f64) -> (f64, bool) {
    let mut height = height.abs();
    let mut negative = height < 0.0;
    if height == 0.0 {
        negative = true;
        height = bounds_height - 8.0;
    }
    (height, negative)
}

// ---- Live layer (`hipnotic-misc.ts`) ----
// The rest of `registerHipnoticMisc` already lives in
// `crate::q1_missionpack_registers::register_mission_hipnotic_misc`;
// only the pieces with no Rust home are ported here.

fn emit(game: &Q1EntityServices, kind: &str, detail: &str, token: Option<u64>, at: [f64; 3]) {
    game.host.emit(&Q1HostEvent {
        kind: kind.to_string(),
        detail: detail.to_string(),
        token,
        at,
    });
}

fn num(game: &Q1EntityServices, token: u64, key: &str) -> f64 {
    game.entity(token).map(|e| e.number(key)).unwrap_or(0.0)
}

fn set_num(game: &mut Q1EntityServices, token: u64, key: &str, value: f64) {
    if let Some(actor) = game.entity_mut(token) {
        actor
            .fields
            .insert(key.to_string(), format!("{}", f(value)));
    }
}

fn vadd(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [f(a[0] + b[0]), f(a[1] + b[1]), f(a[2] + b[2])]
}

fn vscale(a: [f64; 3], s: f64) -> [f64; 3] {
    [f(a[0] * s), f(a[1] * s), f(a[2] * s)]
}

fn origin(game: &Q1EntityServices, token: u64) -> [f64; 3] {
    game.entity(token)
        .map(|e| e.origin)
        .unwrap_or([0.0, 0.0, 0.0])
}

fn classname(game: &Q1EntityServices, token: u64) -> String {
    game.entity(token)
        .map(|e| e.classname.clone())
        .unwrap_or_default()
}

fn target_name(game: &Q1EntityServices, token: u64) -> String {
    game.entity(token)
        .map(|e| e.target.clone())
        .unwrap_or_default()
}

fn spawnflags(game: &Q1EntityServices, token: u64) -> i32 {
    game.entity(token).map(|e| e.spawnflags as i32).unwrap_or(0)
}

fn later(game: &mut Q1EntityServices, token: u64, delay: f64, name: &str) {
    game.schedule(token, delay, name);
}

fn register_named(
    game: &mut Q1EntityServices,
    name: &str,
    handlers: Q1CallbackHandlers,
) -> Result<(), String> {
    if game.named.contains(name) {
        return Ok(());
    }
    game.named.register(name, handlers)
}

/// `earthquakeAfterPhysics` (`hipnotic-misc.ts`): while the world
/// `hip:earthquake` timer runs, grounded actors jitter upward
/// (`random * 150` z); the quake sound marks start/stop transitions
/// via `hip:quakeactive`. TS `resolveOwned`/`bodies` have no token
/// home, so the actor token is its own owner (body fields live on
/// the actor); sound channel/attenuation terms ride the host emit.
pub fn earthquake_after_physics(game: &mut Q1EntityServices, actor: u64) -> Result<(), String> {
    let Some(world) = game.world_token else {
        return Ok(());
    };
    if game.entity(actor).is_none() {
        return Ok(());
    }
    if num(game, world, "hip:earthquake") > game.time {
        if num(game, world, "hip:quakeactive") == 0.0 {
            emit(
                game,
                "sound",
                "misc/quake.wav",
                Some(actor),
                origin(game, actor),
            );
            set_num(game, world, "hip:quakeactive", 1.0);
        }
        let grounded = game
            .entity(actor)
            .map(|e| e.ground.is_some())
            .unwrap_or(false);
        if grounded {
            let jitter = game.host.random() * QUAKE_JITTER_Z;
            if let Some(e) = game.entity_mut(actor) {
                e.velocity = vadd(e.velocity, [0.0, 0.0, jitter]);
            }
        }
    } else if num(game, world, "hip:quakeactive") == 1.0 {
        emit(
            game,
            "sound",
            "misc/quakeend.wav",
            Some(actor),
            origin(game, actor),
        );
        set_num(game, world, "hip:quakeactive", 0.0);
    }
    Ok(())
}

/// `hip:teleport_effect` use + `effect_teleport` spawn (TS
/// `registerHipnoticMisc`): teleport effect + sound on use. This
/// pair has no home in `register_mission_hipnotic_misc`, so it is
/// registered here as a supplement.
pub fn register_hipnotic_teleport(game: &mut Q1EntityServices) -> Result<(), String> {
    register_named(game, "hip:teleport_effect", {
        let mut h = Q1CallbackHandlers::none();
        h.use_ = Some(Arc::new(|game, token, _other, _activator| {
            emit(game, "effect", "teleport", Some(token), origin(game, token));
            emit(
                game,
                "sound",
                "misc/r_tele1.wav",
                Some(token),
                origin(game, token),
            );
            Ok(())
        }));
        h
    })?;
    if !game.has_spawn("effect_teleport") {
        game.register_spawn(
            "effect_teleport",
            Arc::new(|game, token| {
                if let Some(actor) = game.entity_mut(token) {
                    actor.use_ = Some("hip:teleport_effect".to_string());
                }
                Ok(())
            }),
        )?;
    }
    Ok(())
}

// ---- Live layer (`rogue-hazards.ts` lightning trail) ----
// The `ltrail_start` / `ltrail_relay` / `ltrail_end` spawns already live
// in `crate::q1_missionpack_registers::register_mission_rogue_hazards`
// (they point `use_` at `rogue:ltrail_use`); only the named handlers
// with no Rust home are ported here.

/// `trailFire` (`rogue-hazards.ts:41-65`): one lightning-trail strike.
/// Non-`ltrail_end` trails emit the hit sound, resolve the target (world
/// fallback, error when worldspawn is missing), beam `lightning2` from
/// the trail origin to the target origin, then run three deduplicated
/// offset lanes (center plus/minus the side vector) tracing monsters,
/// bursting color-225 particles (`currentammo * 4`) and dealing
/// `currentammo` damage to each damageable actor hit. The tail re-arms
/// `rogue:ltrail_chain` once `items` (the `weapon` burst clock) has
/// expired, else `rogue:ltrail_fire` on the [`TRAIL_RETRY`] cadence.
/// The TS `bounds: POINT` trace clause and sound channel have no
/// token/sink home and are dropped, matching the sibling lightning lanes
/// in `q1_missionpack_hazards::lightning_damage`.
fn trail_fire(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    if classname(game, token) != "ltrail_end" {
        emit(
            game,
            "sound",
            "weapons/lhit.wav",
            Some(token),
            origin(game, token),
        );
        let target = {
            let name = target_name(game, token);
            if name.is_empty() {
                None
            } else {
                game.find(&name).into_iter().next()
            }
        }
        .or(game.world_token);
        let Some(target) = target else {
            return Err("Lightning trail requires worldspawn".to_string());
        };
        let start = origin(game, token);
        let end = origin(game, target);
        emit(game, "beam", "lightning2", Some(token), end);
        let dy = end[1] - start[1];
        let side = [f(-dy * LIGHTNING_SIDE), f(-dy * LIGHTNING_SIDE), 0.0];
        let ammo = num(game, token, "currentammo");
        let mut hit: Vec<u64> = Vec::new();
        for offset in [[0.0, 0.0, 0.0], side, vscale(side, -1.0)] {
            let trace = game.trace(vadd(start, offset), vadd(end, offset), Some(token), true);
            let Some(victim) = trace.actor else {
                continue;
            };
            if hit.contains(&victim) {
                continue;
            }
            hit.push(victim);
            if game.can_take_damage(victim) {
                emit(
                    game,
                    "particles",
                    &format!("{}:{}", LIGHTNING_COLOR, f(ammo * LIGHTNING_COUNT_SCALE)),
                    Some(token),
                    trace.end,
                );
                game.damage(victim, token, Some(token), ammo, "electric")?;
            }
        }
    }
    if num(game, token, "items") < game.time {
        later(game, token, num(game, token, "frags"), "rogue:ltrail_chain");
    } else {
        later(game, token, TRAIL_RETRY, "rogue:ltrail_fire");
    }
    Ok(())
}

/// `rogue:ltrail_chain` / `rogue:ltrail_fire` / `rogue:ltrail_use`
/// (`rogue-hazards.ts:177-203`): chain fires the targets and goes
/// quiescent (`SUB_Null` think); fire is [`trail_fire`]; use records
/// the activator, applies the spawn-flag toggle (flag 1 armed, flag 2
/// alternating), sends `ltrail_end` straight to the chain, arms the
/// `items` burst clock and strikes, and stamps `ltrailLastUsed` on
/// `ltrail_start`. Wire once from the rogue branch of
/// `MissionpackWorld::new` (like `register_hipnotic_teleport` on the
/// hipnotic branch) to resolve the `rogue:ltrail_use` pointer set by
/// `ltrail_spawn`.
pub fn register_rogue_ltrail(game: &mut Q1EntityServices) -> Result<(), String> {
    register_named(game, "rogue:ltrail_chain", {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(|game, token| {
            let activator = game.entity(token).and_then(|e| e.activator);
            game.use_targets(token, activator)?;
            if let Some(actor) = game.entity_mut(token) {
                actor.think = Some("SUB_Null".to_string());
            }
            Ok(())
        }));
        h
    })?;
    register_named(game, "rogue:ltrail_fire", {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(trail_fire));
        h
    })?;
    register_named(game, "rogue:ltrail_use", {
        let mut h = Q1CallbackHandlers::none();
        h.use_ = Some(Arc::new(|game, token, other, activator| {
            if let Some(actor) = game.entity_mut(token) {
                actor.activator = activator;
            }
            let sf = spawnflags(game, token);
            if (sf & 1) != 0 {
                let other_end = other
                    .and_then(|o| game.entity(o))
                    .map(|e| e.classname.as_str() == "ltrail_end")
                    .unwrap_or(false);
                if !other_end {
                    if (sf & 2) != 0 {
                        if let Some(actor) = game.entity_mut(token) {
                            actor.spawnflags = f((sf - 2) as f64);
                        }
                        return Ok(());
                    }
                    if let Some(actor) = game.entity_mut(token) {
                        actor.spawnflags = f((sf + 2) as f64);
                    }
                } else if (sf & 2) == 0 {
                    return Ok(());
                }
            }
            if classname(game, token) == "ltrail_end" {
                later(game, token, num(game, token, "frags"), "rogue:ltrail_chain");
                return Ok(());
            }
            let now = game.time;
            set_num(game, token, "items", now + num(game, token, "weapon"));
            trail_fire(game, token)?;
            if classname(game, token) == "ltrail_start" {
                set_num(game, token, "ltrailLastUsed", now);
            }
            Ok(())
        }));
        h
    })?;
    Ok(())
}
