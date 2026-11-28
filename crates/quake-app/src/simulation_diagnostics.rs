// SPDX-License-Identifier: GPL-2.0-or-later
//! Simulation diagnostics shell.
//! Port of `src/app/bootstrap/simulation/diagnostics.ts`
//! (`SimulationDiagnostics`: modes, tag/lmctf/deathball/horde views,
//! source, q1Services, grantArsenal, selectArsenalWeapon,
//! matchPlayer, movePlayer, recordAttack).

use std::collections::HashMap;

use quake_contracts::gameplay::AttackProvenance;
use quake_contracts::identity::{ActorId, OwnedActor};
use quake_contracts::math::Vec3;

use crate::sim_foreign_strategies::{DeathballRules, FlagMatchRules, HordeRules, TagRules};
use crate::sim_physics_player::PlayerMovementChange;
use crate::simulation_runtime::{SourceRuntime, SourceRuntimeKind};

/// Match modes view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MatchModes {
    pub tag: bool,
    pub lmctf: bool,
    pub ctf: bool,
    pub deathball: bool,
}

/// Source family view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceView {
    pub kind: String,
    pub q1_program: Option<String>,
    pub q1_edition: Option<String>,
}

/// `source()`.
pub fn diagnostics_source(runtime: &SourceRuntime) -> SourceView {
    let kind = match runtime.kind {
        SourceRuntimeKind::Loading => "loading",
        SourceRuntimeKind::Quakec => "quakec",
        SourceRuntimeKind::Q1 => "q1",
        SourceRuntimeKind::Q2 => "q2",
        SourceRuntimeKind::Q3 => "q3",
        SourceRuntimeKind::Q3Qvm => "q3-qvm",
        SourceRuntimeKind::Q2NativeClassic | SourceRuntimeKind::Q2NativeRerelease => "q2-native",
    }
    .to_string();
    let q1 = runtime.kind == SourceRuntimeKind::Q1;
    SourceView {
        kind,
        q1_program: if q1 {
            Some(runtime.product.clone())
        } else {
            None
        },
        q1_edition: if q1 {
            Some(runtime.edition.clone())
        } else {
            None
        },
    }
}

/// `grantArsenal`: false when no arsenal applies (non-source runtimes).
pub fn grant_arsenal(runtime: &SourceRuntime) -> bool {
    matches!(
        runtime.kind,
        SourceRuntimeKind::Q1 | SourceRuntimeKind::Q2 | SourceRuntimeKind::Q3
    )
}

/// `q1Services`: the Q1 source services are live only for the Q1 runtime.
pub fn q1_services_available(runtime: &SourceRuntime) -> bool {
    runtime.kind == SourceRuntimeKind::Q1
}

/// Derive match-mode flags from the runtime product token the host supplies.
/// `q1:ctf` / `q2:ctf` hint at CTF, `tag` at team mode, `lmctf` composite.
pub fn modes_for_runtime(runtime: &SourceRuntime) -> MatchModes {
    let token = runtime.product.to_ascii_lowercase();
    MatchModes {
        tag: token.contains("tag"),
        lmctf: token.contains("lmctf"),
        ctf: token.contains("ctf") || token.contains("team"),
        deathball: token.contains("deathball"),
    }
}

/// `selectArsenalWeapon` gate: only when a selected arsenal applies.
pub fn select_arsenal_weapon(runtime: &SourceRuntime, item: &str) -> Result<(), String> {
    if item.is_empty() {
        return Err("Arsenal item is required".to_string());
    }
    if !grant_arsenal(runtime) {
        return Err("No selected arsenal applies".to_string());
    }
    if !item.contains(':') {
        return Err(format!("Unknown arsenal item {item}: expected provider:id"));
    }
    Ok(())
}

/// `movePlayer` gate: Q2 teleport/noclip mutation the TS diagnostics exposes.
pub fn move_player_validation(origin: (f64, f64, f64)) -> Result<(), String> {
    if !origin.0.is_finite() || !origin.1.is_finite() || !origin.2.is_finite() {
        return Err("Movement change origin must be finite".to_string());
    }
    Ok(())
}

/// `recordAttack` provenance envelope: never discards a kill attribution silently.
pub fn record_attack_validation(actor_slot: u32, cause: &str) -> Result<(), String> {
    if cause.is_empty() {
        return Err("Attack provenance cause is required".to_string());
    }
    let _ = actor_slot;
    Ok(())
}

/// Default modes view.
pub fn default_modes() -> MatchModes {
    MatchModes {
        tag: false,
        lmctf: false,
        ctf: false,
        deathball: false,
    }
}

// ---------------------------------------------------------------------------
// Match-layer views (TS `SimulationDiagnostics.tag` / `.lmctf` /
// `.deathball` / `.horde`): read the live foreign-match rule state
// (`sim_foreign_strategies`, the Rust analogue of `ForeignMatchRules`).
// TS returns `OwnedActor` / `ActorId` handles; the Rust rules key every
// table by actor slot, so these views expose the slot (`ActorId::slot()`).
// ---------------------------------------------------------------------------

/// LMCTF team gate (`Team` = 1 | 2 in TS).
pub fn validate_team(team: u8) -> Result<(), String> {
    if team == 1 || team == 2 {
        Ok(())
    } else {
        Err(format!("Unknown team {team}: expected 1 or 2"))
    }
}

/// `tag.token()`: the token actor slot, if spawned.
pub fn tag_token(tag: &TagRules) -> Option<u32> {
    tag.token
}

/// `tag.owner()`: the token owner actor slot, if any.
pub fn tag_owner(tag: &TagRules) -> Option<u32> {
    tag.owner
}

/// `tag.count()`: owner frags since the token was taken.
pub fn tag_count(tag: &TagRules) -> i32 {
    tag.count
}

/// `tag.trackedHealth()`: how many actors' health the rules track.
pub fn tag_tracked_health(tag: &TagRules) -> usize {
    tag.health.len()
}

/// `tag.tracksHealth(actor)`: whether the rules track this actor's health.
pub fn tag_tracks_health(tag: &TagRules, actor: &ActorId) -> bool {
    tag.health.contains_key(&actor.slot())
}

/// LMCTF flag row (`FlagMatchRules.flag`): absent team (including
/// values outside 1 | 2) reads as `None`, matching `undefined`.
#[derive(Clone, Debug, PartialEq)]
pub struct FlagSnapshot {
    pub actor: Option<u32>,
    pub carrier: Option<u32>,
    pub home: [f64; 3],
    pub dropped_at: Option<f64>,
}

/// `lmctf.flag(team)`.
pub fn lmctf_flag(flags: &FlagMatchRules, team: u8) -> Option<FlagSnapshot> {
    flags.flags.get(&team).map(|state| FlagSnapshot {
        actor: state.actor,
        carrier: state.carrier,
        home: state.home,
        dropped_at: state.dropped_at,
    })
}

/// LMCTF rune row (`FlagMatchRules.rune`).
#[derive(Clone, Debug, PartialEq)]
pub struct RuneSnapshot {
    pub actor: Option<u32>,
    pub holder: Option<u32>,
}

/// `lmctf.rune(kind)`.
pub fn lmctf_rune(flags: &FlagMatchRules, kind: &str) -> Option<RuneSnapshot> {
    flags.runes.get(kind).map(|state| RuneSnapshot {
        actor: state.actor,
        holder: state.holder,
    })
}

/// `lmctf.team(actor)`.
pub fn lmctf_team(flags: &FlagMatchRules, actor: &ActorId) -> Option<u8> {
    flags.teams.get(&actor.slot()).copied()
}

/// `deathball.ball()`: the ball actor slot, if spawned.
pub fn deathball_ball(deathball: &DeathballRules) -> Option<u32> {
    deathball.ball
}

/// `deathball.team(actor)`.
pub fn deathball_team(deathball: &DeathballRules, actor: &ActorId) -> Option<u8> {
    deathball.team(actor.slot())
}

/// `deathball.goal(team)`.
pub fn deathball_goal(deathball: &DeathballRules, team: u8) -> Option<[f64; 3]> {
    deathball.goal(team)
}

/// `horde.wave()`.
pub fn horde_wave(horde: &HordeRules) -> i64 {
    horde.wave
}

/// `horde.pendingWave()`.
pub fn horde_pending_wave(horde: &HordeRules) -> i64 {
    horde.pending_wave
}

/// `horde.fraggedCount()`: how many wave bots the rules registered.
pub fn horde_fragged_count(horde: &HordeRules) -> usize {
    horde.fragged.len()
}

// ---------------------------------------------------------------------------
// Source-backed mutations/reads (TS `SourceMatchPlayer`,
// `grantSelectedArsenal`, `selectedArsenal.select`).
// ---------------------------------------------------------------------------

/// `SourceMatchPlayer` snapshot (`primaryMatchPlayer` in `runtime.ts`).
/// The live holder is the strategy score/team owner; this view carries
/// the values it projects.
#[derive(Clone, Debug, PartialEq)]
pub struct MatchPlayerView {
    pub owner: String,
    pub team: Option<String>,
    pub score: f64,
}

/// `matchPlayer(actor)`: `None` when the strategy declares no match or
/// the actor is retired, matching the TS null gates.
pub fn match_player(
    declares_match: bool,
    resolved: bool,
    owner: String,
    team: Option<String>,
    score: f64,
) -> Option<MatchPlayerView> {
    if !declares_match || !resolved {
        return None;
    }
    Some(MatchPlayerView { owner, team, score })
}

/// `grantArsenal(actor, category)` with the TS gate order: `false`
/// when no arsenal applies, then the category union, then the retired
/// actor error (`Selected grant actor is retired`). The Rust error
/// carries the throw message as classified by the caller.
pub fn grant_arsenal_for(
    runtime: &SourceRuntime,
    resolved: bool,
    category: &str,
) -> Result<bool, String> {
    if !grant_arsenal(runtime) {
        return Ok(false);
    }
    if category != "weapons" && category != "ammo" {
        return Err(format!("Unknown arsenal category {category}"));
    }
    if !resolved {
        return Err("Selected grant actor is retired".to_string());
    }
    Ok(true)
}

/// `selectArsenalWeapon(actor, item)`: the live slot dispatch is
/// `SharedSimulation::selected_arsenal_select`; this gate validates
/// the item against the applying arsenal.
pub fn select_arsenal_weapon_actor(
    runtime: &SourceRuntime,
    _actor: &ActorId,
    item: &str,
) -> Result<(), String> {
    select_arsenal_weapon(runtime, item)
}

// ---------------------------------------------------------------------------
// `movePlayer` (`setPlayerMovement` in `runtime.ts`): apply one
// `Q2PlayerMovementChange` to the observable pose. Reuses the
// `PlayerMovementChange` kernel type; grapple/hook release, the Q3
// character respawn branch, and the per-family state rewrite stay
// host-owned (see `sim_physics_player::set_player_movement`).
// ---------------------------------------------------------------------------

/// Player state family the movement columns dispatch on
/// (`MovementPlayerState.kind` in TS).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MovementFamily {
    Q1Netquake,
    Q2Classic,
    Q2Rerelease,
    Q3,
    Other,
}

/// Observable pose `setPlayerMovement` writes: body origin/velocity/
/// angles, view angles, intermission, the flight flag, the family
/// movement-type column, and the teleport/movement timers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlayerMovementPose {
    pub origin: Vec3,
    pub velocity: Vec3,
    pub angles: Vec3,
    pub view_angles: Vec3,
    pub intermission: bool,
    pub flight: bool,
    pub movement_type: i32,
    pub teleport_time_seconds: f64,
    pub movement_time_milliseconds: f64,
}

fn validate_vec3(name: &str, value: Vec3) -> Result<(), String> {
    if !value.x.is_finite() || !value.y.is_finite() || !value.z.is_finite() {
        return Err(format!("Movement change {name} must be finite"));
    }
    Ok(())
}

/// `movePlayer(actor, change)`: pose outcome of the TS
/// `setPlayerMovement` dispatch. `noclip` clears flight, toggles the
/// movement-type column (Q1 8/3, others 1/0), and returns without a
/// pose write; `spawn` clears flight; `freeze` zeroes velocity and
/// sets intermission; `teleport`/`spawn` arm the teleport timer with
/// the hold. Q2-classic origins/velocities are quantized to eighths.
pub fn move_player(
    family: MovementFamily,
    pose: &PlayerMovementPose,
    change: &PlayerMovementChange,
    now_seconds: f64,
) -> Result<PlayerMovementPose, String> {
    match change {
        PlayerMovementChange::Noclip { enabled } => {
            let movement_type = match (family, *enabled) {
                (MovementFamily::Q1Netquake, true) => 8,
                (MovementFamily::Q1Netquake, false) => 3,
                (_, true) => 1,
                (_, false) => 0,
            };
            Ok(PlayerMovementPose {
                flight: false,
                movement_type,
                ..*pose
            })
        }
        PlayerMovementChange::Spawn { .. } | PlayerMovementChange::Teleport { .. } => {
            let (origin, velocity, angles, hold_milliseconds) = match change {
                PlayerMovementChange::Spawn {
                    origin,
                    velocity,
                    angles,
                    hold_milliseconds,
                    ..
                }
                | PlayerMovementChange::Teleport {
                    origin,
                    velocity,
                    angles,
                    hold_milliseconds,
                    ..
                } => (*origin, *velocity, *angles, *hold_milliseconds),
                _ => unreachable!(),
            };
            validate_vec3("origin", origin)?;
            validate_vec3("velocity", velocity)?;
            validate_vec3("angles", angles)?;
            if !hold_milliseconds.is_finite() {
                return Err("Movement change hold must be finite".to_string());
            }
            let is_spawn = matches!(change, PlayerMovementChange::Spawn { .. });
            let (origin, velocity) = match family {
                MovementFamily::Q2Classic => (quantize_eighths(origin), quantize_eighths(velocity)),
                _ => (origin, velocity),
            };
            Ok(PlayerMovementPose {
                origin,
                velocity,
                angles,
                view_angles: angles,
                intermission: false,
                flight: if is_spawn { false } else { pose.flight },
                movement_type: match family {
                    MovementFamily::Q1Netquake => {
                        if is_spawn {
                            3
                        } else {
                            pose.movement_type
                        }
                    }
                    _ => 0,
                },
                teleport_time_seconds: now_seconds + f64::from(hold_milliseconds) / 1000.0,
                movement_time_milliseconds: if family == MovementFamily::Q1Netquake {
                    0.0
                } else {
                    f64::from(hold_milliseconds)
                },
            })
        }
        PlayerMovementChange::Freeze { origin, angles } => {
            validate_vec3("origin", *origin)?;
            validate_vec3("angles", *angles)?;
            let origin = match family {
                MovementFamily::Q2Classic => quantize_eighths(*origin),
                _ => *origin,
            };
            Ok(PlayerMovementPose {
                origin,
                velocity: Vec3::default(),
                angles: *angles,
                view_angles: *angles,
                intermission: true,
                movement_type: match family {
                    MovementFamily::Q1Netquake => 0,
                    _ => 4,
                },
                teleport_time_seconds: now_seconds,
                movement_time_milliseconds: 0.0,
                ..*pose
            })
        }
    }
}

fn quantize_eighths(value: Vec3) -> Vec3 {
    Vec3 {
        x: (value.x * 8.0).trunc() / 8.0,
        y: (value.y * 8.0).trunc() / 8.0,
        z: (value.z * 8.0).trunc() / 8.0,
    }
}

// ---------------------------------------------------------------------------
// `recordAttack` (`lastAttack` in `runtime.ts`): the provenance the
// next death observation attributes its kill to. Keyed by `OwnedActor`
// like the TS `Map`; `SharedSimulation::last_attacks` keeps only the
// cause string of the same rows.
// ---------------------------------------------------------------------------

/// Last-attack table (`lastAttack` in `runtime.ts`).
#[derive(Clone, Debug, Default)]
pub struct AttackLedger {
    attacks: HashMap<OwnedActor, AttackProvenance>,
}

impl AttackLedger {
    pub fn new() -> Self {
        Self::default()
    }

    /// `recordAttack`: pin the provenance for the next death
    /// observation, replacing any earlier row for the actor.
    pub fn record(&mut self, actor: OwnedActor, attack: AttackProvenance) {
        self.attacks.insert(actor, attack);
    }

    /// The pinned provenance for the actor, if any.
    pub fn last(&self, actor: &OwnedActor) -> Option<&AttackProvenance> {
        self.attacks.get(actor)
    }

    pub fn len(&self) -> usize {
        self.attacks.len()
    }

    pub fn is_empty(&self) -> bool {
        self.attacks.is_empty()
    }
}
