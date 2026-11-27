// SPDX-License-Identifier: GPL-2.0-or-later
//! NEEDS-LIB-REGISTRATION: add `pub mod q1_addon_ctf_travel;` to lib.rs (orchestrator step).
//! Q1 CTF travel (`src/content/q1/addons/ctf/travel.ts`, `client.qc` parm10/14/15).
//! Matches TS exactly: lobby gate `startMap && pregameOver==0`, inventory
//! remapping, grapple grant, and armor/health resets.

use crate::q1_addon_ctf::{ctf_grapple, ctf_number_team, ctf_weapon};
use crate::q1_travel::{new_q1_travel, ArmorState, LiveTravelState, TravelEntry};

/// Lobby check: `startMap && pregameOver==0`.
pub fn ctf_lobby(start_map: bool, pregame_over: i64) -> bool {
    start_map && pregame_over == 0
}

/// Pure `newQ1CtfTravel`: matches `ctf/travel.ts` including armor and
/// grapple grant. Returns `LiveTravelState` (extensions empty).
pub fn new_q1_ctf_travel(
    edition: &str,
    skill: i64,
    deathmatch: i64,
    start_map: bool,
    pregame_over: i64,
    native_grapple_enabled: bool,
    teamplay: i32,
) -> LiveTravelState {
    let base = new_q1_travel(edition, skill, deathmatch);
    let lobby = ctf_lobby(start_map, pregame_over);
    let mut inventory: Vec<TravelEntry> = base
        .inventory
        .iter()
        .map(|entry| {
            if entry.item == "q1:weapon/shotgun" {
                TravelEntry {
                    count: if lobby { 0 } else { 1 },
                    ..entry.clone()
                }
            } else if entry.item == "q1:ammo/shells" {
                TravelEntry {
                    count: if lobby { 0 } else { 40 },
                    ..entry.clone()
                }
            } else {
                entry.clone()
            }
        })
        .collect();
    inventory.push(TravelEntry {
        item: "q1:ctf/weapon/grapple".to_string(),
        count: if ctf_grapple(native_grapple_enabled, lobby, teamplay) {
            1
        } else {
            0
        },
        capacity: 1,
    });
    let armor = if lobby {
        ArmorState::none()
    } else {
        ArmorState {
            regular: crate::q1_travel::ArmorSlot {
                kind: "q1".to_string(),
                points: 50.0,
                absorption: 0.3,
                item: "q1:item_armor1".to_string(),
            },
            powered: crate::q1_travel::ArmorSlot {
                kind: "none".to_string(),
                points: 0.0,
                absorption: 0.0,
                item: String::new(),
            },
        }
    };
    // Ensure powered stays none from base (base armor is none/none)
    LiveTravelState {
        health: 100.0,
        max_health: 100.0,
        inventory,
        weapon: ctf_weapon(lobby).to_string(),
        armor,
        extensions: Vec::new(),
    }
}

/// Pure `captureQ1CtfTravel` (without extensions): same as new.
pub fn capture_q1_ctf_travel(
    edition: &str,
    skill: i64,
    deathmatch: i64,
    start_map: bool,
    pregame_over: i64,
    native_grapple_enabled: bool,
    teamplay: i32,
) -> LiveTravelState {
    new_q1_ctf_travel(
        edition,
        skill,
        deathmatch,
        start_map,
        pregame_over,
        native_grapple_enabled,
        teamplay,
    )
}

/// Pure `captureQ1CtfTravel` with extensions preserved (TS keeps extensions from saved).
pub fn capture_q1_ctf_travel_with_extensions(
    edition: &str,
    skill: i64,
    deathmatch: i64,
    start_map: bool,
    pregame_over: i64,
    native_grapple_enabled: bool,
    teamplay: i32,
    extensions: Vec<(String, Vec<u8>)>,
) -> LiveTravelState {
    let mut fresh = new_q1_ctf_travel(
        edition,
        skill,
        deathmatch,
        start_map,
        pregame_over,
        native_grapple_enabled,
        teamplay,
    );
    fresh.extensions = extensions;
    fresh
}

/// Pure `decodeQ1CtfTravel`: if startMap reset equipment but keep extensions,
/// otherwise keep travel.
pub fn decode_q1_ctf_travel(
    state: LiveTravelState,
    edition: &str,
    skill: i64,
    deathmatch: i64,
    start_map: bool,
    pregame_over: i64,
    native_grapple_enabled: bool,
    teamplay: i32,
) -> LiveTravelState {
    if start_map {
        let mut fresh = new_q1_ctf_travel(
            edition,
            skill,
            deathmatch,
            start_map,
            pregame_over,
            native_grapple_enabled,
            teamplay,
        );
        fresh.extensions = state.extensions;
        fresh
    } else {
        state
    }
}

/// Pure `captureTravel` (namespace `q1:ctf:travel`) encode: TS
/// `encodeCheckpointValue({lastTeam, status, access})` JSON envelope.
pub fn encode_ctf_travel(last_team: i32, status: i64, access: i64) -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({
        "lastTeam": last_team,
        "status": status,
        "access": access,
    }))
    .unwrap_or_default()
}

/// Pure `restoreTravel` decode: `SaveReader` over `decodeCheckpointValue`.
pub fn decode_ctf_travel(bytes: &[u8]) -> Result<(i32, i64, i64), String> {
    let value: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|_| "Invalid q1:ctf:travel bytes".to_string())?;
    let obj = value
        .as_object()
        .ok_or_else(|| "q1:ctf:travel: expected a record".to_string())?;
    let get_number = |key: &str| -> Result<i64, String> {
        obj.get(key)
            .and_then(|v| v.as_i64())
            .or_else(|| obj.get(key).and_then(|v| v.as_f64()).map(|f| f as i64))
            .ok_or_else(|| format!("q1:ctf:travel.{}: expected a number", key))
    };
    let last_team = get_number("lastTeam")? as i32;
    let status = get_number("status")?;
    let access = get_number("access")?;
    Ok((last_team, status, access))
}

/// Pure helper: `captureTravel` lastTeam rule (TS: health>0 && (startMap||observer) ? -1 : lastteam).
pub fn ctf_capture_last_team(health: f64, start_map: bool, observer: bool, lastteam: i32) -> i32 {
    if health > 0.0 && (start_map || observer) {
        -1
    } else {
        lastteam
    }
}

// Live layer over Q1EntityServices + Q1AddonContext (CtfState analog).

use crate::q1_addon_context::Q1AddonContext;
use crate::q1_entity_services::{Q1EntityServices, Q1HostEvent};

fn emit(game: &Q1EntityServices, kind: &str, detail: &str, token: Option<u64>) {
    let at = token
        .and_then(|t| game.entity(t))
        .map(|e| e.origin)
        .unwrap_or([0.0, 0.0, 0.0]);
    game.host.emit(&Q1HostEvent {
        kind: kind.to_string(),
        detail: detail.to_string(),
        token,
        at,
    });
}

/// Live `newQ1CtfTravel`: draws lobby from `world.ctf.pregameOver`, teamplay from caller.
pub fn new_q1_ctf_travel_live(
    game: &Q1EntityServices,
    teamplay: i32,
    native_grapple_enabled: bool,
) -> LiveTravelState {
    let start_map = game.map_name == "start" || game.map_name == "ctfstart";
    let pregame_over = game
        .world_token
        .and_then(|w| game.entity(w))
        .map(|e| e.number("ctf.pregameOver"))
        .unwrap_or(0.0) as i64;
    // game.options equivalent: edition/skill/deathmatch on services
    let edition = if game.edition_rerelease {
        "rerelease"
    } else {
        "classic"
    };
    new_q1_ctf_travel(
        edition,
        game.skill as i64,
        game.deathmatch as i64,
        start_map,
        pregame_over,
        native_grapple_enabled,
        teamplay,
    )
}

/// Live `captureQ1CtfTravel`: resets equipment, keeps extensions (TS `saved.extensions`).
pub fn capture_q1_ctf_travel_live(
    game: &Q1EntityServices,
    actor: u64,
    teamplay: i32,
    native_grapple_enabled: bool,
) -> LiveTravelState {
    // Capture extensions first (base capture would also capture travel state, but CTF discards it except extensions).
    let extensions = crate::q1_travel::capture_extensions_live(game, actor);
    let mut fresh = new_q1_ctf_travel_live(game, teamplay, native_grapple_enabled);
    fresh.extensions = extensions;
    fresh
}

/// Live `decodeQ1CtfTravel`.
pub fn decode_q1_ctf_travel_live(
    game: &Q1EntityServices,
    state: LiveTravelState,
    teamplay: i32,
    native_grapple_enabled: bool,
) -> LiveTravelState {
    let start_map = game.map_name == "start" || game.map_name == "ctfstart";
    if start_map {
        let pregame_over = game
            .world_token
            .and_then(|w| game.entity(w))
            .map(|e| e.number("ctf.pregameOver"))
            .unwrap_or(0.0) as i64;
        let edition = if game.edition_rerelease {
            "rerelease"
        } else {
            "classic"
        };
        let mut fresh = new_q1_ctf_travel(
            edition,
            game.skill as i64,
            game.deathmatch as i64,
            start_map,
            pregame_over,
            native_grapple_enabled,
            teamplay,
        );
        fresh.extensions = state.extensions;
        fresh
    } else {
        state
    }
}

/// Live `captureTravel`: encodes lastTeam/status/access (TS `captureTravel`).
pub fn capture_ctf_travel_bytes(
    ctx: &Q1AddonContext,
    game: &Q1EntityServices,
    actor: u64,
    start_map: bool,
    observer: bool,
) -> Vec<u8> {
    let health = game.host.health_of(actor);
    let lastteam = ctx.player_number(actor, "ctf.lastteam") as i32;
    let last_team = ctf_capture_last_team(health, start_map, observer, lastteam);
    let status = ctx.player_number(actor, "ctf.status") as i64;
    let access = ctx.player_number(actor, "ctf.access") as i64;
    encode_ctf_travel(last_team, status, access)
}

/// Live `restoreTravel`: sets lastteam/status/access, applies team color when not startMap.
pub fn restore_ctf_travel_bytes(
    ctx: &mut Q1AddonContext,
    game: &mut Q1EntityServices,
    actor: u64,
    bytes: &[u8],
    start_map: bool,
) -> Result<(), String> {
    let (last_team, status, access) = decode_ctf_travel(bytes)?;
    ctx.set_player_number(
        actor,
        "ctf.lastteam",
        if start_map { 1.0 } else { last_team as f64 },
    )?;
    ctx.set_player_number(actor, "ctf.status", status as f64)?;
    ctx.set_player_number(actor, "ctf.access", access as f64)?;
    let color = ctf_number_team(last_team);
    if !start_map && color.is_some() {
        // TS: setTraits {team: color} + colors(actor, team-1, team-1)
        if let Some(team_str) = color {
            if let Some(entity) = game.entity_mut(actor) {
                entity
                    .fields
                    .insert("ctf.team".to_string(), team_str.to_string());
            }
            emit(game, "combat-set-traits", team_str, Some(actor));
            emit(
                game,
                "colors",
                &format!("{}:{}", last_team - 1, last_team - 1),
                Some(actor),
            );
        }
    }
    Ok(())
}
