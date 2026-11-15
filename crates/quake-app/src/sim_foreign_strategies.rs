// NEEDS-LIB-REGISTRATION: add `pub mod sim_foreign_strategies;` to lib.rs (breadth-first: host remainder wires via lib.rs in Wire step)
// SPDX-License-Identifier: GPL-2.0-or-later
//! Foreign-match strategy state machines ported from
//! `foreign-deathball-rules.ts`, `foreign-lmctf-rules.ts`,
//! `foreign-tag-rules.ts`, `foreign-horde-rules.ts`, and the
//! `foreign-match-host.ts` / `foreign-match-rules.ts` contracts.
//!
//! Each strategy is a live tick/registerCombat state machine over
//! in-memory actor tables. Host services (`ForeignMatchHost` in TS:
//! actors, bodies, combat, inventory, callbacks, scene, bot services)
//! arrive as value inputs to `tick`/`register_combat` so the mission
//! logic is pure and testable; entity-lump origins are parsed with
//! `quake-formats` exactly like the TS `parseEntities` walk.

use std::collections::HashMap;

use quake_formats::{parse_q1_entities, q1_entity_value};

/// Shared `zeroVelocity` from `foreign-match-host.ts`.
pub const ZERO_VELOCITY: [f64; 3] = [0.0, 0.0, 0.0];

/// `foreignMatchMode`: provider matches, deathmatch, foreign map family.
pub fn foreign_match_mode(
    provider: &str,
    wanted: &str,
    mode_deathmatch: bool,
    family_is_q2: bool,
) -> bool {
    provider == wanted && mode_deathmatch && !family_is_q2
}

/// `entityOrigin`: finite origin of an entity-lump entry.
pub fn entity_origin(origin: Option<&str>) -> Option<[f64; 3]> {
    let text = origin?;
    let parts: Vec<&str> = text.split_whitespace().collect();
    if parts.len() != 3 {
        return None;
    }
    let mut coords = [0.0f64; 3];
    for (i, part) in parts.iter().enumerate() {
        coords[i] = part.parse::<f64>().ok()?;
        if !coords[i].is_finite() {
            return None;
        }
    }
    Some(coords)
}

/// `balancedTeam`: next player joins red unless blue is short.
pub fn balanced_team(teams: &HashMap<u32, u8>) -> u8 {
    let red = teams.values().filter(|team| **team == 1).count();
    let blue = teams.values().filter(|team| **team == 2).count();
    if blue < red {
        2
    } else {
        1
    }
}

fn parse_lump_entities(entity_lump: &str) -> Vec<(String, Option<[f64; 3]>)> {
    let entities = parse_q1_entities(entity_lump).ok().unwrap_or_default();
    entities
        .iter()
        .map(|entity| {
            let classname = q1_entity_value(entity, "classname")
                .unwrap_or("")
                .to_string();
            let origin = entity_origin(q1_entity_value(entity, "origin"));
            (classname, origin)
        })
        .collect()
}

fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

/// Deathmatch spawn origins from the retained entity lump
/// (`ForeignMatchSpawns::origins`): deathmatch spawns win, starts fall back.
pub fn deathmatch_spawn_origins(entity_lump: &str) -> Vec<[f64; 3]> {
    let mut origins = Vec::new();
    let mut fallback = Vec::new();
    for (classname, origin) in parse_lump_entities(entity_lump) {
        let Some(origin) = origin else { continue };
        if classname == "info_player_deathmatch" {
            origins.push(origin);
        } else if classname == "info_player_start" {
            fallback.push(origin);
        }
    }
    if origins.is_empty() {
        fallback
    } else {
        origins
    }
}

/// `ForeignMatchSpawns::farthest`: spawn farthest from every player, lifted +24z.
pub fn farthest_spawn(spawns: &[[f64; 3]], player_origins: &[[f64; 3]]) -> Option<[f64; 3]> {
    let mut best: Option<[f64; 3]> = None;
    let mut best_distance = -1.0f64;
    for spot in spawns {
        let mut nearest = f64::INFINITY;
        for origin in player_origins {
            nearest = nearest.min(distance(*spot, *origin));
        }
        if nearest > best_distance {
            best_distance = nearest;
            best = Some(*spot);
        }
    }
    best.map(|spot| [spot[0], spot[1], spot[2] + 24.0])
}

// ---------------------------------------------------------------------------
// DeathballRules (foreign-deathball-rules.ts)
// ---------------------------------------------------------------------------

/// Deathball spots resolved from the entity lump plus synthesized goals.
#[derive(Clone, Debug, Default)]
pub struct DeathballSpots {
    pub ball: Option<[f64; 3]>,
    pub goals: HashMap<u8, [f64; 3]>,
}

impl DeathballSpots {
    pub fn resolve(entity_lump: &str, spawns: &[[f64; 3]], occupied: &[[f64; 3]]) -> Self {
        let mut ball: Option<[f64; 3]> = None;
        let mut goals: Vec<[f64; 3]> = Vec::new();
        let mut team_starts: HashMap<String, [f64; 3]> = HashMap::new();
        for (classname, origin) in parse_lump_entities(entity_lump) {
            let Some(origin) = origin else { continue };
            if classname == "dm_dball_ball_start" && ball.is_none() {
                ball = Some(origin);
            } else if classname == "dm_dball_goal" {
                goals.push(origin);
            } else if (classname == "dm_dball_team1_start" || classname == "dm_dball_team2_start")
                && !team_starts.contains_key(&classname)
            {
                team_starts.insert(classname, origin);
            }
        }
        let mut assigned: HashMap<u8, [f64; 3]> = HashMap::new();
        if goals.len() >= 2 {
            let first = goals[0];
            let second = goals[1];
            let team1_start = team_starts.get("dm_dball_team1_start");
            let first_is_team1 = match team1_start {
                None => first[0] <= second[0],
                Some(start) => distance(first, *start) <= distance(second, *start),
            };
            assigned.insert(1, if first_is_team1 { first } else { second });
            assigned.insert(2, if first_is_team1 { second } else { first });
        } else if spawns.len() >= 2 {
            let a = spawns[0];
            let mut b: Option<[f64; 3]> = None;
            let mut best = -1.0f64;
            for spot in spawns {
                let d = distance(*spot, a);
                if d > best {
                    best = d;
                    b = Some(*spot);
                }
            }
            if let Some(b_spot) = b {
                let mut c: Option<[f64; 3]> = None;
                let mut best2 = -1.0f64;
                for spot in spawns {
                    let d = distance(*spot, b_spot);
                    if d > best2 {
                        best2 = d;
                        c = Some(*spot);
                    }
                }
                if let Some(c_spot) = c {
                    assigned.insert(1, c_spot);
                    assigned.insert(2, b_spot);
                }
            }
        }
        if ball.is_none() {
            // Synthesized ball must clear both goals and avoid players.
            let mut best: Option<[f64; 3]> = None;
            let mut best_clearance = -1.0f64;
            for spot in spawns {
                if occupied.iter().any(|o| {
                    ((spot[0] - o[0]).powi(2) + (spot[1] - o[1]).powi(2)).sqrt() < 64.0
                        && (spot[2] - o[2]).abs() < 64.0
                }) {
                    continue;
                }
                let mut clearance = f64::INFINITY;
                for goal in assigned.values() {
                    clearance = clearance.min(distance(*spot, *goal));
                }
                if clearance > best_clearance {
                    best_clearance = clearance;
                    best = Some(*spot);
                }
            }
            ball = best
                .or_else(|| farthest_spawn(spawns, occupied).map(|s| [s[0], s[1], s[2] - 24.0]));
        }
        Self {
            ball,
            goals: assigned,
        }
    }
}

/// Deathball goal distance radius (TS proximity 64).
pub const DEATHBALL_GOAL_RADIUS: f64 = 64.0;
/// Deathball floor fall threshold (TS floor − 256).
pub const DEATHBALL_FLOOR_MARGIN: f64 = 256.0;
/// Deathball reset delay after a score (TS 2 seconds).
pub const DEATHBALL_RESET_DELAY: f64 = 2.0;

/// `DeathballRules`: tick/registerCombat state machine.
#[derive(Clone, Debug, Default)]
pub struct DeathballRules {
    /// Ball actor id when spawned.
    pub ball: Option<u32>,
    pub teams: HashMap<u32, u8>,
    pub spots: Option<DeathballSpots>,
    pub prepared: bool,
    pub reset_at: Option<f64>,
}

impl DeathballRules {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn active(provider: &str, mode_deathmatch: bool, family_is_q2: bool) -> bool {
        foreign_match_mode(provider, "q2:deathball", mode_deathmatch, family_is_q2)
    }

    pub fn blocks_checkpoint(provider: &str, mode_deathmatch: bool, family_is_q2: bool) -> bool {
        Self::active(provider, mode_deathmatch, family_is_q2)
    }

    pub fn release(&mut self, actor: u32) {
        self.teams.remove(&actor);
    }

    pub fn team(&self, actor: u32) -> Option<u8> {
        self.teams.get(&actor).copied()
    }

    pub fn goal(&self, team: u8) -> Option<[f64; 3]> {
        self.spots
            .as_ref()
            .and_then(|spots| spots.goals.get(&team).copied())
    }

    /// `registerCombat`: ball takes 1 damage from every hit.
    pub fn register_combat(&self, target_is_ball: bool, amount: f64) -> f64 {
        if target_is_ball {
            1.0
        } else {
            amount
        }
    }

    /// `tick` kernel: auto-balances teams, resets the ball, scores goals.
    /// Returns `(scores_to_add, ball_reset_to_home)` for the host to apply.
    pub fn tick(
        &mut self,
        players: &[u32],
        now: f64,
        ball_origin: Option<[f64; 3]>,
        world_min_z: Option<f64>,
        entity_lump: &str,
        spawns: &[[f64; 3]],
        occupied: &[[f64; 3]],
    ) -> (Vec<(u32, i64)>, bool) {
        if !self.prepared {
            self.spots = Some(DeathballSpots::resolve(entity_lump, spawns, occupied));
            self.prepared = true;
        }
        let mut scores = Vec::new();
        for actor in players {
            if self.teams.contains_key(actor) {
                continue;
            }
            let team = balanced_team(&self.teams);
            self.teams.insert(*actor, team);
        }
        if let Some(reset_at) = self.reset_at {
            if now >= reset_at {
                self.reset_at = None;
                return (scores, true);
            }
            return (scores, false);
        }
        let Some(origin) = ball_origin else {
            return (scores, false);
        };
        if let Some(floor) = world_min_z {
            if origin[2] < floor - DEATHBALL_FLOOR_MARGIN {
                self.reset_at = Some(now);
                return (scores, false);
            }
        }
        if let Some(spots) = self.spots.clone() {
            for (team, goal) in &spots.goals {
                if distance(origin, *goal) > DEATHBALL_GOAL_RADIUS {
                    continue;
                }
                let scoring = if *team == 1 { 2 } else { 1 };
                for (actor, member) in self.teams.iter() {
                    if *member == scoring {
                        scores.push((*actor, 1));
                    }
                }
                self.reset_at = Some(now + DEATHBALL_RESET_DELAY);
                return (scores, false);
            }
        }
        (scores, false)
    }
}

// ---------------------------------------------------------------------------
// FlagMatchRules (foreign-lmctf-rules.ts)
// ---------------------------------------------------------------------------

/// `RUNE_KINDS` from `foreign-lmctf-rules.ts`.
pub const RUNE_KINDS: [&str; 5] = ["damage", "haste", "resist", "regen", "vampire"];
/// `RUNE_MODELS` from `foreign-lmctf-rules.ts`.
pub const RUNE_MODELS: &[(&str, &str)] = &[
    ("damage", "models/ctf/damage/tris.md2"),
    ("haste", "models/ctf/haste/tris.md2"),
    ("resist", "models/ctf/resist/tris.md2"),
    ("regen", "models/ctf/regen/tris.md2"),
    ("vampire", "models/ctf/resist/tris.md2"),
];
/// Dropped-flag return (TS 30 seconds).
pub const FLAG_DROPPED_RETURN: f64 = 30.0;
/// Capture score (carrier 5, team bonus 10, return 1).
pub const FLAG_CAPTURE_SCORE: i64 = 5;
pub const FLAG_TEAM_BONUS: i64 = 10;
pub const FLAG_RETURN_SCORE: i64 = 1;

#[derive(Clone, Debug, PartialEq)]
pub struct FlagState {
    pub actor: Option<u32>,
    pub home: [f64; 3],
    pub carrier: Option<u32>,
    pub dropped_at: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RuneState {
    pub actor: Option<u32>,
    pub holder: Option<u32>,
}

/// LMCTF / CTF mode gate (`FlagMatchRules.mode`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlagMode {
    Lmctf,
    Ctf,
}

impl FlagMode {
    pub fn name(self) -> &'static str {
        match self {
            FlagMode::Lmctf => "lmctf",
            FlagMode::Ctf => "ctf",
        }
    }
}

pub fn flag_mode(provider: &str, mode_deathmatch: bool, source_is_q1: bool) -> Option<FlagMode> {
    if provider == "q2:lmctf" && mode_deathmatch && !source_is_q1 {
        Some(FlagMode::Lmctf)
    } else if provider == "q1:ctf" && mode_deathmatch && !source_is_q1 {
        // TS: q1:ctf on any non-q1 source in deathmatch.
        Some(FlagMode::Ctf)
    } else {
        None
    }
}

fn rune_model(kind: &str) -> Option<&'static str> {
    RUNE_MODELS
        .iter()
        .find(|(name, _)| *name == kind)
        .map(|(_, path)| *path)
}

/// Flag/rune spots from the retained entity lump.
#[derive(Clone, Debug, Default)]
pub struct FlagSpots {
    pub flags: HashMap<String, [f64; 3]>,
    pub health: Vec<[f64; 3]>,
}

impl FlagSpots {
    pub fn resolve(entity_lump: &str) -> Self {
        let mut flags = HashMap::new();
        let mut health = Vec::new();
        for (classname, origin) in parse_lump_entities(entity_lump) {
            let Some(origin) = origin else { continue };
            if (classname == "info_flag_red"
                || classname == "info_flag_blue"
                || classname == "item_flag_team1"
                || classname == "item_flag_team2")
                && !flags.contains_key(&classname)
            {
                flags.insert(classname, origin);
            } else if classname.starts_with("item_health") {
                health.push(origin);
            }
        }
        Self { flags, health }
    }
}

/// Flag home with authored-spot preference and deathmatch fallback.
pub fn flag_home(
    mode: FlagMode,
    team: u8,
    spots: &FlagSpots,
    spawns: &[[f64; 3]],
) -> Option<[f64; 3]> {
    let key = match mode {
        FlagMode::Ctf => {
            if team == 1 {
                "item_flag_team1"
            } else {
                "item_flag_team2"
            }
        }
        FlagMode::Lmctf => {
            if team == 1 {
                "info_flag_red"
            } else {
                "info_flag_blue"
            }
        }
    };
    if let Some(authored) = spots.flags.get(key) {
        return Some(*authored);
    }
    let first = *spawns.first()?;
    let mut farthest = first;
    let mut farthest_distance = -1.0f64;
    for spot in spawns {
        let d = distance(*spot, first);
        if d > farthest_distance {
            farthest_distance = d;
            farthest = *spot;
        }
    }
    if team == 1 {
        return Some(farthest);
    }
    let mut other = first;
    let mut other_distance = -1.0f64;
    for spot in spawns {
        let d = distance(*spot, farthest);
        if d > other_distance {
            other_distance = d;
            other = *spot;
        }
    }
    Some(other)
}

/// `FlagMatchRules`: tick/registerCombat state machine.
#[derive(Clone, Debug, Default)]
pub struct FlagMatchRules {
    pub teams: HashMap<u32, u8>,
    pub flags: HashMap<u8, FlagState>,
    pub runes: HashMap<String, RuneState>,
    pub health: HashMap<u32, i32>,
    pub regen_at: HashMap<u32, i64>,
    pub spots: Option<FlagSpots>,
    pub prepared: bool,
    pub mode: Option<FlagMode>,
}

impl FlagMatchRules {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn active(&self) -> bool {
        self.mode.is_some()
    }

    pub fn blocks_checkpoint(&self) -> bool {
        self.mode == Some(FlagMode::Lmctf)
    }

    pub fn release(&mut self, actor: u32) {
        self.teams.remove(&actor);
        self.health.remove(&actor);
        self.regen_at.remove(&actor);
    }

    pub fn rune_held(&self, actor: u32) -> Option<&str> {
        for (kind, rune) in self.runes.iter() {
            if rune.holder == Some(actor) {
                return Some(kind);
            }
        }
        None
    }

    pub fn haste(&self, actor: u32) -> bool {
        self.mode == Some(FlagMode::Lmctf) && self.rune_held(actor) == Some("haste")
    }

    /// Q1 haste: attack/frame delays halved under haste.
    pub fn q1_haste_delay(&self, actor: u32, delay: f64) -> f64 {
        if self.haste(actor) {
            delay / 2.0
        } else {
            delay
        }
    }

    /// `registerCombat`: damage ×1.75, resist ÷1.75, vampire heals half.
    /// Returns `(amount, vampire_heal)` where heal is capped at 250 and
    /// omitted when it would not change the request.
    pub fn register_combat(
        &self,
        target: u32,
        attacker: Option<u32>,
        attacker_is_self: bool,
        amount: f64,
        attacker_health: i32,
    ) -> (f64, Option<i32>) {
        let mut out = amount;
        if let Some(a) = attacker {
            if self.rune_held(a) == Some("damage") {
                out = (out * 1.75) as f32 as f64;
                out = out.trunc();
            }
        }
        if self.rune_held(target) == Some("resist") {
            out = out / 1.75;
            out = out.trunc();
        }
        let mut heal = None;
        if let Some(a) = attacker {
            if !attacker_is_self && out > 0.0 && self.rune_held(a) == Some("vampire") {
                heal = Some((attacker_health as i64 + (out as i64) / 2).min(250) as i32);
            }
        }
        (out, heal)
    }

    /// Rune scatter: farthest-point sampling over health (or spawns).
    pub fn scatter_runes(pool: &[[f64; 3]]) -> Vec<(String, [f64; 3])> {
        let mut chosen: Vec<[f64; 3]> = Vec::new();
        let mut out = Vec::new();
        for kind in RUNE_KINDS {
            let mut best: Option<[f64; 3]> = None;
            let mut best_distance = -1.0f64;
            for spot in pool {
                if chosen.iter().any(|other| other == spot) {
                    continue;
                }
                let mut nearest = f64::INFINITY;
                for other in &chosen {
                    nearest = nearest.min(distance(*spot, *other));
                }
                if nearest > best_distance {
                    best_distance = nearest;
                    best = Some(*spot);
                }
            }
            if let Some(spot) = best {
                chosen.push(spot);
                out.push((kind.to_string(), spot));
            }
        }
        out
    }

    pub fn rune_model_path(kind: &str) -> Option<&'static str> {
        rune_model(kind)
    }

    /// Regen rune heart-rate tick: heal toward 125.
    /// Returns `Some(new_health)` when a heal applied.
    pub fn regen_heal(&mut self, actor: u32, now: f64, health: i32) -> Option<i32> {
        if self.rune_held(actor) != Some("regen") {
            return None;
        }
        if health <= 0 {
            return None;
        }
        let heart_rate = (health as f64 / 5.0).trunc().clamp(5.0, 25.0) as i64;
        let frame = (now * 10.0).round() as i64;
        let last = self.regen_at.get(&actor).copied().unwrap_or(0);
        if frame < last + heart_rate {
            return None;
        }
        self.regen_at.insert(actor, frame);
        if health < 125 {
            let heal = (heart_rate as f64 / 3.0) as f32 as f64;
            Some(((health as f64 + heal).trunc() as i32).min(125))
        } else {
            None
        }
    }
}

// ---------------------------------------------------------------------------
// TagRules (foreign-tag-rules.ts)
// ---------------------------------------------------------------------------

/// Token return to farthest spawn (TS 30 seconds).
pub const TAG_TOKEN_RETURN: f64 = 30.0;
/// Token untouchable for a second after it drops (TS 1 second).
pub const TAG_TOKEN_GRACE: f64 = 1.0;
/// Owner frag score (TS 3), token-take kill score (TS 5), owner-kill 4,
/// carrying frag 2, quad every 5 (matches TS tick).
pub const TAG_OWNER_FRAG: i64 = 3;
pub const TAG_TOKEN_KILL: i64 = 5;
pub const TAG_OWNER_KILL: i64 = 4;
pub const TAG_CARRYING_FRAG: i64 = 2;
pub const TAG_QUAD_EVERY: i32 = 5;

/// `TagRules`: tick/registerCombat state machine.
#[derive(Clone, Debug, Default)]
pub struct TagRules {
    pub token: Option<u32>,
    pub owner: Option<u32>,
    pub count: i32,
    pub dropped_at: Option<f64>,
    pub health: HashMap<u32, i32>,
}

impl TagRules {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn active(provider: &str, mode_deathmatch: bool, family_is_q2: bool) -> bool {
        foreign_match_mode(provider, "q2:tag", mode_deathmatch, family_is_q2)
    }

    pub fn blocks_checkpoint(provider: &str, mode_deathmatch: bool, family_is_q2: bool) -> bool {
        Self::active(provider, mode_deathmatch, family_is_q2)
    }

    pub fn release(&mut self, actor: u32) {
        self.health.remove(&actor);
    }

    /// `registerCombat`: damage between non-owners is reduced to 3/4.
    pub fn register_combat(&self, target: u32, attacker: Option<u32>, amount: f64) -> f64 {
        if self.owner.is_none() {
            return amount;
        }
        let target_is_owner = Some(target) == self.owner;
        let attacker_is_owner =
            Some(target) == self.owner && attacker == self.owner || attacker == self.owner;
        if target_is_owner || attacker_is_owner {
            amount
        } else {
            (amount * 3.0 / 4.0).trunc()
        }
    }

    pub fn token_grace_elapsed(&self, now: f64) -> bool {
        match self.dropped_at {
            Some(at) => now - at >= TAG_TOKEN_GRACE,
            None => true,
        }
    }

    pub fn token_return_due(&self, now: f64) -> bool {
        match self.dropped_at {
            Some(at) => now - at >= TAG_TOKEN_RETURN,
            None => false,
        }
    }

    /// Owner bonus: heal to 100 and top up body armor.
    /// Returns `(health, armor_points)` after the bonus.
    pub fn owner_bonus(health: i32, armor_points: i32, has_armor: bool) -> (i32, i32) {
        let health = if health < 100 {
            (health + 200).min(100)
        } else {
            health
        };
        let armor_points = if !has_armor || armor_points < 100 {
            100
        } else {
            armor_points
        };
        (health, armor_points)
    }

    /// Carrying frag cadence: every 5 owner frags grants quad.
    /// Returns `(count, grant_quad)`.
    pub fn carrying_frag(&mut self) -> (i32, bool) {
        self.count += 1;
        if self.count >= TAG_QUAD_EVERY {
            self.count = 0;
            (self.count, true)
        } else {
            (self.count, false)
        }
    }
}

// ---------------------------------------------------------------------------
// HordeRules (foreign-horde-rules.ts)
// ---------------------------------------------------------------------------

/// Horde wave bot target: `min(1+wave, 8, max(1, max_clients-humans))`.
pub fn horde_target(wave: i64, max_clients: i64, humans: i64) -> i64 {
    (1 + wave).min(8).min((max_clients - humans).max(1))
}

/// Horde pending wave wraps at 15.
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

/// `HordeRules`: tick state machine over caller-supplied rosters.
#[derive(Clone, Debug, Default)]
pub struct HordeRules {
    pub wave: i64,
    pub pending_wave: i64,
    pub fragged: HashMap<u32, HordeFragged>,
    pub next_wave_at: f64,
    pub admission_at: f64,
    pub admission_players: i64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HordeFragged {
    pub deaths: i64,
    pub fragged: bool,
}

impl HordeRules {
    pub fn new() -> Self {
        Self {
            wave: 0,
            pending_wave: 1,
            fragged: HashMap::new(),
            next_wave_at: 0.0,
            admission_at: f64::NEG_INFINITY,
            admission_players: -1,
        }
    }

    pub fn active(provider: &str, source_is_q3: bool) -> bool {
        provider == "q3:horde" && source_is_q3
    }

    pub fn blocks_checkpoint(&self) -> bool {
        false
    }

    /// One horde tick step. Returns a `HordeAction` describing what the
    /// host must do (admit a bot, retire wave survivors, or idle).
    pub fn tick(
        &mut self,
        now: f64,
        players: &[u32],
        bots: &[u32],
        bot_deaths: &HashMap<u32, i64>,
        humans_alive: bool,
        live_actors: &std::collections::HashSet<u32>,
        max_clients: i64,
    ) -> HordeAction {
        if !humans_alive {
            return HordeAction::Idle;
        }
        if self.wave == 0 {
            if now >= self.next_wave_at {
                self.wave = self.pending_wave;
                self.fragged.clear();
                return HordeAction::AdmitBot;
            }
            return HordeAction::Idle;
        }
        for bot in bots {
            let deaths = bot_deaths.get(bot).copied().unwrap_or(0);
            let entry = self.fragged.entry(*bot).or_insert(HordeFragged {
                deaths,
                fragged: false,
            });
            if deaths > entry.deaths {
                entry.fragged = true;
            }
        }
        let admitted: Vec<u32> = self
            .fragged
            .keys()
            .filter(|actor| live_actors.contains(actor))
            .copied()
            .collect();
        let humans = (players.len() as i64) - (bots.len() as i64);
        let target = horde_target(self.wave, max_clients, humans);
        if (admitted.len() as i64) < target {
            return HordeAction::AdmitBot;
        }
        if !admitted.iter().all(|actor| {
            self.fragged
                .get(actor)
                .map(|entry| entry.fragged)
                .unwrap_or(false)
        }) {
            return HordeAction::Idle;
        }
        self.fragged.clear();
        self.pending_wave = horde_pending(self.wave);
        self.wave = 0;
        self.next_wave_at = now + 5.0;
        HordeAction::RetireSurvivors(admitted)
    }

    /// Admission cadence gate: retry at most once per second.
    pub fn admission_wait(&self, player_count: i64, now: f64) -> bool {
        player_count == self.admission_players && now - self.admission_at < 1.0
    }

    pub fn note_admission(&mut self, player_count: i64, now: f64) {
        self.admission_at = now;
        self.admission_players = player_count;
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum HordeAction {
    Idle,
    AdmitBot,
    RetireSurvivors(Vec<u32>),
}

// ---------------------------------------------------------------------------
// ForeignMatchRules (foreign-match-rules.ts)
// ---------------------------------------------------------------------------

/// Strategy order (TS `ForeignMatchRules`: horde/tag/flags/deathball).
pub fn foreign_strategy_order() -> [&'static str; 4] {
    ["horde", "tag", "flags", "deathball"]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn balanced_team_picks_short_side() {
        let mut teams = HashMap::new();
        assert_eq!(balanced_team(&teams), 1);
        teams.insert(1, 1);
        // red 1, blue 0 => blue short => 2 (TS: blue<red ? 2 : 1)
        assert_eq!(balanced_team(&teams), 2);
        teams.insert(2, 1);
        assert_eq!(balanced_team(&teams), 2, "blue short");
        teams.insert(3, 2);
        // red 2, blue 1 => blue short => 2
        assert_eq!(balanced_team(&teams), 2);
    }

    #[test]
    fn deathball_resolves_authored_goals() {
        let lump = "{\n\"classname\" \"dm_dball_ball_start\"\n\"origin\" \"0 0 0\"\n}\n{\n\"classname\" \"dm_dball_goal\"\n\"origin\" \"100 0 0\"\n}\n{\n\"classname\" \"dm_dball_goal\"\n\"origin\" \"-100 0 0\"\n}\n{\n\"classname\" \"dm_dball_team1_start\"\n\"origin\" \"100 0 0\"\n}\n";
        let spots = DeathballSpots::resolve(lump, &[], &[]);
        assert_eq!(spots.ball, Some([0.0, 0.0, 0.0]));
        assert_eq!(spots.goals.get(&1), Some(&[100.0, 0.0, 0.0]));
        assert_eq!(spots.goals.get(&2), Some(&[-100.0, 0.0, 0.0]));
    }

    #[test]
    fn deathball_synthesizes_from_spawns() {
        let lump = "{\n\"classname\" \"info_player_deathmatch\"\n\"origin\" \"0 0 0\"\n}\n{\n\"classname\" \"info_player_deathmatch\"\n\"origin\" \"100 0 0\"\n}\n{\n\"classname\" \"info_player_deathmatch\"\n\"origin\" \"50 0 0\"\n}\n";
        let spawns = deathmatch_spawn_origins(lump);
        assert_eq!(spawns.len(), 3);
        let spots = DeathballSpots::resolve("", &spawns, &[]);
        assert!(spots.ball.is_some(), "synthesized ball start");
        assert_eq!(spots.goals.len(), 2, "synthesized goals");
    }

    #[test]
    fn deathball_tick_scores_and_resets() {
        let mut rules = DeathballRules::new();
        let lump = "{\n\"classname\" \"dm_dball_goal\"\n\"origin\" \"100 0 0\"\n}\n{\n\"classname\" \"dm_dball_goal\"\n\"origin\" \"-100 0 0\"\n}\n";
        let spawns = vec![[0.0, 0.0, 0.0], [100.0, 0.0, 0.0]];
        // Prepare + balance teams.
        rules.tick(&[1, 2], 0.0, None, None, lump, &spawns, &[]);
        assert_eq!(rules.teams.len(), 2);
        assert!(rules.prepared);
        // Ball at team 1 goal scores team 2.
        let (scores, _) = rules.tick(
            &[1, 2],
            0.1,
            Some([100.0, 0.0, 0.0]),
            None,
            lump,
            &spawns,
            &[],
        );
        assert!(!scores.is_empty(), "goal awards a point");
        assert!(rules.reset_at.is_some(), "reset scheduled");
        // Reset fires after two seconds.
        let (_, reset) = rules.tick(
            &[1, 2],
            rules.reset_at.unwrap(),
            None,
            None,
            lump,
            &spawns,
            &[],
        );
        assert!(reset);
        // Ball takes 1 damage.
        assert_eq!(rules.register_combat(true, 50.0), 1.0);
        assert_eq!(rules.register_combat(false, 50.0), 50.0);
        // Floor fall schedules a reset.
        let mut fallen = DeathballRules::new();
        fallen.tick(
            &[1],
            0.0,
            Some([-100.0, 0.0, -1000.0]),
            Some(0.0),
            lump,
            &spawns,
            &[],
        );
        assert!(fallen.reset_at.is_some());
    }

    #[test]
    fn flag_home_prefers_authored_spots() {
        let lump = "{\n\"classname\" \"info_flag_red\"\n\"origin\" \"1 2 3\"\n}\n{\n\"classname\" \"info_flag_blue\"\n\"origin\" \"4 5 6\"\n}\n{\n\"classname\" \"item_health\"\n\"origin\" \"7 8 9\"\n}\n";
        let spots = FlagSpots::resolve(lump);
        assert_eq!(spots.flags.get("info_flag_red"), Some(&[1.0, 2.0, 3.0]));
        assert_eq!(spots.health.len(), 1);
        assert_eq!(
            flag_home(FlagMode::Lmctf, 1, &spots, &[]),
            Some([1.0, 2.0, 3.0])
        );
        assert_eq!(
            flag_home(FlagMode::Lmctf, 2, &spots, &[]),
            Some([4.0, 5.0, 6.0])
        );
        // Fallback synthesis from spawns.
        let spawns = vec![[0.0, 0.0, 0.0], [100.0, 0.0, 0.0]];
        assert_eq!(
            flag_home(FlagMode::Lmctf, 1, &FlagSpots::default(), &spawns),
            Some([100.0, 0.0, 0.0])
        );
        assert_eq!(
            flag_home(FlagMode::Lmctf, 2, &FlagSpots::default(), &spawns),
            Some([0.0, 0.0, 0.0])
        );
    }

    #[test]
    fn flag_combat_and_regen() {
        let mut flags = FlagMatchRules::new();
        flags.mode = Some(FlagMode::Lmctf);
        flags.runes.insert(
            "damage".to_string(),
            RuneState {
                holder: Some(9),
                actor: None,
            },
        );
        flags.runes.insert(
            "resist".to_string(),
            RuneState {
                holder: Some(8),
                actor: None,
            },
        );
        flags.runes.insert(
            "vampire".to_string(),
            RuneState {
                holder: Some(7),
                actor: None,
            },
        );
        flags.runes.insert(
            "regen".to_string(),
            RuneState {
                holder: Some(6),
                actor: None,
            },
        );
        // Damage attacker scales up (target without resist): TS 10*1.75=17
        let (amount, _) = flags.register_combat(10, Some(9), false, 10.0, 100);
        assert!(amount > 10.0, "damage rune scales: {amount}");
        // Resist target scales down (attacker without damage): 17/1.75 ~9
        let (amount, _) = flags.register_combat(8, Some(10), false, 17.0, 100);
        assert!(amount < 17.0 && amount <= 10.0, "resist rune scales: {amount}");
        // Vampire heals capped.
        let (amount, heal) = flags.register_combat(5, Some(7), false, 20.0, 240);
        assert!(amount > 0.0);
        assert_eq!(heal, Some(250));
        // Haste halves Q1 delays.
        flags.runes.insert(
            "haste".to_string(),
            RuneState {
                holder: Some(5),
                actor: None,
            },
        );
        assert_eq!(flags.q1_haste_delay(5, 1.0), 0.5);
        assert_eq!(flags.q1_haste_delay(9, 1.0), 1.0);
        // Regen heart-rate heal.
        let now = 100.0;
        let healed = flags.regen_heal(6, now, 50);
        assert!(healed.is_some() && healed.unwrap() > 50, "regen heals");
        // Scatter picks runes over health pool.
        let pool = vec![
            [0.0, 0.0, 0.0],
            [100.0, 0.0, 0.0],
            [0.0, 100.0, 0.0],
            [100.0, 100.0, 0.0],
            [50.0, 50.0, 0.0],
        ];
        let scattered = FlagMatchRules::scatter_runes(&pool);
        assert_eq!(scattered.len(), 5);
        assert_eq!(RuneModelPath("damage"), Some("models/ctf/damage/tris.md2"));
        assert_eq!(
            FlagMatchRules::rune_model_path("vampire"),
            Some("models/ctf/resist/tris.md2")
        );
    }

    #[test]
    fn tag_combat_and_cadence() {
        let mut tag = TagRules::new();
        tag.owner = Some(1);
        // Non-owner vs non-owner is 3/4.
        assert_eq!(tag.register_combat(2, Some(3), 10.0), 7.0);
        assert_eq!(tag.register_combat(1, Some(3), 10.0), 10.0);
        assert_eq!(tag.register_combat(2, Some(1), 10.0), 10.0);
        // Grace/return windows.
        tag.dropped_at = Some(10.0);
        assert!(!tag.token_grace_elapsed(10.5));
        assert!(tag.token_grace_elapsed(11.0));
        assert!(!tag.token_return_due(11.0));
        assert!(tag.token_return_due(40.0));
        // Carrying frags: quad every 5.
        for _ in 0..4 {
            let (_, quad) = tag.carrying_frag();
            assert!(!quad);
        }
        let (_, quad) = tag.carrying_frag();
        assert!(quad);
        assert_eq!(tag.count, 0);
        // Owner bonus.
        assert_eq!(TagRules::owner_bonus(50, 0, false), (100, 100));
        assert_eq!(TagRules::owner_bonus(100, 100, true), (100, 100));
    }

    #[test]
    fn horde_wave_lifecycle() {
        let mut horde = HordeRules::new();
        let mut live = std::collections::HashSet::new();
        live.insert(1);
        assert_eq!(
            horde.tick(0.0, &[1], &[], &HashMap::new(), true, &live, 16),
            HordeAction::AdmitBot
        );
        assert_eq!(horde.wave, 1);
        // Register first bot, target 2 not reached yet
        let mut deaths = HashMap::new();
        deaths.insert(2, 0);
        live.insert(2);
        assert_eq!(
            horde.tick(0.1, &[1, 2], &[2], &deaths, true, &live, 16),
            HordeAction::AdmitBot,
            "target 2 not reached"
        );
        // Second bot arrives before wave clears
        deaths.insert(3, 0);
        live.insert(3);
        // Not yet fragged, so still cannot retire
        assert_eq!(
            horde.tick(0.15, &[1, 2, 3], &[2, 3], &deaths, true, &live, 16),
            HordeAction::Idle
        );
        deaths.insert(2, 1);
        deaths.insert(3, 1);
        let action = horde.tick(0.2, &[1, 2, 3], &[2, 3], &deaths, true, &live, 16);
        match action {
            HordeAction::RetireSurvivors(survivors) => assert!(survivors.contains(&2)),
            _ => panic!("expected retire: {action:?}"),
        }
        assert_eq!(horde.wave, 0);
        assert_eq!(horde.pending_wave, 2);
        assert_eq!(horde.next_wave_at, 5.2);
        // Pending wraps at 15.
        assert_eq!(horde_pending(15), 1);
        assert_eq!(horde_pending(14), 15);
        assert_eq!(horde_target(1, 16, 1), 2);
        // Admission cadence.
        horde.note_admission(2, 10.0);
        assert!(horde.admission_wait(2, 10.5));
        assert!(!horde.admission_wait(2, 11.0));
        assert!(!HordeRules::active("q3:horde", false));
        assert!(HordeRules::active("q3:horde", true));
    }

    #[test]
    fn foreign_gates() {
        assert!(DeathballRules::active("q2:deathball", true, false));
        assert!(!DeathballRules::active("q2:deathball", true, true));
        assert!(TagRules::active("q2:tag", true, false));
        assert!(flag_mode("q2:lmctf", true, false).is_some());
        assert!(flag_mode("q1:ctf", true, false).is_some());
        assert!(flag_mode("q1:ctf", true, true).is_none());
        assert_eq!(
            foreign_strategy_order(),
            ["horde", "tag", "flags", "deathball"]
        );
    }
}

fn RuneModelPath(kind: &str) -> Option<&'static str> {
    rune_model(kind)
}
