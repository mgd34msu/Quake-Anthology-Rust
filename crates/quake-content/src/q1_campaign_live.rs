// SPDX-License-Identifier: GPL-2.0-or-later
//! NEEDS-LIB-REGISTRATION: add `pub mod q1_campaign_live;` to lib.rs (orchestrator step).
//! Campaign / addon-command / addon-pickup / boss-teleport / species-variant /
//! gremlin-AI / chthon / lava-man / mission-pack live layer.
//!
//! Ports the live behavior of `src/content/q1/addons/campaign.ts`
//! (`registerCampaignAddons`), `addons/commands.ts` (omnicide / handle /
//! frame), `addons/items/pickups.ts` (remaining MG3 spawns beyond
//! `q1_mg3_live::register_mg3_pickups`),
//! `addons/monsters/bosses/final.ts` (boss teleport + sphere chunk),
//! `addons/monsters/bosses/oldnew-children.ts` (blaster/vortex),
//! `missionpacks/monsters/species-variants.ts`,
//! `missionpacks/monsters/gremlin-ai.ts`,
//! `addons/monsters/ordinary/chthon.ts`,
//! `missionpacks/monsters/lavaman.ts` (damage hook), and
//! `missionpacks/{commands,backpacks,presentation}.ts`.
//!
//! The QuakeC `content/q1/quakec` derivation layer lives in
//! `quake-guest::qc_derivation` (this crate does not depend on the guest,
//! so the pinned values there are consumed as opaque words): program
//! walks for armor/damage/pickup/weapon stages and the id1 bindings
//! are documented in that module's header.
//!
//! Reuses the pure kernels in `q1_addon_commands`, `q1_mp_commands`,
//! `q1_backpack`, `q1_missionpack_live`, `sphere_points`, `q1_lavaman`,
//! `q1_addon_monsters` and `q1_addon_boss_runtime`. All effects flow
//! through `Q1EntityServices` actor fields and `host.emit` events;
//! player words live in actor `fields`, inventory/combat writes map to
//! `host.emit`, and world traces (drop-to-floor, line of sight) stay
//! host remainders emitted as events, never canned success.

use std::sync::Arc;

use crate::q1_addon_boss_runtime::boss_later;
use crate::q1_addon_commands::{
    mg1_clear_last_sigil, mg1_last_sigil, BLOODY_ACTIVE, BLOODY_DISCOVERED, BLOODY_NEWGAME,
    MG1_ALL_SIGILS, OMNICIDE_MOVE_FLAGS,
};
use crate::q1_addon_context::{program_switches, Q1AddonContext};
use crate::q1_addon_monsters::{
    chthon_shock, gremlin_gorge_action, gremlin_gorge_gate, gremlin_melee_damage,
    gremlin_shotgun_pellets, gremlin_steal_cap, gremlin_victim_gate, gremlin_victim_range,
};
use crate::q1_audit_port::Q1SourceFinale;
use crate::q1_backpack::rogue_base_weapon;
use crate::q1_callbacks::Q1CallbackHandlers;
use crate::q1_entity::f;
use crate::q1_entity_services::{Q1EntityServices, Q1HostEvent};
use crate::q1_mg3_live::start_mg3_item;
use crate::q1_missionpack_live::{
    footstep_accumulate, footstep_locomotion, head_flies_chance, ogre_boss_promote,
    ogre_boss_velocity, statue_frozen, tarbaby_mitosis, tarbaby_tier, zombie_mode, ZombieMode,
};
use crate::q1_mp_commands::{
    cheat_key, cheat_powerup, dump_toggle, genocide_damage, CHEAT_DURATION,
};
use crate::q1_registration::movedir_of;
use crate::sphere_points::sphere_point;

pub const MG3_ITEM_PREFIX: &str = "mg3:items:";
pub const MG3_SPAWNED_ITEM: i32 = 4;
pub const MG3_BLOODY_SHOTGUN: i32 = 1;
pub const MG3_BLOODY_SUPER_SHOTGUN: i32 = 2;
pub const TETTE: i32 = 512;
pub const BOSS_KILLABLE: i32 = 2;
pub const CHTHON_HEALTH: f64 = 4000.0;
pub const LAVAMAN_ROCK_DAMAGE: f64 = 40.0;
pub const LAVAMAN_SHAMBLER_DAMAGE: f64 = 20.0;
pub const GREMLIN_SEARCH_RADIUS: f64 = 1000.0;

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

fn text(game: &Q1EntityServices, token: u64, key: &str) -> String {
    game.entity(token).map(|e| e.text(key)).unwrap_or_default()
}

fn set_text(game: &mut Q1EntityServices, token: u64, key: &str, value: &str) {
    if let Some(actor) = game.entity_mut(token) {
        actor.fields.insert(key.to_string(), value.to_string());
    }
}

fn origin(game: &Q1EntityServices, token: u64) -> [f64; 3] {
    game.entity(token)
        .map(|e| e.origin)
        .unwrap_or([0.0, 0.0, 0.0])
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

fn set_spawn(
    game: &mut Q1EntityServices,
    classname: &str,
    handler: crate::q1_entity_services::Q1SpawnFn,
) -> Result<(), String> {
    if game.has_spawn(classname) {
        game.replace_spawn(classname, handler)
    } else {
        game.register_spawn(classname, handler)
    }
}

fn campaign_flags(game: &Q1EntityServices) -> i32 {
    game.world_token
        .and_then(|w| game.entity(w))
        .map(|e| e.number("campaign_flags") as i32)
        .unwrap_or(0)
}

fn set_campaign_flags(game: &mut Q1EntityServices, flags: i32) {
    if let Some(world) = game.world_token {
        if let Some(actor) = game.entity_mut(world) {
            actor
                .fields
                .insert("campaign_flags".to_string(), format!("{}", f(flags as f64)));
        }
    }
}

fn spawnflags_of(game: &Q1EntityServices, token: u64) -> i32 {
    game.entity(token).map(|e| e.spawnflags as i32).unwrap_or(0)
}

fn world_text(game: &Q1EntityServices, key: &str) -> String {
    game.world_token
        .and_then(|w| game.entity(w))
        .map(|e| e.text(key))
        .unwrap_or_default()
}

fn set_world_text(game: &mut Q1EntityServices, key: &str, value: &str) {
    if let Some(world) = game.world_token {
        if let Some(actor) = game.entity_mut(world) {
            actor.fields.insert(key.to_string(), value.to_string());
        }
    }
}

fn world_num(game: &Q1EntityServices, key: &str) -> f64 {
    game.world_token
        .and_then(|w| game.entity(w))
        .map(|e| e.number(key))
        .unwrap_or(0.0)
}

/// TS option reads with an absent-means-true default (`registered ?? true`,
/// `officialCampaign !== false`) over the world-actor field seam.
fn world_flag_default_true(game: &Q1EntityServices, key: &str) -> bool {
    match game.world_token.and_then(|w| game.entity(w)) {
        Some(world) => !world.fields.contains_key(key) || world.number(key) != 0.0,
        None => true,
    }
}

/// `context.services.cvar("horde")` over the world-actor seam (as in
/// `q1_travel::addon_horde_cvar`).
fn horde_active(game: &Q1EntityServices) -> bool {
    world_num(game, "horde") != 0.0
}

/// `samelevel` cvar / `base.options.sameLevel` over the world-actor seam.
fn same_level(game: &Q1EntityServices) -> bool {
    world_num(game, "samelevel") != 0.0
}

fn vadd(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [f(a[0] + b[0]), f(a[1] + b[1]), f(a[2] + b[2])]
}

fn vscale(a: [f64; 3], s: f64) -> [f64; 3] {
    [f(a[0] * s), f(a[1] * s), f(a[2] * s)]
}

/// `context.initTrigger`: coop gate, MG3 rune gate, then the trigger body.
fn init_campaign_trigger(game: &mut Q1EntityServices, program: &str, token: u64) {
    if Q1AddonContext::removed_outside_coop(game, token, game.coop, false) {
        return;
    }
    if Q1AddonContext::removed_for_runes(game, token, program, campaign_flags(game)) {
        return;
    }
    Q1AddonContext::init_trigger(game, token);
}

// ---- addons/campaign.ts: registerCampaignAddons ----

/// Intermission-rule `touch`: stash the trigger `endtext` for the finale
/// stage; leaving `mgend` clears the campaign flags.
pub fn campaign_intermission_touch(game: &mut Q1EntityServices, trigger: u64) {
    let endtext = text(game, trigger, "endtext");
    set_world_text(game, "addon.intermissiontext", &endtext);
    if game.map_name == "mgend" {
        set_campaign_flags(game, 0);
    }
}

/// Horde rotation for the travel rule (`horde1` wraps from any other map).
pub fn horde_next_map(map_name: &str) -> &'static str {
    match map_name {
        "horde1" => "horde2",
        "horde2" => "horde3",
        "horde3" => "horde4",
        _ => "horde1",
    }
}

/// Intermission-rule `begin`: completion/secret achievements, then the
/// horde-manager gib sweep outside MG3.
pub fn campaign_intermission_begin(game: &mut Q1EntityServices, program: &str, map: &str) {
    if world_flag_default_true(game, "official_campaign") {
        let complete = match game.map_name.as_str() {
            "e5end" => Some("E5END"),
            "mgend" => Some("MGEND"),
            "boss" if program == "mg3" && (map == "start" || map == "map1") => Some("MG3"),
            _ => None,
        };
        if let Some(complete) = complete {
            emit(
                game,
                "achievement",
                &format!("ACH_COMPLETE_{complete}"),
                None,
                [0.0, 0.0, 0.0],
            );
            if game.skill == 3 {
                emit(
                    game,
                    "achievement",
                    &format!("ACH_COMPLETE_{complete}_NIGHTMARE"),
                    None,
                    [0.0, 0.0, 0.0],
                );
            }
        }
    }
    if game.map_name == "e5m6" && map == "e5sm2" {
        emit(game, "achievement", "ACH_FIND_E5M8", None, [0.0, 0.0, 0.0]);
    }
    if game.map_name == "mge1m1" && map == "mge1m3" {
        emit(
            game,
            "achievement",
            "ACH_FIND_MGE1M3",
            None,
            [0.0, 0.0, 0.0],
        );
    }
    if program != "mg3" {
        let manager = game
            .entities
            .iter()
            .find(|e| e.classname == "horde_manager")
            .map(|e| e.token);
        if let Some(manager) = manager {
            game.cancel(manager);
            let name = format!("{program}:campaign:gib_monster");
            let monsters: Vec<u64> = game
                .entities
                .iter()
                .filter(|e| e.text("category") == "monster")
                .map(|e| e.token)
                .collect();
            for monster in monsters {
                let delay = 0.2 + game.host.random() * 1.8;
                game.schedule(monster, delay, &name);
            }
        }
    }
}

/// Intermission-rule `finale`: stage 2 picks the episode text (or the
/// world `endtext` / stashed intermission text) and always clears the
/// stash; stage 3 is the shareware sell screen or the MG1 all-runes
/// text. `None` is the TS `null` (skip the base text and travel).
pub fn campaign_finale(
    game: &mut Q1EntityServices,
    program: &str,
    stage: i32,
) -> Option<Q1SourceFinale> {
    if stage == 2 {
        let registered = world_flag_default_true(game, "registered");
        let text = match game.map_name.as_str() {
            "e1m7" => {
                if registered {
                    "$qc_finale_e1".to_string()
                } else {
                    "$qc_finale_e1_shareware".to_string()
                }
            }
            "e2m6" => "$qc_finale_e2".to_string(),
            "e3m6" => "$qc_finale_e3".to_string(),
            "e4m7" => "$qc_finale_e4".to_string(),
            _ => {
                let endtext = world_text(game, "endtext");
                if endtext.is_empty() {
                    world_text(game, "addon.intermissiontext")
                } else {
                    endtext
                }
            }
        };
        set_world_text(game, "addon.intermissiontext", "");
        if text.is_empty() {
            return None;
        }
        return Some(Q1SourceFinale::Finale { text, track: 2 });
    }
    if stage == 3 {
        if !world_flag_default_true(game, "registered") {
            return Some(Q1SourceFinale::SellScreen);
        }
        if program != "mg3" && (campaign_flags(game) & MG1_ALL_SIGILS) == MG1_ALL_SIGILS {
            return Some(Q1SourceFinale::Finale {
                text: "$qc_mg1_endtext_all_runes".to_string(),
                track: 2,
            });
        }
    }
    None
}

/// Intermission-rule `travel`: same-level and horde rotations, the MG3
/// Bloody Nightmare `secret2` detour, and the singleplayer `start`
/// credits disconnect. Returns `true` when the travel was handled.
pub fn campaign_travel(
    game: &mut Q1EntityServices,
    program: &str,
    map: &str,
    cause: Option<u64>,
) -> bool {
    if same_level(game) {
        let current = game.map_name.clone();
        emit(game, "travel", &current, cause, [0.0, 0.0, 0.0]);
        return true;
    }
    if program != "mg3" && horde_active(game) {
        let next = horde_next_map(&game.map_name);
        emit(game, "travel", next, cause, [0.0, 0.0, 0.0]);
        return true;
    }
    let flags = campaign_flags(game);
    if program == "mg3"
        && game.map_name == "hub"
        && (flags & (BLOODY_ACTIVE | BLOODY_NEWGAME)) == (BLOODY_ACTIVE | BLOODY_NEWGAME)
        && map == "secret2"
    {
        emit(game, "travel", "boss2", cause, [0.0, 0.0, 0.0]);
        return true;
    }
    if map == "start" && !game.coop && game.deathmatch == 0 {
        emit(
            game,
            "server-command",
            "menu_credits\ndisconnect\n",
            None,
            [0.0, 0.0, 0.0],
        );
        return true;
    }
    false
}

/// `levelRules.travelTo`: the campaign travel rule first, else travel.
fn travel_to(game: &mut Q1EntityServices, program: &str, map: &str, cause: Option<u64>) {
    if !campaign_travel(game, program, map, cause) {
        emit(game, "travel", map, cause, [0.0, 0.0, 0.0]);
    }
}

/// Sigil touch: broadcast, sound, effect, flag write, hunger timer, targets.
pub fn campaign_sigil_touch(
    game: &mut Q1EntityServices,
    program: &str,
    token: u64,
    other: u64,
) -> Result<(), String> {
    if game
        .entity(token)
        .map(|e| e.solid.as_str() != "trigger")
        .unwrap_or(false)
    {
        return Ok(());
    }
    if !game.host.is_player(other) || game.host.health_of(other) <= 0.0 {
        return Ok(());
    }
    emit(
        game,
        "broadcast",
        &text(game, token, "netname"),
        Some(token),
        origin(game, token),
    );
    emit(
        game,
        "sound",
        "misc/runekey.wav",
        Some(other),
        origin(game, token),
    );
    emit(game, "effect", "pickup", Some(other), origin(game, token));
    if let Some(actor) = game.entity_mut(token) {
        actor.solid = "none".to_string();
        actor.model = String::new();
    }
    let bits = if program == "mg3" {
        num(game, token, "style") as i32
    } else {
        spawnflags_of(game, token) & MG1_ALL_SIGILS
    };
    let prev = campaign_flags(game);
    let add = if program == "mg3" { 0 } else { bits << 6 };
    set_campaign_flags(game, prev | bits | add);
    if program != "mg3" && horde_active(game) && (bits & 2) != 0 {
        let due = game.time + 10.0;
        let players: Vec<u64> = game
            .entities
            .iter()
            .filter(|e| game.host.is_player(e.token))
            .map(|e| e.token)
            .collect();
        for player in players {
            set_num(game, player, "hunger_time", due);
        }
    }
    emit(
        game,
        "rune-collected",
        &format!("{program}:{bits}"),
        Some(other),
        origin(game, token),
    );
    game.use_targets(token, Some(other))
}

/// Drop-item action: trace 256 down to the floor (remove when the trace
/// starts solid or misses), land, and hide MG3 flag-128 sigils until used.
/// The TS hull trace uses the body bounds; the Rust trace is a point trace
/// over installed hulls, so the bounds argument has no seam here.
pub fn campaign_drop_item(
    game: &mut Q1EntityServices,
    program: &str,
    token: u64,
) -> Result<(), String> {
    if game.entity(token).is_none() {
        return Ok(());
    }
    let start = vadd(origin(game, token), [0.0, 0.0, 6.0]);
    let end = vadd(start, [0.0, 0.0, -256.0]);
    let floor = game.trace(start, end, Some(token), true);
    if floor.start_solid || floor.fraction == 1.0 {
        return game.remove(token);
    }
    if let Some(actor) = game.entity_mut(token) {
        actor.origin = floor.end;
        actor.velocity = [0.0, 0.0, 0.0];
        actor.ground = floor.actor;
    }
    game.link(token);
    if program == "mg3" && (spawnflags_of(game, token) & 128) != 0 {
        if let Some(actor) = game.entity_mut(token) {
            actor.model = String::new();
            actor.solid = "none".to_string();
        }
        game.link(token);
    }
    Ok(())
}

/// Hub touch: lethal damage while exits are closed (`no_exit` is the TS
/// `game.options.noExit` global, read over the world-actor seam), else
/// the changelevel chain — intermission-rule touch, player-exited hook,
/// targets, then immediate travel for flagged singleplayer exits or
/// the deferred `hub_changelevel`.
pub fn campaign_hub_touch(
    game: &mut Q1EntityServices,
    program: &str,
    token: u64,
    other: u64,
) -> Result<(), String> {
    if !game.host.is_player(other) {
        return Ok(());
    }
    let no_exit = world_num(game, "no_exit") as i32;
    if no_exit == 1 || (no_exit == 2 && game.map_name != "start") {
        return game.damage(other, token, Some(token), 50000.0, "direct");
    }
    campaign_intermission_touch(game, token);
    emit(game, "player-exited", "", Some(other), origin(game, token));
    game.use_targets(token, Some(other))?;
    let map = if same_level(game) {
        game.map_name.clone()
    } else {
        text(game, token, "map")
    };
    if (spawnflags_of(game, token) & 1) != 0
        && game.deathmatch == 0
        && text(game, token, "endtext").is_empty()
    {
        travel_to(game, program, &map, Some(other));
        return Ok(());
    }
    if let Some(actor) = game.entity_mut(token) {
        actor.touch = None;
        actor.activator = Some(other);
    }
    game.schedule(token, 0.1, &format!("{program}:campaign:hub_changelevel"));
    Ok(())
}

/// Hub changelevel: begin the intermission, then advance the finale
/// one stage for flagged exits — finale music/text, sell screen, or
/// travel. The stage clock and base achievements stay with
/// `q1_rules::level_begin` at the composition seam (`begin` leaves the
/// rules at stage 1, so the advance always consults stage 2).
pub fn campaign_hub_changelevel(
    game: &mut Q1EntityServices,
    program: &str,
    token: u64,
) -> Result<(), String> {
    let map = text(game, token, "map");
    let activator = game.entity(token).and_then(|e| e.activator);
    campaign_intermission_begin(game, program, &map);
    emit(game, "begin-intermission", &map, activator, [0.0, 0.0, 0.0]);
    if (spawnflags_of(game, token) & 1) != 0 {
        if game.deathmatch != 0 {
            travel_to(game, program, &map, activator);
            return Ok(());
        }
        match campaign_finale(game, program, 2) {
            Some(Q1SourceFinale::Finale { text, track }) => {
                emit(game, "music", &format!("{track}:3"), None, [0.0, 0.0, 0.0]);
                emit(game, "finale", &text, None, [0.0, 0.0, 0.0]);
            }
            Some(Q1SourceFinale::SellScreen) => {
                emit(game, "sell-screen", "", None, [0.0, 0.0, 0.0]);
            }
            None => travel_to(game, program, &map, activator),
        }
    }
    Ok(())
}

/// Rune-indicator use: full opacity, then targets.
pub fn campaign_indicator_use(
    game: &mut Q1EntityServices,
    token: u64,
    activator: Option<u64>,
) -> Result<(), String> {
    set_num(game, token, "alpha", 1.0);
    emit(game, "alpha", "1", Some(token), [0.0, 0.0, 0.0]);
    game.use_targets(token, activator)
}

/// Electrode touch (`mge2m2`): press as a button once, then remove
/// every electrode target with the same `cnt` after 0.1 s.
pub fn campaign_electrode_touch(
    game: &mut Q1EntityServices,
    token: u64,
    other: u64,
    normal: Option<[f64; 3]>,
) -> Result<(), String> {
    if !game.host.is_player(other) || game.host.health_of(other) <= 0.0 {
        return Ok(());
    }
    let handler = game.named.touch_handler("button_touch")?;
    handler(game, token, other, normal)?;
    if let Some(actor) = game.entity_mut(token) {
        actor.touch = None;
    }
    let cnt = num(game, token, "cnt");
    let targets: Vec<u64> = game
        .entities
        .iter()
        .filter(|e| e.classname == "mge2m2_electrode_target" && e.number("cnt") == cnt)
        .map(|e| e.token)
        .collect();
    for target in targets {
        game.schedule(target, 0.1, "SUB_Remove");
    }
    Ok(())
}

/// `doorUp` for the egg opener (mirrors `q1_live::door_up`, which is
/// module-private): top doors reschedule their close, others move.
fn campaign_door_up(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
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
    let noise2 = text(game, token, "noise2");
    let move_sound = if !noise2.is_empty() {
        noise2
    } else {
        crate::q1_doors::door_sound(
            game.entity(token).map(|e| e.sounds as i32).unwrap_or(0),
            true,
        )
        .to_string()
    };
    emit(game, "sound", &move_sound, Some(token), origin(game, token));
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

/// Egg use (`mge2m2`): retarget each targeted door at `dest2` and open
/// it at speed 500 with the close/move door sounds.
pub fn campaign_egg_use(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    let target_name = game
        .entity(token)
        .map(|e| e.target.clone())
        .unwrap_or_default();
    for target in game.find(&target_name) {
        if game.classname(target) != "func_door" {
            continue;
        }
        if let Some(actor) = game.entity_mut(target) {
            actor.movedir = if actor.fields.contains_key("dest2") {
                actor.vector("dest2")
            } else {
                actor.dest2
            };
            actor.pos1 = actor.origin;
            actor.pos2 = vadd(actor.pos1, actor.movedir);
            actor.state = "bottom".to_string();
            actor.speed = 500.0;
            actor
                .fields
                .insert("noise1".to_string(), "doors/drclos4.wav".to_string());
            actor
                .fields
                .insert("noise2".to_string(), "doors/doormv1.wav".to_string());
        }
        campaign_door_up(game, target)?;
    }
    Ok(())
}

/// Pickup fixer (`mge2m2`): latch `activated`, then point every sigil
/// at the sigil touch only when the fixer was already activated.
pub fn campaign_fix_pickup(
    game: &mut Q1EntityServices,
    program: &str,
    token: u64,
) -> Result<(), String> {
    let enable = game.entity(token).map(|e| e.activated).unwrap_or(false);
    if let Some(actor) = game.entity_mut(token) {
        actor.activated = true;
    }
    let touch = if enable {
        Some(format!("{program}:campaign:sigil_touch"))
    } else {
        None
    };
    let runes: Vec<u64> = game
        .entities
        .iter()
        .filter(|e| e.classname == "item_sigil")
        .map(|e| e.token)
        .collect();
    for rune in runes {
        if let Some(actor) = game.entity_mut(rune) {
            actor.touch = touch.clone();
        }
    }
    Ok(())
}

/// `item_sigil` spawn: bit selection, model, netname, bounds, drop timer.
fn spawn_item_sigil(program: String) -> crate::q1_entity_services::Q1SpawnFn {
    Arc::new(move |game, token| {
        let mission3 = program == "mg3";
        let spawned = if mission3 {
            spawnflags_of(game, token) & 128
        } else {
            0
        };
        let mut flags = spawnflags_of(game, token);
        if flags == 0 {
            flags = 1;
        }
        let bits: &[i32] = if mission3 {
            &[1, 2, 4, 8]
        } else {
            &[1, 2, 4, 8, 16, 32]
        };
        let index = bits
            .iter()
            .position(|bit| (flags & bit) != 0)
            .ok_or_else(|| format!("{program} item_sigil has no source rune model"))?;
        let bit = bits[index];
        if let Some(actor) = game.entity_mut(token) {
            actor.spawnflags = (bit | spawned) as f64;
        }
        set_num(game, token, "style", bit as f64);
        let model = if mission3 {
            format!("progs/end{}.mdl", index + 1)
        } else {
            format!("progs/mg1_rune{}.mdl", index + 1)
        };
        let netname = if mission3 {
            format!("$mg3_qc_rune{}", index + 1)
        } else {
            format!("$qc_mg1_pickup_rune{}", index + 1)
        };
        if let Some(actor) = game.entity_mut(token) {
            actor.model = model.clone();
            actor.fields.insert("netname".to_string(), netname);
            actor.solid = "trigger".to_string();
            actor.movement = "toss".to_string();
            actor.touch = Some(format!("{program}:campaign:sigil_touch"));
            actor.original_model = model;
            if spawned != 0 {
                actor.use_ = Some("mg3:items:regenerate".to_string());
            }
            actor.bounds_min = [-16.0, -16.0, -24.0];
            actor.bounds_max = [16.0, 16.0, 32.0];
        }
        game.schedule(token, 0.2, &format!("{program}:campaign:drop_item"));
        Ok(())
    })
}

fn spawn_rune_indicator(program: String) -> crate::q1_entity_services::Q1SpawnFn {
    Arc::new(move |game, token| {
        let mut flags = spawnflags_of(game, token);
        let active = (flags & 64) != 0;
        flags &= !64;
        if flags == 0 {
            flags = 1;
        }
        let bits: &[i32] = &[1, 2, 4, 8, 16, 32];
        let index = bits
            .iter()
            .position(|bit| (flags & bit) != 0)
            .ok_or("misc_rune_indicator has no rune model")?;
        let bit = bits[index];
        if let Some(actor) = game.entity_mut(token) {
            actor.spawnflags = bit as f64;
            actor.model = format!("progs/mg1_rune{}.mdl", index + 1);
            actor.use_ = Some(format!("{program}:campaign:indicator_use"));
        }
        let collected = (campaign_flags(game) & bit) != 0;
        if collected || active {
            game.schedule(token, 0.2, &format!("{program}:campaign:use_targets"));
        } else {
            set_num(game, token, "alpha", 0.2);
            emit(game, "alpha", "0.2", Some(token), [0.0, 0.0, 0.0]);
        }
        Ok(())
    })
}

fn spawn_bossgate(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    let mut flags = spawnflags_of(game, token);
    let inverse = (flags & 64) != 0;
    flags &= !64;
    if flags == 0 {
        flags = 15;
    }
    flags &= MG1_ALL_SIGILS;
    let complete = (campaign_flags(game) & flags) == flags;
    if complete != inverse {
        return game.remove(token);
    }
    if let Some(actor) = game.entity_mut(token) {
        actor.solid = "bsp".to_string();
        actor.movement = "push".to_string();
        actor.angles = [0.0, 0.0, 0.0];
        actor.use_ = Some("func_wall_use".to_string());
    }
    let has_target = game
        .entity(token)
        .map(|e| !e.target.is_empty() || !e.killtarget.is_empty())
        .unwrap_or(false);
    if has_target {
        game.schedule(token, 0.2, "use_targets");
    }
    Ok(())
}

/// `mg3:start` spawn selection: singleplayer only, suppressed by a
/// `testplayerstart`; the first `info_player_start` or an error.
/// `Q1EntityServices` has no spawn-selector registry, so the
/// composition calls this (and [`hub_start_selection`]) directly.
pub fn mg3_start_selection(game: &Q1EntityServices) -> Result<Option<u64>, String> {
    if game.coop
        || game.deathmatch != 0
        || game
            .entities
            .iter()
            .any(|e| e.classname == "testplayerstart")
    {
        return Ok(None);
    }
    match game
        .entities
        .iter()
        .find(|e| e.classname == "info_player_start")
    {
        Some(point) => Ok(Some(point.token)),
        None => Err("PutClientInServer: no info_player_start on level".to_string()),
    }
}

/// Hub spawn selection (non-MG3): respawn at the `start_N` hub point
/// for the last collected sigil, consuming the last-sigil bits.
pub fn hub_start_selection(game: &mut Q1EntityServices) -> Option<u64> {
    if game.coop || game.deathmatch != 0 {
        return None;
    }
    if game
        .entities
        .iter()
        .any(|e| e.classname == "testplayerstart")
    {
        return None;
    }
    let pickup = mg1_last_sigil(campaign_flags(game));
    if pickup == 0 {
        return None;
    }
    let index = [1, 2, 4, 8, 16, 32]
        .iter()
        .position(|bit| (pickup & bit) != 0)?;
    let netname = format!("start_{}", index + 1);
    let point = game
        .entities
        .iter()
        .find(|e| e.text("netname") == netname)
        .map(|e| e.token)?;
    if game.classname(point) != "info_player_start_hub" {
        return None;
    }
    let flags = campaign_flags(game);
    set_campaign_flags(game, mg1_clear_last_sigil(flags));
    Some(point)
}

/// `spawnButton` for the electrode button (the `q1_live` button branch
/// keys on `func_button`), honoring an authored `movedir` under the
/// MG door-key switch; the caller overwrites the touch afterwards.
fn spawn_electrode_button(prefix: String, door_keys: bool) -> crate::q1_entity_services::Q1SpawnFn {
    Arc::new(move |game, token| {
        let at = origin(game, token);
        let angles = game.entity(token).map(|e| e.angles).unwrap_or([0.0; 3]);
        let authored = if door_keys {
            match game.entity(token) {
                Some(entity) if entity.fields.contains_key("movedir") => {
                    let direction = entity.vector("movedir");
                    if direction == [0.0, 0.0, 0.0] {
                        None
                    } else {
                        Some(direction)
                    }
                }
                _ => None,
            }
        } else {
            None
        };
        let movedir = authored.unwrap_or_else(|| movedir_of(angles));
        let (bmin, bmax) = game
            .entity(token)
            .map(|e| (e.bounds_min, e.bounds_max))
            .unwrap_or(([0.0; 3], [0.0; 3]));
        let size = [
            f(bmax[0] - bmin[0]),
            f(bmax[1] - bmin[1]),
            f(bmax[2] - bmin[2]),
        ];
        let lip = {
            let lip = num(game, token, "lip");
            if lip != 0.0 {
                lip
            } else {
                crate::q1_movers2::BUTTON_LIP
            }
        };
        let pos2 = match authored {
            Some(direction) => vadd(at, direction),
            None => {
                let distance =
                    crate::q1_doors::door_distance(movedir, size, lip, game.edition_rerelease);
                vadd(at, vscale(movedir, f(distance)))
            }
        };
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
            actor.pos1 = at;
            actor.pos2 = pos2;
            actor.use_ = Some("button_use".to_string());
            if actor.max_health > 0.0 {
                actor.damageable = true;
                actor.die = Some("button_killed".to_string());
            } else {
                actor.touch = Some("button_touch".to_string());
            }
            actor.touch = Some(format!("{prefix}electrode_touch"));
        }
        Ok(())
    })
}

/// `registerCampaignAddons` composition (named callbacks + spawns).
pub fn register_campaign_addons(game: &mut Q1EntityServices, program: &str) -> Result<(), String> {
    let prefix = format!("{program}:campaign:");
    register_named(game, &format!("{prefix}gib_monster"), {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(|game, token| {
            let world = game
                .world_token
                .ok_or("Horde exit requires the source world actor")?;
            game.damage(token, world, Some(world), 4000.0, "direct")
        }));
        h
    })?;
    register_named(game, &format!("{prefix}sigil_touch"), {
        let mut h = Q1CallbackHandlers::none();
        h.touch = Some(Arc::new({
            let program = program.to_string();
            move |game, token, other, _n| campaign_sigil_touch(game, &program, token, other)
        }));
        h
    })?;
    register_named(game, &format!("{prefix}drop_item"), {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new({
            let program = program.to_string();
            move |game, token| campaign_drop_item(game, &program, token)
        }));
        h
    })?;
    register_named(game, &format!("{prefix}use_targets"), {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(|game, token| {
            game.use_targets(token, game.entity(token).and_then(|e| e.activator))
        }));
        h
    })?;
    register_named(game, &format!("{prefix}indicator_use"), {
        let mut h = Q1CallbackHandlers::none();
        h.use_ = Some(Arc::new(|game, token, _other, activator| {
            campaign_indicator_use(game, token, activator)
        }));
        h
    })?;
    register_named(game, &format!("{prefix}hub_touch"), {
        let mut h = Q1CallbackHandlers::none();
        h.touch = Some(Arc::new({
            let program = program.to_string();
            move |game, token, other, _n| campaign_hub_touch(game, &program, token, other)
        }));
        h
    })?;
    register_named(game, &format!("{prefix}hub_changelevel"), {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new({
            let program = program.to_string();
            move |game, token| campaign_hub_changelevel(game, &program, token)
        }));
        h
    })?;
    register_named(game, &format!("{prefix}electrode_touch"), {
        let mut h = Q1CallbackHandlers::none();
        h.touch = Some(Arc::new(|game, token, other, normal| {
            campaign_electrode_touch(game, token, other, normal)
        }));
        h
    })?;
    register_named(game, &format!("{prefix}egg_use"), {
        let mut h = Q1CallbackHandlers::none();
        h.use_ = Some(Arc::new(|game, token, _other, _activator| {
            campaign_egg_use(game, token)
        }));
        h
    })?;
    register_named(game, &format!("{prefix}fix_pickup"), {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new({
            let program = program.to_string();
            move |game, token| campaign_fix_pickup(game, &program, token)
        }));
        h.use_ = Some(Arc::new({
            let program = program.to_string();
            move |game, token, _other, _activator| campaign_fix_pickup(game, &program, token)
        }));
        h
    })?;
    set_spawn(game, "item_sigil", spawn_item_sigil(program.to_string()))?;
    set_spawn(
        game,
        "misc_rune_indicator",
        spawn_rune_indicator(program.to_string()),
    )?;
    set_spawn(game, "func_bossgate", Arc::new(spawn_bossgate))?;
    set_spawn(game, "info_player_start_hub", Arc::new(|_, _| Ok(())))?;
    set_spawn(
        game,
        "trigger_changelevel",
        Arc::new({
            let prefix = prefix.clone();
            let program = program.to_string();
            move |game, token| {
                if text(game, token, "map").is_empty() {
                    return Err("changelevel trigger doesn't have map".to_string());
                }
                init_campaign_trigger(game, &program, token);
                if game.is_live(token) {
                    if let Some(actor) = game.entity_mut(token) {
                        actor.touch = Some(format!("{prefix}hub_touch"));
                    }
                }
                Ok(())
            }
        }),
    )?;
    // Start selection has no registry seam in `Q1EntityServices`; the
    // composition calls `mg3_start_selection` / `hub_start_selection`.
    if program != "mg3" {
        set_spawn(
            game,
            "hub_trigger_changelevel",
            Arc::new({
                let prefix = prefix.clone();
                let program = program.to_string();
                move |game, token| {
                    if (campaign_flags(game) & MG1_ALL_SIGILS) != MG1_ALL_SIGILS {
                        return game.remove(token);
                    }
                    if text(game, token, "map").is_empty() {
                        return Err("hub_trigger_changelevel is missing its map".to_string());
                    }
                    init_campaign_trigger(game, &program, token);
                    if let Some(actor) = game.entity_mut(token) {
                        actor.touch = Some(format!("{prefix}hub_touch"));
                    }
                    Ok(())
                }
            }),
        )?;
        set_spawn(game, "mge2m2_electrode_target", Arc::new(|_, _| Ok(())))?;
        set_spawn(
            game,
            "mge2m2_electrode_button",
            spawn_electrode_button(prefix.clone(), program_switches(program).door_keys),
        )?;
        set_spawn(
            game,
            "mge2m2_rune_egg_opener",
            Arc::new({
                let prefix = prefix.clone();
                move |game, token| {
                    if let Some(actor) = game.entity_mut(token) {
                        actor.use_ = Some(format!("{prefix}egg_use"));
                    }
                    Ok(())
                }
            }),
        )?;
        set_spawn(
            game,
            "mge2m2_rune_pickup_fixer",
            Arc::new({
                let prefix = prefix.clone();
                move |game, token| {
                    if let Some(actor) = game.entity_mut(token) {
                        actor.use_ = Some(format!("{prefix}fix_pickup"));
                    }
                    game.schedule(token, 0.8, &format!("{prefix}fix_pickup"));
                    Ok(())
                }
            }),
        )?;
    }
    Ok(())
}

// ---- addons/commands.ts ----

/// `omnicideQ1Addons`.
pub fn omnicide_addons(
    game: &mut Q1EntityServices,
    program: &str,
    actor: u64,
) -> Result<(), String> {
    let targets: Vec<u64> = game
        .entities
        .iter()
        .filter(|e| (e.movement_flags & OMNICIDE_MOVE_FLAGS) != 0)
        .map(|e| e.token)
        .collect();
    for token in targets {
        let (target, killtarget) = game
            .entity(token)
            .map(|e| (e.target.clone(), e.killtarget.clone()))
            .unwrap_or_default();
        if !target.is_empty() || !killtarget.is_empty() {
            game.use_targets(token, Some(actor))?;
        }
        if program == "mg3" {
            let classname = game.classname(token);
            if classname == "monster_oldone_new" {
                emit(game, "music", "3", Some(token), [0.0, 0.0, 0.0]);
                emit(game, "lightstyle", "0", Some(token), [0.0, 0.0, 0.0]);
                emit(game, "credits", "oldnew", Some(token), [0.0, 0.0, 0.0]);
            } else if classname == "monster_boss" {
                emit(game, "boss-end", "", Some(token), [0.0, 0.0, 0.0]);
            }
        }
        if game.is_live(token) {
            game.remove(token)?;
        }
    }
    emit(
        game,
        "monster-count",
        &format!(
            "{}",
            game.entities
                .iter()
                .filter(|e| (e.movement_flags & 32) != 0)
                .count()
        ),
        None,
        [0.0, 0.0, 0.0],
    );
    Ok(())
}

/// `noKeys` ammo/weapon cheat (singleplayer or cheats-gated multiplayer).
pub fn no_keys(game: &mut Q1EntityServices, actor: u64) -> Result<(), String> {
    emit(
        game,
        "inventory-configure",
        "q1:ammo/rockets:100:100",
        Some(actor),
        [0.0, 0.0, 0.0],
    );
    emit(
        game,
        "inventory-configure",
        "q1:ammo/nails:200:200",
        Some(actor),
        [0.0, 0.0, 0.0],
    );
    emit(
        game,
        "inventory-configure",
        "q1:ammo/shells:100:100",
        Some(actor),
        [0.0, 0.0, 0.0],
    );
    emit(
        game,
        "inventory-configure",
        "q1:ammo/cells:200:100",
        Some(actor),
        [0.0, 0.0, 0.0],
    );
    for weapon in [
        "shotgun",
        "supershotgun",
        "nailgun",
        "supernailgun",
        "grenadelauncher",
        "rocketlauncher",
        "lightning",
    ] {
        emit(
            game,
            "inventory-configure",
            &format!("q1:weapon/{weapon}:1:1"),
            Some(actor),
            [0.0, 0.0, 0.0],
        );
    }
    emit(
        game,
        "select-weapon",
        "rocketlauncher",
        Some(actor),
        [0.0, 0.0, 0.0],
    );
    Ok(())
}

/// `handleQ1AddonImpulse`. Returns `Handled` (true) or `Unhandled`.
pub fn handle_addon_impulse(
    game: &mut Q1EntityServices,
    program: &str,
    actor: u64,
    impulse: i32,
) -> Result<bool, String> {
    if program == "ctf" {
        return Ok(false);
    }
    if impulse == 219 {
        omnicide_addons(game, program, actor)?;
        return Ok(true);
    }
    if program != "mg3" {
        if impulse == 99 {
            no_keys(game, actor)?;
            return Ok(true);
        }
        return Ok(false);
    }
    let flags = campaign_flags(game);
    match impulse {
        11 => {
            let mut next = flags;
            for rune in [1, 2, 4, 8] {
                if (flags & rune) == 0 {
                    next = flags | rune;
                    break;
                }
            }
            if next == flags {
                emit(
                    game,
                    "developer-message",
                    "already has all runes!\n",
                    Some(actor),
                    [0.0, 0.0, 0.0],
                );
            } else {
                set_campaign_flags(game, next);
            }
            Ok(true)
        }
        101..=105 => {
            let flag = if impulse == 105 {
                15
            } else {
                2i32.pow((impulse - 101) as u32)
            };
            set_campaign_flags(game, flags | flag);
            Ok(true)
        }
        116 | 117 => {
            let field = if impulse == 116 {
                "secrethunter"
            } else {
                "exithunter"
            };
            let enabled = num(game, actor, field) == 0.0;
            set_num(game, actor, field, if enabled { 1.0 } else { 0.0 });
            if !enabled {
                let marker = if impulse == 116 {
                    "secret_marker"
                } else {
                    "exit_marker"
                };
                for token in game
                    .entities
                    .iter()
                    .filter(|e| e.classname == marker)
                    .map(|e| e.token)
                    .collect::<Vec<_>>()
                {
                    game.remove(token)?;
                }
            }
            Ok(true)
        }
        119 | 121 => {
            let field = if impulse == 119 {
                "monsterhunter"
            } else {
                "buddha"
            };
            set_num(
                game,
                actor,
                field,
                if num(game, actor, field) == 0.0 {
                    1.0
                } else {
                    0.0
                },
            );
            Ok(true)
        }
        220 => {
            let effects = num(game, actor, "effects") as i32 | 8;
            set_num(game, actor, "effects", effects as f64);
            emit(
                game,
                "actor-effects",
                &format!("{actor}:{effects}"),
                Some(actor),
                [0.0, 0.0, 0.0],
            );
            Ok(true)
        }
        222 => {
            let map = game.map_name.clone();
            emit(game, "travel", &map, Some(actor), [0.0, 0.0, 0.0]);
            Ok(true)
        }
        223 => {
            if (flags & BLOODY_ACTIVE) != 0 {
                set_campaign_flags(game, flags & !BLOODY_ACTIVE);
            } else {
                set_campaign_flags(game, flags | BLOODY_ACTIVE | BLOODY_DISCOVERED);
                if game.skill != 3 {
                    game.skill = 3;
                    emit(game, "set-cvar", "skill:3", Some(actor), [0.0, 0.0, 0.0]);
                }
            }
            Ok(true)
        }
        224 => {
            set_campaign_flags(game, flags ^ BLOODY_NEWGAME);
            Ok(true)
        }
        _ => Ok(false),
    }
}

/// `frameQ1AddonPlayer`: hunter markers + monster debug bounds.
pub fn frame_addon_player(
    game: &mut Q1EntityServices,
    program: &str,
    actor: u64,
    view_offset: [f64; 3],
) -> Result<(), String> {
    if program != "mg3" {
        return Ok(());
    }
    if num(game, actor, "monsterhunter") != 0.0 {
        for e in game
            .entities
            .iter()
            .filter(|e| (e.movement_flags & 32) != 0)
            .map(|e| e.token)
            .collect::<Vec<_>>()
        {
            let health = game.host.health_of(e);
            if health <= 0.0 {
                continue;
            }
            let at = origin(game, e);
            emit(game, "debug-bounds", "251", Some(e), at);
        }
    }
    let _ = view_offset;
    Ok(())
}

// ---- addons/items/pickups.ts: remaining MG3 spawns ----

/// Shard touch: absorption floor 0.3, cap 200 points, +5 points.
pub fn shard_touch(game: &mut Q1EntityServices, token: u64, other: u64) -> Result<(), String> {
    if !game.host.is_player(other) || game.host.health_of(other) <= 0.0 {
        return Ok(());
    }
    let points = num(game, other, "armor_points");
    if points >= 200.0 {
        return Ok(());
    }
    let absorption = num(game, other, "armor_absorption").max(0.3);
    set_num(game, other, "armor_points", (points + 5.0).min(200.0));
    set_num(game, other, "armor_absorption", absorption);
    emit(
        game,
        "finish-pickup",
        "$mg3_qc_armor_shard_touch:items/armor1.wav",
        Some(other),
        origin(game, token),
    );
    if let Some(actor) = game.entity_mut(token) {
        actor.activator = Some(other);
    }
    game.use_targets(token, Some(other))?;
    if game.is_live(token) {
        game.remove(token)?;
    }
    Ok(())
}

/// Mjolnir touch: weapon + silent vertical teleport by `height` + targets + remove.
pub fn mjolnir_touch(game: &mut Q1EntityServices, token: u64, other: u64) -> Result<(), String> {
    if !game.host.is_player(other) || game.host.health_of(other) <= 0.0 {
        return Ok(());
    }
    let tok_origin = origin(game, token);
    emit(
        game,
        "inventory-give",
        "mg3:mjolnir:1",
        Some(other),
        tok_origin,
    );
    emit(
        game,
        "inventory-give",
        "q1:ammo/cells:30",
        Some(other),
        tok_origin,
    );
    emit(
        game,
        "message",
        &format!("$qc_got_item:{}", text(game, token, "netname")),
        Some(other),
        tok_origin,
    );
    emit(game, "sound", "weapons/pkup.wav", Some(other), tok_origin);
    let height = num(game, token, "height");
    if height != 0.0 {
        let mut dest = origin(game, other);
        dest[2] = f(dest[2] + height + if height < 0.0 { 1.0 } else { 0.0 });
        game.set_origin(other, dest);
    }
    emit(
        game,
        "silent-teleport",
        "",
        Some(other),
        origin(game, other),
    );
    if let Some(actor) = game.entity_mut(token) {
        actor.activator = Some(other);
    }
    game.use_targets(token, Some(other))?;
    if game.is_live(token) {
        game.remove(token)?;
    }
    Ok(())
}

/// Head touch (Bloody Nightmare selection).
pub fn head_touch(game: &mut Q1EntityServices, token: u64, other: u64) -> Result<(), String> {
    if !game.host.is_player(other) {
        return Ok(());
    }
    let flags = campaign_flags(game);
    set_campaign_flags(game, flags | BLOODY_ACTIVE | BLOODY_DISCOVERED);
    game.skill = 3;
    emit(
        game,
        "set-cvar",
        "skill:3",
        Some(other),
        origin(game, token),
    );
    emit(
        game,
        "broadcast",
        "$mg3_selected_bloody_nightmare",
        Some(token),
        origin(game, token),
    );
    emit(
        game,
        "achievement",
        "ACH_FIND_MG3_SECRET",
        None,
        [0.0, 0.0, 0.0],
    );
    emit(
        game,
        "finish-pickup",
        ":player/tornoff2.wav",
        Some(other),
        origin(game, token),
    );
    if let Some(actor) = game.entity_mut(token) {
        actor.activator = Some(other);
    }
    game.use_targets(token, Some(other))?;
    if game.is_live(token) {
        game.remove(token)?;
    }
    Ok(())
}

/// Bloody start/touch for the secret shotguns.
pub fn bloody_touch(game: &mut Q1EntityServices, token: u64, other: u64) -> Result<(), String> {
    if !game.host.is_player(other) {
        return Ok(());
    }
    let flag = if game.classname(token) == "weapon_bloody_sg" {
        MG3_BLOODY_SHOTGUN
    } else {
        MG3_BLOODY_SUPER_SHOTGUN
    };
    let parm = num(game, other, "parm15") as i32 | flag;
    set_num(game, other, "parm15", parm as f64);
    emit(
        game,
        "inventory-give",
        "q1:ammo/shells:30",
        Some(other),
        origin(game, token),
    );
    let weapon = if flag == MG3_BLOODY_SHOTGUN {
        "shotgun"
    } else {
        "supershotgun"
    };
    emit(
        game,
        "inventory-configure",
        &format!("q1:weapon/{weapon}:1:1"),
        Some(other),
        origin(game, token),
    );
    emit(
        game,
        "select-weapon",
        weapon,
        Some(other),
        origin(game, token),
    );
    emit(
        game,
        "finish-pickup",
        "$mg3_map2_secret_weapon:weapons/pkup.wav",
        Some(other),
        origin(game, token),
    );
    let has_target = game
        .entity(token)
        .map(|e| !e.target.is_empty())
        .unwrap_or(false);
    if has_target {
        if let Some(actor) = game.entity_mut(token) {
            actor.activator = Some(other);
        }
        game.use_targets(token, Some(other))?;
    }
    if game.is_live(token) {
        game.remove(token)?;
    }
    Ok(())
}

/// `registerMg3Pickups` remainder beyond `q1_mg3_live`.
pub fn register_mg3_remaining_pickups(game: &mut Q1EntityServices) -> Result<(), String> {
    register_named(game, &format!("{MG3_ITEM_PREFIX}shard_touch"), {
        let mut h = Q1CallbackHandlers::none();
        h.touch = Some(Arc::new(|game, token, other, _n| {
            shard_touch(game, token, other)
        }));
        h
    })?;
    set_spawn(
        game,
        "item_armor_shard",
        Arc::new(|game, token| {
            if let Some(actor) = game.entity_mut(token) {
                actor.model = "progs/armorshard.mdl".to_string();
                actor.touch = Some(format!("{MG3_ITEM_PREFIX}shard_touch"));
                actor.bounds_min = [-16.0, -16.0, 0.0];
                actor.bounds_max = [16.0, 16.0, 56.0];
            }
            start_mg3_item(game, token, "mg3");
            Ok(())
        }),
    )?;
    register_named(game, &format!("{MG3_ITEM_PREFIX}mjolnir_touch"), {
        let mut h = Q1CallbackHandlers::none();
        h.touch = Some(Arc::new(|game, token, other, _n| {
            mjolnir_touch(game, token, other)
        }));
        h
    })?;
    register_named(game, &format!("{MG3_ITEM_PREFIX}head_touch"), {
        let mut h = Q1CallbackHandlers::none();
        h.touch = Some(Arc::new(|game, token, other, _n| {
            head_touch(game, token, other)
        }));
        h
    })?;
    register_named(game, &format!("{MG3_ITEM_PREFIX}hug_tette"), {
        let mut h = Q1CallbackHandlers::none();
        h.touch = Some(Arc::new(move |game, token, other, _n| {
            if !game.host.is_player(other) {
                return Ok(());
            }
            let flags = campaign_flags(game);
            set_campaign_flags(game, flags | TETTE);
            emit(
                game,
                "finish-pickup",
                "$qc_got_item:misc/secret.wav",
                Some(other),
                origin(game, token),
            );
            if let Some(actor) = game.entity_mut(token) {
                actor.activator = Some(other);
            }
            game.use_targets(token, Some(other))?;
            if game.is_live(token) {
                game.remove(token)?;
            }
            Ok(())
        }));
        h
    })?;
    set_spawn(
        game,
        "item_head_hellknight",
        Arc::new(|game, token| {
            let flags = campaign_flags(game);
            if (flags & BLOODY_ACTIVE) != 0
                && ((flags & BLOODY_NEWGAME) == 0 || (flags & TETTE) != 0)
            {
                let (pos, angles) = game
                    .entity(token)
                    .map(|e| (e.origin, e.angles))
                    .unwrap_or(([0.0; 3], [0.0; 3]));
                let (forward, right, _) = crate::q1_hipnotic_live::basis(angles);
                let shifted = [
                    f(pos[0] + right[0] * 16.0 - forward[0] * 16.0),
                    f(pos[1] + right[1] * 16.0 - forward[1] * 16.0),
                    f(pos[2] + right[2] * 16.0 - forward[2] * 16.0),
                ];
                if let Some(actor) = game.entity_mut(token) {
                    actor.classname = "item_health".to_string();
                    actor.spawnflags = 2.0;
                    actor.origin = shifted;
                    actor.model = "maps/b_bh100.bsp".to_string();
                    actor.bounds_min = [0.0, 0.0, 0.0];
                    actor.bounds_max = [32.0, 32.0, 56.0];
                    actor.touch = Some("health_touch".to_string());
                }
                start_mg3_item(game, token, "mg3");
                return Ok(());
            }
            let bunny = (flags & BLOODY_ACTIVE) != 0;
            if let Some(actor) = game.entity_mut(token) {
                actor.model = if bunny {
                    "progs/g_bunny.mdl".to_string()
                } else {
                    "progs/item_h_hellkn.mdl".to_string()
                };
                actor.fields.insert(
                    "netname".to_string(),
                    if bunny {
                        "$mg3_qc_newgameplus_item".to_string()
                    } else {
                        String::new()
                    },
                );
                actor.touch = Some(format!(
                    "{MG3_ITEM_PREFIX}{}",
                    if bunny { "hug_tette" } else { "head_touch" }
                ));
                actor.bounds_min = [-16.0, -16.0, -16.0];
                actor.bounds_max = [16.0, 16.0, 40.0];
            }
            start_mg3_item(game, token, "mg3");
            Ok(())
        }),
    )?;
    register_named(game, &format!("{MG3_ITEM_PREFIX}bloody_start"), {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(|game, token| {
            if (campaign_flags(game) & BLOODY_NEWGAME) == 0 {
                return game.remove(token);
            }
            start_mg3_item(game, token, "mg3");
            Ok(())
        }));
        h
    })?;
    register_named(game, &format!("{MG3_ITEM_PREFIX}bloody_touch"), {
        let mut h = Q1CallbackHandlers::none();
        h.touch = Some(Arc::new(|game, token, other, _n| {
            bloody_touch(game, token, other)
        }));
        h
    })?;
    for (name, model) in [
        ("weapon_bloody_sg", "g_bloodshot"),
        ("weapon_bloody_ssg", "g_bloodshot2"),
    ] {
        let model = model.to_string();
        set_spawn(
            game,
            name,
            Arc::new(move |game, token| {
                if let Some(actor) = game.entity_mut(token) {
                    actor.model = format!("progs/{model}.mdl");
                    actor.touch = Some(format!("{MG3_ITEM_PREFIX}bloody_touch"));
                    actor.bounds_min = [-16.0, -16.0, 0.0];
                    actor.bounds_max = [16.0, 16.0, 56.0];
                }
                game.schedule(token, 0.5, &format!("{MG3_ITEM_PREFIX}bloody_start"));
                Ok(())
            }),
        )?;
    }
    Ok(())
}

// ---- boss teleport + sphere chunk + oldnew children ----

/// `bossTeleport` (`final.ts`): move the boss (variant) then return each
/// player to the next free teleport point with +300 z velocity.
pub fn boss_teleport(game: &mut Q1EntityServices, variant: bool) -> Result<(), String> {
    if variant {
        let boss = game
            .entities
            .iter()
            .find(|e| e.classname == "monster_boss")
            .map(|e| e.token);
        let point = game
            .entities
            .iter()
            .find(|e| e.classname == "info_boss_teleport_boss")
            .map(|e| e.token);
        if let (Some(boss), Some(point)) = (boss, point) {
            let at = origin(game, point);
            if let Some(actor) = game.entity_mut(boss) {
                actor.origin = at;
            }
            emit(game, "effect", "lava-splash", Some(boss), at);
            boss_later(game, boss, "boss_final_rise1", 0.1);
        }
    }
    let classname = if variant {
        "info_boss_teleport_second"
    } else {
        "info_boss_teleport_first"
    };
    let mut points: Vec<u64> = game
        .entities
        .iter()
        .filter(|e| e.classname == classname)
        .map(|e| e.token)
        .collect();
    for &point in &points {
        set_num(game, point, "wait", 0.0);
    }
    let players: Vec<u64> = game
        .entities
        .iter()
        .filter(|e| game.host.is_player(e.token))
        .map(|e| e.token)
        .collect();
    for player in players {
        let Some(point) = points
            .iter()
            .find(|&&p| num(game, p, "wait") == 0.0)
            .copied()
        else {
            emit(
                game,
                "developer-message",
                "ERROR: Could not find valid teleport destination!\n",
                Some(player),
                [0.0, 0.0, 0.0],
            );
            break;
        };
        set_num(game, point, "wait", 1.0);
        let at = origin(game, point);
        let angles = game.entity(point).map(|e| e.mangle).unwrap_or([0.0; 3]);
        if let Some(actor) = game.entity_mut(player) {
            actor.movement_flags &= !512;
            actor.origin = at;
            actor.angles = angles;
            actor.velocity = [0.0, 0.0, 300.0];
            actor.ground = None;
        }
        emit(game, "camera", "", Some(player), at);
    }
    points.clear();
    Ok(())
}

/// `spherePoint` re-export for the boss rock chunk.
pub fn sphere_chunk_direction(index: usize) -> Result<[f64; 3], String> {
    let p = sphere_point(index)?;
    Ok([p.x as f64, p.y as f64, p.z as f64])
}

/// Register teleport spawns (`registerFinalBoss` teleport part).
pub fn register_boss_teleport(game: &mut Q1EntityServices) -> Result<(), String> {
    for classname in [
        "info_boss_teleport_first",
        "info_boss_teleport_second",
        "info_boss_teleport_boss",
    ] {
        let z = if classname == "info_boss_teleport_boss" {
            0.0
        } else {
            27.0
        };
        set_spawn(
            game,
            classname,
            Arc::new(move |game, token| {
                let at = origin(game, token);
                if let Some(actor) = game.entity_mut(token) {
                    actor.mangle = actor.angles;
                    actor.angles = [0.0, 0.0, 0.0];
                    actor.model = String::new();
                    actor.origin = [at[0], at[1], at[2] + z];
                }
                Ok(())
            }),
        )?;
    }
    register_named(game, "mg3:final:trigger_boss_teleport_use", {
        let mut h = Q1CallbackHandlers::none();
        h.use_ = Some(Arc::new(|game, token, _o, _a| {
            boss_teleport(game, (spawnflags_of(game, token) & 1) != 0)
        }));
        h
    })?;
    set_spawn(
        game,
        "trigger_boss_teleport",
        Arc::new(|game, token| {
            if let Some(actor) = game.entity_mut(token) {
                actor.use_ = Some("mg3:final:trigger_boss_teleport_use".to_string());
            }
            Ok(())
        }),
    )?;
    Ok(())
}

/// Armed eye (`armedEye` in `oldnew-children.ts`): shared body for
/// blaster/vortex eyes.
fn armed_eye(game: &mut Q1EntityServices, owner: u64, offset: f64) -> u64 {
    let child = game.create("oldnew_child", None, None);
    let base = origin(game, owner);
    let at = [base[0], base[1] + offset * 300.0, base[2] + 80.0];
    if let Some(actor) = game.entity_mut(child) {
        actor.owner = Some(owner);
        actor.origin = at;
        actor.model = "progs/teleporter_eye.mdl".to_string();
        actor.solid = "slidebox".to_string();
        actor.movement = "step".to_string();
        actor.movement_flags = 33;
        actor.die = Some("mg3:bosses:eye_die".to_string());
        actor.pain = Some("mg3:bosses:armed_eye_pain".to_string());
        actor.max_health = 120.0;
        actor.damageable = true;
        actor.aimed_damage = true;
        actor.effects = 64;
        actor.bounds_min = [-32.0, -32.0, -24.0];
        actor.bounds_max = [32.0, 32.0, 64.0];
    }
    emit(game, "health", "120", Some(child), at);
    emit(game, "effect", "teleport", None, at);
    // TS `game.totalMonsters++` + `monster-total` emit has no token home
    // in this crate; the total is derived from live actors by callers.
    emit(game, "monster-total", "", Some(child), at);
    child
}

/// `spawnBlaster`: paired armed eyes.
pub fn spawn_blaster(game: &mut Q1EntityServices, owner: u64) {
    for offset in [1.0, -1.0] {
        let child = armed_eye(game, owner, offset);
        set_num(game, child, "aflag", offset);
        set_num(game, child, "count", 0.0);
        set_num(game, child, "damage", -offset);
        set_text(game, child, "oldnew.armedThink", "blast");
        boss_later(game, child, "blast", 2.0);
    }
}

/// `spawnVortex`: single armed eye.
pub fn spawn_vortex(game: &mut Q1EntityServices, owner: u64) -> u64 {
    let side = if num(game, owner, "ammo_cells") != 0.0 {
        1.0
    } else {
        -1.0
    };
    let child = armed_eye(game, owner, side);
    set_num(game, child, "aflag", side);
    set_num(
        game,
        owner,
        "ammo_cells",
        1.0 - num(game, owner, "ammo_cells"),
    );
    set_num(game, child, "count", 0.0);
    set_text(game, child, "oldnew.armedThink", "vortex_think_alt");
    boss_later(game, child, "vortex_think_alt", 2.0);
    child
}

// ---- species-variants overrides ----

/// Statue freeze frame for a species, or `None` when not a statue class.
pub fn statue_override(species: &str) -> Option<i32> {
    statue_frozen(species)
}

/// Statue gib gate (spawnflag bit 2 + gib-health + head).
pub fn statue_gibs(spawnflags: i32, health: f64, gib_health: f64, has_head: bool) -> bool {
    (spawnflags & 2) != 0 && health < gib_health && has_head
}

/// Rogue zombie spawn mode.
pub fn zombie_override(spawnflags: i32) -> ZombieMode {
    zombie_mode(spawnflags)
}

/// Ogre boss missile velocity override (multi-grenade).
pub fn ogre_missile_velocity(direction: [f64; 3]) -> [f64; 3] {
    ogre_boss_velocity(direction)
}

/// Ogre boss promotion gate.
pub fn ogre_promote(spawnflags: i32, skill: i32, random: f64) -> bool {
    ogre_boss_promote(spawnflags, skill, random)
}

/// Tarbaby spawn tier application: sets skin/health + `rogue_mitosis`.
pub fn tarbaby_spawn(game: &mut Q1EntityServices, token: u64) -> usize {
    let flags = spawnflags_of(game, token);
    let tier = tarbaby_tier(flags, game.skill, game.host.random());
    let (skin, health) = [(0i32, 80.0), (1, 60.0), (2, 100.0)][tier];
    let splits = match (flags & 10, flags & 2) {
        (0, 2) => false,
        (0, 0) => tier > 0,
        _ => tier > 0,
    };
    if let Some(actor) = game.entity_mut(token) {
        actor.skin = skin;
        actor.max_health = health;
    }
    emit(
        game,
        "health",
        &format!("{}", f(health)),
        Some(token),
        origin(game, token),
    );
    set_num(game, token, "rogue_mitosis", if splits { 1.0 } else { 0.0 });
    tier
}

/// Tarbaby mitosis: 35% child spawn on pain. Returns the child token.
pub fn tarbaby_mitosis_spawn(game: &mut Q1EntityServices, token: u64) -> Option<u64> {
    if num(game, token, "rogue_mitosis") == 0.0 || !tarbaby_mitosis(game.host.random()) {
        return None;
    }
    let classname = game.classname(token);
    let child = game.create(&classname, None, None);
    let parent_skin = game.entity(token).map(|e| e.skin).unwrap_or(0);
    let parent_max_health = game.entity(token).map(|e| e.max_health).unwrap_or(80.0);
    let parent_origin = origin(game, token);
    if let Some(actor) = game.entity_mut(child) {
        actor.owner = Some(token);
        actor.model = "progs/tarbaby.mdl".to_string();
        actor.solid = "slidebox".to_string();
        actor.movement = "step".to_string();
        actor.skin = parent_skin;
        actor.max_health = parent_max_health;
        actor.origin = parent_origin;
    }
    set_num(game, token, "rogue_mitosis", 0.0);
    emit(
        game,
        "sound",
        "blob/mytosis.wav",
        Some(child),
        origin(game, child),
    );
    Some(child)
}

// ---- gremlin-ai ----

/// `gremlinFindVictim`: nearest living actor within 1000 with the
/// last-victim / player / same-class weights.
pub fn gremlin_find_victim(game: &mut Q1EntityServices, token: u64) -> Option<u64> {
    let at = origin(game, token);
    let mut best: Option<u64> = None;
    let mut best_range = 1000.0;
    // TS `entity.references` has no token home here; the victim token
    // lives in the `lastvictim` field (see `q1_boss_live` capture layer).
    let last_victim = game
        .entity(token)
        .and_then(|e| {
            e.fields
                .get("lastvictim")
                .and_then(|v| v.parse::<u64>().ok())
        })
        .unwrap_or(0);
    let own_class = game.classname(token);
    for candidate in game.entities.iter().map(|e| e.token).collect::<Vec<_>>() {
        if candidate == token {
            continue;
        }
        if game.host.health_of(candidate) <= 0.0 {
            continue;
        }
        let flags = game
            .entity(candidate)
            .map(|e| e.movement_flags)
            .unwrap_or(0)
            | if game.host.is_player(candidate) { 8 } else { 0 };
        if (flags & 128) != 0 || (flags & (32 | 8)) == 0 {
            continue;
        }
        let to = origin(game, candidate);
        let mut range =
            ((to[0] - at[0]).powi(2) + (to[1] - at[1]).powi(2) + (to[2] - at[2]).powi(2)).sqrt();
        range = gremlin_victim_range(
            range,
            candidate == last_victim,
            (flags & 8) != 0,
            game.classname(candidate) == own_class,
        );
        if !gremlin_victim_gate(flags, true, game.host.health_of(candidate) as i32, false) {
            continue;
        }
        if range < best_range {
            best_range = range;
            best = Some(candidate);
        }
    }
    let now = game.time;
    if let Some(actor) = game.entity_mut(token) {
        actor.monster_search_until = now + 1.0;
        if let Some(best) = best {
            actor
                .fields
                .insert("lastvictim".to_string(), format!("{best}"));
        }
    }
    best
}

/// `gremlinFindTarget`: corpse gorge scan, then stolen-weapon victim,
/// then the base find-target fallback (emitted as an event).
pub fn gremlin_find_target(game: &mut Q1EntityServices, token: u64) -> Option<u64> {
    if num(game, token, "stoleweapon") == 0.0 && game.time > num(game, token, "wait") {
        set_num(game, token, "wait", game.time + 1.0);
        let at = origin(game, token);
        let mut gorge: Option<u64> = None;
        let mut best = 2000.0;
        for candidate in game.entities.iter().map(|e| e.token).collect::<Vec<_>>() {
            if game.host.health_of(candidate) >= 1.0 {
                continue;
            }
            let to = origin(game, candidate);
            let range =
                ((to[0] - at[0]).powi(2) + (to[1] - at[1]).powi(2) + (to[2] - at[2]).powi(2))
                    .sqrt();
            if (to[2] - at[2]).abs() < 80.0
                && range < best
                && num(game, candidate, "gorging") == 0.0
            {
                best = range;
                gorge = Some(candidate);
            }
        }
        if let Some(gorge) = gorge {
            if best < 700.0 * game.host.random() {
                let now = game.time;
                if let Some(actor) = game.entity_mut(token) {
                    actor.monster_old_enemy = actor.monster_enemy;
                    actor.monster_enemy = Some(gorge);
                    actor.monster_search_until = now + 4.0;
                }
                set_num(game, token, "gorging", 1.0);
                return Some(gorge);
            }
        }
    } else if num(game, token, "stoleweapon") != 0.0 {
        if let Some(victim) = gremlin_find_victim(game, token) {
            let now = game.time;
            if let Some(actor) = game.entity_mut(token) {
                actor.monster_enemy = Some(victim);
                actor.monster_attack_finished = now;
                actor.monster_search_until = now + 2.0;
            }
            return Some(victim);
        }
    }
    emit(game, "find-target", "", Some(token), origin(game, token));
    None
}

/// Gremlin gorge decision (`gremlin_gorge_action` re-export).
pub fn gremlin_gorge(range: f64) -> &'static str {
    gremlin_gorge_action(range)
}

/// Gremlin gorge entry gate (cursor Z-gap / gorging / distance).
pub fn gremlin_gorge_entry(z_gap: f64, gorging: bool, distance: f64, rand: f64) -> bool {
    gremlin_gorge_gate(z_gap, gorging, distance, rand)
}

/// Gremlin melee damage (`gremlin_melee_damage` re-export, 25 * rand).
pub fn gremlin_melee(rand: f64) -> f64 {
    gremlin_melee_damage(rand)
}

/// Gremlin shotgun pellets (`gremlin_shotgun_pellets` re-export).
pub fn gremlin_pellets(double: bool) -> i32 {
    gremlin_shotgun_pellets(double)
}

/// Gremlin weapon gates (re-exports).
pub fn gremlin_weapon_limits(weapon: &str) -> i32 {
    gremlin_steal_cap(weapon)
}

// ---- chthon gate ----

/// `killableChthon`: boss species with `BOSS_KILLABLE`.
pub fn killable_chthon(spawnflags: i32, species: &str) -> bool {
    species == "boss" && (spawnflags & BOSS_KILLABLE) != 0
}

/// `awakeKillableChthon`: 4000 HP, damageable, rise frame.
pub fn awake_killable_chthon(
    game: &mut Q1EntityServices,
    token: u64,
    activator: Option<u64>,
) -> Result<(), String> {
    if let Some(actor) = game.entity_mut(token) {
        actor.model = "progs/boss.mdl".to_string();
        actor.solid = "slidebox".to_string();
        actor.max_health = CHTHON_HEALTH;
        actor.damageable = true;
        actor.aimed_damage = true;
        actor.monster_enemy = activator;
        actor.use_ = Some("mg1:ordinary:monster_use".to_string());
    }
    emit(game, "health", "4000", Some(token), origin(game, token));
    emit(game, "effect", "lava-splash", None, origin(game, token));
    emit(
        game,
        "frame",
        "boss_rise1",
        Some(token),
        origin(game, token),
    );
    Ok(())
}

/// `chthonPain` shock selection (first hit / one-third / two-thirds).
pub fn chthon_pain(game: &mut Q1EntityServices, token: u64, damage: f64) -> Result<(), String> {
    let health = game.host.health_of(token);
    let max = game
        .entity(token)
        .map(|e| e.max_health)
        .unwrap_or(CHTHON_HEALTH);
    if let Some(frame) = chthon_shock(health, max, health + damage) {
        emit(game, "frame", frame, Some(token), origin(game, token));
        emit(game, "use-targets", frame, Some(token), origin(game, token));
    }
    Ok(())
}

/// Lightning gate (`registerChthon` beforeHealth): non-killable or
/// non-lightning attackers are denied health damage.
pub fn chthon_damage_gate(killable: bool, attacker_is_lightning: bool) -> bool {
    if !killable {
        return true;
    }
    attacker_is_lightning
}

/// `registerChthon`: freeze/unfreeze actions.
pub fn register_chthon(game: &mut Q1EntityServices) -> Result<(), String> {
    register_named(game, "mg1:ordinary:boss_freeze", {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(|game, token| {
            let stored_think = game
                .entity(token)
                .and_then(|e| e.think.clone())
                .unwrap_or_default();
            set_text(game, token, "storedthink", &stored_think);
            set_num(
                game,
                token,
                "storednextthink",
                num(game, token, "nextthink"),
            );
            set_text(game, token, "is_frozen", "1");
            game.cancel(token);
            if let Some(actor) = game.entity_mut(token) {
                actor.think = Some("SUB_Null".to_string());
                actor.use_ = Some("mg1:ordinary:boss_unfreeze".to_string());
            }
            Ok(())
        }));
        h
    })?;
    register_named(game, "mg1:ordinary:boss_unfreeze", {
        let mut h = Q1CallbackHandlers::none();
        h.use_ = Some(Arc::new(|game, token, _o, _a| {
            let stored_think = text(game, token, "storedthink");
            let stored_next = num(game, token, "storednextthink");
            set_text(game, token, "is_frozen", "0");
            set_num(game, token, "storednextthink", -1.0);
            if let Some(actor) = game.entity_mut(token) {
                actor.think = if stored_think.is_empty() {
                    None
                } else {
                    Some(stored_think.clone())
                };
            }
            if !stored_think.is_empty() && stored_next >= 0.0 {
                game.schedule_at(token, stored_next, &stored_think);
            }
            Ok(())
        }));
        h
    })?;
    Ok(())
}

// ---- lava-man damage hook ----

/// `lavaman_touch` damage: shamblers take 20, others 40, plus a 40
/// radius shockwave. Returns the direct amount.
pub fn lavaman_touch_damage(shambler: bool) -> f64 {
    if shambler {
        LAVAMAN_SHAMBLER_DAMAGE
    } else {
        LAVAMAN_ROCK_DAMAGE
    }
}

/// Lava-man touch handler (`lavamanDefinition.callbacks`).
pub fn lavaman_touch(game: &mut Q1EntityServices, rock: u64, other: u64) -> Result<(), String> {
    if game.entity(other).map(|e| e.owner) == game.entity(rock).map(|e| e.owner) {
        return Ok(());
    }
    let shambler = game.classname(other) == "monster_shambler";
    let amount = lavaman_touch_damage(shambler);
    let owner = game.entity(rock).and_then(|e| e.owner).unwrap_or(rock);
    game.damage(other, rock, Some(owner), amount, "direct")?;
    game.radius_damage(rock, Some(owner), 40.0, Some(other), "direct")?;
    game.remove(rock)
}

// ---- missionpacks commands / backpacks / presentation ----

/// `missionPackCommand` dispatch (impulses 9/11/255/200/201/205/202/203/206).
pub fn missionpack_command(
    game: &mut Q1EntityServices,
    pack: &str,
    actor: u64,
    impulse: i32,
) -> Result<bool, String> {
    let multiplayer = game.deathmatch != 0 || game.coop;
    match impulse {
        9 => {
            emit(
                game,
                "inventory-configure",
                "q1:ammo/shells:100:100",
                Some(actor),
                [0.0, 0.0, 0.0],
            );
            emit(
                game,
                "inventory-configure",
                "q1:ammo/nails:200:200",
                Some(actor),
                [0.0, 0.0, 0.0],
            );
            emit(
                game,
                "inventory-configure",
                "q1:ammo/rockets:100:100",
                Some(actor),
                [0.0, 0.0, 0.0],
            );
            emit(
                game,
                "inventory-configure",
                "q1:ammo/cells:200:100",
                Some(actor),
                [0.0, 0.0, 0.0],
            );
            emit(
                game,
                "inventory-configure",
                "q1:key/silver:1:1",
                Some(actor),
                [0.0, 0.0, 0.0],
            );
            emit(
                game,
                "inventory-configure",
                "q1:key/gold:1:1",
                Some(actor),
                [0.0, 0.0, 0.0],
            );
            if pack == "rogue" {
                emit(
                    game,
                    "inventory-configure",
                    "rogue:ammo/lava-nails:200:200",
                    Some(actor),
                    [0.0, 0.0, 0.0],
                );
                emit(
                    game,
                    "inventory-configure",
                    "rogue:ammo/multi-rockets:100:100",
                    Some(actor),
                    [0.0, 0.0, 0.0],
                );
                emit(
                    game,
                    "inventory-configure",
                    "rogue:ammo/plasma:100:100",
                    Some(actor),
                    [0.0, 0.0, 0.0],
                );
            }
            emit(
                game,
                "select-weapon",
                "rocketlauncher",
                Some(actor),
                [0.0, 0.0, 0.0],
            );
            Ok(true)
        }
        11 => {
            let flags = campaign_flags(game);
            set_campaign_flags(game, (f(flags as f64 * 2.0 + 1.0)) as i32);
            Ok(true)
        }
        200 | 201 | 255 => {
            if multiplayer {
                return Ok(true);
            }
            let powerup = cheat_powerup(impulse).unwrap_or("quad");
            emit(
                game,
                "give-powerup",
                &format!("{powerup}:{CHEAT_DURATION}"),
                Some(actor),
                [0.0, 0.0, 0.0],
            );
            let key = cheat_key(impulse).unwrap_or("$qc_quad_cheat");
            emit(game, "message", key, Some(actor), [0.0, 0.0, 0.0]);
            Ok(true)
        }
        205 if pack == "hipnotic" => {
            if multiplayer {
                return Ok(true);
            }
            emit(game, "message", "$qc_genocide_cheat", None, [0.0, 0.0, 0.0]);
            let world = game.world_token.unwrap_or(actor);
            for token in game.entities.iter().map(|e| e.token).collect::<Vec<_>>() {
                if token == world {
                    continue;
                }
                let health = game.host.health_of(token);
                if health > 0.0 {
                    let amount = genocide_damage(health as i32) as f64;
                    game.damage(token, world, Some(world), amount, "direct")?;
                }
            }
            Ok(true)
        }
        202 | 203 if pack == "hipnotic" => {
            let mut ordinal = 0;
            for e in game.entities.iter().map(|e| e.token).collect::<Vec<_>>() {
                if Some(e) == game.world_token {
                    continue;
                }
                if impulse == 203 && game.host.health_of(e) <= 0.0 {
                    continue;
                }
                ordinal += 1;
                let classname = game.classname(e);
                let at = origin(game, e);
                let line = if impulse == 202 {
                    format!("{ordinal} {classname}\n")
                } else {
                    format!(
                        "{ordinal} {classname} '{},{},{}'\n--------------------\n",
                        f(at[0]),
                        f(at[1]),
                        f(at[2])
                    )
                };
                emit(game, "developer-message", &line, Some(actor), at);
            }
            Ok(true)
        }
        206 if pack == "hipnotic" => {
            if let Some(world) = game.world_token {
                let next = dump_toggle(num(game, world, "hipnotic:dump-coordinates") as i32);
                set_num(game, world, "hipnotic:dump-coordinates", next as f64);
                if next == 1 {
                    emit(
                        game,
                        "message",
                        "$qc_dump_player_loc",
                        None,
                        [0.0, 0.0, 0.0],
                    );
                }
            }
            Ok(true)
        }
        _ => Ok(false),
    }
}

/// `dropMissionPackBackpack`: hipnotic/rogue gating, then spawn request.
pub fn drop_missionpack_backpack(
    game: &mut Q1EntityServices,
    pack: &str,
    actor: u64,
) -> Option<u64> {
    let shells = num(game, actor, "ammo_shells");
    let nails = num(game, actor, "ammo_nails");
    let rockets = num(game, actor, "ammo_rockets");
    let cells = num(game, actor, "ammo_cells");
    if pack == "hipnotic" {
        if (shells + nails + rockets + cells) as i32 == 0 {
            return None;
        }
    } else {
        let lava = num(game, actor, "rogue_ammo_lava_nails");
        let multi = num(game, actor, "rogue_ammo_multi_rockets");
        if (shells + nails + rockets + cells + lava + multi) as i32 == 0 {
            return None;
        }
    }
    let weapon = text(game, actor, "weapon");
    let base = rogue_base_weapon(&weapon);
    let at = origin(game, actor);
    emit(
        game,
        "spawn-backpack",
        &format!("{base}:{shells},{nails},{rockets},{cells}"),
        Some(actor),
        at,
    );
    let token = game.create("backpack", None, None);
    if let Some(a) = game.entity_mut(token) {
        a.origin = at;
        a.owner = Some(actor);
    }
    Some(token)
}

/// `MissionPackCharacterEffects::frame` footstep accumulation.
/// `state` is the `missionpack_character_state` actor for the player.
pub fn missionpack_character_frame(
    game: &mut Q1EntityServices,
    state: u64,
    actor: u64,
) -> Result<(), String> {
    if num(game, state, "footsteps") == 0.0 {
        return Ok(());
    }
    let carried = num(game, state, "distance");
    let origin_v = origin(game, actor);
    // TS measures travel from the stored `old-origin`; the first frame
    // has no stored origin (zero).
    let old: [f64; 3] = {
        let raw = game
            .entity(state)
            .map(|e| e.text("old-origin"))
            .unwrap_or_default();
        let parts: Vec<f64> = raw.split(',').filter_map(|p| p.parse().ok()).collect();
        if parts.len() == 3 {
            [parts[0], parts[1], parts[2]]
        } else {
            [0.0, 0.0, 0.0]
        }
    };
    set_text(
        game,
        state,
        "old-origin",
        &format!("{},{},{}", f(origin_v[0]), f(origin_v[1]), f(origin_v[2])),
    );
    let grounded = game
        .entity(actor)
        .map(|e| e.ground.is_some())
        .unwrap_or(false);
    let step = footstep_accumulate(carried, origin_v, old, grounded, game.host.random());
    set_num(game, state, "distance", step.distance);
    if let Some(sound) = step.sound {
        emit(
            game,
            "sound",
            &format!("misc/foot{sound}.wav"),
            Some(actor),
            origin_v,
        );
    }
    let _ = footstep_locomotion("progs/hipnotic.mdl", 0);
    let _ = head_flies_chance(0.0, 0.0, 1.0);
    Ok(())
}

/// `hipnotic:head-flies` gate (re-export).
pub fn head_flies_now(health: f64, world_type: f64, random: f64) -> bool {
    head_flies_chance(health, world_type, random)
}

/// Compose the full campaign live layer.
pub fn register_campaign_live(game: &mut Q1EntityServices, program: &str) -> Result<(), String> {
    register_campaign_addons(game, program)?;
    register_mg3_remaining_pickups(game)?;
    register_boss_teleport(game)?;
    register_chthon(game)?;
    Ok(())
}

#[cfg(test)]
mod parity_tests {
    use super::*;
    use crate::q1_entity_services::Q1FoundationHost;
    use std::sync::Mutex;

    struct CampaignHost(Mutex<Vec<Q1HostEvent>>);
    impl Q1FoundationHost for CampaignHost {
        fn is_player(&self, token: u64) -> bool {
            token == 2
        }
        fn health_of(&self, _: u64) -> f64 {
            100.0
        }
        fn emit(&self, ev: &Q1HostEvent) {
            self.0.lock().unwrap().push(ev.clone());
        }
    }

    #[test]
    fn campaign_chthon_freeze_unfreeze_and_egg_door_noise2() {
        let host = Arc::new(CampaignHost(Mutex::new(Vec::new())));
        let mut game = Q1EntityServices::with_host(host.clone());
        let world = game.create("worldspawn", None, None);
        game.world_token = Some(world);
        let _player = game.create("player", None, None);

        // #023: boss_freeze saves storedthink and boss_unfreeze restores + reschedules it.
        register_chthon(&mut game).unwrap();
        let boss = game.create("monster_boss", None, None);
        game.entity_mut(boss).unwrap().think = Some("boss_missile1".to_string());
        set_num(&mut game, boss, "nextthink", 5.0);
        let freeze_fn = game
            .named
            .action_handler("mg1:ordinary:boss_freeze")
            .unwrap();
        freeze_fn(&mut game, boss).unwrap();
        assert_eq!(text(&game, boss, "storedthink"), "boss_missile1");
        assert_eq!(text(&game, boss, "is_frozen"), "1");
        game.dispatch_use(boss, None, None).unwrap();
        assert_eq!(text(&game, boss, "is_frozen"), "0");
        assert_eq!(num(&game, boss, "storednextthink"), -1.0);
        assert_eq!(
            game.entity(boss).and_then(|e| e.think.as_deref()),
            Some("boss_missile1")
        );

        // #121: campaign_door_up emits actor.text("noise2") when present.
        let door = game.create("func_door", None, None);
        game.entity_mut(door).unwrap().speed = 500.0;
        set_text(&mut game, door, "noise2", "doors/doormv1.wav");
        campaign_door_up(&mut game, door).unwrap();
        assert!(host
            .0
            .lock()
            .unwrap()
            .iter()
            .any(|e| e.kind == "sound" && e.detail == "doors/doormv1.wav"));

        // #201 & #205: mjolnir_touch vertical teleport + removal, shard_touch removal.
        let hammer = game.create("weapon_mjolnir", None, None);
        set_num(&mut game, hammer, "height", -2048.0);
        mjolnir_touch(&mut game, hammer, 2).unwrap();
        assert!(!game.is_live(hammer));
        assert_eq!(origin(&game, 2)[2], -2047.0);
    }
}
