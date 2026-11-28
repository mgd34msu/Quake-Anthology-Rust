// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 Rogue teamplay (CTF) kernels + live layer of
//! `src/content/q1/missionpacks/world/rogue-teams.ts`.
//!
//! The pure core (team names, legality, assignment, flag tables) is above;
//! the live layer below ports the TS `RogueTeams` constructor and host-loop
//! methods (`playerSpawned`, `frame`, `selectSpawn`, `impulse`, `suicide`,
//! `team`, `confirmedDamage`, `playerDied`, `dropCarriedFlag`) plus the
//! `rogue:flag_place` / `rogue:flag_think` / `rogue:flag_touch` /
//! `rogue:flagbase_touch` named handlers and the flag / `func_ctf_wall` /
//! `trigger_teleport` spawn gates, following `q1_missionpack_world_live` and
//! `q1_addon_ctf_live`: decisions are free functions over actor fields and
//! host emits, named/spawn closures stay stateless with default hooks.
//!
//! Host-bound seams (TS `Q1EntityServices` parts without a token home):
//! `game.host.bodies` maps to actor origin/angles/bounds, `game.host.trace`
//! maps to [`Q1EntityServices::trace`], `game.host.inventory` maps to the
//! `q1_spawns2` `inv:` ledger, `game.host.players()` maps to actors passing
//! `host.is_player`, and `game.message` `center`/`args` ride the `message`
//! emit `detail` (`text` bare, or `text|arg,arg` when args are present).
//! `game.host.actors.onRelease` has no host home (state entities are world
//! actors; removal is the orchestrator's), `game.makeVectors` reuses
//! `q1_addon_ctf_live::basis_q1`, and the `rogue:teams` damage gates already
//! live in `q1_combat` and are not re-registered here.
//!
//! `trigger_teleport` delegation to the base teleport spawn has no
//! callable-token home: the registered spawn removes the gated teleport
//! and passes the rest through (the orchestrator runs the base spawn for
//! survivors).

/// Team display name: 5 Red, 14 Blue, 1 Grey, else UNKNOWN.
pub fn team_name(team: i32) -> &'static str {
    match team {
        5 => "Red",
        14 => "Blue",
        1 => "Grey",
        _ => "UNKNOWN",
    }
}

/// CTF modes: 4, 5, 6.
pub fn is_ctf(mode: i32) -> bool {
    (4..=6).contains(&mode)
}

/// Team legality: below 4 any positive; CTF 5/14 (and Grey in mode 6); above 6 anything.
pub fn team_legal(mode: i32, team: i32) -> bool {
    if mode < 4 {
        team > 0
    } else if is_ctf(mode) {
        team == 5 || team == 14 || (mode == 6 && team == 1)
    } else {
        true
    }
}

/// Initial assignment pick (before Grey demotion).
pub fn assign_team(red: i32, blue: i32, random: f64) -> (i32, i32) {
    let mut team = 5;
    let mut count = red;
    if blue < count || (blue == count && random < 0.5) {
        team = 14;
        count = blue;
    }
    (team, count)
}

/// Grey demotion in mode 6: `grey * 2 < count` -> Grey.
pub fn grey_demote(mode: i32, grey: i32, count: i32, team: i32) -> i32 {
    if mode == 6 && grey * 2 < count {
        1
    } else {
        team
    }
}

/// Suicide gate: more than 3 previous suicides refuses.
pub fn suicide_allowed(count: i32) -> bool {
    count <= 3
}

/// Flag spawn table: (classname, team, skin).
pub const FLAG_SPAWNS: &[(&str, i32, i32)] = &[
    ("item_flag_team1", 5, 0),
    ("item_flag_team2", 14, 1),
    ("item_flag", 0, 2),
];

/// Flag base classname per team.
pub fn flag_base(team: i32) -> &'static str {
    match team {
        0 => "item_flagbase",
        5 => "item_flagbase_team1",
        _ => "item_flagbase_team2",
    }
}

/// Flag trigger bounds (min/max).
pub const FLAG_BOUNDS: ([f64; 3], [f64; 3]) = ([-16.0, -16.0, 0.0], [16.0, 16.0, 74.0]);
/// Flag think delay (0.1) and place delay (0.2).
pub const FLAG_THINK_DELAY: f64 = 0.1;
pub const FLAG_PLACE_DELAY: f64 = 0.2;
/// Spawn timer init (-10).
pub const SPAWN_TIMER_INIT: f64 = -10.0;
/// Flag-capture flag bit granted on assignment.
pub const ASSIGN_FLAG_BITS: i32 = 4;

/// Signed-byte travel decode: `(byte << 24) >> 24`.
pub fn team_byte(byte: u8) -> i32 {
    ((byte as u32) << 24) as i32 >> 24
}

// ---- live layer (`world/rogue-teams.ts`) ----

use std::sync::Arc;

use crate::q1_addon_ctf_live::basis_q1;
use crate::q1_callbacks::Q1CallbackHandlers;
use crate::q1_combat::world_teamplay;
use crate::q1_entity::f;
use crate::q1_entity_services::{Q1EntityServices, Q1HostEvent};
use crate::q1_extensions::PlayerExtension;
use crate::q1_spawns2::{inv_count, inv_give};

/// Live hooks (TS `MissionpackWorldHooks` team subset: `gamecfg`,
/// `teamColor`, `setTeamColor`, `addFrags`, `frags`, `disconnect`,
/// `playerFrame`, `playerName`). A missing hook where TS throws returns
/// the matching `Err`.
#[derive(Clone, Debug, Default)]
pub struct RogueTeamsHooks {
    pub gamecfg: i32,
    pub team_color: Option<fn(&Q1EntityServices, u64) -> i32>,
    pub set_team_color: Option<fn(&mut Q1EntityServices, u64, i32)>,
    pub add_frags: Option<fn(&mut Q1EntityServices, u64, i32)>,
    pub player_name: Option<fn(&Q1EntityServices, u64) -> String>,
    pub disconnect: Option<fn(&mut Q1EntityServices, u64)>,
    pub frags: Option<fn(&Q1EntityServices, u64) -> i32>,
    pub player_frame: Option<fn(&Q1EntityServices, u64) -> i32>,
}

fn emit(game: &Q1EntityServices, kind: &str, detail: &str, token: Option<u64>, at: [f64; 3]) {
    game.host.emit(&Q1HostEvent {
        kind: kind.to_string(),
        detail: detail.to_string(),
        token,
        at,
    });
}

fn number(game: &Q1EntityServices, token: u64, key: &str) -> f64 {
    game.entity(token).map(|e| e.number(key)).unwrap_or(0.0)
}

fn set_number(game: &mut Q1EntityServices, token: u64, key: &str, value: f64) {
    if let Some(actor) = game.entity_mut(token) {
        actor.fields.insert(key.to_string(), f(value).to_string());
    }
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
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}

/// `game.options.teamplay` (`q1_combat::world_teamplay`).
pub fn rogue_mode(game: &Q1EntityServices) -> i32 {
    world_teamplay(game)
}

/// `RogueTeams.ctf`: `teamplay` 4, 5 or 6 (see [`is_ctf`]).
pub fn rogue_ctf(game: &Q1EntityServices) -> bool {
    is_ctf(rogue_mode(game))
}

/// `game.host.players()`: actors passing `host.is_player`, token list.
pub fn rogue_players(game: &Q1EntityServices) -> Vec<u64> {
    game.entities
        .iter()
        .filter(|e| game.host.is_player(e.token))
        .map(|e| e.token)
        .collect()
}

/// `RogueTeams.message`: `center`/`args` ride the emit `detail` (no host home).
pub fn rogue_message(game: &Q1EntityServices, actor: u64, text: &str, center: bool, args: &[&str]) {
    let _ = center;
    let detail = if args.is_empty() {
        text.to_string()
    } else {
        format!("{}|{}", text, args.join(","))
    };
    let at = game
        .entity(actor)
        .map(|e| e.origin)
        .unwrap_or([0.0, 0.0, 0.0]);
    emit(game, "message", &detail, Some(actor), at);
}

/// `RogueTeams.broadcast`.
pub fn rogue_broadcast(game: &Q1EntityServices, text: &str) {
    for player in rogue_players(game) {
        rogue_message(game, player, text, false, &[]);
    }
}

/// `RogueTeams.sound`: the resolve-owned + channel/attenuation ride the emit.
pub fn rogue_sound(game: &Q1EntityServices, token: u64, path: &str, global: bool) {
    let _ = global;
    let at = game
        .entity(token)
        .map(|e| e.origin)
        .unwrap_or([0.0, 0.0, 0.0]);
    emit(game, "sound", path, Some(token), at);
}

/// `RogueTeams.color`: shared player color, 0 below teamplay, else the hook.
pub fn rogue_team_color(
    game: &Q1EntityServices,
    hooks: &RogueTeamsHooks,
    actor: u64,
) -> Result<i32, String> {
    match hooks.team_color {
        None => {
            if rogue_mode(game) <= 0 {
                Ok(0)
            } else {
                Err("Rogue teamplay requires shared player colors".to_string())
            }
        }
        Some(hook) => Ok(hook(game, actor)),
    }
}

/// `RogueTeams.state`: find-or-create the `rogue_team_state` actor.
///
/// TS caches this in a `states` map; the Rust rescan mirrors the cache-miss
/// scan for a saved state entity.
pub fn rogue_team_state(
    game: &mut Q1EntityServices,
    hooks: &RogueTeamsHooks,
    actor: u64,
) -> Result<u64, String> {
    let found = game
        .entities
        .iter()
        .find(|e| e.classname == "rogue_team_state" && e.owner == Some(actor))
        .map(|e| e.token);
    if let Some(found) = found {
        return Ok(found);
    }
    let state = game.create("rogue_team_state", None, None);
    if let Some(entity) = game.entity_mut(state) {
        entity.owner = Some(actor);
    }
    // TS ternary: CTF without gamecfg bit 8 is unassigned (-1) and never
    // calls `color`, so a missing color hook only errors outside that case.
    let mode = rogue_mode(game);
    let steam = if is_ctf(mode) && (hooks.gamecfg & GAMECFG_TEAM_BIT) == 0 {
        -1
    } else {
        rogue_team_color(game, hooks, actor)?
    };
    set_number(game, state, "steam", steam as f64);
    Ok(state)
}

/// `RogueTeams.team`: saved team or 0 for null/non-players.
pub fn rogue_team(
    game: &mut Q1EntityServices,
    hooks: &RogueTeamsHooks,
    actor: Option<u64>,
) -> Result<i32, String> {
    let Some(actor) = actor else {
        return Ok(0);
    };
    if !game.host.is_player(actor) {
        return Ok(0);
    }
    let state = rogue_team_state(game, hooks, actor)?;
    Ok(number(game, state, "steam") as i32)
}

/// `RogueTeams.setColor`.
pub fn rogue_set_color(
    game: &mut Q1EntityServices,
    hooks: &RogueTeamsHooks,
    actor: u64,
    team: i32,
) -> Result<(), String> {
    match hooks.set_team_color {
        None => Err("Rogue CTF requires shared color mutation".to_string()),
        Some(hook) => {
            hook(game, actor, team);
            Ok(())
        }
    }
}

/// `RogueTeams.score`.
pub fn rogue_score(
    game: &mut Q1EntityServices,
    hooks: &RogueTeamsHooks,
    actor: u64,
    delta: i32,
) -> Result<(), String> {
    match hooks.add_frags {
        None => Err("Rogue CTF requires shared score authority".to_string()),
        Some(hook) => {
            hook(game, actor, delta);
            Ok(())
        }
    }
}

/// `RogueTeams.name`.
pub fn rogue_player_name(
    game: &Q1EntityServices,
    hooks: &RogueTeamsHooks,
    actor: u64,
) -> Result<String, String> {
    match hooks.player_name {
        None => Err("Rogue CTF requires player names".to_string()),
        Some(hook) => Ok(hook(game, actor)),
    }
}

/// `RogueTeams.suicide`: refuses the fifth suicide of a connection.
pub fn rogue_suicide(
    game: &mut Q1EntityServices,
    hooks: &RogueTeamsHooks,
    actor: u64,
) -> Result<bool, String> {
    let state = rogue_team_state(game, hooks, actor)?;
    if number(game, state, "suicide_count") > 3.0 {
        rogue_message(game, actor, "$qc_suicided_too_much", false, &[]);
        return Ok(false);
    }
    let count = number(game, state, "suicide_count");
    set_number(game, state, "suicide_count", f(count + 1.0));
    Ok(true)
}

/// `RogueTeams.legal` (see [`team_legal`]).
pub fn rogue_legal(game: &Q1EntityServices, team: i32) -> bool {
    team_legal(rogue_mode(game), team)
}

/// `RogueTeams.assign`: smallest team (coin flip on ties), Grey in mode 6.
pub fn rogue_assign(
    game: &mut Q1EntityServices,
    hooks: &RogueTeamsHooks,
    actor: u64,
    state: u64,
) -> Result<(), String> {
    let (mut red, mut blue, mut grey) = (0i32, 0i32, 0i32);
    for player in rogue_players(game) {
        if player == actor {
            continue;
        }
        match rogue_team(game, hooks, Some(player))? {
            5 => red += 1,
            14 => blue += 1,
            1 => grey += 1,
            _ => {}
        }
    }
    let (team, count) = assign_team(red, blue, game.host.random());
    let team = grey_demote(rogue_mode(game), grey, count, team);
    set_number(game, state, "steam", team as f64);
    let flags = number(game, state, "ctf_flags") as i32;
    set_number(game, state, "ctf_flags", (flags | ASSIGN_FLAG_BITS) as f64);
    rogue_message(
        game,
        actor,
        &format!("You have been assigned to the {} team.\n", team_name(team)),
        false,
        &[],
    );
    rogue_set_color(game, hooks, actor, team)
}

/// `RogueTeams.playerSpawned`.
pub fn rogue_player_spawned(
    game: &mut Q1EntityServices,
    hooks: &RogueTeamsHooks,
    actor: u64,
) -> Result<(), String> {
    let state = rogue_team_state(game, hooks, actor)?;
    // TeamSetSkin: the CTF player model uses its second skin in deathmatch.
    let skin = if game.deathmatch != 0 && rogue_mode(game) >= 4 {
        1
    } else {
        0
    };
    if let Some(player) = game.entity_mut(actor) {
        player.skin = skin;
    }
    for timer in [
        "ctf_lasthurtcarrier",
        "ctf_lastreturnedflag",
        "ctf_lastfraggedcarrier",
        "ctf_flagsince",
    ] {
        set_number(game, state, timer, SPAWN_TIMER_INIT);
    }
    if number(game, state, "steam") >= 0.0 || rogue_mode(game) < 4 {
        let color = rogue_team_color(game, hooks, actor)?;
        if rogue_legal(game, color) {
            set_number(game, state, "steam", color as f64);
            return Ok(());
        }
    }
    rogue_assign(game, hooks, actor, state)
}

/// `RogueTeams.frame`: team color enforcement (`afterPhysics`).
pub fn rogue_frame(
    game: &mut Q1EntityServices,
    hooks: &RogueTeamsHooks,
    actor: u64,
) -> Result<(), String> {
    let state = rogue_team_state(game, hooks, actor)?;
    let color = rogue_team_color(game, hooks, actor)?;
    rogue_check_update(game, hooks)?;
    if game.deathmatch == 0 || rogue_mode(game) < 4 {
        set_number(game, state, "steam", color as f64);
        return Ok(());
    }
    if (number(game, state, "ctf_flags") as i32 & 4) != 0 {
        let flags = number(game, state, "ctf_flags") as i32;
        set_number(game, state, "ctf_flags", (flags & !4) as f64);
        let steam = number(game, state, "steam") as i32;
        return rogue_set_color(game, hooks, actor, steam);
    }
    if !rogue_legal(game, color) && color == number(game, state, "steam") as i32 {
        set_number(game, state, "steam", -1.0);
    }
    if color == number(game, state, "steam") as i32 {
        return Ok(());
    }
    let previous = number(game, state, "steam") as i32;
    let changes = (hooks.gamecfg & GAMECFG_CHANGES_BIT) != 0;
    if previous >= 0 && rogue_legal(game, previous) && !changes {
        if number(game, state, "suicide_count") > 3.0 {
            rogue_message(game, actor, "$qc_color_games", false, &[]);
            let Some(disconnect) = hooks.disconnect else {
                return Err("Rogue team enforcement requires shared disconnect".to_string());
            };
            disconnect(game, actor);
            let name = rogue_player_name(game, hooks, actor)?;
            rogue_broadcast(game, &format!("{} has bad color sense\n", name));
            return Ok(());
        }
        if number(game, state, "ctf_killed") != 1.0 {
            set_number(game, state, "ctf_killed", 2.0);
        }
        game.damage(actor, actor, Some(actor), 1000.0, "direct")?;
        let suicides = number(game, state, "suicide_count");
        set_number(game, state, "suicide_count", f(suicides + 1.0));
        rogue_message(game, actor, "$qc_cannot_change_teams", false, &[]);
        return rogue_set_color(game, hooks, actor, previous);
    }
    if previous >= 0 && !rogue_legal(game, previous) {
        set_number(game, state, "steam", -50.0);
    }
    if number(game, state, "steam") > 0.0 {
        if number(game, state, "ctf_killed") != 1.0 {
            set_number(game, state, "ctf_killed", 2.0);
        }
        game.damage(actor, actor, Some(actor), 1000.0, "direct")?;
    }
    let Some(frags) = hooks.frags else {
        return Err("Rogue team changes require shared scores".to_string());
    };
    let delta = -frags(game, actor);
    rogue_score(game, hooks, actor, delta)?;
    rogue_player_spawned(game, hooks, actor)
}

/// `RogueTeams.checkUpdate`: every 120s in teamplay deathmatch, broadcast
/// the leading / tied team scores.
pub fn rogue_check_update(
    game: &mut Q1EntityServices,
    hooks: &RogueTeamsHooks,
) -> Result<(), String> {
    let Some(world) = game.world_token else {
        return Ok(());
    };
    if number(game, world, "rogue:nextteamupdtime") > game.time
        || rogue_mode(game) < 1
        || game.deathmatch == 0
    {
        return Ok(());
    }
    set_number(game, world, "rogue:nextteamupdtime", game.time + 120.0);
    if !rogue_ctf(game) {
        return Ok(());
    }
    let Some(frags) = hooks.frags else {
        return Err("Rogue score update requires shared frags".to_string());
    };
    let (mut red, mut blue, mut grey) = (0i32, 0i32, 0i32);
    for player in rogue_players(game) {
        let team = rogue_team(game, hooks, Some(player))?;
        let score = frags(game, player);
        match team {
            5 => red += score,
            14 => blue += score,
            1 => grey += score,
            _ => {}
        }
    }
    let mut scores: Vec<(i32, i32)> = if rogue_mode(game) == 6 {
        vec![(5, red), (14, blue), (1, grey)]
    } else {
        vec![(5, red), (14, blue)]
    };
    scores.sort_by_key(|a| std::cmp::Reverse(a.1));
    let (Some((first_team, first_score)), Some((_second_team, second_score))) =
        (scores.first().copied(), scores.get(1).copied())
    else {
        return Ok(());
    };
    if first_score > second_score {
        rogue_broadcast(
            game,
            &format!(
                "{} team is leading by {} points!\n",
                team_name(first_team),
                first_score - second_score
            ),
        );
    } else {
        let tied = if red == blue {
            [5, 14]
        } else if grey == blue {
            [14, 1]
        } else {
            [5, 1]
        };
        rogue_broadcast(
            game,
            &format!(
                "{} and {} teams are tied with {} points!\n",
                team_name(tied[0]),
                team_name(tied[1]),
                first_score
            ),
        );
    }
    Ok(())
}

/// `RogueTeams.selectSpawn`: rotating team spawn points, 32-unit spacing.
pub fn rogue_select_spawn(
    game: &mut Q1EntityServices,
    hooks: &RogueTeamsHooks,
    actor: u64,
) -> Result<Option<u64>, String> {
    if game.coop || game.deathmatch == 0 || !rogue_ctf(game) {
        return Ok(None);
    }
    let Some(world) = game.world_token else {
        return Ok(None);
    };
    let tokens: Vec<u64> = game.entities.iter().map(|e| e.token).collect();
    let test = tokens
        .iter()
        .copied()
        .find(|&t| game.classname(t) == "testplayerstart");
    if test.is_some() {
        return Ok(test);
    }
    let state = rogue_team_state(game, hooks, actor)?;
    if rogue_mode(game) >= 4 && number(game, state, "steam") < 0.0 {
        rogue_assign(game, hooks, actor, state)?;
    }
    let team = if number(game, state, "ctf_killed") == 0.0 {
        rogue_team(game, hooks, Some(actor))?
    } else {
        0
    };
    let key = match team {
        5 => "rogue:team1_lastspawn",
        14 => "rogue:team2_lastspawn",
        _ => "rogue:lastspawn",
    };
    let classname = match team {
        5 => "info_player_team1",
        14 => "info_player_team2",
        _ => "info_player_deathmatch",
    };
    let last = game
        .entity(world)
        .and_then(|e| e.fields.get(key).and_then(|v| v.parse::<u64>().ok()))
        .filter(|&t| game.is_live(t));
    let points: Vec<u64> = game
        .entities
        .iter()
        .filter(|e| e.classname == classname)
        .map(|e| e.token)
        .collect();
    if points.is_empty() {
        return Ok(None);
    }
    let start = last
        .and_then(|t| points.iter().position(|&p| p == t))
        .map(|i| i as i64)
        .unwrap_or(-1);
    for count in 1..=points.len() {
        let Some(point) = points.get(((start + count as i64) as usize) % points.len()) else {
            continue;
        };
        if Some(*point) == last {
            if let Some(actor) = game.entity_mut(world) {
                actor.fields.insert(key.to_string(), point.to_string());
            }
            return Ok(Some(*point));
        }
        let point_origin = game
            .entity(*point)
            .map(|e| e.origin)
            .unwrap_or([0.0, 0.0, 0.0]);
        let crowded = rogue_players(game).iter().any(|&player| {
            let Some(body) = game.entity(player) else {
                return false;
            };
            let center = vadd(
                body.origin,
                vscale(vadd(body.bounds_min, body.bounds_max), 0.5),
            );
            vlen(vsub(center, point_origin)) <= 32.0
        });
        if !crowded {
            if let Some(actor) = game.entity_mut(world) {
                actor.fields.insert(key.to_string(), point.to_string());
            }
            return Ok(Some(*point));
        }
    }
    Ok(None)
}

/// `RogueTeams.flags`: live flag actors.
pub fn rogue_flags(game: &Q1EntityServices) -> Vec<u64> {
    game.entities
        .iter()
        .filter(|e| {
            matches!(
                e.classname.as_str(),
                "item_flag_team1" | "item_flag_team2" | "item_flag"
            )
        })
        .map(|e| e.token)
        .collect()
}

/// `RogueTeams.impulse`: impulse 23 reports flag status.
pub fn rogue_impulse(
    game: &mut Q1EntityServices,
    hooks: &RogueTeamsHooks,
    actor: u64,
    impulse: i32,
) -> Result<bool, String> {
    if impulse != 23 {
        return Ok(false);
    }
    if game.deathmatch == 0 {
        return Ok(true);
    }
    if !rogue_ctf(game) {
        rogue_message(game, actor, "$qc_ctf_disabled", false, &[]);
        return Ok(true);
    }
    let flags = rogue_flags(game);
    if rogue_mode(game) == 5 {
        let flag = flags
            .iter()
            .copied()
            .find(|&t| game.classname(t) == "item_flag");
        let Some(flag) = flag else {
            rogue_message(game, actor, "$qc_flag_missing", false, &[]);
            return Ok(true);
        };
        let cnt = number(game, flag, "cnt");
        let owner = game.entity(flag).and_then(|e| e.owner);
        let text = if cnt == 0.0 {
            "$qc_flag_at_base".to_string()
        } else if cnt == 2.0 {
            "$qc_flag_lying_about".to_string()
        } else if cnt == 1.0 && owner.is_some() {
            let owner = owner.unwrap_or(actor);
            if owner == actor {
                "$qc_you_have_flag".to_string()
            } else {
                let name = rogue_player_name(game, hooks, owner)?;
                let owner_team = rogue_team(game, hooks, Some(owner))?;
                format!(
                    "{} of the {} team has the flag!\n",
                    name,
                    team_name(owner_team)
                )
            }
        } else {
            "$qc_flag_screwed_up".to_string()
        };
        rogue_message(game, actor, &text, false, &[]);
        return Ok(true);
    }
    let red = flags
        .iter()
        .copied()
        .find(|&t| game.classname(t) == "item_flag_team1");
    let blue = flags
        .iter()
        .copied()
        .find(|&t| game.classname(t) == "item_flag_team2");
    // TS short-circuits: `color(actor)` runs only in mode 4.
    let ordered: Vec<Option<u64>> = if rogue_mode(game) == 4 {
        let own_color = rogue_team_color(game, hooks, actor)?;
        if own_color != 5 {
            vec![blue, red]
        } else {
            vec![red, blue]
        }
    } else {
        vec![red, blue]
    };
    let red_team = red.map(|t| number(game, t, "team") as i32);
    for (index, flag) in ordered.into_iter().enumerate() {
        // TS-verbatim: both arms read the red flag's team.
        let own = if rogue_mode(game) == 4 {
            index == 0
        } else {
            red_team.is_some() && rogue_team(game, hooks, Some(actor))? == red_team.unwrap_or(0)
        };
        let label = if own {
            "Your flag".to_string()
        } else if rogue_mode(game) == 4 {
            "The enemy flag".to_string()
        } else if index == 0 {
            "Red flag".to_string()
        } else {
            "Blue flag".to_string()
        };
        let Some(flag) = flag else {
            rogue_message(game, actor, &format!("{} is missing!\n", label), false, &[]);
            continue;
        };
        let cnt = number(game, flag, "cnt");
        let owner = game.entity(flag).and_then(|e| e.owner);
        if cnt == 1.0 && owner.is_some() {
            let owner = owner.unwrap_or(actor);
            let text = if owner == actor {
                if rogue_mode(game) == 4 {
                    "$qc_you_have_enemy_flag".to_string()
                } else if index == 0 {
                    "You have the Red flag!\n".to_string()
                } else {
                    "You have the Blue flag!\n".to_string()
                }
            } else if rogue_mode(game) == 4 {
                format!(
                    "{} has {} flag.\n",
                    rogue_player_name(game, hooks, owner)?,
                    if own { "your" } else { "the enemy" }
                )
            } else {
                let name = rogue_player_name(game, hooks, owner)?;
                let owner_team = rogue_team(game, hooks, Some(owner))?;
                format!(
                    "{} of the {} team has the {} flag.\n",
                    name,
                    team_name(owner_team),
                    if index == 0 { "Red" } else { "Blue" }
                )
            };
            rogue_message(game, actor, &text, false, &[]);
        } else {
            let status = if cnt == 0.0 {
                if rogue_mode(game) == 6 {
                    "at base."
                } else if own {
                    "in your base."
                } else {
                    "in their base."
                }
            } else if cnt == 2.0 {
                "lying about."
            } else {
                " corrupt."
            };
            rogue_message(
                game,
                actor,
                &format!("{} is {}\n", label, status),
                false,
                &[],
            );
        }
    }
    Ok(true)
}

/// `RogueTeams.dropFloor`: ground trace 256 below; false without a floor.
pub fn rogue_drop_floor(game: &mut Q1EntityServices, entity: u64) -> bool {
    let body = game
        .entity(entity)
        .map(|e| (e.origin, e.angles, e.bounds_min, e.bounds_max));
    let Some((origin, _angles, _bounds_min, _bounds_max)) = body else {
        return false;
    };
    let start = vadd(origin, [0.0, 0.0, 6.0]);
    let end = vadd(start, [0.0, 0.0, -256.0]);
    let trace = game.trace(start, end, Some(entity), true);
    if trace.fraction == 1.0 || trace.start_solid {
        return false;
    }
    if let Some(actor) = game.entity_mut(entity) {
        actor.origin = trace.end;
        actor.velocity = [0.0, 0.0, 0.0];
        actor.ground = trace.actor;
    }
    game.link(entity);
    true
}

/// `RogueTeams.flagBase`: create the flag base under the flag.
pub fn rogue_flag_base(
    game: &mut Q1EntityServices,
    flag: u64,
    classname: &str,
) -> Result<(), String> {
    let base = game.create(classname, None, None);
    let (skin, team, origin, angles) = game
        .entity(flag)
        .map(|e| (e.skin, e.number("team") as i32, e.origin, e.angles))
        .unwrap_or((0, 0, [0.0, 0.0, 0.0], [0.0, 0.0, 0.0]));
    let solid_trigger = rogue_mode(game) == 5 || rogue_mode(game) == 6;
    if let Some(actor) = game.entity_mut(base) {
        actor.model = "progs/ctfbase.mdl".to_string();
        actor.skin = skin;
        actor.movement_flags = 256;
        actor.movement = "toss".to_string();
        actor.solid = if solid_trigger {
            "trigger".to_string()
        } else {
            "none".to_string()
        };
        if solid_trigger {
            actor.touch = Some("rogue:flagbase_touch".to_string());
        }
        actor.origin = origin;
        actor.angles = angles;
        actor.bounds_min = [-8.0, -8.0, 0.0];
        actor.bounds_max = [8.0, 8.0, 8.0];
    }
    set_number(game, base, "team", team as f64);
    if !rogue_drop_floor(game, base) {
        game.remove(base)?;
    }
    Ok(())
}

/// `RogueTeams.regenerate`: home the flag at its save origin.
pub fn rogue_regenerate(game: &mut Q1EntityServices, flag: u64) -> Result<(), String> {
    let home = game
        .entity(flag)
        .map(|e| e.vector("oldorigin"))
        .unwrap_or([0.0, 0.0, 0.0]);
    let mangle = game
        .entity(flag)
        .map(|e| e.mangle)
        .unwrap_or([0.0, 0.0, 0.0]);
    if let Some(actor) = game.entity_mut(flag) {
        actor.movement = "toss".to_string();
        actor.solid = "trigger".to_string();
        actor.origin = home;
        actor.angles = mangle;
        actor.owner = None;
    }
    rogue_sound(game, flag, "items/itembk2.wav", true);
    set_number(game, flag, "cnt", 0.0);
    game.link(flag);
    Ok(())
}

/// `RogueTeams.returnFlag`.
pub fn rogue_return_flag(
    game: &mut Q1EntityServices,
    hooks: &RogueTeamsHooks,
    flag: u64,
) -> Result<(), String> {
    rogue_regenerate(game, flag)?;
    let team = number(game, flag, "team") as i32;
    for player in rogue_players(game) {
        let text = if rogue_mode(game) == 5 {
            "$qc_flag_returned".to_string()
        } else if rogue_mode(game) == 6 {
            format!("{} flag has been returned to base!\n", team_name(team))
        } else if rogue_team(game, hooks, Some(player))? == team {
            "$qc_your_flag_returned_base".to_string()
        } else {
            "$qc_enemy_flag_returned_base".to_string()
        };
        rogue_message(game, player, &text, true, &[]);
    }
    Ok(())
}

/// `RogueTeams.dropFlag`: carrier drops the flag, 40s return clock.
pub fn rogue_drop_flag(
    game: &mut Q1EntityServices,
    hooks: &RogueTeamsHooks,
    flag: u64,
) -> Result<(), String> {
    let actor = game.entity(flag).and_then(|e| e.owner);
    let Some(body_origin) = actor.and_then(|a| game.entity(a).map(|e| e.origin)) else {
        return rogue_return_flag(game, hooks, flag);
    };
    let actor = actor.unwrap_or(flag);
    let name = rogue_player_name(game, hooks, actor)?;
    let lost = if rogue_mode(game) == 5 {
        String::new()
    } else {
        format!("{} ", team_name(number(game, flag, "team") as i32))
    };
    rogue_broadcast(game, &format!("{} lost the {}flag!\n", name, lost));
    if let Some(entity) = game.entity_mut(flag) {
        entity.origin = vadd(body_origin, [0.0, 0.0, -24.0]);
        entity.velocity = [0.0, 0.0, 300.0];
    }
    game.set_bounds(flag, FLAG_BOUNDS.0, FLAG_BOUNDS.1);
    set_number(game, flag, "cnt", 2.0);
    if let Some(entity) = game.entity_mut(flag) {
        entity.movement_flags = 256 | 131072;
        entity.solid = "trigger".to_string();
        entity.movement = "toss".to_string();
    }
    set_number(game, flag, "super_time", game.time + 40.0);
    game.link(flag);
    Ok(())
}

/// `RogueTeams.flagThink`: idle / return-timeout / carried-position loop.
pub fn rogue_flag_think(
    game: &mut Q1EntityServices,
    hooks: &RogueTeamsHooks,
    flag: u64,
) -> Result<(), String> {
    game.schedule(flag, FLAG_THINK_DELAY, "rogue:flag_think");
    let status = number(game, flag, "cnt");
    if status == 0.0 {
        return Ok(());
    }
    if status == 2.0 {
        return if game.time - number(game, flag, "super_time") > 40.0 {
            rogue_return_flag(game, hooks, flag)
        } else {
            Ok(())
        };
    }
    if status != 1.0 {
        return Err("Flag in invalid state".to_string());
    }
    let actor = game.entity(flag).and_then(|e| e.owner);
    let body = actor.and_then(|a| game.entity(a).map(|e| (e.origin, e.angles)));
    let (body_origin, body_angles) = match (actor, body) {
        (Some(actor), Some((origin, angles)))
            if game.host.is_player(actor) && game.health(actor) > 0.0 =>
        {
            (origin, angles)
        }
        _ => return rogue_drop_flag(game, hooks, flag),
    };
    let actor = actor.unwrap_or(flag);
    let carrier = rogue_team_state(game, hooks, actor)?;
    let bits = number(game, carrier, "ctf_flags") as i32;
    let team = number(game, flag, "team") as i32;
    if (rogue_mode(game) == 5 && (bits & 1) == 0)
        || (team == 5 && (bits & 1) == 0)
        || (team == 14 && (bits & 2) == 0)
    {
        return rogue_drop_flag(game, hooks, flag);
    }
    let Some(player_frame) = hooks.player_frame else {
        return Err("Rogue carried flags require character source frames".to_string());
    };
    let frame = player_frame(game, actor);
    let offsets: [i32; 12] = [2, 8, 12, 11, 10, 4, 2, 10, 10, 8, 4, 2];
    let distance = 14
        + if (29..=40).contains(&frame) {
            offsets[(frame - 29) as usize]
        } else if (103..=106).contains(&frame) {
            6
        } else if (107..=118).contains(&frame) {
            7
        } else {
            0
        };
    let basis = basis_q1(body_angles);
    let forward = [basis.forward[0], basis.forward[1], -basis.forward[2]];
    let origin = vadd(
        vsub(
            vadd(body_origin, [0.0, 0.0, -16.0]),
            vscale(forward, distance as f64),
        ),
        vscale(basis.right, 22.0),
    );
    if let Some(entity) = game.entity_mut(flag) {
        entity.origin = origin;
        entity.angles = vadd(body_angles, [0.0, 0.0, -45.0]);
    }
    game.link(flag);
    game.schedule(flag, 0.01, "rogue:flag_think");
    Ok(())
}

/// `RogueTeams.clearKeys`: drop silver and gold keys on capture.
/// The inventory consume ride is an emit (`inventory-consume`, no token home).
pub fn rogue_clear_keys(game: &mut Q1EntityServices, actor: u64) {
    for item in ["q1:key/silver", "q1:key/gold"] {
        let count = inv_count(game, actor, item);
        if let Some(entity) = game.entity_mut(actor) {
            entity.fields.insert(format!("inv:{item}"), "0".to_string());
        }
        let at = game
            .entity(actor)
            .map(|e| e.origin)
            .unwrap_or([0.0, 0.0, 0.0]);
        emit(
            game,
            "inventory-consume",
            &format!("{item}:{count}"),
            Some(actor),
            at,
        );
    }
}

/// `RogueTeams.capture`.
pub fn rogue_capture(
    game: &mut Q1EntityServices,
    hooks: &RogueTeamsHooks,
    actor: u64,
    alternate: bool,
) -> Result<(), String> {
    let state = rogue_team_state(game, hooks, actor)?;
    let team = rogue_team(game, hooks, Some(actor))?;
    let bits = number(game, state, "ctf_flags") as i32;
    let name = rogue_player_name(game, hooks, actor)?;
    rogue_broadcast(game, &format!("{} captured the flag!\n", name));
    rogue_clear_keys(game, actor);
    rogue_sound(game, actor, "misc/flagcap.wav", true);
    rogue_score(game, hooks, actor, if alternate { 8 } else { 15 })?;
    for player in rogue_players(game) {
        let other = rogue_team_state(game, hooks, player)?;
        if rogue_team_color(game, hooks, player)? == team {
            if player != actor {
                rogue_score(game, hooks, player, if alternate { 4 } else { 10 })?;
            }
            if !alternate {
                if rogue_mode(game) != 5
                    && number(game, other, "ctf_lastreturnedflag") + 4.0 > game.time
                {
                    rogue_score(game, hooks, player, 1)?;
                    let name = rogue_player_name(game, hooks, player)?;
                    rogue_broadcast(
                        game,
                        &format!(
                            "{} gets an assist for returning the {} flag!\n",
                            name,
                            team_name(team)
                        ),
                    );
                }
                if number(game, other, "ctf_lastfraggedcarrier") + 6.0 > game.time {
                    rogue_score(game, hooks, player, 2)?;
                    let name = rogue_player_name(game, hooks, player)?;
                    rogue_broadcast(
                        game,
                        &format!("{} gets an assist for fragging the flag carrier!\n", name),
                    );
                }
            }
            if rogue_mode(game) != 5 {
                rogue_message(game, player, "$qc_your_team_captured", true, &[]);
            }
        } else {
            set_number(game, other, "ctf_lasthurtcarrier", -5.0);
            if rogue_mode(game) != 5 {
                rogue_message(game, player, "$qc_your_flag_captured", true, &[]);
            }
        }
        if !alternate {
            let flags = number(game, other, "ctf_flags") as i32;
            set_number(game, other, "ctf_flags", (flags & !3) as f64);
        }
    }
    for flag in rogue_flags(game) {
        let flag_team = number(game, flag, "team") as i32;
        let classname = game.classname(flag);
        let homed = if alternate {
            flag_team == if (bits & 1) != 0 { 5 } else { 14 }
        } else if rogue_mode(game) == 5 {
            classname == "item_flag"
        } else {
            classname != "item_flag"
        };
        if homed {
            rogue_regenerate(game, flag)?;
        }
    }
    if alternate {
        set_number(game, state, "ctf_flags", (bits & !3) as f64);
    }
    Ok(())
}

/// `RogueTeams.touch`: flag capture / return / pickup.
pub fn rogue_flag_touch(
    game: &mut Q1EntityServices,
    hooks: &RogueTeamsHooks,
    flag: u64,
    actor: u64,
) -> Result<(), String> {
    if !game.host.is_player(actor)
        || game.health(actor) <= 0.0
        || rogue_team_color(game, hooks, actor)? != rogue_team(game, hooks, Some(actor))?
        || number(game, flag, "cnt") == 1.0
    {
        return Ok(());
    }
    let state = rogue_team_state(game, hooks, actor)?;
    let bits = number(game, state, "ctf_flags") as i32;
    let team = number(game, flag, "team") as i32;
    if rogue_mode(game) != 5 {
        if rogue_mode(game) != 4 && rogue_mode(game) != 6 {
            return Ok(());
        }
        if team == rogue_team(game, hooks, Some(actor))? {
            if number(game, flag, "cnt") == 0.0 {
                let carries = (team == 5 && (bits & 2) != 0) || (team == 14 && (bits & 1) != 0);
                return if carries {
                    rogue_capture(game, hooks, actor, false)
                } else {
                    Ok(())
                };
            }
            rogue_score(game, hooks, actor, 1)?;
            set_number(game, state, "ctf_lastreturnedflag", game.time);
            let name = rogue_player_name(game, hooks, actor)?;
            rogue_broadcast(
                game,
                &format!("{} returned the {} flag!\n", name, team_name(team)),
            );
            let noise = game
                .entity(flag)
                .map(|e| e.text("noise1"))
                .unwrap_or_default();
            rogue_sound(game, actor, &noise, false);
            return rogue_return_flag(game, hooks, flag);
        }
        if (bits & 3) != 0 {
            return Ok(());
        }
    }
    let name = rogue_player_name(game, hooks, actor)?;
    let got = if rogue_mode(game) == 5 {
        String::new()
    } else {
        format!("{} ", team_name(team))
    };
    rogue_broadcast(game, &format!("{} got the {}flag!\n", name, got));
    let noise = game
        .entity(flag)
        .map(|e| e.text("noise"))
        .unwrap_or_default();
    rogue_sound(game, actor, &noise, false);
    set_number(
        game,
        state,
        "ctf_flags",
        (bits | if team == 14 { 2 } else { 1 }) as f64,
    );
    set_number(game, state, "ctf_flagsince", game.time);
    if team == 0 || team == 14 {
        inv_give(game, actor, "q1:key/silver", 1);
    }
    if team == 0 || team == 5 {
        inv_give(game, actor, "q1:key/gold", 1);
    }
    if let Some(entity) = game.entity_mut(flag) {
        entity.owner = Some(actor);
        entity.movement = "noclip".to_string();
        entity.solid = "none".to_string();
    }
    set_number(game, flag, "cnt", 1.0);
    game.link(flag);
    rogue_message(
        game,
        actor,
        if rogue_mode(game) == 5 {
            "YOU GOT THE FLAG\n\nTAKE IT TO THEIR BASE\n"
        } else {
            "YOU GOT THE ENEMY FLAG\n\nRETURN TO BASE\n"
        },
        true,
        &[],
    );
    for player in rogue_players(game) {
        if player == actor {
            continue;
        }
        let text = if rogue_mode(game) == 5 {
            "$qc_flag_taken".to_string()
        } else if rogue_team(game, hooks, Some(player))? == team {
            "$qc_your_flag_taken".to_string()
        } else {
            format!(
                "{} team has the {} flag!\n",
                team_name(rogue_team(game, hooks, Some(actor))?),
                team_name(team)
            )
        };
        rogue_message(game, player, &text, true, &[]);
    }
    Ok(())
}

/// `RogueTeams.baseTouch`.
pub fn rogue_flagbase_touch(
    game: &mut Q1EntityServices,
    hooks: &RogueTeamsHooks,
    base: u64,
    actor: u64,
) -> Result<(), String> {
    if !game.host.is_player(actor)
        || game.health(actor) <= 0.0
        || rogue_team_color(game, hooks, actor)? != rogue_team(game, hooks, Some(actor))?
    {
        return Ok(());
    }
    let state = rogue_team_state(game, hooks, actor)?;
    let bits = number(game, state, "ctf_flags") as i32;
    let team = number(game, base, "team") as i32;
    if rogue_mode(game) == 5 {
        let own_team = rogue_team(game, hooks, Some(actor))?;
        let crossed = (team == 5 && own_team == 14) || (team == 14 && own_team == 5);
        return if crossed && (bits & 1) != 0 {
            rogue_capture(game, hooks, actor, false)
        } else {
            Ok(())
        };
    }
    let own_team = rogue_team(game, hooks, Some(actor))?;
    let grey_cross =
        own_team == 1 && (((bits & 1) != 0 && team == 14) || ((bits & 2) != 0 && team == 5));
    if rogue_mode(game) == 6 && grey_cross {
        rogue_capture(game, hooks, actor, true)
    } else {
        Ok(())
    }
}

/// `RogueTeams.confirmedDamage`: hurting a carrier is marked.
pub fn rogue_confirmed_damage(
    game: &mut Q1EntityServices,
    hooks: &RogueTeamsHooks,
    target: u64,
    attacker: Option<u64>,
) -> Result<(), String> {
    let Some(attacker) = attacker else {
        return Ok(());
    };
    if rogue_ctf(game) && game.host.is_player(target) && game.host.is_player(attacker) {
        let victim = rogue_team_state(game, hooks, target)?;
        if (number(game, victim, "ctf_flags") as i32 & 3) != 0
            && rogue_team(game, hooks, Some(target))? != rogue_team(game, hooks, Some(attacker))?
        {
            let killer = rogue_team_state(game, hooks, attacker)?;
            set_number(game, killer, "ctf_lasthurtcarrier", game.time);
        }
    }
    Ok(())
}

/// `RogueTeams.playerDied`: kill toggle, assist credit, flag drop.
pub fn rogue_player_died(
    game: &mut Q1EntityServices,
    hooks: &RogueTeamsHooks,
    actor: u64,
    attacker: Option<u64>,
) -> Result<(), String> {
    let state = rogue_team_state(game, hooks, actor)?;
    let killed = if number(game, state, "ctf_killed") == 2.0 {
        0.0
    } else {
        1.0
    };
    set_number(game, state, "ctf_killed", killed);
    if !rogue_ctf(game) {
        return Ok(());
    }
    let bits = number(game, state, "ctf_flags") as i32;
    if let Some(attacker) = attacker {
        if game.host.is_player(attacker) && attacker != actor {
            rogue_assists(game, hooks, actor, attacker)?;
        }
    }
    if (bits & 3) != 0 {
        for player in rogue_players(game) {
            let own = rogue_team(game, hooks, Some(player))?;
            let marks = rogue_mode(game) == 5
                || ((bits & 1) != 0 && own == 5)
                || ((bits & 2) != 0 && own == 14);
            if marks {
                let other = rogue_team_state(game, hooks, player)?;
                set_number(game, other, "ctf_lasthurtcarrier", -10.0);
            }
        }
    }
    rogue_drop_carried_flag(game, hooks, actor)
}

/// `RogueTeams.dropCarriedFlag`.
pub fn rogue_drop_carried_flag(
    game: &mut Q1EntityServices,
    hooks: &RogueTeamsHooks,
    actor: u64,
) -> Result<(), String> {
    if !rogue_ctf(game) {
        return Ok(());
    }
    let state = rogue_team_state(game, hooks, actor)?;
    let bits = number(game, state, "ctf_flags") as i32;
    let classname = if rogue_mode(game) == 5 && (bits & 1) != 0 {
        "item_flag"
    } else if (bits & 1) != 0 {
        "item_flag_team1"
    } else if (bits & 2) != 0 {
        "item_flag_team2"
    } else {
        ""
    };
    if classname.is_empty() {
        return Ok(());
    }
    let flag = rogue_flags(game)
        .into_iter()
        .find(|&t| game.classname(t) == classname);
    if let Some(flag) = flag {
        set_number(game, state, "ctf_flags", (bits & !3) as f64);
        rogue_drop_flag(game, hooks, flag)?;
    }
    Ok(())
}

/// `RogueTeams.assists`: carrier / flag defend credit within 400 units.
pub fn rogue_assists(
    game: &mut Q1EntityServices,
    hooks: &RogueTeamsHooks,
    target: u64,
    attacker: u64,
) -> Result<(), String> {
    let victim = rogue_team_state(game, hooks, target)?;
    let killer = rogue_team_state(game, hooks, attacker)?;
    let team = rogue_team(game, hooks, Some(attacker))?;
    if (number(game, victim, "ctf_flags") as i32 & 3) != 0
        && rogue_team(game, hooks, Some(target))? != team
    {
        set_number(game, killer, "ctf_lastfraggedcarrier", game.time);
        if number(game, victim, "ctf_flagsince") + 2.0 <= game.time {
            rogue_score(game, hooks, attacker, 2)?;
            rogue_message(game, attacker, "$qc_enemy_killed_bonus", false, &["2"]);
        } else {
            rogue_message(game, attacker, "$qc_enemy_killed_no_bonus", false, &[]);
        }
    }
    let (mut flag_bonus, mut carrier_bonus) = (false, false);
    if number(game, victim, "ctf_lasthurtcarrier") + 4.0 > game.time
        && (number(game, killer, "ctf_flags") as i32 & 3) == 0
    {
        rogue_score(game, hooks, attacker, 2)?;
        carrier_bonus = true;
        let name = rogue_player_name(game, hooks, attacker)?;
        rogue_broadcast(
            game,
            &format!(
                "{} defends {}'s flag carrier against an agressive enemy\n",
                name,
                team_name(team)
            ),
        );
    }
    for origin_actor in [attacker, target] {
        let Some(origin) = game.entity(origin_actor).map(|e| e.origin) else {
            continue;
        };
        let observations: Vec<u64> = game.entities.iter().map(|e| e.token).rev().collect();
        for actor in observations {
            let Some(body) = game.entity(actor) else {
                continue;
            };
            if body.solid == "none" {
                continue;
            }
            let center = vadd(
                body.origin,
                vscale(vadd(body.bounds_min, body.bounds_max), 0.5),
            );
            if vlen(vsub(center, origin)) > 400.0 {
                continue;
            }
            let observer_carries =
                if game.host.is_player(actor) && rogue_team(game, hooks, Some(actor))? == team {
                    let observer_state = rogue_team_state(game, hooks, actor)?;
                    (number(game, observer_state, "ctf_flags") as i32 & 3) != 0
                } else {
                    false
                };
            if observer_carries && actor != attacker && !carrier_bonus {
                rogue_score(game, hooks, attacker, 1)?;
                carrier_bonus = true;
                let name = rogue_player_name(game, hooks, attacker)?;
                rogue_broadcast(
                    game,
                    &format!("{} defends {}'s flag carrier\n", name, team_name(team)),
                );
            }
            let classname = game.classname(actor);
            let defends_flag = (team == 5 && classname == "item_flag_team1")
                || (team == 14 && classname == "item_flag_team2")
                || (classname == "item_flag" && (origin_actor != target || !flag_bonus));
            if defends_flag {
                rogue_score(game, hooks, attacker, 1)?;
                flag_bonus = true;
                let name = rogue_player_name(game, hooks, attacker)?;
                let what = if rogue_mode(game) == 5 {
                    String::new()
                } else {
                    format!(" {}", team_name(team))
                };
                rogue_broadcast(game, &format!("{} defends the{} flag\n", name, what));
            }
        }
    }
    Ok(())
}

/// `rogue:flag_place` action: trigger/toss setup, drop to floor, think.
pub fn rogue_flag_place(game: &mut Q1EntityServices, entity: u64) -> Result<(), String> {
    if let Some(actor) = game.entity_mut(entity) {
        actor.movement_flags = 256 | 131072;
        actor.solid = "trigger".to_string();
        actor.movement = "toss".to_string();
        actor.touch = Some("rogue:flag_touch".to_string());
        actor.mangle = actor.angles;
        actor.effects |= 8;
    }
    set_number(game, entity, "cnt", 0.0);
    if !rogue_drop_floor(game, entity) {
        return game.remove(entity);
    }
    let origin = game
        .entity(entity)
        .map(|e| e.origin)
        .unwrap_or([0.0, 0.0, 0.0]);
    if let Some(actor) = game.entity_mut(entity) {
        let text = format!("{} {} {}", f(origin[0]), f(origin[1]), f(origin[2]));
        actor.fields.insert("oldorigin".to_string(), text);
    }
    game.schedule(entity, FLAG_THINK_DELAY, "rogue:flag_think");
    Ok(())
}

/// Flag spawn (`item_flag_team1` / `item_flag_team2` / `item_flag`).
pub fn rogue_flag_spawn(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    let classname = game.classname(token);
    let Some(&(_, team, skin)) = FLAG_SPAWNS
        .iter()
        .find(|(name, _, _)| *name == classname.as_str())
    else {
        return Ok(());
    };
    let remove = if team == 0 {
        rogue_mode(game) != 5
    } else {
        game.deathmatch == 0 || !rogue_ctf(game)
    };
    if remove {
        return game.remove(token);
    }
    set_number(game, token, "team", team as f64);
    if let Some(actor) = game.entity_mut(token) {
        actor.skin = skin;
    }
    rogue_flag_base(game, token, flag_base(team))?;
    if team != 0 && rogue_mode(game) == 5 {
        return game.remove(token);
    }
    if let Some(actor) = game.entity_mut(token) {
        actor.model = "progs/ctfmodel.mdl".to_string();
        actor
            .fields
            .insert("noise".to_string(), "misc/flagtk.wav".to_string());
        actor
            .fields
            .insert("noise1".to_string(), "misc/flagret.wav".to_string());
    }
    game.set_bounds(token, FLAG_BOUNDS.0, FLAG_BOUNDS.1);
    game.schedule(token, FLAG_PLACE_DELAY, "rogue:flag_place");
    Ok(())
}

/// `func_ctf_wall` spawn: brush in CTF modes, else removed.
pub fn rogue_ctf_wall_spawn(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    if rogue_ctf(game) {
        if let Some(actor) = game.entity_mut(token) {
            actor.mangle = actor.angles;
            actor.solid = "bsp".to_string();
            actor.movement = "push".to_string();
            actor.angles = [0.0, 0.0, 0.0];
        }
        Ok(())
    } else {
        game.remove(token)
    }
}

/// `trigger_teleport` spawn gate: spawnflags 4 teleports vanish outside CTF.
/// Survivors pass through to the base teleport spawn (orchestrator seam).
pub fn rogue_teleport_spawn(game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
    let spawnflags = game.entity(token).map(|e| e.spawnflags as i32).unwrap_or(0);
    if (spawnflags & 4) != 0 && !rogue_ctf(game) {
        game.remove(token)
    } else {
        Ok(())
    }
}

/// `rogue:team` travel capture: one signed-byte `steam` payload.
fn rogue_team_capture(game: &Q1EntityServices, player: u64) -> Option<Vec<u8>> {
    let state = game
        .entities
        .iter()
        .find(|e| e.classname == "rogue_team_state" && e.owner == Some(player))
        .map(|e| e.token)?;
    let steam = number(game, state, "steam") as i32;
    Some(vec![(steam & 255) as u8])
}

/// `rogue:team` travel restore: CTF + legal + non-negative round-trips.
fn rogue_team_restore(game: &mut Q1EntityServices, player: u64, bytes: &[u8]) {
    let team = team_byte(bytes.first().copied().unwrap_or(255));
    if !rogue_ctf(game) || team < 0 || !rogue_legal(game, team) {
        return;
    }
    let state = match game
        .entities
        .iter()
        .find(|e| e.classname == "rogue_team_state" && e.owner == Some(player))
        .map(|e| e.token)
    {
        Some(existing) => existing,
        None => {
            let created = game.create("rogue_team_state", None, None);
            if let Some(entity) = game.entity_mut(created) {
                entity.owner = Some(player);
            }
            created
        }
    };
    set_number(game, state, "steam", team as f64);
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

/// Register the Rogue team rules with explicit hooks (TS `RogueTeams`
/// constructor wiring).
///
/// The `rogue:flag_think` / `rogue:flag_touch` / `rogue:flagbase_touch`
/// named handlers run against `hooks`, so the host-driven scheduling chain
/// (`rogue:flag_place` -> `rogue:flag_think`, re-armed by pickup/return)
/// resolves real bindings instead of the default hooks.
pub fn register_rogue_teams_with_hooks(
    game: &mut Q1EntityServices,
    hooks: RogueTeamsHooks,
) -> Result<(), String> {
    game.set_base_team_health(false);
    if game
        .register_player_extension(
            PlayerExtension::new("rogue:team").with_travel(rogue_team_capture, rogue_team_restore),
        )
        .is_err()
    {
        // Already registered by a prior call: keep idempotent.
    }
    register_named(game, "rogue:flag_place", {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(rogue_flag_place));
        h
    })?;
    let think_hooks = hooks.clone();
    register_named(game, "rogue:flag_think", {
        let mut h = Q1CallbackHandlers::none();
        h.action = Some(Arc::new(move |game, token| {
            rogue_flag_think(game, &think_hooks, token)
        }));
        h
    })?;
    let touch_hooks = hooks.clone();
    register_named(game, "rogue:flag_touch", {
        let mut h = Q1CallbackHandlers::none();
        h.touch = Some(Arc::new(move |game, token, other, _normal| {
            rogue_flag_touch(game, &touch_hooks, token, other)
        }));
        h
    })?;
    let base_hooks = hooks.clone();
    register_named(game, "rogue:flagbase_touch", {
        let mut h = Q1CallbackHandlers::none();
        h.touch = Some(Arc::new(move |game, token, other, _normal| {
            rogue_flagbase_touch(game, &base_hooks, token, other)
        }));
        h
    })?;
    for classname in ["item_flag_team1", "item_flag_team2", "item_flag"] {
        if !game.has_spawn(classname) {
            game.register_spawn(classname, Arc::new(rogue_flag_spawn))?;
        }
    }
    for classname in ["info_player_team1", "info_player_team2"] {
        if !game.has_spawn(classname) {
            game.register_spawn(classname, Arc::new(|_game, _token| Ok(())))?;
        }
    }
    if !game.has_spawn("func_ctf_wall") {
        game.register_spawn("func_ctf_wall", Arc::new(rogue_ctf_wall_spawn))?;
    }
    if !game.has_spawn("trigger_teleport") {
        game.register_spawn("trigger_teleport", Arc::new(rogue_teleport_spawn))?;
    }
    Ok(())
}

/// Register the Rogue team rules (TS `RogueTeams` constructor).
///
/// `setBaseTeamHealth(false)`, the `rogue:team` travel extension, the four
/// `rogue:flag*` named handlers and the flag / `func_ctf_wall` /
/// `trigger_teleport` / `info_player_team*` spawn gates. The `rogue:teams`
/// damage gates live in `q1_combat` and are not re-registered here.
/// Delegates to [`register_rogue_teams_with_hooks`] with default hooks.
pub fn register_rogue_teams(game: &mut Q1EntityServices) -> Result<(), String> {
    register_rogue_teams_with_hooks(game, RogueTeamsHooks::default())
}

/// Initial team: CTF without gamecfg bit 8 starts unassigned (-1).
pub fn initial_team(mode: i32, gamecfg: i32, color: i32) -> i32 {
    if is_ctf(mode) && gamecfg & 8 == 0 {
        -1
    } else {
        color
    }
}

/// Armor/health enforcement gamecfg bits.
pub const GAMECFG_ARMOR_BIT: i32 = 2;
pub const GAMECFG_HEALTH_BIT: i32 = 4;
pub const GAMECFG_TEAM_BIT: i32 = 8;
pub const GAMECFG_CHANGES_BIT: i32 = 16;
