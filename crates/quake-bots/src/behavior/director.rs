// SPDX-License-Identifier: GPL-2.0-or-later
//! Bot director. Port of `bots/behavior/director.ts` orchestration:
//! sequences + admission-ordered output ring, round lifecycle
//! gates, scripted orders, roster resolution, and orchestration
//! checkpoint/restore. The AI/catalog/library group is assembled
//! through the round callbacks (TS `createRound`).

use std::collections::HashMap;

use quake_contracts::identity::OwnedActor;
use quake_contracts::math::Vec3;
use quake_contracts::session::{ActorCommand, SavedActorId};
use quake_foundation::{EventCursor, EventRing};

use crate::behavior::orders::{self, BotGoalStatus, BotOrder};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoundPhase {
    Active,
    Detached,
    Bound,
}

/// Round-owned callbacks (AI setup/loadMap/initializeBots/startFrame).
/// The round group (AI/catalog/navigation) owns its pieces in TS;
/// these close over it and need no director borrow.
pub struct DirectorRound {
    pub setup: Box<dyn FnMut() -> Result<(), String>>,
    pub load_map: Box<dyn FnMut() -> Result<(), String>>,
    pub initialize_bots: Box<dyn FnMut(bool)>,
    pub start_frame: Box<dyn FnMut(i32)>,
}

/// Game-side actor admission, snapshot/console/contents queries.
pub struct DirectorHost {
    pub allocate_client: Box<dyn Fn() -> i32>,
    pub actor: Box<dyn Fn(i32) -> Option<OwnedActor>>,
    pub encode_command: Box<
        dyn Fn(
            i32,
            &quake_contracts::protocol::UserCommand,
        ) -> (
            quake_contracts::protocol::UserCommand,
            Option<quake_contracts::gameplay::ArsenalIntent>,
        ),
    >,
    pub snapshot_entity: Box<dyn Fn(i32, u32) -> i32>,
    pub console_message: Box<dyn Fn(i32) -> Option<String>>,
    pub point_contents: Box<dyn Fn(Vec3) -> i32>,
    pub max_clients: usize,
    pub entity_count: usize,
    pub product: &'static str,
    pub provider: quake_contracts::identity::ProviderId,
    pub entity_generation: Box<dyn Fn(i32) -> Option<i64>>,
}

pub struct SourceBotDirector {
    options: DirectorOptions,
    round: DirectorRound,
    round_phase: RoundPhase,
    bsp_entities: crate::behavior::library::bsp_entities::AasBspEntities,
    sequences: HashMap<OwnedActor, u64>,
    generated: EventRing<ActorCommand>,
    generated_cursor: EventCursor,
    loaded: bool,
    closed: bool,
    running: bool,
    provenance: Option<String>,
    legacy_provenance: Option<String>,
}

pub struct DirectorOptions {
    pub host: DirectorHost,
    pub library: crate::behavior::q3::library::BotLibrary,
    pub entities: String,
    pub restoring: bool,
    /// Shared AI state store (same cell the runtime owns).
    pub states: std::rc::Rc<std::cell::RefCell<crate::behavior::q3::ai_context::GameAiContext>>,
    /// `library.moveStates.resetAvoidReach(state.ms)` boundary.
    pub reset_avoid_reach: Box<dyn Fn(i32)>,
}

impl SourceBotDirector {
    pub fn new(options: DirectorOptions, round: DirectorRound) -> Self {
        let bsp_text = options.entities.clone();
        let print: std::rc::Rc<dyn Fn(i32, &str)> = std::rc::Rc::new(|_, _| {});
        let mut bsp_entities = crate::behavior::library::bsp_entities::AasBspEntities::new(print);
        if !options.restoring {
            bsp_entities.load(&bsp_text);
        }
        let mut generated = EventRing::new(4096);
        let _ = &options;
        let generated_cursor = generated.open_cursor(false);
        SourceBotDirector {
            options,
            round,
            round_phase: RoundPhase::Active,
            bsp_entities,
            sequences: HashMap::new(),
            generated,
            generated_cursor,
            loaded: false,
            closed: false,
            running: false,
            provenance: None,
            legacy_provenance: None,
        }
    }

    pub fn with_provenance(
        mut self,
        provenance: impl Into<String>,
        legacy_provenance: Option<String>,
    ) -> Self {
        self.provenance = Some(provenance.into());
        self.legacy_provenance = legacy_provenance;
        self
    }

    pub fn set_provenance(
        &mut self,
        provenance: Option<String>,
        legacy_provenance: Option<String>,
    ) {
        self.provenance = provenance;
        self.legacy_provenance = legacy_provenance;
    }

    pub fn round_phase(&self) -> RoundPhase {
        self.round_phase
    }

    pub fn is_loaded(&self) -> bool {
        self.loaded
    }

    pub fn is_closed(&self) -> bool {
        self.closed
    }

    pub fn bsp_entities(&self) -> &crate::behavior::library::bsp_entities::AasBspEntities {
        &self.bsp_entities
    }

    pub fn library(&self) -> &crate::behavior::q3::library::BotLibrary {
        &self.options.library
    }

    pub fn library_mut(&mut self) -> &mut crate::behavior::q3::library::BotLibrary {
        &mut self.options.library
    }

    /// `beginRoundRestart` (`director.ts:128-135`): detaches the active round,
    /// invokes `shutdown_ai(true)`, clears sequences, and transitions `Active -> Detached`.
    pub fn begin_round_restart(&mut self, shutdown_ai: &mut dyn FnMut(bool)) -> Result<(), String> {
        if !self.loaded
            || self.closed
            || self.running
            || self.generated.pending(&self.generated_cursor) != 0
            || !matches!(self.round_phase, RoundPhase::Active)
        {
            return Err("Bot round restart requires a live idle director".to_string());
        }
        shutdown_ai(true);
        self.sequences.clear();
        self.round_phase = RoundPhase::Detached;
        Ok(())
    }

    /// `bindRestartedRound` (`director.ts:136-147`): validates product & client capacity,
    /// rebinds host/round, runs `setup`/`load_map`/`initialize_bots(true)`, and
    /// transitions `Detached -> Bound`.
    pub fn bind_restarted_round(
        &mut self,
        host: DirectorHost,
        round: DirectorRound,
    ) -> Result<(), String> {
        if self.closed || !matches!(self.round_phase, RoundPhase::Detached) {
            return Err("Detach bot round before rebinding".to_string());
        }
        if host.product != self.options.host.product
            || host.max_clients != self.options.host.max_clients
        {
            return Err("Bot fast restart must retain its product and client capacity".to_string());
        }
        self.options.host = host;
        self.options.restoring = false;
        self.round = round;
        (self.round.setup)().map_err(|e| format!("Source bot round initialization failed: {e}"))?;
        (self.round.load_map)()
            .map_err(|e| format!("Source bot round initialization failed: {e}"))?;
        (self.round.initialize_bots)(true);
        self.round_phase = RoundPhase::Bound;
        Ok(())
    }

    /// `resumeRoundBots` (`director.ts:148-151`): transitions `Bound -> Active`.
    pub fn resume_round_bots(&mut self) -> Result<(), String> {
        if self.closed || !matches!(self.round_phase, RoundPhase::Bound) {
            return Err("Bind bot round before resuming".to_string());
        }
        self.round_phase = RoundPhase::Active;
        Ok(())
    }

    /// `captureSaveState` (`director.ts:177-192`): version 2 full director snapshot
    /// (`assets`, `memory`, `bsp`, `library`, `ai`, `catalog`, `orchestration`).
    pub fn capture_save_state(
        &mut self,
        ai_state: serde_json::Value,
        catalog_state: serde_json::Value,
    ) -> Result<serde_json::Value, String> {
        let orchestration = self.try_checkpoint_orchestration()?;
        let assets = self.provenance.clone().ok_or_else(|| {
            "Exact bot persistence requires complete mounted asset provenance".to_string()
        })?;
        let (memory_capture, bsp) = self.bsp_entities.checkpoint_self()?;
        let memory = crate::behavior::library::memory::image_to_json(&memory_capture.image);
        let library = self.options.library.capture_save_state()?;
        Ok(serde_json::json!({
            "version": 2,
            "assets": assets,
            "memory": memory,
            "bsp": bsp,
            "library": library,
            "ai": ai_state,
            "catalog": catalog_state,
            "orchestration": orchestration,
        }))
    }

    /// `restoreSaveState` (`director.ts:193-216`): restores version 1 (`legacy_provenance`)
    /// or version 2 (`provenance`) save state, requiring an inert `restoring: true` director,
    /// `library.initialized == true`, `bsp.loaded == true`, and completed navigation.
    #[allow(clippy::too_many_arguments)]
    pub fn restore_save_state(
        &mut self,
        value: &serde_json::Value,
        navigation_ready: bool,
        world: Option<crate::behavior::library::goals::GoalWorld>,
        resolve_actor: &dyn Fn(
            quake_persistence::SavedActorId,
        ) -> quake_contracts::identity::ActorId,
        resolve_owned: &dyn Fn(&SavedActorId) -> Option<OwnedActor>,
        restore_ai: &mut dyn FnMut(&serde_json::Value) -> Result<(), String>,
        restore_catalog: &mut dyn FnMut(&serde_json::Value) -> Result<(), String>,
    ) -> Result<(), String> {
        use quake_persistence::save_value::SaveReader;
        if self.loaded || self.closed || !self.options.restoring {
            return Err("Bot director restoration requires an inert constructor".to_string());
        }
        let err = |e: quake_persistence::save_value::SaveFormatError| e.to_string();
        let reader = SaveReader::with_path(value, "bot.director");
        let version = reader
            .field("version")
            .map_err(err)?
            .integer(1)
            .map_err(err)?;
        if version != 1 && version != 2 {
            return Err(format!("Unsupported bot director save version {version}"));
        }
        let expected_assets = if version == 1 {
            self.legacy_provenance.as_deref()
        } else {
            self.provenance.as_deref()
        };
        let saved_assets = reader.field("assets").map_err(err)?.string().map_err(err)?;
        if expected_assets != Some(saved_assets.as_str()) {
            return Err("Saved bot assets differ from mounted bot files".to_string());
        }
        let lib_reader = reader.field("library").map_err(err)?;
        if !lib_reader
            .field("initialized")
            .map_err(err)?
            .boolean()
            .map_err(err)?
        {
            return Err("bot.director.library.initialized must be true".to_string());
        }
        let bsp_reader = reader.field("bsp").map_err(err)?;
        if !bsp_reader
            .field("loaded")
            .map_err(err)?
            .boolean()
            .map_err(err)?
        {
            return Err("bot.director.bsp.loaded must be true".to_string());
        }
        if !navigation_ready {
            return Err("Saved bot director requires completed selected navigation".to_string());
        }
        let raw = |name: &str| -> Result<serde_json::Value, String> {
            reader
                .field(name)
                .map_err(err)?
                .raw()
                .cloned()
                .ok_or_else(|| format!("bot.director: missing {name}"))
        };
        let mem_image = crate::behavior::library::memory::image_from_json(&raw("memory")?)?;
        self.bsp_entities.restore_self(&mem_image, &raw("bsp")?)?;
        self.options
            .library
            .restore_save_state(&raw("library")?, world, resolve_actor)?;
        restore_ai(&raw("ai")?)?;
        restore_catalog(&raw("catalog")?)?;
        self.loaded = true;
        self.try_restore_orchestration(&raw("orchestration")?, resolve_owned)
    }

    /// `arenaRoster` (`director.ts:395-406`): parses `"bots"` from arena info and resolves
    /// each bot name via `GameBotCatalog`.
    pub fn arena_roster<F: crate::behavior::q3::catalog::BotCatalogFiles>(
        &self,
        catalog: &crate::behavior::q3::catalog::GameBotCatalog<F>,
        memory: &crate::behavior::q3::game_memory::GameMemory,
        map: &str,
    ) -> Result<Vec<(String, String)>, String> {
        let Some(info) = catalog.get_arena_info_by_map(memory, map) else {
            return Ok(Vec::new());
        };
        let bots_raw = quake_core::info_string::info_value_for_key(&info, "bots", 1024);
        let mut out = Vec::new();
        for name in bots_raw.split(' ').filter(|s| !s.is_empty()) {
            let bot = catalog
                .get_bot_info_by_name(memory, name)
                .ok_or_else(|| format!("Arena {map} names undefined source bot {name}"))?;
            out.push((name.to_string(), bot));
        }
        Ok(out)
    }

    /// `close` (`director.ts:407-415`): shuts down active roster clients, dumps
    /// `bsp_entities`, shuts down `library`, clears `sequences`, resets `generated`,
    /// and marks the director closed.
    pub fn close(&mut self, restart: bool, mut shutdown_client: impl FnMut(i32, bool)) {
        if self.closed {
            return;
        }
        for (_, client) in self.roster() {
            shutdown_client(client, restart);
        }
        self.bsp_entities.dump();
        self.options.library.shutdown();
        self.sequences.clear();
        self.generated.reset();
        self.closed = true;
    }

    fn require_live(&self) {
        if !self.loaded || self.closed || self.running {
            panic!("Bot commands require a live idle director");
        }
        if matches!(self.round_phase, RoundPhase::Active) {
        } else {
            panic!("Bot commands require a live idle director");
        }
    }

    fn require_drained(&self) {
        if self.generated.pending(&self.generated_cursor) != 0 {
            panic!("Bot command output from the previous source frame was not drained");
        }
    }

    pub fn load(&mut self, restart: bool) {
        if self.closed || self.loaded {
            panic!("Bot director map lifetime is already loaded or closed");
        }
        (self.round.setup)().expect("Source BotAISetup failed while loading behavior data");
        (self.round.load_map)().expect("Source BotAILoadMap failed while loading map goals");
        (self.round.initialize_bots)(restart);
        self.loaded = true;
    }

    /// Called once by the session's source frame phase; it never runs actor physics itself.
    pub fn frame(&mut self, milliseconds: i32) -> Vec<ActorCommand> {
        self.require_live();
        self.require_drained();
        self.running = true;
        (self.round.start_frame)(milliseconds);
        self.running = false;
        self.drain_commands()
    }

    fn drain_commands(&mut self) -> Vec<ActorCommand> {
        let taken = self.generated.take(&mut self.generated_cursor);
        self.generated.retire();
        taken
    }

    /// Live dispatch composing the director frame with a real
    /// `GameAi`: runs `GameAi.startFrame` through `host` (per-bot
    /// `botDeathmatchAI` thinking — goal selection, AAS route
    /// search/traversal, combat — then `botUpdateInput` emission),
    /// whose user commands the host admits back through
    /// [`admit_bot_command`](Self::admit_bot_command), and drains
    /// the admitted `ActorCommand`s. Mirrors `frame` plus the TS
    /// `createRound` user-command wiring (`ai.startFrame` drives
    /// `userCommand`, which encodes and admits into the ring).
    pub fn frame_with_ai<H>(
        &mut self,
        ai: &mut crate::behavior::q3::ai_main::GameAi,
        host: &mut H,
        milliseconds: i32,
    ) -> Vec<ActorCommand>
    where
        H: crate::behavior::q3::ai_main::AiHost
            + crate::behavior::q3::ai_main::BotFrameHost
            + crate::behavior::q3::ai_main::DeathmatchHost
            + crate::behavior::q3::ai_combat::EventHost
            + crate::behavior::q3::ai_combat::SnapshotHost
            + crate::behavior::q3::ai_combat::PlayerStateHost
            + crate::behavior::q3::ai_navigation::MovementHost
            + crate::behavior::q3::ai_navigation::AlternativeRouteHost
            + crate::behavior::q3::ai_decision::LtgHost
            + crate::behavior::q3::ai_decision::DecisionHost,
    {
        self.require_live();
        self.require_drained();
        struct RunningGuard(*mut bool);
        impl Drop for RunningGuard {
            fn drop(&mut self) {
                unsafe {
                    *self.0 = false;
                }
            }
        }
        self.running = true;
        let _guard = RunningGuard(&mut self.running as *mut bool);
        let _ = ai.start_frame(host, milliseconds);
        drop(_guard);
        self.drain_commands()
    }

    /// Live-loop emission: resolve the client to its admitted
    /// actor and admit one movement/attack command into the
    /// output ring. Frame hosts call this from their
    /// `BotFrameHost::send_user_command` seam, mirroring the TS
    /// `createRound` `userCommand` closure (actor resolution,
    /// sequence bump, encode, admit).
    pub fn admit_bot_command(
        &mut self,
        client: i32,
        command: &quake_contracts::protocol::UserCommand,
    ) {
        let Some(actor) = (self.options.host.actor)(client) else {
            panic!(
                "Bot command has no admitted shared actor for client {}",
                client
            );
        };
        if !self.sequences.contains_key(&actor) {
            self.sequences.insert(actor.clone(), 0);
        }
        self.signal_actor_command_for_client(client, &actor, command);
    }

    fn signal_actor_command_for_client(
        &mut self,
        client: i32,
        actor: &OwnedActor,
        command: &quake_contracts::protocol::UserCommand,
    ) {
        if self.closed {
            panic!("Bot command has no admitted shared actor");
        }
        if !self.sequences.contains_key(actor) {
            panic!("Bot command has no admitted shared actor");
        }
        let sequence = *self.sequences.get(actor).expect("present");
        self.sequences.insert(actor.clone(), sequence + 1);
        let (encoded, arsenal) = (self.options.host.encode_command)(client, command);
        self.generated.admit(ActorCommand {
            actor: actor.id().clone(),
            source: quake_contracts::session::CommandSource::Bot {
                provider: self.options.host.provider.clone(),
            },
            sequence: sequence as f64,
            angle_space: None,
            command: encoded,
            arsenal,
        });
    }

    pub fn signal_actor_command(
        &mut self,
        actor: &OwnedActor,
        command: &quake_contracts::protocol::UserCommand,
    ) {
        let client = (0..self.options.host.max_clients)
            .find(|&slot| (self.options.host.actor)(slot as i32).as_ref() == Some(actor))
            .map(|slot| slot as i32)
            .unwrap_or(0);
        self.signal_actor_command_for_client(client, actor, command);
    }

    pub fn try_checkpoint_orchestration(&self) -> Result<serde_json::Value, String> {
        if !self.loaded
            || self.closed
            || self.running
            || !matches!(self.round_phase, RoundPhase::Active)
        {
            return Err(
                "Bot director checkpoint requires a completed frame in a live map".to_string(),
            );
        }
        if self.generated.pending(&self.generated_cursor) != 0 {
            return Err(
                "Bot command output from the previous source frame was not drained".to_string(),
            );
        }
        let sequences: Vec<serde_json::Value> = self
            .sequences
            .iter()
            .map(|(actor, next)| {
                serde_json::json!({
                    "actor": { "slot": actor.id().slot(), "generation": actor.id().generation() },
                    "owner": actor.owner().to_string(),
                    "next": next,
                })
            })
            .collect();
        Ok(serde_json::json!({ "version": 1, "sequences": sequences }))
    }

    pub fn checkpoint_orchestration(&self) -> serde_json::Value {
        self.try_checkpoint_orchestration()
            .unwrap_or_else(|e| panic!("{e}"))
    }

    /// Strict fallible orchestration restore (`director.ts:288-318`): propagates
    /// every `SaveReader` format error and verifies `actor.owner() == entry.owner`.
    pub fn try_restore_orchestration(
        &mut self,
        value: &serde_json::Value,
        resolve: &dyn Fn(&SavedActorId) -> Option<OwnedActor>,
    ) -> Result<(), String> {
        use quake_persistence::save_value::SaveReader;
        let err = |e: quake_persistence::save_value::SaveFormatError| e.to_string();
        let reader = SaveReader::with_path(value, "bot.director.orchestration");
        let version = reader
            .field("version")
            .map_err(err)?
            .integer(1)
            .map_err(err)?;
        let entries: Vec<(u32, u32, String, i64)> = reader
            .field("sequences")
            .map_err(err)?
            .list(|entry| {
                let actor_cell = entry.field("actor")?;
                let slot = actor_cell.field("slot")?.integer(0)? as u32;
                let generation = actor_cell.field("generation")?.integer(0)? as u32;
                let owner = entry.field("owner")?.string()?;
                let next = entry.field("next")?.integer(0)?;
                Ok((slot, generation, owner, next))
            })
            .map_err(err)?;
        if !self.loaded || self.closed || self.generated.pending(&self.generated_cursor) != 0 {
            return Err(
                "Restore bot director orchestration only after its child owners are live"
                    .to_string(),
            );
        }
        if version != 1 {
            return Err("Unsupported bot director orchestration version".to_string());
        }
        let mut sequences = HashMap::new();
        for (slot, generation, owner, next) in entries {
            if next < 0 {
                return Err("Invalid saved bot command sequence".to_string());
            }
            let saved = SavedActorId { slot, generation };
            let Some(actor) = resolve(&saved) else {
                return Err("Saved bot sequence has an invalid or duplicate actor".to_string());
            };
            if actor.owner() != owner || sequences.contains_key(&actor) {
                return Err("Saved bot sequence has an invalid or duplicate actor".to_string());
            }
            let mut connected = false;
            for client in 0..self.options.host.max_clients {
                if (self.options.host.actor)(client as i32) == Some(actor.clone()) {
                    connected = true;
                    break;
                }
            }
            if !connected {
                return Err(
                    "Saved bot command sequence has no restored transport connection".to_string(),
                );
            }
            sequences.insert(actor, next as u64);
        }
        self.sequences = sequences;
        Ok(())
    }

    pub fn restore_orchestration(
        &mut self,
        value: &serde_json::Value,
        resolve: &dyn Fn(&SavedActorId) -> Option<OwnedActor>,
    ) {
        self.try_restore_orchestration(value, resolve)
            .unwrap_or_else(|e| panic!("{e}"));
    }

    pub fn roster(&self) -> Vec<(OwnedActor, i32)> {
        let mut roster = Vec::new();
        for client in 0..self.options.host.max_clients {
            if let Some(actor) = (self.options.host.actor)(client as i32) {
                roster.push((actor, client as i32));
            }
        }
        roster
    }

    fn order_state_ok(&self, client: i32) -> bool {
        self.loaded
            && !self.closed
            && client >= 0
            && (client as usize) < self.options.host.max_clients
            && (self.options.host.actor)(client).is_some()
            && self
                .options
                .states
                .borrow()
                .states
                .get(client as usize)
                .is_some_and(|state| state.inuse)
    }

    pub fn request_move_to_point(&mut self, client: i32, point: Vec3) -> BotGoalStatus {
        if ![point.x, point.y, point.z].iter().all(|v| v.is_finite()) {
            return 0;
        }
        self.set_order(client, orders::BotOrder::Point { point })
    }

    pub fn request_follow_entity(&mut self, client: i32, entity: i32) -> BotGoalStatus {
        if entity < 0 || entity as usize >= self.options.host.entity_count {
            return 0;
        }
        // presence/generation come from the host world read
        let generation = (self.options.host.entity_generation)(entity);
        if generation.is_none() {
            return 0;
        }
        let generation = generation.unwrap_or(0);
        self.set_order(
            client,
            orders::BotOrder::Follow {
                entity: orders::BotOrderEntity {
                    number: entity,
                    generation,
                },
            },
        )
    }

    pub fn clear_goal(&mut self, client: i32) {
        if !self.order_state_ok(client) {
            return;
        }
        let mut states = self.options.states.borrow_mut();
        let Some(state) = states.states.get_mut(client as usize) else {
            return;
        };
        if state.scripted_order.is_none() {
            return;
        }
        let was_active = orders::bot_order_active(state.scripted_order.as_ref());
        drop(states);
        if was_active {
            self.clear_activate_and_reset(client);
        }
        {
            let mut states = self.options.states.borrow_mut();
            if let Some(state) = states.states.get_mut(client as usize) {
                state.scripted_order = None;
            }
        }
        let ms = self
            .options
            .states
            .borrow()
            .states
            .get(client as usize)
            .map(|state| state.ms)
            .unwrap_or(0);
        (self.options.reset_avoid_reach)(ms);
    }

    fn clear_activate_and_reset(&mut self, client: i32) {
        let mut states = self.options.states.borrow_mut();
        let time = states.time;
        if let Some(state) = states.states.get_mut(client as usize) {
            crate::behavior::q3::ai_navigation::bot_clear_activate_goal_stack(state, time as f32);
            if state.ai_node == Some(crate::behavior::q3::ai_state::AiNode::SeekActivateEntity) {
                state.ai_node = Some(crate::behavior::q3::ai_state::AiNode::SeekLtg);
            }
        }
    }

    pub fn goal_status(&mut self, client: i32) -> BotGoalStatus {
        if !self.order_state_ok(client) {
            return 0;
        }
        let order = {
            let states = self.options.states.borrow();
            let Some(state) = states.states.get(client as usize) else {
                return 0;
            };
            state.scripted_order
        };
        let Some(order) = order else {
            return 0;
        };
        if let orders::BotOrder::Follow { entity } = order.order {
            let generation = (self.options.host.entity_generation)(entity.number);
            if generation != Some(entity.generation) {
                let mut states = self.options.states.borrow_mut();
                if let Some(state) = states.states.get_mut(client as usize) {
                    if let Some(active) = &mut state.scripted_order {
                        active.progress = orders::BotOrderProgress::Error;
                    }
                }
            }
        }
        let states = self.options.states.borrow();
        let Some(state) = states.states.get(client as usize) else {
            return 0;
        };
        orders::bot_order_status(state.scripted_order.as_ref())
    }

    fn set_order(&mut self, client: i32, order: BotOrder) -> BotGoalStatus {
        if !self.order_state_ok(client) {
            return 0;
        }
        {
            let same = {
                let states = self.options.states.borrow();
                states
                    .states
                    .get(client as usize)
                    .and_then(|state| state.scripted_order.as_ref())
                    .is_some_and(|active| orders::same_bot_order(&active.order, &order))
            };
            if same {
                return self.goal_status(client);
            }
        }
        self.clear_activate_and_reset(client);
        {
            let mut states = self.options.states.borrow_mut();
            if let Some(state) = states.states.get_mut(client as usize) {
                state.scripted_order = Some(orders::BotOrderState {
                    order,
                    progress: orders::BotOrderProgress::InProgress,
                });
            }
        }
        let ms = self
            .options
            .states
            .borrow()
            .states
            .get(client as usize)
            .map(|state| state.ms)
            .unwrap_or(0);
        (self.options.reset_avoid_reach)(ms);
        2
    }
}
