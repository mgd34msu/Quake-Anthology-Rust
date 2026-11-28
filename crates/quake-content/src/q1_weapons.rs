// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 weapon constants and live host-loop behavior. Port of the pure tables in
//! `src/content/q1/foundation/weapons.ts` (weapons.qc).

use std::sync::Arc;

use crate::q1_callbacks::Q1CallbackHandlers;
use crate::q1_entity_services::{Q1EntityServices, Q1HostEvent};

/// View model for a base weapon.
pub fn q1_weapon_model(weapon: &str) -> Option<&'static str> {
    Some(match weapon {
        "axe" => "progs/v_axe.mdl",
        "shotgun" => "progs/v_shot.mdl",
        "supershotgun" => "progs/v_shot2.mdl",
        "nailgun" => "progs/v_nail.mdl",
        "supernailgun" => "progs/v_nail2.mdl",
        "grenadelauncher" => "progs/v_rock.mdl",
        "rocketlauncher" => "progs/v_rock2.mdl",
        "lightning" => "progs/v_light.mdl",
        _ => return None,
    })
}

/// Default best-weapon order.
pub const BEST_WEAPON_ORDER: [&str; 6] = [
    "lightning",
    "supernailgun",
    "supershotgun",
    "nailgun",
    "shotgun",
    "axe",
];

/// Bullet source: forward 10 from origin, height fraction 0.7 of the bounds.
pub const BULLET_FORWARD: f64 = 10.0;
pub const BULLET_HEIGHT_FRACTION: f64 = 0.7;
pub const BULLET_RANGE: f64 = 2048.0;
/// Bullet damage per pellet.
pub const BULLET_DAMAGE: i32 = 4;

/// Projectile view model by kind.
pub fn projectile_model(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "rocket" => "progs/missile.mdl",
        "grenade" => "progs/grenade.mdl",
        "superspike" => "progs/s_spike.mdl",
        "spike" => "progs/spike.mdl",
        _ => return None,
    })
}

/// Projectile self-destruct delay (seconds): grenade fix 0.05, grenade 2.5,
/// rocket 5, spikes 6.
pub fn projectile_delay(kind: &str, grenade_fix: bool) -> f64 {
    if kind == "grenade" && grenade_fix {
        0.05
    } else {
        match kind {
            "grenade" => 2.5,
            "rocket" => 5.0,
            _ => 6.0,
        }
    }
}

/// Projectile pitch from velocity (view convention, negative looking up).
pub fn projectile_pitch(velocity: [f64; 3]) -> f64 {
    -velocity[2].atan2((velocity[0] * velocity[0] + velocity[1] * velocity[1]).sqrt()) * 180.0
        / std::f64::consts::PI
}

/// Nail kinds use the spike model; rockets a missile.
pub fn projectile_entity(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "rocket" => "missile",
        "spike" | "superspike" => "spike",
        "grenade" => "grenade",
        _ => return None,
    })
}

// ---------------------------------------------------------------------------
// Live host-loop behavior (`src/content/q1/foundation/weapons.ts`).
// ---------------------------------------------------------------------------

fn f(x: f64) -> f64 {
    crate::q1_entity::f(x)
}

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
    let l = vlen(a);
    if l == 0.0 {
        [0.0, 0.0, 0.0]
    } else {
        vscale(a, f(1.0 / l))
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

fn sound_at(game: &Q1EntityServices, token: u64, path: &str) {
    let at = game
        .entity(token)
        .map(|e| e.origin)
        .unwrap_or([0.0, 0.0, 0.0]);
    emit(game, "sound", path, Some(token), at);
}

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

/// `isQ1BaseWeapon` (`types.ts`): base weapon check via view model.
pub fn is_q1_base_weapon(weapon: &str) -> bool {
    q1_weapon_model(weapon).is_some()
}

/// `weaponModel` (`types.ts` via `weapons.ts` `weaponModel`): alias for
/// [`q1_weapon_model`] preserving the TS name for callers.
pub fn weapon_model(weapon: &str) -> Option<&'static str> {
    q1_weapon_model(weapon)
}

/// `bestWeapon` (`weapons.ts`): fallback order loop over `weaponAvailable`.
/// Rust uses `Q1EntityServices::choose_best` which implements the same
/// order and ammo gates; this wrapper preserves the TS name.
pub fn best_weapon(game: &Q1EntityServices, actor: u64) -> String {
    game.choose_best(actor)
}

/// `aim` (`weapons.ts` + `world/gameplay/q1-aim.ts` `aimQ1`): preserve
/// horizontal aim and correct height toward a visible DAMAGE_AIM target.
pub fn aim(game: &Q1EntityServices, actor: u64, forward: [f64; 3]) -> [f64; 3] {
    let Some(entity) = game.entity(actor) else {
        return forward;
    };
    let origin = entity.origin;
    let start = [f(origin[0]), f(origin[1]), f(origin[2] + 20.0)];
    let end = vadd(start, vscale(forward, 2048.0));
    let straight = game.trace(start, end, Some(actor), true);
    let eligible = |target: u64| -> bool {
        if target == actor {
            return false;
        }
        let Some(ent) = game.entity(target) else {
            return false;
        };
        if !(ent.aimed_damage || game.host.is_player(target)) {
            return false;
        }
        if !game.can_take_damage(target) {
            return false;
        }
        // Teamplay gate: same-team targets are ineligible.
        if game.deathmatch != 0 {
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

/// `projectile` (`weapons.ts` internal): create a projectile entity with
/// orientation along its velocity, movement, touch and self-destruct.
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
        "superspike" if game.edition_rerelease => "super_spike",
        _ => "spike",
    };
    let token = game.create(classname, None, None);
    let model = projectile_model(kind).unwrap_or("progs/spike.mdl");
    let pitch = projectile_pitch(velocity);
    let yaw = crate::q1_types::yaw_for(velocity);
    let weapon_for_proj = owner
        .and_then(|o| game.entity(o))
        .map(|e| {
            let w = e.text("weapon");
            if w.is_empty() {
                String::new()
            } else {
                w
            }
        })
        .unwrap_or_default();
    if let Some(actor) = game.entity_mut(token) {
        actor.projectile = Some(kind.to_string());
        actor.projectile_weapon = if weapon_for_proj.is_empty() {
            None
        } else {
            Some(weapon_for_proj)
        };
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
    game.link(token);
    // Self-destruct scheduling mirrors `weapons.ts` `projectile`.
    // `sourceGrenadeFix` is host-bound; the foundation default is off, so
    // grenades schedule `GrenadeExplode` at 2.5 s (MG programs arm
    // `GrenadeThink` via the addon context).
    let (delay, action) = if kind == "grenade" {
        (crate::q1_weapons2::GRENADE_FUSE, "GrenadeExplode")
    } else if kind == "rocket" {
        (crate::q1_weapons2::ROCKET_FUSE, "SUB_Remove")
    } else {
        (crate::q1_weapons2::SPIKE_FUSE, "SUB_Remove")
    };
    game.schedule(token, delay, action);
    // `launchProjectileBehavior` is a host remainder (`host.weaponBehavior`).
    // Wiring to `quake-world` provides the per-frame behavior hook.
    Ok(token)
}

/// `explode` (`weapons.ts` internal): rocket direct + radius damage.
fn explode_impl(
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
    if let Some(o) = owner {
        emit(game, "weapon-impact", "", Some(o), origin);
    }
    if rocket {
        if let Some(target) = direct {
            let health = game.health(target);
            if health != 0.0 {
                let shambler = game.classname(target) == "monster_shambler"
                    || game.classname(target) == "monster_super_shambler";
                let amount = crate::q1_weapons2::rocket_direct(game.host.random(), shambler);
                let death = game
                    .entity(token)
                    .and_then(|e| e.projectile_weapon.clone())
                    .unwrap_or_default();
                game.damage(target, token, owner, amount, &death)?;
            }
        }
    }
    let death_type = game
        .entity(token)
        .and_then(|e| e.projectile_weapon.clone())
        .unwrap_or_default();
    game.radius_damage(
        token,
        owner,
        crate::q1_weapons2::EXPLOSION_DAMAGE as f64,
        direct,
        &death_type,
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
    // `BecomeExplosion` removes the missile after `TE_EXPLOSION`.
    game.remove(token)
}

/// `fireBullets` (`weapons.ts`): multi-pellet hitscan with pending-target
/// flush matching `MultiDamage`. Absmin carries one unit of padding.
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
        // `weaponImpact` for wall/actor hits that are not triggers.
        // `sky` is host-bound (`host.contents`); the foundation trace over
        // actor hulls omits it, so the check collapses to solid/trigger.
        if trace.actor.is_none()
            || game.entity(trace.actor.unwrap()).map(|e| e.solid.as_str()) != Some("trigger")
        {
            emit(game, "weapon-impact", "", Some(shooter), trace.end);
        }
        if let Some(target) = trace.actor {
            let mg1_boss_wall = game.is_mg1() && game.classname(target) == "monster_boss";
            if game.can_take_damage(target) && !mg1_boss_wall {
                emit(
                    game,
                    "effect",
                    "blood",
                    Some(target),
                    vsub(trace.end, vscale(ray, crate::q1_weapons2::EFFECT_OFFSET)),
                );
                if pending != Some(target) {
                    // `MultiDamage` flushes only for a live pending
                    // target (`host.actors.isLive` in `weapons.ts`).
                    if let Some(p) = pending {
                        if game.is_live(p) {
                            game.damage(p, shooter, Some(shooter), total, weapon)?;
                        }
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
        if !holed {
            // `sourceBulletHole` is hipnotic-order; the foundation emits
            // `bullet-hole` for the world-hit equivalent.
            let world_is_target = trace
                .actor
                .map(|a| game.world_token == Some(a))
                .unwrap_or(false);
            if trace.actor.is_none() || world_is_target {
                holed = true;
                emit(game, "bullet-hole", "", Some(shooter), trace.end);
            }
        }
    }
    if let Some(p) = pending {
        if game.is_live(p) {
            game.damage(p, shooter, Some(shooter), total, weapon)?;
        }
    }
    Ok(())
}

/// `lightning` (`weapons.ts` internal): underwater discharge or 3-offset beam.
fn lightning_live(game: &mut Q1EntityServices, player: u64) -> Result<(), String> {
    let Some(entity) = game.entity(player).cloned() else {
        return Ok(());
    };
    let cells = crate::q1_spawns2::inv_count(game, player, "q1:ammo/cells");
    if entity.water_level > 1 {
        // Underwater discharge: `35 * cells` radius damage.
        emit(game, "weapon-impact", "", Some(player), entity.origin);
        crate::q1_spawns2::inv_give(game, player, "q1:ammo/cells", -cells);
        game.radius_damage(
            player,
            Some(player),
            crate::q1_weapons2::discharge_damage(cells) as f64,
            None,
            "lightning",
        )?;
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
                    || game.entity(trace.actor.unwrap()).map(|a| a.solid.as_str())
                        != Some("trigger")
                {
                    emit(game, "weapon-impact", "", Some(player), trace.end);
                }
                hit.push(target);
                emit(
                    game,
                    "particles",
                    &format!("{}", crate::q1_weapons2::lightning_color(game.is_mg3())),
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

/// `projectileTouch` (`weapons.ts`): touch continuations for missiles.
pub fn projectile_touch(
    game: &mut Q1EntityServices,
    token: u64,
    other: Option<u64>,
) -> Result<(), String> {
    // Owner self-touch.
    if let (Some(o), Some(owner)) = (other, game.entity(token).and_then(|e| e.owner)) {
        if o == owner {
            return Ok(());
        }
    }
    if let Some(o) = other {
        if game.entity(o).map(|e| e.solid.as_str()) == Some("trigger") {
            return Ok(());
        }
    }
    // `sky` via `host.contents` is host-bound; the foundation omits it,
    // so sky-teleport removal is a host remainder (world BSP).
    let kind = game
        .entity(token)
        .and_then(|e| e.projectile.clone())
        .unwrap_or_default();
    match kind.as_str() {
        "rocket" => explode_impl(game, token, other, true),
        "grenade" => {
            // Boss direct damage (`sourceGrenadeFix` path).
            if let Some(o) = other {
                let classname = game.classname(o);
                let aimed = game.entity(o).map(|e| e.aimed_damage).unwrap_or(false);
                if aimed && (classname == "monster_boss" || classname == "monster_oldone_new") {
                    let owner = game.entity(token).and_then(|e| e.owner);
                    let death = game
                        .entity(token)
                        .and_then(|e| e.projectile_weapon.clone())
                        .unwrap_or_default();
                    game.damage(o, token, owner, 120.0, &death)?;
                    return explode_impl(game, token, Some(o), false);
                }
                let aimed = game.entity(o).map(|e| e.aimed_damage).unwrap_or(false);
                let is_player = game.host.is_player(o);
                if aimed || is_player {
                    return explode_impl(game, token, None, false);
                }
            }
            // Bounce: `GRENADE_BOUNCE_FIX` throttles to one per 0.1 s via
            // `attackFinished`, zeroes `avelocity` when stopped, and updates
            // `attack_finished = now + 0.1` unconditionally on every bounce.
            let (attack_finished, now, stopped) = (
                game.entity(token).map(|e| e.attack_finished).unwrap_or(0.0),
                game.time,
                game.entity(token)
                    .map(|e| e.velocity == [0.0, 0.0, 0.0])
                    .unwrap_or(false),
            );
            if attack_finished < now {
                sound_at(game, token, "weapons/bounce.wav");
            }
            if let Some(actor) = game.entity_mut(token) {
                if stopped {
                    actor.angular_velocity = [0.0, 0.0, 0.0];
                }
                actor.attack_finished = f(now + 0.1);
            }
            Ok(())
        }
        "spike" | "superspike" => {
            let owner = game.entity(token).and_then(|e| e.owner);
            let origin = game
                .entity(token)
                .map(|e| e.origin)
                .unwrap_or([0.0, 0.0, 0.0]);
            if let Some(o) = owner {
                emit(game, "weapon-impact", "", Some(o), origin);
            }
            let amount = if kind == "superspike" {
                crate::q1_weapons2::SUPER_SPIKE_DAMAGE as f64
            } else {
                crate::q1_weapons2::SPIKE_DAMAGE as f64
            };
            if let Some(o) = other {
                let mg1_boss_wall = game.is_mg1() && game.classname(o) == "monster_boss";
                if game.can_take_damage(o) && !mg1_boss_wall {
                    emit(game, "effect", "blood", Some(o), origin);
                    let death = game
                        .entity(token)
                        .and_then(|e| e.projectile_weapon.clone())
                        .unwrap_or_default();
                    game.damage(o, token, owner, amount, &death)?;
                    game.remove(token)?;
                    return Ok(());
                }
            }
            let effect = {
                let classname = game.classname(token);
                if classname == "wizspike" || classname == "wizard_spike" {
                    "wizard-spike"
                } else if classname == "knightspike" || classname == "knight_spike" {
                    "knight-spike"
                } else if kind == "superspike" {
                    "superspike"
                } else {
                    "spike"
                }
            };
            emit(game, "effect", effect, other, origin);
            game.remove(token)
        }
        _ => Ok(()),
    }
}

/// `axeStrike` (`weapons.ts` internal): 64-unit melee strike.
fn axe_strike_impl(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    let owner = game.entity(token).and_then(|e| e.owner);
    let Some(who) = owner else {
        return game.remove(token);
    };
    // Death / intermission gates.
    if game.health(who) <= 0.0 {
        return game.remove(token);
    }
    // Intermission is host-bound; removed if the host marks the actor dead.
    let Some(current) = game.entity(who).cloned() else {
        return game.remove(token);
    };
    let start = vadd(current.origin, [0.0, 0.0, 16.0]);
    let forward = basis_from_angles(current.angles).forward;
    let end = vadd(start, vscale(forward, 64.0));
    let trace = game.trace(start, end, Some(who), true);
    if trace.fraction < 1.0 {
        if trace.actor.is_none()
            || game.entity(trace.actor.unwrap()).map(|e| e.solid.as_str()) != Some("trigger")
        {
            emit(game, "weapon-impact", "", Some(who), trace.end);
        }
        let org = vsub(trace.end, vscale(forward, 4.0));
        if let Some(target) = trace.actor {
            let mg1_boss_wall = game.is_mg1() && game.classname(target) == "monster_boss";
            if game.can_take_damage(target) && !mg1_boss_wall {
                emit(game, "effect", "blood", Some(target), org);
                game.damage(target, who, Some(who), 20.0, "axe")?;
            } else {
                sound_at(game, who, "player/axhit2.wav");
                emit(game, "effect", "gunshot", None, org);
            }
        } else {
            sound_at(game, who, "player/axhit2.wav");
            emit(game, "effect", "gunshot", null_token(trace.actor), org);
        }
    }
    game.remove(token)
}

fn null_token(_: Option<u64>) -> Option<u64> {
    None
}

/// `grenadeThink` (`weapons.ts` internal): MG 50-tick explosion and floor
/// reflect. Mirrors the TS field `oldorigin` ledger.
fn grenade_think_impl(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    let count = game.entity(token).map(|e| e.count).unwrap_or(0.0) + 1.0;
    if let Some(actor) = game.entity_mut(token) {
        actor.count = count;
    }
    if crate::q1_weapons2::grenade_explodes(count as i32) {
        return explode_impl(game, token, None, false);
    }
    // Floor reflect: stopped grenade over a floor it was falling onto.
    let previous = game
        .entity(token)
        .map(|e| e.vector("oldorigin"))
        .unwrap_or([0.0, 0.0, 0.0]);
    let body_origin = game
        .entity(token)
        .map(|e| e.origin)
        .unwrap_or([0.0, 0.0, 0.0]);
    let velocity = game
        .entity(token)
        .map(|e| e.velocity)
        .unwrap_or([0.0, 0.0, 0.0]);
    if vlen(velocity) == 0.0 && vlen(previous) > 120.0 && previous[2] < 0.0 {
        let start = vadd(body_origin, [0.0, 0.0, 4.0]);
        let end = vsub(body_origin, [0.0, 0.0, 8.0]);
        let trace = game.trace(start, end, Some(token), false);
        if trace.fraction < 1.0 {
            let reflected = vsub(
                previous,
                vscale(trace.normal, 2.0 * vdot(previous, trace.normal)),
            );
            let new_vel = vscale(reflected, 0.6);
            if let Some(actor) = game.entity_mut(token) {
                actor.velocity = new_vel;
                // `setBody(..., { ground: null })` in `weapons.ts`.
                actor.ground = None;
                actor.movement_flags &= !512;
                actor.angular_velocity = [400.0, 400.0, 400.0];
            }
        }
    }
    let vel = game
        .entity(token)
        .map(|e| e.velocity)
        .unwrap_or([0.0, 0.0, 0.0]);
    if let Some(actor) = game.entity_mut(token) {
        actor.fields.insert(
            "oldorigin".to_string(),
            format!("{} {} {}", vel[0], vel[1], vel[2]),
        );
    }
    game.schedule(token, crate::q1_weapons2::GRENADE_FIX_TICK, "GrenadeThink");
    Ok(())
}

/// `fireBaseWeapon` (`weapons.ts`): base-weapon dispatch.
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
    let health = game.health(player);
    let gate_time = if repeating {
        entity.number("nextWeaponFrame")
    } else {
        entity.attack_finished
    };
    if health <= 0.0 || now < gate_time {
        return Ok(false);
    }
    if let Some(ammo) = crate::q1_entity_services::ammo_item(&weapon) {
        if crate::q1_spawns2::inv_count(game, player, ammo) < 1 {
            let best = best_weapon(game, player);
            game.select_weapon(player, &best);
            return Ok(false);
        }
    }
    let Some(body) = game.entity(player).cloned() else {
        return Ok(false);
    };
    let basis = basis_from_angles(body.angles);
    let mut delay = 0.1;
    let mut punch = -2.0;
    let continuous_next = weapon == "nailgun" || weapon == "supernailgun" || weapon == "lightning";
    // `weaponVolume` host remainder stands at 1; `weaponBeforeFire` runs
    // when the weapon is not registered (always for base weapons).
    if game.registered_weapon(&weapon).is_none() {
        game.weapon_before_fire(player);
    }
    let next_weapon_frame = f(game.weapon_frame_delay(player, now + 0.1));
    if let Some(actor) = game.entity_mut(player) {
        actor.fields.insert(
            "continuousFiring".to_string(),
            if continuous_next {
                "1".to_string()
            } else {
                "0".to_string()
            },
        );
        actor.fields.insert(
            "nextWeaponFrame".to_string(),
            format!("{}", next_weapon_frame),
        );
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
    match weapon.as_str() {
        "axe" => {
            delay = 0.5;
            punch = 0.0;
            sound_at(game, player, "weapons/ax1.wav");
            let anim = game.host.random();
            let base = crate::q1_weapons2::axe_base(anim);
            if let Some(actor) = game.entity_mut(player) {
                actor
                    .fields
                    .insert("weaponAnimationBase".to_string(), format!("{base}"));
            }
            let strike = game.create("axe_strike", None, None);
            if let Some(s) = game.entity_mut(strike) {
                s.owner = Some(player);
            }
            game.schedule(strike, crate::q1_weapons2::AXE_STRIKE_DELAY, "player_axe3");
        }
        "shotgun" | "supershotgun" => {
            let parm15 = game
                .entity(player)
                .map(|e| e.number("parm15") as i32)
                .unwrap_or(0);
            let shells = crate::q1_spawns2::inv_count(game, player, "q1:ammo/shells");
            let super_shot = weapon == "supershotgun" && crate::q1_weapons2::super_shot(shells);
            crate::q1_spawns2::inv_give(
                game,
                player,
                "q1:ammo/shells",
                -crate::q1_weapons2::shot_shells(super_shot),
            );
            // `weapons.ts` keys the delay on the weapon itself (a
            // single-shell `supershotgun` shot is still 0.7), not on a
            // super-shot; MG3 `BLOODY_SG` reduces shotgun delay to 0.28 s.
            delay = crate::q1_weapons2::shot_delay_for_parm15(weapon == "supershotgun", parm15);
            punch = if super_shot { -4.0 } else { -2.0 };
            sound_at(
                game,
                player,
                if super_shot {
                    "weapons/shotgn2.wav"
                } else {
                    "weapons/guncock.wav"
                },
            );
            let (sx, sy) = crate::q1_weapons2::shot_spread_for_parm15(super_shot, parm15);
            let pellets = crate::q1_weapons2::shot_pellets_for_parm15(super_shot, parm15);
            let dir = aim(game, player, basis.forward);
            fire_bullets(game, player, dir, body.angles, pellets, sx, sy, &weapon)?;
        }
        "nailgun" | "supernailgun" => {
            let nails = crate::q1_spawns2::inv_count(game, player, "q1:ammo/nails");
            let super_nail = weapon == "supernailgun" && crate::q1_weapons2::super_nail(nails);
            delay = 0.2;
            crate::q1_spawns2::inv_give(
                game,
                player,
                "q1:ammo/nails",
                if super_nail { -2 } else { -1 },
            );
            sound_at(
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
            let dir = aim(game, player, basis.forward);
            let speed = game.nail_speed(player, crate::q1_weapons2::NAIL_SPEED);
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
            sound_at(game, player, "weapons/grenade.wav");
            let velocity = if body.angles[0] == 0.0 {
                let dir = aim(game, player, basis.forward);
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
            sound_at(game, player, "weapons/sgun1.wav");
            let dir = aim(game, player, basis.forward);
            let velocity = vscale(dir, 1000.0);
            let origin = vadd(
                vadd(body.origin, vscale(basis.forward, 8.0)),
                [0.0, 0.0, 16.0],
            );
            spawn_projectile(game, "rocket", Some(player), origin, velocity)?;
        }
        "lightning" => {
            delay = if repeating { 0.2 } else { 0.1 };
            let sound_at_time = game
                .entity(player)
                .map(|e| e.number("lightningSoundAt"))
                .unwrap_or(0.0);
            if sound_at_time < now {
                sound_at(game, player, "weapons/lhit.wav");
                if let Some(actor) = game.entity_mut(player) {
                    actor
                        .fields
                        .insert("lightningSoundAt".to_string(), format!("{}", f(now + 0.6)));
                }
            }
            lightning_live(game, player)?;
            if !repeating {
                sound_at(game, player, "weapons/lstart.wav");
            }
        }
        _ => {}
    }
    // `SuperDamageSound` limited by `super_sound` to once per second.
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
            sound_at(game, player, "items/damage3.wav");
        }
    }
    let attack_delayed = f(now + game.weapon_attack_delay(player, delay));
    if let Some(actor) = game.entity_mut(player) {
        actor.attack_finished = attack_delayed;
        let frame = if continuous_next {
            let current = actor.number("weaponFrame") as i32;
            crate::q1_weapons2::weapon_frame(current, weapon == "lightning")
        } else {
            actor.number("weaponAnimationBase") as i32
        };
        actor
            .fields
            .insert("weaponFrame".to_string(), format!("{frame}"));
    }
    let view_model = game
        .weapon_model(&weapon, Some(player))
        .unwrap_or_else(|_| projectile_model(&weapon).unwrap_or("").to_string());
    emit(game, "weapon", &weapon, Some(player), body.origin);
    emit(game, "effect", "muzzleflash", Some(player), body.origin);
    // `weaponPunch` decays via `dropQ1Punch`; punch is carried on the
    // `weapon` event for the presentation layer.
    let _ = punch;
    let _ = view_model;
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
    let weapon = if weapon.is_empty() {
        "shotgun".to_string()
    } else {
        weapon
    };
    if game.registered_weapon(&weapon).is_some() || !is_q1_base_weapon(&weapon) {
        return game.fire_registered_weapon(player);
    }
    fire_base_weapon(game, player)
}

/// `registerWeaponCallbacks` (`weapons.ts`): projectile touch, grenade
/// explosion/think and the axe strike frame.
pub fn register_weapon_callbacks(game: &mut Q1EntityServices) -> Result<(), String> {
    let mut h = Q1CallbackHandlers::none();
    h.touch = Some(Arc::new(|game, token, other, _normal| {
        projectile_touch(game, token, Some(other))
    }));
    game.named.register("projectile_touch", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.action = Some(Arc::new(|game, token| {
        explode_impl(game, token, None, false)
    }));
    game.named.register("GrenadeExplode", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.action = Some(Arc::new(grenade_think_impl));
    game.named.register("GrenadeThink", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.action = Some(Arc::new(axe_strike_impl));
    game.named.register("player_axe3", h)?;
    Ok(())
}

#[cfg(test)]
mod parity_tests {
    use super::*;
    use crate::q1_entity_services::Q1FoundationHost;
    use std::sync::Mutex;

    struct WeaponHost {
        events: Mutex<Vec<Q1HostEvent>>,
        damages: Mutex<Vec<(u64, f64)>>,
    }
    impl Q1FoundationHost for WeaponHost {
        fn random(&self) -> f64 {
            0.0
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
    fn weapons_mg1_boss_wall_grenade_bounce_bloody_sg_super_shambler_and_mg3_color() {
        // #664 & #667 kernels
        assert_eq!(crate::q1_weapons2::lightning_color(false), 225);
        assert_eq!(crate::q1_weapons2::lightning_color(true), 246);
        assert_eq!(
            crate::q1_weapons2::weapon_model_for_parm15("shotgun", 1),
            Some("progs/v_bloodshot.mdl")
        );
        assert_eq!(
            crate::q1_weapons2::weapon_model_for_parm15("supershotgun", 2),
            Some("progs/v_bloodshot2.mdl")
        );
        assert_eq!(crate::q1_weapons2::shot_delay_for_parm15(false, 1), 0.28);
        assert_eq!(crate::q1_weapons2::shot_pellets_for_parm15(true, 2), 28);
        assert_eq!(
            crate::q1_weapons2::shot_spread_for_parm15(true, 2),
            (0.30, 0.08)
        );

        // #665: super shambler halves direct rocket damage unconditionally (even without bloody nightmare).
        let host = Arc::new(WeaponHost {
            events: Mutex::new(Vec::new()),
            damages: Mutex::new(Vec::new()),
        });
        let mut game = Q1EntityServices::with_host(host.clone());
        let ss = game.create("monster_super_shambler", None, None);
        game.set_health(ss, 600.0);
        let rocket = game.create("missile", None, None);
        game.entity_mut(rocket).unwrap().projectile = Some("rocket".to_string());
        projectile_touch(&mut game, rocket, Some(ss)).unwrap();
        assert!(host.damages.lock().unwrap().contains(&(ss, 50.0)));

        // #661: grenade bounce zeroes angular_velocity when stopped and updates attack_finished even while throttled.
        let gren = game.create("grenade", None, None);
        if let Some(g) = game.entity_mut(gren) {
            g.projectile = Some("grenade".to_string());
            g.velocity = [0.0, 0.0, 0.0];
            g.angular_velocity = [300.0, 300.0, 300.0];
            g.attack_finished = 2.0;
        }
        game.time = 1.95;
        projectile_touch(&mut game, gren, None).unwrap();
        assert_eq!(
            game.entity(gren).map(|e| e.angular_velocity),
            Some([0.0, 0.0, 0.0])
        );
        assert!((game.entity(gren).unwrap().attack_finished - 2.05).abs() < 1e-4);

        // #667: wizspike / knightspike emit wizard-spike / knight-spike.
        let wiz = game.create("wizspike", None, None);
        game.entity_mut(wiz).unwrap().projectile = Some("spike".to_string());
        projectile_touch(&mut game, wiz, None).unwrap();
        assert!(host
            .events
            .lock()
            .unwrap()
            .iter()
            .any(|e| e.kind == "effect" && e.detail == "wizard-spike"));
    }
}
