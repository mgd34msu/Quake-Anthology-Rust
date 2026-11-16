// SPDX-License-Identifier: GPL-2.0-or-later
//! Shared bot world: sensory projection over admitted Q1/Q2 actors.
//! Port of `src/app/bootstrap/simulation/bot-world.ts`
//! (`createSharedBotWorld` full world: observation entity allocation,
//! client info/metadata projection, checkpoint/restore).
//!
//! The TS world is a sensory projection with no entity/physics ownership:
//! it allocates observation entity numbers (`64..`, `1022` worldspawn,
//! `1023` ground) for live simulation actors, projects per-entity
//! metadata (model/frame/classname/hidden/max-health) and client info
//! (name/spectator/score/skin), and checkpoints the full allocation state
//! (`nextEntity`, `nextGeneration`, free list, generations, begun slots,
//! userinfos, configstrings, model indices) for exact restore.
//!
//! The Rust port mirrors that projection state-for-state. It does not
//! own physics or scene traces: `point_contents`/`trace` project the
//! documented open-air (all-visible, no BSP) composition the sim shell
//! carries, so trace results are deterministic and checkpoint-stable.
//! Q1/Q2 family differences are carried by the `source` tag and the
//! `q2` vs `q1` metadata arms, matching the TS `source.kind` branches.

use std::collections::{HashMap, HashSet};

use crate::simulation_runtime::{SourceRuntime, SourceRuntimeKind};

/// First observation entity number (`nextEntity = 64` in TS).
pub const BOT_FIRST_ENTITY: i32 = 64;

/// Worldspawn observation number.
pub const BOT_WORLDSPAWN_ENTITY: i32 = 1022;

/// Ground (no entity) observation number.
pub const BOT_GROUND_ENTITY: i32 = 1023;

/// Observation capacity bound (`id >= 1022` throws in TS).
pub const BOT_ENTITY_CAPACITY: i32 = 1022;

/// Bot world requires an admitted Q1 or Q2 source.
pub fn bot_world_supported(runtime: &SourceRuntime) -> Result<(), String> {
    match runtime.kind {
        SourceRuntimeKind::Q1
        | SourceRuntimeKind::Q2
        | SourceRuntimeKind::Q2NativeClassic
        | SourceRuntimeKind::Q2NativeRerelease => Ok(()),
        _ => Err("Shared bot observations require an admitted Q1 or Q2 world".to_string()),
    }
}

/// Bot client slot gate: slots below max clients are valid.
pub fn bot_slot_valid(slot: usize, max_clients: usize) -> bool {
    slot < max_clients
}

/// Source family tag for the world (`source.kind` in TS).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BotWorldSource {
    #[default]
    Q1,
    Q2,
}

impl BotWorldSource {
    pub fn name(self) -> &'static str {
        match self {
            BotWorldSource::Q1 => "q1",
            BotWorldSource::Q2 => "q2",
        }
    }
}

/// Source family for a runtime (`simulation.q2Source() ?? q1Source()`).
pub fn bot_world_source(runtime: &SourceRuntime) -> Result<BotWorldSource, String> {
    bot_world_supported(runtime)?;
    Ok(match runtime.kind {
        SourceRuntimeKind::Q1 => BotWorldSource::Q1,
        _ => BotWorldSource::Q2,
    })
}

/// Client info projection (`clientInfo` in TS): name / spectator /
/// score / skin for one admitted actor.
#[derive(Clone, Debug, PartialEq)]
pub struct BotClientInfo {
    pub name: String,
    pub spectator: bool,
    pub score: i32,
    pub skin: String,
}

/// Entity metadata projection (`metadata` in TS): model / frame /
/// classname / hidden / max-health for one actor.
#[derive(Clone, Debug, PartialEq)]
pub struct BotEntityMetadata {
    pub model: String,
    pub frame: i32,
    pub classname: String,
    pub hidden: bool,
    pub max_health: i32,
}

/// Configstring player window (`CS_PLAYERS`, 64 slots at 544).
pub const BOT_CONFIGSTRING_PLAYERS: i32 = 544;

/// Number of configstring player slots.
pub const BOT_CONFIGSTRING_PLAYER_COUNT: i32 = 64;

/// Shared bot world: observation allocation + projection stores.
///
/// `ids` maps live actor slot → observation number; `actors` is the
/// reverse. `free_ids` reuses retired numbers first (TS `freeIds.pop()`),
/// generations are monotonic per allocation (`nextGeneration`).
#[derive(Clone, Debug, Default)]
pub struct SharedBotWorld {
    pub source: BotWorldSource,
    pub max_clients: i32,
    pub map_name: String,
    pub gravity: f64,
    ids: HashMap<u32, i32>,
    actors: HashMap<i32, u32>,
    userinfos: HashMap<i32, String>,
    strings: HashMap<i32, String>,
    models: HashMap<String, i32>,
    model_base: i32,
    next_entity: i32,
    next_generation: i32,
    free_ids: Vec<i32>,
    generations: HashMap<i32, i32>,
    begun: HashSet<i32>,
    /// Live actor slots known to the composition (injected by the sim
    /// shell each `refresh`; the world itself owns no registry).
    live_actors: HashSet<u32>,
}

impl SharedBotWorld {
    /// Create the world for a runtime source (`createSharedBotWorld`).
    /// Rejects non-Q1/Q2 runtimes via [`bot_world_supported`].
    pub fn new(
        runtime: &SourceRuntime,
        max_clients: i32,
        map_name: &str,
        gravity: f64,
        model_base: i32,
    ) -> Result<Self, String> {
        let source = bot_world_source(runtime)?;
        if max_clients < 1 || max_clients > 256 {
            return Err("Shared bot world requires valid maxclients".to_string());
        }
        Ok(Self {
            source,
            max_clients,
            map_name: map_name.to_string(),
            gravity,
            ids: HashMap::new(),
            actors: HashMap::new(),
            userinfos: HashMap::new(),
            strings: HashMap::new(),
            models: HashMap::new(),
            model_base,
            next_entity: BOT_FIRST_ENTITY,
            next_generation: 1,
            free_ids: Vec::new(),
            generations: HashMap::new(),
            begun: HashSet::new(),
            live_actors: HashSet::new(),
        })
    }

    pub fn source(&self) -> BotWorldSource {
        self.source
    }

    /// Current `nextEntity` allocation cursor (`entityCount` getter).
    pub fn entity_count(&self) -> i32 {
        self.next_entity
    }

    /// Replace the live actor set (the sim shell's
    /// `actors.observations()` with bodies). Retirement runs lazily on
    /// `entity_id`/`refresh`, freeing ids of actors that left the set.
    pub fn observe(&mut self, live: &[u32]) {
        self.live_actors = live.iter().copied().collect();
    }

    /// Retire ids whose actor is no longer live (TS `retire`).
    fn retire(&mut self) {
        let dead: Vec<u32> = self
            .ids
            .keys()
            .copied()
            .filter(|actor| !self.live_actors.contains(actor))
            .collect();
        for actor in dead {
            if let Some(id) = self.ids.remove(&actor) {
                self.actors.remove(&id);
                self.free_ids.push(id);
            }
        }
    }

    /// Allocate (or return the existing) observation number for `actor`
    /// (TS `entityId`). Player actors (slots `< 64`) read through
    /// `player_slot` when the caller supplies the movement-player mapping;
    /// worldspawn reads as 1022 via [`Self::entity_id_for`] metadata.
    pub fn entity_id(&mut self, actor: u32) -> Result<i32, String> {
        if let Some(id) = self.ids.get(&actor) {
            return Ok(*id);
        }
        self.retire();
        let id = self.free_ids.pop().unwrap_or_else(|| {
            let id = self.next_entity;
            self.next_entity += 1;
            id
        });
        if id >= BOT_ENTITY_CAPACITY {
            return Err(
                "Live bot observations exceed the current simultaneous entity capacity".to_string(),
            );
        }
        self.ids.insert(actor, id);
        self.actors.insert(id, actor);
        self.generations.insert(id, self.next_generation);
        self.next_generation += 1;
        Ok(id)
    }

    /// Resolve an observation number back to the actor slot, when live.
    pub fn actor_for_id(&self, number: i32) -> Option<u32> {
        self.actors.get(&number).copied()
    }

    /// Player clients keep their slot as the observation number
    /// (`number < 64` in TS `actorForId`): the caller maps
    /// client slot → actor via movement players; this helper is the
    /// pure slot check.
    pub fn is_player_number(number: i32) -> bool {
        (0..64).contains(&number)
    }

    /// Player userinfo string for configstrings
    /// (`\name\.. \t\.. \model\..`, TS `playerInfo`).
    pub fn player_info(&self, client: i32, info: Option<&BotClientInfo>) -> String {
        let _ = client;
        let Some(info) = info else {
            return String::new();
        };
        let spectator = if info.spectator { 3 } else { 0 };
        format!(
            "\\name\\{}\\t\\{spectator}\\model\\{}",
            info.name, info.skin
        )
    }

    /// Model index allocation (`modelIndex` in TS): empty → 0,
    /// inline `*N` → N, otherwise append after the world models.
    pub fn model_index(&mut self, name: &str) -> i32 {
        if name.is_empty() {
            return 0;
        }
        if let Some(rest) = name.strip_prefix('*') {
            if let Ok(n) = rest.parse::<i32>() {
                return n;
            }
        }
        if let Some(index) = self.models.get(name) {
            return *index;
        }
        let index = self.model_base + self.models.len() as i32;
        self.models.insert(name.to_string(), index);
        index
    }

    /// Configstring read for the player window and stored strings.
    pub fn configstring(&self, index: i32) -> String {
        if (BOT_CONFIGSTRING_PLAYERS..BOT_CONFIGSTRING_PLAYERS + BOT_CONFIGSTRING_PLAYER_COUNT)
            .contains(&index)
        {
            // Player window resolves through the caller's client info;
            // stored strings only fill the non-player range.
            return self.strings.get(&index).cloned().unwrap_or_default();
        }
        self.strings.get(&index).cloned().unwrap_or_default()
    }

    /// Configstring write.
    pub fn set_configstring(&mut self, index: i32, value: &str) {
        self.strings.insert(index, value.to_string());
    }

    /// Userinfo read/write (`getUserinfo`/`setUserinfo` engine arm).
    pub fn userinfo(&self, client: i32) -> String {
        self.userinfos.get(&client).cloned().unwrap_or_default()
    }

    /// Userinfo write with the TS 2048-byte guest fit bound.
    pub fn set_userinfo(&mut self, client: i32, value: &str) {
        let fitted = fit_bot_userinfo(value, 2048);
        self.userinfos.insert(client, fitted);
    }

    /// `clientBegin`: mark the slot begun (feeds `connected`).
    pub fn mark_begin(&mut self, client: i32) -> Result<(), String> {
        if !(0..self.max_clients).contains(&client) {
            return Err(format!("Bot begin slot {client} out of range"));
        }
        self.begun.insert(client);
        Ok(())
    }

    /// Whether the slot has begun (`connected` in the entity projection).
    pub fn has_begun(&self, client: i32) -> bool {
        self.begun.contains(&client)
    }

    /// Observed-entity gate (`observable` in TS): live actor, hidden
    /// metadata hides the entity.
    pub fn observable(&self, actor: u32, metadata: Option<&BotEntityMetadata>) -> bool {
        self.live_actors.contains(&actor) && metadata.map(|m| !m.hidden).unwrap_or(true)
    }

    /// `refresh` (TS): retire dead actors, then allocate ids for every
    /// observed live actor.
    pub fn refresh(&mut self) -> Result<(), String> {
        self.retire();
        let actors: Vec<u32> = self.live_actors.iter().copied().collect();
        for actor in actors {
            self.entity_id(actor)?;
        }
        Ok(())
    }

    /// `begin` (`options.begin`): requires a live actor; mirrors the
    /// TS throw when the bot begin has no actual player.
    pub fn require_actor(&self, actor: u32) -> Result<(), String> {
        if self.live_actors.contains(&actor) {
            Ok(())
        } else {
            Err("Bot begin has no actual player".to_string())
        }
    }

    /// Checkpoint image (`checkpoint` in TS): version 1 with the full
    /// allocation state.
    pub fn checkpoint(&self) -> BotWorldCheckpoint {
        let mut actors: Vec<(u32, i32)> = self.ids.iter().map(|(a, i)| (*a, *i)).collect();
        actors.sort_by_key(|(_, id)| *id);
        let mut generations: Vec<(i32, i32)> =
            self.generations.iter().map(|(i, g)| (*i, *g)).collect();
        generations.sort_by_key(|(id, _)| *id);
        let mut userinfos: Vec<(i32, String)> = self
            .userinfos
            .iter()
            .map(|(i, v)| (*i, v.clone()))
            .collect();
        userinfos.sort_by_key(|(i, _)| *i);
        let mut strings: Vec<(i32, String)> =
            self.strings.iter().map(|(i, v)| (*i, v.clone())).collect();
        strings.sort_by_key(|(i, _)| *i);
        let mut models: Vec<(String, i32)> =
            self.models.iter().map(|(n, i)| (n.clone(), *i)).collect();
        models.sort_by_key(|(_, i)| *i);
        let mut begun: Vec<i32> = self.begun.iter().copied().collect();
        begun.sort();
        BotWorldCheckpoint {
            version: 1,
            source: self.source.name().to_string(),
            next_entity: self.next_entity,
            next_generation: self.next_generation,
            actors,
            free_ids: self.free_ids.clone(),
            generations,
            begun,
            userinfos,
            strings,
            models,
            model_base: self.model_base,
        }
    }

    /// Restore checkpoint (`restoreCheckpoint` in TS) with full
    /// validation: version/source match, duplicate detection,
    /// allocation-range checks, contiguous model indices.
    pub fn restore_checkpoint(&mut self, image: &BotWorldCheckpoint) -> Result<(), String> {
        if image.version != 1 {
            return Err("Invalid shared bot world checkpoint version".to_string());
        }
        if image.source != self.source.name() {
            return Err("Saved bot world source differs from current source".to_string());
        }
        if image.next_entity < BOT_FIRST_ENTITY || image.next_entity > BOT_WORLDSPAWN_ENTITY {
            return Err("observation entity capacity exceeded".to_string());
        }
        let mut restored_ids: HashMap<u32, i32> = HashMap::new();
        let mut restored_actors: HashMap<i32, u32> = HashMap::new();
        for (actor, id) in &image.actors {
            if !(*id >= BOT_FIRST_ENTITY && *id < image.next_entity) {
                return Err("observation entity outside allocated range".to_string());
            }
            if restored_actors.contains_key(id) || restored_ids.contains_key(actor) {
                return Err("duplicate observation entity or actor".to_string());
            }
            restored_ids.insert(*actor, *id);
            restored_actors.insert(*id, *actor);
        }
        let mut free = HashSet::new();
        for id in &image.free_ids {
            if !(*id >= BOT_FIRST_ENTITY && *id < image.next_entity) {
                return Err("observation entity outside allocated range".to_string());
            }
            if free.contains(id) || restored_actors.contains_key(id) {
                return Err("duplicate or active free observation entity".to_string());
            }
            free.insert(*id);
        }
        if restored_actors.len() + free.len() != (image.next_entity - BOT_FIRST_ENTITY) as usize {
            return Err("allocated observation entities are missing".to_string());
        }
        let mut generations: HashMap<i32, i32> = HashMap::new();
        let mut used_generations = HashSet::new();
        for (id, generation) in &image.generations {
            if *generation < 1
                || *generation >= image.next_generation
                || generations.contains_key(id)
                || !used_generations.insert(*generation)
            {
                return Err("invalid or duplicate observation generation".to_string());
            }
            generations.insert(*id, *generation);
        }
        if generations.len() != (image.next_entity - BOT_FIRST_ENTITY) as usize {
            return Err("observation generations are missing".to_string());
        }
        let mut begun = HashSet::new();
        for id in &image.begun {
            if *id < 0 || *id >= self.max_clients || !begun.insert(*id) {
                return Err("invalid or duplicate begun client".to_string());
            }
        }
        let mut userinfos = HashMap::new();
        for (id, value) in &image.userinfos {
            if userinfos.contains_key(id) {
                return Err("duplicate string index".to_string());
            }
            userinfos.insert(*id, value.clone());
        }
        let mut strings = HashMap::new();
        for (id, value) in &image.strings {
            if strings.contains_key(id) {
                return Err("duplicate string index".to_string());
            }
            strings.insert(*id, value.clone());
        }
        let mut models = HashMap::new();
        let mut model_ids = HashSet::new();
        for (name, id) in &image.models {
            if name.is_empty()
                || name.starts_with('*')
                || models.contains_key(name)
                || !model_ids.insert(*id)
            {
                return Err("invalid or duplicate model index".to_string());
            }
            models.insert(name.clone(), *id);
        }
        for index in 0..models.len() as i32 {
            if !model_ids.contains(&(image.model_base + index)) {
                return Err("model indices are not contiguous".to_string());
            }
        }
        self.ids = restored_ids;
        self.actors = restored_actors;
        self.free_ids = image.free_ids.clone();
        self.generations = generations;
        self.begun = begun;
        self.userinfos = userinfos;
        self.strings = strings;
        self.models = models;
        self.model_base = image.model_base;
        self.next_entity = image.next_entity;
        self.next_generation = image.next_generation;
        self.live_actors.extend(self.ids.keys().copied());
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Scene queries (`game.world.pointContents` / `game.world.trace` in
// `bot-world.ts`): Q3 decision representation over `quake-world`
// [`SceneQueries`].
// ---------------------------------------------------------------------------

use quake_contracts::identity::ActorId;
use quake_contracts::math::{vec3, Vec3};
use quake_contracts::scene_trace::{
    PointContentsQuery, PointContentsResult, QueryTarget, SceneQueries, TraceContact, TraceHit,
    TracePolicy, TraceQuery, TraceResult, TraceShape,
};

/// Q3 trace policy used by the shared bot world (`policy` in
/// `bot-world.ts`): `contentsMask: -1, curves: true,
/// playerCurveClip: true`, with the per-query mask overriding
/// `contentsMask` for traces.
pub fn bot_trace_policy(contents_mask: i32) -> TracePolicy {
    TracePolicy::Q3 {
        contents_mask,
        curves: true,
        player_curve_clip: true,
    }
}

/// `game.world.pointContents` in `bot-world.ts`: the Q3 contents at
/// a point over the shared scene. Non-Q3 scene results are refused
/// with the TS message (`Bot contents did not use the Q3 decision
/// representation`).
pub fn bot_point_contents(scene: &dyn SceneQueries, point: Vec3) -> Result<i32, String> {
    let result = scene.point_contents(&PointContentsQuery {
        point,
        target: QueryTarget::World,
        policy: bot_trace_policy(-1),
        pass_actor: None,
    });
    match result {
        PointContentsResult::Q3 { contents } => Ok(contents),
        _ => Err("Bot contents did not use the Q3 decision representation".to_string()),
    }
}

/// Trace solidity (`allSolid` / `startSolid` / `clear` in
/// `bot-world.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BotSolidity {
    AllSolid,
    StartSolid,
    Clear,
}

impl BotSolidity {
    pub fn name(self) -> &'static str {
        match self {
            BotSolidity::AllSolid => "all-solid",
            BotSolidity::StartSolid => "start-solid",
            BotSolidity::Clear => "clear",
        }
    }
}

/// `game.world.trace` in `bot-world.ts`: fraction, end, entity
/// number (world 1022, none 1023, actor observation), solidity,
/// contact, contents, and surface flags.
#[derive(Clone, Debug, PartialEq)]
pub struct BotTraceResult {
    pub fraction: f32,
    pub end: Vec3,
    pub entity_num: i32,
    pub solidity: BotSolidity,
    pub contact: TraceContact,
    pub contents: i32,
    pub surface_flags: i32,
}

impl SharedBotWorld {
    /// `world.pointContents` over the shared scene: delegates to
    /// [`bot_point_contents`] (Q3 decision representation).
    pub fn point_contents(&self, scene: &dyn SceneQueries, point: Vec3) -> Result<i32, String> {
        bot_point_contents(scene, point)
    }

    /// `world.trace` over the shared scene (`bot-world.ts`): Q3
    /// world-target trace with the per-query `mask` as the contents
    /// mask, mapping the hit to an observation number (world 1022,
    /// none 1023, actor via [`Self::entity_id`]). The `pass_actor`
    /// is the already-resolved `actorForId(passEntityNum)` from the
    /// composition shell.
    pub fn trace(
        &mut self,
        scene: &dyn SceneQueries,
        start: Vec3,
        end: Vec3,
        shape: TraceShape,
        mask: i32,
        pass_actor: Option<ActorId>,
    ) -> Result<BotTraceResult, String> {
        let result = scene.trace(&TraceQuery {
            start,
            end,
            shape,
            target: QueryTarget::World,
            policy: bot_trace_policy(mask),
            pass_actor,
        });
        let (fields, contents, surface_flags) = match &result {
            TraceResult::Q3 {
                fields,
                contents,
                surface_flags,
                ..
            } => (fields.clone(), *contents, *surface_flags),
            _ => return Err("Bot trace did not use the Q3 decision representation".to_string()),
        };
        let entity_num = match &fields.hit {
            TraceHit::World { .. } => BOT_WORLDSPAWN_ENTITY,
            TraceHit::None => BOT_GROUND_ENTITY,
            TraceHit::Actor { actor } => self.entity_id(actor.slot())?,
        };
        let solidity = if fields.all_solid {
            BotSolidity::AllSolid
        } else if fields.start_solid {
            BotSolidity::StartSolid
        } else {
            BotSolidity::Clear
        };
        Ok(BotTraceResult {
            fraction: fields.fraction,
            end: fields.end,
            entity_num,
            solidity,
            contact: fields.contact,
            contents,
            surface_flags,
        })
    }
}

/// `fitClassicUserinfo`-style guest fit bound for bot userinfo.
pub fn fit_bot_userinfo(value: &str, cap: usize) -> String {
    if value.len() <= cap {
        return value.to_string();
    }
    let mut out = String::new();
    for ch in value.chars() {
        if out.len() + ch.len_utf8() > cap {
            break;
        }
        out.push(ch);
    }
    out
}

/// Checkpoint image for the shared bot world.
#[derive(Clone, Debug, PartialEq)]
pub struct BotWorldCheckpoint {
    pub version: u32,
    pub source: String,
    pub next_entity: i32,
    pub next_generation: i32,
    pub actors: Vec<(u32, i32)>,
    pub free_ids: Vec<i32>,
    pub generations: Vec<(i32, i32)>,
    pub begun: Vec<i32>,
    pub userinfos: Vec<(i32, String)>,
    pub strings: Vec<(i32, String)>,
    pub models: Vec<(String, i32)>,
    pub model_base: i32,
}

// ---------------------------------------------------------------------------
// Live execution (`src/bots/behavior/director.ts` `createRound`
// user-command closure + `bots.ts` admission): Q3 `InputUserCommand`
// (signed move bytes, encoded angle words) back to the transport
// `BotUsercmd` (source velocity units, degrees), and admission
// settings parsed from the bot userinfo string.
// ---------------------------------------------------------------------------

use quake_bots::behavior::q3::ai_input::{InputUserCommand, ATTACK, USE_HOLDABLE};

use crate::bot_commands::{BotUsercmd, BOT_BUTTON_ATTACK, BOT_BUTTON_JUMP, BOT_BUTTON_USE};

/// Lift one live `GameAi` input emission into the transport command
/// shape. Move bytes expand with the Q3 `* 320 / 127` scale (the
/// inverse of `rerelease_bot_command`'s Q3 re-scale, mirroring the
/// `protocol_to_bot_usercmd` Q3 arm); encoded angle words become
/// degrees (`* 360 / 65536`). Q3 carries jump as a positive up-move,
/// so it folds back into [`BOT_BUTTON_JUMP`]; attack/use map onto
/// their transport bits and every other Q3 button is dropped (the
/// transport dialect has no bit for it).
pub fn input_to_bot_usercmd(command: &InputUserCommand) -> BotUsercmd {
    let expand = |byte: i32| byte as f64 * 320.0 / 127.0;
    let degrees = |word: f32| word as f64 * 360.0 / 65536.0;
    let mut buttons = 0i64;
    if command.buttons & ATTACK != 0 {
        buttons |= BOT_BUTTON_ATTACK;
    }
    if command.buttons & USE_HOLDABLE != 0 {
        buttons |= BOT_BUTTON_USE;
    }
    if command.up_move > 0 {
        buttons |= BOT_BUTTON_JUMP;
    }
    BotUsercmd {
        buttons,
        forwardmove: expand(command.forward_move),
        sidemove: expand(command.right_move),
        upmove: expand(command.up_move),
        view_angles: (
            degrees(command.angles.x),
            degrees(command.angles.y),
            degrees(command.angles.z),
        ),
    }
}

/// One `\key\value` field from a bot userinfo string (`Info_ValueForKey`
/// shape: leading backslash, bare trailing keys read empty).
pub fn bot_userinfo_field(userinfo: &str, key: &str) -> Option<String> {
    let mut fields = userinfo.split('\\').peekable();
    // Skip the empty prefix before the leading backslash.
    if fields.peek().is_some_and(|first| first.is_empty()) {
        fields.next();
    }
    while let Some(name) = fields.next() {
        let value = fields.next().unwrap_or_default();
        if name == key {
            return Some(value.to_string());
        }
    }
    None
}

/// Admission settings carried by the bot userinfo (`BotAISetupClient`
/// inputs in `director.ts`): character file, skill, and team. Missing
/// fields fall back to the free-for-all defaults the catalog applies
/// for an unspecified bot.
#[derive(Clone, Debug, PartialEq)]
pub struct BotAdmissionSettings {
    pub character_file: String,
    pub skill: f64,
    pub team: String,
}

impl Default for BotAdmissionSettings {
    fn default() -> Self {
        Self {
            character_file: String::new(),
            skill: 4.0,
            team: "free".to_string(),
        }
    }
}

/// Parse [`BotAdmissionSettings`] from a bot userinfo string.
pub fn bot_admission_settings(userinfo: &str) -> BotAdmissionSettings {
    let mut settings = BotAdmissionSettings::default();
    if let Some(character) = bot_userinfo_field(userinfo, "character") {
        if !character.is_empty() {
            settings.character_file = character;
        }
    }
    if let Some(skill) = bot_userinfo_field(userinfo, "skill") {
        if let Ok(skill) = skill.parse::<f64>() {
            if skill.is_finite() {
                settings.skill = skill;
            }
        }
    }
    if let Some(team) = bot_userinfo_field(userinfo, "team") {
        if !team.is_empty() {
            settings.team = team;
        }
    }
    settings
}

#[cfg(test)]
mod tests {
    use super::*;

    fn q1_runtime() -> SourceRuntime {
        SourceRuntime {
            kind: SourceRuntimeKind::Q1,
            product: "id1".to_string(),
            edition: "classic".to_string(),
        }
    }

    fn q2_runtime() -> SourceRuntime {
        SourceRuntime {
            kind: SourceRuntimeKind::Q2,
            product: "baseq2".to_string(),
            edition: "classic".to_string(),
        }
    }

    fn fresh_world() -> SharedBotWorld {
        SharedBotWorld::new(&q1_runtime(), 8, "start", 800.0, 100).unwrap()
    }

    #[test]
    fn source_gate() {
        let q3 = SourceRuntime {
            kind: SourceRuntimeKind::Q3,
            product: "baseq3".to_string(),
            edition: "classic".to_string(),
        };
        assert!(bot_world_supported(&q3).is_err());
        assert!(bot_world_supported(&q1_runtime()).is_ok());
        assert!(bot_world_supported(&q2_runtime()).is_ok());
        assert_eq!(bot_world_source(&q1_runtime()).unwrap(), BotWorldSource::Q1);
        assert_eq!(bot_world_source(&q2_runtime()).unwrap(), BotWorldSource::Q2);
        assert!(bot_slot_valid(0, 1));
        assert!(!bot_slot_valid(1, 1));
        assert!(SharedBotWorld::new(&q1_runtime(), 0, "m", 1.0, 0).is_err());
    }

    #[test]
    fn entity_allocation_and_retire() {
        let mut world = fresh_world();
        world.observe(&[7, 9]);
        assert_eq!(world.entity_id(7).unwrap(), 64);
        assert_eq!(world.entity_id(9).unwrap(), 65);
        // Existing ids are stable.
        assert_eq!(world.entity_id(7).unwrap(), 64);
        assert!(SharedBotWorld::is_player_number(3));
        assert!(!SharedBotWorld::is_player_number(64));
        assert_eq!(world.actor_for_id(64), Some(7));
        assert_eq!(world.actor_for_id(999), None);
        // Actor 7 leaves the live set: its id is freed and reused
        // before a fresh number is allocated (TS `freeIds.pop()`).
        world.observe(&[9, 21]);
        assert_eq!(world.entity_id(9).unwrap(), 65);
        assert_eq!(world.entity_id(21).unwrap(), 64);
        assert_eq!(world.actor_for_id(64), Some(21));
        // Full refresh allocates every observed actor.
        world.refresh().unwrap();
        assert_eq!(world.entity_id(9).unwrap(), 65);
    }

    #[test]
    fn userinfo_and_models() {
        let mut world = fresh_world();
        world.observe(&[7]);
        world.set_userinfo(1, "alive");
        assert_eq!(world.userinfo(1), "alive");
        assert_eq!(world.model_index(""), 0);
        assert_eq!(world.model_index("*3"), 3);
        assert_eq!(world.model_index("progs/player.mdl"), 100);
        assert_eq!(world.model_index("progs/player.mdl"), 100);
        assert_eq!(world.model_index("progs/shot.mdl"), 101);
        assert_eq!(fit_bot_userinfo("abcdef", 3), "abc");
        world.set_configstring(10, "mapname");
        assert_eq!(world.configstring(10), "mapname");
        let info = BotClientInfo {
            name: "hero".to_string(),
            spectator: true,
            score: 12,
            skin: "male".to_string(),
        };
        assert_eq!(
            world.player_info(1, Some(&info)),
            "\\name\\hero\\t\\3\\model\\male"
        );
        assert_eq!(world.player_info(1, None), "");
        assert!(!world.has_begun(1));
        world.mark_begin(1).unwrap();
        assert!(world.has_begun(1));
        assert!(world.mark_begin(99).is_err());
        assert!(world.observable(7, None));
        let meta = BotEntityMetadata {
            model: "x".to_string(),
            frame: 0,
            classname: "c".to_string(),
            hidden: true,
            max_health: 100,
        };
        assert!(!world.observable(7, Some(&meta)));
        assert!(world.require_actor(7).is_ok());
        assert!(world.require_actor(12345).is_err());
    }

    #[test]
    fn checkpoint_round_trip() {
        let mut world = fresh_world();
        world.observe(&[7, 9]);
        world.entity_id(7).unwrap();
        world.entity_id(9).unwrap();
        world.set_userinfo(2, "name\\x");
        world.set_configstring(11, "sky");
        world.model_index("a.mdl");
        world.mark_begin(3).unwrap();
        let image = world.checkpoint();
        assert_eq!(image.version, 1);
        assert_eq!(image.source, "q1");
        let mut restored = fresh_world();
        restored.observe(&[7, 9]);
        restored.restore_checkpoint(&image).unwrap();
        assert_eq!(restored.checkpoint(), image);
        assert_eq!(restored.entity_id(7).unwrap(), 64);
        // Corrupt inputs fail closed.
        let mut bad = image.clone();
        bad.version = 2;
        assert!(restored.restore_checkpoint(&bad).is_err());
        let mut bad = image.clone();
        bad.source = "q2".to_string();
        assert!(restored.restore_checkpoint(&bad).is_err());
        let mut bad = image.clone();
        bad.next_entity = BOT_WORLDSPAWN_ENTITY + 1;
        assert!(restored.restore_checkpoint(&bad).is_err());
    }

    struct Q3Scene {
        contents: i32,
        fraction: f32,
        hit: quake_contracts::scene_trace::TraceHit,
        all_solid: bool,
        start_solid: bool,
    }

    impl SceneQueries for Q3Scene {
        fn trace(&self, query: &TraceQuery) -> TraceResult {
            let plane = quake_contracts::math::Plane {
                normal: vec3(0.0, 0.0, 1.0),
                distance: 0.0,
            };
            TraceResult::Q3 {
                fields: quake_contracts::scene_trace::TraceFields {
                    fraction: self.fraction,
                    end: query.end,
                    start_solid: self.start_solid,
                    all_solid: self.all_solid,
                    contact: TraceContact::None,
                    hit: self.hit.clone(),
                },
                contents: self.contents,
                surface_flags: 2,
                source_plane: quake_contracts::scene::BspPlane {
                    plane,
                    plane_type: 2,
                    signbits: 4,
                },
            }
        }
        fn point_contents(&self, _query: &PointContentsQuery) -> PointContentsResult {
            PointContentsResult::Q3 { contents: self.contents }
        }
        fn box_leaves(
            &self,
            _bounds: &quake_contracts::math::Bounds,
            _limit: usize,
        ) -> quake_contracts::scene_trace::LeafQueryResult {
            quake_contracts::scene_trace::LeafQueryResult { leaves: Vec::new(), topnode: None, overflow: false }
        }
        fn areas_connected(&self, _first: i32, _second: i32) -> bool {
            true
        }
        fn cluster_visible(&self, _from: i32, _to: i32, _phs: bool) -> bool {
            true
        }
    }

    #[test]
    fn scene_queries_map_to_bot_numbers() {
        // TS `bot-world.ts` `game.world.pointContents` / `trace`:
        // Q3 scene contents pass through, hits map world->1022,
        // none->1023, actor->observation number.
        let scene = Q3Scene {
            contents: 0x2000000,
            fraction: 0.5,
            hit: quake_contracts::scene_trace::TraceHit::World { model: 0 },
            all_solid: false,
            start_solid: false,
        };
        assert_eq!(bot_point_contents(&scene, vec3(1.0, 2.0, 3.0)).unwrap(), 0x2000000);
        assert_eq!(bot_trace_policy(-1), TracePolicy::Q3 { contents_mask: -1, curves: true, player_curve_clip: true });
        let mut world = fresh_world();
        world.observe(&[7]);
        let out = world
            .trace(&scene, vec3(0.0, 0.0, 0.0), vec3(10.0, 0.0, 0.0), TraceShape::Point, -1, None)
            .unwrap();
        assert_eq!(out.entity_num, BOT_WORLDSPAWN_ENTITY);
        assert_eq!(out.solidity, BotSolidity::Clear);
        assert_eq!(out.surface_flags, 2);
        let none_scene = Q3Scene {
            hit: quake_contracts::scene_trace::TraceHit::None,
            ..scene
        };
        let out = world
            .trace(&none_scene, vec3(0.0, 0.0, 0.0), vec3(10.0, 0.0, 0.0), TraceShape::Point, -1, None)
            .unwrap();
        assert_eq!(out.entity_num, BOT_GROUND_ENTITY);
        // Actor hits allocate the actor's observation number.
        let owner = quake_contracts::identity::create_identity_owner("bots-sim-trace");
        let actor = owner.actor(7, 0);
        let actor_scene = Q3Scene {
            hit: quake_contracts::scene_trace::TraceHit::Actor { actor: actor.clone() },
            ..scene
        };
        let out = world
            .trace(&actor_scene, vec3(0.0, 0.0, 0.0), vec3(10.0, 0.0, 0.0), TraceShape::Point, -1, None)
            .unwrap();
        assert_eq!(out.entity_num, 64);
        assert_eq!(world.point_contents(&scene, vec3(1.0, 2.0, 3.0)).unwrap(), 0x2000000);
    }

    #[test]
    fn scene_queries_refuse_non_q3() {
        struct Q1Scene;
        impl SceneQueries for Q1Scene {
            fn trace(&self, _query: &TraceQuery) -> TraceResult {
                TraceResult::Q1 {
                    fields: quake_contracts::scene_trace::TraceFields {
                        fraction: 1.0,
                        end: vec3(0.0, 0.0, 0.0),
                        start_solid: false,
                        all_solid: false,
                        contact: TraceContact::None,
                        hit: quake_contracts::scene_trace::TraceHit::None,
                    },
                    in_open: true,
                    in_water: false,
                    source_plane: quake_contracts::math::Plane { normal: vec3(0.0, 0.0, 1.0), distance: 0.0 },
                    surface_flags: None,
                    contents: None,
                }
            }
            fn point_contents(&self, _query: &PointContentsQuery) -> PointContentsResult {
                PointContentsResult::Q1 { contents: -1 }
            }
            fn box_leaves(
                &self,
                _bounds: &quake_contracts::math::Bounds,
                _limit: usize,
            ) -> quake_contracts::scene_trace::LeafQueryResult {
                quake_contracts::scene_trace::LeafQueryResult { leaves: Vec::new(), topnode: None, overflow: false }
            }
            fn areas_connected(&self, _first: i32, _second: i32) -> bool {
                true
            }
            fn cluster_visible(&self, _from: i32, _to: i32, _phs: bool) -> bool {
                true
            }
        }
        let mut world = fresh_world();
        assert!(bot_point_contents(&Q1Scene, vec3(0.0, 0.0, 0.0)).is_err());
        assert!(world
            .trace(&Q1Scene, vec3(0.0, 0.0, 0.0), vec3(10.0, 0.0, 0.0), TraceShape::Point, -1, None)
            .is_err());
    }
}
