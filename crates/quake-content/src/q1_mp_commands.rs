// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 missionpack command kernels. Pure core of
//! `src/content/q1/missionpacks/commands.ts`.

/// Powerup cheat impulses.
pub const POWERUP_CHEATS: [i32; 3] = [200, 201, 255];
/// Cheat powerup names: wetsuit/empathy/quad.
pub const CHEAT_POWERUPS: [&str; 3] = ["hipnotic:wetsuit", "hipnotic:empathy", "quad"];
/// Cheat powerup keys.
pub const CHEAT_KEYS: [&str; 3] = ["$qc_wetsuit_cheat", "$qc_empathy_cheat", "$qc_quad_cheat"];
/// Genocide impulse.
pub const GENOCIDE_IMPULSE: i32 = 205;
/// Genocide damage: health + 10.
pub const GENOCIDE_BONUS: i32 = 10;
/// Cheat powerup duration.
pub const CHEAT_DURATION: f64 = 30.0;

/// Powerup cheat index.
pub fn cheat_index(impulse: i32) -> Option<usize> {
    POWERUP_CHEATS.iter().position(|entry| *entry == impulse)
}
/// Powerup name by impulse.
pub fn cheat_powerup(impulse: i32) -> Option<&'static str> {
    cheat_index(impulse).map(|index| CHEAT_POWERUPS[index])
}
/// Cheat key by impulse.
pub fn cheat_key(impulse: i32) -> Option<&'static str> {
    cheat_index(impulse).map(|index| CHEAT_KEYS[index])
}
/// Genocide damage.
pub fn genocide_damage(health: i32) -> i32 {
    health + GENOCIDE_BONUS
}
/// Dump coordinates toggle.
pub fn dump_toggle(current: i32) -> i32 {
    1 - current
}

// ---- live impulse layer (`missionpacks/commands.ts`) ----

use crate::q1_entity::f;
use crate::q1_entity_services::{Q1EntityServices, Q1HostEvent};
use crate::q1_mp_player::MissionPackPlayers;
use crate::q1_types::{weapon_item, WEAPONS};

/// TS `MissionPackCommandOptions` subset: the optional cheat-arsenal
/// grant and cheats switch. Developer output routes through the
/// `developer-message` host event.
pub trait MissionPackCommandServices {
    /// `options.cheatArsenal?.(actor, category) ?? false`: true when
    /// the host already granted that category.
    fn cheat_arsenal(&mut self, actor: u64, category: &str) -> bool {
        let _ = (actor, category);
        false
    }

    /// `options.cheatsAllowed?.() ?? false`: true when cheats are on.
    fn cheats_allowed(&self) -> bool {
        false
    }
}

/// Fail-closed services: no arsenal granted, cheats off.
pub struct NoMissionPackCommandServices;

impl MissionPackCommandServices for NoMissionPackCommandServices {}

/// TS `MissionPackCommandOptions`: the optional cheat-arsenal grant,
/// cheats switch, and developer-message sink. Every field is optional;
/// an absent callback means the TS `?.(...) ?? false` fail-closed
/// default (or a dropped developer message).
#[derive(Default)]
pub struct MissionPackCommandOptions {
    /// `cheatArsenal?.(actor, category) ?? false`.
    pub cheat_arsenal: Option<Box<dyn FnMut(u64, &str) -> bool>>,
    /// `cheatsAllowed?.() ?? false`.
    pub cheats_allowed: Option<Box<dyn Fn() -> bool>>,
    /// `developerMessage?.(text)`.
    pub developer_message: Option<Box<dyn FnMut(&str)>>,
}

impl MissionPackCommandOptions {
    /// `developerMessage?.(text)`: dropped when the sink is absent.
    pub fn emit_developer_message(&mut self, text: &str) {
        if let Some(sink) = &mut self.developer_message {
            sink(text);
        }
    }
}

impl MissionPackCommandServices for MissionPackCommandOptions {
    fn cheat_arsenal(&mut self, actor: u64, category: &str) -> bool {
        self.cheat_arsenal
            .as_mut()
            .map(|grant| grant(actor, category))
            .unwrap_or(false)
    }

    fn cheats_allowed(&self) -> bool {
        self.cheats_allowed
            .as_ref()
            .map(|switch| switch())
            .unwrap_or(false)
    }
}

fn emit_mp(game: &Q1EntityServices, kind: &str, detail: &str, token: Option<u64>, at: [f64; 3]) {
    game.host.emit(&Q1HostEvent {
        kind: kind.to_string(),
        detail: detail.to_string(),
        token,
        at,
    });
}

/// `missionMessage(game, null, key)`: a broadcast message event.
fn mission_message(game: &Q1EntityServices, key: &str) {
    emit_mp(game, "message", key, None, [0.0, 0.0, 0.0]);
}

fn world_number(game: &Q1EntityServices, key: &str) -> f64 {
    game.world_token
        .and_then(|w| game.entity(w))
        .map(|e| e.number(key))
        .unwrap_or(0.0)
}

fn set_world_number(game: &mut Q1EntityServices, key: &str, value: f64) {
    if let Some(world) = game.world_token {
        if let Some(actor) = game.entity_mut(world) {
            actor
                .fields
                .insert(key.to_string(), format!("{}", f(value)));
        }
    }
}

/// `base.campaign.readFlags` over the world actor.
fn read_campaign_flags(game: &Q1EntityServices) -> i32 {
    world_number(game, "campaign_flags") as i32
}

/// `base.campaign.writeFlags` over the world actor.
fn write_campaign_flags(game: &mut Q1EntityServices, flags: i32) {
    set_world_number(game, "campaign_flags", flags as f64);
}

/// TS `setCount`: absolute count write; an existing entry keeps its
/// capacity (TS `{ ...entry, count }`), a fresh entry gets the given
/// capacity (TS `{ item, count, capacity }`).
fn configure_count(game: &mut Q1EntityServices, actor: u64, item: &str, count: i64, capacity: i64) {
    let key = format!("inv:{item}");
    let exists = game
        .entity(actor)
        .map(|e| e.fields.contains_key(&key))
        .unwrap_or(false);
    if let Some(player) = game.entity_mut(actor) {
        player.fields.insert(key, format!("{count}"));
    }
    let detail = if exists {
        format!("{item}:{count}")
    } else {
        format!("{item}:{count}:{capacity}")
    };
    let at = game
        .entity(actor)
        .map(|e| e.origin)
        .unwrap_or([0.0, 0.0, 0.0]);
    emit_mp(game, "inventory-configure", &detail, Some(actor), at);
}

/// `missionPackCommand`: returns true when the impulse was handled.
///
/// `actor` is the pressing player's token; `pack` is `"hipnotic"` or
/// `"rogue"`. Impulses: 9 cheat arsenal, 11 campaign flags, 255 quad,
/// hipnotic-only 200 wetsuit / 201 empathy / 205 genocide / 202
/// entity-head list / 203 entity+origin list / 206 dump-coordinates
/// toggle.
pub fn mission_pack_command<S: MissionPackCommandServices>(
    game: &mut Q1EntityServices,
    players: &mut MissionPackPlayers,
    actor: u64,
    pack: &str,
    impulse: i32,
    services: &mut S,
) -> Result<bool, String> {
    let multiplayer = game.deathmatch != 0 || game.coop;
    if impulse == 9 {
        if multiplayer && (!game.edition_rerelease || !services.cheats_allowed()) {
            return Ok(true);
        }
        let selected_weapons = services.cheat_arsenal(actor, "weapons");
        if !selected_weapons {
            for weapon in WEAPONS {
                configure_count(game, actor, &weapon_item(weapon), 1, 1);
            }
            for weapon in crate::q1_mission_weapons::MISSION_WEAPONS {
                if weapon.id.starts_with(&format!("{pack}:")) {
                    configure_count(game, actor, &weapon_item(weapon.id), 1, 1);
                }
            }
        }
        configure_count(game, actor, "q1:key/silver", 1, 1);
        configure_count(game, actor, "q1:key/gold", 1, 1);
        if !services.cheat_arsenal(actor, "ammo") {
            configure_count(game, actor, "q1:ammo/shells", 100, 100);
            configure_count(game, actor, "q1:ammo/nails", 200, 200);
            configure_count(game, actor, "q1:ammo/rockets", 100, 100);
            configure_count(game, actor, "q1:ammo/cells", 200, 100);
            if pack == "rogue" {
                configure_count(game, actor, "rogue:ammo/lava-nails", 200, 200);
                configure_count(game, actor, "rogue:ammo/multi-rockets", 100, 100);
                configure_count(game, actor, "rogue:ammo/plasma", 100, 100);
            }
        }
        if !selected_weapons {
            game.select_weapon(actor, "rocketlauncher");
        }
        return Ok(true);
    }
    if impulse == 11 {
        write_campaign_flags(game, f(read_campaign_flags(game) as f64 * 2.0 + 1.0) as i32);
        return Ok(true);
    }
    if impulse == 255 || (pack == "hipnotic" && (impulse == 200 || impulse == 201)) {
        if multiplayer {
            return Ok(true);
        }
        let powerup = cheat_powerup(impulse).unwrap_or("quad");
        players.powerup(powerup, CHEAT_DURATION, game.time);
        let key = cheat_key(impulse).unwrap_or("$qc_quad_cheat");
        if pack == "rogue" {
            let text = if game.edition_rerelease {
                key
            } else {
                "quad cheat\n"
            };
            emit_mp(
                game,
                "developer-message",
                text,
                Some(actor),
                [0.0, 0.0, 0.0],
            );
        } else {
            mission_message(game, key);
        }
        return Ok(true);
    }
    if pack != "hipnotic" {
        return Ok(false);
    }
    if impulse == 205 {
        if multiplayer {
            return Ok(true);
        }
        mission_message(game, "$qc_genocide_cheat");
        if let Some(world) = game.world_token {
            let targets: Vec<(u64, f64)> = game
                .entities
                .iter()
                .filter(|e| e.token != world && e.is_monster() && game.health(e.token) > 0.0)
                .map(|e| (e.token, game.health(e.token)))
                .collect();
            for (token, health) in targets {
                game.damage(
                    token,
                    world,
                    Some(world),
                    health + GENOCIDE_BONUS as f64,
                    "direct",
                )?;
            }
        }
        return Ok(true);
    }
    if impulse == 202 || impulse == 203 {
        let mut ordinal = 0usize;
        for token in game.entities.iter().map(|e| e.token).collect::<Vec<_>>() {
            if Some(token) == game.world_token {
                continue;
            }
            ordinal += 1;
            if impulse == 203 && game.health(token) <= 0.0 {
                continue;
            }
            let classname = game.classname(token);
            let origin = game
                .entity(token)
                .map(|e| e.origin)
                .unwrap_or([0.0, 0.0, 0.0]);
            let line = if impulse == 202 {
                format!("{ordinal} {classname}\n")
            } else {
                format!(
                    "{ordinal} {classname} '{} {} {}'\n--------------------\n",
                    f(origin[0]),
                    f(origin[1]),
                    f(origin[2])
                )
            };
            emit_mp(game, "developer-message", &line, Some(actor), origin);
        }
        return Ok(true);
    }
    if impulse == 206 {
        if game.world_token.is_some() {
            let next = dump_toggle(world_number(game, "hipnotic:dump-coordinates") as i32);
            set_world_number(game, "hipnotic:dump-coordinates", next as f64);
            if next == 1 {
                mission_message(game, "$qc_dump_player_loc");
            }
        }
        return Ok(true);
    }
    Ok(false)
}

/// `dumpMissionPackCoordinates`: when the world `hipnotic:dump-coordinates`
/// word is 1 and the player's attack cooldown has elapsed, broadcast
/// `Player: 'x y z'\n` carrying the player's body origin (TS
/// `game.message(null, ..., false)` routes through the file's
/// broadcast `message` event with no target token). A missing player
/// body is a no-op, matching `host.bodies.read(...) === null`.
pub fn dump_mission_pack_coordinates(game: &Q1EntityServices, actor: u64) {
    if world_number(game, "hipnotic:dump-coordinates") != 1.0 {
        return;
    }
    let attack_finished = game.entity(actor).map(|e| e.attack_finished).unwrap_or(0.0);
    if game.time < attack_finished {
        return;
    }
    let origin = match game.entity(actor).map(|e| e.origin) {
        Some(origin) => origin,
        None => return,
    };
    let text = format!(
        "Player: '{} {} {}'\n",
        f(origin[0]),
        f(origin[1]),
        f(origin[2])
    );
    emit_mp(game, "message", &text, None, [0.0, 0.0, 0.0]);
}
