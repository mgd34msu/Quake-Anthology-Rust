// SPDX-License-Identifier: GPL-2.0-or-later
//! NEEDS-LIB-REGISTRATION: add `pub mod q1_addon_ctf_live;` to lib.rs (orchestrator step).
//! ThreeWave CTF live layer (`src/content/q1/addons/ctf/{flags,runes,
//! combat,drops,arsenal,maps,teams,observer}.ts`, `ctf/scoring.ts`) plus the
//! horde squad runtime leftovers (`addons/horde/index.ts` wave preparation,
//! corpse fade, spawn mapping; `horde/squads.ts` itself is fully ported in
//! `crate::horde_squads`).
//!
//! Pure kernels live in `crate::q1_addon_ctf` and are reused here; this
//! module is the live register/session layer that drives `Q1EntityServices`
//! actors, mirroring `q1_addon_ctf_runtime` (fields for teams/flags/runes,
//! `ctf.*` context words for session history, host emits for messages,
//! scores, sounds and teleports). TS `game.host.bodies`/`combat`/
//! `inventory` seams have no token equivalent; inventory grants, combat
//! traits and body writes are host events here, and rune ownership is a
//! `ctf.rune` field on the player actor.
//!
//! Named handlers installed by the `register_*_live` functions are
//! stateless emit/field stubs (the crate registry holds `Fn(&mut services)`
//! closures, so session state travels in actor fields/context words); the
//! full decisions live in the free functions the orchestrator calls from
//! its frame, touch and impulse phases.

use std::sync::Arc;

use crate::q1_addon_context::Q1AddonContext;
use crate::q1_addon_ctf::{
    ctf_ammo_limit, ctf_carrier_no_bonus, ctf_check_team, ctf_flag_distance, ctf_frag_penalty,
    ctf_haste_interval, ctf_next_map, ctf_observer_impulse, ctf_opposite, ctf_rune_item,
    ctf_rune_model, ctf_spawn_classname, ctf_team_number, ctf_weapon_rank,
    observer_teleport_accepts, CTF_BACKPACK_GRACE, CTF_CAPTURE_SCORE, CTF_DEFEND_RADIUS,
    CTF_DISABLE_GRAPPLE, CTF_DROP_SPEED, CTF_FLAG_DROP_VELOCITY_Z, CTF_FLAG_DROP_Z,
    CTF_FLAG_MOVEMENT_FLAGS, CTF_FLAG_RETURN_DELAY, CTF_GRAPPLE_ITEM, CTF_HASTE_NAIL_SPEED,
    CTF_RECOVERY_SCORE, CTF_RUNES, CTF_RUNE_DROP_Z, CTF_RUNE_RESPAWN, CTF_VOTE_EXIT_LEAD,
    CTF_VOTE_TELEPORT_DELAY, CTF_VOTE_TELEPORT_SPEED, CTF_WEAPON_GRACE, OBSERVER_DOOR_MARGIN,
    OBSERVER_DOOR_OVERSHOOT, OBSERVER_HEALTH,
};
use crate::q1_addon_ctf_runtime::Q1CtfServices;
use crate::q1_callbacks::Q1CallbackHandlers;
use crate::q1_entity::f;
use crate::q1_entity_services::{Q1EntityServices, Q1HostEvent};
use crate::q1_threewave::threewave_pose_frame;

// ---- small vector kernel (q1 angleVectors rule, `angles` in degrees) ----

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Basis {
    pub forward: [f64; 3],
    pub right: [f64; 3],
    pub up: [f64; 3],
}

fn to_rad(degrees: f64) -> f64 {
    degrees * std::f64::consts::PI / 180.0
}

fn f32r(x: f64) -> f64 {
    f(x)
}

/// `vectors` (q1 rule): forward/right/up for degree angles.
pub fn basis_q1(angles: [f64; 3]) -> Basis {
    let yaw = to_rad(angles[1]);
    let pitch = to_rad(angles[0]);
    let roll = to_rad(angles[2]);
    let (sy, cy) = (yaw.sin(), yaw.cos());
    let (sp, cp) = (pitch.sin(), pitch.cos());
    let (sr, cr) = (roll.sin(), roll.cos());
    Basis {
        forward: [f32r(cp * cy), f32r(cp * sy), f32r(-sp)],
        right: [
            f32r(-sr * sp * cy + cr * sy),
            f32r(-sr * sp * sy - cr * cy),
            f32r(-sr * cp),
        ],
        up: [
            f32r(cr * sp * cy + sr * sy),
            f32r(cr * sp * sy - sr * cy),
            f32r(cr * cp),
        ],
    }
}

pub fn vadd(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

pub fn vsub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub fn vscale(a: [f64; 3], s: f64) -> [f64; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}

pub fn vlen(a: [f64; 3]) -> f64 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}

fn vdot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn vnorm(a: [f64; 3]) -> [f64; 3] {
    let len = vlen(a);
    if len == 0.0 {
        [0.0, 0.0, 0.0]
    } else {
        vscale(a, 1.0 / len)
    }
}

fn vmid(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    vscale(vadd(a, b), 0.5)
}

fn center_of(origin: [f64; 3], min: [f64; 3], max: [f64; 3]) -> [f64; 3] {
    vadd(origin, vmid(min, max))
}

// ---- shared lookups / field helpers ----

fn emit(game: &Q1EntityServices, kind: &str, detail: &str, token: Option<u64>, at: [f64; 3]) {
    game.host.emit(&Q1HostEvent {
        kind: kind.to_string(),
        detail: detail.to_string(),
        token,
        at,
    });
}

pub fn live_number(ctx: &Q1AddonContext, actor: u64, name: &str) -> f64 {
    ctx.player_number(actor, &format!("ctf.{name}"))
}

pub fn live_set(
    ctx: &mut Q1AddonContext,
    actor: u64,
    name: &str,
    value: f64,
) -> Result<(), String> {
    ctx.set_player_number(actor, &format!("ctf.{name}"), value)
}

pub fn live_team(game: &Q1EntityServices, actor: u64) -> Option<&'static str> {
    match game.entity(actor).map(|e| e.text("ctf.team")).as_deref() {
        Some("red") => Some("red"),
        Some("blue") => Some("blue"),
        _ => None,
    }
}

pub fn live_set_team(game: &mut Q1EntityServices, actor: u64, team: &str) {
    if let Some(entity) = game.entity_mut(actor) {
        entity
            .fields
            .insert("ctf.team".to_string(), team.to_string());
    }
}

/// Last-team word via `ctf_number_team`.
pub fn live_last_team(ctx: &Q1AddonContext, actor: u64) -> Option<&'static str> {
    crate::q1_addon_ctf::ctf_number_team(live_number(ctx, actor, "lastteam") as i32)
}

pub fn flag_token(game: &Q1EntityServices, classname: &str) -> Option<u64> {
    game.entities
        .iter()
        .find(|e| e.classname == classname)
        .map(|e| e.token)
}

/// Home flag for a team (`CtfState::flag`).
pub fn home_flag(game: &Q1EntityServices, team: &str) -> Option<u64> {
    flag_token(
        game,
        if team == "red" {
            "item_flag_team1"
        } else {
            "item_flag_team2"
        },
    )
}

pub fn flag_team_of(game: &Q1EntityServices, flag: u64) -> Option<&'static str> {
    game.entity(flag).map(|e| {
        if e.classname == "item_flag_team1" {
            "red"
        } else {
            "blue"
        }
    })
}

/// Currently carried flag (`CtfState::carried`).
pub fn carried_flag(game: &Q1EntityServices, actor: u64) -> Option<u64> {
    game.entities
        .iter()
        .find(|e| {
            e.classname.starts_with("item_flag_team") && e.count == 1.0 && e.owner == Some(actor)
        })
        .map(|e| e.token)
}

/// Rune kind owned (`CtfState::rune` over the inventory seam, here a field).
pub fn rune_of(game: &Q1EntityServices, actor: u64) -> Option<&'static str> {
    let kind = game
        .entity(actor)
        .map(|e| e.text("ctf.rune"))
        .unwrap_or_default();
    CTF_RUNES
        .iter()
        .copied()
        .find(|rune| *rune == kind.as_str())
}

pub fn set_rune(game: &mut Q1EntityServices, actor: u64, rune: Option<&str>) {
    if let Some(entity) = game.entity_mut(actor) {
        entity
            .fields
            .insert("ctf.rune".to_string(), rune.unwrap_or("").to_string());
    }
}

/// Status-word refresh (`CtfState::update`): flag bits over the two homes.
pub fn status_flags(game: &Q1EntityServices) -> i32 {
    let mut flags = 0i32;
    for (index, team) in ["red", "blue"].iter().enumerate() {
        let bits = match home_flag(game, team).and_then(|token| game.entity(token)) {
            None => 1,
            Some(flag) => 1 << (flag.count as i32),
        };
        flags |= bits << (index * 3);
    }
    flags
}

/// Rune status bits (`32 << ordinal`, 0 when runeless).
pub fn status_rune_bits(rune: Option<&str>) -> i32 {
    match rune {
        None => 0,
        Some(kind) => {
            let ordinal = CTF_RUNES.iter().position(|r| *r == kind).unwrap_or(0);
            32i32 << ordinal
        }
    }
}

// ---- flags.ts: return / drop / touch / think / place ----

/// `returnFlag`: home the flag at its `ctf.base`, toss/trigger, count 0.
pub fn return_flag(game: &mut Q1EntityServices, flag: u64, announce: bool) {
    let base = game
        .entity(flag)
        .map(|e| e.vector("ctf.base"))
        .unwrap_or([0.0, 0.0, 0.0]);
    let mangle = game
        .entity(flag)
        .map(|e| e.mangle)
        .unwrap_or([0.0, 0.0, 0.0]);
    let team = flag_team_of(game, flag).unwrap_or("red");
    if let Some(entity) = game.entity_mut(flag) {
        entity.movement = "toss".to_string();
        entity.solid = "trigger".to_string();
        entity.count = 0.0;
        entity.owner = None;
        entity.origin = base;
        entity.angles = mangle;
    }
    emit(game, "sound", "items/itembk2.wav", Some(flag), base);
    if announce {
        for actor in game.entities.iter().map(|e| e.token).collect::<Vec<_>>() {
            if !game.host.is_player(actor) {
                continue;
            }
            let detail = if live_team(game, actor) == Some(team) {
                "$qc_ctf_your_returned"
            } else {
                "$qc_ctf_enemy_returned"
            };
            emit(game, "message", detail, Some(actor), [0.0, 0.0, 0.0]);
        }
    }
}

/// `dropFlag`: carrier drops the flag 24 below and 300 up, 15s return clock.
pub fn drop_flag(game: &mut Q1EntityServices, carrier: u64) -> Option<u64> {
    let flag = carried_flag(game, carrier)?;
    let team = live_team(game, carrier).unwrap_or("red");
    let origin = game
        .entity(carrier)
        .map(|e| e.origin)
        .unwrap_or([0.0, 0.0, 0.0]);
    emit(
        game,
        "announce",
        if team == "red" {
            "$qc_ks_blue_dropped"
        } else {
            "$qc_ks_red_dropped"
        },
        Some(carrier),
        origin,
    );
    emit(game, "log", "FLAG-DROP", Some(carrier), origin);
    let now = game.time;
    if let Some(entity) = game.entity_mut(flag) {
        entity.count = 2.0;
        entity.movement = "toss".to_string();
        entity.solid = "trigger".to_string();
        entity.movement_flags = CTF_FLAG_MOVEMENT_FLAGS;
        entity.owner = None;
        crate::q1_addon_context::Q1AddonContext::set_number(
            entity,
            "ctf.return",
            f(now + CTF_FLAG_RETURN_DELAY),
        );
        entity.origin = vadd(origin, [0.0, 0.0, CTF_FLAG_DROP_Z]);
        entity.velocity = [0.0, 0.0, CTF_FLAG_DROP_VELOCITY_Z];
    }
    Some(flag)
}

/// `touchFlag` outcome (see module docs for the host-bound announcements).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlagTouchOutcome {
    Ignored,
    Captured,
    Recovered,
    PickedUp,
}

/// `touchFlag`: the full capture/recover/pickup branches. Gate failures
/// (non-trigger, non-player, dead, observer, unteamed) report `Ignored`;
/// grants/scores/announcements are host events at the flag origin.
pub fn touch_flag(
    game: &mut Q1EntityServices,
    ctx: &mut Q1AddonContext,
    services: &dyn Q1CtfServices,
    flag: u64,
    actor: u64,
) -> FlagTouchOutcome {
    let own = flag_team_of(game, flag).unwrap_or("red");
    let solid_ok = game
        .entity(flag)
        .map(|e| e.solid.as_str() == "trigger")
        .unwrap_or(false);
    if !solid_ok
        || !game.host.is_player(actor)
        || game.host.health_of(actor) <= 0.0
        || services.observer(actor)
        || live_team(game, actor).is_none()
        || live_team(game, actor) != live_last_team(ctx, actor)
    {
        return FlagTouchOutcome::Ignored;
    }
    let team = live_team(game, actor).unwrap_or("red");
    let count = game.entity(flag).map(|e| e.count).unwrap_or(0.0);
    let origin = game
        .entity(flag)
        .map(|e| e.origin)
        .unwrap_or([0.0, 0.0, 0.0]);
    if team == own {
        if count == 0.0 {
            if carried_flag(game, actor).is_none() {
                return FlagTouchOutcome::Ignored;
            }
            emit(
                game,
                "announce",
                if team == "red" {
                    "$qc_ks_blue_captured"
                } else {
                    "$qc_ks_red_captured"
                },
                Some(actor),
                origin,
            );
            emit(game, "log", "FLAG-CAPTURE", Some(actor), origin);
            emit(game, "sound", "misc/flagcap.wav", Some(actor), origin);
            if let Some(carrier) = game.entity_mut(actor) {
                carrier
                    .fields
                    .insert("inv:q1:key/silver".to_string(), "0".to_string());
                carrier
                    .fields
                    .insert("inv:q1:key/gold".to_string(), "0".to_string());
            }
            emit(game, "ctf-keys", "clear", Some(actor), origin);
            if let Some(world) = game.world_token {
                let score_key = if team == "red" {
                    "teamscr1"
                } else {
                    "teamscr2"
                };
                let prev = game
                    .entity(world)
                    .map(|e| e.number(score_key))
                    .unwrap_or(0.0);
                if let Some(w) = game.entity_mut(world) {
                    w.fields
                        .insert(score_key.to_string(), format!("{}", f(prev + 1.0)));
                }
            }
            let _ = live_set(
                ctx,
                actor,
                "lastCaptureTeam",
                ctf_team_number(Some(team)) as f64,
            );
            services.add_score(actor, CTF_CAPTURE_SCORE);
            let _ = live_set(ctx, game.world_token.unwrap_or(0), "lastCapture", game.time);
            for player in game.entities.iter().map(|e| e.token).collect::<Vec<_>>() {
                if !game.host.is_player(player) {
                    continue;
                }
                let _ = live_set(ctx, player, "killed", 0.0);
                if live_last_team(ctx, player) == Some(team) {
                    if player != actor {
                        services.add_score(player, 10);
                    }
                    if live_number(ctx, player, "lastReturned") + 4.0 > game.time {
                        emit(game, "announce", "$qc_ks_assist", Some(player), origin);
                        services.add_score(player, 1);
                    }
                    if live_number(ctx, player, "lastFraggedCarrier") + 6.0 > game.time {
                        emit(
                            game,
                            "announce",
                            "$qc_ks_assist_carrier",
                            Some(player),
                            origin,
                        );
                        services.add_score(player, 2);
                    }
                    emit(
                        game,
                        "message",
                        "$qc_ctf_team_captured",
                        Some(player),
                        origin,
                    );
                } else {
                    let _ = live_set(ctx, player, "lastHurtCarrier", -5.0);
                    if live_last_team(ctx, player) == Some(ctf_opposite(team)) {
                        emit(
                            game,
                            "message",
                            "$qc_ctf_your_captured",
                            Some(player),
                            origin,
                        );
                    }
                }
            }
            for color in [team, ctf_opposite(team)] {
                if let Some(home) = home_flag(game, color) {
                    return_flag(game, home, false);
                }
            }
            emit(
                game,
                "ctf-scores-update",
                "SendCTFScoresUpdateAll",
                None,
                origin,
            );
            return FlagTouchOutcome::Captured;
        }
        emit(
            game,
            "announce",
            if team == "red" {
                "$qc_ks_red_returned"
            } else {
                "$qc_ks_blue_returned"
            },
            Some(actor),
            origin,
        );
        emit(game, "log", "FLAG-RECOVERY", Some(actor), origin);
        emit(game, "sound", "doors/runetry.wav", Some(actor), origin);
        services.add_score(actor, CTF_RECOVERY_SCORE);
        let _ = live_set(ctx, actor, "lastReturned", f(game.time));
        return_flag(game, flag, true);
        emit(
            game,
            "ctf-scores-update",
            "SendCTFScoresUpdateAll",
            None,
            origin,
        );
        return FlagTouchOutcome::Recovered;
    }
    emit(
        game,
        "announce",
        "$qc_ks_blue_picked_up",
        Some(actor),
        origin,
    );
    emit(game, "log", "FLAG-PICKUP", Some(actor), origin);
    emit(game, "message", "$qc_ctf_have_flag", Some(actor), origin);
    emit(game, "sound", "misc/flagtk.wav", Some(actor), origin);
    let key_field = if own == "red" {
        "inv:q1:key/gold"
    } else {
        "inv:q1:key/silver"
    };
    if let Some(carrier) = game.entity_mut(actor) {
        carrier
            .fields
            .insert(key_field.to_string(), "1".to_string());
    }
    emit(game, "ctf-keys", key_field, Some(actor), origin);
    if let Some(entity) = game.entity_mut(flag) {
        entity.count = 1.0;
        entity.movement = "noclip".to_string();
        entity.solid = "none".to_string();
        entity.owner = Some(actor);
    }
    let _ = live_set(ctx, actor, "flagSince", f(game.time));
    for player in game.entities.iter().map(|e| e.token).collect::<Vec<_>>() {
        if !game.host.is_player(player) || player == actor {
            continue;
        }
        match live_team(game, player) {
            Some(side) if side == team => {
                emit(game, "message", "$qc_ctf_your_has", Some(player), origin)
            }
            Some(side) if side == ctf_opposite(team) => {
                emit(game, "message", "$qc_ctf_your_taken", Some(player), origin)
            }
            _ => {}
        }
    }
    emit(
        game,
        "ctf-scores-update",
        "SendCTFScoresUpdateAll",
        None,
        origin,
    );
    FlagTouchOutcome::PickedUp
}

/// `flagThink` carry position for a frame (TS `distance` table over frames).
pub fn flag_carry_position(
    carrier_origin: [f64; 3],
    carrier_angles: [f64; 3],
    frame: i32,
) -> ([f64; 3], [f64; 3]) {
    let basis = basis_q1(carrier_angles);
    let distance = ctf_flag_distance(frame);
    // The QC builds the carry forward with the z component negated.
    let forward = [basis.forward[0], basis.forward[1], -basis.forward[2]];
    let origin = vadd(
        vsub(
            vadd(carrier_origin, [0.0, 0.0, -16.0]),
            vscale(forward, distance),
        ),
        vscale(basis.right, 22.0),
    );
    (origin, vadd(carrier_angles, [0.0, 0.0, -45.0]))
}

/// `flagThink` decision: reschedule, return, drop, or vanish-missing-owner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlagThink {
    Return,
    Drop,
    RescheduleCarry,
    RescheduleIdle,
}

/// Pure `flagThink` gate (trace host performs the carry writes elsewhere;
/// the delay constants are the live contract here).
pub fn flag_think_decision(count: f64, time: f64, return_at: f64, carrier_dead: bool) -> FlagThink {
    if count == 0.0 {
        FlagThink::RescheduleIdle
    } else if count == 2.0 {
        if time - return_at > 15.0 {
            FlagThink::Return
        } else {
            FlagThink::RescheduleIdle
        }
    } else if carrier_dead {
        FlagThink::Drop
    } else {
        FlagThink::RescheduleCarry
    }
}

// ---- runes.ts ----

/// `regenerate` per-tick delay (0.5/tick for health and armor legs).
pub fn regen_delay(ticks: u32) -> f64 {
    f(ticks as f64 * 0.5)
}

/// `droppedRune` model for a rune kind.
pub fn rune_model(rune: &str) -> &'static str {
    let ordinal = CTF_RUNES.iter().position(|r| *r == rune).unwrap_or(0);
    ctf_rune_model(ordinal)
}

/// Spawned rune item classname.
pub fn rune_classname(rune: &str) -> String {
    format!("item_rune_{rune}")
}

/// `droppedRune`: create a tossed rune item with a 120s respawn timer.
pub fn dropped_rune(game: &mut Q1EntityServices, rune: &str, from_origin: [f64; 3]) -> u64 {
    let token = game.create(&rune_classname(rune), None, None);
    let origin = vadd(from_origin, [0.0, 0.0, CTF_RUNE_DROP_Z]);
    let rand_x = game.host.random();
    let rand_y = game.host.random();
    if let Some(entity) = game.entity_mut(token) {
        entity.model = rune_model(rune).to_string();
        entity.solid = "trigger".to_string();
        entity.movement = "toss".to_string();
        entity.movement_flags |= 256;
        entity
            .fields
            .insert("ctf.rune".to_string(), rune.to_string());
        entity.origin = origin;
        entity.velocity = [
            f(-500.0 + rand_x * 1000.0),
            f(-500.0 + rand_y * 1000.0),
            400.0,
        ];
        entity.bounds_min = [-16.0, -16.0, 0.0];
        entity.bounds_max = [16.0, 16.0, 56.0];
        entity.touch = Some("ctf:rune_touch".to_string());
    }
    game.schedule(token, CTF_RUNE_RESPAWN, "ctf:rune_respawn");
    token
}

/// `dropRune`: spill the owned rune as an item and clear haste.
pub fn drop_rune(game: &mut Q1EntityServices, actor: u64) -> Option<u64> {
    let rune = rune_of(game, actor)?.to_string();
    let origin = game
        .entity(actor)
        .map(|e| e.origin)
        .unwrap_or([0.0, 0.0, 0.0]);
    let token = dropped_rune(game, &rune, origin);
    set_rune(game, actor, None);
    emit(game, "haste", "0", Some(actor), origin);
    Some(token)
}

/// `regenerate`: tick result (delay to store, whether a heal fired).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RegenTick {
    pub delay: f64,
    pub healed: bool,
}

/// `regenerate` tick with armor regeneration (`quakec_ctf/client.qc:1079-1097`):
/// regenerates +5 health up to 150 (+0.5s) and +5 armor up to 150 when `armor_type > 0` (+0.5s).
pub fn regenerate_tick_with_armor(
    rune: Option<&str>,
    health: f64,
    armor_value: f64,
    armor_type: f64,
    regen_time: f64,
    time: f64,
) -> RegenTick {
    if rune != Some("regeneration") || regen_time >= time || health <= 0.0 {
        return RegenTick {
            delay: 0.0,
            healed: false,
        };
    }
    let mut ticks = 0u32;
    if health < 150.0 {
        ticks += 1;
    }
    if armor_type > 0.0 && armor_value < 150.0 {
        ticks += 1;
    }
    RegenTick {
        delay: regen_delay(ticks),
        healed: ticks > 0,
    }
}

/// `regenerate` tick: non-regeneration runes only toggle haste.
pub fn regenerate_tick(rune: Option<&str>, health: f64, regen_time: f64, time: f64) -> RegenTick {
    regenerate_tick_with_armor(rune, health, 150.0, 0.0, regen_time, time)
}

/// Rune damage modifiers (`runes.ts` afterQuad): strength doubles the
/// attacker, resistance halves the target; hurting a carrier is marked.
pub fn rune_strength_amount(amount: f64, attacker_rune: Option<&str>) -> f64 {
    if attacker_rune == Some("strength") {
        f(amount * 2.0)
    } else {
        amount
    }
}

pub fn rune_resistance_amount(amount: f64, target_rune: Option<&str>) -> f64 {
    if target_rune == Some("resistance") {
        f(amount / 2.0)
    } else {
        amount
    }
}

/// `ctf:rune_spawn` ladder: random-advance the spawn cursor.
pub fn rune_spawn_advances(random: f64) -> usize {
    (random * 10.0) as usize
}

/// `startRunes` gate: lobby or already-spawned runes stay quiet.
pub fn start_runes_allowed(start_map: bool, runes_spawned: f64) -> bool {
    !start_map && runes_spawned == 0.0
}

/// `nextRuneSpawn`: the next `info_player_deathmatch` spot after the
/// `ctf.runeSpawn` cursor on the world actor (wraps; None when the map
/// has no spot).
pub fn next_rune_spawn(game: &mut Q1EntityServices) -> Option<u64> {
    let spots: Vec<u64> = game
        .entities
        .iter()
        .filter(|e| e.classname == "info_player_deathmatch")
        .map(|e| e.token)
        .collect();
    if spots.is_empty() {
        return None;
    }
    let previous = game
        .world_token
        .and_then(|world| game.entity(world))
        .and_then(|e| e.fields.get("ctf.runeSpawn"))
        .and_then(|v| v.parse::<u64>().ok());
    let ordinal = previous.and_then(|token| spots.iter().position(|spot| *spot == token));
    // TS: index of previous or -1, then (ordinal+1) % len.
    let next = ordinal.map(|index| index + 1).unwrap_or(0);
    let spot = spots[next % spots.len()];
    if let Some(world) = game.world_token {
        if let Some(actor) = game.entity_mut(world) {
            actor
                .fields
                .insert("ctf.runeSpawn".to_string(), format!("{spot}"));
        }
    }
    Some(spot)
}

/// `startRunes` (`runes.ts`): one schedule of `ctf:rune_spawn` per map,
/// unless the lobby already seeded runes.
pub fn start_runes(game: &mut Q1EntityServices, start_map: bool) -> bool {
    let spawned = game
        .world_token
        .and_then(|world| game.entity(world))
        .map(|e| e.number("ctf.runesSpawned"))
        .unwrap_or(0.0);
    if !start_runes_allowed(start_map, spawned) {
        return false;
    }
    if let Some(world) = game.world_token {
        if let Some(actor) = game.entity_mut(world) {
            actor
                .fields
                .insert("ctf.runesSpawned".to_string(), "1".to_string());
        }
    }
    let timer = game.create("ctf_rune_spawn", None, None);
    game.schedule(timer, 0.1, "ctf:rune_spawn");
    true
}

/// Register rune touches/timers (emit-stub handlers over live fields).
pub fn register_ctf_runes_live(game: &mut Q1EntityServices) -> Result<(), String> {
    game.named.register("ctf:rune_touch", {
        let mut handlers = Q1CallbackHandlers::none();
        handlers.touch = Some(Arc::new(|game, token, other, _normal| {
            if !game.host.is_player(other) || game.host.health_of(other) <= 0.0 {
                return Ok(());
            }
            let at = game
                .entity(token)
                .map(|e| e.origin)
                .unwrap_or([0.0, 0.0, 0.0]);
            if rune_of(game, other).is_some() {
                let notice_at = game
                    .entity(other)
                    .map(|e| e.number("ctf.rune_notice_time"))
                    .unwrap_or(0.0);
                if notice_at < game.time {
                    emit(game, "message", "$qc_already_have_rune", Some(other), at);
                    let next_notice = f(game.time + 5.0);
                    if let Some(entity) = game.entity_mut(other) {
                        entity
                            .fields
                            .insert("ctf.rune_notice_time".to_string(), format!("{next_notice}"));
                    }
                }
                return Ok(());
            }
            let kind = game
                .entity(token)
                .map(|e| e.text("ctf.rune"))
                .unwrap_or_default();
            let (items2, hud) = match kind.as_str() {
                "resistance" => (32, "$qc_rune1_hud"),
                "strength" => (64, "$qc_rune2_hud"),
                "haste" => (128, "$qc_rune3_hud"),
                "regeneration" => (256, "$qc_rune4_hud"),
                _ => (0, ""),
            };
            emit(game, "ctf-rune-grant", &kind, Some(other), at);
            if !hud.is_empty() {
                emit(game, "message", hud, Some(other), at);
            }
            emit(game, "sound", "weapons/lock4.wav", Some(other), at);
            if let Some(entity) = game.entity_mut(other) {
                entity.fields.insert("ctf.rune".to_string(), kind);
                if items2 != 0 {
                    entity
                        .fields
                        .insert("items2".to_string(), format!("{items2}"));
                }
            }
            game.remove(token)
        }));
        handlers
    })?;
    game.named.register("ctf:rune_respawn", {
        let mut handlers = Q1CallbackHandlers::none();
        handlers.action = Some(Arc::new(|game, token| {
            let kind = game
                .entity(token)
                .map(|e| e.text("ctf.rune"))
                .unwrap_or_default();
            let origin = next_rune_spawn(game)
                .and_then(|spot| game.entity(spot))
                .map(|e| e.origin)
                .unwrap_or([0.0, 0.0, 0.0]);
            if !kind.is_empty() {
                dropped_rune(game, &kind, origin);
            }
            game.remove(token)
        }));
        handlers
    })?;
    game.named.register("ctf:rune_spawn", {
        let mut handlers = Q1CallbackHandlers::none();
        handlers.action = Some(Arc::new(|game, token| {
            // TS: random-advance the cursor, then drop every rune at
            // successive spots.
            let advances = rune_spawn_advances(game.host.random());
            for _ in 0..advances {
                if next_rune_spawn(game).is_none() {
                    break;
                }
            }
            for rune in CTF_RUNES {
                let origin = next_rune_spawn(game)
                    .and_then(|spot| game.entity(spot))
                    .map(|e| e.origin)
                    .unwrap_or([0.0, 0.0, 0.0]);
                dropped_rune(game, rune, origin);
            }
            game.remove(token)
        }));
        handlers
    })?;
    Ok(())
}

// ---- combat / scoring.ts ----

/// `friendly` (distinct players sharing a last team).
pub fn ctf_friendly_live(
    target_same: bool,
    target_last: Option<&str>,
    attacker_last: Option<&str>,
) -> bool {
    if target_same {
        return false;
    }
    match (target_last, attacker_last) {
        (Some(target), Some(attacker)) => target == attacker,
        _ => false,
    }
}

/// `registerCombat` armor gate.
pub fn ctf_armor_allowed(teamplay: i32, start_map: bool, teammates: bool) -> bool {
    teamplay < 0 || start_map || !(teamplay & 2 != 0) || !teammates
}

/// `registerCombat` health gate (reflect damage is the host's).
pub fn ctf_health_protect(teamplay: i32, start_map: bool, teammates: bool) -> bool {
    teamplay >= 0 && !start_map && teammates && (teamplay & 1) != 0
}

/// `scoreDeath` decision inputs (positions are precomputed centers).
pub struct ScoreDeathInputs {
    pub telefrag: bool,
    pub victim_self: bool,
    pub attacker_team: Option<&'static str>,
    pub victim_team: Option<&'static str>,
    pub teammates: bool,
    pub teamplay: i32,
    pub frag_penalty_flag: bool,
    pub victim_carries: bool,
    pub teammate_carries: bool,
    pub flag_since: f64,
    pub last_hurt_carrier: f64,
    pub carrier_defend: bool,
    pub flag_defend: bool,
}

/// `scoreDeath` attacker delta (0 for telefrag/self, the frag score otherwise).
pub fn score_death_deltas(inputs: &ScoreDeathInputs, time: f64) -> i32 {
    if inputs.telefrag || inputs.victim_self {
        return 0;
    }
    if inputs.teamplay == 2
        && inputs.attacker_team.is_some()
        && inputs.attacker_team == inputs.victim_team
    {
        return -1;
    }
    let penalty = ctf_frag_penalty(inputs.teamplay, inputs.teammates, inputs.frag_penalty_flag);
    if penalty > 0 {
        return -penalty;
    }
    let mut score = 1i32;
    // Carrier kill: no bonus inside the 2s pickup window.
    if inputs.victim_carries
        && inputs.victim_team != inputs.attacker_team
        && !ctf_carrier_no_bonus(inputs.flag_since, time)
    {
        score += 2;
    }
    // Carrier guard timer.
    if inputs.last_hurt_carrier + 4.0 > time && !inputs.teammate_carries {
        score += 2;
    }
    if inputs.carrier_defend {
        score += 1;
    }
    if inputs.flag_defend {
        score += 1;
    }
    score
}

/// Live `scoreDeath` over the actor table: victim/attacker scores, carrier
/// windows, defend radii (carrier and flag, red second pass), death penalty.
pub fn score_death(
    game: &mut Q1EntityServices,
    ctx: &mut Q1AddonContext,
    services: &dyn Q1CtfServices,
    victim: u64,
    attacker: Option<u64>,
) {
    if !game.host.is_player(victim) {
        return;
    }
    if carried_flag(game, victim).is_some() {
        for player in game.entities.iter().map(|e| e.token).collect::<Vec<_>>() {
            if game.host.is_player(player) && live_team(game, player) != live_team(game, victim) {
                let _ = live_set(ctx, player, "lastHurtCarrier", -10.0);
            }
        }
    }
    if let Some(attacker_token) = attacker {
        if game.host.classname_of(attacker_token) == "teledeath" {
            if let Some(owner) = game.entity(attacker_token).and_then(|e| e.owner) {
                if game.host.is_player(owner) {
                    services.add_score(owner, 1);
                }
            }
            return;
        }
        if attacker_token == victim || !game.host.is_player(attacker_token) {
            services.add_score(victim, -1);
            return;
        }
    } else {
        services.add_score(victim, -1);
        return;
    }
    let attacker = attacker.unwrap_or(0);
    let team = live_team(game, attacker);
    let teammates = ctf_friendly_live(
        victim == attacker,
        live_last_team(ctx, victim),
        live_last_team(ctx, attacker),
    );
    let teamplay = live_teamplay(ctx, attacker);
    if teamplay == 2 && team.is_some() && team == live_team(game, victim) {
        services.add_score(attacker, -1);
        return;
    }
    let penalty = ctf_frag_penalty(teamplay, teammates, (teamplay & 8) != 0);
    if penalty > 0 {
        services.add_score(attacker, -penalty);
    } else {
        services.add_score(attacker, 1);
        if carried_flag(game, victim).is_some() && live_team(game, victim) != team {
            let _ = live_set(ctx, attacker, "lastFraggedCarrier", f(game.time));
            if !ctf_carrier_no_bonus(live_number(ctx, victim, "flagSince"), game.time) {
                services.add_score(attacker, 2);
                emit(
                    game,
                    "message",
                    "$qc_ctf_kill_carrier",
                    Some(attacker),
                    [0.0, 0.0, 0.0],
                );
            }
        }
        // Defend passes: `carrier_bonus` starts false before the danger-protect check
        // (`client.qc:1576-1587`) so aggressive carrier defense prevents double-dipping.
        let mut carrier_bonus = false;
        if live_number(ctx, victim, "lastHurtCarrier") + 4.0 > game.time
            && carried_flag(game, attacker).is_none()
        {
            services.add_score(attacker, 2);
            emit(
                game,
                "announce",
                "$qc_ks_defends_carrier_aggressive",
                Some(attacker),
                [0.0, 0.0, 0.0],
            );
            carrier_bonus = true;
        }
        let mut flag_bonus = false;
        let attacker_center = game
            .entity(attacker)
            .map(|e| center_of(e.origin, e.bounds_min, e.bounds_max))
            .unwrap_or([0.0, 0.0, 0.0]);
        let victim_center = game
            .entity(victim)
            .map(|e| center_of(e.origin, e.bounds_min, e.bounds_max))
            .unwrap_or([0.0, 0.0, 0.0]);
        for (pass, center) in [attacker_center, victim_center].iter().enumerate() {
            if !carrier_bonus {
                for player in game.entities.iter().map(|e| e.token).collect::<Vec<_>>() {
                    if !game.host.is_player(player)
                        || services.observer(player)
                        || player == attacker
                    {
                        continue;
                    }
                    if live_team(game, player) != team || carried_flag(game, player).is_none() {
                        continue;
                    }
                    let player_center = game
                        .entity(player)
                        .map(|e| center_of(e.origin, e.bounds_min, e.bounds_max))
                        .unwrap_or([0.0, 0.0, 0.0]);
                    if vlen(vsub(player_center, *center)) <= CTF_DEFEND_RADIUS {
                        services.add_score(attacker, 1);
                        emit(
                            game,
                            "announce",
                            "$qc_ks_defends_carrier",
                            Some(attacker),
                            *center,
                        );
                        carrier_bonus = true;
                        break;
                    }
                }
            }
            let second_flag = !flag_bonus || (team == Some("red") && pass == 1);
            if second_flag {
                if let Some(flag) = team.and_then(|t| home_flag(game, t)) {
                    let flag_center = game
                        .entity(flag)
                        .map(|e| center_of(e.origin, e.bounds_min, e.bounds_max))
                        .unwrap_or([0.0, 0.0, 0.0]);
                    let flag_solid = game
                        .entity(flag)
                        .map(|e| e.solid.as_str() != "none")
                        .unwrap_or(false);
                    if flag_solid && vlen(vsub(flag_center, *center)) <= CTF_DEFEND_RADIUS {
                        services.add_score(attacker, 1);
                        emit(
                            game,
                            "announce",
                            "$qc_ks_defends_flag",
                            Some(attacker),
                            *center,
                        );
                        flag_bonus = true;
                    }
                }
            }
        }
    }
    // Death penalty: teammate kill under teamplay>=0 pays.
    if teamplay >= 0 && teammates && (teamplay & 16) != 0 {
        emit(
            game,
            "ctf-teamkill",
            "direct",
            Some(attacker),
            [0.0, 0.0, 0.0],
        );
        let _ = game.damage(attacker, attacker, Some(attacker), 1000.0, "direct");
        services.add_score(attacker, 1);
    }
}

/// Teamplay word for `score_death` (host seam, default 0).
pub fn live_teamplay(ctx: &Q1AddonContext, actor: u64) -> i32 {
    ctx.player_number(actor, "ctf.teamplay") as i32
}

/// `ctf:team_damage` markers (no in-crate damage-effects registry).
pub fn combat_markers() -> &'static [&'static str] {
    &["ctf:team_damage"]
}

// ---- scoring.ts `registerCombat` damage-effects pipeline ----
//
// The crate has no `registerDamageSourceEffects` registry, so the four
// TS effects run as ordered free functions over live actors. The
// orchestrator calls `ctf_pipeline_before_quad`,
// `ctf_pipeline_before_health` and `ctf_pipeline_after_quad` in TS
// effect order around its damage seam; `register_ctf_combat_live`
// installs the named entry points for the same gates.

/// `registerCombat` beforeQuad: falling damage is cancelled while the
/// grapple pulls.
pub fn ctf_pipeline_before_quad(falling: bool, grapple_pulling: bool) -> bool {
    falling && grapple_pulling
}

/// `registerCombat` armorAllowed: teammates are denied armor under
/// Armor-Protect (negative teamplay, the lobby, or non-teammates pass).
pub fn ctf_pipeline_armor_allowed(teamplay: i32, start_map: bool, teammates: bool) -> bool {
    ctf_armor_allowed(teamplay, start_map, teammates)
}

/// `registerCombat` protectionApplies: the target's team must match its
/// last team.
pub fn ctf_pipeline_protection_applies(team: Option<&str>, last_team: Option<&str>) -> bool {
    team == last_team
}

/// `registerCombat` beforeHealth decision: teammates are denied health
/// damage under Health-Protect (return false); reflects fire under
/// Mirror-Damage. The reflect itself is host-routed via `game.damage`.
pub fn ctf_pipeline_before_health(teamplay: i32, start_map: bool, teammates: bool) -> bool {
    if teamplay < 0 || start_map || !teammates {
        return true;
    }
    (teamplay & 1) == 0
}

/// Live `registerCombat` beforeHealth: reflect under Mirror-Damage, then
/// the Health-Protect allow verdict.
pub fn ctf_apply_before_health(
    game: &mut Q1EntityServices,
    _target: u64,
    inflictor: Option<u64>,
    attacker: Option<u64>,
    damage: f64,
    teamplay: i32,
    start_map: bool,
    teammates: bool,
) -> bool {
    let allowed = ctf_pipeline_before_health(teamplay, start_map, teammates);
    // TS reflects whenever the friendly gate passed and Mirror-Damage is
    // set, even when Health-Protect is unset (which then allows damage).
    let friendly_pass = teamplay >= 0 && !start_map && teammates;
    if friendly_pass && attacker.is_some() && (teamplay & 4) != 0 {
        let attacker_token = attacker.unwrap_or(0);
        let source = inflictor.unwrap_or_else(|| game.world_token.unwrap_or(attacker_token));
        let _ = game.damage(
            attacker_token,
            source,
            Some(attacker_token),
            damage,
            "direct",
        );
    }
    allowed
}

/// `registerRunes` afterQuad: strength doubles, resistance halves (the
/// resistance body sound and the carrier-hurt marker are live emits).
pub fn ctf_pipeline_after_quad(
    amount: f64,
    attacker_rune: Option<&str>,
    target_rune: Option<&str>,
) -> f64 {
    let mut amount = rune_strength_amount(amount, attacker_rune);
    amount = f(amount);
    rune_resistance_amount(amount, target_rune)
}

/// Live `registerRunes` afterQuad: rune amounts plus the
/// `lastHurtCarrier` marker when hurting an opposing carrier.
pub fn ctf_apply_after_quad(
    game: &mut Q1EntityServices,
    ctx: &mut Q1AddonContext,
    target: u64,
    attacker: Option<u64>,
    amount: f64,
) -> f64 {
    let result = ctf_pipeline_after_quad(
        amount,
        attacker.and_then(|a| rune_of(game, a)),
        rune_of(game, target),
    );
    if let Some(attacker_token) = attacker {
        if game.host.is_player(attacker_token)
            && carried_flag(game, target).is_some()
            && live_last_team(ctx, attacker_token) != live_last_team(ctx, target)
            && live_last_team(ctx, target).is_some()
        {
            let _ = live_set(ctx, attacker_token, "lastHurtCarrier", f(game.time));
        }
    }
    result
}

/// `registerCombat` + `registerRunes` damage-effects entry points
/// (`ctf:team_damage` / `ctf:runes`): stateless gates over live fields;
/// the orchestrator/feeds call the `ctf_apply_*` fns in effect order.
pub fn register_ctf_combat_live(game: &mut Q1EntityServices) -> Result<(), String> {
    for name in ["ctf:team_damage", "ctf:runes"] {
        game.named.register(name, {
            let mut handlers = Q1CallbackHandlers::none();
            handlers.action = Some(Arc::new(|_game, _token| Ok(())));
            handlers
        })?;
    }
    Ok(())
}

// ---- drops.ts ----

/// `ammoTypes` toss table (ammo, limit, owning weapons).
pub const CTF_AMMO_TYPES: [(&str, usize, &[&str]); 4] = [
    (
        "q1:ammo/shells",
        20,
        &["q1:weapon/shotgun", "q1:weapon/supershotgun"],
    ),
    (
        "q1:ammo/nails",
        20,
        &["q1:weapon/nailgun", "q1:weapon/supernailgun"],
    ),
    (
        "q1:ammo/rockets",
        10,
        &["q1:weapon/grenadelauncher", "q1:weapon/rocketlauncher"],
    ),
    ("q1:ammo/cells", 20, &["q1:weapon/lightning"]),
];

/// Tossable `weapons` table (item, classname, model, HUD name).
pub const CTF_TOSS_WEAPONS: [(&str, &str, &str, &str); 6] = [
    (
        "q1:weapon/supershotgun",
        "weapon_supershotgun",
        "g_shot",
        "Double-barrelled Shotgun",
    ),
    ("q1:weapon/nailgun", "weapon_nailgun", "g_nail", "nailgun"),
    (
        "q1:weapon/supernailgun",
        "weapon_supernailgun",
        "g_nail2",
        "Super Nailgun",
    ),
    (
        "q1:weapon/grenadelauncher",
        "weapon_grenadelauncher",
        "g_rock",
        "Grenade Launcher",
    ),
    (
        "q1:weapon/rocketlauncher",
        "weapon_rocketlauncher",
        "g_rock2",
        "Rocket Launcher",
    ),
    (
        "q1:weapon/lightning",
        "weapon_lightning",
        "g_light",
        "Thunderbolt",
    ),
];

/// `tossAmmo` eligibility: selected weapon owns the type, else any held
/// weapon of the type qualifies. Returns (ammo, toss count) pairs.
pub fn toss_ammo_selection(
    selected: Option<&str>,
    held: &[(&str, usize)],
) -> Vec<(&'static str, usize)> {
    let mut out = Vec::new();
    for (ammo, _, weapons) in CTF_AMMO_TYPES {
        let owns_selected = selected
            .map(|weapon| weapons.contains(&weapon))
            .unwrap_or(false);
        if !owns_selected {
            let any_held = weapons.iter().any(|weapon| {
                held.iter()
                    .any(|(item, count)| *item == *weapon && *count > 0)
            });
            if any_held {
                continue;
            }
        }
        let have = held
            .iter()
            .find(|(item, _)| *item == ammo)
            .map(|(_, count)| *count)
            .unwrap_or(0);
        let limit = ctf_ammo_limit(ammo).unwrap_or(0);
        let count = limit.min(have);
        if count > 0 {
            out.push((ammo, count));
        }
    }
    out
}

/// `tossWeapon` definition for a held weapon item.
pub fn toss_weapon_definition(item: &str) -> Option<(&'static str, &'static str, &'static str)> {
    CTF_TOSS_WEAPONS
        .iter()
        .find(|(held, _, _, _)| *held == item)
        .map(|(held, classname, model, _)| (*classname, *model, *held))
}

/// `tossWeapon` gate: deathmatch 1 only.
pub fn toss_weapon_allowed(deathmatch: i32) -> bool {
    deathmatch == 1
}

/// `launch` velocity: aim forward at 500.
pub fn drop_launch_velocity(forward: [f64; 3]) -> [f64; 3] {
    vscale(vnorm(forward), CTF_DROP_SPEED)
}

/// `launch` origin: 16 above the thrower.
pub fn drop_launch_origin(origin: [f64; 3]) -> [f64; 3] {
    vadd(origin, [0.0, 0.0, 16.0])
}

/// Backpack touch grace (thrower locked out while >118s remain).
pub fn backpack_grace_ok(next_think: f64, time: f64, same_actor: bool) -> bool {
    !(same_actor && next_think - time > CTF_BACKPACK_GRACE)
}

/// Weapon touch grace (>119s remain).
pub fn weapon_grace_ok(next_think: f64, time: f64, same_actor: bool) -> bool {
    !(same_actor && next_think - time > CTF_WEAPON_GRACE)
}

/// Register drop touches (emit-stub handlers over live fields).
pub fn register_ctf_drops_live(game: &mut Q1EntityServices) -> Result<(), String> {
    game.named.register("ctf:backpack_touch", {
        let mut handlers = Q1CallbackHandlers::none();
        handlers.touch = Some(Arc::new(|game, token, other, _normal| {
            let owner = game.entity(token).and_then(|e| e.owner).unwrap_or(0);
            let next_think = game.entity(token).map(|e| e.next_think).unwrap_or(0.0);
            if !game.host.is_player(other)
                || game.host.health_of(other) <= 0.0
                || !backpack_grace_ok(next_think, game.time, owner == other)
            {
                return Ok(());
            }
            emit(
                game,
                "ctf-backpack-grant",
                "backpack",
                Some(other),
                game.entity(token)
                    .map(|e| e.origin)
                    .unwrap_or([0.0, 0.0, 0.0]),
            );
            game.remove(token)
        }));
        handlers
    })?;
    game.named.register("ctf:weapon_touch", {
        let mut handlers = Q1CallbackHandlers::none();
        handlers.touch = Some(Arc::new(|game, token, other, _normal| {
            let owner = game.entity(token).and_then(|e| e.owner).unwrap_or(0);
            let next_think = game.entity(token).map(|e| e.next_think).unwrap_or(0.0);
            if !game.host.is_player(other)
                || !weapon_grace_ok(next_think, game.time, owner == other)
            {
                return Ok(());
            }
            let item = game
                .entity(token)
                .map(|e| e.text("ctf.weapon"))
                .unwrap_or_default();
            emit(
                game,
                "ctf-weapon-grant",
                &item,
                Some(other),
                game.entity(token)
                    .map(|e| e.origin)
                    .unwrap_or([0.0, 0.0, 0.0]),
            );
            game.remove(token)
        }));
        handlers
    })?;
    Ok(())
}

// ---- arsenal.ts ----

/// `spawnArsenal` grant row (item, count, capacity).
pub struct ArsenalGrant {
    pub item: &'static str,
    pub count: i32,
    pub capacity: i32,
}

/// `spawnArsenal` full grant list (weapons, ammo, runes/keys zeroed, armor).
pub fn spawn_arsenal_grants(
    start_map: bool,
    native_grapple: bool,
    teamplay: i32,
) -> Vec<ArsenalGrant> {
    let mut grants = vec![
        ArsenalGrant {
            item: "q1:key/silver",
            count: 0,
            capacity: 1,
        },
        ArsenalGrant {
            item: "q1:key/gold",
            count: 0,
            capacity: 1,
        },
    ];
    for rune in CTF_RUNES {
        grants.push(ArsenalGrant {
            item: ctf_rune_item(rune),
            count: 0,
            capacity: 1,
        });
    }
    for weapon in [
        "axe",
        "shotgun",
        "supershotgun",
        "nailgun",
        "supernailgun",
        "grenadelauncher",
        "rocketlauncher",
        "lightning",
    ] {
        let count = if weapon == "axe" || (weapon == "shotgun" && !start_map) {
            1
        } else {
            0
        };
        grants.push(ArsenalGrant {
            item: weapon_item_of(weapon),
            count,
            capacity: 1,
        });
    }
    grants.push(ArsenalGrant {
        item: "q1:ammo/shells",
        count: if start_map { 0 } else { 40 },
        capacity: 100,
    });
    grants.push(ArsenalGrant {
        item: "q1:ammo/nails",
        count: 0,
        capacity: 200,
    });
    grants.push(ArsenalGrant {
        item: "q1:ammo/rockets",
        count: 0,
        capacity: 100,
    });
    grants.push(ArsenalGrant {
        item: "q1:ammo/cells",
        count: 0,
        capacity: 100,
    });
    let grapple = native_grapple && !start_map && (teamplay & CTF_DISABLE_GRAPPLE) == 0;
    grants.push(ArsenalGrant {
        item: CTF_GRAPPLE_ITEM,
        count: if grapple { 1 } else { 0 },
        capacity: 1,
    });
    grants
}

fn weapon_item_of(weapon: &str) -> &'static str {
    match weapon {
        "axe" => "q1:weapon/axe",
        "shotgun" => "q1:weapon/shotgun",
        "supershotgun" => "q1:weapon/supershotgun",
        "nailgun" => "q1:weapon/nailgun",
        "supernailgun" => "q1:weapon/supernailgun",
        "grenadelauncher" => "q1:weapon/grenadelauncher",
        "rocketlauncher" => "q1:weapon/rocketlauncher",
        "lightning" => "q1:weapon/lightning",
        _ => "q1:weapon/axe",
    }
}

/// `spawnArsenal` spawn armor (50 green, or none in the lobby).
pub fn spawn_armor(start_map: bool) -> Option<(i32, f64, &'static str)> {
    if start_map {
        None
    } else {
        Some((50, 0.3, "q1:item_armor1"))
    }
}

/// `spawnArsenal` starting weapon.
pub fn spawn_weapon(start_map: bool) -> &'static str {
    if start_map {
        "axe"
    } else {
        "shotgun"
    }
}

/// Live `spawnArsenal` (`arsenal.ts` `spawnArsenal`): powerup clear, the
/// grant list from [`spawn_arsenal_grants`], spawn armor and the starting
/// weapon. Inventory writes are host emits; armor uses the crate ledger.
pub fn apply_spawn_arsenal(
    game: &mut Q1EntityServices,
    actor: u64,
    start_map: bool,
    native_grapple: bool,
    teamplay: i32,
) {
    emit(game, "ctf-clear-powerups", "", Some(actor), [0.0, 0.0, 0.0]);
    for grant in spawn_arsenal_grants(start_map, native_grapple, teamplay) {
        emit(
            game,
            "inventory-grant",
            &format!("{} {} {}", grant.item, grant.count, grant.capacity),
            Some(actor),
            [0.0, 0.0, 0.0],
        );
    }
    match spawn_armor(start_map) {
        Some((points, absorption, item)) => {
            game.set_armor(actor, points as f64, absorption);
            emit(game, "armor-grant", item, Some(actor), [0.0, 0.0, 0.0]);
        }
        None => game.set_armor(actor, 0.0, 0.0),
    }
    emit(
        game,
        "select-weapon",
        spawn_weapon(start_map),
        Some(actor),
        [0.0, 0.0, 0.0],
    );
}

/// `grappleAttack` gate (native, declared, prepared; awaited by the session).
pub fn grapple_attack_allowed(
    native: bool,
    grapple_selected: bool,
    attack: bool,
    observer: bool,
    health: f64,
) -> bool {
    native && grapple_selected && attack && !observer && health > 0.0
}

/// `characterPose`: (axe pose, character frame) for the live weapon state.
pub fn character_pose(
    grapple_selected: bool,
    native: bool,
    weapon_frame: u32,
    hook_present: bool,
    time_since_fired: f64,
    selected_weapon: Option<&str>,
) -> (bool, Option<u32>) {
    if !native || !grapple_selected {
        return (selected_weapon == Some("q1:weapon/axe"), None);
    }
    if hook_present || weapon_frame != 0 {
        return (
            true,
            threewave_pose_frame(weapon_frame, hook_present, time_since_fired),
        );
    }
    (true, None)
}

/// Haste nail speed under the haste rune (doubled).
pub fn haste_nail_speed(haste: bool, speed: f64) -> f64 {
    if haste {
        CTF_HASTE_NAIL_SPEED
    } else {
        speed
    }
}

/// Haste fire interval (`CTF_HASTE_INTERVALS` mapping).
pub fn haste_interval(weapon_item: &str) -> Option<f64> {
    ctf_haste_interval(weapon_item)
}

/// Pickup rank (`ctf:weapon_pickups`).
pub fn pickup_rank(weapon: &str) -> usize {
    ctf_weapon_rank(weapon)
}

/// Auto-switch suppression while grapple-pull holds (`weapon_pickups`).
pub fn auto_switch_allowed(on_grapple: bool, attack_held: bool, mode: &str, owned: bool) -> bool {
    if on_grapple && attack_held {
        return false;
    }
    match mode {
        "never" => false,
        "new" => !owned,
        _ => true,
    }
}

/// `ctf:rune_weapons` / `ctf:weapon_pickups` marker names (no in-crate
/// weapon-rule registry; the orchestrator gates fire/ammo/rank itself).
pub fn arsenal_markers() -> &'static [&'static str] {
    &["ctf:rune_weapons", "ctf:weapon_pickups"]
}

/// `ctf:grapple` availability for weapon registration.
pub fn grapple_weapon_available(teamplay: i32) -> bool {
    (teamplay & CTF_DISABLE_GRAPPLE) == 0
}

// ---- maps.ts ----

/// `mapFrame` next-map rotation over CTF1..=9.
pub fn next_map(current: &str) -> &'static str {
    ctf_next_map(current)
}

/// Start-map check (`start` / `ctfstart`).
pub fn is_start_map(map_name: &str) -> bool {
    map_name == "start" || map_name == "ctfstart"
}

/// `mapFrame` verdict.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MapFrameVerdict {
    Idle,
    NextLevel(String),
    StartVotePending,
}

/// `mapFrame`: lobby vote timer or live timelimit/fraglimit end.
pub fn map_frame_verdict(
    intermission: bool,
    pregame_over: bool,
    start_map: bool,
    leader: Option<&str>,
    vote_exit_at: f64,
    time: f64,
    timelimit: f64,
    fraglimit: f64,
    red: i64,
    blue: i64,
    current_map: &str,
) -> MapFrameVerdict {
    if intermission || pregame_over {
        return MapFrameVerdict::Idle;
    }
    if start_map {
        if let Some(voted) = leader {
            if vote_exit_at != 0.0 && time > vote_exit_at {
                return MapFrameVerdict::NextLevel(voted.to_string());
            }
        }
        return MapFrameVerdict::StartVotePending;
    }
    let time_limit = timelimit * 60.0;
    let hit_time = time_limit != 0.0 && time >= time_limit;
    let hit_frag = fraglimit != 0.0 && (red as f64 >= fraglimit || blue as f64 >= fraglimit);
    if hit_time || hit_frag {
        return MapFrameVerdict::NextLevel(next_map(current_map).to_string());
    }
    MapFrameVerdict::Idle
}

/// `voteTouch` leader election: best other by count, ties fall to the
/// trigger on a coin flip.
pub fn vote_leader(counts: &[u64], trigger_index: usize, coin: f64) -> usize {
    let mut best: Option<usize> = None;
    let mut best_count = 0u64;
    for (index, count) in counts.iter().enumerate() {
        if index == trigger_index {
            continue;
        }
        if *count > best_count {
            best = Some(index);
            best_count = *count;
        }
    }
    match best {
        None => trigger_index,
        Some(leader) => {
            if counts[trigger_index] > counts[leader]
                || (counts[trigger_index] == counts[leader] && coin > 0.5)
            {
                trigger_index
            } else {
                leader
            }
        }
    }
}

/// `registerMaps` monster-strip classnames (removed in CTF maps).
pub const CTF_REMOVED_MONSTERS: [&str; 16] = [
    "monster_army",
    "monster_dog",
    "monster_ogre",
    "monster_ogre_marksman",
    "monster_knight",
    "monster_hell_knight",
    "monster_wizard",
    "monster_demon1",
    "monster_shambler",
    "monster_zombie",
    "monster_tarbaby",
    "monster_fish",
    "monster_enforcer",
    "monster_shalrath",
    "monster_boss",
    "monster_oldone",
];

/// `trigger_changelevel` gate (`noexit` 1/2).
pub fn changelevel_allowed(noexit: f64, start_map: bool) -> bool {
    noexit != 1.0 && !(noexit == 2.0 && !start_map)
}

/// Register CTF map triggers/spawns (emit-stub handlers over live fields).
pub fn register_ctf_maps_live(game: &mut Q1EntityServices) -> Result<(), String> {
    game.named.register("ctf:nextlevel", {
        let mut handlers = Q1CallbackHandlers::none();
        handlers.action = Some(Arc::new(|game, token| {
            let map = game
                .entity(token)
                .map(|e| e.text("map"))
                .unwrap_or_default();
            emit(game, "next-level", &map, Some(token), [0.0, 0.0, 0.0]);
            game.remove(token)
        }));
        handlers
    })?;
    game.named.register("ctf:frame", {
        let mut handlers = Q1CallbackHandlers::none();
        handlers.action = Some(Arc::new(|_game, _token| Ok(())));
        handlers
    })?;
    game.named.register("ctf:vote_touch", {
        let mut handlers = Q1CallbackHandlers::none();
        handlers.touch = Some(Arc::new(|game, token, other, _normal| {
            if !game.host.is_player(other) || game.host.health_of(other) <= 0.0 {
                return Ok(());
            }
            let target = game
                .entity(token)
                .map(|e| e.target.clone())
                .unwrap_or_default();
            let spot = game.find(&target).into_iter().next();
            emit(
                game,
                "ctf-vote",
                &target,
                Some(other),
                spot.and_then(|s| game.entity(s))
                    .map(|e| e.origin)
                    .unwrap_or([0.0, 0.0, 0.0]),
            );
            Ok(())
        }));
        handlers
    })?;
    game.named.register("ctf:changelevel_touch", {
        let mut handlers = Q1CallbackHandlers::none();
        handlers.touch = Some(Arc::new(|game, token, other, _normal| {
            if !game.host.is_player(other) {
                return Ok(());
            }
            let map = game
                .entity(token)
                .map(|e| e.text("map"))
                .unwrap_or_default();
            emit(
                game,
                "ctf-changelevel",
                &map,
                Some(other),
                game.entity(token)
                    .map(|e| e.origin)
                    .unwrap_or([0.0, 0.0, 0.0]),
            );
            Ok(())
        }));
        handlers
    })?;
    game.register_spawn(
        "info_vote_destination",
        Arc::new(|game, token| {
            if let Some(actor) = game.entity_mut(token) {
                actor.mangle = actor.angles;
                actor.model.clear();
                actor.angles = [0.0, 0.0, 0.0];
                actor.origin = vadd(actor.origin, [0.0, 0.0, 27.0]);
            }
            Ok(())
        }),
    )?;
    game.register_spawn(
        "trigger_voteexit",
        Arc::new(|game, token| {
            crate::q1_addon_context::Q1AddonContext::init_trigger(game, token);
            if let Some(actor) = game.entity_mut(token) {
                actor.count = 0.0;
                actor.touch = Some("ctf:vote_touch".to_string());
            }
            Ok(())
        }),
    )?;
    {
        let changelevel = Arc::new(|game: &mut Q1EntityServices, token: u64| {
            crate::q1_addon_context::Q1AddonContext::init_trigger(game, token);
            if let Some(actor) = game.entity_mut(token) {
                actor.touch = Some("ctf:changelevel_touch".to_string());
            }
            Ok(())
        });
        if game.has_spawn("trigger_changelevel") {
            game.replace_spawn("trigger_changelevel", changelevel)?;
        } else {
            game.register_spawn("trigger_changelevel", changelevel)?;
        }
    }
    game.register_spawn(
        "func_ctf_wall",
        Arc::new(|game, token| {
            if let Some(actor) = game.entity_mut(token) {
                actor.solid = "bsp".to_string();
                actor.movement = "push".to_string();
                actor.angles = [0.0, 0.0, 0.0];
            }
            Ok(())
        }),
    )?;
    for classname in ["info_player_team1", "info_player_team2"] {
        game.register_spawn(classname, Arc::new(|_game, _token| Ok(())))?;
    }
    game.register_spawn(
        "info_player_deathmatch",
        Arc::new(|game, _token| {
            // TS: `deathmatch != 0` triggers `startRunes`.
            if game.deathmatch != 0 {
                let start_map = game.map_name == "start" || game.map_name == "ctfstart";
                start_runes(game, start_map);
            }
            Ok(())
        }),
    )?;
    for classname in CTF_REMOVED_MONSTERS {
        let remove = Arc::new(|game: &mut Q1EntityServices, token: u64| game.remove(token));
        if game.has_spawn(classname) {
            game.replace_spawn(classname, remove)?;
        } else {
            game.register_spawn(classname, remove)?;
        }
    }
    Ok(())
}

// ---- teams.ts ----

/// `setTeam`: team trait + last-team word + color (emit).
pub fn set_team(
    game: &mut Q1EntityServices,
    ctx: &mut Q1AddonContext,
    actor: u64,
    team: Option<&str>,
) {
    live_set_team(game, actor, team.unwrap_or(""));
    let number = crate::q1_addon_ctf::ctf_team_number(team) as f64;
    let _ = live_set(ctx, actor, "lastteam", number);
    let color = if team.is_none() {
        0
    } else {
        (number as i32 - 1).max(0)
    };
    emit(
        game,
        "team-color",
        &format!("{color}"),
        Some(actor),
        [0.0, 0.0, 0.0],
    );
}

/// `checkTeam`: rebalance by live team counts.
pub fn check_team(game: &mut Q1EntityServices, ctx: &mut Q1AddonContext, actor: u64) {
    let (mut red, mut blue) = (0i32, 0i32);
    for entity in &game.entities {
        if entity.token == actor {
            continue;
        }
        match entity.text("ctf.team").as_str() {
            "red" => red += 1,
            "blue" => blue += 1,
            _ => {}
        }
    }
    let team = ctf_check_team(red, blue, game.host.random());
    set_team(game, ctx, actor, Some(team));
}

/// `checkTeamLock` verdict.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TeamLock {
    Idle,
    BecomeObserver,
    Recolor,
    Disconnect,
    KillSelfRestore,
    KillSelfRebalance,
    Rebalance,
}

/// `checkTeamLock` pure gate over the session words.
pub fn check_team_lock(
    teamplay: i32,
    observer: bool,
    start_map: bool,
    lastteam: f64,
    stuff_color: f64,
    current: Option<&str>,
    static_teams: bool,
    suicide_count: f64,
) -> TeamLock {
    if teamplay < 0 {
        return TeamLock::Idle;
    }
    if observer || start_map {
        return TeamLock::Recolor;
    }
    if stuff_color != 0.0 {
        return TeamLock::Recolor;
    }
    if crate::q1_addon_ctf::ctf_team_number(current) as f64 == lastteam {
        return TeamLock::Idle;
    }
    if (teamplay & 64) != 0 && lastteam >= 0.0 {
        if crate::q1_addon_ctf::ctf_number_team(lastteam as i32).is_some() {
            return if suicide_count > 3.0 {
                TeamLock::Disconnect
            } else {
                TeamLock::KillSelfRestore
            };
        }
        return TeamLock::KillSelfRebalance;
    }
    if lastteam > 0.0 {
        return TeamLock::KillSelfRebalance;
    }
    let _ = static_teams;
    TeamLock::Rebalance
}

/// `spawnPoint` classname for a player (testplayerstart/coop shortcuts).
pub fn spawn_point_classname(
    start_map: bool,
    killed: i32,
    team: Option<&str>,
    coop: bool,
    deathmatch: i32,
) -> &'static str {
    if coop || deathmatch == 0 {
        return "info_player_start";
    }
    ctf_spawn_classname(start_map, killed, team)
}

/// `spawnPoint` rotation step: next index after `last` (wrapping).
pub fn spawn_rotation(last: Option<usize>, len: usize) -> Option<usize> {
    if len == 0 {
        return None;
    }
    match last {
        Some(index) => Some((index + 1) % len),
        None => Some(0),
    }
}

/// `observerImpulse` routing (100..=104 plus letter impulses).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImpulseRoute {
    NotConsumed,
    TeamsLocked,
    JoinRed,
    JoinBlue,
    JoinAuto,
    BecomeObserver,
    NoWeapon,
}

/// `observerImpulse` gate: 100..=104, or 1..=3/jump for legacy observers.
pub fn impulse_route(
    impulse: i32,
    prompt_supported: bool,
    observer: bool,
    jump: bool,
    static_teams: bool,
) -> ImpulseRoute {
    let in_range = ctf_observer_impulse(impulse);
    let legacy = !prompt_supported && observer && ((1..=3).contains(&impulse) || jump);
    if !in_range && !legacy {
        return ImpulseRoute::NotConsumed;
    }
    if impulse == 100 && static_teams {
        return ImpulseRoute::TeamsLocked;
    }
    match impulse {
        1 | 101 => ImpulseRoute::JoinRed,
        2 | 102 => ImpulseRoute::JoinBlue,
        3 | 103 => ImpulseRoute::JoinAuto,
        100 | 104 => ImpulseRoute::BecomeObserver,
        _ if legacy && jump => ImpulseRoute::JoinAuto,
        _ => ImpulseRoute::NotConsumed,
    }
}

/// Vote-teleport velocity/scheduling (`voteTeleport`).
pub fn vote_teleport_velocity(target_angles: [f64; 3]) -> [f64; 3] {
    vscale(basis_q1(target_angles).forward, CTF_VOTE_TELEPORT_SPEED)
}

pub const VOTE_TELEPORT_DELAY: f64 = CTF_VOTE_TELEPORT_DELAY;
pub const VOTE_EXIT_LEAD: f64 = CTF_VOTE_EXIT_LEAD;

// ---- observer.ts ----

/// Observer bounds half-extent (becomeObserver shrink).
pub const OBSERVER_BOUNDS: f64 = 12.0;

/// Observer scan radius.
pub const OBSERVER_SCAN_RADIUS: f64 = 75.0;

/// `becomeObserver`: 999 health, untouchable, shrunken bounds.
pub fn become_observer(game: &mut Q1EntityServices, actor: u64) -> Result<(), String> {
    emit(game, "observer", "1", Some(actor), [0.0, 0.0, 0.0]);
    if let Some(entity) = game.entity_mut(actor) {
        entity
            .fields
            .insert("health".to_string(), format!("{}", OBSERVER_HEALTH));
        entity.bounds_min = [-OBSERVER_BOUNDS, -OBSERVER_BOUNDS, -OBSERVER_BOUNDS];
        entity.bounds_max = [OBSERVER_BOUNDS, OBSERVER_BOUNDS, OBSERVER_BOUNDS];
    }
    Ok(())
}

/// Observer door/teleporter facing gate (QC unassigned-normalize quirk).
pub fn teleporter_accept(dot: f64) -> bool {
    observer_teleport_accepts(dot)
}

/// Observer `throughDoor`: wrap through the face the viewer exits.
pub fn door_wrap(
    door_min: [f64; 3],
    door_max: [f64; 3],
    body_min: [f64; 3],
    body_max: [f64; 3],
    origin: [f64; 3],
) -> Option<[f64; 3]> {
    let (low, high) = (door_min, door_max);
    let inside = |axis: usize| {
        low[axis] + OBSERVER_DOOR_MARGIN < body_min[axis]
            && body_max[axis] < high[axis] - OBSERVER_DOOR_MARGIN
    };
    if inside(0) && inside(1) {
        if origin[2] < low[2] {
            return Some([origin[0], origin[1], high[2] + OBSERVER_DOOR_OVERSHOOT]);
        }
        if origin[2] > high[2] {
            return Some([origin[0], origin[1], low[2] - OBSERVER_DOOR_OVERSHOOT]);
        }
    } else if inside(0) && inside(2) {
        if origin[1] < low[1] {
            return Some([origin[0], high[1] + OBSERVER_DOOR_OVERSHOOT, origin[2]]);
        }
        if origin[1] > high[1] {
            return Some([origin[0], low[1] - OBSERVER_DOOR_OVERSHOOT, origin[2]]);
        }
    } else if inside(1) && inside(2) {
        if origin[0] < low[0] {
            return Some([high[0] + OBSERVER_DOOR_OVERSHOOT, origin[1], origin[2]]);
        }
        if origin[0] > high[0] {
            return Some([low[0] - OBSERVER_DOOR_OVERSHOOT, origin[1], origin[2]]);
        }
    }
    None
}

/// Observer `observerFrame` velocity projection (forward clamp + strafe).
pub fn observer_velocity(
    view_angles: [f64; 3],
    velocity: [f64; 3],
    body_angles_x: f64,
) -> [f64; 3] {
    let forward = basis_q1(view_angles).forward;
    let horizontal = [forward[0], forward[1], 0.0];
    let cosine = vlen(horizontal);
    let inverse = if cosine == 0.0 { 0.0 } else { 1.0 / cosine };
    let facing = vscale(horizontal, inverse);
    let flat_velocity = [velocity[0], velocity[1], 0.0];
    let parallel = vscale(facing, vdot(facing, flat_velocity));
    let strafe = vsub(flat_velocity, parallel);
    let mut projected = vscale(
        forward,
        (if vdot(facing, flat_velocity) < 0.0 {
            -vlen(parallel)
        } else {
            vlen(parallel)
        }) * inverse,
    );
    projected[2] += velocity[2] * 0.75;
    let speed = vlen(projected);
    let maximum = 320.0 - 100.0 * forward[2];
    if speed > maximum && speed != 0.0 {
        projected = vscale(projected, maximum / speed);
    }
    if body_angles_x.abs() == 30.0 {
        projected[2] = -projected[2];
    }
    vadd(projected, strafe)
}

/// Observer scan: nearest solid hit gate within 75 units.
pub fn observer_scan_accept(distance: f64) -> bool {
    distance <= OBSERVER_SCAN_RADIUS
}

// ---- horde squads runtime leftovers (index.ts wave preparation) ----

/// `Q1Horde::prepare` wave composition (level/army/scale/bosses/elites/fodder).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HordeWave {
    pub wave: i64,
    pub level: i64,
    pub army: bool,
    pub scale: f64,
    pub bosses: i64,
    pub elites: i64,
    pub fodder: i64,
}

/// `prepare` math from the manager's wave/skill/player counts.
pub fn horde_wave_prepare(wave: i64, skill: i32, players: i64, bosses_in: i64) -> HordeWave {
    let level = wave
        + if skill >= 3 {
            6
        } else if skill >= 2 {
            3
        } else {
            0
        };
    let army = (level + 2) % 3 == 0;
    let scale = if players >= 4 {
        2.0
    } else if players >= 3 {
        1.5
    } else if players >= 2 {
        1.25
    } else {
        1.0
    };
    let bosses = if level % 3 == 0 {
        (level + 1) / 4
    } else if skill > 1 && !army && level > 9 {
        (level + 1) / 8
    } else {
        bosses_in
    };
    // elites = floor((ceil((level-1)/3) - floor(bosses/2)) * scale)
    let ceil_div = if level > 0 {
        (level - 1 + 2) / 3
    } else {
        (level - 1) / 3
    };
    let elites = ((ceil_div - bosses / 2) as f64 * scale).floor() as i64;
    let fodder = ((level + 2 - (bosses * 2 + elites)) as f64 * scale).floor() as i64;
    HordeWave {
        wave,
        level,
        army,
        scale,
        bosses,
        elites,
        fodder,
    }
}

/// Corpse fade alpha (`fadeCorpses`: 1 - elapsed since `fadeAt`).
pub fn horde_corpse_alpha(fade_at: f64, time: f64) -> f64 {
    if fade_at <= 0.0 || time < fade_at {
        return 0.0;
    }
    f(1.0 - (time - fade_at))
}

/// Killstreak payout (`afterPhysics`: ceil(spree^2 / 2) when spree > 1).
pub fn horde_streak_score(spree: i64) -> i64 {
    if spree > 1 {
        ((spree * spree) as f64 / 2.0).ceil() as i64
    } else {
        0
    }
}

/// `spawnMonster` classname mapping.
pub fn horde_monster_classname(kind: &str) -> &'static str {
    match kind {
        "grunt" => "monster_army",
        "hellknight" => "monster_hell_knight",
        "demon" => "monster_demon1",
        _ => "monster_zombie",
    }
}

/// `spawnMonster` drop offset above the spawn point.
pub fn horde_drop_offset(kind: &str) -> f64 {
    match kind {
        "demon" => 48.0,
        "ogre" | "shambler" | "shalrath" | "wizard" | "zombie" => 32.0,
        _ => 24.0,
    }
}

/// `target` uniform pick: first living player at/after the roll.
pub fn horde_pick_target(count: usize, roll: f64, no_target: &[bool]) -> Option<usize> {
    if count == 0 {
        return None;
    }
    let mut index = 0usize;
    for i in 0..count {
        index += 1;
        if roll <= index as f64 && !no_target.get(i).copied().unwrap_or(false) {
            return Some(i);
        }
    }
    None
}

/// `blocked`: official Y-only overlap (spawnflag 2 never blocks).
pub fn horde_spawn_blocked(
    spawnflags: i32,
    spawn_low: [f64; 3],
    spawn_high: [f64; 3],
    player_low: [f64; 3],
    player_high: [f64; 3],
) -> bool {
    if (spawnflags & 2) != 0 {
        return false;
    }
    player_high[0] > spawn_low[0]
        && player_low[0] < spawn_high[0]
        && player_high[1] > spawn_low[1]
        && player_low[1] < spawn_high[1]
}

#[cfg(test)]
mod parity_tests {
    use super::*;

    #[test]
    fn ctf_live_parity_toss_vote_regen_lock_and_impulse() {
        // #080: TossBackpack tosses selected ammo + ammo for UNOWNED weapons only.
        let held = [
            ("q1:weapon/shotgun", 1usize),
            ("q1:weapon/rocketlauncher", 1usize),
            ("q1:ammo/shells", 20),
            ("q1:ammo/nails", 15),
            ("q1:ammo/rockets", 8),
            ("q1:ammo/cells", 12),
        ];
        let tossed = toss_ammo_selection(Some("q1:weapon/shotgun"), &held);
        assert!(tossed.contains(&("q1:ammo/shells", 20)));
        assert!(tossed.contains(&("q1:ammo/nails", 15)));
        assert!(tossed.contains(&("q1:ammo/cells", 12)));
        assert!(!tossed.iter().any(|(a, _)| *a == "q1:ammo/rockets"));

        // #089: start_map vote returns voted leader map, not next_map(current_map).
        assert_eq!(
            map_frame_verdict(
                false,
                false,
                true,
                Some("ctf5"),
                10.0,
                12.0,
                0.0,
                0.0,
                0,
                0,
                "start"
            ),
            MapFrameVerdict::NextLevel("ctf5".to_string())
        );

        // #093: legacy observer impulse 3 and jump route to JoinAuto.
        assert_eq!(
            impulse_route(3, false, true, false, false),
            ImpulseRoute::JoinAuto
        );
        assert_eq!(
            impulse_route(0, false, true, true, false),
            ImpulseRoute::JoinAuto
        );

        // #098: Elder Magic regenerates armor as well as health (two 0.5s ticks = 1.0s).
        let tick = regenerate_tick_with_armor(Some("regeneration"), 100.0, 50.0, 0.3, 0.0, 5.0);
        assert!(tick.healed);
        assert_eq!(tick.delay, 1.0);

        // #106: start_map returns Recolor (not BecomeObserver), static teams checks lastteam legality.
        assert_eq!(
            check_team_lock(64, false, true, 0.0, 0.0, None, true, 0.0),
            TeamLock::Recolor
        );
        assert_eq!(
            check_team_lock(64, false, false, 5.0, 0.0, None, true, 0.0),
            TeamLock::KillSelfRestore
        );
    }
}
