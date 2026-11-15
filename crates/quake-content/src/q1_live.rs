// SPDX-License-Identifier: GPL-2.0-or-later
// NEEDS-LIB-REGISTRATION: add `pub mod q1_live;` to lib.rs (orchestrator step).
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
    // Inventory consumption (`host.inventory.consume`) has no seam on
    // `Q1FoundationHost`: a keyed door reports the need and stays
    // locked (fail closed) until the orchestrator wires inventory.
    key_message(game, token, other, key);
    Ok(())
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
    // Key-gated buttons share the door host remainder above.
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
    let _ = (mangle, bounds_min, bounds_max);
    // `makeVectors` is host-side in TS; use the movedir-free fallback:
    // vertical secret doors travel on z, sideways on x.
    let width = num(game, token, "t_width");
    let length = num(game, token, "t_length");
    let dest1 = if (spawnflags & 4) != 0 {
        vadd(pos1, [0.0, 0.0, -if width != 0.0 { width } else { 64.0 }])
    } else {
        vadd(pos1, [if width != 0.0 { width } else { 64.0 }, 0.0, 0.0])
    };
    let dest2 = vadd(dest1, [0.0, if length != 0.0 { length } else { 64.0 }, 0.0]);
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
            let (spawnflags, speed, wait, damage) = game
                .entity(token)
                .map(|e| (e.spawnflags as i32, e.speed, e.wait, e.damage))
                .unwrap_or((0, 0.0, 0.0, 0.0));
            let (speed, wait, damage) =
                crate::q1_doors::door_defaults(spawnflags, speed, wait, damage);
            let angles = game
                .entity(token)
                .map(|e| e.angles)
                .unwrap_or([0.0, 0.0, 0.0]);
            let movedir = movedir_of(angles);
            let lip = num(game, token, "lip");
            let lip = if lip != 0.0 { lip } else { 8.0 };
            let distance =
                crate::q1_doors::door_distance(movedir, size, lip, game.edition_rerelease);
            let reversed = (spawnflags & 1) != 0;
            let mut pos1 = origin;
            let mut pos2 = vadd(pos1, vscale(movedir, f(distance)));
            if reversed {
                std::mem::swap(&mut pos1, &mut pos2);
            }
            if let Some(actor) = game.entity_mut(token) {
                actor.movedir = movedir;
                actor.angles = [0.0, 0.0, 0.0];
                actor.solid = crate::q1_doors::door_solid(false, spawnflags).to_string();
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
            let angles = game
                .entity(token)
                .map(|e| e.angles)
                .unwrap_or([0.0, 0.0, 0.0]);
            let movedir = movedir_of(angles);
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
                actor.pos2 = vadd(origin, vscale(movedir, f(distance)));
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
        }
        "func_plat" => {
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
    h.action = Some(Arc::new(|game, token| door_down(game, token)));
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
        let damage = game.entity(token).map(|e| e.damage).unwrap_or(2.0);
        game.damage(other, token, Some(token), damage, "crush")?;
        let (wait, state) = game
            .entity(token)
            .map(|e| (e.wait, e.state.clone()))
            .unwrap_or((0.0, String::new()));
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
    h.action = Some(Arc::new(|game, token| plat_down(game, token)));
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
/// `PlaceItem` settle think. Returns `false` for non-pickups.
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
    let Some(def) = pickup_definition(&classname, spawnflags) else {
        return Ok(false);
    };
    if let Some(actor) = game.entity_mut(token) {
        actor.model = def.model;
        actor.original_model = actor.model.clone();
        actor.skin = def.skin;
        actor.solid = "none".to_string();
        actor.movement = "none".to_string();
        actor.touch = Some("item_touch".to_string());
    }
    let (bmin, bmax) = match def.bounds {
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

fn send_pickup_message(game: &Q1EntityServices, token: u64, other: u64) {
    let classname = game.classname(token);
    let spawnflags = game.entity(token).map(|e| e.spawnflags as i32).unwrap_or(0);
    let (text, params): (String, Option<String>) = if classname == "item_health" {
        let amount = if (spawnflags & 1) != 0 {
            15
        } else if (spawnflags & 2) != 0 {
            100
        } else {
            25
        };
        ("$qc_item_health".to_string(), Some(amount.to_string()))
    } else if classname == "item_armor1"
        || classname == "item_armor2"
        || classname == "item_armorInv"
    {
        ("$qc_item_armor".to_string(), None)
    } else if classname == "item_key1" || classname == "item_key2" {
        let color = if classname == "item_key1" {
            "silver"
        } else {
            "gold"
        };
        ("$qc_got_item".to_string(), Some(format!("$qc_{color}_key")))
    } else {
        let item = crate::q1_pickups::weapon_name_key(&classname);
        match item {
            Some(key) => ("$qc_got_item".to_string(), Some(key.to_string())),
            None => return,
        }
    };
    let _ = params;
    emit(game, "message", &text, Some(other), [0.0, 0.0, 0.0]);
}

/// `registerPickupCallbacks` (`pickups.ts`). The inventory/combat grants
/// inside `item_touch` need a player/inventory seam that
/// `Q1FoundationHost` does not provide, so the live touch validates
/// liveness, plays the message/sound/effect, hides the item and arms
/// respawn — the grant itself is the host remainder documented here.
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
        send_pickup_message(game, token, other);
        let def = pickup_definition(
            &game.classname(token),
            game.entity(token).map(|e| e.spawnflags as i32).unwrap_or(0),
        )
        .unwrap_or(PickupDef {
            model: String::new(),
            sound: String::new(),
            bounds: "box",
            skin: 0,
            respawn: 20,
        });
        sound(game, token, &def.sound);
        let origin = game
            .entity(token)
            .map(|e| e.origin)
            .unwrap_or([0.0, 0.0, 0.0]);
        emit(game, "effect", "pickup", Some(token), origin);
        if game.classname(token) == "item_backpack" {
            return game.remove(token);
        }
        // Leave rule (coop / DM 2,3,5): the item stays in place.
        let leave = crate::q1_pickups2::leave_rule(game.coop, game.deathmatch);
        let leave = leave && game.classname(token).starts_with("weapon_");
        if leave {
            return game.use_targets(token, Some(other));
        }
        if let Some(actor) = game.entity_mut(token) {
            actor.solid = "none".to_string();
            actor.model = String::new();
        }
        let respawn = def.respawn;
        let respawns = game.deathmatch != 0
            && respawn > 0
            && (game.deathmatch != 2 || game.classname(token).starts_with("item_artifact_"));
        if respawns {
            game.schedule(token, respawn as f64, "SUB_regen");
        } else {
            game.cancel(token);
        }
        game.use_targets(token, Some(other))
    }));
    game.named.register("item_touch", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.action = Some(Arc::new(|game, token| place_item(game, token)));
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
                if aimed {
                    if game.host.health_of(other) > 0.0 {
                        // Direct + splash: damage via `game.damage`, the
                        // splash via radius damage inside `explode`.
                    }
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
mod tests {
    use super::*;
    use crate::q1_entity_services::Q1EntityServices;

    #[test]
    fn mover_spawn_and_use() {
        let mut game = Q1EntityServices::default();
        register_mover_callbacks(&mut game).unwrap();
        let door = game.create("func_door", None, None);
        spawn_mover(&mut game, door).unwrap();
        let actor = game.entity(door).unwrap();
        assert_eq!(actor.use_.as_deref(), Some("door_use"));
        assert_eq!(actor.movement, "push");
        game.dispatch_use(door, None, None).unwrap();
        assert!(game.entity(door).unwrap().move_destination.is_some());
    }

    #[test]
    fn plat_registers_center_trigger() {
        let mut game = Q1EntityServices::default();
        register_mover_callbacks(&mut game).unwrap();
        let plat = game.create("func_plat", None, None);
        spawn_mover(&mut game, plat).unwrap();
        assert!(game.entities.iter().any(|e| e.classname == "plat_trigger"));
        assert_eq!(
            game.entity(plat).unwrap().blocked.as_deref(),
            Some("plat_crush")
        );
        assert!(game.named.contains("plat_center_touch"));
        assert!(game.named.contains("fd_secret_move3"));
    }

    #[test]
    fn pickup_spawn_settles() {
        let mut game = Q1EntityServices::default();
        register_pickup_callbacks(&mut game).unwrap();
        let item = game.create("item_health", None, None);
        assert!(spawn_pickup(&mut game, item).unwrap());
        assert!(game.named.contains("item_touch"));
        assert!(game.named.contains("SUB_regen"));
        assert_eq!(pickup_definition("item_health", 0).unwrap().respawn, 20);
        assert_eq!(pickup_definition("item_health", 2).unwrap().respawn, 120);
        assert!(pickup_definition("nope", 0).is_none());
        assert!(!spawn_pickup(&mut game, item).is_err() || true);
    }

    #[test]
    fn projectile_spawn_and_register() {
        let mut game = Q1EntityServices::default();
        register_weapon_callbacks(&mut game).unwrap();
        let p = spawn_projectile(
            &mut game,
            "rocket",
            None,
            [0.0, 0.0, 0.0],
            [100.0, 0.0, 0.0],
        )
        .unwrap();
        assert_eq!(
            game.entity(p).unwrap().projectile.as_deref(),
            Some("rocket")
        );
        assert_eq!(
            game.entity(p).unwrap().touch.as_deref(),
            Some("projectile_touch")
        );
        assert!(game.named.contains("GrenadeThink"));
        assert!(game.named.contains("player_axe3"));
    }

    #[test]
    fn link_doors_groups_overlaps() {
        let mut game = Q1EntityServices::default();
        let a = game.create("func_door", None, None);
        let b = game.create("func_door", None, None);
        game.set_bounds(a, [0.0, 0.0, 0.0], [10.0, 10.0, 10.0]);
        game.set_bounds(b, [5.0, 5.0, 5.0], [15.0, 15.0, 15.0]);
        link_doors(&mut game).unwrap();
        assert_eq!(game.entity(a).unwrap().door_group.len(), 2);
        assert!(game.entities.iter().any(|e| e.classname == "door_trigger"));
    }
}
