// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 base live layer: `src/content/q1/base/map-entities.ts`,
//! `creatures.ts`/`monsters.ts`/`monster-actions.ts` (`Q1Creatures` +
//! `registerMonsterCallbacks`), `projectiles.ts` and the `provider.ts`
//! lightning/finale callbacks, wired over `Q1EntityServices` + the
//! `q1_monsters::MonsterDriver` runtime.
//!
//! Pure tables stay in the sibling kernels (`q1_map_entities`,
//! `q1_projectiles`, `q1_species`, `q1_base_monsters`); this module
//! owns live spawn / think / touch / use registration. Host
//! remainders (world traces, bodies/combat writes, inventory grants,
//! campaign flags, finale intermission) are named at each site.

use std::sync::Arc;

use crate::q1_callbacks::Q1CallbackHandlers;
use crate::q1_entity::f;
use crate::q1_entity_services::{Q1EntityServices, Q1HostEvent};
use crate::q1_monsters::{MonsterDriver, MonsterHost};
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

fn later(game: &mut Q1EntityServices, token: u64, delay: f64, name: &str) {
    game.schedule(token, delay, name);
}

/// `game.sourceBloodyNightmare?.() === true` (`monster-actions.ts`):
/// the MG3 campaign flag on the world actor.
fn base_bloody_nightmare(game: &Q1EntityServices) -> bool {
    let flags = game
        .world_token
        .map(|token| num(game, token, "campaign_flags") as i32)
        .unwrap_or(0);
    (flags & crate::q1_addon_commands::BLOODY_ACTIVE) != 0
}

/// `Q1_STEP_HEIGHT` (`quake-movement` `constants.rs`): the maximum
/// floor-height tolerance `checkBottom` accepts between the center
/// shaft and the four corners.
const Q1_STEP_HEIGHT: f64 = 18.0;

fn init_trigger(game: &mut Q1EntityServices, token: u64) {
    let angles = game
        .entity(token)
        .map(|e| e.angles)
        .unwrap_or([0.0, 0.0, 0.0]);
    let movedir = movedir_of(angles);
    if let Some(actor) = game.entity_mut(token) {
        actor.movedir = movedir;
        actor.angles = [0.0, 0.0, 0.0];
        actor.solid = "trigger".to_string();
        actor.model = String::new();
    }
}

/// `makeStatic` (`map-entities.ts`): emit + remove.
pub fn make_static(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    let (model, frame, skin, origin, angles) = game
        .entity(token)
        .map(|e| (e.model.clone(), e.frame, e.skin, e.origin, e.angles))
        .unwrap_or_default();
    let colormap = num(game, token, "colormap");
    emit(game, "static-model", &model, Some(token), origin);
    let _ = (frame, skin, colormap, angles);
    game.remove(token)
}

// ---------------------------------------------------------------------------
// Projectiles (`base/projectiles.ts`).
// ---------------------------------------------------------------------------

/// `createMissile` (`projectiles.ts`).
pub fn create_missile(
    game: &mut Q1EntityServices,
    owner: Option<u64>,
    classname: &str,
    model: &str,
    origin: [f64; 3],
    velocity: [f64; 3],
    lifetime: f64,
) -> u64 {
    let token = game.create(classname, None, None);
    let pitch = crate::q1_weapons::projectile_pitch(velocity);
    let yaw = crate::q1_types::yaw_for(velocity);
    if let Some(actor) = game.entity_mut(token) {
        actor.owner = owner;
        actor.model = format!("progs/{model}.mdl");
        actor.solid = "bbox".to_string();
        actor.movement = "flymissile".to_string();
        actor.origin = origin;
        actor.velocity = velocity;
        actor.angles = [pitch, yaw, 0.0];
        actor.bounds_min = [0.0, 0.0, 0.0];
        actor.bounds_max = [0.0, 0.0, 0.0];
    }
    game.schedule(token, lifetime, "SUB_Remove");
    token
}

/// `launchSpike` (`projectiles.ts`).
pub fn launch_spike(
    game: &mut Q1EntityServices,
    owner: Option<u64>,
    origin: [f64; 3],
    velocity: [f64; 3],
    kind: &str,
) -> u64 {
    let rerelease = game.edition_rerelease;
    let (classname, model, projectile) = match kind {
        "superspike" => (
            if rerelease {
                "super_spike"
            } else {
                "superspike"
            },
            "spike",
            "superspike",
        ),
        "wizard" => ("wizard_spike", "w_spike", "spike"),
        "wizard2" => ("wizard_spike", "w_spike2", "spike"),
        "knight" => ("knight_spike", "k_spike", "spike"),
        _ => ("spike", "spike", "spike"),
    };
    let token = create_missile(game, owner, classname, model, origin, velocity, 6.0);
    if let Some(actor) = game.entity_mut(token) {
        actor.projectile = Some(projectile.to_string());
        actor.touch = Some("projectile_touch".to_string());
        if kind == "knight" && rerelease {
            actor.effects |= 64;
        }
    }
    token
}

/// `launchLaser` (`projectiles.ts`).
pub fn launch_laser(
    game: &mut Q1EntityServices,
    owner: Option<u64>,
    origin: [f64; 3],
    direction: [f64; 3],
) -> u64 {
    let token = create_missile(
        game,
        owner,
        "enforcer_laser",
        "laser",
        origin,
        vscale(vnormalize(direction), 600.0),
        5.0,
    );
    if let Some(actor) = game.entity_mut(token) {
        actor.effects = 8;
        actor.touch = Some("base:laser_touch".to_string());
    }
    token
}

/// `launchLaserAlt` (`projectiles.ts`): no glow, silent impact.
pub fn launch_laser_alt(
    game: &mut Q1EntityServices,
    owner: Option<u64>,
    origin: [f64; 3],
    direction: [f64; 3],
) -> u64 {
    let token = create_missile(
        game,
        owner,
        "enforcer_laser",
        "laser",
        origin,
        vscale(vnormalize(direction), 600.0),
        5.0,
    );
    if let Some(actor) = game.entity_mut(token) {
        actor.touch = Some("base:laser_alt_touch".to_string());
    }
    token
}

/// `throwHead` (`projectiles.ts`): the corpse becomes its bouncing head.
pub fn throw_head(
    game: &mut Q1EntityServices,
    token: u64,
    model: &str,
    damage: f64,
) -> Result<(), String> {
    game.cancel(token);
    let origin = game.entity(token).map(|e| e.origin).unwrap_or([0.0; 3]);
    let rx = game.host.random();
    let ry = game.host.random();
    let rz = game.host.random();
    let spin = crate::q1_projectiles::head_angular_y(game.host.random());
    let rerelease = game.edition_rerelease;
    if let Some(actor) = game.entity_mut(token) {
        actor.model = format!("progs/{model}.mdl");
        actor.frame = 0;
        actor.movement = if rerelease {
            "gib".to_string()
        } else {
            "bounce".to_string()
        };
        actor.damageable = false;
        actor.solid = "none".to_string();
        actor.origin = [
            origin[0],
            origin[1],
            f(origin[2] + crate::q1_projectiles::HEAD_ORIGIN_DZ),
        ];
        actor.velocity = crate::q1_projectiles::damage_velocity(rx, ry, rz, damage);
        let b = crate::q1_projectiles::HEAD_BOUNDS;
        actor.bounds_min = [b[0], b[1], b[2]];
        actor.bounds_max = [b[3], b[4], b[5]];
        actor.ground = None;
        actor.angular_velocity = [0.0, spin, 0.0];
    }
    game.link(token);
    Ok(())
}

/// `dropBackpack` (`projectiles.ts`) at an explicit origin: contents ride
/// the `pack:*` fields `give_pickup` grants from; `pack:dropped` is the
/// source-contents sentinel `backpack_touch` requires. The rerelease
/// ammo floors and 120s lifetime match TS; `extra` cargo is a remainder.
pub fn drop_backpack_at(
    game: &mut Q1EntityServices,
    origin: [f64; 3],
    weapon: Option<&str>,
    shells: i64,
    nails: i64,
    rockets: i64,
    cells: i64,
) -> Option<u64> {
    if shells + nails + rockets + cells == 0 {
        return None;
    }
    let dropped = crate::q1_projectiles::backpack_dropped(
        shells,
        nails,
        rockets,
        cells,
        weapon,
        game.edition_rerelease,
    );
    let rx = game.host.random();
    let ry = game.host.random();
    let pack = game.create("item_backpack", None, None);
    if let Some(actor) = game.entity_mut(pack) {
        actor.model = "progs/backpack.mdl".to_string();
        actor.solid = "trigger".to_string();
        actor.movement = "toss".to_string();
        actor.movement_flags |= crate::q1_projectiles::BACKPACK_FLAG;
        actor.origin = origin;
        actor.velocity = crate::q1_projectiles::backpack_launch_velocity(rx, ry);
        actor.bounds_min = [-16.0, -16.0, 0.0];
        actor.bounds_max = [16.0, 16.0, 56.0];
        actor.touch = Some("base:backpack_touch".to_string());
        actor
            .fields
            .insert("pack:dropped".to_string(), "1".to_string());
        actor
            .fields
            .insert("pack:shells".to_string(), format!("{}", dropped[0]));
        actor
            .fields
            .insert("pack:nails".to_string(), format!("{}", dropped[1]));
        actor
            .fields
            .insert("pack:rockets".to_string(), format!("{}", dropped[2]));
        actor
            .fields
            .insert("pack:cells".to_string(), format!("{}", dropped[3]));
        actor
            .fields
            .insert("pack:weapon".to_string(), weapon.unwrap_or("").to_string());
    }
    game.schedule(pack, crate::q1_projectiles::BACKPACK_LIFETIME, "SUB_Remove");
    game.link(pack);
    Some(pack)
}

/// `dropBackpack` (`projectiles.ts`): drop 24 under the monster origin.
pub fn drop_backpack(
    game: &mut Q1EntityServices,
    origin: [f64; 3],
    weapon: Option<&str>,
    shells: i64,
    nails: i64,
    rockets: i64,
    cells: i64,
) -> Option<u64> {
    drop_backpack_at(
        game,
        crate::q1_projectiles::backpack_origin(origin),
        weapon,
        shells,
        nails,
        rockets,
        cells,
    )
}

/// `throwGib` / `throwHead` / `spawnMeatSpray` (`projectiles.ts`).
pub fn throw_gib(game: &mut Q1EntityServices, origin: [f64; 3], model: &str, damage: f64) -> u64 {
    let token = game.create(model, None, None);
    let rx = game.host.random();
    let ry = game.host.random();
    let rz = game.host.random();
    let scale = crate::q1_projectiles::gib_scale(damage);
    let rerelease = game.edition_rerelease;
    if let Some(actor) = game.entity_mut(token) {
        actor.model = format!("progs/{model}.mdl");
        actor.solid = "bbox".to_string();
        actor.movement = if rerelease {
            "gib".to_string()
        } else {
            "bounce".to_string()
        };
        actor.origin = origin;
        actor.velocity = crate::q1_projectiles::damage_velocity(rx, ry, rz, damage);
        actor.angular_velocity = [
            crate::q1_projectiles::gib_angular(rx) * scale,
            crate::q1_projectiles::gib_angular(ry) * scale,
            crate::q1_projectiles::gib_angular(rz) * scale,
        ];
    }
    game.schedule(token, crate::q1_projectiles::gib_lifetime(rx), "SUB_Remove");
    token
}

pub fn spawn_meat_spray(
    game: &mut Q1EntityServices,
    owner: Option<u64>,
    origin: [f64; 3],
    velocity: [f64; 3],
) -> u64 {
    let token = game.create("meat_spray", None, None);
    let lifted = [
        velocity[0],
        velocity[1],
        crate::q1_projectiles::meat_z(velocity[2], game.host.random()),
    ];
    if let Some(actor) = game.entity_mut(token) {
        actor.owner = owner;
        actor.model = "progs/zom_gib.mdl".to_string();
        actor.solid = "none".to_string();
        actor.movement = "bounce".to_string();
        actor.origin = origin;
        actor.velocity = lifted;
        actor.angular_velocity = crate::q1_projectiles::MEAT_SPRAY_ANGULAR;
    }
    game.schedule(
        token,
        crate::q1_projectiles::MEAT_SPRAY_LIFETIME,
        "SUB_Remove",
    );
    token
}

fn sprite_explosion(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    emit(
        game,
        "effect",
        "explosion",
        Some(token),
        game.entity(token)
            .map(|e| e.origin)
            .unwrap_or([0.0, 0.0, 0.0]),
    );
    if let Some(actor) = game.entity_mut(token) {
        actor.touch = None;
        actor.solid = "none".to_string();
        actor.movement = "none".to_string();
        actor.model = "progs/s_explod.spr".to_string();
        actor.frame = 0;
        actor.velocity = [0.0, 0.0, 0.0];
    }
    game.schedule(token, 0.1, "base:explosion_frame");
    Ok(())
}

/// `backpackTouch` (`projectiles.ts`): player/alive/owner-delay gates,
/// the composed got-message, then the foundation grant (`give_pickup`
/// reads the `pack:*` fields, plays lock4/pickup and removes the pack).
/// Weapon auto-switch ranking stays with `give_pickup` (host remainder:
/// the new-weapon flag assumes an unowned weapon is new).
fn backpack_touch(game: &mut Q1EntityServices, token: u64, other: u64) -> Result<(), String> {
    let pack = game.entity(token);
    let dropped = pack
        .map(|e| e.fields.contains_key("pack:dropped"))
        .unwrap_or(false);
    if !dropped {
        return Err("Missing source backpack contents".to_string());
    }
    if !game.host.is_player(other) || game.health(other) <= 0.0 || !game.is_live(token) {
        return Ok(());
    }
    let (owner, next_think) = pack.map(|e| (e.owner, e.next_think)).unwrap_or((None, 0.0));
    if owner == Some(other)
        && crate::q1_projectiles::backpack_owner_blocked(next_think, game.time, 0.0)
    {
        return Ok(());
    }
    let count = |key: &str| pack.map(|e| e.number(key) as i64).unwrap_or(0);
    let (shells, nails, rockets, cells) = (
        count("pack:shells"),
        count("pack:nails"),
        count("pack:rockets"),
        count("pack:cells"),
    );
    let weapon = pack.map(|e| e.text("pack:weapon")).unwrap_or_default();
    let weapon = if weapon.is_empty() {
        None
    } else {
        Some(weapon.as_str())
    };
    let message = if game.edition_rerelease {
        crate::q1_projectiles::backpack_rerelease_parts(
            weapon,
            weapon.is_some(),
            shells,
            nails,
            rockets,
            cells,
            &[],
        )
        .into_iter()
        .map(|(text, arg)| match arg {
            Some(n) => format!("{text}:{n}"),
            None => text,
        })
        .collect::<Vec<_>>()
        .join("")
    } else {
        crate::q1_projectiles::backpack_classic(
            weapon,
            weapon.is_some(),
            shells,
            nails,
            rockets,
            cells,
            &[],
        )
    };
    emit(game, "message", &message, Some(other), [0.0, 0.0, 0.0]);
    game.give_pickup(token, other)?;
    Ok(())
}

/// `laserTouch` / `laserAltTouch` (`projectiles.ts`): 15 damage with a
/// blood spray on a living target, gunshot puff otherwise; only the
/// primary bolt plays `enfstop`. Sky-contents removal is a host remainder.
fn laser_touch(
    game: &mut Q1EntityServices,
    token: u64,
    other: u64,
    alt: bool,
) -> Result<(), String> {
    let owner = game.entity(token).and_then(|e| e.owner);
    if Some(other) == owner {
        return Ok(());
    }
    if !alt {
        sound(game, token, "enforcer/enfstop.wav");
    }
    let (origin, velocity) = game
        .entity(token)
        .map(|e| (e.origin, e.velocity))
        .unwrap_or(([0.0; 3], [0.0; 3]));
    let hit = crate::q1_projectiles::laser_hit_point(origin, velocity);
    if game.health(other) != 0.0 {
        emit(game, "effect", "blood", Some(other), hit);
        game.damage(
            other,
            token,
            owner,
            crate::q1_projectiles::LASER_BLOOD as f64,
            "",
        )?;
    } else {
        emit(game, "effect", "gunshot", None, hit);
    }
    game.remove(token)
}

/// `registerProjectileCallbacks` (`projectiles.ts`): backpack, laser,
/// ogre/zombie grenade, vore.
pub fn register_projectile_callbacks(game: &mut Q1EntityServices) -> Result<(), String> {
    let mut h = Q1CallbackHandlers::none();
    h.touch = Some(Arc::new(|game, token, other, _n| {
        backpack_touch(game, token, other)
    }));
    game.named.register("base:backpack_touch", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.touch = Some(Arc::new(|game, token, other, _n| {
        laser_touch(game, token, other, false)
    }));
    game.named.register("base:laser_touch", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.touch = Some(Arc::new(|game, token, other, _n| {
        laser_touch(game, token, other, true)
    }));
    game.named.register("base:laser_alt_touch", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.touch = Some(Arc::new(|game, token, other, _n| {
        let owner = game.entity(token).and_then(|e| e.owner);
        if Some(other) == owner {
            return Ok(());
        }
        if game.host.is_player(other) || game.entity(other).map(|e| e.aimed_damage).unwrap_or(false)
        {
            game.radius_damage(token, owner, 40.0, None, "")?;
            sound(game, token, "weapons/r_exp3.wav");
            return sprite_explosion(game, token);
        }
        sound(game, token, "weapons/bounce.wav");
        Ok(())
    }));
    game.named.register("base:ogre_grenade_touch", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.action = Some(Arc::new(|game, token| {
        let owner = game.entity(token).and_then(|e| e.owner);
        game.radius_damage(token, owner, 40.0, None, "")?;
        sound(game, token, "weapons/r_exp3.wav");
        sprite_explosion(game, token)
    }));
    game.named.register("base:ogre_grenade_explode", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.touch = Some(Arc::new(|game, token, other, _n| {
        let owner = game.entity(token).and_then(|e| e.owner);
        if Some(other) == owner {
            return Ok(());
        }
        if game.entity(other).map(|e| e.damageable).unwrap_or(false) {
            game.damage(other, token, owner, 10.0, "zombie")?;
            sound(game, token, "zombie/z_hit.wav");
            return game.remove(token);
        }
        sound(game, token, "zombie/z_miss.wav");
        if let Some(actor) = game.entity_mut(token) {
            actor.velocity = [0.0, 0.0, 0.0];
            actor.angular_velocity = [0.0, 0.0, 0.0];
            actor.touch = Some("base:remove_touch".to_string());
        }
        Ok(())
    }));
    game.named.register("base:zombie_grenade_touch", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.touch = Some(Arc::new(|game, token, _other, _n| game.remove(token)));
    game.named.register("base:remove_touch", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.touch = Some(Arc::new(|game, token, other, _n| {
        let owner = game.entity(token).and_then(|e| e.owner);
        if Some(other) == owner {
            return Ok(());
        }
        if game
            .entity(other)
            .map(|e| e.classname.as_str() == "monster_zombie")
            .unwrap_or(false)
        {
            game.damage(other, token, Some(token), 110.0, "vore")?;
        }
        game.radius_damage(token, owner, 40.0, None, "")?;
        sound(game, token, "weapons/r_exp3.wav");
        sprite_explosion(game, token)
    }));
    game.named.register("base:vore_touch", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.action = Some(Arc::new(|game, token| {
        // `voreHome` (`projectiles.ts`): the tracked enemy rides the
        // missile's `base.voreEnemy` field (TS `projectileTargets` map).
        let enemy = game
            .entity(token)
            .map(|e| e.text("base.voreEnemy"))
            .unwrap_or_default();
        let enemy: u64 = match enemy.parse() {
            Ok(value) if value != 0 => value,
            _ => return Err("Vore missile has no source enemy".to_string()),
        };
        if !game.contains(enemy) || game.health(enemy) < 1.0 {
            return game.remove(token);
        }
        let target = game.entity(enemy).map(|e| e.origin).unwrap_or([0.0; 3]);
        let origin = game.entity(token).map(|e| e.origin).unwrap_or([0.0; 3]);
        let speed = if !game.edition_rerelease && game.skill == 3 {
            350.0
        } else {
            250.0
        };
        let velocity = vscale(
            vnormalize(vsub(vadd(target, [0.0, 0.0, 10.0]), origin)),
            speed,
        );
        if let Some(actor) = game.entity_mut(token) {
            actor.velocity = velocity;
        }
        game.schedule(
            token,
            crate::q1_projectiles::VORE_HOME_DELAY,
            "base:vore_home",
        );
        Ok(())
    }));
    game.named.register("base:vore_home", h)?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Map entities (`base/map-entities.ts`).
// ---------------------------------------------------------------------------

fn train_next(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    if let Some(actor) = game.entity_mut(token) {
        actor.activated = true;
    }
    let target = game
        .entity(token)
        .map(|e| e.target.clone())
        .unwrap_or_default();
    let corner = game.find(&target).into_iter().next();
    let Some(corner) = corner else {
        return Err(format!("Train target not found: {target}"));
    };
    let next_target = game
        .entity(corner)
        .map(|e| e.target.clone())
        .unwrap_or_default();
    if next_target.is_empty() {
        return Err("train_next: no next target".to_string());
    }
    let wait = game.entity(corner).map(|e| e.wait).unwrap_or(0.0);
    if let Some(actor) = game.entity_mut(token) {
        actor.target = next_target;
        actor.wait = wait;
    }
    let sound_path = if game.entity(token).map(|e| e.sounds == 1.0).unwrap_or(false) {
        "plats/train1.wav"
    } else {
        "misc/null.wav"
    };
    sound(game, token, sound_path);
    let (corigin, bmin) = game
        .entity(corner)
        .map(|e| (e.origin, e.bounds_min))
        .unwrap_or(([0.0; 3], [0.0; 3]));
    let tbmin = game.entity(token).map(|e| e.bounds_min).unwrap_or([0.0; 3]);
    let _ = bmin;
    let dest = vsub(corigin, tbmin);
    let speed = game.entity(token).map(|e| e.speed).unwrap_or(100.0);
    game.calc_move(token, dest, speed, "base:train_wait")
}

fn train(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    let classname = game.classname(token);
    let teleport = classname == "misc_teleporttrain";
    if game
        .entity(token)
        .map(|e| e.target.is_empty())
        .unwrap_or(true)
    {
        return Err(format!("{classname} without a target"));
    }
    if let Some(actor) = game.entity_mut(token) {
        if actor.speed == 0.0 {
            actor.speed = 100.0;
        }
        if actor.damage == 0.0 {
            actor.damage = 2.0;
        }
        actor.movement = "push".to_string();
        actor.solid = if teleport || (actor.spawnflags as i32 & 1) != 0 {
            "none".to_string()
        } else {
            "bsp".to_string()
        };
        if teleport {
            actor.model = "progs/teleport.mdl".to_string();
            actor.angular_velocity = [100.0, 200.0, 300.0];
        } else {
            actor.classname = "train".to_string();
        }
        actor.state = "bottom".to_string();
        actor.activated = false;
        actor.use_ = Some("base:train_use".to_string());
        actor.blocked = Some("base:train_blocked".to_string());
    }
    game.schedule(token, 0.1, "base:train_find");
    Ok(())
}

fn sigil(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    let spawnflags = game.entity(token).map(|e| e.spawnflags as i32).unwrap_or(0);
    let bits = spawnflags & 15;
    if bits == 0 {
        return Err("item_sigil has no episode spawnflags".to_string());
    }
    let number = crate::q1_map_entities::sigil_episode(spawnflags);
    if let Some(actor) = game.entity_mut(token) {
        actor.model = format!("progs/end{number}.mdl");
        actor.solid = "trigger".to_string();
        actor.movement = "toss".to_string();
        actor.touch = Some("base:sigil_touch".to_string());
    }
    game.set_bounds(token, [-16.0, -16.0, -24.0], [16.0, 16.0, 32.0]);
    later(game, token, 0.2, "base:sigil_place");
    Ok(())
}

fn shooter_fire(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    let (spawnflags, classname, origin, movedir) = game
        .entity(token)
        .map(|e| {
            (
                e.spawnflags as i32,
                e.classname.clone(),
                e.origin,
                e.movedir,
            )
        })
        .unwrap_or_default();
    if (spawnflags & 2) != 0 {
        sound(game, token, "enforcer/enfire.wav");
        let laser = launch_laser(game, Some(token), origin, movedir);
        if classname == "trap_shooter" {
            if let Some(actor) = game.entity_mut(laser) {
                actor.velocity = vscale(movedir, 500.0);
            }
        }
    } else {
        sound(game, token, "weapons/spike2.wav");
        let kind = if (spawnflags & 1) != 0 {
            "superspike"
        } else {
            "spike"
        };
        launch_spike(game, Some(token), origin, vscale(movedir, 500.0), kind);
    }
    Ok(())
}

fn shooter(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    let angles = game
        .entity(token)
        .map(|e| e.angles)
        .unwrap_or([0.0, 0.0, 0.0]);
    if let Some(actor) = game.entity_mut(token) {
        actor.movedir = movedir_of(angles);
        actor.angles = [0.0, 0.0, 0.0];
        actor.use_ = Some("base:shooter_fire".to_string());
        actor
            .fields
            .insert("killstring".to_string(), "$qc_ks_spiked".to_string());
    }
    if game.classname(token) == "trap_spikeshooter" {
        return Ok(());
    }
    if let Some(actor) = game.entity_mut(token) {
        if actor.wait == 0.0 {
            actor.wait = 1.0;
        }
    }
    let wait = game.entity(token).map(|e| e.wait).unwrap_or(1.0);
    later(
        game,
        token,
        f(num(game, token, "nextthink") + wait),
        "base:shooter_think",
    );
    Ok(())
}

/// `spawnBubble` (`map-entities.ts`).
pub fn spawn_bubble(
    game: &mut Q1EntityServices,
    origin: [f64; 3],
    velocity: [f64; 3],
    split: bool,
) -> u64 {
    let bubble = game.create("bubble", None, None);
    if let Some(actor) = game.entity_mut(bubble) {
        actor.model = "progs/s_bubble.spr".to_string();
        actor.movement = "noclip".to_string();
        actor.frame = if split { 1 } else { 0 };
        actor.count = if split { 10.0 } else { 0.0 };
        actor.origin = origin;
        actor.velocity = velocity;
        actor.bounds_min = [-8.0, -8.0, -8.0];
        actor.bounds_max = [8.0, 8.0, 8.0];
    }
    later(game, bubble, 0.5, "base:bubble_bob");
    bubble
}

fn bubble_bob(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    let count = game.entity(token).map(|e| e.count + 1.0).unwrap_or(1.0);
    if let Some(actor) = game.entity_mut(token) {
        actor.count = count;
    }
    let origin = game
        .entity(token)
        .map(|e| e.origin)
        .unwrap_or([0.0, 0.0, 0.0]);
    let velocity = game
        .entity(token)
        .map(|e| e.velocity)
        .unwrap_or([0.0, 0.0, 15.0]);
    if count == 4.0 {
        spawn_bubble(game, origin, velocity, true);
        return game.remove(token);
    }
    if count >= 20.0 {
        return game.remove(token);
    }
    let x = f(velocity[0] - 10.0 + game.host.random() * 20.0);
    let y = f(velocity[1] - 10.0 + game.host.random() * 20.0);
    let z = f(velocity[2] + 10.0 + game.host.random() * 10.0);
    let (cx, cy, cz) = crate::q1_map_entities::bubble_clamp(x, y, z);
    if let Some(actor) = game.entity_mut(token) {
        actor.velocity = [cx, cy, cz];
    }
    later(game, token, 0.5, "base:bubble_bob");
    Ok(())
}

fn changelevel_touch(game: &mut Q1EntityServices, token: u64, other: u64) -> Result<(), String> {
    if !game.host.is_player(other) {
        return Ok(());
    }
    let (spawnflags, map) = game
        .entity(token)
        .map(|e| (e.spawnflags as i32, e.text("map")))
        .unwrap_or_default();
    if (spawnflags & 1) != 0 && game.deathmatch == 0 {
        // Same-level respawn travel is host-side; emit the intermission.
        emit(game, "intermission", &map, Some(other), [0.0, 0.0, 0.0]);
        return Ok(());
    }
    game.use_targets(token, Some(other))?;
    if let Some(actor) = game.entity_mut(token) {
        actor.touch = None;
        actor.activator = Some(other);
    }
    later(game, token, 0.1, "base:execute_changelevel");
    Ok(())
}

fn fireball_fly(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    let (origin, speed, movedir, targetname, noise, noise2, owner) = game
        .entity(token)
        .map(|e| {
            (
                e.origin,
                if e.speed != 0.0 { e.speed } else { 1000.0 },
                if e.fields.contains_key("movedir") {
                    e.vector("movedir")
                } else {
                    e.movedir
                },
                e.targetname.clone(),
                e.text("noise"),
                e.text("noise2"),
                e.owner,
            )
        })
        .unwrap_or((
            [0.0; 3],
            1000.0,
            [0.0; 3],
            String::new(),
            String::new(),
            String::new(),
            None,
        ));
    let velocity = if movedir != [0.0, 0.0, 0.0] {
        let crand0 = game.host.random() * 2.0 - 1.0;
        let crand1 = game.host.random() * 2.0 - 1.0;
        let crand2 = game.host.random() * 2.0 - 1.0;
        [
            f(movedir[0] + crand0 * 20.0),
            f(movedir[1] + crand1 * 20.0),
            f(movedir[2] + crand2 * 20.0),
        ]
    } else {
        [
            f(game.host.random() * 100.0 - 50.0),
            f(game.host.random() * 100.0 - 50.0),
            f(speed + game.host.random() * 200.0),
        ]
    };
    if !noise.is_empty() {
        sound(game, token, &noise);
    }
    let missile = create_missile(game, owner, "fireball", "lavaball", origin, velocity, 5.0);
    if let Some(actor) = game.entity_mut(missile) {
        actor.solid = "trigger".to_string();
        actor.movement = "toss".to_string();
        actor.touch = Some("base:fireball_touch".to_string());
        if !noise2.is_empty() {
            actor.fields.insert("noise2".to_string(), noise2);
        }
    }
    if targetname.is_empty() {
        later(
            game,
            token,
            f(game.host.random() * 5.0 + 3.0),
            "base:fireball_fly",
        );
    }
    Ok(())
}

/// `registerMapCallbacks` (`map-entities.ts`).
pub fn register_map_callbacks(game: &mut Q1EntityServices) -> Result<(), String> {
    let mut h = Q1CallbackHandlers::none();
    h.action = Some(Arc::new(train_next));
    game.named.register("base:train_next", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.action = Some(Arc::new(|game, token| {
        let wait = game.entity(token).map(|e| e.wait).unwrap_or(0.0);
        if wait != 0.0 {
            sound(
                game,
                token,
                if game.entity(token).map(|e| e.sounds == 1.0).unwrap_or(false) {
                    "plats/train2.wav"
                } else {
                    "misc/null.wav"
                },
            );
        }
        let ltime = num(game, token, "ltime");
        game.schedule_at(
            token,
            f(ltime + if wait != 0.0 { wait } else { 0.1 }),
            "base:train_next",
        );
        Ok(())
    }));
    game.named.register("base:train_wait", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.use_ = Some(Arc::new(|game, token, _o, _a| {
        let (state, activated) = game
            .entity(token)
            .map(|e| (e.state.clone(), e.activated))
            .unwrap_or_default();
        if state == "top" && !activated {
            train_next(game, token)
        } else {
            Ok(())
        }
    }));
    game.named.register("base:train_use", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.blocked = Some(Arc::new(|game, token, other| {
        let attack_finished = game.entity(token).map(|e| e.attack_finished).unwrap_or(0.0);
        if game.time < attack_finished {
            return Ok(());
        }
        let now = game.time;
        if let Some(actor) = game.entity_mut(token) {
            actor.attack_finished = f(now + 0.5);
        }
        let damage = game.entity(token).map(|e| e.damage).unwrap_or(2.0);
        game.damage(other, token, Some(token), damage, "crush")
    }));
    game.named.register("base:train_blocked", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.action = Some(Arc::new(|game, token| {
        let target = game
            .entity(token)
            .map(|e| e.target.clone())
            .unwrap_or_default();
        let corner = game.find(&target).into_iter().next();
        let Some(corner) = corner else {
            return Err(format!("Train first target not found: {target}"));
        };
        let next_target = game
            .entity(corner)
            .map(|e| e.target.clone())
            .unwrap_or_default();
        if let Some(actor) = game.entity_mut(token) {
            actor.target = next_target.clone();
            actor.state = "top".to_string();
        }
        let (corigin, cbmin) = game
            .entity(corner)
            .map(|e| (e.origin, e.bounds_min))
            .unwrap_or(([0.0; 3], [0.0; 3]));
        let tbmin = game.entity(token).map(|e| e.bounds_min).unwrap_or([0.0; 3]);
        game.set_origin(token, vsub(corigin, tbmin));
        let _ = cbmin;
        if next_target.is_empty() {
            let ltime = num(game, token, "ltime");
            game.schedule_at(token, f(ltime + 0.1), "base:train_next");
        }
        Ok(())
    }));
    game.named.register("base:train_find", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.touch = Some(Arc::new(|game, token, other, _n| {
        let solid = game
            .entity(token)
            .map(|e| e.solid.clone())
            .unwrap_or_default();
        if solid != "trigger" || !game.host.is_player(other) || game.host.health_of(other) <= 0.0 {
            return Ok(());
        }
        emit(
            game,
            "message",
            if game.edition_rerelease {
                "$qc_got_rune"
            } else {
                "You got the rune!"
            },
            Some(other),
            [0.0, 0.0, 0.0],
        );
        sound(game, token, "misc/runekey.wav");
        let origin = game
            .entity(token)
            .map(|e| e.origin)
            .unwrap_or([0.0, 0.0, 0.0]);
        emit(game, "effect", "pickup", Some(token), origin);
        if let Some(actor) = game.entity_mut(token) {
            actor.solid = "none".to_string();
            actor.model = String::new();
            actor.touch = None;
            actor.classname = String::new();
        }
        // Campaign flags (`base.campaign`) are host state; the actor
        // drop keeps the sigil one-shot (documented remainder).
        Ok(())
    }));
    game.named.register("base:sigil_touch", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.action = Some(Arc::new(|game, token| {
        let origin = game
            .entity(token)
            .map(|e| e.origin)
            .unwrap_or([0.0, 0.0, 0.0]);
        let start = vadd(origin, [0.0, 0.0, 6.0]);
        // Drop trace is host-side; settle to the lifted origin.
        game.set_origin(token, start);
        if let Some(actor) = game.entity_mut(token) {
            actor.velocity = [0.0, 0.0, 0.0];
        }
        Ok(())
    }));
    game.named.register("base:sigil_place", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.use_ = Some(Arc::new(|game, token, _o, _a| shooter_fire(game, token)));
    game.named.register("base:shooter_fire", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.action = Some(Arc::new(|game, token| {
        shooter_fire(game, token)?;
        let wait = game.entity(token).map(|e| e.wait).unwrap_or(1.0);
        later(game, token, wait, "base:shooter_think");
        Ok(())
    }));
    game.named.register("base:shooter_think", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.action = Some(Arc::new(bubble_bob));
    game.named.register("base:bubble_bob", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.touch = Some(Arc::new(|game, token, other, _n| {
        changelevel_touch(game, token, other)
    }));
    game.named.register("base:changelevel_touch", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.action = Some(Arc::new(|game, token| {
        let map = game
            .entity(token)
            .map(|e| e.text("map"))
            .unwrap_or_default();
        emit(game, "intermission", &map, None, [0.0, 0.0, 0.0]);
        Ok(())
    }));
    game.named.register("base:execute_changelevel", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.use_ = Some(Arc::new(|game, token, _o, _a| {
        if let Some(actor) = game.entity_mut(token) {
            actor.frame = 1 - actor.frame;
        }
        Ok(())
    }));
    game.named.register("base:wall_use", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.touch = Some(Arc::new(|game, token, other, _n| {
        if !game.host.is_player(other) {
            return Ok(());
        }
        let value = game
            .entity(token)
            .map(|e| e.message.parse::<i32>().unwrap_or(0))
            .unwrap_or(0)
            .clamp(0, 3);
        // Skill write is campaign host state; the trigger is consumed.
        if let Some(actor) = game.entity_mut(token) {
            actor.fields.insert("skill".to_string(), value.to_string());
        }
        Ok(())
    }));
    game.named.register("base:setskill_touch", h)?;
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
        // `registered` campaign state is host-side; the trigger asks
        // the host and falls through without firing when unregistered.
        let message = game
            .entity(token)
            .map(|e| e.message.clone())
            .unwrap_or_default();
        if !message.is_empty() {
            emit(game, "message", &message, Some(other), [0.0, 0.0, 0.0]);
            sound(game, token, "misc/talk.wav");
        }
        Ok(())
    }));
    game.named.register("base:registered_touch", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.touch = Some(Arc::new(|game, token, other, _n| {
        let monster = game.entity(other);
        let (movement_flags, species, other_sf, grounded) = match monster {
            Some(e) => (
                e.movement_flags,
                e.monster_species.clone(),
                e.spawnflags as i32,
                e.ground.is_some() || (e.movement_flags & 512) != 0,
            ),
            None => return Ok(()),
        };
        if species.is_none() || (movement_flags & 3) != 0 {
            return Ok(());
        }
        let trigger_sf = game.entity(token).map(|e| e.spawnflags as i32).unwrap_or(0);
        if (trigger_sf & 64) != 0 && (other_sf & 64) == 0 {
            return Ok(());
        }
        let movedir = game
            .entity(token)
            .map(|e| e.movedir)
            .unwrap_or([0.0, 0.0, 0.0]);
        let speed = game.entity(token).map(|e| e.speed).unwrap_or(200.0);
        let height = num(game, token, "height");
        let jump_z = if height != 0.0 { height } else { 200.0 };
        if let Some(actor) = game.entity_mut(other) {
            actor.velocity[0] = f(movedir[0] * speed);
            actor.velocity[1] = f(movedir[1] * speed);
            if grounded {
                actor.velocity[2] = jump_z;
                actor.ground = None;
                actor.movement_flags &= !512;
            }
        }
        Ok(())
    }));
    game.named.register("base:monsterjump_touch", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.action = Some(Arc::new(fireball_fly));
    h.use_ = Some(Arc::new(|game, token, _other, _activator| {
        fireball_fly(game, token)
    }));
    game.named.register("base:fireball_fly", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.touch = Some(Arc::new(|game, token, other, _n| {
        let noise2 = game
            .entity(token)
            .map(|e| e.text("noise2"))
            .unwrap_or_default();
        if !noise2.is_empty() {
            sound(game, token, &noise2);
        }
        game.damage(other, token, Some(token), 20.0, "lava")?;
        game.remove(token)
    }));
    game.named.register("base:fireball_touch", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.action = Some(Arc::new(|game, token| {
        let origin = game
            .entity(token)
            .map(|e| e.origin)
            .unwrap_or([0.0, 0.0, 0.0]);
        spawn_bubble(game, origin, [0.0, 0.0, 15.0], false);
        later(
            game,
            token,
            f(game.host.random() + 0.5),
            "base:make_bubbles",
        );
        Ok(())
    }));
    game.named.register("base:make_bubbles", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.action = Some(Arc::new(|game, token| {
        for path in [
            "enfire", "enfstop", "sight1", "sight2", "sight3", "sight4", "pain1",
        ] {
            sound(game, token, &format!("enforcer/{path}.wav"));
        }
        later(game, token, 0.5, "base:noisemaker");
        Ok(())
    }));
    game.named.register("base:noisemaker", h)?;
    Ok(())
}

/// `spawnRemainingMapActor` (`map-entities.ts`).
pub fn spawn_remaining_map_actor(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    let classname = game.classname(token);
    match classname.as_str() {
        "testplayerstart" => Ok(()),
        "viewthing" => {
            if let Some(actor) = game.entity_mut(token) {
                actor.model = "progs/player.mdl".to_string();
            }
            Ok(())
        }
        "trigger_changelevel" => {
            if game
                .entity(token)
                .map(|e| e.text("map").is_empty())
                .unwrap_or(true)
            {
                return Err("changelevel trigger doesn't have map".to_string());
            }
            if let Some(actor) = game.entity_mut(token) {
                actor
                    .fields
                    .insert("killstring".to_string(), "$qc_ks_tried_leave".to_string());
            }
            init_trigger(game, token);
            if let Some(actor) = game.entity_mut(token) {
                actor.touch = Some("base:changelevel_touch".to_string());
            }
            Ok(())
        }
        "func_train" | "misc_teleporttrain" => train(game, token),
        "item_sigil" => sigil(game, token),
        "event_lightning" => {
            if let Some(actor) = game.entity_mut(token) {
                actor.use_ = Some("base:lightning_use".to_string());
            }
            Ok(())
        }
        "func_episodegate" | "func_bossgate" => {
            // Campaign flags are host state; without them the gate
            // stays a solid wall (fail closed, documented remainder).
            if let Some(actor) = game.entity_mut(token) {
                actor.solid = "bsp".to_string();
                actor.movement = "push".to_string();
                actor.angles = [0.0, 0.0, 0.0];
                actor.use_ = Some("base:wall_use".to_string());
            }
            Ok(())
        }
        "func_illusionary" => {
            if let Some(actor) = game.entity_mut(token) {
                actor.angles = [0.0, 0.0, 0.0];
                actor.solid = "none".to_string();
                actor.movement = "none".to_string();
            }
            make_static(game, token)
        }
        "trigger_setskill" => {
            init_trigger(game, token);
            if let Some(actor) = game.entity_mut(token) {
                actor.touch = Some("base:setskill_touch".to_string());
            }
            Ok(())
        }
        "trigger_onlyregistered" => {
            init_trigger(game, token);
            if let Some(actor) = game.entity_mut(token) {
                actor.touch = Some("base:registered_touch".to_string());
            }
            Ok(())
        }
        "trigger_monsterjump" => {
            let angles = game
                .entity(token)
                .map(|e| e.angles)
                .unwrap_or([0.0, 0.0, 0.0]);
            if angles[1] == 0.0 {
                if let Some(actor) = game.entity_mut(token) {
                    actor.angles = [0.0, 360.0, 0.0];
                }
            }
            init_trigger(game, token);
            if let Some(actor) = game.entity_mut(token) {
                if actor.speed == 0.0 {
                    actor.speed = 200.0;
                }
                actor.touch = Some("base:monsterjump_touch".to_string());
            }
            Ok(())
        }
        "trap_spikeshooter" | "trap_shooter" => shooter(game, token),
        "misc_fireball" => {
            let has_targetname = game
                .entity(token)
                .map(|e| !e.targetname.is_empty())
                .unwrap_or(false);
            if let Some(actor) = game.entity_mut(token) {
                actor.classname = "fireball".to_string();
                actor
                    .fields
                    .insert("killstring".to_string(), "$qc_ks_lavaball".to_string());
                if actor.speed == 0.0 {
                    actor.speed = 1000.0;
                }
                if has_targetname {
                    actor.use_ = Some("base:fireball_fly".to_string());
                }
            }
            if !has_targetname {
                later(game, token, game.host.random() * 5.0, "base:fireball_fly");
            }
            Ok(())
        }
        "air_bubbles" => {
            if game.deathmatch != 0 {
                return game.remove(token);
            }
            later(game, token, 1.0, "base:make_bubbles");
            Ok(())
        }
        "light_globe" => {
            if let Some(actor) = game.entity_mut(token) {
                actor.model = "progs/s_light.spr".to_string();
            }
            make_static(game, token)
        }
        "light_torch_small_walltorch"
        | "light_flame_large_yellow"
        | "light_flame_small_yellow"
        | "light_flame_small_white" => {
            if let Some(actor) = game.entity_mut(token) {
                actor.model = if classname == "light_torch_small_walltorch" {
                    "progs/flame.mdl".to_string()
                } else {
                    "progs/flame2.mdl".to_string()
                };
                actor.frame = if classname == "light_flame_large_yellow" {
                    1
                } else {
                    0
                };
            }
            let origin = game
                .entity(token)
                .map(|e| e.origin)
                .unwrap_or([0.0, 0.0, 0.0]);
            emit(game, "ambient", "ambience/fire1.wav", Some(token), origin);
            Ok(())
        }
        "ambient_suck_wind"
        | "ambient_drone"
        | "ambient_flouro_buzz"
        | "ambient_drip"
        | "ambient_comp_hum"
        | "ambient_thunder"
        | "ambient_light_buzz"
        | "ambient_swamp1"
        | "ambient_swamp2" => {
            let path = match classname.as_str() {
                "ambient_suck_wind" => "suck1",
                "ambient_drone" => "drone6",
                "ambient_flouro_buzz" => "buzz1",
                "ambient_drip" => "drip1",
                "ambient_comp_hum" => "comp1",
                "ambient_thunder" => "thunder1",
                "ambient_light_buzz" => "fl_hum1",
                "ambient_swamp1" => "swamp1",
                _ => "swamp2",
            };
            let origin = game
                .entity(token)
                .map(|e| e.origin)
                .unwrap_or([0.0, 0.0, 0.0]);
            emit(
                game,
                "ambient",
                &format!("ambience/{path}.wav"),
                Some(token),
                origin,
            );
            Ok(())
        }
        "misc_noisemaker" => {
            later(game, token, f(0.1 + game.host.random()), "base:noisemaker");
            Ok(())
        }
        other => Err(format!("Unknown base Q1 map class {other}")),
    }
}

// ---------------------------------------------------------------------------
// Base monsters (`base/creatures.ts`, `monsters.ts`,
// `monster-actions.ts`) over `MonsterDriver`.
// ---------------------------------------------------------------------------

/// One pending wizard fast-fire shot (`Q1Creatures.wizardShots` value).
#[derive(Clone, Debug, PartialEq)]
pub struct WizardShotState {
    pub enemy: u64,
    pub right: [f64; 3],
}

/// Registry of live monster drivers (`Q1Creatures.monsters`).
pub struct BaseMonsters {
    pub prefix: String,
    pub drivers: std::collections::HashMap<u64, MonsterDriver>,
    pub wizard_shots: std::collections::HashMap<u64, WizardShotState>,
    pub melee: crate::q1_monsters::HellKnightMelee,
}

impl BaseMonsters {
    pub fn new(prefix: &str) -> BaseMonsters {
        BaseMonsters {
            prefix: prefix.to_string(),
            drivers: std::collections::HashMap::new(),
            wizard_shots: std::collections::HashMap::new(),
            melee: crate::q1_monsters::HellKnightMelee::default(),
        }
    }

    pub fn next_hellknight_melee(&mut self) -> &'static str {
        self.melee.next()
    }

    /// Monster spawn (`Q1Creatures::registerSpecies` + `BaseMonster::spawn`).
    pub fn spawn_monster(&mut self, game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
        let classname = game.classname(token);
        let origin = game
            .entity(token)
            .map(|e| e.origin)
            .unwrap_or([0.0, 0.0, 0.0]);
        let slot = game.entity(token).map(|e| e.slot).unwrap_or(0);
        let driver = MonsterDriver::new(slot, &classname, origin, &self.prefix)?;
        self.spawn_driver(game, token, driver)
    }

    /// Monster spawn with a caller-supplied species row (mission-pack
    /// species): same lifecycle as [`BaseMonsters::spawn_monster`].
    pub fn spawn_monster_as(
        &mut self,
        game: &mut Q1EntityServices,
        token: u64,
        spec: crate::q1_species::Species,
    ) -> Result<(), String> {
        let classname = game.classname(token);
        let origin = game
            .entity(token)
            .map(|e| e.origin)
            .unwrap_or([0.0, 0.0, 0.0]);
        let slot = game.entity(token).map(|e| e.slot).unwrap_or(0);
        let driver = MonsterDriver::new_with_spec(slot, &classname, origin, &self.prefix, spec);
        self.spawn_driver(game, token, driver)
    }

    fn spawn_driver(
        &mut self,
        game: &mut Q1EntityServices,
        token: u64,
        mut driver: MonsterDriver,
    ) -> Result<(), String> {
        driver.skill = game.skill;
        driver.edition_rerelease = game.edition_rerelease;
        let spawnflags = game.entity(token).map(|e| e.spawnflags as i32).unwrap_or(0);
        if driver.species == "zombie" && (spawnflags & 1) != 0 {
            driver.movement_flags |= 1;
        }
        let mut host = LiveMonsterHost {
            game: &mut *game,
            monsters: &mut *self,
        };
        let outcome = driver.spawn(&mut host);
        if let Some(actor) = host_game(&mut host).entity_mut(token) {
            actor.monster_species = Some(driver.species.clone());
            actor.monster_mode = driver.state.mode.clone();
            actor.max_health = driver.health;
            actor.model = format!("progs/{}.mdl", driver.spec().model);
            actor.solid = "slidebox".to_string();
            actor.movement = driver.movement.clone();
            actor.damageable = driver.damageable;
        }
        let _ = outcome;
        self.drivers.insert(token, driver);
        Ok(())
    }
}

fn host_game<'a>(host: &'a mut LiveMonsterHost<'a>) -> &'a mut Q1EntityServices {
    host.game
}

/// `MonsterHost` adapter over `Q1EntityServices` (the `MonsterServices`
/// seam `Q1Creatures`/`BaseMonster` drive in TS). Driver actor ids are
/// entity slots; every query resolves slot -> token over the live table.
/// `move_to_goal`/`walk_move` step the actor origin directly and refuse
/// a step the hull trace blocks: world step physics (droptofloor, ledge
/// checks) stays a host remainder, named here once for both.
pub struct LiveMonsterHost<'a> {
    pub game: &'a mut Q1EntityServices,
    pub monsters: &'a mut BaseMonsters,
}

fn slot_for_token(game: &Q1EntityServices, token: u64) -> Option<u32> {
    game.entity(token).map(|e| e.slot)
}

fn token_for_slot(game: &Q1EntityServices, slot: u32) -> Option<u64> {
    game.entities
        .iter()
        .find(|e| e.slot == slot)
        .map(|e| e.token)
}

impl LiveMonsterHost<'_> {
    fn token(&self, slot: u32) -> Option<u64> {
        token_for_slot(self.game, slot)
    }

    /// `SV_movestep` (`WinQuake/sv_move.c`): flying/swimming monsters trace
    /// directly without stair-stepping; ground monsters probe downward from
    /// `Q1_STEP_HEIGHT` (18u) above to `Q1_STEP_HEIGHT` below the destination
    /// feet, verify horizontal/vertical clearance, and validate floor support
    /// with `check_bottom`.
    fn step_toward(&mut self, token: u64, destination: [f64; 3]) -> bool {
        let Some((slot, origin, bounds_min, movement, flags)) = self.game.entity(token).map(|e| {
            (
                e.slot,
                e.origin,
                e.bounds_min,
                e.movement.clone(),
                e.movement_flags,
            )
        }) else {
            return false;
        };
        // FL_FLY (1) | FL_SWIM (2) or fly movement: do not step up or check_bottom.
        if movement == "fly" || (flags & (1 | 2)) != 0 {
            let trace = self.game.trace(origin, destination, Some(token), false);
            if trace.fraction < 1.0 || trace.start_solid {
                return false;
            }
            self.game.set_origin(token, destination);
            return true;
        }

        // Push down from `Q1_STEP_HEIGHT` above the wished feet position to
        // `Q1_STEP_HEIGHT` below (`WinQuake/sv_move.c:159-189`).
        let feet_z = f(destination[2] + bounds_min[2]);
        let mut probe_start = [destination[0], destination[1], f(feet_z + Q1_STEP_HEIGHT)];
        let probe_end = [destination[0], destination[1], f(feet_z - Q1_STEP_HEIGHT)];
        let mut down = self.game.trace(probe_start, probe_end, Some(token), false);
        if down.start_solid {
            probe_start[2] = feet_z;
            down = self.game.trace(probe_start, probe_end, Some(token), false);
            if down.start_solid {
                return false;
            }
        }
        // FL_PARTIALGROUND = 1024 (`WinQuake/server.h`).
        let partial_ground = (flags & 1024) != 0;
        if down.fraction == 1.0 {
            if partial_ground {
                let clear = self.game.trace(origin, destination, Some(token), false);
                if clear.fraction < 1.0 || clear.start_solid {
                    return false;
                }
                self.game.set_origin(token, destination);
                if let Some(actor) = self.game.entity_mut(token) {
                    actor.ground = None;
                }
                return true;
            }
            return false;
        }

        let landed = [
            destination[0],
            destination[1],
            f(down.end[2] - bounds_min[2]),
        ];
        let clear_z = origin[2].max(landed[2]);
        if clear_z > origin[2] {
            let rise = self
                .game
                .trace(origin, [origin[0], origin[1], clear_z], Some(token), false);
            if rise.fraction < 1.0 || rise.start_solid {
                return false;
            }
        }
        let horiz = self.game.trace(
            [origin[0], origin[1], clear_z],
            [destination[0], destination[1], clear_z],
            Some(token),
            false,
        );
        if horiz.fraction < 1.0 || horiz.start_solid {
            return false;
        }

        self.game.set_origin(token, landed);
        if !self.check_bottom(slot) {
            if partial_ground {
                return true;
            }
            self.game.set_origin(token, origin);
            return false;
        }
        if let Some(actor) = self.game.entity_mut(token) {
            actor.movement_flags &= !1024;
            actor.ground = down.actor;
        }
        true
    }

    /// Create one driver missile record (`createMissile` + the per-kind
    /// touch/movement wiring of its TS launcher).
    fn create_record_missile(&mut self, spawn: &crate::q1_monsters::MissileSpawn) -> u64 {
        let owner = self.token(spawn.owner);
        let token = self.game.create(&spawn.classname, None, None);
        let pitch = crate::q1_weapons::projectile_pitch(spawn.velocity);
        let yaw = crate::q1_types::yaw_for(spawn.velocity);
        if let Some(actor) = self.game.entity_mut(token) {
            actor.owner = owner;
            actor.model = spawn.model.clone();
            actor.solid = "bbox".to_string();
            actor.movement = "flymissile".to_string();
            actor.origin = spawn.origin;
            actor.velocity = spawn.velocity;
            actor.angles = [pitch, yaw, 0.0];
            actor.bounds_min = [0.0, 0.0, 0.0];
            actor.bounds_max = [0.0, 0.0, 0.0];
            actor.angular_velocity = spawn.angular;
            if spawn.projectile != "none" {
                actor.projectile = Some(spawn.projectile.clone());
            }
        }
        self.game.schedule(token, spawn.lifetime, "SUB_Remove");
        let rerelease = self.game.edition_rerelease;
        match spawn.classname.as_str() {
            "spike" | "superspike" | "super_spike" | "wizard_spike" | "knight_spike"
            | "chthon_lavaball" => {
                if let Some(actor) = self.game.entity_mut(token) {
                    actor.touch = Some("projectile_touch".to_string());
                    if spawn.classname == "knight_spike" && rerelease {
                        actor.effects |= 64;
                    }
                }
            }
            "enforcer_laser" => {
                if let Some(actor) = self.game.entity_mut(token) {
                    actor.effects = 8;
                    actor.touch = Some("base:laser_touch".to_string());
                }
            }
            "ogre_grenade" => {
                if let Some(actor) = self.game.entity_mut(token) {
                    actor.movement = "bounce".to_string();
                    actor.touch = Some("base:ogre_grenade_touch".to_string());
                    if rerelease {
                        actor.effects |= 64;
                    }
                }
                self.game
                    .schedule(token, spawn.lifetime, "base:ogre_grenade_explode");
            }
            "zombie_grenade" => {
                if let Some(actor) = self.game.entity_mut(token) {
                    actor.movement = "bounce".to_string();
                    actor.touch = Some("base:zombie_grenade_touch".to_string());
                }
            }
            "vore_ball" => {
                // TS `projectileTargets`: the owner's current enemy.
                let enemy = owner
                    .and_then(|owner_token| self.game.entity(owner_token))
                    .and_then(|e| e.monster_enemy);
                if let Some(actor) = self.game.entity_mut(token) {
                    actor.touch = Some("base:vore_touch".to_string());
                    if let Some(enemy) = enemy {
                        actor
                            .fields
                            .insert("base.voreEnemy".to_string(), format!("{enemy}"));
                    }
                }
                let distance = enemy
                    .and_then(|enemy_token| self.game.entity(enemy_token).map(|e| e.origin))
                    .map(|target| vlen(vsub(target, spawn.origin)))
                    .unwrap_or(0.0);
                self.game.schedule(
                    token,
                    crate::q1_projectiles::vor_ball_delay(distance),
                    "base:vore_home",
                );
            }
            "meat_spray" => {
                if let Some(actor) = self.game.entity_mut(token) {
                    actor.solid = "none".to_string();
                    actor.movement = "bounce".to_string();
                }
            }
            _ => {}
        }
        self.game.link(token);
        token
    }
}

impl MonsterHost for LiveMonsterHost<'_> {
    fn time(&self) -> f64 {
        self.game.time
    }
    fn health(&self, actor: u32) -> f64 {
        self.token(actor)
            .map(|token| self.game.health(token))
            .unwrap_or(0.0)
    }
    fn is_player(&self, actor: u32) -> bool {
        self.token(actor)
            .map(|token| self.game.host.is_player(token))
            .unwrap_or(false)
    }
    fn random(&mut self) -> f64 {
        self.game.host.random()
    }
    fn body_origin(&self, actor: u32) -> [f64; 3] {
        self.token(actor)
            .and_then(|token| self.game.entity(token).map(|e| e.origin))
            .unwrap_or([0.0, 0.0, 0.0])
    }
    fn velocity(&self, actor: u32) -> [f64; 3] {
        self.token(actor)
            .and_then(|token| self.game.entity(token).map(|e| e.velocity))
            .unwrap_or([0.0, 0.0, 0.0])
    }
    fn players(&self) -> Vec<u32> {
        self.game
            .entities
            .iter()
            .filter(|e| self.game.host.is_player(e.token))
            .map(|e| e.slot)
            .collect()
    }
    fn visible(&self, from: [f64; 3], to: [f64; 3]) -> bool {
        self.game.line_of_sight(from, to)
    }
    fn clear_shot(&self, from: [f64; 3], to: [f64; 3]) -> bool {
        self.game.trace(from, to, None, true).fraction == 1.0
    }
    fn can_damage(&self, target: u32, attacker: u32) -> bool {
        match (self.token(target), self.token(attacker)) {
            (Some(target), Some(attacker)) => self.game.can_damage(target, attacker),
            _ => false,
        }
    }
    fn classname(&self, actor: u32) -> String {
        self.token(actor)
            .map(|token| self.game.classname(token))
            .unwrap_or_default()
    }
    fn play_sound(&mut self, entity: u32, path: &str) {
        if let Some(token) = self.token(entity) {
            sound(self.game, token, path);
        }
    }
    fn schedule_frame(&mut self, entity: u32, delay: f64) {
        if let Some(token) = self.token(entity) {
            let name = format!("{}:monster_frame", self.monsters.prefix);
            self.game.schedule(token, delay, &name);
        }
    }
    fn move_to_goal(&mut self, entity: u32, goal: u32, distance: i32) {
        let (Some(token), Some(goal_token)) = (self.token(entity), self.token(goal)) else {
            return;
        };
        let origin = self
            .game
            .entity(token)
            .map(|e| e.origin)
            .unwrap_or([0.0; 3]);
        let target = self
            .game
            .entity(goal_token)
            .map(|e| e.origin)
            .unwrap_or([0.0; 3]);
        let delta = vsub(target, origin);
        let length = vlen(delta);
        if length == 0.0 {
            return;
        }
        let step = (distance as f64).min(length);
        let destination = vadd(origin, vscale(delta, f(step / length)));
        self.step_toward(token, destination);
    }
    fn walk_move(&mut self, entity: u32, yaw: f64, distance: i32) -> bool {
        let Some(token) = self.token(entity) else {
            return false;
        };
        let origin = self
            .game
            .entity(token)
            .map(|e| e.origin)
            .unwrap_or([0.0; 3]);
        let radians = yaw * std::f64::consts::PI / 180.0;
        let destination = [
            f(origin[0] + radians.cos() * distance as f64),
            f(origin[1] + radians.sin() * distance as f64),
            origin[2],
        ];
        self.step_toward(token, destination)
    }
    fn deal_damage(&mut self, target: u32, attacker: u32, damage: f64) {
        if let (Some(target), Some(attacker)) = (self.token(target), self.token(attacker)) {
            let _ = self
                .game
                .damage(target, attacker, Some(attacker), damage, "");
        }
    }
    fn radius_damage(&mut self, inflictor: u32, attacker: u32, amount: f64) {
        if let (Some(inflictor), Some(attacker)) = (self.token(inflictor), self.token(attacker)) {
            let _ = self
                .game
                .radius_damage(inflictor, Some(attacker), amount, None, "");
        }
    }
    fn set_health(&mut self, actor: u32, health: i32) {
        if let Some(token) = self.token(actor) {
            self.game.set_health(token, health as f64);
        }
    }
    fn set_velocity(&mut self, actor: u32, velocity: [f64; 3]) {
        if let Some(token) = self.token(actor) {
            if let Some(entity) = self.game.entity_mut(token) {
                entity.velocity = velocity;
                entity.ground = None;
            }
        }
    }
    fn remove_entity(&mut self, actor: u32) {
        if let Some(token) = self.token(actor) {
            let _ = self.game.remove(token);
        }
    }
    fn emit_effect(&mut self, effect: &crate::q1_monsters::EffectSpawn) {
        let owner = effect.owner.and_then(|slot| self.token(slot));
        emit(self.game, "effect", &effect.kind, owner, effect.origin);
    }
    fn spawn_missile(&mut self, spawn: &crate::q1_monsters::MissileSpawn) {
        self.create_record_missile(spawn);
    }
    fn spawn_backpack(&mut self, spawn: &crate::q1_monsters::BackpackSpawn) {
        // The driver already applied `backpack_origin`; drop in place.
        drop_backpack_at(
            self.game,
            spawn.origin,
            None,
            spawn.shells,
            spawn.nails,
            spawn.rockets,
            spawn.cells,
        );
    }
    fn spawn_wizard_shot(&mut self, shot: &crate::q1_monsters::WizardShot) {
        // `wizardFast` (`monster-actions.ts`): a timer actor owned by the
        // wizard currently hunting `shot.enemy` (the record carries no
        // owner; the live actor's `monster_enemy` names it).
        let enemy = self.token(shot.enemy);
        let owner = self
            .game
            .entities
            .iter()
            .find(|e| e.monster_species.as_deref() == Some("wizard") && e.monster_enemy == enemy)
            .or_else(|| {
                self.game
                    .entities
                    .iter()
                    .find(|e| e.monster_species.as_deref() == Some("wizard"))
            })
            .map(|e| e.token);
        let timer = self.game.create("wizard_fastfire", None, None);
        if let Some(actor) = self.game.entity_mut(timer) {
            actor.owner = owner;
            actor.origin = shot.origin;
        }
        if let Some(enemy) = enemy {
            self.monsters.wizard_shots.insert(
                timer,
                WizardShotState {
                    enemy,
                    right: shot.right,
                },
            );
        }
        self.game
            .schedule(timer, shot.delay, "base:wizard_fastfire");
    }
    fn fire_lightning(&mut self, beam: &crate::q1_monsters::LightningBeam) {
        let owner = self.token(beam.owner);
        emit(
            self.game,
            "beam",
            &format!("lightning1:{:?}:{:?}", beam.start, beam.end),
            owner,
            beam.start,
        );
    }
    fn is_live(&self, actor: u32) -> bool {
        self.token(actor)
            .map(|token| self.game.is_live(token))
            .unwrap_or(false)
    }
    fn check_bottom(&self, actor: u32) -> bool {
        // `checkBottom` (`monsters.ts` / `q1_monster_decisions` shape)
        // over the services table: the center shaft plus the four
        // corners, traced with `game.trace` against the actor bounds,
        // with `Q1_STEP_HEIGHT` tolerance between the center hit and
        // each corner hit. Fails closed with no blocker: BSP point
        // traces stay with `Q1MonsterWorldHost`.
        let Some(token) = self.token(actor) else {
            return false;
        };
        let Some(entity) = self.game.entity(token) else {
            return false;
        };
        let minimum = vadd(entity.origin, entity.bounds_min);
        let maximum = vadd(entity.origin, entity.bounds_max);
        let middle = [
            f((minimum[0] + maximum[0]) * 0.5),
            f((minimum[1] + maximum[1]) * 0.5),
            minimum[2],
        ];
        let end_z = f(minimum[2] - 2.0 * Q1_STEP_HEIGHT);
        let middle_trace =
            self.game
                .trace(middle, [middle[0], middle[1], end_z], Some(token), false);
        if middle_trace.fraction == 1.0 {
            return false;
        }
        let middle_height = middle_trace.end[2];
        for &x in &[minimum[0], maximum[0]] {
            for &y in &[minimum[1], maximum[1]] {
                let corner = self
                    .game
                    .trace([x, y, minimum[2]], [x, y, end_z], Some(token), false);
                if corner.fraction == 1.0 || middle_height - corner.end[2] > Q1_STEP_HEIGHT {
                    return false;
                }
            }
        }
        true
    }
    fn is_grounded(&self, actor: u32) -> bool {
        self.token(actor)
            .and_then(|token| self.game.entity(token))
            .map(|entity| entity.ground.is_some())
            .unwrap_or(false)
    }
    fn body_angles(&self, actor: u32) -> [f64; 3] {
        self.token(actor)
            .and_then(|token| self.game.entity(token))
            .map(|entity| entity.angles)
            .unwrap_or([0.0, 0.0, 0.0])
    }
    fn set_origin(&mut self, actor: u32, origin: [f64; 3]) {
        if let Some(token) = self.token(actor) {
            self.game.set_origin(token, origin);
        }
    }
    fn add_total_monsters(&mut self, count: i32) {
        self.game.total_monsters += count;
    }
    fn trace_lightning_lane(
        &mut self,
        owner: u32,
        start: [f64; 3],
        end: [f64; 3],
        _enemy_hint: Option<u32>,
    ) -> Option<u32> {
        let owner_token = self.token(owner);
        let trace = self.game.trace(start, end, owner_token, true);
        let victim_token = trace.actor?;
        if self.game.can_take_damage(victim_token) {
            emit(
                self.game,
                "particles",
                &format!(
                    "{}",
                    crate::q1_weapons2::lightning_color(self.game.is_mg3())
                ),
                Some(victim_token),
                trace.end,
            );
        }
        slot_for_token(self.game, victim_token)
    }
    fn fire_bullets(
        &mut self,
        shooter: u32,
        _origin: [f64; 3],
        yaw: f64,
        direction: [f64; 3],
        count: i32,
        spread: [f64; 3],
        _damage_per_pellet: f64,
        _enemy_hint: Option<u32>,
    ) {
        if let Some(shooter_token) = self.token(shooter) {
            let _ = crate::q1_weapons::fire_bullets(
                self.game,
                shooter_token,
                direction,
                [0.0, yaw, 0.0],
                count,
                spread[0],
                spread[1],
                "shotgun",
            );
        }
    }
}

/// `registerMonsterCallbacks` (`monsters.ts` + `creatures.ts` legacy +
/// `monster-actions.ts` `monsterJumpTouch` / `wizardFastFire`).
/// Driver-backed handlers look the driver up by token; actors with no
/// driver (host-spawned) are rejected (`Missing Q1 monster controller`).
/// All ten callbacks are registered: monster_frame, monster_route,
/// monster_start, monster_stand, monster_found, monster_pain, monster_die,
/// monster_use, boss_awake, monster_jump_touch.
pub fn register_base_monster_callbacks(
    game: &mut Q1EntityServices,
    monsters: Arc<std::sync::Mutex<BaseMonsters>>,
) -> Result<(), String> {
    let prefix = monsters.lock().unwrap().prefix.clone();
    let monster_frame = format!("{prefix}:monster_frame");
    let monster_route = format!("{prefix}:monster_route");
    let monster_start = format!("{prefix}:monster_start");
    let monster_stand = format!("{prefix}:monster_stand");
    let monster_found = format!("{prefix}:monster_found");
    let monster_pain = format!("{prefix}:monster_pain");
    let monster_die = format!("{prefix}:monster_die");
    let monster_use = format!("{prefix}:monster_use");
    let boss_awake = format!("{prefix}:boss_awake");
    let monster_jump = format!("{prefix}:monster_jump_touch");

    // monster_frame: play nextFrame
    {
        let mut h = Q1CallbackHandlers::none();
        let m = monsters.clone();
        h.action = Some(Arc::new(move |game, token| {
            let mut guard = m.lock().unwrap();
            let Some(mut driver) = guard.drivers.remove(&token) else {
                return Err(format!(
                    "Missing Q1 monster controller for {}",
                    game.classname(token)
                ));
            };
            let next = driver.next_frame.clone();
            let classic = !game.edition_rerelease;
            let mut host = LiveMonsterHost {
                game: &mut *game,
                monsters: &mut guard,
            };
            let _ = driver.play(&mut host, &next, classic);
            let enemy_token = driver
                .state
                .enemy
                .and_then(|slot| token_for_slot(game, slot));
            if let Some(actor) = game.entity_mut(token) {
                actor.monster_mode = driver.state.mode.clone();
                actor.monster_enemy = enemy_token;
            }
            guard.drivers.insert(token, driver);
            Ok(())
        }));
        game.named.register(&monster_frame, h)?;
    }
    // monster_route: updateRoute + idealYaw facing
    {
        let mut h = Q1CallbackHandlers::none();
        let m = monsters.clone();
        h.action = Some(Arc::new(move |game, token| {
            let mut guard = m.lock().unwrap();
            let Some(mut driver) = guard.drivers.remove(&token) else {
                return Err(format!(
                    "Missing Q1 monster controller for {}",
                    game.classname(token)
                ));
            };
            // Resolve route goal from driver.state.path via game.find
            let route_token = if driver.state.path.is_empty() {
                None
            } else {
                game.find(&driver.state.path).into_iter().next()
            };
            let route_slot = route_token.and_then(|t| slot_for_token(game, t));
            // Need pause_until already set via set_route; here just update_route
            let mut host = LiveMonsterHost {
                game: &mut *game,
                monsters: &mut guard,
            };
            driver.update_route(&mut host, route_slot);
            if let Some(goal_token) = route_token {
                let target_origin = game
                    .entity(goal_token)
                    .map(|e| e.origin)
                    .unwrap_or([0.0; 3]);
                let my_origin = game.entity(token).map(|e| e.origin).unwrap_or([0.0; 3]);
                let delta = [
                    target_origin[0] - my_origin[0],
                    target_origin[1] - my_origin[1],
                    target_origin[2] - my_origin[2],
                ];
                driver.ideal_yaw = crate::q1_types::yaw_for(delta);
            }
            guard.drivers.insert(token, driver);
            Ok(())
        }));
        game.named.register(&monster_route, h)?;
    }
    // monster_start: spawn -> start lifecycle (droptofloor + stand/walk)
    {
        let mut h = Q1CallbackHandlers::none();
        let m = monsters.clone();
        h.action = Some(Arc::new(move |game, token| {
            let mut guard = m.lock().unwrap();
            let Some(mut driver) = guard.drivers.remove(&token) else {
                return Err(format!(
                    "Missing Q1 monster controller for {}",
                    game.classname(token)
                ));
            };
            let path = driver.state.path.clone();
            let path_corner = if path.is_empty() {
                false
            } else {
                game.find(&path)
                    .into_iter()
                    .next()
                    .map(|t| game.classname(t) == "path_corner")
                    .unwrap_or(false)
            };
            let mut host = LiveMonsterHost {
                game: &mut *game,
                monsters: &mut guard,
            };
            driver.start(&mut host, path_corner);
            if let Some(actor) = game.entity_mut(token) {
                actor.attack_finished = driver.state.attack_finished;
                actor.damageable = driver.damageable;
                actor.monster_mode = driver.state.mode.clone();
            }
            guard.drivers.insert(token, driver);
            Ok(())
        }));
        game.named.register(&monster_start, h)?;
    }
    // monster_stand: stand frame
    {
        let mut h = Q1CallbackHandlers::none();
        let m = monsters.clone();
        h.action = Some(Arc::new(move |game, token| {
            let mut guard = m.lock().unwrap();
            let Some(mut driver) = guard.drivers.remove(&token) else {
                return Err(format!(
                    "Missing Q1 monster controller for {}",
                    game.classname(token)
                ));
            };
            let stand = driver.spec().stand.to_string();
            let classic = !game.edition_rerelease;
            let mut host = LiveMonsterHost {
                game: &mut *game,
                monsters: &mut guard,
            };
            let _ = driver.play(&mut host, &stand, classic);
            guard.drivers.insert(token, driver);
            Ok(())
        }));
        game.named.register(&monster_stand, h)?;
    }
    // monster_found: if enemy != null then found(enemy)
    {
        let mut h = Q1CallbackHandlers::none();
        let m = monsters.clone();
        h.action = Some(Arc::new(move |game, token| {
            let mut guard = m.lock().unwrap();
            let Some(mut driver) = guard.drivers.remove(&token) else {
                return Err(format!(
                    "Missing Q1 monster controller for {}",
                    game.classname(token)
                ));
            };
            if let Some(enemy) = driver.state.enemy {
                let mut host = LiveMonsterHost {
                    game: &mut *game,
                    monsters: &mut guard,
                };
                driver.found(&mut host, enemy);
                let enemy_token = token_for_slot(game, enemy);
                if let Some(actor) = game.entity_mut(token) {
                    actor.monster_enemy = enemy_token;
                    actor.monster_mode = driver.state.mode.clone();
                }
            }
            guard.drivers.insert(token, driver);
            Ok(())
        }));
        game.named.register(&monster_found, h)?;
    }
    // monster_pain: pain + nightmare +5 extend
    {
        let mut h = Q1CallbackHandlers::none();
        let m = monsters.clone();
        h.pain = Some(Arc::new(
            move |game, token, attacker: Option<u64>, damage: f64| {
                let mut guard = m.lock().unwrap();
                let Some(mut driver) = guard.drivers.remove(&token) else {
                    return Err(format!(
                        "Missing Q1 monster controller for {}",
                        game.classname(token)
                    ));
                };
                let attacker_slot = attacker.and_then(|a| slot_for_token(game, a));
                let skill = game.skill;
                let time_now = game.time;
                let mut host = LiveMonsterHost {
                    game: &mut *game,
                    monsters: &mut guard,
                };
                // Use driver.health field for pain frame logic
                driver.pain(&mut host, attacker_slot, damage, skill);
                if skill == 3 {
                    driver.state.pain_finished = crate::q1_entity::f(time_now + 5.0);
                    if let Some(actor) = host_game(&mut host).entity_mut(token) {
                        // actor field painFinished mirroring
                        actor.fields.insert(
                            "painFinished".to_string(),
                            format!("{}", driver.state.pain_finished),
                        );
                    }
                }
                guard.drivers.insert(token, driver);
                Ok(())
            },
        ));
        game.named.register(&monster_pain, h)?;
    }
    // monster_die: die(attacker)
    {
        let mut h = Q1CallbackHandlers::none();
        let m = monsters.clone();
        h.die = Some(Arc::new(move |game, token, attacker: Option<u64>| {
            let mut guard = m.lock().unwrap();
            let Some(mut driver) = guard.drivers.remove(&token) else {
                return Err(format!(
                    "Missing Q1 monster controller for {}",
                    game.classname(token)
                ));
            };
            let attacker_slot = attacker.and_then(|a| slot_for_token(game, a));
            let was_counted = driver.counted_death;
            let mut gibs = Vec::new();
            {
                let mut host = LiveMonsterHost {
                    game: &mut *game,
                    monsters: &mut guard,
                };
                let _ = driver.die(&mut host, attacker_slot, &mut |model| {
                    gibs.push(model.to_string());
                });
            }
            if !was_counted && driver.counted_death {
                game.record_monster_kill(token, attacker);
            }
            if !gibs.is_empty() {
                let origin = game.entity(token).map(|e| e.origin).unwrap_or([0.0; 3]);
                let damage = game.health(token);
                if let Some(head) = driver.spec().head {
                    let _ = throw_head(game, token, head, damage);
                }
                for model in &gibs {
                    let _ = throw_gib(game, origin, model, damage);
                }
            }
            guard.drivers.insert(token, driver);
            Ok(())
        }));
        game.named.register(&monster_die, h)?;
    }
    // monster_use: mission use gate else pickup-player found schedule
    {
        let mut h = Q1CallbackHandlers::none();
        let m = monsters.clone();
        h.use_ = Some(Arc::new(
            move |game, token, _other, activator: Option<u64>| {
                let mut guard = m.lock().unwrap();
                let Some(mut driver) = guard.drivers.remove(&token) else {
                    return Err(format!(
                        "Missing Q1 monster controller for {}",
                        game.classname(token)
                    ));
                };
                // TS: if mission?.use(activator)===true return; else if enemy!==null etc return; else set enemy and schedule found
                // LiveMonsterHost has no mission gate; treat as no mission.
                if driver.state.enemy.is_some() {
                    guard.drivers.insert(token, driver);
                    return Ok(());
                }
                let Some(act) = activator else {
                    guard.drivers.insert(token, driver);
                    return Ok(());
                };
                if !game.host.is_player(act) {
                    guard.drivers.insert(token, driver);
                    return Ok(());
                }
                let Some(act_slot) = slot_for_token(game, act) else {
                    guard.drivers.insert(token, driver);
                    return Ok(());
                };
                // invisible/notarget check via host seam not available; assume eligible.
                driver.state.enemy = Some(act_slot);
                let found_name = format!("{prefix}:monster_found");
                // Schedule found after 0.1
                let found_clone = found_name.clone();
                game.schedule(token, 0.1, &found_clone);
                guard.drivers.insert(token, driver);
                Ok(())
            },
        ));
        game.named.register(&monster_use, h)?;
    }
    // boss_awake: boss riser
    {
        let mut h = Q1CallbackHandlers::none();
        let m = monsters.clone();
        h.use_ = Some(Arc::new(
            move |game, token, _other, activator: Option<u64>| {
                let mut guard = m.lock().unwrap();
                let Some(mut driver) = guard.drivers.remove(&token) else {
                    return Err(format!(
                        "Missing Q1 monster controller for {}",
                        game.classname(token)
                    ));
                };
                let skill = game.skill;
                let boss_health = if skill == 0 { 1.0 } else { 3.0 };
                if let Some(actor) = game.entity_mut(token) {
                    actor.model = "progs/boss.mdl".to_string();
                    actor.solid = "slidebox".to_string();
                    actor.damageable = false;
                    actor.max_health = boss_health;
                }
                // setHealth via host (stub) + driver health
                driver.health = boss_health;
                if let Some(act) = activator {
                    driver.state.enemy = slot_for_token(game, act);
                }
                emit(
                    game,
                    "effect",
                    "lava-splash",
                    Some(token),
                    game.entity(token).map(|e| e.origin).unwrap_or([0.0; 3]),
                );
                let classic = !game.edition_rerelease;
                let mut host = LiveMonsterHost {
                    game: &mut *game,
                    monsters: &mut guard,
                };
                let _ = driver.play(&mut host, "boss_rise1", classic);
                guard.drivers.insert(token, driver);
                Ok(())
            },
        ));
        game.named.register(&boss_awake, h)?;
    }
    // monster_jump_touch: airborne damage + landing
    {
        let mut h = Q1CallbackHandlers::none();
        let m = monsters.clone();
        h.touch = Some(Arc::new(move |game, token, other, _normal| {
            let mut guard = m.lock().unwrap();
            let Some(mut driver) = guard.drivers.remove(&token) else {
                return Err(format!(
                    "Missing Q1 monster controller for {}",
                    game.classname(token)
                ));
            };
            if let Some(other_slot) = slot_for_token(game, other) {
                let mut host = LiveMonsterHost {
                    game: &mut *game,
                    monsters: &mut guard,
                };
                driver.monster_jump_touch(&mut host, other_slot);
            }
            guard.drivers.insert(token, driver);
            Ok(())
        }));
        game.named.register(&monster_jump, h)?;
    }
    // wizard_fastfire: `wizardFastFire` (`monster-actions.ts`, registered
    // by `Q1Creatures` in TS), including the bloody-nightmare extra
    // spread spikes via the `q1_monster_actions` kernels. The name is
    // shared across prefixes (timers schedule `base:wizard_fastfire`),
    // so only the first registry installs it.
    if !game.named.contains("base:wizard_fastfire") {
        let mut h = Q1CallbackHandlers::none();
        let m = monsters.clone();
        h.action = Some(Arc::new(move |game, token| {
            let shot = m.lock().unwrap().wizard_shots.remove(&token);
            let Some(shot) = shot else {
                return Err("Wizard shot has no source target".to_string());
            };
            let owner = game.entity(token).and_then(|e| e.owner);
            let origin = game.entity(token).map(|e| e.origin).unwrap_or([0.0; 3]);
            if let Some(owner) = owner {
                if game.health(owner) > 0.0 && game.contains(shot.enemy) {
                    let owner_origin = game.entity(owner).map(|e| e.origin).unwrap_or([0.0; 3]);
                    emit(game, "effect", "muzzleflash", Some(owner), owner_origin);
                    let target = game
                        .entity(shot.enemy)
                        .map(|e| e.origin)
                        .unwrap_or([0.0; 3]);
                    let direction =
                        vnormalize(vsub(vsub(target, vscale(shot.right, 13.0)), origin));
                    sound(game, token, "wizard/wattack.wav");
                    launch_spike(
                        game,
                        Some(owner),
                        origin,
                        vscale(direction, 600.0),
                        "wizard",
                    );
                    // Bloody-nightmare extra spread spikes: `makeVectors`
                    // basis from the target angles (rerelease negates the
                    // pitch), then the spread kernels.
                    if base_bloody_nightmare(game) {
                        let target_angles = game
                            .entity(shot.enemy)
                            .map(|e| e.angles)
                            .unwrap_or([0.0; 3]);
                        let effective = if game.edition_rerelease {
                            [-target_angles[0], target_angles[1], target_angles[2]]
                        } else {
                            target_angles
                        };
                        let basis = crate::q1_types::vectors(effective);
                        let count =
                            crate::q1_monster_actions::wizard_fast_extra_count(game.host.random());
                        for remaining in (1..=count).rev() {
                            let side = crate::q1_monster_actions::wizard_fast_spread_side(
                                game.host.random(),
                                game.host.random(),
                            );
                            let lift = crate::q1_monster_actions::wizard_fast_lift(
                                game.host.random(),
                                game.host.random(),
                            );
                            let spread = crate::q1_monster_actions::wizard_fast_spread(
                                direction,
                                basis.right,
                                basis.up,
                                side,
                                lift,
                            );
                            let speed = crate::q1_monster_actions::wizard_fast_spread_speed(
                                remaining,
                                game.host.random(),
                            );
                            launch_spike(
                                game,
                                Some(owner),
                                origin,
                                vscale(spread, speed),
                                "wizard2",
                            );
                        }
                    }
                }
            }
            game.remove(token)
        }));
        game.named.register("base:wizard_fastfire", h)?;
    }
    Ok(())
}

/// Electrode pair for a lightning use (`target == "lightning"`).
fn lightning_electrodes(game: &Q1EntityServices) -> Vec<u64> {
    game.entities
        .iter()
        .filter(|e| e.target == "lightning")
        .map(|e| e.token)
        .collect()
}

/// Stored firing window for a lightning entity (`base.lightningEnd`).
fn lightning_end(game: &Q1EntityServices, token: u64) -> f64 {
    game.entity(token)
        .map(|e| e.number("base.lightningEnd"))
        .unwrap_or(-1.0)
}

/// Stored electrode pair (`base.electrode1` / `base.electrode2`).
fn lightning_stored_pair(game: &Q1EntityServices, token: u64) -> Option<(u64, u64)> {
    let (first, second) = game
        .entity(token)
        .map(|e| (e.number("base.electrode1"), e.number("base.electrode2")))
        .unwrap_or((0.0, 0.0));
    if first == 0.0 || second == 0.0 {
        None
    } else {
        Some((first as u64, second as u64))
    }
}

/// `doorDown` (`movers.ts`): sound, state down, health, calc move out.
fn electrode_door_down(game: &mut Q1EntityServices, token: u64) {
    sound(
        game,
        token,
        crate::q1_doors::door_sound(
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
    let (speed, pos1) = game
        .entity(token)
        .map(|e| (e.speed, e.pos1))
        .unwrap_or((0.0, [0.0; 3]));
    let _ = game.calc_move(token, pos1, speed, "door_hit_bottom");
}

/// `fireLightning` (`provider.ts`): beam while the window is open,
/// otherwise pull both electrode doors down.
fn fire_lightning_now(game: &mut Q1EntityServices, token: u64) {
    let Some((first, second)) = lightning_stored_pair(game, token) else {
        return;
    };
    if game.time >= lightning_end(game, token) {
        electrode_door_down(game, first);
        electrode_door_down(game, second);
        return;
    }
    let body = |token: u64| {
        game.entity(token)
            .map(|e| (e.origin, e.bounds_min, e.bounds_max))
            .unwrap_or(([0.0; 3], [0.0; 3], [0.0; 3]))
    };
    let (a_origin, a_min, a_max) = body(first);
    let (b_origin, b_min, b_max) = body(second);
    let p1 = [
        f((a_min[0] + a_max[0]) * 0.5 + a_origin[0]),
        f((a_min[1] + a_max[1]) * 0.5 + a_origin[1]),
        f(a_origin[2] + a_min[2] - 16.0),
    ];
    let mut p2 = [
        f((b_min[0] + b_max[0]) * 0.5 + b_origin[0]),
        f((b_min[1] + b_max[1]) * 0.5 + b_origin[1]),
        f(b_origin[2] + b_min[2] - 16.0),
    ];
    let delta = vsub(p2, p1);
    let direction = vnormalize(delta);
    p2 = vsub(p2, vscale(direction, 100.0));
    emit(
        game,
        "beam",
        &format!("lightning3:{p1:?}:{p2:?}"),
        Some(token),
        p1,
    );
    game.schedule(token, 0.1, "base:lightning_fire");
}

/// `hasFinishedFinale` over the world actor (`base.finaleFinished`).
pub fn has_finished_finale_live(game: &Q1EntityServices) -> bool {
    game.world_token
        .and_then(|world| game.entity(world))
        .map(|e| e.number("base.finaleFinished") != 0.0)
        .unwrap_or(false)
}

/// Mark the finale finished (`finishFinale` fired `old_thrash20`).
pub fn mark_finale_finished_live(game: &mut Q1EntityServices) {
    if let Some(world) = game.world_token {
        if let Some(actor) = game.entity_mut(world) {
            actor
                .fields
                .insert("base.finaleFinished".to_string(), "1".to_string());
        }
    }
}

/// Finale / lightning named callbacks (`provider.ts`).
/// `base:lightning_use` / `base:lightning_fire` reproduce the
/// pair-state + 1s window over actor states; the beam emit and door
/// pull-down reuse the mover's `door_down`.
pub fn register_lightning_finale_callbacks(game: &mut Q1EntityServices) -> Result<(), String> {
    let mut h = Q1CallbackHandlers::none();
    h.use_ = Some(Arc::new(|game, token, _o, activator| {
        // TS gate: a second use inside the window is a no-op.
        if lightning_end(game, token) >= game.time + 1.0 {
            return Ok(());
        }
        // Electrode pair lookup (`target == "lightning"`).
        let electrodes = lightning_electrodes(game);
        let (Some(&first), Some(&second)) = (electrodes.first(), electrodes.get(1)) else {
            return Ok(());
        };
        let (first_state, second_state) = (
            game.entity(first)
                .map(|e| e.state.clone())
                .unwrap_or_default(),
            game.entity(second)
                .map(|e| e.state.clone())
                .unwrap_or_default(),
        );
        if first_state != second_state || (first_state != "top" && first_state != "bottom") {
            return Ok(());
        }
        game.cancel(first);
        game.cancel(second);
        let end = f(game.time + 1.0);
        if let Some(actor) = game.entity_mut(token) {
            actor
                .fields
                .insert("base.lightningEnd".to_string(), format!("{end}"));
            actor
                .fields
                .insert("base.electrode1".to_string(), format!("{first}"));
            actor
                .fields
                .insert("base.electrode2".to_string(), format!("{second}"));
        }
        sound(game, token, "misc/power.wav");
        fire_lightning_now(game, token);
        // Boss shock: the species-`boss` monster takes the activator as
        // its enemy and 1 damage on a top pair.
        let boss = game
            .entities
            .iter()
            .find(|e| {
                e.monster_species.as_deref() == Some("boss")
                    || e.classname == "monster_boss"
                    || e.classname == "monster_boss_final"
            })
            .map(|e| e.token);
        if let Some(boss_token) = boss {
            if let Some(actor) = game.entity_mut(boss_token) {
                actor.monster_enemy = activator;
            }
            if first_state == "top" && game.host.health_of(boss_token) > 0.0 {
                sound(game, boss_token, "boss1/pain.wav");
                let reduced = game.host.health_of(boss_token) - 1.0;
                game.set_health(boss_token, reduced);
                let shock = crate::q1_base_monsters::boss_shock_frame(reduced as i32);
                emit(
                    game,
                    "boss-shock",
                    shock,
                    Some(boss_token),
                    game.entity(boss_token)
                        .map(|e| e.origin)
                        .unwrap_or([0.0; 3]),
                );
            }
        }
        Ok(())
    }));
    game.named.register("base:lightning_use", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.action = Some(Arc::new(|game, token| {
        fire_lightning_now(game, token);
        Ok(())
    }));
    game.named.register("base:lightning_fire", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.action = Some(Arc::new(|game, token| {
        let owner = game.entity(token).and_then(|e| e.owner);
        let origin = owner
            .and_then(|o| game.entity(o).map(|e| e.origin))
            .unwrap_or([0.0, 0.0, 0.0]);
        sound(game, token, "misc/r_tele1.wav");
        emit(
            game,
            "effect",
            "teleport",
            owner,
            vsub(origin, [0.0, 100.0, 0.0]),
        );
        emit(game, "finale", "2", owner, [0.0, 0.0, 0.0]);
        game.schedule(token, 2.0, "base:finale_3");
        Ok(())
    }));
    game.named.register("base:finale_2", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.action = Some(Arc::new(|game, token| {
        let owner = game.entity(token).and_then(|e| e.owner);
        sound(game, token, "boss2/death.wav");
        emit(
            game,
            "lightstyle",
            "abcdefghijklmlkjihgfedcb",
            owner,
            [0.0, 0.0, 0.0],
        );
        emit(game, "finale", "3", owner, [0.0, 0.0, 0.0]);
        if let Some(shub) = owner {
            if let Some(actor) = game.entity_mut(shub) {
                actor.monster_mode = "old_thrash1".to_string();
            }
            emit(
                game,
                "frame",
                "old_thrash1",
                Some(shub),
                game.entity(shub).map(|e| e.origin).unwrap_or([0.0; 3]),
            );
        }
        game.remove(token)
    }));
    game.named.register("base:finale_3", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.action = Some(Arc::new(|game, token| {
        if !has_finished_finale_live(game) {
            game.schedule(token, 0.1, "base:finale_wait");
            return Ok(());
        }
        emit(game, "finale", "5", None, [0.0, 0.0, 0.0]);
        game.schedule(token, 5.0, "base:finale_6");
        Ok(())
    }));
    game.named.register("base:finale_wait", h)?;
    let mut h = Q1CallbackHandlers::none();
    h.action = Some(Arc::new(|game, token| {
        emit(game, "finale", "6", None, [0.0, 0.0, 0.0]);
        if game.coop {
            emit(game, "travel", "start", None, [0.0, 0.0, 0.0]);
        } else {
            emit(game, "finale-finished", "campaign", None, [0.0, 0.0, 0.0]);
        }
        game.remove(token)
    }));
    game.named.register("base:finale_6", h)?;
    Ok(())
}

/// Register the whole base live layer.
pub fn register_q1_base_live(game: &mut Q1EntityServices) -> Result<(), String> {
    register_map_callbacks(game)?;
    register_projectile_callbacks(game)?;
    register_lightning_finale_callbacks(game)?;
    // Register base monster callbacks (all 10) — ensures foundation
    // monsters are wired. The driver registry is owned by the closures;
    // spawn the monsters via `BaseMonsters::spawn_monster` with the same
    // Arc if you need custom prefix/lifetime.
    {
        let monsters = Arc::new(std::sync::Mutex::new(BaseMonsters::new("base")));
        register_base_monster_callbacks(game, monsters.clone())?;
        // Species spawns (`Q1Creatures::registerSpecies`): every base
        // monster classname spawns through the same driver registry
        // the callbacks above step.
        for spec in crate::q1_species::BASE_SPECIES {
            for classname in spec.classnames {
                let monsters = monsters.clone();
                game.register_spawn(
                    classname,
                    Arc::new(move |game, token| {
                        monsters.lock().unwrap().spawn_monster(game, token)
                    }),
                )?;
            }
        }
    }
    for classname in crate::q1_map_entities::REMAINING_MAP_CLASSNAMES {
        game.register_spawn(classname, Arc::new(spawn_remaining_map_actor))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::q1_entity_services::Q1FoundationHost;

    struct TestMonsterHost {
        player_token: u64,
    }

    impl Q1FoundationHost for TestMonsterHost {
        fn is_player(&self, token: u64) -> bool {
            token == self.player_token
        }

        fn health_of(&self, token: u64) -> f64 {
            if token == self.player_token {
                100.0
            } else {
                30.0
            }
        }
    }

    fn spawn_box(game: &mut Q1EntityServices, mins: [f64; 3], maxs: [f64; 3]) -> u64 {
        let token = game.create("func_wall", None, None);
        if let Some(a) = game.entity_mut(token) {
            a.solid = "bsp".to_string();
            a.movement = "push".to_string();
            a.origin = [0.0, 0.0, 0.0];
            a.bounds_min = mins;
            a.bounds_max = maxs;
        }
        token
    }

    #[test]
    fn monster_callbacks_resolve_u64_tokens_and_u32_slots_cleanly() {
        let mut game = Q1EntityServices::with_host(Arc::new(TestMonsterHost { player_token: 2 }));
        // Create a dummy entity so slot != token on subsequent entities.
        let dummy = game.create("info_null", None, None);
        let player = game.create("player", None, None);
        assert_eq!(player, 2);
        if let Some(p) = game.entity_mut(player) {
            p.slot = 77;
            p.origin = [128.0, 0.0, 24.0];
        }
        let _ = game.remove(dummy);

        let monsters = Arc::new(std::sync::Mutex::new(BaseMonsters::new("base")));
        register_base_monster_callbacks(&mut game, monsters.clone()).expect("callbacks");
        let monster = game.create("monster_army", None, None);
        if let Some(m) = game.entity_mut(monster) {
            m.slot = 99;
            m.origin = [0.0, 0.0, 24.0];
            m.use_ = Some("base:monster_use".to_string());
        }
        monsters
            .lock()
            .unwrap()
            .spawn_monster(&mut game, monster)
            .expect("spawn monster");

        // Trigger monster_use with activator token = 2 (slot = 77).
        game.dispatch_use(monster, Some(player), Some(player))
            .expect("monster_use");
        assert_eq!(
            monsters.lock().unwrap().drivers[&monster].state.enemy,
            Some(77),
            "driver must store entity slot (77), not raw token (2)"
        );

        // Advance time so base:monster_found runs and maps slot 77 back to token 2.
        game.step_time(0.2).expect("step found");
        assert_eq!(
            game.entity(monster).and_then(|e| e.monster_enemy),
            Some(player),
            "actor.monster_enemy must hold entity token (2), not slot (77)"
        );
    }

    #[test]
    fn step_toward_handles_stairs_walls_and_check_bottom_cliffs() {
        let mut game = Q1EntityServices::with_host(Arc::new(TestMonsterHost { player_token: 0 }));
        // Main floor at z = 0 from x = -100..64.
        let floor = spawn_box(&mut game, [-100.0, -100.0, -16.0], [64.0, 100.0, 0.0]);
        // 16u climbable step from x = 32..64.
        let step = spawn_box(&mut game, [32.0, -100.0, 0.0], [64.0, 100.0, 16.0]);
        // 24u wall (too tall to step up) at x = -64..-32.
        let _wall = spawn_box(&mut game, [-64.0, -100.0, 0.0], [-32.0, 100.0, 24.0]);

        let monster = game.create("monster_army", None, None);
        if let Some(m) = game.entity_mut(monster) {
            m.slot = 10;
            m.origin = [0.0, 0.0, 24.0];
            m.bounds_min = [-16.0, -16.0, -24.0];
            m.bounds_max = [16.0, 16.0, 40.0];
            m.movement = "step".to_string();
            m.solid = "slidebox".to_string();
        }
        let mut monsters = BaseMonsters::new("base");
        let mut host = LiveMonsterHost {
            game: &mut game,
            monsters: &mut monsters,
        };

        // Flat floor move succeeds.
        assert!(host.walk_move(10, 0.0, 16));
        assert_eq!(host.body_origin(10), [16.0, 0.0, 24.0]);
        assert_eq!(
            host.game.entity(monster).and_then(|e| e.ground),
            Some(floor)
        );

        // 16u stair step up succeeds and raises Z from 24 to 40.
        assert!(host.walk_move(10, 0.0, 24));
        assert_eq!(host.body_origin(10), [40.0, 0.0, 40.0]);
        assert_eq!(host.game.entity(monster).and_then(|e| e.ground), Some(step));

        // Walking past x = 64 cliff edge fails check_bottom and keeps origin unchanged.
        assert!(!host.walk_move(10, 0.0, 20));
        assert_eq!(host.body_origin(10), [40.0, 0.0, 40.0]);

        // Place back near the 24u wall; stepping into a >18u ledge must fail.
        host.set_origin(10, [-20.0, 0.0, 24.0]);
        assert!(!host.walk_move(10, 180.0, 20));
        assert_eq!(host.body_origin(10), [-20.0, 0.0, 24.0]);
    }
}

#[cfg(test)]
mod parity_tests {
    use super::*;
    use crate::q1_entity_services::Q1FoundationHost;
    use std::sync::Mutex;

    struct BaseHost(Mutex<Vec<Q1HostEvent>>);
    impl Q1FoundationHost for BaseHost {
        fn emit(&self, ev: &Q1HostEvent) {
            self.0.lock().unwrap().push(ev.clone());
        }
    }

    #[test]
    fn base_live_nonsolid_train_fireball_targetname_ambients_and_monsterjump_flags() {
        let host = Arc::new(BaseHost(Mutex::new(Vec::new())));
        let mut game = Q1EntityServices::with_host(host.clone());
        register_map_callbacks(&mut game).unwrap();

        // #427: func_train with spawnflags & 1 is non-solid.
        let train = game.create("func_train", None, None);
        if let Some(t) = game.entity_mut(train) {
            t.target = "p1".to_string();
            t.spawnflags = 1.0;
        }
        spawn_remaining_map_actor(&mut game, train).unwrap();
        assert_eq!(game.entity(train).unwrap().solid, "none");

        // #141: misc_fireball with targetname uses trigger-only mode and authored movedir.
        let fb = game.create("misc_fireball", None, None);
        if let Some(e) = game.entity_mut(fb) {
            e.targetname = "launch_fb".to_string();
            e.fields
                .insert("movedir".to_string(), "100 0 200".to_string());
            e.fields
                .insert("noise".to_string(), "boss1/throw.wav".to_string());
        }
        spawn_remaining_map_actor(&mut game, fb).unwrap();
        assert_eq!(
            game.entity(fb).and_then(|e| e.use_.as_deref()),
            Some("base:fireball_fly")
        );
        game.dispatch_use(fb, None, None).unwrap();
        assert!(host
            .0
            .lock()
            .unwrap()
            .iter()
            .any(|e| e.kind == "sound" && e.detail == "boss1/throw.wav"));

        // #159: ambient_drone & ambient_comp_hum emit drone6.wav / comp1.wav.
        let drone = game.create("ambient_drone", None, None);
        spawn_remaining_map_actor(&mut game, drone).unwrap();
        let hum = game.create("ambient_comp_hum", None, None);
        spawn_remaining_map_actor(&mut game, hum).unwrap();
        let events = host.0.lock().unwrap().clone();
        assert!(events.iter().any(|e| e.detail == "ambience/drone6.wav"));
        assert!(events.iter().any(|e| e.detail == "ambience/comp1.wav"));

        // #555: trigger_monsterjump flag 64 filters monsters lacking flag 64, and airborne monsters keep Z.
        let trig = game.create("trigger_monsterjump", None, None);
        if let Some(t) = game.entity_mut(trig) {
            t.spawnflags = 64.0;
            t.movedir = [1.0, 0.0, 0.0];
            t.speed = 250.0;
        }
        spawn_remaining_map_actor(&mut game, trig).unwrap();
        let m = game.create("monster_ogre", None, None);
        if let Some(a) = game.entity_mut(m) {
            a.monster_species = Some("ogre".to_string());
            a.velocity = [0.0, 0.0, -50.0];
        }
        game.dispatch_touch(trig, m, None).unwrap();
        assert_eq!(game.entity(m).unwrap().velocity, [0.0, 0.0, -50.0]);
        game.entity_mut(m).unwrap().spawnflags = 64.0;
        game.dispatch_touch(trig, m, None).unwrap();
        // Airborne (no FL_ONGROUND): XY updated, Z preserved.
        let vel = game.entity(m).unwrap().velocity;
        assert!((vel[0] - 250.0).abs() < 1e-6);
        assert!(vel[1].abs() < 1e-6);
        assert!((vel[2] + 50.0).abs() < 1e-6);
    }
}
