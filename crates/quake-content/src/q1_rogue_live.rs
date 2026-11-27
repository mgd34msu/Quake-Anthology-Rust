// SPDX-License-Identifier: GPL-2.0-or-later
//! Rogue missionpack weapon runtime. Live port of
//! `src/content/q1/missionpacks/rogue-weapons.ts`
//! (`launchRogueLavaSpike`/`fireRogueLava`, `launchRogueMultiGrenade`/
//! `fireRogueMultiGrenade`, `fireRogueMultiRocket`, `launchRoguePlasma`/
//! `fireRoguePlasma` and the touch/think callbacks). Projectiles are actor
//! spawns through [`Q1EntityServices`]; pure kernels live in
//! `crate::q1_rogue_weapons` and are reused here.
//!
//! World-touching seams without an in-crate home are named remainders:
//! `aim` (target search), `trace` (rocket acquisition, plasma beams),
//! `contents` (sky removal) and `spriteExplosion` spawns.

use std::sync::Arc;

use crate::q1_callbacks::Q1CallbackHandlers;
use crate::q1_entity_services::{Q1EntityServices, Q1HostEvent};
use crate::q1_hipnotic_live::{
    basis, grenade_velocity, mission_ref, move_missile, set_mission_ref, weapon_attack_delay,
    PackPlayerState,
};
use crate::q1_mission_weapons::velocity_angles;
use crate::q1_mp_player::MissionPackPlayers;

fn f(x: f64) -> f64 {
    x as f32 as f64
}

fn vlen(v: [f64; 3]) -> f64 {
    (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
}

fn vnorm(v: [f64; 3]) -> [f64; 3] {
    let len = vlen(v);
    if len == 0.0 {
        [0.0, 0.0, 0.0]
    } else {
        [f(v[0] / len), f(v[1] / len), f(v[2] / len)]
    }
}

fn vadd(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [f(a[0] + b[0]), f(a[1] + b[1]), f(a[2] + b[2])]
}

fn vsub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [f(a[0] - b[0]), f(a[1] - b[1]), f(a[2] - b[2])]
}

fn vscale(v: [f64; 3], s: f64) -> [f64; 3] {
    [f(v[0] * s), f(v[1] * s), f(v[2] * s)]
}

fn emit(game: &Q1EntityServices, kind: &str, detail: &str, token: Option<u64>, at: [f64; 3]) {
    game.host.emit(&Q1HostEvent {
        kind: kind.to_string(),
        detail: detail.to_string(),
        token,
        at,
    });
}

/// Rogue `finish`: no next-frame anchor, plasma starts at frame 0.
fn finish_rogue(
    game: &Q1EntityServices,
    actor: u64,
    state: &mut PackPlayerState,
    delay: f64,
    model: &str,
    repeating: bool,
) -> bool {
    let delay = weapon_attack_delay(delay);
    state.attack_finished = f(game.time + delay);
    state.next_weapon_frame = f(game.time + if repeating { 0.1 } else { delay });
    state.continuous_firing = repeating;
    state.weapon_frame = if repeating {
        (state.weapon_frame % 8) + 1
    } else if state.weapon == "rogue:plasma" {
        0
    } else {
        1
    };
    state.weapon_animation_at = if repeating || state.weapon == "rogue:plasma" {
        -1.0
    } else {
        game.time
    };
    state.weapon_animation_base = 1;
    state.hostile_until = f(game.time + 1.0);
    let body = game
        .entity(actor)
        .map(|e| e.origin)
        .unwrap_or([0.0, 0.0, 0.0]);
    emit(
        game,
        "weapon",
        &format!("{model}|{}|-2", state.weapon_frame),
        Some(actor),
        body,
    );
    true
}

fn missile(
    game: &mut Q1EntityServices,
    classname: &str,
    owner: u64,
    origin: [f64; 3],
    velocity: [f64; 3],
    model: &str,
) -> u64 {
    let entity = game.create(classname, None, None);
    let (pitch, yaw, roll) = velocity_angles((velocity[0], velocity[1], velocity[2]));
    if let Some(a) = game.entity_mut(entity) {
        a.owner = Some(owner);
        a.solid = "bbox".to_string();
        a.movement = "flymissile".to_string();
        a.model = model.to_string();
        a.origin = origin;
        a.velocity = velocity;
        a.angles = [pitch, yaw, roll];
        a.bounds_min = [0.0, 0.0, 0.0];
        a.bounds_max = [0.0, 0.0, 0.0];
    }
    entity
}

// --- Lava nailgun ---

/// `launchRogueLavaSpike`.
pub fn launch_rogue_lava_spike(
    game: &mut Q1EntityServices,
    owner: u64,
    origin: [f64; 3],
    direction: [f64; 3],
    powered: bool,
) -> u64 {
    let entity = missile(
        game,
        "lava_spike",
        owner,
        origin,
        vscale(direction, 1000.0),
        "progs/lspike.mdl",
    );
    if let Some(a) = game.entity_mut(entity) {
        a.count = if powered { 1.0 } else { 0.0 };
        a.projectile_weapon = Some(
            (if powered {
                "rogue:lava-supernailgun"
            } else {
                "rogue:lava-nailgun"
            })
            .to_string(),
        );
        a.touch = Some("rogue:lava-touch".to_string());
    }
    game.schedule(entity, 6.0, "SUB_Remove");
    entity
}

/// `fireRogueLava`.
pub fn fire_rogue_lava(
    game: &mut Q1EntityServices,
    players: &mut MissionPackPlayers,
    actor: u64,
    state: &mut PackPlayerState,
) -> bool {
    let nails = players.count("rogue:ammo/lava-nails");
    let powered = crate::q1_rogue_weapons::lava_powered(&state.weapon, nails);
    if nails < 1 {
        let body = game
            .entity(actor)
            .map(|e| e.origin)
            .unwrap_or([0.0, 0.0, 0.0]);
        emit(game, "message", "$qc_out_lava_nails", Some(actor), body);
        return false;
    }
    if !players.consume(
        "rogue:ammo/lava-nails",
        crate::q1_rogue_weapons::lava_ammo_cost(powered),
    ) {
        return false;
    }
    let Some(body) = game.entity(actor).map(|e| e.origin) else {
        return false;
    };
    let (forward, right, _) = basis(state.view_angles);
    let offset = [0.0, 0.0, 16.0];
    let side = if powered { 0.0 } else { state.nail_side * 4.0 };
    let origin = vadd(vadd(body, offset), vscale(right, side));
    emit(
        game,
        "sound",
        if powered {
            "weapons/spike2.wav"
        } else {
            "weapons/rocket1i.wav"
        },
        Some(actor),
        origin,
    );
    launch_rogue_lava_spike(game, actor, origin, forward, powered);
    state.nail_side *= -1.0;
    if let Some(a) = game.entity_mut(actor) {
        a.fields
            .insert("rogue:lava_gun_fired".to_string(), "1".to_string());
    }
    let model = if state.weapon == "rogue:lava-supernailgun" {
        "progs/v_lava2.mdl"
    } else {
        "progs/v_lava.mdl"
    };
    finish_rogue(game, actor, state, 0.2, model, true)
}

/// Rogue `W_WeaponFrame` (`quakec_rogue/weapons.qc:1717-1725`): play
/// `"lavagun/snail.wav"` on `CHAN_WEAPON` when lava nailgun firing stops.
pub fn rogue_weapon_frame_end_lava(game: &mut Q1EntityServices, actor: u64, firing: bool) {
    if firing {
        return;
    }
    let was_firing = game
        .entity(actor)
        .map(|e| e.number("rogue:lava_gun_fired") != 0.0)
        .unwrap_or(false);
    if !was_firing {
        return;
    }
    if let Some(a) = game.entity_mut(actor) {
        a.fields
            .insert("rogue:lava_gun_fired".to_string(), "0".to_string());
    }
    let at = game
        .entity(actor)
        .map(|e| e.origin)
        .unwrap_or([0.0, 0.0, 0.0]);
    emit(game, "sound", "lavagun/snail.wav", Some(actor), at);
}

fn lava_touch(game: &mut Q1EntityServices, entity: u64, other: u64) -> Result<(), String> {
    let owner = game.entity(entity).and_then(|e| e.owner);
    if owner == Some(other) || game.entity(other).map(|e| e.solid.as_str()) == Some("trigger") {
        return Ok(());
    }
    // Sky removal is a contents seam remainder.
    let _origin = game
        .entity(entity)
        .map(|e| e.origin)
        .unwrap_or([0.0, 0.0, 0.0]);
    let powered = game.entity(entity).map(|e| e.count == 1.0).unwrap_or(false);
    if game.host.health_of(other) != 0.0 && game.classname(other) != "monster_lava_man" {
        let player = game.host.is_player(other);
        let damage = crate::q1_rogue_weapons::lava_nail_damage(powered, player);
        let weapon = game
            .entity(entity)
            .and_then(|e| e.projectile_weapon.clone())
            .unwrap_or_else(|| "rogue:lava-nailgun".to_string());
        if player {
            let (old_points, old_absorption) = game.armor(other);
            if powered {
                // `superlavaspike_touch`: halve armortype during T_Damage, restore if armor survives.
                game.set_armor(other, old_points, f(old_absorption * 0.5));
                let res = game.damage(other, entity, owner, damage, &weapon);
                let (new_points, new_absorption) = game.armor(other);
                if new_absorption != 0.0 {
                    game.set_armor(other, new_points, old_absorption);
                }
                res?;
            } else {
                // `lavaspike_touch`: completely bypass player armor during T_Damage, then restore.
                game.set_armor(other, 0.0, 0.0);
                let res = game.damage(other, entity, owner, damage, &weapon);
                game.set_armor(other, old_points, old_absorption);
                res?;
            }
        } else {
            game.damage(other, entity, owner, damage, &weapon)?;
        }
    }
    game.remove(entity)
}

// --- Multi grenade ---

/// `launchRogueMultiGrenade`.
pub fn launch_rogue_multi_grenade(
    game: &mut Q1EntityServices,
    owner: u64,
    origin: [f64; 3],
    velocity: [f64; 3],
    angles: [f64; 3],
) -> u64 {
    let grenade = missile(
        game,
        "MultiGrenade",
        owner,
        origin,
        velocity,
        "progs/mervup.mdl",
    );
    if let Some(a) = game.entity_mut(grenade) {
        a.movement = "bounce".to_string();
        a.mangle = angles;
        a.angular_velocity = [300.0, 300.0, 300.0];
        a.projectile_weapon = Some("rogue:multi-grenade".to_string());
        a.touch = Some("rogue:multi-grenade-touch".to_string());
    }
    game.schedule(grenade, 1.0, "rogue:multi-grenade-split");
    grenade
}

/// `fireRogueMultiGrenade`.
pub fn fire_rogue_multi_grenade(
    game: &mut Q1EntityServices,
    players: &mut MissionPackPlayers,
    actor: u64,
    state: &mut PackPlayerState,
) -> bool {
    if !players.consume("rogue:ammo/multi-rockets", 1) {
        return false;
    }
    let Some(body) = game.entity(actor).map(|e| e.origin) else {
        return false;
    };
    let (forward, _, _) = basis(state.view_angles);
    let velocity = grenade_velocity(game, state.view_angles, forward);
    launch_rogue_multi_grenade(game, actor, body, velocity, [0.0, 0.0, 0.0]);
    emit(game, "sound", "weapons/grenade.wav", Some(actor), body);
    finish_rogue(game, actor, state, 0.6, "progs/v_multi.mdl", false)
}

fn grenade_explode(game: &mut Q1EntityServices, grenade: u64, mini: bool) -> Result<(), String> {
    let owner = game.entity(grenade).and_then(|e| e.owner);
    let player = owner.map(|o| game.host.is_player(o)).unwrap_or(false);
    let damage = crate::q1_rogue_weapons::mini_grenade_damage(player, mini);
    game.radius_damage(grenade, owner, damage, None, "rogue:multi-grenade")?;
    let origin = game
        .entity(grenade)
        .map(|e| e.origin)
        .unwrap_or([0.0, 0.0, 0.0]);
    emit(game, "effect", "explosion", Some(grenade), origin);
    // spriteExplosion spawn is a host/media seam remainder.
    game.remove(grenade)
}

fn split_grenade(game: &mut Q1EntityServices, grenade: u64) -> Result<(), String> {
    let Some(owner) = game.entity(grenade).and_then(|e| e.owner) else {
        return game.remove(grenade);
    };
    let origin = game
        .entity(grenade)
        .map(|e| e.origin)
        .unwrap_or([0.0, 0.0, 0.0]);
    let mangle = game
        .entity(grenade)
        .map(|e| e.mangle)
        .unwrap_or([0.0, 0.0, 0.0]);
    for offset in [0.0, 72.0, 144.0, 216.0, 288.0] {
        let angles = [mangle[0], mangle[1] + offset, mangle[2]];
        let (forward, right, up) = basis(angles);
        let mut velocity = vadd(vscale(forward, 100.0), vscale(up, 400.0));
        let (fwd_spread, right_spread, up_spread) = crate::q1_rogue_weapons::mini_grenade_spread(
            game.host.random(),
            game.host.random(),
            game.host.random(),
        );
        velocity = vadd(velocity, vscale(forward, fwd_spread));
        velocity = vadd(velocity, vscale(right, right_spread));
        velocity = vadd(velocity, vscale(up, up_spread));
        let mini = missile(
            game,
            "MiniGrenade",
            owner,
            origin,
            velocity,
            "progs/mervup.mdl",
        );
        if let Some(a) = game.entity_mut(mini) {
            a.movement = "bounce".to_string();
            a.mangle = angles;
            a.angular_velocity = [300.0, 300.0, 300.0];
            a.projectile_weapon = Some("rogue:multi-grenade".to_string());
            a.touch = Some("rogue:multi-grenade-touch".to_string());
        }
        game.schedule(
            mini,
            1.0 + (game.host.random() * 2.0 - 1.0) * 0.5,
            "rogue:mini-grenade-explode",
        );
    }
    game.remove(grenade)
}

fn multi_grenade_touch(
    game: &mut Q1EntityServices,
    grenade: u64,
    other: u64,
) -> Result<(), String> {
    let owner = game.entity(grenade).and_then(|e| e.owner);
    if owner == Some(other) {
        return Ok(());
    }
    let aimed = game.entity(other).map(|e| e.aimed_damage).unwrap_or(false);
    if aimed || game.host.is_player(other) {
        let mini = game.classname(grenade) == "MiniGrenade"
            || owner.is_none()
            || !owner.map(|o| game.host.is_player(o)).unwrap_or(false);
        return grenade_explode(game, grenade, mini);
    }
    let origin = game
        .entity(grenade)
        .map(|e| e.origin)
        .unwrap_or([0.0, 0.0, 0.0]);
    emit(game, "sound", "weapons/bounce.wav", Some(grenade), origin);
    let still = game
        .entity(grenade)
        .map(|e| vlen(e.velocity) == 0.0)
        .unwrap_or(false);
    if still {
        if let Some(a) = game.entity_mut(grenade) {
            a.angular_velocity = [0.0, 0.0, 0.0];
        }
    }
    Ok(())
}

// --- Multi rocket ---

fn explode_rocket(
    game: &mut Q1EntityServices,
    rocket: u64,
    direct: Option<u64>,
) -> Result<(), String> {
    if let Some(direct) = direct {
        if game.host.health_of(direct) != 0.0 {
            let halved = matches!(
                game.classname(direct).as_str(),
                "monster_shambler" | "monster_dragon"
            );
            let damage = crate::q1_rogue_weapons::multi_rocket_damage(game.host.random(), halved);
            let owner = game.entity(rocket).and_then(|e| e.owner);
            game.damage(direct, rocket, owner, damage, "rogue:multi-rocket")?;
        }
    }
    let owner = game.entity(rocket).and_then(|e| e.owner);
    game.radius_damage(rocket, owner, 75.0, direct, "rogue:multi-rocket")?;
    let (origin, velocity) = game
        .entity(rocket)
        .map(|e| (e.origin, e.velocity))
        .unwrap_or(([0.0, 0.0, 0.0], [0.0, 0.0, 0.0]));
    let back = vsub(origin, vscale(vnorm(velocity), 8.0));
    if let Some(a) = game.entity_mut(rocket) {
        a.origin = back;
    }
    let _ = back;
    emit(game, "effect", "explosion", Some(rocket), origin);
    // spriteExplosion spawn is a host/media seam remainder.
    game.remove(rocket)
}

/// `acquireRocket` (`HomingMissileAcquire` in `quakec_rogue/mult_wpn.qc`):
/// traces 1000u ahead along `mangle` (`traceline(..., FALSE, self)`); when
/// hitting a monster (`FL_MONSTER`), locks `rogue:enemy` and transitions into
/// `home_rocket`. Otherwise preserves velocity and reschedules in 0.2s.
fn acquire_rocket(game: &mut Q1EntityServices, rocket: u64) -> Result<(), String> {
    let delay = game.entity(rocket).map(|e| e.delay).unwrap_or(0.0);
    if delay < game.time {
        return explode_rocket(game, rocket, None);
    }
    let (origin, velocity, mangle, owner) = game
        .entity(rocket)
        .map(|e| (e.origin, e.velocity, e.mangle, e.owner))
        .unwrap_or(([0.0; 3], [0.0; 3], [0.0; 3], None));
    let (forward, _, _) = basis(mangle);
    let aim_end = vadd(origin, vscale(forward, 1000.0));
    let trace = game.trace(origin, aim_end, Some(rocket), true);
    if trace.fraction < 1.0 {
        if let Some(target) = trace.actor {
            let is_monster = game
                .entity(target)
                .map(|e| (e.movement_flags & 32) != 0 || e.is_monster())
                .unwrap_or(false);
            if is_monster && Some(target) != owner {
                set_mission_ref(game, rocket, "rogue:enemy", target);
                return home_rocket(game, rocket);
            }
        }
    }
    let (pitch, yaw, roll) = velocity_angles((velocity[0], velocity[1], velocity[2]));
    if let Some(a) = game.entity_mut(rocket) {
        a.mangle = [pitch, yaw, roll];
        a.angles = [pitch, yaw, roll];
    }
    game.schedule(rocket, 0.2, "rogue:rocket-acquire");
    Ok(())
}

fn home_rocket(game: &mut Q1EntityServices, rocket: u64) -> Result<(), String> {
    let target = mission_ref(game, rocket, "rogue:enemy");
    let Some(target) = target else {
        return game.remove(rocket);
    };
    if game.host.health_of(target) < 1.0 {
        return game.remove(rocket);
    }
    let from = game
        .entity(rocket)
        .map(|e| e.origin)
        .unwrap_or([0.0, 0.0, 0.0]);
    let to = game.entity(target).map(|e| e.origin).unwrap_or(from);
    move_missile(game, rocket, vscale(vnorm(vsub(to, from)), 1000.0));
    game.schedule(rocket, 0.1, "rogue:rocket-home");
    Ok(())
}

fn rocket_touch(game: &mut Q1EntityServices, rocket: u64, other: u64) -> Result<(), String> {
    let owner = game.entity(rocket).and_then(|e| e.owner);
    if owner == Some(other) {
        return Ok(());
    }
    // Sky removal is a contents seam remainder.
    explode_rocket(game, rocket, Some(other))
}

/// `fireRogueMultiRocket`: four staggered rockets; multiplayer rockets
/// aim each shot, single-player rockets fan with `right * offset * 8`.
/// The single-player forward trace that pre-seeds homing is a trace seam
/// (all rockets enter the acquire think).
pub fn fire_rogue_multi_rocket(
    game: &mut Q1EntityServices,
    players: &mut MissionPackPlayers,
    actor: u64,
    state: &mut PackPlayerState,
) -> bool {
    if !players.consume("rogue:ammo/multi-rockets", 1) {
        return false;
    }
    let Some(body) = game.entity(actor).map(|e| e.origin) else {
        return false;
    };
    let multiplayer = game.coop || game.deathmatch != 0;
    let shots: [(f64, i32); 4] = [(-10.0, 2), (-5.0, 3), (5.0, 0), (10.0, 1)];
    for (offset, frame) in shots {
        let angles = [
            state.view_angles[0],
            state.view_angles[1] + offset * crate::q1_rogue_weapons::MULTI_YAW_FACTOR,
            state.view_angles[2],
        ];
        let (forward, right, _) = basis(if multiplayer {
            angles
        } else {
            state.view_angles
        });
        let origin = vadd(vadd(body, vscale(forward, 8.0)), [0.0, 0.0, 16.0]);
        let velocity = if multiplayer {
            vscale(forward, 1000.0)
        } else {
            vsub(
                vscale(forward, 1000.0),
                vscale(
                    right,
                    offset * crate::q1_rogue_weapons::MULTI_VELOCITY_FACTOR,
                ),
            )
        };
        let rocket = missile(
            game,
            "MultiRocket",
            actor,
            origin,
            velocity,
            if multiplayer {
                "progs/rockup_d.mdl"
            } else {
                "progs/rockup.mdl"
            },
        );
        let now = game.time;
        if let Some(a) = game.entity_mut(rocket) {
            a.projectile_weapon = Some("rogue:multi-rocket".to_string());
            a.frame = frame;
            a.delay = f(now + 4.0);
            a.mangle = state.view_angles;
            a.touch = Some("rogue:rocket-touch".to_string());
        }
        if multiplayer {
            game.schedule(rocket, 4.0, "rogue:rocket-explode");
        } else {
            let aim_end = vadd(origin, velocity);
            let trace = game.trace(origin, aim_end, Some(actor), true);
            let pre_target = if trace.fraction < 1.0 {
                trace.actor.filter(|&target| {
                    target != rocket
                        && game
                            .entity(target)
                            .map(|e| (e.movement_flags & 32) != 0 || e.is_monster())
                            .unwrap_or(false)
                })
            } else {
                None
            };
            if let Some(target) = pre_target {
                set_mission_ref(game, rocket, "rogue:enemy", target);
                game.schedule(rocket, 0.1, "rogue:rocket-home");
            } else {
                game.schedule(rocket, 0.1, "rogue:rocket-acquire");
            }
        }
    }
    emit(game, "sound", "weapons/sgun1.wav", Some(actor), body);
    finish_rogue(game, actor, state, 0.8, "progs/v_multi2.mdl", false)
}

// --- Plasma ---

/// `launchRoguePlasma`: slow initial velocity, charged at 0.1s.
pub fn launch_rogue_plasma(
    game: &mut Q1EntityServices,
    owner: u64,
    origin: [f64; 3],
    direction: [f64; 3],
) -> u64 {
    let plasma = missile(
        game,
        "plasma",
        owner,
        origin,
        vscale(direction, 0.01),
        "progs/plasma.mdl",
    );
    let single_player = !game.coop && game.deathmatch == 0;
    if let Some(a) = game.entity_mut(plasma) {
        a.angular_velocity = [300.0, 300.0, 300.0];
        a.projectile_weapon = Some("rogue:plasma".to_string());
        if single_player {
            a.effects = 4;
        }
        a.touch = Some("rogue:plasma-touch".to_string());
    }
    emit(game, "sound", "plasma/flight.wav", Some(plasma), origin);
    game.schedule(plasma, 0.1, "rogue:plasma-launch");
    plasma
}

/// `fireRoguePlasma`: underwater discharge consumes all plasma ammo.
pub fn fire_rogue_plasma(
    game: &mut Q1EntityServices,
    players: &mut MissionPackPlayers,
    actor: u64,
    state: &mut PackPlayerState,
) -> bool {
    let ammo = players.count("rogue:ammo/plasma");
    if ammo < 1 {
        return false;
    }
    if state.water_level > 1 {
        let _ = players.consume("rogue:ammo/plasma", ammo);
        // Radius damage sink fails closed without a wired host; the
        // discharge amount matches `plasma_discharge(ammo)`.
        let _ = game.radius_damage(
            actor,
            Some(actor),
            crate::q1_rogue_weapons::plasma_discharge(ammo as f64),
            None,
            "rogue:plasma",
        );
    } else {
        let Some(body) = game.entity(actor).map(|e| e.origin) else {
            return false;
        };
        let _ = players.consume("rogue:ammo/plasma", 1);
        let (forward, _, _) = basis(state.view_angles);
        let origin = vadd(vadd(body, vscale(forward, 24.0)), [0.0, 0.0, 16.0]);
        launch_rogue_plasma(game, actor, origin, forward);
        emit(game, "sound", "plasma/fire.wav", Some(actor), origin);
    }
    finish_rogue(game, actor, state, 1.0, "progs/v_plasma.mdl", false)
}

fn plasma_touch(game: &mut Q1EntityServices, plasma: u64, other: u64) -> Result<(), String> {
    let owner = game.entity(plasma).and_then(|e| e.owner);
    if owner == Some(other) {
        return Ok(());
    }
    // Sky removal is a contents seam remainder.
    let origin = game
        .entity(plasma)
        .map(|e| e.origin)
        .unwrap_or([0.0, 0.0, 0.0]);
    let damage = crate::q1_rogue_weapons::plasma_damage(
        game.host.random(),
        game.classname(other) == "monster_shambler",
    );
    emit(game, "sound", "plasma/explode.wav", Some(plasma), origin);
    if game.host.health_of(other) != 0.0 {
        game.damage(other, plasma, owner, damage, "rogue:plasma")?;
    }
    game.radius_damage(
        plasma,
        owner,
        crate::q1_rogue_weapons::PLASMA_RADIUS_DAMAGE as f64,
        Some(other),
        "rogue:plasma",
    )?;
    // Beam scan (`PlasmaGroundOut` in `quakec_rogue/mult_wpn.qc`): up to 5
    // visible targets within 320u verified by `traceline(..., TRUE, world)`.
    let mut count = 0;
    for token in game.entities.iter().map(|e| e.token).collect::<Vec<_>>() {
        if count >= 5 {
            break;
        }
        if Some(token) == owner || token == plasma {
            continue;
        }
        let Some(e) = game.entity(token) else {
            continue;
        };
        if !(game.host.is_player(token) || (e.movement_flags & 32) != 0 || e.is_monster()) {
            continue;
        }
        let target_origin = e.origin;
        let center = vadd(
            target_origin,
            vscale(
                [
                    e.bounds_min[0] + e.bounds_max[0],
                    e.bounds_min[1] + e.bounds_max[1],
                    e.bounds_min[2] + e.bounds_max[2],
                ],
                0.5,
            ),
        );
        if vlen(vsub(center, origin)) > crate::q1_rogue_weapons::PLASMA_BEAM_RANGE {
            continue;
        }
        let los = game.trace(origin, target_origin, Some(plasma), false);
        if los.fraction != 1.0 && los.actor != Some(token) {
            continue;
        }
        emit(game, "beam", "lightning2", Some(token), target_origin);
        emit(game, "sound", "weapons/lhit.wav", Some(plasma), origin);
        game.damage(
            token,
            plasma,
            owner,
            crate::q1_rogue_weapons::PLASMA_WALL_DAMAGE as f64,
            "rogue:plasma",
        )?;
        count += 1;
    }
    game.remove(plasma)
}

fn plasma_launch(game: &mut Q1EntityServices, plasma: u64) -> Result<(), String> {
    let velocity = game
        .entity(plasma)
        .map(|e| e.velocity)
        .unwrap_or([0.0, 0.0, 0.0]);
    move_missile(game, plasma, vscale(vnorm(velocity), 1250.0));
    game.schedule(plasma, 5.0, "SUB_Remove");
    Ok(())
}

// --- Registration (`registerRogueWeaponCallbacks`) ---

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

pub fn register_rogue_weapon_callbacks(game: &mut Q1EntityServices) -> Result<(), String> {
    let mut lava = Q1CallbackHandlers::none();
    lava.touch = Some(Arc::new(|game, token, other, _normal| {
        lava_touch(game, token, other)
    }));
    register_named(game, "rogue:lava-touch", lava)?;
    let mut grenade = Q1CallbackHandlers::none();
    grenade.touch = Some(Arc::new(|game, token, other, _normal| {
        multi_grenade_touch(game, token, other)
    }));
    register_named(game, "rogue:multi-grenade-touch", grenade)?;
    let mut split = Q1CallbackHandlers::none();
    split.action = Some(Arc::new(split_grenade));
    register_named(game, "rogue:multi-grenade-split", split)?;
    let mut mini = Q1CallbackHandlers::none();
    mini.action = Some(Arc::new(|game, token| grenade_explode(game, token, true)));
    register_named(game, "rogue:mini-grenade-explode", mini)?;
    let mut rocket = Q1CallbackHandlers::none();
    rocket.action = Some(Arc::new(|game, token| explode_rocket(game, token, None)));
    register_named(game, "rogue:rocket-explode", rocket)?;
    let mut acquire = Q1CallbackHandlers::none();
    acquire.action = Some(Arc::new(acquire_rocket));
    register_named(game, "rogue:rocket-acquire", acquire)?;
    let mut home = Q1CallbackHandlers::none();
    home.action = Some(Arc::new(home_rocket));
    register_named(game, "rogue:rocket-home", home)?;
    let mut rocket_touch_handlers = Q1CallbackHandlers::none();
    rocket_touch_handlers.touch = Some(Arc::new(|game, token, other, _normal| {
        rocket_touch(game, token, other)
    }));
    register_named(game, "rogue:rocket-touch", rocket_touch_handlers)?;
    let mut plasma = Q1CallbackHandlers::none();
    plasma.touch = Some(Arc::new(|game, token, other, _normal| {
        plasma_touch(game, token, other)
    }));
    register_named(game, "rogue:plasma-touch", plasma)?;
    let mut charge = Q1CallbackHandlers::none();
    charge.action = Some(Arc::new(plasma_launch));
    register_named(game, "rogue:plasma-launch", charge)?;
    Ok(())
}

/// One-call composition for the whole Rogue weapon set.
pub fn register_rogue_weapons(game: &mut Q1EntityServices) -> Result<(), String> {
    register_rogue_weapon_callbacks(game)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::q1_entity_services::Q1FoundationHost;
    use std::collections::HashMap;
    use std::sync::Mutex;

    struct RogueTestHost {
        players: Vec<u64>,
        healths: Mutex<HashMap<u64, f64>>,
        damages: Mutex<Vec<(u64, f64, String)>>,
    }

    impl RogueTestHost {
        fn new(players: Vec<u64>, healths: Vec<(u64, f64)>) -> Self {
            Self {
                players,
                healths: Mutex::new(healths.into_iter().collect()),
                damages: Mutex::new(Vec::new()),
            }
        }
    }

    impl Q1FoundationHost for RogueTestHost {
        fn is_player(&self, token: u64) -> bool {
            self.players.contains(&token)
        }

        fn health_of(&self, token: u64) -> f64 {
            *self.healths.lock().unwrap().get(&token).unwrap_or(&0.0)
        }

        fn visible(&self, _from: [f64; 3], _to: [f64; 3]) -> bool {
            true
        }

        fn damage(
            &self,
            target: u64,
            _inflictor: u64,
            _attacker: Option<u64>,
            amount: f64,
            death_type: &str,
        ) -> Result<(), String> {
            self.damages
                .lock()
                .unwrap()
                .push((target, amount, death_type.to_string()));
            Ok(())
        }
    }

    #[test]
    fn acquire_rocket_locks_visible_monster_and_rejects_wall_occluded_target() {
        let host = Arc::new(RogueTestHost::new(vec![1], vec![(1, 100.0), (2, 200.0)]));
        let mut game = Q1EntityServices::with_host(host);
        register_rogue_weapon_callbacks(&mut game).expect("callbacks");

        let player = game.create("player", None, None);
        let monster = game.create("monster_ogre", None, None);
        if let Some(m) = game.entity_mut(monster) {
            m.origin = [400.0, 0.0, 24.0];
            m.bounds_min = [-32.0, -32.0, -24.0];
            m.bounds_max = [32.0, 32.0, 64.0];
            m.solid = "slidebox".to_string();
            m.movement_flags = 32;
        }
        let wall = game.create("func_wall", None, None);
        if let Some(w) = game.entity_mut(wall) {
            w.solid = "bsp".to_string();
            w.bounds_min = [180.0, -64.0, -64.0];
            w.bounds_max = [200.0, 64.0, 128.0];
        }

        let rocket = missile(
            &mut game,
            "MultiRocket",
            player,
            [0.0, 0.0, 24.0],
            [1000.0, 0.0, 0.0],
            "progs/rockup.mdl",
        );
        if let Some(r) = game.entity_mut(rocket) {
            r.delay = 4.0;
            r.mangle = [0.0, 0.0, 0.0];
        }

        // Wall blocks forward 1000u trace -> must not acquire.
        acquire_rocket(&mut game, rocket).expect("blocked acquire");
        assert_eq!(mission_ref(&game, rocket, "rogue:enemy"), None);

        // Remove wall -> acquires monster and locks onto it.
        game.remove(wall).expect("remove wall");
        acquire_rocket(&mut game, rocket).expect("clear acquire");
        assert_eq!(mission_ref(&game, rocket, "rogue:enemy"), Some(monster));
        let vel = game.entity(rocket).map(|e| e.velocity).unwrap_or([0.0; 3]);
        assert!((vel[0] - 1000.0).abs() < 1e-2);
    }

    #[test]
    fn plasma_touch_ground_out_respects_los() {
        let host = Arc::new(RogueTestHost::new(
            vec![1],
            vec![(1, 100.0), (2, 200.0), (3, 200.0)],
        ));
        let mut game = Q1EntityServices::with_host(host.clone());
        register_rogue_weapon_callbacks(&mut game).expect("callbacks");

        let player = game.create("player", None, None);
        let visible = game.create("monster_knight", None, None);
        if let Some(m) = game.entity_mut(visible) {
            m.origin = [120.0, 0.0, 0.0];
            m.bounds_min = [-16.0, -16.0, -24.0];
            m.bounds_max = [16.0, 16.0, 40.0];
            m.solid = "slidebox".to_string();
            m.movement_flags = 32;
        }
        let occluded = game.create("monster_knight", None, None);
        if let Some(m) = game.entity_mut(occluded) {
            m.origin = [-120.0, 0.0, 0.0];
            m.bounds_min = [-16.0, -16.0, -24.0];
            m.bounds_max = [16.0, 16.0, 40.0];
            m.solid = "slidebox".to_string();
            m.movement_flags = 32;
        }
        let wall = game.create("func_wall", None, None);
        if let Some(w) = game.entity_mut(wall) {
            w.solid = "bsp".to_string();
            w.bounds_min = [-70.0, -64.0, -64.0];
            w.bounds_max = [-50.0, 64.0, 64.0];
        }
        let world_surface = game.create("worldspawn", None, None);
        let plasma = launch_rogue_plasma(&mut game, player, [0.0, 0.0, 0.0], [1.0, 0.0, 0.0]);

        plasma_touch(&mut game, plasma, world_surface).expect("plasma touch");

        let damages = host.damages.lock().unwrap().clone();
        assert!(damages
            .iter()
            .any(|(t, dmg, _)| *t == visible && *dmg == 50.0));
        assert!(
            !damages.iter().any(|(t, _, _)| *t == occluded),
            "occluded monster behind wall must not take plasma ground-out damage"
        );
    }
}

#[cfg(test)]
mod parity_tests {
    use super::*;
    use crate::q1_entity_services::Q1FoundationHost;
    use std::sync::Mutex;

    struct LavaArmorHost {
        events: Mutex<Vec<Q1HostEvent>>,
    }
    impl Q1FoundationHost for LavaArmorHost {
        fn is_player(&self, token: u64) -> bool {
            token == 2
        }
        fn health_of(&self, _: u64) -> f64 {
            100.0
        }
        fn emit(&self, ev: &Q1HostEvent) {
            self.events.lock().unwrap().push(ev.clone());
        }
        fn damage(&self, _: u64, _: u64, _: Option<u64>, _: f64, _: &str) -> Result<(), String> {
            Ok(())
        }
    }

    #[test]
    fn rogue_lava_nailgun_plays_snail_wav_on_stop_and_restores_player_armor() {
        let host = Arc::new(LavaArmorHost {
            events: Mutex::new(Vec::new()),
        });
        let mut game = Q1EntityServices::with_host(host.clone());
        register_rogue_weapon_callbacks(&mut game).unwrap();
        let shooter = game.create("player", None, None);
        let victim = game.create("player", None, None);
        assert_eq!(victim, 2);
        game.set_armor(victim, 100.0, 0.8);

        let mut players = MissionPackPlayers::new("rogue");
        players.give("rogue:ammo/lava-nails", 20);
        let mut state = PackPlayerState::new("rogue:lava-nailgun");
        assert!(fire_rogue_lava(
            &mut game,
            &mut players,
            shooter,
            &mut state
        ));
        rogue_weapon_frame_end_lava(&mut game, shooter, false);
        assert!(host
            .events
            .lock()
            .unwrap()
            .iter()
            .any(|e| e.kind == "sound" && e.detail == "lavagun/snail.wav"));

        let spike = launch_rogue_lava_spike(&mut game, shooter, [0.0; 3], [1.0, 0.0, 0.0], false);
        game.dispatch_touch(spike, victim, None).unwrap();
        // Armor preserved after lava_spike bypass.
        let (pts, abs) = game.armor(victim);
        assert_eq!(pts, 100.0);
        assert!((abs - 0.8).abs() < 1e-6);

        let super_spike =
            launch_rogue_lava_spike(&mut game, shooter, [0.0; 3], [1.0, 0.0, 0.0], true);
        game.dispatch_touch(super_spike, victim, None).unwrap();
        let (pts2, abs2) = game.armor(victim);
        assert_eq!(pts2, 100.0);
        assert!((abs2 - 0.8).abs() < 1e-6);
    }
}
