// SPDX-License-Identifier: GPL-2.0-or-later
//! Foreign match helpers and live host seam.
//! Port of `src/app/bootstrap/simulation/foreign-match-host.ts`
//! helper legs: entity origins, balanced teams, the
//! foreign-match mode gate, `ForeignMatchSpawns`, `ForeignMatchModel`,
//! `ForeignMatchHost`, `ForeignMatchStrategy`, and `mapFamily`.
//!
//! The helper kernels (`entity_origin`, `balanced_team`,
//! `foreign_match_mode`, `ForeignMatchSpawns`) stay pure over their
//! inputs. The live host layer is a trait seam plus returned plans:
//! strategies read through [`ForeignMatchHost`] and return
//! [`ForeignMatchTickEffects`], which the caller applies with
//! [`apply_tick_effects`]. The TS `ForeignMatchHost` service fields
//! (`actors`, `callbacks`, `physics`, `combat`, `inventory`, `scene`,
//! `botServices`) are the simulation's own stores and stay as
//! documented host remainder behind that seam; no effect is faked here.

use std::collections::HashMap;

use quake_contracts::content::GameFamily;
use quake_contracts::identity::{ActorId, OwnedActor};
use quake_formats::{parse_q1_entities, q1_entity_value};

use crate::player_movement_helpers::provider_family;

/// Spawn-origin selection from a retained map entity lump.
pub struct ForeignMatchSpawns {
    entity_lump: String,
    origins: Option<Vec<[f64; 3]>>,
}

impl ForeignMatchSpawns {
    pub fn new(entity_lump: impl Into<String>) -> Self {
        Self {
            entity_lump: entity_lump.into(),
            origins: None,
        }
    }

    pub fn origins(&mut self) -> Result<&[[f64; 3]], String> {
        if self.origins.is_none() {
            let entities = parse_q1_entities(&self.entity_lump)
                .ok()
                .unwrap_or_default();
            let mut origins = Vec::new();
            let mut fallback = Vec::new();
            for entity in &entities {
                let classname = q1_entity_value(entity, "classname").unwrap_or("");
                if classname != "info_player_deathmatch" && classname != "info_player_start" {
                    continue;
                }
                let Some(origin) = entity_origin(q1_entity_value(entity, "origin")) else {
                    continue;
                };
                if classname == "info_player_deathmatch" {
                    origins.push(origin);
                } else {
                    fallback.push(origin);
                }
            }
            self.origins = Some(if origins.is_empty() {
                fallback
            } else {
                origins
            });
        }
        Ok(self.origins.as_deref().unwrap_or(&[]))
    }

    /// The spawn farthest from every player, lifted clear of the floor.
    pub fn farthest(&mut self, player_origins: &[[f64; 3]]) -> Option<[f64; 3]> {
        let origins = self.origins().ok()?.to_vec();
        let mut best: Option<[f64; 3]> = None;
        let mut best_distance = -1.0;
        for spot in origins {
            let mut nearest = f64::INFINITY;
            for origin in player_origins {
                let distance = ((spot[0] - origin[0]).powi(2)
                    + (spot[1] - origin[1]).powi(2)
                    + (spot[2] - origin[2]).powi(2))
                .sqrt();
                nearest = nearest.min(distance);
            }
            if nearest > best_distance {
                best_distance = nearest;
                best = Some(spot);
            }
        }
        best.map(|spot| [spot[0], spot[1], spot[2] + 24.0])
    }
}

/// `entityOrigin`: the finite `origin` of an entity-lump entry.
pub fn entity_origin(origin: Option<&str>) -> Option<[f64; 3]> {
    let text = origin?;
    let parts: Vec<&str> = text.split_whitespace().collect();
    if parts.len() != 3 {
        return None;
    }
    let mut coords = [0.0; 3];
    for (index, part) in parts.iter().enumerate() {
        coords[index] = part.parse::<f64>().ok()?;
        if !coords[index].is_finite() {
            return None;
        }
    }
    Some(coords)
}

/// Auto-balance: the next player joins red unless blue is short.
pub fn balanced_team(teams: &[i32]) -> i32 {
    let red = teams.iter().filter(|team| **team == 1).count() as i32;
    let blue = teams.iter().filter(|team| **team == 2).count() as i32;
    if blue < red {
        2
    } else {
        1
    }
}

/// Foreign-match block-checkpoint authority.
#[derive(Clone, Debug, Default)]
pub struct ForeignMatchBlockState {
    pub tag: bool,
    pub flags: bool,
    pub deathball: bool,
    pub horde: bool,
}

/// `ForeignMatchRules.blocksCheckpoint`: any active strategy blocks.
pub fn foreign_blocks_checkpoint(state: &ForeignMatchBlockState) -> bool {
    state.tag || state.flags || state.deathball || state.horde
}

/// Horde wave bot target: `min(1+wave, 8, max(1, clients-humans))`.
pub fn horde_target(wave: i64, max_clients: i64, humans: i64) -> i64 {
    (1 + wave).min(8).min((max_clients - humans).max(1))
}

/// Horde pending wave: wraps at 15.
pub fn horde_pending(wave: i64) -> i64 {
    if wave >= 15 {
        1
    } else {
        wave + 1
    }
}

/// Horde admission retry: at most once per second per count.
pub fn horde_retry(now: f64, admission_at: f64, player_count: i64, last_players: i64) -> bool {
    !(player_count == last_players && now - admission_at < 1.0)
}

/// Tag damage: non-owner versus non-owner damage is reduced
/// to 3/4.
pub fn tag_damage(target_is_owner: bool, attacker_is_owner: bool, amount: f64) -> f64 {
    if !target_is_owner && !attacker_is_owner {
        (amount * 3.0 / 4.0).trunc()
    } else {
        amount
    }
}

/// Tag scores: owner frags score 3, token kills score 5.
pub fn tag_score(killed_owner: bool) -> i64 {
    if killed_owner {
        5
    } else {
        3
    }
}

/// Tag carry: owner frags while carrying score 3.
pub fn tag_carrying_score(carrying: bool) -> i64 {
    if carrying {
        3
    } else {
        0
    }
}

/// Deathball ball damage: the ball only takes 1 from every hit.
pub fn deathball_ball_damage(_amount: f64) -> f64 {
    1.0
}

/// Deathball team-balance score offset.
pub fn deathball_score(counts: [i32; 2]) -> i64 {
    if counts[0] <= counts[1] {
        1
    } else {
        2
    }
}

/// Q1 expansion selection: mission pack or addon context.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q1Expansion {
    MissionPack,
    Addon,
}

/// `registerSelectedQ1Expansion` program routing.
pub fn q1_expansion_kind(program: &str) -> Q1Expansion {
    match program {
        "hipnotic" | "rogue" => Q1Expansion::MissionPack,
        _ => Q1Expansion::Addon,
    }
}

/// Foreign Q1 official campaign: id1 program only.
pub fn q1_official_campaign(program: &str) -> bool {
    program == "id1"
}

/// Foreign Q2 mission pack selection: rerelease selects both packs,
/// otherwise the program's own pack when present.
pub fn q2_selected_packs(edition: &str, program: &str) -> Vec<&'static str> {
    if edition == "rerelease" {
        vec!["xatrix", "rogue"]
    } else if program == "xatrix" {
        vec!["xatrix"]
    } else if program == "rogue" {
        vec!["rogue"]
    } else {
        vec![]
    }
}

/// Foreign Q2 rerelease expansion name.
pub fn q2_rerelease_expansion(program: &str) -> &'static str {
    match program {
        "baseq2" => "base",
        "mg2" => "mg1",
        _ => "base",
    }
}

/// `ForeignMatchRules` strategy order: horde/tag/flags/deathball.
pub fn foreign_strategy_order() -> [&'static str; 4] {
    ["horde", "tag", "flags", "deathball"]
}

/// `foreignMatchMode`: provider match, deathmatch mode, and a
/// foreign (non-Q2) map family.
pub fn foreign_match_mode(
    provider: &str,
    wanted: &str,
    mode_deathmatch: bool,
    family_is_q2: bool,
) -> bool {
    provider == wanted && mode_deathmatch && !family_is_q2
}

/// `mapFamily`: the family of the map entities provider
/// (`providerFamily(host.recipe.map.entities.provider)` in TS).
/// Decomposed to the provider string, matching
/// [`foreign_match_mode`]; the host-based spelling is
/// [`map_family_for_host`]. Unknown providers fail closed with the
/// same `providerFamily` error.
pub fn map_family(map_entities_provider: &str) -> Result<GameFamily, String> {
    provider_family(map_entities_provider)
}

/// `mapFamily(host)` over the host seam: the family of the host's
/// map entities provider.
pub fn map_family_for_host(host: &dyn ForeignMatchHost) -> Result<GameFamily, String> {
    map_family(host.map_entities_provider())
}

/// `ForeignMatchModel` family (`"q1" | "q2"`). Only Q1 and Q2
/// presentations are supported by the TS interface.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ForeignModelFamily {
    Q1,
    Q2,
}

impl ForeignModelFamily {
    pub fn as_str(self) -> &'static str {
        match self {
            ForeignModelFamily::Q1 => "q1",
            ForeignModelFamily::Q2 => "q2",
        }
    }
}

/// Presentation of a match-owned actor that has no source entity of
/// its own (`ForeignMatchModel` in TS).
#[derive(Clone, Debug, PartialEq)]
pub struct ForeignMatchModel {
    pub content: String,
    pub path: String,
    pub family: Option<ForeignModelFamily>,
    pub skin: Option<i32>,
    pub effects: Option<i32>,
}

/// `ForeignMatchHost.mode`: match mode (`"singleplayer" | "coop" |
/// "deathmatch"` in TS).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ForeignMatchMode {
    Singleplayer,
    Coop,
    Deathmatch,
}

impl ForeignMatchMode {
    pub fn as_str(self) -> &'static str {
        match self {
            ForeignMatchMode::Singleplayer => "singleplayer",
            ForeignMatchMode::Coop => "coop",
            ForeignMatchMode::Deathmatch => "deathmatch",
        }
    }

    pub fn is_deathmatch(self) -> bool {
        self == ForeignMatchMode::Deathmatch
    }
}

/// Q3 native health/deaths for a player (`ForeignMatchHost.q3Native`
/// in TS): `(health, deaths)` or `None` when the source is not Q3.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Q3NativeStats {
    pub health: i32,
    pub deaths: i32,
}

/// Live host seam for the foreign match rules
/// (`ForeignMatchHost` in TS).
///
/// The TS host carries the simulation's own stores (`actors`,
/// `callbacks`, `physics`, `combat`, `inventory`, `scene`,
/// `botServices`) plus the recipe, mode, client cap, entity lump,
/// clock, and source kind. The stores stay with the session that
/// owns them; this seam decomposes the portable surface the match
/// rules read and write: recipe providers, mode, cap, lump, clock,
/// source kind, the player roster, the last attacker, score/quad/
/// model/disconnect effects, and the Q3 native health/deaths pair.
/// Physics bodies, combat, inventory, scene queries, callback
/// bindings, and bot services remain host remainder: strategies
/// never reach into them through this seam.
pub trait ForeignMatchHost {
    fn match_provider(&self) -> &str;
    fn map_entities_provider(&self) -> &str;
    fn mode(&self) -> ForeignMatchMode;
    fn max_clients(&self) -> u32;
    fn entity_lump(&self) -> &str;
    fn time_seconds(&self) -> f64;
    fn source_kind(&self) -> &str;
    fn players(&self) -> Vec<ActorId>;
    fn is_player(&self, actor: &ActorId) -> bool;
    fn last_attacker(&self, actor: &OwnedActor) -> Option<ActorId>;
    fn add_score(&mut self, actor: &ActorId, amount: i64);
    fn grant_quad(&mut self, actor: &ActorId);
    fn bind_model(&mut self, actor: &OwnedActor, model: &ForeignMatchModel);
    fn q3_native(&self, actor: &ActorId) -> Option<Q3NativeStats>;
    fn disconnect_player(&mut self, actor: &ActorId);

    /// `foreignMatchMode(host, provider)`: the host's match provider
    /// is `provider`, the mode is deathmatch, and the map family is
    /// foreign (not Q2). Unknown map providers fail closed (`false`
    /// here rather than the TS `providerFamily` throw; use
    /// [`map_family_for_host`] for the checked family).
    fn foreign_match_mode(&self, provider: &str) -> bool {
        let family_is_q2 = match map_family(self.map_entities_provider()) {
            Ok(GameFamily::Q2) => true,
            Ok(_) => false,
            Err(_) => return false,
        };
        foreign_match_mode(
            self.match_provider(),
            provider,
            self.mode().is_deathmatch(),
            family_is_q2,
        )
    }
}

/// One host write a strategy `tick` requests (`ForeignMatchHost`
/// effects: `addScore`, `grantQuad`, `bindModel`,
/// `disconnectPlayer`).
#[derive(Clone, Debug, PartialEq)]
pub enum ForeignMatchEffect {
    AddScore {
        actor: ActorId,
        amount: i64,
    },
    GrantQuad {
        actor: ActorId,
    },
    BindModel {
        actor: OwnedActor,
        model: ForeignMatchModel,
    },
    Disconnect {
        actor: ActorId,
    },
}

/// Returned plan from a [`ForeignMatchStrategy`] tick: the host
/// writes the caller must apply through [`ForeignMatchHost`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ForeignMatchTickEffects {
    pub effects: Vec<ForeignMatchEffect>,
}

/// Apply a tick plan through the host seam in order.
pub fn apply_tick_effects<H: ForeignMatchHost>(plan: &ForeignMatchTickEffects, host: &mut H) {
    for effect in &plan.effects {
        match effect {
            ForeignMatchEffect::AddScore { actor, amount } => host.add_score(actor, *amount),
            ForeignMatchEffect::GrantQuad { actor } => host.grant_quad(actor),
            ForeignMatchEffect::BindModel { actor, model } => host.bind_model(actor, model),
            ForeignMatchEffect::Disconnect { actor } => host.disconnect_player(actor),
        }
    }
}

/// One match rule set (`ForeignMatchStrategy` in TS): `active`,
/// `blocksCheckpoint`, `tick`, and `release` per actor. `tick`
/// reads the host seam and returns its effects as a plan; the
/// caller applies the plan with [`apply_tick_effects`]. State a
/// saved game or source restart could not carry blocks checkpoints.
pub trait ForeignMatchStrategy {
    fn active(&self) -> bool;
    fn blocks_checkpoint(&self) -> bool;
    fn tick(&mut self, host: &dyn ForeignMatchHost) -> ForeignMatchTickEffects;
    fn release(&mut self, actor: &ActorId);
}

/// Mock host for tests: records every effect call in order.
/// Mirrors `MockForeignQ2Host` / `MockGuestExecution`.
#[derive(Clone, Debug)]
pub struct MockForeignMatchHost {
    pub match_provider: String,
    pub map_entities_provider: String,
    pub mode: ForeignMatchMode,
    pub max_clients: u32,
    pub entity_lump: String,
    pub time_seconds: f64,
    pub source_kind: String,
    pub players: Vec<ActorId>,
    pub last_attackers: HashMap<OwnedActor, ActorId>,
    pub q3_natives: HashMap<ActorId, Q3NativeStats>,
    pub scores: Vec<(ActorId, i64)>,
    pub quads: Vec<ActorId>,
    pub model_binds: Vec<(OwnedActor, ForeignMatchModel)>,
    pub disconnects: Vec<ActorId>,
}

impl MockForeignMatchHost {
    pub fn new(
        match_provider: impl Into<String>,
        map_entities_provider: impl Into<String>,
        mode: ForeignMatchMode,
    ) -> Self {
        Self {
            match_provider: match_provider.into(),
            map_entities_provider: map_entities_provider.into(),
            mode,
            max_clients: 64,
            entity_lump: String::new(),
            time_seconds: 0.0,
            source_kind: String::new(),
            players: Vec::new(),
            last_attackers: HashMap::new(),
            q3_natives: HashMap::new(),
            scores: Vec::new(),
            quads: Vec::new(),
            model_binds: Vec::new(),
            disconnects: Vec::new(),
        }
    }

    pub fn set_time(&mut self, seconds: f64) {
        self.time_seconds = seconds;
    }

    pub fn set_players(&mut self, players: Vec<ActorId>) {
        self.players = players;
    }

    pub fn set_last_attacker(&mut self, actor: OwnedActor, attacker: ActorId) {
        self.last_attackers.insert(actor, attacker);
    }

    pub fn set_q3_native(&mut self, actor: ActorId, stats: Q3NativeStats) {
        self.q3_natives.insert(actor, stats);
    }
}

impl ForeignMatchHost for MockForeignMatchHost {
    fn match_provider(&self) -> &str {
        &self.match_provider
    }

    fn map_entities_provider(&self) -> &str {
        &self.map_entities_provider
    }

    fn mode(&self) -> ForeignMatchMode {
        self.mode
    }

    fn max_clients(&self) -> u32 {
        self.max_clients
    }

    fn entity_lump(&self) -> &str {
        &self.entity_lump
    }

    fn time_seconds(&self) -> f64 {
        self.time_seconds
    }

    fn source_kind(&self) -> &str {
        &self.source_kind
    }

    fn players(&self) -> Vec<ActorId> {
        self.players.clone()
    }

    fn is_player(&self, actor: &ActorId) -> bool {
        self.players.iter().any(|player| player == actor)
    }

    fn last_attacker(&self, actor: &OwnedActor) -> Option<ActorId> {
        self.last_attackers.get(actor).cloned()
    }

    fn add_score(&mut self, actor: &ActorId, amount: i64) {
        self.scores.push((actor.clone(), amount));
    }

    fn grant_quad(&mut self, actor: &ActorId) {
        self.quads.push(actor.clone());
    }

    fn bind_model(&mut self, actor: &OwnedActor, model: &ForeignMatchModel) {
        self.model_binds.push((actor.clone(), model.clone()));
    }

    fn q3_native(&self, actor: &ActorId) -> Option<Q3NativeStats> {
        self.q3_natives.get(actor).copied()
    }

    fn disconnect_player(&mut self, actor: &ActorId) {
        self.disconnects.push(actor.clone());
    }
}
