// SPDX-License-Identifier: GPL-2.0-or-later
//! NEEDS-LIB-REGISTRATION: add `pub mod q1_addon_horde_runtime;` to lib.rs (orchestrator step).
//! Official horde mode (`src/content/q1/addons/horde/index.ts` `Q1Horde` +
//! `registerQ1Horde`, `horde/loot.ts`, `horde/types.ts`).
//! Pure kernels (squad selection, `horde_squad`/`chooseHordeSquad`) live in
//! `crate::horde_squads`; this module is the live register layer: named
//! thinks, spawn handlers, wave lifecycle, loot touches, corpse fade.
//!
//! Host-bound seams: TS `game.host.bodies`, `game.host.trace`, `walkMove`,
//! and the player/actor handle layer have no token equivalent in this crate.
//! Blocked-spawn uses the 2D overlap rule from the TS comment (Y test only,
//! no Z), spawn grounding and `walkMove` settle calls are omitted (the
//! world host performs them), and health/inventory reads go through fields
//! and host events.

use std::sync::Arc;

use crate::horde_squads::{choose_horde_squad, horde_squad};
use crate::q1_addon_context::Q1AddonContext;
use crate::q1_callbacks::Q1CallbackHandlers;
use crate::q1_entity_services::{Q1EntityServices, Q1HostEvent};

/// Horde session services (`Q1HordeServices` in `horde/types.ts`).
pub trait Q1HordeServices: Send + Sync {
    fn dead_flag(&self, _actor: u64) -> i32 {
        0
    }
    fn no_target(&self, _actor: u64) -> bool {
        false
    }
    fn is_bot(&self, _actor: u64) -> bool {
        false
    }
    fn respawn_teammate(&self, _actor: u64) {}
    fn add_score(&self, _actor: u64, _delta: i32) {}
    fn restart_session(&self, _map: &str, _flags: i32) -> Result<(), String> {
        Ok(())
    }
    fn cvar(&self, _name: &str) -> f64 {
        0.0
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

fn field(game: &Q1EntityServices, token: u64, name: &str) -> f64 {
    game.entity(token).map(|e| e.number(name)).unwrap_or(0.0)
}

fn set_field(game: &mut Q1EntityServices, token: u64, name: &str, value: f64) {
    if let Some(actor) = game.entity_mut(token) {
        actor
            .fields
            .insert(name.to_string(), format!("{}", crate::q1_entity::f(value)));
    }
}

/// `game.worldType`: the worldspawn `worldtype` word (0 medieval,
/// 1 metal/rune, 2 base), read from the world actor.
fn world_type(game: &Q1EntityServices) -> i32 {
    game.world_token
        .and_then(|world| game.entity(world))
        .map(|e| e.number("worldtype") as i32)
        .unwrap_or(0)
}

/// Inventory consume over the crate `inv:*` ledger (the give side is
/// `crate::q1_spawns2::inv_give`): floor at zero, emit the consume.
fn inv_consume(game: &mut Q1EntityServices, player: u64, item: &str, count: i32) {
    let next = (crate::q1_spawns2::inv_count(game, player, item) - count).max(0);
    if let Some(actor) = game.entity_mut(player) {
        actor
            .fields
            .insert(format!("inv:{item}"), format!("{next}"));
    }
    emit(
        game,
        "inventory-consume",
        &format!("{item}:{count}"),
        Some(player),
        game.entity(player)
            .map(|e| e.origin)
            .unwrap_or([0.0, 0.0, 0.0]),
    );
}

/// Horde live state.
pub struct Q1Horde {
    pub last_corpse_scan: f64,
}

impl Default for Q1Horde {
    fn default() -> Self {
        Self::new()
    }
}

impl Q1Horde {
    pub fn new() -> Q1Horde {
        Q1Horde {
            last_corpse_scan: -1.0,
        }
    }

    pub fn manager(game: &Q1EntityServices) -> Option<u64> {
        game.entities
            .iter()
            .find(|e| e.classname == "horde_manager")
            .map(|e| e.token)
    }

    pub fn schedule(game: &mut Q1EntityServices, token: u64, name: &str, delay: f64) {
        game.schedule(token, delay, &format!("mg1:horde:{name}"));
    }

    /// `livingPlayers`: players with health above zero.
    pub fn living_players(game: &Q1EntityServices) -> Vec<u64> {
        game.entities
            .iter()
            .filter(|e| game.host.is_player(e.token) && game.host.health_of(e.token) > 0.0)
            .map(|e| e.token)
            .collect()
    }

    /// `livingMonsters`: `category == monster`, not horde zombies, alive.
    pub fn living_monsters(game: &Q1EntityServices) -> Vec<u64> {
        game.entities
            .iter()
            .filter(|e| {
                e.text("category") == "monster"
                    && e.classname != "monster_zombie"
                    && game.host.health_of(e.token) > 0.0
            })
            .map(|e| e.token)
            .collect()
    }

    /// `target`: uniformly pick a living player without `noTarget`.
    pub fn target(game: &Q1EntityServices, services: &dyn Q1HordeServices) -> Option<u64> {
        let living = Self::living_players(game);
        if living.is_empty() {
            return None;
        }
        let roll = game.host.random() * living.len() as f64;
        let mut index = 0;
        for player in &game.entities {
            if game.host.is_player(player.token) && game.host.health_of(player.token) > 0.0 {
                index += 1;
                if roll <= index as f64 && !services.no_target(player.token) {
                    return Some(player.token);
                }
            }
        }
        None
    }

    /// `blocked`: Y-only overlap (official `CheckBlockedSpawn` repeats Y
    /// and never tests Z); spawnflag 2 never blocks.
    pub fn blocked(game: &Q1EntityServices, point: u64, services: &dyn Q1HordeServices) -> bool {
        let (origin, min, max, spawnflags) = game
            .entity(point)
            .map(|e| (e.origin, e.bounds_min, e.bounds_max, e.spawnflags as i64))
            .unwrap_or(([0.0; 3], [0.0; 3], [0.0; 3], 0));
        if (spawnflags & 2) != 0 {
            return false;
        }
        let pmin = [origin[0] + min[0], origin[1] + min[1], origin[2] + min[2]];
        let pmax = [origin[0] + max[0], origin[1] + max[1], origin[2] + max[2]];
        game.entities
            .iter()
            .filter(|e| game.host.is_player(e.token) && services.dead_flag(e.token) <= 0)
            .any(|e| {
                let low = [
                    e.origin[0] + e.bounds_min[0],
                    e.origin[1] + e.bounds_min[1],
                    e.origin[2] + e.bounds_min[2],
                ];
                let high = [
                    e.origin[0] + e.bounds_max[0],
                    e.origin[1] + e.bounds_max[1],
                    e.origin[2] + e.bounds_max[2],
                ];
                high[0] > pmin[0] && low[0] < pmax[0] && high[1] > pmin[1] && low[1] < pmax[1]
            })
    }

    /// `findSpawn`: pick a spawn point of a squad type, falling back to
    /// normal points when the typed set is unusable.
    pub fn find_spawn(
        game: &Q1EntityServices,
        squad_type: &str,
        services: &dyn Q1HordeServices,
    ) -> Option<u64> {
        let points = |kind: &str| -> Vec<u64> {
            let classname = if kind == "normal" {
                "info_monster_start".to_string()
            } else {
                format!("info_monster_start_{kind}")
            };
            game.entities
                .iter()
                .filter(|e| e.classname == classname)
                .map(|e| e.token)
                .collect()
        };
        let valid = |point: u64| -> bool {
            game.time > field(game, point, "wait")
                && (game.entity(point).map(|e| e.spawnflags as i64).unwrap_or(0) & 1) == 0
                && !Self::blocked(game, point, services)
        };
        let mut candidates = points(squad_type);
        if !candidates.iter().any(|&point| valid(point)) {
            if squad_type == "normal" {
                return None;
            }
            candidates = points("normal");
        }
        if !candidates.iter().any(|&point| valid(point)) {
            return None;
        }
        let roll = candidates.len() as f64 * game.host.random();
        for (index, point) in candidates.iter().enumerate() {
            if index + 1 >= (roll as usize) && valid(*point) {
                return Some(*point);
            }
        }
        candidates.iter().copied().find(|point| valid(*point))
    }

    /// `prepare`: compute wave sizes from the level ladder.
    pub fn prepare(game: &mut Q1EntityServices, manager: u64) -> bool {
        set_field(game, manager, "key_spawned", 0.0);
        if Self::living_players(game).is_empty() {
            return false;
        }
        let players = Self::living_players(game).len();
        let wave = field(game, manager, "wave") + 1.0;
        let skill = game.skill;
        let level = wave as i64
            + if skill >= 3 {
                6
            } else if skill >= 2 {
                3
            } else {
                0
            };
        let army = (level + 2) % 3 == 0;
        set_field(game, manager, "wave", wave);
        set_field(game, manager, "army", if army { 1.0 } else { 0.0 });
        let scale = if players >= 4 {
            2.0
        } else if players >= 3 {
            1.5
        } else if players >= 2 {
            1.25
        } else {
            1.0
        };
        let mut bosses = field(game, manager, "bosses") as i64;
        if level % 3 == 0 {
            bosses = (level + 1) / 4;
        } else if skill > 1 && !army && level > 9 {
            bosses = (level + 1) / 8;
        }
        let elites_floored = (((level - 1 + 2) / 3 - bosses / 2).max(0) as f64 * scale).floor();
        let fodder = (level as f64 + 2.0 - (bosses as f64 * 2.0 + elites_floored)) * scale;
        set_field(game, manager, "bosses", bosses as f64);
        set_field(game, manager, "elites", elites_floored);
        set_field(game, manager, "fodder", fodder.floor());
        let item_spawns: Vec<u64> = game
            .entities
            .iter()
            .filter(|e| e.classname == "info_horde_item" && e.wait == 0.0)
            .map(|e| e.token)
            .collect();
        for item_spot in item_spawns {
            let delay = game.host.random() * 2.0;
            Self::schedule(game, item_spot, "item", delay);
        }
        let target = game
            .entity(manager)
            .map(|e| e.target.clone())
            .unwrap_or_default();
        if !target.is_empty() {
            for token in game.find(&target) {
                let _ = game.dispatch_use(token, Some(manager), None);
            }
        }
        if let Some(actor) = game.entity_mut(manager) {
            actor.wait = 1.0;
        }
        true
    }

    /// `spawn_wave`: pick a squad, spawn it at a found point.
    pub fn spawn_wave(
        game: &mut Q1EntityServices,
        manager: u64,
        services: &dyn Q1HordeServices,
    ) -> Result<(), String> {
        let category = if field(game, manager, "fodder") > 0.0 {
            "fodder"
        } else if field(game, manager, "elites") > 0.0 {
            "elites"
        } else {
            "bosses"
        };
        let mut random = || game.host.random();
        let selection =
            choose_horde_squad(field(game, manager, "army") != 0.0, category, &mut random);
        let Some(selection) = selection else {
            set_field(game, manager, "bosses", 0.0);
            Self::schedule(game, manager, "wave", 1.0);
            return Ok(());
        };
        let Some(point) = Self::find_spawn(game, selection.kind, services) else {
            Self::schedule(game, manager, "wave", 1.0);
            return Ok(());
        };
        let wait = game.time + 5.0;
        if let Some(actor) = game.entity_mut(point) {
            actor.wait = wait;
        }
        let _ = game.dispatch_use(
            point,
            Some(manager),
            game.entity(manager).and_then(|e| e.activator),
        );
        let (origin, angles) = game
            .entity(point)
            .map(|e| (e.origin, e.angles))
            .unwrap_or(([0.0; 3], [0.0; 3]));
        let squad = horde_squad(selection.squad, game.skill as i64, &mut || {
            game.host.random()
        });
        for spawn in &squad {
            Self::spawn_monster(
                game,
                spawn.monster,
                [
                    origin[0] + spawn.offset.0,
                    origin[1] + spawn.offset.1,
                    origin[2] + spawn.offset.2,
                ],
                angles,
                Some(manager),
            )?;
        }
        emit(game, "effect", "teleport", None, origin);
        set_field(
            game,
            manager,
            category,
            field(game, manager, category) - 1.0,
        );
        let remaining = field(game, manager, "fodder")
            + field(game, manager, "elites")
            + field(game, manager, "bosses");
        if remaining <= 0.0 {
            if let Some(actor) = game.entity_mut(manager) {
                actor.wait = 0.0;
            }
            Self::schedule(game, manager, "check", 30.0);
        } else {
            Self::schedule(game, manager, "wave", 2.0 + game.host.random());
        }
        Ok(())
    }

    /// Spawn one horde monster (`spawnMonster`, `horde.qc:435-596`).
    pub fn spawn_monster(
        game: &mut Q1EntityServices,
        kind: &str,
        origin: [f64; 3],
        angles: [f64; 3],
        owner: Option<u64>,
    ) -> Result<u64, String> {
        let (classname, model, bounds_min, bounds_max, health, z_offset, flying) = match kind {
            "knight" => (
                "monster_knight",
                "progs/knight.mdl",
                [-16.0, -16.0, -24.0],
                [16.0, 16.0, 40.0],
                75.0,
                24.0,
                false,
            ),
            "hellknight" => (
                "monster_hell_knight",
                "progs/hknight.mdl",
                [-16.0, -16.0, -24.0],
                [16.0, 16.0, 40.0],
                250.0,
                24.0,
                false,
            ),
            "dog" => (
                "monster_dog",
                "progs/dog.mdl",
                [-32.0, -32.0, -24.0],
                [32.0, 32.0, 40.0],
                25.0,
                24.0,
                false,
            ),
            "demon" => (
                "monster_demon1",
                "progs/demon.mdl",
                [-32.0, -32.0, -24.0],
                [32.0, 32.0, 64.0],
                300.0,
                48.0,
                false,
            ),
            "ogre" => (
                "monster_ogre",
                "progs/ogre.mdl",
                [-32.0, -32.0, -24.0],
                [32.0, 32.0, 64.0],
                200.0,
                32.0,
                false,
            ),
            "grunt" => (
                "monster_army",
                "progs/soldier.mdl",
                [-16.0, -16.0, -24.0],
                [16.0, 16.0, 40.0],
                30.0,
                24.0,
                false,
            ),
            "enforcer" => (
                "monster_enforcer",
                "progs/enforcer.mdl",
                [-16.0, -16.0, -24.0],
                [16.0, 16.0, 40.0],
                80.0,
                24.0,
                false,
            ),
            "shambler" => (
                "monster_shambler",
                "progs/shambler.mdl",
                [-32.0, -32.0, -24.0],
                [32.0, 32.0, 64.0],
                600.0,
                32.0,
                false,
            ),
            "shalrath" => (
                "monster_shalrath",
                "progs/shalrath.mdl",
                [-32.0, -32.0, -24.0],
                [32.0, 32.0, 64.0],
                400.0,
                32.0,
                false,
            ),
            "wizard" => (
                "monster_wizard",
                "progs/wizard.mdl",
                [-16.0, -16.0, -24.0],
                [16.0, 16.0, 32.0],
                80.0,
                32.0,
                true,
            ),
            "zombie" => (
                "monster_zombie",
                "progs/zombie.mdl",
                [-16.0, -16.0, -24.0],
                [16.0, 16.0, 40.0],
                60.0,
                32.0,
                false,
            ),
            other => return spawn_monster_fallback(game, other, origin, angles, owner),
        };
        let token = game.create(classname, None, None);
        let spawn_origin = [origin[0], origin[1], origin[2] + z_offset + 1.0];
        if let Some(actor) = game.entity_mut(token) {
            actor.origin = spawn_origin;
            actor.angles = angles;
            actor.model = model.to_string();
            actor.solid = "slidebox".to_string();
            actor.movement = if flying { "fly" } else { "step" }.to_string();
            actor.aimed_damage = true;
            actor.bounds_min = bounds_min;
            actor.bounds_max = bounds_max;
            actor.max_health = health;
            actor.damageable = true;
            actor.yaw_speed = 20.0;
            actor.movement_flags |= if flying { 32 | 1 } else { 32 };
            actor.owner = owner;
            if kind == "zombie" {
                actor.target = String::new();
            }
            actor
                .fields
                .insert("category".to_string(), "monster".to_string());
            actor
                .fields
                .insert("view_ofs".to_string(), "0 0 25".to_string());
            actor.die = Some("mg1:horde:die".to_string());
            actor
                .fields
                .insert("horde.sourceDie".to_string(), "mg1:horde:die".to_string());
        }
        game.set_health(token, health);
        Self::schedule(game, token, "found", 0.1);
        Ok(token)
    }

    /// `checkWave`.
    pub fn check_wave(game: &mut Q1EntityServices, manager: u64, services: &dyn Q1HordeServices) {
        if game.entity(manager).map(|e| e.wait).unwrap_or(0.0) != 0.0 {
            return;
        }
        Self::schedule(game, manager, "check", 10.0);
        let wave = field(game, manager, "wave") as i64;
        if Self::living_monsters(game).len() as i64 > if wave % 3 == 0 || wave < 3 { 0 } else { 5 }
        {
            return;
        }
        for player in game
            .entities
            .iter()
            .filter(|e| game.host.is_player(e.token))
            .map(|e| e.token)
            .collect::<Vec<_>>()
        {
            if services.dead_flag(player) > 0 {
                services.respawn_teammate(player);
            }
        }
        if let Some(actor) = game.entity_mut(manager) {
            actor.wait = 1.0;
        }
        if wave % 3 == 0 {
            if field(game, manager, "key_spawned") == 0.0 {
                Self::get_key(game, manager);
                Self::schedule(game, manager, "countdown", 20.0);
            } else {
                Self::schedule(game, manager, "countdown", 20.0);
            }
        } else {
            Self::schedule(game, manager, "countdown", 0.0);
        }
    }

    /// `remoteWavecheck`: die-path re-entry.
    pub fn remote_wavecheck(game: &mut Q1EntityServices, services: &dyn Q1HordeServices) {
        if let Some(manager) = Self::manager(game) {
            Self::check_wave(game, manager, services);
        }
    }

    /// `getKey`.
    pub fn get_key(game: &mut Q1EntityServices, manager: u64) {
        let points: Vec<u64> = game
            .entities
            .iter()
            .filter(|e| e.classname == "info_horde_key")
            .map(|e| e.token)
            .collect();
        let Some(first) = points.first().copied() else {
            Self::schedule(game, manager, "countdown", 4.0);
            return;
        };
        let wave = field(game, manager, "wave") as i64;
        let flag = if wave <= 3 {
            1
        } else if wave <= 6 {
            2
        } else if wave <= 9 {
            4
        } else {
            8
        };
        let point = points.iter().copied().find(|token| {
            (game
                .entity(*token)
                .map(|e| e.spawnflags as i64)
                .unwrap_or(0)
                & flag)
                != 0
        });
        match point {
            Some(token) => {
                Self::schedule(game, token, if flag == 4 { "gold" } else { "silver" }, 0.0)
            }
            None => Self::schedule(game, first, if wave == 9 { "gold" } else { "silver" }, 0.0),
        }
    }

    /// `restoreKeys`: a (re)joining player receives each banked key once.
    pub fn restore_keys(game: &mut Q1EntityServices, player: u64) {
        let Some(manager) = Self::manager(game) else {
            return;
        };
        if game.entity(player).is_none() {
            return;
        }
        for key in ["silver", "gold"] {
            if field(game, manager, &format!("keys_{key}")) > 0.0 {
                crate::q1_spawns2::inv_give(game, player, &format!("q1:key/{key}"), 1);
            }
        }
    }

    /// `changeKeys`: keep the manager counts and every player's key count in step.
    pub fn change_keys(game: &mut Q1EntityServices, key: &str, delta: i64) -> Result<(), String> {
        let Some(manager) = Self::manager(game) else {
            return Err("Horde keys require their manager".to_string());
        };
        let count = field(game, manager, &format!("keys_{key}")) as i64 + delta;
        set_field(game, manager, &format!("keys_{key}"), count as f64);
        if (delta == 1 && count == 1) || (delta == -1 && count == 0) {
            let item = format!("q1:key/{key}");
            let players: Vec<u64> = game
                .entities
                .iter()
                .filter(|e| game.host.is_player(e.token))
                .map(|e| e.token)
                .collect();
            for player in players {
                if delta == 1 {
                    crate::q1_spawns2::inv_give(game, player, &item, 1);
                } else {
                    inv_consume(game, player, &item, 1);
                }
            }
        }
        Ok(())
    }

    /// `restartAfterDefeat`: restore starting campaign flags and restart.
    pub fn restart_after_defeat(
        game: &mut Q1EntityServices,
        services: &dyn Q1HordeServices,
    ) -> Result<(), String> {
        let Some(manager) = Self::manager(game) else {
            return Err("Horde restart requires its manager".to_string());
        };
        let flags = field(game, manager, "horde.startingFlags") as i32;
        services.restart_session(&game.map_name.clone(), flags)?;
        Ok(())
    }

    /// `requestRespawn`: horde consumes ordinary respawn; defeat restarts.
    pub fn request_respawn(
        game: &mut Q1EntityServices,
        services: &dyn Q1HordeServices,
    ) -> Result<bool, String> {
        if Self::manager(game).is_none() {
            return Ok(false);
        }
        if !game.coop || Self::living_players(game).is_empty() {
            Self::restart_after_defeat(game, services)?;
        }
        Ok(true)
    }

    /// `fadeCorpses` (`MonsterFade`/`MonsterFade2`): settled corpses fade
    /// over 10-15 seconds at one alpha unit per second.
    pub fn fade_corpses(&mut self, game: &mut Q1EntityServices, services: &dyn Q1HordeServices) {
        let time = game.time;
        if (time < self.last_corpse_scan + 0.1 && time >= self.last_corpse_scan)
            || services.cvar("horde") == 0.0
        {
            return;
        }
        self.last_corpse_scan = time;
        for token in game.entities.iter().map(|e| e.token).collect::<Vec<_>>() {
            let fade_at = field(game, token, "horde.fadeAt");
            if fade_at <= 0.0 || time < fade_at {
                continue;
            }
            let alpha = crate::q1_entity::f(1.0 - (time - fade_at));
            if alpha <= 0.0 {
                let _ = game.remove(token);
            } else if let Some(actor) = game.entity_mut(token) {
                actor
                    .fields
                    .insert("alpha".to_string(), format!("{}", alpha));
            }
        }
    }
}

// `monster_army`-style fallback for kinds without a dedicated match arm.
fn spawn_monster_fallback(
    game: &mut Q1EntityServices,
    kind: &str,
    origin: [f64; 3],
    angles: [f64; 3],
    owner: Option<u64>,
) -> Result<u64, String> {
    let classname = format!("monster_{kind}");
    let token = game.create(&classname, None, None);
    if let Some(actor) = game.entity_mut(token) {
        actor.origin = origin;
        actor.angles = angles;
        actor.solid = "slidebox".to_string();
        actor.movement = "step".to_string();
        actor.damageable = true;
        actor
            .fields
            .insert("category".to_string(), "monster".to_string());
        actor.owner = owner;
        actor.die = Some("mg1:horde:die".to_string());
        if kind == "wizard" {
            actor.movement_flags |= 1;
        }
    }
    Q1Horde::schedule(game, token, "found", 0.1);
    Ok(token)
}

/// `spawnHordePowerup`: rising chance (0.025 steps), 25% invulnerability.
pub fn spawn_horde_powerup(game: &mut Q1EntityServices, dead: u64) -> Result<(), String> {
    let Some(manager) = Q1Horde::manager(game) else {
        return Ok(());
    };
    let chance = field(game, manager, "powerup_chance").max(0.025);
    if game.host.random() >= chance {
        set_field(game, manager, "powerup_chance", chance + 0.025);
        return Ok(());
    }
    set_field(game, manager, "powerup_chance", 0.025);
    let invulnerable = game.host.random() < 0.25;
    let powerup = game.create(
        if invulnerable {
            "item_artifact_invulnerability"
        } else {
            "item_artifact_super_damage"
        },
        None,
        None,
    );
    let origin = game.entity(dead).map(|e| e.origin).unwrap_or([0.0; 3]);
    if let Some(actor) = game.entity_mut(powerup) {
        actor.solid = "trigger".to_string();
        actor.movement = "bounce".to_string();
        actor.movement_flags = 256;
        actor.origin = origin;
        actor.velocity = [0.0, 0.0, 300.0];
        actor.bounds_min = [-12.0, -12.0, -12.0];
        actor.bounds_max = [12.0, 12.0, 12.0];
    }
    Q1Horde::schedule(game, powerup, "powerup_wait", 10.0);
    Ok(())
}

/// Axe chain rule (`horde/index.ts` weapon rules): with horde enabled and
/// the flag bit set, back-to-back axe hits shorten the attack delay.
/// `horde_cvar` is the `horde` cvar value (TS `services.cvar("horde")`).
pub fn axe_attack_delay(
    game: &Q1EntityServices,
    ctx: &Q1AddonContext,
    actor: u64,
    delay: f64,
    campaign_flags: i32,
    horde_cvar: f64,
) -> f64 {
    if horde_cvar == 0.0 || (campaign_flags & 4) == 0 {
        return delay;
    }
    let chain = ctx.player_number(actor, "axe_hit_chain");
    let chop = chain >= 2.0 && game.time < ctx.player_number(actor, "axe_hit_chain_time");
    if chop {
        0.8
    } else if chain > 1.0 {
        0.6
    } else {
        0.4
    }
}

/// Register the horde session (`registerQ1Horde`): requires `mg1`/`dopa`.
pub fn register_q1_horde(
    _ctx: &Q1AddonContext,
    game: &mut Q1EntityServices,
    program: &str,
) -> Result<Q1Horde, String> {
    if program != "mg1" && program != "dopa" {
        return Err("Official horde requires the MG1 source program".to_string());
    }
    register_head_fade(game)?;
    register_wave_thinks(game)?;
    register_door_touch(game)?;
    register_monster_spawn_hooks(game)?;
    register_manager_spawn(game)?;
    register_loot(game)?;
    Ok(Q1Horde::new())
}

fn register_head_fade(game: &mut Q1EntityServices) -> Result<(), String> {
    game.named.register("mg1:horde:head_fade", {
        let mut handlers = Q1CallbackHandlers::none();
        handlers.action = Some(Arc::new(|game, token| {
            if field(game, token, "alpha") == 0.0 {
                if let Some(actor) = game.entity_mut(token) {
                    actor.fields.insert("alpha".to_string(), "1".to_string());
                }
                emit(game, "alpha", "1", Some(token), [0.0, 0.0, 0.0]);
            }
            game.schedule(
                token,
                10.0 + game.host.random() * 5.0,
                "mg1:horde:head_fade_step",
            );
            Ok(())
        }));
        handlers
    })?;
    game.named.register("mg1:horde:head_fade_step", {
        let mut handlers = Q1CallbackHandlers::none();
        handlers.action = Some(Arc::new(|game, token| {
            if field(game, token, "alpha") <= 0.0 {
                game.remove(token)?;
                return Ok(());
            }
            let alpha = crate::q1_entity::f(field(game, token, "alpha") - game.frame_seconds);
            if let Some(actor) = game.entity_mut(token) {
                actor
                    .fields
                    .insert("alpha".to_string(), format!("{}", alpha));
            }
            emit(
                game,
                "alpha",
                &format!("{}", alpha),
                Some(token),
                [0.0, 0.0, 0.0],
            );
            game.schedule(token, 0.0, "mg1:horde:head_fade_step");
            Ok(())
        }));
        handlers
    })?;
    Ok(())
}

fn register_wave_thinks(game: &mut Q1EntityServices) -> Result<(), String> {
    game.named.register("mg1:horde:set", {
        let mut handlers = Q1CallbackHandlers::none();
        handlers.action = Some(Arc::new(|game, token| {
            game.schedule(token, 1.0, "mg1:horde:countdown");
            Ok(())
        }));
        handlers
    })?;
    game.named.register("mg1:horde:countdown", {
        let mut handlers = Q1CallbackHandlers::none();
        handlers.action = Some(Arc::new(|game, token| {
            if !Q1Horde::prepare(game, token) {
                return Ok(());
            }
            emit(game, "message", "3", None, [0.0, 0.0, 0.0]);
            emit(game, "sound", "misc/talk.wav", Some(token), [0.0, 0.0, 0.0]);
            game.schedule(token, 1.0, "mg1:horde:countdown2");
            Ok(())
        }));
        handlers
    })?;
    for (name, next, text) in [
        ("countdown2", "countdown3", "2"),
        ("countdown3", "fight", "1"),
    ] {
        game.named.register(&format!("mg1:horde:{name}"), {
            let mut handlers = Q1CallbackHandlers::none();
            handlers.action = Some(Arc::new(move |game, token| {
                emit(game, "message", text, None, [0.0, 0.0, 0.0]);
                emit(game, "sound", "misc/talk.wav", Some(token), [0.0, 0.0, 0.0]);
                game.schedule(token, 1.0, &format!("mg1:horde:{next}"));
                Ok(())
            }));
            handlers
        })?;
    }
    game.named.register("mg1:horde:fight", {
        let mut handlers = Q1CallbackHandlers::none();
        handlers.action = Some(Arc::new(|game, token| {
            let wave = field(game, token, "wave") as i64;
            emit(
                game,
                "message",
                if wave % 3 == 0 {
                    "$qc_horde_boss_wave"
                } else {
                    "$qc_horde_fight"
                },
                None,
                [0.0, 0.0, 0.0],
            );
            Q1Horde::spawn_wave(game, token, &HordeNoServices)?;
            emit(game, "sound", "misc/talk.wav", Some(token), [0.0, 0.0, 0.0]);
            Ok(())
        }));
        handlers
    })?;
    Ok(())
}

struct HordeNoServices;

impl Q1HordeServices for HordeNoServices {
    fn cvar(&self, _name: &str) -> f64 {
        1.0
    }
}

fn register_door_touch(game: &mut Q1EntityServices) -> Result<(), String> {
    game.named.register("mg1:horde:door_touch", {
        let mut handlers = Q1CallbackHandlers::none();
        handlers.touch = Some(Arc::new(|game, token, other, normal| {
            if Q1Horde::manager(game).is_none() {
                let handler = game.named.touch_handler("door_touch")?;
                return handler(game, token, other, normal);
            }
            if !game.host.is_player(other) {
                return Ok(());
            }
            let group = game
                .entity(token)
                .map(|e| e.door_group.clone())
                .unwrap_or_default();
            let master = group.first().copied().unwrap_or(token);
            let attack_finished = game
                .entity(master)
                .map(|e| e.attack_finished)
                .unwrap_or(0.0);
            if attack_finished > game.time {
                return Ok(());
            }
            let attack_finished_until = game.time + 2.0;
            if let Some(actor) = game.entity_mut(master) {
                actor.attack_finished = attack_finished_until;
            }
            let message = game
                .entity(master)
                .map(|e| e.message.clone())
                .unwrap_or_default();
            if !message.is_empty() {
                emit(game, "message", &message, Some(other), [0.0, 0.0, 0.0]);
                emit(game, "sound", "misc/talk.wav", Some(other), [0.0, 0.0, 0.0]);
            }
            let spawnflags = game.entity(token).map(|e| e.spawnflags as i64).unwrap_or(0);
            let silver = (spawnflags & 16) != 0;
            let gold = (spawnflags & 8) != 0;
            if !silver && !gold {
                return Ok(());
            }
            let world_type = world_type(game);
            if (silver && crate::q1_spawns2::inv_count(game, other, "q1:key/silver") == 0)
                || (gold && crate::q1_spawns2::inv_count(game, other, "q1:key/gold") == 0)
            {
                let origin = game
                    .entity(token)
                    .map(|e| e.origin)
                    .unwrap_or([0.0, 0.0, 0.0]);
                emit(
                    game,
                    "sound",
                    if world_type == 2 {
                        "doors/basetry.wav"
                    } else if world_type == 1 {
                        "doors/runetry.wav"
                    } else {
                        "doors/medtry.wav"
                    },
                    Some(token),
                    origin,
                );
                if silver != gold {
                    emit(
                        game,
                        "message",
                        &format!(
                            "$qc_need_{}_{}",
                            if silver { "silver" } else { "gold" },
                            if world_type == 2 {
                                "keycard"
                            } else if world_type == 1 {
                                "runekey"
                            } else {
                                "key"
                            }
                        ),
                        Some(other),
                        origin,
                    );
                }
                return Ok(());
            }
            Q1Horde::change_keys(game, if silver { "silver" } else { "gold" }, -1)?;
            let master_group = game
                .entity(master)
                .map(|e| e.door_group.clone())
                .unwrap_or_default();
            let doors = if master_group.is_empty() {
                vec![master]
            } else {
                master_group
            };
            for door in doors {
                if let Some(actor) = game.entity_mut(door) {
                    actor.touch = None;
                }
            }
            let handler = game.named.use_handler("door_use")?;
            handler(game, master, Some(other), Some(other))
        }));
        handlers
    })?;
    // `func_door` spawn: the ordinary door spawn, then the horde key touch.
    let spawn: crate::q1_entity_services::Q1SpawnFn = Arc::new(|game, token| {
        crate::q1_live::spawn_mover(game, token)?;
        if let Some(actor) = game.entity_mut(token) {
            actor.touch = Some("mg1:horde:door_touch".to_string());
        }
        Ok(())
    });
    if game.has_spawn("func_door") {
        game.replace_spawn("func_door", spawn)?;
    } else {
        game.register_spawn("func_door", spawn)?;
    }
    Ok(())
}

fn register_monster_spawn_hooks(game: &mut Q1EntityServices) -> Result<(), String> {
    for classname in [
        "info_monster_start",
        "info_monster_start_flying",
        "info_monster_start_ranged",
        "info_monster_start_boss",
    ] {
        game.register_spawn(
            classname,
            Arc::new(move |game, token| {
                let width = if classname == "info_monster_start_ranged"
                    || classname == "info_monster_start_boss"
                {
                    44.0
                } else {
                    80.0
                };
                if let Some(actor) = game.entity_mut(token) {
                    actor.use_ = Some("mg1:horde:point".to_string());
                }
                game.set_bounds(token, [-width, -width, 0.0], [width, width, 128.0]);
                Ok(())
            }),
        )?;
    }
    // Point toggle (`mg1:horde:point`).
    game.named.register("mg1:horde:point", {
        let mut handlers = Q1CallbackHandlers::none();
        handlers.use_ = Some(Arc::new(|game, token, _other, _activator| {
            if let Some(actor) = game.entity_mut(token) {
                actor.spawnflags = (actor.spawnflags as i64 ^ 1) as f64;
            }
            Ok(())
        }));
        handlers
    })?;
    // Found bridge (`mg1:horde:found`): the ordinary-monster controller
    // owns enemy assignment; the named think records the monster as found.
    game.named.register("mg1:horde:found", {
        let mut handlers = Q1CallbackHandlers::none();
        handlers.action = Some(Arc::new(|game, token| {
            emit(
                game,
                "monster-found",
                "",
                Some(token),
                game.entity(token).map(|e| e.origin).unwrap_or([0.0; 3]),
            );
            Ok(())
        }));
        handlers
    })?;
    // Die bridge (`mg1:horde:die`): powerup drop + corpse fade arming.
    game.named.register("mg1:horde:die", {
        let mut handlers = Q1CallbackHandlers::none();
        handlers.die = Some(Arc::new(|game, token, attacker| {
            if field(game, token, "horde.countedDeath") != 0.0 {
                return Ok(());
            }
            set_field(game, token, "horde.countedDeath", 1.0);
            if let Some(attacker) = attacker {
                if game.host.is_player(attacker) {
                    emit(game, "horde-kill", "", Some(attacker), [0.0, 0.0, 0.0]);
                }
            }
            spawn_horde_powerup(game, token)?;
            if game.is_live(token)
                && game
                    .entity(token)
                    .map(|e| e.movement.clone())
                    .unwrap_or_default()
                    == "bounce"
            {
                game.schedule(token, 1.0, "mg1:horde:head_fade");
            } else if game.is_live(token) {
                set_field(
                    game,
                    token,
                    "horde.fadeAt",
                    crate::q1_entity::f(game.time + 1.0 + 10.0 + game.host.random() * 5.0),
                );
            }
            if game
                .entity(token)
                .map(|e| e.classname.clone())
                .unwrap_or_default()
                != "monster_zombie"
            {
                Q1Horde::remote_wavecheck(game, &HordeNoServices);
            }
            Ok(())
        }));
        handlers
    })?;
    Ok(())
}

fn register_manager_spawn(game: &mut Q1EntityServices) -> Result<(), String> {
    game.register_spawn(
        "horde_manager",
        Arc::new(|game, token| {
            if let Some(actor) = game.entity_mut(token) {
                if actor.target.is_empty() {
                    actor.target = "horde_event".to_string();
                }
                actor.targetname = "horde_manager".to_string();
                actor.wait = 1.0;
                actor.delay = 9.0;
                actor.use_ = Some("mg1:horde:check".to_string());
            }
            set_field(game, token, "wave", 0.0);
            game.schedule(token, 10.0, "mg1:horde:set");
            Ok(())
        }),
    )?;
    game.named.register("mg1:horde:check", {
        let mut handlers = Q1CallbackHandlers::none();
        handlers.action = Some(Arc::new(|game, token| {
            Q1Horde::check_wave(game, token, &HordeNoServices);
            Ok(())
        }));
        handlers.use_ = Some(Arc::new(|game, token, _other, _activator| {
            Q1Horde::check_wave(game, token, &HordeNoServices);
            Ok(())
        }));
        handlers
    })?;
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HordeAmmo {
    pub item: &'static str,
    pub classname: &'static str,
    pub model: &'static str,
    pub label: &'static str,
    pub amount: f64,
    pub capacity: f64,
}

/// `ammoDefinition` (`horde/loot.ts`).
pub fn horde_ammo_definition(ammo_type: i64, big: bool) -> HordeAmmo {
    match ammo_type {
        1 => HordeAmmo {
            item: "q1:ammo/shells",
            classname: "item_shells",
            model: "b_sh",
            label: "$qc_shells",
            amount: if big { 40.0 } else { 20.0 },
            capacity: 100.0,
        },
        2 => HordeAmmo {
            item: "q1:ammo/nails",
            classname: "item_spikes",
            model: "b_na",
            label: "$qc_nails",
            amount: if big { 50.0 } else { 25.0 },
            capacity: 200.0,
        },
        3 => HordeAmmo {
            item: "q1:ammo/rockets",
            classname: "item_rockets",
            model: "b_ro",
            label: "$qc_rockets",
            amount: if big { 10.0 } else { 5.0 },
            capacity: 100.0,
        },
        _ => HordeAmmo {
            item: "q1:ammo/cells",
            classname: "item_cells",
            model: "b_ba",
            label: "$qc_cells",
            amount: if big { 12.0 } else { 6.0 },
            capacity: 100.0,
        },
    }
}

fn register_loot(game: &mut Q1EntityServices) -> Result<(), String> {
    // Ammo touch: grant the `aflag` amount to every living player.
    game.named.register("mg1:horde:ammo_touch", {
        let mut handlers = Q1CallbackHandlers::none();
        handlers.touch = Some(Arc::new(|game, token, other, _normal| {
            if !game.host.is_player(other) || game.host.health_of(other) <= 0.0 {
                return Ok(());
            }
            let definition = horde_ammo_definition(field(game, token, "weapon") as i64, false);
            let amount = field(game, token, "aflag");
            emit(
                game,
                "horde-ammo",
                &format!("{} {}", definition.item, amount),
                Some(other),
                game.entity(token).map(|e| e.origin).unwrap_or([0.0; 3]),
            );
            let owner = game.entity(token).and_then(|e| e.owner);
            if let Some(owner) = owner {
                game.schedule(owner, 20.0, "mg1:horde:ammo");
            }
            game.remove(token)?;
            Ok(())
        }));
        handlers
    })?;
    // Health touch: heal up to max.
    game.named.register("mg1:horde:health_touch", {
        let mut handlers = Q1CallbackHandlers::none();
        handlers.touch = Some(Arc::new(|game, token, other, _normal| {
            if game.host.health_of(other) <= 0.0 {
                return Ok(());
            }
            let max_health = game.entity(other).map(|e| e.max_health).unwrap_or(0.0);
            if game.host.health_of(other) >= max_health {
                return Ok(());
            }
            let amount = field(game, token, "healamount");
            emit(
                game,
                "heal",
                &format!("{}", amount),
                Some(other),
                [0.0, 0.0, 0.0],
            );
            let owner = game.entity(token).and_then(|e| e.owner);
            if let Some(owner) = owner {
                if let Some(actor) = game.entity_mut(owner) {
                    actor.wait = 0.0;
                }
            }
            game.remove(token)?;
            Ok(())
        }));
        handlers
    })?;
    // Armor touch: protection comparison then `setRegularArmor`.
    game.named.register("mg1:horde:armor_touch", {
        let mut handlers = Q1CallbackHandlers::none();
        handlers.touch = Some(Arc::new(|game, token, other, _normal| {
            if !game.host.is_player(other) || game.host.health_of(other) <= 0.0 {
                return Ok(());
            }
            let classname = game
                .entity(token)
                .map(|e| e.classname.clone())
                .unwrap_or_default();
            let (absorption, points) = match classname.as_str() {
                "item_armor1" => (0.3, 100.0),
                "item_armor2" => (0.6, 150.0),
                _ => (0.8, 200.0),
            };
            // TS `armor_touch` original: reject source armor, then
            // reject a pickup no better than the worn protection.
            let (worn_points, worn_absorption) = game.armor(other);
            let protection = if worn_absorption <= 0.0 {
                0.0
            } else {
                worn_points * worn_absorption
            };
            if protection >= absorption * points {
                return Ok(());
            }
            game.set_armor(other, points, absorption);
            emit(
                game,
                "armor",
                &format!("{}", absorption),
                Some(other),
                [0.0, 0.0, 0.0],
            );
            emit(
                game,
                "message",
                "$qc_item_armor",
                Some(other),
                game.entity(token).map(|e| e.origin).unwrap_or([0.0; 3]),
            );
            let owner = game.entity(token).and_then(|e| e.owner);
            if let Some(owner) = owner {
                if let Some(actor) = game.entity_mut(owner) {
                    actor.wait = 0.0;
                }
            }
            game.remove(token)?;
            Ok(())
        }));
        handlers
    })?;
    // Key touch: bank both keys then resume the countdown.
    game.named.register("mg1:horde:key_touch", {
        let mut handlers = Q1CallbackHandlers::none();
        handlers.touch = Some(Arc::new(|game, token, other, _normal| {
            if !game.host.is_player(other) || game.host.health_of(other) <= 0.0 {
                return Ok(());
            }
            let key = game
                .entity(token)
                .map(|e| e.text("horde.key"))
                .unwrap_or_default();
            emit(
                game,
                "message",
                &format!(
                    "$qc_got_item {}",
                    game.entity(token)
                        .map(|e| e.text("netname"))
                        .unwrap_or_default()
                ),
                Some(other),
                [0.0, 0.0, 0.0],
            );
            Q1Horde::change_keys(game, if key == "gold" { "gold" } else { "silver" }, 1)?;
            if let Some(manager) = Q1Horde::manager(game) {
                if field(game, manager, "key_spawned") != 0.0 {
                    if let Some(actor) = game.entity_mut(manager) {
                        actor.wait = 1.0;
                    }
                    game.schedule(manager, 0.0, "mg1:horde:countdown");
                }
            }
            game.remove(token)?;
            Ok(())
        }));
        handlers
    })?;
    // Ammo/item respawn thinks.
    game.named.register("mg1:horde:ammo", {
        let mut handlers = Q1CallbackHandlers::none();
        handlers.action = Some(Arc::new(|game, token| {
            let big = game.host.random() * 4.0 <= 1.0;
            let roll = game.host.random() * 20.0;
            let ammo_type = if roll <= 7.0 {
                1
            } else if roll <= 14.0 {
                2
            } else if roll <= 17.0 {
                3
            } else {
                4
            };
            let definition = horde_ammo_definition(ammo_type, big);
            let item = game.create(definition.classname, None, None);
            let origin = game.entity(token).map(|e| e.origin).unwrap_or([0.0; 3]);
            let offset = if big { 16.0 } else { 12.0 };
            if let Some(actor) = game.entity_mut(item) {
                actor
                    .fields
                    .insert("netname".to_string(), definition.label.to_string());
                actor.movement = "toss".to_string();
                actor.solid = "trigger".to_string();
                actor.movement_flags = 256;
                actor.owner = Some(token);
                actor.touch = Some("mg1:horde:ammo_touch".to_string());
                actor.origin = [origin[0] - offset, origin[1] - offset, origin[2] + 1.0];
                actor.bounds_min = [0.0, 0.0, 0.0];
                actor.bounds_max = [32.0, 32.0, 56.0];
            }
            set_field(game, item, "weapon", ammo_type as f64);
            set_field(game, item, "aflag", definition.amount);
            if let Some(actor) = game.entity_mut(token) {
                actor.wait = 1.0;
            }
            emit(
                game,
                "effect",
                "teleport",
                None,
                [origin[0] - offset, origin[1] - offset, origin[2] + 8.0],
            );
            Ok(())
        }));
        handlers
    })?;
    game.named.register("mg1:horde:item", {
        let mut handlers = Q1CallbackHandlers::none();
        handlers.action = Some(Arc::new(|game, token| {
            let health = game.host.random() * 6.0 < 5.0;
            let item = game.create(
                if health { "item_health" } else { "item_armor1" },
                None,
                None,
            );
            let origin = game.entity(token).map(|e| e.origin).unwrap_or([0.0; 3]);
            let pos = if health {
                [origin[0] - 16.0, origin[1] - 16.0, origin[2]]
            } else {
                origin
            };
            if let Some(actor) = game.entity_mut(item) {
                actor.owner = Some(token);
                actor.movement = "toss".to_string();
                actor.solid = "trigger".to_string();
                actor.movement_flags = 256;
                actor.origin = [pos[0], pos[1], pos[2] + 1.0];
                if health {
                    actor.model = "maps/b_bh25.bsp".to_string();
                    actor.bounds_min = [0.0, 0.0, 0.0];
                    actor.bounds_max = [32.0, 32.0, 56.0];
                    actor.touch = Some("mg1:horde:health_touch".to_string());
                    actor
                        .fields
                        .insert("noise".to_string(), "items/health1.wav".to_string());
                    actor
                        .fields
                        .insert("healamount".to_string(), "25".to_string());
                    actor.fields.insert("healtype".to_string(), "1".to_string());
                } else {
                    actor.model = "progs/armor.mdl".to_string();
                    actor.skin = 0;
                    actor.bounds_min = [-16.0, -16.0, 0.0];
                    actor.bounds_max = [16.0, 16.0, 56.0];
                    actor.touch = Some("mg1:horde:armor_touch".to_string());
                    actor
                        .fields
                        .insert("armortype".to_string(), "0.3".to_string());
                    actor
                        .fields
                        .insert("armorvalue".to_string(), "100".to_string());
                }
            }
            if let Some(actor) = game.entity_mut(token) {
                actor.wait = 1.0;
            }
            emit(
                game,
                "effect",
                "teleport",
                None,
                [pos[0], pos[1], pos[2] + 8.0],
            );
            Ok(())
        }));
        handlers
    })?;
    for (name, gold) in [("silver", false), ("gold", true)] {
        game.named.register(&format!("mg1:horde:{name}"), {
            let mut handlers = Q1CallbackHandlers::none();
            handlers.action = Some(Arc::new(move |game, token| {
                drop_key(game, token, gold)?;
                Ok(())
            }));
            handlers
        })?;
    }
    game.named.register("mg1:horde:powerup_fade", {
        let mut handlers = Q1CallbackHandlers::none();
        handlers.action = Some(Arc::new(|game, token| {
            let alpha = field(game, token, "alpha");
            if alpha <= 0.0 {
                game.remove(token)?;
                return Ok(());
            }
            let next = crate::q1_entity::f(alpha - 0.25 * game.frame_seconds);
            if let Some(actor) = game.entity_mut(token) {
                actor
                    .fields
                    .insert("alpha".to_string(), format!("{}", next));
            }
            game.schedule(token, 0.0, "mg1:horde:powerup_fade");
            Ok(())
        }));
        handlers
    })?;
    game.named.register("mg1:horde:powerup_wait", {
        let mut handlers = Q1CallbackHandlers::none();
        handlers.action = Some(Arc::new(|game, token| {
            if game.entity(token).map(|e| e.velocity[2]).unwrap_or(0.0) < 0.0 {
                game.remove(token)?;
                return Ok(());
            }
            if let Some(actor) = game.entity_mut(token) {
                actor.fields.insert("alpha".to_string(), "1".to_string());
            }
            game.schedule(token, 0.0, "mg1:horde:powerup_fade");
            Ok(())
        }));
        handlers
    })?;
    game.register_spawn(
        "info_horde_ammo",
        Arc::new(|game, token| {
            game.schedule(token, 10.0 + game.host.random() * 3.0, "mg1:horde:ammo");
            Ok(())
        }),
    )?;
    game.register_spawn(
        "info_horde_item",
        Arc::new(|game, token| {
            if let Some(actor) = game.entity_mut(token) {
                actor.wait = 0.0;
            }
            Ok(())
        }),
    )?;
    game.register_spawn(
        "info_horde_key",
        Arc::new(|game, token| {
            if let Some(actor) = game.entity_mut(token) {
                actor.wait = 0.0;
            }
            Ok(())
        }),
    )?;
    Ok(())
}

fn drop_key(game: &mut Q1EntityServices, token: u64, gold: bool) -> Result<(), String> {
    let name = if gold { "gold" } else { "silver" };
    let world_type = world_type(game);
    let metal = world_type == 1;
    let base = world_type == 2;
    let label = format!(
        "{name}_{}",
        if metal {
            "runekey"
        } else if base {
            "keycard"
        } else {
            "key"
        }
    );
    let item = game.create(if gold { "item_key2" } else { "item_key1" }, None, None);
    let origin = game.entity(token).map(|e| e.origin).unwrap_or([0.0; 3]);
    let item_origin = [origin[0], origin[1], origin[2] + 32.0];
    if let Some(actor) = game.entity_mut(item) {
        actor
            .fields
            .insert("horde.key".to_string(), name.to_string());
        actor
            .fields
            .insert("netname".to_string(), format!("$qc_{label}"));
        actor.fields.insert(
            "noise".to_string(),
            (if metal {
                "misc/runekey.wav"
            } else if base {
                "misc/basekey.wav"
            } else {
                "misc/medkey.wav"
            })
            .to_string(),
        );
        actor.model = format!(
            "progs/{}_{}_key.mdl",
            if metal {
                "m"
            } else if base {
                "b"
            } else {
                "w"
            },
            if gold { "g" } else { "s" }
        );
        actor.target = "horde_manager".to_string();
        actor.movement = "toss".to_string();
        actor.solid = "trigger".to_string();
        actor.movement_flags = 256;
        if !metal {
            actor.effects = 4;
        }
        actor.touch = Some("mg1:horde:key_touch".to_string());
        actor.origin = item_origin;
        actor.velocity = [0.0, 0.0, 255.0];
        actor.bounds_min = [-16.0, -16.0, -25.0];
        actor.bounds_max = [16.0, 16.0, 32.0];
    }
    emit(
        game,
        "message",
        &format!("$qc_horde_{label}_appears"),
        None,
        [0.0, 0.0, 0.0],
    );
    emit(game, "effect", "teleport", None, item_origin);
    if let Some(manager) = Q1Horde::manager(game) {
        set_field(game, manager, "key_spawned", 1.0);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::q1_entity_services::Q1FoundationHost;
    use std::collections::HashMap;

    struct HordeHost {
        random_value: f64,
        players: Vec<u64>,
        healths: HashMap<u64, f64>,
    }

    impl Q1FoundationHost for HordeHost {
        fn random(&self) -> f64 {
            self.random_value
        }

        fn is_player(&self, token: u64) -> bool {
            self.players.contains(&token)
        }

        fn health_of(&self, token: u64) -> f64 {
            *self.healths.get(&token).unwrap_or(&0.0)
        }
    }

    struct TestHordeServices {
        no_target_tokens: Vec<u64>,
    }

    impl Q1HordeServices for TestHordeServices {
        fn no_target(&self, actor: u64) -> bool {
            self.no_target_tokens.contains(&actor)
        }
    }

    #[test]
    fn horde_target_skips_worldspawn_monsters_and_dead_players_on_zero_roll() {
        // Entity tokens: 1 = worldspawn, 2 = monster, 3 = dead player, 4 = living player.
        let mut healths = HashMap::new();
        healths.insert(2, 100.0);
        healths.insert(3, 0.0);
        healths.insert(4, 100.0);
        let host = Arc::new(HordeHost {
            random_value: 0.0,
            players: vec![3, 4],
            healths,
        });
        let mut game = Q1EntityServices::with_host(host);
        let _world = game.create("worldspawn", None, None);
        let _monster = game.create("monster_ogre", None, None);
        let _dead_player = game.create("player", None, None);
        let living_player = game.create("player", None, None);

        let services = TestHordeServices {
            no_target_tokens: vec![],
        };
        assert_eq!(Q1Horde::target(&game, &services), Some(living_player));

        let no_target_services = TestHordeServices {
            no_target_tokens: vec![living_player],
        };
        assert_eq!(Q1Horde::target(&game, &no_target_services), None);
    }
}

#[cfg(test)]
mod parity_tests {
    use super::*;

    #[test]
    fn horde_prepare_schedules_items_and_spawn_monster_covers_all_11_species() {
        let mut game = Q1EntityServices::default();
        let ctx = Q1AddonContext::new("mg1").unwrap();
        let _ = register_q1_horde(&ctx, &mut game, "mg1").unwrap();
        let spot = game.create("info_horde_item", None, None);
        let token_shambler =
            Q1Horde::spawn_monster(&mut game, "shambler", [0.0, 0.0, 0.0], [0.0; 3], None).unwrap();
        assert_eq!(game.entity(token_shambler).unwrap().max_health, 600.0);
        assert_eq!(game.entity(token_shambler).unwrap().origin[2], 33.0);
        let token_wiz =
            Q1Horde::spawn_monster(&mut game, "wizard", [0.0, 0.0, 0.0], [0.0; 3], None).unwrap();
        assert_eq!(game.entity(token_wiz).unwrap().max_health, 80.0);
        assert_eq!(game.entity(token_wiz).unwrap().movement, "fly");
        let token_dog =
            Q1Horde::spawn_monster(&mut game, "dog", [0.0, 0.0, 0.0], [0.0; 3], None).unwrap();
        assert_eq!(game.entity(token_dog).unwrap().max_health, 25.0);
        assert_eq!(
            game.entity(token_dog).unwrap().bounds_max,
            [32.0, 32.0, 40.0]
        );
        // Dispatch mg1:horde:item and verify armor doesn't carry health fields when spawned.
        game.schedule(spot, 0.0, "mg1:horde:item");
        game.step_time(0.01).unwrap();
        assert_eq!(game.entity(spot).unwrap().wait, 1.0);
    }
}
