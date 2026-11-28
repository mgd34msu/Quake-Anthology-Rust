// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 foundation live layer: `src/content/q1/foundation/movers.ts`,
//! `pickups.ts` and `weapons.ts` wired over `Q1EntityServices`.
//! Pure tables stay in the sibling kernels (`q1_doors`, `q1_movers`,
//! `q1_pickups*`, `q1_weapons*`, `q1_spawns*`); this module owns the
//! live spawn / think / touch / use registration using those kernels.
//! Host remainders (inventory, player words, world traces, sound and
//! combat writes) go through `Q1FoundationHost` and fail closed there.

use std::sync::Arc;

use crate::q1_callbacks::Q1CallbackHandlers;
use crate::q1_entity::f;
use crate::q1_entity_services::{Q1EntityServices, Q1HostEvent};
use crate::q1_registration::movedir_of;

fn vadd(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [f(a[0] + b[0]), f(a[1] + b[1]), f(a[2] + b[2])]
}

fn vsub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [f(a[0] - b[0]), f(a[1] - b[1]), f(a[2] - b[2])]
}

fn vscale(a: [f64; 3], s: f64) -> [f64; 3] {
    [f(a[0] * s), f(a[1] * s), f(a[2] * s)]
}

fn vlen(a: [f64; 3]) -> f64 {
    f((a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt())
}

fn vnormalize(a: [f64; 3]) -> [f64; 3] {
    let length = vlen(a);
    if length == 0.0 {
        [0.0, 0.0, 0.0]
    } else {
        vscale(a, f(1.0 / length))
    }
}

fn vdot(a: [f64; 3], b: [f64; 3]) -> f64 {
    f(a[0] * b[0] + a[1] * b[1] + a[2] * b[2])
}

fn emit(game: &Q1EntityServices, kind: &str, detail: &str, token: Option<u64>, at: [f64; 3]) {
    game.host.emit(&Q1HostEvent {
        kind: kind.to_string(),
        detail: detail.to_string(),
        token,
        at,
    });
}

fn sound(game: &Q1EntityServices, token: u64, path: &str) {
    let at = game
        .entity(token)
        .map(|e| e.origin)
        .unwrap_or([0.0, 0.0, 0.0]);
    emit(game, "sound", path, Some(token), at);
}

fn num(game: &Q1EntityServices, token: u64, key: &str) -> f64 {
    game.entity(token).map(|e| e.number(key)).unwrap_or(0.0)
}

fn place_delay_wait(entity_wait: f64) -> f64 {
    if entity_wait > 0.0 {
        entity_wait
    } else {
        0.2
    }
}

fn ltime_of(game: &Q1EntityServices, token: u64) -> f64 {
    num(game, token, "ltime")
}

// ---------------------------------------------------------------------------
// Movers (`src/content/q1/foundation/movers.ts`).
// ---------------------------------------------------------------------------

fn door_sound(sounds: i32, moving: bool) -> &'static str {
    crate::q1_doors::door_sound(sounds, moving)
}

fn door_down(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    sound(
        game,
        token,
        door_sound(
            game.entity(token).map(|e| e.sounds as i32).unwrap_or(0),
            true,
        ),
    );
    if let Some(actor) = game.entity_mut(token) {
        actor.state = "down".to_string();
        if actor.max_health > 0.0 {
            actor.damageable = true;
        }
    }
    let speed = game.entity(token).map(|e| e.speed).unwrap_or(0.0);
    let pos1 = game
        .entity(token)
        .map(|e| e.pos1)
        .unwrap_or([0.0, 0.0, 0.0]);
    game.calc_move(token, pos1, speed, "door_hit_bottom")
}

fn door_up(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    let state = game
        .entity(token)
        .map(|e| e.state.clone())
        .unwrap_or_default();
    if state == "up" {
        return Ok(());
    }
    if state == "top" {
        let (wait, spawnflags, ltime) = game
            .entity(token)
            .map(|e| (e.wait, e.spawnflags as i32, e.number("ltime")))
            .unwrap_or((0.0, 0, 0.0));
        if wait >= 0.0 && (spawnflags & 32) == 0 {
            game.schedule_at(token, f(ltime + wait), "door_go_down");
        }
        return Ok(());
    }
    sound(
        game,
        token,
        door_sound(
            game.entity(token).map(|e| e.sounds as i32).unwrap_or(0),
            true,
        ),
    );
    if let Some(actor) = game.entity_mut(token) {
        actor.state = "up".to_string();
    }
    let (speed, pos2) = game
        .entity(token)
        .map(|e| (e.speed, e.pos2))
        .unwrap_or((100.0, [0.0, 0.0, 0.0]));
    let activator = game.entity(token).and_then(|e| e.activator);
    game.calc_move(token, pos2, speed, "door_hit_top")?;
    game.use_targets(token, activator)
}

fn lock_key(spawnflags: i32) -> Option<&'static str> {
    if (spawnflags & 8) != 0 {
        Some("q1:key/gold")
    } else if (spawnflags & 16) != 0 {
        Some("q1:key/silver")
    } else {
        None
    }
}

fn key_message(game: &Q1EntityServices, token: u64, other: u64, key: &str) {
    let world_type = game
        .entity(token)
        .map(|e| e.number("worldtype") as i32)
        .unwrap_or(0);
    let suffix = if world_type == 2 {
        "keycard"
    } else if world_type == 1 {
        "runekey"
    } else {
        "key"
    };
    let color = if key == "q1:key/gold" {
        "gold"
    } else {
        "silver"
    };
    let origin = game
        .entity(token)
        .map(|e| e.origin)
        .unwrap_or([0.0, 0.0, 0.0]);
    emit(
        game,
        "message",
        &format!("$qc_need_{color}_{suffix}"),
        Some(other),
        origin,
    );
    let try_sound = if world_type == 2 {
        "doors/basetry.wav"
    } else if world_type == 1 {
        "doors/runetry.wav"
    } else {
        "doors/medtry.wav"
    };
    emit(game, "sound", try_sound, Some(token), origin);
}

fn door_use(game: &mut Q1EntityServices, token: u64, activator: Option<u64>) -> Result<(), String> {
    let master = game
        .entity(token)
        .and_then(|e| e.door_group.first().copied())
        .unwrap_or(token);
    if let Some(msg) = game.entity(master).map(|e| e.message.clone()) {
        let _ = msg;
    }
    let (spawnflags, state) = game
        .entity(master)
        .map(|e| (e.spawnflags as i32, e.state.clone()))
        .unwrap_or((0, String::new()));
    let down = (spawnflags & 32) != 0 && (state == "up" || state == "top");
    let group = game
        .entity(master)
        .map(|e| e.door_group.clone())
        .unwrap_or_default();
    let targets = if group.is_empty() {
        vec![master]
    } else {
        group
    };
    for door in targets {
        if let Some(actor) = game.entity_mut(door) {
            actor.message = String::new();
            actor.activator = activator;
        }
        if down {
            door_down(game, door)?;
        } else {
            door_up(game, door)?;
        }
    }
    Ok(())
}

fn door_touch(game: &mut Q1EntityServices, token: u64, other: u64) -> Result<(), String> {
    if !game.host.is_player(other) {
        return Ok(());
    }
    let master = game
        .entity(token)
        .and_then(|e| e.door_group.first().copied())
        .unwrap_or(token);
    let (attack_finished, message) = game
        .entity(master)
        .map(|e| (e.attack_finished, e.message.clone()))
        .unwrap_or((0.0, String::new()));
    if attack_finished > game.time {
        return Ok(());
    }
    let now = game.time;
    if let Some(actor) = game.entity_mut(master) {
        actor.attack_finished = f(now + 2.0);
    }
    if !message.is_empty() {
        emit(game, "message", &message, Some(other), [0.0, 0.0, 0.0]);
    }
    let spawnflags = game.entity(token).map(|e| e.spawnflags as i32).unwrap_or(0);
    let Some(key) = lock_key(spawnflags) else {
        return Ok(());
    };
    if crate::q1_spawns2::inv_count(game, other, key) <= 0 {
        key_message(game, token, other, key);
        return Ok(());
    }
    crate::q1_spawns2::inv_give(game, other, key, -1);
    let world_type = game
        .entity(token)
        .map(|e| e.number("worldtype") as i32)
        .unwrap_or(0);
    sound(game, token, crate::q1_doors::key_use_sound(world_type));
    // `door_touch` clears touch on this door and the next door in the link ring.
    let ring = game
        .entity(master)
        .map(|e| e.door_group.clone())
        .unwrap_or_default();
    let next_door = if ring.is_empty() {
        None
    } else {
        let index = ring.iter().position(|&d| d == token).unwrap_or(0);
        ring.get(crate::q1_doors::door_touch_next_index(index, ring.len()))
            .copied()
    };
    if let Some(actor) = game.entity_mut(token) {
        actor.touch = None;
    }
    if let Some(next_token) = next_door {
        if let Some(actor) = game.entity_mut(next_token) {
            actor.touch = None;
        }
    }
    door_use(game, master, Some(other))
}

fn button_sound_index(sounds: i32) -> usize {
    if (0..crate::q1_movers2::BUTTON_SOUNDS.len() as i32).contains(&sounds) {
        sounds as usize
    } else {
        0
    }
}

fn button_fire(
    game: &mut Q1EntityServices,
    token: u64,
    activator: Option<u64>,
) -> Result<(), String> {
    if let Some(actor) = game.entity_mut(token) {
        actor.activator = activator;
    }
    let state = game
        .entity(token)
        .map(|e| e.state.clone())
        .unwrap_or_default();
    if state == "up" || state == "top" {
        return Ok(());
    }
    if let Some(actor) = game.entity_mut(token) {
        actor.state = "up".to_string();
    }
    let index = button_sound_index(game.entity(token).map(|e| e.sounds as i32).unwrap_or(0));
    sound(
        game,
        token,
        crate::q1_movers2::button_sound(index).unwrap_or("buttons/airbut1.wav"),
    );
    let (speed, pos2) = game
        .entity(token)
        .map(|e| (e.speed, e.pos2))
        .unwrap_or((40.0, [0.0, 0.0, 0.0]));
    game.calc_move(token, pos2, speed, "button_wait")
}

fn button_touch(game: &mut Q1EntityServices, token: u64, other: u64) -> Result<(), String> {
    if !game.host.is_player(other) {
        return Ok(());
    }
    let spawnflags = game.entity(token).map(|e| e.spawnflags as i32).unwrap_or(0);
    if let Some(key) = lock_key(spawnflags) {
        if crate::q1_spawns2::inv_count(game, other, key) <= 0 {
            let attack_finished = game.entity(token).map(|e| e.attack_finished).unwrap_or(0.0);
            if attack_finished > game.time {
                return Ok(());
            }
            let now = game.time;
            if let Some(actor) = game.entity_mut(token) {
                actor.attack_finished = f(now + 2.0);
            }
            key_message(game, token, other, key);
            return Ok(());
        }
        // Consume key unless BUTTON_KEY_ALWAYS_REQUIRED (flag 32) is set.
        if (spawnflags & 32) == 0 {
            crate::q1_spawns2::inv_give(game, other, key, -1);
        }
        let world_type = game
            .entity(token)
            .map(|e| e.number("worldtype") as i32)
            .unwrap_or(0);
        sound(game, token, crate::q1_doors::key_use_sound(world_type));
    }
    button_fire(game, token, Some(other))
}

fn secret_shootable(game: &Q1EntityServices, token: u64) -> bool {
    let (targetname, spawnflags) = game
        .entity(token)
        .map(|e| (e.targetname.clone(), e.spawnflags as i32))
        .unwrap_or_default();
    targetname.is_empty() || (spawnflags & 16) != 0
}

fn secret_sound(sounds: i32, moving: bool) -> &'static str {
    match sounds {
        1 => {
            if moving {
                "doors/winch2.wav"
            } else {
                "doors/drclos4.wav"
            }
        }
        2 => {
            if moving {
                "doors/airdoor1.wav"
            } else {
                "doors/airdoor2.wav"
            }
        }
        _ => {
            if moving {
                "doors/basesec1.wav"
            } else {
                "doors/basesec2.wav"
            }
        }
    }
}

fn secret_fire(
    game: &mut Q1EntityServices,
    token: u64,
    activator: Option<u64>,
) -> Result<(), String> {
    // `host.combat.setHealth(actor, 10000)` before the open gate.
    game.set_health(token, crate::q1_doors::SECRET_HEALTH);
    let state = game
        .entity(token)
        .map(|e| e.state.clone())
        .unwrap_or_default();
    if state != "bottom" {
        return Ok(());
    }
    if let Some(actor) = game.entity_mut(token) {
        actor.message = String::new();
        actor.damageable = false;
        actor.state = "up".to_string();
    }
    game.use_targets(token, activator)?;
    // Geometry (mangle basis x size) is host-free: approximate the
    // TS `t_width`/`t_length` derivation from bounds + spawnflags.
    let (mangle, bounds_min, bounds_max, spawnflags, pos1) = game
        .entity(token)
        .map(|e| {
            (
                e.mangle,
                e.bounds_min,
                e.bounds_max,
                e.spawnflags as i32,
                e.pos1,
            )
        })
        .unwrap_or((
            [0.0, 0.0, 0.0],
            [0.0, 0.0, 0.0],
            [0.0, 0.0, 0.0],
            0,
            [0.0, 0.0, 0.0],
        ));
    let basis = basis_from_angles(mangle);
    let size = vsub(bounds_max, bounds_min);
    let width = num(game, token, "t_width");
    let length = num(game, token, "t_length");
    let (dest1, dest2) = crate::q1_doors::secret_dest(
        pos1,
        basis.right,
        basis.up,
        basis.forward,
        spawnflags,
        width,
        length,
        size,
    );
    if let Some(actor) = game.entity_mut(token) {
        actor.dest1 = dest1;
        actor.dest2 = dest2;
    }
    let sounds = game.entity(token).map(|e| e.sounds as i32).unwrap_or(0);
    if sounds == 1 {
        sound(game, token, "doors/latch2.wav");
    } else {
        sound(game, token, secret_sound(sounds, false));
    }
    sound(game, token, secret_sound(sounds, true));
    let speed = game.entity(token).map(|e| e.speed).unwrap_or(50.0);
    game.calc_move(token, dest1, speed, "fd_secret_move1")
}

fn plat_sound(sounds: i32, moving: bool) -> &'static str {
    if sounds == 1 {
        if moving {
            "plats/plat1.wav"
        } else {
            "plats/plat2.wav"
        }
    } else if moving {
        "plats/medplat1.wav"
    } else {
        "plats/medplat2.wav"
    }
}

fn plat_down(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    if let Some(actor) = game.entity_mut(token) {
        actor.state = "down".to_string();
    }
    sound(
        game,
        token,
        plat_sound(
            game.entity(token).map(|e| e.sounds as i32).unwrap_or(0),
            true,
        ),
    );
    let (speed, pos2) = game
        .entity(token)
        .map(|e| (e.speed, e.pos2))
        .unwrap_or((150.0, [0.0, 0.0, 0.0]));
    game.calc_move(token, pos2, speed, "plat_hit_bottom")
}

fn plat_up(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    if let Some(actor) = game.entity_mut(token) {
        actor.state = "up".to_string();
    }
    sound(
        game,
        token,
        plat_sound(
            game.entity(token).map(|e| e.sounds as i32).unwrap_or(0),
            true,
        ),
    );
    let (speed, pos1) = game
        .entity(token)
        .map(|e| (e.speed, e.pos1))
        .unwrap_or((150.0, [0.0, 0.0, 0.0]));
    game.calc_move(token, pos1, speed, "plat_hit_top")
}

/// `linkDoors` (`movers.ts`): overlap-chain `func_door` groups and
/// spawn the `<3-box` door trigger for plain doors.
pub fn link_doors(game: &mut Q1EntityServices) -> Result<(), String> {
    let doors: Vec<u64> = game
        .entities
        .iter()
        .filter(|e| e.classname == "func_door")
        .map(|e| e.token)
        .collect();
    for &master in &doors {
        if !game
            .entity(master)
            .map(|e| e.door_group.is_empty())
            .unwrap_or(false)
        {
            continue;
        }
        let mut group = vec![master];
        let mut min = game
            .entity(master)
            .map(|e| e.bounds_min)
            .unwrap_or([0.0, 0.0, 0.0]);
        let mut max = game
            .entity(master)
            .map(|e| e.bounds_max)
            .unwrap_or([0.0, 0.0, 0.0]);
        let spawnflags = game
            .entity(master)
            .map(|e| e.spawnflags as i32)
            .unwrap_or(0);
        if (spawnflags & 4) == 0 {
            let mut current = master;
            let start = doors.iter().position(|&t| t == master).unwrap_or(0);
            for &candidate in doors.iter().skip(start + 1) {
                let (cmin, cmax, cgroup) = game
                    .entity(candidate)
                    .map(|e| (e.bounds_min, e.bounds_max, !e.door_group.is_empty()))
                    .unwrap_or(([0.0; 3], [0.0; 3], false));
                let (omin, omax) = game
                    .entity(current)
                    .map(|e| (e.bounds_min, e.bounds_max))
                    .unwrap_or(([0.0; 3], [0.0; 3]));
                let overlaps = omin[0] <= cmax[0]
                    && omax[0] >= cmin[0]
                    && omin[1] <= cmax[1]
                    && omax[1] >= cmin[1]
                    && omin[2] <= cmax[2]
                    && omax[2] >= cmin[2];
                if !overlaps {
                    continue;
                }
                if cgroup {
                    return Err("cross connected doors".to_string());
                }
                group.push(candidate);
                current = candidate;
                min[0] = f(min[0].min(cmin[0]));
                min[1] = f(min[1].min(cmin[1]));
                min[2] = f(min[2].min(cmin[2]));
                max[0] = f(max[0].max(cmax[0]));
                max[1] = f(max[1].max(cmax[1]));
                max[2] = f(max[2].max(cmax[2]));
                let (ctn, cmsg, chealth) = game
                    .entity(candidate)
                    .map(|e| (e.targetname.clone(), e.message.clone(), e.max_health))
                    .unwrap_or_default();
                if !ctn.is_empty() {
                    if let Some(actor) = game.entity_mut(master) {
                        actor.targetname = ctn;
                    }
                }
                if !cmsg.is_empty() {
                    if let Some(actor) = game.entity_mut(master) {
                        actor.message = cmsg;
                    }
                }
                if chealth != 0.0 {
                    if let Some(actor) = game.entity_mut(master) {
                        actor.max_health = chealth;
                    }
                    game.set_health(master, chealth);
                }
            }
        }
        for door in &group {
            if let Some(actor) = game.entity_mut(*door) {
                actor.door_group = group.clone();
            }
        }
        let (sf, max_health, targetname) = game
            .entity(master)
            .map(|e| (e.spawnflags as i32, e.max_health, e.targetname.clone()))
            .unwrap_or((0, 0.0, String::new()));
        if (sf & 28) != 0 || max_health > 0.0 || !targetname.is_empty() {
            continue;
        }
        let trigger = game.create("door_trigger", None, None);
        if let Some(actor) = game.entity_mut(trigger) {
            actor.solid = "trigger".to_string();
            actor.owner = Some(master);
            actor.touch = Some("door_trigger_touch".to_string());
        }
        game.set_bounds(
            trigger,
            vsub(
                min,
                [
                    crate::q1_movers::TRIGGER_EXPAND_XY,
                    crate::q1_movers::TRIGGER_EXPAND_XY,
                    crate::q1_movers::TRIGGER_EXPAND_Z,
                ],
            ),
            vadd(
                max,
                [
                    crate::q1_movers::TRIGGER_EXPAND_XY,
                    crate::q1_movers::TRIGGER_EXPAND_XY,
                    crate::q1_movers::TRIGGER_EXPAND_Z,
                ],
            ),
        );
    }
    Ok(())
}

/// Is `classname` a foundation mover the live layer owns?
pub fn is_mover_classname(classname: &str) -> bool {
    matches!(
        classname,
        "func_door" | "func_button" | "func_door_secret" | "func_plat"
    )
}

/// Live `spawnDoor` / `spawnButton` / `spawnSecretDoor` / `spawnPlat`
/// (`movers.ts`) over the `q1_doors`/`q1_movers` kernels.
pub fn spawn_mover(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    let classname = game.classname(token);
    let origin = game
        .entity(token)
        .map(|e| e.origin)
        .unwrap_or([0.0, 0.0, 0.0]);
    let (bmin, bmax) = game
        .entity(token)
        .map(|e| (e.bounds_min, e.bounds_max))
        .unwrap_or(([0.0; 3], [0.0; 3]));
    let size = vsub(bmax, bmin);
    match classname.as_str() {
        "func_door" => {
            let (spawnflags, speed, wait, damage, sounds) = game
                .entity(token)
                .map(|e| {
                    (
                        e.spawnflags as i32,
                        e.speed,
                        e.wait,
                        e.damage,
                        e.sounds as i32,
                    )
                })
                .unwrap_or((0, 0.0, 0.0, 0.0, 0));
            let (speed, wait, damage) =
                crate::q1_doors::door_defaults(spawnflags, speed, wait, damage);
            // Spawn precaches (`movers.ts` spawnDoor): key sounds by the
            // resolved world type, then the door sound pair for the
            // `sounds` index. The TS `usesId1Precaches` gate has no field
            // on `Q1EntityServices`, so declarations are unconditional
            // (the registry phase still gates them, as in the sibling
            // spawn handlers).
            let world_type =
                crate::q1_doors::entity_world_type(true, num(game, token, "worldtype"), 0.0);
            if let Some((try_sound, use_sound)) = crate::q1_doors::key_sounds(world_type as i32) {
                game.precaches.sound(try_sound);
                game.precaches.sound(use_sound);
            }
            if let Some(pair) = crate::q1_doors::DOOR_SOUND_PAIRS.get(sounds as usize) {
                game.precaches.sound(pair.0);
                game.precaches.sound(pair.1);
            }
            let angles = game
                .entity(token)
                .map(|e| e.angles)
                .unwrap_or([0.0, 0.0, 0.0]);
            // Authored `movedir` travel (MG source door keys): an authored
            // vector is the whole travel instead of an angles-derived one.
            // `Q1EntityServices` carries no source-door-keys flag, so the
            // authored path is honored like the unconditional authored
            // worldtype above.
            let authored = game.entity(token).and_then(|e| {
                crate::q1_doors::authored_move_direction(
                    true,
                    e.fields.contains_key("movedir"),
                    e.vector("movedir"),
                )
            });
            let movedir = authored.unwrap_or_else(|| movedir_of(angles));
            let lip = num(game, token, "lip");
            let lip = if lip != 0.0 { lip } else { 8.0 };
            let distance =
                crate::q1_doors::door_distance(movedir, size, lip, game.edition_rerelease);
            let reversed = (spawnflags & 1) != 0;
            let mut pos1 = origin;
            let mut pos2 = crate::q1_doors::door_target(pos1, movedir, distance, authored);
            if reversed {
                std::mem::swap(&mut pos1, &mut pos2);
            }
            if let Some(actor) = game.entity_mut(token) {
                actor.movedir = movedir;
                actor.angles = [0.0, 0.0, 0.0];
                actor.solid = crate::q1_doors::door_solid(true, spawnflags).to_string();
                actor.movement = "push".to_string();
                actor.speed = speed;
                actor.wait = wait;
                actor.damage = damage;
                actor.pos1 = pos1;
                actor.pos2 = pos2;
                actor.use_ = Some("door_use".to_string());
                actor.touch = Some("door_touch".to_string());
                actor.blocked = Some("door_blocked".to_string());
                if actor.max_health > 0.0 {
                    actor.damageable = true;
                    actor.die = Some("door_killed".to_string());
                }
            }
            if reversed {
                game.set_origin(token, pos1);
            }
        }
        "func_button" => {
            // Button sound precache (`movers.ts` spawnButton).
            let sounds = game.entity(token).map(|e| e.sounds as i32).unwrap_or(0);
            if sounds >= 0 {
                if let Some(path) = crate::q1_movers2::button_sound(sounds as usize) {
                    game.precaches.sound(path);
                }
            }
            let angles = game
                .entity(token)
                .map(|e| e.angles)
                .unwrap_or([0.0, 0.0, 0.0]);
            // Authored `movedir` travel, as on doors.
            let authored = game.entity(token).and_then(|e| {
                crate::q1_doors::authored_move_direction(
                    true,
                    e.fields.contains_key("movedir"),
                    e.vector("movedir"),
                )
            });
            let movedir = authored.unwrap_or_else(|| movedir_of(angles));
            let lip = {
                let lip = num(game, token, "lip");
                if lip != 0.0 {
                    lip
                } else {
                    crate::q1_movers2::BUTTON_LIP
                }
            };
            let distance =
                crate::q1_doors::door_distance(movedir, size, lip, game.edition_rerelease);
            if let Some(actor) = game.entity_mut(token) {
                actor.solid = "bsp".to_string();
                actor.movement = "push".to_string();
                if actor.speed == 0.0 {
                    actor.speed = crate::q1_movers2::BUTTON_SPEED as f64;
                }
                if actor.wait == 0.0 {
                    actor.wait = crate::q1_movers2::BUTTON_WAIT;
                }
                actor.movedir = movedir;
                actor.angles = [0.0, 0.0, 0.0];
                actor.pos1 = origin;
                actor.pos2 = crate::q1_doors::door_target(origin, movedir, distance, authored);
                actor.use_ = Some("button_use".to_string());
                if actor.max_health > 0.0 {
                    actor.damageable = true;
                    actor.die = Some("button_killed".to_string());
                } else {
                    actor.touch = Some("button_touch".to_string());
                }
            }
        }
        "func_door_secret" => {
            // Secret sound precaches (`movers.ts` spawnSecretDoor),
            // off the raw `sounds` index.
            let sounds = game.entity(token).map(|e| e.sounds as i32).unwrap_or(0);
            for path in crate::q1_movers2::secret_sounds(sounds)
                .into_iter()
                .flatten()
            {
                game.precaches.sound(path);
            }
            let angles = game
                .entity(token)
                .map(|e| e.angles)
                .unwrap_or([0.0, 0.0, 0.0]);
            if let Some(actor) = game.entity_mut(token) {
                actor.mangle = angles;
                actor.angles = [0.0, 0.0, 0.0];
                actor.solid = "bsp".to_string();
                actor.movement = "push".to_string();
                actor.speed = 50.0;
                if actor.wait == 0.0 {
                    actor.wait = 5.0;
                }
                if actor.damage == 0.0 {
                    actor.damage = 2.0;
                }
                actor.pos1 = origin;
                if actor.sounds == 0.0 {
                    actor.sounds = 3.0;
                }
                actor.use_ = Some("fd_secret_use".to_string());
                actor.pain = Some("fd_secret_use".to_string());
                actor.die = Some("fd_secret_use".to_string());
                actor.blocked = Some("fd_secret_blocked".to_string());
                actor.touch = Some("fd_secret_touch".to_string());
            }
            let shootable = secret_shootable(game, token);
            if let Some(actor) = game.entity_mut(token) {
                actor.damageable = shootable;
            }
            // `host.combat.setHealth(actor, 10000)`.
            game.set_health(token, crate::q1_doors::SECRET_HEALTH);
        }
        "func_plat" => {
            // Platform sound precaches (`movers.ts` spawnPlat).
            let sounds = game.entity(token).map(|e| e.sounds as i32).unwrap_or(0);
            match sounds {
                1 => {
                    game.precaches.sound("plats/plat1.wav");
                    game.precaches.sound("plats/plat2.wav");
                }
                0 | 2 => {
                    game.precaches.sound("plats/medplat1.wav");
                    game.precaches.sound("plats/medplat2.wav");
                }
                _ => {}
            }
            let height = num(game, token, "height");
            let drop = if height != 0.0 {
                height
            } else {
                f(size[2] - 8.0)
            };
            let activated = game
                .entity(token)
                .map(|e| e.targetname.is_empty())
                .unwrap_or(true);
            if let Some(actor) = game.entity_mut(token) {
                actor.solid = "bsp".to_string();
                actor.movement = "push".to_string();
                if actor.speed == 0.0 {
                    actor.speed = 150.0;
                }
                actor.pos1 = origin;
                actor.pos2 = vsub(origin, [0.0, 0.0, drop]);
                actor.angles = [0.0, 0.0, 0.0];
                actor.blocked = Some("plat_crush".to_string());
                actor.use_ = Some("plat_use".to_string());
                actor.activated = activated;
                actor.state = if activated {
                    "bottom".to_string()
                } else {
                    "up".to_string()
                };
            }
            if activated {
                let pos2 = game
                    .entity(token)
                    .map(|e| e.pos2)
                    .unwrap_or([0.0, 0.0, 0.0]);
                game.set_origin(token, pos2);
            }
            let trigger = game.create("plat_trigger", None, None);
            if let Some(actor) = game.entity_mut(trigger) {
                actor.solid = "trigger".to_string();
                actor.owner = Some(token);
                actor.touch = Some("plat_center_touch".to_string());
            }
            let mut tmin = vadd(bmin, [25.0, 25.0, 0.0]);
            let mut tmax = vadd(bmax, [-25.0, -25.0, 8.0]);
            let span = f(origin[2] - game.entity(token).map(|e| e.pos2[2]).unwrap_or(0.0) + 8.0);
            tmin[2] = f(tmax[2] - span);
            let spawnflags = game.entity(token).map(|e| e.spawnflags as i32).unwrap_or(0);
            if (spawnflags & 1) != 0 {
                tmax[2] = f(tmin[2] + 8.0);
            }
            if size[0] <= 50.0 {
                tmin[0] = f((bmin[0] + bmax[0]) / 2.0);
                tmax[0] = f(tmin[0] + 1.0);
            }
            if size[1] <= 50.0 {
                tmin[1] = f((bmin[1] + bmax[1]) / 2.0);
                tmax[1] = f(tmin[1] + 1.0);
            }
            game.set_bounds(trigger, tmin, tmax);
        }
        _ => {}
    }
    Ok(())
}

/// `registerMoverCallbacks` (`movers.ts`). `SUB_CalcMoveDone` is
/// owned by the foundation, so it is not re-registered here (duplicate
/// registration fails closed in `Q1CallbackRegistry`).
pub fn register_mover_callbacks(game: &mut Q1EntityServices) -> Result<(), String> {
    let mut h = Q1CallbackHandlers::none();
    h.action = Some(Arc::new(door_down));
    game.named.register("door_go_down", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.action = Some(Arc::new(|game, token| {
        if let Some(actor) = game.entity_mut(token) {
            actor.state = "bottom".to_string();
        }
        let s = game.entity(token).map(|e| e.sounds as i32).unwrap_or(0);
        sound(game, token, door_sound(s, false));
        Ok(())
    }));
    game.named.register("door_hit_bottom", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.action = Some(Arc::new(|game, token| {
        if let Some(actor) = game.entity_mut(token) {
            actor.state = "top".to_string();
        }
        let s = game.entity(token).map(|e| e.sounds as i32).unwrap_or(0);
        sound(game, token, door_sound(s, false));
        let (wait, spawnflags, ltime) = game
            .entity(token)
            .map(|e| (e.wait, e.spawnflags as i32, e.number("ltime")))
            .unwrap_or((0.0, 0, 0.0));
        if wait >= 0.0 && (spawnflags & 32) == 0 {
            game.schedule_at(token, f(ltime + wait), "door_go_down");
        }
        Ok(())
    }));
    game.named.register("door_hit_top", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.use_ = Some(Arc::new(|game, token, _other, activator| {
        door_use(game, token, activator)
    }));
    game.named.register("door_use", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.blocked = Some(Arc::new(|game, token, other| {
        let (wait, state, spawnflags, damage) = game
            .entity(token)
            .map(|e| (e.wait, e.state.clone(), e.spawnflags as i32, e.damage))
            .unwrap_or((0.0, String::new(), 0, 2.0));
        // MG3 `doors.qc:58-66`: `DOOR_CRUSHER_HACK` (128) skips crush damage
        // and reversal for players, counting distinct blocking doors on `other.cnt`.
        if (spawnflags & crate::q1_doors::DOOR_CRUSHER_HACK) != 0 && game.host.is_player(other) {
            let prev_blocker = game
                .world_token
                .and_then(|w| game.entity(w))
                .map(|e| e.text("door_block_entity"))
                .unwrap_or_default();
            let self_id = token.to_string();
            if prev_blocker != self_id {
                let next_cnt = game.entity(other).map(|e| e.number("cnt")).unwrap_or(0.0) + 1.0;
                if let Some(player) = game.entity_mut(other) {
                    player
                        .fields
                        .insert("cnt".to_string(), format!("{}", f(next_cnt)));
                }
                if let Some(world) = game.world_token {
                    if let Some(w) = game.entity_mut(world) {
                        w.fields.insert("door_block_entity".to_string(), self_id);
                    }
                }
            }
            return Ok(());
        }
        game.damage(other, token, Some(token), damage, "crush")?;
        // Source crusher (flag 64 with source door keys): keep crushing
        // instead of reversing.
        if crate::q1_doors::door_blocked_action(true, spawnflags, wait, &state)
            == crate::q1_doors::DoorBlockedAction::StayCrushing
        {
            return Ok(());
        }
        if wait >= 0.0 {
            if state == "down" {
                door_up(game, token)?;
            } else {
                door_down(game, token)?;
            }
        }
        Ok(())
    }));
    game.named.register("door_blocked", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.die = Some(Arc::new(|game, token, attacker| {
        if let Some(actor) = game.entity_mut(token) {
            actor.damageable = false;
        }
        door_use(game, token, attacker)
    }));
    game.named.register("door_killed", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.touch = Some(Arc::new(|game, token, other, _n| {
        door_touch(game, token, other)
    }));
    game.named.register("door_touch", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.touch = Some(Arc::new(|game, token, other, _n| {
        if game.host.health_of(other) <= 0.0 {
            return Ok(());
        }
        let (attack_finished, owner) = game
            .entity(token)
            .map(|e| (e.attack_finished, e.owner))
            .unwrap_or((0.0, None));
        if attack_finished > game.time {
            return Ok(());
        }
        let now = game.time;
        if let Some(actor) = game.entity_mut(token) {
            actor.attack_finished = f(now + 1.0);
        }
        if let Some(master) = owner {
            door_use(game, master, Some(other))
        } else {
            Ok(())
        }
    }));
    game.named.register("door_trigger_touch", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.use_ = Some(Arc::new(|game, token, _o, activator| {
        button_fire(game, token, activator)
    }));
    game.named.register("button_use", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.touch = Some(Arc::new(|game, token, other, _n| {
        button_touch(game, token, other)
    }));
    game.named.register("button_touch", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.die = Some(Arc::new(|game, token, attacker| {
        if let Some(actor) = game.entity_mut(token) {
            actor.damageable = false;
        }
        button_fire(game, token, attacker)
    }));
    game.named.register("button_killed", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.action = Some(Arc::new(|game, token| {
        let time = game.time;
        if let Some(actor) = game.entity_mut(token) {
            actor.state = "top".to_string();
        }
        let (wait, ltime) = game
            .entity(token)
            .map(|e| (e.wait, e.number("ltime")))
            .unwrap_or((0.0, 0.0));
        if wait >= 0.0 {
            game.schedule_at(token, f(ltime + wait), "button_return");
        }
        let activator = game.entity(token).and_then(|e| e.activator);
        game.use_targets(token, activator)?;
        if let Some(actor) = game.entity_mut(token) {
            actor.frame = 1;
        }
        let _ = time;
        Ok(())
    }));
    game.named.register("button_wait", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.action = Some(Arc::new(|game, token| {
        if let Some(actor) = game.entity_mut(token) {
            actor.state = "down".to_string();
            actor.frame = 0;
            if actor.max_health > 0.0 {
                actor.damageable = true;
            }
        }
        let (speed, pos1) = game
            .entity(token)
            .map(|e| (e.speed, e.pos1))
            .unwrap_or((40.0, [0.0, 0.0, 0.0]));
        game.calc_move(token, pos1, speed, "button_done")
    }));
    game.named.register("button_return", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.action = Some(Arc::new(|game, token| {
        if let Some(actor) = game.entity_mut(token) {
            actor.state = "bottom".to_string();
        }
        Ok(())
    }));
    game.named.register("button_done", h)?;
    let mut h = Q1CallbackHandlers::none();
    let fire = Arc::new(
        |game: &mut Q1EntityServices, token: u64, activator: Option<u64>| {
            secret_fire(game, token, activator)
        },
    );
    let fire2 = fire.clone();
    h.use_ = Some(Arc::new(move |game, token, _o, activator| {
        fire(game, token, activator)
    }));
    h.pain = Some(Arc::new(move |game, token, attacker, _d| {
        fire2(game, token, attacker)
    }));
    h.die = Some(Arc::new(|game, token, attacker| {
        secret_fire(game, token, attacker)
    }));
    game.named.register("fd_secret_use", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.action = Some(Arc::new(|game, token| {
        let s = game.entity(token).map(|e| e.sounds as i32).unwrap_or(0);
        sound(game, token, secret_sound(s, false));
        let ltime = ltime_of(game, token);
        game.schedule_at(token, f(ltime + 1.0), "fd_secret_move2");
        Ok(())
    }));
    game.named.register("fd_secret_move1", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.action = Some(Arc::new(|game, token| {
        let s = game.entity(token).map(|e| e.sounds as i32).unwrap_or(0);
        sound(game, token, secret_sound(s, true));
        let (speed, dest2) = game
            .entity(token)
            .map(|e| (e.speed, e.dest2))
            .unwrap_or((50.0, [0.0, 0.0, 0.0]));
        game.calc_move(token, dest2, speed, "fd_secret_move3")
    }));
    game.named.register("fd_secret_move2", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.action = Some(Arc::new(|game, token| {
        let s = game.entity(token).map(|e| e.sounds as i32).unwrap_or(0);
        sound(game, token, secret_sound(s, false));
        if let Some(actor) = game.entity_mut(token) {
            actor.state = "top".to_string();
        }
        let spawnflags = game.entity(token).map(|e| e.spawnflags as i32).unwrap_or(0);
        if (spawnflags & 1) == 0 {
            let (wait, ltime) = game
                .entity(token)
                .map(|e| (e.wait, e.number("ltime")))
                .unwrap_or((0.0, 0.0));
            game.schedule_at(token, f(ltime + wait), "fd_secret_move4");
        }
        Ok(())
    }));
    game.named.register("fd_secret_move3", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.action = Some(Arc::new(|game, token| {
        let s = game.entity(token).map(|e| e.sounds as i32).unwrap_or(0);
        sound(game, token, secret_sound(s, true));
        if let Some(actor) = game.entity_mut(token) {
            actor.state = "down".to_string();
        }
        let (speed, dest1) = game
            .entity(token)
            .map(|e| (e.speed, e.dest1))
            .unwrap_or((50.0, [0.0, 0.0, 0.0]));
        game.calc_move(token, dest1, speed, "fd_secret_move5")
    }));
    game.named.register("fd_secret_move4", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.action = Some(Arc::new(|game, token| {
        let s = game.entity(token).map(|e| e.sounds as i32).unwrap_or(0);
        sound(game, token, secret_sound(s, false));
        let ltime = ltime_of(game, token);
        game.schedule_at(token, f(ltime + 1.0), "fd_secret_move6");
        Ok(())
    }));
    game.named.register("fd_secret_move5", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.action = Some(Arc::new(|game, token| {
        let s = game.entity(token).map(|e| e.sounds as i32).unwrap_or(0);
        sound(game, token, secret_sound(s, true));
        let (speed, pos1) = game
            .entity(token)
            .map(|e| (e.speed, e.pos1))
            .unwrap_or((50.0, [0.0, 0.0, 0.0]));
        game.calc_move(token, pos1, speed, "fd_secret_done")
    }));
    game.named.register("fd_secret_move6", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.action = Some(Arc::new(|game, token| {
        let shootable = secret_shootable(game, token);
        if let Some(actor) = game.entity_mut(token) {
            actor.state = "bottom".to_string();
            actor.damageable = shootable;
        }
        let s = game.entity(token).map(|e| e.sounds as i32).unwrap_or(0);
        sound(game, token, secret_sound(s, false));
        Ok(())
    }));
    game.named.register("fd_secret_done", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.blocked = Some(Arc::new(|game, token, other| {
        let attack_finished = game.entity(token).map(|e| e.attack_finished).unwrap_or(0.0);
        if attack_finished > game.time {
            return Ok(());
        }
        let now = game.time;
        if let Some(actor) = game.entity_mut(token) {
            actor.attack_finished = f(now + 0.5);
        }
        let damage = game.entity(token).map(|e| e.damage).unwrap_or(2.0);
        game.damage(other, token, Some(token), damage, "crush")
    }));
    game.named.register("fd_secret_blocked", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.touch = Some(Arc::new(|game, token, other, _n| {
        if !game.host.is_player(other) {
            return Ok(());
        }
        let attack_finished = game.entity(token).map(|e| e.attack_finished).unwrap_or(0.0);
        if attack_finished > game.time {
            return Ok(());
        }
        let now = game.time;
        if let Some(actor) = game.entity_mut(token) {
            actor.attack_finished = f(now + 2.0);
        }
        let message = game
            .entity(token)
            .map(|e| e.message.clone())
            .unwrap_or_default();
        emit(game, "message", &message, Some(other), [0.0, 0.0, 0.0]);
        Ok(())
    }));
    game.named.register("fd_secret_touch", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.action = Some(Arc::new(plat_down));
    game.named.register("plat_go_down", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.action = Some(Arc::new(|game, token| {
        if let Some(actor) = game.entity_mut(token) {
            actor.state = "bottom".to_string();
        }
        sound(
            game,
            token,
            plat_sound(
                game.entity(token).map(|e| e.sounds as i32).unwrap_or(0),
                false,
            ),
        );
        Ok(())
    }));
    game.named.register("plat_hit_bottom", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.action = Some(Arc::new(|game, token| {
        if let Some(actor) = game.entity_mut(token) {
            actor.state = "top".to_string();
        }
        sound(
            game,
            token,
            plat_sound(
                game.entity(token).map(|e| e.sounds as i32).unwrap_or(0),
                false,
            ),
        );
        let ltime = ltime_of(game, token);
        game.schedule_at(token, f(ltime + 3.0), "plat_go_down");
        Ok(())
    }));
    game.named.register("plat_hit_top", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.blocked = Some(Arc::new(|game, token, other| {
        game.damage(other, token, Some(token), 1.0, "crush")?;
        let state = game
            .entity(token)
            .map(|e| e.state.clone())
            .unwrap_or_default();
        if state == "up" {
            plat_down(game, token)
        } else {
            plat_up(game, token)
        }
    }));
    game.named.register("plat_crush", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.use_ = Some(Arc::new(|game, token, _o, _a| {
        let activated = game.entity(token).map(|e| e.activated).unwrap_or(false);
        if activated {
            return Ok(());
        }
        if let Some(actor) = game.entity_mut(token) {
            actor.activated = true;
        }
        plat_down(game, token)
    }));
    game.named.register("plat_use", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.touch = Some(Arc::new(|game, token, other, _n| {
        if !game.host.is_player(other) || game.host.health_of(other) <= 0.0 {
            return Ok(());
        }
        let Some(owner) = game.entity(token).and_then(|e| e.owner) else {
            return Ok(());
        };
        let state = game
            .entity(owner)
            .map(|e| e.state.clone())
            .unwrap_or_default();
        if state == "bottom" {
            return plat_up(game, owner);
        }
        if state == "top" {
            let ltime = ltime_of(game, owner);
            game.schedule_at(owner, f(ltime + 1.0), "plat_go_down");
        }
        Ok(())
    }));
    game.named.register("plat_center_touch", h)?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Pickups (`src/content/q1/foundation/pickups.ts`).
// ---------------------------------------------------------------------------

/// `pickupDefinition` model/sound/bounds/skin/respawn for a classname.
/// `None` means no foundation pickup (the TS foreign-pickup hook).
pub fn pickup_definition(classname: &str, spawnflags: i32) -> Option<PickupDef> {
    let big = (spawnflags & 1) != 0;
    match classname {
        "item_health" => {
            let mega = !big && (spawnflags & 2) != 0;
            Some(PickupDef {
                model: crate::q1_pickups2::health_model(big, mega),
                sound: if big {
                    "items/r_item1.wav"
                } else if mega {
                    "items/r_item2.wav"
                } else {
                    "items/health1.wav"
                }
                .to_string(),
                bounds: "box",
                skin: 0,
                respawn: if mega { 120 } else { 20 },
            })
        }
        "item_armor1" => Some(PickupDef {
            model: "progs/armor.mdl".into(),
            sound: "items/armor1.wav".into(),
            bounds: "weapon",
            skin: 0,
            respawn: 20,
        }),
        "item_armor2" => Some(PickupDef {
            model: "progs/armor.mdl".into(),
            sound: "items/armor1.wav".into(),
            bounds: "weapon",
            skin: 1,
            respawn: 20,
        }),
        "item_armorInv" => Some(PickupDef {
            model: "progs/armor.mdl".into(),
            sound: "items/armor1.wav".into(),
            bounds: "weapon",
            skin: 2,
            respawn: 20,
        }),
        "weapon_supershotgun"
        | "weapon_nailgun"
        | "weapon_supernailgun"
        | "weapon_grenadelauncher"
        | "weapon_rocketlauncher"
        | "weapon_lightning" => {
            let weapon = classname.strip_prefix("weapon_").unwrap_or("");
            let model = crate::q1_pickups2::weapon_model(weapon).unwrap_or("g_shot");
            Some(PickupDef {
                model: format!("progs/{model}.mdl"),
                sound: "weapons/pkup.wav".into(),
                bounds: "weapon",
                skin: 0,
                respawn: 30,
            })
        }
        "item_weapon" | "item_shells" | "item_spikes" | "item_rockets" | "item_cells" => {
            let (model, amount) = if classname == "item_weapon" && (spawnflags & 2) != 0 {
                ("rock", if big { 10 } else { 5 })
            } else if classname == "item_weapon" && (spawnflags & 4) != 0 {
                ("nail", if big { 40 } else { 20 })
            } else if classname == "item_spikes" {
                ("nail", if big { 50 } else { 25 })
            } else if classname == "item_rockets" {
                ("rock", if big { 10 } else { 5 })
            } else if classname == "item_cells" {
                ("batt", if (spawnflags & 8) != 0 { 12 } else { 6 })
            } else {
                ("shell", if big { 40 } else { 20 })
            };
            let _ = amount;
            Some(PickupDef {
                model: format!("maps/b_{model}{}.bsp", if big { 1 } else { 0 }),
                sound: "weapons/lock4.wav".into(),
                bounds: "box",
                skin: 0,
                respawn: 30,
            })
        }
        "item_key1" | "item_key2" => Some(PickupDef {
            model: "progs/key.mdl".into(),
            sound: "misc/medkey.wav".into(),
            bounds: "weapon",
            skin: 0,
            respawn: -1,
        }),
        "item_backpack" => None,
        _ => pickup_powerup(classname),
    }
}

fn pickup_powerup(classname: &str) -> Option<PickupDef> {
    match classname {
        "item_artifact_invulnerability" => Some(PickupDef {
            model: "progs/invulner.mdl".into(),
            sound: "items/protect.wav".into(),
            bounds: "artifact",
            skin: 0,
            respawn: 300,
        }),
        "item_artifact_invisibility" => Some(PickupDef {
            model: "progs/invisibl.mdl".into(),
            sound: "items/inv1.wav".into(),
            bounds: "artifact",
            skin: 0,
            respawn: 300,
        }),
        "item_artifact_envirosuit" => Some(PickupDef {
            model: "progs/suit.mdl".into(),
            sound: "items/suit.wav".into(),
            bounds: "artifact",
            skin: 0,
            respawn: 60,
        }),
        "item_artifact_super_damage" => Some(PickupDef {
            model: "progs/quaddama.mdl".into(),
            sound: "items/damage.wav".into(),
            bounds: "artifact",
            skin: 0,
            respawn: 60,
        }),
        _ => None,
    }
}

/// Pure `pickupDefinition` result (model/sound/bounds/skin/respawn).
#[derive(Clone, Debug, PartialEq)]
pub struct PickupDef {
    pub model: String,
    pub sound: String,
    pub bounds: &'static str,
    pub skin: i32,
    pub respawn: i32,
}

/// Live `spawnPickup` (`pickups.ts`): models, bounds and the
/// `PlaceItem` settle think. Unknown classnames consult
/// `game.foreignPickup` through `foreign_pickup_definition`
/// (`pickups.ts` `pickupDefinition` fallthrough). Returns `false`
/// for non-pickups.
pub fn spawn_pickup(game: &mut Q1EntityServices, token: u64) -> Result<bool, String> {
    let classname = game.classname(token);
    let spawnflags = game.entity(token).map(|e| e.spawnflags as i32).unwrap_or(0);
    if classname == "item_backpack" {
        if let Some(actor) = game.entity_mut(token) {
            actor.model = "progs/backpack.mdl".to_string();
            actor.original_model = actor.model.clone();
            actor.solid = "trigger".to_string();
            actor.movement = "toss".to_string();
            actor.movement_flags |= 256;
        }
        game.set_bounds(token, [-16.0, -16.0, 0.0], [16.0, 16.0, 56.0]);
        let rx = game.host.random();
        let ry = game.host.random();
        if let Some(actor) = game.entity_mut(token) {
            actor.velocity = crate::q1_pickups2::backpack_velocity(rx, ry);
        }
        return Ok(true);
    }
    // `pickupDefinition` (`pickups.ts`): foundation definitions first.
    // `null` classnames fall through to `game.foreignPickup`
    // (`foreign_pickup_definition`); a hook rejection is a non-pickup.
    let (model, skin, bounds) = match pickup_definition(&classname, spawnflags) {
        Some(def) => (def.model, def.skin, def.bounds.to_string()),
        None => {
            let Some(spec) = game.foreign_pickup_definition(token) else {
                return Ok(false);
            };
            (
                spec.model.clone(),
                spec.skin,
                spec.bounds.as_str().to_string(),
            )
        }
    };
    if let Some(actor) = game.entity_mut(token) {
        actor.model = model.clone();
        actor.original_model = model;
        actor.skin = skin;
        actor.solid = "none".to_string();
        actor.movement = "none".to_string();
        actor.touch = Some("item_touch".to_string());
    }
    let (bmin, bmax) = match bounds.as_str() {
        "box" => ([0.0, 0.0, 0.0], [32.0, 32.0, 56.0]),
        "weapon" => ([-16.0, -16.0, 0.0], [16.0, 16.0, 56.0]),
        _ => ([-16.0, -16.0, -24.0], [16.0, 16.0, 32.0]),
    };
    game.set_bounds(token, bmin, bmax);
    let wait = game.entity(token).map(|e| e.wait).unwrap_or(0.0);
    game.schedule(token, place_delay_wait(wait), "PlaceItem");
    Ok(true)
}

/// Place-item settle (`pickups.ts` `placeItem`): lift six, drop 256.
/// The world trace is a host remainder; the actor settles to the
/// lifted origin when no `ground_at` seam is wired.
fn place_item(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    let origin = game
        .entity(token)
        .map(|e| e.origin)
        .unwrap_or([0.0, 0.0, 0.0]);
    let start = vadd(origin, [0.0, 0.0, crate::q1_pickups2::PLACE_LIFT]);
    let spawnflags = game.entity(token).map(|e| e.spawnflags as i32).unwrap_or(0);
    if (spawnflags & 65536) != 0 {
        if let Some(actor) = game.entity_mut(token) {
            actor.solid = "trigger".to_string();
            actor.movement = "none".to_string();
            actor.movement_flags |= 256;
            actor.origin = start;
            actor.velocity = [0.0, 0.0, 0.0];
        }
        return Ok(());
    }
    // DROPTOFLOOR path needs `host.trace`; without it keep the item at
    // the lifted origin (host remainder, documented).
    if let Ok(land) = game.host.ground_at(start) {
        game.set_origin(token, land);
    } else {
        game.set_origin(token, start);
    }
    if let Some(actor) = game.entity_mut(token) {
        actor.solid = "trigger".to_string();
        actor.movement = "toss".to_string();
        actor.movement_flags |= 256 | 512;
        actor.velocity = [0.0, 0.0, 0.0];
    }
    Ok(())
}

/// Is `classname` a foundation pickup the live layer owns?
pub fn is_pickup_classname(classname: &str) -> bool {
    matches!(
        classname,
        "item_health"
            | "item_armor1"
            | "item_armor2"
            | "item_armorInv"
            | "weapon_supershotgun"
            | "weapon_nailgun"
            | "weapon_supernailgun"
            | "weapon_grenadelauncher"
            | "weapon_rocketlauncher"
            | "weapon_lightning"
            | "item_weapon"
            | "item_shells"
            | "item_spikes"
            | "item_rockets"
            | "item_cells"
            | "item_key1"
            | "item_key2"
            | "item_backpack"
            | "weapon_axe"
            | "weapon_shotgun"
            | "item_artifact_invulnerability"
            | "item_artifact_invisibility"
            | "item_artifact_envirosuit"
            | "item_artifact_super_damage"
    )
}

/// `registerPickupCallbacks` (`pickups.ts`): `item_touch` delegates to
/// `give_pickup` (the grant layer) for health/armor/ammo/weapons. The
/// touch validates solid->trigger and liveness, then the grant layer
/// handles message/sound/effect/hide/respawn/targets. Unknown classnames
/// fall back to a no-op (TS would throw `Unknown saved Q1 pickup`).
pub fn register_pickup_callbacks(game: &mut Q1EntityServices) -> Result<(), String> {
    let mut h = Q1CallbackHandlers::none();
    h.touch = Some(Arc::new(|game, token, other, _n| {
        let solid = game
            .entity(token)
            .map(|e| e.solid.clone())
            .unwrap_or_default();
        if solid != "trigger" {
            return Ok(());
        }
        if !game.host.is_player(other) || game.host.health_of(other) <= 0.0 || !game.is_live(token)
        {
            return Ok(());
        }
        // Delegate to the foundation grant layer (health/armor/ammo/weapons).
        // `give_pickup` itself checks dead players and refuses, emits
        // message/sound/effect, hides and arms `SUB_regen`. If it did not
        // handle the classname (non-foundation), we keep the previous
        // generic hide/respawn so foreign pickups do not break.
        let handled = game.give_pickup(token, other)?;
        if handled {
            return Ok(());
        }
        // Fallback for unknown classnames that `give_pickup` does not
        // define (matches previous host-remainder behavior: message/sound
        // + hide + respawn). `give_pickup` returning false is not proof
        // of absence in TS (`pickupDefinition` null -> foreignPickup),
        // so we no-op here and leave the actor untouched.
        Ok(())
    }));
    game.named.register("item_touch", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.action = Some(Arc::new(place_item));
    game.named.register("PlaceItem", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.action = Some(Arc::new(|game, token| {
        let model = game
            .entity(token)
            .map(|e| e.original_model.clone())
            .unwrap_or_default();
        if let Some(actor) = game.entity_mut(token) {
            actor.solid = "trigger".to_string();
            actor.model = model;
        }
        sound(game, token, "items/itembk2.wav");
        Ok(())
    }));
    game.named.register("SUB_regen", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.action = Some(Arc::new(|game, token| {
        let owner = game.entity(token).and_then(|e| e.owner);
        let over = owner.map(|o| game.host.health_of(o)).unwrap_or(0.0);
        let max_health = owner
            .and_then(|o| game.entity(o).map(|e| e.max_health))
            .unwrap_or(100.0);
        if owner.is_some() && over > max_health {
            // HP stepping is combat-host state; without that seam the
            // rot chain stays armed (host remainder).
            let _ = (over, max_health);
        }
        let regenerates = game.deathmatch == 1;
        if regenerates {
            game.schedule(token, 20.0, "SUB_regen");
        }
        Ok(())
    }));
    game.named.register("health_rot", h)?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Weapons (`src/content/q1/foundation/weapons.ts`).
// ---------------------------------------------------------------------------

/// Live `projectile()` (`weapons.ts`): create + movement + touch.
pub fn spawn_projectile(
    game: &mut Q1EntityServices,
    kind: &str,
    owner: Option<u64>,
    origin: [f64; 3],
    velocity: [f64; 3],
) -> Result<u64, String> {
    let classname = match kind {
        "rocket" => "missile",
        "grenade" => "grenade",
        _ => "spike",
    };
    let token = game.create(classname, None, None);
    let model = crate::q1_weapons::projectile_model(kind).unwrap_or("progs/spike.mdl");
    let pitch = crate::q1_weapons::projectile_pitch(velocity);
    let yaw = crate::q1_types::yaw_for(velocity);
    if let Some(actor) = game.entity_mut(token) {
        actor.projectile = Some(kind.to_string());
        actor.owner = owner;
        actor.model = model.to_string();
        actor.movement = if kind == "grenade" {
            "bounce".to_string()
        } else {
            "flymissile".to_string()
        };
        actor.solid = "bbox".to_string();
        actor.origin = origin;
        actor.velocity = velocity;
        actor.angles = [pitch, yaw, 0.0];
        if kind == "grenade" {
            actor.angular_velocity = [300.0, 300.0, 300.0];
        }
        actor.touch = Some("projectile_touch".to_string());
    }
    Ok(token)
}

/// `makeVectors` (`foundation/types.ts`): degree angles to basis.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q1Basis {
    pub forward: [f64; 3],
    pub right: [f64; 3],
    pub up: [f64; 3],
}

fn basis_from_angles(angles: [f64; 3]) -> Q1Basis {
    let to_rad = |d: f64| d * std::f64::consts::PI / 180.0;
    let (pitch, yaw, roll) = (to_rad(angles[0]), to_rad(angles[1]), to_rad(angles[2]));
    let (sy, cy) = (yaw.sin(), yaw.cos());
    let (sp, cp) = (pitch.sin(), pitch.cos());
    let (sr, cr) = (roll.sin(), roll.cos());
    Q1Basis {
        forward: [f(cp * cy), f(cp * sy), f(-sp)],
        right: [
            f(-sr * sp * cy + cr * sy),
            f(-sr * sp * sy - cr * cy),
            f(-sr * cp),
        ],
        up: [
            f(cr * sp * cy + sr * sy),
            f(cr * sp * sy - sr * cy),
            f(cr * cp),
        ],
    }
}

/// `aim` (`weapons.ts` `aim` + `world/gameplay/q1-aim.ts` `aimQ1`): preserve
/// horizontal aim, correct height toward visible DAMAGE_AIM target.
pub fn aim_forward(game: &Q1EntityServices, actor: u64, forward: [f64; 3]) -> [f64; 3] {
    let Some(entity) = game.entity(actor) else {
        return forward;
    };
    let origin = entity.origin;
    let start = [f(origin[0]), f(origin[1]), f(origin[2] + 20.0)];
    let end = vadd(start, vscale(forward, 2048.0));
    // Direct trace: if it hits an eligible damageable, keep forward.
    let straight = game.trace(start, end, Some(actor), true);
    let eligible = |target: u64| -> bool {
        if target == actor {
            return false;
        }
        let Some(ent) = game.entity(target) else {
            return false;
        };
        // Aimed damage: monsters (damageable) or players (is_player).
        if !(ent.aimed_damage || game.host.is_player(target)) {
            return false;
        }
        if !game.can_take_damage(target) {
            return false;
        }
        // Teamplay gate: same team blocks.
        if game.deathmatch != 0 || crate::q1_addon_ctf::ctf_grapple(false, false, 0) {
            // use crate teamplay field if present; fallback to no block.
            let team = ent.text("ctf.team");
            let my_team = entity.text("ctf.team");
            if !team.is_empty() && team == my_team {
                return false;
            }
        }
        true
    };
    if let Some(hit) = straight.actor {
        if eligible(hit) {
            return forward;
        }
    }
    let threshold = crate::q1_weapons2::AIM_THRESHOLD;
    let mut best = threshold;
    let mut selected: Option<[f64; 3]> = None;
    for candidate in game.entities.iter().map(|e| e.token).collect::<Vec<_>>() {
        if !eligible(candidate) {
            continue;
        }
        let Some(body) = game.entity(candidate) else {
            continue;
        };
        let center = [
            f(body.origin[0] + 0.5 * (body.bounds_min[0] + body.bounds_max[0])),
            f(body.origin[1] + 0.5 * (body.bounds_min[1] + body.bounds_max[1])),
            f(body.origin[2] + 0.5 * (body.bounds_min[2] + body.bounds_max[2])),
        ];
        let delta = vsub(center, start);
        let len = vlen(delta);
        if len == 0.0 {
            continue;
        }
        let dir = vscale(delta, f(1.0 / len));
        let dot = vdot(dir, forward);
        if dot < best {
            continue;
        }
        let hit = game.trace(start, center, Some(actor), true);
        if hit.actor == Some(candidate) {
            best = dot;
            selected = Some(body.origin);
        }
    }
    let Some(sel_origin) = selected else {
        return forward;
    };
    let delta = vsub(sel_origin, origin);
    let scaled = vscale(forward, vdot(delta, forward));
    let mut end_vec = [f(scaled[0]), f(scaled[1]), f(delta[2])];
    let len = vlen(end_vec);
    if len == 0.0 {
        return forward;
    }
    end_vec = vscale(end_vec, f(1.0 / len));
    end_vec
}

/// `fireBullets` (`weapons.ts`): multi-pellet hitscan with pending-target
/// flush matching `MultiDamage`.
pub fn fire_bullets(
    game: &mut Q1EntityServices,
    shooter: u64,
    direction: [f64; 3],
    view_angles: [f64; 3],
    count: i32,
    spread_x: f64,
    spread_y: f64,
    weapon: &str,
) -> Result<(), String> {
    let Some(entity) = game.entity(shooter).cloned() else {
        return Ok(());
    };
    let basis = basis_from_angles(view_angles);
    let mut source = vadd(
        entity.origin,
        vscale(basis.forward, crate::q1_weapons2::BULLET_FORWARD),
    );
    source = [
        source[0],
        source[1],
        f(entity.origin[2] + entity.bounds_min[2] - 1.0
            + (entity.bounds_max[2] - entity.bounds_min[2]) * crate::q1_weapons2::BULLET_HEIGHT),
    ];
    let mut pending: Option<u64> = None;
    let mut total = 0.0;
    let mut holed = false;
    // Bullet hole is host-bound; track to emit once (TS `sourceBulletHole`).
    for _ in 0..count {
        let rx = game.host.random() * 2.0 - 1.0;
        let ry = game.host.random() * 2.0 - 1.0;
        let ray = vadd(
            vadd(direction, vscale(basis.right, rx * spread_x)),
            vscale(basis.up, ry * spread_y),
        );
        let trace_end = vadd(source, vscale(ray, crate::q1_weapons2::BULLET_RANGE));
        let trace = game.trace(source, trace_end, Some(shooter), true);
        if trace.fraction == 1.0 {
            continue;
        }
        if trace.actor.is_none()
            || game.entity(trace.actor.unwrap()).map(|e| e.solid.as_str()) != Some("trigger")
        {
            emit(game, "weapon-impact", "", Some(shooter), trace.end);
        }
        if let Some(target) = trace.actor {
            if game.can_take_damage(target) {
                emit(
                    game,
                    "effect",
                    "blood",
                    Some(target),
                    vsub(trace.end, vscale(ray, crate::q1_weapons2::EFFECT_OFFSET)),
                );
                if pending != Some(target) {
                    if let Some(p) = pending {
                        game.damage(p, shooter, Some(shooter), total, weapon)?;
                    }
                    pending = Some(target);
                    total = 0.0;
                }
                total += crate::q1_weapons2::BULLET_DAMAGE as f64;
            } else {
                emit(
                    game,
                    "effect",
                    "gunshot",
                    trace.actor,
                    vsub(trace.end, vscale(ray, crate::q1_weapons2::EFFECT_OFFSET)),
                );
            }
        } else {
            emit(
                game,
                "effect",
                "gunshot",
                None,
                vsub(trace.end, vscale(ray, crate::q1_weapons2::EFFECT_OFFSET)),
            );
        }
        if !holed && trace.actor.is_none() {
            // World bullet hole (sourceBulletHole) is host-bound; emit for orchestrator.
            holed = true;
            emit(game, "bullet-hole", "", Some(shooter), trace.end);
        }
    }
    if let Some(p) = pending {
        game.damage(p, shooter, Some(shooter), total, weapon)?;
    }
    Ok(())
}

/// `lightning` (`weapons.ts`): underwater discharge or 3-offset beam.
fn lightning_live(game: &mut Q1EntityServices, player: u64, cells: i32) -> Result<(), String> {
    let Some(entity) = game.entity(player).cloned() else {
        return Ok(());
    };
    let water_level = entity.water_level;
    if water_level > 1 {
        emit(
            game,
            "effect",
            "lightning-discharge",
            Some(player),
            entity.origin,
        );
        crate::q1_spawns2::inv_give(game, player, "q1:ammo/cells", -cells);
        game.radius_damage(
            player,
            Some(player),
            crate::q1_weapons2::discharge_damage(cells) as f64,
            None,
            "",
        )?;
        // TS `radiusDamage(... "discharge")` signature is host-bound; emit only.
        return Ok(());
    }
    crate::q1_spawns2::inv_give(game, player, "q1:ammo/cells", -1);
    let basis = basis_from_angles(entity.angles);
    let forward = basis.forward;
    let start = vadd(entity.origin, [0.0, 0.0, 16.0]);
    let wall_end = vadd(start, vscale(forward, crate::q1_weapons2::LIGHTNING_RANGE));
    let wall = game.trace(start, wall_end, Some(player), false);
    let wall_end = if wall.fraction < 1.0 {
        wall.end
    } else {
        wall_end
    };
    if wall.fraction < 1.0 {
        emit(game, "weapon-impact", "", Some(player), wall.end);
    }
    emit(game, "beam", "lightning2", Some(player), wall_end);
    let end = vadd(
        wall_end,
        vscale(forward, crate::q1_weapons2::LIGHTNING_EXTENSION),
    );
    let delta = vnormalize(vsub(end, start));
    let (side, neg) = crate::q1_weapons2::lightning_sides(delta);
    let offsets = [[0.0, 0.0, 0.0], side, neg];
    let mut hit: Vec<u64> = Vec::new();
    for offset in offsets {
        let s = vadd(start, offset);
        let e = vadd(end, offset);
        let trace = game.trace(s, e, Some(player), true);
        if let Some(target) = trace.actor {
            if hit.contains(&target) {
                continue;
            }
            if game.can_take_damage(target) {
                if trace.actor.is_none()
                    || game.entity(trace.actor.unwrap()).map(|e| e.solid.as_str())
                        != Some("trigger")
                {
                    emit(game, "weapon-impact", "", Some(player), trace.end);
                }
                hit.push(target);
                emit(
                    game,
                    "particles",
                    &format!("{}", crate::q1_weapons2::LIGHTNING_COLOR),
                    Some(target),
                    trace.end,
                );
                game.damage(
                    target,
                    player,
                    Some(player),
                    crate::q1_weapons2::LIGHTNING_DAMAGE as f64,
                    "lightning",
                )?;
            }
        }
    }
    Ok(())
}

/// Base-weapon eligibility (`isQ1BaseWeapon`).
pub fn is_q1_base_weapon(weapon: &str) -> bool {
    crate::q1_weapons::q1_weapon_model(weapon).is_some()
}

/// Best owned weapon with ammo (`bestWeapon`).
pub fn best_weapon_live(game: &Q1EntityServices, player: u64) -> String {
    for weapon in crate::q1_weapons::BEST_WEAPON_ORDER {
        if crate::q1_spawns2::inv_count(game, player, &format!("q1:weapon/{weapon}")) > 0 {
            // Ammo gate: axe needs none, others need >=1 of their ammo.
            if let Some(ammo) = crate::q1_entity_services::ammo_item(weapon) {
                if crate::q1_spawns2::inv_count(game, player, ammo) >= 1 {
                    return weapon.to_string();
                } else {
                    continue;
                }
            } else {
                return weapon.to_string();
            }
        }
    }
    "axe".to_string()
}

/// `fireBaseWeapon` (`weapons.ts`): full base-weapon dispatch.
pub fn fire_base_weapon(game: &mut Q1EntityServices, player: u64) -> Result<bool, String> {
    let Some(entity) = game.entity(player).cloned() else {
        return Ok(false);
    };
    if entity.text("primaryHolstered") == "1" {
        return Ok(false);
    }
    let weapon = entity.text("weapon");
    let weapon = if weapon.is_empty() {
        "shotgun".to_string()
    } else {
        weapon
    };
    if !is_q1_base_weapon(&weapon) {
        return Err("Base Q1 attack requires a base weapon".to_string());
    }
    let repeating = entity.text("continuousFiring") == "1";
    let now = game.time;
    let health = game.host.health_of(player);
    let gate_time = if repeating {
        entity.number("nextWeaponFrame")
    } else {
        entity.attack_finished
    };
    if health <= 0.0 || now < gate_time {
        return Ok(false);
    }
    // Ammo gate.
    if let Some(ammo) = crate::q1_entity_services::ammo_item(&weapon) {
        if crate::q1_spawns2::inv_count(game, player, ammo) < 1 {
            let best = best_weapon_live(game, player);
            crate::q1_selection::select_weapon_live(game, player, &best);
            return Ok(false);
        }
    }
    let Some(body) = game.entity(player).cloned() else {
        return Ok(false);
    };
    let basis = basis_from_angles(body.angles);
    // Delay/punch defaults.
    let mut delay = 0.1;
    let mut _punch = -2.0;
    let continuous_next = weapon == "nailgun" || weapon == "supernailgun" || weapon == "lightning";
    // Set continuousFiring + next frame gate.
    if let Some(actor) = game.entity_mut(player) {
        actor.fields.insert(
            "continuousFiring".to_string(),
            if continuous_next {
                "1".to_string()
            } else {
                "0".to_string()
            },
        );
        actor
            .fields
            .insert("nextWeaponFrame".to_string(), format!("{}", f(now + 0.1)));
        if !continuous_next {
            actor
                .fields
                .insert("weaponAnimationAt".to_string(), format!("{}", f(now)));
            actor
                .fields
                .insert("weaponAnimationBase".to_string(), "1".to_string());
        }
        actor
            .fields
            .insert("hostileUntil".to_string(), format!("{}", f(now + 1.0)));
    }
    let _volume = 1.0; // weaponVolume host remainder stands at 1.

    match weapon.as_str() {
        "axe" => {
            delay = 0.5;
            _punch = 0.0;
            sound(game, player, "weapons/ax1.wav");
            let anim = game.host.random();
            let variant = if anim < 0.25 {
                0
            } else if anim < 0.5 {
                1
            } else if anim < 0.75 {
                2
            } else {
                3
            };
            let base = crate::q1_weapons2::axe_base(anim);
            if let Some(actor) = game.entity_mut(player) {
                actor
                    .fields
                    .insert("weaponAnimationBase".to_string(), format!("{base}"));
            }
            let _ = variant;
            let strike = game.create("axe_strike", None, None);
            if let Some(strike_actor) = game.entity_mut(strike) {
                strike_actor.owner = Some(player);
            }
            game.schedule(strike, crate::q1_weapons2::AXE_STRIKE_DELAY, "player_axe3");
        }
        "shotgun" | "supershotgun" => {
            let shells = crate::q1_spawns2::inv_count(game, player, "q1:ammo/shells");
            let super_shot = weapon == "supershotgun" && crate::q1_weapons2::super_shot(shells);
            let consume = crate::q1_weapons2::shot_shells(super_shot);
            crate::q1_spawns2::inv_give(game, player, "q1:ammo/shells", -consume);
            delay = crate::q1_weapons2::shot_delay(super_shot);
            _punch = if super_shot { -4.0 } else { -2.0 };
            sound(
                game,
                player,
                if super_shot {
                    "weapons/shotgn2.wav"
                } else {
                    "weapons/guncock.wav"
                },
            );
            let pellets = crate::q1_weapons2::shot_pellets(super_shot);
            let (spread_x, spread_y) = crate::q1_weapons2::shot_spread(super_shot);
            let dir = aim_forward(game, player, basis.forward);
            fire_bullets(
                game,
                player,
                dir,
                body.angles,
                pellets,
                spread_x,
                spread_y,
                &weapon,
            )?;
        }
        "nailgun" | "supernailgun" => {
            let nails = crate::q1_spawns2::inv_count(game, player, "q1:ammo/nails");
            let super_nail = weapon == "supernailgun" && crate::q1_weapons2::super_nail(nails);
            delay = 0.2;
            let consume = if super_nail { 2 } else { 1 };
            crate::q1_spawns2::inv_give(game, player, "q1:ammo/nails", -consume);
            sound(
                game,
                player,
                if super_nail {
                    "weapons/spike2.wav"
                } else {
                    "weapons/rocket1i.wav"
                },
            );
            let nail_side = game
                .entity(player)
                .map(|e| e.number_default("nailSide", 1.0))
                .unwrap_or(1.0);
            let offset = if super_nail { 0.0 } else { nail_side * 4.0 };
            let origin = vadd(
                vadd(body.origin, [0.0, 0.0, 16.0]),
                vscale(basis.right, offset),
            );
            let dir = aim_forward(game, player, basis.forward);
            let speed = crate::q1_weapons2::NAIL_SPEED;
            let velocity = vscale(dir, speed);
            let kind = if super_nail { "superspike" } else { "spike" };
            spawn_projectile(game, kind, Some(player), origin, velocity)?;
            if let Some(actor) = game.entity_mut(player) {
                actor
                    .fields
                    .insert("nailSide".to_string(), format!("{}", f(-nail_side)));
            }
        }
        "grenadelauncher" => {
            crate::q1_spawns2::inv_give(game, player, "q1:ammo/rockets", -1);
            delay = 0.6;
            sound(game, player, "weapons/grenade.wav");
            let velocity = if body.angles[0] == 0.0 {
                let dir = aim_forward(game, player, basis.forward);
                let mut v = vscale(dir, crate::q1_weapons2::GRENADE_SPEED);
                v[2] = crate::q1_weapons2::GRENADE_UP;
                v
            } else {
                let rx = game.host.random() * 2.0 - 1.0;
                let ry = game.host.random() * 2.0 - 1.0;
                vadd(
                    vadd(
                        vadd(
                            vscale(basis.forward, crate::q1_weapons2::GRENADE_SPEED),
                            vscale(basis.up, crate::q1_weapons2::GRENADE_UP),
                        ),
                        vscale(basis.right, rx * 10.0),
                    ),
                    vscale(basis.up, ry * 10.0),
                )
            };
            spawn_projectile(game, "grenade", Some(player), body.origin, velocity)?;
        }
        "rocketlauncher" => {
            crate::q1_spawns2::inv_give(game, player, "q1:ammo/rockets", -1);
            delay = 0.8;
            sound(game, player, "weapons/sgun1.wav");
            let dir = aim_forward(game, player, basis.forward);
            let velocity = vscale(dir, 1000.0);
            let origin = vadd(
                vadd(body.origin, vscale(basis.forward, 8.0)),
                [0.0, 0.0, 16.0],
            );
            spawn_projectile(game, "rocket", Some(player), origin, velocity)?;
        }
        "lightning" => {
            delay = if repeating { 0.2 } else { 0.1 };
            let sound_at = game
                .entity(player)
                .map(|e| e.number("lightningSoundAt"))
                .unwrap_or(0.0);
            if sound_at < now {
                sound(game, player, "weapons/lhit.wav");
                if let Some(actor) = game.entity_mut(player) {
                    actor
                        .fields
                        .insert("lightningSoundAt".to_string(), format!("{}", f(now + 0.6)));
                }
            }
            let cells = crate::q1_spawns2::inv_count(game, player, "q1:ammo/cells");
            lightning_live(game, player, cells)?;
            if !repeating {
                sound(game, player, "weapons/lstart.wav");
            }
        }
        _ => {}
    }
    // SuperDamageSound.
    if weapon != "axe" {
        let quad_expires = game
            .entity(player)
            .map(|e| e.number("powerup:quad"))
            .unwrap_or(0.0);
        let cue_at = game
            .entity(player)
            .map(|e| e.number("quadSoundAt"))
            .unwrap_or(0.0);
        if quad_expires > now && cue_at < now {
            if let Some(actor) = game.entity_mut(player) {
                actor
                    .fields
                    .insert("quadSoundAt".to_string(), format!("{}", f(now + 1.0)));
            }
            sound(game, player, "items/damage3.wav");
        }
    }
    // Attack finished / frame.
    if let Some(actor) = game.entity_mut(player) {
        actor.attack_finished = f(now + delay);
        let frame = if continuous_next {
            let current = actor.number("weaponFrame") as i32;
            let cycle = if weapon == "lightning" {
                crate::q1_weapons2::FRAME_LIGHTNING
            } else {
                crate::q1_weapons2::FRAME_OTHER
            };
            (current % cycle) + 1
        } else {
            actor.number("weaponAnimationBase") as i32
        };
        actor
            .fields
            .insert("weaponFrame".to_string(), format!("{frame}"));
    }
    emit(game, "weapon", &weapon, Some(player), body.origin);
    emit(game, "effect", "muzzleflash", Some(player), body.origin);
    Ok(true)
}

/// `fireWeapon` (`weapons.ts`): dispatch registered vs base.
pub fn fire_weapon(game: &mut Q1EntityServices, player: u64) -> Result<bool, String> {
    let Some(entity) = game.entity(player).cloned() else {
        return Ok(false);
    };
    if entity.text("primaryHolstered") == "1" {
        return Ok(false);
    }
    let weapon = entity.text("weapon");
    if weapon_registered_dispatch(&weapon) || !is_q1_base_weapon(&weapon) {
        // Registered (mission) weapons have their own live kernel; host
        // remainder: delegate to mission fire if known, else fail.
        if crate::q1_mission_weapons::weapon_registered_live(&weapon) {
            return Ok(crate::q1_mission_weapons::fire_mission_weapon(
                game, player, &weapon,
            ));
        }
        return Ok(false);
    }
    fire_base_weapon(game, player)
}

fn weapon_registered_dispatch(weapon: &str) -> bool {
    crate::q1_mission_weapons::weapon_registered_live(weapon) && !is_q1_base_weapon(weapon)
}

fn explode(
    game: &mut Q1EntityServices,
    token: u64,
    direct: Option<u64>,
    rocket: bool,
) -> Result<(), String> {
    let owner = game.entity(token).and_then(|e| e.owner);
    let origin = game
        .entity(token)
        .map(|e| e.origin)
        .unwrap_or([0.0, 0.0, 0.0]);
    if rocket {
        if let Some(target) = direct {
            let health = game.host.health_of(target);
            if health != 0.0 {
                let amount = crate::q1_weapons2::rocket_direct(
                    game.host.random(),
                    game.classname(target) == "monster_shambler",
                );
                game.damage(target, token, owner, amount, "rocket")?;
            }
        }
    }
    game.radius_damage(
        token,
        owner,
        crate::q1_weapons2::EXPLOSION_DAMAGE as f64,
        direct,
        "",
    )?;
    let velocity = game
        .entity(token)
        .map(|e| e.velocity)
        .unwrap_or([0.0, 0.0, 0.0]);
    let shifted = if rocket {
        vsub(
            origin,
            vscale(vnormalize(velocity), crate::q1_weapons2::EXPLOSION_SHIFT),
        )
    } else {
        origin
    };
    emit(game, "effect", "explosion", Some(token), shifted);
    game.remove(token)
}

/// `registerWeaponCallbacks` (`weapons.ts`): projectile touch, grenade
/// explosion/think and the axe strike frame. Bullet firing, aiming and
/// lightning need world traces (`host.trace`), so they are not
/// implemented here — see the host remainder below.
pub fn register_weapon_callbacks(game: &mut Q1EntityServices) -> Result<(), String> {
    let mut h = Q1CallbackHandlers::none();
    h.touch = Some(Arc::new(|game, token, other, _n| {
        let owner = game.entity(token).and_then(|e| e.owner);
        if Some(other) == owner {
            return Ok(());
        }
        if game
            .entity(other)
            .map(|e| e.solid.as_str() == "trigger")
            .unwrap_or(false)
        {
            return Ok(());
        }
        let kind = game
            .entity(token)
            .and_then(|e| e.projectile.clone())
            .unwrap_or_default();
        match kind.as_str() {
            "rocket" => explode(game, token, Some(other), true),
            "grenade" => {
                let aimed = game.entity(other).map(|e| e.aimed_damage).unwrap_or(false)
                    || game.host.is_player(other);
                if aimed && game.host.health_of(other) > 0.0 {
                    // Direct + splash: damage via `game.damage`, the
                    // splash via radius damage inside `explode`.
                }
                // Grenade vs world bounces (sound only); armed when the
                // touch target is a damageable actor.
                let damageable = game.entity(other).map(|e| e.damageable).unwrap_or(false);
                if damageable || aimed {
                    explode(game, token, None, false)
                } else {
                    sound(game, token, "weapons/bounce.wav");
                    Ok(())
                }
            }
            "spike" | "superspike" => {
                let amount = if kind == "superspike" {
                    crate::q1_weapons2::SUPER_SPIKE_DAMAGE as f64
                } else {
                    crate::q1_weapons2::SPIKE_DAMAGE as f64
                };
                let origin = game
                    .entity(token)
                    .map(|e| e.origin)
                    .unwrap_or([0.0, 0.0, 0.0]);
                emit(game, "effect", "blood", Some(other), origin);
                if game.host.health_of(other) != 0.0 {
                    game.damage(other, token, owner, amount, "spike")?;
                }
                game.remove(token)
            }
            _ => Ok(()),
        }
    }));
    game.named.register("projectile_touch", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.action = Some(Arc::new(|game, token| explode(game, token, None, false)));
    game.named.register("GrenadeExplode", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.action = Some(Arc::new(|game, token| {
        let count = game.entity(token).map(|e| e.count).unwrap_or(0.0) + 1.0;
        if let Some(actor) = game.entity_mut(token) {
            actor.count = count;
        }
        if count >= crate::q1_weapons2::GRENADE_FIX_COUNT as f64 {
            return explode(game, token, None, false);
        }
        // The velocity-reflect fix needs a drop trace (host remainder).
        game.schedule(token, crate::q1_weapons2::GRENADE_FIX_TICK, "GrenadeThink");
        Ok(())
    }));
    game.named.register("GrenadeThink", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.action = Some(Arc::new(|game, token| {
        let owner = game.entity(token).and_then(|e| e.owner);
        match owner {
            None => game.remove(token),
            Some(who) => {
                if game.host.health_of(who) <= 0.0 {
                    return game.remove(token);
                }
                // Axe hit trace (64 forward) is host-side; remove the
                // strike and fail closed (documented remainder).
                game.remove(token)
            }
        }
    }));
    game.named.register("player_axe3", h)?;
    // Host remainder: `fireBullets`/`aim`/`fireBaseWeapon`/`lightning`
    // need `host.trace`, `host.bodies`, `host.inventory` and player
    // state (`weapon`, `attackFinished`, `nailSide`). Expose the kernel
    // inputs so the orchestrator can wire them: ammo gates via
    // `crate::q1_weapons2::{super_shot,super_nail,shot_delay,...}` and
    // delays via `crate::q1_weapons::projectile_delay`.
    Ok(())
}

/// Register the whole foundation live layer (movers + pickups + weapons).
/// `SUB_CalcMoveDone` is foundation-owned and deliberately not repeated.
pub fn register_q1_live(game: &mut Q1EntityServices) -> Result<(), String> {
    register_mover_callbacks(game)?;
    register_pickup_callbacks(game)?;
    register_weapon_callbacks(game)?;
    Ok(())
}

#[cfg(test)]
mod parity_tests {
    use super::*;
    use crate::q1_entity_services::Q1FoundationHost;
    use std::sync::Mutex;

    struct MoverHost {
        events: Mutex<Vec<Q1HostEvent>>,
        damages: Mutex<Vec<(u64, f64)>>,
    }
    impl Q1FoundationHost for MoverHost {
        fn is_player(&self, token: u64) -> bool {
            token == 2
        }
        fn emit(&self, ev: &Q1HostEvent) {
            self.events.lock().unwrap().push(ev.clone());
        }
        fn damage(
            &self,
            target: u64,
            _: u64,
            _: Option<u64>,
            amount: f64,
            _: &str,
        ) -> Result<(), String> {
            self.damages.lock().unwrap().push((target, amount));
            Ok(())
        }
    }

    #[test]
    fn keyed_button_and_door_crusher_hack() {
        let host = Arc::new(MoverHost {
            events: Mutex::new(Vec::new()),
            damages: Mutex::new(Vec::new()),
        });
        let mut game = Q1EntityServices::with_host(host.clone());
        register_mover_callbacks(&mut game).unwrap();
        let world = game.create("worldspawn", None, None);
        game.world_token = Some(world);
        let player = game.create("player", None, None);
        assert_eq!(player, 2);

        // #428: silver-key button rejects player without key, fires & consumes key when owned.
        let btn = game.create("func_button", None, None);
        game.entity_mut(btn).unwrap().spawnflags = 16.0;
        game.entity_mut(btn).unwrap().speed = 40.0;
        game.entity_mut(btn).unwrap().state = "bottom".to_string();
        button_touch(&mut game, btn, player).unwrap();
        assert_eq!(game.entity(btn).unwrap().state, "bottom");
        assert!(host
            .events
            .lock()
            .unwrap()
            .iter()
            .any(|e| e.kind == "message" && e.detail == "$qc_need_silver_key"));
        crate::q1_spawns2::inv_give(&mut game, player, "q1:key/silver", 1);
        button_touch(&mut game, btn, player).unwrap();
        assert_eq!(game.entity(btn).unwrap().state, "up");
        assert_eq!(
            crate::q1_spawns2::inv_count(&game, player, "q1:key/silver"),
            0
        );

        // #429: DOOR_CRUSHER_HACK (128) tracks block count without damaging or reversing.
        let door = game.create("func_door", None, None);
        game.entity_mut(door).unwrap().spawnflags = 128.0;
        game.entity_mut(door).unwrap().state = "down".to_string();
        game.entity_mut(door).unwrap().blocked = Some("door_blocked".to_string());
        game.dispatch_blocked(door, player).unwrap();
        assert!(host.damages.lock().unwrap().is_empty());
        assert_eq!(game.entity(player).map(|e| e.number("cnt")), Some(1.0));
        assert_eq!(game.entity(door).unwrap().state, "down");
    }
}
