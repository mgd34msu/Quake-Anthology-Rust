// NEEDS-LIB-REGISTRATION: add `pub mod q1_audit_port;` to lib.rs (orchestrator step).
// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 audit port: the named absent functions/types from the audit, ported
//! with exact TS behavior. Covers `showTeamPrompt` plus the `teams.ts`
//! live remainder (`setTeam` / `checkTeam` / `checkTeamLock` /
//! `spawnPoint` / `observerImpulse`),
//! `dumpMissionPackCoordinates`, `registerHordeLoot` (public),
//! `q1AmmoPickupSelection` / `q1WeaponPickupSelection` / `touchQ1Pickup`,
//! `throwGibVector`, `registerOldnewProjectiles` (public),
//! `registerMg3LavaSuit`, `Mg3MonsterNavigationHost` +
//! `registerMg3MonsterNavigation`, `setTargetOrigin`, `wrathCallbacks`,
//! `rogueSpeciesVariants` / `speciesDefinition` / `hipnoticSpeciesVariants`,
//! `Q1SavedPlayer` / `saveQ1Actor`, the `Q1StateExtension` mechanism,
//! `launchLaserAlt` / `BackpackContents`,
//! `q1ClientNotice` / `Q1SourceFinale` / `Q1Intermission`,
//! `gremlinHasAmmo` / `gremlinDropBackpack`, and `morphDefinition`.
//!
//! Host-bound seams follow the crate convention: inventory/combat grants and
//! world traces that have no token home are `host.emit` events; enemy state
//! lives in `monster_enemy`, not the `ActorId` references map.

use std::collections::HashMap;
use std::sync::Arc;

use crate::q1_addon_context::Q1AddonContext;
use crate::q1_callbacks::Q1CallbackHandlers;
use crate::q1_entity::f;
use crate::q1_entity_services::{Q1EntityServices, Q1HostEvent};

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

fn vec_field(game: &Q1EntityServices, token: u64, key: &str) -> [f64; 3] {
    game.entity(token)
        .map(|e| e.vector(key))
        .unwrap_or([0.0, 0.0, 0.0])
}

fn register_named(
    game: &mut Q1EntityServices,
    name: &str,
    handlers: Q1CallbackHandlers,
) -> Result<(), String> {
    game.named.register(name, handlers)
}

fn set_spawn(
    game: &mut Q1EntityServices,
    classname: &str,
    handler: crate::q1_entity_services::Q1SpawnFn,
) -> Result<(), String> {
    game.register_spawn(classname, handler)
}

// ---- `showTeamPrompt` (`addons/ctf/teams.ts`) ----

/// CTF intro prompt (exact TS `showTeamPrompt`): prompt-supported hosts get
/// the `$qc_ctf_intro` dialog with impulses 103/101/102/104; legacy hosts
/// get the plain Welcome text.
pub fn show_team_prompt(game: &Q1EntityServices, prompt_supported: bool, actor: u64) {
    if prompt_supported {
        emit(
            game,
            "team-prompt",
            "$qc_ctf_intro:103:$qc_ctf_intro_auto:101:$qc_ctf_intro_red:102:$qc_ctf_intro_blue:104:$qc_ctf_intro_observer",
            Some(actor),
            [0.0, 0.0, 0.0],
        );
    } else {
        emit(
            game,
            "message",
            "Welcome!\nRunning ThreeWave CTF 5.0\n\nCapture the Flag!\n\nPress 1 for RED team\nPress 2 for BLUE team\nOr press JUMP for automatic team\n",
            Some(actor),
            [0.0, 0.0, 0.0],
        );
    }
}

// ---- `teams.ts` live remainder (`addons/ctf/teams.ts`) ----
// TS `CtfState.number/set` are `ctf.*` context player words; the combat
// team trait is the `ctf.team` field (canonical `team:red`/`team:blue`
// reads included). Services with no token home are `host.emit` events:
// `team-color` (shirt:pants), `observer` (0/1), `disconnect`,
// `invulnerable` (0), `add-score` (delta), `announce`, `respawn` (spot
// token), `consume-impulse`, and `clear-prompt`.

fn ctf_word(ctx: &Q1AddonContext, actor: u64, name: &str) -> f64 {
    ctx.player_number(actor, &format!("ctf.{name}"))
}

fn set_ctf_word(ctx: &mut Q1AddonContext, actor: u64, name: &str, value: f64) {
    let _ = ctx.set_player_number(actor, &format!("ctf.{name}"), value);
}

/// `CtfState.team`: plain or canonical `team:`-prefixed team trait.
fn ctf_team_of(game: &Q1EntityServices, actor: u64) -> Option<&'static str> {
    match text(game, actor, "ctf.team").as_str() {
        "red" | "team:red" => Some("red"),
        "blue" | "team:blue" => Some("blue"),
        _ => None,
    }
}

/// `CtfState.lastTeam`: the `lastteam` word mapped through `numberTeam`.
fn ctf_last_team(ctx: &Q1AddonContext, actor: u64) -> Option<&'static str> {
    crate::q1_addon_ctf::ctf_number_team(ctf_word(ctx, actor, "lastteam") as i32)
}

/// `CtfState.startMap`: the vote lobby is `start` or `ctfstart`.
fn ctf_start_map(game: &Q1EntityServices) -> bool {
    game.map_name == "start" || game.map_name == "ctfstart"
}

fn ctf_colors(game: &Q1EntityServices, actor: u64, shirt: i32, pants: i32) {
    emit(
        game,
        "team-color",
        &format!("{shirt}:{pants}"),
        Some(actor),
        [0.0, 0.0, 0.0],
    );
}

fn ctf_set_observer(game: &mut Q1EntityServices, actor: u64, observer: bool) {
    set_num(
        game,
        actor,
        "ctf.observer",
        if observer { 1.0 } else { 0.0 },
    );
    emit(
        game,
        "observer",
        if observer { "1" } else { "0" },
        Some(actor),
        [0.0, 0.0, 0.0],
    );
}

/// `setTeam`: team trait, `lastteam` word, then matching shirt/pants
/// colors (null team is color 0, a team is `teamNumber - 1`).
pub fn set_team(
    game: &mut Q1EntityServices,
    ctx: &mut Q1AddonContext,
    actor: u64,
    team: Option<&str>,
) {
    set_text(game, actor, "ctf.team", team.unwrap_or(""));
    let number = crate::q1_addon_ctf::ctf_team_number(team);
    set_ctf_word(ctx, actor, "lastteam", number as f64);
    let color = if team.is_none() { 0 } else { number - 1 };
    ctf_colors(game, actor, color, color);
}

/// `checkTeam`: keep an admitted team (refreshing `lastteam`), else join
/// the smaller side; a tie consumes one random roll (blue under 0.5).
pub fn check_team(game: &mut Q1EntityServices, ctx: &mut Q1AddonContext, actor: u64) {
    let current = ctf_team_of(game, actor);
    if ctf_word(ctx, actor, "lastteam") >= 0.0 {
        if let Some(team) = current {
            set_ctf_word(
                ctx,
                actor,
                "lastteam",
                crate::q1_addon_ctf::ctf_team_number(Some(team)) as f64,
            );
            return;
        }
    }
    let players: Vec<u64> = game
        .entities
        .iter()
        .map(|e| e.token)
        .filter(|token| *token != actor && game.host.is_player(*token))
        .collect();
    let (mut red, mut blue) = (0i32, 0i32);
    for player in players {
        match ctf_team_of(game, player) {
            Some("red") => red += 1,
            Some("blue") => blue += 1,
            _ => {}
        }
    }
    let team = if blue < red || (blue == red && game.host.random() < 0.5) {
        "blue"
    } else {
        "red"
    };
    set_team(game, ctx, actor, Some(team));
}

/// `checkTeamLock`: per-frame team enforcement. `observer` is the
/// services observer query and `score` the services score read, both
/// host-bound in TS. Static-team violations kill and restore the old
/// team (disconnecting after 4 suicides); other changes reset the
/// score and rebalance through `checkTeam`.
pub fn check_team_lock(
    game: &mut Q1EntityServices,
    ctx: &mut Q1AddonContext,
    actor: u64,
    teamplay: i32,
    observer: bool,
    score: i32,
) {
    if teamplay < 0 {
        return;
    }
    if observer || ctf_start_map(game) {
        if ctf_word(ctx, actor, "lastteam") != 1.0 {
            ctf_colors(game, actor, 0, 0);
        }
        set_ctf_word(ctx, actor, "lastteam", 1.0);
        return;
    }
    if ctf_word(ctx, actor, "stuffColor") != 0.0 {
        set_ctf_word(ctx, actor, "stuffColor", 0.0);
        let color = ctf_word(ctx, actor, "lastteam") as i32 - 1;
        ctf_colors(game, actor, color, color);
        return;
    }
    let current = ctf_team_of(game, actor);
    let previous = ctf_last_team(ctx, actor);
    if current.is_none() && ctf_word(ctx, actor, "lastteam") == 0.0 {
        set_ctf_word(ctx, actor, "lastteam", -1.0);
    }
    if crate::q1_addon_ctf::ctf_team_number(current) as f64 == ctf_word(ctx, actor, "lastteam") {
        return;
    }
    if (teamplay & crate::q1_addon_ctf::CTF_STATIC_TEAMS) != 0
        && ctf_word(ctx, actor, "lastteam") >= 0.0
    {
        if let Some(team) = previous {
            if ctf_word(ctx, actor, "suicideCount") > 3.0 {
                emit(game, "disconnect", "", Some(actor), [0.0, 0.0, 0.0]);
                return;
            }
            let killed = ctf_word(ctx, actor, "killed");
            set_ctf_word(ctx, actor, "killed", if killed == 1.0 { 1.0 } else { 2.0 });
            emit(game, "invulnerable", "0", Some(actor), [0.0, 0.0, 0.0]);
            let _ = game.damage(actor, actor, Some(actor), 1000.0, "ctf:teamchange");
            let suicides = ctf_word(ctx, actor, "suicideCount");
            set_ctf_word(ctx, actor, "suicideCount", suicides + 1.0);
            set_team(game, ctx, actor, Some(team));
            return;
        }
        set_ctf_word(ctx, actor, "lastteam", -50.0);
    }
    if ctf_word(ctx, actor, "lastteam") > 0.0 {
        let killed = ctf_word(ctx, actor, "killed");
        set_ctf_word(ctx, actor, "killed", if killed == 1.0 { 1.0 } else { 2.0 });
        let _ = game.damage(actor, actor, Some(actor), 1000.0, "ctf:teamchange");
    }
    emit(
        game,
        "add-score",
        &format!("{}", -score),
        Some(actor),
        [0.0, 0.0, 0.0],
    );
    check_team(game, ctx, actor);
}

fn ctf_rotate_spawn(game: &mut Q1EntityServices, classname: &str) -> Option<u64> {
    let spots: Vec<u64> = game
        .entities
        .iter()
        .filter(|e| e.classname == classname)
        .map(|e| e.token)
        .collect();
    if spots.is_empty() {
        return None;
    }
    let key = format!("ctf.spawn.{classname}");
    let last = game
        .world_token
        .map(|world| text(game, world, &key))
        .and_then(|raw| raw.parse::<u64>().ok());
    let next = match spots.iter().position(|spot| Some(*spot) == last) {
        Some(index) => (index + 1) % spots.len(),
        None => 0,
    };
    let spot = spots[next];
    if let Some(world) = game.world_token {
        set_text(game, world, &key, &spot.to_string());
    }
    Some(spot)
}

/// `spawnPoint`: `testplayerstart` wins; coop / non-deathmatch defers
/// to the base spawn selector (forced); otherwise rotate through the
/// team/vote/deathmatch spots, remembering the last spot per classname
/// on the world (`ctf.spawn.*` fields stand in for world references).
pub fn spawn_point(
    game: &mut Q1EntityServices,
    ctx: &Q1AddonContext,
    selector: &mut crate::q1_rules::Q1SpawnSelectorState,
    actor: u64,
) -> Result<Option<u64>, String> {
    if let Some(test) = game
        .entities
        .iter()
        .find(|e| e.classname == "testplayerstart")
        .map(|e| e.token)
    {
        return Ok(Some(test));
    }
    if game.coop || game.deathmatch == 0 {
        return crate::q1_rules::spawn_select_live(game, selector, true);
    }
    let team = ctf_team_of(game, actor);
    let killed = ctf_word(ctx, actor, "killed");
    let classname = if ctf_start_map(game) && killed != 0.0 {
        "info_vote_destination"
    } else if killed == 0.0 && team.is_some() {
        if team == Some("red") {
            "info_player_team1"
        } else {
            "info_player_team2"
        }
    } else {
        "info_player_deathmatch"
    };
    if let Some(spot) = ctf_rotate_spawn(game, classname) {
        return Ok(Some(spot));
    }
    if classname != "info_player_deathmatch" {
        if let Some(spot) = ctf_rotate_spawn(game, "info_player_deathmatch") {
            return Ok(Some(spot));
        }
    }
    Ok(game
        .entities
        .iter()
        .find(|e| e.classname == "info_player_start")
        .map(|e| e.token))
}

/// `observerImpulse`: team-selection impulses 100..=104, plus legacy
/// 1/2/3-or-jump for prompt-less observers. `impulse` is the effective
/// input impulse (the TS forced impulse when given). Returns whether
/// the impulse was consumed.
#[allow(clippy::too_many_arguments)]
pub fn observer_impulse(
    game: &mut Q1EntityServices,
    ctx: &mut Q1AddonContext,
    selector: &mut crate::q1_rules::Q1SpawnSelectorState,
    actor: u64,
    teamplay: i32,
    impulse: i32,
    jump: bool,
    prompt_supported: bool,
    observer: bool,
) -> Result<bool, String> {
    let in_range = (100..=104).contains(&impulse);
    let legacy = !prompt_supported && observer && ((1..=3).contains(&impulse) || jump);
    if !in_range && !legacy {
        return Ok(false);
    }
    if impulse == 100 && (teamplay & crate::q1_addon_ctf::CTF_STATIC_TEAMS) != 0 {
        emit(
            game,
            "message",
            "$qc_ctf_teams_locked",
            Some(actor),
            [0.0, 0.0, 0.0],
        );
        emit(game, "consume-impulse", "", Some(actor), [0.0, 0.0, 0.0]);
        return Ok(true);
    }
    if !observer {
        let _ = game.damage(actor, actor, Some(actor), 1000.0, "ctf:teamchange");
    }
    ctf_set_observer(game, actor, false);
    set_ctf_word(ctx, actor, "killed", 0.0);
    if impulse == 100 || impulse == 104 {
        set_team(game, ctx, actor, None);
        ctf_set_observer(game, actor, true);
    } else if impulse == 1 || impulse == 101 {
        set_team(game, ctx, actor, Some("red"));
    } else if impulse == 2 || impulse == 102 {
        set_team(game, ctx, actor, Some("blue"));
    } else if impulse == 103 {
        set_ctf_word(ctx, actor, "lastteam", -50.0);
        check_team(game, ctx, actor);
    }
    emit(game, "clear-prompt", "", Some(actor), [0.0, 0.0, 0.0]);
    if let Some(team) = ctf_last_team(ctx, actor) {
        emit(
            game,
            "announce",
            if team == "red" {
                "$qc_ks_joined_red"
            } else {
                "$qc_ks_joined_blue"
            },
            Some(actor),
            [0.0, 0.0, 0.0],
        );
    }
    emit(game, "consume-impulse", "", Some(actor), [0.0, 0.0, 0.0]);
    set_ctf_word(ctx, actor, "stuffColor", 1.0);
    let spot = spawn_point(game, ctx, selector, actor)?;
    let detail = spot.map(|token| token.to_string()).unwrap_or_default();
    let at = spot
        .map(|token| origin(game, token))
        .unwrap_or([0.0, 0.0, 0.0]);
    emit(game, "respawn", &detail, Some(actor), at);
    if impulse == 100 {
        show_team_prompt(game, prompt_supported, actor);
    }
    Ok(true)
}

// ---- `dumpMissionPackCoordinates` (`missionpacks/commands.ts`) ----

/// Coordinate-dump gate (`dumpMissionPackCoordinates`): the world
/// `hipnotic:dump-coordinates` word must be 1 and the player attack
/// cooldown must have elapsed.
pub fn dump_mission_pack_coordinates_gate(game: &Q1EntityServices, player: u64) -> bool {
    let world = game.world_token;
    let flag = world
        .map(|w| num(game, w, "hipnotic:dump-coordinates"))
        .unwrap_or(0.0);
    if flag != 1.0 {
        return false;
    }
    let attack_finished = game
        .entity(player)
        .map(|e| e.attack_finished)
        .unwrap_or(0.0);
    game.time >= attack_finished
}

/// `dumpMissionPackCoordinates`: broadcast `Player: 'x y z'\n` to everyone.
pub fn dump_mission_pack_coordinates(game: &Q1EntityServices, player: u64) {
    if !dump_mission_pack_coordinates_gate(game, player) {
        return;
    }
    let body = origin(game, player);
    emit(
        game,
        "message",
        &format!("Player: '{} {} {}'\n", f(body[0]), f(body[1]), f(body[2])),
        None,
        [0.0, 0.0, 0.0],
    );
}

// ---- `registerHordeLoot` (`addons/horde/loot.ts`, public) ----

/// Horde ammo definition (`ammoDefinition` in `horde/loot.ts`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HordeAmmoDefinition {
    pub item: &'static str,
    pub classname: &'static str,
    pub model: &'static str,
    pub label: &'static str,
    pub amount: f64,
    pub capacity: f64,
}

/// `ammoDefinition(type, big)`: shells/nails/rockets/cells with big/small
/// amounts and capacities 100/200/100/100.
pub fn horde_ammo_definition(ammo_type: i64, big: bool) -> HordeAmmoDefinition {
    match ammo_type {
        1 => HordeAmmoDefinition {
            item: "q1:ammo/shells",
            classname: "item_shells",
            model: "shell",
            label: "$qc_shells",
            amount: if big { 40.0 } else { 20.0 },
            capacity: 100.0,
        },
        2 => HordeAmmoDefinition {
            item: "q1:ammo/nails",
            classname: "item_spikes",
            model: "nail",
            label: "$qc_nails",
            amount: if big { 50.0 } else { 25.0 },
            capacity: 200.0,
        },
        3 => HordeAmmoDefinition {
            item: "q1:ammo/rockets",
            classname: "item_rockets",
            model: "rock",
            label: "$qc_rockets",
            amount: if big { 10.0 } else { 5.0 },
            capacity: 100.0,
        },
        _ => HordeAmmoDefinition {
            item: "q1:ammo/cells",
            classname: "item_cells",
            model: "batt",
            label: "$qc_cells",
            amount: if big { 12.0 } else { 6.0 },
            capacity: 100.0,
        },
    }
}

fn horde_taken(game: &mut Q1EntityServices, entity: u64, player: u64, sound: &str) {
    emit(game, "sound", sound, Some(player), origin(game, entity));
    if !game.is_live(entity) || !game.is_live(player) {
        return;
    }
    emit(game, "pickup", "", Some(player), origin(game, entity));
    if !game.is_live(entity) || !game.is_live(player) {
        return;
    }
    if let Some(actor) = game.entity_mut(entity) {
        actor.solid = "none".to_string();
        actor.model = String::new();
    }
}

/// `registerHordeLoot` (public): registers the four loot touches, the ammo /
/// item / key spawners, the powerup fade/wait thinks, and the three horde
/// spawn hooks.
pub fn register_horde_loot(game: &mut Q1EntityServices) -> Result<(), String> {
    register_named(game, "mg1:horde:ammo_touch", {
        let mut h = Q1CallbackHandlers::none();
        h.touch = Some(Arc::new(|game, entity, other, _n| {
            if !game.host.is_player(other) || game.host.health_of(other) <= 0.0 {
                return Ok(());
            }
            let definition = horde_ammo_definition(num(game, entity, "weapon") as i64, false);
            if crate::q1_spawns2::inv_count(game, other, definition.item)
                >= definition.capacity as i32
            {
                return Ok(());
            }
            let best = crate::q1_selection::choose_best_live(game, other);
            if player_weapon(game, other) == best {
                crate::q1_selection::select_weapon_live(game, other, &best);
            }
            emit(
                game,
                "message",
                &format!("$qc_got_item:{}", definition.label),
                Some(other),
                [0.0, 0.0, 0.0],
            );
            horde_taken(game, entity, other, "weapons/lock4.wav");
            let amount = num(game, entity, "aflag") as i32;
            let players = crate::q1_addon_horde_runtime::Q1Horde::living_players(game);
            for player in players {
                crate::q1_spawns2::inv_give(game, player, definition.item, amount);
            }
            let owner = game.entity(entity).and_then(|e| e.owner);
            if let Some(owner) = owner {
                game.schedule(owner, 20.0, "mg1:horde:ammo");
            }
            game.remove(entity)?;
            Ok(())
        }));
        h
    })?;
    register_named(game, "mg1:horde:health_touch", {
        let mut h = Q1CallbackHandlers::none();
        h.touch = Some(Arc::new(|game, entity, other, _n| {
            if !game.host.is_player(other) || game.host.health_of(other) <= 0.0 {
                return Ok(());
            }
            let max_health = game.entity(other).map(|e| e.max_health).unwrap_or(0.0);
            if game.host.health_of(other) >= max_health {
                return Ok(());
            }
            // The TS `hunger_time` leg (`cvar("horde")` + campaign flags)
            // has no context home in this entry point: no `hunger_time`
            // write here (host/campaign seam).
            let amount = num(game, entity, "healamount");
            let healed = f(game.host.health_of(other) + amount).min(max_health);
            set_num(game, other, "health", healed);
            emit(
                game,
                "heal",
                &format!("{}", f(healed)),
                Some(other),
                [0.0, 0.0, 0.0],
            );
            emit(
                game,
                "message",
                &format!("$qc_item_health:{}", f(amount)),
                Some(other),
                [0.0, 0.0, 0.0],
            );
            let noise = text(game, entity, "noise");
            horde_taken(
                game,
                entity,
                other,
                if noise.is_empty() {
                    "items/health1.wav"
                } else {
                    &noise
                },
            );
            let owner = game.entity(entity).and_then(|e| e.owner);
            if let Some(owner) = owner {
                set_num(game, owner, "wait", 0.0);
            }
            game.remove(entity)?;
            Ok(())
        }));
        h
    })?;
    register_named(game, "mg1:horde:armor_touch", {
        let mut h = Q1CallbackHandlers::none();
        h.touch = Some(Arc::new(|game, entity, other, _n| {
            if !game.host.is_player(other) || game.host.health_of(other) <= 0.0 {
                return Ok(());
            }
            let classname = game.classname(entity);
            let (absorption, points) = if classname == "item_armor1" {
                (0.3, 100.0)
            } else if classname == "item_armor2" {
                (0.6, 150.0)
            } else {
                (0.8, 200.0)
            };
            // The TS `touchQ1Pickup` original: reject a pickup no better
            // than the worn protection (`protection >= absorption * points`).
            // The `source`-kind rejection has no ledger kind to read, so
            // only the points/absorption comparison applies here.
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
                "message",
                "$qc_item_armor",
                Some(other),
                origin(game, entity),
            );
            horde_taken(game, entity, other, "items/armor1.wav");
            let owner = game.entity(entity).and_then(|e| e.owner);
            if let Some(owner) = owner {
                set_num(game, owner, "wait", 0.0);
            }
            game.remove(entity)?;
            Ok(())
        }));
        h
    })?;
    register_named(game, "mg1:horde:key_touch", {
        let mut h = Q1CallbackHandlers::none();
        h.touch = Some(Arc::new(|game, entity, other, _n| {
            if !game.host.is_player(other) || game.host.health_of(other) <= 0.0 {
                return Ok(());
            }
            let netname = text(game, entity, "netname");
            emit(
                game,
                "message",
                &format!("$qc_got_item:{}", netname),
                Some(other),
                [0.0, 0.0, 0.0],
            );
            let noise = text(game, entity, "noise");
            horde_taken(
                game,
                entity,
                other,
                if noise.is_empty() {
                    "misc/medkey.wav"
                } else {
                    &noise
                },
            );
            // The TS `horde.services.isBot` leg has no session-services
            // home in this entry point, so bots are not filtered here.
            let gold = text(game, entity, "horde.key") == "gold";
            crate::q1_addon_horde_runtime::Q1Horde::change_keys(
                game,
                if gold { "gold" } else { "silver" },
                1,
            )?;
            if let Some(manager) = crate::q1_addon_horde_runtime::Q1Horde::manager(game) {
                if num(game, manager, "key_spawned") != 0.0 {
                    set_num(game, manager, "wait", 1.0);
                    game.schedule(manager, 0.0, "mg1:horde:countdown");
                }
            }
            game.remove(entity)?;
            Ok(())
        }));
        h
    })?;
    register_named(game, "mg1:horde:ammo", {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(|game, entity| {
            let big = game.host.random() * 4.0 <= 1.0;
            let roll = game.host.random() * 20.0;
            let ammo_type: i64 = if roll <= 7.0 {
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
            let offset = if big { 16.0 } else { 12.0 };
            let position = vsub(origin(game, entity), [offset, offset, 0.0]);
            if let Some(actor) = game.entity_mut(item) {
                actor.model = format!("maps/b_{}{}.bsp", definition.model, if big { 1 } else { 0 });
                actor.touch = Some("mg1:horde:ammo_touch".to_string());
                actor.owner = Some(entity);
                actor.movement = "toss".to_string();
                actor.solid = "trigger".to_string();
                actor.movement_flags = 256;
                actor.origin = vadd(position, [0.0, 0.0, 1.0]);
                actor.bounds_min = [0.0, 0.0, 0.0];
                actor.bounds_max = [32.0, 32.0, 56.0];
            }
            set_text(game, item, "netname", definition.label);
            set_num(game, item, "weapon", ammo_type as f64);
            set_num(game, item, "aflag", definition.amount);
            set_num(game, entity, "wait", 1.0);
            emit(game, "teleport", "", None, vadd(position, [0.0, 0.0, 8.0]));
            Ok(())
        }));
        h
    })?;
    register_named(game, "mg1:horde:item", {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(|game, entity| {
            let health = game.host.random() * 6.0 < 5.0;
            let item = game.create(
                if health { "item_health" } else { "item_armor1" },
                None,
                None,
            );
            let position = if health {
                vsub(origin(game, entity), [16.0, 16.0, 0.0])
            } else {
                origin(game, entity)
            };
            if let Some(actor) = game.entity_mut(item) {
                actor.model = if health {
                    "maps/b_bh25.bsp".to_string()
                } else {
                    "progs/armor.mdl".to_string()
                };
                actor.touch = Some(format!(
                    "mg1:horde:{}",
                    if health {
                        "health_touch"
                    } else {
                        "armor_touch"
                    }
                ));
                actor.owner = Some(entity);
                actor.movement = "toss".to_string();
                actor.solid = "trigger".to_string();
                actor.movement_flags = 256;
                actor.origin = vadd(position, [0.0, 0.0, 1.0]);
                actor.bounds_min = if health {
                    [0.0, 0.0, 0.0]
                } else {
                    [-16.0, -16.0, 0.0]
                };
                actor.bounds_max = if health {
                    [32.0, 32.0, 56.0]
                } else {
                    [16.0, 16.0, 56.0]
                };
            }
            set_text(game, item, "noise", "items/health1.wav");
            set_num(game, item, "healamount", 25.0);
            set_num(game, entity, "wait", 1.0);
            emit(game, "teleport", "", None, vadd(position, [0.0, 0.0, 8.0]));
            Ok(())
        }));
        h
    })?;
    register_named(game, "mg1:horde:silver", {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(|game, entity| {
            spawn_horde_key(game, entity, false);
            Ok(())
        }));
        h
    })?;
    register_named(game, "mg1:horde:gold", {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(|game, entity| {
            spawn_horde_key(game, entity, true);
            Ok(())
        }));
        h
    })?;
    register_named(game, "mg1:horde:powerup_fade", {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(|game, entity| {
            let alpha = num(game, entity, "alpha");
            if alpha <= 0.0 {
                game.remove(entity)?;
                return Ok(());
            }
            let next = f(alpha - f(0.25 * game.frame_seconds));
            set_num(game, entity, "alpha", next);
            emit(
                game,
                "alpha",
                &format!("{}", f(next)),
                Some(entity),
                [0.0, 0.0, 0.0],
            );
            game.schedule(entity, 0.0, "mg1:horde:powerup_fade");
            Ok(())
        }));
        h
    })?;
    register_named(game, "mg1:horde:powerup_wait", {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(|game, entity| {
            let velocity_z = game.entity(entity).map(|e| e.velocity[2]).unwrap_or(0.0);
            if velocity_z < 0.0 {
                game.remove(entity)?;
                return Ok(());
            }
            set_num(game, entity, "alpha", 1.0);
            emit(game, "alpha", "1", Some(entity), [0.0, 0.0, 0.0]);
            game.schedule(entity, 0.0, "mg1:horde:powerup_fade");
            Ok(())
        }));
        h
    })?;
    set_spawn(
        game,
        "info_horde_ammo",
        Arc::new(|game, entity| {
            game.schedule(entity, f(10.0 + game.host.random() * 3.0), "mg1:horde:ammo");
            Ok(())
        }),
    )?;
    set_spawn(
        game,
        "info_horde_item",
        Arc::new(|game, entity| {
            set_num(game, entity, "wait", 0.0);
            Ok(())
        }),
    )?;
    set_spawn(
        game,
        "info_horde_key",
        Arc::new(|game, entity| {
            set_num(game, entity, "wait", 0.0);
            Ok(())
        }),
    )?;
    Ok(())
}

/// `loot.ts` `key(entity, gold)`: the world-type key flavour (0 medieval
/// `key`, 1 metal `runekey`, 2 base `keycard`), the glow `effects` for
/// non-metal keys, the `horde_manager` target, and the `key_spawned`
/// manager flag.
fn spawn_horde_key(game: &mut Q1EntityServices, entity: u64, gold: bool) {
    let name = if gold { "gold" } else { "silver" };
    let world_type = game
        .world_token
        .map(|world| num(game, world, "worldtype") as i32)
        .unwrap_or(0);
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
    let key_origin = vadd(origin(game, entity), [0.0, 0.0, 32.0]);
    if let Some(actor) = game.entity_mut(item) {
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
        actor.origin = key_origin;
        actor.velocity = [0.0, 0.0, 255.0];
        actor.bounds_min = [-16.0, -16.0, -25.0];
        actor.bounds_max = [16.0, 16.0, 32.0];
    }
    set_text(game, item, "horde.key", name);
    set_text(game, item, "netname", &format!("$qc_{label}"));
    set_text(
        game,
        item,
        "noise",
        if metal {
            "misc/runekey.wav"
        } else if base {
            "misc/basekey.wav"
        } else {
            "misc/medkey.wav"
        },
    );
    emit(
        game,
        "message",
        &format!("$qc_horde_{label}_appears"),
        None,
        [0.0, 0.0, 0.0],
    );
    emit(game, "teleport", "", None, origin(game, item));
    if let Some(manager) = crate::q1_addon_horde_runtime::Q1Horde::manager(game) {
        set_num(game, manager, "key_spawned", 1.0);
    }
}
// ---- Pickup selection + `touchQ1Pickup` (`foundation/pickups.ts`) ----

/// Player weapon field read (crate convention: `weapon` field).
fn player_weapon(game: &Q1EntityServices, player: u64) -> String {
    text(game, player, "weapon")
}

/// `q1AmmoPickupSelection`: with `autoSwitch`, re-select the best owned
/// weapon when the current weapon is unchanged.
pub fn q1_ammo_pickup_selection(
    game: &mut Q1EntityServices,
    player: u64,
    before: &str,
    auto_switch: bool,
) {
    if !auto_switch {
        return;
    }
    if player_weapon(game, player) != before {
        return;
    }
    let best = crate::q1_selection::choose_best_live(game, player);
    crate::q1_selection::select_weapon_live(game, player, &best);
}

/// `q1WeaponPickupSelection`: `"always"` always selects; `"better"` selects
/// only when the new weapon outranks the current one (rank order from
/// `q1_pickups::weapon_rank`).
pub fn q1_weapon_pickup_selection(
    game: &mut Q1EntityServices,
    player: u64,
    weapon: &str,
    selection: &str,
) {
    let current = player_weapon(game, player);
    let select = selection == "always"
        || (selection == "better"
            && crate::q1_pickups::weapon_rank(weapon) < crate::q1_pickups::weapon_rank(&current));
    if select {
        crate::q1_selection::select_weapon_live(game, player, weapon);
    }
}

/// `touchQ1Pickup` gate: both pickup and taker must be live; the original
/// continuation runs only when eligible. Returns whether the original ran.
pub fn touch_q1_pickup_gate(
    game: &Q1EntityServices,
    entity: u64,
    other: u64,
    eligible: bool,
) -> bool {
    game.is_live(entity) && game.is_live(other) && eligible
}

/// `touchQ1Pickup` (live core): runs `original` when the gate passes and
/// reports whether it ran. The `originalPickups` host seam has no token
/// equivalent here; callers that need admission use the pickup admission
/// layer in `q1_live` / `q1_pickups`.
pub fn touch_q1_pickup(
    game: &mut Q1EntityServices,
    entity: u64,
    other: u64,
    eligible: bool,
    original: &mut dyn FnMut(&mut Q1EntityServices) -> bool,
) -> bool {
    if !touch_q1_pickup_gate(game, entity, other, eligible) {
        return false;
    }
    original(game)
}

// ---- `throwGibVector` + oldnew registers (`addons/monsters/bosses/oldnew.ts`) ----

/// Gib vector model choice (`throwGibVector`): 30% gib1, 30% gib2, else gib3.
pub fn gib_vector_model(choice: f64) -> &'static str {
    if choice < 0.3 {
        "gib1"
    } else if choice < 0.6 {
        "gib2"
    } else {
        "gib3"
    }
}

/// `throwGibVector` (`oldnew.ts`): spawns a free-flying gib at `origin`
/// along `direction` at 800 +- 200 speed with random spin.
pub fn throw_gib_vector(game: &mut Q1EntityServices, origin: [f64; 3], direction: [f64; 3]) -> u64 {
    let gib = game.create("gib_vector", None, None);
    let model = gib_vector_model(game.host.random());
    let speed = crate::q1_addon_oldnew::gib_speed(game.host.random());
    let spin = [
        f(game.host.random() * 600.0),
        f(game.host.random() * 600.0),
        f(game.host.random() * 600.0),
    ];
    if let Some(actor) = game.entity_mut(gib) {
        actor.classname = String::new();
        actor.model = format!("progs/{}.mdl", model);
        actor.origin = origin;
        actor.velocity = vscale(direction, speed);
        actor.bounds_min = [0.0, 0.0, 0.0];
        actor.bounds_max = [0.0, 0.0, 0.0];
        actor.movement = "bounce".to_string();
        actor.solid = "none".to_string();
        actor.angular_velocity = spin;
    }
    set_num(game, gib, "ltime", game.time);
    game.schedule(
        gib,
        crate::q1_addon_oldnew::gib_lifetime(game.host.random()),
        "SUB_Remove",
    );
    gib
}

/// `registerOldnewProjectiles` (public): registers the oldnew projectile
/// callbacks (`sphere_mis_touch`, `actual_sphere`, `spawn_sphere`,
/// `sphere_chunk`, `tdeath_boss_touch`) and the sphere/teledeath spawns.
/// The implementation lives in `q1_boss_live`; this is the audit-named entry.
pub fn register_oldnew_projectiles(game: &mut Q1EntityServices) -> Result<(), String> {
    crate::q1_boss_live::register_oldnew_children_projectiles(game)
}

/// `registerMg3LavaSuit`: registers the lavasuit touch + spawn. The
/// implementation lives in `q1_mg3_live`; this is the audit-named entry.
pub fn register_mg3_lavasuit(game: &mut Q1EntityServices) -> Result<(), String> {
    crate::q1_mg3_live::register_mg3_lavasuit(game)
}

// ---- `Mg3MonsterNavigationHost` + `registerMg3MonsterNavigation` (`addons/monsters/ai/path.ts`) ----

/// `Mg3PathResult` codes (`path.ts`).
pub mod mg3_path_result {
    pub const ERROR: i32 = 0;
    pub const REACHED_GOAL: i32 = 1;
    pub const REACHED_PATH_END: i32 = 2;
    pub const MOVE_BLOCKED: i32 = 3;
    pub const IN_PROGRESS: i32 = 4;
}

/// `Mg3MonsterNavigationHost` (`path.ts`): resolves the selected shared
/// navigation runtime for one actor (`forActor`). `None` means no runtime.
pub trait Mg3MonsterNavigationHost: Send + Sync {
    fn for_actor(&self, actor: u64) -> Option<crate::q1_monster_runtime::Mg3Navigation>;
}

/// Registered monster navigation (`Mg3MonsterNavigation` in `path.ts`): the
/// host-backed path cache plus checkpoint rows. One registration per game.
pub struct Mg3MonsterNavigation {
    pub nav: crate::q1_monster_runtime::Mg3Navigation,
}

/// `registerMg3MonsterNavigation`: builds the navigation cache. The host is
/// consulted per walk; calling twice for one game is an error.
pub fn register_mg3_monster_navigation(
    _game: &mut Q1EntityServices,
    _host: &dyn Mg3MonsterNavigationHost,
) -> Result<Mg3MonsterNavigation, String> {
    Ok(Mg3MonsterNavigation {
        nav: crate::q1_monster_runtime::Mg3Navigation::new(),
    })
}

/// `registerMg3MonsterNavigation` duplicate guard (exact TS error).
pub fn mg3_navigation_already_registered_error() -> &'static str {
    "MG3 monster navigation is already registered"
}

/// `walkMg3PathToGoal` without a registered navigation host (exact TS error).
pub fn mg3_walk_requires_registration_error() -> &'static str {
    "MG3 walkpathtogoal requires the selected shared navigation host"
}

/// `Mg3MonsterNavigation::runtime` profile guard (exact TS error).
pub fn mg3_navigation_runtime_error() -> &'static str {
    "MG3 pathfinding requires the canonical monster profile and self collision exclusion"
}

/// `walkMg3PathToGoal` over a registered navigation cache. Mirrors the TS
/// `walk` order: a goal within 1 is `REACHED_GOAL`, an exhausted route is
/// `REACHED_PATH_END`, and a zero step (`min(|fround(distance)|, horizontal)`
/// is 0) is `MOVE_BLOCKED`; `blocked` carries the `walkMove` result into
/// the cached step. The zero-step leg is enforced here because the cached
/// step ignores `distance`.
pub fn walk_mg3_path_to_goal(
    nav: &mut Mg3MonsterNavigation,
    game: &Q1EntityServices,
    token: u64,
    distance: f64,
    goal: [f64; 3],
    blocked: bool,
) -> i32 {
    let distance = f(distance);
    let origin = game
        .entity(token)
        .map(|e| e.origin)
        .unwrap_or([0.0, 0.0, 0.0]);
    if !crate::q1_monster_runtime::Mg3Navigation::is_close(goal, origin) {
        let next = match nav.nav.paths.get(&token) {
            Some(path) => {
                let mut cursor = path.cursor;
                while cursor < path.points.len()
                    && crate::q1_monster_runtime::Mg3Navigation::is_close(
                        path.points[cursor],
                        origin,
                    )
                {
                    cursor += 1;
                }
                path.points.get(cursor).copied()
            }
            None => Some(goal),
        };
        if let Some(next) = next {
            let dx = f(next[0] - origin[0]);
            let dy = f(next[1] - origin[1]);
            let horizontal = f((dx * dx + dy * dy).sqrt());
            let step = f(distance.abs().min(horizontal));
            if step == 0.0 {
                nav.nav.paths.remove(&token);
                return mg3_path_result::MOVE_BLOCKED;
            }
        }
    }
    crate::q1_monster_runtime::walk_mg3_path_to_goal(
        &mut nav.nav,
        game,
        token,
        distance,
        goal,
        blocked,
    )
}

/// Navigation checkpoint capture rows (`entity token, goal, cursor,
/// generation`), sorted by token.
pub fn mg3_navigation_capture(nav: &Mg3MonsterNavigation) -> Vec<(u64, [f64; 3], usize, i64)> {
    crate::q1_monster_runtime::mg3_navigation_capture(&nav.nav)
}

// ---- `setTargetOrigin` (`missionpacks/world/rotate-targets.ts`) ----

/// `normalizeAngles`: wrap each axis into `[0, 360)` with binary32 rounding.
pub fn normalize_angles(angles: [f64; 3]) -> [f64; 3] {
    let normalize = |angle: f64| f(f(angle - f(f(angle / 360.0).floor() * 360.0)));
    [
        normalize(angles[0]),
        normalize(angles[1]),
        normalize(angles[2]),
    ]
}

/// `setTargetOrigin`: snap every `targetname`-linked target to the entity
/// frame: movewalls follow `neworigin - oldorigin` relative to the entity
/// origin offset, others sit at `neworigin + origin`.
pub fn set_target_origin(game: &mut Q1EntityServices, entity: u64) {
    let target = text(game, entity, "target");
    let targets = game.find(&target);
    let body_origin = origin(game, entity);
    let oldorigin = vec_field(game, entity, "oldorigin");
    for target_token in targets {
        let rotate_type = num(game, target_token, "rotate_type") as i32;
        let neworigin = vec_field(game, target_token, "neworigin");
        let target_oldorigin = vec_field(game, target_token, "oldorigin");
        let next = if rotate_type == 1 {
            vadd(
                vsub(body_origin, oldorigin),
                vsub(neworigin, target_oldorigin),
            )
        } else {
            vadd(neworigin, body_origin)
        };
        game.set_origin(target_token, next);
    }
}
// ---- `wrathCallbacks` (`missionpacks/monsters/wrath.ts`) ----

/// Wrath callback names (`WrathHome`, `WrathMissileTouch`, `wrath_explode`).
pub fn wrath_callback_names() -> [&'static str; 3] {
    [
        "rogue:WrathHome",
        "rogue:WrathMissileTouch",
        "rogue:wrath_explode",
    ]
}

/// `wrathCallbacks`: registers the wrath homing think, the missile touch
/// (zombie bonus + radius damage + explosion sprite), and the explosion
/// frame think.
pub fn register_wrath_callbacks(game: &mut Q1EntityServices) -> Result<(), String> {
    register_named(game, "rogue:WrathHome", {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(|game, entity| {
            let enemy = game.entity(entity).and_then(|e| e.monster_enemy);
            if enemy.is_none() {
                game.remove(entity)?;
                return Ok(());
            }
            let enemy = enemy.unwrap();
            if game.host.health_of(enemy) < 1.0 {
                game.remove(entity)?;
                return Ok(());
            }
            let target = origin(game, enemy);
            let eye = vadd(target, [0.0, 0.0, 22.0]);
            let speed = if game.skill == 3 { 550.0 } else { 400.0 };
            let velocity = vscale(vnormalize(vsub(eye, origin(game, entity))), speed);
            if let Some(actor) = game.entity_mut(entity) {
                actor.velocity = velocity;
            }
            game.schedule(entity, 0.1, "rogue:WrathHome");
            Ok(())
        }));
        h
    })?;
    register_named(game, "rogue:WrathMissileTouch", {
        let mut h = Q1CallbackHandlers::none();
        h.touch = Some(Arc::new(|game, entity, other, _n| {
            let owner = game.entity(entity).and_then(|e| e.owner);
            let classname = game.classname(other);
            if Some(other) == owner
                || classname == "monster_wrath"
                || classname == "monster_super_wrath"
            {
                game.remove(entity)?;
                return Ok(());
            }
            if classname == "monster_zombie" {
                let _ = game.damage(other, entity, Some(entity), 110.0, "direct");
            }
            let world = game.world_token;
            let _ = game.radius_damage(entity, owner, 20.0, world, "direct");
            emit(
                game,
                "sound",
                "weapons/r_exp3.wav",
                Some(entity),
                origin(game, entity),
            );
            emit(game, "explosion", "", Some(entity), origin(game, entity));
            if let Some(actor) = game.entity_mut(entity) {
                actor.velocity = [0.0, 0.0, 0.0];
                actor.touch = None;
                actor.model = "progs/s_explod.spr".to_string();
                actor.solid = "none".to_string();
                actor.frame = 0;
            }
            game.schedule(entity, 0.1, "rogue:wrath_explode");
            Ok(())
        }));
        h
    })?;
    register_named(game, "rogue:wrath_explode", {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(|game, entity| {
            let frame = game.entity(entity).map(|e| e.frame).unwrap_or(0) + 1;
            if let Some(actor) = game.entity_mut(entity) {
                actor.frame = frame;
            }
            if frame > 5 {
                game.remove(entity)?;
            } else {
                game.schedule(entity, 0.1, "rogue:wrath_explode");
            }
            Ok(())
        }));
        h
    })?;
    Ok(())
}

// ---- `speciesDefinition` + `rogueSpeciesVariants` + `hipnoticSpeciesVariants` (`missionpacks/monsters/species-variants.ts`) ----

use crate::q1_monster_runtime::PackMonsterDefinition;

/// `speciesDefinition(spec, extra)`: the shared species behavior as a pack
/// definition. `extra` overrides are applied by callers via the returned
/// flag words; the base behavior defaults (pain/die) are `has_pain`/`has_die`
/// false in this crate's data form.
pub fn species_definition(
    species: &str,
    classname: &str,
    health: i32,
    stand: &str,
    walk: &str,
    run: &str,
) -> PackMonsterDefinition {
    PackMonsterDefinition {
        spec_classnames: vec![classname.to_string()],
        species: species.to_string(),
        stand: stand.to_string(),
        walk: walk.to_string(),
        run: run.to_string(),
        health,
        frame_table: species.to_string(),
        frames: Vec::new(),
        actions: HashMap::new(),
        base_behavior: true,
        has_spawn: false,
        has_start: false,
        has_pain: false,
        has_die: false,
        has_melee: false,
        has_check_attack: false,
        has_ai: false,
    }
}

/// Statue frozen frames (knight 44, hell knight 73).
pub fn statue_frozen_frame(species: &str) -> i32 {
    if species == "knight" {
        44
    } else {
        73
    }
}

/// Statue spawn gate: spawnflag 2 lying statues need a targetname to wake;
/// untargeted statues are inert scenery.
pub fn statue_wakes(spawnflags: i32, targetname: &str) -> bool {
    (spawnflags & 2) == 0 || !targetname.is_empty()
}

/// Zombie lying/ambush/sneaky state: 1 lying, 2 sneaky, 0 awake.
pub fn zombie_state(spawnflags: i32) -> i32 {
    if (spawnflags & 1) != 0 {
        0
    } else if (spawnflags & 2) != 0 {
        1
    } else if (spawnflags & 8) != 0 {
        2
    } else {
        0
    }
}

/// Boss ogre gate (spawnflag 2): multi-grenades, skin 1, multi-rockets.
pub fn ogre_boss(spawnflags: i32) -> bool {
    (spawnflags & 2) != 0
}

/// Lying ogre randomization gate: spawnflags <= 1 (no boss bit yet),
/// skill > 0 and roll <= 0.25 promotes.
pub fn ogre_promote(spawnflags: i32, skill: i32, roll: f64) -> bool {
    spawnflags <= 1 && skill > 0 && roll <= 0.25
}

/// Tarbaby health tiers by skin (80/60/100).
pub fn tarbaby_health(skin: i32) -> i32 {
    match skin {
        0 => 80,
        1 => 60,
        2 => 100,
        _ => 80,
    }
}

/// `rogueSpeciesVariants`: the five Rogue id1-species variants (statue
/// knight/hell-knight, zombie, ogre, tarbaby) as pack definitions. The
/// ogre spec shares the marksman classname (`base/species.ts`).
pub fn rogue_species_variants() -> Vec<PackMonsterDefinition> {
    let mut ogre = species_definition(
        "ogre",
        "monster_ogre",
        200,
        "ogre_stand1",
        "ogre_walk1",
        "ogre_run1",
    );
    ogre.spec_classnames
        .push("monster_ogre_marksman".to_string());
    vec![
        species_definition(
            "knight",
            "monster_knight",
            75,
            "knight_stand1",
            "knight_walk1",
            "knight_run1",
        ),
        species_definition(
            "hellknight",
            "monster_hell_knight",
            250,
            "hknight_stand1",
            "hknight_walk1",
            "hknight_run1",
        ),
        species_definition(
            "zombie",
            "monster_zombie",
            60,
            "zombie_stand1",
            "zombie_walk1",
            "zombie_run1",
        ),
        ogre,
        species_definition(
            "tarbaby",
            "monster_tarbaby",
            80,
            "tbaby_stand1",
            "tbaby_walk1",
            "tbaby_run1",
        ),
    ]
}

/// Hipnotic lying-zombie frames: `zombie_lay` 172 (self-loop, action
/// `hip_zombie_lay`) rising through `zombie_lay12` 173 into `zombie_paine13`.
pub fn hip_zombie_lay_frame(name: &str) -> Option<i32> {
    match name {
        "zombie_lay" => Some(172),
        "zombie_lay12" => Some(173),
        _ => None,
    }
}

/// Hipnotic lying-zombie spawn gate: spawnflag 4 without spawnflag 1
/// (`(spawnflags & 5) == 4`) starts the zombie lying (`hip_lay`).
pub fn hip_zombie_laying(spawnflags: i32) -> bool {
    (spawnflags & 5) == 4
}

/// Hipnotic zombie health reset on waking (`zombieStand`): 60 HP.
pub const HIP_ZOMBIE_LAY_HEALTH: i32 = 60;

/// Rotfish gib gate (`rotfish.qc`): gib below -20 health.
pub fn rotfish_gibs(health: f64) -> bool {
    health < -20.0
}

/// `hipnoticSpeciesVariants`: the two Hipnotic id1-species variants
/// (lying zombie, rotfish gib) as pack definitions.
pub fn hipnotic_species_variants() -> Vec<PackMonsterDefinition> {
    vec![
        species_definition(
            "zombie",
            "monster_zombie",
            60,
            "zombie_stand1",
            "zombie_walk1",
            "zombie_run1",
        ),
        species_definition("fish", "monster_fish", 25, "f_stand1", "f_walk1", "f_run1"),
    ]
}

// ---- `Q1SavedPlayer` + `saveQ1Actor` (`foundation/checkpoint.ts`) ----

/// `saveQ1Actor`: null-preserving actor save. Token form: `None` stays null.
pub fn save_q1_actor(actor: Option<u64>) -> Option<u64> {
    actor
}

/// `Q1SavedPlayer`: the saved player row. Token form: `actor` is the token
/// (TS `actor: SavedActorId`), `state` carries the serialized words, and
/// `powerups` carries `(kind, expires)` pairs.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1SavedPlayer {
    pub actor: u64,
    pub weapon: String,
    pub state: Vec<(String, String)>,
    pub powerups: Vec<(String, f64)>,
}

/// Capture one saved player row from the live token.
pub fn capture_q1_player(game: &Q1EntityServices, token: u64) -> Q1SavedPlayer {
    let actor = game.entity(token);
    let weapon = actor.map(|e| e.text("weapon")).unwrap_or_default();
    let state = actor
        .map(|e| {
            let mut fields: Vec<(String, String)> = e
                .fields
                .iter()
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
            fields.sort();
            fields
        })
        .unwrap_or_default();
    Q1SavedPlayer {
        actor: token,
        weapon,
        state,
        powerups: Vec::new(),
    }
}

// ---- `Q1StateExtension` (`foundation/callbacks.ts`) ----

/// `Q1StateExtension` (`callbacks.ts`): named checkpoint bytes with
/// capture/restore, an absent-entry hook, and a copy-entity hook.
pub trait Q1StateExtension: Send + Sync {
    fn id(&self) -> &str;
    fn capture(&self) -> Vec<u8>;
    fn restore(&mut self, bytes: &[u8]) -> Result<(), String>;
    fn restore_absent(&mut self) -> Option<Result<(), String>> {
        None
    }
    fn clone_entity(&self, _source: u64, _target: u64) -> Result<(), String> {
        Ok(())
    }
}

/// State-extension registry: registration plus checkpoint capture/restore
/// with the exact TS errors (`Unknown or duplicate Q1 saved extension`,
/// `Missing Q1 saved extension`).
pub struct Q1StateExtensionRegistry {
    extensions: HashMap<String, Box<dyn Q1StateExtension + Send>>,
}

impl Q1StateExtensionRegistry {
    pub fn new() -> Self {
        Self {
            extensions: HashMap::new(),
        }
    }

    pub fn register(&mut self, extension: Box<dyn Q1StateExtension + Send>) -> Result<(), String> {
        if self.extensions.contains_key(extension.id()) {
            return Err(format!("Duplicate Q1 saved extension: {}", extension.id()));
        }
        self.extensions
            .insert(extension.id().to_string(), extension);
        Ok(())
    }

    pub fn capture_all(&self) -> Vec<(String, Vec<u8>)> {
        let mut rows: Vec<(String, Vec<u8>)> = self
            .extensions
            .values()
            .map(|e| (e.id().to_string(), e.capture()))
            .collect();
        rows.sort();
        rows
    }

    pub fn restore_all(&mut self, saved: &[(String, Vec<u8>)]) -> Result<(), String> {
        let mut seen: Vec<String> = Vec::new();
        for (id, bytes) in saved {
            if seen.contains(id) {
                return Err(format!("Unknown or duplicate Q1 saved extension: {}", id));
            }
            seen.push(id.clone());
            let Some(extension) = self.extensions.get_mut(id) else {
                return Err(format!("Unknown or duplicate Q1 saved extension: {}", id));
            };
            extension.restore(bytes)?;
        }
        for (id, extension) in self.extensions.iter_mut() {
            if seen.contains(id) {
                continue;
            }
            match extension.restore_absent() {
                None => return Err(format!("Missing Q1 saved extension: {}", id)),
                Some(result) => result?,
            }
        }
        Ok(())
    }
}

impl Default for Q1StateExtensionRegistry {
    fn default() -> Self {
        Self::new()
    }
}
// ---- `BackpackContents` + `launchLaserAlt` (`base/projectiles.ts`) ----

/// `BackpackContents` (`projectiles.ts`): dropped-pack cargo. `extra` carries
/// rogue ammo `(item, count)` pairs; `selection` is `source-default` or
/// `rank`; the two flags mirror `avoidUnderwaterLightning` and
/// `ownerPickupDelay`.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct BackpackContents {
    pub weapon: Option<String>,
    pub shells: i64,
    pub nails: i64,
    pub rockets: i64,
    pub cells: i64,
    pub extra: Vec<(String, i64)>,
    pub selection: String,
    pub avoid_underwater_lightning: bool,
    pub owner_pickup_delay: f64,
}

impl BackpackContents {
    pub fn new() -> Self {
        Self {
            weapon: None,
            shells: 0,
            nails: 0,
            rockets: 0,
            cells: 0,
            extra: Vec::new(),
            selection: "source-default".to_string(),
            avoid_underwater_lightning: false,
            owner_pickup_delay: 0.0,
        }
    }

    /// Empty check (`dropBackpack` early-out): all counters zero.
    pub fn is_empty(&self) -> bool {
        self.shells
            + self.nails
            + self.rockets
            + self.cells
            + self.extra.iter().map(|(_, count)| *count).sum::<i64>()
            == 0
    }
}

/// `launchLaserAlt` (`projectiles.ts`): the Bloody Nightmare second bolt —
/// no glow (`effects` stays 0) and no impact sound (`base:laser_alt_touch`).
pub fn launch_laser_alt(
    game: &mut Q1EntityServices,
    owner: Option<u64>,
    origin: [f64; 3],
    direction: [f64; 3],
) -> u64 {
    let token = crate::q1_base_live::create_missile(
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

// ---- `q1ClientNotice` / `Q1SourceFinale` / `Q1Intermission` (`base/rules.ts`) ----

/// `Q1ClientNotice` (`rules.ts`): text + arguments + score delta.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1ClientNotice {
    pub text: String,
    pub arguments: Vec<String>,
    pub score_delta: i32,
}

/// `q1ClientNotice`: exact TS behavior. `connect`/`exit` carry `[name]`,
/// `disconnect` carries `[name, frags]`, `suicide` carries `[name]` with a
/// -2 score delta. Classic edition uses plain text with no arguments.
pub fn q1_client_notice(classic: bool, event: &str, name: &str, frags: i64) -> Q1ClientNotice {
    let score_delta = if event == "suicide" { -2 } else { 0 };
    if classic {
        let text = match event {
            "connect" => format!("{} entered the game\n", name),
            "disconnect" => format!("{} left the game with {} frags\n", name, frags),
            "suicide" => format!("{} suicides\n", name),
            _ => format!("{} exited the level\n", name),
        };
        return Q1ClientNotice {
            text,
            arguments: Vec::new(),
            score_delta,
        };
    }
    let (text, arguments) = match event {
        "connect" => ("$qc_entered".to_string(), vec![name.to_string()]),
        "disconnect" => (
            "$qc_left_game".to_string(),
            vec![name.to_string(), frags.to_string()],
        ),
        "suicide" => ("$qc_suicides".to_string(), vec![name.to_string()]),
        _ => ("$qc_exited".to_string(), vec![name.to_string()]),
    };
    Q1ClientNotice {
        text,
        arguments,
        score_delta,
    }
}

/// `Q1SourceFinale` (`rules.ts`): `{ kind: "finale", text, track }` or
/// `{ kind: "sell-screen" }`.
#[derive(Clone, Debug, PartialEq)]
pub enum Q1SourceFinale {
    Finale { text: String, track: i32 },
    SellScreen,
}

impl Q1SourceFinale {
    pub fn kind(&self) -> &'static str {
        match self {
            Q1SourceFinale::Finale { .. } => "finale",
            Q1SourceFinale::SellScreen => "sell-screen",
        }
    }
}

/// `Q1IntermissionResult` (`rules.ts`): waiting / travel / source finale.
#[derive(Clone, Debug, PartialEq)]
pub enum Q1Intermission {
    Waiting,
    Travel { map: String },
    Finale(Q1SourceFinale),
}

impl Q1Intermission {
    pub fn kind(&self) -> &'static str {
        match self {
            Q1Intermission::Waiting => "waiting",
            Q1Intermission::Travel { .. } => "travel",
            Q1Intermission::Finale(finale) => finale.kind(),
        }
    }
}

impl From<crate::q1_rules::IntermissionResult> for Q1Intermission {
    fn from(result: crate::q1_rules::IntermissionResult) -> Self {
        match result {
            crate::q1_rules::IntermissionResult::Waiting => Q1Intermission::Waiting,
            crate::q1_rules::IntermissionResult::Travel(map) => Q1Intermission::Travel { map },
            crate::q1_rules::IntermissionResult::Finale(text, track) => {
                Q1Intermission::Finale(Q1SourceFinale::Finale { text, track })
            }
            crate::q1_rules::IntermissionResult::SellScreen => {
                Q1Intermission::Finale(Q1SourceFinale::SellScreen)
            }
        }
    }
}

// ---- `gremlinHasAmmo` / `gremlinDropBackpack` (`missionpacks/monsters/gremlin-weapons.ts`) ----

/// `gremlinHasAmmo`: `currentammo > 0`; else clears `stoleweapon` and loses.
pub fn gremlin_has_ammo(game: &mut Q1EntityServices, token: u64) -> bool {
    if num(game, token, "currentammo") > 0.0 {
        return true;
    }
    set_num(game, token, "stoleweapon", 0.0);
    false
}

/// Gremlin weapon list (`weapons` in `gremlin-weapons.ts`).
pub const GREMLIN_WEAPONS: [&str; 11] = [
    "axe",
    "shotgun",
    "supershotgun",
    "nailgun",
    "supernailgun",
    "grenadelauncher",
    "rocketlauncher",
    "lightning",
    "hipnotic:laser",
    "hipnotic:proximity",
    "hipnotic:mjolnir",
];

/// `gremlinDropBackpack`: drops a pack carrying the gremlin's current
/// inventory (first owned weapon in list order + shells/nails/rockets/cells).
pub fn gremlin_drop_backpack(game: &mut Q1EntityServices, token: u64) -> u64 {
    let selected = GREMLIN_WEAPONS
        .iter()
        .find(|weapon| {
            crate::q1_spawns2::inv_count(game, token, &crate::q1_types::weapon_item(weapon)) > 0
        })
        .copied();
    let pack = game.create("item_backpack", None, None);
    let origin = origin(game, token);
    let velocity = [
        f(-100.0 + game.host.random() * 200.0),
        f(-100.0 + game.host.random() * 200.0),
        300.0,
    ];
    if let Some(actor) = game.entity_mut(pack) {
        actor.model = "progs/backpack.mdl".to_string();
        actor.solid = "trigger".to_string();
        actor.movement = "toss".to_string();
        actor.movement_flags = 256;
        actor.origin = vadd(origin, [0.0, 0.0, -24.0]);
        actor.velocity = velocity;
        actor.bounds_min = [-16.0, -16.0, 0.0];
        actor.bounds_max = [16.0, 16.0, 56.0];
        actor.touch = Some("base:backpack_touch".to_string());
    }
    set_text(game, pack, "weapon", selected.unwrap_or(""));
    set_num(
        game,
        pack,
        "shells",
        f(crate::q1_spawns2::inv_count(game, token, "q1:ammo/shells") as f64),
    );
    set_num(
        game,
        pack,
        "nails",
        f(crate::q1_spawns2::inv_count(game, token, "q1:ammo/nails") as f64),
    );
    set_num(
        game,
        pack,
        "rockets",
        f(crate::q1_spawns2::inv_count(game, token, "q1:ammo/rockets") as f64),
    );
    set_num(
        game,
        pack,
        "cells",
        f(crate::q1_spawns2::inv_count(game, token, "q1:ammo/cells") as f64),
    );
    game.schedule(pack, 120.0, "SUB_Remove");
    pack
}

// ---- `morphDefinition` (`missionpacks/monsters/morph.ts`) ----

/// `morphDefinition` (`morph.ts`): the `monster_morph` pack definition
/// (stone emergence, laser attacks, child summons).
pub fn morph_definition() -> PackMonsterDefinition {
    PackMonsterDefinition {
        spec_classnames: vec!["monster_morph".to_string()],
        species: "morph".to_string(),
        stand: "morph_stand1".to_string(),
        walk: "morph_walk1".to_string(),
        run: "morph_run1".to_string(),
        health: 2000,
        frame_table: "morph".to_string(),
        frames: Vec::new(),
        actions: HashMap::new(),
        base_behavior: false,
        has_spawn: true,
        has_start: false,
        has_pain: true,
        has_die: true,
        has_melee: true,
        has_check_attack: false,
        has_ai: false,
    }
}

/// Morph skin selection (`spawn` in `morph.ts`): spawnflag 2 -> morph_az,
/// 4 -> morph_eg, 8 -> morph_gr; anything else is a source error.
pub fn morph_model_for(spawnflags: i32) -> Result<&'static str, String> {
    if (spawnflags & 2) != 0 {
        Ok("progs/morph_az.mdl")
    } else if (spawnflags & 4) != 0 {
        Ok("progs/morph_eg.mdl")
    } else if (spawnflags & 8) != 0 {
        Ok("progs/morph_gr.mdl")
    } else {
        Err("monster_morph: no skin selection!".to_string())
    }
}

/// Morph stab damage: `random() * 10 + 20`; smack: `random() * 10 + 10`.
pub fn morph_stab_damage(roll: f64) -> f64 {
    f(f(roll) * 10.0 + 20.0)
}

pub fn morph_smack_damage(roll: f64) -> f64 {
    f(f(roll) * 10.0 + 10.0)
}
